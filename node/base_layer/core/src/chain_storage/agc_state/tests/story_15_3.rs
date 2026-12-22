// Copyright 2026. The AggoraCoin Project
//
// Story 15.3 (DW-633, I-10): **serving history to a fresh node has a budget charged by work.** One node-wide allowance of bytes read and of open streams,
// whoever asks and under however many node ids (`ServingBudget`, `push_slots.rs`). Every node here is a REAL `ChainModelHost` over LMDB behind a driver that
// COUNTS the bytes it hands out, and the peer is the REAL `AgcSyncRpcService` called in process, with a virtual clock (no test sleeps for time).
use std::{
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc,
        Mutex,
        OnceLock,
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use tari_comms::{
    peer_manager::NodeId,
    protocol::rpc::{mock::RpcRequestMock, RpcStatus, RpcStatusCode},
};
use tari_utilities::ByteArray;

use super::*;
use crate::{
    agc_service::{
        ban_policy::{BanPolicy, FaultClass},
        FetchByShortIds,
    },
    base_node::sync::agc_sync::{
        decode_work,
        fetch_request,
        AgcSyncError,
        AgcSyncPeer,
        AgcSyncRpcService,
        AgcSyncService,
        AgcSynchronizer,
        AgcTipClaim,
        ServingBudget,
        ServingRefusal,
        DECODE_WEIGHT,
        MAX_CONCURRENT_STREAMS,
        MAX_STREAMS_PER_ADDRESS,
        SERVING_WINDOW,
        SERVING_WINDOW_BYTES,
    },
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{
            ChainModelDriver,
            DriverError,
            DriverHealth,
            DrivenBlock,
            DrivenForkChoice,
            DrivenReorg,
            DrivenTemplate,
            DrivenTip,
        },
    },
    proto,
    proto::base_node::{AgcChainPoint, AgcFindChainSplitRequest, AgcSyncBlocksRequest, AgcSyncHeadersRequest},
    test_helpers::create_peer_manager,
};

fn rules_here() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn state_here() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules_here(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn host_in(dir: &std::path::Path) -> Arc<ChainModelHost> {
    let host = ChainModelHost::start(NET, rules_here(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())
        .expect("start");
    if host.tip().expect("tip").is_none() {
        host.apply_genesis().expect("genesis");
    }
    Arc::new(host)
}

fn apply_all(h: &ChainModelHost, blocks: &[AgcBlock]) {
    for b in blocks {
        h.apply_block_bytes(b.to_bytes().unwrap()).expect("the host applies a valid block");
    }
}

fn node(b: u16) -> NodeId {
    let mut raw = vec![0u8; NodeId::byte_size()];
    raw[0] = (b >> 8) as u8;
    raw[1] = b as u8;
    raw[2] = 0xA5;
    NodeId::try_from(&raw[..]).expect("a node id")
}

/// A driver over a real host that COUNTS the bytes it hands to the service (a block read, or a header read at its cost), and can report a pruning floor.
struct Counting {
    inner: Arc<ChainModelHost>,
    read: AtomicU64,
    largest: AtomicU64,
    calls: AtomicUsize,
    floor: Option<u64>,
}

impl Counting {
    fn new(inner: &Arc<ChainModelHost>) -> Arc<Self> {
        Arc::new(Self { inner: inner.clone(), read: AtomicU64::new(0), largest: AtomicU64::new(0), calls: AtomicUsize::new(0), floor: None })
    }

    fn with_floor(inner: &Arc<ChainModelHost>, floor: u64) -> Arc<Self> {
        Arc::new(Self { inner: inner.clone(), read: AtomicU64::new(0), largest: AtomicU64::new(0), calls: AtomicUsize::new(0), floor: Some(floor) })
    }

    fn read(&self) -> u64 {
        self.read.load(Ordering::SeqCst)
    }

    fn note(&self, n: u64) {
        self.read.fetch_add(n, Ordering::SeqCst);
        self.largest.fetch_max(n, Ordering::SeqCst);
        self.calls.fetch_add(1, Ordering::SeqCst);
    }
}

impl ChainModelDriver for Counting {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        ChainModelDriver::tip(&*self.inner)
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        ChainModelDriver::apply_genesis(&*self.inner)
    }

    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        ChainModelDriver::apply_block_bytes(&*self.inner, bytes)
    }

    fn choose_fork_bytes(&self, f: u64, b: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        ChainModelDriver::choose_fork_bytes(&*self.inner, f, b)
    }

    fn reorg_or_restore_bytes(&self, f: u64, n: Vec<Vec<u8>>, o: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        ChainModelDriver::reorg_or_restore_bytes(&*self.inner, f, n, o)
    }

    fn build_template(&self, c: Vec<u8>, h: usize) -> Result<DrivenTemplate, DriverError> {
        ChainModelDriver::build_template(&*self.inner, c, h)
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        ChainModelDriver::health(&*self.inner)
    }

    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        ChainModelDriver::tip_claim(&*self.inner)
    }

    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        ChainModelDriver::hash_at(&*self.inner, height)
    }

    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        let b = ChainModelDriver::block_bytes_at(&*self.inner, height)?;
        if let Some(b) = &b {
            self.note(b.len() as u64);
        }
        Ok(b)
    }

    fn header_bytes_at(&self, height: u64) -> Result<Option<(Vec<u8>, u64)>, DriverError> {
        let h = ChainModelDriver::header_bytes_at(&*self.inner, height)?;
        if let Some((_, cost)) = &h {
            self.note(*cost);
        }
        Ok(h)
    }

    fn pruning_floor(&self) -> Result<Option<u64>, DriverError> {
        Ok(self.floor)
    }

    fn ban_policy(&self) -> Option<Arc<BanPolicy>> {
        ChainModelDriver::ban_policy(&*self.inner)
    }
}

/// A virtual clock the tests move by hand.
#[derive(Clone)]
struct Clock {
    t0: Instant,
    offset: Arc<Mutex<Duration>>,
}

impl Clock {
    fn new() -> Self {
        Self { t0: Instant::now(), offset: Arc::new(Mutex::new(Duration::ZERO)) }
    }

    fn now(&self) -> Instant {
        self.t0 + *self.offset.lock().unwrap()
    }

    fn advance(&self, d: Duration) {
        *self.offset.lock().unwrap() += d;
    }

    fn as_fn(&self) -> Arc<dyn Fn() -> Instant + Send + Sync> {
        let c = self.clone();
        Arc::new(move || c.now())
    }
}

/// Story 4.7 (mechanical, the nonce only): the relay secret `serve` keeps, so a test can name the nonce a block is announced under (`nonce_seed`).
const RELAY_SECRET: u64 = 0x15_03;

/// The real service over `driver`, with a serving budget of `bytes` a minute on `clock` and `streams` places.
fn serve(driver: &Arc<Counting>, clock: &Clock, bytes: u64, streams: usize) -> (AgcSyncRpcService, RpcRequestMock) {
    let service = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>))
        .with_network(NET)
        .with_relay_secret(RELAY_SECRET)
        .with_serving_clock(clock.as_fn())
        .with_serving_budget(SERVING_WINDOW, bytes, streams); // BUDGET-CALL
    (service, RpcRequestMock::new(create_peer_manager()))
}

/// An archive of `n` empty blocks (each about the same few hundred bytes) and its twin's blocks.
fn archive(n: u64, dir: &std::path::Path) -> Arc<ChainModelHost> {
    let mut twin = state_here();
    let blocks = extend(&mut twin, n, 10);
    let host = host_in(dir);
    apply_all(&host, &blocks);
    host
}

async fn drain<T>(mut rx: tokio::sync::mpsc::Receiver<Result<T, RpcStatus>>) -> (usize, Option<RpcStatus>) {
    let mut n = 0;
    while let Some(item) = rx.recv().await {
        match item {
            Ok(_) => n += 1,
            Err(e) => return (n, Some(e)),
        }
    }
    (n, None)
}

/// One peer reads every path as far as the per-peer rules let it: headers, blocks, compact blocks, and a fetch of a block it names.
async fn read_everything(service: &AgcSyncRpcService, mock: &RpcRequestMock, peer: u16, tip: u64, tip_hash: FixedHash) {
    let who = node(peer);
    let count = tip;
    if let Ok(s) = service.sync_agc_headers(mock.request_with_context(who.clone(), AgcSyncHeadersRequest { start_height: 1, count })).await {
        let _ = drain(s.into_inner()).await;
    }
    if let Ok(s) = service.sync_agc_blocks(mock.request_with_context(who.clone(), AgcSyncBlocksRequest { start_height: 1, count })).await {
        let _ = drain(s.into_inner()).await;
    }
    if let Ok(s) = service.sync_agc_blocks_compact(mock.request_with_context(who.clone(), AgcSyncBlocksRequest { start_height: 1, count })).await {
        let _ = drain(s.into_inner()).await;
    }
    let ask = FetchByShortIds { nonce: 0, short_ids: vec![[7; 8]] }.to_bytes().unwrap();
    let _ = service.fetch_agc_payments(mock.request_with_context(who, fetch_request(tip, tip_hash, ask))).await;
}

/// ⭐ **T1: many node ids cannot raise an archive's cost past its budget.** 64 distinct ids each read every path as far as the per-peer rules allow. Before
/// the budget each id had its own session and its own header window, so the archive read 64 times what one id could make it read; now they draw on one bucket.
#[tokio::test]
async fn story_15_3_many_node_ids_cannot_raise_an_archives_cost_past_its_budget() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(300, dir.path());
    let block = host.block_bytes_at(1).unwrap().unwrap().len() as u64;
    let tip = host.tip().unwrap().unwrap();
    let driver = Counting::new(&host);
    let clock = Clock::new();
    // A budget of twenty blocks, against 300 blocks that four paths each want, from 64 ids: the one-id read below is what a single peer is allowed.
    let budget = 20 * block;
    let (service, mock) = serve(&driver, &clock, budget, MAX_CONCURRENT_STREAMS);
    for peer in 0..64u16 {
        read_everything(&service, &mock, peer, tip.height, tip.hash).await;
    }
    let total = driver.read();
    let overshoot_bound = MAX_CONCURRENT_STREAMS as u64 * driver.largest.load(Ordering::SeqCst);
    eprintln!("64 ids: the service read {total} B; budget {budget} B; overshoot bound {overshoot_bound} B; one block {block} B");
    assert!(total > 0, "something was served");
    assert!(total <= budget + overshoot_bound, "the archive read {total} B for 64 ids; budget {budget} B + overshoot {overshoot_bound} B");
}

/// One id, the same paths, no budget: what a single id may make the archive read today (the per-peer figure of the red run).
#[tokio::test]
async fn story_15_3_one_id_alone_reads_more_than_the_budget_without_one() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(300, dir.path());
    let tip = host.tip().unwrap().unwrap();
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let (service, mock) = serve(&driver, &clock, u64::MAX, MAX_CONCURRENT_STREAMS);
    read_everything(&service, &mock, 1, tip.height, tip.hash).await;
    let one = driver.read();
    eprintln!("one id, unlimited budget: {one} B");
    assert!(one > 20 * host.block_bytes_at(1).unwrap().unwrap().len() as u64, "the unmetered path is today's behaviour: one id reads whole ranges");
}

// ---- the honest fresh node -----------------------------------------------------------------------------------------------------

/// A fresh node's view of the archive: the real service called in process, as one fixed node id.
struct ServedPeer<'a> {
    service: &'a AgcSyncRpcService,
    mock: RpcRequestMock,
    who: NodeId,
    streams: AtomicUsize,
    retry_later: AtomicUsize,
}

impl<'a> ServedPeer<'a> {
    fn new(service: &'a AgcSyncRpcService, who: NodeId) -> Self {
        Self { service, mock: RpcRequestMock::new(create_peer_manager()), who, streams: AtomicUsize::new(0), retry_later: AtomicUsize::new(0) }
    }

    fn seen(&self, e: RpcStatus) -> AgcSyncError {
        let err = AgcSyncError::from(e);
        if matches!(&err, AgcSyncError::Transport(t) if t.contains("retry later")) {
            self.retry_later.fetch_add(1, Ordering::SeqCst);
        }
        err
    }
}

#[async_trait]
impl AgcSyncPeer for ServedPeer<'_> {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let r = self.service.get_agc_tip(self.mock.request_with_context(self.who.clone(), ())).await.map_err(|e| self.seen(e))?.into_message();
        if !r.has_tip {
            return Ok(None);
        }
        let work = decode_work(&r.claimed_work).map_err(AgcSyncError::PeerFault)?;
        Ok(Some(AgcTipClaim { height: r.height, hash: FixedHash::try_from(r.hash.as_slice()).unwrap(), work, pruned_below: None, floor_advertised: r.floor_advertised }))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        let msg = AgcFindChainSplitRequest { points: points.into_iter().map(|(height, h)| AgcChainPoint { height, hash: h.to_vec() }).collect() };
        let r = self.service.find_agc_chain_split(self.mock.request_with_context(self.who.clone(), msg)).await.map_err(|e| self.seen(e))?.into_message();
        Ok(r.found.then_some(r.fork_height))
    }

    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.streams.fetch_add(1, Ordering::SeqCst);
        let req = self.mock.request_with_context(self.who.clone(), AgcSyncHeadersRequest { start_height, count });
        let mut rx = self.service.sync_agc_headers(req).await.map_err(|e| self.seen(e))?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(|e| self.seen(e))?);
        }
        Ok(out)
    }

    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.streams.fetch_add(1, Ordering::SeqCst);
        let req = self.mock.request_with_context(self.who.clone(), AgcSyncBlocksRequest { start_height, count });
        let mut rx = self.service.sync_agc_blocks(req).await.map_err(|e| self.seen(e))?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(|e| self.seen(e))?);
        }
        Ok(out)
    }
}

/// What one honest catch-up cost, for the record.
struct CatchUp {
    read: u64,
    streams: usize,
    retry_later: usize,
    virtual_time: Duration,
    runs: usize,
}

/// A fresh node syncs `n` blocks from genesis through the service under `budget` bytes a window, asking again (a minute later, by the virtual clock) after
/// every `retry later`, until it holds the archive's tip.
async fn honest_catch_up(archive_host: &Arc<ChainModelHost>, n: u64, budget_of: impl Fn(u64, u64) -> u64) -> CatchUp {
    let db_ = tempfile::tempdir().unwrap();
    let total = (1..=n).map(|h| archive_host.block_bytes_at(h).unwrap().unwrap().len() as u64).sum::<u64>();
    let fresh = host_in(db_.path());
    let driver = Counting::new(archive_host);
    let clock = Clock::new();
    let (service, _) = serve(&driver, &clock, budget_of(total, total / n), MAX_CONCURRENT_STREAMS);
    let peer = ServedPeer::new(&service, node(500));
    let sync = AgcSynchronizer::new(fresh.clone() as Arc<dyn ChainModelDriver>);
    let mut runs = 0;
    loop {
        runs += 1;
        assert!(runs < 2_000, "the honest fresh node never finished");
        match sync.sync_with(&peer).await {
            Ok(_) if fresh.tip().unwrap() == archive_host.tip().unwrap() => break,
            Ok(_) => clock.advance(SERVING_WINDOW),
            Err(AgcSyncError::Transport(t)) if t.contains("retry later") => {
                if runs % 20 == 0 {
                    eprintln!("run {runs}: tip {:?}, read {}", fresh.tip().unwrap().map(|t| t.height), driver.read());
                }
                clock.advance(SERVING_WINDOW)
            },
            Err(e) => panic!("an honest catch-up met a fault: {e:?}"),
        }
    }
    assert_eq!(fresh.tip().unwrap(), archive_host.tip().unwrap(), "every block applied");
    for h in [1, n / 2, n] {
        assert_eq!(fresh.hash_at(h).unwrap(), archive_host.hash_at(h).unwrap());
    }
    CatchUp {
        read: driver.read(),
        streams: peer.streams.load(Ordering::SeqCst),
        retry_later: peer.retry_later.load(Ordering::SeqCst),
        virtual_time: clock.now() - clock.t0,
        runs,
    }
}

/// **T4a: an honest fresh node syncing 2,000 blocks from genesis completes**, under the default budget and under one cut to 1.1 rounds (see below) where the
/// whole sync reads, where it is told `retry later` between streams and resumes from where it stopped. The figures print for the spec's record.
#[tokio::test]
async fn story_15_3_an_honest_fresh_node_syncs_from_genesis_under_the_default_budget_and_one_cut_to_a_round() {
    let n: u64 = std::env::var("AGC_15_3_N").ok().and_then(|v| v.parse().ok()).unwrap_or(2_000);
    let da = tempfile::tempdir().unwrap();
    let archive_host = archive(n, da.path());
    let default = honest_catch_up(&archive_host, n, |_, _| SERVING_WINDOW_BYTES).await;
    eprintln!(
        "DEFAULT budget {SERVING_WINDOW_BYTES} B/min: read {} B, {} streams, {} retry later, {} s virtual, {} sync runs",
        default.read,
        default.streams,
        default.retry_later,
        default.virtual_time.as_secs(),
        default.runs
    );
    assert_eq!(default.retry_later, 0, "the default budget is never met by an honest sync of this size");
    assert_eq!(default.virtual_time, Duration::ZERO);
    // ⚠️ The cut budget cannot be a literal tenth: a round of the sync fetches ALL of its (at most `MAX_BRANCH_LEN`) headers, then all of its blocks, before it
    // applies anything, and a `retry later` in the middle ends the round with that work thrown away (the client has no wait). So a window must hold one whole round:
    // the headers' reads (a header is read out of its block) plus the blocks' reads of `MAX_BRANCH_LEN` blocks. The cut budget is 1.1 times that, which is about
    // 40 % of what the whole 2,000-block sync reads here, so it is crossed in every round after the first (recorded as DW-946 for 15.4).
    let round = |block: u64| 2 * crate::chain_storage::agc_state::MAX_BRANCH_LEN * block;
    let tenth = honest_catch_up(&archive_host, n, |_, block| round(block) * 11 / 10).await;
    eprintln!(
        "CUT to 1.1 rounds ({} B read by the default run): read {} B, {} streams, {} retry later, {} s virtual, {} sync runs",
        default.read,
        tenth.read,
        tenth.streams,
        tenth.retry_later,
        tenth.virtual_time.as_secs(),
        tenth.runs
    );
    assert!(tenth.retry_later > 0, "the cut budget bites");
    assert!(tenth.virtual_time > Duration::ZERO, "and slows the sync, never stops it");
}

// ---- the matrix ----------------------------------------------------------------------------------------------------------------

/// A banned peer and a session-less (second-stream) peer are refused as they are today, BEFORE the budget is consulted: it is not charged, not counted.
#[tokio::test]
async fn story_15_3_a_ban_and_a_session_refusal_cost_the_budget_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(60, dir.path());
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let (service, mock) = serve(&driver, &clock, u64::MAX / 4, MAX_CONCURRENT_STREAMS);
    let budget = service.serving_budget();
    // a ban
    let banned = node(9);
    service.ban_policy().expect("the host keeps a ban policy").report(banned.as_bytes(), FaultClass::BadProofOfWork);
    let before = (budget.remaining(clock.now()), driver.read());
    let e = service
        .sync_agc_blocks(mock.request_with_context(banned.clone(), AgcSyncBlocksRequest { start_height: 1, count: 10 }))
        .await
        .err()
        .expect("a banned peer is refused");
    assert_eq!(e.as_status_code(), RpcStatusCode::Forbidden);
    // a second stream from a peer that already holds one: the first is left unread, so its task holds the session while its channel is full
    let who = node(10);
    let first = service.sync_agc_blocks(mock.request_with_context(who.clone(), AgcSyncBlocksRequest { start_height: 1, count: 60 })).await.expect("first");
    for _ in 0..50 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let mid = (budget.remaining(clock.now()), driver.read(), budget.streams_open());
    assert_eq!(mid.2, 1, "the first stream is open and holds one place");
    let e = service
        .sync_agc_blocks(mock.request_with_context(who, AgcSyncBlocksRequest { start_height: 1, count: 10 }))
        .await
        .err()
        .expect("one stream at a time");
    assert_eq!(e.as_status_code(), RpcStatusCode::Forbidden);
    assert_eq!((budget.remaining(clock.now()), driver.read(), budget.streams_open()), mid, "the session refusal read nothing, charged nothing, took no place");
    assert!(before.0 >= mid.0 && before.1 == 0, "only the first stream's reads were ever charged");
    drop(first);
}

/// A `pruned below F` answer reads nothing and costs the budget nothing.
#[tokio::test]
async fn story_15_3_a_pruned_below_floor_answer_costs_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(40, dir.path());
    let driver = Counting::with_floor(&host, 30);
    let clock = Clock::new();
    let (service, mock) = serve(&driver, &clock, 1_000_000, MAX_CONCURRENT_STREAMS);
    let budget = service.serving_budget();
    let who = node(1);
    let s = service.sync_agc_blocks(mock.request_with_context(who.clone(), AgcSyncBlocksRequest { start_height: 5, count: 5 })).await.unwrap();
    let (n, err) = drain(s.into_inner()).await;
    assert_eq!(n, 0);
    assert_eq!(err.expect("the first item is the refusal").as_status_code(), RpcStatusCode::NotFound);
    let s = service.sync_agc_headers(mock.request_with_context(who, AgcSyncHeadersRequest { start_height: 5, count: 5 })).await.unwrap();
    let (n, err) = drain(s.into_inner()).await;
    assert_eq!((n, err.map(|e| e.as_status_code())), (0, Some(RpcStatusCode::NotFound)));
    assert_eq!((driver.read(), budget.remaining(clock.now()), budget.streams_open()), (0, 1_000_000, 0));
}

/// The stream that crosses the budget delivers the block that crossed and ends (the requester asks again); it is never an empty stream after headers.
/// Then the bucket is spent: the next stream is refused `retry later` before a session is held or a block read; a minute later it is served again.
#[tokio::test]
async fn story_15_3_the_stream_that_crosses_the_budget_delivers_one_and_never_ends_empty() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(30, dir.path());
    let block = host.block_bytes_at(1).unwrap().unwrap().len() as u64;
    let driver = Counting::new(&host);
    let clock = Clock::new();
    // room for 3.5 blocks: the fourth read crosses it
    let (service, mock) = serve(&driver, &clock, 3 * block + block / 2, MAX_CONCURRENT_STREAMS);
    let who = node(1);
    let s = service.sync_agc_blocks(mock.request_with_context(who.clone(), AgcSyncBlocksRequest { start_height: 1, count: 30 })).await.unwrap();
    let (n, err) = drain(s.into_inner()).await;
    assert!(err.is_none() && n == 4, "the stream ended after the block that crossed, delivered {n}");
    let reads = driver.read();
    let refused = service
        .sync_agc_blocks(mock.request_with_context(who.clone(), AgcSyncBlocksRequest { start_height: 5, count: 30 }))
        .await
        .err()
        .expect("spent");
    assert_eq!(refused.as_status_code(), RpcStatusCode::General);
    assert!(refused.details().contains("retry later"));
    assert_eq!(driver.read(), reads, "a refusal for the budget makes no read");
    assert_eq!(service.stream_sessions().len(), 0, "and holds no session");
    clock.advance(SERVING_WINDOW);
    let s = service.sync_agc_blocks(mock.request_with_context(who, AgcSyncBlocksRequest { start_height: 5, count: 30 })).await.unwrap();
    assert_eq!(drain(s.into_inner()).await.0, 4, "the refill serves again, and no more than one budget's worth");
}

/// A stream whose bucket is emptied by someone else BEFORE its first read says `retry later` as its first item (never an empty stream).
#[tokio::test]
async fn story_15_3_a_stream_drained_before_its_first_read_answers_retry_later_first() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(10, dir.path());
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let drain_it: Arc<OnceLock<Arc<ServingBudget>>> = Arc::new(OnceLock::new());
    let calls = Arc::new(AtomicUsize::new(0));
    let (c, d, k) = (clock.clone(), drain_it.clone(), calls.clone());
    // the clock is read once at admission and again by the stream task before its first read: between them another stream spends everything
    let ticking: Arc<dyn Fn() -> Instant + Send + Sync> = Arc::new(move || {
        if k.fetch_add(1, Ordering::SeqCst) == 2 {
            if let Some(b) = d.get() {
                b.charge(u64::MAX / 2, c.now());
            }
        }
        c.now()
    });
    let service = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>))
        .with_network(NET)
        .with_serving_clock(ticking)
        .with_serving_budget(SERVING_WINDOW, 1_000_000, MAX_CONCURRENT_STREAMS); // BUDGET-CALL
    drain_it.set(service.serving_budget()).ok();
    let mock = RpcRequestMock::new(create_peer_manager());
    let s = service.sync_agc_blocks(mock.request_with_context(node(1), AgcSyncBlocksRequest { start_height: 1, count: 10 })).await.expect("admitted");
    let (n, err) = drain(s.into_inner()).await;
    assert_eq!(n, 0);
    let e = err.expect("the first item is the refusal, not an empty stream");
    assert!(e.details().contains("retry later"), "{}", e.details());
    assert_eq!(driver.read(), 0, "no read was made");
    assert_eq!(service.stream_sessions().len(), 0);
}

/// The stream cap is node-wide: with every place taken, a new id is told `retry later` at once.
#[tokio::test]
async fn story_15_3_streams_are_capped_node_wide_and_a_refusal_is_retry_later() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(60, dir.path());
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let (service, mock) = serve(&driver, &clock, u64::MAX / 4, 2);
    let mut held = Vec::new();
    for peer in 0..2u16 {
        held.push(service.sync_agc_blocks(mock.request_with_context(node(peer), AgcSyncBlocksRequest { start_height: 1, count: 60 })).await.expect("a place"));
    }
    let e = service
        .sync_agc_blocks(mock.request_with_context(node(2), AgcSyncBlocksRequest { start_height: 1, count: 60 }))
        .await
        .err()
        .expect("every place is taken, whoever asks");
    assert_eq!(e.as_status_code(), RpcStatusCode::General);
    assert!(e.details().contains("retry later"));
    // that refusal is not a fault: it classifies as Transport, scores nothing, and a peer cannot be banned by it
    assert!(matches!(AgcSyncError::from(e), AgcSyncError::Transport(t) if t.contains("retry later")));
    for _ in 0..50 {
        let _ = service.sync_agc_blocks(mock.request_with_context(node(2), AgcSyncBlocksRequest { start_height: 1, count: 60 })).await;
    }
    assert!(!service.ban_policy().unwrap().is_banned(node(2).as_bytes()), "a budget refusal is never a ban");
    drop(held);
}

/// A budget of zero serves nothing and says retry later; `u64::MAX` is unlimited (today's behaviour).
#[tokio::test]
async fn story_15_3_zero_serves_nothing_and_max_is_unlimited() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(20, dir.path());
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let (zero, mock) = serve(&driver, &clock, 0, 4);
    let e = zero.sync_agc_headers(mock.request_with_context(node(1), AgcSyncHeadersRequest { start_height: 1, count: 5 })).await.err().expect("zero serves nothing");
    assert!(e.details().contains("retry later"));
    assert_eq!(driver.read(), 0);
    let (all, mock) = serve(&driver, &clock, u64::MAX, 4);
    let s = all.sync_agc_blocks(mock.request_with_context(node(1), AgcSyncBlocksRequest { start_height: 1, count: 20 })).await.unwrap();
    assert_eq!(drain(s.into_inner()).await.0, 20);
}

/// The compact stream and a fetch miss are charged at `DECODE_WEIGHT` times their bytes (a plain block stream at one).
#[tokio::test]
async fn story_15_3_decoding_paths_are_charged_at_the_work_weight() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(10, dir.path());
    let block = host.block_bytes_at(1).unwrap().unwrap().len() as u64;
    let tip = host.tip().unwrap().unwrap();
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let (service, mock) = serve(&driver, &clock, 1 << 40, 4);
    let budget = service.serving_budget();
    let full = budget.remaining(clock.now());
    let s = service.sync_agc_blocks(mock.request_with_context(node(1), AgcSyncBlocksRequest { start_height: 1, count: 3 })).await.unwrap();
    drain(s.into_inner()).await;
    let plain = full - budget.remaining(clock.now());
    assert!(plain >= 3 * block, "three blocks at weight one: {plain}");
    let before = budget.remaining(clock.now());
    let s = service.sync_agc_blocks_compact(mock.request_with_context(node(2), AgcSyncBlocksRequest { start_height: 1, count: 3 })).await.unwrap();
    drain(s.into_inner()).await;
    let compact = before - budget.remaining(clock.now());
    assert!(compact >= 3 * block * DECODE_WEIGHT, "the compact stream decodes: {compact}");
    let before = budget.remaining(clock.now());
    let ask = FetchByShortIds { nonce: crate::agc_service::nonce_seed(RELAY_SECRET, &tip.hash), short_ids: vec![[7; 8]] }.to_bytes().unwrap();
    service.fetch_agc_payments(mock.request_with_context(node(3), fetch_request(tip.height, tip.hash, ask.clone()))).await.expect("a miss is served");
    let miss = before - budget.remaining(clock.now());
    assert!(miss >= block * DECODE_WEIGHT, "a fetch miss decodes a whole block: {miss}");
    let before = budget.remaining(clock.now());
    service.fetch_agc_payments(mock.request_with_context(node(3), fetch_request(tip.height, tip.hash, ask))).await.expect("a hit");
    assert_eq!(before, budget.remaining(clock.now()), "a cache hit reads no block and is charged nothing node-wide");
}

/// The 1,025th peer's header window evicts the oldest; the global budget is a separate bucket and does not move.
#[test]
fn story_15_3_evicting_a_peers_window_does_not_change_the_global_budget() {
    let t0 = Instant::now();
    let service = AgcSyncRpcService::new(None).with_serving_clock(Arc::new(move || t0));
    let budget = service.serving_budget();
    let before = budget.remaining(t0);
    let windows = service.header_windows();
    for p in 0..=(crate::base_node::sync::agc_sync::MAX_HEADER_WINDOWS as u16) {
        windows.charge(node(p).as_bytes(), 10, t0);
    }
    assert_eq!(windows.len(), crate::base_node::sync::agc_sync::MAX_HEADER_WINDOWS, "the oldest window was dropped");
    assert_eq!(budget.remaining(t0), before);
    assert_eq!(budget.try_open_stream_for_test(t0), Ok(()));
}

trait OpenForTest {
    fn try_open_stream_for_test(&self, now: Instant) -> Result<(), ServingRefusal>;
}

impl OpenForTest for Arc<ServingBudget> {
    fn try_open_stream_for_test(&self, now: Instant) -> Result<(), ServingRefusal> {
        self.try_open_stream(now).map(|_| ())
    }
}

/// **Policy is not consensus (checklist rules 3 and 11), by reading the source:** nothing under `consensus/`, `blocks/` or the chain state (apart from its
/// tests) names the serving budget.
#[test]
fn story_15_3_serving_budget_is_read_by_no_consensus_path() {
    fn walk(dir: &std::path::Path, hits: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).expect("a source directory") {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if path.is_dir() {
                if name != "tests" {
                    walk(&path, hits);
                }
            } else if name.ends_with(".rs") && name != "tests.rs" {
                let text = std::fs::read_to_string(&path).unwrap();
                if text.contains("ServingBudget") || text.contains("serving_budget") {
                    hits.push(path.display().to_string());
                }
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut hits = Vec::new();
    for sub in ["consensus", "chain_storage/agc_state", "blocks"] {
        let dir = src.join(sub);
        assert!(dir.is_dir(), "{} moved: update this scan", dir.display());
        walk(&dir, &mut hits);
    }
    assert!(hits.is_empty(), "a consensus path names the serving budget: {hits:?}");
}

/// The fetch MISS arm is gated: a fresh `(height, hash)` with the budget at zero, and again with every node-wide place taken, is `retry later` and reads nothing.
#[tokio::test]
async fn story_15_3_a_fetch_miss_is_refused_retry_later_when_the_budget_is_spent_or_the_places_are_full() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(10, dir.path());
    let tip = host.tip().unwrap().unwrap();
    let ask = FetchByShortIds { nonce: crate::agc_service::nonce_seed(RELAY_SECRET, &tip.hash), short_ids: vec![[7; 8]] }.to_bytes().unwrap();
    // budget at zero
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let (service, mock) = serve(&driver, &clock, 0, 4);
    let e = service.fetch_agc_payments(mock.request_with_context(node(1), fetch_request(tip.height, tip.hash, ask.clone()))).await.expect_err("spent");
    assert_eq!(e.as_status_code(), RpcStatusCode::General);
    assert!(e.details().contains("retry later"), "{}", e.details());
    assert_eq!(driver.read(), 0, "no read");
    // every place taken
    let driver = Counting::new(&host);
    let (service, mock) = serve(&driver, &clock, u64::MAX / 4, 1);
    let held = service.serving_budget().try_open_stream(clock.now()).expect("the one place");
    let e = service.fetch_agc_payments(mock.request_with_context(node(2), fetch_request(tip.height, tip.hash, ask.clone()))).await.expect_err("full");
    assert_eq!(e.as_status_code(), RpcStatusCode::General);
    assert!(e.details().contains("retry later"), "{}", e.details());
    assert_eq!(driver.read(), 0, "no read");
    drop(held);
    service.fetch_agc_payments(mock.request_with_context(node(2), fetch_request(tip.height, tip.hash, ask))).await.expect("served once a place is free");
    assert!(driver.read() > 0);
}

/// The defaults are the documented ones: an unlimited default would fail here.
#[test]
fn story_15_3_the_constructors_default_to_the_documented_budget() {
    let t0 = Instant::now();
    let service = AgcSyncRpcService::new(None).with_serving_clock(Arc::new(move || t0));
    let b = service.serving_budget();
    assert_eq!(b.remaining(t0), SERVING_WINDOW_BYTES);
    assert_eq!(b.max_streams(), MAX_CONCURRENT_STREAMS);
    assert_eq!((SERVING_WINDOW_BYTES, MAX_CONCURRENT_STREAMS), (1 << 30, 16));
    // the node's constructor is `new(..).with_network(..)`, which does not touch the budget
    let fresh = AgcSyncRpcService::new(None).with_network(tari_common::configuration::Network::LocalNet);
    assert_eq!(fresh.serving_budget().remaining(Instant::now()), SERVING_WINDOW_BYTES);
    assert_eq!(fresh.serving_budget().max_streams(), MAX_CONCURRENT_STREAMS);
}

/// Header and compact streams drained before their first read answer `retry later` first, never an empty stream.
#[tokio::test]
async fn story_15_3_header_and_compact_streams_drained_before_their_first_read_answer_retry_later_first() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(10, dir.path());
    for compact in [false, true] {
        let driver = Counting::new(&host);
        let clock = Clock::new();
        let drain_it: Arc<OnceLock<Arc<ServingBudget>>> = Arc::new(OnceLock::new());
        let calls = Arc::new(AtomicUsize::new(0));
        let (c, d, k) = (clock.clone(), drain_it.clone(), calls.clone());
        // the clock is read once at admission and again by the stream task before its first read; between them another stream spends everything
        // (the header path reads it once more, for the pruning check, only after admission: the drain is keyed to the call AFTER admission)
        let admitted = Arc::new(AtomicUsize::new(usize::MAX));
        let a2 = admitted.clone();
        let ticking: Arc<dyn Fn() -> Instant + Send + Sync> = Arc::new(move || {
            let n = k.fetch_add(1, Ordering::SeqCst);
            if n == a2.load(Ordering::SeqCst) {
                if let Some(b) = d.get() {
                    b.charge(u64::MAX / 2, c.now());
                }
            }
            c.now()
        });
        let service = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>))
            .with_network(NET)
            .with_serving_clock(ticking)
            .with_serving_budget(SERVING_WINDOW, 1_000_000, MAX_CONCURRENT_STREAMS);
        drain_it.set(service.serving_budget()).ok();
        // admission reads the clock once; the stream task's first `remaining` is the next call
        admitted.store(calls.load(Ordering::SeqCst) + 1, Ordering::SeqCst);
        let mock = RpcRequestMock::new(create_peer_manager());
        let req = AgcSyncBlocksRequest { start_height: 1, count: 10 };
        let (n, err) = if compact {
            let s = service.sync_agc_blocks_compact(mock.request_with_context(node(1), req)).await.expect("admitted");
            drain(s.into_inner()).await
        } else {
            let r = mock.request_with_context(node(1), AgcSyncHeadersRequest { start_height: 1, count: 10 });
            drain(service.sync_agc_headers(r).await.expect("admitted").into_inner()).await
        };
        assert_eq!(n, 0, "compact={compact}");
        let e = err.expect("the first item is the refusal, not an empty stream");
        assert!(e.details().contains("retry later"), "compact={compact}: {}", e.details());
        assert_eq!(driver.read(), 0, "no read, compact={compact}");
        assert_eq!(service.stream_sessions().len(), 0);
    }
}

// ---- Story 18.8 (D-828, DW-947): a free node id cannot pin the stream places ----------------------------------------------------------------------
//
// ⭐ The bounds are derived from the constants BEFORE the run: a stream that is not read gives up its places after `STREAM_IDLE_LIMIT` (the test shortens it to
// `IDLE`, the same code path), and one source bucket holds at most `MAX_STREAMS_PER_ADDRESS` places. The honest peer is served beside the attacker.

const IDLE: Duration = Duration::from_millis(300);

fn ask(start: u64, count: u64) -> AgcSyncBlocksRequest {
    AgcSyncBlocksRequest { start_height: start, count }
}

/// One honest read: a fresh id opens a block stream, drains it and gets every block.
async fn honest_is_served(service: &AgcSyncRpcService, mock: &RpcRequestMock, id: u16, source: Option<std::net::IpAddr>, count: u64) -> bool {
    match service.sync_agc_blocks(mock.request_with_context_from(node(id), source, ask(1, count))).await {
        Ok(s) => matches!(drain(s.into_inner()).await, (n, None) if n as u64 == count),
        Err(_) => false,
    }
}

/// G0 + G1. Control: with no attacker the honest peer is served. Attack: every place is held by a stream whose requester never reads (a 60-block stream against a
/// 16-item channel: the sender blocks on the full channel and holds its places). The honest peer is refused while they are held, and served within `IDLE` plus slack of
/// the attackers' first open once they give up; on the old code the places were held for the life of the stream task, which never ended.
#[tokio::test]
async fn an_unread_stream_gives_up_its_place_within_the_stated_time() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(60, dir.path());
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let places = 4usize;
    let (service, mock) = serve(&driver, &clock, u64::MAX / 4, places);
    let service = service.with_stream_idle_limit(IDLE);
    assert!(honest_is_served(&service, &mock, 900, None, 60).await, "control: no attacker, the honest peer is served");
    // the attackers: distinct ids, no source bucket (loopback, as in-process), each opens a stream and never reads it
    let opened = std::time::Instant::now();
    let mut held = Vec::new();
    for id in 0..places as u16 {
        held.push(service.sync_agc_blocks(mock.request_with_context(node(id), ask(1, 60))).await.expect("a place"));
    }
    assert!(!honest_is_served(&service, &mock, 901, None, 60).await, "the attack is real: every place is held by an unread stream");
    // bound, derived: IDLE for the sender to give up, plus a second of scheduling slack
    let bound = IDLE + Duration::from_secs(1);
    let mut served = false;
    while opened.elapsed() <= bound {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if honest_is_served(&service, &mock, 902, None, 60).await {
            served = true;
            break;
        }
    }
    println!("18.8 G1: places freed and the honest peer served {:?} after the attackers opened (bound {bound:?})", opened.elapsed());
    assert!(served, "the unread streams still held their places {:?} after they opened (bound {bound:?})", opened.elapsed());
    drop(held);
}

/// G2. Many ids from ONE source bucket hold at most `MAX_STREAMS_PER_ADDRESS` places; an honest peer from another bucket is served beside them (control: the
/// same honest read with nobody attacking). On the old code the node-wide places were all that bounded them (16 ids from one address took every place).
#[tokio::test]
async fn stream_places_are_capped_per_address_range() {
    let dir = tempfile::tempdir().unwrap();
    let host = archive(60, dir.path());
    let driver = Counting::new(&host);
    let clock = Clock::new();
    let (service, mock) = serve(&driver, &clock, u64::MAX / 4, MAX_CONCURRENT_STREAMS);
    let (attacker_range, honest_range) = (v4(203, 0, 113, 7), v4(198, 51, 100, 9));
    assert!(honest_is_served(&service, &mock, 900, Some(honest_range), 60).await, "control: no attacker, the honest peer is served");
    let mut held = Vec::new();
    let mut refused = 0;
    for id in 0..MAX_CONCURRENT_STREAMS as u16 {
        match service.sync_agc_blocks(mock.request_with_context_from(node(id), Some(attacker_range), ask(1, 60))).await {
            Ok(s) => held.push(s),
            Err(_) => refused += 1,
        }
    }
    assert_eq!(held.len(), MAX_STREAMS_PER_ADDRESS, "one address range holds at most its cap of places, whatever its node ids");
    assert_eq!(refused, MAX_CONCURRENT_STREAMS - MAX_STREAMS_PER_ADDRESS);
    assert!(honest_is_served(&service, &mock, 901, Some(honest_range), 60).await, "the honest peer, from another range, is served beside the attacker");
    drop(held);
    // the streams' tasks see their requesters gone at their next send: a moment, never the idle limit
    let mut again = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(50)).await;
        if honest_is_served(&service, &mock, 902, Some(attacker_range), 60).await {
            again = true;
            break;
        }
    }
    assert!(again, "the range's places are free again once its streams end");
}

fn v4(a: u8, b: u8, c: u8, d: u8) -> std::net::IpAddr {
    std::net::IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, d))
}

// ---- Story 18.8 (DW-603): a sync whose gate was taken makes no chain-changing driver call ----------------------------------------------------------------

/// A driver over a real host that COUNTS the three chain-changing verbs a sync makes.
struct Mutating {
    inner: Arc<ChainModelHost>,
    applies: AtomicUsize,
    forks: AtomicUsize,
    reorgs: AtomicUsize,
}

impl Mutating {
    fn new(inner: &Arc<ChainModelHost>) -> Arc<Self> {
        Arc::new(Self { inner: inner.clone(), applies: AtomicUsize::new(0), forks: AtomicUsize::new(0), reorgs: AtomicUsize::new(0) })
    }

    fn calls(&self) -> (usize, usize, usize) {
        (self.applies.load(Ordering::SeqCst), self.forks.load(Ordering::SeqCst), self.reorgs.load(Ordering::SeqCst))
    }
}

impl ChainModelDriver for Mutating {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        ChainModelDriver::tip(&*self.inner)
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        ChainModelDriver::apply_genesis(&*self.inner)
    }

    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        self.applies.fetch_add(1, Ordering::SeqCst);
        ChainModelDriver::apply_block_bytes(&*self.inner, bytes)
    }

    fn choose_fork_bytes(&self, f: u64, b: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        self.forks.fetch_add(1, Ordering::SeqCst);
        ChainModelDriver::choose_fork_bytes(&*self.inner, f, b)
    }

    fn reorg_or_restore_bytes(&self, f: u64, n: Vec<Vec<u8>>, o: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        self.reorgs.fetch_add(1, Ordering::SeqCst);
        ChainModelDriver::reorg_or_restore_bytes(&*self.inner, f, n, o)
    }

    fn build_template(&self, c: Vec<u8>, h: usize) -> Result<DrivenTemplate, DriverError> {
        ChainModelDriver::build_template(&*self.inner, c, h)
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        ChainModelDriver::health(&*self.inner)
    }

    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        ChainModelDriver::tip_claim(&*self.inner)
    }

    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        ChainModelDriver::hash_at(&*self.inner, height)
    }

    fn check_headers_bytes_from(&self, f: u64, h: Vec<Vec<u8>>, from: Option<Vec<u8>>) -> Result<(), DriverError> {
        ChainModelDriver::check_headers_bytes_from(&*self.inner, f, h, from)
    }

    fn max_block_bytes(&self) -> Result<u128, DriverError> {
        ChainModelDriver::max_block_bytes(&*self.inner)
    }

    fn work_at(&self, height: u64) -> Result<Option<u128>, DriverError> {
        ChainModelDriver::work_at(&*self.inner, height)
    }

    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        ChainModelDriver::block_bytes_at(&*self.inner, height)
    }

    fn header_bytes_at(&self, height: u64) -> Result<Option<(Vec<u8>, u64)>, DriverError> {
        ChainModelDriver::header_bytes_at(&*self.inner, height)
    }
}

/// One sync of a fresh node (`ours`, with `ours_blocks` already applied) from `peer_blocks`, with the progress counter starting at `start`. Returns the result and
/// the chain-changing calls made on our driver.
async fn sync_from(
    ours_blocks: &[AgcBlock],
    peer_blocks: &[AgcBlock],
    start: u64,
) -> (Result<crate::base_node::sync::agc_sync::AgcSyncOutcome, AgcSyncError>, (usize, usize, usize)) {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (theirs, ours) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&theirs, peer_blocks);
    apply_all(&ours, ours_blocks);
    let driver = Mutating::new(&ours);
    let clock = Clock::new();
    let (service, _) = serve(&Counting::new(&theirs), &clock, u64::MAX / 4, MAX_CONCURRENT_STREAMS);
    let peer = ServedPeer::new(&service, node(700));
    let pinned = peer.tip_claim().await.unwrap();
    let progress = Arc::new(AtomicU64::new(start));
    let r = AgcSynchronizer::new(driver.clone() as Arc<dyn ChainModelDriver>).sync_with_progress(&peer, pinned, progress).await;
    (r, driver.calls())
}

/// **DW-603: once the gate is taken (the flag set in the sync's counter) the synchronizer starts no apply, no fork choice and no reorganisation**, on the extension path
/// and on the branch path, and ends `TryLater` (nobody at fault). Control: the same two syncs with a clean counter do reach those calls.
#[tokio::test]
async fn a_sync_whose_gate_was_taken_makes_no_chain_changing_call() {
    use crate::base_node::sync::agc_sync::PREEMPTED_FLAG;
    let mut twin = state_here();
    let ext = extend(&mut twin, 4, 10);
    // the extension path: we hold genesis only, the peer holds four blocks on it
    let (r, calls) = sync_from(&[], &ext, 0).await;
    assert!(r.is_ok() && calls.0 > 0, "control: an ordinary sync applies: {r:?} {calls:?}");
    let (r, calls) = sync_from(&[], &ext, PREEMPTED_FLAG).await;
    assert!(matches!(r, Err(AgcSyncError::TryLater(_))), "pre-empted: {r:?}");
    assert_eq!(calls, (0, 0, 0), "no apply, no fork choice, no reorganisation");
    // the branch path: we hold two blocks of one branch, the peer holds a longer, heavier other one from genesis
    let mut mine = state_here();
    let ours_blocks = extend(&mut mine, 2, 70);
    let mut longer = state_here();
    let theirs_blocks = extend(&mut longer, 5, 10);
    let (_, calls) = sync_from(&ours_blocks, &theirs_blocks, 0).await;
    assert!(calls.1 > 0, "control: a branch sync reaches fork choice: {calls:?}");
    let (r, calls) = sync_from(&ours_blocks, &theirs_blocks, PREEMPTED_FLAG).await;
    assert!(matches!(r, Err(AgcSyncError::TryLater(_))), "pre-empted: {r:?}");
    assert_eq!(calls, (0, 0, 0), "no apply, no fork choice, no reorganisation");
}
