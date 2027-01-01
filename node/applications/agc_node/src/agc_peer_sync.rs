// Copyright 2026. The AggoraCoin Project
//
// Story 2.6h (D-106): **the loop that calls `AgcSynchronizer::sync_with`.** Story 2.6j built the header-first sync of AGC's chain
// between peers (`t/agcsync/1`, registered on every node, served when the slot is filled) and said, in so many words, that nothing
// in the node's state machine calls it: "wiring it into a listening / sync-trigger loop is part of the cutover". This is that
// wiring, and only that. A running ten-node network cannot agree on a tip without it.
//
// ## What it is, and what it deliberately is not
//
// - **A poll, the fallback of the push.** Every `POLL_INTERVAL` the node asks each peer it is connected to for its tip over the EXISTING
//   `t/agcsync/1` protocol, and syncs from any peer whose chain is stronger. Story 9.10 added the PUSH of a newly applied block
//   (`agc_block_relay.rs`, method 8), so a block normally arrives at once; this poll heals a push that was missed.
//   ⭐ **Story 9.10 (DW-262, D-137): the polls are concurrent** (one task per peer, a short deadline for the tip, a sync gate), see `run`.
//   ⛔ **Story 12.15 (D-216, P4; DW-571, DW-568): the gate is kept by VERIFIED WORK** (`agc_sync_gate.rs`): proven peers, then dialed, then
//   inbound strangers; a holder with no verified progress after 15 s loses it and reads `NotHeavier` for the ban period; a sync is bounded by
//   a ceiling of its declared length, never by the movement of our tip. Slowness is never a ban.
// - **I-10 (D-26).** What this costs a node grows with its connection count, which the node's own connectivity limits bound, not
//   with anything a peer can add: one `tip` request per connected peer per poll, one sync at a time (the synchronizer is shared,
//   and a sync is capped in rounds and bytes), each bounded by `TIP_TIMEOUT` or `SYNC_TIMEOUT`. An unauthenticated stranger cannot make it run more
//   often. The connections polled include INBOUND ones, which the node did not choose; a peer that answers slowly now holds only its own
//   task (DW-262 closed here), and a peer with a poll in flight is not polled again.
// - **A fault has a consequence (Story 12.4, DW-257 resolved).** The ban policy is `tari_core::agc_service::ban_policy`: this loop reports
//   the sync verdicts that are classes of it (`ClaimNotMet`, `BadProofOfWork`: bans), and a banned peer is not polled. (Story 12.15 retired
//   the tip-hash "stalled stream" report: a branch sync moves no tip until its end, so it banned honest peers, DW-568.) Every other outcome (`NotHeavier`, a tip that differs, a transport failure, an unnamed
//   `PeerFault`, `OverOurCap`, `TryLater`) is logged and is NEVER a ban: honest nodes can disagree there.
use std::{
    collections::HashSet,
    str::FromStr,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
        Mutex,
    },
    time::Duration,
};

use log::*;
use tari_comms::{
    connection_manager::ConnectionDirection,
    peer_manager::{NodeId, Peer},
    protocol::rpc::RpcPoolClient,
    utils::cidr::AnyIpCidr,
    CommsNode,
};
use tari_core::{
    agc_service::{
        ban_policy::{DEFAULT_BAN_PERIOD, DEFAULT_SHORT_BAN_PERIOD},
        BanPolicy,
        BanTerm,
        FaultClass,
        ProvenLedger,
    },
    base_node::sync::agc_sync::{
        bounded_peer_text,
        AgcSyncError,
        preempted,
        AgcSyncPeer,
        AgcSynchronizer,
        AgcTipClaim,
        CompactSyncPeer,
        ConnectionPieces,
        Neighbours,
        LOOK_DECLARES,
        LOOK_PROOF_WAIT,
        DriverPool,
        OwedClaim,
        PieceReservations,
        PieceRules,
        RpcAgcSyncPeer,
        MAX_STREAMS_PER_ADDRESS,
    },
    chain_storage::chain_model_driver::{ChainModelDriver, DrivenTip},
};
use tari_p2p::peer_seeds::SeedPeer;
use tari_shutdown::ShutdownSignal;
use tari_utilities::ByteArray;
use tokio::time;

use crate::archive_search::{ArchiveSearch, Dialler, Saw};
use crate::agc_sync_gate::{lane_behind, piece_pace, sync_ceiling, Admit, GateTicket, Lease, NothingNew, SyncGate, NOTHING_NEW_LIMIT, PACE_CHECK, PER_BLOCK_BUDGET, ZERO_WORK_LIMIT};

const LOG_TARGET: &str = "agc::peer_sync";

/// How often the node asks its peers for their tip.
pub const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// The longest one peer may take over one poll that only asks for its tip (connect and tip). **DW-262 (D-137):** a dead peer is given up
/// on after this, in its OWN task, so it holds no other peer and no sync.
pub const TIP_TIMEOUT: Duration = Duration::from_secs(10);

/// **Story 12.15: no longer a deadline on a sync.** A sync is bounded by its ceiling (`agc_sync_gate::sync_ceiling`, the declared length times a
/// per-block budget plus slack) and by the 15 s rule, both kept by verified work; a flat 60 s cut an honest long branch off and, by the tip-hash
/// rule, banned it (DW-568). Kept as the floor of every ceiling's order of magnitude and for the operator-facing documentation.
pub const SYNC_TIMEOUT: Duration = Duration::from_secs(60);

/// The deadline of a single request to a peer. The RPC client's default is 120 s plus a 60 s grace: a peer that accepts the request
/// and never answers would hold its poll task for three minutes. A request here is a tip, a height or a bounded stream of headers or
/// blocks, none of which needs more than this on any link the network runs on.
pub const REQUEST_DEADLINE: Duration = Duration::from_secs(20);

/// A poll that reaches a sync and takes longer than this is logged, whatever the sync's outcome, so a slow peer is visible.
const SLOW_POLL: Duration = Duration::from_secs(5);

/// Start the loop. It ends when `shutdown` fires. **Story 12.3 (DW-322):** `forced` is the operator's `force_sync_peers`: when it is not
/// empty the loop polls and syncs ONLY those peers; when it is empty every connected peer is polled, as before.
pub fn spawn(
    driver: Arc<dyn ChainModelDriver>,
    comms: CommsNode,
    shutdown: ShutdownSignal,
    forced: Vec<NodeId>,
    exempt: Vec<AnyIpCidr>,
    network: tari_common::configuration::Network,
) -> tokio::task::JoinHandle<()> {
    let bans = driver.ban_policy();
    tokio::spawn(run(driver, comms, shutdown, Arc::new(forced.into_iter().collect()), exempt.into(), bans, network))
}

/// **Story 18.7 (EA-3): this node's ONE proven ledger**, the same table the sync gate reads (`SyncGate::class_of`) and the peer-RPC server's
/// reserved sessions read (`bootstrap.rs`): a peer that delivered a block this node applied (Story 20.5) may take a reserved session slot,
/// within [`PROVEN_PEERS_PER_ADDRESS_RANGE`]. It is one per process
/// (a node is one process; the ten-node tier runs ten); tests build their own ledger and gate and never touch this one. No second notion
/// of "proven" exists: the RPC server asks this ledger and nothing else.
pub fn node_proven_ledger() -> Arc<ProvenLedger> {
    static LEDGER: std::sync::OnceLock<Arc<ProvenLedger>> = std::sync::OnceLock::new();
    LEDGER.get_or_init(|| Arc::new(ProvenLedger::new())).clone()
}

/// **Story 20.15a: what the anchors task reads of AGC's own tables**: the ONE proven ledger and the ban ledger, as closures over a peer's id bytes.
pub fn anchor_probes(bans: Option<Arc<BanPolicy>>) -> crate::agc_anchors::Probes {
    let ledger = node_proven_ledger();
    crate::agc_anchors::Probes {
        is_proven: Arc::new(move |peer: &[u8]| ledger.contains(peer)),
        is_banned: Arc::new(move |peer: &[u8]| bans.as_ref().is_some_and(|b| b.is_banned(peer))),
    }
}

/// **Story 20.14: this node's ONE `NotHeavier` box**, the one its sync gate holds, so it can be written to disk and read back at a restart.
pub fn node_not_heavier_box() -> Arc<crate::agc_sync_gate::NotHeavierBox> {
    static BOX: std::sync::OnceLock<Arc<crate::agc_sync_gate::NotHeavierBox>> = std::sync::OnceLock::new();
    BOX.get_or_init(|| Arc::new(crate::agc_sync_gate::NotHeavierBox::new())).clone()
}

impl crate::agc_standing::StandingTable for ProvenLedger {
    fn cap(&self) -> usize {
        tari_core::agc_service::PROVEN_SNAPSHOT_ROWS
    }

    fn longest(&self) -> Duration {
        tari_core::agc_service::PROVEN_STANDING_PERIOD
    }

    fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
        ProvenLedger::snapshot(self)
    }

    fn restore(&self, peer: &[u8], remaining: Duration) -> bool {
        ProvenLedger::restore(self, peer, remaining)
    }
}

impl crate::agc_standing::StandingTable for BanPolicy {
    fn cap(&self) -> usize {
        tari_core::agc_service::junk_defence::MAX_BANNED
    }

    fn longest(&self) -> Duration {
        tari_core::agc_service::ban_policy::MAX_BAN_PERIOD
    }

    fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
        BanPolicy::snapshot(self)
    }

    fn restore(&self, peer: &[u8], remaining: Duration) -> bool {
        BanPolicy::restore(self, peer, remaining)
    }
}

/// **Story 20.14: the node's sync gate**: over the ONE proven ledger and the ONE `NotHeavier` box that `agc_standing` keeps across a restart.
/// One gate for the process, whoever asks: the block push reads what the sync under it writes (`CatchUp`), and a second gate would hand it
/// a record that no sync ever fills.
pub fn node_sync_gate() -> Arc<SyncGate> {
    static GATE: std::sync::OnceLock<Arc<SyncGate>> = std::sync::OnceLock::new();
    GATE.get_or_init(|| SyncGate::with_tables(node_proven_ledger(), node_not_heavier_box(), node_range_penalties())).clone()
}

/// **Story 20.19: this node's ONE table of penalties by address range**, the one its sync gate reads, its ban sink writes and `agc_standing` keeps.
pub fn node_range_penalties() -> Arc<crate::agc_range_penalty::RangePenalties> {
    static RANGES: std::sync::OnceLock<Arc<crate::agc_range_penalty::RangePenalties>> = std::sync::OnceLock::new();
    RANGES.get_or_init(|| Arc::new(crate::agc_range_penalty::RangePenalties::new())).clone()
}

/// **Story 20.14: the three tables a restart keeps** (`agc_standing`): this node's proven ledger, its ban ledger and its `NotHeavier` box.
pub fn node_standing_tables(bans: Option<Arc<BanPolicy>>) -> crate::agc_standing::Tables {
    let bans: Arc<dyn crate::agc_standing::StandingTable> = match bans {
        Some(b) => b,
        None => Arc::new(crate::agc_standing::NullTable(tari_core::agc_service::junk_defence::MAX_BANNED)),
    };
    crate::agc_standing::Tables { proven: node_proven_ledger(), bans, boxed: node_not_heavier_box(), ranges: node_range_penalties() }
}

/// **Story 20.5: the most proven identities of one address range (an IPv4 /16 or IPv6 /32) that may HOLD the exemptions from the address limits
/// at once.** The peer-RPC server keeps it, over its live sessions (`bootstrap.rs`, `with_maximum_proven_peers_per_address_range`). The number
/// is one source address's share of the sync streams ([`MAX_STREAMS_PER_ADDRESS`]): an exempt identity holds at most one sync stream, so the
/// proven identities of a range hold at most one more address's share of the streams. ⚠️ It is not one address's share of the SESSIONS: each
/// may still open the per-peer maximum. Node policy.
pub const PROVEN_PEERS_PER_ADDRESS_RANGE: usize = MAX_STREAMS_PER_ADDRESS;

/// **Story 18.7 (S5): one RPC session per peer, reused by every poll** (it was one opened and closed every `POLL_INTERVAL`, a session-slot
/// churn on the peer's pool). A cached client is used only while it is still connected; a failed poll drops it so the next opens afresh.
type SyncClients = Arc<Mutex<std::collections::HashMap<NodeId, tari_core::base_node::sync::agc_sync::AgcSyncClient>>>;

// Which other peers a long catch-up is compared with, and what follows from what they prove (`agc_sync::Neighbours`).
//
// Only peers the poll already asks for their tip, over the session it already keeps: nothing is dialled for this. The peers this node chose
// (pinned, named or dialled) come first, because a stranger can make itself many; then one inbound peer for each address range, as the sync
// gate shares its turns.

// The synchronizer cannot name the ceiling's rate, so the two are held together here.
const _: () = assert!(LOOK_DECLARES * PER_BLOCK_BUDGET.as_secs() >= LOOK_PROOF_WAIT.as_secs());

/// A peer of this poll round, as far as the choice of whom to ask needs it.
pub(crate) struct Connected {
    pub peer: NodeId,
    /// This node dialled it, or the operator named it.
    pub chosen: bool,
    /// The address range of an inbound stranger; `None` when it has none or is exempt.
    pub range: Option<tari_comms::connection_manager::PoolAddressGroup>,
}

/// The chosen peers, then the first stranger of each range. A stranger with no range (loopback, an exempt address) stands for itself.
pub(crate) fn in_order(connected: Vec<Connected>) -> Vec<NodeId> {
    let (chosen, strangers): (Vec<_>, Vec<_>) = connected.into_iter().partition(|c| c.chosen);
    let mut ranges = HashSet::new();
    let strangers = strangers.into_iter().filter(|c| c.range.is_none_or(|r| ranges.insert(r)));
    chosen.iter().map(|c| c.peer.clone()).chain(strangers.map(|c| c.peer)).collect()
}

/// A cached session, as far as a look needs it. A test puts a peer of its own here.
pub(crate) trait Session: Clone + Send + 'static {
    fn is_open(&self) -> bool;
    fn as_peer(&self, peer: &NodeId) -> Arc<dyn AgcSyncPeer>;
}

impl Session for tari_core::base_node::sync::agc_sync::AgcSyncClient {
    fn is_open(&self) -> bool {
        self.is_connected()
    }

    fn as_peer(&self, peer: &NodeId) -> Arc<dyn AgcSyncPeer> {
        Arc::new(RpcAgcSyncPeer::for_node(self.clone(), peer))
    }
}

pub(crate) struct NodeNeighbours<C> {
    clients: Arc<Mutex<std::collections::HashMap<NodeId, C>>>,
    gate: Arc<SyncGate>,
    bans: Option<Arc<BanPolicy>>,
    order: Mutex<Vec<NodeId>>,
}

impl<C: Session> NodeNeighbours<C> {
    pub fn new(clients: Arc<Mutex<std::collections::HashMap<NodeId, C>>>, gate: Arc<SyncGate>, bans: Option<Arc<BanPolicy>>) -> Self {
        Self { clients, gate, bans, order: Mutex::new(Vec::new()) }
    }

    /// The peers of this poll round. The caller leaves out the ones it does not follow.
    pub fn now_connected(&self, connected: Vec<Connected>) {
        *self.order.lock().unwrap_or_else(|e| e.into_inner()) = in_order(connected);
    }
}

impl<C: Session> Neighbours for NodeNeighbours<C> {
    fn others(&self, but: Option<&[u8]>) -> Vec<Arc<dyn AgcSyncPeer>> {
        let now = time::Instant::now();
        let order = self.order.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let clients = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        order
            .iter()
            .filter(|peer| Some(peer.as_bytes()) != but)
            // Being asked is no turn, so a peer that is only set aside is asked: it may be the one honest peer there is.
            .filter(|peer| {
                !self.gate.shared().boxed.is_boxed_for_conduct(peer.as_bytes(), now) &&
                    !self.bans.as_ref().is_some_and(|b| b.is_banned(peer.as_bytes()))
            })
            .filter_map(|peer| Some(clients.get(peer).filter(|c| c.is_open())?.as_peer(peer)))
            .collect()
    }

    fn proved_heavier(&self, peer: &[u8]) {
        self.gate.shared().boxed.release(peer);
        if let Ok(peer) = NodeId::from_canonical_bytes(peer) {
            self.gate.serve_next(&peer);
        }
    }

    fn misled(&self, peer: &[u8], why: &AgcSyncError) {
        if let (Some(class), Some(bans)) = (FaultClass::of_sync_error(why), &self.bans) {
            bans.report(peer, class);
        }
        // An unnamed fault can be an honest disagreement (a clock, a chain that moved), so it is set aside as a sync that ends in one is.
        let period: Duration = self.bans.as_ref().map_or(DEFAULT_SHORT_BAN_PERIOD, |b| b.period(BanTerm::Short));
        let now = time::Instant::now();
        self.gate.shared().boxed.set_aside(peer, now + period, now);
    }
}

/// **Story 18.7 (S5):** the peer's cached session if it is still connected, else `open` one and cache it. Generic so a test counts the opens.
async fn reuse_or_open<C, E, F, Fut>(
    cache: &Arc<Mutex<std::collections::HashMap<NodeId, C>>>,
    peer: &NodeId,
    open: F,
) -> Result<C, E>
where
    C: Clone + tari_comms::protocol::rpc::RpcPoolClient,
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Result<C, E>>,
{
    let cached = cache.lock().unwrap_or_else(|e| e.into_inner()).get(peer).cloned().filter(|c| c.is_connected());
    if let Some(client) = cached {
        return Ok(client);
    }
    let client = open().await?;
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(peer.clone(), client.clone());
    Ok(client)
}

/// **Story 12.3 (DW-322): the `force_sync_peers` list as node ids**, parsed the way `bootstrap.rs` parses it (one `SeedPeer` string each),
/// so the two can never read one list two ways.
pub fn forced_sync_node_ids(list: &[String]) -> Result<Vec<NodeId>, String> {
    list.iter()
        .map(|s| SeedPeer::from_str(s).map(|seed| Peer::from(seed).node_id).map_err(|e| format!("force_sync_peers entry {s:?}: {e}")))
        .collect()
}

/// **Story 12.3: is `peer` one this node syncs from?** Everyone when the operator named nobody; only the named peers when they did.
/// Block pushes and relayed items are not sync and never ask this (consensus judges them).
fn is_followed(forced: &HashSet<NodeId>, peer: &NodeId) -> bool {
    forced.is_empty() || forced.contains(peer)
}

/// A start is the operator's word: the peers `force_sync_peers` names are asked at the first poll, whatever box the last run left them
/// in. After a resync they are the only peers asked, so a node that waited for their boxes would do nothing until then. A ban stands,
/// and a named peer that shows no work again is boxed again.
fn ask_named_peers_at_once(forced: &HashSet<NodeId>, gate: &SyncGate) {
    for peer in forced {
        gate.shared().boxed.release(peer.as_bytes());
    }
}

/// What one poll decides from a peer's tip and ours.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Verdict {
    /// The peer has no tip yet.
    NoTip,
    /// Its tip is ours.
    Same,
    /// Its tip differs and it said nothing about work: a hash that merely differs is no reason to sync (Story 12.3).
    NoClaim,
    /// Its tip differs and it claims no more work than ours: nothing to fetch.
    NotHeavier,
    /// Its tip differs and it claims MORE work than ours: sync from it.
    Sync,
}

/// **Story 12.3: the poll's rule.** A sync starts only toward a claim of more work than ours (upstream Tari chose its sync peers by
/// claimed accumulated work; the deletion of Mimblewimble removed that, and the poll synced toward any differing hash). Our own work is
/// `None` only for a node with no genesis or a driver that keeps none, and is then read as zero.
fn judge(theirs: &Option<AgcTipClaim>, ours: &Option<(DrivenTip, Option<u128>)>) -> Verdict {
    let Some(theirs) = theirs else { return Verdict::NoTip };
    if let Some((tip, _)) = ours {
        if theirs.hash.as_slice() == tip.hash.as_slice() {
            return Verdict::Same;
        }
    }
    let Some(claimed) = theirs.work else { return Verdict::NoClaim };
    let our_work = ours.as_ref().and_then(|(_, w)| *w).unwrap_or(0);
    if claimed > our_work {
        Verdict::Sync
    } else {
        Verdict::NotHeavier
    }
}

/// What one poll does about one peer, decided WITHOUT a connection (so it is testable without a `CommsNode`).
pub(crate) enum Decision {
    /// `force_sync_peers` names peers and this is not one of them.
    NotFollowed,
    /// No sync: the verdict says why.
    Skip(Verdict),
    /// A sync is warranted but another holds the gate, or a better claimant is ahead; the next tick asks again.
    GateBusy,
    /// Sync now, holding the gate.
    Sync(GateTicket),
}

/// **The per-peer decision, in one place:** the `force_sync_peers` filter, the `NotHeavier` box (a peer that held the gate with no verified
/// work reads `NotHeavier` for the ban period), then the claim rule ([`judge`]), then the sync gate by class (Story 12.15). Only
/// `Decision::Sync` starts a sync. `outbound` says this node dialed the peer; `forced` peers count as dialed too.
#[cfg(test)]
pub(crate) fn decide(
    forced: &HashSet<NodeId>,
    peer: &NodeId,
    outbound: bool,
    theirs: &Option<AgcTipClaim>,
    ours: &Option<(DrivenTip, Option<u128>)>,
    gate: &Arc<SyncGate>,
    now: time::Instant,
) -> Decision {
    decide_in(forced, peer, outbound, None, theirs, ours, gate, now)
}

/// [`decide`] for a peer whose address range is known (Story 20.10: an inbound stranger shares one rate-limited gate turn with the others of its range).
#[allow(clippy::too_many_arguments)]
pub(crate) fn decide_in(
    forced: &HashSet<NodeId>,
    peer: &NodeId,
    outbound: bool,
    range: Option<tari_comms::connection_manager::PoolAddressGroup>,
    theirs: &Option<AgcTipClaim>,
    ours: &Option<(DrivenTip, Option<u128>)>,
    gate: &Arc<SyncGate>,
    now: time::Instant,
) -> Decision {
    // Story 18.8 (DW-604): a peer that is not (or no longer) a claimant leaves the gate's waiter table at once, so a ghost never outranks a live peer for a free gate.
    if !is_followed(forced, peer) {
        gate.forget(peer);
        return Decision::NotFollowed;
    }
    if gate.is_boxed(peer, now) {
        gate.forget(peer);
        return Decision::Skip(Verdict::NotHeavier);
    }
    match judge(theirs, ours) {
        Verdict::Sync => {},
        other => {
            gate.forget(peer);
            return Decision::Skip(other);
        },
    }
    let dialled = outbound || forced.contains(peer);
    let class = gate.class_of_in(peer, dialled, range, now);
    match gate.request_in(peer, class, dialled, range, now) {
        Admit::Granted(ticket) => Decision::Sync(ticket),
        Admit::Busy => Decision::GateBusy,
    }
}

/// Removes a peer from the in-flight set when its poll task ends, however it ends.
struct InFlight {
    set: Arc<Mutex<HashSet<NodeId>>>,
    peer: NodeId,
}

impl Drop for InFlight {
    fn drop(&mut self) {
        self.set.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.peer);
    }
}

async fn run(
    driver: Arc<dyn ChainModelDriver>,
    comms: CommsNode,
    mut shutdown: ShutdownSignal,
    forced: Arc<HashSet<NodeId>>,
    exempt: Arc<[AnyIpCidr]>,
    bans: Option<Arc<BanPolicy>>,
    network: tari_common::configuration::Network,
) {
    if forced.is_empty() {
        info!(target: LOG_TARGET, "AGC peer sync started: asking each connected peer for its tip every {POLL_INTERVAL:?}");
    } else {
        info!(target: LOG_TARGET, "AGC peer sync started: asking the {} peer(s) of force_sync_peers for their tip every {POLL_INTERVAL:?}", forced.len());
    }
    // **DW-262 (D-137).** One task per peer per poll, so a dead peer holds only itself. Two things are shared and both are bounded: the
    // set of peers with a poll in flight (a peer is not polled again until its last poll ended, so a hung peer costs one task, not one
    // per tick), and the sync gate (the synchronizer applies and reorganises this node's chain, and two syncs at once would race each
    // other's fork choice, so one runs at a time; a peer that finds it busy is polled again next tick).
    let in_flight: Arc<Mutex<HashSet<NodeId>>> = Arc::new(Mutex::new(HashSet::new()));
    let sync_gate = node_sync_gate();
    ask_named_peers_at_once(&forced, &sync_gate);
    let clients: SyncClients = Arc::new(Mutex::new(std::collections::HashMap::new()));
    let neighbours = Arc::new(NodeNeighbours::new(clients.clone(), sync_gate.clone(), bans.clone()));
    let synchronizer = Arc::new(AgcSynchronizer::new(driver.clone()).with_neighbours(neighbours.clone()));
    // Story 16.25: the node's ONE table of bytes peers have declared they will send in pieces, shared by every peer's poll so the node-wide budget holds.
    let reservations = Arc::new(PieceReservations::default());
    let mut connectivity = comms.connectivity();
    let peer_manager = comms.peer_manager();
    // Finds a first contact that keeps every block when the connected peers have pruned what we need. Not when the operator named whom to sync from.
    let search = Arc::new(Mutex::new(ArchiveSearch::default()));
    let dialler = forced.is_empty().then(|| Dialler {
        search: search.clone(),
        driver: driver.clone(),
        connectivity: connectivity.clone(),
        peer_manager: peer_manager.clone(),
        gate: sync_gate.clone(),
        is_banned: {
            let bans = bans.clone();
            Arc::new(move |peer: &NodeId| bans.as_ref().is_some_and(|b| b.is_banned(peer.as_bytes())))
        },
        this_node: comms.node_identity().node_id().clone(),
    });
    let mut interval = time::interval(POLL_INTERVAL);
    interval.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = &mut shutdown => break,
            _ = interval.tick() => {},
        }
        let Some(connections) = crate::drop_counters::list_or_drop(
            connectivity.get_active_connections().await,
            crate::drop_counters::DropReason::SyncNoConnectionList,
            "no peer is polled this round",
        ) else {
            continue;
        };
        // Story 16.27: the archive count (advisory, shown in the status, read by nothing) forgets a peer that is no longer connected.
        crate::archive_census::ArchiveCensus::global().retain_connected(&connections.iter().map(|c| c.peer_node_id().clone()).collect());
        // Story 18.7: a peer that is gone keeps no cached session.
        {
            let connected: HashSet<&NodeId> = connections.iter().map(|c| c.peer_node_id()).collect();
            clients.lock().unwrap_or_else(|e| e.into_inner()).retain(|peer, _| connected.contains(peer));
        }
        // Story 20.19: the operator's pinned peers (Story 20.16) are read each round, so a pin is never penalised by its address range, whether or not `force_sync_peers` names it.
        let pinned: HashSet<NodeId> = peer_manager.pinned_peers().into_iter().map(|p| p.node_id).collect();
        // Story 18.8 (DW-604): and no waiter at the sync gate.
        sync_gate.retain_connected(&connections.iter().map(|c| c.peer_node_id().clone()).collect());
        if let Some(dialler) = &dialler {
            dialler.round(connections.iter().map(|c| c.peer_node_id().clone()).collect());
        }
        neighbours.now_connected(
            connections
                .iter()
                .filter(|c| is_followed(&forced, c.peer_node_id()))
                .map(|c| {
                    let peer = c.peer_node_id().clone();
                    let named = pinned.contains(&peer) || forced.contains(&peer);
                    let (chosen, range) = dial_origin(c.direction() == ConnectionDirection::Outbound, named, c.address(), &exempt);
                    Connected { peer, chosen, range }
                })
                .collect(),
        );
        for conn in connections {
            let peer = conn.peer_node_id().clone();
            if !is_followed(&forced, &peer) {
                continue;
            }
            // Story 12.4: a banned peer is not asked for anything (the connection is normally gone already; this covers the moment between).
            if bans.as_ref().is_some_and(|b| b.is_banned(peer.as_bytes())) {
                continue;
            }
            if !in_flight.lock().unwrap_or_else(|e| e.into_inner()).insert(peer.clone()) {
                continue;
            }
            let guard = InFlight { set: in_flight.clone(), peer: peer.clone() };
            let outbound = conn.direction() == ConnectionDirection::Outbound;
            let is_pinned = pinned.contains(&peer);
            let (search, polled) = (search.clone(), peer.clone());
            let (synchronizer, driver, sync_gate, forced, exempt, bans, reservations, clients, mut shutdown) =
                (synchronizer.clone(), driver.clone(), sync_gate.clone(), forced.clone(), exempt.clone(), bans.clone(), reservations.clone(), clients.clone(), shutdown.clone());
            tokio::spawn(async move {
                let _guard = guard;
                // Shutdown is raced against the poll, so a slow peer cannot hold the node's stop.
                tokio::select! {
                    _ = &mut shutdown => {},
                    saw = poll_one(conn, peer, outbound, is_pinned, &synchronizer, driver, &sync_gate, &forced, &exempt, bans.as_deref(), &reservations, &clients, network) => {
                        search.lock().unwrap_or_else(|e| e.into_inner()).note(&polled, saw, time::Instant::now());
                    },
                }
            });
        }
    }
    info!(target: LOG_TARGET, "AGC peer sync stopped");
}

/// **Story 20.10: the address range an inbound stranger's gate turn is shared in** (read as Stories 18.9 and 20.3 read it; loopback has none). A peer this node
/// dialed has none: its turns are not rate-limited by range.
/// Neither has an address in `exempt` (the operator's `listener_per_ip_exempt_cidrs`, the list the listener and the RPC server already honour): an
/// archive the operator named there must not wait a turn behind every stranger of its range.
pub(crate) fn stranger_range(
    outbound: bool,
    address: &tari_comms::multiaddr::Multiaddr,
    exempt: &[AnyIpCidr],
) -> Option<tari_comms::connection_manager::PoolAddressGroup> {
    if outbound {
        None
    } else {
        tari_comms::connection_manager::pool_address_group(address, exempt)
    }
}

/// **Story 20.19: does this node count the peer as one it dialled, and what is the range of an inbound stranger?** A peer the operator PINNED (Story 20.16) counts as dialled
/// even when its connection is inbound (it dialled us first, or ours has not been redialled yet), and a dialled peer has no range: the penalty by address range is never read
/// for it, so it cannot be aimed at a peer the operator trusts, whether or not `force_sync_peers` names it as well.
pub(crate) fn dial_origin(
    outbound: bool,
    pinned: bool,
    address: &tari_comms::multiaddr::Multiaddr,
    exempt: &[AnyIpCidr],
) -> (bool, Option<tari_comms::connection_manager::PoolAddressGroup>) {
    let dialled = outbound || pinned;
    (dialled, stranger_range(dialled, address, exempt))
}

/// Story 12.26 (D-219 §1): a peer THIS node dialled (or `force_sync_peers` names, or, Story 27.8, `pinned_peers` names) takes a reserved slot in the proven ledger and in the
/// seed-credit ledger, which no inbound id can flush. Our own dial decides it; the peer cannot ask. A failure to say so is only a log.
/// (Story 20.16, DW-617: lifted out of `poll_one` so that a test can delete the branch and fail.)
pub(crate) async fn reserve_our_slot(
    outbound: bool,
    pinned: bool,
    peer: &NodeId,
    forced: &HashSet<NodeId>,
    sync_gate: &Arc<SyncGate>,
    driver: &Arc<dyn ChainModelDriver>,
) {
    if outbound || pinned || forced.contains(peer) {
        sync_gate.shared().proven.reserve_outbound(peer.as_bytes());
        let (d, id) = (driver.clone(), peer.as_bytes().to_vec());
        match time::timeout(TIP_TIMEOUT, tokio::task::spawn_blocking(move || d.mark_outbound_peer(id))).await {
            Ok(Ok(Ok(()))) => {},
            other => debug!(target: LOG_TARGET, "peer {peer}: its reserved seed-credit slot could not be set: {other:?}"),
        }
    }
}

/// One peer, one poll: ask for its tip (own short deadline); only if it claims more work than ours, take the sync gate (or skip until next tick)
/// and sync from it (own, longer deadline). Returns what it showed about the blocks the peer can give us.
pub(crate) async fn poll_one(
    mut conn: tari_comms::connection_manager::PeerConnection,
    peer: NodeId,
    outbound: bool,
    pinned: bool,
    synchronizer: &AgcSynchronizer,
    driver: Arc<dyn ChainModelDriver>,
    sync_gate: &Arc<SyncGate>,
    forced: &HashSet<NodeId>,
    exempt: &[AnyIpCidr],
    bans: Option<&BanPolicy>,
    reservations: &Arc<PieceReservations>,
    clients: &SyncClients,
    network: tari_common::configuration::Network,
) -> Saw {
    let started = time::Instant::now();
    // Story 20.19: what the address range of this connection is, remembered for the ban sink (a peer that sends a fault and hangs up is still read by its range).
    if let Some(range) = crate::agc_range_penalty::penalisable_range(conn.address()) {
        node_range_penalties().observe(peer.as_bytes(), range, started);
    }
    reserve_our_slot(outbound, pinned, &peer, forced, sync_gate, &driver).await;
    let pool_driver = driver.clone();
    // Story 16.25: a second RPC session, `t/agcsync/2`, is opened to this peer only if a block turns out not to fit one message (`ConnectionPieces` is lazy).
    let pieces = Arc::new(ConnectionPieces::new(conn.clone(), REQUEST_DEADLINE));
    let connect = async {
        let builder = tari_core::base_node::sync::agc_sync::AgcSyncClient::builder()
            .with_deadline(REQUEST_DEADLINE)
            .with_deadline_grace_period(Duration::from_secs(5));
        let client = reuse_or_open(clients, &peer, || conn.connect_rpc_using_builder(builder)).await?;
        let peer_rpc = RpcAgcSyncPeer::for_node(client, &peer)
            .with_pieces(pieces, reservations.clone())
            .with_piece_rules(PieceRules { pace: piece_pace(), network });
        let theirs = peer_rpc.tip_claim().await?;
        Ok::<_, AgcSyncError>((peer_rpc, theirs))
    };
    let (rpc, theirs) = match time::timeout(TIP_TIMEOUT, connect).await {
        Err(_) => {
            clients.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
            warn!(target: LOG_TARGET, "peer {peer}: no tip after {TIP_TIMEOUT:?}");
            return Saw::Nothing;
        },
        Ok(Err(e)) => {
            clients.lock().unwrap_or_else(|e| e.into_inner()).remove(&peer);
            report_error(&peer, &e, bans);
            return Saw::Nothing;
        },
        Ok(Ok(v)) => v,
    };
    // Story 16.27: what this peer says it keeps, for the status count. Recorded and never read here.
    crate::archive_census::ArchiveCensus::global().record(&peer, crate::archive_census::classify(&theirs));
    // Our own tip and its work, read off the async executor and under a deadline: a busy engine must not hold this task for ever, and a
    // failed read is said.
    let ours = match time::timeout(TIP_TIMEOUT, tokio::task::spawn_blocking(move || driver.tip_claim())).await {
        Err(_) => {
            warn!(target: LOG_TARGET, "peer {peer}: this node's own tip could not be read within {TIP_TIMEOUT:?}; the poll waits for the next tick");
            return Saw::Nothing;
        },
        Ok(Err(e)) => {
            warn!(target: LOG_TARGET, "peer {peer}: reading this node's own tip failed: {e}");
            return Saw::Nothing;
        },
        Ok(Ok(Err(e))) => {
            warn!(target: LOG_TARGET, "peer {peer}: this node's chain model could not give its tip: {e}");
            return Saw::Nothing;
        },
        Ok(Ok(Ok(t))) => t,
    };
    // Story 20.25: a peer that claims more work than ours is noted for the `work_not_arriving` alert (a write only: nothing reads it back into a decision).
    let ahead = matches!(judge(&theirs, &ours), Verdict::Sync);
    if ahead {
        crate::alerts::global().note_claim_more_work();
    }
    let saw = if ahead && crate::archive_census::classify(&theirs) == crate::archive_census::Keeps::Full { Saw::Archive } else { Saw::NoArchive };
    // Story 20.10: an inbound stranger's range (read as Stories 18.9 and 20.3 read it; loopback has none), so strangers of one range share one turn.
    let (dialled_by_us, range) = dial_origin(outbound, pinned, conn.address(), exempt);
    let gate = match decide_in(forced, &peer, dialled_by_us, range, &theirs, &ours, sync_gate, time::Instant::now()) {
        Decision::Sync(gate) => gate,
        Decision::Skip(Verdict::NoClaim) => {
            debug!(target: LOG_TARGET, "peer {peer}: its tip differs from ours and it claims no work: not syncing from it");
            return saw;
        },
        Decision::Skip(_) | Decision::NotFollowed => return saw,
        Decision::GateBusy => {
            // Story 20.25: counted (a deferral: the next poll asks again), so a gate held for a long time with no progress is visible and alarmed (`gate_held`).
            note_gate_busy(&peer);
            return saw;
        },
    };
    // Held only once the gate is granted: before that the peer has earned nothing, and a handle held over the tip request would keep
    // the reaper off any stranger that is slow to answer it. A connection lost meanwhile ends the poll with no judgement of the peer.
    let Some(_in_use) = pin_for_sync(&conn) else {
        debug!(target: LOG_TARGET, "peer {peer}: its connection closed before the sync started");
        return Saw::Nothing;
    };
    // ⭐ Story 4.7 (DW-517): the poll takes a short gap through compact relay (announcements rebuilt from THIS node's pool, read as one snapshot through the
    // host: `DriverPool`) and a longer catch-up through method 4 (`COMPACT_POLL_MAX_BLOCKS`, the rule beside it). The synchronizer runs unchanged over it.
    let compact = CompactSyncPeer::new(Arc::new(rpc), Arc::new(DriverPool::new(pool_driver)), network);
    let refused = sync_and_report(&peer, &compact, theirs, synchronizer, &ours, started, bans, gate.lease()).await;
    drop(gate);
    if refused { Saw::Refused(ours.map(|(tip, _)| tip.hash)) } else { saw }
}

/// The strong handle a sync holds while it runs (a sync is many requests, and between two of them nothing else shows the
/// connection in use), or `None` if the connection is already gone.
pub(crate) fn pin_for_sync(conn: &tari_comms::connection_manager::PeerConnection) -> Option<tari_comms::connection_manager::PeerConnection> {
    conn.is_connected().then(|| conn.clone_strong())
}

/// Story 20.25: a poll the gate turned away is a counted deferral (`sync.gate_busy`), so a gate held for long with no progress is visible and alarmed (`gate_held`).
fn note_gate_busy(peer: &NodeId) {
    crate::drop_counters::note(crate::drop_counters::DropReason::SyncGateBusy, format!("peer {peer}: the gate turned this poll away (held by another sync, or not this peer's turn); it asks again at the next poll"));
}

/// How a gated sync ended, besides the synchronizer's own answer.
enum End {
    Done(Result<tari_core::base_node::sync::agc_sync::AgcSyncOutcome, AgcSyncError>),
    /// A proven peer took the gate before this sync's first verified header.
    Preempted,
    /// No verified progress by [`ZERO_WORK_LIMIT`].
    NoWork,
    /// Story 18.8 (DW-606): verified something, then fell below the pace floor (`agc_sync_gate::pace_floor`).
    Dripping,
    /// Verified something, and then showed this node nothing new for too long (`agc_sync_gate::NothingNew`).
    NothingNew,
    /// The whole-sync ceiling.
    Ceiling,
}

/// DW-1770: how long a peer that answered "retry later" is left alone. Its serving budget comes back within seconds to a minute; the short ban period (240 s) kept a node
/// from its only pinned peer long after that peer could serve it again.
const BUSY_BOX: Duration = Duration::from_secs(30);

/// DW-1770: the most a sync may have taken for its "retry later" to count as an answer. A peer that held the gate first and then said it was boxed as before.
const BUSY_ANSWER_LIMIT: Duration = Duration::from_secs(5);

/// DW-1770: how long a peer whose sync ended with no verified work is boxed: [`BUSY_BOX`] when it said so quickly, else `short`. The words are the peer's own, so all a
/// liar gains is to be asked again, one short round trip every 30 s.
fn no_work_period(end: &End, took: Duration, short: Duration) -> Duration {
    let busy = matches!(end, End::Done(Err(AgcSyncError::Transport(words))) if words.contains("retry later"));
    if busy && took <= BUSY_ANSWER_LIMIT { short.min(BUSY_BOX) } else { short }
}

/// How an exit that is no verdict of its own is held to the claim.
#[derive(Clone, Copy)]
enum Unjudged {
    /// The peer sent something no honest node sends, of no named class.
    Fault,
    /// The transport failed, or the sync reached its ceiling: only an unmet claim counts against the peer.
    HungUp,
}

/// **Story 20.4 (D-834, E8; DW-601): every exit of a sync judges the claim.** A named class is already a verdict, and an exit that is nobody's
/// fault (a pruning peer, a block too large, "try later", our own limit or failure, a pre-emption) is none. The three exits that were none of
/// these, an unnamed fault, a transport error and the ceiling, run the claim check here. A peer with **no verified work** is then boxed for the
/// short period: for its fault, or, when it only hung up or ran out its ceiling, for a claim this node's chain does not meet. ⛔ **Never a ban**
/// from here: a transport exit is never one (D-216), and an unnamed fault can be an honest disagreement (a clock). A peer that delivered
/// verified work is not boxed, so an honest long sync that lost its connection is polled again at once.
#[allow(clippy::too_many_arguments)]
async fn judge_exit(
    peer: &NodeId,
    end: &End,
    verified: u64,
    took: Duration,
    synchronizer: &AgcSynchronizer,
    owed: &OwedClaim,
    bans: Option<&BanPolicy>,
    lease: &Lease,
) {
    let kind = match end {
        End::Done(Err(AgcSyncError::PeerFault(_))) => Unjudged::Fault,
        End::Done(Err(AgcSyncError::Transport(_))) | End::Ceiling => Unjudged::HungUp,
        _ => return,
    };
    // Verified work is never boxed here, so its claim is not read (the gate is still held). And a sync whose gate was taken is nobody's
    // exit: it was stopped, whatever it returned first.
    if verified > 0 || preempted(&lease.progress) {
        return;
    }
    // A check that cannot be made in time does not call the claim unmet: that is this node's own slowness. An unnamed fault is boxed
    // without it.
    let unmet = time::timeout(TIP_TIMEOUT, synchronizer.claim_unmet(owed.get())).await.unwrap_or(false);
    if !(matches!(kind, Unjudged::Fault) || unmet) {
        debug!(target: LOG_TARGET, "peer {peer}: its sync ended with no verified work, and its claim is met or could not be checked: the peer is not penalised");
        return;
    }
    let period = no_work_period(end, took, bans.map_or(DEFAULT_SHORT_BAN_PERIOD, |b| b.period(BanTerm::Short)));
    let now = time::Instant::now();
    box_peer(peer, lease, now + period, now);
    crate::drop_counters::note(
        if lease.lanes.is_too_deep() { crate::drop_counters::DropReason::SyncSetAside } else { crate::drop_counters::DropReason::SyncNoWorkBox },
        format!("peer {peer}: its sync ended with no verified work (claim unmet: {unmet}); its claims read NotHeavier for {period:?} (not a ban)"),
    );
}

/// Box a peer that lost the gate. One that showed a branch deeper than this node will take did no work FOR US, which is as true of an
/// honest peer on the other side of a split: a repair or a resync makes it the peer to ask, so a restart forgets its box.
fn box_peer(peer: &NodeId, lease: &Lease, until: time::Instant, now: time::Instant) {
    if lease.lanes.is_too_deep() {
        lease.shared.boxed.set_aside(peer.as_bytes(), until, now);
    } else {
        lease.shared.boxed.insert(peer.as_bytes(), until, now);
    }
}

/// **The most blocks a sync declares for its ceiling** (one branch round, `MAX_BRANCH_LEN`): a long chain above the fork does not make
/// a ceiling of years; a longer honest sync is cut at its ceiling (never a ban) and the next poll continues from where it applied.
/// Story 1.25: it IS `MAX_BRANCH_LEN` (it was a literal copy, 720); the constant moves with the rewind depth. It is read through the sync wire's
/// `MAX_AGC_SYNC_HEADERS` (one branch's worth of headers, which is `MAX_BRANCH_LEN`), so this live-path file names no path into the state module
/// (`agc_state_is_reachable_from_no_live_path` allowlists no file of `applications/agc_node/src/` for it).
const MAX_DECLARED_LEN: u64 = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;

/// **Story 20.13: does the end of a sync that verified `verified` steps release the peer from an earlier box?** Only with verified work, and not when this sync was cut
/// for having none or for dripping, was pre-empted, or was judged the peer's fault (a fault class: a ban or an unmet claim).
fn releases_box(end: &End, verified: u64) -> bool {
    verified > 0
        && match end {
            End::NoWork | End::Dripping | End::NothingNew | End::Preempted => false,
            End::Ceiling | End::Done(Ok(_)) => true,
            // only an exit that is nobody's fault: the peer prunes, a block does not fit, a seed is not admitted yet, our own limit, the link
            End::Done(Err(e)) => matches!(
                e,
                AgcSyncError::PrunedBelow(_)
                    | AgcSyncError::TooLargeForOneMessage { .. }
                    | AgcSyncError::TryLater(_)
                    | AgcSyncError::OverOurCap(_)
                    | AgcSyncError::Transport(_)
            ),
        }
}

/// **Story 12.14 (a seam, so the hand-off is testable with a fake peer), kept by verified work in Story 12.15:** run the sync the poll decided
/// on, judged against `theirs`, the claim that started it, under `lease` (the gate's hold), and carry out what it earns. `poll_one` calls
/// this with the real RPC peer.
///
/// - **Progress is blocks received** (DW-568): the synchronizer counts headers past proof of work and bodies matched into `lease.progress`.
/// - **The 15 s rule** (DW-571): no verified progress by `ZERO_WORK_LIMIT` ends the sync, the gate is lost and the peer's claims read
///   `NotHeavier` for the ban period. Not a ban.
/// - **The ceiling (Story 20.11, E7):** `sync_ceiling(declared)` bounds the whole sync, where `declared` is the number of blocks above the FORK the split search
///   found (`SyncLanes::declared`, summed over the rounds, at most `MAX_DECLARED_LEN`), never the peer's claimed height. Until a fork is found it is the
///   ceiling of one block (35 s: the slack); the deadline moves when a round declares. Not a ban.
/// - **The pace lanes (Story 20.11):** headers and bodies each have their own line (`lane_behind`), so copied headers pre-pay nothing of the bodies' pace.
/// - **New work only:** a header and its body count once in a sync, and a sync that waits `NOTHING_NEW_LIMIT` with nothing new ends with the peer set aside for the
///   short period (`NothingNew`). Not a ban, and not kept on disk.
/// - **Pre-emption:** a proven peer may cancel this sync through `lease.cancel` while it has verified nothing; dropping the sync future then
///   leaves our chain untouched (headers are staged only after the proof-of-work gate, and that is what the counter counts).
/// - **Story 20.5 (D-834, E4): a peer enters the proven ledger only when at least one block it delivered was APPLIED**, however the sync then
///   ended (an honest archive feeding a far-behind node runs to the ceiling), unless it was banned or cut for dripping. A header, whether
///   copied, replayed or already in the verified cache, earns no standing, and neither does a piece.
/// - **Story 20.4: a piece's credit is provisional** until its block passes its header; the sync is dropped before the work is counted, so what
///   was never kept is not counted. A piece stream under the byte floor (`SlowPieces`) is a dripping sync.
/// - **Story 20.4: every exit judges the claim** ([`judge_exit`]).
/// - **A branch that cannot be taken** (`cannot_follow`, or a cut branch that is not heavier, with nothing applied) sets the peer
///   aside for the short period, whoever chose the peer: nothing of it can be used. `cannot_follow` tells the operator by the alert, and by
///   the stuck report when the engine judged the branch heavier. A cut branch raises neither: it is a debug line and the
///   `sync.set_aside` counter. The box is keyed by the peer's node id, so a new claimed tip does not open it. It is not written to
///   disk ([`NotHeavierBox::set_aside`](crate::agc_sync_gate::NotHeavierBox::set_aside)). Never a ban.
///
/// Returns whether the peer refused because it prunes below what this node needs.
#[allow(clippy::too_many_arguments)]
pub(crate) async fn sync_and_report(
    peer: &NodeId,
    rpc: &dyn AgcSyncPeer,
    theirs: Option<AgcTipClaim>,
    synchronizer: &AgcSynchronizer,
    _ours: &Option<(DrivenTip, Option<u128>)>,
    started: time::Instant,
    bans: Option<&BanPolicy>,
    lease: &Lease,
) -> bool {
    let sync_started = time::Instant::now();
    let mut declared = 1u64;
    let mut ceiling = sync_ceiling(declared);
    let owed = OwedClaim::pinned(theirs);
    // Story 20.5: the blocks of this peer's that were applied, read however the sync ends.
    let applied = AtomicU64::new(0);
    // Watched, so the block push announces what this sync ends on and not every block on the way.
    let watched = lease.shared.catch_up.watch(rpc);
    // Boxed so that it can be dropped before the work is counted (Story 20.4: dropping it takes back every provisional credit).
    let mut sync = Box::pin(synchronizer.sync_owing(&watched, theirs, lease.progress.clone(), &owed, &applied, &lease.lanes));
    let zero = time::sleep(ZERO_WORK_LIMIT);
    let ceil = time::sleep_until(sync_started + ceiling);
    tokio::pin!(zero, ceil);
    let mut zero_armed = true;
    // Story 18.8 (DW-606): after the first verified step the pace floor is checked at every poll, so a drip is not left to the whole-sync ceiling.
    let mut pace = time::interval_at(sync_started + PACE_CHECK, PACE_CHECK);
    pace.set_missed_tick_behavior(time::MissedTickBehavior::Delay);
    let mut nothing_new = NothingNew::default();
    let end = loop {
        // Story 20.11: `biased`, the re-size of the ceiling first, so a sync that just earned a larger declaration is not cut at the stale ceiling.
        tokio::select! {
            biased;
            _ = lease.lanes.declared_changed() => {
                declared = lease.lanes.declared().min(MAX_DECLARED_LEN);
                // Never lowered: a round that verified nothing leaves the sum, but the time it was given is already running.
                ceiling = ceiling.max(sync_ceiling(declared));
                ceil.as_mut().reset(sync_started + ceiling);
            },
            r = &mut sync => break End::Done(r),
            _ = lease.cancel.notified() => break End::Preempted,
            _ = &mut zero, if zero_armed => {
                if lease.verified() == 0 {
                    // Story 20.13 (E10): headers still arriving (unverified: their proof of work is not checked) are not "no work" yet, but they do not stop the rule: it re-arms
                    // for `ZERO_WORK_LIMIT` after the LAST header, so a peer that sends some headers and stalls is cut within 15 s of its last one, and a thin link that
                    // delivers a header at least every 15 s is not.
                    match lease.lanes.last_arrival() {
                        Some(last) if time::Instant::now().saturating_duration_since(last) < ZERO_WORK_LIMIT => zero.as_mut().reset(last + ZERO_WORK_LIMIT),
                        _ => break End::NoWork,
                    }
                } else {
                    zero_armed = false;
                }
            },
            // Story 20.11: a sync that reaches its ceiling while it is behind its lane is dripping (its ceiling and its line are one rate, so they meet at the end).
            _ = &mut ceil => break if lane_behind(&lease.lanes, lease.verified(), time::Instant::now(), sync_started) { End::Dripping } else { End::Ceiling },
            _ = pace.tick() => {
                let now = time::Instant::now();
                if lane_behind(&lease.lanes, lease.verified(), now, sync_started) {
                    break End::Dripping;
                }
                if nothing_new.too_long(&lease.lanes, lease.verified(), now) {
                    break End::NothingNew;
                }
            },
        }
    };
    drop(sync);
    // The sync has ended or was cut: the last block it applied may be announced now.
    drop(watched);
    // Which floor cut a dripping sync, for its log line.
    let mut cut_by_bytes = false;
    let end = match end {
        // A sync whose gate was taken is nobody's exit, as in `judge_exit`: no box for what it returned first.
        End::Done(Err(AgcSyncError::SlowPieces(_))) if preempted(&lease.progress) => End::Preempted,
        End::Done(Err(e @ AgcSyncError::SlowPieces(_))) => {
            report_error(peer, &e, bans);
            cut_by_bytes = true;
            End::Dripping
        },
        other => other,
    };
    if started.elapsed() > SLOW_POLL {
        warn!(target: LOG_TARGET, "peer {peer}: a poll took {:?}", started.elapsed());
    }
    let verified = lease.verified();
    // Cut for holding the gate and giving too little for it.
    let dripped = matches!(&end, End::Dripping | End::NothingNew);
    let mut banned_for_it = false;
    // Story 16.20: a read-only note for the `pruned_history` and `stale` alerts (an observation; nothing reads it back into this sync).
    let pruned_only = matches!(&end, End::Done(Err(e)) if e.is_pruned_refusal());
    if pruned_only {
        crate::alerts::global().note_pruned_refusal();
    }
    match &end {
        End::Done(Ok(outcome)) => {
            if outcome.blocks_applied > 0 {
                crate::alerts::global().note_served();
            }
            if outcome.cannot_follow {
                crate::alerts::global().note_other_history();
            }
            report(peer, outcome)
        },
        End::Done(Err(e)) => {
            banned_for_it = FaultClass::of_sync_error(e).is_some_and(|c| c.term().is_some());
            report_error(peer, e, bans)
        },
        End::Preempted => {
            info!(target: LOG_TARGET, "peer {peer}: a proven peer took the sync gate before this sync verified a header; ours is unchanged");
        },
        End::NoWork => {
            let period = bans.map_or(DEFAULT_BAN_PERIOD, |b| b.period(BanTerm::Long));
            let now = time::Instant::now();
            box_peer(peer, lease, now + period, now);
            // Story 16.30: counted under `sync.no_work_box` (and warned, rate-limited, by the counter).
            crate::drop_counters::note(
                crate::drop_counters::DropReason::SyncNoWorkBox,
                format!("peer {peer}: no verified progress in {ZERO_WORK_LIMIT:?}; it loses the sync gate and its claims read NotHeavier for {period:?} (not a ban)"),
            );
        },
        End::Dripping => {
            let period = bans.map_or(DEFAULT_BAN_PERIOD, |b| b.period(BanTerm::Long));
            let now = time::Instant::now();
            box_peer(peer, lease, now + period, now);
            let floor = if cut_by_bytes { "its piece stream's bytes for a block, under the pace floor of one full piece" } else { "under the pace floor of one" };
            crate::drop_counters::note(
                crate::drop_counters::DropReason::SyncNoWorkBox,
                format!("peer {peer}: {verified} verified step(s) in {:?}, {floor} per {:?} after {:?}; it loses the sync gate and its claims read NotHeavier for {period:?} (not a ban)", sync_started.elapsed(), crate::agc_sync_gate::PER_BLOCK_BUDGET, crate::agc_sync_gate::SYNC_SLACK),
            );
        },
        End::NothingNew => {
            // Not what a drip earns: a peer whose chain is replaced again and again looks the same, so the short period, and a restart forgets it.
            let period = bans.map_or(DEFAULT_SHORT_BAN_PERIOD, |b| b.period(BanTerm::Short));
            let now = time::Instant::now();
            lease.shared.boxed.set_aside(peer.as_bytes(), now + period, now);
            crate::drop_counters::note(
                crate::drop_counters::DropReason::SyncSetAside,
                format!("peer {peer}: {verified} verified step(s) in {:?}, and nothing new in {NOTHING_NEW_LIMIT:?} of waiting; it loses the sync gate and its claims read NotHeavier for {period:?} (not a ban)", sync_started.elapsed()),
            );
        },
        End::Ceiling => {
            crate::drop_counters::note(
                crate::drop_counters::DropReason::SyncCeiling,
                format!("peer {peer}: the sync reached its ceiling of {ceiling:?} with {verified} verified step(s); it loses the gate (not a ban), the next poll continues"),
            );
        },
    }
    judge_exit(peer, &end, verified, sync_started.elapsed(), synchronizer, &owed, bans, lease).await;
    // Story 20.13 (E10): a boxed peer is released on proof: verified work (headers that passed the header gate, or a block) in a sync that this sync did not cut and that
    // was not judged a fault. `verified` is the progress counter only (arrived, unverified headers are in the lanes and never in it), so there is nothing to settle.
    // `judge_exit` never boxes a peer with verified work, and the cuts that box it before (`NoWork`, `Dripping`) are excluded here: this sync's own box is never undone.
    if releases_box(&end, verified) {
        lease.shared.boxed.release(peer.as_bytes());
    }
    // A branch this node will not take, or cannot judge further than it did: asking the same peer again at the next poll gives the
    // same answer and costs the same download, so it is set aside for a short while, as a peer that is not heavier. Never a ban: an
    // honest peer on the other side of a split looks exactly like this. After `releases_box`, which its verified work must not undo.
    // So is a peer whose whole chain another peer outweighed, whatever it gave before the two part. The other one may be an inbound stranger, which
    // the gate would serve after this one. It is still asked when this node looks around.
    if matches!(&end, End::Done(Ok(o)) if o.outweighed || ((o.cannot_follow || o.branch_truncated) && o.blocks_applied == 0)) {
        let period = bans.map_or(DEFAULT_SHORT_BAN_PERIOD, |b| b.period(BanTerm::Short));
        let now = time::Instant::now();
        lease.shared.boxed.set_aside(peer.as_bytes(), now + period, now);
        crate::drop_counters::note(
            crate::drop_counters::DropReason::SyncSetAside,
            format!("peer {peer}: its branch cannot be taken from here; its claims read NotHeavier for {period:?} (not a ban)"),
        );
    }
    // Story 20.5: standing is for an applied block, never for headers alone, so a peer that served headers and then no block (a pruning
    // peer, Story 6.4; one that cannot serve a block in one message, Story 16.25) earns none. Story 18.8: a peer cut for dripping is not
    // credited either (that would buy it the gate's first class).
    // Story 20.10: the gate's cap counts the grants that did not "move the tip". The flag is set when a block was APPLIED (which includes a block of a side branch, DW-1435)
    // by a sync that was not cut for dripping or a banned fault, so one cheap block and then a drip does not reset the cap.
    if applied.load(Ordering::SeqCst) > 0 && !banned_for_it && !dripped {
        lease.note_tip_moved();
        lease.shared.proven.record(peer.as_bytes());
    }
    pruned_only
}

fn report(peer: &impl std::fmt::Display, o: &tari_core::base_node::sync::agc_sync::AgcSyncOutcome) {
    if o.blocks_applied > 0 || o.reorg_fork_height.is_some() {
        info!(
            target: LOG_TARGET,
            "peer {peer}: applied {} block(s){}; our tip is now {} ({})",
            o.blocks_applied,
            o.reorg_fork_height.map(|h| format!(" in a reorg from height {h}")).unwrap_or_default(),
            o.tip.height,
            o.tip.hash
        );
    }
    if o.cannot_follow {
        // Story 16.17 (the ten-node partition leg): this branch parts from ours deeper than the rewind cap, and whether the engine calls the node STUCK depends on
        // whether the first `MAX_BRANCH_LEN` blocks of it carry more work than ours (D-82: only an authenticated, heavier branch is reported). At a fixed
        // difficulty they never did for a split past the cap, so the health read stayed `healthy` (Story 18.13 now compares the prefix with the SAME NUMBER of this node's own blocks, so it reports stuck there too; what follows is true when that prefix is lighter), no error-level line is written and `--repair-agc-state`
        // refuses ("NOT STUCK"). The text names both cases; it used to say the engine reports itself stuck whatever it did.
        warn!(target: LOG_TARGET, "peer {peer}: its chain parts from ours deeper than this node will follow (MAX_REWIND_DEPTH); no block of it was asked for and the peer is set aside for a short time. IF the engine judged it heavier it reports itself stuck (the health read says `stuck:` and an error-level line names the HEIGHT): stop the node, run `agc_node --repair-agc-state <HEIGHT>` for a dry run, then again with `--confirm-repair <HEIGHT>`; the node needs a human to resync it (D-92 §3). IF the health read still says `healthy`, the first MAX_BRANCH_LEN blocks of that chain did not outweigh the same number of OUR blocks, both those above the fork and our newest (Story 18.13's like-for-like rule), so the node is not told it is behind, and `--repair-agc-state` will refuse (\"NOT STUCK\"): the way back is the resync-from-scratch procedure (stop the node, delete its `agc_state` and `agc_blocks` directories, start it, preferably with `force_sync_peers` naming peers on the chain you want, or it may rejoin the lighter one first)");
    }
    if o.outweighed {
        info!(target: LOG_TARGET, "peer {peer}: another peer proved more work than all of this one's chain, or this one stopped proving it; no block past the point where they part was taken from it");
    }
    if o.branch_truncated {
        debug!(target: LOG_TARGET, "peer {peer}: its branch is longer than one round judges, and that much of it is not heavier than ours");
    }
}

/// Log one sync outcome that is an error, and carry out the ban its class earns (`FaultClass::of_sync_error`): only a named class bans.
fn report_error(peer: &NodeId, e: &AgcSyncError, bans: Option<&BanPolicy>) {
    let banned = match (FaultClass::of_sync_error(e), bans) {
        (Some(class), Some(b)) => b.report(peer.as_bytes(), class),
        _ => false,
    };
    // Story 13.12 (D-228): a peer's string never reaches a log whole. Every arm prints this: escaped (one line) and cut (a few hundred bytes).
    let shown = bounded_peer_text(&e.to_string());
    match e {
        // Story 6.4 (D-224): a pruning peer has no block this sync needs. Nobody is at fault; said at info so an operator can see why a fresh
        // node asked several peers before it found an archive (6.4b owns what a network with NO archive does).
        AgcSyncError::PrunedBelow(floor) => {
            info!(target: LOG_TARGET, "peer {peer}: it prunes below {floor} (a pruning peer: not scored; the next poll asks another)")
        },
        AgcSyncError::Transport(_) => debug!(target: LOG_TARGET, "peer {peer}: {shown}"),
        AgcSyncError::ClaimNotMet { .. } => {
            let note = if banned { "banned for ban_period: ClaimNotMet" } else { "ClaimNotMet; no new ban started" };
            warn!(target: LOG_TARGET, "peer {peer}: {shown} ({note})")
        },
        AgcSyncError::BadProofOfWork(_) => {
            let note = if banned { "banned for ban_period: BadProofOfWork" } else { "BadProofOfWork; no new ban started" };
            warn!(target: LOG_TARGET, "peer {peer}: {shown} ({note})")
        },
        AgcSyncError::PeerFault(_) => warn!(target: LOG_TARGET, "peer {peer}: {shown} (an unnamed fault: logged, not banned)"),
        // Story 12.2: a RandomX seed not admitted yet: not a fault, the next poll asks again.
        AgcSyncError::TryLater(_) => debug!(target: LOG_TARGET, "peer {peer}: {shown}"),
        // Story 16.25: a block the peer cannot serve in one message and offers no pieces for: nobody is at fault; the next poll asks another peer.
        AgcSyncError::TooLargeForOneMessage { .. } => {
            info!(target: LOG_TARGET, "peer {peer}: {shown} (not scored; the next poll asks another)")
        },
        // Story 20.4: under the byte floor of a piece stream: dripping, never a ban (the box is `sync_and_report`'s).
        AgcSyncError::SlowPieces(_) => info!(target: LOG_TARGET, "peer {peer}: {shown} (not a ban)"),
        // Story 16.25: a piece that does not belong is the peer's fault, scored by its class (the short ban).
        AgcSyncError::BadPieces(_) => {
            let note = if banned { "banned for short_ban_period: BadPieces" } else { "BadPieces; no new ban started" };
            warn!(target: LOG_TARGET, "peer {peer}: {shown} ({note})")
        },
        _ => warn!(target: LOG_TARGET, "peer {peer}: {shown}"),
    }
}

#[cfg(test)]
mod tests {
    /// DW-1770: a quick "retry later" costs a peer 30 s, not the short ban period. A stall before it, any other lost link and the ceiling cost what they did.
    #[test]
    fn dw_1770_a_busy_peer_is_asked_again_after_thirty_seconds() {
        let short = Duration::from_secs(240);
        let busy = || End::Done(Err(AgcSyncError::Transport("Request failed: this node's serving budget is spent; retry later".into())));
        assert_eq!(no_work_period(&busy(), Duration::from_secs(1), short), BUSY_BOX);
        assert_eq!(no_work_period(&busy(), BUSY_ANSWER_LIMIT + Duration::from_millis(1), short), short);
        assert_eq!(no_work_period(&End::Done(Err(AgcSyncError::Transport("the stream closed".into()))), Duration::ZERO, short), short);
        assert_eq!(no_work_period(&End::Done(Err(AgcSyncError::PeerFault("retry later".into()))), Duration::ZERO, short), short);
        assert_eq!(no_work_period(&End::Ceiling, Duration::ZERO, short), short);
        let set_shorter = Duration::from_secs(5);
        assert_eq!(no_work_period(&busy(), Duration::ZERO, set_shorter), set_shorter, "never longer than the period the node is set to");
    }

    /// The block push is given its gate's record at the start and the sync loop asks for the gate later: both must get the same one, or the push
    /// never learns that a sync has more behind and announces every block of a catch-up.
    #[test]
    fn the_node_has_one_sync_gate_so_the_push_reads_what_the_sync_writes() {
        let (push, sync) = (node_sync_gate(), node_sync_gate());
        assert!(Arc::ptr_eq(&push, &sync));
        assert!(Arc::ptr_eq(&push.shared().catch_up, &sync.shared().catch_up));
    }

    #[test]
    fn story_20_13_a_box_is_released_only_by_verified_work_this_sync_did_not_cut_or_fault() {
        let ok = AgcSyncError::PrunedBelow(5);
        assert!(releases_box(&End::Ceiling, 1));
        assert!(releases_box(&End::Done(Err(ok)), 1));
        assert!(!releases_box(&End::Ceiling, 0), "no verified work");
        for cut in [End::NoWork, End::Dripping, End::NothingNew, End::Preempted] {
            assert!(!releases_box(&cut, 7));
        }
        assert!(!releases_box(&End::Done(Err(AgcSyncError::ClaimNotMet { claimed: 2, delivered: 1 })), 7));
        assert!(!releases_box(&End::Done(Err(AgcSyncError::PeerFault("x".into()))), 7));
    }

    use tari_common_types::types::FixedHash;

    use super::*;
    use crate::agc_sync_gate::Class;

    fn hash(b: u8) -> FixedHash {
        FixedHash::from([b; 32])
    }

    fn theirs(h: u8, work: Option<u128>) -> Option<AgcTipClaim> {
        Some(AgcTipClaim { height: 10, hash: hash(h), work, pruned_below: None, floor_advertised: true })
    }

    fn ours(h: u8, work: Option<u128>) -> Option<(DrivenTip, Option<u128>)> {
        Some((DrivenTip { height: 10, hash: hash(h) }, work))
    }

    #[test]
    fn claimed_work_a_differing_hash_with_no_more_work_starts_no_sync() {
        // The same height and a different hash: the old poll synced here. A claim equal to ours or below it is nothing to fetch.
        assert_eq!(judge(&theirs(2, Some(100)), &ours(1, Some(100))), Verdict::NotHeavier);
        assert_eq!(judge(&theirs(2, Some(99)), &ours(1, Some(100))), Verdict::NotHeavier);
        assert_eq!(judge(&theirs(2, Some(0)), &ours(1, Some(100))), Verdict::NotHeavier);
    }

    #[test]
    fn claimed_work_a_heavier_claim_starts_a_sync() {
        assert_eq!(judge(&theirs(2, Some(101)), &ours(1, Some(100))), Verdict::Sync);
        // No genesis of our own, or a driver that keeps no work: ours reads as zero.
        assert_eq!(judge(&theirs(2, Some(1)), &None), Verdict::Sync);
        assert_eq!(judge(&theirs(2, Some(1)), &ours(1, None)), Verdict::Sync);
    }

    #[test]
    fn claimed_work_no_claim_is_no_reason_to_sync_and_the_same_tip_or_no_tip_is_nothing() {
        assert_eq!(judge(&theirs(2, None), &ours(1, Some(100))), Verdict::NoClaim);
        assert_eq!(judge(&theirs(1, Some(500)), &ours(1, Some(100))), Verdict::Same, "our own tip offered back, whatever it claims");
        assert_eq!(judge(&None, &ours(1, Some(100))), Verdict::NoTip);
    }

    /// After a resync the named peers are the only ones asked, so a box the last run left them in would idle the node until it ended.
    /// Only a start lifts it, and only for them.
    #[test]
    fn a_start_asks_the_named_peers_whatever_box_the_last_run_left_them_in() {
        let gate = SyncGate::new(Arc::new(ProvenLedger::new()));
        let (named, other, now) = (node(1), node(2), time::Instant::now());
        for peer in [&named, &other] {
            gate.shared().boxed.insert(peer.as_bytes(), now + Duration::from_secs(3_600), now);
        }
        ask_named_peers_at_once(&[named.clone()].into_iter().collect(), &gate);
        assert!(!gate.is_boxed(&named, now));
        assert!(gate.is_boxed(&other, now));
        gate.shared().boxed.insert(named.as_bytes(), now + Duration::from_secs(3_600), now);
        assert!(gate.is_boxed(&named, now), "a named peer that shows no work again is boxed again");
    }

    #[test]
    fn claim_not_met_is_a_fault_class_of_its_own() {
        let e = AgcSyncError::ClaimNotMet { claimed: 5, delivered: 4 };
        assert!(!matches!(e, AgcSyncError::PeerFault(_)), "named, so Story 12.4 reads it without parsing a message");
        assert!(e.to_string().contains("claimed 5"), "{e}");
        // and it is logged as a fault, not at debug: it must not fall into the `Transport` arm
        report_error(&node(1), &e, None);
    }

    #[test]
    fn ban_class_the_poll_bans_a_claim_not_met_and_nothing_it_may_not() {
        use tari_core::agc_service::BanPolicy;
        let bans = BanPolicy::new();
        for (i, e) in [
            AgcSyncError::Transport("gone".into()),
            AgcSyncError::PeerFault("unnamed".into()),
            AgcSyncError::OverOurCap("ours".into()),
            AgcSyncError::TryLater("seed".into()),
            AgcSyncError::NoGenesis,
        ]
        .into_iter()
        .enumerate()
        {
            let p = node(10 + i as u8);
            report_error(&p, &e, Some(&bans));
            assert!(!bans.is_banned(p.as_bytes()), "{e}: honest nodes can cause it, never a ban");
        }
        let liar = node(40);
        report_error(&liar, &AgcSyncError::ClaimNotMet { claimed: 5, delivered: 4 }, Some(&bans));
        assert!(bans.is_banned(liar.as_bytes()), "headers short of the claim are a ban");
        // a heavier-claim poll verdict that is not met is the only sync ban; the poll's own verdicts are not errors at all
        assert_eq!(bans.banned_peers(), 1);
    }

    #[test]
    fn agc_peer_sync_force_sync_peers_empty_follows_everyone_and_a_list_follows_only_its_peers() {
        let a = NodeId::try_from([1u8; NodeId::byte_size()].as_slice()).unwrap();
        let b = NodeId::try_from([2u8; NodeId::byte_size()].as_slice()).unwrap();
        let none: HashSet<NodeId> = HashSet::new();
        assert!(is_followed(&none, &a) && is_followed(&none, &b), "the default is unchanged");
        let only_a: HashSet<NodeId> = [a.clone()].into_iter().collect();
        assert!(is_followed(&only_a, &a));
        assert!(!is_followed(&only_a, &b), "an unlisted connection is neither polled nor synced from");
        assert!(forced_sync_node_ids(&[]).unwrap().is_empty());
        assert!(forced_sync_node_ids(&["not a peer".to_string()]).is_err(), "a bad entry is a config error, said");
    }

    fn new_gate() -> Arc<SyncGate> {
        SyncGate::new(Arc::new(ProvenLedger::new()))
    }

    fn granted(a: Admit) -> GateTicket {
        match a {
            Admit::Granted(t) => t,
            Admit::Busy => panic!("expected the gate"),
        }
    }

    /// Story 20.10: the range a stranger's gate turn is shared in is derived from the connection's address, and only for an inbound peer.
    #[test]
    fn story_20_10_the_stranger_range_is_the_address_range_of_an_inbound_peer() {
        let a = |s: &str| s.parse::<tari_comms::multiaddr::Multiaddr>().unwrap();
        assert_eq!(stranger_range(true, &a("/ip4/203.0.113.7/tcp/1"), &[]), None, "a dialed peer has no range");
        let (x, y, z) = (stranger_range(false, &a("/ip4/203.0.113.7/tcp/1"), &[]), stranger_range(false, &a("/ip4/203.0.200.9/tcp/2"), &[]), stranger_range(false, &a("/ip4/198.51.100.7/tcp/1"), &[]));
        assert!(x.is_some() && z.is_some());
        assert_eq!(x, y, "two addresses of one /16 are one range");
        assert_ne!(x, z, "another /16 is another range");
        assert_eq!(stranger_range(false, &a("/ip4/127.0.0.1/tcp/1"), &[]), None, "loopback has none");
    }

    /// An inbound peer on an address the operator exempted shares no turn with the strangers of its range: it is granted the gate again at once,
    /// where a stranger of the same /16 waits for the range's next turn.
    #[tokio::test(start_paused = true)]
    async fn an_exempt_address_is_not_held_to_its_ranges_turn() {
        let a = |s: &str| s.parse::<tari_comms::multiaddr::Multiaddr>().unwrap();
        let exempt = tari_comms::utils::cidr::parse_cidrs(["203.0.113.7/32"]).unwrap();
        let (archive, stranger) = (a("/ip4/203.0.113.7/tcp/1"), a("/ip4/203.0.200.9/tcp/1"));
        assert_eq!(dial_origin(false, false, &archive, &exempt), (false, None), "inbound, and no range");
        assert!(dial_origin(false, false, &stranger, &exempt).1.is_some(), "the exemption is the named address's only");

        let ours = Some((DrivenTip { height: 10, hash: FixedHash::from([1; 32]) }, Some(100u128)));
        let claim = Some(AgcTipClaim { height: 11, hash: FixedHash::from([2; 32]), work: Some(500), pruned_below: None, floor_advertised: true });
        let none = HashSet::new();
        for (address, granted_again) in [(&archive, true), (&stranger, false)] {
            let gate = new_gate();
            let peer = node(7);
            let (dialled, range) = dial_origin(false, false, address, &exempt);
            let mut t = time::Instant::now();
            // A first inbound stranger waits out the seasoning, then takes its turn and gives the gate back.
            let first = loop {
                match decide_in(&none, &peer, dialled, range, &claim, &ours, &gate, t) {
                    Decision::Sync(ticket) => break ticket,
                    _ => t += POLL_INTERVAL,
                }
                assert!(t < time::Instant::now() + Duration::from_secs(30), "never served at all");
            };
            drop(first);
            // Within the range's interval, and past the seasoning of a second ask.
            let mut again = false;
            for _ in 0..4 {
                t += POLL_INTERVAL;
                again |= matches!(decide_in(&none, &peer, dialled, range, &claim, &ours, &gate, t), Decision::Sync(_));
            }
            assert_eq!(again, granted_again, "{address}");
        }
    }

    #[tokio::test]
    async fn agc_peer_sync_the_gate_admits_one_sync_at_a_time() {
        let gate = new_gate();
        let now = time::Instant::now();
        let first = granted(gate.request(&node(1), Class::Dialed, 5, now));
        assert!(matches!(gate.request(&node(2), Class::Dialed, 5, now), Admit::Busy), "a second poll finds it busy and waits for the next tick");
        drop(first);
        assert!(matches!(gate.request(&node(2), Class::Dialed, 5, now), Admit::Granted(_)), "the gate is free again when the sync ends");
    }

    fn node(b: u8) -> NodeId {
        NodeId::try_from([b; NodeId::byte_size()].as_slice()).unwrap()
    }

    /// Story 20.16 (DW-617): the branch `outbound || forced.contains(peer)`. A peer the operator NAMED (`force_sync_peers`, now also pinned) counts as dialled
    /// even when its connection is inbound: it is served at once as a dialed claimant, while an inbound peer that was not named waits for its seasoning as a
    /// stranger does. With the `forced.contains(peer)` half deleted the named peer reads as a stranger and the first assertion fails.
    #[tokio::test]
    async fn story_20_16_dw_617_a_named_peer_counts_as_dialled_even_on_an_inbound_connection() {
        let now = time::Instant::now();
        let (named, other) = (node(1), node(2));
        let heavier = theirs(2, Some(101));
        let ours = ours(1, Some(100));
        let list: HashSet<NodeId> = [named.clone()].into_iter().collect();

        // the named peer, inbound: a dialed claimant, served on its first poll
        let gate = new_gate();
        let d = decide(&list, &named, false, &heavier, &ours, &gate, now);
        assert!(matches!(d, Decision::Sync(_)), "a named peer is served at once, whichever way it connected");
        drop(d);
        assert_eq!(gate.class_of(&named, true), Class::Dialed);

        // the control: with nobody named, an inbound peer is a stranger and waits out its seasoning
        let gate = new_gate();
        let none: HashSet<NodeId> = HashSet::new();
        assert!(matches!(decide(&none, &other, false, &heavier, &ours, &gate, now), Decision::GateBusy), "an unnamed inbound peer is seasoned first");
        // and a named peer's inbound connection is not treated worse than a peer this node dialled
        let gate = new_gate();
        assert!(matches!(decide(&none, &other, true, &heavier, &ours, &gate, now), Decision::Sync(_)), "an outbound peer is served at once");
    }

    /// **Story 20.25 (alert 4's counter):** a poll the gate turns away moves `sync.gate_busy` by one, and nothing else of the drop table moves.
    #[tokio::test]
    async fn story_20_25_a_poll_turned_away_by_the_gate_is_counted() {
        let _turn = crate::drop_counters::counter_turn();
        use crate::drop_counters::{count, DropReason};
        let gate = new_gate();
        let now = time::Instant::now();
        let (holder, waiter) = (node(1), node(2));
        let none: HashSet<NodeId> = HashSet::new();
        let heavier = theirs(2, Some(101));
        let ours = ours(1, Some(100));
        let held = decide(&none, &holder, true, &heavier, &ours, &gate, now);
        assert!(matches!(held, Decision::Sync(_)));
        let (busy, ceiling) = (count(DropReason::SyncGateBusy), count(DropReason::SyncCeiling));
        match decide(&none, &waiter, true, &heavier, &ours, &gate, now) {
            Decision::GateBusy => note_gate_busy(&waiter),
            _ => panic!("the gate is held, so the second claimant is turned away"),
        }
        assert_eq!((count(DropReason::SyncGateBusy) - busy, count(DropReason::SyncCeiling) - ceiling), (1, 0));
        assert_eq!(DropReason::SyncGateBusy.kind(), crate::drop_counters::Kind::Deferral);
    }

    #[tokio::test]
    async fn agc_peer_sync_decide_starts_a_sync_only_for_a_followed_peer_with_a_heavier_claim_and_a_free_gate() {
        let gate = new_gate();
        let now = time::Instant::now();
        let (listed, unlisted) = (node(1), node(2));
        let list: HashSet<NodeId> = [listed.clone()].into_iter().collect();
        let none: HashSet<NodeId> = HashSet::new();
        let heavier = theirs(2, Some(101));
        let ours = ours(1, Some(100));

        // a listed peer with a heavier claim: sync, and it holds the gate
        let d = decide(&list, &listed, false, &heavier, &ours, &gate, now);
        assert!(matches!(d, Decision::Sync(_)));
        assert!(matches!(decide(&list, &listed, false, &heavier, &ours, &gate, now), Decision::GateBusy), "the gate is held by the sync above");
        drop(d);

        // an unlisted peer: never a sync, however heavy its claim
        assert!(matches!(decide(&list, &unlisted, false, &heavier, &ours, &gate, now), Decision::NotFollowed));
        // the empty list follows everyone (an inbound stranger is served after its seasoning)
        drop(gate);
        let gate = new_gate();
        let later = now + Duration::from_secs(2);
        let _ = decide(&none, &unlisted, false, &heavier, &ours, &gate, now);
        assert!(matches!(decide(&none, &unlisted, false, &heavier, &ours, &gate, later), Decision::Sync(_)));
        drop(gate);
        let gate = new_gate();
        // a listed peer whose claim is not above ours: no sync, and the gate was never taken
        for claim in [Some(100), Some(1), Some(0)] {
            let d = decide(&list, &listed, false, &theirs(2, claim), &ours, &gate, now);
            assert!(matches!(d, Decision::Skip(Verdict::NotHeavier)));
            assert!(!gate.is_held(), "a skipped peer took no gate");
        }
        assert!(matches!(decide(&list, &listed, false, &theirs(2, None), &ours, &gate, now), Decision::Skip(Verdict::NoClaim)));
        assert!(matches!(decide(&list, &listed, false, &theirs(1, Some(999)), &ours, &gate, now), Decision::Skip(Verdict::Same)));
    }

    #[tokio::test]
    async fn an_inbound_liar_claiming_u128_max_never_holds_the_gate_while_an_outbound_peer_claims_more_than_us() {
        let gate = new_gate();
        let none: HashSet<NodeId> = HashSet::new();
        let ours = ours(1, Some(100));
        let t0 = time::Instant::now();
        let (liar, dialed) = (node(66), node(7));
        let liar_claim = theirs(9, Some(u128::MAX));
        let honest_claim = theirs(2, Some(101));
        // The stranger answers first, and a free gate is NOT handed to it at once.
        assert!(matches!(decide(&none, &liar, false, &liar_claim, &ours, &gate, t0), Decision::GateBusy));
        // The dialed peer, whose claim only just exceeds ours, is served first, though the stranger claims u128::MAX.
        let t1 = t0 + Duration::from_millis(1500);
        let ticket = match decide(&none, &dialed, true, &honest_claim, &ours, &gate, t1) {
            Decision::Sync(t) => t,
            _ => panic!("the dialed peer must get the gate"),
        };
        assert!(matches!(decide(&none, &liar, false, &liar_claim, &ours, &gate, t1), Decision::GateBusy), "the gate is held");
        // Two waiters while it was held: a stranger and a second dialed peer. The gate is free now and the stranger asks first.
        let d2 = node(8);
        let t2 = t1 + Duration::from_secs(1);
        assert!(matches!(decide(&none, &d2, true, &honest_claim, &ours, &gate, t2), Decision::GateBusy), "registered while held");
        drop(ticket);
        assert!(matches!(decide(&none, &liar, false, &liar_claim, &ours, &gate, t2), Decision::GateBusy), "a dialed peer is ahead of it");
        assert!(matches!(decide(&none, &d2, true, &honest_claim, &ours, &gate, t2), Decision::Sync(_)));
    }

    #[tokio::test]
    async fn a_heavier_claim_cannot_preempt_a_sync_delivering_verified_headers() {
        let gate = new_gate();
        let now = time::Instant::now();
        let holder = granted(gate.request(&node(1), Class::Dialed, 101, now));
        gate.shared().proven.record(node(2).as_bytes());
        holder.lease().progress.store(1, std::sync::atomic::Ordering::SeqCst);
        for claim in [102u128, u128::MAX] {
            let c = gate.class_of(&node(2), false);
            assert_eq!(c, Class::Proven);
            assert!(matches!(gate.request(&node(2), c, claim, now), Admit::Busy), "a verified header is never pre-empted");
        }
        assert!(matches!(gate.request(&node(3), Class::Inbound, u128::MAX, now), Admit::Busy));
    }

    #[tokio::test]
    async fn a_proven_peer_preempts_before_the_first_verified_header() {
        let gate = new_gate();
        let now = time::Instant::now();
        let holder = granted(gate.request(&node(1), Class::Dialed, 101, now));
        let cancelled = holder.lease().cancel.clone();
        // a dialed peer cannot take it, nor a stranger
        assert!(matches!(gate.request(&node(3), Class::Dialed, u128::MAX, now), Admit::Busy));
        gate.shared().proven.record(node(2).as_bytes());
        let c = gate.class_of(&node(2), false);
        let new = granted(gate.request(&node(2), c, 101, now));
        time::timeout(Duration::from_millis(10), cancelled.notified()).await.expect("the holder was told to stop");
        // the pre-empted holder's drop does not release the new holder's gate
        drop(holder);
        assert!(gate.is_held());
        drop(new);
        assert!(!gate.is_held());
    }
}

#[cfg(test)]
mod session_reuse_tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use super::*;

    #[derive(Clone)]
    struct FakeClient(Arc<AtomicBool>);
    impl tari_comms::protocol::rpc::RpcPoolClient for FakeClient {
        fn is_connected(&self) -> bool {
            self.0.load(Ordering::SeqCst)
        }
    }

    /// Story 18.7, S5: a poll loop opens ONE session per peer and reuses it; a dead session is replaced by exactly one new one.
    #[tokio::test]
    async fn a_poll_loop_reuses_one_session_and_replaces_a_dead_one_once() {
        let cache: Arc<Mutex<std::collections::HashMap<NodeId, FakeClient>>> = Arc::default();
        let peer = NodeId::default();
        let opens = AtomicUsize::new(0);
        let alive = Arc::new(AtomicBool::new(true));
        let polls = 50;
        for _ in 0..polls {
            let c = reuse_or_open(&cache, &peer, || async {
                opens.fetch_add(1, Ordering::SeqCst);
                Ok::<_, ()>(FakeClient(alive.clone()))
            })
            .await
            .unwrap();
            assert!(c.is_connected_for_test());
        }
        assert_eq!(opens.load(Ordering::SeqCst), 1, "{polls} polls, one session");
        // The server closed it (idle timeout, cull): the next poll opens exactly one new session and the rest reuse it.
        alive.store(false, Ordering::SeqCst);
        let fresh = Arc::new(AtomicBool::new(true));
        for _ in 0..polls {
            reuse_or_open(&cache, &peer, || async {
                opens.fetch_add(1, Ordering::SeqCst);
                Ok::<_, ()>(FakeClient(fresh.clone()))
            })
            .await
            .unwrap();
        }
        assert_eq!(opens.load(Ordering::SeqCst), 2);
    }

    impl FakeClient {
        fn is_connected_for_test(&self) -> bool {
            tari_comms::protocol::rpc::RpcPoolClient::is_connected(self)
        }
    }
}
