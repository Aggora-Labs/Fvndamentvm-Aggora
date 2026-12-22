#!/usr/bin/env python3
"""bench/linkage_observer: what a payment gives away, measured from public blocks alone (Story 22.1). [RESEARCH-GRADE] [CANDIDATE]

  python3 linkage_observer.py model   --payments 1000 --epochs 6 --reading both --out results
  python3 linkage_observer.py observe --chain chain.json --truth truth.json --out results
  python3 linkage_observer.py toy     --out results
See README.md.
"""
import argparse
import json
import os
import sys
import time

import model
import observer
import report
import statement
import toy
from ktable import FEES_ALL, KTableError, load_k_table


def _write(out, name, rep):
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, name + ".json"), "w") as f:
        json.dump(rep, f, indent=1)
    txt = report.text_report(rep)
    with open(os.path.join(out, name + ".txt"), "w") as f:
        f.write(txt + "\n")
    return txt


def run_observer(chain, truth, kt, volume, mode, sample, extra=None, seed=1):
    statement.validate_chain(chain)
    obs = observer.Observer(chain, kt)
    # Story 24.7a: the live wire publishes NO age, so "age NOT published" is the real reading and "age published" a counterfactual of the pre-24.7a wire.
    reading = "age published (a counterfactual: the pre-24.7a wire)" if obs.age_published else "age NOT published (the live wire since Story 24.7a)"
    # a sweep's fee may be any of the four sizes a payment can have on the wire (751, 793, 1,551, 1,593 B, times the price): flag 0 or flag 1, one input or two
    res = observer.analyse(obs, FEES_ALL, *sample, seed=seed)
    return report.build_report(obs, res, truth, mode, volume, reading, extra)


def _read_json(path, what):
    try:
        with open(path) as f:
            return json.load(f)
    except (OSError, ValueError) as e:
        sys.exit(f"linkage_observer: cannot read {what} {path}: {e}")


def _at_least(ap, name, value, low):
    if value < low:
        ap.error(f"{name} must be at least {low}, not {value}")


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    m = sub.add_parser("model")
    m.add_argument("--payments", type=int, default=1000, help="payments per epoch")
    m.add_argument("--epochs", type=int, default=6)
    m.add_argument("--reading", choices=("age", "noage", "both"), default="both")
    m.add_argument("--sweep", type=float, default=0.0, help="share of spends that sweep a note created this epoch (age 0)")
    # note: "--reading age" runs the COUNTERFACTUAL in which the wire publishes the age (it no longer does, Story 24.7a); "noage" is the live reading
    m.add_argument("--two-input", type=float, default=0.05)
    m.add_argument("--sample-txs", type=int, default=150)
    m.add_argument("--sample-spends", type=int, default=100)
    m.add_argument("--sample-pubs", type=int, default=100)
    m.add_argument("--seed", type=int, default=1)
    m.add_argument("--out", default="results")
    o = sub.add_parser("observe")
    o.add_argument("--chain", required=True)
    o.add_argument("--truth")
    o.add_argument("--sample-txs", type=int, default=150)
    o.add_argument("--sample-spends", type=int, default=100)
    o.add_argument("--sample-pubs", type=int, default=100)
    o.add_argument("--seed", type=int, default=1)
    o.add_argument("--out", default="results")
    t = sub.add_parser("toy")
    t.add_argument("--out", default="results")
    t.add_argument("--volumes", default="100,1000,10000")
    a = ap.parse_args(argv)
    try:
        kt = load_k_table()
    except KTableError as e:
        sys.exit(f"linkage_observer: {e}")
    if a.cmd in ("model", "observe"):
        for n in ("sample_txs", "sample_spends", "sample_pubs"):
            _at_least(ap, "--" + n.replace("_", "-"), getattr(a, n), 0)
    if a.cmd == "model":
        _at_least(ap, "--payments", a.payments, 1)
        _at_least(ap, "--epochs", a.epochs, 2)
        if not (0 <= a.sweep <= 1 and 0 <= a.two_input <= 1):
            ap.error("--sweep and --two-input are shares and must be in [0, 1]")
        prof = model.RandomProfile(a.payments, epochs=a.epochs, sweep_fraction=a.sweep, two_input_fraction=a.two_input)
        w = model.generate(prof, kt, a.seed, shuffle_slots=True)
        truth = model.truth_of(w)
        for pub in (True, False):
            key = "age" if pub else "noage"
            if a.reading not in ("both", key):
                continue
            t0 = time.time()
            rep = run_observer(model.public_view(w, pub), truth, kt, a.payments, "model",
                               (a.sample_txs, a.sample_spends, a.sample_pubs),
                               dict(epochs=a.epochs, sweep_fraction=a.sweep, two_input_fraction=a.two_input, seed=a.seed), a.seed)
            print(_write(a.out, f"model_{a.payments}_{key}", rep))
            print(f"[{time.time() - t0:.0f} s]\n")
    elif a.cmd == "observe":
        chain = _read_json(a.chain, "the chain")
        truth = _read_json(a.truth, "the truth") if a.truth else None
        if truth is not None and not isinstance(truth, dict):
            sys.exit("linkage_observer: the truth must be a JSON object")
        try:
            blocks = chain["blocks"]
            volume = sum(len(b.get("payments", [])) for b in blocks) // max(1, len(blocks))
            rep = run_observer(chain, truth, kt, volume, "export", (a.sample_txs, a.sample_spends, a.sample_pubs), None, a.seed)
        except (statement.ForbiddenField, KeyError, TypeError, ValueError) as e:
            sys.exit(f"linkage_observer: the input is not a valid chain or truth: {e}")
        print(_write(a.out, "observe", rep))
    else:
        try:
            vols = tuple(int(x) for x in a.volumes.split(","))
        except ValueError:
            sys.exit(f"linkage_observer: --volumes must be comma-separated integers, not {a.volumes!r}")
        if not vols or min(vols) < 1:
            ap.error("--volumes must each be at least 1")
        res = toy.table(kt, volumes=vols)
        os.makedirs(a.out, exist_ok=True)
        with open(os.path.join(a.out, "toy_comparison.json"), "w") as f:
            json.dump(res, f, indent=1)
        print("payments/epoch | frac spent | sketch pinned | exact pinned | exact pinned and right | exact false-positive rate")
        for r in res["rows"]:
            fp = r["exact_false_positive_rate"]
            print(f"{r['payments_per_epoch']:>8} | {r['frac_outputs_spent']:>4} | {r['sketch_pinned_share']:6.1%} | {r['exact_pinned_share']:6.1%} | "
                  f"{r['exact_pinned_and_right_share']:6.1%} | {'n/a' if fp is None else f'{fp:.1%}'}")
        print("\nCorrections of the exact model over the sketch:")
        for c in res["corrections"]:
            print(" -", c)


if __name__ == "__main__":
    sys.exit(main())
