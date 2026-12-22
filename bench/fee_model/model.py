#!/usr/bin/env python3
# DATED RECORD OF THE 120 s WORLD (Story 1.25, D-805): every block count here (262,800 a year, 720 a day, the 100 and 262,800 windows, 600 AGC tail) and the figures this
# script asserts are docs/fees.md sections 4-5 as derived at the 120 s target on the 8,392 B basis. AGC's target is 60 s: its figures are `median_sim.py --check`
# (`set_world(60)`) and `basis_778.py`. Do not re-value this file; it would no longer reproduce the record it asserts.
"""Q-C4 fee model: the price per byte, the block width, and what spam costs at that price (Story 1.7).

Run: python3 bench/fee_model/model.py        (the width rule's worst case is bench/fee_model/median_sim.py)
Section 13 is the 778 B basis of Story 14.2 (bench/fee_model/basis_778.py); sections 1-12 keep the 8,392 B basis docs/fees.md 1-8 quote.

Every input is tagged. INHERITED = a frozen decision in docs/. MEASURED = a figure docs/ already records from a
run. DERIVED = arithmetic on tagged inputs. ASSUMED = neither: a judgement, and the conclusion is shown to move
with it. Nothing here is AGC code, and nothing here is a genesis constant until Story 1.12 freezes it.
"""
COIN = 10**9                              # INHERITED  AGENTS.md: 9 decimal places
BLOCK_S = 120                             # INHERITED  D-21
BLOCKS_DAY = 86_400 // BLOCK_S            # 720
BLOCKS_YR = BLOCKS_DAY * 365              # 262,800
TAIL = 600 * COIN                         # INHERITED  D-11, economy.md §4: atomic units per block, forever
R_Y1 = 8_796 * COIN                       # INHERITED  economy.md §3: the reward at block 1 (approximate: 8,796.x AGC)
FEE = 112                                 # INHERITED  D-25: atomic units per byte, a fixed constant
CEIL = 2**29                              # INHERITED  D-25: the hard ceiling on a block
FLOOR = 300_000                           # INHERITED  D-30: the penalty-free floor (Monero's)
SURGE = 10                                # INHERITED  D-30
ST = 100                                  # INHERITED  D-30: the short window, in blocks
WIDE = ST // 2 + 1                        # DERIVED    wide blocks a majority needs in the short window to move its median (Monero's mean-of-two-middles moves it at 51 of 100)
TX_B = 8_392                              # DERIVED    D-32 item 4: 8,000 B proof (the TEST circuit's) + 392 B
TX_ALT = (("test circuit 2^14, uncompressed (the figure above)", 8_392),
          ("test circuit, compressed points (D-23 alone)", 7_528),
          ("circuits/payment 2^13, uncompressed (Story 2.4)", 8_008),
          ("circuits/payment, compressed points only", 7_176),
          ("circuits/payment, D-33's wire form (DECIDED)", 6_920))   # DERIVED  D-32 items 3-4; the last is D-33 (MEASURED 6,528 B proof + 392 B)
STATE_B = 356                             # DERIVED    D-32 item 4: nullifier 32 + 2 x 152 + 12 + fee 8
LEAN_B = (32, 64)                         # CANDIDATE  D-31 item 2: a lean node keeps 32-64 B a payment
VERIFY_S = 0.0059                         # MEASURED   design.md §9 (Poseidon2 proof; the Keccak proof was ~2x faster)
SCAN_S = (126.7e-6, 185.0e-6)             # MEASURED   D-32 item 2: one wallet scanning one output, best and sustained
BLOCK_TX_1B = 46_296                      # DERIVED    design.md §9: 386 tx/s x 120 s at 1B wallets
NODES = 100                               # ASSUMED    design.md §9
NODE_USD_MO = 300.0                       # ASSUMED    design.md §9
NODE_USD_LO = 57.30 * 1.10                # ASSUMED    archive/experiments/money-flow/cost_1B.py (EUR 57.30 x 1.10): the repo disagrees with itself
PAY_YR_1B = 12e9                          # 1B wallets x 12 epochs
DEMURRAGE = 0.005                         # INHERITED  D-7: 0.5% an epoch


def mb(x): return x / 1e6
def agc(x): return x / COIN
def pen(R, W, M): return R - R * W * (2 * M - W) // M ** 2 if W > M else 0     # Monero's penalty R (W-M)^2 / M^2; it truncates the REWARD, so this rounds up


FEE_TX = FEE * TX_B
DAILY_TAIL = TAIL * BLOCKS_DAY

print("=== 1. THE PRICE: derived from the permanent budget, because AGC has no dollar price")
print(f"f = the fraction of one day's permanent issuance ({agc(DAILY_TAIL):,.0f} AGC) that a day of blocks filled to the CEILING pays miners")
print("price = round(f x 600 AGC x 10^9 / 2^29)")
print(f"{'f':>6} {'atomic/B':>9} {'fee/payment':>12} {'ceiling-day cost':>17} {'= 1 epoch demurrage on':>23} {'1 TB of permanent state costs':>32}")
for f in (0.01, 0.10, 1.00):
    p = round(f * TAIL / CEIL)
    fee = p * TX_B
    print(f"{f:6.0%} {p:9d} {agc(fee):12.6f} {agc(p * CEIL * BLOCKS_DAY):14,.0f} AGC {agc(fee) / DEMURRAGE:19.3f} AGC {agc(1e12 / STATE_B * fee):22,.0f} AGC")
assert round(0.10 * TAIL / CEIL) == FEE
print(f"\nD-25: f = 10% -> {FEE} atomic units per byte = {FEE / COIN:.9f} AGC/B, a fixed constant (bytes x {FEE}: one multiplication, no division)")
print(f"an ordinary payment ({TX_B:,} B): {FEE_TX:,} atomic = {agc(FEE_TX):.9f} AGC")
for name, b in TX_ALT[1:]:
    print(f"  the same payment at {b:,} B ({name}): {agc(FEE * b):.9f} AGC")

print(f"\n=== 2. THE CEILING must carry the 1B-wallet load (Story 1.7 Ask First)")
load_blk = BLOCK_TX_1B * TX_B
print(f"1B-wallet average block: {BLOCK_TX_1B:,} tx x {TX_B:,} B = {mb(load_blk):,.1f} MB (72% of the ceiling: {load_blk / CEIL:.1%}); "
      f"compressed points: {mb(BLOCK_TX_1B * TX_ALT[1][1]):,.1f} MB")
for name, cap in (("exactly the 1B load", load_blk), ("2^29", CEIL), ("2x the 1B load", 2 * load_blk)):
    rho = load_blk / cap
    drain = 1 / (1 - rho) if rho < 1 else float("inf")
    n = cap // TX_B
    print(f"  {name:20s} {mb(cap):7.1f} MB  utilisation@1B {rho:5.0%}  a one-block backlog clears in ~{drain:4.1f} blocks | "
          f"CEILING-FULL per node: {cap * 8 / BLOCK_S / 1e6:5.1f} Mbit/s in, {n * VERIFY_S / BLOCK_S:4.1f} cores, "
          f"{n * STATE_B * BLOCKS_YR / 1e12:4.1f} TB/yr permanent state ({n * LEAN_B[0] * BLOCKS_YR / 1e12:.2f}-{n * LEAN_B[1] * BLOCKS_YR / 1e12:.2f} TB/yr lean)")
print("  (the ceiling is not the working width: under the median rule only a sustained majority miner reaches it. See section 3.)")

print("\n=== 3. THE WORKING WIDTH is the median M, not the ceiling (D-25, D-30, D-31). What each block width carries:")
print(f"{'block width':>16} {'tx/block':>9} {'tx/s':>6} {'payments a month (= wallets)':>29}   who can force it")
for name, M, who in (("floor 300,000 B", FLOOR, "anyone: it is the penalty-free minimum"),
                     (f"{SURGE} x floor = 3 MB", SURGE * FLOOR, "a majority miner: M on day 1, after ~4 doublings (median_sim.py)"),
                     ("6 MB = 2 x that", 2 * SURGE * FLOOR, "a majority miner: the largest day-1 block, at the full reward penalty"),
                     ("2^29 ceiling", CEIL, "a majority miner: ~4.5 years of stuffing (median_sim.py 'max')")):
    n = M // TX_B
    tps = n / BLOCK_S
    print(f"{name:>16} {n:9,d} {tps:6.2f} {tps * 86_400 * 30:29,.0f}   {who}")

print("\n=== 4. THE COST OF FILLING EVERY BLOCK FOR A DAY, priced at the floor fee, by width (K-3's check)")
print(f"the cost is fees paid to the miners: {FEE_TX:,} atomic x whole transactions in the block x {BLOCKS_DAY} blocks. A minority spammer pays all of it.")
print(f"{'block':>16} {'tx/block':>9} {'AGC per block':>14} {'AGC per DAY':>13} {'% of a TAIL day (432,000)':>26} {'% of a YEAR-1 day':>19}")
day1 = R_Y1 * BLOCKS_DAY
for name, W in (("floor 300,000", FLOOR), ("3 MB", SURGE * FLOOR), ("6 MB", 2 * SURGE * FLOOR), ("ceiling 2^29", CEIL)):
    n = W // TX_B
    perblk = FEE_TX * n
    print(f"{name:>16} {n:9,d} {agc(perblk):14.4f} {agc(perblk * BLOCKS_DAY):13,.1f} {perblk * BLOCKS_DAY / DAILY_TAIL:26.4%} {perblk * BLOCKS_DAY / day1:19.4%}")
print(f"  (D-25's 43,293 AGC counts bytes, {FEE} x 2^29 x 720; whole transactions fit {CEIL // TX_B * TX_B:,} B of the ceiling. The floor block holds {FLOOR // TX_B} tx = {FLOOR // TX_B * TX_B:,} B.)")

print("\n=== 5. THE CHEAPEST SPAM SHAPE: there is one shape, so the price per byte is the price per everything")
print("a spend is one input and two outputs (design.md §3.1), a fixed proof and fixed 152 B records (D-32): every valid transaction is the same size.")
print(f"per transaction {agc(FEE_TX):.9f} AGC; what that buys a node to pay for, per transaction:")
print(f"  bandwidth  {TX_B:,} B in, to every node")
print(f"  verify     {VERIFY_S * 1000:.1f} ms of one core, on every node")
print(f"  state      {STATE_B} B forever on a full node ({agc(FEE_TX) * 1e12 / STATE_B / 1e6:,.2f}M AGC per TB; "
      f"{agc(FEE_TX) * 1e12 / LEAN_B[1] / 1e6:,.1f}-{agc(FEE_TX) * 1e12 / LEAN_B[0] / 1e6:,.1f}M AGC per TB on a lean node [CANDIDATE])")
print(f"  scan       {2 * SCAN_S[0] * 1e6:.0f}-{2 * SCAN_S[1] * 1e6:.0f} us of one core on EVERY wallet (two outputs)")
print(f"  demurrage  none: a note spent in the epoch it was made has age 0, k(0) = 2^64, owed = 0 (design.md §4.1), so a spammer pays the fee and nothing else")
print(f"  capital    a flood of N tx a block needs N notes, each worth at least the fee: for the 35-tx floor block {35 * agc(FEE_TX):.3f} AGC")
print("  a self-send changes no other number: its fee, size and cost to the node are those of a payment.")

print("\n=== 6. THE SELF-DEALING MINER, by hashrate share h. Fees it pays itself come back; the reward penalty does not.")
print(f"own blocks up to M:  net cost 0 at any share (it collects the fees it paid) -> its reach is M blocks, and M is the width real use has earned.")
n_free = FLOOR // TX_B
print(f"above M = {FLOOR:,} B (the floor block holds {n_free} tx; each further tx pays the penalty R x ((W-M)/M)^2 to its own miner):")
print(f"{'':>4} {'tx above M':>10} {'block W':>10} {'penalty (AGC) at tail':>22} {'... year 1':>12} {'fees it recovers (AGC)':>23} {'net cost, tail':>15}")
for k in (1, 2, 5, 10, 35):
    W = (n_free + k) * TX_B
    p_t, p_1 = pen(TAIL, W, FLOOR), pen(R_Y1, W, FLOOR)
    if W > 2 * FLOOR:
        print(f"{k:>10} {W:10,d}   above 2M = {2 * FLOOR:,}: the block is invalid")
        continue
    print(f"{'':>4} {k:10d} {W:10,d} {agc(p_t):22.4f} {agc(p_1):12.3f} {agc(k * FEE_TX):23.6f} {agc(p_t - k * FEE_TX):15.4f}")
print(f"a share-h miner can widen nothing alone: the median needs > 50% of blocks (h > 0.5). Its blocks past M each cost it the penalty above.")
print(f"if it BROADCASTS its spam instead, a rival wins the fee in (1 - h) of blocks: cost per day to fill every block at the floor = (1-h) x {agc(FEE * n_free * TX_B * BLOCKS_DAY):.2f} AGC")

print("\n=== 7. WHAT A MAJORITY MINER PAYS TO WIDEN (the rule's own price; bench/fee_model/median_sim.py has the full runs)")
print(f"  doubling M costs it {WIDE} blocks at the 100% penalty (the median flips once {WIDE} of the last {ST} blocks are wide): {WIDE * agc(R_Y1):,.0f} AGC in year 1, {WIDE * agc(TAIL):,.0f} AGC at the tail")
print(f"  reaching the day-1 surge cap of 3 MB from the floor: at most 4 doublings = {4 * WIDE * agc(R_Y1):,.0f} AGC of forfeited reward (median_sim.py 'cheap' measures 1.77M: the last step stops at the cap)")
print("  D-31's worst case (median_sim.py 'max') forfeits the whole reward on every block: it is the fastest path, not the cheapest.")
day1_tx = 2 * SURGE * FLOOR // TX_B
print(f"  the day-1 6 MB block holds {day1_tx} tx: {day1_tx * 288 * BLOCKS_YR / 1e9:.1f} GB a year of pruned state at D-31's 288 B (D-30's '54 GB'), {day1_tx * STATE_B * BLOCKS_YR / 1e9:.1f} GB at {STATE_B} B")

print("\n=== 8. DOES THE FLOOR FEE PAY A MINER TO WIDEN THE ROAD FOR REAL DEMAND? (the finding: no)")
print("a block above M forfeits R x ((W-M)/M)^2 of its base reward; fees are paid whole. A miner adds the k-th transaction over M only if its fee covers")
print("the extra penalty, R x ((W_k - M)^2 - (W_{k-1} - M)^2) / M^2. The fee a payment pays at the floor is", f"{agc(FEE_TX):.6f} AGC.")
print(f"{'M':>10} {'reward R':>10} {'1st tx wholly above M':>22} {'= x the floor fee':>18} {'10th tx':>10} {'= x floor':>10}")
for M in (FLOOR, 3_000_000, 30_000_000):
    for label, R in (("year 1", R_Y1), ("tail", TAIL)):
        first = pen(R, M + TX_B, M)
        tenth = pen(R, M + 10 * TX_B, M) - pen(R, M + 9 * TX_B, M)
        print(f"{mb(M):8.1f}MB {label:>10} {agc(first):18.6f} AGC {first / FEE_TX:18,.2f} {agc(tenth):10.4f} {tenth / FEE_TX:10,.2f}")
print("the width at which the floor fee first covers a transaction wholly above M:  M* = sqrt(R x s / f)   (s = tx bytes, f = atomic per byte)")
for label, R in (("year 1", R_Y1), ("tail", TAIL)):
    print(f"  {label}: M* = {mb((R * TX_B / FEE) ** 0.5):,.1f} MB   (the floor is {mb(FLOOR):.1f} MB, the day-1 surge cap {mb(SURGE * FLOOR):.1f} MB)")
print("Monero's own answer, READ in the node/monero checkout of aggora-coin (gitignored, so not in b4dbe48's tree) src/cryptonote_core/blockchain.cpp:3629-3648 and check_fee :3683-3700: its nodes REJECT a")
print("transaction below  min_fee_per_byte ~ 0.95 x R x 3000 / M^2  (3000 B = DYNAMIC_FEE_REFERENCE_TRANSACTION_WEIGHT, M = the effective long-term median; as coded it truncates, its comment says round_up):")
print("0.95 x the penalty a 3,000 B transaction costs its miner when it sits wholly above M. The floor is what makes widening pay. AGC's D-25 floor is a constant.")
print(f"{'M':>10} {'reward R':>10} {'Monero floor, atomic/B':>24} {'= x the AGC floor (112)':>24} {'a payment at it':>18}")
def monero_floor(R, M):
    # as Monero CODES it (get_dynamic_base_fee, blockchain.cpp:3629-3648): two truncating divisions, then minus a twentieth, at least 1.
    # Its comment says round_up(0.95 x R x 3000 / M^2); the code does not round up.
    lo = R * 3000 // M // M
    lo -= lo // 20
    return max(lo, 1)
for M in (FLOOR, 3_000_000, 30_000_000):
    for label, R in (("year 1", R_Y1), ("tail", TAIL)):
        mf = monero_floor(R, M)
        print(f"{mb(M):8.1f}MB {label:>10} {mf:24,d} {mf / FEE:24,.1f} {agc(mf * TX_B):13,.6f} AGC")
print("what a higher FLOOR F would carry, and what a party filling every block at F would impose on a node (D-26's test; F is a genesis constant):")
print(f"{'floor F':>9} {'tx/block':>9} {'payments a month':>17} {'inbound':>12} {'state/yr, full node':>20} {'... lean node':>15}")
for F in (300_000, 1_000_000, 3_000_000, 10_000_000, 30_000_000):
    n = F // TX_B
    print(f"{mb(F):7.1f}MB {n:9,d} {n / BLOCK_S * 86_400 * 30:17,.0f} {F * 8 / BLOCK_S / 1e6:8.2f} Mbit/s "
          f"{n * STATE_B * BLOCKS_YR / 1e9:16,.1f} GB {n * LEAN_B[0] * BLOCKS_YR / 1e9:6,.1f}-{n * LEAN_B[1] * BLOCKS_YR / 1e9:.1f} GB")
print(f"capacity if M never leaves the floor: {n_free} tx a block = {n_free / BLOCK_S:.3f} tx/s = {n_free / BLOCK_S * 86_400 * 30:,.0f} payments a month "
      f"(D-30 item 2 reads ~8M wallets served at once, which is a 3 MB median)")

print("\n=== 9. AN ORDINARY PAYMENT: is it still economic?")
print(f"fee {agc(FEE_TX):.6f} AGC = one epoch's demurrage (0.5%) on {agc(FEE_TX) / DEMURRAGE:.3f} AGC held")
print(f"{'payment':>10} {'fee as a share of it':>22}")
for pay in (0.01, 0.1, 1.0, 10.0, 100.0):
    print(f"{pay:8.2f} A {agc(FEE_TX) / pay:22.3%}")
cost_hi = NODES * NODE_USD_MO * 12
cost_lo = NODES * NODE_USD_LO * 12
per_hi, per_lo = cost_hi / PAY_YR_1B, cost_lo / PAY_YR_1B
print(f"\nnode cost [ASSUMED]: {NODES} nodes: ${cost_lo:,.0f} (cost_1B.py) .. ${cost_hi:,.0f} (design.md §9) a year = ${per_lo:.7f} .. ${per_hi:.7f} a payment at 1B wallets")
print(f"the fee covers that per-payment node cost once AGC is worth more than ${per_lo / agc(FEE_TX):.4f} .. ${per_hi / agc(FEE_TX):.4f}  (at 1B wallets only)")
print(f"{'AGC price':>10} {'payment fee':>13} {'x node cost per payment ($300 basis)':>40}")
for usd in (0.001, 0.01, 0.10, 1.0, 10.0):
    print(f"{usd:10.3f} ${agc(FEE_TX) * usd:12.7f} {agc(FEE_TX) * usd / per_hi:40.2f}x")

print("\n=== 10. FEE INCOME AGAINST THE BLOCK REWARD, by scale (why fees cannot pay for launch: that is Q-C2, D-28)")
for w, tps in (("1M", 0.39), ("10M", 3.9), ("100M", 39), ("1B", 386)):
    inc = tps * 86_400 * 365 * agc(FEE_TX)
    print(f"  {w:>5} wallets: {tps:6.2f} tx/s  fees {inc:14,.0f} AGC/yr = {inc / agc(TAIL * BLOCKS_YR):7.3%} of the tail reward "
          f"and {inc / 2.17e9:8.4%} of year-1 issuance (2.17B)")

print("\n=== 11. SENSITIVITY: the price per byte does not move; the price per payment and the ceiling's headroom do (Heiko, D-25 item 1)")
for name, b in TX_ALT:
    print(f"  {b:,} B ({name}): {agc(FEE * b):.6f} AGC a payment; 1B block {mb(BLOCK_TX_1B * b):,.1f} MB = {BLOCK_TX_1B * b / CEIL:.1%} of the ceiling")


print("\n=== 12. CHECKS: every figure docs/fees.md quotes from this script, and the two rows of Story 1.7's I/O matrix")
_n = 0
def ok(what, have, want, tol=0):
    global _n
    assert abs(have - want) <= tol, f"{what}: model gives {have}, docs/fees.md records {want} (+/- {tol})"
    _n += 1
# the inputs, against their components (D-32)
ok("D-32: a transaction is an 8,000 B proof plus 392 B", TX_B, 8_000 + 392)
ok("D-32: permanent state a payment is nullifier 32 + 2 x 152 + accounting 12 + fee 8", STATE_B, 32 + 2 * 152 + 12 + 8)
ok("D-25: the price, f = 10% of a tail day over a ceiling day", FEE, round(0.10 * TAIL / CEIL))
# matrix row 1: an honest payment, in AGC and in node-cost terms
ok("an honest 8,392 B payment (AGC)", agc(FEE_TX), 0.000940, 0.0000005)
ok("...in atomic units", FEE_TX, 939_904)
ok("the matrix's ~15 KB (15,008 B) payment (AGC)", agc(FEE * 15_008), 0.001681, 0.0000005)
ok("its fee equals one epoch's demurrage on (AGC)", agc(FEE_TX) / DEMURRAGE, 0.188, 0.0005)
ok("node cost, low: AGC price at which the fee covers it at 1B wallets (USD)", per_lo / agc(FEE_TX), 0.0067, 0.00005)
ok("node cost, high: AGC price at which the fee covers it at 1B wallets (USD)", per_hi / agc(FEE_TX), 0.0319, 0.00005)
ok("the fee as a share of a 1 AGC payment", agc(FEE_TX) / 1.0, 0.00094, 0.0000005)
# matrix row 2: an attacker filling every block for a day, in AGC a day
ok("floor block holds this many payments", FLOOR // TX_B, 35)
ok("cost of a day of floor blocks (AGC)", agc(FEE_TX * (FLOOR // TX_B) * BLOCKS_DAY), 23.7, 0.05)
ok("cost of a day of 3 MB blocks (AGC)", agc(FEE_TX * (SURGE * FLOOR // TX_B) * BLOCKS_DAY), 241.6, 0.05)
ok("cost of a day of 6 MB blocks (AGC)", agc(FEE_TX * (2 * SURGE * FLOOR // TX_B) * BLOCKS_DAY), 483.2, 0.05)
ok("cost of a day at the ceiling, counted in bytes (D-25's figure, AGC)", agc(FEE * CEIL * BLOCKS_DAY), 43_293, 0.5)
ok("...and in whole transactions (a shade under)", agc(FEE_TX * (CEIL // TX_B) * BLOCKS_DAY), 43_293.2, 0.05)
ok("a floor-pinned chain carries this many payments a month", (FLOOR // TX_B) / BLOCK_S * 86_400 * 30, 756_000)
ok("the 1B-wallet block (MB)", mb(BLOCK_TX_1B * TX_B), 388.5, 0.05)
ok("...as a share of the ceiling", BLOCK_TX_1B * TX_B / CEIL, 0.724, 0.0005)
# F-1: the median never leaves the floor at this price
ok("penalty of the 36th payment at the tail (AGC)", agc(pen(TAIL, (FLOOR // TX_B + 1) * TX_B, FLOOR)), 0.0297, 0.00005)
ok("...in year 1", agc(pen(R_Y1, (FLOOR // TX_B + 1) * TX_B, FLOOR)), 0.436, 0.0005)
ok("...as a multiple of the fee, tail", pen(TAIL, (FLOOR // TX_B + 1) * TX_B, FLOOR) / FEE_TX, 32, 0.5)
ok("...as a multiple of the fee, year 1", pen(R_Y1, (FLOOR // TX_B + 1) * TX_B, FLOOR) / FEE_TX, 464, 0.5)
ok("a payment wholly above M, tail (AGC)", agc(pen(TAIL, FLOOR + TX_B, FLOOR)), 0.47, 0.005)
ok("...year 1", agc(pen(R_Y1, FLOOR + TX_B, FLOOR)), 6.88, 0.005)
ok("...as a multiple of the fee, tail", pen(TAIL, FLOOR + TX_B, FLOOR) / FEE_TX, 500, 1)
ok("...as a multiple of the fee, year 1", pen(R_Y1, FLOOR + TX_B, FLOOR) / FEE_TX, 7_300, 50)
ok("M* at the tail (MB)", mb((TAIL * TX_B / FEE) ** 0.5), 6.7, 0.05)
ok("M* in year 1 (MB)", mb((R_Y1 * TX_B / FEE) ** 0.5), 25.7, 0.05)
ok("Monero's floor at a 300 KB median, tail (atomic/B)", monero_floor(TAIL, FLOOR), 19_000)
ok("...year 1 (R = 8,796 AGC: the reward at block 1 is 8,796.x)", monero_floor(R_Y1, FLOOR), 278_540)
ok("...a payment at it, tail (AGC)", agc(monero_floor(TAIL, FLOOR) * TX_B), 0.159, 0.0005)
# the width rule and fee income
ok("wide blocks that flip the short median", WIDE, 51)
ok("fee income at 1B wallets, share of the tail reward", 386 * 86_400 * 365 * agc(FEE_TX) / agc(TAIL * BLOCKS_YR), 0.073, 0.0005)
ok("fee income at 100M wallets, share of the tail reward", 39 * 86_400 * 365 * agc(FEE_TX) / agc(TAIL * BLOCKS_YR), 0.0073, 0.00005)
print(f"  ✓ {_n} recorded figures reproduced (docs/fees.md §2-§4, §5 F-1, §7; the I/O matrix's two rows)")


print("\n=== 13. THE 778 B BASIS (Story 14.2, D-234 section 5, DW-710): sections 1-12 above are the 8,392 B basis docs/fees.md 1-8 quote and the code's 6,920 B basis;")
print("    this section re-derives C1, the ceiling, the floor and the penalty constant on the 778 B payment, and every figure docs/fees.md section 9 quotes is asserted")
import os as _os, sys as _sys
_sys.path.insert(0, _os.path.dirname(_os.path.abspath(__file__)))
import basis_778 as _b778
_d778 = _b778.report()
print(f"  ✓ {_b778.check_docs(_d778)} figures of docs/fees.md section 9 reproduced (the 778 B median-rule figures: median_sim.py --check; the mutants: basis_778.py --mutants)")
