#!/usr/bin/env python3
"""What a hobbyist AGC node stores, downloads and verifies at a given load.

Companion to docs/research/transaction-constraint-future.md section 5A. Pure arithmetic, no I/O.
Decimal units (1 TB = 1e12 B). A "month" is 30 days and a "year" is 12 such months, so
1.5e9 payments a month is 579 payments a second, as in the rest of the docs.

Inputs and where each comes from (nothing here is measured by this script):
  WIRE       6,920 B a payment on the wire (D-33; docs/design.md section 9)       [MEASURED, Story 2.4]
  PROOF      6,528 B of it is the proof                                           [MEASURED]
  BLOCK_WHOLE 6,966.5 B a payment in a whole stored block (100k payments)         [MEASURED, Story 6.4, D-224]
  KEPT_FILES 424 B  = 392 B statement + 32 B transaction id                       [MEASURED, Story 6.4]
  TAGS       234 B  = the three scanner tag tables (18 + 80 + 136)                [MEASURED, Story 6.4]
  CELLS      176 B  = note-tree cells                                             [MEASURED, Story 6.4]
  NF_ROW      40 B  = nullifier 32 + first-spend height 8                         [MEASURED, Story 6.4]
  VERIFY_S   4.1 ms to verify one proof (bench/note_tree_depth/, Jawad, one thread) [MEASURED];
             10 ms is design.md's older figure [MEASURED, 2026-09].
  VERIFIES   1 to 3 verifications of each payment on a node (D-217 section 5: relay admission, mempool, block) [READ]
  CEILING    77,582 payments a block at the 2^29 B block ceiling (D-36)           [DERIVED]
  Everything else is arithmetic on these.
"""
import sys

MONTH_S = 30 * 86400
BLOCK_S = 120
WIRE, PROOF = 6920, 6528
BLOCK_WHOLE = 6966.5
KEPT_FILES, TAGS, CELLS, NF_ROW = 424, 234, 176, 40
PRUNED = KEPT_FILES + TAGS + CELLS + NF_ROW          # 874 B
STATEMENT_AND_ID = WIRE - PROOF                      # 392 B: the payment without its proof (the statement)
VERIFY_S = (0.0041, 0.010)
CEILING = 77_582
REWIND_BLOCKS = 720
UNDO = 2922                                          # note-tree undo journal a payment, above the floor only
HDD_PER_TB, NVME_PER_TB = 51.87, 226.0               # diskprices.com, 2026-10-26 [CITED, see web-findings.md]

TB = 1e12


def load(wallets, per_month):
    pm = wallets * per_month
    rate = pm / MONTH_S
    return pm, rate, rate * BLOCK_S


def scenario(label, wallets, per_month):
    pm, rate, per_block = load(wallets, per_month)
    py = pm * 12
    print(f"\n=== {label}: {wallets/1e6:g}M wallets x {per_month:g}/month ===")
    print(f"payments {pm/1e9:.3f}B/month, {rate:,.0f}/s, {per_block:,.0f} a block "
          f"({per_block/CEILING:.0%} of the 2^29 B ceiling)")
    mbit = rate * WIRE * 8 / 1e6
    print(f"download, every payment once : {pm*WIRE/TB:7.2f} TB/month  {mbit:8.1f} Mbit/s sustained")
    print(f"  ... if each is received 6 to 11 times (push flood, degree ~12; section 5A.3, UNMEASURED): "
          f"{pm*WIRE*6/TB:.1f}-{pm*WIRE*11/TB:.1f} TB/month  {mbit*6:.0f}-{mbit*11:.0f} Mbit/s")
    print(f"  ... blocks only, one proof a block (aggregation; 392 B statement + 32 B id a payment): {pm*(STATEMENT_AND_ID+32)/TB:6.3f} TB/month")
    print(f"verify cores, 4.1 ms / 10 ms : once {rate*VERIFY_S[0]:.1f} / {rate*VERIFY_S[1]:.1f};  "
          f"three times {3*rate*VERIFY_S[0]:.1f} / {3*rate*VERIFY_S[1]:.1f}")
    print(f"storage growth a year (logical): pruned today {py*PRUNED/TB:7.2f} TB   "
          f"lean node {py*32/TB:6.2f}-{py*NF_ROW/TB:.2f} TB   whole blocks kept {py*(BLOCK_WHOLE+450)/TB:8.1f} TB")
    print(f"  disk bill for a year of growth: pruned {py*PRUNED/TB*HDD_PER_TB:8,.0f} USD on HDD;   "
          f"lean {py*NF_ROW/TB*NVME_PER_TB:6,.0f} USD on NVMe (nullifier lookups are random reads)")
    # joining late: replay one year of history
    dl = py * BLOCK_WHOLE / TB
    core_days = py * VERIFY_S[0] / 86400
    print(f"joining after one year (replay): download {dl:7.1f} TB (whole blocks), verify {core_days:8.0f} core-days "
          f"= {core_days/8:6.0f} days on 8 cores (at 4.1 ms)")
    # window held whole above the floor
    wp = per_block * REWIND_BLOCKS
    print(f"rewind window (fixed, {REWIND_BLOCKS} blocks = {wp/1e6:.1f}M payments): whole blocks {wp*BLOCK_WHOLE/TB*1000:6.0f} GB, "
          f"tree undo journals {wp*UNDO/TB*1000:5.0f} GB; lean node keeps ~{wp*NF_ROW/1e9:.1f} GB of by-height nullifiers")


if __name__ == "__main__":
    print(__doc__.split("Inputs")[0])
    scen = [
        ("the design point (design.md section 9)", 1e9, 1),
        ("100M wallets, once a month (design.md: 'ordinary infrastructure')", 100e6, 1),
        ("100M wallets, 4 a month", 100e6, 4),
        ("10M wallets, 30 a month", 10e6, 30),
        ("the founder's question: 50M wallets, 30 a month", 50e6, 30),
    ]
    for s in scen:
        scenario(*s)
    print("\n=== proof-size what-ifs at 50M x 30 (download once per payment) ===")
    pm = 50e6 * 30
    for name, proof in [("UltraHonk ZK Keccak, today", PROOF), ("UltraPlonk, D-22 fallback (measured 2,144 B)", 2144),
                        ("Groth16 BN254 uncompressed (256 B)", 256), ("Groth16 compressed (128 B)", 128),
                        ("one proof a block (aggregation): statement + id only", 32)]:
        wire = STATEMENT_AND_ID + proof
        print(f"  {name:<50} {wire:>6} B a payment  {pm*wire/TB:7.2f} TB/month")
    print("\n=== what download a hobbyist's line allows (every payment once) ===")
    for name, tb_month in [("1.2 TB/month cap (Xfinity legacy)", 1.2), ("1.25 TB (Cox)", 1.25), ("3.3 TB (India fibre fair-use)", 3.3)]:
        ppm = tb_month * TB / WIRE
        print(f"  {name:<36} {ppm/1e6:6.0f}M payments/month = {ppm/MONTH_S:5.0f}/s = "
              f"{ppm/1e6/30:5.1f}M wallets at 30/month, {ppm/1e6/4:5.1f}M at 4/month, {ppm/1e6/1:5.0f}M at 1/month")
    for mbit in (25, 50, 100):
        ppm = mbit * 1e6 / 8 / WIRE * MONTH_S
        print(f"  {mbit:>3} Mbit/s sustained link (no cap)      {ppm/1e6:6.0f}M payments/month = {ppm/MONTH_S:5.0f}/s, "
              f"{ppm/1e6/30:5.1f}M wallets at 30/month, {ppm/1e6/4:5.1f}M at 4/month")
