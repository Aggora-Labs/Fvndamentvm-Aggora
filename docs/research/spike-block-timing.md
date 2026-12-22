# Spike: does merge-mining pin AGC's block timing to Monero's? — Q-C3

> 💻 **Amelia, 2026-09-24. Story 1.8.** Answers **Q-C3**; recorded as **D-21**.
> **Answer: no.** AGC's block pace is set by AGC's own difficulty and hashrate. Monero's blocks
> can be ~20× faster (6 s a block) or ~4× slower (530 s) than AGC's 120 s, and AGC's timing does not follow them.
> **The 120 s target and the 21,600-block epoch both hold. No frozen constant needs to change.**
> ⚠️ **The epoch runs about 1.7% long (~+12 h, 732 h, on a 720 h nominal month)**, for a reason that is
> inside Tari's difficulty formula and has nothing to do with Monero. It is a number the founder should
> know, not a defect. §5.
>
> Levels: `[MEASURED]` ran here, `[READ]` read in Tari's source with the path, `[DERIVED]` computed from
> measured or read facts, `[CANDIDATE]` a proposal, `[DECIDED]` the founder's. **Nothing here is production-ready;
> Tari and Barretenberg are pre-release and the external review (I-9) is still required.**

## 1. What ran

`[MEASURED]` Two full merge-mining stacks on one laptop (Intel i5-1135G7, 4 cores / 8 threads, 15 GB,
shared with a Docker VM and other work; **~70 hashes/s per case**, so the difficulties below are small):

| Piece | Version |
|---|---|
| Tari node + merge-mining proxy | **`v6.0.0`, commit `97aa59e`** (D-20), built with Rust 1.95.0, in a scratch directory (never committed) |
| Monero | **`monerod v0.18.5.1`**, `--regtest --fixed-difficulty N`, tarball sha256 `22a7dda7…` checked against `toolchain/pins.env` |
| Miner | a **real RandomX** (light mode, `randomx-rs 1.6.0`) solo miner that fetches templates from the proxy and submits, the way xmrig does. 3 threads per case. Source: [`../bench/block_timing/driver/`](../../bench/block_timing/driver/src/main.rs) |

**Two scratch changes to Tari, and only these** (`bench/block_timing/tari-v6.0.0-scratch.patch`, 11 lines):
localnet's `RandomXM` gets a retargeting window (`min_difficulty` 1,000, a high max, `target_time = 120`; stock
localnet pins min = max = 1, so it never retargets), and **`pow_backoff_cap = 1`** (backoff disabled).
Spike S-2 already said AGC must set it to 1 (`spike-tari.md` §S-2), because with one algorithm every block is
"the same algorithm" and the chain would penalise itself. `future_time_limit`, the 45-block LWMA window
and everything else are Tari's own. The other three algorithms stay in the map at difficulty 1 and mine nothing.

**The two drive rates.** Monerod's `--fixed-difficulty` sets how often Monero blocks arrive; the driver
submits every hash that meets `min(Monero, Tari)` difficulty, exactly as the proxy tells it to.

| | Monero fixed difficulty | Monero interval `[MEASURED]` | Tari interval target |
|---|---|---|---|
| **Case A: Monero faster** | 400 | **mean 6.1 s** (p50 4, p95 18, max 297), 3,068 blocks | 120 s |
| **Case B: Monero slower** | 48,000 | **mean 530 s** (p50 365, p95 1,641, max 1,830), 34 blocks | 120 s |

Both ran from 07:20 UTC; the last Tari blocks landed **5.11 hours** in, and the tmux sessions were killed at 12:30 UTC (5.17 h,
not by the run). **Tari blocks: A 151, B 139.** The first 45 blocks fill the LWMA window and are reported
separately: **"steady" means blocks ≥ 46** (A 106 intervals, B 94).

## 2. The interval distributions `[MEASURED]`

Tari header timestamps, whole seconds, from the node's own `header-stats` dump
(`bench/block_timing/analysis/{A,B}_headers.csv`).

| | n | mean | sd | variance | p50 | p90 | p95 | p99 | max |
|---|---|---|---|---|---|---|---|---|---|
| **A steady** | 106 | 120.7 | 124.7 | 15,552 | 80 | 272 | **339** | 574 | **667** |
| **B steady** | 94 | 137.8 | 154.1 | 23,749 | 89 | 306 | **381** | 518 | **1,051** |
| A all (2..151) | 150 | 122.7 | 119.8 | 14,353 | 82 | 281 | 330 | 560 | 667 |
| B all (2..139) | 138 | 133.2 | 172.8 | 29,847 | 76 | 304 | 401 | 850 | 1,267 |
| pooled steady | 200 | 128.7 | 139.2 | 19,378 | 84 | 292 | 374 | 577 | 1,051 |

- `[MEASURED]` The distribution is **exponential-shaped**, as proof-of-work is: p50 ≈ 0.69 × mean, p95 ≈ 3 × mean.
  A Kolmogorov–Smirnov test against an exponential of the same mean does not reject it (A p = 0.85, B p = 0.41).
  **The mean tells you little: a 120 s target means half the blocks come inside ~84 s, one in twenty takes over 6 minutes,
  and one in a hundred over 9.**
- `[MEASURED]` **A and B are not distinguishable** (KS p = 0.60, Mann–Whitney p = 0.58) although Monero's mean interval differed **87×**. With ~100 intervals
  a side this rules out a large dependence on Monero's pace, not a small one; the independence argument rests on §3.1 and §3.3, not on this test.
  The exponential fit p-values use a mean estimated from the same sample (no Lilliefors correction), so read them as "no gross departure".
- ⚠️ `[MEASURED]` **The sample cannot pin the mean.** 95% bootstrap CIs on the steady mean: A [98, 145] s, B [109, 171] s. Both contain
  120 and both contain 122. B's 138 s is 1.1 standard errors above the 120 s its own difficulty and hashrate
  predict (8,408 ÷ 70.2 H/s = 120 s). **These runs show independence and shape; they do not measure a 1% bias.** §5 does, by
  simulation, after showing the simulation is the same arithmetic.

## 3. Is AGC's timing independent of Monero's? Yes

Three independent kinds of evidence:

1. `[READ]` **The difficulty code has no Monero input.** The next target for an algorithm is a linearly weighted
   moving average over *that algorithm's previous headers'* timestamps and targets
   (`base_layer/core/src/proof_of_work/lwma_diff.rs`, `target_difficulty_window.rs`; the window is built by
   `target_difficulty_for_next_block` in `chain_storage/blockchain_database.rs`). A Monero block time never enters.
2. `[MEASURED]` **The mechanism, as observed.** The proxy hands the miner `min(Monero, Tari)` difficulty and the miner
   submits every hash that clears it. A hash clearing Tari's bar also clears Monero's when Monero's is lower (Case A),
   and clears Monero's only some of the time when Monero's is higher (Case B):
   - **A:** 148 of 150 Tari blocks coincide with a Monero block (within 2.5 s), but only **4.8%** of Monero blocks are Tari blocks: 400 ÷ 8,400,
     the ratio of the two difficulties. Monero produces ~20 blocks for every AGC block.
   - **B:** only **21%** of Tari blocks coincide with a Monero block (29 of 138), while 85% of Monero blocks (29 of 34) are Tari blocks. **AGC produced
     139 blocks while its parent produced 34.** Over the same 5.11 hours AGC ran ~4× *faster* than its parent, so it is not pinned to it in either direction.
   - **Both cases converged to the same AGC difficulty** (steady mean target 8,667 in A, 8,408 in B) although Monero's rates differ 87×.
     That is ≈ hashrate × 120 s: the miner's measured ~70 H/s × 120 = 8,400.
3. `[MEASURED]` **The retarget is a pure function of AGC's own history: exact reproduction.** I ported
   `raw_difficulty` to integer Python (`bench/block_timing/analysis/lwma.py`; the vectorised copy used by §5 matches it on 6,000 random windows, `analysis/check_port.py`) and fed
   it *only* AGC's header timestamps and AGC's previous targets. **It reproduces the node's `TargetDifficulty` for all 290 of 290 blocks (151 in A, 139 in B),
   bit for bit.** A rule that had any Monero term would have missed. One detail the reproduction pinned down: the node keeps the **genesis block out of
   the window**, so block 3's target is `1000 · 120 · 32 / (4 s · 32)` = 30,000 in B (the observed value).

**The retarget also responds to AGC's own intervals** `[MEASURED]`: starting from a 1,000 floor against a true ~8,400, the target by block was
A: 1,000 · 12,000 · 23,400 · 9,793 · 6,873 · 7,762 · 8,329 · 7,489 · 9,123 · 8,728 · 8,940 (block 2 took 10 s, block 3 45 s, block 4 264 s);
B: 1,000 · 30,000 · 5,470 · 7,992 · 4,645 · 5,851 · 5,797 · 6,668 · 6,846 · 6,612 · 7,108 (block 2 took 4 s, block 3 508 s). Fast blocks push it up, slow blocks pull it down, and
both settle around the hashrate-implied 8,400 within about 10 blocks, on very different Monero timelines.

## 4. Monero pace does not matter, but the parent's own rules do

`[MEASURED]` Two things went through the Monero side that AGC did not choose, and neither disturbed it: **Case A's Monero chain crossed height 2,112, past which Monero's RandomX seed key changes**
(`[READ]` Monero's rule; the re-key itself was not logged, but the driver re-keys on a new `seed_hash`, no error appeared, and AGC kept accepting blocks through Monero height 3,068), and **Case B's
Monero blocks arrived up to 1,830 s apart** with AGC blocks between them.

`[READ]` What merge-mining does tie AGC to is the *validity* of a Monero-shaped block (the PoW proof carries a Monero header and a Merkle path to AGC's
hash, `monero_rx/`). It does not tie AGC's *timestamps* or *pace* to it.

## 5. Epoch drift `[DERIVED]` and what decides "an epoch means a month"

An epoch is **21,600 blocks** (height ÷ 21,600), so the question is how long 21,600 blocks take.
The 5-hour runs above cannot answer it directly (§2: CIs of ±20%). The drift is therefore computed by
Monte Carlo of the ported LWMA, **whose exactness on 290 real blocks is §3.3**: solve times exponential in `difficulty ÷ hashrate`,
header stamps in whole seconds, 45-block window, backoff disabled, 200 independent chains × 21,600 blocks each.
`bench/block_timing/analysis/simulate.py`, `scenarios.py`, `launch.py`.
The scenario clock starts at the warm-up (46 + 300 blocks, ~11.5 h before block 0 of the epoch), so "hour 300" falls ~288 h into the measured epoch; hashrate is read once per block.

| Scenario `[DERIVED]` | mean interval | epoch length | drift from 21,600 × 120 s = 720 h |
|---|---|---|---|
| **Constant hashrate** | **122.04 s** | **732.2 h** (sd 0.66 h; every chain 730.8–734.0) | **+12.2 h (+1.7%)** |
| Hashrate ×2 per epoch | 121.9 s | 731.5 h | +11.5 h |
| Hashrate ×10 per epoch (launch ramp) | 121.7 s | 730.3 h | +10.3 h |
| Hashrate ÷2 per epoch | 122.1 s | 732.7 h | +12.7 h |
| Step ×2 at hour 300 | 121.9 s | 731.7 h | +11.7 h |
| Step ×0.5 at hour 300 | 122.1 s | 732.8 h | +12.8 h |
| Step ×10 at hour 300 | 121.8 s | 731.0 h | +11.0 h |
| Step ×0.1 at hour 300 | 122.7 s | 736.4 h (sd 0.98 h) | +16.4 h |

Simulated interval shape at constant hashrate: p50 83, p95 370, p99 579, max 2,804 s, variance 15,604 — the same shape as the measured Case A
(p50 80, p95 339, variance 15,552).

- **Answer to the spec's question: epoch 1 ends ~12 h (0.5 day) after 21,600 × 120 s, in every scenario 10–17 h late.** Not a Monero effect: it
  is **Tari's LWMA estimator**, which divides by a weighted mean of noisy solve times (a convex function, so it overestimates difficulty on average),
  plus its 6 × target clip on solve times (removing the clip in the simulation lowers the mean 122.03 → 121.59 s, so ~0.4 s of the 2 s is the clip; the
  rest I attribute to the estimator, `[DERIVED]`, not separately isolated).
- **Against the calendar, it is a wash.** The mean Gregorian month is 730.5 h; a simulated epoch is 732.2 h, 1.7 h longer. Tuning the nominal
  120 s down to hit exactly 720 h would move it further from the calendar month than leaving it.
- ⚠️ The **very small sd (0.66 h)** is an **idealised** lower bound: with constant hashrate the LWMA feedback makes the *sum* of 21,600 intervals far more regular
  than 21,600 independent draws (which would give sd ≈ 4.9 h). **Real hashrate is not constant**, and the ×0.1 step above (a 90% miner exit) shows what a shock
  does: +4 h more and a wider spread. Do not read 0.66 h as a promise.
- ⚠️ `[DERIVED]` **Two consequences for other frozen numbers, not changed here.** (1) `economy.md` §2 says *"262,800 blocks a year"*: at 122 s that is **371 days**, so
  miners' emission per calendar year is ~1.7% below the table's, and a "year" of the curve lasts ~6 days more (371 rather than 365). (2) *0.5% a month* is per epoch, so per **732 h** rather than 720 h.
  Neither contradicts anything frozen (the frozen constants are the 120 s target and the block counts); both are worth the founder knowing.

### The launch floor is the one hard constraint `[DERIVED]`, for Story 2.2

Cold start (empty window, difficulty starting at the configured floor `min_difficulty` = `F` × the true equilibrium `hashrate × 120`), epoch 1 = the first 21,600 blocks. `launch.py` default, **12 chains per row** (medians); it reports convergence only from block 6 on (`b > 5`), so
"block 6" means "by block 6", not a measured first block:

| F | epoch 1 | first block whose target is within 0.7–1.4× of true |
|---|---|---|
| 0.001, 0.01, 0.1 | **732.4 h** (identical to steady state) | block 6–6.5 (0.17–0.24 h) |
| **1** | **773.7 h (+41 h over steady)** | block 6.5 |
| **10** | **7,197 h (10×)** | never; the floor binds |
| **100** | **71,975 h** | never |

**`min_difficulty` is a floor the retarget cannot go below.** If it sits at or above the equilibrium difficulty, blocks are slower than 120 s by the same factor and the epoch
stretches with it. A floor ≥ 10× too high stops the chain from ever reaching 120 s. When difficulty sits at the floor, timing is the floor's, not the
target's. **Story 2.2 must set AGC's genesis `min_difficulty` well below the smallest launch hashrate anyone would credibly bring** (≤ 0.1 × `hashrate × 120`; the spike
ran at F ≈ 0.12 and converged in ~6 blocks), and not tune it to today's laptop. `[CANDIDATE]`

## 6. What this does not show

- `[MEASURED]` **One machine, ~70 H/s per case, 5 hours, 151 and 139 blocks.** Real merge-mining has thousands of miners and a hashrate that
  moves. Bias claims in §5 are simulation; timing independence in §3 is the mechanism plus 290 exact reproductions, not a large-N statistic.
- `[MEASURED]` **Light-mode RandomX**, not fast mode. Irrelevant to timing (difficulty is relative to whatever hashrate there is).
- `[READ]` **Timestamps are the miner's.** LWMA's inputs are header timestamps, bounded by `future_time_limit` (540 s here) and the median-of-11 rule
  (`consensus_constants.rs`). A colluding majority can skew wall-clock epoch length by timestamp choice; the epoch is a **block count**, so demurrage
  arithmetic is never affected, only the *time* an epoch takes. Not measured; noted for Story 1.12's attack review.
- `[MEASURED]` The stock Tari localnet does not retarget at all (min = max = 1 difficulty). The measurements needed the scratch patch above;
  they are not a description of Tari's shipped localnet.
- ⛔ Case B's "slower" Monero is 530 s, not a full stall. A Monero stall would not change the result (AGC's blocks are found by the same hashes and need only
  the proxy and monerod running as a template source) but was **not run**. `[OPEN, cheap to test if the founder wants it]`

- `[READ]` (driver source) **The driver adds up to ~2 s of jitter to header timestamps.** It refreshes templates every 2 s (`REFRESH_MS`) and the node stamps the template,
  not the solve. That is mean-neutral for intervals but widens them by a similar size to the ~2 s bias §5 attributes to the estimator, which is one more reason the
  drift figure is the simulation's and not these runs'.
- `[MEASURED]` **`analysis/check_port.py`** pins the vectorised LWMA used by the drift tables (`simulate.py`) to the scalar port validated on the node
  (`lwma.py`): 6,000 random windows, including non-monotone timestamps, the 6× clip and the `mn`/`mx` clamps, 0 mismatches.

## 7. Reproduce

`bench/block_timing/README.md`. In brief: build Tari `97aa59e` with the patch, get `monerod v0.18.5.1`, build `driver/`, run
`SCRATCH=<dir> start_case.sh A 28080 400 1000 3` and `… B 38080 48000 1000 3`, dump each node's `header-stats`, run `analysis/analyze.py` (needs `numpy`, `scipy`) and `analysis/check_port.py`. The drivers' raw `events.jsonl` (hash counts, submits) are kept as `analysis/{A,B}_events.jsonl.gz`.
Tari nodes take ~5 minutes to reach *Listening* (120 s DHT bootstrap wait plus three network-silence events) with no peers.
Setup lessons beyond S-4's: the proxy wants `http://host:port` for gRPC; the node needs `-p base_node.p2p.transport.type=tcp`,
`allow_test_addresses=true` and a distinct `http_wallet_query_service.port` per node; **never pipe the node through `tee`: Ctrl-C to reach its command shell then kills both**; a regtest `monerod` **wipes its chain on
every start**, so keep its log (the run's Monero record is `monerod.log`).
