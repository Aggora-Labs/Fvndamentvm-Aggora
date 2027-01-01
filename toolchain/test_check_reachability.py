#!/usr/bin/env python3
"""Tests of toolchain/check_reachability.py. They plant faults into the real tree (in memory), so the parser meets the real Rust.

    python3 toolchain/test_check_reachability.py
"""
import contextlib, io, sys, tempfile, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_reachability as R

TREE = R.read_tree(R.ROOT / "node")
STATE, BLOCK, SERVICE = (R.SRC + path for path, _, _ in R.GUARDS)
GENESIS = R.SRC + "blocks/genesis_block.rs"
PLANTED = "applications/agc_node/src/planted.rs"
# split so that no needle is spelled here for a reader to trip over
STATE_NAME, BLOCK_NAME, SERVICE_NAME = "Agc" + "ChainState", "Agc" + "Block", "Agc" + "Mempool"


def with_file(rel, text):
    return R.check({**TREE, rel: text})


def edited(rel, old, new):
    assert TREE[rel].count(old) >= 1, f"the fixture lost `{old}` in {rel}"
    return with_file(rel, TREE[rel].replace(old, new, 1))


class Reachability(unittest.TestCase):
    def test_the_real_tree_passes(self):
        self.assertEqual(R.check(TREE), [])

    def test_an_offender_in_agc_node_is_found_by_each_guard(self):
        for name, test in ((STATE_NAME, R.GUARDS[0][1]), (BLOCK_NAME, R.GUARDS[1][1]), (SERVICE_NAME, R.GUARDS[2][1])):
            problems = with_file(PLANTED, f"fn a() {{}}\nuse x::{name};\n")
            self.assertEqual(problems, [f"{test}: node/{PLANTED}:2 names a module that is not to be reached from there"])

    def test_a_comment_line_is_not_an_offender(self):
        self.assertEqual(with_file(PLANTED, f"// {STATE_NAME}\n    /// {BLOCK_NAME}\n\t//! {SERVICE_NAME}\n"), [])

    def test_the_view_tag_seam_is_exempt_for_the_service_guard_only(self):
        line = f"use x::{{ViewTags, {SERVICE_NAME}}};\n"
        self.assertEqual(with_file(PLANTED, line), [])
        self.assertEqual(len(with_file(PLANTED, f"use x::{{ViewTags, {STATE_NAME}}};\n")), 1)

    def test_only_the_named_items_of_the_genesis_file_are_exempt(self):
        number = len(R.rust_lines(TREE[GENESIS]))
        problems = with_file(GENESIS, TREE[GENESIS] + f"fn live() -> {BLOCK_NAME} {{}}\n")
        self.assertEqual(len(problems), 1, problems)
        self.assertIn(f"node/{GENESIS}:{number}", problems[0])

    def test_a_stale_entry_fails(self):
        for rel in (STATE, BLOCK):
            problems = edited(rel, '_REACHABILITY_ALLOWED: &[&str] = &[\n', '_REACHABILITY_ALLOWED: &[&str] = &[\n    "applications/gone.rs",\n')
            self.assertEqual(len(problems), 1, problems)
            self.assertIn("stale allowlist entry `applications/gone.rs`", problems[0])

    def test_a_removed_entry_names_the_line(self):
        miner = "applications/agc_node/src/miner_pow.rs"
        line = next(n for n, l in enumerate(R.rust_lines(TREE[miner]), 1) if "MAX_REWIND_DEPTH" in l and "agc_state::" in l)
        problems = edited(STATE, f'    "{miner}",\n', "")
        self.assertEqual(problems, [f"{R.GUARDS[0][1]}: node/{miner}:{line} names a module that is not to be reached from there"])

    def test_a_source_that_cannot_be_read_fails_and_never_passes(self):
        opening = "pub(crate) const STATE_REACHABILITY_ALLOWED: &[&str] = &["
        for rel, old, new in (
            (STATE, opening, "pub(crate) const STATE_ALLOWED: &[&str] = &["),
            (STATE, opening + "\n", opening + "\n    SOME_OTHER_LIST,\n"),
            (STATE, "fn agc_state_is_reachable_from_no_live_path", "fn renamed"),
            (STATE, 'concat!("Agc", "ChainState"),', "STATE_NEEDLE,"),
            (BLOCK, "let needles = [", "let needles = vec!["),
            (BLOCK, 'span("pub fn network_leaf(", "}"),', "whole_file(),"),
            (BLOCK, "pub(crate) const BLOCK_REACHABILITY_ALLOWED", "const ELSEWHERE"),
            (SERVICE, 'line.contains("ViewTag")', "is_seam(line)"),
            (SERVICE, "    let allowed = [\n", "    let allowed = list();\n    [\n"),
            (GENESIS, "pub fn network_leaf(", "pub fn moved("),
        ):
            files = {**TREE, rel: TREE[rel].replace(old, new)}
            self.assertNotEqual(files[rel], TREE[rel], old)
            with self.subTest(old=old), self.assertRaises(R.Unreadable):
                R.check(files)

    def test_a_changed_rule_fails(self):
        start = TREE[STATE].index("fn agc_state_is_reachable_from_no_live_path")
        end = TREE[STATE].index("\n}\n", start)
        body = TREE[STATE][start:end]
        for rule in R.RULES:
            self.assertIn(rule, body)
            with self.subTest(rule=rule), self.assertRaises(R.Unreadable):
                R.check({**TREE, STATE: TREE[STATE][:start] + body.replace(rule, "other") + TREE[STATE][end:]})

    def test_a_missing_guard_and_a_missing_tree_fail(self):
        with self.assertRaises(R.Unreadable):
            R.check({rel: text for rel, text in TREE.items() if rel != SERVICE})
        with tempfile.TemporaryDirectory() as d, contextlib.redirect_stderr(io.StringIO()) as said:
            self.assertEqual(R.main(Path(d)), 1)
            self.assertIn("cannot check", said.getvalue())

    def test_target_and_dot_folders_are_not_walked(self):
        with tempfile.TemporaryDirectory() as d:
            for rel in ("a.rs", "x/.b.rs", "x/c.txt", "target/d.rs", "x/target/e.rs", ".git/f.rs"):
                path = Path(d, rel)
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("")
            self.assertEqual(sorted(R.read_tree(Path(d))), ["a.rs", "x/.b.rs"])


if __name__ == "__main__":
    unittest.main()
