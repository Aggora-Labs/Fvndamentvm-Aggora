#!/usr/bin/env python3
"""Story 27.6: the two-machine session's judges, and its flow with stand-ins for the node and the leg. No agc_node, no docker, no ssh.
python3 -m unittest testnet/scripts/test_story_27_6.py"""
import argparse
import contextlib
import io
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import addr_net as AN  # noqa: E402
import attack_matrix as M  # noqa: E402
import connection_legs as CL  # noqa: E402
import gate_chain_external as GX  # noqa: E402
import hostplan as HP  # noqa: E402
import link_shaper as LS  # noqa: E402
import two_host_session as T  # noqa: E402

PEER = {"pk": "ab" * 32, "node_id": "cd" * 13, "v4": "192.0.2.7", "grpc": "127.0.0.1:30200", "http": "http://127.0.0.1:30201"}
NAMED = f"2026-01-01 Peer connection for node '{PEER['node_id']}' transitioned from Connecting to Connected"


# A leg with no two-machine mode: no real one is left, and the session still has to plan one, never run it and say why.
UNBUILT = {"name": "unbuilt-2h", "matrix": None, "minutes": 0, "what": "a leg with no two-machine mode", "not_run": "no two-machine mode yet: not built"}


def machine(**over):
    return {"cores": 8, "load1": 0.5, "mem_available_mb": 16000, "busy": [], "sessions": [], "ports_in_use": [], "head": "a" * 40,
            "sha256": {"agc_node": "1", "agc_miner": "2", "agc_hostile_peer": "3"}, "containers": [], "networks": [], "image": True, "docker_error": None,
            "require_file_present": False, "tmux": True, **over}


class Plan(unittest.TestCase):
    def test_story_27_6_twelve_runs_leg_by_leg_baseline_first_and_none_left_out(self):
        plan = T.planned([x["name"] for x in T.LEGS], list(T.PROFILES))
        self.assertEqual(len(plan), 12)
        self.assertEqual([p["profile"] for p in plan[:4]], ["LAN", "HOME", "THIN", "FAR"])
        self.assertEqual([p["id"] for p in plan if p["not_run"]], [])
        self.assertEqual({p["matrix"] for p in plan}, {"stream-pin", "gate-chain", "identity-churn"})
        self.assertEqual({p["leg"] for p in plan if p["console"]}, {"gate-chain-2h"})
        for p in plan:
            self.assertIn(p["profile"], T.LS.PROFILES)
            if p["matrix"]:
                self.assertTrue(M.takes_external_peer(M.row(p["matrix"])), p["matrix"])

    def test_story_27_6_an_unknown_leg_or_profile_is_refused(self):
        for legs, profiles in ((["stream-pin"], ["LAN"]), (["stream-pin-2h"], ["SLOW"]), ([], ["LAN"])):
            with self.assertRaises(T.Refused):
                T.planned(legs, profiles)

    def test_story_27_6_a_run_near_its_bound_is_run_twice_more_once(self):
        plan = T.planned(["stream-pin-2h"], ["THIN", "FAR"])
        self.assertEqual(T.with_repeats(plan, 0, 100.0, 275.0), plan)
        self.assertEqual(T.with_repeats(plan, 0, None, 275.0), plan)
        longer = T.with_repeats(plan, 0, 230.0, 275.0)
        self.assertEqual([p["id"] for p in longer], ["stream-pin-2h.THIN", "stream-pin-2h.THIN.again1", "stream-pin-2h.THIN.again2", "stream-pin-2h.FAR"])
        self.assertEqual(T.with_repeats(longer, 1, 270.0, 275.0), longer)

    def test_story_27_6_plan_starts_nothing(self):
        out = io.StringIO()
        with mock.patch.object(T.subprocess, "Popen", side_effect=AssertionError("started")), \
                mock.patch.object(T.subprocess, "run", side_effect=AssertionError("ran")), contextlib.redirect_stdout(out):
            self.assertEqual(T.main(["plan"]), 0)
        self.assertIn("two_host_session.py run", out.getvalue())
        self.assertNotIn("NOT RUN", out.getvalue())
        with mock.patch.object(T, "LEGS", [*T.LEGS, UNBUILT]), contextlib.redirect_stdout(out):
            self.assertEqual(T.main(["plan"]), 0)
        self.assertIn("NOT RUN", out.getvalue())


class Busy(unittest.TestCase):
    def test_story_27_6_a_busy_machine_is_refused_by_name(self):
        self.assertEqual(T.preflight_problems(machine(), machine(), False, None, 0.5), [])
        for over, word in (({"load1": 5.0}, "load 5.0"), ({"mem_available_mb": 900}, "900 MB"), ({"busy": ["xmrig (pid 7)"]}, "xmrig (pid 7)"),
                           ({"sessions": ["agc-h208"]}, "tmux session agc-h208")):
            for side in (0, 1):
                got = T.preflight_problems(*[machine(**over) if i == side else machine() for i in range(2)], False, None, 0.5)
                self.assertEqual(len(got), 1, got)
                self.assertIn("busy", got[0])
                self.assertIn(word, got[0])
        self.assertEqual(T.preflight_problems(machine(sessions=["mail"]), machine(), False, None, 0.5), [])

    def test_story_27_6_one_machine_is_judged_once_and_needs_the_room_of_both(self):
        need = T.victim_need_mb() + T.CFG["honest_need_mb"]
        short = machine(mem_available_mb=need - 1)
        self.assertEqual(len(T.preflight_problems(short, short, True, None, 0.5)), 1)
        self.assertEqual(T.preflight_problems(machine(mem_available_mb=need), machine(), True, None, 0.5), [])

    def test_story_27_6_each_missing_condition_refuses(self):
        for victim, honest, word in (
                (machine(containers=None, docker_error="no docker"), machine(), "docker cannot be read"),
                (machine(containers=["agc-addr-node0"]), machine(), "agc-addr-node0 is left"),
                (machine(image=False), machine(), "image"),
                (machine(sha256={"agc_node": "1"}), machine(), "agc_miner is not built"),
                (machine(), machine(sha256={}), "agc_node is not built"),
                (machine(), machine(sha256={"agc_node": "9"}), "binaries differ"),
                (machine(), machine(head="b" * 40), "not at one commit"),
                (machine(), machine(ports_in_use=[28110]), "port 28110 is in use")):
            got = T.preflight_problems(victim, honest, False, None, 0.5)
            self.assertTrue(any(word in x for x in got), (word, got))
        self.assertTrue(T.preflight_problems(machine(), machine(), False, "/x/free", 0.5))
        self.assertEqual(T.preflight_problems(machine(require_file_present=True), machine(), False, "/x/free", 0.5), [])

    def test_story_27_6_processes_are_read_by_program_not_by_text(self):
        procs = [(1, ["/usr/bin/xmrig", "-o", "x"]), (2, ["ssh", "host", "agc_miner"]), (3, ["bash", "-c", "cargo build"]),
                 (4, ["/usr/bin/python3", "-u", "testnet/scripts/pow_legs.py"]), (5, ["python3", "-m", "unittest", "x.py"]), (6, ["vim", "agc_node"]),
                 (7, ["python3", "two_host_session.py", "run"]), (8, ["python3", "-c", "print('agc_node')"]), (9, [])]
        self.assertEqual(T.busy_processes(procs, {7}), ["xmrig (pid 1)", "pow_legs.py (pid 4)", "unittest (pid 5)"])
        self.assertEqual(T.busy_processes(procs, {7}, ("vim",))[-1], "vim (pid 6)")

    def test_story_27_6_this_machine_s_own_probe_does_not_count_itself(self):
        procs, mine = T.read_processes()
        self.assertIn(os.getpid(), mine)
        self.assertIn(os.getppid(), mine)
        self.assertFalse([x for x in T.busy_processes(procs, mine) if f"(pid {os.getpid()})" in x])


class Judges(unittest.TestCase):
    def test_story_27_6_the_load_rule_needs_three_in_a_row_and_memory_once(self):
        w = T.LoadStop(6.0, 1500, 3)
        for load in (7, 7, 5, 7, 7):
            self.assertIsNone(w.add(0, load, 4000))
        self.assertIn("3 samples", w.add(0, 7, 4000))
        self.assertIn("1499", T.LoadStop(6.0, 1500, 3).add(0, 1, 1499))
        self.assertEqual(w.peak(), (7, 4000))

    def test_story_27_6_a_stopped_dead_or_bypassed_run_is_never_a_pass(self):
        leg = {"verdict": "pass", "reasons": ["ok"]}
        stats = {"fronts": [{"listen": "192.0.2.7:28110", "connections": 1, "to_node_bytes": 9, "from_node_bytes": 9}]}
        word = lambda *a: T.run_verdict(*a)["verdict"]      # noqa: E731
        self.assertEqual(word(leg, None, [], stats), "pass")
        self.assertEqual(word(leg, "stopped by the load rule", [], stats), "not_run")
        self.assertEqual(word(leg, None, ["the link shaper"], stats), "invalid")
        self.assertEqual(word(None, None, [], stats), "not_run")
        self.assertEqual(word(leg, None, [], {"fronts": [{"to_node_bytes": 9, "from_node_bytes": 0}]}), "invalid")
        self.assertEqual(word(leg, None, [], None), "invalid")
        self.assertEqual(word({"verdict": "fail"}, None, [], stats), "fail")
        self.assertNotIn("192.0.2.7", json.dumps(T.link_counts(stats)))

    def test_story_27_6_the_schedule_wants_every_planned_leg_started_and_stopped_with_nothing_left(self):
        with mock.patch.object(T, "LEGS", [*T.LEGS, UNBUILT]):
            plan = T.planned(["stream-pin-2h", "unbuilt-2h"], ["LAN"])
        ran = {"id": "stream-pin-2h.LAN", "started": "t", "stopped": "t", "verdict": "pass", "leftovers": []}
        skipped = {"id": "unbuilt-2h.LAN", "verdict": "not_run"}
        self.assertEqual(T.schedule_problems(plan, [ran, skipped]), [])
        self.assertEqual(T.exit_code(plan, [ran, skipped]), 0)
        self.assertEqual(T.exit_code(plan, [{**ran, "verdict": "fail"}, skipped]), 1)
        self.assertEqual(T.exit_code(plan, [{**ran, "verdict": "invalid"}, skipped]), 2)
        for rows in ([ran], [skipped, ran], [{**ran, "started": None}, skipped], [{**ran, "stopped": None}, skipped],
                     [{**ran, "verdict": "not_run"}, skipped], [{**ran, "leftovers": ["network x is left"]}, skipped], [ran, {**skipped, "started": "t"}]):
            self.assertTrue(T.schedule_problems(plan, rows), rows)
        self.assertEqual(T.leftover_problems(["agc-addr-node9", "other"], [], [28110], ["the honest node"]),
                         ["container agc-addr-node9 is left", "port 28110 is still in use", "the honest node is still running"])

    def test_story_27_6_the_one_machine_figures_are_read_from_the_recorded_results(self):
        texts = {n: (T.REPO / n).read_text() for n in T.ONE_MACHINE_RESULTS}
        figures = T.one_machine_figures(texts)
        self.assertEqual(sorted(figures), ["gate-chain", "identity-churn", "stream-pin"])
        gate = next(x for x in texts[T.ONE_MACHINE_RESULTS[0]].splitlines() if x.startswith("| gate-chain "))
        self.assertIn(figures["gate-chain"], gate)
        line = next(x for x in texts[T.ONE_MACHINE_RESULTS[0]].splitlines() if x.startswith("| stream-pin "))
        self.assertIn(figures["stream-pin"], line)
        row = {"id": "stream-pin-2h.THIN", "matrix": "stream-pin", "profile": "THIN", "honest_block_s": 1.5, "bound_s": 275.0, "verdict": "not_run"}
        self.assertIn(f"| stream-pin-2h.THIN | THIN | {figures['stream-pin']} | 1.5 | 275 | NOT RUN |", T.table([row], figures))
        with self.assertRaises(T.Refused):
            T.one_machine_figures({T.ONE_MACHINE_RESULTS[0]: texts[T.ONE_MACHINE_RESULTS[0]]})
        with self.assertRaises(T.Refused):
            T.one_machine_figures({n: "" for n in T.ONE_MACHINE_RESULTS})

    def test_story_27_6_the_honest_peer_listens_on_loopback_and_advertises_the_shaper(self):
        argv = T.honest_argv(Path("/b/agc_node"), Path("/d"), "192.0.2.7")
        text = " ".join(argv)
        self.assertIn("base_node.p2p.public_addresses=/ip4/192.0.2.7/tcp/28110", text)
        self.assertIn("listener_address=/ip4/127.0.0.1/tcp/28113", text)
        self.assertEqual(text.count("192.0.2.7"), 1)
        for bad in ("127.0.0.1", "0.0.0.0", "host", "::1"):
            with self.assertRaises(T.Refused):
                T.check_address(bad)
        with self.assertRaises(T.Refused):
            T.safe_run_dir(Path("/tmp/somewhere"))


class Legs(unittest.TestCase):
    """The changes to the legs themselves."""

    def peer(self):
        return M.external_peer(json.dumps({**PEER, "from": ["10.240.0.1"]}))

    def test_story_27_6_the_peer_record_is_refused_on_loopback_and_when_incomplete(self):
        self.assertEqual(self.peer()["from"], ["192.0.2.7", "10.240.0.1"])
        for bad in ("{}", "x", json.dumps({**PEER, "v4": "127.0.0.1"}), json.dumps({**PEER, "v4": "nowhere"})):
            with self.assertRaises(AN.Fail):
                M.external_peer(bad)
        self.assertEqual([r["name"] for r in M.TABLE if M.takes_external_peer(r)], ["stream-pin", "stream-drip", "gate-chain", "identity-churn"])

    def test_story_27_6_a_banned_or_boxed_honest_peer_fails_and_a_silent_log_is_invalid(self):
        peer = self.peer()
        word = lambda text: M.standing_verdict(M.peer_standing(text, peer))["verdict"]      # noqa: E731
        nid = PEER["node_id"]
        self.assertEqual(word(NAMED), "pass")
        self.assertEqual(word(f"{NAMED}\npeer {nid}: bad (an unnamed fault: logged, not banned)"), "pass")
        self.assertEqual(word(f"{NAMED}\npeer {'ee' * 13}: x (banned for ban_period: ClaimNotMet)"), "pass")
        self.assertEqual(word(f"{NAMED}\npeer {nid}: x (banned for ban_period: ClaimNotMet)"), "fail")
        self.assertEqual(word(f"Banning peer '{nid[:16]}' because it violated the messaging protocol"), "fail")
        self.assertEqual(word(f"peer {nid}: no verified progress; it loses the sync gate and its claims read NotHeavier for 1h (not a ban)"), "fail")
        self.assertEqual(word("nothing of it"), "invalid")
        self.assertEqual(word(f"{NAMED}\n10:00 Tip: 5 Connections: 1|1, drops: sync.no_work_box=1, Banned: 0"), "invalid")

    def test_story_27_6_an_outbound_slot_dropped_and_not_remade_is_red(self):
        word = lambda s: CL.outbound_verdict(s, 5.0, 100.0)["verdict"]      # noqa: E731
        self.assertEqual(word([(0, True), (10, True)]), "pass")
        self.assertEqual(word([(0, True), (10, False), (90, True), (95, False), (100, True)]), "pass")
        self.assertEqual(word([(0, True), (10, False), (111, True)]), "fail")
        self.assertEqual(word([(0, True), (10, False), (200, False)]), "fail")
        self.assertEqual(word([(0, True), (10, False), (50, False)]), "invalid")
        self.assertEqual(word([(0, False), (10, True)]), "invalid")
        self.assertEqual(word([]), "invalid")
        got = CL.outbound_verdict([(0, True), (10, False), (40, True), (50, False), (55, True)], 5.0, 100.0)
        self.assertEqual((got["drops"], got["longest_down_s"]), (2, 30))

    def test_story_27_6_a_call_from_the_peer_s_other_address_counts_as_the_peer_calling_first(self):
        p2p, clock, starts = AN.PORTS["p2p"], [0.0], []
        victim, peer = {"name": "v", "v4": "10.240.0.19", "dir": "/none"}, self.peer()
        seen = [[("10.240.0.19", p2p, "10.240.0.1", 40000)], [("10.240.0.19", 40000, "192.0.2.7", p2p)]]
        with mock.patch.multiple(M.AN, rm_container=mock.DEFAULT, node_args=lambda v, h: [], http_tip=lambda ip: {"height": 1},
                                 run_node_container=lambda v, a: starts.append(a), ss_of=lambda n, established=False: seen[min(len(starts), 2) - 1]), \
                mock.patch.object(M.time, "sleep", lambda s: clock.__setitem__(0, clock[0] + s)), mock.patch.object(M.time, "monotonic", lambda: clock[0]):
            self.assertEqual(M.recreate_until_it_dials(victim, peer, []), 2)

    def setup_calls(self, setup, peer):
        nodes = [{"name": f"agc-addr-node{i}", "v4": f"10.240.0.{10 + i}", "pk": "k", "i": i, "dir": "/none", "grpc": "g"} for i in range(10)]
        calls = {"stopped": [], "mined_on": [], "waited": 0}

        def wait(*a):
            calls["waited"] += 1
            calls.setdefault("waited_after_dial", "dialled" in calls)
            return 1.0

        def dial(*a):
            calls["dialled"] = True
            return 1

        with mock.patch.multiple(M.AN, cmd_up=lambda a: 0, read_record=lambda: {"node": nodes}, wait_tip=wait, http_tip=lambda ip: {"hash": "h"},
                                 tip_at=lambda u: {"hash": "h"}, mine=lambda n, b: calls["mined_on"].append(n["name"])), \
                mock.patch.multiple(M, stop_ours=calls["stopped"].append, log_the_status_line=lambda v: None, recreate_until_it_dials=dial), \
                mock.patch.object(CL, "fresh_identity", lambda n: n):
            setup(peer)
        return calls

    def test_story_27_6_with_a_peer_outside_node_0_is_stopped_too_and_the_chain_is_fetched_after_the_dial(self):
        for setup in (lambda p: M.setup_one_honest_peer(None, p), lambda p: CL.setup(60, peer=p)):
            inside, outside = self.setup_calls(setup, None), self.setup_calls(setup, self.peer())
            self.assertEqual(sorted(inside["stopped"]), [f"agc-addr-node{i}" for i in range(1, 9)])
            self.assertEqual((inside["mined_on"], inside["waited"], inside["waited_after_dial"]), (["agc-addr-node0"], 1, False))
            self.assertEqual(sorted(outside["stopped"]), [f"agc-addr-node{i}" for i in range(9)])
            self.assertEqual((outside["mined_on"], outside["waited"], outside["waited_after_dial"]), (["honest-peer"], 1, True))

    def test_story_27_6_the_tunnel_forwards_back_from_the_victim_s_machine(self):
        specs = [{"host": "v", "local_port": 28111, "remote_port": 30200}]
        self.assertIn("127.0.0.1:30200:127.0.0.1:28111", HP.tunnel_argv({"name": "v", "ssh": "s"}, specs, reverse=True))
        self.assertIn("-R", HP.tunnel_argv({"name": "v", "ssh": "s"}, specs, reverse=True))
        self.assertEqual(HP.tunnel_argv({"name": "v", "ssh": "s"}, specs)[-3:], ["-L", "127.0.0.1:28111:127.0.0.1:30200", "s"])


class Dial(unittest.TestCase):
    """What `recreate_until_it_dials` says when it gives up: which of the two happened, and how long it waited."""

    def give_up(self, seen, established=None):
        clock = [0.0]
        victim, honest = {"name": "v", "v4": "10.240.0.19", "dir": "/none"}, {"v4": "10.240.0.10"}
        with mock.patch.multiple(M.AN, rm_container=mock.DEFAULT, node_args=lambda v, h: [], http_tip=lambda ip: {"height": 1},
                                 run_node_container=lambda v, a: None, ss_of=lambda n, established=False: seen), \
                mock.patch.object(M, "outbound_ports", lambda v, h: set(established.pop(0) if established else [])), \
                mock.patch.object(M.time, "sleep", lambda s: clock.__setitem__(0, clock[0] + s)), mock.patch.object(M.time, "monotonic", lambda: clock[0]), \
                self.assertRaises(AN.Fail) as got:
            M.recreate_until_it_dials(victim, honest, [])
        return str(got.exception)

    def test_story_27_6_a_victim_that_never_connected_is_said_so_with_the_wait(self):
        said = self.give_up([])
        self.assertIn("it never connected, and the honest node never called it (waited 480 s, 1 try)", said)
        self.assertNotIn("dialled first", said)

    def test_story_27_6_an_honest_node_that_called_first_is_said_so_with_the_wait(self):
        said = self.give_up([("10.240.0.19", AN.PORTS["p2p"], "10.240.0.10", 40000)])
        self.assertRegex(said, r"the honest node dialled first in \d+ of them \(waited \d+ s, \d+ tries\)")
        self.assertNotIn("never connected", said)

    def test_story_27_6_a_connection_that_did_not_last_is_not_called_none(self):
        said = self.give_up([], established=[[40000]])
        self.assertIn("its connection did not last", said)
        self.assertNotIn("never connected", said)


class Reach(unittest.TestCase):
    """The proof, before any leg, that the victim's side reaches the honest peer. No docker: the container is stood in for."""

    def setUp(self):
        self.port = free_port()
        patch = mock.patch.dict(AN.PORTS, {"p2p": self.port})
        patch.start()
        self.addCleanup(patch.stop)

    def side(self, answer, ssh=None):
        def reach(address, port):
            if answer == "connects":
                socket.create_connection((address, port), 5).close()
                return None
            return answer
        return argparse.Namespace(ssh=ssh, reach=reach)

    def test_story_27_6_a_container_that_connects_is_accepted(self):
        self.assertIsNone(T.reach_problem(self.side("connects"), "127.0.0.1"))
        self.assertEqual(T.listening([("127.0.0.1", self.port)]), [])

    def test_story_27_6_a_firewall_is_refused_in_plain_words(self):
        for ssh, source in ((None, "from the containers"), ("victim", "from the victim machine")):
            said = T.reach_problem(self.side("TimeoutError: timed out", ssh), "127.0.0.1")
            for word in ("cannot open a TCP connection", f"127.0.0.1:{self.port}", "TimeoutError: timed out", "firewall",
                         f"must accept TCP port {self.port}", source):
                self.assertIn(word, said)

    def test_story_27_6_an_answer_from_elsewhere_or_a_foreign_address_is_refused(self):
        self.assertIn("not this machine", T.reach_problem(self.side(None), "127.0.0.1"))
        self.assertIn("an address of this machine", T.reach_problem(self.side("never asked"), "192.0.2.7"))

    def test_story_27_6_the_probe_s_own_connect_works_and_fails(self):
        with socket.socket() as s:
            s.bind(("127.0.0.1", self.port))
            s.listen(1)
            argv = [sys.executable, "-c", T.REACH, "127.0.0.1", str(self.port)]
            self.assertEqual(subprocess.run(argv, capture_output=True, check=False).returncode, 0)
        self.assertEqual(subprocess.run(argv, capture_output=True, check=False).returncode, 1)

    def probe_container(self, result):
        calls = []

        def docker(*args, **kw):
            calls.append(("docker", args))
            if isinstance(result, BaseException):
                raise result
            return subprocess.CompletedProcess(args, result[0], "", result[1])

        with mock.patch.multiple(AN, ensure_network=lambda: calls.append(("network",)), docker=docker,
                                 rm_container=lambda n: calls.append(("rm", n)), rm_network=lambda n: calls.append(("rm-network", n))):
            try:
                got = T.container_reach("192.0.2.7", self.port)
            except BaseException as e:      # noqa: BLE001
                got = e
        self.assertEqual(calls[0], ("network",))
        self.assertEqual(calls[-2:], [("rm", "agc-addr-reach"), ("rm-network", AN.NET)])
        return got, calls[1][1]

    def test_story_27_6_the_probe_container_is_on_the_legs_network_and_always_removed(self):
        got, args = self.probe_container((0, ""))
        self.assertIsNone(got)
        for word in ("--rm", AN.NET, AN.IMAGE, "192.0.2.7", str(self.port), f"{AN.LABEL_K}={AN.LABEL_V}"):
            self.assertIn(word, args)
        self.assertEqual(self.probe_container((1, "Traceback\nTimeoutError: timed out\n"))[0], "TimeoutError: timed out")
        self.assertIsInstance(self.probe_container((125, "docker: no"))[0], T.Refused)
        self.assertIsInstance(self.probe_container(KeyboardInterrupt())[0], KeyboardInterrupt)

    def test_story_27_6_over_ssh_the_probe_is_made_on_the_victim_s_machine(self):
        side = T.Side("victim", "/srv/clone")
        with mock.patch.object(side, "sh", return_value=subprocess.CompletedProcess([], 0, '{"why": "refused"}\n', "")) as sh, \
                mock.patch.object(T, "container_reach", side_effect=AssertionError("run here")):
            self.assertEqual(side.reach("192.0.2.7", self.port), "refused")
        self.assertIn("testnet/scripts/two_host_session.py reach --honest-address 192.0.2.7", sh.call_args[0][0])
        out = io.StringIO()
        with mock.patch.object(T, "container_reach", lambda a, p: f"{a} {p}"), mock.patch.object(T.signal, "signal"), contextlib.redirect_stdout(out):
            self.assertEqual(T.main(["reach", "--honest-address", "192.0.2.7"]), 0)
        self.assertEqual(json.loads(out.getvalue()), {"why": f"192.0.2.7 {self.port}"})


class Holders(unittest.TestCase):
    def test_story_27_6_a_port_left_over_is_named_with_its_process(self):
        tmp = Path(tempfile.mkdtemp(prefix="agc-two-host-test-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        (tmp / "link_shaper.py").write_text("import socket, time\ns = socket.socket()\ns.bind(('127.0.0.1', 0))\ns.listen(1)\n"
                                            "print(s.getsockname()[1], flush=True)\ntime.sleep(60)\n")
        p = subprocess.Popen([sys.executable, str(tmp / "link_shaper.py")], stdout=subprocess.PIPE, text=True)
        self.addCleanup(lambda: (p.kill(), p.wait(), p.stdout.close()))
        port = int(p.stdout.readline())
        holders = T.port_holders([port])
        self.assertEqual(holders, {str(port): f"link_shaper.py (pid {p.pid})"})
        said = T.preflight_problems(machine(), machine(ports_in_use=[port], port_holders=holders), False, None, 0.5)
        self.assertEqual(said, [f"this machine: port {port} is in use by link_shaper.py (pid {p.pid})"])
        self.assertEqual(T.leftover_problems([], [], [port], [], holders), [f"port {port} is still in use by link_shaper.py (pid {p.pid})"])
        self.assertIn("cannot see", T.preflight_problems(machine(), machine(ports_in_use=[port]), False, None, 0.5)[0])


class Stop(unittest.TestCase):
    def test_story_27_6_a_signal_during_the_wait_for_the_tunnel_stops_ssh(self):
        made = []
        real = subprocess.Popen

        def popen(argv, **kw):
            made.append(real([sys.executable, "-c", "import time; time.sleep(60)"]))
            return made[0]

        def sh(*a):
            raise KeyboardInterrupt

        side = argparse.Namespace(ssh="victim", sh=sh)
        with mock.patch.object(T.subprocess, "Popen", popen), self.assertRaises(KeyboardInterrupt):
            T.open_reverse_tunnel(side)
        self.addCleanup(lambda: (made[0].kill(), made[0].wait()))
        self.assertIsNotNone(made[0].poll())

    def test_story_27_6_a_teardown_that_reports_to_a_closed_terminal_goes_on(self):
        with mock.patch("builtins.print", side_effect=OSError(5, "Input/output error")):
            AN.say("teardown")


HONEST_ID, HONEST_PK = "cd" * 13, "ab" * 32


def stamp(at):
    return time.strftime("%Y-%m-%d %H:%M:%S", time.localtime(at)) + f".{int(at % 1 * 1e6):06d}"


def moved(at, state):
    return f"{stamp(at)} Peer connection for node '{HONEST_ID}' transitioned from Connecting to {state}"


def opened(direction):
    return f"2026-01-01 PeerConnected(Node ID: {HONEST_ID[:16]}, Direction: {direction}, Id: 1)"


class GateChain(unittest.TestCase):
    """The two-machine gate-chaining leg: what can take a pass away, and what it starts. No agc_node, no docker."""

    T0 = 1_800_000_000.0

    def evidence(self, *lines):
        return GX.link_evidence(HONEST_ID, list(lines), self.T0, self.T0 + 40)

    def test_story_27_6_an_honest_peer_never_reached_is_a_problem_however_long_the_run(self):
        for lines in ((), (moved(self.T0 + 1, "Failed"),), (moved(self.T0 + 60, "Connected"), opened("Outbound"))):
            why = GX.link_problems(self.evidence(*lines), "Outbound")
            self.assertEqual(len(why), 1, why)
            self.assertIn("never reached", why[0])
            self.assertIn(M.NEVER_CONNECTED, why[0])      # it ends the session: a later run would fail the same way

    def test_story_27_6_the_honest_link_must_open_soon_stay_up_and_go_the_right_way(self):
        up = [moved(self.T0 + 2, "Connected"), opened("Outbound")]
        got = self.evidence(*up)
        self.assertEqual((got["connected_after_s"], got["connected_share"], got["directions"]), (2.0, 1.0, ["Outbound"]))
        self.assertEqual(GX.link_problems(got, "Outbound"), [])
        self.assertIn("directions ['Outbound'], Inbound wanted", GX.link_problems(got, "Inbound")[0])
        self.assertIn("Inbound", GX.link_problems(self.evidence(*up, opened("Inbound")), "Outbound")[0])
        self.assertIn("over 15 s", GX.link_problems(self.evidence(moved(self.T0 + 30, "Connected"), opened("Outbound")), "Outbound")[0])
        flapping = self.evidence(*up, moved(self.T0 + 10, "Disconnected"))
        self.assertIn("does not hold", GX.link_problems(flapping, "Outbound")[0])
        self.assertEqual(GX.link_problems(self.evidence(moved(self.T0 - 5, "Connected"), opened("Outbound")), "Outbound"), [])

    def test_story_27_6_an_attack_that_held_nothing_is_not_held(self):
        held = {"armed": True, "hostile": [{"turns": 1}, {"turns": 3}]}
        self.assertEqual(GX.attack_held(held, 2)["verdict"], "pass")
        for report in ({}, {"armed": False, "hostile": held["hostile"]}, {"armed": True, "hostile": [{"turns": 1}, {"turns": 0}]},
                       {"armed": True, "hostile": [{"turns": 1}]}, {"armed": True, "hostile": []}):
            self.assertEqual(GX.attack_held(report, 2)["verdict"], "invalid", report)

    def runs(self, run_s=2.0, red_s=204.0, setup=1.0, turns=1, standing=NAMED):
        peer = M.external_peer(json.dumps(PEER))
        one = {"leg_error": None, "resources": {}, "status_line": {}, "standing": M.peer_standing(standing, peer),
               "report": {"verdict": "pass", "reasons": ["served"], "armed": True, "hostile": [{"turns": turns}],
                          "honest_peer": {"delivered_s": run_s}}}
        red = json.loads(json.dumps(one))
        red["report"]["honest_peer"]["delivered_s"] = red_s
        red["honest_link"] = {"connected_after_s": setup}
        alone = {"delivered_s": 1.0, "standing": M.peer_standing(NAMED, peer)}
        return one, red, alone

    def judged(self, **kw):
        one, red, alone = self.runs(**kw)
        return GX.judge(one, red, alone, {"bound_s": 295.0}, 1)

    def test_story_27_6_the_gate_leg_passes_only_on_the_one_machine_rule_and_all_it_adds(self):
        good = self.judged()
        self.assertEqual(good["verdict"], "pass", good["reasons"])
        self.assertEqual((good["honest_block"]["seconds"], good["red_control"]["read_red"]), (2.0, True))
        self.assertEqual(self.judged(turns=0)["verdict"], "invalid")                       # the attack held nothing
        self.assertEqual(self.judged(run_s=300.0, red_s=900.0)["verdict"], "fail")         # over the bound
        self.assertEqual(self.judged(run_s=None)["verdict"], "fail")                       # never delivered over a link that held
        self.assertEqual(self.judged(red_s=3.0)["verdict"], "invalid")                     # the control did not read red
        slow = self.judged(red_s=9.0, setup=8.0)                                           # it read "red" only by the time it took to connect
        self.assertEqual(slow["verdict"], "invalid")
        self.assertIn("connection took to open", " ".join(slow["reasons"]))
        nid = PEER["node_id"]
        banned = self.judged(standing=f"{NAMED}\npeer {nid}: x (banned for ban_period: ClaimNotMet)")
        self.assertEqual(banned["verdict"], "fail")
        boxed = self.judged(standing=f"{NAMED}\npeer {nid}: no verified progress; it loses the sync gate and its claims read NotHeavier for 1h")
        self.assertEqual(boxed["verdict"], "fail")
        self.assertEqual(self.judged(standing="nothing of it")["verdict"], "invalid")      # its log never names the honest peer

    def test_story_27_6_a_run_with_no_honest_link_withdraws_the_tool_s_verdict(self):
        one, red, alone = self.runs()
        one["leg_error"] = "the honest link does not hold"
        M.HS.withdraw(one["report"])
        self.assertEqual(GX.judge(one, red, alone, {"bound_s": 295.0}, 1)["verdict"], "invalid")

    def leg(self, alone_s, order, **kw):
        tmp = Path(tempfile.mkdtemp(prefix="agc-two-host-test-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        (tmp / "prefix.tar").write_bytes(b"x")
        one, red, alone = self.runs(**kw)
        alone["delivered_s"] = alone_s
        alone["leg_error"] = None if alone_s is not None else "nothing arrived"
        peer = M.external_peer(json.dumps({**PEER, "gate": {"prefix": "prefix.tar", "prefix_hash": "11" * 32, "honest_tip": "22" * 32}}))

        def attack(variant, *a):
            order.append(variant)
            return red if variant == "red" else one

        with mock.patch.object(GX.Path, "home", lambda: tmp), mock.patch.object(GX, "alone_run", lambda *a: order.append("alone") or alone), \
                mock.patch.object(GX, "attack_run", attack), mock.patch.object(GX.AN, "all_prefixed", lambda: ([], [])), \
                mock.patch.object(GX.AN, "safe_run_dir", lambda: None), mock.patch.object(GX.AN, "RUN", tmp / "run"), \
                mock.patch.object(GX.HS, "RUN", tmp / "hs"), mock.patch.object(GX.M, "honest_tip", lambda p: {"hash": "22" * 32}):
            return GX.run(M.row("gate-chain"), {"deadline_s": 20, "poll_s": 2, "tip_timeout_s": 10},
                          {"ZERO_WORK_LIMIT": 15, "REQUEST_DEADLINE": 20, "STRANGER_RANGE_INTERVAL": 60}, peer)

    def test_story_27_6_the_gate_leg_runs_alone_first_and_stops_without_that_control(self):
        bound = {"bound_s": 295.0, "formula": "f"}
        with mock.patch.object(GX.M, "gate_bound", lambda *a: bound):
            order: list = []
            got = self.leg(1.0, order, turns=1)
            self.assertEqual(order, ["alone", "run", "red"])
            self.assertEqual(got["setup"]["hostile_identities"], M.row("gate-chain")["hostile_ids"])
            self.assertEqual(got["verdict"], "invalid")      # 1 identity held, 10 were asked
            for alone_s in (None, 296.0):
                order = []
                got = self.leg(alone_s, order)
                self.assertEqual((order, got["verdict"]), (["alone"], "invalid"), got["reasons"])

    def test_story_27_6_the_gate_leg_needs_the_honest_node_s_chain(self):
        with self.assertRaises(AN.Fail) as got:
            GX.run(M.row("gate-chain"), {}, {}, M.external_peer(json.dumps(PEER)))
        self.assertIn("two_host_session.py", str(got.exception))

    def test_story_27_6_the_network_is_removed_whatever_the_run_does(self):
        peer = {"gate": {"prefix_hash": "11" * 32}}
        removed = []
        with mock.patch.object(GX.AN, "ensure_network", side_effect=KeyboardInterrupt), mock.patch.object(GX, "teardown", removed.append), \
                self.assertRaises(KeyboardInterrupt):
            GX.one_network("run", peer, Path("/none"), 10, lambda *a: None)
        self.assertEqual(removed, [None])

    def test_story_27_6_the_hostile_identities_share_the_target_s_network_and_the_honest_peer_does_not(self):
        target = {"name": "agc-addr-node9", "pk": "11" * 32, "v4": "10.244.0.19"}
        donor = {"pk": "22" * 32, "v4": "10.241.0.11"}
        argv = GX.tool_argv(target, donor, "33" * 32, M.row("gate-chain")["hostile_ids"])
        self.assertEqual(argv[argv.index("--network") + 1], "container:agc-addr-node9")
        self.assertEqual(argv[argv.index("--target-addr") + 1], f"/ip4/127.0.0.1/tcp/{AN.PORTS['p2p']}")
        self.assertEqual(argv[argv.index("--ids") + 1], "10")
        self.assertNotIn("NET_ADMIN", " ".join(argv))
        with mock.patch.object(GX.AN, "node_args", lambda n, seed: ["n", "--non-interactive-mode", "-p",
                               "base_node.p2p.transport.tcp.listener_address=/ip4/10.244.0.19/tcp/28110"]):
            args = GX.target_args({})
        self.assertEqual(args, ["n", "-p", f"base_node.p2p.transport.tcp.listener_address=/ip4/0.0.0.0/tcp/{AN.PORTS['p2p']}"])

    def test_story_27_6_only_the_gate_leg_with_a_peer_runs_the_external_runner(self):
        tmp = Path(tempfile.mkdtemp(prefix="agc-two-host-test-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        said = {"verdict": "invalid", "reasons": [f"{PEER['v4']}:28110 and {Path.home()}/x", "192.0.2.70 is another"]}
        seen = []
        for name in ("agc_node", "agc_miner", "agc_hostile_peer"):
            (tmp / name).write_text(name)
        with mock.patch.object(M.AN, "BIN", tmp), mock.patch.object(M.AN, "EX", tmp), mock.patch.object(M, "node_numbers", lambda: {}), \
                mock.patch.object(M.LV, "node_constants", lambda repo: {}), mock.patch.object(GX, "run", lambda *a: seen.append("external") or dict(said)), \
                mock.patch.object(M, "run_loopback_leg", lambda *a: seen.append("loopback") or dict(said)), contextlib.redirect_stdout(io.StringIO()):
            M.run_leg("gate-chain", None, tmp)
            alone = (tmp / "gate-chain.json").read_text()
            M.run_leg("gate-chain", M.external_peer(json.dumps(PEER)), tmp)
        self.assertEqual(seen, ["loopback", "external"])
        self.assertIn(PEER["v4"], alone)
        got = json.loads((tmp / "gate-chain.json").read_text())
        self.assertEqual((got["network"], got["reasons"][0]), ("addr", "<honest>:28110 and ~/x"))
        self.assertEqual(got["reasons"][1], "192.0.2.70 is another")
        self.assertIn("127.0.0.1", got["network_note"])


class GateSession(unittest.TestCase):
    """What the session does for the gate leg on the honest side."""

    def test_story_27_6_the_red_control_s_dialling_is_asked_for_and_stopped_by_the_leg(self):
        dials, out = [], io.StringIO()
        read, write = os.pipe()
        stream = os.fdopen(read)
        with mock.patch.dict(GX.CFG, {"dial_every_s": 0.02}), contextlib.redirect_stdout(out), os.fdopen(write, "w") as leg:
            relay = T.Relay(stream, lambda pk, first: dials.append((pk, first)))
            say = lambda text: (leg.write(text + "\n"), leg.flush())      # noqa: E731
            say("a line of the leg")
            say('@@two-host dial {"pk": "nonsense; quit"}')
            time.sleep(0.2)
            self.assertEqual(dials, [])
            say('@@two-host dial {"pk": "' + "ef" * 32 + '"}')
            end = time.monotonic() + 10
            while len(dials) < 3 and time.monotonic() < end:
                time.sleep(0.02)
            say("@@two-host stop")
            time.sleep(0.2)
            count = len(dials)
            time.sleep(0.2)
            self.assertEqual(len(dials), count)
        relay.close()
        stream.close()
        self.assertEqual(dials[:3], [("ef" * 32, True), ("ef" * 32, False), ("ef" * 32, False)])
        self.assertEqual(out.getvalue(), "a line of the leg\n")
        self.assertEqual(len(relay.errors), 1)

    def test_story_27_6_the_dial_link_stops_and_the_asked_one_says_when(self):
        said: list = []
        link = GX.AskedLink("ef" * 32, said.append)
        link.stop()
        self.assertEqual(said, [])
        link.start()
        link.stop()
        link.stop()
        self.assertEqual(said, ['dial {"pk": "' + "ef" * 32 + '"}', "stop"])
        self.assertLessEqual(link.since, link.until)
        dialled: list = []
        with mock.patch.dict(GX.CFG, {"dial_every_s": 0.02}):
            own = GX.DialLink(dialled.append)
            own.start()
            time.sleep(0.15)
            own.stop()
        self.assertEqual(dialled[0], True)
        self.assertFalse(any(dialled[1:]))
        self.assertEqual(own.dials, len(dialled))
        self.assertEqual(GX.dial_commands("k", "/a", True), ["add-peer k /a", "dial-peer k"])
        self.assertEqual(GX.dial_commands("k", "/a", False), ["dial-peer k"])

    def test_story_27_6_the_honest_node_s_chain_is_mined_copied_while_stopped_then_built_on(self):
        tmp = Path(tempfile.mkdtemp(prefix="agc-two-host-test-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        peer = T.ConsolePeer(tmp, "192.0.2.7", "THIN", "10.244.0.19:28110")
        data = GX.chain_dir(peer.dir)
        for part in GX.PARTS:
            (data / part).mkdir(parents=True)
            (data / part / "f").write_text(part)
        order: list = []
        peer.console = mock.Mock(open_shell=lambda timeout: order.append("shell"), alive=lambda: True)
        with mock.patch.object(peer, "stop_node", lambda: order.append("stop")), mock.patch.object(peer, "start_node", lambda: order.append("start")), \
                mock.patch.object(peer, "mine", lambda n: order.append(f"mine {n}") or ("11" * 32 if n == 40 else "22" * 32)), \
                mock.patch.object(T.HonestPeer, "start_shaper", lambda self: order.append("shaper")):
            peer.start_shaper()
        self.assertEqual(order, ["mine 40", "stop", "start", "mine 5", "shaper", "shell"])
        self.assertEqual(peer.chain, {"prefix_hash": "11" * 32, "honest_tip": "22" * 32})
        listed = subprocess.run(["tar", "-tf", str(peer.prefix)], capture_output=True, text=True, check=True).stdout.split()
        self.assertEqual(sorted(x for x in listed if x.endswith("/f")), ["agc_blocks/f", "agc_state/f"])
        self.assertEqual(peer.fronts(), ["--front", f"192.0.2.7:28110=127.0.0.1:{T.CFG['real_p2p']}",
                                         "--reverse-front", f"127.0.0.1:{T.CFG['red_front']}=10.244.0.19:28110"])

    def test_story_27_6_a_pass_needs_traffic_through_every_front(self):
        one, none = {"to_node_bytes": 9, "from_node_bytes": 9}, {"to_node_bytes": 0, "from_node_bytes": 0}
        word = lambda verdict, fronts: T.run_verdict({"verdict": verdict, "reasons": ["why"]}, None, [], {"fronts": fronts})["verdict"]      # noqa: E731
        self.assertEqual(word("pass", [one, one]), "pass")
        self.assertEqual(word("pass", [one, none]), "invalid")      # the red control never went through the shaper
        self.assertEqual(word("fail", [one, none]), "fail")         # a red is not hidden by a control that was not made
        self.assertEqual(word("fail", [none, one]), "invalid")
        self.assertEqual(word("pass", []), "invalid")

    def test_story_27_6_the_gate_leg_needs_tmux_on_both_sides_and_a_miner_on_this_one(self):
        self.assertEqual(T.preflight_problems(machine(), machine(), False, None, 0.5, True), [])
        got = T.preflight_problems(machine(tmux=False), machine(tmux=False, sha256={"agc_node": "1"}), False, None, 0.5, True)
        self.assertEqual(len([x for x in got if "tmux is missing" in x]), 2, got)
        self.assertTrue(any("this machine: agc_miner is not built" in x for x in got), got)
        self.assertEqual(T.preflight_problems(machine(tmux=False), machine(tmux=False), False, None, 0.5), [])

    def test_story_27_6_the_chain_is_copied_under_the_other_side_s_home(self):
        tmp = Path(tempfile.mkdtemp(prefix="agc-two-host-test-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        (tmp / "there").mkdir()
        (tmp / "prefix.tar").write_bytes(bytes(range(256)) * 1000)
        side = T.Side(None, str(tmp))      # the same shell line `ssh` carries, run here
        with mock.patch.dict(os.environ, {"HOME": str(tmp / "there")}):
            side.put(tmp / "prefix.tar", f"{T.PREFIX_DIR}/s x.tar")
        self.assertEqual((tmp / "there" / T.PREFIX_DIR / "s x.tar").read_bytes(), (tmp / "prefix.tar").read_bytes())
        with mock.patch.dict(os.environ, {"HOME": "/dev/null"}), self.assertRaises(T.Refused):
            side.put(tmp / "prefix.tar", "a/b.tar")
        self.assertNotIn("-n", T.Side("victim", "/r").argv("cat"))      # `ssh -n` would send an empty file

    def test_story_27_6_the_red_control_s_way_to_the_victim_is_an_ssh_forward(self):
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        made, asked = [], []
        real = subprocess.Popen

        def popen(argv, **kw):      # stands where ssh stands: it holds the local port, as ssh does once the forward stands
            asked.append(argv)
            made.append(real([sys.executable, "-c", f"import socket,time; s=socket.socket(); s.bind(('127.0.0.1',{port})); s.listen(); time.sleep(60)"]))
            return made[-1]

        side = argparse.Namespace(ssh="victim")
        with mock.patch.object(T.subprocess, "Popen", popen), mock.patch.dict(T.CFG, {"forward": port, "tunnel_wait_s": 20}):
            p = T.open_forward_tunnel(side, GX.target_p2p())
        self.addCleanup(lambda: (p.kill(), p.wait()))
        argv = asked[0]
        self.assertEqual(argv[0], "ssh")
        self.assertEqual(argv[-3:], ["-L", f"127.0.0.1:{port}:{GX.target_address()['v4']}:{AN.PORTS['p2p']}", "victim"])
        self.assertIn("-N", argv)
        self.assertIn("ExitOnForwardFailure=yes", argv)
        T.stop_process(p, 10)
        with mock.patch.object(T.subprocess, "Popen", lambda argv, **kw: real([sys.executable, "-c", "raise SystemExit(255)"])), \
                mock.patch.dict(T.CFG, {"forward": port, "tunnel_wait_s": 20}), self.assertRaises(T.Refused):
            T.open_forward_tunnel(side, GX.target_p2p())

    def test_story_27_6_the_shaper_s_reverse_front_gives_the_dialler_its_own_link(self):
        profile = LS.PROFILES["HOME"]
        front, back = LS.Shaper(["127.0.0.1:1=127.0.0.1:2"], profile, reverse_fronts=["127.0.0.1:3=127.0.0.1:4"]).fronts
        self.assertEqual((front.down.rate_bps, front.up.rate_bps), (profile.down_bps, profile.up_bps))
        self.assertEqual((back.down.rate_bps, back.up.rate_bps), (profile.up_bps, profile.down_bps))
        with self.assertRaises(ValueError):
            LS.Shaper(["127.0.0.1:1=127.0.0.1:2"], profile, reverse_fronts=["127.0.0.1:1=127.0.0.1:4"])


# Stands where `attack_matrix.py` stands in a clone: the session's own shell line starts it, and the real parser reads the peer the session describes.
FAKE_LEG = """import json, os, sys, time
sys.path.insert(0, {here!r})
import attack_matrix as M
args = dict(zip(sys.argv[1::2], sys.argv[2::2]))
peer = M.external_peer(args["--honest-peer"])
if os.environ.get("FAKE_LEG") == "hang":
    time.sleep(600)
reasons = [peer["profile"]]
if args["--leg"] == "gate-chain":      # what the red control says to the session, and the chain it was given
    print('@@two-host dial {{"pk": "' + "ef" * 32 + '"}}', flush=True)
    time.sleep(0.5)
    print("@@two-host stop", flush=True)
    print("a line of the leg", flush=True)
    reasons.append(peer["gate"]["honest_tip"] + " " + peer["gate"]["prefix"])
if os.environ.get("FAKE_LEG_BROKE"):
    open(f"{{args['--out']}}/{{args['--leg']}}.json", "w").write(json.dumps({{"verdict": "not_run", "reasons": [os.environ["FAKE_LEG_BROKE"]]}}))
    sys.exit(2)
open(f"{{args['--out']}}/{{args['--leg']}}.json", "w").write(json.dumps(
    {{"verdict": "pass", "reasons": reasons, "honest_block": {{"seconds": 1.0, "bound_s": 275.0}}}}))
"""


class FakePeer:
    events: list = []

    def __init__(self, base, address, profile):
        self.profile, self.running = profile, False

    def start(self):
        self.running = True
        self.events.append(("start", self.profile))
        return "ab" * 32, "cd" * 13

    def stop(self):
        self.running = False
        self.events.append(("stop", self.profile))

    def died(self):
        return []

    def alive(self):
        return ["the honest node"] if self.running else []

    def rss_kb(self):
        return None

    def stats(self):
        return {"fronts": [{"connections": 1, "to_node_bytes": 5, "from_node_bytes": 5}]}


class FakeConsolePeer(FakePeer):
    dialled: list = []

    def __init__(self, base, address, profile, red_target):
        super().__init__(base, address, profile)
        self.prefix, self.red_target = base / "prefix.tar", red_target
        self.chain = {"prefix_hash": "11" * 32, "honest_tip": "22" * 32}

    def dial(self, pk, first):
        self.dialled.append((pk, first))

    def stats(self):
        return {"fronts": [{"connections": 1, "to_node_bytes": 5, "from_node_bytes": 5}] * 2}


class Session(unittest.TestCase):
    """The whole command on one machine, with a stand-in for the node and for the leg: real shell lines and real processes."""

    def setUp(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="agc-two-host-test-"))
        self.addCleanup(shutil.rmtree, self.tmp, True)
        (self.tmp / "testnet" / "scripts").mkdir(parents=True)
        (self.tmp / "testnet" / "scripts" / "attack_matrix.py").write_text(FAKE_LEG.format(here=str(HERE)))
        for name in T.ONE_MACHINE_RESULTS:
            (self.tmp / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(T.REPO / name, self.tmp / name)
        FakePeer.events = []
        FakeConsolePeer.dialled, self.copied = [], []
        self.machine = machine()
        self.unreachable = None

    def run_session(self, *extra, load=0.1, env=None, memory=16000):
        out = io.StringIO()
        with mock.patch.object(T, "REPO", self.tmp), mock.patch.object(T, "HonestPeer", FakePeer), mock.patch.object(T, "probe", lambda *a: self.machine), \
                mock.patch.object(T, "ConsolePeer", FakeConsolePeer), mock.patch.object(T.Side, "put", lambda side, source, to: self.copied.append(to)), \
                mock.patch.object(T, "listening", lambda ports: []), mock.patch.object(T.os, "getloadavg", lambda: (load, load, load)), \
                mock.patch.object(T, "reach_problem", lambda side, address: self.unreachable, create=True), \
                mock.patch.object(T.AN, "mem_available_mb", lambda: memory), \
                mock.patch.object(T.signal, "signal"), mock.patch.dict(T.CFG, {"sample_every_s": 0.05, "stop_wait_s": 30, "leg_timeout_s": 60}), \
                mock.patch.dict(os.environ, env or {}), contextlib.redirect_stdout(out), contextlib.redirect_stderr(out):
            code = T.main(["run", "--honest-address", "192.0.2.7", "--session", "s", "--run-dir", str(self.tmp / "agc-two-host"), *extra])
        return code, out.getvalue()

    def session(self):
        return json.loads((self.tmp / "testnet" / "results" / "two-host" / "s" / "session.json").read_text())

    def test_story_27_6_each_planned_leg_is_started_and_stopped_as_planned(self):
        code, out = self.run_session()
        self.assertEqual(code, 0, out)
        self.assertIn("schedule: OK: 12 of 12 runs started and stopped, 0 planned as NOT RUN", out)
        self.assertEqual(FakePeer.events, [(e, p) for _leg in range(3) for p in T.PROFILES for e in ("start", "stop")])
        s = self.session()
        gate = s["runs"][4:8]
        self.assertEqual([r["id"] for r in gate], [f"gate-chain-2h.{p}" for p in T.PROFILES])
        self.assertEqual([r["reasons"] for r in gate], [[p, f"{'22' * 32} {T.PREFIX_DIR}/s-gate-chain-2h.{p}.tar"] for p in T.PROFILES])
        self.assertEqual(self.copied, [f"{T.PREFIX_DIR}/s-gate-chain-2h.{p}.tar" for p in T.PROFILES])
        self.assertEqual(FakeConsolePeer.dialled[0], ("ef" * 32, True))      # the red control's dialling is this side's
        self.assertTrue(all(r["honest_dials"] >= 1 and r["honest_dial_errors"] == 0 for r in gate), gate)
        self.assertIn("a line of the leg", out)
        self.assertNotIn("@@two-host", out)
        self.assertEqual(s["schedule_problems"], [])
        self.assertEqual([r["id"] for r in s["runs"]], s["planned"])
        self.assertEqual([r["reasons"] for r in s["runs"][:4]], [[p] for p in T.PROFILES])
        self.assertNotIn("192.0.2.7", json.dumps(s))

    def test_story_27_6_the_load_rule_stops_the_leg_and_the_peer_and_records_not_run(self):
        code, out = self.run_session("--legs", "stream-pin-2h", "--profiles", "HOME", "--stop-load", "1", load=9.0, env={"FAKE_LEG": "hang"})
        self.assertEqual(code, 2, out)
        row = self.session()["runs"][0]
        self.assertEqual(row["verdict"], "not_run")
        self.assertIn("load rule", row["reasons"][0])
        self.assertTrue(row["started"] and row["stopped"])
        self.assertEqual(row["leftovers"], [])
        self.assertEqual(FakePeer.events, [("start", "HOME"), ("stop", "HOME")])
        self.assertIn("schedule: NOT KEPT", out)

    def test_story_27_6_under_the_memory_floor_the_leg_is_not_started(self):
        code, out = self.run_session("--legs", "stream-pin-2h", "--profiles", "HOME", memory=100)
        row = self.session()["runs"][0]
        self.assertEqual((code, row["verdict"], row.get("started")), (2, "not_run", None), out)
        self.assertIn("not started", row["reasons"][0])
        self.assertEqual(FakePeer.events, [("start", "HOME"), ("stop", "HOME")])

    def test_story_27_6_a_busy_machine_starts_nothing(self):
        self.machine = machine(busy=["agc_miner (pid 3)"])
        code, out = self.run_session()
        self.assertEqual((code, FakePeer.events), (2, []))
        self.assertIn("REFUSED, nothing was started", out)
        self.assertIn("agc_miner (pid 3)", out)
        self.assertFalse((self.tmp / "testnet" / "results" / "two-host").exists())

    def test_story_27_6_a_victim_that_cannot_reach_the_peer_starts_nothing(self):
        self.unreachable = "a firewall is in the way"
        code, out = self.run_session()
        self.assertEqual((code, FakePeer.events), (2, []), out)
        self.assertIn("REFUSED, nothing was started", out)
        self.assertIn("a firewall is in the way", out)
        self.assertFalse((self.tmp / "testnet" / "results" / "two-host").exists())

    def test_story_27_6_a_busy_machine_gets_no_probe_container(self):
        self.machine = machine(busy=["agc_miner (pid 3)"])
        self.unreachable = "the probe ran"
        self.assertNotIn("the probe ran", self.run_session()[1])

    def test_story_27_6_a_victim_that_never_connected_ends_the_session(self):
        said = ("Fail: the recreated victim did not dial its honest peer: it never connected, and the honest node never called it "
                "(waited 480 s, 1 try)")
        code, out = self.run_session(env={"FAKE_LEG_BROKE": said})
        self.assertEqual(code, 2, out)
        self.assertEqual(FakePeer.events, [("start", "LAN"), ("stop", "LAN")])
        runs = self.session()["runs"]
        self.assertEqual({r["verdict"] for r in runs}, {"not_run"})
        self.assertEqual(runs[0]["reasons"], [said])
        for r in runs[1:]:
            self.assertIsNone(r.get("started"))
            self.assertIn("in stream-pin-2h.LAN the victim never connected", r["reasons"][0])
        self.assertIn("schedule: NOT KEPT: 1 of 12", out)

    def test_story_27_6_a_leg_with_no_two_machine_mode_is_planned_and_never_started(self):
        said = "Fail: the recreated victim did not dial its honest peer: it never connected"
        with mock.patch.object(T, "LEGS", [*T.LEGS, UNBUILT]):
            code, out = self.run_session("--legs", "stream-pin-2h,unbuilt-2h", "--profiles", "LAN")
            self.assertEqual(code, 0, out)
            self.assertIn("1 of 1 runs started and stopped, 1 planned as NOT RUN", out)
            self.assertEqual(self.session()["runs"][1]["reasons"], [UNBUILT["not_run"]])
            shutil.rmtree(self.tmp / "testnet" / "results" / "two-host")
            self.run_session("--legs", "stream-pin-2h,unbuilt-2h", "--profiles", "LAN", env={"FAKE_LEG_BROKE": said})
            self.assertEqual(self.session()["runs"][1]["reasons"], [UNBUILT["not_run"]])      # its own reason stays

    def test_story_27_6_any_other_broken_leg_does_not_end_the_session(self):
        code, out = self.run_session(env={"FAKE_LEG_BROKE": "Fail: a hostile container printed no line"})
        self.assertEqual(code, 2, out)
        self.assertEqual(len(FakePeer.events), 24)


# Stands where `agc_node` stands: `--init` writes an identity, and a run answers the tip query on the port it is given.
FAKE_NODE = """#!{python}
import http.server, json, pathlib, sys
args = sys.argv[1:]
base = pathlib.Path(args[args.index("-b") + 1])
if "--init" in args:
    (base / "localnet" / "config" / "base_node_id.json").write_text('// id\\n{{"public_key": "{pk}", "node_id": "{nid}"}}')
    sys.exit(0)
port = int(next(a.split("=")[1] for a in args if a.startswith("base_node.http_wallet_query_service.port=")))

class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(b'{{"health": "healthy"}}')

    def log_message(self, *a):
        pass

http.server.HTTPServer(("127.0.0.1", port), H).serve_forever()
"""


def free_port():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


class Peer(unittest.TestCase):
    def test_story_27_6_the_honest_node_and_the_real_shaper_start_and_stop(self):
        tmp = Path(tempfile.mkdtemp(prefix="agc-two-host-test-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        node = tmp / "agc_node"
        node.write_text(FAKE_NODE.format(python=sys.executable, pk="ab" * 32, nid="cd" * 13))
        node.chmod(0o755)
        with mock.patch.object(AN, "BIN", tmp), mock.patch.dict(AN.PORTS, {"p2p": free_port()}), \
                mock.patch.dict(T.CFG, {"http": free_port(), "real_p2p": free_port(), "up_wait_s": 30}):
            peer = T.HonestPeer(tmp, "127.0.0.1", "HOME")
            try:
                self.assertEqual(peer.start(), ("ab" * 32, "cd" * 13))
                self.assertEqual((peer.died(), len(peer.alive())), ([], 2))
                self.assertEqual(peer.stats()["profile"]["name"], "HOME")
                self.assertEqual(peer.stats()["fronts"][0]["listen"], f"127.0.0.1:{AN.PORTS['p2p']}")
            finally:
                peer.stop()
            self.assertEqual(peer.alive(), [])
            self.assertEqual(peer.stats()["state"], "stopped")


# Stands where `attack_matrix.py` stands: told to stop, it takes a few seconds to tear down, as ten containers do.
SLOW_LEG = """import pathlib, signal, sys, time
def stop(*_):
    time.sleep(7)
    pathlib.Path("torn-down").touch()
    sys.exit(2)
signal.signal(signal.SIGTERM, stop)
pathlib.Path("leg-running").touch()
time.sleep(600)
"""

# The session in its own process, so that a real signal reaches it.
DRIVER = """import json, pathlib, sys
sys.path.insert(0, {here!r})
import addr_net as AN
import two_host_session as T
T.REPO = AN.BIN = pathlib.Path({tmp!r})
AN.PORTS["p2p"] = {p2p}
T.CFG.update({{"grpc": {grpc}, "http": {http}, "real_p2p": {real}, "red_front": {red}, "forward": {forward}, "sample_every_s": 0.1, "up_wait_s": 30}})
T.probe = lambda *a: {machine!r}
T.reach_problem = lambda *a: None
T.check_address = lambda a: a
T.AN.mem_available_mb = lambda: 16000
T.os.getloadavg = lambda: (0.1, 0.1, 0.1)
sys.exit(T.main(["run", "--honest-address", "127.0.0.1", "--session", "s", "--legs", "stream-pin-2h", "--run-dir", {tmp!r} + "/agc-two-host"]))
"""


def kill_all_of(tmp):
    """Whatever a failed test left behind: every process whose command line names this directory."""
    for p in Path("/proc").glob("[0-9]*"):
        try:
            if str(tmp).encode() in (p / "cmdline").read_bytes() and int(p.name) != os.getpid():
                os.kill(int(p.name), signal.SIGKILL)
        except (OSError, ValueError):
            pass


class Signalled(unittest.TestCase):
    def one_signal(self, sig):
        tmp = Path(tempfile.mkdtemp(prefix="agc-two-host-test-"))
        self.addCleanup(shutil.rmtree, tmp, True)
        self.addCleanup(kill_all_of, tmp)
        (tmp / "testnet" / "scripts").mkdir(parents=True)
        (tmp / "testnet" / "scripts" / "attack_matrix.py").write_text(SLOW_LEG)
        for name in T.ONE_MACHINE_RESULTS:
            (tmp / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(T.REPO / name, tmp / name)
        node = tmp / "agc_node"
        node.write_text(FAKE_NODE.format(python=sys.executable, pk="ab" * 32, nid="cd" * 13))
        node.chmod(0o755)
        ports = {k: free_port() for k in ("p2p", "grpc", "http", "real", "red", "forward")}
        (tmp / "driver.py").write_text(DRIVER.format(here=str(HERE), tmp=str(tmp), machine=machine(), **ports))
        held = [("127.0.0.1", ports["http"]), ("127.0.0.1", ports["p2p"])]      # the node's and the shaper's
        # SIGINT ignored at the start, as a shell's background job has it
        ignore = (lambda: signal.signal(signal.SIGINT, signal.SIG_IGN)) if sig == signal.SIGINT else None
        with open(tmp / "out.txt", "w") as out:
            p = subprocess.Popen([sys.executable, str(tmp / "driver.py")], stdout=out, stderr=subprocess.STDOUT, preexec_fn=ignore,
                                 start_new_session=True)
        said = lambda: (tmp / "out.txt").read_text()      # noqa: E731
        end = time.monotonic() + 60
        while not (tmp / "leg-running").exists():
            self.assertTrue(p.poll() is None and time.monotonic() < end, said())
            time.sleep(0.05)
        self.assertEqual(len(T.listening(held)), 2)
        p.send_signal(sig)
        end = time.monotonic() + 5
        while T.listening(held) and time.monotonic() < end:
            time.sleep(0.05)
        self.assertEqual(T.listening(held), [], f"the node and the shaper still run while the leg tears down: {said()}")
        self.assertFalse((tmp / "torn-down").exists())
        p.send_signal(sig)      # a second one does not cut the stop short
        self.assertEqual(p.wait(timeout=60), 2, said())
        self.assertTrue((tmp / "torn-down").exists(), said())
        runs = json.loads((tmp / "testnet" / "results" / "two-host" / "s" / "session.json").read_text())["runs"]
        self.assertEqual([r["verdict"] for r in runs], ["not_run"] * 4)
        self.assertIn("got a signal", runs[0]["reasons"][0])
        self.assertTrue(runs[0]["started"] and runs[0]["stopped"])
        self.assertEqual(runs[0]["leftovers"], [])
        self.assertIsNone(runs[1].get("started"))

    def test_story_27_6_sigterm_stops_everything(self):
        self.one_signal(signal.SIGTERM)

    def test_story_27_6_sigint_stops_everything_in_a_background_job_too(self):
        self.one_signal(signal.SIGINT)

    def test_story_27_6_sighup_stops_everything(self):
        self.one_signal(signal.SIGHUP)


if __name__ == "__main__":
    unittest.main()
