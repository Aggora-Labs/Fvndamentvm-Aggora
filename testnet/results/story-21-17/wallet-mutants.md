# Story 21.17: wallet mutation runs

One row per module per run of `wallet/scripts/wallet_mutants.py` (cargo-mutants; a TIMEOUT is a survivor).

| module | date (UTC) | head | mutants | killed | survived | timeout | unviable | seconds | cargo-mutants |
|---|---|---|---|---|---|---|---|---|---|
| scan_reconcile | 2026-12-09T08:28Z | 8631a4bf | 19 | 18 | 1 | 0 | 0 | 1695 | 27.1.0 |
| submit | 2026-12-09T08:28Z | 8631a4bf | 151 | 102 | 32 | 0 | 17 | 3773 | 27.1.0 |
| evidence | 2026-12-09T08:28Z | 8631a4bf | 107 | 76 | 24 | 0 | 7 | 2769 | 27.1.0 |
| route | 2026-12-09T08:28Z | 8631a4bf | 143 | 97 | 27 | 0 | 19 | 8995 | 27.1.0 |

## Notes (dev, 2026-12-09; `[CANDIDATE]`, nothing here clears I-9)

- First full run: 420 mutants over scan_reconcile, submit, evidence, route (words failed its baseline in that run because the tree held a draft test, and was re-run alone). Later runs under a load of 45-50, so the seconds above are upper bounds.
- Killing tests added (all named `story_21_17_`): `wallet/tests/story_21_17.rs` (evidence hashing, header limits, id lists, wire size, route files and directories, abandon/move_aside, spent-path pruning, award notes, word sentences, node-beside-record lines, tip age), plus additions to `wallet/tests/submit.rs`, `scan.rs` and `route.rs`.
- Re-run with the new tests: submit left with one equivalent survivor (`settle_asked`, `>` to `>=`); evidence left with four equivalent `parse_header` survivors; scan_reconcile killed. These three are proposed in `wallet/scripts/wallet_mutants_expected.toml`, UNSIGNED (only Heiko signs).
- NOT re-verified by a finished mutation run at the time of writing: the route survivors (outbox/archive dir, payment_files, read_payment, release_due, offer_file, landing_epoch, send_through_node owed, check_abandonable, move_aside, drop_spent_paths, hex) and the words survivors (sent_entry, tip_age, no_record_note, nodes_beside, settled_by_record, offer_elsewhere). Tests were written for each and pass in release; the targeted `--only` re-runs were still in progress (scratch-tmp wallet-mutants-out4, out3). Any that survive must be killed or proposed before this story closes.
- Budget: the five modules together take hours (submit about 1 h, evidence about 45 min, route about 2.5 h, words more), far over the 60 minutes allowed. Decision: rotate one module per assurance run (`--rotate`, day of year mod 5). No ledger entry was filed (the DW block is full).
- `wallet/tests/hostile_node.rs` is out of mutation scope (63 tests, about 100 s, 20 s deadlines, a flaky localhost test); it stays in the wallet job's whole suite.
- Coverage-matrix cells (AGC-16.mutation, AGC-17.mutation) were not edited: a scored cell needs the commit that recorded this result.

## Closing state (dev, 2026-12-09)

Totals from the runs that finished (hand-off numbers, one module each):

| module | mutants | killed | survived | unviable | tests added | time |
|---|---|---|---|---|---|---|
| scan_reconcile | 19 | 18 (then 19 after the fix) | 1 then 0 | 0 | 1 | 1695 s |
| submit | 151 | 102 (then all but 1) | 32 then 1 (equivalent) | 17 | 15 | 3773 s |
| evidence | 107 | 76 (then all but 4) | 24 then 4 (equivalent) | 7 | 6 | 2769 s |
| route | 143 | 97 | 27, re-run of those 38: 36 killed, 2 survived | 19 | 11 | 8995 s (load 45-50) |
| words | 336 | 285 | 49 | 2 | 15 after the run | about 3 h (load) |

Words: the 49 survivors were met by new tests. A targeted re-run of 79 mutants (those functions) had finished 74 when the process was killed: 73 killed, 1 survived (`rests_on`, `theirs < block`); a test for that one was added afterwards. The re-run was then killed again by the no-test window (founder, 2026-12-09 09:57 UTC to 2026-12-10 09:57 UTC).

TESTS OWED (the no-test window refuses every test and mutation run): (1) `python3 wallet/scripts/wallet_mutants.py --modules words --only ...` to confirm the new words tests kill the last survivors, including `rests_on` 894; (2) `cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets cargo test --release --features test-esk story_21_17_` once on the final tree (37 tests passed in release just before the window, but the last edit, to `rests_on`'s test, was not seen to pass in a final whole run); (3) a whole `wallet_mutants.py --rotate` pass to see the final count line.

Unsigned proposals in `wallet/scripts/wallet_mutants_expected.toml`: evidence parse_header (2 entries, 4 mutants), submit settle_asked (1), route release_due guard (1, argued equivalent), route scan_stopped arm (1, OPEN). Only Heiko signs.

Measured cost: a wallet module takes 45 minutes (evidence) to about 2.5 hours (route, words), under heavy load; the assurance job's stated time in ci.yml and the maintainers' local CI runner (not published) now says so, and the job runs one module a run (`--rotate`).
