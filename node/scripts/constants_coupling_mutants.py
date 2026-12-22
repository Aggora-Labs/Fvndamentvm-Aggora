#!/usr/bin/env python3
"""Story 16.5 (category 05, DW-830): the mutation check of the constants-coupling net. Run BY HAND, not by CI.

A limit derived from a constant that moved under it is DW-830. This script moves each coupled constant by one, in a SCRATCH COPY of the repository (never
the tracked tree), runs only the tests that are meant to catch it, and prints one row each:

    KILLED by <test>                      a named coupling test went red
    BUILD-FAIL (compile-time assert)      the copy did not compile (a `const _: () = assert!` caught it)
    SURVIVED                              nothing went red

Two stages, cheapest first (a mutant killed in stage 1 never reaches stage 2), and a third that only the TIME constants use (Story 16.29, D-823):
  1. `reference/phase1-math`: `cargo test --release --test constants_coupling` (the `coupling_` tests: the pin table, the relations, the lifetime maxima).
  2. the node: `cargo test --release -p tari_core --lib -- --test-threads=1 story_16_5_` (the largest legal item through the state, the frames, the node-side
     pins and the differential against the model). Slow (a rebuild of tari_core, about three minutes, and the differential's minute).

  3. `agc_node`'s time budgets: `cargo test --release -p agc_node --lib -- --test-threads=1 time_budget_` (`node/applications/agc_node/src/time_budgets.rs`
     and the `time_budget_r2_*` test). The TIME_CONSTANTS rows run ONLY this stage (no model or `tari_core` test reads them). A mutant that breaks one of its
     `const` assertions is a BUILD-FAIL, one that breaks a relation is KILLED by the `time_budget_*` test's name. "past-bound" rows move the constant to the
     first value that must turn a relation red; the `-1` rows are the unit step, which the stated margins deliberately absorb (see EXPECTED_SURVIVORS).

Every constant not on `EXPECTED_SURVIVORS` that SURVIVES makes the script exit non-zero; so does an expected survivor that is killed.

    python3 node/scripts/constants_coupling_mutants.py <scratch-root>              run everything
    python3 node/scripts/constants_coupling_mutants.py <scratch-root> --list       list the mutants
    python3 node/scripts/constants_coupling_mutants.py <scratch-root> --dry-run    check every mutation applies exactly once (in the copy)
    python3 node/scripts/constants_coupling_mutants.py <scratch-root> ID [ID ...]  only these (an ID is `NAME+1` or `NAME-1`)

The copy is `<scratch-root>/repo` (made on first use, refreshed by `rsync` and RESET before every mutant); cargo's target directories are
`<scratch-root>/target-phase1` and `<scratch-root>/target-node`, outside both trees. Never point the scratch copy at the repository's own `node/target`
(cargo would link the other tree's artifacts). Node build recipe: `LIBRARY_PATH=$HOME/miniconda3/lib` (sqlite), no `LD_LIBRARY_PATH` (protoc).
`[CANDIDATE]`: a passing mutation check is evidence about the TESTS, not about the constants.
"""
import os, re, shutil, subprocess, sys, time

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
LIB = "reference/phase1-math/src/lib.rs"
FOUNDATION = "node/base_layer/core/src/chain_storage/foundation.rs"
RPC = "node/comms/core/src/protocol/rpc/mod.rs"
SHARED = "constants/src/lib.rs"  # Story 21.35: the root window's one definition (the node re-exports it)
STATE = "node/base_layer/core/src/chain_storage/agc_state/mod.rs"
CONSENSUS = "node/base_layer/transaction_components/src/consensus/consensus_constants.rs"

# (constant, file, the exact line, [(delta label, the line with the constant moved by that delta)])
def lib(name, ty, value, plus, minus):
    return (name, LIB, f"pub const {name}: {ty} = {value};", [("+1", f"pub const {name}: {ty} = {plus};"), ("-1", f"pub const {name}: {ty} = {minus};")])

CONSTANTS = [
    lib("MEDIAN_FLOOR_BYTES", "u128", "27_230", "27_231", "27_229"),
    # The ceiling is a power of two: the "delta" is the exponent.
    lib("BLOCK_CEILING_BYTES", "u128", "1 << 25", "1 << 26", "1 << 24"),
    lib("M3_BLOCK_SHARE_PERCENT", "u128", "5", "6", "4"),
    lib("M3_BLOCK_FLOOR_BYTES", "u128", "32_768", "32_769", "32_767"),
    lib("MAX_AWARDS_PER_BLOCK", "usize", "32", "33", "31"),
    lib("MAX_AWARDS_PER_CITY_PER_BLOCK", "usize", "2", "3", "1"),
    lib("MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK", "usize", "8", "9", "7"),
    lib("FOUNDATION_MAX_PAYMENTS_PER_BLOCK", "usize", "1", "2", "0"),
    lib("TERM_CHUNK_MAX_BYTES", "usize", "4096", "4097", "4095"),
    lib("TERM_SEAL_MAX_BYTES", "usize", "24_576", "24_577", "24_575"),
    lib("TERM_CHUNKS_PER_BLOCK", "usize", "2", "3", "1"),
    lib("TERM_MAX_CHUNKS", "u32", "256", "257", "255"),
    lib("REMOVAL_REASON_MAX_BYTES", "usize", "256", "257", "255"),
    # Story 1.25 (the 60 s target): every figure it moved that a coupling test pins, one unit each way. Stage 1 sees the model's, stage 2 the node's.
    lib("TAIL_REWARD", "u128", "300 * COIN", "300 * COIN + 1", "300 * COIN - 1"),
    lib("EMISSION_SHIFT", "u32", "22", "23", "21"),
    lib("BLOCKS_PER_YEAR", "u64", "525_600", "525_601", "525_599"),
    lib("BLOCKS_PER_EPOCH", "u64", "43_200", "43_201", "43_199"),
    lib("SHORT_WINDOW_BLOCKS", "u64", "200", "201", "199"),
    lib("LONG_WINDOW_BLOCKS", "u64", "525_600", "525_601", "525_599"),
    ("ROOT_WINDOW_LEN", SHARED, "pub const ROOT_WINDOW_LEN: u64 = 200;",
     [("+1", "pub const ROOT_WINDOW_LEN: u64 = 201;"), ("-1", "pub const ROOT_WINDOW_LEN: u64 = 199;")]),
    ("MAX_REWIND_DEPTH", STATE, "pub const MAX_REWIND_DEPTH: u64 = 1_440;",
     [("+1", "pub const MAX_REWIND_DEPTH: u64 = 1_441;"), ("-1", "pub const MAX_REWIND_DEPTH: u64 = 1_439;")]),
    ("AGC_TARGET_BLOCK_TIME", CONSENSUS, "pub const AGC_TARGET_BLOCK_TIME: u64 = 60;",
     [("+1", "pub const AGC_TARGET_BLOCK_TIME: u64 = 61;"), ("-1", "pub const AGC_TARGET_BLOCK_TIME: u64 = 59;")]),
    ("FOUNDATION_PURPOSE_MAX_BYTES", FOUNDATION, "pub const FOUNDATION_PURPOSE_MAX_BYTES: usize = 256;",
     [("+1", "pub const FOUNDATION_PURPOSE_MAX_BYTES: usize = 257;"), ("-1", "pub const FOUNDATION_PURPOSE_MAX_BYTES: usize = 255;")]),
    ("RPC_MAX_FRAME_SIZE", RPC, "pub const RPC_MAX_FRAME_SIZE: usize = 6 * 1024 * 1024; // 6 MiB",
     [("+1", "pub const RPC_MAX_FRAME_SIZE: usize = 6 * 1024 * 1024 + 1; // 6 MiB"), ("-1", "pub const RPC_MAX_FRAME_SIZE: usize = 6 * 1024 * 1024 - 1; // 6 MiB")]),
]

# Story 16.29: the time constants (stage 3 only). Each row is (name, file, exact line, [(label, mutated line)]).
SYNC = "node/base_layer/core/src/base_node/sync/agc_sync/synchronizer.rs"
GATE = "node/applications/agc_node/src/agc_sync_gate.rs"
RELAY = "node/applications/agc_node/src/agc_relay.rs"
TIME_CONSTANTS = [
    ("HEADER_GATE_CHUNK", SYNC, "pub const HEADER_GATE_CHUNK: u64 = 8;",
     [("=MAX_BRANCH_LEN", "pub const HEADER_GATE_CHUNK: u64 = 1_440;"),   # the code before 523d27dd: the whole batch in one call
      ("=128", "pub const HEADER_GATE_CHUNK: u64 = 128;"),                 # the DW-969 fix as first landed, red at the no-JIT cost
      ("=past-bound", "pub const HEADER_GATE_CHUNK: u64 = 12;")]),         # one past the largest chunk S1 allows (11)
    ("MAX_BRANCH_LEN", STATE, "pub const MAX_BRANCH_LEN: u64 = MAX_REWIND_DEPTH;",
     [("x2", "pub const MAX_BRANCH_LEN: u64 = MAX_REWIND_DEPTH * 2;")]),
    ("ZERO_WORK_LIMIT", GATE, "pub const ZERO_WORK_LIMIT: Duration = Duration::from_secs(15);",
     [("-1s", "pub const ZERO_WORK_LIMIT: Duration = Duration::from_secs(14);"),
      ("past-bound", "pub const ZERO_WORK_LIMIT: Duration = Duration::from_secs(12);")]),   # half of 12 s is under S1's 6.4 s
    ("MAX_IN_FLIGHT_PER_PEER", RELAY, "pub const MAX_IN_FLIGHT_PER_PEER: usize = 4;",
     [("=MAX_CONCURRENT_SENDS", "pub const MAX_IN_FLIGHT_PER_PEER: usize = MAX_CONCURRENT_SENDS;")]),
    ("RETRY_WINDOW", RELAY, "pub const RETRY_WINDOW: Duration = Duration::from_secs(30);",
     [("-1s", "pub const RETRY_WINDOW: Duration = Duration::from_secs(29);"),
      ("past-bound", "pub const RETRY_WINDOW: Duration = Duration::from_secs(20);")]),     # R3 needs 21 s
]
TIME_NAMES = {c[0] for c in TIME_CONSTANTS}
ALL_CONSTANTS = CONSTANTS + TIME_CONSTANTS

# Mutants that legitimately survive every stage, each with its reason (see the Spec Change Logs of Stories 16.5 and 16.29).
EXPECTED_SURVIVORS = {
    "ZERO_WORK_LIMIT-1s": "S1 needs 6.37 s of ZERO_WORK_LIMIT / 2 = 7.5 s: a 1 s cut (half: 0.5 s) is inside the 1.13 s margin by design; `ZERO_WORK_LIMITpast-bound` is the row that must die",
    "RETRY_WINDOW-1s": "R3 needs 21 s of a 30 s window: a 1 s cut is inside the 9 s margin by design; `RETRY_WINDOWpast-bound` is the row that must die",
}

# Anchored to the repository root where it says so. `testnet/scripts` stays: a node test includes two of its scripts (`story_12_30.rs`).
# DW-1085: a node test (`include_str!`) reads `testnet/results/story-16-37/`; excluding all of `testnet/results` left the copy unable to build, so every mutant
# was an ERROR, not a kill (Suite 3 never ran green). rsync takes the FIRST matching rule, so the includes come before the excludes.
COPY_INCLUDES = ["/testnet/results/", "/testnet/results/story-16-37/***"]
COPY_EXCLUDES = ["/.git", "target", "/testnet/results", "/archive/eras/monero", "/archive/eras/aleo", "/security-assessment", "node_modules", "__pycache__"]


def sh(cmd, cwd, env=None, timeout=3600):
    e = dict(os.environ)
    for k, v in (env or {}).items():
        if v is None:
            e.pop(k, None)  # None removes an inherited variable
        else:
            e[k] = v
    try:
        p = subprocess.run(cmd, cwd=cwd, env=e, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=timeout)
    except subprocess.TimeoutExpired:
        return 124, "TIMEOUT"
    return p.returncode, p.stdout


def sync_copy(root):
    dst = os.path.join(root, "repo")
    os.makedirs(dst, exist_ok=True)
    cmd = ["rsync", "-a", "--delete"] + [f"--include={x}" for x in COPY_INCLUDES] + [f"--exclude={x}" for x in COPY_EXCLUDES] + [REPO + "/", dst + "/"]
    code, out = sh(cmd, REPO)
    if code != 0:
        sys.exit(f"rsync failed:\n{out}")
    return dst


def mutants(selected):
    rows = []
    for name, f, old, deltas in ALL_CONSTANTS:
        for label, new in deltas:
            mid = f"{name}{label}"
            if not selected or mid in selected:
                rows.append((mid, name, f, old, new))
    return rows


def apply(copy, f, old, new):
    """Writes the mutation into the copy and returns the ORIGINAL text, always read from the repository (never from the copy, which a killed run may have left mutated)."""
    text = open(os.path.join(REPO, f)).read()
    n = text.count(old)
    if n != 1:
        raise SystemExit(f"{f}: the line to mutate occurs {n} times, not once:\n  {old}")
    open(os.path.join(copy, f), "w").write(text.replace(old, new))
    return text


def reset_all(copy):
    """Every file this script mutates, back to the repository's bytes (a run killed mid-mutant leaves its mutation behind)."""
    for f in {c[1] for c in ALL_CONSTANTS}:
        shutil.copyfile(os.path.join(REPO, f), os.path.join(copy, f))


def failed_tests(out):
    return re.findall(r"^test (\S+) \.\.\. FAILED", out, flags=re.M)


def save_log(root, name, out):
    d = os.path.join(root, "logs")
    os.makedirs(d, exist_ok=True)
    open(os.path.join(d, name + ".log"), "w").write(out)


def build_fail_reason(out):
    """`(True, why)` if the build failed on a compile-time assertion (the mutation broke a `const _: () = assert!`), else `(False, why)`: an environment
    fault (a missing file in the copy, a toolchain problem) must never be counted as a kill."""
    m = re.search(r"^error(\[E\d+\])?: (.*)$", out, flags=re.M)
    why = m.group(2)[:90] if m else "no error line, see the log"
    assertion = bool(re.search(r"evaluation of constant value failed|assertion failed|E0080", out))
    return assertion, why


def stage1(copy, root, mid):
    code, out = sh(["cargo", "test", "--release", "--test", "constants_coupling"], os.path.join(copy, "reference/phase1-math"),
                   {"CARGO_TARGET_DIR": os.path.join(root, "target-phase1")})
    save_log(root, mid + ".stage1", out)
    if code == 0:
        return "survived", None
    if code == 124:
        return "fault", "stage 1 timed out (not a kill)"
    if "could not compile" in out or re.search(r"^error(\[E\d+\])?:", out, flags=re.M):
        # A failing const assertion is a compile error too; a failing TEST prints "FAILED".
        if not failed_tests(out):
            ok, why = build_fail_reason(out)
            return ("build-fail" if ok else "fault"), why
    t = failed_tests(out)
    return "killed", (t[0] if t else "a coupling_ test")


def stage2(copy, root, mid):
    env = {"CARGO_TARGET_DIR": os.path.join(root, "target-node"), "LIBRARY_PATH": "$HOME/miniconda3/lib", "LD_LIBRARY_PATH": None}
    code, out = sh(["cargo", "test", "--release", "-p", "tari_core", "--lib", "--", "--test-threads=1", "story_16_5_"], os.path.join(copy, "node"), env)
    save_log(root, mid + ".stage2", out)
    if code == 0:
        return "survived", None
    if not failed_tests(out):
        ok, why = build_fail_reason(out)
        return ("build-fail" if ok else "fault"), why
    return "killed", failed_tests(out)[0].split("::")[-1]


def stage3(copy, root, mid):
    """Story 16.29: the time-budget relations of `agc_node`. The server (server) has no `LIBRARY_PATH` and builds `--no-default-features`."""
    lib = "$HOME/miniconda3/lib"
    env = {"CARGO_TARGET_DIR": os.path.join(root, "target-node"), "LD_LIBRARY_PATH": None}
    cmd = ["cargo", "test", "--release", "-p", "agc_node", "--lib"]
    if os.path.isdir(lib):
        env["LIBRARY_PATH"] = lib
    else:
        cmd.append("--no-default-features")
    code, out = sh(cmd + ["--", "--test-threads=1", "time_budget_"], os.path.join(copy, "node"), env)
    save_log(root, mid + ".stage3", out)
    if code == 0:
        return "survived", None
    if not failed_tests(out):
        ok, why = build_fail_reason(out)
        return ("build-fail" if ok else "fault"), why
    return "killed", failed_tests(out)[0].split("::")[-1]


def main():
    args = [a for a in sys.argv[1:] if not a.startswith("--")]
    flags = {a for a in sys.argv[1:] if a.startswith("--")}
    if not args:
        sys.exit(__doc__)
    root = os.path.abspath(args[0])
    if os.path.commonpath([root, REPO]) == REPO:
        sys.exit("the scratch root must be OUTSIDE the repository (the tracked tree is never mutated)")
    selected = set(args[1:])
    unknown = selected - {r[0] for r in mutants(set())}
    if unknown:
        sys.exit(f"unknown mutant ids: {sorted(unknown)}")
    rows = mutants(selected)
    if "--list" in flags:
        for mid, name, f, old, new in rows:
            print(f"{mid:45s} {f}")
        return
    os.makedirs(root, exist_ok=True)
    copy = sync_copy(root)
    reset_all(copy)
    # A SIGTERM must run the `finally` that puts the file back.
    import signal
    signal.signal(signal.SIGTERM, lambda *_: sys.exit(143))
    results = []
    bad = 0
    for mid, name, f, old, new in rows:
        original = apply(copy, f, old, new)
        try:
            if "--dry-run" in flags:
                print(f"{mid:45s} applies exactly once")
                continue
            t0 = time.time()
            if name in TIME_NAMES:
                verdict, by = stage3(copy, root, mid)
            else:
                verdict, by = stage1(copy, root, mid)
                if verdict == "survived":
                    verdict, by = stage2(copy, root, mid)
                if verdict == "survived" and name == "MAX_REWIND_DEPTH":
                    verdict, by = stage3(copy, root, mid)
            label = {"killed": f"KILLED by {by}", "build-fail": f"BUILD-FAIL (compile-time assert: {by})",
                     "fault": f"ERROR, NOT A KILL: the build failed for another reason: {by}", "survived": "SURVIVED"}[verdict]
            if verdict == "fault":
                bad += 1
            expected = mid in EXPECTED_SURVIVORS
            if verdict == "survived" and not expected:
                label += "   <-- NOT EXPECTED"
                bad += 1
            if verdict != "survived" and expected:
                label += "   <-- an EXPECTED survivor was killed: update EXPECTED_SURVIVORS"
                bad += 1
            line = f"{name:40s} {mid[len(name):]:3s} {label}  ({time.time() - t0:.0f}s)"
            print(line, flush=True)
            results.append(line)
        finally:
            open(os.path.join(copy, f), "w").write(original)
    if "--dry-run" not in flags:
        print(f"\n{len(results)} mutants, {bad} unexpected")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
