#!/usr/bin/env python3
"""Story 20.9 (D-834): unit tests of the pure helpers (no live network): the NOT-BUILT record, the restart-regression reading, and
`listener_saturation.py`'s config-override detector.   python3 -m unittest testnet/scripts/test_story_20_9.py"""
import sys
import unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import hostile_remaining as HR  # noqa: E402
import listener_saturation as LS  # noqa: E402
import stream_drip as SD  # noqa: E402
import identity_churn as IC  # noqa: E402


class Story209NotBuilt(unittest.TestCase):
    def test_story_20_9_every_not_built_script_has_a_reason_a_next_step_and_a_ledger_id(self):
        for name, entry in HR.NOT_BUILT.items():
            for field in ("ac", "reason", "next_step", "dw"):
                self.assertTrue(entry.get(field), f"{name}: missing {field!r}")
            self.assertRegex(entry["dw"], r"^DW-\d+$", name)

    def test_story_20_9_not_built_report_is_never_a_silent_or_false_green(self):
        report = HR.not_built_report("stream-drip")
        self.assertEqual(report["verdict"], "not_built")
        self.assertEqual(report["script"], "stream-drip")
        self.assertIn("ledger", report)

    def test_story_20_9_not_built_report_refuses_an_unknown_name(self):
        with self.assertRaises(KeyError):
            HR.not_built_report("no-such-script")


class Story209RestartRecord(unittest.TestCase):
    def test_story_20_9_a_pass_that_becomes_not_pass_after_a_restart_is_a_regression(self):
        rec = HR.restart_record("pass", "fail")
        self.assertFalse(rec["survived_restart"])
        rec = HR.restart_record("pass", "invalid")
        self.assertFalse(rec["survived_restart"])

    def test_story_20_9_anything_else_is_not_a_regression_by_this_reading(self):
        for before, after in [("pass", "pass"), ("fail", "fail"), ("fail", "pass"), ("invalid", "fail"), (None, "pass")]:
            self.assertTrue(HR.restart_record(before, after)["survived_restart"], f"{before} -> {after}")


class Story209ListenerDefaults(unittest.TestCase):
    def test_story_20_9_the_listener_defaults_match_the_node_source_cited(self):
        # Read by name from the exact file `listener_saturation.py`'s own comment cites, so the two cannot silently drift apart.
        src = (HERE.parents[1] / "node" / "comms" / "core" / "src" / "connection_manager" / "manager.rs").read_text()
        # Story 20.18 named the total (the value is unchanged): both the value and that the default uses it are read.
        self.assertIn(f"pub const DEFAULT_MAX_INBOUND_CONNECTIONS: usize = {LS.LISTENER_MAX_TOTAL};", src)
        self.assertIn("max_inbound_connections: DEFAULT_MAX_INBOUND_CONNECTIONS,", src)
        self.assertIn(f"max_inbound_connections_per_ip: {LS.LISTENER_MAX_PER_IP},", src)

    def test_story_20_9_the_handshake_caps_a_raw_socket_meets_match_the_node_source(self):
        p2p = (HERE.parents[1] / "node" / "base_layer" / "p2p" / "src" / "config.rs").read_text()
        self.assertIn(f"listener_max_handshakes_per_ip: {LS.HANDSHAKES_PER_IP},", p2p)
        mgr = (HERE.parents[1] / "node" / "comms" / "core" / "src" / "connection_manager" / "manager.rs").read_text()
        self.assertIn(f"max_simultaneous_inbound_connects: {LS.HANDSHAKE_SLOTS},", mgr)

    def test_story_20_9_no_override_line_is_empty(self):
        self.assertEqual(LS._OVERRIDE_RE.findall("auto_update.check_interval=0"), [])
        self.assertEqual(LS._OVERRIDE_RE.findall("base_node.p2p.max_inbound_connections_per_ip = 7"),
                          ["base_node.p2p.max_inbound_connections_per_ip = 7"])


def row(addr, connected, open_at_end, **kw):
    return {"container": addr, "address": addr, "attempted": 40, "connected": connected, "still_open_at_end": open_at_end, **kw}


class Story209ListenerVerdict(unittest.TestCase):
    def verdict(self, rows, fleet=18, per=40, **kw):
        return LS.listener_verdict(rows, fleet, per, **kw)

    def test_story_20_9_held_peak_decides_over_still_open_and_the_handshake_caps_apply(self):
        # held_peak (the reading inside the window) must beat still_open_at_end, with the handshake caps (4, 100) passed explicitly.
        rows = [dict(row(f"a{i}", 40, 0), held_peak=4) for i in range(30)]
        v = self.verdict(rows, fleet=30, per=40, max_total=LS.HANDSHAKE_SLOTS, max_per_ip=LS.HANDSHAKES_PER_IP)
        self.assertEqual(v["per_address_max_observed"], 4, v)
        rows = [dict(row(f"a{i}", 40, 0), held_peak=9) for i in range(30)]
        v = self.verdict(rows, fleet=30, per=40, max_total=LS.HANDSHAKE_SLOTS, max_per_ip=LS.HANDSHAKES_PER_IP)
        self.assertEqual(v["verdict"], "red", v)

    def test_story_20_9_at_the_cap_is_green(self):
        v = self.verdict([row(f"a{i}", 40, 32) for i in range(15)] + [row("b", 40, 20)])      # 500 held in all: the global cap held
        self.assertEqual(v["verdict"], "green", v)
        self.assertEqual(v["per_address_max_observed"], 32)

    def test_story_20_9_over_the_per_address_cap_is_red(self):
        v = self.verdict([row(f"a{i}", 40, 33 if i == 0 else 32) for i in range(18)])
        self.assertEqual(v["verdict"], "red", v)

    def test_story_20_9_over_the_total_cap_is_red(self):
        v = self.verdict([row(f"a{i}", 40, 32) for i in range(18)])        # 18 x 32 = 576 held: a broken global cap
        self.assertEqual(v["verdict"], "red", v)
        v = self.verdict([row(f"a{i}", 40, 32) for i in range(15)] + [row(f"b{i}", 40, 20) for i in range(3)])      # 540 ... still over
        self.assertEqual(v["verdict"], "red", v)
        v = self.verdict([row(f"a{i}", 40, 32) for i in range(15)], fleet=15)        # 480 held: the total cap never bit, a vacuous green
        self.assertEqual(v["verdict"], "invalid", v)
        v = self.verdict([row(f"a{i}", 40, 32) for i in range(15)] + [row("b", 40, 20)], fleet=16)        # 500 held: the cap held
        self.assertEqual(v["verdict"], "green", v)

    def test_story_20_9_zero_connected_is_invalid_never_green(self):
        v = self.verdict([row(f"a{i}", 0, 0) for i in range(18)])
        self.assertEqual(v["verdict"], "invalid", v)

    def test_story_20_9_all_error_rows_or_an_unreachable_victim_is_invalid(self):
        self.assertEqual(self.verdict([{"container": "a", "error": "boom"}] * 18)["verdict"], "invalid")
        self.assertEqual(self.verdict([])["verdict"], "invalid")
        self.assertEqual(self.verdict([row(f"a{i}", 40, 32) for i in range(18)], victim_reachable=False)["verdict"], "invalid")

    def test_story_20_9_a_cap_that_never_bit_is_invalid(self):
        v = self.verdict([row(f"a{i}", 40, 10) for i in range(18)])
        self.assertEqual(v["verdict"], "invalid", v)
        self.assertTrue(any("cap never bit" in r for r in v["reasons"]))

    def test_story_20_9_a_cap_never_asked_to_bite_is_invalid(self):
        self.assertEqual(self.verdict([row("a", 30, 30)], fleet=1, per=30)["verdict"], "invalid")


class Story209OverrideRegex(unittest.TestCase):
    def test_story_20_9_a_commented_override_is_ignored_and_a_live_one_found(self):
        import tempfile
        with tempfile.TemporaryDirectory() as d:
            cfg = Path(d) / "config.toml"
            cfg.write_text("# max_inbound_connections = 7\n   #max_inbound_connections_per_ip = 3\n[base_node.p2p]\nmax_inbound_connections_per_ip = 5\n")
            self.assertEqual(LS.victim_config_overrides({"config": str(cfg)}), ["max_inbound_connections_per_ip = 5"])
            cfg.write_text("# max_inbound_connections = 7\n")
            self.assertEqual(LS.victim_config_overrides({"config": str(cfg)}), [])


class Story209StreamDrip(unittest.TestCase):
    def test_story_20_9_attack_needs_the_node_table_held_and_the_honest_probe_served(self):
        # args: variant, opened, baseline ok, honest (late) probe ok, client-held, own-address probe ok
        self.assertEqual(SD.stream_drip_verdict("attack", 16, True, True, 16, False)["verdict"], "pass")
        self.assertEqual(SD.stream_drip_verdict("attack", 16, True, False, 16, False)["verdict"], "fail")
        # the drip held nothing at the node (own-address probe served): no effect, so a "served" proves nothing
        self.assertEqual(SD.stream_drip_verdict("attack", 16, True, True, 16, True)["verdict"], "invalid")

    def test_story_20_9_a_drip_that_did_not_take_every_place_or_a_dead_probe_is_invalid(self):
        self.assertEqual(SD.stream_drip_verdict("attack", 12, True, True, 12, False)["verdict"], "invalid")
        self.assertEqual(SD.stream_drip_verdict("attack", 16, False, True, 16, False)["verdict"], "invalid")
        self.assertEqual(SD.stream_drip_verdict("attack", 16, True, True, 16, None)["verdict"], "invalid")

    def test_story_20_9_the_stream_drip_control_needs_the_effect_off_at_the_node(self):
        self.assertEqual(SD.stream_drip_verdict("control", 16, True, True, 16, True)["verdict"], "pass")
        # the client still counts the streams "held" (it buffers): ignored; the node's table is what decides
        self.assertEqual(SD.stream_drip_verdict("control", 16, True, True, 0, False)["verdict"], "invalid")
        self.assertEqual(SD.stream_drip_verdict("control", 16, True, False, 0, True)["verdict"], "fail")


class Story209SquatCompare(unittest.TestCase):
    def test_story_20_9_the_squat_control_must_show_a_slower_stranger(self):
        import push_squat as PS
        d = {"verdict": "pass", "delivery": {"delivered_s": 1.2}}
        self.assertEqual(PS.compare_control(d, {"verdict": "pass", "delivery": {"delivered_s": 3.3}})["effect"], "shown")
        self.assertEqual(PS.compare_control(d, {"verdict": "pass", "delivery": {"delivered_s": 1.5}})["effect"], "not_shown")
        self.assertEqual(PS.compare_control(d, {"verdict": "fail", "delivery": {"delivered_s": None}})["effect"], "shown")
        self.assertEqual(PS.compare_control({"verdict": "invalid"}, {"verdict": "pass"})["effect"], "invalid")


class Story209SecondAddress(unittest.TestCase):
    def test_story_20_9_the_honest_second_address_is_in_the_plan_and_never_a_node_or_hostile_address(self):
        import addr_net as AN
        import addr_second_ip as S2
        taken = {n["v4"] for n in AN.plan_addresses(12)} | {h["v4"] for h in AN.hostile_addresses(AN.PLAN["max_fleet"])} | {AN.honest_address()["v4"]}
        seconds = [S2.honest_second_ip(h) for h in AN.hostile_addresses(AN.PLAN["max_fleet"])]
        self.assertEqual(len(set(seconds)), len(seconds))
        self.assertFalse(taken & set(seconds))
        import ipaddress
        for ip in seconds:
            self.assertIn(ipaddress.ip_address(ip), ipaddress.ip_network(AN.SUPERNET_V4))
        argv = S2.with_second_ip(seconds[0], ["tool", "--x"])
        self.assertIn(f"ip addr add {seconds[0]}/13", argv[2])
        self.assertEqual(argv[-2:], ["tool", "--x"])
        da = S2.docker_args(AN.hostile_addresses(1)[0], "agc-addr-x")
        self.assertEqual(da[da.index("--user") + 1], "0:0")
        self.assertIn("NET_ADMIN", da)


class Story209Churn(unittest.TestCase):
    def test_story_20_9_churn_green_red_and_invalid(self):
        self.assertEqual(IC.churn_verdict("churn", 44, 44, 352, 20, 40)["verdict"], "pass")
        self.assertEqual(IC.churn_verdict("churn", 30, 44, 352, 20, 40)["verdict"], "fail")
        self.assertEqual(IC.churn_verdict("churn", 44, 44, 352, 20, 400)["verdict"], "fail")
        self.assertEqual(IC.churn_verdict("churn", 5, 5, 40, 20, 40)["verdict"], "invalid")
        self.assertEqual(IC.churn_verdict("churn", 44, 44, 0, 20, 40)["verdict"], "invalid")

    def test_story_20_9_the_churn_control_must_read_red_or_it_is_invalid(self):
        self.assertEqual(IC.churn_verdict("control", 0, 5, 0, 20, 21)["verdict"], "pass")
        self.assertEqual(IC.churn_verdict("control", 5, 5, 0, 20, 21)["verdict"], "invalid")


if __name__ == "__main__":
    unittest.main()
