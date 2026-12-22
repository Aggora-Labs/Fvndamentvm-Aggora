# bench/note_tree_depth: what a deeper note tree costs (2026-10-25)

The measurements behind [`docs/research/transaction-constraint-future.md`](../../docs/research/transaction-constraint-future.md) §2.3 (Jawad) and
§2.4's hash timing (Heiko). **A dated record, not a decision, and not a soundness claim:** the widened `u64` index has not had
Heiko's under-constraint review, and nothing here clears I-9.

## What is here

| file | what it is |
|---|---|
| `bin/deeptree.rs` | one depth, end to end: compile, `bb gates`, `bb write_vk -t evm`, a real spend with the note at index 2^(d−1) + 12,345 (top bit set) against a sparse tree of that depth, execute, `bb prove`, the D-33 codec round trip, a verify through the node's API (`circuit_verify` over barretenberg-rs `PipeBackend`), a CLI verify, and a negative check (a wrong root gives `Ok(false)`). Prints one `ROW ...` line. Usage: `deeptree <depth> <u32\|u64> [runs]` |
| `bin/measure.rs` | the interleaved timing pass: every depth, round by round, so load drift falls on every row alike |
| `bin/verify_il.rs` | interleaved verify timing (7 rounds of 40 verifies) |
| `bin/hash_cost.rs` | one tagged Poseidon2 node hash through the harness pipe |
| `p2bench.py` | Heiko's client for the node's own `bb msgpack run` `Poseidon2Hash` command (`chain_storage/poseidon2.rs:229-243`), checked against the known answer `H(TAG_NODE, 6, 7)` (`poseidon2.rs:127-130`) |
| `harness-u64-index.patch` | the harness change used (`spend.rs`, `tree.rs`: the leaf index `u32` → `u64`) |
| `results/` | the raw output of every run: `dNN_uNN.txt` per depth (the `ROW` line has the full verification-key sha256), `interleaved*.txt`, `verify_*.txt`, `hash_cost.txt` |

The `bin/*.rs` files are **not built from here**: they are harness binaries (`circuits/payment/harness/src/bin/`), kept in this
directory so the repo's harness does not carry scratch code.

## How to re-run

1. Pinned toolchain only: `nargo` 1.0.0-beta.22 and `bb` 5.0.0-nightly.20260522; check both binaries' sha256 against
   `toolchain/pins.env`.
2. Copy `circuits/payment` (without `target/`), `reference/phase1-math`, `archive/experiments/noir-proof-size/vbench`, `toolchain/pins.env` and
   `Resources/city-zone-roster.csv` to a scratch directory **outside the repo**, keeping their relative layout.
3. Baseline: on the untouched copy, `nargo compile`, `bb gates`, `bb write_vk -t evm` must give **6,682 gates, log n = 13**, and a
   key whose sha256 equals `circuits/payment/vk/agc_payment.vk.sha256`. If not, stop: the copy or the toolchain is wrong.
4. In the copy: apply `harness-u64-index.patch` to `harness/src`, and copy `bin/*.rs` into `harness/src/bin/`. In the circuit,
   widen the private witness `index: u32` → `u64` in `src/main.nr` (`Witness.index`) and `src/tree.nr` (`merkle_root(leaf, index,
   ...)`). Nothing public changes; the statement stays 12 words. `to_le_bits` range-checks the index to exactly `TREE_DEPTH` bits.
5. For each depth d: set `TREE_DEPTH = d` in `src/params.nr` and run `cargo run --release --bin deeptree -- d u64 7`
   (`d 32 u32` for the repo's own row). Build with `nice -n 10 -j 2` and run **one proving run at a time**.
6. Timing: `cargo run --release --bin measure` (interleaved prove) and `--bin verify_il`. One thread is `HARDWARE_CONCURRENCY=1`.
7. Heiko's hash timing: `python3 p2bench.py` against the pinned `bb` with `HARDWARE_CONCURRENCY=1`.

## Conditions of the recorded run

Intel i5-1135G7 (4 cores, 8 threads), 15 GB RAM, Linux 7.0.0-38. **The machine was loaded** (a live automated development run for Story 6.4,
load average 4.3–8.6, 4.7–4.8 during the interleaved pass), so the absolute times are 20–60% slower than
`circuits/payment/README.md`'s quiet-machine figures. **Trust the differences between rows, not the absolute times; re-run on a
quiet machine before quoting a time.** Gate counts, proof sizes and key hashes are exact and do not depend on load.

Not measured: a phone (Q-C6), the node's `GroupedPipeBackend`, and witness generation in a wallet.
