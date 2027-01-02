#!/usr/bin/env python3
"""Story 20.22a (D-834): unit tests of the attack matrix's pure parts, on fabricated readings (no network, no docker).
python3 -m unittest testnet/scripts/test_story_20_22a.py"""
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import agc_attack as AT  # noqa: E402
import attack_matrix as M  # noqa: E402
import hostile_serve as HS  # noqa: E402
import push_squat as PS  # noqa: E402

FULL = {"why": "streams full", "refusals": 1, "bytes_left": 1 << 30, "streams_open": 12}
HELD = [(2.0, False), (40.0, False), (75.0, True)]


def judge(baseline=True, lines=(FULL,), probes=HELD, release_by=120):
    return AT.stream_release_verdict(baseline, list(lines), list(probes), 12, 60, release_by)


class Table(unittest.TestCase):
    def test_story_20_22a_the_table_is_complete_and_is_the_tier(self):
        self.assertEqual(M.table_problems(), [])
        self.assertEqual(tuple(r["name"] for r in M.TABLE), AT.ATTACK_MATRIX_TIER)
        for leg in ("stream-pin", "stream-drip", "push-squat", "tip-flood", "junk-pieces", "header-replay", "gate-chain", "configured-peer", "pinned-peer"):
            self.assertIn(leg, AT.ATTACK_MATRIX_TIER)

    def test_story_20_22a_a_missing_row_or_field_or_mark_is_named(self):
        self.assertTrue(M.table_problems(M.TABLE[1:]))
        for key in ("honest_control", "red_control", "verdict", "result"):
            broken = [dict(M.TABLE[0], **{key: ""}), *M.TABLE[1:]]
            self.assertTrue(any(key in p for p in M.table_problems(broken)), key)
        unmarked = [dict(r, network_note="") if r["name"] == "tip-flood" else r for r in M.TABLE]
        self.assertTrue(any("not marked" in p for p in M.table_problems(unmarked)))
        few = [dict(M.TABLE[0], hostile_addresses=1), *M.TABLE[1:]]
        self.assertTrue(M.table_problems(few))

    def test_story_20_22a_every_gate_leg_names_the_tools_ids(self):
        for r in M.TABLE:
            if r["network"] == "loopback" and r["name"] != "push-squat" and not r.get("ids_fixed"):
                self.assertIn("--ids", HS.LEGS[r["name"]][2], r["name"])
        self.assertEqual(HS.leg_extra("gate-chain", ["--ids", "2"], 10), ["--ids", "10"])
        self.assertEqual(HS.leg_extra("junk-pieces", [], None), [])
        with self.assertRaises(ValueError):
            HS.leg_extra("junk-pieces", [], 10)
        self.assertIn("--honest-dials", M.loopback_command(M.row("tip-flood"), True, Path("x")))
        self.assertNotIn("--ids", M.loopback_command(M.row("junk-pieces"), False, Path("x")))
        self.assertIn("control", M.loopback_command(M.row("push-squat"), True, Path("x")))
        squat = M.loopback_command(M.row("push-squat"), False, Path("x"))
        self.assertEqual(squat[squat.index("--ids") + 1], "10")


class Attackers(unittest.TestCase):
    """One network may hold half of the strangers' places. A leg whose attackers all sat in one network held six of twelve, and its probe was served."""
    def test_the_attackers_take_every_place_a_stranger_may_have(self):
        first, then = M.AN.stream_attackers()
        places, honest = M.node_numbers()["stranger_places"], M.AN.honest_address()
        self.assertEqual(len({h["v4_range"] for h, _n in first}), 1)
        self.assertEqual(sum(n for _h, n in first), places // 2, "the half that is open to any network")
        self.assertTrue(all(n == 1 for _h, n in then))
        nets = [h["v4_range"] for h, _n in first[:1] + then]
        self.assertEqual(len(nets), len(set(nets)), "the other half goes one each to networks that hold none")
        self.assertNotIn(honest["v4_range"], nets, "its network's share would refuse the probe, and not the full table")
        every = first + then
        self.assertEqual(sum(n for _h, n in every), places)
        for key in ("name", "v4", "v6"):
            used = [h[key] for h, _n in every]
            self.assertEqual(len(used), len(set(used)), key)
            self.assertFalse(set(used) & {n[key] for n in [*M.AN.plan_addresses(12), honest]}, key)
        for leg in ("stream-pin", "stream-drip", "configured-peer", "pinned-peer", "serve-drain"):
            self.assertEqual((M.row(leg)["hostile_ids"], M.row(leg)["hostile_addresses"]), (places, len(every)), leg)

    def test_the_node_still_shares_the_places_out_as_the_attackers_expect(self):
        slots = M.SOURCES["slots"].read_text()
        self.assertIn("self.max_streams.saturating_sub(self.reserved_streams) / 2", slots)
        self.assertIn("pub const MAX_STREAMS_PER_ADDRESS: usize = MAX_CONCURRENT_STREAMS / 4;", slots)
        self.assertEqual(M.node_numbers()["STREAM_CUT_WAIT"], 600)

    def test_a_network_that_waits_is_no_sign_of_spent_bytes(self):
        waits = {"why": "no place left for this network", "refusals": 2, "bytes_left": 1 << 30, "streams_open": 12}
        self.assertEqual(judge(lines=(FULL, waits))["verdict"], "pass")
        self.assertEqual(judge(lines=(waits,))["verdict"], "invalid", "the full table itself must be seen")
        for why in ("bytes spent", "anything else"):
            self.assertEqual(judge(lines=(FULL, {**waits, "why": why}))["verdict"], "invalid", why)


class AddressRefusal(unittest.TestCase):
    def test_story_20_22a_an_address_leg_refuses_loopback_and_foreign_victims(self):
        M.require_address_victim({"v4": "10.244.0.19", "name": "agc-addr-node9"})
        for bad in ({"v4": "127.0.0.1", "name": "agc-addr-node9"}, {"v4": "10.244.0.19", "name": "lead-desk-offload-node-1"}, {}):
            with self.assertRaises(M.AN.Fail, msg=str(bad)):
                M.require_address_victim(bad)


class StreamRelease(unittest.TestCase):
    def test_story_20_22a_released_places_with_the_bucket_unspent_pass(self):
        self.assertEqual(judge()["verdict"], "pass")

    def test_story_20_22a_with_the_idle_limit_off_the_judge_reads_red(self):
        self.assertEqual(judge(probes=[(2.0, False), (40.0, False), (75.0, False)])["verdict"], "fail")
        # served only after the window the idle limit must act in
        self.assertEqual(judge(probes=[(2.0, False), (40.0, False), (130.0, True)])["verdict"], "fail")

    def test_story_20_22a_a_spent_bucket_cannot_pass_dw_1144(self):
        spent = dict(FULL, why="bytes spent", bytes_left=0)
        self.assertEqual(judge(lines=[spent])["verdict"], "invalid")
        self.assertEqual(judge(lines=[FULL, spent])["verdict"], "invalid")
        self.assertEqual(judge(lines=[dict(FULL, bytes_left=0)])["verdict"], "invalid")

    def test_story_20_22a_places_never_seen_taken_are_invalid(self):
        self.assertEqual(judge(lines=[])["verdict"], "invalid")
        self.assertEqual(judge(lines=[dict(FULL, streams_open=3)])["verdict"], "invalid")
        self.assertEqual(judge(probes=[(2.0, True), (40.0, True), (75.0, True)])["verdict"], "invalid")
        self.assertEqual(judge(baseline=False)["verdict"], "invalid")
        self.assertEqual(judge(probes=[(75.0, True)])["verdict"], "invalid")
        self.assertEqual(judge(probes=[(2.0, False)])["verdict"], "invalid")

    def test_story_20_22a_the_red_control_reads_red_on_held_places_and_not_on_free_ones(self):
        self.assertTrue(M.inside_limit_control(True, [FULL], HELD, 12, 60, 120)["read_red"])
        self.assertFalse(M.inside_limit_control(True, [], [(2.0, True), (75.0, True)], 12, 60, 120)["read_red"])

    def test_story_20_22a_a_broken_setup_or_a_late_probe_is_never_a_finding_or_a_pass(self):
        numbers = {"STREAM_IDLE_LIMIT": 60, "STREAM_RATE_WINDOW": 120}
        self.assertEqual((M.release_deadline(numbers, False), M.release_deadline(numbers, True)), (120, 180))
        p, f = ({"verdict": w, "reasons": [w]} for w in ("pass", "fail"))
        red = {"read_red": True, "reasons": []}

        def word(release=p, block=p, control=p, red=red, held=(95,), late=0.0):
            return M.stream_leg_verdict(release, block, control, red, list(held), 75.0, late)["verdict"]

        self.assertEqual(word(), "pass")
        self.assertEqual(word(release=f), "fail")
        self.assertEqual(word(block=f, control=f), "invalid")
        self.assertEqual(word(held=(95, 0)), "invalid")
        self.assertEqual(word(block=f, held=(0,)), "fail")
        self.assertEqual(word(release=f, late=30.0), "invalid")
        self.assertEqual(word(release=f, block=f, late=30.0), "fail")
        self.assertEqual(word(late=30.0), "pass")
        self.assertEqual(word(red={"read_red": False, "reasons": []}), "invalid")

    def test_story_20_22a_the_nodes_own_line_is_parsed(self):
        line = ("2026-12-07 07:38:10 [c::base_node::agc_sync_rpc] WARN  AGC_SERVE_BUDGET_SPENT: streams full; refusals so far 1, "
                "bytes left 1073741824, streams open 12 // base_layer/core/src/base_node/sync/agc_sync/service.rs:1480")
        self.assertEqual(AT.parse_serve_spent("noise\n" + line), [{"why": "streams full", "refusals": 1, "bytes_left": 1073741824, "streams_open": 12}])
        self.assertEqual(AT.parse_serve_spent("nothing"), [])


class GateLegs(unittest.TestCase):
    def test_story_20_22a_the_honest_block_against_the_bound(self):
        self.assertEqual(M.honest_block_verdict(2.0, 295)["verdict"], "pass")
        self.assertEqual(M.honest_block_verdict(None, 295)["verdict"], "fail")
        self.assertEqual(M.honest_block_verdict(300.0, 295)["verdict"], "fail")

    def test_story_20_22a_each_loopback_control_reads_red_only_when_the_effect_is_there(self):
        for r in (x for x in M.TABLE if x["network"] == "loopback"):
            key = "delivery" if r["name"] == "push-squat" else "honest_peer"
            run = M.serve_view({"verdict": "pass", key: {"delivered_s": 2.0}})
            for red, effect in (({"verdict": "fail", key: {"delivered_s": None}}, "shown"), ({"verdict": "pass", key: {"delivered_s": 9.0}}, "shown"),
                                ({"verdict": "pass", key: {"delivered_s": 2.1}}, "not_shown"), ({"verdict": "invalid"}, "invalid")):
                self.assertEqual(PS.compare_control(run, M.serve_view(red))["effect"], effect, (r["name"], red))

    def test_story_20_22a_a_serving_leg_never_passes_without_both_controls(self):
        def side(word, secs):
            return {"report": {"verdict": word, "honest_peer": {"delivered_s": secs}}, "leg_error": None, "resources": {}, "status_line": {}}

        bound = {"bound_s": 295.0}
        good, slow, same = side("pass", 2.0), side("pass", 9.0), side("pass", 2.1)
        self.assertEqual(M.judge_loopback(good, slow, 1.7, bound)["verdict"], "pass")
        self.assertEqual(M.judge_loopback(good, same, 1.7, bound)["verdict"], "invalid")      # the effect switched off: nothing shows the leg can fail
        self.assertEqual(M.judge_loopback(good, slow, None, bound)["verdict"], "invalid")
        self.assertEqual(M.judge_loopback(side("fail", None), slow, 1.7, bound)["verdict"], "fail")
        self.assertEqual(M.judge_loopback(side("invalid", None), slow, 1.7, bound)["verdict"], "invalid")
        self.assertEqual(M.judge_loopback(side("pass", 300.0), slow, 1.7, bound)["verdict"], "fail")
        self.assertEqual(M.judge_loopback(good, {"report": {}, "leg_error": "broke", "resources": {}, "status_line": {}}, 1.7, bound)["verdict"], "invalid")
        unmeasured = {"report": {"verdict": "fail"}, "leg_error": None, "resources": {}, "status_line": {}}
        self.assertEqual(M.judge_loopback(good, unmeasured, 1.7, bound)["verdict"], "invalid")      # a red run that measured no delivery shows nothing
        for alone in (None, 300.0):
            self.assertEqual(M.judge_loopback(side("fail", None), slow, alone, bound)["verdict"], "invalid", alone)

    def test_story_20_22a_a_fail_beats_an_invalid_and_only_all_pass_passes(self):
        p, f, i = ({"verdict": w, "reasons": [w]} for w in ("pass", "fail", "invalid"))
        self.assertEqual(M.combine(p, p)["verdict"], "pass")
        self.assertEqual(M.combine(p, i, f), {"verdict": "fail", "reasons": ["fail"]})
        self.assertEqual(M.combine(p, i)["verdict"], "invalid")
        self.assertEqual(M.combine()["verdict"], "invalid")

    def test_story_20_22a_the_bound_of_20_10_is_derived_from_the_printed_constants(self):
        period, turn_max, d, ttl = 120_000, 7_230_000, 16, 32_000
        consts = {"AGC_SYNC_GATE_DIALLED_PERIOD_MS": period, "AGC_SYNC_GATE_MAX_TURN_MS": turn_max, "AGC_SYNC_GATE_MAX_DIALLED_WAITERS": d,
                  "AGC_SYNC_GATE_DIALLED_GRANT_BOUND_MS": period + d * (turn_max + ttl) + ttl}
        numbers = {"SYNC_SLACK": 30, "PER_BLOCK_BUDGET": 5, "POLL_INTERVAL": 2, "TIP_TIMEOUT": 10}
        b = M.gate_bound(consts, numbers, 5)
        self.assertEqual((b["waiter_ttl_s"], b["grant_bound_s"], b["bound_s"]), (32.0, 230.0, 295.0))
        with self.assertRaises(M.AN.Fail):
            M.gate_bound(dict(consts, AGC_SYNC_GATE_DIALLED_GRANT_BOUND_MS=1), numbers, 5)

    def test_story_20_22a_the_nodes_numbers_are_read_from_its_source(self):
        n = M.node_numbers()
        self.assertEqual(n["stranger_places"], 12)
        self.assertLess(n["STREAM_IDLE_LIMIT"], n["STREAM_RATE_WINDOW"])


class Measurements(unittest.TestCase):
    def test_story_20_22a_the_status_line_gives_the_tables(self):
        line = ("INFO 07:41 v6.0.0 localnet State: Listening Tip: 45 Connections: 3|0 Peers: in 2 out 1 addr 1 ranges 0 seen 1 unseen 4 "
                "full_block_peers: 1 drops: sync.gate_busy=3 Banned: 0 Messages (last 60s): 0 Rpc: 2/100 // x.rs:161")
        s = M.parse_status("older\n" + line)
        self.assertEqual((s["tip"], s["connections"], s["banned"], s["rpc_sessions"]), ("45", "3|0", "0", "2/100"))
        self.assertEqual(s["peer_table"], "in 2 out 1 addr 1 ranges 0 seen 1 unseen 4")
        self.assertIn("sync.gate_busy=3", s["drops"])
        self.assertEqual(M.parse_status("nothing here"), {})

    def test_story_20_22a_resources_start_end_peak(self):
        r = M.resources([(0.0, 100, 100, 1.0), (2.0, 300, 300, 2.0), (4.0, 200, 300, 2.2)])
        self.assertEqual((r["rss_kb_start"], r["rss_kb_end"], r["rss_kb_peak_sampled"], r["cpu_s_used"], r["cpu_percent_of_one_core_peak"]), (100, 200, 300, 1.2, 50.0))
        self.assertIn("error", M.resources([(0.0, 1, 1, 0.0)]))

    def test_story_20_22a_the_leftover_check_counts_only_our_objects(self):
        self.assertEqual(M.leftovers(["lead-desk-offload-node-1"], ["bridge"], ["agc-h8", "l0"]), [])
        left = M.leftovers(["agc-addr-node9"], ["agc-addr-net"], [HS.SESSION])
        self.assertEqual(len(left), 3, left)

    def test_story_20_22a_a_leg_with_no_result_reads_not_run_never_passed(self):
        lines = M.summary_lines({"stream-pin": {"verdict": "not_run"}})
        self.assertEqual(len(lines), 2 + len(M.TABLE))
        self.assertTrue(all("NOT RUN" in ln for ln in lines[2:]))
        self.assertFalse(any("pass" in ln for ln in lines[2:]))
        measured = {"verdict": "pass", "red_control": {"read_red": True}}
        lines = M.summary_lines({"stream-pin": dict(measured, later_not_run=True), "tip-flood": measured})
        pin, flood = (next(ln for ln in lines if ln.startswith(f"| {n} |")) for n in ("stream-pin", "tip-flood"))
        self.assertIn("judge check only", pin)
        self.assertIn("LATER run did not run", pin)
        self.assertIn("read red", flood)
        self.assertNotIn("judge check only", flood)


if __name__ == "__main__":
    unittest.main()
