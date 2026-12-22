"""Story 24.7c: the mutation runner's own verdicts (DW-1885: a hang never reads as a kill), the exact-red-set rule, and that the wire
tables' check notices what it is there to notice.

    python3 -m unittest discover -s circuits/plonk -p 'test_mutants_runner.py' -q      stdlib only; no Go: a FAKE `go` through GO

Everything the runner prints is captured: a made-up "N of M mutants killed" line must never reach the log the assurance job counts.
"""
import contextlib
import io
import os
import pathlib
import shutil
import json
import stat
import sys
import tempfile
import unittest
from unittest import mock

import mutants as base
import mutants2_v2
import mutants_v2

# The fake `go`. The unmutated tree passes. A mutant leaves a line `// fake-go: <behaviour>` in payment/circuit.go, which says what the
# "test run" of that scratch tree does.
FAKE_GO = '''#!{python}
import os, pathlib, re, sys, time
text = pathlib.Path("payment/circuit.go").read_text()
behaviour = text.split("// fake-go: ")[1].split()[0] if "// fake-go: " in text else "pass"
package = "agc.local/plonk/payment"
if behaviour == "needs-gen":  # Story 18.20: red only when the run has the generator (as the completeness test, which skips without it)
    behaviour = "red" if os.environ.get("AGC_GEN_BIN") else "pass"
if behaviour.startswith("tests="):  # Story 18.20 P7: these top-level tests are red, as far as the run's -skip and -run let them run
    args = sys.argv[1:]
    def arg(flag):
        return args[args.index(flag) + 1] if flag in args else None
    skip, run = arg("-skip"), arg("-run")
    red = [t for t in behaviour[len("tests="):].split(",") if not (skip and re.match(skip, t)) and (not run or re.match(run, t))]
    if not red:
        print("ok  \\t" + package + "\\t0.1s")
        sys.exit(0)
    print("\\n".join("--- FAIL: " + t + " (0.0s)" for t in red) + "\\nFAIL\\t" + package + "\\t0.1s")
    sys.exit(1)
if behaviour == "pass":
    print("ok  \\t" + package + "\\t0.1s")
    sys.exit(0)
if behaviour == "go-test-timeout":
    print("panic: test timed out after 10m0s\\nFAIL\\t" + package + "\\t600.0s")
elif behaviour == "hang":
    time.sleep(30)
elif behaviour == "oom":
    print("signal: killed\\nFAIL\\t" + package + "\\t9.0s")
elif behaviour == "build":
    print("# " + package + "\\n./circuit.go:1:1: syntax error\\nFAIL\\t" + package + " [build failed]")
elif behaviour == "red":
    print("--- FAIL: TestX (0.0s)\\n    --- FAIL: TestX/wanted (0.0s)\\nFAIL\\t" + package + "\\t0.1s")
elif behaviour == "red-and-more":
    print("--- FAIL: TestX (0.0s)\\n    --- FAIL: TestX/wanted (0.0s)\\n--- FAIL: TestHonest (0.0s)\\nFAIL\\t" + package + "\\t0.1s")
elif behaviour == "red-elsewhere":
    print("--- FAIL: TestX (0.0s)\\n    --- FAIL: TestX/other (0.0s)\\nFAIL\\t" + package + "\\t0.1s")
sys.exit(1)
'''


def mutant(name, behaviour):
    return (name, "circuit.go", [("lit", "package payment\n", f"package payment\n\n// fake-go: {behaviour}\n")])


class Runner(unittest.TestCase):
    STATE = ("M", "KILLED_BY", "ONLY", "EXACT", "EXPECTED_SURVIVORS", "SETUP_MAY_FAIL", "ENV", "STRUCTURAL")

    def setUp(self):
        saved = {n: getattr(base, n).copy() for n in self.STATE}
        scalars = {n: getattr(base, n) for n in ("GO", "PKG", "TEST_TIMEOUT", "NOT_A_KILL")}
        argv = sys.argv[:]

        def restore():
            for name, value in saved.items():
                getattr(base, name).clear()
                (getattr(base, name).extend if isinstance(value, list) else getattr(base, name).update)(value)
            for name, value in scalars.items():
                setattr(base, name, value)
            sys.argv[:] = argv

        self.addCleanup(restore)
        for name in self.STATE:
            getattr(base, name).clear()
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        go = pathlib.Path(d.name) / "go"
        go.write_text(FAKE_GO.format(python=sys.executable))
        go.chmod(go.stat().st_mode | stat.S_IXUSR)
        base.GO, base.PKG, base.NOT_A_KILL = str(go), "payment", None
        base.TEST_TIMEOUT = 20
        sys.argv[:] = ["mutants.py"]

    def status_of(self, behaviour):
        with tempfile.TemporaryDirectory() as d:
            base.prepare(pathlib.Path(d), "circuit.go", mutant("x", behaviour)[2])
            return base.run_tests(pathlib.Path(d) / "circuits" / "plonk")[0]

    def run_main(self, *mutants, exact=None):
        """(exit code, what was printed). 0 when main returns."""
        base.M[:] = list(mutants)
        if exact:
            for name, red in exact.items():
                base.EXACT[name] = red
                base.KILLED_BY[name] = "TestX/wanted"
        out = io.StringIO()
        code = 0
        with contextlib.redirect_stdout(out):
            try:
                base.main()
            except SystemExit as e:
                code = e.code
        return code, out.getvalue()

    def test_nothing_but_a_failed_test_is_a_fail(self):
        self.assertEqual(self.status_of("pass"), "pass")
        self.assertEqual(self.status_of("red"), "fail")
        self.assertEqual(self.status_of("go-test-timeout"), "timeout")
        self.assertEqual(self.status_of("oom"), "infrastructure failure")
        self.assertEqual(self.status_of("build"), "does not compile")

    def test_a_run_that_outlives_the_runners_own_limit_is_a_timeout(self):
        base.TEST_TIMEOUT = 1
        self.assertEqual(self.status_of("hang"), "timeout")

    def test_a_mutant_that_times_out_is_a_problem_and_never_a_kill(self):
        for behaviour, word in (("go-test-timeout", "timeout"), ("oom", "infrastructure failure"), ("build", "does not compile")):
            with self.subTest(behaviour=behaviour):
                code, out = self.run_main(mutant("it hangs", behaviour))
                self.assertEqual(code, 1, out)
                self.assertIn("0 of 1 mutants killed", out)
                self.assertIn("PROBLEMS:", out)
                self.assertIn(f"it hangs: {'the mutant does not compile' if behaviour == 'build' else word}", out)
                self.assertNotRegex(out, r"(?m)^  killed ")

    def test_a_subprocess_timeout_is_a_problem(self):
        base.TEST_TIMEOUT = 3
        code, out = self.run_main(mutant("it hangs", "hang"))
        self.assertEqual(code, 1, out)
        self.assertIn("it hangs: timeout", out)

    def test_a_failed_test_is_a_kill(self):
        code, out = self.run_main(mutant("noticed", "red"))
        self.assertEqual(code, 0, out)
        self.assertIn("1 of 1 mutants killed", out)

    def test_the_exact_red_set_is_exact(self):
        wanted = {"TestX/wanted"}
        code, out = self.run_main(mutant("attack", "red"), exact={"attack": wanted})
        self.assertEqual(code, 0, out)
        # one case too many (an honest test red too): a problem, though the mutant was killed by its case
        code, out = self.run_main(mutant("attack", "red-and-more"), exact={"attack": wanted})
        self.assertEqual(code, 1, out)
        self.assertIn("red though it should be green: ['TestHonest']", out)
        # one case too few
        code, out = self.run_main(mutant("attack", "red"), exact={"attack": wanted | {"TestX/also"}})
        self.assertEqual(code, 1, out)
        self.assertIn("green though it should be red: ['TestX/also']", out)
        # killed by another case altogether
        code, out = self.run_main(mutant("attack", "red-elsewhere"), exact={"attack": wanted})
        self.assertEqual(code, 1, out)
        self.assertIn("green though it should be red: ['TestX/wanted']", out)

    def test_an_exact_set_without_its_killing_test_is_refused(self):
        base.M[:] = [mutant("attack", "red")]
        base.EXACT["attack"] = {"TestX/wanted"}
        with contextlib.redirect_stdout(io.StringIO()), self.assertRaises(SystemExit) as caught:
            base.main()
        self.assertIn("names no killing test", str(caught.exception.code))

    def test_a_mutants_environment_reaches_its_run_alone(self):
        """Story 18.20: ENV gives one mutant's run the generator; an AGC_GEN_BIN of the caller's shell reaches no run."""
        with mock.patch.dict(os.environ, {"AGC_GEN_BIN": sys.executable}):
            code, out = self.run_main(mutant("inherits nothing", "needs-gen"))
        self.assertEqual(code, 1, out)
        self.assertIn("inherits nothing: SURVIVED", out)
        base.ENV["given the generator"] = {"AGC_GEN_BIN": sys.executable, "AGC_COMPLETENESS_EDGES_ONLY": "1"}
        code, out = self.run_main(mutant("given the generator", "needs-gen"))
        self.assertEqual(code, 0, out)
        self.assertIn("1 of 1 mutants killed", out)

    def test_a_structural_detector_alone_is_not_a_kill(self):
        """Story 18.20 review P7: a mutant with no named killer that only the censuses notice is a problem; one a witness test notices too is
        a kill; a mutant the census kills BY NAME (a settled survivor, a census mutant) is judged as before."""
        census, hints = mutants_v2.CENSUS_TEST, mutants_v2.HINT_CENSUS
        base.STRUCTURAL.update({census, hints})
        # red in the two structural detectors and nowhere else
        code, out = self.run_main(mutant("structural only", f"tests={census},{hints}"))
        self.assertEqual(code, 1, out)
        self.assertIn("0 of 1 mutants killed", out)
        self.assertIn(f"structural only: killed only by a structural detector ({census}, {hints})", out)
        self.assertNotRegex(out, r"(?m)^  killed ")
        # the same, and a witness test after them (failfast cannot hide it: the structural detectors are left out of the first run)
        code, out = self.run_main(mutant("witnessed", f"tests={census},TestStory1726aByteRange"))
        self.assertEqual(code, 0, out)
        self.assertIn("1 of 1 mutants killed", out)
        # an expected survivor the census alone notices: still the structural problem, said once
        base.EXPECTED_SURVIVORS["survivor"] = "a reason"
        code, out = self.run_main(mutant("survivor", f"tests={census}"))
        self.assertEqual(code, 1, out)
        self.assertIn("survivor: killed only by a structural detector", out)
        self.assertNotIn("was expected to survive", out)
        base.EXPECTED_SURVIVORS.clear()
        # killed by the census by name (KILLED_BY): unaffected, a kill, and no structural problem
        base.KILLED_BY["settled"] = census
        code, out = self.run_main(mutant("settled", f"tests={census}"))
        self.assertEqual(code, 0, out)
        self.assertIn("1 of 1 mutants killed", out)
        self.assertNotIn("structural detector", out)
        # with no structural detector declared (the runner's own default) the census is an ordinary red test, as before Story 18.20
        base.STRUCTURAL.clear()
        code, out = self.run_main(mutant("structural only", f"tests={census}"))
        self.assertEqual(code, 0, out)

    def test_the_suites_declare_the_two_censuses_structural(self):
        for build in (mutants_v2.build, mutants2_v2.build):
            with self.subTest(build=build.__module__):
                build()
                self.assertEqual(base.STRUCTURAL, {mutants_v2.CENSUS_TEST, mutants_v2.HINT_CENSUS})
                # no m() mutant (no named killer) is left to a census: the ones it kills alone are the settled survivors, killed by name
                for name in set(mutants_v2.PAIRED) | set(mutants_v2.NOT_SEPARABLE):
                    self.assertIn(base.KILLED_BY.get(name), {mutants_v2.CENSUS_TEST, None}, name)
                    self.assertTrue(name in base.KILLED_BY or name in base.EXPECTED_SURVIVORS, name)

    def test_a_mutant_whose_binary_is_not_built_is_refused_before_any_run(self):
        base.ENV["given the generator"] = {"AGC_GEN_BIN": "/nonexistent/agc-plonk-vectors"}
        code, out = self.run_main(mutant("given the generator", "needs-gen"))
        self.assertIn("not built", str(code))
        self.assertNotIn("baseline", out)


class WireTables(unittest.TestCase):
    """The check of mutants_v2.py's table fails on what it is there to catch (the unchanged sources pass: the control)."""

    def setUp(self):
        saved = {n: getattr(base, n).copy() for n in Runner.STATE}
        scalars = {n: getattr(base, n) for n in ("PKG", "NOT_A_KILL")}

        def restore():
            for name, value in saved.items():
                getattr(base, name).clear()
                (getattr(base, name).extend if isinstance(value, list) else getattr(base, name).update)(value)
            for name, value in scalars.items():
                setattr(base, name, value)

        self.addCleanup(restore)

    def names(self, pkg):
        (mutants_v2.build if pkg == "payment" else mutants2_v2.build)()
        return {name for name, _, _ in base.M}

    def copy_of_sources(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        root = pathlib.Path(d.name)
        for f in ("payment/circuit.go", "payment/spend.go", "payment2/circuit.go", "payment/klookup.go", "testdata/cases.json", "testdata/cases2.json"):
            (root / f).parent.mkdir(parents=True, exist_ok=True)
            shutil.copy(base.HERE / f, root / f)
        return root

    def edit(self, root, file, old, new):
        text = (root / file).read_text()
        self.assertEqual(text.count(old), 1, old)
        (root / file).write_text(text.replace(old, new))

    def test_both_tables_are_complete_today(self):
        for pkg in ("payment", "payment2"):
            self.assertEqual(mutants_v2.table_problems(pkg, self.names(pkg), self.copy_of_sources()), [])

    def test_a_wire_that_gains_a_use_fails(self):
        for pkg, file, line, added, wire in [
            ("payment", "payment/circuit.go", "pk := HashPK(a, c.Sk)\n", "a.Mul(c.Root, c.Root)", "Root"),
            ("payment", "payment/spend.go", "KLookup(a, in.Age, in.K, in.KPath) // why:k_lookup\n", "a.Mul(in.Path[0], in.Path[0])", "Path"),
            ("payment2", "payment2/circuit.go", "pk := payment.HashPK(a, c.Sk)\n", "a.Mul(c.V0, c.V0)", "V0"),
        ]:
            with self.subTest(pkg=pkg, wire=wire):
                names, root = self.names(pkg), self.copy_of_sources()
                self.edit(root, file, line, f"{line}\t{added}\n")
                self.assertTrue(any(f"the wire {wire} is read at" in p for p in mutants_v2.table_problems(pkg, names, root)))

    def test_a_covered_in_effect_row_that_loses_its_line_fails(self):
        """DW-2135: owedHolds' rem and deficit are listed with the anchors of their two reads."""
        names, root = self.names("payment"), self.copy_of_sources()
        self.assertEqual(set(mutants_v2.COVERED_IN_EFFECT), {"owedHolds.rem", "owedHolds.deficit"})
        self.edit(root, "payment/spend.go", "bits(a, deficit, 65)", "bits(a, deficit, 66)")
        self.assertTrue(any("owedHolds.deficit is listed as covered in effect" in p for p in mutants_v2.table_problems("payment", names, root)))

    def test_a_walk_local_read_a_third_time_fails(self):
        names, root = self.names("payment"), self.copy_of_sources()
        self.edit(root, "payment/spend.go", "cur = hashNode(a, left, right)", "cur = hashNode(a, left, right)\n\t\ta.Mul(left, left)")
        self.assertTrue(any("merkleRoot.left" in p for p in mutants_v2.table_problems("payment", names, root)))

    def test_a_new_circuit_wire_fails(self):
        names, root = self.names("payment"), self.copy_of_sources()
        self.edit(root, "payment/circuit.go", "\tTrailerHash frontend.Variable\n", "\tTrailerHash frontend.Variable\n\tExtra       frontend.Variable\n")
        self.assertTrue(any("the circuit's wire Extra" in p for p in mutants_v2.table_problems("payment", names, root)))

    def test_a_row_that_loses_its_mutant_or_its_case_fails(self):
        for pkg in ("payment", "payment2"):
            with self.subTest(pkg=pkg):
                names, root = self.names(pkg), self.copy_of_sources()
                lost = "attack: epoch free at out1"
                self.assertIn(lost, names)
                self.assertTrue(any(f"no mutant `{lost}`" in p for p in mutants_v2.table_problems(pkg, names - {lost}, root)))
                cases = [c for sites in mutants_v2.wire_table(pkg).values() for s in sites for c in s.cases]
                gone = "freed_epoch_at_out1"
                self.assertIn(gone, cases)
                have = [c for c in cases if c != gone]
                self.assertTrue(any(f"no case `{gone}`" in p for p in mutants_v2.table_problems(pkg, names, root, cases=have)))
                self.assertTrue(any("is in no row" in p for p in mutants_v2.table_problems(pkg, names, root, cases=cases + ["freed_unclaimed"])))

    def test_every_new_attack_has_an_exact_red_set(self):
        for pkg in ("payment", "payment2"):
            self.names(pkg)
            new = {s.mutant for sites in mutants_v2.wire_table(pkg).values() for s in sites if any(c.startswith("freed_") for c in s.cases)}
            self.assertGreaterEqual(len(new), 35)
            self.assertEqual(new - set(base.EXACT), set())
            self.assertEqual(new - set(base.KILLED_BY), set())


class Census(unittest.TestCase):
    """Story 18.20 criterion 1: assertion_sites and census_problems, on a copy of the sources, notice what they are there to notice. Each
    detection is measured against the copy's own problems before the change, so it holds whatever else the census reports today; the
    control (no problem at all) is its own test."""

    PKGS = ("payment", "payment2")

    def setUp(self):
        WireTables.setUp(self)

    def tree(self):
        d = tempfile.TemporaryDirectory()
        self.addCleanup(d.cleanup)
        root = pathlib.Path(d.name)
        for pkg in self.PKGS:
            shutil.copytree(base.HERE / pkg, root / pkg)
        (root / "testdata").mkdir()
        for f in ("assertions.json", "cases.json", "cases2.json"):
            shutil.copy(base.HERE / "testdata" / f, root / "testdata" / f)
        return root

    def problems(self, pkg, root, **kw):
        WireTables.names(self, pkg)
        return mutants_v2.census_problems(pkg, root, **kw)

    def added(self, pkg, root, change, **kw):
        """The problems the change adds to the copy's own."""
        before = set(self.problems(pkg, root))
        change(root)
        return set(self.problems(pkg, root, **kw)) - before

    def edit_source(self, file, old, new):
        def change(root):
            text = (root / file).read_text()
            self.assertEqual(text.count(old), 1, old)
            (root / file).write_text(text.replace(old, new))
        return change

    def edit_table(self, how):
        def change(root):
            table = json.loads((root / mutants_v2.CENSUS).read_text())
            how(table)
            (root / mutants_v2.CENSUS).write_text(json.dumps(table))
        return change

    def test_the_sites_are_the_tagged_lines_29_and_36(self):
        root = self.tree()
        for pkg, n in (("payment", 29), ("payment2", 36)):
            sites = mutants_v2.assertion_sites(pkg, root)
            self.assertEqual(len(sites), n, pkg)
            self.assertTrue(all(s.call for s in sites), pkg)
            self.assertNotIn("payment/circuit.go", {s.file for s in sites} if pkg == "payment2" else set())
        deficit = [s for s in mutants_v2.assertion_sites("payment", root) if "bits(a, deficit, 65)" in s.text]
        self.assertEqual([(s.file, s.tag) for s in deficit], [("payment/spend.go", "k_bound")])
        # the definitions of the helpers are not assertions
        self.assertFalse(any(s.text.lstrip().startswith("func ") for s in mutants_v2.source_lines("payment", root) if s.call))

    def test_today_the_census_is_complete(self):
        root = self.tree()
        for pkg in self.PKGS:
            self.assertEqual(self.problems(pkg, root), [], pkg)

    def test_story_18_20_every_assertion_has_a_why_tag_and_a_removal_mutant(self):
        """The spec's named test (tests.unit_property): the census of the COMMITTED sources and table, not a copy, is complete for both
        circuits: every assertion line has a why tag, every tag a row, every row an existing mutant the suite requires killed by the row's
        own refuse case or named test."""
        for pkg in self.PKGS:
            self.assertEqual(self.problems(pkg, base.HERE), [], pkg)

    def test_a_tag_removed_or_an_untagged_assertion_added_fails(self):
        for pkg, file, old, new in [
            ("payment", "payment/circuit.go", "bits(a, c.Epoch, 32)      // why:range", "bits(a, c.Epoch, 32)"),
            ("payment2", "payment/spend.go", "bits(a, rem[0], 64) // why:range", "bits(a, rem[0], 64)"),
            ("payment", "payment/circuit.go", "pk := HashPK(a, c.Sk)\n", "pk := HashPK(a, c.Sk)\n\ta.AssertIsEqual(c.Fee, c.Fee)\n"),
        ]:
            with self.subTest(pkg=pkg, old=old):
                new_problems = self.added(pkg, self.tree(), self.edit_source(file, old, new))
                self.assertTrue(any("an assertion call without a `// why:` tag" in p for p in new_problems), new_problems)

    def test_a_tag_without_a_row_and_a_row_without_a_line_fail(self):
        for pkg, key in (("payment", "one"), ("payment2", "two")):
            with self.subTest(pkg=pkg):
                def drop_fee(table, key=key):
                    table[key]["rows"] = [r for r in table[key]["rows"] if r["anchor"] != "bits(a, c.Fee, 64)"]
                self.assertTrue(any("has no row" in p for p in self.added(pkg, self.tree(), self.edit_table(drop_fee))))

                def lose_anchor(table, key=key):
                    table[key]["rows"][0]["anchor"] = "a line no source has"
                self.assertTrue(any("a row without a line" in p for p in self.added(pkg, self.tree(), self.edit_table(lose_anchor))))

    def test_a_row_whose_mutant_case_or_test_is_wrong_fails(self):
        for pkg, key in (("payment", "one"), ("payment2", "two")):
            with self.subTest(pkg=pkg):
                root = self.tree()
                rows = json.loads((root / mutants_v2.CENSUS).read_text())[key]["rows"]
                conservation = next(r for r in rows if r["tag"] == "conservation")
                bytes_row = next(r for r in rows if r.get("tests") == ["TestStory1726aByteRange"])
                names = WireTables.names(self, pkg)
                before = set(self.problems(pkg, root))
                cases = {c["name"]: c["expect"] for c in json.loads((root / mutants_v2.VECTORS[pkg]).read_text())["cases"]}
                tests = mutants_v2.test_names(pkg, root)

                def new(**kw):
                    return set(self.problems(pkg, root, **kw)) - before
                self.assertTrue(any("the suite has no mutant" in p for p in new(mutant_names=names - {conservation["mutant"]})))
                self.assertTrue(any("not `refuse`" in p for p in new(cases=dict(cases, value_created="accept"))))
                self.assertTrue(any("has no case `value_created`" in p for p in new(cases={n: e for n, e in cases.items() if n != "value_created"})))
                self.assertTrue(any("tests have no `TestStory1726aByteRange`" in p for p in new(tests=tests - {"TestStory1726aByteRange"})))
                self.assertTrue(any("does not require its mutant" in p for p in new(killed_by=dict(base.KILLED_BY, **{conservation["mutant"]: "TestElsewhere"}))))
                self.assertIn(bytes_row["mutant"], names)

    def test_a_survivor_neither_paired_nor_inseparable_fails(self):
        for pkg in self.PKGS:
            with self.subTest(pkg=pkg):
                root = self.tree()
                before = set(self.problems(pkg, root))
                survivors = dict(base.EXPECTED_SURVIVORS, **{"conservation removed": "a reason is not enough"})
                after = set(mutants_v2.census_problems(pkg, root, survivors=survivors)) - before
                self.assertTrue(any("neither settled by a pair mutant" in p for p in after), after)

    def test_the_pairs_settle_every_survivor_but_the_control_and_the_inseparable_one(self):
        want_paired = {
            "payment": {"range check on K removed", "range check on Owed removed", "k <= 2^65 (the bound weakened)"},
            "payment2": {"range check on KA removed", "range check on KB removed", "range check on OwedA removed", "range check on OwedB removed",
                         "k <= 2^64 removed", "k <= 2^65 (the bound weakened)"},
        }
        for pkg in self.PKGS:
            with self.subTest(pkg=pkg):
                names = WireTables.names(self, pkg)
                self.assertEqual(set(mutants_v2.PAIRED), want_paired[pkg])
                self.assertEqual(set(mutants_v2.NOT_SEPARABLE), set() if pkg == "payment" else {"leaf indices may be equal (distinctness removed)"})
                unexplained = set(base.EXPECTED_SURVIVORS) - set(mutants_v2.PAIRED) - set(mutants_v2.NOT_SEPARABLE)
                self.assertEqual(unexplained, {mutants_v2.NOOP})
                # each settled one removes or weakens a tagged line, so the census of assertions kills it by name (structurally): the
                # control is the only survivor left
                self.assertEqual(set(base.EXPECTED_SURVIVORS), {mutants_v2.NOOP})
                for survivor in set(mutants_v2.PAIRED) | set(mutants_v2.NOT_SEPARABLE):
                    self.assertIn(survivor, names)
                    self.assertEqual(base.KILLED_BY.get(survivor), mutants_v2.CENSUS_TEST, survivor)
                    # and red in the censuses alone: a witness test red under it breaks its argument (review, second pass); D-918 (DW-2061):
                    # the survivors that remove every call of a width (two on each circuit) also red the hint-kind test's vanished-width
                    # subtest, structurally, and EXACT pins those leaves so a witness red elsewhere in that test is still a problem
                    if (pkg, survivor) in mutants_v2.VANISHED_WIDTH:
                        self.assertEqual(base.ONLY.get(survivor), {mutants_v2.CENSUS_TEST, mutants_v2.HINT_CENSUS, mutants_v2.HINT_KINDS}, survivor)
                        self.assertEqual(base.EXACT.get(survivor), mutants_v2.VANISHED_WIDTH[(pkg, survivor)], survivor)
                    else:
                        self.assertEqual(base.ONLY.get(survivor), {mutants_v2.CENSUS_TEST, mutants_v2.HINT_CENSUS}, survivor)
                for survivor, (pair, why) in mutants_v2.PAIRED.items():
                    self.assertIn(pair, names)
                    self.assertIn(pair, base.KILLED_BY, pair)
                    self.assertNotEqual(base.KILLED_BY[pair], mutants_v2.CENSUS_TEST, pair)
                    self.assertTrue(why)

    def test_the_structural_detectors_join_the_exact_and_only_sets(self):
        """A freed-wire mutant brings a hint in (the hint census is red too); one that rewrites a tagged line is red in the census of assertions
        too; the sets the runner checks name both, and a mutant that touches neither gets neither."""
        for pkg in self.PKGS:
            with self.subTest(pkg=pkg):
                WireTables.names(self, pkg)
                commitment = "attack: amount free at commitment"   # edits the commitment line, which carries no tag
                conservation = next(n for n in base.EXACT if n.startswith("attack: fee free at conservation"))
                self.assertIn(mutants_v2.HINT_CENSUS, base.EXACT[commitment])
                self.assertNotIn(mutants_v2.CENSUS_TEST, base.EXACT[commitment])
                self.assertIn(mutants_v2.HINT_CENSUS, base.EXACT[conservation])
                self.assertIn(mutants_v2.CENSUS_TEST, base.EXACT[conservation])
                for name, red in base.EXACT.items():
                    self.assertLessEqual(red - {r for r in red if "/" in r}, base.ONLY.get(name, set()) | {mutants_v2.SHAPE_TEST}, name)
                [noop] = [i for i in base.M if i[0] == mutants_v2.NOOP]
                self.assertFalse(mutants_v2.census_red(pkg, noop[1], noop[2]))
                self.assertFalse(mutants_v2.adds_hint(noop[2]))

    def test_every_census_mutant_names_its_test(self):
        tests = {mutants_v2.CENSUS_TEST, mutants_v2.HINT_CENSUS, mutants_v2.HINT_KINDS, mutants_v2.SWEEP, mutants_v2.JOINT, mutants_v2.NO_CALLER,
                 mutants_v2.COMPLETENESS}
        for pkg in self.PKGS:
            with self.subTest(pkg=pkg):
                names = WireTables.names(self, pkg)
                census = {n for n in names if n.startswith("census: ")}
                self.assertEqual(len(census), 9)
                self.assertEqual({base.KILLED_BY[n] for n in census}, tests)
                [over] = [n for n in census if base.KILLED_BY[n] == mutants_v2.COMPLETENESS]
                self.assertEqual(base.ENV, {over: mutants_v2.COMPLETENESS_ENV})

    def test_the_runner_deletes_a_row_of_the_scratch_copys_table_only(self):
        """The row-deletion mutant edits testdata/assertions.json in the scratch tree as any mutant edits a source; the table stays JSON."""
        for pkg, key in (("payment", "one"), ("payment2", "two")):
            with self.subTest(pkg=pkg):
                WireTables.names(self, pkg)
                [(name, file, edits)] = [i for i in base.M if i[0] == "census: the fee's row deleted from the table"]
                self.assertEqual(file, mutants_v2.CENSUS)
                committed = (base.HERE / mutants_v2.CENSUS).read_text()
                with tempfile.TemporaryDirectory() as d:
                    base.prepare(pathlib.Path(d), file, edits)
                    scratch = json.loads((pathlib.Path(d) / "circuits" / "plonk" / mutants_v2.CENSUS).read_text())
                self.assertEqual((base.HERE / mutants_v2.CENSUS).read_text(), committed)
                original = json.loads(committed)
                self.assertEqual(len(scratch[key]["rows"]), len(original[key]["rows"]) - 1)
                self.assertNotIn("bits(a, c.Fee, 64)", {r["anchor"] for r in scratch[key]["rows"]})
                other = "two" if key == "one" else "one"
                self.assertEqual(scratch[other], original[other])


if __name__ == "__main__":
    os.chdir(pathlib.Path(__file__).resolve().parent)
    unittest.main()
