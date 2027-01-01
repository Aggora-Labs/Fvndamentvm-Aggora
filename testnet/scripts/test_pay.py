#!/usr/bin/env python3
"""The page docs/operations/pay.md and the run that tests it (pay.py, with from_download.py) stay consistent, and each check of the run turns red when
its cause is planted. No docker, no node, no network: the container and its programs are played by a stand-in.

    python3 testnet/scripts/test_pay.py
"""
import json
import re
import subprocess
import sys
import tempfile
import unittest
from contextlib import redirect_stdout
from io import StringIO
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import pay as p  # noqa: E402
import test_mine_block as base  # noqa: E402
from pay import d, mb  # noqa: E402

PAGE = p.PAGE.read_text()
MINE_PAGE = mb.PAGE.read_text()
DEPTH = 1440
REWARD = 50 * d.t.COIN
FEE, OWED = 1234, 5


def source(rel: str) -> str:
    return (p.REPO / rel).read_text()


class ThePage(unittest.TestCase):
    def test_every_block_is_marked_and_in_the_order_the_run_uses(self):
        self.assertEqual(tuple(d.page_steps(PAGE, "pay", p.STEPS)), p.STEPS)
        with self.assertRaises(d.j.Fail):
            d.page_steps(PAGE.replace("<!-- pay:send -->", "<!-- pay:other -->"), "pay", p.STEPS)

    def test_the_depth_is_the_chains_and_the_wallets(self):
        self.assertEqual(p.page_depth(PAGE), DEPTH)
        self.assertIn("| `MAX_REWIND_DEPTH` | **1 440** blocks", source("docs/mechanisms.md"))
        self.assertIn("pub const SAFE_DEPTH_FLOOR: u64 = 1_440;", source("wallet/src/grpc.rs"))
        self.assertIn("pub const RECEIVE_DEPTH: u64 = crate::grpc::SAFE_DEPTH_FLOOR;", source("wallet/src/words.rs"))
        for named in re.findall(r"([\d,]+) blocks deep|Settled \(found (\d+) or more", PAGE):
            self.assertEqual(int("".join(named).replace(",", "")), DEPTH)

    def test_the_amount_is_one_coin_and_the_page_says_the_unit(self):
        steps = d.page_steps(PAGE, "pay", p.STEPS)
        self.assertEqual(p.page_amount(steps), d.t.COIN)
        self.assertIn("1,000,000,000 of them are 1 AGC", PAGE)
        self.assertIn("pub const COIN: u128 = 1_000_000_000;", source("reference/phase1-math/src/lib.rs"))

    def test_no_step_needs_more_than_the_download(self):
        for name, commands in d.page_steps(PAGE, "pay", p.STEPS).items():
            for command in commands:
                self.assertRegex(command, r"^(bin/agc-wallet |export AGC_PLONK_DIR=)", f"{name}: {command}")
        self.assertIn('install -m 0755 "$assets/agc_prover" "$stage/plonk/"', source("toolchain/release_inside.sh"))

    def test_every_wallet_command_and_flag_is_the_wallets_own(self):
        main = source("wallet/src/main.rs")
        for command in re.findall(r"^bin/agc-wallet [^\n]*", PAGE, re.M):
            words = [w for w in command.split()[1:]]
            if words[0] == "--wallet":
                words = words[2:]
            self.assertIn(f'"{words[0]}"', main, command)
            for flag in (w for w in words if w.startswith("--")):
                self.assertIn(f'"{flag}"', main, command)

    def test_the_words_the_page_quotes_are_the_wallets(self):
        words = source("wallet/src/words.rs")
        self.assertIn("answer: accepted. It holds the payment, pending a block.", words)
        self.assertIn("Arriving ({}; a reorganisation can still undo it until it is {}). Spendable.", words)
        self.assertIn("Settled (found {RECEIVE_DEPTH} or more blocks below the last block scanned): ", words)
        self.assertIn('"Paid: {}, {trust}"', words)
        self.assertIn("a reorganisation can still undo it until it is {}", words)
        self.assertIn("Fee {fee} and {owed} owed to the city, in a payment of", words)
        self.assertIn("to the keys {} and {} ({}{}): {amount}", words)
        self.assertIn("[face {}, created epoch", source("wallet/src/view.rs"))
        self.assertIn("paid to a one-time key", source("wallet/src/main.rs"))
        # `status` asks a node about one payment a run, but says "Paid" from the wallet's own scan, which the page's order runs first.
        self.assertIn("v.push(words::paid_with(scan, PAID_NO_NODE_ASKED));", source("wallet/src/status.rs"))


class Stand(base.Stand):
    """The chain and two wallets, played. The payee's and the payer's `list`, `status` and `sent` follow the blocks mined."""

    def __init__(self, work: Path = Path("/no-such-dir"), archive: Path = Path("/no-such-dir/agc-x.tar.gz"), fault: str = ""):
        super().__init__(work, archive, fault)
        self.pending, self.mined_coin, self.coins, self.payee, self.paid = [], None, [], [], []

    def block(self):
        """One block that pays nobody of the run: what waits gets into it."""
        self.tip += 1
        payments = 0
        waiting, self.pending = self.pending, []
        for kind in waiting:
            if kind == "sweep":
                if self.fault != "the coin is not moved":
                    self.mined_coin = None
                self.coins.append(REWARD - 100)
                self.paid.append(self.tip)
            elif self.fault != "never mined":
                [coin] = self.coins
                extra = 7 if self.fault == "the payer's coins fall by more" else 0
                self.coins = [coin - d.t.COIN - FEE - OWED - extra]
                self.payee.append((d.t.COIN - 1 if self.fault == "a wrong amount" else d.t.COIN, self.tip))
                self.paid.append(self.tip)
                payments = 1
        return json.dumps({"height": self.tip, "payments": payments, "two_input_payments": 0, "hash": self.hash_of(self.tip)})

    def inside(self, script, check=True, timeout=600):
        if "--probe" in script:
            return self.probe_line() + "\n"
        if "--print-constants" in script:
            return '{"AGC_COINBASE_MATURITY_LOCALNET":2}\n'
        count = int(re.search(r"--blocks (\d+)", script).group(1))
        return "".join(self.block() + "\n" for _ in range(count))

    def threshold(self):
        return {"settled a block early": DEPTH - 1, "settled a block late": DEPTH + 1}.get(self.fault, DEPTH)

    def listing(self, coins):
        """`coins`: (face, block found in)."""
        if not coins:
            return "No coins yet.\n"
        rows, settled, arriving = "", 0, 0
        for face, block in coins:
            row = f"{p.agc(face)} AGC - held less than a month. Contributed 0.000000000 AGC."
            if self.tip - block < self.threshold():
                arriving += 1
                row += f" Arriving ({p.blocks_deep(self.tip - block)}; a reorganisation can still undo it until it is {DEPTH} blocks deep). Spendable."
            else:
                settled += 1
            rows += row + f" [face {p.agc(face)} AGC, created epoch 0, age 0 epochs, today epoch 0]\n"
        total = p.agc(sum(f for f, _ in coins)) + " AGC"
        return (rows + f"Settled (found {DEPTH} or more blocks below the last block scanned): 0.000000000 AGC in {settled} note(s).\n"
                f"Arriving (found fewer than {DEPTH} blocks below it; spendable, and a reorganisation can still undo it): {total} in {arriving} note(s).\n"
                f"Total: {total}\n")

    def status(self):
        lines = []
        for block in self.paid:
            if self.tip > block:
                undo = "" if self.tip - block >= DEPTH and self.fault != "status still says undoable" else f"a reorganisation can still undo it until it is {DEPTH} blocks deep; "
                lines.append(f"  Paid: in block {block} of the chain your node (127.0.0.1:18142) served and this wallet scanned, {p.blocks_deep(self.tip - block)}, "
                             f"resting on this wallet's scan alone: no node was asked; {undo}this wallet does not check proof of work")
        return "\n".join(lines) + "\n"

    def paste(self, name, command, timeout=600):
        if " sweep " in command:
            self.pasted.append(command)
            if self.fault == "the sweep is not accepted":
                return "Your node (127.0.0.1:18142) refused this payment.\n"
            self.pending.append("sweep")
            return "Your node (127.0.0.1:18142)'s answer: accepted. It holds the payment, pending a block.\n"
        if " send " in command:
            self.pasted.append(command)
            self.pending.append("send")
            answer = "refused this payment" if self.fault == "send is not accepted" else "answer: accepted. It holds the payment, pending a block."
            return (f"Fee {p.agc(FEE)} AGC and {p.agc(OWED)} AGC owed to the city, in a payment of 800 bytes: they reach the city only when a block holds the payment.\n"
                    f"Your node (127.0.0.1:18142)'s {answer}\n")
        if " list " in command:
            self.pasted.append(command)
            if "payee/wallet.agcw" in command:
                return self.listing(self.payee)
            one_time = [(REWARD, self.mined_coin)] if self.mined_coin and self.tip >= self.mined_coin + 2 else []
            said = "1 of the notes above is paid to a one-time key: sweep it\n" if one_time else ""
            return self.listing(one_time + [(c, self.paid[0]) for c in self.coins]) + said
        if " status " in command:
            self.pasted.append(command)
            return self.status()
        if " sent " in command:
            self.pasted.append(command)
            amount = 2 * d.t.COIN if self.fault == "sent shows another amount" else d.t.COIN
            return f"payment 1\n  to the keys {'aa' * 32} and {'bb' * 32} (localnet): {p.agc(amount)} AGC\n"
        if "--coinbase-keys" in command and "agc_miner" in command:
            out = super().paste(name, command, timeout)
            self.mined_coin = self.tip
            return out
        if "address --network" in command:
            self.pasted.append(command)
            return f"{base.ADDRESS}\nNetwork: LocalNet (this wallet file is for that network only)\n"
        return super().paste(name, command, timeout)


class EachCheckTurnsRed(base.Harness):
    def run_with(self, fault="", page=PAGE):
        world, record, measured = Stand(fault=fault), d.t.Record(p.CHECKS), {}
        with redirect_stdout(StringIO()):
            d.t.carry_out(world, None, record, play=lambda: p.play(world, record, {"mine": MINE_PAGE, "pay": page}, measured))
        return world, record, {n: c["result"] for n, c in record.checks.items()}

    def test_a_good_run_passes_every_check(self):
        world, record, results = self.run_with()
        self.assertEqual(results, dict.fromkeys(p.CHECKS, "passed"), record.checks)
        self.assertEqual(record.verdict(), "PASS")
        # The mined block, 2 to mature it, 1 for the sweep, 2 after the send, then up to the depth.
        self.assertEqual(world.tip, world.paid[1] + DEPTH)
        self.assertTrue(world.stopped)

    def test_the_commands_typed_are_the_pages_on_localnet(self):
        world, record, _ = self.run_with()
        typed = "\n".join(world.pasted)
        self.assertIn(f"send --to {base.ADDRESS} --amount 1000000000 --node 127.0.0.1:18142 --network local", typed)
        self.assertIn('export AGC_PLONK_DIR="$PWD/plonk"', typed)
        self.assertNotIn("--network testnet", typed)
        self.assertNotRegex(typed, r"--network test(?![a-z])")
        kept = json.dumps(record.commands)
        for secret in ("apple", "river", base.ADDRESS, d.t.PASSPHRASE):
            self.assertNotIn(secret, kept)

    def test_each_cause(self):
        for fault, red in (("the sweep is not accepted", "payer_has_coins"), ("the coin is not moved", "payer_has_coins"),
                           ("send is not accepted", "sent"), ("never mined", "arrived"), ("a wrong amount", "arrived"),
                           ("the payer's coins fall by more", "payer_shows_it"), ("sent shows another amount", "payer_shows_it"),
                           ("settled a block early", "still_arriving_one_short"), ("settled a block late", "settled_at_the_depth"),
                           ("status still says undoable", "settled_at_the_depth"), ("the node does not stop", "page_stops_node"),
                           ("something stays behind", "everything_stopped")):
            with self.subTest(fault):
                _, record, results = self.run_with(fault)
                self.assertIn(red, [n for n, r in results.items() if r == "failed"], record.checks)
                self.assertEqual(record.verdict(), "FAIL")

    def test_a_page_that_names_another_depth_than_the_wallet(self):
        _, record, results = self.run_with(page=PAGE.replace("**Wait until 1,440 blocks are on top", "**Wait until 1,000 blocks are on top"))
        self.assertEqual(results["arrived"], "failed", record.checks)
        self.assertEqual(results["settled_at_the_depth"], "failed", record.checks)

    def test_an_unread_list_is_not_an_empty_one(self):
        for bad in ("error: cannot reach the node\n", ""):
            with self.assertRaises(d.Fail):
                p.faces(bad)
        with self.assertRaises(d.Fail):
            p.classes("No coins yet.\n")


class TheResultFile(unittest.TestCase):
    def test_without_the_archive_every_check_is_not_run(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "result.json"
            r = subprocess.run([sys.executable, str(Path(p.__file__)), "--out", str(out)], capture_output=True, text=True, timeout=60)
            self.assertEqual(r.returncode, 2, r.stdout + r.stderr)
            result = json.loads(out.read_text())
            self.assertEqual((result["story"], result["verdict"]), ("28.6", "NOT RUN"))
            self.assertEqual({c["result"] for c in result["checks"].values()}, {"not run"})
            self.assertEqual(set(result["checks"]), set(p.CHECKS))


if __name__ == "__main__":
    unittest.main()
