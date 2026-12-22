#!/usr/bin/env python3
# DATED RECORD OF THE 120 s WORLD (Story 1.25, D-805): every block count here (262,800 a year, 720 a day, the 100 and 262,800 windows, 600 AGC tail) and the figures this
# script asserts are docs/fees.md sections 4-5 as derived at the 120 s target on the 8,392 B basis. AGC's target is 60 s: its figures are `median_sim.py --check`
# (`set_world(60)`) and `basis_778.py`. Do not re-value this file; it would no longer reproduce the record it asserts.
"""Jean's attack pricing for docs/fees.md 5.2. Written independently of model.py and median_sim.py.

Run: python3 bench/fee_model/jean_attacks.py            (about 5 s: sections A-H and J-2)
     python3 bench/fee_model/jean_attacks.py --poison   (adds section I, the H-4 poison-pill run: about 4 minutes)

`--basis778` runs the same attacks on Story 14.2's inputs (C1 = 894, floor 27,230 B, 778 B, 748 B of state, ceiling 2^26 B). Inputs are the page's own: C1 = 112 atomic/B, floor 300,000 B, 8,392 B a payment (D-32), 356 B of state a payment, wallet scan 253-370 us
(D-32), 0.29 s to prove a payment (circuits/payment, Story 2.4). Dollar figures use archive/experiments/money-flow/cost_1B.py's [ASSUMED] $0.04 per vCPU-hour and its
EUR57.30 a month for a 1 Gbit unmetered link. Nothing here is a measurement of AGC: no AGC node exists. I-9 stands."""
import bisect
import math
import sys

B778 = "--basis778" in sys.argv     # Story 14.2: the 778 B basis (D-234 section 5): C1 = 894, floor = 35 x 778 B, ceiling 2^26 B, 748 B of state a payment
COIN = 10**9
FEE = 894 if B778 else 112
FLOOR = 27_230 if B778 else 300_000
TX = 778 if B778 else 8_392
STATE = 748 if B778 else 356
R_TAIL, R_Y1 = 600 * COIN, 8_796 * COIN
BLOCKS_DAY, BLOCKS_YR = 720, 262_800
DAILY_TAIL = 600 * BLOCKS_DAY * COIN
CEIL = 2**26 if B778 else 2**29
N = 262_800                      # D-31's long window


def hdr(s):
    print("\n" + "=" * 8 + " " + s)


def mid(a, b):                   # epee::misc_utils::get_mid
    return (a // 2) + (b // 2) + ((a - 2 * (a // 2)) + (b - 2 * (b // 2))) // 2


def tail(p, k, n=100):
    return sum(math.comb(n, i) * p**i * (1 - p)**(n - i) for i in range(k, n + 1))


# ---- A. the price of a full-M day, as a share of one day's permanent issuance
hdr("A. price of a full-M day (fee only) as a share of a day's permanent issuance: C1 against a Monero-style floor 0.95*R*3000/M^2 (tail R)")
print(f"{'M':>10} | {'C1 AGC/day':>11} {'share':>8} | {'Monero floor atomic/B':>22} {'AGC/day':>9} {'share':>8}")
for M in (FLOOR, 1_000_000, 3_900_000, 10_000_000, 30_000_000, 100_000_000, CEIL):
    c1 = FEE * M * BLOCKS_DAY
    mf = max(1, 95 * R_TAIL * 3000 // (100 * M * M))       # Monero returns at least 1
    mo = mf * M * BLOCKS_DAY
    print(f"{M/1e6:9.2f}M | {c1/COIN:11,.1f} {c1/DAILY_TAIL:8.4%} | {mf:22,d} {mo/COIN:9,.1f} {mo/DAILY_TAIL:8.4%}")
x = math.sqrt(0.95 * 3000 * DAILY_TAIL / (FEE * BLOCKS_DAY))
print(f"  the two prices meet at M = {x/1e6:.2f} MB: below it a Monero-style floor is dearer, above it C1 is")
print(f"  a Monero-style floor prices a full-M day at 0.95*3000/M of the day's issuance whatever the reward: {0.95*3000/FLOOR:.3%} at 300 KB")
print("  (the 1 atomic/B rows are Monero's minimum, blockchain.cpp:3647)")

# ---- B. above the crossover the penalty stops protecting the road
hdr("B. a rational miner takes x above M only while 112*x > R*(x/M)^2: x* = 112*M^2/R; the median then moves by g = 56*M/R per 100-block window")
for nm, R in (("tail (600 AGC)", R_TAIL), ("year 1 (8,796 AGC)", R_Y1)):
    ms = math.sqrt(R * TX / FEE)
    print(f"  {nm}: crossover M* = sqrt(R*t/112) = {ms/1e6:.2f} MB; below it not even one 8,392 B payment above M pays")
    print(f"   {'M':>8} | {'x* (B)':>11} {'x*/t':>7} {'g / window':>11} {'per day':>8} {'doubling':>9} | hold M full: AGC/day (share) | at width 2M: Mbit/s, state GB/yr, wallet s/day @370us")
    for M in (FLOOR, 10 * FLOOR, ms, 10_000_000, 30_000_000, CEIL // 2):
        xs = FEE * M * M / R
        g = FEE / 2 * M / R if xs >= TX else 0.0
        perday = (1 + g)**7.2 - 1
        dbl = math.log(2) / math.log(1 + g) / 7.2 if g else float('inf')
        hold = M * FEE * BLOCKS_DAY
        W = min(2 * M, CEIL)
        print(f"   {M/1e6:7.2f}M | {xs:11,.0f} {xs/TX:7.2f} {g:11.4%} {perday:8.2%} {dbl:8.1f}d | {hold/COIN:9,.0f} ({hold/DAILY_TAIL:6.3%}) | "
              f"{W*8/120/1e6:6.1f} {(W/TX)*STATE*BLOCKS_YR/1e9:8,.0f} {(W/TX)*BLOCKS_DAY*370e-6:8,.0f}")

# ---- C. how fast M can rise at all: the long-term clamp, with the prefill
hdr("C. the ceiling on M over time: the long-term median rises at most 1.7x per half-window (131,400 blocks = 182.5 d); prefill 300,000; surge 10")
buf = [FLOOR] * N
head = 0
rows = []
for t in range(int(6 * 365 * 720)):
    ml = max(FLOOR, mid(buf[(head + N // 2 - 1) % N], buf[(head + N // 2) % N]))
    lw = min(ml + ml * 7 // 10, 10**12)
    buf[head] = lw
    head = (head + 1) % N
    if t % (365 * 720 // 2) == 0:
        rows.append((t / (365 * 720), ml))
print(f"  {'year':>5} {'Ml <=':>13} {'surge cap 10*Ml':>17} {'max block':>13} {'wallets served at the cap (1 payment/month)':>44}")
for y, ml in rows:
    cap = min(10 * ml, CEIL)
    print(f"  {y:5.1f} {ml:13,} {cap:17,} {min(2*cap, CEIL):13,} {cap/TX*21_600:44,.0f}")

# ---- D. J-1 minority lucky window
hdr("D. J-1: a minority miner with share p holds >= k of a 100-block window (binomial). The even-window median is the MEAN of the middle two, so 50 wide blocks already move Ms by half the gap")
print(f"  {'p':>5} {'P(>=51)':>9} {'P(>=50)':>9}")
for p in (0.30, 0.40, 0.45, 0.49):
    print(f"  {p:5.0%} {tail(p, 51):9.2%} {tail(p, 50):9.2%}")
print("  cost of 51 blocks each above M by g*M (each forfeits R*g^2 of base reward):")
for g in (0.1, 0.5, 1.0):
    print(f"    g = {g:3.1f}: {51*R_TAIL*g*g/COIN:9,.0f} AGC at the tail, {51*R_Y1*g*g/COIN:9,.0f} in year 1   (at g=1 a block earns no base reward)")
print("  it buys: Ms up by g for <= ~100 blocks (3.3 h) until honest blocks refill the window; at most 100*g*M extra bytes once (30 MB at M=300,000, g=1)")

# ---- E. J-3 junk proofs
hdr("E. J-3: a valid proof with one scalar mutated decodes (~0.5 ms) and fails verify (~5.9 ms, design.md 9); the attacker's cost is bandwidth")
VERIFY_S, DECODE_S, PROVE_S, VC_H = (0.0045, 0.0005, 1.9, 0.04) if B778 else (0.0059, 0.0005, 0.29, 0.04)   # 778 B: PLONK verify 4.1-5.3 ms, prove 1.9 s wall on 4 fast threads (design.md 3.3a)
victim_cpu = VERIFY_S + DECODE_S
v = victim_cpu * VC_H / 3600
for label, a in (("AWS egress $90/TB", (TX / 1e9) * 0.09),        # $/GB
                 ("cheap egress $10/TB", (TX / 1e9) * 0.01),
                 ("unmetered 1 Gbit link, EUR57.30/mo", (TX * 8 / 1e9) * 57.30 * 1.10 / (30 * 86400))):
    print(f"  {label:38s}: attacker ${a:.2e} a junk tx, victim ${v:.2e}   ({a/v:6.2f}x the victim's cost)")
rate = 1 / victim_cpu
print(f"  one victim core absorbs {rate:.0f} junk tx/s = {rate*TX*8/1e6:.1f} Mbit/s of attacker bandwidth; a 4-core hobbyist box {4*rate*TX*8/1e6:.0f} Mbit/s;"
      f" one 1 Gbit server saturates {1000/(4*rate*TX*8/1e6):.0f} such boxes")
for n in (100, 1000, 5000):
    print(f"  to saturate {n:5d} four-core nodes at once: {n*4*rate*TX*8/1e9:7.1f} Gbit/s (no relay amplification: junk is not relayed)")
print(f"  a VALID spam payment costs its sender {PROVE_S} s to prove (${PROVE_S*VC_H/3600:.1e}) and each node ${v:.1e} to verify; x1000 nodes = ${1000*v:.1e};"
      f" filling the ceiling ({CEIL//TX:,} payments a block) needs ~{CEIL//TX/120*PROVE_S:.0f} cores proving")

# ---- F. wallet scan
hdr("F. J-4: every scanning wallet tests every payment (D-32: 253-370 us): CPU seconds per wallet per day at width M")
print(f"  {'M':>9} {'payments/block':>15} | {'253us s/day':>12} {'370us s/day':>12} {'min/day @370':>13}")
for M in (FLOOR, 10 * FLOOR, 1_000_000, 3_000_000, 6_000_000, 30_000_000, CEIL):
    n = M / TX
    print(f"  {M/1e6:8.1f}M {n:15,.0f} | {n*BLOCKS_DAY*253e-6:12,.0f} {n*BLOCKS_DAY*370e-6:12,.0f} {n*BLOCKS_DAY*370e-6/60:13,.1f}")
print("  the page's own worst cases (D-30/D-31): day-1 majority 6 MB; ~85 MB after a year; the ceiling in ~2-3 years")

# ---- G. peaks
hdr("G. J-6: the ceiling against a peak; the 1B-wallet average block is 46,296 payments")
avg = 46_296 * TX
print(f"  average 1B block {avg/1e6:.1f} MB = {avg/CEIL:.0%} of the ceiling; the ceiling carries a sustained peak of {CEIL/avg:.2f}x the mean and no more")
for peak, hours in ((1.3, 6), (2.0, 2), (2.0, 6), (3.0, 1)):
    over = max(0, peak * avg - CEIL)
    backlog = over * hours * 30
    drain = backlog / (CEIL - avg)
    print(f"  a {hours} h peak at {peak:.1f}x the mean: backlog {backlog/1e9:5.1f} GB ({backlog/TX/1e6:4.2f}M payments), drains in {drain:5.0f} blocks = {drain*2/60:4.1f} h")

# ---- H. J-7 the floor is the prefill
hdr("H. J-7: the prefill is floor-sized and Ml is floored, so the floor sets day-1 majority exposure (a majority stuffs from block 1)")
print(f"  {'floor':>8} | surge cap 10*floor | max block 2M | pruned state GB/yr at 356 B")
for fl in (FLOOR, 10 * FLOOR, 100 * FLOOR):
    cap = min(10 * fl, CEIL)
    mb = min(2 * cap, CEIL)
    print(f"  {fl/1e6:6.1f}MB | {cap/1e6:15.0f} MB | {mb/1e6:9.0f} MB | {(mb/TX)*STATE*BLOCKS_YR/1e9:8,.0f}")

# ---- J-2 shares
hdr("J-2: a miner with share s against the 100-block short window and the 262,800-block long window")
for s in (0.51, 0.55, 0.60, 0.75):
    mu, sd = N * s, math.sqrt(N * s * (1 - s))
    print(f"   s = {s:4.0%}: short window P(>=51 of 100) = {tail(s, 51):6.1%}, P(>=50) = {tail(s, 50):6.1%};  long window: his entries {mu:,.0f} of {N:,} = {(mu - N/2)/sd:6.1f} sigma above half")

# ---- I. H-4 poison pill (slow)
if "--poison" in sys.argv:
    hdr("I. H-4 as an attack: a >50% miner mines EMPTY blocks, raw Ml decays; then the attacker leaves and honest FULL blocks follow")
    def poison(y_bad, w_bad, y_good, w_good):
        b = [FLOOR] * N
        h = 0
        srt = sorted(b)
        res = {}
        t = 0
        for phase, (yrs, w) in enumerate(((y_bad, w_bad), (y_good, w_good))):
            for _ in range(int(yrs * 365 * 720)):
                ml = mid(srt[N // 2 - 1], srt[N // 2])                 # RAW: no floor inside
                lw = min(max(w, ml * 10 // 17), ml + ml * 7 // 10)
                old = b[h]
                srt.pop(bisect.bisect_left(srt, old))
                bisect.insort(srt, lw)
                b[h] = lw
                h = (h + 1) % N
                t += 1
                if phase == 0 and ml * 10 <= FLOOR and "trapped" not in res:
                    res["trapped"] = t / (365 * 720)
                if phase == 1 and ml * 10 > FLOOR and "recovered" not in res:
                    res["recovered"] = t / (365 * 720)
            res[f"ml_end_{phase}"] = mid(srt[N // 2 - 1], srt[N // 2])
        return res
    r = poison(3.5, 1_500, 8, 300_000)
    print(f"  empty blocks (1,500 B) for 3.5 y: the surge cap 10*Ml is <= 300,000 from year {r['trapped']:.2f}; Ml then {r['ml_end_0']:,} B")
    print(f"  the attacker leaves; honest full blocks (300,000 B): the cap recovers after a further {r['recovered'] - 3.5:.2f} y (Ml rises 1.7x per half-window)")
    print("  the road is stuck at the floor whatever the fees in between; with a FLOORED Ml (Monero) none of this happens")
