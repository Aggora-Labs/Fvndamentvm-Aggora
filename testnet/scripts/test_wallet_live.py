"""Story 21.28 (D-835): the planner and the pure judges of `wallet_live.py`. OWED in the no-test window (written, never run). Starts nothing: no node, no wallet, no port."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import wallet_live as WL  # noqa: E402

S = WL.schedule()
CAP = S["rewind_cap"]

def classes(settled_amount, settled_n, arriving_amount, arriving_n):
    return (f"Settled (found 1440 or more blocks below the last block scanned): {settled_amount} in {settled_n} note(s).\n"
            f"Arriving (found fewer than 1440 blocks below it; spendable, and a reorganisation can still undo it): {arriving_amount} in {arriving_n} note(s).\n")


LIST_OK = classes("20.000000000 AGC", 2, "0.000000000 AGC", 0)
LIST_Q = classes("20.000000000 AGC", 2, "10.000000000 AGC", 1)
FUNDED = classes("0.000000000 AGC", 0, "40.000000000 AGC", 4)


class Story2128Plan(unittest.TestCase):
    def test_story_21_28_the_plan_has_no_problem(self):
        self.assertEqual(WL.plan_problems(WL.plan()), [])

    def test_story_21_28_the_home_preset_payment_is_the_cap_plus_one_deep_and_the_last_block_below_the_floor(self):
        self.assertEqual(S["q0b_depth"], CAP + 1)
        self.assertEqual(S["q0b_block"], S["floor"] - 1)
        self.assertEqual(S["tip"], S["retention"] + 1)
        self.assertEqual(S["floor"], S["tip"] - CAP)

    def test_story_21_28_the_schedule_follows_the_nodes_constants_not_a_typed_one(self):
        other = dict(WL.ASSUMED, MAX_REWIND_DEPTH=300, ROOT_WINDOW_LEN=50)
        s2 = WL.schedule(other)
        self.assertEqual(s2["q0b_depth"], 301)
        self.assertEqual(s2["tip"], 351)
        p = WL.plan()
        p["schedule"] = s2
        self.assertEqual(WL.plan_problems(p), [])

    def test_story_21_28_a_bad_schedule_is_a_problem(self):
        p = WL.plan()
        p["schedule"] = dict(S, q0b_depth=CAP)
        self.assertTrue(any("cap + 1" in x for x in WL.plan_problems(p)))
        p["schedule"] = dict(S, q0b_block=S["floor"])
        self.assertTrue(any("below the floor" in x for x in WL.plan_problems(p)))
        p["schedule"] = dict(S, y_tip=S["x_tip"])
        self.assertTrue(any("heavier" in x for x in WL.plan_problems(p)))
        saved = dict(WL.CFG)
        try:
            WL.CFG["home_node"] = WL.CFG["archive"]
            self.assertTrue(any("different nodes" in x for x in WL.plan_problems(WL.plan())))
        finally:
            WL.CFG.clear()
            WL.CFG.update(saved)

    def test_story_21_28_the_plan_names_every_acceptance_step_and_states_pass_conditions_before_the_run(self):
        p = WL.plan()
        self.assertGreaterEqual(len(p["pass_conditions"]), 7)
        text = " ".join(p["steps"])
        for word in ("create", "scan", "send", "--second-node", "ARCHIVES", "check-receipt", "restore", "rescan", "cut 5|5", "heal"):
            self.assertIn(word, text)
        self.assertEqual(len(WL.PORTS), len(set(WL.PORTS)))

    def test_story_21_28_the_leg_is_registered_with_its_liveness_plan_and_the_cli(self):
        import liveness as LV
        self.assertIn("wallet-live", LV.LEG_SKIPS)
        src = (Path(__file__).resolve().parent / "agc_live.py").read_text()
        self.assertIn('ends_on_liveness("wallet-live")', src)
        self.assertIn('"wallet-live"', src)


class Story2128Judges(unittest.TestCase):
    def test_story_21_28_classes_name_the_cap_and_the_counts(self):
        self.assertEqual(WL.judge_classes(FUNDED, CAP, settled=0, arriving=4)[0], "pass")
        self.assertEqual(WL.judge_classes(FUNDED, CAP, settled=1)[0], "fail")
        self.assertEqual(WL.judge_classes(FUNDED, CAP + 1)[0], "fail")
        self.assertEqual(WL.judge_classes("nothing", CAP)[0], "fail")

    def test_story_21_28_same_notes_compares_counts_and_totals(self):
        self.assertEqual(WL.judge_same_notes(LIST_OK, LIST_OK, "x")[0], "pass")
        self.assertEqual(WL.judge_same_notes(LIST_OK, LIST_Q, "x")[0], "fail")

    def test_story_21_28_accepted_needs_the_nodes_words_and_a_known_length(self):
        ok = "Your node's answer: accepted. It holds the payment, pending a block.\nBuilt ... in a payment of 1551 bytes."
        self.assertEqual(WL.judge_accepted(ok, (1551, 1593), "q")[0], "pass")
        self.assertEqual(WL.judge_accepted(ok, (751,), "q")[0], "fail")
        self.assertEqual(WL.judge_accepted("refused", (751,), "q")[0], "fail")

    def test_story_21_28_status_pending_archived_and_included(self):
        inc = "Included, not yet archived: this payment is in block 11; this wallet waits until it is 1,440 blocks deep"
        arch = "Included: this payment is in block 11 of x. Archived at /w/archive/a.agcpay, with the scan's record."
        self.assertEqual(WL.judge_status_pending("pending, in no block", "s")[0], "pass")
        self.assertEqual(WL.judge_status_pending(inc, "s")[0], "fail")
        self.assertEqual(WL.judge_included_not_archived(inc, 11, "s")[0], "pass")
        self.assertEqual(WL.judge_included_not_archived(inc, 12, "s")[0], "fail")
        self.assertEqual(WL.judge_included_not_archived(arch, 11, "s")[0], "fail")
        self.assertEqual(WL.judge_archived(arch, 11, 1, "s")[0], "pass")
        self.assertEqual(WL.judge_archived(arch, 11, 2, "s")[0], "fail")
        self.assertEqual(WL.judge_archived(inc, 11, 1, "s")[0], "fail")

    def test_story_21_28_an_archived_line_must_name_the_block_whole_and_on_its_own_line(self):
        a11 = "Included: this payment is in block 11 of x. Archived at /w/archive/a, with the scan's record."
        a112 = a11.replace("block 11 ", "block 112 ")
        self.assertEqual(WL.judge_archived(a11, 11, 1, "s")[0], "pass")
        self.assertEqual(WL.judge_archived(a112, 11, 1, "s")[0], "fail")
        self.assertEqual(WL.judge_archived("Included: archived at /w/a\nthis payment is in block 11", 11, 1, "s")[0], "fail")
        self.assertEqual(WL.judge_reorg_sent("The chain this wallet scanned changed. That record is undone", a112, 11)[0], "pass")
        self.assertEqual(WL.judge_reorg_sent("The chain this wallet scanned changed. That record is undone", a11, 11)[0], "fail")

    def test_story_21_28_the_leg_refuses_to_mine_down_and_has_no_dead_branches(self):
        src = (Path(__file__).resolve().parent / "wallet_live.py").read_text()
        self.assertIn("is already above the target", src)
        self.assertNotIn("pass       # re-recorded", src)
        self.assertIn("except subprocess.TimeoutExpired", src)
        self.assertIn("leg_started", src)

    def test_story_21_28_second_node_must_agree_over_blocks(self):
        ok = "x and y agree on the block hash and the note root of all 256 blocks they both served, up to block 1641."
        self.assertEqual(WL.judge_two_nodes_agree(ok, "s")[0], "pass")
        self.assertEqual(WL.judge_two_nodes_agree("Nothing was compared: ...", "s")[0], "fail")
        self.assertEqual(WL.judge_two_nodes_agree(ok.replace("256", "0"), "s")[0], "fail")

    def test_story_21_28_found_reads_height_and_depth_words(self):
        out = "Found a payment of 10.000000000 AGC in block 1642, 1 block deep; until it is 1440 blocks deep a reorganisation can still undo it.\n"
        self.assertEqual(WL.judge_found(out, 1642, "r", depth_words="1 block deep")[0], "pass")
        self.assertEqual(WL.judge_found(out, 1643, "r")[0], "fail")
        self.assertEqual(WL.judge_found(out, 1642, "r", depth_words="2 blocks deep")[0], "fail")

    def test_story_21_28_files_beside_the_wallet(self):
        self.assertEqual(WL.judge_files({"archive": ["a"], "outbox": []}, 1, ["a"], "s")[0], "pass")
        self.assertEqual(WL.judge_files({"archive": [], "outbox": []}, 1, [], "s")[0], "fail")
        self.assertEqual(WL.judge_files({"archive": ["a"], "outbox": ["a"]}, 1, ["a"], "s")[0], "fail")

    def test_story_21_28_the_receiving_wallet_must_say_the_chain_was_reorganised(self):
        scan = "The chain was reorganised: 1 note(s) found above block 1641 were removed and the blocks scanned again.\n"
        self.assertEqual(WL.judge_reorg_received(scan, LIST_OK, LIST_OK, 1642)[0], "pass")
        self.assertEqual(WL.judge_reorg_received("Nothing found.", LIST_OK, LIST_OK, 1642)[0], "fail")
        self.assertEqual(WL.judge_reorg_received(scan, LIST_OK, LIST_Q, 1642)[0], "fail")           # Q's note still listed
        self.assertEqual(WL.judge_reorg_received(scan.replace("1641", "1642"), LIST_OK, LIST_OK, 1642)[0], "fail")   # the rollback is not below Q's block
        self.assertEqual(WL.judge_reorg_received(scan.replace("1 note(s)", "0 note(s)"), LIST_OK, LIST_OK, 1642)[0], "fail")

    def test_story_21_28_the_sending_wallet_must_undo_its_record(self):
        scan = "The chain this wallet scanned changed, or is being read again: the payment kept at /w/o/a was recorded as included in block 1642. That record is undone, and this wallet no longer counts it."
        self.assertEqual(WL.judge_reorg_sent(scan, "pending", 1642)[0], "pass")
        self.assertEqual(WL.judge_reorg_sent("nothing", "pending", 1642)[0], "fail")
        self.assertEqual(WL.judge_reorg_sent(scan, "this payment is in block 1642", 1642)[0], "fail")

    def test_story_21_28_the_halves_must_differ_and_sit_at_the_schedule(self):
        self.assertEqual(WL.judge_halves_differ("aa", "bb", S["x_tip"], S["y_tip"], S)[0], "pass")
        self.assertEqual(WL.judge_halves_differ("aa", "aa", S["x_tip"], S["y_tip"], S)[0], "fail")
        self.assertEqual(WL.judge_halves_differ("aa", "bb", S["x_tip"], S["y_tip"] - 1, S)[0], "fail")

    def test_story_21_28_the_verdict_needs_every_part_judged_and_passing(self):
        names = ["1_create_fund_scan", "2_send_status_second_node", "3_home_node_send_deep_mine", "4_archive_at_depth", "5_home_node_at_depth", "6_restore_rescan", "7_reorganisation"]
        parts = {n: ("pass", []) for n in names}
        self.assertEqual(WL.verdict(parts)[0], "pass")
        self.assertEqual(WL.verdict({k: v for k, v in parts.items() if k != names[-1]})[0], "fail")
        parts[names[0]] = ("fail", ["x"])
        self.assertEqual(WL.verdict(parts)[0], "fail")

    def test_check_blocks_must_read_every_block_and_a_pruning_node_must_be_refused(self):
        fine = "Checked blocks 1 to 1641 as your node (127.0.0.1:28201) served them whole: every byte matches the block this wallet scanned. This wallet tried its keys on all 2 payment(s) in them, and it holds every one that opens."
        self.assertEqual(WL.judge_blocks_checked({"rc": 0, "stdout": fine}, 1641, 2)[0], "pass")
        for bad in ({"rc": 1, "stdout": fine}, {"rc": 0, "stdout": ""}, {"rc": 0, "stdout": fine.replace("blocks 1 to", "blocks 9 to")}, {"rc": 0, "stdout": fine.replace("all 2", "all 1")}):
            self.assertEqual(WL.judge_blocks_checked(bad, 1641, 2)[0], "fail", bad)
        pruned = "The check stopped at block 1: your node (x) is a pruning node and holds no whole block below 201, so it cannot serve old blocks."
        self.assertEqual(WL.judge_blocks_refused_as_pruned({"rc": 1, "stderr": pruned})[0], "pass")
        for bad in ({"rc": 0, "stdout": fine}, {"rc": 1, "stderr": "another error"}, {"rc": -1, "stderr": pruned}):
            self.assertEqual(WL.judge_blocks_refused_as_pruned(bad)[0], "fail", bad)

    def test_the_run_takes_its_reading_before_the_heal_and_ends_on_spaced_blocks(self):
        # it mines a day of blocks in minutes, so L6 judges the pushes from here on, and needs blocks at a calm pace to judge them on
        import inspect
        src = inspect.getsource(WL.run)
        self.assertLess(src.index('yb = L.mine('), src.index("L.mark_mass_mining_done(net)"))
        self.assertLess(src.index("L.mark_mass_mining_done(net)"), src.index('"unban-all-peers"'))
        self.assertLess(src.index('["unban-all-peers"]'), src.index("L.mine_spaced(a, net, res"))
        self.assertLess(src.index("L.mine_spaced(a, net, res"), src.index('L.require_single_tip(net, "final"'))

    def test_the_run_names_a_node_only_to_commands_that_take_one(self):
        # a call the wallet refuses costs a whole run on ten nodes, and no run of the judges shows it
        import ast
        import re
        main = (WL.REPO / "wallet" / "src" / "main.rs").read_text()
        line = re.search(r"if !matches!\(cmd\.as_deref\(\), Some\(([^)]*)\)\) && node\.is_some\(\)", main).group(1)
        takes_a_node = set(re.findall(r'"([a-z-]+)"', line))
        self.assertLessEqual({"send", "scan", "status"}, takes_a_node)
        seen = set()
        for call in ast.walk(ast.parse(Path(WL.__file__).read_text())):
            if isinstance(call, ast.Call) and isinstance(call.func, ast.Attribute) and getattr(call.func.value, "id", None) == "W" and call.func.attr in ("run", "must"):
                self.assertIsInstance(call.args[2], ast.Constant, f"line {call.lineno}: the command is not written out, so it cannot be checked")
                if any(k.arg in ("node", "second") for k in call.keywords):
                    seen.add(call.args[2].value)
        self.assertEqual(seen - takes_a_node, set())
        self.assertIn("check-blocks", seen)

    def test_story_21_28_created_needs_an_address_a_seed_and_the_file(self):
        out = "Wallet created at /w/S.agcw.\nYour address: AAAA (local)\n" + "".join(f"{i:>3}. word{i}\n" for i in range(1, 25))
        self.assertEqual(WL.judge_created(out, "S", True)[0], "pass")
        self.assertEqual(WL.judge_created(out, "S", False)[0], "fail")
        self.assertEqual(WL.judge_created("nothing", "S", True)[0], "fail")


if __name__ == "__main__":
    unittest.main()
