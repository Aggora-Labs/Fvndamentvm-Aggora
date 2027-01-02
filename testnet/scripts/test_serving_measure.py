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


N = S.node_numbers()


def held_tool(nets, lo, hold, count):
    """A tool report, in the words the tool uses for a tip flood, whose turns cover `nets` networks, one every `hold` s from `lo`."""
    return {"armed": True, "armed_at_s": 0.0, "junk_holds": [],
            "turns": [{"id": j, "ip": f"10.{nets[j % len(nets)]}.9.10", "at_s": lo + j * hold} for j in range(count)]}


def reading(delivered, connected_at=3.0, watched=900.0, directions=("Inbound",), error=None, tool=None):
    obs = {"honest": {"delivered_s": delivered, "connected_at_s": connected_at, "connected_after_s": 1.0, "watched_s": watched,
                      "directions": list(directions)}, "tool": tool or {}}
    if error:
        obs["error"] = error
    return obs


class WaitReadingInvalid(unittest.TestCase):       # coordinator's point 1
    def test_a_served_inbound_reading_with_the_gate_held_is_valid(self):
        tool = held_tool([240, 243, 245, 246], 3.0, 15.0, 20)
        r = S.wait_reading(reading(120.0, tool=tool), k=4, n=N)
        self.assertTrue(r["valid"], r["why_invalid"])
        self.assertTrue(r["served"])

    def test_an_errored_reading_is_invalid(self):
        r = S.wait_reading(reading(None, error="Fail: docker fell over"), k=4, n=N)
        self.assertFalse(r["valid"])
        self.assertTrue(any("errored" in w for w in r["why_invalid"]))

    def test_a_peer_that_never_connected_is_invalid(self):
        r = S.wait_reading({"honest": {"delivered_s": None, "connected_at_s": None, "directions": []}, "tool": {}}, k=1, n=N)
        self.assertFalse(r["valid"])
        self.assertTrue(any("never connected" in w for w in r["why_invalid"]))

    def test_a_peer_the_target_dialled_is_not_an_inbound_stranger(self):
        r = S.wait_reading(reading(10.0, directions=("Outbound",), tool=held_tool([240], 3.0, 15.0, 20)), k=1, n=N)
        self.assertFalse(r["valid"])
        self.assertTrue(any("inbound" in w for w in r["why_invalid"]))

    def test_invalid_readings_are_out_of_the_statistics_and_counted_beside(self):
        good = S.wait_reading(reading(120.0, tool=held_tool([240, 243, 245, 246], 3.0, 15.0, 20)), k=4, n=N)
        bad = S.wait_reading(reading(5.0, error="boom"), k=4, n=N)
        block = S.wait_block([good, bad], k=4, cap=900)
        self.assertEqual(block["invalid"], 1)
        self.assertEqual(block["stats"]["readings"], 1)      # only the valid one
        self.assertEqual(block["stats"]["min_s"], 120.0)


class WaitAttackHeld(unittest.TestCase):           # coordinator's point 2
    def test_merged_span_unions_overlapping_intervals(self):
        self.assertEqual(S.merged_span([(0, 10), (5, 20), (25, 30)], 0, 40), 25.0)

    def recorded(self, **more):
        """What the tool wrote on 1 January 2027, one network: armed 65.8 s after its own start, a turn a minute, no hold times."""
        tool = {"armed": True, "armed_at_s": 65.783, "junk_holds": [], **more,
                "turns": [{"id": i, "ip": f"10.240.9.{10 + i}", "at_s": at} for i, at in enumerate((3.761, 65.762, 125.762, 187.762))]}
        return reading(17.0, connected_at=0.0, tool=tool)

    def test_the_recorded_report_of_the_tool_is_read_as_an_attack_that_held(self):
        r = S.wait_reading(self.recorded(), k=1, n=N)
        self.assertTrue(r["valid"], r["why_invalid"])
        self.assertEqual((r["attack"]["turns"], r["attack"]["turn_len_s"]["max"]), (1, N["ZERO_WORK_LIMIT"]))

    def test_the_two_clocks_are_brought_together(self):
        r = S.wait_reading(self.recorded(armed_at_s=90.0), k=1, n=N)      # the wait then falls between two turns
        self.assertFalse(r["valid"])
        self.assertTrue(any("stood free" in w for w in r["why_invalid"]))

    def test_fewer_than_k_networks_had_a_turn_is_invalid(self):
        tool = held_tool([240, 243], 3.0, 15.0, 20)      # only 2 networks, but K = 4
        r = S.wait_reading(reading(120.0, tool=tool), k=4, n=N)
        self.assertFalse(r["valid"])
        self.assertTrue(any("of 4 networks" in w for w in r["why_invalid"]))

    def test_a_gate_that_stood_free_too_long_is_invalid(self):
        tool = held_tool([240, 243, 245, 246], 3.0, 2.0, 4)      # four short turns, then a long free gate over a 120 s wait
        r = S.wait_reading(reading(120.0, tool=tool), k=4, n=N)
        self.assertFalse(r["valid"])
        self.assertTrue(any("stood free" in w for w in r["why_invalid"]))

    def test_the_record_says_whether_turns_ran_as_long_as_allowed(self):
        short = S.wait_attack(held_tool([240], 0.0, 1.0, 5), 0.0, 3.5, N)      # the last turn has no end in the report: outside
        self.assertFalse(short["as_long_as_allowed"])
        longer = S.wait_attack(held_tool([240], 0.0, N["ZERO_WORK_LIMIT"], 5), 0.0, 5 * N["ZERO_WORK_LIMIT"], N)
        self.assertTrue(longer["as_long_as_allowed"])


class FloodMeasurement(unittest.TestCase):         # coordinator's point 5
    def test_a_run_that_errored_is_not_a_measurement(self):
        self.assertTrue(S.flood_held_for({"error": "Fail: boom"}, k=4))

    def test_a_target_that_stopped_is_not_a_measurement(self):
        self.assertTrue(S.flood_held_for({"tool": HELD_FLOOD, "target_stopped": True}, k=4))

    def test_a_held_flood_with_no_error_is_a_measurement(self):
        self.assertEqual(S.flood_held_for({"tool": HELD_FLOOD}, k=4), [])
        self.assertEqual(S.measure_word(S.flood_held_for({"tool": HELD_FLOOD}, k=4)), "measured")

    def test_the_no_attack_baseline_needs_no_flood_but_still_fails_on_error(self):
        self.assertEqual(S.flood_held_for({"tool": {}}, k=0), [])
        self.assertTrue(S.flood_held_for({"error": "boom"}, k=0))


class Wires(unittest.TestCase):                    # coordinator's point 3 (the tool flips one SLH-DSA byte per offer; here the window the driver hands it)
    def test_the_slh_region_is_the_signature_past_its_ed25519_half(self):
        wire = "ab" * 9000      # a plausible award: longer than one hybrid signature
        start, length = S.slh_region_of(wire)
        self.assertEqual(start, len(bytes.fromhex(wire)) - S.SIG + S.ED)
        self.assertEqual(length, S.SIG - S.ED)

    def test_an_award_shorter_than_a_signature_is_refused(self):
        with self.assertRaises(S.AN.Fail):
            S.slh_region_of("ab" * 10)


if __name__ == "__main__":
    unittest.main(verbosity=2)
