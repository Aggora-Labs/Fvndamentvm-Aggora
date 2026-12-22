"""Story 22.13 (D-836, D-906 item 3: the measurement only): the four POLICIES of the worker's wallet on a release note. [RESEARCH-GRADE] [CANDIDATE]

Each arm is a policy of the WORKER's wallet; the generator (`standing.py`) calls these pure functions at the events and records what the policy did and
what it could have done. Nothing here is built in any wallet: every figure of an arm is MODELLED (the README says so). The policies read only the worker's
own notes, the epoch and the time; they never read what anyone else holds, any other release, or the truth.

  today       (c) the wallet sweeps at age 0 as it does now (`wallet/src/send.rs` `plan_sweep`, `wallet/src/route.rs` `sweep_through_node_checked`): one input, the floor
              fee, everything kept, no change. Under the epoch-end timing the sweep is the next epoch's first act, at age 1 (22.28's `TimedProfile`).
  a           today's sweep, and in the SAME epoch, after it, a two-input age-0 payment to the wallet itself merging the swept note with a partner: a note of this epoch's
              made before then, of a private kind, worth at least `partner_min_share` of the release, the largest such. No partner: the wallet has done what today does.
  b           with Story 22.3, the release note is spent DIRECTLY in a real payment at age 0, when the worker owes one in the release epoch that the note covers alone;
              otherwise the fallback sweep at the epoch's close; under the epoch-end timing the release cannot be spent at age 0 and the wallet acts as today.
  b_strict    (b) under Jean's condition: a release not spent at age 0 (by a direct payment or the fallback sweep) is NEVER spent at age 1 or more: it is stranded.
"""
from dataclasses import dataclass


@dataclass(frozen=True)
class Policy:
    name: str
    sweeps: bool       # sweeps at age 0 at a time after the release (today, a)
    merges: bool       # then merges the swept note with a partner (a)
    direct: bool       # spends the release directly in a real payment the worker owes that it covers alone (b, b_strict)
    fallback: bool     # sweeps at the epoch's close if no direct payment came (b)
    strand: bool       # never spends a release at age 1 or more (b_strict)


POLICIES = {
    "today": Policy("today", sweeps=True, merges=False, direct=False, fallback=False, strand=False),
    "a": Policy("a", sweeps=True, merges=True, direct=False, fallback=False, strand=False),
    "b": Policy("b", sweeps=False, merges=False, direct=True, fallback=True, strand=False),
    "b_strict": Policy("b_strict", sweeps=False, merges=False, direct=True, fallback=False, strand=True),
}


def policy(arm):
    if arm not in POLICIES:
        raise ValueError(f"arm is one of {tuple(POLICIES)}")
    return POLICIES[arm]


def sweep_time(t_release, frac):
    """The sweep follows the release at some time after it in the same epoch (22.20 sweeps in the epoch of creation): U(t_r, 1) by the stream's `frac`."""
    return t_release + (1.0 - t_release) * frac


def merge_time(t_sweep, frac):
    """Arm (a)'s merge follows the sweep: U(t_s, 1)."""
    return t_sweep + (1.0 - t_sweep) * frac


def fallback_time(t_release):
    """Arm (b)'s fallback sweep: the epoch's close, 0.99, or halfway to the end for a release made after it."""
    return max(0.99, (t_release + 1.0) / 2.0)


def covers_alone(v, release_amount, fee_one_input):
    """A real payment of `v` is covered by the release note alone when it pays `v` and the one-input fee and leaves a POSITIVE change (age 0: `owed` is 0)."""
    return v + fee_one_input < release_amount


def pick_partner(held, swept_nid, epoch, t, release_amount, min_share):
    """Arm (a)'s partner among the worker's own notes `held` = [(nid, amount, stamp, made_at, kind)]: made THIS epoch before `t`, other than the swept note, of a
    private kind (`received` or `change`: a hidden value), worth at least `min_share` of the release; the LARGEST such (the first of equals by note id).
    None when there is none."""
    best = None
    for nid, amount, stamp, made_at, kind in sorted(held):
        if nid == swept_nid or stamp != epoch or made_at >= t or kind not in ("received", "change") or amount < min_share * release_amount:
            continue
        if best is None or amount > best[1]:
            best = (nid, amount)
    return None if best is None else best[0]
