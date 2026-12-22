#!/usr/bin/env python3
"""Story 22.24: the cells `run_volumes.py` wrote, as tables. [RESEARCH-GRADE] [CANDIDATE]

  python3 report_volumes.py --out ../../testnet/results/story-22-24

Writes <out>/REPORT.md. Every share is per epoch of creation with its denominator. There is NO all-epochs share anywhere: the last
epoch's outputs have no later spends, so its row is marked and not quoted. A match is quoted with its wrong count.
"""
import argparse
import json
import os
import statistics
import sys

from run_volumes import (BUCKETS, CANNOT_SHOW, LAUNCH_VOLUMES, MAIN_VOLUMES, PROFILES, READINGS, cell_path, seeds_for, wilson)

NO_LATER = "no later spends"
READING_LABEL = {"age": "age published (today)", "noage": "age hidden (MODELLED, the fix does not exist)"}
PROFILE_LABEL = {"random": "random", "people": "people", "people_nosweep": "people, no sweeps (control)"}


def half_width(k, n):
    iv = wilson(k, n)
    return None if iv is None else (iv[1] - iv[0]) / 2


def share(k, n):
    """'12.3 % [11.0, 13.7]' (Wilson 95 %), or n/a without a denominator."""
    iv = wilson(k, n)
    return "n/a" if iv is None else f"{100 * k / n:.1f} % [{100 * iv[0]:.1f}, {100 * iv[1]:.1f}]"


T95 = {2: 12.706, 3: 4.303, 4: 3.182, 5: 2.776, 6: 2.571, 7: 2.447, 8: 2.365, 9: 2.306, 10: 2.262}  # Student t by number of seeds


def seed_half_width(spread):
    """The 95 % half-width of the MEAN of the per-seed shares (a seed is the independent unit); None below two seeds.
    Above ten seeds t is a step value: 2.262 for 11 to 29 seeds, 2.05 for 30 to 99, the normal 1.96 from 100."""
    n = len(spread)
    if n < 2:
        return None
    t = T95.get(n, 2.262 if n < 30 else 2.05 if n < 100 else 1.96)
    return t * statistics.stdev(spread) / n ** 0.5


def median_of_hist(hist):
    """The median (lower of the two middle values) of a {value: count} histogram."""
    total = sum(hist.values())
    if not total:
        return None
    seen = 0
    for v in sorted(hist, key=int):
        seen += hist[v]
        if 2 * seen >= total:
            return int(v)


def epoch_rows(cell):
    """One dict per epoch of creation, 1..last. The last epoch carries its denominators and `quoted = False`, no share."""
    out = []
    for e in range(1, cell["last_epoch"] + 1):
        r = cell["totals"].get("epochs", {}).get(str(e))
        if r is None:
            continue
        row = dict(epoch=e, quoted=e < cell["last_epoch"], payments=r["payments"], outputs_made=r["outputs_made"],
                   outputs_spent_later=r["outputs_spent_later"], evaluated=r["evaluated"], counts=r)
        if row["quoted"]:
            spread = [p / ev for ev, p in (s[str(e)] for s in cell["per_seed"].values() if str(e) in s) if ev]
            made = r["pins_right"] + r["pins_wrong"]
            row.update(pinned=r["pinned"], pinned_interval=wilson(r["pinned"], r["evaluated"]),
                       seed_min=min(spread) if spread else None, seed_max=max(spread) if spread else None,
                       seed_sd=statistics.stdev(spread) if len(spread) > 1 else 0.0 if spread else None,
                       seed_half=seed_half_width(spread),
                       precision=(r["pins_right"] / made) if made else None)
        out.append(row)
    return out


def pinned_cells(row):
    """The columns of one per-epoch row of the main table."""
    head = [str(row["epoch"]), str(row["outputs_made"]), str(row["outputs_spent_later"]), str(row["evaluated"])]
    if not row["quoted"]:
        return head + [NO_LATER] * 8
    r = row["counts"]
    made = r["pins_right"] + r["pins_wrong"]
    spread = "n/a" if row["seed_min"] is None else f"{100 * row['seed_min']:.1f} to {100 * row['seed_max']:.1f} (sd {100 * row['seed_sd']:.1f})"
    return head + [str(row["pinned"]), share(row["pinned"], row["evaluated"]), spread, str(r["pins_right"]), str(r["pins_wrong"]),
                   share(r["pins_right"], made), str(r["output_matches_right"] + r["output_matches_wrong"]), str(r["output_matches_wrong"])]


def table(headers, rows):
    return ["| " + " | ".join(headers) + " |", "|" + "---|" * len(headers)] + ["| " + " | ".join(r) + " |" for r in rows] + [""]


def set_cells(r):
    """Candidate sets: the share in each bucket; for the paired set, how often a lone candidate is wrong and a larger set misses."""
    n = r["sets_evaluated"]
    paired, sound = r["paired"], r["sound"]
    out = [str(n)]
    one = paired["1"]
    out.append(share(paired["0"]["n"], n))
    out.append(share(one["n"], n))
    out.append(f"{one['n'] - one['truth_in_set']} of {one['n']}")
    for b in ("2-10", ">10"):
        p = paired[b]
        out.append(share(p["n"], n))
        out.append(f"{p['n'] - p['truth_in_set']} of {p['n']}")
    for b in ("1", "2-10", ">10"):
        out.append(share(sound[b]["n"], n))
    out.append(str(sum(sound[b]["n"] - sound[b]["truth_in_set"] for b in BUCKETS)))
    med = median_of_hist(r["sound_notes_hist"]) if n else None
    out.append("n/a" if med is None else str(med))
    return out


def load(out, volumes):
    cells = {}
    for v in volumes:
        for p in PROFILES:
            for r in READINGS:
                path = cell_path(out, p, v, r)
                if os.path.exists(path):
                    with open(path) as f:
                        cells[(v, p, r)] = json.load(f)
    return cells


def seed_note(cells, volume):
    done = {len(c["seeds_done"]) for k, c in cells.items() if k[0] == volume}
    if not done:
        return f"{volume} an epoch: NOT RUN"
    return f"{volume} an epoch: seeds finished {sorted(done)} of {len(seeds_for(volume))}"


def partial_mark(cell):
    done, planned = len(cell["seeds_done"]), len(cell["seeds_planned"])
    return "" if done == planned else f" (PARTIAL: {done} of {planned} seeds)"


def launch_rows(cells, epoch):
    rows = []
    for v in LAUNCH_VOLUMES:
        for p in PROFILES:
            for rd in READINGS:
                c = cells.get((v, p, rd))
                if c is None:
                    rows.append([str(v), PROFILE_LABEL[p], rd] + ["NOT RUN"] * 8)
                    continue
                row = next(x for x in epoch_rows(c) if x["epoch"] == epoch)
                r = row["counts"]
                n = r["sets_evaluated"]
                one = r["paired"]["1"]
                med = median_of_hist(r["sound_notes_hist"]) if n else None
                rows.append([str(v), PROFILE_LABEL[p], rd, str(len(c["seeds_done"])) + partial_mark(c), str(r["evaluated"]),
                             share(r["pinned"], r["evaluated"]), f"{r['pins_wrong']} of {r['pins_right'] + r['pins_wrong']}",
                             str(n), share(r["sound"]["1"]["n"], n), share(one["n"], n) + f"; wrong {one['n'] - one['truth_in_set']}",
                             "n/a" if med is None else str(med)])
    return rows


def controls_lines(cells):
    t = dict(oracle_made=0, oracle_right=0, wrong_made=0, wrong_right=0, random_made=0, random_right=0, random_expected=0.0)
    for c in cells.values():
        for k in t:
            t[k] += c["totals"]["controls"][k]
    misses = sum(r["sets_evaluated"] - sum(r["sound"][b]["truth_in_set"] for b in BUCKETS)
                 for c in cells.values() for r in c["totals"].get("epochs", {}).values())
    near_chance = abs(t["random_right"] - t["random_expected"]) <= 4 * max(t["random_expected"], 1.0) ** 0.5
    ok = (t["oracle_made"] > 0 and t["oracle_right"] == t["oracle_made"] and t["wrong_made"] > 0 and t["wrong_right"] == 0
          and near_chance and misses == 0)
    return ok, [f"- truths outside the sound set: {misses} (must be none)",
                f"- oracle: {t['oracle_right']} right of {t['oracle_made']} (must be all)",
                f"- deliberately wrong set: {t['wrong_right']} right of {t['wrong_made']} (must be none)",
                f"- random guess: {t['random_right']} right of {t['random_made']}, expected by chance {t['random_expected']:.0f} (must be within 4 standard deviations)"]


def worst_seed_half_width(cells, volumes):
    """The widest seed-clustered 95 % half-width among the quoted pinned shares, as (half, where)."""
    worst, where = 0.0, ""
    for (v, p, rd), c in cells.items():
        if v not in volumes:
            continue
        for row in epoch_rows(c):
            h = row.get("seed_half")
            if h is not None and h > worst:
                worst, where = h, f"{p} {v} {rd} epoch {row['epoch']}"
    return worst, where


def worst_half_widths(cells, volumes):
    """The widest 95 % half-width among the quoted pinned shares and candidate-set shares of the given volumes."""
    pin, sets, where_pin, where_set = 0.0, 0.0, "", ""
    for (v, p, rd), c in cells.items():
        if v not in volumes:
            continue
        for row in epoch_rows(c):
            if not row["quoted"]:
                continue
            h = half_width(row["pinned"], row["evaluated"])
            if h is not None and h > pin:
                pin, where_pin = h, f"{p} {v} {rd} epoch {row['epoch']}"
            n = row["counts"]["sets_evaluated"]
            for kind in ("paired", "sound"):
                for b in BUCKETS:
                    h = half_width(row["counts"][kind][b]["n"], n)
                    if h is not None and h > sets:
                        sets, where_set = h, f"{p} {v} {rd} epoch {row['epoch']} (n = {n})"
    return pin, where_pin, sets, where_set


BEFORE_AFTER = [
    ["today's design (age published)", "22.1's observer on the three profiles", "MEASURED IN THE MODEL (the tables above, reading `age`)"],
    ["22.8, the wallet tells the truth about age and city (`22-8-the-wallet-tells-the-truth-about-age-and-city-and-hides-the-city-where-it-credits-nothing`)", "none",
     "NOT RUN: the fix is not built, and it has no spec of its own. By reading 22.1's code only: its random city touches zero-owed (age-0) tuples, "
     "and neither the pair join nor the candidate sets read the city (only the change-chain join does); its age-0 selection setting has no stated uptake to model"],
    ["22.12, one-time keys for miners and Foundation payees (`22-12-miners-and-foundation-payees-are-paid-to-one-time-keys`)", "none",
     "NOT RUN: the fix is not built; its sweep follows Story 22.13's design, which is not chosen. The observer reads no address, so the fix's stated gain "
     "(an address no longer lists what it mined) is not something this tool measures"],
    ["17.26 and 17.27, the age-free statement (`17-26-the-circuits-look-k-up-in-the-frozen-table`, `17-27-the-node-the-wallet-and-the-genesis-carry-the-age-free-statement`)", "22.1's switch: the same world without the age",
     "MODELLED, the fix does not exist (reading `noage`). Not modelled: the new wire sizes (776 and 818 B) and so the fee floor"],
]


def render(out):
    cells = load(out, sorted(set(MAIN_VOLUMES) | set(LAUNCH_VOLUMES)))
    if not cells:
        raise SystemExit(f"report_volumes: no cells under {out}")
    L = ["# Story 22.24: linkage at three volumes and at launch (model mode)", "", CANNOT_SHOW, "",
         "Generated by `bench/traffic_profiles/report_volumes.py` from `cells/`; do not edit by hand. Read `README.md` beside this file first.", "",
         "## Method", "",
         "- **Model mode, compressed horizon:** 6 epochs, one block an epoch. Epoch 0 only creates notes; payments are made in epochs 1 to 5.",
         "- **Per epoch of creation, never all epochs together.** Epoch 5 is the last: its outputs have no later spends, so its row is marked `no later spends` and no share of it is quoted. "
         "Later quoted epochs have had less time to be spent (epoch 4 has one later epoch).",
         "- **Pinned** (22.1's join): exactly one pair of later spends fits a payment's two outputs. Both outputs are then matched, as a pair "
         "(the join does not say which spend is which output). A pin is **right** when both spends really are that payment's outputs. "
         "**Outputs matched** counts single outputs claimed for one later spend, among the two outputs of each EVALUATED payment (a sample, not all outputs made), and `output matches wrong` counts the false ones.",
         "- **Interval:** Wilson score, 95 %, on the pooled counts of all seeds. It treats payments as independent; payments of one world are not quite, so the spread across seeds is printed beside it.",
         "- **Seeds and sample:** seeds 1..N; per seed and epoch up to 600 payments and up to 600 later-spent outputs; the denominators are in every row.",
         "- **Profiles:** `random` is 22.1's `RandomProfile`; `people` is 22.20's with 80 % of releases swept at age 0; `people, no sweeps` is 22.20's control.",
         "- **Readings:** the same worlds with and without the age.", ""]
    L += ["- " + seed_note(cells, v) for v in sorted(set(MAIN_VOLUMES) | set(LAUNCH_VOLUMES))]
    pin, wp, sets, ws = worst_half_widths(cells, MAIN_VOLUMES)
    seed_h, seed_w = worst_seed_half_width(cells, MAIN_VOLUMES)
    if any(k[0] in MAIN_VOLUMES for k in cells):
        if not seed_w:
            clustered = "**With the seed as the independent unit:** NOT AVAILABLE (no share has two seeds that differ)."
        else:
            verdict = "wider than Wilson, so read the pinned shares with this one" if seed_h > pin else "not wider than Wilson"
            clustered = f"**With the seed as the independent unit** (Student t on the per-seed pinned shares) the widest is {100 * seed_h:.2f} points ({seed_w}): {verdict}."
        L += ["", f"**Widest half-width at the three volumes (Wilson):** pinned share {100 * pin:.2f} points ({wp}); candidate-set shares {100 * sets:.2f} points ({ws}).",
              clustered]
    else:
        L += ["", "**Half-widths at the three volumes:** NOT RUN."]
    L += ["The precision of the pins has its own interval and is wide where few payments are pinned.", ""]

    heads = ["epoch", "outputs made", "of them spent later", "payments evaluated", "pinned", "pinned share [95 %]", "across seeds, %",
             "pins right", "pins wrong", "precision [95 %]",
             "outputs matched (of 2 x evaluated)", "output matches wrong"]
    L += ["## Outputs matched to exactly one later spend", ""]
    for v in MAIN_VOLUMES:
        for p in PROFILES:
            for rd in READINGS:
                c = cells.get((v, p, rd))
                L += [f"### {v} payments an epoch, {PROFILE_LABEL[p]}, {READING_LABEL[rd]}" + ("" if c is None else partial_mark(c)), ""]
                if c is None:
                    L += ["NOT RUN.", ""]
                    continue
                L += table(heads, [pinned_cells(r) for r in epoch_rows(c)])

    L += ["## The anonymity set: candidate creators of the later spend of an output", "",
          "For an output made in the epoch and spent later, the observer is asked which payment or public note that spend came from. A **creator** is one payment (two notes) or one public note. "
          "**Paired** (22.1): the payments whose other output also fits a later spend; it can miss the truth. `wrong` counts, for a set of one, the lone candidate being false; for a larger set, "
          "the truth being outside it. **Sound**: every creator the public fields cannot exclude. The last column but one counts truths outside the sound set (must be 0); the last is the median sound set in NOTES.", ""]
    heads = ["epoch", "outputs asked", "paired: none", "paired: one", "wrong", "paired: 2-10", "wrong", "paired: >10", "wrong",
             "sound: one", "sound: 2-10", "sound: >10", "sound misses", "median sound notes"]
    for v in MAIN_VOLUMES:
        for p in PROFILES:
            for rd in READINGS:
                c = cells.get((v, p, rd))
                L += [f"### {v} payments an epoch, {PROFILE_LABEL[p]}, {READING_LABEL[rd]}" + ("" if c is None else partial_mark(c)), ""]
                if c is None:
                    L += ["NOT RUN.", ""]
                    continue
                L += table(heads, [[str(r["epoch"])] + (set_cells(r["counts"]) if r["quoted"] else [NO_LATER] * 13) for r in epoch_rows(c)])

    L += ["## Change chains, public notes and swept releases (L2, L5)", "",
          "Right and wrong counts per epoch of creation. `past a sweep` is 22.1's L2 join, which looks for a PAIR of later spends; a sweep whose change is zero (22.20's sweep, whose zero note is never spent) "
          "leaves no pair, **so a 0 there does not show that a swept payout cannot be followed**.", ""]
    heads = ["payments an epoch", "profile", "reading", "epoch", "change edges right / wrong", "coinbase followed right / wrong (of)",
             "foundation right / wrong (of)", "release right / wrong (of)", "past a sweep right / wrong"]
    rows = []
    for v in MAIN_VOLUMES:
        for p in PROFILES:
            for rd in READINGS:
                c = cells.get((v, p, rd))
                if c is None:
                    rows.append([str(v), PROFILE_LABEL[p], rd] + ["NOT RUN"] * 6)
                    continue
                for r in epoch_rows(c):
                    if not r["quoted"]:
                        continue
                    k = r["counts"]
                    pub = []
                    for kind in ("coinbase", "foundation", "release"):
                        x = k.get("public", {}).get(kind)
                        pub.append("none evaluated" if x is None else f"{x['right']} / {x['wrong']} ({x['evaluated']})")
                    rows.append([str(v), PROFILE_LABEL[p], rd + partial_mark(c), str(r["epoch"]), f"{k['change_edges_right']} / {k['change_edges_wrong']}"] + pub
                                + [f"{k['releases_past_sweep_right']} / {k['releases_past_sweep_wrong']}"])
    L += table(heads, rows)

    heads = ["payments an epoch", "profile", "reading", "seeds", "payments evaluated", "pinned share [95 %]", "pins wrong", "outputs asked",
             "sound set of one creator [95 %]", "paired set of one [95 %]", "median sound notes"]
    pin, wp, sets, ws = worst_half_widths(cells, LAUNCH_VOLUMES)
    L += ["## The launch row: thin traffic", "",
          "The first epochs of a chain at 1, 5, 10, 25 and 100 payments an epoch (`age hidden` is MODELLED). Epoch 1 is the first epoch with payments and has had the most time to be spent. "
          "A sound set of one creator is a certain link: the observer cannot be wrong about it, in this model.",
          f"Widest half-width here: pinned share {100 * pin:.2f} points ({wp}); set shares {100 * sets:.2f} points ({ws}).", "", "### Epoch 1", ""]
    L += table(heads, launch_rows(cells, 1))
    for e in (2, 3, 4):
        L += [f"### Epoch {e}", ""]
        L += table(heads, launch_rows(cells, e))

    L += ["## Before and after the fixes", ""]
    L += table(["design", "what was run", "state"], BEFORE_AFTER)

    ok, lines = controls_lines(cells)
    capped = sum(r.get("capped", 0) for c in cells.values() for r in c["totals"]["epochs"].values())
    L += ["## Scorer controls (22.1's, run in every world)", ""] + lines + ["", f"Controls {'HOLD' if ok else 'FAILED: do not quote any figure'}.",
          f"Payments left unconstrained by the hypothesis cap: {capped}.", "", "## Not measured here", "",
          "L4 (a payee found by the address key) and L6 (a counterparty tracing) need what a payee or counterparty knows, which this observer does not have. "
          "L7 (the city) and L8 (the root's age) are inputs the model sets, so their histograms would only repeat the assumptions. Live runs: none (22.20's live runs join nothing between people).", ""]
    return "\n".join(L), ok


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--out", required=True)
    a = ap.parse_args(argv)
    text, ok = render(a.out)
    with open(os.path.join(a.out, "REPORT.md"), "w") as f:
        f.write(text)
    print(f"wrote {os.path.join(a.out, 'REPORT.md')}; controls {'hold' if ok else 'FAILED'}")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
