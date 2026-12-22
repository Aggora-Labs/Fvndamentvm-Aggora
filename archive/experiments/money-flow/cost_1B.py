#!/usr/bin/env python3
"""Throughput and yearly cost for 1B wallets, one payment each per month: Noir vs Aleo.

Every input is tagged. MEASURED = run on this laptop (i5-1135G7, 4c/8t, no GPU) on
2026-09-18. LIVE = read from a public source that day. ASSUMED = neither.
Run: python3 archive/experiments/money-flow/cost_1B.py
"""
PAYMENTS_YR = 12e9                       # 1B wallets x 12 epochs: exactly what sim/ ran
TPS = PAYMENTS_YR / (365 * 86400)        # sustained average
BLOCK_S = 60                             # the block target (D-805, Story 1.25; 120 s before it; docs/design.md §2.5)

# ── Noir on AGC's own chain: users prove, every node verifies ──────────────────────
NOIR_PROOF_B = 14_656                    # MEASURED archive/experiments/noir-cost (UltraHonk, ZK)
NOIR_TX_B = NOIR_PROOF_B + 352           # + public inputs, nullifier, 2 notes, fee/city/owed/age
NOIR_VERIFY_S = 0.010                    # MEASURED bb verify, per proof
NOIR_PROVE_S = 0.33                      # MEASURED on the user's own device (laptop), per payment
PRUNED_B = 288                           # ASSUMED state kept per tx once proofs are pruned
NODES = 100                              # ASSUMED full nodes (miners/pools + public)
NODE_EUR_MO = (57.30, 150.0)             # LIVE Hetzner AX42 €57.30 (8c, 1 Gbit unmetered); ASSUMED €150 with storage
EUR_USD = 1.10                           # ASSUMED

# ── Aleo ───────────────────────────────────────────────────────────────────────────
ALEO_PAY_UC = 3_442                      # MEASURED fee of archive/experiments/money-flow/aleo `pay` (record in, 2 records out, finalize)
ALEO_USD = 0.0154                        # LIVE CoinGecko, 2026-09-18
ALEO_CIRC = 1.427e9                      # LIVE CoinGecko circulating supply
ALEO_TPS = 50                            # cited, docs (Messari); whole chain, shared
L2_PROVE_VCPU_S = 75                     # MEASURED archive/experiments/aleo-l2-cost/prover (Leo circuit, per payment)
VCPU_USD_H = 0.04                        # ASSUMED cloud on-demand
L2_SETTLE_UC = (390, 920)                # DERIVED archive/experiments/aleo-l2-cost/prover (Leo L2, per payment)


def fmt(x): return f"${x:,.0f}"


print(f"LOAD: {PAYMENTS_YR:,.0f} payments/yr = {TPS:,.1f} tx/s sustained\n")

tx_blk = TPS * BLOCK_S
print("NOIR — AGC's own chain")
print(f"  block ({BLOCK_S}s): {tx_blk:,.0f} tx, {tx_blk * NOIR_TX_B / 1e6:,.0f} MB")
print(f"  per node: {TPS * NOIR_TX_B * 8 / 1e6:,.1f} Mbit/s in, {TPS * NOIR_VERIFY_S:,.1f} cores to verify, "
      f"storage {TPS * PRUNED_B * 31_536_000 / 1e12:,.1f} TB/yr pruned ({TPS * NOIR_TX_B * 31_536_000 / 1e12:,.0f} TB/yr if proofs kept)")
print(f"  a {tx_blk * NOIR_TX_B / 1e6:,.0f} MB block takes {tx_blk * NOIR_TX_B * 8 / 1e9:,.1f} s per hop at 1 Gbit/s")
lo, hi = (NODES * m * 12 * EUR_USD for m in NODE_EUR_MO)
print(f"  network cost/yr ({NODES} nodes): {fmt(lo)} – {fmt(hi)}   paid IN AGC fees to miners")
print(f"  per payment: ${lo / PAYMENTS_YR:.7f} – ${hi / PAYMENTS_YR:.7f}   per wallet/yr: ${lo / 1e9:.5f} – ${hi / 1e9:.5f}")
print(f"  users' own proving: {NOIR_PROVE_S} s per payment on their device = {NOIR_PROVE_S * 12:.1f} s/yr each, no network cost\n")

aleo_l1_cr = PAYMENTS_YR * ALEO_PAY_UC / 1e6
print("ALEO — L1, every payment a transaction")
print(f"  needs {TPS:,.0f} tx/s; the WHOLE chain does ~{ALEO_TPS} ⇒ {TPS / ALEO_TPS:.1f}× over capacity — cannot carry it")
print(f"  fees if it could: {aleo_l1_cr / 1e6:,.1f}M credits/yr = {fmt(aleo_l1_cr * ALEO_USD)} at today's price, "
      f"= {aleo_l1_cr / ALEO_CIRC:.1%} of circulating ALEO every year, paid OUTSIDE AGC\n")

prove = PAYMENTS_YR * L2_PROVE_VCPU_S / 3600 * VCPU_USD_H
s_lo, s_hi = (PAYMENTS_YR * u / 1e6 for u in L2_SETTLE_UC)
print("ALEO — with an AGC-run L2 (the only way it carries 1B)")
print(f"  proving: {fmt(prove)}/yr cloud CPU;  settlement: {s_lo / 1e6:,.1f}–{s_hi / 1e6:,.1f}M credits = "
      f"{fmt(s_lo * ALEO_USD)}–{fmt(s_hi * ALEO_USD)}/yr")
print(f"  total ≈ {fmt(prove + s_lo * ALEO_USD)} – {fmt(prove + s_hi * ALEO_USD)}/yr, paid OUTSIDE AGC; operator sees every payment")
