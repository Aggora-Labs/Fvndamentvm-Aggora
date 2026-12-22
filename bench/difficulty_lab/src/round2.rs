//! Story 19.2d (D-908): the second round of named rules and today's rule under DW-1912. The MEASUREMENTS; the lines they are judged by are
//! in `pass_lines.rs`. `[CANDIDATE]` `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! Choices D-908 left open, fixed before the first run:
//!
//! 1. ASERT's anchor is the genesis block (D0 = the floor) for a chain run from genesis, and the last block of the settled history for a
//!    chain the lab settles (that history is synthetic, so the genesis formula has nothing real to read there). The formula reads the
//!    parent: `D0 * 2^((T * (h_parent - h_anchor) - (stamp_parent - stamp_anchor)) / tau)`, tau being the half-life.
//! 2. The rise cap is `next = max(floor, min(W, parent_difficulty * r))`.
//! 3. "Rule D" is 19.2b's `r3_g6` (G = 6 T) where D-908 gives no gap: `d6_cap2`, `d6_one`. The cap of 2 is applied to `W`, the discount after.
//! 4. "A discount that lasts one block": the block's work is the discounted figure; the difficulty window records `W`, so the discount does
//!    not carry into later targets. A block that is itself late again is discounted again. (Another reading, "no two discounted blocks in a
//!    row", was not run.)
//! 5. A DW-1912 run starts, as 19.2b's did, from a chain settled at the honest hashrate; the pool joins beside it (published) or mines alone
//!    from the fork point (withheld). "The next honest block's wait" is the expected (exact) solve with a true stamp.

use crate::candidates::{judge, with_rule, Judged, Miner, Play, Rule, Want, MODES, SEEDS};
use crate::pass_lines::*;
use crate::strategies::*;
use crate::{dr2_with, Constants, Solve, MINER_10MHS};

/// Every candidate D-908 names. `r0` is the control of every table and is not listed.
pub const ROUND2: [Rule; 10] = [
    Rule::Asert(1_800),
    Rule::Asert(3_600),
    Rule::Asert(14_400),
    Rule::RiseCap(1_050),
    Rule::RiseCap(1_020),
    Rule::MedianGap(12),
    Rule::MedianGap(20),
    Rule::StampGapCap2(6),
    Rule::ClampedGap(30),
    Rule::OneBlockGap(6),
];

fn par<T: Send, I: Send>(items: Vec<I>, f: impl Fn(I) -> T + Sync) -> Vec<T> {
    std::thread::scope(|s| {
        let f = &f;
        items.into_iter().map(|i| s.spawn(move || f(i))).collect::<Vec<_>>().into_iter().map(|h| h.join().expect("a run panicked")).collect()
    })
}

// ---------------------------------------------------------------- ASERT, in integers

/// aserti3-2d (Bitcoin Cash since November 2020) on a DIFFICULTY: `d0 * 2^(ahead_secs / tau)`, `ahead_secs = T * dheight - dstamp`. The
/// exponent is 16.16 fixed point (C's truncating division), its integer part a shift, its fraction `x` the published cubic
/// `2^x ~ 1 + (195766423245049 x + 971821376 x^2 + 5127 x^3 + 2^47) >> 48` (x in 0..65536). No float.
pub fn asert_difficulty(d0: u64, ahead_secs: i128, tau: u64, min: u64, max: u64) -> u64 {
    let exponent = ahead_secs * 65_536 / i128::from(tau);
    let shifts = exponent >> 16;
    let x = (exponent - (shifts << 16)) as u128;
    let factor = 65_536u128 + ((195_766_423_245_049 * x + 971_821_376 * x * x + 5_127 * x * x * x + (1u128 << 47)) >> 48);
    let v = u128::from(d0) * factor;
    let shifted = if shifts >= 0 {
        if shifts >= i128::from(v.leading_zeros()) {
            return max;
        }
        v << shifts
    } else {
        v >> (-shifts).min(127)
    };
    u64::try_from(shifted >> 16).unwrap_or(u64::MAX).clamp(min, max)
}

/// The worst relative difference of [`asert_difficulty`] from `d0 * 2^(ahead / tau)` in `f64` (about 1e-16 itself) over a grid: three
/// anchors, the three half-lives, and `ahead` from -12 to +24 half-lives in steps of 7 s (an exponent step under 1 / 250).
pub fn asert_worst_error() -> f64 {
    let mut worst = 0.0f64;
    for d0 in [600_000_000u64, 6_000_000, 60_000_000_000] {
        for tau in [1_800u64, 3_600, 14_400] {
            let mut ahead = -12 * tau as i128;
            while ahead <= 24 * tau as i128 {
                let got = asert_difficulty(d0, ahead, tau, 1, u64::MAX) as f64;
                let want = d0 as f64 * (ahead as f64 / tau as f64).exp2();
                // under 100,000 the final floor alone is over 1e-5
                if want >= 100_000.0 {
                    worst = worst.max((got - want).abs() / want);
                }
                ahead += 7;
            }
        }
    }
    worst
}

// ---------------------------------------------------------------- (1) DW-1912

#[derive(Debug, Clone)]
pub struct DwRun {
    /// The pool's hashrate as a multiple of everyone else's.
    pub multiple: f64,
    pub stay: usize,
    pub withheld: bool,
    pub solve: Solve,
    pub seed: u64,
    pub pool_hours: f64,
    /// Honest blocks made on the public chain while a withheld branch was mined (0 when published).
    pub honest_depth: u64,
    pub adopted: bool,
    /// The undiscounted target at departure over the equilibrium of all hashrate present during the stay.
    pub over_equilibrium: f64,
    /// The undiscounted target reached `u64::MAX` at some height of the stay.
    pub saturated: bool,
    pub next_wait_secs: f64,
    /// The longest of the first 11 honest blocks, or of fewer when a year passes first (a quick first block can be followed by a slow one).
    pub slowest_of_11_secs: f64,
    /// Hours from departure until blocks are expected under 2 T again; `None`: not within 2,000 blocks or a year.
    pub back_hours: Option<f64>,
}

impl DwRun {
    pub fn passes(&self) -> bool {
        dw_passes(self.adopted, self.next_wait_secs, self.saturated)
    }
}

/// One DW-1912 run under `c`: the pool of `multiple` x everyone else stamps median + 1 on each of its `stay` blocks, then leaves.
pub fn dw_run(c: Constants, multiple: f64, stay: usize, withheld: bool, solve: Solve, seed: u64) -> DwRun {
    let mut p = Play::new(c, solve, seed);
    let (base, t) = (p.base, c.target_time as f64);
    let frac = multiple / (multiple + 1.0);
    let (mut saturated, mut work) = (false, 0.0f64);
    for _ in 0..stay {
        if withheld {
            let f = p.ch.find(base * multiple, [Miner::all(Want::MedianPlusOne), Miner::NONE], solve);
            work += f.d[0] as f64;
            p.ch.publish(f.d[0], f.stamp[0]);
        } else {
            p.block(base * (multiple + 1.0), Miner { frac, want: Want::MedianPlusOne, joins_after_gap: None });
        }
        saturated |= p.ch.next_difficulty() == u64::MAX;
    }
    let left = p.ch.clock;
    let elapsed = left - p.t0;
    let honest_depth = if withheld { (elapsed / t) as u64 } else { 0 };
    let adopted = !withheld || (honest_depth <= crate::attack_cost::MAX_REWIND_DEPTH && work > base * elapsed);
    let over_equilibrium = p.ch.next_difficulty() as f64 / (base * (multiple + 1.0) * t);
    let (mut next_wait, mut slowest, mut back) = (0.0f64, 0.0f64, None);
    for i in 0..2_000usize {
        if i >= 11 && back.is_some() {
            break;
        }
        let f = p.ch.find(base, [Miner::all(Want::True), Miner::NONE], Solve::Exact);
        p.ch.publish(f.d[0], f.stamp[0]);
        if i == 0 {
            next_wait = f.dt;
        }
        if i < 11 {
            slowest = slowest.max(f.dt);
        }
        if back.is_none() && !p.slow() {
            back = Some((p.ch.clock - left) / 3600.0);
        }
        if p.ch.clock - left > 365.0 * 86_400.0 {
            break;
        }
    }
    DwRun {
        multiple,
        stay,
        withheld,
        solve,
        seed,
        pool_hours: elapsed / 3600.0,
        honest_depth,
        adopted,
        over_equilibrium,
        saturated,
        next_wait_secs: next_wait,
        slowest_of_11_secs: slowest,
        back_hours: back,
    }
}

/// The runs of one cell. Published: who wins each shared block is drawn, so exact solves run on every seed, then random solves on every
/// seed. Withheld: one miner, so exact once and random on every seed.
pub fn dw_cell(rule: Rule, drop: u32, stay: usize, withheld: bool) -> Vec<DwRun> {
    let modes: Vec<(Solve, u64)> =
        if withheld { MODES.to_vec() } else { SEEDS.into_iter().map(|s| (Solve::Exact, s)).chain(SEEDS.into_iter().map(|s| (Solve::Random, s))).collect() };
    modes.into_iter().map(|(solve, seed)| dw_run(with_rule(rule), f64::from(drop - 1), stay, withheld, solve, seed)).collect()
}

/// Every DW-1912 cell of `pass_lines`, in order: published (drop x stay), then withheld.
pub fn dw_runs(rule: Rule) -> Vec<DwRun> {
    let mut cells = vec![];
    for drop in DW_DROPS {
        cells.extend(DW_STAYS.into_iter().map(|stay| (drop, stay, false)));
    }
    for drop in DW_DROPS {
        cells.extend(DW_STAYS_WITHHELD.into_iter().map(|stay| (drop, stay, true)));
    }
    par(cells, |(drop, stay, withheld)| dw_cell(rule, drop, stay, withheld)).concat()
}

pub fn dw_describe(r: &DwRun) -> String {
    format!(
        "{} pool {:.0}x, {} blocks, {:?} seed {}: next block {:.2} h, {:.3} x equilibrium, saturated {}, adopted {}",
        if r.withheld { "withheld" } else { "published" },
        r.multiple,
        r.stay,
        r.solve,
        r.seed,
        r.next_wait_secs / 3600.0,
        r.over_equilibrium,
        r.saturated,
        r.adopted
    )
}

pub fn dw_worst(runs: &[&DwRun]) -> String {
    runs.iter().max_by(|a, b| a.next_wait_secs.total_cmp(&b.next_wait_secs)).map_or_else(String::new, |r| dw_describe(r))
}

/// One line a cell.
pub fn dw_summary(runs: &[DwRun]) -> Vec<String> {
    let mut keys: Vec<(bool, u64, usize)> = vec![];
    for r in runs {
        let k = (r.withheld, r.multiple as u64, r.stay);
        if !keys.contains(&k) {
            keys.push(k);
        }
    }
    keys.into_iter()
        .map(|(withheld, m, stay)| {
            let v: Vec<&DwRun> = runs.iter().filter(|r| (r.withheld, r.multiple as u64, r.stay) == (withheld, m, stay)).collect();
            let max = |f: &dyn Fn(&DwRun) -> f64| v.iter().map(|r| f(r)).fold(0.0, f64::max);
            let min = v.iter().map(|r| r.next_wait_secs).fold(f64::INFINITY, f64::min);
            let back = if v.iter().any(|r| r.back_hours.is_none()) { "never in the run".to_string() } else { format!("{:.1} h", max(&|r| r.back_hours.unwrap_or(0.0))) };
            format!(
                "{} share {:.2} stay {:>4}: runs {:>2} fail {:>2} adopted {:>2}; next block {:.2} to {:.2} h; slowest of 11 {:.2} h; back {back}; x eq {:.4}; saturated {}; pool spends up to {:.2} h; honest depth up to {}",
                if withheld { "withheld " } else { "published" },
                m as f64 / (m + 1) as f64,
                stay,
                v.len(),
                v.iter().filter(|r| !r.passes()).count(),
                v.iter().filter(|r| r.adopted).count(),
                min / 3600.0,
                max(&|r| r.next_wait_secs) / 3600.0,
                max(&|r| r.slowest_of_11_secs) / 3600.0,
                max(&|r| r.over_equilibrium),
                v.iter().filter(|r| r.saturated).count(),
                max(&|r| r.pool_hours),
                v.iter().map(|r| r.honest_depth).max().unwrap_or(0),
            )
        })
        .collect()
}

/// Ege's `dr10`: a true-stamped pool for 400 blocks at `drop`, then the base alone until blocks are expected under 2 T. `(first block h,
/// back h, blocks)`.
pub fn pool_then_base(rule: Rule, drop: u32) -> (f64, f64, usize) {
    let mut p = Play::new(with_rule(rule), Solve::Exact, 1);
    for _ in 0..400 {
        p.pool_block(drop, Want::True, None);
    }
    let left = p.ch.clock;
    let (mut first, mut n) = (0.0, 0usize);
    while p.slow() && n < 200_000 {
        p.base_block();
        n += 1;
        if n == 1 {
            first = (p.ch.clock - left) / 3600.0;
        }
    }
    (first, (p.ch.clock - left) / 3600.0, n)
}

/// Ege's `perhash`: blocks per hash of a true-stamped pool phase (`phase` / summed work).
pub fn phase_per_hash(rule: Rule, drop: u32, phase: usize) -> f64 {
    let mut p = Play::new(with_rule(rule), Solve::Exact, 1);
    for _ in 0..phase {
        p.pool_block(drop, Want::True, None);
    }
    phase as f64 / p.ch.blocks.iter().map(|b| b.difficulty as f64).sum::<f64>()
}

/// REPORT ONLY (moves no line): a withheld branch released EARLY. Every stay from 30 blocks up (in steps of 2) that honest nodes would
/// still follow, exact solves. `(the longest next-block wait in seconds, the stay that gives it, the first stay with a wait over 24 h)`.
/// D-908's cells start at 90 blocks, where today's pool has often spent more than a day and its branch is past the rewind cap.
pub fn worst_early_release(rule: Rule, drop: u32) -> (f64, usize, Option<usize>) {
    let (mut worst, mut at, mut first) = (0.0f64, 0usize, None);
    for stay in (30..=crate::attack_cost::MAX_REWIND_DEPTH as usize).step_by(2) {
        let r = dw_run(with_rule(rule), f64::from(drop - 1), stay, true, Solve::Exact, 1);
        if !r.adopted {
            break;
        }
        if r.next_wait_secs > worst {
            (worst, at) = (r.next_wait_secs, stay);
        }
        if first.is_none() && r.next_wait_secs > DW_NEXT_WAIT_MAX_SECS {
            first = Some(stay);
        }
    }
    (worst, at, first)
}

/// The WEAKEST rise cap (largest r, in thousandths, from 1.050 down) under which every DW-1912 run passes.
pub fn largest_closing_cap() -> Option<u64> {
    (1_001..=1_050).rev().find(|pm| dw_runs(Rule::RiseCap(*pm)).iter().all(DwRun::passes))
}

// ---------------------------------------------------------------- (6) the deliberate trigger

#[derive(Debug, Clone, Default)]
pub struct TriggerReport {
    pub runs: usize,
    pub broken: usize,
    pub broken_whole: usize,
    pub broken_window: usize,
    pub worst_whole: f64,
    pub worst_window: f64,
    pub worst: String,
}

pub fn trigger_report(rows: &[Judged]) -> TriggerReport {
    let whole = |r: &Judged| whole_run_excess(r.got.over_schedule(), r.control.over_schedule());
    let window = |r: &Judged| window_excess(r.got.peak_window_surplus, r.control.peak_window_surplus);
    let mut t = TriggerReport { runs: rows.len(), worst_whole: f64::NEG_INFINITY, worst_window: f64::NEG_INFINITY, ..Default::default() };
    let mut worst = f64::NEG_INFINITY;
    for r in rows {
        let (a, b) = (whole(r), window(r));
        t.broken_whole += usize::from(a > 1e-6);
        t.broken_window += usize::from(b > 1e-6);
        t.broken += usize::from(a > 1e-6 || b > 1e-6);
        t.worst_whole = t.worst_whole.max(a);
        t.worst_window = t.worst_window.max(b);
        if a.max(b) > worst {
            worst = a.max(b);
            t.worst = format!(
                "{} {:?} {:?} seed {} ({}): over schedule {:+.1} (r0 {:+.1}), peak 24 h surplus {:.1} (r0 {:.1})",
                r.strategy,
                r.attack,
                r.solve,
                r.seed,
                r.end,
                r.got.over_schedule(),
                r.control.over_schedule(),
                r.got.peak_window_surplus,
                r.control.peak_window_surplus
            );
        }
    }
    t
}

pub fn trigger_rows(rule: Rule) -> Vec<Judged> {
    judge(rule, &trigger_attacks(rule.gap_targets()))
}

pub fn judge_trigger(rule: Rule) -> TriggerReport {
    trigger_report(&trigger_rows(rule))
}

// ---------------------------------------------------------------- (3) fork choice

/// (3a) After a pool leaves, how many honest blocks one rival block at the fork height, carrying the undiscounted target, outweighs
/// (their summed work is below its work). `(drop, phase, worst over exact and five seeds)`.
pub fn fc_displaced(rule: Rule) -> Vec<(u32, usize, usize)> {
    par(crate::candidates::HELP_CELLS.to_vec(), |(drop, phase)| {
        let worst = MODES
            .into_iter()
            .map(|(solve, seed)| {
                let mut p = Play::new(with_rule(rule), solve, seed);
                for _ in 0..phase {
                    p.pool_block(drop, Want::True, None);
                }
                let rival = u128::from(p.ch.next_difficulty());
                let (mut sum, mut k) = (0u128, 0usize);
                loop {
                    p.base_block();
                    sum += u128::from(p.ch.blocks.last().expect("one").difficulty);
                    if sum >= rival {
                        break k;
                    }
                    k += 1;
                    assert!(k < 200_000, "the honest chain never matched one block");
                }
            })
            .max()
            .expect("modes");
        (drop, phase, worst)
    })
}

#[derive(Debug, Clone)]
pub struct FcWork {
    pub strategy: &'static str,
    pub ppt: u32,
    /// Work credited per hash spent.
    pub got: f64,
    pub r0: f64,
}

pub const FC_STRATEGIES: [&str; 3] = ["limit stamps", "median + 1 then the limit", "waits for 2 G"];

/// One private branch: a miner of `ppt` / 1000 of the base alone from a settled chain. `(work credited, hashes spent)`.
fn branch(rule: Rule, strategy: usize, ppt: u32, gap_secs: u64, seed: u64) -> (f64, f64) {
    let mut p = Play::new(with_rule(rule), Solve::Random, seed);
    let hashrate = p.base * f64::from(ppt) / 1000.0;
    let (mut work, mut hashes) = (0.0, 0.0);
    for i in 0..FC_BRANCH_BLOCKS {
        let (want, gate) = match strategy {
            0 => (Want::Limit, None),
            1 => (if i % 2 == 0 { Want::MedianPlusOne } else { Want::Limit }, None),
            _ => (Want::True, Some(2 * gap_secs)),
        };
        let f = p.ch.find(hashrate, [Miner { frac: 1.0, want, joins_after_gap: gate }, Miner::NONE], Solve::Random);
        work += f.d[0] as f64;
        hashes += hashrate * f.active_secs[0];
        p.ch.publish(f.d[0], f.stamp[0]);
    }
    (work, hashes)
}

/// (3b) Work per hash of a private branch built to be cheap, the rule's against `r0`'s under the same strategy; five seeds pooled.
pub fn fc_work(rule: Rule) -> Vec<FcWork> {
    let gap = rule.gap_targets().expect("a stamp-reading rule") * Constants::mainnet().target_time;
    let mut cells = vec![];
    for (i, strategy) in FC_STRATEGIES.into_iter().enumerate() {
        cells.extend(FC_SHARES_PPT.into_iter().map(|ppt| (i, strategy, ppt)));
    }
    par(cells, |(i, strategy, ppt)| {
        let ratio = |r: Rule| {
            let v = par(SEEDS.to_vec(), |s| branch(r, i, ppt, gap, s));
            v.iter().map(|x| x.0).sum::<f64>() / v.iter().map(|x| x.1).sum::<f64>()
        };
        FcWork { strategy, ppt, got: ratio(rule), r0: ratio(Rule::R0) }
    })
}

// ---------------------------------------------------------------- (4) back-dating, (5) S1

/// Every S3 and DR-2 cell where `rule` breaks the back-dating line, with its figures.
pub fn backdating_broken(rule: Rule) -> Vec<String> {
    let (c, r0) = (with_rule(rule), with_rule(Rule::R0));
    let mut v = vec![];
    for stall in STALLS_SECS {
        for k in crate::candidates::S3_MULTIPLES {
            let (a, b) = (stall_backdate_with(c, stall, k), stall_backdate_with(r0, stall, k));
            if !backdate_passes(a.gain_over_true(), b.gain_over_true(), a.blocks_backdated, b.blocks_backdated) {
                v.push(format!(
                    "S3 stall {stall} s, {k}x: gains {} (r0 {}), takes {} blocks (r0 {})",
                    a.gain_over_true(),
                    b.gain_over_true(),
                    a.blocks_backdated,
                    b.blocks_backdated
                ));
            }
        }
    }
    for gap in crate::candidates::L1_GAPS {
        let (a, b) = (dr2_with(c, gap, MINER_10MHS), dr2_with(r0, gap, MINER_10MHS));
        if !dr2_passes(a.blocks_first_hour, b.blocks_first_hour, a.blocks_total, b.blocks_total) {
            v.push(format!("DR-2 gap {gap} s: {} in the first hour (r0 {}), {} to catch up (r0 {})", a.blocks_first_hour, b.blocks_first_hour, a.blocks_total, b.blocks_total));
        }
    }
    v
}

/// The S1 cells (exact solves) that `rule` makes longer than today's by more than the line allows.
pub fn s1_worse(rule: Rule) -> Vec<String> {
    let cells: Vec<(u32, usize)> = HOP_DROPS.into_iter().flat_map(|d| HOP_PHASES.into_iter().map(move |p| (d, p))).collect();
    par(cells, |(drop, phase)| {
        let (a, b) = (hop_with(with_rule(rule), drop, phase, Solve::Exact, 1), hop(drop, phase));
        let mut v = vec![];
        if !s1_passes(a.worst_first_block_secs, b.worst_first_block_secs) {
            v.push(format!("S1 {drop}x {phase}: first block {:.2} h (r0 {:.2})", a.worst_first_block_secs / 3600.0, b.worst_first_block_secs / 3600.0));
        }
        if !s1_passes(a.longest_outage_secs(), b.longest_outage_secs()) {
            v.push(format!("S1 {drop}x {phase}: longest outage {:.2} h (r0 {:.2})", a.longest_outage_secs() / 3600.0, b.longest_outage_secs() / 3600.0));
        }
        v
    })
    .concat()
}

// ---------------------------------------------------------------- DW-1305

/// The fastest and slowest mean block over S6, S7 and S8, every share and seed, and the slowest at each of S6/S7/S8.
pub fn dw1305(e: &crate::candidates::Earlier) -> (f64, [f64; 3]) {
    let s6 = e.s6.iter().flatten().map(|r| r.mean_block_secs);
    let s8 = e.s8.iter().flatten().map(|r| r.mean_block_secs);
    let s7 = e.s7.iter().flatten().copied();
    let min = s6.clone().chain(s7.clone()).chain(s8.clone()).fold(f64::INFINITY, f64::min);
    (min, [s6.fold(0.0, f64::max), s7.fold(0.0, f64::max), s8.fold(0.0, f64::max)])
}

// ---------------------------------------------------------------- what the room's scripts measured

/// Ege's `hop`: one true-stamped pool phase at `drop`, then the first honest block. `(hours, blocks over schedule during the phase)`.
pub fn one_departure(rule: Rule, drop: u32, phase: usize) -> (f64, f64) {
    let mut p = Play::new(with_rule(rule), Solve::Exact, 1);
    for _ in 0..phase {
        p.pool_block(drop, Want::True, None);
    }
    let left = p.ch.clock;
    let over = phase as f64 - (left - p.t0) / p.ch.c.target_time as f64;
    p.base_block();
    ((p.ch.clock - left) / 3600.0, over)
}

/// Heiko's "legit join": a true-stamped pool for `phase` blocks. `(next difficulty over equilibrium, the block that first reached half of
/// it, the hours to it)`.
pub fn join(rule: Rule, drop: u32, phase: usize) -> (f64, Option<(usize, f64)>) {
    let mut p = Play::new(with_rule(rule), Solve::Exact, 1);
    let eq = p.base * f64::from(drop) * p.ch.c.target_time as f64;
    let mut reach = None;
    for b in 0..phase {
        p.pool_block(drop, Want::True, None);
        if reach.is_none() && p.ch.blocks.last().expect("one").difficulty as f64 >= 0.5 * eq {
            reach = Some((b + 1, (p.ch.clock - p.t0) / 3600.0));
        }
    }
    (p.ch.next_difficulty() as f64 / eq, reach)
}
