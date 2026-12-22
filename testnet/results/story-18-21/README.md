# Story 18.21: the records

Every record here is WRITTEN BY A RUN (R2), never by hand. A test prints its record always and writes it here only when `AGC_WRITE_RECORDS=1` (or
`AGC_RECORD_DIR=<dir>`) is set, so an ordinary `cargo test` leaves the tree clean. `recount.py` re-checks every record's counts against the bars the tests
enforce, from the files alone.

**Status (2026-12-09): no record yet.** The story was built in the no-test window of 2026-12-09 (founder); every run below is OWED
(an internal planning record (not published)).

| file | written by | criterion |
|---|---|---|
| `differential-<machine>-<date>.json` | `(cd plonk-verifier && AGC_WRITE_RECORDS=1 cargo test --release --locked --offline --test story_18_21_generated)` (600 s; the night tier's hour: `the maintainers' local CI runner (not published)`, part `plonk-differential`) | 1 |
| `forgeries-<machine>-<date>.tsv` | `... --test story_18_21_forgeries` | 2 |
| `reference-<machine>-<date>.json` | `... --test story_18_21_reference` (only at the full sample of 1,000) | 3 |
| `honest-<machine>-<date>.json` | `AGC_HONEST_DIR=<Story 18.20's corpus> ... --test story_18_21_honest` | 5 |
| `cost-<machine>-<date>.json` | `... --test story_18_21_cost` (reads the latest differential record of the same machine for the slowest input) | 10 |
| `coverage/summary.txt`, `coverage/uncovered.txt` | `AGC_HONEST_DIR=<dir> coverage/run_coverage.sh` (needs Go and llvm-tools; runs the long reference test; LINES and regions on stable, branches only on a nightly with `COVERAGE_BRANCH=1`; reasons: `coverage/uncovered-reasons.md`) | 13 |
| the fuzz record | `ssh server 'cd ./fuzz && ./run.sh tsv verify_one verify_two'` (`fuzz/fuzz-runs.md`) | 9 |
| the mutation record | `(cd plonk-verifier && AGC_HONEST_DIR=<dir> python3 mutants.py)` | R3 |

Part B (criteria 6 to 8) writes no file: its tests are in `node/base_layer/core` and assert their counts.

**R3 for the fuzz crate's test.** `plonk-verifier/mutants.py` does not cover `fuzz/`, so the mutant of `fuzz/tests/story_18_21.rs`
(`story_18_21_the_verify_targets_accept_every_honest_seed_under_the_committed_key`) is listed here and tried by hand once after the window: in `fuzz/src/checks.rs`
`verify_frame`, change `let (proof, rest) = data[2..].split_at(len);` to `let (proof, rest) = data[1..].split_at(len);` (the framing off by one byte): every honest seed is then refused and the test fails by name.

`recount.py` FAILS when no record is present ("no records found", R2): until the owed runs write them, a red recount is the expected state.
