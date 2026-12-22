"""Story 20.23 (D-834): the planner and the pure judges of `restart_poison_legs.py`. OWED in the no-test window (written, never run). Starts nothing."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import agc_attack as AT  # noqa: E402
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


if __name__ == "__main__":
    unittest.main()
