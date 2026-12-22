// Copyright 2026. The AggoraCoin Project
//
// Story 4.5 (D-201): the tests of **compact relay over the pull transport**: `sync_agc_blocks_compact` (method 5) and
// `fetch_agc_payments` (method 6) on the REAL `AgcSyncRpcService` (called in process, through the generated trait, as
// Story 2.6j's tests do), and `CompactSyncPeer` on the client, which rebuilds each block with
// `agc_service::rebuild_block` against the receiver's own mempool. No network: byte counts are taken at the seam where
// the RPC would carry them.
//
// Payments cannot be applied by a `ChainModelHost` (its payment validator is the real one), so the byte-savings and
// cold-peer tests serve the blocks from a stub driver and apply the rebuilt block to an `AgcChainState<ModelCheck>`, as
// Story 2.6c's relay tests do. The synchronizer-over-compact test uses a real host with coinbase-only blocks.
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
    Mutex,
};

use async_trait::async_trait;
use tari_comms::protocol::rpc::{mock::RpcRequestMock, RpcStatusCode};

use super::*;
use crate::{
    agc_service::{build_template, salted_short_id, AgcCompactBlock, AgcMempool, FetchByShortIds, FetchedPayments, ShortId},
    base_node::sync::agc_sync::{
        accept_announcement,
        decode_fetched,
        fetch_request,
        AgcCompactTransport,
        AgcSyncError,
        AgcSyncPeer,
        AgcSyncRpcService,
        AgcSyncService,
        AgcSynchronizer,
        CompactSyncPeer,
    },
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{
            ChainModelDriver,
            DrivenBlock,
            DrivenForkChoice,
            DrivenReorg,
            DrivenTemplate,
            DrivenTip,
            DriverError,
            DriverHealth,
        },
    },
    proto,
    proto::base_node::{
        AgcChainPoint,
        AgcFetchPaymentsRequest,
        AgcFindChainSplitRequest,
        AgcSyncBlocksRequest,
        AgcSyncHeadersRequest,
    },
    test_helpers::create_peer_manager,
};

// ---- fixtures
// ---------------------------------------------------------------------------------------------------------------

/// A driver that serves a fixed list of blocks (heights 1..) and nothing else.
#[derive(Default)]
struct StubDriver {
    blocks: Mutex<Vec<AgcBlock>>,
    /// Set by a test: the next `block_bytes_at` first replaces `blocks` with this, as a reorg between the server's reads.
    swap_on_read: Mutex<Option<Vec<AgcBlock>>>,
}

fn unavailable<T>() -> Result<T, DriverError> {
    Err(DriverError::Unavailable("stub".into()))
}

impl ChainModelDriver for StubDriver {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(self.blocks.lock().unwrap().last().map(|b| DrivenTip {
            height: b.header.height,
            hash: b.hash_for_network(NET),
        }))
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unavailable()
    }

    fn apply_block_bytes(&self, _bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        unavailable()
    }

    fn choose_fork_bytes(&self, _f: u64, _b: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        unavailable()
    }

    fn reorg_or_restore_bytes(&self, _f: u64, _n: Vec<Vec<u8>>, _o: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        unavailable()
    }

    fn build_template(&self, _c: Vec<u8>, _h: usize) -> Result<DrivenTemplate, DriverError> {
        unavailable()
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        unavailable()
    }

    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        Ok(self
            .blocks
            .lock()
            .unwrap()
            .iter()
            .find(|b| b.header.height == height)
            .map(|b| b.hash_for_network(NET)))
    }

    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        if let Some(next) = self.swap_on_read.lock().unwrap().take() {
            *self.blocks.lock().unwrap() = next;
        }
        Ok(self
            .blocks
            .lock()
            .unwrap()
            .iter()
            .find(|b| b.header.height == height)
            .map(|b| b.to_bytes().unwrap()))
    }
}

/// The real server called in process, and the bytes that would cross the wire for the compact path, counted.
struct InProc {
    service: AgcSyncRpcService,
    mock: RpcRequestMock,
    announce_bytes: AtomicUsize,
    fetch_request_bytes: AtomicUsize,
    fetch_response_bytes: AtomicUsize,
    fetch_calls: AtomicUsize,
}

impl InProc {
    fn new(service: AgcSyncRpcService) -> Self {
        Self {
            service,
            mock: RpcRequestMock::new(create_peer_manager()),
            announce_bytes: AtomicUsize::new(0),
            fetch_request_bytes: AtomicUsize::new(0),
            fetch_response_bytes: AtomicUsize::new(0),
            fetch_calls: AtomicUsize::new(0),
        }
    }

    fn compact_total(&self) -> usize {
        self.announce_bytes.load(Ordering::SeqCst) +
            self.fetch_request_bytes.load(Ordering::SeqCst) +
            self.fetch_response_bytes.load(Ordering::SeqCst)
    }
}

fn status(e: tari_comms::protocol::rpc::RpcStatus) -> AgcSyncError {
    AgcSyncError::Transport(e.to_string())
}

#[async_trait]
impl AgcSyncPeer for InProc {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        let r = self
            .service
            .get_agc_tip(self.mock.request_with_context(Default::default(), ()))
            .await
            .map_err(status)?
            .into_message();
        Ok(r.has_tip
            .then(|| (r.height, FixedHash::try_from(r.hash.as_slice()).unwrap())))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        let msg = AgcFindChainSplitRequest {
            points: points
                .into_iter()
                .map(|(height, h)| AgcChainPoint {
                    height,
                    hash: h.to_vec(),
                })
                .collect(),
        };
        let r = self
            .service
            .find_agc_chain_split(self.mock.request_with_context(Default::default(), msg))
            .await
            .map_err(status)?
            .into_message();
        Ok(r.found.then_some(r.fork_height))
    }

    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        let req = self
            .mock
            .request_with_context(Default::default(), AgcSyncHeadersRequest { start_height, count });
        let mut rx = self.service.sync_agc_headers(req).await.map_err(status)?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(status)?);
        }
        Ok(out)
    }

    /// The FULL path (method 4), unchanged: the baseline the compact path is measured against.
    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let req = self
            .mock
            .request_with_context(Default::default(), AgcSyncBlocksRequest { start_height, count });
        let mut rx = self.service.sync_agc_blocks(req).await.map_err(status)?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(status)?);
        }
        Ok(out)
    }
}

#[async_trait]
impl AgcCompactTransport for InProc {
    async fn compact_blocks(&self, start_height: u64, count: u64) -> Result<Vec<AgcCompactBlock>, AgcSyncError> {
        let req = self
            .mock
            .request_with_context(Default::default(), AgcSyncBlocksRequest { start_height, count });
        let mut rx = self
            .service
            .sync_agc_blocks_compact(req)
            .await
            .map_err(status)?
            .into_inner();
        // The same per-item take as `RpcAgcSyncPeer`'s (`accept_announcement`), so these tests run the client's checks.
        let (mut out, mut bytes) = (Vec::new(), 0u128);
        while let Some(item) = rx.recv().await {
            let m = item.map_err(status)?;
            self.announce_bytes
                .fetch_add(prost::Message::encoded_len(&m), Ordering::SeqCst);
            accept_announcement(&mut out, &mut bytes, count, &m.announcement)?;
        }
        Ok(out)
    }

    async fn fetch_payments(
        &self,
        height: u64,
        hash: FixedHash,
        request: &FetchByShortIds,
    ) -> Result<FetchedPayments, AgcSyncError> {
        self.fetch_calls.fetch_add(1, Ordering::SeqCst);
        let msg = fetch_request(height, hash, request.to_bytes().unwrap());
        self.fetch_request_bytes
            .fetch_add(prost::Message::encoded_len(&msg), Ordering::SeqCst);
        let r = self
            .service
            .fetch_agc_payments(self.mock.request_with_context(Default::default(), msg))
            .await
            .map_err(status)?
            .into_message();
        self.fetch_response_bytes
            .fetch_add(prost::Message::encoded_len(&r), Ordering::SeqCst);
        // The same take as `RpcAgcSyncPeer`'s (`decode_fetched`).
        decode_fetched(request, &r.payments)
    }
}

/// `ModelCheck` holds `Rc` counters and so is not `Send`; a pool a service shares across threads needs a check that is.
/// Same rules.
#[derive(Clone, Default)]
pub(super) struct SendCheck;

impl PaymentCheck for SendCheck {
    fn set_blocks_per_epoch(&mut self, _blocks_per_epoch: u64) {}

    fn check(
        &mut self,
        tx: &PaymentTransaction,
        _height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason> {
        if !roots
            .contains(&tx.root)
            .map_err(|e| RejectReason::Internal(e.to_string()))?
        {
            return Err(RejectReason::RootNotInWindow);
        }
        if nullifiers
            .contains(&tx.nullifier)
            .map_err(|e| RejectReason::Internal(e.to_string()))?
        {
            return Err(RejectReason::NullifierAlreadySpent);
        }
        Ok(())
    }

    /// Story 14.8a: the same rules for a two-input payment (the root, both nullifiers).
    fn check_two_input(
        &mut self,
        tx: &crate::validation::payment::TwoInputPayment,
        _height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason> {
        if !roots.contains(&tx.root).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::RootNotInWindow);
        }
        for nf in tx.nullifiers() {
            if nullifiers.contains(&nf).map_err(|e| RejectReason::Internal(e.to_string()))? {
                return Err(RejectReason::NullifierAlreadySpent);
            }
        }
        Ok(())
    }
}

pub(super) type Pool = Arc<Mutex<AgcMempool<SendCheck>>>;

/// `x` mines a block of `n` payments. Returns the receiver `y` (on the same chain, before the block), the block, and `y`'s
/// pool, to be filled by each test (`x`'s pool is dropped: the miner serves from its block).
pub(super) fn mined_block_of(n: u64) -> (AgcChainState<ModelCheck>, AgcBlock, Pool) {
    let (mut x, y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let mut px = AgcMempool::new(ModelCheck::default());
    for i in 1..=n {
        px.submit(payment(i, root), &x).unwrap();
    }
    let cb = CoinbaseOutput::new(small(700), tag(700)).unwrap();
    let t = build_template(&px, &mut x, &cb, 1_000).expect("template");
    assert_eq!(t.payments.len() as u64, n, "every payment fits the template");
    let mut header = header_for(&x, t.preview.note_root, t.preview.body_root);
    mine(&mut header, false);
    let block = AgcBlock {
        header,
        body: AgcBlockBody {
            coinbase: Some(cb),
            payments: t.payments.clone(),
            ..Default::default()
        },
    };
    x.apply_block(&block).expect("the miner applies its own block");
    (y, block, Arc::new(Mutex::new(AgcMempool::new(SendCheck))))
}

/// ⭐ Story 4.7: a service that knows its network (an announcement's ids are salted per block, so methods 5 and 6 need it).
fn new_service(driver: Option<Arc<dyn ChainModelDriver>>) -> AgcSyncRpcService {
    AgcSyncRpcService::new(driver).with_network(NET)
}

/// The announcement of the block at `height`, as the server serves it (its nonce is the server's, so a test that fetches asks the server for it).
async fn announced_at(server: &InProc, height: u64) -> AgcCompactBlock {
    server.compact_blocks(height, 1).await.expect("announced").remove(0)
}

/// A server holding `block`. It has no pool: the fetch answers from the named block alone (Story 22.17).
fn serving(block: &AgcBlock) -> InProc {
    let driver: Arc<dyn ChainModelDriver> = Arc::new(StubDriver {
        blocks: Mutex::new(vec![block.clone()]),
        ..Default::default()
    });
    InProc::new(new_service(Some(driver)))
}

// ---- the tests
// --------------------------------------------------------------------------------------------------------------

/// **[WIRE] byte savings.** The receiver's pool holds 38 of the block's 40 payments (95%): only the two it lacks are
/// fetched, and everything that crosses the wire is a small fraction of what method 4 sends for the identical block.
/// The rebuilt block is the full path's block, message for message, and applies.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_a_receiver_holding_most_payments_takes_a_block_in_a_fraction_of_the_bytes() {
    let (mut y, block, py) = mined_block_of(40);
    for p in &block.body.payments[..38] {
        py.lock().unwrap().submit(p.clone(), &y).unwrap();
    }
    let server = Arc::new(serving(&block));
    let height = block.header.height;

    let full = server.blocks(height, 1).await.expect("the full path");
    let full_bytes: usize = full.iter().map(prost::Message::encoded_len).sum();

    let peer = CompactSyncPeer::new(server.clone(), py, NET);
    let rebuilt = peer.blocks(height, 1).await.expect("the compact path");

    assert_eq!(
        rebuilt, full,
        "the compact path hands the synchronizer the very block the full path does"
    );
    assert_eq!(
        server.fetch_calls.load(Ordering::SeqCst),
        1,
        "one fetch round, for the two missing payments"
    );
    let compact_bytes = server.compact_total();
    assert!(
        full_bytes > 40 * crate::validation::payment::PAIR_WIRE_LEN,
        "the full block carries its 40 payments ({full_bytes} B)"
    );
    assert!(
        // Story 14.8: a payment is 751 B, not 6,920, so the block's fixed part (header, coinbase, lists, the two fetched payments) is a larger share and the
        // compact path saves about 9x here instead of 10x or more; "a fraction of the bytes" is asserted as under a fifth.
        compact_bytes * 5 < full_bytes,
        "compact {compact_bytes} B against full {full_bytes} B"
    );

    // The rebuilt block applies on the receiver's own state: relay moved bytes, state decides.
    let rebuilt_block = AgcBlock::try_from(rebuilt[0].clone()).expect("converts");
    y.apply_block(&rebuilt_block)
        .expect("the receiver applies the rebuilt block");
}

/// **Warm peer:** the pool holds every payment, so no fetch crosses the wire at all.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_a_warm_receiver_fetches_nothing() {
    let (y, block, py) = mined_block_of(12);
    for p in &block.body.payments {
        py.lock().unwrap().submit(p.clone(), &y).unwrap();
    }
    let server = Arc::new(serving(&block));
    let full = server.blocks(block.header.height, 1).await.unwrap();
    let rebuilt = CompactSyncPeer::new(server.clone(), py, NET)
        .blocks(block.header.height, 1)
        .await
        .unwrap();
    assert_eq!(rebuilt, full);
    assert_eq!(server.fetch_calls.load(Ordering::SeqCst), 0);
    assert_eq!(server.fetch_request_bytes.load(Ordering::SeqCst), 0);
}

/// **[WIRE] cold peer.** An EMPTY mempool: every payment is fetched, in one round, and the rebuilt block is byte for
/// byte the block `apply_block_bytes` takes from the full stream. Compact degrades to correct, never to wrong.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_a_cold_receiver_rebuilds_the_exact_block_by_fetching_every_payment() {
    let (mut y, block, py) = mined_block_of(8);
    let server = Arc::new(serving(&block));
    let height = block.header.height;
    let full = server.blocks(height, 1).await.unwrap();

    let rebuilt = CompactSyncPeer::new(server.clone(), py, NET)
        .blocks(height, 1)
        .await
        .expect("cold rebuild");
    assert_eq!(rebuilt, full);
    assert_eq!(
        server.fetch_calls.load(Ordering::SeqCst),
        1,
        "all the ids in one request"
    );

    let rebuilt_block = AgcBlock::try_from(rebuilt[0].clone()).unwrap();
    assert_eq!(
        rebuilt_block.to_bytes().unwrap(),
        block.to_bytes().unwrap(),
        "byte for byte the block that was mined"
    );
    y.apply_block(&rebuilt_block).expect("applies");
}

/// The fetch RPC's contract: the server never returns more than was asked for (an id it does not hold is absent), and
/// refuses an unknown height, a repeated id and the genesis. (A pool-only payment is the next test.)
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_the_fetch_rpc_answers_only_what_was_asked_and_refuses_what_it_should() {
    let (_y, block, _) = mined_block_of(4);
    let server = serving(&block);
    let height = block.header.height;
    let announce = announced_at(&server, height).await;
    let (ids, nonce) = (announce.short_ids.clone(), announce.nonce);

    let ask = FetchByShortIds {
        nonce,
        short_ids: vec![ids[1], [9; 8]],
    };
    let got = server.fetch_payments(height, block.hash_for_network(NET), &ask).await.unwrap();
    assert_eq!(got.found.len(), 1, "the id it does not hold is simply absent");
    assert_eq!(got.found[0].short_id(), block.body.payments[1].short_id());

    let msg = fetch_request(height + 5, block.hash_for_network(NET), ask.to_bytes().unwrap());
    let e = server
        .service
        .fetch_agc_payments(server.mock.request_with_context(Default::default(), msg))
        .await
        .unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotFound);

    let dup = FetchByShortIds {
        nonce,
        short_ids: vec![ids[0], ids[0]],
    };
    let msg = fetch_request(height, block.hash_for_network(NET), bincode::serialize(&dup).unwrap());
    let e = server
        .service
        .fetch_agc_payments(server.mock.request_with_context(Default::default(), msg))
        .await
        .unwrap_err();
    assert_eq!(
        e.as_status_code(),
        RpcStatusCode::BadRequest,
        "a repeated id is refused by name"
    );

    // The genesis is refused whatever is asked, an empty request included.
    for short_ids in [ask.short_ids.clone(), vec![]] {
        let msg = fetch_request(0, block.hash_for_network(NET), FetchByShortIds { nonce, short_ids }.to_bytes().unwrap());
        let e = server
            .service
            .fetch_agc_payments(server.mock.request_with_context(Default::default(), msg))
            .await
            .unwrap_err();
        assert_eq!(e.as_status_code(), RpcStatusCode::BadRequest, "genesis is not served");
    }

    // The ids name one block: a hash this node does not hold at `height` is NotFound, never another block's payments,
    // and a hash that is not 32 bytes is refused by name.
    let msg = fetch_request(height, FixedHash::from([7u8; 32]), ask.to_bytes().unwrap());
    let e = server
        .service
        .fetch_agc_payments(server.mock.request_with_context(Default::default(), msg))
        .await
        .unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotFound, "a block this node does not hold");
    let msg = AgcFetchPaymentsRequest {
        height,
        request: ask.to_bytes().unwrap(),
        block_hash: vec![1, 2, 3],
    };
    let e = server
        .service
        .fetch_agc_payments(server.mock.request_with_context(Default::default(), msg))
        .await
        .unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::BadRequest, "a malformed hash");
}

/// **A service with no chain model** (an empty driver slot): methods 5 and 6 answer `not_implemented`, like 1-4 (D-105).
#[tokio::test]
async fn story_4_5_a_service_without_a_chain_model_answers_not_implemented() {
    let svc = InProc::new(new_service(None));
    let req = svc.mock.request_with_context(Default::default(), AgcSyncBlocksRequest {
        start_height: 1,
        count: 1,
    });
    let e = svc.service.sync_agc_blocks_compact(req).await.err().expect("refused");
    assert_eq!(e.as_status_code(), RpcStatusCode::NotImplemented);
    let msg = fetch_request(
        1,
        FixedHash::zero(),
        FetchByShortIds { nonce: 0, short_ids: vec![[9; 8]] }.to_bytes().unwrap(),
    );
    let e = svc
        .service
        .fetch_agc_payments(svc.mock.request_with_context(Default::default(), msg))
        .await
        .unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotImplemented);
}

fn rules_flag_true() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn host_in(dir: &std::path::Path) -> Arc<ChainModelHost> {
    let host = ChainModelHost::start(NET, rules_flag_true(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    if host.tip().expect("tip").is_none() {
        host.apply_genesis().expect("genesis");
    }
    Arc::new(host)
}

/// **The synchronizer runs UNCHANGED over the compact peer**: a real host catches up to a real host through methods 2,
/// 3, 5 (the blocks) and the shared apply path, and ends where the full path ends. (Coinbase-only blocks: the host's
/// payment validator is the real one; payments are covered above.)
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_the_synchronizer_catches_up_through_the_compact_path_and_agrees_with_the_peer() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = AgcChainState::open_with(
        NET,
        rules_flag_true(),
        Box::new(MemAtomicStore::new()),
        ModelCheck::default(),
        randomx(),
    )
    .expect("open");
    twin.apply_genesis().expect("genesis");
    // Story 4.7: a round of at most `COMPACT_POLL_MAX_BLOCKS` blocks goes compact (a longer catch-up stays on method 4), so the chain is that long.
    let blocks = extend(&mut twin, crate::base_node::sync::agc_sync::COMPACT_POLL_MAX_BLOCKS, 10);
    let a = host_in(da.path());
    for b in &blocks {
        a.apply_block_bytes(b.to_bytes().unwrap()).expect("a applies");
    }
    let b = host_in(db_.path());
    let server = Arc::new(InProc::new(new_service(Some(
        a.clone() as Arc<dyn ChainModelDriver>
    ))));
    let pool: Pool = Arc::new(Mutex::new(AgcMempool::new(SendCheck)));
    let peer = CompactSyncPeer::new(server.clone(), pool, NET);

    let out = AgcSynchronizer::new(b.clone() as Arc<dyn ChainModelDriver>)
        .sync_with(&peer)
        .await
        .expect("the sync runs");
    assert_eq!(out.blocks_applied, crate::base_node::sync::agc_sync::COMPACT_POLL_MAX_BLOCKS);
    assert_eq!(out.tip, a.tip().unwrap().unwrap(), "the same tip as the peer");
    assert!(
        server.announce_bytes.load(Ordering::SeqCst) > 0,
        "the blocks came as announcements"
    );
    for h in 1..=crate::base_node::sync::agc_sync::COMPACT_POLL_MAX_BLOCKS {
        assert_eq!(
            b.block_bytes_at(h).unwrap(),
            a.block_bytes_at(h).unwrap(),
            "block {h} is kept byte for byte"
        );
    }
}

/// A server whose fetch answers nothing for ids its own announcement named cannot back that announcement: the peer's
/// fault, never a panic and never an applied block.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_a_server_that_cannot_back_its_announcement_is_the_peers_fault() {
    let (_y, block, py) = mined_block_of(3);
    // The server's block holds payments; the receiver's pool is empty and the server then lacks one of its own block's
    // payments: simulated by a transport whose fetch answers with nothing.
    struct Mute(InProc);
    #[async_trait]
    impl AgcSyncPeer for Mute {
        async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
            self.0.tip().await
        }

        async fn find_split(&self, p: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
            self.0.find_split(p).await
        }

        async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
            self.0.headers(s, c).await
        }

        async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
            self.0.blocks(s, c).await
        }
    }
    #[async_trait]
    impl AgcCompactTransport for Mute {
        async fn compact_blocks(&self, s: u64, c: u64) -> Result<Vec<AgcCompactBlock>, AgcSyncError> {
            self.0.compact_blocks(s, c).await
        }

        async fn fetch_payments(
            &self,
            _h: u64,
            _x: FixedHash,
            _r: &FetchByShortIds,
        ) -> Result<FetchedPayments, AgcSyncError> {
            Ok(FetchedPayments { found: Vec::new() })
        }
    }
    let server = Arc::new(Mute(serving(&block)));
    let e = CompactSyncPeer::new(server, py, NET)
        .blocks(block.header.height, 1)
        .await
        .unwrap_err();
    assert!(matches!(e, AgcSyncError::PeerFault(_)), "{e:?}");
}

/// Story 22.17 (D-836): the id of a payment that is in no block gets nothing from the fetch RPC, and an empty request is answered empty. (That a node whose
/// POOL holds it also answers nothing is `a_fetch_serves_only_the_named_blocks_payments_never_the_pool`.)
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_an_id_in_no_block_is_not_served_by_the_fetch_rpc() {
    let (y, block, _) = mined_block_of(3);
    let stray = payment(99, root_now(&y));
    let server = serving(&block);
    let announce = announced_at(&server, block.header.height).await;
    let stray_id = salted_short_id(NET, &announce.key(NET), &stray.transaction_id_for_network(NET).unwrap());
    let ask = FetchByShortIds {
        nonce: announce.nonce,
        short_ids: vec![stray_id],
    };
    let got = server.fetch_payments(block.header.height, block.hash_for_network(NET), &ask).await.unwrap();
    assert!(got.found.is_empty());
    let none = server
        .fetch_payments(block.header.height, block.hash_for_network(NET), &FetchByShortIds {
            nonce: announce.nonce,
            short_ids: vec![],
        })
        .await
        .unwrap();
    assert!(none.found.is_empty());
}

/// The cache is keyed by height AND hash: when the block at a height is swapped, a fetch for the OLD block is NotFound
/// (never answered from the cache), and a fetch for the new block answers from the new block only.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_a_swapped_block_at_the_same_height_is_not_served_from_the_cache() {
    let (_y, a, _) = mined_block_of(4);
    let (_y2, b, _) = mined_block_of(6);
    assert_eq!(a.header.height, b.header.height);
    assert_ne!(a.hash_for_network(NET), b.hash_for_network(NET));
    let driver = Arc::new(StubDriver {
        blocks: Mutex::new(vec![a.clone()]),
        ..Default::default()
    });
    let server = InProc::new(new_service(
        Some(driver.clone() as Arc<dyn ChainModelDriver>),
    ));
    let height = a.header.height;
    let ann_a = announced_at(&server, height).await;
    let ask_a = FetchByShortIds {
        nonce: ann_a.nonce,
        short_ids: vec![ann_a.short_ids[0]],
    };
    let first = server.fetch_payments(height, a.hash_for_network(NET), &ask_a).await.unwrap();
    assert_eq!(first.found.len(), 1);
    assert_eq!(first.found[0].short_id(), a.body.payments[0].short_id());
    *driver.blocks.lock().unwrap() = vec![b.clone()];
    let stale = server
        .fetch_payments(height, a.hash_for_network(NET), &ask_a)
        .await
        .unwrap_err();
    assert!(
        matches!(stale, AgcSyncError::Transport(ref m) if m.contains("does not hold")),
        "the cached block A is not served once A is gone: {stale:?}"
    );
    let ann_b = announced_at(&server, height).await;
    let ask_b = FetchByShortIds {
        nonce: ann_b.nonce,
        short_ids: ann_b.short_ids.clone(),
    };
    let second = server.fetch_payments(height, b.hash_for_network(NET), &ask_b).await.unwrap();
    let in_b: Vec<_> = b.body.payments.iter().map(PaymentTransaction::short_id).collect();
    assert_eq!(second.found.len(), b.body.payments.len(), "answered from the new block");
    assert!(
        second.found.iter().all(|p| in_b.contains(&p.short_id())),
        "nothing from the cached block A"
    );
}

/// Method 6 reads the hash, then the bytes, then the hash again: a reorg between the two reads is refused (NotFound, which
/// the requester sees as `Transport`), so another block's payments are never served or cached under the announced hash.
/// And an empty request is answered only for a block this node holds.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_a_reorg_while_the_server_reads_the_block_is_refused() {
    let (_y, a, _) = mined_block_of(4);
    let (_y2, b, _) = mined_block_of(6);
    assert_eq!(a.header.height, b.header.height);
    let driver = Arc::new(StubDriver {
        blocks: Mutex::new(vec![a.clone()]),
        swap_on_read: Mutex::new(Some(vec![b.clone()])),
    });
    let server = InProc::new(new_service(
        Some(driver.clone() as Arc<dyn ChainModelDriver>),
    ));
    let height = a.header.height;
    let ask = FetchByShortIds {
        nonce: 0,
        short_ids: vec![[1; 8]],
    };
    let e = server
        .fetch_payments(height, a.hash_for_network(NET), &ask)
        .await
        .unwrap_err();
    assert!(
        matches!(e, AgcSyncError::Transport(ref m) if m.contains("changed while it was read")),
        "a block read across a reorg is not served: {e:?}"
    );
    let empty = FetchByShortIds { nonce: 0, short_ids: Vec::new() };
    let e = server
        .fetch_payments(height, a.hash_for_network(NET), &empty)
        .await
        .unwrap_err();
    assert!(
        matches!(e, AgcSyncError::Transport(ref m) if m.contains("does not hold")),
        "an empty request for a block this node no longer holds is refused: {e:?}"
    );
    let ann_b = announced_at(&server, height).await;
    let ask_b = FetchByShortIds {
        nonce: ann_b.nonce,
        short_ids: vec![ann_b.short_ids[0]],
    };
    let got = server.fetch_payments(height, b.hash_for_network(NET), &ask_b).await.unwrap();
    assert_eq!(got.found.len(), 1, "the block now held is read fresh");
    assert_eq!(got.found[0].short_id(), b.body.payments[0].short_id());
}

/// Method 5 obeys the response budget exactly as method 4 does: it stops after the block that crossed it.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_the_compact_stream_stops_at_the_response_budget() {
    let (_x, _y, blocks) = two_states_sharing(4);
    let driver: Arc<dyn ChainModelDriver> = Arc::new(StubDriver {
        blocks: Mutex::new(blocks),
        ..Default::default()
    });
    let ask = |svc: &InProc| {
        svc.mock.request_with_context(Default::default(), AgcSyncBlocksRequest {
            start_height: 1,
            count: 3,
        })
    };
    let full = InProc::new(new_service(Some(driver.clone())));
    let mut rx = full
        .service
        .sync_agc_blocks_compact(ask(&full))
        .await
        .unwrap()
        .into_inner();
    let mut n = 0;
    while let Some(m) = rx.recv().await {
        m.unwrap();
        n += 1;
    }
    assert_eq!(n, 3);
    let tight = InProc::new(new_service(Some(driver)).with_response_budget(1));
    let mut rx = tight
        .service
        .sync_agc_blocks_compact(ask(&tight))
        .await
        .unwrap()
        .into_inner();
    let mut n = 0;
    while let Some(m) = rx.recv().await {
        m.unwrap();
        n += 1;
    }
    assert_eq!(n, 1, "one block, the one that crossed the budget");
}

/// What the client refuses from a peer: an out-of-sequence announcement, a stream longer than asked, an unrequested or
/// repeated payment. Each is the peer's fault.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_the_client_refuses_out_of_sequence_overlong_and_unrequested() {
    #[derive(Clone, Copy)]
    enum Mode {
        Shifted,
        Long,
    }
    struct Tamper(InProc, Mode);
    #[async_trait]
    impl AgcSyncPeer for Tamper {
        async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
            self.0.tip().await
        }

        async fn find_split(&self, p: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
            self.0.find_split(p).await
        }

        async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
            self.0.headers(s, c).await
        }

        async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
            self.0.blocks(s, c).await
        }
    }
    #[async_trait]
    impl AgcCompactTransport for Tamper {
        async fn compact_blocks(&self, s: u64, c: u64) -> Result<Vec<AgcCompactBlock>, AgcSyncError> {
            match self.1 {
                Mode::Shifted => self.0.compact_blocks(s + 1, c).await,
                Mode::Long => self.0.compact_blocks(s, c + 1).await,
            }
        }

        async fn fetch_payments(
            &self,
            h: u64,
            x: FixedHash,
            r: &FetchByShortIds,
        ) -> Result<FetchedPayments, AgcSyncError> {
            self.0.fetch_payments(h, x, r).await
        }
    }
    let (_x, _y, blocks) = two_states_sharing(4);
    let pool: Pool = Arc::new(Mutex::new(AgcMempool::new(SendCheck)));
    for mode in [Mode::Shifted, Mode::Long] {
        let driver: Arc<dyn ChainModelDriver> = Arc::new(StubDriver {
            blocks: Mutex::new(blocks.clone()),
            ..Default::default()
        });
        let peer = Arc::new(Tamper(InProc::new(new_service(Some(driver))), mode));
        let e = CompactSyncPeer::new(peer, pool.clone(), NET)
            .blocks(1, 2)
            .await
            .unwrap_err();
        assert!(matches!(e, AgcSyncError::PeerFault(_)), "{e:?}");
    }
    // count == 0 asks nothing.
    let driver: Arc<dyn ChainModelDriver> = Arc::new(StubDriver {
        blocks: Mutex::new(blocks),
        ..Default::default()
    });
    let honest = Arc::new(InProc::new(new_service(Some(driver))));
    assert!(CompactSyncPeer::new(honest, pool, NET)
        .blocks(1, 0)
        .await
        .unwrap()
        .is_empty());
    // (The fetch answer's other rules, a payment nobody asked for, a repeat, the wrong shape and the budget, are `RebuildPlan::take`'s: `story_4_7.rs`.)
}

/// A transport for the fault-class tests: the real server in process, which can swap the server's block right after
/// announcing it (a reorg between methods 5 and 6), or fail every fetch as a dropped link would.
struct Faulty {
    inner: InProc,
    reorg_to: Option<(Arc<StubDriver>, AgcBlock)>,
    broken_fetch: bool,
}

#[async_trait]
impl AgcSyncPeer for Faulty {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }

    async fn find_split(&self, p: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(p).await
    }

    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(s, c).await
    }

    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
}

#[async_trait]
impl AgcCompactTransport for Faulty {
    async fn compact_blocks(&self, s: u64, c: u64) -> Result<Vec<AgcCompactBlock>, AgcSyncError> {
        let out = self.inner.compact_blocks(s, c).await?;
        if let Some((driver, then)) = &self.reorg_to {
            *driver.blocks.lock().unwrap() = vec![then.clone()];
        }
        Ok(out)
    }

    async fn fetch_payments(
        &self,
        h: u64,
        x: FixedHash,
        r: &FetchByShortIds,
    ) -> Result<FetchedPayments, AgcSyncError> {
        if self.broken_fetch {
            return Err(AgcSyncError::Transport("the link dropped".into()));
        }
        self.inner.fetch_payments(h, x, r).await
    }
}

/// **Whose fault, when the fetch fails for a reason that is not the peer's.** (1) The server reorged between the
/// announcement and the fetch: the fetch names the announced block's hash, the server answers NotFound, and the
/// receiver reports a transport failure, never `PeerFault`. (2) The link drops during the fetch: `Transport`, whatever
/// `rebuild_block` made of it.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_a_reorg_or_a_dropped_link_during_the_fetch_is_not_the_peers_fault() {
    let (_y, a, pool) = mined_block_of(3);
    let (_y2, b, _) = mined_block_of(4);
    assert_eq!(a.header.height, b.header.height);
    assert_ne!(a.hash_for_network(NET), b.hash_for_network(NET));

    let driver = Arc::new(StubDriver {
        blocks: Mutex::new(vec![a.clone()]),
        ..Default::default()
    });
    let reorging = Arc::new(Faulty {
        inner: InProc::new(new_service(Some(
            driver.clone() as Arc<dyn ChainModelDriver>
        ))),
        reorg_to: Some((driver, b)),
        broken_fetch: false,
    });
    let e = CompactSyncPeer::new(reorging.clone(), pool.clone(), NET)
        .blocks(a.header.height, 1)
        .await
        .unwrap_err();
    assert!(
        matches!(e, AgcSyncError::Transport(ref m) if m.contains("does not hold")),
        "a server that reorged away is not at fault: {e:?}"
    );
    assert_eq!(reorging.inner.fetch_calls.load(Ordering::SeqCst), 1, "the fetch was made");

    let broken = Arc::new(Faulty {
        inner: serving(&a),
        reorg_to: None,
        broken_fetch: true,
    });
    let e = CompactSyncPeer::new(broken, pool, NET)
        .blocks(a.header.height, 1)
        .await
        .unwrap_err();
    assert!(
        matches!(e, AgcSyncError::Transport(ref m) if m.contains("the link dropped")),
        "a dropped link is a transport failure: {e:?}"
    );
}

/// The client's per-item checks, the ones `RpcAgcSyncPeer` runs on the real wire: an announcement past the count asked
/// for, or one that does not decode, is the peer's fault; past this node's byte cap is `OverOurCap`; a fetch answer
/// with more payments than were asked for is refused BEFORE any is decoded, and one that does not decode is the peer's
/// fault.
#[tokio::test(flavor = "multi_thread")]
async fn story_4_5_the_client_takes_announcements_and_fetch_answers_by_the_rules() {
    let (y, block, _) = mined_block_of(2);
    let raw = AgcCompactBlock::from_block(&block, NET, 0).unwrap().to_bytes().unwrap();

    let (mut out, mut bytes) = (Vec::new(), 0u128);
    accept_announcement(&mut out, &mut bytes, 1, &raw).expect("the one asked for");
    assert_eq!(out.len(), 1);
    assert!(matches!(
        accept_announcement(&mut out, &mut bytes, 1, &raw),
        Err(AgcSyncError::PeerFault(_))
    ));
    assert_eq!(out.len(), 1, "the extra one is not taken");
    let (mut out, mut bytes) = (Vec::new(), 0u128);
    assert!(matches!(
        accept_announcement(&mut out, &mut bytes, 2, &[1, 2, 3]),
        Err(AgcSyncError::PeerFault(_))
    ));
    let (mut out, mut bytes) = (Vec::new(), u128::from(u64::MAX));
    assert!(matches!(
        accept_announcement(&mut out, &mut bytes, 2, &raw),
        Err(AgcSyncError::OverOurCap(_))
    ));
    assert!(out.is_empty(), "nothing past the cap is decoded or kept");

    let p = payment(1, root_now(&y));
    let ask = FetchByShortIds {
        nonce: 0,
        short_ids: vec![[1; 8]],
    };
    let wire = p.to_wire_bytes().unwrap();
    assert_eq!(decode_fetched(&ask, &[wire.clone()]).unwrap().found.len(), 1);
    // Two undecodable entries for one id: refused for the count, before decoding.
    assert!(matches!(
        decode_fetched(&ask, &[vec![0], vec![0]]),
        Err(AgcSyncError::PeerFault(ref m)) if m.contains("more payments")
    ));
    assert!(matches!(
        decode_fetched(&ask, &[vec![0]]),
        Err(AgcSyncError::PeerFault(ref m)) if m.contains("does not decode")
    ));
}
