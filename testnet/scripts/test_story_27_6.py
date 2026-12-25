#!/usr/bin/env python3
"""Story 27.6: the two-machine session's judges, and its flow with stand-ins for the node and the leg. No agc_node, no docker, no ssh.
python3 -m unittest testnet/scripts/test_story_27_6.py"""
import argparse
import contextlib
import io
import json
import os
import shutil
import socket
import sys
import tempfile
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


# Stands where `attack_matrix.py` stands in a clone: the session's own shell line starts it, and the real parser reads the peer the session describes.
FAKE_LEG = """import json, os, sys, time
sys.path.insert(0, {here!r})
import attack_matrix as M
args = dict(zip(sys.argv[1::2], sys.argv[2::2]))
peer = M.external_peer(args["--honest-peer"])
if os.environ.get("FAKE_LEG") == "hang":
    time.sleep(600)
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

    def run_session(self, *extra, load=0.1, env=None, memory=16000):
        out = io.StringIO()
        with mock.patch.object(T, "REPO", self.tmp), mock.patch.object(T, "HonestPeer", FakePeer), mock.patch.object(T, "probe", lambda *a: self.machine), \
                mock.patch.object(T, "listening", lambda ports: []), mock.patch.object(T.os, "getloadavg", lambda: (load, load, load)), \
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


if __name__ == "__main__":
    unittest.main()
