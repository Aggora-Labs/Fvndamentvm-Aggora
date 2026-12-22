//! Story 19.2e (D-855, DW-1916): what D-855 says is owed on the rise cap before the freeze. The MEASUREMENTS; the lines they are judged by
//! are in `pass_lines_2e.rs`. `[CANDIDATE]` `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! One chain, step-function hashrate, an assumed 100 kH/s base (DW-515). Every rule here reads the node's own `LinearWeightedMovingAverage`
//! (`Chain::node_difficulty`), not the lab's `lwma_copy`; ASERT is `round2::asert_difficulty` (difficulty form). The published ASERT
//! TARGET form is here too, for L11 alone.

use primitive_types::U256;

use crate::candidates::{run_attack, with_rule, Attack, Miner, Play, Rule, Tally, Want, MODES, SEEDS};
use crate::pass_lines::{dr2_passes, trigger_attacks};
use crate::pass_lines_2e::*;
use crate::round2::{dw_run, DwRun};
use crate::strategies::*;
use crate::{dr2_with, dr9_with, reward_agc_per_block, Chain, Constants, Dr2, Solve, Stamp, GENESIS_STAMP, MINER_10MHS};

fn par<T: Send, I: Send>(items: Vec<I>, f: impl Fn(I) -> T + Sync) -> Vec<T> {
    // at most this many at once, so a long list does not hold every chain in memory together
    let width = std::thread::available_parallelism().map_or(4, |n| n.get());
    let n = items.len();
    let queue = std::sync::Mutex::new(items.into_iter().enumerate());
    let done = std::sync::Mutex::new((0..n).map(|_| None).collect::<Vec<Option<T>>>());
    std::thread::scope(|s| {
        for _ in 0..width.min(n.max(1)) {
            s.spawn(|| loop {
                let next = queue.lock().expect("queue").next();
                let Some((i, item)) = next else { break };
                let out = f(item);
                done.lock().expect("results")[i] = Some(out);
            });
        }
    });
    done.into_inner().expect("results").into_iter().map(|r| r.expect("every item ran")).collect()
}

// ---------------------------------------------------------------- L11: aserti3-2d as published, on a 256-bit TARGET

/// The specification's `bits_to_target`: the compact (nBits) form to the integer.
pub fn asert_bits_to_target(bits: u32) -> U256 {
    let (size, word) = (bits >> 24, U256::from(bits & 0x00ff_ffff));
    if size <= 3 {
        word >> (8 * (3 - size))
    } else {
        word << (8 * (size - 3))
    }
}

/// The specification's `target_to_bits`.
pub fn asert_target_to_bits(target: U256) -> u32 {
    let mut size = target.bits().div_ceil(8);
    let mut compact = if size <= 3 { target.low_u64() << (8 * (3 - size)) } else { (target >> (8 * (size - 3))).low_u64() };
    if compact & 0x0080_0000 != 0 {
        compact >>= 8;
        size += 1;
    }
    u32::try_from(compact).expect("23 bits") | (u32::try_from(size).expect("a byte") << 24)
}

/// The published aserti3-2d on the integer target: `anchor * 2^((time_delta - ideal * (height_delta + 1)) / halflife)`, truncating
/// division, arithmetic shift, the cubic, 1 if it reaches 0 and `max_target` if it passes it. `max_target` must be under 2^239, so that a
/// left shift out of 256 bits is certainly over it.
pub fn asert_target(anchor: U256, time_delta: i128, height_delta: i128, ideal: u64, halflife: u64, max_target: U256) -> U256 {
    assert!(!anchor.is_zero() && max_target.bits() <= 239 && anchor <= max_target, "outside the algorithm's precondition");
    let exponent = (time_delta - i128::from(ideal) * (height_delta + 1)) * 65_536 / i128::from(halflife);
    let shifts = exponent >> 16;
    let x = (exponent - (shifts << 16)) as u128;
    let factor = 65_536u128 + ((195_766_423_245_049 * x + 971_821_376 * x * x + 5_127 * x * x * x + (1u128 << 47)) >> 48);
    let v = anchor * U256::from(factor);
    let shifted = if shifts >= 0 {
        if shifts >= i128::from(v.leading_zeros()) {
            return max_target;
        }
        v << (shifts as u32)
    } else {
        v >> ((-shifts).min(255) as u32)
    };
    let next = shifted >> 16u32;
    if next.is_zero() {
        U256::one()
    } else {
        next.min(max_target)
    }
}

// ---------------------------------------------------------------- L6b: the trigger against an honest hopper under the same rule

#[derive(Debug, Clone)]
pub struct L6bRow {
    pub strategy: &'static str,
    pub attack: Attack,
    pub solve: Solve,
    pub seed: u64,
    pub end: &'static str,
    pub got: Tally,
    /// One entry per honest hopper compared with, each its ends (`pass_lines_2e::l6b_row`).
    pub schedules: Vec<Vec<Tally>>,
}

impl L6bRow {
    pub fn excess(&self) -> (f64, f64) {
        l6b_row(&self.got, &self.schedules)
    }

    pub fn describe(&self) -> String {
        let (w, d) = self.excess();
        format!(
            "{} {:?} {:?} seed {} ({}): over schedule {:+.1}, peak 24 h surplus {:.1}; beyond the honest hopper plus 4: whole {w:+.1}, 24 h {d:+.1}",
            self.strategy, self.attack, self.solve, self.seed, self.end, self.got.over_schedule(), self.got.peak_window_surplus
        )
    }
}

/// Every run end of `trigger_attacks(None)` under `rule`, each with the honest hopper's run ends under the SAME rule, solve mode and seed.
pub fn l6b_rows(rule: Rule) -> Vec<L6bRow> {
    par(trigger_attacks(None), |(strategy, attack)| {
        let c = with_rule(rule);
        let mut out = vec![];
        for (solve, seed) in MODES {
            let hopper = |drop, phase| -> Vec<Tally> { run_attack(c, Attack::Hop { drop, phase }, solve, seed).into_iter().map(|x| x.1).collect() };
            let schedules: Vec<Vec<Tally>> = match attack {
                Attack::Hop { .. } => vec![],
                Attack::ExtraFallInForce { drop, phase, .. } => vec![hopper(drop, phase)],
                Attack::ExtraSwitcher { drop } => HOP_PHASES.into_iter().map(|p| hopper(drop, p)).collect(),
                other => unreachable!("not in trigger_attacks(None): {other:?}"),
            };
            for (end, got) in run_attack(c, attack, solve, seed) {
                // the honest hopper itself: against itself, at the same end
                let schedules = if matches!(attack, Attack::Hop { .. }) { vec![vec![got]] } else { schedules.clone() };
                out.push(L6bRow { strategy, attack, solve, seed, end, got, schedules });
            }
        }
        out
    })
    .concat()
}

// ---------------------------------------------------------------- item (iii), L7: repeated hopping

#[derive(Debug, Clone)]
pub struct Lead {
    pub drop: u32,
    pub phase: usize,
    pub cycles: usize,
    /// The largest `blocks - elapsed / T` at any block, from the run's start.
    pub peak_lead: f64,
    /// The same at the run's end: blocks over schedule.
    pub over_at_end: f64,
    pub blocks: usize,
    pub elapsed_secs: f64,
}

impl Lead {
    /// The derived figures of the peak lead. They judge nothing.
    pub fn describe(&self) -> String {
        let t = Constants::mainnet().target_time as f64;
        format!(
            "{}x, {} blocks a phase, {} cycles: peak lead {:.0} blocks ({:+.0} at the end) = {:.1} h early, {:.4} of an epoch of {} blocks, {:.0} AGC of block reward early, \
             the year's 3,000,000 AGC Foundation mint {:.1} h early",
            self.drop,
            self.phase,
            self.cycles,
            self.peak_lead,
            self.over_at_end,
            self.peak_lead * t / 3600.0,
            self.peak_lead / crate::attack_cost::EPOCH_BLOCKS as f64,
            crate::attack_cost::EPOCH_BLOCKS,
            self.peak_lead * reward_agc_per_block(),
            self.peak_lead * t / 3600.0
        )
    }
}

/// S1's hopper (exact solves, true stamps: on, then off, `phase` blocks each) repeated `cycles` times.
pub fn repeated_hop(rule: Rule, drop: u32, phase: usize, cycles: usize) -> Lead {
    let mut ch = settled(with_rule(rule), LAUNCH_HASHRATE, 1);
    let (t0, t) = (ch.clock, ch.c.target_time as f64);
    let mut peak = 0.0f64;
    let mut n = 0usize;
    for _ in 0..cycles {
        for hashrate in [LAUNCH_HASHRATE * f64::from(drop), LAUNCH_HASHRATE] {
            for _ in 0..phase {
                ch.mine(hashrate, Solve::Exact, Stamp::True);
                n += 1;
                peak = peak.max(n as f64 - (ch.clock - t0) / t);
            }
        }
    }
    Lead { drop, phase, cycles, peak_lead: peak, over_at_end: n as f64 - (ch.clock - t0) / t, blocks: n, elapsed_secs: ch.clock - t0 }
}

pub fn l7_cells(rule: Rule) -> Vec<Lead> {
    let mut cells = vec![];
    for cycles in L7_CYCLES {
        for drop in HOP_DROPS {
            cells.extend(HOP_PHASES.into_iter().map(|phase| (drop, phase, cycles)));
        }
    }
    par(cells, |(drop, phase, cycles)| repeated_hop(rule, drop, phase, cycles))
}

// ---------------------------------------------------------------- item (ii), L8: long stays

/// Shares x stays x published/withheld x exact/random x five seeds.
pub fn l8_runs(rule: Rule) -> Vec<DwRun> {
    let mut cells = vec![];
    for withheld in [false, true] {
        for drop in crate::pass_lines::DW_DROPS {
            cells.extend(L8_STAYS.into_iter().map(|stay| (drop, stay, withheld)));
        }
    }
    par(cells, |(drop, stay, withheld)| {
        [Solve::Exact, Solve::Random]
            .into_iter()
            .flat_map(|solve| SEEDS.into_iter().map(move |seed| (solve, seed)))
            .map(|(solve, seed)| dw_run(with_rule(rule), f64::from(drop - 1), stay, withheld, solve, seed))
            .collect::<Vec<_>>()
    })
    .concat()
}

/// REPORT (judges nothing): the first published stay, in steps of 10 up to 3,000, at which any of exact and random solves on the five
/// seeds fails line 1.
pub fn first_failing_stay(rule: Rule, drop: u32) -> Option<usize> {
    (10..=3_000).step_by(10).find(|&stay| {
        [Solve::Exact, Solve::Random].into_iter().any(|solve| SEEDS.into_iter().any(|seed| !dw_run(with_rule(rule), f64::from(drop - 1), stay, false, solve, seed).passes()))
    })
}

/// The block of a published median + 1 stay (exact solves, seed 11) at which the target first reaches `u64::MAX`, with the hours the
/// chain needed to get there. `None`: not within `limit` blocks.
pub fn saturation_stay(rule: Rule, drop: u32, limit: usize) -> Option<(usize, f64)> {
    let mut p = Play::new(with_rule(rule), Solve::Exact, 11);
    let multiple = f64::from(drop - 1);
    let frac = multiple / (multiple + 1.0);
    for n in 1..=limit {
        p.block(p.base * (multiple + 1.0), Miner { frac, want: Want::MedianPlusOne, joins_after_gap: None });
        if p.ch.next_difficulty() == u64::MAX {
            return Some((n, (p.ch.clock - p.t0) / 3600.0));
        }
    }
    None
}

// ---------------------------------------------------------------- item (iv), L9: early release

#[derive(Debug, Clone)]
pub struct Release {
    pub drop: u32,
    pub solve: Solve,
    pub seed: u64,
    /// The longest next honest block over every followed stay.
    pub worst_wait_secs: f64,
    pub at_stay: usize,
    pub first_over_24h: Option<usize>,
    /// Stays honest nodes would follow.
    pub followed: usize,
}

impl Release {
    pub fn describe(&self) -> String {
        format!(
            "share {:.2} {:?} seed {}: worst wait {:.2} h at {} blocks; first stay over 24 h {:?}; {} stays followed",
            f64::from(self.drop - 1) / f64::from(self.drop),
            self.solve,
            self.seed,
            self.worst_wait_secs / 3600.0,
            self.at_stay,
            self.first_over_24h,
            self.followed
        )
    }
}

/// One withheld branch grown a block at a time and judged at every length from 30 to 1,440: the same branch, the same adoption test and
/// the same next-block wait as `round2::dw_run` at that stay (held by a check test), without replaying it for each.
pub fn early_release(rule: Rule, drop: u32, solve: Solve, seed: u64) -> Release {
    let mut p = Play::new(with_rule(rule), solve, seed);
    let (base, t) = (p.base, p.ch.c.target_time as f64);
    let multiple = f64::from(drop - 1);
    let mut out = Release { drop, solve, seed, worst_wait_secs: 0.0, at_stay: 0, first_over_24h: None, followed: 0 };
    let mut work = 0.0f64;
    for stay in 1..=L9_MAX_STAY {
        let f = p.ch.find(base * multiple, [Miner::all(Want::MedianPlusOne), Miner::NONE], solve);
        work += f.d[0] as f64;
        p.ch.publish(f.d[0], f.stamp[0]);
        let elapsed = p.ch.clock - p.t0;
        // past the rewind cap, and elapsed only grows: nothing longer is followed
        if (elapsed / t) as u64 > crate::attack_cost::MAX_REWIND_DEPTH {
            break;
        }
        if stay < L9_MIN_STAY || work <= base * elapsed {
            continue;
        }
        out.followed += 1;
        let wait = p.ch.next_difficulty() as f64 / base;
        if wait > out.worst_wait_secs {
            (out.worst_wait_secs, out.at_stay) = (wait, stay);
        }
        if out.first_over_24h.is_none() && !l9_passes(wait) {
            out.first_over_24h = Some(stay);
        }
    }
    out
}

pub fn l9_rows(rule: Rule) -> Vec<Release> {
    let mut cells = vec![];
    for drop in crate::pass_lines::DW_DROPS {
        for solve in [Solve::Exact, Solve::Random] {
            cells.extend((1..=L9_SEEDS).map(|seed| (drop, solve, seed)));
        }
    }
    par(cells, |(drop, solve, seed)| early_release(rule, drop, solve, seed))
}

// ---------------------------------------------------------------- item (vii), L12: the genesis anchor

#[derive(Debug, Clone, Copy)]
pub struct Catch {
    pub first_hour: usize,
    /// Blocks until a block costs the miner a whole target interval.
    pub total: usize,
}

/// DR-2 (`crate::dr2_with`'s miner, 10 MH/s, exact solves) on a chain whose real clock starts `gap_secs` after the genesis stamp, with
/// block 1 stamped true or back-dated, and ASERT anchored at the genesis or at block 1.
pub fn genesis_gap(rule: Rule, anchor_at_first: bool, first_block_true: bool, gap_secs: u64) -> Catch {
    let c = with_rule(rule);
    let mut ch = Chain::new(c, GENESIS_STAMP, (GENESIS_STAMP + gap_secs) as f64, 1);
    if anchor_at_first {
        ch.anchor_at_block_one();
    }
    let start = ch.clock;
    let mut out = Catch { first_hour: 0, total: 0 };
    loop {
        let stamp = if out.total == 0 && first_block_true { Stamp::True } else { Stamp::BackDated };
        ch.mine(MINER_10MHS, Solve::Exact, stamp);
        out.total += 1;
        if ch.clock - start <= 3600.0 {
            out.first_hour += 1;
        }
        if ch.next_difficulty() as f64 / MINER_10MHS >= c.target_time as f64 {
            return out;
        }
        assert!(out.total < 3_000_000, "the difficulty never caught up");
    }
}

/// Every (gap, block-1 stamp) run of L12 that breaks the DR-2 line against today's rule run the same way.
pub fn l12_broken(rule: Rule, anchor_at_first: bool) -> Vec<String> {
    let mut v = vec![];
    for gap in L12_GAPS {
        for first_true in L12_FIRST_BLOCK_TRUE {
            let a = genesis_gap(rule, anchor_at_first, first_true, gap);
            let b = genesis_gap(Rule::R0, false, first_true, gap);
            if !dr2_passes(a.first_hour, b.first_hour, a.total, b.total) {
                v.push(format!(
                    "gap {gap} s, block 1 {}: {} in the first hour (r0 {}), {} to catch up (r0 {})",
                    if first_true { "true-stamped" } else { "back-dated" },
                    a.first_hour,
                    b.first_hour,
                    a.total,
                    b.total
                ));
            }
        }
    }
    v
}

// ---------------------------------------------------------------- L14: DW-1305

#[derive(Debug, Clone)]
pub struct Lie {
    pub stamper: &'static str,
    pub ppt: u32,
    pub seed: u64,
    pub mean_block_secs: f64,
}

/// S6 (alternating), S7 (at the limit) and S8 (at the limit after long gaps), the runs of `candidates::measure_earlier`.
pub fn l14_rows(rule: Rule) -> Vec<Lie> {
    let c = with_rule(rule);
    let mut sweep = c;
    sweep.future_time_limit = SWEEP_LIMIT_SECS;
    let mut cells = vec![];
    for stamper in ["S6 alternating", "S7 limit", "S8 selective"] {
        for ppt in SWEEP_SHARES_PPT {
            cells.extend(SEEDS.into_iter().map(|seed| (stamper, ppt, seed)));
        }
    }
    let n = STAMP_RUN_BLOCKS;
    par(cells, |(stamper, ppt, seed)| {
        let mean_block_secs = match stamper {
            "S6 alternating" => alternating_with(c, ppt, n, seed).mean_block_secs,
            "S7 limit" => dr9_with(sweep, ppt, n, seed),
            _ => selective(sweep, ppt, 2.0 * sweep.target_time as f64, n, seed).mean_block_secs,
        };
        Lie { stamper, ppt, seed, mean_block_secs }
    })
}

// ---------------------------------------------------------------- the join costs (items i and v)

pub struct JoinCosts {
    /// S4 at [`RAMPS`].
    pub ramps: Vec<Ramp>,
    /// S5 at [`LAUNCH_SWEEP`].
    pub launches: Vec<Launch>,
    /// DR-2 at `candidates::L1_GAPS`.
    pub dr2: Vec<Dr2>,
}

pub fn join_costs(rule: Rule) -> JoinCosts {
    let c = with_rule(rule);
    JoinCosts {
        ramps: par(RAMPS.to_vec(), |f| ramp_with(c, f)),
        launches: par(LAUNCH_SWEEP.to_vec(), |h| launch_with(c, h)),
        dr2: par(crate::candidates::L1_GAPS.to_vec(), |g| dr2_with(c, g, MINER_10MHS)),
    }
}
