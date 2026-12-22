#!/usr/bin/env python3
"""Story 16.13: the CPU-hours per target and in total, from the rows `fuzz/run.sh` appends to testnet/results/story-16-13/fuzz-runs.md.

    python3 fuzz/summarize_runs.py [fuzz-runs.md]

One libFuzzer process on one core is one CPU-second per second of wall time, so 'seconds' is CPU time. A clean run is evidence about the inputs tried, not proof (I-9)."""
import collections
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
path = sys.argv[1] if len(sys.argv) > 1 else os.path.join(HERE, "..", "testnet", "results", "story-16-13", "fuzz-runs.md")
secs, execs, runs, bad = collections.OrderedDict(), collections.Counter(), collections.Counter(), []
for line in open(path):
    if not line.startswith("| ") or line.startswith("| target") or line.startswith("|---"):
        continue
    c = [x.strip() for x in line.strip().strip("|").split("|")]
    name, s, e, rc = c[0], int(c[2]), c[3], c[6]
    secs[name] = secs.get(name, 0) + s
    execs[name] += int(e) if e.isdigit() else 0
    runs[name] += 1
    if rc != "0":
        bad.append(name)
print("| target | runs | CPU seconds | CPU minutes | executions |\n|---|---|---|---|---|")
for n, s in secs.items():
    print(f"| {n} | {runs[n]} | {s} | {s / 60:.1f} | {execs[n]:,} |")
total = sum(secs.values())
print(f"| **total** | {sum(runs.values())} | **{total}** | {total / 60:.1f} | {sum(execs.values()):,} |")
print(f"\n**{total / 3600:.2f} CPU-hours in all, over {len(secs)} targets.** Runs that exited non-zero: {', '.join(bad) if bad else 'none'}.")
print("A clean run is evidence about the inputs tried, not proof that a decoder is robust (I-9; `[CANDIDATE]`).")
