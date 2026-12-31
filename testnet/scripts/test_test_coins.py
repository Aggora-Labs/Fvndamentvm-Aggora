#!/usr/bin/env python3
"""The page docs/operations/test-coins.md and the run that tests it (test_coins.py) stay consistent, and each check of the run turns red when its cause
is planted. No node, no network, no build: the programs are played by a stand-in; the only processes started are Python sleepers.

    python3 testnet/scripts/test_test_coins.py
"""
import json
import os
import re
import signal
import subprocess
import sys
import tempfile
import time
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import test_coins as t  # noqa: E402

PAGE = t.PAGE.read_text()
SEED = b"AGC-LOCALNET-WORTHLESS-FDN-KEY-1"
ADDRESS = "agcASKER" + "q" * 1200
TEN = 10 * t.COIN


def source(rel: str) -> str:
    return (t.REPO / rel).read_text()


class ThePageAsTheRunReadsIt(unittest.TestCase):
    def test_every_block_is_marked_and_in_the_order_the_run_uses(self):
        self.assertEqual(tuple(t.page_commands(PAGE)), t.BLOCKS)

    def test_a_block_without_a_marker_and_a_missing_block_are_refused(self):
        for bad in (PAGE + "\n```bash\nrm -rf /tmp/x\n```\n", PAGE + "\n```\nplain\n```\n", PAGE.replace("<!-- coins:mine -->", "<!-- coins:other -->")):
            with self.assertRaises(t.Fail):
                t.page_commands(bad)

    def test_every_command_fills_to_a_known_program_on_the_private_network(self):
        values = {"PORT": "1234", "ADDRESS": "addr", "KEY": "ab" * 32, "COUNT": "5"}
        for name, commands in t.page_commands(PAGE).items():
            if name == "build":
                continue
            for argv in commands:
                filled = t.fill(argv, values)
                self.assertIn(Path(filled[0]).name, t.PROGRAMS, argv)
                self.assertFalse([w for w in filled if re.search(r"\b(PORT|ADDRESS|KEY|COUNT)\b", w)], argv)
                self.assertFalse({"test", "testnet"} & set(filled), argv)

    def test_the_tap_and_the_miner_name_their_network_so_that_the_run_can_change_it(self):
        b = t.page_commands(PAGE)
        for argv in [*b["pay"], *b["mine"], *(a for a in b["tap-wallet"] if "miner-key" in a)]:
            self.assertIn("--network", argv)

    def test_only_the_readers_values_change(self):
        argv = ["agc-tap", "--network", "test", "--node", "127.0.0.1:PORT", "pay", "ADDRESS"]
        self.assertEqual(t.fill(argv, {"PORT": "7", "ADDRESS": "x"}), ["agc-tap", "--network", "local", "--node", "127.0.0.1:7", "pay", "x"])
        with self.assertRaises(t.Fail):
            t.fill(argv, {"PORT": "7"})
        with self.assertRaises(t.Fail):
            t.fill(["agc-tap", "--network", "main"], {})

    def test_the_page_funds_the_tap_by_mining_to_its_own_key(self):
        [mine] = t.page_commands(PAGE)["mine"]
        for flag in ("--grpc", "--network", "--difficulty", "--coinbase-pk", "--coinbase-tag", "--blocks"):
            self.assertIn(flag, mine)
            self.assertIn(flag[2:].replace("-", "_") + ":", source("node/applications/agc_node/src/bin/agc_miner.rs"))
        self.assertEqual(mine[mine.index("--coinbase-tag") + 1], "0" * 64)
        self.assertGreater(int(mine[mine.index("--difficulty") + 1]), 1, "difficulty 1 does no work: a TestNet node refuses the block")

    def test_the_build_block_names_programs_that_exist(self):
        build = [w for argv in t.page_commands(PAGE)["build"] for w in argv]
        self.assertEqual([build[i + 1] for i, w in enumerate(build) if w == "--bin"], ["agc-wallet", "agc-tap", "agc_miner"])
        self.assertIn('name = "agc-wallet"', source("wallet/Cargo.toml"))
        for rel in ("wallet/src/bin/agc-tap.rs", "node/applications/agc_node/src/bin/agc_miner.rs"):
            self.assertTrue((t.REPO / rel).is_file(), rel)

    def test_the_flag_that_makes_a_node_serve_the_miner_is_the_nodes_own(self):
        self.assertEqual(t.mining_flag(PAGE), "base_node.mining_enabled=true")
        self.assertIn("pub mining_enabled: bool", source("node/applications/agc_node/src/config.rs"))
        methods = re.search(r"const MINING_METHOD.*?\];", source("node/applications/agc_node/src/grpc/base_node_grpc_server.rs"), re.S).group(0)
        for method in ("GetAgcTemplate", "SubmitAgcMined"):
            self.assertIn(method, methods)


class TheWordsTheRunReads(unittest.TestCase):
    """The stand-in below prints these; the source must still print them, or the run would judge words that no longer come."""

    def test_the_tap(self):
        tap = source("wallet/src/bin/agc-tap.rs")
        self.assertIn('"Refused: that address was already served', tap)
        self.assertIn('"Sent {} of test coins.', tap)
        self.assertIn("Stop::Limit(why) => (2, why)", tap)
        self.assertIn('number(amount, "--amount", %d)' % t.default_amount(PAGE), tap)
        self.assertIn('("sent", Ok(()))', tap)
        for flag in t.TAP_VALUE_FLAGS:
            self.assertIn(f'"{flag}"', tap)

    def test_the_wallets_list(self):
        view = source("wallet/src/view.rs")
        self.assertIn('"No coins yet.\\n"', view)
        self.assertIn('"Total: {}\\n"', view)
        self.assertIn('format!("{}.{:09} AGC"', view)
        words = source("wallet/src/words.rs")
        self.assertIn("Settled (found {RECEIVE_DEPTH} or more blocks below the last block scanned): {settled} in {settled_notes} note(s).\\nArriving (found", words)
        self.assertIn(": {arriving} in {arriving_notes} note(s).", words)

    def test_the_miner_and_the_node(self):
        loop = source("node/applications/agc_node/src/miner_loop.rs")
        for key in ('"height"', '"payments"', '"two_input_payments"', '"other_list_items"'):
            self.assertIn(key, loop)
        constants = source("node/applications/agc_node/src/print_constants.rs")
        for name in ("BLOCKS_PER_EPOCH", "AGC_COINBASE_MATURITY"):
            self.assertIn(f'put("{name}"', constants)

    def test_the_foundation_seeds_are_read_from_the_node(self):
        markers = t.foundation_markers()
        self.assertIn(SEED, markers)
        self.assertIn(SEED.hex().encode(), markers)
        self.assertGreaterEqual(len(markers), 12)


class Stand(t.World):
    """The programs of one run, played: it answers each command and keeps the tap's files as the real ones would. `fault` plants one cause."""

    def __init__(self, work: Path, fault: str = ""):
        super().__init__(work, {n: Path("/no-such-dir") / n for n in (*t.PROGRAMS, "agc_node")}, Path("/no-such-dir/prover"))
        self.fault, self.height, self.pool, self.asker, self.stopped, self.ran = fault, 0, [], [], False, []
        if fault == "a key file in the tap's folder":
            (work / "tap" / "foundation.key").write_bytes(SEED)

    def env(self, who):
        env = super().env(who)
        if who == "tap" and self.fault == "a key in the environment":
            env["AGC_FOUNDATION_KEY"] = SEED.decode()
        if who == "tap" and self.fault == "a key in an allowed variable":
            env["LANG"] = SEED.decode()
        return env

    def constants(self):
        return {"BLOCKS_PER_EPOCH": 10, "AGC_COINBASE_MATURITY": 2}

    def start_network(self, flag):
        assert flag == "base_node.mining_enabled=true"
        if self.fault == "a node does not start":
            raise t.Fail("node a ended")
        self.started.append(("stand-in node", None))
        return {"a": "1001", "b": "1002"}

    def wait_same_tip(self, height):
        assert height == self.height

    def stop(self):
        self.stopped = True
        return ["port 1001 still listening"] if self.fault == "a node does not stop" else []

    def run(self, argv, cwd, env, stdin="", timeout=600):
        program, args = Path(argv[0]).name, argv[1:]
        self.ran.append((program, args, stdin))
        if program == "agc_miner":
            return self.mine(args)
        if program == "agc-tap":
            return self.tap(args, cwd)
        if "create" in args:
            return t.Done(0, "Your seed. It is shown once:\n  1. apple\n  2. river\n", "")
        if "address" in args:
            return t.Done(0, f"{ADDRESS}\nNetwork: LocalNet (this wallet file is for that network only)\n", "")
        if "list" in args:
            if "--wallet" in args:
                matured = max(0, self.height - 2) + (self.fault == "the tap has coins before mining")
                return t.Done(0, self.listing([50 * t.COIN] * matured), "")
            return t.Done(0, self.listing(self.asker), "")
        return t.Done(0, "", "")

    @staticmethod
    def listing(notes):
        def agc(n):
            return f"{n // t.COIN}.{n % t.COIN:09} AGC"
        if not notes:
            return "No coins yet.\nThis wallet's own scan has read no block yet.\n"
        rows = "".join(f"{agc(n)} - held less than a month. Contributed 0.000000000 AGC. Arriving (1 block deep). Spendable.\n" for n in notes)
        return (rows + "Settled (found 1440 or more blocks below the last block scanned): 0.000000000 AGC in 0 note(s).\n"
                f"Arriving (found fewer than 1440 blocks below it; spendable, and a reorganisation can still undo it): {agc(sum(notes))} in {len(notes)} note(s).\n"
                f"Total: {agc(sum(notes))}\n")

    def mine(self, args):
        lines = []
        for _ in range(int(args[args.index("--blocks") + 1])):
            self.height += 1
            if self.fault == "interrupted" and self.asker:
                raise KeyboardInterrupt("SIGTERM")
            paid, self.pool = self.pool, []
            self.asker += paid
            other = 1 if self.fault == "a Foundation payment funds the tap" and self.height == 1 else 0
            lines.append(json.dumps({"height": self.height, "payments": len(paid), "two_input_payments": 0, "other_list_items": other}))
        return t.Done(0, "\n".join(lines) + "\n", "")

    def pay(self, cwd):
        record = cwd / "tap.agcw.tap"
        entries = json.loads(record.read_text()) if record.is_file() else []
        entries.append({"to": "aa", "amount": TEN, "at": 1, "state": "sent"})
        record.write_text(json.dumps(entries))
        (cwd / "outbox").mkdir(exist_ok=True)
        (cwd / "outbox" / f"{len(entries)}.agcpay").write_bytes(SEED if self.fault == "a key inside an outbox file" else b"sealed")

    def tap(self, args, cwd):
        if "miner-key" in args:
            (cwd / "tap.agcw").write_bytes(b"sealed")
            (cwd / "tap.agcw.lock").write_bytes(b"")
            return t.Done(0, "cd" * 32 + "\n", "")
        assert args[-2] == "pay" and args[-1] == ADDRESS
        second = (cwd / "tap.agcw.tap").is_file()
        if second and self.fault != "the second request is paid":
            if self.fault == "refused, but a payment is sent":
                self.pool.append(TEN)
            if self.fault == "the second request fails for another reason":
                return t.Done(1, "", "Nothing was sent: not enough coins\n")
            return t.Done(2, "", "Refused: that address was already served in the last 24 hour(s). Nothing was sent.\n")
        if self.fault == "the node does not take the payment":
            return t.Done(3, "", "A payment was built, and your node did not say it holds it.\n")
        self.pay(cwd)
        if self.fault != "never paid":
            self.pool.append(TEN - 1 if self.fault == "a wrong amount" else TEN)
        return t.Done(0, "Sent 10.000000000 AGC of test coins. The node took the payment; it is not in a block yet.\n", "")


class EachCheckTurnsRed(unittest.TestCase):
    def setUp(self):
        self.addCleanup(signal.signal, signal.SIGINT, signal.getsignal(signal.SIGINT))
        self.addCleanup(signal.signal, signal.SIGTERM, signal.getsignal(signal.SIGTERM))
        self.addCleanup(signal.signal, signal.SIGHUP, signal.getsignal(signal.SIGHUP))

    def run_with(self, fault="", page=PAGE):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        world, record = Stand(Path(tmp.name), fault), t.Record()
        with redirect_stdout(StringIO()):
            t.carry_out(world, page, record)
        return world, record, {n: c["result"] for n, c in record.checks.items()}

    def assert_red(self, fault, *red, not_run=(), page=PAGE):
        world, record, results = self.run_with(fault, page)
        self.assertEqual(sorted(n for n, r in results.items() if r == "failed"), sorted(red), record.checks)
        self.assertEqual(sorted(n for n, r in results.items() if r == "not run"), sorted(not_run), record.checks)
        self.assertEqual(record.verdict(), "FAIL")
        return world, record

    AFTER_FUNDING = ("paid_once", "exact_amount_received", "second_refused", "second_sent_nothing", "no_foundation_key")

    def test_a_good_run_passes_every_check(self):
        world, record, results = self.run_with()
        self.assertEqual(results, dict.fromkeys(t.CHECKS, "passed"), record.checks)
        self.assertEqual(record.verdict(), "PASS")
        self.assertTrue(world.stopped)

    def test_the_commands_are_the_pages_with_the_passphrase_on_standard_input(self):
        world, record, _ = self.run_with()
        self.assertEqual(world.height, 16)
        pays = [a for p, a, _ in world.ran if p == "agc-tap" and "pay" in a]
        self.assertEqual(pays, [["--passphrase-stdin", "--wallet", "tap.agcw", "--network", "local", "--node", "127.0.0.1:1001", "pay", ADDRESS]] * 2)
        self.assertTrue(all(t.PASSPHRASE not in " ".join(a) for _, a, _ in world.ran))
        kept = json.dumps(record.commands)
        for secret in ("apple", "river", ADDRESS, t.PASSPHRASE):
            self.assertNotIn(secret, kept)

    def test_never_paid(self):
        self.assert_red("never paid", "exact_amount_received")

    def test_the_node_does_not_take_the_payment(self):
        self.assert_red("the node does not take the payment", "paid_once", not_run=self.AFTER_FUNDING[1:])

    def test_a_wrong_amount(self):
        self.assert_red("a wrong amount", "exact_amount_received")

    def test_the_second_request_is_paid(self):
        self.assert_red("the second request is paid", "second_refused", "second_sent_nothing")

    def test_refused_but_a_payment_is_sent_all_the_same(self):
        self.assert_red("refused, but a payment is sent", "second_sent_nothing")

    def test_a_second_request_that_fails_for_another_reason_is_not_a_refusal(self):
        self.assert_red("the second request fails for another reason", "second_refused")

    def test_a_foundation_key_present(self):
        for fault in ("a key file in the tap's folder", "a key inside an outbox file", "a key in the environment", "a key in an allowed variable"):
            with self.subTest(fault):
                self.assert_red(fault, "no_foundation_key")

    def test_a_foundation_key_on_the_command_line(self):
        for extra in ("--foundation-key tap.key pay", f"--node {SEED.decode()} pay"):
            with self.subTest(extra):
                page = PAGE.replace("127.0.0.1:PORT pay ADDRESS", f"127.0.0.1:PORT {extra} ADDRESS")
                self.assert_red("", "no_foundation_key", page=page)

    def test_coins_that_did_not_come_by_mining(self):
        for fault in ("the tap has coins before mining", "a Foundation payment funds the tap"):
            with self.subTest(fault):
                self.assert_red(fault, "funded_by_mining", not_run=self.AFTER_FUNDING)

    def test_a_node_that_does_not_start_leaves_the_rest_not_run(self):
        _, _, results = self.run_with("a node does not start")
        self.assertEqual(results["private_network"], "failed")
        self.assertEqual({r for n, r in results.items() if n != "private_network"}, {"not run"})

    def test_an_interrupted_run_stops_what_it_started_and_passes_nothing_more(self):
        world, record, results = self.run_with("interrupted")
        self.assertTrue(world.stopped)
        self.assertEqual(results["everything_stopped"], "passed")
        # The interrupt falls on the block mined after the second request.
        self.assertEqual((results["second_refused"], results["second_sent_nothing"], results["no_foundation_key"]), ("passed", "not run", "not run"))
        self.assertEqual(record.verdict(), "NOT RUN")
        self.assertIn("SIGTERM", record.error)

    def test_something_left_running(self):
        self.assert_red("a node does not stop", "everything_stopped")

    def test_a_tap_that_was_never_asked_shows_nothing_about_keys(self):
        ok, why = t.judge_no_foundation_key([(["miner-key"], {})], {}, t.foundation_markers())
        self.assertFalse(ok, why)

    def test_an_unread_list_is_not_an_empty_one(self):
        with self.assertRaises(t.Fail):
            t.listing("error: cannot reach the node\n")

    def test_the_funding_ends_in_the_middle_of_an_epoch(self):
        for per_epoch, maturity in ((10, 2), (1440, 6), (10, 9)):
            n = t.funding_blocks(per_epoch, maturity)
            self.assertGreaterEqual(n - maturity, 3)
            self.assertEqual({(n + k) // per_epoch for k in (0, 1, 2)}, {n // per_epoch})


class Processes(unittest.TestCase):
    """The real stop, on Python sleepers: each with a child of its own, as the wallet has the prover."""

    PARENT = "import subprocess,sys,time; c=subprocess.Popen([sys.executable,'-c','import time; time.sleep(60)']); print(c.pid, flush=True); time.sleep(60)"

    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.world = t.World(Path(tmp.name), {}, Path("/no-such-dir"))
        self.addCleanup(self.world.stop)

    @staticmethod
    def gone(pid: int) -> bool:
        try:
            return "State:\tZ" in Path(f"/proc/{pid}/status").read_text()
        except OSError:
            return True

    def test_stop_ends_a_process_and_its_child(self):
        proc = self.world.spawn("sleeper", [sys.executable, "-c", self.PARENT], dict(os.environ))
        log, end = self.world.work / "logs" / "sleeper.out", time.monotonic() + 30
        while not log.read_text().strip():
            self.assertLess(time.monotonic(), end)
            time.sleep(0.05)
        child = int(log.read_text().split()[0])
        self.assertFalse(self.gone(child))
        self.assertEqual(self.world.stop(), [])
        self.assertIsNotNone(proc.poll())
        self.assertTrue(self.gone(child))

    def test_a_command_that_hangs_is_killed(self):
        with self.assertRaises(t.Fail):
            self.world.run([sys.executable, "-c", "import time; time.sleep(60)"], self.world.work, dict(os.environ), timeout=1)
        self.assertEqual(self.world.stop(), [])

    def test_no_variable_of_the_callers_reaches_the_tap(self):
        os.environ["AGC_TEST_COINS_LEAK"] = "1"
        self.addCleanup(os.environ.pop, "AGC_TEST_COINS_LEAK")
        out = self.world.run([sys.executable, "-c", "import os; print('AGC_TEST_COINS_LEAK' in os.environ)"], self.world.work, self.world.env("tap"))
        self.assertEqual(out.out.strip(), "False")


class TheResultFile(unittest.TestCase):
    def test_without_the_programs_every_check_is_not_run(self):
        with tempfile.TemporaryDirectory() as d:
            out = Path(d) / "result.json"
            r = subprocess.run([sys.executable, str(Path(t.__file__)), "--node-bin", d, "--wallet-bin", d, "--prover-dir", d, "--out", str(out)], capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
            result = json.loads(out.read_text())
            self.assertEqual(result["verdict"], "NOT RUN")
            self.assertEqual({c["result"] for c in result["checks"].values()}, {"not run"})
            self.assertEqual(set(result["checks"]), set(t.CHECKS))


if __name__ == "__main__":
    unittest.main()
