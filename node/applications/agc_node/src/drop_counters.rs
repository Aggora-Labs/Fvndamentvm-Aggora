// Copyright 2026. The AggoraCoin Project
//
// ⭐ **Story 16.30 (D-823): nothing is dropped in silence.** Tonight a node dropped an admitted payment and said so at debug (DW-1037). From now on every place
// the node's relay, block push and peer sync gives up on, skips or does not send something has a NAMED reason, its own counter, and one rate-limited warn.
//
// - One [`DropReason`] per drop point; one process-wide atomic per reason (the pattern of Story 16.27's census). The names are stable strings: a reader (the
//   health route's `drop_counts`, the status line, the digest, an alert) matches on them.
// - [`Kind`] says whether the site is a **drop** (an item the node will not send, warned), a **deferral** (retried, so not lost) or a **supersession** (no
//   longer wanted). Only a drop warns.
// - At most one warn per reason per [`WARN_EVERY`] (the relay's constant, which is `tari_core`'s `DROP_WARN_EVERY`: one number for the node). The warn names
//   the reason and how many since the last warn; the counter counts every one.
// - ⛔ **Report-only.** Nothing in the node reads a counter back into a decision (`no_decision_reads_a_counter` greps for it). The counters are cumulative
//   since process start; the health route's `counted_since` tells the reader when, and a reader keeps two samples and subtracts.
//
// The junk-proof defence's three reasons (`junk.*`) live in `tari_core` (`JunkDrop`) and reach the health route through `DrivenJunkCounters`.
use std::{
    fmt::Display,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{Duration, Instant},
};

use log::*;

const LOG_TARGET: &str = "agc::drops";

/// One warn per reason per this long. It is the relay's constant, and that is `tari_core`'s `DROP_WARN_EVERY`.
pub const WARN_EVERY: Duration = crate::agc_relay::WARN_EVERY;

/// What kind of site a reason is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An admitted item or block the node will not send (this time). Counted and warned.
    Drop,
    /// Not done now and retried later: nothing is lost. Counted, not warned.
    Deferral,
    /// Not done because it is no longer wanted (a block that is no longer the tip). Counted, not warned.
    Supersession,
}

macro_rules! reasons {
    ($($variant:ident => ($name:literal, $kind:ident)),+ $(,)?) => {
        /// Why the node did not send, or stopped trying to send, something it had.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum DropReason { $($variant),+ }

        impl DropReason {
            /// Every reason, in a fixed order.
            pub const ALL: &'static [DropReason] = &[$(DropReason::$variant),+];
            /// The stable name a reader matches on.
            pub const fn name(self) -> &'static str {
                match self { $(DropReason::$variant => $name),+ }
            }
            pub const fn kind(self) -> Kind {
                match self { $(DropReason::$variant => Kind::$kind),+ }
            }
        }
    };
}

reasons! {
    // The item relay (`agc_relay.rs`).
    RelayNoConnectionList => ("relay.no_connection_list", Drop),
    RelayQueueFull => ("relay.queue_full", Drop),
    RelayAttemptsSpent => ("relay.attempts_spent", Drop),
    RelayRetryWindow => ("relay.retry_window", Drop),
    RelayRetryQueueFull => ("relay.retry_queue_full", Drop),
    RelayDeferred => ("relay.deferred", Deferral),
    // The block push (`agc_block_relay.rs`).
    BlockRelayQueueFull => ("block_relay.queue_full", Drop),
    BlockRelayTipUnreadable => ("block_relay.tip_unreadable", Drop),
    BlockRelaySuperseded => ("block_relay.superseded", Supersession),
    BlockRelayNoConnectionList => ("block_relay.no_connection_list", Drop),
    BlockRelayNoPermit => ("block_relay.no_permit", Drop),
    BlockRelaySendFailed => ("block_relay.send_failed", Drop),
    BlockRelayOverFrame => ("block_relay.over_frame", Deferral),
    // A block a running sync has more behind: the one the sync ends on is announced instead.
    BlockRelayCatchingUp => ("block_relay.catching_up", Deferral),
    // The peer sync (`agc_peer_sync.rs`).
    SyncNoConnectionList => ("sync.no_connection_list", Drop),
    SyncNoWorkBox => ("sync.no_work_box", Drop),
    SyncCeiling => ("sync.ceiling", Drop),
    // A peer whose branch this node cannot take from here (past the rewind cap, or a cut branch that is not heavier): asked again after the short period.
    SyncSetAside => ("sync.set_aside", Deferral),
    // Story 20.25: a poll the sync gate turned away because another sync holds it (retried at the next poll). The `gate_held` alert reads a run of these.
    SyncGateBusy => ("sync.gate_busy", Deferral),
}

const N: usize = 19;
// `N` is the number of reasons above; the test `all_is_the_array_length` checks it against `ALL`.

#[allow(clippy::declare_interior_mutable_const)]
const ZERO: AtomicU64 = AtomicU64::new(0);
static COUNTS: [AtomicU64; N] = [ZERO; N];

/// The rate limiter of one reason's warn: pure of the clock, so a test gives it synthetic instants.
#[derive(Clone, Copy, Debug)]
pub struct WarnGate {
    last: Option<Instant>,
    reported: u64,
}

impl WarnGate {
    pub const fn new() -> Self {
        WarnGate { last: None, reported: 0 }
    }

    /// `Some(n)`: warn now, naming `n` drops since the last warn. `None`: the last warn was less than [`WARN_EVERY`] ago (or there is nothing new).
    pub fn due(&mut self, now: Instant, total: u64) -> Option<u64> {
        if total <= self.reported {
            return None;
        }
        if self.last.is_some_and(|l| now.saturating_duration_since(l) < WARN_EVERY) {
            return None;
        }
        let n = total - self.reported;
        self.reported = total;
        self.last = Some(now);
        Some(n)
    }
}

#[allow(clippy::declare_interior_mutable_const)]
const NEW_GATE: Mutex<WarnGate> = Mutex::new(WarnGate::new());
static GATES: [Mutex<WarnGate>; N] = [NEW_GATE; N];

fn index(reason: DropReason) -> usize {
    DropReason::ALL.iter().position(|r| *r == reason).expect("every reason is in ALL")
}

/// Count one drop, deferral or supersession, and warn (rate-limited) when it is a drop. `detail` says which peer or item and why.
pub fn note(reason: DropReason, detail: impl Display) {
    note_n_at(reason, 1, Instant::now(), detail);
}

/// [`note`] for `n` at once (the relay queue's drops are read as a difference).
pub fn note_n(reason: DropReason, n: u64, detail: impl Display) {
    if n > 0 {
        note_n_at(reason, n, Instant::now(), detail);
    }
}

/// [`note_n`] at a given instant. Returns whether a warn was written.
pub fn note_n_at(reason: DropReason, n: u64, now: Instant, detail: impl Display) -> bool {
    let i = index(reason);
    let total = COUNTS[i].fetch_add(n, Ordering::Relaxed) + n;
    if reason.kind() != Kind::Drop {
        debug!(target: LOG_TARGET, "{}: {detail}", reason.name());
        return false;
    }
    let due = GATES[i].lock().unwrap_or_else(|e| e.into_inner()).due(now, total);
    match due {
        Some(since) => {
            warn!(target: LOG_TARGET, "{}: {since} since the last warning (cumulative {total}); last: {detail}", reason.name());
            true
        },
        None => false,
    }
}

/// A test starts a reason's warn limiter afresh (another test in the process may have warned a moment ago).
#[cfg(test)]
pub(crate) fn reset_gate(reason: DropReason) {
    *GATES[index(reason)].lock().unwrap_or_else(|e| e.into_inner()) = WarnGate::new();
}

/// For tests: the counters belong to the whole test process, so a test that reads one, or does something that moves one, holds this for its whole length.
/// Otherwise it counts what another test does at the same moment. A test that failed while holding it does not fail the others.
#[cfg(test)]
pub(crate) fn counter_turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}

/// How many of `reason` since the process started.
pub fn count(reason: DropReason) -> u64 {
    COUNTS[index(reason)].load(Ordering::Relaxed)
}

/// Every reason and its count, in a fixed order: what the health route and the status line report.
pub fn snapshot() -> Vec<(&'static str, u64)> {
    DropReason::ALL.iter().map(|r| (r.name(), count(*r))).collect()
}

/// The reasons with a non-zero count, as `name=count` words for the status line (empty when nothing was dropped).
pub fn status_words() -> String {
    snapshot().into_iter().filter(|(_, n)| *n > 0).map(|(name, n)| format!("{name}={n}")).collect::<Vec<_>>().join(" ")
}

/// The connection list, or a counted drop under `reason` and `None`. The three relay loops use this one function for "I could not list connections".
pub fn list_or_drop<T, E: Display>(list: Result<Vec<T>, E>, reason: DropReason, what: &str) -> Option<Vec<T>> {
    match list {
        Ok(c) => Some(c),
        Err(e) => {
            note(reason, format!("no connection list; {what}: {e}"));
            None
        },
    }
}

/// A queue's own drop count (it drops its oldest when full) read as a difference: counts what is new since `reported`, and moves `reported`.
pub fn note_queue_drops(reason: DropReason, dropped_now: u64, reported: &mut u64) {
    if dropped_now > *reported {
        note_n(reason, dropped_now - *reported, "the queue was full and dropped its oldest admitted item(s) unsent (I-10: admission never waits for the relay)");
        *reported = dropped_now;
    }
}

/// Every reason's name, for a reader that wants the list without the counts (and for the health route's tests).
pub fn names() -> Vec<&'static str> {
    DropReason::ALL.iter().map(|r| r.name()).collect()
}

#[cfg(test)]
pub(crate) mod testing {
    use super::*;

    /// A reason's count now, for a delta: `let before = count(r); ...; assert_eq!(count(r) - before, 1)`. The process-wide set is shared by every test in the
    /// binary, so these tests are run with `--test-threads=1` (the crate's recipe).
    pub fn moved(reason: DropReason, before: u64) -> u64 {
        count(reason) - before
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_is_the_array_length() {
        assert_eq!(DropReason::ALL.len(), N);
        let mut names = names();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), N, "every reason has its own name");
        for n in names {
            assert!(n.contains('.') && n == n.to_lowercase(), "{n}: stable lower-case dotted names");
        }
    }

    /// A warn fires once per reason per `WARN_EVERY`; the counter counts both. Time is synthetic.
    #[test]
    fn a_warn_twice_inside_warn_every_writes_one_line_and_counts_both() {
        let _turn = crate::drop_counters::counter_turn();
        let r = DropReason::SyncCeiling;
        reset_gate(r);
        let before = count(r);
        let t0 = Instant::now();
        assert!(note_n_at(r, 1, t0, "first"), "the first drop warns");
        assert!(!note_n_at(r, 1, t0 + WARN_EVERY - Duration::from_millis(1), "second"), "the second inside WARN_EVERY does not");
        assert_eq!(count(r) - before, 2, "both are counted");
        assert!(note_n_at(r, 1, t0 + WARN_EVERY, "third"), "past WARN_EVERY it warns again, naming the ones since");
    }

    #[test]
    fn the_warn_names_how_many_since_the_last() {
        let mut g = WarnGate::new();
        let t0 = Instant::now();
        assert_eq!(g.due(t0, 1), Some(1));
        assert_eq!(g.due(t0 + WARN_EVERY / 2, 5), None);
        assert_eq!(g.due(t0 + WARN_EVERY, 5), Some(4));
        assert_eq!(g.due(t0 + WARN_EVERY * 3, 5), None, "nothing new, nothing to say");
    }

    /// A deferral and a supersession are counted and never warned: they are not drops.
    #[test]
    fn a_deferral_and_a_supersession_count_without_a_warn() {
        let _turn = crate::drop_counters::counter_turn();
        for r in [DropReason::RelayDeferred, DropReason::BlockRelaySuperseded, DropReason::BlockRelayOverFrame] {
            assert_ne!(r.kind(), Kind::Drop);
            let before = count(r);
            assert!(!note_n_at(r, 1, Instant::now(), "x"));
            assert_eq!(count(r) - before, 1);
        }
    }

    #[test]
    fn a_failed_connection_list_is_a_counted_drop_and_a_good_one_is_not() {
        let _turn = crate::drop_counters::counter_turn();
        let r = DropReason::RelayNoConnectionList;
        let before = count(r);
        assert_eq!(list_or_drop::<u8, String>(Ok(vec![1]), r, "x"), Some(vec![1]));
        assert_eq!(count(r), before);
        assert_eq!(list_or_drop::<u8, String>(Err("boom".into()), r, "an admitted item goes unsent"), None);
        assert_eq!(count(r) - before, 1);
    }

    #[test]
    fn a_queue_that_dropped_is_counted_once_by_the_difference() {
        let _turn = crate::drop_counters::counter_turn();
        let r = DropReason::RelayQueueFull;
        let before = count(r);
        let mut reported = 0;
        note_queue_drops(r, 0, &mut reported);
        assert_eq!(count(r), before);
        note_queue_drops(r, 3, &mut reported);
        note_queue_drops(r, 3, &mut reported);
        assert_eq!((count(r) - before, reported), (3, 3));
        note_queue_drops(r, 4, &mut reported);
        assert_eq!(count(r) - before, 4);
    }

    /// The counters are read by the report and the status line and by nothing that decides: no source line outside this file and the report routes names
    /// `count(`, `snapshot(` or `status_words(` of this module.
    #[test]
    fn no_decision_reads_a_counter() {
        let readers = ["drop_counters::count(", "drop_counters::snapshot(", "drop_counters::status_words(", "drop_counters::names("];
        // Story 20.25: `alerts.rs` reads `sync.gate_busy` for the `gate_held` alert: an alert is a view (the header's own list of readers), and `story_16_20_no_decision_reads_an_alert` keeps what it raises from being read back.
        let allowed = ["grpc/agc_digest_routes.rs", "commands/command/status.rs", "drop_counters.rs", "surface.rs", "alerts.rs"];
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for e in std::fs::read_dir(&dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                if p.extension().map_or(true, |x| x != "rs") {
                    continue;
                }
                let rel = p.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                if allowed.contains(&rel.as_str()) {
                    continue;
                }
                let src = std::fs::read_to_string(&p).unwrap();
                // Test code may read a counter to assert on it: only the code before the first test module is a decision path.
                let code = src.split("#[cfg(test)]\nmod ").next().unwrap();
                for r in readers {
                    assert!(!code.contains(r), "{rel}: a decision path reads a drop counter ({r})");
                }
            }
        }
    }
}
