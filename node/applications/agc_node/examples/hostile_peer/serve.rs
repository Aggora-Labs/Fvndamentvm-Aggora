// Copyright 2026. The AggoraCoin Project
//
// Story 20.8 (D-834, DW-1122): **the serve mode.** A hostile identity registers the node's OWN `AgcSyncService` and `AgcPiecesService`
// traits through the node's own RPC server types, so the target's OWN outbound poll treats it as a peer to sync from. No framing, no wire
// and no block is re-implemented: every header and block served was copied over `t/agcsync/1` from a DONOR node (a real second chain,
// mined with `agc_miner`, which the target cannot reach). The only things a lie invents are the CLAIMED work, when to stop answering, and
// the junk bytes of a piece stream.
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    io::Write,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc,
        Mutex,
    },
    time::Duration,
};

use bincode::Options;
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_comms::{
    peer_manager::NodeId,
    protocol::rpc::{Request, Response, RpcStatus, Streaming},
};
use tari_core::{
    validation::payment::AnyPayment,
    base_node::sync::agc_sync::{
        chunk_piece,
        decode_work,
        encode_work,
        start_piece,
        too_large_for_one_message_message,
        AgcPiecesService,
        AgcSyncClient,
        AgcSyncService,
    },
    blocks::agc_block::{AgcBlock, AgcBlockHeader, CoinbaseOutput},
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
};
use tari_utilities::hex::Hex;
use tokio::{sync::mpsc, time::Instant};

use crate::verdict;

/// The bytes a junk block DECLARES. Far under any block cap of this chain, and far more than the one byte a piece carries.
const JUNK_DECLARED_BYTES: u64 = 4096;

/// A copy of the donor's chain: heights `1..=tip`, as the donor served them.
pub struct DonorChain {
    /// `headers[h - 1]` is block `h`'s header message, `hashes[h - 1]` its hash on LocalNet.
    pub headers: Vec<proto::core::AgcBlockHeader>,
    pub hashes: Vec<Vec<u8>>,
    pub blocks: Vec<proto::core::AgcBlock>,
    /// The donor's own claimed work for its tip.
    pub work: u128,
    /// The live donor session, for the split search: the donor node's own answer, not this tool's.
    client: tokio::sync::Mutex<AgcSyncClient>,
}

impl DonorChain {
    pub async fn copy(mut client: AgcSyncClient) -> anyhow::Result<Self> {
        let tip = client.get_agc_tip().await?;
        anyhow::ensure!(tip.has_tip && tip.height > 0, "the donor has no chain to serve: mine it first");
        let work = decode_work(&tip.claimed_work).map_err(|e| anyhow::anyhow!(e))?.unwrap_or(0);
        let mut headers = Vec::new();
        let mut hashes = Vec::new();
        while (headers.len() as u64) < tip.height {
            let start = headers.len() as u64 + 1;
            let mut stream = client.sync_agc_headers(AgcSyncHeadersRequest { start_height: start, count: tip.height - start + 1 }).await?;
            let before = headers.len();
            while let Some(item) = futures::StreamExt::next(&mut stream).await {
                let message = item?;
                let header = AgcBlockHeader::try_from(message.clone()).map_err(|e| anyhow::anyhow!("a donor header: {e}"))?;
                hashes.push(header.hash_for_network(tari_common::configuration::Network::LocalNet).to_vec());
                headers.push(message);
            }
            anyhow::ensure!(headers.len() > before, "the donor served no header from {start}");
        }
        let mut blocks = Vec::new();
        while (blocks.len() as u64) < tip.height {
            let start = blocks.len() as u64 + 1;
            let mut stream = client.sync_agc_blocks(AgcSyncBlocksRequest { start_height: start, count: tip.height - start + 1 }).await?;
            let before = blocks.len();
            while let Some(item) = futures::StreamExt::next(&mut stream).await {
                blocks.push(item?);
            }
            anyhow::ensure!(blocks.len() > before, "the donor served no block from {start}");
        }
        anyhow::ensure!(hashes.last().is_some_and(|h| h == &tip.hash), "the donor's tip moved while it was copied (stop mining it)");
        Ok(Self { headers, hashes, blocks, work, client: tokio::sync::Mutex::new(client) })
    }

    pub fn tip_height(&self) -> u64 {
        self.headers.len() as u64
    }

    /// One small question to the donor, so that it does not close the session the split search needs.
    pub async fn ask_donor(&self) -> anyhow::Result<()> {
        self.client.lock().await.get_agc_tip().await?;
        Ok(())
    }

    /// **Story 19.19 (H4, H5): the headers this tool built in place of the donor's, from `first_height` up.** Each is `(message, hash)`. The heights
    /// below are still the donor's own, so the donor node's answer to the split search stays true up to the fork; the heights above the last forged
    /// one are never served (a script claims at most the last forged height). Blocks are left as copied: no forging script serves a block.
    pub fn replace_headers(&mut self, first_height: u64, forged: Vec<(proto::core::AgcBlockHeader, Vec<u8>)>) -> anyhow::Result<()> {
        anyhow::ensure!(first_height >= 1, "heights start at 1");
        let start = (first_height - 1) as usize;
        anyhow::ensure!(start + forged.len() <= self.headers.len(), "the donor (tip {}) has no room for {} forged headers from {first_height}", self.tip_height(), forged.len());
        for (k, (header, hash)) in forged.into_iter().enumerate() {
            self.headers[start + k] = header;
            self.hashes[start + k] = hash;
        }
        Ok(())
    }

    pub fn hash_hex(&self, height: u64) -> String {
        self.hashes.get((height as usize).wrapping_sub(1)).map(|h| h.to_hex()).unwrap_or_default()
    }
}

/// Story 20.9 (D-834, the push-slot squat): the CANONICAL bytes `push_agc_block` carries (`AgcBlock::to_bytes`), re-derived from a block
/// this tool copied over `t/agcsync/1` (a proto message, not the domain type a push needs). A real, valid block the target has not
/// followed, replayed again and again, answers `needs_sync` every time — never the short-circuited `already_known` a block the target
/// already has would give, which is what lets the squat hold a slot through the handler's real admission work.
pub fn push_bytes(msg: &proto::core::AgcBlock) -> anyhow::Result<Vec<u8>> {
    let block = AgcBlock::try_from(msg.clone()).map_err(|e| anyhow::anyhow!("a donor block does not convert to the domain type: {e}"))?;
    block.to_bytes().map_err(|e| anyhow::anyhow!("a donor block does not re-encode canonically: {e}"))
}

/// What a hostile identity does when the target syncs from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lie {
    /// No lie: the donor's tip and work, every header and block. The control that the serve mode serves a real chain.
    None,
    /// Claim the most work there is, then never answer the split search (tip-claim flood).
    StallSplit,
    /// Claim, serve the real headers, then hold each block request just under the target's request deadline (gate chaining).
    HoldBlocks,
    /// Claim, serve copied headers, refuse every block at once (header replay).
    RefuseBlocks,
    /// Claim, serve the real headers, say the block does not fit one message, then send it one byte at a time (junk pieces).
    JunkPieces,
    /// Say nothing: no tip (the control identity of the standing probe).
    Silent,
}

/// What the target asked of one hostile identity.
#[derive(Default)]
pub struct Stats {
    pub tip_asks: AtomicU64,
    /// Syncs the target started on this identity (it held the gate): one split search or more each.
    pub split_asks: AtomicU64,
    pub headers_served: AtomicU64,
    pub blocks_served: AtomicU64,
    /// Block phases this identity ran to their end: a turn at the gate.
    pub turns: AtomicU64,
    pub junk_pieces: AtomicU64,
    pub first_split: Mutex<Option<Instant>>,
    /// Every split search: when the target asked.
    pub split_times: Mutex<Vec<Instant>>,
    /// Each piece stream: when the target asked for it, and when it was seen to be dropped (`None`: still held).
    pub junk_holds: Mutex<Vec<(Instant, Option<Instant>)>>,
}

impl Stats {
    /// The longest piece stream so far, in seconds (an open one counts up to now).
    pub fn longest_junk_hold(&self) -> f64 {
        let now = Instant::now();
        let holds = self.junk_holds.lock().unwrap_or_else(|e| e.into_inner());
        holds.iter().map(|(from, to)| to.unwrap_or(now).duration_since(*from).as_secs_f64()).fold(0.0, f64::max)
    }

    pub fn junk_hold_open(&self) -> bool {
        self.junk_holds.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|(_, to)| to.is_none())
    }
}

#[derive(Clone)]
pub struct HostileService {
    pub chain: Arc<DonorChain>,
    pub lie: Lie,
    /// The height this identity says its tip is at (at most the donor's).
    pub claim_height: u64,
    /// How long a held request is kept before it is refused: under the target's request deadline.
    pub hold: Duration,
    /// The gap between two junk pieces.
    pub piece_gap: Duration,
    /// Story 20.13: a thin link: the first header is sent this long after the request and each next one this long after the one before (zero: all at once). The headers are real; only their arrival is slow.
    pub header_gap: Duration,
    pub stats: Arc<Stats>,
    /// While true this identity says it has no tip, so the target's gate forgets it: how a chain's identities earn their first turn one at
    /// a time (a proven identity would otherwise outrank the next one for ever, and the chain would be one identity long).
    pub quiet: Arc<AtomicBool>,
}

fn refuse(why: &str) -> RpcStatus {
    // `general`: the requester files it as a transport failure (no score, no ban), the free exit of the report's E8.
    RpcStatus::general(why)
}

fn not_served() -> RpcStatus {
    RpcStatus::not_implemented("this peer does not serve that")
}

/// A stream of `items`, already complete.
fn stream_of<T: Send + 'static>(items: Vec<Result<T, RpcStatus>>) -> Streaming<T> {
    let (tx, rx) = mpsc::channel(items.len().max(1));
    for item in items {
        // the channel is as long as the list: this cannot fail
        let _ = tx.try_send(item);
    }
    Streaming::new(rx)
}

impl HostileService {
    /// The indexes of the range asked for, clamped to the claimed height.
    fn range(&self, start_height: u64, count: u64) -> std::ops::Range<usize> {
        let top = self.claim_height.min(self.chain.tip_height());
        let from = start_height.clamp(1, top.saturating_add(1));
        let to = from.saturating_add(count).min(top.saturating_add(1));
        (from - 1) as usize..(to - 1) as usize
    }
}

#[tari_comms::async_trait]
impl AgcSyncService for HostileService {
    async fn get_agc_tip(&self, _request: Request<()>) -> Result<Response<AgcTipResponse>, RpcStatus> {
        self.stats.tip_asks.fetch_add(1, Ordering::SeqCst);
        if self.lie == Lie::Silent || self.quiet.load(Ordering::SeqCst) {
            return Ok(Response::new(AgcTipResponse { has_tip: false, floor_advertised: true, ..Default::default() }));
        }
        let work = if self.lie == Lie::None { self.chain.work } else { u128::MAX };
        Ok(Response::new(AgcTipResponse {
            has_tip: true,
            height: self.claim_height,
            hash: self.chain.hashes[(self.claim_height - 1) as usize].clone(),
            claimed_work: encode_work(work),
            pruned_below: 0,
            floor_advertised: true,
        }))
    }

    async fn find_agc_chain_split(
        &self,
        request: Request<AgcFindChainSplitRequest>,
    ) -> Result<Response<AgcFindChainSplitResponse>, RpcStatus> {
        self.stats.split_asks.fetch_add(1, Ordering::SeqCst);
        self.stats.first_split.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(Instant::now);
        self.stats.split_times.lock().unwrap_or_else(|e| e.into_inner()).push(Instant::now());
        if self.lie == Lie::StallSplit {
            tokio::time::sleep(self.hold).await;
            self.stats.turns.fetch_add(1, Ordering::SeqCst);
            return Err(refuse("busy"));
        }
        // the donor node's own answer
        let answer = self.chain.client.lock().await.find_agc_chain_split(request.into_message()).await;
        answer.map(Response::new).map_err(|e| refuse(&format!("the donor did not answer: {e}")))
    }

    async fn sync_agc_headers(
        &self,
        request: Request<AgcSyncHeadersRequest>,
    ) -> Result<Streaming<proto::core::AgcBlockHeader>, RpcStatus> {
        let AgcSyncHeadersRequest { start_height, count } = request.into_message();
        let items: Vec<_> = self.chain.headers[self.range(start_height, count)].iter().cloned().map(Ok).collect();
        self.stats.headers_served.fetch_add(items.len() as u64, Ordering::SeqCst);
        if self.header_gap.is_zero() {
            return Ok(stream_of(items));
        }
        // Story 20.13: the same headers, the first `header_gap` after the request and each next one `header_gap` after the one before; the task ends when the target closes the stream.
        let (tx, rx) = mpsc::channel(items.len().max(1));
        let gap = self.header_gap;
        tokio::spawn(async move {
            for item in items {
                tokio::select! {
                    _ = tx.closed() => return,
                    _ = tokio::time::sleep(gap) => {},
                }
                if tx.send(item).await.is_err() {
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
        let AgcSyncBlocksRequest { start_height, count } = request.into_message();
        match self.lie {
            Lie::None => {
                let items: Vec<_> = self.chain.blocks[self.range(start_height, count)].iter().cloned().map(Ok).collect();
                self.stats.blocks_served.fetch_add(items.len() as u64, Ordering::SeqCst);
                Ok(stream_of(items))
            },
            // as the real server says it: the refusal is the FIRST item of the stream
            Lie::JunkPieces => Ok(stream_of(vec![Err(RpcStatus::bad_request(&too_large_for_one_message_message(start_height)))])),
            Lie::HoldBlocks => {
                tokio::time::sleep(self.hold).await;
                self.stats.turns.fetch_add(1, Ordering::SeqCst);
                Err(refuse("busy"))
            },
            Lie::RefuseBlocks | Lie::StallSplit | Lie::Silent => {
                self.stats.turns.fetch_add(1, Ordering::SeqCst);
                Err(refuse("busy"))
            },
        }
    }

    // The compact method is refused as a transport failure, on which the node's own client falls back to method 4.
    async fn sync_agc_blocks_compact(
        &self,
        _request: Request<AgcSyncBlocksRequest>,
    ) -> Result<Streaming<AgcAnnouncementMessage>, RpcStatus> {
        Err(not_served())
    }

    async fn fetch_agc_payments(
        &self,
        _request: Request<AgcFetchPaymentsRequest>,
    ) -> Result<Response<AgcFetchPaymentsResponse>, RpcStatus> {
        Err(not_served())
    }

    async fn submit_agc_item(&self, _request: Request<AgcRelayItemRequest>) -> Result<Response<AgcRelayItemResponse>, RpcStatus> {
        Err(not_served())
    }

    async fn push_agc_block(&self, _request: Request<AgcPushBlockRequest>) -> Result<Response<AgcPushBlockResponse>, RpcStatus> {
        Err(not_served())
    }

    async fn push_agc_compact_block(
        &self,
        _request: Request<AgcPushCompactRequest>,
    ) -> Result<Response<AgcPushCompactResponse>, RpcStatus> {
        Err(not_served())
    }
}

#[tari_comms::async_trait]
impl AgcPiecesService for HostileService {
    async fn sync_agc_block_pieces(&self, request: Request<AgcBlockPiecesRequest>) -> Result<Streaming<AgcBlockPiece>, RpcStatus> {
        if self.lie != Lie::JunkPieces {
            return Err(RpcStatus::unsupported_method("t/agcsync/2 is not served by this peer"));
        }
        let height = request.into_message().start_height;
        let (tx, rx) = mpsc::channel(1);
        let (stats, gap) = (self.stats.clone(), self.piece_gap);
        let index = {
            let mut holds = stats.junk_holds.lock().unwrap_or_else(|e| e.into_inner());
            holds.push((Instant::now(), None));
            holds.len() - 1
        };
        tokio::spawn(async move {
            if tx.send(Ok(start_piece(height, JUNK_DECLARED_BYTES))).await.is_ok() {
                for piece in 0..JUNK_DECLARED_BYTES - 1 {
                    if tx.send(Ok(chunk_piece(piece, vec![0]))).await.is_err() {
                        break;
                    }
                    stats.junk_pieces.fetch_add(1, Ordering::SeqCst);
                    tokio::select! {
                        _ = tx.closed() => break,
                        _ = tokio::time::sleep(gap) => {},
                    }
                }
            }
            stats.junk_holds.lock().unwrap_or_else(|e| e.into_inner())[index].1 = Some(Instant::now());
            stats.turns.fetch_add(1, Ordering::SeqCst);
        });
        Ok(Streaming::new(rx))
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// Story 22.22 (D-836): the spy's serving side. A LISTENER: it takes what a node offers, notes who and when, and answers as a peer that
// wants nothing, so no node has a reason to score or ban it. It asks nothing here; the pool poll is the driver's.
// ---------------------------------------------------------------------------------------------------------------------------------------

/// A payment the spy was relayed: its transaction id, and whether the spy has since seen it in an announced block.
pub struct Heard {
    pub transaction_id: [u8; 32],
    pub mined: bool,
}

/// What the spy's one identity shares between its server and its poll: one monotonic clock, one log.
pub struct SpyState {
    start: std::time::Instant,
    nodes: HashMap<NodeId, usize>,
    log: Mutex<std::fs::File>,
    /// Payments relayed to the spy, by the log's id (the SHA-256 of the wire bytes).
    pub heard: Mutex<BTreeMap<String, Heard>>,
    pub tip_asks: AtomicU64,
    /// Deliveries from a peer that is not a target, and log lines that could not be written: both void a result.
    pub strangers: AtomicU64,
    pub log_failures: AtomicU64,
}

/// An announcement, as much of it as the spy reads.
pub struct Announced {
    pub height: u64,
    pub hash: [u8; 32],
    pub nonce: u64,
    pub short_ids: Vec<verdict::ShortId>,
}

/// The announcement's fields in their wire order (fixed-width integers): header, coinbase output, nonce, the two lists of short ids; the
/// Mechanism 3 items that follow are not read.
pub fn read_announcement(bytes: &[u8]) -> Result<Announced, String> {
    type Fields = (AgcBlockHeader, CoinbaseOutput, u64, Vec<verdict::ShortId>, Vec<verdict::ShortId>);
    let (header, _, nonce, mut short_ids, two_input): Fields = bincode::options()
        .with_fixint_encoding()
        .allow_trailing_bytes()
        .with_limit(bytes.len() as u64)
        .deserialize(bytes)
        .map_err(|e| format!("an announcement would not decode: {e}"))?;
    short_ids.extend(two_input);
    let mut hash = [0u8; 32];
    hash.copy_from_slice(header.hash_for_network(Network::LocalNet).as_slice());
    Ok(Announced { height: header.height, hash, nonce, short_ids })
}

impl SpyState {
    pub fn new(log: std::fs::File, nodes: HashMap<NodeId, usize>) -> Self {
        Self {
            start: std::time::Instant::now(),
            nodes,
            log: Mutex::new(log),
            heard: Default::default(),
            tip_asks: AtomicU64::new(0),
            strangers: AtomicU64::new(0),
            log_failures: AtomicU64::new(0),
        }
    }

    /// Nanoseconds since the spy started, on the one clock every line is stamped with.
    pub fn now_ns(&self) -> u64 {
        self.start.elapsed().as_nanos() as u64
    }

    pub fn write(&self, line: serde_json::Value) {
        let mut log = self.log.lock().unwrap_or_else(|e| e.into_inner());
        if writeln!(log, "{line}").is_err() {
            self.log_failures.fetch_add(1, Ordering::SeqCst);
        }
    }

    fn node_of(&self, peer: &NodeId) -> Option<usize> {
        let found = self.nodes.get(peer).copied();
        if found.is_none() {
            self.strangers.fetch_add(1, Ordering::SeqCst);
        }
        found
    }

    /// Marks the heard payments an announcement names, and returns how many of its ids the spy computed itself.
    pub fn note_mined(&self, a: &Announced) -> usize {
        let named: HashSet<&verdict::ShortId> = a.short_ids.iter().collect();
        let mut heard = self.heard.lock().unwrap_or_else(|e| e.into_inner());
        let mut matched = 0;
        for h in heard.values_mut() {
            if named.contains(&verdict::salted_short_id(&a.hash, a.nonce, &h.transaction_id)) {
                h.mined = true;
                matched += 1;
            }
        }
        matched
    }
}

#[derive(Clone)]
pub struct SpyService {
    pub state: Arc<SpyState>,
}

#[tari_comms::async_trait]
impl AgcSyncService for SpyService {
    // "I have no chain": the node's poll syncs nothing from it.
    async fn get_agc_tip(&self, _request: Request<()>) -> Result<Response<AgcTipResponse>, RpcStatus> {
        self.state.tip_asks.fetch_add(1, Ordering::SeqCst);
        Ok(Response::new(AgcTipResponse { has_tip: false, floor_advertised: true, ..Default::default() }))
    }

    async fn find_agc_chain_split(&self, _r: Request<AgcFindChainSplitRequest>) -> Result<Response<AgcFindChainSplitResponse>, RpcStatus> {
        Err(not_served())
    }

    async fn sync_agc_headers(&self, _r: Request<AgcSyncHeadersRequest>) -> Result<Streaming<proto::core::AgcBlockHeader>, RpcStatus> {
        Err(not_served())
    }

    async fn sync_agc_blocks(&self, _r: Request<AgcSyncBlocksRequest>) -> Result<Streaming<proto::core::AgcBlock>, RpcStatus> {
        Err(not_served())
    }

    async fn sync_agc_blocks_compact(&self, _r: Request<AgcSyncBlocksRequest>) -> Result<Streaming<AgcAnnouncementMessage>, RpcStatus> {
        Err(not_served())
    }

    async fn fetch_agc_payments(&self, _r: Request<AgcFetchPaymentsRequest>) -> Result<Response<AgcFetchPaymentsResponse>, RpcStatus> {
        Err(not_served())
    }

    async fn submit_agc_item(&self, request: Request<AgcRelayItemRequest>) -> Result<Response<AgcRelayItemResponse>, RpcStatus> {
        // stamped before anything else is done with it
        let t_ns = self.state.now_ns();
        let node = self.state.node_of(request.context().peer_node_id());
        let AgcRelayItemRequest { kind, wire } = request.into_message();
        if let Some(node) = node {
            let id = hex::encode(Sha256::digest(&wire));
            let payment = kind == verdict::KIND_PAYMENT || kind == verdict::KIND_TWO_INPUT_PAYMENT;
            let what = if payment { "item" } else { "other_item" };
            self.state.write(serde_json::json!({"what": what, "t_ns": t_ns, "node": node, "id": id, "kind": kind}));
            if payment {
                let transaction_id = AnyPayment::from_wire_bytes(&wire).ok().and_then(|p| p.transaction_id_for_network(Network::LocalNet).ok());
                if let Some(transaction_id) = transaction_id {
                    let mut heard = self.state.heard.lock().unwrap_or_else(|e| e.into_inner());
                    heard.entry(id).or_insert(Heard { transaction_id, mined: false });
                }
            }
        }
        Ok(Response::new(AgcRelayItemResponse { outcome: verdict::OUTCOME_ACCEPTED, reason: String::new() }))
    }

    async fn push_agc_block(&self, request: Request<AgcPushBlockRequest>) -> Result<Response<AgcPushBlockResponse>, RpcStatus> {
        let t_ns = self.state.now_ns();
        let node = self.state.node_of(request.context().peer_node_id());
        if let (Some(node), Ok(block)) = (node, AgcBlock::from_bytes(&request.into_message().block)) {
            let id = hex::encode(block.header.hash_for_network(Network::LocalNet).as_slice());
            self.state.write(serde_json::json!({"what": "block", "t_ns": t_ns, "node": node, "id": id, "height": block.header.height, "method": 8}));
        }
        Ok(Response::new(AgcPushBlockResponse { outcome: verdict::PUSH_ALREADY_KNOWN, reason: String::new() }))
    }

    async fn push_agc_compact_block(&self, request: Request<AgcPushCompactRequest>) -> Result<Response<AgcPushCompactResponse>, RpcStatus> {
        let t_ns = self.state.now_ns();
        let node = self.state.node_of(request.context().peer_node_id());
        let announcement = read_announcement(&request.into_message().announcement);
        if let Some(node) = node {
            match announcement {
                Ok(a) => {
                    let id = hex::encode(a.hash);
                    self.state.write(serde_json::json!({"what": "block", "t_ns": t_ns, "node": node, "id": id, "height": a.height, "method": 9}));
                    self.state.note_mined(&a);
                },
                Err(why) => self.state.write(serde_json::json!({"what": "undecoded", "t_ns": t_ns, "node": node, "error": why})),
            }
        }
        Ok(Response::new(AgcPushCompactResponse { outcome: verdict::PUSH_ALREADY_KNOWN, reason: String::new(), missing: Vec::new() }))
    }
}

