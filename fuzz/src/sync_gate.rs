//! Story 20.20 (D-834, AGC-09, AGC-24, package T-3): **the sync gate as a state machine, under any order of events an attacker picks.**
//!
//! A byte string is a script of events over the node's REAL gate (`agc_node::agc_sync_gate::SyncGate`, reached through the `fuzzing`-gated `agc_node::fuzz_entry`): a peer
//! offers (asks for the gate), time passes, a holder verifies a step, its sync moves the tip, ends or is cancelled, a peer is forgotten or a connection list is applied, a
//! stale ticket (one whose gate was taken from it) is dropped. **The clock is injected** (the gate takes `now` on every call: nothing sleeps), and the harness plays the part
//! the node's sync loop plays (it ends a holder with no verified work at [`ZERO_WORK_LIMIT`] and any holder at [`MAX_TURN`], the two limits `agc_peer_sync::sync_and_report`
//! keeps; it drops a ticket whose gate was pre-empted; it credits a peer as proven only when its sync finished with verified work and a moved tip). After EVERY step
//! [`violations`] reads what can be seen and asserts:
//!
//! 1. **one holder:** at most one ticket in the harness's hands is one the gate has not taken away, and the gate says it is held exactly when there is one;
//! 2. **every waiter is granted within the bound of Story 20.10:** a peer THIS NODE DIALED that keeps asking (its asks never more than the waiter's time-to-live apart) and is
//!    not forgotten is granted within `dialled_grant_bound(d, MAX_TURN)` (`agc_sync_gate.rs`: `DIALLED_PERIOD + d x (turn + WAITER_TTL) + WAITER_TTL`, `d` the dialed peers of
//!    the script, here [`DIALLED`], at most `MAX_DIALLED_WAITERS` 16), whatever the strangers and proven peers do;
//! 3. **no standing without a finished sync:** a peer is proven (the ledger holds it, `class_of` reads it) only if one of its syncs finished with verified work and a moved
//!    tip; a gate that was taken from a sync, a sync that verified nothing and one that was cancelled credit nobody. A pre-empted lease reads zero verified work, and a lease that
//!    carries verified work is never pre-empted (Story 18.8, DW-603);
//! 4. **the state stays bounded:** the waiter table never holds more peers than there are (and never more than the gate's own 1,024).
//!
//! Each invariant is a field of [`Observed`], and `tests/story_20_20.rs` shows each FAILING on a hand-made bad state, so a green run is not vacuous. `[CANDIDATE]`; nothing
//! clears I-9. The gate is node policy, never consensus.
use agc_node::fuzz_entry::{dialled_grant_bound, Admit, GateTicket, Lease, SyncGate, MAX_TURN, ZERO_WORK_LIMIT};
use std::{
    collections::HashSet,
    net::{IpAddr, Ipv4Addr},
    sync::{atomic::Ordering, Arc},
    time::Duration,
};
use tari_comms::{connection_manager::PoolAddressGroup, peer_manager::NodeId};
use tari_core::{agc_service::ProvenLedger, base_node::sync::agc_sync::PREEMPTED_FLAG};
use tokio::time::Instant;

/// The peers of a script: the first [`DIALLED`] are peers this node dialed, the rest are inbound strangers (address ranges `10.0.0.0/16` to `10.3.0.0/16`, and none for every
/// seventh).
pub const PEERS: usize = 24;
pub const DIALLED: usize = 6;
/// The most events of one script (more bytes are ignored).
pub const MAX_EVENTS: usize = 600;
/// The gate's own cap on waiters (`MAX_WAITERS` in `agc_sync_gate.rs`, private): the table of this harness is far below it, and the bound is checked against both.
pub const GATE_WAITER_CAP: usize = 1_024;
/// The largest single allocation of one whole script (a flat figure: the gate holds a few maps of at most [`PEERS`] entries, the ledger reserves its table once).
pub const SYNC_GATE_ALLOC_LIMIT: usize = 4 << 20;

/// The events, as the first byte of one (`byte % 9`), with the bytes each reads after it.
pub const OP_ASK: u8 = 0; // peer
pub const OP_ADVANCE: u8 = 1; // seconds, shift: seconds << (shift % 6)
pub const OP_PROGRESS: u8 = 2; // the holder verifies one step
pub const OP_TIP_MOVED: u8 = 3; // the holder's sync applied a block
pub const OP_FINISH: u8 = 4; // the holder's sync ends: credited only with verified work and a moved tip
pub const OP_CANCEL: u8 = 5; // the holder's sync is cancelled or fails: credited never
pub const OP_FORGET: u8 = 6; // peer (not heavier, boxed or not followed)
pub const OP_RETAIN: u8 = 7; // three bytes: a mask of the connected peers
pub const OP_DROP_STALE: u8 = 8; // the oldest ticket whose gate was taken from it ends

/// The waiter's time-to-live, derived from the gate's own stated bound (`dialled_grant_bound(0, 0) = DIALLED_PERIOD + WAITER_TTL`), so no private constant is read.
pub fn waiter_ttl() -> Duration {
    dialled_grant_bound(0, Duration::ZERO) - agc_node::fuzz_entry::DIALLED_PERIOD
}

/// The stated bound for the dialed peers of a script.
pub fn stated_bound() -> Duration {
    dialled_grant_bound(DIALLED as u32, MAX_TURN)
}

/// What the harness can see after a step. A field is one invariant (the numbers are what the gate and the harness read, never a copy of the gate's state).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Observed {
    /// Tickets in the harness's hands that the gate has NOT taken away. Invariant 1: at most one.
    pub live_unpreempted: usize,
    /// What `SyncGate::is_held` says.
    pub is_held: bool,
    /// Invariant 4: `SyncGate::waiting`, and the number of peers there are.
    pub waiting: usize,
    pub peers: usize,
    /// Invariant 3: peers the gate (ledger or `class_of`) reads as proven that no finished sync earned.
    pub standing_without_sync: Vec<usize>,
    /// Invariant 3: leases that carried verified work and were pre-empted, and pre-empted leases that still read verified work.
    pub preempted_after_progress: usize,
    pub preempted_reads_work: usize,
    /// Invariant 2: `(peer, waited, bound)` of each dialed peer that asked, was refused and had waited longer than the bound.
    pub overdue: Vec<(usize, Duration, Duration)>,
    /// A grant made while the harness's current holder had NOT been pre-empted (a second holder, caught at the moment it was made).
    pub double_grants: usize,
}

/// The invariants, over what was seen. Empty means all hold.
pub fn violations(o: &Observed) -> Vec<String> {
    let mut v = Vec::new();
    if o.live_unpreempted > 1 {
        v.push(format!("one holder: {} tickets the gate has not taken away are held at once", o.live_unpreempted));
    }
    if o.double_grants > 0 {
        v.push(format!("one holder: the gate granted {} time(s) over a holder it had not pre-empted", o.double_grants));
    }
    if o.is_held != (o.live_unpreempted == 1) {
        v.push(format!("one holder: the gate says held={} and the harness holds {} live ticket(s)", o.is_held, o.live_unpreempted));
    }
    for (p, waited, bound) in &o.overdue {
        v.push(format!("the bound: dialed peer {p} asked after {waited:?} and was refused (the stated bound is {bound:?})"));
    }
    for p in &o.standing_without_sync {
        v.push(format!("no standing without a finished sync: peer {p} is read as proven and no finished sync earned it"));
    }
    if o.preempted_after_progress > 0 {
        v.push(format!("{} lease(s) that carried verified work were pre-empted (a sync that verified a header is never pre-empted)", o.preempted_after_progress));
    }
    if o.preempted_reads_work > 0 {
        v.push(format!("{} pre-empted lease(s) still read verified work", o.preempted_reads_work));
    }
    if o.waiting > o.peers.min(GATE_WAITER_CAP) {
        v.push(format!("bounded state: {} waiters kept for {} peers (cap {GATE_WAITER_CAP})", o.waiting, o.peers));
    }
    v
}

struct Held {
    peer: usize,
    ticket: GateTicket,
    lease: Lease,
    since: Instant,
    progressed: bool,
}

fn key(peer: usize) -> [u8; NodeId::byte_size()] {
    let mut b = [0u8; NodeId::byte_size()];
    b[..8].copy_from_slice(&(peer as u64 + 1).to_le_bytes());
    b
}

fn node(peer: usize) -> NodeId {
    NodeId::try_from(key(peer).as_slice()).expect("a node id of the right length")
}

fn range_of(peer: usize) -> Option<PoolAddressGroup> {
    if peer < DIALLED || peer % 7 == 0 {
        None
    } else {
        Some(PoolAddressGroup::Ip(IpAddr::V4(Ipv4Addr::new(10, (peer % 4) as u8, 0, 0))))
    }
}

/// What a script did, for a test to read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub events: usize,
    pub grants: usize,
    pub preemptions: usize,
    pub credited: usize,
    /// The longest a dialed peer's streak of asks went before it was granted.
    pub longest_dialled_wait: Duration,
}

struct Run {
    gate: Arc<SyncGate>,
    ledger: Arc<ProvenLedger>,
    now: Instant,
    bound: Duration,
    cur: Option<Held>,
    stale: Vec<Held>,
    credited: [bool; PEERS],
    streak: [Option<Instant>; PEERS],
    last_ask: [Option<Instant>; PEERS],
    pending_overdue: Vec<(usize, Duration, Duration)>,
    pending_double: usize,
    out: Outcome,
}

fn flagged(lease: &Lease) -> bool {
    lease.progress.load(Ordering::SeqCst) & PREEMPTED_FLAG != 0
}

impl Run {
    fn new(bound: Duration) -> Self {
        let ledger = Arc::new(ProvenLedger::new());
        Run {
            gate: SyncGate::new(ledger.clone()),
            ledger,
            now: Instant::now(),
            bound,
            cur: None,
            stale: Vec::new(),
            credited: [false; PEERS],
            streak: [None; PEERS],
            last_ask: [None; PEERS],
            pending_overdue: Vec::new(),
            pending_double: 0,
            out: Outcome::default(),
        }
    }

    /// The holder's sync ends. `finished`: it ended well, so it is credited if (and only if) it earned it: verified work AND a moved tip.
    fn end_holder(&mut self, finished: bool) {
        let Some(h) = self.cur.take() else { return };
        if finished && h.lease.verified() > 0 && h.lease.moved_tip.load(Ordering::SeqCst) {
            self.ledger.record(&key(h.peer));
            if !self.credited[h.peer] {
                self.out.credited += 1;
            }
            self.credited[h.peer] = true;
        }
        drop(h.ticket);
    }

    /// Time passes. The harness plays the sync loop: a holder with no verified work ends at [`ZERO_WORK_LIMIT`], any holder at [`MAX_TURN`], each at its own instant.
    fn advance(&mut self, secs: u64) {
        let target = self.now + Duration::from_secs(secs);
        loop {
            let deadline = self.cur.as_ref().map(|h| h.since + if h.lease.verified() == 0 { ZERO_WORK_LIMIT } else { MAX_TURN });
            match deadline {
                Some(d) if d <= target => {
                    self.now = d.max(self.now);
                    self.end_holder(false);
                },
                _ => {
                    self.now = target;
                    break;
                },
            }
        }
    }

    fn ask(&mut self, peer: usize) {
        if self.cur.as_ref().is_some_and(|h| h.peer == peer) {
            return; // a peer in its sync is not polled
        }
        let dialled = peer < DIALLED;
        let now = self.now;
        if dialled {
            if self.last_ask[peer].is_none_or(|t| now.saturating_duration_since(t) > waiter_ttl()) {
                self.streak[peer] = Some(now);
            }
            self.last_ask[peer] = Some(now);
        }
        let n = node(peer);
        let range = range_of(peer);
        let class = self.gate.class_of_in(&n, dialled, range, now);
        match self.gate.request_in(&n, class, dialled, range, now) {
            Admit::Granted(ticket) => {
                self.out.grants += 1;
                if let Some(old) = self.cur.take() {
                    if flagged(&old.lease) {
                        self.out.preemptions += 1;
                    } else {
                        self.pending_double += 1;
                    }
                    self.stale.push(old);
                }
                if dialled {
                    if let Some(t) = self.streak[peer].take() {
                        self.out.longest_dialled_wait = self.out.longest_dialled_wait.max(now.saturating_duration_since(t));
                    }
                }
                let lease = ticket.lease().clone();
                self.cur = Some(Held { peer, ticket, lease, since: now, progressed: false });
            },
            Admit::Busy => {
                if let Some(t) = self.streak[peer].filter(|_| dialled) {
                    let waited = now.saturating_duration_since(t);
                    if waited > self.bound {
                        self.pending_overdue.push((peer, waited, self.bound));
                    }
                }
            },
        }
        // the harness stands in for the sync that sees its gate taken: keep a few tickets stale, drop the rest
        while self.stale.len() > 4 {
            self.stale.remove(0);
        }
    }

    fn observe(&mut self) -> Observed {
        let live = |h: &Held| !flagged(&h.lease);
        let all: Vec<&Held> = self.cur.iter().chain(self.stale.iter()).collect();
        let mut standing = Vec::new();
        for p in 0..PEERS {
            let k = key(p);
            let proven = self.ledger.contains(&k) || self.gate.class_of(&node(p), false) == agc_node::fuzz_entry::Class::Proven;
            if proven && !self.credited[p] {
                standing.push(p);
            }
        }
        Observed {
            live_unpreempted: all.iter().filter(|h| live(h)).count(),
            is_held: self.gate.is_held(),
            waiting: self.gate.waiting(),
            peers: PEERS,
            standing_without_sync: standing,
            preempted_after_progress: all.iter().filter(|h| !live(h) && h.progressed).count(),
            preempted_reads_work: all.iter().filter(|h| !live(h) && h.lease.verified() != 0).count(),
            overdue: std::mem::take(&mut self.pending_overdue),
            double_grants: std::mem::take(&mut self.pending_double),
        }
    }
}

/// Run a script against the real gate; `Err` is the first step after which an invariant failed (the step and the violations).
pub fn run_script(data: &[u8]) -> Result<Outcome, String> {
    run_script_with_bound(data, stated_bound())
}

/// [`run_script`] with the bound a dialed peer's wait is held to given by the caller (a test passes a shorter one to show the check can fail).
pub fn run_script_with_bound(data: &[u8], bound: Duration) -> Result<Outcome, String> {
    let mut run = Run::new(bound);
    let mut at = 0usize;
    let next = |at: &mut usize| -> u8 {
        let b = data.get(*at).copied().unwrap_or(0);
        *at += 1;
        b
    };
    while at < data.len() && run.out.events < MAX_EVENTS {
        let op = next(&mut at) % 9;
        run.out.events += 1;
        match op {
            OP_ASK => {
                let p = next(&mut at) as usize % PEERS;
                run.ask(p);
            },
            OP_ADVANCE => {
                let secs = u64::from(next(&mut at));
                let shift = next(&mut at) % 6;
                run.advance(secs << shift);
            },
            OP_PROGRESS => {
                if let Some(h) = run.cur.as_mut() {
                    if !flagged(&h.lease) {
                        h.lease.progress.fetch_add(1, Ordering::SeqCst);
                        h.progressed = true;
                    }
                }
            },
            OP_TIP_MOVED => {
                if let Some(h) = run.cur.as_ref() {
                    h.lease.note_tip_moved();
                }
            },
            OP_FINISH => run.end_holder(true),
            OP_CANCEL => run.end_holder(false),
            OP_FORGET => {
                let p = next(&mut at) as usize % PEERS;
                run.gate.forget(&node(p));
                run.streak[p] = None;
                run.last_ask[p] = None;
            },
            OP_RETAIN => {
                let mask = u32::from(next(&mut at)) | u32::from(next(&mut at)) << 8 | u32::from(next(&mut at)) << 16;
                let connected: HashSet<NodeId> = (0..PEERS).filter(|p| mask >> p & 1 == 1).map(node).collect();
                run.gate.retain_connected(&connected);
                for p in (0..PEERS).filter(|p| mask >> p & 1 == 0) {
                    run.streak[p] = None;
                    run.last_ask[p] = None;
                }
            },
            _ => {
                if !run.stale.is_empty() {
                    run.stale.remove(0);
                }
            },
        }
        let seen = run.observe();
        let bad = violations(&seen);
        if !bad.is_empty() {
            return Err(format!("after event {} (op {op}, byte {at}): {}", run.out.events, bad.join("; ")));
        }
    }
    Ok(run.out)
}
