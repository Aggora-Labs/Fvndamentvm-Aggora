"""Story 22.25: the launcher's pure parts in address mode (no network, no docker, no binary). `python3 -m unittest testnet/scripts/test_story_22_25.py`."""
import collections
import ipaddress
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import addr_net as AN  # noqa: E402
import spy_run as S  # noqa: E402


def record(nodes: int = 10) -> dict:
    plan = AN.plan_addresses(nodes)
    return {"ports": dict(AN.PORTS), "node": [{**x, "dir": f"/d/node{x['i']}", "pk": f"{x['i']:064x}", "host_grpc": 29600 + x["i"],
                                               "http": f"http://{x['v4']}:28112"} for x in plan]}


def report(right_payments: int, right_blocks: int) -> dict:
    def kind(right, items):
        return {"items": items, "heard": items, "right": right, "share_right": right / items, "false_attributions": items - right,
                "baseline_chance": 0.1, "baseline_all_relay_at_once": 0.1, "control_shuffled_origins": 0.099, "control_oracle": 1.0,
                "median_lead_of_first_over_second_ns": 5_000_000}
    return {"payments": kind(right_payments, 120), "blocks": kind(right_blocks, 30)}


def run_record(seed: int) -> dict:
    return {"spy_address": "10.247.0.10", "seed": seed, "payments_submitted": 120, "payment_states_after_the_run": {"included": 120},
            "address_checks_after": {"no_loopback": [], "planned_ranges": []}}


class Story2225(unittest.TestCase):
    def test_story_22_25_the_address_plan_reaches_every_node_from_the_spys_own_address(self):
        net = S.AddrNet(record())
        spy = S.spy_address()
        others = AN.plan_addresses(AN.PLAN["max_nodes"]) + AN.hostile_addresses(AN.PLAN["max_fleet"]) + [AN.honest_address()]
        self.assertNotIn(spy["v4"], {x["v4"] for x in others})
        self.assertNotIn(spy["v6"], {x["v6"] for x in others})
        self.assertNotIn(spy["v4_range"], {x["v4_range"] for x in others})
        self.assertIn(ipaddress.ip_address(spy["v4"]), ipaddress.ip_network(AN.SUPERNET_V4))      # one bridge: no routing needed
        argv = S.spy_container_argv(net, Path("/w/spy"), Path("/w/spy/log"), Path("/w/spy/stop"), 3000)
        targets = [argv[i + 1] for i, x in enumerate(argv) if x == "--node"]
        self.assertEqual(targets, [f"{i:064x}@/ip4/{x['v4']}/tcp/{AN.PORTS['p2p']}" for i, x in enumerate(AN.plan_addresses(10))])
        for t in targets:
            self.assertTrue(ipaddress.ip_address(t.split("/")[2]).is_private)       # inside the tool's test ranges (RFC 1918)
        self.assertEqual(argv[argv.index("--listen-ip") + 1], spy["v4"])
        self.assertLess(argv.index("--listen-ip"), argv.index("spy"))               # a global option of the tool
        self.assertEqual(argv[argv.index("--ip") + 1], spy["v4"])
        self.assertEqual([net.nodes[i]["grpc"] for i in (0, 9)], [29600, 29609])

    def test_story_22_25_the_spy_container_is_ours_and_sees_only_its_own_directory(self):
        argv = S.spy_container_argv(S.AddrNet(record()), Path("/w/spy"), Path("/w/spy/log"), Path("/w/spy/stop"), 3000)
        name = argv[argv.index("--name") + 1]
        self.assertTrue(AN.is_ours(name, argv[argv.index("--label") + 1].split("=")[1]))
        mounts = [argv[i + 1] for i, x in enumerate(argv) if x == "-v"]
        self.assertEqual(sorted(m.split(":")[1] for m in mounts), ["/agc/bin/agc_hostile_peer", "/w/spy"])
        self.assertNotIn("--cap-add", argv)
        self.assertNotIn("--privileged", argv)

    def test_story_22_25_the_leftover_check_names_a_spy_container_left_behind(self):
        name = S.spy_address()["name"]
        self.assertEqual(AN.check_no_leftovers([name, "lead-desk-x"], []), [f"container {name} is left"])
        self.assertEqual(AN.check_no_leftovers(["lead-desk-x"], ["bridge"]), [])
        removed = []
        with mock.patch.object(AN, "our_container_names", return_value=[name]), mock.patch.object(AN, "rm_container", removed.append), \
                mock.patch.object(AN, "rm_network"), mock.patch.object(AN, "all_prefixed", return_value=([name], [])), \
                mock.patch.object(AN, "RUN", Path(tempfile.mkdtemp())):
            with self.assertRaisesRegex(AN.Fail, f"{name} is left"):       # the teardown removes it, and a survivor is a failure
                AN.cmd_down(None)
        self.assertEqual(removed, [name])

    def test_story_22_25_the_origin_assignment_is_seeded_and_recorded(self):
        def assign(seed):
            paying, mining = S.assign_origins(120, 30, 10, seed)        # what run() calls
            payments = [{"id": f"p{i}", "origin": o, "file": "/x"} for i, o in enumerate(paying)]
            blocks = [{"origin": o, "id": None} for o in mining]
            return S.truth_doc(10, payments, blocks)
        one = assign(22251)
        self.assertEqual(one, assign(22251))
        self.assertNotEqual(one["payments"], assign(22252)["payments"])
        self.assertNotEqual(one["planned_block_origins"], assign(22253)["planned_block_origins"])
        self.assertEqual(set(collections.Counter(p["origin"] for p in one["payments"]).values()), {12})
        self.assertEqual(len(json.loads(json.dumps(one))["planned_block_origins"]), 30)

    def test_story_22_25_the_peer_graph_is_read_from_each_nodes_connections(self):
        plan = AN.plan_addresses(4)
        spy = S.spy_address()["v4"]
        port = AN.PORTS["p2p"]
        per_node = {plan[0]["name"]: [(plan[0]["v4"], port, plan[1]["v4"], 5), (plan[0]["v4"], port, spy, 6), (plan[0]["v4"], 28111, "10.240.0.1", 7)],
                    plan[1]["name"]: [(plan[1]["v4"], 5, plan[0]["v4"], port), (plan[1]["v4"], port, "10.245.0.10", 9)]}
        got = S.peer_graph(per_node, plan, port)
        self.assertEqual(got["0"], {"nodes": [1], "spy": True, "others": []})
        self.assertEqual(got["1"], {"nodes": [0], "spy": False, "others": ["10.245.0.10"]})
        self.assertEqual(got["2"], {"nodes": [], "spy": False, "others": []})

    def test_story_22_25_the_comparison_is_computed_from_the_result_files(self):
        d = Path(tempfile.mkdtemp())
        (d / "loop.json").write_text(json.dumps(report(119, 30)))
        runs = []
        for name, right in (("run1", (120, 30)), ("run2", (108, 27)), ("run3", (114, 30))):
            (d / name).mkdir()
            (d / name / "report.json").write_text(json.dumps(report(*right)))
            (d / name / "run.json").write_text(json.dumps(run_record(len(runs))))
            runs.append(str(d / name))
        with mock.patch("builtins.print") as printed:
            S.run_compare(type("A", (), {"compare": str(d / "loop.json"), "runs": runs, "out": str(d / "c.json")}))
        got = json.loads((d / "c.json").read_text())
        self.assertEqual(got["payments"]["difference_points_by_run"], [0.8, -9.2, -4.2])
        self.assertEqual(got["payments"]["difference_points_pooled"], -4.2)
        self.assertEqual((got["blocks"]["address_share_min"], got["blocks"]["address_share_max"]), (0.9, 1.0))
        table = printed.call_args.args[0]
        self.assertIn("**119 / 120 (99.2 %)** | **120 / 120 (100.0 %)** | **108 / 120 (90.0 %)**", table)
        self.assertIn("control: oracle | 100.0 % | 100.0 %", table)
        (d / "run3" / "run.json").write_text(json.dumps(run_record(0)))      # the seed of run1: the command itself must refuse, and write nothing
        with self.assertRaisesRegex(ValueError, "seed of run1"):
            S.run_compare(type("A", (), {"compare": str(d / "loop.json"), "runs": runs, "out": str(d / "d.json")}))
        self.assertFalse((d / "d.json").exists())

    def test_story_22_25_fewer_than_three_runs_or_a_missing_control_is_refused(self):
        with self.assertRaisesRegex(ValueError, "at least 3"):
            S.compare(report(119, 30), [("run1", report(1, 1)), ("run2", report(1, 1))])
        broken = report(119, 30)
        del broken["blocks"]["control_oracle"]
        with self.assertRaises(KeyError):
            S.compare(report(119, 30), [("a", report(1, 1)), ("b", report(1, 1)), ("c", broken)])

    def test_story_22_25_the_address_report_changes_no_figure_and_says_what_it_does_not_show(self):
        scored = {**report(100, 20), "does_not_show": ["one machine, loopback"], "relay_policy": {"policy": "flood"}}
        got = S.addr_report(scored)
        self.assertEqual({k: got[k] for k in ("payments", "blocks", "relay_policy")}, {k: scored[k] for k in ("payments", "blocks", "relay_policy")})
        text = " ".join(got["does_not_show"])
        self.assertNotIn("loopback", text)
        for words in ("no real latency", "fraction", "22.19", "I-9", "Ege"):
            self.assertIn(words, text)

    def test_story_22_25_a_repeated_partial_loopback_or_red_run_is_not_compared(self):
        good = [("a", run_record(1)), ("b", run_record(2))]
        S.check_runs(good + [("c", run_record(3))])
        loopback = run_record(3)
        del loopback["spy_address"]
        for words, bad in (("seed of a", run_record(1)), ("not an address-mode", loopback),
                           ("partial", {**run_record(3), "payment_states_after_the_run": {"included": 119, "pooled": 1}}),
                           ("unlike runs", {**run_record(3), "sha256": {"agc_node": "another build"}}),
                           ("address checks", {**run_record(3), "address_checks_after": {"no_loopback": ["x"], "planned_ranges": []}})):
            with self.assertRaisesRegex(ValueError, words):
                S.check_runs(good + [("c", bad)])

    def test_story_22_25_a_blind_node_or_an_unplanned_peer_stops_the_run(self):
        fine = {"nodes": [1], "spy": True, "others": []}
        self.assertEqual(S.graph_failures({"0": fine}), [])
        got = S.graph_failures({"0": {**fine, "spy": False}, "1": {**fine, "others": ["10.245.0.10"]}})
        self.assertEqual(len(got), 2)
        self.assertIn("node 0 holds no connection", got[0])
        self.assertIn("node 1 holds unplanned peers", got[1])
        self.assertEqual(S.graph_failures({"0": {**fine, "nodes": []}}), ["node 0 holds no connection to another node"])

    def test_story_22_25_the_loopback_command_line_is_unchanged(self):
        net = type("N", (), {"n": 2, "nodes": [{"p2p": 100}, {"p2p": 101}], "pk": lambda self, i: f"k{i}"})()
        self.assertEqual(S.spy_argv("t", net, "L", "S", 3000), ["t", "spy", "--node", "k0@/ip4/127.0.0.1/tcp/100", "--node", "k1@/ip4/127.0.0.1/tcp/101",
                                                               "--log", "L", "--stop-file", "S", "--poll-ms", "3000", "--max-secs", "1800"])


if __name__ == "__main__":
    unittest.main()
