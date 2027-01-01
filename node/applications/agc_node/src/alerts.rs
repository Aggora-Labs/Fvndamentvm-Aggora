// Copyright 2026. The AggoraCoin Project
//
// ⭐ **Story 16.20: five alerts that tell failures apart** - `no_peers`, `stale`, `cannot_follow`, `pruned_history`, `verifier_fault`. The predicates, the signals and the
// written responses are in `docs/operations/incident-runbook.md` section 1; this file is what that table is built to.
// ⭐ **Story 20.25 (D-834, AGC-09): four more, so that an eclipse is loud** - `no_outbound`, `range_concentrated`, `work_not_arriving` (DW-1058) and `gate_held`. Their lines
// are in `docs/operations/eclipse-runbook.md` section 4. Each is a view of node-local state through the SAME tracker, channel, de-duplication and clearing; none bans, drops or decides.
// ⭐ **DW-632: one more** - `other_history`: a peer holds a proven chain that parts from ours deeper than this node can follow, and the node itself reads `healthy`.
//
// ⭐ **Story 27.9 (DW-1248): `clock_wrong`** - this computer's clock against the stamps of the blocks that arrive (`node_clock.rs`).
//
// ⭐ `blocks_slow`: blocks arrive far too slowly over a long window, whatever the peers claim. It sees what `stale` and `work_not_arriving` cannot: whoever holds
// every connection claims no more work and lets one block through just before `stale` would be raised.
//
// `other_chain_claimed` and `no_way_back_soon`: a peer this node chose says it is on another chain, and claims more work for it than the peer this node syncs from
// (`other_chain.rs`). One alert in two levels: the second when few blocks are left before this node could no longer go back. Both repeat a claim that nobody has checked.
//
// - [`classify`] is PURE: signals in, the set of raised alerts out, with the suppression rules (`no_peers` and `cannot_follow` each suppress
//   `stale`: a more specific cause is named instead; `pruned_history` does not, D-825, because a peer can cause it for free). `blocks_slow` says the least, so
//   every alert that already explains a slow tip suppresses it. It reads no clock and no global.
// - [`Tracker`] holds the raw observations, turns them into [`Signals`] at a given instant, and records TRANSITIONS: one `AGC_ALERT raise <name>` or
//   `AGC_ALERT clear <name>` line per transition, never one per poll and never a peer's text (Story 13.12).
// - [`Alerts`] wraps a tracker in a mutex and a monotonic clock; [`global`] is the node's one. The sampler ([`spawn_sampler`]) feeds it the peer count, the tip and
//   the health every [`SAMPLE_EVERY`]; the peer sync feeds it a pruned refusal and a served block; the mempool's report-only verifier-fault counter is sampled.
//
// ⛔ **An alert is an observation, never an action.** Nothing here bans a peer, drops a connection, changes sync, stops the node or alters relay, and nothing in the
// node reads an alert back into a decision (`story_16_20_no_decision_reads_an_alert` greps for it). `poisoned` and `unavailable` health are reported verbatim beside the
// alerts and are never folded into one of the five. A stalled chain-model thread ends the process (`chain_model_watchdog.rs`): that exit is its own signal.
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use log::*;
use serde::{Deserialize, Serialize};
use tari_core::chain_storage::chain_model_driver::ChainModelDriver;
use tari_shutdown::ShutdownSignal;
use tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME;

use crate::node_clock::{self, ClockError, ClockWatch};

const LOG_TARGET: &str = "agc::alerts";

/// How often the sampler reads the peer count, the tip and the health.
pub const SAMPLE_EVERY: Duration = Duration::from_secs(5);

/// `no_peers`: zero active connections for at least this long (seconds).
pub const ALERT_NO_PEERS_SECS: u64 = 60;

/// `stale`: the tip unchanged for at least this many target block intervals (the interval is `AGC_TARGET_BLOCK_TIME`, read from the code, never hard-coded here).
pub const ALERT_STALE_BLOCKS: u64 = 10;

/// `stale`'s threshold in seconds.
pub const ALERT_STALE_SECS: u64 = ALERT_STALE_BLOCKS * AGC_TARGET_BLOCK_TIME;

/// `pruned_history`: a pruned refusal counts for this long (seconds) unless a peer has served blocks since.
pub const ALERT_PRUNED_WINDOW_SECS: u64 = 300;

/// `verifier_fault`: a fault counts for this long (seconds).
pub const ALERT_VERIFIER_WINDOW_SECS: u64 = 600;

/// `no_outbound` (Story 20.25): connections exist, but none was dialled by this node, for at least this long (seconds): twice [`ALERT_NO_PEERS_SECS`], so a node that has just
/// started has had two minutes (its start-up grace: the clock starts at the first sample) to dial its pool.
pub const ALERT_NO_OUTBOUND_SECS: u64 = 2 * ALERT_NO_PEERS_SECS;

/// `range_concentrated` (Story 20.25): at least this many outbound peers must be connected before the share of one address range is judged (one peer is always "all of it").
pub const ALERT_RANGE_MIN_OUTBOUND: usize = 2;

/// `work_not_arriving` (Story 20.25, DW-1058): the window is `N` = this many target block intervals (`N` x `AGC_TARGET_BLOCK_TIME` = 1,200 s at the 60 s target).
pub const ALERT_RATE_WINDOW_BLOCKS: u64 = 20;

/// `work_not_arriving`: the window's length in seconds.
pub const ALERT_RATE_WINDOW_SECS: u64 = ALERT_RATE_WINDOW_BLOCKS * AGC_TARGET_BLOCK_TIME;

/// `work_not_arriving`: fewer than `N / ALERT_RATE_DIVISOR` blocks gained in the window is "far below N" (a quarter: 5 of the 20 expected; an honest chain gains fewer than 5
/// in 20 intervals with probability about 1.7e-5, about 2 in 100,000 (P(X<=4) for a Poisson mean of 20; block arrival is only approximately Poisson), while an eclipser feeding one block per 600 s gains 2).
pub const ALERT_RATE_DIVISOR: u64 = 4;

/// `blocks_slow`: the window is this many target block intervals (1,620 s at the 60 s target). The limit is the one the other rate alerts use: fewer than
/// `1 / ALERT_RATE_DIVISOR` of the expected blocks, here fewer than 7 of 27.
///
/// Why 27. An honest network finds blocks as a Poisson process, one per target interval. The window slides, so windows that overlap count too. The alarm turns
/// on when a block leaves the window and only 6 others are left in it. For a Poisson process that happens `P(Poisson(n) = 6)` times per interval (the other
/// blocks do not depend on the one that leaves). A year has 525,960 intervals. So the false alarms in a year are `525,960 x e^-n x n^6 / 6!`: 1.15 for n = 26,
/// 0.53 for n = 27. 27 is the smallest window that stays below one a year with this limit (every longer one does too). A simulation of 2,000 years sampled
/// every [`SAMPLE_EVERY`] gave 0.49 and 1.12. Real block arrival is only approximately Poisson, because the difficulty follows the hash rate with a delay.
///
/// What it catches: one block every 599 s gives at most 3 in the window. Whoever wants to keep it quiet has to let 7 through every 27 minutes.
pub const ALERT_SLOW_WINDOW_BLOCKS: u64 = 27;

/// `blocks_slow`: the window's length in seconds. It is the longest window the tip's gains are kept for.
pub const ALERT_SLOW_WINDOW_SECS: u64 = ALERT_SLOW_WINDOW_BLOCKS * AGC_TARGET_BLOCK_TIME;

/// `work_not_arriving`: a peer's claim of more work counts as current for this long after it was last seen (seconds): two target intervals, a few polls (`POLL_INTERVAL` is 2 s).
pub const ALERT_CLAIM_FRESH_SECS: u64 = 2 * AGC_TARGET_BLOCK_TIME;

/// `gate_held`: polls turned away by the sync gate (counter `sync.gate_busy`) without a pause longer than [`ALERT_GATE_RUN_GAP_SECS`], while the tip gained blocks at far
/// below the target rate (fewer than a quarter of one per target interval, the rate rule of `work_not_arriving`, so one dripped block does not silence it), for at
/// least this long (seconds): 5 target intervals.
pub const ALERT_GATE_HELD_SECS: u64 = 5 * AGC_TARGET_BLOCK_TIME;

/// `gate_held`: the longest pause in the turned-away polls that still counts as one unbroken run (seconds).
pub const ALERT_GATE_RUN_GAP_SECS: u64 = 30;

/// `other_history`: a peer whose proven chain parts from ours deeper than this node will follow counts for this long after it was last met (seconds).
pub const ALERT_OTHER_HISTORY_SECS: u64 = 5 * AGC_TARGET_BLOCK_TIME;

/// `other_chain_claimed`, `no_way_back_soon`: what a peer said of its chain counts for this long (seconds). Nothing ends it sooner, so a peer that changes its answer
/// costs one line to raise and one to clear in that time, and not two at every question.
pub const ALERT_OTHER_CHAIN_SECS: u64 = 10 * AGC_TARGET_BLOCK_TIME;

/// The blocks a node can go back.
pub const WAY_BACK_BLOCKS: u64 = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;

/// `no_way_back_soon`: this many blocks past the point where the chains part. A quarter of the way back is left, six hours of blocks at the target interval.
pub const ALERT_NO_WAY_BACK_BLOCKS: u64 = WAY_BACK_BLOCKS / 4 * 3;

/// The alerts. Declaration order is the order the route lists them in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Alert {
    NoPeers,
    Stale,
    CannotFollow,
    PrunedHistory,
    VerifierFault,
    /// Story 20.25.
    NoOutbound,
    /// Story 20.25.
    RangeConcentrated,
    /// Story 20.25 (DW-1058).
    WorkNotArriving,
    /// Story 20.25.
    GateHeld,
    /// DW-632: a peer holds a chain with another history, deeper than this node can rewind, while the node itself reads healthy.
    OtherHistory,
    /// Story 27.9 (DW-1248).
    ClockWrong,
    /// Blocks arrive far too slowly over a long window, and no more specific alert says why.
    BlocksSlow,
    /// A chosen peer says it is on another chain than the one this node follows, with more work. Not proven.
    OtherChainClaimed,
    /// The same, and this node is close to the last block from which it can go back.
    NoWayBackSoon,
}

impl Alert {
    pub const ALL: [Alert; 14] = [
        Alert::NoPeers,
        Alert::Stale,
        Alert::CannotFollow,
        Alert::PrunedHistory,
        Alert::VerifierFault,
        Alert::NoOutbound,
        Alert::RangeConcentrated,
        Alert::WorkNotArriving,
        Alert::GateHeld,
        Alert::OtherHistory,
        Alert::ClockWrong,
        Alert::BlocksSlow,
        Alert::OtherChainClaimed,
        Alert::NoWayBackSoon,
    ];

    /// The stable name a scraper matches on (the log token and the route's `name`).
    pub const fn name(self) -> &'static str {
        match self {
            Alert::NoPeers => "no_peers",
            Alert::Stale => "stale",
            Alert::CannotFollow => "cannot_follow",
            Alert::PrunedHistory => "pruned_history",
            Alert::VerifierFault => "verifier_fault",
            Alert::NoOutbound => "no_outbound",
            Alert::RangeConcentrated => "range_concentrated",
            Alert::WorkNotArriving => "work_not_arriving",
            Alert::GateHeld => "gate_held",
            Alert::OtherHistory => "other_history",
            Alert::ClockWrong => "clock_wrong",
            Alert::BlocksSlow => "blocks_slow",
            Alert::OtherChainClaimed => "other_chain_claimed",
            Alert::NoWayBackSoon => "no_way_back_soon",
        }
    }
}

/// The driver's health, by kind. Only `Stuck` feeds an alert; the others are reported verbatim and raise none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HealthKind {
    Healthy,
    Stuck,
    Poisoned,
    Unavailable,
    /// A legacy node (no chain model), or nothing sampled yet.
    Unknown,
}

impl HealthKind {
    /// The kind of a health string as `/get_agc_tip` writes it.
    pub fn of_text(text: &str) -> HealthKind {
        if text == "healthy" {
            HealthKind::Healthy
        } else if text.starts_with("stuck:") {
            HealthKind::Stuck
        } else if text.starts_with("poisoned:") {
            HealthKind::Poisoned
        } else if text.starts_with("unavailable:") {
            HealthKind::Unavailable
        } else {
            HealthKind::Unknown
        }
    }
}

/// What the classifier reads. Every time is seconds on one monotonic clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Signals {
    pub now: u64,
    /// `None` before the first sample.
    pub peers: Option<usize>,
    /// When the peer count last became zero (`Some` iff it is zero now).
    pub peers_zero_since: Option<u64>,
    /// When the tip last changed (`None` while the node has no tip).
    pub tip_changed_at: Option<u64>,
    /// Story 17.25: while the tip is the genesis, how many wall-clock seconds have passed since the genesis stamp: `0` while the stamp (the launch)
    /// is still ahead of the clock. `None` for any other tip, or when no stamp was given.
    pub since_genesis_stamp: Option<u64>,
    pub health: HealthKind,
    pub last_pruned_refusal: Option<u64>,
    pub last_served: Option<u64>,
    pub last_verifier_fault: Option<u64>,
    /// Story 20.25: how many connections this node dialled (`None` before the first read of the connection list).
    pub outbound: Option<usize>,
    /// When the outbound count last became zero (`Some` iff it is zero now; the first sample counts).
    pub outbound_zero_since: Option<u64>,
    /// The address range holding the most outbound peers, and how many (`None` when no outbound peer has a range: loopback, exempt, no list).
    pub top_range: Option<(String, usize)>,
    /// Blocks the tip gained in the last [`ALERT_RATE_WINDOW_SECS`].
    pub gained_in_window: u64,
    /// How long the tracker has watched the tip (the rate is not judged before a whole window).
    pub watched_for: u64,
    /// Blocks the tip gained in the last [`ALERT_SLOW_WINDOW_SECS`].
    pub gained_in_slow_window: u64,
    /// How long the tip has been watched above the genesis (`0` while it is the genesis): waiting for the launch is not a slow chain.
    pub watched_above_genesis_for: u64,
    /// When a peer was last seen claiming more work than ours.
    pub last_claim_more_work: Option<u64>,
    /// When the current unbroken run of gate-turned-away polls began (`None` when there is none).
    pub gate_run_since: Option<u64>,
    /// Blocks the tip gained during that run (at most the last [`ALERT_RATE_WINDOW_SECS`] of it).
    pub gained_in_run: u64,
    /// When a peer was last met whose chain, its proof of work checked, parts from ours deeper than this node will follow.
    pub last_other_history: Option<u64>,
    /// Story 27.9: what the arriving blocks say of this computer's clock, `None` while it looks right or too little has been seen.
    pub clock: Option<ClockError>,
    /// The most blocks this node is past a point where a chosen peer says their chains part (`None`: no peer says so now).
    pub past_parting: Option<u64>,
}

fn within(now: u64, at: Option<u64>, window: u64) -> bool {
    at.is_some_and(|t| now.saturating_sub(t) <= window)
}

/// ⭐ **The classifier: pure.** The set of raised alerts, in declaration order.
pub fn classify(s: &Signals) -> Vec<Alert> {
    let no_peers = s.peers == Some(0) && s.peers_zero_since.is_some_and(|t| s.now.saturating_sub(t) >= ALERT_NO_PEERS_SECS);
    let cannot_follow = s.health == HealthKind::Stuck;
    // Pruned: a refusal inside the window and neither a served sync nor ANY tip advance since it (D-825, Jean: a refusal costs a lying peer no work,
    // and blocks that arrive by relay push never pass through a sync, so a tip advance by any path must clear it).
    let pruned = within(s.now, s.last_pruned_refusal, ALERT_PRUNED_WINDOW_SECS)
        && !matches!((s.last_served, s.last_pruned_refusal), (Some(served), Some(refused)) if served >= refused)
        && !matches!((s.tip_changed_at, s.last_pruned_refusal), (Some(moved), Some(refused)) if moved >= refused);
    let verifier = within(s.now, s.last_verifier_fault, ALERT_VERIFIER_WINDOW_SECS);
    // Story 17.25: before the launch a quiet genesis tip is expected (a block 1 is accepted only from the future-time limit before the stamp),
    // so at the genesis `stale` waits until the threshold has passed since the genesis stamp too.
    let launch_waited = s.since_genesis_stamp.is_none_or(|t| t >= ALERT_STALE_SECS);
    // Stale: at least one peer, healthy, a tip that has not moved; a more specific cause suppresses it.
    let stale = launch_waited
        && s.peers.is_some_and(|n| n >= 1)
        && s.health == HealthKind::Healthy
        && s.tip_changed_at.is_some_and(|t| s.now.saturating_sub(t) >= ALERT_STALE_SECS)
        && !no_peers
        && !cannot_follow;
    // ⛔ `pruned` does NOT suppress `stale` (D-825): a refusal is free to cause, so a stalled node would hide behind it.
    // Story 20.25. `no_outbound`: connections exist (else `no_peers` is the more specific cause) and this node dialled none of them for the grace period.
    let no_outbound = s.outbound == Some(0)
        && !no_peers
        && s.outbound_zero_since.is_some_and(|t| s.now.saturating_sub(t) >= ALERT_NO_OUTBOUND_SECS);
    // `range_concentrated`: one address range holds MORE than half of the connected outbound peers (loopback and exempt ranges have none, so a test network is never judged).
    let range_concentrated = match (&s.top_range, s.outbound) {
        (Some((_, held)), Some(total)) => total >= ALERT_RANGE_MIN_OUTBOUND && held * 2 > total,
        _ => false,
    };
    // `work_not_arriving` (DW-1058): RATE-based, so that one dripped block does not silence it. A peer claimed more work than ours a moment ago, a whole window has been
    // watched, and the tip gained fewer than N/4 blocks in the last N = 20 target intervals. Suppressed like `stale`.
    let work_not_arriving = s.watched_for >= ALERT_RATE_WINDOW_SECS
        && within(s.now, s.last_claim_more_work, ALERT_CLAIM_FRESH_SECS)
        && s.gained_in_window * ALERT_RATE_DIVISOR < ALERT_RATE_WINDOW_BLOCKS
        && s.peers.is_some_and(|n| n >= 1)
        && s.health == HealthKind::Healthy
        && !no_peers
        && !cannot_follow;
    // `gate_held`: polls have been turned away by the sync gate in one unbroken run of at least ALERT_GATE_HELD_SECS (the span capped at the rate window) and the tip gained
    // fewer than a quarter of a block per target interval over it (the rate rule, so a dripped block does not silence it).
    // RATE-based like `work_not_arriving` (Vikram, Story 20.25: a holder that drips one block must not silence it): fewer than a quarter of one block per target interval.
    let gate_held = s.gate_run_since.is_some_and(|since| {
        let span = s.now.saturating_sub(since).min(ALERT_RATE_WINDOW_SECS);
        span >= ALERT_GATE_HELD_SECS && s.gained_in_run * ALERT_RATE_DIVISOR * AGC_TARGET_BLOCK_TIME < span
    });
    // `other_history` (DW-632): two proven chains exist and this node cannot move between them. It cannot tell which one the network is on, so it says so and suppresses
    // nothing: a peer with enough work behind its headers can raise it on a healthy node. A tip that moves does not clear it: a node on a false chain is fed blocks too.
    // `cannot_follow` is the more specific word for the same split.
    let other_history = within(s.now, s.last_other_history, ALERT_OTHER_HISTORY_SECS) && !cannot_follow;
    // `blocks_slow`: the same rate rule over a longer window and with no claim needed, so it also sees whoever holds every connection. A node that catches up
    // gains many blocks and is far above the limit. It says the least about the cause, so any alert that already explains a slow tip is named instead.
    let blocks_slow = s.watched_above_genesis_for >= ALERT_SLOW_WINDOW_SECS
        && s.gained_in_slow_window * ALERT_RATE_DIVISOR < ALERT_SLOW_WINDOW_BLOCKS
        && s.peers.is_some_and(|n| n >= 1)
        && s.health == HealthKind::Healthy
        && !no_peers
        && !cannot_follow
        && !stale
        && !work_not_arriving
        && !gate_held;
    // The first level stays beside the second, so the log never reads as if the trouble had passed. `cannot_follow` is the engine's own word for the same split.
    let past_parting = s.past_parting.filter(|_| !cannot_follow);
    let mut out = Vec::new();
    for (alert, raised) in [
        (Alert::NoPeers, no_peers),
        (Alert::Stale, stale),
        (Alert::CannotFollow, cannot_follow),
        (Alert::PrunedHistory, pruned),
        (Alert::VerifierFault, verifier),
        (Alert::NoOutbound, no_outbound),
        (Alert::RangeConcentrated, range_concentrated),
        (Alert::WorkNotArriving, work_not_arriving),
        (Alert::GateHeld, gate_held),
        (Alert::OtherHistory, other_history),
        (Alert::ClockWrong, s.clock.is_some()),
        (Alert::BlocksSlow, blocks_slow),
        (Alert::OtherChainClaimed, past_parting.is_some()),
        (Alert::NoWayBackSoon, past_parting.is_some_and(|past| past >= ALERT_NO_WAY_BACK_BLOCKS)),
    ] {
        if raised {
            out.push(alert);
        }
    }
    out
}

/// One raised alert, as the route shows it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AlertView {
    pub name: String,
    pub since_unix: u64,
    pub detail: String,
}

/// The route's body.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct AlertsReport {
    pub alerts: Vec<AlertView>,
    /// As `/get_agc_tip` writes it: `healthy`, `stuck: ..`, `poisoned: ..`, `unavailable: ..`; reported verbatim, never folded into an alert.
    pub health: String,
}

/// What a chosen peer last said of its chain.
#[derive(Debug)]
struct OtherChain {
    at: u64,
    named: bool,
    /// The last block both chains have, or, if not `exact`, a block the peer already lacks.
    height: u64,
    exact: bool,
}

/// The observations and the raised set. Pure of the clock: every method is given the instant.
#[derive(Debug)]
pub struct Tracker {
    genesis_stamp: Option<u64>,
    /// The wall clock at the last [`Tracker::evaluate`] (read only against `genesis_stamp`).
    wall_unix: u64,
    peers: Option<usize>,
    peers_zero_since: Option<u64>,
    tip: Option<(u64, String)>,
    tip_changed_at: Option<u64>,
    health: HealthKind,
    health_text: String,
    last_pruned_refusal: Option<u64>,
    last_served: Option<u64>,
    verifier_faults_seen: Option<u64>,
    last_verifier_fault: Option<u64>,
    // Story 20.25.
    outbound: Option<usize>,
    outbound_zero_since: Option<u64>,
    top_range: Option<(String, usize)>,
    /// When the tip was first read (the rate is judged only after a whole window).
    first_tip_read: Option<u64>,
    /// When a tip above the genesis was first read.
    first_block_read: Option<u64>,
    /// `(when, blocks)` for each rise of the tip's height, kept for [`ALERT_SLOW_WINDOW_SECS`]. Bounded: one sample adds at most one entry and the samples are
    /// [`SAMPLE_EVERY`] apart, so there are at most 324.
    gains: Vec<(u64, u64)>,
    /// The highest tip height read so far (a gain is only a height above it).
    tip_high: Option<u64>,
    last_claim_more_work: Option<u64>,
    gate_busy_seen: Option<u64>,
    gate_last_busy: Option<u64>,
    gate_run_since: Option<u64>,
    last_other_history: Option<u64>,
    clock: ClockWatch,
    /// By peer. Only peers this node dialled or its operator named are asked, and an entry goes after [`ALERT_OTHER_CHAIN_SECS`].
    other_chains: BTreeMap<String, OtherChain>,
    raised: BTreeMap<Alert, (u64, String)>,
}

impl Default for Tracker {
    fn default() -> Self {
        Tracker::new()
    }
}

impl Tracker {
    pub fn new() -> Tracker {
        Tracker {
            genesis_stamp: None,
            wall_unix: 0,
            peers: None,
            peers_zero_since: None,
            tip: None,
            tip_changed_at: None,
            health: HealthKind::Unknown,
            health_text: "unavailable: no sample yet".into(),
            last_pruned_refusal: None,
            last_served: None,
            // The counter is process-global and starts at 0 with the process, so a fault met before the first sample is a fault, not a baseline.
            verifier_faults_seen: Some(0),
            last_verifier_fault: None,
            outbound: None,
            outbound_zero_since: None,
            top_range: None,
            first_tip_read: None,
            first_block_read: None,
            gains: Vec::new(),
            tip_high: None,
            last_claim_more_work: None,
            gate_busy_seen: None,
            gate_last_busy: None,
            gate_run_since: None,
            last_other_history: None,
            clock: ClockWatch::default(),
            other_chains: BTreeMap::new(),
            raised: BTreeMap::new(),
        }
    }

    /// The Unix time this network's genesis is stamped with (the launch instant). Without it the classifier never reads a wall clock.
    pub fn set_genesis_stamp(&mut self, unix: u64) {
        self.genesis_stamp = Some(unix);
    }

    pub fn observe_peers(&mut self, now: u64, count: usize) {
        if count == 0 {
            if self.peers_zero_since.is_none() {
                self.peers_zero_since = Some(now);
            }
        } else {
            self.peers_zero_since = None;
        }
        self.peers = Some(count);
    }

    /// `tip` is `(height, hash)`, `None` while the node has no tip; `health_text` is `/get_agc_tip`'s `health`.
    pub fn observe_tip(&mut self, now: u64, tip: Option<(u64, String)>, health_text: &str) {
        self.first_tip_read.get_or_insert(now);
        // Story 20.25: blocks gained are heights ABOVE the high-water mark seen so far (a catch-up counts every block it applied); a reorg down and back up
        // gains none, so churn cannot silence `work_not_arriving` or `gate_held`.
        if let Some((after, _)) = &tip {
            if *after > 0 {
                self.first_block_read.get_or_insert(now);
            }
            match self.tip_high {
                None => self.tip_high = Some(*after),
                Some(high) if *after > high => {
                    self.gains.push((now, after - high));
                    self.tip_high = Some(*after);
                },
                _ => {},
            }
        }
        // Entries dated in the future (a backward step of the clock) are dropped too, so they cannot inflate the count.
        self.gains.retain(|(at, _)| *at <= now && now.saturating_sub(*at) < ALERT_SLOW_WINDOW_SECS);
        if tip != self.tip {
            self.tip_changed_at = tip.as_ref().map(|_| now);
            self.tip = tip;
        } else if self.tip.is_some() && self.tip_changed_at.is_none() {
            self.tip_changed_at = Some(now);
        }
        self.health = HealthKind::of_text(health_text);
        self.health_text = health_text.to_string();
    }

    /// The tip could not be read this time (a driver error or a join error): update the health text only and leave the tip and `tip_changed_at`
    /// untouched, so a transient read failure neither hides a real `stale` nor restarts its clock.
    pub fn observe_health_only(&mut self, health_text: &str) {
        self.health = HealthKind::of_text(health_text);
        self.health_text = health_text.to_string();
    }

    /// Story 20.25: the connection list as the sampler read it: how many connections this node dialled, and the address range holding the most of them
    /// (`top_range`: its label and its count; `None` when no outbound peer has a range).
    pub fn observe_outbound(&mut self, now: u64, outbound: usize, top_range: Option<(String, usize)>) {
        if outbound == 0 {
            if self.outbound_zero_since.is_none() {
                self.outbound_zero_since = Some(now);
            }
        } else {
            self.outbound_zero_since = None;
        }
        self.outbound = Some(outbound);
        self.top_range = top_range;
    }

    /// Story 20.25: the connection list could not be read: forget the outbound count and range, so no stale number raises or holds an alert.
    pub fn forget_outbound(&mut self) {
        self.outbound = None;
        self.top_range = None;
        // a read gap must not carry the no_outbound grace clock: it starts over at the next good read
        self.outbound_zero_since = None;
    }

    /// Story 20.25: a peer claimed more work than ours (not verified: any peer's claim counts, a boxed liar's too).
    pub fn note_claim_more_work(&mut self, now: u64) {
        self.last_claim_more_work = Some(now);
    }

    /// Story 20.25: the cumulative `sync.gate_busy` counter of the drop table. A rise is a poll the gate turned away; rises with no pause over
    /// [`ALERT_GATE_RUN_GAP_SECS`] are one run.
    pub fn observe_gate_busy(&mut self, now: u64, count: u64) {
        if self.gate_busy_seen.is_some_and(|seen| count > seen) || (self.gate_busy_seen.is_none() && count > 0) {
            if self.gate_last_busy.is_none_or(|last| now.saturating_sub(last) > ALERT_GATE_RUN_GAP_SECS) {
                self.gate_run_since = Some(now);
            }
            self.gate_last_busy = Some(now);
        }
        self.gate_busy_seen = Some(count);
        if self.gate_last_busy.is_some_and(|last| now.saturating_sub(last) > ALERT_GATE_RUN_GAP_SECS) {
            self.gate_run_since = None;
        }
    }

    /// DW-632: a peer's chain, its proof of work checked, parts from ours deeper than this node will follow.
    pub fn note_other_history(&mut self, now: u64) {
        self.last_other_history = Some(now);
    }

    /// A chosen peer says its chain leaves ours at `height`, and claims more work for it than the peer this node syncs from.
    pub fn note_other_chain(&mut self, now: u64, peer: String, named: bool, height: u64, exact: bool) {
        self.other_chains.retain(|_, c| within(now, Some(c.at), ALERT_OTHER_CHAIN_SECS));
        self.other_chains.insert(peer, OtherChain { at: now, named, height, exact });
    }

    /// The peers whose word still counts and how many blocks this node is past the parting: those the operator named first, then the longest way first.
    fn partings(&self, now: u64) -> Vec<(&str, &OtherChain, u64)> {
        let tip = self.tip.as_ref().map_or(0, |t| t.0);
        let fresh = self.other_chains.iter().filter(|(_, c)| within(now, Some(c.at), ALERT_OTHER_CHAIN_SECS) && tip > c.height);
        let mut all: Vec<_> = fresh.map(|(peer, c)| (peer.as_str(), c, tip - c.height)).collect();
        all.sort_by_key(|(_, c, past)| (!c.named, std::cmp::Reverse(*past)));
        all
    }

    /// Story 27.9: a new tip block, its stamp, and whether this node's miner made it.
    pub fn observe_block(&mut self, now: u64, now_unix: u64, stamp: u64, own: bool) {
        self.clock.observe(now, now_unix, stamp, own);
    }

    /// A peer answered a block request with a pruned refusal.
    pub fn note_pruned_refusal(&mut self, now: u64) {
        self.last_pruned_refusal = Some(now);
    }

    /// A peer served blocks this node applied.
    pub fn note_served(&mut self, now: u64) {
        self.last_served = Some(now);
    }

    /// The mempool's cumulative verifier-fault counter (process-global, 0 at start): any rise since the last sample, the first included, is a fault now.
    pub fn observe_verifier_faults(&mut self, now: u64, count: u64) {
        match self.verifier_faults_seen {
            Some(seen) if count > seen => self.last_verifier_fault = Some(now),
            _ => {},
        }
        self.verifier_faults_seen = Some(count);
    }

    /// Blocks the tip gained in the last `window` seconds (`window` is at most [`ALERT_SLOW_WINDOW_SECS`]).
    fn gained_in(&self, now: u64, window: u64) -> u64 {
        self.gains.iter().filter(|(at, _)| now.saturating_sub(*at) < window).map(|(_, n)| *n).sum()
    }

    pub fn signals(&self, now: u64) -> Signals {
        Signals {
            now,
            peers: self.peers,
            peers_zero_since: self.peers_zero_since,
            tip_changed_at: self.tip_changed_at,
            since_genesis_stamp: match (&self.tip, self.genesis_stamp) {
                // Saturating: the stamp may be ahead of the clock.
                (Some((0, _)), Some(stamp)) => Some(self.wall_unix.saturating_sub(stamp)),
                _ => None,
            },
            health: self.health,
            last_pruned_refusal: self.last_pruned_refusal,
            last_served: self.last_served,
            last_verifier_fault: self.last_verifier_fault,
            outbound: self.outbound,
            outbound_zero_since: self.outbound_zero_since,
            top_range: self.top_range.clone(),
            gained_in_window: self.gained_in(now, ALERT_RATE_WINDOW_SECS),
            watched_for: self.first_tip_read.map_or(0, |first| now.saturating_sub(first)),
            gained_in_slow_window: self.gained_in(now, ALERT_SLOW_WINDOW_SECS),
            watched_above_genesis_for: self.first_block_read.map_or(0, |first| now.saturating_sub(first)),
            last_claim_more_work: self.last_claim_more_work,
            gate_run_since: self.gate_run_since,
            last_other_history: self.last_other_history,
            clock: self.clock.verdict(),
            past_parting: self.partings(now).iter().map(|(_, _, past)| *past).max(),
            gained_in_run: self.gate_run_since.map_or(0, |since| {
                let from = since.max(now.saturating_sub(ALERT_RATE_WINDOW_SECS));
                self.gains.iter().filter(|(at, _)| *at >= from).map(|(_, n)| *n).sum()
            }),
        }
    }

    fn detail(&self, alert: Alert, now: u64) -> String {
        match alert {
            Alert::NoPeers => format!("no active connection for {} s", now.saturating_sub(self.peers_zero_since.unwrap_or(now))),
            Alert::Stale => format!(
                "tip height {} unchanged for {} s ({ALERT_STALE_BLOCKS} target intervals of {AGC_TARGET_BLOCK_TIME} s)",
                self.tip.as_ref().map_or(0, |t| t.0),
                now.saturating_sub(self.tip_changed_at.unwrap_or(now))
            ),
            Alert::CannotFollow => "the chain model reports stuck; see health".to_string(),
            Alert::PrunedHistory => "peers refused the missing blocks as pruned and none has served them since".to_string(),
            Alert::VerifierFault => format!("a verifier fault was counted in the last {ALERT_VERIFIER_WINDOW_SECS} s"),
            Alert::NoOutbound => format!(
                "connections are held but this node dialled none for {} s (a node that only hears those who dial it is the first sign of an eclipse; it is not proof of one)",
                now.saturating_sub(self.outbound_zero_since.unwrap_or(now))
            ),
            Alert::RangeConcentrated => {
                let (range, held) = self.top_range.clone().unwrap_or_default();
                format!("address range {range} holds {held} of {} outbound peers (more than half)", self.outbound.unwrap_or(0))
            },
            Alert::WorkNotArriving => format!(
                "a peer claims more work than this node has and the tip gained {} block(s) in {ALERT_RATE_WINDOW_BLOCKS} target intervals ({ALERT_RATE_WINDOW_SECS} s; fewer than {} is far below the {ALERT_RATE_WINDOW_BLOCKS} expected)",
                self.gained_in(now, ALERT_RATE_WINDOW_SECS),
                ALERT_RATE_WINDOW_BLOCKS / ALERT_RATE_DIVISOR
            ),
            Alert::GateHeld => format!(
                "the sync gate has turned polls away for {} s (at least {ALERT_GATE_HELD_SECS} s) while the tip gained far fewer blocks than the target rate: whoever holds the gate, or has its turn, delivers little",
                now.saturating_sub(self.gate_run_since.unwrap_or(now))
            ),
            Alert::ClockWrong => self.clock.verdict().map(ClockError::detail).unwrap_or_default(),
            Alert::BlocksSlow => format!(
                "the tip gained {} block(s) in {ALERT_SLOW_WINDOW_BLOCKS} target intervals ({ALERT_SLOW_WINDOW_SECS} s; fewer than {} is far below the {ALERT_SLOW_WINDOW_BLOCKS} expected): the peers held here may be keeping blocks back, or the network has lost much of its hash rate. Compare the tip with a node you trust",
                self.gained_in(now, ALERT_SLOW_WINDOW_SECS),
                ALERT_SLOW_WINDOW_BLOCKS.div_ceil(ALERT_RATE_DIVISOR)
            ),
            Alert::OtherHistory => "a peer holds a chain that parts from ours deeper than this node can follow: one of the two is not the network's. Compare the tip with a node you trust. If this node is on the wrong chain it stays there until you resync it from scratch".to_string(),
            Alert::OtherChainClaimed => format!(
                "{}. Nobody has proven this claim. Compare the block after the parting (/get_agc_hash_at?height=N) with a source you trust. If this node has the wrong one, stop it and start it with peers you trust in force_sync_peers",
                self.partings_text(now, 0)
            ),
            Alert::NoWayBackSoon => format!(
                "{}. Nobody has proven this claim, but after {WAY_BACK_BLOCKS} blocks this node cannot go back by itself. Compare the block after the parting (/get_agc_hash_at?height=N) with a source you trust NOW. If this node has the wrong one, stop it and start it with peers you trust in force_sync_peers",
                self.partings_text(now, ALERT_NO_WAY_BACK_BLOCKS)
            ),
        }
    }

    /// Who says so and how far this node is past each parting of at least `from` blocks. Three peers at most; the rest are counted.
    fn partings_text(&self, now: u64, from: u64) -> String {
        let all: Vec<_> = self.partings(now).into_iter().filter(|(_, _, past)| *past >= from).collect();
        let mut text = "peers say they are on another chain, with more work than the peer this node syncs from claims: ".to_string();
        for (i, (peer, c, past)) in all.iter().take(3).enumerate() {
            let who = if c.named { "named by the operator" } else { "dialled by this node" };
            let (parts, at_least) = if c.exact { ("parts after", "") } else { ("parts before", "at least ") };
            let left = WAY_BACK_BLOCKS.saturating_sub(*past);
            let sep = if i > 0 { "; " } else { "" };
            text += &format!("{sep}peer {peer} ({who}) {parts} block {}, this node is {at_least}{past} blocks past it, {left} are left before it cannot go back", c.height);
        }
        if all.len() > 3 {
            text += &format!("; and {} more", all.len() - 3);
        }
        text
    }

    /// Re-classify at `now` and return one line per TRANSITION (`AGC_ALERT raise <name> ...` / `AGC_ALERT clear <name>`); nothing for a steady state.
    pub fn evaluate(&mut self, now: u64, now_unix: u64) -> Vec<String> {
        self.wall_unix = now_unix;
        let now_set = classify(&self.signals(now));
        let mut lines = Vec::new();
        for alert in Alert::ALL {
            let on = now_set.contains(&alert);
            let was = self.raised.contains_key(&alert);
            if on && !was {
                let detail = self.detail(alert, now);
                lines.push(format!("AGC_ALERT raise {}: {detail}", alert.name()));
                self.raised.insert(alert, (now_unix, detail));
            } else if !on && was {
                self.raised.remove(&alert);
                lines.push(format!("AGC_ALERT clear {}", alert.name()));
            } else if on && matches!(alert, Alert::OtherChainClaimed | Alert::NoWayBackSoon) {
                // The blocks left are what the operator has to know, so the route shows them as they are now. No line in the log.
                let detail = self.detail(alert, now);
                self.raised.entry(alert).and_modify(|r| r.1 = detail);
            }
        }
        lines
    }

    pub fn report(&self) -> AlertsReport {
        AlertsReport {
            alerts: self
                .raised
                .iter()
                .map(|(a, (since, detail))| AlertView { name: a.name().to_string(), since_unix: *since, detail: detail.clone() })
                .collect(),
            health: self.health_text.clone(),
        }
    }
}

/// A tracker behind a mutex, with a monotonic clock.
pub struct Alerts {
    inner: Mutex<Tracker>,
    start: Instant,
}

impl Default for Alerts {
    fn default() -> Self {
        Alerts::new()
    }
}

impl Alerts {
    pub fn new() -> Alerts {
        Alerts { inner: Mutex::new(Tracker::new()), start: Instant::now() }
    }

    fn now(&self) -> u64 {
        self.start.elapsed().as_secs()
    }

    fn with<R>(&self, f: impl FnOnce(&mut Tracker, u64) -> R) -> R {
        let now = self.now();
        f(&mut self.inner.lock().unwrap_or_else(|e| e.into_inner()), now)
    }

    /// Story 17.25: tell the tracker the genesis stamp (once, when the sampler starts).
    pub fn set_genesis_stamp(&self, unix: u64) {
        self.with(|t, _| t.set_genesis_stamp(unix));
    }

    pub fn note_pruned_refusal(&self) {
        self.with(|t, now| t.note_pruned_refusal(now));
    }

    pub fn note_served(&self) {
        self.with(|t, now| t.note_served(now));
    }

    /// DW-632: a sync met a proven chain this node cannot follow. A write only: nothing reads it back into a decision.
    pub fn note_other_history(&self) {
        self.with(|t, now| t.note_other_history(now));
    }

    /// A chosen peer says it is on another chain. A write only: nothing reads it back into a decision.
    pub fn note_other_chain(&self, peer: String, named: bool, height: u64, exact: bool) {
        self.with(|t, now| t.note_other_chain(now, peer, named, height, exact));
    }

    /// Story 20.25: the poll saw a peer claim more work than ours. A write only: nothing reads it back into a decision.
    pub fn note_claim_more_work(&self) {
        self.with(|t, now| t.note_claim_more_work(now));
    }

    /// Story 27.9: the sampler's feed of a new tip block, judged with the next sample.
    pub fn note_block(&self, stamp: u64, own: bool) {
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        self.with(|t, now| t.observe_block(now, unix, stamp, own));
    }

    /// Story 27.9: what the status line shows.
    pub fn clock(&self) -> Option<ClockError> {
        self.with(|t, _| t.clock.verdict())
    }

    /// Story 20.25: the sampler's second feed (the connections' direction and range, and the gate-busy counter), evaluated with the next sample.
    pub fn sample_connections(&self, outbound: Option<(usize, Option<(String, usize)>)>, gate_busy: u64) {
        self.with(|t, now| {
            // A connection list that could not be read leaves no stale count behind: the two alerts that read it are silent until the next good read.
            match outbound {
                Some((n, top)) => t.observe_outbound(now, n, top),
                None => t.forget_outbound(),
            }
            t.observe_gate_busy(now, gate_busy);
        });
    }

    /// Feed one sample, then log the transitions it caused. `peers` is `None` when the connection list could not be read.
    pub fn sample(&self, peers: Option<usize>, tip: Option<(u64, String)>, health_text: &str, verifier_faults: u64) {
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let lines = self.with(|t, now| {
            if let Some(n) = peers {
                t.observe_peers(now, n);
            }
            t.observe_tip(now, tip, health_text);
            t.observe_verifier_faults(now, verifier_faults);
            t.evaluate(now, unix)
        });
        for line in lines {
            if line.starts_with("AGC_ALERT raise no_way_back_soon") {
                error!(target: LOG_TARGET, "{line}");
            } else if line.starts_with("AGC_ALERT raise") {
                warn!(target: LOG_TARGET, "{line}");
            } else {
                info!(target: LOG_TARGET, "{line}");
            }
        }
    }

    /// [`sample`](Self::sample) for a tick on which the tip could not be read: the tip is left as it was and only `health_text` (`unavailable: ..`) changes.
    pub fn sample_read_failed(&self, peers: Option<usize>, health_text: &str, verifier_faults: u64) {
        let unix = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let lines = self.with(|t, now| {
            if let Some(n) = peers {
                t.observe_peers(now, n);
            }
            t.observe_health_only(health_text);
            t.observe_verifier_faults(now, verifier_faults);
            t.evaluate(now, unix)
        });
        for line in lines {
            if line.starts_with("AGC_ALERT raise no_way_back_soon") {
                error!(target: LOG_TARGET, "{line}");
            } else if line.starts_with("AGC_ALERT raise") {
                warn!(target: LOG_TARGET, "{line}");
            } else {
                info!(target: LOG_TARGET, "{line}");
            }
        }
    }

    /// What the route serves: the last evaluation, no driver call.
    pub fn report(&self) -> AlertsReport {
        self.with(|t, _| t.report())
    }
}

/// The node's one set of alerts.
pub fn global() -> &'static Alerts {
    static GLOBAL: OnceLock<Alerts> = OnceLock::new();
    GLOBAL.get_or_init(Alerts::new)
}

/// Start the sampler: every [`SAMPLE_EVERY`] read the peer count, the tip and the health (the reads `/get_agc_tip` makes) and the verifier-fault counter, then
/// classify. It ends when `shutdown` fires. A read-only view: it changes no verdict, no ban, no relay decision.
pub fn spawn_sampler(
    driver: Arc<dyn ChainModelDriver>,
    mut connectivity: tari_comms::connectivity::ConnectivityRequester,
    mut shutdown: ShutdownSignal,
    genesis_stamp: u64,
    exempt: Vec<String>,
) -> tokio::task::JoinHandle<()> {
    global().set_genesis_stamp(genesis_stamp);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(SAMPLE_EVERY);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        // Story 27.9: the tip whose stamp was last taken
        let mut stamped = String::new();
        let mut other_genesis = crate::agc_state_ops::OtherGenesisNotice::default();
        loop {
            tokio::select! {
                _ = &mut shutdown => break,
                _ = interval.tick() => {},
            }
            let conns = connectivity.get_active_connections().await.ok();
            let peers = conns.as_ref().map(|c| c.len());
            global().sample_connections(
                conns.as_ref().map(|c| crate::eclipse_view::outbound_summary(c.iter().map(|conn| crate::eclipse_view::row_of(conn, &exempt)))),
                crate::drop_counters::count(crate::drop_counters::DropReason::SyncGateBusy),
            );
            let d = driver.clone();
            let seen = stamped.clone();
            let read = tokio::task::spawn_blocking(move || {
                let tip = crate::http::handler::get_agc_tip::read_tip(Some(d.as_ref()));
                let new = tip.as_ref().ok().filter(|t| t.has_tip && t.height > 0 && t.hash != seen);
                let stamp = new.and_then(|t| crate::grpc::agc_blocks::timestamp_at(d.as_ref(), t.height));
                (tip, stamp)
            })
            .await;
            let read = read.map(|(tip, stamp)| {
                if let (Ok(t), Some(stamp)) = (&tip, stamp) {
                    stamped.clone_from(&t.hash);
                    global().note_block(stamp, node_clock::is_own_block(&t.hash));
                }
                tip
            });
            let faults = crate::agc_state_ops::verifier_fault_count();
            match read {
                Ok(Ok(t)) => global().sample(peers, t.has_tip.then(|| (t.height, t.hash.clone())), &t.health, faults),
                Ok(Err(e)) => global().sample_read_failed(peers, &format!("unavailable: {e}"), faults),
                Err(e) => global().sample_read_failed(peers, &format!("unavailable: {e}"), faults),
            }
            node_clock::publish(global().clock());
            // Story 28.9
            let count = tari_core::base_node::sync::agc_sync::other_genesis_count();
            if let Some(notice) = other_genesis.due(count, std::time::Instant::now()) {
                warn!(target: LOG_TARGET, "{notice}");
                eprintln!("\n{notice}\n");
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const T0: u64 = 1_000;

    /// A tracker with `peers` connected, a tip at height 5, healthy, sampled at `T0`.
    fn base(peers: usize) -> Tracker {
        let mut t = Tracker::new();
        t.observe_peers(T0, peers);
        t.observe_tip(T0, Some((5, "aa".into())), "healthy");
        t.observe_verifier_faults(T0, 0);
        t
    }

    fn raised_at(t: &mut Tracker, now: u64) -> Vec<Alert> {
        t.evaluate(now, 0);
        classify(&t.signals(now))
    }

    /// **Story 17.25 (D-828), R1, the `stale` alert:** a node whose tip is the genesis, stamped one hour AHEAD of its wall clock, is waiting for the
    /// launch, where an unmoved tip is expected and is not `stale`. A real stall after the launch is still said, counted from the launch.
    #[test]
    fn every_reader_of_the_genesis_timestamp_survives_a_future_stamp() {
        const WALL: u64 = 1_800_000_000;
        let launch = WALL + 3_600;
        let waiting = |stamp: u64| {
            let mut t = Tracker::new();
            t.set_genesis_stamp(stamp);
            t.observe_peers(T0, 3);
            t.observe_tip(T0, Some((0, "gg".into())), "healthy");
            t.observe_verifier_faults(T0, 0);
            t
        };
        let at = |t: &mut Tracker, secs: u64| {
            t.evaluate(T0 + secs, WALL + secs);
            classify(&t.signals(T0 + secs))
        };
        let mut t = waiting(launch);
        for secs in [0, ALERT_STALE_SECS, 3_599, 3_600, 3_600 + ALERT_STALE_SECS - 1] {
            assert!(at(&mut t, secs).is_empty(), "{secs} s after the first sample: {:?}", t.report());
            assert!(t.report().alerts.is_empty());
        }
        assert_eq!(at(&mut t, 3_600 + ALERT_STALE_SECS), [Alert::Stale], "no block {ALERT_STALE_SECS} s after the launch IS stale");
        // A wall clock far behind the stamp: no underflow, nothing raised.
        let mut far = waiting(u64::MAX);
        assert!(at(&mut far, ALERT_STALE_SECS * 2).is_empty());
        // The other alerts are not silenced by waiting for the launch.
        let mut alone = waiting(launch);
        alone.observe_peers(T0, 0);
        assert_eq!(at(&mut alone, ALERT_NO_PEERS_SECS), [Alert::NoPeers]);
        // A genesis stamp in the past: a node that sits at the genesis with peers is stale, as before.
        let mut past = waiting(WALL - 86_400);
        assert_eq!(at(&mut past, ALERT_STALE_SECS), [Alert::Stale]);
        // A tip above the genesis never reads the stamp.
        let mut mined = waiting(launch);
        mined.observe_tip(T0, Some((1, "aa".into())), "healthy");
        assert_eq!(at(&mut mined, ALERT_STALE_SECS), [Alert::Stale]);
    }

    /// Story 17.25: the live wrapper (`Alerts`, the real wall clock) passes the stamp to the tracker. Elapsed time is made by moving `start` back.
    #[test]
    fn alerts_story_17_25_the_wrapper_holds_stale_until_the_stamp() {
        let wall = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        let raised = |stamp: u64| {
            let mut a = Alerts::new();
            a.set_genesis_stamp(stamp);
            let sample = |a: &Alerts| a.sample(Some(3), Some((0, "gg".into())), "healthy", 0);
            sample(&a);
            a.start -= std::time::Duration::from_secs(ALERT_STALE_SECS);
            sample(&a);
            a.report().alerts.iter().map(|v| v.name.clone()).collect::<Vec<_>>()
        };
        assert!(raised(wall + 3_600).is_empty(), "before the launch the genesis tip is not stale");
        assert_eq!(raised(wall - 86_400), [Alert::Stale.name()], "long after the stamp it is");
    }

    #[test]
    fn story_27_9_the_clock_alert_is_raised_and_cleared_once() {
        let mut t = base(3);
        let feed = |t: &mut Tracker, from: u64, error: u64| {
            let mut lines = Vec::new();
            for i in from..from + 12 {
                // A block a minute, stamped as its parent arrived; this clock is `error` ahead
                t.observe_tip(T0 + i * 60, Some((5 + i, format!("{i}"))), "healthy");
                t.observe_block(T0 + i * 60, 1_800_000_000 + i * 60 + error, 1_800_000_000 + i.saturating_sub(1) * 60, false);
                lines.extend(t.evaluate(T0 + i * 60, 0));
            }
            lines
        };
        let lines = feed(&mut t, 1, 300);
        assert_eq!(lines.len(), 1, "{lines:?}");
        assert!(lines[0].starts_with("AGC_ALERT raise clock_wrong: this computer's clock looks about 300 s ahead of the blocks"), "{}", lines[0]);
        assert_eq!(feed(&mut t, 13, 0), ["AGC_ALERT clear clock_wrong"]);
    }

    #[test]
    fn alerts_a_healthy_node_has_none() {
        let mut t = base(3);
        assert!(raised_at(&mut t, T0 + 5).is_empty());
        let r = t.report();
        assert!(r.alerts.is_empty() && r.health == "healthy", "{r:?}");
    }

    #[test]
    fn alerts_no_peers_raises_alone() {
        let mut t = base(0);
        assert!(raised_at(&mut t, T0 + ALERT_NO_PEERS_SECS - 1).is_empty(), "not before the threshold");
        assert_eq!(raised_at(&mut t, T0 + ALERT_NO_PEERS_SECS), [Alert::NoPeers]);
        // a frozen tip for far longer still names only the cause
        assert_eq!(raised_at(&mut t, T0 + ALERT_STALE_SECS * 3), [Alert::NoPeers], "stale is suppressed");
    }

    #[test]
    fn alerts_stale_raises_alone() {
        let mut t = base(2);
        assert!(raised_at(&mut t, T0 + ALERT_STALE_SECS - 1).is_empty());
        assert_eq!(raised_at(&mut t, T0 + ALERT_STALE_SECS), [Alert::Stale]);
        // the tip moves: it clears
        t.observe_tip(T0 + ALERT_STALE_SECS + 1, Some((6, "bb".into())), "healthy");
        assert!(raised_at(&mut t, T0 + ALERT_STALE_SECS + 2).is_empty());
    }

    #[test]
    fn alerts_cannot_follow_raises_alone() {
        let mut t = base(2);
        t.observe_tip(T0 + 1, Some((5, "aa".into())), "stuck: a heavier branch parts deeper than the rewind cap");
        assert_eq!(raised_at(&mut t, T0 + 2), [Alert::CannotFollow]);
        // frozen for a long time: stale stays suppressed
        assert_eq!(raised_at(&mut t, T0 + ALERT_STALE_SECS * 3), [Alert::CannotFollow]);
    }

    #[test]
    fn alerts_pruned_history_raises_alone() {
        let mut t = base(2);
        t.note_pruned_refusal(T0 + 1);
        assert_eq!(raised_at(&mut t, T0 + 2), [Alert::PrunedHistory]);
        // a peer serves blocks: it clears
        t.note_served(T0 + 3);
        assert!(raised_at(&mut t, T0 + 4).is_empty());
        // a refusal older than the window is not an alert
        let mut u = base(2);
        u.note_pruned_refusal(T0);
        assert!(raised_at(&mut u, T0 + ALERT_PRUNED_WINDOW_SECS + 1).iter().all(|a| *a != Alert::PrunedHistory));
    }

    #[test]
    fn alerts_verifier_fault_raises_alone() {
        let mut t = base(2);
        t.observe_verifier_faults(T0 + 1, 1);
        assert_eq!(raised_at(&mut t, T0 + 2), [Alert::VerifierFault]);
        assert!(!raised_at(&mut t, T0 + 2 + ALERT_VERIFIER_WINDOW_SECS + 1).contains(&Alert::VerifierFault), "it ends with its window");
    }

    #[test]
    fn alerts_an_invalid_proof_raises_no_verifier_fault() {
        // An invalid proof is the sender's fault: the mempool's counter does not move (`story_16_20_only_a_verifier_fault_moves_the_counter`), so the sample is flat.
        let mut t = base(2);
        for i in 1..=5 {
            t.observe_verifier_faults(T0 + i, 0);
        }
        assert!(raised_at(&mut t, T0 + 6).is_empty());
    }

    /// The counter is process-global and starts at 0: faults met before the FIRST sample are faults (no swallowed baseline).
    #[test]
    fn alerts_faults_before_the_first_sample_are_not_swallowed() {
        let mut u = Tracker::new();
        u.observe_peers(T0, 1);
        u.observe_tip(T0, Some((1, "aa".into())), "healthy");
        u.observe_verifier_faults(T0, 3);
        assert_eq!(raised_at(&mut u, T0 + 1), [Alert::VerifierFault]);
    }

    /// A transient tip-read failure updates health only: the tip and its change time stay, so a real `stale` is neither hidden nor restarted.
    #[test]
    fn alerts_a_failed_tip_read_neither_hides_stale_nor_resets_its_clock() {
        let mut t = base(2);
        t.observe_health_only("unavailable: the driver did not answer");
        assert_eq!(t.report().health, "unavailable: the driver did not answer");
        assert_eq!(t.signals(T0 + 1).tip_changed_at, Some(T0), "the clock is not reset");
        // the next good read at the same tip: stale is judged from the ORIGINAL change time
        t.observe_tip(T0 + ALERT_STALE_SECS, Some((5, "aa".into())), "healthy");
        assert_eq!(raised_at(&mut t, T0 + ALERT_STALE_SECS), [Alert::Stale]);
        // and the same through the shared holder
        let a = Alerts::new();
        a.sample(Some(2), Some((5, "aa".into())), "healthy", 0);
        a.sample_read_failed(Some(2), "unavailable: x", 0);
        assert_eq!(a.report().health, "unavailable: x");
        a.sample(Some(2), Some((5, "aa".into())), "healthy", 0);
        assert_eq!(a.report().health, "healthy");
    }

    #[test]
    fn alerts_pruned_history_clears_on_any_tip_advance() {
        // D-825 (Jean): blocks that arrive by relay push never pass through a sync's `note_served`; the tip moving must clear the alert
        let mut t = base(2);
        t.note_pruned_refusal(T0 + 1);
        assert!(raised_at(&mut t, T0 + 2).contains(&Alert::PrunedHistory));
        t.observe_tip(T0 + 3, Some((6, "bb".into())), "healthy");
        assert!(!raised_at(&mut t, T0 + 4).contains(&Alert::PrunedHistory), "a tip advance after the refusal clears it");
    }

    #[test]
    fn alerts_pruned_history_does_not_hide_a_stale_tip() {
        // D-825 (Jean): a lying peer can cause a pruned refusal at no cost; a really stalled node must still say `stale`
        let mut t = base(2);
        t.note_pruned_refusal(T0 + ALERT_STALE_SECS);
        assert_eq!(raised_at(&mut t, T0 + ALERT_STALE_SECS + 1), [Alert::Stale, Alert::PrunedHistory]);
    }

    #[test]
    fn alerts_stale_is_suppressed_by_no_peers_and_cannot_follow() {
        // no_peers
        let mut t = base(0);
        assert!(!raised_at(&mut t, T0 + ALERT_STALE_SECS * 2).contains(&Alert::Stale));
        // cannot_follow
        let mut t = base(2);
        t.observe_tip(T0 + 1, Some((5, "aa".into())), "stuck: x");
        assert!(!raised_at(&mut t, T0 + ALERT_STALE_SECS * 2).contains(&Alert::Stale));
    }

    #[test]
    fn alerts_poisoned_is_reported_verbatim_and_raises_none() {
        let mut t = base(2);
        t.observe_tip(T0 + 1, Some((5, "aa".into())), "poisoned: the state failed its audit");
        assert!(raised_at(&mut t, T0 + ALERT_STALE_SECS * 3).is_empty(), "poisoned is its own condition, and a poisoned node is not 'stale'");
        assert_eq!(t.report().health, "poisoned: the state failed its audit");
        let mut u = base(2);
        u.observe_tip(T0 + 1, Some((5, "aa".into())), "unavailable: the driver did not answer");
        assert!(raised_at(&mut u, T0 + ALERT_STALE_SECS * 3).is_empty());
        assert_eq!(u.report().health, "unavailable: the driver did not answer");
    }

    #[test]
    fn alerts_raise_then_clear_log_exactly_two_lines() {
        let mut t = base(0);
        let mut lines = Vec::new();
        // many polls while the condition holds and after it ends: only the two transitions produce a line
        for now in (T0..T0 + ALERT_NO_PEERS_SECS + 30).step_by(5) {
            lines.extend(t.evaluate(now, 7));
        }
        t.observe_peers(T0 + ALERT_NO_PEERS_SECS + 30, 2);
        for now in (T0 + ALERT_NO_PEERS_SECS + 30..T0 + ALERT_NO_PEERS_SECS + 60).step_by(5) {
            lines.extend(t.evaluate(now, 8));
        }
        assert_eq!(lines.len(), 2, "{lines:?}");
        assert!(lines[0].starts_with("AGC_ALERT raise no_peers"), "{lines:?}");
        assert_eq!(lines[1], "AGC_ALERT clear no_peers");
    }

    #[test]
    fn alerts_the_report_lists_name_since_and_detail() {
        let mut t = base(0);
        t.evaluate(T0 + ALERT_NO_PEERS_SECS, 1_234);
        let r = t.report();
        assert_eq!(r.alerts.len(), 1);
        assert_eq!((r.alerts[0].name.as_str(), r.alerts[0].since_unix), ("no_peers", 1_234));
        assert!(r.alerts[0].detail.contains("no active connection"));
        let names: Vec<_> = Alert::ALL.iter().map(|a| a.name()).collect();
        assert_eq!(
            names,
            ["no_peers", "stale", "cannot_follow", "pruned_history", "verifier_fault", "no_outbound", "range_concentrated", "work_not_arriving", "gate_held", "other_history", "clock_wrong", "blocks_slow", "other_chain_claimed", "no_way_back_soon"]
        );
    }

    /// DW-632: a node on a false chain that is still fed blocks reads `healthy` and is not `stale`. Meeting the other chain raises the alert at once and it stays while
    /// the meetings go on, whatever the tip does; it clears when they stop. It hides no other alert, and `cannot_follow` is named instead when the engine reports stuck.
    #[test]
    fn dw_632_another_history_is_reported_at_once_and_a_moving_tip_does_not_clear_it() {
        let mut t = base(3);
        t.note_other_history(T0 + 5);
        assert_eq!(raised_at(&mut t, T0 + 5), [Alert::OtherHistory]);
        for i in 1..=100u64 {
            let at = T0 + 5 + i * 7;
            t.note_other_history(at);
            t.observe_tip(at, Some((5 + i, format!("h{i}"))), "healthy");
            assert_eq!(raised_at(&mut t, at), [Alert::OtherHistory], "at {at}");
        }
        let last = T0 + 5 + 700;
        assert_eq!(raised_at(&mut t, last + ALERT_OTHER_HISTORY_SECS), [Alert::OtherHistory]);
        assert!(raised_at(&mut t, last + ALERT_OTHER_HISTORY_SECS + 1).is_empty(), "no meeting for the window: it clears");

        let mut quiet = base(3);
        quiet.note_other_history(T0 + ALERT_STALE_SECS);
        assert_eq!(raised_at(&mut quiet, T0 + ALERT_STALE_SECS + 1), [Alert::Stale, Alert::OtherHistory], "a peer can cause it, so it hides nothing");
        quiet.observe_tip(T0 + ALERT_STALE_SECS + 2, Some((5, "aa".into())), "stuck: a heavier branch parts deeper than the rewind cap");
        assert_eq!(raised_at(&mut quiet, T0 + ALERT_STALE_SECS + 2), [Alert::CannotFollow]);
    }

    // ---- Story 20.25 (D-834, AGC-09): an eclipse is loud ---------------------------------------------------------------------------------------

    fn names(t: &Tracker) -> Vec<&'static str> {
        t.report().alerts.iter().map(|a| Alert::ALL.iter().find(|x| x.name() == a.name).unwrap().name()).collect()
    }

    /// Alert 1. Connections exist, none dialled by this node: raised after the start-up grace (`ALERT_NO_OUTBOUND_SECS`, counted from the first sample), never before,
    /// cleared when one outbound peer appears. With NO connection at all `no_peers` is the cause named and `no_outbound` is silent.
    #[test]
    fn story_20_25_no_outbound_raises_after_its_grace_and_clears() {
        let mut t = base(3);
        t.observe_outbound(T0, 0, None);
        assert!(raised_at(&mut t, T0 + ALERT_NO_OUTBOUND_SECS - 1).is_empty(), "a fresh node has its start-up grace");
        assert_eq!(raised_at(&mut t, T0 + ALERT_NO_OUTBOUND_SECS), [Alert::NoOutbound]);
        assert!(names(&t).contains(&"no_outbound"));
        t.observe_outbound(T0 + ALERT_NO_OUTBOUND_SECS + 5, 1, Some(("198.51.0.0/16".into(), 1)));
        assert!(raised_at(&mut t, T0 + ALERT_NO_OUTBOUND_SECS + 6).is_empty(), "it clears when a peer is dialled");
        assert!(t.report().alerts.is_empty());
        // no connection at all: the more specific `no_peers`
        let mut u = base(0);
        u.observe_outbound(T0, 0, None);
        assert_eq!(raised_at(&mut u, T0 + ALERT_NO_OUTBOUND_SECS * 2), [Alert::NoPeers]);
    }

    /// Alert 2. One address range holds MORE than half the outbound peers; exactly half is not enough; one outbound peer is not judged; it clears.
    #[test]
    fn story_20_25_one_range_holding_more_than_half_raises_and_clears() {
        let mut t = base(4);
        t.observe_outbound(T0, 4, Some(("198.51.0.0/16".into(), 2)));
        assert!(raised_at(&mut t, T0 + 1).is_empty(), "exactly half is not more than half");
        t.observe_outbound(T0 + 2, 4, Some(("198.51.0.0/16".into(), 3)));
        assert_eq!(raised_at(&mut t, T0 + 3), [Alert::RangeConcentrated]);
        assert!(t.report().alerts[0].detail.contains("198.51.0.0/16") && t.report().alerts[0].detail.contains("3 of 4"), "{:?}", t.report());
        t.observe_outbound(T0 + 4, 4, Some(("198.51.0.0/16".into(), 1)));
        assert!(raised_at(&mut t, T0 + 5).is_empty(), "it clears when the pool spreads");
        let mut one = base(1);
        one.observe_outbound(T0, 1, Some(("198.51.0.0/16".into(), 1)));
        assert!(raised_at(&mut one, T0 + 1).is_empty(), "one outbound peer is not a share");
        // the onion range is one range: all-onion outbound raises it, as the pool's own rule reads it
        let mut onion = base(3);
        onion.observe_outbound(T0, 3, Some(("onion".into(), 3)));
        assert_eq!(raised_at(&mut onion, T0 + 1), [Alert::RangeConcentrated]);
    }

    /// Drives `secs` of a node that is sampled every 60 s, with a peer claiming more work every sample and the tip rising by `blocks_every(i)` at sample `i`.
    fn drive(t: &mut Tracker, start: u64, secs: u64, mut height: u64, blocks_every: impl Fn(u64) -> u64) -> (u64, Vec<Vec<Alert>>) {
        let mut seen = Vec::new();
        for i in 1..=secs / 60 {
            let now = start + i * 60;
            height += blocks_every(i);
            t.observe_tip(now, Some((height, format!("h{height}"))), "healthy");
            t.note_claim_more_work(now);
            t.evaluate(now, 0);
            seen.push(classify(&t.signals(now)));
        }
        (height, seen)
    }

    /// Alert 3, DW-1058. ONE BLOCK PER 600 s, fed by an eclipser while a peer claims more work: the tip moves every 600 s, so `stale` (at 600 s) stays silent, and the
    /// rate check fires once a whole window (1,200 s) has been watched, with 2 blocks gained of 20 expected. Removing the rate check (the `work_not_arriving` term of
    /// `classify`) leaves the second assertion red.
    #[test]
    fn story_20_25_dw_1058_a_dripped_block_silences_stale_and_not_the_rate_alert() {
        let mut t = base(2);
        let (_, seen) = drive(&mut t, T0, 3_000, 5, |i| u64::from(i % 10 == 0));
        assert!(seen.iter().all(|s| !s.contains(&Alert::Stale)), "the dripped block keeps `stale` silent (this is DW-1058): {seen:?}");
        assert!(seen.iter().take(19).all(|s| s.is_empty()), "no verdict before a whole window has been watched");
        assert!(seen.iter().skip(20).all(|s| s == &[Alert::WorkNotArriving]), "the rate alert fires and holds: {seen:?}");
        assert!(t.report().alerts[0].detail.contains("gained 2 block(s) in 20 target intervals"), "{:?}", t.report());
        // it clears when the chain catches up: 30 blocks in one sample, and the window fills
        let (_, after) = drive(&mut t, T0 + 3_000, 60, 8, |_| 30);
        assert!(after[0].is_empty(), "{after:?}");
    }

    /// Alert 3's honest cases raise nothing: a node at its tip gaining a block a minute with a peer claiming more work; a node still catching up at a normal rate (a
    /// catch-up gains many blocks a sample); and a node whose peer claims nothing.
    #[test]
    fn story_20_25_the_rate_alert_has_no_false_alarm_on_the_honest_cases() {
        let mut at_tip = base(2);
        let (_, seen) = drive(&mut at_tip, T0, 6_000, 5, |_| 1);
        assert!(seen.iter().all(Vec::is_empty), "a block a minute: {seen:?}");
        let mut catching_up = base(2);
        let (_, seen) = drive(&mut catching_up, T0, 6_000, 5, |_| 12);
        assert!(seen.iter().all(Vec::is_empty), "{seen:?}");
        // no peer claims more work: a quiet chain is `stale`'s business, not this alert's
        let mut quiet = base(2);
        for i in 1..=60u64 {
            quiet.evaluate(T0 + i * 60, 0);
            assert!(!classify(&quiet.signals(T0 + i * 60)).contains(&Alert::WorkNotArriving));
        }
        // and the alert is suppressed by the more specific causes, as `stale` is
        let mut cut = base(0);
        let (_, seen) = drive(&mut cut, T0, 3_000, 5, |_| 0);
        assert!(seen.iter().flatten().all(|a| *a != Alert::WorkNotArriving), "no_peers is named instead: {seen:?}");
    }

    /// Alert 4. Polls turned away by the gate in one unbroken run for `ALERT_GATE_HELD_SECS` with the tip not moving: raised; the tip moving clears it; a run broken by a
    /// pause longer than `ALERT_GATE_RUN_GAP_SECS` starts over; a gate busy while the tip DOES move (an honest long sync) raises nothing.
    #[test]
    fn story_20_25_a_gate_held_without_progress_raises_and_clears() {
        let mut t = base(2);
        let mut count = 0;
        let mut now = T0;
        while now < T0 + ALERT_GATE_HELD_SECS + 10 {
            now += 2;
            count += 1;
            t.observe_gate_busy(now, count);
            t.evaluate(now, 0);
            if now < T0 + 2 + ALERT_GATE_HELD_SECS {
                assert!(!classify(&t.signals(now)).contains(&Alert::GateHeld), "not before {ALERT_GATE_HELD_SECS} s of the run, at {now}");
            }
        }
        assert!(classify(&t.signals(now)).contains(&Alert::GateHeld) && names(&t).contains(&"gate_held"), "{:?}", t.report());
        // the tip moves at the target rate (a catch-up gaining blocks): it clears
        t.observe_tip(now + 1, Some((20, "bb".into())), "healthy");
        t.evaluate(now + 1, 0);
        assert!(!names(&t).contains(&"gate_held"), "{:?}", t.report());
        // Vikram: ONE dripped block per 298 s (every 149th poll of 2 s) does not silence it, for half an hour (the run is never broken: a poll every 2 s)
        let mut drip = base(2);
        let (mut c, mut h) = (0, 5);
        let mut fired = 0;
        for i in 1..=900u64 {
            let at = T0 + i * 2;
            c += 1;
            drip.observe_gate_busy(at, c);
            if i % 149 == 0 {
                h += 1;
                drip.observe_tip(at, Some((h, format!("h{h}"))), "healthy");
            }
            drip.evaluate(at, 0);
            fired += usize::from(classify(&drip.signals(at)).contains(&Alert::GateHeld));
        }
        assert!(fired > 500, "a dripped block must not silence gate_held: fired on {fired} of 900 samples");
        // a pause breaks the run
        let mut u = base(2);
        u.observe_gate_busy(T0 + 1, 1);
        u.observe_gate_busy(T0 + 100, 1);
        u.observe_gate_busy(T0 + 101, 2);
        assert_eq!(u.signals(T0 + 101).gate_run_since, Some(T0 + 101), "the run starts over after a pause");
        // an honest long sync: the gate is busy for a long time and the tip keeps moving
        let mut honest = base(2);
        let (mut c, mut h) = (0, 5);
        for i in 1..=200u64 {
            let at = T0 + i * 5;
            c += 1;
            h += 1;
            honest.observe_gate_busy(at, c);
            honest.observe_tip(at, Some((h, format!("h{h}"))), "healthy");
            honest.evaluate(at, 0);
            assert!(!classify(&honest.signals(at)).contains(&Alert::GateHeld), "tip moving at {at}");
        }
    }

    /// Review patches: a read gap does not carry the `no_outbound` grace clock; a reorg down and back up gains nothing; a backward clock step cannot inflate the gains.
    #[test]
    fn story_20_25_a_read_gap_resets_the_grace_and_churn_and_clock_steps_gain_nothing() {
        let mut t = base(3);
        t.observe_outbound(T0, 0, None);
        t.forget_outbound();
        assert_eq!(t.signals(T0 + 1).outbound_zero_since, None);
        t.observe_outbound(T0 + 100, 0, None);
        assert!(raised_at(&mut t, T0 + 100 + ALERT_NO_OUTBOUND_SECS - 1).is_empty(), "the grace restarts after the gap");
        assert_eq!(raised_at(&mut t, T0 + 100 + ALERT_NO_OUTBOUND_SECS), [Alert::NoOutbound]);
        // churn: 5 -> 4 -> 5 -> 4 -> 5 ... gains nothing above the high-water mark 5
        let mut u = base(2);
        for i in 1..=20u64 {
            let h = if i % 2 == 0 { 5 } else { 4 };
            u.observe_tip(T0 + i * 5, Some((h, format!("c{i}"))), "healthy");
        }
        assert_eq!(u.signals(T0 + 100).gained_in_window, 0);
        u.observe_tip(T0 + 105, Some((8, "up".into())), "healthy");
        assert_eq!(u.signals(T0 + 105).gained_in_window, 3, "only the heights above 5 count");
        // a clock stepped backwards: an entry dated in the future is dropped, not counted
        u.observe_tip(T0 + 50, Some((9, "back".into())), "healthy");
        assert_eq!(u.signals(T0 + 50).gained_in_window, 1, "the entry at T0+105 is dropped; only the new block counts");
    }

    /// The honest case, through the live wrapper: a node at its tip with two outbound peers in two ranges and a block a minute raises none of the nine.
    #[test]
    fn story_20_25_a_node_at_its_tip_with_two_outbound_peers_in_two_ranges_raises_none() {
        let mut t = base(3);
        t.observe_outbound(T0, 2, Some(("198.51.0.0/16".into(), 1)));
        let (_, seen) = drive(&mut t, T0, 4_000, 5, |_| 1);
        assert!(seen.iter().all(Vec::is_empty), "{seen:?}");
        assert!(t.report().alerts.is_empty());
        // the wrapper feeds the same fields: the connections' summary and the gate counter
        let a = Alerts::new();
        a.sample(Some(3), Some((5, "aa".into())), "healthy", 0);
        a.sample_connections(Some((2, Some(("198.51.0.0/16".into(), 1)))), 0);
        a.note_claim_more_work();
        a.sample(Some(3), Some((5, "aa".into())), "healthy", 0);
        assert!(a.report().alerts.is_empty());
        a.sample_connections(Some((4, Some(("198.51.0.0/16".into(), 3)))), 0);
        a.sample(Some(5), Some((5, "aa".into())), "healthy", 0);
        assert_eq!(a.report().alerts.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["range_concentrated"], "the wrapper raises through the same channel");
    }

    /// Samples `t` as the live sampler does, every `SAMPLE_EVERY` from `from` to `to` (both after `T0`). The tip is at `height(secs)`. Returns what was
    /// raised at each sample, with its time.
    fn sampled(t: &mut Tracker, from: u64, to: u64, height: impl Fn(u64) -> u64) -> Vec<(u64, Vec<Alert>)> {
        let step = SAMPLE_EVERY.as_secs();
        (from / step + 1..=to / step)
            .map(|i| {
                let secs = i * step;
                let h = height(secs);
                t.observe_tip(T0 + secs, Some((h, format!("h{h}"))), "healthy");
                t.evaluate(T0 + secs, 0);
                (secs, classify(&t.signals(T0 + secs)))
            })
            .collect()
    }

    /// Whoever holds every connection claims no more work and lets one block through every 599 s. `stale` never fires, `work_not_arriving` has no claim to go
    /// on. `blocks_slow` fires once a whole window has been watched, and nothing else does.
    #[test]
    fn alerts_blocks_slow_sees_one_block_every_599_s_that_nothing_else_sees() {
        let mut t = base(2);
        let seen = sampled(&mut t, 0, 6 * ALERT_SLOW_WINDOW_SECS, |secs| 5 + secs / 599);
        for (secs, raised) in &seen {
            let expected: &[Alert] = if *secs < ALERT_SLOW_WINDOW_SECS { &[] } else { &[Alert::BlocksSlow] };
            assert_eq!(raised, expected, "{secs} s");
        }
        assert!(t.report().alerts[0].detail.contains("in 27 target intervals") && t.report().alerts[0].detail.contains("fewer than 7"), "{:?}", t.report());
        // blocks come normally again: it clears once the window holds a quarter of the expected blocks
        let end = 6 * ALERT_SLOW_WINDOW_SECS;
        let high = 5 + end / 599;
        let seen = sampled(&mut t, end, end + ALERT_SLOW_WINDOW_SECS, |secs| high + (secs - end) / AGC_TARGET_BLOCK_TIME);
        assert!(seen.iter().filter(|(secs, _)| *secs >= end + 7 * AGC_TARGET_BLOCK_TIME).all(|(_, raised)| raised.is_empty()), "{seen:?}");
        assert!(t.report().alerts.is_empty());
    }

    /// Where the limit sits: 7 blocks in the window are enough, 6 are not.
    #[test]
    fn alerts_blocks_slow_is_raised_under_a_quarter_of_the_expected_blocks() {
        for (gained, expected) in [(6, vec![Alert::BlocksSlow]), (7, vec![])] {
            let mut t = base(2);
            t.observe_tip(T0 + ALERT_SLOW_WINDOW_SECS - 1, Some((5 + gained, "bb".into())), "healthy");
            assert!(raised_at(&mut t, T0 + ALERT_SLOW_WINDOW_SECS - 1).is_empty(), "not before a whole window");
            assert_eq!(raised_at(&mut t, T0 + ALERT_SLOW_WINDOW_SECS), expected, "{gained} blocks");
        }
    }

    /// An honest network: blocks as a Poisson process at one per target interval (a fixed seed, about two months of blocks).
    #[test]
    fn alerts_blocks_slow_is_quiet_for_a_seeded_honest_series() {
        let mut state = 0x9e37_79b9_7f4a_7c15_u64;
        // In one sample step the number of blocks is Poisson with this mean; drawn by inversion.
        let mean = SAMPLE_EVERY.as_secs() as f64 / AGC_TARGET_BLOCK_TIME as f64;
        let mut t = base(2);
        let mut height = 5_u64;
        for i in 1..=1_000_000_u64 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            let u = (state >> 11) as f64 / (1_u64 << 53) as f64;
            let (mut blocks, mut term) = (0_u64, (-mean).exp());
            let mut below = term;
            while u > below {
                blocks += 1;
                term *= mean / blocks as f64;
                below += term;
            }
            height += blocks;
            let at = T0 + i * SAMPLE_EVERY.as_secs();
            t.observe_tip(at, Some((height, format!("h{height}"))), "healthy");
            let s = t.signals(at);
            // the count itself, not only the alert: `stale` would hide an alarm raised beside it
            assert!(
                s.watched_above_genesis_for < ALERT_SLOW_WINDOW_SECS || s.gained_in_slow_window * ALERT_RATE_DIVISOR >= ALERT_SLOW_WINDOW_BLOCKS,
                "{} blocks in the window at sample {i}",
                s.gained_in_slow_window
            );
            assert!(!classify(&s).contains(&Alert::BlocksSlow));
        }
        assert!(height > 80_000, "the series has its blocks: {height}");
    }

    /// Quiet at the genesis however long the node waits there, for a whole window after its first block, and while it catches up.
    #[test]
    fn alerts_blocks_slow_is_quiet_at_the_genesis_and_while_catching_up() {
        let mut t = Tracker::new();
        // waiting for the launch, so that `stale` says nothing that could hide an alarm
        t.set_genesis_stamp(u64::MAX);
        t.observe_peers(T0, 2);
        t.observe_tip(T0, Some((0, "gg".into())), "healthy");
        let launch = 3 * ALERT_SLOW_WINDOW_SECS;
        let seen = sampled(&mut t, 0, launch, |_| 0);
        assert!(seen.iter().all(|(_, raised)| raised.is_empty()), "{seen:?}");
        // blocks start, slowly: not judged before a whole window of them has been watched
        let seen = sampled(&mut t, launch, launch + 2 * ALERT_SLOW_WINDOW_SECS, |secs| 1 + (secs - launch) / 599);
        let first = launch + SAMPLE_EVERY.as_secs();
        for (secs, raised) in &seen {
            assert_eq!(raised.is_empty(), *secs < first + ALERT_SLOW_WINDOW_SECS, "{secs} s: {raised:?}");
        }
        // a catch-up: many blocks a sample, for longer than a window
        let mut behind = base(2);
        let seen = sampled(&mut behind, 0, 3 * ALERT_SLOW_WINDOW_SECS, |secs| 5 + secs);
        assert!(seen.iter().all(|(_, raised)| raised.is_empty()), "{seen:?}");
    }

    /// Every alert that already explains a slow tip is named instead, and a node that is not healthy raises nothing about its rate.
    #[test]
    fn alerts_blocks_slow_is_not_raised_beside_a_more_specific_alert() {
        let slow = |change: fn(&mut Signals)| {
            let mut t = base(2);
            t.observe_tip(T0 + ALERT_SLOW_WINDOW_SECS - 1, Some((6, "bb".into())), "healthy");
            let mut s = t.signals(T0 + ALERT_SLOW_WINDOW_SECS);
            change(&mut s);
            classify(&s)
        };
        assert_eq!(slow(|_| {}), [Alert::BlocksSlow]);
        assert_eq!(slow(|s| s.tip_changed_at = Some(s.now - ALERT_STALE_SECS)), [Alert::Stale]);
        assert_eq!(slow(|s| s.last_claim_more_work = Some(s.now)), [Alert::WorkNotArriving]);
        assert_eq!(slow(|s| s.gate_run_since = Some(s.now - ALERT_GATE_HELD_SECS)), [Alert::GateHeld]);
        assert_eq!(slow(|s| s.health = HealthKind::Stuck), [Alert::CannotFollow]);
        assert_eq!(
            slow(|s| {
                s.peers = Some(0);
                s.peers_zero_since = Some(s.now - ALERT_NO_PEERS_SECS);
            }),
            [Alert::NoPeers]
        );
        // no connection, not yet for long enough to say `no_peers`
        assert!(slow(|s| s.peers = Some(0)).is_empty());
        for health in [HealthKind::Poisoned, HealthKind::Unavailable, HealthKind::Unknown] {
            let mut s = base(2).signals(T0 + ALERT_SLOW_WINDOW_SECS);
            s.health = health;
            s.tip_changed_at = None;
            assert!(classify(&s).is_empty(), "{health:?}");
        }
    }

    /// The gains are kept for one long window and no longer: one entry a sample at most.
    #[test]
    fn alerts_the_gains_kept_are_bounded() {
        let mut t = base(2);
        sampled(&mut t, 0, 3 * ALERT_SLOW_WINDOW_SECS, |secs| 5 + secs);
        assert_eq!(t.gains.len() as u64, ALERT_SLOW_WINDOW_SECS / SAMPLE_EVERY.as_secs());
        assert_eq!(t.gains.len(), 324);
    }

    /// A node with its tip at `height`, told of another chain by `peer`.
    fn told(t: &mut Tracker, now: u64, peer: &str, named: bool, height: u64) {
        t.note_other_chain(now, peer.into(), named, height, true);
    }

    fn at_height(t: &mut Tracker, now: u64, height: u64) -> Vec<String> {
        t.observe_tip(now, Some((height, format!("h{height}"))), "healthy");
        t.evaluate(now, now)
    }

    #[test]
    fn alerts_other_chain_is_raised_in_two_levels_and_shows_the_blocks_left() {
        let mut t = base(3);
        told(&mut t, T0, "aaaa", false, 100);
        let lines = at_height(&mut t, T0, 400);
        assert_eq!(lines.len(), 1, "{lines:?}");
        for part in ["AGC_ALERT raise other_chain_claimed", "peer aaaa (dialled by this node)", "after block 100", "300 blocks past", "1140 are left", "Nobody has proven"] {
            assert!(lines[0].contains(part), "{part}: {lines:?}");
        }
        assert!(at_height(&mut t, T0 + 5, 100 + ALERT_NO_WAY_BACK_BLOCKS - 1).is_empty());
        assert!(t.report().alerts[0].detail.contains("361 are left"), "{:?}", t.report());
        let lines = at_height(&mut t, T0 + 10, 100 + ALERT_NO_WAY_BACK_BLOCKS);
        assert!(lines.len() == 1 && lines[0].starts_with("AGC_ALERT raise no_way_back_soon") && lines[0].contains("360 are left"), "{lines:?}");
        assert_eq!(raised_at(&mut t, T0 + 10), [Alert::OtherChainClaimed, Alert::NoWayBackSoon]);
    }

    #[test]
    fn alerts_other_chain_clears_when_nobody_says_so_or_the_node_has_gone_back() {
        let mut t = base(3);
        told(&mut t, T0, "aaaa", true, 100);
        assert_eq!(at_height(&mut t, T0, 400).len(), 1);
        assert!(at_height(&mut t, T0 + ALERT_OTHER_CHAIN_SECS, 401).is_empty());
        assert_eq!(at_height(&mut t, T0 + ALERT_OTHER_CHAIN_SECS + 1, 402), ["AGC_ALERT clear other_chain_claimed"]);

        let mut t = base(3);
        told(&mut t, T0, "aaaa", true, 100);
        assert_eq!(at_height(&mut t, T0, 400).len(), 1);
        assert_eq!(at_height(&mut t, T0 + 5, 100), ["AGC_ALERT clear other_chain_claimed"]);
    }

    /// A peer that says so and takes it back at every question, and a second one that does the same in between, cost two lines and then two more.
    #[test]
    fn alerts_other_chain_costs_a_liar_few_lines() {
        let mut t = base(3);
        let mut lines = Vec::new();
        for now in (T0..T0 + 600).step_by(20) {
            told(&mut t, now, if now % 40 == 0 { "aaaa" } else { "bbbb" }, false, 100);
            lines.extend(at_height(&mut t, now, 400));
        }
        assert_eq!(lines.len(), 1, "{lines:?}");
        for now in (T0 + 600..T0 + 1_300).step_by(5) {
            lines.extend(at_height(&mut t, now, 400));
        }
        lines.retain(|line| line.contains("other_chain"));
        assert_eq!(lines.len(), 2, "{lines:?}");
    }

    /// A liar with the deepest parting does not take the operator's own peer out of the text, and no crowd makes it long.
    #[test]
    fn alerts_other_chain_names_the_operators_peers_first() {
        let mut t = base(3);
        for liar in ["l1", "l2", "l3", "l4"] {
            told(&mut t, T0, liar, false, 1);
        }
        told(&mut t, T0, "mine", true, 300);
        let lines = at_height(&mut t, T0, 400);
        assert!(lines[0].contains("claims: peer mine (named by the operator)") && lines[0].contains("and 2 more"), "{lines:?}");
    }

    /// The incident runbook is what an operator opens on `AGC_ALERT raise` (DW-2410): every alert has a row there, and no row names one that is gone.
    #[test]
    fn the_incident_runbook_has_a_row_for_every_alert() {
        let runbook = include_str!("../../../../docs/operations/incident-runbook.md");
        let (_, section) = runbook.split_once("\n## 1. ").expect("the runbook's section on the alerts");
        let section = section.split("\n## ").next().unwrap_or_default();
        let mut rows: Vec<&str> = section.lines().filter_map(|line| line.strip_prefix("| `")?.split_once('`')).map(|(name, _)| name).collect();
        let mut names: Vec<&str> = Alert::ALL.iter().map(|a| a.name()).collect();
        rows.sort_unstable();
        names.sort_unstable();
        assert_eq!(rows, names, "docs/operations/incident-runbook.md section 1: one row for each alert");
    }

    /// ⛔ The alerts are a view: no other file of the node reads the tracker back into a decision. Only the feeders (`agc_peer_sync.rs`, `lib.rs`) and the route name it.
    #[test]
    fn alerts_story_16_20_no_decision_reads_an_alert() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let allowed = ["alerts.rs", "agc_peer_sync.rs", "lib.rs", "get_agc_alerts.rs"];
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let name = p.file_name().unwrap().to_str().unwrap();
                    let src = std::fs::read_to_string(&p).unwrap();
                    if !allowed.contains(&name) {
                        assert!(!src.contains("alerts::global") && !src.contains("crate::alerts"), "{name} reads the alerts");
                    }
                }
            }
        }
        // the feeders only WRITE (note_*, sample); nothing calls `.report()` outside the route
        let peer_sync = include_str!("agc_peer_sync.rs");
        assert!(!peer_sync.contains("alerts::global().report"), "the peer sync must not read an alert back");
    }
}
