#!/usr/bin/env python3
"""Story 21.17 (D-835): mutation testing of the wallet's trust code, and the signed expected-survivors list.

    python3 wallet/scripts/wallet_mutants.py --self-test                 # the list's and the count rule's logic on fabricated outcomes (runs no mutant)
    python3 wallet/scripts/wallet_mutants.py --list-modules
    python3 wallet/scripts/wallet_mutants.py [--modules submit,words] [--parallel N] [--record FILE] [--cap-seconds N]   # a real run

It follows `node/scripts/node_mutants.py` (Story 16.34); it lives under `wallet/` because the wallet is its own crate OUTSIDE the node's workspace and this runner is read by
the assurance job alone. A MUTANT is one small change `cargo-mutants` makes to a module; the module's SCOPED tests are then run and must FAIL. One row per mutant:
KILLED (a test failed), SURVIVED (no test failed), TIMEOUT (counted as a survivor), UNVIABLE (did not compile: counted, never a survivor).

THE EIGHT MODULES (the wallet's trust code, then, from Story 22.23, its privacy code). THE FIRST FIVE: `submit` (wallet/src/submit.rs), `evidence` (evidence.rs; evidence/ holds only its tests), `route` (route.rs), `scan_reconcile`
(`reconcile` of scan.rs; the mutants of the rest of scan.rs are out of scope), `words` (the sentences the wallet prints: words.rs).
THE THREE OF STORY 22.23 (D-836, M-5; written in the no-test window, NEVER RUN, their `min` is 1 and their scopes are unmeasured until the owed first run): `send` (note selection and the city draw, send.rs),
`pair_select` (the pair selection of pair_pay.rs), `scan_request` (the scan's request path in grpc.rs). Their guard test is `tests/story_22_23.rs` (an owner and a stranger send the same requests, under 256 seeds of hostile answers).

SCOPING. The wallet's whole suite proves payments through the pinned `agc_prover` and is long. Each module therefore runs only the test targets that exercise it (the `tests`
of MODULES below: `--lib` unit tests plus the named integration-test binaries, no name filter). `tests/hostile_node.rs` (63 tests, 100 s a run at best, most of them waiting on the
wallet's own 20 s deadlines) is OUT of every module's scope: a surviving mutant costs one whole run, and 750 mutants of which a fraction survive cannot fit the assurance job with it
(measured 2026-12-09: 108-170 s a survivor with it). It stays in the wallet job's whole suite. The SAME run is the baseline: cargo-mutants first runs those tests on the
unmutated tree and refuses to go on if they are red. A mutant that only a test OUTSIDE its module's scope would kill is therefore a SURVIVOR here: widen the module's scope or
write a killing test inside it. The prover assets (`wallet/target/plonk-assets`, made by circuits/plonk/cmd/agc_prover/install.sh) are linked into each scratch tree.

THE COUNT RULE (DW-911). A suite that ran NO mutants must fail. This prints, per module, `<module>: N mutants, ...` and at the end ONE line `wallet mutants: N run, ...`; the run exits
non-zero if a module ran fewer mutants than its MIN_MUTANTS (derived from the first full run, 2026-12-09: a renamed function or a scope regex that matches nothing cannot make it green),
and the assurance job greps the final line.

THE LIST (`wallet/scripts/wallet_mutants_expected.toml`). A survivor is acceptable only if a SIGNED entry matches it (module, file, the mutant without its line and column, a
one-line argument, `signed_by`, `date`, `count`). The dev PROPOSES entries; only Heiko signs one. The run exits non-zero on a NEW survivor, an UNSIGNED entry that matches a
survivor, a STALE entry, a changed COUNT, or a module that did not run to the end. An entry for a module that did not run is not judged.

Nothing in the repository changes (cargo-mutants changes a scratch copy under CI_LOCAL_TMP), nothing is committed. A killing test is a new test (`story_21_17_`): it never edits the code
it tests. `[CANDIDATE]`: a clean run is evidence about the mutants tried, not proof (I-9).
"""
import argparse, json, os, re, shutil, subprocess, sys, tempfile, threading, time, tomllib, unittest
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
EXPECTED = ROOT / "wallet/scripts/wallet_mutants_expected.toml"
CARGO_MUTANTS_VERSION_PIN = "CARGO_MUTANTS_VERSION"

# `file`: relative to wallet/; `tests`: the cargo test arguments (targets, then libtest arguments after `--`); `scope`: a regex a mutant's text must match to count; `min`: MIN_MUTANTS.
# The libtest `--test-threads=1` is NOT set: the wallet's tests use their own temp directories (the suite is run in parallel by CI), and the scope is chosen to stay fast.
MODULES = {
    "submit": {"file": "src/submit.rs", "tests": ["--lib", "--test", "submit"], "scope": None, "min": 100},
    "evidence": {"file": "src/evidence.rs", "tests": ["--lib", "--test", "submit", "--test", "story_21_17"], "scope": None, "min": 70},
    "route": {"file": "src/route.rs", "tests": ["--lib", "--test", "route", "--test", "story_21_17"], "scope": None, "min": 100},
    "scan_reconcile": {"file": "src/scan.rs", "tests": ["--lib", "--test", "scan"], "scope": r"(^replace reconcile( |$))| in reconcile$", "min": 10},
    "words": {"file": "src/words.rs", "tests": ["--lib", "--test", "trust_words", "--test", "submit", "--test", "story_21_17"], "scope": None, "min": 250},
    # Story 22.23 (D-836, package M-5): the PRIVACY code, the half 21.17 does not hold. Each `min` is 1 until the OWED first run sets it from a measured count (nothing here was measured:
    # the no-test window). The scopes are UNMEASURED too: a scope that matches nothing fails the count rule on the first run, which is the signal to correct it. A mutant's text is
    # `replace <fn> -> <type> with <x>` or `replace <op> with <op> in <fn>`, the function with its impl type in front (`GrpcChainSource::load`), so a scope names a function with an optional prefix.
    # NOTE: the NODE half of this story, `node/applications/agc_node/src/agc_relay.rs`, is ALREADY the `relay` module of node/scripts/node_mutants.py (Story 16.34, the whole file, the
    # `agc_relay` tests), so no second module is added there (a second module of one file would judge each survivor twice against two lists).
    # `send`: note selection and the city draw (send.rs). Tests: the unit tests and the selection tests of 22.5 and 22.8 (a stand-in prover, no prover assets).
    "send": {"file": "src/send.rs", "tests": ["--lib", "--test", "story_22_5", "--test", "story_22_8"],
             "scope": r"(^replace |\bin )(?:.*::)?(select_note|select_note_excluding|select_note_with|plan_sweep|plan_sweep_with|draw_live_city|draw_live_city_from|random_roster_city)(?: |$)", "min": 1},
    # `pair_select`: the pair selection (pair_pay.rs `select_pair_excluding`, `select_pair_with`, `check_selection`; the pair format replaced plonk_pay.rs at the cutover).
    "pair_select": {"file": "src/pair_pay.rs", "tests": ["--lib", "--test", "story_22_5", "--test", "story_22_8"],
                    "scope": r"(^replace |\bin )(?:.*::)?(select_pair_excluding|select_pair_with|check_selection)(?: |$)", "min": 1},
    # `scan_request`: the scan's REQUEST path in grpc.rs: the aligned windows, the pass-1 and pass-2 reads, the cover read, the tip read, the transport's three scan routes.
    # Tests: the unit tests, `story_22_9` (the first-requests tests: they compare request bytes), `story_22_23` (the property test of this story) and the scan and query targets.
    "scan_request": {"file": "src/grpc.rs", "tests": ["--lib", "--test", "story_22_9", "--test", "story_22_23", "--test", "scan", "--test", "queries", "--test", "public_notes"],
                     "scope": r"(^replace |\bin )(?:.*::)?(window_start|load|load_encrypted|read_encrypted|fetch_whole_block|check_window|compact_outputs|cover_from|tip|block_meta|public_notes|encrypted_outputs|ciphertexts)(?: |$)", "min": 1},
}
MODULE_ORDER = ["scan_reconcile", "submit", "evidence", "route", "words", "send", "pair_select", "scan_request"]
FEATURES = "test-esk"
# One mutant is one incremental rebuild of the wallet library and a relink of the scoped test binaries. The wallet's OWN test profile (opt-level 2, Cargo.toml) is kept, and so is the
# dependencies' optimisation: measured 2026-12-09, at opt-level 1 the Argon2id key derivation every store opens with made the hostile_node tests take 21 s each instead of about 2 s.
PROFILE_ENV = {"CARGO_PROFILE_TEST_DEBUG": "false", "CARGO_PROFILE_TEST_INCREMENTAL": "true"}
MUTANT_RE = re.compile(r"^(?P<file>[^:]+):\d+:\d+: (?P<text>.*)$")
STATUS = {"CaughtMutant": "KILLED", "MissedMutant": "SURVIVED", "Timeout": "TIMEOUT", "Unviable": "UNVIABLE"}
SUMMARY_RE = r"^wallet mutants: [0-9]+ run, "   # what the assurance job greps


def mutant_key(name):
    m = MUTANT_RE.match(name)
    return (m["file"], m["text"]) if m else ("", name)


def parse_outcomes(outcomes, scope=None):
    out = []
    for o in outcomes.get("outcomes", []):
        sc = o.get("scenario")
        if not isinstance(sc, dict) or "Mutant" not in sc: continue
        m = sc["Mutant"]; f, text = mutant_key(m["name"])
        if scope and not re.search(scope, text): continue
        status = STATUS.get(o.get("summary"))
        if status is None: raise ValueError(f"unknown cargo-mutants summary {o.get('summary')!r} for {m['name']}")
        out.append({"name": m["name"], "file": f or m.get("file", ""), "text": text, "status": status})
    return out


def is_signed(entry):
    return bool(str(entry.get("signed_by", "")).strip()) and bool(str(entry.get("date", "")).strip())


def source_line(name):
    """The line a mutant changes, in the unchanged tree ("" when there is none): cargo-mutants works in a copy, so this tree still has the original text."""
    m = re.match(r"^([^:]+):(\d+):", name); p = ROOT / "wallet" / m[1] if m else None
    lines = p.read_text().splitlines() if p and p.is_file() else []
    return lines[int(m[2]) - 1].strip() if lines and 0 < int(m[2]) <= len(lines) else ""


def judge(module, mutants, entries, line_of=source_line):
    """{"new", "unsigned", "stale", "count", "matched", "ok"}: a TIMEOUT is a survivor; an UNVIABLE or KILLED mutant is not."""
    surv = {}
    for m in mutants:
        if m["status"] in ("SURVIVED", "TIMEOUT"): surv.setdefault((m["file"], m["text"]), []).append(m)
    new, unsigned, stale, count, matched = [], [], [], [], []
    listed = set()
    for e in [e for e in entries if e.get("module") == module]:
        key = (e.get("file", ""), e.get("mutant", "")); listed.add(key); have = surv.get(key, []); want = int(e.get("count", 1))
        label = f"{e.get('file')} :: {e.get('mutant')}"
        if not have: stale.append(f"STALE entry (now killed or gone, remove it): {label}")
        elif not is_signed(e): unsigned.append(f"UNSIGNED entry (a proposal, counts as a survivor; Heiko signs it): {label}")
        elif len(have) != want: count.append(f"COUNT changed: {label}: the entry says {want}, {len(have)} survive")
        elif "site" in e and any(line_of(m["name"]) != e["site"] for m in have):   # Story 25.6: the same text elsewhere in the function is another mutant
            count.append(f"SITE changed: {label}: signed for `{e['site']}`, survives at " + ", ".join(f"{m['name'].split(': ')[0]} `{line_of(m['name'])}`" for m in have))
        else: matched.append(f"expected survivor (signed by {e['signed_by']} {e['date']}): {label}")
    for key, ms in surv.items():
        if key not in listed: new += [f"NEW survivor {m['status']}: {m['name']}" for m in ms]
    return {"new": new, "unsigned": unsigned, "stale": stale, "count": count, "matched": matched, "ok": not (new or unsigned or stale or count)}


def count_problem(module, mutants, minimum):
    """DW-911: a module that ran no mutant, or fewer than its stated minimum, is a failure."""
    if not mutants: return f"{module}: ran NO mutants (a suite that ran none fails)"
    if len(mutants) < minimum: return f"{module}: ran {len(mutants)} mutants, fewer than the stated minimum {minimum} (a renamed function or a scope that matches less?)"
    return None


def load_expected(path=EXPECTED):
    if not Path(path).exists(): return []
    return tomllib.loads(Path(path).read_text()).get("survivor", [])


def tally(mutants):
    t = {"KILLED": 0, "SURVIVED": 0, "TIMEOUT": 0, "UNVIABLE": 0}
    for m in mutants: t[m["status"]] += 1
    return t


def cargo_mutants_version():
    p = subprocess.run(["cargo", "mutants", "--version"], capture_output=True, text=True)
    return p.stdout.strip().split()[-1] if p.returncode == 0 and p.stdout.strip() else None


def pinned_version():
    for l in (ROOT / "toolchain/pins.env").read_text().splitlines():
        if l.startswith(CARGO_MUTANTS_VERSION_PIN + "="): return l.split("=", 1)[1].strip()
    return None


def tool_problem():
    pin = pinned_version(); have = cargo_mutants_version()
    if not pin: return "toolchain/pins.env has no CARGO_MUTANTS_VERSION"
    if have is None: return f"cargo-mutants is not installed. Install it with: cargo install cargo-mutants --version {pin} --locked"
    if have != pin: return f"cargo-mutants {pin} is pinned (toolchain/pins.env), found {have}. Install it with: cargo install cargo-mutants --version {pin} --locked --force"
    return None


def make_tree(dest):
    """A copy of the working tree (tracked and untracked, not ignored files) under `dest`, for cargo-mutants to change in place; the prover assets are linked in.
    The files get the time of the copy (no `rsync -t`): a copy that kept the originals' older times would let cargo take a target directory's artifact of an earlier, interrupted mutant for fresh (seen 2026-12-09)."""
    dest = Path(dest)
    if dest.exists(): shutil.rmtree(dest)
    dest.mkdir(parents=True)
    files = subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=ROOT, capture_output=True, check=True).stdout
    subprocess.run(["rsync", "-rlp", "--from0", "--files-from=-", "--ignore-missing-args", "./", str(dest) + "/"], cwd=ROOT, input=files, check=True)
    assets = ROOT / "wallet/target/plonk-assets"
    if assets.is_dir():
        (dest / "wallet/target").mkdir(parents=True, exist_ok=True); (dest / "wallet/target/plonk-assets").symlink_to(assets)
    return dest


def run_module(name, tree, outdir, cap_s, target_dir, only=None):
    """Run cargo-mutants on one module in `tree`. -> (mutants, seconds, problem|None)."""
    mod = dict(MODULES[name]); wal = Path(tree) / "wallet"; out = Path(outdir) / name
    if only: mod["scope"] = only   # a re-run of chosen mutants (see --only): the regex replaces the module's scope
    if out.exists(): shutil.rmtree(out)
    out.mkdir(parents=True)
    cmd = ["cargo", "mutants", "--in-place", "-d", str(wal), "-f", mod["file"], "--no-default-features", "--features", FEATURES,
           "--timeout-multiplier", "3", "--minimum-test-timeout", "120", "--build-timeout", "1800", "--colors", "never", "-o", str(out)]
    if mod["scope"]: cmd += ["-F", mod["scope"]]
    cmd += ["--", "--locked", *mod["tests"]]
    env = dict(os.environ, CARGO_TARGET_DIR=str(target_dir), AGC_PLONK_DIR=str(ROOT / "wallet/target/plonk-assets"), GOTOOLCHAIN="local", **PROFILE_ENV)
    t0 = time.time()
    with open(out / "run.log", "w") as log:
        p = subprocess.Popen(cmd, cwd=wal, env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
        try: rc = p.wait(timeout=cap_s)
        except subprocess.TimeoutExpired:
            import signal
            try: os.killpg(p.pid, signal.SIGKILL)
            except ProcessLookupError: pass
            p.wait()
            return [], round(time.time() - t0), f"{name}: the module run passed its wall-time cap ({cap_s} s) and was stopped: not green"
    secs = round(time.time() - t0)
    oj = out / "mutants.out/outcomes.json"
    if rc not in (0, 2, 3) or not oj.exists():
        return [], secs, f"{name}: cargo-mutants exited {rc} with " + ("outcomes" if oj.exists() else "no outcomes") + f" (the baseline failed or the build did); see {out}/run.log"
    return parse_outcomes(json.loads(oj.read_text()), mod["scope"]), secs, None


def record_row(path, module, t, secs, head):
    path = Path(path); path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists():
        path.write_text("# Story 21.17: wallet mutation runs\n\nOne row per module per run of `wallet/scripts/wallet_mutants.py` (cargo-mutants; a TIMEOUT is a survivor).\n\n"
                        "| module | date (UTC) | head | mutants | killed | survived | timeout | unviable | seconds | cargo-mutants |\n|---|---|---|---|---|---|---|---|---|---|\n")
    with open(path, "a") as f:
        f.write(f"| {module} | {datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%MZ')} | {head} | {sum(t.values())} | {t['KILLED']} | {t['SURVIVED']} | {t['TIMEOUT']} | {t['UNVIABLE']} | {secs} | {cargo_mutants_version()} |\n")


def rotation_index(day=None):
    """Which of MODULE_ORDER a rotated run takes: the day of the year (UTC) modulo the number of modules."""
    day = datetime.now(timezone.utc).timetuple().tm_yday if day is None else day
    return day % len(MODULE_ORDER)


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--self-test", action="store_true"); ap.add_argument("--list-modules", action="store_true")
    ap.add_argument("--modules", help=f"comma list of {', '.join(MODULE_ORDER)} (default: all eight)")
    ap.add_argument("--rotate", action="store_true", help="run ONE module, chosen by the day of the year (day of year modulo the number of modules, 8 since Story 22.23, in MODULE_ORDER): the assurance job's form, so that the wallet suite adds about one module's time to it and every module is run in turn (the budget decision, see the record of Story 21.17)")
    ap.add_argument("--out", help="where cargo-mutants' output goes (default: a directory under CI_LOCAL_TMP)")
    ap.add_argument("--record", help="append one row per module to this file (default: none)")
    ap.add_argument("--parallel", type=int, default=3, help="modules run at once, each in its own scratch tree and cargo target (default 3)")
    ap.add_argument("--cap-seconds", type=int, default=3 * 3600, help="wall-time cap for one module (default 3 h)")
    ap.add_argument("--expected", default=str(EXPECTED))
    ap.add_argument("--only", help="a regex: re-run only the mutants of the chosen modules whose text matches it (to check a new killing test without the whole module). The list and the minimum count are not judged; a survivor is still red")
    a = ap.parse_args(argv)
    # TEMPORARY, the founder 2026-12-09 (the no-test window): a mutation run IS a test run, and no test runs on either machine until 2026-12-10 09:57 UTC.
    # This guard expires by itself; nothing needs removing. The run is OWED: an internal planning record (not published).
    if (a.self_test or not a.list_modules) and datetime.now(timezone.utc) < datetime(2026, 12, 10, 9, 57, tzinfo=timezone.utc):
        print("REFUSED: the no-test window (founder, 2026-12-09 09:57 UTC to 2026-12-10 09:57 UTC): this run executes tests and is OWED, not run. Close the story with 'tests owed'.")
        return 3
    if a.self_test:
        r = unittest.main(argv=[sys.argv[0]], module=sys.modules[__name__], exit=False, verbosity=1).result
        return 0 if r.wasSuccessful() else 1
    if a.list_modules:
        for n in MODULE_ORDER: print(f"{n}: {MODULES[n]['file']} (tests {' '.join(MODULES[n]['tests'])}; scope {MODULES[n]['scope'] or 'the whole file'}; at least {MODULES[n]['min']} mutants)")
        return 0
    names = list(dict.fromkeys(x for x in a.modules.split(",") if x)) if a.modules else list(MODULE_ORDER)
    if a.record and a.only: print("--record and --only together: a partial re-run is not a module's row"); return 1
    if a.rotate:
        if a.modules: print("--rotate and --modules together: choose one"); return 1
        names = [MODULE_ORDER[rotation_index()]]; print(f"rotation: today's module is {names[0]} (day {datetime.now(timezone.utc).timetuple().tm_yday} of the year, mod {len(MODULE_ORDER)}); the others run on other days, or with --modules")
    bad = [n for n in names if n not in MODULES]
    if bad: print(f"unknown module(s) {bad}; modules: {', '.join(MODULE_ORDER)}"); return 1
    prob = tool_problem()
    if prob: print(f"RED: {prob}"); return 1
    entries = load_expected(a.expected)
    assets = ROOT / "wallet/target/plonk-assets"
    if not (assets / "agc_prover").is_file():   # made once, here, so that the three scratch trees do not each make it (about 15 s; needs the pinned Go and the Ignition files)
        r = subprocess.run(["bash", str(ROOT / "circuits/plonk/cmd/agc_prover/install.sh"), str(assets)], capture_output=True, text=True)
        if r.returncode != 0: print(f"RED: the prover assets could not be made at {assets}: {r.stderr[-600:]}"); return 1
        os.chmod(assets, 0o755)
    scratch = Path(os.environ.get("CI_LOCAL_TMP") or tempfile.gettempdir())
    out = Path(a.out) if a.out else scratch / "wallet-mutants-out"
    head = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, capture_output=True, text=True).stdout.strip()
    results = {}; lock = threading.Lock(); sem = threading.Semaphore(max(1, a.parallel))

    def work(n):
        with sem:
            tree = scratch / f"wallet-mutants-tree-{n}"
            try:
                tree = make_tree(tree)
                res = run_module(n, tree, out, a.cap_seconds, scratch / f"wallet-mutants-target-{n}", a.only)
            except Exception as e:   # a crash is a RED line naming the module, never a KeyError that hides the count line
                res = ([], 0, f"the module crashed: {e!r}")
            finally:
                shutil.rmtree(tree, ignore_errors=True)
                shutil.rmtree(scratch / f"wallet-mutants-target-{n}", ignore_errors=True)   # a full wallet build, many GB
            with lock: results[n] = res
    threads = [threading.Thread(target=work, args=(n,)) for n in names]
    for t in threads: t.start()
    for t in threads: t.join()
    red = False; total = {"KILLED": 0, "SURVIVED": 0, "TIMEOUT": 0, "UNVIABLE": 0}
    for n in names:
        mutants, secs, problem = results[n]
        if problem: print(f"RED {n}: {problem}"); red = True; continue
        for m in mutants: print(f"{m['status']:9} {n}: {m['name']}")
        t = tally(mutants); v = judge(n, mutants, entries); cp = count_problem(n, mutants, MODULES[n]["min"])
        if a.only:
            cp = None if mutants else f"{n}: --only matched no mutant"
            v = {"new": [f"SURVIVED {m['status']}: {m['name']}" for m in mutants if m["status"] in ("SURVIVED", "TIMEOUT")], "unsigned": [], "stale": [], "count": [], "matched": [], "ok": not any(m["status"] in ("SURVIVED", "TIMEOUT") for m in mutants)}
        for k in total: total[k] += t[k]
        print(f"{n}: {len(mutants)} mutants, {t['KILLED']} killed, {t['SURVIVED']} survived, {t['TIMEOUT']} timed out (survivors), {t['UNVIABLE']} unviable, {secs} s")
        for line in v["matched"] + v["new"] + v["unsigned"] + v["stale"] + v["count"]: print("  " + line)
        if a.record: record_row(a.record, n, t, secs, head)
        if cp: red = True; print(f"RED {n}: {cp}")
        if not v["ok"]: red = True; print(f"RED {n}: a new, unsigned or stale survivor (see above)")
    ran = sum(total.values())
    print(f"wallet mutants: {ran} run, {total['KILLED']} killed, {total['SURVIVED']} survived, {total['TIMEOUT']} timed out, {total['UNVIABLE']} unviable ({len(names)} modules)")
    if ran == 0: red = True; print("RED: no mutant ran at all (DW-911)")
    print("RED" if red else "GREEN (evidence about the mutants tried, not proof: I-9)")
    return 1 if red else 0


# ---------------------------------------------------------------------------------------------------------------------------------------- the self-test
def _o(text, status, f="src/x.rs"):
    return {"name": f"{f}:10:5: {text}", "file": f, "text": text, "status": status}


def _e(text, **kw):
    e = {"module": "m", "file": "src/x.rs", "mutant": text, "reason": "equivalent: the value is never read", "signed_by": "Heiko", "date": "2026-12-09"}
    e.update(kw); return e


class JudgeLogic(unittest.TestCase):
    def test_all_killed_is_green(self):
        self.assertTrue(judge("m", [_o("replace < with <= in f", "KILLED")], [])["ok"])

    def test_a_new_survivor_is_red_and_named(self):
        v = judge("m", [_o("replace < with <= in f", "SURVIVED")], []); self.assertFalse(v["ok"]); self.assertIn("replace < with <= in f", v["new"][0])

    def test_a_signed_entry_matches_and_is_green(self):
        v = judge("m", [_o("replace < with <= in f", "SURVIVED")], [_e("replace < with <= in f")]); self.assertTrue(v["ok"], v); self.assertEqual(len(v["matched"]), 1)

    def test_the_line_and_column_do_not_matter(self):
        m = _o("replace < with <= in f", "SURVIVED"); m["name"] = "src/x.rs:999:1: replace < with <= in f"
        self.assertTrue(judge("m", [m], [_e("replace < with <= in f")])["ok"])

    def test_an_unsigned_entry_is_red_and_named(self):
        for kw in ({"signed_by": ""}, {"date": ""}, {"signed_by": "  "}):
            v = judge("m", [_o("replace < with <= in f", "SURVIVED")], [_e("replace < with <= in f", **kw)]); self.assertFalse(v["ok"], kw); self.assertIn("UNSIGNED", v["unsigned"][0])

    def test_a_stale_entry_is_red(self):
        v = judge("m", [_o("replace < with <= in f", "KILLED")], [_e("replace < with <= in f")]); self.assertFalse(v["ok"]); self.assertIn("STALE", v["stale"][0])

    def test_a_timeout_is_a_survivor(self):
        v = judge("m", [_o("replace < with <= in f", "TIMEOUT")], []); self.assertFalse(v["ok"]); self.assertIn("TIMEOUT", v["new"][0])

    def test_an_unviable_mutant_is_counted_and_never_a_survivor(self):
        ms = [_o("replace f -> u8 with 0", "UNVIABLE")]; self.assertTrue(judge("m", ms, [])["ok"]); self.assertEqual(tally(ms)["UNVIABLE"], 1)

    def test_identical_mutants_need_their_count(self):
        two = [_o("replace - with + in f", "SURVIVED"), _o("replace - with + in f", "SURVIVED")]
        self.assertFalse(judge("m", two, [_e("replace - with + in f")])["ok"])
        self.assertTrue(judge("m", two, [_e("replace - with + in f", count=2)])["ok"])
        self.assertFalse(judge("m", two[:1], [_e("replace - with + in f", count=2)])["ok"])

    def test_an_entry_with_a_site_holds_for_that_line_only(self):   # Story 25.6
        ms = [_o("replace < with <= in f", "SURVIVED")]; e = [_e("replace < with <= in f", site="if i < j {")]
        self.assertTrue(judge("m", ms, e, lambda _: "if i < j {")["ok"])
        v = judge("m", ms, e, lambda _: "if total < best {"); self.assertFalse(v["ok"]); self.assertIn("SITE changed", v["count"][0])
        self.assertFalse(judge("m", ms, e)["ok"])   # a file that cannot be read is not the signed line

    def test_every_site_in_the_list_is_a_line_of_its_file(self):   # Story 25.6
        for e in load_expected():
            if "site" in e: self.assertIn(e["site"], [l.strip() for l in (ROOT / "wallet" / e["file"]).read_text().splitlines()], e["mutant"])

    def test_an_entry_of_another_module_is_not_judged(self):
        self.assertTrue(judge("m", [], [_e("replace < with <= in f", module="other")])["ok"])

    def test_a_suite_that_ran_no_mutant_fails_and_so_does_one_below_its_minimum(self):   # DW-911
        self.assertIn("NO mutants", count_problem("m", [], 10))
        self.assertIn("fewer than", count_problem("m", [_o("replace < with <= in f", "KILLED")] * 3, 10))
        self.assertIsNone(count_problem("m", [_o("replace < with <= in f", "KILLED")] * 10, 10))

    def test_the_rotation_takes_every_module_in_turn(self):
        self.assertEqual({rotation_index(d) for d in range(1, len(MODULE_ORDER) + 1)}, set(range(len(MODULE_ORDER))))
        self.assertEqual(rotation_index(0), rotation_index(len(MODULE_ORDER)))

    def test_the_summary_line_is_what_the_assurance_job_greps(self):
        self.assertTrue(re.match(SUMMARY_RE, "wallet mutants: 757 run, 700 killed, 3 survived, 0 timed out, 54 unviable (8 modules)"))
        self.assertFalse(re.match(SUMMARY_RE, "wallet mutants: none run"))

    def test_outcomes_json_is_read_and_scoped(self):
        oc = {"outcomes": [{"scenario": "Baseline", "summary": "Success"},
                           {"scenario": {"Mutant": {"name": "src/x.rs:3:9: replace reconcile -> Result<(), E> with Ok(())", "file": "src/x.rs"}}, "summary": "MissedMutant"},
                           {"scenario": {"Mutant": {"name": "src/x.rs:7:9: replace == with != in other", "file": "src/x.rs"}}, "summary": "CaughtMutant"},
                           {"scenario": {"Mutant": {"name": "src/x.rs:8:9: replace == with != in reconcile", "file": "src/x.rs"}}, "summary": "Unviable"},
                           {"scenario": {"Mutant": {"name": "src/x.rs:9:9: replace reconcile_not -> bool with true", "file": "src/x.rs"}}, "summary": "Timeout"}]}
        self.assertEqual([m["status"] for m in parse_outcomes(oc)], ["SURVIVED", "KILLED", "UNVIABLE", "TIMEOUT"])
        scoped = parse_outcomes(oc, MODULES["scan_reconcile"]["scope"]); self.assertEqual([m["status"] for m in scoped], ["SURVIVED", "UNVIABLE"])
        with self.assertRaises(ValueError): parse_outcomes({"outcomes": [{"scenario": {"Mutant": {"name": "x:1:1: y", "file": "x"}}, "summary": "Strange"}]})

    def test_the_privacy_modules_are_in_the_order_and_their_scopes_match_the_names_cargo_mutants_prints(self):   # Story 22.23
        for n in ("send", "pair_select", "scan_request"): self.assertIn(n, MODULE_ORDER); self.assertGreaterEqual(MODULES[n]["min"], 1)   # 1 until the owed run measures it
        self.assertEqual(len(MODULE_ORDER), 8)
        sc = MODULES["scan_request"]["scope"]
        for text in ("replace window_start -> u64 with 0", "replace GrpcChainSource::load -> Result<&PublicBlock, SourceError> with Ok(Default::default())", "replace + with - in window_start",
                     "replace <impl ChainSource for GrpcChainSource>::tip -> Result<Tip, SourceError> with Ok(Default::default())", "replace == with != in GrpcChainSource::read_encrypted"):
            self.assertTrue(re.search(sc, text), text)
        for text in ("replace GrpcChainSource::served_by -> String with String::new()", "replace == with != in reload"): self.assertFalse(re.search(sc, text), text)
        self.assertTrue(re.search(MODULES["send"]["scope"], "replace < with <= in select_note_with")); self.assertFalse(re.search(MODULES["send"]["scope"], "replace < with <= in write_wire"))
        self.assertTrue(re.search(MODULES["pair_select"]["scope"], "replace == with != in select_pair_with")); self.assertFalse(re.search(MODULES["pair_select"]["scope"], "replace == with != in select_pair_x"))

    def test_every_module_names_a_file_and_the_committed_list_is_well_formed(self):
        for n, m in MODULES.items(): self.assertTrue((ROOT / "wallet" / m["file"]).is_file(), n); self.assertGreater(m["min"], 0)
        self.assertEqual(sorted(MODULE_ORDER), sorted(MODULES))
        for e in load_expected():
            self.assertIn(e.get("module"), MODULES, e); self.assertTrue(e.get("file") and e.get("mutant") and str(e.get("reason", "")).strip(), e)
            if e.get("signed_by"): self.assertTrue(str(e.get("date", "")).strip(), e)


if __name__ == "__main__":
    sys.exit(main())
