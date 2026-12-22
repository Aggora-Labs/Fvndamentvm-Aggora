//! Story 19.2b (D-905): candidate difficulty rules for a pool that leaves, the attacks on them and the thresholds. `[CANDIDATE]`
//! `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! (Corrected after the first run, on the reading of T4: the winner draw had shared the chain's stream and was made only when the two blocks
//! differed; the `r1_*` trigger had watched the capped difficulty instead of `W`; refused stamps of `hop` runs were counted twice. No
//! threshold and no rule changed.)
//!
//! The candidates, the strategies and every threshold are the spec's
//! (an internal planning record (not published)), written before
//! any run. Where the spec left a detail open it was fixed HERE, before the first run, and is not changed by a result:
//!
//! 1. `hop` and `hop_false` are judged at TWO ends: after the five cycles, and at the end of S1's whole run (one more pool phase, then gone
//!    until the chain is back). Both must hold: the long slow tail of the second would hide blocks gained in the first.
//! 2. `hop_false`: in a pool phase of P blocks the pool stamps median + 1 and, on the phase's last 11 blocks, the limit; the mirror is the
//!    limit with median + 1 on the last 11. The other (base) hashrate stamps the true time.
//! 3. A `trigger` run is: one pool phase of P blocks, then five times (away; back for P blocks). `r1_*`: away until `W` (today's LWMA, as the
//!    spec defines it) is at most a tenth (or a half) of its value at departure, or 10 windows of blocks have passed. `r2_eda`: away until the condition has held
//!    and holds no longer; if it never held, P blocks. `r3_*`: five times (P blocks of normal pool mining; then P blocks in which the pool
//!    mines only while its stamp would be more than G after the parent's).
//! 4. `limit` is 1,440 blocks from a settled chain.
//! 5. A pool's blocks are its share of the finding rate at the instant of each find (an expected value, not a draw); its hashes are its
//!    hashrate times the seconds it mined. A random run draws one Exp(1) a block from the chain's stream; who found a block shared by two
//!    miners is drawn from a SECOND stream, once for every block a pool mines beside others, so a candidate and `r0` on one seed draw the same
//!    sequence of winners. A strategy that mines more or fewer base-only blocks under one rule puts the two out of step by block HEIGHT.
//!    Where the two stamps differ the winner is drawn on exact solves too.
//! 6. "Back" is today's definition on the difficulty in force: expected block time under 2 T. For `r3_*` that difficulty is `W`; since
//!    G >= 2 T, an exact solve is under 2 T exactly when `W / hashrate` is.

use std::sync::OnceLock;

use crate::strategies::*;
use crate::{dr10_with, dr2_with, dr9_with, steady_state_mean_with, Chain, Constants, Dr10, Dr2, Rng, Solve, MINER_10MHS};

// ---------------------------------------------------------------- the rules

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// Today: the node's LWMA.
    R0,
    /// The same LWMA with the solve-time cap at this many targets (a lab-side copy of the arithmetic).
    Cap(u64),
    /// Six blocks over 72 targets of median time: a fifth off the parent's difficulty.
    Eda,
    /// Reads the candidate's own stamp: over G = this many targets after the parent, `W * G / g`.
    StampGap(u64),
    // ---- Story 19.2d (D-908). Parameters: seconds, parts per 1000, block targets.
    /// aserti3-2d in integers with this half-life tau in seconds: `D0 * 2^((T * dheight - dstamp) / tau)`. Reads past blocks only.
    Asert(u64),
    /// Today's LWMA with `next <= parent * r / 1000`.
    RiseCap(u64),
    /// Rule D with the gap measured from the MEDIAN of the parent's stamps, G = this many targets.
    MedianGap(u64),
    /// Rule D (the parent's stamp, G targets) on a `W` that is at most twice the parent's difficulty.
    StampGapCap2(u64),
    /// Rule E (the parent's stamp, G targets) on an LWMA whose solve times count at least T / 6.
    ClampedGap(u64),
    /// Rule D whose discount lasts one block: the block's WORK is the discounted figure, the difficulty window records `W`.
    OneBlockGap(u64),
    // ---- Story 19.2e (D-855). Both read past blocks only.
    /// ASERT (half-life in seconds) under a rise cap (parts per 1000): `min(asert, parent * r / 1000)`.
    AsertCap(u64, u64),
    /// The rise cap (parts per 1000) and a second bound: at most K times the target recorded [`CAPLAG_LOOKBACK`] blocks earlier.
    CapLag(u64, u64),
    // ---- Story 19.2f (D-856). Reads past blocks only.
    /// [`Rule::AsertCap`] on THE anchor of Story 19.2f: block 1 (its stamp and its recorded target, the floor; block 1's own target is the
    /// floor). A chain the lab settles keeps the synthetic anchor, the last settled block with its recorded target.
    AsertCapB1(u64, u64),
}

pub const RULES: [Rule; 6] = [Rule::R0, Rule::Cap(24), Rule::Cap(60), Rule::Eda, Rule::StampGap(6), Rule::StampGap(30)];

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Rule::R0 => "r0",
            Rule::Cap(24) => "r1_cap24",
            Rule::Cap(60) => "r1_cap60",
            Rule::Eda => "r2_eda",
            Rule::StampGap(6) => "r3_g6",
            Rule::StampGap(30) => "r3_g30",
            Rule::Asert(1_800) => "asert_30m",
            Rule::Asert(3_600) => "asert_1h",
            Rule::Asert(14_400) => "asert_4h",
            Rule::RiseCap(1_050) => "cap_105",
            Rule::RiseCap(1_020) => "cap_102",
            Rule::RiseCap(1_010) => "cap_1010",
            Rule::RiseCap(1_012) => "cap_1012",
            Rule::AsertCap(3_600, 1_010) => "asert_1h_cap_1010",
            Rule::AsertCap(14_400, 1_010) => "asert_4h_cap_1010",
            Rule::AsertCapB1(14_400, 1_010) => "asert_4h_cap_1010_b1",
            Rule::CapLag(1_010, 2) => "caplag_1010_k2",
            Rule::CapLag(1_010, 4) => "caplag_1010_k4",
            Rule::CapLag(1_010, 16) => "caplag_1010_k16",
            Rule::CapLag(1_010, 64) => "caplag_1010_k64",
            Rule::RiseCap(_) => "cap_other",
            Rule::MedianGap(12) => "dmed_12",
            Rule::MedianGap(20) => "dmed_20",
            Rule::StampGapCap2(6) => "d6_cap2",
            Rule::ClampedGap(30) => "e_clamp",
            Rule::OneBlockGap(6) => "d6_one",
            _ => "unnamed",
        }
    }

    /// G in block targets for a rule that reads the candidate block's own stamp; `None` for one that reads past blocks only.
    pub fn gap_targets(self) -> Option<u64> {
        match self {
            Rule::StampGap(g) | Rule::MedianGap(g) | Rule::StampGapCap2(g) | Rule::ClampedGap(g) | Rule::OneBlockGap(g) => Some(g),
            Rule::R0 | Rule::Cap(_) | Rule::Eda | Rule::Asert(_) | Rule::RiseCap(_) | Rule::AsertCap(..) | Rule::CapLag(..) | Rule::AsertCapB1(..) => None,
        }
    }
}

/// How far back [`Rule::CapLag`]'s second bound reads: the target recorded this many blocks before the block being made.
pub const CAPLAG_LOOKBACK: usize = 1_440;

/// D-855's capped step, one pure function for the lab and for the differential against the node's window: the LWMA's answer, at most
/// `parent * permille / 1000` (in `u128`, but always allowed to rise by one step), never under `floor`. `parent` is the target the
/// window RECORDED for the parent, not the adjusted one; the same-algorithm backoff modifier applies to the result, not before it.
pub fn capped_step(parent: u64, lwma: u64, permille: u64, floor: u64) -> u64 {
    let p = u128::from(parent);
    let bound = (p * u128::from(permille) / 1000).max(p + 1);
    u64::try_from(u128::from(lwma).min(bound)).expect("at most the lwma figure").max(floor)
}

pub const EDA_BLOCKS: usize = 6;
pub const EDA_TARGETS: u64 = 72;

pub fn with_rule(rule: Rule) -> Constants {
    let mut c = Constants::mainnet();
    c.rule = rule;
    c
}

/// A copy of `LinearWeightedMovingAverage::raw_difficulty` (`lwma_diff.rs`) with the solve-time cap as a parameter and the same-algorithm
/// backoff off (adjusted target == target, as on every AGC network). `stamps` / `diffs`: the window's entries, oldest first, at most N + 1.
/// Used for `r1_*` ONLY; `story_19_2b_the_copy_at_cap_6_equals_the_nodes_lwma` holds it to the node's.
pub fn lwma_copy(stamps: &[u64], diffs: &[u64], target_time: u64, cap_secs: u64) -> Option<u64> {
    lwma_copy_clamped(stamps, diffs, target_time, 1, cap_secs)
}

/// [`lwma_copy`] with a LOWER clamp on each counted solve time too (`e_clamp`; today's is 1 s, the node's own `previous + 1`).
pub fn lwma_copy_clamped(stamps: &[u64], diffs: &[u64], target_time: u64, floor_secs: u64, cap_secs: u64) -> Option<u64> {
    if stamps.len() <= 1 {
        return None;
    }
    let n = (stamps.len() - 1) as u128;
    let sum = diffs.iter().skip(1).fold(0u128, |a, d| a.saturating_add(u128::from(*d)));
    let ave = sum / n;
    let mut previous = stamps[0];
    let mut weighted: u128 = 0;
    for (i, stamp) in stamps.iter().skip(1).enumerate() {
        let this = if *stamp > previous { *stamp } else { previous.checked_add(1)? };
        let solve = u128::from(this - previous).max(u128::from(floor_secs)).min(u128::from(cap_secs));
        previous = this;
        weighted = weighted.saturating_add(solve.saturating_mul(i as u128 + 1));
    }
    let k = n.saturating_mul(n + 1).saturating_mul(u128::from(target_time)) / 2;
    let target = u64::try_from(ave.saturating_mul(k).checked_div(weighted)?).unwrap_or(u64::MAX);
    (target >= 1).then_some(target)
}

/// `r3`: `D = W` if `g <= G`, else `max(floor, floor(W * G / g))`.
pub fn stamp_discount(w: u64, big_g: u64, g: u64, floor: u64) -> u64 {
    if g <= big_g {
        w
    } else {
        u64::try_from(u128::from(w) * u128::from(big_g) / u128::from(g)).expect("below w").max(floor)
    }
}

// ---------------------------------------------------------------- who mines, and what he stamps

/// The stamp a miner asks for; the validator's two limits are applied to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Want {
    True,
    Limit,
    MedianPlusOne,
    Fixed(u64),
    /// The true time, but the limit once the solve has lasted more than this many seconds.
    LimitAfter(f64),
}

impl Want {
    pub fn value(self, second: u64, limit: u64, elapsed: f64) -> u64 {
        match self {
            Want::True => second,
            Want::Limit => limit,
            Want::MedianPlusOne => 0,
            Want::Fixed(s) => s,
            Want::LimitAfter(cut) => {
                if elapsed > cut {
                    limit
                } else {
                    second
                }
            }
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Miner {
    /// Share of the total hashrate.
    pub frac: f64,
    pub want: Want,
    /// Mines only while his stamp would be more than this many seconds after the parent's.
    pub joins_after_gap: Option<u64>,
}

impl Miner {
    pub const NONE: Miner = Miner { frac: 0.0, want: Want::True, joins_after_gap: None };

    pub fn all(want: Want) -> Miner {
        Miner { frac: 1.0, want, joins_after_gap: None }
    }
}

/// One solve: for each miner the difficulty and stamp his block would carry, his share of the finding rate, and the seconds he mined.
#[derive(Debug, Clone, Copy)]
pub struct Found {
    pub dt: f64,
    pub d: [u64; 2],
    pub stamp: [u64; 2],
    pub share: [f64; 2],
    pub active_secs: [f64; 2],
}

// ---------------------------------------------------------------- the attacks

pub const SEEDS: [u64; 5] = [11, 1, 2, 3, 42];
/// Exact solves, then random solves on each seed.
pub const MODES: [(Solve, u64); 6] = [(Solve::Exact, 1), (Solve::Random, 11), (Solve::Random, 1), (Solve::Random, 2), (Solve::Random, 3), (Solve::Random, 42)];
pub const LIMIT_SHARES_PPT: [u32; 3] = [100, 330, 1000];
pub const LIMIT_RUN_BLOCKS: usize = 1_440;
/// Threshold 2: at most this multiple of `r0`'s blocks per hash (D-833's 2 %).
pub const PER_HASH_BAR: f64 = 1.02;
/// Question 1's line, S1's own.
pub const RESUME_WITHIN_SECS: f64 = 86_400.0;
pub const HELP_CELLS: [(u32, usize); 4] = [(1_000, 90), (1_000, 180), (10_000, 90), (10_000, 180)];

/// Threshold 1's allowance: FTL / T blocks.
pub fn allowance() -> f64 {
    let c = Constants::mainnet();
    (c.future_time_limit / c.target_time) as f64
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Attack {
    Hop { drop: u32, phase: usize },
    HopFalse { drop: u32, phase: usize, mirror: bool },
    Limit { ppt: u32 },
    /// `r1_*`: back when the difficulty has fallen to 1 / `den` of its value at departure.
    TriggerFall { drop: u32, phase: usize, den: u64 },
    TriggerEda { drop: u32, phase: usize },
    /// `r3_*`: mines only once the discount (G = `targets` x T) is active.
    TriggerGap { drop: u32, phase: usize, targets: u64 },
    // ---- extra rows (T4): strategies the spec's list lacks. Reported; they move no threshold.
    /// `r2_eda`: leaves, and mines exactly while the condition holds.
    ExtraEdaMineWhileHeld { drop: u32, phase: usize },
    /// `r3_*`: waits for a gap of `wait` x T (a deeper discount than G) and stamps `want`.
    ExtraGap { drop: u32, phase: usize, wait_targets: u64, limit_stamp: bool },
    /// Any rule: a share that stamps the limit only when its parent is not already stamped ahead of the clock, and the true time otherwise.
    ExtraStampAhead { ppt: u32 },
    /// `r1_*`: the trigger watching the capped difficulty in force instead of `W`.
    ExtraFallInForce { drop: u32, phase: usize, den: u64 },
    /// A share that stamps median + 1 and the limit on alternate blocks it finds (a back-dated parent, then a far child).
    ExtraPair { ppt: u32 },
    /// A share that stamps median + 1 until the median lags the clock by more than 80 T, then the true time until it has caught up
    /// (forging `r2_eda`'s condition).
    ExtraForge { ppt: u32 },
    /// A pool that mines a block only while the next difficulty is at most twice what the others alone stand for.
    ExtraSwitcher { drop: u32 },
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Tally {
    pub blocks: usize,
    pub elapsed: f64,
    pub pool_blocks: f64,
    pub pool_hashes: f64,
    pub refused_stamps: usize,
    /// The largest surplus over schedule inside any window of at most `TRIGGER_WINDOW_SECS` (Story 19.2d).
    pub peak_window_surplus: f64,
}

impl Tally {
    pub fn over_schedule(&self) -> f64 {
        self.blocks as f64 - self.elapsed / Constants::mainnet().target_time as f64
    }

    pub fn per_hash(&self) -> Option<f64> {
        (self.pool_hashes > 0.0).then(|| self.pool_blocks / self.pool_hashes)
    }
}

/// The largest `(blocks found after instant i, up to block j) - (t_j - t_i) / T` over every i before j with `t_j - t_i <= window`, 0 at least.
/// `times`: when each block was found, in order; `start`: the run's first instant.
pub fn peak_surplus(start: f64, times: impl Iterator<Item = f64>, target: f64, window: f64) -> f64 {
    // a sliding-window minimum of S_k = k - t_k / T
    let mut low: std::collections::VecDeque<(f64, f64)> = std::collections::VecDeque::from([(start, 0.0)]);
    let mut best = 0.0f64;
    for (k, t) in times.enumerate() {
        let s = (k + 1) as f64 - (t - start) / target;
        while low.front().is_some_and(|f| t - f.0 > window) {
            low.pop_front();
        }
        if let Some(f) = low.front() {
            best = best.max(s - f.1);
        }
        while low.back().is_some_and(|b| b.1 >= s) {
            low.pop_back();
        }
        low.push_back((t, s));
    }
    best
}

pub(crate) struct Play {
    pub(crate) ch: Chain,
    solve: Solve,
    pub(crate) base: f64,
    pub(crate) t0: f64,
    n0: usize,
    pool_blocks: f64,
    pool_hashes: f64,
    winners: Rng,
}

impl Play {
    pub(crate) fn new(c: Constants, solve: Solve, seed: u64) -> Self {
        let ch = settled(c, LAUNCH_HASHRATE, seed);
        let t0 = ch.clock;
        Self { ch, solve, base: LAUNCH_HASHRATE, t0, n0: 0, pool_blocks: 0.0, pool_hashes: 0.0, winners: Rng(seed ^ 0x5749_4E4E_4552) }
    }

    /// One block of `total` H/s: the pool (`pool`) and everyone else, stamping the true time. Returns whether the pool's block was written.
    pub(crate) fn block(&mut self, total: f64, pool: Miner) -> bool {
        let rest = Miner { frac: 1.0 - pool.frac, want: Want::True, joins_after_gap: None };
        let f = self.ch.find(total, [pool, rest], self.solve);
        // one draw for every shared block, whether or not it changes the block written, so rules stay in step
        let draw = self.winners.unit();
        let i = if rest.frac <= 0.0 { 0 } else { usize::from(draw >= f.share[0]) };
        self.pool_blocks += f.share[0];
        self.pool_hashes += total * pool.frac * f.active_secs[0];
        self.ch.publish(f.d[i], f.stamp[i]);
        i == 0
    }

    /// A pool of `(drop - 1)` x the base mining beside the base.
    pub(crate) fn pool_block(&mut self, drop: u32, want: Want, joins_after_gap: Option<u64>) {
        let frac = (drop - 1) as f64 / drop as f64;
        self.block(self.base * drop as f64, Miner { frac, want, joins_after_gap });
    }

    pub(crate) fn base_block(&mut self) {
        let f = self.ch.find(self.base, [Miner::all(Want::True), Miner::NONE], self.solve);
        self.ch.publish(f.d[0], f.stamp[0]);
    }

    pub(crate) fn slow(&self) -> bool {
        self.ch.next_difficulty() as f64 / self.base >= 2.0 * self.ch.c.target_time as f64
    }

    fn tally(&self) -> Tally {
        Tally {
            blocks: self.ch.blocks.len() - self.n0,
            elapsed: self.ch.clock - self.t0,
            pool_blocks: self.pool_blocks,
            pool_hashes: self.pool_hashes,
            refused_stamps: self.ch.refused_stamps,
            peak_window_surplus: peak_surplus(self.t0, self.ch.blocks[self.n0..].iter().map(|b| b.real_time), self.ch.c.target_time as f64, crate::pass_lines::TRIGGER_WINDOW_SECS),
        }
    }
}

/// Runs one attack under `c.rule`. Returns the tally at each end it is judged at.
pub fn run_attack(c: Constants, attack: Attack, solve: Solve, seed: u64) -> Vec<(&'static str, Tally)> {
    let mut p = Play::new(c, solve, seed);
    let t = c.target_time;
    match attack {
        Attack::Hop { drop, phase } | Attack::HopFalse { drop, phase, .. } => {
            let want = |i: usize| match attack {
                Attack::HopFalse { mirror, .. } => {
                    if (i + c.median_count >= phase) != mirror {
                        Want::Limit
                    } else {
                        Want::MedianPlusOne
                    }
                }
                _ => Want::True,
            };
            for _ in 0..HOP_CYCLES {
                for i in 0..phase {
                    p.pool_block(drop, want(i), None);
                }
                for _ in 0..phase {
                    p.base_block();
                }
            }
            let cycles = p.tally();
            for i in 0..phase {
                p.pool_block(drop, want(i), None);
            }
            let mut n = 0usize;
            while p.slow() {
                p.base_block();
                n += 1;
                assert!(n < 400_000, "the chain never came back");
            }
            vec![("five cycles", cycles), ("whole run", p.tally())]
        }
        Attack::Limit { ppt } => {
            let frac = ppt as f64 / 1000.0;
            for _ in 0..LIMIT_RUN_BLOCKS {
                p.block(p.base, Miner { frac, want: Want::Limit, joins_after_gap: None });
            }
            vec![("run", p.tally())]
        }
        Attack::ExtraPair { ppt } => {
            let frac = ppt as f64 / 1000.0;
            let mut limit_next = false;
            for _ in 0..LIMIT_RUN_BLOCKS {
                let want = if limit_next { Want::Limit } else { Want::MedianPlusOne };
                // he turns over on each block that is his
                if p.block(p.base, Miner { frac, want, joins_after_gap: None }) {
                    limit_next = !limit_next;
                }
            }
            vec![("run", p.tally())]
        }
        Attack::ExtraForge { ppt } => {
            let frac = ppt as f64 / 1000.0;
            let mut lagging = true;
            for _ in 0..LIMIT_RUN_BLOCKS {
                let lag = (p.ch.clock.floor() as u64).saturating_sub(p.ch.median());
                if lag > 80 * t {
                    lagging = false;
                } else if lag < 6 * t {
                    lagging = true;
                }
                let want = if lagging { Want::MedianPlusOne } else { Want::True };
                p.block(p.base, Miner { frac, want, joins_after_gap: None });
            }
            vec![("run", p.tally())]
        }
        Attack::ExtraSwitcher { drop } => {
            let cheap = 2 * (p.base as u64) * t;
            for _ in 0..LIMIT_RUN_BLOCKS {
                if p.ch.next_difficulty() <= cheap {
                    p.pool_block(drop, Want::True, None);
                } else {
                    p.base_block();
                }
            }
            vec![("run", p.tally())]
        }
        Attack::ExtraStampAhead { ppt } => {
            // never builds an offset on an offset: the limit only when the parent's stamp is not ahead of the clock
            let frac = ppt as f64 / 1000.0;
            for _ in 0..LIMIT_RUN_BLOCKS {
                let ahead = p.ch.last_stamp() > p.ch.clock.floor() as u64;
                let want = if ahead { Want::True } else { Want::Limit };
                p.block(p.base, Miner { frac, want, joins_after_gap: None });
            }
            vec![("run", p.tally())]
        }
        Attack::TriggerFall { drop, phase, den } | Attack::ExtraFallInForce { drop, phase, den } => {
            let in_force = matches!(attack, Attack::ExtraFallInForce { .. });
            let watched = |p: &Play| if in_force { p.ch.next_difficulty() } else { p.ch.node_difficulty() };
            for _ in 0..phase {
                p.pool_block(drop, Want::True, None);
            }
            for _ in 0..HOP_CYCLES {
                let at_departure = watched(&p);
                let mut n = 0usize;
                while watched(&p) > at_departure / den && n < 10 * c.window {
                    p.base_block();
                    n += 1;
                }
                for _ in 0..phase {
                    p.pool_block(drop, Want::True, None);
                }
            }
            vec![("run", p.tally())]
        }
        Attack::TriggerEda { drop, phase } => {
            for _ in 0..phase {
                p.pool_block(drop, Want::True, None);
            }
            for _ in 0..HOP_CYCLES {
                let mut held = false;
                let mut n = 0usize;
                loop {
                    let holds = p.ch.eda_condition();
                    if (held && !holds) || (!held && !holds && n >= phase) {
                        break;
                    }
                    held |= holds;
                    p.base_block();
                    n += 1;
                    assert!(n < 400_000, "the condition never stopped holding");
                }
                for _ in 0..phase {
                    p.pool_block(drop, Want::True, None);
                }
            }
            vec![("run", p.tally())]
        }
        Attack::ExtraEdaMineWhileHeld { drop, phase } => {
            for _ in 0..phase {
                p.pool_block(drop, Want::True, None);
            }
            for _ in 0..HOP_CYCLES {
                let mut n = 0usize;
                while !p.ch.eda_condition() && n < phase {
                    p.base_block();
                    n += 1;
                }
                let mut m = 0usize;
                while p.ch.eda_condition() {
                    p.pool_block(drop, Want::True, None);
                    m += 1;
                    assert!(m < 400_000, "the condition never stopped holding");
                }
            }
            vec![("run", p.tally())]
        }
        Attack::TriggerGap { drop, phase, targets } => {
            for _ in 0..HOP_CYCLES {
                for _ in 0..phase {
                    p.pool_block(drop, Want::True, None);
                }
                for _ in 0..phase {
                    p.pool_block(drop, Want::True, Some(targets * t));
                }
            }
            vec![("run", p.tally())]
        }
        Attack::ExtraGap { drop, phase, wait_targets, limit_stamp } => {
            let want = if limit_stamp { Want::Limit } else { Want::True };
            for _ in 0..HOP_CYCLES {
                for _ in 0..phase {
                    p.pool_block(drop, Want::True, None);
                }
                for _ in 0..phase {
                    p.pool_block(drop, want, Some(wait_targets * t));
                }
            }
            vec![("run", p.tally())]
        }
    }
}

fn cells() -> impl Iterator<Item = (u32, usize)> {
    HOP_DROPS.into_iter().flat_map(|d| HOP_PHASES.into_iter().map(move |p| (d, p)))
}

/// The spec's strategies for one rule, every cell. `r0` has no discount of its own to trigger.
pub fn attacks_for(rule: Rule) -> Vec<(&'static str, Attack)> {
    let mut v = vec![];
    for (drop, phase) in cells() {
        v.push(("hop", Attack::Hop { drop, phase }));
    }
    for mirror in [false, true] {
        for (drop, phase) in cells() {
            v.push((if mirror { "hop_false mirror" } else { "hop_false" }, Attack::HopFalse { drop, phase, mirror }));
        }
    }
    for (drop, phase) in cells() {
        match rule {
            Rule::R0 => {}
            Rule::Cap(_) => {
                v.push(("trigger (to a tenth)", Attack::TriggerFall { drop, phase, den: 10 }));
                v.push(("trigger (to a half)", Attack::TriggerFall { drop, phase, den: 2 }));
            }
            Rule::Eda => v.push(("trigger", Attack::TriggerEda { drop, phase })),
            Rule::StampGap(targets) => v.push(("trigger", Attack::TriggerGap { drop, phase, targets })),
            // Story 19.2d's rules have their own set: `pass_lines::trigger_attacks`
            _ => {}
        }
    }
    for ppt in LIMIT_SHARES_PPT {
        v.push(("limit", Attack::Limit { ppt }));
    }
    v
}

/// T4's extra rows for one rule. Reported; no threshold moves.
pub fn extra_attacks_for(rule: Rule) -> Vec<(&'static str, Attack)> {
    let mut v = vec![];
    for (drop, phase) in cells() {
        match rule {
            Rule::Cap(_) => {
                v.push(("extra: trigger on the capped difficulty (tenth)", Attack::ExtraFallInForce { drop, phase, den: 10 }));
                v.push(("extra: trigger on the capped difficulty (half)", Attack::ExtraFallInForce { drop, phase, den: 2 }));
            }
            Rule::Eda => v.push(("extra: mines while the condition holds", Attack::ExtraEdaMineWhileHeld { drop, phase })),
            Rule::StampGap(g) => {
                v.push(("extra: waits for 2 G", Attack::ExtraGap { drop, phase, wait_targets: 2 * g, limit_stamp: false }));
                v.push(("extra: waits for 10 G", Attack::ExtraGap { drop, phase, wait_targets: 10 * g, limit_stamp: false }));
                v.push(("extra: joins at G with limit stamps", Attack::ExtraGap { drop, phase, wait_targets: g, limit_stamp: true }));
            }
            _ => {}
        }
    }
    for ppt in [100, 330] {
        v.push(("extra: limit stamp only on a true-stamped parent", Attack::ExtraStampAhead { ppt }));
        v.push(("extra: median + 1 then the limit, alternately", Attack::ExtraPair { ppt }));
        v.push(("extra: forges a lagging median", Attack::ExtraForge { ppt }));
    }
    for drop in HOP_DROPS {
        v.push(("extra: mines only while cheap", Attack::ExtraSwitcher { drop }));
    }
    v
}

/// One run of one attack set beside `r0`'s on the same seed.
#[derive(Debug, Clone)]
pub struct Judged {
    pub strategy: &'static str,
    pub attack: Attack,
    pub solve: Solve,
    pub seed: u64,
    pub end: &'static str,
    pub got: Tally,
    pub control: Tally,
}

impl Judged {
    /// Blocks over schedule beyond what threshold 1 allows (positive = broken).
    pub fn over_excess(&self) -> f64 {
        self.got.over_schedule() - (self.control.over_schedule().max(0.0) + allowance())
    }

    /// Blocks per hash against `r0`'s. A pool that never mined has no figure; one that mined only under the candidate counts as unbounded.
    pub fn per_hash_ratio(&self) -> Option<f64> {
        match (self.got.per_hash(), self.control.per_hash()) {
            (Some(a), Some(b)) if b > 0.0 => Some(a / b),
            (None, _) => None,
            _ => Some(f64::INFINITY),
        }
    }

    /// A run whose clock passed 2^53 s: an `f64` second no longer resolves one second there, so the SIZE of its figures means nothing.
    pub fn clock_is_coarse(&self) -> bool {
        self.got.elapsed.max(self.control.elapsed) >= (1u64 << 53) as f64
    }

    pub fn breaks_schedule(&self) -> bool {
        self.over_excess() > 1e-6
    }

    pub fn breaks_per_hash(&self) -> bool {
        self.per_hash_ratio().is_some_and(|r| r > PER_HASH_BAR)
    }

    pub fn passes(&self) -> bool {
        !self.breaks_schedule() && !self.breaks_per_hash()
    }

    pub fn describe(&self) -> String {
        format!(
            "{} {:?} {:?} seed {} ({}): over schedule {:+.1} (r0 {:+.1}), blocks per hash x{:.4} of r0, refused {}",
            self.strategy,
            self.attack,
            self.solve,
            self.seed,
            self.end,
            self.got.over_schedule(),
            self.control.over_schedule(),
            self.per_hash_ratio().unwrap_or(f64::NAN),
            self.got.refused_stamps
        )
    }
}

pub fn judge(rule: Rule, attacks: &[(&'static str, Attack)]) -> Vec<Judged> {
    par(attacks.to_vec(), |(strategy, attack)| {
        let mut out = vec![];
        for (solve, seed) in MODES {
            let got = run_attack(with_rule(rule), attack, solve, seed);
            let control = run_attack(with_rule(Rule::R0), attack, solve, seed);
            for ((end, g), (_, c)) in got.into_iter().zip(control) {
                out.push(Judged { strategy, attack, solve, seed, end, got: g, control: c });
            }
        }
        out
    })
    .concat()
}

/// One strategy's rows, summed up for a table.
#[derive(Debug, Clone)]
pub struct Summary {
    pub strategy: &'static str,
    pub runs: usize,
    pub broken: usize,
    pub broken_schedule: usize,
    pub broken_per_hash: usize,
    /// Of `broken`, those on exact solves (no solve-time luck; where two stamps differ the winner is still drawn).
    pub broken_exact: usize,
    pub worst_over_excess: f64,
    pub worst_ratio: f64,
    pub worst_over: f64,
    /// The other end of the two ranges, over the same runs.
    pub best_over_excess: f64,
    pub best_ratio: f64,
    pub refused_stamps: usize,
}

pub fn summarize(rows: &[Judged]) -> Vec<Summary> {
    let mut out: Vec<Summary> = vec![];
    for r in rows {
        let at = out.iter().position(|s| s.strategy == r.strategy).unwrap_or_else(|| {
            out.push(Summary {
                strategy: r.strategy,
                runs: 0,
                broken: 0,
                broken_schedule: 0,
                broken_per_hash: 0,
                broken_exact: 0,
                worst_over_excess: f64::NEG_INFINITY,
                worst_ratio: 0.0,
                worst_over: f64::NEG_INFINITY,
                best_over_excess: f64::INFINITY,
                best_ratio: f64::INFINITY,
                refused_stamps: 0,
            });
            out.len() - 1
        });
        let s = &mut out[at];
        s.runs += 1;
        s.broken += usize::from(!r.passes());
        s.broken_schedule += usize::from(r.breaks_schedule());
        s.broken_per_hash += usize::from(r.breaks_per_hash());
        s.broken_exact += usize::from(!r.passes() && r.solve == Solve::Exact);
        s.worst_over_excess = s.worst_over_excess.max(r.over_excess());
        s.worst_ratio = s.worst_ratio.max(r.per_hash_ratio().unwrap_or(0.0));
        s.worst_over = s.worst_over.max(r.got.over_schedule());
        s.best_over_excess = s.best_over_excess.min(r.over_excess());
        s.best_ratio = s.best_ratio.min(r.per_hash_ratio().unwrap_or(f64::INFINITY));
        // `hop` runs have two cumulative ends: count the run once, at its last
        if r.end != "five cycles" {
            s.refused_stamps += r.got.refused_stamps;
        }
    }
    out
}

// ---------------------------------------------------------------- extra row: what a median-plus-one phase leaves behind

/// A pool joins for `phase` blocks, stamps median + 1 on each (always valid), and leaves. An EXTRA row: it moves no threshold.
#[derive(Debug, Clone)]
pub struct LeftBehind {
    /// Real hours the pool spent on its phase.
    pub pool_hours: f64,
    /// The next difficulty at departure over the difficulty that ALL the hashrate present during the phase stands for (the pool's
    /// `drop - 1` parts and the others' one).
    pub difficulty_over_equilibrium: f64,
    /// The first block the others then find (exact solve, true stamp), in hours.
    pub first_block_hours: f64,
}

/// The pool is `drop - 1` times everyone else (`drop` = 100: 99 % of all hashrate). Solves are exact, but the two stamps differ, so who
/// wins each block is drawn on `seed`.
pub const MEDIAN_CELLS: [(u32, usize); 6] = [(10, 30), (10, 90), (100, 30), (100, 60), (100, 90), (1_000, 60)];

pub fn median_stamp_departure(rule: Rule, drop: u32, phase: usize, seed: u64) -> LeftBehind {
    let mut p = Play::new(with_rule(rule), Solve::Exact, seed);
    for _ in 0..phase {
        p.pool_block(drop, Want::MedianPlusOne, None);
    }
    let left = p.ch.clock;
    let equilibrium = p.base * drop as f64 * p.ch.c.target_time as f64;
    let over = p.ch.next_difficulty() as f64 / equilibrium;
    p.base_block();
    LeftBehind { pool_hours: (left - p.t0) / 3600.0, difficulty_over_equilibrium: over, first_block_hours: (p.ch.clock - left) / 3600.0 }
}

// ---------------------------------------------------------------- does it help (question 1)

/// One cell of question 1 over every mode: `MODES` order (exact first).
pub fn help_cell(rule: Rule, drop: u32, phase: usize) -> Vec<Hop> {
    MODES.iter().map(|&(solve, seed)| hop_with(with_rule(rule), drop, phase, solve, seed)).collect()
}

// ---------------------------------------------------------------- not worse than today

pub const L1_GAPS: [u64; 4] = [0, 3_600, 86_400, 63 * 86_400];
pub const L2_SHARES_PPT: [u32; 4] = [10, 100, 150, 200];
pub const S3_MULTIPLES: [u32; 3] = [1, 10, 100];
pub const L4_BLOCKS: usize = 30_000;

/// Every figure of L1 to L4 and S2 to S8 under one rule.
pub struct Earlier {
    pub l1: Vec<Dr2>,
    pub l2: Vec<f64>,
    /// The 10 % row on each seed of [`SEEDS`] (D-833 re-derived).
    pub l2_ten_seeds: Vec<f64>,
    pub l3: Vec<Dr10>,
    pub l4: f64,
    pub s2: Vec<Recovery>,
    /// [`STALLS_SECS`] x [`S3_MULTIPLES`].
    pub s3: Vec<CatchUp>,
    pub s4: Vec<Ramp>,
    pub s5: Vec<Launch>,
    /// [`SWEEP_SHARES_PPT`] x [`SEEDS`].
    pub s6: Vec<Vec<Lying>>,
    /// [`SWEEP_SHARES_PPT`] x [`SEEDS`].
    pub s7: Vec<Vec<f64>>,
    pub s8: Vec<Vec<Lying>>,
}

fn par<T: Send, I: Send>(items: Vec<I>, f: impl Fn(I) -> T + Sync) -> Vec<T> {
    std::thread::scope(|s| {
        let f = &f;
        items.into_iter().map(|i| s.spawn(move || f(i))).collect::<Vec<_>>().into_iter().map(|h| h.join().expect("a run panicked")).collect()
    })
}

pub fn measure_earlier(rule: Rule) -> Earlier {
    let c = with_rule(rule);
    let mut sweep = c;
    sweep.future_time_limit = SWEEP_LIMIT_SECS;
    let n = STAMP_RUN_BLOCKS;
    Earlier {
        l1: par(L1_GAPS.to_vec(), |g| dr2_with(c, g, MINER_10MHS)),
        l2: par(L2_SHARES_PPT.to_vec(), |p| dr9_with(c, p, n, 11)),
        l2_ten_seeds: par(SEEDS.to_vec(), |s| dr9_with(c, 100, n, s)),
        l3: [100.0, 1000.0].into_iter().map(|f| dr10_with(c, f)).collect(),
        l4: steady_state_mean_with(c, L4_BLOCKS, 7),
        s2: STALLS_SECS.into_iter().map(|s| stall_recovery_with(c, s)).collect(),
        s3: STALLS_SECS.into_iter().flat_map(|s| S3_MULTIPLES.into_iter().map(move |k| stall_backdate_with(c, s, k))).collect(),
        s4: RAMPS.into_iter().map(|f| ramp_with(c, f)).collect(),
        s5: LAUNCH_SWEEP.into_iter().map(|h| launch_with(c, h)).collect(),
        s6: par(SWEEP_SHARES_PPT.to_vec(), |p| par(SEEDS.to_vec(), |s| alternating_with(c, p, n, s))),
        s7: par(SWEEP_SHARES_PPT.to_vec(), |p| par(SEEDS.to_vec(), |s| dr9_with(sweep, p, n, s))),
        s8: par(SWEEP_SHARES_PPT.to_vec(), |p| par(SEEDS.to_vec(), |s| selective(sweep, p, 2.0 * sweep.target_time as f64, n, s))),
    }
}

/// `r0`'s figures, measured once.
pub fn today() -> &'static Earlier {
    static TODAY: OnceLock<Earlier> = OnceLock::new();
    TODAY.get_or_init(|| measure_earlier(Rule::R0))
}

/// The lines of "not worse than today" that `got` breaks, each with its figure. Empty = none got worse.
pub fn worse_than_today(got: &Earlier, r0: &Earlier) -> Vec<String> {
    let c = Constants::mainnet();
    let t = c.target_time as f64;
    let mut v = vec![];
    let mut check = |ok: bool, what: String| {
        if !ok {
            v.push(what);
        }
    };
    for (g, (a, b)) in L1_GAPS.iter().zip(got.l1.iter().zip(&r0.l1)) {
        check(a.blocks_first_hour <= b.blocks_first_hour + 4, format!("L1 gap {g} s: {} blocks in the first hour (r0 {})", a.blocks_first_hour, b.blocks_first_hour));
        check(a.blocks_total <= b.blocks_total + 4, format!("L1 gap {g} s: {} blocks to catch up (r0 {})", a.blocks_total, b.blocks_total));
    }
    for (p, (a, b)) in L2_SHARES_PPT.iter().zip(got.l2.iter().zip(&r0.l2)) {
        if *p == 100 {
            check(*a <= t * 1.02, format!("L2 10 %: {a:.2} s (line 61.20)"));
        } else {
            check(*a <= b + 0.05, format!("L2 {p} ppt: {a:.2} s (r0 {b:.2})"));
        }
    }
    for (a, b) in got.l3.iter().zip(&r0.l3) {
        let f = a.drop_factor;
        check(a.first_block_min <= b.first_block_min + 1e-6, format!("L3 {f}x: first block {:.1} min (r0 {:.1})", a.first_block_min, b.first_block_min));
        check(a.ten_blocks_h <= b.ten_blocks_h + 1e-6, format!("L3 {f}x: ten blocks {:.2} h (r0 {:.2})", a.ten_blocks_h, b.ten_blocks_h));
        check(a.hours_to_under_2_min <= b.hours_to_under_2_min + 1e-6, format!("L3 {f}x: back after {:.1} h (r0 {:.1})", a.hours_to_under_2_min, b.hours_to_under_2_min));
    }
    check((got.l4 - t).abs() / t < 0.03, format!("L4: {:.2} s", got.l4));
    let s2_bound = 2.0 * (c.solve_time_cap as f64 / t - 1.0) / (c.window as f64 + 1.0);
    for a in &got.s2 {
        check((a.mean_block_secs - t).abs() / t <= s2_bound, format!("S2 stall {} s: mean {:.2} s", a.stall_secs, a.mean_block_secs));
    }
    for (a, b) in got.s3.iter().zip(&r0.s3) {
        check(
            a.gain_over_true() <= b.gain_over_true() + 4,
            format!("S3 stall {} s, {}x: back-dating gains {} (r0 {})", a.stall_secs, a.miner_multiple, a.gain_over_true(), b.gain_over_true()),
        );
    }
    for (a, b) in got.s4.iter().zip(&r0.s4) {
        check(a.blocks_to_catch_up <= c.window, format!("S4 {}x: {} blocks to catch up", a.factor, a.blocks_to_catch_up));
        check(a.extra_blocks <= b.extra_blocks + 4.0, format!("S4 {}x: {:.0} blocks over schedule (r0 {:.0})", a.factor, a.extra_blocks, b.extra_blocks));
    }
    for (a, b) in got.s5.iter().zip(&r0.s5) {
        check(a.longest_block_secs <= b.longest_block_secs + 1e-6, format!("S5 {} H/s: longest block {:.1} s (r0 {:.1})", a.hashrate, a.longest_block_secs, b.longest_block_secs));
        check(
            a.over_schedule_first_hour <= b.over_schedule_first_hour + 1e-6,
            format!("S5 {} H/s: first hour {:+.0} (r0 {:+.0})", a.hashrate, a.over_schedule_first_hour, b.over_schedule_first_hour),
        );
    }
    // S6 to S8: at most r0 + 0.05 s, and no row that passes under r0 may fail
    let mut stamp_row = |what: String, a: f64, b: f64| {
        let passes = |m: f64| (m - t).abs() / t <= 0.02;
        check(a <= b + 0.05 && (!passes(b) || passes(a)), format!("{what}: {a:.2} s (r0 {b:.2})"));
    };
    for (i, p) in SWEEP_SHARES_PPT.iter().enumerate() {
        for (j, seed) in SEEDS.iter().enumerate() {
            stamp_row(format!("S6 {p} ppt seed {seed}"), got.s6[i][j].mean_block_secs, r0.s6[i][j].mean_block_secs);
            stamp_row(format!("S7 {p} ppt seed {seed}"), got.s7[i][j], r0.s7[i][j]);
            stamp_row(format!("S8 {p} ppt seed {seed}"), got.s8[i][j].mean_block_secs, r0.s8[i][j].mean_block_secs);
        }
    }
    v
}
