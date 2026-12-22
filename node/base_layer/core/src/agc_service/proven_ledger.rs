// Copyright 2026. The AggoraCoin Project
//
// Story 12.15 (D-216 §2 item 1): **the proven ledger.** The sync gate serves proven peers before dialed ones and dialed ones before
// inbound strangers, because a claim of work is free and finished work is not.
//
// ⭐ **Story 20.5 (D-834, E4): a peer is PROVEN when at least one block it delivered was APPLIED by this node.** A header that passed proof of
// work earns nothing here: anyone can copy the honest chain's next header and replay it from any number of free ids. Who records is the node
// (`agc_peer_sync::sync_and_report`). **Standing expires** [`PROVEN_STANDING_PERIOD`] after the peer last EARNED it; asking about it does not
// extend it. How many identities of one address range may use it against the address limits at once is the peer-RPC server's cap, over its
// live sessions.
//
// Node policy, never consensus, never `mechanisms.md` §2. Bounded (I-10): at most [`PROVEN_LEDGER_CAPACITY`] entries, least-recently-used out,
// so a stranger cannot grow it by anything but real work.
use std::{collections::HashMap, sync::Mutex, time::Duration};

// The tokio clock: the real one on a node, the paused one in a test.
use tokio::time::Instant;

use super::ban_policy::DEFAULT_BAN_PERIOD;

/// **Story 20.5: how long standing lasts after the peer last earned it.** The long ban period (2 h): what one good deed buys lasts no longer
/// than what one proven fault costs. Node policy.
pub const PROVEN_STANDING_PERIOD: Duration = DEFAULT_BAN_PERIOD;

/// The most peers the ledger holds (D-216 §2 item 1; the precedent is `SEED_PEERS_TRACKED` in `pow_gate.rs`).
pub const PROVEN_LEDGER_CAPACITY: usize = 1_024;

/// Story 12.26 (D-219 §1, task 0): the reserved slots for peers THIS node dialled (or `force_sync_peers` names). No inbound record evicts
/// one; the set is bounded by our own dial count, not by the number of keys a stranger can mint.
pub const PROVEN_LEDGER_OUTBOUND: usize = 16;

/// Story 20.14: the most rows [`ProvenLedger::snapshot`] returns, so the most a file of it may hold.
pub const PROVEN_SNAPSHOT_ROWS: usize = PROVEN_LEDGER_CAPACITY + PROVEN_LEDGER_OUTBOUND;

/// One peer's standing.
#[derive(Clone, Copy)]
struct Proof {
    /// The tick of its last use (the inbound LRU's order).
    used: u64,
    /// When it last earned standing: what expiry counts from.
    earned_at: Instant,
}

impl Proof {
    fn is_live(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.earned_at) < PROVEN_STANDING_PERIOD
    }
}

#[derive(Default)]
struct Inner {
    tick: u64,
    seen: HashMap<Vec<u8>, Proof>,
    /// The reserved set: dialled peers. `Some` once proven, `None` for a slot not (or no longer) proven. The number is the tick the slot was
    /// taken or its peer last recorded.
    outbound: HashMap<Vec<u8>, (Option<Proof>, u64)>,
}

impl Inner {
    /// `peer`'s live proof, marked as used now. An expired one is dropped (its reserved slot, if any, stays and is unproven).
    fn live(&mut self, peer: &[u8], now: Instant) -> Option<Proof> {
        self.tick += 1;
        let tick = self.tick;
        if let Some(slot) = self.outbound.get_mut(peer) {
            slot.0 = slot.0.filter(|p| p.is_live(now)).map(|p| Proof { used: tick, ..p });
            return slot.0;
        }
        let proof = self.seen.get_mut(peer)?;
        if !proof.is_live(now) {
            self.seen.remove(peer);
            return None;
        }
        proof.used = tick;
        Some(*proof)
    }

    /// Makes room in the inbound LRU for `peer`: the expired entries go first; if none had expired, the least recently used one.
    fn make_room(&mut self, peer: &[u8], capacity: usize) {
        if self.seen.len() < capacity || self.seen.contains_key(peer) {
            return;
        }
        let now = Instant::now();
        self.seen.retain(|_, p| p.is_live(now));
        if self.seen.len() >= capacity {
            if let Some(oldest) = self.seen.iter().min_by_key(|(_, p)| p.used).map(|(k, _)| k.clone()) {
                self.seen.remove(&oldest);
            }
        }
    }
}

/// A bounded, least-recently-used set of peer ids that delivered a block this node applied.
pub struct ProvenLedger {
    capacity: usize,
    inner: Mutex<Inner>,
}

impl Default for ProvenLedger {
    fn default() -> Self {
        Self::new()
    }
}

impl ProvenLedger {
    pub fn new() -> Self {
        Self::with_capacity(PROVEN_LEDGER_CAPACITY)
    }

    /// A smaller ledger (tests). Never above [`PROVEN_LEDGER_CAPACITY`], never zero.
    pub fn with_capacity(capacity: usize) -> Self {
        Self { capacity: capacity.clamp(1, PROVEN_LEDGER_CAPACITY), inner: Mutex::new(Inner::default()) }
    }

    /// `peer` earned standing now: enter it (or renew it), evicting the least recently used entry when full.
    pub fn record(&self, peer: &[u8]) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.tick += 1;
        let tick = g.tick;
        let proof = Proof { used: tick, earned_at: Instant::now() };
        if let Some(slot) = g.outbound.get_mut(peer) {
            *slot = (Some(proof), tick);
            return;
        }
        g.make_room(peer, self.capacity);
        g.seen.insert(peer.to_vec(), proof);
    }

    /// Has `peer` live standing? A hit counts as a use (it keeps the entry in the table; it does not extend the standing).
    pub fn contains(&self, peer: &[u8]) -> bool {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.live(peer, Instant::now()).is_some()
    }

    /// Story 12.26: this node dialled `peer` (or names it in `force_sync_peers`): it takes a reserved slot no inbound record can evict
    /// (at [`PROVEN_LEDGER_OUTBOUND`] an unproven slot, else the least recently recorded, is demoted to the inbound LRU: Story 12.29). A proof it already holds moves with it. Marking twice changes nothing.
    pub fn reserve_outbound(&self, peer: &[u8]) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if g.outbound.contains_key(peer) {
            return;
        }
        g.tick += 1;
        let tick = g.tick;
        // Taken BEFORE the demotion below, so a full `seen` cannot evict the very proof this peer carries into its slot.
        let carried = g.seen.remove(peer);
        if g.outbound.len() >= PROVEN_LEDGER_OUTBOUND {
            // Story 12.29 (D-220): demote, never destroy. An unproven slot goes first; else the least recently RECORDED. A proof moves
            // back into the inbound LRU. Story 20.5: an expired proof is no proof here.
            let now = Instant::now();
            for slot in g.outbound.values_mut() {
                slot.0 = slot.0.filter(|p| p.is_live(now));
            }
            let victim = g.outbound.iter().min_by_key(|(_, s)| (s.0.is_some(), s.1)).map(|(k, _)| k.clone());
            if let Some(victim) = victim {
                if let Some((Some(proof), _)) = g.outbound.remove(&victim) {
                    g.make_room(&victim, self.capacity);
                    g.seen.insert(victim, proof);
                }
            }
        }
        g.outbound.insert(peer.to_vec(), (carried, tick));
    }

    /// Peers in the reserved set (tests): never above [`PROVEN_LEDGER_OUTBOUND`].
    pub fn outbound_len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).outbound.len()
    }

    /// Peers in the inbound LRU (never above [`PROVEN_LEDGER_CAPACITY`]) and the reserved set together.
    pub fn len(&self) -> usize {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.seen.len() + g.outbound.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// **Story 20.14 (E14, D-834): what a restart must keep.** Every peer with LIVE standing and the time it has left, least recently used first
    /// (so [`restore`](Self::restore) in this order rebuilds the same eviction order). At most [`PROVEN_LEDGER_CAPACITY`] +
    /// [`PROVEN_LEDGER_OUTBOUND`] rows.
    pub fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
        let now = Instant::now();
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let mut rows: Vec<(u64, Vec<u8>, Duration)> = Vec::new();
        let left = |p: &Proof| PROVEN_STANDING_PERIOD.saturating_sub(now.saturating_duration_since(p.earned_at));
        for (k, p) in g.seen.iter().filter(|(_, p)| p.is_live(now)) {
            rows.push((p.used, k.clone(), left(p)));
        }
        for (k, (p, _)) in &g.outbound {
            if let Some(p) = p.as_ref().filter(|p| p.is_live(now)) {
                rows.push((p.used, k.clone(), left(p)));
            }
        }
        rows.sort_by_key(|r| r.0);
        rows.into_iter().map(|(_, k, d)| (k, d)).collect()
    }

    /// **Story 20.14:** put back one peer's standing with `remaining` time left (never more than [`PROVEN_STANDING_PERIOD`]; none left is nothing
    /// restored). It goes into the inbound table: a reserved slot is taken again when this node dials the peer, and its proof moves with it.
    /// Returns whether the row was put back.
    pub fn restore(&self, peer: &[u8], remaining: Duration) -> bool {
        let remaining = remaining.min(PROVEN_STANDING_PERIOD);
        if remaining.is_zero() {
            return false;
        }
        self.restore_aged(peer, PROVEN_STANDING_PERIOD - remaining)
    }

    /// Standing earned `age` ago. ⛔ Never lengthened: if the monotonic clock has not run that long since it started, the age cannot be
    /// represented, and the row is NOT restored (a standing that lasts longer than its file said is worse than none).
    fn restore_aged(&self, peer: &[u8], age: Duration) -> bool {
        let Some(earned_at) = Instant::now().checked_sub(age) else { return false };
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.tick += 1;
        let proof = Proof { used: g.tick, earned_at };
        g.make_room(peer, self.capacity);
        g.seen.insert(peer.to_vec(), proof);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_proven_ledger_never_exceeds_1024_entries_and_evicts_the_least_recently_used() {
        let l = ProvenLedger::new();
        for i in 0..(PROVEN_LEDGER_CAPACITY as u32 + 500) {
            l.record(&i.to_be_bytes());
            assert!(l.len() <= PROVEN_LEDGER_CAPACITY);
        }
        assert_eq!(l.len(), PROVEN_LEDGER_CAPACITY);
        assert!(!l.contains(&0u32.to_be_bytes()), "the oldest is gone");
        assert!(l.contains(&(PROVEN_LEDGER_CAPACITY as u32 + 499).to_be_bytes()));
    }

    #[test]
    fn a_flush_of_inbound_proofs_leaves_a_dialled_peers_proof_standing() {
        let l = ProvenLedger::new();
        l.reserve_outbound(b"dialled");
        l.record(b"dialled");
        for i in 0..(PROVEN_LEDGER_CAPACITY as u32 * 2) {
            l.record(&i.to_be_bytes());
        }
        assert!(l.contains(b"dialled"), "no inbound record evicts a dialled peer");
        assert!(!l.contains(&0u32.to_be_bytes()), "the inbound LRU is unchanged");
    }

    #[test]
    fn the_proven_reserved_set_never_exceeds_16_and_a_reservation_alone_proves_nothing() {
        let l = ProvenLedger::new();
        l.reserve_outbound(b"fresh");
        assert!(!l.contains(b"fresh"), "dialling proves nothing");
        for i in 0..40u8 {
            l.reserve_outbound(&[i]);
            assert!(l.outbound_len() <= PROVEN_LEDGER_OUTBOUND);
        }
        assert_eq!(l.outbound_len(), PROVEN_LEDGER_OUTBOUND);
        let empty = ProvenLedger::new();
        assert_eq!(empty.outbound_len(), 0);
    }

    #[test]
    fn a_proof_held_before_the_dial_moves_into_the_slot_and_the_17th_dial_demotes_the_least_recently_recorded() {
        let l = ProvenLedger::new();
        l.record(b"proven-first");
        l.reserve_outbound(b"proven-first");
        assert!(l.contains(b"proven-first"), "the proof moved with the peer into its reserved slot");
        for i in 0..(PROVEN_LEDGER_OUTBOUND as u8 - 1) {
            l.reserve_outbound(&[i]);
            l.record(&[i]);
        }
        assert!(l.contains(b"proven-first"), "exactly 16 reserved: nobody is out yet");
        l.reserve_outbound(b"the-17th");
        assert_eq!(l.outbound_len(), PROVEN_LEDGER_OUTBOUND);
        assert!(l.contains(b"proven-first"), "the least recently recorded lost its slot but its proof was demoted, not destroyed");
        assert_eq!(l.len(), PROVEN_LEDGER_OUTBOUND + 1);
    }

    // Review of 12.29: a demotion into a FULL `seen` stays bounded, evicts the stalest inbound proof and keeps the demoted proof; and a
    // proof the dialled peer already held in a full `seen` is not evicted by the demotion.
    #[test]
    fn a_demotion_into_a_full_seen_evicts_the_stalest_and_keeps_the_carried_proof() {
        let l = ProvenLedger::with_capacity(3);
        for i in 0..PROVEN_LEDGER_OUTBOUND as u8 {
            l.reserve_outbound(&[i]);
            l.record(&[i]);
        }
        l.record(b"stalest");
        l.record(b"b");
        l.record(b"c");
        l.reserve_outbound(b"stalest");
        assert!(l.contains(b"stalest"), "the proof the peer carried survived the demotion");
        assert!(l.contains(&[0u8]), "the demoted proof survived inbound");
        assert_eq!(l.len(), PROVEN_LEDGER_OUTBOUND + 3, "seen stays at its capacity");
    }

    // Review of 12.29: `record` on a reserved peer is a USE; the busier of two proven slots is kept, the idler is demoted. Red if `record`
    // stops refreshing the slot's tick.
    #[test]
    fn recording_a_reserved_peer_protects_its_slot_from_demotion() {
        let l = ProvenLedger::new();
        l.reserve_outbound(b"busy");
        l.reserve_outbound(b"idle");
        l.record(b"idle");
        l.record(b"busy");
        for i in 0..(PROVEN_LEDGER_OUTBOUND as u8 - 2) {
            l.reserve_outbound(&[i]);
            l.record(&[i]);
        }
        l.record(b"busy");
        l.reserve_outbound(b"the-17th");
        let g = l.inner.lock().unwrap();
        assert!(g.outbound.contains_key(b"busy".as_slice()), "the most recently recorded keeps its slot");
        assert!(!g.outbound.contains_key(b"idle".as_slice()), "the idlest proven slot was the one demoted");
        assert!(g.seen.contains_key(b"idle".as_slice()), "and its proof moved inbound");
    }

    // V12.26-2 (red on 4b8f901).
    #[test]
    fn vikram_12_26_a_proven_dialled_peer_outlives_sixteen_unproven_dials() {
        let l = ProvenLedger::new();
        let disc = |i: u32| [b"discovery-".as_slice(), &i.to_be_bytes()].concat();
        l.reserve_outbound(b"neighbour");
        for i in 0..(PROVEN_LEDGER_OUTBOUND as u32 - 1) {
            l.reserve_outbound(&disc(i));
        }
        l.record(b"neighbour");
        l.reserve_outbound(&disc(99));
        l.reserve_outbound(b"neighbour");
        assert!(l.contains(b"neighbour"), "the one peer that just proved work lost its proof; fifteen unproven slots stayed");
    }

    #[test]
    fn a_use_keeps_an_entry_alive() {
        let l = ProvenLedger::with_capacity(2);
        l.record(b"a");
        l.record(b"b");
        assert!(l.contains(b"a"));
        l.record(b"c");
        assert!(l.contains(b"a") && !l.contains(b"b") && l.contains(b"c"));
    }

    /// Standing expires `PROVEN_STANDING_PERIOD` after it was earned. Asking does not extend it; earning again does. Both tables.
    #[tokio::test(start_paused = true)]
    async fn story_20_5_standing_expires_after_the_stated_period_and_a_use_does_not_extend_it() {
        let just = Duration::from_secs(1);
        let l = ProvenLedger::new();
        l.reserve_outbound(b"dialled");
        for peer in [b"dialled".as_slice(), b"inbound", b"renewed"] {
            l.record(peer);
        }
        tokio::time::advance(PROVEN_STANDING_PERIOD - just).await;
        for peer in [b"dialled".as_slice(), b"inbound", b"renewed"] {
            assert!(l.contains(peer), "still standing just before the period ends");
        }
        l.record(b"renewed");
        tokio::time::advance(just).await;
        for peer in [b"dialled".as_slice(), b"inbound"] {
            assert!(!l.contains(peer), "expired, though it was asked about a second ago");
        }
        assert!(l.contains(b"renewed"), "control: the one that earned again stands");
        assert_eq!(l.outbound_len(), 1, "the dialled peer keeps its reserved slot, unproven");
        l.record(b"dialled");
        assert!(l.contains(b"dialled"), "and can earn in it again");
    }

    /// An expired proof is not kept in preference to a live one, in either table, though nothing has asked about it since it expired.
    #[tokio::test(start_paused = true)]
    async fn story_20_5_an_expired_proof_is_evicted_before_a_live_one() {
        let just = Duration::from_secs(1);
        // inbound: the expired entry is the most recently USED one, and still it is the one that goes
        let l = ProvenLedger::with_capacity(2);
        l.record(b"old");
        tokio::time::advance(PROVEN_STANDING_PERIOD - just).await;
        l.record(b"live");
        assert!(l.contains(b"old"));
        tokio::time::advance(just).await;
        l.record(b"new");
        assert!(l.contains(b"live") && l.contains(b"new"), "the live entry stayed");

        // dialled: the slot taken last carries a proof that has expired; the next dial demotes it, not a live one
        let l = ProvenLedger::new();
        l.record(b"carried");
        tokio::time::advance(PROVEN_STANDING_PERIOD).await;
        for i in 0..(PROVEN_LEDGER_OUTBOUND as u8 - 1) {
            l.reserve_outbound(&[i]);
            l.record(&[i]);
        }
        l.reserve_outbound(b"carried");
        l.reserve_outbound(b"the-17th");
        let g = l.inner.lock().unwrap();
        assert!(!g.outbound.contains_key(b"carried".as_slice()), "the expired slot went");
        assert!(g.outbound.contains_key([0u8].as_slice()), "the least recently recorded LIVE slot stayed");
        assert!(g.seen.is_empty(), "and an expired proof is not demoted into the inbound table");
    }

    /// Story 20.14: a snapshot and a restore keep who was proven and for how long, least recently used first, and never more than was left.
    #[tokio::test(start_paused = true)]
    async fn story_20_14_a_restored_standing_has_the_time_it_had_left() {
        let l = ProvenLedger::new();
        l.reserve_outbound(b"dialled");
        l.record(b"dialled");
        l.record(b"inbound");
        tokio::time::advance(Duration::from_secs(1_000)).await;
        l.record(b"fresh");
        let rows = l.snapshot();
        assert_eq!(rows.len(), 3);
        let left_of = |k: &[u8]| rows.iter().find(|(p, _)| p == k).unwrap().1;
        assert_eq!(left_of(b"inbound"), PROVEN_STANDING_PERIOD - Duration::from_secs(1_000));
        assert_eq!(left_of(b"fresh"), PROVEN_STANDING_PERIOD);
        let r = ProvenLedger::new();
        for (k, d) in &rows {
            r.restore(k, *d);
        }
        r.restore(b"hostile", Duration::from_secs(u64::MAX));
        r.restore(b"none-left", Duration::ZERO);
        assert!(r.contains(b"inbound") && r.contains(b"dialled") && r.contains(b"fresh") && r.contains(b"hostile"));
        assert!(!r.contains(b"none-left"));
        // never longer than the period, and the time left runs on
        tokio::time::advance(PROVEN_STANDING_PERIOD - Duration::from_secs(1_000)).await;
        assert!(!r.contains(b"inbound"), "its remaining time ran out");
        assert!(r.contains(b"fresh"), "it had 1,000 s more");
        tokio::time::advance(Duration::from_secs(1_000)).await;
        assert!(!r.contains(b"hostile"), "a claim of u64::MAX seconds is cut to the standing period");
        // never lengthened: an age the clock cannot represent restores nothing
        assert!(!r.restore_aged(b"too-old", Duration::MAX), "a row whose age cannot be represented is skipped, not given a fresh start");
        assert!(!r.contains(b"too-old"));
        // bounded
        let big = ProvenLedger::new();
        for i in 0..(PROVEN_SNAPSHOT_ROWS as u32 * 2) {
            big.restore(&i.to_be_bytes(), PROVEN_STANDING_PERIOD);
        }
        assert!(big.len() <= PROVEN_LEDGER_CAPACITY);
    }
}
