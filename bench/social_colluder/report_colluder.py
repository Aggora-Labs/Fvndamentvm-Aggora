#!/usr/bin/env python3
"""Story 22.28: the cells `run_colluder.py` wrote, as tables, with the controls checked. [RESEARCH-GRADE] [CANDIDATE]

  python3 report_colluder.py --out ../../testnet/results/story-22-28

Every share is per epoch of the release with its denominator; there is no all-epochs share. Intervals are 22.24's functions.
"""
import argparse
import json
import math
import os
import statistics
import sys

import run_colluder as rc  # puts bench/traffic_profiles on the path
import harness
from report_volumes import seed_half_width, share, table  # 22.24's, reused

NO_LATER = "no later spends"
TIMING_LABEL = {"spread": "releases spread through the epoch", "end": "releases at the epoch's end (L3)"}


def rows_of(cell):
    """(epoch, counts, quoted). The last epoch has no later spends: its denominators are shown and no share."""
    out = []
    for e in range(1, cell["last_epoch"] + 1):
        r = cell["totals"].get(str(e))
        if r is not None:
            out.append((e, r, e < cell["last_epoch"]))
    return out


def seed_spread(cell, epoch):
    """Per seed, the share of that epoch's payees reached."""
    return [reached / payees for payees, reached in (s[str(epoch)] for s in cell["per_seed"].values() if str(epoch) in s) if payees]


def main_row(cell, e, r, quoted):
    head = [str(e), str(r["payees"]), str(r["swept"]), str(r["with_spend"])]
    if not quoted:
        return head + [NO_LATER] * 8
    spread = seed_spread(cell, e)
    half = seed_half_width(spread)
    across = "n/a" if not spread else (f"{100 * min(spread):.1f} to {100 * max(spread):.1f} (sd "
                                       f"{100 * (statistics.stdev(spread) if len(spread) > 1 else 0):.1f}"
                                       + ("" if half is None else f", t half-width {100 * half:.1f}") + ")")
    wrong = r["wrong_sweep"] + r["wrong_other"]
    return head + [str(r["reached"]), share(r["reached"], r["payees"]), across, share(r["reached"], r["with_spend"]),
                   f"{r['wrong_sweep']} / {r['wrong_other']}", share(wrong, r["claims"]), str(r["ambiguous"]), str(r["none"])]


def split_row(e, r, quoted):
    unswept = r["payees"] - r["swept"]
    head = [str(e)]
    if not quoted:
        return head + [NO_LATER] * 2
    return head + [share(r["reached_swept"], r["swept"]), share(r["reached"] - r["reached_swept"], unswept)]


def control_row(e, r, quoted):
    head = [str(e)]
    if not quoted:
        return head + [NO_LATER] * 5
    return head + [f"{r['oracle_right']} of {r['oracle_made']}",
                   f"{r['shuffled_right']} of {r['shuffled_claims']} claims (chance expects {r['shuffled_expected']:.1f} right)",
                   f"{r['guess_right']} of {r['guess_made']} (chance expects {r['guess_expected']:.1f})",
                   f"0 of {r['payees']} (holds no name)",
                   f"{r['alone_matched']}: {r['alone_right']} / {r['alone_sweep']} / {r['alone_other']}"]


def named_row(e, r, quoted):
    """22.1's OWN joins with the name attached: aggora.org knows whose release each one is, so a match it makes names that payee."""
    head = [str(e)]
    if not quoted:
        return head + [NO_LATER] * 2
    return head + [share(r["alone_right"], r["payees"]), f"{r['alone_sweep']} / {r['alone_other']}"]


def controls_hold(cells):
    """Oracle: all right. Shuffled and knows-nothing: they must have claimed something, and be no further above chance than 4 standard
    deviations (Poisson) plus one."""
    bad = []
    for (v, t), cell in sorted(cells.items()):
        tot = {k: sum(r[k] for _e, r, q in rows_of(cell) if q) for k in harness.COUNTS}
        if tot["oracle_right"] != tot["oracle_made"] or not tot["oracle_made"]:
            bad.append(f"{t} {v}: oracle {tot['oracle_right']} of {tot['oracle_made']}")
        for name, made in (("shuffled", "shuffled_claims"), ("guess", "guess_made")):
            if not tot[made]:
                bad.append(f"{t} {v}: {name} made no claim, so it controls nothing")
            exp, got = tot[f"{name}_expected"], tot[f"{name}_right"]
            if got > exp + 4 * math.sqrt(exp) + 1:
                bad.append(f"{t} {v}: {name} {got} right, chance expects {exp:.1f}")
    return bad


def load(out, volumes):
    cells = {}
    for v in volumes:
        for t in harness.TIMINGS:
            path = rc.cell_path(out, v, t)
            if os.path.exists(path):
                with open(path) as f:
                    cells[(v, t)] = json.load(f)
    return cells


def seeds_note(cell):
    done, planned = len(cell["seeds_done"]), len(cell["seeds_planned"])
    return f"{done} of {planned} seeds" + ("" if done == planned else " (PARTIAL)")


def age_note(cells):
    """What the cells say about the age: the live wire (Story 24.7a) publishes none; a cell written before it (no `age_published` key) or with it True used the
    counterfactual reading, and a report that mixes the two says so."""
    readings = {bool(c.get("age_published", True)) for c in cells.values()}
    if readings == {False}:
        return "the age is NOT published (the live wire since Story 24.7a): the observer hypothesises every age from `owed`."
    if readings == {True}:
        return "the age is published: a COUNTERFACTUAL, the wire before Story 24.7a (the live wire has no age; these cells were measured on the old one)."
    return "MIXED: some cells have the age published (the pre-24.7a wire, a counterfactual) and some do not (the live wire); read the cells one by one."


def render(cells, volumes):
    L = ["# Story 22.28: what a scripted aggora.org reaches (model mode)", "", rc.CANNOT_SHOW, "",
         "Generated by `bench/social_colluder/report_colluder.py` from `cells/`; do not edit by hand. Read `README.md` beside this file "
         "and the knowledge table in `bench/social_colluder/README.md` first.", "", "## Method", "",
         "- **Payee:** the holder of one release note of epoch 1 or later (the model gives each payee one release). Traffic is 22.20's "
         f"`people` profile, {harness.EPOCHS} epochs, one block an epoch; " + age_note(cells),
         "- **Reached:** the colluder's joins leave exactly ONE candidate spend for the payee AND it is that payee's ordinary spending "
         "(a payment after the sweep; or, for a payee who never swept, the payment of the release note or a later one). The sweep itself "
         "is not ordinary spending.",
         "- **False positive:** a claim (exactly one candidate) that is not the payee's ordinary spending, split into `own sweep` (the "
         "right person, not yet ordinary spending) and `other`. **False-positive rate** = wrong claims / claims.",
         "- **Per epoch of the release**, never all epochs together. Epoch 5 is the last: no later spends, so no share. Under the "
         "epoch-end timing a sweep needs one more epoch, so a swept payee of epoch 4 has no later epoch for ordinary spending.",
         "- **Interval:** 22.24's Wilson 95 % on the pooled counts; beside it the spread of the per-seed shares and the Student t "
         "half-width of their mean (22.24's function). A world has few releases at 100 payments an epoch, so its per-seed range is wide.",
         ""]
    for v in volumes:
        for t in harness.TIMINGS:
            if (v, t) not in cells:
                L.append(f"- {v} an epoch, {t}: NOT RUN")
            else:
                L.append(f"- {v} an epoch, {t}: {seeds_note(cells[(v, t)])}")
    L += ["", "## The share of payees whose ordinary spending is reached (before: today's design)", ""]
    for (v, t), cell in sorted(cells.items(), key=lambda kv: (kv[0][0], harness.TIMINGS.index(kv[0][1]))):
        L += [f"### {v} payments an epoch, {TIMING_LABEL[t]}; {seeds_note(cell)}", ""]
        L += table(["release epoch", "payees", "of them swept", "with an ordinary spend", "reached", "reached / payees [95 %]",
                    "across seeds, %", "reached / payees with a spend [95 %]", "false positives: own sweep / other",
                    "false-positive rate [95 %]", "ambiguous (no claim)", "no candidate"],
                   [main_row(cell, e, r, q) for e, r, q in rows_of(cell)])
        L += table(["release epoch", "swept payees reached / swept [95 %]", "unswept payees reached / unswept [95 %]"],
                   [split_row(e, r, q) for e, r, q in rows_of(cell)])
    L += ["## 22.1's own joins, with the name attached", "",
          "The tables above are the colluder's OWN joins (J1 to J3), built on 22.1's parsed spends and amount pools. Here instead 22.1's two "
          "joins are run on each release and aggora.org attaches the name it holds. The union of the two sets of joins was not computed.", ""]
    for (v, t), cell in sorted(cells.items(), key=lambda kv: (kv[0][0], harness.TIMINGS.index(kv[0][1]))):
        L += [f"### {v} an epoch, {t}", ""]
        L += table(["release epoch", "ordinary spending reached / payees [95 %]", "wrong: own sweep / other"],
                   [named_row(e, r, q) for e, r, q in rows_of(cell)])
    L += ["## Controls", "",
          "`oracle` knows every later spend and picks one of the truth's own, so it checks the scoring's verdict alone, not the joins. "
          "`shuffled` permutes the releases among the people at random (a person may get their own back); its row is the epoch of the "
          "person's TRUE release, whichever release was handed to them. `knows nothing` names any spend of a later epoch. `observer alone` is 22.1's observer with no side knowledge: it holds no person, so it reaches no payee; the last "
          "column is the releases whose money its own joins follow anyway, as `matched: ordinary / the sweep / other`.", ""]
    for (v, t), cell in sorted(cells.items(), key=lambda kv: (kv[0][0], harness.TIMINGS.index(kv[0][1]))):
        L += [f"### {v} an epoch, {t}", ""]
        L += table(["release epoch", "oracle right", "shuffled knowledge", "knows nothing", "observer alone: payees reached",
                    "observer alone: money followed, no name"], [control_row(e, r, q) for e, r, q in rows_of(cell)])
    bad = controls_hold(cells)
    L += ["Controls HOLD." if cells and not bad else "CONTROLS FAILED: " + "; ".join(bad or ["no cells"]), ""]
    L += ["## What timing the release buys", "", "Reached / payees with an ordinary spend, and reached / all payees, side by side.", ""]
    rows = []
    for v in volumes:
        if (v, "spread") not in cells or (v, "end") not in cells:
            continue
        a, b = (dict((e, (r, q)) for e, r, q in rows_of(cells[(v, t)])) for t in ("spread", "end"))
        for e in sorted(a):
            if not a[e][1] or e not in b:
                continue
            rows.append([str(v), str(e)] + [share(x["reached"], x[d]) for d in ("with_spend", "payees") for x in (a[e][0], b[e][0])])
    L += table(["payments an epoch", "release epoch", "spread: of those with a spend", "end: of those with a spend",
                "spread: of all payees", "end: of all payees"], rows)
    L += ["## Before and after", "",
          *table(["design", "what was run", "state"],
                 [["today's design (the payout is found by a lookup)", "the colluder above", "MEASURED IN THE MODEL"],
                  ["after 22.13 (`22-13-a-payout-is-not-found-by-a-lookup`)", "none",
                   "NOT RUN: the fix is not built (22.13). Its design is not fixed either: `epics.md` leaves the room to choose among a "
                   "same-epoch merge, a direct payment from the award note, and acceptance, so no switch models it"],
                  ["after 22.4 (`22-4-a-coinbase-is-stamped-with-the-epoch-that-appends-its-leaf`)", "none",
                   "NOT RUN: ruled NO (D-837 item 3), the story is retired and not built. As written it stamped coinbases only, so it "
                   "did not change a release"]])]
    return "\n".join(L).rstrip() + "\n"


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    ap.add_argument("--volumes", default=",".join(map(str, rc.VOLUMES)))
    a = ap.parse_args(argv)
    volumes = [int(v) for v in a.volumes.split(",")]
    cells = load(a.out, volumes)
    if not cells:
        ap.error(f"no cells under {a.out}")
    with open(os.path.join(a.out, "REPORT.md"), "w") as f:
        f.write(render(cells, volumes))
    bad = controls_hold(cells)
    print("REPORT.md written; controls " + ("HOLD" if not bad else "FAILED: " + "; ".join(bad)))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
