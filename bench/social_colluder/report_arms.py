#!/usr/bin/env python3
"""Story 22.13: the cells `run_arms.py` wrote, as tables, with the controls checked. [RESEARCH-GRADE] [CANDIDATE]

  python3 report_arms.py --out ../../testnet/results/story-22-13

Writes <out>/REPORT.md (every table) and <out>/FOR-THE-ROOM.md (the figures for Heiko and Jean and a section FOR THE FOUNDER; it chooses nothing). Every share is per epoch
of the release with its denominator; there is NO all-epochs share anywhere, and the last epoch is marked "no later spends" where a figure needs later spends. Intervals
are 22.24's functions (Wilson 95 % on pooled counts, the spread of the per-seed shares and their Student t half-width). Every "after" figure is MODELLED.
"""
import argparse
import json
import math
import os
import statistics
import sys

import run_arms as ra  # puts bench/linkage_observer and bench/traffic_profiles on the path
import attacks
import harness_arms
import standing
from report_volumes import seed_half_width, share, table  # 22.24's, reused
from run_volumes import MIN_SEEDS, wilson

NO_LATER = "no later spends"
TIMING_LABEL = {"spread": "releases spread through the epoch", "end": "releases at the epoch's end (L3)"}
ARM_LABEL = {"today": "today (c)", "a": "(a) sweep, then merge", "b": "(b) direct payment", "b_strict": "(b) strict: never spent at age 1+"}
ARM_GROUP = {"today": "all", "a": "use_a", "b": "use_b", "b_strict": "use_b"}
COMMITTED_22_28 = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "testnet", "results", "story-22-28", "cells")


def pct(x):
    return "n/a" if x is None else f"{100 * x:.1f}"


def rows_of(cell):
    """(epoch, row, quoted): `row` is {group: counts, 'world': counts}. The last epoch has no later spends: its denominators show and no share."""
    out = []
    for e in range(1, cell["last_epoch"] + 1):
        r = cell["totals"].get(str(e))
        if r is not None:
            out.append((e, r, e < cell["last_epoch"]))
    return out


def seed_spread(cell, epoch, group="all"):
    """Per seed, the share of that epoch's payees (of the group) reached by the named colluder."""
    return [reached / payees for payees, reached in (s[str(epoch)][group] for s in cell["per_seed"].values() if str(epoch) in s) if payees]


def across(cell, e, group="all"):
    spread = seed_spread(cell, e, group)
    if not spread:
        return "n/a"
    half = seed_half_width(spread)
    return (f"{100 * min(spread):.1f} to {100 * max(spread):.1f} (sd {100 * (statistics.stdev(spread) if len(spread) > 1 else 0):.1f}"
            + ("" if half is None else f", t half-width {100 * half:.1f}") + ")")


def load(out):
    cells = {}
    d = os.path.join(out, "cells")
    if os.path.isdir(d):
        for f in sorted(os.listdir(d)):
            if f.endswith(".json"):
                with open(os.path.join(d, f)) as fh:
                    cells[f[:-5]] = json.load(fh)
    return cells


def name_of(volume, timing, activity, equal, arm, partner=standing.PARTNER_MIN_SHARE):
    return ra.cell_name(timing, volume, activity, equal, arm, partner)


def seeds_note(cell):
    done, planned = len(cell["seeds_done"]), len(cell["seeds_planned"])
    return f"{done} of {planned} seeds" + ("" if done == planned else " (PARTIAL)")


def not_run(volumes, cells):
    """Every planned cell that is absent or partial, as lines (a cell that did not finish is NOT RUN, with the seeds that did)."""
    out = []
    for volume in volumes:
        for n in ra.planned_names([volume]):
            c = cells.get(n)
            if c is None:
                out.append(f"- {n}: NOT RUN")
            elif len(c["seeds_done"]) < len(c["seeds_planned"]):
                out.append(f"- {n}: NOT RUN to the end: {seeds_note(c)}")
    return out


# ---- the tables ----------------------------------------------------------------------------------------------------------------------------------------
def reach_row(arm, cell, e, r, quoted):
    g = ARM_GROUP[arm]
    a, u = r["all"], r[g]
    head = [ARM_LABEL[arm], str(e), str(a["payees"]), "-" if arm == "today" else str(u["payees"])]
    if not quoted:
        return head + [NO_LATER] * 7
    wrong = a["named_wrong_own"] + a["named_wrong_other"]
    return head + [share(a["named_reached"], a["payees"]), across(cell, e), "-" if arm == "today" else share(u["named_reached"], u["payees"]),
                   str(a["named_claims"]), f"{a['named_wrong_own']} / {a['named_wrong_other']}", share(wrong, a["named_claims"]),
                   f"{a['named_ambiguous']} / {a['named_none']}"]


def money_row(arm, e, r, quoted):
    a = r["all"]
    head = [ARM_LABEL[arm], str(e)]
    if not quoted:
        return head + [NO_LATER] * 5
    anon_wrong = a["anon_wrong_own"] + a["anon_wrong_other"]
    return head + [share(a["named_reached_m"], a["payees"]), share(a["anon_reached"], a["payees"]), share(a["anon_reached_m"], a["payees"]),
                   share(anon_wrong, a["anon_claims"]), f"{a['anon_wrong_own']} / {a['anon_wrong_other']}"]


def feasible_row(arm, e, r):
    a = r["all"]
    return [ARM_LABEL[arm], str(e), str(a["payees"]), share(a["feasible_a"], a["payees"]) if arm in ("today", "a") else "not a policy of this arm",
            share(a["feasible_b"], a["payees"]), str(a["done_swept"]), str(a["done_merged"]), str(a["done_direct"])]


def range_row(arm, e, r, quoted):
    a, u = r["all"], r["use_a"]
    w = r["world"]
    head = [ARM_LABEL[arm], str(e), str(a["payees"]), f"{a['rng_0']} / {a['rng_1']} / {a['rng_2']} / {a['rng_3']}",
            f"{u['rng_0']} / {u['rng_1']} / {u['rng_2']} / {u['rng_3']}", f"{a['rng_right']} / {a['rng_wrong']}"]
    prec = "n/a" if not w["picked"] else f"{100 * w['picked_merges'] / w['picked']:.1f} % ({w['picked_merges']} of {w['picked']})"
    return head + [str(w["payments"]), str(w["picked"]), str(w["merges_made"]), prec, f"{w['picked_ordinary']}"]


def pair_row(arm, e, r, quoted):
    a, u = r["all"], r["use_b"]
    head = [ARM_LABEL[arm], str(e), str(a["payees"]), str(a["direct"]), f"{a['direct_both']} / {a['direct_one']}"]
    if not quoted:
        return head + [NO_LATER] * 4
    return head + [f"{a['pair_claims']} / {a['pair_ambiguous']} / {a['pair_none']}", f"{a['pair_right']} / {a['pair_wrong']}",
                   f"{a['one_n']}: {a['one_b1']} / {a['one_b2']} / {a['one_b3']} / {a['one_b4']}", str(a["one_truth_in"])]


def strand_row(e, r):
    a = r["all"]
    return [str(e), str(a["payees"]), share(a["stranded"], a["payees"]), f"{a['stranded_agc']:,.1f}"]


def control_row(arm, e, r, quoted):
    a = r["all"]
    head = [ARM_LABEL[arm], str(e)]
    if not quoted:
        return head + [NO_LATER] * 3
    return head + [f"{a['oracle_right']} of {a['oracle_made']}",
                   f"{a['shuffled_right']} of {a['shuffled_claims']} claims (chance expects {a['shuffled_expected']:.1f} right)",
                   f"{a['guess_right']} of {a['guess_made']} (chance expects {a['guess_expected']:.1f})"]


def world_row(arm, e, r):
    w = r["world"]
    return [ARM_LABEL[arm], str(e), str(w["ord_events"]), str(w["ord_done"]), share(w["ord_age0"], w["ord_done"]), str(w["ord2_age0"]), str(w["sweeps"]),
            str(w["merges"]), str(w["direct"]), f"{w['dropped_no_payer']} / {w['dropped_cannot_pay']}"]


def controls_hold(cells):
    """Per cell, over the quoted epochs of the group `all`: the oracle is all right and made claims; the knows-nothing control made claims and is no further above
    chance than 4 Poisson standard deviations plus one; the shuffled one likewise, and it must have claimed something whenever the colluder itself claimed (a
    colluder that claims nothing leaves a shuffled one nothing to hand out). A control that CLAIMS NOTHING fails."""
    bad = []
    for name, cell in sorted(cells.items()):
        if cell.get("kind") != "arm":
            continue
        tot = {k: sum(r["all"][k] for _e, r, q in rows_of(cell) if q) for k in harness_arms.COUNTS}
        if not tot["oracle_made"] or tot["oracle_right"] != tot["oracle_made"]:
            bad.append(f"{name}: oracle {tot['oracle_right']} of {tot['oracle_made']}")
        if not tot["guess_made"]:
            bad.append(f"{name}: guess made no claim, so it controls nothing")
        if not tot["shuffled_claims"] and tot["named_claims"]:
            bad.append(f"{name}: shuffled made no claim while the colluder made {tot['named_claims']}, so it controls nothing")
        for k, made in (("shuffled", "shuffled_claims"), ("guess", "guess_made")):
            exp, got = tot[f"{k}_expected"], tot[f"{k}_right"]
            if tot[made] and got > exp + 4 * math.sqrt(exp) + 1:
                bad.append(f"{name}: {k} {got} right, chance expects {exp:.1f}")
    return bad


def regression_lines(cells, volumes):
    """Each regression cell against 22.28's committed cell of the same volume and timing, seed by seed."""
    L = []
    for v in volumes:
        for t in standing.TIMINGS:
            c = cells.get(f"regress_{t}_{v}")
            path = os.path.join(COMMITTED_22_28, f"{t}_{v}.json")
            if c is None:
                L.append(f"- {v} an epoch, {t}: NOT RUN")
            elif not os.path.exists(path):
                L.append(f"- {v} an epoch, {t}: the committed 22.28 cell is absent")
            else:
                with open(path) as f:
                    old = json.load(f)
                same = [s for s in c["per_seed"] if s in old["per_seed"] and c["per_seed"][s] == old["per_seed"][s]]
                both = [s for s in c["per_seed"] if s in old["per_seed"]]
                if not both:
                    L.append(f"- {v} an epoch, {t}: no seed in common with 22.28's committed cell (NOT CHECKED)")
                    continue
                L.append(f"- {v} an epoch, {t} (age PUBLISHED, the pre-24.7a reading): {len(same)} of {len(both)} seeds equal 22.28's committed [payees, reached] per epoch"
                         + ("" if len(same) == len(both) else " (DIFFERENT: the extended harness does not reproduce 22.28)"))
    return L


def families_of(volume, cells):
    return [(t, a, q) for t, a, q in ra.families() if name_of(volume, t, a, q, "today") in cells]


def half_widths(cells, volumes):
    """The widest Wilson 95 % half-width of reached / payees (the named colluder, all payees) over the quoted epochs 1 to 4, per volume: what the cells actually reached."""
    out = []
    for v in volumes:
        worst, where = 0.0, None
        for n, c in cells.items():
            if c.get("kind") != "arm" or c["volume"] != v:
                continue
            for e, r, q in rows_of(c):
                iv = wilson(r["all"]["named_reached"], r["all"]["payees"]) if q else None
                if iv and (iv[1] - iv[0]) / 2 > worst:
                    worst, where = (iv[1] - iv[0]) / 2, f"{n}, release epoch {e}"
        out.append(f"- {v} an epoch: widest pooled half-width {100 * worst:.2f} points ({where})" if where else f"- {v} an epoch: no cell")
    return out


def render(cells, volumes):
    L = ["# Story 22.13: the three arms and Jean's condition, measured (model mode)", "", ra.CANNOT_SHOW, "",
         "Generated by `bench/social_colluder/report_arms.py` from `cells/`; do not edit by hand. Read `README.md` beside this file and the Story 22.13 section of "
         "`bench/social_colluder/README.md` first. **No design is chosen here; the arms are policies of a wallet nobody has built, so every figure of an arm is MODELLED.**", "",
         "## Parameters (assumptions written by this story; each can be changed, none is an observation)", ""]
    L += table(["parameter", "values run", "meaning"], [[k, ", ".join(map(str, v["values"])), v["meaning"]] for k, v in ra.PARAMETERS.items()])
    L += ["## Method", "",
          "- **Payee:** the worker paid by a release note of epoch 1 or later; each release makes ONE new person (a worker) who then takes part in ordinary traffic. "
          f"{standing.EPOCHS} epochs, one block an epoch, 22.20's `people` profile for amounts, holding and sweeping, the age HIDDEN (the live wire since Story 24.7a).",
          "- **Reached (person):** exactly ONE candidate AND it is an ordinary payment of the worker made after the release (a direct payment of arm (b) is one); the worker's "
          "own sweep or merge is not. **Reached (money followed):** the spend consumes a note descended from the release through the worker's own outputs.",
          "- **False positive:** a claim that is not reached, split into `own sweep or merge` and `other`; the rate is wrong claims over claims.",
          "- **Groups:** all payees; those who could use arm (a) (an age-0 partner of hidden value existed when the merge was due, spread timing only); those who could use arm (b) "
          "(a real payment of the worker's the release covers ALONE, spread timing only). A feasibility count is taken where the arm could act, not where it did, so the worlds "
          "of the other arms count it too, but the worker is only drawn as a payer when the arm's own wallet would hold a note to pay with: read it in the arm's own cell.",
          "- **Per epoch of the release**, never all epochs together; the last epoch has no later spends, so its reach is not quoted. Under the epoch-end timing arm (a) and "
          "the direct payment of (b) are infeasible by construction (the release is made after every payment of the epoch, so it is never age 0), and every release of "
          "(b) strict is stranded.",
          "- **Intervals:** 22.24's Wilson 95 % on pooled counts, beside it the spread of the per-seed shares and the Student t half-width of their mean. The cells of one "
          "family share their seeds, so the arms are a paired comparison.", ""]
    L += ["## Half-widths reached (per volume)", ""] + half_widths(cells, volumes) + [""]
    L += ["## Cells that did not run", ""] + (not_run(volumes, cells) or ["- none: every planned cell finished its seeds"]) + [""]
    L += ["## Regression: 22.28's world, harness and seeds, age published", ""] + regression_lines(cells, volumes) + [""]
    for v in volumes:
        for t, act, q in families_of(v, cells):
            cs = {arm: cells.get(name_of(v, t, act, q, arm)) for arm in standing.ARMS}
            if any(c is None for c in cs.values()):
                continue
            L += [f"## {v} payments an epoch, {TIMING_LABEL[t]}, activity {act}, equal stage amounts {q}; {seeds_note(cs['today'])}", ""]
            L += ["### Reach of the named colluder (22.28's joins J1 to J3, unchanged)", ""]
            L += table(["arm", "release epoch", "payees", "could use the arm", "reached / all payees [95 %]", "across seeds, %", "reached / those who could use [95 %]",
                        "claims", "wrong: own sweep or merge / other", "false-positive rate [95 %]", "ambiguous / no candidate"],
                       [reach_row(arm, cs[arm], e, r, qd) for arm in standing.ARMS for e, r, qd in rows_of(cs[arm])])
            L += ["### The join with no name (J-anon, DW-1758) and the money followed", ""]
            L += table(["arm", "release epoch", "named: money followed / payees [95 %]", "J-anon reached / payees [95 %]", "J-anon money followed / payees [95 %]",
                        "J-anon false-positive rate [95 %]", "J-anon wrong: own / other"],
                       [money_row(arm, e, r, qd) for arm in standing.ARMS for e, r, qd in rows_of(cs[arm])])
            L += ["### How often each arm can be done at all, and what the wallet did", ""]
            L += table(["arm", "release epoch", "payees", "(a) feasible (a partner existed when the merge was due)", "(b) feasible (a covered payment was owed)",
                        "swept", "merged", "paid directly"], [feasible_row(arm, e, r) for arm in standing.ARMS for e, r, _q in rows_of(cs[arm])])
            L += ["### Arm (a): the amount-range join and the age-0 picker", "",
                  "Range candidates: 0 / 1 / 2 to 10 / more than 10 spends (over all payees, then over those who could use (a)); when exactly one, right / wrong. The picker "
                  "names the payments of the epoch with two inputs and `owed` (0, 0): its recall of the merges is 100 % by construction, its anonymity set is the number it picks.", ""]
            L += table(["arm", "release epoch", "payees", "J-range candidates, all", "J-range candidates, could use (a)", "J-range single: right / wrong", "payments in the epoch",
                        "picker: picked", "merges made", "picker: merges among the picked", "ordinary age-0 two-input payments among the picked"],
                       [range_row(arm, e, r, qd) for arm in ("today", "a") for e, r, qd in rows_of(cs[arm])])
            L += ["### Arm (b): the pair-sum join and the one-spent-output join", "",
                  "Direct = releases paid directly. Both / one = of those, both or exactly one output spent later. J-pair: claims (exactly one pair) / ambiguous / none, then right / wrong "
                  "(right: the pair is the worker's change and the counterparty's note). J-one: releases with exactly one spent output, then the candidates it leaves "
                  "(1 / 2 to 10 / 11 to 100 / more than 100), and how often the true spend is in the set (a necessary condition only, for a spend whose amount the observer can read: a later spend at age 0 shows no `owed`, "
                  "so it is not in the observer's pool at all, and the remainder of the column is exactly those).", ""]
            L += table(["arm", "release epoch", "payees", "paid directly", "both / one output spent later", "J-pair claims / ambiguous / none", "J-pair right / wrong",
                        "J-one: n and candidates", "J-one: true spend in the set (the rest are age-0 spends the observer cannot read)"],
                       [pair_row(arm, e, r, qd) for arm in ("today", "b", "b_strict") for e, r, qd in rows_of(cs[arm])])
            L += ["### (b) strict: what Jean's condition strands", ""]
            L += table(["release epoch", "payees", "stranded / payees [95 %]", "AGC stranded"], [strand_row(e, r) for e, r, _q in rows_of(cs["b_strict"])])
            L += ["### The age-0 columns of the world", ""]
            L += table(["arm", "epoch", "ordinary events", "paid", "paid with an age-0 input [95 %]", "two-input age-0 ordinary payments", "sweeps", "merges", "direct",
                        "dropped: no payer / cannot pay"], [world_row(arm, e, r) for arm in standing.ARMS for e, r, _q in rows_of(cs[arm])])
            L += ["### Controls", ""]
            L += table(["arm", "release epoch", "oracle right", "shuffled knowledge", "knows nothing"],
                       [control_row(arm, e, r, qd) for arm in standing.ARMS for e, r, qd in rows_of(cs[arm])])
    sens = [(n, c) for n, c in sorted(cells.items()) if c.get("kind") == "arm" and c["partner_min_share"] != standing.PARTNER_MIN_SHARE]
    if sens:
        L += ["## Arm (a): the partner threshold (activity 2.0, equal stage amounts 0.0)", ""]
        rows = []
        for n, c in sens:
            base = cells.get(name_of(c["volume"], c["timing"], c["activity"], c["equal_share"], "a"))
            for e, r, qd in rows_of(c):
                rows.append([str(c["volume"]), c["timing"], str(c["partner_min_share"]), str(e), share(r["all"]["feasible_a"], r["all"]["payees"]),
                             "-" if base is None else share(base["totals"][str(e)]["all"]["feasible_a"], base["totals"][str(e)]["all"]["payees"]),
                             NO_LATER if not qd else share(r["all"]["named_reached"], r["all"]["payees"])])
        L += table(["payments an epoch", "timing", "partner_min_share", "release epoch", "feasible_a / payees [95 %]", "at 0.25", "named reached / payees [95 %]"], rows)
    bad = controls_hold(cells)
    L += ["## Controls check", "", "Controls HOLD." if cells and not bad else "CONTROLS FAILED: " + "; ".join(bad or ["no cells"]), ""]
    L += ["## What stays open", "",
          "No design is chosen. The room (Heiko, Jean) chooses on these figures and writes why; any change to W-2 is D-205's, so the founder's, and is put to him before it is built "
          "(D-906 (ii)). The wallet pieces of Open Question 3 (one sweep per anchor root, the sweep's words DW-1831, whichever arm is chosen) are not built here.", ""]
    return "\n".join(L).rstrip() + "\n"


# ---- the room's page -----------------------------------------------------------------------------------------------------------------------------------
def figure(cells, v, t, act, q, arm, e=1):
    c = cells.get(name_of(v, t, act, q, arm))
    if c is None or str(e) not in c["totals"]:
        return None
    return c["totals"][str(e)]


def room_row(cells, v, t, act, q, arm, e=1):
    r = figure(cells, v, t, act, q, arm, e)
    if r is None:
        return None
    a, u = r["all"], r[ARM_GROUP[arm]]
    wrong = a["named_wrong_own"] + a["named_wrong_other"]
    can = {"today": "yes (a sweep)", "a": share(a["feasible_a"], a["payees"]), "b": share(a["feasible_b"], a["payees"]), "b_strict": share(a["feasible_b"], a["payees"])}[arm]
    stranded = "-" if arm != "b_strict" else f"{share(a['stranded'], a['payees'])}, {a['stranded_agc']:,.1f} AGC"
    return [ARM_LABEL[arm], share(a["named_reached"], a["payees"]), share(a["anon_reached"], a["payees"]), share(wrong, a["named_claims"]), can, stranded,
            "-" if arm == "today" else f"{u['payees']} payees: " + share(u["named_reached"], u["payees"])]


W2_TEXT = {
    "today": "leaves W-2's text as it is (the sweep to the wallet's own address, one input, the floor fee); (c), accept and state it",
    "a": "ADDS to W-2 (a second, two-input age-0 payment after the sweep) and runs against I-7's \"never merging it with another note\"",
    "b": "CHANGES W-2 outright (the release is spent directly in a real payment instead of being swept; with Story 22.3)",
    "b_strict": "CHANGES W-2 outright, and adds a value rule: a release not spent at age 0 is never spent at age 1 or more (stranded)",
}


def render_room(cells, volumes):
    L = ["# Story 22.13: for the room (Heiko, Jean) and for the founder. This page chooses nothing.", "",
         ra.CANNOT_SHOW, "",
         "**Every figure of (a), (b) and (b) strict is MODELLED: they are policies of a wallet nobody has built. No design is chosen, no change is built, and no privacy claim "
         "leaves this story.** The tables are generated by `bench/social_colluder/report_arms.py` from `cells/`; `REPORT.md` has every table, with its denominators and intervals.", "",
         "## The figures, release epoch 1 (the epoch with the most time to be spent), spread timing", "",
         "Reached = the named colluder's join leaves ONE candidate and it is the worker's ordinary payment, over ALL payees (95 % Wilson). J-anon = the single-spend `A - fee` "
         "join with NO name (any observer). False positives = the named colluder's wrong claims over its claims. The activity levels and equal stage amounts are assumptions "
         "(`REPORT.md`, Parameters): read the four families together, not one of them.", ""]
    for v in volumes:
        for act in standing.ACTIVITIES:
            for q in standing.EQUAL_SHARES:
                rows = [room_row(cells, v, "spread", act, q, arm) for arm in standing.ARMS]
                if any(r is None for r in rows):
                    L.append(f"- {v} an epoch, activity {act}, equal {q}: NOT RUN")
                    continue
                L += [f"### {v} payments an epoch, activity {act}, equal stage amounts {q}", ""]
                L += table(["arm", "named reached / payees", "J-anon reached / payees", "false-positive rate", "can it be done at all (share of payees)",
                            "stranded (b strict)", "reached among those who could use the arm"], rows)
    L += ["## What each arm does to W-2, in D-205's words", ""]
    L += table(["arm", "W-2"], [[ARM_LABEL[a], W2_TEXT[a]] for a in standing.ARMS])
    L += ["## What it costs the worker", "",
          "- **(a):** a second payment (a two-input age-0 payment, 793 B, a second fee) in the release epoch, only when a partner exists; the figure of how often is in the "
          "table above (`can it be done at all`). The merge stands out: the picker names every two-input age-0 payment, and `REPORT.md`'s picker table gives its precision.",
          "- **(b):** nothing extra when the worker owes a covered payment in the release epoch; otherwise the fallback sweep, as today. Under the epoch-end timing it cannot be done.",
          "- **(b) strict:** value stranded: a release not spent at age 0 is never spent again; the share and the AGC are in the table (`stranded`), and under the epoch-end "
          "timing every release is stranded.", "",
          "## FOR THE FOUNDER (D-205, D-906 (ii)): is onward unlinkability met in this model?", "",
          "D-205's \"onward unlinkability\" is NOT met by today's design (c) in this model: the named colluder follows a swept payout into the worker's next payment, and the "
          "anonymous join (no name) follows it too (the tables above give the shares and the volumes). It is not met by (a) or (b) either in every cell: the tables say, per "
          "arm, where the reach falls and where it does not, and the false-positive rate says how often a claim is wrong. **None of this is built.** Each of (a), (b) and (b) strict "
          "needs a change to W-2 (adds to it, or changes it), and **no change is built until the founder has been told and has ruled**; this page is the telling, and the room's "
          "choice among (a), (b) and (c) comes first.", "",
          "Three readings the tables must not be given more weight than they bear: (1) the named colluder and the join with NO name reach the same payees in the spread "
          "timing, because in this model the name adds nothing to the single-spend join; what a name would add through timing or the network layer is not measured here, so "
          "the question is answered for the model only; (2) (b) strict reaches about 0 % only by stranding value (the `stranded` column), not by hiding it; (3) the figures "
          "above are the spread timing at release epoch 1; the epoch-end timing (DW-1350), the later epochs, the picker, the pair-sum and one-output joins and the "
          "partner-threshold sensitivities are in `REPORT.md`, and under (b) the payer draw also admits a worker holding only a reserved release, so (b) is paired with "
          "(c) on the persons, the releases and the event schedule but not on every payer.", "",
          "## What this story does not build (Open Question 3)", "",
          "- the one-sweep-per-anchor-root change (`wallet/src/route.rs`), so that two awards swept in one session are not linked: a wallet piece, with the figure above as its baseline;",
          "- the sweep's words (DW-1831: \"Every age-0 spend looks alike, which is the point of sweeping\" says more than the sweep gives);",
          "- whichever arm the room chooses, and the sentence of `docs/wallet/wallet-ux.md:472-477` (the accepted residuals), which is the room's to write after it has chosen.", ""]
    return "\n".join(L).rstrip() + "\n"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    ap.add_argument("--volumes", default=",".join(map(str, ra.VOLUMES)))
    a = ap.parse_args(argv)
    volumes = [int(v) for v in a.volumes.split(",")]
    cells = load(a.out)
    if not cells:
        ap.error(f"no cells under {a.out}")
    with open(os.path.join(a.out, "REPORT.md"), "w") as f:
        f.write(render(cells, volumes))
    with open(os.path.join(a.out, "FOR-THE-ROOM.md"), "w") as f:
        f.write(render_room(cells, volumes))
    bad = controls_hold(cells)
    print("REPORT.md and FOR-THE-ROOM.md written; controls " + ("HOLD" if not bad else "FAILED: " + "; ".join(bad)))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
