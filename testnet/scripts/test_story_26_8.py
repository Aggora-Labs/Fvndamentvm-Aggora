#!/usr/bin/env python3
"""Story 26.8: ten nodes start with the testnet's own settings. Command lines, ports and settings for both networks, with no node started.

    python3 -m unittest testnet/scripts/test_story_26_8.py

`up.sh` runs against a copy of the scripts with the stubs of `test_up_hostplan.py` (no tmux, node, miner or monerod runs). NOT tested here, because it
needs the real programs: that ten nodes agree on TestNet, that pinned peers with `connect_only` reach Listening, and the mining times.
"""
import argparse
import json
import os
import re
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
import test_up_hostplan as U  # noqa: E402

ROOT = HERE.parents[1]

# A release build: no published seed in it. It writes the identity under the network it is given.
STUB_RELEASE_NODE = """#!/usr/bin/env bash
net=""
while [ $# -gt 0 ]; do case "$1" in -b) base="$2"; shift 2 ;; --network) net="$2"; shift 2 ;; --init) init=1; shift ;; *) shift ;; esac; done
if [ -n "${init:-}" ]; then
  n="$(basename "$base")"; n="${n#node}"
  mkdir -p "$base/$net/config"
  printf '// stub\\n{"public_key":"%064x"}\\n' "$((n + 1))" > "$base/$net/config/base_node_id.json"
fi
exit 0
"""


SOLVE = "node/applications/agc_node/src/miner_solve.rs"

# Stands in for agc_miner: the three calls the driver makes. FAKE (a JSON file) says how it behaves; every call is logged; a mining run writes its pid.
FAKE_MINER = """#!/usr/bin/env python3
import json, os, sys, time
cfg = json.load(open(os.environ["FAKE_CFG"]))
args = sys.argv[1:]
with open(cfg["log"], "a") as f:
    f.write(json.dumps(args) + "\\n")
if "--hashrate-seconds" in args:
    print(json.dumps({"hashes_per_second": cfg.get("rate", 1000.0), "build_seconds": 5.0}))
elif "--probe" in args:
    probes = sum('--probe' in line for line in open(cfg["log"]))
    print(json.dumps({"target_difficulty": 60000 + 600 * (probes - 1)}))
else:
    open(cfg["pid"], "w").write(str(os.getpid()))
    for k in range(int(args[args.index("--blocks") + 1])):
        if k == cfg.get("fail_at"):
            sys.exit("agc_miner: refused")
        if k == cfg.get("hang_at"):
            time.sleep(600)
        print(json.dumps({"height": k + 1}), flush=True)
"""


def up(base: Path, args: list, env: dict = None, node: str = STUB_RELEASE_NODE):
    U.make_tree(base)
    U.put(base / SOLVE, (ROOT / SOLVE).read_text())
    U.put(base / "bin" / "agc_node", node)
    cp = U.run_up(base, args, env)
    run = base / "run"
    starts = {int(f.parent.name[4:]): f.read_text() for f in run.glob("node*/start.sh")}
    record = json.loads((run / "testnet.json").read_text()) if (run / "testnet.json").exists() else None
    calls = (base / "stub.log").read_text() if (base / "stub.log").exists() else ""
    return cp, starts, record, calls


def pinned(start: str) -> list:
    m = re.search(r"base_node\.pinned_peers=(\S+)", start)
    return m.group(1).replace("\\", "").split(",") if m else []


class SeedsNotPins(unittest.TestCase):
    def test_the_same_neighbours_are_seeds_and_no_peer_is_pinned(self):
        with tempfile.TemporaryDirectory() as a, tempfile.TemporaryDirectory() as b:
            plain = up(Path(a), ["--network", "testnet", "--force"])[1]
            cp, starts, _, _ = up(Path(b), ["--network", "testnet", "--force", "--seeds-not-pins"])
        self.assertEqual(cp.returncode, 0, cp.stderr)
        for i, s in starts.items():
            self.assertNotIn("pinned_peers", s)
            self.assertNotIn("connect_only", s)
            self.assertRegex(s, r"testnet\.p2p\.seeds\.dns_seeds= ")
            seeds = re.search(r"testnet\.p2p\.seeds\.peer_seeds=(\S+)", s).group(1).replace("\\", "").split(",")
            self.assertEqual(seeds, pinned(plain[i]))

    def test_localnet_refuses_the_option(self):
        with tempfile.TemporaryDirectory() as d:
            cp = up(Path(d), ["--force", "--seeds-not-pins"])[0]
        self.assertNotEqual(cp.returncode, 0)
        self.assertIn("--seeds-not-pins goes with --network testnet", cp.stderr + cp.stdout)


class TenNodesOnTestnet(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.tmp = tempfile.TemporaryDirectory()
        cls.cp, cls.starts, cls.record, cls.calls = up(Path(cls.tmp.name), ["--network", "testnet", "--force"])

    @classmethod
    def tearDownClass(cls):
        cls.tmp.cleanup()

    def test_story_26_8_every_node_starts_on_testnet_with_one_miner(self):
        self.assertEqual(self.cp.returncode, 0, self.cp.stderr)
        self.assertEqual(sorted(self.starts), list(range(10)))
        self.assertEqual((self.record["network"], self.record["miners"]), ("testnet", [0]))
        for s in self.starts.values():
            self.assertIn("--network testnet ", s)
            self.assertNotIn("localnet", s)
            self.assertNotIn("AGC_LOCALNET", s)

    def test_story_26_8_every_address_and_port_is_loopback_and_from_the_plan(self):
        ports = set()
        for i, s in self.starts.items():
            for address in re.findall(r"/ip4/([0-9.]+)", s) + re.findall(r"listen_ip=([0-9.]+)", s):
                self.assertEqual(address, "127.0.0.1", f"node {i}")
            own = {int(p) for p in re.findall(r"listener_address=/ip4/127\.0\.0\.1/tcp/(\d+)", s)}
            self.assertEqual(own, {28200 + 10 * i})
            ports |= own
        self.assertEqual(len(ports), 10)
        self.assertEqual([(n["p2p"], n["grpc"]) for n in self.record["node"]], [(28200 + 10 * i, 28201 + 10 * i) for i in range(10)])

    def test_story_26_8_each_node_talks_to_its_eight_pinned_neighbours_alone(self):
        links = {}
        for i, s in self.starts.items():
            self.assertIn("base_node.connect_only=true", s)
            self.assertRegex(s, r"testnet\.p2p\.seeds\.dns_seeds= ")
            self.assertRegex(s, r"testnet\.p2p\.seeds\.peer_seeds= ")
            peers = pinned(s)
            self.assertEqual(len(peers), 8, "the node takes at most 8 pinned peers")
            links[i] = {(int(p.rsplit("/", 1)[1]) - 28200) // 10 for p in peers}
        for i, others in links.items():
            self.assertNotIn(i, others)
            self.assertNotIn((i + 5) % 10, others)
            for j in others:
                self.assertIn(i, links[j], "both ends of a link must name each other")

    def test_story_26_8_the_waits_come_from_the_block_time(self):
        script = (HERE / "up.sh").read_text()
        self.assertIn(f"BLOCK_TIME={netcfg.block_time_s()} ", script)
        self.assertNotRegex(script, r"TIMEOUT=\d+ wait_for (monerod_up|http_up|listening)")
        self.assertIn("mine.sh --blocks 10", self.cp.stdout)
        self.assertIn("Story 26.7", self.cp.stdout)


class Refusals(unittest.TestCase):
    def refused(self, args, env=None, node=STUB_RELEASE_NODE):
        with tempfile.TemporaryDirectory() as d:
            cp, starts, record, calls = up(Path(d), ["--force", *args], env, node)
        self.assertNotEqual(cp.returncode, 0, cp.stdout)
        self.assertEqual((starts, record), ({}, None))
        self.assertNotIn("new-session", calls)
        return cp.stderr

    def test_story_26_8_a_binary_with_the_published_key_is_refused_on_testnet(self):
        self.assertIn("published key", self.refused(["--network", "testnet"], node=U.STUB_NODE))

    def test_story_26_8_localnet_switches_and_modes_are_refused_on_testnet(self):
        for env in ({"AGC_LOCALNET_FREE_DIFFICULTY": "1"}, {"AGC_LOCALNET_LIST7_HEIGHT": "5"}, {"AGC_FOUNDATION_MULTISIG": "1"},
                    {"TARI_BASE_NODE__PINNED_PEERS": "x"}, {"AGC_CARGO_FLAGS": "--features localnet-checkpoint-signer"}):
            self.assertIn("testnet", self.refused(["--network", "testnet"], env), env)
        self.assertIn("LocalNet only", self.refused(["--network", "testnet", "--mode", "addr"]))
        self.assertIn("at least 2", self.refused(["--network", "testnet", "--nodes", "1"]))
        self.assertIn("localnet or testnet", self.refused(["--network", "mainnet"]))


class Memory(unittest.TestCase):
    def test_story_26_8_the_estimate_says_whether_the_fast_miner_fits(self):
        # The machine's memory is given, never read: a busy machine must not change the answer.
        for available, mode in ((64_000, "FAST mode"), (6_000, "LIGHT mode")):
            with tempfile.TemporaryDirectory() as d:
                U.put(Path(d) / "meminfo", f"MemTotal: 99999999 kB\nMemAvailable: {available * 1024} kB\n")
                cp = up(Path(d), ["--network", "testnet", "--force"], {"AGC_MEMINFO": str(Path(d) / "meminfo")})[0]
            self.assertEqual(cp.returncode, 0, cp.stderr)
            self.assertRegex(cp.stdout, rf"memory: ~\d+ MB for 10 nodes and the miner in {mode}.*; {available} MB available")


class DefaultIsLocalNet(unittest.TestCase):
    def test_story_26_8_naming_localnet_writes_what_the_default_writes(self):
        seen = []
        for args in (["--nodes", "3", "--force"], ["--nodes", "3", "--force", "--network", "localnet"]):
            with tempfile.TemporaryDirectory() as d:
                cp, starts, record, _ = up(Path(d), args, node=U.STUB_NODE)
                self.assertEqual(cp.returncode, 0, cp.stderr)
                record["build"] = None
                seen.append(U.normalise(json.dumps([starts, record], sort_keys=True), Path(d)))
        self.assertEqual(seen[0], seen[1])
        self.assertIn("--network localnet ", seen[0])
        self.assertNotIn("connect_only", seen[0])


class Mining(unittest.TestCase):
    """The mining driver against a fake `agc_miner`."""

    def mine(self, blocks, network="testnet", available=64_000, threads=None, **fake):
        net = Drivers.net(self, network, any_network=True)
        said = []
        with tempfile.TemporaryDirectory() as d:
            d = Path(d)
            U.put(d / "agc_miner", FAKE_MINER)
            (d / "cfg").write_text(json.dumps({"log": str(d / "log"), "pid": str(d / "pid"), **fake}))
            with mock.patch.dict(os.environ, {"AGC_NODE_BIN_DIR": str(d), "FAKE_CFG": str(d / "cfg")}), \
                    mock.patch.object(agcnet, "say", said.append), mock.patch.object(netcfg, "mem_available_mib", return_value=available), \
                    mock.patch.object(netcfg, "default_threads", return_value=6):
                try:
                    rows, failure = agcnet.mine_with_agc_miner(net, 0, blocks, threads), None
                except (agcnet.Fail, KeyboardInterrupt) as e:
                    rows, failure = None, e
            calls = [json.loads(line) for line in (d / "log").read_text().splitlines()]
            pid = int((d / "pid").read_text()) if (d / "pid").exists() else None
        return rows, failure, calls, said, pid

    def assert_ended(self, pid):
        self.assertIsNotNone(pid)
        with self.assertRaises(ProcessLookupError):
            os.kill(pid, 0)

    def mining_calls(self, calls):
        return [c for c in calls if "--monerod" in c]

    def test_story_26_8_one_fast_miner_process_mines_every_block(self):
        rows, failure, calls, said, pid = self.mine(3)
        self.assertIsNone(failure)
        self.assertEqual([r["height"] for r in rows], [1, 2, 3])
        (mining,) = self.mining_calls(calls)
        self.assertEqual((mining[mining.index("--blocks") + 1], mining[mining.index("--threads") + 1]), ("3", "6"))
        self.assertIn("--fast", mining)
        self.assertIn("--hashrate-seconds", calls[0])
        self.assertEqual(sum("--probe" in c for c in calls), 3, "the target is read for every block")
        self.assert_ended(pid)

    def test_story_26_8_the_limit_comes_from_the_measured_rate_and_the_target_in_force(self):
        self.assertAlmostEqual(netcfg.block_limit_s("testnet", 60_000, 1000.0), 10.309 * 60 + 60, delta=0.1)
        self.assertEqual(netcfg.block_limit_s("localnet"), 120)
        said = self.mine(2, rate=143.0)[3]
        self.assertIn("block 1/2: target 60000 at 143 H/s: expect 420 s, give up after 4390 s", said)      # plus the 5 s build
        self.assertIn("block 2/2: target 60600 at 143 H/s: expect 424 s, give up after 4429 s", said)

    def test_story_26_8_light_mode_is_said_aloud_and_threads_can_be_given(self):
        _, failure, calls, said, _ = self.mine(1, available=1000, threads=2)
        self.assertIsNone(failure)
        (mining,) = self.mining_calls(calls)
        self.assertNotIn("--fast", mining)
        self.assertEqual(mining[mining.index("--threads") + 1], "2")
        self.assertTrue(any("LIGHT mode" in line for line in said))

    def test_story_26_8_threads_default_to_the_physical_cores(self):
        cpuinfo = "\n\n".join(f"processor : {i}\nphysical id : 0\ncore id : {i % 6}" for i in range(12))
        self.assertEqual(netcfg.default_threads(cpuinfo, usable=12), 6)
        self.assertEqual(netcfg.default_threads("", usable=8), 4)
        self.assertEqual(netcfg.default_threads("", usable=1), 1)
        self.assertEqual(netcfg.fast_mib(6), 2080 + 256 + 128 + 18)
        self.assertEqual(netcfg.mem_available_mib("MemAvailable:    2048 kB\n"), 2)

    def test_story_26_8_a_failed_or_late_block_ends_the_miner(self):
        _, failure, _, _, pid = self.mine(3, fail_at=1)
        self.assertIn("refused", str(failure))
        self.assert_ended(pid)
        with mock.patch.object(netcfg, "block_limit_s", return_value=2.0):
            start = time.monotonic()
            _, failure, _, _, pid = self.mine(3, hang_at=1)
        self.assertIn("no block 2 of 3", str(failure))
        self.assertLess(time.monotonic() - start, 60)
        self.assert_ended(pid)

    def test_story_26_8_ctrl_c_ends_the_miner(self):
        def interrupted(net, node, _seen=[]):
            _seen.append(1)
            if len(_seen) > 1:
                time.sleep(1)      # the miner is up and hanging on block 2
                raise KeyboardInterrupt
            return 60_000

        with mock.patch.object(agcnet, "next_target", interrupted):
            _, failure, _, _, pid = self.mine(3, hang_at=1)
        self.assertIsInstance(failure, KeyboardInterrupt)
        self.assert_ended(pid)


class TipCheck(unittest.TestCase):
    """`assert_single_tip.sh` on a network up.sh started: it has no proxies, and the coinbase audit read a surface that is gone (D-114)."""

    def run_it(self, no_mine: bool, canon=({}, {}, {})):
        net = mock.Mock(n=3, miners=[0], cfg={"proxies": False}, network="testnet")
        agree = {"tip_height": len(canon) - 1, "tip_hash": "ab" * 32, "headers_compared": 3 * len(canon), "canon": list(canon)}
        said: list[str] = []
        with mock.patch.multiple(agcnet, Net=lambda: net, preflight=mock.DEFAULT, wait_single_tip=lambda *a, **k: (True, {}, 0.0), chain_agreement=lambda n: agree,
                                 save=lambda n, k, r: said.append(json.dumps(r)) or "saved", floor_note=lambda n: "", say=said.append,
                                 supply_audit=mock.Mock(side_effect=AssertionError("the fenced audit was called"))):
            code = agcnet.cmd_assert_single_tip(argparse.Namespace(no_mine=no_mine, seed=1, settle=1.0, sequential=1, blocks=1, interval=1.0))
        return code, "\n".join(said)

    def test_story_26_8_the_tip_check_compares_hashes_and_says_no_supply_was_checked(self):
        code, said = self.run_it(True)
        self.assertEqual(code, 0)
        self.assertIn("no supply is checked here", said)
        self.assertIn("not audited", said)

    def test_story_26_8_the_tip_check_does_not_mine_without_proxies_and_needs_a_block(self):
        with self.assertRaisesRegex(SystemExit, "mine.sh"):
            self.run_it(False)
        with self.assertRaisesRegex(agcnet.Fail, "height 0"):
            self.run_it(True, canon=({},))


class Drivers(unittest.TestCase):
    def net(self, network, **kwargs):
        cfg = {"session": "s", "network": network, "miners": [0], "proxies": False, "monerod": {"rpc": "http://127.0.0.1:28101"}, "xmr_addr": "4A",
               "node": [{"i": i, "grpc": 28201 + 10 * i, "proxy": None} for i in range(2)]}
        with tempfile.TemporaryDirectory() as d:
            (Path(d) / "testnet.json").write_text(json.dumps(cfg))
            with mock.patch.object(agcnet, "RUN", Path(d)):
                return agcnet.Net(**kwargs)

    def test_story_26_8_a_localnet_driver_refuses_a_testnet_network_by_name(self):
        with self.assertRaises(SystemExit) as cm:
            self.net("testnet")
        for words in ("LocalNet only", "Story 26.7", "Nothing was run"):
            self.assertIn(words, str(cm.exception))
        self.assertEqual(self.net("testnet", any_network=True).network, "testnet")
        self.assertEqual(self.net("localnet").network, "localnet")
        with self.assertRaises(SystemExit):
            self.net("mainnet", any_network=True)

    def test_story_26_8_only_the_named_commands_reach_a_testnet_network(self):
        for command, reaches in (("status", True), ("mine", True), ("restart-node", True), ("partition-heal", False), ("orphan-baseline", False)):
            with mock.patch.object(agcnet, "ANY_NETWORK", command in agcnet.EITHER_NETWORK):
                if reaches:
                    self.assertEqual(self.net("testnet").network, "testnet", command)
                else:
                    with self.assertRaises(SystemExit):
                        self.net("testnet")

    def test_story_26_8_the_miner_line_of_both_networks(self):
        line = agcnet.agc_miner_argv(self.net("testnet", any_network=True), 0, 10, ["--threads", "6", "--fast"])
        for option, value in (("--network", "testnet"), ("--difficulty", "60000"), ("--grpc", "http://127.0.0.1:28201"), ("--blocks", "10"), ("--threads", "6")):
            self.assertEqual(line[line.index(option) + 1], value, option)
        self.assertIn("--fast", line)
        line = agcnet.agc_miner_argv(self.net("localnet"), 1, 3)
        self.assertEqual(line[line.index("--network") + 1], "localnet")
        self.assertNotIn("--difficulty", line)
        self.assertEqual(netcfg.wait_s("testnet", 90.0), 180)
        self.assertEqual(netcfg.wait_s("localnet", 90.0), 90.0)

    def test_story_26_8_the_shell_state_reads_the_networks_own_status_line(self):
        self.assertEqual(agcnet.shell_state("testnet: v1 State: Listening", "testnet"), "status")
        self.assertEqual(agcnet.shell_state(">> x\ntestnet: v1 State: Listening", "testnet"), "status")

    def test_story_26_8_the_shell_drivers_guard_refuses_testnet(self):
        for network, code in (("testnet", 1), ("localnet", 0)):
            with tempfile.TemporaryDirectory() as d:
                (Path(d) / "testnet.json").write_text(json.dumps({"network": network}))
                cp = subprocess.run(["bash", "-c", f'source "{HERE}/lib.sh"; require_localnet rekey_drill.sh'],
                                    capture_output=True, text=True, env={**os.environ, "AGC_TESTNET_RUN": d}, timeout=60)
            self.assertEqual(cp.returncode, code, cp.stderr)
            self.assertEqual("Story 26.7" in cp.stderr, network == "testnet")

    def test_story_26_8_testnet_numbers_are_read_from_the_nodes_source(self):
        self.assertEqual((netcfg.block_time_s(), netcfg.testnet_min_difficulty()), (60, 60_000))


if __name__ == "__main__":
    unittest.main()
