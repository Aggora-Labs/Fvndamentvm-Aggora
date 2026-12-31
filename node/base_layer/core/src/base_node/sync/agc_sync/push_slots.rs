// Copyright 2026. The AggoraCoin Project
//
// Story 12.2 (D-213; `map-network.md` G5 the push half, O10): **a pushed block's slots belong to a peer, and a refusal is written down.**
//
// Before this story `MAX_CONCURRENT_PUSH_CALLS` (2) was one process-wide counter, so ONE peer could hold every slot and send every honest
// push to the 2 s poll. Now a peer holds at most [`MAX_PUSH_CALLS_PER_PEER`] of the [`MAX_CONCURRENT_PUSH_CALLS`] node-wide slots, and the
// slot is released when its call ends. And a push the node REFUSED (a block it judged bad, a block that is not a block, a RandomX seed
// it would not build a VM for) leaves a record against the sender, which is what Story 12.4 acts on: this file DECIDES NOTHING and bans
// nobody. ⛔ A `SeedNotAdmitted` is recorded under its own count because an honest seed rotation can cause it: 12.4 must not ban on it alone.
//
// Story 20.12b (D-834, DW-1130, DW-1142): a sync stream must MOVE ([`StreamPace`]); a share of the node-wide stream places and serving bytes is kept
// for the peers the node chose, and header reads have a cap of their own ([`ServingBudget`]). Node policy, never consensus. `[CANDIDATE]`.
//
// Both tables are bounded (I-10): the refusal ledger keeps at most [`MAX_REFUSAL_RECORDS`] peers, dropping the least recently refused.
//
// Story 20.12a (D-834, E9): **two free identities must not keep an honest push out.** A peer the node chose (it dialled it, or the operator named
// it in `pinned_peers` or `force_sync_peers`) has [`MAX_DIALLED_PUSH_CALLS`] slot(s) of its own beside the general ones, and a push that added nothing is counted against the
// sender's ADDRESS RANGE ([`FreePushes`]), never against its node id. Node policy, never consensus. `[CANDIDATE]`.
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
        Mutex,
    },
    time::{Duration, Instant},
};

use tari_comms::connection_manager::PoolAddressGroup;

use crate::agc_service::junk_defence::{
    GENERAL_BURST,
    GENERAL_REFILL_PER_SEC,
    GRADUATION_VALID,
    NEW_PEER_BURST,
    NEW_PEER_REFILL_PER_SEC,
    VERIFY_COST_TWO_INPUT_US,
    VERIFY_COST_US,
};

/// How many pushed blocks may be in judgement at once, node-wide. A block costs a proof-of-work check, then (on the tip) a full apply;
/// the host applies one at a time anyway, so more would only queue bytes in memory (I-10). These are the GENERAL slots, open to every
/// peer; Story 20.12a adds [`MAX_DIALLED_PUSH_CALLS`] beside them.
pub const MAX_CONCURRENT_PUSH_CALLS: usize = 2;
/// **Story 20.12a: the push slots no inbound stranger may take**, beside the [`MAX_CONCURRENT_PUSH_CALLS`] general ones. One is enough for one
/// honest block to be judged however the general slots are held, and it is added rather than carved out so a stranger is served as before.
/// The cost is at most one more block in memory (I-10): the node-wide bound is the sum of the two.
pub const MAX_DIALLED_PUSH_CALLS: usize = 1;
/// **Story 20.12a: the window a range's unproductive pushes are counted over**: one block target (D-805), the length of the other windows.
pub const FREE_PUSH_WINDOW: Duration = Duration::from_secs(60);
/// **Story 20.12a: how many pushes that added nothing one address range may make in one [`FREE_PUSH_WINDOW`]** (`[ESTIMATE]`, node policy).
/// Derivation: 8 honest nodes of one range pushing to this node, each making the pusher's 3 attempts at a block (`agc_relay::MAX_ATTEMPTS` in
/// `agc_node`, held there by a test), for 4 blocks in one window (the target is one, and more than 4 is rare): 8 x 3 x 4 = 96. For an attacker
/// it is under two calls a second per range, each of which holds a slot only while one block is judged. A compact push that has to send
/// payments is two calls: its first round stays counted even when the second adds the block, and an unproductive attempt can leave two units, so a
/// range of two-round pushers is covered for fewer than 4 blocks (the poll takes what is refused). Not measured.
pub const FREE_PUSHES_PER_RANGE: u32 = 96;
/// How many ranges' windows are kept (I-10): when full, the oldest is dropped.
pub const MAX_FREE_PUSH_RANGES: usize = 1_024;
/// How many of those slots one peer may hold: with the ceiling at 2, one peer can never hold them all.
pub const MAX_PUSH_CALLS_PER_PEER: usize = 1;
/// How many peers' refusal records are kept.
pub const MAX_REFUSAL_RECORDS: usize = 1_024;

#[derive(Debug, Default)]
struct Slots {
    /// General slots held.
    total: usize,
    /// Story 20.12a: reserved slots held (only a chosen peer takes one).
    reserved: usize,
    per_peer: HashMap<Vec<u8>, usize>,
}

/// **Story 12.4 (DW-385, `map-network.md` G5 the relay half):** how many relayed items may be in admission at once, node-wide. A relayed
/// payment costs a proof verification (~10 ms); a peer that finds none free is told `busy` (not a verdict).
pub const MAX_CONCURRENT_RELAY_CALLS: usize = 4;
/// How many of those slots one peer may hold: with the ceiling at 4, one peer can never hold them all, so other peers' relays are admitted.
pub const MAX_RELAY_CALLS_PER_PEER: usize = 2;
/// **DW-2404: the relay slots no inbound stranger may take**, beside the [`MAX_CONCURRENT_RELAY_CALLS`] general ones, for the same peers the
/// push's [`MAX_DIALLED_PUSH_CALLS`] is kept for (this node dialled them, or the operator named them). One peer's full share, added rather than
/// carved out so every other peer is served as before. The cost is at most this many more items in admission at once (I-10). Node policy,
/// never consensus. `[CANDIDATE]`.
pub const MAX_DIALLED_RELAY_CALLS: usize = MAX_RELAY_CALLS_PER_PEER;

/// The admission slots of one RPC: per peer, with a node-wide ceiling. The push slots and the relay slots are two of these.
#[derive(Debug)]
pub struct PushSlots {
    slots: Mutex<Slots>,
    ceiling: usize,
    /// Story 20.12a: slots beside `ceiling` that only a chosen peer may take.
    reserved: usize,
    per_peer_max: usize,
}

/// The relay slots: the same structure, other limits (see [`PushSlots::for_relay`]).
pub type RelaySlots = PushSlots;

impl Default for PushSlots {
    /// The push slots: [`MAX_CONCURRENT_PUSH_CALLS`] general and [`MAX_DIALLED_PUSH_CALLS`] reserved node-wide, [`MAX_PUSH_CALLS_PER_PEER`] a peer.
    fn default() -> Self {
        Self { reserved: MAX_DIALLED_PUSH_CALLS, ..Self::with_limits(MAX_CONCURRENT_PUSH_CALLS, MAX_PUSH_CALLS_PER_PEER) }
    }
}

/// A held slot: frees itself on drop.
#[derive(Debug)]
pub struct PushSlot {
    owner: Arc<PushSlots>,
    peer: Vec<u8>,
    reserved: bool,
}

impl Drop for PushSlot {
    fn drop(&mut self) {
        let mut s = self.owner.slots.lock().unwrap_or_else(|e| e.into_inner());
        if self.reserved {
            s.reserved = s.reserved.saturating_sub(1);
        } else {
            s.total = s.total.saturating_sub(1);
        }
        if let Some(n) = s.per_peer.get_mut(&self.peer) {
            *n = n.saturating_sub(1);
            if *n == 0 {
                s.per_peer.remove(&self.peer);
            }
        }
    }
}

impl PushSlots {
    /// Slots with these limits.
    pub fn with_limits(ceiling: usize, per_peer_max: usize) -> Self {
        Self { slots: Mutex::new(Slots::default()), ceiling, reserved: 0, per_peer_max }
    }

    /// **Story 12.4 (DW-385): the relay slots**, [`MAX_CONCURRENT_RELAY_CALLS`] general and [`MAX_DIALLED_RELAY_CALLS`] reserved (DW-2404)
    /// node-wide, [`MAX_RELAY_CALLS_PER_PEER`] a peer.
    pub fn for_relay() -> Self {
        Self { reserved: MAX_DIALLED_RELAY_CALLS, ..Self::with_limits(MAX_CONCURRENT_RELAY_CALLS, MAX_RELAY_CALLS_PER_PEER) }
    }

    /// A general slot for `peer`, or `None` if the general ceiling is reached or `peer` already holds its share.
    pub fn try_acquire(self: &Arc<Self>, peer: &[u8]) -> Option<PushSlot> {
        self.try_acquire_for(peer, false)
    }

    /// **Story 20.12a:** a slot for `peer`. A `chosen` peer (one this node dialled, or the operator named: never anything the peer says)
    /// takes a reserved slot first and a general one when those are held; every other peer takes general slots only. The per-peer cap
    /// counts both kinds together.
    pub fn try_acquire_for(self: &Arc<Self>, peer: &[u8], chosen: bool) -> Option<PushSlot> {
        let mut s = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if s.per_peer.get(peer).copied().unwrap_or(0) >= self.per_peer_max {
            return None;
        }
        let reserved = chosen && s.reserved < self.reserved;
        if reserved {
            s.reserved += 1;
        } else if s.total < self.ceiling {
            s.total += 1;
        } else {
            return None;
        }
        *s.per_peer.entry(peer.to_vec()).or_insert(0) += 1;
        Some(PushSlot { owner: self.clone(), peer: peer.to_vec(), reserved })
    }

    /// Slots held now, node-wide, of both kinds (tests).
    pub fn held(&self) -> usize {
        let s = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        s.total + s.reserved
    }
}

/// One unit charged to a range's window, so it can be given back if the push added a block.
#[derive(Debug)]
pub struct FreePush {
    range: PoolAddressGroup,
    window: Instant,
}

/// **Story 20.12a: the pushes that cost the pusher nothing, counted per ADDRESS RANGE** (the range of Stories 18.9 and 20.3: an IPv4 /16, an
/// IPv6 /32, read from the connection), never per node id. A push is charged BEFORE it takes a slot and given back ([`FreePushes::refund`])
/// if it added a block, so what stays counted is every other end: already known, needs a sync, a refusal, a call the caller abandoned. A range
/// whose window is full takes no slot until the window ends. The window is fixed from its first charge (a refused call does not extend it).
/// Time is passed in, so a test uses virtual time. Bounded by [`MAX_FREE_PUSH_RANGES`].
#[derive(Debug)]
pub struct FreePushes {
    windows: Mutex<HashMap<PoolAddressGroup, (Instant, u32)>>,
    length: Duration,
    budget: u32,
}

impl Default for FreePushes {
    fn default() -> Self {
        Self::with_limits(FREE_PUSH_WINDOW, FREE_PUSHES_PER_RANGE)
    }
}

impl FreePushes {
    pub fn with_limits(length: Duration, budget: u32) -> Self {
        Self { windows: Mutex::new(HashMap::new()), length, budget }
    }

    /// Charges one push to `range` at `now`, or `None` if its window is full.
    pub fn try_charge(&self, range: PoolAddressGroup, now: Instant) -> Option<FreePush> {
        let mut w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if !w.contains_key(&range) && w.len() >= MAX_FREE_PUSH_RANGES {
            if let Some(oldest) = w.iter().min_by_key(|(_, (start, _))| *start).map(|(k, _)| *k) {
                w.remove(&oldest);
            }
        }
        let e = w.entry(range).or_insert((now, 0));
        if now.saturating_duration_since(e.0) >= self.length {
            *e = (now, 0);
        }
        if e.1 >= self.budget {
            return None;
        }
        e.1 += 1;
        Some(FreePush { range, window: e.0 })
    }

    /// Gives a charge back (the push added a block, or this node failed). A charge of a window that has since ended gives back nothing.
    pub fn refund(&self, charge: FreePush) {
        let mut w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = w.get_mut(&charge.range) {
            if e.0 == charge.window {
                e.1 = e.1.saturating_sub(1);
            }
        }
    }

    /// Ranges with a window (tests).
    pub fn len(&self) -> usize {
        self.windows.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// **The relayed payments whose proof failed that all strangers together may cost this node in a second, and at once** (`[ESTIMATE]`, node policy).
/// The pool's junk budget keeps half for peers with a payment history (`agc_service/junk_defence.rs`). Of the other, general half, strangers may spend two
/// thirds; what is left is always there for the peers this node dialled or its operator named. The limit is at this door because the door knows the
/// connection. A payment that is admitted, or refused before its proof is checked, spends nothing.
pub const STRANGER_PROOFS_PER_SEC: u64 = GENERAL_REFILL_PER_SEC * 2 / 3;
pub const STRANGER_PROOF_BURST: u64 = GENERAL_BURST * 2 / 3;
// With every stranger's payment priced as the dearer shape, two dialled newcomers' whole burst and four at their full rate still fit beside the strangers.
const _: () = assert!(STRANGER_PROOF_BURST * VERIFY_COST_TWO_INPUT_US + 2 * NEW_PEER_BURST * VERIFY_COST_TWO_INPUT_US <= GENERAL_BURST * VERIFY_COST_US);
const _: () = assert!(
    STRANGER_PROOFS_PER_SEC * VERIFY_COST_TWO_INPUT_US + 4 * NEW_PEER_REFILL_PER_SEC * VERIFY_COST_TWO_INPUT_US <=
        GENERAL_REFILL_PER_SEC * VERIFY_COST_US
);
/// **The failed proofs one address range (an IPv4 /16, an IPv6 /32) may send in one [`FREE_PUSH_WINDOW`] while the strangers' tokens
/// are scarce** (under half of [`STRANGER_PROOF_BURST`]). Four identities' worth: each is banned at its fourth. An honest node checks a payment before it
/// relays it, so none of its proofs fail; a conflict it relays may be checked and held, which keeps its token and not its range's place. The strangers' rate
/// is 26 x 60 / 16, about 98 ranges' worth, so a few ranges cannot use it up. While the tokens are not scarce no range is refused: the peers of one range
/// (one home router, one mobile operator) share what comes back. A source with no range (loopback, a Tor forwarder's peers) is held to the tokens only.
pub const STRANGER_PROOFS_PER_RANGE: u32 = 16;
/// How many senders' admitted payments are remembered (I-10). An entry needs a valid payment this node did not have yet, the sender's own or another's that
/// it relayed first; when full, the one with the fewest goes.
pub const MAX_PROVEN_RELAYERS: usize = 1_024;

/// What became of the verification a relayed payment was let in for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProofOutcome {
    /// The payment was admitted: its cost comes back, and it counts towards its sender's history.
    Admitted,
    /// The payment was refused before its proof was checked.
    NotChecked,
    /// The pool kept its charge, but no proof of the sender's failed: the token is spent, its range's place comes back.
    Kept,
    /// The proof was checked and failed.
    Failed,
}

/// What [`StrangerProofs::try_charge`] took, for [`StrangerProofs::settle`].
#[derive(Debug)]
pub struct ProofCharge {
    /// A token was taken (a sender with a history takes none).
    token: bool,
    range: Option<FreePush>,
}

impl ProofCharge {
    /// For a sender this node chose: nothing is taken, and settling it still counts towards the sender's history, which it keeps if it later connects in.
    pub fn free() -> Self {
        Self { token: false, range: None }
    }
}

/// **The strangers' part of the general half of the junk budget**, at the door that knows the connection. See [`STRANGER_PROOFS_PER_SEC`]
/// and [`STRANGER_PROOFS_PER_RANGE`]. A sender with [`GRADUATION_VALID`] admitted payments is not held to it: the pool's reserved half stands
/// behind it, until a proof of its fails. Time is passed in.
#[derive(Debug)]
pub struct StrangerProofs {
    state: Mutex<ProofTokens>,
    ranges: FreePushes,
}

#[derive(Debug)]
struct ProofTokens {
    /// Thousandths of a token.
    milli: u64,
    /// `None` until the first charge.
    refilled: Option<Instant>,
    /// Admitted payments per sender.
    admitted: HashMap<Vec<u8>, u32>,
    refused: u64,
    logged: Option<Instant>,
}

impl Default for StrangerProofs {
    fn default() -> Self {
        Self {
            state: Mutex::new(ProofTokens {
                milli: STRANGER_PROOF_BURST * 1_000,
                refilled: None,
                admitted: HashMap::new(),
                refused: 0,
                logged: None,
            }),
            ranges: FreePushes::with_limits(FREE_PUSH_WINDOW, STRANGER_PROOFS_PER_RANGE),
        }
    }
}

impl StrangerProofs {
    /// Lets one payment of the stranger `sender` through to the pool at `now`, or `None`: "offer it again shortly", never a verdict.
    pub fn try_charge(&self, sender: &[u8], range: Option<PoolAddressGroup>, now: Instant) -> Option<ProofCharge> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.admitted.get(sender).is_some_and(|n| *n >= GRADUATION_VALID) {
            return Some(ProofCharge::free());
        }
        let since = *s.refilled.get_or_insert(now);
        // elapsed ms x tokens a second = thousandths of a token; the part of a millisecond stays for the next refill
        let elapsed = u64::try_from(now.saturating_duration_since(since).as_millis()).unwrap_or(u64::MAX);
        if elapsed > 0 {
            s.milli = s.milli.saturating_add(elapsed.saturating_mul(STRANGER_PROOFS_PER_SEC)).min(STRANGER_PROOF_BURST * 1_000);
            s.refilled = Some(since + Duration::from_millis(elapsed));
        }
        let scarce = s.milli < STRANGER_PROOF_BURST * 1_000 / 2;
        let charge = range.and_then(|r| self.ranges.try_charge(r, now));
        let range_spent = range.is_some() && charge.is_none();
        if s.milli < 1_000 || (scarce && range_spent) {
            if let Some(charge) = charge {
                self.ranges.refund(charge);
            }
            s.refused += 1;
            return None;
        }
        s.milli -= 1_000;
        Some(ProofCharge { token: true, range: charge })
    }

    /// Says what became of the payment `charge` was taken for.
    pub fn settle(&self, sender: &[u8], charge: ProofCharge, outcome: ProofOutcome) {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        match outcome {
            ProofOutcome::Failed => {
                s.admitted.remove(sender);
                return;
            },
            ProofOutcome::Admitted => {
                if !s.admitted.contains_key(sender) && s.admitted.len() >= MAX_PROVEN_RELAYERS {
                    if let Some(least) = s.admitted.iter().min_by_key(|(_, n)| **n).map(|(k, _)| k.clone()) {
                        s.admitted.remove(&least);
                    }
                }
                let n = s.admitted.entry(sender.to_vec()).or_insert(0);
                *n = n.saturating_add(1);
            },
            ProofOutcome::Kept | ProofOutcome::NotChecked => {},
        }
        if charge.token && outcome != ProofOutcome::Kept {
            s.milli = s.milli.saturating_add(1_000).min(STRANGER_PROOF_BURST * 1_000);
        }
        if let Some(range) = charge.range {
            self.ranges.refund(range);
        }
    }

    /// The refusals so far, at most once a [`SERVING_LOG_EVERY`], when there has been one: the caller writes the operator's line.
    pub fn log_due(&self, now: Instant) -> Option<u64> {
        let mut s = self.state.lock().unwrap_or_else(|e| e.into_inner());
        if s.refused == 0 || s.logged.is_some_and(|l| now.saturating_duration_since(l) < SERVING_LOG_EVERY) {
            return None;
        }
        s.logged = Some(now);
        Some(s.refused)
    }
}

/// **Story 12.3 (`map-network.md` G11): one exclusive sync stream per peer, upstream's rule** (`try_add_exclusive_session`: one session per
/// `NodeId`, the second refused). A peer reading headers or blocks holds its stream until it ends; a second stream from the same peer
/// meanwhile is refused (`forbidden`), so one peer cannot make this node read several ranges of its chain at once (I-10). Bounded by
/// the number of peers with a stream in flight, each holding one entry.
#[derive(Debug, Default)]
pub struct StreamSessions {
    open: Mutex<OpenStreams>,
    /// Story 18.8: at most this many streams from one source bucket; `None` is no cap (a test's default, `StreamSessions::default()`).
    per_address: Option<usize>,
}

#[derive(Debug, Default)]
struct OpenStreams {
    peers: std::collections::HashSet<Vec<u8>>,
    /// **Story 18.8 (DW-947): streams open per source bucket** (an IPv4 address or an IPv6 /64: Story 18.7's `per_source_key`, read by the RPC
    /// server from the connection and handed down in the request's context), never per node id, which costs nothing to multiply.
    per_source: HashMap<std::net::IpAddr, usize>,
    /// When this node last cut a stream of a network. At most [`MAX_CUT_NETWORKS`]; when full, the oldest is dropped.
    cuts: HashMap<std::net::IpAddr, Instant>,
}

impl OpenStreams {
    fn note_cut(&mut self, network: std::net::IpAddr, now: Instant) {
        if !self.cuts.contains_key(&network) && self.cuts.len() >= MAX_CUT_NETWORKS {
            if let Some(oldest) = self.cuts.iter().min_by_key(|(_, at)| **at).map(|(k, _)| *k) {
                self.cuts.remove(&oldest);
            }
        }
        self.cuts.insert(network, now);
    }

    /// May `source`'s network take one of the places kept for networks that hold none?
    fn is_newcomer(&self, source: std::net::IpAddr, now: Instant) -> bool {
        let network = network_of(source);
        !self.per_source.keys().any(|held| network_of(*held) == network) &&
            !self.cuts.get(&network).is_some_and(|at| now.saturating_duration_since(*at) < STREAM_CUT_WAIT)
    }
}

/// The network a source bucket belongs to: the IPv4 /16 or the IPv6 /32, as in `pool_address_group`.
fn network_of(source: std::net::IpAddr) -> std::net::IpAddr {
    match source {
        std::net::IpAddr::V4(ip) => {
            let [a, b, _, _] = ip.octets();
            std::net::IpAddr::from([a, b, 0, 0])
        },
        std::net::IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            std::net::IpAddr::from([a, b, 0, 0, 0, 0, 0, 0])
        },
    }
}

/// **How long after this node cut one of its streams a network is not a newcomer** (`[ESTIMATE]`, node policy): five rate windows, so a holder
/// that lets its stream be cut does not have one of the kept places back a moment later. It only waits for the kept places: while the node is not
/// busy the network is served as before.
pub const STREAM_CUT_WAIT: Duration = Duration::from_secs(5 * STREAM_RATE_WINDOW.as_secs());
/// Why [`StreamSessions::try_open_within`] gave no session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionRefusal {
    /// The peer, or its address, already has its share open: it must end one first.
    ShareOpen,
    /// The places any network may take are in use, and the peer's network is not a newcomer: it may ask again shortly.
    NetworkWaits,
}

/// How many networks' cuts are remembered (I-10).
pub const MAX_CUT_NETWORKS: usize = 1_024;

/// **Story 18.8 (DW-947, I-10): the most sync streams one source bucket may hold open at once** (`[ESTIMATE]`, local policy, never consensus). A quarter of
/// [`MAX_CONCURRENT_STREAMS`]: one address range, whatever its node ids, can hold no more than a quarter of the node's stream places, so
/// four ranges are needed to take them all and an honest peer on a fifth is served. An honest address needs one (a node syncs from us over one stream at a time;
/// four is room for the nodes of one household or one NAT).
pub const MAX_STREAMS_PER_ADDRESS: usize = MAX_CONCURRENT_STREAMS / 4;

/// **Story 18.8 (DW-947): how long a stream waits for its requester to take ONE item before it gives up its place.** The requester's own request deadline is
/// 20 s with a 5 s grace (`agc_peer_sync::REQUEST_DEADLINE`); three times that is 60 s, so a requester that has not taken one item in a minute has long since
/// abandoned the call on any honest client and is holding the place for nobody. This bounds ONE wait; a requester that takes an item just inside it, again
/// and again, is cut by the rate floor ([`StreamPace`], Story 20.12b).
/// The margin for a thin link: the largest frame is 6 MiB (`RPC_MAX_FRAME_SIZE`), so a minute is a floor of about 100 KB/s (0.8 Mbit/s) before an honest reader loses a
/// stream, and it only has to RE-ASK from where it stopped (the response budget already cuts streams short). `[ESTIMATE]`, node policy.
pub const STREAM_IDLE_LIMIT: Duration = Duration::from_secs(60);

/// **Story 20.12b (DW-1130): the window the stream rate is measured over**, counted in time this node spent WAITING for the requester (a slow disk or a
/// long apply on this node is never the requester's rate). Two [`STREAM_IDLE_LIMIT`]s: one long pause, which the idle limit allows, is never enough
/// to be judged on. `[ESTIMATE]`, node policy.
pub const STREAM_RATE_WINDOW: Duration = Duration::from_secs(2 * 60);
/// **Story 20.12b: the bytes a requester keeps its stream by taking in one [`STREAM_RATE_WINDOW`] of waiting**: 8 KiB a second. Derivation: 4.8's THIN
/// link, about 0.8 Mbit/s (100,000 B/s, the figure behind [`STREAM_IDLE_LIMIT`]), takes 12,000,000 B in the window, twelve times this floor, so an
/// honest thin reader keeps its stream even when it shares its link several ways. Bytes only, no count of items: the requester gathers a whole stream
/// before it verifies or applies any of it (`synchronizer.rs`), so an honest reader is held back by its link and nothing else, and a floor in items
/// would only let a holder keep a place with tiny ones. A requester that takes this much keeps its place: the floor bounds what holding costs, it
/// does not stop a holder that pays. It is a RATE: a window that spans longer (long pauses) needs proportionally more. It counts this node's own uplink
/// too: a node that shares a thin link between more than about twelve streams gives each less than the floor and cuts some, which frees the link for
/// the rest. A cut inside a block on the pieces stream loses the requester that whole call: the blocks it had completed go with the open one. `[ESTIMATE]`.
pub const STREAM_MIN_BYTES_PER_WINDOW: u64 = 8 * 1024 * STREAM_RATE_WINDOW.as_secs();
/// **Story 20.12b (DW-1130): one stream's rate, over a sliding window of waiting time.** The stream task tells it each item it queued and how long the
/// queue made it wait. An item counts as TAKEN once more items have been queued after it than the channel holds, so a large item is credited when the
/// requester has taken it, not when it was queued. Time is passed in. Bounded by the items of one request.
#[derive(Debug)]
pub struct StreamPace {
    capacity: usize,
    /// Sizes of the items queued and not yet known to be taken.
    queued: VecDeque<u64>,
    /// `(waited, bytes taken)` per send, oldest first.
    window: VecDeque<(Duration, u64)>,
    waited: Duration,
    bytes: u64,
    /// The session's own mark that this node cut the stream ([`StreamSession`]).
    cut: Option<Arc<AtomicBool>>,
}

impl StreamPace {
    /// A stream whose channel holds `capacity` items.
    pub fn new(capacity: usize) -> Self {
        Self { capacity, queued: VecDeque::new(), window: VecDeque::new(), waited: Duration::ZERO, bytes: 0, cut: None }
    }

    /// The pace of `session`'s stream, so that a cut is remembered against the network the session came from.
    pub fn of(mut self, session: &StreamSession) -> Self {
        self.cut = Some(session.cut.clone());
        self
    }

    /// This node cut the stream: its requester stopped taking items, or took them below the floor. A requester that left is not cut.
    pub fn note_cut(&self) {
        if let Some(cut) = &self.cut {
            cut.store(true, Ordering::Relaxed);
        }
    }

    /// Records an item of `size` bytes queued after `waited`. `false`: the requester is under the floor and the stream gives up its places.
    pub fn sent(&mut self, size: u64, waited: Duration) -> bool {
        self.queued.push_back(size);
        let mut bytes = 0u64;
        while self.queued.len() > self.capacity {
            let Some(taken) = self.queued.pop_front() else { break };
            bytes = bytes.saturating_add(taken);
        }
        self.window.push_back((waited, bytes));
        self.waited = self.waited.saturating_add(waited);
        self.bytes = self.bytes.saturating_add(bytes);
        // slide: drop the oldest sends while what is left still spans a whole window of waiting
        while let Some(&(w, b)) = self.window.front() {
            if self.waited.saturating_sub(w) < STREAM_RATE_WINDOW {
                break;
            }
            self.window.pop_front();
            self.waited = self.waited.saturating_sub(w);
            self.bytes = self.bytes.saturating_sub(b);
        }
        // a rate, not a fixed count: long pauses make the window span more than STREAM_RATE_WINDOW, and it then needs proportionally more
        self.waited < STREAM_RATE_WINDOW ||
            u128::from(self.bytes) * STREAM_RATE_WINDOW.as_millis() >= u128::from(STREAM_MIN_BYTES_PER_WINDOW) * self.waited.as_millis()
    }
}

/// An open stream session: frees the peer's place on drop.
#[derive(Debug)]
pub struct StreamSession {
    owner: Arc<StreamSessions>,
    peer: Vec<u8>,
    source: Option<std::net::IpAddr>,
    /// Set when this node cuts the stream ([`StreamPace::note_cut`]).
    cut: Arc<AtomicBool>,
}

impl Drop for StreamSession {
    fn drop(&mut self) {
        let mut open = self.owner.open.lock().unwrap_or_else(|e| e.into_inner());
        open.peers.remove(&self.peer);
        if let Some(key) = self.source {
            if self.cut.load(Ordering::Relaxed) {
                open.note_cut(network_of(key), Instant::now());
            }
            if let Some(n) = open.per_source.get_mut(&key) {
                *n = n.saturating_sub(1);
                if *n == 0 {
                    open.per_source.remove(&key);
                }
            }
        }
    }
}

impl StreamSessions {
    /// The table the service uses: at most [`MAX_STREAMS_PER_ADDRESS`] streams a source bucket.
    pub fn for_service() -> Self {
        Self { open: Mutex::new(OpenStreams::default()), per_address: Some(MAX_STREAMS_PER_ADDRESS) }
    }

    /// A table with its own per-source cap (tests).
    pub fn with_per_address(cap: usize) -> Self {
        Self { open: Mutex::new(OpenStreams::default()), per_address: Some(cap) }
    }

    /// The session for `peer`, or `None` if it already has one open.
    pub fn try_open(self: &Arc<Self>, peer: &[u8]) -> Option<StreamSession> {
        self.try_open_from(peer, None)
    }

    /// **Story 18.8:** the session for `peer` reading from `source` (its per-source bucket, or `None` for a priority peer, a loopback or exempt source:
    /// those are not counted), or `None` if `peer` already has one open or `source` already holds its share.
    pub fn try_open_from(self: &Arc<Self>, peer: &[u8], source: Option<std::net::IpAddr>) -> Option<StreamSession> {
        self.try_open_within(peer, source, usize::MAX, Instant::now()).ok()
    }

    /// [`Self::try_open_from`], where only the first `open_places` counted streams may be any network's ([`ServingBudget::open_places`]).
    /// Past them a session is for a network (an IPv4 /16, an IPv6 /32) that holds none and had none cut in the last [`STREAM_CUT_WAIT`].
    pub fn try_open_within(
        self: &Arc<Self>,
        peer: &[u8],
        source: Option<std::net::IpAddr>,
        open_places: usize,
        now: Instant,
    ) -> Result<StreamSession, SessionRefusal> {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if open.peers.contains(peer) {
            return Err(SessionRefusal::ShareOpen);
        }
        if let (Some(cap), Some(key)) = (self.per_address, source) {
            if open.per_source.get(&key).copied().unwrap_or(0) >= cap {
                return Err(SessionRefusal::ShareOpen);
            }
        }
        if let Some(key) = source {
            if open.per_source.values().sum::<usize>() >= open_places && !open.is_newcomer(key, now) {
                return Err(SessionRefusal::NetworkWaits);
            }
        }
        open.peers.insert(peer.to_vec());
        if let Some(key) = source {
            *open.per_source.entry(key).or_insert(0) += 1;
        }
        Ok(StreamSession { owner: self.clone(), peer: peer.to_vec(), source, cut: Arc::default() })
    }

    /// Streams open from `source` now (tests).
    pub fn held_by(&self, source: &std::net::IpAddr) -> usize {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).per_source.get(source).copied().unwrap_or(0)
    }

    /// Sessions open now (tests).
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.open.lock().unwrap_or_else(|e| e.into_inner()).peers.len()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// **Story 12.22 (DW-573, V12.3-4): how long one peer's header-read window is.** Chosen by the dev (D-216 §3 leaves it open): a minute is
/// long enough that a flood cannot re-ask back to back for ever, short enough that an honest sync that was refused retries soon.
pub const HEADER_WINDOW: Duration = Duration::from_secs(60);
/// How many block bytes one peer may make this node READ for header streams in one window: four of the per-request
/// `MAX_AGC_SYNC_RESPONSE_BYTES` (an honest sync needs a few requests a round; a 720-header sync of ordinary blocks needs one).
pub const HEADER_WINDOW_BYTES: u64 = 4 * super::MAX_AGC_SYNC_RESPONSE_BYTES;
/// How many peers' windows are kept (I-10): when full, the oldest is dropped.
pub const MAX_HEADER_WINDOWS: usize = 1_024;

#[derive(Clone, Copy, Debug)]
struct HeaderWindow {
    start: Instant,
    spent: u64,
}

/// **Story 12.22: the header-read budget belongs to a PEER over a WINDOW, not to a request.** A header is read out of its whole block, so the
/// read is what costs; before this story every request got a fresh budget, and a requester could re-ask back to back for ever. Now each
/// request draws on the peer's window (`remaining`) and charges what it reads (`charge`); a spent window means "retry later", and the
/// budget returns when the window ends. Time is passed in, so a test can use virtual time. Bounded by [`MAX_HEADER_WINDOWS`] entries,
/// least recently started dropped first. The block streams do not use it (they send what they read, so the requester pays the bytes too).
#[derive(Debug)]
pub struct HeaderWindows {
    windows: Mutex<HashMap<Vec<u8>, HeaderWindow>>,
    length: Duration,
    budget: u64,
}

impl Default for HeaderWindows {
    fn default() -> Self {
        Self::with_limits(HEADER_WINDOW, HEADER_WINDOW_BYTES)
    }
}

impl HeaderWindows {
    pub fn with_limits(length: Duration, budget: u64) -> Self {
        Self { windows: Mutex::new(HashMap::new()), length, budget }
    }

    /// What `peer` may still make this node read at `now`.
    pub fn remaining(&self, peer: &[u8], now: Instant) -> u64 {
        let w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        match w.get(peer) {
            Some(e) if now.saturating_duration_since(e.start) < self.length => self.budget.saturating_sub(e.spent),
            _ => self.budget,
        }
    }

    /// Records `bytes` read for `peer` at `now`, opening a new window if the old one ended.
    pub fn charge(&self, peer: &[u8], bytes: u64, now: Instant) {
        let mut w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if !w.contains_key(peer) && w.len() >= MAX_HEADER_WINDOWS {
            if let Some(oldest) = w.iter().min_by_key(|(_, v)| v.start).map(|(k, _)| k.clone()) {
                w.remove(&oldest);
            }
        }
        let e = w.entry(peer.to_vec()).or_insert(HeaderWindow { start: now, spent: 0 });
        if now.saturating_duration_since(e.start) >= self.length {
            *e = HeaderWindow { start: now, spent: 0 };
        }
        e.spent = e.spent.saturating_add(bytes);
    }

    /// Peers with a window (tests).
    pub fn len(&self) -> usize {
        self.windows.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// **Story 16.16 (DW-519, Astra F03): how long one peer's fetch window is.** The fetch path (`fetch_agc_payments`, method 6) answers a tiny request
/// out of a whole-block read, so the READ is what costs (an I-10 amplification: the cost was the peer's choice, not real use). Like the header
/// window (Story 12.22), a minute: long enough that a peer cannot re-ask back to back for ever, short enough that an honest receiver refused once
/// retries soon. Serving policy, never consensus: no wire format, no method number and no verdict that scores a peer is involved.
pub const FETCH_WINDOW: Duration = Duration::from_secs(60);
/// How many block bytes one peer may make this node READ for fetches in one window: the same four per-request sync budgets as a header window.
/// ⛔ By RELATION, asserted in `story_16_16.rs` (`story_16_16_the_fetch_budget_is_chosen_by_relation_...`, outside this file because naming the relay's constants here trips Story 2.6c's live-path guard): at least one block at the ceiling (`BLOCK_CEILING_BYTES`), so one honest miss of the largest legal block
/// always fits, and a small multiple of what one sync request costs the node, so a peer's CPU on this path stays of the order of its sync's.
pub const FETCH_WINDOW_BYTES: u64 = 4 * super::MAX_AGC_SYNC_RESPONSE_BYTES;
/// How many fetch requests (hits and misses) one peer may make in one window. ⛔ By RELATION, asserted in `story_16_16.rs`: at least twice `MAX_RELAY_FETCH_ROUNDS`
/// rounds for each of `BLOCK_QUEUE_CAP` announced blocks, so an honest relay (two rounds an announced block, the second usually a cache hit) never meets it.
pub const FETCH_WINDOW_REQUESTS: u64 = 64;
/// What a cache HIT charges the peer's byte budget: a small fixed unit for the id lookups and the answer's encoding, so a peer cannot ask for ever
/// for free. A miss charges the block's whole read length instead.
pub const FETCH_HIT_UNIT_BYTES: u64 = 1024;
/// How many peers' fetch windows are kept (I-10): when full, the oldest is dropped.
pub const MAX_FETCH_WINDOWS: usize = 1_024;

#[derive(Clone, Copy, Debug)]
struct FetchWindow {
    start: Instant,
    bytes: u64,
    requests: u64,
}

/// What a peer may still draw on in its fetch window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchLeft {
    pub bytes: u64,
    pub requests: u64,
}

impl FetchLeft {
    /// A window with no bytes or no requests left: the next request is "retry later".
    pub fn is_spent(&self) -> bool {
        self.bytes == 0 || self.requests == 0
    }
}

/// **Story 16.16: the fetch path's work and byte budget belongs to a PEER over a WINDOW** (the shape of [`HeaderWindows`], with a request count beside
/// the bytes). A request is checked with [`FetchWindows::remaining`] BEFORE any block is read, and charges what it cost with
/// [`FetchWindows::charge`] (a miss: the block's read length; a hit: [`FETCH_HIT_UNIT_BYTES`]); a spent window means "retry later" and the budget
/// returns when the window ends. A request that starts with some budget left may overdraw it (the cost is known only after the
/// read), and the check and the charge are not atomic, so requests of one peer in flight together each pass the check: a peer's reads in a window are
/// bounded by its budget plus ONE BLOCK PER IN-FLIGHT REQUEST, not by one block. Time is passed in, so a test can use virtual time. Bounded by
/// [`MAX_FETCH_WINDOWS`] entries, least recently started dropped first. ⛔ The one definition site of a fetch window: nothing else re-implements one.
#[derive(Debug)]
pub struct FetchWindows {
    windows: Mutex<HashMap<Vec<u8>, FetchWindow>>,
    length: Duration,
    byte_budget: u64,
    request_budget: u64,
}

impl Default for FetchWindows {
    fn default() -> Self {
        Self::with_limits(FETCH_WINDOW, FETCH_WINDOW_BYTES, FETCH_WINDOW_REQUESTS)
    }
}

impl FetchWindows {
    pub fn with_limits(length: Duration, byte_budget: u64, request_budget: u64) -> Self {
        Self { windows: Mutex::new(HashMap::new()), length, byte_budget, request_budget }
    }

    /// What `peer` may still draw at `now`.
    pub fn remaining(&self, peer: &[u8], now: Instant) -> FetchLeft {
        let w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        match w.get(peer) {
            Some(e) if now.saturating_duration_since(e.start) < self.length => FetchLeft {
                bytes: self.byte_budget.saturating_sub(e.bytes),
                requests: self.request_budget.saturating_sub(e.requests),
            },
            _ => FetchLeft { bytes: self.byte_budget, requests: self.request_budget },
        }
    }

    /// Records one request that cost `bytes` for `peer` at `now`, opening a new window if the old one ended.
    pub fn charge(&self, peer: &[u8], bytes: u64, now: Instant) {
        let mut w = self.windows.lock().unwrap_or_else(|e| e.into_inner());
        if !w.contains_key(peer) && w.len() >= MAX_FETCH_WINDOWS {
            if let Some(oldest) = w.iter().min_by_key(|(k, v)| (v.start, (*k).clone())).map(|(k, _)| k.clone()) {
                w.remove(&oldest);
            }
        }
        let e = w.entry(peer.to_vec()).or_insert(FetchWindow { start: now, bytes: 0, requests: 0 });
        if now.saturating_duration_since(e.start) >= self.length {
            *e = FetchWindow { start: now, bytes: 0, requests: 0 };
        }
        e.bytes = e.bytes.saturating_add(bytes);
        e.requests = e.requests.saturating_add(1);
    }

    /// The byte budget of one window (tests).
    pub fn byte_budget(&self) -> u64 {
        self.byte_budget
    }

    /// Peers with a window (tests).
    pub fn len(&self) -> usize {
        self.windows.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// What a push was refused for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PushRefusalKind {
    /// The block was judged bad (malformed, over the byte cap, or refused by the engine): the sender's fault.
    Refused,
    /// **Story 12.4:** the header's proof of work failed: the one refusal 12.4 bans for (a timestamp or any other refusal is not).
    BadProofOfWork,
    /// The header carries a RandomX seed the node would not build a VM for now: **retry later, not a verdict** (an honest seed rotation).
    SeedNotAdmitted,
}

/// What one peer has been refused, since the node started.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PushRefusalRecord {
    pub refused: u64,
    /// Story 12.4: of the refusals, how many were a failed proof of work (counted here and NOT in `refused`).
    pub bad_proof_of_work: u64,
    pub seed_not_admitted: u64,
    pub last: Instant,
}

/// The ledger of refused pushes, per sender. Written by the push handler, read by whatever acts on it (Story 12.4).
#[derive(Debug, Default)]
pub struct PushRefusals {
    records: Mutex<HashMap<Vec<u8>, PushRefusalRecord>>,
}

impl PushRefusals {
    pub fn record(&self, peer: &[u8], kind: PushRefusalKind) {
        let mut r = self.records.lock().unwrap_or_else(|e| e.into_inner());
        if !r.contains_key(peer) && r.len() >= MAX_REFUSAL_RECORDS {
            if let Some(stale) = r.iter().min_by_key(|(_, v)| v.last).map(|(k, _)| k.clone()) {
                r.remove(&stale);
            }
        }
        let e = r.entry(peer.to_vec()).or_insert(PushRefusalRecord { refused: 0, bad_proof_of_work: 0, seed_not_admitted: 0, last: Instant::now() });
        match kind {
            PushRefusalKind::Refused => e.refused += 1,
            PushRefusalKind::BadProofOfWork => e.bad_proof_of_work += 1,
            PushRefusalKind::SeedNotAdmitted => e.seed_not_admitted += 1,
        }
        e.last = Instant::now();
    }

    /// What `peer` has been refused, or `None` if nothing.
    pub fn of(&self, peer: &[u8]) -> Option<PushRefusalRecord> {
        self.records.lock().unwrap_or_else(|e| e.into_inner()).get(peer).copied()
    }

    /// How many peers have a record.
    pub fn len(&self) -> usize {
        self.records.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// **Story 15.3 (DW-633, I-10): how long the archive's serving window is.** Local policy, `[ESTIMATE]`, never consensus: a minute, the length of
/// the per-peer windows, so a refused honest node that retries soon finds the budget refilled.
pub const SERVING_WINDOW: Duration = Duration::from_secs(60);
/// **The bytes of disk this node will READ for sync streams per [`SERVING_WINDOW`], node-wide, whoever asks and under however many node ids**
/// (1 GiB a minute, about 17 MiB/s: an ordinary disk's sequential read share that leaves the node room to validate; the dev's choice,
/// `[ESTIMATE]`, to be replaced by the figures of the Story 15.3 measurement). It is also the burst: the bucket holds one window.
pub const SERVING_WINDOW_BYTES: u64 = 1 << 30;
/// **How many sync streams (and fetch block reads) may be open at once, node-wide.** A free node id multiplies per-peer stream sessions; this
/// is what bounds how many can read at once, and so the overshoot of a budget that is charged after a read (`[ESTIMATE]`, local policy).
pub const MAX_CONCURRENT_STREAMS: usize = 16;
/// **Story 20.12b (DW-1142): the stream places no stranger may take**, of the [`MAX_CONCURRENT_STREAMS`]. A chosen peer is one this node dialled (and that
/// answered), one in its proven ledger within the per-range limit (both read by the RPC server, `SessionOrigin::priority`) or one the operator
/// pinned; never anything a peer says. A quarter, one address bucket's share ([`MAX_STREAMS_PER_ADDRESS`]): strangers hold at most twelve places (a chosen
/// peer may use any of the sixteen). Of those twelve only the first half is open to every network ([`ServingBudget::open_places`]). Carved out,
/// not added, so the node-wide bound (I-10) is unchanged. `[ESTIMATE]`.
pub const RESERVED_CHOSEN_STREAMS: usize = MAX_CONCURRENT_STREAMS / 4;
// One address's cap is below the places open to every network, or one address could shut its own network out.
const _: () = assert!(MAX_STREAMS_PER_ADDRESS < (MAX_CONCURRENT_STREAMS - RESERVED_CHOSEN_STREAMS) / 2);
/// **Story 20.12b: the serving bytes of a window no stranger may spend**: a quarter, as the places, 256 MiB. For block bodies it is four response
/// budgets, so a chosen peer can make progress with the strangers' share gone; of headers the chosen peers' part is 128 MiB ([`HEADER_SERVING_BYTES`]).
/// A read is charged after it is made, so strangers' reads in flight can overshoot into it by one block each. `[ESTIMATE]`.
pub const RESERVED_CHOSEN_SERVING_BYTES: u64 = SERVING_WINDOW_BYTES / 4;
/// **Story 20.12b: the most of a window that HEADER reads may spend**: half, so header-only requesters always leave the other half for block
/// bodies. The same quarter of it is the chosen peers' ([`RESERVED_CHOSEN_SERVING_BYTES`] pro rata), which leaves strangers 384 MiB of headers
/// from a full bucket (a level, not a rate: they may spend what refills above it), more than one peer's header window. `[ESTIMATE]`.
pub const HEADER_SERVING_BYTES: u64 = SERVING_WINDOW_BYTES / 2;
/// **The work weight of a read that is also DECODED** (the compact stream converts a block to short ids, `fetch_agc_payments` decodes a whole
/// block): the bytes read are charged this many times. ⚠️ A PLACEHOLDER: decoding a block touches each payment's bytes about once more than the read
/// does (a hash of each, and an allocation), so 2 says "twice a plain read"; it was chosen by that argument, not measured. `[ESTIMATE]`.
pub const DECODE_WEIGHT: u64 = 2;
/// How often the refusal log line (`AGC_SERVE_BUDGET_SPENT`) may be written.
pub const SERVING_LOG_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug)]
struct Bucket {
    tokens: u64,
    /// Story 20.12b: what header reads may still spend ([`HEADER_SERVING_BYTES`]).
    header_tokens: u64,
    refilled: Instant,
    streams: usize,
    /// Story 20.12b: of `streams`, those held by strangers.
    stranger_streams: usize,
    refused: u64,
    logged: Option<Instant>,
}

/// **Story 15.3 (DW-633): ONE node-wide serving budget, keyed by nothing an attacker can multiply.** A token bucket in bytes of disk read (a decoded
/// read is charged [`DECODE_WEIGHT`] times its bytes by the caller) with a burst of `capacity` and a refill of `per_window` a `window`, and a node-wide
/// count of open streams. There is no map and no node id here: a party with a thousand ids draws on the same bucket as one with a single id, so it cannot
/// make the archive read more than the budget plus the overshoot (a read is charged AFTER it is made, so each of at most `max_streams` readers may
/// overshoot by the one block it read). Time is passed in, so a test uses virtual time. A spent budget means "retry later" and is never a fault of the requester.
#[derive(Debug)]
pub struct ServingBudget {
    bucket: Mutex<Bucket>,
    capacity: u64,
    per_window: u64,
    window: Duration,
    max_streams: usize,
    /// Story 20.12b: places, bytes and header bytes kept back (see [`Self::with_shares`]). Zero, zero and `u64::MAX` are "no shares".
    reserved_streams: usize,
    reserved_bytes: u64,
    header_capacity: u64,
}

/// **Story 20.12b: what a read is for**, so header reads cannot spend what block bodies need.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServingKind {
    Headers,
    Bodies,
}

/// An open node-wide stream place: frees itself on drop.
#[derive(Debug)]
pub struct ServingStream {
    owner: Arc<ServingBudget>,
    chosen: bool,
}

impl Drop for ServingStream {
    fn drop(&mut self) {
        let mut b = self.owner.bucket.lock().unwrap_or_else(|e| e.into_inner());
        b.streams = b.streams.saturating_sub(1);
        if !self.chosen {
            b.stranger_streams = b.stranger_streams.saturating_sub(1);
        }
    }
}

/// Why a stream was not admitted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServingRefusal {
    /// The bytes of this window are spent.
    Spent,
    /// [`MAX_CONCURRENT_STREAMS`] are open, or, for a stranger, every place open to strangers is taken.
    TooManyStreams,
}

impl Default for ServingBudget {
    fn default() -> Self {
        Self::with_limits(SERVING_WINDOW, SERVING_WINDOW_BYTES, MAX_CONCURRENT_STREAMS).with_shares(
            RESERVED_CHOSEN_STREAMS,
            RESERVED_CHOSEN_SERVING_BYTES,
            HEADER_SERVING_BYTES,
        )
    }
}

impl ServingBudget {
    /// A budget of `per_window` bytes a `window` (also its burst) and at most `max_streams` open streams. `u64::MAX` bytes is "unlimited". It keeps
    /// nothing back for chosen peers and caps no kind: [`Self::with_shares`] does, and `default` is the node's.
    pub fn with_limits(window: Duration, per_window: u64, max_streams: usize) -> Self {
        Self {
            bucket: Mutex::new(Bucket {
                tokens: per_window,
                header_tokens: u64::MAX,
                refilled: Instant::now(),
                streams: 0,
                stranger_streams: 0,
                refused: 0,
                logged: None,
            }),
            capacity: per_window,
            per_window,
            window,
            max_streams,
            reserved_streams: 0,
            reserved_bytes: 0,
            header_capacity: u64::MAX,
        }
    }

    /// **Story 20.12b:** keeps `reserved_streams` places and `reserved_bytes` of the budget for chosen peers, and lets header reads spend at most
    /// `header_bytes` a window (`u64::MAX`: no cap), of which the same fraction is the chosen peers'.
    pub fn with_shares(mut self, reserved_streams: usize, reserved_bytes: u64, header_bytes: u64) -> Self {
        self.reserved_streams = reserved_streams;
        self.reserved_bytes = reserved_bytes;
        self.header_capacity = header_bytes;
        self.bucket.get_mut().unwrap_or_else(|e| e.into_inner()).header_tokens = header_bytes;
        self
    }

    /// The same budget with its clock started at `now` (a test's virtual time).
    pub fn starting_at(window: Duration, per_window: u64, max_streams: usize, now: Instant) -> Self {
        let s = Self::with_limits(window, per_window, max_streams);
        s.bucket.lock().unwrap_or_else(|e| e.into_inner()).refilled = now;
        s
    }

    fn refill(&self, b: &mut Bucket, now: Instant) {
        if self.per_window == u64::MAX {
            b.tokens = u64::MAX;
            b.header_tokens = self.header_capacity;
            b.refilled = now;
            return;
        }
        let elapsed = now.saturating_duration_since(b.refilled).as_nanos();
        let window = self.window.as_nanos().max(1);
        let add = (u128::from(self.per_window) * elapsed / window).min(u128::from(u64::MAX)) as u64;
        if add > 0 {
            b.tokens = b.tokens.saturating_add(add).min(self.capacity);
            if self.header_capacity != u64::MAX {
                let headers = (u128::from(self.header_capacity) * elapsed / window).min(u128::from(u64::MAX)) as u64;
                b.header_tokens = b.header_tokens.saturating_add(headers).min(self.header_capacity);
            }
            b.refilled = now;
        }
    }

    /// What a reader of `kind`, chosen or not, may still spend of a refilled bucket.
    fn left(&self, b: &Bucket, kind: ServingKind, chosen: bool) -> u64 {
        let kept = if chosen { 0 } else { self.reserved_bytes };
        let all = b.tokens.saturating_sub(kept);
        if kind == ServingKind::Bodies || self.header_capacity == u64::MAX {
            return all;
        }
        // the chosen peers' fraction of the header cap is the same as of the whole budget
        let kept_headers = (u128::from(kept) * u128::from(self.header_capacity) / u128::from(self.capacity.max(1))) as u64;
        all.min(b.header_tokens.saturating_sub(kept_headers))
    }

    /// **Story 20.12b:** the bytes a reader of `kind` may still make this node read at `now`.
    pub fn remaining_for(&self, kind: ServingKind, chosen: bool, now: Instant) -> u64 {
        let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
        self.refill(&mut b, now);
        self.left(&b, kind, chosen)
    }

    /// The bytes that may still be read at `now`.
    pub fn remaining(&self, now: Instant) -> u64 {
        let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
        self.refill(&mut b, now);
        b.tokens
    }

    /// Records `cost` bytes read at `now` for a block body (what was actually done); the bucket floors at zero.
    pub fn charge(&self, cost: u64, now: Instant) {
        self.charge_for(ServingKind::Bodies, cost, now);
    }

    /// Story 20.12b: [`Self::charge`] for either kind; a header read also spends the header cap.
    pub fn charge_for(&self, kind: ServingKind, cost: u64, now: Instant) {
        let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
        self.refill(&mut b, now);
        if self.per_window != u64::MAX {
            b.tokens = b.tokens.saturating_sub(cost);
        }
        if kind == ServingKind::Headers && self.header_capacity != u64::MAX {
            b.header_tokens = b.header_tokens.saturating_sub(cost);
        }
    }

    /// Takes `cost` if the bucket holds that much (all or nothing); for a caller that can price a read before it is made.
    pub fn try_reserve(&self, cost: u64, now: Instant) -> bool {
        let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
        self.refill(&mut b, now);
        if b.tokens < cost {
            return false;
        }
        if self.per_window != u64::MAX {
            b.tokens -= cost;
        }
        true
    }

    /// A node-wide stream place, or the reason there is none. A refusal costs the budget nothing but is counted for the log line.
    pub fn try_open_stream(self: &Arc<Self>, now: Instant) -> Result<ServingStream, ServingRefusal> {
        self.try_open_stream_for(ServingKind::Bodies, false, now)
    }

    /// **Story 20.12b:** [`Self::try_open_stream`] for a reader of `kind`; a `chosen` peer may use the places and bytes kept back.
    pub fn try_open_stream_for(self: &Arc<Self>, kind: ServingKind, chosen: bool, now: Instant) -> Result<ServingStream, ServingRefusal> {
        let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
        self.refill(&mut b, now);
        if self.left(&b, kind, chosen) == 0 {
            b.refused += 1;
            return Err(ServingRefusal::Spent);
        }
        let strangers_full = !chosen && b.stranger_streams >= self.max_streams.saturating_sub(self.reserved_streams);
        if b.streams >= self.max_streams || strangers_full {
            b.refused += 1;
            return Err(ServingRefusal::TooManyStreams);
        }
        b.streams += 1;
        if !chosen {
            b.stranger_streams += 1;
        }
        Ok(ServingStream { owner: self.clone(), chosen })
    }

    /// **How many of the strangers' places any network may take**: half of them, 6 of 12. The other half goes one to a network that holds none
    /// ([`StreamSessions::try_open_within`]), so one network never holds more than six places and a newcomer of another network finds one while fewer
    /// than seven networks read. More than one address's cap, so one address leaves room for the rest of its network (a mobile operator's customers);
    /// two addresses can fill the six. The price: with six places in use, a network that holds one is told to retry later. A budget that keeps nothing
    /// for chosen peers splits nothing.
    pub fn open_places(&self) -> usize {
        if self.reserved_streams == 0 {
            usize::MAX
        } else {
            self.max_streams.saturating_sub(self.reserved_streams) / 2
        }
    }

    /// Counts a refusal made inside a stream (the bucket emptied mid-stream) for the log line.
    pub fn note_refusal(&self) {
        self.bucket.lock().unwrap_or_else(|e| e.into_inner()).refused += 1;
    }

    /// The node-wide stream cap.
    pub fn max_streams(&self) -> usize {
        self.max_streams
    }

    /// Streams open now, node-wide (tests).
    pub fn streams_open(&self) -> usize {
        self.bucket.lock().unwrap_or_else(|e| e.into_inner()).streams
    }

    /// `Some((refusals so far, bytes left, streams open))` at most once a [`SERVING_LOG_EVERY`], when there has been a refusal: the caller writes the
    /// `AGC_SERVE_BUDGET_SPENT` line. Rate-limited so a flood cannot fill a log.
    pub fn log_due(&self, now: Instant) -> Option<(u64, u64, usize)> {
        let mut b = self.bucket.lock().unwrap_or_else(|e| e.into_inner());
        if b.refused == 0 || b.logged.is_some_and(|l| now.saturating_duration_since(l) < SERVING_LOG_EVERY) {
            return None;
        }
        b.logged = Some(now);
        Some((b.refused, b.tokens, b.streams))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn push_slots_one_peer_cannot_hold_every_slot_and_a_slot_frees_on_drop() {
        let slots = Arc::new(PushSlots::default());
        let a = slots.try_acquire(b"a").expect("a's slot");
        assert!(slots.try_acquire(b"a").is_none(), "a holds its share");
        let b = slots.try_acquire(b"b").expect("b is not starved by a");
        assert!(slots.try_acquire(b"c").is_none(), "the node-wide ceiling");
        assert_eq!(slots.held(), MAX_CONCURRENT_PUSH_CALLS);
        drop(a);
        let _c = slots.try_acquire(b"c").expect("a's slot is free again");
        drop(b);
        assert_eq!(slots.held(), 1);
        let _a2 = slots.try_acquire(b"a").expect("a may push again");
    }

    /// Story 20.12a: a share of the slots is for chosen peers; strangers keep the general ones they had, and the per-peer cap spans both.
    #[test]
    fn story_20_12a_a_reserved_slot_is_taken_only_by_a_chosen_peer_and_the_per_peer_cap_spans_both_kinds() {
        let slots = Arc::new(PushSlots::default());
        let a = slots.try_acquire(b"a").expect("a stranger");
        let _b = slots.try_acquire(b"b").expect("and another: the general share is what it was");
        assert!(slots.try_acquire(b"c").is_none(), "a third stranger takes no reserved slot");
        let d = slots.try_acquire_for(b"d", true).expect("a chosen peer is served with the general slots full");
        assert!(slots.try_acquire_for(b"e", true).is_none(), "the node-wide bound: general plus reserved");
        assert_eq!(slots.held(), MAX_CONCURRENT_PUSH_CALLS + MAX_DIALLED_PUSH_CALLS);
        drop(a);
        assert!(slots.try_acquire_for(b"d", true).is_none(), "one peer holds one slot, though a general one is free");
        let _e = slots.try_acquire_for(b"e", true).expect("a chosen peer takes a general slot when the reserved one is held");
        drop(d);
        let _f = slots.try_acquire_for(b"f", true).expect("the reserved slot freed on drop");
        // DW-2404: the relay slots keep a share too. A stranger fills the general ones and takes none of the kept ones.
        let relay = Arc::new(RelaySlots::for_relay());
        let held: Vec<_> = (0..MAX_CONCURRENT_RELAY_CALLS as u8).map(|i| relay.try_acquire(&[i]).expect("under the ceiling")).collect();
        assert!(relay.try_acquire(b"x").is_none(), "a stranger takes no reserved slot");
        let kept: Vec<_> = (0..MAX_DIALLED_RELAY_CALLS as u8)
            .map(|i| relay.try_acquire_for(&[100 + i], true).expect("a kept slot"))
            .collect();
        assert!(relay.try_acquire_for(b"x", true).is_none(), "the node-wide bound: general plus reserved");
        assert_eq!(relay.held(), MAX_CONCURRENT_RELAY_CALLS + MAX_DIALLED_RELAY_CALLS);
        drop((held, kept));
        assert_eq!(relay.held(), 0);
    }

    /// Story 20.12a: the per-range window counts, refunds, ends with simulated time and stays bounded.
    #[test]
    fn story_20_12a_a_range_is_limited_in_its_window_refunded_and_bounded() {
        let range = |a: u8, b: u8| PoolAddressGroup::Ip(std::net::IpAddr::from([a, b, 0, 0]));
        let t0 = Instant::now();
        let w = FreePushes::with_limits(Duration::from_secs(60), 3);
        let first = w.try_charge(range(203, 0), t0).expect("1");
        let _2 = w.try_charge(range(203, 0), t0).expect("2");
        let _3 = w.try_charge(range(203, 0), t0 + Duration::from_secs(30)).expect("3");
        assert!(w.try_charge(range(203, 0), t0 + Duration::from_secs(59)).is_none(), "the budget is never exceeded");
        assert!(w.try_charge(range(198, 51), t0).is_some(), "another range is untouched");
        w.refund(first);
        let late = w.try_charge(range(203, 0), t0 + Duration::from_secs(59)).expect("a refund gives one place back");
        let _next = w.try_charge(range(203, 0), t0 + Duration::from_secs(60)).expect("a new window");
        let _b = w.try_charge(range(203, 0), t0 + Duration::from_secs(60)).expect("b");
        let _c = w.try_charge(range(203, 0), t0 + Duration::from_secs(60)).expect("c");
        w.refund(late);
        assert!(w.try_charge(range(203, 0), t0 + Duration::from_secs(61)).is_none(), "an old window's charge gives the new one nothing");
        for i in 0..(MAX_FREE_PUSH_RANGES as u32 + 5) {
            let [_, _, a, b] = i.to_be_bytes();
            let _ = w.try_charge(range(a, b), t0 + Duration::from_secs(62));
        }
        assert!(w.len() <= MAX_FREE_PUSH_RANGES);
    }

    #[test]
    fn relay_slots_one_peer_cannot_hold_them_all_and_exhaustion_is_refused_not_queued() {
        let slots = Arc::new(RelaySlots::for_relay());
        let a1 = slots.try_acquire(b"a").expect("a's first");
        let a2 = slots.try_acquire(b"a").expect("a's second");
        assert!(slots.try_acquire(b"a").is_none(), "a holds its share of {MAX_RELAY_CALLS_PER_PEER}");
        // other peers' relays are admitted while a holds its share
        let b = slots.try_acquire(b"b").expect("b is admitted");
        let c = slots.try_acquire(b"c").expect("c is admitted");
        assert_eq!(slots.held(), MAX_CONCURRENT_RELAY_CALLS);
        // the node-wide ceiling: exhaustion is refused for everyone, a new peer included
        assert!(slots.try_acquire(b"d").is_none(), "the node-wide ceiling");
        drop((a1, a2));
        let _d = slots.try_acquire(b"d").expect("a's slots are free again");
        let _a = slots.try_acquire(b"a").expect("and a may relay again");
        drop((b, c));
        assert_eq!(slots.held(), 2);
    }

    #[test]
    fn stream_sessions_a_peer_holds_one_and_it_frees_on_drop() {
        let sessions = Arc::new(StreamSessions::default());
        let a = sessions.try_open(b"a").expect("a's session");
        assert!(sessions.try_open(b"a").is_none(), "a second stream from a is refused");
        let _b = sessions.try_open(b"b").expect("b is not refused because of a");
        assert_eq!(sessions.len(), 2);
        drop(a);
        let _a2 = sessions.try_open(b"a").expect("a may open again");
    }

    /// Story 18.8 (DW-947): the per-source cap counts sessions of one bucket whatever their node ids, frees on drop, and leaves other buckets and uncapped sources alone.
    #[test]
    fn stream_sessions_are_capped_per_source_bucket_and_free_on_drop() {
        let sessions = Arc::new(StreamSessions::with_per_address(2));
        let (a, b): (std::net::IpAddr, std::net::IpAddr) = ("203.0.113.1".parse().unwrap(), "198.51.100.1".parse().unwrap());
        let s1 = sessions.try_open_from(b"x1", Some(a)).expect("first");
        let _s2 = sessions.try_open_from(b"x2", Some(a)).expect("second");
        assert!(sessions.try_open_from(b"x3", Some(a)).is_none(), "a third id from the same bucket is refused");
        assert!(sessions.try_open_from(b"y1", Some(b)).is_some(), "another bucket is untouched");
        assert!(sessions.try_open_from(b"z1", None).is_some(), "an uncounted source (loopback, exempt, priority) is not capped");
        assert_eq!(sessions.held_by(&a), 2);
        drop(s1);
        assert_eq!(sessions.held_by(&a), 1);
        assert!(sessions.try_open_from(b"x3", Some(a)).is_some(), "freed on drop");
    }

    /// A range is refused only while the strangers' tokens are scarce, what costs nothing comes back, and a sender with a history is not held.
    #[test]
    fn dw_1073_stranger_proofs_are_limited_together_and_by_range_and_refunded() {
        let p = StrangerProofs::default();
        let t0 = Instant::now();
        let range = |n: u8| Some(PoolAddressGroup::Ip(std::net::IpAddr::from([203, n, 0, 0])));
        let spend = |n: u8, now| p.try_charge(&[n], range(n), now).map(|c| p.settle(&[n], c, ProofOutcome::Failed)).is_some();
        for _ in 0..1_000 {
            let c = p.try_charge(b"honest", range(1), t0).expect("a payment that is refused unchecked costs nothing");
            p.settle(b"honest", c, ProofOutcome::NotChecked);
        }
        let one_range = (0..1_000).filter(|_| spend(1, t0)).count() as u64;
        assert_eq!(one_range, STRANGER_PROOF_BURST / 2 + 1, "one range, past its share, stops once tokens are scarce");
        assert!(spend(2, t0), "another range still has some");
        assert!(p.try_charge(b"x", None, t0).is_some(), "a source with no range is held to the tokens only");
        let rest = (0..200u8).filter(|n| spend(10 + n, t0)).count() as u64;
        assert_eq!(one_range + 2 + rest, STRANGER_PROOF_BURST, "all strangers together: the burst and no more");
        assert_eq!((p.log_due(t0).is_some(), p.log_due(t0)), (true, None), "the operator's line is written once a minute");
        // time brings the tokens back, and with them the first range
        let later = t0 + Duration::from_secs(1);
        assert_eq!((0..200u8).filter(|n| spend(10 + n, later)).count() as u64, STRANGER_PROOFS_PER_SEC);
        assert!(spend(1, t0 + Duration::from_secs(10)), "tokens are not scarce: its range is not refused");

        // a conflict that is checked and held spends the token, and does not count against its range
        let p = StrangerProofs::default();
        let mut held = 0;
        while let Some(c) = p.try_charge(b"relayer", range(1), t0) {
            p.settle(b"relayer", c, ProofOutcome::Kept);
            held += 1;
        }
        assert_eq!(held, STRANGER_PROOF_BURST, "all the tokens, past the range's own share");

        // a history is earned by admitted payments and lost by one proof that fails
        let p = StrangerProofs::default();
        for _ in 0..GRADUATION_VALID {
            let c = p.try_charge(b"h", range(1), t0).expect("tokens");
            p.settle(b"h", c, ProofOutcome::Admitted);
        }
        while p.try_charge(b"x", None, t0).is_some() {}
        let c = p.try_charge(b"h", range(1), t0).expect("a sender with a history");
        p.settle(b"h", c, ProofOutcome::Kept);
        let c = p.try_charge(b"h", range(1), t0).expect("a conflict that is held does not cost it its history");
        p.settle(b"h", c, ProofOutcome::Failed);
        assert!(p.try_charge(b"h", range(1), t0).is_none(), "and without one");
    }

    /// Past the open places a session is only for a network that holds none, and a network whose stream was cut waits for one of those.
    #[test]
    fn dw_1497_the_last_places_go_to_networks_that_hold_none_and_had_none_cut() {
        let sessions = Arc::new(StreamSessions::for_service());
        let ip = |s: &str| Some(s.parse::<std::net::IpAddr>().unwrap());
        let now = Instant::now();
        let open = |peer: &[u8], from, at| sessions.try_open_within(peer, from, 2, at).ok();
        let a = open(b"a", ip("203.0.1.1"), now).expect("an open place");
        let b = open(b"b", ip("203.0.2.1"), now).expect("an open place, the same network");
        let refusal = |peer: &[u8], from| sessions.try_open_within(peer, from, 2, now).err();
        assert_eq!(refusal(b"c", ip("203.0.3.1")), Some(SessionRefusal::NetworkWaits), "its network holds two");
        assert_eq!(refusal(b"a", ip("203.0.3.1")), Some(SessionRefusal::ShareOpen), "a peer has one stream");
        let d = open(b"d", ip("198.51.100.1"), now).expect("a network that holds none");
        assert!(open(b"e", ip("198.51.7.1"), now).is_none(), "one kept place a network");
        let _v6 = open(b"f", ip("2001:db8:1::"), now).expect("an IPv6 /32 is a network");
        assert!(open(b"g", ip("2001:db8:2::"), now).is_none());
        assert!(open(b"h", None, now).is_some(), "a source that is not counted (loopback, exempt) is not held to it");

        // a requester that leaves is not cut; one this node cuts waits for the kept places, not for the open ones
        drop(d);
        let d = open(b"d", ip("198.51.100.1"), now).expect("it left of itself");
        StreamPace::new(1).of(&d).note_cut();
        drop(d);
        let after = Instant::now();
        assert!(open(b"d", ip("198.51.9.9"), after).is_none(), "its network was cut a moment ago");
        assert!(open(b"d", ip("198.51.9.9"), after + STREAM_CUT_WAIT).is_some(), "the wait ends");
        drop((a, b));
        assert!(open(b"d", ip("198.51.9.9"), after).is_some(), "a node that is not busy serves it at once");
    }

    /// The memory of cuts is bounded, the oldest dropped first.
    #[test]
    fn dw_1497_the_memory_of_cuts_is_bounded() {
        let mut open = OpenStreams::default();
        let t0 = Instant::now();
        let network = |i: usize| std::net::IpAddr::from([1 + (i / 256) as u8, (i % 256) as u8, 0, 0]);
        for i in 0..=MAX_CUT_NETWORKS {
            open.note_cut(network(i), t0 + Duration::from_millis(i as u64));
        }
        assert_eq!(open.cuts.len(), MAX_CUT_NETWORKS);
        assert!(!open.cuts.contains_key(&network(0)) && open.cuts.contains_key(&network(MAX_CUT_NETWORKS)));
    }

    #[test]
    fn header_windows_spend_down_expire_and_stay_bounded() {
        let t0 = Instant::now();
        let w = HeaderWindows::with_limits(Duration::from_secs(10), 100);
        assert_eq!(w.remaining(b"a", t0), 100);
        w.charge(b"a", 60, t0);
        assert_eq!(w.remaining(b"a", t0 + Duration::from_secs(5)), 40);
        assert_eq!(w.remaining(b"b", t0), 100, "another peer is untouched");
        w.charge(b"a", 90, t0 + Duration::from_secs(5));
        assert_eq!(w.remaining(b"a", t0 + Duration::from_secs(9)), 0);
        assert_eq!(w.remaining(b"a", t0 + Duration::from_secs(10)), 100, "the budget returns after the window");
        w.charge(b"a", 7, t0 + Duration::from_secs(11));
        assert_eq!(w.remaining(b"a", t0 + Duration::from_secs(12)), 93, "a new window starts at the first charge after the old one");
        for i in 0..(MAX_HEADER_WINDOWS + 5) {
            w.charge(&(i as u32).to_be_bytes(), 1, t0);
        }
        assert!(w.len() <= MAX_HEADER_WINDOWS);
    }

    #[test]
    fn header_windows_evict_the_oldest_window_first() {
        let t0 = Instant::now();
        let w = HeaderWindows::with_limits(Duration::from_secs(3600), 100);
        w.charge(b"old", 90, t0);
        for i in 0..(MAX_HEADER_WINDOWS - 1) {
            w.charge(&(i as u32).to_be_bytes(), 50, t0 + Duration::from_secs(1));
        }
        assert_eq!(w.len(), MAX_HEADER_WINDOWS);
        w.charge(b"new", 1, t0 + Duration::from_secs(2));
        assert_eq!(w.len(), MAX_HEADER_WINDOWS);
        let now = t0 + Duration::from_secs(3);
        assert_eq!(w.remaining(b"old", now), 100, "the oldest window was the one dropped");
        assert_eq!(w.remaining(&0u32.to_be_bytes(), now), 50, "a newer window keeps its spent state");
    }

    #[test]
    fn story_16_16_fetch_windows_spend_down_expire_and_stay_bounded() {
        let t0 = Instant::now();
        let w = FetchWindows::with_limits(Duration::from_secs(10), 100, 3);
        assert_eq!(w.remaining(b"a", t0), FetchLeft { bytes: 100, requests: 3 });
        w.charge(b"a", 60, t0);
        assert_eq!(w.remaining(b"a", t0 + Duration::from_secs(5)), FetchLeft { bytes: 40, requests: 2 });
        assert_eq!(w.remaining(b"b", t0), FetchLeft { bytes: 100, requests: 3 }, "another peer is untouched");
        w.charge(b"a", 90, t0 + Duration::from_secs(5));
        let spent = w.remaining(b"a", t0 + Duration::from_secs(9));
        assert_eq!(spent, FetchLeft { bytes: 0, requests: 1 });
        assert!(spent.is_spent(), "no bytes left is spent, whatever the requests");
        // the request budget alone also spends a window
        w.charge(b"c", 1, t0);
        w.charge(b"c", 1, t0);
        w.charge(b"c", 1, t0);
        assert!(w.remaining(b"c", t0).is_spent(), "no requests left is spent, whatever the bytes");
        assert_eq!(w.remaining(b"a", t0 + Duration::from_secs(10)), FetchLeft { bytes: 100, requests: 3 }, "the budget returns after the window");
        w.charge(b"a", 7, t0 + Duration::from_secs(11));
        assert_eq!(w.remaining(b"a", t0 + Duration::from_secs(12)), FetchLeft { bytes: 93, requests: 2 }, "a new window starts at the first charge after the old one");
        for i in 0..(MAX_FETCH_WINDOWS + 5) {
            w.charge(&(i as u32).to_be_bytes(), 1, t0);
        }
        assert!(w.len() <= MAX_FETCH_WINDOWS);
    }

    #[test]
    fn story_16_16_fetch_windows_evict_the_oldest_window_first() {
        let t0 = Instant::now();
        let w = FetchWindows::with_limits(Duration::from_secs(3600), 100, 100);
        w.charge(b"old", 90, t0);
        for i in 0..(MAX_FETCH_WINDOWS - 1) {
            w.charge(&(i as u32).to_be_bytes(), 50, t0 + Duration::from_secs(1));
        }
        assert_eq!(w.len(), MAX_FETCH_WINDOWS);
        w.charge(b"new", 1, t0 + Duration::from_secs(2));
        assert_eq!(w.len(), MAX_FETCH_WINDOWS);
        let now = t0 + Duration::from_secs(3);
        assert_eq!(w.remaining(b"old", now).bytes, 100, "the oldest window was the one dropped");
        assert_eq!(w.remaining(&0u32.to_be_bytes(), now).bytes, 50, "a newer window keeps its spent state");
    }

    #[test]
    fn push_slots_a_refusal_is_recorded_against_its_sender_and_the_ledger_is_bounded() {
        let l = PushRefusals::default();
        assert!(l.of(b"x").is_none());
        l.record(b"x", PushRefusalKind::Refused);
        l.record(b"x", PushRefusalKind::SeedNotAdmitted);
        l.record(b"x", PushRefusalKind::SeedNotAdmitted);
        let r = l.of(b"x").expect("recorded");
        assert_eq!((r.refused, r.seed_not_admitted), (1, 2));
        assert!(l.of(b"y").is_none(), "another peer is untouched");
        for i in 0..(MAX_REFUSAL_RECORDS + 5) {
            l.record(&(i as u32).to_be_bytes(), PushRefusalKind::Refused);
        }
        assert!(l.len() <= MAX_REFUSAL_RECORDS);
    }

    #[test]
    fn story_15_3_serving_budget_refills_with_time_and_never_carries_past_its_burst() {
        let t0 = Instant::now();
        let b = Arc::new(ServingBudget::starting_at(Duration::from_secs(60), 6_000, 4, t0));
        assert_eq!(b.remaining(t0), 6_000);
        b.charge(6_000, t0);
        assert_eq!(b.remaining(t0), 0);
        assert_eq!(b.remaining(t0 + Duration::from_secs(30)), 3_000, "half a window, half the allowance");
        assert_eq!(b.remaining(t0 + Duration::from_secs(600)), 6_000, "ten windows idle is still one burst");
        b.charge(1_000_000, t0 + Duration::from_secs(600));
        assert_eq!(b.remaining(t0 + Duration::from_secs(600)), 0, "an overshoot floors at zero, it is not a debt");
    }

    #[test]
    fn story_15_3_serving_budget_zero_serves_nothing_and_max_is_unlimited() {
        let t0 = Instant::now();
        let zero = Arc::new(ServingBudget::starting_at(Duration::from_secs(60), 0, 4, t0));
        assert_eq!(zero.try_open_stream(t0).unwrap_err(), ServingRefusal::Spent);
        assert_eq!(zero.remaining(t0 + Duration::from_secs(3_600)), 0);
        let max = Arc::new(ServingBudget::starting_at(Duration::from_secs(60), u64::MAX, 4, t0));
        max.charge(u64::MAX, t0);
        max.charge(u64::MAX, t0);
        assert!(max.try_reserve(u64::MAX, t0));
        assert!(max.try_open_stream(t0).is_ok());
    }

    #[test]
    fn story_15_3_serving_budget_reserve_is_all_or_nothing_and_streams_are_counted_node_wide() {
        let t0 = Instant::now();
        let b = Arc::new(ServingBudget::starting_at(Duration::from_secs(60), 100, 2, t0));
        assert!(!b.try_reserve(101, t0) && b.remaining(t0) == 100, "a reservation that does not fit takes nothing");
        assert!(b.try_reserve(40, t0) && b.remaining(t0) == 60);
        let (s1, s2) = (b.try_open_stream(t0).unwrap(), b.try_open_stream(t0).unwrap());
        assert_eq!(b.try_open_stream(t0).unwrap_err(), ServingRefusal::TooManyStreams);
        drop(s1);
        assert_eq!(b.streams_open(), 1);
        let s3 = b.try_open_stream(t0).expect("a place freed on drop");
        drop((s2, s3));
        assert_eq!(b.streams_open(), 0);
    }

    #[test]
    fn story_15_3_serving_budget_overshoot_is_at_most_streams_times_the_largest_read() {
        // C chargers each check `remaining > 0` before a read of `block` bytes and charge after it: the total read is at most budget + C * block.
        let t0 = Instant::now();
        let (budget, block, c) = (10_000u64, 3_000u64, 4usize);
        let b = Arc::new(ServingBudget::starting_at(Duration::from_secs(60), budget, c, t0));
        let guards: Vec<_> = (0..c).map(|_| b.try_open_stream(t0).unwrap()).collect();
        let mut read = 0u64;
        'outer: loop {
            for _ in &guards {
                if b.remaining(t0) == 0 {
                    break 'outer;
                }
                read += block;
                b.charge(block, t0);
            }
        }
        assert!(read <= budget + c as u64 * block, "read {read}");
        assert!(read >= budget);
    }

    #[test]
    fn story_15_3_serving_budget_survives_a_poisoned_lock_and_logs_at_most_once_a_minute() {
        let t0 = Instant::now();
        let b = Arc::new(ServingBudget::starting_at(Duration::from_secs(60), 10, 1, t0));
        let b2 = b.clone();
        let _ = std::thread::spawn(move || {
            let _g = b2.bucket.lock().unwrap();
            panic!("poison");
        })
        .join();
        assert_eq!(b.remaining(t0), 10);
        let _s = b.try_open_stream(t0).unwrap();
        assert!(b.try_open_stream(t0).is_err());
        assert_eq!(b.log_due(t0).map(|c| c.0), Some(1));
        b.note_refusal();
        assert_eq!(b.log_due(t0 + Duration::from_secs(30)), None, "once a minute");
        assert!(b.log_due(t0 + Duration::from_secs(61)).is_some());
    }

    /// Story 20.12b: the rate floor on its own. A drip is cut once a whole window of waiting shows it under the floor; a THIN link's reader, with the
    /// largest and with small items, is never cut; a reader of tiny items far apart is; a send that did not wait (this node's own disk time is never one) counts for nothing.
    #[test]
    fn story_20_12b_the_rate_floor_cuts_a_drip_and_never_a_thin_reader() {
        const THIN_BYTES_PER_SECOND: u64 = 100_000;
        let thin = |size: u64| Duration::from_micros(size * 1_000_000 / THIN_BYTES_PER_SECOND);
        // runs `sizes` through a channel of `capacity`: once it is full, each send waits for the requester to take the oldest queued item
        let cut_after = |capacity: usize, sizes: &[u64], take: &dyn Fn(u64) -> Duration| {
            let mut pace = StreamPace::new(capacity);
            let mut total = Duration::ZERO;
            for (i, &size) in sizes.iter().enumerate() {
                let waited = if i < capacity { Duration::ZERO } else { take(sizes[i - capacity]) };
                total += waited;
                if !pace.sent(size, waited) {
                    return Some(total);
                }
            }
            None
        };
        let drip = |_| Duration::from_secs(59);
        let cut = cut_after(16, &[1_000; 600], &drip).expect("a drip is cut");
        assert!(cut >= STREAM_RATE_WINDOW && cut <= STREAM_RATE_WINDOW + STREAM_IDLE_LIMIT, "cut after {cut:?}");
        // THIN: 6 MiB frames (63 s each), then small ones queued BEHIND large ones, then small ones alone
        let mut mixed = vec![6 * 1024 * 1024; 20];
        mixed.extend([500; 40]);
        mixed.extend([6 * 1024 * 1024; 5]);
        assert_eq!(cut_after(16, &mixed, &thin), None, "a thin link's reader");
        assert_eq!(cut_after(16, &[500; 2_000], &thin), None, "small items on a thin link");
        assert!(cut_after(16, &[500; 600], &|_| Duration::from_secs(1)).is_some(), "tiny items a second apart are under the floor");
        assert_eq!(cut_after(16, &[6 * 1024 * 1024; 600], &|_| Duration::ZERO), None, "a reader that makes the node wait for nothing");
        // the window slides: a reader that was fast and then drips is cut, its past is not a credit for ever
        let mut pace = StreamPace::new(1);
        for _ in 0..1_000 {
            assert!(pace.sent(1 << 20, Duration::from_millis(1)));
        }
        let cut_in = (0..10).find(|_| !pace.sent(10, Duration::from_secs(59)));
        assert!(cut_in.is_some(), "the earlier bytes left the window");
    }

    /// Story 20.12b: the node's budget keeps places and bytes for chosen peers and caps header reads; strangers cannot spend either.
    #[test]
    fn story_20_12b_the_default_budget_keeps_a_share_for_chosen_peers_and_caps_headers() {
        let t0 = Instant::now();
        let b = Arc::new(ServingBudget::default());
        let open = |kind, chosen| b.try_open_stream_for(kind, chosen, t0);
        let held: Vec<_> = (0..MAX_CONCURRENT_STREAMS - RESERVED_CHOSEN_STREAMS).map(|_| open(ServingKind::Bodies, false).expect("a stranger")).collect();
        assert_eq!(open(ServingKind::Bodies, false).unwrap_err(), ServingRefusal::TooManyStreams);
        let chosen: Vec<_> = (0..RESERVED_CHOSEN_STREAMS).map(|_| open(ServingKind::Bodies, true).expect("a reserved place")).collect();
        assert_eq!(open(ServingKind::Bodies, true).unwrap_err(), ServingRefusal::TooManyStreams, "the node-wide bound is unchanged");
        drop((held, chosen));
        assert_eq!(b.streams_open(), 0);
        // chosen peers holding places do not cost strangers theirs, up to the node-wide bound
        let chosen = open(ServingKind::Bodies, true).unwrap();
        let held: Vec<_> = (0..MAX_CONCURRENT_STREAMS - RESERVED_CHOSEN_STREAMS).map(|_| open(ServingKind::Bodies, false).unwrap()).collect();
        drop((chosen, held));
        // headers: strangers spend their share of the header cap and no more
        let strangers_headers = HEADER_SERVING_BYTES / 4 * 3;
        assert_eq!(b.remaining_for(ServingKind::Headers, false, t0), strangers_headers);
        b.charge_for(ServingKind::Headers, strangers_headers, t0);
        assert_eq!(open(ServingKind::Headers, false).unwrap_err(), ServingRefusal::Spent);
        assert_eq!(b.remaining_for(ServingKind::Headers, true, t0), HEADER_SERVING_BYTES - strangers_headers);
        assert!(open(ServingKind::Bodies, false).is_ok(), "headers cannot spend what bodies need");
        // bodies: strangers stop at the reserve, a chosen peer does not
        b.charge(b.remaining_for(ServingKind::Bodies, false, t0), t0);
        assert_eq!(open(ServingKind::Bodies, false).unwrap_err(), ServingRefusal::Spent);
        assert_eq!(b.remaining_for(ServingKind::Bodies, true, t0), RESERVED_CHOSEN_SERVING_BYTES);
        assert!(open(ServingKind::Bodies, true).is_ok());
        // and both refill with time
        let later = t0 + SERVING_WINDOW * 2;
        assert_eq!(b.remaining_for(ServingKind::Headers, false, later), strangers_headers);
        assert_eq!(b.remaining(later), SERVING_WINDOW_BYTES);
    }
}
