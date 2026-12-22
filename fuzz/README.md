# fuzz/ — coverage-guided fuzzers for every decoder a peer can reach (Story 16.13) `[CANDIDATE]`

A clean run is evidence about the inputs tried, not proof of robustness; nothing here clears I-9. Design note: `docs/design.md` §9a.

| what | where |
|---|---|
| the checks (one `check_*` per decoder, on the pinned stable) | `src/checks.rs`; the guard allocator and `roundtrip` in `src/alloc_guard.rs` |
| the list of targets (name, `-max_len`, minutes, group) | `targets.tsv` |
| the libFuzzer wrappers (one line each, nightly only) | `fuzz/fuzz_targets/*.rs`, manifest `fuzz/Cargo.toml` (cargo-fuzz layout) |
| seeds (generated, deterministic) | `seeds/<target>/py-*` (`seed_corpus.py`) and `rs-*` (`examples/make_seeds.rs`) |
| the grown corpus (libFuzzer's, shrunk by `cmin.sh`) | `fuzz/corpus/<target>/` |
| crashes a fuzzer found | `fuzz/artifacts/<target>/`; one generated test each (`build.rs`, `tests/regressions.rs`); a sidecar `<file>.open` with a DW id ignores a still-open finding |
| the record of runs | `testnet/results/story-16-13/fuzz-runs.md` |

## Commands

```
cd fuzz && cargo test --release --locked           # stable 1.95.0: guard, lying lengths, bit flips, replay of seeds, corpus and crash inputs
python3 fuzz/seed_corpus.py --check [--rust]       # the seeds are what the generators make, byte for byte
cargo install cargo-fuzz --version 0.13.2 --locked # the pinned cargo-fuzz (FUZZ_CARGO_FUZZ_VERSION); the pinned nightly is FUZZ_NIGHTLY: rustup toolchain install nightly-2026-10-17 --profile minimal
bash fuzz/run.sh 300                               # every target, 300 s each (`tsv`: each for the minutes in targets.tsv); FUZZ_JOBS=N runs N at a time
bash fuzz/cmin.sh                                  # shrink the grown corpora (the committed corpora stay under 2 MiB)
```

Both toolchains are pinned in `toolchain/pins.env`: stable `RUST_VERSION` for everything that ships and for the replay, the nightly `FUZZ_NIGHTLY` for libFuzzer only. If `cargo-fuzz` or the nightly is missing, `fuzz/run.sh` and the `fuzz` job fail loudly and print the one command that installs it; they never skip.

## The three properties every check asserts

1. no panic (overflow checks are on: an arithmetic wrap is a panic);
2. no single allocation larger than `8 * len + 1 MiB` (a per-decoder constant with a written reason replaces it where a decoder legitimately needs more);
3. decode-then-encode is the identity wherever an encoder exists; conversion idempotence for proto and gRPC messages; "N/A" (and said so) where no encoder exists.

## Adding a decoder

**A new decoder a peer can reach ships with its `check_*`, its seed and its target.** Add: (1) `check_<name>` in `src/checks.rs` and a row in `src/registry.rs`; (2) a row in `targets.tsv`; (3) `fuzz/fuzz_targets/<name>.rs` and a `[[bin]]` in `fuzz/Cargo.toml` (copy a neighbour); (4) seeds in `seed_corpus.py` or `examples/make_seeds.rs`. A new `WireItem` implementor with no `check_item_*` fails `tests/structure.rs`; a target with no seed fails `tests/replay.rs`.

## When a fuzzer finds something

Keep the input under `fuzz/artifacts/<target>/` (cargo-fuzz and `run.sh` do). A finding on a consensus path is a DW (the fix is the board owner's); mark it open with a sidecar `<file>.open` containing the DW id so the generated regression is `#[ignore = "DW-9xx"]`; delete the sidecar when the defect is fixed and the test must pass.

## Story 20.20: the gate, the sync wire and the gossip handlers

Eleven targets: `sync_gate` (the node's REAL sync gate under a script of events with an injected clock; `src/sync_gate.rs`, its four invariants and the stated bound of Story 20.10), `sync_pieces` (the `t/agcsync/2` pieces through the real `BlockReassembly`), `sync_tip`, `sync_requests`, `sync_replies`, `sync_text` (every other `agc_sync.proto` message and the peer's refusal texts), and `dht_envelope`, `dht_envelope_body`, `dht_peer_claim`, `domain_header`, `ping_pong` (the gossip handlers Story 20.17 keeps; DW-1136). Node code reaches this crate only through the cargo feature `fuzzing` of `agc_node`, `tari_comms_dht` and `tari_p2p` (`fuzz_entry`; off by default, checked by `tests/story_20_20.rs`). A protobuf message is not a canonical encoding, so its third property is the fixed point (decode, encode, decode gives the same value).
