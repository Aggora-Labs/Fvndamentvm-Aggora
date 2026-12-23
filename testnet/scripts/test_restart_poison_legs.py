"""Story 20.23 (D-834): the planner and the pure judges of `restart_poison_legs.py`. OWED in the no-test window (written, never run). Starts nothing."""
import os
import sys
import tempfile
import threading
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agc_attack as AT  # noqa: E402
import hold_network as HN  # noqa: E402
import restart_poison_legs as RP  # noqa: E402

GOOD_POST = ("2 anchor peer(s) read from /d/agc_anchors.dat: they are dialled first\n"
             "standing restored from /d/agc_standing.dat: 3 proven, 2 banned, 1 boxed, 0 penalised address ranges (0 had run out)\n")


class Story2023Plan(unittest.TestCase):
    def test_story_20_23_the_plan_has_no_problem(self):
        self.assertEqual(RP.plan_problems(RP.plan(), tuple(AT.ATTACK_MATRIX_TIER)), [])

    def test_story_20_23_one_restart_leg_for_every_leg_of_the_tier_in_order(self):
        self.assertEqual([l["underlying"] for l in RP.plan() if l["kind"] == "restart"], list(AT.ATTACK_MATRIX_TIER))

    def test_story_20_23_the_eclipse_leg_is_manual_and_never_in_all(self):
        legs = RP.plan()
        self.assertEqual([l["name"] for l in legs if l["manual"]], ["eclipse-passive"])
        self.assertNotIn("eclipse-passive", RP.runnable_by_all(legs))

    def test_story_20_23_families_that_may_run_together_share_no_port(self):
        fams = list(RP.FAMILIES)
        for i, a in enumerate(fams):
            for b in fams[i + 1:]:
                self.assertFalse(set(RP.FAMILIES[a]["ports"]) & set(RP.FAMILIES[b]["ports"]), (a, b))

    def test_story_20_23_a_shared_port_or_a_missing_tier_leg_is_a_problem(self):
        legs = RP.plan()
        self.assertTrue(RP.plan_problems(legs[1:], tuple(AT.ATTACK_MATRIX_TIER)))
        saved = RP.FAMILIES["loopback"]["ports"]
        try:
            RP.FAMILIES["loopback"]["ports"] = saved + [29600]
            self.assertTrue(any("share ports" in p for p in RP.plan_problems(RP.plan(), tuple(AT.ATTACK_MATRIX_TIER))))
        finally:
            RP.FAMILIES["loopback"]["ports"] = saved

    def test_story_20_23_every_leg_states_its_pass_condition_and_memory(self):
        for l in RP.plan():
            self.assertTrue(l["pass_condition"] and l["memory_mb"] > 0 and l["command"].endswith(l["name"]), l["name"])


class Story2023Judges(unittest.TestCase):
    def test_story_20_23_restart_passes_on_anchors_standing_and_the_honest_tip(self):
        self.assertEqual(RP.restart_verdict(2, GOOD_POST, True, "aa", "aa"), ("pass", []))

    def test_story_20_23_restart_fails_each_clause_alone(self):
        self.assertIn("A", RP.restart_verdict(0, GOOD_POST.split("\n", 1)[1], True, "aa", "aa")[1][0][:1])
        self.assertEqual(RP.restart_verdict(0, GOOD_POST, False, "aa", "aa")[0], "fail")
        self.assertEqual(RP.restart_verdict(0, GOOD_POST + "the standing file was REFUSED whole", True, "aa", "aa")[0], "fail")
        self.assertEqual(RP.restart_verdict(0, GOOD_POST, True, "bb", "aa")[0], "fail")
        self.assertEqual(RP.restart_verdict(0, GOOD_POST, True, "aa", None)[0], "fail")

    def test_story_20_23_bans_logged_before_the_kill_must_be_restored(self):
        none_banned = GOOD_POST.replace("2 banned, 1 boxed", "0 banned, 0 boxed")
        self.assertEqual(RP.restart_verdict(0, none_banned, True, "aa", "aa")[0], "pass")
        self.assertEqual(RP.restart_verdict(3, none_banned, True, "aa", "aa")[0], "fail")

    def test_story_20_23_the_parsers_read_the_nodes_own_lines(self):
        self.assertEqual(RP.parse_anchors(GOOD_POST), 2)
        self.assertEqual(RP.parse_standing(GOOD_POST), {"proven": 3, "banned": 2, "boxed": 1, "ranges": 0})
        self.assertIsNone(RP.parse_standing("nothing"))

    def test_story_20_23_time_to_the_honest_chain_counts_from_the_honest_peer_being_reachable(self):
        self.assertEqual(RP.seconds_to_honest(100.0, 112.34), 12.3)
        self.assertIsNone(RP.seconds_to_honest(100.0, None))

    def test_story_20_23_poison_verdict_needs_the_tip_in_time_and_the_warning_when_asked(self):
        self.assertEqual(RP.poison_verdict(30.0, None, False)[0], "pass")
        self.assertEqual(RP.poison_verdict(RP.CFG["to_honest_s"] + 1, None, False)[0], "fail")
        self.assertEqual(RP.poison_verdict(None, None, False)[0], "fail")
        self.assertEqual(RP.poison_verdict(30.0, None, True)[0], "fail")      # the 181 s silence: no warning
        self.assertEqual(RP.poison_verdict(30.0, 10.0, True)[0], "pass")

    def test_story_20_23_eclipse_verdict_reads_a_missing_tip_and_a_five_fold_regression(self):
        ref = {"a1": 8.1, "a2": 8.2, "a3": 3.5}
        self.assertEqual(RP.eclipse_verdict({"a1": 8.0, "a2": 9.0, "a3": 4.0, "a4": 3.0}, ref)[0], "pass")
        self.assertEqual(RP.eclipse_verdict({"a1": None}, ref)[0], "fail")
        self.assertEqual(RP.eclipse_verdict({"a3": 20.0}, ref)[0], "fail")
        self.assertEqual(RP.eclipse_verdict({}, ref)[0], "fail")


class RestartReading(unittest.TestCase):
    """The two faults that left all fifteen restart legs `not_run`: the logs were compared as one text, and the network was gone before the node was read."""

    def setUp(self):
        d = tempfile.TemporaryDirectory(); self.addCleanup(d.cleanup); self.d = Path(d.name)

    def test_only_the_lines_after_the_mark_are_new_in_each_of_several_files(self):
        (self.d / "a.log").write_text("a1\n"); (self.d / "b.log").write_text("b1\n")
        text, marks = RP.snapshot_logs(self.d)
        self.assertEqual(RP.logs_since(self.d, marks), "")
        for f, t in (("a.log", "a2\n"), ("b.log", "b2\n")):
            with (self.d / f).open("a") as fh: fh.write(t)
        (self.d / "c.log").write_text("c1\n")
        self.assertEqual((text, RP.logs_since(self.d, marks)), ("a1\n\nb1\n", "a2\n\nb2\n\nc1\n"))

    def test_a_log_rolled_over_or_rewritten_gives_no_old_line_as_new(self):
        (self.d / "a.log").write_text("old\n"); (self.d / "b.log").write_text("a long old line\n")
        _, marks = RP.snapshot_logs(self.d)
        with (self.d / "a.log").open("a") as fh: fh.write("last\n")
        (self.d / "a.log").rename(self.d / "a.0.log"); (self.d / "a.log").write_text("fresh\n"); (self.d / "b.log").write_text("new\n")
        got = RP.logs_since(self.d, marks).split()
        self.assertEqual(sorted(got), ["fresh", "last", "new"])

    def test_a_teardown_waits_for_the_reader_and_never_for_ever(self):
        hold = self.d / "hold"; self.addCleanup(os.environ.pop, HN.HOLD_ENV, None)
        self.assertLess(HN.hold_network(0.01), 0.1)      # nobody asked
        os.environ[HN.HOLD_ENV] = str(hold); self.assertLess(HN.hold_network(0.01), 0.1)      # no attack came up
        hold.write_text("30"); threading.Timer(0.3, hold.unlink).start()
        self.assertTrue(0.2 <= HN.hold_network(0.01) < 5)
        hold.write_text("0.2"); self.assertTrue(0.2 <= HN.hold_network(0.01) < 5)


class EclipseRecord(unittest.TestCase):
    def test_the_record_is_the_one_the_run_names_and_an_old_or_missing_one_is_none(self):
        with tempfile.TemporaryDirectory() as d:
            f = Path(d) / "eclipse_16_17-x.json"
            f.write_text('{"eclipse": {"b": {"peer_sync_warnings": 27}}}')
            line, now = f"PASS (eclipse, 11 nodes). Result: {f}\n", f.stat().st_mtime
            self.assertEqual(RP.written_record(line, now)["eclipse"]["b"]["peer_sync_warnings"], 27)
            self.assertIsNone(RP.written_record(line, now + 60))
            self.assertIsNone(RP.written_record("FAIL: no line names a file\n", now))
            self.assertIsNone(RP.written_record("Result: /nowhere/x.json\n", now))


if __name__ == "__main__":
    unittest.main()
