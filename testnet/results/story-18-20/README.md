# Story 18.20: the records (criterion 9)

`[CANDIDATE]`. Nothing here clears I-9. **Nothing in this directory is typed by hand.** Each file is written by the command below. Until that command has run, the file holds a template with no figures: a JSON object with `"template": true`, or a TSV with no data row. `circuits/plonk/results/story-18-20/recount.py` recomputes every figure from the files and reports a template as OWED, never as a pass.

The story was built in the no-test window of 2026-12-09 (founder). Every run below is owed: an internal planning record (not published).

| File | Criterion | Written by |
|---|---|---|
| `assertions-one.tsv`, `assertions-two.tsv` | 1: one row per `why:`-tagged assertion line, with its removal mutant and the cases or tests it turns red | `(cd circuits/plonk && python3 mutants_v2.py --check-census && python3 mutants2_v2.py --check-census)` |
| `completeness-one.json`, `completeness-two.json` | 5: 100,000 generated honest statements per circuit through gnark's solver (the edge statements first) | `(cd circuits/plonk && AGC_GEN_BIN=vectors/target/release/agc-plonk-vectors go test ./payment ./payment2 -count=1 -timeout 3h -run TestStory1820CompletenessOverTheDomainThroughTheSolver)`. A refused statement also writes `refused-<circuit>-<name>.json`, its witness (R6) |
| `honest-one.json`, `honest-two.json` | 5: at least 2,000 and 500 generated statements through the installed `agc_prover`, verified by the Rust verifier and by gnark's `Verify` | `(cd plonk-verifier && cargo test --release --locked --offline --test story_18_20_honest -- --include-ignored)`. The proofs go to `$AGC_HONEST_DIR/honest-{one,two}.tsv`, outside the repository and never committed; a proof the Rust verifier refuses goes to `refused-{one,two}.tsv` beside them, never into the honest corpus |
| `wallet-one.json`, `wallet-two.json` | 5: at least 200 and 50 statements through the wallet's own prover, including the fee at the floor | `(cd wallet && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release --locked --features test-esk --test story_18_20 -- --include-ignored --test-threads=1)` |
| `forced-proofs.tsv`, `forced-proofs-run.txt` | 4: gnark's verdict on every proof the cheating prover forced from a false witness | `circuits/plonk/results/cheating-prover.sh`, then `python3 circuits/plonk/results/story-18-20/recount.py --collect-cheat <the AGC_CHEAT_DIR it printed>` |

The mutation record of the new pair and census mutants is `circuits/plonk/results/payment-v2-mutants-18-20.txt`: the output of the two suites inside `(cd circuits/plonk && ./check.sh --all 2>&1 | tee results/payment-v2-mutants-18-20.txt)`, as Story 17.26a's `payment-v2-mutants.txt` was made (that file stays). Criterion 7's record is `circuits/plonk/results/reproduce-<date>.txt`, written on the main machine by hand run T12 (`[MAIN MACHINE, NOT A LOOP TASK]`).

After the runs: `python3 circuits/plonk/results/story-18-20/recount.py` exits 0 when every figure holds and nothing is owed, 1 naming each one that disagrees, and 2 when nothing disagrees but a record is still owed (a template, a missing file, a forced row with no Rust refusal name).

The three tests that need outside assets (`story_18_20_cheating`, `story_18_20_honest`, `wallet/tests/story_18_20.rs`) are `#[ignore = "DW-2239: ..."]` so the bare suites stay green; they run with `-- --include-ignored`, and inside them a missing asset FAILS naming its build command.

`circuits/plonk/testdata/cheat_expect.json`: the `distinct_index` row (case `the_same_note_twice`) does NOT isolate `distinct_index`: the same note twice also repeats the nullifier, so `distinct_nullifier` refuses it too; `testdata/assertions.json` lists the index distinctness as not separable by any witness. The note is here because `cmd/agc-cheat` reads the table with `DisallowUnknownFields`.
