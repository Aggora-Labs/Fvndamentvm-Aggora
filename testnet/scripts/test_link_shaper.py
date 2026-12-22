#!/usr/bin/env python3
"""Story 4.8 T1: the link shaper, measured through itself on loopback.   python3 -m unittest testnet/scripts/test_link_shaper.py

Every tolerance below is computed from the profile the test asserts (spec I/O matrix, rows 1 and 2): one-way delay within 2 ms + 5 % of d, throughput
within 10 % of r, loss within its binomial 99 % interval (2.576 sigma), counters equal to the bytes sent. Timing is read at the sink (arrival
times), never at the sender, and a delay is the BEST of 15 probes: machine load only ever ADDS delay (a busy host made the median 3 ms long while a compiler ran), so the best probe is the shaper's own
floor, and the lower bound (never early) is asserted on it just the same.

NOT tested here: the shaper under a real node's p2p stack, across two hosts, or against `tc netem` (Story 4.8 T5).
"""
import asyncio
import json
import math
import os
import re
import sys
import tempfile
import time
import unittest
from dataclasses import replace
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import link_shaper as S  # noqa: E402

def timing(attempts=5):
    """Machine load only ever makes a timing measurement WORSE (a delay longer, a rate lower), never better, so a timing test passes if ANY of
    `attempts` runs is inside its tolerance (the tolerances are the spec's and are not widened). A shaper that does not shape fails every run."""
    def deco(fn):
        async def wrapper(self):
            for k in range(attempts):
                try:
                    return await fn(self)
                except AssertionError:
                    if k == attempts - 1:
                        raise
                    await asyncio.sleep(0.5)           # let a burst of other work on the machine (a compiler) pass
        wrapper.__name__ = fn.__name__
        return wrapper
    return deco


HOME, FAR, THIN = S.PROFILES["HOME"], S.PROFILES["FAR"], S.PROFILES["THIN"]


class Sink:
    """A stand-in for a node: records (arrival time, bytes) of everything it receives; `reply` bytes are sent back on request."""

    def __init__(self):
        self.arrivals = []          # (monotonic time, nbytes)
        self.received = 0
        self.writers = []
        self.server = None
        self.port = 0

    async def start(self):
        self.server = await asyncio.start_server(self._handle, "127.0.0.1", 0)
        self.port = self.server.sockets[0].getsockname()[1]

    async def _handle(self, reader, writer):
        self.writers.append(writer)
        try:
            while True:
                d = await reader.read(65536)
                if not d:
                    break
                self.arrivals.append((time.monotonic(), len(d)))
                self.received += len(d)
        except ConnectionError:
            pass

    async def stop(self):
        self.server.close()
        for w in self.writers:
            w.close()


class Rig:
    """sink <- shaper front <- clients"""

    def __init__(self, profile, seed=1, segment=S.SEGMENT_DEFAULT, stats=None):
        self.profile, self.seed, self.segment, self.stats = profile, seed, segment, stats
        self.sink = Sink()

    async def __aenter__(self):
        await self.sink.start()
        self.shaper = S.Shaper([f"127.0.0.1:0=127.0.0.1:{self.sink.port}"], self.profile, self.stats, self.seed, self.segment)
        await self.shaper.start()
        self.port = self.shaper.fronts[0].listen_port
        return self

    async def __aexit__(self, *exc):
        await self.shaper.stop()
        await self.sink.stop()

    async def connect(self):
        return await asyncio.open_connection("127.0.0.1", self.port)


def throughput_bps(arrivals, skip_first=0):
    """bits per second between the first and last arrival (the delay cancels out of that interval)."""
    arrivals = arrivals[skip_first:]
    nbytes = sum(n for _, n in arrivals[1:])
    return nbytes * 8.0 / (arrivals[-1][0] - arrivals[0][0])


async def send_all(writer, nbytes, chunk=65536):
    sent = 0
    buf = b"\xa5" * chunk
    while sent < nbytes:
        n = min(chunk, nbytes - sent)
        writer.write(buf[:n])
        await writer.drain()
        sent += n
    return sent


async def wait_received(sink, nbytes, timeout=60.0):
    end = time.monotonic() + timeout
    while sink.received < nbytes:
        if time.monotonic() > end:
            raise AssertionError(f"sink got {sink.received} of {nbytes} bytes")
        await asyncio.sleep(0.005)


class OneWayDelay(unittest.IsolatedAsyncioTestCase):
    @timing()
    async def test_to_node_delay_matches_the_profile(self):
        d = HOME.delay_s
        tol = 0.002 + 0.05 * d
        async with Rig(HOME) as rig:
            r, w = await rig.connect()
            samples = []
            for k in range(15):
                t0 = time.monotonic()
                w.write(b"x" * 100)
                await w.drain()
                await wait_received(rig.sink, 100 * (k + 1))
                samples.append(rig.sink.arrivals[-1][0] - t0)
                await asyncio.sleep(0.01)
            med = min(samples)
            self.assertAlmostEqual(med, d, delta=tol, msg=f"best of {len(samples)}: {med * 1000:.2f} ms vs {d * 1000:.1f} ms +/- {tol * 1000:.2f}")
            w.close()

    @timing()
    async def test_from_node_delay_matches_the_profile(self):
        d = FAR.delay_s
        tol = 0.002 + 0.05 * d
        profile = replace(FAR, loss=0.0)                # delay only: a lost segment is a different test
        async with Rig(profile) as rig:
            r, w = await rig.connect()
            w.write(b"hello")                           # makes the shaper open its link to the sink
            await w.drain()
            await wait_received(rig.sink, 5)
            samples = []
            for _ in range(15):
                t0 = time.monotonic()
                rig.sink.writers[0].write(b"y" * 100)
                await asyncio.wait_for(r.readexactly(100), 5)
                samples.append(time.monotonic() - t0)
            med = min(samples)
            self.assertAlmostEqual(med, d, delta=tol, msg=f"best of {len(samples)}: {med * 1000:.2f} ms vs {d * 1000:.1f} ms +/- {tol * 1000:.2f}")
            w.close()

    @timing()
    async def test_lan_adds_no_measurable_delay(self):
        async with Rig(S.PROFILES["LAN"]) as rig:
            r, w = await rig.connect()
            best = 1.0
            for k in range(9):
                t0 = time.monotonic()
                w.write(b"z" * 10)
                await w.drain()
                await wait_received(rig.sink, 10 * (k + 1))
                best = min(best, rig.sink.arrivals[-1][0] - t0)
            self.assertLess(best, 0.002 + 0.005)       # the relay itself: well under 7 ms on loopback
            w.close()


class Rate(unittest.IsolatedAsyncioTestCase):
    @timing()
    async def test_one_connection_gets_the_download_rate(self):
        r_bps = HOME.down_bps
        total = 10_000_000
        async with Rig(HOME) as rig:
            _, w = await rig.connect()
            await send_all(w, total)
            await wait_received(rig.sink, total)
            got = throughput_bps(rig.sink.arrivals)
            self.assertAlmostEqual(got / r_bps, 1.0, delta=0.10, msg=f"{got / 1e6:.2f} Mbit/s vs {r_bps / 1e6:.0f}")
            w.close()

    @timing()
    async def test_two_connections_share_one_download_bucket(self):
        profile = replace(HOME, down_bps=40e6, delay_s=0.0)
        each = 2_500_000
        async with Rig(profile) as rig:
            c1, c2 = await rig.connect(), await rig.connect()
            await asyncio.gather(send_all(c1[1], each), send_all(c2[1], each))
            await wait_received(rig.sink, 2 * each)
            got = throughput_bps(rig.sink.arrivals)
            self.assertAlmostEqual(got / profile.down_bps, 1.0, delta=0.10, msg=f"{got / 1e6:.2f} Mbit/s in total vs {profile.down_bps / 1e6:.0f}")
            self.assertLess(got, 1.5 * profile.down_bps, "two links must not get r each")
            c1[1].close()
            c2[1].close()

    @timing()
    async def test_the_upload_bucket_of_the_thin_profile(self):
        profile = replace(THIN, delay_s=0.0)
        total = 250_000                                  # 1.0 s at 2 Mbit/s
        async with Rig(profile) as rig:
            r, w = await rig.connect()
            w.write(b"hi")
            await w.drain()
            await wait_received(rig.sink, 2)
            t0 = time.monotonic()
            rig.sink.writers[0].write(b"u" * total)
            await asyncio.wait_for(r.readexactly(total), 30)
            took = time.monotonic() - t0
            want = total * 8.0 / profile.up_bps
            self.assertAlmostEqual(took / want, 1.0, delta=0.10, msg=f"{took:.3f} s vs {want:.3f} s")
            w.close()


class Loss(unittest.IsolatedAsyncioTestCase):
    async def test_loss_count_is_inside_its_binomial_99_percent_interval(self):
        p = 0.02
        profile = replace(S.PROFILES["LAN"], name="LOSSY", loss=p)
        async with Rig(profile, seed=7) as rig:
            _, w = await rig.connect()
            total = 3_000_000
            await send_all(w, total)
            await wait_received(rig.sink, total)
            conn = rig.shaper.conns[0]
            n, lost = conn.to_node_segments, conn.to_node_lost
            self.assertGreater(n, 1000)
            half = 2.576 * math.sqrt(n * p * (1 - p))
            self.assertTrue(n * p - half <= lost <= n * p + half, f"{lost} lost of {n}, want {n * p:.1f} +/- {half:.1f}")
            self.assertEqual(rig.sink.received, total, "loss delays a segment; it never removes a byte")
            w.close()

    @timing()
    async def test_a_lost_segment_arrives_a_round_trip_late_and_in_order(self):
        profile = replace(S.PROFILES["LAN"], name="ALWAYS", delay_s=0.020, loss=0.999999)
        async with Rig(profile, seed=3) as rig:
            _, w = await rig.connect()
            w.write(b"w")                                  # warm-up: lets the shaper open its link to the sink before the timed probe
            await w.drain()
            await wait_received(rig.sink, 1)
            t0 = time.monotonic()
            w.write(b"a" * 10)
            await w.drain()
            await wait_received(rig.sink, 11)
            took = rig.sink.arrivals[-1][0] - t0           # the sink's own arrival stamp, not the poll that noticed it
            want = 0.020 + 2 * 0.020                       # one-way delay + the round-trip penalty
            self.assertAlmostEqual(took, want, delta=0.002 + 0.05 * want)
            w.close()

    async def test_far_profile_declares_a_tenth_of_a_percent(self):
        self.assertEqual((FAR.delay_s, FAR.down_bps, FAR.loss), (0.100, 20e6, 0.001))


class Counters(unittest.IsolatedAsyncioTestCase):
    async def test_counters_equal_the_bytes_sent_in_both_directions(self):
        with tempfile.TemporaryDirectory() as d:
            stats = os.path.join(d, "shaper.json")
            profile = replace(HOME, delay_s=0.005, down_bps=0.0)
            async with Rig(profile, stats=stats) as rig:
                r, w = await rig.connect()
                await send_all(w, 123_457)
                await wait_received(rig.sink, 123_457)
                rig.sink.writers[0].write(b"q" * 54_321)
                await asyncio.wait_for(r.readexactly(54_321), 5)
                w.close()
                await asyncio.sleep(0.2)
            data = json.load(open(stats))                # written at stop
            self.assertEqual(data["state"], "stopped")
            self.assertEqual(data["profile"]["name"], "HOME")
            c = data["connections"][0]
            self.assertEqual((c["to_node_bytes"], c["from_node_bytes"]), (123_457, 54_321))
            self.assertEqual(data["fronts"][0]["to_node_bytes"], 123_457)
            self.assertEqual(data["fronts"][0]["from_node_bytes"], 54_321)

    async def test_two_connections_are_two_counted_links(self):
        async with Rig(S.PROFILES["LAN"]) as rig:
            c1, c2 = await rig.connect(), await rig.connect()
            await send_all(c1[1], 1000)
            await send_all(c2[1], 2000)
            await wait_received(rig.sink, 3000)
            await asyncio.sleep(0.05)
            self.assertEqual(sorted(c.to_node_bytes for c in rig.shaper.conns), [1000, 2000])
            c1[1].close()
            c2[1].close()


class ProfilesAndArguments(unittest.TestCase):
    def test_the_profile_table_is_the_rooms(self):
        self.assertEqual(set(S.PROFILES), {"LAN", "HOME", "FAR", "THIN"})
        self.assertEqual((HOME.delay_s, HOME.down_bps), (0.025, 50e6))
        self.assertEqual((THIN.delay_s, THIN.down_bps, THIN.up_bps), (0.050, 10e6, 2e6))       # D-822 Q-2: 10 Mbit down, 2 up, 50 ms
        self.assertEqual((S.PROFILES["LAN"].delay_s, S.PROFILES["LAN"].down_bps, S.PROFILES["LAN"].loss), (0.0, 0.0, 0.0))

    def test_the_node_time_budgets_pin_the_thin_profile(self):
        """Story 16.29 (D-823): `time_budgets.rs` names the slowest supported link; it must be THIN of the table above, read from the Rust source."""
        src = (Path(__file__).resolve().parents[2] / "node/applications/agc_node/src/time_budgets.rs").read_text()

        def const(name):
            m = re.search(rf"pub const {name}: u64 = ([0-9_]+);", src)
            self.assertIsNotNone(m, f"{name} is not in time_budgets.rs")
            return int(m.group(1).replace("_", ""))

        self.assertEqual(const("SLOWEST_LINK_DOWN_BPS"), THIN.down_bps)
        self.assertEqual(const("SLOWEST_LINK_UP_BPS"), THIN.up_bps)
        self.assertEqual(const("SLOWEST_LINK_DELAY_MS") / 1000.0, THIN.delay_s)

    def test_a_profile_name_is_case_insensitive_and_an_unknown_one_fails_by_name(self):
        self.assertIs(S.profile_by_name("home"), HOME)
        with self.assertRaisesRegex(ValueError, "unknown profile 'MOON'"):
            S.profile_by_name("MOON")

    def test_a_front_must_be_listen_equals_target(self):
        self.assertEqual(S.parse_front("192.0.2.24:28200=127.0.0.1:28203"), (("192.0.2.24", 28200), ("127.0.0.1", 28203)))
        with self.assertRaises(ValueError):
            S.parse_front("28200")
        with self.assertRaises(ValueError):
            S.parse_front("a:notaport=127.0.0.1:1")

    def test_two_fronts_on_one_address_are_refused(self):
        with self.assertRaisesRegex(ValueError, "two fronts listen on"):
            S.Shaper(["127.0.0.1:9000=127.0.0.1:1", "127.0.0.1:9000=127.0.0.1:2"], HOME)

    def test_the_bucket_serialises(self):
        b = S.Bucket(8_000_000)                          # 1 MB/s
        self.assertEqual(b.reserve(1_000_000, 10.0), 11.0)
        self.assertEqual(b.reserve(500_000, 10.0), 11.5)  # queued behind the first
        self.assertEqual(b.reserve(1, 20.0), 20.0 + 8 / 8_000_000)   # idle again: starts now
        self.assertEqual(S.Bucket(0).reserve(10**9, 5.0), 5.0)       # 0 = unlimited

    def test_cli_rejects_no_fronts_and_a_bad_profile(self):
        with self.assertRaises(SystemExit):
            S.main([])
        self.assertEqual(S.main(["--front", "127.0.0.1:1=127.0.0.1:2", "--profile", "MOON"]), 2)


if __name__ == "__main__":
    unittest.main()
