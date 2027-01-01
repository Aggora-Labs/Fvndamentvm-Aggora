#!/usr/bin/env python3
"""The page docs/upgrade-and-go-back.md and the run that tests it (upgrade_and_back.py) stay consistent, and the run's verdicts cannot pass what they
should fail (Story 28.8). No node, no build, no network.

    python3 testnet/scripts/test_upgrade_and_back.py
"""
import re
import sys
import tempfile
import tomllib
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import install_join  # noqa: E402
import upgrade_and_back as u  # noqa: E402

PAGE = u.PAGE.read_text()
NODE = u.REPO / "node" / "applications" / "agc_node" / "src"


def said_by_the_source(text: str) -> str:
    """A Rust source with its string continuations joined, so that a message can be searched as it is printed."""
    return re.sub(r"\\\n\s*", "", text)


class ThePageAsTheRunReadsIt(unittest.TestCase):
    def test_every_block_is_marked_and_in_the_order_the_run_uses(self):
        self.assertEqual(tuple(u.blocks(PAGE)), u.STEPS)

    def test_a_block_without_a_marker_or_a_missing_one_is_refused(self):
        with self.assertRaises(u.Fail):
            u.blocks(PAGE + "\n```sh\nrm -rf /tmp/x\n```\n")
        with self.assertRaises(u.Fail):
            u.blocks(PAGE.replace("<!-- upgrade:back -->", "<!-- upgrade:other -->"))

    def test_stop_and_start_are_the_install_pages_own(self):
        mine, theirs = u.blocks(PAGE), install_join.blocks(u.INSTALL.read_text())
        for name in ("stop", "start"):
            self.assertEqual(mine[name], theirs[name], name)

    def test_the_run_changes_three_lines_of_the_set_block_and_nothing_else_names_a_network(self):
        b = u.blocks(PAGE)
        out = u.substitute(b["set"], "localnet", "local", "abc123")
        changed = [a for a, c in zip(b["set"].split("\n"), out.split("\n")) if a != c]
        self.assertEqual(changed, list(u.SUBSTITUTED))
        for name, block in b.items():
            if name != "set":
                self.assertNotRegex(block, r"testnet|localnet|origin/main", name)

    def test_the_old_program_is_kept_before_the_new_one_is_built_or_put_in_place(self):
        order = list(u.blocks(PAGE))
        self.assertLess(order.index("keep"), order.index("build"))
        self.assertLess(order.index("keep-wallet"), order.index("build-wallet"))
        self.assertLess(order.index("compare"), order.index("swap"))
        self.assertLess(order.index("stop"), order.index("swap"))

    def test_the_build_is_locked_and_no_block_deletes_anything(self):
        b = u.blocks(PAGE)
        for name in ("build", "build-wallet"):
            self.assertIn("--locked", b[name])
        for name, block in b.items():
            self.assertNotRegex(block, r"\brm\b|\bmv\b", name)

    def test_the_check_block_asks_the_port_the_start_block_sets(self):
        b = u.blocks(PAGE)
        self.assertEqual(set(re.findall(r"127\.0\.0\.1:(\d+)", b["check"])), {str(u.http_port(b["start"]))})

    def test_what_the_page_and_the_run_quote_is_what_the_programs_say(self):
        node = said_by_the_source((NODE / "builder.rs").read_text() + (NODE / "agc_state_ops.rs").read_text())
        wallet = said_by_the_source((u.REPO / "wallet" / "src" / "words.rs").read_text())
        flat = " ".join(PAGE.split())
        for words in ("This node did not start.", "Nothing was changed or deleted. To start again, run this one command",
                      "starts from another genesis", "was written by another version of the node (store format",
                      "A peer starts its chain from another genesis than this node, so one of the two is out of date."):
            self.assertIn(words, flat, words)
            self.assertIn(words, node, words)
        for words in ("chain that starts from another genesis than this program's", "Nothing was changed."):
            self.assertIn(words, wallet, words)
        self.assertIn("unknown file version", (u.REPO / "wallet" / "src" / "store.rs").read_text())


class TheVerdicts(unittest.TestCase):
    TIP = {"has_tip": True, "height": 20, "hash": "aa", "health": "healthy"}
    SAID = "This node did not start. ... starts from another genesis (dddd) than (pppp). Nothing was changed or deleted. ... mv -- 'a' 'b'"

    def test_only_the_same_healthy_tip_is_the_same_chain(self):
        self.assertEqual(u.judge_same_chain(self.TIP, dict(self.TIP)), [])
        for after in (None, {"has_tip": False}, {**self.TIP, "height": 19}, {**self.TIP, "height": 0}, {**self.TIP, "hash": "bb"}, {**self.TIP, "health": "stuck: x"}):
            self.assertNotEqual(u.judge_same_chain(self.TIP, after), [], after)

    def test_a_refusal_passes_only_with_an_error_the_reason_both_ids_and_nothing_changed(self):
        self.assertEqual(u.judge_node_refusal(1, self.SAID, "dddd", "pppp", []), [])
        for code, said, changed in ((None, self.SAID, []), (0, self.SAID, []), (1, "database error", []), (1, self.SAID.replace("dddd", ""), []),
                                    (1, self.SAID.replace("pppp", ""), []), (1, self.SAID.replace("mv -- ", ""), []),
                                    (1, self.SAID, ["agc_state/data.mdb"])):
            self.assertNotEqual(u.judge_node_refusal(code, said, "dddd", "pppp", changed), [], (code, said, changed))

    def test_a_wallet_refusal_passes_only_with_an_error_the_reason_and_no_file_changed(self):
        said = "... starts from another genesis ... Nothing was changed. ... agc-wallet rescan ..."
        self.assertEqual(u.judge_wallet_refusal(1, said, []), [])
        for code, out, changed in ((0, said, []), (1, "wrong passphrase", []), (1, said, ["my.agcw"])):
            self.assertNotEqual(u.judge_wallet_refusal(code, out, changed), [], (code, out, changed))

    def test_a_program_is_the_commit_only_if_its_version_line_names_it(self):
        self.assertEqual(u.judge_version("agc_node 6.0.0-" + "a" * 40 + "-release", "a" * 40), [])
        self.assertNotEqual(u.judge_version("agc_node 6.0.0-" + "b" * 40 + "-release", "a" * 40), [])

    def test_the_total_of_a_listing_is_read_in_base_units_and_a_listing_without_one_is_refused(self):
        self.assertEqual(u.total("x\nArriving: 1.000000000 AGC\nTotal: 43782.506020883 AGC\ny"), 43782506020883)
        with self.assertRaises(u.Fail):
            u.total("no coins here")

    def test_the_payee_must_hold_each_payment_at_exactly_what_its_age_leaves(self):
        self.assertEqual([u.kept_after(10**9, n) for n in (0, 1)], [10**9, 994_999_999])

        def sent(*blocks):
            return "The payments\n" + "".join(f"payment aa\n  This wallet's scan: included, in block {b} of the chain this wallet scanned.\n" for b in blocks)

        def listing(*coins):
            whole = sum(coins)
            return "".join(f"{c // 10**9}.{c % 10**9:09d} AGC - held 1 month.\n" for c in coins) + f"Total: {whole // 10**9}.{whole % 10**9:09d} AGC\n"

        old, new = 994_999_999, 10**9
        judge = lambda s, l: u.judge_received(s, l, 10**9, 10)      # noqa: E731
        self.assertFalse(judge(sent(13, 17, 23), listing(old, old, new)))
        self.assertFalse(judge(sent(11, 13, 17), listing(new, new, new)))
        for s, l in ((sent(13, 17, 23), listing(new, new, new)), (sent(13, 17, 23), listing(old, old + 1, new)), (sent(13, 17, 23), listing(old, new)),
                     (sent(13, 17), listing(old, old, new)), (sent(13, 17, 23), listing(old, old, new).replace("Total: 2.98", "Total: 2.99"))):
            self.assertTrue(judge(s, l))

    def test_a_changed_a_new_and_a_removed_file_are_all_seen_and_lock_files_and_logs_are_not(self):
        with tempfile.TemporaryDirectory() as d:
            root = Path(d)
            (root / "a").write_text("1")
            (root / "b").write_text("1")
            before = u.hashes(root)
            (root / "a").write_text("2")
            (root / "b").unlink()
            (root / "c").write_text("1")
            for ignored in ("lock.mdb", "agc_node.lock", "node.log"):
                (root / ignored).write_text("x")
            self.assertEqual(u.changed_files(before, u.hashes(root)), ["a", "b", "c"])


class TheSettingsTheRunAdds(unittest.TestCase):
    def test_keys_land_in_their_table_and_replace_what_was_there(self):
        text = '[base_node]\n#grpc_enabled = false\nuse_libtor = true\nallow = [\n "a",\n]\nother = 1\n[base_node.p2p]\nallow_test_addresses = false\n'
        out = u.set_keys(text, "base_node", ["use_libtor = false", 'allow = ["b"]'])
        out = u.set_keys(out, "base_node.p2p", ["allow_test_addresses = true"])
        out = u.set_keys(out, "auto_update", ["check_interval = 0"])
        got = tomllib.loads(out)
        self.assertEqual((got["base_node"]["use_libtor"], got["base_node"]["allow"], got["base_node"]["other"]), (False, ["b"], 1))
        self.assertTrue(got["base_node"]["p2p"]["allow_test_addresses"])
        self.assertEqual(got["auto_update"]["check_interval"], 0)

    def test_the_key_in_an_address_is_the_32_bytes_after_the_version(self):
        raw = bytes([7]) + bytes(range(32)) + bytes(16)
        alphabet = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz"
        n, text = int.from_bytes(raw, "big"), ""
        while n:
            n, r = divmod(n, 58)
            text = alphabet[r] + text
        self.assertEqual(u.address_pk(text), bytes(range(32)).hex())


if __name__ == "__main__":
    unittest.main()
