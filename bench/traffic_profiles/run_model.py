#!/usr/bin/env python3
"""Story 22.20: the profiles in the observer's MODEL mode at the three volumes, each beside 22.1's `RandomProfile` at the same volume.

  python3 run_model.py --volumes 100,1000,10000 --epochs 6 --out results [--miner-style bulk|dribble]

Writes results/people_<N>_<age|noage>.{json,txt} and results/random_<N>_<age|noage>.{json,txt} (22.1's report format, every figure with its
false-positive rate) and results/SUMMARY.md. [RESEARCH-GRADE] [CANDIDATE]."""
import argparse
import json
import os
import sys
import time

import profiles
from profiles import PeopleProfile, generate_with_cities
import linkage_observer as lo
import model
import report
from ktable import load_k_table

CANNOT_SHOW = ("STORY 22.20: real people choose differently; these profiles are assumptions written by the project, not observed behaviour; "
               "a private network of ten nodes on one machine has no real latency or population.")


WEAK = ("\nWEAK STATISTICS, read README.md first: one seed unless stated, sampled payments, no confidence interval; the hold-time hazard picks which notes are chosen under a "
        "fixed volume, so the realised distribution is not exactly the stated mixture; quote per-epoch rows with their denominators; pinned pairs are not the whole of the "
        "linkage (see the per-spend figures in each report).\n")


def write(out, name, rep):
    rep["header"]["story_22_20_cannot_show"] = CANNOT_SHOW
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, name + ".json"), "w") as f:
        json.dump(rep, f, indent=1)
    with open(os.path.join(out, name + ".txt"), "w") as f:
        f.write(CANNOT_SHOW + "\n" + report.text_report(rep) + "\n")


def row(rep):
    f = rep["figures"]
    e1 = f["per_epoch_outputs_matched_to_one_later_spend"][0]
    p = f["pinned_payments_all_epochs"]
    ps = p["pair_scores"]
    fpr = lambda x: "n/a" if x is None else f"{100 * x:.1f} %"
    sh = e1["share_of_outputs_matched_to_exactly_one_later_spend"]
    return dict(e1=f"{e1['pinned']} of {e1['evaluated']} ({100 * sh:.1f} %)", e1_fp=fpr(e1["false_positive_rate"]),
                all=f"{p['pinned']} of {p['evaluated']}", all_fp=fpr(p["false_positive_rate"]),
                chain=f"{f['change_chain']['edges_followed']} edges, fp {fpr(f['change_chain']['false_positive_rate'])}",
                release=f"{f['releases_followed_past_the_sweep']['releases_matched_past_a_sweep']} matched, fp {fpr(f['releases_followed_past_the_sweep']['false_positive_rate'])}")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--volumes", default="100,1000,10000")
    ap.add_argument("--epochs", type=int, default=6)
    ap.add_argument("--miner-style", choices=("bulk", "dribble"), default="bulk")
    ap.add_argument("--sweep-share", type=float, default=0.8, help="share of releases swept at age 0 (0 = no sweeps: the control)")
    ap.add_argument("--seed", type=int, default=1)
    ap.add_argument("--sample", type=int, default=150)
    ap.add_argument("--out", default="results")
    a = ap.parse_args(argv)
    kt = load_k_table()
    pops = profiles.load_populations()
    rows = []
    for n in (int(x) for x in a.volumes.split(",")):
        for label, prof in (("random", model.RandomProfile(n, epochs=a.epochs)),
                            ("people", PeopleProfile(n, epochs=a.epochs, miner_style=a.miner_style, sweep_share=a.sweep_share, city_populations=pops))):
            t0 = time.time()
            w = generate_with_cities(prof, kt, a.seed) if label == "people" else model.generate(prof, kt, a.seed)
            truth = model.truth_of(w)
            for pub, key in ((True, "age"), (False, "noage")):
                rep = lo.run_observer(model.public_view(w, pub), truth, kt, n, "model", (a.sample, 100, 100),
                                      dict(profile=label, epochs=a.epochs, seed=a.seed, sweep_share=a.sweep_share, miner_style=a.miner_style if label == "people" else None), a.seed)
                write(a.out, f"{label}_{n}_{key}", rep)
                rows.append((n, label, key, row(rep)))
                print(f"{label} {n} {key}: {rows[-1][3]}  [{time.time() - t0:.0f} s]", flush=True)
    with open(os.path.join(a.out, "SUMMARY.md"), "w") as f:
        f.write("# Story 22.20 model-mode runs\n\n" + CANNOT_SHOW + "\n" + WEAK + "\n")
        f.write(f"Seed {a.seed}, {a.epochs} epochs, miner style {a.miner_style}, sweep share {a.sweep_share}; payments sampled ({a.sample} a epoch); a figure without its false-positive rate is refused by the report.\n\n")
        f.write("| payments an epoch | profile | reading | epoch-1 pinned | epoch-1 fp rate | all epochs pinned | all-epochs fp rate | change chain | releases past sweep |\n|---|---|---|---|---|---|---|---|---|\n")
        for n, label, key, r in rows:
            f.write(f"| {n} | {label} | {key} | {r['e1']} | {r['e1_fp']} | {r['all']} | {r['all_fp']} | {r['chain']} | {r['release']} |\n")


if __name__ == "__main__":
    sys.exit(main())
