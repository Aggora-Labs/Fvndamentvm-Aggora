// Copyright 2026. The AggoraCoin Project
//
// Story 4.5 (D-201): **the client half of compact relay over the pull transport.**
//
// `sync_agc_blocks` (method 4) streams full blocks. `CompactSyncPeer` is an [`AgcSyncPeer`] whose `blocks` asks for
// method 5 instead (announcements: header, coinbase, short ids, Mechanism 3 items), rebuilds each block from THIS
// node's mempool with `agc_service::rebuild_block`, and fetches only the ids the mempool lacks (method 6, at most
// `MAX_RELAY_FETCH_ROUNDS` rounds). What it returns is the same `proto::core::AgcBlock` the full path returns, so
// `AgcSynchronizer` runs UNCHANGED over it: the header of every rebuilt block is still compared with the authenticated
// header (`take_block`) and the block is still applied through `apply_block_bytes`. Relay moves bytes, state decides
// (`agc_service/relay.rs`). The other three methods are the inner peer's.
//
// Whose fault: a malformed announcement, a payment not asked for, a rebuilt body that does not match the header: the
// PEER's (`PeerFault`). A transport failure stays `Transport`, and so does a server that no longer holds the announced
// block when the fetch arrives (a reorg between methods 5 and 6: the fetch names the block's hash and the server answers
// NotFound).
//
// ⭐ **LIVE (Story 4.7, DW-517):** `agc_node`'s poll wraps its peer in a `CompactSyncPeer` (`agc_peer_sync.rs`), for a gap of at most
// [`COMPACT_POLL_MAX_BLOCKS`] blocks; a longer catch-up stays on method 4. The pool is read as ONE snapshot (`PoolLookup::held`, a host command on the
// node) and NO lock or host command is held across a fetch round trip (DW-518). The announcement's header is compared with the authenticated one BEFORE
// its items are decoded or an id is fetched (DW-345's open half).
use std::sync::Arc;

use async_trait::async_trait;
use futures::StreamExt;
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tokio::{runtime::Handle, task};

use super::{
    synchronizer::{stream_bound, AgcSyncError, AgcSyncPeer, BlockAsk, RpcAgcSyncPeer},
    MAX_AGC_SYNC_BLOCKS,
};
use crate::{
    agc_service::{
        rebuild_block_with,
        AgcCompactBlock,
        FetchByShortIds,
        FetchedPayments,
        PoolLookup,
        RebuildContext,
        RelayError,
        RelayPeer,
    },
    blocks::agc_block::AgcBlockHeader,
    proto,
    proto::base_node::{AgcFetchPaymentsRequest, AgcSyncBlocksRequest},
    validation::payment::AnyPayment,
};

/// ⭐ **The poll's rule between compact and full (Story 4.7, T3 (3)).** A round of at most this many blocks is taken as announcements; a longer one is
/// a catch-up and stays on method 4's full blocks. Why: compact saves a payment's whole wire bytes only where this node's pool already holds the
/// payment, and a pool holds the payments of the blocks that have JUST been mined (relayed by method 7 and not yet in a block this node applied). The
/// blocks of a long catch-up were mined while this node was away: its pool holds none of them, so every id would be fetched, which costs the full
/// bytes PLUS the ids and a round trip. A few blocks is the gap a node that missed a push or two has; 4 is that, and a constant, not a consensus rule.
pub const COMPACT_POLL_MAX_BLOCKS: u64 = 4;

/// The two calls compact relay needs beyond [`AgcSyncPeer`]: announcements for a range, and payments of one block by
/// short id.
#[async_trait]
pub trait AgcCompactTransport: Send + Sync {
    async fn compact_blocks(&self, start_height: u64, count: u64) -> Result<Vec<AgcCompactBlock>, AgcSyncError>;
    /// `hash` is the announced block's: the server refuses (NotFound) if it no longer holds that block at `height`.
    async fn fetch_payments(
        &self,
        height: u64,
        hash: FixedHash,
        request: &FetchByShortIds,
    ) -> Result<FetchedPayments, AgcSyncError>;
}

#[async_trait]
impl AgcCompactTransport for RpcAgcSyncPeer {
    async fn compact_blocks(&self, start_height: u64, count: u64) -> Result<Vec<AgcCompactBlock>, AgcSyncError> {
        let mut client = self.client.lock().await;
        let mut stream = client
            .sync_agc_blocks_compact(AgcSyncBlocksRequest { start_height, count })
            .await?;
        let mut out = Vec::new();
        let mut bytes: u128 = 0;
        while let Some(m) = stream.next().await {
            accept_announcement(&mut out, &mut bytes, count, &m?.announcement)?;
        }
        Ok(out)
    }

    async fn fetch_payments(
        &self,
        height: u64,
        hash: FixedHash,
        request: &FetchByShortIds,
    ) -> Result<FetchedPayments, AgcSyncError> {
        let bytes = request.to_bytes().map_err(|e| AgcSyncError::Task(e.to_string()))?;
        let r = self
            .client
            .lock()
            .await
            .fetch_agc_payments(fetch_request(height, hash, bytes))
            .await?;
        decode_fetched(request, &r.payments)
    }
}

/// The fetch request for the block `hash` at `height`.
pub(crate) fn fetch_request(height: u64, hash: FixedHash, request: Vec<u8>) -> AgcFetchPaymentsRequest {
    AgcFetchPaymentsRequest {
        height,
        request,
        block_hash: hash.to_vec(),
    }
}

/// One streamed announcement, taken: bounded by count and bytes BEFORE it is decoded (`stream_bound`), then decoded. A
/// transport's `compact_blocks` calls this per item, so a peer that over-streams is stopped mid-stream.
pub(crate) fn accept_announcement(
    out: &mut Vec<AgcCompactBlock>,
    bytes: &mut u128,
    count: u64,
    raw: &[u8],
) -> Result<(), AgcSyncError> {
    *bytes = bytes.saturating_add(raw.len() as u128);
    stream_bound("announcements", out.len() as u64 + 1, count, *bytes)?;
    out.push(
        AgcCompactBlock::from_bytes(raw)
            .map_err(|e| AgcSyncError::PeerFault(format!("an announcement that does not decode: {e}")))?,
    );
    Ok(())
}

/// A fetch answer, taken: more payments than were asked for is refused before a single one is decoded; a payment that does not decode is the peer's
/// fault. (Whether each was asked for, none twice, in the right shape, and within the budget is `RebuildPlan::take`'s: it holds the salted ids.)
pub(crate) fn decode_fetched(request: &FetchByShortIds, payments: &[Vec<u8>]) -> Result<FetchedPayments, AgcSyncError> {
    if payments.len() > request.short_ids.len() {
        return Err(AgcSyncError::PeerFault("more payments than were asked for".into()));
    }
    let found = payments
        .iter()
        .map(|b| AnyPayment::from_wire_bytes(b))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| AgcSyncError::PeerFault(format!("a payment that does not decode: {e}")))?;
    Ok(FetchedPayments { found })
}

/// An [`AgcSyncPeer`] that takes blocks compactly. See the module comment.
pub struct CompactSyncPeer<T, P> {
    inner: Arc<T>,
    /// The pool, read as one snapshot per announcement (`PoolLookup::held`): never locked across a fetch.
    pool: Arc<P>,
    network: Network,
}

impl<T, P> CompactSyncPeer<T, P> {
    pub fn new(inner: Arc<T>, pool: Arc<P>, network: Network) -> Self {
        Self { inner, pool, network }
    }
}

/// The blocking `RelayPeer` `rebuild_block` wants, over the async transport. It runs on a `spawn_blocking` thread, so
/// `block_on` the runtime handle never parks a worker. A transport error is kept whole in `error`, because `RelayError`
/// cannot carry its class.
struct Bridge<T> {
    inner: Arc<T>,
    handle: Handle,
    height: u64,
    hash: FixedHash,
    error: Option<AgcSyncError>,
}

impl<T: AgcCompactTransport> RelayPeer for Bridge<T> {
    fn fetch(&mut self, request: &FetchByShortIds) -> Result<FetchedPayments, RelayError> {
        match self.handle.block_on(self.inner.fetch_payments(self.height, self.hash, request)) {
            Ok(found) => Ok(found),
            Err(e) => {
                let text = super::bounded_peer_text(&e.to_string());
                self.error = Some(e);
                Err(RelayError::Peer(text))
            },
        }
    }
}

#[async_trait]
impl<T, P> AgcSyncPeer for CompactSyncPeer<T, P>
where
    T: AgcSyncPeer + AgcCompactTransport + 'static,
    P: PoolLookup + Send + Sync + 'static,
{
    fn origin(&self) -> Option<Vec<u8>> {
        self.inner.origin()
    }

    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }

    async fn tip_claim(&self) -> Result<Option<super::AgcTipClaim>, AgcSyncError> {
        self.inner.tip_claim().await
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }

    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(start_height, count).await
    }

    /// Story 20.13: forwarded, or the live peer (this wrapper) would note no header as it arrives.
    async fn headers_credited(&self, start_height: u64, count: u64, lanes: &super::SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers_credited(start_height, count, lanes).await
    }

    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.compact_blocks_checked(start_height, count, None).await
    }

    /// **Story 16.25:** the compact path first, as always; if it fails at the TRANSPORT (a cold peer whose fetch answer could not fit a frame, a
    /// peer without the compact method), the full path serves it, which is the one that can take a block in pieces. Any other error (a fault, our
    /// own limit) is the compact path's answer, unchanged. ⭐ **Story 4.7:** only a round of at most [`COMPACT_POLL_MAX_BLOCKS`] blocks goes compact
    /// (the rule is written at that constant), and each announcement's header is compared with the authenticated one before its items are decoded.
    async fn blocks_authenticated(&self, ask: &BlockAsk<'_>) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        if ask.count > COMPACT_POLL_MAX_BLOCKS {
            return self.inner.blocks_authenticated(ask).await;
        }
        match self.compact_blocks_checked(ask.start, ask.count, Some(ask)).await {
            Err(AgcSyncError::Transport(_)) => self.inner.blocks_authenticated(ask).await,
            other => other,
        }
    }
}

impl<T, P> CompactSyncPeer<T, P>
where
    T: AgcSyncPeer + AgcCompactTransport + 'static,
    P: PoolLookup + Send + Sync + 'static,
{
    /// The compact path. `ask`: the caller's authenticated headers, if it has them (the synchronizer's rounds): the gate of each announcement.
    async fn compact_blocks_checked(
        &self,
        start_height: u64,
        count: u64,
        ask: Option<&BlockAsk<'_>>,
    ) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let count = count.min(MAX_AGC_SYNC_BLOCKS);
        if count == 0 {
            return Ok(Vec::new());
        }
        let announcements = self.inner.compact_blocks(start_height, count).await?;
        if announcements.len() as u64 > count {
            return Err(AgcSyncError::PeerFault(format!(
                "asked for {count} announcements, got {}",
                announcements.len()
            )));
        }
        for (i, a) in announcements.iter().enumerate() {
            if Some(a.header.height) != start_height.checked_add(i as u64) {
                return Err(AgcSyncError::PeerFault(format!(
                    "announcement {i} is not for block {start_height}+{i}"
                )));
            }
        }
        // The authenticated headers, canonical bytes, per announcement: what the gate compares with. (`None`: the caller has authenticated nothing.)
        let expected: Vec<Option<Vec<u8>>> = announcements
            .iter()
            .map(|a| match ask {
                Some(ask) => super::synchronizer::expected_header(ask.headers, ask.fork, a.header.height).map(|h| Some(h.clone())),
                None => Ok(None),
            })
            .collect::<Result<_, _>>()?;
        let mut out = Vec::with_capacity(announcements.len());
        // The rebuilt blocks are held to the same byte bound as method 4's stream (`stream_bound`: over this node's own
        // `MAX_BRANCH_BYTES` is `OverOurCap`), checked after each block, so a batch never materialises more than one
        // block past it.
        let mut rebuilt_bytes: u128 = 0;
        for (announce, expected) in announcements.into_iter().zip(expected) {
            let (inner, pool, network, handle) = (self.inner.clone(), self.pool.clone(), self.network, Handle::current());
            let height = announce.header.height;
            let hash = announce.header.hash_for_network(network);
            let (result, error) = task::spawn_blocking(move || {
                let mut bridge = Bridge {
                    inner,
                    handle,
                    height,
                    hash,
                    error: None,
                };
                // ⭐ DW-518: the pool is read as ONE snapshot inside `rebuild_block_with` (a clone-returning call), before any fetch. No lock and no
                // host command is held while the fetch round trips below run, so a payment submitted meanwhile is admitted at once.
                let gate = |h: &AgcBlockHeader| -> Result<(), RelayError> {
                    match &expected {
                        Some(expected) => match borsh::to_vec(h) {
                            Ok(got) if &got == expected => Ok(()),
                            _ => Err(RelayError::HeaderRefused("it is not the authenticated header of this height".into())),
                        },
                        None => Ok(()),
                    }
                };
                let ctx = RebuildContext { network, header_gate: &gate, byte_cap: None };
                let result = rebuild_block_with(&announce, pool.as_ref(), &mut bridge, &ctx);
                (result, bridge.error.take())
            })
            .await
            .map_err(|e| AgcSyncError::Task(e.to_string()))?;
            let report = match (result, error) {
                (Ok(r), _) => r,
                // A failed fetch is reported as the fetch reported it (a transport failure, or a server that reorged
                // away from the announced block, is NOT the peer's fault), whatever `rebuild_block_with` made of it.
                (Err(_), Some(e)) => return Err(e),
                (Err(e), _) => {
                    return Err(AgcSyncError::PeerFault(format!(
                        "the announced block would not rebuild: {e}"
                    )));
                },
            };
            log::info!(
                target: "agc::compact_relay",
                "AGC_COMPACT_RELAY method=poll height={height} payments={} from_pool={} fetched={} rounds={} requests={} bytes_in={}",
                report.from_mempool + report.fetched,
                report.from_mempool,
                report.fetched,
                report.fetch_rounds,
                report.fetch_requests,
                report.fetched_bytes
            );
            let msg = proto::core::AgcBlock::try_from(&report.block)
                .map_err(|e| AgcSyncError::PeerFault(format!("a rebuilt block does not convert: {e}")))?;
            rebuilt_bytes = rebuilt_bytes.saturating_add(prost::Message::encoded_len(&msg) as u128);
            stream_bound("blocks", out.len() as u64 + 1, count, rebuilt_bytes)?;
            out.push(msg);
        }
        Ok(out)
    }
}
