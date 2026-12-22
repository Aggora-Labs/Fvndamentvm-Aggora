# Why an AGC transaction is ~15 KB, and how to make it smaller

> 📜 **Dated record of the UltraHonk stack (2026-09-24), kept for its reasoning.** Everything below about UltraHonk, Barretenberg and `bb` describes the proof system AGC ran until **Story 14.8 (2026-11)**. **D-233 (2026-11-06) moved AGC to PLONK on gnark; the payment is 778 B (822 B with two inputs), D-234.** The built stack's sizes and times: `design.md` §3.3a and `circuits/plonk/README.md`; the measured record of the comparison: `design.md` §3.3a. A reader who wants the current number reads those, not this page. `[CANDIDATE]`; nothing clears I-9.

> ✅ **Answered 2026-09-24 by D-22 ([`spike-proof-size.md`](spike-proof-size.md)). Read this page as the
> record of the question.**
> - **Lever 1 is solved without a patch:** the Keccak transcript is the de-padded configuration upstream
>   already supports. **8,000 B, measured**, against 14,656 B.
> - **"Constant regardless of circuit size" holds only for the Poseidon2 transcript.** Under Keccak the
>   proof grows by 384 B each time the gate count doubles.
> - **Lever 2 (aggregation) is priced and ruled out:** ~29,400 cores at 350 tx/s. Folding would let the folder
>   see witnesses.
> - **UltraPlonk measured at 2,144 B** and still not adopted.
> - **D-18's ≤ 8 KB:** missed by ~0.35 KB. Compressed points should close it (Story 1.19).

`[CANDIDATE — research, 2026-09-22. Ege, for the founder. Not decided. Heiko has not reviewed the
soundness of any change proposed here, and an external audit (I-9) is unchanged.]`

**The founder: *"I want the size to be small."*** This document finds where the bytes are and ranks what can
be done about them.

## Where AGC stands

| Chain | Fully shielded transaction | Ratio to AGC |
|---|---|---|
| **Monero** — 2-in/2-out, CLSAG + Bulletproofs+ | **~1.9 KB** | AGC is ~8× |
| **Zcash Sapling** | **2,756 B** | AGC is ~5.4× |
| **Zcash Orchard** — 2 actions | **9,160 B** | AGC is ~1.6× |
| **AGC** — `design.md` §9 | **~15 KB** | — |

⚠️ **Monero is not a fair target.** Its 1.9 KB proves a ring signature and a range proof. It does not
prove demurrage arithmetic, a city bound, or conservation against a public `k`. **AGC asks a SNARK to
do strictly more.** Orchard at ~9.2 KB — and ~8 KB once its 512-byte-per-output memo is removed, which
AGC already dropped under D-17 — is the realistic comparison class.

## 🔴 The finding: AGC is paying for a circuit 16,384× larger than the one it has

**An UltraHonk proof is 14,592 bytes — about 440 field elements — and it is
*constant regardless of circuit size*.** `[MEASURED — published]`

The reason is a compile-time constant: **`CONST_PROOF_SIZE_LOG_N = 28`**, which fixes the maximum
supported circuit at **2²⁸ gates**. As the Nethermind verifier audit puts it:

> *"The proof carries a fixed 28 slots regardless of circuit size and the transcript absorbs every
> one, but verification constrained only the `log_n` prefixes."*

Three surfaces are padded: **the sumcheck rounds, the unused Gemini fold commitments, and the padded
Gemini evaluations.** All three scale with `log_n` — the sumcheck has one round per halving of the
domain — and all three are padded out to 28.

**AGC's `pay` circuit is 8,979 gates. That is 2¹³·¹, so `log_n` = 14.**

⇒ **AGC uses 14 of the 28 slots and pays for all 28.** Half of the `log_n`-dependent portion of every
AGC proof, in every transaction, forever, is padding reserving capacity for a circuit **16,384× larger
than AGC's**.

📐 **The padding buys a property AGC does not need.** A constant-size proof means one verifier
implementation works for any circuit — which matters when you deploy a verifier contract on someone
else's chain. **AGC runs its own chain, verifies in-process (D-8), and has exactly one circuit, frozen
at genesis.** It never benefits from the constant size, and pays for it on every payment ever made.

⬜ **The saving must be measured, not derived.** The fixed parts of the proof — witness commitments,
final evaluations, the KZG opening — do not shrink. Only the `log_n`-dependent parts do. The saving is
therefore somewhere between zero and about half the proof, and **the only honest way to know is to
build the circuit and measure both configurations.**

## ⛔ The negative result that matters most

**Shrinking the circuit does not shrink the proof.** The proof is constant-size. Optimising AGC's
circuit from 8,979 gates down to 5,000 saves **nothing** in bytes.

This kills the most natural instinct, and it should be written into Story 2.4 so nobody spends a week
on it. Circuit size buys proving *time*, not transaction *size*.

## The levers, ranked

### 1. Stop paying for 2²⁸ — `[CANDIDATE, highest value per unit of risk]`

Build AGC's prover and verifier with a `CONST_PROOF_SIZE_LOG_N` matched to AGC's actual frozen circuit
instead of 28.

- **Gain:** unmeasured, bounded above by roughly half the proof. Must be measured.
- **Changes no design decision.** No new roles, no new trust, no change to who proves or who verifies.
- ⚠️ **Cost: AGC's prover diverges from upstream Barretenberg.** AGC already pins `bb` and
  `barretenberg-rs` by sha256 (H-4) and already requires its own circuit audit (I-9), so this is an
  increase in audit surface rather than a new kind of obligation.
- ⛔ **Heiko's caution, and it governs:** the constant is absorbed into the Fiat–Shamir transcript.
  Changing it changes the transcript. **This must be done as a supported configuration of the proving
  system, never as a patched constant**, or soundness is at risk in a way tests will not show.
  **This is the question to put to the Barretenberg maintainers before writing any code.**

### 2. One proof per block instead of one per transaction — `[CANDIDATE, largest gain, changes the design]`

Recursive aggregation: an aggregator folds many payment proofs into one, and the block carries the
aggregate. Block size stops scaling with the number of proofs — which is the only lever that actually
answers **NFR2 at a billion wallets**, where the wall is 695 MB blocks, not 15 KB transactions.

- ⚠️ **Cost measured and recorded in AGC's own notes: ~84 CPU-s per folded proof.** At 381 payments/s
  that is impossible. Modern folding schemes (Nova, Protostar, ProtoGalaxy) are far cheaper and
  **unmeasured for this purpose** — that is the research, and it is real research.
- 🔴 **It changes the design, not just the size.** D-8 says *every node verifies every proof*.
  Aggregation means nodes verify **the aggregate**, and someone must do the folding — a new role that
  did not exist in AGC's architecture, with its own liveness and censorship questions.
  **This is the founder's decision, not an optimisation.**

### 3. Trim the non-proof bytes — `[MEASURED — not worth it]`

Public inputs, nullifier, commitments, and the D-17 ciphertexts come to a few hundred bytes of the
~15 KB. **Under 3%.** D-17 already took the biggest single win here by dropping Zcash's 512-byte memo.
Nothing further is worth the effort.

### 4. A different proving system — `[CANDIDATE, weak]`

- **UltraPlonk:** smaller proofs, but **deprecated in Barretenberg from `bbup` v0.87.0.** Building
  AGC's genesis on a deprecated backend is a poor trade for bytes.
- **Groth16:** 256-byte proofs — and ⛔ **foreclosed by Q-C5**: a compromised per-circuit trusted setup
  mints undetectably under private amounts. Wrapping an UltraHonk proof in a Groth16 outer proof does
  not escape this: forging the wrapper forges validity just as well.
- **Halo2 (Orchard's):** no trusted setup, but Orchard's own fully shielded transaction is 9,160 bytes.
  Not obviously a win once AGC's extra constraints are added.

## Recommendation

**Pursue lever 1 now and lever 2 as a decision, and do both before Story 2.4 builds the circuit.**

⛔ **The timing is the point.** **H-4: any circuit changed after the audit begins is audited again.**
Discovering in Epic 6 that 15 KB does not fit means changing the proving system after Epic 7's 39
points of audit have started. The transaction-size budget belongs where the phone-proving budget
already is — **fixed before the measurement, not after it.**

## What is still needed

- [ ] **Measure**, not derive: build AGC's circuit and compare proof size at `log_n` = 28 against a
      configuration matched to the real circuit.
- [ ] **Ask the Barretenberg maintainers** whether a reduced `CONST_PROOF_SIZE_LOG_N` is a supported
      configuration and what it does to the transcript. ⛔ Do not patch the constant and hope.
- [ ] **Heiko's soundness review** of any change to the proving-system configuration.
- [ ] **the founder's decision on aggregation** — it is a change to who verifies what, and D-8 is his.
- [ ] A stated **transaction-size budget**, recorded before the circuit is built.

## Sources

- [UltraHonk proof size: 14,592 bytes, ~440 field elements, constant; `CONST_PROOF_SIZE_LOG_N = 28`](https://docs.rs/stellar-zk-ultrahonk/latest/stellar_zk_ultrahonk/)
- [Nethermind UltraHonk verifier audit — the 28 fixed slots, the three padded surfaces, `log_n` prefixes](https://github.com/NethermindEth/rs-soroban-ultrahonk/pull/41)
- [Barretenberg — UltraHonk, sumcheck in place of the grand product; UltraPlonk deprecated from bbup v0.87.0](https://barretenberg.aztec.network/docs/)
- [Monero: ~1.9 KB for 2-in/2-out under CLSAG](https://www.getmonero.org/resources/moneropedia/clsag.html)
- [Bulletproofs+ in Monero](https://www.getmonero.org/2020/12/24/Bulletproofs+-in-Monero.html)
- [Zcash: Orchard 2-action 9,160 B; Sapling 2,756 B](https://github.com/zcash/zcash/issues/4946)
- [ZIP 224 — Orchard Shielded Protocol](https://zips.z.cash/zip-0224)
- [Aztec — rollup-of-rollups recursive aggregation](https://aztec.network/blog/aztecs-zk-zk-rollup-looking-behind-the-cryptocurtain)
- [Groth16 256 B vs Plonk 928 B](https://arxiv.org/pdf/2502.07063)
