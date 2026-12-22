# Spike: can the transaction get smaller without a new trusted setup? — Q-C5

> 🔬 **Claude, 2026-09-24, at the founder's request.** Answers **Q-C5**, and does most of Story 1.19's research.
> ✅ **Recorded as D-22 (founder, 2026-09-24): the Keccak transcript is adopted.** §7 has the rest.
>
> **Answer: yes, by 44%, with nothing new to trust. Down to Monero's ~2 KB, only by giving up a
> maintained prover.**
> - **Same prover, one setting changed:** hashing the proof with **Keccak instead of Poseidon2**
>   takes it from **14,656 B to 8,000 B**. The transaction goes from ~15.0 KB to ~8.4 KB, and it
>   verifies about **2× faster**. Same proof system (UltraHonk), same universal setup, same pinned
>   toolchain.
> - **~2 KB:** **UltraPlonk** makes a **2,144 B** proof for the same payment, a ~2.5 KB transaction.
>   But Barretenberg has removed it, and it costs ~3× the CPU and ~5× the memory to prove.
> - **Combining proofs per block, and folding:** both ruled out. One costs ~29,000 cores at 350 tx/s.
>   The other makes the combiner see every payment.
>
> Also found: **Tari already relays blocks compactly** (~32 B per transaction), so a large block
> is not the burst `design.md` §9 feared. What proof size drives is **steady bandwidth and storage**.
>
> Levels: `[MEASURED]` ran here, `[READ]` read in source with the path, `[DERIVED]` computed from
> measured or read facts, `[CANDIDATE]` a proposal. **Nothing here is production-ready.** Every
> prover in it is pre-release, and **I-9** (external review) stands.

Evidence: [`../archive/experiments/noir-proof-size/`](../../archive/experiments/noir-proof-size/README.md). Every figure below traces to it or to
[`../archive/experiments/noir-cost/`](../../archive/experiments/noir-cost/README.md).

## 1. Where the bytes are

`[DERIVED — design.md §9]` A transaction is ~15,008 B: **14,656 B of proof** and ~352 B of everything
else (nullifier, output notes, ciphertexts, the 12 bytes of demurrage accounting, fee). **Pruning old
data cannot shrink this.** Every node downloads the full transaction before it can prune anything,
so only a smaller proof lowers bandwidth.

## 2. Every route, measured or ruled out

| route | proof | transaction | trust | verify | status |
|---|---|---|---|---|---|
| **UltraHonk, Poseidon2 transcript** (today) | 14,656 B | ~15.0 KB | universal KZG | 5.9 ms (clean) | current |
| **UltraHonk, Keccak transcript** | **8,000 B** | **~8.4 KB** | **same** | **~2× faster** | ✅ `[MEASURED]` — **recommended** |
| **UltraPlonk** (`bb 0.82.2`) | **2,144 B** | **~2.5 KB** | same universal KZG | not measured in-process | ⚠️ `[MEASURED]` — removed from Barretenberg; §4 |
| UltraHonk, IPA (`noir-rollup`) | 15,360 B | ~15.7 KB | no trusted setup | ~12× slower | ⛔ already rejected (design §3.3) |
| any `-no-zk` variant | 7,072–13,120 B | — | — | — | ⛔ **not zero-knowledge**: the proof can leak the payment's private inputs |
| Groth16 | ~200 B | — | **a new setup per circuit** | — | ⛔ a known setup secret mints undetectably (design §3.3) |
| combine each block's proofs into one | one proof a block | ~0.4 KB kept on chain | same | — | ⛔ §5 |
| folding (Nova, ProtoGalaxy, Chonk) | — | — | — | — | ⛔ §5 |

## 3. The recommended change: the Keccak transcript

`[MEASURED]` Changing the prover's Fiat–Shamir hash from Poseidon2 to Keccak (`bb … -t evm`,
`oracle_hash_type = "keccak"` in `barretenberg-rs`) gives:

- **8,000 B instead of 14,656 B**, both zero-knowledge.
- **About half the verify time** in-process: 13.5 ms against 25.5–27.6 ms, measured together on the
  same loaded machine.
- A tampered `owed` rejected under both, from the command line and in-process.

**Why it is smaller.** A Poseidon2 proof is laid out to be verified *inside another circuit*: padded to
a fixed maximum size, with every curve point split into limbs. A Keccak proof is not. Nothing about
the cryptography changes. Only the hash that derives the verifier's challenges is different, and
Keccak is standard for that role.

**What it costs.**
- ⚠️ **It gives up cheap proof-in-proof verification** (Keccak is expensive inside a circuit). §5 shows
  AGC cannot afford that at scale anyway. If recursion is ever wanted, it means a new circuit and a new
  vk, which is a fork.
- ⚠️ **The size grows with the circuit:** +384 B each time the gate count doubles
  (`2,624 + 384 × ⌈log₂ gates⌉`). The test circuit is 2¹⁴. The real one may reach 2¹⁵, giving **8,384 B**.
- The target is named `evm` because Ethereum uses it. **Nothing about it involves Ethereum.**

**When it must be decided:** before the payment circuit's verification key freezes (Story 2.4). Before
genesis it is one setting. After genesis it is a fork.

## 4. The ~2 KB route: UltraPlonk

`[MEASURED]` The same payment, ported to `nargo 1.0.0-beta.3` / `bb 0.82.2`, makes a **2,144 B proof at
any circuit size** (9k and 63k gates alike). It rests on the same kind of universal KZG setup AGC
already accepts. A tampered `owed` is rejected. `[READ]` The prover blinds its polynomials for zero
knowledge (`plonk/proof_system/prover/prover.cpp`, `aztec-packages v0.82.2`). **This is the only
measured route to a Monero-class transaction (~2.5 KB).**

**Why it is not the recommendation:**
- ⛔ **It is no longer maintained.** Barretenberg deprecated UltraPlonk from `bbup` 0.87.0, and the
  pinned `bb` has only `ultra_honk`, `chonk` and `avm`. AGC would freeze consensus on a 2025 build of a
  pre-release library and backport every future soundness fix itself. `bbup` already warns of a past
  critical UltraHonk soundness bug (design §3.4, H-4). Under UltraPlonk nobody upstream would fix the
  next one.
- ⛔ **It pins the compiler too:** `nargo` ≤ 1.0.0-beta.6, 16 releases behind today's pin.
- ⚠️ **Phones:** ~3× the CPU and ~5× the memory to prove (7.2–7.5 CPU-s / 150 MB against 2.4 / 30 MB,
  B=1, same load). Q-C6 is still unmeasured.
- ⬜ Its zero knowledge is intended in the code, not reviewed here. Its in-process verify time is not
  measured.

**What would change the answer:** a *maintained*, universal-setup Plonk prover that Noir can target.
None exists in the pinned toolchain. Leaving Noir for another stack (for example halo2-KZG) would be a
re-opening of D-8's proof choice. It is noted here, not proposed.

## 5. Why combining proofs and folding are ruled out

**Combining each block's proofs into one** (recursive aggregation). `[MEASURED — ../archive/experiments/noir-cost/ §2]`
Verifying one proof inside another costs **~84 CPU-s**. `[DERIVED]` At 350 tx/s that is **~29,400 cores
running continuously**. And it saves less than it seems: users still send full proofs through the
mempool, so **bandwidth into every node does not fall.** Only stored history shrinks, and pruning proofs
(Story 6.4) already does most of that.

**Folding** (Nova, HyperNova, ProtoGalaxy; Aztec's Chonk). `[READ — Nova, eprint 2021/370]` A folding
prover holds the **witnesses** of both instances it folds. A miner folding users' payments would hold
their secrets, and that breaks the rule that **no operator sees a payment** (D-8). Chonk folds *one
user's own* circuits on their own device. It does not combine different users' payments.

## 6. What this means for the founder's goals

`[DERIVED]` At **350 tx/s**, 120 s blocks:

| | today (Poseidon2) | **Keccak** | UltraPlonk |
|---|---|---|---|
| transaction | ~15.0 KB | **~8.4 KB** | ~2.5 KB |
| bandwidth into every node | 42 Mbit/s | **23 Mbit/s** | 7 Mbit/s |
| full block | 630 MB | **351 MB** | 105 MB |
| history per year, proofs kept | 166 TB | **92 TB** | 28 TB |
| relay burst when a block is found | ~1.3 MB | ~1.3 MB | ~1.3 MB |

**The last row is the second finding.** `[READ]` Tari does not send a block's transactions when it
announces a block. `NewBlock` carries the header, the coinbase, and **one 32-byte scalar per
transaction** (`node/base_layer/node_components/src/blocks/block.rs:250`). Peers rebuild the block from
their mempool and ask only for what they lack (`FetchMempoolTransactionsByExcessSigs`,
`node/base_layer/core/src/base_node/comms_interface/comms_request.rs:74`).
- 📐 **So the "695 MB block every two minutes" of `design.md` §9 is mostly bytes that already arrived
  through the mempool.** It is not a burst at block time.
- ⚠️ **AGC keeps this only if Story 2.6 / 4.5 give AGC's transaction a short id** (the 32-byte scalar
  is Mimblewimble's, and AGC replaces Mimblewimble). The nullifier is the natural candidate.
  `[CANDIDATE]`

**Goal 5 (smallest possible transaction):** ~8.4 KB is what a maintained prover reaches today. That
is **about 4× Monero**, not 2 KB.

**Goal 6 (350 tx/s):** with Keccak and compact relay, 23 Mbit/s of steady inbound traffic per node. That
is ordinary server bandwidth.

## 7. Against D-18's budget of ≤ 8 KB a transaction

D-18 set the budget on 2026-09-22, **before** this measurement, as Story 1.19 requires.

| | proof | transaction | against ≤ 8 KB |
|---|---|---|---|
| Keccak transcript, test circuit (2¹⁴) | 8,000 B `[MEASURED]` | ~8,352 B `[DERIVED]` | ❌ **a miss, by ~0.35 KB** |
| + compressed points, 2¹⁴ (Story 1.19) | **7,136 B `[MEASURED]`** | **~7,488 B** `[DERIVED]` | ✅ 512 B to spare |
| + compressed points, circuit at 2¹⁵ | **7,488 B `[MEASURED]`** | ~7,840 B `[DERIVED]` | ✅ **160 B to spare: the ceiling** |
| + compressed points, circuit at 2¹⁶ | **7,840 B `[MEASURED]`** | ~8,192 B `[DERIVED]` | ❌ **a miss, by 192 B** |

The transaction is the measured proof plus the ~352 B of everything else, which is carried from §1 and **not
measured** (the real transaction is not built). It is what decides whether 2¹⁵ holds. The story counts 1 KB
as 1,000 B; if 8 KB meant 8,192 B, the 2¹⁶ row would sit exactly on the budget.

`[READ]` **Where compression comes from.** The ZK proof layout printed by `bb write_solidity_verifier -t evm`
has **27 curve points at 2¹⁴**, each sent as 64 bytes (x and y): the gemini masking polynomial, 4 wires,
3 lookup, `z_perm`, 3 Libra commitments, 13 Gemini fold commitments, Shplonk Q and the KZG quotient.
The rest is 196 field elements. A point is fully described by x plus one sign bit, **32 bytes**:
27 × 32 = **864 B saved**.
- **It is not a change to the proof system.** The wallet compresses. The node decompresses before
  verifying, and the verifier sees exactly the bytes upstream produced.
- ⚠️ **The decoder must reject any non-canonical encoding** (x ≥ p, x not on the curve, spare flag bits
  set). Otherwise one proof has two encodings and two transaction ids. Heiko reviews that.
- ✅ **Measured by Story 1.19** (2026-09-26, `../archive/experiments/noir-proof-size/README.md` §4): 7,136 / 7,488 / 7,840 B at
  2¹⁴ / 2¹⁵ / 2¹⁶, byte-identical round trip, verifies in-process, every non-canonical encoding refused before
  verification, 0.34–0.45 ms to decode. ✅ **Reviewed by Heiko (§9.1) and adopted by D-33 (founder, 2026-09-27).**
- 📐 **Found while measuring `[MEASURED]`:** the proof's first 8 words (256 B, the pairing-point object) are
  **all zero** in every AGC-shaped proof, because the circuit verifies no proof inside itself. Dropping them
  would save 256 B more (`[CANDIDATE]`: 7,232 / 7,584 / **7,936 B** a transaction, so 2¹⁶ would fit, by 64 B).
  It changes the proof's bytes other than by point compression, so it was **Ask First**. ✅ **Adopted by D-33 item 2**: the object is
  not sent and the node writes zeros back (6,880 / 7,232 / 7,584 B of proof at 2¹⁴ / 2¹⁵ / 2¹⁶; 6,528 B on `circuits/payment`, 6,920 B a transaction).

## 8. Decided, and what remains

1. ✅ **D-22: the Keccak transcript for the payment proof.** Story 2.4 builds with it.
2. ✅ **UltraPlonk is a recorded fallback, not a plan.** Revisit only if a maintained universal-setup
   ~2 KB prover appears for Noir.
3. ✅ **Aggregation and folding are closed** for AGC's payment path (§5).
4. ✅ **Compressed points, and the pairing object not sent** (Story 1.19): measured, reviewed by Heiko (§9.1), **decided by D-33**
   (2026-09-27): "8 KB" is 8,000 B and the ceiling is `log_circuit_size` ≤ **14**.
5. ⬜ `[CANDIDATE]` **Compact block relay with a short transaction id** (the nullifier), in Stories 2.6
   and 4.5.

## 9. For Heiko's review of the codec (Story 1.19)

✅ **Reviewed 2026-09-27 by Heiko: no flaw found in the codec; not certified.** The review is §9.1, after the author's
statement. **One question about upstream `bb` is open (H-3) and does not gate this codec; nothing in the codec is open.**
What follows first is the implementation's own statement (Story 1.19's codec owner is Amelia) of what was built and
what was checked, so that the review had something to attack. **It is not the review.** The code is
`../archive/experiments/noir-proof-size/vbench/src/codec.rs`; the measurements are in `../archive/experiments/noir-proof-size/README.md` §4.

1. **Canonicity: one proof, one encoding.** `decompress` refuses, in this order per point: the spare flag bit
   (bit 254), `x ≥ p`, the identity with the sign set, an x with no y. It also refuses a scalar word `≥ r`, an
   out-of-range pairing limb, and a wrong length. `[MEASURED]` A sampled test shows that whatever `decompress`
   accepts, `compress` writes back byte for byte, so no proof has two compressed forms. Please check the
   argument, not only the sample.
2. **Malleability upstream.** The pinned `barretenberg-rs` already rejects a scalar `≥ r`, `x + p` and `y + p`
   ("Non-canonical proof element"). **Not tested:** whether it enforces the pairing-limb ranges (`lo < 2¹³⁶`,
   `hi < 2¹²⁰`). It needs a non-zero pairing object, and AGC's circuit always has the all-zero default. Is a
   non-zero object reachable by a malicious prover? (If the circuit does not constrain the 8 public words to the
   default, a prover could pick another *valid* accumulator. That would be prover-chosen variation, not
   third-party malleability, but it does give one statement several transaction ids.)
3. **The transcript sees only upstream bytes.** `decompress` returns the exact `bb` byte string; `vbench`'s
   `decode_then_verify` hands the verifier `decompress`'s output and the harness never passes it the compressed
   form (its other calls, the baseline and the leniency probe, use uncompressed upstream-format bytes); a rejected
   row makes zero verifier calls. Confirm nothing else in a node could feed the compressed form to the verifier.
4. **Assumptions the codec leans on, stated so they can be broken:** BN254's G1 has cofactor 1, so every point on
   `y² = x³ + 3` is in the prime-order group and no subgroup check exists (`[READ]` standard); no finite point has
   `y = 0` (`−3` is not a cube mod p, checked in a test), so the sign bit is unambiguous; `3` is not a square mod
   p (checked), so the all-zero word is free to mean the identity; the layout is `[READ]` from the generated
   verifier at the pin, and every one of the 27 / 28 / 29 positions was confirmed on the curve on real proofs.
5. **Not constant-time, on purpose:** a proof is public data.
6. **Two implementations agree:** `../archive/experiments/noir-proof-size/codec_xcheck.py` (pure Python) and the Rust codec produce
   identical bytes at 2¹⁴, 2¹⁵ and 2¹⁶. Both were written by the same author.
7. **Transaction id.** Whatever the id hashes, it should hash the canonical compressed form (or the nullifier).
   That is Story 2.6's decision; the codec makes either safe.

### 9.1 Heiko's review, 2026-09-27

`[REVIEW]` `∎` for what is stated; **I do not certify anything, and I-9 (G7) is unchanged.** Every result below is
relative to the assumptions named in H-5, the pinned `bb 5.0.0-nightly.20260522` and `barretenberg-rs` (`toolchain/pins.env`),
and the bench circuit at 2¹⁴, 2¹⁵ and 2¹⁶ (`b1`, `b4`, `b16`), not the real payment circuit (Story 2.4). I ran the code
rather than trust §9: `cargo test --release --locked -- --include-ignored` in `vbench` (13 unit tests and the 2 real-proof
tests, all pass), and the probes below, on the same loaded laptop. **1,686 calls to the real verifier.** The probe is
`../archive/experiments/noir-proof-size/vbench/examples/heiko_probe.rs`: `cd archive/experiments/noir-proof-size/vbench && cargo run --release --locked --example heiko_probe`.

**H-1 · Canonicity: one proof, one encoding. CLOSED.** `codec.rs:56-64` states the argument; I checked it per word class
against `compress` (250-290) and `decompress` (297-353), and it holds:
- *Pairing words and scalars* are copied byte for byte in both directions and accepted only when in range, so
  `compress ∘ decompress` is the identity on them.
- *A point word* is accepted only if bit 254 is clear (line 322), `x < p` (329: `from_bigint` returns `None` for `x ≥ p`),
  and it is the identity only as the all-zero word with the sign clear (330-334). Otherwise the decoder computes the
  root `y` of `x³ + 3` and negates it until its parity equals the sign bit (339-341). So an accepted word is exactly
  `(x, sign)` with `x` reduced, and `compress` rebuilds the same word from `(x, y)`: the same `x`, bit 255 set iff `y` is
  odd, bit 254 clear. The map is injective because the decoder refuses every word that `compress` would not write.
- **What is load-bearing.** The scalar and pairing-limb checks are *redundant* with upstream (H-2): those words are handed
  to `bb` verbatim, and `bb` refuses their aliases itself. The checks that make the encoding injective are the ones on
  **point words**, because upstream never sees the compressed form: the spare bit, `x ≥ p`, identity-with-sign, and sign
  fixed by parity. Drop any one and two compressed words decode to one proof. All four are present and tested.
- *Measured, beyond the write-up's samples.* **Every** single-bit flip of the compressed proof, at all three sizes
  (57,088 / 59,904 / 62,720 flips): whatever `decompress` accepts (52,137 / 54,789 / 57,447), `compress` writes back
  exactly the flipped input; **0 violations**. Every single-bit flip of the uncompressed proof (64,000 / 67,072 / 70,144):
  whatever `compress` accepts, `decompress` restores exactly; **0 violations**. 3,345 / 3,510 / 3,675 boundary-word
  substitutions at every position (`0`, `1`, `r−1`, `r`, `r+1`, `p−1`, `p`, `p+1`, all-ones, sign only, spare only,
  `x=1` with sign, `p−1` with sign, `2¹³⁶`, `2¹²⁰`): **0 violations**. A sample is not a proof; the argument above is.
- *Hardening, low.* `codec.rs:342` guards the invariant that makes the sign unambiguous (`y ≠ 0`) with a `debug_assert!`,
  which `--release` removes. It cannot fire, by H-5, but the codec's safety then rests on a number-theoretic fact stated only
  in a comment and a test. Make it a real `NotOnCurve` return: it costs nothing. Not a defect; a cheap belt.

**H-2 · Malleability upstream, measured. CLOSED for the proof bytes.** On the pin, **every byte of a valid proof is bound**:
- negating any finite point (`y → p − y`): **rejected 27 / 28 / 29 of 27 / 28 / 29**; replacing any finite point with `2G`:
  **rejected 27 / 28 / 29**; adding 1 to any scalar word: **rejected 188 / 198 / 208** (so no point, in particular neither of
  the last two, Shplonk Q and the KZG quotient, and no scalar, is left unchecked by the verifier);
- the aliases `x + p`, `y + p` (27 / 28 / 29 each) and `scalar + r` (188 / 198 / 208) are **refused by name**:
  `Non-canonical proof element: value >= field modulus`. So the write-up's claim holds at every position, not one;
- public inputs: `input + r` (5 / 20 / 80 words) is refused, `Non-canonical public input: value >= field modulus`,
  and one word too many or too few is refused, `num_public_inputs mismatch with VK`. That answers Story 2.6's deferred
  public-input question **on this pin**: re-run the probe on any pin change.
Nothing here shows a third party can turn one valid proof into another. It is a structured probe, not a proof of
non-malleability of UltraHonk, which is upstream's claim to make.

**H-3 · The pairing object. `[OPEN — upstream; does not gate this codec]`.** Measured: setting any of the 8 pairing words to
`1` (in range) or to one past its bound is **rejected in 16 of 16 cases at each size**. So a *third party* cannot change
them, whether or not the verifier range-checks the limbs: they are public inputs (the vk's public-input count includes
them) and sit in the transcript. **Not settled: whether a malicious *prover* can choose a non-default *valid* accumulator**
(a pair of the form `(k·G₁, k·[τ]₁)`, in whichever orientation the pairing check uses, is valid for any `k`, since the SRS points are public). I cannot test it from outside: it needs a
prover with a modified witness, and I cannot read `bb`'s source from here. What it would cost: one statement with many proofs,
all made by the payer. That is the same class as the prover's ordinary zero-knowledge randomness (H-7), and the nullifier,
not the transaction id, is what stops a double spend, so I do not think it gates adoption. **It is a question for G7 about
`bb`:** is the default object constrained to constants in the circuit? Until answered, the codec copies whatever in-range
object the prover wrote, and stays injective on it.
✅ **2026-09-27: closed by construction (D-33 item 2).** The object is no longer sent: `compress` refuses a proof whose object is not
all zero, and `decompress` writes the all-zero default in its place, so whatever a prover chose, the verifier is handed zeros. The
question about `bb` is not answered; it no longer matters to AGC. (Recorded in the review session with Jean and Ege; the codec test
`the_pairing_object_is_not_sent_and_is_always_zero` holds it.)

**H-4 · The transcript sees only upstream bytes. CLOSED for the codec; five requirements pass to Stories 2.6 and 3.3.**
`decompress` returns the exact `bb` byte string and calls no verifier; `decode_then_verify` (`main.rs`) is the only path,
and a refused row makes zero verifier calls. That is all a codec can guarantee. The node does not exist yet, so what follows
are **requirements on it, not defects**:
- **R1.** The only path from the wire to `bb` is `decompress`'s output. No code path hands `bb` the compressed form.
- **R2.** `log_n` comes from the **frozen verification key** (its first word), never from the transaction's length. The
  codec accepts `log_n` from 2 to 25 and `compressed_bytes` differs at each, so a length-derived `log_n` lets a sender pick
  the layout.
- **R3.** Anything hashed for identity (H-7) hashes the **compressed canonical bytes**, never the decompressed ones.
- **R4.** Order the checks cheapest first: the public fee against the floor (Story 1.7), the length, the decode
  (0.34-0.7 ms, 8-13% of a verify), then the verify (several milliseconds, `design.md` §9). A transaction that decodes but fails costs decode +
  verify; that is the same asymmetry an uncompressed flood has today, plus ~10%.
- **R5.** Story 2.6 and Story 3.3 share **one** codec (D-23 item 7): the same crate, the same pins. Two implementations of a
  wire format is the drift `docs/design.md` §9 already warns about, and a wire format cannot be patched after genesis.

**H-5 · The assumptions, argued, not only checked. CLOSED.** All three follow from one fact: **G1 = E(F_p) has prime order
`r`**, so `r` is odd and `r ≠ 3` (`ark-bn254` 0.5.0, `g1.rs:20-21`, `COFACTOR = 1`, `[READ]`; the codec's test pins `r`).
(a) *Cofactor 1:* every point on `y² = x³ + 3` is in the group, so no subgroup check exists. (b) *No point with `y = 0`:*
such a point has order 2, and `r` is odd. (c) *No point with `x = 0`:* `(0, ±√3)` would have order 3 (inflection points of
`y² = x³ + b`), and `r ≠ 3`; so `3` is not a square mod `p`, and the all-zero word is free to mean the identity. The
tests check (b) and (c) numerically; the group order proves them. **Assumption to break if it ever moves:** a different
curve (a pairing-friendly upgrade) voids all three, and the codec must be re-derived.

**H-6 · Two implementations by one author. CLOSED, with a correction to the framing.** `codec_xcheck.py` and the Rust codec
agree, but they share an author and a reading of the spec, so that agreement is weak evidence. What is strong is that the two
things a wrong reading could get wrong were checked **against upstream itself**: the layout (regenerated from the pinned
`bb`'s Solidity verifier by the second review pass, and confirmed by real proofs round-tripping and verifying at three sizes,
with every one of the 27 / 28 / 29 point positions on the curve) and the canonicity rules (H-2: `bb` refuses every alias the
codec refuses). The independent implementation that matters is `bb`.

⚠️ **TWO DOCUMENTS DEFINE "H-7" AND THIS IS NOT THE ONE MOST CITATIONS MEAN (D-86 §9, 2026-10-09).** [`fees.md`](../fees.md) §291 defines a **different** H-7 — *the rational block template*, threshold 1.0. ⛔ **And neither H-7 says "the proof bytes are outside the header hash"**, which is the proposition H-7 was cited for in D-41 item 2, D-82, D-85, `design.md` §10 and `agc_block/mod.rs`. That proposition's real source is **D-41 item 2's own cost/benefit judgement**, and ✅ **D-86 REVERSED it: `body_root` now chains the transaction id below, so the proof bytes ARE bound.** ⭐ **This paragraph is a transaction-id rule and nothing more.**

**H-7 · Transaction id. CLOSED as advice for Story 2.6; its consequence REVERSED for blocks by D-86 (Story 2.6d).** Hash the compressed canonical bytes and the public inputs under a
domain tag (invariant H-1), or use the nullifier. **But note what it names.** A payer can always make many different
valid proofs of one statement (zero-knowledge randomness), so an id derived from the proof identifies a *transmission*, not a
*payment*. ⭐ **Since D-86 that is exactly the property a block's `body_root` wants: it chains this id, so a proof-variant is a different block that needs fresh proof of work** (no header field was added; `transaction_id`'s doc comment says so deliberately). The double-spend guard is the nullifier set, and a wallet keys a payment by its output commitment. Mempool relay by
id (`design.md` §9) is only as good as that: two variants of one spend get two ids, and consensus must resolve them by the
nullifier, first seen.

**Verdict.** **No flaw found in the codec; not certified. Nothing in the codec is open. One question about `bb` is open
(H-3) and does not gate adoption; five requirements (R1-R5) pass to Stories 2.6 and 3.3; one low hardening (H-1, `y ≠ 0`
as a real check) is recommended.** Adopting compression is the founder's decision (D-23), and the budget's unit and the
pairing-object question (D-23 item 5) are his, not mine.
✅ **2026-09-27, D-33:** The founder adopted compression and the pairing-object drop, set "8 KB" at 8,000 B and the ceiling at 2¹⁴. H-1's
`y ≠ 0` is now a real check in `decompress`. H-3 is closed by construction (above).

