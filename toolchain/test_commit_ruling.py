#!/usr/bin/env python3
"""Story 17.5 (D-828, AGC-31): the rule table on `commit_ruling`'s pure functions, plus one end-to-end test in a real scratch git repository
with the real hook (red on an unnamed commit, green on a named one).

    python3 -m unittest toolchain/test_commit_ruling.py
"""
import importlib.util, io, os, shutil, subprocess, sys, tempfile, unittest
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("commit_ruling", HERE / "commit_ruling.py")
cr = importlib.util.module_from_spec(spec); spec.loader.exec_module(cr)

PATHS = "docs/mechanisms.md\nnode/base_layer/core/src/chain_storage/  # state\n!node/base_layer/core/src/chain_storage/scratch_tests/\n"
INC, EXE = cr.load_paths(PATHS)


def judge(files, msg, root=None, merge=False): return cr.judge(files, msg, INC, EXE, root or tempfile.gettempdir(), merge)


class Table(unittest.TestCase):
    def test_commit_ruling_R1_unnamed_refused_path_named(self):
        ok, hit, _ = judge(["docs/mechanisms.md"], "fix a thing"); self.assertFalse(ok); self.assertEqual(hit, ["docs/mechanisms.md"])
    def test_commit_ruling_R2_R3_named_allowed(self):
        self.assertTrue(judge(["docs/mechanisms.md"], "fix a thing (D-829)")[0]); self.assertTrue(judge(["docs/mechanisms.md"], "DW-1043")[0]); self.assertTrue(judge(["docs/mechanisms.md"], "consensus: x (AIP-0007)")[0])
    def test_commit_ruling_R4_outside_the_list(self):
        self.assertTrue(judge(["docs/design.md", "README.md"], "anything")[0])
    def test_commit_ruling_R7_merge(self):
        self.assertTrue(judge(["docs/mechanisms.md"], "Merge remote-tracking branch 'origin/main'", merge=True)[0])
    def test_commit_ruling_R8_word_boundary(self):
        for m in ("AD-5", "XAIP-1", "ID-12", "ADW-3", "D-", "D-12345"): self.assertFalse(judge(["docs/mechanisms.md"], m)[0], m)
    def test_commit_ruling_R9_exemption(self):
        ok, hit, _ = judge(["node/base_layer/core/src/chain_storage/scratch_tests/a.rs", "node/base_layer/core/src/chain_storage/mint.rs"], "x")
        self.assertFalse(ok); self.assertEqual(hit, ["node/base_layer/core/src/chain_storage/mint.rs"])
        self.assertTrue(judge(["node/base_layer/core/src/chain_storage/scratch_tests/a.rs"], "x")[0])
    def test_commit_ruling_comment_lines_do_not_count(self):
        self.assertFalse(judge(["docs/mechanisms.md"], "x\n# see D-829 in the template")[0])
    def test_commit_ruling_prefix_is_a_directory_only_with_slash(self):
        self.assertTrue(judge(["docs/mechanisms.md.bak"], "x")[0])


class Hook(unittest.TestCase):
    def setUp(self):
        self.root = Path(tempfile.mkdtemp()); self.env = dict(os.environ, GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@t", GIT_COMMITTER_NAME="t", GIT_COMMITTER_EMAIL="t@t")
        self.env.pop("AGC_COMMIT_OVERRIDE", None); self.env.update(GIT_CONFIG_GLOBAL="/dev/null", GIT_CONFIG_NOSYSTEM="1")
    def tearDown(self): shutil.rmtree(self.root, ignore_errors=True)
    def msgfile(self, text): p = self.root / "MSG"; p.write_text(text); return p
    def test_commit_ruling_R10_override(self):
        subprocess.run(["git", "init", "-q"], cwd=self.root, check=True); (self.root / "toolchain").mkdir(); (self.root / "toolchain/consensus_paths.txt").write_text(PATHS)
        (self.root / "docs").mkdir(); (self.root / "docs/mechanisms.md").write_text("x"); subprocess.run(["git", "add", "-A"], cwd=self.root, check=True)
        m = self.msgfile("x"); out = io.StringIO()
        self.assertEqual(cr.hook(m, {}, self.root, out), 1); self.assertIn("name the ruling: add AIP-nnnn, D-nnn or DW-nnn", out.getvalue()); self.assertIn("docs/mechanisms.md", out.getvalue())
        self.assertEqual(cr.hook(m, {"AGC_COMMIT_OVERRIDE": "   "}, self.root, io.StringIO()), 1)
        out = io.StringIO(); self.assertEqual(cr.hook(m, {"AGC_COMMIT_OVERRIDE": "emergency"}, self.root, out), 0); self.assertIn("OVERRIDDEN", out.getvalue())
        self.assertIn("emergency", (self.root / "ci-local/commit-overrides.log").read_text())

    def git(self, *a, check=True, env=None):
        return subprocess.run(["git", *a], cwd=self.root, env=env or self.env, capture_output=True, text=True, check=check)

    def repo(self):
        self.git("init", "-q"); (self.root / "toolchain/hooks").mkdir(parents=True)
        for f in ("commit_ruling.py", "consensus_paths.txt", "hooks/commit-msg"): shutil.copy2(HERE / f, self.root / "toolchain" / f)
        (self.root / "docs").mkdir(); (self.root / "docs/design.md").write_text("a"); self.git("add", "-A")
        self.git("-c", "core.hooksPath=/dev/null", "commit", "-qm", "base")
        self.git("config", "core.hooksPath", "toolchain/hooks")

    def test_commit_ruling_end_to_end_hook_and_range(self):
        self.repo(); base = self.git("rev-parse", "HEAD").stdout.strip()
        (self.root / "docs/mechanisms.md").write_text("one"); self.git("add", "-A")
        p = self.git("commit", "-qm", "x", check=False); self.assertNotEqual(p.returncode, 0); self.assertIn("docs/mechanisms.md", p.stderr)
        p = self.git("commit", "-qm", "x (D-829)", check=False); self.assertEqual(p.returncode, 0, p.stderr)
        (self.root / "docs/design.md").write_text("b"); self.git("add", "-A"); self.assertEqual(self.git("commit", "-qm", "docs only", check=False).returncode, 0)
        r = lambda: subprocess.run([sys.executable, "toolchain/commit_ruling.py", "--range", f"{base}..HEAD"], cwd=self.root, capture_output=True, text=True)
        self.assertEqual(r().returncode, 0, r().stdout)                                  # J2: named and docs-only
        (self.root / "docs/mechanisms.md").write_text("two"); self.git("add", "-A")
        self.assertEqual(self.git("commit", "-qm", "sneaky", "--no-verify", check=False).returncode, 0)   # the hook bypassed
        p = r(); self.assertEqual(p.returncode, 1); self.assertIn("sneaky", p.stdout); self.assertIn("docs/mechanisms.md", p.stdout)   # J1
    def test_commit_ruling_ci_mode(self):
        self.repo(); base = self.git("rev-parse", "HEAD").stdout.strip()
        (self.root / "docs/mechanisms.md").write_text("two"); self.git("add", "-A"); self.git("commit", "-qm", "sneaky", "--no-verify")
        run = lambda *a: subprocess.run([sys.executable, "toolchain/commit_ruling.py", "--ci", *a], cwd=self.root, capture_output=True, text=True)
        p = run("--base", base); self.assertEqual(p.returncode, 1); self.assertIn("sneaky", p.stdout)            # a valid base: fails, names the commit
        p = run("--base", "0" * 40); self.assertEqual(p.returncode, 0); self.assertIn("REPORTED", p.stdout); self.assertIn("sneaky", p.stdout)   # a new branch: first run, reported, not failed
        (self.root / "ci-local").mkdir(); import json; (self.root / "ci-local/state.json").write_text(json.dumps({"rulings": {"head": base, "tree": "t", "dirty": False, "at": "x"}}))
        self.assertEqual(run().returncode, 1)                                                                         # the state file's head is the base

    def test_commit_ruling_scissors_line_is_not_message(self):
        self.assertFalse(cr.names_ruling(cr.strip_comments("x\n# ------------------------ >8 ------------------------\ndiff: D-829")))

    def test_commit_ruling_merge_is_not_checked_by_hook(self):
        self.repo(); self.git("checkout", "-qb", "side"); (self.root / "docs/mechanisms.md").write_text("s"); self.git("add", "-A")
        self.git("commit", "-qm", "side (D-1)"); self.git("checkout", "-q", "-"); (self.root / "docs/design.md").write_text("m"); self.git("add", "-A"); self.git("commit", "-qm", "main")
        p = self.git("merge", "--no-ff", "-m", "Merge side", "side", check=False); self.assertEqual(p.returncode, 0, p.stderr)


class CI(unittest.TestCase):
    def test_commit_ruling_real_paths_file_parses_and_covers_manifest_sources(self):
        inc, exe = cr.load_paths((HERE / "consensus_paths.txt").read_text())
        self.assertTrue(inc)
        for f in ("docs/mechanisms.md", "docs/note-encryption.md", "genesis/build.sh", "Resources/city-zone-roster.csv", "reference/phase1-math/k_table.bin",
                  "circuits/plonk/vk/agc_payment.vk", "node/base_layer/core/src/blocks/genesis_manifest.rs", "node/base_layer/core/src/blocks/agc_block/kat_independent.py", "toolchain/pins.env", "Public_keys/Mainnet_Keys/x.pub"):
            self.assertEqual(cr.triggering([f], inc, exe), [f], f)
        self.assertEqual(cr.triggering(["docs/design.md", "toolchain/README.md"], inc, exe), [])


if __name__ == "__main__":
    unittest.main()
