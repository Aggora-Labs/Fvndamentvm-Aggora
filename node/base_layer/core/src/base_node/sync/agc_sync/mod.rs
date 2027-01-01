// Copyright 2026. The AggoraCoin Project
//
// Story 2.6j (D-105): **header-first sync of AGC's chain between peers.**
//
// ## The design note (D-105's first task; Story 2.6j, cited against the tree at `aff69b2`)
//
// Which Tari sync / propagation messages carry a `Block` or `BlockHeader` today, and what the AGC equivalent is:
//
// | Tari message (file:line) | carries | AGC equivalent (this module) |
// |---|---|---|
// | `BlockBodyResponse` (`base_node/proto/rpc.proto:20`) | a Tari `AggregateBody` | `sync_agc_blocks` streams `tari.core.AgcBlock` |
// | `FindChainSplitResponse` (`rpc.proto:44`) | Tari `BlockHeader`s | `find_agc_chain_split` answers a height; `sync_agc_headers` streams `tari.core.AgcBlockHeader` |
// | `SyncHeadersRequest` / `SyncBlocksRequest` (`rpc.proto:28`, `:9`) | hashes | heights (AGC has no hash index to walk by) |
// | `NewBlock` (`proto/block.proto:71`) | Mimblewimble kernels and outputs | the `AgcBlock` itself, handed to `comms_interface::agc_blocks` |
// | `sync/rpc/service.rs` `sync_blocks` / `sync_headers` / `find_chain_split` | legacy `AsyncBlockchainDb` | `AgcSyncRpcService` over the `ChainModelDriver` |
//
// (Story 2.6s, D-125: the Mimblewimble-typed messages in this table, `BlockBodyResponse` and `NewBlock`, were later DELETED from the
// protos; the table is the dated design note, not a map of what is on disk.)
//
// **Reuse the Tari envelope with an opaque payload? No** (D-105 §1): every Tari message above is typed to Mimblewimble and none can
// carry an `AgcBlock`. **A new message? Yes, ADDITIVELY**: a second RPC protocol, `t/agcsync/1`, beside `t/blksync/1`. It is
// registered on every node, and with the driver slot empty (flag false, every network today) every method answers
// `not_implemented` (D-105); it serves only when the slot is filled (flag TRUE). No Tari message, number or field changes.
//
// **Does this freeze anything genesis would?** No (D-105 §2, the escalation clause read and not fired). The block and header bytes
// are the consensus encodings Story 2.6a fixed and this story adds NOTHING to them: no hash, no header field, no byte of either.
// The messages in `agc_sync.proto` are transport: heights, counts and the two consensus messages. A node can change them with a
// protocol name bump and no fork.
//
// **Pruning / horizon sync.** AGC has no Mimblewimble pruning horizon: there is no kernel MMR to prune, no UTXO set to sync and no
// "horizon height" below which blocks are dropped. The nearest equivalent is the engine's REWIND FLOOR (`roots.rewind_floor()`:
// `ROOT_RETENTION` heights behind the tip, D-55), which bounds how far back a fork can be taken, not what is stored. The
// equivalent of horizon sync for AGC (state sync from a founder-checkpointed snapshot, I-8) does not exist yet and is not this
// story's. The legacy `horizon_state_sync/` (and the header and block sync beside it) was never called from this
// module and was deleted by Story 2.6q: the AGC sync is a library entry point, `AgcSynchronizer::sync_with`.
//
// **A peer branch longer than one branch.** A round judges at most `MAX_BRANCH_LEN` blocks of a peer's branch. If the peer's branch
// is longer and that first stretch is not stronger than ours, the answer is `AgcSyncOutcome::branch_truncated` (undecided, nothing
// taken), NOT `peer_not_heavier`; if the stretch IS stronger the reorg is made and the next round extends. A sync is also capped at
// `MAX_SYNC_ROUNDS` rounds (a peer that never stops extending, or keeps changing its tip, ends the call with a `Transport` error),
// and when this node's own tip moves under a round (the announce handler applied a block) the round restarts instead of faulting
// the peer. (Not tested at full size, since a 720-block fork is too slow to build per test run: both outcomes are tested with the
// per-round bound lowered through `AgcSynchronizer::with_max_branch_len`, and the engine bounds a branch at `MAX_BRANCH_LEN` itself.)
//
// **What this does NOT do (stated, not hidden).** (1) The node's state machine does not call `sync_with` yet: wiring it into a
// listening / sync-trigger loop is part of the cutover (Story 2.6h), which owns the flip. (2) No gossip transport for a freshly
// mined block: `comms_interface::agc_blocks` is the entry point a gossiped `AgcBlock` is handed to, and registering a DHT message
// type for it is the cutover's. (3) Blocks served are the ones this node applied since it began keeping them
// (`chain_storage::agc_block_store`); a node that has never kept a block serves none, and a peer then syncs from someone else.
use tari_comms::protocol::rpc::{Request, Response, RpcStatus, Streaming};
use tari_comms_rpc_macros::tari_rpc;

use crate::proto::{
    self,
    base_node::{
        AgcAnnouncementMessage,
        AgcFetchPaymentsRequest,
        AgcFetchPaymentsResponse,
        AgcFindChainSplitRequest,
        AgcFindChainSplitResponse,
        AgcRelayItemRequest,
        AgcPushBlockRequest,
        AgcPushBlockResponse,
        AgcPushCompactRequest,
        AgcPushCompactResponse,
        AgcRelayItemResponse,
        AgcSyncBlocksRequest,
        AgcSyncHeadersRequest,
        AgcTipResponse,
    },
};

mod catch_up;
mod compact;
mod extension_credit;
mod look_around;
mod pieces;
mod push_slots;
mod service;
mod synchronizer;

#[cfg(test)]
pub(crate) use compact::{accept_announcement, decode_fetched, fetch_request};
pub use catch_up::{CatchUp, Watched};
pub use extension_credit::{ExtensionCredit, EXTENSION_CREDIT, EXTENSION_CREDIT_AT_START, EXTENSION_CREDIT_PERIOD, UNHEARD_LIMIT, UNHEARD_WAIT};
pub use look_around::{Neighbours, LOOK_ANSWER_LIMIT, LOOK_BATCH_WAIT, LOOK_DECLARES, LOOK_PROOF_WAIT, LOOK_SHORT_LIMIT, MAX_NEIGHBOURS_ASKED};
pub use compact::{AgcCompactTransport, CompactSyncPeer, COMPACT_POLL_MAX_BLOCKS};
pub use pieces::{
    chunk_piece,
    is_protocol_not_offered,
    pieces_of,
    start_piece,
    AgcPiecesClient,
    AgcPiecesServer,
    AgcPiecesService,
    AgcPiecesTransport,
    BlockReassembly,
    ConnectionPieces,
    PieceFault,
    PieceReservations,
    PieceStream,
    ReassemblyLimits,
    Reservation,
    ReserveRefusal,
    Step,
    BLOCK_PIECE_BYTES,
    MAX_REASSEMBLIES,
    PIECE_BLOCK_TIMEOUT,
    PIECE_IDLE_TIMEOUT,
    PIECE_NODE_RESERVATION_BYTES,
    PIECE_PEER_RESERVATION_BYTES,
    PROGRESS_PER_PIECE,
    PiecePace,
    ProvisionalCredit,
};
pub use pieces::{
    active_small_sync_limits,
    check_small_sync_network,
    check_small_sync_piece_env,
    pieces_service_enabled,
    small_sync_env_note,
    small_sync_limits_for,
    ONE_MESSAGE_LIMIT_ENV,
    PIECE_BYTES_ENV,
};
#[cfg(feature = "localnet-small-sync-message")]
pub use pieces::LOCALNET_SMALL_SYNC_MARKER;
pub use push_slots::{
    FetchLeft,
    FetchWindows,
    FreePush,
    FreePushes,
    FREE_PUSHES_PER_RANGE,
    FREE_PUSH_WINDOW,
    MAX_DIALLED_PUSH_CALLS,
    MAX_FREE_PUSH_RANGES,
    FETCH_HIT_UNIT_BYTES,
    FETCH_WINDOW,
    FETCH_WINDOW_BYTES,
    FETCH_WINDOW_REQUESTS,
    MAX_FETCH_WINDOWS,
    HeaderWindows,
    HEADER_WINDOW,
    HEADER_WINDOW_BYTES,
    MAX_HEADER_WINDOWS,
    PushRefusalKind,
    PushRefusalRecord,
    PushRefusals,
    PushSlot,
    PushSlots,
    StreamSession,
    StreamSessions,
    SessionRefusal,
    ProofCharge,
    ProofOutcome,
    StrangerProofs,
    MAX_PROVEN_RELAYERS,
    STRANGER_PROOFS_PER_RANGE,
    BAD_ITEMS_PER_RANGE,
    RelaySlots,
    MAX_CONCURRENT_PUSH_CALLS,
    MAX_CONCURRENT_RELAY_CALLS,
    MAX_PUSH_CALLS_PER_PEER,
    MAX_REFUSAL_RECORDS,
    MAX_RELAY_CALLS_PER_PEER,
    ServingBudget,
    ServingKind,
    ServingRefusal,
    ServingStream,
    StreamPace,
    HEADER_SERVING_BYTES,
    RESERVED_CHOSEN_SERVING_BYTES,
    RESERVED_CHOSEN_STREAMS,
    STREAM_MIN_BYTES_PER_WINDOW,
    STREAM_RATE_WINDOW,
    DECODE_WEIGHT,
    MAX_CONCURRENT_STREAMS,
    MAX_CUT_NETWORKS,
    MAX_STREAMS_PER_ADDRESS,
    STREAM_CUT_WAIT,
    STREAM_IDLE_LIMIT,
    SERVING_LOG_EVERY,
    SERVING_WINDOW,
    SERVING_WINDOW_BYTES,
};
pub use service::{
    create_agc_sync_rpc_service,
    create_agc_sync_rpc_service_for,
    create_agc_sync_rpc_services_for,
    live_service,
    DriverPool,
    AgcPiecesRpcService,
    StreamHold,
    AgcSyncRpcService,
    STRANGER_PROOFS_PER_SEC,
    STRANGER_PROOF_BURST,
    FETCH_CACHE_BYTES,
    FETCH_CACHE_SLOTS,
    FETCH_RESPONSE_CAP_BYTES,
    PEER_REFUSAL_NOT_TAKEN,
    RPC_RESPONSE_HEADER_BYTES,
};
pub use synchronizer::{preempted, HEADER_ASK_BATCH, HEADER_GATE_CHUNK, MAX_UNVERIFIED_HEADER_BYTES, PREEMPTED_FLAG};
pub use synchronizer::{take_blocks_in_pieces, LaneReading, OwedClaim, PieceRules, PieceSource, SyncLanes};
pub use synchronizer::{
    AgcSyncError,
    BlockAsk,
    AgcSyncOutcome,
    AgcTipClaim,
    claim_from_tip_response,
    AgcSyncPeer,
    AgcSyncState,
    AgcSynchronizer,
    MAX_HEADER_ROUNDS,
    MAX_SYNC_ROUNDS,
    RpcAgcSyncPeer,
};

/// **Story 6.4 (D-224): the words a pruning node's `not_found` starts with** when it is asked for a block below its floor: `pruned below F`.
/// A requester recognises them only through [`parse_pruned_below`] (exact form, a `u64` floor) and files the answer as the typed
/// `AgcSyncError::PrunedBelow`, with no score and no credit.
pub const PRUNED_BELOW: &str = "pruned below";

/// The message of a pruning node's `not_found` for a block below `floor`.
pub fn pruned_below_message(floor: u64) -> String {
    format!("{PRUNED_BELOW} {floor}")
}

/// **Story 13.12 (D-228, DW-636): the floor in a pruning node's refusal, parsed.** `Some(F)` only when `details` is EXACTLY
/// `pruned below <u64>` (what [`pruned_below_message`] writes): no prefix, no suffix, no sign, no spaces, digits only. Anything else, a
/// peer's free text that merely contains the words included, is `None` and an ordinary `Transport` error.
pub fn parse_pruned_below(details: &str) -> Option<u64> {
    let digits = details.strip_prefix(PRUNED_BELOW)?.strip_prefix(' ')?;
    if digits.is_empty() || digits.len() > 20 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// **Story 16.25 (D-815 §3, DW-553): the words of `t/agcsync/1`'s refusal of a block whose protobuf form does not fit one message**:
/// `too large for one message <height>`. A requester recognises them only through [`parse_too_large_for_one_message`] (exact form, a `u64`
/// height) and files the answer as the typed `AgcSyncError::TooLargeForOneMessage`: not a fault, not scored, not credited.
pub const TOO_LARGE_FOR_ONE_MESSAGE: &str = "too large for one message";

/// The message of version 1's refusal of the block at `height`.
pub fn too_large_for_one_message_message(height: u64) -> String {
    format!("{TOO_LARGE_FOR_ONE_MESSAGE} {height}")
}

/// **Story 16.25: the height in version 1's refusal, parsed.** `Some(h)` only when `details` is EXACTLY `too large for one message <u64>`
/// (what [`too_large_for_one_message_message`] writes): no prefix, no suffix, no sign, no spaces, digits only. Anything else, a peer's free
/// text that merely contains the words included, is `None` and an ordinary `Transport` error. (The form of [`parse_pruned_below`].)
pub fn parse_too_large_for_one_message(details: &str) -> Option<u64> {
    let digits = details.strip_prefix(TOO_LARGE_FOR_ONE_MESSAGE)?.strip_prefix(' ')?;
    if digits.is_empty() || digits.len() > 20 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// **Story 13.12: the most bytes of a peer's string that reach a log.** A peer's RPC error text may be 6 MiB and carry newlines.
pub const MAX_LOGGED_PEER_TEXT: usize = 200;

/// **Story 13.12 (D-228): a peer-supplied string, safe to log.** Control characters (newlines included) are escaped, so one value is
/// one log line, and the result is cut to [`MAX_LOGGED_PEER_TEXT`] bytes (plus a short marker) whatever the input. Cost is bounded by
/// the cap, not by the input length.
pub fn bounded_peer_text(text: &str) -> String {
    let mut out = String::new();
    for (i, c) in text.char_indices() {
        if out.len() >= MAX_LOGGED_PEER_TEXT {
            out.push_str(&format!("...[{} more bytes cut]", text.len() - i));
            return out;
        }
        if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{85}') {
            out.extend(c.escape_unicode());
        } else {
            out.push(c);
        }
    }
    out
}

/// **Story 12.3:** a claimed work as it goes on the wire (`AgcTipResponse.claimed_work`): big-endian, no leading zero byte, so at most
/// [`MAX_CLAIMED_WORK_BYTES`] bytes; zero is the empty string, which is also what "no claim" is.
pub fn encode_work(work: u128) -> Vec<u8> {
    let be = work.to_be_bytes();
    let skip = be.iter().take_while(|b| **b == 0).count();
    be[skip..].to_vec()
}

/// **Story 12.3:** the claim a peer sent. Empty is "no claim" (`None`); more than [`MAX_CLAIMED_WORK_BYTES`] bytes, or a leading zero
/// byte (a second spelling of one number), is something no honest node sends.
pub fn decode_work(bytes: &[u8]) -> Result<Option<u128>, String> {
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.len() > MAX_CLAIMED_WORK_BYTES {
        return Err(format!("a claimed work of {} bytes (at most {MAX_CLAIMED_WORK_BYTES})", bytes.len()));
    }
    if bytes[0] == 0 {
        return Err("a claimed work with a leading zero byte".into());
    }
    let mut be = [0u8; 16];
    be[16 - bytes.len()..].copy_from_slice(bytes);
    Ok(Some(u128::from_be_bytes(be)))
}

/// **Story 28.9:** how many times this node saw a sync peer whose chain does not even share its genesis, in either direction. A peer's word: it decides
/// nothing (no verdict, no ban), it is only said to the operator.
static OTHER_GENESIS_SEEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn note_other_genesis() {
    OTHER_GENESIS_SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// The count [`OTHER_GENESIS_SEEN`] holds.
pub fn other_genesis_count() -> u64 {
    OTHER_GENESIS_SEEN.load(std::sync::atomic::Ordering::Relaxed)
}

/// The most bytes a claimed work takes on the wire: a `u128`.
pub const MAX_CLAIMED_WORK_BYTES: usize = 16;

/// The most points a `find_agc_chain_split` request may carry (the requester sends its tip, tip-1, tip-2, tip-4, ... and genesis:
/// about `log2(tip) + 2`, then narrows with one-point requests).
pub const MAX_AGC_FIND_POINTS: usize = 64;
/// The most headers one `sync_agc_headers` request returns: one branch's worth (`MAX_BRANCH_LEN`: 1,440 since Story 1.25, 720 at 120 s).
pub const MAX_AGC_SYNC_HEADERS: u64 = crate::chain_storage::agc_state::MAX_BRANCH_LEN;
/// The most blocks one `sync_agc_blocks` request returns. A requester that wants more asks again from where it stopped.
pub const MAX_AGC_SYNC_BLOCKS: u64 = 128;
/// The bytes after which a `sync_agc_blocks` response stops (it always carries at least one block, and it stops AFTER the block
/// that crosses this): what a peer can make this node read and send per request is this plus one block, at most the block ceiling
/// (I-10).
pub const MAX_AGC_SYNC_RESPONSE_BYTES: u64 = 64 * 1024 * 1024;

// `max_items` is the decode budget for a method (Story 12.5c, Tari PR 8095): the most embedded message instances (plus repeated
// bytes/string elements) its request, response or each stream item may carry (see `tari_comms::decode_budget`). The default is 16_384.
// A full `AgcBlock` is the one item that can legitimately exceed it in principle: it counts 1 per payment and 1 per element of
// each `repeated bytes` list, and the RPC frame (6 MiB) holds at most ~31k elements of the smallest real item, so `sync_agc_blocks`
// gets 65_536 (a hostile frame of empty elements is refused at that count, well before prost allocates ~450 B for each).
const AGC_BLOCK_MAX_DECODE_ITEMS: usize = 65_536;

#[tari_rpc(protocol_name = b"t/agcsync/1", server_struct = AgcSyncServer, client_struct = AgcSyncClient)]
pub trait AgcSyncService: Send + Sync + 'static {
    #[rpc(method = 1)]
    async fn get_agc_tip(&self, request: Request<()>) -> Result<Response<AgcTipResponse>, RpcStatus>;

    #[rpc(method = 2)]
    async fn find_agc_chain_split(
        &self,
        request: Request<AgcFindChainSplitRequest>,
    ) -> Result<Response<AgcFindChainSplitResponse>, RpcStatus>;

    #[rpc(method = 3)]
    async fn sync_agc_headers(
        &self,
        request: Request<AgcSyncHeadersRequest>,
    ) -> Result<Streaming<proto::core::AgcBlockHeader>, RpcStatus>;

    #[rpc(method = 4, max_items = AGC_BLOCK_MAX_DECODE_ITEMS)]
    async fn sync_agc_blocks(
        &self,
        request: Request<AgcSyncBlocksRequest>,
    ) -> Result<Streaming<proto::core::AgcBlock>, RpcStatus>;

    /// **Story 4.5 (D-201): the compact twin of method 4.** The same range, clamp and response budget as
    /// `sync_agc_blocks`, but each block is announced as an `AgcCompactBlock` (header, coinbase, nonce, 8-byte salted short ids,
    /// Mechanism 3 items) and not sent in full. ⭐ Story 4.7: LIVE: the poll takes a short gap through it. Additive: for a peer that never calls it, no message and no
    /// message's meaning changes.
    #[rpc(method = 5)]
    async fn sync_agc_blocks_compact(
        &self,
        request: Request<AgcSyncBlocksRequest>,
    ) -> Result<Streaming<AgcAnnouncementMessage>, RpcStatus>;

    /// **Story 4.5: the fetch round of a compact rebuild.** The payments of the block `block_hash` at `height` that the
    /// caller's mempool lacks, answered by `serve_fetch` from that block ALONE (indexed once), never from this node's pool (Story 22.17, D-836:
    /// an id the block does not hold gets nothing). A node that no longer holds that block at `height` answers NotFound.
    #[rpc(method = 6)]
    async fn fetch_agc_payments(
        &self,
        request: Request<AgcFetchPaymentsRequest>,
    ) -> Result<Response<AgcFetchPaymentsResponse>, RpcStatus>;

    /// **Story 9.9 (D-138): relay of one admitted payment or Mechanism 3 item.** The receiver runs the SAME admission as a submit, with
    /// the caller's node id as the sender, so the per-peer junk budget applies. Additive: methods 1-6 are untouched. Story 22.17: a peer's payment refused
    /// as held, spent or conflicting is answered with ONE reason (`PEER_REFUSAL_NOT_TAKEN`); the wallet's door is not this method.
    #[rpc(method = 7)]
    async fn submit_agc_item(
        &self,
        request: Request<AgcRelayItemRequest>,
    ) -> Result<Response<AgcRelayItemResponse>, RpcStatus>;

    /// **Story 9.10 (D-139): push of a block the caller just applied as its tip.** Handled by `AgcAnnounceHandler::handle_new_block_bytes`,
    /// after the length is checked against this chain's own `max_whole_block_bytes` (Story 17.18) and before any decode. The full block, not compact.
    /// Additive: methods 1-7 are untouched.
    #[rpc(method = 8)]
    async fn push_agc_block(&self, request: Request<AgcPushBlockRequest>) -> Result<Response<AgcPushBlockResponse>, RpcStatus>;

    /// **Story 4.7 (DW-517): the compact push.** The block as an announcement (8-byte salted short ids); the receiver checks the header first,
    /// rebuilds from its pool, and either applies the block or names the payments it lacks (outcome 5), which the pusher then sends in a second
    /// call. Method 8 stays the fallback that carries a full block. Additive: methods 1-8 are untouched.
    #[rpc(method = 9)]
    async fn push_agc_compact_block(&self, request: Request<AgcPushCompactRequest>) -> Result<Response<AgcPushCompactResponse>, RpcStatus>;
}

#[cfg(test)]
mod story_13_12_tests {
    use tari_comms::protocol::rpc::{RpcError, RpcStatus};

    use super::*;

    const SIX_MIB: usize = 6 * 1024 * 1024;

    /// Vikram's V6.4-1, brought in: a peer's 6 MiB error text that says the magic words reaches a log as a few hundred bytes at most.
    #[test]
    fn a_six_mib_error_text_logs_at_most_a_few_hundred_bytes() {
        let hostile = format!("pruned below 0 {}", "A".repeat(SIX_MIB));
        let e = AgcSyncError::from(RpcStatus::not_found(&hostile));
        assert!(e.to_string().len() <= 512, "{} bytes", e.to_string().len());
        assert!(bounded_peer_text(&hostile).len() <= MAX_LOGGED_PEER_TEXT + 64);
        let multibyte = "\u{1F600}".repeat(SIX_MIB / 4);
        assert!(bounded_peer_text(&multibyte).len() <= MAX_LOGGED_PEER_TEXT + 64);
        let controls = "\n".repeat(SIX_MIB);
        assert!(bounded_peer_text(&controls).len() <= MAX_LOGGED_PEER_TEXT + 64, "escaped controls are cut by their escaped size");
        assert_eq!(bounded_peer_text("short"), "short");
        assert_eq!(bounded_peer_text(""), "");
    }

    #[test]
    fn an_error_text_with_newlines_cannot_forge_a_log_line() {
        let hostile = "x\n2026-10-26 12:00:00 ERROR forged line\r\n\u{1b}[31mred\u{2028}tail\0";
        let shown = bounded_peer_text(hostile);
        assert!(!shown.chars().any(|c| c.is_control() || c == '\u{2028}'), "{shown:?}");
        let e = AgcSyncError::from(RpcStatus::general(&hostile));
        assert!(!e.to_string().contains('\n') && !e.to_string().contains('\r'), "{e:?}");
    }

    /// The typed path: Story 6.4's behaviour unchanged (recognised; the no-ban-class half is asserted in `story_6_4_pruning`, which may name the ban policy).
    #[test]
    fn a_real_pruned_refusal_is_still_recognised_and_not_scored() {
        for floor in [0u64, 1, 180, u64::MAX] {
            let e = AgcSyncError::from(RpcStatus::not_found(&pruned_below_message(floor)));
            assert!(matches!(e, AgcSyncError::PrunedBelow(f) if f == floor), "{e:?}");
            assert!(e.is_pruned_refusal());
        }
    }

    #[test]
    fn a_peer_that_says_pruned_below_in_free_text_is_an_ordinary_transport_error() {
        let wrong_code = RpcStatus::general(&pruned_below_message(7));
        for status in [
            RpcStatus::not_found("please note: pruned below 7"),
            RpcStatus::not_found("pruned below 7 and more"),
            RpcStatus::not_found("pruned below"),
            RpcStatus::not_found("pruned below "),
            RpcStatus::not_found("pruned below -7"),
            RpcStatus::not_found("pruned below +7"),
            RpcStatus::not_found("pruned below  7"),
            RpcStatus::not_found("pruned below 7\n"),
            RpcStatus::not_found("pruned below 18446744073709551616"),
            RpcStatus::not_found(&format!("pruned below {}", "9".repeat(SIX_MIB))),
            RpcStatus::not_found("pruned below \u{661}"),
            wrong_code,
        ] {
            let e = AgcSyncError::from(status);
            assert!(matches!(e, AgcSyncError::Transport(_)), "{e:?}");
            assert!(!e.is_pruned_refusal());
        }
        assert_eq!(parse_pruned_below("pruned below 18446744073709551615"), Some(u64::MAX));
        // The live wire: a remote refusal arrives as `RpcError::RequestFailed(status)` and takes the same path.
        let wire = AgcSyncError::from(RpcError::RequestFailed(RpcStatus::not_found(&pruned_below_message(180))));
        assert!(matches!(wire, AgcSyncError::PrunedBelow(180)), "{wire:?}");
        let wire = AgcSyncError::from(RpcError::RequestFailed(RpcStatus::not_found("pruned below 1 then 6 MiB")));
        assert!(matches!(wire, AgcSyncError::Transport(_)), "{wire:?}");
    }
}

/// Story 12.5c: the AGC sync RPC protocol id is pinned (the comms hardening ports are zero bytes on the wire).
#[cfg(test)]
mod story_12_5c_protocol_id {
    use tari_comms::protocol::rpc::NamedProtocolService;

    use prost::Message;
    use tari_comms::decode_budget::check_decode_budget;

    use super::{AGC_BLOCK_MAX_DECODE_ITEMS, AgcSyncClient};
    use crate::proto::{core::AgcBlock, core::AgcBlockBody, types::AgcPaymentTransaction};

    #[test]
    fn agc_sync_rpc_protocol_id_is_pinned() {
        assert_eq!(AgcSyncClient::PROTOCOL_NAME, b"t/agcsync/1");
    }

    /// Story 16.25 (T1): the second protocol's id is pinned beside the first, and the first is still `t/agcsync/1`.
    #[test]
    fn agc_sync_pieces_protocol_id_is_pinned() {
        assert_eq!(super::AgcPiecesClient::PROTOCOL_NAME, b"t/agcsync/2");
        assert_eq!(AgcSyncClient::PROTOCOL_NAME, b"t/agcsync/1");
    }

    fn block_with(payments: usize, awards: usize) -> Vec<u8> {
        AgcBlock {
            header: Some(Default::default()),
            body: Some(AgcBlockBody {
                coinbase: vec![Default::default()],
                payments: vec![AgcPaymentTransaction::default(); payments],
                awards: vec![vec![0u8; 200]; awards],
                ..Default::default()
            }),
        }
        .encode_to_vec()
    }

    /// Story 12.5c (Tari PR 8095): a block that fills the 6 MiB RPC frame with real payments (about 6.9 KB each) or real
    /// awards (hundreds of bytes each) is inside the sync stream's decode budget; a frame of empty payment elements
    /// (two bytes each on the wire, hundreds of bytes each once decoded) is refused before prost allocates anything.
    #[test]
    fn the_sync_stream_budget_admits_a_full_block_and_refuses_a_bomb() {
        let full = block_with(900, 0);
        check_decode_budget::<AgcBlock>(&full, AGC_BLOCK_MAX_DECODE_ITEMS).unwrap();
        let many_awards = block_with(0, 30_000);
        check_decode_budget::<AgcBlock>(&many_awards, AGC_BLOCK_MAX_DECODE_ITEMS).unwrap();

        let bomb = block_with(AGC_BLOCK_MAX_DECODE_ITEMS + 1, 0);
        assert!(bomb.len() < tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE);
        check_decode_budget::<AgcBlock>(&bomb, AGC_BLOCK_MAX_DECODE_ITEMS).unwrap_err();
    }

    /// Story 24.3 (D-845): as one element of a repeated list, a placeholder of the measured migration-proof sizes costs the decode budget what any element
    /// costs: one. And under a field number this release does not have, the message form drops it unread. The sizes: prover B's largest sample and prover
    /// A's `[MEASURED]`, and half over A `[ESTIMATE]` (`bench/pq-migration-proof/RESULTS.md`).
    #[test]
    fn story_24_3_the_decode_budget_counts_the_placeholder_as_one_element() {
        let reserved = crate::validation::payment::BN254_FR_MODULUS_BE[0] + 1;
        let body = |element: Option<Vec<u8>>| AgcBlockBody {
            coinbase: vec![Default::default()],
            term_items: element.into_iter().collect(),
            ..Default::default()
        };
        let message = |element| AgcBlock { header: Some(Default::default()), body: Some(body(element)) }.encode_to_vec();
        let count = |m: &[u8]| check_decode_budget::<AgcBlock>(m, AGC_BLOCK_MAX_DECODE_ITEMS).unwrap();
        let without = count(&message(None));
        assert_eq!(count(&message(Some(vec![reserved; 1]))), without + 1);
        for size in [67_754usize, 325_869, 488_804] {
            let full = message(Some(vec![reserved; size]));
            assert!(full.len() < tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE, "{size} B: one frame holds it");
            assert_eq!(count(&full), without + 1, "{size} B is one element");

            // A ninth field of the body, hand-encoded: its key (field 9, length-delimited), its length as a varint, its bytes.
            let mut raw = body(None).encode_to_vec();
            raw.push((9 << 3) | 2);
            let mut length = size;
            while length >= 0x80 {
                raw.push((length & 0x7f) as u8 | 0x80);
                length >>= 7;
            }
            raw.push(length as u8);
            raw.extend(std::iter::repeat(reserved).take(size));
            assert_eq!(AgcBlockBody::decode(raw.as_slice()).unwrap(), body(None), "{size} B: dropped, not read");
        }
    }
}

/// Story 16.25 (T1, T3): the new messages round-trip, and version 1's refusal is recognised only in its exact form.
#[cfg(test)]
mod story_16_25_wire_tests {
    use prost::Message;
    use tari_comms::protocol::rpc::{RpcError, RpcStatus};

    use super::*;
    use crate::proto::base_node::{agc_block_piece::Kind, AgcBlockPiece, AgcBlockPiecesRequest};

    #[test]
    fn the_piece_messages_round_trip() {
        let req = AgcBlockPiecesRequest { start_height: 7, count: 3 };
        assert_eq!(AgcBlockPiecesRequest::decode(req.encode_to_vec().as_slice()).unwrap(), req);
        for item in [start_piece(9, 12_345), chunk_piece(4, vec![1, 2, 3])] {
            let back = AgcBlockPiece::decode(item.encode_to_vec().as_slice()).unwrap();
            assert_eq!(back, item);
        }
        assert!(matches!(start_piece(1, 2).kind, Some(Kind::Start(_))));
        assert!(matches!(chunk_piece(0, vec![1]).kind, Some(Kind::Chunk(_))));
    }

    #[test]
    fn a_real_refusal_is_recognised_and_not_scored() {
        for height in [0u64, 1, 180, u64::MAX] {
            let e = AgcSyncError::from(RpcStatus::bad_request(&too_large_for_one_message_message(height)));
            assert!(matches!(e, AgcSyncError::TooLargeForOneMessage { height: h } if h == height), "{e:?}");
            let wire = AgcSyncError::from(RpcError::RequestFailed(RpcStatus::bad_request(&too_large_for_one_message_message(height))));
            assert!(matches!(wire, AgcSyncError::TooLargeForOneMessage { height: h } if h == height), "{wire:?}");
        }
    }

    #[test]
    fn a_free_text_look_alike_is_an_ordinary_transport_error() {
        let wrong_code = RpcStatus::general(&too_large_for_one_message_message(7));
        for status in [
            RpcStatus::bad_request("please note: too large for one message 7"),
            RpcStatus::bad_request("too large for one message 7 and more"),
            RpcStatus::bad_request("too large for one message"),
            RpcStatus::bad_request("too large for one message "),
            RpcStatus::bad_request("too large for one message -7"),
            RpcStatus::bad_request("too large for one message +7"),
            RpcStatus::bad_request("too large for one message  7"),
            RpcStatus::bad_request("too large for one message 7\n"),
            RpcStatus::bad_request("too large for one message 18446744073709551616"),
            RpcStatus::bad_request(&format!("too large for one message {}", "9".repeat(6 * 1024 * 1024))),
            RpcStatus::bad_request("too large for one message \u{661}"),
            wrong_code,
        ] {
            let e = AgcSyncError::from(status);
            assert!(matches!(e, AgcSyncError::Transport(_)), "{e:?}");
        }
        assert_eq!(parse_too_large_for_one_message("too large for one message 18446744073709551615"), Some(u64::MAX));
    }
}
