"""Story 22.29: the check of the privacy statement's figures, with its negative controls.

    python3 -m unittest testnet/scripts/test_check_privacy_figures.py
"""
import re
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import check_privacy_figures as c  # noqa: E402

DOC = (c.ROOT / "docs" / "design.md").read_text(encoding="utf-8")


def statement(body):
    return "%s\n\n%s\n\n%s\n" % (c.START, body, c.END)


class Figures(unittest.TestCase):
    def mutated(self, old, new):
        """A copy of the real document with one figure of the statement changed."""
        sec = c.section(DOC)
        self.assertIn(old, sec)
        return DOC.replace(sec, sec.replace(old, new, 1))

    def test_story_22_29_every_figure_of_the_statement_is_in_its_source(self):
        count, errors = c.check(DOC)
        self.assertEqual(errors, [])
        self.assertGreater(count, 500)

    def test_story_22_29_the_launch_table_keeps_every_volume_and_profile(self):
        # the check reads only what is there, so a dropped row would pass it
        rows = re.findall(r"^\| (\d+) \| (`random`|`people`|`people`, no sweeps) \|", c.section(DOC), re.M)
        profiles = ("`random`", "`people`", "`people`, no sweeps")
        self.assertEqual(rows, [(v, p) for v in ("1", "5", "10", "25", "100") for p in profiles])

    def test_story_22_29_a_mutated_figure_fails(self):
        for old, new in (
            ("97.5 % (351 of 360)", "87.5 % (351 of 360)"),
            ("(351 of 360)", "(352 of 360)"),
            ("42.5 % [40.6, 44.4]", "42.5 % [40.6, 44.9]"),
            ("coinbase 91 and 0 of 120", "coinbase 19 and 0 of 120"),
            ("| 6.8 % [5.9, 7.9] of 2500 |", "| 6.3 % [5.9, 7.9] of 2500 |"),
        ):
            with self.subTest(new=new):
                self.assertNotEqual(c.check(self.mutated(old, new))[1], [])

    def assertFinding(self, text, root, expected):
        errors = c.check(text, root)[1]
        self.assertTrue(any(expected in e for e in errors), "%r not in %r" % (expected, errors))

    def test_story_22_29_a_figure_with_no_source_fails(self):
        with tempfile.TemporaryDirectory() as d:
            Path(d, "bench").mkdir()
            Path(d, "bench", "f.md").write_text("97 here\n", encoding="utf-8")
            for body, expected in (
                ("A peer finds 97 % of them.", "a figure with no source"),
                ("A peer found 351 of 360.", "a figure with no source"),
                ("**Measured.** 97 % of them.", "has no source tag"),
                ("**Measured.** nothing here [source: bench/f.md:1]", "has no figure"),
                ("97 [source: bench/f.md:1]", "belongs to no measured passage"),
            ):
                with self.subTest(body=body):
                    self.assertFinding(statement(body), d, expected)

    def test_story_22_29_the_tag_binds_the_file_and_the_line(self):
        with tempfile.TemporaryDirectory() as d:
            Path(d, "bench").mkdir()
            Path(d, "bench", "f.md").write_text("| 7 | 12.5 % [10.0, 15.0] |\n| 8 | 40 |\n", encoding="utf-8")
            Path(d, "f.md").write_text("| 7 | 12.5 % [10.0, 15.0] |\n", encoding="utf-8")
            good = "**Measured.** 12.5 % [10.0, 15.0] at 7 [source: bench/f.md:1]"
            self.assertEqual(c.check(statement(good), d), (4, []))
            for bad, expected in (
                (good.replace("f.md:1", "f.md:2"), "is not on the cited lines"),
                (good.replace("f.md:1", "f.md:9"), "no line 9"),
                (good.replace("f.md:1", "g.md:1"), "no such source file"),
                (good.replace("f.md:1", "f.md"), "has no source tag"),
                (good.replace("bench/f.md", "f.md"), "not a result file"),
                (good.replace("bench/f.md", "bench/../f.md"), "not a result file"),
                (good.replace("[10.0, 15.0]", "[15.0, 10.0]"), "is not on one cited line"),
                (good.replace("12.5 %", "12.5"), "is not on the cited lines"),
            ):
                with self.subTest(bad=bad):
                    self.assertFinding(statement(bad), d, expected)

    def test_story_22_29_a_missing_heading_is_a_finding(self):
        self.assertFinding("no statement here", c.ROOT, "headings are not found")


if __name__ == "__main__":
    unittest.main()
