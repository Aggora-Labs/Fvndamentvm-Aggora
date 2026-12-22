#!/usr/bin/env python3
"""Story 22.28: the scripted aggora.org at three volumes and two release timings, over many seeds. [RESEARCH-GRADE] [CANDIDATE]

  python3 run_colluder.py --out ../../testnet/results/story-22-28 [--volumes 100,1000,10000] [--workers 8]

One JSON per cell (volume, timing) under <out>/cells/, rewritten as seeds finish, so a stopped run keeps what it measured.
`report_colluder.py` turns the cells into <out>/REPORT.md.
"""
import argparse
import json
import math
import multiprocessing
import os
import sys
import time

import harness  # puts bench/linkage_observer and bench/traffic_profiles on the path
import colluder
import profiles
from ktable import load_k_table
from run_volumes import MIN_SEEDS, TARGET_POOLED, add_counts  # 22.24's, reused

CANNOT_SHOW = (
    "WHAT THIS DOES NOT SHOW: the profiles are assumptions written by the project; a real social layer may know more (its own logs, the "
    "network layer) or less; real payees behave differently; the colluder is a model with the joins written here, and a better one may "
    "do more; nothing here is a guarantee of privacy; no privacy claim leaves this story (22.29a/b write the sentences, and Ege reads "
    "the figures before any sentence quotes one). aggora.org's own security is out of scope (D-802). [RESEARCH-GRADE] [CANDIDATE]; "
    "nothing here clears I-9."
)
VOLUMES = (100, 1000, 10000)


def releases_per_epoch(volume):
    """How many release notes 22.20's profile makes in an epoch (counted from the profile, not restated)."""
    import random
    prof = harness.TimedProfile(volume, "spread")
    return sum(1 for kind, _a in prof.public_notes(1, random.Random(0)) if kind == "release")


def seeds_for(volume):
    """Seeds 1..N: at least five, and enough that 22.24's pooled target of payees of one epoch is reached."""
    return list(range(1, max(MIN_SEEDS, math.ceil(TARGET_POOLED / releases_per_epoch(volume))) + 1))


def new_cell(volume, timing, seeds):
    return dict(cannot_show=CANNOT_SHOW, volume=volume, timing=timing, epochs=harness.EPOCHS, last_epoch=harness.EPOCHS - 1, age_published=harness.PUBLISH_AGE,
                knowledge_fields={k: sorted(v) for k, v in colluder.ALLOWED.items()}, seeds_planned=list(seeds), seeds_done=[],
                totals={}, per_seed={})


def add_seed(cell, seed, rows):
    add_counts(cell["totals"], rows)
    cell["seeds_done"] = sorted(cell["seeds_done"] + [seed])
    cell["per_seed"][str(seed)] = {str(e): [r["payees"], r["reached"]] for e, r in rows.items()}


def cell_path(out, volume, timing):
    return os.path.join(out, "cells", f"{timing}_{volume}.json")


def save(out, cell):
    path = cell_path(out, cell["volume"], cell["timing"])
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".tmp", "w") as f:
        json.dump(cell, f, separators=(",", ":"), sort_keys=True)
        f.write("\n")
    os.replace(path + ".tmp", path)


_W = {}


def _task(task):
    volume, timing, seed = task
    if not _W:
        _W["kt"], _W["pops"] = load_k_table(), profiles.load_populations()
    t0 = time.time()
    rows = harness.measure(harness.make_world(volume, timing, seed, _W["kt"], _W["pops"]), timing, _W["kt"], seed)
    return task, rows, time.time() - t0


def run(volumes, out, workers, log):
    for volume in volumes:
        seeds = seeds_for(volume)
        cells = {t: new_cell(volume, t, seeds) for t in harness.TIMINGS}
        tasks = [(volume, t, s) for s in seeds for t in harness.TIMINGS]
        t0, last_save = time.time(), 0.0
        with multiprocessing.Pool(workers) as pool:
            for n, ((_v, timing, seed), rows, secs) in enumerate(pool.imap_unordered(_task, tasks), 1):
                add_seed(cells[timing], seed, rows)
                if volume >= 10000 or time.time() - last_save > 5:
                    for c in cells.values():
                        if c["seeds_done"]:
                            save(out, c)
                    last_save = time.time()
                if volume >= 10000 or n % 200 == 0:
                    log(f"volume {volume}: {timing} seed {seed} done in {secs:.1f} s ({n}/{len(tasks)})")
        for c in cells.values():
            save(out, c)
        log(f"volume {volume}: all {len(seeds)} seeds of both timings, {time.time() - t0:.0f} s wall")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    ap.add_argument("--volumes", default=",".join(map(str, VOLUMES)))
    ap.add_argument("--workers", type=int, default=8)
    a = ap.parse_args(argv)
    volumes = [int(v) for v in a.volumes.split(",")]
    if a.workers < 1 or min(volumes) < 1:
        ap.error("--workers and every volume must be at least 1")
    clash = [p for v in volumes for t in harness.TIMINGS if os.path.exists(p := cell_path(a.out, v, t))]
    if clash:
        ap.error(f"{clash[0]} exists ({len(clash)} such cells); a run would overwrite them: give a new --out")
    os.makedirs(a.out, exist_ok=True)

    def log(msg):
        line = f"{time.strftime('%Y-%m-%d %H:%M:%S')} {msg}"
        print(line, flush=True)
        with open(os.path.join(a.out, "run.log"), "a") as f:
            f.write(line + "\n")

    log(f"story 22.28: volumes {volumes}, timings {harness.TIMINGS}, {a.workers} workers")
    run(volumes, a.out, a.workers, log)


if __name__ == "__main__":
    sys.exit(main())
