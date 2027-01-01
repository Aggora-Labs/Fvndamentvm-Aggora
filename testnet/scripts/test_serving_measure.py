#!/usr/bin/env python3
"""The two MEASURING legs of `serving_attacks.py` (strangers-wait and item-flood), without docker: the pure parts that turn raw readings into numbers and into
the word `measured` or `invalid`.

  python3 testnet/scripts/test_serving_measure.py
"""
from __future__ import annotations

import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import serving_attacks as S  # noqa: E402


class Networks(unittest.TestCase):
    def test_k_networks_come_from_the_pool_in_order(self):
        self.assertEqual(S.measure_networks(0), [])
        self.assertEqual(S.measure_networks(4), [240, 243, 245, 246])
        self.assertEqual(S.measure_networks(6), [240, 243, 245, 246, 247, 241])

    def test_more_networks_than_the_pool_is_refused(self):
        with self.assertRaises(S.AN.Fail):
            S.measure_networks(len(S.MEASURE_POOL) + 1)

    def test_the_attackers_of_a_wait_reading_stay_out_of_the_honest_and_target_nets(self):
        # 242 (honest) and 244 (target) must never carry an attacker, for any K the leg uses
        m = S.measure("strangers-wait")
        for k in m["ks"]:
            if not k:
                continue
            v = S.wait_variant(k, m)
            nets = {S.network_of(ip) for ip in v["sources"]}
            self.assertNotIn("10.242.0.0/16", nets)
            self.assertNotIn("10.244.0.0/16", nets)
            self.assertEqual(len({S.network_of(ip) for ip in v["sources"]}), k, f"K={k}: one /16 per network")


class WaitStats(unittest.TestCase):
    def test_min_median_max_over_served_readings(self):
        s = S.wait_stats([30.0, 10.0, 20.0], cap=900)
        self.assertEqual((s["min_s"], s["median_s"], s["max_s"]), (10.0, 20.0, 30.0))
        self.assertEqual((s["readings"], s["served"], s["not_served"]), (3, 3, 0))

    def test_a_reading_that_did_not_arrive_is_not_served_and_sorts_as_the_cap(self):
        s = S.wait_stats([10.0, None, 30.0], cap=900)
        self.assertEqual(s["not_served"], 1)
        self.assertEqual(s["min_s"], 10.0)
        self.assertEqual(s["max_s"], 900)          # a None reading makes the maximum the cap
        self.assertEqual(s["median_s"], 30.0)      # of [10, 30, 900]

    def test_even_count_takes_the_mean_of_the_middle_two(self):
        self.assertEqual(S.wait_stats([10.0, 20.0], cap=900)["median_s"], 15.0)

    def test_no_readings(self):
        s = S.wait_stats([], cap=900)
        self.assertEqual((s["readings"], s["min_s"], s["median_s"]), (0, None, None))


HELD_FLOOD = {
    "armed": True,
    "attackers": [{"ip": "10.240.9.10", "offered": 50, "buckets": {"refused": 20, "busy_item_budget": 25, "busy_bad_signature_range": 5}},
                  {"ip": "10.243.9.10", "offered": 40, "buckets": {"refused": 10, "busy_item_budget": 30}}],
    "honest": [{"ip": "10.242.9.10", "role": "honest_stranger", "offered": 9, "accepted": 2, "first_accept_s": 41.0},
               {"ip": "10.247.9.10", "role": "honest_with_credit", "offered": 9, "accepted": 9, "first_accept_s": 1.0}],
}


class Flood(unittest.TestCase):
    def test_summary_totals_the_buckets_and_the_honest_acceptances(self):
        s = S.flood_summary(HELD_FLOOD)
        self.assertEqual(s["attacker_addresses"], 2)
        self.assertEqual(s["attacker_offered"], 90)
        self.assertEqual(s["attacker_buckets"], {"refused": 30, "busy_item_budget": 55, "busy_bad_signature_range": 5})
        self.assertEqual(s["honest_accepted"], 11)

    def test_a_flood_that_was_checked_and_refused_or_spent_a_budget_held(self):
        self.assertEqual(S.flood_held(HELD_FLOOD), [])
        self.assertEqual(S.measure_word(S.flood_held(HELD_FLOOD)), "measured")

    def test_an_accepted_broken_item_makes_the_flood_invalid(self):
        bad = {**HELD_FLOOD, "attackers": [{"ip": "10.240.9.10", "offered": 1, "buckets": {"accepted": 1}}]}
        held = S.flood_held(bad)
        self.assertTrue(any("ACCEPTED" in w for w in held))
        self.assertEqual(S.measure_word(held), "invalid")

    def test_a_flood_nobody_answered_is_invalid(self):
        silent = {**HELD_FLOOD, "attackers": [{"ip": "10.240.9.10", "offered": 5, "buckets": {"error": 5}}]}
        self.assertTrue(S.flood_held(silent))

    def test_a_flood_that_did_not_arm_is_invalid(self):
        self.assertTrue(S.flood_held({"armed": False, "why": "no session"}))


class Wires(unittest.TestCase):
    def test_breaking_an_award_flips_one_byte_inside_the_slh_half_and_keeps_the_length(self):
        wire = "ab" * 9000      # a plausible award: longer than one hybrid signature
        broken = S.broken_award(wire)
        self.assertEqual(len(broken), len(wire))
        a, b = bytes.fromhex(wire), bytes.fromhex(broken)
        differ = [i for i in range(len(a)) if a[i] != b[i]]
        self.assertEqual(len(differ), 1)
        at = len(a) - S.SIG
        self.assertGreater(differ[0], at + S.ED, "the flipped byte is past the Ed25519 half")
        self.assertLess(differ[0], len(a), "and inside the wire")

    def test_an_award_shorter_than_a_signature_is_refused(self):
        with self.assertRaises(S.AN.Fail):
            S.broken_award("ab" * 10)


if __name__ == "__main__":
    unittest.main(verbosity=2)
