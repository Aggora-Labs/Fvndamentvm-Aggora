"""Story 22.20 (D-836): behaviour profiles for the linkage observer, as a SUBCLASS of 22.1's `model.Profile`. [RESEARCH-GRADE] [CANDIDATE]

Every number here is an ASSUMPTION written by the project, not observed behaviour (README, "What it cannot show"). The profile is a
plain parameter set: `PeopleProfile(volume, epochs=..., **parameters)`. 22.1's files are not edited: `generate_with_cities` patches
the city law for the length of one call (the roster's populations instead of Zipf over 64) and restores it.

Assumptions, each a parameter with its default:
  amounts      paid amount: with probability `round_share` the largest of the 1-2-5 ladder (1, 2, 5, 10, 20, 50, ... AGC) not above a
               lognormal draw (median `pay_median_agc`, sigma `pay_sigma`); otherwise that draw rounded to 0.01 AGC; a draw that the
               note cannot afford becomes a uniform 50-95 % of what is left. Coinbase notes are the flat `coinbase_agc`; releases and
               Foundation payments are lognormal around `release_median_agc` / `foundation_median_agc` (a Foundation payment is at
               least 1 AGC, `MIN_FOUNDATION_PAYMENT`).
  holding      a received note is held a TWO-GEOMETRIC MIXTURE of epochs: share `fast_share` with mean `fast_mean` epochs and the rest
               with mean `slow_mean`; its per-epoch hazard at age a is `hold_hazard(a)`. The notes a payment spends are drawn, WITHOUT
               replacement, with probability proportional to hazard(kind, age); an epoch aims at `volume` payments (fewer if a chosen note cannot pay).
  change       a payer's change note is re-spent at the constant hazard `change_hazard` (wallets re-spend change soon).
  cities       a holder's city is drawn once with probability population_i / sum(population) from the roster (READ ONLY).
  miners       a coinbase note is spent after one epoch in one of two variants: "bulk" (hazard `bulk_hazard` per epoch: all at once)
               or "dribble" (hazard `dribble_hazard`: a few at a time over many epochs).
  Foundation   payees: one Foundation payment note each epoch (`foundation_per_epoch`), spent at the constant hazard `foundation_hazard`.
  award workers a release note is SWEPT with probability `sweep_share`: spent in the epoch it is created (age 0) by a one-input payment
               to a fresh address of the worker, paying everything the floor and `owed` leave (ZERO change, so the sweep's second
               output is worth 0). The rest are held at the constant hazard `release_hazard`.
Epoch 0 only creates notes; payments start at epoch 1 (as `RandomProfile`).
"""
import csv
import math
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "linkage_observer"))
import model  # noqa: E402
from ktable import COIN  # noqa: E402

ROSTER = os.path.normpath(os.path.join(HERE, "..", "..", "Resources", "city-zone-roster.csv"))
MIN_FOUNDATION_PAYMENT = COIN  # mechanisms.md section 3: at least 1 AGC (a quoted figure, defined there)


def load_populations(path=ROSTER):
    """The roster's `population` column, in `city_index` order. READ ONLY."""
    with open(path, newline="") as f:
        rows = list(csv.DictReader(f))
    rows.sort(key=lambda r: int(r["city_index"]))
    pops = [int(r["population"]) for r in rows]
    if not pops or sum(pops) <= 0 or min(pops) < 0:
        raise ValueError(f"the roster {path} has no usable population column")
    return pops


def population_cumulative(pops):
    """Cumulative law P(city i) = population_i / sum(population)."""
    total = float(sum(pops))
    if total <= 0:
        raise ValueError("the populations must sum to more than 0")
    acc, cum = 0.0, []
    for p in pops:
        acc += p / total
        cum.append(acc)
    cum[-1] = 1.0
    return cum


def ladder_floor(x_agc):
    """The largest of the 1-2-5 ladder (in AGC, down to 0.01) not above x_agc, or 0.01."""
    best = 0.01
    e = -2
    while 10.0 ** e <= x_agc * 1.0000001 and e < 12:
        for m in (1, 2, 5):
            v = m * 10.0 ** e
            if v <= x_agc * 1.0000001:
                best = v
        e += 1
    return best


def hold_hazard(age, fast_share, fast_mean, slow_mean):
    """Per-epoch hazard at `age` (>= 1) of the two-geometric mixture: P(held exactly a epochs) = f*h1*(1-h1)^(a-1) + (1-f)*h2*(1-h2)^(a-1)."""
    if age < 1:
        raise ValueError("a hazard is defined for an age of at least 1 epoch")
    h1, h2 = 1.0 / fast_mean, 1.0 / slow_mean
    s_prev = fast_share * (1 - h1) ** (age - 1) + (1 - fast_share) * (1 - h2) ** (age - 1)
    s_now = fast_share * (1 - h1) ** age + (1 - fast_share) * (1 - h2) ** age
    return (s_prev - s_now) / s_prev if s_prev > 0 else 1.0


class PeopleProfile(model.Profile):
    def __init__(self, volume, epochs=6, miner_style="bulk", public_per_epoch=None, mix=(0.6, 0.3, 0.1), seed_public=None,
                 coinbase_agc=8796, release_median_agc=40.0, foundation_median_agc=25.0, foundation_per_epoch=1,
                 pay_median_agc=5.0, pay_sigma=1.2, round_share=0.5, fast_share=0.7, fast_mean=1.5, slow_mean=8.0,
                 change_hazard=0.5, bulk_hazard=0.9, dribble_hazard=0.08, foundation_hazard=0.5, release_hazard=0.3,
                 sweep_share=0.8, two_input_fraction=0.05, cities=None, city_populations=None, root_age_max=3):
        if miner_style not in ("bulk", "dribble"):
            raise ValueError("miner_style is bulk or dribble")
        if volume < 1 or epochs < 2:
            raise ValueError("volume at least 1, epochs at least 2")
        if len(mix) != 3 or min(mix) < 0 or mix[0] + mix[1] <= 0:
            raise ValueError("mix is three non-negative shares whose first two (coinbase, release) sum to more than 0")
        for nm, v in (("fast_share", fast_share), ("round_share", round_share), ("sweep_share", sweep_share), ("two_input_fraction", two_input_fraction),
                      ("change_hazard", change_hazard), ("bulk_hazard", bulk_hazard), ("dribble_hazard", dribble_hazard),
                      ("foundation_hazard", foundation_hazard), ("release_hazard", release_hazard)):
            if not 0 <= v <= 1:
                raise ValueError(f"{nm} must be in [0, 1], not {v}")
        if fast_mean < 1 or slow_mean < 1:
            raise ValueError("fast_mean and slow_mean are means in epochs and must be at least 1")
        if pay_median_agc <= 0 or pay_sigma < 0 or release_median_agc <= 0 or foundation_median_agc <= 0 or coinbase_agc <= 0:
            raise ValueError("medians and the coinbase amount must be positive, sigma not negative")
        self.volume, self.epochs, self.miner_style = volume, epochs, miner_style
        self.public_per_epoch = max(3, volume // 10) if public_per_epoch is None else public_per_epoch
        self.seed_public = max(4, 3 * volume) if seed_public is None else seed_public  # epoch 0's notes: three times the volume, so hazards compete
        self.mix = mix  # shares of the public notes: (coinbase, release, foundation); the Foundation's count is foundation_per_epoch
        self.coinbase_agc, self.release_median_agc, self.foundation_median_agc = coinbase_agc, release_median_agc, foundation_median_agc
        self.foundation_per_epoch = foundation_per_epoch
        self.pay_median_agc, self.pay_sigma, self.round_share = pay_median_agc, pay_sigma, round_share
        self.fast_share, self.fast_mean, self.slow_mean = fast_share, fast_mean, slow_mean
        self.change_hazard, self.bulk_hazard, self.dribble_hazard = change_hazard, bulk_hazard, dribble_hazard
        self.foundation_hazard, self.release_hazard, self.sweep_share = foundation_hazard, release_hazard, sweep_share
        self.two = two_input_fraction
        self.city_populations = city_populations
        self.cities = cities or (len(city_populations) if city_populations else 64)
        self.root_age_max = root_age_max
        self._next = 0            # the ids the world will give: public notes first, then (recipient, change) per accepted payment
        self.kind, self.born = {}, {}
        self._queue = []          # the kinds of the payments the last plan returned, in order, popped by pay_amount
        self._epoch = 0

    # ---- the shapes ---------------------------------------------------------------------------------------------------
    def hazard(self, nid, age):
        k = self.kind[nid]
        if k == "coinbase":
            return self.bulk_hazard if self.miner_style == "bulk" else self.dribble_hazard
        if k == "foundation":
            return self.foundation_hazard
        if k == "release":
            return self.release_hazard
        if k == "dust":
            return 0.0                       # a sweep's zero-valued change note: never spent
        if k == "change":
            return self.change_hazard
        return hold_hazard(max(1, age), self.fast_share, self.fast_mean, self.slow_mean)   # "received"

    def _lognormal(self, median, sigma, rng):
        """A lognormal draw in AGC, never below 0.01 AGC (so no amount rounds to zero)."""
        return max(0.01, median * math.exp(rng.gauss(0.0, sigma)))

    def public_notes(self, epoch, rng):
        out = []
        if epoch == 0:
            n = self.seed_public
        else:
            n = self.public_per_epoch
        nf = self.foundation_per_epoch
        rest = max(0, n - nf)
        cb = round(rest * self.mix[0] / (self.mix[0] + self.mix[1])) if rest else 0
        rel = rest - cb
        for _ in range(cb):
            out.append(("coinbase", self.coinbase_agc * COIN))
        for _ in range(rel):
            out.append(("release", max(COIN // 100, int(self._lognormal(self.release_median_agc, 0.8, rng) * 100) * COIN // 100)))
        for _ in range(nf):
            amt = int(self._lognormal(self.foundation_median_agc, 0.8, rng) * 100) * COIN // 100
            out.append(("foundation", max(MIN_FOUNDATION_PAYMENT, amt)))
        self._epoch = epoch
        for k, _a in out:
            self.kind[self._next] = k
            self.born[self._next] = epoch
            self._next += 1
        return out

    def plan(self, epoch, old, fresh, rng):
        self._epoch = epoch
        self._queue = []
        if epoch == 0:
            return []
        out = []
        sweeps = [nid for nid in fresh if self.kind[nid] == "release" and rng.random() < self.sweep_share]
        for nid in sweeps:
            fresh.remove(nid)
            out.append([nid])
            self._queue.append("sweep")
        regular = max(0, self.volume - len(sweeps))
        # weighted sampling without replacement (Efraimidis-Spirakis): key = u ** (1 / w); the largest keys are spent
        keyed = []
        for nid in old:
            w = self.hazard(nid, epoch - self.born[nid])
            if w <= 0:
                continue
            w = max(1e-9, w)
            keyed.append((math.log(max(rng.random(), 1e-300)) / w, nid))
        keyed.sort(reverse=True)
        ranked = [nid for _k, nid in keyed]
        taken = set()
        pos = 0
        for _ in range(regular):
            if pos >= len(ranked):
                break
            ins = [ranked[pos]]
            pos += 1
            if rng.random() < self.two and pos < len(ranked):
                ins.append(ranked[pos])
                pos += 1
            taken.update(ins)
            out.append(ins)
            self._queue.append("pay")
        old[:] = [nid for nid in old if nid not in taken]  # (dust stays in `old` for ever: never spent)
        return out

    def pay_amount(self, total_in, floor, rng):
        kind = self._queue.pop(0) if self._queue else "pay"
        room = total_in - floor
        if room <= 0:
            return None
        if kind == "sweep":
            v = room                       # the sweep pays everything: zero change
        else:
            draw = self._lognormal(self.pay_median_agc, self.pay_sigma, rng)
            x = ladder_floor(draw) if rng.random() < self.round_share else int(draw * 100) / 100
            v = int(x * COIN)
            if v >= room or v <= 0:
                v = int(room * rng.uniform(0.5, 0.95))
            v = v // (COIN // 100) * (COIN // 100)
            if not 0 < v < room:
                return None
        # the world now gives (recipient, change) the next two ids
        rec, chg = self._next, self._next + 1
        self._next += 2
        self.kind[rec], self.kind[chg] = ("received", "dust" if kind == "sweep" else "change")
        self.born[rec] = self.born[chg] = self._epoch
        return v


def generate_with_cities(profile, ktable, seed=1):
    """22.1's `model.generate`, with the city law taken from `profile.city_populations` when it has one (population-weighted) instead
    of Zipf(1). The patch lasts one call; 22.1's file is untouched."""
    pops = profile.city_populations
    if not pops:
        return model.generate(profile, ktable, seed)
    cum = population_cumulative(pops)
    saved = model._zipf_cumulative
    model._zipf_cumulative = lambda n: cum
    try:
        return model.generate(profile, ktable, seed)
    finally:
        model._zipf_cumulative = saved
