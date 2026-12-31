#!/usr/bin/env python3
"""Story 4.8 T1 (D-42, D-822): the user-space link shaper. Standard library only (asyncio); Python 3.9+.

One process per host fronts that host's nodes. For every `--front <listen>=<target>` pair it listens on <listen> (the address the node
ADVERTISES) and relays each accepted connection to <target> (the node's real listener, on 127.0.0.1). Every accepted connection is one peer
link with its own delay queues in both directions. Per connection and direction a byte stream is read in chunks of at most `--read-size` bytes (16,384) and each chunk is:

  1. read, stamped with its arrival time (a bounded queue gives the sender back-pressure);
  2. charged to a rate bucket (stage 1): `to_node` bytes to the fronted node's DOWNLOAD bucket, `from_node` bytes to its UPLOAD bucket.
     A bucket is ONE per node and direction, shared by all that node's connections, so two peers together get r, not 2r;
  3. held until `arrival-or-bucket-finish + one-way delay` (stage 2), plus a retransmission penalty when it is "lost", then written.

Delivery is always in order and complete: loss is modelled as TCP sees it (a segment arrives late), never as a dropped byte, because a
byte stream with a hole would not be TCP. Loss is DRAWN per `--segment` (1,460 B) unit of a chunk; a chunk with any lost unit is delayed whole, by `max(2 x delay, LOSS_MIN_PENALTY_S)`, about one round trip.

WHAT IT CANNOT SEE (Jean: "a shaper measures a shaper unless you say what it can't see"; docs/research/relay-measurements.md repeats this):
  * a node's shared UPLINK across the links it DIALS: bytes it sends out on a connection it opened pass through the OTHER node's shaper
    and are charged to that node's download bucket, not to this node's upload bucket. The upload bucket here covers only the replies on
    connections this node ACCEPTED;
  * queueing in the kernel, congestion control as a router would provoke it, a router's drop policy, or the real LAN underneath
    (Wi-Fi, 1.5-10 ms round trips measured 2026-11-15);
  * the cost of the relay itself (one Python process adds some microseconds a segment; the tests bound it).
`tc netem` in Docker on the server is the cross-check that bounds these (Story 4.8 T5).

Counters: a JSON file (`--stats`, rewritten atomically every second and at exit) with, per connection, `to_node_bytes`, `from_node_bytes`,
`to_node_segments`, `from_node_segments`, `to_node_lost`, `from_node_lost`; a per-front total; the profile. A shaper that dies exits non-zero
and leaves `"state": "dead"` / its last stats; the harness fails a leg by name (`shaper on <host>:<port> died`) when it is not running.

  python3 testnet/scripts/link_shaper.py --profile HOME --stats run/shaper.json \\
      --front 192.0.2.24:28200=127.0.0.1:28203 --front 192.0.2.24:28210=127.0.0.1:28213
"""
from __future__ import annotations

import argparse
import asyncio
import json
import os
import random
import signal
import sys
import time
from dataclasses import dataclass, replace
from typing import Dict, List, Optional, Tuple

SEGMENT_DEFAULT = 1460              # the unit loss is drawn per (one TCP segment)
READ_DEFAULT = 16384                # what one read takes: several units move together, so the relay's own CPU stays small
QUEUE_SEGMENTS = 64                 # a bounded read queue per connection and direction: the sender is slowed when the shaper is behind
BURST_S = 0.004                     # stage 1 may run this far ahead of its bucket before it waits (a timer wakes at ~1 ms: one sleep a segment would cap the rate)
LOSS_MIN_PENALTY_S = 0.010          # a retransmission never costs less than this, even on a zero-delay link


@dataclass(frozen=True)
class Profile:
    """One link profile. `delay_s` is ONE-WAY, per direction. `down_bps` is the fronted node's download rate, `up_bps` its upload rate on the
    connections it accepted; 0 means unlimited. `loss` is the probability a segment is lost (delayed by a round trip)."""
    name: str
    delay_s: float = 0.0
    down_bps: float = 0.0
    up_bps: float = 0.0
    loss: float = 0.0


MBIT = 1_000_000.0
# THE profile table: the only place a profile's numbers are written (Story 4.8, Boundaries "Link profiles" and the room's Q-2 ruling, D-822).
# [ESTIMATE]s the record states with every figure. HOME's 10 Mbit/s UPLOAD belongs to the netem leg only: the shaper cannot see a node's whole uplink.
PROFILES: Dict[str, Profile] = {
    "LAN": Profile("LAN"),                                                                    # the floor: no shaping
    "HOME": Profile("HOME", delay_s=0.025, down_bps=50 * MBIT),                               # 25 ms one way, 50 Mbit/s down
    "FAR": Profile("FAR", delay_s=0.100, down_bps=20 * MBIT, loss=0.001),                     # 100 ms one way, 20 Mbit/s down, 0.1 % loss
    "THIN": Profile("THIN", delay_s=0.050, down_bps=10 * MBIT, up_bps=2 * MBIT),              # D-822 Q-2: 10 down, 2 up, 50 ms (asymmetric)
}


def profile_by_name(name: str) -> Profile:
    try:
        return PROFILES[name.upper()]
    except KeyError:
        raise ValueError(f"unknown profile {name!r}: one of {', '.join(PROFILES)}") from None


class Bucket:
    """A serialising rate limiter shared by every connection of one node and direction: `reserve(n)` returns the monotonic time at which the
    n bytes have finished crossing a link of `rate_bps` after everything reserved before them."""

    def __init__(self, rate_bps: float):
        self.rate_bps = rate_bps
        self.free_at = 0.0

    def reserve(self, nbytes: int, now: float) -> float:
        if self.rate_bps <= 0:
            return now
        start = max(now, self.free_at)
        self.free_at = start + nbytes * 8.0 / self.rate_bps
        return self.free_at


class ConnStats:
    __slots__ = ("id", "listen", "target", "peer", "opened", "closed", "to_node_bytes", "from_node_bytes", "to_node_segments",
                 "from_node_segments", "to_node_lost", "from_node_lost")

    def __init__(self, cid: int, listen: str, target: str, peer: str):
        self.id, self.listen, self.target, self.peer = cid, listen, target, peer
        self.opened, self.closed = time.time(), None
        self.to_node_bytes = self.from_node_bytes = 0
        self.to_node_segments = self.from_node_segments = 0
        self.to_node_lost = self.from_node_lost = 0

    def as_dict(self) -> dict:
        return {"id": self.id, "listen": self.listen, "target": self.target, "peer": self.peer, "opened": self.opened, "closed": self.closed,
                "to_node_bytes": self.to_node_bytes, "from_node_bytes": self.from_node_bytes,
                "to_node_segments": self.to_node_segments, "from_node_segments": self.from_node_segments,
                "to_node_lost": self.to_node_lost, "from_node_lost": self.from_node_lost}


class Front:
    def __init__(self, listen_host: str, listen_port: int, target_host: str, target_port: int, profile: Profile, reverse: bool = False):
        self.listen_host, self.listen_port, self.target_host, self.target_port = listen_host, listen_port, target_host, target_port
        # `reverse` (Story 27.6): the node with the profiled link is the one that DIALS through this front, so the bytes into the target are
        # its upload and the replies are its download.
        down, up = (profile.up_bps, profile.down_bps) if reverse else (profile.down_bps, profile.up_bps)
        self.down = Bucket(down)       # ONE per node: the download bucket every peer link of this node draws from
        self.up = Bucket(up)
        self.server: Optional[asyncio.AbstractServer] = None

    @property
    def listen(self) -> str:
        return f"{self.listen_host}:{self.listen_port}"

    @property
    def target(self) -> str:
        return f"{self.target_host}:{self.target_port}"


def split_hostport(text: str) -> Tuple[str, int]:
    host, sep, port = text.rpartition(":")
    if not sep:
        host, port = "127.0.0.1", text
    if not port.isdigit() or not 0 <= int(port) <= 65535:
        raise ValueError(f"{text!r}: not host:port")
    return host or "127.0.0.1", int(port)


def parse_front(text: str) -> Tuple[Tuple[str, int], Tuple[str, int]]:
    if "=" not in text:
        raise ValueError(f"--front {text!r}: expected <listen>=<target>, e.g. 192.0.2.24:28200=127.0.0.1:28203")
    a, b = text.split("=", 1)
    return split_hostport(a), split_hostport(b)


class Shaper:
    def __init__(self, fronts: List[str], profile: Profile, stats_path: Optional[str] = None, seed: Optional[int] = None,
                 segment: int = SEGMENT_DEFAULT, clock=time.monotonic, read_size: int = READ_DEFAULT, reverse_fronts: Optional[List[str]] = None):
        if segment < 1:
            raise ValueError("--segment must be at least 1")
        seen = set()
        self.fronts: List[Front] = []
        for text, reverse in [*((t, False) for t in fronts), *((t, True) for t in reverse_fronts or [])]:
            (lh, lp), (th, tp) = parse_front(text)
            if (lh, lp) in seen:
                raise ValueError(f"two fronts listen on {lh}:{lp}")
            seen.add((lh, lp))
            self.fronts.append(Front(lh, lp, th, tp, profile, reverse))
        self.profile = profile
        self.stats_path = stats_path
        self.segment = segment
        self.read_size = max(read_size, segment)
        self.rng = random.Random(seed)
        self.clock = clock
        self.conns: List[ConnStats] = []
        self.state = "new"
        self._next_id = 0
        self._tasks: set = set()

    # ---- life cycle ------------------------------------------------------------------------------------------
    async def start(self) -> None:
        for f in self.fronts:
            f.server = await asyncio.start_server(lambda r, w, f=f: self._accept(f, r, w), f.listen_host, f.listen_port)
            if f.listen_port == 0:                      # tests ask for an OS-chosen port; record it
                f.listen_port = f.server.sockets[0].getsockname()[1]
        self.state = "running"
        self.write_stats()

    async def stop(self) -> None:
        self.state = "stopped"
        for f in self.fronts:
            if f.server:
                f.server.close()
        for t in list(self._tasks):
            t.cancel()
        await asyncio.gather(*self._tasks, return_exceptions=True)
        self.write_stats()

    def _spawn(self, coro) -> asyncio.Task:
        t = asyncio.ensure_future(coro)
        self._tasks.add(t)
        t.add_done_callback(self._tasks.discard)
        return t

    # ---- one peer link ---------------------------------------------------------------------------------------
    async def _accept(self, front: Front, reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
        peer = writer.get_extra_info("peername")
        st = ConnStats(self._next_id, front.listen, front.target, f"{peer[0]}:{peer[1]}" if peer else "?")
        self._next_id += 1
        self.conns.append(st)
        try:
            t_reader, t_writer = await asyncio.open_connection(front.target_host, front.target_port)
        except OSError:
            st.closed = time.time()
            writer.close()
            return
        pumps = [
            self._spawn(self._pump(reader, t_writer, front.down, st, "to_node")),       # a peer's bytes INTO the node: its download
            self._spawn(self._pump(t_reader, writer, front.up, st, "from_node")),       # the node's replies: its upload
        ]
        try:
            await asyncio.wait(pumps, return_when=asyncio.FIRST_COMPLETED)
            await asyncio.wait(pumps, timeout=self.profile.delay_s * 4 + 1.0)           # let the other direction drain what is in flight
        finally:
            for p in pumps:
                p.cancel()
            for w in (writer, t_writer):
                try:
                    w.close()
                except Exception:
                    pass
            st.closed = time.time()

    async def _pump(self, src: asyncio.StreamReader, dst: asyncio.StreamWriter, bucket: Bucket, st: ConnStats, direction: str) -> None:
        """Two stages joined by a queue: stage 1 reads and charges the bucket, stage 2 sleeps to the release time and writes."""
        q1: asyncio.Queue = asyncio.Queue(QUEUE_SEGMENTS)
        q2: asyncio.Queue = asyncio.Queue()
        reader_t = self._spawn(self._read(src, q1))
        rate_t = self._spawn(self._rate(q1, q2, bucket, st, direction))
        try:
            await self._write(q2, dst, st, direction)
        finally:
            reader_t.cancel()
            rate_t.cancel()
            try:
                dst.close()
            except Exception:
                pass

    async def _read(self, src: asyncio.StreamReader, q1: asyncio.Queue) -> None:
        try:
            while True:
                data = await src.read(self.read_size)
                if not data:
                    break
                await q1.put((self.clock(), data))
        except (ConnectionError, OSError):
            pass
        await q1.put(None)

    async def _rate(self, q1: asyncio.Queue, q2: asyncio.Queue, bucket: Bucket, st: ConnStats, direction: str) -> None:
        delay = self.profile.delay_s
        penalty = max(2 * delay, LOSS_MIN_PENALTY_S)
        while True:
            item = await q1.get()
            if item is None:
                await q2.put(None)
                return
            arrival, data = item
            now = self.clock()
            done = bucket.reserve(len(data), now)
            if done - now > BURST_S:                    # run ahead of the bucket by at most BURST_S: the event loop's timers are ~1 ms
                await asyncio.sleep(done - now - BURST_S)
            units = -(-len(data) // self.segment)          # TCP segments in this read
            lost = 0
            if self.profile.loss > 0:
                lost = sum(1 for _ in range(units) if self.rng.random() < self.profile.loss)
            setattr(st, f"{direction}_segments", getattr(st, f"{direction}_segments") + units)
            if lost:
                setattr(st, f"{direction}_lost", getattr(st, f"{direction}_lost") + lost)
            release = max(arrival, done) + delay + (penalty if lost else 0.0)     # a read with any lost segment arrives a round trip late, whole
            await q2.put((release, data))

    async def _write(self, q2: asyncio.Queue, dst: asyncio.StreamWriter, st: ConnStats, direction: str) -> None:
        # the bytes are counted where they are written: the counter is what crossed, not what was read
        key = f"{direction}_bytes"
        last = 0.0
        while True:
            item = await q2.get()
            if item is None:
                return
            release, data = item
            release = max(release, last)               # in order, always
            last = release
            wait = release - self.clock()
            if wait > 0:
                await asyncio.sleep(wait)
            try:
                dst.write(data)
                await dst.drain()
            except (ConnectionError, OSError):
                return
            setattr(st, key, getattr(st, key) + len(data))

    # ---- stats -----------------------------------------------------------------------------------------------
    def stats(self) -> dict:
        fronts = []
        for f in self.fronts:
            mine = [c for c in self.conns if c.listen == f.listen]
            fronts.append({"listen": f.listen, "target": f.target, "connections": len(mine),
                           "to_node_bytes": sum(c.to_node_bytes for c in mine), "from_node_bytes": sum(c.from_node_bytes for c in mine)})
        p = self.profile
        return {"state": self.state, "pid": os.getpid(), "written": time.time(),
                "profile": {"name": p.name, "delay_s": p.delay_s, "down_bps": p.down_bps, "up_bps": p.up_bps, "loss": p.loss},
                "segment": self.segment, "fronts": fronts, "connections": [c.as_dict() for c in self.conns]}

    def write_stats(self) -> None:
        if not self.stats_path:
            return
        tmp = f"{self.stats_path}.tmp{os.getpid()}"
        with open(tmp, "w") as fh:
            json.dump(self.stats(), fh)
        os.replace(tmp, self.stats_path)

    async def stats_loop(self, every: float = 1.0) -> None:
        while True:
            await asyncio.sleep(every)
            self.write_stats()


async def serve(shaper: Shaper) -> int:
    await shaper.start()
    loop = asyncio.get_running_loop()
    stop = asyncio.Event()
    for sig in (signal.SIGINT, signal.SIGTERM):
        loop.add_signal_handler(sig, stop.set)
    ticker = asyncio.ensure_future(shaper.stats_loop())
    print(f"link_shaper: profile {shaper.profile.name}, {len(shaper.fronts)} front(s): "
          + ", ".join(f"{f.listen} -> {f.target}" for f in shaper.fronts), flush=True)
    await stop.wait()
    ticker.cancel()
    await shaper.stop()
    return 0


def main(argv: Optional[List[str]] = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--front", action="append", default=[], metavar="LISTEN=TARGET", help="host:port to advertise = host:port of the node (repeatable)")
    ap.add_argument("--reverse-front", action="append", default=[], metavar="LISTEN=TARGET",
                    help="as --front, for a node that DIALS through the shaper: its upload and download are the profile's (repeatable)")
    ap.add_argument("--profile", default="LAN", help=f"one of {', '.join(PROFILES)} (default LAN: relay and count, shape nothing)")
    ap.add_argument("--delay-ms", type=float, default=None, help="override the profile's one-way delay")
    ap.add_argument("--down-mbit", type=float, default=None, help="override the profile's download rate (0 = unlimited)")
    ap.add_argument("--up-mbit", type=float, default=None, help="override the profile's upload rate (0 = unlimited)")
    ap.add_argument("--loss", type=float, default=None, help="override the profile's loss probability")
    ap.add_argument("--segment", type=int, default=SEGMENT_DEFAULT, help="bytes per loss draw (one TCP segment)")
    ap.add_argument("--read-size", type=int, default=READ_DEFAULT, help="bytes per read (a chunk is what is queued, charged and delayed)")
    ap.add_argument("--stats", default=None, help="JSON counters file, rewritten every second and at exit")
    ap.add_argument("--seed", type=int, default=None)
    ap.add_argument("--list-profiles", action="store_true")
    a = ap.parse_args(argv)
    if a.list_profiles:
        print(json.dumps({k: vars(v) for k, v in PROFILES.items()}, indent=1))
        return 0
    if not a.front:
        ap.error("at least one --front is required")
    try:
        prof = profile_by_name(a.profile)
        if a.delay_ms is not None:
            prof = replace(prof, delay_s=a.delay_ms / 1000.0)
        if a.down_mbit is not None:
            prof = replace(prof, down_bps=a.down_mbit * MBIT)
        if a.up_mbit is not None:
            prof = replace(prof, up_bps=a.up_mbit * MBIT)
        if a.loss is not None:
            if not 0.0 <= a.loss < 1.0:
                raise ValueError("--loss must be in [0, 1)")
            prof = replace(prof, loss=a.loss)
        shaper = Shaper(a.front, prof, a.stats, a.seed, a.segment, read_size=a.read_size, reverse_fronts=a.reverse_front)
    except ValueError as e:
        print(f"link_shaper: {e}", file=sys.stderr)
        return 2
    try:
        return asyncio.run(serve(shaper))
    except OSError as e:
        print(f"link_shaper: cannot listen: {e}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
