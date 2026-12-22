// Copyright 2026. The AggoraCoin Project
//
// Story 9.9 (D-136, D-138): **relay of admitted payments and Mechanism 3 items between peers.**
//
// The envelope is the room's (method 7 of `t/agcsync/1`, `AgcRelayItemRequest { kind, wire }`); this module is the part that is not a wire
// message: the kinds, the bounds, the queue the host publishes admitted items on, and the per-peer ledger that makes a node send a given
// item to a given peer once.
//
// - **Forward only what this node admitted.** The host publishes on [`RelayQueue`] AFTER `submit_payment` / `submit_item` returned `Ok`,
//   whoever offered it (the gRPC route or a peer). An item the node refused, or already held (a refusal: its nullifier, `C` or
//   `(C, bps)` is taken), is never published, so a known item is never re-sent and a flood terminates where every node has it.
// - **I-10 (D-26): who can make a node more expensive to run, and must they be real usage to do it?** The queue is bounded
//   (`RELAY_QUEUE_CAP`) and DROPS THE OLDEST: a full queue never blocks admission, and a flood of admitted items (each of which cost its
//   sender a proof or a signature check under the junk budget) costs the relay at most a bounded queue, a bounded per-peer ledger
//   (`SENT_PER_PEER_CAP` ids, `SENT_PEERS_CAP` peers) and a bounded number of concurrent sends (the relay task's semaphore). Nothing a
//   peer chooses grows any of them without limit.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::Mutex,
};

use sha2::{Digest, Sha256};

/// `AgcRelayItemRequest.kind`: a payment (`PaymentTransaction::to_wire_bytes`).
pub const KIND_PAYMENT: u32 = 1;
/// `AgcRelayItemRequest.kind`: a `SignedAward`.
pub const KIND_AWARD: u32 = 2;
/// `AgcRelayItemRequest.kind`: a stage action (a first sync or a release).
pub const KIND_STAGE_ACTION: u32 = 3;
/// `AgcRelayItemRequest.kind`: a `SignedCancel`.
pub const KIND_CANCEL: u32 = 4;
/// `AgcRelayItemRequest.kind` (Story 8.7d, D-206): a Foundation payment (`FoundationPayment`'s wire encoding), in its own lane quota.
pub const KIND_FOUNDATION: u32 = 5;
/// `AgcRelayItemRequest.kind` (Story 10.2, D-215): a term-decision SEAL (`TermItem::Seal`'s wire encoding), in the lane's term quota.
pub const KIND_TERM_SEAL: u32 = 6;
/// `AgcRelayItemRequest.kind` (Story 10.2, D-215): a term-decision CHUNK (`TermItem::Chunk`'s wire encoding), in the lane's term quota.
pub const KIND_TERM_CHUNK: u32 = 7;
/// `AgcRelayItemRequest.kind` (Story 14.8a, D-222 item 1, D-813 item 4): a TWO-input payment (`TwoInputPayment::to_wire_bytes`, exactly 793 B, or 1,593 B behind a trailer), the
/// sixth list's own relay kind. An item of this kind is decoded ONLY as a two-input payment, and a `KIND_PAYMENT` item only as a one-input payment:
/// neither is ever reinterpreted by its length.
pub const KIND_TWO_INPUT_PAYMENT: u32 = 8;
/// `AgcRelayItemRequest.kind` (Story 16.24, D-812): a city RE-KEY batch (`TermItem::Rekey`'s wire encoding), in the lane's term quota. ⚠️ 9, not the 8 the
/// spec drafted: Story 14.8a took 8 for the two-input payment first.
pub const KIND_TERM_REKEY: u32 = 9;

/// The most bytes a relayed payment may take: the bound the gRPC submit route reads (`MAX_PAYMENT_BYTES`, 16 KiB; a payment is 751 to 1,593 B, so this bound is generous and the codec's exact lengths decide).
pub const MAX_PAYMENT_WIRE_BYTES: usize = 16 * 1024;

/// `AgcRelayItemResponse.outcome`: the item was admitted.
pub const OUTCOME_ACCEPTED: u32 = 0;
/// A verdict on the item: refused, with the model's reason verbatim, except that a payment refused as held, spent or conflicting carries the one class
/// `PEER_REFUSAL_NOT_TAKEN` (Story 22.17).
pub const OUTCOME_REFUSED: u32 = 1;
/// Not a verdict: the sender's or the node's budget is spent.
pub const OUTCOME_BUSY: u32 = 2;
/// The sender is banned for a while.
pub const OUTCOME_BANNED: u32 = 3;

/// `AgcPushBlockResponse.outcome` (Story 9.10, D-139), one for one with `AgcAnnounceOutcome` / `AgcAnnounceError`: the block was added.
pub const PUSH_ADDED: u32 = 0;
/// The receiver already holds exactly this block.
pub const PUSH_ALREADY_KNOWN: u32 = 1;
/// A branch or a gap: the receiver's poll takes it.
pub const PUSH_NEEDS_SYNC: u32 = 2;
/// Refused (`reason` verbatim): not a block, over the byte cap, or the engine said no.
pub const PUSH_REFUSED: u32 = 3;
/// Deeper than the deepest fork the receiver will take.
pub const PUSH_TOO_OLD: u32 = 4;
/// ⭐ Story 4.7 (`AgcPushCompactResponse.outcome` only): the receiver rebuilt what it could from its pool and lacks the payments named in `missing`.
pub const PUSH_NEEDS_PAYMENTS: u32 = 5;

/// The most admitted items waiting to be sent. Beyond it the OLDEST is dropped.
pub const RELAY_QUEUE_CAP: usize = 1024;
/// **Story 9.10:** the most applied blocks waiting to be pushed. Small on purpose: a block is up to `max_whole_block_bytes` (Story 17.18) and the queue
/// holds them whole (shared, not copied per peer). Beyond it the OLDEST is dropped; the poll heals what a drop missed.
pub const BLOCK_QUEUE_CAP: usize = 8;
/// The most item ids remembered as sent to one peer. Beyond it the oldest is forgotten.
pub const SENT_PER_PEER_CAP: usize = 4096;
/// The most peers the ledger tracks. Beyond it the peer whose ledger is smallest is forgotten.
pub const SENT_PEERS_CAP: usize = 1024;

/// The most bytes a relayed item of this `kind` may carry, or `None` for a kind that is not one.
pub fn max_wire_bytes(kind: u32) -> Option<usize> {
    match kind {
        KIND_PAYMENT => Some(MAX_PAYMENT_WIRE_BYTES),
        KIND_AWARD | KIND_STAGE_ACTION | KIND_CANCEL => Some(super::item_lane::MAX_ITEM_WIRE_BYTES),
        KIND_FOUNDATION => Some(super::item_lane::MAX_FOUNDATION_WIRE_BYTES),
        KIND_TERM_SEAL => Some(super::item_lane::MAX_TERM_WIRE_BYTES),
        KIND_TERM_CHUNK => Some(phase1_math::TERM_CHUNK_MAX_BYTES),
        KIND_TERM_REKEY => Some(super::item_lane::MAX_TERM_REKEY_WIRE_BYTES),
        // Story 14.8a, Story 24.7a: the LARGER of the two lengths of the encoding (1,593 B with a trailer; the codec refuses every length but 793 and 1,593).
        KIND_TWO_INPUT_PAYMENT => Some(crate::validation::payment::PAIR_TWO_INPUT_FIRST_WIRE_LEN),
        _ => None,
    }
}

/// One admitted item, ready to be sent on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayItem {
    pub kind: u32,
    pub wire: Vec<u8>,
    /// Whoever offered it to this node, as the host saw it (a peer's node id bytes, or a gRPC caller's address key). The relay never
    /// sends an item back to the peer it came from.
    pub from_peer: Option<Vec<u8>>,
}

impl RelayItem {
    /// The item's identity for the sent ledger: a hash over its kind and bytes.
    pub fn id(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(self.kind.to_be_bytes());
        h.update(&self.wire);
        h.finalize().into()
    }
}

/// **Story 9.10 (D-139): one block this node APPLIED as its new tip**, ready to be pushed on (method 8 of `t/agcsync/1`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RelayBlock {
    pub height: u64,
    /// The block's hash for this network: its identity in the sent ledger, and what the send task compares with the tip.
    pub hash: [u8; 32],
    /// `AgcBlock::to_bytes`, exactly what `apply_block_bytes` takes. Shared across the sends.
    pub bytes: std::sync::Arc<Vec<u8>>,
    /// The peer it came from, if one pushed it; the push is never sent back to it.
    pub from_peer: Option<Vec<u8>>,
}

/// The bounded queue of admitted items. Many producers (the host's thread), one consumer (the relay task).
///
/// **Story 9.10:** generic, so the block relay's queue is the same bounded, drop-oldest, never-blocking structure with a smaller cap
/// ([`BlockRelayQueue`]); [`RelayQueue`] is the item queue Story 9.9 built, unchanged.
#[derive(Debug)]
pub struct BoundedQueue<T> {
    items: Mutex<VecDeque<T>>,
    dropped: std::sync::atomic::AtomicU64,
    cap: usize,
    notify: tokio::sync::Notify,
}

/// The queue of admitted payments and Mechanism 3 items (Story 9.9).
pub type RelayQueue = BoundedQueue<RelayItem>;

/// The queue of blocks this node applied (Story 9.10), at most [`BLOCK_QUEUE_CAP`] of them.
pub type BlockRelayQueue = BoundedQueue<RelayBlock>;

impl Default for RelayQueue {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockRelayQueue {
    pub fn new_blocks() -> Self {
        Self::with_cap(BLOCK_QUEUE_CAP)
    }
}

impl RelayQueue {
    pub fn new() -> Self {
        Self::with_cap(RELAY_QUEUE_CAP)
    }
}

impl<T> BoundedQueue<T> {
    pub fn with_cap(cap: usize) -> Self {
        BoundedQueue {
            items: Mutex::new(VecDeque::new()),
            dropped: std::sync::atomic::AtomicU64::new(0),
            cap: cap.max(1),
            notify: tokio::sync::Notify::new(),
        }
    }

    /// Queue an admitted item. **Never blocks**: a full queue drops its oldest item first.
    pub fn push(&self, item: T) {
        {
            let mut q = self.items.lock().unwrap_or_else(|e| e.into_inner());
            while q.len() >= self.cap {
                q.pop_front();
                self.dropped.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            q.push_back(item);
        }
        self.notify.notify_one();
    }

    /// The oldest waiting item, if any.
    pub fn try_pop(&self) -> Option<T> {
        self.items.lock().unwrap_or_else(|e| e.into_inner()).pop_front()
    }

    /// Wait for the oldest item. One consumer only.
    pub async fn pop(&self) -> T {
        loop {
            if let Some(i) = self.try_pop() {
                return i;
            }
            // `notify_one` stores a permit when nobody waits, so a push between `try_pop` and here is not lost.
            self.notify.notified().await;
        }
    }

    pub fn len(&self) -> usize {
        self.items.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// How many items were dropped, oldest first, because the queue was full.
    pub fn dropped(&self) -> u64 {
        self.dropped.load(std::sync::atomic::Ordering::Relaxed)
    }
}

#[derive(Debug, Default)]
struct PeerSent {
    order: VecDeque<[u8; 32]>,
    set: HashSet<[u8; 32]>,
}

/// What this node has already sent to each peer. Bounded in both directions.
#[derive(Debug, Default)]
pub struct SentLedger {
    peers: HashMap<Vec<u8>, PeerSent>,
    per_peer_cap: usize,
    peers_cap: usize,
}

impl SentLedger {
    pub fn new() -> Self {
        Self::with_caps(SENT_PER_PEER_CAP, SENT_PEERS_CAP)
    }

    pub fn with_caps(per_peer_cap: usize, peers_cap: usize) -> Self {
        SentLedger { peers: HashMap::new(), per_peer_cap: per_peer_cap.max(1), peers_cap: peers_cap.max(1) }
    }

    /// Record that `id` is being sent to `peer`. `true` = it had not been sent to that peer before (send it); `false` = already sent.
    pub fn first_send(&mut self, peer: &[u8], id: [u8; 32]) -> bool {
        if !self.peers.contains_key(peer) && self.peers.len() >= self.peers_cap {
            if let Some(smallest) = self.peers.iter().min_by_key(|(_, p)| p.order.len()).map(|(k, _)| k.clone()) {
                self.peers.remove(&smallest);
            }
        }
        let p = self.peers.entry(peer.to_vec()).or_default();
        if !p.set.insert(id) {
            return false;
        }
        p.order.push_back(id);
        while p.order.len() > self.per_peer_cap {
            if let Some(old) = p.order.pop_front() {
                p.set.remove(&old);
            }
        }
        true
    }

    /// Take back a `first_send`: the send failed or was not taken (a transient fault, or "needs sync"), so a later offer of `id` to `peer` must
    /// not be suppressed. A no-op for an id not recorded.
    pub fn forget(&mut self, peer: &[u8], id: &[u8; 32]) {
        if let Some(p) = self.peers.get_mut(peer) {
            if p.set.remove(id) {
                p.order.retain(|x| x != id);
            }
        }
    }

    pub fn tracked_peers(&self) -> usize {
        self.peers.len()
    }

    pub fn sent_to(&self, peer: &[u8]) -> usize {
        self.peers.get(peer).map_or(0, |p| p.order.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(n: u8) -> RelayItem {
        RelayItem { kind: KIND_AWARD, wire: vec![n; 4], from_peer: None }
    }

    #[test]
    fn a_full_queue_drops_the_oldest_and_never_blocks() {
        let q = RelayQueue::with_cap(3);
        for n in 1..=5u8 {
            q.push(item(n));
        }
        assert_eq!((q.len(), q.dropped()), (3, 2));
        assert_eq!(q.try_pop(), Some(item(3)), "the two oldest were dropped");
        assert_eq!(q.try_pop(), Some(item(4)));
        assert_eq!(q.try_pop(), Some(item(5)));
        assert_eq!(q.try_pop(), None);
    }

    #[tokio::test]
    async fn pop_wakes_for_a_push_that_came_before_it_waited() {
        let q = std::sync::Arc::new(RelayQueue::new());
        q.push(item(9));
        assert_eq!(q.pop().await, item(9));
        let q2 = q.clone();
        let waiter = tokio::spawn(async move { q2.pop().await });
        tokio::task::yield_now().await;
        q.push(item(7));
        assert_eq!(tokio::time::timeout(std::time::Duration::from_secs(5), waiter).await.unwrap().unwrap(), item(7));
    }

    #[test]
    fn an_item_is_sent_to_a_peer_once_and_to_another_peer_separately() {
        let mut l = SentLedger::new();
        let id = item(1).id();
        assert!(l.first_send(b"a", id));
        assert!(!l.first_send(b"a", id), "never twice to one peer");
        assert!(l.first_send(b"b", id));
        assert_ne!(item(1).id(), item(2).id());
        let other_kind = RelayItem { kind: KIND_CANCEL, wire: item(1).wire, from_peer: None };
        assert_ne!(other_kind.id(), item(1).id(), "the kind is part of the identity");
    }

    #[test]
    fn a_forgotten_send_may_be_made_again() {
        let mut l = SentLedger::new();
        let id = item(1).id();
        assert!(l.first_send(b"a", id));
        l.forget(b"a", &id);
        assert_eq!(l.sent_to(b"a"), 0);
        assert!(l.first_send(b"a", id), "a failed send is retried");
        l.forget(b"zz", &id);
    }

    #[test]
    fn the_ledger_is_bounded_per_peer_and_in_peers() {
        let mut l = SentLedger::with_caps(2, 2);
        for n in 1..=3u8 {
            assert!(l.first_send(b"a", item(n).id()));
        }
        assert_eq!(l.sent_to(b"a"), 2);
        assert!(l.first_send(b"a", item(1).id()), "the oldest id was forgotten, so it may go again");
        l.first_send(b"b", item(1).id());
        l.first_send(b"c", item(1).id());
        assert!(l.tracked_peers() <= 2);
    }

    #[test]
    fn the_kinds_and_their_bounds() {
        assert_eq!(max_wire_bytes(KIND_PAYMENT), Some(MAX_PAYMENT_WIRE_BYTES));
        for k in [KIND_AWARD, KIND_STAGE_ACTION, KIND_CANCEL] {
            // Story 23.3 (D-844): an award and a cancellation carry a 7,920 B hybrid signature, so the bound is 8 KiB (it was 1,024).
            assert_eq!(max_wire_bytes(k), Some(super::super::item_lane::MAX_ITEM_WIRE_BYTES));
        }
        assert_eq!(max_wire_bytes(KIND_FOUNDATION), Some(super::super::item_lane::MAX_FOUNDATION_WIRE_BYTES));
        // Story 10.2: the term decision's two kinds, each with its own bound (a seal 8 KB, a chunk 4 KB).
        assert_eq!(max_wire_bytes(KIND_TERM_SEAL), Some(phase1_math::TERM_SEAL_MAX_BYTES));
        assert_eq!(max_wire_bytes(KIND_TERM_CHUNK), Some(phase1_math::TERM_CHUNK_MAX_BYTES));
        assert_eq!((KIND_TERM_SEAL, KIND_TERM_CHUNK), (6, 7));
        assert_eq!(max_wire_bytes(0), None);
        // Story 14.8a, Story 24.7a: 8 is the two-input payment's kind, bounded at the larger of its two lengths, 1,593 B.
        assert_eq!(KIND_TWO_INPUT_PAYMENT, 8);
        assert_eq!(max_wire_bytes(KIND_TWO_INPUT_PAYMENT), Some(1_593));
        // Story 16.24 (D-812): 9 is the city re-key batch, bounded at `REKEY_ITEM_MAX_BYTES` (it was "not a kind" until this story); 10 is not a kind.
        assert_eq!(KIND_TERM_REKEY, 9);
        assert_eq!(max_wire_bytes(KIND_TERM_REKEY), Some(phase1_math::REKEY_ITEM_MAX_BYTES));
        assert_eq!(max_wire_bytes(10), None);
    }
}
