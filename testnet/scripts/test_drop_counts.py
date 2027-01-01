#!/usr/bin/env python3
"""The drop counters liveness L6 reads (drop_counts.py): a fake `curl` answers, no node is started."""
import importlib.util
import re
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
        self.assertEqual((moved, restarted), ({"relay.queue_full": 7, "sync.ceiling": 2}, True))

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


    def test_after_the_mass_mining_a_restarted_node_counts_from_zero_and_the_next_leg_has_no_reading(self):
        answers = {"now": reading({"block_relay.no_permit": 9000})}
        net = types.SimpleNamespace(n=1, nodes=[{"dir": "/nonexistent", "grpc": 1}])
        saved = (L.drop_reading, L.time.sleep)
        L.drop_reading, L.time.sleep = lambda n, i: answers["now"], lambda s: None
        try:
            L.mark_logs(net)
            self.assertIsNone(L.read_added_drop_counters(net, 0), "no mass mining yet: nothing is excused")
            L.mark_mass_mining_done(net)
            self.assertEqual(L.read_added_drop_counters(net, 0), {"block_relay.no_permit": 0})
            answers["now"] = reading({"block_relay.no_permit": 2}, since=2000)
            self.assertEqual(L.read_added_drop_counters(net, 0), {"block_relay.no_permit": 2})
            L.mark_logs(net)
            self.assertIsNone(L.read_added_drop_counters(net, 0), "a reading of an earlier leg excuses nothing")
        finally:
            L.drop_reading, L.time.sleep = saved
            L.DROP_MARKS.clear()
            L.PACED_MARKS.clear()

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


def stamp(second):
    return f"2030-01-02 03:04:{second:02d}.000000"


def box(second, peer):
    return (f"2030-01-02 03:04:{second:02d}.500000000 [agc::drops] [,] WARN  sync.no_work_box: 1 since the last warning (cumulative 1); last: peer {peer}: "
            "its sync ended with no verified work (claim unmet: true); its claims read NotHeavier for 240s (not a ban) // x.rs:1")


STOPPED = [{"leg": "C", "node": 1, "node_id": "ab" * 13, "stop_at": stamp(10), "start_at": stamp(20)}]


class Excused(unittest.TestCase):
    def both(self, log, counted=None):
        n = log.count("sync.no_work_box") if counted is None else counted
        return (LV.l4_no_box_or_ban([0], lambda i: log, stops=STOPPED),
                LV.l6_drops([0], lambda i: {"sync.no_work_box": n}, excused=LV.excused_boxes([0], lambda i: log, STOPPED)))

    def test_a_box_of_the_node_the_leg_stopped_is_excused_and_listed(self):
        l4, l6 = self.both(box(21, "ab" * 13))
        self.assertEqual((l4["status"], l6["status"]), (LV.PASS, LV.PASS))
        self.assertIn("stopped node 1", l4["excused"]["0"][0]["reason"])
        self.assertEqual(l6["excused_lines"], {"0": 1})

    def test_another_peer_too_early_and_too_late_still_fail(self):
        for log in (box(15, "cd" * 13), box(9, "ab" * 13), box(22, "ab" * 13)):
            self.assertEqual([r["status"] for r in self.both(log)], [LV.FAILED, LV.FAILED], log)

    def test_more_counted_than_logged_is_not_excused(self):
        l4, l6 = self.both(box(15, "ab" * 13), counted=3)
        self.assertEqual((l4["status"], l6["status"]), (LV.PASS, LV.FAILED))
        self.assertIn("sync.no_work_box = 2", l6["detail"])

    def test_a_stop_with_no_new_process_excuses_nothing(self):
        self.assertIsNone(LV.excuse_of(box(15, "ab" * 13), [{**STOPPED[0], "start_at": None}]))

    def test_the_end_of_a_leg_carries_the_stops_and_excuses_with_them(self):
        readers = {"log": lambda i: box(15, "ab" * 13), "drops": lambda i: {"sync.no_work_box": 1}, "stops": lambda: STOPPED,
                   "tips": lambda ns: {i: {"hash": "aa", "height": 1} for i in ns}, "foundation": lambda i: {"digest": "d", "tip_height": 1},
                   "counters": lambda ns: {i: {0: (1, 1)} for i in ns}}
        b = LV.end_of_leg("restart", {}, readers, want=None, nodes=[0])
        self.assertEqual((b["checks"]["L4"]["status"], b["checks"]["L6"]["status"], b["stops"]), (LV.PASS, LV.PASS, STOPPED))

    def test_stops_are_recorded_only_inside_the_recording_and_closed_by_the_start(self):
        net = types.SimpleNamespace(nodes=[{"dir": "/nonexistent"}])
        saved = list(L.A.STOPS)
        L.A.STOPS.clear()
        try:
            L.A.note_stop(net, 0, stamp(1))
            self.assertEqual(L.A.STOPS, [])
            with L.A.recording_stops("C"):
                L.A.note_stop(net, 0, stamp(2))
            L.A.note_start(0, stamp(3))
            self.assertEqual(L.A.STOPS, [{"leg": "C", "node": 0, "node_id": None, "stop_at": stamp(2), "start_at": stamp(3)}])
        finally:
            L.A.STOPS[:] = saved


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

    def test_the_not_judged_list_is_the_nodes_own_kind_table(self):
        table = dict(re.findall(r'=> \("([a-z_]+\.[a-z_]+)", (\w+)\)', NAMES_RS.read_text()))
        self.assertEqual(LV.NOT_DROPS, {name for name, kind in table.items() if kind != "Drop"})
        for name in [*LV.PER_BLOCK_PER_PEER, *LV.SPEED_COUNTERS]:
            self.assertEqual(table[name], "Drop")


if __name__ == "__main__":
    unittest.main()
