# Implementation plan — AGC on Noir, in eight gated phases

> ### 🏗️📐∎ Drawn 2026-09-18 by Winston, Ege and Heiko, at the founder's request
>
> **Built from** [`design.md`](../../docs/design.md) (D-8, D-9, and Heiko's conditions in §3.3–§3.4) and
> the working prototype in [`../testnet/`](../../testnet).
>
> ⛔ **The testnet is a prototype, not phase one.** It proved the money flow is exact on Noir,
> on Aleo and at a billion wallets. **Nothing in it ships except the rules and the tests.**
>
> ⛔ **Every exit gate is a measurement, not a statement that something is done.** A phase
> without a measured gate is not finished.

## The phases

| Phase | What gets built | Exit gate | Leads |
|---|---|---|---|
| **P0: Freeze the spec** | Decide ~~Q-C0~~ ✅ (D-6), ~~Q-C3~~ ✅ (D-21, block timing under merge-mining), **Q-C4** (fee per byte and block cap), ~~Q-C24~~ ✅ (D-17, note encryption). **Re-derive `X` under D-9** (the zone mint is +50% over it: 236.73M against 157.68M since D-843, landing with Story 1.26; +46%, 229.84M, under D-809, landed with Story 1.24; +83% under D-806, +95% on the 34,100-city roster). Pin nargo/bb. **Spike Q-C25: fork Tari, or write the node** (the founder leans Tari). | `design.md` v1 with no genesis-blocking `[OPEN]`; the Tari spike priced; **Jean's attack review of the whole spec** | Winston · Ege · Heiko |
| **P1: The payment circuit** | The real `pay` circuit: domain-separated hashes (H-1), `city < CITY_ID_BOUND` (H-3; 65,536 since D-211, the roster itself is 28,414 cities, D-808, landed with Story 1.24), fee term, encrypted note outputs (D-17: bind a hash of the ciphertext, do not prove the encryption). Cross-implementation vectors: Noir against `reference/phase1-math`. | `owed` agrees on ≥10,000 vectors; **Heiko's under-constraint review closes with nothing open**; every attack test rejects | Heiko |
| **P2: The node, one machine** | Rust node (a Tari fork if Q-C25 says so): note tree, nullifiers, **root-history window (H-2)**, the 28,414 counters (D-808, landed with Story 1.24), the `k` table, roster and zones, **in-process proof verification**, mempool, per-byte fees. **It calls `phase1-math`; it never re-types it.** The testnet harness ported onto it. | **≥381 tx/s verified on the target server class**; state after replaying 1M wallets identical to `testnet/sim` | Winston |
| **P3: The wallet** | Keys, note scanning (D-17: view-tag scan. ⚠️ Measured 2026-09-27, D-32: **~2.2 GB and 2.3–3.4 core-hours/day at 1B wallets**, not the ~96 MB and ~2 min derived; ordinary for an always-online desktop to ~100M, Q-C28), desktop proving, **a phone-proving spike (Q-C6)**, true-value display (D-7), city choice (Q-C7). | A phone proves a payment within a stated budget; a recipient finds its notes without the sender's help | Ege (scanning) · Winston |
| **P4: Consensus** | Monero merge-mining **only** (Tari's SHA3 half removed), difficulty, **founder checkpoints (I-8)** with a published retirement rule (Q-C1), compact block relay, a multi-node private testnet, the **launch-miner plan (Q-C2, M-2)**. | 10+ nodes under sustained load; orphan rate measured at block sizes matching 1B wallets | Winston |
| **P5: Mechanism 3** | Award registry, **one signing key per city** (⛔ not a judge registry — D-45), **hash-chain checkpoint links** (⛔ not m-of-n attestations), the tranche ratchet, the **WIPF + 10% monthly cap**, **signed cancellation**, the payout circuit. ~~Q-C10~~ ⛔ · ~~Q-C11~~ ✅ · ~~Q-C13~~ ✅ · **Q-C15 (per-payout counter against I-7)**, Q-C22. | The `phase1-math` drawdown tests pass on-chain; **Jean clears Q-C15** | Heiko · Ege |
| ⛔ **P5a: Mechanism 4 — the Foundation** | `[ADDED 2026-10-08 — D-66…D-70]` The **frozen city permutation** (derived from the roster's hash, hash-pinned, ⛔ **a genesis artifact that cannot be produced after launch**), the arithmetic in `phase1-math`, the **16th `AgcTable`** and **8th `check_aligned` engine**, ⛔ **the first SCHEDULED consensus action** (the epoch boundary, atomic and rewind-reversible across 720), the **1-of-1 threshold signer set**, and payment with a **mandatory purpose that names the work and never a person** (I-2). ⛔ **Genesis-blocking: a new issuance stream and a new selection rule are both consensus, so neither can be added later without a hard fork.** ⚠️ **F1–F12 and F14 closed; ⛔ F13 OPEN (Q-C35).** | Mechanism 4 runs end to end on the private network **beside the other three**, with ten nodes byte-identical; the block reward **identical with and without the Foundation** (R-23) | Winston · Heiko |
| **P6: Public testnet** | Load at scale, spam tests against the fee floor, pruning, ops tooling. | Stable for N weeks at a stated load | Winston |
| **P7: Audit and genesis** | **External audit (I-9)** of every circuit and the node's consensus code. Genesis ceremony: roster sha256, `k` table, zones, verifying keys, ⛔ **and the frozen city permutation (D-66 F3) — a SECOND pinned artifact, rebuilt from the roster's hash**, ⛔ **and the AGC header layout (D-86: eight fields, `body_root` chaining each payment's transaction id, known-answer vectors `KAT_*` in `blocks/agc_block/tests.rs`, re-derived by `kat_independent.py`) — a THIRD frozen format; changing it after genesis is a hard fork.** ⛔ **AND THAT THIRD ARTIFACT IS ONLY WELL-DEFINED RELATIVE TO THE SECOND — added 2026-10-10 by Story 2.6d's hand-run review (DW-208).** Since D-86, `body_root` is **a function of the committed verification key**: `body_root_for_network` → `transaction_id_for_network` → `to_wire_bytes` → `wire.rs`'s `log_n()` → `genesis_log_circuit_size()`, which reads `GENESIS_VK`. ⚠️ **The vk is still `[CANDIDATE]` until Story 1.12**, so ⛔ **if 1.12's audited circuit crosses a power of two, `log_n` moves, the proof length moves, and with it every `transaction_id`, every non-genesis `body_root`, every non-genesis block hash and ALL EIGHT KAT VECTORS.** ⭐ **Genesis itself is safe** (empty body, so no transaction id is computed). ⭐ **So these two artifacts freeze TOGETHER or not at all, and the KATs must be regenerated by `kat_independent.py` if the audited circuit's size changes.** | The auditor's findings closed; frozen artifacts published and reproducible | all |

📐 **Dated note, 2026-11-28 (Story 22.6, D-836) `[CANDIDATE]`:** P3's "~2.2 GB a day" (the table above) is for a wallet that fetches a
ciphertext only where the view tag matches. Since Story 16.9 the wallet fetches every ciphertext of every scanned block that
has one, so that figure is too low and the row's "ordinary ... to ~100M" was not re-derived for the download
(`design.md` §9, "What a wallet asks a node").

## Order and gates

```
P0 ──► P1 ──────────────┐
  └──► P2 ──► P3        ├──► P4 ──► P5 ──► P6 ──► P7 ──► genesis
                        │
        (P1 gates P4: nothing is merge-mined against an unfrozen circuit)
```

- **P1 and P2 run in parallel.** P2 can build against the test circuit and swap in P1's.
- **P1 gates P4.** The verification key freezes at genesis, so nothing reaches a multi-node
  chain on a circuit that is not final.
- ⛔ **An audit clears only what it reviewed** (Heiko). A circuit changed after P7 starts is
  audited again.
- **Jean attacks at three gates:** the frozen spec (P0), Q-C15 (P5), and the public testnet
  (P6).

## P0, concretely — the first week

1. **The Tari spike (Q-C25).** Build Tari's base node. Locate its PoW apportionment and its
   transaction validation. Price two changes: merge-mining only, and notes/nullifiers/Noir in
   place of Mimblewimble. **Output: a go/no-go with an estimate.** Winston.
2. ~~**Note encryption (Q-C24).**~~ ✅ **Done 2026-09-22 → D-17**, `note-encryption.md`. *Was:* Survey the schemes other Noir/UltraHonk systems use (Aztec's
   note tagging and encryption is the nearest precedent); cost the ciphertext bytes per output
   against §9's bandwidth budget. Ege, reviewed by Heiko.
3. **`X` under D-9.** Re-derive the mint against the five zones, or record why `X` no longer
   applies. Ege.
4. **The fee schedule (Q-C4).** Derive the per-byte price and block cap from the node cost
   miners must cover (M-2), then check them against a spam budget. Winston, attacked by Jean.
5. **Pin the toolchain.** Record exact nargo and bb versions and hashes in the repo. Heiko.

## What already exists and carries forward

- **`reference/phase1-math`** — the consensus arithmetic, **27 tests** (D-6 added the frozen-table test; Story 1.18 the zone deposit). **The node calls it.**
- **`archive/experiments/money-flow/RULES.md` + `testnet/sim`** — the load model and the replay oracle for P2's gate.
- **`archive/experiments/money-flow/noir/pay`** — the starting point for P1, with H-1…H-3 still to fix.
- **`bench/`** — every cost claim, reproducible.
