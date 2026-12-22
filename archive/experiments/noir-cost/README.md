# Noir / Barretenberg prover — the same payment, measured, 2026-09-18

**Why this exists.** The Leo/Aleo prover came out at ~$10M a year for a billion wallets
(`../l2_cost/prover/`), all of it paid to parties outside AGC. The founder: *"In Monero, we were
paying nothing to the outside world, everything was carried out by the miners."* So this
runs **the same circuit** through Noir's toolchain and asks which designs let AGC pay its
own provers, the way Monero paid its miners in XMR.

⛔ **These are measurements on one laptop, not a design.** Same machine as the Aleo run: Intel
i5-1135G7, 4 cores / 8 threads, 15 GB RAM, **no GPU**. Tools: `nargo 1.0.0-beta.22` and
`bb 5.0.0-nightly.20260522`, the newest pair in Aztec's own `bb-versions.json` compatibility
table. Proof system: **UltraHonk**, with zero knowledge. Every row was proved and then
verified.

## 1. One payment, and batches of them

**The circuit** (`gen.py`; `example_b16.nr` shows one instance) is a line-for-line port of the
Leo circuit: ownership, the input note's commitment, **depth-32 Merkle membership**, the
nullifier, **demurrage owed from a public `k`**, value conservation, and two output notes.
✅ **It computes the right answer:** a 1 AGC coin at 12 months owes `58,377,194`, the
flat-rate value from `reference/phase1-math`.

| batch `B` | gates | **prove** | CPU-s | peak RAM | proof | vk | verify |
|---|---|---|---|---|---|---|---|
| 1 | 8,979 | **0.33 s** | 1.3 | 36 MB | 14,656 B | 3,680 B | ~10 ms |
| 4 | 19,305 | 0.52 s | 2.3 | 52 MB | 14,656 B | 3,680 B | ~10 ms |
| 16 | 60,612 | 1.2 s | 6.0 | 109 MB | 14,656 B | 3,680 B | ~10 ms |
| 64 | 225,840 | 3.9–6.8 s | 30 | 336 MB | 14,656 B | 3,680 B | ~20 ms |
| 256 | 886,752 | 24.5 s | 121 | 1.3 GB | 14,656 B | 3,680 B | ~20 ms |
| **1,024** | **3,530,400** | **86–90 s** | **432** | **4.7 GB** | 14,656 B | 3,680 B | ~40 ms |

`[MEASURED]` **Control:** changing one public output (the last payment's `owed`) makes
verification **fail**, and restoring it makes it pass. Gate counts come from the bytecode
alone, before any witness exists, so the compiler cannot have merged the repeated payments.

**Per payment at B=1,024: ~3,450 gates, 0.42 CPU-s, 4.6 MB of RAM.** On Leo/Aleo the same
payment cost **84,350 constraints, ~75 CPU-s and ~1 GB.** On the same laptop, Noir is **~180×
cheaper in CPU and ~200× in memory.** `[DERIVED]` The two constraint systems count
differently (Barretenberg has native Poseidon2 and lookup gates), so **time and memory are
the fair comparison.** Those are measured, not counted.

## 2. Folding users' own proofs, so the batcher never sees a payment

Leo cannot do this at all (`Snark::verify` is finalize-only). **Noir can:**
`std::verify_proof_with_type` verifies an UltraHonk proof inside a circuit (proofs made with
`bb prove -t noir-recursive`, proof type `6` in this build). Scripts: `aggregate/`.

| proofs verified inside one proof | gates | prove | CPU-s | RAM |
|---|---|---|---|---|
| 1 | 703,659 | 16 s | 78 | 1.0 GB |
| 2 | 1,469,702 | 37 s | 171 | 2.0 GB |
| 4 | 3,001,787 | 69 s | 329 | 3.9 GB |

`[MEASURED]` **Control:** corrupting one field of the inner proof makes the aggregator
**unprovable**, and no proof is produced. The recursion really checks the inner proof.

📐 **Verifying one proof inside another costs ~84 CPU-s, about 200× the cost of the payment
itself.** Privacy from the batcher is real on Noir, and it is expensive. ⬜ The IPA/rollup
target (`-t noir-rollup`) and folding schemes (Chonk, which Aztec uses) exist to cut this.
**Not measured.**

## 3. Three ways to run it, at a billion wallets (386 payments/s)

`[DERIVED]` from the tables above. `[ASSUMED]` $0.04 per vCPU-hour, as before.

| design | who sees payments | compute | at 1B wallets |
|---|---|---|---|
| **A. a batcher re-proves everyone** | ⚠️ the batcher | 0.42 CPU-s/payment | **~163 cores, ~$56k/yr** |
| **B. users prove, a batcher folds their proofs** | nobody | ~84 CPU-s/payment | ~32,000 cores, **~$11M/yr** |
| **C. users prove, every validator checks every proof** — the Monero shape | nobody | ~10 ms per proof per validator | **~4 cores per validator** |

**C is the one that matches Monero,** and its cost isn't compute:
- **Proving is done by users.** On this laptop it takes 0.33 s, 36 MB. A phone is slower
  but in the same class. `[ASSUMED: not measured on a phone]`
- **Checking is cheap:** ~4 cores keep up with a billion wallets.
- ⚠️ **The cost is data.** Each transaction carries a **14.6 KB** proof. At 386 tx/s that is
  **5.8 MB/s (46 Mbit/s) into every node**, and **182 TB/yr** if proofs are kept, or
  **~3.5 TB/yr** if nodes discard proofs once verified and keep only notes and nullifiers.
  📐 **The same wall Monero hit, block space, in a new form.** B exists to trade compute
  for exactly this data.

## 4. What this means for "paying nothing to the outside world"

**Monero's miners were never free.** They spent real electricity and were paid in XMR, from
emission and fees. What Monero avoided was paying **someone else's currency to someone
else's network.** Measured against that:

| base | who is paid | in what |
|---|---|---|
| **Aleo** (L1, or an L2 on it) | Aleo validators, plus an AGC-run prover | **Aleo credits + cloud dollars** |
| **Aztec** | Aztec sequencers and provers, and Ethereum for data and settlement | **Aztec's fee asset, which ultimately pays for ETH gas** — `[STRUCTURAL, from Aztec's documented design; fees not measured here]` |
| **Noir on AGC's own chain** | AGC's own validators / provers | **AGC** — the Monero shape |

**Only the third pays nothing outside.** And on it, design C needs **no batch prover at
all**. Validators verify, and users prove on their own devices. **The provers-as-miners
bill is ~4 cores per validator plus bandwidth, paid in AGC.**

⛔ **What the third option costs, stated plainly:** AGC runs its own chain again, with its own
consensus, validator set, and security budget. **That is the Monero situation AGC left on
2026-09-12** (`archive/eras/monero/Monero-framework-limits.md`), except that the circuit language is now
Noir rather than C++. **It is a re-opening of D-1, not a detail.** ⬜ **That call is the founder's.**

## ⬜ Not measured

- ⬜ **Aztec's actual fee** per AGC-shaped transaction. It needs the Aztec sandbox (Docker,
  several GB). The structural conclusion above does not depend on it.
- ⬜ **Proving on a phone.**
- ⬜ **Folding schemes** (`noir-rollup`/IPA, Chonk) that would make design B cheaper.
- ⬜ **GPU proving** (Barretenberg has CUDA work in progress).
- ⚠️ **`nargo 1.0.0-beta.22` / `bb 5.0.0-nightly`** are pre-release. Aztec's own limitations
  page says its circuits *"remain under-constrained"* (`../../archive/eras/aleo/base-comparison.md` §3).
  **A fast prover on an unaudited stack is fast, not safe.**
- ⛔ **None of this touches `I-9`.**
