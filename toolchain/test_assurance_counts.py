#!/usr/bin/env python3
"""Story 24.7c (DW-1887): the assurance job counts every circuit mutation suite that circuits/plonk/check.sh --all runs.

    python3 toolchain/test_assurance_counts.py      stdlib only; bash and grep for the step's own `show` function

The count in .github/workflows/ci.yml is compared with check.sh, and the step's `show` function is cut out of ci.yml and RUN on made-up
logs, so a change of either file that lets a skipped or unfinished suite pass fails here.
"""
import pathlib
import re
import subprocess
import tempfile
import textwrap
import unittest

ROOT = pathlib.Path(__file__).resolve().parent.parent
CI = (ROOT / ".github" / "workflows" / "ci.yml").read_text()
CHECK = (ROOT / "circuits" / "plonk" / "check.sh").read_text()
SUMMARY = "80 of 83 mutants killed; 3 expected survivor(s)\n"


def suites_of_check_sh():
    """The mutation suites of check.sh's --all branch."""
    branch = re.search(r'^if \[ "\$\{1:-\}" = "--all" \]; then\n(.*?)^fi$', CHECK, re.M | re.S)
    assert branch, "check.sh has no --all branch"
    return re.findall(r"python3 (mutants\w*\.py)", branch.group(1))


def count_line():
    """(label, regex, wanted) of the step's circuit count."""
    found = re.findall(r'^\s*show "(circuits/plonk[^"]*)" "\$d/circuit\.log" \'([^\']*)\' (\d+)\s*$', CI, re.M)
    assert len(found) == 1, f"ci.yml should count the circuit log exactly once, found {len(found)}"
    return found[0][0], found[0][1], int(found[0][2])


def show_function():
    found = re.search(r"^( *)show\(\) \{.*?^\1\}\n", CI, re.M | re.S)
    assert found, "ci.yml has no show() function"
    return textwrap.dedent(found.group(0))


def run_show(lines):
    label, regex, want = count_line()
    with tempfile.TemporaryDirectory() as d:
        log = pathlib.Path(d) / "circuit.log"
        log.write_text("== mutation suite\n" + SUMMARY * lines)
        script = f'bad=0\n{show_function()}show "{label}" "{log}" \'{regex}\' {want}\nexit $bad\n'
        return subprocess.run(["bash", "-c", script], capture_output=True, text=True, timeout=60), label


class AssuranceCounts(unittest.TestCase):
    def test_the_count_is_the_number_of_suites_check_sh_runs(self):
        suites = suites_of_check_sh()
        self.assertEqual(suites, ["mutants_v2.py", "mutants2_v2.py"])
        self.assertEqual(count_line()[2], len(suites))

    def test_the_summary_line_the_count_greps_is_the_runners(self):
        self.assertIn("mutants killed; {sum(", (ROOT / "circuits" / "plonk" / "mutants.py").read_text())
        self.assertRegex(SUMMARY, count_line()[1])

    def test_two_summary_lines_pass(self):
        p, label = run_show(2)
        self.assertEqual(p.returncode, 0, p.stdout + p.stderr)
        self.assertEqual(p.stdout.count(label + ":"), 2)

    def test_one_or_no_summary_lines_fail_by_name(self):
        for have in (1, 0):
            with self.subTest(have=have):
                p, label = run_show(have)
                self.assertEqual(p.returncode, 1, p.stdout + p.stderr)
                self.assertIn(f"{label}: {have} of 2 SUMMARY LINE(S)", p.stdout)


if __name__ == "__main__":
    unittest.main()
