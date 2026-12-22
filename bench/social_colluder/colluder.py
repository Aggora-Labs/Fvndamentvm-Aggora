"""Story 22.28 (D-836): the scripted aggora.org. [RESEARCH-GRADE] [CANDIDATE]

A MODEL of the social layer acting beyond its design with what the design gives it and no more (README, "The knowledge"). It is not an
attack on aggora.org; aggora.org's own security is out of scope (D-802).

Its inputs are exactly two: 22.1's observer built on a validated public chain (22.1's statement, not edited), and a KNOWLEDGE record
checked here by `validate_knowledge` (a field outside the list is refused, as `statement.validate_chain` refuses one). This module
imports nothing that holds the ground truth (a test greps it).

The joins, per release paid to a person (amount A and epoch e known; F is the one-input fee floor):
  J1 the release is spent as it is: the later spends whose `owed` and age fit a note of A stamped e. Skipped for nobody.
  J2 the wallet swept it at age 0 (so the sweep itself says nothing): the swept note is worth A - F, stamped e; look THAT up.
     Not tried when the release was timed at the epoch's end (no age-0 sweep was possible).
  J3 the wallet swept it later: a one-input, floor-fee payment found by J1 would leave A - owed - F, stamped with its epoch; look that
     up. For a release timed at the epoch's end the sweep is looked for in the very next epoch alone (matched by time as well).
  A spend that J3 explains as a sweep is not itself a candidate. The colluder CLAIMS a payee's spend only when exactly ONE candidate
  remains. `owed` and the age give an exact interval (ktable), so "fits" is exact.
Story 24.7a (D-907): the live wire carries NO age (the circuit keeps it private), so on a chain read from a node the age is not there to read: 22.1's observer then
hypothesises EVERY age for a spend (`owed` alone, still exact for each age) and a spend can fit a note of A stamped e under more than one hypothesis. The joins
are unchanged and run on either reading; with no age they leave more candidates, so fewer claims are made (the figures are the model's, `README.md`). The reading
WITH the age is a COUNTERFACTUAL of the pre-24.7a wire, kept to compare the two on one world.
That a sweep is one input, pays the floor fee, keeps the value and has no change is read from the wallet's open source; it is a
hypothesis about behaviour, not a datum about any person.
"""
import bisect
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "linkage_observer"))
from ktable import FEE_ONE_INPUT  # noqa: E402
from statement import ForbiddenField  # noqa: E402

KNOWLEDGE_FORMAT = "agc-social-knowledge-v1"
# every field the scripted aggora.org may hold; the README's table says where each comes from
ALLOWED = {
    "knowledge": {"format", "payees"},
    "payee": {"person", "one_time_key", "releases"},
    "release": {"commitment", "amount", "epoch", "at_epoch_end"},
}


def _exactly(level, rec):
    if not isinstance(rec, dict):
        raise ForbiddenField(f"{level}: expected an object")
    extra = set(rec) - ALLOWED[level]
    if extra:
        raise ForbiddenField(f"{level}: field(s) {sorted(extra)} are not something the social layer holds")
    missing = ALLOWED[level] - set(rec)
    if missing:
        raise ForbiddenField(f"{level}: required field(s) {sorted(missing)} are missing")


def validate_knowledge(knowledge, public_notes):
    """Return the knowledge if it holds only the listed fields and every release is a public RELEASE note of the chain with that amount
    and epoch (what the lookup by the one-time key returns today). Raise ForbiddenField otherwise."""
    _exactly("knowledge", knowledge)
    if knowledge["format"] != KNOWLEDGE_FORMAT:
        raise ForbiddenField(f"knowledge: format must be {KNOWLEDGE_FORMAT}")
    on_chain = {n["commitment"]: n for n in public_notes if n["kind"] == "release"}
    persons, used = set(), set()
    for p in knowledge["payees"]:
        _exactly("payee", p)
        if p["person"] in persons:
            raise ForbiddenField(f"payee: {p['person']!r} appears twice")
        persons.add(p["person"])
        for r in p["releases"]:
            _exactly("release", r)
            if not isinstance(r["at_epoch_end"], bool):
                raise ForbiddenField("release: at_epoch_end is a boolean")
            note = on_chain.get(r["commitment"])
            if note is None or note["amount"] != r["amount"] or note["stamp"] != r["epoch"]:
                raise ForbiddenField("release: not a release note of this chain with that amount and epoch")
            if r["commitment"] in used:
                raise ForbiddenField("release: one release is claimed for two payees")
            used.add(r["commitment"])
    return knowledge


class Colluder:
    def __init__(self, obs, knowledge):
        # Story 24.7a: the colluder used to REFUSE a chain without the age (its joins were written for the pre-24.7a wire, which published it). The live wire has none,
        # so it runs on both readings; `age_published` says which one it ran on.
        self.age_published = obs.age_published is not False
        self.obs = obs
        self.knowledge = validate_knowledge(knowledge, obs.pub_list)

    def lookup(self, stamp, amount):
        """The spends (age >= 1) that can be a note of exactly `amount` stamped `stamp`, from 22.1's own pool of that stamp."""
        if amount <= 0:
            return []
        pool = self.obs.pool(stamp)
        lo = bisect.bisect_left(pool.los, amount - pool.w)
        hi = bisect.bisect_right(pool.los, amount)
        return [pool.ids[i] for i in range(lo, hi) if pool.his[i] >= amount]

    def candidates(self, release):
        """The spends that can be this payee's first ordinary payment after the release (J1 to J3)."""
        amount, epoch, at_end = release["amount"], release["epoch"], release["at_epoch_end"]
        direct = self.lookup(epoch, amount)                                        # J1
        after = set() if at_end else set(self.lookup(epoch, amount - FEE_ONE_INPUT))  # J2
        sweeps = set()
        for f in direct:                                                           # J3
            s = self.obs.spends[f]
            if len(s.tx.spends) != 1 or s.tx.fee != FEE_ONE_INPUT or (at_end and s.E != epoch + 1):
                continue
            onward = [g for g in self.lookup(s.E, amount - s.owed - s.tx.fee) if g != f]
            if onward:
                sweeps.add(f)
                after.update(onward)
        return sorted(after | (set(direct) - sweeps))

    def claims(self):
        """One row per release of each payee: how many candidates, and the claimed spend when there is exactly one."""
        out = []
        for p in self.knowledge["payees"]:
            for r in p["releases"]:
                c = self.candidates(r)
                out.append(dict(person=p["person"], epoch=r["epoch"], candidates=len(c), claim=c[0] if len(c) == 1 else None))
        return out
