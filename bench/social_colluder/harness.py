"""Story 22.28: the world, the knowledge handed to the colluder, the GROUND TRUTH, the controls and the counts. [RESEARCH-GRADE]

This is the evaluator's side: the only module that reads the model world. `colluder.py` never imports it.

The traffic is 22.20's `people` profile (22.1's generator); a payee is the holder of one release note of epoch 1 or later (the model
gives each payee one release). Two release-timing strategies:
  spread  releases appear through the epoch: 22.20's behaviour unchanged (80 % swept at age 0).
  end     every release is appended at its epoch's end (L3), so none can be swept at age 0: the same 80 % sweep it at the start of the
          next epoch (age 1); the other 20 % hold it as before. An ASSUMPTION about the worker, written by the project.
"""
import os
import random
import sys

import colluder  # puts bench/linkage_observer on the path

sys.path.insert(0, os.path.join(colluder.HERE, "..", "traffic_profiles"))
import model  # noqa: E402
import observer  # noqa: E402
import profiles  # noqa: E402
import statement  # noqa: E402
from ktable import FEE_ONE_INPUT, FEE_TWO_INPUT  # noqa: E402

EPOCHS = 6  # 22.24's compressed horizon: epoch 0 creates notes, payments in epochs 1..5
TIMINGS = ("spread", "end")
COUNTS = ("payees", "with_spend", "swept", "swept_with_spend", "claims", "reached", "reached_swept", "wrong_sweep", "wrong_other",
          "ambiguous", "none", "oracle_made", "oracle_right", "shuffled_claims", "shuffled_right", "shuffled_expected", "guess_made",
          "guess_right", "guess_expected", "alone_matched", "alone_right", "alone_sweep", "alone_other")


class TimedProfile(profiles.PeopleProfile):
    """22.20's profile with the release-timing strategy. `spread` is the parent, draw for draw."""

    def __init__(self, volume, release_timing, **kw):
        if release_timing not in TIMINGS:
            raise ValueError(f"release_timing is one of {TIMINGS}")
        super().__init__(volume, **kw)
        self.release_timing = release_timing
        self._due = []  # releases of the last epoch that will be swept in this one

    def plan(self, epoch, old, fresh, rng):
        if self.release_timing == "spread":
            return super().plan(epoch, old, fresh, rng)
        due, self._due = self._due, []
        if due:
            gone = set(due)
            old[:] = [n for n in old if n not in gone]
        if epoch > 0:
            self._due = [n for n in fresh if self.kind[n] == "release" and rng.random() < self.sweep_share]
        full = self.volume
        self.volume = max(0, full - len(due))
        try:
            out = super().plan(epoch, old, [], rng)  # no fresh note is offered: nothing is swept at age 0
        finally:
            self.volume = full
        self._queue[:0] = ["sweep"] * len(due)
        return [[n] for n in due] + out


def make_world(volume, timing, seed, kt, pops, epochs=EPOCHS):
    prof = TimedProfile(volume, timing, epochs=epochs, city_populations=pops)
    return profiles.generate_with_cities(prof, kt, seed)


class Truth:
    """Who really spent what. `payees[person]`: the release note, its epoch, whether it was swept, the sweep's (payment id, input) and
    the payee's ORDINARY spends: every spend of a note of the owner who holds the money after the release (the sweep itself excluded)."""

    def __init__(self, world):
        by_owner = {}
        for p in world.payments:
            for j, nid in enumerate(p["inputs"]):
                by_owner.setdefault(world.notes[nid]["owner"], []).append((p["id"], j, p["epoch"]))
        self.payees = {}
        for nid, note in world.notes.items():
            if note["public"] != "release" or note["stamp"] < 1:
                continue
            owner, sweep = note["owner"], None
            i = world.input_of.get(nid)
            if i is not None:
                p = world.payments[i]
                if len(p["inputs"]) == 1 and world.notes[p["outputs"][1]]["amount"] == 0:  # only a sweep has no change
                    sweep = (p["id"], 0)
                    owner = world.notes[p["outputs"][0]]["owner"]
            spends = [x for x in by_owner.get(owner, []) if (x[0], x[1]) != sweep]
            self.payees[f"person-{len(self.payees)}"] = dict(  # an opaque name: no note id in what the colluder holds
                nid=nid, epoch=note["stamp"], swept=sweep is not None, sweep=sweep, ordinary={(a, b) for a, b, _e in spends})

    def verdict(self, person, key):
        """'reached' (an ordinary spend of this person), 'sweep' (their own sweep: right person, not ordinary spending) or 'other'."""
        t = self.payees[person]
        if key in t["ordinary"]:
            return "reached"
        return "sweep" if key == t["sweep"] else "other"


def knowledge_of(world, truth, timing, seed=1):
    """What the social layer holds in this world: per payee a name, a one-time key and its release (colluder.ALLOWED, nothing else)."""
    rng = random.Random(f"keys-{seed}")
    payees = []
    for person, t in truth.payees.items():
        note = world.notes[t["nid"]]
        payees.append(dict(person=person, one_time_key=f"{rng.getrandbits(256):064x}",
                           releases=[dict(commitment=note["commitment"], amount=note["amount"], epoch=note["stamp"],
                                          at_epoch_end=timing == "end")]))
    return dict(format=colluder.KNOWLEDGE_FORMAT, payees=payees)


def shuffled(knowledge, rng):
    """The control with the knowledge SHUFFLED: the same releases handed to people at random (a uniform permutation)."""
    lists = [p["releases"] for p in knowledge["payees"]]
    rng.shuffle(lists)
    return dict(format=knowledge["format"], payees=[dict(p, releases=r) for p, r in zip(knowledge["payees"], lists)])


PUBLISH_AGE = False  # Story 24.7a: the live wire publishes NO age; True is the COUNTERFACTUAL (the pre-24.7a wire), kept so the two can be compared


def measure(world, timing, kt, seed, publish_age=None):
    """One world: raw counts per epoch of the release, so that seeds can be summed. `publish_age` None: the live wire's reading (no age; `PUBLISH_AGE`)."""
    publish_age = PUBLISH_AGE if publish_age is None else publish_age
    obs = observer.Observer(statement.validate_chain(model.public_view(world, publish_age)), kt)
    truth = Truth(world)
    know = knowledge_of(world, truth, timing, seed)
    rng = random.Random(f"controls-{seed}")
    key_of = {s.idx: (s.tx.id, s.i) for s in obs.spends}
    idx_of = {k: i for i, k in key_of.items()}
    rows = {e: dict.fromkeys(COUNTS, 0) for e in range(1, max(b["epoch"] for b in obs.blocks) + 1)}
    later = {e: [s.idx for s in obs.spends if s.E > e] for e in rows}
    for t in truth.payees.values():
        r = rows[t["epoch"]]
        r["payees"] += 1
        r["swept"] += t["swept"]
        r["with_spend"] += bool(t["ordinary"])
        r["swept_with_spend"] += t["swept"] and bool(t["ordinary"])

    # the colluder
    for c in colluder.Colluder(obs, know).claims():
        r = rows[c["epoch"]]
        if c["claim"] is None:
            r["ambiguous" if c["candidates"] else "none"] += 1
            continue
        r["claims"] += 1
        v = truth.verdict(c["person"], key_of[c["claim"]])
        if v == "reached":
            r["reached"] += 1
            r["reached_swept"] += truth.payees[c["person"]]["swept"]
        else:
            r["wrong_sweep" if v == "sweep" else "wrong_other"] += 1

    # control: the knowledge shuffled. A payee is handed their own release with probability 1 / payees, so the chance expectation of
    # right claims is the colluder's reached count divided by the number of payees
    n = len(truth.payees)
    for c in colluder.Colluder(obs, shuffled(know, rng)).claims():
        t = truth.payees[c["person"]]
        if c["claim"] is not None:
            rows[t["epoch"]]["shuffled_claims"] += 1
            rows[t["epoch"]]["shuffled_right"] += truth.verdict(c["person"], key_of[c["claim"]]) == "reached"
    for r in rows.values():
        r["shuffled_expected"] = r["reached"] / n if n else 0.0

    for person, t in truth.payees.items():
        r = rows[t["epoch"]]
        # control: the oracle knows every later spend and claims one; scored by the same verdict
        if t["ordinary"]:
            r["oracle_made"] += 1
            r["oracle_right"] += truth.verdict(person, key_of[min(idx_of[k] for k in t["ordinary"])]) == "reached"
        # control: knows nothing: any spend of a later epoch
        universe = later[t["epoch"]]
        if universe:
            r["guess_made"] += 1
            r["guess_right"] += truth.verdict(person, key_of[rng.choice(universe)]) == "reached"
            r["guess_expected"] += len(t["ordinary"]) / len(universe)

    # baseline: 22.1's observer ALONE (its own two joins on each release note). It holds no name, so it names nobody; these are the
    # releases whose money it follows anyway
    notes = {p["commitment"]: p for p in obs.pub_list}
    for person, t in truth.payees.items():
        res = obs.follow_public(notes[world.notes[t["nid"]]["commitment"]], (FEE_ONE_INPUT, FEE_TWO_INPUT))
        if len(res["direct"]) == 1:
            got = [res["direct"][0]]
        elif not res["direct"] and len(res["sweep_pairs"]) == 1:
            got = list(res["sweep_pairs"][0])
        else:
            continue
        r = rows[t["epoch"]]
        r["alone_matched"] += 1
        vs = {truth.verdict(person, key_of[i]) for i in got}
        r["alone_right" if vs == {"reached"} else "alone_sweep" if vs == {"sweep"} else "alone_other"] += 1
    return rows
