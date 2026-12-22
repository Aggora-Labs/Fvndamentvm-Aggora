#!/usr/bin/env python3
# DATED RECORD OF THE 120 s WORLD (Story 1.25, D-805): every block count here (262,800 a year, 720 a day, the 100 and 262,800 windows, 600 AGC tail) and the figures this
# script asserts are docs/fees.md sections 4-5 as derived at the 120 s target on the 8,392 B basis. AGC's target is 60 s: its figures are `median_sim.py --check`
# (`set_world(60)`) and `basis_778.py`. Do not re-value this file; it would no longer reproduce the record it asserts.
"""Heiko's independent re-derivation of F-1 (docs/fees.md §5.1). Written before reading model.py or median_sim.py; run: python3 bench/fee_model/heiko_f1.py.
Integers where consensus would use integers. Units: 1 AGC = 10^9 atomic."""
from fractions import Fraction as F
COIN = 10**9
FEE = 112                    # C1, atomic per byte
M0 = 300_000                 # C3, penalty-free floor
TX = 8_392                   # D-32's payment size
R_Y1 = 8_796 * COIN          # first-block reward (economy.md / Story 2.3)
R_TAIL = 600 * COIN          # forever

def reward_monero(base, M, W):
    """Monero cryptonote_basic_impl.cpp get_block_reward, integer form: floor(base * W * (2M - W) / M^2) for M < W <= 2M."""
    if W <= M: return base
    assert W <= 2 * M
    return (base * W * (2 * M - W)) // (M * M)

def penalty(base, M, W): return base - reward_monero(base, M, W)

print("== 1. the 36th payment: 35 payments = %d B; 36th = %d B, x = %d B over M" % (35 * TX, 36 * TX, 36 * TX - M0))
for name, R in (("tail", R_TAIL), ("year 1", R_Y1)):
    W = 36 * TX
    p = penalty(R, M0, W)
    fee = TX * FEE
    print(f"  {name:6s}: penalty {p/COIN:9.4f} AGC   fee of that payment {fee/COIN:.6f} AGC   penalty/fee = {p/fee:8.1f}x")
    W1 = M0 + TX   # one payment wholly above M
    p1 = penalty(R, M0, W1)
    print(f"          one payment wholly above M ({TX} B over): penalty {p1/COIN:8.4f} AGC = {p1/fee:8.1f}x its fee")

print("\n== 2. largest extra weight x that pays at the floor fee (fee*x > penalty); continuous and integer")
for name, R in (("tail", R_TAIL), ("year 1", R_Y1)):
    xc = F(FEE * M0 * M0, R)                  # 112 x = R x^2/M^2  ->  x = 112 M^2 / R
    best = 0
    for x in range(0, 200):
        W = M0 + x
        if FEE * x > penalty(R, M0, W): best = x
    print(f"  {name:6s}: x* = 112*M^2/R = {float(xc):7.3f} B (continuous) ; integer scan: largest paying x = {best} B  -> a whole payment ({TX} B) never pays")

print("\n== 3. fee per byte at which ONE payment above the median pays: phi >= R*t/M^2, and how it falls as M grows")
for name, R in (("tail", R_TAIL), ("year 1", R_Y1)):
    print(f"  {name}:")
    for M in (300_000, 1_000_000, 3_000_000, 6_700_000, 10_000_000, 30_000_000, 100_000_000):
        phi = R * TX / (M * M)
        print(f"     M = {M/1e6:6.2f} MB: needs {phi:12.1f} atomic/B = {phi/FEE:9.2f}x the floor ({phi*TX/COIN:9.5f} AGC a payment)")
    Mx = (R * TX / FEE) ** 0.5
    print(f"     floor pays for one more payment once M >= {Mx/1e6:.2f} MB")

print("\n== 4. the median rule: what a window of blocks must do for Ms to leave 300,000 (100-block window)")
print("  Ms is the median of 100 block weights: > M0 needs at least 51 blocks strictly above 300,000 B (the 50th and 51st sorted values).")
print("  each such block is a whole payment over: penalty per block above (tail) = %.4f AGC, year 1 = %.4f AGC" % (
      penalty(R_TAIL, M0, M0 + TX) / COIN, penalty(R_Y1, M0, M0 + TX) / COIN))
print("  so 51 winning miners in 100 must each be paid >= that; a fee bid of phi on the marginal payment must satisfy TX*phi >= penalty")

print("\n== 5. capacity at the floor width: payments a block and a month")
n = M0 // TX
print(f"  {M0} // {TX} = {n} payments a block; {n*TX} B; per second {n/120:.4f}; per 21,600-block epoch {n*21600:,} ; per year {n*262800:,}")
print(f"  wallets at one payment a month: {n*21600:,}; one payment every 10 days would halve that")

print("\n== 6. option arithmetic (only what I re-derived)")
for name, R in (("tail", R_TAIL), ("year 1", R_Y1)):
    # Monero dynamic fee, integer: round_up(0.95 * R * 3000 / M^2)  (dev's reading; checked against source below)
    num = 95 * R * 3000
    den = 100 * M0 * M0
    b = -(-num // den)
    print(f"  (b) Monero-style floor at M=300 KB, {name}: {b} atomic/B = {b*TX/COIN:.4f} AGC a payment ({b/FEE:.0f}x C1)")
for M in (300_000, 3_000_000, 30_000_000):
    print(f"  (c) floor {M/1e6:g} MB: {M//TX} payments a block; {M//TX*21600:,} a month; a party filling every block: {M*8/120/1e6:.2f} Mbit/s in, state (356 B/tx) {M//TX*356*262800/1e9:.0f} GB/yr")
