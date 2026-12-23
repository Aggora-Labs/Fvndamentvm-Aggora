#!/usr/bin/env python3
"""Tests of toolchain/test_shards.py with a stand-in `cargo` and a stand-in test binary: over all machines every test runs exactly once."""
import json, os, stat, subprocess, sys, tempfile, unittest
from pathlib import Path

import update_timings

TOOL = Path(__file__).resolve().parent / "test_shards.py"
NAMES = [f"a::long::t{i}" for i in range(12)] + ["b::one::t"] + [f"c{i}::m::t" for i in range(40)]
WEIGHTS = {**{n: 100.0 for n in NAMES if n.startswith("a::")}, "b::one::t": 900.0}
BINARY = """#!/usr/bin/env python3
import json, os, sys
names, a = json.loads(os.environ["FAKE_NAMES"]), sys.argv[1:]
if a == ["--list"]: print("\\n".join(n + ": test" for n in names)); sys.exit()
run = a[a.index("--exact") + 1:]; bad = os.environ.get("FAKE_FAIL")
if os.environ.get("FAKE_LOSE") in run: run.remove(os.environ["FAKE_LOSE"])
slow = json.loads(os.environ.get("FAKE_SLOW", "{}"))
for n in run: print(json.dumps({"type": "test", "event": "failed" if n == bad else "ok", "name": n, "exec_time": slow.get(n, 0.1)}))
f = int(bad in run)
print(json.dumps({"type": "suite", "event": "failed" if f else "ok", "passed": len(run) - f, "failed": f, "ignored": 0})); sys.exit(101 if f else 0)
"""


class Shards(unittest.TestCase):
    def setUp(self):
        self.d = tempfile.TemporaryDirectory(); self.addCleanup(self.d.cleanup); d = Path(self.d.name)
        (d / "bin").mkdir(); (d / "t").write_text(BINARY); (d / "w.json").write_text(json.dumps(WEIGHTS))
        art = json.dumps({"reason": "compiler-artifact", "executable": str(d / "t"), "target": {"name": "tari_core"}, "profile": {"test": True}})
        (d / "bin/cargo").write_text(f"#!/bin/sh\necho '{art}'\n")
        for f in ("t", "bin/cargo"): os.chmod(d / f, 0o700)

    def run_machine(self, m, *more, **env):
        d = Path(self.d.name); out = d / m.replace("/", "-")
        e = {**os.environ, "PATH": f"{d}/bin:{os.environ['PATH']}", "FAKE_NAMES": json.dumps(NAMES), **env}
        r = subprocess.run([sys.executable, str(TOOL), str(out), "--machine", m, "--weights", str(d / "w.json"), *more], env=e, capture_output=True, text=True)
        return r, json.loads((out / "passed.json").read_text()) if (out / "passed.json").exists() else None

    def test_every_test_runs_once_over_all_machines(self):
        for n in (1, 2, 3):
            ran = []
            for m in range(1, n + 1):
                r, passed = self.run_machine(f"{m}/{n}"); self.assertEqual(r.returncode, 0, r.stderr); self.assertTrue(passed); ran += passed
            self.assertEqual(sorted(ran), sorted(NAMES), n)

    def test_a_long_group_is_cut_and_a_single_test_is_not(self):
        with_a = 0
        for m in (1, 2, 3):
            _, passed = self.run_machine(f"{m}/3"); with_a += any(x.startswith("a::") for x in passed)
        self.assertGreater(with_a, 1)

    def test_a_quick_run_leaves_out_only_the_tests_recorded_as_slow_and_says_so(self):
        r, passed = self.run_machine("1/1", "--skip-over", "10")
        self.assertEqual(sorted(passed), sorted(n for n in NAMES if n not in WEIGHTS)); self.assertIn("QUICK RUN: 13 tests", r.stdout)

    def test_a_run_prints_its_times_and_names_a_test_slower_than_recorded(self):
        slow = json.dumps({"c1::m::t": 30.0})
        r, _ = self.run_machine("1/1", FAKE_SLOW=slow)
        self.assertIn("SLOWER THAN RECORDED by more than 10 s: 1 tests, c1::m::t 30 s", r.stdout)
        old = {"b::one::t": 900.0, "z::gone": 7.0, "c2::m::t": 0.1}
        new = update_timings.merged(old, ["2026-12-23T19:05:16.5Z " + ln for ln in r.stdout.splitlines()])
        self.assertEqual((new["c1::m::t"], new["b::one::t"], new["z::gone"], new["c2::m::t"]), (30.0, 0.1, 7.0, 0.1))
        self.assertNotIn("SLOWER", self.run_machine("1/1")[0].stdout)

    def test_a_failure_a_lost_test_and_a_wrong_machine_are_red(self):
        rc = [self.run_machine(f"{m}/3", FAKE_FAIL="b::one::t")[0].returncode for m in (1, 2, 3)]
        self.assertEqual(sorted(map(bool, rc)), [False, False, True])
        self.assertNotEqual(self.run_machine("1/1", FAKE_LOSE="b::one::t")[0].returncode, 0)
        for m in ("0/3", "4/3"): self.assertNotEqual(self.run_machine(m)[0].returncode, 0)


if __name__ == "__main__":
    unittest.main()
