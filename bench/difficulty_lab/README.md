# bench/difficulty_lab: a difficulty laboratory on the node's real LWMA (Story 17.9)

`[CANDIDATE]` `[SIMULATION]`; nothing here clears I-9. The three difficulty findings of the external-audit reassessment (DR-2, DR-9, DR-10) were
found with Python ports. This crate drives the node's own `LinearWeightedMovingAverage` (`node/base_layer/core/src/proof_of_work/lwma_diff.rs`) by
a path dependency on `tari_core`; there is no port. Per D-827 R6 it is re-run at every change of block time; per R15 DR-10 is recorded, not fixed.
Results and the comparison with the assessor's figures: [`RESULTS.md`](RESULTS.md).

## The constants in force (read from the node, never retyped; `constants_in_force_are_the_nodes` fails if they move)

Source: `ConsensusConstants::mainnet()[0]` in `node/base_layer/transaction_components/src/consensus/consensus_constants.rs`.

| constant | value | where |
|---|---|---|
| block target | 60 s | `AGC_TARGET_BLOCK_TIME` (D-805; `docs/mechanisms.md` §2) |
| LWMA window | 90 blocks | `AGC_DIFFICULTY_BLOCK_WINDOW` |
| future-time limit | 240 s | `future_time_limit` in the MainNet entry (read through `ftl()`); 540 s until Story 17.15 (D-833) |
| median of last | 11 stamps | `median_timestamp_count` |
| floor (`min_difficulty`) | 600,000 | `AGC_MIN_DIFFICULTY_MAINNET` (D-816) |
| ceiling | `u64::MAX` | `Difficulty::max()` |
| solve-time cap | 6 x target = 360 s | `LWMA_MAX_BLOCK_TIME_RATIO` in `lwma_diff.rs` |
| same-algorithm backoff | off (cap 1) | `POW_BACKOFF_DISABLED`; `MAX_POW_BACKOFF_MODIFIER` = 32 is only the integer scale |

The block reward is `phase1_math::block_reward(0)` = 4,398 AGC (path dependency on `reference/phase1-math`).

## The median is the node's (Story 19.1)

`validation::helpers` is `pub(crate)` in the node, so [`build.rs`](build.rs) takes the source text of `calc_median_timestamp` from
`node/base_layer/core/src/validation/helpers.rs` into `OUT_DIR` and `src/lib.rs` `include!`s it (supplying `EpochTime`, `ValidationError` and a silent
`trace!`). The build fails if the function is not found exactly once, and re-runs when that file changes. The local CI's `difficulty-lab` job is
selected by that file too (`the maintainers' local CI runner (not published)`).

## What it models

The LWMA is the node's. The lab adds only the two things around it: the header validator's timestamp rule (a stamp must exceed the median of the
last 11 and not exceed clock + the future-time limit; `validation/header/header_full_validator.rs`) and an idealised miner (a hashrate, a stamp policy, an exact or
exponential solve time). The next target is computed as `TargetDifficultyWindow::calculate` does (the LWMA's answer, `min` if none, clamped).
The genesis entry is recorded with target `Difficulty::min()`, as the node records it. Where the two halves of the timestamp rule cannot both hold,
the lab appends at the limit and counts the block (`refused_stamps`; RESULTS.md, "Refused stamps", DW-1306).

## The strategies of Story 19.1 (`src/strategies.rs`; tables S1 to S9 in RESULTS.md)

Each threshold test is named `story_19_1_*`; a red one is `#[ignore]`d with its measured figure and its owner. `-- --ignored` runs the red ones,
and each must fail.

| table | tests (`story_19_1_` + ) | red |
|---|---|---|
| T1 median | `median_is_the_nodes_mean_of_the_two_middles` | |
| S1 hopping miner | `hop_{10,100,1000,10000}x_{10,30,90,180}_blocks_chain_resumes_within_24h` | 100x/180, 1000x and 10000x at 90 and 180 |
| S2 stall recovery | `stall_{1h,1day,1week}_recovers_within_one_capped_solve` | |
| S3 back-dated catch-up | `stall_{1h,1day,1week}_then_backdate_gains_no_blocks_over_schedule` | all three |
| S4 ramps | `ramp_{10x,100x,1000x}_catches_up_within_one_window` | |
| S5 launch sweep | `launch_{at_1khs,from_10khs_to_1ghs}_no_block_slower_than_twice_target`, `launch_{1khs..1ghs}_first_hour_within_one_window_of_schedule` | `launch_at_1khs_no_block_slower_than_twice_target` |
| S6 alternating stamps | `alternating_stamps_{10,20,33,49}_percent_within_2_percent` | 20, 33, 49 % |
| S7 240 s sweep | `sweep_240s_{1,10,20,33,49}_percent_within_2_percent` (the 10 % one is `..._and_its_margin`) | 20, 33 % |
| S8 selective stamper | `selective_stamper_{1,10,20,33,49}_percent_within_2_percent` | 10, 20, 33, 49 % |
| S9 selfish miner | `selfish_miner_{25,33,40}_percent_gains_no_blocks_over_his_share` | 40 % |

Today's figures are held by `pinned_{hop,stall,ramp,launch,alternating,selfish}_*`, `pinned_sweep_240s_figures`, `pinned_selective_stamper_figures`,
`pinned_selective_stamper_other_cuts` and `pinned_refused_stamps_in_the_dr2_rows`. The whole run is 53 passed and 19 ignored, in about 12 s on server once built.

## The candidate rules of Story 19.2b (`src/candidates.rs`; tables in RESULTS.md)

`Constants::rule` (default `r0`, today's) selects the difficulty rule a `Chain` runs: `r1_cap24`, `r1_cap60`, `r2_eda`, `r3_g6`, `r3_g30`. It is a lab parameter, not a node constant.
Every earlier strategy has a form that takes the constants, so it can be played under a candidate. `tests/story_19_2b.rs` holds the three threshold groups for each rule
(`story_19_2b_<rule>_...`; a red one is `#[ignore]`d with its figure and held by a `story_19_2b_pinned_*` test). Run: `cargo +1.95.0 test --release --no-default-features story_19_2b_`
(19 pass, 13 ignored, about 3 min 20 s on server; the `difficulty_lab` filter selects them too, so the whole run is now these, and 19.2d's below, on top of the 53 and 19 above). No candidate passed; nothing is chosen here.

## Story 19.2d: D-908's second round (`src/pass_lines.rs`, `src/round2.rs`; tables in RESULTS.md)

Rules `asert_30m`, `asert_1h`, `asert_4h`, `cap_105`, `cap_102`, `dmed_12`, `dmed_20`, `d6_cap2`, `e_clamp`, `d6_one`, with `r0` as control. The six pass lines were written before the first
run and are in `src/pass_lines.rs`; **do not edit it**. `tests/story_19_2d.rs` holds one test per rule and line (a red one is `#[ignore]`d with its figure);
`tests/story_19_2d_checks.rs` checks the lab's new arithmetic, reproduces the room's 6,175 h and pins the red figures. Run: `cargo +1.95.0 test --release --no-default-features story_19_2d_`
(33 pass, 44 ignored, about 5 min on server). Tables only: `cargo +1.95.0 run --release --no-default-features --bin agc-difficulty-lab -- 19.2d` (about 4 min). No candidate passed
every line; nothing is chosen here.

## Story 19.2e: D-855's rise cap, measured (`src/pass_lines_2e.rs`, `src/round3.rs`; tables in RESULTS.md) `[SIMULATION]` `[CANDIDATE]`

Rules `cap_1010`, `cap_1012`, `asert_1h`, `asert_4h`, `asert_{1h,4h}_cap_1010`, `caplag_1010_k{2,4,16,64}`, with `r0` as control. Lines L1 to L14 were written before the first run
(`src/pass_lines_2e.rs`; **do not edit it**). `tests/story_19_2e.rs` holds the lines (a red row is `#[ignore]`d with its figure; L11 needs `python3`),
`tests/story_19_2e_node_window.rs` runs against the node's real `TargetDifficulties` (the gate, L10, L13; it needs the `tari_common` dependency for `Network`),
`tests/story_19_2e_checks.rs` holds arithmetic checks and pins. `tests/fixtures/asert_vectors.txt` are the published aserti3-2d vectors, `asert_reference.py` the second implementation.
Run: `cargo +1.95.0 test --release --no-default-features story_19_2e_` (49 pass, 30 ignored, under 1 min after the build on server; `-- --ignored` shows the 30 red rows failing).
Every test is in a `difficulty_lab` module, so the `difficulty_lab` filter selects these too. Tables only: `cargo +1.95.0 run --release --no-default-features --bin agc-difficulty-lab -- 19.2e`
(about 4 min). Neither cap passes every line that judges it; `asert_4h_cap_1010` passes the two that judge it (L8, L9) and was not judged by the others (RESULTS.md). Nothing is chosen here.

## Story 19.2f: the third round on ASERT 4 h plus the cap (`src/pass_lines_2f.rs`, `src/round4.rs`; tables in RESULTS.md) `[SIMULATION]` `[CANDIDATE]`

Rule `asert_4h_cap_1010_b1` (the 1.010 cap on ASERT with tau 4 h, anchored at block 1), beside `cap_1010` and `r0`. Lines F1 to F14 and the tail bar were written before the first run
(`src/pass_lines_2f.rs`; **do not edit it**). `tests/story_19_2f.rs` holds the lines (a red row is `#[ignore]`d with its figure), `tests/story_19_2f_two_views.rs` F10 and F13 on the node's real
`TargetDifficulties`, `tests/story_19_2f_checks.rs` checks. `tests/fixtures/asert_diff_grid.txt` (13,020 inputs) and `asert_diff_independent.{py,txt}` are the second implementation of the u64 form.
Run: `cargo +1.95.0 test --release --no-default-features story_19_2f_` (about 2 min on server once built; `-- --ignored` shows the red rows failing). Tables only:
`cargo +1.95.0 run --release --no-default-features --bin agc-difficulty-lab -- 19.2f` (about 2 min). The candidate is red on F4, F5 and F12; nothing is chosen here.

## Story 19.3: the node holds the 1.010 cap (D-857 (a), 2026-12-10)

The node's `TargetDifficultyWindow` now caps its LWMA figure at 1.010 times the parent's recorded target (`capped_rise`, `AGC_DIFFICULTY_RISE_CAP_PERMILLE`); the lab's own rules are unchanged (they read the raw `LinearWeightedMovingAverage`, never the window), so no table moves. `tests/story_19_3_node_equals_lab.rs` holds the node's real window to `Rule::RiseCap(1_010)` at every height; the 19.2e node-window tests read the uncapped figure from the node's real LWMA where they need it. Run: `cargo +1.95.0 test --release --no-default-features story_19_3_`.

## How far below its parents a stamp may be (DW-2434)

`src/stamp_rule.rs` searches for the best stamp play of a majority under each candidate rule, on a fast copy of the node's integer rule. Tests: `cargo +1.95.0 test --release --no-default-features stamp_rule_` (one second once built). Tables: `cargo +1.95.0 run --release --no-default-features --bin stamp_rule -- majority 36` (about 16 minutes), `-- rise-cap 200`, `-- low 12`, `-- honest`. The results are at the end of [`RESULTS.md`](RESULTS.md).

## Link choice

`bench/difficulty_lab/` depends on `tari_core` with `default-features = false`; it is its own `[workspace]`, so no other job builds it. First build
about 3 minutes (4 jobs); the 1.8 GB `target/` is git-ignored. `Cargo.lock` is the node's lock, pruned by cargo (same versions).

## Run

```
cd bench/difficulty_lab
export CARGO_BUILD_JOBS=4 TMPDIR=~/scratch-tmp     # server: no LIBRARY_PATH
cargo +1.95.0 run --release --no-default-features --bin agc-difficulty-lab   # prints the tables of RESULTS.md
cargo +1.95.0 test --release --no-default-features difficulty_lab
```

Never beside a ten-node network or another loop run (the build is heavy). In the local CI: the `difficulty-lab` job of `.github/workflows/ci.yml`
(inputs: `bench/difficulty_lab/`, `node/base_layer/core/src/proof_of_work/`, the consensus constants,
`reference/phase1-math/` and `core/src/validation/helpers.rs` in `the maintainers' local CI runner (not published)`).

## Story 19.20: the cost of attacking AGC by merge mining (D-834) `[RESEARCH-GRADE]` `[CANDIDATE]` `[SIMULATION]`

A two-branch selfish-miner model, a pool's marginal cost against total Monero hashrate, the hashes and the rented hashpower to rewrite a day, a week and a month, the cost of a split
past the rewind cap, and the checkpoint-retirement threshold tool. Results, inputs (each sourced or marked ASSUMED, with its sensitivity) and what they do not show:
[`RESULTS.md`](RESULTS.md), "Story 19.20". Chosen over a new crate because this one already links the node's constants and the reference model; the target, the floor, the epoch and the
rewind cap are read from them. Code `src/attack_cost.rs`, `src/retirement.rs`; bins `attack_cost` (prints the tables) and `retirement_h` (`<header.json|-> [tip_height]`); fixtures
`tests/fixtures/` are two replies of a public monerod read 2026-12-06 (block 3,822,000 and the genesis block). Tests: `cargo +1.95.0 test --release --no-default-features story_19_20_`;
the pool-share script's test: `bash testnet/scripts/pool_share_report_test.sh`.
