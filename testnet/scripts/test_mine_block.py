#!/usr/bin/env python3
"""The page docs/operations/mine-a-block.md and the run that tests it (mine_block.py, with from_download.py) stay consistent, and each check of the
run turns red when its cause is planted. No docker, no node, no network: the container and its programs are played by a stand-in.

    python3 testnet/scripts/test_mine_block.py
"""
import json
import math
import re
import signal
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import mine_block as mb  # noqa: E402
from mine_block import d, netcfg  # noqa: E402

PAGE = mb.PAGE.read_text()
GENESIS = "9e" * 32
ADDRESS = "agcSTAND" + "q" * 1200
FOLDER = "/home/reader/agc-download/agc-0123456789ab-linux-x86_64"


def source(rel: str) -> str:
    return (mb.REPO / rel).read_text()


class ThePage(unittest.TestCase):
    def test_every_block_is_marked_and_in_the_order_the_run_uses(self):
        self.assertEqual(tuple(d.page_steps(PAGE, "mine", mb.STEPS)), mb.STEPS)
        for bad in (PAGE + "\n```sh\nrm -rf /tmp/x\n```\n", PAGE + "\n```\nplain\n```\n", PAGE.replace("<!-- mine:probe -->", "<!-- mine:other -->")):
            with self.assertRaises(d.j.Fail):
                d.page_steps(bad, "mine", mb.STEPS)

    def test_no_step_needs_more_than_the_download(self):
        programs = set()
        for name, commands in d.page_steps(PAGE, "mine", mb.STEPS).items():
            for command in commands:
                for word in ("git", "cargo", "make", "go", "curl", "python3", "apt-get", "docker"):
                    self.assertNotRegex(command, rf"(^|[|;&] ?){word} ", f"{name}: {command}")
                self.assertNotIn("target/release", command)
                programs |= set(re.findall(r"\bbin/([A-Za-z_-]+)", command))
        self.assertEqual(programs, {"agc_node", "agc_miner", "agc-wallet"})
        [shipped] = [x for x in source("toolchain/release_inside.sh").splitlines() if x.endswith('"$stage/bin/"')]
        for program in programs:
            self.assertIn(f'target/release/{program}"', shipped, program)

    def test_the_flags_are_the_miners_own(self):
        miner = source("node/applications/agc_node/src/bin/agc_miner.rs")
        for flag in set(re.findall(r"agc_miner [^\n]*", PAGE)):
            for name in re.findall(r"--([a-z-]+)", flag):
                self.assertIn(f"    {name.replace('-', '_')}: ", miner, name)
        self.assertIn('"coinbase-keys"', source("wallet/src/main.rs"))
        self.assertIn("pub mining_enabled: bool", source("node/applications/agc_node/src/config.rs"))

    def test_the_lowest_difficulty_is_the_sources_and_the_estimate_is_its_arithmetic(self):
        floor = netcfg.testnet_min_difficulty()
        self.assertEqual(mb.page_difficulty(PAGE), floor)
        rate = int(re.search(r"\*\*(\d+) H/s\*\* was measured", PAGE).group(1))
        self.assertIn(f"{rate} H/s (8 threads), a busy laptop", source("docs/operations/private-testnet.md"))
        average = floor / rate
        self.assertIn(f"60,000 hashes / {rate} H/s = about {round(average, -1):.0f} s, about {average / 60:.0f} minutes on average", PAGE)
        self.assertIn(f"more than 3 times the average (about {3 * average / 60:.0f} minutes)", PAGE)
        self.assertIn(f"more than 4.6 times (about {4.6 * average / 60:.0f} minutes)", PAGE)
        self.assertEqual((round(20 * math.exp(-3)), round(100 * math.exp(-4.6))), (1, 1))
        self.assertIn("[ESTIMATE]", PAGE)

    def test_the_other_figures(self):
        self.assertIn("AGC_COINBASE_MATURITY_TESTNET: u64 = 6;", source("node/base_layer/transaction_components/src/consensus/consensus_constants.rs"))
        self.assertIn("**6 more blocks**", PAGE)
        self.assertIn("changes the seed every 4,096 blocks", PAGE)
        self.assertIn("pub const BUILT_IN_SEED_BLOCKS: u64 = 4_096;", source("node/applications/agc_node/src/miner_pow.rs"))
        self.assertIn("| `max_randomx_seed_height` | consensus | `18446744073709551615` |", source("docs/consensus-register.md"))


class TheRunsOwnChanges(unittest.TestCase):
    def test_only_the_network_names_change_for_localnet(self):
        line = "bin/agc_node --network testnet --base-path ~/agc > ~/agc/testnet/config/seeds.toml; x --network test"
        self.assertEqual(d.localize(line), "bin/agc_node --network localnet --base-path ~/agc > ~/agc/localnet/config/seeds.toml; x --network local")
        self.assertEqual(d.localize("a --network local"), "a --network local")

    def test_only_the_readers_values_change(self):
        self.assertEqual(d.fill("SEEDS='\"PUBLIC_KEY::/ip4/ADDRESS/tcp/18189\"'", {"SEEDS": "k::/ip4/1.2.3.4/tcp/1"}), "SEEDS='\"k::/ip4/1.2.3.4/tcp/1\"'")
        self.assertEqual(d.fill("x --from HEIGHT --to ADDRESS", {"HEIGHT": "3", "ADDRESS": "a"}), "x --from 3 --to a")
        for command in ("SEEDS='x'", "x HEIGHT", "x --to ADDRESS"):
            with self.assertRaises(d.Fail):
                d.fill(command, {})

    def test_the_passphrase_reaches_the_wallet_on_standard_input_and_no_other_program(self):
        self.assertEqual(d.with_passphrase("bin/agc_miner --probe"), "bin/agc_miner --probe")
        got = d.with_passphrase("bin/agc-wallet coinbase-keys --from 1 --count 2 > k")
        self.assertEqual(got, f"printf '%s\\n' {d.t.PASSPHRASE} | bin/agc-wallet --passphrase-stdin coinbase-keys --from 1 --count 2 > k")
        self.assertEqual(d.with_passphrase("bin/agc-wallet --wallet w create --network test").count(d.t.PASSPHRASE), 2)
        self.assertIn(d.t.ACK, d.with_passphrase("bin/agc-wallet create"))


class TheWordsTheRunReads(unittest.TestCase):
    def test_the_miner(self):
        loop = source("node/applications/agc_node/src/miner_loop.rs")
        stamp = source("node/applications/agc_node/src/miner_stamp.rs")
        for key in ('"height"', '"hash"', '"pow_path"', '"payments"', '"two_input_payments"'):
            self.assertIn(key, loop)
        self.assertIn('"achieved"', stamp)
        for key in ('"target_difficulty"', '"tip_hash"'):
            self.assertIn(key, stamp)
        self.assertIn('"hashes_per_second"', source("node/applications/agc_node/src/bin/agc_miner.rs"))
        self.assertIn('"randomx-light"', source("node/applications/agc_node/src/miner_solve.rs"))


class Stand:
    """The container and its programs, played. `fault` plants one cause."""

    def __init__(self, work: Path = Path("/no-such-dir"), archive: Path = Path("/no-such-dir/agc-x.tar.gz"), fault: str = ""):
        self.fault, self.started, self.folder, self.tip, self.stopped, self.pasted = fault, [], "", 0, False, []

    def start(self):
        if self.fault == "docker does not start":
            raise d.j.Fail("docker info failed")
        self.started.append("containers")

    def stop(self):
        self.stopped = True
        return ["network agc-join-net"] if self.fault == "something stays behind" else []

    def seed(self, network):
        return "ab::/ip4/11.80.0.10/tcp/18189", GENESIS

    def hash_of(self, height):
        return f"{height:064x}"

    def seed_tip(self):
        hash_ = self.hash_of(self.tip)
        if self.fault == "the block does not reach the seed node" and self.tip:
            hash_ = self.hash_of(0)
        return {"height": self.tip, "hash": hash_}

    def node_processes(self):
        return 1 if self.fault == "the node does not stop" else 0

    def probe_line(self):
        return json.dumps({"height": self.tip + 1, "tip_hash": self.hash_of(self.tip),
                           "target_difficulty": 1000 if self.fault == "another target" else 60_000})

    def inside(self, script, check=True, timeout=600):
        return self.probe_line() + "\n"

    def paste(self, name, command, timeout=600):
        self.pasted.append(command)
        if "sha256sum" in command:
            if self.fault == "a changed file":
                raise d.j.Fail("block `unpack` failed; bin/agc_node: FAILED")
            return "bin/agc_node: OK\nbin/agc_miner: OK\n"
        if command == "pwd":
            return FOLDER + "\n"
        if "--print-genesis-id" in command:
            return ("77" * 32 if self.fault == "another genesis" else GENESIS) + "\n"
        if "--hashrate-seconds" in command:
            return '{"hashes_per_second": 143.0}\n'
        if "--probe" in command:
            return self.probe_line() + "\n"
        if " create " in command:
            return f"Your seed. It is shown once:\n  1. apple\n  2. river\nYour address: {ADDRESS}\n"
        if "--coinbase-keys" in command and "agc_miner" in command:
            self.tip += 1
            if self.fault == "interrupted":
                raise KeyboardInterrupt("SIGTERM")
            achieved = 59_999 if self.fault == "too little work" else 70_001
            path = "no-hashing" if self.fault == "no work searched" else "randomx-light"
            return f"agc_miner: proof of work\n{json.dumps({'height': self.tip, 'hash': self.hash_of(self.tip), 'achieved': achieved, 'pow_path': path})}\n"
        return ""


class Harness(unittest.TestCase):
    def setUp(self):
        for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            self.addCleanup(signal.signal, sig, signal.getsignal(sig))

    def run_with(self, fault="", page=PAGE):
        world, record, measured = Stand(fault=fault), d.t.Record(mb.CHECKS), {}
        with redirect_stdout(StringIO()):
            d.t.carry_out(world, None, record, play=lambda: mb.play(world, record, {"mine": page}, measured))
        return world, record, {n: c["result"] for n, c in record.checks.items()}


class EachCheckTurnsRed(Harness):
    def assert_red(self, fault, red, verdict="FAIL", page=PAGE):
        _, record, results = self.run_with(fault, page)
        self.assertEqual([n for n, r in results.items() if r == "failed"], [red], record.checks)
        self.assertEqual(record.verdict(), verdict)

    def test_a_good_run_passes_every_check(self):
        world, record, results = self.run_with()
        self.assertEqual(results, dict.fromkeys(mb.CHECKS, "passed"), record.checks)
        self.assertEqual(record.verdict(), "PASS")
        self.assertTrue(world.stopped)

    def test_the_commands_typed_are_the_pages(self):
        world, record, _ = self.run_with()
        typed = "\n".join(world.pasted)
        self.assertIn("--coinbase-keys ~/agc/keys.txt --blocks 1", typed)
        self.assertIn("coinbase-keys --from 1 --count 100 --network test > ~/agc/keys.txt", typed)
        self.assertIn("SEEDS='\"ab::/ip4/11.80.0.10/tcp/18189\"'", typed)
        self.assertIn("--network testnet", typed)
        self.assertNotIn("localnet", typed)
        kept = json.dumps(record.commands)
        for secret in ("apple", "river", ADDRESS, d.t.PASSPHRASE):
            self.assertNotIn(secret, kept)

    def test_each_cause(self):
        for fault, red in (("a changed file", "download_unpacked"), ("another genesis", "private_network"), ("another target", "lowest_difficulty"),
                           ("too little work", "block_accepted"), ("no work searched", "block_accepted"),
                           ("the node does not stop", "page_stops_node"), ("something stays behind", "everything_stopped")):
            with self.subTest(fault):
                self.assert_red(fault, red)

    def test_a_block_the_seed_node_never_gets(self):
        clock = iter(range(0, 10**7, 100))
        original = d.time.monotonic
        d.time.monotonic, d.time.sleep, sleep = (lambda: next(clock)), (lambda s: None), d.time.sleep
        self.addCleanup(lambda: (setattr(d.time, "monotonic", original), setattr(d.time, "sleep", sleep)))
        self.assert_red("the block does not reach the seed node", "on_both_nodes")

    def test_a_page_that_names_another_difficulty(self):
        self.assert_red("", "lowest_difficulty", page=PAGE.replace("lowest difficulty is **60,000**", "lowest difficulty is **600**"))

    def test_without_docker_nothing_passes(self):
        _, record, results = self.run_with("docker does not start")
        self.assertEqual(results["download_unpacked"], "failed")
        self.assertEqual({r for n, r in results.items() if n != "download_unpacked"}, {"not run"})

    def test_an_interrupted_run_stops_what_it_started_and_passes_nothing_more(self):
        world, record, results = self.run_with("interrupted")
        self.assertTrue(world.stopped)
        self.assertEqual((results["block_accepted"], results["on_both_nodes"]), ("not run", "not run"))
        self.assertEqual(record.verdict(), "NOT RUN")


class TheResultFile(unittest.TestCase):
    def test_without_the_archive_every_check_is_not_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "result.json"
            for extra in ([], ["--archive", str(Path(tmp) / "agc-none.tar.gz")]):
                r = subprocess.run([sys.executable, str(Path(mb.__file__)), "--out", str(out), *extra], capture_output=True, text=True, timeout=60)
                self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
                result = json.loads(out.read_text())
                self.assertEqual(result["verdict"], "NOT RUN")
                self.assertEqual({c["result"] for c in result["checks"].values()}, {"not run"})
                self.assertEqual(set(result["checks"]), set(mb.CHECKS))

    def test_a_run_writes_its_checks_and_its_archive(self):
        with tempfile.TemporaryDirectory() as tmp:
            archive, out = Path(tmp) / "agc-0123456789ab-linux-x86_64.tar.gz", Path(tmp) / "result.json"
            archive.write_bytes(b"stand-in")
            previous = {sig: signal.getsignal(sig) for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)}
            try:
                with redirect_stdout(StringIO()):
                    rc = mb.main(["--archive", str(archive), "--work", str(Path(tmp) / "work"), "--out", str(out)], box=Stand)
            finally:
                for sig, handler in previous.items():
                    signal.signal(sig, handler)
            result = json.loads(out.read_text())
            self.assertEqual((rc, result["verdict"], result["story"]), (0, "PASS", "28.5"), result["checks"])
            self.assertEqual(result["archive"]["name"], archive.name)
            self.assertEqual(result["measured"]["hashes_per_second"], 143.0)


if __name__ == "__main__":
    unittest.main()
