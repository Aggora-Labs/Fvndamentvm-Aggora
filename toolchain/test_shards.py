#!/usr/bin/env python3
"""Run one crate's lib tests as K shards in parallel: each shard is ONE process of the test binary run with --test-threads=1, so tests in a shard
keep today's serial semantics and share their in-process fixtures (RandomX caches, the pruning chain), while shards run side by side.
Every test is in exactly one shard (checked). With --machine 2/3 the tests are planned for three machines of K shards each, and this one runs the
second machine's shards: the plan depends only on the test names and the weights, so every machine makes the same one.
With --skip-over 10 the tests that --weights records as longer than 10 seconds are left out and counted: CI's quick run, never the full one. A test
the file does not know always runs.
Usage: test_shards.py <out_dir> [--shards 4] [--machine 1/1] [--weights timings.json] [--skip-over SECONDS] [--package tari_core]"""
import argparse, collections, json, os, re, subprocess, sys, time
from pathlib import Path
ROOT = Path(__file__).resolve().parents[1]   # the checkout this tool lives in (the laptop or the server)
PKG_DIR = {"tari_core": "node/base_layer/core", "agc_node": "node/applications/agc_node"}
ap = argparse.ArgumentParser(); ap.add_argument("out"); ap.add_argument("--shards", type=int, default=4)
ap.add_argument("--weights"); ap.add_argument("--package", default="tari_core")
ap.add_argument("--machine", default="1/1"); ap.add_argument("--skip-over", type=float, default=0); a = ap.parse_args()
if a.skip_over and not a.weights: sys.exit("--skip-over needs --weights")
machine, machines = map(int, a.machine.split("/"))
if not 1 <= machine <= machines: sys.exit(f"--machine {a.machine}: the first number is from 1 to the second")
out = Path(a.out); out.mkdir(parents=True, exist_ok=True)
env = {**os.environ, "RUSTUP_TOOLCHAIN": "1.95.0"}
t0 = time.time()
b = subprocess.run(["cargo", "test", "--locked", "--release", "-p", a.package, "--lib", "--no-run", "--message-format=json"], cwd=ROOT / "node", env=env, capture_output=True, text=True)
binary = None
for line in b.stdout.splitlines():
    try: m = json.loads(line)
    except ValueError: continue
    if m.get("reason") == "compiler-artifact" and m.get("executable") and m["target"]["name"] == a.package and m.get("profile", {}).get("test"):
        binary = m["executable"]
if not binary: sys.exit("no test binary: " + b.stderr[-800:])
build_s = time.time() - t0
cwd = ROOT / PKG_DIR[a.package]
renv = {**env, "CARGO_MANIFEST_DIR": str(cwd), "RUSTC_BOOTSTRAP": "1"}
names = [l[:-6] for l in subprocess.run([binary, "--list"], cwd=cwd, env=renv, capture_output=True, text=True).stdout.splitlines() if l.endswith(": test")]
def group(n):   # tests that share fixtures stay together: the module
    n2 = n.replace("chain_storage::agc_state::tests::", "S::"); p = n2.split("::")
    return "::".join(p[:3]) if p[0] == "S" and len(p) > 2 and p[1] in ("awards", "foundation_payment") else "::".join(p[:2])
w = json.load(open(a.weights)) if a.weights else {}
slow = [n for n in names if a.skip_over and w.get(n, 0) > a.skip_over]; names = [n for n in names if n not in set(slow)]
if slow: print(f"QUICK RUN: {len(slow)} tests recorded as longer than {a.skip_over:g} s are left to the full run", flush=True)
gw = collections.defaultdict(float); members = collections.defaultdict(list)
for n in names: g = group(n); members[g].append(n); gw[g] += w.get(n, 1.0)
total = a.shards * machines; even = sum(gw.values()) / total
# A group longer than an even share is cut into pieces of at most that share. A shared fixture is read-only and built once per process, so a cut
# costs one more build of it and changes no test.
for g in [g for g in sorted(gw) if gw[g] > even and len(members[g]) > 1]:
    pieces = [[]]; size = 0.0
    for n in sorted(members.pop(g), key=lambda n: (-w.get(n, 1.0), n)):
        if pieces[-1] and size + w.get(n, 1.0) > even: pieces.append([]); size = 0.0
        pieces[-1].append(n); size += w.get(n, 1.0)
    del gw[g]
    for i, piece in enumerate(pieces): members[f"{g}#{i}"] = piece; gw[f"{g}#{i}"] = sum(w.get(n, 1.0) for n in piece)
shards = [[] for _ in range(total)]; load = [0.0] * total
for g in sorted(gw, key=lambda g: (-gw[g], g)):
    i = load.index(min(load)); shards[i] += members[g]; load[i] += gw[g]
assert sorted(sum(shards, [])) == sorted(names) and len(set(names)) == len(names), "shards must cover every test exactly once"
all_names = len(names)
shards, load = shards[machine - 1::machines], load[machine - 1::machines]; names = sum(shards, [])
print(f"binary {binary}\n{all_names} tests, {len(names)} of them on machine {a.machine}, build {build_s:.0f}s, planned loads {[round(x) for x in load]}", flush=True)
procs = []; t1 = time.time()
for i, s in enumerate(shards):
    # libtest's JSON events on stdout, the tests' own stderr apart: a test that logs mid-line can no longer split a result line (run 1 parsed 1,816 of 1,822)
    f = open(out / f"shard{i}.jsonl", "w"); fe = open(out / f"shard{i}.stderr.log", "w")
    procs.append((subprocess.Popen([binary, "--test-threads=1", "-Z", "unstable-options", "--format", "json", "--report-time", "--exact", *s], cwd=cwd, env=renv, stdout=f, stderr=fe), time.time(), (f, fe)))
walls = []
for p, st, fs in procs: p.wait(); walls.append(time.time() - st); [x.close() for x in fs]
wall = time.time() - t1
timings = {}; tot = collections.Counter(); failed = []; suite = collections.Counter(); passed_names = []
EV = {"ok": "ok", "failed": "FAILED", "ignored": "ignored"}
for i in range(a.shards):
    for l in open(out / f"shard{i}.jsonl", errors="replace"):
        try: e = json.loads(l)
        except ValueError: continue
        if e.get("type") == "test" and e.get("event") in EV:
            tot[EV[e["event"]]] += 1
            if e.get("exec_time") is not None: timings[e["name"]] = float(e["exec_time"])
            if e["event"] == "failed": failed.append(e["name"])
            if e["event"] == "ok": passed_names.append(e["name"])
        elif e.get("type") == "suite" and e.get("event") in ("ok", "failed"):
            for k in ("passed", "failed", "ignored"): suite[k] += int(e.get(k, 0))
assert (tot["ok"], tot["FAILED"], tot["ignored"]) == (suite["passed"], suite["failed"], suite["ignored"]), f"per-test events {dict(tot)} disagree with the suite totals {dict(suite)}"
json.dump(sorted(passed_names), open(out / "passed.json", "w"))
json.dump(timings, open(out / "timings.json", "w"))
# For toolchain/update_timings.py: every test that took, or is recorded as taking, half a second or more. And a loud line when the record is out of date.
print("TIMINGS " + json.dumps({n: round(t, 2) for n, t in sorted(timings.items()) if max(t, w.get(n, 0)) >= 0.5}), flush=True)
late = sorted((n for n in timings if w and timings[n] > w.get(n, 1.0) + 10), key=lambda n: -timings[n])
if late: print(f"SLOWER THAN RECORDED by more than 10 s: {len(late)} tests, {', '.join(f'{n} {timings[n]:.0f} s' for n in late[:10])}. Update the times: toolchain/update_timings.py", flush=True)
shard_sum = []
for s in shards: shard_sum.append(round(sum(timings.get(n, 0) for n in s)))
res = {"tests": len(names), "machine": a.machine, "tests_on_all_machines": all_names, "left_to_the_full_run": len(slow), "passed": tot["ok"], "failed": tot["FAILED"], "ignored": tot["ignored"], "wall_s": round(wall), "build_s": round(build_s),
       "shard_wall_s": [round(x) for x in walls], "shard_test_s": shard_sum, "rc": [p.returncode for p, _, _ in procs], "failed_tests": failed, "sum_test_s": round(sum(timings.values()))}
json.dump(res, open(out / "result.json", "w"), indent=1); print(json.dumps(res), flush=True)
# Fail like `cargo test` does, so CI can use this in its place (D-838): a failed test, a part that did not exit 0, or no test run at all.
if sum(tot.values()) != len(names): sys.exit(f"shards: {len(names)} tests planned, {sum(tot.values())} reported")
if res["failed"] or any(rc != 0 for rc in res["rc"]) or not res["passed"]: sys.exit(f"shards: {res['failed']} failed, part exit codes {res['rc']}")
