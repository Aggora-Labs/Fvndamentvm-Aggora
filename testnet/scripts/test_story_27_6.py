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
import hostplan as HP  # noqa: E402
import two_host_session as T  # noqa: E402

PEER = {"pk": "ab" * 32, "node_id": "cd" * 13, "v4": "192.0.2.7", "grpc": "127.0.0.1:30200", "http": "http://127.0.0.1:30201"}
NAMED = f"2026-01-01 Peer connection for node '{PEER['node_id']}' transitioned from Connecting to Connected"


def machine(**over):
    return {"cores": 8, "load1": 0.5, "mem_available_mb": 16000, "busy": [], "sessions": [], "ports_in_use": [], "head": "a" * 40,
            "sha256": {"agc_node": "1", "agc_miner": "2", "agc_hostile_peer": "3"}, "containers": [], "networks": [], "image": True, "docker_error": None,
            "require_file_present": False, **over}


class Plan(unittest.TestCase):
    def test_story_27_6_twelve_runs_leg_by_leg_baseline_first_and_the_gate_leg_planned_as_not_run(self):
        plan = T.planned([x["name"] for x in T.LEGS], list(T.PROFILES))
        self.assertEqual(len(plan), 12)
        self.assertEqual([p["profile"] for p in plan[:4]], ["LAN", "HOME", "THIN", "FAR"])
        self.assertEqual({p["leg"] for p in plan if p["not_run"]}, {"gate-chain-2h"})
        self.assertEqual({p["matrix"] for p in plan if not p["not_run"]}, {"stream-pin", "identity-churn"})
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
        plan = T.planned(["stream-pin-2h", "gate-chain-2h"], ["LAN"])
        ran = {"id": "stream-pin-2h.LAN", "started": "t", "stopped": "t", "verdict": "pass", "leftovers": []}
        skipped = {"id": "gate-chain-2h.LAN", "verdict": "not_run"}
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
        self.assertEqual(sorted(figures), ["identity-churn", "stream-pin"])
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
        self.assertEqual([r["name"] for r in M.TABLE if M.takes_external_peer(r)], ["stream-pin", "stream-drip", "identity-churn"])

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


# Stands where `attack_matrix.py` stands in a clone: the session's own shell line starts it, and the real parser reads the peer the session describes.
FAKE_LEG = """import json, os, sys, time
sys.path.insert(0, {here!r})
import attack_matrix as M
args = dict(zip(sys.argv[1::2], sys.argv[2::2]))
peer = M.external_peer(args["--honest-peer"])
if os.environ.get("FAKE_LEG") == "hang":
    time.sleep(600)
if os.environ.get("FAKE_LEG_BROKE"):
    open(f"{{args['--out']}}/{{args['--leg']}}.json", "w").write(json.dumps({{"verdict": "not_run", "reasons": [os.environ["FAKE_LEG_BROKE"]]}}))
    sys.exit(2)
open(f"{{args['--out']}}/{{args['--leg']}}.json", "w").write(json.dumps(
    {{"verdict": "pass", "reasons": [peer["profile"]], "honest_block": {{"seconds": 1.0, "bound_s": 275.0}}}}))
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
        self.machine = machine()
        self.unreachable = None

    def run_session(self, *extra, load=0.1, env=None, memory=16000):
        out = io.StringIO()
        with mock.patch.object(T, "REPO", self.tmp), mock.patch.object(T, "HonestPeer", FakePeer), mock.patch.object(T, "probe", lambda *a: self.machine), \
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
        self.assertIn("schedule: OK: 8 of 8 runs started and stopped, 4 planned as NOT RUN", out)
        self.assertEqual(FakePeer.events, [(e, p) for _leg in range(2) for p in T.PROFILES for e in ("start", "stop")])
        s = self.session()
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
        for r in runs[1:4] + runs[8:]:
            self.assertIsNone(r.get("started"))
            self.assertIn("in stream-pin-2h.LAN the victim never connected", r["reasons"][0])
        for r in runs[4:8]:      # planned as NOT RUN: their own reason stays
            self.assertIn("no two-machine mode yet", r["reasons"][0])
        self.assertIn("schedule: NOT KEPT: 1 of 8", out)

    def test_story_27_6_any_other_broken_leg_does_not_end_the_session(self):
        code, out = self.run_session(env={"FAKE_LEG_BROKE": "Fail: a hostile container printed no line"})
        self.assertEqual(code, 2, out)
        self.assertEqual(len(FakePeer.events), 16)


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
T.CFG.update({{"grpc": {grpc}, "http": {http}, "real_p2p": {real}, "sample_every_s": 0.1, "up_wait_s": 30}})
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
        ports = {k: free_port() for k in ("p2p", "grpc", "http", "real")}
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
