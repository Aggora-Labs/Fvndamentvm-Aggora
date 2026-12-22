"""Story 22.13 (D-836, D-906 item 3): the five joins of the measurement. [RESEARCH-GRADE] [CANDIDATE]

Each is a PURE function of 22.1's `Observer` (built on a validated public chain) and a release's public amount and epoch `(A, e)`, which is on the chain.
None reads a person, a key or the truth, and this module imports `ktable` only (a test greps it): the names the colluder holds (22.28's `Colluder`, unchanged) are
attached by the harness, not here. `F1` is the one-input fee floor, `F2` the two-input one, `F1_FIRST` a first payment's (the 800 B handshake trailer).

  J-anon    the single-spend join WITHOUT a name (DW-1758): the spends that can be a note of `A` or of `A - F1` stamped `e`. A claim only when exactly one remains.
  J-range   (arm a) the spends whose amount interval reaches `A - F1 - F2`: the merged note is at least the swept note less the merge fee.
  J-picker  (arm a) the payments of an epoch with TWO inputs and `owed` (0, 0): the observer's set of possible merges (an age-0 spend shows no `owed`).
  J-pair    (arm b) pairs of later spends of the stamp whose amounts can sum to `A - F1` or `A - F1_FIRST`: the two outputs of a direct payment, both spent later.
  J-one     (arm b, one spent output included) a spend whose interval can be at most `A - F1` and is stamped `e`: a NECESSARY condition only.
"""
import bisect
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "linkage_observer"))
from ktable import FEE_ONE_INPUT as F1, FEE_ONE_INPUT_FIRST as F1_FIRST, FEE_TWO_INPUT as F2  # noqa: E402

ONE_BUCKETS = ("1", "2-10", "11-100", ">100")


def lookup(obs, stamp, amount):
    """The spends (age >= 1 by the pool's rule: a spend that shows no `owed` has no readable amount) that can be a note of exactly `amount` stamped `stamp`."""
    if amount <= 0:
        return []
    pool = obs.pool(stamp)
    lo = bisect.bisect_left(pool.los, amount - pool.w)
    hi = bisect.bisect_right(pool.los, amount)
    return [pool.ids[i] for i in range(lo, hi) if pool.his[i] >= amount]


def anon_candidates(obs, amount, epoch):
    """J-anon: the release spent as it is, or after a sweep that kept `A - F1`; no person, no timing."""
    return sorted(set(lookup(obs, epoch, amount)) | set(lookup(obs, epoch, amount - F1)))


def range_candidates(obs, amount, epoch):
    """J-range: every known-amount spend of the stamp whose interval reaches the swept note less the merge fee."""
    pool = obs.pool(epoch)
    need = amount - F1 - F2
    return [i for i, hi in zip(pool.ids, pool.his) if hi >= need]


def picker(obs, epoch):
    """J-picker: the indices of the payments of `epoch` with two inputs and `owed` (0, 0) on both (the only reading the observer has of an age-0 spend)."""
    return [t.idx for t in obs.txs_by_epoch.get(epoch, []) if len(t.spends) == 2 and all(s.owed == 0 for s in t.spends)]


def pair_candidates(obs, amount, epoch):
    """J-pair: 22.1's `pairs` over the stamp's pool (known amounts only), at the two one-input fees, stopping at two pairs."""
    return obs.pairs(obs.pool(epoch), [(amount - F1, amount - F1), (amount - F1_FIRST, amount - F1_FIRST)], set(), 2, allow_unknown=False)


def one_count(obs, amount, epoch):
    """J-one: how many known-amount spends of the stamp can be a note of at most `A - F1` (an output of a direct payment is less than that)."""
    pool = obs.pool(epoch)
    return bisect.bisect_right(pool.los, amount - F1)


def one_in_set(obs, amount, epoch, spend_idx):
    """Whether one given spend is among J-one's candidates (a necessary condition: the true spend always is)."""
    pool = obs.pool(epoch)
    n = bisect.bisect_right(pool.los, amount - F1)
    return spend_idx in set(pool.ids[:n])


def one_bucket(n):
    return ONE_BUCKETS[0] if n <= 1 else ONE_BUCKETS[1] if n <= 10 else ONE_BUCKETS[2] if n <= 100 else ONE_BUCKETS[3]
