#!/usr/bin/env python3
"""Story 16.29 T4 (D-823): the night re-measure of the RandomX verify cost the time-budget relations are pinned to.

Runs `bench/randomx_verify`'s bench (the `randomx_verify_bench` example of tari_core) COLD on the machine it is on and compares each measured p99 with its
`MEASURED_RX_*` pin in `node/applications/agc_node/src/time_budgets.rs`. Exit 1, naming the figure, when a p99 is

    above the pin x 1.25   the machine got slower than the budgets were read against: a relation may now be red, re-run `cargo test -p agc_node --lib time_budget_`
    below the pin / 2      a faster machine must not re-pin silently: a person reads the new figure, commits a results file, and moves the pin

Exit 0 when every figure is inside [pin / 2, pin x 1.25]; 2 when the bench could not run. Run on a quiet machine (no build, no node). The continuous runner of
D-823 (planned as Story 16.33) calls this script when it exists.

    python3 node/scripts/time_budget_drift.py                 build (if needed) and run the bench
    python3 node/scripts/time_budget_drift.py --from FILE     compare the `RX ...` lines of FILE instead of running the bench
    python3 node/scripts/time_budget_drift.py --pins-scale X  (a test of the script) multiply every pin by X before comparing
"""
import os, re, subprocess, sys

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
SRC = os.path.join(REPO, "node/applications/agc_node/src/time_budgets.rs")
UP, DOWN = 1.25, 0.5
BUILD_TIMEOUT_S, RUN_TIMEOUT_S = 3600, 600
# (the profile and key in the bench's `RX` line, the pin constant)
FIGURES = [
    ("nojit", "hash_p99_us", "MEASURED_RX_LIGHT_HASH_NOJIT_US"),
    ("nojit", "build_p99_us", "MEASURED_RX_VM_BUILD_NOJIT_US"),
    ("jit", "hash_p99_us", "MEASURED_RX_LIGHT_HASH_JIT_US"),
    ("jit", "build_p99_us", "MEASURED_RX_VM_BUILD_JIT_US"),
]


def pins():
    text = open(SRC).read()
    out = {}
    for _, _, name in FIGURES:
        m = re.search(rf"pub const {name}: u64 = ([0-9_]+);", text)
        if not m:
            sys.exit(f"time_budget_drift: {name} not found in {SRC}")
        out[name] = int(m.group(1).replace("_", ""))
    return out


def run_bench():
    node = os.path.join(REPO, "node")
    exe = os.path.join(node, "target/release/examples/randomx_verify_bench")
    env = dict(os.environ)
    try:
        b = subprocess.run(["cargo", "build", "--release", "-p", "tari_core", "--example", "randomx_verify_bench"], cwd=node, env=env,
                           stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=BUILD_TIMEOUT_S)
    except subprocess.TimeoutExpired:
        print(f"time_budget_drift: the build timed out after {BUILD_TIMEOUT_S} s")
        sys.exit(2)
    if b.returncode != 0 or not os.path.exists(exe):
        print(b.stdout[-2000:])
        sys.exit(2)
    try:
        r = subprocess.run([exe], cwd=node, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, timeout=RUN_TIMEOUT_S)
    except subprocess.TimeoutExpired:
        print(f"time_budget_drift: the bench timed out after {RUN_TIMEOUT_S} s")
        sys.exit(2)
    if r.returncode != 0:
        print(r.stdout, r.stderr)
        sys.exit(2)
    return r.stdout


def parse(text):
    """The slowest p99 of each (profile, key) among the `RX` lines."""
    got = {}
    for line in text.splitlines():
        if not line.startswith("RX "):
            continue
        pm = re.search(r"profile=(\w+)", line)
        if not pm:
            print(f"time_budget_drift: an RX line without a profile: {line}")
            sys.exit(2)
        prof = pm.group(1)
        for key in ("hash_p99_us", "build_p99_us"):
            km = re.search(rf"{key}=(\d+)", line)
            if not km:
                print(f"time_budget_drift: an RX line without {key}: {line}")
                sys.exit(2)
            v = int(km.group(1))
            got[(prof, key)] = max(got.get((prof, key), 0), v)
    return got


def main():
    args = sys.argv[1:]
    def value(flag):
        i = args.index(flag)
        if i + 1 >= len(args):
            print(f"time_budget_drift: {flag} needs an argument")
            sys.exit(2)
        return args[i + 1]

    scale = 1.0
    if "--pins-scale" in args:
        try:
            scale = float(value("--pins-scale"))
        except ValueError:
            print("time_budget_drift: --pins-scale needs a number")
            sys.exit(2)
    if "--from" in args:
        try:
            text = open(value("--from")).read()
        except OSError as e:
            print(f"time_budget_drift: cannot read the --from file: {e}")
            sys.exit(2)
    else:
        text = run_bench()
    got = parse(text)
    pin = pins()
    bad = 0
    for prof, key, name in FIGURES:
        if (prof, key) not in got:
            print(f"ERROR: the bench printed no {prof} {key}")
            bad += 1
            continue
        p, m = pin[name] * scale, got[(prof, key)]
        if m > p * UP:
            verdict = f"DRIFT UP: {m} us is above the pin {p:.0f} us x {UP} ({name})"
        elif m < p * DOWN:
            verdict = f"DRIFT DOWN: {m} us is below the pin {p:.0f} us / 2 ({name}): a faster machine does not re-pin silently"
        else:
            verdict = f"ok: {m} us within [{p * DOWN:.0f}, {p * UP:.0f}] of the pin {p:.0f} us ({name})"
        if verdict.startswith("DRIFT"):
            bad += 1
        print(f"{prof:6s} {key:13s} {verdict}")
    print("time_budget_drift:", "FAIL" if bad else "ok")
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
