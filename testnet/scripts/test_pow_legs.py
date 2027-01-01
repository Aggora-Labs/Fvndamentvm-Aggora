"""Story 19.17b (D-834, D-857 (d)): the planner and the pure judges of `pow_legs.py`, each RED on the bad reading and GREEN on the good one. Starts nothing (no node, no
port); the one subprocess is `pow_legs.py --plan`, which starts nothing either."""
import ast
import subprocess
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import agc_attack as AT  # noqa: E402
import pow_legs as P  # noqa: E402

CAP = P.cap_permille_from_manifest(P.MANIFEST.read_text())      # Story 19.3's cap as the genesis manifest carries it; never typed here


def _lift_liveness_guard() -> dict:
    """test_liveness.py's guard, lifted by `ast` from its source (its import needs a built node): `_is_int_expr`, `literal_int_assignments`, `guard_violations`,
    `NODE_OWNED` and `ALLOWLIST`, executed as written there."""
    import re
    src = (HERE / "test_liveness.py").read_text()
    names = {"_is_int_expr", "literal_int_assignments", "guard_violations", "NODE_OWNED", "ALLOWLIST"}
    keep = [n for n in ast.parse(src).body if (isinstance(n, ast.FunctionDef) and n.name in names)
            or (isinstance(n, (ast.Assign, ast.AnnAssign)) and any(isinstance(t, ast.Name) and t.id in names for t in (n.targets if isinstance(n, ast.Assign) else [n.target])))]
    ns: dict = {"ast": ast, "re": re}
    exec(compile(ast.Module(body=keep, type_ignores=[]), str(HERE / "test_liveness.py"), "exec"), ns)      # noqa: S102. The repository's own test source
    missing = names - set(ns)
    assert not missing, f"test_liveness.py no longer defines {missing}"
    return ns


def line(node, accepted=False, reason="the node's own words"):
    return {"node": node, "accepted": accepted, "reason": reason if accepted is False else None}


def tips(h="aa"):
    return {i: {"height": 50, "hash": h * 32} for i in range(10)}


def answer(target=7, height=51, tip="ab" * 32):
    return {"height": height, "target_difficulty": target, "tip_hash": tip}


class Story1917Plan(unittest.TestCase):
    def test_story_19_17_the_plan_has_no_problem_and_names_the_five_legs(self):
        p = P.plan()
        self.assertEqual(P.plan_problems(p, allow_long=True), [])
        self.assertEqual(sorted({x["leg"][0] for x in p["legs"]}), ["A", "B", "C", "D", "E"])
        for x in p["legs"]:
            self.assertGreater(x["blocks"], 0)
            self.assertGreaterEqual(x["minutes"], 0)
        self.assertEqual(p["cap_permille"], CAP)
        self.assertGreater(CAP, 1000)

    def test_story_19_17_the_plan_command_starts_nothing_and_prints_every_leg(self):
        before = sorted(p.name for p in HERE.iterdir())
        r = subprocess.run([sys.executable, str(HERE / "pow_legs.py"), "--plan"], capture_output=True, text=True, timeout=120)
        self.assertEqual(r.returncode, 0, r.stderr)
        for leg in ("leg A", "leg B", "leg C", "leg D", "leg E-reorg", "leg E-stay", "leg E-stamps", "command:"):
            self.assertIn(leg, r.stdout)
        self.assertEqual(sorted(p.name for p in HERE.iterdir()), before, "--plan wrote a file")
        r = subprocess.run([sys.executable, str(HERE / "pow_legs.py"), "--plan", "--json"], capture_output=True, text=True, timeout=120)
        self.assertEqual(r.returncode, 0, r.stderr)
        self.assertIn('"legs"', r.stdout)

    def test_story_19_17_the_budget_refuses_a_long_plan_unless_allowed(self):
        slow = P.plan(hashrate=1.0)
        self.assertTrue(any("budget" in x for x in P.plan_problems(slow)))
        self.assertFalse(any("budget" in x for x in P.plan_problems(slow, allow_long=True)))

    def test_story_19_17_a_plan_with_no_profile_or_a_cap_not_above_one_is_a_problem(self):
        p = P.plan()
        self.assertTrue(any("free-difficulty" in x for x in P.plan_problems({**p, "up_environment": {}}, allow_long=True)))
        self.assertTrue(any("not a cap above 1" in x for x in P.plan_problems({**p, "cap_permille": 1000}, allow_long=True)))

    def test_story_19_17_a_plan_with_no_cap_runs_a_to_d_and_records_e_not_run(self):
        m = {k: v for k, v in P.manifest_constants(P.MANIFEST.read_text()).items() if k != "AGC_DIFFICULTY_RISE_CAP_PERMILLE"}
        p = P.plan(manifest=m)
        self.assertEqual(P.plan_problems(p, allow_long=True), [])
        names = [x["leg"] for x in p["legs"]]
        for leg in ("A", "B", "C", "D"):
            self.assertIn(leg, names)
        self.assertEqual([x for x in names if x.startswith("E")], ["E"])
        self.assertTrue(next(x for x in p["legs"] if x["leg"] == "E")["not_run"])
        self.assertTrue(any("not run" in n for n in p["notes"]))

    def test_story_19_17_a_stamp_schedule_that_overflows_the_room_is_a_problem(self):
        p = P.plan()
        legs = [dict(x) for x in p["legs"]]
        legs[0]["stamp_seconds"] = legs[0]["stamp_room_60s_blocks_at_plan"] * 60 + 1
        self.assertTrue(any("stamp schedule" in x for x in P.plan_problems({**p, "legs": legs}, allow_long=True)))

    def test_story_19_17_the_plan_prices_e_i_from_the_warm_down_and_names_the_t0_figure(self):
        p = P.plan()
        self.assertIsNotNone(p["t0_e_stamps_blocks_before_cap_binds"])
        self.assertGreater(p["t0_e_stamps_mult_bound_blocks"], 0)
        stay = next(x for x in p["legs"] if x["leg"] == "E-stay")
        self.assertTrue(stay["binding"]["700"]["gated_on_mult"])
        self.assertFalse(stay["binding"]["100"]["gated_on_mult"])
        self.assertGreater(stay["binding"]["700"]["mult"], 0)
        r = subprocess.run([sys.executable, str(HERE / "pow_legs.py"), "--plan"], capture_output=True, text=True, timeout=120)
        self.assertEqual(r.stdout.count("blocks of a cap binding at every block take a target"), 1)
        self.assertIn("T0 (Story 19.3's deferred item) [ESTIMATE]", r.stdout)

    def test_story_19_17_the_tier_is_the_attack_modules_and_the_matrix_tier_is_untouched(self):
        self.assertEqual(tuple(P.TIER_OF.values()), AT.POW_LEG_TIER)
        self.assertEqual(len(AT.ATTACK_MATRIX_TIER), 15)
        self.assertFalse(set(AT.POW_LEG_TIER) & set(AT.ATTACK_MATRIX_TIER))

    def test_story_19_17_no_module_level_integer_literal_in_the_driver(self):
        # test_liveness's OWN guard (`guard_violations`, `literal_int_assignments`, NODE_OWNED, ALLOWLIST), on this file. test_liveness.py cannot be imported here
        # without a built node (it imports agc_live, which runs `agc_node --print-constants` at import), so its guard's definitions are lifted out of its source
        # by `ast` and run as they are written there; nothing of the rule is re-implemented in this file.
        guard = _lift_liveness_guard()
        self.assertEqual(guard["guard_violations"]("pow_legs.py", (HERE / "pow_legs.py").read_text()), [])
        self.assertTrue(guard["guard_violations"]("pow_legs.py", "MAX_REWIND_DEPTH = 1440\n"), "the lifted guard must be live")

    def test_story_19_17_the_plan_reads_its_node_figures_from_the_manifest(self):
        m = P.manifest_constants(P.MANIFEST.read_text())
        p = P.plan()
        self.assertEqual(p["constants"]["MAX_REWIND_DEPTH"], m["MAX_BRANCH_LEN"])
        self.assertEqual(p["constants"]["ROOT_WINDOW_LEN"], m["ROOT_WINDOW_LEN"])
        self.assertEqual(p["future_time_limit"], m["future_time_limit"])
        self.assertIsNone(P.cap_permille_from_manifest("constant.OTHER = 3\n"))


class Story1917RefusalVerdict(unittest.TestCase):
    def test_story_19_17_ten_refusals_are_green(self):
        v = P.refusal_verdict([line(i) for i in range(10)], 10, tips(), tips())
        self.assertEqual(v["verdict"], "green", v)

    def test_story_19_17_one_node_that_accepts_is_red(self):
        lines = [line(i) for i in range(10)]
        lines[4] = line(4, accepted=True)
        v = P.refusal_verdict(lines, 10, tips(), tips())
        self.assertEqual(v["verdict"], "red")
        self.assertIn("4", v["reasons"][0])

    def test_story_19_17_a_moved_tip_or_an_empty_reason_is_red(self):
        after = tips()
        after[7] = {"height": 51, "hash": "cd" * 32}
        self.assertEqual(P.refusal_verdict([line(i) for i in range(10)], 10, tips(), after)["verdict"], "red")
        lines = [line(i) for i in range(10)]
        lines[2]["reason"] = "  "
        self.assertEqual(P.refusal_verdict(lines, 10, tips(), tips())["verdict"], "red")

    def test_story_19_17_fewer_than_ten_answers_is_invalid_and_differing_reasons_are_a_finding(self):
        lines = [line(i) for i in range(9)] + [{"node": 9, "accepted": None, "error": "cannot reach"}]
        self.assertEqual(P.refusal_verdict(lines, 10, tips(), tips())["verdict"], "invalid")
        lines = [line(i) for i in range(10)]
        lines[3]["reason"] = "another rule"
        v = P.refusal_verdict(lines, 10, tips(), tips())
        self.assertEqual(v["verdict"], "green")
        self.assertTrue(v["findings"])

    def test_story_19_17_a_refused_control_makes_leg_a_invalid(self):
        kinds = {k: {"verdict": "green", "reasons": []} for k in P.FORGE_KINDS}
        self.assertEqual(P.leg_a_verdict(kinds, {"accepted": True}, True)["verdict"], "green")
        self.assertEqual(P.leg_a_verdict(kinds, {"accepted": False, "reason": "no"}, True)["verdict"], "invalid")
        self.assertEqual(P.leg_a_verdict(kinds, {"accepted": True}, False)["verdict"], "invalid")
        kinds["wrong-tag"] = {"verdict": "red", "reasons": ["accepted by [0]"]}
        self.assertEqual(P.leg_a_verdict(kinds, {"accepted": True}, True)["verdict"], "red")
        del kinds["wrong-tag"]
        self.assertEqual(P.leg_a_verdict(kinds, {"accepted": True}, True)["verdict"], "invalid")


class Story1917WithheldBranch(unittest.TestCase):
    def test_story_19_17_the_winner_prediction_by_target(self):
        w = [{"target": 5, "achieved": 9}, {"target": 5, "achieved": 6}]
        h = [{"target": 5, "achieved": 40}]
        self.assertEqual(P.withheld_winner(w, h, "target"), "withheld")
        self.assertEqual(P.withheld_winner(w[:1], h, "target"), "tie")
        self.assertEqual(P.withheld_winner([], h, "target"), "honest")

    def test_story_19_17_the_winner_prediction_by_achieved_difficulty(self):
        w = [{"target": 5, "achieved": 9}, {"target": 5, "achieved": 6}]
        h = [{"target": 5, "achieved": 40}]
        self.assertEqual(P.withheld_winner(w, h, "achieved"), "honest")
        with self.assertRaises(ValueError):
            P.withheld_winner(w, h, "length")

    def test_story_19_17_the_leg_b_verdict_follows_the_prediction(self):
        on = {i: "H" for i in range(10)}
        self.assertEqual(P.leg_b_verdict("honest", on, "W", "H", 0, [])["verdict"], "green")
        self.assertEqual(P.leg_b_verdict("withheld", on, "W", "H", 0, [])["verdict"], "red")
        tie = {**on, 0: "W"}
        self.assertEqual(P.leg_b_verdict("tie", tie, "W", "H", 0, [])["verdict"], "green")
        self.assertEqual(P.leg_b_verdict("honest", on, "W", "H", 0, [3])["verdict"], "red")


class Story1917Controller(unittest.TestCase):
    def test_story_19_17_the_controller_picks_fast_in_band_and_slow(self):
        band = (8, 16)
        lo, mid, hi = P.CFG["c_spacing"]
        self.assertEqual(P.spacing_for(3, band), lo)
        self.assertEqual(P.spacing_for(8, band), mid)
        self.assertEqual(P.spacing_for(16, band), mid)
        self.assertEqual(P.spacing_for(40, band), hi)

    def test_story_19_17_the_bands_hold_the_fork_and_put_b_four_times_higher(self):
        for t in (1, 4, 9, 50):
            b = P.bands_for(t)
            self.assertGreaterEqual(b["a"][0], P.CFG["c_min_band"])
            self.assertGreaterEqual(b["b"][0], b["a"][1] * P.CFG["c_band_b_factor"])
        self.assertTrue(P.bands_for(4)["a"][0] <= 4 <= P.bands_for(4)["a"][1])

    def test_story_19_17_a_spacing_batch_never_runs_past_the_clock(self):
        now, ftl, margin = 1_800_000_000, 540, 30
        self.assertEqual(P.fit_batch("spacing:60", now - 100_000, now, ftl, margin, 20), ("spacing:60", 20))
        self.assertEqual(P.fit_batch("spacing:60", now + 210, now, ftl, margin, 20), ("spacing:60", 5))
        self.assertEqual(P.fit_batch("spacing:60", now + 535, now, ftl, margin, 20), ("template", 1), "no room: the template's own stamp, never refused")
        self.assertEqual(P.fit_batch("limit:5", now + 535, now, ftl, margin, 20), ("limit:5", 20))

    def test_story_19_17_the_stay_gives_the_majority_six_blocks_of_ten(self):
        s = P.stay_schedule(100, [0, 1, 2, 3, 4, 5], [6, 7, 8, 9])
        self.assertEqual(sum(1 for _, m in s if m == "median-plus-one"), 60)
        self.assertTrue(all(n >= 6 for n, m in s if m != "median-plus-one"))


class Story1917Stuck(unittest.TestCase):
    def test_story_19_17_a_silent_loser_is_red(self):
        health = {i: "stuck: behind the heaviest chain" for i in range(5)}
        repaired = {i: True for i in range(5)}
        self.assertEqual(P.stuck_verdict(health, [], repaired)["verdict"], "green")
        silent = {**health, 2: "healthy"}
        v = P.stuck_verdict(silent, [], repaired)
        self.assertEqual(v["verdict"], "red")
        self.assertIn("silent", v["reasons"][0])
        self.assertEqual(P.stuck_verdict(health, [7], repaired)["verdict"], "red")
        self.assertEqual(P.stuck_verdict(health, [], {**repaired, 1: False})["verdict"], "red")


class Story1917StampPair(unittest.TestCase):
    def test_story_19_17_the_stamp_pair_is_read_together(self):
        yes, no = {i: True for i in range(10)}, {i: False for i in range(10)}
        self.assertEqual(P.stamp_pair_verdict(yes, no, yes, no, 10)["verdict"], "green")
        self.assertEqual(P.stamp_pair_verdict(yes, {**no, 3: True}, yes, no, 10)["verdict"], "red")
        self.assertEqual(P.stamp_pair_verdict({**yes, 0: False}, no, yes, no, 10)["verdict"], "red")
        self.assertEqual(P.stamp_pair_verdict(yes, no, yes, {i: False for i in range(9)}, 10)["verdict"], "invalid")

    def test_story_19_17_a_stamp_pair_with_no_verdict_from_a_node_is_invalid_not_red(self):
        yes, no = {i: True for i in range(10)}, {i: False for i in range(10)}
        v = P.stamp_pair_verdict(yes, {**no, 4: None}, yes, no, 10)
        self.assertEqual(v["verdict"], "invalid", v)
        self.assertEqual(P.stamp_pair_verdict({**yes, 4: None}, {**no, 5: True}, yes, no, 10)["verdict"], "red")
        self.assertEqual(P.stamp_pair_verdict({}, {}, {}, {}, 10)["verdict"], "invalid")


class Story1917RiseCap(unittest.TestCase):
    def test_story_19_17_a_rise_of_1_011_once_is_red(self):
        v = P.rise_cap_verdict([(10, 1000), (11, 1010), (12, 1021)], CAP)
        self.assertEqual(v["verdict"], "red")
        self.assertIn("11->12", v["reasons"][0])

    def test_story_19_17_exactly_the_cap_is_green(self):
        v = P.rise_cap_verdict([(10, 1000), (11, 1000 * CAP // 1000)], CAP)
        self.assertEqual(v["verdict"], "green", v)
        self.assertEqual(P.cap_bound_counts([(10, 1000), (11, 1000 * CAP // 1000)], CAP), {"mult": 1, "floor": 0})

    def test_story_19_17_the_floor_of_one_step_at_a_small_target_is_green(self):
        self.assertEqual(P.rise_cap_verdict([(1, 5), (2, 6), (3, 7)], CAP)["verdict"], "green")
        self.assertEqual(P.rise_cap_verdict([(1, 5), (2, 7)], CAP)["verdict"], "red")
        # a 5 -> 6 step is AT the bound, but the bound there is the +1 floor, which a natural LWMA step reaches: counted as `floor`, never as a binding of the cap
        self.assertEqual(P.cap_bound_counts([(1, 5), (2, 6), (3, 6)], CAP), {"mult": 0, "floor": 1})

    def test_story_19_17_a_natural_plus_one_rise_is_no_evidence_of_the_multiplicative_cap(self):
        rise = [(h, 4 + h) for h in range(150)]      # +1 a block, all below the multiplicative regime
        self.assertEqual(P.rise_cap_verdict(rise, CAP)["verdict"], "green")
        self.assertEqual(P.cap_bound_counts(rise, CAP), {"mult": 0, "floor": 149})
        thr = P.mult_threshold(CAP)
        self.assertTrue(P.mult_regime(thr, CAP) and not P.mult_regime(thr - 1, CAP))
        self.assertEqual(P.cap_bound_counts([(1, thr), (2, P.cap_bound(thr, CAP))], CAP), {"mult": 1, "floor": 0})
        self.assertEqual(P.cap_bound_counts([(1, thr), (2, thr + 1)], CAP)["mult"], 0)

    def test_story_19_17_the_700_stay_is_gated_on_the_multiplicative_count_and_the_100_stay_says_its_regime(self):
        flat = [(h, 4 + min(h, 100)) for h in range(701)]
        v = P.stay_verdict(flat, CAP, 4, 700)
        self.assertTrue(v["gated_on_mult"])
        self.assertEqual(v["verdict"], "invalid")
        self.assertIn("not evidence for DW-1912", v["reasons"][0])
        capped = list(zip(range(701), [4] + P.cap_upper_series(4, 700, CAP)))
        self.assertEqual(P.stay_verdict(capped, CAP, 4, 700)["verdict"], "green")
        short = P.stay_verdict(capped[:101], CAP, 4, 100)
        self.assertFalse(short["gated_on_mult"])
        self.assertEqual(short["verdict"], "green")
        self.assertIn("+1 floor regime", short["regime_note"])
        self.assertEqual(P.stay_verdict([(1, 1000), (2, 1100)], CAP, 1000, 700)["verdict"], "red")

    def test_story_19_17_the_honest_control_is_red_when_it_rises_to_the_cap(self):
        flat = [(h, 300) for h in range(30)]
        self.assertEqual(P.honest_control_verdict(flat, CAP)["verdict"], "green")
        rising = list(zip(range(30), [300] + P.cap_upper_series(300, 29, CAP)))
        v = P.honest_control_verdict(rising, CAP)
        self.assertEqual(v["verdict"], "red")
        self.assertGreater(v["cap_bound_mult"], 0)
        self.assertEqual(P.honest_control_verdict([(1, 300), (2, 400)], CAP)["verdict"], "red")

    def test_story_19_17_the_two_stamp_half_must_cross_a_binding_cap(self):
        flat = [(h, 300) for h in range(61)]
        v = P.stamps_half_verdict(flat, CAP)
        self.assertEqual(v["verdict"], "invalid")
        self.assertIn("not evidence for DW-1912", v["reasons"][0])
        capped = list(zip(range(61), [300] + P.cap_upper_series(300, 60, CAP)))
        self.assertEqual(P.stamps_half_verdict(capped, CAP)["verdict"], "green")
        self.assertEqual(P.stamps_half_verdict([(1, 300), (2, 400)], CAP)["verdict"], "red")

    def test_story_19_17_the_plans_lwma_mirror_holds_a_steady_window_and_rises_under_fast_stamps(self):
        k = P.plan_figures(P.manifest_constants(P.MANIFEST.read_text()), P.lwma_ratio_from_source(P.LWMA_SOURCE.read_text()))
        self.assertIsNotNone(k)
        st = P.seed_state(300, k, 1_000_000, 2_000_000)
        self.assertEqual(P.lwma_next(st["entries"], k["target_time"], k["max_block_time"]), 300)
        rows = P.simulate(st, ["median-plus-one"] * 5, k, CAP, 400.0)
        # the first block's target is the steady window's own figure; from the second on, the fast stamps push the LWMA past the cap, which then binds
        self.assertEqual([r["target"] for r in rows], [300] + P.cap_upper_series(300, 4, CAP))
        self.assertEqual(P.first_mult_binding(rows), 2)

    def test_story_19_17_a_drop_to_zero_is_red_and_a_drop_above_it_is_not(self):
        self.assertEqual(P.rise_cap_verdict([(1, 50), (2, 0)], CAP)["verdict"], "red")
        self.assertEqual(P.rise_cap_verdict([(1, 50), (2, 20)], CAP)["verdict"], "green")

    def test_story_19_17_a_gap_between_samples_is_bounded_by_the_compound_cap(self):
        bound = P.cap_bound(1000, CAP, 3)
        self.assertEqual(P.rise_cap_verdict([(1, 1000), (4, bound)], CAP)["verdict"], "green")
        self.assertEqual(P.rise_cap_verdict([(1, 1000), (4, bound + 1)], CAP)["verdict"], "red")

    def test_story_19_17_the_mirror_of_the_nodes_rule(self):
        self.assertEqual(P.capped_rise(5, 10**9, CAP), 6)
        self.assertEqual(P.capped_rise(1000, 10**9, CAP), 1000 * CAP // 1000)
        self.assertEqual(P.capped_rise(1000, 1001, CAP), 1001)
        self.assertGreater(P.blocks_to_rise(4, 1000, CAP), 0)


class Story1917OneTarget(unittest.TestCase):
    def test_story_19_17_one_nodes_differing_answer_is_red(self):
        ans = {i: answer() for i in range(10)}
        self.assertEqual(P.one_target_verdict(ans)["verdict"], "green")
        bad = {**ans, 6: answer(target=8)}
        v = P.one_target_verdict(bad)
        self.assertEqual(v["verdict"], "red")
        self.assertIn("node 6", v["reasons"][0])
        self.assertEqual(P.one_target_verdict({**ans, 2: None})["verdict"], "red")

    def test_story_19_17_the_control_is_the_reference(self):
        ans = {i: answer() for i in range(10)}
        self.assertEqual(P.one_target_verdict(ans, answer())["verdict"], "green")
        self.assertEqual(P.one_target_verdict(ans, answer(target=9))["verdict"], "red")


class Story1917Records(unittest.TestCase):
    def test_story_19_17_the_reorg_lines_and_the_overall_verdict(self):
        text = "peer a: applied 3 block(s) in a reorg from height 41; our tip is now 44 (x)\npeer b: applied 1 block(s); our tip is now 45 (y)\n"
        self.assertEqual(P.reorg_forks(text), [41])
        self.assertEqual(P.overall({"A": {"verdict": "green"}, "B": {"verdict": "green"}})["verdict"], "green")
        self.assertEqual(P.overall({"A": {"verdict": "green"}, "B": {"verdict": "red", "reasons": ["x"]}})["verdict"], "red")
        self.assertEqual(P.overall({"A": {"verdict": "green"}, "E-stay": {"verdict": "not run"}})["verdict"], "invalid")
        self.assertEqual(P.overall({})["verdict"], "invalid")

    def test_story_19_17_the_stamp_room_from_the_genesis(self):
        g = P.genesis_stamp_from_source(P.GENESIS_SOURCE.read_text())
        self.assertIsNotNone(g)
        self.assertEqual(P.stamp_room_blocks(g, g + 6000, 0, 60), 100)
        self.assertEqual(P.stamp_room_blocks(g, g - 10_000, 0, 60), 0)


class Story1917VerdictWiring(unittest.TestCase):
    def test_story_19_17_a_red_sample_makes_the_leg_red_and_green_samples_keep_its_verdict(self):
        green = {"label": "x", "verdict": "green", "reasons": []}
        red = {"label": "after", "verdict": "red", "reasons": ["node 6 answers target=8 against 7"]}
        self.assertEqual(P.fold_samples({"verdict": "green", "reasons": []}, [green, green])["verdict"], "green")
        v = P.fold_samples({"verdict": "green", "reasons": []}, [green, red])
        self.assertEqual(v["verdict"], "red")
        self.assertIn("node 6", v["reasons"][0])
        self.assertEqual(P.fold_samples({"verdict": "invalid", "reasons": ["x"]}, [green])["verdict"], "invalid")
        self.assertEqual(P.fold_samples({"verdict": "invalid", "reasons": ["x"]}, [red])["verdict"], "red")
        self.assertEqual(P.fold_samples({"verdict": "green", "reasons": []}, [{"label": "s", "verdict": "invalid"}])["verdict"], "red")

    def test_story_19_17_combine_is_red_then_invalid_then_green(self):
        g, r, i = {"verdict": "green", "reasons": []}, {"verdict": "red", "reasons": ["r"]}, {"verdict": "not run", "reasons": ["n"]}
        self.assertEqual(P.combine([g, g])["verdict"], "green")
        self.assertEqual(P.combine([g, i, r])["verdict"], "red")
        self.assertEqual(P.combine([g, i])["verdict"], "invalid")
        self.assertEqual(P.combine([])["verdict"], "invalid")

    def test_story_19_17_a_named_control_that_does_not_answer_is_red(self):
        ans = {i: answer() for i in range(10)}
        self.assertEqual(P.one_target_verdict({**ans, 9: None}, None, require_control=True)["verdict"], "red")
        self.assertEqual(P.one_target_verdict(ans, answer(), require_control=True)["verdict"], "green")


class Story1917LegBReorgs(unittest.TestCase):
    def test_story_19_17_a_tie_with_the_isolated_node_on_the_honest_tip_is_red(self):
        on = {i: "H" for i in range(10)}
        v = P.leg_b_verdict("tie", on, "W", "H", 0, [], n=10)
        self.assertEqual(v["verdict"], "red")
        self.assertIn("node 0", v["reasons"][0])

    def test_story_19_17_leg_b_with_fewer_answers_is_invalid(self):
        on = {i: "H" for i in range(9)}
        self.assertEqual(P.leg_b_verdict("honest", on, "W", "H", 0, [], n=10)["verdict"], "invalid")
        self.assertEqual(P.leg_b_verdict("honest", {**on, 9: None}, "W", "H", 0, [], n=10)["verdict"], "invalid")
        self.assertEqual(P.leg_b_verdict("honest", {}, "W", "H", 0, [], n=10)["verdict"], "invalid")
        self.assertEqual(P.leg_b_verdict("withheld", {**on, 9: None}, "W", "H", 0, [], n=10)["verdict"], "red")

    def test_story_19_17_the_losers_reorg_is_judged_from_the_nodes_own_logs(self):
        nodes = list(range(10))
        exp, others = P.leg_b_reorgs_expected("withheld", 2, 0, nodes)
        self.assertEqual(exp, {i: 1 for i in range(1, 10)})
        self.assertEqual(others, [0])
        logs = {i: [12, 50] for i in range(1, 10)} | {0: [12]}
        v = P.reorg_record_verdict(exp, others, logs, 50)
        self.assertEqual(v["verdict"], "green", v)
        self.assertEqual(v["depths"]["3"], 1)
        self.assertEqual(P.reorg_record_verdict(exp, others, {**logs, 4: [12]}, 50)["verdict"], "red")
        self.assertEqual(P.reorg_record_verdict(exp, others, {**logs, 0: [50]}, 50)["verdict"], "red")
        self.assertEqual(P.reorg_record_verdict(exp, others, {**logs, 5: None}, 50)["verdict"], "invalid")
        exp, others = P.leg_b_reorgs_expected("tie", 1, 0, nodes)
        self.assertEqual(exp, {0: 1})
        exp, others = P.leg_b_reorgs_expected("honest", 3, 0, nodes)
        self.assertEqual(exp, {0: 3})
        self.assertEqual(P.reorg_record_verdict(exp, others, {i: [] for i in nodes}, 50)["verdict"], "red")

    def test_dw_2362_a_reorg_whose_summary_line_was_lost_is_read_from_the_switch_itself(self):
        w, l = (1682, "9" * 64), (1677, "2" * 64)
        line = "11:17:15 [agc::tip] INFO  AGC_BLOCK_TIP height={} hash={} bytes=520 payments=0 source={} // x\n"
        self.assertEqual(P.tip_switches(line.format(*w, "reorg") + line.format(*w, "peer") + line.format(*w, "local")), [w])
        exp, others = {0: 1420, 1: 1420}, [5]
        cut = {0: l, 1: l, 5: w}
        forks = {0: [222], 1: [222, 257], 5: [222]}
        judge = lambda sw, f=forks, c=cut: P.reorg_record_verdict(exp, others, P.with_witnessed_switch(f, sw, 257, w, l, c), 257)["verdict"]
        ok = {0: [w], 1: [w], 5: []}
        self.assertEqual(judge(ok), "green")
        self.assertEqual(judge({**ok, 0: []}), "red", "no switch and no line: no reorg")
        self.assertEqual(judge({**ok, 0: [(1682, "8" * 64)]}), "red", "a switch to another block of that height")
        self.assertEqual(judge({**ok, 0: [w, l]}), "red", "more than one switch: the depth is not known")
        self.assertEqual(judge(ok, c={**cut, 0: (300, "7" * 64)}), "red", "it was not on the losing tip at the cut, so the depth is not known")
        self.assertEqual(judge({**ok, 5: [w]}), "red", "a winner that switched")
        self.assertEqual(judge({**ok, 0: None}), "invalid", "a log not read")
        self.assertEqual(judge(ok, f={**forks, 0: None}), "invalid")

    def test_dw_2362_the_from_scratch_text_must_name_the_peers_to_sync_from(self):
        old = "THE FORK POINT 1802 IS BELOW WHAT THIS NODE CAN REWIND TO (1902), so the repair command cannot help: stop the node, delete the `agc_state`\n"
        new = old.rstrip("\n") + ", name peers on the chain you want in `force_sync_peers`, and start it\n"
        self.assertFalse(AT.from_scratch_names_peers(old))
        self.assertTrue(AT.from_scratch_names_peers(old + new))
        self.assertFalse(AT.from_scratch_names_peers(new + old), "the LAST text is the one the operator reads")
        self.assertFalse(AT.from_scratch_names_peers("force_sync_peers names 2 peers\n"))
        node = (P.REPO / "node/base_layer/core/src/chain_storage/agc_state/mod.rs").read_text()
        text = node.split("pub const RESYNC_FROM_SCRATCH", 1)[1].split('";', 1)[0]
        self.assertIn("force_sync_peers", text, "the node's own text")

    def test_story_19_17_the_control_k_0_records_no_reorg(self):
        exp, others = P.leg_b_reorgs_expected("honest", 0, 0, list(range(10)))
        self.assertEqual(exp, {})
        self.assertEqual(P.reorg_record_verdict(exp, others, {i: [3] for i in range(10)}, 50)["verdict"], "green")
        self.assertEqual(P.reorg_record_verdict(exp, others, {**{i: [] for i in range(10)}, 0: [50]}, 50)["verdict"], "red")

    def test_story_19_17_a_branch_with_no_target_named_is_never_counted_as_zero(self):
        with self.assertRaises(ValueError):
            P.withheld_winner([{"height": 5, "target": None}], [{"height": 5, "target": 4}], "target")


class Story1917EmptyInputs(unittest.TestCase):
    def test_story_19_17_a_node_missing_from_the_tips_before_is_not_judged_unchanged(self):
        before = {i: t for i, t in tips().items() if i != 6}
        v = P.refusal_verdict([line(i) for i in range(10)], 10, before, tips())
        self.assertEqual(v["verdict"], "invalid", v)
        self.assertIn("6", v["reasons"][0])
        self.assertEqual(P.refusal_verdict([line(i) for i in range(10)], 10, {**tips(), 3: None}, tips())["verdict"], "invalid")

    def test_story_19_17_a_duplicate_answer_counts_once(self):
        lines = [line(i) for i in range(9)] + [line(0)]
        v = P.refusal_verdict(lines, 10, tips(), tips())
        self.assertEqual(v["verdict"], "invalid", v)
        self.assertIn("9 of 10 distinct", v["reasons"][0])
        self.assertEqual(P.refusal_verdict([], 10, tips(), tips())["verdict"], "invalid")

    def test_story_19_17_no_loser_read_is_invalid_not_green(self):
        self.assertEqual(P.stuck_verdict({}, [], {})["verdict"], "invalid")
        health = {i: "stuck: behind" for i in range(5)}
        self.assertEqual(P.stuck_verdict({**health, 3: None}, [], {i: True for i in range(5)})["verdict"], "invalid")

    def test_story_19_17_leg_c_reads_past_cap_recovery_by_its_real_keys(self):
        import inspect
        src = inspect.getsource(AT.past_cap_recovery) + inspect.getsource(AT.recover_node) + inspect.getsource(AT.timed_resync)
        for key in ('rec["stuck"]', 'rec["health_at_end"]', 'rec["recovery"]', '"health": t["health"]', 'out["reached_tip"]', 'rec["reached_tip"]'):
            self.assertIn(key, src, f"agc_attack's past-cap record no longer writes {key}")
        # a record of the real shape: node 0 reported stuck and was repaired; node 1 stayed healthy and was resynced from scratch (timed_resync's record)
        past_cap = {"stuck": {"0": {"seconds_after_heal": 12.0, "health": "stuck: the heaviest chain parts deeper than 1440", "tip": "aa" * 32, "height": 1600}},
                    "health_at_end": {"0": "stuck: the heaviest chain parts deeper than 1440", "1": "healthy"},
                    "recovery": {"0": {"repair_height": 60, "reached_tip": True, "operator_total_s": 40.0},
                                 "1": {"stop": {}, "deleted": [], "reached_tip": True, "total_s": 300.0, "path": "RESYNC_FROM_SCRATCH"}}}
        health, repaired = P.leg_c_readings(past_cap, [0, 1])
        self.assertTrue(health[0].startswith("stuck:"))
        self.assertEqual(health[1], "healthy")
        self.assertEqual(repaired, {0: True, 1: True})
        v = P.stuck_verdict(health, [], repaired)
        self.assertEqual(v["verdict"], "red")
        self.assertIn("[1]", v["reasons"][0])
        health, repaired = P.leg_c_readings({}, [0, 1])
        self.assertEqual(health, {0: None, 1: None})
        self.assertEqual(P.stuck_verdict(health, [], repaired)["verdict"], "red")      # not repaired is red; with no health read at all it is not green


class Story1917Robustness(unittest.TestCase):
    def test_story_19_17_legs_are_upper_cased_and_an_unknown_letter_is_refused(self):
        self.assertEqual(P.parse_legs("a, b,e"), ["A", "B", "E"])
        self.assertEqual(P.parse_legs(None), ["A", "B", "C", "D", "E"])
        self.assertEqual(P.parse_legs("e-genesis,E-REORG"), ["E-genesis", "E-reorg"])      # DW-2362: a part of E by its name
        self.assertEqual([n for n in P.LEG_ORDER if P.leg_asked(n, ["E-genesis", "E-reorg"])], ["E-genesis", "E-reorg"])
        self.assertEqual([n for n in P.LEG_ORDER if P.leg_asked(n, ["E", "A"])], ["E-genesis", "E-reorg", "E-stay", "E-stamps", "A"])
        with self.assertRaises(ValueError):
            P.parse_legs("E-stamps")      # it starts from the target E-stay leaves
        self.assertEqual(P.parse_legs("E-stay,E-stamps"), ["E-stay", "E-stamps"])
        for bad in ("A,F", "x", ","):
            with self.assertRaises(ValueError):
                P.parse_legs(bad)
        r = subprocess.run([sys.executable, str(HERE / "pow_legs.py"), "--legs", "A,Q"], capture_output=True, text=True, timeout=120)
        self.assertEqual(r.returncode, 2)
        self.assertIn("unknown leg", r.stderr)
        for extra in ([], ["--plan"]):      # refused before anything is planned or started, the same way with and without --plan
            r = subprocess.run([sys.executable, str(HERE / "pow_legs.py"), "--legs", "E-genesis,E-stamps", *extra], capture_output=True, text=True, timeout=120)
            self.assertEqual((r.returncode, r.stdout), (2, ""), extra)
            self.assertIn("ask for E-stay too", r.stderr)

    def test_story_19_17_an_empty_majority_or_honest_side_is_a_named_error(self):
        for maj, hon in (([], [6, 7]), ([0, 1], [])):
            with self.assertRaises(ValueError) as e:
                P.stay_schedule(10, maj, hon)
            self.assertIn("e_majority", str(e.exception))

    def test_story_19_17_fit_batch_with_no_block_asked_mines_none(self):
        now = 1_800_000_000
        self.assertEqual(P.fit_batch("spacing:60", now - 100, now, 540, 30, 0), ("spacing:60", 0))
        self.assertEqual(P.fit_batch("spacing:60", now + 535, now, 540, 30, -3), ("spacing:60", -3))

    def test_story_19_17_a_genesis_date_that_does_not_parse_is_none(self):
        self.assertIsNone(P.genesis_stamp_from_source('parse_from_rfc2822("Thu, 31 Feb 2026 nonsense")'))
        self.assertIsNone(P.genesis_stamp_from_source("no date here"))

    def test_story_19_17_the_miner_time_limit_follows_the_work_and_never_drops_below_the_default(self):
        self.assertEqual(P.block_timeout(1, 2, CAP, 400.0), 120.0)
        big = P.block_timeout(20_000, 5, CAP, 400.0)
        self.assertGreater(big, 6 * 5 * 20_000 / 400.0)
        self.assertGreaterEqual(P.block_timeout(20_000, 5, None, 400.0), 300.0)

    def test_story_19_17_the_clock_offset_is_measured_only_where_the_probe_shows_the_clock(self):
        probes = {0: {"template_stamp": 1_000_010, "median_stamp": 900_000, "future_time_limit": 540},
                  1: {"template_stamp": 900_001, "median_stamp": 900_000, "future_time_limit": 540}, 2: None}
        o = P.clock_offsets(probes, 1_000_009.0, 1_000_011.0)
        self.assertEqual(o["0"]["offset_s"], 0.0)
        self.assertEqual(o["0"]["limit"], 1_000_010 + 540)
        self.assertIsNone(o["1"]["offset_s"])
        self.assertIn("not measured", o["1"]["how"])
        self.assertIsNone(o["2"]["offset_s"])


class Story1917ReviewFollowUp(unittest.TestCase):
    """The follow-up review of 2026-12-11: the glue the run hands the judges, read through pure functions."""

    def test_story_19_17_a_cap_not_above_one_is_refused_not_looped_on(self):
        with self.assertRaises(ValueError):
            P.mult_threshold(1000)
        m = {**P.manifest_constants(P.MANIFEST.read_text()), "AGC_DIFFICULTY_RISE_CAP_PERMILLE": 1000}
        p = P.plan(manifest=m)      # must return (it looped for ever before), and the plan refuses it
        self.assertTrue(any("not a cap above 1" in x for x in P.plan_problems(p, allow_long=True)))
        self.assertFalse([x for x in p["legs"] if x["leg"].startswith("E-")])

    def test_story_19_17_a_legs_subset_is_priced_as_itself(self):
        full, sub = P.plan(), P.plan(legs_asked=["A", "D"])
        self.assertEqual(sorted({x["leg"] for x in sub["legs"]}), ["A", "D"])
        self.assertEqual(sub["order"], ["D", "A"])
        self.assertLess(sub["total_minutes"], full["total_minutes"])
        slow = P.plan(hashrate=1.0, legs_asked=["A"])
        self.assertFalse(any("budget" in x for x in P.plan_problems(slow)), "leg A alone is not hours of hashing even at 1 H/s")

    def test_story_19_17_the_forge_lines_are_keyed_by_the_nodes_index(self):
        url = {f"http://127.0.0.1:{28200 + i}": i for i in range(10)}
        lines = P.map_forge_nodes([{"node": u, "accepted": False, "reason": "x"} for u in url] + [{"node": "http://elsewhere", "accepted": False}], url)
        self.assertEqual([l["node"] for l in lines[:10]], list(range(10)))
        self.assertEqual(lines[10]["node"], "http://elsewhere")
        v = P.refusal_verdict([l for l in lines if isinstance(l["node"], int)], 10, tips(), tips())
        self.assertEqual(v["verdict"], "green")

    def test_story_19_17_the_driver_reads_the_legs_result_by_its_real_fields(self):
        doc = {"verdict": "PASS", "liveness_verdict": "pass", "pow_legs": {"pow_legs_verdict": {"verdict": "green"}}}
        self.assertEqual(P.drive_verdict(0, doc, None), "green")
        self.assertEqual(P.drive_verdict(1, doc, None), "red")
        self.assertEqual(P.drive_verdict(0, {**doc, "liveness_verdict": "fail"}, None), "red")
        self.assertEqual(P.drive_verdict(0, {**doc, "verdict": "pass"}, None), "red", "agc_live writes PASS in capitals")
        self.assertEqual(P.drive_verdict(0, {**doc, "pow_legs": {"pow_legs_verdict": {"verdict": "invalid"}}}, None), "red")
        self.assertEqual(P.drive_verdict(2, {}, None), "invalid")
        self.assertEqual(P.drive_verdict(2, doc, "up.sh"), "invalid")
        src = (HERE / "agc_live.py").read_text()
        self.assertIn('"PASS"', src)
        self.assertIn('liveness_verdict', src)

    def test_story_19_17_a_node_that_only_lags_is_no_verdict_and_one_on_another_block_refused(self):
        row = {"hash": "bb" * 32, "height": 60}
        t = {0: {"hash": "bb" * 32, "height": 60}, 1: {"hash": "cc" * 32, "height": 60}, 2: {"hash": "aa" * 32, "height": 59}, 3: None}
        self.assertEqual(P.tip_acceptance(t, row), {0: True, 1: False, 2: None, 3: None})



class Story1917StarDials(unittest.TestCase):
    def test_story_19_17_each_half_is_dialled_into_one_star(self):
        self.assertEqual(P.star_dials([4, 5, 6]), [(5, [4]), (6, [4])])
        self.assertEqual(P.star_dials([0]), [], "a lone node dials nothing")
        self.assertEqual(P.star_dials([]), [])


class Story1917OwedRunFindings(unittest.TestCase):
    """The owed run's findings (three runs on 2026-12-11, F1 to F5): the reasons survive, the stamp room is kept, replayed-monero-work gets answers, the halves
    connect, the plan says what the run costs."""

    # F1 -------------------------------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_a_verdict_line_carries_its_first_reasons_on_one_clipped_line(self):
        rec = {"verdict": "invalid", "seconds": 230.0, "reasons": ["Fail: half B: nodes did not settle\n on one tip " + "x" * 900, "second", "third", "fourth"]}
        ln = P.verdict_line("E-genesis", rec)
        self.assertTrue(ln.startswith("leg E-genesis: invalid in 230.0 s: Fail: half B: nodes did not settle on one tip"))
        self.assertNotIn("\n", ln)
        self.assertLessEqual(len(ln), len("leg E-genesis: invalid in 230.0 s: ") + P.CFG["reason_clip"])
        self.assertNotIn("fourth", ln)
        self.assertEqual(P.verdict_line("B", {"verdict": "green", "seconds": 1.0, "reasons": []}), "leg B: green in 1.0 s")
        self.assertIn("A: invalid: the forge", P.overall({"A": {"verdict": "invalid", "reasons": ["the forge refused"]}})["reasons"][0])

    def test_story_19_17_the_leg_loop_writes_the_record_after_every_leg_with_fake_legs(self):
        parts, said, written = {}, [], []

        def write(after):
            written.append((after, {k: dict(v) for k, v in parts.items()}))

        def boom(rec):
            raise RuntimeError("the forge said no")
        legs = {"E-genesis": lambda r: r.update(verdict="green", reasons=[]), "A": boom, "B": lambda r: r.update(verdict="red", reasons=["k=1: wrong tip"]),
                "E-reorg": lambda r: r.update(verdict="green", reasons=[])}
        ticks = iter(range(100))
        unusable = P.run_legs(("E-genesis", "A", "B", "E-reorg", "C"), ["A", "B", "E"], legs, parts, said.append, write,
                              after_failure=lambda rec: rec.setdefault("checked", True), skip=lambda n: "no cap" if n == "E-reorg" else None,
                              clock=lambda: next(ticks))
        self.assertIsNone(unusable)
        self.assertEqual([a for a, _ in written], ["E-genesis (running)", "E-genesis", "A (running)", "A", "B (running)", "B", "E-reorg"])
        self.assertEqual(written[2][1]["A"]["verdict"], "running", "a killed run names the leg it was in")
        self.assertEqual(written[3][1]["A"]["verdict"], "invalid")
        self.assertIn("RuntimeError: the forge said no", written[3][1]["A"]["reasons"][0])
        self.assertEqual(written[-1][1]["E-reorg"], {"verdict": "not run", "reasons": ["no cap"]})
        self.assertNotIn("C", parts, "a letter not asked is not a leg of the run")
        self.assertIn("leg A: invalid in 1 s: RuntimeError: the forge said no", said)
        self.assertIn("leg B: red in 1 s: k=1: wrong tip", said)
        self.assertIn("leg E-reorg: not run: no cap", said)

    def test_story_19_17_a_leg_after_an_unusable_network_is_not_run_by_name_and_still_written(self):
        parts, written = {}, []

        def boom(rec):
            raise RuntimeError("x")
        u = P.run_legs(("A", "B"), ["A", "B"], {"A": boom, "B": lambda r: r.update(verdict="green")}, parts, lambda m: None,
                       lambda after: written.append(after), after_failure=lambda rec: False)
        self.assertEqual(u, "A")
        self.assertEqual(parts["B"]["verdict"], "not run")
        self.assertIn("after leg A", parts["B"]["reasons"][0])
        self.assertEqual(written[-1], "B")

    def test_story_19_17_the_progress_record_is_written_atomically_and_a_stopped_run_reads_as_invalid(self):
        import json
        import os
        import tempfile
        import time as _t
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            started = _t.time() - 5
            P.write_progress(d / P.PROGRESS_FILE, {"written_after_leg": "C", "pow_legs": {"legs": {"C": {"verdict": "invalid", "reasons": ["why"]}}}})
            self.assertEqual(sorted(x.name for x in d.iterdir()), [P.PROGRESS_FILE], "no temporary file is left beside it")
            self.assertEqual(json.loads((d / P.PROGRESS_FILE).read_text())["written_after_leg"], "C")
            (d / "results").mkdir()
            doc = P.read_result(d, d, started)
            self.assertTrue(doc["partial"])
            self.assertEqual(doc["pow_legs"]["legs"]["C"]["reasons"], ["why"])
            self.assertEqual(P.drive_verdict(-15, doc, None), "invalid", "a run stopped by SIGTERM (run 3) is invalid, never red")
            self.assertEqual(P.read_result(d, d, _t.time() + 60), {}, "a progress file older than the run is not this run's")
            (d / "results" / "pow_legs_19_17-x.json").write_text(json.dumps({"verdict": "PASS"}))
            os.utime(d / "results" / "pow_legs_19_17-x.json")
            self.assertEqual(P.read_result(d, d, started), {"verdict": "PASS"}, "agc_live's own result wins over the progress record")

    # F2 -------------------------------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_the_order_stamps_no_block_at_the_clock_before_e_stamps(self):
        self.assertEqual(P.clock_stamped_before(P.LEG_ORDER), [], "one block at the clock ends the back-dating for good (AIP-0001)")
        self.assertEqual(P.LEG_ORDER[-3:], ("E-stamps", "D", "A"), "the legs that stamp at the clock run last, and A's honest control after them all")
        self.assertEqual(sorted(P.LEG_ORDER), sorted(["E-genesis", "A", "B", "E-reorg", "C", "E-stay", "E-stamps", "D"]), "no leg is lost")
        # the old order is the bad reading: leg A's control before the legs that need thousands of back-dated blocks
        self.assertEqual([leg for leg, _ in P.clock_stamped_before(("E-genesis", "A", "B", "E-reorg", "C", "E-stay", "E-stamps", "D"))], ["A"])

    def test_story_19_17_the_back_dated_chain_stays_back_dated_and_one_clock_block_ends_it(self):
        g = P.genesis_stamp_from_source(P.GENESIS_SOURCE.read_text())
        now, ftl, mc, margin = g + 83 * 86400, 540, 11, P.CFG["stamp_margin_s"]
        # the spacings of B, E (ii), C and the stays from the genesis on: every block is back-dated, and none is refused
        before = [("spacing:30", 260), ("spacing:60", 20), ("spacing:120", 1420), ("spacing:60", 11), ("median-plus-one", 60), ("spacing:360", 120)]
        rows = P.stamp_walk([g], before, now, ftl, mc, margin)
        self.assertEqual(len(rows), sum(n for _, n in before))
        self.assertTrue(all(r["stamp"] < now - P.CFG["clock_near_s"] for r in rows))
        self.assertFalse(any(r["room_lost"] for r in rows))
        # one block at the clock: the room is lost with it, no later block goes back more than the limit, and median-plus-one is refused
        rows = P.stamp_walk([g + 30 * i for i in range(300)], [("clock", 1), ("spacing:60", 20)], now, ftl, mc, margin)
        self.assertTrue(all(r["room_lost"] for r in rows))
        self.assertTrue(all(r["stamp"] >= now - ftl for r in rows))
        with self.assertRaises(ValueError) as e:
            P.stamp_walk([g + 30 * i for i in range(300)], [("clock", 1), ("median-plus-one", 1)], now, ftl, mc, margin)
        self.assertIn("the node would refuse it", str(e.exception))

    def test_story_19_17_median_plus_one_after_a_slow_batch_needs_one_window_at_the_target_time(self):
        now, ftl, mc, margin, g = 1_800_000_000, 540, 11, 30, 1_790_000_000
        for slow in (120, 360):
            parents = [g + slow * i for i in range(30)]
            self.assertFalse(P.plus_one_allowed(P.median_of(parents[-mc:]), parents[-1], ftl), slow)
            with self.assertRaises(ValueError):
                P.stamp_walk(parents, [("median-plus-one", 1)], now, ftl, mc, margin)
            rows = P.stamp_walk(parents, [("spacing:60", mc), ("median-plus-one", 60)], now, ftl, mc, margin)
            self.assertEqual({r["mode"] for r in rows[mc:]}, {"median-plus-one"}, slow)
        self.assertTrue(P.plus_one_allowed(1_000, 1_001 + ftl, ftl), "exactly the limit below the highest: accepted")
        self.assertFalse(P.plus_one_allowed(1_000, 1_002 + ftl, ftl), "one second more: refused")
        self.assertEqual(P.lowest_stamp(1_000, 1_002 + ftl, ftl), 1_002)

    def test_story_19_17_the_plans_mirror_refuses_a_stamp_the_node_would_refuse(self):
        k = P.plan_figures(P.manifest_constants(P.MANIFEST.read_text()), P.lwma_ratio_from_source(P.LWMA_SOURCE.read_text()))
        st = P.seed_state(300, k, 1_000_000, 2_000_000)
        P.simulate(st, ["spacing:120"] * 20, k, CAP, 400.0)
        with self.assertRaises(ValueError):
            P.simulate(st, ["median-plus-one"], k, CAP, 400.0)
        self.assertEqual(len(P.simulate_level_out(st, k, CAP, 400.0)), k["median_count"])
        self.assertEqual(P.simulate_level_out(st, k, CAP, 400.0), [], "level already: nothing is mined")
        P.simulate(st, ["median-plus-one"] * 60, k, CAP, 400.0)

    def test_story_19_17_the_guard_fails_at_once_when_one_parent_is_at_the_clock(self):
        now, near = 1_800_000_000, P.CFG["clock_near_s"]
        self.assertIn("lost before E-stamps", P.stamp_room_lost(now - 10, now))
        self.assertIn("lost before E-stamps", P.stamp_room_lost(now - near + 1, now))
        self.assertIsNone(P.stamp_room_lost(now - near, now))
        self.assertIsNone(P.stamp_room_lost(None, now))

    # F3 -------------------------------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_replayed_monero_work_needs_the_block_range_route_the_mining_preset_does_not_allow(self):
        preset = (P.REPO / "node" / "common" / "config" / "presets" / "c_base_node_b_mining_allow_methods.toml").read_text()
        forge = (P.REPO / "node" / "applications" / "agc_node" / "examples" / "agc_pow_forge.rs").read_text()
        self.assertIn("get_agc_block_range(", forge, "the forge reads the previous block through the block-range route")
        self.assertNotIn('"get_agc_block_range"', preset, "the evidence of run 3's 0 answers: the preset up.sh writes refuses the route")
        new, changed = P.with_block_range_allowed(preset)
        self.assertTrue(changed)
        self.assertIn('grpc_server_allow_methods = [\n    "get_agc_block_range",\n', new)
        self.assertEqual(P.with_block_range_allowed(new), (new, False), "already allowed: unchanged")
        with self.assertRaises(ValueError):
            P.with_block_range_allowed(preset + "\n" + preset)

    def test_story_19_17_a_forge_that_answers_nothing_names_its_own_refusal(self):
        v = P.refusal_verdict([], 10, tips(), tips(), forge_error="agc_pow_forge: block 41: method not allowed (PermissionDenied)")
        self.assertEqual(v["verdict"], "invalid")
        self.assertTrue(any("PermissionDenied" in r for r in v["reasons"]))

    # F4 -------------------------------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_a_half_is_dialled_by_address_and_judged_by_its_connections(self):
        class Net:
            nodes = [{"p2p": 28200 + 10 * i} for i in range(10)]

            def pk(self, j):
                return f"pk{j}"
        self.assertEqual(P.dial_commands(Net(), [4]), ["add-peer pk4 /ip4/127.0.0.1/tcp/28240", "dial-peer pk4"])
        conns = {4: [{"peer": 5}], 5: [{"peer": 4}], 6: [{"peer": 0}], 7: [], 8: None}
        self.assertEqual(P.star_missing(conns, [4, 5, 6, 7, 8]), [6, 7, 8], "a connection across the cut does not join a half")
        self.assertEqual(P.star_missing({0: []}, [0]), [], "a lone node needs no connection")

    def test_story_19_17_the_legs_ban_outlasts_the_longest_leg(self):
        import re
        ban_1h = int(re.search(r"^BAN_SECONDS = (\d+)", (HERE / "agcnet.py").read_text(), re.M).group(1))
        p = P.plan(hashrate=P.CFG["hashrate_default_hs"])
        longest = max(x["minutes"] for x in p["legs"]) * 60
        self.assertLess(ban_1h, P.CFG["ban_s"], "agcnet's ban expired inside leg C in run 3")
        self.assertGreater(P.CFG["ban_s"], longest)
        self.assertGreaterEqual(P.CFG["ban_s"], P.CFG["run_timeout_h"] * 3600)

    def test_story_19_17_the_over_limit_margin_outlasts_the_solve_at_a_high_target(self):
        self.assertEqual(P.over_limit_s_for(4, 160.0), P.CFG["over_limit_min_s"])
        self.assertGreater(P.over_limit_s_for(400, 160.0), 400 / 160.0 * 2)

    # F5 -------------------------------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_the_plan_prices_from_run_2_and_names_the_slow_legs(self):
        p = P.plan(hashrate=147.4)
        self.assertIn("run 2", p["pricing"])
        self.assertTrue(p["slow_legs"] and p["slow_legs"][0].startswith("E-stay"), p["slow_legs"])
        c = next(x for x in p["legs"] if x["leg"] == "C")
        self.assertIn("band (4, 8)", c["note"], "leg C warms into a stated band before its fork")
        b = next(x for x in p["legs"] if x["leg"] == "B")
        wb = P.CFG["a_warmup_plan_blocks"]
        self.assertEqual(b["warm_blocks"], wb, "leg B holds the first warm-up")
        warm_s = wb * P.CFG["per_block_overhead_s"] + -(-wb // P.CFG["a_warmup_blocks"]) * P.CFG["per_batch_overhead_s"]
        self.assertAlmostEqual(b["minutes"], (len(P.CFG["b_ks"]) * P.CFG["b_per_k_s"] + warm_s) / 60, delta=0.5)


class _Fail(Exception):
    pass


def _fake_ctx(**kw):
    """A Ctx without a network: the fields the helpers under test read, and an `L` whose Fail is a plain exception."""
    import types
    c = types.SimpleNamespace(guard_stamps=False, series=[], threads=1, permille=CAP, hashrate=160.0, unban_pending=set(), net=None,
                              L=types.SimpleNamespace(Fail=_Fail), say=lambda m: None)
    c.__dict__.update(kw)
    return c


class _Net:
    n = 10
    nodes = [{"p2p": 28200 + 10 * i, "dir": ""} for i in range(10)]

    def pk(self, j):
        return f"pk{j}"


class Story1917ReviewPatches(unittest.TestCase):
    """The review of the owed-run findings (2026-12-11): the stamp guard has no gap and is never silently off, a partial record keeps its red, the block-range route
    fails leg A alone and puts the config back, the leg loop survives its own start and a leg without a verdict, a ban left behind fails the next leg by name, and
    the mining, split and heal paths are driven with fake consoles."""

    def setUp(self):
        import time as _t
        self.now = int(_t.time())

    # item 1 and 3: fit_batch -------------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_a_clock_stamped_parent_is_never_answered_by_a_stamp_the_node_refuses(self):
        now, ftl, margin = self.now, 540, P.CFG["stamp_margin_s"]
        for med in (now - ftl - 12, now - 1800, now - 86400):      # every parent at the clock is the guard's before E-stamps, whatever the median
            self.assertIsNotNone(P.stamp_room_lost(now - 10, now))
            self.assertEqual(P.fit_batch("spacing:30", now - 10, now, ftl, margin, 20, median=med, highest=now - 10), ("spacing:30", 17), med)
            self.assertFalse(P.plus_one_allowed(med, now - 10, ftl), "the answer before AIP-0001, which the node now refuses")

    def test_story_19_17_a_spacing_stamp_at_or_under_the_median_is_mined_as_median_plus_one(self):
        src = (P.REPO / "node" / "applications" / "agc_node" / "src" / "miner_stamp.rs").read_text()
        self.assertIn('stamp_for(StampMode::Spacing { secs: 0 }, &[1_000], 100_000, FTL, 11, 0).unwrap_err().contains("at or under the median")', src,
                      "the miner REFUSES a spacing stamp at or under the median (its own unit test); it does not clamp it")
        now, ftl, margin, g = self.now, 540, 30, self.now - 83 * 86400
        self.assertEqual(P.fit_batch("spacing:30", g, now, ftl, margin, 20, median=g + 30), ("median-plus-one", 1), "last + S equal to the median: refused by the miner")
        self.assertEqual(P.fit_batch("spacing:30", g, now, ftl, margin, 20, median=g + 100), ("median-plus-one", 1))
        self.assertEqual(P.fit_batch("spacing:30", g, now, ftl, margin, 20, median=g + 29), ("spacing:30", 20), "one second above the median: the miner takes it")
        self.assertEqual(P.fit_batch("spacing:30", g, now, ftl, margin, 20, median=g + 100, highest=g + 101 + ftl), ("median-plus-one", 1))
        self.assertEqual(P.fit_batch("spacing:30", g, now, ftl, margin, 20, median=g + 100, highest=g + 102 + ftl), ("template", 1), "median-plus-one would be refused")

    # item 2: the guard is never silently off -------------------------------------------------------------------------------------------------------------
    def test_story_19_17_the_guard_fails_by_name_on_an_answer_without_a_parent_stamp(self):
        c = _fake_ctx(guard_stamps=True)
        for p in ({"median_stamp": self.now - 86400}, {"parent_stamps": None}, {"parent_stamps": []}, {}):
            with self.assertRaises(_Fail) as e:
                P.check_stamp_room(c, p, "x")
            self.assertIn("stamp guard is on", str(e.exception))
        P.check_stamp_room(c, {"parent_stamps": [self.now - 86400] * 11}, "x")
        with self.assertRaises(_Fail) as e:      # one of eleven is enough, wherever it stands
            P.check_stamp_room(c, {"parent_stamps": [self.now - 86400] * 5 + [self.now] + [self.now - 86400] * 5}, "x")
        self.assertIn("lost before E-stamps", str(e.exception))
        P.check_stamp_room(_fake_ctx(), {}, "x")      # off: nothing read, nothing raised

    def test_story_19_17_the_guard_reads_every_nodes_row_at_the_label(self):
        from unittest import mock
        old = self.now - 86400
        c = _fake_ctx(guard_stamps=True, series=[{"label": "L", "node": i, "highest": old} for i in range(9)]
                      + [{"label": "L", "node": 9, "highest": self.now}])
        with mock.patch.object(P, "sample", return_value={"verdict": "green"}):
            with self.assertRaises(_Fail) as e:
                P.require_sample(c, list(range(10)), "L")
            self.assertIn("node 9", str(e.exception), "the last node's parent is at the clock; the first row alone would have passed")
            c.series = []
            with self.assertRaises(_Fail) as e:
                P.require_sample(c, list(range(10)), "L")
            self.assertIn("no row", str(e.exception))

    # item 8 (b): the guard's window ------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_the_guard_is_on_for_every_leg_before_e_stamps_and_off_after(self):
        i = P.LEG_ORDER.index("E-stamps")
        self.assertTrue(all(P.guard_on(n) for n in P.LEG_ORDER[:i]))
        self.assertEqual([n for n in P.LEG_ORDER if not P.guard_on(n)], ["E-stamps", "D", "A"])
        self.assertFalse(P.guard_on("final-sample"))

    # item 8 (a): mine_batch with a fake miner and probe ------------------------------------------------------------------------------------------------------
    def test_story_19_17_mine_batch_stamps_under_the_median_as_median_plus_one_and_stops_at_a_clock_stamped_parent(self):
        from unittest import mock
        import types
        calls, back = [], self.now - 83 * 86400
        state = {"parents": [back + 200] * 10 + [back]}

        def probe(c, i):
            return {"target_difficulty": 4, "height": 300 + len(calls), "future_time_limit": 540, "median_stamp": P.median_of(state["parents"]), "median_count": 11,
                    "parent_stamps": list(state["parents"]), "template_stamp": self.now}

        def mine(net, node, n, pause_ms=0, extra=(), timeout=0):
            mode = extra[extra.index("--stamp") + 1]
            calls.append((n, mode))
            for _ in range(n):
                state["parents"] = state["parents"][1:] + [P.stamp_of(mode, state["parents"], self.now, 540, 11)]      # a stamp the node refuses raises here
            return [{"height": 300 + len(calls) + j, "hash": f"h{j}"} for j in range(n)]
        c = _fake_ctx(guard_stamps=True)
        c.all, c.L = [0], types.SimpleNamespace(Fail=_Fail, mine=mine, require_single_tip=lambda *a, **k: None)
        with mock.patch.object(P, "probe", probe):
            rows = P.mine_batch(c, 0, 20, "spacing:30")
        self.assertEqual(calls, [(1, "median-plus-one"), (19, "spacing:30")], "ONE block at median-plus-one first, then the spacing batch")
        self.assertEqual(len(rows), 20)
        # level_out: nothing after spacing:30; one window at the target time after spacing:120, and median-plus-one is then taken
        with mock.patch.object(P, "probe", probe), mock.patch.object(P, "require_sample", lambda *a, **k: {}):
            self.assertEqual(P.level_out(c, "x"), 0)
            P.mine_batch(c, 0, 20, "spacing:120")
            with self.assertRaises(ValueError):
                P.mine_batch(c, 0, 1, "median-plus-one")
            calls.clear()
            self.assertEqual(P.level_out(c, "x"), 11)
            self.assertEqual(calls, [(11, "spacing:60")])
            P.mine_batch(c, 0, 1, "median-plus-one")
        # the guard raises from mine_batch when a parent is at the clock, and when no parent stamp is named
        n = len(calls)
        with mock.patch.object(P, "probe", lambda c, i: {**probe(c, i), "parent_stamps": [back] * 10 + [self.now]}):
            with self.assertRaises(_Fail) as e:
                P.mine_batch(c, 0, 1, "spacing:30")
        self.assertIn("lost before E-stamps", str(e.exception))
        for gone in ("median_stamp", "parent_stamps"):
            with mock.patch.object(P, "probe", lambda c, i: {k: v for k, v in probe(c, i).items() if k != gone}):
                with self.assertRaises(_Fail):
                    P.mine_batch(c, 0, 1, "spacing:30")
        self.assertEqual(len(calls), n, "nothing was mined")

    def test_story_19_17_the_first_warm_up_is_skipped_at_the_target_and_run_below_it(self):
        from unittest import mock
        import types
        targets, mined = [1, 2, 4, 300], []
        c = _fake_ctx(net=types.SimpleNamespace(miners=[3]), all=list(range(10)))
        with mock.patch.object(P, "target_of", lambda c, i, label: targets.pop(0)), \
                mock.patch.object(P, "mine_steered", lambda c, node, n, mode_of, nodes, label: mined.append((node, n, mode_of(1)))):
            rec = {}
            self.assertEqual(P.first_warm_up(c, rec, "B"), 4)
            self.assertEqual((rec["warmup_batches"], rec["target_before"], mined), (2, 4, [(3, 40, "spacing:30")] * 2))
            self.assertEqual(P.first_warm_up(c, rec, "A"), 300, "leg A after the other legs: nothing is mined")
            self.assertEqual((rec["warmup_batches"], len(mined)), (0, 2))

    # item 8 (c): split and heal with a fake console ---------------------------------------------------------------------------------------------------------
    def test_story_19_17_split_bans_for_the_legs_duration_and_dials_the_address_before_the_peer(self):
        from unittest import mock
        import types
        sent = []
        a, b = [0, 1, 2, 3, 4], [5, 6, 7, 8, 9]

        def conns(net, i):
            side = a if i in a else b
            return [{"pk": "x", "dir": "out", "peer": side[0] if i != side[0] else side[1]}]
        c = _fake_ctx(net=_Net())
        c.L = types.SimpleNamespace(Fail=_Fail, A=types.SimpleNamespace(node_cmds=lambda net, i, cmds: sent.append((i, list(cmds))) or "", connections=conns))
        with mock.patch.object(AT, "wait_no_cross", lambda net, x, y: 0.0):
            out = P.split(c, a, b)
        bans = [x for _, cmds in sent for x in cmds if x.startswith("ban-peer")]
        self.assertEqual(len(bans), 50, "each node bans every node across the cut")
        self.assertTrue(all(x.split()[-1] == str(P.CFG["ban_s"]) for x in bans), "every ban carries the legs' own duration")
        self.assertEqual(out["ban_s"], P.CFG["ban_s"])
        dials = [cmds for _, cmds in sent if any(x.startswith("dial-peer") for x in cmds)]
        self.assertEqual(len(dials), 8, "four spokes a half")
        for cmds in dials:
            self.assertEqual(len(cmds), 2)
            self.assertTrue(cmds[0].startswith("add-peer ") and cmds[1].startswith("dial-peer "), cmds)
            self.assertEqual(cmds[0].split()[1], cmds[1].split()[1], "the address added is the peer dialled")
            self.assertRegex(cmds[0], r"^add-peer pk\d /ip4/127\.0\.0\.1/tcp/\d+$")

    def test_story_19_17_heal_lifts_the_bans_and_dials_across_by_address(self):
        from unittest import mock
        import types
        sent, unbanned, tick = [], [], {"t": 0.0}

        def mono():
            tick["t"] += 10.0
            return tick["t"]
        answers = iter([(False, {}, 5)] * 10 + [(True, {0: {"hash": "h"}}, 1)])
        c = _fake_ctx(net=_Net())
        c.L = types.SimpleNamespace(Fail=_Fail, wait_single_tip=lambda net, **kw: next(answers), fmt=str,
                                    A=types.SimpleNamespace(node_cmds=lambda net, i, cmds: sent.append((i, list(cmds)))))
        with mock.patch.object(AT, "unban_all", lambda net, nodes: unbanned.extend(nodes)), \
                mock.patch.object(P, "time", types.SimpleNamespace(monotonic=mono, sleep=lambda s: None, time=lambda: self.now)):
            out = P.heal(c, list(range(10)), "h", "x")
        self.assertEqual(unbanned, list(range(10)))
        self.assertTrue(out["dialled"])
        for _, cmds in sent:
            self.assertEqual([x.split()[0] for x in cmds], ["add-peer", "dial-peer"] * 2)

    # item 7: a ban left behind ------------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_a_ban_not_lifted_is_retried_once_then_fails_the_next_leg_by_name(self):
        from unittest import mock
        import types
        tries = []

        def unban(net, nodes):
            tries.extend(nodes)
            if nodes == [3]:
                raise RuntimeError("console did not answer")
        c = _fake_ctx(net=_Net())
        with mock.patch.object(AT, "unban_all", unban), mock.patch.object(P, "time", types.SimpleNamespace(sleep=lambda s: None)):
            errs = P.unban_quietly(c, list(range(10)))
            self.assertEqual(tries.count(3), 2, "the failing node is tried once more")
            self.assertEqual(len(errs), 1)
            self.assertIn("node 3", errs[0])
            self.assertEqual(c.unban_pending, {3})
            with self.assertRaises(_Fail) as e:
                P.require_unbanned(c)
            self.assertIn("[3]", str(e.exception))
        with mock.patch.object(AT, "unban_all", lambda net, nodes: None):
            P.require_unbanned(c)
        self.assertEqual(c.unban_pending, set(), "lifted at the next start: the leg goes on")

    # item 4: a partial record keeps its red -----------------------------------------------------------------------------------------------------------------
    def test_story_19_17_a_partial_record_with_a_red_leg_is_red_and_names_the_missing_legs(self):
        doc = {"partial": True, "why": "stopped", "pow_legs": {"legs": {"E-genesis": {"verdict": "green"}, "A": {"verdict": "red", "reasons": ["x"]},
                                                                         "B": {"verdict": "running"}}}}
        self.assertEqual(P.drive_verdict(-15, doc, None), "red", "a red already recorded is never hidden by the stop")
        s = P.partial_summary(doc, ["A", "B", "C", "D", "E"])
        self.assertIn("['A']", s)
        for leg in ("B", "E-reorg", "C", "E-stay", "E-stamps", "D"):
            self.assertIn(f"'{leg}'", s.split("no finished verdict:")[1])
        doc["pow_legs"]["legs"]["A"]["verdict"] = "green"
        self.assertEqual(P.drive_verdict(-15, doc, None), "invalid")
        self.assertIsNone(P.partial_summary({"verdict": "PASS"}, ["A"]))

    # item 5: the block-range route ----------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_the_route_is_added_to_the_config_up_sh_generates(self):
        import re
        up = (HERE / "up.sh").read_text()
        names = re.search(r"for f in (.*?); do", up, re.S).group(1).replace("\\\n", " ").split()
        self.assertIn("c_base_node_b_mining_allow_methods", names)
        presets = P.REPO / "node" / "common" / "config" / "presets"
        generated = "".join((presets / f"{n}.toml").read_text() + "\n" for n in names)      # make_config's own concatenation
        new, changed = P.with_block_range_allowed(generated)
        self.assertTrue(changed)
        lo, hi = P.allow_list_block(new)
        self.assertIn('"get_agc_block_range"', new[lo:hi], "the entry lands inside the one list")
        self.assertEqual(P.with_block_range_allowed(new), (new, False))
        no_comma = generated.replace("grpc_server_allow_methods = [\n", 'grpc_server_allow_methods = [\n    "get_agc_block_range"\n', 1)
        self.assertEqual(P.with_block_range_allowed(no_comma)[1], False, "an entry with no trailing comma is already allowed")
        commented = generated.replace("grpc_server_allow_methods = [\n", 'grpc_server_allow_methods = [\n    #"get_agc_block_range",\n', 1)
        self.assertTrue(P.with_block_range_allowed(commented)[1], "a commented entry is not")
        elsewhere = generated + '\n# "get_agc_block_range",\n'
        self.assertTrue(P.with_block_range_allowed(elsewhere)[1], "a mention outside the list is not")
        with self.assertRaises(ValueError):
            P.with_block_range_allowed("grpc_server_allow_methods = [\n  \"a\",\n")      # never closed

    def test_story_19_17_d_stamp_kinds_do_not_read_the_block_range_route(self):
        forge = (P.REPO / "node" / "applications" / "agc_node" / "examples" / "agc_pow_forge.rs").read_text()
        self.assertEqual(forge.count("get_agc_block_range("), 1, "one call, in pow_data_at (replayed-monero-work's previous block)")
        self.assertIn("get_agc_header_range", forge, "the stamp kinds read parents' headers, which the mining preset allows")

    def test_story_19_17_a_failed_config_write_puts_the_original_back_and_restarts(self):
        from unittest import mock
        import tempfile
        import types
        with tempfile.TemporaryDirectory() as d:
            cfgdir = Path(d) / "localnet" / "config"
            cfgdir.mkdir(parents=True)
            preset = (P.REPO / "node" / "common" / "config" / "presets" / "c_base_node_b_mining_allow_methods.toml").read_text()
            (cfgdir / "config.toml").write_text(preset)
            net = _Net()
            net.nodes = [{"p2p": 1, "dir": d}]
            starts = []

            def start(net, i, env=None):
                starts.append((cfgdir / "config.toml").read_text())
                if len(starts) == 1:
                    raise RuntimeError("did not start")
            c = _fake_ctx(net=net)
            c.L = types.SimpleNamespace(Fail=_Fail, A=types.SimpleNamespace(start_node=start))
            with mock.patch.object(AT, "stop_node", lambda net, i: {}), mock.patch.object(AT, "wait_node_tip", lambda *a: 1.0):
                with self.assertRaises(_Fail) as e:
                    P.allow_block_range(c, 0, "h")
            self.assertIn("did not start", str(e.exception))
            self.assertIn("'restored_config': True", str(e.exception))
            self.assertEqual((cfgdir / "config.toml").read_text(), preset, "the original config is back")
            self.assertEqual(len(starts), 2, "and the node started again on it")
            self.assertEqual(starts[1], preset)

    def test_dw_2362_the_console_is_typed_into_only_after_its_status_line(self):
        import tempfile
        import types
        from unittest import mock
        with tempfile.TemporaryDirectory() as d:
            cfgdir = Path(d) / "localnet" / "config"
            cfgdir.mkdir(parents=True)
            preset = (P.REPO / "node" / "common" / "config" / "presets" / "c_base_node_b_mining_allow_methods.toml").read_text()
            (cfgdir / "config.toml").write_text(preset)
            net = _Net()
            net.nodes = [{"p2p": 1, "dir": d}]
            c = _fake_ctx(net=net)
            typed = []
            c.L = types.SimpleNamespace(Fail=_Fail, A=types.SimpleNamespace(start_node=lambda *a, **k: None, connections=lambda *a: typed.append(1) or [1]))
            with mock.patch.object(AT, "stop_node", lambda net, i: {}), mock.patch.object(AT, "wait_node_tip", lambda *a: 1.0), \
                    mock.patch.object(AT, "wait_first_answer", lambda *a, **k: None):
                with self.assertRaises(_Fail) as e:
                    P.allow_block_range(c, 0, "h")
            self.assertIn("never showed its status line", str(e.exception))
            self.assertEqual(typed, [], "nothing was asked of a console that is not up")

    def test_story_19_17_a_failed_route_makes_leg_a_invalid_and_the_other_legs_run(self):
        src = (HERE / "pow_legs.py").read_text()
        self.assertIn('(block_range_error if name == "A" else None)', src)
        parts = {}
        why = "get_agc_block_range could not be allowed on node 0"
        P.run_legs(("A", "B"), ["A", "B"], {"A": lambda r: self.fail("leg A must not run"), "B": lambda r: r.update(verdict="green", reasons=[])}, parts,
                   lambda m: None, lambda after: None, skip=lambda n: why if n == "A" else None)
        self.assertEqual(parts["A"]["verdict"], "not run")
        self.assertEqual(parts["A"]["reasons"], [why])
        self.assertEqual(parts["B"]["verdict"], "green")
        self.assertIn('res["block_range_allowed"] = {"error": block_range_error}', src)

    # item 6: the leg loop -------------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_a_failing_start_and_a_leg_without_a_verdict_are_that_legs_invalid(self):
        parts, written = {}, []

        def begin(name):
            if name == "A":
                raise RuntimeError("bans not lifted")
        u = P.run_legs(("A", "B", "C"), ["A", "B", "C"], {"A": lambda r: self.fail("not after a failed start"), "B": lambda r: None,
                                                          "C": lambda r: r.update(verdict="green", reasons=list(r["reasons"]) + ["its own"])},
                       parts, lambda m: None, written.append, begin=begin, after_failure=lambda rec: True)
        self.assertIsNone(u)
        self.assertEqual(parts["A"]["verdict"], "invalid")
        self.assertIn("RuntimeError: bans not lifted", parts["A"]["reasons"][0])
        self.assertEqual(parts["B"], {"verdict": "invalid", "reasons": ["the leg set no verdict"], "seconds": parts["B"]["seconds"]})
        self.assertEqual(parts["C"]["reasons"], ["its own"], "the placeholder is dropped when the leg sets its own verdict")

    def test_story_19_17_a_progress_record_that_cannot_be_serialised_leaves_no_temporary_file(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            class Bad:
                def __str__(self):
                    raise ValueError("not serialisable")
            with self.assertRaises(ValueError):
                P.write_progress(Path(d) / P.PROGRESS_FILE, {"x": Bad()})
            self.assertEqual(list(Path(d).iterdir()), [])
        src = (HERE / "pow_legs.py").read_text()
        self.assertIn("except (OSError, TypeError, ValueError) as e:      # a record that cannot be written", src, "the run's writer warns and goes on")

    # item 9: the clock schedule is the source's ---------------------------------------------------------------------------------------------------------
    def test_story_19_17_only_the_legs_in_leg_clock_blocks_stamp_at_the_clock(self):
        import re
        allowed = {f"leg_{n.replace('-', '_')}" for n in P.LEG_CLOCK_BLOCKS}
        self.assertEqual(allowed, {"leg_A", "leg_E_stamps", "leg_D"})
        tree = ast.parse((HERE / "pow_legs.py").read_text())
        found = {}
        for f in tree.body:
            if not (isinstance(f, ast.FunctionDef) and f.name.startswith("leg_") and f.name != "leg_arithmetic"):
                continue
            for n in ast.walk(f):
                if isinstance(n, ast.Call) and getattr(n.func, "id", None) == "forge" and len(n.args) > 1 and isinstance(n.args[1], ast.Constant) \
                        and n.args[1].value == "honest":
                    found.setdefault(f.name, set()).add("--kind honest")
                if isinstance(n, ast.Constant) and isinstance(n.value, str) and (re.fullmatch(r"limit(:\d*)?", n.value) or n.value == "template"):
                    found.setdefault(f.name, set()).add(n.value)
        self.assertTrue(found, "the scan sees the clock-stamping legs")
        self.assertLessEqual(set(found), allowed, f"a leg stamps at the clock and is not in LEG_CLOCK_BLOCKS: {found}")
        self.assertIn("--kind honest", found.get("leg_A", set()))

    # item 10, 11, 13: the plan --------------------------------------------------------------------------------------------------------------------------
    def test_story_19_17_the_slow_legs_read_the_plans_own_figures_and_the_hashrate_says_where_it_came_from(self):
        p = P.plan(hashrate=P.CFG["hashrate_default_hs"])
        self.assertEqual(list(p)[:2], ["leg", "story"])
        self.assertIn("MEASURED", p["hashrate_source"])
        legs = {x["leg"]: x for x in p["legs"]}
        slow = P.slow_legs(p["legs"], 1.0)      # a total of one minute: every leg is slow, so every explanation is drawn
        c = next(x for x in slow if x.startswith("C:"))
        self.assertIn(f"{legs['C']['blocks']:,} blocks", c)
        self.assertIn(f"{legs['C']['halves'][0]:,} and {legs['C']['halves'][1]:,}", c)
        self.assertEqual(sum(legs["C"]["halves"]) + legs["C"]["warm_blocks"], legs["C"]["blocks"])
        e = next(x for x in slow if x.startswith("E-reorg:"))
        self.assertIn(f"{legs['E-reorg']['blocks']:,} blocks", e)
        self.assertIn(" and ".join(str(d) for d in legs["E-reorg"]["depths"]), e)
        self.assertNotIn("3,100", c)
        self.assertNotIn("1,420 blocks", e)
        doc = (P.REPO / "docs" / "operations" / "private-testnet.md").read_text()
        self.assertNotIn("3,100 blocks", doc)
        self.assertIn(f"{legs['C']['blocks']:,} blocks", doc)


if __name__ == "__main__":
    unittest.main()
