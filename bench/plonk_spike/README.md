# bench/plonk_spike: AGC's real payment circuit under a maintained PLONK prover (2026-11-06)

The founder asked for this measurement: privacy kept, size first (road-to-genesis step 5 led here; `bench/note_merge_pricing/` is the first half). **A dated record, not a decision and not AGC code.** `[CANDIDATE]`: no under-constraint review, no attack, a TEST setup (`unsafekzg`), and nothing clears I-9. Choosing this would reopen D-22 and is the founder's (P5).

## What this is
`circuit.go` is a port of `circuits/payment/src/main.nr` to gnark v0.14.0 (PLONK over BN254): same 12 public inputs, same checks, same range checks on every typed integer. `hash.go` is bb's Poseidon2 (width 4, constants from Barretenberg's `poseidon2_params.hpp`) and AGC's tagged sponge. `main.go` builds one spend natively and also writes it as a Noir `Prover.toml`, so one witness runs through both stacks.

## How faithful, `[MEASURED]`
- `node(6,7)` equals README section 3.4's known answer, the value the node checks `bb` against.
- The live Noir circuit (its vk matches the committed sha256) accepts the spend built here, so the two agree on every hash and public value.
- **14 of 14 parity cases match** (`results/parity.txt`): the honest spend passes both; owed +/-1, a minting output, wrong root, sibling, key, nullifier, a lying age, city 65,536, k above 2^64, index 2^40, a flipped ciphertext byte and tag byte fail both. Parity on 14 cases is not soundness. A proof also fails verification under a tampered `owed`.

## Results, `[MEASURED]`, this laptop (i5-1135G7, 4 cores/8 threads), median of 3, interleaved, load 1-6. Raw: `results/interleaved_raw.txt`
| | `bb` (live) | gnark PLONK | `bb` 2-in-2-out | gnark 2-in-2-out |
|---|---|---|---|---|
| gates / constraints | 7,310 | 48,312 (2^16 domain) | 10,736 | 84,731 (2^17) |
| proof on the wire | 6,528 B | **520 B** | 6,912 B `[DERIVED]` | **520 B** |
| transaction (+ today's 392 B, or 434 B for 2-in) | 6,920 B | **912 B** | ~7,346 B | **954 B** |
| prove, 1 thread | 1.12 s | 18.0 s | 1.59 s | 34.6 s |
| prove, 4 threads | 0.47 s | 4.81 s | 0.69 s | 9.19 s |
| peak memory | 21-30 MB | 165-176 MB | 26-34 MB | 345-349 MB |

gnark's wall times include reading its keys (0.6 s at 4 threads, 2.6 s at 1). `pk` 4.2 MB, circuit file 1.0 MB, vk 34 KB. Verify, in-process: **4.1-5.3 ms** (20 runs, three samples), against `bb`'s measured 3.0-4.0 ms in the harness. A `std/rangecheck` variant (`METHOD=log`) has fewer constraints (45,668), adds 64 B to the proof and is no faster, so it is not worth it.

## What was NOT done
No phone figure for either prover (Story 3.6). No real setup: BN254 KZG could plausibly reuse the Ignition points `bb` uses, unverified. The node is Rust and gnark is Go, so a verifier port or FFI is unpriced, and so is the wallet's prover. gnark's encoding has not been checked for one-proof-one-encoding (D-86 binds proof bytes), and its bug history has not been read. Poseidon2 gates were not hand-tuned, but about 720 per permutation looks like the floor and 2^15 needs under ~560, so it stays at 2^16 `[ESTIMATE]`.

## Re-run
Go 1.24 and the pinned nargo/bb. `go build -o spike . && ./spike kat`, `./spike setup pay bin <dir>`, `METHOD=bin GOMAXPROCS=4 ./spike prove pay <dir>`, `./spike verify pay <dir>`, `./spike neg <dir>`, `./spike toml <noir-dir>`. Set `AGC_REPO` when running outside this directory. Do not commit keys.

## Phone, Samsung Galaxy A36 (SM-A366B), 2026-11-06 `[MEASURED]`
Snapdragon 6 Gen 3 (4 x 1.8 + 4 x 2.4 GHz), 5.5 GB RAM, Android 16. Command-line run through `adb`, not inside an app; both provers pinned to the same witnesses as above. Median of 5, interleaved (`phone_measure.sh`, raw in `results/phone_a36_raw.txt`). D-18 names a 3-4 year old Pixel 6a / Galaxy A54 class; **this one is newer**, so read it as a good mid-range phone, not the floor.

| | `bb` today | gnark PLONK | `bb` 2-in-2-out | gnark 2-in-2-out |
|---|---|---|---|---|
| prove, 1 thread (wall) | 0.70 s | **8.7 s** | 0.92 s | **17.1 s** |
| prove, 4 threads | 0.36 s | **2.48 s** | 0.47 s | **4.82 s** |
| prove, 8 threads | 0.37 s | **2.48 s** | 0.51 s | **4.87 s** |
| peak memory (8 threads) | 27 MB | **158 MB** | 34 MB | **344 MB** |
| proof on the wire | 6,528 B | 520 B | 6,912 B | 520 B |

Wall time includes key loading (gnark 0.35-0.64 s at 4+ threads, 1.2-2.4 s at 1 thread), so a wallet that keeps its keys in memory saves that. 40 back-to-back `bb` proofs held 0.38-0.41 s and 25 gnark proofs 2.49-2.61 s: **no throttling in ~2 minutes**. Verify on the phone: gnark 2.5-5.0 ms in process; `bb` CLI 40 ms including process start, not comparable.

The phone was faster than the laptop's numbers above (`bb` 1.12 s and gnark 18 s on one thread): the laptop was shared and noisy. The ratio is the figure to trust: **gnark proves about 12x slower than `bb` on one thread and about 6.7x slower at 4-8 threads**, in both places.

Not measured: an app (UI thread, background-process limits, Android's memory killer), a cold or hot phone, battery cost, a phone at the low end (a 3-4 year old A-series), a prover that has been optimised for gnark, or the 3-year-old 4 GB phones that make up much of the real floor. 344 MB for a merge is real on a 4 GB device.

## Groth16 on the same circuit, 2026-11-06 `[MEASURED]`, test setup (`groth16.Setup`, whose secret is known)
`groth16.go`, the same `Define()`. **16,745 constraints (2-in-2-out: 28,713), proof 164 B as gnark writes it** (128 B of curve points; the rest is its length and commitment fields, so about 128 B on a fixed wire format `[DERIVED]`). Transaction 556 B with today's 392 B.

| Galaxy A36, median of 5 | prove only | wall, with key load | peak memory |
|---|---|---|---|
| payment, 4 threads | 0.24 s | 1.13 s | 49 MB |
| payment, 1 thread | 0.86 s | 3.75 s | 41 MB |
| 2-in-2-out, 4 threads | 0.36 s | 1.69 s | 70 MB |

Verify 1.5-2.8 ms on the phone. Raw: `results/phone_a36_groth16_raw.txt`. Keys load slowly from gnark's format; a wallet keeps them in memory or uses the raw form, not measured. **Foreclosed today by design section 3.3 (a per-circuit setup whose secret mints undetectably under private amounts). Measured so the price of that rule is known; this is not a proposal to lift it.**

## Added 2026-11-06: gnark v0.16.4, Aztec's real setup, slow cores
`go.mod` now pins gnark v0.16.4 (Go 1.26). Constraints and the 520 B proof are unchanged; parity still 14 of 14. `aztec_srs.go` builds the setup from the pinned `bn254_g1.dat` and `bn254_g2.dat` (`SRS=aztec ./spike setup ...`): curve, subgroup and pairing checks pass and the proof verifies. `mutate` and `prefix` probe encodings (`results/malleability_plonk*.txt`). `results/phone_a36_lowend_cores.txt` pins all three provers to the A36's 4 x 1.8 GHz cores: `bb` 1.33 s, PLONK 13.9 s, Groth16 6.0 s (1.74 s prove). The decision record is `archive/research/technical-proof-system-choice-for-agc-payments-2026-11-06/research.md`.
