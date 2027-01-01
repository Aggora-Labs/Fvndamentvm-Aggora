// Copyright 2026. The AggoraCoin Project
//
// Story 2.6j (D-105): **the client half: header-first sync of AGC's chain from one peer.**
//
// States, in order, each round (`AgcSyncState`): `FindingSplit` (where do the chains part?) -> `SyncingHeaders` (the peer's headers
// from the fork point, then the engine's header-first gate: chain + every proof of work, no payment read) -> `SyncingBlocks` (only
// now the bodies) -> `Idle`. A peer's chain that is longer than one branch is taken in rounds.
//
// ## What a peer can make this node pay (I-10 / D-26, DW-236)
//
// In this order, each before anything dearer, and each bounded by a number this node chose, not the peer:
//   1. the tip and the split: two small messages (`MAX_AGC_FIND_POINTS` points);
//   2. headers: at most `MAX_BRANCH_LEN` of them, each checked against the engine's rules and PROOF OF WORK by
//      `check_headers_bytes` before a single block is requested. A peer without the work for its headers costs this node the
//      proofs of work it could not pay for, and nothing else;
//   3. blocks: each block's header must be byte-equal to the header already authenticated BEFORE its payments are decoded
//      (`take_block`); the running total is held to `MAX_BRANCH_BYTES`; the engine's byte door repeats the gate on its own
//      (`decode_new_branch`), so a caller that skips this module's order is still held to it.
// A peer that fails any of it is `AgcSyncError::PeerFault`, which a caller treats as a ban candidate (the state machine's ban
// policy is the cutover's); a branch bigger than this node's OWN byte limit is `AgcSyncError::OverOurCap`, never a ban candidate
// (DW-248); a peer that merely has no heavier chain is not a fault (`peer_not_heavier`), and neither is a peer on
// a split deeper than this node will take (`cannot_follow`: its headers carried their proof of work, and no body is asked for,
// because no body could change the answer; the headers go to the engine, which raises the stuck report if they are heavier,
// D-82 / D-92 §2 — the node "is refused, stays put, says so").
//
// ## Where the chains part
//
// The points sent are sparse (tip, tip-1, tip-2, tip-4, ..., genesis), so the first one the peer holds is only a LOWER bound on the
// fork. Taken as the fork it would rewind blocks both chains share, and a split of 600 blocks would read as one of 1,024 (beyond
// `MAX_REWIND_DEPTH`). So the split is narrowed by bisection between that point and the one above it the peer did not hold, one
// point an ask: about log2 of the gap, small messages. A peer that answers with a height it was not asked about is a fault.
use std::{
    collections::{HashMap, VecDeque},
    sync::{atomic::AtomicU64, Arc, Mutex},
};

use async_trait::async_trait;
use futures::StreamExt;
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_comms::protocol::rpc::{RpcError, RpcStatus, RpcStatusCode};
use tokio::task;

use super::{
    look_around::{Ahead, Look, LookMemory, Neighbours},
    pieces::{
        AgcPiecesTransport,
        BlockReassembly,
        PieceFault,
        PiecePace,
        PieceReservations,
        PieceStream,
        ProvisionalCredit,
        ReassemblyLimits,
        Step,
    },
    AgcSyncClient,
    ExtensionCredit,
    EXTENSION_CREDIT,
    MAX_AGC_SYNC_BLOCKS,
};
use crate::{
    blocks::agc_block::{AgcBlock, AgcBlockHeader},
    chain_storage::{
        agc_state::{AgcStateError, MAX_BRANCH_BYTES, MAX_BRANCH_LEN},
        chain_model_driver::{ChainModelDriver, DrivenReorg, DrivenTip, DriverError},
    },
    proto,
    proto::base_node::{
        AgcChainPoint,
        AgcFindChainSplitRequest,
        AgcSyncBlocksRequest,
        AgcSyncHeadersRequest,
    },
};

/// Where a sync is, for a caller that wants to say so.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AgcSyncState {
    Idle,
    FindingSplit,
    /// Asking for `count` headers above `fork_height`, then gating them.
    SyncingHeaders { fork_height: u64, count: u64 },
    /// Taking the bodies of the headers just gated, from `next` up to `last`.
    SyncingBlocks { next: u64, last: u64 },
}

#[derive(Debug, thiserror::Error)]
pub enum AgcSyncError {
    /// The transport failed (the peer is gone, timed out, or answered with an error status). Not evidence of misbehaviour.
    #[error("the peer could not be reached or would not answer: {0}")]
    Transport(String),
    /// The peer sent something no honest node sends. A caller may ban it.
    #[error("the peer misbehaved: {0}")]
    PeerFault(String),
    /// **Story 13.12 (D-228): a pruning peer holds no whole block below `F`.** Typed, built only from a floor that PARSED as a `u64`
    /// (`parse_pruned_below` over a `NotFound` status, or the integer in the peer's tip answer), never from a substring of free text.
    /// Not a fault and not scored (`FaultClass` None). It earns nothing by itself (`is_pruned_refusal`).
    #[error("the peer prunes: its pruned below {0}")]
    PrunedBelow(u64),
    /// **DW-248 (Story 2.6k): a limit of THIS node's was reached, not a rule of the peer's.** The answer, or the branch it adds up to,
    /// is bigger than the byte cap this node holds itself to (`MAX_BRANCH_BYTES`, a local placeholder that an honest peer cannot know).
    /// ⛔ NOT a ban candidate: an honest peer on a heavier chain can cause it, and banning it would punish the network for our limit.
    #[error("this node's own byte limit was reached ({0}); the peer is not at fault")]
    OverOurCap(String),
    /// **Story 12.2: retry later, nobody at fault.** The peer's headers carry a RandomX seed this chain has never seen, and the peer's
    /// new-seed budget (or the node's in-flight bound) does not admit a VM build for it now. An honest seed rotation can cause it.
    /// ⛔ NOT a ban candidate and nothing is listed: the next poll asks again.
    #[error("try again later: {0}")]
    TryLater(String),
    /// **Story 12.3: the peer claimed more work than its chain delivered.** Its tip said the chain it ends carries `claimed` work, and the
    /// headers it then served (a chain that passed the header gate and fork choice) add up to `delivered`, which is less. An honest peer
    /// cannot cause it: the claim and the headers are the same chain's sum. A PEER fault, of its own named class so Story 12.4 can act
    /// on it without parsing a message; ⛔ not a ban here (DW-257).
    #[error("the peer claimed {claimed} work and its chain delivered {delivered}")]
    ClaimNotMet { claimed: u128, delivered: u128 },
    /// **Story 12.14 (DW-572): a header whose proof of work fails, served in a sync.** The peer's fault, and never pardoned as "the peer
    /// moved": each such header costs this node one RandomX check and the sender computed nothing, so it ends the sync and earns the
    /// `BadProofOfWork` ban class (the class a pushed block with the same defect earns).
    #[error("the peer served a header whose proof of work fails: {0}")]
    BadProofOfWork(String),
    /// **Story 16.25 (D-815 §3, DW-553): the peer cannot serve this block in ONE message, and has no other way to.** Version 1 refused the block by
    /// name (`too large for one message <height>`, parsed in its exact form only) and the peer does not offer `t/agcsync/2` (or this node has
    /// no way to open it). ⛔ NOT a fault, NOT scored, NOT credited: an honest peer holding a legal block above the frame cannot do otherwise.
    /// The next poll asks another peer.
    #[error("the peer cannot serve block {height} in one message and offers no other way")]
    TooLargeForOneMessage { height: u64 },
    /// **Story 16.25: a piece that does not belong.** A framing fault of `t/agcsync/2`: a piece out of order, past the declared total, before a
    /// start, a second block before the first completed, a total of zero or above the ceiling, a block for the wrong height. The PEER's fault, of
    /// its own named class (`FaultClass::BadPieces`, the short ban).
    #[error("the peer sent a piece that does not belong: {0}")]
    BadPieces(String),
    /// **Story 20.4 (D-834, E5): a piece stream under the minimum byte rate** ([`PiecePace`]). The gate's pace floor, applied to the bytes of
    /// one block: ⛔ slowness is never a ban. The node treats it as it treats a dripping sync.
    #[error("the peer's pieces fell under the minimum byte rate: {0}")]
    SlowPieces(String),
    /// This node's own chain model failed or refused, whole.
    #[error(transparent)]
    Driver(#[from] DriverError),
    /// The chain model has no tip: nothing to sync onto (genesis not applied).
    #[error("this node's AGC chain has no genesis")]
    NoGenesis,
    /// The chains have no common block (a different genesis).
    #[error("the peer's chain shares no block with ours")]
    NoCommonAncestor,
    /// A reorg is needed but this node no longer holds a block of the branch it would replace, so it could not put it back.
    #[error("this node does not hold block {0} of its own chain, so it cannot reorganise away from it safely")]
    MissingOwnBlock(u64),
    #[error("a sync task failed: {0}")]
    Task(String),
}

impl AgcSyncError {
    /// **Story 6.4: whether this is a pruning peer's `not_found("pruned below F")`** (or this node's own reading of the peer's claimed floor).
    /// It is the typed `PrunedBelow`, so it scores nothing. Proven standing does not turn on it (Story 20.5): a peer that served headers and no
    /// block earns none because no block of its was applied, and one whose block was applied before this refusal keeps it.
    pub fn is_pruned_refusal(&self) -> bool {
        matches!(self, AgcSyncError::PrunedBelow(_))
    }
}

impl From<RpcError> for AgcSyncError {
    fn from(e: RpcError) -> Self {
        // Story 13.12: a remote peer's refusal reaches the client as `RequestFailed(status)`; it takes the same typed path as a bare status.
        if let RpcError::RequestFailed(status) = e {
            return AgcSyncError::from(status);
        }
        AgcSyncError::Transport(super::bounded_peer_text(&e.to_string()))
    }
}

impl From<RpcStatus> for AgcSyncError {
    fn from(e: RpcStatus) -> Self {
        // Story 13.12: only a NotFound whose details are exactly `pruned below <u64>` is the typed refusal; the rest is bounded text.
        if e.as_status_code().is_not_found() {
            if let Some(floor) = super::parse_pruned_below(e.details()) {
                return AgcSyncError::PrunedBelow(floor);
            }
        }
        // Story 16.25: version 1's named refusal of a block above one message (a `BadRequest` whose details are EXACTLY the form).
        if e.as_status_code() == RpcStatusCode::BadRequest {
            if let Some(height) = super::parse_too_large_for_one_message(e.details()) {
                return AgcSyncError::TooLargeForOneMessage { height };
            }
        }
        AgcSyncError::Transport(super::bounded_peer_text(&e.to_string()))
    }
}

/// What a sync did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgcSyncOutcome {
    /// Blocks applied to this node's chain (an extension's blocks, or a reorg's new branch).
    pub blocks_applied: u64,
    /// The fork height of the reorg this sync made, if it made one.
    pub reorg_fork_height: Option<u64>,
    /// The peer has a chain that is not strictly stronger than ours: nothing taken, nothing wrong.
    pub peer_not_heavier: bool,
    /// The peer's branch is longer than one branch's worth (`MAX_BRANCH_LEN`), and its first `MAX_BRANCH_LEN` blocks are not
    /// stronger than ours. Only that prefix was judged, so this is NOT "the peer is not heavier": nothing was taken, and nothing is
    /// claimed. (The work of a prefix is real work: if the prefix is not heavier a longer branch usually is not either, but this node
    /// does not say so.)
    pub branch_truncated: bool,
    /// The peer's branch parts from ours deeper than this node will rewind (`MAX_REWIND_DEPTH`) or below its retention floor. Its
    /// headers carried their proof of work, so it is NOT the peer's fault: nothing was taken, no body was asked for when the headers
    /// already showed it, and the engine was told, which raises its stuck report if the branch is heavier (read it through the
    /// driver's `health`; D-82, D-92 §2). The caller sets such a peer aside for a while: asking again gives the same answer.
    pub cannot_follow: bool,
    /// Another peer proved more work than all of this peer's chain holds, or this peer fell silent while it had to prove its own
    /// (`look_around.rs`). Nothing was taken past the point where the two part. Not a fault: this peer may believe its chain.
    pub outweighed: bool,
    /// This node's tip afterwards.
    pub tip: DrivenTip,
}

/// **Story 12.3: what a peer's tip says**: its height and hash, and the work of the chain it ends, as it CLAIMS it. `work` is `None`
/// when the peer sent none (a node that keeps no work, or a test peer).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AgcTipClaim {
    pub height: u64,
    pub hash: FixedHash,
    pub work: Option<u128>,
    /// **Story 6.4 (D-224): the height below which the peer holds no whole block** (it prunes proofs), as it says so. `None`: it holds
    /// every block it has applied, or it never said (an older node, a test peer). A claim, not a proof: all it can do is make this node
    /// ask someone else, so it is believed without cost.
    pub pruned_below: Option<u64>,
    /// **Story 16.27 (D-820): the peer said its floor at all** (zero included). `false`: an older node, or a test peer; counted as "unknown" in the
    /// status, never as a keeper of full blocks. Advisory only: nothing in the sync reads it.
    pub floor_advertised: bool,
}

/// **The one place a peer's tip answer becomes a claim** (the RPC peer calls it; Story 16.27 tests it). `floor_advertised` is copied from the wire as
/// the peer said it: an older server never sends it and reads `false`.
pub fn claim_from_tip_response(r: &crate::proto::base_node::AgcTipResponse) -> Result<Option<AgcTipClaim>, AgcSyncError> {
    if !r.has_tip {
        return Ok(None);
    }
    let hash = FixedHash::try_from(r.hash.as_slice()).map_err(|_| AgcSyncError::PeerFault("a tip hash that is not 32 bytes".into()))?;
    let work = super::decode_work(&r.claimed_work).map_err(AgcSyncError::PeerFault)?;
    Ok(Some(AgcTipClaim { height: r.height, hash, work, pruned_below: (r.pruned_below > 0).then_some(r.pruned_below), floor_advertised: r.floor_advertised }))
}

/// One peer, as the synchronizer needs it. Implemented over the real RPC client ([`RpcAgcSyncPeer`]) and, in tests, over the real
/// server (the service called in process), so the same synchronizer code runs against both.
#[async_trait]
pub trait AgcSyncPeer: Send + Sync {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError>;
    /// **Story 12.3:** the tip with the work the peer claims for its chain. The default has no claim (a test peer); the RPC peer reads it
    /// off the same `get_agc_tip` answer `tip` reads, so asking for the claim costs no second message.
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(self.tip().await?.map(|(height, hash)| AgcTipClaim { height, hash, work: None, pruned_below: None, floor_advertised: false }))
    }
    /// The height of the first of `points` (tip downward) the peer holds, or `None`.
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError>;
    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError>;
    /// **Story 20.13 (E10): [`headers`](Self::headers) for a caller that wants to know the headers are still arriving.** Each header that arrives within the bounds of the
    /// stream is noted in `lanes` ([`SyncLanes::note_header_arrived`]). This is NOT verified work: it never touches the progress counter, so it never stops a proven peer
    /// from taking the gate, and the 15 s rule re-arms only on the time since the last arrival. A peer on a thin link then is not cut while its batch is coming in. The default
    /// notes every header when the call returns (a test peer): the credit is late, never lost.
    async fn headers_credited(&self, start_height: u64, count: u64, lanes: &SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        let out = self.headers(start_height, count).await?;
        for _ in &out {
            lanes.note_header_arrived();
        }
        Ok(out)
    }
    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError>;
    /// **Story 16.25: [`blocks`](Self::blocks) for a caller that has already authenticated the headers of the range** (the synchronizer's
    /// rounds). A peer that can take a block in pieces needs them: the pieces are put together to bytes, and the header read from those bytes is
    /// compared with the authenticated one BEFORE a single payment is built. The default ignores them and is `blocks`: every other peer is unchanged.
    async fn blocks_authenticated(&self, ask: &BlockAsk<'_>) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.blocks(ask.start, ask.count).await
    }
    /// Story 12.2: who this peer is (its node id bytes), so a header's never-seen RandomX seed is charged to ITS budget. `None` (the
    /// default: a test peer) is not charged to anyone.
    fn origin(&self) -> Option<Vec<u8>> {
        None
    }
}

/// **Story 16.25: what a caller that has authenticated the headers asks for** (see [`AgcSyncPeer::blocks_authenticated`]).
pub struct BlockAsk<'a> {
    /// The first block wanted.
    pub start: u64,
    /// How many.
    pub count: u64,
    /// The fork height the round's `headers` start above: `headers[0]` is the header of block `fork + 1`.
    pub fork: u64,
    /// The round's authenticated headers, canonical bytes.
    pub headers: &'a [Vec<u8>],
    /// The sync's progress counter: a piece that counts advances it by `PROGRESS_PER_PIECE`, provisionally until its block has passed its
    /// header (Story 20.4, [`take_blocks_in_pieces`]).
    pub progress: &'a AtomicU64,
    /// This chain's own bound on the WHOLE length of the block at `start` (`max_whole_block_bytes`, Story 17.18), when that block is the next
    /// one after this node's tip; `None` beyond it.
    pub start_block_cap: Option<u128>,
    /// Story 20.11: the sync's lanes, when a caller keeps them: each full piece that counts declares one more unit of the sync's length (a block in pieces is as many
    /// units as it has pieces, the unit the byte floor already counts), so a large honest block is not cut by a ceiling sized for a block of one unit.
    pub lanes: Option<&'a SyncLanes>,
}

/// A peer reached over the real RPC protocol `t/agcsync/1`, and, for a block that does not fit one message, `t/agcsync/2`.
pub struct RpcAgcSyncPeer {
    pub(super) client: tokio::sync::Mutex<AgcSyncClient>,
    origin: Option<Vec<u8>>,
    /// Story 16.25: where this peer's pieces come from. `None`: this node has no way to open version 2 to it.
    pieces: Option<Arc<dyn AgcPiecesTransport>>,
    reservations: Arc<PieceReservations>,
    limits: ReassemblyLimits,
    /// Story 20.4: what this node holds a piece stream to. `None` (a test peer): see [`PieceRules`].
    rules: Option<PieceRules>,
}

impl RpcAgcSyncPeer {
    pub fn new(client: AgcSyncClient) -> Self {
        Self {
            client: tokio::sync::Mutex::new(client),
            origin: None,
            pieces: None,
            reservations: Arc::new(PieceReservations::default()),
            limits: ReassemblyLimits::default(),
            rules: None,
        }
    }

    /// **Story 20.4:** what a piece stream is held to (the node passes its own pace line and network).
    pub fn with_piece_rules(mut self, rules: PieceRules) -> Self {
        self.rules = Some(rules);
        self
    }

    /// **Story 16.25:** how this peer's blocks above one message are fetched: `transport` opens `t/agcsync/2` lazily, and `reservations` is
    /// the NODE's one table (shared by every peer, so the node-wide budget holds across them).
    pub fn with_pieces(mut self, transport: Arc<dyn AgcPiecesTransport>, reservations: Arc<PieceReservations>) -> Self {
        self.pieces = Some(transport);
        self.reservations = reservations;
        self
    }

    /// Story 16.25 (tests): other reassembly limits (a smaller piece, shorter timeouts).
    pub fn with_reassembly_limits(mut self, limits: ReassemblyLimits) -> Self {
        self.limits = limits;
        self
    }

    /// Story 12.2: the peer's node id bytes (see [`AgcSyncPeer::origin`]).
    pub fn with_origin(mut self, node_id: Vec<u8>) -> Self {
        self.origin = Some(node_id);
        self
    }

    /// Story 12.2: the peer the node's poll syncs from, named by its node id: how `agc_peer_sync` builds it, so a header's never-seen
    /// RandomX seed is charged to THAT peer's budget.
    pub fn for_node(client: AgcSyncClient, node_id: &tari_comms::peer_manager::NodeId) -> Self {
        Self::new(client).with_origin(tari_utilities::ByteArray::to_vec(node_id))
    }
}

#[async_trait]
impl AgcSyncPeer for RpcAgcSyncPeer {
    fn origin(&self) -> Option<Vec<u8>> {
        self.origin.clone()
    }

    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let r = self.client.lock().await.get_agc_tip().await?;
        claim_from_tip_response(&r)
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        let request = AgcFindChainSplitRequest {
            points: points.into_iter().map(|(height, hash)| AgcChainPoint { height, hash: hash.to_vec() }).collect(),
        };
        let r = self.client.lock().await.find_agc_chain_split(request).await?;
        Ok(r.found.then_some(r.fork_height))
    }

    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.headers_credited(start_height, count, &SyncLanes::new()).await
    }

    async fn headers_credited(&self, start_height: u64, count: u64, lanes: &SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        let mut client = self.client.lock().await;
        let mut stream = client.sync_agc_headers(AgcSyncHeadersRequest { start_height, count }).await?;
        let mut out = Vec::new();
        let mut bytes: u128 = 0;
        while let Some(h) = stream.next().await {
            let h = h?;
            bytes = bytes.saturating_add(prost::Message::encoded_len(&h) as u128);
            header_stream_bound(out.len() as u64 + 1, count, prost::Message::encoded_len(&h) as u128, bytes)?;
            out.push(h);
            // Story 20.13: a header inside the bounds is "still arriving", nothing more (the proof of work is not checked yet).
            lanes.note_header_arrived();
        }
        Ok(out)
    }

    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let (out, refused) = self.blocks_v1(start_height, count).await?;
        match refused {
            // Nothing before the refusal: the caller learns it now. Blocks before it are handed over first (the next call starts at it).
            Some(height) if out.is_empty() => Err(AgcSyncError::TooLargeForOneMessage { height }),
            _ => Ok(out),
        }
    }

    async fn blocks_authenticated(&self, ask: &BlockAsk<'_>) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let (out, refused) = self.blocks_v1(ask.start, ask.count).await?;
        match refused {
            None => Ok(out),
            // Blocks that fit are handed over first; the next call starts at the one that does not and comes here with nothing.
            Some(_) if !out.is_empty() => Ok(out),
            Some(height) => self.blocks_in_pieces(ask, height).await,
        }
    }
}

impl RpcAgcSyncPeer {
    /// Version 1: the blocks of the range, up to the first one the peer refuses as too large for one message (`Some(height)`; what came before it is
    /// returned), or up to where the stream broke. Any other error, and a break before the first block, is the error.
    async fn blocks_v1(&self, start_height: u64, count: u64) -> Result<(Vec<proto::core::AgcBlock>, Option<u64>), AgcSyncError> {
        let mut client = self.client.lock().await;
        let mut stream = client.sync_agc_blocks(AgcSyncBlocksRequest { start_height, count }).await?;
        let mut out = Vec::new();
        let mut bytes: u128 = 0;
        while let Some(b) = stream.next().await {
            let b = match b {
                Ok(b) => b,
                Err(status) => match AgcSyncError::from(status) {
                    AgcSyncError::TooLargeForOneMessage { height } => {
                        // The refusal names the block that did not fit; a peer that names another is lying about which.
                        let expected = start_height.saturating_add(out.len() as u64);
                        if height != expected {
                            return Err(AgcSyncError::PeerFault(format!("a refusal for block {height}, block {expected} was next")));
                        }
                        return Ok((out, Some(height)));
                    },
                    // The blocks that came whole are good, and over a slow link throwing them away would ask for the same ones for ever.
                    // If the peer is gone, the next ask says so.
                    AgcSyncError::Transport(_) if !out.is_empty() => return Ok((out, None)),
                    e => return Err(e),
                },
            };
            bytes = bytes.saturating_add(prost::Message::encoded_len(&b) as u128);
            stream_bound("blocks", out.len() as u64 + 1, count, bytes)?;
            out.push(b);
        }
        Ok((out, None))
    }

    /// **Story 16.25: the blocks from `height` taken in pieces through `t/agcsync/2`.** A peer without version 2 (or a node with no way to open it)
    /// is `TooLargeForOneMessage`: not a fault. The blocks are put together by [`take_blocks_in_pieces`], and what is returned is what version
    /// 1's `blocks` returns.
    async fn blocks_in_pieces(&self, ask: &BlockAsk<'_>, height: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let not_served = AgcSyncError::TooLargeForOneMessage { height };
        let Some(transport) = &self.pieces else { return Err(not_served) };
        let count = ask.count.saturating_sub(height.saturating_sub(ask.start));
        let Some(stream) = transport.open(height, count).await? else { return Err(not_served) };
        let peer = self.origin.clone().unwrap_or_default();
        let source = PieceSource { peer: &peer, limits: self.limits, reservations: self.reservations.clone(), rules: self.rules };
        take_blocks_in_pieces(ask, height, stream, source).await
    }
}

/// **Story 20.4: what the node holds a piece stream to.**
#[derive(Clone, Copy, Debug)]
pub struct PieceRules {
    /// The minimum byte rate; with it, only a full piece (or the last of a block) counts.
    pub pace: PiecePace,
    /// This chain's network: a block's `body_root` is taken for it.
    pub network: Network,
}

/// **Story 20.4: whose pieces these are, and the numbers they are held to.**
pub struct PieceSource<'a> {
    /// The peer's node id bytes (empty for a test peer with none).
    pub peer: &'a [u8],
    pub limits: ReassemblyLimits,
    pub reservations: Arc<PieceReservations>,
    /// `None` (a test peer): no minimum piece size, no byte floor, and the `body_root` is left to the apply.
    pub rules: Option<PieceRules>,
}

/// **The blocks from `height` of `ask`, put together from `stream`.** Each block is reassembled under the reservation budget, its header is read
/// from the reassembled bytes and compared with the authenticated one BEFORE the body is decoded.
///
/// **Story 20.4 (D-834, E5): what a piece earns.** Under the node's [`PieceRules`] (`rules`; the node always passes them) a piece counts only if it is FULL
/// (`limits.piece_bytes`, as an honest server cuts a block) or completes its block, and only while its stream keeps the minimum byte rate
/// (under it the transfer ends, `SlowPieces`). With no rules (a test peer) there is no minimum size and no rate. Either way the credit is
/// provisional: it is kept only when the block proves to be the one its header announced (the header, and under the rules the body its
/// `body_root` binds), and taken back on every other way out.
pub async fn take_blocks_in_pieces(
    ask: &BlockAsk<'_>,
    height: u64,
    mut stream: PieceStream,
    source: PieceSource<'_>,
) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
    let PieceSource { peer, limits, reservations, rules } = source;
    let pace = rules.map(|r| r.pace);
    // The tokio clock: the real one outside a test, the paused one inside it.
    let clock = || tokio::time::Instant::now().into_std();
    let count = ask.count.saturating_sub(height.saturating_sub(ask.start));
    let own_cap = ask.start_block_cap.map(|cap| (ask.start, cap));
    let mut reassembly = BlockReassembly::new(limits, reservations, peer, height, count, own_cap);
    let mut credit = ProvisionalCredit::new(ask.progress);
    let mut out: Vec<proto::core::AgcBlock> = Vec::new();
    let mut bytes: u128 = 0;
    while (out.len() as u64) < count {
        // Each read waits no longer than the open block's idle or whole-block limit (the idle limit between blocks).
        let wait = reassembly.time_left(clock()).unwrap_or(limits.idle);
        let item = match tokio::time::timeout(wait, stream.next()).await {
            Ok(item) => item,
            Err(_) => {
                let fault = reassembly
                    .expired(clock())
                    .unwrap_or_else(|| PieceFault::Transport("no piece arrived in time".into()));
                return Err(fault.into());
            },
        };
        let piece = match item {
            None => {
                reassembly.finish()?;
                break;
            },
            Some(Err(e)) => return Err(e),
            Some(Ok(piece)) => piece,
        };
        let data_len = match &piece.kind {
            Some(proto::base_node::agc_block_piece::Kind::Chunk(c)) => c.data.len(),
            _ => 0,
        };
        let now = clock();
        match reassembly.push(piece, now)? {
            Step::More => {
                // A full piece is movement, so a slow honest transfer of a big block is not called stalled. Under a pace line a START and a
                // short piece that completes nothing earn nothing.
                if pace.is_none() || data_len >= limits.piece_bytes {
                    credit.add();
                    if let Some(lanes) = ask.lanes {
                        lanes.declare(1);
                    }
                }
                if let (Some(pace), Some((arrived, open_for))) = (pace, reassembly.open_progress(now)) {
                    if pace.is_under(limits.piece_bytes, open_for, arrived) {
                        return Err(AgcSyncError::SlowPieces(format!(
                            "{arrived} bytes of a block in {open_for:?} (the floor is {} bytes each {:?} after {:?})",
                            limits.piece_bytes, pace.step, pace.grace
                        )));
                    }
                }
            },
            Step::Block { height, bytes: block_bytes } => {
                credit.add();
                bytes = bytes.saturating_add(block_bytes.len() as u128);
                stream_bound("blocks", out.len() as u64 + 1, count, bytes)?;
                log::info!(
                    target: "agc::sync",
                    "block {height} ({} bytes) taken in pieces through t/agcsync/2: it did not fit one message",
                    block_bytes.len()
                );
                out.push(block_from_pieces(ask, height, block_bytes, rules.map(|r| r.network))?);
                credit.keep();
            },
        }
    }
    Ok(out)
}

/// **A reassembled block, once its header is the one already authenticated.** The header is read from the bytes alone and compared with the
/// authenticated one BEFORE `from_bytes` builds a payment (the order of `take_block`); a block whose header is not the announced one, that does
/// not decode, or whose canonical re-encoding is not the bytes that arrived is the PEER's fault, as a version-1 block that does not decode is.
fn block_from_pieces(
    ask: &BlockAsk<'_>,
    height: u64,
    bytes: Vec<u8>,
    network: Option<Network>,
) -> Result<proto::core::AgcBlock, AgcSyncError> {
    let expected = expected_header(ask.headers, ask.fork, height)?;
    let (header, _) =
        AgcBlock::decode_header(&bytes).map_err(|e| AgcSyncError::PeerFault(format!("block {height} does not decode: {e}")))?;
    let got = borsh::to_vec(&header).map_err(|e| AgcSyncError::Task(e.to_string()))?;
    if &got != expected {
        return Err(AgcSyncError::PeerFault(format!("block {height} is not the block its header announced")));
    }
    let block = AgcBlock::from_bytes(&bytes).map_err(|e| AgcSyncError::PeerFault(format!("block {height} does not decode: {e}")))?;
    // Story 20.4: the header alone does not make these the announced block; the body it binds does. Checked here so that pieces of the right
    // header over another body keep no credit (the apply repeats it, but a held branch reaches the apply late or never).
    if let Some(network) = network {
        block.check_body_root_for_network(network).map_err(|e| {
            AgcSyncError::PeerFault(format!("block {height} is not the block its header announced: {e}"))
        })?;
    }
    let canonical = block.to_bytes().map_err(|e| AgcSyncError::PeerFault(format!("block {height} does not encode canonically: {e}")))?;
    if canonical != bytes {
        return Err(AgcSyncError::PeerFault(format!("block {height} is not in its canonical encoding ({} bytes arrived, {} canonical)", bytes.len(), canonical.len())));
    }
    proto::core::AgcBlock::try_from(&block).map_err(|e| AgcSyncError::PeerFault(format!("block {height} does not convert: {e}")))
}

/// The authenticated header of block `height` in a round whose headers start above `fork`.
pub(super) fn expected_header(headers: &[Vec<u8>], fork: u64, height: u64) -> Result<&Vec<u8>, AgcSyncError> {
    let index = height
        .checked_sub(fork)
        .and_then(|d| d.checked_sub(1))
        .ok_or_else(|| AgcSyncError::PeerFault("a block at or below the fork point".into()))? as usize;
    headers.get(index).ok_or_else(|| AgcSyncError::PeerFault("a block beyond the headers served".into()))
}

/// The held-branch byte bound a caller asked for, never above the engine's `MAX_BRANCH_BYTES` (see `with_max_bytes`).
fn held_branch_cap(bytes: u128) -> u128 {
    bytes.min(MAX_BRANCH_BYTES)
}

/// The most bytes an HONEST header message can encode to. A header is fixed-size integers and 32-byte hashes plus `pow_data`, which
/// a real header carries as a `PowData`, capped at `u16::MAX` bytes (`NOT_BEFORE_PROOF_BYTES_SIZE`,
/// `transaction_components/src/tari_proof_of_work/proof_of_work.rs:34`); 256 bytes covers every other field and every tag and length.
/// Pinned by `an_honest_header_never_reaches_the_header_bound`.
const MAX_HONEST_HEADER_BYTES: u128 = u16::MAX as u128 + 256;

/// **DW-248 (Story 2.6k review): the bounds on a streamed HEADER answer, where every byte bound is the PEER's.** A header request
/// asks for at most `MAX_BRANCH_LEN` headers, and `MAX_BRANCH_LEN * MAX_HONEST_HEADER_BYTES` (some 94.7 MB, 1,440 x 65,791 B) is below
/// `MAX_BRANCH_BYTES / 8`, itself, so no honest peer can reach either bound: a header over `MAX_HONEST_HEADER_BYTES`, or a header stream over
/// `MAX_BRANCH_BYTES`, is padding a peer chose, and it stays `PeerFault`. ⛔ Never `OverOurCap`: that would let a peer stream a
/// gigabyte of junk headers each round and never become a ban candidate (I-10, D-26).
fn header_stream_bound(items_including_this: u64, asked: u64, this_header: u128, bytes: u128) -> Result<(), AgcSyncError> {
    if items_including_this > asked {
        return Err(AgcSyncError::PeerFault("more headers than were asked for".into()));
    }
    if this_header > MAX_HONEST_HEADER_BYTES || bytes > MAX_BRANCH_BYTES {
        return Err(AgcSyncError::PeerFault("header bytes no honest node sends".into()));
    }
    Ok(())
}

/// **DW-248:** the bounds on one streamed BLOCK answer. More items than were asked for is the PEER's fault (it exceeded its own
/// announcement, which it knew); more bytes than this node will take, within the count asked for, is THIS NODE's limit (`OverOurCap`,
/// never a ban candidate), because honest blocks of up to `max_whole_block_bytes` each can add up to more than `MAX_BRANCH_BYTES`. The count
/// is checked first, so a peer that streams past what it was asked for is still at fault however big it is.
pub(super) fn stream_bound(what: &str, items_including_this: u64, asked: u64, bytes: u128) -> Result<(), AgcSyncError> {
    if items_including_this > asked {
        return Err(AgcSyncError::PeerFault(format!("more {what} than were asked for")));
    }
    if bytes > MAX_BRANCH_BYTES {
        return Err(AgcSyncError::OverOurCap(format!("{what} over {MAX_BRANCH_BYTES} bytes")));
    }
    Ok(())
}

/// **Story 18.8 (DW-603): the bit the sync gate sets in a sync's progress counter when a proven peer takes the gate from it** (`agc_sync_gate::Lease::try_preempt`: one
/// compare-and-swap of the counter from zero, so it succeeds only while NOTHING was verified, and the counter then carries this bit for ever). A sync that
/// sees it makes no chain-changing driver call ([`preempted`]): the apply of a block and the reorganisation are never started once the gate is gone, so a
/// dropped sync cannot leave one running beside the next holder. Far above any count of headers and bodies a sync credits.
pub const PREEMPTED_FLAG: u64 = 1 << 63;

/// Has the gate been taken from the sync that owns `progress`?
pub fn preempted(progress: &AtomicU64) -> bool {
    progress.load(std::sync::atomic::Ordering::SeqCst) & PREEMPTED_FLAG != 0
}

/// A sync whose gate was taken ends here, before any chain-changing call. `TryLater`: nobody is at fault.
fn not_preempted(progress: &AtomicU64) -> Result<(), AgcSyncError> {
    if preempted(progress) {
        return Err(AgcSyncError::TryLater("the sync gate was taken by a proven peer; nothing of ours was changed".into()));
    }
    Ok(())
}

/// **Story 20.11 (D-834, E7): what a sync tells its gate about itself, beside the progress counter.** The synchronizer fills it; the caller (the poll's
/// `sync_and_report`) reads it. It holds (1) the **declared length**: the blocks the sync's ceiling is sized for, read from the FORK the split search found and
/// backed by VERIFIED HEADERS: a round declares at most one batch ([`HEADER_ASK_BATCH`]) beyond the headers that passed the proof-of-work gate (so a peer that
/// claims a long chain and serves one real batch is held to a few hundred seconds, not two hours), and all `want` blocks once their headers are in; and (2) the two
/// **pace lanes**: the headers' and the bodies', each with the time the sync has spent in it (summed over the rounds, so restarting a round regains no grace) and the
/// units it has earned there. Verified units are one counter (`progress`); the bodies' units are what it gained while a body phase ran, the headers' the rest, so a
/// burst of copied headers earns the header lane's units and pre-pays NOTHING of the bodies' line.
#[derive(Default)]
pub struct SyncLanes {
    /// The blocks declared by the rounds that ended, as far as they were shown for the first time in this sync.
    declared_before: AtomicU64,
    /// The blocks the current round has declared (a round's declaration only rises; the pieces of a block in pieces add to it).
    declared_round: AtomicU64,
    changed: tokio::sync::Notify,
    marks: Mutex<LaneMarks>,
    /// Story 20.13: headers that arrived and have not passed the header gate. NOT verified work: the progress counter never reads it.
    arrived: AtomicU64,
    /// Story 20.13: when the last of them arrived.
    last_arrival: Mutex<Option<tokio::time::Instant>>,
    /// The peer's headers showed a switch deeper than this node will take.
    too_deep: std::sync::atomic::AtomicBool,
    /// What this sync has already earned credit for.
    seen: Mutex<SeenWork>,
}

/// The most headers a sync remembers that it credited and has not taken into this node's chain: two whole branches and more. An honest
/// sync holds one branch of them at a time.
const MAX_SEEN_HEADERS: usize = 4_096;

/// **The work of a sync that was new when it came.** A header, and the body under it, count once in a sync, however many rounds show them.
///
/// A header is remembered by its MINING hash (what its proof of work commits to), not by its block hash: the block hash also covers
/// `pow_data` and the nonce, so it could change without new work.
#[derive(Default)]
struct SeenWork {
    /// Each credited header, and whether its body was credited too.
    headers: HashMap<FixedHash, bool>,
    /// The headers whose blocks this node took, oldest first: the ones to forget when room is needed.
    taken: VecDeque<FixedHash>,
    /// Every unit of new work: a header, a body, a piece of a body.
    units: u64,
    /// The new blocks the open round showed: its new headers, and one more for each piece of a new block that came in pieces.
    round_blocks: u64,
    /// The headers that passed the gate and were not new.
    repeated: u64,
}

#[derive(Default, Clone, Copy)]
struct LaneMarks {
    begun: bool,
    in_bodies: bool,
    phase_started: Option<tokio::time::Instant>,
    header_time: std::time::Duration,
    body_time: std::time::Duration,
    /// The units earned by body phases that ended.
    bodies_earned: u64,
    /// The counter when the open body phase began.
    bodies_snap: u64,
    /// The time the phases that ended spent waiting for the peer.
    waited: std::time::Duration,
    /// The time of the open phase that went into this node's own work, and when the work it is at now began.
    own: std::time::Duration,
    own_since: Option<tokio::time::Instant>,
    /// When the look around that is running now began: the clocks of this sync stand still meanwhile.
    look_since: Option<tokio::time::Instant>,
}

impl LaneMarks {
    fn clock(&self, now: tokio::time::Instant) -> tokio::time::Instant {
        self.look_since.map_or(now, |s| s.min(now))
    }
}

/// Where a sync is for the pace lanes: which lane it is in, the time it has spent in that lane over the whole sync, and the units it has earned there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneReading {
    pub in_bodies: bool,
    pub time: std::time::Duration,
    pub units: u64,
}

impl SyncLanes {
    pub fn new() -> Self {
        Self::default()
    }

    /// **Story 20.13:** a header arrived inside the stream's bounds (its proof of work is not checked).
    pub fn note_header_arrived(&self) {
        self.arrived.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        *self.last_arrival.lock().unwrap_or_else(|e| e.into_inner()) = Some(tokio::time::Instant::now());
    }

    /// Headers that arrived and have not passed the header gate.
    pub fn arrived(&self) -> u64 {
        self.arrived.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// When the last header arrived (`None`: none did).
    pub fn last_arrival(&self) -> Option<tokio::time::Instant> {
        *self.last_arrival.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Headers of a branch this node will not follow passed the header gate. It is no progress (nothing of it can be taken), so
    /// nothing is credited and nothing more is declared; the sync is not idle either, so the zero-work rule counts from here.
    pub fn note_too_deep(&self) {
        self.too_deep.store(true, std::sync::atomic::Ordering::SeqCst);
        *self.last_arrival.lock().unwrap_or_else(|e| e.into_inner()) = Some(tokio::time::Instant::now());
    }

    /// Did the peer's headers show a switch deeper than this node will take? Readable however the sync ended.
    pub fn is_too_deep(&self) -> bool {
        self.too_deep.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// `n` of the arrived headers passed the gate: they are verified now.
    pub fn settle_arrived(&self, n: u64) {
        let _ = self.arrived.fetch_update(std::sync::atomic::Ordering::SeqCst, std::sync::atomic::Ordering::SeqCst, |a| Some(a.saturating_sub(n)));
    }

    /// The arrived headers that were never verified are forgotten.
    pub fn clear_arrived(&self) {
        self.arrived.store(0, std::sync::atomic::Ordering::SeqCst);
    }

    /// The blocks declared so far: the sum, over the rounds, of what each declared.
    pub fn declared(&self) -> u64 {
        self.declared_before.load(std::sync::atomic::Ordering::SeqCst).saturating_add(self.declared_round.load(std::sync::atomic::Ordering::SeqCst))
    }

    /// Resolves when a declaration has risen since it was last awaited (a permit is kept, so no change is lost).
    pub async fn declared_changed(&self) {
        self.changed.notified().await
    }

    /// The current round declares `blocks` in all (only ever more than it declared).
    pub fn declare_upto(&self, blocks: u64) {
        if self.declared_round.fetch_max(blocks, std::sync::atomic::Ordering::SeqCst) < blocks {
            self.changed.notify_one();
        }
    }

    /// The current round declares `blocks` more (the pieces of a block that came in pieces).
    pub fn declare(&self, blocks: u64) {
        self.declared_round.fetch_add(blocks, std::sync::atomic::Ordering::SeqCst);
        self.changed.notify_one();
    }

    /// This node asks its other peers about this one's chain: that time is neither the peer's nor the lanes'.
    pub(super) fn look_begins(&self) {
        self.marks.lock().unwrap_or_else(|e| e.into_inner()).look_since.get_or_insert_with(tokio::time::Instant::now);
    }

    pub(super) fn look_ends(&self) {
        let mut m = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(since) = m.look_since.take() {
            m.phase_started = m.phase_started.map(|started| started + since.elapsed());
        }
    }

    fn waited_in_phase(m: &LaneMarks, now: tokio::time::Instant) -> std::time::Duration {
        let now = m.clock(now);
        let own = m.own + m.own_since.map_or(std::time::Duration::ZERO, |s| now.saturating_duration_since(s));
        m.phase_started.map_or(std::time::Duration::ZERO, |s| now.saturating_duration_since(s)).saturating_sub(own)
    }

    fn close_phase(m: &mut LaneMarks, now: tokio::time::Instant, counter: u64) {
        if let Some(since) = m.phase_started {
            let now = m.clock(now);
            let spent = now.saturating_duration_since(since);
            m.waited += Self::waited_in_phase(m, now);
            (m.own, m.own_since) = (std::time::Duration::ZERO, None);
            if m.in_bodies {
                m.body_time += spent;
                m.bodies_earned = m.bodies_earned.saturating_add(counter.saturating_sub(m.bodies_snap));
            } else {
                m.header_time += spent;
            }
        }
    }

    /// Headers that passed the gate: how many of them are new to this sync. Only those are verified work.
    /// When as many as this sync remembers are waiting for their blocks, a further one is not new.
    fn credit_headers(&self, keys: &[FixedHash]) -> u64 {
        let mut s = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        let mut new = 0;
        let passed = keys.len() as u64;
        for key in keys {
            if s.headers.contains_key(key) {
                continue;
            }
            if s.headers.len() >= MAX_SEEN_HEADERS {
                let Some(old) = s.taken.pop_front() else { break };
                s.headers.remove(&old);
            }
            s.headers.insert(*key, false);
            new += 1;
        }
        s.units += new;
        s.round_blocks += new;
        s.repeated += passed - new;
        new
    }

    /// The body under a credited header came, with `pieces` units beside its own. It is new work the first time only.
    fn credit_body(&self, key: &FixedHash, pieces: u64) {
        let mut s = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(came) = s.headers.get_mut(key).filter(|came| !**came) {
            *came = true;
            s.units += 1 + pieces;
            s.round_blocks += pieces;
        }
    }

    /// This node took the blocks of these headers into its chain.
    fn note_taken(&self, keys: &[FixedHash]) {
        let mut s = self.seen.lock().unwrap_or_else(|e| e.into_inner());
        for key in keys {
            // A block taken, dropped and taken again is listed once: the list is as bounded as what is remembered.
            if s.headers.contains_key(key) && !s.taken.contains(key) {
                s.taken.push_back(*key);
            }
        }
    }

    /// The units of new work so far: what a peer showed for the first time in this sync.
    pub fn new_units(&self) -> u64 {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).units
    }

    /// The headers that came again and passed the gate. They are no verified work, but the peer did send them.
    pub fn repeated_headers(&self) -> u64 {
        self.seen.lock().unwrap_or_else(|e| e.into_inner()).repeated
    }

    /// This node has what it asked for and goes on to its own work, which is not time it waits for the peer: to check a full block takes it
    /// seconds, and to weigh a branch and switch to it can take it minutes. It lasts until [`Self::own_work_ends`] or the next phase.
    pub fn own_work_begins(&self) {
        self.marks.lock().unwrap_or_else(|e| e.into_inner()).own_since.get_or_insert_with(tokio::time::Instant::now);
    }

    pub fn own_work_ends(&self) {
        let mut m = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(since) = m.own_since.take() {
            m.own += since.elapsed();
        }
    }

    /// The time this sync has waited for its peer, in both lanes and over all its rounds.
    pub fn waited(&self, now: tokio::time::Instant) -> std::time::Duration {
        let m = *self.marks.lock().unwrap_or_else(|e| e.into_inner());
        m.waited + Self::waited_in_phase(&m, now)
    }

    pub fn begin_round(&self, progress: &AtomicU64) {
        let counter = progress.load(std::sync::atomic::Ordering::SeqCst) & !PREEMPTED_FLAG;
        let now = tokio::time::Instant::now();
        let mut m = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        Self::close_phase(&mut m, now, counter);
        let round = self.declared_round.swap(0, std::sync::atomic::Ordering::SeqCst);
        // A round leaves behind it only the time of the blocks it showed for the first time: else a peer that says its tip moved
        // each time a batch is in, or nearly in, would lengthen its own ceiling by a batch a round, with no new work shown.
        let shown = std::mem::take(&mut self.seen.lock().unwrap_or_else(|e| e.into_inner()).round_blocks);
        self.declared_before.fetch_add(round.min(shown), std::sync::atomic::Ordering::SeqCst);
        *m = LaneMarks { begun: true, in_bodies: false, phase_started: Some(now), ..*m };
    }

    pub fn begin_bodies(&self, progress: &AtomicU64) {
        let counter = progress.load(std::sync::atomic::Ordering::SeqCst) & !PREEMPTED_FLAG;
        let now = tokio::time::Instant::now();
        let mut m = self.marks.lock().unwrap_or_else(|e| e.into_inner());
        Self::close_phase(&mut m, now, counter);
        *m = LaneMarks { in_bodies: true, phase_started: Some(now), bodies_snap: counter, ..*m };
    }

    /// Where the sync is, with `verified` the whole counter (flag masked) and `now`; a sync whose first round has not begun reads as in the header lane
    /// since `fallback_start`.
    pub fn read(&self, verified: u64, now: tokio::time::Instant, fallback_start: tokio::time::Instant) -> LaneReading {
        let m = *self.marks.lock().unwrap_or_else(|e| e.into_inner());
        if !m.begun {
            return LaneReading { in_bodies: false, time: now.saturating_duration_since(fallback_start), units: verified };
        }
        let open = m.phase_started.map_or(std::time::Duration::ZERO, |s| m.clock(now).saturating_duration_since(s));
        if m.in_bodies {
            LaneReading { in_bodies: true, time: m.body_time + open, units: m.bodies_earned.saturating_add(verified.saturating_sub(m.bodies_snap)) }
        } else {
            LaneReading { in_bodies: false, time: m.header_time + open, units: verified.saturating_sub(m.bodies_earned) }
        }
    }
}

/// The synchronizer: one per node, holding the chain model's driver.
pub struct AgcSynchronizer {
    driver: Arc<dyn ChainModelDriver>,
    state: Mutex<AgcSyncState>,
    max_rounds: u32,
    max_bytes: u128,
    max_branch_len: u64,
    max_header_rounds: u32,
    /// The other peers a long catch-up is compared with. `None` (most tests): it is not.
    neighbours: Option<Arc<dyn Neighbours>>,
    pub(super) credit: Arc<ExtensionCredit>,
    pub(super) looked: Mutex<LookMemory>,
}

/// **Story 12.3:** the most requests one round may make to collect its headers when the server stops short at its read budget. An honest
/// server stops only after reading `MAX_AGC_SYNC_RESPONSE_BYTES` (64 MiB), so a range of `MAX_BRANCH_LEN` headers takes at most
/// `MAX_BRANCH_LEN` requests only if every block is over 64 MiB, far above any block of the next decades; this bound sits well below that
/// and well above anything an honest range needs. Exceeding it is the peer's fault.
pub const MAX_HEADER_ROUNDS: u32 = 128;

/// DW-969: how many headers one call of the engine's header gate judges before the sync credits them (node-local policy, NOT consensus).
/// Sized against the SLOWEST measured RandomX verify, not the typical one. Story 16.29 (D-823) pinned it cold on this server
/// (`bench/randomx_verify/results/`): 284 ms a hash without JIT (worst p99 of three runs; Story 12.27's unpinned 121 ms was about half of it) and 13 ms with JIT, a VM
/// build of 0.55 s without. At 128 a no-JIT node needed 128 x 0.284 s = 36 s for its first credit, at 64 still 17 s, both over D-216's 15 s (the very stall
/// DW-969 fixed) and over the half of it the relations of `agc_node/src/time_budgets.rs` allow. At 8 the first credit comes after about 6.4 s on the
/// THIN link of D-822 (8 hashes, the VM build, the 1,440-header fetch and the round trips) and the longest single gate call is about 2.7 s, inside both
/// `ZERO_WORK_LIMIT / 2` and `TIP_TIMEOUT / 2`. The cumulative re-chaining of earlier prefixes is integers only (their RandomX is a cache hit), so a
/// smaller chunk costs more calls, not more hashes. The tests `time_budget_s1_*` and `time_budget_s2_*` fail when this or any number they read moves
/// the wrong way.
pub const HEADER_GATE_CHUNK: u64 = 8;

/// **Story 20.4 (D-834, E8): the most headers asked for, and so held, before their proof of work is checked.** A round's headers are asked
/// for in batches of this many, and each batch passes the header gate before the next is asked for (it was the whole round, up to
/// `MAX_BRANCH_LEN` messages). A whole number of gate chunks, so the gate's prefixes are what they were.
pub const HEADER_ASK_BATCH: u64 = 8 * HEADER_GATE_CHUNK;

/// **Story 20.4: the bytes a peer may make this node buffer in headers before any proof of work:** [`HEADER_ASK_BATCH`] messages, each held to
/// the largest an honest header encodes to (`header_stream_bound`).
pub const MAX_UNVERIFIED_HEADER_BYTES: u128 = HEADER_ASK_BATCH as u128 * MAX_HONEST_HEADER_BYTES;

const _: () = assert!(HEADER_ASK_BATCH % HEADER_GATE_CHUNK == 0);
const _: () = assert!(MAX_UNVERIFIED_HEADER_BYTES < MAX_BRANCH_BYTES / 128);

/// **Story 20.4 (D-834, E8): the most work the peer of one sync has claimed**, readable after the sync ended however it ended (an error, or
/// the sync dropped at its ceiling), so every exit can be held to it ([`AgcSynchronizer::claim_unmet`]).
#[derive(Debug, Default)]
pub struct OwedClaim(Mutex<Option<u128>>);

impl OwedClaim {
    /// Owed from the start: the work of the claim that opened the sync.
    pub fn pinned(claim: Option<AgcTipClaim>) -> Self {
        Self(Mutex::new(claim.and_then(|c| c.work)))
    }

    pub fn get(&self) -> Option<u128> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A later claim may raise what is owed and never lowers it.
    fn raise(&self, work: u128) {
        let mut owed = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *owed = Some(owed.map_or(work, |o| o.max(work)));
    }
}

/// The most rounds one `sync_with` runs (I-10). A round takes up to `MAX_BRANCH_LEN` blocks, so this is some 2.9 million blocks.
pub const MAX_SYNC_ROUNDS: u32 = 4096;

impl AgcSynchronizer {
    pub fn new(driver: Arc<dyn ChainModelDriver>) -> Self {
        let credit = driver.extension_credit().unwrap_or_default();
        Self {
            driver,
            neighbours: None,
            credit,
            looked: Mutex::default(),
            state: Mutex::new(AgcSyncState::Idle),
            max_rounds: MAX_SYNC_ROUNDS,
            max_bytes: MAX_BRANCH_BYTES,
            max_branch_len: MAX_BRANCH_LEN,
            max_header_rounds: MAX_HEADER_ROUNDS,
        }
    }

    /// A shorter branch per round than the engine's `MAX_BRANCH_LEN` (tests: a 720-block fork is too slow to build per run). Never
    /// longer: the engine refuses a longer branch with `BranchTooLong`, so a larger value is clamped to it.
    pub fn with_max_branch_len(mut self, len: u64) -> Self {
        self.max_branch_len = len.clamp(1, MAX_BRANCH_LEN);
        self
    }

    /// A tighter cap on the bytes of one HELD branch (tests). Never higher than the engine's `MAX_BRANCH_BYTES`: a larger value is
    /// clamped to it, so a branch over this node's own limit is always refused HERE, as `OverOurCap` (DW-248), and never reaches
    /// the engine's identical total bound, whose refusal the synchronizer cannot tell from a verdict on the peer.
    pub fn with_max_bytes(mut self, bytes: u128) -> Self {
        self.max_bytes = held_branch_cap(bytes);
        self
    }

    /// A lower cap on the requests one round makes for its headers (tests). Never above [`MAX_HEADER_ROUNDS`].
    pub fn with_max_header_rounds(mut self, rounds: u32) -> Self {
        self.max_header_rounds = rounds.clamp(1, MAX_HEADER_ROUNDS);
        self
    }

    /// A lower round cap (tests, or an operator who wants shorter syncs).
    pub fn with_max_rounds(mut self, rounds: u32) -> Self {
        self.max_rounds = rounds;
        self
    }

    /// Compare a long catch-up with what these peers hold (`look_around.rs`).
    pub fn with_neighbours(mut self, neighbours: Arc<dyn Neighbours>) -> Self {
        self.credit.arm();
        self.neighbours = Some(neighbours);
        self
    }

    pub fn state(&self) -> AgcSyncState {
        *self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn set(&self, s: AgcSyncState) {
        *self.state.lock().unwrap_or_else(|e| e.into_inner()) = s;
    }

    /// Run one blocking driver call off the async executor (DW-235): an async worker is never parked behind a long apply.
    pub(super) async fn drive<T: Send + 'static>(
        &self,
        f: impl FnOnce(&dyn ChainModelDriver) -> Result<T, DriverError> + Send + 'static,
    ) -> Result<T, AgcSyncError> {
        let driver = self.driver.clone();
        task::spawn_blocking(move || f(driver.as_ref()))
            .await
            .map_err(|e| AgcSyncError::Task(e.to_string()))?
            .map_err(AgcSyncError::Driver)
    }

    /// Sync this node's chain to `peer`'s, as far as `peer`'s chain is stronger. See the module comment for the order. The claim that
    /// pins the sync is the one the peer makes on this call's first round; a caller that polled the peer first passes THAT claim to
    /// [`sync_with_claim`](Self::sync_with_claim).
    pub async fn sync_with(&self, peer: &dyn AgcSyncPeer) -> Result<AgcSyncOutcome, AgcSyncError> {
        self.sync_with_claim(peer, None).await
    }

    /// **Story 12.14 (DW-570): sync to `peer`, judged against `pinned`, the claim that started the sync** (the poll's). The work it names
    /// is owed for the whole sync: `owed = max(pinned, every later claim)`. A peer that stops claiming, flips its tip hash, or answers
    /// nothing is judged against `owed`, so a claim that cost nothing to make has a consequence that cannot be escaped.
    pub async fn sync_with_claim(&self, peer: &dyn AgcSyncPeer, pinned: Option<AgcTipClaim>) -> Result<AgcSyncOutcome, AgcSyncError> {
        self.sync_with_progress(peer, pinned, Arc::new(AtomicU64::new(0))).await
    }

    /// **Story 12.15 (DW-568, DW-571): [`sync_with_claim`](Self::sync_with_claim) that counts VERIFIED WORK into `progress`.** The counter
    /// goes up by the number of headers of a batch that passed the proof-of-work gate, and by one for each block body matched to its
    /// served header. It is the poll's evidence that a peer is doing real work (the sync gate is kept by it), and never movement of our
    /// tip, which a branch sync moves only at its very end. `0` means nothing was verified yet and nothing of ours was touched.
    pub async fn sync_with_progress(
        &self,
        peer: &dyn AgcSyncPeer,
        pinned: Option<AgcTipClaim>,
        progress: Arc<AtomicU64>,
    ) -> Result<AgcSyncOutcome, AgcSyncError> {
        self.sync_owing(peer, pinned, progress, &OwedClaim::pinned(pinned), &AtomicU64::new(0), &SyncLanes::new()).await
    }

    /// **Story 20.4:** [`sync_with_progress`](Self::sync_with_progress) for a caller that judges the claim itself after the sync ends:
    /// `owed` (made with [`OwedClaim::pinned`] from the same claim) holds the most the peer has claimed, even if the sync is dropped.
    /// **Story 20.5:** `applied_blocks` goes up by every block of this peer's that this node APPLIED (an extension's block as it is applied,
    /// a reorg's whole branch once it switched; never a branch refused and restored), and is readable however the sync ended. ⚠️ It counts
    /// an apply or reorg whose result this future received: one still running on the blocking pool when the sync is dropped (a ceiling,
    /// a cut) may yet commit and is not counted, so standing is withheld, never given early. It is the
    /// evidence the node's proven ledger takes: headers and piece credit never reach it.
    pub async fn sync_owing(
        &self,
        peer: &dyn AgcSyncPeer,
        pinned: Option<AgcTipClaim>,
        progress: Arc<AtomicU64>,
        owed: &OwedClaim,
        applied_blocks: &AtomicU64,
        lanes: &SyncLanes,
    ) -> Result<AgcSyncOutcome, AgcSyncError> {
        if let Some(work) = pinned.and_then(|c| c.work) {
            owed.raise(work);
        }
        let result = self.sync_inner(peer, owed, &progress, applied_blocks, lanes).await;
        self.set(AgcSyncState::Idle);
        result
    }

    /// **Story 20.4: the claim check, for an exit that is not already a verdict.** Is this node's work below `owed`? It bans nobody and
    /// changes nothing: what an unmet claim costs is the caller's to say. `false` when nothing is owed or the work cannot be read.
    pub async fn claim_unmet(&self, owed: Option<u128>) -> bool {
        self.unmet(owed).await.is_some()
    }

    /// **Story 12.14:** `ClaimNotMet` when this node's work is below `owed` (the peer claimed what its chain did not deliver), else `None`.
    /// A driver that keeps no work, or one that cannot say, judges nothing.
    async fn unmet(&self, owed: Option<u128>) -> Option<AgcSyncError> {
        let owed = owed?;
        match self.drive(|d| d.tip_claim()).await {
            Ok(Some((_, Some(ours)))) if ours < owed => Some(AgcSyncError::ClaimNotMet { claimed: owed, delivered: ours }),
            _ => None,
        }
    }

    /// **Story 12.14:** a peer-attributable exit (`fault`) is `ClaimNotMet` when this node's work is below `owed`, else `fault` as it was.
    async fn fault_or_unmet(&self, owed: Option<u128>, fault: AgcSyncError) -> AgcSyncError {
        self.unmet(owed).await.unwrap_or(fault)
    }

    async fn sync_inner(
        &self,
        peer: &dyn AgcSyncPeer,
        owed: &OwedClaim,
        progress: &AtomicU64,
        applied_blocks: &AtomicU64,
        lanes: &SyncLanes,
    ) -> Result<AgcSyncOutcome, AgcSyncError> {
        let mut applied: u64 = 0;
        let mut reorg_fork: Option<u64> = None;
        let mut not_heavier = false;
        let mut truncated = false;
        let mut cannot_follow = false;
        let mut outweighed = false;
        let mut rounds: u32 = 0;
        'round: loop {
            // I-10: the number of rounds is this node's number, not the peer's. A peer that keeps extending, or keeps lying about its
            // tip, ends the sync here; the caller may start another.
            rounds += 1;
            if rounds > self.max_rounds {
                // Story 12.14: a peer whose chain never settles while it owes work this node does not hold is the peer's, not the network's.
                let cap = AgcSyncError::Transport(format!("gave up after {} rounds; the peer's chain did not settle", self.max_rounds));
                return Err(self.fault_or_unmet(owed.get(), cap).await);
            }
            self.set(AgcSyncState::FindingSplit);
            lanes.begin_round(progress);
            let answer = match peer.tip_claim().await {
                Ok(claim) => claim,
                // DW-2362: a long reorg leaves the peer unasked for minutes, and it closes the idle session. What this sync already applied is
                // done, and is reported as done, when the peer owes nothing: a peer that hangs up while it owes work is still an error.
                Err(AgcSyncError::Transport(why)) if applied > 0 && self.unmet(owed.get()).await.is_none() => {
                    log::debug!(target: "agc::sync", "the peer could not be asked again after {applied} applied block(s) ({why}); the sync ends here");
                    break;
                },
                Err(e) => return Err(e),
            };
            let Some(AgcTipClaim { height: peer_height, hash: peer_hash, work: claimed, pruned_below, .. }) = answer else {
                // Story 12.14: a missing claim is judged against what the peer already owes.
                if let Some(e) = self.unmet(owed.get()).await {
                    return Err(e);
                }
                break;
            };
            // Story 12.14: the claim is pinned. A later claim may raise what is owed and never lowers it, and a round whose claim
            // carries no work is judged against the pin (`work: None` after the poll's claim is not an escape).
            if let Some(w) = claimed {
                owed.raise(w);
            }
            let claimed = owed.get();
            let local = self.drive(|d| d.tip()).await?.ok_or(AgcSyncError::NoGenesis)?;
            if peer_hash == local.hash || peer_height == 0 {
                if peer_height != 0 {
                    if let Some(e) = self.unmet(claimed).await {
                        return Err(e);
                    }
                }
                break;
            }
            let points = self.chain_points(local.height).await?;
            let Some(sampled) = peer.find_split(points.clone()).await? else {
                // Story 28.9: the points end at the genesis, so a peer of this chain holds at least that one.
                super::note_other_genesis();
                return Err(self.fault_or_unmet(claimed, AgcSyncError::NoCommonAncestor).await);
            };
            let at = points
                .iter()
                .position(|(h, _)| *h == sampled)
                .ok_or_else(|| AgcSyncError::PeerFault(format!("a fork point ({sampled}) that is not one of the points sent")))?;
            let fork = match at.checked_sub(1) {
                // The point above the one it holds is one the peer does not hold: the chains part somewhere in between.
                Some(above) => self.narrow_split(peer, sampled, points[above].0).await?,
                None => sampled,
            };
            if fork > peer_height {
                // An honest peer that reorganised onto a shorter chain since it told us its tip answers from its new chain.
                if peer_moved(peer, peer_hash, claimed).await? {
                    continue 'round;
                }
                let fault = AgcSyncError::PeerFault(format!("a fork point ({fork}) above the peer's own claimed tip ({peer_height})"));
                return Err(self.fault_or_unmet(claimed, fault).await);
            }
            if fork == peer_height {
                // Our chain contains the peer's whole chain: the peer is behind us. (A peer behind us that claimed more work than we
                // hold lied: Story 12.14.)
                if let Some(e) = self.unmet(claimed).await {
                    return Err(e);
                }
                break;
            }
            let want = (peer_height - fork).min(self.max_branch_len);
            let is_prefix = peer_height - fork > self.max_branch_len;
            // Story 20.11 (E7): the sync's ceiling is sized for the blocks above the fork actually found and backed by verified headers (at most one batch beyond them), never for the height the peer claimed.
            lanes.declare_upto(want.min(HEADER_ASK_BATCH));
            // Story 6.4 (D-224): a peer that prunes holds no whole block below its floor, and this sync needs the blocks from `fork + 1`.
            // Nobody is at fault: it is filed as `Transport` (no score, no ban) and the next poll asks someone else. Said BEFORE a header is
            // asked for, so the peer's headers are not counted as progress for work it cannot finish.
            // Story 13.12 (DW-636): a floor ABOVE the peer's own tip is not believed (no honest node's floor passes its tip); it is
            // ignored here, and the sync goes on to ask for what it needs.
            if let Some(floor) = pruned_below.filter(|f| *f <= peer_height && fork + 1 < *f) {
                return Err(AgcSyncError::PrunedBelow(floor));
            }

            // ---- headers, then the engine's header-first gate ----
            self.set(AgcSyncState::SyncingHeaders { fork_height: fork, count: want });
            // Story 12.3: the server meters what it reads for headers and may stop short of what was asked, so the rest is asked for from
            // where it stopped; an answer with nothing in it ends the asking and is judged below as before.
            // Story 20.4: the headers are asked for in batches of `HEADER_ASK_BATCH`, and a batch is gated before the next is asked for, so
            // what a peer makes this node hold before any proof of work is one batch (`MAX_UNVERIFIED_HEADER_BYTES`).
            let mut headers: Vec<Vec<u8>> = Vec::with_capacity(want as usize);
            let mut keys: Vec<FixedHash> = Vec::with_capacity(want as usize);
            // The gate refuses a branch that begins with this node's own block, and every later header is chained to the first. What is left
            // is that block with another proof of work around it: it is no new header either. (A driver that cannot read the block says nothing.)
            let own_next = if fork < local.height {
                self.drive(move |d| d.header_bytes_at(fork + 1)).await.ok().flatten().and_then(|(bytes, _)| mining_hash_of(&bytes))
            } else {
                None
            };
            let mut header_rounds: u32 = 0;
            // One request a batch is the node's own plan; `max_header_rounds` bounds the requests beyond that (and the first).
            let round_cap = self
                .max_header_rounds
                .saturating_add(u32::try_from(want.div_ceil(HEADER_ASK_BATCH).saturating_sub(1)).unwrap_or(u32::MAX));
            let origin = peer.origin();
            let mut credited: u64 = 0;
            let mut end: u64 = 0;
            // The headers showed a switch deeper than this node will ever take.
            let mut too_deep = false;
            while (headers.len() as u64) < want {
                let target = (headers.len() as u64 + HEADER_ASK_BATCH).min(want);
                let mut messages = Vec::with_capacity((target as usize).saturating_sub(headers.len()));
                while ((headers.len() + messages.len()) as u64) < target {
                    // I-10: the asking is bounded by a number this node chose. A peer that serves one header a call (honest servers stop
                    // short only at the read budget) is not left to hold the sync for `want` round trips.
                    header_rounds += 1;
                    if header_rounds > round_cap {
                        return Err(AgcSyncError::PeerFault(format!(
                            "{} headers asked for, {} served after {} requests",
                            want,
                            headers.len() + messages.len(),
                            round_cap
                        )));
                    }
                    let have = (headers.len() + messages.len()) as u64;
                    let remaining = target - have;
                    let more = peer.headers_credited(fork + 1 + have, remaining, lanes).await?;
                    if more.is_empty() {
                        break;
                    }
                    if more.len() as u64 > remaining {
                        // Story 18.8 (DW-598): a peer that owes work does not escape `ClaimNotMet` by padding a batch.
                        let fault = AgcSyncError::PeerFault("more headers than were asked for".into());
                        return Err(self.fault_or_unmet(claimed, fault).await);
                    }
                    messages.extend(more);
                }
                let served = (headers.len() + messages.len()) as u64;
                if served != target {
                    if peer_moved(peer, peer_hash, claimed).await? {
                        continue 'round;
                    }
                    let fault = AgcSyncError::PeerFault(format!("asked for {want} headers from {}, got {served}", fork + 1));
                    return Err(self.fault_or_unmet(claimed, fault).await);
                }
                for m in messages {
                    let header = header_of(m)?;
                    keys.push(header.mining_hash());
                    headers.push(canonical_bytes(&header)?);
                }
                // DW-969: the gate is run over CUMULATIVE PREFIXES of `HEADER_GATE_CHUNK` headers, and each chunk that passes is credited
                // as verified work at once, so a 1,440-header first round earns its first credit inside D-216's 15 s instead of after the
                // whole batch. A prefix (not an independent chunk) because the engine judges a header against its branch ancestors; the
                // engine's verified-headers cache makes each header pay RandomX once. The last prefix is the whole round, so the outcome of
                // the whole is what the single call returned before, and the whole branch still reaches fork choice in one round.
                while end < headers.len() as u64 {
                    end = (end + HEADER_GATE_CHUNK).min(headers.len() as u64);
                    let gated = headers[..end as usize].to_vec();
                    match self.drive({
                        let origin = origin.clone();
                        move |d| d.check_headers_bytes_from(fork, gated, origin)
                    })
                    .await
                    {
                        // Story 12.15: a prefix that passed the proof-of-work gate is verified work; only the newly verified headers are
                        // credited, and a header this sync credited in an earlier round is not new.
                        Ok(()) => {
                            // Story 20.13: the headers that arrived and now passed the gate are verified work (counted here, once); they stop being "arrived".
                            // Credit first, then settle: a reader of both counters may see a header twice for an instant (lenient), never zero times.
                            let own = credited == 0 && own_next.is_some() && own_next.as_ref() == keys.first();
                            let new = lanes.credit_headers(&keys[credited as usize + usize::from(own)..end as usize]);
                            progress.fetch_add(new, std::sync::atomic::Ordering::SeqCst);
                            lanes.settle_arrived(end - credited);
                            credited = end;
                            lanes.declare_upto((end + HEADER_ASK_BATCH).min(want));
                            // The verdict on the whole branch is that of the longest prefix judged.
                            too_deep = false;
                        },
                        // Story 12.14 (DW-572): a header without its proof of work is never pardoned, as "the peer moved" or as anything else:
                        // one RandomX check costs one identity, and the sync ends here.
                        Err(AgcSyncError::Driver(e)) if AgcStateError::is_bad_proof_of_work_in(&e) => {
                            return Err(AgcSyncError::BadProofOfWork(e.to_string()));
                        },
                        Err(e) if self.tip_moved(&local).await? => {
                            let _ = e;
                            continue 'round;
                        },
                        // Authenticated headers on a split this node cannot follow: not the peer's fault, and no body will be asked for.
                        // DW-969: this depends on depth, not length, so it does not end the loop: the later prefixes are still proved,
                        // and the whole of what was asked for is what the stuck report weighs.
                        Err(AgcSyncError::Driver(e)) if is_cannot_follow(&e) && fork < local.height => {
                            // Nothing more is declared: the ceiling stays that of one batch, whatever the peer sends, because
                            // none of this can be applied. A node too slow to prove the whole branch in that time is cut, and
                            // finishes at a later ask: the headers it proved are remembered and are not hashed again.
                            too_deep = true;
                            lanes.note_too_deep();
                        },
                        // Story 12.2: a RandomX seed this chain has never seen, not admitted NOW: retry later, never a fault.
                        Err(AgcSyncError::Driver(e)) if AgcStateError::is_seed_not_admitted_in(&e) => return Err(AgcSyncError::TryLater(e.to_string())),
                        // The server reads each header separately, so a peer that reorganised mid-stream can serve headers from two
                        // chains, which do not chain: its own reorg, not a lie.
                        Err(AgcSyncError::Driver(DriverError::Model(_))) if peer_moved(peer, peer_hash, claimed).await? => continue 'round,
                        Err(e) => return Err(peer_fault_if_refusal(e)),
                    }
                }
            }

            // Story 20.13: a header that arrived and was never credited (a prefix the engine could not follow) is not progress.
            lanes.clear_arrived();

            // ---- a split deeper than this node will take ends here ----
            if too_deep {
                // A report only, so a failure to make it is said and changes nothing: the refusal stands either way.
                let origin = origin.clone();
                if let Err(e) = self.drive(move |d| d.report_unfollowable(fork, headers, is_prefix, origin)).await {
                    log::warn!(target: "agc::sync", "a branch this node cannot follow could not be weighed for the stuck report: {e}");
                }
                cannot_follow = true;
                break;
            }

            // ---- bodies, only now ----
            lanes.declare_upto(want);
            lanes.begin_bodies(progress);
            let mut last = fork + want;
            if fork == local.height {
                // An extension: each block is applied as it arrives, so nothing is held, and no total-bytes bound applies (each block
                // is held to the engine's own byte cap; `MAX_BRANCH_BYTES` bounds a HELD branch, which an extension never is).
                let mut expected = local;
                let mut next = fork + 1;
                while next <= last {
                    self.set(AgcSyncState::SyncingBlocks { next, last });
                    if let Some(neighbours) = self.neighbours.as_ref().filter(|_| self.credit.is_spent()) {
                        // Too much was taken since the other peers were last asked: a false chain is cheap, and out of it there is no way back.
                        let ahead = Ahead { fork, own_top: next - 1, headers: &headers, peer, end: peer_height };
                        let to = last.min(next - 1 + EXTENSION_CREDIT);
                        match self.stop_and_look(neighbours.as_ref(), &ahead, to, to + 1 - next, lanes).await {
                            Look::Heard | Look::Unheard => {},
                            Look::Broken(e) => return Err(e),
                            Look::Outweighed(parts_at) => {
                                outweighed = true;
                                if parts_at < next {
                                    break 'round;
                                }
                                // Both chains hold the blocks up to there.
                                last = last.min(parts_at);
                            },
                        }
                        self.credit.restore();
                    }
                    let allowed = if self.neighbours.is_some() { self.credit.left().max(1) } else { u64::MAX };
                    let n = (last - next + 1).min(MAX_AGC_SYNC_BLOCKS).min(allowed);
                    // Story 16.25: the block right after our tip has a cap of this chain's own; one deeper is judged in the apply.
                    // Story 17.18: a bound on the block's WHOLE declared length, so the header's allowance is on top of the fee-weight cap.
                    let start_block_cap = self.drive(|d| d.max_whole_block_bytes()).await.ok();
                    let ask = BlockAsk { start: next, count: n, fork, headers: &headers, progress, start_block_cap, lanes: Some(lanes) };
                    let before = progress.load(std::sync::atomic::Ordering::SeqCst);
                    let batch = peer.blocks_authenticated(&ask).await?;
                    let mut pieces = progress.load(std::sync::atomic::Ordering::SeqCst).saturating_sub(before);
                    if batch.is_empty() {
                        if peer_moved(peer, peer_hash, claimed).await? {
                            continue 'round;
                        }
                        let fault = AgcSyncError::PeerFault(format!("no block {next} though its header was served"));
                        return Err(self.fault_or_unmet(claimed, fault).await);
                    }
                    if batch.len() as u64 > n {
                        // Story 18.8 (DW-598): as the headers above, an oversize batch from a peer that owes work is `ClaimNotMet` first.
                        let fault = AgcSyncError::PeerFault(format!("asked for {n} blocks from {next}, got {}", batch.len()));
                        return Err(self.fault_or_unmet(claimed, fault).await);
                    }
                    for msg in batch {
                        let bytes = match take_block(msg, &headers, fork, next) {
                            Ok(bytes) => bytes,
                            Err(_) if peer_moved(peer, peer_hash, claimed).await? => continue 'round,
                            Err(e) => return Err(e),
                        };
                        progress.fetch_add(1, std::sync::atomic::Ordering::SeqCst); // Story 12.15: a body matched to its header
                        let key = keys[(next - fork - 1) as usize];
                        lanes.credit_body(&key, std::mem::take(&mut pieces));
                        not_preempted(progress)?;
                        lanes.own_work_begins();
                        let taken = self.drive(move |d| d.apply_block_bytes(bytes)).await;
                        lanes.own_work_ends();
                        match taken {
                            Ok(b) => {
                                expected = DrivenTip { height: b.height, hash: b.hash };
                                applied += 1;
                                applied_blocks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                                self.credit.spend(1);
                                lanes.note_taken(&[key]);
                                next += 1;
                            },
                            // Refused because OUR tip moved under us (another path applied a block): not the peer's fault.
                            Err(_) if self.tip_moved(&expected).await? => continue 'round,
                            Err(e) => return Err(peer_fault_if_refusal(e)),
                        }
                    }
                }
                if outweighed {
                    break;
                }
                // Story 12.3: the whole peer chain is now ours; its work is the work it claimed, or the claim was a lie.
                if !is_prefix {
                    if let (Some(claimed), Some(delivered)) = (claimed, self.work_at_opt(last).await) {
                        if delivered < claimed && !peer_moved(peer, peer_hash, Some(claimed)).await? {
                            return Err(AgcSyncError::ClaimNotMet { claimed, delivered });
                        }
                    }
                }
            } else {
                // A branch off our chain: held (bounded) until fork choice says it is stronger.
                if let Some(neighbours) = self.neighbours.as_ref().filter(|_| want > self.credit.left()) {
                    // A switch takes the whole branch in one step, so it is compared as a long extension is.
                    let ahead = Ahead { fork, own_top: fork, headers: &headers, peer, end: peer_height };
                    match self.stop_and_look(neighbours.as_ref(), &ahead, last, want, lanes).await {
                        Look::Heard | Look::Unheard => {},
                        Look::Broken(e) => return Err(e),
                        Look::Outweighed(_) => {
                            outweighed = true;
                            break;
                        },
                    }
                    self.credit.restore();
                }
                let mut round_bytes: u128 = 0;
                let mut branch: Vec<Vec<u8>> = Vec::with_capacity(want as usize);
                let mut next = fork + 1;
                while next <= last {
                    self.set(AgcSyncState::SyncingBlocks { next, last });
                    let n = (last - next + 1).min(MAX_AGC_SYNC_BLOCKS);
                    let ask = BlockAsk { start: next, count: n, fork, headers: &headers, progress, start_block_cap: None, lanes: Some(lanes) };
                    let before = progress.load(std::sync::atomic::Ordering::SeqCst);
                    let batch = peer.blocks_authenticated(&ask).await?;
                    let mut pieces = progress.load(std::sync::atomic::Ordering::SeqCst).saturating_sub(before);
                    if batch.is_empty() {
                        if peer_moved(peer, peer_hash, claimed).await? {
                            continue 'round;
                        }
                        let fault = AgcSyncError::PeerFault(format!("no block {next} though its header was served"));
                        return Err(self.fault_or_unmet(claimed, fault).await);
                    }
                    if batch.len() as u64 > n {
                        // Story 18.8 (DW-598): as the headers above, an oversize batch from a peer that owes work is `ClaimNotMet` first.
                        let fault = AgcSyncError::PeerFault(format!("asked for {n} blocks from {next}, got {}", batch.len()));
                        return Err(self.fault_or_unmet(claimed, fault).await);
                    }
                    for msg in batch {
                        let bytes = match take_block(msg, &headers, fork, next) {
                            Ok(bytes) => bytes,
                            Err(_) if peer_moved(peer, peer_hash, claimed).await? => continue 'round,
                            Err(e) => return Err(e),
                        };
                        // Story 12.15: a body matched to its header. One that came in an earlier round keeps the peer's pace and is not new.
                        progress.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                        lanes.credit_body(&keys[(next - fork - 1) as usize], std::mem::take(&mut pieces));
                        round_bytes = round_bytes.saturating_add(bytes.len() as u128);
                        if round_bytes > self.max_bytes {
                            return Err(AgcSyncError::OverOurCap(format!("a branch larger than the {} bytes this node will hold", self.max_bytes)));
                        }
                        branch.push(bytes);
                        next += 1;
                    }
                }
                // ⚠️ Peak memory is about twice the held branch (this copy for fork choice, the original for the reorg): two times
                // `max_bytes` at most, plus our own replaced branch.
                lanes.own_work_begins();
                let held = branch.clone();
                not_preempted(progress)?;
                match self.drive(move |d| d.choose_fork_bytes(fork, held)).await {
                    Ok(choice) => {
                        // Story 12.3: before anything is rewound, the branch's work above the fork plus ours at the fork must reach
                        // the work its peer claimed for the whole chain.
                        if !is_prefix {
                            if let (Some(claimed), Some(at_fork)) = (claimed, self.work_at_opt(fork).await) {
                                let delivered = at_fork.saturating_add(choice.replacing_work);
                                if delivered < claimed && !peer_moved(peer, peer_hash, Some(claimed)).await? {
                                    return Err(AgcSyncError::ClaimNotMet { claimed, delivered });
                                }
                            }
                        }
                    },
                    Err(AgcSyncError::Driver(e)) if is_not_heavier(&e) => {
                        // Story 12.3: a peer whose tip promised more work than its headers carry did not "merely have no heavier chain".
                        if !is_prefix {
                            if let (Some(claimed), Some(replacing), Some(at_fork)) =
                                (claimed, not_heavier_replacing(&e), self.work_at_opt(fork).await)
                            {
                                let delivered = at_fork.saturating_add(replacing);
                                if delivered < claimed && !peer_moved(peer, peer_hash, Some(claimed)).await? {
                                    return Err(AgcSyncError::ClaimNotMet { claimed, delivered });
                                }
                            }
                        }
                        // Only a verdict on the WHOLE peer branch is "not heavier". If the peer's branch is longer than one
                        // branch's worth, only a prefix was judged: undecided, reported as `branch_truncated`, nothing taken.
                        if is_prefix {
                            truncated = true;
                        } else {
                            not_heavier = true;
                        }
                        break;
                    },
                    Err(_) if self.tip_moved(&local).await? => continue 'round,
                    Err(AgcSyncError::Driver(e)) if is_cannot_follow(&e) => {
                        cannot_follow = true;
                        break;
                    },
                    Err(e) => return Err(peer_fault_if_refusal(e)),
                }
                let old = self.own_blocks(fork + 1, local.height).await?;
                let new_len = branch.len() as u64;
                not_preempted(progress)?;
                match self.drive(move |d| d.reorg_or_restore_bytes(fork, branch, old)).await {
                    Ok(DrivenReorg::Switched(_)) => {
                        applied += new_len;
                        applied_blocks.fetch_add(new_len, std::sync::atomic::Ordering::SeqCst);
                        self.credit.spend(new_len);
                        lanes.note_taken(&keys);
                        reorg_fork = Some(fork);
                    },
                    // This node's own failure during the reorg (a verifier outage, a store fault) is ours, never the peer's.
                    Ok(DrivenReorg::Refused { cause: cause @ DriverError::ModelFault(_), .. }) => {
                        return Err(AgcSyncError::Driver(cause));
                    },
                    Ok(DrivenReorg::Refused { cause, restored }) => return Err(reorg_refused(cause, restored)),
                    Err(_) if self.tip_moved(&local).await? => continue 'round,
                    Err(AgcSyncError::Driver(e)) if AgcStateError::is_seed_not_admitted_in(&e) => return Err(AgcSyncError::TryLater(e.to_string())),
                    Err(e) => return Err(e),
                }
            }
        }
        let tip = self.drive(|d| d.tip()).await?.ok_or(AgcSyncError::NoGenesis)?;
        Ok(AgcSyncOutcome {
            blocks_applied: applied,
            reorg_fork_height: reorg_fork,
            peer_not_heavier: not_heavier,
            branch_truncated: truncated,
            cannot_follow,
            outweighed,
            tip,
        })
    }

    /// Story 12.3: our accumulated work at `height`, or `None` when the driver does not keep it (then no claim is checked).
    pub(super) async fn work_at_opt(&self, height: u64) -> Option<u128> {
        match self.drive(move |d| d.work_at(height)).await {
            Ok(work) => work,
            // A driver that cannot say is this node's problem, never the peer's: the claim goes unchecked, and it is said.
            Err(e) => {
                log::warn!(target: "agc::sync", "the work at height {height} could not be read ({e}); a peer's claim is not checked this round");
                None
            },
        }
    }

    /// Has this node's tip changed from `expected`? (Asked after a refusal, to tell our own chain moving from the peer lying.)
    async fn tip_moved(&self, expected: &DrivenTip) -> Result<bool, AgcSyncError> {
        let now = self.drive(|d| d.tip()).await?.ok_or(AgcSyncError::NoGenesis)?;
        Ok(now != *expected)
    }

    /// **Where the chains part, exactly** (see the module comment): `held` is a height whose block the peer holds, `not_held` a
    /// higher one whose block it does not. Bisects with one-point asks until they are adjacent and returns the last height both
    /// chains share. Each ask is one small message and there are about log2(`not_held - held`) of them. If our own chain changes
    /// under the asks the answer can be wrong, and the header gate then refuses a branch that does not chain, where the round
    /// restarts because our tip moved.
    async fn narrow_split(&self, peer: &dyn AgcSyncPeer, mut held: u64, mut not_held: u64) -> Result<u64, AgcSyncError> {
        while not_held.saturating_sub(held) > 1 {
            let mid = held + (not_held - held) / 2;
            let Some(hash) = self.drive(move |d| d.hash_at(mid)).await? else {
                // Our chain no longer reaches `mid`: no block there can be common.
                not_held = mid;
                continue;
            };
            match peer.find_split(vec![(mid, hash)]).await? {
                Some(h) if h == mid => held = mid,
                None => not_held = mid,
                Some(other) => {
                    return Err(AgcSyncError::PeerFault(format!("asked about height {mid}, answered height {other}")));
                },
            }
        }
        Ok(held)
    }

    /// Our hashes from the tip downward at tip, tip-1, tip-2, tip-4, ..., and always genesis.
    async fn chain_points(&self, tip: u64) -> Result<Vec<(u64, FixedHash)>, AgcSyncError> {
        let mut heights = vec![tip];
        let mut step: u64 = 1;
        while let Some(h) = tip.checked_sub(step) {
            heights.push(h);
            step = step.saturating_mul(2);
        }
        if *heights.last().unwrap_or(&0) != 0 {
            heights.push(0);
        }
        heights.dedup();
        self.drive(move |d| {
            let mut points = Vec::with_capacity(heights.len());
            for h in heights {
                if let Some(hash) = d.hash_at(h)? {
                    points.push((h, hash));
                }
            }
            Ok(points)
        })
        .await
    }

    /// Our own blocks `from..=to`, the branch a reorg would replace and may have to put back.
    async fn own_blocks(&self, from: u64, to: u64) -> Result<Vec<Vec<u8>>, AgcSyncError> {
        let blocks = self
            .drive(move |d| {
                let mut out = Vec::new();
                for h in from..=to {
                    match d.block_bytes_at(h)? {
                        Some(b) => out.push(Ok(b)),
                        None => {
                            out.push(Err(h));
                            break;
                        },
                    }
                }
                Ok(out)
            })
            .await?;
        blocks.into_iter().map(|r| r.map_err(AgcSyncError::MissingOwnBlock)).collect()
    }
}

/// **Story 12.14 (DW-570): may the PEER's change of tip be read as an honest reorganisation or extension?** Asked before a short or
/// mismatched answer is called a fault, and before a claim that was not met is. Yes only if its tip changed from the one it reported
/// this round **and its new claim is at least `owed`** (the most work it has claimed since the sync began). A tip that did not change is
/// no excuse; a changed tip that claims less than is owed, or claims nothing, or is gone, is the same lie told again. The tip is read as a
/// CLAIM (one `get_agc_tip` answer: hash and work together), never as a bare hash a peer can vary at no cost. (With nothing owed, as
/// for a peer that never claimed, a changed tip is excused as before: the rounds cap ends the asking.)
async fn peer_moved(peer: &dyn AgcSyncPeer, reported: FixedHash, owed: Option<u128>) -> Result<bool, AgcSyncError> {
    Ok(match peer.tip_claim().await? {
        Some(now) if now.hash == reported => false,
        Some(now) => match owed {
            Some(owed) => now.work.is_some_and(|w| w >= owed),
            None => true,
        },
        None => owed.is_none(),
    })
}

/// A header message as the canonical bytes the engine's gate takes.
pub(super) fn header_bytes(m: proto::core::AgcBlockHeader) -> Result<Vec<u8>, AgcSyncError> {
    canonical_bytes(&header_of(m)?)
}

fn header_of(m: proto::core::AgcBlockHeader) -> Result<AgcBlockHeader, AgcSyncError> {
    AgcBlockHeader::try_from(m).map_err(|e| AgcSyncError::PeerFault(format!("a header that does not decode: {e}")))
}

fn canonical_bytes(header: &AgcBlockHeader) -> Result<Vec<u8>, AgcSyncError> {
    borsh::to_vec(header).map_err(|e| AgcSyncError::Task(e.to_string()))
}

/// The block the header with these canonical bytes builds on.
pub(super) fn parent_hash_of(header: &[u8]) -> Option<FixedHash> {
    AgcBlock::decode_header(header).ok().map(|(h, _)| h.prev_hash)
}

/// What the proof of work of the header with these canonical bytes commits to.
fn mining_hash_of(header: &[u8]) -> Option<FixedHash> {
    AgcBlock::decode_header(header).ok().map(|(h, _)| h.mining_hash())
}

/// **A block's bytes, once its header is the one already authenticated.** The header message is compared with the authenticated
/// header BEFORE the body is converted (the conversion builds every payment), so a body is only ever decoded for a header that
/// carried its proof of work.
fn take_block(msg: proto::core::AgcBlock, headers: &[Vec<u8>], fork: u64, height: u64) -> Result<Vec<u8>, AgcSyncError> {
    let expected = expected_header(headers, fork, height)?;
    let header_msg = msg.header.clone().ok_or_else(|| AgcSyncError::PeerFault("a block without a header".into()))?;
    if &header_bytes(header_msg)? != expected {
        return Err(AgcSyncError::PeerFault(format!("block {height} is not the block its header announced")));
    }
    let block = AgcBlock::try_from(msg).map_err(|e| AgcSyncError::PeerFault(format!("block {height} does not decode: {e}")))?;
    block.to_bytes().map_err(|e| AgcSyncError::PeerFault(format!("block {height} does not encode canonically: {e}")))
}

/// The three refusals that mean THIS NODE cannot follow the branch (too deep, below the retention floor, too long), as opposed to
/// the branch being bad: `AgcChainState`'s own split, read through the driver.
fn is_cannot_follow(e: &DriverError) -> bool {
    e.model_error().and_then(|m| m.downcast_ref::<AgcStateError>()).is_some_and(|s| {
        matches!(
            s,
            AgcStateError::RewindTooDeep { .. } | AgcStateError::RewindBelowRetention { .. } | AgcStateError::BranchTooLong { .. }
        )
    })
}

/// A reorg the engine refused as a VERDICT ON THE PEER'S BRANCH (a `ModelFault`, this node's own failure, is handled before this).
/// ⛔ DW-248 (Story 2.6k review): an `OverTheByteCap` that arrives HERE is never our branch-total cap. That cap is enforced by
/// `decode_new_branch` before the reorg starts and comes back as an `Err`, never as `Refused`, and the synchronizer's own bound
/// over the same bytes (`max_bytes`, clamped to `MAX_BRANCH_BYTES`) trips first anyway. The only one that reaches `Refused` is the
/// per-block CONSENSUS cap `max_block_bytes(M)` on the fee weight (with the ceiling on the whole block) as of the block's parent on the branch: the block's fault, put on the bad-block list
/// (`is_the_blocks_fault`), and so the peer's.
fn reorg_refused(cause: DriverError, restored: bool) -> AgcSyncError {
    // Story 12.2: a seed the engine would not build a VM for yet is "retry later", not a verdict on the branch.
    if AgcStateError::is_seed_not_admitted_in(&cause) {
        return AgcSyncError::TryLater(cause.to_string());
    }
    let when = if restored { "after the rewind; our old chain was restored" } else { "before anything was written" };
    AgcSyncError::PeerFault(format!("the peer's branch was refused {when}: {cause}"))
}

/// The work above the fork of the branch a `NotHeavier` refusal judged.
fn not_heavier_replacing(e: &DriverError) -> Option<u128> {
    e.model_error().and_then(|m| m.downcast_ref::<AgcStateError>()).and_then(|s| match s {
        AgcStateError::NotHeavier { replacing, .. } => Some(*replacing),
        _ => None,
    })
}

fn is_not_heavier(e: &DriverError) -> bool {
    e.model_error().and_then(|m| m.downcast_ref::<AgcStateError>()).is_some_and(|s| matches!(s, AgcStateError::NotHeavier { .. }))
}

/// A refusal BY THE MODEL of what the peer sent is the peer's fault; a failure of the model itself is ours and stays a `Driver`
/// error.
pub(super) fn peer_fault_if_refusal(e: impl Into<AgcSyncError>) -> AgcSyncError {
    match e.into() {
        // Story 12.2: a seed budget is "retry later", never the peer's fault.
        AgcSyncError::Driver(e) if AgcStateError::is_seed_not_admitted_in(&e) => AgcSyncError::TryLater(e.to_string()),
        // Story 12.14: a proof of work that fails is its own class (a ban), not an unnamed fault.
        AgcSyncError::Driver(e) if AgcStateError::is_bad_proof_of_work_in(&e) => AgcSyncError::BadProofOfWork(e.to_string()),
        AgcSyncError::Driver(DriverError::Model(m)) => AgcSyncError::PeerFault(m.to_string()),
        other => other,
    }
}

#[cfg(test)]
mod dw_248_tests {
    use super::*;

    #[test]
    fn a_stream_over_our_byte_cap_within_the_count_asked_is_our_limit_not_a_fault() {
        let e = stream_bound("blocks", 1, 10, MAX_BRANCH_BYTES + 1).unwrap_err();
        assert!(matches!(e, AgcSyncError::OverOurCap(_)), "{e:?}");
        assert!(stream_bound("blocks", 10, 10, MAX_BRANCH_BYTES).is_ok());
    }

    #[test]
    fn a_held_branch_cap_is_never_above_the_engines_so_our_limit_trips_first() {
        assert_eq!(held_branch_cap(u128::MAX), MAX_BRANCH_BYTES);
        assert_eq!(held_branch_cap(MAX_BRANCH_BYTES + 1), MAX_BRANCH_BYTES);
        assert_eq!(held_branch_cap(1), 1);
    }

    /// The review's finding: the per-block CONSENSUS cap is the only `OverTheByteCap` a refused reorg can carry, and a block over
    /// it is the peer's fault, never `OverOurCap`.
    #[test]
    fn a_reorg_refused_for_a_block_over_the_consensus_cap_is_the_peers_fault() {
        let cause = DriverError::Model(Box::new(AgcStateError::OverTheByteCap { bytes: 2, max: 1 }));
        let e = reorg_refused(cause, true);
        assert!(matches!(e, AgcSyncError::PeerFault(_)), "{e:?}");
    }

    /// Story 12.14: a refusal that is a failed proof of work comes out of `peer_fault_if_refusal` as its own (ban) class; another model
    /// refusal stays an unnamed fault.
    #[test]
    fn a_proof_of_work_refusal_is_named_by_peer_fault_if_refusal() {
        let pow = DriverError::Model(Box::new(AgcStateError::Header(crate::validation::ValidationError::BlockHeaderError(
            tari_node_components::blocks::BlockHeaderValidationError::ProofOfWorkError(
                tari_transaction_components::tari_proof_of_work::PowError::InvalidProofOfWork,
            ),
        ))));
        assert!(matches!(peer_fault_if_refusal(AgcSyncError::Driver(pow)), AgcSyncError::BadProofOfWork(_)));
        let other = DriverError::Model(Box::new(AgcStateError::Header(crate::validation::ValidationError::BlockHeaderError(
            tari_node_components::blocks::BlockHeaderValidationError::InvalidTimestampFutureTimeLimit,
        ))));
        assert!(matches!(peer_fault_if_refusal(AgcSyncError::Driver(other)), AgcSyncError::PeerFault(_)));
    }

    #[test]
    fn a_stream_with_more_items_than_it_was_asked_for_is_still_the_peers_fault() {
        let e = stream_bound("blocks", 11, 10, 1).unwrap_err();
        assert!(matches!(e, AgcSyncError::PeerFault(_)), "{e:?}");
        // and past the announcement it is the peer's fault however large the stream
        let e = stream_bound("blocks", 11, 10, MAX_BRANCH_BYTES + 1).unwrap_err();
        assert!(matches!(e, AgcSyncError::PeerFault(_)), "{e:?}");
        let e = header_stream_bound(11, 10, 1, 1).unwrap_err();
        assert!(matches!(e, AgcSyncError::PeerFault(_)), "{e:?}");
    }

    /// The review's finding (third pass): no honest peer reaches a header byte bound, so one that does is padding, the peer's fault,
    /// and never `OverOurCap`. Fails if a header stream over the cap is classed as this node's limit.
    #[test]
    fn a_header_stream_over_a_byte_bound_is_the_peers_fault_never_our_limit() {
        let e = header_stream_bound(1, MAX_BRANCH_LEN, 1, MAX_BRANCH_BYTES + 1).unwrap_err();
        assert!(matches!(e, AgcSyncError::PeerFault(_)), "{e:?}");
        let e = header_stream_bound(1, MAX_BRANCH_LEN, MAX_HONEST_HEADER_BYTES + 1, MAX_HONEST_HEADER_BYTES + 1).unwrap_err();
        assert!(matches!(e, AgcSyncError::PeerFault(_)), "{e:?}");
        assert!(header_stream_bound(MAX_BRANCH_LEN, MAX_BRANCH_LEN, MAX_HONEST_HEADER_BYTES, MAX_HONEST_HEADER_BYTES).is_ok());
    }

    /// The premise of `header_stream_bound`: the biggest header a real block can carry encodes within `MAX_HONEST_HEADER_BYTES`, a
    /// `pow_data` one byte longer cannot be a `PowData`, and a full header request of honest headers stays far below `MAX_BRANCH_BYTES`.
    #[test]
    fn an_honest_header_never_reaches_the_header_bound() {
        use tari_transaction_components::tari_proof_of_work::PowData;
        assert!(PowData::try_from(vec![0u8; u16::MAX as usize]).is_ok());
        assert!(PowData::try_from(vec![0u8; u16::MAX as usize + 1]).is_err());
        let biggest = proto::core::AgcBlockHeader {
            version: u32::MAX,
            height: u64::MAX,
            prev_hash: vec![0xff; 32],
            timestamp: u64::MAX,
            note_root: vec![0xff; 32],
            body_root: vec![0xff; 32],
            pow: Some(proto::core::ProofOfWork { pow_algo: u64::MAX, pow_data: vec![0xff; u16::MAX as usize] }),
            nonce: u64::MAX,
        };
        assert!(prost::Message::encoded_len(&biggest) as u128 <= MAX_HONEST_HEADER_BYTES);
        assert!(u128::from(MAX_BRANCH_LEN) * MAX_HONEST_HEADER_BYTES < MAX_BRANCH_BYTES / 8);
    }
}

#[cfg(test)]
mod seen_work_tests {
    use super::*;

    fn keys(from: usize, n: usize) -> Vec<FixedHash> {
        (from..from + n)
            .map(|i| {
                let mut h = [0u8; 32];
                h[..8].copy_from_slice(&(i as u64).to_le_bytes());
                FixedHash::from(h)
            })
            .collect()
    }

    /// Work is known by what its proof of work commits to: other bytes around it are not new work, and another block is.
    #[test]
    fn dw_2423_a_header_is_known_by_its_mining_hash() {
        let header = crate::blocks::genesis_block::get_agc_genesis_block(Network::LocalNet).header;
        let key = |h: &AgcBlockHeader| mining_hash_of(&canonical_bytes(h).unwrap()).unwrap();
        let mut altered = header.clone();
        altered.nonce += 1;
        assert_ne!(altered.hash(), header.hash(), "another block hash");
        assert_eq!(key(&altered), key(&header));
        altered.height += 1;
        assert_ne!(key(&altered), key(&header));
    }

    /// What a sync remembers is bounded. Full of headers whose blocks never came, it credits no more; the blocks it took make room, the
    /// oldest first.
    #[test]
    fn dw_2423_what_a_sync_remembers_is_bounded() {
        let lanes = SyncLanes::new();
        let all = keys(0, MAX_SEEN_HEADERS + 10);
        assert_eq!(lanes.credit_headers(&all), MAX_SEEN_HEADERS as u64);
        assert_eq!(lanes.credit_headers(&all), 0, "each counts once, and there is no room for more");
        lanes.note_taken(&all[..3]);
        lanes.note_taken(&all[..3]);
        assert_eq!(lanes.credit_headers(&all[3..]), 3, "three blocks taken make room for three");
        let seen = lanes.seen.lock().unwrap();
        assert_eq!(seen.headers.len(), MAX_SEEN_HEADERS);
        assert!(seen.taken.is_empty());
    }

    /// A body counts once, with its pieces, and only under a header that was credited.
    #[test]
    fn dw_2423_a_body_is_new_once() {
        let lanes = SyncLanes::new();
        let k = keys(0, 2);
        lanes.credit_headers(&k[..1]);
        lanes.credit_body(&k[0], 4);
        lanes.credit_body(&k[0], 4);
        lanes.credit_body(&k[1], 4);
        assert_eq!(lanes.new_units(), 1 + 1 + 4);
        lanes.declare_upto(100);
        lanes.begin_round(&AtomicU64::new(0));
        assert_eq!(lanes.declared(), 1 + 4, "a round leaves the time of its new blocks and their pieces");
    }
}
