"""Story 22.13 (D-836, D-906 item 3: the measurement only): the STANDING world. [RESEARCH-GRADE] [CANDIDATE]

22.1's `model.generate` gives every recipient and every release a FRESH owner and has no order inside an epoch (public notes first, then the profile's
payments in list order). The arms of Story 22.13 need what it lacks: a worker who already holds notes (an age-0 partner for arm (a)) and a real payment
the worker owes in the release epoch (arm (b)). This generator keeps the loop of `model.generate` (the same note, payment and block records, the frozen k
table and the byte-exact fees) and changes only who owns what and in which order:

  * a PERSON is the unit: a stable id, a city drawn ONCE from the roster law, and a set of unspent notes; every note has one owner; a two-input payment
    spends two notes of ONE person (the circuit has one key: `circuits/plonk/payment2/circuit.go`);
  * every event has a time t in [0, 1) inside its epoch and runs in time order (ties by creation counter); a note exists only for an event with a later t;
  * every random decision draws from its own stream `random.Random(f"{seed}-{purpose}-{epoch}-{index}")`, so the arms (policies of the WORKER's wallet on
    the release note, `arms.py`) differ only by their own policy: the persons, the releases and the ordinary event schedule are equal across arms.

The READINGS written by this story where the spec left a detail open (each is an assumption, listed in the README):
  * an age-0 note is eligible for a later ordinary event of its owner only when it is a note its owner made or received (`received`, `change`) or a
    release the wallet does not reserve; a coinbase and a Foundation payment wait for the next epoch (coinbase maturity), as 22.20 had them;
  * the weight of an age-0 note is `PeopleProfile.hazard` at age 1 for its own kind (the fast end of the holding mixture for `received`, the change
    hazard for `change`, `release_hazard` for a release);
  * an ordinary payment's amount is the event's OWN draw (`PeopleProfile.pay_amount` on an unbounded note), and the policy never changes it; only the
    clamp to what the chosen inputs can pay (22.20's own fallback) depends on the inputs;
  * a release a wallet sweeps is RESERVED (not an ordinary input) until swept, as the wallet's own rule for an award note (`docs/wallet/wallet-ux.md` section 10);
  * a (b) direct payment needs `v + FEE_ONE_INPUT < A` strictly (a positive change).
"""
import bisect
import heapq
import itertools
import math
import os
import random
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(HERE, "..", "linkage_observer"))
sys.path.insert(0, os.path.join(HERE, "..", "traffic_profiles"))
import arms  # noqa: E402
import model  # noqa: E402
import profiles  # noqa: E402
from ktable import COIN, FEE_ONE_INPUT, FEE_TWO_INPUT, owed as owed_of  # noqa: E402

EPOCHS = 6                      # 22.24's compressed horizon: epoch 0 creates notes, payments in epochs 1..5
ARMS = ("today", "a", "b", "b_strict")
TIMINGS = ("spread", "end")
ACTIVITIES = (0.2, 2.0)         # persons per payment an epoch: ~5 payments a person an epoch, or ~1 in 2 epochs (assumptions)
EQUAL_SHARES = (0.0, 0.3)       # the share of releases whose amount is one of STAGE_AMOUNTS_AGC (assumption: the room's "some")
STAGE_AMOUNTS_AGC = (10, 25, 50, 100, 250)
PARTNER_MIN_SHARE = 0.25        # arm (a): a partner is worth at least this share of the release (assumption)
PARTNER_SENSITIVITY = (0.1, 1.0)
SWEEP_SHARE = 0.8               # 22.20's `sweep_share`: a worker's wallet sweeps with this probability
PAYER_DRAWS = 20
AGE0_KINDS = ("received", "change", "release")
PUBLIC_KINDS = ("coinbase", "foundation", "release")
ORDINARY_KINDS = ("ordinary", "direct")   # a payment the person owes; a sweep and a merge are the wallet's own


def stream(seed, purpose, epoch=0, index=0):
    """One random stream per decision (the common random numbers of the arms)."""
    return random.Random(f"{seed}-{purpose}-{epoch}-{index}")


class Person:
    __slots__ = ("id", "city", "notes", "cur_release")

    def __init__(self, pid, city):
        self.id, self.city, self.notes, self.cur_release = pid, city, [], None


class Release:
    """A release note paid to a worker (a person made for it). `feasible_*` are counted where the arm could act, `done` is what the wallet did."""
    __slots__ = ("idx", "epoch", "k", "worker", "amount", "t", "sweeps_it", "frac_s", "frac_m", "nid", "swept_nid", "sweep_pid", "merge_pid",
                 "direct_pid", "feasible_a", "feasible_b", "done", "stranded", "merge_partner")

    def __init__(self, idx, epoch, k, worker, amount, t, sweeps_it, frac_s, frac_m):
        self.idx, self.epoch, self.k, self.worker, self.amount, self.t = idx, epoch, k, worker, amount, t
        self.sweeps_it, self.frac_s, self.frac_m = sweeps_it, frac_s, frac_m
        self.nid = self.swept_nid = self.sweep_pid = self.merge_pid = self.direct_pid = self.merge_partner = None
        self.feasible_a = self.feasible_b = self.stranded = False
        self.done = None


class StandingWorld(model.World):
    """A `model.World` (so `model.public_view` and 22.1's observer run on it unchanged) with persons, times and the releases' own records."""

    def __init__(self):
        super().__init__()
        self.persons, self.releases, self.stats, self.schedule = [], [], {}, {}
        self.params = {}


def _hex(rng):
    return f"{rng.getrandbits(256):064x}"


def fit_amount(v0, room, u):
    """22.20's clamp of an unbounded draw `v0` to what the inputs can pay (`PeopleProfile.pay_amount`'s own fallback: 50 to 95 % of what is left, rounded to
    0.01 AGC); None when the note cannot pay."""
    if room <= 0:
        return None
    v = v0
    if v >= room or v <= 0:
        v = int(room * (0.5 + 0.45 * u))
    v = v // (COIN // 100) * (COIN // 100)
    return v if 0 < v < room else None


def generate_standing(volume, timing, arm, seed, kt, pops, activity, equal_share, partner_min_share=PARTNER_MIN_SHARE, epochs=EPOCHS):
    if arm not in ARMS:
        raise ValueError(f"arm is one of {ARMS}")
    if timing not in TIMINGS:
        raise ValueError(f"timing is one of {TIMINGS}")
    if volume < 1 or activity <= 0 or not 0 <= equal_share <= 1 or partner_min_share < 0:
        raise ValueError("volume at least 1, activity above 0, equal_share in [0, 1], partner_min_share not negative")
    cum = profiles.population_cumulative(pops)
    w = StandingWorld()
    w.params = dict(volume=volume, timing=timing, arm=arm, seed=seed, activity=activity, equal_share=equal_share, partner_min_share=partner_min_share,
                    epochs=epochs)
    pol = arms.policy(arm)
    persons, kind = w.persons, {}
    hz = profiles.PeopleProfile(volume, epochs=epochs, city_populations=pops)   # its `hazard` only; `kind` is OUR note-kind map
    hz.kind = kind
    amt = profiles.PeopleProfile(volume, epochs=epochs, city_populations=pops)  # its `pay_amount` only (its scratch maps are never read)
    chain_rng = random.Random(f"{seed}-chain-{arm}")   # opaque commitments, nullifiers, ids and roots: they carry no behaviour
    reserved = set()                                   # release notes the wallet does not offer to ordinary payments (until swept, or the epoch's end)
    F1, F2 = FEE_ONE_INPUT, FEE_TWO_INPUT

    def new_person():
        pid = len(persons)
        persons.append(Person(pid, min(bisect.bisect_left(cum, stream(seed, "city", 0, pid).random()), len(cum) - 1)))
        return pid

    def new_note(amount, epoch, t, nkind, owner):
        nid = len(w.notes)
        w.notes[nid] = dict(commitment=_hex(chain_rng), amount=amount, stamp=epoch, public=nkind if nkind in PUBLIC_KINDS else False, owner=owner, t=t,
                            kind=nkind)
        kind[nid] = nkind
        if nkind != "dust":                              # a zero-valued note is never spent
            persons[owner].notes.append(nid)
        return nid

    def payment(epoch, t, pkind, person, ins, outs, fee, blk):
        """`outs` = [(amount, owner, kind)] in WIRE order. Conservation is asserted: in = out + owed + fee."""
        ages = [epoch - w.notes[i]["stamp"] for i in ins]
        owed_l = [owed_of(w.notes[i]["amount"], kt.k(a)) for i, a in zip(ins, ages)]
        total = sum(w.notes[i]["amount"] for i in ins)
        assert total == sum(o[0] for o in outs) + sum(owed_l) + fee, "a payment must conserve value"
        for i in ins:
            persons[w.notes[i]["owner"]].notes.remove(i)
        out_ids = [new_note(a, epoch, t, k, o) for a, o, k in outs]
        change = next((n for n, (_a, o, k) in zip(out_ids, outs) if o == person and k in ("change", "dust")), out_ids[-1])
        pid = _hex(chain_rng)
        pay = dict(id=pid, epoch=epoch, inputs=list(ins), outputs=out_ids, change=change, fee=fee, owed=owed_l, ages=ages,
                   cities=[persons[person].city for _ in ins], root_lag=chain_rng.randint(1, 3), nullifiers=[_hex(chain_rng) for _ in ins],
                   t=t, kind=pkind, person=person)
        w.payments.append(pay)
        blk["payments"].append(len(w.payments) - 1)
        for i in ins:
            w.input_of[i] = len(w.payments) - 1
        return pid

    base = max(20, round(volume * activity))
    for _ in range(base):
        new_person()
    due = []                                          # end timing: the releases whose sweep is the NEXT epoch's first act

    for epoch in range(epochs):
        blk = dict(epoch=epoch, root=_hex(chain_rng), public_ids=[], payments=[])
        w.blocks.append(blk)
        st = w.stats[epoch] = dict.fromkeys(
            ("ord_events", "ord_done", "dropped_no_payer", "dropped_cannot_pay", "ord_age0", "ord2_age0", "ord_two_input", "direct", "sweeps",
             "merges", "merge_infeasible", "stranded", "stranded_agc", "sweep_skipped"), 0)
        heap, seq = [], itertools.count()

        def push(t, what, data=None):
            heapq.heappush(heap, (t, next(seq), what, data))

        for r in due:
            push(0.0, "sweep", r)
        due = []
        spec = profiles.PeopleProfile(volume, epochs=epochs, city_populations=pops).public_notes(epoch, stream(seed, "public", epoch, 0))
        this_releases = []
        for k, (pk, amount) in enumerate(spec):
            if pk == "release":
                coin = stream(seed, "equal", epoch, k)
                if coin.random() < equal_share:
                    amount = STAGE_AMOUNTS_AGC[coin.randrange(len(STAGE_AMOUNTS_AGC))] * COIN
                t = 1.0 if timing == "end" else stream(seed, "pubtime", epoch, k).random()
                r = Release(len(w.releases), epoch, k, new_person(), amount, t, stream(seed, "sweepcoin", epoch, k).random() < SWEEP_SHARE,
                            stream(seed, "sweeptime", epoch, k).random(), stream(seed, "mergetime", epoch, k).random())
                w.releases.append(r)
                this_releases.append(r)
                push(t, "pub", (k, pk, amount, r.worker, r))
            else:
                owner = stream(seed, "owner", epoch, k).randrange(base)
                push(stream(seed, "pubtime", epoch, k).random(), "pub", (k, pk, amount, owner, None))
        times = []
        if epoch >= 1:
            for i in range(volume):
                t = stream(seed, "ordtime", epoch, i).random()
                times.append(t)
                push(t, "ord", i)
        w.schedule[epoch] = times
        n_range = len(persons)

        def eligible(p, t):
            out = []
            for nid in p.notes:
                n = w.notes[nid]
                if n["stamp"] < epoch:
                    ok = True
                else:
                    ok = n["t"] < t and n["kind"] in AGE0_KINDS and nid not in reserved
                if ok and nid not in reserved and kind[nid] != "dust":
                    out.append(nid)
            return out

        while heap:
            t, _s, what, data = heapq.heappop(heap)
            if what == "pub":
                k, pk, amount, owner, r = data
                nid = new_note(amount, epoch, t, pk, owner)
                blk["public_ids"].append(nid)
                if r is None:
                    continue
                r.nid = nid
                if epoch == 0:
                    continue                               # epoch 0 creates notes only: no payment, no sweep, no stranding
                persons[owner].cur_release = r
                if timing == "end":                        # made after every payment of the epoch: never age 0; the sweepers sweep next epoch at age 1
                    if r.sweeps_it and not pol.strand:
                        reserved.add(nid)
                        due.append(r)
                    continue
                if pol.sweeps:
                    if r.sweeps_it:
                        reserved.add(nid)
                        push(arms.sweep_time(t, r.frac_s), "sweep", r)
                else:                                      # (b): the release waits for a real payment of the worker's; a sweep at the close is the fallback
                    reserved.add(nid)
                    if r.sweeps_it and pol.fallback:
                        push(arms.fallback_time(t), "sweep", r)
            elif what == "sweep":
                r = data
                if r.done is not None:
                    continue                               # (b): a real payment already spent it
                if r.nid not in persons[r.worker].notes:
                    st["sweep_skipped"] += 1
                    continue
                age = epoch - w.notes[r.nid]["stamp"]
                room = w.notes[r.nid]["amount"] - owed_of(w.notes[r.nid]["amount"], kt.k(age)) - F1
                if room <= 0:
                    st["sweep_skipped"] += 1
                    reserved.discard(r.nid)
                    continue
                reserved.discard(r.nid)
                outs = [(room, r.worker, "received"), (0, r.worker, "dust")]
                if stream(seed, "slot", epoch, f"s{r.idx}").random() < 0.5:
                    outs.reverse()
                r.sweep_pid = payment(epoch, t, "sweep", r.worker, [r.nid], outs, F1, blk)
                r.swept_nid = next(n for n in w.payments[-1]["outputs"] if w.notes[n]["amount"] == room)
                r.done = "swept"
                st["sweeps"] += 1
                if timing == "spread" and pol.sweeps:
                    push(arms.merge_time(t, r.frac_m), "merge", r)   # arm (a)'s act; on `today` only its feasibility is counted
            elif what == "merge":
                r = data
                if r.swept_nid not in persons[r.worker].notes:   # an ordinary payment spent the swept note first
                    if pol.merges:
                        st["merge_infeasible"] += 1
                    continue
                held = [(nid, w.notes[nid]["amount"], w.notes[nid]["stamp"], w.notes[nid]["t"], w.notes[nid]["kind"]) for nid in persons[r.worker].notes]
                best = arms.pick_partner(held, r.swept_nid, epoch, t, r.amount, partner_min_share)
                if best is None:
                    if pol.merges:
                        st["merge_infeasible"] += 1
                    continue
                r.feasible_a = True
                if not pol.merges:
                    continue
                total = w.notes[r.swept_nid]["amount"] + w.notes[best]["amount"]
                outs = [(total - F2, r.worker, "received"), (0, r.worker, "dust")]
                if stream(seed, "slot", epoch, f"m{r.idx}").random() < 0.5:
                    outs.reverse()
                r.merge_partner = best
                r.merge_pid = payment(epoch, t, "merge", r.worker, [r.swept_nid, best], outs, F2, blk)
                r.done = "merged"
                st["merges"] += 1
            else:                                          # an ordinary event
                i = data
                st["ord_events"] += 1
                ev = stream(seed, "ev", epoch, i)
                us = [ev.random() for _ in range(PAYER_DRAWS + 4)]
                v0 = amt.pay_amount(10 ** 30, 0, stream(seed, "amount", epoch, i))   # the event's OWN amount, whoever pays and whatever they hold

                def covers(p):
                    """(b): the payer holds a release of this epoch, created before t and still reserved, that pays v0 and the one-input fee ALONE."""
                    q = p.cur_release
                    return (timing == "spread" and q is not None and q.nid is not None and q.t < t and arms.covers_alone(v0, q.amount, F1)
                            and q.nid in p.notes and q.nid in reserved)

                payer, el = None, None
                for u in us[:PAYER_DRAWS]:
                    p = persons[int(u * n_range)]
                    el = eligible(p, t)
                    if el or (pol.direct and covers(p)):
                        payer = p
                        break
                if payer is None:
                    st["dropped_no_payer"] += 1
                    continue
                rel = payer.cur_release
                if timing == "spread" and rel is not None and rel.nid is not None and rel.t < t and arms.covers_alone(v0, rel.amount, F1):
                    rel.feasible_b = True                  # counted in every arm: the world offers the payment, whether or not the wallet used it
                rec_i = int(us[PAYER_DRAWS] * n_range)
                if rec_i == payer.id:
                    rec_i = (rec_i + 1) % n_range
                slot_flip = us[PAYER_DRAWS + 2] < 0.5
                if pol.direct and covers(payer):
                    outs = [(v0, rec_i, "received"), (rel.amount - F1 - v0, payer.id, "change")]
                    if slot_flip:
                        outs.reverse()
                    reserved.discard(rel.nid)
                    rel.direct_pid = payment(epoch, t, "direct", payer.id, [rel.nid], outs, F1, blk)
                    rel.done = "direct"
                    st["direct"] += 1
                    st["ord_done"] += 1
                    st["ord_age0"] += 1
                    continue
                if not el:
                    st["dropped_no_payer"] += 1
                    continue
                wr = stream(seed, "weights", epoch, i)
                keyed = []
                for nid in sorted(el):
                    wt = hz.hazard(nid, max(1, epoch - w.notes[nid]["stamp"]))
                    u = wr.random()
                    if wt > 0:
                        keyed.append((math.log(max(u, 1e-300)) / max(1e-9, wt), nid))
                if not keyed:
                    st["dropped_no_payer"] += 1
                    continue
                keyed.sort(reverse=True)
                two = us[PAYER_DRAWS + 1] < hz.two and len(keyed) >= 2
                ins = [keyed[0][1]] + ([keyed[1][1]] if two else [])
                fee = F2 if two else F1
                ages = [epoch - w.notes[n]["stamp"] for n in ins]
                owed_l = [owed_of(w.notes[n]["amount"], kt.k(a)) for n, a in zip(ins, ages)]
                total = sum(w.notes[n]["amount"] for n in ins)
                floor = sum(owed_l) + fee
                v = fit_amount(v0, total - floor, us[PAYER_DRAWS + 3])
                if v is None:
                    st["dropped_cannot_pay"] += 1
                    continue
                outs = [(v, rec_i, "received"), (total - floor - v, payer.id, "change")]
                if slot_flip:
                    outs.reverse()
                payment(epoch, t, "ordinary", payer.id, ins, outs, fee, blk)
                st["ord_done"] += 1
                st["ord_two_input"] += two
                if 0 in ages:
                    st["ord_age0"] += 1
                    st["ord2_age0"] += two and ages == [0, 0]

        # ---- the epoch's end
        for p in persons:
            p.cur_release = None
        pending = {r.nid for r in due}
        for r in this_releases:
            if epoch >= 1 and pol.strand and r.nid in persons[r.worker].notes:
                persons[r.worker].notes.remove(r.nid)      # Jean's condition: a release not spent at age 0 is never spent at age 1 or more
                r.stranded, r.done = True, "stranded"
                st["stranded"] += 1
                st["stranded_agc"] += w.notes[r.nid]["amount"] / COIN
            if r.nid not in pending:
                reserved.discard(r.nid)
    return w
