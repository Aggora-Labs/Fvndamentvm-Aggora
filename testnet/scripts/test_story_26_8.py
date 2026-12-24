#!/usr/bin/env python3
"""Story 26.8: ten nodes start with the testnet's own settings. Command lines, ports and settings for both networks, with no node started.

    python3 -m unittest testnet/scripts/test_story_26_8.py

`up.sh` runs against a copy of the scripts with the stubs of `test_up_hostplan.py` (no tmux, node, miner or monerod runs). NOT tested here, because it
needs the real programs: that ten nodes agree on TestNet, that pinned peers with `connect_only` reach Listening, and the mining times.
"""
import json
import os
import re
import subprocess
import tempfile
import unittest
from pathlib import Path
from unittest import mock

import agcnet
import netcfg
import test_up_hostplan as U

HERE = Path(__file__).resolve().parent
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


def up(base: Path, args: list, env: dict = None, node: str = STUB_RELEASE_NODE):
    U.make_tree(base)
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
        line = agcnet.agc_miner_argv(self.net("testnet", any_network=True), 0)
        self.assertEqual(line[line.index("--network") + 1], "testnet")
        self.assertEqual(line[line.index("--difficulty") + 1], "60000")
        self.assertEqual(line[line.index("--grpc") + 1], "http://127.0.0.1:28201")
        line = agcnet.agc_miner_argv(self.net("localnet"), 1)
        self.assertEqual(line[line.index("--network") + 1], "localnet")
        self.assertNotIn("--difficulty", line)

    def test_story_26_8_each_testnet_block_has_a_limit_from_the_block_time(self):
        net, limits = self.net("testnet", any_network=True), []

        def run(argv, **kwargs):
            limits.append(kwargs["timeout"])
            return subprocess.CompletedProcess(argv, 0, '{"height": %d}\n' % len(limits), "")

        with mock.patch.object(agcnet, "say"):
            self.assertEqual(len(agcnet.mine_with_agc_miner(net, 0, 3, run=run)), 3)
        self.assertEqual(limits, [13 * netcfg.block_time_s()] * 3)
        with mock.patch.object(agcnet, "say"), self.assertRaises(agcnet.Fail):
            agcnet.mine_with_agc_miner(net, 0, 1, run=lambda argv, **k: subprocess.CompletedProcess(argv, 1, "", "refused"))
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
