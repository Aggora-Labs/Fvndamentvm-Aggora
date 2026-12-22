#!/usr/bin/env python3
"""H-8 (Story 17.10, D-827 R7, D-828, DW-869): what a mining majority pays to widen blocks, on the rule the code ENFORCES.

Run:  python3 bench/fee_model/h8_sim.py --check     assert the Python rule against the Rust (testnet/results/story-17-10/rust_rule_table.tsv),
                                                    the constants against reference/phase1-math/src/lib.rs, and every figure docs/fees.md section 4.4 quotes
      python3 bench/fee_model/h8_sim.py             the table of B3's three options (shares 100/50/25 %, surge 10 / surge 3 / option (c))
      (Story 17.28, D-919 item 1: B3 was ruled (b); the code's SURGE_FACTOR is 3 since then, and surge 10 is the old code, kept as the recorded alternative)
      python3 bench/fee_model/h8_sim.py --seeds 40  more seeds for the shares below 100 %

THE RULE AS BUILT (D-34, `reference/phase1-math/src/lib.rs`): the effective median M = max(FLOOR, min(max(Ml, Ms), SURGE * Ml)); a block of weight W <= min(2M, CEILING)
burns `width_penalty(W, M) = WIDTH_PENALTY_C1 * (W - M)^2 / M` FROM ITS FEES; the block REWARD is untouched. A miner that fills its own block with its own payments pays their
fees to itself, so up to M its width costs nothing and above M it costs the burned penalty. (`median_sim.py` models D-30's forfeited reward, a rule the code does not enforce:
it is kept as the dated record of the old basis.)

THE SCENARIOS (B3's three options, one table):
  built   the rule above, SURGE_FACTOR 10 (the code until Story 17.28, D-30) -- and the same rule at surge 3 (option b; the code since Story 17.28, D-919 item 1).
  c       option (c), a SCENARIO and NOT the code: the penalty falls on the REWARD above the LONG-TERM median Ml, R * (W - Ml)^2 / Ml^2, capped at R (Monero's shape,
          read against Ml instead of M); nothing is burned from fees. At the surge cap M is many times Ml, so a block of weight M still pays it: holding costs R a block.

THE MAJORITY: with probability `share` a block is the attacker's, otherwise honest. Honest blocks weigh HONEST_W (0 by default: no honest demand; --honest-floor puts them at
the floor). The attacker's blocks hold only its own payments, so their fees come back to it (no rival wins them). Three policies: `2m` W = 2M every block until M reaches the cap (the assessor's,
fastest, the dearest: its last block overshoots the cap), `max` W = min(2M, cap) (the same, but never wider than the cap needs) and `step` W = min(1.1 M, cap) (slower,
quadratically cheaper). Once M reaches the cap SURGE * Ml the attacker holds with W = M for HOLD_BLOCKS (one day).

WHAT THIS DOES NOT KNOW. Honest demand and honest miners' behaviour (a minority miner might also include its own wide blocks); how a real majority would split fees; the long
window is not simulated (the run is far shorter than half of it, asserted: Ml stays at FLOOR); AGC's price. Every figure is [DERIVED]: arithmetic on the code's formulas, not a
measurement of AGC. Pure Python 3, no dependencies.
"""
import argparse
import ast
import bisect
import random
import re
import statistics
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]

# ---- THE CONSTANTS, quoted from reference/phase1-math/src/lib.rs (docs/mechanisms.md section 2 for the block target); `--check` reads lib.rs and fails on any drift. ----
COIN = 10**9                      # lib.rs COIN
FLOOR = 27_230                    # lib.rs MEDIAN_FLOOR_BYTES
SHORT = 200                       # lib.rs SHORT_WINDOW_BLOCKS
LONG = 525_600                    # lib.rs LONG_WINDOW_BLOCKS
SURGE = 3                         # lib.rs SURGE_FACTOR (Story 17.28, D-919 item 1; 10 before, D-30)
SURGE_OLD = 10                    # the factor the Story 17.10 table (rust_rule_table.tsv) was made at, the then code's
CEIL = 1 << 25                    # lib.rs BLOCK_CEILING_BYTES
C1 = 894                          # lib.rs WIDTH_PENALTY_C1 (= FEE_PRICE_PER_BYTE)
TAIL = 300 * COIN                 # lib.rs TAIL_REWARD (mechanisms.md section 2: a 300 AGC tail a block at the 60 s target)
R_YEAR1 = ((2**64 - 1) >> 22)     # lib.rs MONEY_SUPPLY >> EMISSION_SHIFT: the first block's reward (4,398 AGC)
BLOCK_S = 60                      # mechanisms.md section 2 BLOCK_TARGET
BLOCKS_DAY = 86_400 // BLOCK_S    # 1,440
HOLD = BLOCKS_DAY                 # how long the cap is held
HORIZON = 10 * BLOCKS_DAY         # blocks the run may take to reach the cap (10 days)
HONEST_W = 0
ASSESSOR = {"agc": 36.5, "blocks": 400}   # EA-9 (November-2026-External-Audit-Assessment.md): about 36.5 AGC, about 400 blocks, the tenfold cap, share ~100 %


# ---- the rule, re-implemented integer for integer (checked against the Rust by --check) ----
def width_penalty(w, m):
    assert m > 0
    if w <= m:
        return 0
    d = w - m
    return C1 * d * d // m


def monero_median(xs):
    v = sorted(xs)
    n = len(v)
    return v[n // 2] if n % 2 else (v[n // 2 - 1] + v[n // 2]) // 2


def effective_median(ml, ms, surge=None):
    return max(FLOOR, min(max(ml, ms), (SURGE if surge is None else surge) * ml))


def reward_penalty_c(w, ml, r):
    """Option (c), a scenario: Monero's shape against the LONG-TERM median, capped at the whole reward."""
    if w <= ml:
        return 0
    d = w - ml
    return min(r, r * d * d // (ml * ml))


def run(share, surge, option, policy, seed, honest_w=None, r=TAIL):
    """One run. Returns dict: reach (block index or None), cost_reach (atomic), hold_frac, cost_hold (atomic)."""
    honest_w = HONEST_W if honest_w is None else honest_w
    rng = random.Random(seed)
    ml = FLOOR                              # the long-term median stays at FLOOR over a run far shorter than half of LONG (asserted below)
    assert HORIZON + HOLD < LONG // 2
    win = [FLOOR] * SHORT                   # the genesis prefill (D-30 item 1)
    srt = sorted(win)
    cap = surge * ml
    cost = 0
    reach = None
    held = 0
    hold_cost = 0
    for h in range(HORIZON + HOLD + 1):
        ms = monero_median(srt)
        m = effective_median(ml, ms, surge)
        if reach is not None and h - reach > HOLD:
            break
        if share >= 1.0 or rng.random() < share:
            if m < cap:
                if policy == "2m":
                    w = 2 * m
                elif policy == "max":
                    w = min(2 * m, cap)
                else:
                    w = min(m + max(1, m // 10), cap)
            else:
                w = m
            w = min(w, CEIL)
            pen = width_penalty(w, m) if option == "built" else reward_penalty_c(w, ml, r)
            if reach is None:
                cost += pen
            else:
                hold_cost += pen
        else:
            w = honest_w
        if reach is None and m >= cap:
            reach = h
        elif reach is not None:
            held += 1 if m >= cap else 0
        old = win.pop(0)
        srt.pop(bisect.bisect_left(srt, old))
        win.append(w)
        bisect.insort(srt, w)
        if reach is None and h >= HORIZON:
            break
    return dict(reach=reach, cost=cost, hold_frac=(held / HOLD if reach is not None else None), hold_cost=hold_cost)


def summarise(share, surge, option, policy, seeds, honest_w=None, r=TAIL):
    assert seeds >= 1, "seeds must be at least 1"
    n = 1 if share >= 1.0 else seeds
    rs = [run(share, surge, option, policy, s, honest_w, r) for s in range(n)]
    ok = [x for x in rs if x["reach"] is not None]
    out = dict(n=n, reached=len(ok))
    if ok:
        out["blocks"] = statistics.median(x["reach"] for x in ok)
        out["cost"] = statistics.median(x["cost"] for x in ok) / COIN
        out["hold_frac"] = statistics.mean(x["hold_frac"] for x in ok)
        out["hold_cost"] = statistics.median(x["hold_cost"] for x in ok) / COIN
    return out


SCEN = (("built, surge 10 (the old code, D-30)", 10, "built", TAIL), ("built, surge 3 (the code since Story 17.28)", 3, "built", TAIL),
        ("option (c), tail reward 300 AGC", 10, "c", TAIL), ("option (c), year-1 reward 4,398 AGC", 10, "c", R_YEAR1))


def fmt(o):
    if o["reached"] == 0:
        return f"never in {HORIZON:,} blocks (0/{o['n']})"
    reach = f"{o['blocks']:,.0f} blk ({o['blocks'] * BLOCK_S / 3600:.1f} h)"
    return (f"{reach}; {o['cost']:,.1f} AGC; hold a day: {o['hold_frac']:.0%} of it at cap, {o['hold_cost']:,.1f} AGC"
            + ("" if o["reached"] == o["n"] else f"  [reached in {o['reached']}/{o['n']} seeds]"))


def table(seeds, honest_w=None):
    lines = []
    for share in (1.0, 0.5, 0.25):
        for lab, surge, opt, r in SCEN:
            for pol in ("2m", "max", "step"):
                o = summarise(share, surge, opt, pol, seeds, honest_w, r)
                lines.append(f"share {share:4.0%} | {lab:38s} | {pol:4s} | {fmt(o)}")
        lines.append("")
    return "\n".join(lines)


# ---- --check ----
def lib_const(name):
    src = (ROOT / "reference/phase1-math/src/lib.rs").read_text()
    m = re.search(rf"pub const {name}: \w+ = ([^;]+);", src)
    assert m, f"lib.rs has no const {name}"
    v = m.group(1).strip()
    return v.replace("_", "") if re.fullmatch(r"[0-9_]+", v) else v


def check():
    n = 0

    def ok(what, cond):
        nonlocal n
        assert cond, what
        n += 1

    # constants against the Rust source (docs/mechanisms.md section 2 is where they are defined)
    for name, have in (("MEDIAN_FLOOR_BYTES", FLOOR), ("SHORT_WINDOW_BLOCKS", SHORT), ("LONG_WINDOW_BLOCKS", LONG), ("SURGE_FACTOR", SURGE), ("FEE_PRICE_PER_BYTE", C1),
                       ("EMISSION_SHIFT", 22)):
        ok(f"{name}: model {have}, lib.rs {lib_const(name)}", int(lib_const(name)) == have)
    ok("BLOCK_CEILING_BYTES", lib_const("BLOCK_CEILING_BYTES") == "1 << 25" and CEIL == 1 << 25)
    ok("WIDTH_PENALTY_C1 = FEE_PRICE_PER_BYTE", lib_const("WIDTH_PENALTY_C1") == "FEE_PRICE_PER_BYTE")
    ok("TAIL_REWARD", lib_const("TAIL_REWARD") == "300 * COIN" and TAIL == 300 * COIN)
    ok("MONEY_SUPPLY", lib_const("MONEY_SUPPLY") == "u64::MAX as u128")
    ok("BLOCKS_PER_YEAR = LONG_WINDOW_BLOCKS", int(lib_const("BLOCKS_PER_YEAR")) == LONG)
    # M5: the Python rule against the Rust, pair for pair. The Story 17.10 table, made at the then code's surge (SURGE_OLD, 10): its E rows are checked at 10.
    rows = [l.split("\t") for l in (ROOT / "testnet/results/story-17-10/rust_rule_table.tsv").read_text().splitlines() if l and not l.startswith("#")]
    cnt = {"W": 0, "E": 0, "M": 0}
    for r in rows:
        if r[0] == "W":
            w, m, p = map(int, r[1:4])
            ok(f"width_penalty({w},{m}): python {width_penalty(w, m)}, rust {p}", width_penalty(w, m) == p)
        elif r[0] == "E":
            ml, ms, e = map(int, r[1:4])
            ok(f"effective_median({ml},{ms}, surge {SURGE_OLD}): python {effective_median(ml, ms, SURGE_OLD)}, the Story 17.10 table {e}", effective_median(ml, ms, SURGE_OLD) == e)
        elif r[0] == "M":
            xs = ast.literal_eval(r[1])
            ok(f"monero_median({xs})", monero_median(xs) == int(r[2]))
        cnt[r[0]] = cnt.get(r[0], 0) + 1
    ok("the Rust table has pairs of every kind", min(cnt.values()) >= 4 and cnt["W"] > 100)
    # Story 17.28: the NEW E rows, at the code's surge (3), from the one file the Rust test `story_17_28_the_surge_cap_is_three_times_the_long_median` also reads
    e3 = 0
    for l in (ROOT / "bench/fee_model/effective_median_surge3.tsv").read_text().splitlines():
        data = l.split("#")[0].split()
        if not data:
            continue
        ok(f"effective_median_surge3.tsv row {l!r} has three integer columns", len(data) == 3 and all(x.isdigit() for x in data))
        ml, ms, e = map(int, data)
        ok(f"effective_median({ml},{ms}): python {effective_median(ml, ms)}, effective_median_surge3.tsv {e}", effective_median(ml, ms) == e)
        e3 += 1
    ok("effective_median_surge3.tsv has at least ten rows", e3 >= 10)
    ok("the surge cap at the floor is 81,690 B, a block up to 163,380 B", effective_median(FLOOR, CEIL) == SURGE * FLOOR == 81_690 and min(2 * SURGE * FLOOR, CEIL) == 163_380)
    # the figures docs/fees.md section 4.4 quotes
    a = run(1.0, 10, "built", "2m", 0)
    ok("100 %, 2m: blocks to the cap", a["reach"] == FIG["reach_blocks"])
    ok("100 %, 2m: cost to reach", round(a["cost"] / COIN, 1) == FIG["reach_agc"])
    ok("100 %, 2m: holding costs nothing (W = M is penalty-free)", a["cost"] > 0 and a["hold_cost"] == 0 and a["hold_frac"] == 1.0)
    a2 = run(1.0, 10, "built", "max", 0)
    ok("100 %, max (capped): cost to reach", round(a2["cost"] / COIN, 1) == FIG["max_agc"])
    a3 = run(1.0, 10, "built", "step", 0)
    ok("100 %, step: blocks and cost to reach", (a3["reach"], round(a3["cost"] / COIN, 1)) == FIG["step"])
    ok("the penalty at W = 2M is C1*M exactly", width_penalty(2 * FLOOR, FLOOR) == C1 * FLOOR)
    ok("the penalty never exceeds C1*(W-M) (the fees above M), D-34's claim 1",
       all(width_penalty(w, m) <= C1 * (w - m) for m in (FLOOR, 272_300, 1 << 24) for w in range(m, 2 * m + 1, max(1, m // 251))))
    b = run(1.0, 3, "built", "2m", 0)
    ok("surge 3, 100 %: cost to reach", round(b["cost"] / COIN, 1) == FIG["s3_agc"] and b["reach"] == FIG["s3_blocks"])
    c = run(1.0, 10, "c", "2m", 0)
    ok("option (c), 100 %, tail: cost to reach", round(c["cost"] / COIN) == FIG["c_agc"] and c["reach"] == FIG["reach_blocks"])
    ok("option (c): holding forfeits the whole reward every block", round(c["hold_cost"] / COIN) == 300 * HOLD)
    assessor_ok = abs(a["cost"] / COIN - ASSESSOR["agc"]) / ASSESSOR["agc"] <= 0.10 and abs(a["reach"] - ASSESSOR["blocks"]) / ASSESSOR["blocks"] <= 0.10
    ok("M6: the assessor's 36.5 AGC and about 400 blocks reproduced within 10 %", assessor_ok)
    ok("25 %, 2m, built: the cap is never reached", summarise(0.25, 10, "built", "2m", 10)["reached"] == 0)
    s50 = summarise(0.5, 10, "built", "2m", 20)
    ok("50 %, 2m, built: reached in some seeds only", 0 < s50["reached"] < 20 and (s50["reached"], round(s50["cost"], 1)) == FIG["s50"])
    doc = (ROOT / "docs/fees.md").read_text()
    m = re.search(r"^### 4\.4 .*?$(.*?)(?=^### |^## )", doc, re.S | re.M)
    ok("docs/fees.md has section 4.4", bool(m))
    for label, s in (("reach blocks", f"{FIG['reach_blocks']}"), ("reach AGC", f"{FIG['reach_agc']}"), ("assessor", "36.5")):
        ok(f"docs/fees.md section 4.4 quotes the {label} figure {s}", s in m.group(1))
    # the by-share rows fees.md section 4.4 quotes, against the regenerated sweep and the committed raw output
    sweep = "\n".join(f"share {sh:5.0%} | {fmt(summarise(sh, 10, 'built', '2m', 40))}" for sh in (0.25, 0.3, 0.4, 0.45, 0.5, 0.55, 0.6, 0.75, 1.0)) + "\n"
    raw = (ROOT / "testnet/results/story-17-10/h8_share_sweep.txt").read_text()
    ok("h8_share_sweep.txt is what --sweep prints now", raw == sweep)
    sec = m.group(1)
    for sh, blocks, agc, held in ((50, "6,063", "152.7", "9"), (55, "732", "36.6", "58"), (60, "672", "36.5", "99"), (75, "533", "36.5", "100")):
        line = re.search(rf"^share +{sh}% \| (.*)$", raw, re.M).group(1)
        ok(f"sweep {sh}%: {blocks} blocks, {agc} AGC, {held} % held", re.search(rf"^{blocks} blk .*; {re.escape(agc)} AGC; hold a day: {held}% of it", line))
        ok(f"fees.md 4.4 quotes the {sh} % row", re.search(rf"(?<![\d,.]){blocks}(?![\d,])", sec) and re.search(rf"(?<![\d,.]){re.escape(agc)}(?![\d])", sec))
    for what, pat in (("surge 3 hours", r"3\.4 hours"), ("surge 3 AGC", r"7\.4 AGC"), ("option c tail reach", r"120,600 AGC"), ("option c tail hold", r"432,000 AGC"),
                      ("option c year-1 reach", r"1,768,015 AGC"), ("option c year-1 hold", r"6,333,187 AGC")):
        ok(f"fees.md 4.4 quotes {what}", re.search(rf"(?<![\d,.]){pat}(?![\d,])", sec))
    ok("surge 3 figures from the model", (b["reach"], round(b["cost"] / COIN, 1), round(b["reach"] * BLOCK_S / 3600, 1)) == (201, 7.4, 3.4))
    ok("option c year-1 figures from the model", (round(run(1.0, 10, "c", "2m", 0, r=R_YEAR1)["cost"] / COIN), round(run(1.0, 10, "c", "2m", 0, r=R_YEAR1)["hold_cost"] / COIN)) == (1_768_015, 6_333_187))
    print(f"  ✓ {n} checks: constants = lib.rs, the rule = the Rust on {len(rows)} pairs, the figures docs/fees.md section 4.4 quotes")


FIG = dict(reach_blocks=401, reach_agc=36.5, max_agc=18.4, step=(2511, 2.2), s3_agc=7.4, s3_blocks=201, c_agc=120600, s50=(13, 151.8))   # from the run in testnet/results/story-17-10/h8_table.txt

if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--check", action="store_true")
    ap.add_argument("--seeds", type=int, default=20)
    ap.add_argument("--sweep", action="store_true", help="the share at which the cap becomes reachable (built, surge 10 (the Story 17.10 record), policy 2m)")
    ap.add_argument("--honest-floor", action="store_true", help="honest blocks weigh FLOOR instead of 0")
    a = ap.parse_args()
    if a.check:
        check()
    elif a.sweep:
        for sh in (0.25, 0.3, 0.4, 0.45, 0.5, 0.55, 0.6, 0.75, 1.0):
            print(f"share {sh:5.0%} | {fmt(summarise(sh, 10, 'built', '2m', max(a.seeds, 40)))}")
    else:
        print(f"H-8 on the code's rule. FLOOR {FLOOR:,} B, windows {SHORT}/{LONG:,}, ceiling 2^25, C1 {C1}, block {BLOCK_S} s, horizon {HORIZON:,} blocks, seeds {a.seeds}; all [DERIVED]")
        print(f"honest blocks weigh {'FLOOR' if a.honest_floor else '0'} B\n")
        print(table(a.seeds, FLOOR if a.honest_floor else None))
