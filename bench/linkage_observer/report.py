"""The JSON report and the short text report. Every figure carries its input and its false-positive rate; a figure without
the rate is refused (`ReportError`): when there is no ground truth, a figure says NOT MEASURED and why, and is marked unscored."""
import random

from scorer import Scorer, claims_from, pair_scores
from statement import STATEMENT

DISCLAIMER = (
    "WHAT THIS DOES NOT SHOW: real people choose differently; the model's profiles are assumptions; an observer who also sees "
    "the network layer (22.22's spy peer) can do more; nothing here is a guarantee of privacy. [RESEARCH-GRADE] [CANDIDATE]; "
    "nothing here clears I-9; no privacy claim leaves this story (22.29a/b write the sentences)."
)


def observer_cap():
    import observer
    return observer.HYP_CAP


class ReportError(ValueError):
    pass


def fig(data, inputs):
    if "false_positive_rate" not in data:
        raise ReportError("a figure must carry its false-positive rate (or say NOT MEASURED)")
    return dict(data, inputs=inputs)


def _bucket(n):
    for hi, name in ((0, "0"), (1, "1"), (2, "2"), (10, "3-10"), (100, "11-100"), (10**9, ">100")):
        if n <= hi:
            return name


def build_report(obs, res, truth, mode, volume, reading, extra_inputs=None):
    scorer = Scorer(obs, truth) if truth is not None else None
    NM = "NOT MEASURED: no ground truth was given"
    inputs_base = dict(payments=len(obs.txs), spends=len(obs.spends), blocks=len(obs.blocks), reading=reading, mode=mode,
                       volume_per_epoch=volume, sampling=res["sampling"])
    inputs_base.update(extra_inputs or {})
    inputs_base["evaluated_payments_unconstrained_by_hyp_cap"] = sum(1 for r in res["tx"] if r.get("capped"))
    inputs_base["hyp_cap"] = observer_cap()
    rep = dict(header=dict(statement=STATEMENT, disclaimer=DISCLAIMER, inputs=inputs_base), figures={})
    F = rep["figures"]

    # 1. per epoch: payments pinned (outputs matched to exactly one later spend)
    per_epoch = []
    by_e = {}
    for r in res["tx"]:
        by_e.setdefault(obs.txs[r["tx"]].E, []).append(r)
    for e in sorted(by_e):
        rs = by_e[e]
        cnt = {k: sum(1 for r in rs if r["status"] == k) for k in ("pinned", "ambiguous", "none", "unconstrained")}
        row = dict(epoch=e, payments=len(obs.txs_by_epoch[e]), evaluated=len(rs), **cnt,
                   share_of_outputs_matched_to_exactly_one_later_spend=(cnt["pinned"] / len(rs)) if rs else None)
        if scorer:
            ps = pair_scores(dict(tx=rs), scorer)
            row.update(pairs_right=ps["right"], pairs_false_positive=ps["false_positives"],
                       false_positive_rate=(ps["false_positives"] / (ps["right"] + ps["false_positives"])) if ps["right"] + ps["false_positives"] else None)
        else:
            row["false_positive_rate"] = NM
        per_epoch.append(fig(row, dict(payments_in_epoch=row["payments"], evaluated=len(rs), volume_per_epoch=volume)))
    F["per_epoch_outputs_matched_to_one_later_spend"] = per_epoch
    # every payment's own epoch is the epoch of its outputs; the last epochs' outputs have had little time to be spent

    tx_claims, spend_claims = claims_from(res)
    rng = random.Random(7)
    # 2. per spend candidate sets
    sizes = {}
    for r in res["spend"]:
        sizes[_bucket(r["size"])] = sizes.get(_bucket(r["size"]), 0) + 1
    ssizes = {}
    for r in res["spend"]:
        ssizes[_bucket(r["sound_size"])] = ssizes.get(_bucket(r["sound_size"]), 0) + 1
    sets = [dict(spend=obs.spends[r["spend"]].tx.id[:16] + f"#{obs.spends[r['spend']].i}", size=r["size"],
                 candidate_payments=[obs.txs[t].id[:16] for t in r["txs"]] if len(r["txs"]) <= 20 else None,
                 candidate_public_notes=r["public"][:20]) for r in res["spend"][:50]]
    sc = scorer.score(spend_claims, rng) if scorer else dict(false_positive_rate=NM)
    F["per_spend_candidate_sets"] = fig(dict(spends_evaluated=len(res["spend"]), set_size_histogram_notes=sizes, sound_set_size_histogram_notes=ssizes,
                                             spends_with_exactly_one_candidate=len(spend_claims), score_of_those=sc,
                                             false_positive_rate=sc["false_positive_rate"] if scorer else NM,
                                             first_sets=sets, note="size counts notes: two outputs per candidate payment, plus public notes. The paired set needs the other output spent too "
                                                  "(it can miss the truth); the sound set always holds the truth"),
                                        dict(payments=len(obs.txs), spends_evaluated=len(res["spend"]), volume_per_epoch=volume))
    # 3. pinned payments (all epochs), scored two ways
    ps = pair_scores(res, scorer) if scorer else None
    scp = scorer.score(tx_claims, rng) if scorer else dict(false_positive_rate=NM)
    F["pinned_payments_all_epochs"] = fig(dict(evaluated=len(res["tx"]), pinned=len(tx_claims) // 2,
                                               pair_scores=ps, spend_level_score=scp,
                                               false_positive_rate=(ps["false_positives"] / (ps["right"] + ps["false_positives"])
                                                                    if ps and ps["right"] + ps["false_positives"] else (None if scorer else NM))),
                                          dict(payments=len(obs.txs), volume_per_epoch=volume))
    # 4. change chains
    F["change_chain"] = _chains(obs, res, scorer, volume, NM)
    # 5/6. public notes followed, releases past the sweep
    F["public_notes_followed"], F["releases_followed_past_the_sweep"] = _publics(obs, res, scorer, volume, NM)
    # 7. histograms
    F["histograms"] = fig(dict(cities=dict(sorted(obs.city_hist.items(), key=lambda kv: -kv[1])[:30]), cities_distinct=len(obs.city_hist),
                               root_ages_blocks={str(k): v for k, v in sorted(obs.root_age_hist.items(), key=lambda kv: (isinstance(kv[0], str), kv[0] if isinstance(kv[0], int) else 0))},
                               false_positive_rate="not applicable: a count of public fields, no join"),
                          dict(payments=len(obs.txs), spends=len(obs.spends)))
    # 8. controls
    if scorer:
        idxs = [s for s, _ in spend_claims] or [r["spend"] for r in res["spend"]]
        F["controls"] = dict(oracle=scorer.score(scorer.oracle_claims(idxs)), wrong=scorer.score(scorer.wrong_claims(idxs)),
                             false_positive_rate="the oracle must score 100 %, the deliberately wrong set about 0 %")
    return rep


def _chains(obs, res, scorer, volume, NM):
    edges, right, wrong = {}, 0, 0
    for r in res["tx"]:
        if r["status"] != "pinned":
            continue
        t = obs.txs[r["tx"]]
        city = t.spends[0].city
        same = [s for s in r["pair"] if obs.spends[s].city == city]
        if len(same) == 1:
            x = same[0]
            edges[t.idx] = obs.spends[x].tx.idx
            # the change is whichever slot the payer's wallet says (the wire has no role: Story 24.7a); a payment the truth has no change for is not scored
            if scorer and x in scorer.spent_commit and t.id in scorer.change_commit:
                if scorer.spent_commit[x] == scorer.change_commit[t.id]:
                    right += 1
                else:
                    wrong += 1
    lens = {}
    for start in edges:
        n, cur, seen = 0, start, set()
        while cur in edges and cur not in seen:
            seen.add(cur)
            cur = edges[cur]
            n += 1
        lens[n] = lens.get(n, 0) + 1
    true_len = None
    if scorer and scorer.change_commit:
        inv = {}
        for sidx, c in scorer.spent_commit.items():
            inv[c] = obs.spends[sidx].tx.idx
        true_len = {}
        for r in res["tx"]:
            if obs.txs[r["tx"]].id not in scorer.change_commit:
                continue          # no change known for this payment: its true chain is not known either
            n, cur, seen = 0, r["tx"], set()
            while cur not in seen:
                seen.add(cur)
                nxt = inv.get(scorer.change_commit.get(obs.txs[cur].id))
                if nxt is None:
                    break
                cur, n = nxt, n + 1
            true_len[n] = true_len.get(n, 0) + 1
    fpr = (wrong / (right + wrong) if right + wrong else None) if scorer and scorer.change_commit else NM
    return fig(dict(edges_followed=len(edges), edges_right=right, edges_false_positive=wrong,
                    observed_chain_length_histogram_hops=dict(sorted(lens.items())),
                    true_chain_length_histogram_hops_for_the_same_payments=dict(sorted(true_len.items())) if true_len is not None else NM,
                    false_positive_rate=fpr,
                    note="an edge is followed only when exactly one spend of a pinned payment's pair is in the payer's city; "
                         "the chain follows only payments evaluated (sampled), so observed lengths are LOWER BOUNDS"),
               dict(payments=len(obs.txs), evaluated=len(res["tx"]), volume_per_epoch=volume))


def _publics(obs, res, scorer, volume, NM):
    spender_of = {c: i for i, c in scorer.spent_commit.items()} if scorer else {}
    kinds = {}
    sweep_total = sweep_right = sweep_wrong = 0
    for r in res["public"]:
        k = kinds.setdefault(r["kind"], dict(followed=0, unique_direct=0, right=0, false_positives=0, no_direct_candidate=0,
                                              ambiguous=0))
        d = r["direct"]
        if len(d) == 1:
            k["unique_direct"] += 1
            k["followed"] += 1
            if scorer:  # a note never spent (no spender in the truth) matched to a spend is a false positive
                if spender_of.get(r["commitment"]) == d[0]:
                    k["right"] += 1
                else:
                    k["false_positives"] += 1
        elif not d:
            k["no_direct_candidate"] += 1
        else:
            k["ambiguous"] += 1
        if not d and len(r["sweep_pairs"]) == 1 and r["kind"] == "release":
            sweep_total += 1
            if scorer:
                sp = spender_of.get(r["commitment"])
                pair = r["sweep_pairs"][0]
                ok = sp is not None and all(scorer.creator.get(s) == ("tx", obs.spends[sp].tx.idx) for s in pair)
                sweep_right += ok
                sweep_wrong += not ok
    for k in kinds.values():
        n = k["right"] + k["false_positives"]
        k["false_positive_rate"] = (k["false_positives"] / n if n else None) if scorer else NM
    inputs = dict(public_notes_in_chain=len(obs.pub_list), public_notes_evaluated=len(res["public"]), volume_per_epoch=volume)
    a = fig(dict(by_kind=kinds, false_positive_rate=(
        (sum(k["false_positives"] for k in kinds.values()) / max(1, sum(k["right"] + k["false_positives"] for k in kinds.values())))
        if scorer else NM), note="direct: the spend of age >= 1 whose amount interval holds the note's public amount"), inputs)
    b = fig(dict(releases_matched_past_a_sweep=sweep_total, right=sweep_right, false_positives=sweep_wrong,
                 false_positive_rate=(sweep_wrong / (sweep_right + sweep_wrong) if sweep_right + sweep_wrong else None) if scorer else NM,
                 note="L2: a release with no direct spend whose value (less a fee floor) reappears as exactly one pair of later "
                      "spends; zero when the profile has no age-0 sweeps"), inputs)
    return a, b


def _pct(x):
    return "n/a" if x is None or isinstance(x, str) else f"{100 * x:.1f}%"


def text_report(rep):
    h = rep["header"]
    L = ["LINKAGE OBSERVER REPORT (Story 22.1) [RESEARCH-GRADE] [CANDIDATE]", h["disclaimer"], "",
         "Statement: " + h["statement"], "Inputs: " + str({k: v for k, v in h["inputs"].items()}),
         f"Payments left unconstrained by the hypothesis cap ({h['inputs']['hyp_cap']}), among those evaluated: "
         f"{h['inputs']['evaluated_payments_unconstrained_by_hyp_cap']} (a capped payment is never pinned, so the no-age share is biased LOW by them)", ""]
    F = rep["figures"]
    L.append("Outputs matched to exactly one later spend, per epoch (a payment is PINNED when exactly one pair of later spends fits its outputs):")
    for r in F["per_epoch_outputs_matched_to_one_later_spend"]:
        L.append(f"  epoch {r['epoch']:>2}: {r['payments']} payments, {r['evaluated']} evaluated, pinned {r['pinned']} "
                 f"({_pct(r['share_of_outputs_matched_to_exactly_one_later_spend'])}); false-positive rate {_pct(r['false_positive_rate'])}"
                 if not isinstance(r['false_positive_rate'], str) else
                 f"  epoch {r['epoch']:>2}: pinned {r['pinned']} of {r['evaluated']}; false-positive rate {r['false_positive_rate']}")
    c = F["per_spend_candidate_sets"]
    L += ["", f"Per spend: {c['spends_evaluated']} evaluated; paired candidate-set size histogram {c['set_size_histogram_notes']}, sound-set {c['sound_set_size_histogram_notes']}; "
              f"{c['spends_with_exactly_one_candidate']} have exactly one; false-positive rate {_pct(c['false_positive_rate'])}; "
              f"random guess scores {_pct(c['score_of_those'].get('random_guess_precision'))}"]
    p = F["pinned_payments_all_epochs"]
    L.append(f"Pinned payments, all epochs: {p['pinned']} of {p['evaluated']}; false-positive rate {_pct(p['false_positive_rate'])}")
    ch = F["change_chain"]
    L.append(f"Change chains: {ch['edges_followed']} edges followed, lengths {ch['observed_chain_length_histogram_hops']}; "
             f"false-positive rate {_pct(ch['false_positive_rate'])}")
    pn = F["public_notes_followed"]
    for k, v in pn["by_kind"].items():
        L.append(f"Public notes ({k}): {v['unique_direct']} followed to one spend; false-positive rate {_pct(v['false_positive_rate'])}")
    r = F["releases_followed_past_the_sweep"]
    L.append(f"Releases followed past the sweep (L2): {r['releases_matched_past_a_sweep']}; false-positive rate {_pct(r['false_positive_rate'])}")
    hh = F["histograms"]
    L.append(f"Histograms: {hh['cities_distinct']} cities, root ages (blocks) {hh['root_ages_blocks']}")
    if "controls" in F:
        o, w = F["controls"]["oracle"], F["controls"]["wrong"]
        L.append(f"Controls: oracle precision {_pct(o['precision'])}, deliberately wrong precision {_pct(w['precision'])}")
    return "\n".join(L)
