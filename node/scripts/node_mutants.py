#!/usr/bin/env python3
"""Story 16.34 (T4, D-823): mutation testing of five node modules, and the signed expected-survivors list.

    python3 node/scripts/node_mutants.py --self-test                 # the list's logic on fabricated outcomes (runs no mutant)
    python3 node/scripts/node_mutants.py --list-modules
    python3 node/scripts/node_mutants.py [--modules relay,junk] [--tree DIR] [--record FILE] [--cap-seconds N]   # a real run

A MUTANT is one small change `cargo-mutants` makes to a module (a `<` becomes `<=`, a function body becomes `()`); the module's tests are then run and
must FAIL. For each mutant this prints one row: KILLED (a test failed), SURVIVED (no test failed), TIMEOUT (the tests did not finish: in these liveness
modules that is a SURVIVOR too, Heiko: a hang caught by a harness timeout is not a named assertion), UNVIABLE (it did not compile: counted, never a survivor).

THE LIST (`node/scripts/node_mutants_expected.toml`). A survivor is acceptable only if a SIGNED entry matches it: the module, the file, the mutant as cargo-mutants
prints it without its line and column (they drift), a one-line argument, `signed_by` and `date`. The dev may PROPOSE entries; only Heiko signs one. The run exits
non-zero on (1) a NEW survivor (no entry), (2) an UNSIGNED entry that matches a survivor, (3) a STALE entry (it matches no survivor now: the list went stale),
(4) a COUNT that changed (an entry's `count` of identical mutants no longer equals the survivors that match it), (5) a module that did not run to the end
(a build failure, a timeout of the whole module, no outcomes): never "skipped, green". An entry for a module that did not run is not judged.

Matching rule (recorded 2026-11-20, T4): cargo-mutants names a mutant `file:LINE:COL: replace X with Y in <function>`; the line and column are removed, so the key
is (file, "replace X with Y in <function>"). Two mutants of one function can have the same text (two `-` -> `+`): the entry's `count` (default 1) says how many.

The run happens in a scratch tree (`--tree`: a git worktree or copy that cargo-mutants may change in place and restores; the default is a copy of the working
tree made from `git ls-files` under CI_LOCAL_TMP), with its own cargo target (`CI_LOCAL_TMP/night-mutants-target`). Nothing in the repository changes, nothing is committed.
A killing test is a new test: it never edits the code it tests. `[CANDIDATE]`: a clean run is evidence about the mutants tried, not proof (I-9).
"""
import argparse, json, os, re, shutil, subprocess, sys, tempfile, time, tomllib, unittest
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent.parent
EXPECTED = ROOT / "node/scripts/node_mutants_expected.toml"
CARGO_MUTANTS_VERSION_PIN = "CARGO_MUTANTS_VERSION"

# The five modules (Story 23.2 added `authority_sig`). `file`: the module, relative to node/; `package`; `tests`: the cargo test arguments (libtest filters; --test-threads=1 because the relay's
# drop counters are process-global); `scope`: a regex a mutant's name must match to count (the payment check is three functions of a 5,000-line file).
# A filter is chosen so that a module's mutants fit a night (see the Spec Change Log of Story 16.34 for the measured times).
MODULES = {
    "synchronizer": {"file": "base_layer/core/src/base_node/sync/agc_sync/synchronizer.rs", "package": "tari_core", "tests": ["--lib", "--", "--test-threads=1", "story_969", "agc_sync"], "scope": None},
    "relay": {"file": "applications/agc_node/src/agc_relay.rs", "package": "agc_node", "tests": ["--lib", "--", "--test-threads=1", "agc_relay"], "scope": None},
    "junk": {"file": "base_layer/core/src/agc_service/junk_defence.rs", "package": "tari_core", "tests": ["--lib", "--", "--test-threads=1", "junk", "--skip", "hybrid_"], "scope": None},   # --skip: Story 23.2's timing test has "junk" in its name and must not kill a mutant here
    "payment_check": {"file": "base_layer/core/src/chain_storage/agc_state/mod.rs", "package": "tari_core", "tests": ["--lib", "--", "--test-threads=1", "agc_state", "payment"],
                      "scope": r"::(check_block_payments|check_payment_city|check_payment_cities|check_payment_cities_of)( |$)|^replace (check_block_payments|check_payment_city|check_payment_cities)"},
    # Story 23.2 (D-844): the hybrid authority-signature verifier. The filter also runs `usable_hybrid_key_`, but `usable_hybrid_key` (key_check.rs) is not mutated.
    "authority_sig": {"file": "base_layer/core/src/chain_storage/authority_sig.rs", "package": "tari_core", "tests": ["--lib", "--", "--test-threads=1", "hybrid_", "--skip", "hybrid_strict_junk_costs"], "scope": None},   # --skip: the wall-clock test must not kill a mutant on a loaded machine; the call-count test judges the order
    # Story 20.21 (D-834): the PEER DEFENCES of Epic 20. Each `tests` list is a set of libtest substring filters (never a whole suite); the runs are OWED (no-test window).
    "sync_gate": {"file": "applications/agc_node/src/agc_sync_gate.rs", "package": "agc_node", "tests": ["--lib", "--", "--test-threads=1", "agc_sync_gate::", "agc_peer_sync_gate_tests::"], "scope": None},
    "peer_sync": {"file": "applications/agc_node/src/agc_peer_sync.rs", "package": "agc_node", "tests": ["--lib", "--", "--test-threads=1", "agc_peer_sync"], "scope": None},   # also matches agc_peer_sync_gate_tests:: and agc_peer_sync_handoff_tests::
    "ban_policy": {"file": "base_layer/core/src/agc_service/ban_policy.rs", "package": "tari_core", "tests": ["--lib", "--", "--test-threads=1", "ban_policy::"], "scope": None},
    "push_slots": {"file": "base_layer/core/src/base_node/sync/agc_sync/push_slots.rs", "package": "tari_core", "tests": ["--lib", "--", "--test-threads=1", "push_slots::", "story_20_12"], "scope": None},
    # the credit functions of SeedAdmission (pow_gate.rs also holds the PoW cache and the seed bucket: not scoped in)
    "pow_credits": {"file": "base_layer/core/src/chain_storage/agc_state/pow_gate.rs", "package": "tari_core", "tests": ["--lib", "--", "--test-threads=1", "pow_gate::"],
                    "scope": r"(?:::| )(credits|credit_ledger_len|earn|burn|mark_outbound|outbound_len|is_outbound)( |$)"},
    # the listener's inbound limits: the handshake-rate bucket, the in-flight/established/per-source/per-range counts and their keys (listener.rs also holds the liveness session and the wire reader)
    "comms_limits": {"file": "comms/core/src/connection_manager/listener.rs", "package": "tari_comms", "tests": ["--lib", "--", "--test-threads=1", "connection_manager::listener::test", "connection_manager::tests::listener_limits"],
                     "scope": r"(?:::| )(try_take|give_back|inbound_range_key|increment_source|decrement_source|try_admit_at|try_admit|release_range|per_source_key|per_source_key_tor|effective_liveness_sessions|try_admit_inbound)( |$)"},
}
# Story 20.21: the fewest mutants a module must produce (the DW-911 rule: a module that ran none is red). 1 until the owed run sets each figure; the five older modules keep the default.
MIN_MUTANTS = {"sync_gate": 1, "peer_sync": 1, "ban_policy": 1, "push_slots": 1, "pow_credits": 1, "comms_limits": 1}
# A mutant costs one rebuild of its crate and a relink, so the profile is the dev one at opt-level 1, no debug info, incremental: measured 2026-11-20, the release profile (opt-level 3,
# overflow-checks on) took 4-6 minutes a mutant of agc_relay.rs, which cannot fit a night. overflow-checks stay on (the dev default), as in the node's release profile.
PROFILE_ENV = {"CARGO_PROFILE_DEV_OPT_LEVEL": "1", "CARGO_PROFILE_DEV_DEBUG": "false", "CARGO_PROFILE_DEV_INCREMENTAL": "true"}
MODULE_ORDER = ["junk", "relay", "synchronizer", "payment_check", "authority_sig", "sync_gate", "peer_sync", "ban_policy", "push_slots", "pow_credits", "comms_limits"]
MUTANT_RE = re.compile(r"^(?P<file>[^:]+):\d+:\d+: (?P<text>.*)$")
STATUS = {"CaughtMutant": "KILLED", "MissedMutant": "SURVIVED", "Timeout": "TIMEOUT", "Unviable": "UNVIABLE"}


def mutant_key(name):
    """`file:LINE:COL: text` -> (file, text); a name without the prefix keeps its text."""
    m = MUTANT_RE.match(name)
    return (m["file"], m["text"]) if m else ("", name)


def parse_outcomes(outcomes, scope=None):
    """cargo-mutants' outcomes.json -> [{"name", "file", "text", "status"}] for the mutants (the baseline is dropped), only those in `scope` (a regex on the text) if given."""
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


def judge(module, mutants, entries):
    """The list's logic. `mutants`: parse_outcomes() of ONE module's run; `entries`: the `survivor` tables of the list. -> {"new", "unsigned", "stale", "count", "matched", "ok"} (lists of strings).
    A TIMEOUT is a survivor. An UNVIABLE or KILLED mutant is not."""
    surv = {}
    for m in mutants:
        if m["status"] in ("SURVIVED", "TIMEOUT"): surv.setdefault((m["file"], m["text"]), []).append(m)
    new, unsigned, stale, count, matched = [], [], [], [], []
    mine = [e for e in entries if e.get("module") == module]
    listed = set()
    for e in mine:
        key = (e.get("file", ""), e.get("mutant", "")); listed.add(key); have = surv.get(key, []); want = int(e.get("count", 1))
        label = f"{e.get('file')} :: {e.get('mutant')}"
        if not have: stale.append(f"STALE entry (now killed or gone, remove it): {label}")
        elif not is_signed(e): unsigned.append(f"UNSIGNED entry (a proposal, counts as a survivor; Heiko signs it): {label}")
        elif len(have) != want: count.append(f"COUNT changed: {label}: the entry says {want}, {len(have)} survive")
        else: matched.append(f"expected survivor (signed by {e['signed_by']} {e['date']}): {label}")
    for key, ms in surv.items():
        if key not in listed: new += [f"NEW survivor {m['status']}: {m['name']}" for m in ms]
    return {"new": new, "unsigned": unsigned, "stale": stale, "count": count, "matched": matched, "ok": not (new or unsigned or stale or count)}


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
    """A copy of the working tree (tracked and untracked, not ignored files) under `dest`, for cargo-mutants to change in place."""
    dest = Path(dest)
    if dest.exists(): shutil.rmtree(dest)
    dest.mkdir(parents=True)
    files = subprocess.run(["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard"], cwd=ROOT, capture_output=True, check=True).stdout
    subprocess.run(["rsync", "-a", "--from0", "--files-from=-", "--ignore-missing-args", "./", str(dest) + "/"], cwd=ROOT, input=files, check=True)
    return dest


def run_module(name, tree, outdir, cap_s, target_dir, extra_env=None):
    """Run cargo-mutants on one module in `tree`. -> (mutants, seconds, problem|None)."""
    mod = MODULES[name]; node = Path(tree) / "node"; out = Path(outdir) / name
    if out.exists(): shutil.rmtree(out)
    out.mkdir(parents=True)
    cmd = ["cargo", "mutants", "--in-place", "-d", str(node), "-f", mod["file"], "-p", mod["package"], "--no-default-features",
           "--timeout-multiplier", "3", "--minimum-test-timeout", "60", "--build-timeout", "1800", "--colors", "never", "-o", str(out)]
    if mod["scope"]: cmd += ["-F", mod["scope"]]
    cmd += ["--", *mod["tests"]]
    env = dict(os.environ, CARGO_TARGET_DIR=str(target_dir), **PROFILE_ENV); env.update(extra_env or {})
    t0 = time.time()
    with open(out / "run.log", "w") as log:
        p = subprocess.Popen(cmd, cwd=node, env=env, stdout=log, stderr=subprocess.STDOUT, start_new_session=True)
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
    mutants = parse_outcomes(json.loads(oj.read_text()), mod["scope"])
    if not mutants: return [], secs, f"{name}: cargo-mutants produced no mutants in scope (a renamed function or file?); see {out}/run.log"
    low = too_few(name, mutants)
    if low: return [], secs, low
    return mutants, secs, None


def too_few(name, mutants):
    """Story 20.21 (the DW-911 rule): a module whose run produced fewer mutants than MIN_MUTANTS is red, never "green with nothing". -> a message, or None."""
    need = MIN_MUTANTS.get(name, 1)
    return f"{name}: {len(mutants)} mutants ran, at least {need} are required (a renamed function or a scope that matches nothing?)" if len(mutants) < need else None


def record_row(path, module, t, secs, head):
    path = Path(path); path.parent.mkdir(parents=True, exist_ok=True)
    if not path.exists():
        path.write_text("# Story 16.34: node mutation runs\n\nOne row per module per run of `node/scripts/node_mutants.py` (cargo-mutants; a TIMEOUT is a survivor).\n\n"
                        "| module | date (UTC) | head | mutants | killed | survived | timeout | unviable | seconds | cargo-mutants |\n|---|---|---|---|---|---|---|---|---|---|\n")
    with open(path, "a") as f:
        f.write(f"| {module} | {datetime.now(timezone.utc).strftime('%Y-%m-%dT%H:%MZ')} | {head} | {sum(t.values())} | {t['KILLED']} | {t['SURVIVED']} | {t['TIMEOUT']} | {t['UNVIABLE']} | {secs} | {cargo_mutants_version()} |\n")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--self-test", action="store_true"); ap.add_argument("--list-modules", action="store_true")
    ap.add_argument("--modules", help=f"comma list of {', '.join(MODULE_ORDER)} (default: every module, in that order)")
    ap.add_argument("--tree", help="a scratch tree cargo-mutants may change in place (default: a copy of the working tree under CI_LOCAL_TMP)")
    ap.add_argument("--out", help="where cargo-mutants' output goes (default: a directory under CI_LOCAL_TMP)")
    ap.add_argument("--record", help="append one row per module to this file (default: none)")
    ap.add_argument("--cap-seconds", type=int, default=3 * 3600, help="wall-time cap for one module (default 3 h)")
    ap.add_argument("--expected", default=str(EXPECTED))
    a = ap.parse_args(argv)
    if a.self_test:
        r = unittest.main(argv=[sys.argv[0]], module=sys.modules[__name__], exit=False, verbosity=1).result
        return 0 if r.wasSuccessful() else 1
    if a.list_modules:
        for n in MODULE_ORDER: print(f"{n}: {MODULES[n]['file']} ({MODULES[n]['package']}; tests {' '.join(MODULES[n]['tests'])})")
        return 0
    names = a.modules.split(",") if a.modules else list(MODULE_ORDER)
    bad = [n for n in names if n not in MODULES]
    if bad: print(f"unknown module(s) {bad}; modules: {', '.join(MODULE_ORDER)}"); return 1
    prob = tool_problem()
    if prob: print(f"RED: {prob}"); return 1
    entries = load_expected(a.expected)
    scratch = Path(os.environ.get("CI_LOCAL_TMP") or tempfile.gettempdir())
    tree = Path(a.tree) if a.tree else make_tree(scratch / "node-mutants-tree")
    out = Path(a.out) if a.out else scratch / "node-mutants-out"
    target = scratch / "night-mutants-target"
    head = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=tree if (tree / ".git").exists() else ROOT, capture_output=True, text=True).stdout.strip()
    red = False
    for n in names:
        mutants, secs, problem = run_module(n, tree, out, a.cap_seconds, target)
        if problem:
            print(f"RED {n}: {problem}"); red = True; continue
        for m in mutants: print(f"{m['status']:9} {n}: {m['name']}")
        t = tally(mutants); v = judge(n, mutants, entries)
        print(f"{n}: {len(mutants)} mutants, {t['KILLED']} killed, {t['SURVIVED']} survived, {t['TIMEOUT']} timed out (survivors), {t['UNVIABLE']} unviable, {secs} s")
        for line in v["matched"] + v["new"] + v["unsigned"] + v["stale"] + v["count"]: print("  " + line)
        if a.record: record_row(a.record, n, t, secs, head)
        if not v["ok"]: red = True; print(f"RED {n}: a new, unsigned or stale survivor (see above)")
    print("RED" if red else "GREEN (evidence about the mutants tried, not proof: I-9)")
    return 1 if red else 0


# ---------------------------------------------------------------------------------------------------------------------------------------- the self-test
def _o(text, status, f="node/x.rs"):
    return {"name": f"{f}:10:5: {text}", "file": f, "text": text, "status": status}


def _e(text, **kw):
    e = {"module": "m", "file": "node/x.rs", "mutant": text, "reason": "equivalent: the value is never read", "signed_by": "Heiko", "date": "2026-11-20"}
    e.update(kw); return e


class MinimumCount(unittest.TestCase):
    def test_a_module_that_ran_no_mutant_is_red(self):
        self.assertIn("0 mutants ran", too_few("pow_credits", []))
    def test_enough_mutants_is_not_a_problem(self):
        self.assertIsNone(too_few("pow_credits", [_o("replace < with <= in f", "KILLED")]))
    def test_every_module_is_ordered_and_scopes_compile(self):
        self.assertEqual(sorted(MODULE_ORDER), sorted(MODULES))
        for n, m in MODULES.items():
            if m["scope"]: re.compile(m["scope"])
            self.assertTrue((ROOT / "node" / m["file"]).exists(), n)
    def test_the_credit_and_limit_scopes_pick_the_functions_and_only_them(self):
        c = MODULES["pow_credits"]["scope"]; l = MODULES["comms_limits"]["scope"]
        for t in ("replace SeedAdmission::credits -> u8 with 0", "replace > with >= in SeedAdmission::earn", "replace SeedAdmission::credit_ledger_len -> usize with 1"): self.assertTrue(re.search(c, t), t)
        for t in ("replace SeedAdmission::admit -> Result<(), SeedRefusal> with Ok(())", "replace + with - in SeedAdmission::admit", "replace SeedAdmission::new -> Self with Default::default()"): self.assertFalse(re.search(c, t), t)
        for t in ("replace HandshakeRates::try_take -> bool with true", "replace < with <= in InboundCounts::try_admit_at", "replace increment_source with ()", "replace + with * in per_source_key"): self.assertTrue(re.search(l, t), t)
        for t in ("replace PeerListener<TTransport>::record_refusal with ()", "replace == with != in PeerListener<TTransport>::run_liveness_session"): self.assertFalse(re.search(l, t), t)


class JudgeLogic(unittest.TestCase):
    def test_all_killed_is_green(self):
        self.assertTrue(judge("m", [_o("replace < with <= in f", "KILLED")], [])["ok"])

    def test_a_new_survivor_is_red_and_named(self):
        v = judge("m", [_o("replace < with <= in f", "SURVIVED")], []); self.assertFalse(v["ok"]); self.assertIn("replace < with <= in f", v["new"][0])

    def test_a_signed_entry_matches_and_is_green(self):
        v = judge("m", [_o("replace < with <= in f", "SURVIVED")], [_e("replace < with <= in f")]); self.assertTrue(v["ok"], v); self.assertEqual(len(v["matched"]), 1)

    def test_the_line_and_column_do_not_matter(self):
        m = _o("replace < with <= in f", "SURVIVED"); m["name"] = "node/x.rs:999:1: replace < with <= in f"
        self.assertTrue(judge("m", [m], [_e("replace < with <= in f")])["ok"])

    def test_an_unsigned_entry_is_red_and_named(self):
        for kw in ({"signed_by": ""}, {"date": ""}, {"signed_by": "  "}):
            v = judge("m", [_o("replace < with <= in f", "SURVIVED")], [_e("replace < with <= in f", **kw)]); self.assertFalse(v["ok"], kw); self.assertIn("UNSIGNED", v["unsigned"][0])

    def test_a_stale_entry_is_red(self):
        v = judge("m", [_o("replace < with <= in f", "KILLED")], [_e("replace < with <= in f")]); self.assertFalse(v["ok"]); self.assertIn("STALE", v["stale"][0])

    def test_an_entry_for_a_mutant_that_is_gone_is_stale_too(self):
        self.assertFalse(judge("m", [], [_e("replace < with <= in f")])["ok"])

    def test_a_timeout_is_a_survivor(self):
        v = judge("m", [_o("replace < with <= in f", "TIMEOUT")], []); self.assertFalse(v["ok"]); self.assertIn("TIMEOUT", v["new"][0])
        self.assertTrue(judge("m", [_o("replace < with <= in f", "TIMEOUT")], [_e("replace < with <= in f")])["ok"])

    def test_an_unviable_mutant_is_counted_and_never_a_survivor(self):
        ms = [_o("replace f -> u8 with 0", "UNVIABLE")]; self.assertTrue(judge("m", ms, [])["ok"]); self.assertEqual(tally(ms)["UNVIABLE"], 1)

    def test_identical_mutants_need_their_count(self):
        two = [_o("replace - with + in f", "SURVIVED"), _o("replace - with + in f", "SURVIVED")]
        self.assertFalse(judge("m", two, [_e("replace - with + in f")])["ok"])           # one entry says 1, two survive
        self.assertTrue(judge("m", two, [_e("replace - with + in f", count=2)])["ok"])
        self.assertFalse(judge("m", two[:1], [_e("replace - with + in f", count=2)])["ok"])

    def test_an_entry_of_another_module_is_not_judged(self):
        self.assertTrue(judge("m", [], [_e("replace < with <= in f", module="other")])["ok"])

    def test_a_survivor_in_another_file_is_not_covered_by_a_listed_text(self):
        self.assertFalse(judge("m", [_o("replace < with <= in f", "SURVIVED", f="node/y.rs")], [_e("replace < with <= in f")])["ok"])

    def test_outcomes_json_is_read_and_scoped(self):
        oc = {"outcomes": [{"scenario": "Baseline", "summary": "Success"},
                           {"scenario": {"Mutant": {"name": "node/x.rs:3:9: replace a::check_it with ()", "file": "node/x.rs"}}, "summary": "MissedMutant"},
                           {"scenario": {"Mutant": {"name": "node/x.rs:7:9: replace a::other with ()", "file": "node/x.rs"}}, "summary": "CaughtMutant"},
                           {"scenario": {"Mutant": {"name": "node/x.rs:8:9: replace a::gone -> u8 with 1", "file": "node/x.rs"}}, "summary": "Unviable"},
                           {"scenario": {"Mutant": {"name": "node/x.rs:9:9: replace a::hang with ()", "file": "node/x.rs"}}, "summary": "Timeout"}]}
        ms = parse_outcomes(oc); self.assertEqual([m["status"] for m in ms], ["SURVIVED", "KILLED", "UNVIABLE", "TIMEOUT"])
        self.assertEqual([m["text"] for m in parse_outcomes(oc, r"::check_it")], ["replace a::check_it with ()"])
        with self.assertRaises(ValueError): parse_outcomes({"outcomes": [{"scenario": {"Mutant": {"name": "x:1:1: y", "file": "x"}}, "summary": "Strange"}]})

    def test_the_committed_list_is_well_formed(self):
        for e in load_expected():
            self.assertIn(e.get("module"), MODULES, e); self.assertTrue(e.get("file") and e.get("mutant") and str(e.get("reason", "")).strip(), e)
            if e.get("signed_by"): self.assertTrue(str(e.get("date", "")).strip(), e)


if __name__ == "__main__":
    sys.exit(main())
