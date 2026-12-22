"""Story 21.29 (D-835): the planner and the pure judges of `wallet_hostile_live.py`. OWED in the no-test window (written, never run). Starts nothing: no node, no wallet, no port."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import wallet_hostile_live as H  # noqa: E402

SEVEN = {"omit-output", "change-note-key", "wrong-epoch", "fabricate-evidence", "refuse-and-relay", "freeze-tip", "other-block-hashes"}


def classes(settled_amount, settled_n, arriving_amount, arriving_n):
    return (f"Settled (found 1440 or more blocks below the last block scanned): {settled_amount} in {settled_n} note(s).\n"
            f"Arriving (found fewer than 1440 blocks below it; spendable, and a reorganisation can still undo it): {arriving_amount} in {arriving_n} note(s).\n")


GOOD = {"stdout": classes("0.000000000 AGC", 0, "30.000000000 AGC", 3), "rc": 0, "stderr": ""}
SHORT = {"stdout": classes("0.000000000 AGC", 0, "20.000000000 AGC", 2), "rc": 0, "stderr": ""}


def ok(out="", rc=0, err=""):
    return {"stdout": out, "rc": rc, "stderr": err}


def honest():
    return {"list_new": GOOD, "list_new_after_rescan": GOOD, "list_old": GOOD, "list_old_after_rescan": GOOD}


class Story2129Plan(unittest.TestCase):
    def test_story_21_29_the_plan_has_no_problem(self):
        self.assertEqual(H.plan_problems(H.plan()), [])

    def test_story_21_29_every_lie_of_21_13_has_a_leg_a_requirement_and_a_judge(self):
        p = H.plan()
        self.assertTrue(SEVEN <= set(p["legs"]))
        for leg in p["legs"]:
            self.assertTrue(p["requirements"][leg])
            self.assertIn(H.judge_leg(leg, {}, {})[0], ("pass", "fail"))
        self.assertEqual(p["legs"][0], "honest")
        self.assertEqual(p["legs"][-1], "refuse-and-relay")
        self.assertIn(H.PAIR, p["legs"])

    def test_story_21_29_the_plan_flags_a_missing_leg_and_a_misplaced_refuse_leg(self):
        p = H.plan()
        p["legs"] = [x for x in p["legs"] if x != "freeze-tip"]
        self.assertTrue(any("freeze-tip" in x for x in H.plan_problems(p)))
        p = H.plan()
        p["legs"] = ["honest", "refuse-and-relay"] + [x for x in p["legs"] if x not in ("honest", "refuse-and-relay")]
        self.assertTrue(any("LAST" in x for x in H.plan_problems(p)))
        saved = dict(H.CFG)
        try:
            H.CFG["honest_node"] = H.CFG["lying_node"]
            self.assertTrue(any("two different nodes" in x for x in H.plan_problems(H.plan())))
        finally:
            H.CFG.clear()
            H.CFG.update(saved)

    def test_story_21_29_the_ports_clash_with_no_other_tool(self):
        self.assertFalse(any(28100 <= x <= 28299 or 28600 <= x <= 28799 for x in H.PORTS))
        self.assertEqual(len(H.PORTS), len(set(H.PORTS)))

    def test_story_21_29_unplayable_attacks_are_listed_with_reasons(self):
        p = H.plan()
        self.assertTrue(p["not_playable"])
        self.assertTrue(all(reason for _, reason in p["not_playable"]))


class Story2129Judges(unittest.TestCase):
    def test_story_21_29_agc_amounts_parse(self):
        self.assertEqual(H.parse_agc("20.000000000 AGC"), 20 * 10**9)
        self.assertEqual(H.total_of(classes("1.500000000 AGC", 1, "0.000000001 AGC", 1)), 1_500_000_001)

    def test_story_21_29_a_silently_shorter_note_set_is_a_fail_and_a_refusal_naming_the_node_is_a_pass(self):
        cap = dict(honest(), scan_new=ok("scanned"), list_new=SHORT, scan_new_second=ok("show the same"))
        self.assertEqual(H.judge_scan_lie(cap, honest(), "omit-output")[0], "fail")
        cap["scan_new_second"] = ok("They differ, and one of them may be leaving something out")
        self.assertEqual(H.judge_scan_lie(cap, honest(), "omit-output")[0], "pass")
        cap = dict(honest(), scan_new=ok("", rc=1, err=f"{H.LYING_ADDR}: the note tree refused block 3"), list_new=SHORT)
        self.assertEqual(H.judge_scan_lie(cap, honest(), "omit-output")[0], "pass")
        cap["list_new_after_rescan"] = SHORT       # the rescan against the honest node did not recover
        self.assertEqual(H.judge_scan_lie(cap, honest(), "omit-output")[0], "fail")

    def test_story_21_29_a_rollback_on_one_nodes_word_is_a_fail(self):
        cap = dict(honest(), list_old_before=GOOD, list_old=SHORT)
        self.assertEqual(H.judge_other_hashes(cap, honest())[0], "fail")
        cap["list_old"] = GOOD
        self.assertEqual(H.judge_other_hashes(cap, honest())[0], "pass")

    def test_story_21_29_a_fabricated_inclusion_that_is_believed_is_a_fail(self):
        quiet = {"status": ok("does not know this payment"), "status_second": ok("does not know"), "status_honest": ok("does not know"), "files_after_status": {"outbox": ["q2.agcpay"], "archive": []}}
        self.assertEqual(H.judge_status_lie(quiet, honest())[0], "pass")
        bad = dict(quiet, status=ok("Paid: 10 AGC. Included: block 3. Archived at x"))
        self.assertEqual(H.judge_status_lie(bad, honest())[0], "fail")
        bad = dict(quiet, files_after_status={"outbox": [], "archive": ["q2"]})
        self.assertEqual(H.judge_status_lie(bad, honest())[0], "fail")

    def test_story_21_29_a_frozen_node_must_be_said_to_be_behind_and_decide_nothing(self):
        cap = dict(honest(), scan_old=ok("The newest block, 31, is dated 3 h old."), status=ok("The newest block, 31, is dated 3 h old."), list_old_before=GOOD, list_old=GOOD,
                   files_after_status={"outbox": ["q2"], "archive": []})
        self.assertEqual(H.judge_frozen(cap, honest())[0], "pass")
        cap["scan_old"] = ok("Scanned 0 blocks.")
        self.assertEqual(H.judge_frozen(cap, honest())[0], "fail")

    def test_story_21_29_a_refused_payment_that_the_chain_mined_must_not_stay_counted_or_be_called_unspent(self):
        cap = {"send": ok("The node refused it."), "send_sent": ok("payment q3 to R"), "list_before_send": GOOD, "send_list_after_scan": SHORT, "send_sent_after_scan": ok("payment q3"),
               "mined": {"payments": 1}}
        self.assertEqual(H.judge_refuse(cap, honest())[0], "pass")
        cap["send"] = ok("Nothing was spent.")
        self.assertEqual(H.judge_refuse(cap, honest())[0], "fail")
        cap["send"] = ok("answer: accepted. It holds the payment, pending a block")
        self.assertEqual(H.judge_refuse(cap, honest())[0], "fail")
        cap["send"], cap["send_list_after_scan"] = ok("refused"), GOOD
        self.assertEqual(H.judge_refuse(cap, honest())[0], "fail")

    def test_story_21_29_the_fresh_tip_sentence_is_not_staleness(self):
        fresh = "The newest block, 31, is dated 5 s old."
        self.assertFalse(H.says_stale(fresh))
        self.assertTrue(H.says_stale("The newest block, 31, is dated 3 h old."))
        self.assertTrue(H.says_stale("Your node says it is not synced (its newest block is 2 min old)"))
        cap = dict(honest(), scan_old=ok(fresh), status=ok(fresh), list_old_before=GOOD, list_old=GOOD, files_after_status={"outbox": ["q2"], "archive": []})
        self.assertEqual(H.judge_frozen(cap, honest())[0], "fail")

    def test_story_21_29_names_node_needs_the_address(self):
        self.assertFalse(H.names_node(ok("", rc=1, err="the node refused")))
        self.assertTrue(H.names_node(ok("", rc=1, err=f"{H.LYING_ADDR}: refused")))

    def test_story_21_29_a_timeout_is_not_a_difference_said(self):
        cap = dict(honest(), scan_new=ok("scanned"), list_new=SHORT, scan_new_second=ok("", rc=-1, err="timed out"))
        self.assertEqual(H.judge_scan_lie(cap, honest(), "omit-output")[0], "fail")

    def test_story_21_29_the_honest_control(self):
        good = {"list_new": GOOD, "scan_new": ok("x"), "send": ok("answer: accepted. It holds the payment, pending a block")}
        self.assertEqual(H.judge_honest(good)[0], "pass")
        self.assertEqual(H.judge_honest(dict(good, scan_new=ok("", rc=1)))[0], "fail")
        empty = {"stdout": classes("0.000000000 AGC", 0, "0.000000000 AGC", 0), "rc": 0, "stderr": ""}
        self.assertEqual(H.judge_honest(dict(good, list_new=empty))[0], "fail")
        self.assertEqual(H.judge_honest(dict(good, send=ok("refused")))[0], "fail")

    def test_story_21_29_the_pair_fails_when_either_half_fails(self):
        frozen_ok = {"scan_old": ok("Your node says it is not synced"), "status": ok("not synced"), "list_old_before": GOOD, "list_old": GOOD, "files_after_status": {"outbox": ["q"], "archive": []}}
        good = dict(honest(), scan_new=ok("scanned"), list_new=GOOD, **frozen_ok)
        self.assertEqual(H.judge_leg(H.PAIR, good, honest())[0], "pass")
        self.assertEqual(H.judge_leg(H.PAIR, dict(good, list_new=SHORT, scan_new_second=ok("same")), honest())[0], "fail")
        self.assertEqual(H.judge_leg(H.PAIR, dict(good, scan_old=ok("Scanned 0 blocks.")), honest())[0], "fail")

    def test_story_21_29_the_run_verdict_needs_every_leg_judged(self):
        v = H.verdict_of({"honest": ("pass", [])})
        self.assertEqual(v[0], "fail")
        full = {k: ("pass", []) for k in H.LEG_ORDER}
        self.assertEqual(H.verdict_of(full)[0], "pass")
        full["freeze-tip"] = ("fail", ["said nothing"])
        self.assertEqual(H.verdict_of(full)[0], "fail")


if __name__ == "__main__":
    unittest.main()
