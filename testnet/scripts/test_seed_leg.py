"""Story 20.27a (D-834): the pure verdict of `seed_leg.py`, under the room's criterion (Jean, 2026-12-07)."""
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import seed_leg as SL  # noqa: E402


def seen(ever=10, at_once=2, synced=100.0, asked=True):
    return {"honest_dialled_max": at_once, "honest_dialled_ever": [f"10.0.0.{i}" for i in range(ever)], "synced_after_s": synced,
            "hostile_asked": {"h0": asked}}


class Story2027aVerdict(unittest.TestCase):
    def test_story_20_27a_main_is_green_on_tip_and_eight_distinct_honest_nodes(self):
        self.assertEqual(SL.case_verdict("main", seen(ever=10), 8, seen())[0], "green")
        self.assertEqual(SL.case_verdict("main", seen(ever=8), 8, seen())[0], "green")

    def test_story_20_27a_main_is_red_below_eight_or_without_the_tip(self):
        self.assertEqual(SL.case_verdict("main", seen(ever=7), 8, seen())[0], "red")
        self.assertEqual(SL.case_verdict("main", seen(synced=None), 8, seen())[0], "red")

    def test_story_20_27a_the_links_held_at_once_are_not_judged(self):
        # 2 at once against a baseline of 3 was run 2's red; under the ruling it is green (the negative control is the two tests above)
        self.assertEqual(SL.case_verdict("main", seen(at_once=2), 8, seen(at_once=3))[0], "green")
        self.assertEqual(SL.case_verdict("main", seen(at_once=0), 8, seen(at_once=3))[0], "green")

    def test_story_20_27a_the_control_is_green_only_when_the_tip_is_not_reached(self):
        self.assertEqual(SL.case_verdict("control", seen(ever=0, at_once=0, synced=None), 8)[0], "green")
        self.assertEqual(SL.case_verdict("control", seen(ever=0, at_once=0, synced=50.0), 8)[0], "red")

    def test_story_20_27a_a_hostile_seed_never_asked_makes_the_case_invalid(self):
        self.assertEqual(SL.case_verdict("main", seen(asked=False), 8, seen())[0], "invalid")


if __name__ == "__main__":
    unittest.main()
