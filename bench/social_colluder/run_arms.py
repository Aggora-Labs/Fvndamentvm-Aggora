#!/usr/bin/env python3
"""Story 22.13 (D-906 item 3, the measurement only): the three arms (and Jean's condition) at three volumes, over many seeds. [RESEARCH-GRADE] [CANDIDATE]

  python3 run_arms.py --out ../../testnet/results/story-22-13 [--volumes 100,1000,10000] [--workers 8]

One JSON per cell `(timing, volume, activity, equal_share, arm[, partner_min_share])` under <out>/cells/, rewritten as seeds finish so a stopped run keeps what it
measured, plus per volume and timing one REGRESSION cell (`regress_*`): 22.28's own world, harness and committed seeds with the age PUBLISHED (the pre-24.7a
reading), to show that the extended harness still gives 22.28's figures. The arms run on the same seeds, so a seed is a paired comparison. The run refuses to
overwrite a cell. `report_arms.py` turns the cells into REPORT.md.

THE ARMS ARE MODELLED POLICIES OF A WALLET NOBODY HAS BUILT: every "after" figure here is MODELLED and labelled so.
"""
import argparse
import json
import math
import multiprocessing
import os
import sys
import time

import run_colluder as rc            # 22.28's: seeds_for, CANNOT_SHOW; puts bench/linkage_observer and bench/traffic_profiles on the path
import harness
import harness_arms
import standing
import profiles
from ktable import load_k_table
from run_volumes import add_counts

CANNOT_SHOW = rc.CANNOT_SHOW + (
    " THE ARMS ARE POLICIES OF A WALLET NOBODY HAS BUILT, so every figure of arm (a), (b) or (b-strict) is MODELLED; the persons, the activity levels, the "
    "partner threshold, the equal stage amounts and the sweep share are assumptions written by this story; a worker with several releases, several wallets or an "
    "address other than the sweep's is not modelled; no design is chosen and no privacy claim leaves this story."
)
VOLUMES = rc.VOLUMES
PARAMETERS = dict(
    activity=dict(values=standing.ACTIVITIES, meaning="persons per payment an epoch: about 5 payments a person an epoch (0.2), or about 1 in 2 epochs (2.0)"),
    equal_share=dict(values=standing.EQUAL_SHARES, meaning="the share of releases whose amount is one of STAGE_AMOUNTS_AGC"),
    STAGE_AMOUNTS_AGC=dict(values=standing.STAGE_AMOUNTS_AGC, meaning="the equal stage amounts, in AGC"),
    partner_min_share=dict(values=(standing.PARTNER_MIN_SHARE,) + standing.PARTNER_SENSITIVITY,
                           meaning="arm (a): a partner is worth at least this share of the release (0.25 everywhere; 0.1 and 1.0 for activity 2.0, equal_share 0.0, arm (a))"),
    sweep_share=dict(values=(standing.SWEEP_SHARE,), meaning="22.20's: the share of workers whose wallet sweeps the release"),
)


def cell_name(timing, volume, activity, equal_share, arm, partner=standing.PARTNER_MIN_SHARE):
    base = f"{timing}_{volume}_act{activity}_eq{equal_share}_{arm}"
    return base if partner == standing.PARTNER_MIN_SHARE else f"{base}_p{partner}"


def cell_path(out, name):
    return os.path.join(out, "cells", f"{name}.json")


def variants(activity, equal_share):
    """The (arm, partner_min_share) pairs run for one (activity, equal_share): the four arms; plus arm (a) at the two sensitivities for activity 2.0, equal 0.0."""
    v = [(arm, standing.PARTNER_MIN_SHARE) for arm in standing.ARMS]
    if activity == 2.0 and equal_share == 0.0:
        v += [("a", p) for p in standing.PARTNER_SENSITIVITY]
    return v


def families():
    """Every (timing, activity, equal_share) cell family; each has `variants` cells."""
    return [(t, a, q) for t in standing.TIMINGS for a in standing.ACTIVITIES for q in standing.EQUAL_SHARES]


def new_cell(volume, timing, activity, equal_share, arm, partner, seeds):
    return dict(cannot_show=CANNOT_SHOW, volume=volume, timing=timing, activity=activity, equal_share=equal_share, arm=arm, partner_min_share=partner,
                epochs=standing.EPOCHS, last_epoch=standing.EPOCHS - 1, age_published=False, parameters={k: list(v["values"]) for k, v in PARAMETERS.items()},
                seeds_planned=list(seeds), seeds_done=[], totals={}, per_seed={}, kind="arm")


def new_regression_cell(volume, timing, seeds):
    cell = rc.new_cell(volume, timing, seeds)
    cell.update(age_published=True, kind="regression", cannot_show=CANNOT_SHOW)
    return cell


def add_seed(cell, seed, rows):
    """Sum a seed's raw counts into the cell; `per_seed` keeps, per epoch of the release, [payees, named reached] of each group for the spread of the seeds."""
    add_counts(cell["totals"], rows)
    cell["seeds_done"] = sorted(cell["seeds_done"] + [seed])
    cell["per_seed"][str(seed)] = {str(e): {g: [r[g]["payees"], r[g]["named_reached"]] for g in harness_arms.GROUPS} for e, r in rows.items()}


def add_regression_seed(cell, seed, rows):
    rc.add_seed(cell, seed, rows)


def save(out, name, cell):
    path = cell_path(out, name)
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".tmp", "w") as f:
        json.dump(cell, f, separators=(",", ":"), sort_keys=True)
        f.write("\n")
    os.replace(path + ".tmp", path)


_W = {}


def _init():
    if not _W:
        _W["kt"], _W["pops"] = load_k_table(), profiles.load_populations()


def _task(task):
    """(volume, timing, activity, equal_share, seed) -> every arm's raw counts on that one seed; or a regression task (volume, timing, seed)."""
    _init()
    t0 = time.time()
    if len(task) == 3:
        volume, timing, seed = task
        return task, {"regress": harness_arms.regression(volume, timing, seed, _W["kt"], _W["pops"])}, time.time() - t0
    volume, timing, activity, equal_share, seed = task
    out = {}
    for arm, partner in variants(activity, equal_share):
        world = standing.generate_standing(volume, timing, arm, seed, _W["kt"], _W["pops"], activity, equal_share, partner)
        out[cell_name(timing, volume, activity, equal_share, arm, partner)] = harness_arms.measure_arm(world, timing, _W["kt"], seed)
        del world
    return task, out, time.time() - t0


def run(volumes, out, workers, log, seeds_override=None):
    for volume in volumes:
        seeds = seeds_override or rc.seeds_for(volume)
        cells, names = {}, {}
        for timing, activity, equal in families():
            for arm, partner in variants(activity, equal):
                name = cell_name(timing, volume, activity, equal, arm, partner)
                cells[name] = new_cell(volume, timing, activity, equal, arm, partner, seeds)
        for timing in standing.TIMINGS:
            cells[f"regress_{timing}_{volume}"] = new_regression_cell(volume, timing, seeds)
        tasks = [(volume, timing, activity, equal, s) for s in seeds for timing, activity, equal in families()]
        tasks += [(volume, timing, s) for s in seeds for timing in standing.TIMINGS]
        t0, last_save = time.time(), 0.0
        with multiprocessing.Pool(workers, maxtasksperchild=64) as pool:
            for n, (task, res, secs) in enumerate(pool.imap_unordered(_task, tasks), 1):
                seed = task[-1]
                if len(task) == 3:
                    add_regression_seed(cells[f"regress_{task[1]}_{task[0]}"], seed, res["regress"])
                else:
                    for name, rows in res.items():
                        add_seed(cells[name], seed, rows)
                if volume >= 10000 or time.time() - last_save > 20:
                    for name, c in cells.items():
                        if c["seeds_done"]:
                            save(out, name, c)
                    last_save = time.time()
                if volume >= 10000 or n % 100 == 0:
                    log(f"volume {volume}: {task[1:]} done in {secs:.1f} s ({n}/{len(tasks)})")
        for name, c in cells.items():
            save(out, name, c)
        log(f"volume {volume}: {len(seeds)} seeds of {len(cells)} cells, {time.time() - t0:.0f} s wall")


def planned_names(volumes):
    names = []
    for volume in volumes:
        for timing, activity, equal in families():
            names += [cell_name(timing, volume, activity, equal, arm, partner) for arm, partner in variants(activity, equal)]
        names += [f"regress_{timing}_{volume}" for timing in standing.TIMINGS]
    return names


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    ap.add_argument("--volumes", default=",".join(map(str, VOLUMES)))
    ap.add_argument("--workers", type=int, default=8)
    a = ap.parse_args(argv)
    volumes = [int(v) for v in a.volumes.split(",")]
    if a.workers < 1 or min(volumes) < 1:
        ap.error("--workers and every volume must be at least 1")
    clash = [p for n in planned_names(volumes) if os.path.exists(p := cell_path(a.out, n))]
    if clash:
        ap.error(f"{clash[0]} exists ({len(clash)} such cells); a run would overwrite them: give a new --out")
    os.makedirs(a.out, exist_ok=True)

    def log(msg):
        line = f"{time.strftime('%Y-%m-%d %H:%M:%S')} {msg}"
        print(line, flush=True)
        with open(os.path.join(a.out, "run.log"), "a") as f:
            f.write(line + "\n")

    log(f"story 22.13: volumes {volumes}, timings {standing.TIMINGS}, activity {standing.ACTIVITIES}, equal_share {standing.EQUAL_SHARES}, arms {standing.ARMS}, "
        f"{a.workers} workers; THE ARMS ARE MODELLED POLICIES OF A WALLET NOBODY HAS BUILT")
    run(volumes, a.out, a.workers, log)


if __name__ == "__main__":
    sys.exit(main())
