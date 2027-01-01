#!/usr/bin/env python3
"""The long rehearsal on a made-up network and a made-up clock: every limit is shown passing and failing, every planted fault is shown caught, and no
node is started.

    python3 testnet/scripts/test_long_rehearsal.py

The samples the judge reads here are written by the runner's own loop over `FakeWorld`, which stands where the machine stands.
NOT tested here, because it needs the real programs: `World`'s readings of a real node, miner and monerod, and a whole run.
"""
import copy
import gzip
import io
import json
import math
import os
import signal
import sys
import tempfile
import threading
import time
import unittest
import urllib.error
import urllib.request
from contextlib import redirect_stdout
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import long_judge as J  # noqa: E402
import long_rehearsal as L  # noqa: E402
import monero_relay as M  # noqa: E402

FLOOR, BLOCK, SHA = 60_000, 60, J.limits_sha()


class FakeWorld:
    """Ten nodes, one miner and a monerod, as `World` reports them. A block takes target / rate seconds, with no chance in it."""

    def __init__(self, nodes=10, server_hps=900.0, joiner_hps=600.0, plan=()):
        self.n, self.server_hps, self.joiner_hps = nodes, server_hps, joiner_hps
        self.wall, self.boot = 1_800_000_000.0, 5_000.0
        self.stamps = {1: self.wall}          # height -> the time its template was made; the last is the block being mined
        self.targets, self.who, self.done_work, self.share = {1: FLOOR}, {}, 0.0, 0.0
        self.reported, self.sent = 0, 0
        self.stalled = self.stopped = self.split = False
        self.down: set = set()
        self.monero_height, self.seed, self.joined = 100, "a" * 64, False
        self.acted = []
        self.ident_shift, self.panics, self.bans = {}, {}, {}
        self.rss = lambda i, t: 500.0
        self.fds = lambda i, t: 100
        self.disk = lambda t: 1000.0
        self.logs = lambda t: 50.0
        self.started = self.boot

    def now(self):
        return self.wall, self.boot

    def hps(self):
        return 0.0 if self.stopped else self.server_hps + (self.joiner_hps if self.joined else 0.0)

    def target(self):
        return max(FLOOR, int(self.hps() * BLOCK))

    def sleep(self, s):
        self.wall += s
        self.boot += s
        left = s
        while left > 0 and self.hps():
            h = max(self.stamps)
            need = self.targets[h] - self.done_work
            if need > left * self.hps():
                self.done_work += left * self.hps()
                break
            left -= need / self.hps()
            self.done_work = 0.0
            self.share += self.joiner_hps / self.hps() if self.joined else 0.0
            self.who[h], self.share = ("other", self.share - 1) if self.share >= 1 else ("server", self.share)
            self.stamps[h + 1] = self.wall - left
            self.targets[h + 1] = self.target()
            if not self.stalled:
                self.monero_height += 1

    def height(self):
        return max(self.stamps) - 1

    def tick(self):
        pass

    def act(self, action, plant, lasts):
        name = action["name"]
        self.acted.append((name, action.get("window"), lasts))
        if name.startswith("stall_"):
            self.stalled = name == "stall_begin"
        elif name == "key_push":
            self.seed, self.monero_height = "b" * 64, self.monero_height + 2200
        elif name.startswith("window_"):
            self.joined = name == "window_open" and self.joiner_hps > 0
        elif plant == "stop-node":
            self.down.add(9)
        elif plant == "split":
            self.split = name == "plant"
        elif plant == "stall-miner":
            self.stopped = name == "plant"
        return True

    def program(self):
        return {"agc_miner": "m" * 64, "monerod": "d" * 64}

    def sample(self):
        t = self.boot - self.started
        tip = self.height()
        rows = []
        for i in range(self.n):
            up = i not in self.down
            far = self.split and i >= self.n // 2
            mine = tip - 10 if far else tip
            rows.append({"i": i, "id": f"{100 + i}:{self.ident_shift.get(i, 1)}" if up else None, "program": "n" * 64 if up else None,
                         "genesis": "g" * 64 if up else None, "tip": [mine, f"{mine}{'x' if far else ''}"] if up else None,
                         "common": ("y" if far else "z") * 64 if up else None, "rss_mb": self.rss(i, t), "fds": self.fds(i, t),
                         "panics": self.panics.get(i, []), "bans": self.bans.get(i, []), "drops": {"mempool.no_permit": 0}})
        blocks = [[h, int(self.stamps[h])] for h in sorted(self.stamps) if self.reported - 12 < h <= tip]
        self.reported = tip
        matured = [[h, self.who[h]] for h in range(max(1, self.sent + 1), tip - 5)]
        self.sent = max(self.sent, tip - 6)
        solved = [h for h, _ in blocks if self.who.get(h) == "server"]
        return {"nodes": rows,
                "others": {"monerod": {"id": "1:1", "rss_mb": 300.0, "fds": 40}, "miner": {"id": "2:1"}, "relay": {"id": "3:1"}},
                "monero": {"height": self.monero_height, "seed": self.seed}, "program": self.program(), "settings": "s" * 64, "limits": SHA,
                "disk_mb": self.disk(t), "log_mb": self.logs(t), "tip": tip, "blocks": blocks, "mined": matured,
                "solves": [[h, self.targets[h], self.targets[h], self.targets[h] / self.server_hps] for h in solved[-5:]],
                "targets": [[h, self.targets[h]] for h, _ in blocks], "miner_panics": []}

    def finish(self):
        return {"chain": {"ok": True, "why": "one hash at every height"}, "l5": {"status": "pass", "measured": {"height": self.height()}}}


def meta(world, form="short", plant=None, **over):
    return {"form": form, "plant": plant, "nodes": world.n, "nodes_why": "", "rate_at_start": world.server_hps, "floor": FLOOR, "block_time_s": BLOCK,
            "epoch_blocks": 1440, "windows": len(L.PLANS[form]["windows"]), "program": {"agc_node": "n" * 64, **world.program()},
            "settings": "s" * 64, "limits": SHA, "genesis": "g" * 64, "city_award": "the city keys are placeholders", **over}


def simulate(form="short", plant=None, world=None, **over):
    """The records of a whole run of the runner's own loop over a made-up network."""
    world = world or FakeWorld()
    with tempfile.TemporaryDirectory() as d, redirect_stdout(io.StringIO()), mock.patch.object(L.os, "fsync"):
        log = L.Samples(Path(d) / "samples.jsonl", world)
        first = log.append("meta", meta(world, form, plant, **over))
        duration = J.load_limits(form)["min_hours"] * 3600
        ended = L.drive(world, log, first, L.plan_of(form, plant), duration, set())
        if ended == "complete":
            log.append("final", world.finish())
        return J.read_samples(log.path), ended


HEALTHY: dict = {}


def healthy(form="short"):
    """A copy of a healthy run's records, made once."""
    if form not in HEALTHY:
        HEALTHY[form] = simulate(form)[0]
    return copy.deepcopy(HEALTHY[form])


def samples(records):
    return [r for r in records if r["kind"] == "sample"]


def event(records, name, window=None):
    return next(r for r in records if r["kind"] == "event" and r["name"] == name and r.get("window") == window)


def elapsed(records, r):
    return r["boot"] - records[0]["boot"]


def judge(records, **change):
    limits = {**J.load_limits(records[0]["form"]), **change}
    return J.judge(records, limits, SHA)


def check(records, name, **change):
    return next(c for c in judge(records, **change)["checks"] if c["name"] == name)


class Verdicts(unittest.TestCase):
    def assert_verdict(self, records, name, verdict, words="", **change):
        c = check(records, name, **change)
        self.assertEqual(c["verdict"], verdict, c["why"])
        self.assertIn(words, c["why"])
        return c


class Healthy(Verdicts):
    def test_a_healthy_short_run_passes_and_says_what_it_did_not_measure(self):
        report = judge(healthy())
        self.assertEqual(report["verdict"], J.PASSED, J.text_of(report))
        self.assertEqual(report["failed"], [])
        # the made-up second miner makes the difficulty rise in the window; the floor holds otherwise, so nothing stays above it for long
        self.assertEqual(report["not_measured"], ["above_floor_block_time", "city_award"])

    def test_a_healthy_long_run_passes(self):
        report = judge(healthy("long"))
        self.assertEqual(report["verdict"], J.PASSED, J.text_of(report))
        self.assertEqual(report["not_measured"], ["above_floor_block_time", "city_award"])
        self.assertGreaterEqual(report["hours"], 48)

    def test_nobody_joining_is_not_exercised_and_never_a_failure(self):
        records, _ = simulate(world=FakeWorld(joiner_hps=0))
        c = self.assert_verdict(records, "window_1", J.NOT_MEASURED, "not exercised")
        self.assertNotIn("false_alarm", c)
        self.assertEqual(judge(records)["verdict"], J.PASSED)

    def test_what_was_not_measured_is_never_a_pass(self):
        records = healthy()
        for s in samples(records):
            s["solves"] = []
        report = judge(records)
        self.assertEqual(report["verdict"], J.NOT_MEASURED, J.text_of(report))
        self.assertIn("miner_rate", report["not_measured_that_must_be"])
        self.assertIn("block time (neither on the floor nor above it)", report["not_measured_that_must_be"])

    def test_every_check_has_a_verdict_of_the_three(self):
        for records in ([{**healthy()[0]}], healthy()[:3]):
            report = judge(records)
            self.assertEqual({c["verdict"] for c in report["checks"]} - {J.PASSED, J.FAILED, J.NOT_MEASURED}, set())
            self.assertEqual(report["verdict"], J.NOT_MEASURED, J.text_of(report))

    def test_a_samples_file_can_be_judged_again_also_packed(self):
        records = healthy()
        with tempfile.TemporaryDirectory() as d:
            plain, packed = Path(d) / "s.jsonl", Path(d) / "s.jsonl.gz"
            text = "".join(json.dumps(r) + "\n" for r in records)
            plain.write_text(text + '{"kind": "sam')
            with gzip.open(packed, "wt") as f:
                f.write(text)
            for path in (plain, packed):
                with redirect_stdout(io.StringIO()) as out:
                    self.assertEqual(J.main([str(path)]), 0)
                self.assertTrue(out.getvalue().startswith("passed"))


class EachLimitCanFail(Verdicts):
    def test_duration(self):
        short_of_it = [r for r in healthy() if r["kind"] == "meta" or elapsed(healthy(), r) < 2 * 3600]
        self.assert_verdict(short_of_it, "duration", J.NOT_MEASURED, "of 3 h")
        holed = [r for r in healthy() if r["kind"] != "sample" or not 3600 < elapsed(healthy(), r) < 4200]
        self.assert_verdict(holed, "duration", J.NOT_MEASURED, "nobody watched")

    def test_a_node_down_for_one_second(self):
        records = healthy()
        samples(records)[50]["nodes"][4]["tip"] = None
        self.assert_verdict(records, "nodes_up", J.FAILED, "node 4 did not answer")
        records = healthy()
        samples(records)[50]["nodes"].pop(7)
        self.assert_verdict(records, "nodes_up", J.FAILED, "node 7 did not run")

    def test_a_restart_and_a_panic(self):
        records = healthy()
        samples(records)[50]["nodes"][3]["id"] = "999:2"
        self.assert_verdict(records, "no_crash", J.FAILED, "node 3")
        records = healthy()
        samples(records)[50]["others"]["miner"] = {"id": None}
        self.assert_verdict(records, "no_crash", J.FAILED, "miner")
        records = healthy()
        samples(records)[50]["nodes"][3]["panics"] = ["thread 'x' panicked at src/a.rs"]
        self.assert_verdict(records, "no_crash", J.FAILED, "panic line")

    def test_a_ban_of_an_honest_peer(self):
        records = healthy()
        samples(records)[50]["nodes"][3]["bans"] = ["peer ab was banned for BadBlock"]
        self.assert_verdict(records, "no_ban", J.FAILED, "node 3")

    def test_one_genesis_and_one_program(self):
        for key in ("program", "genesis"):
            records = healthy()
            samples(records)[50]["nodes"][3][key] = "f" * 64
            self.assert_verdict(records, "one_genesis_one_program", J.FAILED)

    def test_a_change_of_program_settings_genesis_or_limits_makes_the_run_void(self):
        def all_nodes(key):
            def change(records):
                for s in samples(records)[50:]:
                    for n in s["nodes"]:
                        n[key] = "f" * 64
            return change

        changes = {"agc_node": all_nodes("program"), "genesis": all_nodes("genesis"),
                   "agc_miner": lambda r: samples(r)[50]["program"].update(agc_miner="f" * 64),
                   "settings": lambda r: samples(r)[50].update(settings="f" * 64),
                   "limits": lambda r: samples(r)[50].update(limits="f" * 64)}
        for word, change in changes.items():
            records = healthy()
            change(records)
            report = judge(records)
            self.assertEqual(report["verdict"], J.NOT_MEASURED, word)
            self.assertIn(word, report["void"])
        records = healthy()
        records[0]["limits"] = "0" * 64
        self.assertIn("limits file", judge(records)["void"])

    def test_the_loop_stops_at_a_change(self):
        world = FakeWorld()
        real = world.sample
        world.sample = lambda: {**real(), "settings": "f" * 64} if world.boot - world.started > 600 else real()
        records, ended = simulate(world=world)
        self.assertTrue(ended.startswith("void: the settings changed"), ended)
        self.assertLess(elapsed(records, samples(records)[-1]), 700)

    def test_one_chain_at_end(self):
        records = healthy()
        records[-1]["chain"] = {"ok": False, "why": "nodes report different tip hashes"}
        self.assert_verdict(records, "one_chain_at_end", J.FAILED)
        self.assert_verdict(records[:-1], "one_chain_at_end", J.NOT_MEASURED)

    def test_a_split_that_lasts(self):
        records = healthy()
        for s in samples(records)[50:57]:
            s["nodes"][2]["common"] = "q" * 64
        self.assert_verdict(records, "splits", J.FAILED, "the longest 420 s")
        records = healthy()
        for s in samples(records)[50:53]:
            s["nodes"][2]["tip"] = [s["tip"] - 4, "x"]
        self.assert_verdict(records, "splits", J.PASSED, "1 time(s) apart, the longest 180 s")
        self.assert_verdict(records, "splits", J.FAILED, max_split_s=120)
        self.assert_verdict(records, "splits", J.PASSED, "0 time(s)", split_lag_blocks=4)

    def test_block_time_on_the_floor(self):
        records = healthy()
        c = self.assert_verdict(records, "floor_block_time", J.PASSED, "60000 / 900 H/s = 66.7 s")
        self.assertAlmostEqual(c["false_alarm"], J.mean_outside(int(c["why"].split()[0]), 0.65, 1.35), delta=c["false_alarm"] * 0.1)
        for factor in (1.4, 0.6):      # the blocks took this much longer than the hash rate says
            records = healthy()
            for s in samples(records):
                s["solves"] = [[h, t, n * factor, secs] for h, t, n, secs in s["solves"]]
            self.assert_verdict(records, "floor_block_time", J.FAILED)
        self.assert_verdict(healthy(), "floor_block_time", J.NOT_MEASURED, "are needed", floor_min_blocks=10_000)

    def test_blocks_near_another_miners_do_not_count_on_the_floor(self):
        records = healthy()
        with_joiner = int(check(records, "floor_block_time")["why"].split()[0])
        for s in samples(records):
            s["mined"] = [[h, "server"] for h, _ in s["mined"]]
        self.assertGreater(int(check(records, "floor_block_time")["why"].split()[0]), with_joiner)

    def test_block_time_above_the_floor(self):
        fast = FakeWorld(server_hps=1500)
        records, _ = simulate(world=fast)
        self.assert_verdict(records, "above_floor_block_time", J.PASSED, "mean 60.0 s")
        self.assert_verdict(records, "floor_block_time", J.NOT_MEASURED)
        self.assertEqual(judge(records)["verdict"], J.PASSED)
        for factor in (1.4, 0.6):
            slow = copy.deepcopy(records)
            start = slow[0]["t"]
            for s in samples(slow):
                s["blocks"] = [[h, int(start + (v - start) * factor)] for h, v in s["blocks"]]
            self.assert_verdict(slow, "above_floor_block_time", J.FAILED, f"mean {60 * factor:.1f} s")
        self.assert_verdict(records, "above_floor_block_time", J.NOT_MEASURED, "are needed", above_floor_span_s=100_000)

    def test_single_blocks_above_the_floor_are_not_picked_out(self):
        records = healthy()
        for s in samples(records):
            s["targets"] = [[h, FLOOR + 1 if h % 2 else FLOOR] for h, _ in s["targets"]]
            s["solves"] = []
        self.assert_verdict(records, "above_floor_block_time", J.NOT_MEASURED)

    def test_difficulty_in_a_window(self):
        self.assert_verdict(healthy(), "window_1", J.PASSED, "rose from 60000 to 90000")
        self.assert_verdict(healthy("long"), "window_2", J.PASSED, "rose from 60000 to 90000")
        stuck = healthy()
        closed = event(stuck, "window_close", 1)["t"]
        for s in samples(stuck):
            s["solves"] = []
            s["targets"] = [[h, 90_000 if dict(s["blocks"]).get(h, 0) > closed else d] for h, d in s["targets"]]
        self.assert_verdict(stuck, "window_1", J.FAILED, "was still above 75000 10 blocks after", fall_back_blocks=10)
        self.assert_verdict(stuck, "window_1", J.NOT_MEASURED, "before it came down", fall_back_blocks=500)
        flat = healthy()
        for s in samples(flat):
            s["solves"] = []
            s["targets"] = [[h, FLOOR] for h, _ in s["targets"]]
        self.assert_verdict(flat, "window_1", J.NOT_MEASURED, "was NOT exercised at TestNet settings")
        self.assert_verdict(healthy(), "window_1", J.NOT_MEASURED, "did not rise", rise_share=1.0)
        self.assert_verdict([r for r in healthy() if r.get("name") != "window_close"], "window_1", J.NOT_MEASURED, "ended before")

    def test_a_strong_second_miner_and_a_difficulty_that_stays_on_the_floor_is_a_failure(self):
        class Stuck(FakeWorld):
            def target(self):
                return FLOOR

        records, _ = simulate(world=Stuck(joiner_hps=2000))
        c = self.assert_verdict(records, "window_1", J.FAILED, "never passed the floor")
        self.assertLess(c["false_alarm"], 0.01)
        self.assertEqual(judge(records)["verdict"], J.FAILED)
        self.assert_verdict(records, "window_1", J.NOT_MEASURED, "not exercised", window_min_blocks=10_000)

    def test_a_second_miner_not_surely_strong_enough_is_not_exercised(self):
        class Stuck(FakeWorld):
            def target(self):
                return FLOOR

        records, _ = simulate(world=Stuck(joiner_hps=600))      # 1,500 H/s in all: at the line, and the low end of what the blocks say is under it
        self.assert_verdict(records, "window_1", J.NOT_MEASURED, "not surely 1500 H/s in all")

    def test_the_miners_rate(self):
        records, _ = simulate(world=FakeWorld(server_hps=650))
        self.assert_verdict(records, "miner_rate", J.FAILED, "650 H/s")
        self.assert_verdict(healthy(), "miner_rate", J.PASSED, "900 H/s")
        slow_start = healthy()
        slow_start[0]["rate_at_start"] = 600.0
        self.assert_verdict(slow_start, "miner_rate", J.FAILED)
        five = healthy()
        five[0]["nodes_why"] = "five nodes ran: beside ten the miner made 600 H/s"
        self.assert_verdict(five, "miner_rate", J.PASSED, "five nodes ran")

    def test_a_dataset_build_does_not_count_against_the_rate(self):
        records = healthy()
        samples(records)[5]["solves"] = [[3, FLOOR, 60_000, 2_000.0]]
        self.assert_verdict(records, "miner_rate", J.PASSED, "900 H/s")

    def test_a_long_wait_for_a_block(self):
        records = healthy()
        for s in samples(records):
            s["blocks"] = [[h, v + (1500 if h > 60 else 0)] for h, v in s["blocks"]]
        self.assert_verdict(records, "block_gap", J.FAILED, "after height 60")
        stopped = healthy()
        samples(stopped)[-1]["t"] += 1500      # a miner that stopped and never came back
        self.assert_verdict(stopped, "block_gap", J.FAILED)
        self.assert_verdict(healthy(), "block_gap", J.PASSED)

    def test_the_monero_stall(self):
        self.assert_verdict(healthy(), "monero_stall", J.PASSED, "Monero answered at height")

        def inside(records):
            a, b = event(records, "stall_begin"), event(records, "stall_end")
            return [s for s in samples(records) if a["boot"] < s["boot"] < b["boot"]]

        moved = healthy()
        inside(moved)[3]["monero"]["height"] += 1
        self.assert_verdict(moved, "monero_stall", J.NOT_MEASURED, "did not stand still")
        silent = healthy()
        inside(silent)[3]["monero"] = None
        self.assert_verdict(silent, "monero_stall", J.NOT_MEASURED, "silent daemon")
        halted = healthy()
        for s in inside(halted):
            for n in s["nodes"]:
                n["tip"] = [10, "10"]
        self.assert_verdict(halted, "monero_stall", J.FAILED, "AGC made 0 block(s)")
        never = healthy()
        still = inside(never)[0]["monero"]["height"]
        for s in samples(never):
            s["monero"]["height"] = min(s["monero"]["height"], still)
        self.assert_verdict(never, "monero_stall", J.FAILED, "did not move within 600 s")
        self.assert_verdict(healthy(), "monero_stall", J.NOT_MEASURED, "not 3600 s", stall_s=3600)
        self.assert_verdict([r for r in healthy() if r.get("name") != "stall_end"], "monero_stall", J.NOT_MEASURED)

    def test_the_new_monero_seed(self):
        self.assert_verdict(healthy(), "key_change", J.PASSED, "the seed changed")
        same = healthy()
        for s in samples(same):
            s["monero"]["seed"] = "a" * 64
        self.assert_verdict(same, "key_change", J.NOT_MEASURED, "did not change")
        halted = healthy()
        changed = next(s for s in samples(halted) if s["monero"]["seed"] == "b" * 64)
        for s in samples(halted):
            if s["boot"] > changed["boot"]:
                for n in s["nodes"]:
                    n["tip"] = changed["nodes"][0]["tip"]
        self.assert_verdict(halted, "key_change", J.FAILED, "AGC made 0 block(s)")
        self.assert_verdict(healthy(), "key_change", J.FAILED, key_change_min_blocks=1000)

    def test_the_city_counters(self):
        records = healthy()
        records[-1]["l5"] = {"status": "fail", "detail": "city 3: node 0 says 1, node 4 says 2"}
        self.assert_verdict(records, "city_counters", J.FAILED, "city 3")
        records[-1]["l5"] = {"status": "not available", "detail": "not read"}
        self.assert_verdict(records, "city_counters", J.NOT_MEASURED)

    def test_the_city_award_is_not_run_and_says_why(self):
        self.assert_verdict(healthy(), "city_award", J.NOT_MEASURED, "not run: the city keys are placeholders")

    def test_the_drop_counters(self):
        records = healthy()
        samples(records)[-1]["nodes"][2]["drops"] = {"mempool.no_permit": 1}
        self.assert_verdict(records, "liveness_drops", J.FAILED)
        for s in samples(records):
            s["nodes"][2]["drops"] = None
        self.assert_verdict(records, "liveness_drops", J.NOT_MEASURED)

    def test_memory_open_files_disk_and_logs_that_keep_growing(self):
        grows = {"memory": ("rss", lambda i, t: 500.0 + (t / 3600 * 50 if i == 6 else 0), "node 6: +50.0 MB"),
                 "open_files": ("fds", lambda i, t: 100 + (int(t / 3600 * 30) if i == 2 else 0), "node 2"),
                 "disk": ("disk", lambda t: 1000.0 + t / 3600 * 400, "+400.0 MB"),
                 "log_size": ("logs", lambda t: 50.0 + t / 3600 * 200, "+200.0 MB")}
        for name, (attr, fn, words) in grows.items():
            world = FakeWorld()
            setattr(world, attr, fn)
            records, _ = simulate(world=world)
            self.assert_verdict(records, name, J.FAILED, words)
            self.assertEqual(judge(records)["failed"], [name])
            self.assert_verdict(healthy(), name, J.PASSED)
            self.assert_verdict(healthy(), name, J.NOT_MEASURED, "fewer than", slope_min_samples=1000)

    def test_growth_in_the_first_half_alone_is_not_a_slope(self):
        world = FakeWorld()
        world.rss = lambda i, t: 500.0 + min(t, 5000) / 10
        records, _ = simulate(world=world)
        self.assert_verdict(records, "memory", J.PASSED)
        self.assert_verdict(records, "memory", J.FAILED, slope_from_share=0.0)

    def test_a_clock_step(self):
        records = healthy()
        for r in records:
            if r["kind"] != "meta" and elapsed(records, r) > 3000:
                r["t"] += 5
        self.assert_verdict(records, "clock_steps", J.FAILED, "stepped 1 time(s)")
        self.assert_verdict(healthy(), "clock_steps", J.PASSED)


class PlantedFaults(Verdicts):
    def test_the_judge_catches_each(self):
        for plant in sorted(L.PLANTS):
            records, ended = simulate(plant=plant)
            report = judge(records)
            self.assertEqual(ended, "complete", plant)
            self.assertTrue(report["plant_caught"], f"{plant}:\n{J.text_of(report)}")
            self.assertEqual(report["verdict"], J.FAILED, plant)

    def test_each_is_caught_by_the_check_meant_for_it_and_only_the_run_with_it(self):
        for plant, red in J.PLANTS.items():
            self.assertFalse(set(red) & set(judge(healthy())["failed"]), plant)
        records = healthy()
        records[0]["plant"] = "split"      # a fault that was named and did nothing is not caught
        self.assertFalse(judge(records)["plant_caught"])

    def test_the_plants_and_the_judge_name_the_same_faults(self):
        self.assertEqual(sorted(L.PLANTS), sorted(J.PLANTS))


class Limits(unittest.TestCase):
    DOC = json.loads(J.LIMITS_FILE.read_text())

    def test_each_limit_stands_once_and_has_its_source(self):
        for form in ("long", "short"):
            J.load_limits(form)
        self.assertEqual(sorted(self.DOC["long"]), sorted(self.DOC["short"]))
        for part in ("common", "long", "short"):
            for name, row in self.DOC[part].items():
                self.assertRegex(row["source"], r"^(the plan|sum)\b", name)
        with tempfile.TemporaryDirectory() as d:
            twice = Path(d) / "l.json"
            twice.write_text(json.dumps({**self.DOC, "long": {**self.DOC["long"], "clock_step_s": {"value": 9, "source": "sum"}}}))
            self.assertRaises(ValueError, J.load_limits, "long", twice)

    def test_a_source_in_the_tree_still_says_what_the_limit_was_taken_from(self):
        cited = 0
        for part in ("common", "long", "short"):
            for name, row in self.DOC[part].items():
                if "at" in row:
                    path, line = row["at"].rsplit(":", 1)
                    self.assertIn(row["has"], (HERE.parents[1] / path).read_text().split("\n")[int(line) - 1], name)
                    cited += 1
        self.assertGreater(cited, 5)

    def test_every_limit_is_read_by_the_code(self):
        code = (HERE / "long_judge.py").read_text() + (HERE / "long_rehearsal.py").read_text()
        for part in ("common", "long", "short"):
            for name in self.DOC[part]:
                self.assertIn(f'"{name}"', code, name)

    def test_the_story_limits_stand_as_written(self):
        long = J.load_limits("long")
        self.assertEqual((long["min_hours"], long["floor_mean_share"], long["above_floor_band_s"], long["above_floor_span_s"], long["miner_min_hps"],
                          long["stall_s"], long["max_down_samples"]), (48, 0.10, [54, 66], 12 * 3600, 700, 3600, 0))
        self.assertEqual(J.load_limits("short")["min_hours"], 3)

    def test_an_honest_run_breaks_a_random_limit_in_at_most_one_run_in_a_hundred(self):
        for form in ("long", "short"):
            x = J.load_limits(form)
            share = x["floor_mean_share"]
            self.assertLessEqual(J.mean_outside(x["floor_min_blocks"], 1 - share, 1 + share), 0.01, form)
            low, high = x["above_floor_band_s"]
            self.assertLessEqual(J.mean_outside(x["above_floor_span_s"] // BLOCK, low / BLOCK, high / BLOCK), 0.01, form)
            mean = FLOOR / x["miner_min_hps"]
            self.assertLessEqual(x["min_hours"] * 3600 / mean * math.exp(-x["block_gap_s"] / mean), 0.01, form)
            self.assertLessEqual(J.poisson_below(x["stall_min_blocks"], x["stall_s"] / mean), 0.01, form)
            self.assertLessEqual(J.strong_by_chance(x["window_min_blocks"], x["miner_min_hps"], FLOOR / BLOCK, x["window_strong_times"],
                                                    x["window_share_sure"]), 0.01, form)

    def test_the_chances_are_the_exponential_law(self):
        self.assertAlmostEqual(J.erlang_over(1, 2.0), math.exp(-2.0))
        self.assertAlmostEqual(J.mean_outside(1, 0.5, 2.0), 1 - math.exp(-0.5) + math.exp(-2.0))
        self.assertAlmostEqual(J.mean_outside(700, 0.9, 1.1), 0.0082, places=3)
        self.assertAlmostEqual(J.mean_outside(100, 0.9, 1.1), 0.317, places=2)
        self.assertAlmostEqual(J.poisson_below(2, 3.0), 4 * math.exp(-3.0))

    def test_the_plan_holds_what_the_limits_ask(self):
        for form, plan in L.PLANS.items():
            x = J.load_limits(form)
            end = x["min_hours"] * 3600
            self.assertEqual(plan["stall"][1] - plan["stall"][0], x["stall_s"], form)
            self.assertLess(plan["stall"][1] + x["monero_recover_s"], end, form)
            # the push moves Monero's height itself: after the time given for Monero to move on its own, or the push would answer for it
            self.assertGreater(plan["push"] - plan["stall"][1], x["monero_recover_s"], form)
            for a, b in plan["windows"]:
                self.assertGreater(a - plan["push"], x["baseline_s"] if form == "long" else 0, form)
                self.assertLess(b + x["fall_back_blocks"] * BLOCK, end, form)
        self.assertEqual([b - a for a, b in L.PLANS["long"]["windows"]], [4 * 3600] * 2)
        for form in ("long", "short"):
            order = [a["at"] for a in L.plan_of(form)]
            self.assertEqual(order, sorted(order))
        for plant, at in L.PLANTS.items():
            self.assertLess(at[-1], J.load_limits("short")["min_hours"] * 3600, plant)
        self.assertGreater(L.PLANTS["stall-miner"][1] - L.PLANTS["stall-miner"][0], J.load_limits("short")["block_gap_s"])
        self.assertGreater(L.PLANTS["split"][1] - L.PLANTS["split"][0], J.load_limits("short")["max_split_s"])


class Runner(unittest.TestCase):
    def test_what_is_done_is_not_done_again_after_a_resume(self):
        plan = L.plan_of("short")
        self.assertEqual(L.due(plan, set(), 0), [])
        first = L.due(plan, set(), 11 * 60)
        self.assertEqual([a["name"] for a in first], ["stall_begin"])
        self.assertEqual(L.due(plan, {L.key_of(a) for a in first}, 11 * 60), [])

    def test_the_loop_goes_on_after_a_sample_or_an_action_fails(self):
        world = FakeWorld()
        real_sample, real_act, calls = world.sample, world.act, []

        def sample():
            calls.append(1)
            if len(calls) == 20:
                raise OSError("a reading failed")
            return real_sample()

        def act(action, plant, lasts):
            if action["name"] == "key_push":
                raise RuntimeError("no seed")
            return real_act(action, plant, lasts)

        world.sample, world.act = sample, act
        records, ended = simulate(world=world)
        self.assertEqual(ended, "complete")
        self.assertFalse(event(records, "key_push")["ok"])
        self.assertTrue(event(records, "sample_failed"))
        self.assertEqual(check(records, "key_change")["verdict"], J.NOT_MEASURED)
        self.assertEqual(judge(records)["verdict"], J.NOT_MEASURED)

    def test_the_loop_ends_when_no_node_runs(self):
        world = FakeWorld()
        real = world.sample

        def sample():
            if world.boot - world.started > 900:
                world.down = set(range(10))
            return real()

        world.sample = sample
        records, ended = simulate(world=world)
        self.assertEqual(ended, "the network is gone: no node runs")
        self.assertEqual(judge(records)["verdict"], J.FAILED)

    def test_the_stall_is_asked_to_last_as_long_as_the_plan_says(self):
        world = FakeWorld()
        simulate(world=world)
        lasts = {(name, window): s for name, window, s in world.acted}
        self.assertAlmostEqual(lasts[("stall_begin", None)], 1200, delta=5)
        self.assertAlmostEqual(lasts[("window_open", 1)], 1500, delta=5)

    def test_a_samples_file_cut_mid_line_goes_on_on_a_line_of_its_own(self):
        with tempfile.TemporaryDirectory() as d:
            path = Path(d) / "s.jsonl"
            path.write_text('{"kind":"meta"}\n{"kind":"sam')
            L.Samples(path, FakeWorld()).append("event", {"name": "resume"})
            self.assertEqual([r["kind"] for r in J.read_samples(path)], ["meta", "event"])

    def test_the_threads_keep_the_miner_near_the_floor_and_never_under_700(self):
        rates = {n: 200.0 * n for n in range(1, 13)}
        self.assertEqual(L.pick_threads(rates.get, 6, 12, 700, 950), (4, 800.0))
        self.assertEqual(L.pick_threads({1: 500, 2: 1000}.get, 2, 2, 700, 950), (2, 1000))
        self.assertEqual(L.pick_threads(lambda n: 100.0 * n, 6, 12, 700, 950), (12, 1200.0))
        self.assertEqual(L.pick_threads(lambda n: 100.0 * n, 4, 6, 700, 950), (6, 600.0))

    def test_one_run_is_driven_by_one_process(self):
        with tempfile.TemporaryDirectory() as d:
            first = L.hold(Path(d))
            self.assertIsNotNone(first)
            self.assertIsNone(L.hold(Path(d)))
            first.close()
            again = L.hold(Path(d))
            self.assertIsNotNone(again)
            again.close()

    def test_a_restarted_machine_is_seen_before_a_resume_waits_for_its_clock(self):
        records = [{"kind": "meta", "boot": 5000.0}, {"kind": "sample", "boot": 9000.0}]
        self.assertTrue(L.restarted(records, 100.0))
        self.assertFalse(L.restarted(records, 9100.0))

    def test_the_flag_outlives_the_planned_end_of_a_stall(self):
        with tempfile.TemporaryDirectory() as d, redirect_stdout(io.StringIO()):
            world = L.World(None, Path(d))
            world.act({"name": "stall_begin"}, None, 100.0)
            until = json.loads(world.flag.read_text())["until"]
            self.assertGreater(until - time.time(), 100 + L.CFG["tick_s"])
            world.act({"name": "stall_end"}, None, 0.0)
            self.assertFalse(world.flag.exists())

    def test_a_planted_split_that_leaves_a_link_between_the_halves_ends_the_run(self):
        # The run of 2027-01-01: every ban was accepted and none did anything, for a node never bans a pinned peer.
        net = mock.Mock(n=10)
        everyone = lambda _net, i: [{"peer": j} for j in range(10) if j != i]
        with tempfile.TemporaryDirectory() as d, redirect_stdout(io.StringIO()), mock.patch.dict(L.CFG, cut_wait_s=0), \
                mock.patch.object(L.agcnet, "node_cmds"), mock.patch.object(L.agcnet, "connections", side_effect=everyone):
            with self.assertRaisesRegex(L.agcnet.Fail, "did not part the network"):
                L.World(net, Path(d)).act({"name": "plant"}, "split", 0.0)

    def test_only_a_planted_split_starts_nodes_that_can_ban_their_neighbours(self):
        for plant, wanted in ((None, False), ("stop-node", False), ("split", True)):
            run = mock.Mock(results={})
            with mock.patch.object(L.agcnet, "Net"):
                L.start_network(run, 10, False, plant)
            self.assertEqual("--seeds-not-pins" in run.must.call_args.args[0], wanted, plant)

    def test_each_plant_does_to_the_network_what_it_names(self):
        net = mock.Mock(n=10)
        net.pk = lambda i: f"pk{i}"
        with tempfile.TemporaryDirectory() as d, redirect_stdout(io.StringIO()):
            world = L.World(net, Path(d))
            with mock.patch.object(L.agcnet, "kill_node") as kill:
                world.act({"name": "plant"}, "stop-node", 0.0)
            kill.assert_called_once_with(net, 9)
            within = lambda _net, i: [{"peer": j} for j in range(10) if j != i and (i < 5) == (j < 5)]
            with mock.patch.object(L.agcnet, "node_cmds") as cmds, mock.patch.object(L.agcnet, "lift_bans") as lift, \
                    mock.patch.object(L.agcnet, "connections", side_effect=within):
                world.act({"name": "plant"}, "split", 0.0)
                banned = {c.args[1]: c.args[2] for c in cmds.call_args_list}
                self.assertEqual(sorted(banned), list(range(10)))
                self.assertEqual(banned[0], [f"ban-peer pk{j} {L.agcnet.BAN_SECONDS}" for j in (5, 6, 7, 8, 9)])
                cmds.reset_mock()
                world.act({"name": "plant_undo"}, "split", 0.0)
                lift.assert_called_once_with(net)
                dialled = {(c.args[1], c.args[2][0]) for c in cmds.call_args_list}
                self.assertIn((0, "dial-peer pk9"), dialled)      # neighbours round the ring
                self.assertNotIn((0, "dial-peer pk5"), dialled)   # five apart: no pinned pair
            with mock.patch.object(world, "ident", return_value=(4242, "4242:1")), mock.patch.object(L.os, "kill") as sent:
                world.act({"name": "plant"}, "stall-miner", 0.0)
                world.act({"name": "plant_undo"}, "stall-miner", 0.0)
                self.assertEqual([c.args for c in sent.call_args_list], [(4242, signal.SIGSTOP), (4242, signal.SIGCONT)])

    def test_a_planted_fault_is_for_the_short_form_only(self):
        for argv in (["--plant", "split"], ["--resume", "--short"], ["--stop", "--resume"]):
            with self.assertRaises(SystemExit), redirect_stdout(io.StringIO()), mock.patch.object(sys, "stderr", io.StringIO()):
                L.parse(argv)
        self.assertEqual(L.parse(["--short", "--plant", "split"]).plant, "split")

    def test_nothing_is_started_on_a_machine_that_is_not_ready(self):
        with tempfile.TemporaryDirectory() as d:
            record = Path(d) / "r.json"
            machine = {"cores": 12, "mem_total_gb": 8, "mem_available_mb": 100, "disk_free_gb": 1, "load1": 0.0, "busy": [], "sessions": []}
            with mock.patch.object(L.R, "probe", return_value=machine), mock.patch.object(L.agcnet, "RUN", Path(d)), \
                    mock.patch.object(L, "start_network") as up, mock.patch.object(sys, "stderr", io.StringIO()):
                self.assertEqual(L.main(["--record", str(record)]), 2)
            up.assert_not_called()
            self.assertEqual(json.loads(record.read_text())["verdict"], J.NOT_MEASURED)

    def test_the_record_and_the_exit_status(self):
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            for plant, code in ((None, 0), ("stop-node", 0)):
                folder = d / str(plant)
                folder.mkdir()
                records = healthy() if not plant else simulate(plant=plant)[0]
                (folder / "samples.jsonl").write_text("".join(json.dumps(r) + "\n" for r in records))
                run = L.R.Run(folder, {})
                run.must = lambda argv, timeout: ""
                with mock.patch.object(L.R, "left_over", return_value=[]), mock.patch.object(L.agcnet, "RUN", folder), \
                        mock.patch.object(L.agcnet, "port_listening", return_value=False), mock.patch.object(L.agcnet, "shield_cleanup"), \
                        redirect_stdout(io.StringIO()):
                    self.assertEqual(L.close(run, None, folder, "complete", folder / "record.json", {}), code)
                record = json.loads((folder / "record.json").read_text())
                self.assertEqual(record["verdict"], J.FAILED if plant else J.PASSED)
                self.assertEqual(record["samples"], "record.samples.jsonl.gz")
                self.assertEqual(J.read_samples(folder / record["samples"]), records)


def message(*fields):
    """A protobuf message of (number, whole number or bytes), as the node answers."""
    out = b""
    for number, value in fields:
        out += L.varint(number << 3) + L.varint(value) if isinstance(value, int) else L.varint(number << 3 | 2) + L.varint(len(value)) + value
    return out


class Outside:
    """What `World` calls outside this process, answered from a made-up chain: tmux, the nodes' HTTP and gRPC, monerod, the miner and the clock."""

    def __init__(self, folder):
        self.wall, self.boot, self.started = 1_800_000_000.0, 5_000.0, 5_000.0
        self.folder, self.solved, self.monero_height, self.seed, self.windows, self.signals = folder, 1, 100, "a" * 64, [], []
        node = lambda i: {"window": f"node{i}", "grpc": 28101 + 10 * i, "http": f"http://127.0.0.1:{28102 + 10 * i}", "dir": str(folder / f"node{i}")}  # noqa: E731
        self.net = mock.Mock(n=10, nodes=[node(i) for i in range(10)], session="s", monerod="http://127.0.0.1:28101", xmr_addr="4A",
                             cfg={"base_port": 28100}, network="testnet")
        self.net.pk = lambda i: f"{i:064x}"

    def height(self):
        return int((self.boot - self.started) / (FLOOR / 900)) + 1

    def stamp(self, h):
        return int(1_800_000_000 + (h - 1) * FLOOR / 900)

    def sleep(self, s):
        self.wall += s
        self.boot += s
        run = next((p for p in (self.folder / "long").glob("*") if p.is_dir()), None)
        if run and self.height() > self.solved:
            with open(run / "miner.err", "a") as f:
                for h in range(self.solved, self.height()):
                    f.write(f"height {h} solved: nonce 1, difficulty 60000 (target 60000), 60000 hashes in 66.7 s\n")
            if not (run / "stall.json").exists():      # the relay lets no block through while the flag stands
                self.monero_height += self.height() - self.solved
            self.solved = self.height()

    def tmux(self, net, *args, check=True):
        if args[0] == "new-window":
            self.windows.append(args[args.index("-n") + 1])
        return f"{os.getpid()}\n" if args[0] == "display-message" else ""

    def rpc(self, url, method, params, timeout=30.0):
        if method == "generateblocks":
            self.monero_height += params["amount_of_blocks"]
            self.seed = "b" * 64 if self.monero_height >= 2113 else self.seed
            return {"result": {}}
        return {"result": {"height": self.monero_height, "seed_hash": self.seed}}

    def grpc(self, addr, method, fields, tries=4):
        values = dict(fields)
        if method == "GetAgcCityCounters":
            return message((3, 2), (4, 500), (6, message((1, b"0"), (2, b"0"))), (6, message((1, b"0"), (2, b"0"))))
        heights = range(values[1], min(values[2], self.height() + 1))
        if method == "GetAgcHeaderRange":
            head = lambda h: (1).to_bytes(2, "little") + h.to_bytes(8, "little") + bytes(32) + self.stamp(h).to_bytes(8, "little") + bytes(105)  # noqa: E731
            return message(*[(4, head(h)) for h in heights])
        coinbase = lambda h: message((2, bytes(31) + b"\x01"), (4, (h - 6).to_bytes(32, "big")))  # noqa: E731
        return message(*[(4, message((1, h), *([(7, coinbase(h))] if h > 6 else []))) for h in heights])


class TheWholeCommand(unittest.TestCase):
    """`main` itself, short form, with only the outside stubbed: the glue a real run would be the first to execute."""

    def run_main(self, argv, outside, folder):
        node_logs = folder / "node0" / "testnet" / "log" / "base_node"
        node_logs.mkdir(parents=True, exist_ok=True)
        (node_logs / "base_layer.log").write_text("all is well\n")

        def up(run, nodes, build, plant=None):
            run.results["base_port"] = 28100
            return outside.net

        tip = lambda net, i: {"height": outside.height(), "hash": f"h{outside.height()}"}  # noqa: E731
        machine = {"cores": 12, "mem_total_gb": 16.5, "mem_available_mb": 12_000, "disk_free_gb": 30, "load1": 0.0, "busy": [], "sessions": []}
        patches = [
            mock.patch.object(L.agcnet, "RUN", folder), mock.patch.object(L.R, "probe", return_value=machine), mock.patch.object(L, "start_network", up),
            mock.patch.object(L.agcnet, "tmux", outside.tmux), mock.patch.object(L.agcnet, "rpc", outside.rpc), mock.patch.object(L, "grpc", outside.grpc),
            mock.patch.object(L.agcnet, "tip", tip), mock.patch.object(L.agcnet, "tips", lambda net, ns=None: {i: tip(net, i) for i in range(10)}),
            mock.patch.object(L.agcnet, "header", lambda net, i, h: {"hash": f"{h:064d}"}),
            mock.patch.object(L.agcnet, "require_agreement"), mock.patch.object(L.agcnet, "chain_agreement", return_value={"tip_height": 150}),
            mock.patch.object(L.agcnet, "http_get_agc", lambda url, **k: {"digest": "f" * 64, "tip_height": outside.height()}),
            mock.patch.object(L.agcnet, "miner_json", lambda *a: {"height": outside.height() + 1, "target_difficulty": FLOOR}),
            mock.patch.object(L.agcnet, "choose_solver", return_value=["--threads", "4", "--fast"]), mock.patch.object(L, "measured", return_value=900.0),
            mock.patch.object(L.agcnet, "port_listening", lambda port: "relay" in outside.windows and "miner" not in outside.windows),
            mock.patch.object(L.agcnet, "shield_cleanup"), mock.patch.object(L, "identity", lambda pid, program: pid and f"{pid}:7"),
            # the pane's process is this test's own: a signal the runner sends it is noted and never delivered
            mock.patch.object(L.os, "kill", lambda pid, sig: outside.signals.append(sig)),
            mock.patch.object(L.DC, "read", return_value={"since": 1, "counts": {"mempool.no_permit": 0}}),
            mock.patch.object(L.LV, "node_constants", return_value={"BLOCKS_PER_EPOCH": 1440}),
            mock.patch.object(L.World, "now", lambda world: (outside.wall, outside.boot)),
            mock.patch.object(L.World, "sleep", lambda world, s: outside.sleep(s)), mock.patch.object(L.time, "sleep"),
            mock.patch.object(L.os, "fsync"), mock.patch.object(L.R.Run, "must", lambda run, argv, timeout: ""),
            mock.patch.object(L.R, "left_over", return_value=[]), mock.patch.object(L.signal, "signal"),
        ]
        for p in patches:
            p.start()
        try:
            with redirect_stdout(io.StringIO()) as out:
                return L.main(argv), out.getvalue()
        finally:
            mock.patch.stopall()

    def test_a_short_run_from_the_command_to_the_record(self):
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            record = folder / "record.json"
            outside = Outside(folder)
            code, said = self.run_main(["--short", "--record", str(record)], outside, folder)
            data = json.loads(record.read_text())
            self.assertIn("report", data, data["ended"])
            report = data["report"]
            self.assertEqual((code, data["verdict"], data["ended"]), (0, J.PASSED, "complete"), said)
            # nobody joins here, so the difficulty never leaves the floor
            self.assertEqual(report["not_measured"], ["above_floor_block_time", "window_1", "city_award"], J.text_of(report))
            self.assertIn("A WINDOW IS OPEN", said)
            self.assertIn("--miner-index 1", said)
            self.assertEqual(outside.windows, ["relay", "miner"])
            self.assertIn(signal.SIGTERM, outside.signals)      # the miner and the relay are told to end
            self.assertIn(signal.SIGCONT, outside.signals)      # a miner that a planted fault stopped would never take it
            self.assertFalse((folder / "long" / "unfinished").exists())

    def test_a_run_that_cannot_start_still_ends_clean_with_a_record(self):
        with tempfile.TemporaryDirectory() as d:
            folder = Path(d)
            record = folder / "record.json"
            outside = Outside(folder)
            outside.tmux = lambda net, *a, **k: ""      # no window has a process
            code, said = self.run_main(["--short", "--record", str(record)], outside, folder)
            data = json.loads(record.read_text())
            self.assertEqual((code, data["verdict"]), (3, J.NOT_MEASURED), said)
            self.assertIn("could not go on", data["ended"])
            self.assertFalse((folder / "long" / "unfinished").exists())


class Readings(unittest.TestCase):
    def test_the_miners_lines(self):
        text = "x\nheight 41 solved: nonce 7, difficulty 61000 (target 60000), 59500 hashes in 66.1 s\n"
        self.assertEqual(L.parse_solves(text), [[41, 60000, 59500, 66.1]])
        # the line the miner prints, as its source writes it
        source = (HERE.parents[1] / "node" / "applications" / "agc_node" / "src" / "miner_loop.rs").read_text()
        self.assertIn('"height {height} solved: nonce {}, difficulty {} (target {target}), {} hashes in {:.1} s",', source)

    def test_the_grpc_answers(self):
        def field(number, value):
            if isinstance(value, int):
                return L.varint(number << 3) + L.varint(value)
            return L.varint(number << 3 | 2) + L.varint(len(value)) + value

        header = (1).to_bytes(2, "little") + (7).to_bytes(8, "little") + bytes(32) + (1_800_000_000).to_bytes(8, "little") + bytes(105)
        self.assertEqual(L.parse_headers(field(1, 9) + field(4, header)), [(7, 1_800_000_000)])
        own = bytes(31) + b"\x01"
        note = lambda pk, born: field(7, field(2, pk) + field(4, born.to_bytes(32, "big")))  # noqa: E731
        answer = field(4, field(1, 20) + note(own, 14)) + field(4, field(1, 21) + note(bytes(31) + b"\x02", 15) + note(own, 900))
        self.assertEqual(L.parse_mined(answer, own), [(14, "server"), (15, "other")])
        city = field(6, field(1, b"5") + field(2, b"6"))
        self.assertEqual(L.parse_counters(field(3, 2) + field(4, 500) + city + city), (2, 500, [("5", "6"), ("5", "6")]))
        self.assertEqual(L.frame([(1, 1), (2, 300)]), b"\0\0\0\0\5\x08\x01\x10\xac\x02")

    def test_the_ban_lines_are_liveness_check_l4s(self):
        for name, line in L.LV.L4_SAMPLES.items():
            self.assertEqual(len(L.ban_lines(line)), 1, name)
        self.assertEqual(L.ban_lines("all is well\n"), [])

    def test_a_growing_log_is_read_once_also_across_a_rotation(self):
        with tempfile.TemporaryDirectory() as d:
            log, tail = Path(d) / "a.log", L.Tail()
            log.write_text("one\ntw")
            self.assertEqual(tail.read(log, "a"), "one\n")
            with open(log, "a") as f:
                f.write("o\n")
            self.assertEqual(tail.read(log, "a"), "two\n")
            with open(log, "a") as f:
                f.write("three\n")
            log.rename(Path(d) / "a.1.log")
            log.write_text("four\n")
            self.assertEqual(L.Tail(tail.offsets).read(log, "a"), "three\nfour\n")
            self.assertEqual(tail.read(Path(d) / "none.log", "b"), "")

    def test_a_process_is_the_same_one_only_while_it_lives(self):
        me = L.identity(os.getpid(), "python")
        self.assertRegex(me, rf"^{os.getpid()}:\d+$")
        self.assertIsNone(L.identity(os.getpid(), "agc_node"))
        self.assertIsNone(L.identity(None, "python"))

    def test_no_path_of_this_machine_goes_into_a_record(self):
        self.assertEqual(L.scrub(f"{L.R.REPO}/x {Path.home()}/y"), "./x ~/y")


class Relay(unittest.TestCase):
    def test_monero_answers_and_takes_no_block_while_the_flag_says_so(self):
        seen = []

        class Daemon(BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_POST(self):
                seen.append(json.loads(self.rfile.read(int(self.headers["Content-Length"]))))
                self.send_response(200)
                self.end_headers()
                self.wfile.write(b'{"result":{"status":"OK"}}')

        with tempfile.TemporaryDirectory() as d:
            flag, clock = Path(d) / "stall.json", [100.0]
            daemon = ThreadingHTTPServer(("127.0.0.1", 0), Daemon)
            relay = M.server(0, f"http://127.0.0.1:{daemon.server_port}", flag, clock=lambda: clock[0])
            for s in (daemon, relay):
                threading.Thread(target=s.serve_forever, daemon=True).start()
            try:
                def ask(method):
                    body = json.dumps({"jsonrpc": "2.0", "id": "7", "method": method, "params": []}).encode()
                    with urllib.request.urlopen(f"http://127.0.0.1:{relay.server_port}/json_rpc", data=body, timeout=10) as r:
                        return json.load(r)

                self.assertIn("result", ask("submit_block"))
                flag.write_text(json.dumps({"until": 200}))
                self.assertEqual(ask("submit_block")["error"]["message"], "Block not accepted")
                self.assertIn("result", ask("get_block_template"))
                clock[0] = 201.0      # it ends by itself, also if the tool that wrote the flag is gone
                self.assertIn("result", ask("submit_block"))
                self.assertEqual([r["method"] for r in seen], ["submit_block", "get_block_template", "submit_block"])
            finally:
                for s in (relay, daemon):
                    s.shutdown()
                    s.server_close()
            self.assertRaises(urllib.error.URLError, urllib.request.urlopen, f"http://127.0.0.1:{relay.server_port}", None, 2)


if __name__ == "__main__":
    unittest.main()
