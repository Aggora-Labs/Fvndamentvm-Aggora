"""Story 18.18 (D-828): the planner and the pure judges of `list_activation_e2e.py`. OWED in the no-test window (written, never run). Starts nothing."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import list_activation_e2e as LA  # noqa: E402
import restart_poison_legs as RP  # noqa: E402

H = LA.CFG["H"]


def hdr(version=0, height=1, prev="aa", body="bb" * 32, note="cc" * 32):
    b = bytearray(LA.HEADER_MIN + 8)
    b[0:2] = version.to_bytes(2, "little")
    b[2:10] = height.to_bytes(8, "little")
    b[10:42] = bytes.fromhex((prev * 32)[:64])
    b[50:82] = bytes.fromhex(note)
    b[82:114] = bytes.fromhex(body)
    return bytes(b)


def reading(height, version=None, hsh=None, body="bb" * 32, linked=True):
    return {"hash": hsh or f"h{height}", "version": LA.expected_version(height, H) if version is None else version, "height": height, "body_root": body, "linked": linked}


def grid(nodes, heights, **kw):
    return {n: {h: reading(h, **kw) for h in heights} for n in nodes}


NODES = list(range(10))
CHECKED = LA.schedule()["checked"]


class Story1818Plan(unittest.TestCase):
    def test_story_18_18_the_plan_has_no_problem(self):
        self.assertEqual(LA.plan_problems(LA.plan()), [])

    def test_story_18_18_the_schedule_puts_the_first_half_across_h_and_the_second_below_it(self):
        s = LA.schedule()
        self.assertGreaterEqual(s["a_tip"], H + 1)
        self.assertEqual(s["b_tip"], H - 1)
        self.assertEqual(s["late_kill_at"], H - 1)
        self.assertEqual(s["restart_when_tip_at_least"], H + 1)
        self.assertEqual(s["checked"], list(range(H - 2, H + 3)))
        self.assertLess(s["early_kill_at"], s["partition_at"])
        self.assertLess(s["partition_at"], H)

    def test_story_18_18_a_bad_schedule_is_a_problem(self):
        saved = dict(LA.CFG)
        try:
            LA.CFG["b_mines"] = 9      # the second half would reach H
            self.assertTrue(any("second" in p for p in LA.plan_problems(LA.plan())))
            LA.CFG.update(saved)
            LA.CFG["a_mines"] = 3      # the first half would not reach H
            self.assertTrue(LA.plan_problems(LA.plan()))
            LA.CFG.update(saved)
            LA.CFG["H"] = 5
            self.assertTrue(any("version-0" in p for p in LA.plan_problems(LA.plan())))
        finally:
            LA.CFG.clear()
            LA.CFG.update(saved)

    def test_story_18_18_the_ports_follow_lib_sh_and_clash_with_no_other_family_but_the_shared_plan(self):
        ports = set(LA.PORTS)
        self.assertEqual(len(ports), len(LA.PORTS))
        for fam in ("loopback", "addr"):
            self.assertFalse(ports & set(RP.FAMILIES[fam]["ports"]), fam)
        self.assertEqual(ports & set(RP.FAMILIES["eclipse"]["ports"]), {28100, 28101, 28102} | {p for i in range(10) for p in (28200 + 10 * i, 28201 + 10 * i, 28202 + 10 * i)})
        self.assertLessEqual(LA.MEMORY_MB, 8000)

    def test_story_18_18_the_run_is_armed_through_up_sh_and_the_feature(self):
        p = LA.plan()
        self.assertEqual(p["up_environment"]["AGC_LOCALNET_LIST7_HEIGHT"], str(H))
        self.assertIn("test-list7", p["up_environment"]["AGC_CARGO_FLAGS"])
        up = (Path(__file__).resolve().parent / "up.sh").read_text()
        self.assertIn("AGC_LOCALNET_LIST7_HEIGHT", up)
        self.assertIn("TEST_LIST7_MARKER", up)

    def test_story_18_18_the_leg_ends_on_the_liveness_checks(self):
        import liveness as LV
        self.assertIn(LA.LEG, LV.LEG_SKIPS)
        self.assertEqual(sorted(LV.plan_for(LA.LEG)), ["L2", "L3"])
        src = (Path(__file__).resolve().parent / "agc_live.py").read_text()
        self.assertIn('@ends_on_liveness("list-activation")', src)


class Story1818Victims(unittest.TestCase):
    def test_story_18_18_the_victims_are_non_miners_one_in_each_half(self):
        e, l = LA.pick_victims(10, [1, 3, 6, 8])
        self.assertEqual((e, l), (4, 9))
        self.assertNotIn(e, [1, 3, 6, 8])
        self.assertLess(e, 5)
        self.assertGreaterEqual(l, 5)

    def test_story_18_18_a_half_of_miners_has_no_victim(self):
        with self.assertRaises(ValueError):
            LA.pick_victims(10, [0, 1, 2, 3, 4, 7])


class Story1818Judges(unittest.TestCase):
    def test_story_18_18_the_header_fields_are_read_at_their_offsets_whole_or_pruned(self):
        d = hdr(version=1, height=40, prev="ab", body="de" * 32)
        r = LA.parse_header(d)
        self.assertEqual((r["version"], r["height"], r["body_root"]), (1, 40, "de" * 32))
        self.assertEqual(LA.parse_header(b"\x00" * 8 + d, pruned=True), r)
        with self.assertRaises(ValueError):
            LA.parse_header(b"\x00" * 50)

    def test_story_18_18_a_block_is_linked_only_to_the_hash_below_it(self):
        self.assertTrue(LA.linked({"prev_hash": "x"}, "x"))
        self.assertFalse(LA.linked({"prev_hash": "x"}, "y"))
        self.assertFalse(LA.linked({"prev_hash": "x"}, None))

    def test_story_18_18_ten_nodes_in_agreement_across_h_pass(self):
        self.assertEqual(LA.judge_heights(grid(NODES, CHECKED), H, CHECKED, NODES), ("pass", []))

    def test_story_18_18_one_node_with_another_hash_or_root_fails(self):
        g = grid(NODES, CHECKED)
        g[7][H] = reading(H, hsh="other")
        self.assertEqual(LA.judge_heights(g, H, CHECKED, NODES)[0], "fail")
        g = grid(NODES, CHECKED)
        g[2][H + 1] = reading(H + 1, body="11" * 32)
        why = LA.judge_heights(g, H, CHECKED, NODES)[1]
        self.assertTrue(any("body_root" in w for w in why))

    def test_story_18_18_the_version_must_be_zero_below_h_and_one_from_it_on_every_node(self):
        g = grid(NODES, CHECKED)
        g[0][H] = reading(H, version=0)      # still on the six-list set at H
        g[1][H - 1] = reading(H - 1, version=1)      # on the seven-list set early
        why = LA.judge_heights(g, H, CHECKED, NODES)[1]
        self.assertEqual(sum("schedule gives" in w for w in why), 2, why)
        every = grid(NODES, CHECKED, version=0)      # nobody activated: the hook never fired
        self.assertEqual(LA.judge_heights(every, H, CHECKED, NODES)[0], "fail")

    def test_story_18_18_a_missing_unlinked_or_empty_reading_fails_by_name(self):
        g = grid(NODES, CHECKED)
        del g[4][H]
        self.assertTrue(any("no reading" in w for w in LA.judge_heights(g, H, CHECKED, NODES)[1]))
        g = grid(NODES, CHECKED)
        g[4][H] = reading(H, linked=False)
        self.assertTrue(any("not linked" in w for w in LA.judge_heights(g, H, CHECKED, NODES)[1]))
        g = grid(NODES, CHECKED, body="00" * 32)
        self.assertTrue(any("empty body_root" in w for w in LA.judge_heights(g, H, CHECKED, NODES)[1]))

    def test_story_18_18_a_partition_passes_when_each_half_agrees_and_they_differ_above_the_fork(self):
        s = LA.schedule()
        fork = s["partition_at"]
        a, b = [0, 1, 2, 3], [5, 6, 7, 8, 9]
        ah = [h for h in CHECKED if h <= s["a_tip"]]
        bh = [h for h in CHECKED if h <= s["b_tip"]]
        ra = {n: {h: reading(h, hsh=f"A{h}") for h in ah + [fork + 1]} for n in a}
        rb = {n: {h: reading(h, hsh=f"B{h}") for h in bh + [fork + 1]} for n in b}
        self.assertEqual(LA.judge_partition(ra, rb, H, fork, a, b, ah, bh), ("pass", []))
        same = {n: {h: reading(h, hsh=f"A{h}") for h in bh + [fork + 1]} for n in b}
        self.assertTrue(any("did not diverge" in w for w in LA.judge_partition(ra, same, H, fork, a, b, ah, bh)[1]))
        ra[2][H] = reading(H, hsh="odd")
        self.assertEqual(LA.judge_partition(ra, rb, H, fork, a, b, ah, bh)[0], "fail")

    def test_story_18_18_the_verdict_needs_every_part_judged_and_passing(self):
        ok = ("pass", [])
        self.assertEqual(LA.verdict({"partition": ok, "after_heal": ok, "restarts": ok}), ("pass", []))
        self.assertEqual(LA.verdict({"partition": ok, "after_heal": ok})[0], "fail")
        self.assertEqual(LA.verdict({"partition": ok, "after_heal": ("fail", ["x"]), "restarts": ok})[0], "fail")


if __name__ == "__main__":
    unittest.main()
