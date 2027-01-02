#!/usr/bin/env python3
"""Story 16.31 (D-823): tests for liveness.py and the guard on the harness's own numbers. No network needed:  python3 -m unittest testnet/scripts/test_liveness.py

Each check is run on a fake reader with a case that must pass and the case of its row in the story's table that must FAIL (and fail BY NAME). The guard test
reads every script in testnet/scripts and fails when a module-level integer is neither read from `agc_node --print-constants` nor on the allowlist below, with a
reason each."""
import ast
import json
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import liveness as LV  # noqa: E402
import agc_live as L  # noqa: E402

HERE = Path(__file__).resolve().parent

CONSTS = {"AGC_BLOCK_RELAY_SEND_DEADLINE_MS": 10_000, "AGC_PEER_SYNC_POLL_INTERVAL_MS": 2_000, "AGC_RELAY_MAX_ATTEMPTS": 3, "AGC_RELAY_SEND_DEADLINE_MS": 10_000,
          "AGC_RELAY_RETRY_DELAY_MS": 500}


class Clock:
    """A fake clock: `sleep` advances it, so a check that waits T seconds takes no time."""
    def __init__(self):
        self.t = 0.0

    def __call__(self):
        return self.t

    def sleep(self, s):
        self.t += s


def bounds_file(**named):
    """A bounds.json with the given {name: runs} (each with a record file name)."""
    d = Path(tempfile.mkdtemp()) / "bounds.json"
    d.write_text(json.dumps({k: {"runs_s": v, "record_files": ["rec.json"]} for k, v in named.items()}))
    return d


class Constants(unittest.TestCase):
    def test_a_flat_object_of_integers_is_read_and_anything_else_fails(self):
        self.assertEqual(LV.parse_constants('{"A": 1}\n'), {"A": 1})
        for bad in ("", "nope", "[1]", "{}", '{"A": "1"}', '{"A": 1.5}', '{"A": true}'):
            with self.assertRaises(LV.Fail, msg=bad):
                LV.parse_constants(bad)

    def test_a_name_the_node_does_not_print_fails_by_name(self):
        with self.assertRaises(LV.Fail) as e:
            LV.need({"A": 1}, "A", "NO_SUCH_CONSTANT")
        self.assertIn("NO_SUCH_CONSTANT", str(e.exception))
        self.assertEqual(LV.need({"A": 1, "B": 2}, "B", "A"), [2, 1])

    def test_the_built_node_prints_its_constants_and_touches_no_file(self):
        node = L.BIN / "agc_node"
        if not node.exists():
            self.skipTest(f"{node} is not built")
        with tempfile.TemporaryDirectory() as home, tempfile.TemporaryDirectory() as cwd:
            r = subprocess.run([str(node), "--print-constants", "--network", "localnet"], capture_output=True, text=True, cwd=cwd, env={"HOME": home, "PATH": "/usr/bin:/bin"},
                               timeout=60)
            self.assertEqual(r.returncode, 0, r.stderr)
            k = LV.parse_constants(r.stdout)
            self.assertEqual(list(Path(home).iterdir()), [], "the flag created something under HOME")
            self.assertEqual(list(Path(cwd).iterdir()), [], "the flag created something in the working directory")
        self.assertEqual(k["BLOCKS_PER_EPOCH"], L.EPOCH_LEN)
        self.assertEqual(LV.need(k, "AGC_RELAY_MAX_ATTEMPTS"), [3])

    def test_the_harness_numbers_the_node_owns_are_the_nodes(self):
        self.assertEqual((L.REWIND, L.MATURITY, L.EPOCH_LEN, L.ROSTER_LEN), (L.K["MAX_REWIND_DEPTH"], L.K["AGC_COINBASE_MATURITY_LOCALNET"],
                                                                              L.K["BLOCKS_PER_EPOCH"], L.K["CITY_COUNT"]))
        self.assertEqual(L.RETENTION, L.K["ROOT_WINDOW_LEN"] + L.K["MAX_REWIND_DEPTH"])
        self.assertEqual(L.MVP_AWARDS_PER_CITY_PER_BLOCK, L.K["MAX_AWARDS_PER_CITY_PER_BLOCK"])
        self.assertEqual((L.WIRE_ONE_INPUT, L.WIRE_TWO_INPUT), (L.K["WIRE_ONE_INPUT"], L.K["WIRE_TWO_INPUT"]))


class Bounds(unittest.TestCase):
    def test_a_recorded_bound_is_three_times_the_slowest_of_at_least_three_runs(self):
        T, why = LV.recorded_bound("x", bounds_file(x=[74.3, 60.0, 61.1]))
        self.assertAlmostEqual(T, 3 * 74.3)
        self.assertIn("rec.json", why)
        self.assertIn("3 x slowest of 3", why)

    def test_fewer_than_three_runs_or_no_record_is_no_bound(self):
        self.assertIsNone(LV.recorded_bound("x", bounds_file(x=[74.3, 60.0]))[0])
        self.assertIsNone(LV.recorded_bound("y", bounds_file(x=[1, 2, 3]))[0])
        self.assertIsNone(LV.recorded_bound("x", Path("/nonexistent/bounds.json"))[0])

    def test_the_relay_bound_is_the_relays_own_retry_arithmetic(self):
        T, why = LV.l2_bound(CONSTS)
        self.assertEqual(T, 2 * (10 + 0.5) + 10)
        self.assertIn("SEND_DEADLINE", why)
        self.assertNotEqual(T, 900)


class L1(unittest.TestCase):
    def run_l1(self, reader, want="aa" * 32, excluded=None, apply_runs=(1.0, 2.0, 1.5), nodes=(0, 1, 2)):
        c = Clock()
        bf = bounds_file(block_apply_s=list(apply_runs)) if apply_runs else Path("/nonexistent/b.json")
        return LV.l1_convergence(CONSTS, lambda ns: reader(c(), ns), list(nodes), want, excluded, outer_timeout=60, bounds_path=bf, clock=c, sleep=c.sleep)

    def test_one_tip_equal_to_the_last_mined_block_passes_with_a_stated_bound(self):
        r = self.run_l1(lambda t, ns: {i: {"hash": "aa" * 32, "height": 5} for i in ns})
        self.assertEqual(r["status"], LV.PASS)
        self.assertEqual(r["T_s"], 10 + 2 * 2 + 3 * 2.0)
        self.assertIn("SEND_DEADLINE", r["T_source"])

    def test_a_node_with_no_peers_never_converges_and_the_red_names_l1(self):
        r = self.run_l1(lambda t, ns: {i: {"hash": ("aa" * 32 if i != 2 else "bb" * 32), "height": 5} for i in ns})
        self.assertEqual(r["status"], LV.FAILED)
        self.assertEqual(r["check"], "L1")
        self.assertIn("bbbbbbbbbb", r["detail"])

    def test_converging_on_some_other_hash_is_red(self):
        r = self.run_l1(lambda t, ns: {i: {"hash": "cc" * 32, "height": 5} for i in ns})
        self.assertEqual(r["status"], LV.FAILED)

    def test_a_tip_that_arrives_after_T_is_red_and_a_down_node_is_red(self):
        late = self.run_l1(lambda t, ns: {i: {"hash": "aa" * 32 if t > 40 else "00" * 32, "height": 5} for i in ns}, apply_runs=(1.0, 1.0, 1.0))
        self.assertEqual(late["status"], LV.FAILED)
        down = self.run_l1(lambda t, ns: {i: (None if i == 1 else {"hash": "aa" * 32, "height": 5}) for i in ns})
        self.assertEqual(down["status"], LV.FAILED)
        self.assertIn("DOWN", down["detail"])

    def test_without_want_or_with_an_unnamed_exclusion_it_fails_loudly(self):
        for want in (None, ""):
            with self.assertRaises(LV.Fail):
                self.run_l1(lambda t, ns: {}, want=want)
        with self.assertRaises(LV.Fail):
            self.run_l1(lambda t, ns: {}, excluded={2: ""})

    def test_a_named_exclusion_is_in_the_result_and_the_node_is_not_read(self):
        asked = []

        def reader(t, ns):
            asked.append(list(ns))
            return {i: {"hash": "aa" * 32, "height": 5} for i in ns}
        r = self.run_l1(reader, excluded={2: "a hostile frozen node"})
        self.assertEqual(r["status"], LV.PASS)
        self.assertEqual(r["excluded"], {"2": "a hostile frozen node"})
        self.assertTrue(all(2 not in a for a in asked))

    def test_without_a_recorded_apply_it_measures_and_is_never_a_pass(self):
        r = self.run_l1(lambda t, ns: {i: {"hash": "aa" * 32, "height": 5} for i in ns}, apply_runs=None)
        self.assertEqual(r["status"], LV.NOT_AVAILABLE)
        self.assertIsNone(r["T_s"])


class L2(unittest.TestCase):
    PAY = [{"id": "p0", "admitted_by": 1}]

    def run_l2(self, status, miner=False, refusals=None, nodes=(0, 1, 2)):
        c = Clock()
        return LV.l2_relay(CONSTS, self.PAY, list(nodes), status, lambda: miner, refusals, clock=c, sleep=c.sleep)

    def test_every_node_pending_passes_within_the_relays_arithmetic(self):
        r = self.run_l2(lambda i, p: {"state": "pending"})
        self.assertEqual((r["status"], r["T_s"]), (LV.PASS, 31.0))

    def test_a_payment_that_never_reaches_a_node_is_red_naming_the_payment_and_the_node(self):
        r = self.run_l2(lambda i, p: {"state": "pending" if i != 2 else "unknown"})
        self.assertEqual(r["status"], LV.FAILED)
        self.assertIn("p0", r["detail"])
        self.assertIn("node 2", r["detail"])
        self.assertIn("admitted by node 1", r["detail"])

    def test_a_payment_that_arrives_too_late_is_red(self):
        c = Clock()
        r = LV.l2_relay(CONSTS, self.PAY, [0, 1], lambda i, p: {"state": "pending" if c() > 40 else "unknown"}, lambda: False, None, clock=c, sleep=c.sleep)
        self.assertEqual(r["status"], LV.FAILED)

    def test_a_named_refusal_passes_and_is_recorded(self):
        r = self.run_l2(lambda i, p: {"state": "pending" if i != 2 else "unknown"}, refusals={("p0", 2): "NullifierAlreadySpent"})
        self.assertEqual(r["status"], LV.PASS)
        self.assertEqual(r["measured"]["refused"], {"p0@2": "NullifierAlreadySpent"})
        bad = self.run_l2(lambda i, p: {"state": "unknown"}, refusals={("p0", 2): "  "})
        self.assertEqual(bad["status"], LV.FAILED, "an unnamed refusal is not a reason")

    def test_a_miner_running_refuses_the_check_instead_of_passing_it(self):
        with self.assertRaises(LV.Fail) as e:
            self.run_l2(lambda i, p: {"state": "pending"}, miner=True)
        self.assertIn("mining is active", str(e.exception))
        self.assertIn("L2 would hide relay", str(e.exception))

    def test_no_payment_is_not_a_pass(self):
        with self.assertRaises(LV.Fail):
            LV.l2_relay(CONSTS, [], [0], lambda i, p: {}, lambda: False)


class L3(unittest.TestCase):
    def test_a_wiped_node_that_syncs_within_three_times_the_slowest_recorded_run_passes(self):
        bf = bounds_file(wiped_sync_s=[74.3, 60.0, 70.0])
        self.assertEqual(LV.l3_wiped_sync(80.0, 9, True, bf)["status"], LV.PASS)
        late = LV.l3_wiped_sync(300.0, 9, True, bf)
        self.assertEqual((late["status"], late["check"]), (LV.FAILED, "L3"))
        self.assertIn("300", late["detail"])

    def test_a_node_that_stays_at_height_zero_is_red_by_name(self):
        r = LV.l3_wiped_sync(None, 9, False, bounds_file(wiped_sync_s=[74.3, 60.0, 70.0]))
        self.assertEqual((r["check"], r["status"]), ("L3", LV.FAILED))
        self.assertIn("node 9", r["detail"])

    def test_story_16_32_the_slow_node_is_judged_against_its_own_record_not_the_fast_one(self):
        bf = bounds_file(wiped_sync_s=[74.3, 60.0, 70.0], wiped_sync_s_production_slow_node=[560.0, 570.0, 566.0])
        self.assertEqual(LV.l3_wiped_sync(566.7, 9, True, bf)["status"], LV.FAILED)       # the fast bound (3 x 74.3) is red on an honest slow run
        ok = LV.l3_wiped_sync(566.7, 9, True, bf, "wiped_sync_s_production_slow_node")
        self.assertEqual(ok["status"], LV.PASS)
        self.assertEqual(LV.l3_wiped_sync(1800.0, 9, True, bf, "wiped_sync_s_production_slow_node")["status"], LV.FAILED)
        self.assertEqual(LV.l3_wiped_sync(566.7, 9, True, bounds_file(wiped_sync_s=[1, 2, 3]), "wiped_sync_s_production_slow_node")["status"], LV.NOT_AVAILABLE)

    def test_without_three_recorded_runs_it_is_not_a_pass(self):
        r = LV.l3_wiped_sync(74.3, 9, True, bounds_file(wiped_sync_s=[74.3]))
        self.assertEqual(r["status"], LV.NOT_AVAILABLE)


class L4(unittest.TestCase):
    def test_the_patterns_match_their_sample_once(self):
        LV.l4_positive_control()
        with unittest_patch(LV, "L4_SAMPLES", {"box": "a reworded line", "ban": LV.L4_SAMPLES["ban"]}):
            with self.assertRaises(LV.Fail):
                LV.l4_positive_control()

    def test_a_clean_log_passes_and_a_not_heavier_box_is_red(self):
        clean = LV.l4_no_box_or_ban([0, 1], lambda i: "info: nothing to see\n")
        self.assertEqual((clean["status"], clean["measured"]["boxes"], clean["measured"]["bans"]), (LV.PASS, 0, 0))
        boxed = LV.l4_no_box_or_ban([0, 1], lambda i: "x\n" + LV.L4_SAMPLES["box"] + "\n" if i == 1 else "")
        self.assertEqual((boxed["check"], boxed["status"]), ("L4", LV.FAILED))
        self.assertIn("node 1", boxed["detail"])
        banned = LV.l4_no_box_or_ban([0], lambda i: LV.L4_SAMPLES["ban"])
        self.assertEqual(banned["status"], LV.FAILED)

    def test_an_honest_pruning_peers_refusal_is_recorded_not_failed(self):
        r = LV.l4_no_box_or_ban([0], lambda i: "peer x: it prunes below 300 (a pruning peer)\npruned below 300\n")
        self.assertEqual(r["status"], LV.PASS)
        self.assertGreaterEqual(r["measured"]["pruned_refusals_logged"], 1)
        r = LV.l4_no_box_or_ban([0], lambda i: "peer x: it prunes below 300 (a pruning peer)\n")
        self.assertEqual(r["measured"]["pruned_refusals_logged"], 1, "the node's own words")

    def test_a_missing_log_is_a_failure_of_the_check_not_a_pass(self):
        with self.assertRaises(LV.Fail):
            LV.l4_no_box_or_ban([0], lambda i: None)


class L5(unittest.TestCase):
    def readers(self, counters, digests=None, tips=None):
        tips = tips or {i: {"hash": "aa" * 32, "height": 9} for i in range(len(counters))}
        digests = digests or {i: "d" * 16 for i in range(len(counters))}
        return (lambda ns: {i: tips.get(i) for i in ns}, lambda i: {"digest": digests[i], "tip_height": 9}, lambda ns: {i: counters[i] for i in ns})

    def test_equal_counters_pass(self):
        c = {i: {0: (5, 1), 1: (0, 0)} for i in range(3)}
        r = LV.l5_agreement([0, 1, 2], *self.readers(c))
        self.assertEqual((r["status"], r["measured"]["cities_nonzero"]), (LV.PASS, 2))

    def test_a_node_that_answers_the_next_citys_counter_is_red_naming_the_city(self):
        c = {i: {0: (5, 1), 1: (0, 0)} for i in range(3)}
        c[2] = {0: (0, 0), 1: (5, 1)}        # shifted by one city
        r = LV.l5_agreement([0, 1, 2], *self.readers(c))
        self.assertEqual((r["check"], r["status"]), ("L5", LV.FAILED))
        self.assertIn("city 0", r["detail"])
        self.assertIn("node 2", r["detail"])
        # the same shift where every city carries a counter: the values differ, and the first differing city is named
        c2 = {i: {0: (5, 1), 1: (7, 0)} for i in range(3)}
        c2[2] = {0: (7, 0), 1: (5, 1)}
        r2 = LV.l5_agreement([0, 1, 2], *self.readers(c2))
        self.assertEqual(r2["status"], LV.FAILED)
        self.assertIn("city 0: node 0 says (5, 1), node 2 says (7, 0)", r2["detail"])

    def test_different_heights_hashes_foundation_digests_or_a_silent_node_are_red(self):
        c = {i: {0: (1, 1)} for i in range(3)}
        for tips in ({0: {"hash": "aa" * 32, "height": 9}, 1: {"hash": "aa" * 32, "height": 9}, 2: {"hash": "bb" * 32, "height": 9}},
                     {0: {"hash": "aa" * 32, "height": 9}, 1: {"hash": "aa" * 32, "height": 9}, 2: {"hash": "aa" * 32, "height": 8}},
                     {0: {"hash": "aa" * 32, "height": 9}, 1: {"hash": "aa" * 32, "height": 9}, 2: None}):
            self.assertEqual(LV.l5_agreement([0, 1, 2], *self.readers(c, tips=tips))["status"], LV.FAILED)
        self.assertEqual(LV.l5_agreement([0, 1, 2], *self.readers(c, digests={0: "a", 1: "a", 2: "b"}))["status"], LV.FAILED)


class L6(unittest.TestCase):
    def test_with_no_drop_counters_it_says_not_available_and_never_pass(self):
        r = LV.l6_drops([0, 1], lambda i: None)
        self.assertEqual(r["status"], LV.NOT_AVAILABLE)
        self.assertIn("no drop counters", r["detail"])
        with unittest_patch(L, "drop_reading", lambda net, i: None):
            self.assertEqual(L.read_drop_counters(None, 0), None)

    def test_zero_passes_and_a_drop_is_red_unless_an_attack_leg_states_a_bound(self):
        self.assertEqual(LV.l6_drops([0, 1], lambda i: {"relay": 0})["status"], LV.PASS)
        red = LV.l6_drops([0, 1], lambda i: {"relay": 3 if i == 1 else 0})
        self.assertEqual((red["check"], red["status"]), ("L6", LV.FAILED))
        self.assertIn("relay = 3", red["detail"])
        self.assertEqual(LV.l6_drops([0, 1], lambda i: {"relay": 3}, {"relay": 5})["status"], LV.PASS)

    def test_after_mass_mining_a_speed_counter_is_judged_on_what_was_added_since(self):
        whole = {name: 9000 for name in LV.SPEED_COUNTERS}
        quiet = LV.l6_drops([0, 1], lambda i: whole, read_added=lambda i: {name: 0 for name in LV.SPEED_COUNTERS})
        self.assertEqual(quiet["status"], LV.PASS)
        # both numbers are recorded
        self.assertEqual(quiet["measured"]["1"], whole)
        self.assertEqual(quiet["added_since_mass_mining"]["1"], {name: 0 for name in LV.SPEED_COUNTERS})
        # the check can still fail: one skip or failure at the spaced pace is red
        for name in LV.SPEED_COUNTERS:
            red = LV.l6_drops([0, 1], lambda i: whole, read_added=lambda i: {name: 1 if i == 1 else 0})
            self.assertEqual(red["status"], LV.FAILED, name)
            self.assertIn(f"node 1: {name} = 1 added since the mass mining", red["detail"])

    def test_after_mass_mining_every_other_counter_is_judged_on_the_whole_leg(self):
        for name in ("sync.no_work_box", "block_relay.queue_full", "relay.queue_full", "a.new_one"):
            red = LV.l6_drops([0], lambda i: {name: 2}, read_added=lambda i: {name: 0})
            self.assertEqual(red["status"], LV.FAILED, name)
            self.assertIn(f"{name} = 2, bound 0", red["detail"])

    def test_a_node_with_no_reading_at_the_end_of_the_mass_mining_is_judged_on_the_whole_leg(self):
        red = LV.l6_drops([0, 1], lambda i: {"block_relay.no_permit": 5}, read_added=lambda i: {} if i == 0 else None)
        self.assertEqual(red["status"], LV.FAILED)
        self.assertIn("node 1: block_relay.no_permit = 5, bound 0", red["detail"])


class MassMining(unittest.TestCase):
    """The harness's side of it, with fakes for the miner and the nodes."""

    def test_the_spaced_blocks_are_at_least_five_and_at_least_five_seconds_apart(self):
        self.assertGreaterEqual(LV.PACED_BLOCKS, 5)
        self.assertGreaterEqual(LV.PACED_PAUSE_MS, 5_000)
        asked, res = [], {}
        with unittest_patch(L, "mine", lambda net, node, blocks, pause_ms=0: asked.append((node, blocks, pause_ms)) or [{"hash": "h"}] * blocks), \
                unittest_patch(L, "require_single_tip", lambda net, what, timeout=0, want=None: {"height": 9}):
            L.mine_spaced(type("A", (), {"settle": 1.0}), None, res, 3)
        self.assertEqual(asked, [(3, LV.PACED_BLOCKS, LV.PACED_PAUSE_MS)])
        self.assertEqual(res["spaced_blocks"], {"node": 3, "blocks": LV.PACED_BLOCKS, "pause_ms": LV.PACED_PAUSE_MS, "tip_height": 9})

    def test_the_two_legs_that_mass_mine_take_the_reading_and_end_on_spaced_blocks(self):
        src = (HERE / "agc_live.py").read_text()
        prune = src[src.index("def cmd_prune("):src.index("def _prune_fresh_node(")]
        self.assertLess(prune.index("while cur < a.target:"), prune.index("mark_mass_mining_done(net)"))
        self.assertLess(prune.index("_prune_fresh_node(a, net, res, archive, tip)\n    mine_spaced"), len(prune))
        partition = src[src.index("def _partition("):src.index("# restart (a real SIGKILL")]
        self.assertLess(partition.index('res["diverged"]'), partition.index("mark_mass_mining_done(net)"))
        self.assertLess(partition.index("agc_attack.past_cap_recovery("), partition.index("mine_spaced(a, net, res, mb)"))
        self.assertIn('"drops_added": lambda i: read_added_drop_counters(net, i)', src)


class EndOfLeg(unittest.TestCase):
    def readers(self, tips_hash="aa" * 32):
        c = {i: {0: (1, 1)} for i in range(3)}
        return {"tips": lambda ns: {i: {"hash": tips_hash, "height": 9} for i in ns}, "foundation": lambda i: {"digest": "d", "tip_height": 9},
                "counters": lambda ns: {i: c[i] for i in ns}, "status": lambda i, p: {"state": "pending"}, "miner_active": lambda: False, "log": lambda i: "",
                "drops": lambda i: None}

    def end(self, leg="propagate", **kw):
        return LV.end_of_leg(leg, CONSTS, self.readers(), want="aa" * 32, nodes=[0, 1, 2], **kw)

    def test_a_leg_skips_by_name_with_a_reason_and_the_block_carries_every_check(self):
        b = self.end()
        self.assertEqual(set(b["checks"]), set(LV.CHECKS))
        self.assertEqual(set(b["skipped"]), {"L2", "L3"})
        self.assertEqual(b["checks"]["L5"]["status"], LV.PASS)
        self.assertIn("L6", b["not_available"])
        self.assertEqual(b["verdict"], "incomplete", "L6 (and L1 without a recorded apply) is not a pass, so the leg is not complete")
        self.assertIn("E3", b["scope"])

    def test_an_unknown_leg_or_a_skip_with_no_reason_fails(self):
        with self.assertRaises(LV.Fail):
            self.end(leg="no-such-leg")
        with self.assertRaises(LV.Fail):
            self.end(skips={"L4": " "})

    def test_a_leg_that_does_not_supply_l2_or_l3_input_and_does_not_skip_fails(self):
        with self.assertRaises(LV.Fail):
            LV.end_of_leg("prune", CONSTS, self.readers(), want="aa" * 32, nodes=[0, 1, 2])      # prune skips L2 only: L3 needs its wiped node
        with self.assertRaises(LV.Fail):
            LV.end_of_leg("relay", CONSTS, self.readers(), want="aa" * 32, nodes=[0, 1, 2])      # relay skips L3 only: L2 needs its payments

    def test_the_end_of_a_leg_judges_the_speed_counters_on_what_was_added(self):
        r = self.readers()
        r["drops"] = lambda i: {"block_relay.no_permit": 7000}
        for added, status in ((0, LV.PASS), (1, LV.FAILED)):
            r["drops_added"] = lambda i, added=added: {"block_relay.no_permit": added}
            b = LV.end_of_leg("propagate", CONSTS, r, want="aa" * 32, nodes=[0, 1, 2])
            self.assertEqual(b["checks"]["L6"]["status"], status, added)

    def test_no_mined_block_skips_l1_by_name(self):
        b = LV.end_of_leg("propagate", CONSTS, self.readers(), want=None, nodes=[0, 1, 2])
        self.assertEqual(b["checks"]["L1"]["status"], LV.SKIPPED)

    def test_a_failed_check_makes_the_verdict_fail_and_the_line_names_it(self):
        r = self.readers()
        r["log"] = lambda i: LV.L4_SAMPLES["box"]
        b = LV.end_of_leg("propagate", CONSTS, r, want="aa" * 32, nodes=[0, 1, 2])
        self.assertEqual((b["verdict"], b["failed"]), ("fail", ["L4"]))
        self.assertIn("liveness L4 (propagate, end)", LV.failure_line(b))


class unittest_patch:
    def __init__(self, obj, name, value):
        self.obj, self.name, self.value = obj, name, value

    def __enter__(self):
        self.old = getattr(self.obj, self.name)
        setattr(self.obj, self.name, self.value)

    def __exit__(self, *a):
        setattr(self.obj, self.name, self.old)


# --------------------------------------------------------------------------------------------------------------
# T2: the guard on the harness's own numbers
# --------------------------------------------------------------------------------------------------------------
# harness name (a regex) -> the node constant that owns the number. A module-level INTEGER LITERAL under one of these names is a copy of a node number (DW-968: the
# mvp leg registered three awards a block after the node's limit was two), so it must be read from `--print-constants` instead.
NODE_OWNED = {
    r"REWIND|MAX_REWIND(_DEPTH)?": "MAX_REWIND_DEPTH",
    r"MAX_BRANCH(_LEN)?": "MAX_BRANCH_LEN",
    r"ROOT_WINDOW(_LEN)?": "ROOT_WINDOW_LEN",
    r"MATURITY|(AGC_)?COINBASE_MATURITY(_[A-Z]+)?": "AGC_COINBASE_MATURITY",
    r"EPOCH_LEN|EPOCH_LENGTH|BLOCKS_PER_EPOCH|EPOCH_BLOCKS": "BLOCKS_PER_EPOCH",
    r"[A-Z_]*AWARDS_PER_(CITY_PER_)?BLOCK": "MAX_AWARDS_PER_CITY_PER_BLOCK",
    r"ROSTER_LEN|ROSTER_SIZE|CITY_COUNT": "CITY_COUNT",
    r"WIRE_ONE_INPUT|WIRE_LEN": "WIRE_ONE_INPUT",
    r"WIRE_TWO_INPUT|TWO_INPUT_WIRE_LEN": "WIRE_TWO_INPUT",
    r"[A-Z_]*FIRST_RELEASE_DEPTH[A-Z_]*": "AGC_FIRST_RELEASE_DEPTH",
    r"DECISION_TERM_EPOCHS|DECISION_NOTICE_EPOCHS|REMOVAL_WINDOW_EPOCHS|TERM_CHUNKS_PER_BLOCK|WORK_PARITY_PERCENT|MAX_PENDING_CHECKPOINTS": "the node's constant of that name",
    r"SEND_DEADLINE|MAX_ATTEMPTS|RETRY_DELAY|RETRY_WINDOW|POLL_INTERVAL|ZERO_WORK_LIMIT": "AGC_RELAY_*, AGC_BLOCK_RELAY_*, AGC_PEER_SYNC_*, AGC_SYNC_GATE_*",
}

# Module-level integer literals that stay, each with ONE line saying why the harness owns the number or how it is cross-checked. "file:NAME".
ALLOWLIST = {
    "agc_attack.py:PAST_CAP_MARGIN": "harness-owned: blocks by which the winning half out-mines the losing one in the past-cap leg",
    "agc_live.py:CITY": "harness-owned: the roster city the legs' payments name (a city id is the harness's choice)",
    "agc_live.py:BLOCK_COINBASE_BYTES": "block layout framing (D-815): a cross-check of the bytes `agc_miner` measures, asserted by require_block_bytes against the block, pinned in process by story_14_9",
    "agc_live.py:BLOCK_LIST_COUNTS": "block layout framing (D-815): the seven list counts; cross-checked by require_block_bytes against the block the miner measured",
    "agc_live.py:BLOCK_LIST_COUNT_BYTES": "block layout framing (D-815): a u32 per list; cross-checked by require_block_bytes against the block the miner measured",
    "agc_live.py:MINE_MAX_RETRIES": "harness-owned: how many times mine() re-runs after losing the mining race (Story 16.12)",
    "agc_live.py:COIN": "the unit of account (9 decimals, mechanisms.md section 2) the legs' amounts are written in; every amount is compared with what the nodes serve",
    "agc_live.py:EPOCHS_PER_YEAR": "mechanisms.md section 2 quoted as a cross-check of what the nodes serve (Foundation mint, mechanism4 replay): a drift fails the leg by value",
    "agc_live.py:SPILL_CITIES": "mechanisms.md section 2 quoted as a cross-check of what the nodes serve (the spill group): a drift fails the leg by value",
    "agc_live.py:READ_WORKERS": "harness-owned: read concurrency",
    "agc_live.py:READ_PER_NODE": "harness-owned: read concurrency per node",
    "agc_live.py:AWARD_CITY": "harness-owned: the roster city that awards in the mechanism3 leg",
    "agc_live.py:AWARD_EXPIRY_EPOCHS": "harness-owned: the expiry the leg asks for, inside mechanisms.md's maximum (a larger one is refused by the node)",
    "agc_live.py:FEE_PRICE": "a price quoted for the wires the harness sees; the replay carries its own copy and the nodes' fees are compared with it",
    "agc_live.py:MVP_AWARDS_HEIGHT": "harness-owned: the height of the mvp leg's award block",
    "agc_live.py:MVP_SPILL_EPOCH": "harness-owned: the epoch of the mvp leg's spill",
    "agc_live.py:MVP_YEAR_EPOCH": "harness-owned: the epoch of the mvp leg's year boundary",
    "agc_live.py:COUNTER_PARALLEL_PER_NODE": "harness-owned: counter-read concurrency per node (DW-970)",
    "agc_live.py:YC_RAMP_LAST": "harness-owned: scenario epochs of the young-city-cap leg",
    "agc_live.py:YC_LONG_LAST": "harness-owned: scenario epochs of the young-city-cap leg",
    "agc_live.py:YC_PARTITION_EPOCH": "harness-owned: scenario epoch of the young-city-cap leg",
    "agc_live.py:YC_FIRST_EPOCH_CAP": "a tripwire, not the rule: the figure mechanisms.md section 2 states for a Z5 city's first epoch, compared with what the node refuses",
    "agc_live.py:TB_DOWN": "harness-owned: the term-boundary leg's revision labels",
    "agc_live.py:TB_UP": "harness-owned: the term-boundary leg's revision labels",
    "agc_live.py:TB_MASS_FIRST": "harness-owned: the first re-rated city of the term-boundary leg",
    "authority_hybrid.py:SIG": "mechanisms.md section 1.5's signature width, used to find the byte to flip: a drift moves the flip, and the layout bytes the leg checks (Foundation, term, re-key, checkpoint items; not the award or the cancellation) or the node's refusal words catch it",
    "authority_hybrid.py:ED": "mechanisms.md section 1.5's Ed25519 half, used to find the byte to flip in the SLH-DSA half",
    "authority_hybrid.py:AWARD_CITY": "harness-owned: the roster city that awards and cancels in the authority-hybrid leg",
    "authority_hybrid.py:RATE_CITY": "harness-owned: the roster city the leg's term seal re-rates",
    "authority_hybrid.py:REKEY_CITY": "harness-owned: the roster city the leg re-keys",
    "agcnet.py:COIN": "the unit of account (9 decimals) of the network helpers",
    "agcnet.py:ACCEPTANCE_NODES": "Story 4.1's acceptance floor of ten nodes: a requirement of the story, not a node constant",
    "agcnet.py:BAN_SECONDS": "the ban the harness asks the console for in a partition: its own choice, not the node's ban period",
    "agcnet.py:BASELINE_MIN_BLOCKS": "the size of the recorded baselines (docs/operations/private-testnet.md 5.4): a harness policy",
    "hostplan.py:OFFSET_SHAPER": "harness-owned: port plan offsets",
    "hostplan.py:OFFSET_GRPC": "harness-owned: port plan offsets",
    "hostplan.py:OFFSET_HTTP": "harness-owned: port plan offsets",
    "hostplan.py:OFFSET_REAL_P2P": "harness-owned: port plan offsets",
    "hostplan.py:MAX_NODES": "harness-owned: the host plan's node limit",
    "hostplan.py:TUNNEL_BASE_DEFAULT": "harness-owned: a port",
    "l5_prep.py:done": "a loop counter in a one-off prep script",
    "liveness.py:MIN_RECORDED_RUNS": "the story's rule (D-823): a recorded bound needs at least three passing runs",
    "liveness.py:PACED_BLOCKS": "harness-owned: the spaced blocks that end a leg that mass-mined, for L6 to judge the pushes on",
    "liveness.py:PACED_PAUSE_MS": "harness-owned: the pause between those blocks, about twelve times a real chain's pace",
    "link_shaper.py:SEGMENT_DEFAULT": "harness-owned: the link shaper's default segment size",
    "link_shaper.py:READ_DEFAULT": "harness-owned: the link shaper's read size",
    "link_shaper.py:QUEUE_SEGMENTS": "harness-owned: the link shaper's queue depth",
    "agc_live.py:AWARD_MIN_WIRE": "SignedAward::MIN_WIRE, re-derived from the Rust sources by test_agc_live.py; the node refuses a mismatch",
    "agc_traffic.py:BLOCK_PAYMENTS_MEASURED": "a measurement (2026-12-06, the comment above it), not a node constant",
    "hostile_serve.py:TARGET": "harness-owned: which node number plays which part",
    "hostile_serve.py:HONEST": "harness-owned: which node number plays which part",
    "hostile_serve.py:DONOR": "harness-owned: which node number plays which part",
    "hostile_serve.py:BYSTANDER_FIRST": "harness-owned: which node number plays which part",
    "hostile_serve.py:BASE": "harness-owned: the leg's own port base",
    "hostile_serve.py:MIN_FREE_GB": "harness-owned: the free memory the leg asks of the machine",
    "hostile_serve.py:PREFIX_BLOCKS": "harness-owned: the length of the chain every node shares before the attack",
    "hostile_serve.py:HONEST_BLOCKS": "harness-owned: the blocks the honest peer brings",
    "identity_churn.py:MIN_PROBES": "harness-owned: the fewest probes a run may be judged on",
    "identity_churn.py:MEM_GROWTH_LIMIT_MB": "the leg's own pass line, an estimate said to be one beside it",
    "l0_bulk.py:CHUNK": "harness-owned: the bulk sender's write size",
    "list_activation_e2e.py:BASE_PORT": "harness-owned: the leg's own port base",
    "list_activation_e2e.py:MEMORY_MB": "harness-owned: the memory the leg's plan states",
    "list_activation_e2e.py:OFF_VERSION": "the header's borsh layout (the comment above it): a drift moves the slice, and the leg's comparison of the fields read there fails",
    "list_activation_e2e.py:OFF_HEIGHT": "the header's borsh layout (the comment above it): a drift moves the slice, and the leg's comparison of the fields read there fails",
    "list_activation_e2e.py:OFF_PREV": "the header's borsh layout (the comment above it): a drift moves the slice, and the leg's comparison of the fields read there fails",
    "list_activation_e2e.py:OFF_NOTE": "the header's borsh layout (the comment above it): a drift moves the slice, and the leg's comparison of the fields read there fails",
    "list_activation_e2e.py:OFF_BODY": "the header's borsh layout (the comment above it): a drift moves the slice, and the leg's comparison of the fields read there fails",
    "list_activation_e2e.py:PRUNED_MAGIC_BYTES": "the length of PRUNED_MAGIC (pruned.rs): as the offsets above",
    "listener_saturation.py:LISTENER_MAX_TOTAL": "a copy of the node's own number, held to its source by test_the_copied_limits_are_the_sources",
    "listener_saturation.py:LISTENER_MAX_PER_IP": "a copy of the node's own number, held to its source by test_the_copied_limits_are_the_sources",
    "listener_saturation.py:HANDSHAKES_PER_IP": "a copy of the node's own number, held to its source by test_the_copied_limits_are_the_sources",
    "listener_saturation.py:HANDSHAKE_SLOTS": "a copy of the node's own number, held to its source by test_the_copied_limits_are_the_sources",
    "listener_saturation.py:CAP_TOLERANCE": "harness-owned: the reading error a held count is allowed",
    "lmdb_stat.py:PAGEHDRSZ": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:P_BRANCH": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:P_LEAF": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:P_OVERFLOW": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:P_META": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:P_LEAF2": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:F_BIGDATA": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:F_SUBDATA": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:F_DUPDATA": "LMDB's on-disk format (lmdb.h), not a node constant",
    "lmdb_stat.py:MDB_MAGIC": "LMDB's on-disk format (lmdb.h), not a node constant",
    "push_squat.py:DONOR_EXTRA": "harness-owned: the donor's blocks above the shared prefix",
    "rewriter_leg.py:BASE": "harness-owned: the leg's own port base",
    "rewriter_leg.py:CITY": "harness-owned: the roster city the leg's payments name",
    "rewriter_leg.py:AMOUNT": "harness-owned: an amount the leg pays, in base units",
    "rewriter_leg.py:FIRST_BLOCKS": "harness-owned: the blocks mined before the first payment",
    "rewriter_leg.py:DEEP_BLOCKS": "harness-owned: a depth past the rewind cap; a larger cap leaves the payment undecided and the leg says so",
    "silent_switch.py:DEFAULT_DEPTH": "harness-owned: the depth measured, near the node's branch cap; the run reads the cap from the node and refuses past it",
    "install_join.py:MIN_BLOCKS": "harness-owned: how many blocks the private network has before a stranger joins it",
    "install_join.py:MORE_BLOCKS": "harness-owned: how many blocks are mined while the joined node keeps up",
    "install_join.py:NEED_FREE_GIB": "harness-owned: the free disk the run asks for before it starts",
    "upgrade_and_back.py:CITY": "harness-owned: the roster city the run's payments name (a city id is the harness's choice)",
    "upgrade_and_back.py:FUND_BLOCKS": "harness-owned: how many blocks fund the wallet before the first payment",
    "upgrade_and_back.py:AMOUNT": "harness-owned: what each payment sends; the total is compared with what the payee's wallet shows",
    "from_download.py:SEED_HTTP": "harness-owned: the port the run gives the private network's seed node",
    "pay.py:CHUNK": "harness-owned: how many blocks one call of the miner makes, so that each call keeps its own time limit",
    "stop_in_order.py:START_S": "harness-owned: how long a first start may take before the check gives up",
    "stop_in_order.py:BOUND_S": "harness-owned: how long an orderly stop may take; the check wants it below the node's own limit, after which the node ends with an error",
    "serving_attacks.py:COIN": "the unit of the currency: atomic units in one AGC, for the award the leg builds",
    "serving_attacks.py:SIG": "a wire format: the length of a hybrid signature, fixed by `mechanisms.md` section 1.5",
    "serving_attacks.py:ED": "a wire format: the Ed25519 part of a hybrid signature",
    "serving_attacks.py:CREDIT_WARMUP": "harness-owned: how many valid items a sender offers before its flood",
    "serving_attacks.py:MEASURE_POOL": "harness-owned: the address ranges a measure's attackers come from",
    "spy_run.py:PAYMENT_BATCHES": "harness-owned: how the payments are spread over blocks",
    "spy_run.py:MIN_PAYMENTS": "the story's least volume",
    "spy_run.py:MIN_BLOCKS": "the story's least volume",
    "spy_run.py:SPARE_NOTES": "harness-owned: notes kept beside those the payments spend",
    "stream_drip.py:MAX_CONCURRENT_STREAMS": "a copy of the node's own number, held to its source by test_the_copied_limits_are_the_sources",
    "stream_drip.py:MAX_STREAMS_PER_ADDRESS": "a copy of the node's own number, held to its source by test_the_copied_limits_are_the_sources",
    "stream_drip.py:STREAM_IDLE_LIMIT_S": "a copy of the node's own number, held to its source by test_the_copied_limits_are_the_sources",
    "wallet_hostile_live.py:STALE_AGE_S": "harness-owned: the age from which a dated newest block counts as the wallet saying the node is behind",
    "wallet_requests_compare.py:MAX_RECORDED_REQUESTS": "a copy of the node's own number, held to its source by test_the_copied_limits_are_the_sources",
    "wallet_requests_leg.py:BASE": "harness-owned: the leg's own port base",
    "wallet_requests_leg.py:AMOUNT": "harness-owned: an amount the leg pays, in base units",
    "wallet_requests_leg.py:K": "harness-owned: which scan bucket the leg's heights fall in",
    "wallet_requests_leg.py:CHAIN_TOP": "harness-owned: the length of the leg's chain",
    "wallet_requests_leg.py:_copies": "a counter of wallet copies",
    "long_rehearsal.py:HOUR": "unit of the clock, used to write the plan of a run",
    "long_rehearsal.py:MINUTE": "unit of the clock, used to write the plan of a run",
}


def _is_int_expr(node: ast.AST) -> bool:
    try:
        v = ast.literal_eval(node)
    except Exception:
        try:
            v = eval(compile(ast.Expression(node), "<expr>", "eval"), {"__builtins__": {}}, {})      # 10 ** 9, 153 + 2: arithmetic on literals only
        except Exception:
            return False
    if isinstance(v, tuple):
        return bool(v) and all(isinstance(x, int) and not isinstance(x, bool) for x in v)
    return isinstance(v, int) and not isinstance(v, bool)


def literal_int_assignments(source: str) -> list[tuple[str, int]]:
    """(name, line) of every module-level assignment whose value is an integer literal, an arithmetic of integer literals, or a tuple of them."""
    out = []
    for node in ast.parse(source).body:
        if isinstance(node, ast.Assign):
            targets, value = node.targets, node.value
        elif isinstance(node, ast.AnnAssign) and node.value is not None:
            targets, value = [node.target], node.value
        else:
            continue
        if not _is_int_expr(value):
            continue
        for t in targets:
            for n in (t.elts if isinstance(t, ast.Tuple) else [t]):
                if isinstance(n, ast.Name):
                    out.append((n.id, node.lineno))
    return out


def guard_violations(filename: str, source: str, allowlist: dict[str, str] = ALLOWLIST) -> list[str]:
    bad = []
    for name, line in literal_int_assignments(source):
        for pat, owner in NODE_OWNED.items():
            if re.fullmatch(pat, name):
                bad.append(f"{filename}:{line}: {name} is an integer literal, but the node owns it ({owner}): read it from `agc_node --print-constants`")
                break
        else:
            reason = allowlist.get(f"{filename}:{name}", "")
            if not reason.strip():
                bad.append(f"{filename}:{line}: {name} is an integer literal with no allowlist reason: read it from the node if the node owns it, else add it to ALLOWLIST with a reason")
    return bad


class Guard(unittest.TestCase):
    def scripts(self):
        return [p for p in sorted(HERE.glob("*.py")) if not p.name.startswith("test_")]

    def test_every_harness_integer_is_read_from_the_node_or_allowlisted_with_a_reason(self):
        bad = []
        for p in self.scripts():
            bad += guard_violations(p.name, p.read_text())
        self.assertEqual(bad, [], "\n".join(bad))

    def test_the_copied_limits_are_the_sources(self):
        """The limits a script types because `--print-constants` does not print them, each read again from the Rust line that sets it."""
        node = HERE.parents[1] / "node"
        manager, slots = node / "comms/core/src/connection_manager", node / "base_layer/core/src/base_node/sync/agc_sync/push_slots.rs"
        rows = [("listener_saturation.py", "LISTENER_MAX_TOTAL", manager, r"const DEFAULT_MAX_INBOUND_CONNECTIONS: usize = ([\d_]+);"),
                ("listener_saturation.py", "LISTENER_MAX_PER_IP", manager / "manager.rs", r"max_inbound_connections_per_ip: ([\d_]+),"),
                ("listener_saturation.py", "HANDSHAKE_SLOTS", manager / "manager.rs", r"max_simultaneous_inbound_connects: ([\d_]+),"),
                ("listener_saturation.py", "HANDSHAKES_PER_IP", node / "base_layer/p2p/src/config.rs", r"listener_max_handshakes_per_ip: ([\d_]+),"),
                ("stream_drip.py", "MAX_CONCURRENT_STREAMS", slots, r"const MAX_CONCURRENT_STREAMS: usize = ([\d_]+);"),
                ("stream_drip.py", "STREAM_IDLE_LIMIT_S", slots, r"const STREAM_IDLE_LIMIT: Duration = Duration::from_secs\(([\d_]+)\);"),
                ("wallet_requests_compare.py", "MAX_RECORDED_REQUESTS", node / "applications/agc_node/src/lying_node.rs", r"const MAX_RECORDED_REQUESTS: usize = ([\d_]+);")]
        typed = {}
        for script in {r[0] for r in rows}:
            for name, line in literal_int_assignments((HERE / script).read_text()):
                m = re.search(rf"\b{name} = ([\d_]+)", (HERE / script).read_text().splitlines()[line - 1])
                typed[script, name] = m and int(m.group(1))
        for script, name, where, pattern in rows:
            text = "\n".join(p.read_text() for p in sorted(where.glob("*.rs"))) if where.is_dir() else where.read_text()
            found = re.findall(pattern, text)
            self.assertEqual([typed[script, name]], [int(x) for x in found], f"{script}: {name} against {where.name}")
        self.assertIn("const MAX_STREAMS_PER_ADDRESS: usize = MAX_CONCURRENT_STREAMS / 4;", slots.read_text())
        self.assertEqual(typed["stream_drip.py", "MAX_STREAMS_PER_ADDRESS"], typed["stream_drip.py", "MAX_CONCURRENT_STREAMS"] // 4)

    def test_the_allowlist_has_no_dead_entries_and_no_node_owned_names(self):
        live = {f"{p.name}:{n}" for p in self.scripts() for n, _ in literal_int_assignments(p.read_text())}
        self.assertEqual(sorted(set(ALLOWLIST) - live), [], "an allowlist entry names a number that is no longer typed in a script")
        for key, reason in ALLOWLIST.items():
            self.assertTrue(reason.strip(), key)
            name = key.split(":", 1)[1]
            self.assertFalse(any(re.fullmatch(p, name) for p in NODE_OWNED), f"{key} is a node-owned name: it must be read, not allowlisted")

    def test_a_harness_number_that_shadows_a_node_constant_is_red_naming_both(self):
        # DW-968's case, in a scratch copy: the mvp leg typing its own award limit.
        red = guard_violations("agc_live.py", "AWARDS_PER_BLOCK = 3\n")
        self.assertEqual(len(red), 1)
        self.assertIn("AWARDS_PER_BLOCK", red[0])
        self.assertIn("MAX_AWARDS_PER_CITY_PER_BLOCK", red[0])
        red = guard_violations("agc_live.py", "REWIND = 1_440\nMATURITY: int = 2\n")
        self.assertEqual(len(red), 2)
        self.assertIn("MAX_REWIND_DEPTH", red[0])
        # a number read from the node is not a literal, so it is green; an unlisted new literal is red
        self.assertEqual(guard_violations("agc_live.py", 'AWARDS_PER_BLOCK = K["MAX_AWARDS_PER_CITY_PER_BLOCK"]\n'), [])
        self.assertEqual(len(guard_violations("agc_live.py", "SOMETHING_NEW = 7\n")), 1)
        self.assertEqual(len(guard_violations("agc_live.py", "A, B = 1, 2\n")), 2)

    def test_the_node_owned_names_the_harness_uses_are_bound_to_what_the_node_printed(self):
        k = L.K
        for name, const in (("REWIND", "MAX_REWIND_DEPTH"), ("MATURITY", "AGC_COINBASE_MATURITY_LOCALNET"), ("EPOCH_LEN", "BLOCKS_PER_EPOCH"),
                            ("ROSTER_LEN", "CITY_COUNT"), ("WIRE_ONE_INPUT", "WIRE_ONE_INPUT"), ("WIRE_TWO_INPUT", "WIRE_TWO_INPUT"),
                            ("MVP_AWARDS_PER_CITY_PER_BLOCK", "MAX_AWARDS_PER_CITY_PER_BLOCK"), ("FIRST_RELEASE_DEPTH_LOCALNET", "AGC_FIRST_RELEASE_DEPTH")):
            self.assertEqual(getattr(L, name), k[const], f"{name} is not the node's {const}")


# --------------------------------------------------------------------------------------------------------------
# T4: every leg ends on the checks
# --------------------------------------------------------------------------------------------------------------
class EveryLegEndsOnTheChecks(unittest.TestCase):
    def cli_legs(self):
        src = (HERE / "agc_live.py").read_text()
        m = re.search(r"for name in \(((?:\"[a-z0-9-]+\",? ?)+)\):\n        p = sub\.add_parser\(name\)", src)
        self.assertIsNotNone(m, "the CLI's leg list moved")
        return re.findall(r'"([a-z0-9-]+)"', m.group(1))

    def test_every_leg_of_the_cli_has_a_plan_that_skips_only_by_name_with_a_reason(self):
        legs = [x for x in self.cli_legs() if x != "all"]
        self.assertGreaterEqual(len(legs), 17)
        for leg in legs:
            plan = LV.plan_for(leg)
            for check, reason in plan.items():
                self.assertIn(check, LV.CHECKS)
                self.assertTrue(reason.strip(), f"{leg} skips {check} with no reason")
        self.assertEqual(set(LV.LEG_SKIPS) - set(legs), set(), "a plan names a leg the CLI does not have")
        for leg in LV.ALL_LEGS:
            self.assertIn(leg, LV.LEG_SKIPS)

    def test_every_leg_function_ends_on_the_checks_by_decorator(self):
        import agc_attack
        covered = {getattr(getattr(L, n), "liveness_leg", None) for n in dir(L) if n.startswith("cmd_")}
        main_src = (HERE / "agc_live.py").read_text()
        for leg in self.cli_legs():
            if leg == "all":
                continue
            if leg in ("checkpoint-door", "eclipse", "hostile-peer"):
                self.assertIn(f'ends_on_liveness("{leg}")(agc_attack.cmd_', main_src, f"{leg} is not wrapped in main()")
                self.assertTrue(callable(getattr(agc_attack, "cmd_" + leg.replace("-", "_"))))
            else:
                self.assertIn(leg, covered, f"leg {leg} does not end on the liveness checks: decorate its cmd_ with @ends_on_liveness")

    def test_a_leg_missing_from_the_plan_table_fails_by_name(self):
        with self.assertRaises(LV.Fail) as e:
            LV.plan_for("a-new-leg")
        self.assertIn("a-new-leg", str(e.exception))

    def test_the_decorator_runs_the_checks_after_the_leg_and_not_when_the_leg_fails(self):
        import types
        calls = []
        saved = (L.mark_logs, L.end_leg)
        L.mark_logs = lambda net: calls.append("mark")
        L.end_leg = lambda a, net, leg, checkpoint="end": calls.append(f"end:{leg}:{checkpoint}")
        try:
            @L.ends_on_liveness("propagate")
            def good(a, net, res):
                calls.append("leg")

            @L.ends_on_liveness("propagate")
            def bad(a, net, res):
                raise L.Fail("the leg's own failure")
            good(types.SimpleNamespace(), None, {})
            self.assertEqual(calls, ["mark", "leg", "end:propagate:end"])
            calls.clear()
            with self.assertRaises(L.Fail):
                bad(types.SimpleNamespace(), None, {})
            self.assertEqual(calls, ["mark"])
        finally:
            L.mark_logs, L.end_leg = saved

    def test_the_last_mined_block_is_the_highest_and_the_last_of_equal_heights(self):
        L.MINED.clear()
        self.assertIsNone(L.last_mined())
        L.MINED.extend([(5, "a"), (6, "loser"), (6, "winner"), (4, "b")])
        self.assertEqual(L.last_mined(), "winner")
        L.MINED.clear()


if __name__ == "__main__":
    unittest.main()
