//! Story 19.2d (D-908): THE PASS LINES, written before the first run of any 19.2d candidate and not edited after it. `[CANDIDATE]`
//! `[SIMULATION]`; nothing here changes the node, and nothing clears I-9.
//!
//! The authority is D-908 (`docs/decisions/decision-record.md`). Where D-908 names a line but no number, the number is fixed HERE, with its
//! derivation. This file holds only the numbers, the cells, the attack sets and the verdict arithmetic; the measurements are in
//! `round2.rs`, the tests in `tests/story_19_2d.rs`.

use crate::attack_cost::MAX_REWIND_DEPTH;
use crate::candidates::Attack;
use crate::strategies::{HOP_DROPS, HOP_PHASES};

// ---------------------------------------------------------------- (1) the DW-1912 cells

/// D-908's pool shares 0.90, 0.95 and 0.99, as S1's drops (the pool is `drop - 1` times everyone else).
pub const DW_DROPS: [u32; 3] = [10, 20, 100];
/// D-908's stays, in blocks.
pub const DW_STAYS: [usize; 4] = [90, 150, 300, 600];
/// Withheld chains are also run at the rewind cap itself ("up to the 1,440-block rewind cap").
pub const DW_STAYS_WITHHELD: [usize; 5] = [90, 150, 300, 600, MAX_REWIND_DEPTH as usize];
/// The line: the next honest block waits at most this long. D-908 names the cells and what to measure, not a number. 24 h is the one
/// "the chain is stopped" figure already written before this story (S1's own line, `RESUME_WITHIN_SECS`), and the one D-908's own
/// DW-1912 text counts against ("a wait over 24 h", "77 % gives 24 h").
pub const DW_NEXT_WAIT_MAX_SECS: f64 = 86_400.0;

/// A cell passes only if the next honest block waits at most 24 h AND the undiscounted difficulty never reached `u64::MAX`.
/// `adopted`: whether honest nodes would follow the branch (always true when published; for a withheld one, more work than the honest
/// chain AND at most `MAX_REWIND_DEPTH` honest blocks to rewind). A branch nobody follows harms nobody.
pub fn dw_passes(adopted: bool, next_wait_secs: f64, saturated: bool) -> bool {
    !adopted || (next_wait_secs <= DW_NEXT_WAIT_MAX_SECS && !saturated)
}

// ---------------------------------------------------------------- (2) the fake-lateness attack

/// Shares of the hashrate that lie about time to trigger a discount (parts per 1000).
pub const FAKE_PPT: [u32; 3] = [100, 330, 900];

/// The strategies that fake lateness: a late stamp on the miner's own block, or an earlier stamp on a parent so that the child looks late.
pub fn fake_lateness_attacks() -> Vec<(&'static str, Attack)> {
    let mut v = vec![];
    for ppt in FAKE_PPT {
        v.push(("limit", Attack::Limit { ppt }));
        v.push(("median + 1 then the limit, alternately", Attack::ExtraPair { ppt }));
        v.push(("forges a lagging median", Attack::ExtraForge { ppt }));
        v.push(("limit stamp only on a true-stamped parent", Attack::ExtraStampAhead { ppt }));
    }
    v
}

// ---------------------------------------------------------------- (6) blocks over schedule for a miner who triggers the rule ON PURPOSE

/// REPLACES threshold 2 of Story 19.2b (D-908: replaced, not relaxed). 4 = FTL / T, the most blocks a stamp alone can put a chain ahead
/// (S3's allowance and threshold 1's), and Jean's figure on 19.2b's page: "over-schedule blocks at most today's plus 4".
pub const TRIGGER_ALLOWANCE_BLOCKS: f64 = 4.0;
/// ... also judged inside every window of at most 24 h (the spec's wording). A whole run holds long outages that put the chain far BEHIND
/// schedule and so hide a burst of cheap blocks; the window does not let them. 24 h is `RESUME_WITHIN_SECS`.
pub const TRIGGER_WINDOW_SECS: f64 = 86_400.0;

/// Blocks beyond the whole-run bound `max(0, r0's) + 4` (positive = broken). Threshold 1 of 19.2b, unchanged.
pub fn whole_run_excess(got_over: f64, r0_over: f64) -> f64 {
    got_over - (r0_over.max(0.0) + TRIGGER_ALLOWANCE_BLOCKS)
}

/// Blocks beyond the window bound (positive = broken): the largest surplus over schedule inside any window of at most 24 h, against
/// `r0`'s largest on the same run, plus 4.
pub fn window_excess(got_peak: f64, r0_peak: f64) -> f64 {
    got_peak - (r0_peak + TRIGGER_ALLOWANCE_BLOCKS)
}

/// The deliberate-trigger set. Every rule: the hopping miner on all 16 cells, the pool that waits for the difficulty in force to fall to a
/// half and to a tenth, and the pool that mines only while cheap. A rule that reads the candidate's stamp also (its own gap `gap_targets`):
/// the pool that mines only once the discount is open, at G, 2 G and 10 G, and at G with limit stamps.
pub fn trigger_attacks(gap_targets: Option<u64>) -> Vec<(&'static str, Attack)> {
    let mut v = vec![];
    for drop in HOP_DROPS {
        for phase in HOP_PHASES {
            v.push(("hop", Attack::Hop { drop, phase }));
            v.push(("waits for the difficulty to halve", Attack::ExtraFallInForce { drop, phase, den: 2 }));
            v.push(("waits for a tenth", Attack::ExtraFallInForce { drop, phase, den: 10 }));
            if let Some(g) = gap_targets {
                v.push(("joins at G", Attack::TriggerGap { drop, phase, targets: g }));
                v.push(("joins at 2 G", Attack::ExtraGap { drop, phase, wait_targets: 2 * g, limit_stamp: false }));
                v.push(("joins at 10 G", Attack::ExtraGap { drop, phase, wait_targets: 10 * g, limit_stamp: false }));
                v.push(("joins at G with limit stamps", Attack::ExtraGap { drop, phase, wait_targets: g, limit_stamp: true }));
            }
        }
        v.push(("mines only while cheap", Attack::ExtraSwitcher { drop }));
    }
    v
}

// ---------------------------------------------------------------- (3) fork choice by cumulative work (rules that read the candidate stamp)

/// (3a) A block that records a discounted difficulty against a full-work rival: ONE rival block at the fork height carrying the
/// undiscounted target may outweigh at most this many honest blocks. Today it outweighs none. Any rule that discounts the first block
/// cannot do better than 1 (that block records less than the rival), so a line of 0 would be failed by construction, the fault of the old
/// threshold 2; 1 judges whether discounted blocks STACK under one full block.
pub const FC_MAX_DISPLACED: usize = 1;

/// (3b) A chain of discounted blocks against an honest chain: cumulative work credited per hash spent, at most this multiple of the same
/// strategy's under `r0` (D-833's 2 %). More would let a minority out-work an honest chain with fewer hashes.
pub const FC_WORK_PER_HASH_BAR: f64 = 1.02;
pub const FC_SHARES_PPT: [u32; 2] = [100, 330];
/// Blocks of one private branch, one seed; the five seeds are pooled.
pub const FC_BRANCH_BLOCKS: usize = 4_000;

pub fn fc_displaced_passes(displaced: usize) -> bool {
    displaced <= FC_MAX_DISPLACED
}

pub fn fc_work_passes(got_per_hash: f64, r0_per_hash: f64) -> bool {
    got_per_hash <= FC_WORK_PER_HASH_BAR * r0_per_hash
}

// ---------------------------------------------------------------- (4) back-dating re-tested

/// D-905 question 2 accepted what back-dating takes TODAY. Both must hold on every cell of S3: the back-dater's gain over his own true
/// stamps is at most `r0`'s + 4 (19.2b's S3 line), and the blocks he takes in all are at most `r0`'s back-dater's + 4 (a rule must not
/// hand out more by another road, e.g. by owing true stampers the whole gap too).
pub fn backdate_passes(gain: i64, r0_gain: i64, blocks: usize, r0_blocks: usize) -> bool {
    gain <= r0_gain + 4 && blocks <= r0_blocks + 4
}

/// DR-2 (back-dating from genesis): first-hour blocks and blocks to catch up at most `r0`'s + 4 (19.2b's L1 line).
pub fn dr2_passes(first_hour: usize, r0_first_hour: usize, total: usize, r0_total: usize) -> bool {
    first_hour <= r0_first_hour + 4 && total <= r0_total + 4
}

// ---------------------------------------------------------------- (5) no regression on an earlier table

// L1 to L4 and S2 to S8: `candidates::worse_than_today`, 19.2b's lines, unchanged and not restated here.

/// S1 (all 16 cells, exact solves): neither the first block nor the longest outage is more than 2 % longer than `r0`'s.
pub const S1_BAR: f64 = 1.02;

pub fn s1_passes(got_secs: f64, r0_secs: f64) -> bool {
    got_secs <= S1_BAR * r0_secs
}
