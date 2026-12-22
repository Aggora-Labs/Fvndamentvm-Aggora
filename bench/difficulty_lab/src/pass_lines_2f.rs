//! Story 19.2f (D-856, DW-1926): THE LINES F1 to F14 and the tail bar, written before the first run of the candidate and not edited after it.
//! `[CANDIDATE]` `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! The authority is the spec (`spec-19-2f-a-third-round-measures-asert-4h-plus-the-1010-cap-on-one-fixed-integer-form.md`, Boundaries). This
//! file holds only numbers, the rules and the verdict arithmetic. The yardstick lines (F2, F4, F5, F12) are Story 19.2d's own functions
//! (`pass_lines::{whole_run_excess, backdate_passes, dr2_passes, s1_passes}`, `candidates::worse_than_today`), called unchanged; F7 and F14
//! are `pass_lines_2e::{l7_passes, l14_passes}`. Where the spec left a detail open it is fixed HERE, before the first run, and marked "CHOICE".

use crate::candidates::Rule;

// ---------------------------------------------------------------- the rules

/// The rule under test: ASERT, tau 4 h, plus the 1.010 cap, anchored at block 1.
pub const CANDIDATE: Rule = Rule::AsertCapB1(14_400, 1_010);
/// The default of D-856 (b): the 1.010 cap alone.
pub const DEFAULT_RULE: Rule = Rule::RiseCap(1_010);
/// Today's rule.
pub const TODAY_RULE: Rule = Rule::R0;
/// The table order of every printout.
pub const TABLE_RULES: [Rule; 3] = [CANDIDATE, DEFAULT_RULE, TODAY_RULE];

// ---------------------------------------------------------------- the tail bar

pub const TAIL_QUANTILE: f64 = 0.95;
/// `ln 20`: the 95th percentile of an exponential draw over its mean.
pub const TAIL_FACTOR: f64 = 2.995_732_273_553_991;
pub const TAIL_WAIT_MAX_SECS: f64 = 86_400.0;

/// The 95th percentile of the next honest block's wait is at most 24 h.
pub fn tail_wait_ok(mean_wait_secs: f64) -> bool {
    mean_wait_secs * TAIL_FACTOR <= TAIL_WAIT_MAX_SECS
}

/// A stay cell (F1, F8, F8x): a branch nobody follows harms nobody; otherwise the tail wait is at most 24 h AND the target never reached
/// `u64::MAX`.
pub fn tail_passes(adopted: bool, mean_wait_secs: f64, saturated: bool) -> bool {
    !adopted || (tail_wait_ok(mean_wait_secs) && !saturated)
}

// ---------------------------------------------------------------- F7

pub const F7_CYCLES_JUDGED: [usize; 3] = [1, 5, 20];
pub const F7_CYCLES_REPORT: usize = 100;

// ---------------------------------------------------------------- F8x: past 3,000

pub const F8X_STAYS: [usize; 5] = [4_000, 6_000, 10_000, 20_000, 40_000];
pub const F8X_MAX_STAY: usize = 40_000;
/// The first failing published stay is searched in steps of this, then in steps of 1 below the first failing step.
pub const F8X_COARSE_STEP: usize = 100;

/// CHOICE. "Failing" in F8x is the tail bar (F8x continues F8, which the tail bar judges); a stay fails if any of exact and random solves on
/// the five seeds fails. The candidate's first failing stay must be LONGER than the default's; no failing stay to [`F8X_MAX_STAY`] is longer
/// than any. 19.2e's 740 blocks is the default's MEAN-bar figure: the comparison here is both rules under the same (tail) bar.
pub fn f8x_longer(candidate: Option<usize>, default: Option<usize>) -> bool {
    match (candidate, default) {
        (None, Some(_)) => true,
        (Some(c), Some(d)) => c > d,
        _ => false,
    }
}

/// The candidate fails SOONER than the default: the material failure of F8x.
pub fn f8x_sooner(candidate: Option<usize>, default: Option<usize>) -> bool {
    match (candidate, default) {
        (Some(_), None) => true,
        (Some(c), Some(d)) => c < d,
        _ => false,
    }
}

// ---------------------------------------------------------------- F9: early release without the 1,440 ceiling

pub const F9_MAX_STAY: usize = 40_000;
pub const F9_MIN_STAY: usize = 30;
pub const F9_SEEDS: u64 = 20;

/// CHOICE on "censored". The walk tries stays 1, 2, 3, ... and ends at the first stay whose honest depth exceeds `MAX_REWIND_DEPTH` (that stay
/// is not followed and gives no figure) or at [`F9_MAX_STAY`]. "The last one tried" can therefore carry a figure only when the walk reached the
/// ceiling: such a row is CENSORED and fails, wherever its worst sits. Whether the worst sits at the LONGEST FOLLOWED stay is printed beside.
pub fn f9_passes(worst_mean_wait_secs: f64, ended_by_honest_depth: bool, saturated: bool) -> bool {
    tail_wait_ok(worst_mean_wait_secs) && ended_by_honest_depth && !saturated
}

// ---------------------------------------------------------------- F10 to F13

pub const F10_MIN_BLOCKS: usize = 3_000;
pub const F10_STILL_BLOCKS: usize = 12_000;
pub const F10_MODIFIERS: [u64; 3] = [1, 2, 32];

pub const F11_MIN_GRID: usize = 10_000;
pub const F11_MIN_AT_TAU_4H: usize = 8_000;
/// The re-anchor check: relative difference of the next target while the cap does not bind.
pub const REANCHOR_MAX_REL: f64 = 2e-6;

pub const F12_GAPS: [u64; 4] = [0, 86_400, 30 * 86_400, 365 * 86_400];
pub const F12_FIRST_BLOCK_TRUE: [bool; 2] = [true, false];

pub const F13_MIN_FORKS: usize = 1_000;
pub const F13_MIN_FORKS_ACROSS_THE_ANCHOR: usize = 100;
pub const F13_MAX_DEPTH: usize = 1_440;
pub const F13_MAX_DELAY_SECS: u64 = 120;
/// A reorg across the anchor happens on a chain under this many blocks long.
pub const F13_SHORT_CHAIN: usize = 1_440;

// ---------------------------------------------------------------- verdicts

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Against {
    Better,
    Equal,
    Worse,
}

impl Against {
    pub fn word(self) -> &'static str {
        match self {
            Against::Better => "BETTER",
            Against::Equal => "EQUAL",
            Against::Worse => "WORSE",
        }
    }
}

/// CHOICE. How BETTER / EQUAL / WORSE is read on a line: first the number of failing rows, then (at the same number) the worst figure of the
/// line; lower is better in both. A line with no worst figure of its own (F4, F5, F12) gives 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Score {
    pub failing: usize,
    pub worst: f64,
}

pub fn against_default(candidate: Score, default: Score) -> Against {
    match candidate.failing.cmp(&default.failing).then(candidate.worst.total_cmp(&default.worst)) {
        std::cmp::Ordering::Less => Against::Better,
        std::cmp::Ordering::Equal => Against::Equal,
        std::cmp::Ordering::Greater => Against::Worse,
    }
}

/// F2, F4, F5, F12: material only if red against today's rule (the line as it stands) AND red with the default's figures as the yardstick.
pub fn material_yardstick(red_against_today: bool, red_against_default: bool) -> bool {
    red_against_today && red_against_default
}

/// F1, F7, F8 to 3,000, F9, F10, F11, F13, F14: red is material.
pub fn material_absolute(red: bool) -> bool {
    red
}
