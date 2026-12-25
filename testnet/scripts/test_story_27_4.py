#!/usr/bin/env python3
"""Story 27.4: unit tests of newcomer_join.py: the plan of the attack, the stated bound, the verdict and its NOT RUN rule, the order of a run and the
teardown. No docker, no node: every call that would start something is replaced.   python3 testnet/scripts/test_story_27_4.py"""
import collections
import contextlib
import io
import ipaddress
import json
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import newcomer_join as J  # noqa: E402

N = J.numbers()
BOUND = J.stated_bound(N, J.CFG["chain"])


def attack_reading(**over):
    r = {"name": "three-networks", "networks": 3, "attacked": [0, 1, 2], "bound_s": 700, "floor": 356, "full": 367, "control": "PASS", "attackers_running": True,
         "places_before_the_newcomer": {0: 375, 1: 375, 2: 375},
         "held": {str(t): {"samples": 5, "min": 375, "median": 375, "max": 375} for t in (0, 1, 2)}, "newcomer": {"http_up_s": 2.0, "synced_s": 9.0}}
    r.update(over)
    return r


def with_median(value, contact="1"):
    held = attack_reading()["held"]
    held[contact] = {**held[contact], "median": value}
    return held


class Story274Plan(unittest.TestCase):
    def test_story_27_4_the_limits_are_the_ones_the_source_states(self):
        self.assertEqual(N["network_share"] * 4, N["max_inbound"])
        self.assertLess(N["reaper_soft_limit"], N["max_inbound"])
        self.assertEqual(BOUND["bound_s"], J.CFG["contacts"] * N["refresh_s"] + N["TIP_TIMEOUT"] + J.CFG["chain"] * N["PER_BLOCK_BUDGET"] + N["SYNC_SLACK"])
        self.assertIn(f"{BOUND['bound_s']} s", BOUND["text"])

    def test_story_27_4_each_attacking_network_can_reach_its_share_on_each_attacked_contact(self):
        for r in J.RUNS:
            hosts = J.hostile_plan(r["networks"], r["attacked"])
            self.assertEqual(len(hosts), r["networks"] * len(r["attacked"]) * J.CFG["addresses_per_network"])
            self.assertEqual(len({h["v4"] for h in hosts}), len(hosts), "one address a container")
            self.assertEqual(len({h["name"] for h in hosts}), len(hosts))
            self.assertEqual(len({h["v4_range"] for h in hosts}), r["networks"], "as many /16s as the run says")
            per_net = collections.Counter((h["network"], h["target"]) for h in hosts)
            for count in per_net.values():
                self.assertGreaterEqual(count * N["per_ip"], N["network_share"])
            per_24 = collections.Counter((h["target"], str(ipaddress.ip_network(h["v4"] + "/24", strict=False))) for h in hosts)
            for count in per_24.values():
                self.assertLessEqual(count * N["per_ip"], N["per_ip"] * N["range_addresses"], "the /24 cap would stop the network short of its share")
        self.assertEqual({h["target"] for h in J.hostile_plan(4, [0])}, {0})

    def test_story_27_4_no_attacker_shares_a_range_with_a_first_contact_or_the_newcomer(self):
        honest = {J.AN.node_addresses(i)["v4_range"] for i in range(J.CFG["contacts"])}
        spec = J.newcomer_spec(0, Path("/x/agc-addr/run"))
        newcomer = J.AN.v4_range_of(spec["v4"])
        attackers = {h["v4_range"] for h in J.hostile_plan(4, [0, 1, 2])}
        self.assertNotIn(newcomer, honest)
        self.assertFalse(attackers & (honest | {newcomer}))
        self.assertNotEqual(spec["v4"], J.newcomer_spec(1, Path("/x"))["v4"])
        for h in J.hostile_plan(4, [0, 1, 2]):
            self.assertIn(ipaddress.ip_address(h["v4"]), ipaddress.ip_network(J.AN.SUPERNET_V4))

    def test_story_27_4_three_networks_leave_places_free_and_four_fill_the_node(self):
        self.assertEqual(J.planned_places(N, 3), 3 * N["network_share"])
        self.assertLess(J.planned_places(N, 3), N["max_inbound"] - 100)
        self.assertEqual(J.planned_places(N, 4), N["max_inbound"] - 2)
        self.assertGreater(J.floor_places(N, 3), 2 * N["network_share"], "two networks' worth is not three networks")
        self.assertLessEqual(J.floor_places(N, 4), N["reaper_soft_limit"], "a full node is reaped to the soft limit, which is still the attack")
        self.assertGreater(J.floor_places(N, 4), J.floor_places(N, 3))


class Story274Refill(unittest.TestCase):
    """The redial: a full node closes places of the largest sources at a pool refresh, and the hostile tool does not dial again by itself."""

    def setUp(self):
        self.hosts = [h for h in J.hostile_plan(4, [0])]
        self.started = {h["name"]: 0.0 for h in self.hosts}

    def pick(self, counts, now=1000.0):
        return J.to_replace(counts, self.hosts, self.started, now, J.full_places(N, 4), N["per_ip"])

    def test_story_27_4_a_reaped_contact_gets_its_poorest_attacker_replaced_and_a_full_one_does_not(self):
        reaped = {h["v4"]: 25 for h in self.hosts}
        reaped[self.hosts[5]["v4"]] = 24
        self.assertLess(sum(reaped.values()), N["max_inbound"] - 90)
        self.assertEqual(self.pick(reaped)["name"], self.hosts[5]["name"])
        self.assertIsNone(self.pick({h["v4"]: 31 for h in self.hosts}))
        self.assertIsNone(self.pick(reaped, now=J.CFG["refill_grace_s"] - 1), "a container that has just started is still dialling")

    def test_story_27_4_the_replacement_takes_the_place_of_the_old_process(self):
        held = mock.Mock()
        held.by_source.return_value = {0: {h["v4"]: 25 for h in self.hosts[1:]}}
        procs = [(h, f"old{k}") for k, h in enumerate(self.hosts)]
        stopped = []
        refill = J.Refill(held, procs, lambda which: [(which[0], "new")], J.full_places(N, 4), N["per_ip"])
        refill.started = self.started
        def stop(which):
            self.assertTrue(refill.lock.locked(), "the check that the attackers are running must wait for the replacement")
            stopped.extend(which)

        with mock.patch.object(J.CL, "stop_attack", stop):
            refill.step()
        self.assertEqual((stopped, procs[0][1], refill.replaced), ([(self.hosts[0], "old0")], "new", 1))
        self.assertEqual([p for _h, p in procs[1:]], [f"old{k}" for k in range(1, len(self.hosts))])


class Story274Verdict(unittest.TestCase):
    def word(self, **over):
        return J.verdict(attack_reading(**over))["verdict"]

    def test_story_27_4_joined_under_the_stated_attack_passes(self):
        self.assertEqual(self.word(), "PASS")

    def test_story_27_4_late_or_never_fails(self):
        self.assertEqual(self.word(newcomer={"http_up_s": 2.0, "synced_s": 700.5}), "FAIL")
        self.assertEqual(self.word(newcomer={"http_up_s": 2.0, "synced_s": None}), "FAIL")

    def test_story_27_4_attackers_that_held_nothing_are_not_run(self):
        nothing = {str(t): {"samples": 5, "min": 0, "median": 0, "max": 0} for t in (0, 1, 2)}
        for held in (nothing, {}, with_median(0)):
            for synced in (9.0, None):
                got = J.verdict(attack_reading(held=held, floor=0, newcomer={"http_up_s": 2.0, "synced_s": synced}))
                self.assertEqual(got["verdict"], "NOT RUN", (held, synced))
                self.assertIn("held nothing", got["reasons"][0])

    def test_story_27_4_a_weaker_attack_cannot_pass_but_can_fail(self):
        self.assertEqual(self.word(held=with_median(355)), "NOT RUN")
        self.assertEqual(self.word(held=with_median(356)), "PASS")
        self.assertEqual(self.word(held=with_median(100), newcomer={"http_up_s": 2.0, "synced_s": None}), "FAIL")

    def test_story_27_4_an_attack_not_at_full_strength_when_the_newcomer_started_cannot_pass(self):
        before = {0: 375, 1: 366, 2: 375}
        self.assertEqual(self.word(places_before_the_newcomer=before), "NOT RUN")
        self.assertEqual(self.word(places_before_the_newcomer={**before, 1: 367}), "PASS")
        self.assertEqual(self.word(places_before_the_newcomer={0: 375, 2: 375}), "NOT RUN")
        self.assertEqual(self.word(places_before_the_newcomer=before, newcomer={"http_up_s": 2.0, "synced_s": None}), "FAIL")

    def test_story_27_4_attackers_that_ended_early_are_not_run(self):
        self.assertEqual(self.word(attackers_running=False), "NOT RUN")

    def test_story_27_4_an_attack_run_without_a_passing_control_is_not_run(self):
        for control in ("FAIL", "NOT RUN", None):
            self.assertEqual(self.word(control=control), "NOT RUN", control)

    def test_story_27_4_a_newcomer_that_never_started_is_not_run(self):
        self.assertEqual(self.word(newcomer={"http_up_s": None, "synced_s": None}), "NOT RUN")
        self.assertEqual(self.word(newcomer=None), "NOT RUN")

    def test_story_27_4_the_run_without_attackers_is_judged_on_the_time_alone(self):
        alone = {"name": "no-attackers", "networks": 0, "attacked": [], "bound_s": 700, "newcomer": {"http_up_s": 2.0, "synced_s": 9.0}}
        self.assertEqual(J.verdict(alone)["verdict"], "PASS")
        self.assertEqual(J.verdict({**alone, "newcomer": {"http_up_s": 2.0, "synced_s": None}})["verdict"], "FAIL")

    def test_story_27_4_exit_status(self):
        self.assertEqual(J.exit_status(["PASS", "PASS", "PASS"]), 0)
        self.assertEqual(J.exit_status(["PASS", "NOT RUN", "PASS"]), 2)
        self.assertEqual(J.exit_status(["PASS", "NOT RUN", "FAIL"]), 1)
        self.assertEqual(J.exit_status([]), 2)

    def test_story_27_4_held_summary_reads_the_median_and_does_not_count_a_missed_sample_as_nothing(self):
        got = J.held_summary([{0: 100, 1: 7}, {0: 300}, {0: 200}], [0, 1, 2])
        self.assertEqual(got["0"], {"samples": 3, "min": 100, "median": 200, "max": 300})
        self.assertEqual(got["1"]["samples"], 1)
        self.assertEqual(got["2"], {"samples": 0, "min": 0, "median": 0, "max": 0})

    def test_story_27_4_held_counts_only_the_attackers_of_that_contact(self):
        hosts = J.hostile_plan(3, [0, 1])
        contacts = [{"name": "agc-addr-node0"}, {"name": "agc-addr-node1"}]
        own = next(h for h in hosts if h["target"] == 0)["v4"]
        other = next(h for h in hosts if h["target"] == 1)["v4"]
        port = J.AN.PORTS["p2p"]
        conns = [("10.240.0.10", port, own, 4000), ("10.240.0.10", port, other, 4001), ("10.240.0.10", port, "10.241.0.11", 4002),
                 ("10.240.0.10", 5000, own, port)]

        def ss(name, established=False):
            if name.endswith("node1"):
                raise J.AN.Fail("gone")
            return conns

        with mock.patch.object(J.AN, "ss_of", ss):
            self.assertEqual(J.Held(contacts, hosts).one(), {0: 1})


def fake_nodes():
    return [{**J.AN.node_addresses(i), "pk": f"{i:064x}", "dir": f"/nowhere/agc-addr/node{i}", "grpc": "x", "config": "c"} for i in range(4)]


class Story274Run(unittest.TestCase):
    def run_one(self, r, held_per_contact, synced=9.0, mem=64_000):
        """`run_one` with every container and process replaced; returns (what it returned, the calls in order)."""
        calls, nodes = [], fake_nodes()

        class Proc:
            def poll(self):
                return None

        def ss(name, established=False):
            t = int(name[-1])
            mine = [h["v4"] for h in J.hostile_plan(r["networks"], r["attacked"]) if h["target"] == t]
            return [("10.240.0.10", J.AN.PORTS["p2p"], mine[k % len(mine)], 1000 + k) for k in range(held_per_contact if mine else 0)]

        def join(spec, named, target, bound_s):
            calls.append(("join", spec["name"], [c["name"] for c in named], target, bound_s))
            return {"http_up_s": 2.0, "synced_s": synced, "connected_s": {}, "refused_by": {}}

        def start(contacts, hosts, per_address, hold_s):
            calls.append(("attack", len(hosts), per_address, hold_s))
            return [(h, Proc()) for h in hosts]

        patches = [(J.AN, "cmd_up", lambda a: calls.append(("up", a.nodes)) or 0), (J.AN, "read_record", lambda: {"node": nodes}),
                   (J.AN, "rm_container", lambda n: calls.append(("rm", n))), (J.AN, "mine", lambda node, blocks: calls.append(("mine", blocks))),
                   (J.AN, "single_tip", lambda contacts, t: "tip"), (J.AN, "mem_available_mb", lambda: mem), (J.AN, "ss_of", ss), (J, "join", join),
                   (J, "start_attack", start), (J, "arm", lambda procs, attacked: calls.append(("armed",)) or {}),
                   (J.CL, "stop_attack", lambda procs: calls.append(("stop", len(procs)))), (J.CL, "network_log", lambda node: "")]
        with contextlib.ExitStack() as stack:
            for target, name, new in patches:
                stack.enter_context(mock.patch.object(target, name, new))
            stack.enter_context(mock.patch.dict(J.CFG, {"sample_every_s": 0.01, "fill_wait_s": 0.05}))
            out = J.run_one(r, N, BOUND, "PASS", False)
        return out, calls

    def test_story_27_4_the_attack_is_armed_before_the_newcomer_and_the_fourth_node_is_not_in_the_network(self):
        out, calls = self.run_one(J.RUNS[1], 375)
        kinds = [c[0] for c in calls]
        self.assertLess(kinds.index("armed"), kinds.index("join"))
        self.assertIn(("rm", "agc-addr-node3"), calls)
        self.assertEqual(kinds[-1], "stop")
        self.assertEqual(calls[kinds.index("join")][2:], (["agc-addr-node0", "agc-addr-node1", "agc-addr-node2"], "tip", BOUND["bound_s"]))
        self.assertGreater(calls[kinds.index("attack")][3], 2 * BOUND["bound_s"], "the attackers must outlast both newcomers")
        self.assertEqual(J.verdict({**J.RUNS[1], **out, "bound_s": BOUND["bound_s"]})["verdict"], "PASS")

    def test_story_27_4_an_attack_that_holds_nothing_reads_not_run_through_the_whole_run(self):
        out, _calls = self.run_one(J.RUNS[1], 0)
        self.assertEqual(J.verdict({**J.RUNS[1], **out, "bound_s": BOUND["bound_s"]})["verdict"], "NOT RUN")

    def test_story_27_4_the_full_one_is_recorded_with_a_newcomer_that_names_it_alone(self):
        out, calls = self.run_one(J.RUNS[2], J.planned_places(N, 4))
        joins = [c for c in calls if c[0] == "join"]
        self.assertEqual([len(c[2]) for c in joins], [3, 1])
        self.assertEqual(joins[1][2], ["agc-addr-node0"])
        self.assertFalse(out["full_one"]["judged"])
        self.assertIn("newcomer_naming_it_alone", out["full_one"])
        # recorded, not judged: the verdict is the same whatever the full one did
        r = {**J.RUNS[2], **out, "bound_s": BOUND["bound_s"]}
        r["full_one"]["newcomer_naming_it_alone"]["synced_s"] = None
        self.assertEqual(J.verdict(r)["verdict"], "PASS")

    def test_story_27_4_too_little_memory_starts_no_attacker(self):
        with self.assertRaises(J.AN.Fail):
            self.run_one(J.RUNS[1], 375, mem=100)

    def run_all(self, run_one, existing=()):
        said, torn = [], []
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / "r.json"
            with mock.patch.object(J, "run_one", lambda *a: run_one(out, *a)), mock.patch.object(J.M, "teardown", lambda: torn.append(1)), \
                    mock.patch.object(J.AN, "all_prefixed", lambda: (list(existing), [])), mock.patch.object(J.AN, "say", said.append), \
                    mock.patch.object(J.AN, "run", lambda *a, **k: mock.Mock(stdout="abc\n")):
                code = J.run_all(out, False)
            return code, json.loads(out.read_text()), said, torn

    def test_story_27_4_the_bound_is_said_and_written_before_each_run_and_a_broken_run_is_torn_down(self):
        seen = []

        def broken(out, r, *_a):
            seen.append(json.loads(out.read_text())["runs"][r["name"]])
            raise J.AN.Fail(f"no network at {Path.home()}/scratch")

        code, doc, said, torn = self.run_all(broken)
        self.assertEqual([x["bound_s"] for x in seen], [BOUND["bound_s"]] * 3)
        self.assertEqual({x["verdict"] for x in seen}, {"NOT RUN"})
        self.assertEqual([s.split(":")[0] for s in said if "BOUND, stated before the run" in s], [r["name"] for r in J.RUNS])
        self.assertEqual(len(torn), 3)
        self.assertEqual(code, 2)
        self.assertEqual({x["verdict"] for x in doc["runs"].values()}, {"NOT RUN"})
        self.assertNotIn(str(Path.home()), json.dumps(doc))
        self.assertIn("sync stream places", doc["not_held_by_the_attack"])

    def test_story_27_4_the_run_without_attackers_is_the_control_of_the_other_two(self):
        def fine(_out, r, n, bound, control, force):
            return {"control": control, "floor": 1, "full": 1, "places_before_the_newcomer": {t: 400 for t in r["attacked"]}, "attackers_running": True,
                    "newcomer": {"http_up_s": 1.0, "synced_s": 5.0},
                    "held": {str(t): {"median": 400} for t in r["attacked"]}}

        code, doc, _said, torn = self.run_all(fine)
        self.assertEqual((code, len(torn)), (0, 3))
        self.assertEqual([x.get("control") for x in doc["runs"].values()], [None, "PASS", "PASS"])

    def test_story_27_4_without_the_hostile_tool_nothing_starts(self):
        with mock.patch.object(J.AN, "EX", Path("/nowhere")), mock.patch.object(J, "run_all", lambda *a: self.fail("started")), \
                mock.patch.object(J.signal, "signal"), contextlib.redirect_stderr(io.StringIO()) as err:
            self.assertEqual(J.main([]), 2)
        self.assertIn("agc_hostile_peer is missing", err.getvalue())

    def test_story_27_4_a_network_that_is_not_ours_to_start_over_is_left_alone(self):
        with self.assertRaises(J.AN.Fail):
            self.run_all(lambda *a: self.fail("a run started"), existing=["agc-addr-node0"])

    def test_story_27_4_the_newcomer_names_its_contacts_in_a_seeds_file_and_is_removed_however_it_ends(self):
        contacts = fake_nodes()[:3]
        removed, started = [], []
        with tempfile.TemporaryDirectory() as d:
            spec = J.newcomer_spec(0, Path(d))

            def fresh(n):
                (Path(n["dir"]) / "localnet" / "config").mkdir(parents=True)
                return {**n, "pk": "ff" * 32}

            def seeds():
                return (Path(spec["dir"]) / "localnet" / "config" / "seeds.toml").read_text()

            common = [mock.patch.object(J.CL, "fresh_identity", fresh), mock.patch.object(J.AN, "rm_container", removed.append),
                      mock.patch.object(J.CL, "network_log", lambda n: ""), mock.patch.object(J.AN, "node_args", lambda n, seed: started.append(seed) or [])]
            with contextlib.ExitStack() as stack:
                for p in common:
                    stack.enter_context(p)
                port = J.AN.PORTS["p2p"]
                with mock.patch.object(J.AN, "run_node_container", lambda n, args: None), mock.patch.object(J.AN, "http_tip", lambda ip, timeout=3: {"hash": "tip"}), \
                        mock.patch.object(J.AN, "ss_of", lambda name, established=False: [("x", 1, contacts[1]["v4"], port)]):
                    got = J.join(spec, contacts, "tip", 30)
                text = seeds()
                self.assertEqual(started, [None], "no seed on the command line: the file alone names them")
                self.assertTrue(text.startswith("peer_seeds = ["))
                self.assertEqual(json.loads(text.split("=", 1)[1]), [J.CL.named(c) for c in contacts])
                self.assertEqual(list(got["connected_s"]), ["agc-addr-node1"])
                self.assertIsNotNone(got["synced_s"])
                self.assertEqual(removed, [spec["name"]])
                spec = J.newcomer_spec(1, Path(d))
                with mock.patch.object(J.AN, "run_node_container", side_effect=J.AN.Fail("no")), self.assertRaises(J.AN.Fail):
                    J.join(spec, contacts, "tip", 30)
                self.assertEqual(removed[-1], spec["name"])


if __name__ == "__main__":
    unittest.main()
