#!/usr/bin/env python3
"""Story 16.29 T4: the night script's own test.   python3 -m unittest node/scripts/test_time_budget_drift.py   (or run from node/scripts)"""
import os, subprocess, sys, tempfile, unittest

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import time_budget_drift as D  # noqa: E402

def canned():
    """An RX file 3 % under every pin (so scale 1.0 passes, 0.5 is DRIFT UP and 2.0 is DRIFT DOWN whatever the pins are)."""
    p = {n: int(v * 0.97) for n, v in D.pins().items()}
    return (f"RX profile=jit flags=X n=200 builds=5 build_median_us=1 build_p99_us={p['MEASURED_RX_VM_BUILD_JIT_US']} hash_median_us=1 hash_p99_us={p['MEASURED_RX_LIGHT_HASH_JIT_US']} hash_max_us=1\n"
            f"RX profile=nojit flags=FLAG_DEFAULT n=200 builds=5 build_median_us=1 build_p99_us={p['MEASURED_RX_VM_BUILD_NOJIT_US']} hash_median_us=1 hash_p99_us={p['MEASURED_RX_LIGHT_HASH_NOJIT_US']} hash_max_us=1\n")


class Drift(unittest.TestCase):
    def run_script(self, *extra, text=None):
        text = canned() if text is None else text
        with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as f:
            f.write(text)
        try:
            return subprocess.run([sys.executable, os.path.join(HERE, "time_budget_drift.py"), "--from", f.name, *extra],
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=60)
        finally:
            os.unlink(f.name)

    def test_at_the_pin_it_passes(self):
        self.assertEqual(self.run_script("--pins-scale", "1.0").returncode, 0)

    def test_a_slower_machine_fails_naming_the_figure(self):
        r = self.run_script("--pins-scale", "0.5")
        self.assertEqual(r.returncode, 1)
        self.assertIn("DRIFT UP", r.stdout)
        self.assertIn("MEASURED_RX_LIGHT_HASH_NOJIT_US", r.stdout)

    def test_a_faster_machine_fails_and_does_not_re_pin(self):
        r = self.run_script("--pins-scale", "2.0")
        self.assertEqual(r.returncode, 1)
        self.assertIn("DRIFT DOWN", r.stdout)

    def test_bad_arguments_exit_2(self):
        self.assertEqual(subprocess.run([sys.executable, os.path.join(HERE, "time_budget_drift.py"), "--from"], stdout=subprocess.PIPE, text=True).returncode, 2)
        self.assertEqual(self.run_script("--pins-scale").returncode, 2)
        self.assertEqual(self.run_script(text="RX flags=x\n").returncode, 2)

    def test_the_pin_regex_finds_all_four_constants_in_the_real_source(self):
        p = D.pins()
        self.assertEqual(set(p), {n for _, _, n in D.FIGURES})
        self.assertTrue(all(v > 0 for v in p.values()))


if __name__ == "__main__":
    unittest.main()
