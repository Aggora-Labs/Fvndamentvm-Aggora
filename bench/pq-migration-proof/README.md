# [RESEARCH-GRADE] A hash-based migration proof, measured (Story 24.2, D-845)

**A prototype that exists to be measured.** Not audited (I-9), `[CANDIDATE]`, wired to nothing. It does not make AGC
quantum-safe, and neither would a finished version of it by itself (D-844). Candidate B is **not zero-knowledge**: its proof
publishes `sk`, so it must never be given a real key. Results: [`RESULTS.md`](RESULTS.md).

## The statement

"I know `sk` such that `pk = H(TAG_PK, sk)`, a note `H(TAG_NOTE, pk, amount, r, stamp)` is a leaf of a depth-40 tree with a
given root through a path of `H(TAG_NODE, left, right)`, and `nullifier = H(TAG_NULLIFIER, sk, note)`."
Public: `root`, `nullifier`. Tags and tree: `circuits/plonk/REGISTRY.md` sections 2 and 3. 44 Poseidon2 permutations.
The witness is a reproducible test value in a real depth-40 tree (`src/statement.rs`).

## The two candidates

| | A | B |
|---|---|---|
| Library | Plonky3 `=0.8.0` (`p3-batch-stark`, `p3-lookup`, `p3-fri` `HidingFriPcs`) | Winterfell `=0.13.1` |
| Trace field | Goldilocks (64-bit), challenges in its degree-2 extension | BN254 scalar field (254-bit), no extension |
| Poseidon2 | non-native: 16 limbs of 16 bits, `x*y+z = q*p+r`, LogUp range checks | native: one row a round |
| Hash of the commitments | Keccak-256 | Blake3-256 |
| FRI | blowup 8, 33 queries, 16 bits query grinding, 16 bits batching grinding, arity 8 | blowup 8, 33 queries, 16 bits grinding, folding 8 |
| Zero-knowledge | yes (`a`); `a-nozk` is the same constraints without it, for comparison (its lookup columns pack differently: 24 against 14) | **no** |

**Why these libraries.** Plonky3 has a hiding PCS, lookups and a small field, which candidate A needs. Its STARK requires a
trace field that fits in 64 bits (`Val: PrimeField64`), so it cannot run candidate B. Winterfell's STARK field is a trait:
`src/b/field.rs` wraps `ark-bn254`'s `Fr` in it and writes no field arithmetic of its own. Winterfell was not used for A
because it caps the trace at 255 columns and has no hiding mode.

**What is written by hand here:** the two AIRs and their trace generators, the field wrapper, the sampling of a BN254
challenge from random bytes (rejection sampling) and a 256-bit exponent type. No proof system, hash, commitment or field
arithmetic. The Poseidon2 constants are compiled from `poseidon2/src/constants.rs`; every public input and known answer
comes from `agc_poseidon2::hash`.

## Versions

Pinned in `Cargo.toml` and `Cargo.lock`: `p3-*` 0.8.0, `winterfell` / `winter-math` / `winter-utils` 0.13.1, `ark-bn254`
and `ark-ff` 0.5.0, `bincode` 1.3.3 (candidate A's proof encoding; fixed-width integers). Measured with rustc 1.95.0.
`.cargo/config.toml` builds with `target-cpu=native`, so build on the machine that measures.

## Re-run

Fetch the crates once (`cargo fetch --locked`); nothing uses the network at run time. From this directory
(on server also `CARGO_BUILD_JOBS=4 TMPDIR=~/scratch-tmp`):

```
cargo check --release --locked --tests
cargo test  --release --locked story_24_2_        # the known answers and the refusals (about a minute)
./measure.sh a                                    # candidate A, zero-knowledge
./measure.sh b                                    # candidate B
./measure.sh a-nozk                               # candidate A without hiding (comparison only)
```

Needs `/usr/bin/time` and `taskset`. Candidate A (zero-knowledge) peaks near 3.3 GB of memory.

**Output shape.** `results/<host>-<candidate>.txt`: the machine, the commit and a digest of the sources; one `run` line per
run (3 on all cores, 3 pinned to one core) with `setup_ms`, `trace_ms`, `prove_ms`, `verify_ms` (the median of 11
verifications from the proof bytes, decoding included), `proof_bytes`, `peak_rss_kb`; the trace shape and the library's own security
estimate; then `summary` lines with median, min and max.

## The laptop row (main machine)

On the laptop, plugged in and otherwise idle:

```
cd bench/pq-migration-proof && cargo fetch --locked && ./measure.sh a && ./measure.sh b
```

Copy the `summary` lines into the laptop rows of `RESULTS.md`, commit the two `results/<host>-*.txt` files, and check their
`sources_sha256` is the one `RESULTS.md` names (DW-1406).
