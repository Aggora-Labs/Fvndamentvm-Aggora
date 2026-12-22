//! Story 19.2f (D-856, DW-1926): the third round, on ASERT 4 h plus the 1.010 cap anchored at block 1. The MEASUREMENTS; the lines they are
//! judged by are in `pass_lines_2f.rs`. `[CANDIDATE]` `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! One chain, step-function hashrate, an assumed 100 kH/s base (DW-515). The tail figure is analytic: the lab's mean wait times `ln 20`.

use primitive_types::U256;

use crate::candidates::{judge, measure_earlier, today, with_rule, worse_than_today, Earlier, Judged, Miner, Play, Rule, Want, S3_MULTIPLES, SEEDS};
use crate::pass_lines::{backdate_passes, dr2_passes, fake_lateness_attacks, s1_passes, whole_run_excess, DW_DROPS};
use crate::pass_lines_2f::*;
use crate::round2::{asert_difficulty, dw_run, DwRun};
use crate::round3::{asert_target, genesis_gap};
use crate::strategies::*;
use crate::{dr2_with, Solve, MINER_10MHS};

fn par<T: Send, I: Send>(items: Vec<I>, f: impl Fn(I) -> T + Sync) -> Vec<T> {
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

// ---------------------------------------------------------------- F1, F8, F8x: stays, judged on the tail

pub fn tail_run_passes(r: &DwRun) -> bool {
    tail_passes(r.adopted, r.next_wait_secs, r.saturated)
}

/// The failing rows and the worst mean wait among followed runs (for [`Score`]).
pub fn tail_score(runs: &[DwRun]) -> Score {
    Score {
        failing: runs.iter().filter(|r| !tail_run_passes(r)).count(),
        worst: runs.iter().filter(|r| r.adopted).map(|r| r.next_wait_secs).fold(0.0, f64::max),
    }
}

/// One line for a set of stay runs: the tail count and figure, with 19.2e's mean-bar count and figure beside.
pub fn tail_describe(runs: &[DwRun]) -> String {
    let s = tail_score(runs);
    format!(
        "tail: {} of {} fail, worst followed 95th percentile {:.2} h; mean bar: {} fail, worst followed mean {:.2} h; shortest tail-failing stay {}; saturated {}",
        s.failing,
        runs.len(),
        s.worst * TAIL_FACTOR / 3600.0,
        runs.iter().filter(|r| !r.passes()).count(),
        s.worst / 3600.0,
        runs.iter().filter(|r| !tail_run_passes(r)).map(|r| r.stay).min().map_or_else(|| "none".to_string(), |s| s.to_string()),
        runs.iter().filter(|r| r.saturated).count()
    )
}

fn published_modes() -> impl Iterator<Item = (Solve, u64)> {
    [Solve::Exact, Solve::Random].into_iter().flat_map(|solve| SEEDS.into_iter().map(move |seed| (solve, seed)))
}

/// F8x's listed stays: published, every share, exact and random, five seeds.
pub fn f8x_runs(rule: Rule) -> Vec<DwRun> {
    let mut cells = vec![];
    for drop in DW_DROPS {
        for stay in F8X_STAYS {
            cells.extend(published_modes().map(|(solve, seed)| (drop, stay, solve, seed)));
        }
    }
    par(cells, |(drop, stay, solve, seed)| dw_run(with_rule(rule), f64::from(drop - 1), stay, false, solve, seed))
}

/// The first published stay that fails (`tail`: the tail bar; otherwise 19.2e's mean line), searched in steps of 100 to 40,000 and then in
/// steps of 1 below the first failing step. `None`: no step up to 40,000 fails.
pub fn first_failing_long(rule: Rule, drop: u32, tail: bool) -> Option<usize> {
    let fails = |stay: usize| {
        published_modes().any(|(solve, seed)| {
            let r = dw_run(with_rule(rule), f64::from(drop - 1), stay, false, solve, seed);
            if tail {
                !tail_run_passes(&r)
            } else {
                !r.passes()
            }
        })
    };
    let step = (F8X_COARSE_STEP..=F8X_MAX_STAY).step_by(F8X_COARSE_STEP).find(|&s| fails(s))?;
    (step - F8X_COARSE_STEP + 1..=step).find(|&s| fails(s))
}

/// [`first_failing_long`] for the three shares 0.90, 0.95, 0.99.
pub fn first_failing_by_share(rule: Rule, tail: bool) -> [Option<usize>; 3] {
    let v = par(DW_DROPS.to_vec(), |d| first_failing_long(rule, d, tail));
    [v[0], v[1], v[2]]
}

// ---------------------------------------------------------------- F9: early release, no 1,440 ceiling

#[derive(Debug, Clone)]
pub struct OpenRelease {
    pub drop: u32,
    pub solve: Solve,
    pub seed: u64,
    /// The longest MEAN next-honest-block wait over every followed stay.
    pub worst_wait_secs: f64,
    pub at_stay: usize,
    pub first_over_bar: Option<usize>,
    /// Stays honest nodes would follow.
    pub followed: usize,
    pub longest_followed: usize,
    /// The last stay tried: the one that broke the honest-depth rule, or the ceiling.
    pub last_tried: usize,
    pub ended_by_honest_depth: bool,
    pub saturated: bool,
}

impl OpenRelease {
    pub fn passes(&self) -> bool {
        f9_passes(self.worst_wait_secs, self.ended_by_honest_depth, self.saturated)
    }

    pub fn describe(&self) -> String {
        format!(
            "share {:.2} {:?} seed {}: 95th percentile {:.2} h (mean {:.2} h) at {} blocks; longest followed stay {} (worst sits at it: {}); {} followed; \
             ended by {} at stay {}; first stay over the tail bar {:?}; saturated {}",
            f64::from(self.drop - 1) / f64::from(self.drop),
            self.solve,
            self.seed,
            self.worst_wait_secs * TAIL_FACTOR / 3600.0,
            self.worst_wait_secs / 3600.0,
            self.at_stay,
            self.longest_followed,
            self.at_stay == self.longest_followed,
            self.followed,
            if self.ended_by_honest_depth { "the honest rewind depth" } else { "THE CEILING (CENSORED)" },
            self.last_tried,
            self.first_over_bar,
            self.saturated
        )
    }
}

/// `round3::early_release`'s walk with the ceiling as a parameter instead of 1,440 pool blocks.
pub fn early_release_open(rule: Rule, drop: u32, solve: Solve, seed: u64, max_stay: usize) -> OpenRelease {
    let mut p = Play::new(with_rule(rule), solve, seed);
    let (base, t) = (p.base, p.ch.c.target_time as f64);
    let multiple = f64::from(drop - 1);
    let mut out = OpenRelease {
        drop,
        solve,
        seed,
        worst_wait_secs: 0.0,
        at_stay: 0,
        first_over_bar: None,
        followed: 0,
        longest_followed: 0,
        last_tried: 0,
        ended_by_honest_depth: false,
        saturated: false,
    };
    let mut work = 0.0f64;
    for stay in 1..=max_stay {
        out.last_tried = stay;
        let f = p.ch.find(base * multiple, [Miner::all(Want::MedianPlusOne), Miner::NONE], solve);
        work += f.d[0] as f64;
        p.ch.publish(f.d[0], f.stamp[0]);
        let elapsed = p.ch.clock - p.t0;
        // past the rewind cap, and elapsed only grows: nothing longer is followed
        if (elapsed / t) as u64 > crate::attack_cost::MAX_REWIND_DEPTH {
            out.ended_by_honest_depth = true;
            break;
        }
        let next = p.ch.next_difficulty();
        out.saturated |= next == u64::MAX;
        if stay < F9_MIN_STAY || work <= base * elapsed {
            continue;
        }
        out.followed += 1;
        out.longest_followed = stay;
        let wait = next as f64 / base;
        if wait > out.worst_wait_secs {
            (out.worst_wait_secs, out.at_stay) = (wait, stay);
        }
        if out.first_over_bar.is_none() && !tail_wait_ok(wait) {
            out.first_over_bar = Some(stay);
        }
    }
    out
}

pub fn f9_rows(rule: Rule) -> Vec<OpenRelease> {
    let mut cells = vec![];
    for drop in DW_DROPS {
        for solve in [Solve::Exact, Solve::Random] {
            cells.extend((1..=F9_SEEDS).map(|seed| (drop, solve, seed)));
        }
    }
    par(cells, |(drop, solve, seed)| early_release_open(rule, drop, solve, seed, F9_MAX_STAY))
}

pub fn f9_score(rows: &[OpenRelease]) -> Score {
    Score { failing: rows.iter().filter(|r| !r.passes()).count(), worst: rows.iter().map(|r| r.worst_wait_secs).fold(0.0, f64::max) }
}

// ---------------------------------------------------------------- the yardstick lines: F2, F4, F5, F12

/// F2: `rule`'s fake-lateness runs, each judged with `yard`'s run of the same attack, solve, seed and end. Returns the score (`worst`: the
/// largest excess in blocks) and the first failing row.
pub fn f2(rule: Rule, yard: Rule) -> (Score, Option<String>, usize) {
    let got: Vec<Judged> = judge(rule, &fake_lateness_attacks());
    let yards: Vec<Judged> = judge(yard, &fake_lateness_attacks());
    assert_eq!(got.len(), yards.len());
    let mut score = Score { failing: 0, worst: f64::NEG_INFINITY };
    let mut first = None;
    for (g, y) in got.iter().zip(&yards) {
        assert!((g.attack, g.solve, g.seed, g.end) == (y.attack, y.solve, y.seed, y.end), "the same run");
        let excess = whole_run_excess(g.got.over_schedule(), y.got.over_schedule());
        score.worst = score.worst.max(excess);
        if excess > 1e-6 {
            score.failing += 1;
            first.get_or_insert_with(|| {
                format!("{} {:?} {:?} seed {} ({}): over schedule {:+.1}, {} {:+.1}", g.strategy, g.attack, g.solve, g.seed, g.end, g.got.over_schedule(), yard.name(), y.got.over_schedule())
            });
        }
    }
    (score, first, got.len())
}

/// F4: every S3 and DR-2 cell where `rule` breaks `backdate_passes` / `dr2_passes` with `yard`'s figures as the yardstick.
pub fn f4(rule: Rule, yard: Rule) -> Vec<String> {
    let (c, y, name) = (with_rule(rule), with_rule(yard), yard.name());
    let mut v = vec![];
    for stall in STALLS_SECS {
        for k in S3_MULTIPLES {
            let (a, b) = (stall_backdate_with(c, stall, k), stall_backdate_with(y, stall, k));
            if !backdate_passes(a.gain_over_true(), b.gain_over_true(), a.blocks_backdated, b.blocks_backdated) {
                v.push(format!("S3 stall {stall} s, {k}x: gains {} ({name} {}), takes {} blocks ({name} {})", a.gain_over_true(), b.gain_over_true(), a.blocks_backdated, b.blocks_backdated));
            }
        }
    }
    for gap in crate::candidates::L1_GAPS {
        let (a, b) = (dr2_with(c, gap, MINER_10MHS), dr2_with(y, gap, MINER_10MHS));
        if !dr2_passes(a.blocks_first_hour, b.blocks_first_hour, a.blocks_total, b.blocks_total) {
            v.push(format!("DR-2 gap {gap} s: {} in the first hour ({name} {}), {} to catch up ({name} {})", a.blocks_first_hour, b.blocks_first_hour, a.blocks_total, b.blocks_total));
        }
    }
    v
}

/// F5: `worse_than_today` and S1, with `yard`'s figures where today's stand. `got` and `yards` are `measure_earlier` of the two rules. The
/// function's own absolute sub-lines (L2 at 10 %, L4, S2, S4's catch-up) read no yardstick and stay as they are.
pub fn f5(rule: Rule, got: &Earlier, yard: Rule, yards: &Earlier) -> Vec<String> {
    // `worse_than_today` labels its yardstick "r0" whatever it is given: name the one used
    let mut v: Vec<String> = worse_than_today(got, yards).into_iter().map(|w| w.replace("(r0 ", &format!("({} ", yard.name()))).collect();
    let cells: Vec<(u32, usize)> = HOP_DROPS.into_iter().flat_map(|d| HOP_PHASES.into_iter().map(move |p| (d, p))).collect();
    v.extend(
        par(cells, |(drop, phase)| {
            let a = hop_with(with_rule(rule), drop, phase, Solve::Exact, 1);
            let b = hop_with(with_rule(yard), drop, phase, Solve::Exact, 1);
            let mut v = vec![];
            if !s1_passes(a.worst_first_block_secs, b.worst_first_block_secs) {
                v.push(format!("S1 {drop}x {phase}: first block {:.2} h ({} {:.2})", a.worst_first_block_secs / 3600.0, yard.name(), b.worst_first_block_secs / 3600.0));
            }
            if !s1_passes(a.longest_outage_secs(), b.longest_outage_secs()) {
                v.push(format!("S1 {drop}x {phase}: longest outage {:.2} h ({} {:.2})", a.longest_outage_secs() / 3600.0, yard.name(), b.longest_outage_secs() / 3600.0));
            }
            v
        })
        .concat(),
    );
    v
}

/// [`f5`] measuring what it needs.
pub fn f5_measure(rule: Rule, yard: Rule) -> Vec<String> {
    let got = measure_earlier(rule);
    if yard == Rule::R0 {
        f5(rule, &got, yard, today())
    } else {
        f5(rule, &got, yard, &measure_earlier(yard))
    }
}

/// F12: every (gap, block-1 stamp) run of `rule` under its own anchor that breaks `dr2_passes` with `yard`'s run of the same gap and stamp.
pub fn f12(rule: Rule, yard: Rule) -> Vec<String> {
    let mut v = vec![];
    for gap in F12_GAPS {
        for first_true in F12_FIRST_BLOCK_TRUE {
            let a = genesis_gap(rule, false, first_true, gap);
            let b = genesis_gap(yard, false, first_true, gap);
            if !dr2_passes(a.first_hour, b.first_hour, a.total, b.total) {
                v.push(format!(
                    "gap {gap} s, block 1 {}: {} in the first hour ({} {}), {} to catch up ({} {})",
                    if first_true { "true-stamped" } else { "back-dated" },
                    a.first_hour,
                    yard.name(),
                    b.first_hour,
                    a.total,
                    yard.name(),
                    b.total
                ));
            }
        }
    }
    v
}

// ---------------------------------------------------------------- F11: the form's distances (report)

/// The worst relative difference of the difficulty form at `tau` from `f64`, over `asert_worst_error`'s grid (three anchors, -12 to +24
/// half-lives in steps of 7 s, points under 100,000 left out).
pub fn form_distance_from_f64(tau: u64) -> f64 {
    let mut worst = 0.0f64;
    for d0 in [600_000_000u64, 6_000_000, 60_000_000_000] {
        let mut ahead = -12 * i128::from(tau);
        while ahead <= 24 * i128::from(tau) {
            let want = d0 as f64 * (ahead as f64 / tau as f64).exp2();
            if want >= 100_000.0 {
                worst = worst.max((asert_difficulty(d0, ahead, tau, 1, u64::MAX) as f64 - want).abs() / want);
            }
            ahead += 7;
        }
    }
    worst
}

/// The same from the vector-verified TARGET form read back as a difficulty (19.2e's report, at one `tau`).
pub fn form_distance_from_target_form(tau: u64) -> f64 {
    let max_target = U256::MAX / U256::from(600_000u64);
    let mut worst = 0.0f64;
    let mut ahead = -12 * i128::from(tau);
    while ahead <= 24 * i128::from(tau) {
        for d0 in [6_000_000u64, 600_000_000, 60_000_000_000] {
            let target = asert_target(U256::MAX / U256::from(d0), 60 - ahead, 0, 60, tau, max_target);
            let as_difficulty = (U256::MAX / target).low_u64() as f64;
            let ours = asert_difficulty(d0, ahead, tau, 600_000, u64::MAX) as f64;
            if as_difficulty < 1e18 && ours > 600_000.0 * 1.01 {
                worst = worst.max((ours - as_difficulty).abs() / as_difficulty);
            }
        }
        ahead += 7;
    }
    worst
}

// ---------------------------------------------------------------- the re-anchor check

#[derive(Debug, Clone, Copy)]
pub struct Reanchor {
    pub compared: usize,
    pub over: usize,
    pub worst_rel: f64,
    /// Heights left out because the cap bound under either anchor.
    pub cap_bound: usize,
    /// The anchor block's stamp minus its parent's: 60 s on the lab's settled history.
    pub anchor_solve_secs: u64,
}

/// A chain from genesis under `rule` at a steady hashrate (exact solves, true stamps), and the same chain re-anchored at entry `anchor`:
/// the two next targets at each of `compare` heights after it. The blocks are the block-1 chain's.
pub fn reanchor_differences(rule: Rule, hashrate: f64, anchor: usize, compare: usize) -> Reanchor {
    let c = with_rule(rule);
    let mine = |n: usize| {
        let mut ch = crate::Chain::new(c, crate::GENESIS_STAMP, crate::GENESIS_STAMP as f64, 1);
        for _ in 0..n {
            ch.mine(hashrate, Solve::Exact, crate::Stamp::True);
        }
        ch
    };
    let mut from_one = mine(anchor);
    let mut again = mine(anchor);
    again.reanchor_at(anchor);
    let stamps = from_one.stamps();
    let mut out = Reanchor { compared: 0, over: 0, worst_rel: 0.0, cap_bound: 0, anchor_solve_secs: stamps[anchor] - stamps[anchor - 1] };
    for _ in 0..compare {
        let (a, b) = (from_one.next_difficulty(), again.next_difficulty());
        let parent = *from_one.difficulties().last().expect("genesis");
        let cap = (u128::from(parent) * 1_010 / 1_000).max(u128::from(parent) + 1);
        if u128::from(a) >= cap || u128::from(b) >= cap {
            out.cap_bound += 1;
        } else {
            let rel = (a as f64 - b as f64).abs() / a as f64;
            out.compared += 1;
            out.over += usize::from(rel > REANCHOR_MAX_REL);
            out.worst_rel = out.worst_rel.max(rel);
        }
        from_one.mine(hashrate, Solve::Exact, crate::Stamp::True);
        // the same block on the re-anchored chain: the block-1 chain's target and stamp
        let stamp = from_one.last_stamp();
        let d = *from_one.difficulties().last().expect("genesis");
        again.clock = from_one.clock;
        again.publish(d, stamp);
    }
    out
}
