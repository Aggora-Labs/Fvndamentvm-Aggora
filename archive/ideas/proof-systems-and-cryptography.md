# Proof systems and cryptography: ideas not adopted

This file records the proof systems, encryption formats, hashes, signatures and circuit designs that AggoraCoin (AGC) tried or considered and did not adopt, with the figures that decided each case. The adopted design is described in the project's design document; nothing in it, or here, has been externally audited.

| ID | Idea | Status | Date | Reason in one line |
|---|---|---|---|---|
| CRY-1 | The Noir, UltraHonk and Barretenberg proof stack | Removed | 2026-11-06 | Payments of 6,920 B; PLONK gives 512 B proofs on the same trusted setup |
| CRY-2 | The Poseidon2 proof transcript | Superseded | 2026-09-24 | 14,656 B proof, padded for recursion that AGC never uses |
| CRY-3 | The Keccak proof transcript for UltraHonk | Superseded | 2026-11-06 | Cut the proof to 8,000 B, then ended with the UltraHonk stack |
| CRY-4 | Patching Barretenberg's fixed proof-size constant | Not adopted | 2026-09-24 | A private fork of the prover was not needed once Keccak was chosen |
| CRY-5 | Compressed points and an omitted pairing object for UltraHonk proofs | Superseded | 2026-11-06 | Reached 6,528 B on the wire; the codec ended with the stack |
| CRY-6 | UltraPlonk as a small-proof fallback | Rejected | 2026-11-06 | 2,144 B proof, but removed from the maintained toolchain |
| CRY-7 | An IPA or STARK proof with no trusted setup | Rejected | 2026-09-24 | 15,360 B and about 12 times slower to verify, or larger still |
| CRY-8 | Groth16 | Rejected | 2026-11-06 | Smallest proof, but needs a trusted ceremony for every circuit |
| CRY-9 | Recursive aggregation: one proof per block | Rejected | 2026-09-24 | About 29,400 cores at 350 transactions a second, with no bandwidth saved in relay |
| CRY-10 | A batcher that re-proves everyone's payments | Not adopted | 2026-09-18 | Cheap to run, but the batcher sees every payment |
| CRY-11 | Folding schemes (Nova, HyperNova, ProtoGalaxy, Chonk) | Rejected | 2026-09-24 | The party that folds holds the payments' private data |
| CRY-12 | Proof variants without zero knowledge | Rejected | 2026-09-24 | Smaller, but may leak private inputs |
| CRY-13 | halo2-KZG, fflonk, and a Noir-to-gnark route | Not adopted | 2026-11-06 | Unmeasured, larger, or without a maintained tool |
| CRY-14 | Byte trims to keep UltraHonk | Not adopted | 2026-11-06 | An estimated 21% saving, made moot by PLONK |
| CRY-15 | BLS12-381 in place of BN254 | Not adopted | 2026-11-13 | More security margin, but larger points; not measured |
| CRY-16 | Calling the Go verifier, or a third-party Rust verifier, from the node | Not adopted | 2026-11-06 | No Go in consensus code; the existing Rust crate failed on current proofs |
| CRY-17 | One combined circuit for all payments | Not adopted | 2026-11-06 | Would double proving time for every payment |
| CRY-18 | A proof-version byte in every payment | Not adopted | 2026-10-25 | A version byte does not solve the problem; the body list is the version |
| CRY-19 | Ending support for a sound proof version after a migration | Rejected | 2026-10-25 | Closing a pool confiscates the coins in it |
| CRY-20 | gnark's default blinding mode | Superseded | 2026-11-14 | Nine blinding scalars against eleven observable values |
| CRY-21 | Proving the note encryption inside the circuit | Rejected | 2026-09-22 | AES-128 costs about 42 times the whole payment circuit |
| CRY-22 | Folding ciphertext digests into the note commitments | Rejected | 2026-09-27 | Makes a note's identity depend on its encryption |
| CRY-23 | The first note-encryption format: AEAD tag, memo and a 32-byte tag field | Superseded | 2026-11-06 | 120 B an output, most of it not needed |
| CRY-24 | A fresh elliptic-curve key exchange in every payment | Superseded | 2026-12-05 | A future quantum computer could read every past payment |
| CRY-25 | A post-quantum ciphertext on every payment, or ML-KEM alone | Rejected | 2026-12-05 | About 768 B more for each payment; one young assumption |
| CRY-26 | A one-byte tag for the change output | Superseded | 2026-12-07 | Different tag widths show which output is the change |
| CRY-27 | A handshake trailer outside the proof, with seed-derived randomness | Superseded | 2026-12-07 | A relay could have altered an unbound trailer |
| CRY-28 | The claim that a view tag makes scanning 256 times cheaper | Retracted | 2026-09-27 | Measured saving was about 1% of CPU time |
| CRY-29 | An uncompressed ephemeral key | Rejected | 2026-09-27 | Saves about 11% of scan CPU for 32 B more an output |
| CRY-30 | X25519 for note encryption | Not adopted | 2026-09-27 | Faster outside a circuit, but not native to the proof field |
| CRY-31 | Oblivious message retrieval and fuzzy message detection | Rejected | 2026-09-22 | Too costly for one; the other tells a server too much |
| CRY-32 | ML-DSA and other signature choices for authority keys | Not adopted | 2026-12-05 | ML-DSA's public key would make the city table about 37 MB |
| CRY-33 | A hybrid key for each individual award | Deferred | 2026-12-05 | Short-lived keys; waits for a public quantum estimate |
| CRY-34 | A post-quantum proof for payments or migration | Deferred | 2026-12-05 | The smallest candidates measured 67 KB and about 324 KB |
| CRY-35 | A quantum emergency mode built before genesis | Deferred | 2026-12-07 | Rules written now; built only after genesis |
| CRY-36 | The claim that counterfeits minted by a break are detectable | Retracted | 2026-12-07 | Hidden amounts hide the forgery; only a crossing bounds it |
| CRY-37 | A switch that halts payments if the proof system breaks | Rejected | 2026-11-14 | One key could then stop every payment |
| CRY-38 | A nullifier that does not bind the note's blinding value | Superseded | 2026-12-07 | A revealed wallet key would have exposed past spends |
| CRY-39 | SHA-256 for the award checkpoint chain | Superseded | 2026-10-08 | It contradicted an earlier decision and added a primitive |
| CRY-40 | A note tree of depth 32 | Superseded | 2026-10-25 | Would fill in about 64 days at a billion wallets |
| CRY-41 | A ternary tree or a lookup argument for the demurrage table | Not adopted | 2026-12-07 | More hashing than the binary tree; the lookup needs a commitment |
| CRY-42 | Further trims of note fields | Not adopted | 2026-11-06 | Small savings against permanent hiding or reorganisation safety |
| CRY-43 | Monero era: a linear membership proof for the city tag | Removed | 2026-08-28 | 937 KB and 1.8 s for each output |
| CRY-44 | Monero era: the oblivious treasury deposit | Removed | 2026-08-28 | About 7.2 GB and hours of verification for each transaction |
| CRY-45 | Monero era: a logarithmic one-of-many proof | Superseded | 2026-08-28 | Shrinks the proof but leaves 480 KB of state updates |
| CRY-46 | Monero era: window-batched deposits with one generator per city | Superseded | 2026-08-28 | Nobody can open the batch total without a secret holder |
| CRY-47 | Monero era: the ring-based demurrage spend proof | Superseded | 2026-09-18 | Ended with the Monero base; its security proof was never settled |
| ARCH-13 | The integer decay loop proved in an arithmetic circuit | Rejected | 2026-08-28 | About 35% of capacity to remove an error of at most 12 nano-AGC |

## CRY-1: The Noir, UltraHonk and Barretenberg proof stack

**Status.** Removed. Chosen 2026-09-18 (D-8), replaced by ruling 2026-11-06 (D-233), and deleted from the code in November 2026.

**What it was.** The payment circuit was written in Noir and proved with UltraHonk (KZG over BN254, universal setup) through Barretenberg's `bb` tool.

**Why it was considered.** Proving was fast and light: about 0.33 s and 36 MB on a laptop, and 0.36 s on the fast cores of a mid-range phone (1.33 s on slow cores) with 22 MB of memory, all measured. It needed no circuit-specific ceremony.

**Why it was not adopted.** Transaction size is the project's first priority. The best on-wire payment was 6,920 B, of which 6,528 B was proof. PLONK on gnark gave a 512 B proof. The price was accepted: 1.9 s on fast phone cores and 11.6 s on slow ones, with 150 to 190 MB of memory (measured on a spike). The pinned Barretenberg build was also a pre-release version.

**What replaced it.** PLONK on gnark with KZG over BN254, on Aztec's existing Ignition setup, checked by a Rust verifier inside the node. It is unaudited.

**What would reopen it.** D-233 section 5 named the route back: if the Rust verifier or the attacks on it failed in a way that could not be fixed, return to `bb` with the byte trims of CRY-14. After genesis, any change of proof system is a hard fork that adds a new body list (D-222).

**Sources.** D-8, D-22, D-33, D-232, D-233 in `docs/decisions/decision-record.md`; `docs/design.md` section 3.3a; `archive/experiments/noir-cost/README.md`; `bench/plonk_spike/README.md`; `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`

## CRY-2: The Poseidon2 proof transcript

**Status.** Superseded, 2026-09-24.

**What it was.** UltraHonk's default mode derives the verifier's challenges with Poseidon2 and pads every proof to a fixed maximum circuit size.

**Why it was considered.** It was the toolchain's default, and it makes a proof cheap to verify inside another proof (recursion).

**Why it was not adopted.** The proof measured 14,656 B whatever the circuit size, a transaction of about 15.0 KB. Curve points were split into limbs only so another circuit could read them, and AGC verifies no proof inside a proof. Verification also took 25.5 to 27.6 ms against 13.5 ms for the Keccak transcript on the same loaded machine.

**What replaced it.** The Keccak transcript (CRY-3), and later PLONK (CRY-1). Poseidon2 itself remains the hash for notes, nullifiers and the tree.

**What would reopen it.** A design that verifies payment proofs inside a circuit. CRY-9 records why that is currently ruled out.

**Sources.** D-22 in `docs/decisions/decision-record.md`; `docs/research/spike-proof-size.md`; `archive/experiments/noir-proof-size/README.md`

## CRY-3: The Keccak proof transcript for UltraHonk

**Status.** Superseded. Adopted 2026-09-24 (D-22), ended 2026-11-06 (D-233).

**What it was.** The same UltraHonk proof system with Keccak deriving the challenges, the mode intended for on-chain verifiers.

**Why it was considered.** It cut the proof from 14,656 B to 8,000 B and roughly halved verification time, with no change to the setup, the pins or the circuit's own hash (measured).

**Why it was not adopted.** It was adopted and later overtaken. The proof now grew with the circuit, as `2,624 + 384 x ceil(log2 gates)` bytes, so every power of two in gate count mattered. Even after point compression and dropping an unused object (CRY-5) the payment stayed at 6,920 B, several times what PLONK or Groth16 offered.

**What replaced it.** PLONK on gnark (D-233). A PLONK proof is 512 B whatever the size of the circuit, which is why gate count no longer moves the transaction size.

**What would reopen it.** Only a return to UltraHonk, on the condition recorded in CRY-1.

**Sources.** D-22, D-33, D-233 in `docs/decisions/decision-record.md`; `docs/research/spike-proof-size.md`; `archive/experiments/noir-proof-size/README.md`

## CRY-4: Patching Barretenberg's fixed proof-size constant

**Status.** Not adopted, 2026-09-24.

**What it was.** Change `CONST_PROOF_SIZE_LOG_N` (28) in Barretenberg's source so that proofs were padded to AGC's real circuit size and not to 2^28 gates.

**Why it was considered.** It was the first lever listed in the transaction-size study, because most of the 14,656 B proof was padding.

**Why it was not adopted.** The constant enters the Fiat-Shamir transcript, so prover and verifier would both have had to be patched and maintained as a private fork of unaudited cryptographic code. The Keccak mode produced unpadded proofs with the upstream code unchanged.

**What replaced it.** The Keccak transcript (CRY-3), later PLONK (CRY-1).

**What would reopen it.** Nothing, while AGC does not use Barretenberg. The general lesson stands: prefer a supported mode to a patched prover.

**Sources.** D-22 in `docs/decisions/decision-record.md`; `docs/research/transaction-size.md`; `docs/research/spike-proof-size.md`

## CRY-5: Compressed points and an omitted pairing object for UltraHonk proofs

**Status.** Superseded. Adopted 2026-09-27 (D-33, closing D-23), ended 2026-11-06 (D-233).

**What it was.** A wire codec that sent the proof's 27 curve points as 32 B each and not 64 B, and left out a 256 B pairing-point object that is always zero when no circuit verifies another proof. The node restored both before verifying.

**Why it was considered.** It brought the payment under the 8,000 B budget without changing the proof system. Compression saved 864 B and the omitted object 256 B, for 0.34 to 0.45 ms of decoding (measured).

**Why it was not adopted.** It was adopted. It became obsolete when the UltraHonk proof was replaced. D-23's proposed ceiling of 2^15 gates had already been tightened to 2^14 by D-33.

**What replaced it.** A strict, fixed-length codec for the 512 B PLONK proof. Its rule that one statement must not admit several encodings of one proof was carried over in spirit.

**What would reopen it.** Only a return to UltraHonk (CRY-1).

**Sources.** D-23, D-33, D-233 in `docs/decisions/decision-record.md`; `archive/experiments/noir-proof-size/README.md`

## CRY-6: UltraPlonk as a small-proof fallback

**Status.** Rejected. Recorded as a fallback 2026-09-24 (D-22); closed by the choice of PLONK 2026-11-06 (D-233).

**What it was.** Prove the same Noir circuit with Barretenberg's older UltraPlonk prover, on the same universal setup.

**Why it was considered.** Its proof measured 2,144 B, a transaction of about 2,536 B, close to Monero's size. At the time it was the only such route that needed no circuit-specific ceremony.

**Why it was not adopted.** Upstream had removed it from Barretenberg, so using it meant pinning a compiler many releases old and carrying abandoned cryptographic code. It was also heavier to prove: 7.2 to 7.5 CPU-seconds and 150 MB, against 2.4 CPU-seconds and 30 MB for UltraHonk (measured). It scored lowest (51) in the final decision matrix, against 74.5 for PLONK.

**What replaced it.** PLONK on gnark, which is smaller and maintained.

**What would reopen it.** The record considered it only for want of a maintained universal-setup prover near 2 KB. PLONK on gnark meets that need, so no trigger remains.

**Sources.** D-22, D-232, D-233 in `docs/decisions/decision-record.md`; `docs/research/spike-proof-size.md`; `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`

## CRY-7: An IPA or STARK proof with no trusted setup

**Status.** Rejected. IPA 2026-09-24 (D-22); STARK-family proofs cut on size in the November 2026 survey.

**What it was.** Use a proof system that does not depend on a structured setup: Barretenberg's IPA-based mode, Halo2 as used by Zcash Orchard, or a STARK.

**Why it was considered.** A transparent system removes the assumption that at least one participant in the setup ceremony was honest.

**Why it was not adopted.** The IPA mode measured 15,360 B and 0.12 s to verify, against about 0.01 s for the KZG mode. At 381 transactions a second that is an estimated 46 verification cores per node, against about 4. It was also not established from the source that the mode is fully transparent. The survey lists a two-action Orchard proof at 9,160 B, and STARKs were cut on size.

**What replaced it.** KZG over BN254 on Aztec's Ignition setup, which had many independent participants. The setup assumption is stated in the crypto assumptions document.

**What would reopen it.** A transparent, zero-knowledge proof of well under 1 KB with millisecond verification.

**Sources.** D-22, D-233 in `docs/decisions/decision-record.md`; `docs/research/spike-proof-size.md`; `docs/security/crypto-assumptions.md`; `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`

## CRY-8: Groth16

**Status.** Rejected, 2026-11-06.

**What it was.** Prove payments with Groth16 on gnark. A variant wrapped an UltraHonk proof inside a Groth16 proof.

**Why it was considered.** It gave the smallest payment: a 128 B proof and a 520 B transaction, or 362 B with further trims. It proved in 0.38 s on fast phone cores and 2.0 s on slow ones, faster than PLONK (measured on a spike).

**Why it was not adopted.** Every circuit needs its own ceremony, and so does every later fix to a circuit, including one demanded by an audit. If a ceremony's secret leaks, its holder can mint coins that nobody can detect, because amounts are hidden. The founder's rule against a circuit-specific setup therefore closed it. Groth16 proofs can also be rerandomised by anyone, which was demonstrated in the spike and complicates transaction identity. The wrapper inherits the problem: forging the wrapper forges the payment. One internal AI-assisted review position favoured Groth16 and is recorded as a dissent.

**What replaced it.** PLONK on gnark: 512 B, a universal setup, and new keys without a ceremony.

**What would reopen it.** The founder lifting the rule against circuit-specific setups.

**Sources.** D-22, D-232, D-233 in `docs/decisions/decision-record.md`; `docs/design.md` section 3.3a; `bench/plonk_spike/README.md`; `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`

## CRY-9: Recursive aggregation: one proof per block

**Status.** Rejected, 2026-09-24.

**What it was.** A block producer verifies all payment proofs inside one circuit and publishes a single proof for the whole block.

**Why it was considered.** Proof bytes dominate a block. One proof per block would shrink the stored chain and the verification work of a syncing node.

**Why it was not adopted.** Verifying one UltraHonk proof inside another cost about 84 CPU-seconds (measured), so 350 payments a second would need about 29,400 cores (derived). Users would still send full proofs through the mempool, so relay bandwidth would not fall. It would also create a costly specialist role in block production.

**What replaced it.** Each payment carries its own proof and every node verifies it. Nodes may prune old proofs. Moving to PLONK cut the proof itself from 6,528 B to 512 B.

**What would reopen it.** A recursion cost several orders of magnitude lower. A later research note keeps the idea as research only, since it is the only route found that cuts total download at very large scale; it would need a decision by the founder.

**Sources.** D-22 item 5 in `docs/decisions/decision-record.md`; `archive/experiments/noir-cost/README.md`; `docs/research/transaction-constraint-future.md`

## CRY-10: A batcher that re-proves everyone's payments

**Status.** Not adopted, 2026-09-18.

**What it was.** Users hand their payment data to an operator, who proves many payments together and posts the result.

**Why it was considered.** It removes proving from phones and cuts bytes. The estimate was 0.42 CPU-seconds a payment, about 163 cores and 56,000 US dollars a year at 386 payments a second.

**Why it was not adopted.** The operator must hold the private data of every payment it proves, so it sees who pays whom and how much. D-8 requires that users prove their own spends and that no third party sees a payment. It is a privacy failure and not a cost problem.

**What replaced it.** The user's own device proves each payment.

**What would reopen it.** A method by which an operator can combine payments without receiving their private inputs, at a tolerable cost. CRY-9 and CRY-11 record the known candidates.

**Sources.** D-8 in `docs/decisions/decision-record.md`; `archive/experiments/noir-cost/README.md`; `docs/design.md`

## CRY-11: Folding schemes (Nova, HyperNova, ProtoGalaxy, Chonk)

**Status.** Rejected, 2026-09-24.

**What it was.** Combine many payment statements by folding, which is far cheaper than verifying full proofs inside a circuit, and prove the result once.

**Why it was considered.** It promised aggregation without the cost recorded in CRY-9.

**Why it was not adopted.** Whoever folds the payments holds their witnesses, which breaks the rule that no operator sees a payment. Chonk folds one user's own circuits and so does not merge payments between strangers. D-222 later corrected one part of the reasoning: a wallet that wraps its own proof does not break the rule, and that variant is excluded by cost alone.

**What replaced it.** One proof per payment, made by the payer.

**What would reopen it.** A folding scheme between mutually distrusting parties that reveals no witness, with measured costs on a phone.

**Sources.** D-22 item 5 and D-222 section 4 in `docs/decisions/decision-record.md`; `docs/research/spike-proof-size.md`

## CRY-12: Proof variants without zero knowledge

**Status.** Rejected, 2026-09-24.

**What it was.** Use Barretenberg's `-no-zk` proof modes.

**Why it was considered.** They were smaller than the matching zero-knowledge modes, between 7,072 B and 13,120 B across the variants measured.

**Why it was not adopted.** A proof that is not zero knowledge can reveal information about the witness, which here is the amount, the key and the note being spent. Hiding those is the purpose of the proof.

**What replaced it.** Zero-knowledge proving only. In the current prover this extends to the statistical option described in CRY-20.

**What would reopen it.** Nothing. A proof that leaks the witness does not meet the requirement at any size.

**Sources.** D-22 item 5 in `docs/decisions/decision-record.md`; `docs/research/spike-proof-size.md`; `archive/experiments/noir-proof-size/README.md`

## CRY-13: halo2-KZG, fflonk, and a Noir-to-gnark route

**Status.** Not adopted, 2026-11-06.

**What it was.** Three other ways to a small universal-setup proof: halo2 with a KZG commitment, the fflonk variant of PLONK, and compiling the existing Noir circuit to gnark.

**Why it was considered.** Each might have kept a universal setup with fewer bytes, faster proving, or less rewriting.

**Why it was not adopted.** fflonk came to about 608 B on paper, larger than PLONK's 512 B, and is slower to prove. halo2-KZG was judged the only plausible middle path, but published byte counts conflicted and it was never measured. For Noir to gnark, one search found no maintained backend, so the circuit was rewritten in Go.

**What replaced it.** PLONK on gnark, with the circuit written for it.

**What would reopen it.** halo2-KZG: another spike on the real circuit, which the study rated as moderate effort. fflonk: nothing on record. After genesis, any of them would arrive as a new body list by hard fork (D-222).

**Sources.** `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`; D-233 in `docs/decisions/decision-record.md`

## CRY-14: Byte trims to keep UltraHonk

**Status.** Not adopted, 2026-11-06.

**What it was.** Leave out UltraHonk proof elements that the verifier already knows or can compute: 256 B of zero evaluations, 416 B of values at a fixed point, and 640 B of evaluations of fixed polynomials.

**Why it was considered.** Together they would have reduced the payment to about 5,450 B while keeping fast proving. In the weighted comparison this option scored 64.5, against 74.5 for PLONK and 74 for Groth16.

**Why it was not adopted.** PLONK gave a payment several times smaller without a custom verifier transformation. The largest trim was also only partly confirmed: 2 of its 20 values had been checked.

**What replaced it.** PLONK on gnark (CRY-1).

**What would reopen it.** It is the named fallback if the PLONK migration had failed (D-233 section 5). Each trim would need its own soundness review.

**Sources.** D-232, D-233 in `docs/decisions/decision-record.md`; `docs/design.md` section 3.3a; `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`

## CRY-15: BLS12-381 in place of BN254

**Status.** Not adopted. The BN254 ceiling was accepted on the record 2026-11-13 (D-804).

**What it was.** Build the proof system on BLS12-381, a pairing curve with a higher estimated security level.

**Why it was considered.** BN254 is estimated at about 100 bits, and D-804 states that this is the ceiling on the soundness of the whole system.

**Why it was not adopted.** Curve points grow from 32 B to 48 B, which works against the first priority of small transactions. The alternative was not measured. The Ignition setup and the Grumpkin note-encryption curve are both tied to BN254. D-804 accepts the ceiling, noting that it bounds counterfeiting and not the privacy of past payments, and that a later proof system can raise it.

**What replaced it.** BN254 with KZG.

**What would reopen it.** A material fall in the estimated security of BN254. A move to another curve needs a new note pool and a crossing that shows migrated amounts (D-222 section 3).

**Sources.** D-222, D-804 in `docs/decisions/decision-record.md`; `docs/security/crypto-assumptions.md`; `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`

## CRY-16: Calling the Go verifier, or a third-party Rust verifier, from the node

**Status.** Not adopted, 2026-11-06.

**What it was.** Verify payments either by linking gnark's own Go verifier into the Rust node or by using the published `sp1-verifier` crate.

**Why it was considered.** Both would have avoided writing a cryptographic verifier.

**Why it was not adopted.** A condition of D-233 is a Rust verifier in process, with no Go in the consensus build. The published crate (version 4.2.1) did not accept current gnark output: it panicked on the PLONK key and returned an invalid-data error for Groth16 (tested in the spike).

**What replaced it.** The project's own Rust verifier, `plonk-verifier/`, with a strict fixed-length codec, mutation tests and a differential test against gnark's verifier. It is unaudited.

**What would reopen it.** An independently maintained and reviewed Rust verifier for the exact gnark version in use. It could serve as a second implementation to compare against.

**Sources.** D-232, D-233 section 3 in `docs/decisions/decision-record.md`; `bench/plonk_spike/README.md`; `docs/design.md` section 3.3a

## CRY-17: One combined circuit for all payments

**Status.** Not adopted, 2026-11-06.

**What it was.** Use a single two-input, two-output circuit for every payment, padding with an empty input when one note is enough. A separate merge-only circuit (two inputs, one output) was also priced.

**Why it was considered.** One circuit means one key and one transaction shape, and it lets a wallet pay from two small notes or merge them.

**Why it was not adopted.** Most payments need one note. With PLONK the combined circuit took 27.3 s on slow phone cores against 13.9 s for one input (measured with compressed keys). Under the earlier Noir stack both variants crossed the next power of two (10,736 and 10,242 gates against 7,310) and proving on one thread took 1.42 times as long.

**What replaced it.** A separate two-input circuit with its own key, used only when one note cannot cover the payment, with no padding. The number of inputs is therefore visible; see PRI-17 in [privacy-and-anonymity.md](privacy-and-anonymity.md).

**What would reopen it.** Proving becoming cheap enough on low-end phones that doubling it does not matter.

**Sources.** D-234 section 3 in `docs/decisions/decision-record.md`; `bench/note_merge_pricing/README.md`; `bench/plonk_spike/README.md`

## CRY-18: A proof-version byte in every payment

**Status.** Not adopted, 2026-10-25.

**What it was.** Reserve a byte at genesis that names the proof system of each payment, so that a node could accept two systems during a migration.

**Why it was considered.** The founder wanted to keep the option of a smaller proof after genesis, and a missing version field seemed to make any change a flag day.

**Why it was not adopted.** Internal AI-assisted review found the premise wrong. Payments are fixed-size chunks with no length prefix, so a proof of a different length cannot sit in the same list with or without a byte. A hard fork can add a new list without moving existing commitments. Two related ideas were refused: letting old nodes accept an unknown version unverified, which would allow undetectable minting, and letting a signer supply a verification key.

**What replaced it.** The hook of D-222, at zero bytes: a new proof system is a new body list with a compiled-in key, added by hard fork. First-byte values 0x31 to 0xFF, which no valid payment can have, are reserved and always refused.

**What would reopen it.** Nothing recorded. The hook is meant to make the byte unnecessary.

**Sources.** D-221, D-222 in `docs/decisions/decision-record.md`; Q-C39 in `docs/decisions/open-questions.md`; `docs/design.md` section 10 (I-11, I-12)

## CRY-19: Ending support for a sound proof version after a migration

**Status.** Rejected, 2026-10-25.

**What it was.** Give each proof system an end date, after which payments using it are refused.

**Why it was considered.** Retiring old verifiers would reduce code and attack surface, and was first proposed as part of the version hook.

**Why it was not adopted.** A holder who did not move coins in time would lose them. The reviewer who proposed the rule withdrew it, and D-222 records the opposite obligation: a sound version is never sunset and a pool is never closed.

**What replaced it.** Permanent support for every sound version. A version found unsound is a different case, handled by freezing the old tree and letting holders cross to a new pool under a cap on total value, as the soundness-break playbook describes.

**What would reopen it.** Nothing for a sound version.

**Sources.** D-222 section 4, D-818 in `docs/decisions/decision-record.md`; `docs/security/soundness-break-playbook.md`

## CRY-20: gnark's default blinding mode

**Status.** Superseded, 2026-11-14.

**What it was.** Run gnark's PLONK prover with its default options.

**Why it was considered.** It is the library's default and was what the first version of the prover used.

**Why it was not adopted.** An internal count found that the default draws 9 random blinding scalars while a proof exposes 11 witness-dependent values, and leaves the quotient parts unblinded. The statistical option draws two more, giving 11 against 11. It costs 0.8% more CPU time for one input and 0.3% for two (measured) and changes no proof byte. The count is a necessary condition and not a proof of zero knowledge.

**What replaced it.** `backend.WithStatisticalZeroKnowledge()` in the shipped prover, with a guard that stops if the system's random source fails.

**What would reopen it.** Nothing. Any circuit change that opens one more value of a blinded polynomial must redo the count.

**Sources.** D-819 in `docs/decisions/decision-record.md`; `docs/security/zk-and-encryption-arguments.md` Part A

## CRY-21: Proving the note encryption inside the circuit

**Status.** Rejected (D-17; the ciphers were counted for Story 1.6's format choice).

**What it was.** Have the proof show that the ciphertext sent to the recipient really decrypts to the note that was created.

**Why it was considered.** Without it, a sender can commit to one amount and encrypt another.

**Why it was not adopted.** AES-128 was put at about 380,000 constraints against a test circuit of 8,979 gates. Ciphers designed for proofs, such as GMiMC or Hydra, at 4,000 to 6,000, would still have nearly doubled it. The missing check allows griefing and not theft: the recipient recomputes the commitment, sees the mismatch and cannot spend the note, and the sender has burned their own money. The founder accepted this, as Zcash does.

**What replaced it.** The circuit binds a hash of the ciphertext, so nobody can alter it after proving.

**What would reopen it.** A new circuit and verification key with room for a cheap cipher, or evidence that this griefing causes real harm.

**Sources.** D-17, D-33 item 7 in `docs/decisions/decision-record.md`; `docs/note-encryption.md`

## CRY-22: Folding ciphertext digests into the note commitments

**Status.** Rejected, 2026-09-27.

**What it was.** Drop the two public ciphertext digests and mix them into the output commitments.

**Why it was considered.** It would have removed two of the circuit's twelve public inputs.

**Why it was not adopted.** A note's commitment would then depend on how it was encrypted, which D-17 keeps separate. The digests are hashes of bytes already on the chain, so publishing them reveals nothing new, and nodes recompute them.

**What replaced it.** Public digests, one per output. Since the pair-key format they also bind the handshake flag and trailer.

**What would reopen it.** D-907 keeps a related form in reserve: one public hash over all the encryption bytes, saving an estimated 4,000 constraints a transaction, to be used only if a circuit exceeds its size limit. It does not touch the commitment.

**Sources.** D-17, D-33 item 5, D-907 items 3 and 4 in `docs/decisions/decision-record.md`

## CRY-23: The first note-encryption format: AEAD tag, memo and a 32-byte tag field

**Status.** Superseded. Chosen 2026-09-22 (D-17), measured 2026-09-27 (D-32), trimmed 2026-11-06 (D-234).

**What it was.** Zcash-style encryption on the Grumpkin curve: a 32 B ephemeral key, a 40 B plaintext with a 16 B Poly1305 tag, and a 32 B tag field of which one byte was used. Zcash's 512 B memo had been dropped at the start.

**Why it was considered.** It followed a studied design and a maintained library. The wide tag field was reserved so that tag-based lookup could be added later without a fork.

**Why it was not adopted.** It cost 120 B an output, 152 B with the commitment (measured). The authentication tag repeats a check the recipient already makes against the note commitment. The two outputs can share one ephemeral key. The reserved bytes were a standing cost for an unbuilt feature.

**What replaced it.** The 778 B layout: one ephemeral key per transaction, no authentication tag, a 40 B ciphertext and a 1 B tag for each output. That was replaced in turn by the pair-key format (CRY-24).

**What would reopen it.** A new use for a memo or for longer tags would need a new body list by hard fork.

**Sources.** D-17, D-32, D-234 section 1 in `docs/decisions/decision-record.md`; `docs/note-encryption.md`; `bench/note_encryption/README.md`

## CRY-24: A fresh elliptic-curve key exchange in every payment

**Status.** Superseded. The quantum exposure was accepted 2026-11-13 (D-804), reversed 2026-12-05 (D-848), and replaced in the code 2026-12-09.

**What it was.** Each payment carried a Grumpkin ephemeral key and derived the note keys from it, in the 778 B format of D-234.

**Why it was considered.** It is simple and stateless: an address works for any number of payers and a wallet needs no memory of earlier payments. D-804 accepted that a later break of the curve would reveal the recipient and amount of past payments to a known address, because post-quantum protection on every payment would double its size.

**Why it was not adopted.** D-847 found a cheaper shape. The post-quantum exchange happens once per payer and payee, and later payments use symmetric keys. No upgrade can repair published history, so the change was worth making before genesis.

**What replaced it.** The pair-key format: 751 B for a repeat one-input payment and 1,551 B for a first payment, which carries an 800 B hybrid handshake (ML-KEM-512 and Grumpkin). Coinbase, Foundation and release notes have public openings and are not covered.

**What would reopen it.** Nothing recorded for the old format.

**Sources.** D-804, D-847, D-848, D-904 in `docs/decisions/decision-record.md`; `docs/security/crypto-assumptions.md` section 3

## CRY-25: A post-quantum ciphertext on every payment, or ML-KEM alone

**Status.** Rejected, 2026-12-05.

**What it was.** Protect each payment with its own ML-KEM-512 ciphertext, or use ML-KEM without an elliptic-curve exchange beside it.

**Why it was considered.** It gives post-quantum secrecy without any state shared between payer and payee.

**Why it was not adopted.** A 768 B ciphertext roughly doubles the payment, against the first priority. ML-KEM alone would rest everything on structured lattices; the reviews required a hybrid, so that the exchange holds if either part holds. The cost of the chosen design is recorded too: a merchant whose customers each pay once sees almost every payment at the first-payment size of about 1.55 KB.

**What replaced it.** One hybrid handshake per pair, then symmetric keys (CRY-24).

**What would reopen it.** A post-quantum key exchange with ciphertexts of a few tens of bytes.

**Sources.** D-804 item 3, D-845, D-847, D-848 in `docs/decisions/decision-record.md`; `docs/security/quantum-playbook.md`

## CRY-26: A one-byte tag for the change output

**Status.** Superseded. Ruled 2026-12-07 (D-901 item 4) and replaced the same week (D-904 item 4, confirmed by D-907).

**What it was.** Give the recipient's output a 4 B tag and the wallet's own change output a 1 B tag.

**Why it was considered.** The wallet can recognise its change cheaply at any width, so 3 bytes looked free to save.

**Why it was not adopted.** The width is public and fixed by position, so it would label the change output, which D-837 had just decided to stop doing. Using 1 B for both fails on scanning cost: a merchant with 10,000 payers would see every output on the chain match about 39 of them.

**What replaced it.** Both tags are 4 B.

**What would reopen it.** Nothing recorded.

**Sources.** D-837 item 2, D-848 item 2, D-901, D-904, D-907 item 1 in `docs/decisions/decision-record.md`

## CRY-27: A handshake trailer outside the proof, with seed-derived randomness

**Status.** Superseded (D-901 items 1 to 3), before any code used it.

**What it was.** In the first design of the pair-key format (D-847, D-848), the 800 B handshake was covered by the transaction id but not by the proof, and both sides' handshake secrets came from the wallet seed.

**Why it was considered.** It kept the circuit smaller, and deriving everything from the seed made recovery simple.

**Why it was not adopted.** If the proof does not bind the trailer, someone relaying the payment could replace it while the proof still verified, and the payee would lose the coins. For the randomness, D-901 ruled that the encapsulation value be fresh for each handshake.

**What replaced it.** The recipient output's digest always absorbs a hash of the flag and trailer, and the trailer sits before the proof. Encapsulation uses fresh operating-system randomness; long-term secrets still derive from the seed under separate labels. A restored wallet makes new handshakes.

**What would reopen it.** Nothing. An alternative binding, one public hash of all bytes outside the proof, was judged sound too and is held in reserve (CRY-22).

**Sources.** D-847, D-848, D-901, D-907 item 4 in `docs/decisions/decision-record.md`

## CRY-28: The claim that a view tag makes scanning 256 times cheaper

**Status.** Retracted, 2026-09-27.

**What it was.** D-17 stated that a one-byte view tag would cut a phone's daily scan at a billion wallets from about 3.7 hours and 7.6 GB to about 2 minutes and 96 MB.

**Why it was considered.** Monero uses a view tag, and it was expected to discard 255 of 256 outputs before any elliptic-curve work.

**Why it was not adopted.** The tag is a hash of the shared secret, so it exists only after the expensive key exchange. Measurement gave 126.7 to 185 microseconds an output and a CPU saving of about 1%. At a billion wallets a full scan would take 2.3 to 3.4 core-hours and 2.21 GB a day (derived). What the tag did save was download, 33 B an output against 88 B, and that ended when wallets began fetching whole blocks for privacy (PRI-20).

**What replaced it.** The corrected figures in D-32. In the current format, tags derived from a pair key are compared without a key exchange for repeat payments.

**What would reopen it.** Nothing; it is a measurement.

**Sources.** D-17, D-32 in `docs/decisions/decision-record.md`; `bench/note_encryption/README.md`; `docs/note-encryption.md`

## CRY-29: An uncompressed ephemeral key

**Status.** Rejected, 2026-09-27.

**What it was.** Send both coordinates of the ephemeral key so that a scanning wallet need not compute a square root.

**Why it was considered.** The square root takes about 14 microseconds, about 11% of the cost of scanning one output (measured).

**Why it was not adopted.** It adds 64 B to every transaction on every node for good, and nearly doubles what a scanning wallet downloaded (33 B to 65 B an output, derived). A compressed point is on the curve by construction, whereas an uncompressed one needs an explicit check in every wallet, and a wallet that forgets it is exposed to invalid-curve attacks.

**What replaced it.** The compressed key. Software improvements that cost no bytes, such as batch inversion, stay open to wallets.

**What would reopen it.** Nothing on record. In the current format only a first payment carries a curve point.

**Sources.** D-33 item 7 in `docs/decisions/decision-record.md`; `docs/note-encryption.md`

## CRY-30: X25519 for note encryption

**Status.** Not adopted, 2026-09-27.

**What it was.** Use X25519, the common Diffie-Hellman curve, in place of Grumpkin.

**Why it was considered.** It was 2.7 times faster in the benchmark, 47.5 against 128.7 microseconds an output. The record notes that the comparison is not like for like.

**Why it was not adopted.** Grumpkin's coordinates lie in the scalar field of BN254, so a circuit can work with its points natively, and D-17 chose it for that. The benchmark recorded the speed difference and left the choice as it was. D-33 later stated that no in-circuit use of the key exchange is intended, so the native property is currently an option and not a need.

**What replaced it.** Grumpkin, now used only in the hybrid handshake of a first payment.

**What would reopen it.** The record gives no trigger. The speed argument weakened when repeat payments stopped using a key exchange.

**Sources.** D-17, D-32, D-33 item 7 in `docs/decisions/decision-record.md`; `bench/note_encryption/README.md`

## CRY-31: Oblivious message retrieval and fuzzy message detection

**Status.** Rejected (D-17).

**What it was.** Let a server find a wallet's incoming notes. Oblivious message retrieval does it without the server learning which notes; fuzzy message detection returns the right notes mixed with false matches.

**Why it was considered.** Scanning every output is heavy for phones at large scale.

**Why it was not adopted.** Oblivious retrieval needs a 956 B clue in every transaction, more than a whole payment today and about 31 GB a day at the design's block size, and about 6.4 server-hours a day for each recipient (derived from published figures). Fuzzy detection gives the server a set that contains the wallet's notes, which failed the requirement that privacy be preserved.

**What replaced it.** The wallet scans the chain itself, or uses a node its owner runs.

**What would reopen it.** Oblivious retrieval with clues of a few bytes and server work practical for millions of recipients.

**Sources.** D-17 in `docs/decisions/decision-record.md`; `docs/note-encryption.md`

## CRY-32: ML-DSA and other signature choices for authority keys

**Status.** Not adopted, 2026-12-05.

**What it was.** When the city, Foundation and founder checkpoint keys were made post-quantum, the alternatives were ML-DSA-44, SLH-DSA-SHA2-128f, SLH-DSA with no classical signature beside it, or staying with Ed25519.

**Why it was considered.** ML-DSA-44 has a much smaller signature (2,420 B against 7,856 B). The 128f variant signs faster. A single scheme is simpler.

**Why it was not adopted.** ML-DSA-44's 1,312 B key, multiplied by 28,414 cities, gives a table of about 37 MB, and it adds a structured-lattice assumption. Authority signatures are rare, so their size matters less. The 128f signature is 17,088 B, and an offline signer does not need speed. SLH-DSA alone would depend on young implementations. Ed25519 alone falls to a large quantum computer, and changing these keys after genesis needs a hard fork.

**What replaced it.** A hybrid: Ed25519 and SLH-DSA-SHA2-128s, both required, with a 64 B key and a 7,920 B signature. Verification measured 572 to 613 microseconds. This does not make AGC quantum-safe.

**What would reopen it.** Nothing recorded for the authority keys.

**Sources.** D-844 in `docs/decisions/decision-record.md`; `bench/hybrid-verify/README.md`; `docs/authority-keys.md`

## CRY-33: A hybrid key for each individual award

**Status.** Deferred, 2026-12-05.

**What it was.** Extend the hybrid signature to the one-time key by which a worker claims a city's award.

**Why it was considered.** It is the one authority-side signature on the payout path that stays Ed25519 only.

**Why it was not adopted.** D-844 left it, and every user key, out of scope and tracks it as DW-1562. A user's coins are owned through a hash and not through an elliptic-curve key, so user keys are a different case. One internal review position dissented and favoured including the award key.

**What replaced it.** An Ed25519 award key.

**What would reopen it.** The recorded trigger: a credible public estimate that a machine able to break a 256-bit curve key in under one hour exists or is within two years; or any other change to the award format before genesis.

**Sources.** D-844 in `docs/decisions/decision-record.md`; `docs/security/quantum-playbook.md`; DW-1562 in `docs/decisions/ledger.md`

## CRY-34: A post-quantum proof for payments or migration

**Status.** Deferred, 2026-12-05.

**What it was.** Replace or back up the elliptic-curve proof with a hash-based one. Two prototypes proved ownership of a note only, with no amount, city or demurrage.

**Why it was considered.** PLONK over BN254 would fall to a large quantum computer, and a forged proof mints coins nobody can see.

**Why it was not adopted.** Measured on a laptop, a zero-knowledge STARK over a small field gave a proof of about 324 KB, proving in 7.33 s on 12 threads with 3.18 GiB of memory. A STARK native to the BN254 field gave 66,923 to 67,754 B in well under a second, but it is not zero knowledge: it publishes the note and its key. Neither fits a block at the minimum size limit, and neither is near a payment of under 1 KB.

**What replaced it.** PLONK, a break playbook, and the hook of D-222, by which a later system can be added in a new body list.

**What would reopen it.** A small, private, post-quantum proof. The fork that adds one must also raise the block limit for it (D-849 item 3).

**Sources.** D-845, D-847, D-849 in `docs/decisions/decision-record.md`; `bench/pq-migration-proof/RESULTS.md`; `docs/security/quantum-playbook.md`

## CRY-35: A quantum emergency mode built before genesis

**Status.** Deferred, 2026-12-07.

**What it was.** A dormant way to spend without any elliptic-curve proof. The wallet first registers a commitment, waits, then reveals its notes, and nodes recompute everything from hashes. A hard fork would switch it on.

**Why it was considered.** It lets holders move coins after a break of BN254 with 200 to 300 B a wallet (estimated), where a post-quantum proof takes tens of kilobytes.

**Why it was not adopted.** The first design (D-847, D-848) was to be built before genesis. Review then found its rules needed repair, and D-849 showed that genesis needs no reserved byte, list or constant for it. The founder accepted that order in D-900, with its cost: if a break came first, coins could not move until the mode was built. Dropping the idea was rejected unanimously. Spends in this mode have no privacy.

**What replaced it.** A written specification with its known limits.

**What would reopen it.** It is due after genesis. Activation follows the triggers in the playbook.

**Sources.** D-847, D-848, D-849 item 1, D-900 item 1 in `docs/decisions/decision-record.md`; `docs/security/quantum-emergency-mode.md`

## CRY-36: The claim that counterfeits minted by a break are detectable

**Status.** Retracted, 2026-12-07.

**What it was.** D-848 stated that whatever a quantum attacker minted before the emergency mode came on would be detectable.

**Why it was considered.** Issuance and demurrage are public, so the supply that should exist can be computed. If migrated coins exceeded it, counterfeits would be proved to exist.

**Why it was not adopted.** The statement was too strong and D-849 withdrew it. A forged payment changes no public number in normal operation. An excess can appear only when notes cross to a new pool with their amounts shown, and even then it does not say which coins are false. D-818 had already recorded this limit for any break of soundness, and the founder accepted it.

**What replaced it.** The wording of D-818: a counterfeit is not detected in normal operation and is bounded only at a crossing, by a cap on total value.

**What would reopen it.** Nothing while amounts are hidden.

**Sources.** D-818, D-848 item 4, D-849 item 1 in `docs/decisions/decision-record.md`; `docs/security/soundness-break-playbook.md`; `docs/design.md` section 4.7

## CRY-37: A switch that halts payments if the proof system breaks

**Status.** Rejected, 2026-11-14.

**What it was.** Give a key holder an on-chain message that makes nodes stop accepting BN254 payment proofs at once.

**Why it was considered.** A software release takes time to spread, and an attacker who can forge proofs can mint until nodes upgrade.

**Why it was not adopted.** The playbook considered and closed it: whoever held or stole that key could stop all payments, which is a power the design gives to nobody. A halt would also repair nothing: forged notes would remain and a release would still be needed. D-818 concluded that genesis needs to carry nothing more than the hook of D-222.

**What replaced it.** A hard-fork release that freezes the old note tree at a stated height and opens a new pool, following the playbook.

**What would reopen it.** The record gives no trigger.

**Sources.** D-818 in `docs/decisions/decision-record.md`; `docs/security/soundness-break-playbook.md` section 10

## CRY-38: A nullifier that does not bind the note's blinding value

**Status.** Superseded, 2026-12-07.

**What it was.** The nullifier, the value that marks a note as spent, was `Poseidon2(tag, sk, commitment)`. An older variant would have used the note's position in the tree.

**Why it was considered.** It is the simplest function that is unique for each note and computable only by the owner.

**Why it was not adopted.** If a wallet's secret key is ever revealed, as the emergency mode requires, anyone could compute the nullifier of every commitment on the chain and find that wallet's past spends. Adding the note's blinding value `r` closes this for most notes at no byte cost. The position-based variant had been refused earlier (D-53), because duplicate notes would become separately spendable.

**What replaced it.** `Poseidon2(tag, sk, commitment, r)`, with `r` tied to the opening of the commitment. It does not hide a spend from the person who paid the note, nor protect notes whose openings are public.

**What would reopen it.** Nothing. The function is part of invariant I-11 and is meant never to change.

**Sources.** D-53 section 2, D-849 item 2, D-900 item 2 in `docs/decisions/decision-record.md`; `circuits/plonk/REGISTRY.md`

## CRY-39: SHA-256 for the award checkpoint chain

**Status.** Superseded, 2026-10-08.

**What it was.** The hash chain that releases a city award in stages was first implemented with SHA-256.

**Why it was considered.** SHA-256 was already used for the digest that a city signs, so it seemed the consistent choice.

**Why it was not adopted.** D-52 had already chosen Poseidon2 for this chain, because the node computes Poseidon2 for the note tree and the choice adds no new primitive and no second family of domain tags. The implementation brief had left that decision out. No live record depended on the wrong function.

**What replaced it.** Poseidon2 with its own domain tags. SHA-256 remains for the signed award digest, a separate role.

**What would reopen it.** Nothing recorded.

**Sources.** D-52 item 5, D-59, D-60 in `docs/decisions/decision-record.md`

## CRY-40: A note tree of depth 32

**Status.** Superseded, 2026-10-25.

**What it was.** A Merkle tree with room for 2^32 notes, and a rollover to a second tree if it filled.

**Why it was considered.** It matched common practice and kept the circuit small.

**Why it was not adopted.** 2^32 leaves hold about 2.1 billion payments of two outputs, about 64 days at a billion wallets paying monthly (derived). Each extra level cost about 78 gates and no bytes (measured on the Noir circuit), so capacity was nearly free. Depth 40 holds about 550 billion payments, about 45 years at the same rate.

**What replaced it.** Depth 40 and a 64-bit leaf index. Beyond 40 to 42 levels, the spent-note set and bandwidth become the limit before the tree does.

**What would reopen it.** The rollover stays documented and unbuilt: a second tree opened at an epoch boundary, with one nullifier set across both. It would be needed only if 2^40 leaves were outgrown.

**Sources.** D-227 in `docs/decisions/decision-record.md`; `bench/note_tree_depth/README.md`; `docs/research/transaction-constraint-future.md` section 2

## CRY-41: A ternary tree or a lookup argument for the demurrage table

**Status.** Not adopted, 2026-12-07.

**What it was.** To keep a note's age private, the circuit looks up the decay factor in a frozen table of 7,910 entries. Two alternatives to a binary Merkle tree were a ternary tree and gnark's `logderivlookup`.

**Why it was considered.** The ternary tree was recorded as the fallback if the circuit outgrew its size limit. A lookup argument is the usual tool for tables.

**Why it was not adopted.** The hash takes three inputs and the domain tag is one of them, so a ternary node needs two permutations: 19 for a path, against 14 in the binary tree (derived). A denser ternary node would need a second way of hashing. `logderivlookup` was excluded as a condition of D-837; both circuits refuse gnark's extra proof commitments, which would change the proof's format and its blinding count.

**What replaced it.** A binary Merkle path over the frozen table.

**What would reopen it.** If a circuit exceeds its limit, D-907 lists two other savings to try first.

**Sources.** D-837 item 1, D-907 item 3 in `docs/decisions/decision-record.md`; `docs/security/zk-and-encryption-arguments.md` section A.3

## CRY-42: Further trims of note fields

**Status.** Not adopted, 2026-11-06.

**What it was.** Shorten the note's random blinding value from 32 B to 16 B, narrow the fee and epoch fields, and refer to the tree root by a short reference.

**Why it was considered.** They would have saved about 32 B, 7 B and 29 B a payment.

**Why it was not adopted.** Commitments stay public for ever, so a 16 B blinding value would leave only a 128-bit hiding margin; D-234 kept 32 B for that reason. A short root reference can point to a different root after a chain reorganisation, and it would conflict with the reserved first-byte range that D-222 uses for later versions.

**What replaced it.** Full-width fields, with the three larger trims that were accepted (CRY-23).

**What would reopen it.** Nothing recorded. Any change after genesis is a new payment format.

**Sources.** D-222, D-234 section 1 in `docs/decisions/decision-record.md`; `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`

## CRY-43: Monero era: a linear membership proof for the city tag

**Status.** Removed, 2026-08-28.

**What it was.** In the Monero-based design each output carried a hidden city tag with a proof that it named one of about 15,000 listed cities, without saying which. It was an OR-proof with one branch per city.

**Why it was considered.** It replaced a pairwise equality proof, which could not work because a treasury with no key holder has nobody to supply the second secret.

**Why it was not adopted.** The proof is `2 x N x 32` bytes: 937 KB and 1.8 s an output at 15,000 cities (measured), with three such outputs in a transaction. The prototype's source called it a placeholder. The requirement was then withdrawn, and a settlement now names its city openly.

**What replaced it.** A public city index. On AGC's own chain the holder likewise chooses a city and publishes it.

**What would reopen it.** A decision to hide the destination city again. PRI-1 in [privacy-and-anonymity.md](privacy-and-anonymity.md) records what that costs.

**Sources.** `archive/eras/monero/r5-open-questions.md` (C-1); `archive/eras/monero/Block-size-constraints.md` section 2; `archive/eras/monero/architecture.md` section 4.3.1

## CRY-44: Monero era: the oblivious treasury deposit

**Status.** Removed 2026-08-28 (Monero-era item O-1).

**What it was.** A deposit updated every city treasury at once, one by the real amount and all others by a commitment to zero, with a proof that exactly one was not zero.

**Why it was considered.** It hid which city received the demurrage even from full nodes.

**Why it was not adopted.** Its size is `32 x (n^2 + 2n)` bytes: 1 MB at 200 cities (measured) and 7.2 GB with 6 to 8 hours of verification at 15,000 (extrapolated from measured runs). A smaller city list would not have saved it: about 4,400 cities still meant 620 MB. It accounted for 99.96% of the transaction.

**What replaced it.** A declared city and one addition to its public counter. The transaction became about 2.46 KB (computed).

**What would reopen it.** A decision to hide the city again. Even an ideal proof leaves the `n` updates themselves, about 480 KB; see CRY-45.

**Sources.** `archive/eras/monero/r5-open-questions.md` (O-1); `archive/eras/monero/Block-size-constraints.md` sections 2 and 7F; `archive/eras/monero/Monero-framework-limits.md` (M-1)

## CRY-45: Monero era: a logarithmic one-of-many proof

**Status.** Superseded, 2026-08-28.

**What it was.** Replace the linear and quadratic proofs with a logarithmic one, such as Groth-Kohlweiss or Curve Trees.

**Why it was considered.** It was the plan of record. A published figure of about 2.9 KB for a far larger set suggested both proofs could become small.

**Why it was not adopted.** It was necessary and not sufficient. The deposit's 15,000 update commitments are the state change itself and not part of the proof, so a transaction would still have been about 494 KB, 3.3 times Monero's relay limit (computed). Curve Trees also needs a pair of matching curves that Monero's curve did not have at the time.

**What replaced it.** Publishing the destination city, which removed the statement to be proved.

**What would reopen it.** Hiding the city again, together with a solution to the update commitments (CRY-46).

**Sources.** `archive/eras/monero/Block-size-constraints.md` sections 3, 5 and 7C; `archive/eras/monero/Monero-framework-limits.md` (M-3, M-4)

## CRY-46: Monero era: window-batched deposits with one generator per city

**Status.** Superseded (Block-size option D). Kept on record as the fallback if the city is ever hidden again.

**What it was.** Each deposit is one point on a generator specific to its city. Consensus adds all deposits of a window into a single 32 B accumulator, and city totals are checked at the window's end.

**Why it was considered.** It cut a transaction to an estimated 5.1 to 13.8 KB and kept both the city and the amount hidden.

**Why it was not adopted.** The accumulator cannot be opened, because no party knows the sum of all blinding values. Four ways round this were tried and failed: dropping the blinding, publishing per-deposit openings, deriving them from public data, and a joint signature by depositors who are no longer present when the window closes. The general finding was that anything that lets everyone open the sum lets everyone open each term. It was never implemented or measured.

**What replaced it.** A public destination city.

**What would reopen it.** A non-interactive aggregate proof whose challenge can be fixed when each deposit is made, over a statement known only when the window closes.

**Sources.** `archive/eras/monero/Block-size-constraints.md` section 7D; `archive/eras/monero/amount-privacy-trilemma.md`

## CRY-47: Monero era: the ring-based demurrage spend proof

**Status.** Superseded when AGC left the Monero design (D-1, 2026-09-12) and became its own zero-knowledge chain (D-8, 2026-09-18).

**What it was.** A ring signature extended from two aggregated statements to four, with a small range proof. It bound the declared city and a linear lower bound on the demurrage owed to the real ring member.

**Why it was considered.** It added about 160 B for the demurrage part and 64 B for the city part, giving a transaction of about 2,516 B, 1.15 times Monero's (computed). A payer could owe up to 12 nano-AGC less than the exact figure.

**Why it was not adopted.** The construction was worked out, but its security argument was not: the underlying scheme is proved for two statements and not four. The question ended when the base changed.

**What replaced it.** A PLONK circuit that computes the exact amount owed from the frozen decay table.

**What would reopen it.** Nothing, while AGC does not use ring signatures.

**Sources.** `archive/eras/monero/architecture.md` sections 4.3.4 and 4.3.5; `archive/eras/monero/Block-size-constraints.md` section 7F.1; D-1, D-8 in `docs/decisions/decision-record.md`

## ARCH-13: The integer decay loop proved in an arithmetic circuit

**Status.** Rejected, 2026-08-28.

**What it was.** In the Monero-based design, prove the exact month-by-month integer decay inside a Bulletproofs arithmetic circuit, in place of the linear bound of CRY-47.

**Why it was considered.** The linear bound let a payer owe slightly less than the exact amount. The circuit would have removed the difference.

**Why it was not adopted.** The difference was at most 12 nano-AGC. The estimated price was a transaction of about 3,900 B against 2,516 B, 990 ms a block to verify against 506 ms, and 77 transactions a block against 119. The circuit's size was assumed at about 2,048 gates and never built. Its composition with the ring signature was unsolved, and it would have placed a general circuit prover in consensus code.

**What replaced it.** The linear bound, for as long as the Monero base lasted.

**What would reopen it.** The record named two conditions: a solution to the composition, or a general circuit prover entering consensus for another reason. The second came about with the change of base. AGC's current circuit proves the exact integer amount from the frozen table, so the aim was met by another route.

**Sources.** ARCH-13 in `archive/eras/monero/rejected-ideas.md`; `archive/eras/monero/architecture.md` section 4.3.5; `docs/design.md` sections 4.1 and 4.2
