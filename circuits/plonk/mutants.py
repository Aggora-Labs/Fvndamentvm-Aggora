#!/usr/bin/env python3
"""The mutation RUNNER of the PLONK payment circuits (Story 14.4; since Story 24.7a it holds no mutants of its own).

    python3 circuits/plonk/mutants_v2.py [name-substring]     # the one-input circuit's suite (`payment`)
    python3 circuits/plonk/mutants2_v2.py [name-substring]    # the two-input circuit's suite (`payment2`)

Each suite fills `M` (name, file, edits) and the verdict tables below, then calls `main()`. The runner copies the module to a scratch directory,
breaks it one way at a time (deletes an assertion or a range check, drops a term from the conservation equation, weakens a bound, gives a hash
the wrong tag, changes a round of the permutation, ...), runs the package's tests, and requires them to FAIL. A mutant the tests do not notice is a
constraint with no test behind it, and the run exits non-zero unless it is listed in EXPECTED_SURVIVORS with the reason.

Passing this is evidence that the TESTS are sensitive to each listed change. It says nothing about changes not listed, and nothing about
soundness (I-9): it is an aid to Heiko's and Jawad's review, not a substitute. `[CANDIDATE]`.

Story 24.7a removed the suites of the replaced circuits (the old one-input suite of this file, mutants2.py); the runner is what is left, as the
two suites import it (`import mutants as base`) and test_mutants_runner.py tests it.
"""
import concurrent.futures
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile

HERE = pathlib.Path(__file__).resolve().parent
ROOT = HERE.parent.parent
GO = os.environ.get("GO") or shutil.which("go") or str(pathlib.Path.home() / "toolchains/go/bin/go")

M = []


def m(name, file, *edits):
    M.append((name, file, list(edits)))


def drop(text):
    """Delete the statement `text` (once)."""
    return ("lit", text, "")


def rdrop(pattern):
    """Delete whatever the regular expression matches (exactly once)."""
    return ("re", pattern, "")


KILLED_BY = {}         # mutant -> the test that must be among the red ones
EXPECTED_SURVIVORS = {}  # mutant -> why no test can notice it (everything else must be killed)

PKG = "payment"  # the package whose tests must go red (a suite sets it: mutants_v2.py payment, mutants2_v2.py payment2)

# Set by mutants_v2.py and mutants2_v2.py (Story 17.26a), empty here:
ONLY = {}              # mutant -> the ONLY top-level tests that may go red (a mutant that must die on its attack case and nowhere else)
EXACT = {}             # mutant -> the subtests that must be its WHOLE red set, no fewer and no more (Story 24.7c); needs a KILLED_BY entry
TEST_TIMEOUT = 900     # seconds for one package's tests; go test's own limit is 10 minutes
NOT_A_KILL = None      # a regular expression of output that shows a mutant died for the wrong reason (the circuit did not compile, a panic)
SETUP_MAY_FAIL = set()  # mutants whose point is that the circuit is refused
ENV = {}               # mutant -> extra environment of its test run (Story 18.20: the completeness test's generator, for its census mutant alone)
# Never inherited from the caller's shell: only a mutant that names them in ENV gets them, so a long generated run (or the full freedom search)
# is never every mutant's, and a mutant's refused witnesses never land in a real record directory (Story 18.20's tests read these).
PER_MUTANT_ENV = ("AGC_GEN_BIN", "AGC_COMPLETENESS_EDGES_ONLY", "AGC_GEN_SEED", "AGC_RECORD_DIR", "AGC_FREEDOM_FULL")
# Set by mutants_v2.py and mutants2_v2.py (Story 18.20 review P7), empty here: the STRUCTURAL detectors, top-level tests that read the
# sources' shape (the census of assertions, the census of hints) and refuse no witness. A structural detector alone is not a kill: a mutant
# with no named killer (not in KILLED_BY) that only they notice is reported as a problem, never counted as killed (see run_one).
STRUCTURAL = set()


def tests_re(names):
    """A `go test -run`/`-skip` pattern for exactly these top-level tests (their names are plain identifiers)."""
    return "^(" + "|".join(sorted(re.escape(n) for n in names)) + ")$"


def run_tests(work, failfast=False, extra_env=None, skip=None, run=None):
    """skip / run: top-level test names to leave out / to run alone (go test -skip / -run)."""
    env = dict(os.environ, GOFLAGS="-mod=vendor", GOPROXY="off", GOTOOLCHAIN="local", PATH=str(pathlib.Path(GO).parent) + os.pathsep + os.environ["PATH"])
    for name in PER_MUTANT_ENV:
        env.pop(name, None)
    env.update(extra_env or {})
    select = (["-skip", tests_re(skip)] if skip else []) + (["-run", tests_re(run)] if run else [])
    try:
        p = subprocess.run([GO, "test", "-trimpath", "-count=1"] + (["-failfast"] if failfast else []) + select + ["./" + PKG], cwd=work, capture_output=True, text=True, timeout=TEST_TIMEOUT, env=env)
    except subprocess.TimeoutExpired:
        return "timeout", ""
    out = p.stdout + p.stderr
    if p.returncode == 0:
        return "pass", out
    # go test's own limit (10 minutes by default, below the 900 s above) prints a FAIL line too: no test noticed the mutant, so it is not a kill.
    if "panic: test timed out" in out:
        return "timeout", out
    # a test binary the system killed (out of memory) prints a FAIL line too: the same, no test noticed anything.
    if re.search(r"^signal: killed", out, re.M):
        return "infrastructure failure", out
    # A kill needs positive evidence: a test that FAILED. A build error is a broken mutant, not a kill; anything else is the machine.
    if re.search(r"^--- FAIL|^FAIL\s+agc\.local/plonk/" + PKG + r"\s", out, re.M) and "[build failed]" not in out and "[setup failed]" not in out:
        return "fail", out
    if "[build failed]" in out or "[setup failed]" in out or re.search(r"\.go:\d+:\d+:", out):
        return "does not compile", out
    return "infrastructure failure", out


def prepare(dest, file=None, edits=()):
    """A scratch tree with the layout the tests expect: circuits/plonk/{go.mod,go.sum,vendor,payment,testdata}, poseidon2/src/constants.rs and reference/phase1-math/k_table.bin(.sha256)."""
    plonk = dest / "circuits" / "plonk"
    plonk.mkdir(parents=True)
    for f in ("go.mod", "go.sum"):
        shutil.copy(HERE / f, plonk / f)
    # Story 24.7a P7b: the nullifier known-answer test reads ../REGISTRY.md, so the scratch tree carries it too
    shutil.copy(HERE / "REGISTRY.md", plonk / "REGISTRY.md")
    os.symlink(HERE / "vendor", plonk / "vendor")
    for d in ("payment", "payment2"):
        shutil.copytree(HERE / d, plonk / d)
    shutil.copytree(HERE / "testdata", plonk / "testdata")
    # the packages payment's tests walk (static checks) must exist at the same place, so copy the rest of the module's Go sources too
    for d in ("srs", "keys", "cmd"):
        shutil.copytree(HERE / d, plonk / d)
    (dest / "poseidon2" / "src").mkdir(parents=True)
    shutil.copy(ROOT / "poseidon2" / "src" / "constants.rs", dest / "poseidon2" / "src" / "constants.rs")
    # Story 17.26: the lookup's tests read the frozen table and its pin; without them every mutant would "die" for the wrong reason
    (dest / "reference" / "phase1-math").mkdir(parents=True)
    for f in ("k_table.bin", "k_table.bin.sha256"):
        shutil.copy(ROOT / "reference" / "phase1-math" / f, dest / "reference" / "phase1-math" / f)
    if file is None:
        return
    default = file if "/" in file else "payment/" + file
    texts = {}
    for edit in edits:
        kind, a, b = edit[:3]
        rel = default
        if len(edit) == 4:
            rel = edit[3] if "/" in edit[3] else "payment/" + edit[3]
        path = plonk / rel
        text = texts[rel] if rel in texts else path.read_text()
        if kind == "re":
            text, n = re.subn(a, lambda _m: b, text, flags=re.S)
            if n != 1:
                sys.exit(f"mutant on {rel}: expected the pattern to match exactly once, matched {n} times:\n{a}")
        else:
            if text.count(a) != 1:
                sys.exit(f"mutant on {rel}: expected exactly one occurrence of\n{a!r}\nfound {text.count(a)}")
            text = text.replace(a, b)
        texts[rel] = text
    for rel, text in texts.items():
        (plonk / rel).write_text(text)


def run_one(item):
    name, file, edits = item
    with tempfile.TemporaryDirectory(prefix="agc-plonk-mutant-") as d:
        prepare(pathlib.Path(d), file, edits)
        # One failing test is a kill, so stop there: a mutant that refuses the honest case can hang a later test past go test's limit (DW-1885). A mutant with a
        # named test (KILLED_BY) runs the whole package, since the verdict asks which tests went red. A survivor runs the whole package either way.
        work, named = pathlib.Path(d) / "circuits" / "plonk", name in KILLED_BY or name in EXACT
        if named or not STRUCTURAL:
            status, out = run_tests(work, failfast=not named, extra_env=ENV.get(name))
        else:
            # Story 18.20 review P7: a structural detector alone is not a kill. Under -failfast go test starts no test after the first red one, so
            # the red set of a failfast run is a prefix of the package's order (files alphabetically, tests in source order) and cannot tell
            # "red only in the census" from "red in the census, and a witness test after it would have been red too". Dropping -failfast instead
            # would give up DW-1885's guard (a mutant that refuses the honest case can hang a later test). So the run is split: first every test
            # BUT the structural detectors, still failfast; any red there is a witness test's, a kill. Only if that run is green are the
            # structural detectors run alone (they read the sources and compile, nothing that can hang on a witness): red there means the
            # mutant is noticed by them and by nothing else, status "structural", a problem in main(). Green there is a survivor as before.
            status, out = run_tests(work, failfast=True, extra_env=ENV.get(name), skip=STRUCTURAL)
            if status == "pass":
                status2, out2 = run_tests(work, extra_env=ENV.get(name), run=STRUCTURAL)
                if status2 == "fail":
                    status, out = "structural", out2
                elif status2 != "pass":
                    status, out = status2, out2
    return name, status, out


def main():
    only = sys.argv[1] if len(sys.argv) > 1 else None
    items = [i for i in M if not only or only in i[0]]
    if not items:
        sys.exit(f"no mutant name contains {only!r}: nothing was run")
    # a binary a mutant's run needs and does not find would make its test fail for the wrong reason, which would read as a kill
    missing = [f"{i[0]}: {k}={v}" for i in items for k, v in ENV.get(i[0], {}).items() if k.endswith("_BIN") and not os.path.isfile(v)]
    if missing:
        sys.exit("a mutant's run needs a binary that is not built (circuits/plonk/vectors: cargo build --release --locked):\n" + "\n".join(missing))
    with tempfile.TemporaryDirectory(prefix="agc-plonk-base-") as d:
        prepare(pathlib.Path(d))
        status, out = run_tests(pathlib.Path(d) / "circuits" / "plonk")
    if status != "pass":
        sys.exit("the unmutated circuit's tests do not pass, so there is nothing to measure:\n" + out[-2500:])
    unnamed = sorted(set(EXACT) - set(KILLED_BY))
    if unnamed:
        sys.exit(f"a mutant with an exact red set names no killing test (KILLED_BY): {unnamed}")
    print(f"baseline: the unmutated {PKG} package's tests pass; running {len(items)} mutants")
    results = []
    with concurrent.futures.ThreadPoolExecutor(max_workers=3) as ex:
        for name, status, out in ex.map(run_one, items):
            print(f"  {'killed' if status == 'fail' else status.upper():<18} {name}", flush=True)
            results.append((name, status, out))
    bad = []
    for name, status, out in results:
        if status == "fail" and name in KILLED_BY:
            red = sorted(set(re.findall(r"^\s*--- FAIL: (\S+)", out, re.M)))  # a subtest is Test/case
            tops = sorted({r.split("/")[0] for r in red})
            print(f"  {name}: red in {', '.join(tops)}")
            if KILLED_BY[name] not in red:
                bad.append(f"{name}: killed, but not by {KILLED_BY[name]}, the test that should kill it")
            if name in ONLY and not set(tops) <= ONLY[name]:
                bad.append(f"{name}: must be red in {sorted(ONLY[name])} alone, but is also red in {sorted(set(tops) - ONLY[name])}")
        if status == "fail" and name in EXACT:
            red = set(re.findall(r"^\s*--- FAIL: (\S+)", out, re.M))
            leaves = {r for r in red if not any(o.startswith(r + "/") for o in red)}  # a parent is red only because its child is
            if leaves != EXACT[name]:
                bad.append(f"{name}: its red set must be exactly {sorted(EXACT[name])}; "
                           f"green though it should be red: {sorted(EXACT[name] - leaves)}; red though it should be green: {sorted(leaves - EXACT[name])}")
        if status == "fail" and NOT_A_KILL and name not in SETUP_MAY_FAIL and re.search(NOT_A_KILL, out, re.M):
            bad.append(f"{name}: 'killed' only because the circuit did not compile or a test panicked (fix the mutant):\n{out[-800:]}")
        if status == "structural":
            red = sorted({r.split("/")[0] for r in re.findall(r"^\s*--- FAIL: (\S+)", out, re.M)})
            bad.append(f"{name}: killed only by a structural detector ({', '.join(red)}): every witness test stays green, so the change is not "
                       f"shown to let a bad payment through or refuse a good one (add a refuse case that kills it, or settle it by a pair mutant)")
        elif status == "does not compile":
            bad.append(f"{name}: the mutant does not compile (fix the mutant):\n{out[-800:]}")
        elif status in ("timeout", "infrastructure failure"):
            bad.append(f"{name}: {status}, so it was neither killed nor shown to survive (run it again):\n{out[-800:]}")
        elif status == "pass" and name not in EXPECTED_SURVIVORS:
            bad.append(f"{name}: SURVIVED. No test notices this change, so a constraint or check has no test behind it.")
        elif status != "pass" and name in EXPECTED_SURVIVORS:
            bad.append(f"{name}: was expected to survive ({EXPECTED_SURVIVORS[name]}) but was killed")
    killed = sum(1 for _, s, _ in results if s == "fail")
    print(f"\n{killed} of {len(results)} mutants killed; {sum(1 for n, s, _ in results if s == 'pass' and n in EXPECTED_SURVIVORS)} expected survivor(s)")
    if bad:
        print("\nPROBLEMS:")
        print("\n".join(bad))
        sys.exit(1)
    print("every listed change is noticed by the tests")


if __name__ == "__main__":
    main()
