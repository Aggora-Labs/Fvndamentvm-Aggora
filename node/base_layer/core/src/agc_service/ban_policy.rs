// Copyright 2026. The AggoraCoin Project
//
// Story 12.4 (D-213; `map-network.md` G1, G5, O7, O10; DW-257, DW-387, DW-385): **a fault has a consequence.**
//
// Before this story nothing on a live path disconnected or banned a peer: the sync loop logged a `PeerFault`, and the junk defence's
// `PeerAction::Drop` was discarded by its only caller. This module is the place the node decides which AGC verdicts (the junk defence, sync,
// pushed blocks and items) become a ban, and says for how long. It is NOT the only ban site (DW-569): inherited Tari code still bans
// on the comms and DHT path, outside this policy, until Stories 12.5c to 12.5e route it: `p2p/src/services/liveness/service.rs`
// (a malformed `PingPongMessage` is banned for ever, `u64::MAX`), `comms/core/src/protocol/messaging/protocol.rs`,
// `comms/dht/src/inbound/dht_handler/task.rs` (8 `ban_peer` calls), `comms/dht/src/actor.rs`, `comms/dht/src/inbound/decryption.rs`,
// `comms/dht/src/network_discovery/on_connect.rs` and `discovering.rs`. A ban costs an adversary one keygen, so bans only discipline
// honest-but-faulty peers (V12.4-5). It decides after a verdict the node already reached: 0 bytes on the wire, 0 verify time.
//
// ## The classes, by name
//
// - **Ban (`ban_period`, 2 h by default):** [`FaultClass::BadProofOfWork`] (a pushed block whose proof of work fails),
//   [`FaultClass::JunkDrop`] (the junk defence reached `DROP_SCORE`), [`FaultClass::ClaimNotMet`] (headers short of their claim, Story
//   12.3), [`FaultClass::MalformedItems`] (undecodable items, scored with the junk defence's own constants).
// - **Short ban (`short_ban_period`, 4 min):** [`FaultClass::StalledStream`] (a sync that made no progress inside its deadline).
// - **NEVER a ban:** [`FaultClass::NotHeavier`], [`FaultClass::TipDisagreement`], [`FaultClass::ClockDependent`],
//   [`FaultClass::OverOurCap`], [`FaultClass::SeedNotAdmitted`], [`FaultClass::OverBudget`]. ⛔ These are classes where HONEST nodes can
//   disagree (a height, a tip, a clock, a local cap, a seed rotation, a burst), and a ban there lets an upgraded minority eclipse itself:
//   the previous tenant's own advisory (GHSA-8h7p-cc46-rm9g) is the reasoning. [`FaultClass::term`] is an exhaustive `match` with no
//   wildcard, so a new class does not compile until its author has said which side it is on.
//
// ## What a ban does
//
// It is recorded here (bounded; consulted by the relay, the push and the stream RPCs, so a banned peer is refused with no work) and handed
// to a [`PeerBanSink`], which at the node is the connectivity manager's `ban_peer_until` (never `ban_peer`, which is indefinite): the peer
// is disconnected and a later connection attempt is refused until the period ends. Only a sender that IS a `NodeId` is banned: the gRPC
// path keys a wallet by its ADDRESS (`map-network.md` O6), and a made-up `NodeId` is never banned for it.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};

use tari_comms::peer_manager::NodeId;

use super::junk_defence::{PeerAction, DROP_SCORE, MALFORMED_PENALTY, MAX_BANNED, MAX_TRACKED_PEERS, SCORE_DECAY_PER_MIN};
use crate::{
    base_node::sync::agc_sync::AgcSyncError,
    chain_storage::{agc_state::AgcStateError, chain_model_driver::DriverError},
};

/// Longer ban period for a protocol violation: `BlockchainSyncConfig::default().ban_period` (2 h).
pub const DEFAULT_BAN_PERIOD: Duration = Duration::from_secs(60 * 60 * 2);
/// Short ban period for a peer that is slow or stalled: `BlockchainSyncConfig::default().short_ban_period` (4 min).
pub const DEFAULT_SHORT_BAN_PERIOD: Duration = Duration::from_secs(240);

/// No ban lasts longer than this, whatever is configured (also keeps `Instant + Duration` from overflowing).
pub const MAX_BAN_PERIOD: Duration = Duration::from_secs(60 * 60 * 24 * 365);

/// How long a ban lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BanTerm {
    /// `ban_period`.
    Long,
    /// `short_ban_period`.
    Short,
}

/// What a peer did, by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FaultClass {
    // ---- bans ----
    /// A pushed block whose proof of work fails.
    BadProofOfWork,
    /// The junk-proof defence reached its drop score for this sender.
    JunkDrop,
    /// Headers short of the work the peer's tip claimed (Story 12.3).
    ClaimNotMet,
    /// Items that do not decode, past the allowance of the junk defence's score.
    MalformedItems,
    // ---- the short ban ----
    /// A sync that made no progress inside its deadline.
    StalledStream,
    /// **Story 16.25:** a piece of `t/agcsync/2` that does not belong (out of order, past the declared total, before a start, a second block before
    /// the first completed, a zero or over-ceiling total, a block for the wrong height). The SHORT term until Vikram has attacked version 2: a bug
    /// there that made honest nodes ban each other would split the network's sync (a node-local policy, not consensus).
    BadPieces,
    // ---- never a ban ----
    /// A tip that is not heavier than ours.
    NotHeavier,
    /// A height or a tip that differs from ours.
    TipDisagreement,
    /// A refusal that depends on the clock (a block's timestamp, the future time limit).
    ClockDependent,
    /// A limit of THIS node's was reached (`AgcSyncError::OverOurCap`, `OverTheByteCap`).
    OverOurCap,
    /// A RandomX seed this node would not build a VM for now (an honest rotation can cause it).
    SeedNotAdmitted,
    /// A budget was spent (`ItemOverBudget`, `OverBudget`): the item was NOT checked, so there is no verdict.
    OverBudget,
}

impl FaultClass {
    /// The ban this class earns: `None` is "never". Exhaustive on purpose.
    pub const fn term(self) -> Option<BanTerm> {
        match self {
            FaultClass::BadProofOfWork | FaultClass::JunkDrop | FaultClass::ClaimNotMet | FaultClass::MalformedItems => {
                Some(BanTerm::Long)
            },
            FaultClass::StalledStream | FaultClass::BadPieces => Some(BanTerm::Short),
            FaultClass::NotHeavier |
            FaultClass::TipDisagreement |
            FaultClass::ClockDependent |
            FaultClass::OverOurCap |
            FaultClass::SeedNotAdmitted |
            FaultClass::OverBudget => None,
        }
    }

    /// What a sync's error is, as a class: `None` is a transport failure or an unnamed `PeerFault` (logged, not banned: only the named
    /// classes ban). [`AgcSyncError::ClaimNotMet`] is the one sync verdict that bans.
    pub fn of_sync_error(e: &AgcSyncError) -> Option<FaultClass> {
        match e {
            AgcSyncError::ClaimNotMet { .. } => Some(FaultClass::ClaimNotMet),
            // Story 12.14 (DW-572): a header without its proof of work, served in a sync, earns what a pushed block with the same defect does.
            AgcSyncError::BadProofOfWork(_) => Some(FaultClass::BadProofOfWork),
            AgcSyncError::OverOurCap(_) => Some(FaultClass::OverOurCap),
            AgcSyncError::TryLater(_) => Some(FaultClass::SeedNotAdmitted),
            // Story 16.25: a framing fault of version 2 is the peer's, and scored; a block the peer cannot serve in one message is nobody's.
            AgcSyncError::BadPieces(_) => Some(FaultClass::BadPieces),
            AgcSyncError::TooLargeForOneMessage { .. } |
            // Story 20.4: a piece stream under the byte floor is slowness, and slowness is never a ban.
            AgcSyncError::SlowPieces(_) |
            AgcSyncError::Transport(_) |
            AgcSyncError::PrunedBelow(_) |
            AgcSyncError::PeerFault(_) |
            AgcSyncError::Driver(_) |
            AgcSyncError::NoGenesis |
            AgcSyncError::NoCommonAncestor |
            AgcSyncError::MissingOwnBlock(_) |
            AgcSyncError::Task(_) => None,
        }
    }

    /// What a refused push is, as a class: a proof of work that fails is [`FaultClass::BadProofOfWork`]; a seed not admitted is its own
    /// never-ban class; everything else the engine refused (a timestamp, a clock, a height) is [`FaultClass::ClockDependent`] only when the
    /// header check said so, and otherwise unnamed (`None`). ⛔ Only the proof-of-work class is a ban.
    pub fn of_push_refusal(e: &DriverError) -> Option<FaultClass> {
        if AgcStateError::is_seed_not_admitted_in(e) {
            Some(FaultClass::SeedNotAdmitted)
        } else if AgcStateError::is_bad_proof_of_work_in(e) {
            Some(FaultClass::BadProofOfWork)
        } else if AgcStateError::is_clock_dependent_in(e) {
            Some(FaultClass::ClockDependent)
        } else {
            None
        }
    }
}

/// Where a ban is carried out: at the node, the connectivity manager.
pub trait PeerBanSink: Send + Sync {
    /// Disconnect `node_id` and refuse it for `duration`.
    fn ban(&self, node_id: &[u8], duration: Duration, class: FaultClass);
}

#[derive(Debug, Default)]
struct Ledger {
    /// Banned peers and when each ban ends.
    bans: HashMap<Vec<u8>, Instant>,
    /// Malformed-item scores: `(score, as of)`.
    malformed: HashMap<Vec<u8>, (u32, Instant)>,
}

/// The node's ban policy: the classes above, a bounded ledger, and a sink that carries a ban out.
pub struct BanPolicy {
    sink: OnceLock<Arc<dyn PeerBanSink>>,
    periods: Mutex<(Duration, Duration)>,
    ledger: Mutex<Ledger>,
}

impl std::fmt::Debug for BanPolicy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("BanPolicy").field("has_sink", &self.sink.get().is_some()).finish()
    }
}

impl Default for BanPolicy {
    fn default() -> Self {
        Self::new()
    }
}

impl BanPolicy {
    /// A policy with the default periods and no sink (a ban is recorded and consulted, not yet carried out at the connection).
    pub fn new() -> Self {
        Self {
            sink: OnceLock::new(),
            periods: Mutex::new((DEFAULT_BAN_PERIOD, DEFAULT_SHORT_BAN_PERIOD)),
            ledger: Mutex::new(Ledger::default()),
        }
    }

    /// Install the sink that carries a ban out (once; a second call is ignored).
    pub fn set_sink(&self, sink: Arc<dyn PeerBanSink>) {
        let _ = self.sink.set(sink);
    }

    /// Set `ban_period` and `short_ban_period` (`BlockchainSyncConfig`).
    pub fn set_periods(&self, ban_period: Duration, short_ban_period: Duration) {
        *self.periods.lock().unwrap_or_else(|e| e.into_inner()) = (ban_period, short_ban_period);
    }

    /// The length of a ban of this term.
    pub fn period(&self, term: BanTerm) -> Duration {
        let p = *self.periods.lock().unwrap_or_else(|e| e.into_inner());
        match term {
            BanTerm::Long => p.0,
            BanTerm::Short => p.1,
        }
    }

    /// Is `peer` banned now?
    pub fn is_banned(&self, peer: &[u8]) -> bool {
        self.is_banned_at(peer, Instant::now())
    }

    pub fn is_banned_at(&self, peer: &[u8], now: Instant) -> bool {
        let mut l = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        match l.bans.get(peer) {
            Some(until) if *until > now => true,
            Some(_) => {
                l.bans.remove(peer);
                false
            },
            None => false,
        }
    }

    /// Report that `peer` committed a fault of `class`. Returns `true` if this report STARTED a ban (the class bans, the sender is a
    /// `NodeId`, and it was not already banned).
    pub fn report(&self, peer: &[u8], class: FaultClass) -> bool {
        self.report_at(peer, class, Instant::now())
    }

    pub fn report_at(&self, peer: &[u8], class: FaultClass, now: Instant) -> bool {
        let Some(term) = class.term() else { return false };
        // Only a node id can be banned at the comms layer: a gRPC wallet is keyed by its address (O6).
        if peer.len() != NodeId::byte_size() {
            return false;
        }
        // A zero period is no ban at all; a huge one is capped, so `now + duration` can never overflow an `Instant`.
        let duration = self.period(term).min(MAX_BAN_PERIOD);
        if duration.is_zero() {
            return false;
        }
        let Some(until) = now.checked_add(duration) else { return false };
        {
            let mut l = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
            if l.bans.get(peer).is_some_and(|u| *u > now) {
                return false;
            }
            if l.bans.len() >= MAX_BANNED {
                // Bounded (I-10): make room by dropping EXPIRED bans only. A live ban is never evicted for a new one.
                l.bans.retain(|_, u| *u > now);
            }
            if l.bans.len() < MAX_BANNED {
                l.bans.insert(peer.to_vec(), until);
            }
            // else: full of live bans. Not recorded here, but the sink below still carries the ban out, so the comms ban holds.
            l.malformed.remove(peer);
        }
        log::warn!(target: "agc::ban", "banning a peer for {duration:?}: {class:?}");
        if let Some(sink) = self.sink.get() {
            sink.ban(peer, duration, class);
        }
        true
    }

    /// The junk defence's verdict reaching the connection (DW-387): a `Drop` bans the sender as [`FaultClass::JunkDrop`]; `Keep` does
    /// nothing. Returns `true` if a ban started.
    pub fn apply_junk_action(&self, peer: &[u8], action: &PeerAction) -> bool {
        match action {
            PeerAction::Drop { .. } => self.report(peer, FaultClass::JunkDrop),
            PeerAction::Keep => false,
        }
    }

    /// One item from `peer` did not decode. Scored with the junk defence's own constants (`MALFORMED_PENALTY` per item, `DROP_SCORE` to
    /// drop, `SCORE_DECAY_PER_MIN` forgiven a minute): a single bad item, or a few, is not a ban. Returns `true` if this item took the
    /// sender over and started a ban.
    pub fn note_malformed_item(&self, peer: &[u8]) -> bool {
        self.note_malformed_item_at(peer, Instant::now())
    }

    pub fn note_malformed_item_at(&self, peer: &[u8], now: Instant) -> bool {
        if peer.len() != NodeId::byte_size() {
            return false;
        }
        let score = {
            let mut l = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
            if !l.malformed.contains_key(peer) && l.malformed.len() >= MAX_TRACKED_PEERS {
                if let Some(stale) = l.malformed.iter().min_by_key(|(_, (_, at))| *at).map(|(k, _)| k.clone()) {
                    l.malformed.remove(&stale);
                }
            }
            let entry = l.malformed.entry(peer.to_vec()).or_insert((0, now));
            let minutes = u32::try_from(now.saturating_duration_since(entry.1).as_secs() / 60).unwrap_or(u32::MAX);
            entry.0 = entry.0.saturating_sub(minutes.saturating_mul(SCORE_DECAY_PER_MIN)).saturating_add(MALFORMED_PENALTY);
            // Advance the stamp by the whole minutes credited, so the fractional minute is not lost.
            entry.1 += Duration::from_secs(u64::from(minutes) * 60);
            entry.0
        };
        score >= DROP_SCORE && self.report_at(peer, FaultClass::MalformedItems, now)
    }

    /// **Story 20.14 (E14, DW-415): what a restart must keep.** Every live ban and the time it has left.
    pub fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
        let now = Instant::now();
        let l = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        l.bans.iter().filter(|(_, u)| **u > now).map(|(k, u)| (k.clone(), u.saturating_duration_since(now))).collect()
    }

    /// **Story 20.14:** put back a ban with `remaining` time left, never more than [`MAX_BAN_PERIOD`] and never more than the room in the
    /// bounded ledger. Only the ledger the doors consult: the comms layer keeps its own ban in the peer database. Returns whether it was kept.
    pub fn restore(&self, peer: &[u8], remaining: Duration) -> bool {
        if peer.len() != NodeId::byte_size() || remaining.is_zero() {
            return false;
        }
        let now = Instant::now();
        let Some(until) = now.checked_add(remaining.min(MAX_BAN_PERIOD)) else { return false };
        let mut l = self.ledger.lock().unwrap_or_else(|e| e.into_inner());
        if l.bans.len() >= MAX_BANNED && !l.bans.contains_key(peer) {
            return false;
        }
        l.bans.insert(peer.to_vec(), until);
        true
    }

    /// How many peers are banned now (tests).
    pub fn banned_peers(&self) -> usize {
        self.ledger.lock().unwrap_or_else(|e| e.into_inner()).bans.len()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex as StdMutex;

    use super::*;

    fn id(b: u8) -> Vec<u8> {
        vec![b; NodeId::byte_size()]
    }

    #[derive(Default)]
    struct Recorder(StdMutex<Vec<(Vec<u8>, Duration, FaultClass)>>);
    impl PeerBanSink for Recorder {
        fn ban(&self, node_id: &[u8], duration: Duration, class: FaultClass) {
            self.0.lock().unwrap().push((node_id.to_vec(), duration, class));
        }
    }

    fn policy() -> (BanPolicy, Arc<Recorder>) {
        let p = BanPolicy::new();
        let r = Arc::new(Recorder::default());
        p.set_sink(r.clone());
        (p, r)
    }

    #[test]
    fn ban_class_the_ban_classes_and_the_never_classes_are_named() {
        for c in [FaultClass::BadProofOfWork, FaultClass::JunkDrop, FaultClass::ClaimNotMet, FaultClass::MalformedItems] {
            assert_eq!(c.term(), Some(BanTerm::Long), "{c:?}");
        }
        assert_eq!(FaultClass::StalledStream.term(), Some(BanTerm::Short));
        for c in [
            FaultClass::NotHeavier,
            FaultClass::TipDisagreement,
            FaultClass::ClockDependent,
            FaultClass::OverOurCap,
            FaultClass::SeedNotAdmitted,
            FaultClass::OverBudget,
        ] {
            assert_eq!(c.term(), None, "{c:?} is a class where honest nodes can disagree: never a ban");
        }
    }

    #[test]
    fn ban_class_a_never_class_bans_nobody() {
        let (p, r) = policy();
        for c in [FaultClass::NotHeavier, FaultClass::TipDisagreement, FaultClass::ClockDependent, FaultClass::OverOurCap, FaultClass::SeedNotAdmitted, FaultClass::OverBudget] {
            for _ in 0..1000 {
                assert!(!p.report(&id(1), c));
            }
        }
        assert!(!p.is_banned(&id(1)));
        assert!(r.0.lock().unwrap().is_empty(), "the sink was never asked");
    }

    #[test]
    fn ban_class_a_ban_reaches_the_sink_for_its_period_and_the_period_ends() {
        let (p, r) = policy();
        p.set_periods(Duration::from_secs(100), Duration::from_secs(10));
        let t0 = Instant::now();
        assert!(p.report_at(&id(1), FaultClass::BadProofOfWork, t0));
        assert!(p.report_at(&id(2), FaultClass::StalledStream, t0));
        {
            let got = r.0.lock().unwrap();
            assert_eq!(got.len(), 2);
            assert_eq!(got[0], (id(1), Duration::from_secs(100), FaultClass::BadProofOfWork));
            assert_eq!(got[1], (id(2), Duration::from_secs(10), FaultClass::StalledStream), "a stalled stream is the SHORT ban");
        }
        assert!(p.is_banned_at(&id(1), t0 + Duration::from_secs(99)));
        assert!(!p.is_banned_at(&id(1), t0 + Duration::from_secs(100)), "the period ends");
        assert!(p.is_banned_at(&id(2), t0 + Duration::from_secs(9)));
        assert!(!p.is_banned_at(&id(2), t0 + Duration::from_secs(10)));
        // a banned peer reported again inside its period is not banned afresh (no extension by repetition)
        assert!(p.report_at(&id(3), FaultClass::ClaimNotMet, t0));
        assert!(!p.report_at(&id(3), FaultClass::ClaimNotMet, t0 + Duration::from_secs(1)));
        assert_eq!(r.0.lock().unwrap().len(), 3);
        // and after the period it can be banned again
        assert!(p.report_at(&id(1), FaultClass::BadProofOfWork, t0 + Duration::from_secs(101)));
    }

    #[test]
    fn ban_class_only_a_node_id_is_banned_never_a_wallet_address() {
        let (p, r) = policy();
        // the gRPC path keys a wallet by its IPv4 octets or an IPv6 /64
        assert!(!p.report(&[127, 0, 0, 1], FaultClass::JunkDrop));
        assert!(!p.report(&[0u8; 8], FaultClass::JunkDrop));
        assert!(!p.is_banned(&[127, 0, 0, 1]));
        assert!(r.0.lock().unwrap().is_empty());
        assert!(!p.note_malformed_item(&[127, 0, 0, 1]));
    }

    #[test]
    fn ban_class_the_junk_defences_drop_is_a_ban_and_keep_is_not() {
        let (p, r) = policy();
        assert!(!p.apply_junk_action(&id(1), &PeerAction::Keep));
        assert!(!p.is_banned(&id(1)));
        assert!(p.apply_junk_action(&id(1), &PeerAction::Drop { ban_ms: 1, reason: "x".into() }));
        assert!(p.is_banned(&id(1)));
        assert_eq!(r.0.lock().unwrap()[0].2, FaultClass::JunkDrop);
    }

    #[test]
    fn ban_class_malformed_items_ban_only_past_the_junk_defences_score() {
        let (p, _r) = policy();
        let t0 = Instant::now();
        let n = DROP_SCORE / MALFORMED_PENALTY;
        for _ in 0..n - 1 {
            assert!(!p.note_malformed_item_at(&id(1), t0), "below the drop score");
        }
        assert!(!p.is_banned_at(&id(1), t0));
        assert!(p.note_malformed_item_at(&id(1), t0), "the item that reaches DROP_SCORE bans");
        assert!(p.is_banned_at(&id(1), t0));
        // forgiveness: a slow trickle is never a ban
        let q = BanPolicy::new();
        let mut at = t0;
        for _ in 0..200 {
            at += Duration::from_secs(60);
            assert!(!q.note_malformed_item_at(&id(2), at), "one bad item a minute decays faster than it adds");
        }
    }

    #[test]
    fn ban_class_a_syncs_errors_ban_only_when_the_claim_was_not_met() {
        assert_eq!(FaultClass::of_sync_error(&AgcSyncError::ClaimNotMet { claimed: 5, delivered: 4 }), Some(FaultClass::ClaimNotMet));
        assert_eq!(FaultClass::of_sync_error(&AgcSyncError::OverOurCap("x".into())), Some(FaultClass::OverOurCap));
        assert_eq!(FaultClass::of_sync_error(&AgcSyncError::TryLater("x".into())), Some(FaultClass::SeedNotAdmitted));
        assert_eq!(FaultClass::of_sync_error(&AgcSyncError::Transport("x".into())), None);
        assert_eq!(FaultClass::of_sync_error(&AgcSyncError::PeerFault("x".into())), None, "an unnamed fault is logged, not banned");
        // Story 12.14 (DW-572): a header without its proof of work is the one other sync verdict that bans.
        assert_eq!(FaultClass::of_sync_error(&AgcSyncError::BadProofOfWork("x".into())), Some(FaultClass::BadProofOfWork));
        assert!(FaultClass::BadProofOfWork.term().is_some());
        for e in [
            AgcSyncError::ClaimNotMet { claimed: 5, delivered: 4 },
            AgcSyncError::OverOurCap("x".into()),
            AgcSyncError::TryLater("x".into()),
            AgcSyncError::PeerFault("x".into()),
        ] {
            let banned = FaultClass::of_sync_error(&e).and_then(FaultClass::term).is_some();
            assert_eq!(banned, matches!(e, AgcSyncError::ClaimNotMet { .. }), "{e}");
        }
    }

    #[test]
    fn ban_class_the_ledger_is_bounded_and_never_evicts_a_live_ban() {
        let (p, r) = policy();
        p.set_periods(Duration::from_secs(10_000), Duration::from_secs(10));
        let t0 = Instant::now();
        let key = |i: usize| {
            let mut b = vec![0u8; NodeId::byte_size()];
            b[..8].copy_from_slice(&(i as u64).to_be_bytes());
            b
        };
        // one long ban, then the ledger filled with short ones
        assert!(p.report_at(&key(0), FaultClass::JunkDrop, t0));
        for i in 1..MAX_BANNED {
            assert!(p.report_at(&key(i), FaultClass::StalledStream, t0));
        }
        assert_eq!(p.banned_peers(), MAX_BANNED);
        // the short ones have expired: a new ban makes room by dropping THEM, never the long live one
        let later = t0 + Duration::from_secs(11);
        assert!(p.report_at(&key(MAX_BANNED), FaultClass::StalledStream, later));
        assert!(p.is_banned_at(&key(0), later), "the long live ban survived");
        assert!(p.banned_peers() <= MAX_BANNED);
        // full of LIVE bans: nothing live is evicted, the new ban is not recorded, but the sink still carries it out
        let q = BanPolicy::new();
        let rq = Arc::new(Recorder::default());
        q.set_sink(rq.clone());
        for i in 0..MAX_BANNED {
            assert!(q.report_at(&key(i), FaultClass::JunkDrop, t0));
        }
        assert!(q.report_at(&key(MAX_BANNED + 1), FaultClass::JunkDrop, t0));
        assert_eq!(q.banned_peers(), MAX_BANNED);
        assert!(q.is_banned_at(&key(0), t0), "no live ban was dropped to make room");
        assert_eq!(rq.0.lock().unwrap().len(), MAX_BANNED + 1, "the comms ban holds");
        drop(r);
    }

    #[test]
    fn ban_class_a_zero_or_huge_period_never_panics() {
        let (p, r) = policy();
        let t0 = Instant::now();
        p.set_periods(Duration::ZERO, Duration::ZERO);
        assert!(!p.report_at(&id(1), FaultClass::JunkDrop, t0), "a zero period is no ban");
        assert!(r.0.lock().unwrap().is_empty());
        p.set_periods(Duration::MAX, Duration::MAX);
        assert!(p.report_at(&id(2), FaultClass::JunkDrop, t0), "a huge period is capped, not a panic");
        assert_eq!(r.0.lock().unwrap()[0].1, MAX_BAN_PERIOD);
    }

    #[test]
    fn ban_class_the_malformed_decay_keeps_the_fractional_minute() {
        let p = BanPolicy::new();
        let t0 = Instant::now();
        // 3 items at t0 (score 15); at 90 s one minute is credited (-10, +5 = 10) and the other 30 s stay owed
        for _ in 0..3 {
            p.note_malformed_item_at(&id(1), t0);
        }
        p.note_malformed_item_at(&id(1), t0 + Duration::from_secs(90));
        // at 120 s the second minute is due (-10): 10 - 10 + 5 = 5. Had the stamp jumped to 90 s the minute would be lost (10 + 5 = 15).
        p.note_malformed_item_at(&id(1), t0 + Duration::from_secs(120));
        let l = p.ledger.lock().unwrap();
        assert_eq!(l.malformed.get(&id(1)).unwrap().0, 5);
    }

    /// Story 20.14 (DW-415): a ban comes back from a snapshot with the time it had left, never longer than the longest ban, and is bounded.
    #[test]
    fn story_20_14_a_restored_ban_has_the_time_it_had_left_and_is_bounded() {
        let (p, _r) = policy();
        p.set_periods(Duration::from_secs(100), Duration::from_secs(10));
        assert!(p.report(&id(1), FaultClass::BadProofOfWork));
        let rows = p.snapshot();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].1 <= Duration::from_secs(100) && rows[0].1 > Duration::from_secs(90));
        let q = BanPolicy::new();
        assert!(q.restore(&id(1), rows[0].1));
        assert!(q.is_banned(&id(1)));
        assert!(!q.restore(&id(2), Duration::ZERO), "nothing left is nothing restored");
        assert!(!q.restore(&[1, 2, 3], Duration::from_secs(5)), "only a node id");
        assert!(q.restore(&id(3), Duration::from_secs(u64::MAX)));
        assert!(q.snapshot().iter().all(|(_, d)| *d <= MAX_BAN_PERIOD));
        let full = BanPolicy::new();
        for i in 0..(MAX_BANNED as u32 + 10) {
            let mut k = vec![0u8; NodeId::byte_size()];
            k[..4].copy_from_slice(&i.to_be_bytes());
            full.restore(&k, Duration::from_secs(60));
        }
        assert_eq!(full.banned_peers(), MAX_BANNED);
    }
}
