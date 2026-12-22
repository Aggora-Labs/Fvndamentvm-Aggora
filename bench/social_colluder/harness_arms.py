"""Story 22.13: the TRUTH of a standing world, the lineage, the scoring and the controls. [RESEARCH-GRADE] [CANDIDATE]

This is the evaluator's side (as `harness.py` is for 22.28): the only module here that reads the world's truth. `colluder.py` and `attacks.py` never import it.
`measure_arm` returns RAW COUNTS per epoch of the release, in three groups, so seeds sum:
  all     every payee (the holder of a release of epoch 1 or later);
  use_a   the payees whose wallet could use arm (a) in the release epoch (an age-0 partner of hidden value existed when the merge was due);
  use_b   the payees who owed a real payment in the release epoch that the release note covers alone (arm (b)).
Two readings of "reached": PERSON (the spend is an ordinary payment of the payee, 22.28's) and MONEY (the spend consumes a note descended from the release through
the payee's own outputs: sweep, merge, direct-payment change, ordinary change). A direct payment of arm (b) IS ordinary spending: it is what the lookup is meant to reach.
"""
import os
import random
import sys

import colluder  # puts bench/linkage_observer on the path
import attacks
import harness
import standing

sys.path.insert(0, os.path.join(colluder.HERE, "..", "traffic_profiles"))
import model  # noqa: E402
import observer  # noqa: E402
import statement  # noqa: E402

GROUPS = ("all", "use_a", "use_b")
CLAIMERS = ("named", "anon")                       # the colluder (22.28's, unchanged) and J-anon (no name)
CLAIM_COUNTS = ("claims", "reached", "wrong_own", "wrong_other", "ambiguous", "none", "reached_m", "wrong_own_m", "wrong_other_m")
COUNTS = (("payees", "swept", "with_spend", "feasible_a", "feasible_b", "done_swept", "done_merged", "done_direct", "stranded", "stranded_agc")
          + tuple(f"{c}_{n}" for c in CLAIMERS for n in CLAIM_COUNTS)
          + ("rng_0", "rng_1", "rng_2", "rng_3", "rng_right", "rng_wrong")
          + ("pair_claims", "pair_right", "pair_wrong", "pair_ambiguous", "pair_none", "direct", "direct_both", "direct_one")
          + ("one_n", "one_b1", "one_b2", "one_b3", "one_b4", "one_truth_in")
          + ("oracle_made", "oracle_right", "shuffled_claims", "shuffled_right", "shuffled_expected", "guess_made", "guess_right", "guess_expected"))
WORLD_COUNTS = ("payments", "picked", "picked_merges", "picked_ordinary", "merges_made", "ord_events", "ord_done", "dropped_no_payer", "dropped_cannot_pay",
                "ord_age0", "ord2_age0", "ord_two_input", "direct", "sweeps", "merges", "merge_infeasible", "stranded", "stranded_agc", "sweep_skipped")


class TruthArm:
    """Who really spent what, in a standing world. Built from the world alone; the observer never receives it."""

    def __init__(self, world):
        self.w = world
        self.pay_of = {p["id"]: i for i, p in enumerate(world.payments)}
        by_person = {}
        for p in world.payments:
            by_person.setdefault(p["person"], []).append(p)       # chronological: payments are appended in time order
        self.payees = {}
        for r in world.releases:
            if r.epoch < 1:
                continue
            own = {(world.payments[self.pay_of[pid]]["id"], j) for pid in (r.sweep_pid, r.merge_pid) if pid for j in range(len(world.payments[self.pay_of[pid]]["inputs"]))}
            ordinary, money = set(), set()
            lineage = {r.nid}
            for p in by_person.get(r.worker, []):
                after = p["epoch"] > r.epoch or (p["epoch"] == r.epoch and p["t"] > r.t)
                if not after:
                    continue
                for j, nid in enumerate(p["inputs"]):
                    if p["kind"] in standing.ORDINARY_KINDS:
                        ordinary.add((p["id"], j))
                        if nid in lineage:
                            money.add((p["id"], j))
                if any(nid in lineage for nid in p["inputs"]):
                    lineage.update(o for o in p["outputs"] if world.notes[o]["owner"] == r.worker)
            self.payees[f"person-{r.idx}"] = dict(release=r, ordinary=ordinary, money=money, own=own)

    def verdict(self, person, key, money=False):
        """'reached' (an ordinary spend of this person; `money`: one that consumes the release's money), 'own' (the wallet's own sweep or merge), or 'other'."""
        t = self.payees[person]
        if key in (t["money"] if money else t["ordinary"]):
            return "reached"
        return "own" if key in t["own"] else "other"


def knowledge_of(world, truth, timing, seed):
    """What the social layer holds (colluder.ALLOWED, nothing else): per payee a name, a one-time key and its release."""
    rng = random.Random(f"keys-{seed}")
    payees = []
    for person, t in truth.payees.items():
        r = t["release"]
        note = world.notes[r.nid]
        payees.append(dict(person=person, one_time_key=f"{rng.getrandbits(256):064x}",
                           releases=[dict(commitment=note["commitment"], amount=note["amount"], epoch=note["stamp"], at_epoch_end=timing == "end")]))
    return dict(format=colluder.KNOWLEDGE_FORMAT, payees=payees)


def _rows(last):
    return {e: dict({g: dict.fromkeys(COUNTS, 0) for g in GROUPS}, world=dict.fromkeys(WORLD_COUNTS, 0)) for e in range(1, last + 1)}


def _bump(row, groups, name, n=1):
    for g in groups:
        row[g][name] += n


def _score_set(row, groups, prefix, truth, person, key_of, cands):
    """Score one release's candidate set: no claim unless exactly one candidate; then both readings."""
    if len(cands) != 1:
        _bump(row, groups, f"{prefix}_ambiguous" if cands else f"{prefix}_none")
        return
    _bump(row, groups, f"{prefix}_claims")
    key = key_of[cands[0]]
    for money, suffix in ((False, ""), (True, "_m")):
        v = truth.verdict(person, key, money)
        _bump(row, groups, f"{prefix}_reached{suffix}" if v == "reached" else f"{prefix}_wrong_own{suffix}" if v == "own" else f"{prefix}_wrong_other{suffix}")


def measure_arm(world, timing, kt, seed, publish_age=False):
    """One standing world: raw counts per epoch of the release (and per epoch of the payments for the world's own columns). HIDDEN age is the live wire (24.7a)."""
    obs = observer.Observer(statement.validate_chain(model.public_view(world, publish_age)), kt)
    truth = TruthArm(world)
    know = knowledge_of(world, truth, timing, seed)
    last = max(b["epoch"] for b in obs.blocks)
    rows = _rows(last)
    key_of = {s.idx: (s.tx.id, s.i) for s in obs.spends}
    idx_of = {k: i for i, k in key_of.items()}

    # the world's own columns, per epoch of the payments
    for e, st in world.stats.items():
        if e in rows:
            for k in WORLD_COUNTS:
                if k in st:
                    rows[e]["world"][k] = st[k]
    merges = {w_pid for r in world.releases for w_pid in (r.merge_pid,) if w_pid}
    for e in rows:
        txs = obs.txs_by_epoch.get(e, [])
        picked = attacks.picker(obs, e)
        rows[e]["world"]["payments"] = len(txs)
        rows[e]["world"]["picked"] = len(picked)
        rows[e]["world"]["picked_merges"] = sum(obs.txs[i].id in merges for i in picked)
        rows[e]["world"]["picked_ordinary"] = sum(world.payments[truth.pay_of[obs.txs[i].id]]["kind"] == "ordinary" for i in picked)
        rows[e]["world"]["merges_made"] = sum(1 for r in world.releases if r.epoch == e and r.merge_pid)

    col = colluder.Colluder(obs, know)
    release_of = {p["person"]: p["releases"][0] for p in know["payees"]}
    for person, t in truth.payees.items():
        r = t["release"]
        row, e, A = rows[r.epoch], r.epoch, r.amount
        groups = ("all",) + (("use_a",) if r.feasible_a else ()) + (("use_b",) if r.feasible_b else ())
        _bump(row, groups, "payees")
        _bump(row, groups, "swept", r.done in ("swept", "merged"))
        _bump(row, groups, "with_spend", bool(t["ordinary"]))
        _bump(row, groups, "feasible_a", r.feasible_a)
        _bump(row, groups, "feasible_b", r.feasible_b)
        for name, what in (("done_swept", "swept"), ("done_merged", "merged"), ("done_direct", "direct")):
            _bump(row, groups, name, r.done == what)
        if r.stranded:
            _bump(row, groups, "stranded")
            _bump(row, groups, "stranded_agc", A / 10 ** 9)
        # the colluder (22.28's, unchanged): J1 to J3 with the name
        _score_set(row, groups, "named", truth, person, key_of, col.candidates(release_of[person]))
        # J-anon: no name
        _score_set(row, groups, "anon", truth, person, key_of, attacks.anon_candidates(obs, A, e))
        # J-range
        rc = attacks.range_candidates(obs, A, e)
        _bump(row, groups, "rng_0" if not rc else "rng_1" if len(rc) == 1 else "rng_2" if len(rc) <= 10 else "rng_3")
        if len(rc) == 1:
            _bump(row, groups, "rng_right" if truth.verdict(person, key_of[rc[0]]) == "reached" else "rng_wrong")
        # J-pair, and J-one (a direct payment's outputs, when the observer's join can reach them)
        pairs = attacks.pair_candidates(obs, A, e)
        _bump(row, groups, "pair_claims" if len(pairs) == 1 else "pair_ambiguous" if pairs else "pair_none")
        spent = []
        if r.direct_pid:
            pay = world.payments[truth.pay_of[r.direct_pid]]
            for o in pay["outputs"]:
                pi = world.input_of.get(o)
                spent.append(None if pi is None else (world.payments[pi]["id"], world.payments[pi]["inputs"].index(o)))
            _bump(row, groups, "direct")
            n_spent = sum(k is not None for k in spent)
            _bump(row, groups, "direct_both", n_spent == 2)
            _bump(row, groups, "direct_one", n_spent == 1)
            if n_spent == 1:
                key = next(k for k in spent if k is not None)
                n = attacks.one_count(obs, A, e)
                _bump(row, groups, "one_n")
                _bump(row, groups, "one_b" + str(1 + attacks.ONE_BUCKETS.index(attacks.one_bucket(n))))
                _bump(row, groups, "one_truth_in", attacks.one_in_set(obs, A, e, idx_of[key]))
        if len(pairs) == 1:
            ok = r.direct_pid and None not in spent and {key_of[i] for i in pairs[0]} == set(spent)
            _bump(row, groups, "pair_right" if ok else "pair_wrong")

    # the controls (the group `all` only): the oracle, shuffled knowledge, a colluder that knows nothing
    rng = random.Random(f"controls-{seed}")
    later = {e: [s.idx for s in obs.spends if s.E > e] for e in rows}
    shuffled = harness.shuffled(know, rng)
    n = len(truth.payees)
    for c in colluder.Colluder(obs, shuffled).claims():
        t = truth.payees[c["person"]]
        if c["claim"] is not None:
            _bump(rows[t["release"].epoch], ("all",), "shuffled_claims")
            _bump(rows[t["release"].epoch], ("all",), "shuffled_right", truth.verdict(c["person"], key_of[c["claim"]]) == "reached")
    for e, row in rows.items():
        row["all"]["shuffled_expected"] = row["all"]["named_reached"] / n if n else 0.0
    for person, t in truth.payees.items():
        r = t["release"]
        row = rows[r.epoch]
        if t["ordinary"]:
            _bump(row, ("all",), "oracle_made")
            _bump(row, ("all",), "oracle_right", truth.verdict(person, key_of[min(idx_of[k] for k in t["ordinary"])]) == "reached")
        universe = later[r.epoch]
        if universe:
            _bump(row, ("all",), "guess_made")
            _bump(row, ("all",), "guess_right", truth.verdict(person, key_of[rng.choice(universe)]) == "reached")
            row["all"]["guess_expected"] += len(t["ordinary"]) / len(universe)
    return rows


def regression(volume, timing, seed, kt, pops):
    """22.28's own measure on 22.28's own world with the age PUBLISHED (the pre-24.7a reading): the extended harness still gives its figures."""
    return harness.measure(harness.make_world(volume, timing, seed, kt, pops), timing, kt, seed, publish_age=True)
