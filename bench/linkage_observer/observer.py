"""The observer: reads ONLY a validated public chain (statement.py) and reports every join it can make.

The joins, each justified by the statement's fields:
  * the spend's `owed` and `age` give the spent note's amount within an exact interval (ktable.amount_interval) and its creation epoch
    (spend epoch - age): a spend of age >= 1 is one of the outputs of a payment of that epoch, or a public note of that stamp;
  * a payment's outputs total (the amount in, less owed and fee) is known to the same interval, so its two outputs are
    the pair of later spends (created in its epoch) whose amounts sum to it. A payment is PINNED when exactly one such pair exists;
  * age 0 spends carry no amount (owed is 0 at every amount): they are 'unknown amounts', compatible with everything;
  * without the age (second reading) the observer hypothesises each age in turn; `owed == 0` still reveals age 0.
The observer never sees which note a spend spent: candidate sets are what the public fields allow, and a separate scorer
(the only reader of the ground truth) says how often a match is wrong.
"""
import bisect
import random

from ktable import amount_interval

INF = 1 << 90
HYP_CAP = 400  # the most amount hypotheses kept for one payment; past it the payment is 'unconstrained' (counted, never pinned)


class Spend:
    __slots__ = ("idx", "tx", "i", "E", "age", "city", "owed", "nullifier")


class Tx:
    __slots__ = ("idx", "id", "E", "fee", "outs", "root_age", "spends")


class Pool:
    """The spends whose hypothesised stamp is one epoch e: known amount intervals sorted by lo, and the unknown-amount ones."""

    def __init__(self, known, unknown):
        known.sort()
        self.los = [k[0] for k in known]
        self.his = [k[1] for k in known]
        self.ids = [k[2] for k in known]
        self.w = max((k[1] - k[0] for k in known), default=0)
        self.unknown = unknown


class Observer:
    def __init__(self, chain, ktable):
        self.kt = ktable
        self.txs, self.spends = [], []
        self.pubs_by_stamp = {}
        self.txs_by_epoch = {}
        self.blocks = chain["blocks"]
        self.first_epoch = min(b["epoch"] for b in self.blocks)
        self.age_published = None
        root_height = {}
        for b in self.blocks:  # blocks that add no note keep one root: the FIRST height is the root's earliest, never above a later block's
            root_height.setdefault(b["note_root"], b["height"])
        self.city_hist, self.root_age_hist = {}, {}
        self.pub_list = []
        self.commit_to_tx = {}
        for b in self.blocks:
            for n in b.get("public_notes", []):
                self.pub_list.append(n)
                self.pubs_by_stamp.setdefault(n["stamp"], []).append(n)
            for p in b.get("payments", []):
                t = Tx()
                t.idx, t.id, t.E, t.fee, t.outs, t.spends = len(self.txs), p["id"], p["epoch"], p["fee"], p["outputs"], []
                rh = root_height.get(p["root"])
                t.root_age = None if rh is None else b["height"] - rh
                key = "older than the range read" if t.root_age is None else t.root_age
                self.root_age_hist[key] = self.root_age_hist.get(key, 0) + 1
                for j, inp in enumerate(p["inputs"]):
                    s = Spend()
                    s.idx, s.tx, s.i, s.E = len(self.spends), t, j, p["epoch"]
                    s.age, s.city, s.owed, s.nullifier = inp.get("age"), inp["city"], inp["owed"], inp["nullifier"]
                    if self.age_published is None:
                        self.age_published = s.age is not None
                    self.city_hist[s.city] = self.city_hist.get(s.city, 0) + 1
                    self.spends.append(s)
                    t.spends.append(s)
                self.txs.append(t)
                self.txs_by_epoch.setdefault(t.E, []).append(t)
                for pos, c in enumerate(t.outs):
                    self.commit_to_tx[c] = (t, pos)
        self._pools = {}
        self.capped = set()  # payments left unconstrained because they had more than HYP_CAP amount hypotheses

    # ---- amount hypotheses -------------------------------------------------------------------------------------------
    def _span(self, owed, age):
        return amount_interval(owed, self.kt.k(age))

    def spend_hyps(self, s):
        """[(stamp e, lo, hi)] the observer cannot exclude for this spend; hi == INF means an unknown amount (age 0)."""
        if self.age_published:
            if s.age == 0:
                return [(s.E, 0, INF)] if s.owed == 0 else []
            iv = self._span(s.owed, s.age)
            return [(s.E - s.age, iv[0], iv[1])] if iv else []
        if s.owed == 0:
            return [(s.E, 0, INF)]
        out = []
        for n in range(1, s.E - self.first_epoch + 1):
            iv = self._span(s.owed, n)
            if iv:
                out.append((s.E - n, iv[0], iv[1]))
        return out

    def pool(self, e):
        if e not in self._pools:
            known, unknown = [], []
            if self.age_published:
                cand = self.by_stamp_age()
                for s, lo, hi in cand.get(e, []):
                    (unknown if hi == INF else known).append(s.idx if hi == INF else (lo, hi, s.idx))
            else:
                for s in self.spends:
                    for (ee, lo, hi) in self._hyps_cached(s):
                        if ee == e:
                            (unknown if hi == INF else known).append(s.idx if hi == INF else (lo, hi, s.idx))
            self._pools[e] = Pool(known, unknown)
        return self._pools[e]

    def by_stamp_age(self):
        if not hasattr(self, "_bsa"):
            self._bsa = {}
            for s in self.spends:
                for (e, lo, hi) in self.spend_hyps(s):
                    self._bsa.setdefault(e, []).append((s, lo, hi))
        return self._bsa

    def _hyps_cached(self, s):
        if not hasattr(self, "_hc"):
            self._hc = {}
        h = self._hc.get(s.idx)
        if h is None:
            h = self._hc[s.idx] = self.spend_hyps(s)
        return h

    def tx_hyps(self, t):
        """[(lo, hi)] for the payment's outputs total, or None when an input's amount is unknown (age 0): unconstrained."""
        combos = [(0, 0)]
        for s in t.spends:
            hs = self._hyps_cached(s)
            if any(hi == INF for (_e, _lo, hi) in hs):
                return None
            combos = [(a + lo, b + hi) for (a, b) in combos for (_e, lo, hi) in hs]
            if len(combos) > HYP_CAP:
                self.capped.add(t.idx)
                return None
        owed = sum(s.owed for s in t.spends)
        out = [(lo - owed - t.fee, hi - owed - t.fee) for (lo, hi) in combos]
        return [(lo, hi) for (lo, hi) in out if hi >= 0]

    # ---- pair search -----------------------------------------------------------------------------------------------
    def pairs(self, pool, hyps, excl, cap=2, allow_unknown=True):
        """Distinct unordered pairs of spends of the pool whose amounts can sum to one of `hyps` (None: any pair), stopping at `cap`.
        Spends in `excl` are not used (a payment cannot spend its own outputs)."""
        found = set()
        ids = [i for i in pool.ids if i not in excl]
        unk = [i for i in pool.unknown if i not in excl] if allow_unknown else []
        if hyps is None:
            allx = ids + unk
            for a in range(len(allx)):
                for b in range(a + 1, len(allx)):
                    found.add((min(allx[a], allx[b]), max(allx[a], allx[b])))
                    if len(found) >= cap:
                        return sorted(found)
            return sorted(found)
        for a in range(len(unk)):                      # an unknown amount pairs with anything
            for b in range(a + 1, len(unk)):
                found.add((min(unk[a], unk[b]), max(unk[a], unk[b])))
                if len(found) >= cap:
                    return sorted(found)
            for b in ids:
                found.add((min(unk[a], b), max(unk[a], b)))
                if len(found) >= cap:
                    return sorted(found)
        los, his, pid, W = pool.los, pool.his, pool.ids, pool.w
        n = len(los)
        for (Slo, Shi) in hyps:
            for a in range(n):
                if pid[a] in excl:
                    continue
                lo_x, hi_x = los[a], his[a]
                if 2 * lo_x > Shi:
                    break
                j0 = bisect.bisect_left(los, Slo - hi_x - W, a + 1)
                j1 = bisect.bisect_right(los, Shi - lo_x, a + 1)
                need = Slo - hi_x
                for b in range(j0, j1):
                    if his[b] >= need and pid[b] not in excl:
                        x, y = pid[a], pid[b]
                        found.add((min(x, y), max(x, y)))
                        if len(found) >= cap:
                            return sorted(found)
        return sorted(found)

    def eval_tx(self, t):
        hyps = self.tx_hyps(t)
        excl = {s.idx for s in t.spends}
        pr = self.pairs(self.pool(t.E), hyps, excl, 2)
        if hyps is None:
            return dict(tx=t.idx, status="unconstrained", pair=None, capped=t.idx in self.capped)
        if len(pr) == 1:
            return dict(tx=t.idx, status="pinned", pair=pr[0])
        return dict(tx=t.idx, status="none" if not pr else "ambiguous", pair=None)

    # ---- per-spend candidate sets --------------------------------------------------------------------------------------
    def _compatible(self, pool, t, s, lo_s, hi_s):
        excl = {s.idx} | {x.idx for x in t.spends}
        others_unknown = [i for i in pool.unknown if i not in excl]
        hyps = self.tx_hyps(t)
        if hi_s == INF or hyps is None:
            return bool(others_unknown) or any(i not in excl for i in pool.ids)
        if others_unknown:
            return True
        los, his, pid, W = pool.los, pool.his, pool.ids, pool.w
        for (Slo, Shi) in hyps:
            j0 = bisect.bisect_left(los, Slo - hi_s - W)
            j1 = bisect.bisect_right(los, Shi - lo_s)
            need = Slo - hi_s
            for b in range(j0, j1):
                if his[b] >= need and pid[b] not in excl:
                    return True
        return False

    def spend_candidates(self, s):
        """The notes the spend can be. Two sets:
          sound  : every payment of the stamp epoch whose outputs total can hold the spend's amount (one output may never be spent),
                   plus the public notes of the stamp whose amount the spend can equal. The true note is always in it.
          paired : the payments whose OTHER output is also a later spend that fits (the audit's reading); smaller, but it misses the
                   truth when the other output has not been spent.
        Returns dict(spend, txs, public (the paired set), sound_txs, sound_public, size, sound_size)."""
        txs, pubs, stxs, spubs = [], [], [], []
        for (e, lo, hi) in self._hyps_cached(s):
            pool = self.pool(e)
            for t in self.txs_by_epoch.get(e, []):
                if t is s.tx:
                    continue
                hy = self.tx_hyps(t)
                if hy is None or any(Shi >= lo for (_Slo, Shi) in hy):
                    stxs.append(t.idx)
                if self._compatible(pool, t, s, lo, hi):
                    txs.append(t.idx)
            for p in self.pubs_by_stamp.get(e, []):
                if lo <= p["amount"] <= hi:
                    pubs.append(p["commitment"])
                    spubs.append(p["commitment"])
        return dict(spend=s.idx, txs=txs, public=pubs, sound_txs=stxs, sound_public=spubs, size=2 * len(txs) + len(pubs),
                    sound_size=2 * len(stxs) + len(spubs))

    # ---- public notes followed ------------------------------------------------------------------------------------------
    def follow_public(self, p, fees):
        """A public note's amount is exact. Direct: the spends of its stamp whose interval contains it. Past a sweep: pairs of later
        spends (stamp = the note's, the amount of a sweep's two outputs) whose sum plus a fee equals it."""
        e, A = p["stamp"], p["amount"]
        direct = []
        for (s, lo, hi) in self.by_stamp_age().get(e, []) if self.age_published else self._all_hyp_spends(e):
            if hi != INF and lo <= A <= hi:
                direct.append(s.idx)
        sweep = self.pairs(self.pool(e), [(A - f, A - f) for f in fees], set(), 2, allow_unknown=False)
        return dict(commitment=p["commitment"], kind=p["kind"], direct=direct, sweep_pairs=sweep)

    def _all_hyp_spends(self, e):
        out = []
        for s in self.spends:
            for (ee, lo, hi) in self._hyps_cached(s):
                if ee == e:
                    out.append((s, lo, hi))
        return out


def sample(rng, items, k):
    return list(items) if k is None or len(items) <= k else rng.sample(items, k)


def analyse(obs, fees, sample_txs=150, sample_spends=150, sample_pubs=100, seed=1):
    """Run every join. Returns a dict the report and the scorer consume. Sampling is per epoch (txs) or global (spends, public
    notes) and is RECORDED, so a share is always a share of a named denominator."""
    rng = random.Random(seed)
    res = dict(tx=[], spend=[], public=[], sampling=dict(txs_per_epoch=sample_txs, spends=sample_spends, public_notes=sample_pubs))
    for e in sorted(obs.txs_by_epoch):
        for t in sample(rng, obs.txs_by_epoch[e], sample_txs):
            res["tx"].append(obs.eval_tx(t))
    cand_spends = [s for s in obs.spends if s.E > obs.first_epoch]
    for s in sample(rng, cand_spends, sample_spends):
        res["spend"].append(obs.spend_candidates(s))
    for p in sample(rng, obs.pub_list, sample_pubs):
        res["public"].append(obs.follow_public(p, fees))
    return res
