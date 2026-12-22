# plonk-verifier: AGC's PLONK payment-proof verifier and strict proof codec (Story 14.5, Epic 14, D-233, D-234)

`[CANDIDATE]`. Nothing here is audited and **nothing clears I-9**. This crate **claims no soundness and no zero knowledge**: Story 14.10 attacks those. It says nothing about the
statement beyond "it is what `circuits/plonk/` compiles". **Story 14.8 wired it in: the node verifies every payment with it, in process, under the key compiled in and pinned by `fingerprint()` (DW-813), and the node refuses to start on another.** `[CANDIDATE]`: that is not an audit, and "PLONK is live" is true of the code on `main` and of nothing else. Its tests need no Go and no SRS: the corpus of real payments (`corpus/payments.txt`, DW-808) and the committed public keys are checked in, and the two batching-challenge forgery tests of DW-812 (`tests/forgery.rs`) kill their mutant.

A pure-Rust port of gnark v0.16.4's PLONK verifier (`backend/plonk/bn254/verify.go`) and gnark-crypto v0.22.0's KZG batch verifier, for exactly one statement shape: the 10-public-input,
commitment-free payment circuit. With the **strict codec** that turns 512 bytes into a proof, **one legal encoding per proof**, every other byte string refused by name, nothing panicking.
gnark stays what it is for this story: a **test oracle**, a Go test binary (`circuits/plonk/cmd/agc-plonk-oracle`), never part of a node build. No Go, no I/O, no clock, no randomness in this crate.

```rust
let vk = VerifyingKey::from_bytes(vk_bytes)?;      // once. The caller pins vk.fingerprint() (sha256 of ALL the key's bytes). No key is committed to the repo.
verify(&vk, proof_bytes, &public_inputs)?;         // proof_bytes: exactly 512 B. public_inputs: 10 x [u8; 32], big-endian, each < r. Ok(()) is accept.
```

Also public: `Proof::from_bytes` / `Proof::to_bytes` (the codec), `parse_public_inputs`, `Shape`, the `PROOF_LEN`/`PUBLIC_INPUTS*`/offset constants, and the refusals as `Error` (`Display` names the check). **`verify_parsed`, `seam` and the `Proof` fields are NOT public (DW-1020):** they exist only under the feature `internals` (off by default; this crate's own tests turn it on through a dev-dependency on itself), so a caller can build a `Proof` only with `Proof::from_bytes`, where every field has been checked.

## The statement and the 512 B form

The ten public inputs of the one-input circuit (thirteen for the two-input one: `root, nf_a, nf_b, out0, out1, epoch, city_a, owed_a, city_b, owed_b, fee, ct0, ct1`), in the order of `circuits/plonk/README.md` (pinned there by `TestPublicInputsOrder`): `root, nullifier, out0, out1, epoch, city, fee, owed, ct0, ct1`. Since Story 24.7a (D-909) there is no `age` and no `k` among them; before it the statement had twelve (and seventeen), with `out_recipient, out_change, age, k, ct_recipient, ct_change`.
The proof is gnark's `Proof.WriteTo` (520 B) **without its two 4-byte slice counts** (a 6 after the batched opening's point and a 0 at the end, both implied by a key with no commitments):

| offset | length | slot (`POINT_SLOTS` / `SCALAR_SLOTS`) |
|---|---|---|
| 0, 32, 64 | 3 x 32 | `LRO[0..3]`: commitments to the wire polynomials l, r, o |
| 96 | 32 | `Z`: the permutation polynomial |
| 128, 160, 192 | 3 x 32 | `H[0..3]`: the three parts of the quotient |
| 224 | 32 | `BatchedOpening.H`: the KZG quotient of the batched opening at ζ |
| 256 .. 448 | 6 x 32 | `claimed[0..6]`: the linearised polynomial, l, r, o, s1, s2, each at ζ |
| 448 | 32 | `ShiftedOpening.H`: the KZG quotient of the opening of Z at ωζ |
| 480 | 32 | `ShiftedOpening.claimed`: Z(ωζ) |

Nine compressed G1 points and seven scalars = 512 B. Measured on the corpus: every honest proof is 512 B; the transaction is 751 B (a 239 B statement and the proof; 1,551 B behind the 800 B handshake trailer, flag 1), or 793 B and 1,593 B for two inputs (Story 24.7a, D-909; `node/base_layer/core/src/validation/payment/wire_pair.rs`). It was 778 B (266 B + 512 B) and 822 B from Story 14.5 to Story 24.7a, and 6,920 B before Story 14.8.

## The start gate: the frozen legal-encoding table

**This table replaces D-230's rule** (which belonged to UltraHonk's quotient slot only) **for this format.** Written down before the verifier, from `marshal.go` and gnark-crypto's `SetBytes` /
`SetBytesCanonical` semantics (gnark-crypto v0.19.0 through v0.22.0 are the same here: `ecc/bn254/marshal.go` differs only in copyright and range-loop style; `fr`/`fp` `SetBytesCanonical` is unchanged).
A point is gnark-crypto's compressed G1: the 32-byte big-endian `x`, with the top two bits of byte 0 as flags: `00` uncompressed, `01` identity, `10` the smaller root of `y`, `11` the larger.

| Row | Rule (every point slot, every scalar slot, the length) | Refusal (`Error`) | Test |
|---|---|---|---|
| length | exactly 512 bytes. 0, 1, 511, 513, 520 (gnark's own form) and 1 MiB are refused | `ProofLength` | `row_length_is_exactly_512` |
| flags `00` | **refused in all nine point slots**: gnark's uncompressed form would also change the length | `PointUncompressed` | `row_flags_00_uncompressed_is_refused_in_each_slot` |
| flags `01`, the identity | **refused in all nine point slots** (see the measurement below), with any other bits | `PointIdentity` | `row_flags_01_identity_is_refused_in_each_slot` |
| flags `10`, `11` | the only legal forms; they are two different points (`y` and `-y`), each encoded one way | `PointSignFlag` (unreachable) | `row_flags_10_and_11_are_the_two_legal_sign_forms_and_each_is_one_point` |
| `x >= p` | refused in every point slot (gnark's older readers reduced `x`, so `x` and `x+p` were one point: two encodings of one proof; v0.22.0's reader refuses, this one does too, by name) | `PointXNotCanonical` | `row_point_x_at_or_above_p_in_each_slot` |
| off the curve | `x^3 + 3` has no square root | `PointNotOnCurve` | `row_point_off_the_curve_in_each_slot` |
| subgroup | BN254's G1 has cofactor 1: on the curve is in the group (`IsInSubGroup` is `IsOnCurve` in gnark-crypto too) | `PointNotInSubgroup` (unreachable) | (explained survivor, below) |
| scalar `>= r` | refused in all seven scalar slots; `r - 1` is legal | `ScalarNotCanonical` | `row_scalar_at_or_above_r_in_each_slot` |
| public input `>= r` | refused for each of the 10 inputs (gnark's *reducing* reader would take `v + r` as `v`: the named asymmetry below) | `PublicInputNotCanonical` | `row_public_input_at_or_above_r_for_each_input` |
| public input count | exactly the key's 10 | `PublicInputCount` | `a_wrong_number_of_public_inputs_is_refused_by_name` |
| round trip | parse then encode returns the same 512 bytes; **no two different byte strings parse to one proof** (if a and b both parse to P then a = encode(P) = b) | `NotTheOnlyEncoding` (unreachable) | `row_round_trip_and_no_two_byte_strings_parse_to_one_proof`, `the_parsed_honest_proofs_round_trip` |

### The identity, slot by slot (Heiko's prior, measured)

| Slot | Honest proofs carrying the identity (of 8) | Rule |
|---|---|---|
| `LRO[0]`, `LRO[1]`, `LRO[2]` | 0 | refused |
| `Z` | 0 | refused |
| `H[0]`, `H[1]`, `H[2]` | 0 | refused |
| `BatchedOpening.H` | 0 | refused |
| `ShiftedOpening.H` | 0 | refused |

Measured by `honest_proofs_are_accepted_and_no_honest_proof_carries_the_identity` over eight distinct honest proofs made by gnark's prover (different spends, **three zero-change spends**: `age_zero_owes_nothing`,
`worked_example_owes_58377194`, `h_changeAll0`; **a maximum-amount spend**: `largest_amount_split_across_every_term` at 2^64-1, and `h_amountMax`; a zero-age spend; `city_65535`). **No slot of any honest proof is the
identity, so there is no exception, and the test fails loudly (a finding for the room, not a quiet exception) if one ever is.** gnark's prover blinds the wire polynomials and Z, and the quotient parts are
not low-degree for this circuit; eight proofs are evidence, not a proof that no honest proof can ever carry it. A key's commitment slots are different: the identity is legal there in its one canonical form (a zero
polynomial), and the payment key has none.

## What differs from gnark, on purpose

1. **Deterministic batching challenge.** gnark's `BatchVerifyMultiPoints` combines the two openings (at ζ and at ωζ) with a *random* λ (`SetRandom`). A consensus rule cannot be random. λ here is
   `SHA-256("AGC-PLONK-BATCH-V1" || fold challenge || ζ || H_batched || H_shifted || Z)` reduced mod r, taken after everything is fixed. In the random-oracle model that is as unpredictable to a prover as
   a fresh random value; the verdicts agree except with probability about 2^-254. **It must bind the two KZG quotients**: if it did not, a prover who does not know τ could forge any proof (set
   `H_shifted = -(D + λZ - (v + λ·zu)G) / (λζ(ω-1))` and `H_batched = -λ·H_shifted`, making both sides of the pairing equation the identity). `lambda_must_bind_the_kzg_quotients_or_a_proof_is_forgeable_without_tau` builds that
   forgery and checks it is refused. Heiko: this is the one place the port does not copy gnark, read it first.
2. **Canonical only.** 512 B, not 520; flags `10`/`11` only; the identity refused in every proof slot; public inputs `< r`. The asymmetries with gnark, ALL of them (DW-1020; the differential test lists the first two and fails on any other that it can reach):
   `gnark_native_520` (gnark's own 520 B serialisation of the same proof is accepted by gnark's reader and refused here by length); `input_k_plus_r` for k = 0..9 (one-input) and 0..12 (two-input) (a public input written as `v + r`, which gnark's reducing reader sees as `v`);
   `DegenerateChallenge` (verify.rs:105 and :116: zeta = 1, or zeta equal to a power of omega used by the public-input polynomial; gnark computes `1/0 = 0` and goes on); `DegenerateBatch` (verify.rs:195: the batching lambda is zero, which gnark's random lambda
   does not refuse); and the deterministic lambda of item 1. The two degenerate refusals have probability at most 14/r ≈ 2^-249.8 and 1/r ≈ 2^-253.6 per proof (the arithmetic: "Story 18.21: the bound on refusing an honest proof" below) and a prover cannot steer either challenge (each is a hash of everything), so no honest or
   forged proof is known to reach them; no test exercises them with a real proof. Not an asymmetry but shared with gnark: a zeta with zeta^n = 1 off the public rows is accepted by both (about 2^-237).
   The asymmetries as the differentials tag them (Story 18.21): `gnark_native_520`, `input_k_plus_r`, `DegenerateChallenge`, `DegenerateBatch`.
   (`tests/story_18_21_doors.rs` holds this line equal to the generated differential's list, `ASYMMETRIES`; the deterministic lambda of item 1 has no tag because no input is known to reach a difference it makes.)
3. **Degenerate challenges are refused, not computed through.** If zeta equals 1 or a power of omega used by the public-input polynomial (probability at most 14/r ≈ 2^-249.8 per proof: "Story 18.21: the bound on refusing an honest proof" below), gnark computes `1/0 = 0` and goes on; this returns `DegenerateChallenge`. A prover cannot steer zeta (it is a hash of everything).
4. **The key's pairing-line cache is not used** (arkworks derives its own lines from `G2`). The 33,792 bytes are skipped by length; the key's identity is the sha256 of all of its bytes, which the caller pins
   (`the_payment_key_is_the_pinned_story_14_4_key`: `0d7f428a...5ec4`, the Story 14.4 key).
5. **A key is checked for shape**: version 1 only, 10 public inputs, no commitments (`Qcp` and `CommitmentConstraintIndexes` empty), `Size` a power of two with `SizeInv = 1/Size`, `Generator` a primitive `Size`-th root,
   `CosetShift^Size` neither 1 nor -1, `Kzg.G1` and `Kzg.G2[0]` the generators, every point canonical, on the curve and in the subgroup (G2's cofactor is not 1).
6. **Multi-exponentiations are merged**: one MSM for the linearised polynomial's digest (ten points) and one for the left side of the pairing equation (ten points); the right side is two points. The result is the same group element.

## gnark's diffs, v0.14.x to v0.16.4, read and where the port carries each (`~/scratch/`, never in the repo)

Fetched from the module proxy: gnark v0.14.0, v0.15.0, v0.16.0, v0.16.4 and gnark-crypto v0.19.0 (gnark v0.14.0's), v0.20.1 (v0.15.0's), v0.21.0 (v0.16.0's), v0.22.0 (the repo's pin; v0.16.4 asks for a v0.21.1 pseudo-version).

| Change | Where | What it is | The port |
|---|---|---|---|
| gnark `verify.go` v0.14.0 to v0.15.0 | gnark | import tidy, `add`/`sub` template helpers for the Solidity export. **No verifier change.** | n/a |
| "KZG edge-case fix", gnark-crypto v0.19.0 to v0.20.1 | `kzg.Verify`, `BatchVerifySinglePoint`, `BatchVerifyMultiPoints` | each now checks the commitment(s) and the quotient(s) are in the G1 subgroup (`ErrCommitmentNotInSubgroup`, `ErrQuotientNotNotInSubgroup`) before the pairing | every proof point is checked in the codec (`decode_g1`: canonical `x`, square root, on curve, subgroup); the digests the pairing uses are sums of checked points; the key's points are checked in `vk.rs` |
| same | `Commit`, `Open`, `BatchOpenSinglePoint`, `dividePolyByXminusA`, `eval` | prover-side: a zero-length polynomial no longer panics or errors | n/a (prover) |
| same | `fiat-shamir/transcript.go` | rewritten (map to ordered slice, `NewChallenge`). **Output unchanged**: `H(name || previous value || bindings)` | `transcript.rs` reproduces that hash; the differential is the proof |
| "validate Plonk proof structure according to verifying key", gnark v0.15.0 to v0.16.0 | `verify.go` | `len(CommitmentConstraintIndexes) == len(Qcp)`, `len(Bsb22Commitments) == len(Qcp)`, `len(ClaimedValues) == 6 + len(Qcp)`, `len(publicWitness) == NbPublicVariables` | the key must have no commitments (`vk.rs`); the proof's counts are not in the 512 B form at all (fixed by the layout: 6 claimed values, no commitments); `PublicInputCount` is the witness-length check |
| key version marker, gnark v0.14.0 to v0.16.x | `marshal.go` | `VerifyingKey.WriteTo` now starts with a `0` marker and a version | `VerifyingKey::from_bytes` reads version 1 only and refuses the legacy form |
| gnark v0.16.0 to v0.16.4 | `verify.go` | **identical** | n/a |
| gnark-crypto v0.21.0 to v0.22.0 | `kzg.go`, `marshal.go` | `Committer` interface (prover); the decoder of `[][]fr.Element` now returns read errors | n/a (the 512 B form has no slices) |
| every version | `G1Affine.IsInSubGroup` | `IsOnCurve` (cofactor 1) | `decode_g1` |

**No fix in the diffs is unplaced.** (The stop rule: "a fix whose purpose you cannot place stops and asks the room." None.)

## The Fiat-Shamir transcript, byte for byte (Heiko: read this against `verify.go` `bindPublicData` and `deriveRandomness`)

`SHA-256` throughout (gnark's default `ChallengeHash` and `KZGFoldingHash`). A challenge's value is `SHA-256(name || previous challenge's 32 raw hash bytes (none for the first) || binding_0 || binding_1 || ...)`; its scalar is
the 32 hash bytes reduced mod r. A point is bound as gnark's `Marshal()` (`RawBytes`, **64 bytes `x || y` big-endian, the identity 64 zero bytes**), a scalar as its 32 canonical big-endian bytes.

| Challenge | Name | Previous | Bindings, in order |
|---|---|---|---|
| γ | `"gamma"` | none | `S[0] S[1] S[2] Ql Qr Qm Qo Qk` (the key), the **10 public inputs**, `LRO[0] LRO[1] LRO[2]` |
| β | `"beta"` | γ's raw bytes | nothing |
| α | `"alpha"` | β's raw bytes | `Z` (no Bsb22 commitments to bind first) |
| ζ | `"zeta"` | α's raw bytes | `H[0] H[1] H[2]` |
| folding γ' | `"gamma"` in a **second** transcript | none | ζ, the six digests `[lin, LRO[0], LRO[1], LRO[2], S[0], S[1]]`, the six claimed values, then `Z(ωζ)` (FoldProof's `dataTranscript`) |
| λ | this port only (above) | | |

Then, in order: `ζ^n - 1`, `L1(ζ)`, `PI(ζ) = sum_i w_i (ω^i/n)(ζ^n-1)/(ζ-ω^i)`; **the algebraic relation** (`-(PI - α²L1 + α(l+βs1+γ)(r+βs2+γ)(o+γ)·Z(ωζ))` equals `claimed[0]`); the linearised digest
`l[Ql] + r[Qr] + lr[Qm] + o[Qo] + [Qk] + _s1[S3] + (α²L1 + _s2)[Z] - Z_H(ζ)([H0] + ζ^(n+2)[H1] + ζ^(2(n+2))[H2])`, where `S3` is the key's `S[2]`, `u` the key's `CosetShift`, `_s1 = α(l+βs1+γ)(r+βs2+γ)β·Z(ωζ)` and
`_s2 = -α(l+βζ+γ)(r+βuζ+γ)(o+βu²ζ+γ)` (Story 18.21 wrote these two out: the reference verifier, `reference/verify_ref.py`, is written from this README); `L1(ζ) = (ζ^n - 1) / (n(ζ - 1))`;
the fold: the digests `[lin, LRO[0], LRO[1], LRO[2], S[0], S[1]]` and the values `[claimed[0], l, r, o, s1, s2]` weighted by `1, γ', γ'^2, ..., γ'^5` into `D` and `v`; the one pairing equation
`e(D + λZ - (v + λ·zu)G + ζH1 + λωζ·H2, G2) · e(-(H1 + λ·H2), [τ]G2) = 1`.

A transcript that bound *fewer* values than gnark's is the Frozen Heart class (GO-2023-2119). Every binding is deleted in turn by `mutants.py`, and each deletion makes the honest proofs refuse.

## Story 14.7: a second shape (the two-input circuit)

The verifier knows a **closed** set of two shapes (`Shape`): `OneInput` (10 public inputs) and `TwoInput` (13); since Story 24.7a, the one cutover, these are the pair-key circuits' counts (they were 12 and 17). `VerifyingKey::from_bytes` is the one-input reader, unchanged;
`VerifyingKey::from_bytes_for(Shape::TwoInput, ..)` reads the two-input key. **The caller names the shape; the key's own count is never trusted to choose it**, and the key's
`fingerprint()` is pinned by the caller (DW-813) as before (`PLONK2_VK_SHA256`). `verify` takes exactly the key's shape's number of inputs, so a one-input proof's inputs under the
two-input key (and the reverse) are refused by name, `PublicInputCount { got: 10, want: 13 }` and `{ got: 13, want: 10 }`; a key of the other shape is refused by `Key("Shape:
NbPublicVariables is not 10")` or `"... 13"`. **Nothing else moved**: the transcript, the linearisation, the opening and `batching_challenge` (DW-812) are untouched, the proof codec is
the same 512 B. `tests/differential2.rs` is the Story 14.5 differential for the second key: 7 honest two-input proofs; all 4,096 single-bit flips of each proof (28,672) and all 4,352 of each
one's 13 public inputs (26,624) equal gnark's verdict (all refused), so a flipped `age_b`, `owed_b` or `city_b` is refused; the cross-key and other variants; the asymmetries are the 18 listed
(gnark's 520 B form and `v + r` for each of the 13 inputs). Rust is never looser than gnark. Its corpus is `plonk-verifier/corpus2/` (gitignored, rebuilt by
`go run ./cmd/agc-plonk-oracle corpus2 -keys2 DIR2 -keys1 DIR1 -out ../../plonk-verifier/corpus2`, about 30 s after the two setups).

## Story 24.7a: the two shapes are the pair-key circuits' (the one cutover, 2026-12-08)

Story 24.7c wrote the pair-key shapes as `Shape::OneInputV2` (10 public inputs) and `Shape::TwoInputV2` (13) beside the running ones, behind the feature `internals`. **Story 24.7a P3 made them the running shapes**:
`Shape::OneInput` is 10 inputs and `Shape::TwoInput` 13, the 12 and 17 are gone, the `V2` variants and their constants are gone, and `internals` gates only `verify_parsed` and the forger's `seam` again. The
keys are the new circuits' (`circuits/plonk/vk/agc_payment.vk` `f23f200e...ae2f`, `agc_payment2.vk` `bb483429...f709`, made under the real Ignition points: `circuits/plonk/results/setup-24-7a.txt`). The corpora
`corpus/` and `corpus2/` (`vk.bin`, `corpus.txt`, `corpus2.txt`) were rebuilt from real proofs under those keys (the commands below); `corpus/payments.txt` and `payments2.txt` (real WALLET payments: 751 B and 1,551 B wires with ten words,
793 B and 1,593 B wires with thirteen) are NOT part of them: the wallet's phase of the cutover (P6) regenerated them in the pair-key layout (`wallet/tests/plonk_corpus.rs`, `plonk2_corpus.rs`), and no test of this crate reads them.
`tests/story_24_7a_real_keys.rs` (it replaces `story_24_7c_new_shapes.rs`, which proved on a throwaway setup and needed `AGC_V2_PROOF_DIR`): a real proof of each shape with trailer flag 0 (`valid`) and flag 1
(`handshake_trailer`) verifies under the committed key; each public input flipped is refused; a proof of one circuit is refused under the other's key; no manifest of `node/` or `wallet/` turns on `internals`.
It needs no environment variable.

## Tests (`cargo test --release --locked --offline`)

| File | What |
|---|---|
| `tests/codec.rs` | one test per row of the legal-encoding table; needs no corpus |
| `tests/vk.rs` | the key parser's refusals, by name |
| `tests/differential.rs` | **the Rust verdict against gnark's `Verify`**: 8 honest proofs accepted; **all 4,096 single-bit flips of each proof (32,768) and all 2,560 of each one's 10 public inputs (20,480) equal gnark's verdict (all refused)**; 84 other variants (different key, swapped inputs, a claimed value or a point from another proof, truncated, extended, identity, flags, `x + p`, `v + r`, gnark's 520 B form); the asymmetries are exactly the 13 listed above |
| `tests/forgery.rs` | a proof forged with a known τ that passes the pairing and fails only the algebraic relation is refused; the same forger with the relation holding is accepted; the λ forgery without τ |
| `tests/hostile.rs` | 120,000 fixed-seed random byte strings around 512 B, structured near-valid ones, 25,000 random 1-4 byte changes of an honest proof or input, random and near-valid keys: never a panic, every refusal named |
| `tests/static_checks.rs` | no `unwrap`/`expect`/`panic!`/`assert!`/`unsafe`/non-constant index in `src/`; no I/O, clock, process or randomness; every dependency `=`-pinned; `Cargo.lock` committed and inside the allow-list; no Go/C bridge |
| `tests/speed.rs` | the 10 ms budget |
| `tests/story_24_7a_real_keys.rs` | the two shapes on real proofs under the real keys (flag 0 and 1), every public input flipped, the cross-key refusal, the `internals` guard (Story 24.7a) |
| `tests/story_18_21_generated.rs` | Story 18.21 criterion 1: the GENERATED differential against the live gnark oracle (`agc-plonk-oracle serve`), legal mutations and illegal encodings, `AGC_DIFF_SECONDS` (600, the CI leg) and `AGC_DIFF_SEED` |
| `tests/story_18_21_forgeries.rs` | criterion 2: a forgery per claimed element under a known trapdoor (the table below), and the test key is not the pinned key |
| `tests/story_18_21_reference.rs` | criterion 3: the second oracle (`reference/verify_ref.py`, Python, no gnark, no arkworks) gives the Rust verdict on the corpora, the forgeries, the legal-encoding rows and 1,000 generated cases; it is part of no build |
| `tests/story_18_21_honest.rs` | criterion 5: every honest proof of Story 18.20's corpus (`$AGC_HONEST_DIR`, at least 2,500) accepted, no identity in any slot; FAILS without the corpus, naming the command |
| `tests/story_18_21_cost.rs` | criterion 10: the worst inputs (full-width scalars, largest-x points, the differential's slowest) within the 10 ms budget and the record of `tests/speed.rs` |
| `tests/story_18_21_mauling.rs` | criterion 11: every known mauling of a valid proof refused by name |
| `tests/story_18_21_doors.rs` | criteria 4 and 12: `internals` off in the resolved release features of `agc_node` and the wallet; the asymmetry line and the mutation table equal to the code and the runner |

The differential needs the oracle's corpus (the payment key and gnark's proofs, **gitignored, rebuilt, never committed**). The tests fail, naming the command, if it is absent.

## Story 18.21: a forgery per claimed element (criterion 2, `tests/story_18_21_forgeries.rs`)

Under a TEST setup whose trapdoor the forger chose (`tests/story_18_21_support/mod.rs`, `test_setup`: a domain of 32, every commitment of known logarithm; never Ignition's,
never committed as a key file, and `story_18_21_the_test_key_is_not_the_pinned_key` shows its fingerprint is neither pin), the forger starts from a proof the verifier ACCEPTS
(the positive control) and makes ONE element inconsistent with the rest. A trapdoor holder satisfies every pairing equation, so what can still refuse it is the algebraic
relation (checked first) or, once the relation is repaired, the opening. **R** = the openings recomputed with τ so the pairing holds (shown in the exponent), the relation not
repaired; **O** = the relation repaired by re-solving `claimed[0]`, the openings left alone. Each row runs at three seeds; `story_18_21_the_forgery_table_covers_every_slot_of_the_codec`
compares this table with `POINT_SLOTS` and `SCALAR_SLOTS` and with the forger's rows.

| element | form | what was forged | refusal | test |
|---|---|---|---|---|
| `LRO[0]` | R | the point replaced (known logarithm), the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `LRO[0]` | O | the point replaced, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `LRO[1]` | R | the point replaced, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `LRO[1]` | O | the point replaced, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `LRO[2]` | R | the point replaced, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `LRO[2]` | O | the point replaced, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `Z` | R | the point replaced, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `Z` | O | the point replaced, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `H[0]` | R | the quotient part replaced, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `H[0]` | O | the quotient part replaced, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `H[1]` | R | the quotient part replaced, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `H[1]` | O | the quotient part replaced, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `H[2]` | R | the quotient part replaced, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `H[2]` | O | the quotient part replaced, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `BatchedOpening.H` | O | the quotient moved by one generator (the relation does not read it); no R-form: with λ hashed over both quotients, a changed quotient satisfies the equation for one λ only, and λ is a hash of the quotient itself (G5) | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `ShiftedOpening.H` | O | the quotient moved by one generator; no R-form, for the same reason | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[0] (linearised polynomial)` | R | the value moved, the openings made with τ; no O-form: it is the repair variable | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[1] (l)` | R | the value moved, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[1] (l)` | O | the value moved, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[2] (r)` | R | the value moved, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[2] (r)` | O | the value moved, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[3] (o)` | R | the value moved, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[3] (o)` | O | the value moved, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[4] (s1)` | R | the value moved, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[4] (s1)` | O | the value moved, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[5] (s2)` | R | the value moved, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `claimed[5] (s2)` | O | the value moved, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `ShiftedOpening.claimed (Z(w*zeta))` | R | the value moved, the openings made with τ | `AlgebraicRelation` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |
| `ShiftedOpening.claimed (Z(w*zeta))` | O | the value moved, `claimed[0]` re-solved, the openings left | `OpeningCheck` | `story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor` |

What this shows and does not: each check refuses the one element a missing check would let through, under a setup where the forger can satisfy everything else. It says
nothing about the soundness of gnark's PLONK variant or of arkworks' pairing (the audit's scope, DW-1075).

## Story 18.21: the bound on refusing an honest proof (criterion 5)

Three refusals of this verifier could, in principle, meet an honest proof. Per proof, with gnark's prover in its statistical zero-knowledge mode (`backend.WithStatisticalZeroKnowledge()`,
what `agc_prover` and the oracle use: the wire polynomials and Z are blinded with fresh random field elements, so every commitment and every challenge is a fresh random-oracle output):

- `DegenerateChallenge`: ζ = 1 or ζ = ω^i for one of the public rows. ζ is SHA-256 reduced mod r of everything before it; it hits one of 11 field elements (one-input: 1 and
  ω^0..ω^9, where ω^0 = 1, so 10 distinct values) or 14 (two-input: 13 distinct values) with probability at most 14/r ≈ 2^-249.8 (one-input: at most 10/r ≈ 2^-250.3). Before Story 18.21 items 2 and 3 above said "about 2^-238", a loose figure; they now cite this bound.
- `DegenerateBatch`: λ = 0, one field element: 1/r ≈ 2^-253.6.
- The identity in a proof slot: a slot is the identity only if the committed polynomial (or the quotient) evaluates to zero at the secret τ, which for a blinded polynomial is one
  value of a fresh random field element: about 1/r per slot, 9/r ≈ 2^-250.4 per proof. (The quotient slots H[0..2] are blinded through the blinded wires.)

Sum: at most 24/r ≈ 2^-249.0 per proof, under 2^-248; over 10^12 payments, under 2^-208. `tests/story_18_21_honest.rs` shows it at scale on Story 18.20's corpus (2,500 or more proofs; the count is
in its record) and fails on any refusal: a refused honest proof is a payment that cannot be made (a liveness finding, R6). Before that corpus exists, 16 honest proofs (the
committed corpora) are the evidence, as in the measurement above. `[CANDIDATE]`: the bound assumes SHA-256 behaves as a random oracle and the prover blinds as gnark documents.

## Story 18.21: what an attacker may change in a valid proof (criterion 11)

**Can anyone without the witness turn a valid proof into a DIFFERENT valid proof of the same statement?** Not by any mauling known to us, and if one exists, it moves no money.

1. **The known maulings are refused, by name** (`tests/story_18_21_mauling.rs`, every honest proof of both corpora under the pinned keys): negating a point (in gnark's
   compressed form -P is a flag flip, so it is the cheapest mauling) or any pair of points; re-scaling an opening (a quotient, both, or a claimed value with its quotient);
   replaying an opening (a quotient, a claimed value, or both) from another proof of the same key. A point the transcript binds (LRO, Z, H) changes every challenge, so the
   relation refuses it (`AlgebraicRelation`); the two KZG quotients are bound by λ, so the pairing refuses them (`OpeningCheck`). The codec gives one encoding per proof
   (parse then encode is the identity), so a byte-level re-encoding is no mauling.
2. **What bounds the harm if one were found:** the transaction id covers the proof bytes (D-86: `body_root` covers every payment's transaction id, which covers its proof),
   so a mauled proof is a DIFFERENT transaction; both spend the same nullifiers, so the chain takes at most one and refuses the second as a double spend (`NullifierAlreadySpent`).
   The payer's statement (amounts, recipients, city, owed, fee) is in the public inputs the proof is bound to, so a mauler can change neither who is paid nor how much; the
   harm is a changed transaction id for the same payment (a wallet that tracks its payment by id sees it confirmed under another id). The node's half of this answer is
   `node/base_layer/core/src/validation/payment/tests/story_18_21.rs`, `story_18_21_a_valid_proof_cannot_be_turned_into_another_valid_proof_without_the_witness_the_node_bounds_it`
   (every single-bit change of a real proof gives a distinct transaction id; the double spends of the fixture have distinct ids, one nullifier, and the second is refused).

PLONK with KZG is not proven non-malleable in general; this answer is about the maulings named and the chain's bound, not a proof (I-9).

## Story 18.21: the second oracle (`reference/`)

`reference/verify_ref.py` is a verifier of the 512 B proof written from this README in Python with its own BN254 field, curves and pairing (no gnark, no arkworks; `hashlib`
for SHA-256). It is a test tool: no manifest, build script or source of any crate names it (`story_18_21_the_reference_is_not_part_of_any_build`), and the Rust tests spawn it as a
child. `python3 reference/verify_ref.py --self-check` runs its known answers first. See `reference/README.md`.

## Story 18.21: coverage (criterion 13)

LINE (and region) coverage of `src/` is measured by `testnet/results/story-18-21/coverage/run_coverage.sh` (the toolchain's own `-C instrument-coverage`, `llvm-profdata` and
`llvm-cov` from the `llvm-tools` component; no dependency is added to the crate; it needs `AGC_HONEST_DIR` and Go and runs the long reference test). BRANCH coverage needs the nightly flag `-Z coverage-options=branch`: on the pinned stable toolchain the script measures no branches, and the record says which it was (`COVERAGE_BRANCH=1` on a nightly adds them) and committed beside it as `summary.txt` and `uncovered.txt`. Every uncovered line is either
covered by a new test or listed in `coverage/uncovered-reasons.md` with its reason. **OWED:** the first measurement is a run, and it falls after the no-test window of 2026-12-09.

## Re-run

```
export PATH=$HOME/toolchains/go/bin:$HOME/.cargo/bin:$PATH GOTOOLCHAIN=local GOFLAGS=-mod=vendor GOPROXY=off
# prerequisites: ~/.bb-crs/bn254_g1.dat and bn254_g2.dat (or $AGC_CRS_DIR), each matching toolchain/pins.env
cd circuits/plonk
go run ./cmd/agc-plonk setup -out $SCRATCH/keys                                          # ~16 s; the key is sha256 f23f200e...ae2f (Story 24.7a)
go run ./cmd/agc-plonk setup -circuit two -out $SCRATCH/keys2                            # ~35 s; bb483429...f709
go run ./cmd/agc-plonk-oracle corpus -keys $SCRATCH/keys -out ../../plonk-verifier/corpus  # about 30 s: 8 proofs, ~53,000 gnark verdicts
go run ./cmd/agc-plonk-oracle corpus2 -keys2 $SCRATCH/keys2 -keys1 $SCRATCH/keys -out ../../plonk-verifier/corpus2  # about 60 s
cd ../../plonk-verifier
cargo test --release --locked --offline                                                  # about a minute
python3 mutants.py                                                                       # the mutation suite, about 35 minutes
```

## Speed

A verify (a parsed key, a 512 B proof, 10 inputs: the parse, the transcript, two multi-exponentiations of ten points and one two-pair pairing check) takes, **release build, this server (Intel i7-8700 @ 3.2 GHz, 6 cores / 12 threads, 14 GB,
rustc 1.95.0, one thread), 400 runs**: **median 1.86-1.90 ms, p99 2.05-2.76 ms** (min 1.85 ms, max 2.3-3.3 ms; four runs of `tests/speed.rs` on an idle machine). **Budget: under 10 ms, met by 5x.**
**The figure the cutover and the junk-defence story use is 1.9 ms median, 2.8 ms p99 on this server** (gnark's own in-process verify is 1.3-1.7 ms for scale). A junk proof that dies at the codec or at the algebraic relation costs far less (no multi-exponentiation,
no pairing): the relation check comes before them, as in gnark. `tests/speed.rs` fails if either figure reaches 10 ms.

## The mutation suite (`mutants.py`)

**131 mutants, 119 killed, 12 survived, every survivor explained, 0 problems** (`python3 mutants.py`, about 35 minutes before Story 18.21; the runner's list as of Story 18.21: 117 mutants of Stories 14.5 to 24.7a and the 14 of Story 18.21, one per new test; the whole re-run with them is OWED from the no-test window of 2026-12-09, an internal planning record (not published). `tests/story_18_21_doors.rs` holds these numbers and the table below to `mutants.py`). Each mutant breaks ONE thing in a scratch copy and the WHOLE test suite runs on it; it must be
killed by a test the mutant names, and every test named after a mutant is shown RED under it. They cover: the length check; every flag rule; the `x < p` bound; the square-root, on-curve and subgroup checks; the sign-flag rule; the scalar and
public-input bounds; the layout offsets; every key check (version, marker, commitments, trailing bytes, each shape rule, the generators, G2's flags, bounds and subgroup); **every value bound into the transcript** (each of the eight key
commitments, the public inputs, the three wire commitments, each previous-challenge link, Z, the three quotient parts, and each of the folding challenge's four groups); the batching challenge's inputs; **each term of the linearisation** (each of
the ten bases' scalars and the three quotient powers), the public-input polynomial, `L1`, the algebraic relation, **each term of the batched opening** (each folding weight, the folded digests, the folded value, `Z`, `zu`, the two quotient
terms, the shifted point, the pairing's sign, order and equation), and three static mutants (an `unwrap`, a variable index, a clock read) that the static test must catch.

**The 12 survivors, each explained** (also in `EXPECTED_SURVIVORS`, which fails the run if a survivor is not listed or a listed one is killed):

| Survivor | Why it cannot be killed |
|---|---|
| `codec-oncurve`, `vk-g2-oncurve` | the explicit on-curve check is implied by the square root that precedes it (`y^2 = x^3 + b` by construction); deleting the square-root check ALONE is killed (it sends `y = 0` to the sign check), deleting both is killed |
| `codec-sign-verify` | can fire only for `y = 0`, which is no point of a prime-order group |
| `codec-subgroup` | BN254's G1 has cofactor 1 (the G2 subgroup check, cofactor > 1, is killed) |
| `codec-reencode` | redundant by construction: once every rule above holds the encoder reproduces the input; the round-trip tests assert the same from outside (defence in depth) |
| `vk-generator-root` | `g^(n/2) = -1` (kept) implies `g^n = 1` |
| `vk-g2-identity` | `decode_g2` refuses the identity's flags first |
| `transcript-point-raw-identity` | no identity ever reaches the transcript |
| `batch-lambda-no-z` | Z is already bound through ζ |
| `batch-lambda-zero` | probability 2^-254 |
| `open-fold-power-0` | γ^0 = 1: an equivalent mutant |
| `open-g1-generator` | the parser forces `Kzg.G1` to be the generator |

The two lambda mutants `batch-lambda-no-h1-only` and `batch-lambda-no-h2-only` were survivors here until Story 14.8 task 10 (DW-812, DW-836, D-811): Heiko broke the "defence in depth" argument, and each is now KILLED by a forger
without tau (`tests/forgery.rs`, `lambda_must_bind_the_first_quotient_too_or_a_proof_is_forgeable_without_tau` and `lambda_must_bind_the_second_quotient_too_or_a_proof_is_forgeable_without_tau`). Story 18.21 criterion 4 corrected this table to the runner.
**A passing mutation suite is evidence about the TESTS, not about the verifier's soundness.**

## Pins

`Cargo.toml` pins every dependency with `=`: `ark-bn254 =0.5.0` (`curve`), `ark-ec =0.5.0`, `ark-ff =0.5.0`, `sha2 =0.10.9`, all `default-features = false`, like `proof-codec/` and `poseidon2/`. `Cargo.lock` is committed;
the crate builds offline with `--locked`. `tests/static_checks.rs` fails on a dependency not pinned with `=`, a crate outside the lock's allow-list, a build script, a git or path dependency, or a Go/C bridge crate.
The Go side (`circuits/plonk/cmd/agc-plonk-oracle`) uses gnark v0.16.4 and gnark-crypto v0.22.0 from the vendored tree, and is imported by nothing.

## Review brief (Heiko)

Attack these first.

1. **λ** (above): is a hashed λ enough where gnark uses a random one? Does it bind everything it should?
2. **The identity.** Eight honest proofs carry it nowhere. Argue it for all honest proofs, or accept "refused everywhere" as the rule and let the refused-honest-proof risk be Story 14.10's.
3. **The two partial-binding mutants** of λ (`batch-lambda-no-h1-only`, `batch-lambda-no-h2-only`): broken by Heiko and killed since Story 14.8 task 10 (above); nothing about λ is "argued" any more.
4. **`x + p`**: v0.22.0's reader already refuses it; the Rust refusal is by our own check. If the pin ever moves to a reader that reduces, the codec still refuses.
5. **Soundness of the key shape checks**: `CosetShift^n != ±1` is what makes H, uH, u²H distinct cosets; is that enough for the permutation argument as gnark uses it?
6. **Not done here**: zero knowledge, the setup's honesty, the statement's soundness (the circuit), the wallet's use of this crate (Story 14.6), the node's (Story 14.8).
