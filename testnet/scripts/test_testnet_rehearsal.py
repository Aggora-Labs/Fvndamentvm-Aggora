#!/usr/bin/env python3
"""The server run's driver (`testnet_rehearsal.py`) against stand-in scripts: every check is shown passing and failing, and no node is started.

    python3 -m unittest testnet/scripts/test_testnet_rehearsal.py

The judges are also run on what the real code prints and records, with the nodes replaced, and on the recorded live split of 2026-11-16.
NOT tested here, because it needs the real programs: a whole run.
"""
import argparse
import contextlib
import io
import json
import os
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
import agcnet  # noqa: E402
import netcfg  # noqa: E402
import testnet_rehearsal as R  # noqa: E402

# One Python file stands in for every script the driver runs. `how` (a JSON file) names what each of them does wrong.
FAKE = r'''
import json, os, sys, time
name, args = sys.argv[1], sys.argv[2:]
how = json.load(open(os.environ["FAKE_HOW"]))
run = os.environ["AGC_TESTNET_RUN"]
open(os.environ["FAKE_LOG"], "a").write(name + " " + " ".join(args) + "\n")
wrong = how.get(name, {})
if wrong.get("hang"):
    open(os.environ["FAKE_PID"], "w").write(str(os.getpid()))
    time.sleep(600)
if wrong.get("signal_parent"):
    os.kill(os.getppid(), 15)
    time.sleep(600)

def result(prefix, data):
    os.makedirs(run + "/results", exist_ok=True)
    json.dump(data, open(f"{run}/results/{prefix}-1.json", "w"))

if name == "up.sh":
    os.makedirs(run, exist_ok=True)
    network = wrong.get("network") or (args[args.index("--network") + 1] if "--network" in args else "localnet")
    n = wrong.get("nodes", 10)
    json.dump({"network": network, "nodes": n, "node": [{}] * n, "base_port": 28100, "build": {"agc_node_bin": os.environ["HOME"] + "/bin/agc_node"}},
              open(run + "/testnet.json", "w"))
elif name == "mine.sh" and not wrong.get("silent"):
    print("[10:00:00] block 1/10: target 60000 at 900 H/s: expect 67 s, give up after 747 s")
    print("[10:00:00] PASS: 10 blocks mined at node 0")
elif name == "assert_single_tip.sh" and not wrong.get("no_result"):
    result("single_tip", {"nodes": 10, "tip_height": wrong.get("tip", 10), "headers_compared": wrong.get("compared", 10 * (wrong.get("tip", 10) + 1))})
elif name == "status.sh":
    for i in range(wrong.get("rows", 10)):
        tip = ("bb" if i == wrong.get("forked") else "aa") * 8
        print(f"node {i:2d}  height    10  tip {tip}  synced=True")
    print("monerod   " + ("DOWN (x)" if wrong.get("no_monerod") else "height 12  top ab  difficulty 1"))
elif name == "report.sh":
    ring = [[i, (i + 1) % 10] for i in range(10)]
    result("report", {"topology": {"edges": wrong.get("edges", ring)}})
elif name == "restart_node.sh":
    result("restart", {"network": "testnet", "victim": 9, "blocks_missed": wrong.get("missed", 3), "final_height": 13})
elif name in ("agc_live.py", "term_boundary_e2e.sh", "rekey_drill.sh") and "--past-cap" not in args:
    if not wrong.get("accepts"):
        sys.exit(name + " is LocalNet only and this network was started with --network testnet. Nothing was run.")
elif name == "agc_live.py":
    if wrong.get("no_record"):
        sys.exit(1)
    stuck = {str(i): {"seconds_after_heal": 40.0 + i} for i in range(wrong.get("stuck", 5))}
    past = {"losing_blocks": 1540, "winning_blocks": 1560, "max_rewind_depth": 1440, "stuck": stuck, "every_losing_node_stuck": len(stuck) == 5,
            "observed_s": 600, "health_at_end": {}, "recovery": {str(i): {"path": "RESYNC_FROM_SCRATCH"} for i in range(5)}}
    res = {"verdict": wrong.get("verdict", "PASS"), "liveness_verdict": "pass",
           "partition_heal": {"diverged": {"a": {"height": 1540}, "b": {"height": 1560}}, "past_cap": past}}
    if wrong.get("unwatched"):
        del past["every_losing_node_stuck"]
    result("agc_live_2_6h", res)
    sys.exit(0 if res["verdict"] == "PASS" else 1)
if wrong.get("fail"):
    sys.exit(f"{name} broke")
'''

SCRIPTS = ("up.sh", "down.sh", "mine.sh", "assert_single_tip.sh", "status.sh", "report.sh", "restart_node.sh", "term_boundary_e2e.sh", "rekey_drill.sh", "agc_live.py")
FREE = {"cores": 12, "load1": 1.0, "mem_total_gb": 16.1, "mem_available_mb": 11_000, "disk_free_gb": 23.0, "busy": [], "sessions": []}


def drive(args=(), how=None, machine=None, after=(), sessions=(), listening=()):
    """(exit status, record, the calls made, the pid of a hung stand-in). `after`, `sessions`, `listening`: what is still there after the stop."""
    with tempfile.TemporaryDirectory() as d:
        d = Path(d)
        (d / "fake.py").write_text(FAKE)
        for name in SCRIPTS:
            body = f'exec {sys.executable} "{d}/fake.py" {name} "$@"\n' if name.endswith(".sh") else \
                f"import os, sys\nos.execv(sys.executable, [sys.executable, {str(d / 'fake.py')!r}, {name!r}, *sys.argv[1:]])\n"
            (d / name).write_text(body)
        (d / "how").write_text(json.dumps(how or {}))
        env = {"FAKE_HOW": str(d / "how"), "FAKE_LOG": str(d / "log"), "FAKE_PID": str(d / "pid"), "AGC_TESTNET_RUN": str(d / "run")}
        procs = [(1000 + k, [p]) for k, p in enumerate(after)]
        handlers = {s: signal.getsignal(s) for s in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)}
        try:
            with mock.patch.dict(os.environ, env), mock.patch.object(R, "HERE", d), mock.patch.object(R.agcnet, "RUN", d / "run"), \
                    mock.patch.object(R, "probe", return_value={**FREE, **(machine or {})}), mock.patch.dict(R.CFG, {"grace_s": 5}), \
                    mock.patch.object(R.TH, "read_processes", return_value=(procs, set())), mock.patch.object(R.TH, "tmux_sessions", return_value=list(sessions)), \
                    mock.patch.object(R.agcnet, "port_listening", lambda p: p in listening), \
                    contextlib.redirect_stdout(io.StringIO()), contextlib.redirect_stderr(io.StringIO()):
                code = R.main([*args, "--record", str(d / "record.json")])
        finally:
            for s, h in handlers.items():
                signal.signal(s, h)
        text = (d / "record.json").read_text()
        calls = (d / "log").read_text().splitlines() if (d / "log").exists() else []
        pid = int((d / "pid").read_text()) if (d / "pid").exists() else None
    return code, json.loads(text), calls, pid


def verdicts(record):
    return {c["name"]: c["verdict"] for c in record["checks"]}


class TenNodes(unittest.TestCase):
    def test_a_good_run_passes_and_says_awards_were_not_run(self):
        code, record, calls, _ = drive()
        self.assertEqual((code, record["verdict"]), (0, "passed"), record["checks"])
        self.assertEqual(verdicts(record), {"start": "passed", "ten_blocks": "passed", "one_tip": "passed", "status": "passed", "links": "passed", "restart": "passed",
                                            "localnet_drivers_refuse": "passed", "awards": "not run", "stop": "passed", "nothing_left": "passed"})
        self.assertIn("up.sh --nodes 10 --network testnet --build", calls)
        self.assertEqual(calls[-1].split()[0], "down.sh")
        self.assertIn("placeholder", next(c["why"] for c in record["checks"] if c["name"] == "awards"))
        self.assertNotIn(str(Path.home()), json.dumps(record))

    def test_every_check_can_fail_and_the_network_is_still_stopped(self):
        far = [[i, (i + 1) % 10] for i in range(10)] + [[0, 5]]
        for check, how in (("start", {"up.sh": {"fail": True}}), ("start", {"up.sh": {"network": "localnet"}}), ("start", {"up.sh": {"nodes": 9}}),
                           ("ten_blocks", {"mine.sh": {"fail": True}}), ("ten_blocks", {"mine.sh": {"silent": True}}),
                           ("one_tip", {"assert_single_tip.sh": {"fail": True}}), ("one_tip", {"assert_single_tip.sh": {"tip": 9}}),
                           ("one_tip", {"assert_single_tip.sh": {"compared": 100}}), ("one_tip", {"assert_single_tip.sh": {"no_result": True}}),
                           ("status", {"status.sh": {"rows": 9}}), ("status", {"status.sh": {"forked": 3}}), ("status", {"status.sh": {"no_monerod": True}}),
                           ("links", {"report.sh": {"edges": far}}), ("links", {"report.sh": {"edges": [[0, 1]]}}),
                           ("restart", {"restart_node.sh": {"fail": True}}), ("restart", {"restart_node.sh": {"missed": 0}}),
                           ("localnet_drivers_refuse", {"rekey_drill.sh": {"accepts": True}}), ("localnet_drivers_refuse", {"agc_live.py": {"accepts": True}}),
                           ("stop", {"down.sh": {"fail": True}})):
            with self.subTest(check=check, how=how):
                code, record, calls, _ = drive(how=how)
                self.assertEqual((code, record["verdict"], verdicts(record)[check]), (1, "failed", "failed"), record["checks"])
                self.assertTrue(any(c.startswith("down.sh") for c in calls))
                self.assertIn("nothing_left", verdicts(record))

    def test_a_check_that_needs_a_failed_one_is_not_run(self):
        record = drive(how={"mine.sh": {"fail": True}})[1]
        self.assertEqual([verdicts(record)[c] for c in ("one_tip", "status", "links", "restart")], ["not run"] * 4)

    def test_what_is_left_after_the_stop_fails_the_run(self):
        for left in ({"after": ("agc_miner",)}, {"after": ("monerod",)}, {"sessions": ("agc-testnet",)}, {"listening": (28231,)}):
            with self.subTest(left=left):
                code, record, _, _ = drive(**left)
                self.assertEqual((code, verdicts(record)["nothing_left"]), (1, "failed"))

    def test_a_busy_or_small_machine_starts_nothing(self):
        for machine in ({"load1": 7.0}, {"busy": ["xmrig (pid 4)"]}, {"busy": ["cargo (pid 5)"]}, {"sessions": ["agc-testnet"]},
                        {"mem_total_gb": 15.0}, {"mem_available_mb": 6000}, {"disk_free_gb": 14.0}):
            with self.subTest(machine=machine):
                code, record, calls, _ = drive(machine=machine)
                self.assertEqual((code, record["verdict"], record["checks"], calls), (2, "not run", [], []))
                self.assertTrue(record["why"])

    def test_a_step_that_hangs_is_ended_and_the_network_is_stopped(self):
        real = R.Run.command

        def short(run, argv, timeout):
            return real(run, argv, 2 if str(argv[1]).endswith("mine.sh") else 60)

        t0 = time.monotonic()
        with mock.patch.object(R.Run, "command", short):
            code, record, calls, pid = drive(how={"mine.sh": {"hang": True}})
        self.assertLess(time.monotonic() - t0, 40)
        self.assertEqual((code, verdicts(record)["ten_blocks"]), (1, "failed"))
        self.assertIn("did not end", next(c["why"] for c in record["checks"] if c["name"] == "ten_blocks"))
        with self.assertRaises(ProcessLookupError):
            os.kill(pid, 0)
        self.assertTrue(calls[-1].startswith("down.sh"))

    def test_a_signal_stops_the_network_and_writes_a_record_that_does_not_pass(self):
        code, record, calls, _ = drive(how={"status.sh": {"signal_parent": True}})
        self.assertEqual((code, record["verdict"], verdicts(record)["status"], verdicts(record)["stop"]), (1, "not run", "not run", "passed"), record["checks"])
        self.assertFalse(any(c.startswith("restart_node.sh") for c in calls))


class TheStateDirectory(unittest.TestCase):
    def test_the_scripts_write_where_this_program_reads(self):
        """In a process of its own, as a user starts it: an import changes the two variables behind this program's back."""
        code = ("import testnet_rehearsal as R, agcnet; e = R.child_env(); "
                "print(e['AGC_TESTNET_RUN'] == str(agcnet.RUN), e['AGC_TESTNET_SESSION'], R.os.environ['AGC_TESTNET_SESSION'])")
        env = {k: v for k, v in os.environ.items() if not k.startswith("AGC_")}
        out = subprocess.run([sys.executable, "-c", code], cwd=Path(R.__file__).parent, env=env, capture_output=True, text=True, check=True).stdout.split()
        self.assertEqual(out[:2], ["True", agcnet.SESSION_DEFAULT])
        self.assertNotEqual(out[2], agcnet.SESSION_DEFAULT, "the import no longer changes them: child_env has nothing left to do")


class WhatTheRealCodeLeaves(unittest.TestCase):
    """The judges on the real code's own output, so that a changed line or key fails here and not at the end of a server run."""
    TIP = {"height": 10, "hash": "ab" * 32, "synced": True}

    def net(self):
        return mock.Mock(n=10, miners=[0], cfg={"proxies": False}, network="testnet")

    def said(self, function, args, **replaced):
        lines, saved = [], {}

        def save(net, name, data):
            saved[name] = data
            return name

        replaced = {"Net": self.net, "preflight": lambda net: None, "say": lines.append, "save": save, "floor_note": lambda net: "", **replaced}
        with mock.patch.multiple(agcnet, **replaced), contextlib.redirect_stdout(io.StringIO()) as out:
            self.assertEqual(function(args), 0)
        return "\n".join(lines) + out.getvalue(), saved

    def test_status(self):
        out = self.said(agcnet.cmd_status, argparse.Namespace(), tips=lambda net: {i: self.TIP for i in range(10)},
                        monero_info=lambda net: {"height": 12, "top_block_hash": "cd" * 32, "difficulty": 1})[0]
        self.assertIn("height 10", R.judge_status(out))

    def test_one_tip_and_the_mining_line(self):
        agree = {"tip_height": 10, "tip_hash": "ab" * 32, "headers_compared": 110, "canon": [{}] * 11}
        saved = self.said(agcnet.cmd_assert_single_tip, argparse.Namespace(no_mine=True, seed=1, settle=1.0, sequential=1, blocks=1, interval=1.0),
                          wait_single_tip=lambda *a, **k: (True, {}, 0.0), chain_agreement=lambda net: agree)[1]
        self.assertIn("0..10", R.judge_one_tip(saved["single_tip"]))
        said = self.said(agcnet.cmd_mine, argparse.Namespace(miners="", blocks=10, threads=None), mine_with_agc_miner=lambda *a: [{}] * 10,
                         require_agreement=lambda *a, **k: {}, chain_agreement=lambda net: agree)[0]
        self.assertIn("PASS: 10 blocks mined", said)

    def test_the_restart_record(self):
        before, after = {"height": 10, "hash": "ab" * 32}, {"height": 13, "hash": "cd" * 32}
        saved = {}
        with mock.patch.multiple(agcnet, require_agreement=lambda *a, **k: {}, tip=lambda net, i: before, kill_node=lambda net, i: 1, start_node=lambda net, i: None,
                                 mine_with_agc_miner=lambda *a: [], live_tip=lambda net, nodes: after, check_came_back_at_height=lambda *a: None,
                                 chain_agreement=lambda net: {"tip_height": 13, "tip_hash": "cd" * 32}, say=lambda line: None, floor_note=lambda net: "",
                                 save=lambda net, name, data: saved.update(data)):
            agcnet._restart_node_agc_miner(argparse.Namespace(settle=1.0, while_down=3, rejoin_timeout=1.0, threads=None), self.net(), 9, {})
        self.assertIn("missed 3 blocks", R.judge_restart(saved))

    def test_the_refusal(self):
        R.judge_refusal("a driver", 1, netcfg.refusal("a driver"))
        with self.assertRaises(R.Bad):
            R.judge_refusal("a driver", 1, "Traceback: agc_node is missing")

    def test_the_recorded_split_had_no_loser_saying_stuck_and_that_fails(self):
        (path,) = (HERE.parent / "results" / "story-16-17").glob("partition_past_cap-*.json")
        record = json.loads(path.read_text())
        with self.assertRaisesRegex(R.Bad, "0 of 5 losing nodes"):
            R.judge_stuck(record)
        self.assertIn("RESYNC_FROM_SCRATCH", R.judge_recovered(record))


class DeepSplit(unittest.TestCase):
    def test_it_runs_on_localnet_and_passes_when_every_loser_says_stuck(self):
        with mock.patch.object(R, "PAY_TOOL", Path(__file__)):
            code, record, calls, _ = drive(["--deep-split", "--no-build"])
        self.assertEqual((code, record["verdict"]), (0, "passed"), record["checks"])
        self.assertIn("up.sh --nodes 10 --network localnet", calls)
        self.assertIn("agc_live.py partition-heal --past-cap --stuck-timeout 600", calls)

    def test_without_the_payment_tool_of_its_last_check_it_starts_no_node(self):
        with mock.patch.object(R, "PAY_TOOL", Path("/nowhere/agc_pay")):
            code, record, calls, _ = drive(["--deep-split", "--no-build"])
        self.assertEqual((code, verdicts(record)["start"]), (1, "failed"), record["checks"])
        self.assertNotIn("up.sh", calls)

    def test_a_loser_that_does_not_say_stuck_fails_that_check_alone(self):
        code, record, _, _ = drive(["--deep-split"], how={"agc_live.py": {"stuck": 4}})
        self.assertEqual((code, verdicts(record)["losers_say_stuck"], verdicts(record)["losers_recovered"]), (1, "failed", "passed"))

    def test_no_observation_is_not_run_and_a_failed_recovery_fails(self):
        for how, stuck, recovered in (({"unwatched": True}, "not run", "passed"), ({"no_record": True}, "not run", "not run"),
                                      ({"verdict": "FAIL: node 3 did not reach the winning tip"}, "passed", "failed")):
            with self.subTest(how=how):
                code, record, _, _ = drive(["--deep-split"], how={"agc_live.py": how})
                self.assertEqual((code, verdicts(record)["losers_say_stuck"]), (1, stuck), record["checks"])
                self.assertEqual(verdicts(record)["losers_recovered"], recovered)


if __name__ == "__main__":
    unittest.main()
