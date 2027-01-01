# Difficulty laboratory: results (Story 17.9, 2026-11-21)

⭐ **Re-measured 2026-11-27 at the 240 s future-time limit (Story 17.15, D-833).** The tables below give the figures at the constants in force; the
figures at the old 540 s limit (Story 17.9, 2026-11-21) are kept beside them, marked, because the assessor measured at 540 s.

`[CANDIDATE]` `[SIMULATION]`. The node's real `LinearWeightedMovingAverage`, MainNet constants at height 0: target 60 s, window 90, future-time limit
240 s, floor 600,000, solve-time cap 360 s, backoff off, reward 4,398 AGC. The 240 s figures are the output of `cargo run --release --no-default-features` (seeded: reproducible).
The 540 s columns are the dated record of Story 17.9's run (2026-11-21): today's program prints only the 10 % what-ifs at 540 s and 300 s. At 540 s the
tests re-check only the gap-0 first-hour count (within 5 % of the assessor's 127, with at least 9 floor blocks) and the 10 % DR-9 mean (within 1.5 s of 74.1 s).

## L4: steady state (control)

Honest hashrate, true stamps, random solves, 30,000 blocks: mean block time **60.62 s** (target 60). The test allows 3 %. The 1 % excess is the
algorithm's own bias under random solve times; it proves the lab drives the real code.

## L1: DR-2, back-dating from the genesis stamp (10 MH/s miner, exact solves)

At the 240 s limit in force:

| gap | blocks at the floor | blocks in the first real hour | extra coin in the first hour | blocks to catch up |
|---|---|---|---|---|
| 0 | 5 | **100** | **0.18 M AGC** (100 - 60 honest) x 4,398 | 550 (8.41 h) |
| 1 hour | 65 | 223 | 0.72 M | 593 (7.05 h) |
| 1 day | 1,446 | **1,603** | 6.79 M | 1,899 (5.82 h) |
| 63 days | 90,815 | 60,000 (the hour is cut short: 0.06 s a block) | 263.62 M | **91,422** (9.87 h) |

⚠️ The "blocks to catch up" totals depend on how the lab treats a block no stamp could yet be accepted for: see "Refused stamps" at the end
(DW-1306).

At the old 540 s limit (2026-11-21), against the assessor:

| gap | blocks at the floor | blocks in the first real hour | extra coin in the first hour | assessor |
|---|---|---|---|---|
| 0 | 10 | 123 | 0.28 M AGC | 127 blocks, 1.05 h; 0.56 M taken, 0.28 M honest |
| 1 hour | 70 | 229 | 0.74 M | 232 blocks, 1.04 h |
| 1 day | 1,451 | 1,608 | 6.81 M | 1,614 blocks, 1.08 h |
| 63 days | 90,820 | 60,000 | | 90,983 blocks, 2.56 h; 396 M |

Total blocks until the difficulty had caught up at 540 s: 885 / 1,267 / 2,072 / 91,280. **Reproduced** at 540 s within 3 % at gap 0 (123 vs 127),
1 % at 1 hour, 0.4 % at 1 day, 0.3 % at 63 days. The gap-0 reproduction is still a test, on a 540 s copy of the constants. The 1-day and 63-day
tests now run at 240 s and are held near the assessor's 540 s figures (within 2 % and 1 %), which they meet because a long gap swamps the limit.
**Difference, explained:** the assessor reports "real time" to a point his script does not define; the lab's end point (the difficulty has caught
up) is later (at 540 s: 13.6 h at gap 0, 8.6 h at 1 day, 7.4 h at 63 days) because the difficulty then rises about 1.7x a block and the last blocks are
slow. The first-hour block counts match, and those carry the coin.
The gap-0 launch row for the founder's B1, at the limit in force: **a prepared miner at 10 MH/s takes about 100 blocks (0.44 M AGC) in the first hour against
60 honest (0.26 M): 0.18 M AGC extra, with no gap at all** (it was 123 blocks and 0.28 M extra at 540 s). The limit lets stamps run 4 intervals
ahead and the floor is 0.06 s of work at that hashrate. A gap matters far more than the limit.

## L2: DR-9, the future-limit stamp (random solves, 200,000 blocks, seed 11)

| share of blocks stamped at the limit | mean block time at 240 s (in force) | at 540 s | assessor (540 s) |
|---|---|---|---|
| 1 % | 60.67 s | 63.02 s | not stated |
| 10 % | **61.14 s** | 74.17 s | 74.1 s |
| 15 % | 61.28 s | 75.59 s | about 75 s |
| 20 % | 61.34 s | 74.94 s | about 75 s |

**The threshold (10 % within 2 % of 60 s, at most 61.2 s) passes at 240 s.** Five seeds at 10 %: 11: 61.14, 1: 61.15, 2: 61.18, 3: 61.16,
42: 61.16 s. **The margin is small (0.02 to 0.06 s), and at 15 % and 20 % the mean is above 61.2 s** (2.1 % and 2.2 % slow); the bar is ruled
at 10 % only (D-833). At 540 s the limit exceeded the solve-time cap (360 s), so a limit-stamped block counted as 360 s and the honest blocks after
it counted 1 s each. What-ifs in the lab's model only (a copy of the constants; the node's are untouched): 540 s gives 74.17 s and 300 s gives
62.04 s, which fails the bar (DW-1230). `limit + target <= cap` is therefore necessary here and not sufficient: solve times are random, and a
limit-stamped block whose real solve takes long is still clipped. `l2_dr9_mean_block_time_at_10_percent_within_2_percent_of_target` is no longer ignored.

## L3: DR-10, flee and return (exact miner, settled at 10 MH/s)

| drop | first block | ten blocks | expected block time under 2 min after | assessor |
|---|---|---|---|---|
| 100x | **100.0 min** | **11.68 h** | **34.7 h** | 100 min, 11.7 h, about 35 h |
| 1,000x | 1,000 min (16.7 h) | 116.8 h | **350.8 h = 14.6 days** | 14 days |

Reproduced exactly. Recorded as an accepted-risk candidate in `docs/security/launch-security.md` (R15).

---

# Story 19.1: the strategies a real network meets (D-834, 2026-11-28)

`[CANDIDATE]` `[SIMULATION]`; nothing here clears I-9. The same constants as above (target T = 60 s, window N = 90, future-time limit 240 s, solve-time
cap 360 s, floor 600,000), the node's real `LinearWeightedMovingAverage` and, since this story, the node's real median. Every run is seeded; the
figures are the output of `cargo run --release --no-default-features`. The base hashrate of S1 to S4 and S9 is **100 kH/s, which
`docs/security/launch-security.md` assumes and nobody has measured** (DW-515). **Every threshold was written before its strategy was first run, and none
was changed afterwards.** A failing row is `#[ignore]`d with its figure; the `story_19_1_pinned_*` tests hold the figures the thresholds and findings rest on, **not every
column** (not pinned, for example: S1's mean block and most first blocks, S2's shortest and longest, the window and one-block-a-T columns of S3,
S4's times, S5's last-window mean, S9's stale rate and canonical block time).
**53 tests pass, 19 are red and ignored.**

## The median is now the node's (T1)

`build.rs` takes the source text of `calc_median_timestamp` from `node/base_layer/core/src/validation/helpers.rs` (the module is `pub(crate)`) and
compiles it into the lab; the build fails if the function is not found. Nothing under `node/` changed. The old lab took the upper middle of an even
count; the node takes the mean. **No figure moved:** with only the median changed, every line the program printed for L1 to L4 above was identical to
its output before the change, so nothing is re-pinned. An even count only occurs in the first ten blocks of a chain.

## S1: the hopping miner (F2)

A pool joins for P blocks and leaves for P blocks, five times, then joins once more and leaves for good. "Drop" is total hashrate before a departure
over total hashrate after it. Exact solves, true stamps. "Back" means the expected block time is under 2 T.
**Threshold** (the report's `hop_10000x_chain_resumes_within_24h`): after every departure the chain is back, or the pool has returned, within 24 h;
also after it leaves for good.

| drop | P (blocks) | worst first block after a departure | worst slow stretch while hopping | back after it leaves for good | mean block while hopping | threshold |
|---|---|---|---|---|---|---|
| 10x | 10 | 0.03 h | 0.00 h | 0.00 h | 49.6 s | pass |
| 10x | 30 | 0.04 h | 0.30 h | 0.30 h | 59.0 s | pass |
| 10x | 90 | 0.13 h | 2.25 h | 2.19 h | 80.1 s | pass |
| 10x | 180 | 0.16 h | 3.47 h | 3.47 h | 79.5 s | pass |
| 100x | 10 | 0.04 h | 0.07 h | 0.07 h | 48.6 s | pass |
| 100x | 30 | 0.05 h | 0.53 h | 0.53 h | 59.6 s | pass |
| 100x | 90 | 1.05 h | 12.54 h | 10.27 h | 219.3 s | pass |
| 100x | 180 | 1.55 h | **30.66 h** | **30.48 h** | 335.8 s | **RED** |
| 1,000x | 10 | 0.04 h | 0.07 h | 0.10 h | 48.4 s | pass |
| 1,000x | 30 | 0.05 h | 0.53 h | 0.53 h | 59.6 s | pass |
| 1,000x | 90 | 10.20 h | **87.82 h** | **59.34 h** | 1,284 s | **RED** |
| 1,000x | 180 | 15.35 h | **301.19 h** | **295.33 h** | 2,975 s | **RED** |
| 10,000x | 10 | 0.04 h | 0.07 h | 0.10 h | 48.4 s | pass |
| 10,000x | 30 | 0.05 h | 0.53 h | 0.57 h | 59.6 s | pass |
| 10,000x | 90 | 101.85 h | **663.46 h** | **589.82 h** | 11,793 s | **RED** |
| 10,000x | 180 | **153.78 h** | **2,954.52 h** | **2,909.08 h** | 29,132 s | **RED** |

**What it says for F2.** The report extrapolated "a first block of about 7 days" at 10,000-fold. Simulated: **4.2 days after 90 blocks of the pool and
6.4 days after 180**, and the chain is back under 2 minutes only after **24.6 days (90 blocks) or 121 days (180 blocks)** when the pool stays away.
In these runs a pool that stays 30 blocks or fewer never leaves a slow stretch over 0.57 h. At 100-fold the threshold turns between 90 and 180 blocks.

## S2: a stall and its recovery

Nobody mines for G; then the same 100 kH/s returns with true stamps. Exact solves. **Threshold:** a stall enters the LWMA as at most one solve time at
the cap, which at the newest weight raises the weighted sum by 2 (cap / T - 1) / (N + 1) = 11.0 %; so the mean of the first 90 blocks is within 11.0 % of T.

| stall G | first block | mean of the next 90 blocks | shortest, longest | threshold |
|---|---|---|---|---|
| 1 hour | 60.0 s | 57.23 s (4.6 % fast) | 54.1 s, 60.0 s | pass |
| 1 day | 60.0 s | 57.23 s | 54.1 s, 60.0 s | pass |
| 1 week | 60.0 s | 57.23 s | 54.1 s, 60.0 s | pass |

The length of the stall does not matter: the cap makes all three the same.

## S3: a stall, then back-dated catch-up (F3)

After the stall a miner of k x the settled hashrate stamps "previous stamp + T" until a block costs him a whole T. The control is the same miner, the
same stall, true stamps, over the same real time. **Threshold** (`stall_then_backdate_gains_no_blocks_over_schedule`): the schedule is what the control
makes; the allowance is FTL / T = 4 blocks. The threshold tests hold k = 10; the table shows k = 10 and k = 100, and k = 1 is described below it.

| stall G | k | real window | back-dated blocks | true stamps | one block a T | gain over true stamps | coin gained (4,398 AGC a block) | threshold |
|---|---|---|---|---|---|---|---|---|
| 1 hour | 10 | 7.18 h | 562 | 503 | 431 | **59** | 0.26 M | **RED** |
| 1 hour | 100 | 6.64 h | 557 | 498 | 398 | 59 | 0.26 M | |
| 1 day | 10 | 9.58 h | 2,086 | 647 | 575 | **1,439** | 6.33 M | **RED** |
| 1 day | 100 | 8.46 h | 2,046 | 607 | 507 | 1,439 | 6.33 M | |
| 1 week | 10 | 25.58 h | 11,686 | 1,607 | 1,535 | **10,079** | 44.33 M | **RED** |
| 1 week | 100 | 7.71 h | 10,641 | 562 | 462 | 10,079 | 44.33 M | |

**Back-dating gains the missed blocks: G / T - 1 of them at each of the three stalls, at k = 10 and at k = 100.** At k = 1 the run ends after one block and
gains nothing: the gain needs a returning miner with more hashrate than the difficulty stands for. The true-stamped control is itself above one block
a T of real time (72 to 100 blocks), the LWMA's rise; that part is not back-dating's and the threshold does not count it.

## S4: upward ramps, true stamps

The hashrate rises geometrically to k x over 90 blocks, then holds. Exact solves. **Threshold:** within one window (90 blocks) of the ramp's end the
expected block time is back to at least T / 2.

| ramp | ramp's real time | expected block at its end | blocks more to reach T / 2 | blocks over schedule to that point | threshold |
|---|---|---|---|---|---|
| 10x | 0.80 h | 24.00 s | 10 | 48 | pass |
| 100x | 0.46 h | 11.57 s | 24 | 78 | pass |
| 1,000x | 0.28 h | 7.12 s | 24 | 89 | pass |

## S5: the launch sweep at the 600,000 floor

Genesis stamped at the launch instant, one constant hashrate, true stamps, exact solves. **Threshold A:** no block takes longer than 2 T.
**Threshold B:** the first hour has at most N = 90 blocks more than one a T.

| hashrate | blocks in the first hour | against 60 | longest block | mean of the last window | A | B |
|---|---|---|---|---|---|---|
| 1 kH/s | 6 | -54 | **600.0 s** | 600.0 s | **RED** | pass |
| 10 kH/s | 60 | 0 | 60.0 s | 60.0 s | pass | pass |
| 100 kH/s | 64 | +4 | 60.0 s | 59.7 s | pass | pass |
| 1 MH/s | 66 | +6 | 59.9 s | 59.5 s | pass | pass |
| 10 MH/s | 67 | +7 | 65.9 s | 59.4 s | pass | pass |
| 100 MH/s | 70 | +10 | 59.7 s | 59.1 s | pass | pass |
| 1 GH/s | 72 | +12 | 59.7 s | 58.9 s | pass | pass |

Below floor / T = **10 kH/s** the floor binds and a block takes floor / hashrate for as long as the hashrate stays there: at 1 kH/s, ten minutes. An
honest launch with true stamps takes at most 12 blocks over schedule in its first hour. Exact solves: nothing here speaks to solve-time variance. Threshold B is an upper bound only:
its pass at 1 kH/s says nothing about a slow launch. The 1 kH/s red is DW-1308.

## S6: a minority alternating limit and median-plus-one stamps

A share of blocks (drawn per block) is the minority's; its own blocks alternate between the future limit and median + 1. Random solves, 200,000
blocks, seed 11, 400 kH/s. **Threshold:** D-833's bar, the mean block time within 2 % of T (at most 61.2 s).

| share | mean block time | threshold |
|---|---|---|
| 1 % | 60.62 s | (not a test) |
| 10 % | 61.11 s | pass |
| 20 % | **61.56 s** | **RED** |
| 33 % | **61.87 s** | **RED** |
| 49 % | **61.90 s** | **RED** |

## S7: the future-time-limit sweep at 240 s

The DR-9 stamper (a share of blocks at the limit, drawn per block) on a **copy** of the constants with the limit set to 240 s explicitly; the node's
constants are never set. 200,000 blocks a run. Same threshold. Seed 11 at 1, 10 and 20 % is held by the L2 tests above and is not asserted again.

| share | seed 11 | seed 1 | seed 2 | seed 3 | seed 42 | threshold |
|---|---|---|---|---|---|---|
| 1 % | 60.67 | 60.65 | 60.65 | 60.65 | 60.65 | pass |
| 10 % | 61.14 | 61.15 | 61.18 | 61.16 | 61.16 | pass |
| 20 % | 61.34 | 61.36 | 61.35 | 61.37 | 61.36 | **RED** |
| 33 % | 61.27 | 61.30 | 61.32 | 61.34 | 61.31 | **RED** |
| 49 % | 61.05 | 61.08 | 61.12 | 61.13 | 61.09 | pass |

**The 10 % figure's margin under the 61.2 s line is 0.016 to 0.062 s** over the five seeds. The cost does not rise with the share all the way: it is
highest near 20 % and at 49 % it is back under the line.

## S8: the selective stamper (limit only after long gaps), 240 s

The minority stamps the limit only when the block it just solved took **more than 2 T (120 s)**; every other stamp is true. Same runs and threshold.

| share | seed 11 | seed 1 | seed 2 | seed 3 | seed 42 | threshold |
|---|---|---|---|---|---|---|
| 1 % | 60.67 | 60.66 | 60.66 | 60.65 | 60.65 | pass |
| 10 % | **61.40** | 61.41 | 61.43 | 61.41 | 61.41 | **RED** |
| 20 % | **62.21** | 62.24 | 62.20 | 62.20 | 62.23 | **RED** |
| 33 % | **63.18** | 63.15 | 63.15 | 63.21 | 63.20 | **RED** |
| 49 % | **64.20** | 64.18 | 64.17 | 64.20 | 64.22 | **RED** |

⚠️ **A selective stamper breaks D-833's bar at the 10 % share the bar was ruled at: 61.40 to 61.43 s (2.3 to 2.4 % slow).** The 240 s limit passes the
bar against a stamper who picks its blocks at random, not against this one (DW-1305). The result depends on what "long" means (seed 11, not tests):

| "long" means a solve over | 1 % | 10 % | 20 % | 33 % | 49 % |
|---|---|---|---|---|---|
| T = 60 s | 60.67 | 61.32 | 61.89 | 62.34 | 62.49 |
| 2 T = 120 s (the tests) | 60.67 | 61.40 | 62.21 | 63.18 | 64.20 |
| the cap, 360 s | 60.58 | 60.63 | 60.70 | 60.82 | 60.93 |

These three cuts are not a search for the worst one.

## S9: the selfish miner at 25, 33 and 40 %

The Eyal-Sirer state machine at 100 kH/s in all, random solves, 400,000 blocks found after a warm-up, seed 11. gamma is the share of honest hashrate
that mines on the selfish branch in a one-against-one race. **Threshold, at gamma = 0:** the selfish miner earns no more canonical blocks an hour than
his hashrate share on schedule (alpha x 60).

| alpha | gamma | share of canonical blocks | stale rate | his blocks an hour (schedule) | canonical block time | threshold |
|---|---|---|---|---|---|---|
| 25 % | 0 | 19.52 % | 18.00 % | 11.61 (15.00) | 60.52 s | pass |
| 33 % | 0 | 32.71 % | 23.25 % | 19.44 (19.80) | 60.58 s | pass |
| 40 % | 0 | 48.38 % | 29.47 % | **28.69** (24.00) | 60.71 s | **RED** |
| 25 % | 50 % | 25.02 % | 18.00 % | 14.88 (15.00) | 60.52 s | (not a test) |
| 33 % | 50 % | 37.86 % | 23.25 % | 22.50 (19.80) | 60.58 s | (not a test) |
| 40 % | 50 % | 52.54 % | 29.47 % | 31.16 (24.00) | 60.69 s | (not a test) |
| 25 % | 100 % | 30.49 % | 18.00 % | 18.14 (15.00) | 60.51 s | (not a test) |
| 33 % | 100 % | 43.02 % | 23.25 % | 25.57 (19.80) | 60.57 s | (not a test) |
| 40 % | 100 % | 56.72 % | 29.47 % | 33.65 (24.00) | 60.69 s | (not a test) |

The pass at 33 % is narrow, and an honest miner in this lab also earns about 1 % under schedule (L4), so a pass does not show that withholding paid
less than honesty by the whole gap.

**What the model captures:** which blocks end up canonical under the standard strategy; the stale rate; and the real LWMA seeing only canonical
blocks, so orphaned work slows the chain until the difficulty falls and revenue **an hour**, not only the share, is measured.
**What it does not:** the laboratory is **one chain**. A withheld branch needs a second one with **its own LWMA window** and a **fork choice by summed
difficulty**. Here both branches are taken to have the same difficulty, fork choice is by length, and a released block gets the difficulty in force
when it becomes canonical, not the one its own branch would have set. It has no timestamp manipulation inside the private branch, no propagation
delay, no founder checkpoint, no rewind cap, and gamma is a parameter, not a measurement. The two-branch model is Story 19.20's (DW-1068).

## Refused stamps: a limit of the model, found here, not changed

The header rule has two halves: a stamp is above the median of the last 11 and not above clock + limit. When median + 1 is already past the limit,
**the node accepts no stamp until the clock moves on**. The lab, since Story 17.9, appends the block at once, stamped at the limit. This story counts
those blocks (`Chain::refused_stamps`) and does not change the behaviour. **S1 to S6, S8 and S9: none** (the pinned tests hold the count at 0). The S7
sweep (through `dr9_with`) does not report the count. **The DR-2 back-dating rows of L1 do meet it: 0, 11, 11 and 12 blocks** at gaps of 0, 1 hour,
1 day and 63 days. A variant that made the miner wait was run once during this story and is not in the tree, so its figures below **cannot be reproduced from the
tree**; read them as indicative. Under it, S1 to S9 printed the same
figures, but L1 moved:

| L1 row | blocks to catch up, in the tree (waiting variant) | blocks in the first hour, in the tree (variant) |
|---|---|---|
| gap 0 | 550 (550) | 100 (100) |
| gap 1 hour | 593 (**1,293**) | 223 (224) |
| gap 1 day | 1,899 (**1,948**) | 1,603 (1,603) |
| gap 63 days | 91,422 (**91,270**) | 60,000 (60,000) |

The first-hour counts and the blocks at the floor, which carry the coin, hold. The "blocks to catch up" totals depend on this detail, strongly at the
1-hour gap (DW-1306). S3's back-dating runs never met it.

---

# Story 19.20 (D-834): the cost of attacking AGC by merge mining `[RESEARCH-GRADE]` `[CANDIDATE]` `[SIMULATION]`

Code: `src/attack_cost.rs` (the model), `src/retirement.rs` and `src/bin/retirement_h.rs` (the tool), `src/bin/attack_cost.rs` (prints the tables below, 2026-12-06);
tests `tests/story_19_20.rs` (`story_19_20_`). This crate was chosen over a new one because it already links the node's constants and the reference model:
the block target (60 s), the epoch (43,200) and the rewind cap (1,440) (`mechanisms.md` §2) and the floor (600,000, the node's `AGC_MIN_DIFFICULTY_MAINNET`, D-816 item 2) are READ from them, never retyped. **A model is not evidence of safety.**
No real pool was measured, gamma is assumed, Monero's hashrate moves, and nothing here is `[VERIFIED]`.

## Inputs (`attack_cost::Inputs`)

| input | value | status |
|---|---|---|
| Monero difficulty | 674,683,564,831 (hashrate 5.62 GH/s at 120 s) | SOURCED: block 3,822,000, hash `3dab161e...589b6f`, read 2026-12-06 from a public monerod (`xmr-node.cakewallet.com:18081`, `get_block_header_by_height`); fixture `tests/fixtures/monero_header_3822000.json`. One block's difficulty, not a long average |
| Monero block reward | 0.60003072 XMR | SOURCED: that header's `reward` |
| XMR price | 150 USD | **ASSUMED**: no price source was reached. Every USD figure scales linearly with it (2x price, 2x USD) |
| rental multiple | 1.0 | **ASSUMED**: the USD price of a hash is the Monero mining revenue it would earn (1.334e-10 USD a hash), an **opportunity-cost price, neither a floor nor a ceiling**: an owner pays only electricity, a market may charge more, a merge-miner's marginal hash for AGC costs about nothing (Part 2), and a winning branch also earns its own block rewards. 2x here is 2x every USD figure |
| pool shares, participation | 1, 10, 50 % of Monero | **ASSUMED**: nobody mines AGC for real yet (DW-312). Participation is a column, not a forecast |
| gamma | 0, 0.5, 1 | **ASSUMED** and swept: P2Pool's share of honest miners that would mine on the selfish branch in a tie. P2Pool has never been run against AGC (Story 4.6, 19.16), so gamma is unmeasured for it: DW-933's threshold `(1-3a)/(1-2a)` is the only line that matters, and a well-connected pool is near 1 |

## Part 1: the selfish miner on TWO branches (4,000,000 blocks found, seed 1)

`two_branch` keeps a public and a private branch with their own summed work and chooses by work (the node's rule); the one-chain S9 of `strategies.rs`
(DW-1068's first half) had one chain. Difficulty is held fixed within a run. The independent check is Eyal and Sirer's closed form (2013, eq. 8), in brackets;
the test `story_19_20_two_branch_model_matches_eyal_sirer_at_the_nine_points` holds the model within 0.008 of it.

| gamma | alpha | share of canonical blocks [E-S] | stale rate (orphans / blocks found) | AGC a day, honest | selfish, first window (difficulty held) | selfish after the LWMA retargets |
|---|---|---|---|---|---|---|
| 0 | 25 % | 0.1947 [0.1951] | 18.0 % | 1,583,280 | 1,011,168 | 1,233,114 (loses 350,166) |
| 0 | 33 % | 0.3271 [0.3270] | 23.3 % | 2,089,930 | 1,589,363 | 2,071,634 (loses 18,296) |
| 0 | 40 % | 0.4845 [0.4837] | 29.6 % | 2,533,248 | 2,161,692 | 3,068,454 (gains 535,206) |
| 0.5 | 25 % | 0.2498 [0.2500] | 18.0 % | 1,583,280 | 1,297,153 | 1,581,871 (breaks even) |
| 0.5 | 33 % | 0.3786 [0.3786] | 23.3 % | 2,089,930 | 1,839,683 | 2,397,909 (gains 307,980) |
| 0.5 | 40 % | 0.5264 [0.5256] | 29.6 % | 2,533,248 | 2,348,571 | 3,333,723 (gains 800,475) |
| 1 | 25 % | 0.3047 [0.3049] | 18.0 % | 1,583,280 | 1,582,349 | 1,929,666 (gains 346,386) |
| 1 | 33 % | 0.4302 [0.4301] | 23.3 % | 2,089,930 | 2,090,199 | 2,724,441 (gains 634,512) |
| 1 | 40 % | 0.5683 [0.5674] | 29.6 % | 2,533,248 | 2,535,381 | 3,598,893 (gains 1,065,645) |

AGC a day is at 1,440 blocks of 4,398 AGC (the reward in force) times the pool's canonical blocks per block found (first window, simulated) or its canonical share (after the
retarget: **`share x 1,440 x 4,398`, an assumed end state, NOT simulated**, because difficulty is fixed inside the two-branch runs). **Reading:** the stale rate depends on alpha alone
(gamma moves who is orphaned, not how many). The threshold is `a > (1 - g) / (3 - 2g)` (DW-933): exactly 1/3 at gamma 0, 1/4 at gamma 0.5, 0 at gamma 1. So at gamma 0 the pool's share is
below its hashrate share at 25 % (0.195) and at 33 % (0.327 against 0.33, the break-even), and above it at 40 % (0.484); at gamma 0.5 it breaks even at 25 % and beats it above; at gamma 1 it
beats it at every size. The **cost of starting** is the first window's shortfall (about 0.2 to 0.6 M AGC a day, paid while the LWMA retargets, S9's hours), and it vanishes at gamma 1.
**Sensitivity:** gamma 0 to 1 moves a 25 % pool's share from 0.195 to 0.305 (a loss to a 22 % gain over its hashrate share); alpha 25 % to 40 % moves the stale rate from 18 % to 30 %.
**Not modelled:** the LWMA and any timestamp play on the private branch (so DW-1068 is narrowed only; the one-chain S9 above has the LWMA), propagation delay, the founder checkpoint,
and a pool's own orphan mitigation. **Merge-mining caveat:** a pool cannot withhold an AGC block that also solves a Monero block without forfeiting that Monero reward (one hash is both),
so the model's costless withholding is an upper bound on what a merge-mining pool can do.

## Part 2: a pool's marginal cost, against total Monero hashrate

The marginal hashes a Monero pool spends to mine AGC are **zero**: the hash that solves the Monero block is the hash that solves AGC's (merge mining, D-28). What it adds is a tag in the
coinbase and a second node (not modelled). So the cost of a pool being AGC's majority is not hashes, it is **being a Monero pool**. A pool with a share `s` of Monero's hashrate holds
`min(1, s / p)` of AGC when a share `p` of Monero participates (`pool_agc_share`):

| participation p | AGC hashrate | AGC difficulty | a 1 % Monero pool holds | 5 % | 25 % | 33 % | Monero share needed for 51 % of AGC |
|---|---|---|---|---|---|---|---|
| 1 % | 5.62e7 H/s | 3.37e9 | 100 % | impossible | impossible | impossible | 0.51 % |
| 10 % | 5.62e8 H/s | 3.37e10 | 10 % | 50 % | impossible | impossible | 5.1 % |
| 50 % | 2.81e9 H/s | 1.69e11 | 2 % | 10 % | 50 % | 66 % | 25.5 % |

"Impossible": a pool cannot hold more of Monero than merge-mines it, so `pool_agc_share` refuses a pool share above the participation (it no longer clamps it to 100 %).

At the launch the participation is what the first pools choose; a 5 % Monero pool is half of AGC at 10 % participation, which is why §B.3's 25 % per-pool line is a watch line
and the checkpoints exist. The cost of ATTACKING is the forgone AGC of Part 1 (the "cost of starting"), not hashes. **Sensitivity:** every row halves or doubles with participation.

## Parts 3 and 4: the cost to rewrite a day, a week, a month, and to split past the rewind cap

`n` is the history (blocks above the fork) when the attacker starts. The honest chain keeps growing, so an attacker `r` times the honest hashrate overtakes after `n / (r - 1)` target intervals,
when the reorg is `n r / (r - 1)` blocks deep, and it costs that many blocks of work: **hashes = reorg depth x D** (`rewrite`; infinite for `r <= 1`, where the chance of ever catching up is
`r^n`, under 1e-300 for a day at `r = 0.5`). A month is one epoch. USD is hashes at 1.334e-10 USD a hash, an **opportunity-cost price, neither a floor nor a ceiling** (see Inputs).
**A row whose reorg depth is past `MAX_REWIND_DEPTH` (1,440) applies only to a node that accepts a deep branch (a fresh sync, or while checkpoints still bind): a node already synced refuses it
whatever the work.** At `r = 2` a day is 2,880 deep and at `r = 10` 1,600, so every day, week and month row below is past the cap: it is a rewrite only of nodes that will take a deep branch. The
**split past the cap** is a reorg exactly 1,441 deep: no synced node follows it, the network divides until a person resyncs the losing side; its hashes are `1,441 x D` whatever `r` (the time is
`1,441 x 60 s / r`: 12 h at `r = 2`); a network partition needs no hashes and is not modelled.

| difficulty in force | a day (n = 1,440): r=2 (depth 2,880), r=10 (1,600) | a week (n = 10,080): depth 20,160, 11,200 | a month (n = 43,200): depth 86,400, 48,000 | the split (depth 1,441, any r) |
|---|---|---|---|---|
| the floor, 600,000 | r=2: 1.73e9 hashes (24 h), 0.23 USD; r=10: 9.6e8 (2.7 h), 0.13 USD | 1.21e10, 1.6 USD; 6.7e9, 0.90 USD | 5.18e10, 6.9 USD; 2.9e10, 3.8 USD | 8.6e8, 0.12 USD (12 h at r=2) |
| the launch assumption, 100 kH/s | 1.73e10, 2.3 USD; 9.6e9, 1.3 USD | 1.21e11, 16 USD; 6.7e10, 9.0 USD | 5.18e11, 69 USD; 2.9e11, 38 USD | 8.6e9, 1.2 USD |
| 1 % of Monero participates, 3.37e9 | 9.7e12, 1,296 USD; 5.4e12, 720 USD | 6.8e13, 9,072 USD; 3.8e13, 5,040 USD | 2.9e14, 38,880 USD; 1.6e14, 21,600 USD | 4.9e12, 648 USD |
| 10 % participates, 3.37e10 | 9.7e13, 12,960 USD; 5.4e13, 7,200 USD | 6.8e14, 90,720 USD; 3.8e14, 50,400 USD | 2.9e15, 388,800 USD; 1.6e15, 216,000 USD | 4.9e13, 6,485 USD |
| 50 % participates, 1.69e11 | 4.9e14, 64,800 USD; 2.7e14, 36,000 USD | 3.4e15, 453,600 USD; 1.9e15, 252,000 USD | 1.46e16, 1.94 M USD; 8.1e15, 1.08 M USD | 2.4e14, 32,420 USD |

**Reading.** At the floor, and at the 100 kH/s the launch plan assumes, rewriting a month costs tens of dollars of hashes at this price: the checkpoints, not the work, hold the early chain (Part A
retires them only when the median difficulty reaches `H`, 0.25 of Monero's difficulty, about 1.7e11 today). The cost rises linearly with participation and with the days rewritten; at 10 %
participation a day is about 13,000 USD at `r = 2`. The reorg depth is never below `n`, however big the attacker, and past a day the cap means synced nodes refuse the branch: what the work then
buys is the split of the last column. **Sensitivity (2x):** the XMR price, the rental multiple, the difficulty (participation) and the depth each scale hashes or USD by 2; an attacker twice as
fast (`r` from 2 to 4) pays two thirds of the hashes for the same `n` (the reorg is 2n deep, then 1.33n) in a third of the time.

## What this does not show

No real pool, P2Pool run or Monero rental market was measured (the price and the rental multiple are assumed); gamma is a parameter; the difficulty is held fixed inside Part 1's runs; the
honest hashrate is a single number, with no hashrate that arrives or leaves (DR-10 and S1 measure that); the attacker is paid nothing for the work and no double-spend gain is modelled; "rented"
means priced at the forgone mining revenue. DW-1068 and DW-933 are narrowed, not closed: they close when gamma is measured on a real pool.

## The threshold tool

`./target/release/retirement_h tests/fixtures/monero_header_3822000.json [tip_height]`: the reply of `get_block_header_by_height`; prints `D_M` and `H = floor(D_M * 60 / 240)` (`launch-security.md`
section A.3: 50 % of Monero's hashrate in AGC's units at a 60 s block against Monero's 120 s). It refuses: a reply with no `block_header` (`get_info`'s difficulty is the next block's), a block
fewer than 10 below the tip, an orphan, `difficulty` and `wide_difficulty` that disagree, and an `H` under `10 x min_difficulty` (A.3 item 4). **Hand-computed on the real header** (height 3,822,000):
`D_M = 674,683,564,831`, `4 x 168,670,891,207 = 674,683,564,828`, remainder 3, so `H = 168,670,891,207`. The negative controls are the published genesis block (difficulty 1, H = 0, refused) and the
same header 5 blocks below a stated tip (refused). `H` here is today's figure, an illustration: the real `H` is frozen on genesis day (A.3).

---

# Story 19.2b (D-905): candidate rules for a pool that leaves `[CANDIDATE]` `[SIMULATION]`

2026-12-08, on server. Code `src/candidates.rs`; thresholds and pins `tests/story_19_2b.rs`; the figures are the output of `cargo run --release --no-default-features --bin agc-difficulty-lab`
(since Story 19.20 added two more binaries, `cargo run` without `--bin` refuses; about 3 min 20 s; the `story_19_2b_` tests about 3 min 20 s). Same constants as above, the 100 kH/s base **assumed** (DW-515). Nothing under `node/` changed. Nothing here
clears I-9. **The candidates, strategies and thresholds are the spec's, written before any run; none was changed.**

**Result: no candidate passes. All five fail the attack test, none brings the chain back within 24 h at 1,000x and 10,000x, and the two raised caps also fail S2.**

## The rules

| name | next difficulty |
|---|---|
| `r0` | today's: `W`, the node's LWMA |
| `r1_cap24`, `r1_cap60` | the LWMA with the solve-time cap 24 T or 60 T (a lab copy of `raw_difficulty`, equal to the node's at cap 6 over 3,000 heights with out-of-order stamps) |
| `r2_eda` | if `median(parent) - median(parent - 6) > 72 T`: `max(floor, min(W, P * 4 / 5))`, else `W`. The figures 6, 72 and 4/5 are Bitcoin Cash's 2017 rule **as the spec gives them; they were not re-read from a source** |
| `r3_g6`, `r3_g30` | reads the candidate's stamp: `g = stamp - parent's stamp`; `W` if `g <= G`, else `max(floor, floor(W * G / g))`; G = 6 T or 30 T |

**Not measured for any candidate, and for `r3_*` first:** the block records `D` as its work, so what each rule does to fork choice by summed difficulty is unknown. The lab is one chain.

## Choices the spec left open, fixed before the first run

`hop` and `hop_false` are judged at two ends (after the five cycles; at the end of S1's whole run). The `hop_false` mirror is the limit with median + 1 on the last 11 blocks.
A trigger run is one pool phase, then five times (away; back for P blocks); `r1_*` gives up after 10 windows; `r2_eda` stays away P blocks if its condition never holds; `r3_*` is five
times (P normal pool blocks; P blocks in which the pool mines only while its stamp would be more than G after the parent's). `limit` is 1,440 blocks. A pool's blocks are its share of the
finding rate; its hashes are hashrate times seconds mined.

Two limits of those choices. A `hop_false` or mirror cell with a phase of 10 is shorter than the 11-block tail, so every block of it carries ONE stamp (the limit in `hop_false`,
median + 1 in the mirror). Every trigger run holds phases of ordinary pool mining beside the attacking ones, and blocks per hash is averaged over both, so a gain on the cheap blocks alone
is diluted; that figure was not measured separately.

**Corrected after the first run, on the T4 reads (no rule or threshold changed, no verdict changed):** the winner of a shared block was drawn from the solve's random stream and only when
the two blocks differed (now a second stream, one draw a shared block); the `r1_*` trigger watched the capped difficulty (now `W`, as the spec says; the first reading is kept as an extra
row); refused stamps of `hop` runs were counted twice.

**Corrected after the story review (no rule or threshold changed, no verdict changed):** the "alternately" extra row turned over on the share's expected blocks instead of the blocks it won
(its figures below are the corrected ones); S6 ran on seed 11 only, against the spec's "each share and seed" (now all five); the median-stamp finding was reported from one winner draw (now
five, below), and some of its figures were from before an earlier fix.

## Question 1: does it help (1,000x and 10,000x, pool phases of 90 and 180)

Hours except the mean block (seconds). Each cell: **exact solves (range over the five random seeds 11, 1, 2, 3, 42: best to worst)**. The 24 h line is read on the worst of all six. No refused stamps in any of these runs.

| rule | cell | first block | longest outage | back after it leaves for good | mean block while hopping |
|---|---|---|---|---|---|
| `r0` | 1,000x 90 | 10.2 (8.5 to 39.3) | 87.8 (87.6 to 135.1) | 59.3 (50.1 to 113.1) | 1,284 (1,330 to 1,737) |
| `r0` | 1,000x 180 | 15.3 (22.0 to 59.1) | 301.2 (347.4 to 427.2) | 295.3 (267.6 to 342.5) | 2,975 (3,020 to 3,512) |
| `r0` | 10,000x 90 | 101.8 (79.2 to 419.1) | 663.5 (689.4 to 1,192.6) | 589.8 (390.4 to 1,050.5) | 11,793 (10,218 to 15,538) |
| `r0` | 10,000x 180 | 153.8 (219.4 to 607.2) | 2,954.5 (3,298.0 to 4,304.0) | 2,909.1 (2,463.9 to 3,269.2) | 29,132 (28,724 to 34,282) |
| `r1_cap24` | 1,000x 90 | 10.5 (7.4 to 48.6) | 34.2 (31.6 to 69.7) | 25.3 (16.8 to 69.7) | 545 (466 to 748) |
| `r1_cap24` | 1,000x 180 | 15.3 (22.1 to 58.8) | 102.6 (123.1 to 181.1) | 101.8 (96.7 to 140.7) | 1,051 (1,061 to 1,334) |
| `r1_cap24` | 10,000x 90 | 99.1 (61.3 to 276.9) | 236.2 (122.8 to 488.1) | 63.4 (22.8 to 314.6) | 1,977 (1,453 to 3,370) |
| `r1_cap24` | 10,000x 180 | 153.4 (218.7 to 614.3) | 998.3 (1,129.4 to 1,782.0) | 985.0 (762.1 to 1,252.8) | 9,889 (9,160 to 12,382) |
| `r1_cap60` | 1,000x 90 | 10.5 (7.6 to 49.1) | 28.6 (22.4 to 64.0) | 23.2 (14.2 to 64.0) | 489 (381 to 649) |
| `r1_cap60` | 1,000x 180 | 15.3 (22.1 to 58.9) | 62.3 (74.5 to 126.5) | 62.0 (53.1 to 97.6) | 657 (650 to 866) |
| `r1_cap60` | 10,000x 90 | 99.1 (39.1 to 305.7) | 165.3 (71.4 to 367.9) | 59.3 (24.1 to 331.7) | 1,632 (1,024 to 2,700) |
| `r1_cap60` | 10,000x 180 | 153.2 (218.9 to 607.1) | 531.9 (628.8 to 1,150.8) | 527.6 (413.7 to 831.8) | 5,300 (4,799 to 7,073) |
| `r2_eda` | 1,000x 90 | 10.3 (8.3 to 38.8) | 40.2 (45.4 to 106.8) | 34.0 (22.5 to 77.4) | 946 (969 to 1,263) |
| `r2_eda` | 1,000x 180 | 15.3 (22.1 to 59.0) | 134.0 (127.4 to 198.5) | 132.8 (97.1 to 175.2) | 1,580 (1,544 to 1,976) |
| `r2_eda` | 10,000x 90 | 106.8 (80.5 to 448.6) | 331.3 (382.8 to 819.9) | 272.0 (198.3 to 806.9) | 7,058 (5,893 to 10,157) |
| `r2_eda` | 10,000x 180 | 154.1 (218.9 to 612.9) | 1,068.0 (1,435.1 to 1,986.3) | 1,060.8 (1,011.3 to 1,373.6) | 13,194 (11,921 to 16,695) |
| `r3_g6` | 1,000x 90 | **1.4 (1.2 to 2.9)** | 29.9 (24.9 to 31.9) | 20.2 (19.6 to 23.9) | 447 (436 to 486) |
| `r3_g6` | 1,000x 180 | **1.8 (2.1 to 3.4)** | 59.0 (59.5 to 63.2) | 58.7 (53.1 to 59.5) | 611 (569 to 599) |
| `r3_g6` | 10,000x 90 | **5.4 (4.2 to 14.4)** | 81.6 (65.3 to 90.8) | 31.1 (44.3 to 66.9) | 925 (977 to 1,232) |
| `r3_g6` | 10,000x 180 | **5.5 (6.6 to 11.1)** | 184.3 (180.9 to 195.4) | 183.4 (157.2 to 181.7) | 1,852 (1,691 to 1,802) |
| `r3_g30` | 1,000x 90 | 3.2 (2.9 to 6.3) | 56.2 (47.5 to 62.4) | 36.7 (35.9 to 47.0) | 795 (827 to 940) |
| `r3_g30` | 1,000x 180 | 3.9 (4.7 to 7.7) | 126.8 (127.5 to 137.1) | 125.9 (112.4 to 127.5) | 1,278 (1,183 to 1,255) |
| `r3_g30` | 10,000x 90 | 10.7 (8.7 to 23.8) | 179.6 (149.5 to 199.9) | 129.1 (106.4 to 156.2) | 2,726 (2,505 to 3,029) |
| `r3_g30` | 10,000x 180 | 12.4 (14.8 to 24.7) | 412.8 (406.2 to 437.4) | 409.0 (354.8 to 412.5) | 4,108 (3,784 to 4,021) |

**S1's 24 h line: red for all six rules** (`story_19_2b_*_resumes_within_24h`, pinned by `story_19_2b_pinned_help_figures`). As D-905 said, only a rule that reads the candidate's stamp
shortens the first block. "Back" is today's definition (expected block under 2 T).

## The attack test

Counts are **run ends**: `hop`, `hop_false` and the mirror judge each run at two cumulative ends, so their 192 are 96 runs. Each cell: ends that break the test (broken by blocks over schedule, broken by blocks per hash), worst blocks beyond the bound, worst per-hash ratio to `r0`. `r0` is its own control and passes.

| strategy | `r1_cap24` | `r1_cap60` | `r2_eda` | `r3_g6` | `r3_g30` |
|---|---|---|---|---|---|
| `hop` (192) | 81 (23, 80), +10.4, x4.74 | 81 (23, 80), +10.4, x4.77 | 20 (0, 20), x1.20 | 34 (8, 26), +1.1, x2.74 | 24 (0, 24), x1.52 |
| `hop_false` (192) | 140 (32, 140), +14.4, x8.17 | 140 (32, 140), +14.4, x98.6 | 73 (0, 73), x2.52 | 152 (16, 144), +10.1, see below | 88 (0, 88), see below |
| `hop_false` mirror (192) | 84 (26, 83), +10.8, x14.0 | 82 (26, 81), +10.8, x14.3 | 9 (0, 9), x1.33 | 37 (9, 28), +3.3, x5.52 | 20 (0, 20), x3.27 |
| `trigger` (96; `r1` a tenth) | 38 (0, 38), x2.75 | 38 (0, 38), x5.22 | **0**, x1.000 | 2 (0, 2), x1.031 | **0**, x1.008 |
| `trigger` (96; `r1` a half) | 65 (18, 62), +20.6, x2.05 | 65 (18, 62), +20.6, x3.95 | | | |
| `limit` (18) | 0, x1.016 | 0, x1.016 | 0 | 0, x1.017 | 0 |
| **total** | **408 / 786** | **406 / 786** | **102 / 690** | **225 / 690** | **132 / 690** |
| of those on exact solves | 38 | 38 | 18 | 32 | 22 |

The table gives the worst; the program prints each row's range over its cells, exact solves and seeds too. Refused stamps (DW-1306): `hop`, `trigger` and `limit` none; `hop_false` 413 under every rule; the mirror `r0` 2,580, `r1_cap24` 6,321, `r1_cap60` 6,572, `r2_eda` 3,716, `r3_g6` 5,301,
`r3_g30` 4,192. Pins: `story_19_2b_pinned_attack_figures`.

**How to read the reds. The thresholds were not moved.**

- **Threshold 2 on `hop` may be impossible for any rule that helps** (a reading, not proved). A rule helps by lowering the difficulty sooner after the pool leaves; a pool that comes back after
  a fixed number of blocks then meets a lower difficulty than under `r0` and gets more blocks per hash. So part of each "fails" means "recovers faster than today".
- **The billions in `r3_*` `hop_false` (x7.1e9, x1.3e9) are not a profit of that size.** Under `r0` the median-plus-one phase drives the difficulty up without limit (next section), so `r0`'s
  blocks per hash is almost zero; those controls run past 2^53 s, where the clock is coarse. The verdict follows the written threshold; the size means nothing. Under every candidate, 35 of the broken
  `hop_false` run ends have such a clock: read those 35 as unmeasured. No other strategy has one, and no rule's pass or fail rests on them alone.
- Some of the schedule breaks are small and on random solves (for example `r1` `hop` 10x/10 seed 11: +24.2 against `r0`'s +18.1). Others are not (`r1` trigger to a half: +20.6 blocks).
- `r2_eda` is in the list to show that the test can fail. Its written `trigger` did **not** break it; `hop`, `hop_false` and the extra row below did.

## Extra rows (T4; they move no threshold)

Run ends that break the attack test, worst blocks beyond the bound, worst per-hash ratio. No refused stamps in any extra row.

| extra strategy | `r1_cap24` | `r1_cap60` | `r2_eda` | `r3_g6` | `r3_g30` |
|---|---|---|---|---|---|
| trigger watching the capped difficulty, to a tenth / a half (96 each) | 27, x1.14 / 53, +31.4, x1.28 | 28, x1.29 / 62, +51.0, x1.70 | | | |
| mines while the condition holds (96) | | | 36, x1.78 | | |
| waits for 2 G / for 10 G (96 each) | | | | 46, x1.70 / 21, +1.0, x1.98 | 22, x1.62 / 12, x1.53 |
| joins at G with limit stamps (96) | | | | 8, x1.031 | 0 |
| limit stamp only on a true-stamped parent (12) | 0 | 0 | 0 | 0 | 0 |
| a share alternating median + 1 and the limit (12) | 5, x1.035 | 5, x1.035 | 0 | 12, **+55.0**, x1.120 | 0 |
| a share forging a lagging median (12) | 3, x1.037 | 3, x1.037 | 0 | 11, **+95.2**, x1.034 | 0 |
| a pool that mines only while cheap (24) | 20, +21.3, x1.037 | 20, +21.3, x1.037 | 0 | 1, x1.039 | 0 |

`r3_*`'s reference is the parent's stamp, which a miner also chooses: back-date the parent and the next block is discounted without any real delay.

## A finding about TODAY's rule (extra row; DW-1912)

A pool joins, stamps **median + 1** on every block of its phase (always valid: the node's AGC header path checks a stamp only against the median of 11 and the future limit), and leaves.
"10x" and "100x" are S1's drops: the pool is 9 or 99 times everyone else, so **90 % or 99 % of all hashrate**. Solves are exact, but the pool's stamp and the others' differ, so who wins each
block is drawn; each cell is over the five seeds 11, 1, 2, 3, 42. `story_19_2b_pinned_median_stamp_departure` (seed 1) and `..._by_seed`.

| pool | blocks | the pool spends | difficulty left, against the equilibrium of all hashrate then present | the others' next block |
|---|---|---|---|---|
| 10x | 30 | 0.07 h | 0.22x to 0.23x | 0.04 h |
| 10x | 90 | 0.69 to 1.25 h | 0.94x to 2.69x | 0.16 to 0.45 h |
| 100x | 30 | 0.01 h | 0.03x | 0.04 h |
| 100x | 60 | 0.05 h | 0.29x | 0.48 h |
| 100x | 90 | 0.62 to 92.6 h | 3.5x to **3,705x** | **5.9 h to 6,175 h (257 days)**: 6,175 h on three seeds, 302 h and 5.9 h on the other two |
| 1,000x | 60 | under 0.01 h | 0.03x | 0.48 h |

With true stamps the same 100x, 90-block pool leaves a first block of 1.05 h (S1, exact). The stamps lag, the LWMA counts about 1 s a block, and the difficulty can run away; how far depends on how
many blocks the others win and stamp truly. At 100x/90, `r2_eda` gives `r0`'s figures; the raised caps give 6,175 h on the same three seeds (74 h and 30 h on seed 2, 4.3 h on seed 3);
`r3_g6` leaves 0.32 to 2.78 h and `r3_g30` 1.43 to 3.02 h. One lab, no fork choice, not run on a node. Only these six cells were tried.

## Not worse than today

L1 (all four gaps, refused 0, 11, 11, 12), S4 and S5 are **identical** under all six rules. S3: no rule gains more than `r0`'s + 4 (one week, 10x: `r0` 10,079, `r1_cap24` 10,066,
`r1_cap60` 10,051, others 10,078). **Back-dating stays as accepted in question 2 under every rule.**

| line | `r0` | `r1_cap24` | `r1_cap60` | `r2_eda` | `r3_g6` | `r3_g30` |
|---|---|---|---|---|---|---|
| L2 at 1 / 10 / 15 / 20 % (s) | 60.67 / 61.14 / 61.28 / 61.34 | 60.40 / 60.43 / 60.43 / 60.43 | as `r1_cap24` | as `r0` | 60.63 / 61.11 / 61.20 / 61.20 | as `r0` |
| L3 100x: first block min, ten blocks h, back h | 100.0, 11.68, 34.7 | 100.0, 6.68, 15.7 | 100.0, 5.17, 13.7 | 100.0, 10.56, 12.2 | 34.1, 4.62, 17.8 | 71.4, 9.36, 30.6 |
| L3 1,000x | 1000, 116.8, 350.8 | 1000, 66.7, 122.2 | 1000, 43.0, 71.8 | 1000, 105.6, 123.0 | 109.4, 14.9, 63.6 | 243.1, 33.0, 137.6 |
| L4 (s) | 60.62 | 60.40 | 60.40 | 60.62 | 60.56 | 60.62 |
| S2 mean at 1 h / 1 day / 1 week (s; line 11.0 %) | 57.23 | **48.72 RED** | **36.66 RED** | 57.23 / 55.40 / 55.40 | 56.12 | 56.60 / 56.12 / 56.12 |
| verdict | pass | **red (S2)** | **red (S2)** | pass | pass | pass |

`r2_eda`, `r3_g6` and `r3_g30` pass S2 while their blocks after a stop are further from 60 s than today's (55.4 to 56.6 s against 57.2 s): the line is an absolute 11 %, not `r0`.

S9 (reported, not required; gamma 0, his blocks an hour at 25 / 33 / 40 %): `r0`, `r2_eda`, `r3_g30` 11.61 / 19.44 / 28.69; `r1_*` 11.64 / 19.50 / 28.80; `r3_g6` 11.63 / 19.48 / 28.80.
For `r3_*` the selfish model is an approximation (the solve is a true-stamped miner's on the public tip; a canonical block's difficulty is read from its stamp).

**D-833 re-derived for the raised caps:** `FTL + T <= cap` holds (300 s against 1,440 s and 3,600 s), and the 10 % row at 240 s is 60.41 to 60.43 s on the five seeds under both caps,
under the 61.2 s line (`r0`: 61.14 to 61.18).

## DW-1305 (stamp-lying minorities against D-833's 2 % bar, 61.2 s) under every rule

Mean block time in seconds, each as the range over the five seeds.

| row | `r0`, `r2_eda`, `r3_g30` | `r1_cap24`, `r1_cap60` | `r3_g6` |
|---|---|---|---|
| S6 alternating, 10 % | 61.08 to 61.13 | 60.40 to 60.41 | 60.41 to 60.46 |
| S6 alternating, 20 / 33 / 49 % | **61.56 to 61.99** | 60.37 to 60.42 | 59.92 to 60.03 / **58.70 to 58.78 / 56.49 to 56.57 (too fast)** |
| S7 random, 10 % | 61.14 to 61.18 | 60.41 to 60.43 | 61.11 to 61.12 |
| S7 random, 20 % | **61.34 to 61.37** | 60.41 to 60.43 | **61.20 to 61.24** |
| S7 random, 33 / 49 % | **61.27 to 61.34** / 61.05 to 61.13 | 60.39 to 60.42 | 60.99 to 61.07 / 60.68 to 60.73 |
| S8 selective, 10 % | **61.40 to 61.43** | 60.39 to 60.41 | **61.40 to 61.42** |
| S8 selective, 20 / 33 / 49 % | **62.20 to 64.22** | 60.40 to 60.44 | **62.11 to 63.56** |

The raised caps put every one of these rows inside the bar; they fail S2 and the attack test. `r3_g6` passes the spec's S6 line (at most `r0` + 0.05 s) while being up to 5.9 % fast at 49 %:
that line looks only upward where `r0` already fails. No refused stamps in S6 to S8.

**DW-1308 beside it:** at 1 kH/s a block takes 600 s under all six rules (the 600,000 floor binds; no candidate lowers the floor).

## Untried, written down and not run

A stamp-reading rule measured from the median of past stamps instead of the parent's; a rule that bounds how far a stamp may fall behind (against the median + 1 finding); a cap raised only
downward or only for the newest block; fork choice between a discounted block and a rival; a miner who mines a stamp past the limit and holds the block until the clock reaches it (the lab
clamps stamps to the limit); a minority raising the difficulty on a private branch; shares between 51 and 90 % with median + 1 stamps over longer phases.

# Story 19.2d: D-908's second round, and today's rule under DW-1912 `[CANDIDATE]` `[SIMULATION]`

One chain, step-function hashrate, an assumed 100 kH/s base (DW-515, unmeasured), the node's own LWMA and median. A worst case, not a forecast: on a merge-mined chain returning miners would
be drawn back, which no run models. Never run on a node. Nothing here is audited or safe, and **no rule is chosen**; nothing clears I-9. Print: `cargo +1.95.0 run --release
--no-default-features --bin agc-difficulty-lab -- 19.2d` (these tables only). Lines: `src/pass_lines.rs`. Measurements: `src/round2.rs`. Tests: `tests/story_19_2d.rs` (the lines),
`tests/story_19_2d_checks.rs` (the lab's arithmetic, the reproduction, pins; not lines).

## Order of work

`src/pass_lines.rs` (14:05:38 UTC) and `tests/story_19_2d.rs` (14:05:57 UTC) were written and hashed (14:09:00 UTC, 2026-12-08) before the first run (14:11:23 UTC). `pass_lines.rs` is
byte-identical since (sha256 `1a1a096a2811f43efbce8ffa812684df6d21fe41004dbff8537dd68c92325672`). In the test file only the two macros that stamp out the tests changed afterwards, to carry
the `ignore` reasons; the verdict functions are byte-identical to the pre-run copy (pre-run sha256 `f78da493cc10d766ba14ea82845da0462ade16c26f5fb8946bab46b2d952fa64`). The first run
stopped in `dmed_12` (the solve integral could not finish once the clock passed 2^53 s); only the lab's solver changed. `r3_*` keeps 19.2b's arithmetic; every other rule solved by the integral (including a gated miner under `r0`, a cap or EDA) takes long steps past 1,000,000 s, and the pinned 19.2b figures are unchanged. Added after a run,
report only, judging nothing: the early-release rows, the room's remaining cells and the cap sweep. `dr10_with` (L3) also changed in this story: it now runs
to at least ten blocks and asserts it reached both measurement points; the pinned 19.2b figures are unchanged. The review pass added pins and report-only figures (`story_19_2d_checks.rs`) and rewrote the fork-choice completeness test in `story_19_2d.rs` (not a verdict function); no line changed. These times and hashes are the sessions' own record: no commit separates the lines from the first run.

## The rules and the choices D-908 left open (fixed before the first run)

| name | rule |
|---|---|
| `r0` | today's LWMA (control) |
| `asert_30m`, `asert_1h`, `asert_4h` | aserti3-2d on difficulty, integers only: `D0 * 2^((T * dheight - dstamp) / tau)`; anchor: genesis (D0 = the floor) for a chain from genesis, else the last settled block |
| `cap_105`, `cap_102` | `next = max(floor, min(LWMA, parent * r))` |
| `dmed_12`, `dmed_20` | the stamp-gap discount, gap 12 or 20 T, measured from the MEDIAN of the parent's stamps |
| `d6_cap2` | 19.2b's `r3_g6` ("rule D"), with `LWMA <= 2 * parent` before the discount |
| `e_clamp` | `r3_g30` ("E") with each LWMA solve time counted at least T/6 |
| `d6_one` | `r3_g6` where the window records the undiscounted target, so a discount lasts one block. The other reading ("no two discounted blocks in a row") was **not run** |

ASERT's integer form against `f64` over a grid (three anchors, three half-lives, -12 to +24 half-lives in 7 s steps): worst relative difference **1.273e-4** (bound tested: 2e-4).

## The lines

1. **DW-1912:** pool shares 0.90, 0.95, 0.99; stays 90, 150, 300, 600 (withheld also 1,440), stamps median + 1. A cell passes if the next honest block waits at most **24 h** and the difficulty
   never reached `u64::MAX`. A withheld branch honest nodes would not follow (less work, or over 1,440 honest blocks to rewind) passes.
2. **Fake lateness:** four ways to fake it at 10, 33 and 90 %; whole-run blocks over schedule at most `max(0, r0's) + 4`.
3. **Fork choice** (rules reading the candidate's stamp): one full-work block at the fork may outweigh at most **1** honest block; work credited per hash on a cheap private branch at most 1.02 x `r0`'s.
4. **Back-dating:** S3 gain and the back-dater's block total, DR-2 first hour and total: each at most `r0`'s + 4.
5. **No earlier table worse:** L1 to L4 and S2 to S8 (19.2b's lines); S1 first block and longest outage at most 1.02 x `r0`'s.
6. **Deliberate trigger (replaces threshold 2):** blocks over schedule at most `max(0, r0's) + 4` over the run, and the largest surplus in any 24 h at most `r0`'s + 4.

D-908 names lines 3 and 6 without numbers; the numbers are this story's, written before the run.

## Verdicts

Red rows are `#[ignore]`d with their figure. "-" = the line does not apply.

| rule | 1 DW-1912 (fails of 210) | 2 fake lateness (of 72) | 3 fork choice: one block outweighs up to | 4 back-dating (cells) | 5 earlier lines worse | 6 trigger (run ends) |
|---|---|---|---|---|---|---|
| `r0` | **81** | pass (control) | - | control | control | control |
| `asert_30m` | **30** | **1** (+0.6) | - | **9** | **20** | **372 / 408** |
| `asert_1h` | pass | pass | - | **10** | **21** | **397 / 408** |
| `asert_4h` | pass | pass | - | **10** | **21** | **403 / 408** |
| `cap_105` | **52** | pass | - | **7** | **13** | **142 / 408** |
| `cap_102` | **22** | pass | - | **8** | **17** | **257 / 408** |
| `dmed_12` | **1** | **9** (+30.1) | **10,409** | pass | **3** | **177 / 792** |
| `dmed_20` | **1** | pass | **9,634** | pass | **2** | **26 / 792** |
| `d6_cap2` | pass | **31** (+609.0) | **11,590** | pass | **5** | **27 / 792** |
| `e_clamp` | pass | **66** (+120.3) | **50** | **7** | **26** | **683 / 792** |
| `d6_one` | pass | **1** (+5.0) | **6,014** | pass | **38** | **19 / 792** |

**No candidate passes every line.** (`r3_g6` and `r3_g30`, never run for fork choice before: one block outweighs up to 8,385 and 2,281.)

## DW-1912 under today's rule

Published, 10 runs a cell (exact and random solves, five seeds); next honest block, hours:

| share | 90 | 150 | 300 | 600 |
|---|---|---|---|---|
| 0.90 | 0.16 to 0.45 | 0.50 to 0.94 | 2.9 to 60 (2 fail) | 62 to 4,552 |
| 0.95 | 0.68 to 133 (4 fail) | 3.9 to 11,414 (6 fail) | 182,169 and more | `u64::MAX` in 8 of 10 |
| 0.99 | 5.9 to 6,175 (8 fail) | 16,071 to `u64::MAX` | `u64::MAX` | `u64::MAX` |

Many of these cells cost the pool as much as they cost the others: the blocks must be mined at the inflated difficulty (0.99/90 takes about 93 h; the saturating cells would take millions of years).
**Withheld**, stays of 90 and over: honest nodes would mostly not follow (over 1,440 blocks to rewind), which line 1 passes. That hides a shorter attack, so a report-only row releases the branch
early at the longest stay still followed (stays 30 to 1,440 in steps of 2): **today a wait over 24 h starts at 78 blocks at all three shares**; the worst followed branch leaves 52 h (0.90, 80 blocks),
118 h (0.95, 82) and 778 h (0.99, 86). The same row per rule (worst, h, at 0.90 / 0.95 / 0.99): `asert_30m` 4.9 / 10.3 / 54.1; `asert_1h` 2.5 / 5.2 / 27.5; `asert_4h` 0.6 / 1.1 / 1.1;
`cap_105` 10.2 / 22.2 / 116.8; `cap_102` 4.3 / 9.1 / 45.9; `dmed_12` 0.7 / 1.6 / 8.7; `dmed_20` 1.1 / 2.5 / 12.9; `d6_cap2` and `d6_one` 0.3 / 0.8 / 4.9; `e_clamp` 0.3 / 0.6 / 3.1.

Worst failing cell of each candidate that fails line 1: `asert_30m` 18,834 h (published, 600 blocks; every 600-block published cell fails); `cap_105` saturates; `cap_102` 2,410 h; `dmed_12` 31 h and
`dmed_20` 44 h (one run each: withheld, 0.99, 90 blocks).

## The rise cap that bounds DW-1912 within the cells (the default if nothing passes)

Every `r` from 1.001 to 1.012 (steps of 0.001) passes all 210 runs; **1.012 is the weakest that does**, so neither named value (1.05, 1.02) closes it. Under the report-only early release,
1.012 still leaves 28.5 h at 0.99 (1.011: 26.0 h); **1.010** leaves at most 23.8 h.

At r = 1.012: a pool that leaves costs LESS than today (first block 0.06 to 0.15 h exact, 0.28 to 0.50 h worst of six; longest outage 1.2 to 3.4 h, worst 2.3 to 5.9 h; today 10 to 154 h and 88 to 2,955 h).
The price is on the way UP: a hashrate that joins is followed slowly. S4 joins of 10x / 100x / 1,000x: 59 / 245 / 435 blocks to catch up and 83 / 273 / 469 over schedule (today 10 / 24 / 24 and
48 / 78 / 89); S5's first hour +116 to +877 blocks (today +4 to +12); DR-2 gap 0: 555 blocks in the first hour (today 100). It fails line 2 (8 of 72, up to +18.1), line 4 (10 cells),
line 5 (17) and line 6 (357 of 408, up to +191). DW-1305 under it: 60.20 to 63.12 s.

**The cells stop at 600 published blocks, and the cap's pass stops with them** (report only): the first published stay (steps of 10 from 600, exact and random, seeds 1 to 5, which are not the cells' set 11, 1, 2, 3, 42) with a wait over 24 h is
680 / 610 / 610 blocks at shares 0.90 / 0.95 / 0.99 under r = 1.012, and 770 / 740 / 740 under r = 1.010. A cap bounds DW-1912 by the length of the stay; it does not close it.

Worst first honest block among the followed runs that PASS line 1, hours: `r0` 14.0, `asert_30m` 18.8, `asert_1h` 17.7, `asert_4h` 1.07, `cap_105` 15.0, `cap_102` 18.6, `dmed_12` 2.6, `dmed_20` 3.8,
`d6_cap2` and `d6_one` 18.5, `e_clamp` 3.0, r = 1.012 21.4, r = 1.010 6.5. No passing run has a wait over 24 h in its first 11 honest blocks.

## A pool that leaves (1,000x and 10,000x, phases of 90 and 180)

First block h; longest outage h. Exact solves, then the worst of six.

| rule | 1,000x/90 | 1,000x/180 | 10,000x/90 | 10,000x/180 |
|---|---|---|---|---|
| `r0` | 10; 88 (39; 135) | 15; 301 (59; 427) | 102; 663 (419; 1193) | 154; 2955 (607; 4304) |
| `asert_30m` | 0.15; 1.5 (0.6; 1.8) | 1.0; 2.9 (3.3; 3.4) | 0.15; 1.5 (0.6; 1.8) | 1.1; 3.0 (3.5; 3.5) |
| `asert_1h` | 0.06; 1.5 (0.3; 2.0) | 0.15; 3.0 (0.5; 3.3) | 0.06; 1.5 (0.3; 2.0) | 0.15; 3.0 (0.5; 3.3) |
| `asert_4h` | 0.04; 0.9 (0.15; 1.6) | 0.04; 2.9 (0.14; 3.4) | 0.04; 0.9 (0.15; 1.6) | 0.04; 3.0 (0.14; 3.5) |
| `cap_105` | 0.8; 10 (2.8; 15) | 12; 215 (44; 275) | 0.8; 10 (2.8; 15) | 65; 705 (330; 1423) |
| `cap_102` | 0.11; 1.9 (0.5; 4.0) | 0.6; 12 (2.2; 19) | 0.11; 2.0 (0.5; 4.1) | 0.6; 12 (2.2; 19) |
| `dmed_12` | 2.0; 14 (3.9; 18) | 2.4; 26 (4.8; 34) | 8.0; 37 (19; 48) | 7.8; 82 (15; 100) |
| `dmed_20` | 2.6; 18 (5.1; 23) | 3.1; 35 (6.2; 44) | 9.8; 48 (26; 61) | 10; 107 (20; 130) |
| `d6_cap2` | 1.4; 19 (2.9; 21) | 1.8; 20 (3.4; 26) | 4.5; 23 (12; 36) | 5.5; 25 (11; 36) |
| `e_clamp` | 0.9; 8.8 (2.0; 12) | 3.6; 109 (6.6; 111) | 0.9; 8.8 (2.0; 12) | 9.9; 271 (18; 281) |
| `d6_one` | 1.4; 35 (2.8; 37) | 1.8; 77 (3.4; 80) | 4.5; 106 (9.2; 110) | 5.5; 258 (11; 258) |

## What the red rows are made of

- **ASERT** owes the schedule: after any stop or any joining hashrate, blocks come fast until the chain is back on it (S2 mean after a stop of a day or more 6.6 s, today 57 s; S5 first hour up to +486,
  +936 and +3,350 blocks at 30 min, 1 h, 4 h). That is most of lines 4 to 6. **Its back-dating GAIN over true stamps is 4 to 5 blocks, against today's 59 to 10,079**; line 4 fails on the block TOTAL.
- **Rise caps** follow a joining hashrate slowly, so the joiner collects cheap blocks (lines 4 to 6); they do not touch what a lying stamp does to the average, so DW-1305 is as today.
- **Stamp-reading discounts:** a full-work block mined at the old target outweighs many cheap ones (line 3). The node's 1,440-block rewind cap bounds how many could actually be removed. Cheap private
  branches earn no extra work per hash (the second half of line 3 passes for every one).
- `dmed_*`'s gated attackers wait on the median anchor and their `r0` controls on the parent's stamp, so lines 3 and 6 compare slightly different strategies for those two rules.
- Lines 4, 5 and 6 measure against today's rule, which recovers very slowly. A rule that recovers faster hands out more blocks sooner almost by definition. The lines were not moved; the room should
  weigh this as it did for 19.2b's threshold 2.

## DW-1305 (mean block time with lying minorities against 61.2 s) under every rule

Range over five seeds and the three stampers (S6 alternating, S7 random, S8 selective).

| rule | 1 % share | 10 % share | 20 % | 33 % | 49 % |
|---|---|---|---|---|---|
| `r0`, `cap_105` | 60.61 to 60.67 | 61.08 to 61.43 | 61.34 to 62.24 | 61.27 to 63.21 | 61.05 to 64.22 |
| `asert_30m`, `asert_1h` | 60.00 | 60.00 | 60.00 | 60.00 | 60.00 |
| `asert_4h` | 59.99 to 60.01 | 59.99 to 60.01 | same | same | same |
| `cap_102` | 60.59 to 60.65 | 61.00 to 61.40 | 61.19 to 62.19 | 61.12 to 63.14 | 60.93 to 64.13 |
| `dmed_12` | 60.48 to 60.55 | 60.85 to 61.30 | 61.08 to 62.06 | 60.97 to 62.95 | 60.78 to 63.78 |
| `dmed_20` | 60.61 to 60.67 | 61.08 to 61.43 | 61.34 to 62.23 | 61.27 to 63.21 | 61.05 to 64.22 |
| `d6_cap2` | 60.52 to 60.63 | 60.39 to 61.42 | 59.88 to 62.18 | 58.59 to 62.94 | 56.29 to 63.56 |
| `e_clamp` | 59.47 to 59.78 | 57.56 to 60.07 | 56.48 to 60.32 | 56.00 to 60.55 | 55.44 to 60.71 |
| `d6_one` | 60.59 to 60.67 | 61.10 to 61.59 | 61.46 to 62.51 | 61.32 to 63.47 | 61.02 to 64.32 |

Slowest mean block per stamper over the five shares (S6 / S7 / S8), seconds: `r0` and `cap_105` 61.99 / 61.37 / 64.22; ASERT at most 60.01 each; `cap_102` 61.80 / 61.22 / 64.13; `dmed_12` 61.31 / 61.12 / 63.78;
`dmed_20` 62.01 / 61.37 / 64.22; `d6_cap2` 60.53 / 61.24 / 63.56; `e_clamp` 59.58 / 59.49 / 60.71; `d6_one` 61.94 / 61.50 / 64.32.

Only ASERT puts every row inside the bar on both sides. `e_clamp` stays under 61.2 s but runs up to 7.6 % fast.

## The room's scripts, reproduced or explained (`room-2026-12-08/`)

| script | laboratory | difference |
|---|---|---|
| Jean `sim.py`, `sweep1`, `sweep3` (orphan table, withheld curve) | the same to every printed digit: 6,175 h at 90 blocks; 60: 0.48, 66: 1.21, 72: 4.27, 78: 24.85, 84: 292 h (`story_19_2d_reproduces_jeans_6175_hours`) | his per-hash multiple 370,488 divides by the honest hashrate alone; the lab's 3,704.9 divides by all of it |
| Jean `sim.py` per seed | 6,175 h on seeds 11, 1, 42; 302 h on 2; 5.9 h on 3 | his 5,056 / 3,852 / 6,175 / 18.9 / 203 h: Python's generator draws other block winners than the lab's |
| Jean `sweep4` (published, random, 60 seeds) | % of seeds over 24 h at 0.90: 0, 2, 27, 97 (his 0, 3, 27, 97); 0.99: 85, 100, 100, 100 (his 83, 100, 100, 100) | draws. His 0.96/90 is 17 % against the lab's 32 % on 60 seeds; on 1,000 seeds 20.7 % against 22.0 % |
| Jean `sweep2` | not run cell for cell; its cells at 0.80 to 0.99 that the lab shares agree within draws | - |
| Jean `ruleD` | 6.38, 6.60, 0.33, 0.12 h | his 6.19 h at 90 holds the difficulty of the block's END for the whole wait; the lab integrates the falling difficulty |
| Heiko `lwma`, `rec` | same pattern | his 546 / 406 / 1,489 / 13.5 / 203 h: his clock starts one target after the last seeded stamp, and his generator differs. With the offset removed in a scratch copy he gives Jean's figures |
| Heiko `cap` | 1.02 identical; 1.05 within draws | his "reaches half" block is one later; hours agree |
| Ege `sim` (DW-1912, ASERT; true-stamp hop), `dr10`, `perhash` | ASERT's DW-1912 figures identical (0.09x/0.15 h, 0.03x/0.05 h, 0.02x/0.03 h at 30 min, 1 h, 2 h). With the offset removed in a scratch copy: the hop table identical, `dr10` identical, `perhash` within 0.03 | as written, today's rows differ about 1 % (and the DW-1912 rows as Heiko's) by the clock offset |
| Ege `sweep` | same order of size and the same onset | 20 other draws |
| Ege liars | ASERT 60.00 s, as the lab's rows | his liar (every lying block at the limit) is none of the lab's stampers: his today's 60.0 to 60.04 s was **not matched** |

The room's scripts are unchanged; the offset experiments were scratch copies.

## What no test holds

Printed by the run, asserted by no test: the pool-leaves table, the per-rule early-release rows (today's onset and the 0.99 figures of 1.012 and 1.010 aside), and r = 1.012's costs (joins, ramp, lines 2, 4, 5, 6, DW-1305, pool leaves). The
"worst first honest block among the followed runs that PASS" and "first 11 honest blocks" statements are not printed in that filtered form either. The work-per-hash half of line 3 is checked from one side only: no test asserts that the
private branch recorded a discounted block. r = 1.010 was measured for line 1, early release and the search past 600 blocks only. The S4, S5 and S9 figures per rule are printed, not tabled here.

## What this does not show

A pool that leaves after more than 180 blocks; ASERT under DW-1912 past 600 blocks; pool shares between 50 % and 90 %; anything on a node or a network; two nodes seeing different branches; a real launch hashrate; returning merge-miners; a miner holding a block until its stamp becomes valid (the lab clamps
stamps to the limit); ASERT with a real genesis anchor over years; the other reading of the one-block discount; combinations not named by D-908 (ASERT with a cap, ASERT with a longer half-life);
rise caps between the steps of 0.001 or under 1.001.

---

# Story 19.2e: the rise cap of D-855, measured (DW-1916) `[SIMULATION]` `[CANDIDATE]`

One chain (two views of it for L13), step-function hashrate (a worst case, not a forecast), an assumed 100 kH/s base (DW-515, unmeasured). Every difficulty rule of this story reads the node's
own `LinearWeightedMovingAverage` (`Chain::node_difficulty`), never the lab's `lwma_copy`; ASERT rules run the lab's **difficulty** form (`round2::asert_difficulty`), not the published target
form. Nothing was run on a node or a network. Nothing here is audited or safe, **no rule is chosen**, and nothing clears I-9. A cap bounds DW-1912; it does not close it.
Print: `cargo +1.95.0 run --release --no-default-features --bin agc-difficulty-lab -- 19.2e` (about 4 min). Lines: `src/pass_lines_2e.rs`. Measurements: `src/round3.rs`.
Tests: `tests/story_19_2e.rs` (lines), `tests/story_19_2e_node_window.rs` (the node's real window: gate, L10, L13), `tests/story_19_2e_checks.rs` (arithmetic and pins, no line).

## Order of work (19.2e)

| UTC, 2026-12-08 | what |
|---|---|
| 17:31:38, 17:32:18 | `src/pass_lines_2e.rs` and `tests/story_19_2e.rs` written (mtimes) |
| 17:32:31 | both hashed: `18b60522a53fd77826cf8fe2983e2a81e839e3a748a0aa7a085715d1c3268f0b`, `d3e6e8b194344907784e5e56bebed5d635d83e6781b1a3249a8f356cf4ed871f` |
| 17:33:13 | the stop-rule gate (T1b) passed: 101 heights, 101 distinct targets, no difference |
| 17:36:47 | `tests/story_19_2e_node_window.rs` (L10, L13) hashed: `5a247d5cb606de13f6bc4af2e3801a653110e7321bb4013bc1efc80499abfdbc` |
| 17:36:55 | first measurement run (its log opens with the two sums) |
| after it | `#[ignore = "RED: ..."]` reasons and one header sentence added to `tests/story_19_2e.rs` (nothing else differs from the pre-run copy); `pass_lines_2e.rs` and `pass_lines.rs` unchanged |
| after the first test run | `story_19_2e_node_window.rs`: L13's stamp generator could leave no valid stamp and panicked (`caplag_1010_k2`); the miner now waits for the clock. No pass condition changed |
| 18:04:13 | one check added to the same file (not a line): the differential driven into `Difficulty::max()`; sha256 then `7d856dd97d8bfe635d77901755cacf493f941ca7013e05cce19af9e2074c2355` |
| about 18:03 | second run of the printout, saved as `room-2026-12-09/printout-19-2e.txt` |
| 18:13 | first review: L13's losing node now rewinds and the rebuild reads the headers (pass condition unchanged); two checks added; `main.rs` prints "none" for a missing stay (after the printout). Final sha256 of `story_19_2e_node_window.rs`: `3e4d2278fa6cfea6e64d44181e258f5ba27f1fca151c6c98ebc796faf120c3f8` |

These times and hashes are the session's own record: no commit separates the lines from the first run.

## Choices fixed before the first run

- `cap_1010`, `cap_1012`: `max(floor, min(LWMA, max(parent * r / 1000, parent + 1)))`, `u128`; "parent" is the recorded target. The one-step floor is now in `risen`, so it also applies to the 19.2b/19.2d capped rules (it differs only for a parent under 100).
- `asert_*_cap_1010`: ASERT's figure through the same step. `caplag_1010_k*`: the capped step, then at most `K x` the target recorded 1,440 blocks earlier. Before the chain is that long: the floor for a chain from genesis (the spec's rule), and the settled target for a chain the lab settles (this session's reading: such a chain stands for a long-running one). The second reading is **not** recorded in `pass_lines_2e.rs`, so no hash shows it came before the run.
- **L6b:** "at most the control's plus 4" is read literally. The honest hopper has two ends (five cycles, whole run); an attacker must stay within both. The miner who mines only while cheap has no phase: it passes if it is within one of the four phases' hoppers. This reading decides many rows (see below).
- **L12:** each gap twice, block 1 stamped true and block 1 back-dated; both must pass.

## Verdicts

Red rows are `#[ignore]`d with their figure. "-" = the line does not judge that rule; a figure in brackets is a report only. L3 does not apply (no rule of this story reads the candidate's stamp).

| rule | L1 DW-1912 (of 210) | L2 fake lateness (of 72) | L4 back-dating | L5 nothing worse | L6b trigger (of 408) | L7 lead <= 1,440 | L8 long stays (of 480) | L9 early release <= 24 h (of 120) | L12 genesis anchor | L14 <= 61.2 s (of 75) |
|---|---|---|---|---|---|---|---|---|---|---|
| `r0` (control) | (81, 19.2d) | control | control | control | (129) | pass | **240** | **120** (worst 6,174.8 h) | control | (45; 64.22 s) |
| `cap_1010` | pass | **17** (+25.3) | **10 cells** | **17** | **130** | pass | **169** | **7** (25.26 h) | - | **15** (62.64 s) |
| `cap_1012` | pass | **8** (+18.1) | **10 cells** | **17** | **134** | pass | **195** | **40** (32.47 h) | - | **15** (63.12 s) |
| `asert_1h` | - | - | - | - | **124** | pass | **202** | not judged, fails L8 (40) | **8 of 8**, both anchors | (0; 60.00 s) |
| `asert_4h` | - | - | - | - | **84** | pass | **52** | not judged, fails L8 (0) | **8 of 8**, both anchors | (0; 60.01 s) |
| `asert_1h_cap_1010` | - | - | - | - | (124) | (pass) | **2** | not judged, fails L8 (7) | - | - |
| `asert_4h_cap_1010` | - | - | - | - | (84) | (pass) | pass | pass (1.07 h) | - | - |
| `caplag_1010_k2` | - | - | - | - | **143** | pass | pass | pass (0.03 h) | - | - |
| `caplag_1010_k4` | - | - | - | - | **136** | pass | pass | pass (0.07 h) | - | - |
| `caplag_1010_k16` | - | - | - | - | **131** | pass | pass | pass (0.27 h) | - | - |
| `caplag_1010_k64` | - | - | - | - | **130** | pass | **90** | not judged, fails L8 (0) | - | - |

192 of L6b's 408 run ends are the honest hopper compared with itself and cannot fail, so each L6b count is out of **216** rows that can (`cap_1010`: 130 of 216).
The story's acceptance text asks for an honest miner who "joins and leaves at the same times"; the spec's Boundaries name the hopper of the same drop and phase, whose times differ. The Boundaries were followed. For these true-stamping attackers a control with exactly the same times would be the attacker's own run. **The room should rule on which was meant.**

**Neither cap passes every line that judges it, and no rule alone does. `asert_4h_cap_1010` passes both lines that judge it (L8, L9)**; L1, L2, L4, L5, L12 and L14 do not judge it, its L6b report fails 84 run ends, and its join costs and DR-2 figures are `asert_4h`'s. L10 (the cap against the node's window), L11 (integer ASERT) and L13 (two views) have zero differences.

## Item (i): the cap on 19.2d's lines, its join costs and DW-1305

- **L1:** both caps pass all 210 runs. Longest next-block wait in a 600-block published cell: 6.53 h (1.010), 21.39 h (1.012). The 1,440-block withheld cells pass only because honest nodes would not follow them (waits of 27,837 h and 480,600 h on that branch).
- **L2:** 19.2d's `cap_102` and `cap_105` passed; 1.010 fails 17 of 72 and 1.012 fails 8, worst +25.3 and +18.1 blocks beyond the line.
- **L4:** 10 cells each (19.2d: `cap_105` 7, `cap_102` 8). The back-dating GAIN is lower than today's (54 against 59 after an hour's stall); what is red is the block total (616 against 562) and DR-2.
- **L5:** 17 lines each (19.2d: `cap_105` 13, `cap_102` 17).
- **L6 (19.2d's, report only):** 404 of 408 at 1.010 (up to +402 blocks over the run, +243 in 24 h); 357 of 408 at 1.012 (+191, +178), as D-855 recorded.

Join costs. S4 is blocks to catch up / blocks over schedule; S5 the first hour's blocks over schedule at 100 kH/s, 10 MH/s, 1 GH/s joining; DR-2 first hour / total.

| rule | S4 10x | S4 100x | S4 1000x | S5 first hour | DR-2 gap 0 | DR-2 gap 1 day |
|---|---|---|---|---|---|---|
| `r0` | 10 / 48 | 24 / 78 | 24 / 89 | +4, +7, +12 | 100 / 550 | 1,603 / 1,899 |
| `cap_1010` | 83 / 101 | 309 / 329 | 538 / 564 | +135, +583, +1,045 | 647 / 997 | 2,085 / 2,508 |
| `cap_1012` | 59 / 83 | 245 / 273 | 435 / 469 | +116, +491, +877 | 555 / 1,279 | 1,994 / 2,364 |
| `asert_1h` | 132 / 139 | 328 / 339 | 521 / 538 | +147, +538, +936 | 602 / 1,481 | 2,040 / 2,923 |
| `asert_4h`, `asert_4h_cap_1010` | 700 / 557 | 1,520 / 1,355 | 2,314 / 2,152 | +307, +1,757, +3,350 | 1,821 / 6,963 | 3,253 / 8,407 |
| `asert_1h_cap_1010` | 132 / 139 | 318 / 339 | 544 / 570 | +147, +583, +1,045 | 647 / 1,304 | 2,085 / 2,748 |
| `caplag_1010_k2` | 2,824 / 2,020 | 7,160 / 6,331 | 11,501 / 10,828 | +259, +6,263, +15,844 | 6,326 / 13,407 | 7,722 / 14,767 |
| `caplag_1010_k4` | 1,384 / 882 | 2,910 / 2,670 | 5,741 / 5,325 | +154, +3,391, +8,211 | 3,455 / 6,229 | 4,874 / 7,782 |
| `caplag_1010_k16` | 83 / 101 | 1,470 / 1,304 | 2,861 / 2,571 | +135, +1,720, +4,342 | 1,784 / 3,466 | 3,220 / 4,778 |
| `caplag_1010_k64` | 83 / 101 | 309 / 329 | 1,560 / 1,521 | +135, +1,197, +2,965 | 1,260 / 2,117 | 2,679 / 3,464 |

A pool that leaves (1,000x and 10,000x). First block h; longest outage h; exact solves (worst of six). **The pool stayed only 90 or 180 blocks.**

| rule | 1,000x/90 | 1,000x/180 | 10,000x/90 | 10,000x/180 |
|---|---|---|---|---|
| `r0` | 10; 88 (39; 135) | 15; 301 (59; 427) | 102; 663 (419; 1193) | 154; 2955 (607; 4304) |
| `cap_1010` | 0.05; 1.0 (0.23; 1.9) | 0.10; 2.2 (0.35; 4.1) | 0.05; 1.0 (0.23; 1.9) | 0.10; 2.2 (0.35; 4.1) |
| `cap_1012` | 0.06; 1.2 (0.28; 2.3) | 0.15; 3.4 (0.50; 5.9) | 0.06; 1.2 (0.28; 2.4) | 0.15; 3.4 (0.50; 5.9) |
| `caplag_1010_k2` | 0.03; 0.9 (0.13; 1.1) | 0.07; 1.8 (0.21; 2.4) | same as 1,000x | same as 1,000x |
| `asert_1h` | 0.06; 1.5 (0.26; 2.0) | 0.15; 3.0 (0.47; 3.3) | 0.06; 1.5 (0.26; 2.0) | 0.15; 3.0 (0.47; 3.3) |
| `asert_4h` | 0.04; 0.9 (0.15; 1.6) | 0.04; 2.9 (0.14; 3.4) | 0.04; 0.9 (0.15; 1.6) | 0.04; 3.0 (0.14; 3.5) |

L6b, why it is red even for `r0` (129 of 408): the attacker who waits and the honest hopper do not join and leave at the same moments, so "plus 4" is tight against run-to-run spread, and the both-ends reading is strict.
Counts within the line against only one of the hopper's two ends are in the run's printout (for `cap_1010`, the "waits for a tenth" miner: 41 of 96 within against the whole run alone, 28 against both). Per strategy under `cap_1010`: waits for a half 62 of 96 fail, waits for a tenth 68 of 96, mines only while cheap 0 of 24.
Worst excess over the run / inside 24 h: `cap_1010` +225 / +79, `cap_1012` +419 / +103, `asert_1h` +589 / +397, `asert_4h` +107 / +34, `caplag` k2 +923 / +792, k4 +487 / +291, k16 and k64 +225 / +79; `r0` +885,149 / +11.

DW-1305 (mean block time with a lying minority, five seeds, S6 to S8), seconds:

| rule | 1 % | 10 % | 20 % | 33 % | 49 % |
|---|---|---|---|---|---|
| `r0` | 60.61 to 60.67 | 61.08 to 61.43 | 61.34 to 62.24 | 61.27 to 63.21 | 61.05 to 64.22 |
| `cap_1010` | 60.04 to 60.19 | 59.82 to 60.73 | 59.92 to 61.30 | 60.02 to 61.96 | 60.06 to 62.64 |
| `cap_1012` | 60.27 to 60.38 | 60.20 to 60.98 | 60.29 to 61.62 | 60.33 to 62.36 | 60.32 to 63.12 |
| `asert_1h` | 60.00 | 60.00 | 60.00 | 60.00 | 60.00 |
| `asert_4h` | 59.99 to 60.01 | same | same | same | same |

## Items (ii) and (v): long stays (L8) and the second bound

The listed stays are 600, 700, 800, 1,000, 1,500, 2,000, 2,600 and 3,000; the first failing one is the same at all three shares except where the row says otherwise. The columns headed 0.90, 0.95 and 0.99 are the first failing PUBLISHED stay in steps of 10 (report). No withheld cell fails for any rule at the listed stays; this is partly the grid (early release finds followed hidden chains over 24 h from 731 blocks under `cap_1010`, between the listed 700 and 800). Only the first failing stay was searched for: longer stays were not all shown to fail.

| rule | fails of 480 | first listed | 0.90 | 0.95 | 0.99 | runs where the pool itself mined over 365 days |
|---|---|---|---|---|---|---|
| `r0` | 240 | 600 | 290 | 80 | 80 | 462 |
| `cap_1010` | 169 | 800 | 770 | 740 | 740 | 237 |
| `cap_1012` | 195 | 700 | 680 | 610 | 610 | 265 |
| `asert_1h` | 202 | 700 | 630 | 630 | 630 | 262 |
| `asert_4h` | 52 | 2,600 | 2,530 | 2,530 | 2,530 | 0 |
| `asert_1h_cap_1010` | 2 | 800 (0.99 only) | none | none | 780 | 120 |
| `asert_4h_cap_1010` | 0 | none | none | none | none | 0 |
| `caplag_1010_k2`, `k4`, `k16` | 0 | none | none | none | none | 0 |
| `caplag_1010_k64` | 90 | 2,000 | 1,830 | 1,760 | 1,760 | 10 |

`asert_1h_cap_1010` fails only 2 of 480; its worst is at 800 blocks, 0.99, random solves: the next block waits 30.8 h. "None" means none in the stays run (up to 3,000).

**D-855 says the chain saturates at `u64::MAX` "after about 2,600 blocks at any cap". It depends on the cap.** Published, exact, median + 1; first block at `u64::MAX`, shares 0.90 / 0.95 / 0.99 (searched to 40,000):

| rule | 0.90 | 0.95 | 0.99 | arithmetic `ln(u64::MAX / 6e6) / ln r` |
|---|---|---|---|---|
| `r0` | 1,984 | 640 | 142 | - |
| 1.001 | none | 28,925 | 28,769 | 28,769 |
| 1.002 | 20,609 | 14,415 | 14,392 | 14,391 |
| 1.005 | 7,362 | 5,801 | 5,766 | 5,765 |
| `cap_1010` | 4,120 | 2,973 | 2,890 | 2,890 |
| `cap_1012` | 3,690 | 2,469 | 2,411 | 2,411 |
| 1.05 | 1,989 | 907 | 603 | 589 |
| `asert_1h` | 2,493 | 2,492 | 2,492 | - |
| `asert_4h` | none | 9,981 | 9,980 | - |
| `caplag_1010_k64` | 9,385 | 9,026 | 9,022 | - |
| `asert_1h_cap_1010`, `caplag_1010_k2` | none | none | none | - |

"About 2,600" is right near 1.011 at a 99 % share only. The second bound slows the climb to a factor K per 1,440 blocks; it does not end it for stays long enough (K = 64 saturates; K = 2 did not within 40,000 blocks).

## Item (iv): early release (L9)

A withheld branch released at every followed stay from 30 to 1,440 in steps of 1, seeds 1 to 20, exact and random solves. Worst wait, h (seeds over 24 h of 20):

| rule | 0.90 exact / random | 0.95 exact / random | 0.99 exact / random |
|---|---|---|---|
| `r0` | 77 (20) / 118 (20) | 184 (20) / 292 (20) | 1,297 (20) / 6,175 (20); over 24 h from 78 blocks |
| `cap_1010` | 2.16 / 2.46 | 4.56 / 5.30 | 23.79 (0) / **25.26 (7)**, from 731 blocks |
| `cap_1012` | 2.59 / 2.92 | 5.49 / 6.49 | **28.48 (20) / 32.47 (20)**, from 610 blocks |
| `asert_1h` | 2.50 / 3.01 | 5.29 / 6.35 | 27.45 (20) / 30.81 (20) |
| `asert_4h` | 0.64 / 0.68 | 1.07 / 1.07 | 1.07 / 1.07 |

Limits. The walk releases branches of at most 1,440 POOL blocks (`L9_MAX_STAY`, fixed before the run). The honest rewind cap counts honest blocks, so a longer branch whose blocks were quick can still be followed and was not released here: `asert_4h`'s worst wait is at the last length tried (1,440). Longer withheld branches were run only at L8's listed stays. A withheld branch with exact solves has no random part, so the 20 exact seeds are one run repeated. The wait is the next honest block at average luck (an exact solve) for the difficulty the branch left.

**D-855 chose 1.010 as the value with this row under 24 h (23.8 h, one seed, average solves). On 20 seeds with random solves it is over 24 h on 7 (at 99 %).**

## Item (iii): repeated hopping (L7)

Largest lead over schedule at any moment, blocks (worst cell of drops 10 to 10,000 and phases 10 to 180):

| rule | 1 cycle | 5 cycles | 20 cycles | at 20 cycles: hours early; share of a 43,200-block epoch; AGC of block reward early |
|---|---|---|---|---|
| `r0` | 107 | 107 | 107 | 1.8 h; 0.0025; 472,177 |
| `cap_1010` | 180 | 356 | 1,000 | 16.7 h; 0.0231; 4,396,953 |
| `cap_1012` | 180 | 180 | 286 | 4.8 h; 0.0066; 1,258,938 |
| `asert_1h` | 180 | 190 | 190 | 3.2 h; 0.0044; 834,977 |
| `asert_4h` | 180 | 338 | 341 | 5.7 h; 0.0079; 1,499,741 |
| `caplag_1010_k2` | 180 | 680 | **1,426** | 23.8 h; 0.0330; 6,271,332 |
| `caplag_1010_k4` | 180 | 454 | 1,098 | 18.3 h; 0.0254; 4,829,400 |
| `caplag_1010_k16`, `k64` | 180 | 356 | 1,000 | 16.7 h; 0.0231; 4,396,953 |

Most blocks over schedule at the END of a run (1 / 5 / 20 cycles): `r0` 8 / 19 / 21; `cap_1010` 47 / 219 / 863; `cap_1012` 24 / 64 / 206; `asert_1h` 22 / 44 / 54; `asert_4h` 95 / 178 / 215; `caplag` k2 125 / 568 / 1,289; k4 69 / 317 / 961; k16 and k64 47 / 219 / 863.

Arithmetic: hours early = lead x 60 s; share of an epoch = lead / 43,200; coin = lead x the first block's reward (the largest). Emission follows height, so this coin comes EARLY, not extra; the year's 3,000,000 AGC Foundation mint comes as early. Every rule passes, but only to 20 cycles: `caplag_1010_k2` is over 1,440 at 40 cycles (`story_19_2e_the_early_issuance_line_can_fail`), and the leads of `cap_1010` and the second bound were still growing at 20.

## Item (vi): the cap against the node's real window (L10)

`TargetDifficulties::get(RandomXM)` fed block by block. Six chains of 3,000 compared heights for each cap (steady; a 1,000x join; a 99 % pool for 700 blocks; a 1,440-block stall; a floor launch; a parent under 100 on a floor of 1): **no difference**. The one-step floor was needed on 70 (1.010) and 54 (1.012) heights. With modifiers 1, 2 and 32 the node composes base then modifier; capping after the modifier would give another figure. `Difficulty::max()` is `u64::MAX` and is MainNet's maximum. None of the six chains reached it, so a further check drives a pool for 3,300 blocks into it (410 and 889 heights at the maximum, no difference).
**What this is not:** the node has no cap. The "node side" is the node's window base put through the formula written out in the test; it fixes what 19.3 must compute, it does not test 19.3's code.

## Item (vii): integer ASERT (L11, L12)

- **Vectors:** the 12 aserti3-2d files of Bitcoin Cash Node's `qa-assets` (`tests/fixtures/asert_vectors.txt`, source, commit and per-file sha256 in it; the file's sha256 `9a7116031fdba2a04d70257517048218a694a575144f8292394870f28d13a035`): 14,000 vectors, no difference. A second implementation (`tests/fixtures/asert_reference.py`, Python big integers, from the specification text; **same author, who had also read the reference script**: limited independence): 25,380 grid inputs, no difference.
- **Representation:** the published form is on the 256-bit TARGET (nBits). The `asert_*` rules measured here use the difficulty form; the two differ by up to 2.303e-4 (relative; the largest over three anchor difficulties at steps of 7 s, leaving out points where the target form reaches 1e18 or the difficulty form is within 1 % of the floor), and the difficulty form from `f64` by 1.273e-4. A node rule would need one of them fixed and its own vectors.
- **L12** (first hour, blocks to catch up), block 1 true-stamped:

| gap genesis to block 1 | `r0` | `asert_1h`, anchor genesis | `asert_1h`, anchor block 1 | `asert_4h`, genesis | `asert_4h`, block 1 |
|---|---|---|---|---|---|
| 0 | 92, 400 | 602, 1,481 | 603, 1,483 | 1,821, 6,964 | 1,822, 6,965 |
| 1 day | 109, 441 | 2,040, 2,923 | 603, 1,483 | 3,253, 8,407 | 1,822, 6,964 |
| 30 days | 109, 441 | 43,712, 44,725 | 603, 1,483 | 44,606, 50,207 | 1,822, 6,964 |
| 365 days | 109, 441 | 60,000, 527,608 | 603, 1,483 | 60,000, 533,091 | 1,822, 6,964 |

An anchor at block 1 removes the gap's cost when block 1 is true-stamped. It does not when block 1 is back-dated (both anchors then give the genesis figures). Neither passes the DR-2 line.

## Item (viii): two views (L13)

Two instances of the node's `TargetDifficulties`, 1,010 forks, reorg depths 1 to 1,440, delays 0 to 120 s, under `cap_1010` and each `caplag`: over 168,000 shared heights per rule, no difference, and a window rebuilt from the last 91 headers equals the grown one. (Those height counts were printed before the first review changed the harness to rewind; the changed harness passed, and its counts were not printed. `cap_1012` is not run here. Both nodes compute targets with one function written in the test, and no counter shows how often the cap or the second bound held a target on these forks.) The node holding the losing branch rewinds to the fork (its window built again from the remaining headers, since `TargetDifficulties` cannot remove an entry) and applies the winner's; the second bound's 1,440-block look-back is read again from the headers in the rebuild. **The delay changes no figure**: no rule here reads a node's clock, so this is no evidence about delay. For 19.3: the second bound needs a target 1,440 blocks back, which the node's 91-header window does not hold. **This shows the arithmetic is a function of the chain; one process, one machine, no network and no node code for the cap.** Owed to 19.3: on the ten-node network, two nodes fed different stamps within the allowed window and a reorg across the cap, one hash target per height on all ten.

## What no test holds (19.2e)

Printed by the run and asserted by no test: the join-cost and pool-leaves tables beyond the pinned cells, the saturation table beyond the pinned rows, L7's leads beyond two pinned cells, the L6b per-strategy counts, the ASERT form difference, and the failure counts and worst values of the red rows (they live in `#[ignore]` text that nothing compares with a result), the early-release waits of rules the line does not judge (their tests pass whatever the wait), and ASERT's DW-1305 means. The run's tables are in `room-2026-12-09/printout-19-2e.txt`.

## What this does not show

Anything on a node or a network; the cap in the node's code; stays over 3,000 blocks (saturation aside); pool shares between 50 % and 90 %; a pool that leaves after more than 180 blocks; hopping past 20 cycles (but for one cell); caps other than 1.010 and 1.012 beyond saturation; the second bound on 1.012; the second bound on L1, L2, L4, L5 or DW-1305; ASERT-plus-cap on L12 or DW-1305; **Ege's alternative (a bound on how far a stamp may lag real time): not on D-855's list, not run**; a real launch hashrate; returning merge-miners.

---

# Story 19.2f: ASERT 4 h plus the 1.010 cap, the third round (D-856, DW-1926) `[SIMULATION]` `[CANDIDATE]`

One chain (two views of it for F13), step-function hashrate (a worst case, not a forecast), an assumed 100 kH/s base (DW-515, unmeasured). Nothing was run on a node or a network. Nothing here is audited or safe, **no rule is chosen**, and nothing clears I-9. Printout: `room-2026-12-09/printout-19-2f.txt` (it holds the tables `-- 19.2f` prints; **the form-gate, F10 and F13 counts are not in it**: they were read from the tests' own output, which was not saved). Of the rules D-856's spec asks to be printed beside for continuity, `asert_4h` appears only under F8x and `asert_4h_cap_1010` only under F12.

Rules: the **candidate** `asert_4h_cap_1010_b1`; the **default** of D-856 (b), `cap_1010`; **today**, `r0`.

## The form and the anchor (fixed before any run)

- **Form:** the u64 difficulty form, `round2::asert_difficulty`. A second implementation (`tests/fixtures/asert_diff_independent.py`, written by a fresh agent given only the form's paragraph and the grid; seated and the grid written by this story's dev session, not a separate server session; the agent also received the project instructions, memory index and git status automatically, and its "opened no repository file" is its own report) gives the same value on **13,020 of 13,020** grid inputs (10,314 at tau 14,400), bit for bit. The stop rule did not fire, so T6 (the second-bound fallback) is **NOT RUN: not ordered by D-856 (a)**. This is a difficulty-space use of the published exponent, **not** the published aserti3-2d bit for bit. At tau 14,400 it differs from `f64` by up to 1.273e-4 and from the vector-verified target form by up to 2.303e-4 (relative).
- **Readings the paragraph leaves open (19.3 must copy them; the lab agrees with all as run):** (1) a negative exponent: truncating division, then an arithmetic shift for the integer part and `x = exponent & 0xFFFF`; (2) `factor = 65536 + ((cubic sum + 2^47) >> 48)`; (3) `d0 * factor`, then the integer-part shift on that full product, the 16 fraction bits removed **last** (one net shift of `integer part - 16`; the lab's two shifts in that order give the same value on all 13,020 inputs, while removing the 16 bits **first** differs on 3,889 of them); (4) positive `ahead_secs` raises the difficulty; (5) a value past `u128` gives `max`; (6) `max` applied, then `min`.
- **Anchor:** block 1 (its stamp; its target, the floor). A chain the lab settles keeps the synthetic anchor, its last settled block. **F1, F2, F7, F8, F8x, F9, F14, parts of F4 and F5, and five of F10's seven chains are measured on settled chains, so on that stand-in, not on a block-1 anchor.**
- **The re-anchor check is RED.** The spec expected a block-1 chain and the same chain re-anchored later to agree within 2e-6. At 100 kH/s, re-anchored at block 4,000 (whose solve is exactly 60 s), **818 of 1,000 heights differ by more**, worst **6.17e-6**. The spec's reason ("only the truncation of the recorded target") is incomplete: the 16.16 exponent, the 16-bit factor and the cubic are rounded too, and the rounded exponential does not compose exactly (inferred: the causes were not separated by a measurement; one anchor and one hashrate were tried, so 6.17e-6 is not a bound; DW-1928). The size is far under any figure here (a few parts per million of a difficulty). The Anchor paragraph calls this "a check (not a line)", but F11's paragraph lists it. **This session does not choose: read as part of F11, F11 is red and, by the spec's definition, material.**

## Order of work (UTC, 2026-12-08; this session's own record: no commit separates the lines from the run)

| step | when | sha256 |
|---|---|---|
| `src/pass_lines_2f.rs` written | 20:34:09 | `17240b0c193fe7683ab0b7d8e78cc723b5b7ec3cfb3b8b8cc0ef8a3f31ceb76f` |
| `tests/story_19_2f.rs` written | 20:35:43 | `d4c8235ef9f5deb9434d8084ad8b003f6195cd08b3cc5fff0e2f3baa3c2003da` |
| `tests/story_19_2f_two_views.rs` (F10, F13) written | 20:35:43 | `29d9cc8ca4c8585c9315b510d7c6fbea22a0f3b335ef62a4085b6fc79a2dda14` |
| form gate run (the three sums are the first line of the run's log) | 20:36:39 | |
| first measurement run | after the gate | |

The pre-run copies and the run log are outside the repository (`~/scratch-tmp/`, not kept by git); `story_19_2f_checks.rs` has no pre-run sum. After the review: pinned-figure tests were added to `story_19_2f_checks.rs` and `main.rs`'s F8x word was corrected for a mixed case that no figure here has.

After the first run: `tests/story_19_2f.rs` gained 17 `#[ignore = "RED: ..."]` reasons and one header sentence (diffed against the pre-run copy: nothing else); `tests/story_19_2f_checks.rs` gained one (the re-anchor check); `src/round4.rs` now names the yardstick in F5's printed lines (labels only); `pass_lines_2f.rs` and the two-views file are unchanged.

## Readings fixed before the run (`pass_lines_2f.rs`, marked CHOICE)

- **BETTER / EQUAL / WORSE:** fewer failing rows, then the worst figure. F4 and F12 have no worst figure, so EQUAL there means **the same number of failing cells, not the same cost** (see them below).
- **F8x** compares first failing stays under the TAIL bar for both rules. (19.2e's 740 for the cap is the mean-bar figure.)
- **F9 "censored":** only a walk that reached the 40,000 ceiling.

## Verdicts

| line | candidate | against the default | material | candidate / cap alone / today |
|---|---|---|---|---|
| F1 DW-1912, tail | PASS | BETTER | no | 0 / 0 / 84 of 210 fail |
| F2 fake lateness | PASS | BETTER | no | against today: 0 / 17 of 72; against the cap: 0 |
| **F4 back-dating** | **RED** | EQUAL | **MATERIAL** | cells worse: 10 against today, 10 against the cap; the cap against today 10 |
| **F5 nothing worse** | **RED** | WORSE | **MATERIAL** | lines worse: 21 against today, 39 against the cap; the cap against today 17 |
| F6b (report, no weight) | - | - | - | 84 / 130 / 129 of 216 |
| F7 early issuance (to 20 cycles) | PASS | BETTER | no | worst lead 341 / 1,000 / 107 blocks |
| F8 long stays, tail | PASS | BETTER | no | 0 / 206 / 240 of 480 fail |
| F8x past 3,000 | PASS | BETTER | no | first failing stay below |
| F9 early release, no ceiling | PASS | BETTER | no | 0 / 40 / 120 of 120 rows fail |
| F10 the node's window | PASS | not run for the cap here (19.2e L10: 0) | no | 0 differences |
| F11 the form | PASS on the grid and the vectors; **re-anchor check RED** | - | see above | |
| **F12 the anchor** | **RED** | EQUAL | **MATERIAL** | 8 / 8 / - of 8 break, against either yardstick |
| F13 two views | PASS | not run for the cap here (19.2e L13: 0) | no | 0 differences |
| F14 DW-1305 | PASS | BETTER | no | slowest mean 60.01 / 62.64 / 64.22 s |

**Material failures: F4, F5, F12** (plus F11 if the re-anchor check is read as part of it). D-856 (b) then makes the cap alone the default; **the room rules**.

**F8's PASS holds for its sampled stays only:** F8x finds a tail-bar failure at 2,202 blocks (share 0.99), inside F8's 600 to 3,000, between its samples 2,000 and 2,600. **F9's PASS holds under the "ceiling only" reading of censored** (below). F4 and F12 read EQUAL on the count of failing cells while the candidate costs more than the cap in every one.

## What the three red lines are made of

All three are one property: this rule rises slowly after hashrate arrives and repays its schedule after a stall.

- **F4.** The back-dater's GAIN over his own true stamps is small (4 to 5 blocks; the cap 53 to 10,074; today 59 to 10,079). What is red is the blocks taken in all, **more than the cap's in all 10 cells**: S3 after a 1 h stall 4,934 and 5,410 (cap 616, 823); 1 day 6,468 and 6,803 (cap 2,149, 2,226); 1 week 16,068 and 15,530 (cap 11,749, 10,949). DR-2 (first hour / total): 1,821 / 6,963 against the cap's 647 / 997 at no gap; at 63 days both take 60,000 in the first hour, then 97,774 against 91,833. True stampers take nearly as many as the back-dater here.
- **F5, against today (21):** L1 7, S2 3 (mean of the 90 blocks after a stall: 51.5 s after 1 h, **6.6 s** after a day or a week), S4 6 (700, 1,520, 2,314 blocks to catch up after a 10x, 100x, 1,000x join, line 90; over schedule 557, 1,355, 2,152), S5 5 (launch first hour +308 to +3,351). **Against the cap (39):** L1 7, S2 3, S4 6, S5 5, S1 3 (longest outage about 2.9 h against 2.2 h), and **15 lines (L2, S6, S7) where the candidate's mean block time is 60.0 s and the cap's is 59.8 to 59.9 s**: the function counts any mean more than 0.05 s above the yardstick, so these 15 are not a cost to anyone. Of the other 24, 6 (S2's three, S4's three catch-up lines) are the function's absolute sub-lines and read no yardstick; 18 compare with the cap's figure.
- **F12** (first hour, blocks to catch up), block 1 true-stamped. **Only block 1 differs between the two stamp cases: every later block, in both, is the DR-2 miner's** (the previous stamp plus 60 s, never above the future limit), as in 19.2e's `genesis_gap`. A miner who stamps every block truly was not run.

| gap genesis to block 1 | today | cap alone | candidate (anchor block 1) | 19.2e rule, anchor at the genesis |
|---|---|---|---|---|
| 0 | 92, 400 | 643, 1,233 | 1,822, 6,965 | 1,821, 6,964 |
| 1 day | 109, 441 | 648, 1,005 | 1,822, 6,964 | 3,253, 8,407 |
| 30 days | 109, 441 | 648, 1,005 | 1,822, 6,964 | 44,606, 50,207 |
| 365 days | 109, 441 | 648, 1,005 | 1,822, 6,964 | 60,000, 533,091 |

The anchor removes the gap's cost when block 1 is true-stamped; with block 1 back-dated the candidate gives the genesis-anchored figures (3,253 at a day, 44,606 at 30 days). The cost at no gap stays: 1,822 blocks in the first hour at 10 MH/s.

## Stays and hidden chains past 1,440

**F8** (600 to 3,000): the candidate's worst followed 95th percentile is **21.72 h** (mean 7.25 h): inside 24 h by little. The cap alone: 206 fail the tail bar (169 the mean bar), first at 700 blocks.

**F8x**, published; first failing stay (steps of 100, then 1), shares 0.90 / 0.95 / 0.99:

| rule | tail bar | 19.2e's mean line | first block at `u64::MAX` (exact, seed 11, to 40,000) |
|---|---|---|---|
| candidate | none / none / **2,202** | none / none / 4,576 | **none / none / none** |
| cap alone | 660 / 621 / 621 | 770 / 731 / 731 | 4,120 / 2,973 / 2,890 |
| `asert_4h` | 2,140 / 2,140 / 2,140 | 2,522 / 2,521 / 2,521 | none / 9,981 / 9,980 |
| today | 263 / 77 / 75 | 288 / 80 / 78 | 1,984 / 640 / 142 |

At the listed stays (4,000, 6,000, 10,000, 20,000, 40,000) the candidate fails only 2 of 10 runs at 10,000 blocks, share 0.99 (mean wait up to 16.5 h); the others pass. **Failure is not monotone in the stay**, so the step-of-100 search can miss an isolated failure between steps, and "none" means no step tried failed. The cap alone fails all 10 at every listed stay.
The candidate does not saturate on a published stay: the 1 % to 10 % of blocks that honest miners stamp truly pull the target down, and the cap limits its way back up (this cause is inferred, not measured). **With stamps standing still for everyone it does saturate** (F10's 12,000-block chain from genesis reaches `u64::MAX`; 1,215 heights at the maximum, no difference from the formula).

**F9** (hidden branch released at every followed stay from 30, no 1,440 ceiling, 20 seeds): longest followed stay **2,101** pool blocks (shortest of the rows' longest 1,230). Every walk ended by the honest rewind depth, **none censored**. Worst 95th percentile by share, exact / random: 0.90 1.91 / 2.04 h; 0.95 3.99 / 4.22 h; 0.99 **20.59 / 21.50 h**. **The worst sits at the longest followed stay in all 120 rows (of every rule):** the wait grows with the branch, so the figure is set by where honest nodes stop following. Read as censored, no rule could pass this line. The cap alone: 40 rows fail (share 0.99), up to 75.66 h (mean 25.26 h) at 736 blocks.

**F1:** worst followed 95th percentile 3.20 h (cap 19.55 h).

**What the tail bar changes against 19.2e:** it is a mean of at most 8.0 h instead of 24 h. The cap alone goes from 169 to 206 failing long-stay runs and from 7 to 40 failing early-release rows. The candidate passes both bars.

## F6b, F7, F14, join costs

- **F7**, largest lead over schedule, 1 / 5 / 20 / 100 cycles: candidate 180 / 338 / 341 / **341**; cap alone 180 / 356 / 1,000 / **4,435** (6 of 16 cells over 1,440 at 100, report only); today 107 at 1 to 20. At 20 cycles the candidate's 341 blocks are 5.7 h early, 0.0079 of an epoch, about 1.5 million AGC of block reward early (early, not extra).
- **F14:** 59.99 to 60.01 s at every share.
- **Join costs** (S4 catch-up / over schedule at 10x, 100x, 1,000x; S5 first hour over schedule at 100 kH/s to 1 GH/s; DR-2 first hour / total at gap 0):

| rule | S4 | S5 | DR-2 |
|---|---|---|---|
| candidate | 700/557, 1,520/1,355, 2,314/2,152 | +308 +977 +1,758 +2,554 +3,351 | 1,821 / 6,963 |
| cap alone | 83/101, 309/329, 538/564 | +135 +353 +583 +814 +1,045 | 647 / 997 |
| today | 10/48, 24/78, 24/89 | +4 +6 +7 +10 +12 | 100 / 550 |

(S5 at 1 and 10 kH/s is -54 and 0 for all three.)

## F10 and F13: what they do and do not show

- **F10:** the node's real `TargetDifficulties` fed block by block (five of the seven chains are settled and use the stand-in anchor; the formula calls the lab's own `asert_difficulty`); the parent's recorded target is read out of the window's `Debug` form (it has no accessor). L10's six chains of 3,000 heights and one of 12,000 with stamps standing still: no difference from `max(floor, min(asert, parent * 1010 / 1000))` in `u128`; the modifier composes after the capped figure; `Difficulty::max()` is `u64::MAX` and is MainNet's maximum; 1,214 heights had a parent at `u64::MAX`. **The cap bound on 32 heights of one chain only** (the 99 % pool script): under tau 4 h with stamps moving forward, ASERT rises about 0.29 % a block, under the cap's 1 %.
- **Not shown by F10 or F13:** that the cap reads the parent's RECORDED target and not the adjusted one. The backoff is off and the window is fed one difficulty a block, so the two are equal on every height run. 19.3 owes that case.
- **F13:** 1,610 forks, reorg depths 1 to 1,440, 343,078 shared heights, no difference between grown and rebuilt windows (the test's formula reads only the newest entry and the anchor, so an older wrong entry would not show); 600 on chains under 1,440 blocks, **147 replacing block 1 with another stamp**; a node that kept the old anchor would have differed at 37,219 heights.
- **The node has no ASERT, no cap and no lookup of block 1.** Both views compute with one function written in the test: it fixes what 19.3 must compute and does not test 19.3's code. The delay moves only a clock no rule reads, so it changes no figure.

## Owed to 19.3: the ten-node two-stamp reorg leg (NOT RUN here, not faked)

On the ten-node network (`testnet/scripts/`, as `term_boundary_e2e.sh` runs a leg): two nodes fed blocks stamped differently within the allowed window (median + 1 and the future limit); a reorg across the rule (a branch heavier than the followed one, depths up to the 1,440-block rewind cap); a reorg that replaces block 1 early in the chain; a SIGKILL restart of a node, which must read block 1 again from its store. The assertion: **one hash target per height on all ten nodes** after the same chain. DW-1912 closes only when that leg runs (D-856 (c)).

## What no test holds (19.2f), and what is not measured

- Pinned after the review (`story_19_2f_pinned_*`): the F4, F5 and F12 counts, F12 at gap 0, F8x's first failing stays and listed-stay failures, the re-anchor figures. Added by the follow-up review and **not yet run**: that F2, F4 and F12 read their named yardstick, and that a walk cut by the ceiling is censored and fails.
- Asserted by no test: F6b's counts, the F7 100-cycle leads, the F8x saturation blocks, the join costs, the form distances, the other failure counts and figures in `#[ignore]` text, and every table figure above that is only printed. No mutation run: no node code changes.
- Not measured: anything on a node or a network; K = 16 plus the cap (not ordered); Ege's stamp-lag bound; ASERT 1 h; shares between 50 % and 90 %; a pool leaving after more than 180 blocks; a real launch hashrate; returning merge-miners; a stalled-chain playbook; the residuals D-856 (b) would write in `docs/security/launch-security.md` (19.3's).
- The tail figure is analytic (mean wait x ln 20), not a measured quantile; one test pins the factor against 1,000,000 draws.

# Story 19.3 (2026-12-10): the node now holds the 1.010 cap `[CANDIDATE]`

D-857 (a) is built: the node's `TargetDifficultyWindow` (`calculate` and `calculate_pair`, one helper) caps the LWMA figure at `max(floor(p x 1,010 / 1,000), p + 1)` over the parent's RECORDED target, in `u128` with a checked product, before the clamp and the backoff modifier (`node/base_layer/core/src/proof_of_work/target_difficulty_window.rs`, `capped_rise`). **No table above moves**: the lab's rules are computed by its own code over the raw `LinearWeightedMovingAverage` (`src/lib.rs`, `Chain::node_difficulty`), which never calls the window. What changed here:

- `tests/story_19_3_node_equals_lab.rs` (new): the node's real `TargetDifficulties`, with no cap re-applied on the node's side, equals `Chain` under `Rule::RiseCap(1_010)` at every height of L10's six scripts and of a 99 % pool driven to `Difficulty::max()` (3,300 blocks), and the node's `capped_rise` equals `capped_step` on a grid.
- `tests/story_19_2e_node_window.rs` (re-pointed): where it read the window's base as the UNCAPPED figure, it now reads the node's real `LinearWeightedMovingAverage::get_difficulty()` fed the same entries (`Mirror`); the node's capped base is compared with the 1,010 step besides. Every property is kept (the gate, the cap binds, the one-step floor, the order of the modifier, the two views); none is deleted, ignored or loosened.
- `tests/story_19_2f_two_views.rs`: no change of substance (it never read the window's base as an uncapped figure); its header says so.

The ten-node two-stamp reorg leg stays owed (Story 19.17b of epics.md, DW-1912, DW-1916).

# How far below its parents a stamp may be (DW-2434, 2027-01-01) `[CANDIDATE]` `[SIMULATION]`

The question and the answer are in [AIP-0001](../../proposals/aip-0001.md). The rules: `Parent(X)`, at most X s below the parent; `High11(X)`, at most X s below the highest of the last 11; `Measure`, no rule on stamps, the window is measured from the highest stamp so far. Code: `src/stamp_rule.rs`, `src/bin/stamp_rule.rs` (prints every table), `tests/stamp_rule.rs` (five tests, one of them holds the fast copy of the difficulty rule to the node's own at 24,000 heights).

The fastest mean block time in seconds that a majority found, over 20,000 blocks; 1.23 million plays in 108 cells of 36 s each:

| rule | 100 kH/s 51 % | 100 kH/s 60 % | 100 kH/s 75 % | 100 kH/s 90 % | 1 MH/s 51 % | 1 MH/s 60 % | 1 MH/s 75 % | 1 MH/s 90 % | 10 MH/s 51 % | 10 MH/s 60 % | 10 MH/s 75 % | 10 MH/s 90 % |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| `Today` | 12.86 | 10.99 | 9.07 | 7.72 | 2.32 | 2.05 | 1.87 | 1.70 | 1.19 | 1.17 | 1.10 | 1.05 |
| `Parent(0)` | 50.08 | 49.99 | 49.93 | 50.00 | 50.03 | 50.00 | 50.01 | 49.92 | 50.03 | 50.11 | 50.03 | 49.89 |
| `Parent(60)` | 47.29 | 47.26 | 47.22 | 47.20 | 47.26 | 47.41 | 47.21 | 47.29 | 47.28 | 47.26 | 47.25 | 47.25 |
| `Parent(120)` | 45.64 | 45.61 | 45.45 | 45.29 | 45.56 | 45.55 | 45.51 | 45.16 | 45.62 | 45.53 | 45.60 | 45.45 |
| `Parent(240)` | 41.18 | 41.99 | 43.04 | 42.49 | 42.10 | 42.48 | 41.32 | 42.05 | 43.28 | 43.12 | 41.33 | 42.98 |
| `High11(60)` | 49.48 | 49.50 | 49.40 | 49.41 | 49.52 | 49.44 | 49.41 | 49.39 | 49.56 | 49.54 | 49.41 | 49.38 |
| `High11(120)` | 48.95 | 48.92 | 48.86 | 48.84 | 48.98 | 48.90 | 48.85 | 48.82 | 48.95 | 48.95 | 48.86 | 48.83 |
| `High11(240)` | 47.81 | 47.78 | 47.73 | 47.74 | 47.80 | 47.79 | 47.83 | 47.65 | 47.88 | 47.82 | 47.69 | 47.74 |
| `Measure` | 50.02 | 49.97 | 49.98 | 49.92 | 50.06 | 50.01 | 49.91 | 49.88 | 50.03 | 50.00 | 50.80 | 49.90 |

Blocks at 51 % of 1 MH/s in 48 hours, schedule 2,880: 111,297 with the known warp today and 2,809 with the same play under `High11(240)`; 3,403 with hold-and-ramp under `High11(240)`. In a week, schedule 10,080: 473,497, 10,161 and 12,206.

24 honest nodes and an attacker, 20,000 blocks (`-- honest`). Each cell, for 1,000 honest blocks: refused at birth by a node that holds the parent / refused by the rule itself if the miner stamped its bare clock / lost:

| clocks wrong by up to | attacker | `Today` | `Parent(0)` | `Parent(60)` | `Parent(120)` | `Parent(240)` | `High11(240)` |
|---|---|---|---|---|---|---|---|
| 2 s | none | 0.00 / 0.00 / 0.0 | 0.00 / 7.80 / 0.0 | 0.00 / 0.00 / 0.0 | 0.00 / 0.00 / 0.0 | 0.00 / 0.00 / 0.0 | 0.00 / 0.00 / 0.0 |
| 2 s | 30 %, limit of a middle clock | 0.00 / 0.00 / 2.3 | 0.00 / 613.12 / 2.3 | 0.00 / 411.10 / 2.3 | 0.00 / 260.71 / 2.3 | 0.00 / 0.00 / 2.3 | 0.00 / 0.00 / 2.3 |
| 2 s | 30 %, limit of the fastest clock | 0.00 / 0.00 / 5.4 | 0.00 / 613.63 / 5.4 | 0.00 / 409.66 / 5.4 | 0.00 / 258.26 / 5.4 | 0.00 / 0.00 / 5.4 | 0.00 / 0.00 / 5.4 |
| 60 s | none | 0.00 / 0.00 / 0.0 | 0.00 / 259.55 / 0.0 | 0.00 / 39.65 / 0.0 | 0.00 / 0.00 / 0.0 | 0.00 / 0.00 / 0.0 | 0.00 / 0.00 / 0.0 |
| 60 s | 30 %, limit of a middle clock | 0.00 / 0.00 / 57.2 | 0.07 / 652.99 / 57.2 | 0.00 / 395.96 / 57.2 | 0.00 / 231.22 / 57.2 | 0.00 / 0.00 / 57.2 | 0.00 / 0.00 / 57.2 |
| 60 s | 30 %, limit of the fastest clock | 0.00 / 0.00 / 112.8 | 0.00 / 586.81 / 112.8 | 0.00 / 330.64 / 112.8 | 0.00 / 185.51 / 112.8 | 0.00 / 0.00 / 112.8 | 0.00 / 0.00 / 112.8 |
| 240 s | none | 363.45 / 0.00 / 126.3 | 363.60 / 471.25 / 126.3 | 363.45 / 283.25 / 126.3 | 363.45 / 143.25 / 126.3 | 363.45 / 0.00 / 126.3 | 363.45 / 0.00 / 126.3 |
| 240 s | 30 %, limit of a middle clock | 228.98 / 0.00 / 225.2 | 229.06 / 615.93 / 225.2 | 228.98 / 404.54 / 225.2 | 228.98 / 222.57 / 225.2 | 228.98 / 0.00 / 225.2 | 228.98 / 0.00 / 225.2 |
| 240 s | 30 %, limit of the fastest clock | 228.84 / 0.00 / 294.5 | 228.84 / 551.41 / 294.5 | 228.84 / 352.49 / 294.5 | 228.84 / 194.45 / 294.5 | 228.84 / 0.00 / 294.5 | 228.84 / 0.00 / 294.5 |

- **The play left under every rule:** stamps as low as allowed until the clock is about 4,000 s ahead, then 360 s a block up to the clock. The rise cap pays for it: under `High11(240)` at 60 % of 1 MH/s the best play found is 47.7 s with the cap of 1.010, 52.7 s with 1.012, 59.6 s with 1.020 and 60.0 s with none.
- **Some plays hurt their own miner.** With random solve times, a play that waits for the clock can drive its own target up (DW-1912). The search scores plays with expected solve times.
- **The low-stamp play** leaves the same target under every rule; DW-1912 is neither better nor worse, and stays open.
- **Honest miners with true clocks** get the same chain under every rule, block for block.
- **Not measured:** a node or a network; a majority that also turns its machines off and on; plays with more than ten parts; honest competitors in the majority's search, whose blocks it ignores.
