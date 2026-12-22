//! Story 19.2e (D-855, DW-1916): THE PASS LINES L1 to L14, written before the first run of any candidate of this story and not edited after it.
//! `[CANDIDATE]` `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! The authority is the spec (`spec-19-2e-the-rise-cap-of-d-855-is-measured-before-it-is-built.md`, Boundaries). This file holds only the
//! numbers, the rule sets and the verdict arithmetic. L1, L2, L4 and L5 are Story 19.2d's own functions in `pass_lines.rs` and `candidates.rs`,
//! called unchanged and not restated. Where the spec left a detail open it is fixed HERE, before the first run, and marked "CHOICE".

use crate::attack_cost::MAX_REWIND_DEPTH;
use crate::candidates::{Rule, Tally};
use crate::pass_lines::{DW_NEXT_WAIT_MAX_SECS, TRIGGER_ALLOWANCE_BLOCKS};

// ---------------------------------------------------------------- the rules

pub const CAP_RULES: [Rule; 2] = [Rule::RiseCap(1_010), Rule::RiseCap(1_012)];
pub const ASERT_RULES: [Rule; 2] = [Rule::Asert(3_600), Rule::Asert(14_400)];
pub const ASERT_CAP_RULES: [Rule; 2] = [Rule::AsertCap(3_600, 1_010), Rule::AsertCap(14_400, 1_010)];
pub const CAPLAG_RULES: [Rule; 4] = [Rule::CapLag(1_010, 2), Rule::CapLag(1_010, 4), Rule::CapLag(1_010, 16), Rule::CapLag(1_010, 64)];

/// L6b is judged on these.
pub fn l6b_rules() -> Vec<Rule> {
    CAP_RULES.into_iter().chain(ASERT_RULES).chain(CAPLAG_RULES).collect()
}

/// L8 is judged on these. `r0` is the control of every table.
pub fn l8_rules() -> Vec<Rule> {
    CAP_RULES.into_iter().chain(ASERT_RULES).chain(ASERT_CAP_RULES).chain(CAPLAG_RULES).collect()
}

// ---------------------------------------------------------------- L6b: the trigger against an honest hopper under the SAME rule

/// One attacker's run end against one end of an honest hopper: `(whole run, inside any 24 h)`, blocks beyond the control's plus 4
/// (positive = broken). "At most the control's plus 4" is read literally: no `max(0, control)` as 19.2d's line 6 had.
pub fn l6b_excess(got: &Tally, control: &Tally) -> (f64, f64) {
    (
        got.over_schedule() - (control.over_schedule() + TRIGGER_ALLOWANCE_BLOCKS),
        got.peak_window_surplus - (control.peak_window_surplus + TRIGGER_ALLOWANCE_BLOCKS),
    )
}

/// CHOICE. The honest hopper (`Attack::Hop`) is judged at two ends ("five cycles", "whole run"); an attacker's end has no twin, so it must
/// stay within BOTH (19.2b's "both must hold"). The pool that mines only while cheap has no phase: it is compared with the honest hopper of
/// its drop at each of the four phases and must stay within AT LEAST ONE of them (at both that one's ends). `schedules`: one entry per honest
/// hopper it is compared with, each its ends. Returns `(whole, window)` against the kindest schedule.
/// An attacker who IS the honest hopper (the "hop" rows) is compared with itself at the same end only.
pub fn l6b_row(got: &Tally, schedules: &[Vec<Tally>]) -> (f64, f64) {
    schedules
        .iter()
        .map(|ends| {
            ends.iter().map(|c| l6b_excess(got, c)).fold((f64::NEG_INFINITY, f64::NEG_INFINITY), |a, b| (a.0.max(b.0), a.1.max(b.1)))
        })
        .min_by(|a, b| a.0.max(a.1).total_cmp(&b.0.max(b.1)))
        .expect("a control")
}

pub fn l6b_broken(excess: (f64, f64)) -> bool {
    excess.0 > 1e-6 || excess.1 > 1e-6
}

// ---------------------------------------------------------------- L7: early issuance

/// `MAX_REWIND_DEPTH`, the node's own measure of a day of blocks.
pub const L7_MAX_LEAD_BLOCKS: f64 = MAX_REWIND_DEPTH as f64;
pub const L7_CYCLES: [usize; 3] = [1, 5, 20];

/// The largest lead over schedule at any moment of the run (blocks mined minus elapsed / T).
pub fn l7_passes(peak_lead_blocks: f64) -> bool {
    peak_lead_blocks <= L7_MAX_LEAD_BLOCKS
}

// ---------------------------------------------------------------- L8: long stays (judged by `pass_lines::dw_passes`)

pub const L8_STAYS: [usize; 8] = [600, 700, 800, 1_000, 1_500, 2_000, 2_600, 3_000];

// ---------------------------------------------------------------- L9: early release

pub const L9_SEEDS: u64 = 20;
pub const L9_MIN_STAY: usize = 30;
pub const L9_MAX_STAY: usize = MAX_REWIND_DEPTH as usize;

/// The longest next-block wait over every followed stay.
pub fn l9_passes(worst_wait_secs: f64) -> bool {
    worst_wait_secs <= DW_NEXT_WAIT_MAX_SECS
}

// ---------------------------------------------------------------- L10: the differential (zero differences)

pub const L10_MIN_BLOCKS: usize = 3_000;
pub const L10_MODIFIERS: [u64; 3] = [1, 2, 32];

// ---------------------------------------------------------------- L11: integer ASERT (zero differences)

pub const L11_MIN_GRID: usize = 10_000;
pub const L11_HALF_LIVES: [u64; 3] = [1_800, 3_600, 14_400];
/// The exponent range, in half-lives.
pub const L11_FROM_HALF_LIVES: i128 = -12;
pub const L11_TO_HALF_LIVES: i128 = 24;

// ---------------------------------------------------------------- L12: the genesis anchor (judged by `pass_lines::dr2_passes`)

pub const L12_GAPS: [u64; 4] = [0, 86_400, 30 * 86_400, 365 * 86_400];
/// CHOICE. Each gap is run twice, and both must pass: block 1 stamped true (the gap is in the stamps) and then the DR-2 back-dater; and the
/// DR-2 back-dater from block 1 on, as 19.2d's DR-2 ran. `r0` runs the same way and is the "today's" of the line.
pub const L12_FIRST_BLOCK_TRUE: [bool; 2] = [true, false];

// ---------------------------------------------------------------- L13: two views (zero differences)

pub const L13_MIN_FORKS: usize = 1_000;
pub const L13_MAX_DEPTH: usize = MAX_REWIND_DEPTH as usize;
pub const L13_MAX_DELAY_SECS: u64 = 120;

// ---------------------------------------------------------------- L14: DW-1305

/// D-833's bar: the 60 s target plus 2 %.
pub const L14_MAX_MEAN_SECS: f64 = 61.2;

pub fn l14_passes(mean_block_secs: f64) -> bool {
    mean_block_secs <= L14_MAX_MEAN_SECS
}
