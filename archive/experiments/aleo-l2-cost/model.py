#!/usr/bin/env python3
"""AGC L2 cost per transaction — a model on measured Aleo prices.

Every input is tagged. MEASURED = leo 4.4.4 fee calculator on a local devnode,
2026-09-18 (that calculator matched the fee actually charged, to the microcredit,
on every function executed that day — archive/experiments/aleo-upkeep/RESULTS.md). ASSUMED = not measured.
Run: python3 archive/experiments/aleo-l2-cost/model.py
"""
UC = 1_000_000  # microcredits per credit

# ── MEASURED ─────────────────────────────────────────────────────────────
DIRECT_L1_SPEND   = 2_139    # uc, one AGC spend straight on L1 (settle_table, executed)
DA_UC_PER_BYTE    = 1.75     # uc/byte, data posted as [field;128] public input, all-in (da_size_probe f_128)
DA_CHUNK_BYTES    = 4_096    # above ~4 KB per tx the storage price turns superlinear (f_256: 2.8 uc/B, f_512: 5.0)
SETTLE_VALIDITY   = 150_350  # uc per batch: Snark::verify in finalize, vk in a mapping, 2 KB proof (settle_vk_in_state)
SETTLE_COMMITTEE5 = 14_843   # uc per batch: 5 x signature::verify in finalize (settle_probe settle_sig5)
ALEO_TPS          = 50       # whole chain, shared (archive/eras/aleo/phase-1.md §0.4, cited there)

# ── ASSUMED ──────────────────────────────────────────────────────────────
# Bytes an AGC payment must put on L1 for data availability: 2 nullifiers + 2 note
# commitments (4 x 32 B = 128 B) plus a share of per-city demurrage totals. Encrypted
# notes delivered to recipients off-chain. 300 B is the pessimistic case.
DA_BYTES_PER_TX   = (128, 300)
BILLION_TX_PER_S  = 1e9 / 2_592_000     # one payment per wallet per month: 385.8 tx/s
TX_PER_YEAR       = 12e9

def per_tx(settle, B, da_bytes):
    return settle / B + da_bytes * DA_UC_PER_BYTE

def l1_slots_per_tx(B, da_bytes):
    return 1 / B + da_bytes / DA_CHUNK_BYTES

rows = []
for name, settle, dab in [
    ("rollup, validity proof, data on Aleo", SETTLE_VALIDITY, DA_BYTES_PER_TX),
    ("validium, validity proof, data OFF Aleo", SETTLE_VALIDITY, (0, 0)),
    ("committee-signed, data on Aleo", SETTLE_COMMITTEE5, DA_BYTES_PER_TX),
]:
    for B in (100, 1_000, 10_000):
        lo, hi = per_tx(settle, B, dab[0]), per_tx(settle, B, dab[1])
        slots = l1_slots_per_tx(B, dab[1])
        share = BILLION_TX_PER_S * slots / ALEO_TPS
        rows.append((name, B, lo, hi, DIRECT_L1_SPEND / hi, TX_PER_YEAR * hi / UC, share))

print(f"direct on L1: {DIRECT_L1_SPEND} uc/tx; 1B wallets x 1 payment/month = "
      f"{TX_PER_YEAR * DIRECT_L1_SPEND / UC / 1e6:.1f}M credits/yr, needs "
      f"{BILLION_TX_PER_S / ALEO_TPS:.1f}x all of Aleo\n")
print(f"{'design':<42}{'batch':>7}{'uc/tx':>16}{'cheaper':>9}{'credits/yr @1B':>16}{'Aleo share @1B':>16}")
for name, B, lo, hi, x, yr, share in rows:
    rng = f"{lo:,.0f}" if lo == hi else f"{lo:,.0f}–{hi:,.0f}"
    print(f"{name:<42}{B:>7,}{rng:>16}{x:>8.0f}×{yr/1e6:>13.2f}M{share:>15.0%}")
