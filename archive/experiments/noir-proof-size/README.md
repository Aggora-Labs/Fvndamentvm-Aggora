# Proof size: the same payment under every proof mode, 2026-09-24 (Q-C5)

> **Archived: `vbench/` no longer builds.** It depends on the crate `proof-codec/`, which left the project with the
> Noir proof stack when the payment moved to PLONK. The sources, scripts and measurements stay here as the record of
> what was tried. The live verifier is [`plonk-verifier/`](../../../plonk-verifier/).

**Why this exists.** The transaction is ~15 KB and 14,656 B of it is the proof (`../noir_cost/`).
Bytes, not compute, limit AGC's throughput (`docs/design.md` §9). The founder asked whether a transaction
could come down to Monero's ~2 KB. This measures every way the pinned prover can shape the proof,
plus the one older prover that makes ~2 KB proofs. The analysis is in
[`../../docs/research/spike-proof-size.md`](../../../docs/research/spike-proof-size.md).

✅ **Outcome: D-22 (founder, 2026-09-24).** The payment proof uses the Keccak transcript (`evm` target, §1).
✅ **Story 1.19 (§4): compressed curve points, reviewed by Heiko and adopted by D-33 (founder, 2026-09-27), with the pairing object not sent:**
6,880 B of proof at 2¹⁴ (7,136 B when §4 was measured, with the object still sent).

⛔ **These are measurements, not a design.** Same laptop as `../noir_cost/` (Intel i5-1135G7, 4 cores
/ 8 threads, 15 GB, no GPU). ⚠️ **The machine was heavily loaded throughout** (load average 16–19:
a Tari test build at ~500% CPU and a VM). **Byte sizes are exact and repeatable. Times are only good as
ratios between rows run together.** The clean-machine baseline is `docs/research/spike-tari.md` S-3 (5.9 ms
per verify).

**Circuit:** `../noir_cost/gen.py`, unchanged: ownership, input note, depth-32 Merkle membership,
nullifier, `owed` from a public `k`, conservation, two output notes. Its public output
`owed = 58,377,194` matches `reference/phase1-math` for a 1 AGC coin at 12 months.

## 1. The pinned prover, every verifier target — `targets.sh B`

`nargo 1.0.0-beta.22`, `bb 5.0.0-nightly.20260522` (`toolchain/pins.env`). All of them are
UltraHonk over KZG/BN254 with the same universal setup. The targets differ only in the
Fiat–Shamir hash, whether zero knowledge is on, and how the proof is laid out.

| target | transcript hash | ZK | proof, B=1 | B=4 | B=16 | vk | prove (CPU-s, B=1) | RAM | verify |
|---|---|---|---|---|---|---|---|---|---|
| `noir-recursive` — the choice until D-22 | Poseidon2 | ✅ | **14,656 B** | — | 14,656 B | 3,680 B | 2.4 | 29 MB | PASS |
| `noir-recursive-no-zk` | Poseidon2 | ⛔ | 13,120 B | — | 13,120 B | 3,680 B | 2.1 | 23 MB | PASS |
| **`evm`** — **chosen, D-22** | **Keccak** | ✅ | **8,000 B** | **8,384 B** | **8,768 B** | 1,888 B | 2.4 | 31 MB | PASS |
| `evm-no-zk` | Keccak | ⛔ | 7,072 B | — | 7,776 B | 1,888 B | 2.1 | 23 MB | PASS |
| `noir-rollup` (IPA) | Poseidon2 | ✅ | 15,360 B | — | 15,360 B | 3,680 B | 9.5 | 32 MB | PASS, 0.42 s |
| `noir-rollup-no-zk` | Poseidon2 | ⛔ | 15,360 B | — | 15,360 B | 3,680 B | 9.4 | 32 MB | PASS |
| `starknet` | — | — | — | — | — | — | — | — | not in this build (Garaga off) |

`[MEASURED]` Circuit sizes: B=1 8,979 gates, B=4 19,305, B=16 60,612. Public inputs are 160 B per
payment, in a separate file, in every row.

📐 **Two things make today's proof large, and neither is the proof system:**
- **It is padded.** A Poseidon2 proof is built to be checked *inside another circuit*, so it is
  padded to a fixed maximum circuit size: 14,656 B at 9k gates and at 60k gates alike.
- **Its curve points are split into limbs** for in-circuit arithmetic (the vk is 3,680 B against
  1,888 B for the same circuit under Keccak).

**The Keccak proof is not padded.** It grows by exactly **384 B each time the circuit doubles:**
`proof = 2,624 + 384 × ⌈log₂ gates⌉` bytes, matching all three rows (2¹⁴ → 8,000, 2¹⁵ → 8,384,
2¹⁶ → 8,768). `[DERIVED from the three measured sizes]`

## 2. Verifying in-process, as the node would — `vbench/`

`barretenberg-rs 5.0.0-nightly.20260522` (the node's pinned library), `PipeBackend`, one thread,
one persistent `bb`. 300 verifies per case, two rounds, interleaved so both see the same load.

| target | round 0 | round 1 | tampered `owed` |
|---|---|---|---|
| `noir-recursive` (Poseidon2) | 25.5 ms | 27.6 ms | rejected |
| **`evm` (Keccak)** | **13.5 ms** | **13.6 ms** | rejected |

`[MEASURED, loaded machine]` **The Keccak proof verifies in about half the time.** On a clean machine
the Poseidon2 proof takes 5.9 ms (`docs/research/spike-tari.md` S-3). The same ratio would put Keccak near
3 ms. `[DERIVED — not measured clean]` The library takes the transcript hash as a setting
(`ProofSystemSettings.oracle_hash_type`), so the node needs no other change.

Run: `./targets.sh 1 && (cd vbench && cargo run --release -- ../b1 300)`, with the pinned `bb` on `PATH`.

## 3. UltraPlonk, the older prover — `plonk.sh B`

The pinned `bb` has only `ultra_honk`, `chonk` and `avm` (`bb prove --help-extended`). UltraPlonk was
deprecated from `bbup` 0.87.0. `plonk.sh` fetches the last compatible pair into `old/`, checks each
tarball's sha256, and ports the circuit (one API change: `poseidon2_permutation` takes the state
length as a second argument):

| | |
|---|---|
| `bb` | **0.82.2**, `barretenberg-amd64-linux.tar.gz`, sha256 `f813ffe3…` |
| `nargo` | **1.0.0-beta.3**, sha256 `6fabbfc2…` (the pair in Aztec's `bb-versions.json`) |

| B | gates | proof file | of which public inputs | **proof** | vk | prove (CPU-s) | RAM | verify | tampered `owed` |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 9,128 | 2,304 B | 160 B | **2,144 B** | 1,779 B | 7.2–7.5 | 150 MB | PASS | rejected |
| 16 | 63,011 | 4,704 B | 2,560 B | **2,144 B** | 1,779 B | 27.6 | 556 MB | PASS | rejected |

`[MEASURED]` **The proof itself is 2,144 B at any circuit size.** The file carries the public inputs in
front of it. Run twice, at 17:08 and 17:16, with identical sizes.

Proving against today's UltraHonk at B=1, run under the same load: **~3× the CPU and ~5× the
memory** (7.2–7.5 CPU-s / 150 MB against 2.4 CPU-s / 30 MB).

`[READ]` The prover blinds its witness polynomials "for Honest-Verifier Zero Knowledge"
(`barretenberg/cpp/src/barretenberg/plonk/proof_system/prover/prover.cpp`, lines 150–205, at
`aztec-packages v0.82.2`). **That is what the code intends. It has not been reviewed here.**

## 4. Compressed curve points — Story 1.19 — now `proof-codec/src/lib.rs`

> **Moved (Story 13.6, D-217): the codec is consensus code and no longer lives under `bench/`.** It is the crate `agc-proof-codec` in
> `proof-codec/`, which `tari_core`, the wallet and the payment harness depend on directly; `vbench` depends on it and
> re-exports it as `vbench::codec`, and remains a measurement tool. The move changed no byte and no reason string (the golden vectors in
> `proof-codec/tests/golden_codec.rs` were committed from the unmodified tree); the text below is Story 1.19's record and its `vbench/`
> paths for the codec now read `proof-codec/`.

✅ **Adopted by D-33 (2026-09-27), and changed by it: the 8-word pairing object is no longer sent** (`compress` requires it to be zero,
`decompress` writes zeros back), and `y ≠ 0` is a real check. **The tables below are Story 1.19's run, with the object sent**; subtract 256 B
from each compressed size for the wire form now (`cargo run --release -- ../b1 300` prints the current figures). Research-grade; I-9 stands. The proof is
untouched: D-22's `evm` target, zero-knowledge on. **The wallet compresses; the node decompresses before
verifying**, so `barretenberg-rs` is handed exactly the bytes `bb` wrote (`decompress` returns them, and the
harness never passes the compressed form to the verifier).

**The encoding.** Each of the proof's G1 points is 64 B upstream (x, then y). It becomes **one 32-byte word**:
x in bits 253..0, **bit 255 = y is odd**, **bit 254 = spare, must be 0** (`p < 2²⁵⁴`, so a canonical x never
reaches either). **The identity is 32 zero bytes**: upstream sends `(0, 0)`, and `x = 0` is not on the curve
(3 is not a square mod p), so no finite point shares that word. Every other word of the proof is copied.
The layout is `[READ]` from `bb write_solidity_verifier -t evm` (`loadProof`), pinned to `bb 5.0.0-nightly.20260522`:
8 pairing-object words, then 10 points, then scalars, 2 points, `log_n − 1` Gemini folds, scalars, 2 points:
`82 + 12·log_n` words, `13 + log_n` points. All 27 / 28 / 29 point positions decode to points on the curve.

| circuit | `log_n` | proof (upstream) | **compressed `[MEASURED]`** | saved | + ~352 B rest `[DERIVED]` | against D-18's ≤ 8,000 B |
|---|---|---|---|---|---|---|
| B=1, 8,979 gates | 14 | 8,000 B | **7,136 B** | 864 B | **7,488 B** | ✅ within, 512 B to spare |
| B=4, 19,305 gates | 15 | 8,384 B | **7,488 B** | 896 B | **7,840 B** | ✅ within, **160 B** to spare |
| B=16, 60,612 gates | 16 | 8,768 B | **7,840 B** | 928 B | **8,192 B** | ❌ **a miss, by 192 B** |

Round trip at all three: compress, decompress, **byte-identical to `bb`'s proof**, and verifies in-process
with the pinned `barretenberg-rs` (`oracle_hash_type = "keccak"`). `codec_xcheck.py`, an independent
pure-Python implementation, produces the same compressed bytes and decodes them back to the same proof.
**The `~352 B` is carried from `design.md` §9 and is not measured**: the real transaction is not built. It is
the number that decides whether 2¹⁵ holds (160 B of slack). **The story counts 1 KB as 1,000 B** (8,352 B is
"a miss by ~0.35 KB"); if 8 KB meant 8,192 B, the 2¹⁶ row would land exactly on the budget.

**Gate ceiling for Story 2.4** `[RECOMMENDED]`: the frozen verification key's **`log_circuit_size` ≤ 15**
(the vk's first word), which is **≤ 32,768 gates**. `[MEASURED]` where `log_n` steps: 15,864 gates → 14;
19,305 and 29,633 → 15; 33,074 and 60,612 → 16. `bb gates` counts rows before its own fixed overhead, so a raw
count just under 32,768 is not proof of 15: **read the vk.** At 2¹⁵ only 512 B of the transaction may be
non-proof (352 B derived).

**Decode cost** `[MEASURED, machine below]`: **0.34–0.45 ms per proof** (27–29 square roots), against 3.4–4.7 ms
to verify: about **10%** on top of a verify. `[DERIVED]` At 386 tx/s (1B wallets) that is ~0.13 core for
decoding and ~1.3 for verifying. Compressing takes ~10 µs.

**Every matrix row is refused before verification, each for its own reason** (the run counts verifier calls: 0
for every rejected row) — `x ≥ p` (`x-not-reduced`), an x with no y (`not-on-curve`), a stray flag bit
(`stray-flag-bits`), the identity with the sign set (`infinity-with-sign`) — plus three beyond the matrix
(`scalar-not-reduced`, `pairing-limb-out-of-range`, `wrong-length`). **A flipped sign bit decodes to the other
point and the proof fails to verify**, and so does a tampered `owed`. Tests (`cargo test --release --locked` in `proof-codec/`:
13 unit tests and the golden vectors, plus `committed_proofs_round_trip` on the three real proofs in `vbench/tests/fixtures/`, copies of `proof-codec/tests/fixtures/`)
include independent k·G vectors from a separate bignum implementation; the boundaries of the scalar bound (`r − 1`
in, `r` and above out) and of every pairing limb, in both directions; a sampled proof that *whatever the decoder
accepts, the encoder writes back unchanged* (so no proof has two compressed forms), over every point, every pairing
word and every 7th scalar; and the written canonicity argument is in the codec's module notes (`proof-codec/src/lib.rs`). `codec_mutants.py`
breaks the decoder seven ways in a scratch copy (each pairing and scalar bound, `compress` skipping the pairing
check, a layout word moved between groups), **and every one is caught by a test**. The layout mutant is caught
only by the committed real proofs, which is why they are there.

**What the pinned verifier itself does with non-canonical bytes** (`vbench`, "upstream leniency probe"):
a scalar word + r, x + p and y + p are all **rejected by `barretenberg-rs`** ("Non-canonical proof element"), so
upstream already closes those; the codec's `scalar-not-reduced` check is redundant with it and only makes the
refusal early and named. **Not tested: the pairing-limb alias** (`lo + 2¹³⁶`, `hi − 1`), which needs a proof with
a non-zero pairing object.

📐 **Found on the way `[MEASURED]`: the first 8 words of every proof (256 B, the pairing-point object) are
all zero** at 2¹⁴, 2¹⁵ and 2¹⁶, because AGC's circuit verifies no proof inside itself. They carry no
information, and they are part of the proof `bb` verifies (the node would re-insert 8 zero words before
verifying). **Dropping them is a change to the proof's bytes other than point compression, which Story 1.19 lists
as `Ask First`, so it is NOT done here.** `[CANDIDATE, DERIVED]` If it were: 6,880 / 7,232 / 7,584 B of proof,
**7,232 / 7,584 / 7,936 B** of transaction, and **2¹⁶ would fit (64 B to spare)**.

**Machine and load.** Intel i5-1135G7 (4 cores / 8 threads, 15 GB), one thread, `bb 5.0.0-nightly.20260522`. Load
average (1/5/15 min, `/proc/loadavg` read at the start and end of each run, as `vbench` prints it) **2.1–2.7** in
the runs reported above; the cause (a `qemu` VM at ~90% of one core, and other Claude sessions) is hand-reported,
not captured. A re-run during review, at load average 5–6, gave the same bytes and decode at 8–12% of a verify.
Byte sizes are exact. Times are only good as ratios between rows run together. In the same runs the Poseidon2
`noir-recursive` proof verified in 7.7–10.8 ms against 3.4–4.8 ms for Keccak (~2.2×, as in §2).

**Run** (needs `targets.sh 1`, `4`, `16` first; `bb` on `PATH`):

```
cd vbench
cargo test --release --locked                # 13 unit tests + the committed real proofs, no bb needed
cargo test --release --locked -- --include-ignored    # + the fresh targets.sh proofs at 2^14, 2^15, 2^16
cargo run --release --locked -- ../b1 300    # also ../b4, ../b16: the matrix, the probe, the timing (asserts every claim)
cd .. && ./codec_xcheck.py                   # the independent Python implementation, point rows and the real proofs
./codec_mutants.py                           # the decoder broken seven ways; every line must say KILLED
```

`proof-codec/` depends on `ark-bn254 =0.5.0` and `ark-ff =0.5.0` (BN254's base field and one square root; `vbench` reaches them only through it). **`proof-codec/Cargo.lock`
is committed** (it was git-ignored until Story 1.19's review), so `--locked` reproduces the transitive versions too.
`tests/fixtures/2_14.proof`, `2_15.proof` and `2_16.proof` are `out_evm/proof` from `targets.sh 1`, `4` and `16`;
**refresh them, and run the `--include-ignored` test, whenever `toolchain/pins.env` moves `bb`**, since a new `bb` can
move the layout. **Story 2.6 (node) and Story 3.3 (wallet) must share this one implementation**, and pin the same versions.

## ⬜ Not measured

- ⬜ **In-process UltraPlonk verification.** `barretenberg-rs 5.x` has no UltraPlonk. The CLI verify
  (0.07–0.08 s) is mostly process start-up.
- ⬜ **Any time on a clean machine,** and **any time on a phone** (Q-C6).
- ⬜ **The real AGC circuit.** It adds domain tags, the roster bound and the ciphertext hash (§3.4),
  so it may reach 2¹⁵ gates, which is +384 B under Keccak and no change under UltraPlonk (§4 gives the compressed sizes).
- ⬜ **The rest of the transaction** (~352 B, `[DERIVED]`): nothing builds it yet, and §4's ceiling depends on it.
- ⬜ **Whether the native verifier enforces the pairing-limb ranges** (§4): needs a proof with a non-zero pairing object.
- ⛔ **None of this touches `I-9`.** Every prover here is pre-release.
