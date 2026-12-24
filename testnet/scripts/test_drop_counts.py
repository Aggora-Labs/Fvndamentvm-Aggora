#!/usr/bin/env python3
"""The drop counters liveness L6 reads (drop_counts.py): a fake `curl` answers, no node is started."""
import importlib.util
import subprocess
import types
import unittest
from pathlib import Path

import drop_counts as DC
import liveness as LV

HERE = Path(__file__).resolve().parent
# a copy of agc_live of this module's own: test_agc_live replaces mark_logs and end_leg in the shared one when it loads
_spec = importlib.util.spec_from_file_location("agc_live_for_drops", HERE / "agc_live.py")
L = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(L)
NAMES_RS = HERE.parents[1] / "node/applications/agc_node/src/drop_counters.rs"


def varint(v):
    out = bytearray()
    while True:
        out.append((v & 0x7F) | (0x80 if v > 0x7F else 0))
        v >>= 7
        if not v:
            return bytes(out)


def number(field, v):
    return varint(field << 3) + varint(v)


def chunk(field, b):
    return varint(field << 3 | 2) + varint(len(b)) + b


def frame(counts, since=1000):
    msg = number(1, 9) + chunk(2, bytes(32)) + number(7, since)
    for k, v in counts.items():
        msg += chunk(10, chunk(1, k.encode()) + (number(2, v) if v else b""))
    return bytes(1) + len(msg).to_bytes(4, "big") + msg


def curl(status="0", body=b"", rc=0):
    def run(cmd, **kw):
        if rc == 0:
            Path(cmd[cmd.index("-D") + 1]).write_text(f"HTTP/2 200\r\n\r\ngrpc-status: {status}\r\n")
            Path(cmd[cmd.index("-o") + 1]).write_bytes(body)
        return subprocess.CompletedProcess(cmd, rc, b"", b"")
    return run


def reading(counts, since=1000):
    return {"since": since, "counts": counts}


class Read(unittest.TestCase):
    def test_a_connected_node_gives_every_counter_zeros_included(self):
        got = DC.read("x:1", curl(body=frame({"sync.ceiling": 0, "relay.queue_full": 300}, since=77)), pause=0)
        self.assertEqual(got, {"since": 77, "counts": {"sync.ceiling": 0, "relay.queue_full": 300}})

    def test_a_node_too_old_for_the_counters_or_the_route_is_none(self):
        self.assertIsNone(DC.read("x:1", curl(body=frame({})), pause=0))
        self.assertIsNone(DC.read("x:1", curl(status="12"), pause=0))

    def test_a_silent_or_busy_node_is_none_after_its_tries(self):
        self.assertIsNone(DC.read("x:1", curl(rc=7), pause=0))
        self.assertIsNone(DC.read("x:1", curl(status="8"), pause=0))

    def test_a_refused_route_is_a_harness_fault_not_not_available(self):
        with self.assertRaises(DC.NotAllowed):
            DC.read("x:1", curl(status="7"), pause=0)

    def test_up_writes_the_allow_line(self):
        for script in ("up.sh", "up_hosts.sh"):
            self.assertIn('"get_agc_chain_health",', (HERE / script).read_text())


class Mark(unittest.TestCase):
    def test_only_what_moved_since_the_mark_counts(self):
        moved, restarted = DC.since_mark(reading({"a.b": 7}), reading({"a.b": 5}), "")
        self.assertEqual((moved, restarted), ({"a.b": 2}, False))

    def test_a_restarted_node_counts_the_new_process_and_what_the_old_one_warned(self):
        log = "2026 [agc::drops] WARN relay.queue_full: 4 since the last warning (cumulative 9); last: x"
        moved, restarted = DC.since_mark(reading({"relay.queue_full": 1, "sync.ceiling": 2}, since=2000), reading({"relay.queue_full": 3, "sync.ceiling": 6}), log)
        self.assertEqual((moved, restarted), ({"relay.queue_full": 6, "sync.ceiling": 2}, True))

    def test_the_leg_marks_at_its_start_and_reads_the_difference(self):
        answers = iter([reading({"a.b": 5}), reading({"a.b": 6})])
        net = types.SimpleNamespace(n=1, nodes=[{"dir": "/nonexistent", "grpc": 1}])
        saved = L.drop_reading
        L.drop_reading = lambda n, i: next(answers)
        try:
            L.mark_logs(net)
            self.assertEqual(L.read_drop_counters(net, 0), {"a.b": 1})
        finally:
            L.drop_reading = saved
            L.DROP_MARKS.clear()


    def test_the_end_of_an_attack_leg_is_bounded_by_the_blocks_that_leg_mined(self):
        seen = []
        saved = (LV.end_of_leg, L.live_readers, list(L.MINED), set(L.MINED_MARK))
        LV.end_of_leg = lambda leg, k, readers, **kw: seen.append(kw["attack_bounds"]) or {"verdict": "pass", "not_available": [], "skipped": {}, "failed": []}
        L.live_readers = lambda net: {}
        try:
            L.MINED[:] = [(1, "a"), (2, "b"), (3, "c")]
            L.MINED_MARK.clear()
            L.MINED_MARK.add("a")
            L.end_leg(types.SimpleNamespace(), types.SimpleNamespace(n=3), "pow-legs")
            self.assertEqual(seen, [{"block_relay.no_permit": 4, "block_relay.send_failed": 4}])
        finally:
            LV.end_of_leg, L.live_readers, L.MINED[:] = saved[:3]
            L.MINED_MARK.clear()
            L.MINED_MARK.update(saved[3])
            L.RUN_LIVENESS.pop("pow-legs", None)


class Judge(unittest.TestCase):
    def test_an_attack_leg_may_skip_one_push_per_block_per_peer_and_no_more(self):
        bounds = LV.attack_bounds_for("pow-legs", 10, 4)
        self.assertEqual(LV.l6_drops([0], lambda i: {"block_relay.no_permit": 30}, bounds)["status"], LV.PASS)
        self.assertEqual(LV.l6_drops([0], lambda i: {"block_relay.no_permit": 31}, bounds)["status"], LV.FAILED)

    def test_an_unexpected_counter_is_red_in_an_attack_leg_too(self):
        bounds = LV.attack_bounds_for("pow-legs", 10, 4)
        for name in ("sync.no_work_box", "junk.node_budget", "a.new_one"):
            self.assertEqual(LV.l6_drops([0], lambda i: {name: 1}, bounds)["status"], LV.FAILED, name)

    def test_an_honest_leg_has_no_bound(self):
        self.assertEqual(LV.attack_bounds_for("propagate", 10, 4), {})

    def test_what_the_node_calls_a_deferral_or_supersession_is_recorded_not_judged(self):
        r = LV.l6_drops([0], lambda i: {"sync.gate_busy": 3})
        self.assertEqual((r["status"], r["measured"]["0"]), (LV.PASS, {"sync.gate_busy": 3}))

    def test_the_names_are_the_nodes(self):
        src = NAMES_RS.read_text()
        for name in LV.NOT_DROPS | set(LV.PER_BLOCK_PER_PEER):
            self.assertIn(f'"{name}"', src)


if __name__ == "__main__":
    unittest.main()
