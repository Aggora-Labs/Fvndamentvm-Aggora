// Copyright 2026. The AggoraCoin Project
//
// Story 2.6j (D-105): the server side of `t/agcsync/1`. Reads ONLY through the `ChainModelDriver` (bytes out) and never touches
// the legacy `AsyncBlockchainDb`. Every driver call BLOCKS until the model's thread answers (DW-235), so each one runs under
// `spawn_blocking`: an async worker is never parked behind a long apply.
use std::{collections::{HashMap, HashSet}, sync::{Arc, Mutex}, time::Instant};

use log::*;
use tari_common_types::types::FixedHash;
use tari_comms::{
    protocol::rpc::{Request, Response, RpcStatus, SessionOrigin, Streaming},
    utils,
};
use tokio::{sync::mpsc, task};

use super::{
    encode_work,
    pieces::{chunk_piece, start_piece, AgcPiecesServer, AgcPiecesService, BLOCK_PIECE_BYTES},
    pruned_below_message,
    too_large_for_one_message_message,
    AgcSyncServer,
    AgcSyncService,
    MAX_AGC_FIND_POINTS,
    MAX_AGC_SYNC_BLOCKS,
    MAX_AGC_SYNC_HEADERS,
    MAX_AGC_SYNC_RESPONSE_BYTES,
};
use crate::{
    agc_service::{
        ban_policy::{BanPolicy, FaultClass},
        item_relay::{
            max_wire_bytes,
            KIND_AWARD,
            KIND_CANCEL,
            KIND_FOUNDATION,
            KIND_TERM_CHUNK,
            KIND_TERM_REKEY,
            KIND_TWO_INPUT_PAYMENT,
            KIND_TERM_SEAL,
            KIND_PAYMENT,
            KIND_STAGE_ACTION,
            OUTCOME_ACCEPTED,
            OUTCOME_BANNED,
            OUTCOME_BUSY,
            OUTCOME_REFUSED,
            PUSH_ADDED,
            PUSH_ALREADY_KNOWN,
            PUSH_NEEDS_PAYMENTS,
            PUSH_NEEDS_SYNC,
            PUSH_REFUSED,
            PUSH_TOO_OLD,
        },
        junk_defence::{
            GENERAL_BURST,
            GENERAL_REFILL_PER_SEC,
            GRADUATION_VALID,
            NEW_PEER_BURST,
            NEW_PEER_REFILL_PER_SEC,
            VERIFY_COST_TWO_INPUT_US,
            VERIFY_COST_US,
        },
        nonce_seed,
        serve_fetch,
        AgcCompactBlock,
        AnnouncedBlock,
        FetchByShortIds,
        FetchedPayments,
        PoolLookup,
        RebuildContext,
        RebuildPlan,
        RelayError,
        ShortId,
        ShortIdKey,
    },
    base_node::comms_interface::{AgcAnnounceError, AgcAnnounceHandler, AgcAnnounceOutcome, HeaderClass},
    base_node::sync::agc_sync::push_slots::{
        FetchWindows,
        FreePush,
        FreePushes,
        HeaderWindows,
        ProofCharge,
        ProofOutcome,
        PushRefusalKind,
        PushRefusals,
        PushSlot,
        PushSlots,
        RelaySlots,
        ServingBudget,
        ServingKind,
        ServingRefusal,
        ServingStream,
        StreamPace,
        StreamSession,
        StreamSessions,
        SessionRefusal,
        StrangerProofs,
        FREE_PUSH_WINDOW,
        ITEM_BAD_SIGNATURES_PER_RANGE,
        STREAM_IDLE_LIMIT,
        DECODE_WEIGHT,
        FETCH_HIT_UNIT_BYTES,
    },
    blocks::agc_block::AgcBlock,
    chain_storage::{
        agc_selector::HELD_BESIDE_REASON,
        chain_model_driver::{ChainModelDriver, DriverError, DrivenItemKind, PaymentSubmitError},
    },
    proto,
    proto::base_node::{
        AgcAnnouncementMessage,
        AgcBlockPiece,
        AgcBlockPiecesRequest,
        AgcFetchPaymentsRequest,
        AgcFetchPaymentsResponse,
        AgcFindChainSplitRequest,
        AgcFindChainSplitResponse,
        AgcPushBlockRequest,
        AgcPushBlockResponse,
        AgcPushCompactRequest,
        AgcPushCompactResponse,
        AgcRelayItemRequest,
        AgcRelayItemResponse,
        AgcSyncBlocksRequest,
        AgcSyncHeadersRequest,
        AgcTipResponse,
    },
    validation::payment::{AnyPayment, MempoolRejectReason, RejectReason},
};

const LOG_TARGET: &str = "c::base_node::agc_sync_rpc";

/// **Story 16.16 (DW-519): how many announced blocks' indexes a fetch keeps.** Four: an honest receiver asks one block at a time (two rounds), and a
/// peer alternating between two blocks (the DW-519 shape) is then served from memory. A reorg that changes the hash at a height is still a MISS (the key
/// is `(height, hash)`), so a swapped block is never served from the cache.
pub const FETCH_CACHE_SLOTS: usize = 4;
/// **Story 16.16 (I-10): the most block bytes the fetch cache holds at once.** A block can be as large as `BLOCK_CEILING_BYTES`, so the slots alone would
/// allow four of them; the oldest entries are dropped until the rest fit this (one block at the ceiling always does).
pub const FETCH_CACHE_BYTES: u64 = phase1_math::BLOCK_CEILING_BYTES as u64;

/// **Story 16.16:** the response-header overhead of an RPC frame, pinned from `tari_comms::protocol::rpc` (`max_response_payload_size`, a private
/// `const fn`: 4 one-byte field ids, 3 `u32` varints of 5 bytes and the payload's length varint of 5 bytes = 24).
pub const RPC_RESPONSE_HEADER_BYTES: usize = 4 + 4 * 5;
/// **Story 16.16:** the most bytes one fetch answer's payload may take: a whole frame less the header. Never a truncated answer that looks complete:
/// an answer that would exceed it is refused by name. ⛔ Not a transport change: `RPC_MAX_FRAME_SIZE` is untouched (Story 16.25 owns a block above one message, DW-553: it is sent in pieces by `t/agcsync/2`; a fetch answer stays one frame).
pub const FETCH_RESPONSE_CAP_BYTES: usize = tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE - RPC_RESPONSE_HEADER_BYTES;

// Story 9.9: how many relayed items may be in admission at once. Story 12.4 (DW-385): now per peer with a node-wide ceiling, and DW-2404:
// with slots kept for the peers this node chose (`push_slots.rs`); a peer that finds none free is told `busy` (not a verdict, so the sender
// offers the item again), and the junk budget stands behind it (JR-9).

// Story 9.10: how many pushed blocks may be in judgement at once. Story 12.2: now per peer with a node-wide ceiling, and a refused
// push is recorded against its sender (`push_slots.rs`).

/// ⭐ **Story 4.7 (DW-517, DW-518): the live pool, read through the driver** (`ChainModelDriver::pooled_by_short_ids`: ONE host command for a whole batch of
/// ids, answered with clones). The pool is owned by the host thread and is not `Send`, so this is the only way to read it, and it holds no lock and
/// no host command after it returns. Blocks until the host answers: call it from `spawn_blocking`.
pub struct DriverPool {
    driver: Arc<dyn ChainModelDriver>,
}

impl DriverPool {
    pub fn new(driver: Arc<dyn ChainModelDriver>) -> Self {
        Self { driver }
    }
}

impl PoolLookup for DriverPool {
    fn held(&self, network: tari_common::configuration::Network, key: &ShortIdKey, wanted: &[ShortId]) -> Result<HashMap<ShortId, Vec<AnyPayment>>, RelayError> {
        let pooled = self
            .driver
            .pooled_by_short_ids(network, key.header_hash, key.nonce, wanted.to_vec())
            .map_err(|e| RelayError::Pool(e.to_string()))?;
        Ok(pooled.held.into_iter().collect())
    }
}

/// **Story 16.16 (DW-519): the blocks a fetch was served from**, keyed by height AND hash (a reorg can change the block at a height), so a block's payments are
/// indexed once and not once per request (`AnnouncedBlock`). It was ONE slot, which a peer alternating between two heights defeated (a whole-block read and
/// re-index per tiny request: an I-10 amplification). Now at most [`FETCH_CACHE_SLOTS`] blocks and [`FETCH_CACHE_BYTES`] of block bytes, least recently
/// used dropped first (the newest entry always stays, so one block at the ceiling is cached whole).
struct FetchCache<T = AnnouncedBlock> {
    /// Oldest use first: `(height, hash, index, bytes read)`.
    entries: std::collections::VecDeque<(u64, FixedHash, Arc<T>, u64)>,
    /// The byte bound ([`FETCH_CACHE_BYTES`]; lowered only by a test, through `with_fetch_cache_bytes`).
    max_bytes: u64,
}

// (generic over the cached value only so a test can drive the eviction rules with a stand-in; the node's one use is `AnnouncedBlock`)
impl<T> Default for FetchCache<T> {
    fn default() -> Self {
        Self { entries: std::collections::VecDeque::new(), max_bytes: FETCH_CACHE_BYTES }
    }
}

impl<T> FetchCache<T> {
    fn with_max_bytes(max_bytes: u64) -> Self {
        Self { entries: std::collections::VecDeque::new(), max_bytes }
    }

    /// The index of the block `(height, hash)`, marking it the most recently used.
    fn get(&mut self, height: u64, hash: &FixedHash) -> Option<Arc<T>> {
        let at = self.entries.iter().position(|(h, x, _, _)| *h == height && x == hash)?;
        let entry = self.entries.remove(at)?;
        let block = entry.2.clone();
        self.entries.push_back(entry);
        Some(block)
    }

    /// Keeps `block` (read as `bytes` bytes) as the most recently used, dropping the least recently used until the slots and the byte bound hold.
    fn put(&mut self, height: u64, hash: FixedHash, block: Arc<T>, bytes: u64) {
        self.entries.retain(|(h, x, _, _)| !(*h == height && *x == hash));
        self.entries.push_back((height, hash, block, bytes));
        while self.entries.len() > FETCH_CACHE_SLOTS ||
            (self.entries.len() > 1 && self.entries.iter().map(|e| e.3).sum::<u64>() > self.max_bytes)
        {
            self.entries.pop_front();
        }
    }
}

type AnnouncedCache = Arc<Mutex<FetchCache>>;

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
/// The admitted payments after which a stranger is not held to that share: the pool's own count for its reserved half.
const STRANGER_HISTORY: u32 = GRADUATION_VALID;

/// The strangers' share, from the pool's numbers.
pub(super) fn stranger_proofs() -> StrangerProofs {
    StrangerProofs::new(STRANGER_PROOFS_PER_SEC, STRANGER_PROOF_BURST, STRANGER_HISTORY)
}

/// **Story 16.25:** cloning the service shares every piece of its state (the driver, the sessions, the bans, the windows, the fetch cache: all
/// `Arc`s), so the version-2 service ([`AgcPiecesRpcService`]) is the SAME service seen through another trait, never a second copy of it.
#[derive(Clone)]
pub struct AgcSyncRpcService {
    /// `None` when the node runs the legacy model (flag FALSE): every method then answers `not_implemented` (D-105 §2).
    driver: Option<Arc<dyn ChainModelDriver>>,
    /// The most block bytes one `sync_agc_blocks` response carries (`MAX_AGC_SYNC_RESPONSE_BYTES`; lowered only by a test).
    response_budget: u64,
    /// ⭐ **Story 4.7:** this node's secret for the nonce a block is announced under (`nonce_seed`): random per process, so a peer cannot choose or
    /// predict a nonce, and a block is announced under the same one every time (a fetch derives it again).
    relay_secret: u64,
    announced: AnnouncedCache,
    /// **Story 9.10:** the network the announce handler hashes headers for. `None`: method 8 answers `not_implemented`.
    network: Option<tari_common::configuration::Network>,
    /// **Story 12.2:** the push slots, per peer with a node-wide ceiling (was one process-wide counter).
    push_slots: Arc<PushSlots>,
    /// **Story 20.12a:** the pushes that added nothing, per address range.
    free_pushes: Arc<FreePushes>,
    /// **Story 20.12a:** the peers the operator named (`pinned_peers`, `force_sync_peers`; node id bytes): chosen by this node whichever way they connected.
    chosen_peers: Arc<HashSet<Vec<u8>>>,
    /// **Story 27.8:** `force_sync_peers` is set, so only a named pusher takes the chosen share of RandomX builds: the sync poll asks those peers
    /// alone, and a push must not let in a peer it keeps out.
    only_named_build_share: bool,
    /// **Story 12.2 (`map-network.md` O10):** the pushes this node refused, per sender: the input Story 12.4 acts on.
    push_refusals: Arc<PushRefusals>,
    /// **Story 12.3:** the open header/block streams, one per peer (upstream's exclusive-session rule).
    sessions: Arc<StreamSessions>,
    /// **Story 18.8 (DW-947):** how long a stream waits for its requester to take one item before it gives up its places ([`STREAM_IDLE_LIMIT`]; a test sets less).
    stream_idle_limit: std::time::Duration,
    /// **Story 12.22 (DW-573):** the header-read budget, per peer over a window (the block streams do not draw on it).
    header_windows: Arc<HeaderWindows>,
    /// **Story 16.16 (DW-519):** the fetch path's work and byte budget, per peer over a window.
    fetch_windows: Arc<FetchWindows>,
    /// **Story 16.16:** the most bytes one `fetch_agc_payments` answer may carry (a frame's payload; lowered only by a test).
    fetch_response_cap: usize,
    /// **Story 12.4 (DW-385):** the relay slots, per peer with a node-wide ceiling (was one process-wide semaphore).
    relay_slots: Arc<RelaySlots>,
    /// What strangers' payments with a bad proof may take of the junk budget, together and by address range.
    stranger_proofs: Arc<StrangerProofs>,
    /// Items with a wrong signature, counted per address range ([`ITEM_BAD_SIGNATURES_PER_RANGE`]).
    bad_item_signatures: Arc<FreePushes>,
    /// **Story 12.4:** the ban policy (the driver's own, so the junk defence and this service share one ledger). `None` for a driver that
    /// keeps none: nobody is banned or refused for a ban.
    bans: Option<Arc<BanPolicy>>,
    /// **Story 16.25 (T3): the most bytes of one block's PROTOBUF form that version 1 sends as one stream item** (`FETCH_RESPONSE_CAP_BYTES`: a
    /// frame's payload; lowered only by a test, or on LocalNet by the `localnet-small-sync-message` feature). A block above it is refused by name.
    one_message_limit: usize,
    /// **Story 16.25 (T2):** the most bytes of one CHUNK version 2 sends (`BLOCK_PIECE_BYTES`; lowered only by a test, or on LocalNet by the feature).
    piece_bytes: usize,
    /// **Story 15.3 (DW-633, I-10): the ONE node-wide serving budget** every stream and fetch read draws on, whoever asks and under however many node ids.
    serving: Arc<ServingBudget>,
    /// **Story 15.3:** the clock the serving budget reads (virtual in a test, `Instant::now` on a node).
    clock: Arc<dyn Fn() -> Instant + Send + Sync>,
}

/// A stream's holds: the peer's own session (Story 12.3) and its place under the node-wide cap (Story 15.3). Both free on drop.
pub struct StreamHold {
    session: StreamSession,
    _place: ServingStream,
}

/// The same, with the network method 8 hashes headers for (Story 9.10). The node uses this one.
pub fn create_agc_sync_rpc_service_for(
    driver: Option<Arc<dyn ChainModelDriver>>,
    network: tari_common::configuration::Network,
) -> AgcSyncServer<AgcSyncRpcService> {
    AgcSyncServer::new(live_service(driver, network))
}

/// ⭐ **The service as the node builds it** (Story 4.7, DW-517). A fetch is answered from the named block alone (Story 22.17); the host's pool is read only
/// by the RECEIVE side's rebuild ([`DriverPool`], method 9).
pub fn live_service(driver: Option<Arc<dyn ChainModelDriver>>, network: tari_common::configuration::Network) -> AgcSyncRpcService {
    AgcSyncRpcService::new(driver).with_network(network)
}

/// **Story 20.12a:** the service both of the node's protocols share. `chosen_peers` is the operator's pinned and `force_sync_peers` peers, for the
/// reserved push slot and (Story 20.12b) the reserved stream places and serving bytes. **Story 27.8:** the chain model is told who they are, and
/// `force_sync_set` says that `force_sync_peers` is not empty.
pub(super) fn node_service(
    driver: Option<Arc<dyn ChainModelDriver>>,
    network: tari_common::configuration::Network,
    chosen_peers: Vec<Vec<u8>>,
    force_sync_set: bool,
) -> AgcSyncRpcService {
    if let Some(d) = &driver {
        if let Err(e) = d.set_named_peers(chosen_peers.clone()) {
            warn!(target: LOG_TARGET, "the chain model was not told the named peers, so no key build is kept for them until a restart: {e}");
        }
    }
    let mut service = live_service(driver, network).with_chosen_peers(chosen_peers);
    service.only_named_build_share = force_sync_set;
    service
}

/// **Story 16.25: both protocols over ONE service's state**: `t/agcsync/1` and `t/agcsync/2`, the node registers both. The second is the same
/// service seen through its own trait (a clone shares every `Arc`).
pub fn create_agc_sync_rpc_services_for(
    driver: Option<Arc<dyn ChainModelDriver>>,
    network: tari_common::configuration::Network,
    chosen_peers: Vec<Vec<u8>>,
    force_sync_set: bool,
) -> (AgcSyncServer<AgcSyncRpcService>, AgcPiecesServer<AgcPiecesRpcService>) {
    let service = node_service(driver, network, chosen_peers, force_sync_set);
    let mut pieces = service.pieces_service();
    // Only a LocalNet leg's build can switch it off (`pieces_service_enabled`); every other node serves it.
    pieces.enabled = super::pieces::pieces_service_enabled();
    (AgcSyncServer::new(service), AgcPiecesServer::new(pieces))
}

/// The service, for the node's RPC server. Pass the driver slot's content: `None` on every network today.
pub fn create_agc_sync_rpc_service(driver: Option<Arc<dyn ChainModelDriver>>) -> AgcSyncServer<AgcSyncRpcService> {
    AgcSyncServer::new(AgcSyncRpcService::new(driver))
}

impl AgcSyncRpcService {
    pub fn new(driver: Option<Arc<dyn ChainModelDriver>>) -> Self {
        let bans = driver.as_ref().and_then(|d| d.ban_policy());
        Self {
            driver,
            bans,
            relay_slots: Arc::new(RelaySlots::for_relay()),
            stranger_proofs: Arc::new(stranger_proofs()),
            bad_item_signatures: Arc::new(FreePushes::with_limits(FREE_PUSH_WINDOW, ITEM_BAD_SIGNATURES_PER_RANGE)),
            response_budget: MAX_AGC_SYNC_RESPONSE_BYTES,
            relay_secret: rand::random(),
            announced: Arc::new(Mutex::new(FetchCache::default())),
            network: None,
            push_slots: Arc::new(PushSlots::default()),
            free_pushes: Arc::new(FreePushes::default()),
            chosen_peers: Arc::new(HashSet::new()),
            only_named_build_share: false,
            push_refusals: Arc::new(PushRefusals::default()),
            sessions: Arc::new(StreamSessions::for_service()),
            stream_idle_limit: STREAM_IDLE_LIMIT,
            header_windows: Arc::new(HeaderWindows::default()),
            fetch_windows: Arc::new(FetchWindows::default()),
            fetch_response_cap: FETCH_RESPONSE_CAP_BYTES,
            one_message_limit: FETCH_RESPONSE_CAP_BYTES,
            piece_bytes: BLOCK_PIECE_BYTES,
            serving: Arc::new(ServingBudget::default()),
            clock: Arc::new(Instant::now),
        }
    }

    /// **Story 18.8 (tests): a shorter idle limit**, so a test does not wait a minute. Never zero.
    pub fn with_stream_idle_limit(mut self, limit: std::time::Duration) -> Self {
        self.stream_idle_limit = limit.max(std::time::Duration::from_millis(1));
        self
    }

    /// **Story 16.25 (T2): the version-2 service**, sharing this service's driver, stream sessions, bans and response budget.
    pub fn pieces_service(&self) -> AgcPiecesRpcService {
        AgcPiecesRpcService { inner: self.clone(), enabled: true }
    }

    /// **Story 16.25 (tests): a smaller CHUNK**, so a test block of a few KB is several pieces. Never above `BLOCK_PIECE_BYTES`, never zero.
    pub fn with_piece_bytes(mut self, bytes: usize) -> Self {
        self.piece_bytes = bytes.clamp(1, BLOCK_PIECE_BYTES);
        self
    }

    /// **Story 16.25 (tests): a smaller "one message" limit for version 1**, so a block over it is refused by name without a block of several MiB.
    pub fn with_one_message_limit(mut self, bytes: usize) -> Self {
        self.one_message_limit = bytes;
        self
    }

    /// **Story 4.8 (D-826 §1 (i)):** the "one message" limit this service serves version 1 with (the real frame's payload unless lowered).
    pub fn one_message_limit(&self) -> usize {
        self.one_message_limit
    }

    /// **Story 4.8:** the CHUNK size this service serves version 2 with (the real [`BLOCK_PIECE_BYTES`] unless lowered).
    pub fn piece_bytes(&self) -> usize {
        self.piece_bytes
    }

    /// **Story 12.4:** the relay slots (shared; tests hold some to show a peer cannot take them all).
    pub fn relay_slots(&self) -> Arc<RelaySlots> {
        self.relay_slots.clone()
    }

    /// **Story 12.4:** the ban policy this service consults (and reports to).
    pub fn ban_policy(&self) -> Option<Arc<BanPolicy>> {
        self.bans.clone()
    }

    /// **Story 12.4:** is `peer` banned? A banned peer is refused before any work is done for it.
    pub(super) fn is_banned(&self, peer: &[u8]) -> bool {
        self.bans.as_ref().is_some_and(|b| b.is_banned(peer))
    }

    /// **Story 12.4:** report a fault of `class` against `peer`, if there is a policy to hear it.
    fn report(&self, peer: &[u8], class: FaultClass) {
        if let Some(b) = &self.bans {
            b.report(peer, class);
        }
    }

    /// **Story 12.3:** the stream sessions (shared; tests read how many are open).
    pub fn stream_sessions(&self) -> Arc<StreamSessions> {
        self.sessions.clone()
    }

    /// **Story 15.3:** the node-wide serving budget (shared; tests read it).
    pub fn serving_budget(&self) -> Arc<ServingBudget> {
        self.serving.clone()
    }

    /// **Story 15.3:** a different node-wide serving budget (window, bytes a window, open streams), so a test can cross it. `u64::MAX` is unlimited.
    pub fn with_serving_budget(mut self, window: std::time::Duration, bytes: u64, max_streams: usize) -> Self {
        let now = (self.clock)();
        self.serving = Arc::new(ServingBudget::starting_at(window, bytes, max_streams, now));
        self
    }

    /// **Story 15.3:** the clock the serving budget reads, so a test uses virtual time and never sleeps. Set it BEFORE `with_serving_budget`.
    pub fn with_serving_clock(mut self, clock: Arc<dyn Fn() -> Instant + Send + Sync>) -> Self {
        self.clock = clock;
        self
    }

    fn now(&self) -> Instant {
        (self.clock)()
    }

    /// **Story 15.3: "retry later" for the budget.** `general`, like the header window's: a requester files it as `Transport` (no score, no ban, no credit).
    /// Writes the rate-limited `AGC_SERVE_BUDGET_SPENT` line with the counters.
    fn budget_refusal(&self, why: &str) -> RpcStatus {
        // `try_open_stream` has already counted this refusal: counting it here too would double it in the log line.
        log_serving_spent(&self.serving, self.now(), why);
        RpcStatus::general("this node's serving budget is spent; retry later")
    }

    /// **Story 12.3:** this peer's stream session, or `forbidden` if it already has one open (the second of two concurrent streams). ⭐ Story 15.3: then a
    /// place under the node-wide budget, or "retry later"; a ban or a session refusal comes first and costs the budget nothing.
    ///
    /// ⭐ **Story 18.8 (DW-947): and a place under its SOURCE bucket's cap** (`source`: the per-address bucket of Story 18.7, read from the connection; `None` for a priority
    /// peer, a loopback or exempt source). A free node id costs nothing; an address does.
    ///
    /// ⭐ **Story 20.12b (DW-1142):** a `chosen` peer ([`Self::is_chosen`]) may take the places and bytes kept back, and is not counted by address.
    /// Of the strangers' places, the last half is for networks that hold none ([`ServingBudget::open_places`]); any other network is told "retry later".
    pub(super) fn open_session(
        &self,
        request_peer: &[u8],
        source: Option<std::net::IpAddr>,
        kind: ServingKind,
        chosen: bool,
    ) -> Result<StreamHold, RpcStatus> {
        if self.is_banned(request_peer) {
            return Err(RpcStatus::forbidden("this peer is banned for a while"));
        }
        let session = self
            .sessions
            .try_open_within(request_peer, source.filter(|_| !chosen), self.serving.open_places(), Instant::now())
            .map_err(|why| match why {
                SessionRefusal::ShareOpen => {
                    RpcStatus::forbidden("this peer (or its address) already has its share of sync streams open; one at a time")
                },
                // the peer did nothing wrong and may ask again soon, as when every place is taken
                SessionRefusal::NetworkWaits => {
                    self.serving.note_refusal();
                    self.budget_refusal("no place left for this network")
                },
            })?;
        let place = self.serving.try_open_stream_for(kind, chosen, self.now()).map_err(|why| {
            self.budget_refusal(match why {
                ServingRefusal::Spent => "bytes spent",
                ServingRefusal::TooManyStreams => "streams full",
            })
        })?;
        Ok(StreamHold { session, _place: place })
    }

    /// **Story 20.12b: did this node choose the peer, for the reserved share of its serving?** The RPC server's priority (it dialled the peer and the
    /// peer answered, or the peer is in the proven ledger within the per-range limit) or the operator's own list. Never anything the peer says.
    fn is_chosen(&self, peer: &[u8], priority: bool) -> bool {
        priority || self.chosen_peers.contains(peer)
    }

    /// **Story 12.2:** the ledger of refused pushes (shared: the node hands it to whatever acts on it, Story 12.4).
    pub fn push_refusals(&self) -> Arc<PushRefusals> {
        self.push_refusals.clone()
    }

    /// **Story 12.2:** the push slots (shared; tests hold some to show a peer cannot take them all).
    pub fn push_slots(&self) -> Arc<PushSlots> {
        self.push_slots.clone()
    }

    /// **Story 20.12a:** the peers the operator named (`pinned_peers`, `force_sync_peers`): they count as chosen for the push slots and the streams.
    pub fn with_chosen_peers(mut self, peers: Vec<Vec<u8>>) -> Self {
        self.chosen_peers = Arc::new(peers.into_iter().collect());
        self
    }

    /// **Story 20.12a:** a different per-range window for unproductive pushes (length and count), so a test can cross it. Its clock is
    /// the serving clock ([`Self::with_serving_clock`]).
    pub fn with_free_push_window(mut self, length: std::time::Duration, budget: u32) -> Self {
        self.free_pushes = Arc::new(FreePushes::with_limits(length, budget));
        self
    }

    /// **Story 9.10:** the network this node's block hashes are taken for, which method 8 (`push_agc_block`) needs.
    pub fn with_network(mut self, network: tari_common::configuration::Network) -> Self {
        self.network = Some(network);
        // Story 16.25 (T8), re-armed by Story 4.8 (D-826 §1 (i)): a LocalNet node built with `localnet-small-sync-message` AND started with
        // AGC_LOCALNET_ONE_MESSAGE_LIMIT serves "one message" at that many bytes (and the real piece size unless AGC_LOCALNET_PIECE_BYTES lowers it),
        // so a block above it is refused whole and crosses `t/agcsync/2` in pieces. ONLY this read moves: the push gate (`agc_node`'s
        // `push_fits_one_frame`) and the fetch answer cap read the real frame. A feature build without the variable serves with the real limits. Any
        // other network with the feature is refused before a database opens (`check_start_network`); the guard stays in case something builds a
        // service without that check.
        if network == tari_common::configuration::Network::LocalNet {
            if let Some((limit, piece)) = super::pieces::active_small_sync_limits() {
                #[cfg(feature = "localnet-small-sync-message")]
                log::warn!(
                    target: LOG_TARGET,
                    "{} one message is {limit} bytes and a piece {piece} bytes on this LocalNet node ({}); the push gate reads the real frame",
                    super::pieces::LOCALNET_SMALL_SYNC_MARKER,
                    super::pieces::ONE_MESSAGE_LIMIT_ENV
                );
                self.one_message_limit = limit;
                self.piece_bytes = piece;
            }
        }
        self
    }

    /// **Story 12.22:** a different header-read window (length and bytes), so a test can cross it.
    pub fn with_header_window(mut self, length: std::time::Duration, bytes: u64) -> Self {
        self.header_windows = Arc::new(HeaderWindows::with_limits(length, bytes));
        self
    }

    /// **Story 12.22:** the header windows (shared; tests read them).
    pub fn header_windows(&self) -> Arc<HeaderWindows> {
        self.header_windows.clone()
    }

    /// **Story 16.16:** a different fetch window (length, bytes, requests), so a test can cross it.
    pub fn with_fetch_window(mut self, length: std::time::Duration, bytes: u64, requests: u64) -> Self {
        self.fetch_windows = Arc::new(FetchWindows::with_limits(length, bytes, requests));
        self
    }

    /// **Story 16.16:** the fetch windows (shared; tests read them).
    pub fn fetch_windows(&self) -> Arc<FetchWindows> {
        self.fetch_windows.clone()
    }

    /// **Story 16.16 (review):** a smaller byte bound for the fetch cache, so a test can show THROUGH THE SERVICE that the bytes a miss read are what the cache
    /// counts (without it, the bound could silently stop being applied and no test would fail).
    pub fn with_fetch_cache_bytes(mut self, bytes: u64) -> Self {
        self.announced = Arc::new(Mutex::new(FetchCache::with_max_bytes(bytes)));
        self
    }

    /// **Story 16.16:** a smaller fetch response cap, so a test can cross it without building a block of several MiB.
    pub fn with_fetch_limits(mut self, response_cap_bytes: usize) -> Self {
        self.fetch_response_cap = response_cap_bytes;
        self
    }

    /// A smaller response budget, so a test can cross it without building 64 MiB of blocks.
    pub fn with_response_budget(mut self, bytes: u64) -> Self {
        self.response_budget = bytes;
        self
    }

    /// ⭐ **Story 4.7 (tests): this node's secret for the nonces it announces blocks under**, so a test can work out the ids a block is announced by.
    pub fn with_relay_secret(mut self, secret: u64) -> Self {
        self.relay_secret = secret;
        self
    }

    /// This node's relay secret (tests derive a block's nonce from it with `nonce_seed`).
    pub fn relay_secret(&self) -> u64 {
        self.relay_secret
    }

    pub(super) fn driver(&self) -> Result<Arc<dyn ChainModelDriver>, RpcStatus> {
        self.driver
            .clone()
            .ok_or_else(|| RpcStatus::not_implemented("this node does not run AGC's chain model"))
    }

    /// Run one blocking driver call off the async executor and hand back ITS result unmapped (a refusal by the model stays a `DriverError::Model`).
    pub(super) async fn drive_raw<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn ChainModelDriver) -> Result<T, DriverError> + Send + 'static,
    ) -> Result<Result<T, DriverError>, RpcStatus> {
        let driver = self.driver()?;
        task::spawn_blocking(move || f(driver.as_ref()))
            .await
            .map_err(|e| RpcStatus::general(&format!("the AGC chain model task failed: {e}")))
    }

    /// Run one blocking driver call off the async executor.
    pub(super) async fn drive<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn ChainModelDriver) -> Result<T, DriverError> + Send + 'static,
    ) -> Result<T, RpcStatus> {
        let driver = self.driver()?;
        task::spawn_blocking(move || f(driver.as_ref()))
            .await
            .map_err(|e| RpcStatus::general(&format!("the AGC chain model task failed: {e}")))?
            .map_err(|e| {
                // The model's own words stay in the log; a peer is told only that this node could not answer.
                warn!(target: LOG_TARGET, "driver call failed while serving a peer: {e}");
                RpcStatus::general("the AGC chain model could not answer")
            })
    }
}

#[tari_comms::async_trait]
impl AgcSyncService for AgcSyncRpcService {
    async fn get_agc_tip(&self, _request: Request<()>) -> Result<Response<AgcTipResponse>, RpcStatus> {
        let (tip, floor) = self.drive(|d| Ok((d.tip_claim()?, d.pruning_floor()?))).await?;
        // Story 6.4: zero says "I hold every block I have applied"; a pruning node says where its whole blocks begin.
        let pruned_below = floor.unwrap_or(0);
        Ok(Response::new(match tip {
            Some((t, work)) => AgcTipResponse {
                has_tip: true,
                height: t.height,
                hash: t.hash.to_vec(),
                claimed_work: work.map(encode_work).unwrap_or_default(),
                pruned_below,
                floor_advertised: true,
            },
            None => AgcTipResponse {
                has_tip: false,
                height: 0,
                hash: Vec::new(),
                claimed_work: Vec::new(),
                pruned_below,
                floor_advertised: true,
            },
        }))
    }

    async fn find_agc_chain_split(
        &self,
        request: Request<AgcFindChainSplitRequest>,
    ) -> Result<Response<AgcFindChainSplitResponse>, RpcStatus> {
        let points = request.into_message().points;
        if points.is_empty() || points.len() > MAX_AGC_FIND_POINTS {
            return Err(RpcStatus::bad_request(&format!(
                "a find request carries 1 to {MAX_AGC_FIND_POINTS} points, it carried {}",
                points.len()
            )));
        }
        if let Some(p) = points.iter().find(|p| p.hash.len() != 32) {
            return Err(RpcStatus::bad_request(&format!(
                "a point's hash must be 32 bytes, the one for height {} is {}",
                p.height,
                p.hash.len()
            )));
        }
        if points.windows(2).any(|w| w[1].height >= w[0].height) {
            return Err(RpcStatus::bad_request(
                "the points must run from the tip downward, heights strictly decreasing",
            ));
        }
        // One blocking call for the whole list, not one hop a point.
        let (found, another_genesis) = self
            .drive(move |d| {
                for (index, p) in points.iter().enumerate() {
                    if d.hash_at(p.height)?.is_some_and(|h| h.as_slice() == p.hash.as_slice()) {
                        return Ok((Some((index as u64, p.height)), false));
                    }
                }
                // Story 28.9: not even the genesis matched: the asking node's chain starts somewhere else.
                let genesis = d.hash_at(0)?;
                let asked = points.last().map(|p| (p.height, p.hash.as_slice()));
                Ok((None, starts_elsewhere(asked, genesis.as_ref().map(|h| h.as_slice()))))
            })
            .await?;
        if another_genesis {
            super::note_other_genesis();
        }
        Ok(Response::new(match found {
            Some((point_index, fork_height)) => AgcFindChainSplitResponse {
                found: true,
                fork_height,
                point_index,
            },
            None => AgcFindChainSplitResponse {
                found: false,
                fork_height: 0,
                point_index: 0,
            },
        }))
    }

    async fn sync_agc_headers(
        &self,
        request: Request<AgcSyncHeadersRequest>,
    ) -> Result<Streaming<proto::core::AgcBlockHeader>, RpcStatus> {
        let peer = tari_utilities::ByteArray::as_bytes(request.context().peer_node_id()).to_vec();
        let source = request.context().source_bucket();
        let chosen = self.is_chosen(&peer, request.context().session_priority());
        // Story 12.4 (O7): a banned peer opens no stream, before anything is read or clamped.
        if self.is_banned(&peer) {
            return Err(RpcStatus::forbidden("this peer is banned for a while"));
        }
        let AgcSyncHeadersRequest { start_height, count } = request.into_message();
        let (start, count) = self.clamp(start_height, count, MAX_AGC_SYNC_HEADERS).await?;
        if count == 0 {
            return Ok(Streaming::empty());
        }
        // Story 15.2 (DW-246): a header below a pruning node's floor is not held (its `pow_data` is gone): the FIRST item is
        // `not_found("pruned below F")`, as for blocks, before the window, a session or any disk read; never an empty stream, no credit.
        let driver = self.driver()?;
        if let Some(refused) = pruned_refusal(&driver, start).await {
            let (tx, rx) = mpsc::channel(1);
            let _ = utils::mpsc::send_all(&tx, vec![Err(refused)]).await;
            return Ok(Streaming::new(rx));
        }
        // Story 12.22 (DW-573): the read budget is the peer's WINDOW's remainder (at most the per-request budget); a spent window is
        // "retry later", before a stream is opened or a block read.
        let window_left = self.header_windows.remaining(&peer, Instant::now());
        if window_left == 0 {
            return Err(RpcStatus::general("this peer's header-read window is spent; retry later"));
        }
        let session = self.open_session(&peer, source, ServingKind::Headers, chosen)?;
        let (tx, rx) = mpsc::channel(count.min(64) as usize);
        let budget = self.response_budget.min(window_left);
        let windows = self.header_windows.clone();
        let serving = self.serving.clone();
        let clock = self.clock.clone();
        let idle = self.stream_idle_limit;
        task::spawn(async move {
            // Story 12.3 (`map-network.md` G11): a header is read out of its whole block, so the READ is metered, as the block streams'
            // is: the stream stops after the header whose block crossed the budget, and the requester asks again from where it stopped.
            let mut pace = StreamPace::new(tx.max_capacity()).of(&session.session);
            let mut session = Some(session);
            let mut read: u64 = 0;
            let end = start.saturating_add(count);
            for height in start..end {
                // The requester has gone: stop reading for nobody.
                if tx.is_closed() {
                    return;
                }
                // Story 15.3: the node-wide budget is spent: nothing delivered yet is "retry later" (never an empty stream), else the stream ends here.
                if serving.remaining_for(ServingKind::Headers, chosen, clock()) == 0 {
                    if read == 0 {
                        serving.note_refusal();
                        log_serving_spent(&serving, clock(), "header stream");
                        drop(session.take());
                        let _ = utils::mpsc::send_all(&tx, vec![Err(spent_status())]).await;
                    }
                    return;
                }
                let d = driver.clone();
                // Story 15.2: a header is served from a whole kept block only; below the floor the record has no `pow_data` and the height is `pruned below F`.
                let item = task::spawn_blocking(move || d.header_bytes_at(height)).await;
                let item = match item {
                    Ok(Ok(Some((bytes, cost)))) => {
                        read = read.saturating_add(cost);
                        windows.charge(&peer, cost, Instant::now());
                        serving.charge_for(ServingKind::Headers, cost, clock());
                        AgcBlock::decode_header(&bytes)
                            .map(|(h, _)| proto::core::AgcBlockHeader::from(&h))
                            .map_err(|e| RpcStatus::general(&format!("a kept header would not decode: {e}")))
                    },
                    Ok(Ok(None)) => Err(not_held_status(&driver, height).await),
                    Ok(Err(e)) => {
                        warn!(target: LOG_TARGET, "serving header {height}: {e}");
                        Err(RpcStatus::general("the AGC chain model could not answer"))
                    },
                    Err(e) => Err(RpcStatus::general(&format!("the AGC chain model task failed: {e}"))),
                };
                let failed = item.is_err();
                let last = failed || read >= budget || height + 1 >= end;
                if last {
                    // The place is freed BEFORE the last item is sent: a requester that has read it may ask for the next range at once.
                    drop(session.take());
                }
                let size = wire_len(&item);
                if !send_or_give_up(&tx, item, size, idle, &mut pace).await || last {
                    return;
                }
            }
        });
        Ok(Streaming::new(rx))
    }

    async fn sync_agc_blocks(
        &self,
        request: Request<AgcSyncBlocksRequest>,
    ) -> Result<Streaming<proto::core::AgcBlock>, RpcStatus> {
        let peer = tari_utilities::ByteArray::as_bytes(request.context().peer_node_id()).to_vec();
        let source = request.context().source_bucket();
        let chosen = self.is_chosen(&peer, request.context().session_priority());
        // Story 12.4 (O7): a banned peer opens no stream, before anything is read or clamped.
        if self.is_banned(&peer) {
            return Err(RpcStatus::forbidden("this peer is banned for a while"));
        }
        let AgcSyncBlocksRequest { start_height, count } = request.into_message();
        let (start, count) = self.clamp(start_height, count, MAX_AGC_SYNC_BLOCKS).await?;
        if count == 0 {
            return Ok(Streaming::empty());
        }
        let session = self.open_session(&peer, source, ServingKind::Bodies, chosen)?;
        let (tx, rx) = mpsc::channel(count.min(16) as usize);
        let driver = self.driver()?;
        let budget = self.response_budget;
        let one_message_limit = self.one_message_limit;
        let serving = self.serving.clone();
        let clock = self.clock.clone();
        let idle = self.stream_idle_limit;
        task::spawn(async move {
            // Story 6.4 (D-224): a request that starts below a pruning node's floor is answered with `not_found("pruned below F")` as the FIRST
            // item, before any disk read, never with an empty stream (an empty answer after the headers is `ClaimNotMet`, a long ban).
            if let Some(refused) = pruned_refusal(&driver, start).await {
                drop(session);
                let _ = utils::mpsc::send_all(&tx, vec![Err(refused)]).await;
                return;
            }
            let mut pace = StreamPace::new(tx.max_capacity()).of(&session.session);
            let mut session = Some(session);
            let mut sent: u64 = 0;
            let end = start.saturating_add(count);
            for height in start..end {
                // The requester has gone: stop reading for nobody.
                if tx.is_closed() {
                    return;
                }
                // Story 15.3: see `sync_agc_headers`.
                if serving.remaining_for(ServingKind::Bodies, chosen, clock()) == 0 {
                    if sent == 0 {
                        serving.note_refusal();
                        log_serving_spent(&serving, clock(), "block stream");
                        drop(session.take());
                        let _ = utils::mpsc::send_all(&tx, vec![Err(spent_status())]).await;
                    }
                    return;
                }
                let d = driver.clone();
                let item = task::spawn_blocking(move || d.block_bytes_at(height)).await;
                let item = match item {
                    Ok(Ok(Some(bytes))) => {
                        sent = sent.saturating_add(bytes.len() as u64);
                        serving.charge(bytes.len() as u64, clock());
                        AgcBlock::from_bytes(&bytes)
                            .map_err(|e| e.to_string())
                            .and_then(|b| proto::core::AgcBlock::try_from(&b).map_err(|e| e.to_string()))
                            .map_err(|e| RpcStatus::general(&format!("a kept block would not convert: {e}")))
                            .and_then(|msg| {
                                // Story 16.25 (T3, DW-553): a block whose protobuf form does not fit one message is refused BY NAME, never sent
                                // into the comms layer's generic `MalformedResponse`: the requester learns it can take the block in pieces.
                                if prost::Message::encoded_len(&msg) > one_message_limit {
                                    Err(RpcStatus::bad_request(&too_large_for_one_message_message(height)))
                                } else {
                                    Ok(msg)
                                }
                            })
                    },
                    Ok(Ok(None)) => Err(not_held_status(&driver, height).await),
                    Ok(Err(e)) => {
                        warn!(target: LOG_TARGET, "serving block {height}: {e}");
                        Err(RpcStatus::general("the AGC chain model could not answer"))
                    },
                    Err(e) => Err(RpcStatus::general(&format!("the AGC chain model task failed: {e}"))),
                };
                let failed = item.is_err();
                // The response budget (I-10): stop after the block that crossed it. The requester asks again from where it stopped.
                let last = failed || sent >= budget || height + 1 >= end;
                if last {
                    drop(session.take());
                }
                let size = wire_len(&item);
                if !send_or_give_up(&tx, item, size, idle, &mut pace).await || last {
                    return;
                }
            }
        });
        Ok(Streaming::new(rx))
    }

    async fn sync_agc_blocks_compact(
        &self,
        request: Request<AgcSyncBlocksRequest>,
    ) -> Result<Streaming<AgcAnnouncementMessage>, RpcStatus> {
        let peer = tari_utilities::ByteArray::as_bytes(request.context().peer_node_id()).to_vec();
        let source = request.context().source_bucket();
        let chosen = self.is_chosen(&peer, request.context().session_priority());
        // Story 12.4 (O7): a banned peer opens no stream, before anything is read or clamped.
        if self.is_banned(&peer) {
            return Err(RpcStatus::forbidden("this peer is banned for a while"));
        }
        let AgcSyncBlocksRequest { start_height, count } = request.into_message();
        let (start, count) = self.clamp(start_height, count, MAX_AGC_SYNC_BLOCKS).await?;
        if count == 0 {
            return Ok(Streaming::empty());
        }
        // Story 4.7: an announcement's ids are salted per block, so the network its hashes are taken for is needed before a stream opens.
        let network = self.network.ok_or_else(|| RpcStatus::not_implemented("this node was not given its network"))?;
        let secret = self.relay_secret;
        let session = self.open_session(&peer, source, ServingKind::Bodies, chosen)?;
        let (tx, rx) = mpsc::channel(count.min(16).max(1) as usize);
        let driver = self.driver()?;
        let budget = self.response_budget;
        let serving = self.serving.clone();
        let clock = self.clock.clone();
        let idle = self.stream_idle_limit;
        task::spawn(async move {
            // Story 6.4 (D-224): see `sync_agc_blocks`.
            if let Some(refused) = pruned_refusal(&driver, start).await {
                drop(session);
                let _ = utils::mpsc::send_all(&tx, vec![Err(refused)]).await;
                return;
            }
            let mut pace = StreamPace::new(tx.max_capacity()).of(&session.session);
            let mut session = Some(session);
            let end = start.saturating_add(count);
            // The budget meters the bytes this node READS (the full blocks), the cost a peer makes it pay, as the full
            // path does.
            let mut read: u64 = 0;
            for height in start..end {
                if tx.is_closed() {
                    return;
                }
                // Story 15.3: see `sync_agc_headers`.
                if serving.remaining_for(ServingKind::Bodies, chosen, clock()) == 0 {
                    if read == 0 {
                        serving.note_refusal();
                        log_serving_spent(&serving, clock(), "compact stream");
                        drop(session.take());
                        let _ = utils::mpsc::send_all(&tx, vec![Err(spent_status())]).await;
                    }
                    return;
                }
                let d = driver.clone();
                let item = task::spawn_blocking(move || d.block_bytes_at(height)).await;
                let item = match item {
                    Ok(Ok(Some(bytes))) => {
                        read = read.saturating_add(bytes.len() as u64);
                        // the compact stream decodes every payment of the block to its short ids: charged at the work weight
                        serving.charge((bytes.len() as u64).saturating_mul(DECODE_WEIGHT), clock());
                        AgcBlock::from_bytes(&bytes)
                            .map_err(|e| e.to_string())
                            .and_then(|b| {
                                let seed = nonce_seed(secret, &b.header.hash_for_network(network));
                                AgcCompactBlock::from_block(&b, network, seed).map_err(|e| e.to_string())
                            })
                            .and_then(|c| c.to_bytes().map_err(|e| e.to_string()))
                            .map(|announcement| AgcAnnouncementMessage { announcement })
                            .map_err(|e| RpcStatus::general(&format!("a kept block would not be announced: {e}")))
                    },
                    Ok(Ok(None)) => Err(not_held_status(&driver, height).await),
                    Ok(Err(e)) => {
                        warn!(target: LOG_TARGET, "serving compact block {height}: {e}");
                        Err(RpcStatus::general("the AGC chain model could not answer"))
                    },
                    Err(e) => Err(RpcStatus::general(&format!("the AGC chain model task failed: {e}"))),
                };
                let failed = item.is_err();
                let last = failed || read >= budget || height + 1 >= end;
                if last {
                    drop(session.take());
                }
                let size = wire_len(&item);
                if !send_or_give_up(&tx, item, size, idle, &mut pace).await || last {
                    return;
                }
            }
        });
        Ok(Streaming::new(rx))
    }

    async fn fetch_agc_payments(
        &self,
        request: Request<AgcFetchPaymentsRequest>,
    ) -> Result<Response<AgcFetchPaymentsResponse>, RpcStatus> {
        let peer = tari_utilities::ByteArray::as_bytes(request.context().peer_node_id()).to_vec();
        let chosen = self.is_chosen(&peer, request.context().session_priority());
        // Story 16.16 (DW-519; the order is ban, then budget, then work, as the stream methods keep it): a banned peer is refused before anything is
        // read or looked up. Method 6 had no ban check at all.
        if self.is_banned(&peer) {
            return Err(RpcStatus::forbidden("this peer is banned for a while"));
        }
        let AgcFetchPaymentsRequest {
            height,
            request,
            block_hash,
        } = request.into_message();
        // Bounded and shape-checked before anything is looked up (I-10): a request longer than a block could be is
        // refused by name.
        let ask = FetchByShortIds::from_bytes(&request).map_err(|e| RpcStatus::bad_request(&e.to_string()))?;
        if height == 0 {
            return Err(RpcStatus::bad_request(
                "the genesis is not served: every node derives its own",
            ));
        }
        let wanted = FixedHash::try_from(block_hash.as_slice())
            .map_err(|_| RpcStatus::bad_request("block_hash must be 32 bytes"))?;
        // The ids came from one announced block: answer from THAT block or not at all. A server that reorged between
        // the announcement and the fetch must not answer from another block (the requester would blame an honest peer
        // for a body that does not match its header). Checked before an empty request is answered, so every answer means
        // "this node holds that block".
        let held = self.drive(move |d| d.hash_at(height)).await?;
        if held != Some(wanted) {
            return Err(RpcStatus::not_found(&format!(
                "this node does not hold block {wanted} at height {height}"
            )));
        }
        if ask.short_ids.is_empty() {
            return Ok(Response::new(AgcFetchPaymentsResponse { payments: Vec::new() }));
        }
        // Story 16.16: the peer's window, read BEFORE any block is: a spent window is "retry later" (not a verdict, so an honest receiver that
        // meets it asks again when the window ends), and the request that does read charges what it read.
        if self.fetch_windows.remaining(&peer, Instant::now()).is_spent() {
            return Err(RpcStatus::general("this peer's fetch window is spent; retry later"));
        }
        let cached = self.announced.lock().unwrap_or_else(|e| e.into_inner()).get(height, &wanted);
        let announced = match cached {
            Some(a) => {
                // a hit reads no block: a small fixed unit
                self.fetch_windows.charge(&peer, FETCH_HIT_UNIT_BYTES, Instant::now());
                a
            },
            None => {
                let driver = self.driver()?;
                // Story 15.3: a miss reads and decodes a whole block, so it draws on the node-wide budget and holds a place under its stream cap while it reads.
                let _place = self.serving.try_open_stream_for(ServingKind::Bodies, chosen, self.now()).map_err(|why| {
                    self.budget_refusal(match why {
                        ServingRefusal::Spent => "bytes spent",
                        ServingRefusal::TooManyStreams => "streams full",
                    })
                })?;
                // A driver failure is not free either: a peer cannot make the node's chain-model thread work for nothing.
                let read = match self.drive(move |d| d.block_bytes_at(height)).await {
                    Ok(read) => read,
                    Err(e) => {
                        self.fetch_windows.charge(&peer, FETCH_HIT_UNIT_BYTES, Instant::now());
                        return Err(e);
                    },
                };
                let bytes = match read {
                    Some(bytes) => bytes,
                    None => {
                        self.fetch_windows.charge(&peer, FETCH_HIT_UNIT_BYTES, Instant::now());
                        return Err(not_held_status(&driver, height).await);
                    },
                };
                // A miss costs the whole block that was read, however few ids asked for it.
                let read = bytes.len() as u64;
                self.fetch_windows.charge(&peer, read, Instant::now());
                self.serving.charge(read.saturating_mul(DECODE_WEIGHT), self.now());
                // The hash and the bytes are two reads: a reorg between them would put another block's payments in the
                // cache under `wanted`. Read the hash again; only a block read while `wanted` held is cached or served.
                if self.drive(move |d| d.hash_at(height)).await? != Some(wanted) {
                    return Err(RpcStatus::not_found(&format!("block {height} changed while it was read")));
                }
                let block = AgcBlock::from_bytes(&bytes)
                    .map_err(|e| RpcStatus::general(&format!("a kept block would not decode: {e}")))?;
                // ⭐ Story 4.7: indexed under the nonce this node announces the block under (derived from its secret and the block's hash).
                let network = self.network.ok_or_else(|| RpcStatus::not_implemented("this node was not given its network"))?;
                let seed = nonce_seed(self.relay_secret, &*wanted);
                let a = Arc::new(
                    AnnouncedBlock::new(block, network, seed).map_err(|e| RpcStatus::general(&format!("a kept block could not be indexed: {e}")))?,
                );
                self.announced.lock().unwrap_or_else(|e| e.into_inner()).put(height, wanted, a.clone(), read);
                a
            },
        };
        // Story 22.17's control: how many of the asked ids the named block does not hold (an honest rebuild asks for none). Counted before the answer.
        let (asked, not_in_block) = (ask.short_ids.len(), ask.short_ids.iter().filter(|id| !announced.holds(id)).count());
        // Story 22.17 (D-836): from the named block ALONE. No pool is read, so an id the block does not hold gets nothing.
        let found = serve_fetch(&announced, &ask).map_err(|e| match e {
            // A nonce this node did not announce the block under (it restarted since the announcement): a retry on the full path, never a fault.
            RelayError::NonceMismatch => RpcStatus::not_found("this node does not hold that announcement"),
            e => RpcStatus::bad_request(&e.to_string()),
        })?;
        // Story 16.16: the answer is one frame. An answer that would exceed the cap is refused BY NAME before more is encoded, never truncated into
        // one that looks complete (the requester takes a short answer for "this node does not hold the rest").
        let cap = self.fetch_response_cap;
        let mut size = 0usize;
        let mut payments = Vec::with_capacity(found.found.len());
        for p in &found.found {
            let wire = p
                .to_wire_bytes()
                .map_err(|e| RpcStatus::general(&format!("a held payment would not encode: {e}")))?;
            // one `repeated bytes` element: its field tag (1 byte), its length varint and the bytes
            size = size.saturating_add(1 + prost::encoding::encoded_len_varint(wire.len() as u64) + wire.len());
            if size > cap {
                return Err(RpcStatus::bad_request(&format!(
                    "the answer would exceed the response cap of {cap} B after {} of {} payments; ask for fewer ids at a time",
                    payments.len(),
                    found.found.len()
                )));
            }
            payments.push(wire);
        }
        // ⭐ the record a ten-node leg reads; node-local, naming no peer and no payment. Logged only for a fetch that is answered (a refused one served nothing).
        info!(target: "agc::compact_relay", "AGC_FETCH_SERVED height={height} asked={asked} not_in_block={not_in_block}");
        Ok(Response::new(AgcFetchPaymentsResponse { payments }))
    }

    async fn submit_agc_item(&self, request: Request<AgcRelayItemRequest>) -> Result<Response<AgcRelayItemResponse>, RpcStatus> {
        // The caller's node id: who the junk budget is kept against (never a field of the message, which a peer could choose).
        let sender = tari_utilities::ByteArray::as_bytes(request.context().peer_node_id()).to_vec();
        let origin = request.context().session_origin();
        self.relay_item_from(sender, origin, request.into_message()).await
    }

    async fn push_agc_block(&self, request: Request<AgcPushBlockRequest>) -> Result<Response<AgcPushBlockResponse>, RpcStatus> {
        let sender = tari_utilities::ByteArray::as_bytes(request.context().peer_node_id()).to_vec();
        let origin = request.context().session_origin();
        self.push_block_from(sender, origin, request.into_message()).await
    }

    async fn push_agc_compact_block(
        &self,
        request: Request<AgcPushCompactRequest>,
    ) -> Result<Response<AgcPushCompactResponse>, RpcStatus> {
        let sender = tari_utilities::ByteArray::as_bytes(request.context().peer_node_id()).to_vec();
        let origin = request.context().session_origin();
        self.push_compact_block_from(sender, origin, request.into_message()).await
    }
}

impl AgcSyncRpcService {
    /// Story 20.12a: did this node choose the pusher (or, DW-2404, the relayer)? It dialled the session's connection, or the operator named the peer.
    fn chose_sender(&self, sender: &[u8], origin: SessionOrigin) -> bool {
        origin.dialled || self.chosen_peers.contains(sender)
    }

    /// **Story 27.8 (DW-1485): a chosen pusher draws on the RandomX build share strangers cannot spend**, before its block is judged. A block on a
    /// key this node has not built costs a build, and strangers share one small budget for those, which they can keep empty; the chosen peers'
    /// share (`pow_gate.rs`, Stories 12.26 and 19.5) was set only by the sync poll, which reads a named peer's inbound connection as a stranger's
    /// when the peer is in `pinned_peers` alone, and has not yet run for a peer that has just connected. With `force_sync_peers` set the poll asks
    /// named peers only, so only a named pusher takes the share here too. Node policy, never consensus. A failure to say so is only a log: the block
    /// is then judged as before.
    async fn reserve_build_share(&self, sender: &[u8], origin: SessionOrigin) {
        if !(self.chosen_peers.contains(sender) || (origin.dialled && !self.only_named_build_share)) {
            return;
        }
        let peer = sender.to_vec();
        if let Err(e) = self.drive(move |d| d.mark_outbound_peer(peer)).await {
            debug!(target: LOG_TARGET, "a chosen pusher's build share could not be set: {e}");
        }
    }

    /// **Story 20.12a: a push's admission**, shared by methods 8 and 9. A chosen peer (its session is on a connection this node dialled, or
    /// the operator named it) may take the reserved slot and is not counted by range: the node picked it, and honest dialled peers must
    /// not be shut out because strangers share their range. Any other sender with a range is charged to it first, and with a full window takes
    /// no slot at all. `Err` is the reason it is told to sync; such an answer costs the node nothing and is not counted.
    fn admit_push(&self, sender: &[u8], origin: SessionOrigin) -> Result<(PushSlot, Option<FreePush>), String> {
        let chosen = self.chose_sender(sender, origin);
        let charge = match origin.range.filter(|_| !chosen) {
            Some(range) => Some(self.free_pushes.try_charge(range, self.now()).ok_or_else(|| {
                debug!(target: LOG_TARGET, "a push was not judged: its address range ({range:?}) has used its window");
                "too many pushes from your address range added nothing; the poll will take this one".to_string()
            })?),
            None => None,
        };
        match self.push_slots.try_acquire_for(sender, chosen) {
            Some(slot) => Ok((slot, charge)),
            None => {
                if let Some(charge) = charge {
                    self.free_pushes.refund(charge);
                }
                Err("this node has no push slot free for you, or already holds one of yours; the poll will take this one".to_string())
            },
        }
    }

    /// **Story 20.12a:** gives a call's charge back if it added a block, or if the failure was this node's own. Every other end stays counted,
    /// the first round of a two-round compact push (`PUSH_NEEDS_PAYMENTS`) included, and so does a call the caller abandoned (this is never reached).
    fn settle_push(&self, charge: Option<FreePush>, outcome: Option<u32>) {
        if let Some(charge) = charge {
            if matches!(outcome, None | Some(PUSH_ADDED)) {
                self.free_pushes.refund(charge);
            }
        }
    }

    /// [`Self::push_block_from`] for a sender that is a stranger with no known range (tests).
    #[cfg(test)]
    pub(crate) async fn push_block(
        &self,
        sender: Vec<u8>,
        request: AgcPushBlockRequest,
    ) -> Result<Response<AgcPushBlockResponse>, RpcStatus> {
        self.push_block_from(sender, SessionOrigin::default(), request).await
    }

    /// **Story 9.10 (D-139): the receive side of a block push.** `sender` is the calling peer's node id bytes (so the host does not push
    /// the block back to it). A slot is taken before anything is read (Story 20.12a: [`Self::admit_push`]), and a peer that finds none free is told the
    /// block needs a sync (the poll takes it), which is not a verdict. The length is checked against this chain's own cap before any
    /// decode and the proof of work before any payment is built, inside the handler and the engine it drives.
    pub(crate) async fn push_block_from(
        &self,
        sender: Vec<u8>,
        origin: SessionOrigin,
        request: AgcPushBlockRequest,
    ) -> Result<Response<AgcPushBlockResponse>, RpcStatus> {
        let driver = self.driver()?;
        let network = self.network.ok_or_else(|| RpcStatus::not_implemented("this node was not given its network"))?;
        // Story 12.4 (O7): a banned sender is refused with no work, before a slot is taken.
        if self.is_banned(&sender) {
            return Err(RpcStatus::forbidden("this peer is banned for a while"));
        }
        let (_permit, charge) = match self.admit_push(&sender, origin) {
            Ok(admitted) => admitted,
            Err(reason) => return Ok(Response::new(AgcPushBlockResponse { outcome: PUSH_NEEDS_SYNC, reason })),
        };
        self.reserve_build_share(&sender, origin).await;
        let handler = AgcAnnounceHandler::new(driver, network);
        let answer = handler.handle_new_block_bytes_from(request.block, Some(sender.clone())).await;
        let judged = self.push_outcome(&sender, answer);
        self.settle_push(charge, judged.as_ref().ok().map(|(outcome, _)| *outcome));
        let (outcome, reason) = judged?;
        if outcome == PUSH_ADDED {
            info!(target: "agc::compact_relay", "AGC_COMPACT_RELAY method=8 outcome=added (a full block was pushed)");
        }
        Ok(Response::new(AgcPushBlockResponse { outcome, reason }))
    }

    /// What a pushed block's answer is on the wire, and the record it leaves against its sender (Stories 12.2, 12.4): shared by method 8 and, once the
    /// block is rebuilt, method 9.
    fn push_outcome(&self, sender: &[u8], answer: Result<AgcAnnounceOutcome, AgcAnnounceError>) -> Result<(u32, String), RpcStatus> {
        let sender = sender.to_vec();
        Ok(match answer {
            Ok(AgcAnnounceOutcome::Added(_)) => (PUSH_ADDED, String::new()),
            Ok(AgcAnnounceOutcome::AlreadyKnown) => (PUSH_ALREADY_KNOWN, String::new()),
            Ok(AgcAnnounceOutcome::NeedsSync { .. }) | Ok(AgcAnnounceOutcome::TooFarAhead) => (PUSH_NEEDS_SYNC, String::new()),
            Ok(AgcAnnounceOutcome::TooOld) => (PUSH_TOO_OLD, String::new()),
            // Story 12.2: a RandomX seed the node would not build a VM for NOW is "retry later", not a verdict on the block: recorded under its
            // own count, answered as needing a sync (the poll asks again), and never PUSH_REFUSED.
            Err(AgcAnnounceError::Refused(e)) if crate::chain_storage::agc_state::AgcStateError::is_seed_not_admitted_in(&e) => {
                self.push_refusals.record(&sender, PushRefusalKind::SeedNotAdmitted);
                (PUSH_NEEDS_SYNC, e.to_string())
            },
            // Story 12.4: a block whose proof of work fails is the one refusal that bans its sender (`ban_policy.rs`): recorded under
            // its own count and reported. Every other refusal (a timestamp, a clock, an over-our-cap length) is NOT a ban.
            Err(e @ AgcAnnounceError::Refused(_)) if matches!(&e, AgcAnnounceError::Refused(d) if FaultClass::of_push_refusal(d) == Some(FaultClass::BadProofOfWork)) => {
                self.push_refusals.record(&sender, PushRefusalKind::BadProofOfWork);
                self.report(&sender, FaultClass::BadProofOfWork);
                (PUSH_REFUSED, e.to_string())
            },
            Err(e @ (AgcAnnounceError::Malformed(_) | AgcAnnounceError::OverTheByteCap { .. } | AgcAnnounceError::Refused(_))) => {
                // Story 12.2 (O10): a refused push leaves a record against its sender.
                self.push_refusals.record(&sender, PushRefusalKind::Refused);
                (PUSH_REFUSED, e.to_string())
            },
            Err(e) => {
                // This node's own failure: its words stay in the log; a peer is told only that this node could not answer.
                warn!(target: LOG_TARGET, "a pushed block could not be judged: {e}");
                return Err(RpcStatus::general("the AGC chain model could not answer"));
            },
        })
    }

    /// Method 9: admitted and settled as a method 8 push is (Story 20.12a); [`Self::take_compact_push`] is the receive side itself.
    pub(crate) async fn push_compact_block_from(
        &self,
        sender: Vec<u8>,
        origin: SessionOrigin,
        request: AgcPushCompactRequest,
    ) -> Result<Response<AgcPushCompactResponse>, RpcStatus> {
        let driver = self.driver()?;
        let network = self.network.ok_or_else(|| RpcStatus::not_implemented("this node was not given its network"))?;
        if self.is_banned(&sender) {
            return Err(RpcStatus::forbidden("this peer is banned for a while"));
        }
        let (_permit, charge) = match self.admit_push(&sender, origin) {
            Ok(admitted) => admitted,
            Err(reason) => {
                return Ok(Response::new(AgcPushCompactResponse { outcome: PUSH_NEEDS_SYNC, reason, missing: Vec::new() }));
            },
        };
        self.reserve_build_share(&sender, origin).await;
        let answer = self.take_compact_push(driver, network, sender, request).await;
        self.settle_push(charge, answer.as_ref().ok().map(|r| r.payload.outcome));
        answer
    }

    /// ⭐ **Story 4.7 (DW-517): the receive side of the COMPACT push** (method 9). One rebuild in flight per peer (the same per-peer push slots as method
    /// 8: a peer that finds none free is told the block needs a sync). In this order, each step cheaper than the next and none before the last that
    /// can refuse it:
    ///   1. the announcement's own bounds (no item decoded);
    ///   2. the header classed like a method 8 block (known, a gap, too old, or building on our tip);
    ///   3. for a header building on our tip, its proof of work and link, by the driver's header gate: a junk header costs no decode and no fetch;
    ///   4. only then the items are decoded and the pool is read, ONCE, as a snapshot (`DriverPool`);
    ///   5. missing payments are named (outcome 5), or taken from the request's `payments` (the pusher's second call);
    ///   6. the block is rebuilt and applied through the same handler as a full push.
    /// Nothing here verifies a proof: the apply does.
    ///
    /// Run under the slot [`Self::push_compact_block_from`] holds.
    async fn take_compact_push(
        &self,
        driver: Arc<dyn ChainModelDriver>,
        network: tari_common::configuration::Network,
        sender: Vec<u8>,
        request: AgcPushCompactRequest,
    ) -> Result<Response<AgcPushCompactResponse>, RpcStatus> {
        let say = |outcome: u32, reason: String, missing: Vec<Vec<u8>>| Ok(Response::new(AgcPushCompactResponse { outcome, reason, missing }));
        let AgcPushCompactRequest { announcement, payments } = request;
        // 1. bounds, no item decoded
        let announce = match AgcCompactBlock::from_bytes(&announcement) {
            Ok(a) => a,
            Err(e) => {
                self.push_refusals.record(&sender, PushRefusalKind::Refused);
                return say(PUSH_REFUSED, e.to_string(), Vec::new());
            },
        };
        // 2. the header, as a method 8 block's is
        let handler = AgcAnnounceHandler::new(driver.clone(), network);
        let tip = match handler.classify_header(&announce.header).await {
            Ok(HeaderClass::BuildsOnTip(tip)) => tip,
            Ok(HeaderClass::AlreadyKnown) => return say(PUSH_ALREADY_KNOWN, String::new(), Vec::new()),
            Ok(HeaderClass::NeedsSync | HeaderClass::TooFarAhead) => return say(PUSH_NEEDS_SYNC, String::new(), Vec::new()),
            Ok(HeaderClass::TooOld) => return say(PUSH_TOO_OLD, String::new(), Vec::new()),
            Err(e) => {
                let (outcome, reason) = self.push_outcome(&sender, Err(e))?;
                return say(outcome, reason, Vec::new());
            },
        };
        // 3. proof of work and link, before anything is decoded or fetched
        let header_bytes = borsh::to_vec(&announce.header).map_err(|e| RpcStatus::general(&format!("a header would not encode: {e}")))?;
        let (check_peer, tip_height) = (sender.clone(), tip.height);
        let checked = self.drive_raw(move |d| d.check_headers_bytes_from(tip_height, vec![header_bytes], Some(check_peer))).await?;
        if let Err(e) = checked {
            let answer = match e {
                e @ DriverError::Model(_) => Err(AgcAnnounceError::Refused(e)),
                e => Err(AgcAnnounceError::Local(e)),
            };
            let (outcome, reason) = self.push_outcome(&sender, answer)?;
            return say(outcome, reason, Vec::new());
        }
        // Story 17.18: the FEE-WEIGHT cap, deliberately NOT `max_whole_block_bytes`. It bounds only the PAYMENT bytes the rebuild may take
        // (`fetch_budget`), and payments are body bytes: all of them are inside the fee weight, so the header's allowance would only loosen it.
        let max = self.drive(|d| d.max_block_bytes()).await?;
        // 4-5. decode, ONE pool snapshot, and what is missing: on a blocking thread
        let pool = DriverPool::new(driver.clone());
        let height = announce.header.height;
        let taken = task::spawn_blocking(move || -> Result<Result<(u32, String, Vec<Vec<u8>>), (Vec<u8>, (usize, usize, u128))>, RelayError> {
            let ctx = RebuildContext { network, header_gate: &|_| Ok(()), byte_cap: Some(max) };
            let mut plan = RebuildPlan::begin(&announce, &ctx, &pool)?;
            let missing = plan.missing().to_vec();
            let (from_pool, ids) = (plan.from_pool(), missing.len() + plan.from_pool());
            if !missing.is_empty() {
                if payments.is_empty() {
                    info!(
                        target: "agc::compact_relay",
                        "AGC_COMPACT_RELAY method=9 height={height} outcome=needs_payments payments={ids} from_pool={from_pool} missing={}",
                        missing.len()
                    );
                    return Ok(Ok((PUSH_NEEDS_PAYMENTS, String::new(), missing.iter().map(|id| id.to_vec()).collect())));
                }
                if payments.len() > missing.len() {
                    return Err(RelayError::Peer("more payments than were asked for".into()));
                }
                let found = payments
                    .iter()
                    .map(|w| AnyPayment::from_wire_bytes(w).map_err(|e| RelayError::Peer(format!("a payment that does not decode: {e}"))))
                    .collect::<Result<Vec<_>, _>>()?;
                plan.take(&missing, FetchedPayments { found })?;
            }
            let report = plan.finish()?;
            Ok(Err((report.block.to_bytes().map_err(RelayError::Block)?, (report.from_mempool, report.fetched, report.fetched_bytes))))
        })
        .await
        .map_err(|e| RpcStatus::general(&format!("the rebuild task failed: {e}")))?;
        let block_bytes = match taken {
            Ok(Ok((outcome, reason, missing))) => return say(outcome, reason, missing),
            Ok(Err((bytes, (from_pool, fetched, fetched_bytes)))) => {
                // ⭐ the record a ten-node leg reads: what this node's rebuild took from its own pool and what the pusher had to send it
                info!(
                    target: "agc::compact_relay",
                    "AGC_COMPACT_RELAY method=9 height={height} outcome=rebuilt payments={} from_pool={from_pool} fetched={fetched} rounds={} bytes_in={fetched_bytes}",
                    from_pool + fetched,
                    u8::from(fetched > 0)
                );
                bytes
            },
            // The pool could not be read: this node's own failure.
            Err(RelayError::Pool(e)) => {
                warn!(target: LOG_TARGET, "the pool could not be read for a compact push: {e}");
                return Err(RpcStatus::general("the AGC chain model could not answer"));
            },
            // The pusher did not send what it was asked for: the poll can still take the block.
            Err(RelayError::MissingTransaction { .. }) => return say(PUSH_NEEDS_SYNC, String::new(), Vec::new()),
            // Anything else is the announcement or the payments that came with it: the sender's fault, recorded as a refused push.
            Err(e) => {
                self.push_refusals.record(&sender, PushRefusalKind::Refused);
                return say(PUSH_REFUSED, e.to_string(), Vec::new());
            },
        };
        // 6. the same handler a full push meets (it checks the length against `max_whole_block_bytes`, classes the header again, and applies,
        // where the fee weight is held to `max_block_bytes`)
        let answer = handler.handle_new_block_bytes_from(block_bytes, Some(sender.clone())).await;
        let (outcome, reason) = self.push_outcome(&sender, answer)?;
        say(outcome, reason, Vec::new())
    }

    /// [`Self::relay_item_from`] for a sender that is a stranger with no known range (tests).
    #[cfg(test)]
    pub(crate) async fn relay_item(
        &self,
        sender: Vec<u8>,
        request: AgcRelayItemRequest,
    ) -> Result<Response<AgcRelayItemResponse>, RpcStatus> {
        self.relay_item_from(sender, SessionOrigin::default(), request).await
    }

    /// **Story 9.9 (D-138): the receive side of the relay.** `sender` is the calling peer's node id bytes. The same driver calls the
    /// gRPC routes use, so `Origin::Peer(sender)` and the junk budget apply: there is no second admission path. A bad kind, an empty
    /// wire or an oversize wire is a bad request BEFORE anything is verified or any permit is taken.
    pub(crate) async fn relay_item_from(
        &self,
        sender: Vec<u8>,
        origin: SessionOrigin,
        request: AgcRelayItemRequest,
    ) -> Result<Response<AgcRelayItemResponse>, RpcStatus> {
        let AgcRelayItemRequest { kind, wire } = request;
        let max = max_wire_bytes(kind).ok_or_else(|| RpcStatus::bad_request(&format!("{kind} is not an item kind (1 to 5)")))?;
        if wire.is_empty() {
            return Err(RpcStatus::bad_request("the item is empty"));
        }
        if wire.len() > max {
            return Err(RpcStatus::bad_request(&format!("an item of kind {kind} is at most {max} bytes; this is {}", wire.len())));
        }
        let driver = self.driver()?;
        // Story 12.4 (O7): a banned sender is refused with no work, before a slot is taken, for every kind of item.
        if self.is_banned(&sender) {
            return Ok(Response::new(AgcRelayItemResponse {
                outcome: OUTCOME_BANNED,
                reason: "SenderBanned: this node is not taking items from you for a while".into(),
            }));
        }
        // DW-2404: a peer this node chose has slots no other peer can hold, as it has for a pushed block.
        let chosen = self.chose_sender(&sender, origin);
        let Some(permit) = self.relay_slots.try_acquire_for(&sender, chosen) else {
            return Ok(Response::new(AgcRelayItemResponse {
                outcome: OUTCOME_BUSY,
                reason: "this node has no relay slot free for you, or already holds your share; offer it again shortly".to_string(),
            }));
        };
        // A stranger's payment is held to the strangers' part of the junk budget, so that the rest is there for a peer this node chose. A chosen peer is
        // charged nothing, and what it brings still counts towards its history.
        let is_payment = matches!(kind, KIND_PAYMENT | KIND_TWO_INPUT_PAYMENT);
        let charge = if is_payment && chosen {
            Some((ProofCharge::free(), self.stranger_proofs.clone(), sender.clone()))
        } else if is_payment {
            let now = self.now();
            let Some(charge) = self.stranger_proofs.try_charge(&sender, origin.range, now) else {
                if let Some(refused) = self.stranger_proofs.log_due(now) {
                    warn!(target: LOG_TARGET, "AGC_RELAY_PROOFS_SPENT: failed proofs from peers this node did not choose used up their share; payments put off so far {refused}");
                }
                return Ok(Response::new(AgcRelayItemResponse {
                    outcome: OUTCOME_BUSY,
                    reason: "this node has checked too many bad proofs from peers it does not know, so the payment was not checked; offer it again shortly".to_string(),
                }));
            };
            Some((charge, self.stranger_proofs.clone(), sender.clone()))
        } else {
            None
        };
        // A stranger's signed item takes a place of its address range before the model looks at it, and gives it back unless a signature was what failed.
        let signed = matches!(kind, KIND_AWARD | KIND_CANCEL | KIND_FOUNDATION | KIND_TERM_SEAL | KIND_TERM_REKEY);
        let range_place = match origin.range {
            Some(range) if signed && !chosen && !self.stranger_proofs.has_history(&sender) => {
                let Some(place) = self.bad_item_signatures.try_charge(range, self.now()) else {
                    return Ok(Response::new(AgcRelayItemResponse {
                        outcome: OUTCOME_BUSY,
                        reason: "this node has had too many bad signatures from peers it does not know near you, so the item was not checked; offer it again shortly".to_string(),
                    }));
                };
                Some((place, self.bad_item_signatures.clone()))
            },
            _ => None,
        };
        let answer = task::spawn_blocking(move || {
            let _permit = permit;
            let answer = match kind {
                KIND_PAYMENT => driver.submit_payment(wire, sender),
                // Story 14.8a: the kind names the shape; the bytes are never reinterpreted by their length.
                KIND_TWO_INPUT_PAYMENT => driver.submit_two_input_payment(wire, sender),
                KIND_AWARD => driver.submit_item(DrivenItemKind::Award, wire, sender),
                KIND_STAGE_ACTION => driver.submit_item(DrivenItemKind::StageAction, wire, sender),
                KIND_CANCEL => driver.submit_item(DrivenItemKind::Cancel, wire, sender),
                KIND_FOUNDATION => driver.submit_item(DrivenItemKind::Foundation, wire, sender),
                KIND_TERM_SEAL => driver.submit_item(DrivenItemKind::TermSeal, wire, sender),
                KIND_TERM_CHUNK => driver.submit_item(DrivenItemKind::TermChunk, wire, sender),
                KIND_TERM_REKEY => driver.submit_item(DrivenItemKind::TermRekey, wire, sender),
                // `max_wire_bytes` named every kind this arm could be.
                _ => Err(PaymentSubmitError::Refused("not an item kind".into())),
            };
            // settled here and not by the caller, whose call the peer can abandon
            if let Some((charge, proofs, sender)) = charge {
                proofs.settle(&sender, charge, proof_outcome(&answer));
            }
            if let Some((place, ranges)) = range_place {
                if !refused_for_a_signature(&answer) {
                    ranges.refund(place);
                }
            }
            answer
        })
        .await
        .map_err(|e| RpcStatus::general(&format!("the relay task failed: {e}")))?;
        Ok(Response::new(match answer {
            Ok(()) => AgcRelayItemResponse { outcome: OUTCOME_ACCEPTED, reason: String::new() },
            Err(PaymentSubmitError::Refused(reason)) => {
                AgcRelayItemResponse { outcome: OUTCOME_REFUSED, reason: peer_refusal_reason(kind, reason) }
            },
            Err(PaymentSubmitError::Busy(reason)) => AgcRelayItemResponse { outcome: OUTCOME_BUSY, reason },
            Err(PaymentSubmitError::Banned(reason)) => AgcRelayItemResponse { outcome: OUTCOME_BANNED, reason },
            Err(PaymentSubmitError::Driver(e)) => {
                // The model's own words stay in the log; a peer is told only that this node could not answer.
                warn!(target: LOG_TARGET, "driver call failed while admitting a relayed item: {e}");
                return Err(RpcStatus::general("the AGC chain model could not answer"));
            },
        }))
    }

    /// Clamp a range request to the tip and to `max`. A start above the tip is an empty answer, not an error.
    pub(super) async fn clamp(&self, start: u64, count: u64, max: u64) -> Result<(u64, u64), RpcStatus> {
        let tip = self.drive(|d| d.tip()).await?;
        let Some(tip) = tip else { return Ok((start, 0)) };
        if start > tip.height || start == 0 {
            // Height 0 is the genesis: every node derives its own and none is served.
            return if start == 0 {
                Err(RpcStatus::bad_request(
                    "the genesis is not served: every node derives its own",
                ))
            } else {
                Ok((start, 0))
            };
        }
        Ok((start, count.min(max).min((tip.height - start).saturating_add(1))))
    }
}

/// **Story 22.17 (D-836): the one thing a PEER is told when this node does not take its payment because it holds it, knows its coin is spent, or holds a
/// conflicting one.** The wallet's door (gRPC) does not come through here and keeps the model's reason verbatim (Story 18.3 reads it).
pub const PEER_REFUSAL_NOT_TAKEN: &str = "NotTaken: this node does not take this payment";

/// What the pool did with the verification it budgets for a relayed payment, from its answer (`AgcMempool::submit_from` and
/// `submit_or_hold_conflict`): an admitted payment has its charge back; a proof that failed, and a conflict that was verified and held, keep it; every
/// other refusal came before the charge (the pool asks `would_admit` first). A driver that failed may have checked the proof, so its charge is kept too.
fn proof_outcome(answer: &Result<(), PaymentSubmitError>) -> ProofOutcome {
    match answer {
        Ok(()) => ProofOutcome::Admitted,
        Err(PaymentSubmitError::Refused(reason)) => {
            // the names are the reasons' own (`Debug`), also inside a two-input payment's `Tuple`
            let failed = reason.contains(&format!("{:?}", RejectReason::ProofVerificationFailed)) || reason.contains("ProofDecodeRejected");
            if failed {
                ProofOutcome::Failed
            } else if reason == HELD_BESIDE_REASON {
                ProofOutcome::Kept
            } else {
                ProofOutcome::NotChecked
            }
        },
        Err(PaymentSubmitError::Busy(_) | PaymentSubmitError::Banned(_)) => ProofOutcome::NotChecked,
        Err(PaymentSubmitError::Driver(_)) => ProofOutcome::Kept,
    }
}

/// Whether the model refused an item because a signature did not verify. Every such reason says "signature"; a stale or repeated item's does not.
fn refused_for_a_signature(answer: &Result<(), PaymentSubmitError>) -> bool {
    matches!(answer, Err(PaymentSubmitError::Refused(reason)) if reason.contains("signature"))
}

/// What a peer is told for a refused relayed item: for a payment (either shape), the reasons that say what this node's pool or chain holds become
/// [`PEER_REFUSAL_NOT_TAKEN`]; every other reason, and every other kind of item, is unchanged. The names are the types' own (`Debug`), and the pool's
/// conflict is matched by prefix so that the held-beside sentence (Story 16.22) is inside the class.
fn peer_refusal_reason(kind: u32, reason: String) -> String {
    if kind != KIND_PAYMENT && kind != KIND_TWO_INPUT_PAYMENT {
        return reason;
    }
    let tells_holdings = reason.starts_with(&format!("{:?}", MempoolRejectReason::NullifierConflict)) ||
        reason == format!("{:?}", MempoolRejectReason::OutputCommitmentConflict) ||
        reason == format!("{:?}", RejectReason::NullifierAlreadySpent);
    if tells_holdings {
        PEER_REFUSAL_NOT_TAKEN.to_string()
    } else {
        reason
    }
}

/// **Story 18.8 (DW-947): one item sent, or the stream gives up.** `false` when the requester has gone OR has taken no item for `idle` (the channel stayed full
/// that long) OR (Story 20.12b, DW-1130) takes them below the rate floor ([`StreamPace`]): the caller returns, which drops the stream's session and its
/// node-wide place. The requester asks again: from where it stopped, or, cut inside a block on the pieces stream, from where that call began.
async fn send_or_give_up<T>(tx: &mpsc::Sender<T>, item: T, size: u64, idle: std::time::Duration, pace: &mut StreamPace) -> bool {
    let started = tokio::time::Instant::now();
    match tokio::time::timeout(idle, tx.send(item)).await {
        Ok(Ok(())) => {},
        Ok(Err(_)) => return false,
        Err(_) => {
            pace.note_cut();
            return false;
        },
    }
    let keeps_up = pace.sent(size, started.elapsed());
    if !keeps_up {
        pace.note_cut();
        debug!(target: LOG_TARGET, "a sync stream gave up its place: its requester takes it below the rate floor");
    }
    keeps_up
}

/// Story 20.12b: the bytes one stream item carries (a refusal carries none).
fn wire_len<T: prost::Message>(item: &Result<T, RpcStatus>) -> u64 {
    item.as_ref().map_or(0, |m| m.encoded_len() as u64)
}

/// **Story 15.3:** the `retry later` a spent serving budget answers with (a `general` status, so a requester files it `Transport`: no score, no ban).
fn spent_status() -> RpcStatus {
    RpcStatus::general("this node's serving budget is spent; retry later")
}

/// **Story 15.3:** the rate-limited operator line (at most one a minute) with the counters.
fn log_serving_spent(serving: &ServingBudget, now: Instant, why: &str) {
    if let Some((refused, left, streams)) = serving.log_due(now) {
        warn!(target: LOG_TARGET, "AGC_SERVE_BUDGET_SPENT: {why}; refusals so far {refused}, bytes left {left}, streams open {streams}");
    }
}

/// **Story 6.4: the node's pruning floor**, if it prunes. A failed read is "no floor": the caller then answers as it always did.
async fn floor_of(driver: &Arc<dyn ChainModelDriver>) -> Option<u64> {
    let d = driver.clone();
    task::spawn_blocking(move || d.pruning_floor()).await.ok().and_then(Result::ok).flatten()
}

/// **Story 6.4: `not_found("pruned below F")`, if a request for `height` onward falls below this node's pruning floor.** Asked BEFORE any
/// block is read. `None` for a node that does not prune, and for a height at or above the floor.
pub(super) async fn pruned_refusal(driver: &Arc<dyn ChainModelDriver>, height: u64) -> Option<RpcStatus> {
    floor_of(driver).await.filter(|floor| height < *floor).map(|floor| RpcStatus::not_found(&pruned_below_message(floor)))
}

/// **Story 6.4: the `not_found` for a block this node did not return.** A block below a pruning node's floor is "pruned below F" (the floor may
/// have risen past `height` since the request was admitted); any other is the old "does not hold".
pub(super) async fn not_held_status(driver: &Arc<dyn ChainModelDriver>, height: u64) -> RpcStatus {
    match pruned_refusal(driver, height).await {
        Some(refused) => refused,
        None => RpcStatus::not_found(&format!("this node does not hold block {height}")),
    }
}

/// **Story 16.25 (T2): the server of `t/agcsync/2`**, the same service as [`AgcSyncRpcService`] seen through the second trait (it holds a clone, and a
/// clone shares every `Arc`: the driver, the stream sessions, the bans, the response budget). One method: a block is a START (its height and the
/// exact length of its canonical bytes) and then CHUNKs of at most `piece_bytes`, in order.
pub struct AgcPiecesRpcService {
    inner: AgcSyncRpcService,
    /// `false` only on a LocalNet leg's build (see `pieces_service_enabled`): every call is then `unsupported_method`.
    enabled: bool,
}

impl AgcPiecesRpcService {
    /// Serve (`true`, the default) or answer every call `unsupported_method` (`false`): the ten-node leg's peer WITHOUT version 2, and a test of it.
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }
}

#[tari_comms::async_trait]
impl AgcPiecesService for AgcPiecesRpcService {
    async fn sync_agc_block_pieces(&self, request: Request<AgcBlockPiecesRequest>) -> Result<Streaming<AgcBlockPiece>, RpcStatus> {
        if !self.enabled {
            return Err(RpcStatus::unsupported_method("t/agcsync/2 is not served by this node"));
        }
        let svc = &self.inner;
        let peer = tari_utilities::ByteArray::as_bytes(request.context().peer_node_id()).to_vec();
        let source = request.context().source_bucket();
        let chosen = svc.is_chosen(&peer, request.context().session_priority());
        // The same order as `sync_agc_blocks`: a banned peer opens no stream, before anything is read or clamped.
        if svc.is_banned(&peer) {
            return Err(RpcStatus::forbidden("this peer is banned for a while"));
        }
        let AgcBlockPiecesRequest { start_height, count } = request.into_message();
        let (start, count) = svc.clamp(start_height, count, MAX_AGC_SYNC_BLOCKS).await?;
        if count == 0 {
            return Ok(Streaming::empty());
        }
        // The SAME per-peer stream session as version 1: a second stream (of either version) from one peer is `forbidden`.
        let session = svc.open_session(&peer, source, ServingKind::Bodies, chosen)?;
        // A small channel: at most a few pieces are in flight beyond the block being read (I-10).
        let (tx, rx) = mpsc::channel(4);
        let driver = svc.driver()?;
        let budget = svc.response_budget;
        let piece_bytes = svc.piece_bytes.max(1);
        // Story 15.3 (I-10): version 2 draws on the SAME node-wide serving budget as version 1, so the pieces path is no way around it.
        let serving = svc.serving.clone();
        let clock = svc.clock.clone();
        let idle = svc.stream_idle_limit;
        task::spawn(async move {
            // A request that starts below a pruning node's floor is answered with `not_found("pruned below F")` as the FIRST item, never an empty stream.
            if let Some(refused) = pruned_refusal(&driver, start).await {
                drop(session);
                let _ = tx.send(Err(refused)).await;
                return;
            }
            let mut pace = StreamPace::new(tx.max_capacity()).of(&session.session);
            let mut session = Some(session);
            let mut sent: u64 = 0;
            let end = start.saturating_add(count);
            for height in start..end {
                // The requester has gone: stop reading for nobody.
                if tx.is_closed() {
                    return;
                }
                // Story 15.3: see `sync_agc_headers`. Checked between blocks, never inside one, so the budget never cuts a block off half-sent (the rate floor can: Story 20.12b).
                if serving.remaining_for(ServingKind::Bodies, chosen, clock()) == 0 {
                    if sent == 0 {
                        serving.note_refusal();
                        log_serving_spent(&serving, clock(), "pieces stream");
                        drop(session.take());
                        let _ = tx.send(Err(spent_status())).await;
                    }
                    return;
                }
                let d = driver.clone();
                // One block's bytes at a time: the next block is not read before the last piece of this one is sent.
                let bytes = match task::spawn_blocking(move || d.block_bytes_at(height)).await {
                    Ok(Ok(Some(bytes))) => bytes,
                    other => {
                        let status = match other {
                            Ok(Ok(Some(_))) => unreachable!("matched above"),
                            Ok(Ok(None)) => not_held_status(&driver, height).await,
                            Ok(Err(e)) => {
                                warn!(target: LOG_TARGET, "serving block {height} in pieces: {e}");
                                RpcStatus::general("the AGC chain model could not answer")
                            },
                            Err(e) => RpcStatus::general(&format!("the AGC chain model task failed: {e}")),
                        };
                        drop(session.take());
                        let _ = tx.send(Err(status)).await;
                        return;
                    },
                };
                sent = sent.saturating_add(bytes.len() as u64);
                serving.charge(bytes.len() as u64, clock());
                // The response budget (I-10): stop after the block that crossed it. The requester asks again from where it stopped.
                let last = sent >= budget || height + 1 >= end;
                let head = Ok(start_piece(height, bytes.len() as u64));
                let size = wire_len(&head);
                if !send_or_give_up(&tx, head, size, idle, &mut pace).await {
                    return;
                }
                let chunks = bytes.len().div_ceil(piece_bytes);
                for (i, chunk) in bytes.chunks(piece_bytes).enumerate() {
                    if last && i + 1 == chunks {
                        // The place is freed BEFORE the last item is sent: a requester that has read it may ask for the next range at once.
                        drop(session.take());
                    }
                    let piece = Ok(chunk_piece(i as u64, chunk.to_vec()));
                    let size = wire_len(&piece);
                    if !send_or_give_up(&tx, piece, size, idle, &mut pace).await {
                        return;
                    }
                }
                if last {
                    return;
                }
            }
        });
        Ok(Streaming::new(rx))
    }
}

/// Story 28.9: a split request matched nothing; `asked` is its lowest point and `ours` this node's genesis. True when the request reaches height 0 and names
/// another block there: the two chains do not start from the same genesis.
fn starts_elsewhere(asked: Option<(u64, &[u8])>, ours: Option<&[u8]>) -> bool {
    matches!((asked, ours), (Some((0, theirs)), Some(ours)) if theirs != ours)
}

#[cfg(test)]
mod fetch_cache_tests {
    use super::*;

    fn key(n: u8) -> (u64, FixedHash) {
        (u64::from(n), FixedHash::from([n; 32]))
    }

    fn put(c: &mut FetchCache<u8>, n: u8, bytes: u64) {
        let (h, x) = key(n);
        c.put(h, x, Arc::new(n), bytes);
    }

    fn has(c: &mut FetchCache<u8>, n: u8) -> bool {
        let (h, x) = key(n);
        c.get(h, &x).is_some()
    }

    /// Story 16.16 review: the cache evicts by BYTES as well as by slots. Two entries (fewer than `FETCH_CACHE_SLOTS`) whose read lengths sum past
    /// `FETCH_CACHE_BYTES` cannot both stay: the oldest goes, the newest stays, and a single entry larger than the bound is still kept whole.
    #[test]
    fn story_16_16_the_fetch_cache_evicts_by_bytes_with_slots_to_spare() {
        assert!(FETCH_CACHE_SLOTS > 2);
        let big = FETCH_CACHE_BYTES / 2 + 1;
        let mut c = FetchCache::<u8>::default();
        put(&mut c, 1, big);
        put(&mut c, 2, big);
        assert!(!has(&mut c, 1), "the oldest entry was dropped to fit the byte bound");
        assert!(has(&mut c, 2), "the newest stays");
        // under the bound both stay
        let mut c = FetchCache::<u8>::default();
        put(&mut c, 1, FETCH_CACHE_BYTES / 2);
        put(&mut c, 2, FETCH_CACHE_BYTES / 2);
        assert!(has(&mut c, 1) && has(&mut c, 2), "exactly the bound is kept");
        // one entry over the bound by itself is kept (one block at the ceiling is the largest that exists, and the newest always stays)
        let mut c = FetchCache::<u8>::default();
        put(&mut c, 3, FETCH_CACHE_BYTES * 2);
        assert!(has(&mut c, 3));
        // a touched entry is protected from a byte eviction: 1 is touched, so 2 (now the oldest) goes when 3 arrives
        let mut c = FetchCache::<u8>::default();
        put(&mut c, 1, FETCH_CACHE_BYTES / 2);
        put(&mut c, 2, FETCH_CACHE_BYTES / 4);
        assert!(has(&mut c, 1));
        put(&mut c, 3, FETCH_CACHE_BYTES / 2);
        assert!(has(&mut c, 1) && has(&mut c, 3) && !has(&mut c, 2));
    }
}

/// ⭐ **Story 20.12a (D-834, E9): two free identities cannot keep an honest push out.** The REAL service handlers over a stand-in chain model:
/// every pushed header here is either one the model holds ("already known"), one far enough ahead to need a sync, or one that builds on its
/// tip (added). A call can be held inside the model, which is how a slot is held by a push "in judgement". Time is virtual.
#[cfg(test)]
mod story_20_12a_tests {
    use std::{
        net::{IpAddr, Ipv4Addr},
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Condvar,
        },
        time::Duration,
    };

    use tari_comms::connection_manager::PoolAddressGroup;

    use super::*;
    use crate::{
        agc_service::{
            junk_defence::{JunkProofDefence, GRADUATION_VALID},
            AgcMempoolError,
        },
        chain_storage::{
            agc_state::AgcStateError,
            foundation::{FoundationPaymentError, FoundationStoreError},
        },
        base_node::sync::agc_sync::push_slots::{FREE_PUSHES_PER_RANGE, FREE_PUSH_WINDOW, MAX_CONCURRENT_PUSH_CALLS},
        base_node::sync::agc_sync::{MAX_CONCURRENT_RELAY_CALLS, MAX_RELAY_CALLS_PER_PEER},
        blocks::genesis_block::get_agc_genesis_block,
        chain_storage::chain_model_driver::{
            DriverHealth,
            DrivenBlock,
            DrivenForkChoice,
            DrivenReorg,
            DrivenTemplate,
            DrivenTip,
        },
    };

    const NET: tari_common::configuration::Network = tari_common::configuration::Network::LocalNet;
    const TIP_HEIGHT: u64 = 10;

    #[derive(Default)]
    struct Model {
        /// While set, a call that reaches the model waits until `release`.
        hold: AtomicBool,
        held: AtomicUsize,
        released: Mutex<bool>,
        wake: Condvar,
        /// Blocks judged: calls that reached the model.
        judged: AtomicUsize,
        /// While set, the model fails: this node's own fault.
        broken: AtomicBool,
        /// The pool's real junk budget, on the test's clock, when a test sets it.
        junk: Mutex<Option<Junk>>,
    }

    struct Junk {
        defence: JunkProofDefence<Vec<u8>>,
        now: Arc<Mutex<Instant>>,
        start: Instant,
    }

    /// The first byte of a payment whose proof fails; any other payment is good.
    const BAD_PROOF: u8 = 1;
    const BAD_CITY_SIGNATURE: u8 = 2;
    const BAD_FOUNDATION_SIGNATURE: u8 = 3;
    const STALE_ITEM: u8 = 4;

    impl Model {
        fn release(&self) {
            *self.released.lock().unwrap() = true;
            self.wake.notify_all();
        }
    }

    impl ChainModelDriver for Model {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            Ok(Some(DrivenTip { height: TIP_HEIGHT, hash: FixedHash::from([7; 32]) }))
        }

        fn max_whole_block_bytes(&self) -> Result<u128, DriverError> {
            self.judged.fetch_add(1, Ordering::SeqCst);
            if self.broken.load(Ordering::SeqCst) {
                return Err(DriverError::Unavailable("broken".to_string()));
            }
            if self.hold.load(Ordering::SeqCst) {
                self.held.fetch_add(1, Ordering::SeqCst);
                let mut released = self.released.lock().unwrap();
                while !*released {
                    released = self.wake.wait(released).unwrap();
                }
            }
            Ok(u128::MAX)
        }

        fn hash_at(&self, _: u64) -> Result<Option<FixedHash>, DriverError> {
            Ok(Some(get_agc_genesis_block(NET).header.hash_for_network(NET)))
        }

        /// The order of `AgcMempool::submit_from`: the ban, the budget, the proof, the record and the refund.
        fn submit_payment(&self, wire: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
            let mut junk = self.junk.lock().unwrap();
            let Some(Junk { defence, now, start }) = junk.as_mut() else { return Ok(()) };
            let ms = now.lock().unwrap().duration_since(*start).as_millis() as u64;
            if defence.is_banned(&sender, ms) {
                return Err(PaymentSubmitError::Banned("SenderBanned".into()));
            }
            if defence.admit_verification(&sender, ms).is_err() {
                return Err(PaymentSubmitError::Busy("OverBudget".into()));
            }
            if wire[0] == BAD_PROOF {
                let reason = RejectReason::ProofVerificationFailed;
                defence.record(&sender, Err(&reason), ms);
                return Err(PaymentSubmitError::Refused(format!("{reason:?}")));
            }
            defence.record(&sender, Ok(()), ms);
            defence.refund_verification(&sender, ms);
            Ok(())
        }

        /// The first byte says how the item is refused, in the words the pool's own errors print; any other item is admitted.
        fn submit_item(&self, _: DrivenItemKind, wire: Vec<u8>, _: Vec<u8>) -> Result<(), PaymentSubmitError> {
            let error = match wire[0] {
                BAD_CITY_SIGNATURE => AgcMempoolError::ItemRefused(AgcStateError::Item {
                    kind: "award",
                    index: 0,
                    reason: "the signature does not verify under the city's own key",
                }),
                BAD_FOUNDATION_SIGNATURE => AgcMempoolError::ItemRefused(AgcStateError::Foundation(FoundationStoreError::Payment(
                    FoundationPaymentError::BadSignature { index: 0 },
                ))),
                STALE_ITEM => AgcMempoolError::ItemPending,
                _ => return Ok(()),
            };
            Err(PaymentSubmitError::Refused(error.to_string()))
        }

        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            unreachable!("not a push's call")
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            Ok(DrivenBlock {
                height: TIP_HEIGHT + 1,
                hash: FixedHash::from([8; 32]),
                note_root: [0; 32],
                leaves_appended: 0,
                coinbase_amount: 0,
                width_penalty: 0,
                writes: 0,
            })
        }

        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            unreachable!("not a push's call")
        }

        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            unreachable!("not a push's call")
        }

        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
            unreachable!("not a push's call")
        }

        fn health(&self) -> Result<DriverHealth, DriverError> {
            unreachable!("not a push's call")
        }
    }

    /// The service over the model, with a clock the test moves.
    fn service() -> (AgcSyncRpcService, Arc<Model>, Arc<Mutex<Instant>>) {
        let model = Arc::new(Model::default());
        let now = Arc::new(Mutex::new(Instant::now()));
        let clock = now.clone();
        let svc = AgcSyncRpcService::new(Some(model.clone() as Arc<dyn ChainModelDriver>))
            .with_network(NET)
            .with_serving_clock(Arc::new(move || *clock.lock().unwrap()));
        (svc, model, now)
    }

    /// A header the model holds: the push is answered "already known".
    fn known() -> Vec<u8> {
        borsh::to_vec(&get_agc_genesis_block(NET).header).unwrap()
    }

    /// A header at `height` on the model's tip hash.
    fn at(height: u64) -> Vec<u8> {
        let mut header = get_agc_genesis_block(NET).header;
        header.height = height;
        header.prev_hash = FixedHash::from([7; 32]);
        borsh::to_vec(&header).unwrap()
    }

    fn range(n: u8) -> PoolAddressGroup {
        PoolAddressGroup::Ip(IpAddr::V4(Ipv4Addr::new(203, n, 0, 0)))
    }

    fn stranger(n: u8) -> SessionOrigin {
        SessionOrigin { dialled: false, range: Some(range(n)) }
    }

    fn dialled(n: u8) -> SessionOrigin {
        SessionOrigin { dialled: true, range: Some(range(n)) }
    }

    async fn item(svc: &AgcSyncRpcService, who: u8, origin: SessionOrigin, first_byte: u8) -> u32 {
        let request = AgcRelayItemRequest { kind: KIND_AWARD, wire: vec![first_byte] };
        svc.relay_item_from(vec![who; 32], origin, request).await.unwrap().into_message().outcome
    }

    /// An address range has so many wrong signatures a minute, whatever node ids send them. A stale item is not counted, nor is a peer this node
    /// chose, and the window ends.
    #[tokio::test]
    async fn an_address_range_is_held_to_its_wrong_signatures_and_nobody_else_is() {
        let (svc, _model, now) = service();
        for i in 0..200u8 {
            assert_eq!(item(&svc, i, stranger(3), STALE_ITEM).await, OUTCOME_REFUSED);
        }
        assert_eq!(item(&svc, 1, stranger(3), 0).await, OUTCOME_ACCEPTED, "stale items cost a range nothing");
        for i in 0..ITEM_BAD_SIGNATURES_PER_RANGE {
            let byte = if i % 2 == 0 { BAD_CITY_SIGNATURE } else { BAD_FOUNDATION_SIGNATURE };
            assert_eq!(item(&svc, i as u8, stranger(1), byte).await, OUTCOME_REFUSED, "{i}");
        }
        assert_eq!(item(&svc, 200, stranger(1), BAD_CITY_SIGNATURE).await, OUTCOME_BUSY, "a new identity of the range buys nothing");
        assert_eq!(item(&svc, 201, stranger(1), 0).await, OUTCOME_BUSY);
        assert_eq!(item(&svc, 202, stranger(2), 0).await, OUTCOME_ACCEPTED, "another range is untouched");
        assert_eq!(item(&svc, 203, dialled(1), 0).await, OUTCOME_ACCEPTED, "a peer this node dialled is not counted");
        *now.lock().unwrap() += FREE_PUSH_WINDOW;
        assert_eq!(item(&svc, 204, stranger(1), 0).await, OUTCOME_ACCEPTED);
    }

    async fn push(svc: &AgcSyncRpcService, who: u8, origin: SessionOrigin, block: Vec<u8>) -> u32 {
        svc.push_block_from(vec![who; 32], origin, AgcPushBlockRequest { block }).await.unwrap().into_message().outcome
    }

    /// Starts one push by each of the two attackers and returns when each is either held inside the model or has been answered.
    async fn two_attackers_in_flight(svc: &AgcSyncRpcService, model: &Arc<Model>) -> Vec<task::JoinHandle<u32>> {
        *model.released.lock().unwrap() = false;
        model.hold.store(true, Ordering::SeqCst);
        let before = model.held.load(Ordering::SeqCst);
        let calls: Vec<_> = [1u8, 2]
            .into_iter()
            .map(|who| {
                let svc = svc.clone();
                tokio::spawn(async move { push(&svc, who, stranger(who), known()).await })
            })
            .collect();
        while model.held.load(Ordering::SeqCst) - before + calls.iter().filter(|c| c.is_finished()).count() < calls.len() {
            task::yield_now().await;
        }
        model.hold.store(false, Ordering::SeqCst);
        calls
    }

    async fn finish(model: &Model, calls: Vec<task::JoinHandle<u32>>) {
        model.release();
        for call in calls {
            call.await.unwrap();
        }
    }

    /// The failing test of the story, the dialled half. Two inbound identities have their "already known" pushes in judgement; a peer this
    /// node dialled is still judged, in the reserved slot, while an undialled one is told to sync (the general share is what it was).
    #[tokio::test]
    async fn story_20_12a_two_identities_pushing_already_known_blocks_do_not_keep_a_dialled_peer_out() {
        let (svc, model, _now) = service();
        let calls = two_attackers_in_flight(&svc, &model).await;
        let held = svc.push_slots().held();
        let stranger_answer = push(&svc, 8, stranger(8), known()).await;
        let dialled_answer = push(&svc, 9, dialled(9), known()).await;
        // released before any assertion, so a failure cannot leave a call held in the model
        finish(&model, calls).await;
        assert_eq!(held, MAX_CONCURRENT_PUSH_CALLS);
        assert_eq!(stranger_answer, PUSH_NEEDS_SYNC);
        assert_eq!(dialled_answer, PUSH_ALREADY_KNOWN, "a dialled peer is judged while strangers hold the general slots");
    }

    /// The failing test of the story, the loop. The two identities loop until their ranges have used their window; from then on they take no
    /// slot, so an honest peer the node never dialled is judged while they keep calling.
    #[tokio::test]
    async fn story_20_12a_two_identities_looping_already_known_pushes_do_not_keep_an_honest_push_out() {
        let (svc, model, _now) = service();
        for _ in 0..FREE_PUSHES_PER_RANGE {
            for who in [1u8, 2] {
                assert_eq!(push(&svc, who, stranger(who), known()).await, PUSH_ALREADY_KNOWN);
            }
        }
        let calls = two_attackers_in_flight(&svc, &model).await;
        let honest = push(&svc, 8, stranger(8), known()).await;
        finish(&model, calls).await;
        assert_eq!(honest, PUSH_ALREADY_KNOWN, "an honest peer the node never dialled has the general slots");
        let judged = model.judged.load(Ordering::SeqCst);
        assert_eq!(push(&svc, 1, stranger(1), known()).await, PUSH_NEEDS_SYNC, "the attacker's range is spent");
        assert_eq!(push(&svc, 3, stranger(1), known()).await, PUSH_NEEDS_SYNC, "and a new identity of that range buys nothing");
        assert_eq!(model.judged.load(Ordering::SeqCst), judged, "a spent range costs no judgement");
    }

    /// The window ends with (simulated) time, and the budget is never exceeded inside it, for "needs sync" as for "already known".
    #[tokio::test]
    async fn story_20_12a_a_range_gets_its_budget_of_unproductive_pushes_and_it_returns_when_the_window_ends() {
        let (svc, model, now) = service();
        for i in 0..FREE_PUSHES_PER_RANGE {
            let (block, want) = if i % 2 == 0 { (known(), PUSH_ALREADY_KNOWN) } else { (at(TIP_HEIGHT + 5), PUSH_NEEDS_SYNC) };
            assert_eq!(push(&svc, i as u8, stranger(1), block).await, want);
        }
        assert_eq!(push(&svc, 200, stranger(1), known()).await, PUSH_NEEDS_SYNC);
        assert_eq!(model.judged.load(Ordering::SeqCst), FREE_PUSHES_PER_RANGE as usize, "never more than the budget is judged");
        assert_eq!(push(&svc, 201, stranger(2), known()).await, PUSH_ALREADY_KNOWN, "another range is untouched");
        *now.lock().unwrap() += FREE_PUSH_WINDOW - Duration::from_secs(1);
        assert_eq!(push(&svc, 202, stranger(1), known()).await, PUSH_NEEDS_SYNC);
        *now.lock().unwrap() += Duration::from_secs(1);
        assert_eq!(push(&svc, 203, stranger(1), known()).await, PUSH_ALREADY_KNOWN);
    }

    /// A range is not charged for a push that found no slot, nor for one this node itself could not judge.
    #[tokio::test]
    async fn story_20_12a_a_refusal_that_is_not_the_pushers_doing_costs_its_range_nothing() {
        let (svc, model, _now) = service();
        let svc = svc.with_free_push_window(FREE_PUSH_WINDOW, 1);
        let slots = svc.push_slots();
        let a = slots.try_acquire(b"a").unwrap();
        let b = slots.try_acquire(b"b").unwrap();
        for _ in 0..3 {
            assert_eq!(push(&svc, 1, stranger(1), known()).await, PUSH_NEEDS_SYNC, "general slots full");
        }
        drop((a, b));
        model.broken.store(true, Ordering::SeqCst);
        for _ in 0..3 {
            let request = AgcPushBlockRequest { block: at(TIP_HEIGHT + 1) };
            assert!(svc.push_block_from(vec![1; 32], stranger(1), request).await.is_err(), "the node's own failure");
        }
        model.broken.store(false, Ordering::SeqCst);
        assert_eq!(push(&svc, 1, stranger(1), known()).await, PUSH_ALREADY_KNOWN, "the range still has its one");
        assert_eq!(push(&svc, 1, stranger(1), known()).await, PUSH_NEEDS_SYNC);
    }

    async fn relay(svc: &AgcSyncRpcService, who: u8, origin: SessionOrigin) -> u32 {
        let request = AgcRelayItemRequest { kind: KIND_PAYMENT, wire: vec![0] };
        svc.relay_item_from(vec![who; 32], origin, request).await.unwrap().into_message().outcome
    }

    /// The service in front of the pool's real junk budget.
    fn service_with_junk_budget() -> (AgcSyncRpcService, Arc<Mutex<Instant>>) {
        let (svc, model, now) = service();
        let start = *now.lock().unwrap();
        *model.junk.lock().unwrap() = Some(Junk { defence: JunkProofDefence::new(0), now: now.clone(), start });
        (svc, now)
    }

    async fn pay(svc: &AgcSyncRpcService, who: u32, origin: SessionOrigin, first_byte: u8) -> u32 {
        let mut sender = vec![0xaa; 32];
        sender[..4].copy_from_slice(&who.to_be_bytes());
        let request = AgcRelayItemRequest { kind: KIND_PAYMENT, wire: vec![first_byte] };
        svc.relay_item_from(sender, origin, request).await.unwrap().into_message().outcome
    }

    /// Ten seconds of bad proofs from 120 identities on `ranges` address ranges, ten each a second, a banned one replaced by a fresh one at once. Twice a
    /// second `honest(n)` names a sender that offers a good payment. Returns when, in milliseconds, one was not admitted.
    async fn put_off_under_a_flood(
        svc: &AgcSyncRpcService,
        now: &Mutex<Instant>,
        ranges: u8,
        honest: impl Fn(u32) -> (u32, SessionOrigin),
    ) -> Vec<u64> {
        const IDENTITIES: u32 = 120;
        let mut next = 1_000_000;
        let mut ids: Vec<u32> = (0..IDENTITIES).map(|i| next + i).collect();
        next += IDENTITIES;
        let mut put_off = Vec::new();
        for tick in 0..100u32 {
            for (i, id) in ids.iter_mut().enumerate() {
                if pay(svc, *id, stranger((i % usize::from(ranges)) as u8), BAD_PROOF).await == OUTCOME_BANNED {
                    *id = next;
                    next += 1;
                }
            }
            if tick % 5 == 0 {
                let (who, origin) = honest(tick);
                if pay(svc, who, origin, 0).await != OUTCOME_ACCEPTED {
                    put_off.push(u64::from(tick) * 100);
                }
            }
            *now.lock().unwrap() += Duration::from_millis(100);
        }
        put_off
    }

    /// Bad proofs from any number of fresh identities and ranges do not keep out a peer this node dialled or its operator named, though it
    /// has no payment history yet (every honest offer here is by a new sender).
    #[tokio::test]
    async fn dw_1073_a_chosen_newcomers_payment_is_admitted_during_a_flood_of_bad_proofs() {
        let (svc, now) = service_with_junk_budget();
        let put_off = put_off_under_a_flood(&svc, &now, 120, |n| (n, dialled(200))).await;
        assert_eq!(put_off, Vec::<u64>::new(), "a dialled newcomer");

        let (svc, now) = service_with_junk_budget();
        let mut named = vec![0xaa; 32];
        named[..4].copy_from_slice(&7u32.to_be_bytes());
        let svc = svc.with_chosen_peers(vec![named]);
        let put_off = put_off_under_a_flood(&svc, &now, 120, |_| (7, stranger(200))).await;
        assert_eq!(put_off, Vec::<u64>::new(), "a named peer that connected in");
    }

    /// A flood from a few address ranges, however many identities it uses, does not keep out a newcomer this node never dialled.
    /// The bound, from the constants: four ranges have 4 x 16 failed proofs, the strangers' burst is 52 and 26 come back a second, so within one second.
    #[tokio::test]
    async fn dw_1073_a_newcomer_nobody_dialled_is_admitted_beside_a_flood_from_a_few_ranges() {
        let (svc, now) = service_with_junk_budget();
        let put_off = put_off_under_a_flood(&svc, &now, 4, |n| (n, stranger(200))).await;
        assert!(put_off.iter().all(|ms| *ms < 1_000), "put off at {put_off:?} ms");
    }

    /// The honest side: with no flood, any number of newcomers behind one address are admitted, and a peer with a payment history is admitted
    /// during the widest flood although nobody chose it.
    #[tokio::test]
    async fn dw_1073_honest_strangers_do_not_meet_the_limit() {
        let (svc, now) = service_with_junk_budget();
        for who in 0..300 {
            assert_eq!(pay(&svc, who, stranger(1), 0).await, OUTCOME_ACCEPTED, "newcomer {who} of one range, all in one instant");
        }
        for _ in 0..GRADUATION_VALID {
            assert_eq!(pay(&svc, 5_000, stranger(1), 0).await, OUTCOME_ACCEPTED);
        }
        let put_off = put_off_under_a_flood(&svc, &now, 120, |_| (5_000, stranger(1))).await;
        assert_eq!(put_off, Vec::<u64>::new());
    }

    /// A peer that earned its history while this node was connected to it by its own dial keeps it when it next connects in.
    #[tokio::test]
    async fn dw_1073_a_history_earned_while_dialled_holds_after_an_inbound_reconnect() {
        let (svc, now) = service_with_junk_budget();
        for _ in 0..GRADUATION_VALID {
            assert_eq!(pay(&svc, 5_000, dialled(1), 0).await, OUTCOME_ACCEPTED);
        }
        let put_off = put_off_under_a_flood(&svc, &now, 120, |_| (5_000, stranger(1))).await;
        assert_eq!(put_off, Vec::<u64>::new());
    }

    /// Which answers of the pool mean that a proof was checked and its cost kept.
    #[test]
    fn dw_1073_only_a_checked_proof_is_charged() {
        let refused = |r: RejectReason| proof_outcome(&Err(PaymentSubmitError::Refused(format!("{r:?}"))));
        assert_eq!(refused(RejectReason::ProofVerificationFailed), ProofOutcome::Failed);
        let undecodable = || RejectReason::ProofDecodeRejected(agc_plonk_verifier::Error::ProofLength { got: 7 });
        assert_eq!(refused(undecodable()), ProofOutcome::Failed);
        assert_eq!(refused(RejectReason::RootNotInWindow), ProofOutcome::NotChecked);
        assert_eq!(refused(RejectReason::NullifierAlreadySpent), ProofOutcome::NotChecked);
        let text = |t: &str| proof_outcome(&Err(PaymentSubmitError::Refused(t.into())));
        assert_eq!(text(HELD_BESIDE_REASON), ProofOutcome::Kept, "a conflict is verified once and held");
        assert_eq!(text(&format!("{:?}", MempoolRejectReason::NullifierConflict)), ProofOutcome::NotChecked, "a copy is a lookup");
        assert_eq!(proof_outcome(&Err(PaymentSubmitError::Busy(String::new()))), ProofOutcome::NotChecked);
        assert_eq!(proof_outcome(&Ok(())), ProofOutcome::Admitted);
    }

    /// Every general relay slot, held by two peers the node did not choose.
    fn hold_general_relay_slots(svc: &AgcSyncRpcService) -> Vec<PushSlot> {
        let slots = svc.relay_slots();
        (0..MAX_CONCURRENT_RELAY_CALLS as u8)
            .map(|i| slots.try_acquire(&[1 + i / MAX_RELAY_CALLS_PER_PEER as u8; 32]).unwrap())
            .collect()
    }

    #[tokio::test]
    async fn dw_2404_a_named_peer_is_admitted_while_other_peers_hold_every_general_relay_slot() {
        let (svc, _model, _now) = service();
        let svc = svc.with_chosen_peers(vec![vec![9; 32]]);
        let _held = hold_general_relay_slots(&svc);
        assert_eq!(relay(&svc, 9, stranger(9)).await, OUTCOME_ACCEPTED, "a named peer has slots of its own");
        assert_eq!(relay(&svc, 8, stranger(8)).await, OUTCOME_BUSY, "the general share is what it was");
    }

    #[tokio::test]
    async fn dw_2404_a_dialled_peer_is_admitted_while_other_peers_hold_every_general_relay_slot() {
        let (svc, _model, _now) = service();
        let held = hold_general_relay_slots(&svc);
        assert_eq!(relay(&svc, 9, dialled(9)).await, OUTCOME_ACCEPTED, "a dialled peer has slots of its own");
        assert_eq!(relay(&svc, 8, stranger(8)).await, OUTCOME_BUSY, "the general share is what it was");
        // The kept slots are bounded too: with both kinds held, a chosen peer is told busy.
        let slots = svc.relay_slots();
        let _a = slots.try_acquire_for(&[10; 32], true).unwrap();
        let _b = slots.try_acquire_for(&[10; 32], true).unwrap();
        assert!(slots.try_acquire_for(&[10; 32], true).is_none(), "one peer holds at most its share of both kinds");
        assert_eq!(relay(&svc, 9, dialled(9)).await, OUTCOME_BUSY);
        assert_eq!(slots.held(), held.len() + MAX_RELAY_CALLS_PER_PEER);
    }

    /// The service as the node builds it takes `force_sync_peers`: a listed peer is judged in the reserved slot, an unlisted one is not.
    #[tokio::test]
    async fn story_20_12a_the_nodes_service_gives_a_listed_peer_the_reserved_slot() {
        let model = Arc::new(Model::default());
        let svc = node_service(Some(model as Arc<dyn ChainModelDriver>), NET, vec![vec![77; 32]], false);
        let slots = svc.push_slots();
        let _a = slots.try_acquire(b"a").unwrap();
        let _b = slots.try_acquire(b"b").unwrap();
        assert_eq!(push(&svc, 8, stranger(1), known()).await, PUSH_NEEDS_SYNC);
        assert_eq!(push(&svc, 77, stranger(1), known()).await, PUSH_ALREADY_KNOWN);
    }

    /// The honest controls: a push that adds a block is never counted; a dialled peer, a `force_sync_peers` peer and a source with no range
    /// (loopback, exempt) are not limited; with no attacker a stranger and a dialled peer are both served as before.
    #[tokio::test]
    async fn story_20_12a_honest_pushes_are_not_limited() {
        let (svc, _model, _now) = service();
        let svc = svc.with_free_push_window(FREE_PUSH_WINDOW, 3).with_chosen_peers(vec![vec![77; 32]]);
        for _ in 0..10 {
            assert_eq!(push(&svc, 1, stranger(1), at(TIP_HEIGHT + 1)).await, PUSH_ADDED, "a push that adds a block costs its range nothing");
        }
        for _ in 0..10 {
            assert_eq!(push(&svc, 2, dialled(1), known()).await, PUSH_ALREADY_KNOWN);
            assert_eq!(push(&svc, 77, stranger(1), known()).await, PUSH_ALREADY_KNOWN, "named by force_sync_peers");
            assert_eq!(push(&svc, 3, SessionOrigin::default(), known()).await, PUSH_ALREADY_KNOWN, "no range to count");
        }
        for _ in 0..3 {
            assert_eq!(push(&svc, 4, stranger(1), known()).await, PUSH_ALREADY_KNOWN, "none of the above spent the range's three");
        }
        assert_eq!(push(&svc, 4, stranger(1), known()).await, PUSH_NEEDS_SYNC);
        assert_eq!(svc.push_slots().held(), 0);
    }

    /// Story 28.9: a split request whose genesis is another one is counted (the node then says so on its console). A request that shares a block, or does
    /// not reach height 0, is not.
    #[tokio::test]
    async fn story_28_9_a_split_request_from_another_genesis_is_counted() {
        use tari_comms::protocol::rpc::mock::RpcRequestMock;

        use crate::{
            base_node::sync::agc_sync::other_genesis_count,
            proto::base_node::{AgcChainPoint, AgcFindChainSplitRequest},
            test_helpers::create_peer_manager,
        };

        let ours = get_agc_genesis_block(NET).header.hash_for_network(NET);
        assert!(starts_elsewhere(Some((0, &[2; 32])), Some(ours.as_slice())));
        assert!(!starts_elsewhere(Some((0, ours.as_slice())), Some(ours.as_slice())), "the same genesis");
        assert!(!starts_elsewhere(Some((4, &[2; 32])), Some(ours.as_slice())), "not the genesis point");
        assert!(!starts_elsewhere(Some((0, &[2; 32])), None), "a node with no genesis yet says nothing");

        let (svc, _model, _now) = service();
        let mock = RpcRequestMock::new(create_peer_manager());
        let node = tari_comms::peer_manager::NodeId::try_from(&[1u8; 13][..]).expect("13 bytes");
        let points = vec![AgcChainPoint { height: 10, hash: vec![1; 32] }, AgcChainPoint { height: 0, hash: vec![2; 32] }];
        let before = other_genesis_count();
        let request = mock.request_with_context(node, AgcFindChainSplitRequest { points });
        assert!(!svc.find_agc_chain_split(request).await.unwrap().into_message().found);
        assert!(other_genesis_count() > before);
    }

    /// The RPC methods 8 and 9 hand the admission what the server read from the session, not a default: with the general slots held, only
    /// a call on a dialled session is judged.
    #[tokio::test]
    async fn story_20_12a_the_rpc_methods_pass_the_sessions_origin_to_the_admission() {
        use tari_comms::protocol::rpc::mock::RpcRequestMock;

        use crate::test_helpers::create_peer_manager;

        let (svc, _model, _now) = service();
        let mock = RpcRequestMock::new(create_peer_manager());
        let node = |n: u8| tari_comms::peer_manager::NodeId::try_from(&[n; 13][..]).expect("13 bytes");
        let slots = svc.push_slots();
        let _a = slots.try_acquire(b"a").unwrap();
        let _b = slots.try_acquire(b"b").unwrap();
        for (origin, block_want, compact_want) in
            [(stranger(1), PUSH_NEEDS_SYNC, PUSH_NEEDS_SYNC), (dialled(1), PUSH_ALREADY_KNOWN, PUSH_REFUSED)]
        {
            let request = mock.request_with_origin(node(1), origin, AgcPushBlockRequest { block: known() });
            assert_eq!(svc.push_agc_block(request).await.unwrap().into_message().outcome, block_want);
            let junk = AgcPushCompactRequest { announcement: vec![1, 2, 3], payments: Vec::new() };
            let request = mock.request_with_origin(node(2), origin, junk);
            assert_eq!(svc.push_agc_compact_block(request).await.unwrap().into_message().outcome, compact_want);
        }
    }

    /// Method 9 shares the admission: the same range window and the same reserved slot.
    #[tokio::test]
    async fn story_20_12a_the_compact_push_is_admitted_by_the_same_rule() {
        let (svc, _model, _now) = service();
        let svc = svc.with_free_push_window(FREE_PUSH_WINDOW, 2);
        // an announcement that does not decode: refused, and counted against the range
        let junk = || AgcPushCompactRequest { announcement: vec![1, 2, 3], payments: Vec::new() };
        for _ in 0..2 {
            let r = svc.push_compact_block_from(vec![1; 32], stranger(1), junk()).await.unwrap().into_message();
            assert_eq!(r.outcome, PUSH_REFUSED);
        }
        let r = svc.push_compact_block_from(vec![2; 32], stranger(1), junk()).await.unwrap().into_message();
        assert_eq!(r.outcome, PUSH_NEEDS_SYNC, "the range is spent: not even decoded");
        let slots = svc.push_slots();
        let _a = slots.try_acquire(b"a").unwrap();
        let _b = slots.try_acquire(b"b").unwrap();
        let r = svc.push_compact_block_from(vec![3; 32], stranger(2), junk()).await.unwrap().into_message();
        assert_eq!(r.outcome, PUSH_NEEDS_SYNC, "general slots full");
        let r = svc.push_compact_block_from(vec![4; 32], dialled(2), junk()).await.unwrap().into_message();
        assert_eq!(r.outcome, PUSH_REFUSED, "a dialled peer is judged in the reserved slot");
    }
}

/// ⭐ **Story 20.12b (D-834, DW-1130, DW-1142): streams that must move, with room kept for the peers the node chose.** The REAL service handlers over a
/// stand-in chain model. The drip tests run on tokio's paused clock, so a minute costs nothing.
#[cfg(test)]
mod story_20_12b_tests {
    use std::{
        net::{IpAddr, Ipv4Addr},
        time::Duration,
    };

    use tari_comms::{peer_manager::NodeId, protocol::rpc::mock::RpcRequestMock};
    use tari_utilities::ByteArray;
    use tokio::time;

    use super::*;
    use crate::{
        base_node::sync::agc_sync::push_slots::{
            HEADER_SERVING_BYTES,
            MAX_CONCURRENT_STREAMS,
            MAX_STREAMS_PER_ADDRESS,
            RESERVED_CHOSEN_SERVING_BYTES,
            RESERVED_CHOSEN_STREAMS,
            SERVING_WINDOW,
            SERVING_WINDOW_BYTES,
            STREAM_RATE_WINDOW,
        },
        blocks::genesis_block::get_agc_genesis_block,
        chain_storage::chain_model_driver::{
            DriverHealth,
            DrivenBlock,
            DrivenForkChoice,
            DrivenReorg,
            DrivenTemplate,
            DrivenTip,
        },
        test_helpers::create_peer_manager,
    };

    const NET: tari_common::configuration::Network = tari_common::configuration::Network::LocalNet;
    /// One item every 59 s: just inside the idle limit (DW-1130).
    const DRIP: Duration = Duration::from_secs(59);

    /// Holds a long chain of one block. `header_cost` is what reading one header costs.
    struct Archive {
        block: Vec<u8>,
        header_cost: u64,
    }

    impl ChainModelDriver for Archive {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            Ok(Some(DrivenTip { height: 100_000, hash: FixedHash::from([7; 32]) }))
        }

        fn block_bytes_at(&self, _: u64) -> Result<Option<Vec<u8>>, DriverError> {
            Ok(Some(self.block.clone()))
        }

        fn header_bytes_at(&self, _: u64) -> Result<Option<(Vec<u8>, u64)>, DriverError> {
            Ok(Some((self.block.clone(), self.header_cost)))
        }

        fn hash_at(&self, _: u64) -> Result<Option<FixedHash>, DriverError> {
            Ok(None)
        }

        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            unreachable!("not a stream's call")
        }

        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            unreachable!("not a stream's call")
        }

        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            unreachable!("not a stream's call")
        }

        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            unreachable!("not a stream's call")
        }

        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
            unreachable!("not a stream's call")
        }

        fn health(&self) -> Result<DriverHealth, DriverError> {
            unreachable!("not a stream's call")
        }
    }

    fn genesis_bytes() -> Vec<u8> {
        get_agc_genesis_block(NET).to_bytes().unwrap()
    }

    fn service_over(block: Vec<u8>, header_cost: u64) -> AgcSyncRpcService {
        AgcSyncRpcService::new(Some(Arc::new(Archive { block, header_cost }) as Arc<dyn ChainModelDriver>)).with_network(NET)
    }

    /// The same budget with nothing kept back for anyone: the reserve switched off.
    fn without_shares(service: AgcSyncRpcService) -> AgcSyncRpcService {
        service.with_serving_budget(SERVING_WINDOW, u64::MAX / 4, MAX_CONCURRENT_STREAMS)
    }

    fn node(n: u8) -> NodeId {
        NodeId::try_from(&[n; 13][..]).expect("13 bytes")
    }

    /// What the server says of the session's peer.
    const CHOSEN: bool = true;
    const STRANGER: bool = false;

    fn request<T>(mock: &RpcRequestMock, who: u8, priority: bool, msg: T) -> Request<T> {
        if priority {
            mock.request_as_priority(node(who), msg)
        } else {
            mock.request_with_context(node(who), msg)
        }
    }

    type Blocks = mpsc::Receiver<Result<proto::core::AgcBlock, RpcStatus>>;

    async fn open(service: &AgcSyncRpcService, mock: &RpcRequestMock, who: u8, priority: bool, count: u64) -> Result<Blocks, RpcStatus> {
        let request = request(mock, who, priority, AgcSyncBlocksRequest { start_height: 1, count });
        service.sync_agc_blocks(request).await.map(|s| s.into_inner())
    }

    /// The items of a stream read to its end, all of them blocks.
    async fn read_all(mut rx: Blocks) -> usize {
        let mut n = 0;
        while let Some(item) = rx.recv().await {
            item.expect("a block");
            n += 1;
        }
        n
    }

    /// Four address ranges, four streams each, every stream read at one item per 59 s. Returns how many were admitted; the readers run on.
    async fn drip_from_four_ranges(service: &AgcSyncRpcService, mock: &RpcRequestMock) -> usize {
        drip_from_ranges(service, mock, 4).await
    }

    /// The same from `ranges` address ranges.
    async fn drip_from_ranges(service: &AgcSyncRpcService, mock: &RpcRequestMock, ranges: u8) -> usize {
        let mut admitted = 0;
        for range in 0..ranges {
            let source = IpAddr::V4(Ipv4Addr::new(203, range, 113, 1));
            for i in 0..MAX_STREAMS_PER_ADDRESS as u8 {
                let request = mock.request_with_context_from(
                    node(1 + range * 8 + i),
                    Some(source),
                    AgcSyncBlocksRequest { start_height: 1, count: MAX_AGC_SYNC_BLOCKS },
                );
                let Ok(stream) = service.sync_agc_blocks(request).await else { continue };
                admitted += 1;
                let mut rx = stream.into_inner();
                tokio::spawn(async move {
                    loop {
                        time::sleep(DRIP).await;
                        if rx.recv().await.is_none() {
                            return;
                        }
                    }
                });
            }
        }
        admitted
    }

    /// **The failing test of the story (DW-1130).** With nothing reserved, four address ranges take all sixteen places and each takes one item per 59 s.
    /// The idle limit never fires; before this story the sixteen stayed held for 128 x 59 s, about two hours.
    #[tokio::test(start_paused = true)]
    async fn story_20_12b_a_reader_taking_one_item_per_59_s_from_four_address_ranges_keeps_all_sixteen_places() {
        let service = without_shares(service_over(genesis_bytes(), 1));
        let mock = RpcRequestMock::new(create_peer_manager());
        assert_eq!(drip_from_four_ranges(&service, &mock).await, MAX_CONCURRENT_STREAMS);
        let serving = service.serving_budget();
        time::sleep(Duration::from_secs(61)).await;
        assert_eq!(serving.streams_open(), MAX_CONCURRENT_STREAMS, "one pause is not judged");
        // the bound: a window of waiting and one more item
        time::sleep(STREAM_RATE_WINDOW + STREAM_IDLE_LIMIT).await;
        assert_eq!(serving.streams_open(), 0, "a stalled stream costs its holder its place");
        assert_eq!(service.stream_sessions().len(), 0);
    }

    /// The honest control, on the real pieces path: a THIN link (100,000 B/s) takes all thirty megabytes, over five minutes. The control of the control:
    /// the same path with small pieces read at one per 59 s is cut. (A 1 MiB piece every 59 s is about 17 KiB/s, above the floor, and is kept.)
    #[tokio::test(start_paused = true)]
    async fn story_20_12b_a_thin_link_reader_keeps_its_stream_to_the_end() {
        const BLOCKS: u64 = 10;
        let mock = RpcRequestMock::new(create_peer_manager());
        let all = BLOCKS as usize * 4; // a start and three chunks a block
        for (piece, drip) in [(BLOCK_PIECE_BYTES, None), (1024, Some(DRIP))] {
            let pieces = service_over(vec![7; 3 * piece], 1).with_piece_bytes(piece).pieces_service();
            let request = mock.request_with_context(node(1), AgcBlockPiecesRequest { start_height: 1, count: BLOCKS });
            let mut rx = pieces.sync_agc_block_pieces(request).await.expect("served").into_inner();
            let (began, mut got) = (time::Instant::now(), 0);
            while let Some(item) = rx.recv().await {
                let size = prost::Message::encoded_len(&item.expect("a piece")) as u64;
                got += 1;
                time::sleep(drip.unwrap_or_else(|| Duration::from_micros(size * 10))).await;
            }
            if drip.is_none() {
                assert!(began.elapsed() > STREAM_RATE_WINDOW * 2, "the floor was in force for the transfer: {:?}", began.elapsed());
                assert_eq!(got, all, "an honest thin reader is never evicted");
            } else {
                assert!(got < all, "the drip was cut after {got} of {all} pieces");
            }
        }
    }

    /// **DW-1142.** While free ids hold every place open to them, a chosen peer (the server's priority, or the operator's own list) is served and a
    /// stranger is refused; the same when strangers have spent their share of the serving bytes. A dialled session the server does not count (an induced
    /// dial) buys nothing.
    #[tokio::test]
    async fn story_20_12b_free_ids_cannot_take_the_places_or_bytes_kept_for_chosen_peers() {
        let service = service_over(genesis_bytes(), 1).with_chosen_peers(vec![node(200).as_bytes().to_vec()]);
        let at = Instant::now();
        let service = service.with_serving_clock(Arc::new(move || at));
        let mock = RpcRequestMock::new(create_peer_manager());
        let general = MAX_CONCURRENT_STREAMS - RESERVED_CHOSEN_STREAMS;
        let mut held = Vec::new();
        for who in 0..general as u8 {
            held.push(open(&service, &mock, who, STRANGER, MAX_AGC_SYNC_BLOCKS).await.expect("a general place"));
        }
        let refused = open(&service, &mock, 100, STRANGER, 5).await.expect_err("the strangers' places are taken");
        assert!(refused.details().contains("retry later"), "{}", refused.details());
        let induced = SessionOrigin { dialled: true, range: None };
        let request = mock.request_with_origin(node(104), induced, AgcSyncBlocksRequest { start_height: 1, count: 5 });
        service.sync_agc_blocks(request).await.expect_err("dialled, but not a peer the server counts");
        assert_eq!(read_all(open(&service, &mock, 101, CHOSEN, 5).await.expect("the server's priority")).await, 5);
        assert_eq!(read_all(open(&service, &mock, 200, STRANGER, 5).await.expect("the operator's peer")).await, 5);
        drop(held);
        while service.serving_budget().streams_open() > 0 {
            task::yield_now().await;
        }
        // the bytes
        service.serving_budget().charge(SERVING_WINDOW_BYTES - RESERVED_CHOSEN_SERVING_BYTES, at);
        open(&service, &mock, 102, STRANGER, 5).await.expect_err("the strangers' bytes are spent");
        assert_eq!(read_all(open(&service, &mock, 103, CHOSEN, 5).await.expect("the reserved bytes")).await, 5);
    }

    /// Header-only requesters cannot spend what block bodies need, nor what is kept for a chosen peer's headers.
    #[tokio::test]
    async fn story_20_12b_header_reads_cannot_spend_the_whole_serving_budget() {
        // one header read costs a whole response budget, so each request reads one
        let service = service_over(genesis_bytes(), MAX_AGC_SYNC_RESPONSE_BYTES);
        let at = Instant::now();
        let service = service.with_serving_clock(Arc::new(move || at));
        let mock = RpcRequestMock::new(create_peer_manager());
        let headers = |who: u8, priority: bool| {
            let request = request(&mock, who, priority, AgcSyncHeadersRequest { start_height: 1, count: 4 });
            let service = &service;
            async move {
                let mut rx = service.sync_agc_headers(request).await?.into_inner();
                let mut n = 0;
                while let Some(item) = rx.recv().await {
                    item?;
                    n += 1;
                }
                Ok::<usize, RpcStatus>(n)
            }
        };
        let mut served = 0u64;
        for who in 0..32u8 {
            match headers(who, STRANGER).await {
                Ok(n) => served += n as u64,
                Err(e) => assert!(e.details().contains("retry later"), "{}", e.details()),
            }
        }
        assert_eq!(served * MAX_AGC_SYNC_RESPONSE_BYTES, HEADER_SERVING_BYTES / 4 * 3, "the strangers' share of the header cap");
        assert_eq!(headers(100, CHOSEN).await.expect("a chosen peer's headers"), 1);
        assert_eq!(read_all(open(&service, &mock, 101, STRANGER, 5).await.expect("bodies are served")).await, 5);
    }

    /// How long a chosen peer waits for five blocks, asking every five seconds until admitted.
    async fn chosen_reading(service: &AgcSyncRpcService, mock: &RpcRequestMock, who: u8) -> Duration {
        let began = time::Instant::now();
        loop {
            if let Ok(rx) = open(service, mock, who, CHOSEN, 5).await {
                assert_eq!(read_all(rx).await, 5);
                return began.elapsed();
            }
            time::sleep(Duration::from_secs(5)).await;
        }
    }

    /// No honest case is starved: under the drip from four ranges a chosen peer is served at the control median; with the reserve switched off it reads
    /// worse (it waits for the rate floor to free a place).
    #[tokio::test(start_paused = true)]
    async fn story_20_12b_a_chosen_peer_is_served_at_the_control_median_under_a_drip() {
        async fn median(service: &AgcSyncRpcService, mock: &RpcRequestMock) -> Duration {
            let mut readings = Vec::new();
            for who in 100..105u8 {
                readings.push(chosen_reading(service, mock, who).await);
            }
            readings.sort();
            readings[readings.len() / 2]
        }
        let mock = RpcRequestMock::new(create_peer_manager());
        let control = median(&service_over(genesis_bytes(), 1), &mock).await;

        let service = service_over(genesis_bytes(), 1);
        // eight ranges fill the strangers' places
        assert_eq!(drip_from_ranges(&service, &mock, 8).await, MAX_CONCURRENT_STREAMS - RESERVED_CHOSEN_STREAMS);
        let attacked = median(&service, &mock).await;
        assert!(attacked <= control + Duration::from_secs(1), "control {control:?}, under the drip {attacked:?}");

        let service = without_shares(service_over(genesis_bytes(), 1));
        assert_eq!(drip_from_four_ranges(&service, &mock).await, MAX_CONCURRENT_STREAMS);
        let unreserved = chosen_reading(&service, &mock, 110).await;
        assert!(unreserved >= STREAM_RATE_WINDOW, "with no reserve the chosen peer waited only {unreserved:?}");
    }

    /// A stream already open stops where the share kept for chosen peers begins, not where the whole budget ends: bodies and headers.
    #[tokio::test]
    async fn story_20_12b_a_strangers_open_stream_stops_at_the_reserve() {
        let at = Instant::now();
        let service = service_over(genesis_bytes(), 1).with_serving_clock(Arc::new(move || at));
        let mock = RpcRequestMock::new(create_peer_manager());
        let serving = service.serving_budget();
        // one byte of the strangers' header share is left, then one byte of their share of the whole budget
        serving.charge_for(ServingKind::Headers, serving.remaining_for(ServingKind::Headers, false, at) - 1, at);
        let request = request(&mock, 1, STRANGER, AgcSyncHeadersRequest { start_height: 1, count: 5 });
        let mut rx = service.sync_agc_headers(request).await.expect("one byte is left").into_inner();
        let mut headers = 0;
        while let Some(item) = rx.recv().await {
            item.expect("a header");
            headers += 1;
        }
        assert_eq!(headers, 1, "the header stream stops at the reserve");
        serving.charge(serving.remaining_for(ServingKind::Bodies, false, at) - 1, at);
        assert_eq!(read_all(open(&service, &mock, 2, STRANGER, 5).await.expect("one byte is left")).await, 1);
        assert_eq!(read_all(open(&service, &mock, 3, CHOSEN, 5).await.expect("the reserve")).await, 5);
    }

    /// The items of a stream of any kind read to its end, none of them a refusal.
    async fn drain<T>(mut rx: mpsc::Receiver<Result<T, RpcStatus>>) -> usize {
        let mut n = 0;
        while let Some(item) = rx.recv().await {
            assert!(item.is_ok(), "item {n} is a refusal");
            n += 1;
        }
        n
    }

    /// (the items sent, whether the stream ended in a refusal) of a stream read to its end: a stranger's stream that runs out of the strangers' share
    /// stops with a refusal, which is how a stream "stops at the reserve" (`drain` above is for a stream that must NOT stop).
    async fn tally<T>(mut rx: mpsc::Receiver<Result<T, RpcStatus>>) -> (usize, bool) {
        let (mut sent, mut refused) = (0, false);
        while let Some(item) = rx.recv().await {
            match item {
                Ok(_) => sent += 1,
                Err(_) => refused = true,
            }
        }
        (sent, refused)
    }

    /// The compact and pieces streams give a chosen peer the reserved bytes too, all the way through, and a stranger's open stream stops at them.
    #[tokio::test]
    async fn story_20_12b_the_compact_and_pieces_streams_serve_a_chosen_peer_from_the_reserve() {
        // Close run of Story 20.12b (the loop session): the review wrote this test for BOTH streams but it never ran, and its fixture (`Archive`: the
        // genesis block alone) cannot serve the COMPACT stream at all ("a kept block would not be announced: a genesis block has no coinbase and no
        // payments to relay"), so every compact reading was that error, not the serving budget. The compact half is therefore NOT tested here: it needs a
        // fixture with a real non-genesis block (a ledger entry says so). The PIECES stream is served from the genesis block and is tested.
        let at = Instant::now();
        let mock = RpcRequestMock::new(create_peer_manager());
        // a service with one byte of the strangers' share left
        let nearly_spent = || {
            let service = service_over(genesis_bytes(), 1).with_serving_clock(Arc::new(move || at));
            let serving = service.serving_budget();
            serving.charge(serving.remaining_for(ServingKind::Bodies, false, at) - 1, at);
            service
        };
        let pieces = nearly_spent().pieces_service();
        let wanted = || AgcBlockPiecesRequest { start_height: 1, count: 2 };
        let open = pieces.sync_agc_block_pieces(request(&mock, 4, STRANGER, wanted())).await.expect("one byte is left");
        let (sent, refused) = tally(open.into_inner()).await;
        assert!(!refused, "the pieces stream ends quietly at the reserve, with no refusal item");
        assert_eq!(sent, 2, "one block (its start and one chunk), then the reserve");
        pieces.sync_agc_block_pieces(request(&mock, 5, STRANGER, wanted())).await.expect_err("the strangers' bytes are spent");
        let open = pieces.sync_agc_block_pieces(request(&mock, 6, CHOSEN, wanted())).await.expect("the reserve");
        let (chosen_sent, chosen_refused) = tally(open.into_inner()).await;
        assert!(!chosen_refused, "a chosen peer is served from the reserve all the way through");
        assert_eq!(chosen_sent, 4, "and gets the whole of it, where the stranger got {sent}");
    }

    /// A block stream asked for from `source`.
    async fn open_from(service: &AgcSyncRpcService, mock: &RpcRequestMock, who: u8, source: [u8; 4]) -> Result<Blocks, RpcStatus> {
        let message = AgcSyncBlocksRequest { start_height: 1, count: MAX_AGC_SYNC_BLOCKS };
        let request = mock.request_with_context_from(node(who), Some(IpAddr::from(source)), message);
        service.sync_agc_blocks(request).await.map(|s| s.into_inner())
    }

    /// One network holds at most the open places, whatever its addresses: newcomers of other networks are served beside it, one each, until all twelve
    /// places are in use.
    #[tokio::test]
    async fn dw_1497_one_network_cannot_keep_newcomers_of_other_networks_from_syncing() {
        let service = service_over(genesis_bytes(), 1);
        let mock = RpcRequestMock::new(create_peer_manager());
        let general = MAX_CONCURRENT_STREAMS - RESERVED_CHOSEN_STREAMS;
        let mut held = Vec::new();
        for i in 0..general as u8 {
            let address = [203, 0, i / MAX_STREAMS_PER_ADDRESS as u8, 1];
            held.extend(open_from(&service, &mock, i, address).await.ok());
        }
        assert_eq!(held.len(), general / 2, "one network, three addresses: the open places and no more");
        for n in 0..(general / 2) as u8 {
            held.push(open_from(&service, &mock, 100 + n, [198, n, 0, 1]).await.expect("a newcomer of a network that holds none"));
        }
        open_from(&service, &mock, 120, [192, 1, 0, 1]).await.expect_err("twelve places, and seven networks hold them");
        assert_eq!(read_all(open(&service, &mock, 121, CHOSEN, 5).await.expect("a chosen peer has its own")).await, 5);
    }

    /// The honest side: one address alone does not keep the rest of its network out, and while the node is not busy a network is served as before.
    #[tokio::test]
    async fn dw_1497_one_address_does_not_shut_its_own_network_out() {
        let service = service_over(genesis_bytes(), 1);
        let mock = RpcRequestMock::new(create_peer_manager());
        let mut held = Vec::new();
        for who in 0..MAX_STREAMS_PER_ADDRESS as u8 {
            held.push(open_from(&service, &mock, who, [203, 0, 1, 1]).await.expect("the address's share"));
        }
        held.push(open_from(&service, &mock, 50, [203, 0, 2, 1]).await.expect("a neighbour"));
        held.push(open_from(&service, &mock, 51, [203, 0, 3, 1]).await.expect("and another"));
        let refused = open_from(&service, &mock, 52, [203, 0, 4, 1]).await.expect_err("the open places are in use and its network holds some");
        assert_eq!(refused.as_status_code(), tari_comms::protocol::rpc::RpcStatusCode::General);
        assert!(refused.details().contains("retry later"), "the requester comes back soon only on these words: {}", refused.details());
        let refused = open_from(&service, &mock, 53, [203, 0, 1, 1]).await.expect_err("a fifth stream of one address");
        assert_eq!(refused.as_status_code(), tari_comms::protocol::rpc::RpcStatusCode::Forbidden);
        drop(held);
        while service.serving_budget().streams_open() > 0 {
            task::yield_now().await;
        }
        open_from(&service, &mock, 52, [203, 0, 4, 1]).await.expect("served once they end");
    }

    /// A stream this node cuts, for a reader too slow or for one that stopped, is remembered against its network. One that ends is not.
    #[tokio::test(start_paused = true)]
    async fn dw_1497_a_cut_stream_makes_its_network_wait_for_the_kept_places() {
        let service = service_over(genesis_bytes(), 1);
        let mock = RpcRequestMock::new(create_peer_manager());
        // cut for taking nothing
        let unread = open_from(&service, &mock, 1, [203, 0, 1, 1]).await.expect("a place");
        // cut for the rate
        let mut slow = open_from(&service, &mock, 2, [203, 1, 1, 1]).await.expect("a place");
        while slow.recv().await.is_some() {
            time::sleep(DRIP).await;
        }
        // ends of itself
        let mut honest = open_from(&service, &mock, 3, [203, 2, 1, 1]).await.expect("a place");
        while honest.recv().await.is_some() {}
        drop(unread);
        while service.serving_budget().streams_open() > 0 {
            task::yield_now().await;
        }
        let mut held = Vec::new();
        for i in 0..6u8 {
            held.push(open_from(&service, &mock, 10 + i, [198, 51, i / 4, 1]).await.expect("an open place"));
        }
        open_from(&service, &mock, 20, [203, 0, 9, 1]).await.expect_err("its network's stream was cut for taking nothing");
        open_from(&service, &mock, 21, [203, 1, 9, 1]).await.expect_err("its network's stream was cut for its rate");
        open_from(&service, &mock, 22, [203, 2, 9, 1]).await.expect("an honest network's newcomer");
    }

    /// A peer the operator named is not held to its address's cap, which strangers of that address have filled.
    #[tokio::test]
    async fn story_20_12b_an_operators_peer_is_not_counted_by_address() {
        let service = service_over(genesis_bytes(), 1).with_chosen_peers(vec![node(200).as_bytes().to_vec()]);
        let mock = RpcRequestMock::new(create_peer_manager());
        let from = |who: u8| {
            let source = Some(IpAddr::V4(Ipv4Addr::new(203, 0, 113, 1)));
            mock.request_with_context_from(node(who), source, AgcSyncBlocksRequest { start_height: 1, count: MAX_AGC_SYNC_BLOCKS })
        };
        let mut held = Vec::new();
        for who in 0..MAX_STREAMS_PER_ADDRESS as u8 {
            held.push(service.sync_agc_blocks(from(who)).await.expect("the address's share"));
        }
        service.sync_agc_blocks(from(100)).await.expect_err("the address's share is taken");
        service.sync_agc_blocks(from(200)).await.expect("the operator's peer");
    }
}

/// ⭐ **Story 27.8 (DW-1485): strangers cannot use up the mining-key budget.** A block on a RandomX key this node has not built costs a build (a 256 MiB
/// cache), and every peer without a build credit shares one small budget for those (`pow_gate.rs`: two at once, then one every 90 seconds). Strangers
/// keep it empty with blocks on new keys whose work falls short. A peer this node chose must still get its honest block in.
///
/// The REAL push handlers over the REAL chain model and real RandomX. The stand-in is the network: each call states what the server would have read
/// from the connection.
#[cfg(test)]
mod story_27_8_tests {
    use std::{
        sync::{
            atomic::{AtomicBool, AtomicUsize, Ordering},
            Arc,
        },
        time::{Duration, Instant},
    };

    use tari_comms::protocol::rpc::SessionOrigin;
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::{
        consensus::{consensus_constants::PowAlgorithmConstants, ConsensusConstantsBuilder},
        tari_proof_of_work::{Difficulty, PowAlgorithm},
    };

    use super::{node_service, AgcSyncRpcService};
    use crate::{
        agc_service::{
            item_relay::{PUSH_ADDED, PUSH_NEEDS_SYNC, PUSH_REFUSED},
            AgcCompactBlock,
        },
        blocks::agc_block::{AgcBlock, AgcHeaderView},
        chain_storage::{
            agc_selector::ChainModelHost,
            agc_state::pow_gate::SEED_REFILL,
            chain_model_driver::{ChainModelDriver, DrivenTemplate},
        },
        consensus::BaseNodeConsensusManager,
        proof_of_work::{monero_randomx_difficulty, randomx_factory::RandomXFactory},
        proto::base_node::{AgcPushBlockRequest, AgcPushCompactRequest},
        test_helpers::merge_mining::monero_pow_for,
        validation::payment::TAG_FIELD_LEN,
    };

    const NET: tari_common::configuration::Network = tari_common::configuration::Network::LocalNet;
    /// High enough that a junk block's work misses it, low enough that the honest block is found in a few dozen hashes.
    const TARGET: u64 = 32;
    /// ⭐ **The bound, stated before the run:** a chosen peer's honest block is in this node's chain within 30 seconds of its first push, while strangers
    /// keep pushing. It is a third of the 90 seconds one build takes to come back to the strangers' budget, so a pass cannot be that refill.
    const BOUND: Duration = Duration::from_secs(30);
    const RETRY_EVERY: Duration = Duration::from_millis(500);
    /// One of these attacks at a time: the bound is for one node under one attack, not for three sharing this machine.
    static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn rules() -> BaseNodeConsensusManager {
        let target = Difficulty::from_u64(TARGET).unwrap();
        let constants = ConsensusConstantsBuilder::new(NET)
            .clear_proof_of_work()
            .add_proof_of_work(PowAlgorithm::RandomXM, PowAlgorithmConstants {
                min_difficulty: target,
                max_difficulty: target,
                target_time: 120,
            })
            .build();
        BaseNodeConsensusManager::builder(NET).add_consensus_constants(constants).build().expect("localnet rules")
    }

    /// The template's block, merge mined under `seed` with Monero's `nonce`. Every seed is one the node has never seen.
    fn mined(rules: &BaseNodeConsensusManager, template: &DrivenTemplate, seed: u64, nonce: u32) -> AgcBlock {
        let mut block = AgcBlock::from_bytes(&template.block_bytes).unwrap();
        let mm_hash = block.header.merge_mining_hash_for_network(NET);
        block.header.pow = monero_pow_for(rules, block.header.height, mm_hash, &format!("{seed:064x}"), Some(nonce));
        block
    }

    /// The first nonce whose work clears the target (`honest`) or misses it (junk).
    fn ground(rules: &BaseNodeConsensusManager, template: &DrivenTemplate, factory: &RandomXFactory, seed: u64, honest: bool) -> AgcBlock {
        (0..2_000)
            .map(|nonce| mined(rules, template, seed, nonce))
            .find(|block| {
                let view = AgcHeaderView::new(&block.header, NET);
                let work = monero_randomx_difficulty(&view, factory, &template.chain_id.into(), rules).unwrap();
                (work.as_u64() >= TARGET) == honest
            })
            .expect("a nonce")
    }

    /// An inbound peer nobody chose, on an address range of its own.
    fn stranger(n: u16) -> (Vec<u8>, SessionOrigin) {
        let [a, b] = n.to_be_bytes();
        let ip = std::net::IpAddr::from([100 + a, b, 0, 0]);
        let mut id = vec![0xaa; 32];
        id[..2].copy_from_slice(&n.to_be_bytes());
        (id, SessionOrigin { dialled: false, range: Some(tari_comms::connection_manager::PoolAddressGroup::Ip(ip)) })
    }

    async fn push(svc: &AgcSyncRpcService, sender: Vec<u8>, origin: SessionOrigin, block: &AgcBlock) -> (u32, String) {
        let request = AgcPushBlockRequest { block: block.to_bytes().unwrap() };
        let answer = svc.push_block_from(sender, origin, request).await.unwrap().into_message();
        (answer.outcome, answer.reason)
    }

    async fn push_compact(svc: &AgcSyncRpcService, sender: Vec<u8>, origin: SessionOrigin, block: &AgcBlock) -> (u32, String) {
        let announcement = AgcCompactBlock::from_block(block, NET, 0).unwrap().to_bytes().unwrap();
        let request = AgcPushCompactRequest { announcement, payments: Vec::new() };
        let answer = svc.push_compact_block_from(sender, origin, request).await.unwrap().into_message();
        (answer.outcome, answer.reason)
    }

    /// A node at its genesis whose strangers' budget is empty and is being asked again and again.
    struct Attacked {
        svc: AgcSyncRpcService,
        host: Arc<ChainModelHost>,
        factory: RandomXFactory,
        honest: AgcBlock,
        /// Two more blocks on unseen keys whose work falls short.
        more_junk: [AgcBlock; 2],
        /// When the strangers' budget was first drawn on.
        drained: Instant,
        stop: Arc<AtomicBool>,
        flood: tokio::task::JoinHandle<()>,
        flooded: Arc<AtomicUsize>,
        _dir: tempfile::TempDir,
    }

    /// `chosen` and `force_sync_set` are what the node's settings give the service.
    async fn attacked(chosen: Vec<Vec<u8>>, force_sync_set: bool) -> Attacked {
        let rules = rules();
        let dir = tempfile::tempdir().unwrap();
        let factory = RandomXFactory::new(5);
        let host = Arc::new(ChainModelHost::start(NET, rules.clone(), dir.path(), LMDBConfig::default(), factory.clone()).unwrap());
        host.apply_genesis().unwrap();
        let template = host.build_template(vec![0; 32 + TAG_FIELD_LEN], 1_000).unwrap();
        let svc = node_service(Some(host.clone() as Arc<dyn ChainModelDriver>), NET, chosen, force_sync_set);

        let grinder = RandomXFactory::new(1);
        let ground = |seed: u64, honest: bool| ground(&rules, &template, &grinder, seed, honest);
        let junk = [ground(100, false), ground(101, false)];
        let more_junk = [ground(40_000, false), ground(40_001, false)];
        let honest = ground(1, true);

        // Strangers drain their budget: two real builds for blocks whose work falls short.
        let built_before = factory.builds().unwrap();
        let drained = Instant::now();
        for (n, block) in (0..).zip(&junk) {
            let (id, origin) = stranger(n);
            let (outcome, reason) = push(&svc, id, origin, block).await;
            assert_eq!(outcome, PUSH_REFUSED, "junk was built and missed its target: {reason}");
        }
        assert_eq!(factory.builds().unwrap() - built_before, 2);
        let (id, origin) = stranger(2);
        let (outcome, reason) = push(&svc, id, origin, &mined(&rules, &template, 102, 0)).await;
        assert_eq!(outcome, PUSH_NEEDS_SYNC, "{reason}");
        assert!(reason.contains("new-seed budget"), "the strangers' budget is empty: {reason}");

        // And they do not stop: a new identity, range and key every time, so whatever comes back to the budget is asked for at once.
        let stop = Arc::new(AtomicBool::new(false));
        let flooded = Arc::new(AtomicUsize::new(0));
        let flood = {
            let (svc, rules, template, stop, flooded) = (svc.clone(), rules.clone(), template.clone(), stop.clone(), flooded.clone());
            tokio::spawn(async move {
                let mut n = 3u16;
                while !stop.load(Ordering::SeqCst) {
                    let (id, origin) = stranger(n);
                    push(&svc, id, origin, &mined(&rules, &template, 100 + u64::from(n), 0)).await;
                    flooded.fetch_add(1, Ordering::SeqCst);
                    n += 1;
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            })
        };
        Attacked { svc, host, factory, honest, more_junk, drained, stop, flood, flooded, _dir: dir }
    }

    impl Attacked {
        fn height(&self) -> u64 {
            self.host.tip().unwrap().unwrap().height
        }

        /// The node made `made` builds since it had made `before`. A stranger that wins the build that comes back every [`SEED_REFILL`] is the
        /// budget working, so each whole refill since the drain may add one; inside the first there is none.
        fn built_since(&self, before: u64, made: u64) {
            let refills = self.drained.elapsed().as_secs() / SEED_REFILL.as_secs();
            let built = self.factory.builds().unwrap() - before;
            assert!((made..=made + refills).contains(&built), "{built} builds, expected {made} and at most {refills} for refills");
        }

        /// The honest block from `sender`, pushed until it is in, inside [`BOUND`] of the first push.
        async fn lands(&self, sender: &[u8], origin: SessionOrigin) -> Duration {
            let started = Instant::now();
            loop {
                let (outcome, reason) = push(&self.svc, sender.to_vec(), origin, &self.honest).await;
                if outcome == PUSH_ADDED {
                    break;
                }
                assert!(started.elapsed() < BOUND, "not in after {BOUND:?}: outcome {outcome}, {reason}");
                tokio::time::sleep(RETRY_EVERY).await;
            }
            let took = started.elapsed();
            assert!(took < BOUND, "landed, but after {took:?}");
            assert_eq!(self.height(), 1);
            took
        }

        async fn end(self) {
            self.stop.store(true, Ordering::SeqCst);
            self.flood.await.unwrap();
        }
    }

    /// An inbound peer the operator named lands its honest block inside [`BOUND`]. The control first: the same block from an inbound peer nobody named,
    /// retried for the whole bound, never gets in, so the attack was real and the chosen share is what let the block through.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn story_27_8_a_named_peers_block_lands_while_strangers_keep_the_key_budget_empty() {
        let _alone = ONE_AT_A_TIME.lock().await;
        let named = vec![7u8; 32];
        let node = attacked(vec![named.clone()], false).await;
        let builds = node.factory.builds().unwrap();

        // The control.
        let (id, origin) = stranger(9_000);
        let started = Instant::now();
        let mut refused_for_the_budget = 0u32;
        while started.elapsed() < BOUND {
            let (outcome, reason) = push(&node.svc, id.clone(), origin, &node.honest).await;
            assert_eq!(outcome, PUSH_NEEDS_SYNC, "a peer nobody chose: {reason}");
            refused_for_the_budget += u32::from(reason.contains("new-seed budget"));
            tokio::time::sleep(RETRY_EVERY).await;
        }
        assert!(refused_for_the_budget > 0, "refused for the budget, not only for want of a slot");
        assert_eq!(node.height(), 0);
        node.built_since(builds, 0); // nothing was built for a stranger we asked

        // Identities this node dialled, nobody named, send junk too: one build of the share is theirs to take, the last is not.
        let (id, mut dialled) = stranger(9_100);
        dialled.dialled = true;
        let (outcome, reason) = push(&node.svc, id, dialled, &node.more_junk[0]).await;
        assert_eq!(outcome, PUSH_REFUSED, "two were there: built, and it missed its target: {reason}");
        let (id, mut dialled) = stranger(9_101);
        dialled.dialled = true;
        let (outcome, reason) = push(&node.svc, id, dialled, &node.more_junk[1]).await;
        assert_eq!(outcome, PUSH_NEEDS_SYNC, "the last build is kept for named peers: {reason}");
        assert!(reason.contains("new-seed budget"), "{reason}");
        node.built_since(builds, 1);

        // The named peer, inbound, on the same node and under the same attack.
        let (_, inbound) = stranger(9_001);
        let took = node.lands(&named, inbound).await;
        println!("story 27.8: the named peer's block landed after {took:?}; {} stranger pushes so far", node.flooded.load(Ordering::SeqCst));
        node.end().await;
    }

    /// **With `force_sync_peers` set**, a peer this node dialled and nobody named draws on no share: the sync poll never asks it, and its push
    /// does not let it in. A named peer's block lands.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn story_27_8_with_force_sync_peers_set_only_a_named_peer_takes_the_share() {
        let _alone = ONE_AT_A_TIME.lock().await;
        let named = vec![7u8; 32];
        let node = attacked(vec![named.clone()], true).await;
        let builds = node.factory.builds().unwrap();
        let (id, mut dialled) = stranger(9_200);
        dialled.dialled = true;
        let (outcome, reason) = push(&node.svc, id, dialled, &node.honest).await;
        assert_eq!(outcome, PUSH_NEEDS_SYNC, "a dialled peer nobody named: {reason}");
        assert!(reason.contains("new-seed budget"), "{reason}");
        node.built_since(builds, 0); // nothing was built for it
        let (_, inbound) = stranger(9_201);
        let took = node.lands(&named, inbound).await;
        println!("story 27.8: with force_sync_peers set, the named peer's block landed after {took:?}");
        node.end().await;
    }

    /// The other chosen peer: one this node dialled, whose block arrives before the sync poll has reached it, by the compact push.
    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn story_27_8_a_dialled_peers_compact_block_lands_before_any_poll_has_reached_it() {
        let _alone = ONE_AT_A_TIME.lock().await;
        let node = attacked(Vec::new(), false).await;
        let (id, mut origin) = stranger(9_002);
        origin.dialled = true;
        let started = Instant::now();
        loop {
            let (outcome, reason) = push_compact(&node.svc, id.clone(), origin, &node.honest).await;
            if outcome == PUSH_ADDED {
                break;
            }
            assert!(started.elapsed() < BOUND, "not in after {BOUND:?}: outcome {outcome}, {reason}");
            tokio::time::sleep(RETRY_EVERY).await;
        }
        let took = started.elapsed();
        assert!(took < BOUND, "landed, but after {took:?}");
        println!("story 27.8: the dialled peer's block landed after {took:?}");
        assert_eq!(node.height(), 1);
        node.end().await;
    }
}
