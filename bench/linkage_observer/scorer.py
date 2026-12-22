"""The scorer: the ONLY reader of the wallets' ground truth (`agc-linkage-truth-v1`, README). It scores every match right or wrong.

Truth format: {"format": "agc-linkage-truth-v1", "spends": [{"payment": <payment id>, "input": 0|1, "commitment": <hex of the
note really spent>}], "changes": [{"payment": <payment id>, "commitment": <hex of that payment's own change output>}]}. Model mode writes it
(`model.truth_of`); the private network's driver export is NOT BUILT yet (README). `changes` is OPTIONAL: since Story 24.7a the wire does not say which of a
payment's two output slots is the change, so only the payer's wallet knows, and a truth without it leaves the change-chain figure NOT MEASURED.
A claim is (spend idx, entity) where an entity is ("tx", tx idx) (the spend is an output of that payment) or ("public", commitment).
"""
import random

from model import TRUTH_FORMAT


class TruthError(ValueError):
    pass


class Scorer:
    def __init__(self, obs, truth):
        if truth.get("format") != TRUTH_FORMAT:
            raise TruthError(f"truth format must be {TRUTH_FORMAT}")
        self.obs = obs
        by_key = {(r["payment"], r["input"]): r["commitment"] for r in truth["spends"]}
        self.change_commit = {r["payment"]: r["commitment"] for r in truth.get("changes", [])}   # payment id -> the commitment of its change output
        pubs = {p["commitment"] for p in obs.pub_list}
        self.creator, self.spent_commit = {}, {}
        for s in obs.spends:
            c = by_key.get((s.tx.id, s.i))
            if c is None:
                continue
            self.spent_commit[s.idx] = c
            if c in obs.commit_to_tx:
                self.creator[s.idx] = ("tx", obs.commit_to_tx[c][0].idx)
            elif c in pubs:
                self.creator[s.idx] = ("public", c)

    def universe(self, s):
        """What a guesser who knows only the public stamp epoch(s) chooses among: the epoch's payments and public notes."""
        epochs = {e for (e, _lo, _hi) in self.obs._hyps_cached(s)} or {s.E}
        n = 0
        for e in epochs:
            n += len(self.obs.txs_by_epoch.get(e, [])) + len(self.obs.pubs_by_stamp.get(e, []))
        return max(n, 1)

    def score(self, claims, rng=None):
        """claims: list of (spend idx, entity). Returns precision, counts, and what a random guess scores on the same spends."""
        right = wrong = unscorable = 0
        exp_random = 0.0
        for sidx, ent in claims:
            true = self.creator.get(sidx)
            if true is None:
                unscorable += 1
                continue
            if true == ent:
                right += 1
            else:
                wrong += 1
            exp_random += 1.0 / self.universe(self.obs.spends[sidx])
        made = right + wrong
        out = dict(matches_made=made, right=right, false_positives=wrong, unscorable=unscorable,
                   precision=(right / made) if made else None, false_positive_rate=(wrong / made) if made else None,
                   random_guess_precision=(exp_random / made) if made else None)
        if rng is not None and made:
            hit = 0
            for sidx, ent in claims:
                true = self.creator.get(sidx)
                if true is None:
                    continue
                pick = self._random_entity(self.obs.spends[sidx], rng)
                hit += pick == true
            out["random_guess_precision_empirical"] = hit / made
        return out

    def _random_entity(self, s, rng):
        ents = []
        for e in {e for (e, _lo, _hi) in self.obs._hyps_cached(s)} or {s.E}:
            ents += [("tx", t.idx) for t in self.obs.txs_by_epoch.get(e, [])]
            ents += [("public", p["commitment"]) for p in self.obs.pubs_by_stamp.get(e, [])]
        return rng.choice(ents) if ents else None

    # ---- controls -----------------------------------------------------------------------------------------------------
    def oracle_claims(self, spend_idxs):
        return [(i, self.creator[i]) for i in spend_idxs if i in self.creator]

    def wrong_claims(self, spend_idxs):
        """A deliberately wrong claim for each spend: another entity of the same epoch than the true one."""
        out = []
        for i in spend_idxs:
            true = self.creator.get(i)
            if true is None:
                continue
            s = self.obs.spends[i]
            for e in {e for (e, _l, _h) in self.obs._hyps_cached(s)} or {s.E}:
                alts = [("tx", t.idx) for t in self.obs.txs_by_epoch.get(e, [])] + \
                       [("public", p["commitment"]) for p in self.obs.pubs_by_stamp.get(e, [])]
                alts = [a for a in alts if a != true]
                if alts:
                    out.append((i, alts[0]))
                    break
        return out


def claims_from(res):
    """The claims the observer's matches make: per pinned payment, both spends of its pair; per spend with exactly one candidate
    entity, that one."""
    tx_claims = []
    for r in res["tx"]:
        if r["status"] == "pinned":
            for s in r["pair"]:
                tx_claims.append((s, ("tx", r["tx"])))
    spend_claims = []
    for r in res["spend"]:
        ents = [("tx", t) for t in r["txs"]] + [("public", c) for c in r["public"]]
        if len(ents) == 1:
            spend_claims.append((r["spend"], ents[0]))
    return tx_claims, spend_claims


def pair_scores(res, scorer):
    """Per pinned payment: right when BOTH spends of its pair are really outputs of it."""
    right = wrong = unscorable = 0
    for r in res["tx"]:
        if r["status"] != "pinned":
            continue
        cs = [scorer.creator.get(s) for s in r["pair"]]
        if None in cs:
            unscorable += 1
        elif all(c == ("tx", r["tx"]) for c in cs):
            right += 1
        else:
            wrong += 1
    return dict(pinned_scored=right + wrong, right=right, false_positives=wrong, unscorable=unscorable)
