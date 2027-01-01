#!/usr/bin/env python3
"""Tests of toolchain/ci_select.py. The important one reads the sources: a file that a job's tests read must select that job."""
import json, os, re, subprocess, unittest
from pathlib import Path

import sys
sys.path.insert(0, str(Path(__file__).resolve().parent))
import ci_select as S

ROOT = Path(__file__).resolve().parents[1]
os.chdir(ROOT)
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
        for t in ("--test old_stack_guard", "story_18_21_the_reference_is_not_part_of_any_build", "story_24_7a_real_keys", "toolchain/check_reachability.py"):
            self.assertIn(t, quick)
        self.assertNotIn("needs:", quick)

    def test_on_main_it_is_all_or_nothing(self):
        self.assertEqual(S.select(["fuzz/README.md"], main=True), list(S.LONG))
        self.assertEqual(S.select(["docs/glossary.md"], main=True), [])

    def test_the_workflow_and_this_tool_name_the_same_jobs(self):
        self.assertEqual(sorted(set(re.findall(r"contains\(fromJSON\(needs\.select\.outputs\.jobs\), '([a-z0-9-]+)'\)", CI))), sorted((*S.LONG, *S.SMALL, S.TEXTS_ONLY)))
        for job in (*S.LONG, S.TEXTS_ONLY):
            head = CI.split(f"\n  {job}:\n", 1)[1][:900]
            self.assertIn(f"fromJSON(needs.select.outputs.jobs), '{job}')", head, job)
            self.assertRegex(head, r"needs: (select\n|\[select, )", job)
        for job in S.SMALL:   # a full run always has them, and only a quick run may leave them out
            self.assertIn(f"    needs: select\n    if: needs.select.outputs.depth != 'quick' || contains(fromJSON(needs.select.outputs.jobs), '{job}')\n", CI.split(f"\n  {job}:\n", 1)[1][:300])
        self.assertIn("SMALL: '" + json.dumps(list(S.SMALL)) + "'", CI)
        self.assertIn('LONG: \'' + str(list(S.LONG)).replace("'", '"') + "'", CI)

    def test_every_part_of_a_split_job_exists_and_does_something(self):
        """`if: matrix.part == ...` with a value the job does not have would leave its step out for ever, and nothing would be red."""
        blocks, split = re.split(r"\n  (?=[a-z0-9-]+:\n)", CI.split("\njobs:\n", 1)[1]), 0
        for b in blocks:
            job, line, used = b.split(":", 1)[0].strip(), re.search(r"\n        part: (.*)", b), re.findall(r"if: .*matrix\.part == ('[^']*'|\d+)", b)
            lists = [[x.strip() for x in l.split(",")] for l in re.findall(r"\[([^\]]*)\]", line.group(1))] if line else [[]]
            if line and (named := re.search(r"outputs\.(node|prover)_parts", line.group(1))):   # the machines a quick run picks from
                lists = [[f"'{x}'" for x in getattr(S, named.group(1).upper() + "_PARTS")]]
                self.assertIn(json.dumps(list(getattr(S, named.group(1).upper() + "_PARTS"))), CI)   # what a full run gets
            parts = max(lists, key=len)
            for l in lists:   # a job may have one list for a quick run and one for a full run
                self.assertLessEqual(set(used), set(l), job)
            if len(parts) > 1 and any(p.startswith("'") for p in parts):   # numbered parts share one step; named parts each need their own
                self.assertEqual(set(used), set(parts), job); split += 1
        self.assertEqual(split, 3)
        self.assertIn("--machine ${{ matrix.part }}/${{ strategy.job-total }} ", CI)

    def test_what_gets_a_full_run(self):
        consensus = (ROOT / "toolchain/consensus_paths.txt").read_text()
        depth = lambda *p: S.plan(list(p), consensus)["depth"]
        for p in ("node/base_layer/core/src/validation/x.rs", "node/base_layer/core/src/chain_storage/x.rs", "docs/mechanisms.md", "circuits/plonk/x.go", "genesis/build.sh",
                  "node/Cargo.lock", "wallet/Cargo.toml", "node/.cargo/config.toml", ".github/workflows/ci.yml", "toolchain/ci_select.py", "a-new-folder/x", "docs/x.pk"):
            self.assertEqual(depth("README.md", p), "full", p)
        for p in ("node/comms/core/src/x.rs", "node/applications/agc_node/src/x.rs", "wallet/src/send.rs", "docs/design.md", "testnet/scripts/up.sh"):
            self.assertEqual(depth(p), "quick", p)
        self.assertEqual(S.plan(["README.md"], "")["depth"], "full")   # no list of consensus paths

    def test_a_change_to_documents_only_runs_the_tests_that_read_them(self):
        consensus = (ROOT / "toolchain/consensus_paths.txt").read_text()
        jobs = lambda *p: S.plan(list(p), consensus)["jobs"]
        self.assertEqual(jobs("docs/README.md", "CHANGELOG.md"), ["wallet-texts"])
        self.assertEqual(jobs("docs/glossary.md"), [])
        self.assertEqual(jobs("docs/design.md"), ["wallet-texts"])   # the node's sources name it in messages, and read it nowhere
        self.assertEqual(jobs("docs/research/tor-research-note.md"), ["node-crates"])
        self.assertEqual(jobs("docs/README.md", "wallet/src/send.rs"), ["node-crates", "prover", "fuzz-replay"])   # the whole suite has the readers too
        # every wallet test that reads a document is named in the job, by its file and by its own name
        block = CI.split("\n  wallet-texts:\n", 1)[1].split("\n  wallet:\n", 1)[0]
        readers = 0
        for src in (f for f in TRACKED if re.fullmatch(r"wallet/(tests|src)/.*\.rs", f)):
            fn, code = None, (ROOT / src).read_text()
            for line in code.splitlines():
                if m := re.match(r"\s*(?:pub )?(?:async )?fn (\w+)", line): fn = m.group(1)
                if line.lstrip().startswith("//") or not re.search(r"(include_str|include_bytes|read_to_string|fs::read|join)[^;]*docs/", line): continue
                self.assertTrue(src.startswith("wallet/tests/"), f"{src} reads a document: name it in the job")
                self.assertIn(f"--test {Path(src).stem} ", block, src)
                # a constant at the top of the file has no test of its own: every test of that file is named
                for name in [fn] if fn else re.findall(r"#\[test\]\s*fn (\w+)", code):
                    self.assertRegex(block, rf"\s{name}\s", src)
                readers += 1
        self.assertGreater(readers, 10)
        # `prover` runs the circuits' tests as well, and this run leaves it out
        self.assertEqual([(src, named) for src, owner, named in reads() if owner == "circuits/plonk/" and named.startswith("docs/")], [])

    def test_a_quick_run_follows_the_code(self):
        consensus = (ROOT / "toolchain/consensus_paths.txt").read_text()
        def go(*p):
            r = S.plan(list(p), consensus); self.assertEqual(r["depth"], "quick", p)
            return r["jobs"], r["node_parts"], r["prover_parts"], [c for c in r["crates"].split() if c != "-p"]
        others, app = S.NODE_PARTS; *suite, pays = S.PROVER_PARTS
        # a test alone: its own crate and nothing else
        self.assertEqual(go("node/comms/dht/src/connectivity/test.rs"), (["node-crates"], [others], [], ["tari_comms_dht"]))
        self.assertEqual(go("wallet/tests/route.rs"), (["prover"], [], suite, []))
        # the wallet uses no crate of the node, so a change to the network runs none of its tests; what uses the network runs
        jobs, node, prover, crates = go("node/comms/core/src/connection_manager/listener.rs")
        self.assertEqual((jobs, node, prover), (["node", "node-crates", "fuzz-replay"], [others, app], []))
        self.assertLessEqual({"tari_comms", "tari_comms_dht", "tari_p2p"}, set(crates))
        self.assertFalse({"tari_core", "agc_node", "tari_mmr", "tari_hashing"} & set(crates))
        # the node's own application, and the wallet, which builds the payments of its tests
        self.assertEqual(go("node/applications/agc_node/src/alerts.rs"), (["node-crates", "prover", "fuzz-replay"], [app], [pays], []))
        self.assertEqual(go("wallet/src/send.rs"), (["node-crates", "prover", "fuzz-replay"], [app], [*suite, pays], []))
        # a file only a test reads, a page of the node, a script no job runs, a file of the workspace itself
        self.assertEqual(go("node/applications/minotari_app_grpc/proto/base_node.proto")[2], [*suite, pays])
        for p in ("node/README.md", "toolchain/check_docs.py", "testnet/scripts/up.sh", "testnet/results/x.json", "CHANGELOG.md", "node/scripts/node_mutants.py", "wallet/scripts/wallet_mutants_expected.toml"): self.assertEqual(go(p)[0], [], p)
        self.assertEqual(go("node/deny.toml")[1], [others, app])
        # the small checks: the advisories read the dependency files, the reference model reads the fee model's table
        self.assertEqual(go("node/deny.toml")[0][-2:], ["audit", "audit-trees"])
        self.assertEqual(go("testnet/scripts/audit_gate_trees.sh")[0], ["audit", "audit-trees"])
        self.assertIn("phase1-math", go("bench/fee_model/effective_median_surge3.tsv")[0])
        for p in ("node/Cargo.lock", "wallet/Cargo.toml", "Resources/verify.sh", "reference/phase1-math/src/lib.rs"): self.assertEqual(S.plan([p], consensus)["depth"], "full", p)

    def test_no_reader_is_missed(self):
        """Every file a crate's source reads selects that crate's tests in a quick run, unless it gets a full one."""
        consensus, code, seen = (ROOT / "toolchain/consensus_paths.txt").read_text(), S.code_of_the_tree(), 0
        job = {S.CORE: "node", S.APP: "node-crates", S.WALLET: "prover", S.FUZZ: "fuzz-replay", S.MODEL: "phase1-math"}
        for src, named in sorted(code.reads):
            crate = code.crate_of(src)
            if named not in FILES or crate not in job: continue
            r = S.plan([named], consensus); seen += 1
            self.assertTrue(r["depth"] == "full" or job[crate] in r["jobs"] or (crate == S.WALLET and S.TEXTS_ONLY in r["jobs"]), f"{src} reads {named}: {r}")
        self.assertGreater(seen, 100)

    def test_the_crates_are_cargo_s(self):
        names = {S.code_of_the_tree().crates[c] for c in S.code_of_the_tree().node}
        locked = set(re.findall(r'\[\[package\]\]\nname = "([^"]+)"\nversion = "[^"]+"\n(?!source)', (ROOT / "node/Cargo.lock").read_text()))
        self.assertLessEqual(names, locked); self.assertGreater(len(names), 25)

    def test_what_a_quick_run_leaves_out_the_full_run_has(self):
        self.assertLessEqual(set(S.QUICK_LEAVES_OUT), set(S.LONG))
        # the whole wallet suite, which is why `wallet` may be left out: one machine runs these files, the other everything cargo names but them
        slow = re.search(r"--features test-esk --no-fail-fast((?: --test \w+)+)\n", CI.split("\n  prover:\n", 1)[1]).group(1).split()[1::2]
        self.assertIn("grep -vxE '" + "|".join(slow) + "'", CI)
        for f in slow: self.assertIn(f"wallet/tests/{f}.rs", FILES)
        self.assertIn("--no-fail-fast --lib --bins $(sed 's/^/--test /' <<< \"$rest\")\n", CI)
        self.assertIn("--features test-esk --doc\n", CI)
        for line in CI.splitlines():
            if line.strip().startswith("if:") and "depth" in line:
                self.assertIn("depth != 'quick'", line)      # an empty depth means full
        self.assertNotIn("event_name != 'schedule'", CI)     # the night runs every job


if __name__ == "__main__":
    unittest.main()
