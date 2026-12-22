"""The audit's toy table (an internal security record (not published)) at its own settings, beside the exact model.

`sketch()` is the audit's sketch PORTED to pure Python (no numpy), same settings: amounts 10^U(-1,4) AGC, a uniform 5-95 % paid, rounded to
0.01 AGC, `owed = ceil(A * 0.005)`, a 696,000 base-unit fee, a tolerance of 3 x 200 = +-600 base units, 400 sampled payments, fraction
`frac` of the outputs later spent; a payment is pinned when exactly one distinct pair of VALUES sums to its outputs total. It is a port, not
the numpy run (a different generator, so the figures differ by sampling noise).

`exact()` runs the same cohort through the exact model: the frozen k table, the 894 x 751 B fee (Story 24.7a: a flag-0 payment), exact amount intervals (no tolerance
constant), pairs counted per SPEND (equal-valued notes are separate candidates), and every sampled payment scored against the truth.
"""
import bisect
import math
import random
from collections import Counter

from ktable import COIN
import model
import observer
from scorer import Scorer, pair_scores
from ktable import FEE_ONE_INPUT, FEE_TWO_INPUT

CORRECTIONS = [
    "owed comes from the frozen k table (k(1) = 0.995 x 2^64 exactly, owed = the minimum integer), not ceil(A x 0.005): the amount interval it gives is exact, not +-600 base units",
    f"the fee is the floor 894 x 751 = {FEE_ONE_INPUT:,} base units (D-25, D-907; a flag-0 payment: the 2026-11 reading of 778 B is history), not 696,000",
    "candidates are counted per SPEND, so notes of the same round value are separate candidates (the sketch counted distinct values: it pins more)",
    "a payment is judged against the truth: a pin whose pair is wrong (an output never spent, or another payment's notes) is a FALSE POSITIVE and is counted; the sketch only counted pins among payments with both outputs spent",
    "the observer also faces the public notes and every other spend of the same stamp, not only the cohort's",
]


def sketch(N, frac, sample=400, seed=11, tol=200):
    rng = random.Random(seed)
    v, S = [], []
    for _ in range(N):
        A = int(10 ** rng.uniform(-1, 4) * COIN)
        val = int(A * rng.uniform(0.05, 0.95)) // (COIN // 100) * (COIN // 100)
        owed = -(-A * 5 // 1000)
        chg = A - owed - 696_000 - val
        if chg > 0 and val > 0:
            v.append(val)
            S.append(val + chg)
    n = len(v)
    keep = [rng.random() < frac for _ in range(2 * n)]
    allv = v + [S[i] - v[i] for i in range(n)]
    notes = [allv[i] for i in range(2 * n) if keep[i]]
    vals = sorted(set(notes))
    cnt = Counter(notes)
    idx = rng.sample(range(n), min(sample, n))
    pinned = 0
    for t in idx:
        if not (keep[t] and keep[n + t]):
            continue
        c = 0
        for x in vals:
            lo = bisect.bisect_left(vals, S[t] - x - 3 * tol)
            hi = bisect.bisect_right(vals, S[t] - x + 3 * tol)
            c += hi - lo
        if (c + 1) // 2 == 1:
            pinned += 1
    return n, (pinned / len(idx) if idx else None)


def exact(N, frac, ktable, sample=400, seed=11):
    w = model.generate(model.ToyProfile(N, frac), ktable, seed=seed)
    chain = model.public_view(w, True)
    obs = observer.Observer(chain, ktable)
    sc = Scorer(obs, model.truth_of(w))
    rng = random.Random(seed)
    txs = obs.txs_by_epoch.get(1, [])
    pick = observer.sample(rng, txs, sample)
    res = dict(tx=[obs.eval_tx(t) for t in pick])
    pinned = [r for r in res["tx"] if r["status"] == "pinned"]
    if not pick:
        return dict(payments=len(txs), evaluated=0, pinned_share=None, pinned_right_share=None,
                    false_positives=0, false_positive_rate=None)
    ps = pair_scores(res, sc)
    return dict(payments=len(txs), evaluated=len(pick), pinned_share=len(pinned) / len(pick),
                pinned_right_share=ps["right"] / len(pick), false_positives=ps["false_positives"],
                false_positive_rate=(ps["false_positives"] / (ps["right"] + ps["false_positives"])) if pinned else None)


def table(ktable, volumes=(100, 1000, 10000), fracs=(1.0, 0.5), sample=400):
    rows = []
    for N in volumes:
        for f in fracs:
            n, sk = sketch(N, f, sample)
            ex = exact(N, f, ktable, sample)
            rows.append(dict(payments_per_epoch=N, frac_outputs_spent=f, sketch_pinned_share=sk, exact_pinned_share=ex["pinned_share"],
                             exact_pinned_and_right_share=ex["pinned_right_share"], exact_false_positive_rate=ex["false_positive_rate"],
                             exact_false_positives=ex["false_positives"], evaluated=ex["evaluated"]))
    return dict(rows=rows, corrections=CORRECTIONS,
                note="sketch = the audit's toy ported to pure Python (labelled); exact = the exact model at the same settings. 100,000 payments an epoch are not run here (pure Python): the sketch's own row for 100,000 stays the audit's")
