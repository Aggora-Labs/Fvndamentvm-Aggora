#!/usr/bin/env python3
"""Tests of toolchain/ci_select.py. The important one reads the sources: a file that a job's tests read must select that job."""
import re, subprocess, unittest
from pathlib import Path

import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
import ci_select as S

ROOT = Path(__file__).resolve().parents[1]
TRACKED = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, check=True, capture_output=True, text=True).stdout.split("\0")[:-1]
FILES = set(TRACKED)
DIRS = {"/".join(p.split("/")[:n]) for p in TRACKED for n in range(1, p.count("/") + 1)}
CI = (ROOT / ".github/workflows/ci.yml").read_text()
# the code each long job builds or runs
OWNERS = {
    "node/": ("node", "node-crates", "node-features", "prover"), "wallet/": ("wallet", "prover"), "plonk-verifier/": ("verifier",), "circuits/plonk/": ("prover", "verifier"),
    "fuzz/": ("fuzz-replay",), "genesis/": ("genesis",), "bench/difficulty_lab/": ("difficulty-lab",),
}
NAMED = re.compile(r"(?<![A-Za-z0-9_-])((?:docs|bench|testnet|toolchain|genesis|Resources|Public_keys|fuzz|circuits|reference|constants|poseidon2|plonk-verifier|wallet|node|proposals|archive)/[A-Za-z0-9_./-]*[A-Za-z0-9_-])")


def reads():
    """(source file, path it names in code, not in a comment)"""
    for src in TRACKED:
        owner = next((o for o in OWNERS if src.startswith(o)), None)
        # the mutation runners (only the manual job runs them) and the benchmarks (run by hand)
        # old_stack_guard.rs scans the whole tree, so the `constants` job runs it on every change (test_the_tree_scans_run_on_every_change)
        if not owner or src.endswith("/old_stack_guard.rs") or "/vendor/" in src or "/benches/" in src or src.startswith(("node/scripts/", "wallet/scripts/")) or not src.endswith((".rs", ".go", ".sh", ".py", ".toml")):
            continue
        for line in (ROOT / src).read_text(errors="replace").splitlines():
            if line.lstrip().startswith(("//", "#", "*")):
                continue
            for named in NAMED.findall(line.split(" // ")[0]):
                if named in FILES or named in DIRS:
                    yield src, owner, named


class Select(unittest.TestCase):
    def test_a_file_a_job_reads_selects_that_job(self):
        missing, seen = set(), 0
        for src, owner, named in reads():
            seen += 1
            under = [named] if named in FILES else [p for p in TRACKED if p.startswith(named + "/")]
            for p in under:
                if p.startswith(owner):
                    continue
                for job in OWNERS[owner]:
                    if job not in S.jobs_for(p):
                        missing.add(f"{src} names {named}: {p} does not select {job}")
        self.assertGreater(seen, 100, "the scan found almost nothing, so it proves nothing")
        self.assertEqual(sorted(missing), [], "\n".join(sorted(missing)[:40]))

    def test_every_rule_names_something_that_exists(self):
        for rule, _ in S.RULES:
            self.assertTrue(rule in FILES or rule.rstrip("/") in DIRS, rule)

    def test_an_unknown_path_runs_everything(self):
        self.assertEqual(S.select(["a-new-folder/x.rs"]), list(S.LONG))
        self.assertEqual(S.select(["README.md", "new.toml"]), list(S.LONG))

    def test_a_job_s_own_code_selects_it(self):
        for owner, jobs in OWNERS.items():
            for job in jobs:
                self.assertIn(job, S.jobs_for(owner + "x"))

    def test_examples(self):
        self.assertEqual(S.select(["README.md", "docs/glossary.md"]), [])
        self.assertEqual(S.select([]), [])
        self.assertNotIn("verifier", S.select(["wallet/src/send.rs"]))
        self.assertIn("verifier", S.select(["wallet/Cargo.lock"]))
        self.assertIn("verifier", S.select(["node/base_layer/core/Cargo.toml"]))
        for p in ("circuits/plonk/x.go", "plonk-verifier/src/lib.rs", "toolchain/pins.env", ".github/workflows/ci.yml", "toolchain/ci_select.py"):
            self.assertEqual(S.select([p]), list(S.LONG), p)

    def test_a_key_file_anywhere_runs_everything(self):
        for p in ("docs/x.pk", "archive/bn254_g1.dat", "wallet/agc_prover"):
            self.assertEqual(S.select([p]), list(S.LONG), p)

    def test_the_tree_scans_run_on_every_change(self):
        quick = CI.split("\n  constants:\n", 1)[1].split("\n  roster:\n", 1)[0]
        for t in ("--test old_stack_guard", "story_18_21_the_reference_is_not_part_of_any_build", "story_24_7a_real_keys"):
            self.assertIn(t, quick)
        self.assertNotIn("needs:", quick)

    def test_on_main_it_is_all_or_nothing(self):
        self.assertEqual(S.select(["fuzz/README.md"], main=True), list(S.LONG))
        self.assertEqual(S.select(["docs/glossary.md"], main=True), [])

    def test_the_workflow_and_this_tool_name_the_same_jobs(self):
        self.assertEqual(sorted(set(re.findall(r"contains\(fromJSON\(needs\.select\.outputs\.jobs\), '([a-z0-9-]+)'\)", CI))), sorted(S.LONG))
        for job in S.LONG:
            head = CI.split(f"\n  {job}:\n", 1)[1][:900]
            self.assertIn(f"fromJSON(needs.select.outputs.jobs), '{job}')", head, job)
            self.assertRegex(head, r"needs: (select\n|\[select, )", job)
        self.assertIn('LONG: \'' + str(list(S.LONG)).replace("'", '"') + "'", CI)

    def test_every_part_of_a_split_job_exists_and_does_something(self):
        """`if: matrix.part == ...` with a value the job does not have would leave its step out for ever, and nothing would be red."""
        blocks, split = re.split(r"\n  (?=[a-z0-9-]+:\n)", CI.split("\njobs:\n", 1)[1]), 0
        for b in blocks:
            job, listed, used = b.split(":", 1)[0].strip(), re.search(r"\n        part: \[([^\]]*)\]", b), re.findall(r"if: .*matrix\.part == ('[^']*'|\d+)", b)
            parts = [x.strip() for x in listed.group(1).split(",")] if listed else []
            self.assertLessEqual(set(used), set(parts), job)
            if len(parts) > 1 and any(p.startswith("'") for p in parts):   # numbered parts share one step; named parts each need their own
                self.assertEqual(set(used), set(parts), job); split += 1
        self.assertEqual(split, 2)
        for n in ("1", "2", "3"):
            self.assertIn(n, re.search(r"\n  node:\n.*?part: \[([^\]]*)\]", CI, re.S).group(1))
        self.assertIn("--machine ${{ matrix.part }}/3 ", CI)


if __name__ == "__main__":
    unittest.main()
