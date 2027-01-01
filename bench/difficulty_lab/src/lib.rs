//! Story 17.9: a difficulty laboratory on the node's REAL `LinearWeightedMovingAverage` (D-827 R6, R15, D-828).
//!
//! Nothing here re-implements the difficulty algorithm. [`Chain`] holds a `tari_core::proof_of_work::lwma_diff::LinearWeightedMovingAverage`,
//! asks it for the next target exactly as the node does (`TargetDifficultyWindow::calculate`: the LWMA's answer, `min` when it has none,
//! clamped to `[min, max]`; the same-algorithm backoff is off on every AGC network, so adjusted target == target), and appends every block
//! it mines. The constants come from the node's own `ConsensusConstants::mainnet()`; the lab never sets one.
//!
//! What the lab MODELS (and the node does not do inside the LWMA): the header validator's timestamp rule (a stamp must exceed the median of
//! the last `median_timestamp_count` stamps and must not exceed the clock plus the future-time limit) and the miner. Both are in [`Chain::mine`].
//! The median in that rule is NOT the lab's: it is the node's `calc_median_timestamp`, compiled from the node's own source text (`build.rs`).
//! `[CANDIDATE]`: an idealised miner, a simulation, nothing here clears I-9.

use phase1_math::{block_reward, COIN};
use tari_core::proof_of_work::lwma_diff::{LinearWeightedMovingAverage, LWMA_MAX_BLOCK_TIME_RATIO};
use tari_core::proof_of_work::MAX_POW_BACKOFF_MODIFIER;
use tari_transaction_components::consensus::ConsensusConstants;
use tari_transaction_components::tari_proof_of_work::{Difficulty, DifficultyAdjustment, PowAlgorithm};
use tari_utilities::epoch_time::EpochTime;

/// The node's own `calc_median_timestamp`, taken as source text from `node/base_layer/core/src/validation/helpers.rs` by `build.rs`
/// (`validation::helpers` is `pub(crate)`). The lab supplies only the names the function reads; its `trace!` lines are dropped.
mod node_median {
    use tari_core::validation::ValidationError;
    use tari_utilities::epoch_time::EpochTime;

    macro_rules! trace {
        ($($t:tt)*) => {};
    }

    include!(concat!(env!("OUT_DIR"), "/node_median.rs"));
}

pub mod stamp_rule;
pub mod strategies;
pub use strategies::*;

pub mod candidates;
pub use candidates::*;

pub mod attack_cost;
pub mod retirement;

pub mod pass_lines;
pub mod round2;
pub use round2::*;
pub mod pass_lines_2e;
pub mod round3;
pub use round3::*;
pub mod pass_lines_2f;
pub mod round4;
pub use round4::*;

/// The constants in force, read from the node (MainNet, the entry active at height 0), never retyped.
#[derive(Debug, Clone, Copy)]
pub struct Constants {
    pub target_time: u64,
    pub window: usize,
    pub future_time_limit: u64,
    pub median_count: usize,
    pub min_difficulty: u64,
    pub max_difficulty: u64,
    pub pow_backoff_cap: u64,
    /// `LWMA_MAX_BLOCK_TIME_RATIO * target_time`: the largest solve time the LWMA will count.
    pub solve_time_cap: u64,
    /// NOT a node constant: Story 19.2b's candidate difficulty rule, carried here so every strategy can be played under it.
    /// [`Constants::mainnet`] sets [`Rule::R0`], today's rule.
    pub rule: Rule,
}

impl Constants {
    pub fn mainnet() -> Self {
        let c = ConsensusConstants::mainnet().remove(0);
        let a = PowAlgorithm::RandomXM;
        let target_time = c.pow_target_block_interval(a);
        Self {
            target_time,
            window: c.difficulty_block_window() as usize,
            future_time_limit: ftl_seconds(&c),
            median_count: c.median_timestamp_count(),
            min_difficulty: c.min_pow_difficulty(a).as_u64(),
            max_difficulty: c.max_pow_difficulty(a).as_u64(),
            pow_backoff_cap: c.pow_backoff_cap(),
            solve_time_cap: target_time * LWMA_MAX_BLOCK_TIME_RATIO,
            rule: Rule::R0,
        }
    }
}

/// The node exposes the future-time limit only as an absolute time (`ftl()` = now + limit); this reads it back as seconds, retrying across a clock-second tick.
fn ftl_seconds(c: &ConsensusConstants) -> u64 {
    loop {
        let before = EpochTime::now().as_u64();
        let f = c.ftl().as_u64();
        let after = EpochTime::now().as_u64();
        if before == after {
            return f - before;
        }
    }
}

/// A tiny deterministic generator (splitmix64), so a result is reproducible from its seed with no dependency.
pub struct Rng(pub u64);
impl Rng {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// Uniform in (0, 1).
    pub fn unit(&mut self) -> f64 {
        ((self.next_u64() >> 11) as f64 + 0.5) / (1u64 << 53) as f64
    }
    /// Exponential with the given mean.
    pub fn exp(&mut self, mean: f64) -> f64 {
        -mean * self.unit().ln()
    }
}

/// How the miner draws a solve time from the difficulty and its hashrate.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Solve {
    /// Exactly `difficulty / hashrate` (the assessor's idealised miner; DR-2 and DR-10).
    Exact,
    /// Exponential with that mean (a real proof-of-work lottery; L4 and DR-9).
    Random,
}

/// What the miner writes in a header's timestamp.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Stamp {
    /// The true time (floored), raised to median + 1 if the validator would otherwise refuse it.
    True,
    /// The previous stamp plus one target interval, never above the future limit (DR-2).
    BackDated,
    /// A share of blocks (parts per 1000) stamped at the future limit, the rest true (DR-9).
    LimitShare(u32),
}

#[derive(Debug, Clone)]
pub struct Block {
    pub stamp: u64,
    pub real_time: f64,
    pub difficulty: u64,
}

pub struct Chain {
    pub c: Constants,
    lwma: LinearWeightedMovingAverage,
    stamps: Vec<u64>,
    /// The recorded difficulty of every entry of `stamps` (the genesis entry is `Difficulty::min()`).
    diffs: Vec<u64>,
    pub blocks: Vec<Block>,
    pub clock: f64,
    /// ASERT's anchor, an index into `stamps`: the genesis, or the last block of a settled history (synthetic in the lab).
    anchor: usize,
    /// Story 19.2e: ASERT anchored at block 1 instead of `anchor` (L12). Story 19.2f: always, for [`Rule::AsertCapB1`] on a chain from genesis.
    anchor_at_first: bool,
    /// Story 19.2e: what [`Rule::CapLag`] reads before the first block the chain has: the floor for a chain from genesis, the settled
    /// target for a chain the lab settles (its synthetic history stands for a long-running chain, as ASERT's anchor choice does).
    lag_default: u64,
    min: Difficulty,
    max: Difficulty,
    rng: Rng,
    /// Blocks solved while median + 1 was already past the future limit. No stamp was then acceptable at that instant: the node would refuse
    /// the block until the clock moved on. The lab (as since Story 17.9) appends it at once, stamped at the limit. RESULTS.md, "Refused stamps".
    pub refused_stamps: usize,
}

impl Chain {
    /// A chain whose genesis is stamped `genesis_stamp`; the lab's real clock starts at `clock` (>= genesis_stamp: the gap of DR-2 is the difference).
    /// The genesis entry is recorded as the node records it: target `Difficulty::min()`.
    pub fn new(c: Constants, genesis_stamp: u64, clock: f64, seed: u64) -> Self {
        let min = Difficulty::from_u64(c.min_difficulty).expect("min");
        let max = Difficulty::from_u64(c.max_difficulty).expect("max");
        let mut lwma = LinearWeightedMovingAverage::new(c.window, c.target_time).expect("lwma");
        lwma.add_back(EpochTime::from(genesis_stamp), Difficulty::min(), Difficulty::min());
        Self { c, lwma, stamps: vec![genesis_stamp], diffs: vec![Difficulty::min().as_u64()], blocks: vec![], clock, anchor: 0, anchor_at_first: matches!(c.rule, Rule::AsertCapB1(..)), lag_default: c.min_difficulty, min, max, rng: Rng(seed), refused_stamps: 0 }
    }

    /// Today's target, exactly as `TargetDifficultyWindow::calculate` computes it from the node's LWMA (the `W` of Story 19.2b).
    pub fn node_difficulty(&self) -> u64 {
        let d = self.lwma.get_difficulty().unwrap_or(self.min);
        d.max(self.min).min(self.max).as_u64()
    }

    /// The next target under the rule in force (`c.rule`), as far as PAST blocks decide it. Under [`Rule::R0`] it is the node's. Under a
    /// stamp-reading rule it is `W`, the target of a candidate whose stamp opens no discount ([`Chain::difficulty_for_stamp`]).
    pub fn next_difficulty(&self) -> u64 {
        match self.c.rule {
            Rule::R0 | Rule::StampGap(_) | Rule::MedianGap(_) | Rule::OneBlockGap(_) => self.node_difficulty(),
            Rule::Asert(tau) => self.asert_next(tau),
            Rule::AsertCap(tau, permille) | Rule::AsertCapB1(tau, permille) => self.risen(self.asert_next(tau), permille),
            Rule::CapLag(permille, k) => {
                let earlier = match self.diffs.len().checked_sub(CAPLAG_LOOKBACK) {
                    Some(i) if i >= 1 => self.diffs[i],
                    _ => self.lag_default,
                };
                self.risen(self.node_difficulty(), permille).min(earlier.saturating_mul(k)).max(self.c.min_difficulty)
            }
            Rule::RiseCap(permille) => self.risen(self.node_difficulty(), permille),
            Rule::StampGapCap2(_) => self.risen(self.node_difficulty(), 2_000),
            Rule::ClampedGap(_) => {
                let from = self.stamps.len().saturating_sub(self.c.window + 1);
                lwma_copy_clamped(&self.stamps[from..], &self.diffs[from..], self.c.target_time, self.c.target_time / 6, self.c.solve_time_cap)
                    .unwrap_or(self.c.min_difficulty)
                    .clamp(self.c.min_difficulty, self.c.max_difficulty)
            }
            Rule::Cap(ratio) => {
                let from = self.stamps.len().saturating_sub(self.c.window + 1);
                lwma_copy(&self.stamps[from..], &self.diffs[from..], self.c.target_time, ratio * self.c.target_time)
                    .unwrap_or(self.c.min_difficulty)
                    .clamp(self.c.min_difficulty, self.c.max_difficulty)
            }
            Rule::Eda => {
                let w = self.node_difficulty();
                if self.eda_condition() {
                    let parent = u128::from(*self.diffs.last().expect("genesis"));
                    let cut = u64::try_from(parent * 4 / 5).expect("below the parent");
                    w.min(cut).max(self.c.min_difficulty)
                } else {
                    w
                }
            }
        }
    }

    /// [`capped_step`] on the parent's recorded target.
    fn risen(&self, w: u64, permille: u64) -> u64 {
        capped_step(*self.diffs.last().expect("genesis"), w, permille, self.c.min_difficulty)
    }

    /// ASERT's target for the next block, read off the parent against the anchor.
    fn asert_next(&self, tau: u64) -> u64 {
        let last = self.stamps.len() - 1;
        if self.anchor_at_first && last == 0 {
            return self.c.min_difficulty;
        }
        let anchor = if self.anchor_at_first { 1 } else { self.anchor };
        let d0 = self.diffs[anchor].max(self.c.min_difficulty);
        // T * dheight - dstamp
        let ahead = i128::from(self.c.target_time) * (last - anchor) as i128 - (i128::from(self.stamps[last]) - i128::from(self.stamps[anchor]));
        asert_difficulty(d0, ahead, tau, self.c.min_difficulty, self.c.max_difficulty)
    }

    /// Story 19.2e, L12: anchor ASERT at block 1 instead of at the genesis.
    pub fn anchor_at_block_one(&mut self) {
        self.anchor_at_first = true;
    }

    /// Story 19.2f, the re-anchor check only: anchor ASERT at entry `i` of this chain (its stamp and its recorded target).
    pub fn reanchor_at(&mut self, i: usize) {
        assert!(i >= 1 && i < self.stamps.len(), "an anchor the chain holds");
        self.anchor = i;
        self.anchor_at_first = false;
    }

    /// The stamp a stamp-reading rule measures the candidate's gap from: the parent's, or (`MedianGap`) the median of the parent's window.
    pub fn gap_anchor(&self) -> u64 {
        match self.c.rule {
            Rule::MedianGap(_) => self.median(),
            _ => self.last_stamp(),
        }
    }

    /// The target of a candidate block stamped `stamp`: only a stamp-reading rule looks at it.
    pub fn difficulty_for_stamp(&self, stamp: u64) -> u64 {
        let w = self.next_difficulty();
        match self.c.rule.gap_targets() {
            Some(targets) => stamp_discount(w, targets * self.c.target_time, stamp.saturating_sub(self.gap_anchor()), self.c.min_difficulty),
            None => w,
        }
    }

    /// `r2_eda`'s condition for the next block: `median(parent) - median(parent - 6) > 72 T`. False while there is no `parent - 6`.
    /// It reads stamps only, so a strategy may read it on a chain that runs any rule.
    pub fn eda_condition(&self) -> bool {
        let n = self.stamps.len();
        n > EDA_BLOCKS && self.median_ending_at(n - 1).saturating_sub(self.median_ending_at(n - 1 - EDA_BLOCKS)) > EDA_TARGETS * self.c.target_time
    }

    pub fn last_stamp(&self) -> u64 {
        *self.stamps.last().expect("genesis")
    }

    /// Every stamp, genesis first.
    pub fn stamps(&self) -> &[u64] {
        &self.stamps
    }

    /// Recorded difficulties, genesis first.
    pub fn difficulties(&self) -> &[u64] {
        &self.diffs
    }

    /// Seeds the window with `n` honest blocks at an exact equilibrium for `hashrate`, so a strategy starts from a settled chain.
    pub fn settle(&mut self, hashrate: f64, n: usize) {
        let d = (hashrate * self.c.target_time as f64) as u64;
        let d = d.max(self.c.min_difficulty);
        let tt = self.c.target_time;
        for _ in 0..n {
            self.clock += tt as f64;
            let s = self.clock.floor() as u64;
            let dd = Difficulty::from_u64(d).unwrap();
            self.lwma.add_back(EpochTime::from(s), dd, dd);
            self.stamps.push(s);
            self.diffs.push(d);
        }
        self.anchor = self.stamps.len() - 1;
        // Story 19.2f: a settled chain stands for a long-running one, so its anchor is the last settled block, not block 1
        if matches!(self.c.rule, Rule::AsertCapB1(..)) {
            self.anchor_at_first = false;
        }
        self.lag_default = d;
    }

    /// The median the next block's stamp must exceed: the node's own function over the last `median_count` stamps (fewer near genesis).
    pub fn median(&self) -> u64 {
        self.median_ending_at(self.stamps.len() - 1)
    }

    /// The node's median of the (up to) `median_count` stamps ending at index `last`.
    pub fn median_ending_at(&self, last: usize) -> u64 {
        let n = self.c.median_count.min(last + 1);
        let v: Vec<EpochTime> = self.stamps[last + 1 - n..=last].iter().map(|s| EpochTime::from(*s)).collect();
        node_median::calc_median_timestamp(&v).expect("the window is never empty").as_u64()
    }

    /// Draws the solve of the next block at `hashrate` (H/s) by a miner who stamps the true time, and advances the clock. Returns
    /// `(difficulty, solve time in seconds)`. [`Chain::publish`] must follow.
    pub fn solve(&mut self, hashrate: f64, solve: Solve) -> (u64, f64) {
        let f = self.find(hashrate, [Miner::all(Want::True), Miner::NONE], solve);
        (f.d[0], f.dt)
    }

    /// The one solving routine: up to two miners share `total` H/s, each with its own stamp. One Exp(1) draw (random solves), advances the
    /// clock, publishes nothing and draws no winner.
    ///
    /// A rule that does not read the candidate stamp, with miners who are always there, is solved in closed form: `difficulty / total` times
    /// the draw (the arithmetic of Stories 17.9 and 19.1). Otherwise the block is found at the first `t` where the integral of
    /// `sum(hashrate_i / D(stamp_i(t)))` reaches the draw, taken second by second (a stamp, and so `D`, changes only with the clock's second).
    pub fn find(&mut self, total: f64, miners: [Miner; 2], solve: Solve) -> Found {
        let work = match solve {
            Solve::Exact => 1.0,
            Solve::Random => self.rng.exp(1.0),
        };
        let start = self.clock;
        let median_next = self.median() + 1;
        let anchor = self.gap_anchor();
        let w = self.next_difficulty();
        let ftl = self.c.future_time_limit;
        let discount = self.c.rule.gap_targets();
        let reads = discount.is_some();
        let gated = miners.iter().any(|m| m.joins_after_gap.is_some());
        let (t, floor) = (self.c.target_time, self.c.min_difficulty);
        // seconds stepped one by one before the integral takes longer steps (waits under 19.2d can reach years). `r3_*` keeps one-second steps far
        // longer. Every other rule solved by the integral (a gated miner under `r0`, a cap or EDA too) takes long steps past 1,000,000 s; the
        // pinned 19.2b figures are unchanged.
        let fine_steps: u64 = if matches!(self.c.rule, Rule::StampGap(_)) { 50_000_000 } else { 1_000_000 };
        // (stamp, difficulty, active) of miner `m` at the clock second `second`, `elapsed` seconds into this solve
        let at = |m: &Miner, second: u64, elapsed: f64| {
            let stamp = m.want.value(second, second + ftl, elapsed).max(median_next).min(second + ftl);
            let gap = stamp.saturating_sub(anchor);
            let d = match discount {
                Some(targets) => stamp_discount(w, targets * t, gap, floor),
                None => w,
            };
            let active = m.frac > 0.0 && m.joins_after_gap.is_none_or(|g| gap > g);
            (stamp, d, active)
        };
        let rate = |m: &Miner, d: u64, active: bool| if active { total * m.frac / d as f64 } else { 0.0 };
        let mut active_secs = [0.0f64; 2];
        // 19.2d's stamp-reading rules: when nobody's stamp moves with the clock (median + 1, or a fixed stamp already inside the limit),
        // nobody's difficulty does, and the solve is a closed form however long it is. (`r3_*` keeps the integral, as 19.2b ran it.)
        let still = !gated
            && !matches!(self.c.rule, Rule::StampGap(_))
            && median_next <= start.floor() as u64 + ftl
            && miners.iter().all(|m| {
                m.frac <= 0.0 || matches!(m.want, Want::MedianPlusOne) || matches!(m.want, Want::Fixed(s) if s <= start.floor() as u64 + ftl)
            });
        let dt = if reads && still {
            let rates: Vec<f64> = miners.iter().map(|m| rate(m, at(m, start.floor() as u64, 0.0).1, m.frac > 0.0)).collect();
            let dt = work / (rates[0] + rates[1]);
            for (a, m) in active_secs.iter_mut().zip(&miners) {
                *a = if m.frac > 0.0 { dt } else { 0.0 };
            }
            self.clock += dt;
            dt
        } else if !reads && !gated {
            let dt = w as f64 / total * work;
            for (a, m) in active_secs.iter_mut().zip(&miners) {
                *a = if m.frac > 0.0 { dt } else { 0.0 };
            }
            self.clock += dt;
            dt
        } else {
            let mut remaining = work;
            let mut now = start;
            let mut steps = 0u64;
            loop {
                let mut second = now.floor() as u64;
                let mut end = (second + 1) as f64;
                // a long step, a 100,000th of the time already spent, judged at its middle (the rate is linear in the stamp)
                let long = if steps > fine_steps { ((now - start) * 1e-5).floor() } else { 0.0 };
                if long > 1.0 {
                    end = second as f64 + long;
                }
                for m in &miners {
                    if let Want::LimitAfter(cut) = m.want {
                        let edge = start + cut;
                        if edge > now && edge < end {
                            end = edge;
                        }
                    }
                }
                // past 2^53 s a second is under the clock's resolution: always move on (a coarse run; its sizes mean little)
                if end <= now {
                    end = now.next_up();
                }
                let mid = (now + end) / 2.0 - start;
                if long > 1.0 {
                    second = ((now + end) / 2.0).floor() as u64;
                }
                let mut rates = [0.0f64; 2];
                for (r, m) in rates.iter_mut().zip(&miners) {
                    let (_, d, active) = at(m, second, mid);
                    *r = rate(m, d, active);
                }
                let sum = rates[0] + rates[1];
                let len = end - now;
                if sum * len > remaining {
                    let part = remaining / sum;
                    for (a, r) in active_secs.iter_mut().zip(rates) {
                        *a += if r > 0.0 { part } else { 0.0 };
                    }
                    now += part;
                    break;
                }
                remaining -= sum * len;
                for (a, r) in active_secs.iter_mut().zip(rates) {
                    *a += if r > 0.0 { len } else { 0.0 };
                }
                now = end;
                steps += 1;
                assert!(steps < 100_000_000, "the solve integral did not end");
            }
            self.clock = now;
            now - start
        };
        let second = self.clock.floor() as u64;
        let mut f = Found { dt, d: [w; 2], stamp: [0; 2], share: [0.0; 2], active_secs };
        let mut rates = [0.0f64; 2];
        for i in 0..2 {
            let (stamp, d, active) = at(&miners[i], second, dt);
            (f.stamp[i], f.d[i], rates[i]) = (stamp, d, rate(&miners[i], d, active));
        }
        let sum = rates[0] + rates[1];
        f.share = if !reads && !gated { [miners[0].frac, miners[1].frac] } else { [rates[0] / sum, rates[1] / sum] };
        f
    }

    /// The latest stamp the validator accepts at the present clock.
    pub fn limit(&self) -> u64 {
        self.clock.floor() as u64 + self.c.future_time_limit
    }

    /// Appends a block of difficulty `d` to the REAL LWMA. The miner wants the stamp `want`; the header validator's rule is applied: not
    /// strictly above the median of the last `median_count` stamps, and not above clock + limit. When both cannot hold (median + 1 is past
    /// the limit) the limit wins and `refused_stamps` counts the block. Returns the stamp.
    pub fn publish(&mut self, d: u64, want: u64) -> u64 {
        let above_median = self.median() + 1;
        if above_median > self.limit() {
            self.refused_stamps += 1;
        }
        let ts = want.max(above_median).min(self.limit());
        // `d` is the block's work. Under a one-block discount the difficulty window records the undiscounted `W` instead.
        let recorded = if matches!(self.c.rule, Rule::OneBlockGap(_)) { self.next_difficulty() } else { d };
        let dd = Difficulty::from_u64(recorded).unwrap();
        self.lwma.add_back(EpochTime::from(ts), dd, dd);
        self.stamps.push(ts);
        self.diffs.push(recorded);
        self.blocks.push(Block { stamp: ts, real_time: self.clock, difficulty: d });
        ts
    }

    /// Mines one block at `hashrate` (H/s): draws the solve time, advances the clock, stamps the header under the
    /// policy and the validator's rule, appends it to the REAL LWMA. Returns the block's difficulty.
    pub fn mine(&mut self, hashrate: f64, solve: Solve, stamp: Stamp) -> u64 {
        let want = match stamp {
            Stamp::True => Want::True,
            Stamp::BackDated => Want::Fixed(self.last_stamp() + self.c.target_time),
            Stamp::LimitShare(ppt) => return self.mine_two(hashrate, ppt, Want::Limit, Want::True, solve).1,
        };
        let f = self.find(hashrate, [Miner::all(want), Miner::NONE], solve);
        self.publish(f.d[0], f.stamp[0]);
        f.d[0]
    }

    /// Mines one block of a network in which a minority of `ppt` / 1000 of the hashrate stamps `minority` and the rest `majority`. The solve is
    /// drawn first, then ONE draw says who found it (the order of Stories 17.9 and 19.1; where both stamps meet one difficulty the draw is
    /// the integer `ppt`, so [`Rule::R0`] reproduces their figures). Returns `(the minority found it, difficulty, solve time)`.
    pub fn mine_two(&mut self, hashrate: f64, ppt: u32, minority: Want, majority: Want, solve: Solve) -> (bool, u64, f64) {
        let frac = ppt as f64 / 1000.0;
        let f = self.find(hashrate, [Miner { frac, want: minority, joins_after_gap: None }, Miner { frac: 1.0 - frac, want: majority, joins_after_gap: None }], solve);
        let draw = self.rng.next_u64() % 1000;
        let won = if f.d[0] == f.d[1] { draw < ppt as u64 } else { (draw as f64) < f.share[0] * 1000.0 };
        let i = usize::from(!won);
        self.publish(f.d[i], f.stamp[i]);
        (won, f.d[i], f.dt)
    }

    /// A seeded draw: true with probability `ppt` / 1000 (who found the block).
    pub fn draw_share(&mut self, ppt: u32) -> bool {
        (self.rng.next_u64() % 1000) < ppt as u64
    }
}

pub fn reward_agc_per_block() -> f64 {
    (block_reward(0) / COIN) as f64
}

pub fn backoff_modifier_bound() -> u64 {
    MAX_POW_BACKOFF_MODIFIER
}

// ---------------------------------------------------------------- the strategies

pub const GENESIS_STAMP: u64 = 1789711200; // 18 Sep 2026 08:00 +0200 (genesis_block.rs:103): only gaps from it matter here
pub const MINER_10MHS: f64 = 10_000_000.0;

/// L4: steady state. Honest hashrate, true timestamps, a random solve. Returns the mean block time over `n` blocks after the window has settled.
pub fn steady_state_mean(n: usize, seed: u64) -> f64 {
    steady_state_mean_with(Constants::mainnet(), n, seed)
}

/// L4 on a copy of the constants.
pub fn steady_state_mean_with(c: Constants, n: usize, seed: u64) -> f64 {
    let h = 100_000.0 * 4.0;
    let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, seed);
    ch.settle(h, c.window + 1);
    let t0 = ch.clock;
    for _ in 0..n {
        ch.mine(h, Solve::Random, Stamp::True);
    }
    (ch.clock - t0) / n as f64
}

/// L2 / DR-9: the mean block time with `share_ppt` parts per thousand of blocks stamped at the future limit.
pub fn dr9_mean_block_time(share_ppt: u32, n: usize, seed: u64) -> f64 {
    dr9_with(Constants::mainnet(), share_ppt, n, seed)
}

/// DR-9 on a copy of the constants (a WHAT-IF in the lab's own model: the node's constants are never touched; used to show the cause).
pub fn dr9_with(c: Constants, share_ppt: u32, n: usize, seed: u64) -> f64 {
    let h = 400_000.0;
    let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, seed);
    ch.settle(h, c.window + 1);
    // a settling run under the policy itself, so the difficulty has found its fixed point before the measured run
    for _ in 0..2 * c.window {
        ch.mine(h, Solve::Random, Stamp::LimitShare(share_ppt));
    }
    let t0 = ch.clock;
    for _ in 0..n {
        ch.mine(h, Solve::Random, Stamp::LimitShare(share_ppt));
    }
    (ch.clock - t0) / n as f64
}

#[derive(Debug, Clone)]
pub struct Dr2 {
    pub gap_secs: u64,
    pub blocks_at_floor: usize,
    /// Every block the miner made before the difficulty caught up with its hashrate.
    pub blocks_total: usize,
    pub real_hours: f64,
    /// Blocks mined in the first real hour.
    pub blocks_first_hour: usize,
    /// (blocks in the first real hour - honest blocks in an hour) x the block reward, in AGC. At gap 0 this is "the extra coin in the first hour".
    pub extra_coin_first_hour: f64,
    /// What an honest chain would have made in the same real time (one block per target interval).
    pub honest_blocks: f64,
    /// (blocks - honest blocks) x the block reward, in AGC: the coin taken beyond the schedule over the whole attack (gap 0: the "extra coin in the first hour").
    pub extra_coin: f64,
    /// See [`Chain::refused_stamps`].
    pub refused_stamps: usize,
}

/// L1 / DR-2: a prepared miner of `hashrate` back-dates from the genesis stamp. The chain's real clock starts `gap_secs` after the genesis
/// stamp. The miner mines on until a block costs it a whole target interval (the difficulty has caught up with its hashrate): `blocks_at_floor`
/// counts the blocks mined at exactly the floor and `real_hours` the real time to that point (the assessor's table has the same shape).
pub fn dr2(gap_secs: u64, hashrate: f64) -> Dr2 {
    dr2_with(Constants::mainnet(), gap_secs, hashrate)
}

/// DR-2 on a copy of the constants (a WHAT-IF in the lab's own model, as [`dr9_with`]: used to reproduce the assessor, who measured at 540 s).
pub fn dr2_with(c: Constants, gap_secs: u64, hashrate: f64) -> Dr2 {
    let mut ch = Chain::new(c, GENESIS_STAMP, (GENESIS_STAMP + gap_secs) as f64, 1);
    let start = ch.clock;
    let mut at_floor = 0usize;
    let mut total = 0usize;
    let mut first_hour = 0usize;
    let cap = 400_000usize; // 63 days is 90,720 intervals; the loop ends when the difficulty leaves the floor
    for _ in 0..cap {
        let d = ch.mine(hashrate, Solve::Exact, Stamp::BackDated);
        total += 1;
        if d == c.min_difficulty {
            at_floor += 1;
        }
        if ch.clock - start <= 3600.0 {
            first_hour += 1;
        }
        // the attack is over when a block costs the miner a whole target interval: the difficulty has caught up with the hashrate
        if ch.next_difficulty() as f64 / hashrate >= c.target_time as f64 {
            break;
        }
    }
    assert!(total < cap, "dr2 hit its iteration cap before the difficulty caught up: the figures would be truncated");
    let hours = (ch.clock - start) / 3600.0;
    // an honest chain: the difficulty is whatever makes `hashrate` mine one block per target interval
    let honest = (ch.clock - start) / c.target_time as f64;
    let r = reward_agc_per_block();
    Dr2 {
        gap_secs,
        blocks_at_floor: at_floor,
        blocks_total: total,
        real_hours: hours,
        blocks_first_hour: first_hour,
        extra_coin_first_hour: (first_hour as f64 - 3600.0 / c.target_time as f64) * r,
        honest_blocks: honest,
        extra_coin: (total as f64 - honest) * r,
        refused_stamps: ch.refused_stamps,
    }
}

#[derive(Debug, Clone)]
pub struct Dr10 {
    pub drop_factor: f64,
    pub first_block_min: f64,
    pub ten_blocks_h: f64,
    pub hours_to_under_2_min: f64,
}

/// L3 / DR-10: a chain settled at `h0`; the hashrate falls by `factor` and stays there. Measured with the idealised exact miner: the
/// first block's duration, the time to ten blocks, and the real time until the expected block time (difficulty / hashrate) is under two minutes.
pub fn dr10(factor: f64) -> Dr10 {
    dr10_with(Constants::mainnet(), factor)
}

/// DR-10 on a copy of the constants.
pub fn dr10_with(c: Constants, factor: f64) -> Dr10 {
    let h0 = 1_000_000.0 * 10.0;
    let mut ch = Chain::new(c, GENESIS_STAMP, GENESIS_STAMP as f64, 1);
    ch.settle(h0, c.window + 1);
    let h = h0 / factor;
    let t0 = ch.clock;
    let mut first = 0.0;
    let mut ten = 0.0;
    let mut under2 = None;
    let mut i = 0usize;
    while (under2.is_none() || i < 10) && i < 200_000 {
        if under2.is_none() && ch.next_difficulty() as f64 / h < 120.0 {
            under2 = Some(ch.clock - t0);
            if i >= 10 {
                break;
            }
        }
        ch.mine(h, Solve::Exact, Stamp::True);
        i += 1;
        if i == 1 {
            first = ch.clock - t0;
        }
        if i == 10 {
            ten = ch.clock - t0;
        }
    }
    assert!(under2.is_some() && i >= 10, "dr10 did not reach its measurement points");
    Dr10 {
        drop_factor: factor,
        first_block_min: first / 60.0,
        ten_blocks_h: ten / 3600.0,
        hours_to_under_2_min: under2.unwrap_or(f64::INFINITY) / 3600.0,
    }
}
