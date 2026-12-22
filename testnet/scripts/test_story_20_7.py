#!/usr/bin/env python3
"""Story 20.7 (D-834): unit tests of addr_net.py: the address plan, the three checks (each with a negative control), the sharing guards (no docker needed:
`docker` is replaced by a recorder), and the default path of up.sh.   python3 -m pytest -q testnet/scripts/test_story_20_7.py -k story_20_7"""
import ipaddress
import subprocess
import sys
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402


def done(stdout="", code=0):
    return subprocess.CompletedProcess([], code, stdout, "")


class Story207Plan(unittest.TestCase):
    def test_story_20_7_addr_plan_ten_nodes_no_shared_address_four_16s_two_32s(self):
        plan = AN.plan_addresses(10)
        self.assertEqual(len(plan), 10)
        self.assertEqual(AN.validate_plan(plan), [])
        self.assertEqual(len({n["v4"] for n in plan}), 10)
        self.assertEqual(len({n["v6"] for n in plan}), 10)
        self.assertGreaterEqual(len({n["v4_range"] for n in plan}), 4)
        self.assertGreaterEqual(len({n["v6_range"] for n in plan}), 2)

    def test_story_20_7_addr_plan_is_a_pure_function(self):
        self.assertEqual(AN.plan_addresses(10), AN.plan_addresses(10))
        self.assertEqual(AN.plan_addresses(10)[3]["v4"], "10.243.0.13")

    def test_story_20_7_addr_plan_ranges_are_the_ones_the_node_groups_by(self):
        for n in AN.plan_addresses(10):
            self.assertIn(ipaddress.ip_address(n["v4"]), ipaddress.ip_network(n["v4_range"]))
            self.assertEqual(ipaddress.ip_network(n["v4_range"]).prefixlen, 16)
            self.assertEqual(ipaddress.ip_network(n["v6_range"]).prefixlen, 32)
            self.assertFalse(ipaddress.ip_address(n["v4"]).is_loopback)

    def test_story_20_7_addr_plan_negative_controls(self):
        plan = AN.plan_addresses(10)
        shared = [dict(n) for n in plan]
        shared[1]["v4"] = shared[0]["v4"]
        self.assertTrue(any("share the v4 address" in b for b in AN.validate_plan(shared)))
        loop = [dict(n) for n in plan]
        loop[2]["v4"] = "127.0.0.1"
        self.assertTrue(any("loopback" in b for b in AN.validate_plan(loop)))
        self.assertTrue(any("outside" in b for b in AN.validate_plan(loop)))
        few = AN.plan_addresses(3)           # three nodes: three /16 ranges, three /32
        self.assertTrue(any("IPv4 /16" in b for b in AN.validate_plan(few)))
        one6 = [dict(n, v6_range="fd20:7a00::/32") for n in plan]
        self.assertTrue(any("IPv6 /32" in b for b in AN.validate_plan(one6)))

    def test_story_20_7_addr_plan_hostile_addresses_are_many_in_one_range_and_outside_the_nodes(self):
        hs = AN.hostile_addresses(4)
        self.assertEqual(len({h["v4"] for h in hs}), 4)
        self.assertEqual(len({h["v4_range"] for h in hs}), 1)
        self.assertFalse({h["v4_range"] for h in hs} & {n["v4_range"] for n in AN.plan_addresses(10)})
        self.assertFalse({h["v4"] for h in hs} & {n["v4"] for n in AN.plan_addresses(12)})

    def test_story_20_7_route_collision_refuses_a_host_that_routes_into_our_ranges(self):
        ok = "default via 192.0.2.1 dev eno1\n172.18.0.0/16 dev br0\n192.168.178.0/24 dev eno1\n"
        self.assertEqual(AN.route_collisions(ok, "fd7a:115c:a1e0::/48 dev tailscale0\n"), [])
        self.assertEqual(len(AN.route_collisions("10.240.0.0/16 dev br9\n", "")), 1)
        self.assertEqual(len(AN.route_collisions("10.0.0.0/8 dev tun0\n", "")), 1)
        self.assertEqual(len(AN.route_collisions("", "fd20:7a00::/32 dev x\n")), 1)


class Story207Checks(unittest.TestCase):
    SS_OK = ("ESTAB 0 0 10.240.0.10:28110 10.241.0.11:51000\n"
             "ESTAB 0 0 10.240.0.10:49000 10.242.0.12:28110\n"
             "ESTAB 0 0 10.240.0.10:28111 10.240.0.1:40000\n")

    def test_story_20_7_ss_parse_reads_v4_and_bracketed_v6(self):
        c = AN.parse_ss(self.SS_OK + "ESTAB 0 0 [fd20:7a00::a]:28110 [fd20:7a01::b]:5000\nnot a line\n")
        self.assertEqual(c[0], ("10.240.0.10", 28110, "10.241.0.11", 51000))
        self.assertEqual(c[3], ("fd20:7a00::a", 28110, "fd20:7a01::b", 5000))
        self.assertEqual(len(c), 4)

    def test_story_20_7_no_loopback_passes_on_real_addresses(self):
        self.assertEqual(AN.check_no_loopback({"agc-addr-node0": AN.parse_ss(self.SS_OK)}, 28110), [])

    def test_story_20_7_no_loopback_negative_control_a_fabricated_loopback_sighting_fails_naming_node_and_peer(self):
        for peer in ("127.0.0.1", "[::1]", "[::ffff:127.0.0.1]"):
            bad = AN.check_no_loopback({"agc-addr-node4": AN.parse_ss(f"ESTAB 0 0 10.244.0.14:28110 {peer}:50000\n")}, 28110)
            self.assertEqual(len(bad), 1, peer)
            self.assertIn("agc-addr-node4", bad[0])
            self.assertIn("loopback", bad[0])
        bad = AN.check_no_loopback({"agc-addr-node5": AN.parse_ss("ESTAB 0 0 127.0.0.1:50000 127.0.0.1:28110\n")}, 28110)
        self.assertEqual(len(bad), 1)

    def test_story_20_7_no_loopback_a_node_with_no_p2p_connection_fails_not_passes(self):
        bad = AN.check_no_loopback({"agc-addr-node1": AN.parse_ss("ESTAB 0 0 10.241.0.11:28111 10.241.0.1:40000\n")}, 28110)
        self.assertEqual(len(bad), 1)
        self.assertIn("no p2p connection", bad[0])

    def test_story_20_7_planned_ranges_pass_and_negative_controls(self):
        plan = AN.plan_addresses(10)
        actual = {n["name"]: {"v4": n["v4"], "v6": n["v6"]} for n in plan}
        self.assertEqual(AN.check_planned_ranges(plan, actual), [])
        out = dict(actual)
        out["agc-addr-node2"] = {"v4": "10.246.0.12", "v6": plan[2]["v6"]}      # inside the supernet, outside its planned /16
        bad = AN.check_planned_ranges(plan, out)
        self.assertEqual(len(bad), 1)
        self.assertIn("outside its planned range", bad[0])
        out = dict(actual)
        out["agc-addr-node3"] = {"v4": "172.18.0.9", "v6": plan[3]["v6"]}
        self.assertEqual(len(AN.check_planned_ranges(plan, out)), 1)
        out = dict(actual)
        del out["agc-addr-node7"]
        self.assertTrue(AN.check_planned_ranges(plan, out)[0].endswith("no such container"))
        out = dict(actual)
        out["agc-addr-node0"] = {"v4": plan[0]["v4"], "v6": ""}
        self.assertEqual(len(AN.check_planned_ranges(plan, out)), 1)

    def test_story_20_7_leftovers_check_fails_on_any_of_ours(self):
        self.assertEqual(AN.check_no_leftovers([], []), [])
        self.assertEqual(AN.check_no_leftovers(["lead-desk-offload-node-1"], ["lead-desk-offload_default"]), [])      # not ours: not a leftover of ours
        self.assertEqual(len(AN.check_no_leftovers(["agc-addr-node0"], ["agc-addr-net"])), 2)


class Story207Sharing(unittest.TestCase):
    def fake(self, labels: dict, calls: list):
        def docker(*args, check=True, timeout=300):
            calls.append(args)
            if args[0] == "inspect":
                name = args[3]
                return done(labels[name], 0) if name in labels else done("", 1)
            if args[:2] == ("network", "inspect"):
                return done(labels.get(args[2], ""), 0) if args[2] in labels else done("", 1)
            return done()
        return docker

    def test_story_20_7_is_ours_needs_the_prefix_and_the_label(self):
        self.assertTrue(AN.is_ours("agc-addr-node0", "1"))
        self.assertFalse(AN.is_ours("agc-addr-node0", ""))
        self.assertFalse(AN.is_ours("agc-l0-node0", "1"))
        self.assertFalse(AN.is_ours("lead-desk-offload-node-1", "1"))
        self.assertFalse(AN.is_ours("lead-desk-agc-addr-", "1"))

    def test_story_20_7_a_lead_desk_container_or_network_is_refused_and_never_reaches_docker_rm(self):
        calls: list = []
        with mock.patch.object(AN, "docker", self.fake({"lead-desk-offload-node-1": "1", "lead-desk-offload_default": "1"}, calls)):
            with self.assertRaises(AN.Fail):
                AN.rm_container("lead-desk-offload-node-1")
            with self.assertRaises(AN.Fail):
                AN.rm_network("lead-desk-offload_default")
        self.assertEqual([c for c in calls if c[0] in ("rm",) or c[:2] == ("network", "rm")], [])
        self.assertEqual(calls, [])      # refused before ANY docker call, even an inspect

    def test_story_20_7_an_unlabelled_or_misnamed_object_is_refused(self):
        calls: list = []
        with mock.patch.object(AN, "docker", self.fake({"agc-addr-node0": "", "other": "1", "agc-addr-net": ""}, calls)):
            for fn, name in ((AN.rm_container, "agc-addr-node0"), (AN.rm_container, "other"), (AN.rm_network, "agc-addr-net")):
                with self.assertRaises(AN.Fail):
                    fn(name)
        self.assertEqual([c for c in calls if c[0] == "rm" or c[:2] == ("network", "rm")], [])

    def test_story_20_7_our_labelled_container_is_removed_by_name_only(self):
        calls: list = []
        with mock.patch.object(AN, "docker", self.fake({"agc-addr-node0": "1"}, calls)):
            AN.rm_container("agc-addr-node0")
        self.assertIn(("rm", "-f", "agc-addr-node0"), [c[:3] for c in calls])

    def test_story_20_7_the_tool_never_uses_a_bulk_docker_command_or_the_host_network_settings(self):
        src = (HERE / "addr_net.py").read_text()
        code = "\n".join(ln for ln in src.splitlines() if not ln.lstrip().startswith("#"))
        for banned in ('"prune"', "system prune", "$(docker ps", "sudo", "sysctl", "iptables", "NET_ADMIN", "--privileged", "--net=host", '"host"'):
            self.assertNotIn(banned, code.split('"""', 2)[2], banned)      # the docstring (it says what is NOT done) is the second quoted block

    def test_story_20_7_everything_the_tool_creates_carries_the_label_and_the_prefix(self):
        src = (HERE / "addr_net.py").read_text()
        self.assertEqual(src.count('"--label", f"{LABEL_K}={LABEL_V}"'), src.count('"--name"') + src.count('"network", "create"'))
        self.assertTrue(AN.NET.startswith(AN.PREFIX))


class Story207RunDir(unittest.TestCase):
    def test_story_20_7_run_dir_guard_refuses_anything_not_named_ours(self):
        AN.safe_run_dir(Path.home() / "scratch-tmp" / "agc-addr" / "run")
        for bad in ("/", str(Path.home()), str(HERE.parents[1]), str(HERE.parents[1] / "testnet" / "run"), str(Path.home() / "lead-desk-offload"), "/tmp"):
            with self.assertRaises(AN.Fail, msg=bad):
                AN.safe_run_dir(Path(bad))

    def test_story_20_7_only_node_n_directories_are_deleted_at_start(self):
        self.assertIn('re.fullmatch(r"node\\d+"', (HERE / "addr_net.py").read_text())


class Story207Review(unittest.TestCase):
    def test_story_20_7_run_checks_raises_on_a_fabricated_loopback_sighting(self):
        plan = AN.plan_addresses(10)
        ok = AN.parse_ss("ESTAB 0 0 10.240.0.10:28110 10.241.0.11:51000\n")
        bad = AN.parse_ss("ESTAB 0 0 10.240.0.10:28110 127.0.0.1:51000\n")
        actual = {n["name"]: {"v4": n["v4"], "v6": n["v6"]} for n in plan}
        with mock.patch.object(AN, "ss_of", lambda name: bad if name.endswith("node3") else ok), mock.patch.object(AN, "actual_addresses", lambda: actual):
            with self.assertRaises(AN.Fail) as cm:
                AN.run_checks(plan)
        self.assertIn("agc-addr-node3", str(cm.exception))
        with mock.patch.object(AN, "ss_of", lambda name: ok), mock.patch.object(AN, "actual_addresses", lambda: actual):
            AN.run_checks(plan)

    def test_story_20_7_run_checks_raises_on_an_out_of_plan_address(self):
        plan = AN.plan_addresses(10)
        ok = AN.parse_ss("ESTAB 0 0 10.240.0.10:28110 10.241.0.11:51000\n")
        actual = {n["name"]: {"v4": n["v4"], "v6": n["v6"]} for n in plan}
        actual["agc-addr-node1"] = {"v4": "10.246.0.11", "v6": plan[1]["v6"]}
        with mock.patch.object(AN, "ss_of", lambda name: ok), mock.patch.object(AN, "actual_addresses", lambda: actual):
            with self.assertRaises(AN.Fail):
                AN.run_checks(plan)

    def test_story_20_7_a_dead_container_is_a_failure_not_no_connection(self):
        with mock.patch.object(AN, "docker", lambda *a, **k: done("", 1)):
            with self.assertRaises(AN.Fail):
                AN.ss_of("agc-addr-node0")
            with mock.patch.object(AN, "our_container_names", lambda: ["agc-addr-node0"]):
                with self.assertRaises(AN.Fail):
                    AN.actual_addresses()

    def test_story_20_7_cmd_down_fails_when_a_prefixed_object_survives_and_still_tries_the_rest(self):
        removed: list = []
        def rm(name):
            if name == "agc-addr-node1":
                raise AN.Fail("refusing to remove container agc-addr-node1: it is not ours")
            removed.append(name)
        with mock.patch.object(AN, "our_container_names", lambda: ["agc-addr-node0", "agc-addr-node1", "agc-addr-honest"]), \
                mock.patch.object(AN, "rm_container", rm), mock.patch.object(AN, "rm_network", lambda n: None), \
                mock.patch.object(AN, "all_prefixed", lambda: (["agc-addr-node1"], [])):
            with self.assertRaises(AN.Fail) as cm:
                AN.cmd_down(None)
        self.assertEqual(removed, ["agc-addr-node0", "agc-addr-honest"])
        self.assertIn("agc-addr-node1", str(cm.exception))

    def test_story_20_7_input_parsing_is_a_fail_not_a_traceback(self):
        for bad in ("x", "0", "51", "1,,2"):
            with self.assertRaises(AN.Fail, msg=bad):
                AN.parse_fleets(bad)
        self.assertEqual(AN.parse_fleets("1,4"), [1, 4])
        with self.assertRaises(AN.Fail):
            AN.parse_tool_json("not json\n")
        with self.assertRaises(AN.Fail):
            AN.merge_fleet([])
        with self.assertRaises(AN.Fail) as cm:
            AN.cmd_up(mock.Mock(nodes=0, force=False))
        self.assertIn("at least", str(cm.exception))

    def test_story_20_7_a_missing_program_is_a_fail(self):
        with self.assertRaises(AN.Fail):
            AN.run(["agc-addr-no-such-program-xyz"])

    def test_story_20_7_honest_address_is_in_its_own_v4_range_and_the_doc_says_so(self):
        h, hs, nodes = AN.honest_address(), AN.hostile_addresses(1)[0], AN.plan_addresses(12)
        self.assertNotIn(h["v4_range"], {hs["v4_range"]} | {n["v4_range"] for n in nodes})
        self.assertIn(ipaddress.ip_address(h["v6"]), ipaddress.ip_network(AN.SUPERNET_V6))
        self.assertNotIn(h["v6"], {n["v6"] for n in nodes} | {hs["v6"]})
        self.assertIn("shares the hostile /32", (HERE.parents[1] / "docs" / "operations" / "private-testnet.md").read_text())

    def test_story_20_7_up_sh_refuses_build_and_base_port_in_addr_mode_and_a_bare_mode(self):
        for argv in (["--mode", "addr", "--build"], ["--mode", "addr", "--base-port", "29000"], ["--mode"]):
            r = subprocess.run([str(HERE / "up.sh"), *argv], capture_output=True, text=True, timeout=60)
            self.assertNotEqual(r.returncode, 0, argv)
            self.assertIn("error:", r.stderr)
            self.assertNotIn("unbound", r.stderr)
        for argv in (["--mode"], ["--mode", "addr", "extra"]):
            r = subprocess.run([str(HERE / "down.sh"), *argv], capture_output=True, text=True, timeout=60)
            self.assertNotEqual(r.returncode, 0, argv)
            self.assertIn("usage", r.stderr)


class Story207Fleet(unittest.TestCase):
    def test_story_20_7_a_fleet_report_is_the_sum_of_its_containers(self):
        reps = [{"sessions_opened": 8, "attacker_ids": 2, "pool_size": 100, "reserved_sessions": 30}, {"sessions_opened": 8, "attacker_ids": 2}]
        m = AN.merge_fleet(reps)
        self.assertEqual(m["sessions_opened"], 16)
        self.assertEqual(m["attacker_ids"], 4)
        self.assertEqual(m["pool_size"], 100)
        self.assertEqual(m["fleet"]["containers"], 2)

    def test_story_20_7_tool_argv_dials_from_the_containers_own_address(self):
        v = {"pk": "ab" * 32, "v4": "10.249.0.1", "config": "/x/config.toml"}
        h = AN.hostile_addresses(1)[0]
        a = AN.tool_argv(v, h, ["session-fill", "--samples", "3"])
        self.assertEqual(a[a.index("--listen-ip") + 1], h["v4"])
        self.assertIn("--target-config", a)
        self.assertNotIn("--target-config", AN.tool_argv(v, h, ["stream-pin"]))


class Story207DefaultMode(unittest.TestCase):
    def test_story_20_7_up_sh_default_mode_is_loopback_and_the_dispatch_precedes_every_effect(self):
        s = (HERE / "up.sh").read_text()
        self.assertIn("MODE=loopback", s)
        self.assertLess(s.index('case "$MODE" in'), s.index('"$SCRIPTS/down.sh"'))
        self.assertLess(s.index('case "$MODE" in'), s.index('MONEROD_BIN="$('))

    def test_story_20_7_up_sh_refuses_an_unknown_mode_and_extra_options_in_addr_mode_without_side_effects(self):
        for argv in (["--mode", "bogus"], ["--mode", "addr", "--prune", "1"], ["--mode", "addr", "--host-plan", "x"]):
            r = subprocess.run([str(HERE / "up.sh"), *argv], capture_output=True, text=True, timeout=60)
            self.assertNotEqual(r.returncode, 0, argv)
            self.assertIn("error:", r.stderr)

    def test_story_20_7_down_sh_mode_must_be_addr(self):
        r = subprocess.run([str(HERE / "down.sh"), "--mode", "loopback"], capture_output=True, text=True, timeout=60)
        self.assertNotEqual(r.returncode, 0)

    def test_story_20_7_no_node_file_changes_with_the_mode(self):
        r = subprocess.run(["git", "-C", str(HERE.parents[1]), "status", "--short", "node"], capture_output=True, text=True)
        self.assertEqual(r.stdout.strip(), "")


class Story207OtherAddress(unittest.TestCase):
    def test_story_20_7_honest_peer_on_another_address_must_be_served(self):
        ok = {"samples": 20, "failures": 0, "last_error": None}
        self.assertEqual(AN.other_address_reds(ok), [])
        # negative controls: nothing sampled, a failed sample, a missing report
        self.assertTrue(AN.other_address_reds(None))
        self.assertTrue(AN.other_address_reds({"samples": 0, "failures": 0}))
        self.assertTrue(AN.other_address_reds({**ok, "failures": 3, "last_error": "refused"}))


if __name__ == "__main__":
    unittest.main()
