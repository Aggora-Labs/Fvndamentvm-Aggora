#!/usr/bin/env python3
"""Story 22.24 (D-836): linkage at three volumes and at launch volumes, over many seeds. [RESEARCH-GRADE] [CANDIDATE]

  python3 run_volumes.py --out ../../testnet/results/story-22-24 [--part main|launch|all] [--workers 8]

22.1's observer and scorer on 22.20's `people` profile, on its no-sweep control and on `RandomProfile`, with and without the age
published (the same world gives both readings). One JSON per cell (profile, volume, reading) under <out>/cells/, rewritten after
every finished seed, so a stopped run keeps what it measured. `report_volumes.py` turns the cells into the tables.
Neither the observer nor the scorer is changed: `measure` calls their own joins and samples per epoch.
"""
import argparse
import json
import math
import multiprocessing
import os
import random
import sys
import time

import profiles  # puts bench/linkage_observer on the path
import model
import observer
import report
import statement
from ktable import FEE_ONE_INPUT, FEE_TWO_INPUT, load_k_table
from scorer import Scorer, claims_from, pair_scores

CANNOT_SHOW = (
    "WHAT THIS DOES NOT SHOW: the profiles are assumptions written by the project, real people choose differently; the observer sees only "
    "the chain, not the network layer (Stories 22.25 and 22.22's spy peer); the observer's joins are the ones built in 22.1, and a better "
    "observer may do more; nothing here is a guarantee of privacy; no privacy claim leaves this story (22.29a/b write the sentences, and "
    "Ege reads the figures before any sentence quotes one). [RESEARCH-GRADE] [CANDIDATE]; nothing here clears I-9."
)

EPOCHS = 6                      # the compressed horizon: epoch 0 creates notes, payments in epochs 1..5
MAIN_VOLUMES = (100, 1000, 10000)
LAUNCH_VOLUMES = (1, 5, 10, 25, 100)
PROFILES = ("random", "people", "people_nosweep")
READINGS = ("age", "noage")
MIN_SEEDS = 5
TARGET_POOLED = 2500            # a Wilson 95 % half-width is below 2 points at any share once about 2,401 are pooled
SAMPLE_PER_EPOCH = 600          # per seed: payments evaluated, and later-spent outputs whose candidate sets are computed
SAMPLE_PUBLIC = 100             # per seed and epoch: public notes followed
Z95 = 1.959963984540054
BUCKETS = ("0", "1", "2-10", ">10")


def wilson(successes, n, z=Z95):
    """The Wilson score interval of a share, as (low, high); None when there is no denominator."""
    if n <= 0:
        return None
    if not 0 <= successes <= n:
        raise ValueError(f"{successes} successes of {n}")
    p = successes / n
    den = 1 + z * z / n
    mid = (p + z * z / (2 * n)) / den
    half = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n)) / den
    return (max(0.0, mid - half), min(1.0, mid + half))


def seeds_for(volume):
    """Seeds 1..N: at least five, and enough that `TARGET_POOLED` payments of one epoch are pooled (thirty up to 100 an epoch)."""
    need = max(MIN_SEEDS, math.ceil(TARGET_POOLED / min(volume, SAMPLE_PER_EPOCH)))
    if volume <= 100:
        need = max(need, 30)
    return list(range(1, need + 1))


def make_world(profile, volume, seed, kt, pops, epochs=EPOCHS):
    if profile == "random":
        return model.generate(model.RandomProfile(volume, epochs=epochs), kt, seed)
    if profile not in ("people", "people_nosweep"):
        raise ValueError(f"unknown profile {profile!r}")
    prof = profiles.PeopleProfile(volume, epochs=epochs, city_populations=pops,
                                  sweep_share=0.0 if profile == "people_nosweep" else 0.8)
    return profiles.generate_with_cities(prof, kt, seed)


def memoised_observer(chain, kt):
    """22.1's observer on a validated chain, with `tx_hyps` remembered per payment (speed only: the chain does not change)."""
    obs = observer.Observer(statement.validate_chain(chain), kt)
    plain, seen = obs.tx_hyps, {}

    def tx_hyps(t):
        if t.idx not in seen:
            seen[t.idx] = plain(t)
        return seen[t.idx]

    obs.tx_hyps = tx_hyps
    return obs


def _bucket(n):
    return "0" if n == 0 else "1" if n == 1 else "2-10" if n <= 10 else ">10"


def _empty_sets():
    return {b: dict(n=0, truth_in_set=0) for b in BUCKETS}


def measure(world, publish_age, kt, seed, sample=SAMPLE_PER_EPOCH, sample_public=SAMPLE_PUBLIC):
    """One world, one reading: raw counts per epoch of creation (payments start at epoch 1). Nothing is a share here, so that
    seeds can be summed. The last epoch's rows are counted too; the report does not quote them (no later spends)."""
    obs = memoised_observer(model.public_view(world, publish_age), kt)
    scorer = Scorer(obs, model.truth_of(world))
    rng = random.Random(seed)
    last = max(b["epoch"] for b in obs.blocks)
    # later spends of each epoch's payment outputs, from the truth (the EVALUATOR's choice of what to ask; the observer gets the spend alone)
    spent_later = {}
    for s in obs.spends:
        true = scorer.creator.get(s.idx)
        if true and true[0] == "tx" and s.E > obs.txs[true[1]].E:
            spent_later.setdefault(obs.txs[true[1]].E, []).append(s)
    NM = "NOT MEASURED"
    epochs, control_idx = {}, []
    for e in range(1, last + 1):
        txs = obs.txs_by_epoch.get(e, [])
        chosen = observer.sample(rng, txs, sample)
        res_tx = [obs.eval_tx(t) for t in chosen]
        ps = pair_scores(dict(tx=res_tx), scorer)
        tx_claims, _ = claims_from(dict(tx=res_tx, spend=[]))
        per_match = scorer.score(tx_claims)
        chain = report._chains(obs, dict(tx=res_tx), scorer, 0, NM)
        row = dict(payments=len(txs), outputs_made=2 * len(txs), outputs_spent_later=len(spent_later.get(e, [])), evaluated=len(res_tx),
                   pinned=sum(1 for r in res_tx if r["status"] == "pinned"),
                   ambiguous=sum(1 for r in res_tx if r["status"] == "ambiguous"),
                   none=sum(1 for r in res_tx if r["status"] == "none"),
                   unconstrained=sum(1 for r in res_tx if r["status"] == "unconstrained"),
                   capped=sum(1 for r in res_tx if r.get("capped")),
                   pins_right=ps["right"], pins_wrong=ps["false_positives"],
                   output_matches_right=per_match["right"], output_matches_wrong=per_match["false_positives"],
                   change_edges_right=chain["edges_right"], change_edges_wrong=chain["edges_false_positive"])
        # candidate sets of the later spends of this epoch's outputs: the two readings of 22.1 (paired and sound)
        row.update(sets_evaluated=0, paired=_empty_sets(), sound=_empty_sets(), sound_notes_hist={})
        for s in observer.sample(rng, spent_later.get(e, []), sample):
            c = obs.spend_candidates(s)
            true = scorer.creator[s.idx]
            row["sets_evaluated"] += 1
            for name, t_key, p_key in (("paired", "txs", "public"), ("sound", "sound_txs", "sound_public")):
                b = row[name][_bucket(len(c[t_key]) + len(c[p_key]))]
                b["n"] += 1
                b["truth_in_set"] += (true[1] in c[t_key])
            row["sound_notes_hist"][c["sound_size"]] = row["sound_notes_hist"].get(c["sound_size"], 0) + 1
            control_idx.append(s.idx)
        # public notes stamped in this epoch, followed (direct, and a release past a sweep: L2)
        pubs = observer.sample(rng, obs.pubs_by_stamp.get(e, []), sample_public)
        res_pub = [obs.follow_public(p, (FEE_ONE_INPUT, FEE_TWO_INPUT)) for p in pubs]
        followed, past = report._publics(obs, dict(public=res_pub), scorer, 0, NM)
        row.update(public_evaluated=len(res_pub),
                   public={k: dict(followed=v["followed"], right=v["right"], wrong=v["false_positives"],
                                   evaluated=sum(1 for r in res_pub if r["kind"] == k)) for k, v in followed["by_kind"].items()},
                   releases_past_sweep_right=past["right"], releases_past_sweep_wrong=past["false_positives"])
        epochs[e] = row
    # 22.1's scorer controls, in every run
    oracle = scorer.score(scorer.oracle_claims(control_idx))
    wrong = scorer.score(scorer.wrong_claims(control_idx))
    guesses = [(i, scorer._random_entity(obs.spends[i], rng)) for i in control_idx if i in scorer.creator]
    rand = scorer.score(guesses)
    controls = dict(oracle_made=oracle["matches_made"], oracle_right=oracle["right"], wrong_made=wrong["matches_made"],
                    wrong_right=wrong["right"], random_made=rand["matches_made"], random_right=rand["right"],
                    random_expected=(rand["random_guess_precision"] or 0.0) * rand["matches_made"])
    return dict(epochs=epochs, controls=controls)


def add_counts(total, part):
    """Sum nested dicts of counts; keys become strings (as JSON has them)."""
    for k, v in part.items():
        k = str(k)
        if isinstance(v, dict):
            add_counts(total.setdefault(k, {}), v)
        else:
            total[k] = total.get(k, 0) + v
    return total


def new_cell(profile, volume, reading, seeds, epochs=EPOCHS):
    return dict(cannot_show=CANNOT_SHOW, statement=statement.STATEMENT, profile=profile, volume=volume, reading=reading, epochs=epochs,
                last_epoch=epochs - 1, seeds_planned=list(seeds), sample_per_epoch=SAMPLE_PER_EPOCH, sample_public=SAMPLE_PUBLIC,
                hyp_cap=observer.HYP_CAP, seeds_done=[], totals={}, per_seed={})


def add_seed(cell, seed, result):
    add_counts(cell["totals"], result)
    cell["seeds_done"] = sorted(cell["seeds_done"] + [seed])
    cell["per_seed"][str(seed)] = {str(e): [r["evaluated"], r["pinned"]] for e, r in result["epochs"].items()}


def cell_path(out, profile, volume, reading):
    return os.path.join(out, "cells", f"{profile}_{volume}_{reading}.json")


def save(out, cell):
    path = cell_path(out, cell["profile"], cell["volume"], cell["reading"])
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path + ".tmp", "w") as f:
        json.dump(cell, f, separators=(",", ":"), sort_keys=True)
        f.write("\n")
    os.replace(path + ".tmp", path)


_W = {}


def _task(task):
    profile, volume, seed = task
    if not _W:
        _W["kt"], _W["pops"] = load_k_table(), profiles.load_populations()
    t0 = time.time()
    world = make_world(profile, volume, seed, _W["kt"], _W["pops"])
    res = {reading: measure(world, reading == "age", _W["kt"], seed) for reading in READINGS}
    return task, res, time.time() - t0


def run(volumes, out, workers, log):
    """The volumes in the order given (smallest first gives results early); every finished seed is saved."""
    for volume in volumes:
        seeds = seeds_for(volume)
        cells = {(p, r): new_cell(p, volume, r, seeds) for p in PROFILES for r in READINGS}
        tasks = [(p, volume, s) for s in seeds for p in PROFILES]
        t0, last_save = time.time(), 0.0
        with multiprocessing.Pool(workers) as pool:
            for n, ((profile, _v, seed), res, secs) in enumerate(pool.imap_unordered(_task, tasks), 1):
                for reading in READINGS:
                    add_seed(cells[(profile, reading)], seed, res[reading])
                if volume >= 100 or time.time() - last_save > 5 or n == len(tasks):
                    for c in cells.values():
                        if c["seeds_done"]:
                            save(out, c)
                    last_save = time.time()
                if volume >= 100 or n % 500 == 0:
                    log(f"volume {volume}: {profile} seed {seed} done in {secs:.0f} s ({n}/{len(tasks)})")
        for c in cells.values():
            save(out, c)
        log(f"volume {volume}: all {len(seeds)} seeds, {time.time() - t0:.0f} s wall")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    ap.add_argument("--part", choices=("main", "launch", "all"), default="all")
    ap.add_argument("--workers", type=int, default=8)
    a = ap.parse_args(argv)
    if a.workers < 1:
        ap.error("--workers must be at least 1")
    os.makedirs(a.out, exist_ok=True)
    def log(msg):
        line = f"{time.strftime('%Y-%m-%d %H:%M:%S')} {msg}"
        print(line, flush=True)
        with open(os.path.join(a.out, "run.log"), "a") as f:
            f.write(line + "\n")

    launch_only = tuple(v for v in LAUNCH_VOLUMES if v not in MAIN_VOLUMES)  # the 100 row is the main run's
    volumes = {"main": MAIN_VOLUMES, "launch": launch_only, "all": (100,) + launch_only + tuple(v for v in MAIN_VOLUMES if v != 100)}[a.part]
    clash = [path for v in volumes for p in PROFILES for rd in READINGS if os.path.exists(path := cell_path(a.out, p, v, rd))]
    if clash:  # before the log is touched; `main` and `launch` may share one --out, their volumes differ
        ap.error(f"{clash[0]} exists ({len(clash)} such cells); a run would overwrite them: give a new --out")
    log(f"story 22.24: volumes {volumes}, profiles {PROFILES}, readings {READINGS}, {a.workers} workers")
    run(volumes, a.out, a.workers, log)


if __name__ == "__main__":
    sys.exit(main())
