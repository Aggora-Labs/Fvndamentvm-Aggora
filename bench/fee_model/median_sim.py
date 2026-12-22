#!/usr/bin/env python3
"""HISTORICAL (Story 17.10, DW-869): the dated record of D-30's FORFEITED-REWARD penalty, which the code does NOT enforce (D-34 burns a fee penalty and leaves the reward
untouched). Its AGC cost figures price a rule that does not exist; the current model is bench/fee_model/h8_sim.py (docs/fees.md section 4.4).

The median width rule (D-25, D-30, D-31) under a majority miner, and what widening costs that miner.

Run:  python3 bench/fee_model/median_sim.py --check             assert every figure docs/fees.md quotes from this script (~80 s since Story 17.28's 8-year surge 3 run)
      python3 bench/fee_model/median_sim.py                     surge 10 (D-30), every table below
      python3 bench/fee_model/median_sim.py 10 50               also Monero's surge factor of 50
      python3 bench/fee_model/median_sim.py 3 --basis778 --years 6.5   the code's surge factor since Story 17.28 (D-919 item 1)
      python3 bench/fee_model/median_sim.py --no-prefill 10     the prefill removed (D-30 item 1)
      python3 bench/fee_model/median_sim.py --median lower --state 288 10   D-31's own table (0.073 / 0.284 / 0.894 / 6.97 TB at the
                                                                            ends of years 1, 2, 3, 5), at D-31's own 288 B and lower median

THE ATTACKER. One miner mines EVERY block (100% share). That is the fastest a majority can move the long
window: a 51% miner has to turn the whole window over before its blocks are half of it, so it is ~2x slower.
The long-term weights stay non-decreasing under this attacker, which is what lets that median be read by position
(the run stops if they ever do not); the 100-block short window is sorted every block.
Monero's rule, as READ in aggora-coin@b4dbe48 node/monero/src/cryptonote_core/blockchain.cpp:4699-4788 and
cryptonote_basic/cryptonote_basic_impl.cpp:83-123:
  Ml = max(floor, median of the long-term weights over the last min(LT, height) blocks)
  Ms = median of the last min(100, height) block weights
  M  = max(floor, min(max(Ml, Ms), surge * Ml));   a block may weigh up to min(2M, ceiling)
  a block's long-term weight = W clamped to [Ml*10//17, Ml + Ml*7//10]
  a block of weight W > M pays the reward penalty  base * (W - M)^2 / M^2   (fees are not penalised); Monero truncates the
    REWARD, floor(base * W * (2M - W) / M^2), in 128 bits, so the penalty is base minus that: it rounds UP (cryptonote_basic_impl.cpp:83-123)
  median of an even window = the mean of the two middle values (epee misc_language.h:51-69)

TWO POLICIES for the attacker, the first is D-30's and D-31's, the second is the cheaper way to the same M:
  max    mines W = min(2M, ceiling) every block, so it pays the reward penalty on every block.
  cheap  mines W = 2M only while M can still grow (M below min(surge*Ml, ceiling)), then W = M, penalty-free.

Every figure is [DERIVED]: arithmetic on Monero's rule, not a measurement of AGC code (there is none yet).
"""
import argparse

COIN = 10**9
ZM = 300_000                   # D-30 floor
ST = 100                       # D-30 short window (set by set_world)
LT = 262_800                   # D-31 long window (set by set_world)
CEIL = 2**29                   # D-25
TX = 8_392                     # D-32 item 4: a transaction on the test circuit's 8,000 B proof
STATE = 356                    # D-32 item 4: permanent state per transaction once proofs are pruned (D-31 used 288)
Y = 262_800                    # blocks a year (set by set_world)
SUPPLY = 2**64 - 1             # MONEY_SUPPLY, atomic units (economy.md §2)
TAIL = 600 * COIN              # D-11 (set by set_world)
SHIFT = 21                     # D-11 emission shift (set by set_world)
BD = 720                       # blocks a day (set by set_world)


def set_world(t):
    """The block target in seconds (docs/mechanisms.md section 2: BLOCK_TARGET). Story 1.25 (D-805): 60 s is AGC's; 120 s is the world the
    historical figures of docs/fees.md sections 4-5 (the 8,392 B basis, `check()`) were derived in. Every per-block figure scales with it:
    the windows (100 and 262,800 blocks at 120 s are 200 and 525,600 at 60 s: the same wall time), the year, the day, the tail (the same AGC a year)
    and the emission shift (factor 22 = shift 21 at 120 s, 22 at 60 s)."""
    global ST, LT, Y, TAIL, SHIFT, BD
    k = 120 // t
    assert t in (60, 120)
    ST, LT, Y, BD = 100 * k, 262_800 * k, 262_800 * k, 720 * k
    TAIL, SHIFT = 600 * COIN // k, 21 + k.bit_length() - 1


set_world(int(__import__("os").environ.get("AGC_T", "60")))   # AGC's block target by default (Story 1.25)
MARKS = ((1, "day 1"), (30, "1 mo"), (139, "139 d"), (365, "1 yr"), (730, "2 yr"), (1095, "3 yr"), (1825, "5 yr"))


def median(L, k, conv, ordered=True):
    """Median of the last k entries of L (k >= 1). ordered=True reads it by position, which is right only if L is
    non-decreasing (the long-term weights are, under this attacker; the run stops if they ever are not)."""
    base, n = len(L) - k, k // 2
    if not ordered:
        L, base = sorted(L[base:]), 0
    if k == 1:
        return L[base]
    if k % 2:
        return L[base + n]
    return L[base + n - 1] if conv == "lower" else (L[base + n - 1] + L[base + n]) // 2


def reward(gen):
    return max((SUPPLY - gen) >> SHIFT, TAIL)  # D-11: factor 22; economy.md §2


def run(surge, years, policy="max", prefill=True, conv="monero", state=STATE, ceil=CEIL, lt_window=None, zm=None, tx=None):
    """zm and tx default to the module's ZM and TX (the 8,392 B basis fees.md 1-5 quote); BASIS_778 passes the Story 14.2 values."""
    lt_window = LT if lt_window is None else lt_window
    zm = ZM if zm is None else zm
    tx = TX if tx is None else tx
    lt = [zm] * lt_window if prefill else []
    w = [zm] * ST if prefill else []
    gen = cum_state = cum_pen = 0
    out, first_ceiling, pen_at_ceiling = {}, None, None
    marks = {d * BD: lab for d, lab in MARKS}
    for h in range(int(Y * years) + 1):
        Ml = max(zm, median(lt, min(lt_window, len(lt)), conv)) if lt else zm
        Ms = median(w, min(ST, len(w)), conv, ordered=False) if w else zm
        M = max(zm, min(max(Ml, Ms), surge * Ml))
        cap = min(2 * M, ceil)
        if policy == "max" or M < min(surge * Ml, ceil):
            W = cap
        else:
            W = min(M, ceil)
        R = reward(gen)
        pen = R - R * W * (2 * M - W) // M ** 2 if W > M else 0
        gen += R - pen
        cum_pen += pen
        cum_state += W // tx * state                 # a whole number of transactions a block
        if W >= ceil and first_ceiling is None:
            first_ceiling, pen_at_ceiling = h, cum_pen
        w.append(W)
        lt.append(max(min(W, Ml + Ml * 7 // 10), Ml * 10 // 17))
        if len(lt) > 1 and lt[-1] < lt[-2]:
            raise SystemExit("the long-term weights stopped being non-decreasing: read that median by sorting, not by position")
        if h + 1 in marks:
            out[marks[h + 1]] = (M, W, cum_state, cum_pen)
    return out, first_ceiling, pen_at_ceiling


def show(surge, args, policy):
    b = BASIS_778 if args.basis778 else {}
    out, first, pen_first = run(surge, args.years, policy, not args.no_prefill, args.median, b.get("state", args.state), b.get("ceil", CEIL), zm=b.get("zm"), tx=b.get("tx"))
    tag = f"surge {surge}, policy {policy}, {'prefilled' if not args.no_prefill else 'NO prefill'}, {args.median} median, {b.get('state', args.state)} B state/tx"
    print(f"\n{tag}")
    if first is None:
        print(f"  the ceiling is NOT reached within {args.years:g} years")
    else:
        print(f"  reaches the ceiling at block {first:,} (day {first / BD:,.2f}), having forfeited {pen_first / COIN:,.0f} AGC of reward")
    print(f"  {'':6} {'free width M':>13} {'block W':>12} {'tx/block':>9} {'pruned state so far':>20} {'reward forfeited (AGC)':>23}")
    for lab, (M, W, st, pen) in out.items():
        print(f"  {lab:6} {M / 1e6:11.2f} MB {W / 1e6:9.2f} MB {W // (BASIS_778['tx'] if args.basis778 else TX):9,d} {st / 1e12:17.3f} TB {pen / COIN:23,.0f}")


def check():
    """Assert every figure docs/fees.md quotes from this script (Story 1.7's verification: a drifted model fails here)."""
    set_world(120)           # the 8,392 B basis' figures are the 120 s world's (docs/fees.md sections 4-5, kept as the dated record)
    n = 0

    def ok(what, have, want, tol=0):
        nonlocal n
        assert abs(have - want) <= tol, f"{what}: model gives {have}, docs/fees.md records {want} (+/- {tol})"
        n += 1

    mx, first, _ = run(10, 5, "max")
    ch, _, _ = run(10, 5, "cheap")
    ok("surge 10, max: block the 2^29 B ceiling is reached", first, 1_182_604)
    ok("surge 10, max: day-1 free width M", mx["day 1"][0], 3_000_000)
    ok("surge 10, max: day-1 block W", mx["day 1"][1], 6_000_000)
    ok("surge 10, max: 1-year free width M (MB)", mx["1 yr"][0] / 1e6, 5.10, 0.005)
    for lab, tb, pen in (("1 yr", 0.090, 2.31e9), ("2 yr", 0.351, 4.62e9), ("3 yr", 1.105, 6.93e9), ("5 yr", 8.610, 10.69e9)):
        ok(f"surge 10, max, 356 B: pruned state at {lab} (TB)", mx[lab][2] / 1e12, tb, 0.0005)
        ok(f"surge 10, max: reward forfeited at {lab} (AGC)", mx[lab][3] / COIN, pen, 0.005e9)
    for lab, pen in (("day 1", 1.77e6), ("1 yr", 2.19e6), ("2 yr", 2.96e6), ("3 yr", 3.63e6), ("5 yr", 4.76e6)):
        ok(f"surge 10, cheap: reward forfeited at {lab} (AGC)", ch[lab][3] / COIN, pen, 0.005e6)
    ok("surge 10, cheap: day-1 free width M", ch["day 1"][0], 3_000_000)

    lo, first_lo, _ = run(10, 5, "max", conv="lower", state=288)
    ok("lower median: block the ceiling is reached (Monero's mean gives 1,182,604)", first_lo, 1_182_609)
    for lab, mine, tol, d31 in (("1 yr", 0.073, 0.0005, 0.07), ("2 yr", 0.284, 0.0005, 0.29), ("3 yr", 0.894, 0.0005, 0.9), ("5 yr", 6.97, 0.005, 7.0)):
        ok(f"288 B, lower median: pruned state at {lab} (TB)", lo[lab][2] / 1e12, mine, tol)
        ok(f"... against D-31's {d31} TB at {lab}, within 5% (D-31 printed one or two figures)", lo[lab][2] / 1e12, d31, 0.05 * d31)

    for surge, m1, cheap_pen, year in ((5, 1.50e6, 1.33e6, None), (20, 6.00e6, 2.22e6, 4.0), (50, 15.00e6, 2.67e6, 3.0)):
        o, f, _ = run(surge, 5, "max")
        ok(f"surge {surge}: day-1 free width M", o["day 1"][0], m1)
        ok(f"surge {surge}: day-1 reward forfeited on the cheap path (AGC)", run(surge, 5, "cheap")[0]["day 1"][3] / COIN, cheap_pen, 0.005e6)
        if year is None:
            assert f is None, f"surge {surge}: the ceiling was reached at block {f}; docs/fees.md says not within 5 years"
            n += 1
        else:
            ok(f"surge {surge}: year the ceiling is reached", f / Y, year, 0.01)

    for policy, block, pen in (("max", 359, 3.17e6), ("cheap", 363, 2.55e6)):
        _, f, pen_at = run(10, 0.02, policy, prefill=False)
        ok(f"no prefill, {policy}: block the ceiling is reached", f, block)
        ok(f"no prefill, {policy}: reward forfeited by then (AGC)", pen_at / COIN, pen, 0.005e6)
    print(f"  ✓ {n} recorded figures reproduced (docs/fees.md §4.4, §5 F-4 and F-5; D-31's table within 5%)")


BASIS_778 = dict(zm=35 * 778, ceil=2**25, tx=778, state=748)   # Story 14.2: floor = 35 payments of 778 B (D-234 2, 5); state = 874 - 126 B (basis_778.py)


def check_778(zm=BASIS_778["zm"], ceil=BASIS_778["ceil"], tx=BASIS_778["tx"], state=BASIS_778["state"]):
    """Story 14.2: the median rule on the 778 B basis (floor 27,230 B, ceiling 2^25 B at 60 s; 2^26 at 120 s). Every figure docs/fees.md section 9 quotes from this
    script is asserted here. The arguments exist so that bench/fee_model/basis_778.py --mutants can show a one-unit change goes RED."""
    set_world(60)            # Story 1.25: the 778 B basis is AGC's, at the 60 s target
    n = 0
    kw = dict(zm=zm, ceil=ceil, tx=tx, state=state)

    def ok(what, have, want, tol=0):
        nonlocal n
        assert abs(have - want) <= tol, f"{what}: model gives {have}, docs/fees.md section 9 records {want} (+/- {tol})"
        n += 1

    mx, first, _ = run(10, 6, "max", **kw)
    ok("778 B, surge 10, max: block the 2^25 B ceiling is reached (60 s; 1,314,003 at 120 s and 2^26)", first, 2_102_405)
    ok("... which is year (blocks / 525,600)", (first or 0) / Y, 4.00, 0.005)
    ch, first_ch, _ = run(10, 6, "cheap", **kw)
    ok("778 B, surge 10, cheap: block the ceiling is reached", first_ch, 2_365_200)
    ok("day-1 free width M (10 x the 27,230 B floor)", mx["day 1"][0], 272_300)
    ok("day-1 block W (2M)", mx["day 1"][1], 544_600)
    ok("day-1 payments a block", mx["day 1"][1] // tx, 700)
    ok("1-year free width M", mx["1 yr"][0], 462_910)
    ok("3-year free width M", mx["3 yr"][0], 3_866_200)
    ok("5-year free width M (MB)", mx["5 yr"][0] / 1e6, 32.29, 0.005)
    for lab, tb in (("1 yr", 0.371), ("2 yr", 1.445), ("3 yr", 4.548), ("5 yr", 30.471)):
        ok(f"max, 748 B: pruned state at {lab} (TB)", mx[lab][2] / 1e12, tb, 0.0005)
    ok("max: reward forfeited on day 1 (AGC)", mx["day 1"][3] / COIN, 6.33e6, 0.005e6)
    ok("cheap: reward forfeited on day 1 (AGC)", ch["day 1"][3] / COIN, 1.76e6, 0.005e6)
    ok("cheap: reward forfeited at 5 yr (AGC)", ch["5 yr"][3] / COIN, 4.62e6, 0.005e6)
    for surge, year in ((20, 3.5), (50, 2.5)):
        o, f, _ = run(surge, 6, "max", **kw)
        ok(f"778 B, surge {surge}: year the ceiling is reached", f / Y, year, 0.01)
    o5, f5, _ = run(5, 7, "max", **kw)
    ok("778 B, surge 5: year the ceiling is reached", f5 / Y, 5.0, 0.01)
    # Story 17.28 (D-919 item 1, B3 (b)): the code's SURGE_FACTOR is 3; the surge 10 lines above stay (they price the old rule).
    m3, f3, _ = run(3, 8, "max", **kw)
    ok("778 B, surge 3, max: block the 2^25 B ceiling is reached", f3, 2_890_802)
    ok("... which is year (blocks / 525,600)", (f3 or 0) / Y, 5.50, 0.005)
    ok("day-1 free width M (3 x the 27,230 B floor)", m3["day 1"][0], 81_690)
    ok("day-1 block W (2M), surge 3", m3["day 1"][1], 163_380)
    for policy, block, pen in (("max", 355, 1.57e6), ("cheap", 355, 1.57e6)):
        _, f, pen_at = run(10, 0.02, policy, prefill=False, **kw)
        ok(f"778 B, no prefill, {policy}: block the ceiling is reached", f, block)
        ok(f"778 B, no prefill, {policy}: reward forfeited by then (AGC)", pen_at / COIN, pen, 0.005e6)
    # Story 17.28: the no-prefill climb at the code's factor 3 (reference/phase1-math/tests/fee_model.rs pins the same 1,051).
    _, f, pen_at = run(3, 0.02, "max", prefill=False, **kw)
    ok("778 B, no prefill, surge 3, max: block the ceiling is reached", f, 1_051)
    ok("778 B, no prefill, surge 3, max: reward forfeited by then (AGC)", (pen_at or 0) / COIN, 4.63e6, 0.005e6)
    print(f"  ✓ {n} figures reproduced on the 778 B basis (docs/fees.md section 9)")
    return n


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("surge", nargs="*", type=int, default=[10])
    ap.add_argument("--years", type=float, default=5)
    ap.add_argument("--state", type=int, default=STATE)
    ap.add_argument("--basis778", action="store_true", help="Story 14.2: the 778 B basis (floor 27,230 B, ceiling 2^26 B, 748 B of state a payment)")
    ap.add_argument("--no-prefill", action="store_true")
    ap.add_argument("--median", choices=("monero", "lower"), default="monero")
    ap.add_argument("--check", action="store_true", help="assert every figure docs/fees.md records from this script, then stop")
    a = ap.parse_args()
    if a.basis778 and not a.check:
        pass
    if a.check:
        check()
        check_778()
        raise SystemExit(0)
    if a.years <= 0 or a.state <= 0 or any(x < 1 for x in a.surge):
        ap.error("surge, --years and --state must be positive")
    for s in a.surge:
        for pol in ("max", "cheap"):
            show(s, a, pol)
