// Copyright 2026. The AggoraCoin Project
//
// Story 16.25 (D-815 §3, DW-553): **a block too large for one message is synced in pieces**, through a SECOND peer-RPC protocol,
// `t/agcsync/2`, served beside `t/agcsync/1`.
//
// ## What this is, and is not
//
// The peer RPC frame is 6 MiB (`RPC_MAX_FRAME_SIZE`) and a block can be as large as `BLOCK_CEILING_BYTES`, so the largest legal block is
// several frames. `t/agcsync/1` sends a block whole, as one stream item of the protobuf form; a block above the frame was answered with the
// comms layer's generic `MalformedResponse` and the syncing node stayed behind a block it could never fetch. Version 2 sends a block as a
// START (height and the exact length of its canonical bytes) and then CHUNKs of at most [`BLOCK_PIECE_BYTES`], in order.
//
// ⛔ **Transport, not consensus.** No block is valid or invalid by its message size. The pieces are slices of the CANONICAL bytes
// (`AgcBlock::to_bytes`), not of the protobuf form, so no byte a header hash or `body_root` binds changes. `RPC_MAX_FRAME_SIZE` is not
// raised (32 MiB times every peer is a memory DoS), `t/agcsync/1` keeps its name and its methods 1 to 8, and `comms/` is not edited.
//
// ## What a hostile peer can make this node hold (I-10, D-26): the budget, in numbers
//
// | what | bound | for how long | what the peer paid |
// |---|---|---|---|
// | bytes RESERVED (declared, not yet received) per peer | one block: [`PIECE_PEER_RESERVATION_BYTES`] = `BLOCK_CEILING_BYTES` | until the block completes, the idle timeout or the whole-block timeout | a connection, and one START message |
// | bytes reserved node-wide | [`PIECE_NODE_RESERVATION_BYTES`] = [`MAX_REASSEMBLIES`] x `BLOCK_CEILING_BYTES` | the same | the same, per peer, but the table refuses past the budget (`TryLater`, nobody at fault) |
// | bytes ALLOCATED | exactly the bytes that ARRIVED (the buffer grows by each piece, never `with_capacity(declared)`), never above the reservation | until the block completes or a timeout | the bytes it sent |
// | time a started block may sit idle | [`PIECE_IDLE_TIMEOUT`] (30 s) between two pieces | then the reservation is freed | one START |
// | time one block may take in all | [`PIECE_BLOCK_TIMEOUT`] (10 min) | then the reservation is freed | the bytes it sent |
//
// A peer therefore never makes this node allocate more than the budget, and to make it hold even that much it must keep a connection and
// SEND the bytes: a peer that declares a ceiling-sized block and stops holds a RESERVATION (a counter, no memory) for at most the idle
// timeout, and one that sends a ceiling-sized block slowly holds that memory for at most the whole-block timeout. Per peer: one block in flight
// (a second START while one is open is the peer's fault and frees the first).
//
// ## What the comms decode budget does and does not do here
//
// `tari_comms::decode_budget` is a stateless walker over ONE payload; it keeps no per-peer or node-wide state. So the node-wide reservation is
// NEW state, here ([`PieceReservations`]), in the manner of `FetchWindows` and `PushSlots`. A piece message is an ordinary protobuf message
// that passes the budget the RPC macro applies to every method (it carries at most two embedded messages); the reassembled block is decoded
// by the canonical decoder under the ceiling (`AgcBlock::decode_header`, then `from_bytes`).
use std::{
    collections::HashMap,
    pin::Pin,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
        Mutex,
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use futures::{Stream, StreamExt};
use tari_comms::{
    connection_manager::{PeerConnection, PeerConnectionError},
    protocol::{
        rpc::{HandshakeRejectReason, Request, RpcError, RpcHandshakeError, RpcStatus, RpcStatusCode, Streaming},
        ProtocolError,
    },
};
use tari_comms_rpc_macros::tari_rpc;

use super::AgcSyncError;
use crate::proto::base_node::{
    agc_block_piece::Kind,
    AgcBlockPiece,
    AgcBlockPieceChunk,
    AgcBlockPieceStart,
    AgcBlockPiecesRequest,
};

/// How many bytes one CHUNK carries at most: 1 MiB. ⛔ By RELATION (`story_16_25.rs`): it plus the protobuf overhead of a CHUNK fits a frame's
/// payload (`RPC_MAX_FRAME_SIZE - RPC_RESPONSE_HEADER_BYTES`), so a piece never meets the comms layer's `MalformedResponse`.
pub const BLOCK_PIECE_BYTES: usize = 1024 * 1024;

/// How many blocks may be being reassembled at once, node-wide. The sync gate lets one sync run at a time (`agc_sync_gate.rs`), and a sync holds
/// one block open at a time, so one is the working number; two leaves one more for a poll that overlaps the end of the last (a block is freed
/// when it completes, before the next START).
pub const MAX_REASSEMBLIES: usize = 2;

/// The most bytes ONE peer may have reserved at once: one block at the ceiling (`phase1_math::BLOCK_CEILING_BYTES`, so Story 1.25's change of
/// the ceiling moves this with it).
pub const PIECE_PEER_RESERVATION_BYTES: u64 = phase1_math::BLOCK_CEILING_BYTES as u64;

/// The most bytes reserved node-wide: [`MAX_REASSEMBLIES`] blocks at the ceiling.
pub const PIECE_NODE_RESERVATION_BYTES: u64 = MAX_REASSEMBLIES as u64 * PIECE_PEER_RESERVATION_BYTES;

/// How long a started block may wait for its next piece before it is abandoned and its reservation freed.
pub const PIECE_IDLE_TIMEOUT: Duration = Duration::from_secs(30);

/// How long one block may take from its START to its last piece, however steadily the pieces arrive. At a ceiling block that is some 57 kB/s,
/// far below any link a node runs on, and it bounds how long a peer can keep a slow transfer's memory.
pub const PIECE_BLOCK_TIMEOUT: Duration = Duration::from_secs(600);

/// The unit by which a piece advances the sync's `progress` counter (`sync_with_progress`): one for each piece that counts (Story 20.4: under
/// the node's pace line, a FULL piece or the piece that completes its block), so an honest transfer of a ceiling block that is moving is never
/// called stalled.
pub const PROGRESS_PER_PIECE: u64 = 1;

/// **Story 20.4 (D-834, E5): the pace a piece stream must keep.** One piece of `ReassemblyLimits::piece_bytes` for each `step`, from the
/// block's START, after `grace`. The node passes its own pace line (`agc_sync_gate::piece_pace`: `PER_BLOCK_BUDGET` and `SYNC_SLACK`), so the
/// byte floor is the gate's pace floor applied to the bytes of one block, with nothing borrowed from the headers credited before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PiecePace {
    pub step: Duration,
    pub grace: Duration,
}

impl PiecePace {
    /// Has a block that is still open, `open_for` after its START with `arrived` bytes, fallen under the minimum byte rate?
    pub fn is_under(&self, piece_bytes: usize, open_for: Duration, arrived: u64) -> bool {
        let steps = open_for.saturating_sub(self.grace).as_millis() / self.step.as_millis().max(1);
        u128::from(arrived) < steps.saturating_mul(piece_bytes as u128)
    }
}

/// **Story 20.4: the credit of the pieces of a block not yet shown to be the one its header announced.** The pieces count at once, so a moving
/// transfer is not called stalled; the credit is kept only by [`keep`](Self::keep). Dropping this without it (the block fails its header, the
/// stream ends or stalls, the sync is cancelled) takes the credit back.
pub struct ProvisionalCredit<'a> {
    progress: &'a AtomicU64,
    held: u64,
}

impl<'a> ProvisionalCredit<'a> {
    pub fn new(progress: &'a AtomicU64) -> Self {
        Self { progress, held: 0 }
    }

    /// One piece that counts.
    pub fn add(&mut self) {
        self.held = self.held.saturating_add(PROGRESS_PER_PIECE);
        self.progress.fetch_add(PROGRESS_PER_PIECE, Ordering::SeqCst);
    }

    /// The block proved to be the one announced: what is held is the sync's for good.
    pub fn keep(&mut self) {
        self.held = 0;
    }
}

impl Drop for ProvisionalCredit<'_> {
    fn drop(&mut self) {
        // Only what this guard added is taken back, so the gate's pre-emption bit and every verified step stay as they are.
        self.progress.fetch_sub(self.held, Ordering::SeqCst);
    }
}

// ---- Story 16.25 (T8), re-armed by Story 4.8 (D-826 §1 (i)): the LocalNet-only small sync message ------------------------------------------
//
// MEASUREMENT TOOLING for the sync's path choice, NOT a change of any limit a real node runs with. It moves ONE read: the "one message" limit the
// serving side of `t/agcsync/1` compares a block's protobuf form with (`AgcSyncRpcService::one_message_limit`, `sync_agc_blocks`), which decides
// "this block goes as one stream item" or "this block is refused by name, and the syncing node takes it from `t/agcsync/2` in pieces". It does NOT
// move the push gate (`agc_node`'s `push_fits_one_frame` reads `RPC_MAX_FRAME_SIZE` itself, so warm relay is unchanged), the compact fetch's answer
// cap (`fetch_response_cap`), the RPC frame, any `phase1_math` constant, any validity rule, any wire byte or any key.
//
// Armed only when ALL of (the T7 pattern, `chain_storage::block_width`): the Cargo feature `localnet-small-sync-message` is compiled in (it is in no
// default or workspace feature set and in no release profile), the environment variable [`ONE_MESSAGE_LIMIT_ENV`] holds a positive number of bytes
// (so `--all-features` or feature unification changes nothing by itself: a feature build without it serves with the REAL limits), and the network
// is LocalNet (a feature build on any other network refuses to start, whatever the environment says, before a database opens:
// [`check_small_sync_network`], called by `agc_selector::check_start_network`). The piece size stays the real [`BLOCK_PIECE_BYTES`] unless
// [`PIECE_BYTES_ENV`] lowers it as well (the ten-node `sync-pieces` leg's 512 B); it is never raised.
//
// D-826 §1 (i): every node of the L6 run is built with the feature and started with `AGC_LOCALNET_ONE_MESSAGE_LIMIT=1048576`, so a 1.80 MB block
// (2,315 payments) is refused whole by v1 and crosses by the poll in real 1 MiB pieces; labelled `[MEASURED, frame scaled]`.

/// The variable that arms the scaled "one message" limit (bytes) in a build carrying the feature. NOT feature-gated, unlike the marker: a default
/// build names it once, in the start-up line that says it is ignored (condition 3). It is not the marker, so the release grep is unaffected.
pub const ONE_MESSAGE_LIMIT_ENV: &str = "AGC_LOCALNET_ONE_MESSAGE_LIMIT";
/// The variable that lowers the piece size too (bytes; never above [`BLOCK_PIECE_BYTES`]); read only when [`ONE_MESSAGE_LIMIT_ENV`] arms the limit.
pub const PIECE_BYTES_ENV: &str = "AGC_LOCALNET_PIECE_BYTES";

/// The marker compiled ONLY under the `localnet-small-sync-message` feature, so a release binary can be grepped for it (with a positive control:
/// `testnet/scripts/check_no_localnet_seed.sh`, `.github/workflows/ci.yml`). The start-up refusal and the armed line name it.
#[cfg(feature = "localnet-small-sync-message")]
pub const LOCALNET_SMALL_SYNC_MARKER: &str = "AGC-LOCALNET-SMALL-SYNC-MESSAGE-v1-NOT-FOR-RELEASE";

/// **The limits a build and an environment give: `Some((one_message_limit, piece_bytes))` when, and only when, the feature is compiled in AND
/// `limit_env` is a positive number of bytes; `None` (the real limits) otherwise.** The limit never exceeds the real one
/// (`FETCH_RESPONSE_CAP_BYTES`, a frame's payload): this LOWERS the line, never raises it. The piece is `piece_env` if a positive number, else the
/// real [`BLOCK_PIECE_BYTES`], and never above it. A pure function, so every combination is testable without touching the process environment.
pub fn small_sync_limits_for(feature_compiled: bool, limit_env: Option<&str>, piece_env: Option<&str>) -> Option<(usize, usize)> {
    if !feature_compiled {
        return None;
    }
    let positive = |v: Option<&str>| v.and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| *n > 0);
    let limit = positive(limit_env)?.min(super::service::FETCH_RESPONSE_CAP_BYTES);
    let piece = positive(piece_env).unwrap_or(BLOCK_PIECE_BYTES).min(BLOCK_PIECE_BYTES);
    Some((limit, piece))
}

/// **The limits this process serves with, read once.** Without the feature it is `None`, always, and no environment variable is read.
pub fn active_small_sync_limits() -> Option<(usize, usize)> {
    #[cfg(feature = "localnet-small-sync-message")]
    {
        static ACTIVE: std::sync::OnceLock<Option<(usize, usize)>> = std::sync::OnceLock::new();
        *ACTIVE.get_or_init(|| {
            small_sync_limits_for(true, std::env::var(ONE_MESSAGE_LIMIT_ENV).ok().as_deref(), std::env::var(PIECE_BYTES_ENV).ok().as_deref())
        })
    }
    #[cfg(not(feature = "localnet-small-sync-message"))]
    {
        None
    }
}

/// **Condition 2: a build that carries the feature is refused on any network but LocalNet**, whatever the environment says, and BEFORE any database
/// opens (called from `agc_selector::check_start_network`). And on LocalNet, a feature build whose [`ONE_MESSAGE_LIMIT_ENV`] is set but is not a
/// positive number of bytes is refused too, so a typo never runs a "scaled" measurement at the real limit. `feature_compiled` and the value are
/// passed so the rule is testable in either build. The message names the marker only in a build that carries it.
pub fn check_small_sync_network(
    feature_compiled: bool,
    network: tari_common::configuration::Network,
    limit_env: Option<&str>,
) -> Result<(), String> {
    #[cfg(feature = "localnet-small-sync-message")]
    let marker = LOCALNET_SMALL_SYNC_MARKER;
    #[cfg(not(feature = "localnet-small-sync-message"))]
    let marker = "";
    if feature_compiled && network != tari_common::configuration::Network::LocalNet {
        return Err(format!(
            "this build carries the localnet-small-sync-message feature ({marker}), which is honoured on LocalNet alone; refusing to start on {network:?}"
        ));
    }
    if feature_compiled && limit_env.is_some() && small_sync_limits_for(true, limit_env, None).is_none() {
        return Err(format!(
            "this build carries the localnet-small-sync-message feature ({marker}) and {ONE_MESSAGE_LIMIT_ENV}={:?} is not a positive number of bytes; \
             refusing to start rather than measure at the real limit",
            limit_env.unwrap_or_default()
        ));
    }
    Ok(())
}

/// **Heiko's S-1 (2026-11-20): a malformed [`PIECE_BYTES_ENV`] is refused too**, in a feature build whose limit is armed, so a mistyped piece size never
/// records a lowered piece that never ran (without this it fell back silently to the real [`BLOCK_PIECE_BYTES`]). Unset is fine (the real piece).
pub fn check_small_sync_piece_env(feature_compiled: bool, limit_env: Option<&str>, piece_env: Option<&str>) -> Result<(), String> {
    if !feature_compiled || limit_env.is_none() {
        return Ok(());
    }
    match piece_env {
        None => Ok(()),
        Some(v) if v.trim().parse::<usize>().ok().filter(|n| *n > 0).is_some() => Ok(()),
        Some(v) => Err(format!(
            "this build carries the localnet-small-sync-message feature and {PIECE_BYTES_ENV}={v:?} is not a positive number of bytes; refusing to \
             start rather than measure at the real piece size"
        )),
    }
}

/// **Condition 3, the start-up line:** what the node says of the variable. `None` when there is nothing to say (no variable, or the feature armed
/// it: the armed line is the service's). Without the feature a set variable is IGNORED, and the node says so, so an operator who meant a scaled run
/// on a plain build learns it from the first screen.
pub fn small_sync_env_note(feature_compiled: bool, limit_env: Option<&str>) -> Option<String> {
    match (feature_compiled, limit_env) {
        (false, Some(v)) => Some(format!(
            "{ONE_MESSAGE_LIMIT_ENV}={v:?} is set but this build does not carry the localnet-small-sync-message feature: IGNORED; one message is the \
             real {} bytes and a piece the real {BLOCK_PIECE_BYTES} bytes",
            super::service::FETCH_RESPONSE_CAP_BYTES
        )),
        (true, None) => Some(format!(
            "this build carries the localnet-small-sync-message feature and {ONE_MESSAGE_LIMIT_ENV} is not set: the real limits apply (one message {} \
             bytes, a piece {BLOCK_PIECE_BYTES} bytes)",
            super::service::FETCH_RESPONSE_CAP_BYTES
        )),
        _ => None,
    }
}

/// **Is `t/agcsync/2` served by this node?** Always, except on a LocalNet node built with `localnet-small-sync-message` and started with
/// `AGC_LOCALNET_NO_PIECES_SERVICE` set: the ten-node leg's "a peer without version 2" (the plain build serves it on every network and has no switch).
pub fn pieces_service_enabled() -> bool {
    #[cfg(feature = "localnet-small-sync-message")]
    if std::env::var_os("AGC_LOCALNET_NO_PIECES_SERVICE").is_some() {
        return false;
    }
    true
}

/// **The second protocol.** One method, a stream of [`AgcBlockPiece`]. Additive: `t/agcsync/1` is untouched.
#[tari_rpc(protocol_name = b"t/agcsync/2", server_struct = AgcPiecesServer, client_struct = AgcPiecesClient)]
pub trait AgcPiecesService: Send + Sync + 'static {
    /// The blocks `start_height ..` (clamped as method 4 of version 1 is: to the tip and to `MAX_AGC_SYNC_BLOCKS`), each as a START and CHUNKs.
    /// The same ban check, stream session, pruning refusal and response budget as `sync_agc_blocks`.
    #[rpc(method = 1)]
    async fn sync_agc_block_pieces(&self, request: Request<AgcBlockPiecesRequest>) -> Result<Streaming<AgcBlockPiece>, RpcStatus>;
}

/// The START item of a block of `total_len` canonical bytes at `height`.
pub fn start_piece(height: u64, total_len: u64) -> AgcBlockPiece {
    AgcBlockPiece { kind: Some(Kind::Start(AgcBlockPieceStart { height, total_len })) }
}

/// The CHUNK item `index` carrying `data`.
pub fn chunk_piece(index: u64, data: Vec<u8>) -> AgcBlockPiece {
    AgcBlockPiece { kind: Some(Kind::Chunk(AgcBlockPieceChunk { index, data })) }
}

/// The items one block makes, as the server sends them: a START, then `ceil(len / piece_bytes)` CHUNKs. (A block is never empty.)
pub fn pieces_of(height: u64, bytes: &[u8], piece_bytes: usize) -> Vec<AgcBlockPiece> {
    let piece_bytes = piece_bytes.max(1);
    let mut out = Vec::with_capacity(1 + bytes.len().div_ceil(piece_bytes));
    out.push(start_piece(height, bytes.len() as u64));
    for (i, c) in bytes.chunks(piece_bytes).enumerate() {
        out.push(chunk_piece(i as u64, c.to_vec()));
    }
    out
}

/// How a reservation was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReserveRefusal {
    /// The declared total is zero or above the ceiling: the PEER's fault.
    BadTotal(u64),
    /// This peer already holds a reservation: the PEER's fault (one block in flight).
    PeerAlreadyOpen,
    /// The node-wide budget has no room for it NOW: nobody is at fault (a busy node, not a verdict).
    NodeFull { reserved: u64, wanted: u64 },
}

#[derive(Debug, Default)]
struct Table {
    total: u64,
    per_peer: HashMap<Vec<u8>, u64>,
}

/// **The reservation table**: how many bytes peers have DECLARED they will send, per peer and across the node. Bounded by the number of
/// peers it admits (`node_max / 1`: a reservation is at least one byte, but [`MAX_REASSEMBLIES`] times the ceiling is the sum). Never
/// queues: a refusal is immediate.
#[derive(Debug)]
pub struct PieceReservations {
    table: Mutex<Table>,
    per_peer_max: u64,
    node_max: u64,
}

impl Default for PieceReservations {
    fn default() -> Self {
        Self::with_limits(PIECE_PEER_RESERVATION_BYTES, PIECE_NODE_RESERVATION_BYTES)
    }
}

/// A held reservation: frees itself on drop (complete, fault, timeout, the stream's drop, a disconnect).
#[derive(Debug)]
pub struct Reservation {
    owner: Arc<PieceReservations>,
    peer: Vec<u8>,
    bytes: u64,
}

impl Reservation {
    /// The bytes this reservation holds.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

impl Drop for Reservation {
    fn drop(&mut self) {
        let mut t = self.owner.table.lock().unwrap_or_else(|e| e.into_inner());
        t.total = t.total.saturating_sub(self.bytes);
        t.per_peer.remove(&self.peer);
    }
}

impl PieceReservations {
    pub fn with_limits(per_peer_max: u64, node_max: u64) -> Self {
        Self { table: Mutex::new(Table::default()), per_peer_max, node_max }
    }

    /// Reserve `total_len` bytes for `peer`'s one block. Checked in this order: the declared total (`0 < total_len <= per_peer_max`), the
    /// peer's one-block rule, then the node-wide budget. Nothing is allocated here: a reservation is a counter.
    pub fn reserve(self: &Arc<Self>, peer: &[u8], total_len: u64) -> Result<Reservation, ReserveRefusal> {
        if total_len == 0 || total_len > self.per_peer_max {
            return Err(ReserveRefusal::BadTotal(total_len));
        }
        let mut t = self.table.lock().unwrap_or_else(|e| e.into_inner());
        if t.per_peer.contains_key(peer) {
            return Err(ReserveRefusal::PeerAlreadyOpen);
        }
        if t.total.saturating_add(total_len) > self.node_max {
            return Err(ReserveRefusal::NodeFull { reserved: t.total, wanted: total_len });
        }
        t.total += total_len;
        t.per_peer.insert(peer.to_vec(), total_len);
        Ok(Reservation { owner: self.clone(), peer: peer.to_vec(), bytes: total_len })
    }

    /// Bytes reserved now, node-wide.
    pub fn reserved(&self) -> u64 {
        self.table.lock().unwrap_or_else(|e| e.into_inner()).total
    }

    /// Peers holding a reservation now.
    pub fn peers(&self) -> usize {
        self.table.lock().unwrap_or_else(|e| e.into_inner()).per_peer.len()
    }

    pub fn is_empty(&self) -> bool {
        self.peers() == 0 && self.reserved() == 0
    }

    pub fn node_max(&self) -> u64 {
        self.node_max
    }
}

/// What a piece (or the lack of one) did wrong, before it is filed as an [`AgcSyncError`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PieceFault {
    /// A framing fault: the PEER's. `BanTerm::Short` by `FaultClass::BadPieces`.
    Bad(String),
    /// A limit of THIS node's (the declared total above this chain's own cap for the next block): never a ban.
    OverOurCap(String),
    /// Nobody at fault: this node's budget is full right now.
    TryLater(String),
    /// The connection ended, or the peer went quiet: the transport failed, nothing is scored.
    Transport(String),
}

impl From<PieceFault> for AgcSyncError {
    fn from(f: PieceFault) -> Self {
        match f {
            PieceFault::Bad(m) => AgcSyncError::BadPieces(m),
            PieceFault::OverOurCap(m) => AgcSyncError::OverOurCap(m),
            PieceFault::TryLater(m) => AgcSyncError::TryLater(m),
            PieceFault::Transport(m) => AgcSyncError::Transport(m),
        }
    }
}

/// What one accepted item did.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    /// A START or a CHUNK that is not the last: more is expected.
    More,
    /// A block is complete: its height and its canonical bytes (exactly the declared length).
    Block { height: u64, bytes: Vec<u8> },
}

/// The numbers a reassembly enforces; the node's are the constants, a test may use smaller ones.
#[derive(Clone, Copy, Debug)]
pub struct ReassemblyLimits {
    pub piece_bytes: usize,
    pub ceiling: u64,
    pub idle: Duration,
    pub whole: Duration,
}

impl Default for ReassemblyLimits {
    fn default() -> Self {
        Self {
            piece_bytes: BLOCK_PIECE_BYTES,
            ceiling: PIECE_PEER_RESERVATION_BYTES,
            idle: PIECE_IDLE_TIMEOUT,
            whole: PIECE_BLOCK_TIMEOUT,
        }
    }
}

struct Open {
    height: u64,
    total: u64,
    next_index: u64,
    buf: Vec<u8>,
    started: Instant,
    last_piece: Instant,
    /// Freed when this `Open` is dropped, however it is.
    _reservation: Reservation,
}

/// **The reassembly of the blocks one request asked for.** It consumes START and CHUNK items and enforces every framing rule: the order, the
/// size of a piece, the declared total, one block at a time, and the heights asked for. It reserves the declared total BEFORE any buffer
/// exists, grows the buffer by what arrived, and frees the reservation on every exit (the guard drops with it). Time is passed in, so a test
/// uses an injected clock and never a real sleep.
pub struct BlockReassembly {
    limits: ReassemblyLimits,
    peer: Vec<u8>,
    reservations: Arc<PieceReservations>,
    /// The height the next START must name.
    next_height: u64,
    /// One past the last height asked for.
    end_height: u64,
    /// This chain's own bound on a block's whole length (`max_whole_block_bytes`, Story 17.18), where the chain knows it: `(height, bytes)`,
    /// the block at tip + 1.
    own_cap: Option<(u64, u128)>,
    open: Option<Open>,
}

impl BlockReassembly {
    /// For the blocks `start .. start + count`, taken from `peer` (its node id bytes; empty for a test peer with none).
    pub fn new(
        limits: ReassemblyLimits,
        reservations: Arc<PieceReservations>,
        peer: &[u8],
        start: u64,
        count: u64,
        own_cap: Option<(u64, u128)>,
    ) -> Self {
        Self {
            limits,
            peer: peer.to_vec(),
            reservations,
            next_height: start,
            end_height: start.saturating_add(count),
            own_cap,
            open: None,
        }
    }

    /// Bytes buffered for the open block (tests).
    pub fn buffered(&self) -> usize {
        self.open.as_ref().map_or(0, |o| o.buf.len())
    }

    /// The open block's bytes so far and the time since its START at `now`.
    pub fn open_progress(&self, now: Instant) -> Option<(u64, Duration)> {
        self.open.as_ref().map(|o| (o.buf.len() as u64, now.saturating_duration_since(o.started)))
    }

    /// Is a block open?
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// How long from `now` until the open block must have its next piece (the idle limit) and must be whole (the whole-block limit), the sooner
    /// of the two; `None` when no block is open. The caller's read of the next item is bounded by this.
    pub fn time_left(&self, now: Instant) -> Option<Duration> {
        self.open.as_ref().map(|o| {
            let idle = self.limits.idle.saturating_sub(now.saturating_duration_since(o.last_piece));
            let whole = self.limits.whole.saturating_sub(now.saturating_duration_since(o.started));
            idle.min(whole)
        })
    }

    /// The timeout that has fired at `now`, if a block is open and one has.
    pub fn expired(&self, now: Instant) -> Option<PieceFault> {
        let o = self.open.as_ref()?;
        if now.saturating_duration_since(o.last_piece) >= self.limits.idle {
            return Some(PieceFault::Transport(format!(
                "block {} went quiet after {} of {} bytes (idle timeout)",
                o.height,
                o.buf.len(),
                o.total
            )));
        }
        if now.saturating_duration_since(o.started) >= self.limits.whole {
            return Some(PieceFault::Transport(format!(
                "block {} took longer than the whole-block timeout ({} of {} bytes)",
                o.height,
                o.buf.len(),
                o.total
            )));
        }
        None
    }

    /// Accept one item at `now`. A fault drops the open block (and frees its reservation) before it returns.
    pub fn push(&mut self, item: AgcBlockPiece, now: Instant) -> Result<Step, PieceFault> {
        let result = self.push_inner(item, now);
        if result.is_err() {
            self.open = None;
        }
        result
    }

    fn push_inner(&mut self, item: AgcBlockPiece, now: Instant) -> Result<Step, PieceFault> {
        if let Some(fault) = self.expired(now) {
            return Err(fault);
        }
        match item.kind {
            None => Err(PieceFault::Bad("an item that is neither a start nor a piece".into())),
            Some(Kind::Start(AgcBlockPieceStart { height, total_len })) => self.start(height, total_len, now),
            Some(Kind::Chunk(AgcBlockPieceChunk { index, data })) => self.chunk(index, data, now),
        }
    }

    fn start(&mut self, height: u64, total_len: u64, now: Instant) -> Result<Step, PieceFault> {
        if self.open.is_some() {
            return Err(PieceFault::Bad(format!("block {height} started before the block open was complete")));
        }
        if height >= self.end_height {
            return Err(PieceFault::Bad(format!("block {height} is after the last one asked for ({})", self.end_height.saturating_sub(1))));
        }
        if height != self.next_height {
            return Err(PieceFault::Bad(format!("block {height} started, block {} was next", self.next_height)));
        }
        // The declared total is checked BEFORE any memory is set aside or any reservation made: the ceiling first (always), then this
        // chain's own cap for the block at tip + 1 (where it is known).
        if total_len == 0 || total_len > self.limits.ceiling {
            return Err(PieceFault::Bad(format!("block {height} declares {total_len} bytes (1 to {})", self.limits.ceiling)));
        }
        if let Some((cap_height, cap)) = self.own_cap {
            if cap_height == height && u128::from(total_len) > cap {
                return Err(PieceFault::OverOurCap(format!("block {height} declares {total_len} bytes, over the {cap} this node allows for the next block")));
            }
        }
        let reservation = match self.reservations.reserve(&self.peer, total_len) {
            Ok(r) => r,
            Err(ReserveRefusal::BadTotal(n)) => return Err(PieceFault::Bad(format!("block {height} declares {n} bytes"))),
            Err(ReserveRefusal::PeerAlreadyOpen) => {
                return Err(PieceFault::Bad("a second block was started by one peer before the first completed".into()))
            },
            Err(ReserveRefusal::NodeFull { reserved, wanted }) => {
                return Err(PieceFault::TryLater(format!(
                    "this node's piece budget is full ({reserved} bytes reserved, {wanted} wanted); try again shortly"
                )))
            },
        };
        self.open = Some(Open {
            height,
            total: total_len,
            next_index: 0,
            buf: Vec::new(),
            started: now,
            last_piece: now,
            _reservation: reservation,
        });
        Ok(Step::More)
    }

    fn chunk(&mut self, index: u64, data: Vec<u8>, now: Instant) -> Result<Step, PieceFault> {
        let piece_bytes = self.limits.piece_bytes;
        let Some(open) = self.open.as_mut() else {
            return Err(PieceFault::Bad("a piece before any start".into()));
        };
        if data.is_empty() {
            return Err(PieceFault::Bad(format!("an empty piece {index} of block {}", open.height)));
        }
        if data.len() > piece_bytes {
            return Err(PieceFault::Bad(format!("piece {index} of block {} is {} bytes (at most {piece_bytes})", open.height, data.len())));
        }
        if index != open.next_index {
            return Err(PieceFault::Bad(format!("piece {index} of block {} arrived, piece {} was next", open.height, open.next_index)));
        }
        if open.buf.len() as u64 + data.len() as u64 > open.total {
            return Err(PieceFault::Bad(format!("block {} runs past its declared {} bytes", open.height, open.total)));
        }
        // The buffer grows by exactly what arrived (never `with_capacity(declared)`), and not by the allocator's doubling either.
        open.buf.reserve_exact(data.len());
        open.buf.extend_from_slice(&data);
        open.next_index += 1;
        open.last_piece = now;
        if open.buf.len() as u64 == open.total {
            let done = self.open.take().expect("just matched Some");
            self.next_height = done.height.saturating_add(1);
            return Ok(Step::Block { height: done.height, bytes: done.buf });
        }
        Ok(Step::More)
    }

    /// The stream ended. A block still open means the connection ended early: the transport's failure, nothing scored; the reservation is freed.
    pub fn finish(&mut self) -> Result<(), PieceFault> {
        match self.open.take() {
            None => Ok(()),
            Some(o) => Err(PieceFault::Transport(format!("the stream ended after {} of {} bytes of block {}", o.buf.len(), o.total, o.height))),
        }
    }
}

/// A stream of a peer's pieces, with the transport's failures already filed as [`AgcSyncError`].
pub type PieceStream = Pin<Box<dyn Stream<Item = Result<AgcBlockPiece, AgcSyncError>> + Send>>;

/// **Where a client gets pieces from.** `Ok(None)` means the peer does not offer version 2 (the negotiation was refused): the caller reports
/// "this peer cannot serve it", never the peer's fault. A trait so a test can serve version 2 in process.
#[async_trait]
pub trait AgcPiecesTransport: Send + Sync {
    async fn open(&self, start_height: u64, count: u64) -> Result<Option<PieceStream>, AgcSyncError>;
}

/// **Is this the answer of a peer that does not offer the protocol?** A peer without `t/agcsync/2` fails the substream negotiation, or its
/// RPC server rejects the handshake as `ProtocolNotSupported`. Both are "not offered", never a fault.
pub fn is_protocol_not_offered(e: &RpcError) -> bool {
    matches!(
        e,
        RpcError::HandshakeError(RpcHandshakeError::Rejected(HandshakeRejectReason::ProtocolNotSupported)) |
            RpcError::PeerConnectionError(PeerConnectionError::ProtocolError(
                ProtocolError::ProtocolOutboundNegotiationFailed { .. } |
                    ProtocolError::ProtocolNegotiationTerminatedByPeer |
                    ProtocolError::ProtocolNotRegistered
            ))
    )
}

#[derive(Default)]
struct Lazy {
    client: Option<AgcPiecesClient>,
    /// `Some(false)`: the peer was found not to offer version 2; not asked again.
    offered: Option<bool>,
}

/// **The real transport: a peer connection, and a SECOND RPC session opened only when a block needs it** (no session for version 2 exists until
/// `open` is first called, and none at all for a node whose blocks all fit one message).
pub struct ConnectionPieces {
    conn: tokio::sync::Mutex<PeerConnection>,
    lazy: tokio::sync::Mutex<Lazy>,
    deadline: Duration,
}

impl ConnectionPieces {
    /// `deadline`: the per-request deadline of the version-2 client. It applies to each stream ITEM as it is read (the RPC client times each
    /// response), so one piece, not the whole block, must arrive inside it.
    pub fn new(conn: PeerConnection, deadline: Duration) -> Self {
        Self { conn: tokio::sync::Mutex::new(conn), lazy: tokio::sync::Mutex::new(Lazy::default()), deadline }
    }
}

#[async_trait]
impl AgcPiecesTransport for ConnectionPieces {
    async fn open(&self, start_height: u64, count: u64) -> Result<Option<PieceStream>, AgcSyncError> {
        let mut lazy = self.lazy.lock().await;
        if lazy.offered == Some(false) {
            return Ok(None);
        }
        if lazy.client.is_none() {
            let builder = AgcPiecesClient::builder()
                .with_deadline(self.deadline)
                .with_deadline_grace_period(Duration::from_secs(5));
            match self.conn.lock().await.connect_rpc_using_builder(builder).await {
                Ok(client) => {
                    lazy.client = Some(client);
                    lazy.offered = Some(true);
                },
                Err(e) if is_protocol_not_offered(&e) => {
                    lazy.offered = Some(false);
                    return Ok(None);
                },
                Err(e) => return Err(e.into()),
            }
        }
        let client = lazy.client.as_mut().expect("just set");
        match client.sync_agc_block_pieces(AgcBlockPiecesRequest { start_height, count }).await {
            Ok(mut stream) => {
                // A server-streaming handler's refusal arrives as the FIRST item, so the first item is read here: a node that registers the protocol and
                // answers no method (`unsupported_method`, or `not_implemented` with no chain model) does not offer it; anything else goes on to the caller.
                let first = stream.next().await;
                if let Some(Err(RpcError::RequestFailed(status))) = &first {
                    if matches!(status.as_status_code(), RpcStatusCode::UnsupportedMethod | RpcStatusCode::NotImplemented) {
                        lazy.client = None;
                        lazy.offered = Some(false);
                        return Ok(None);
                    }
                }
                let head = futures::stream::iter(first.into_iter().map(|r| r.map_err(AgcSyncError::from)));
                Ok(Some(Box::pin(head.chain(stream.map(|r| r.map_err(AgcSyncError::from))))))
            },
            // A node that registers the protocol and answers no method (`unsupported_method`, or `not_implemented` with no chain model) does not offer it.
            Err(RpcError::RequestFailed(status))
                if matches!(status.as_status_code(), RpcStatusCode::UnsupportedMethod | RpcStatusCode::NotImplemented) =>
            {
                lazy.client = None;
                lazy.offered = Some(false);
                Ok(None)
            },
            Err(e) => {
                // A failed request leaves the session in an unknown state: the next one opens a fresh one.
                lazy.client = None;
                Err(e.into())
            },
        }
    }
}
