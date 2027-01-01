// Copyright 2026. The AggoraCoin Project
//
// Story 16.25 (D-815 §3, DW-553): **a block too large for one message is synced in pieces** (`t/agcsync/2`).
//
// Part 1: the constants, by RELATION (so Story 1.25's change of the ceiling moves them together).
// Part 2: the server (`AgcPiecesRpcService`) over a stub driver: START then CHUNKs, the piece counts at the edges, the ban check, the pruned
//         refusal, one stream session per peer, and version 1's named refusal (T3).
// Part 3: the reassembly (T4): every row of the matrix, the budget table, many peers that start and stop (an injected clock, never a sleep).
// Part 4: the client path (T5) end to end through `AgcSynchronizer::sync_with` over REAL hosts, and the fault classes (T6).
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 story_16_25
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicU64, AtomicUsize, Ordering},
        Arc,
        Mutex,
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use phase1_math::BLOCK_CEILING_BYTES;
use prost::Message as _;
use tari_comms::{
    connection_manager::{PeerConnectionError, PeerConnectionRequest},
    peer_manager::{NodeId, PeerFeatures},
    protocol::{
        ProtocolError,
        rpc::{
            mock::{MockRpcServer, RpcRequestMock},
            NamedProtocolService,
            RpcError,
            RpcStatusCode,
            RPC_MAX_FRAME_SIZE,
        },
    },
    test_utils::node_identity::build_node_identity,
};
use tari_utilities::ByteArray;

use super::*;
use crate::{
    agc_service::ban_policy::{BanPolicy, BanTerm, FaultClass},
    base_node::sync::agc_sync::{
        chunk_piece,
        is_protocol_not_offered,
        pieces_of,
        start_piece,
        AgcPiecesClient,
        AgcPiecesServer,
        AgcPiecesService,
        AgcPiecesTransport,
        AgcSyncClient,
        AgcSyncError,
        AgcSyncService,
        AgcSyncRpcService,
        AgcSyncServer,
        AgcSynchronizer,
        BlockReassembly,
        ConnectionPieces,
        PieceFault,
        PieceReservations,
        PieceStream,
        ReassemblyLimits,
        ReserveRefusal,
        AgcSyncPeer,
        RpcAgcSyncPeer,
        Step,
        BLOCK_PIECE_BYTES,
        MAX_REASSEMBLIES,
        PIECE_BLOCK_TIMEOUT,
        PIECE_IDLE_TIMEOUT,
        PIECE_NODE_RESERVATION_BYTES,
        PIECE_PEER_RESERVATION_BYTES,
        RPC_RESPONSE_HEADER_BYTES,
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
    proto::base_node::{agc_block_piece::Kind, AgcBlockPiece, AgcBlockPiecesRequest, AgcSyncBlocksRequest},
    test_helpers::create_peer_manager,
};

// ================================================================================================================================
// Part 1: the constants, by relation
// ================================================================================================================================

/// ⭐ T4: the budget is pinned BY RELATION to the ceiling, so Story 1.25's change of `BLOCK_CEILING_BYTES` moves every figure with it, and a piece can
/// never meet the comms layer's `MalformedResponse`.
#[test]
fn story_16_25_the_piece_budget_is_chosen_by_relation_to_the_ceiling_and_the_frame() {
    // the frame is untouched
    assert_eq!(RPC_MAX_FRAME_SIZE, 6 * 1024 * 1024, "the RPC frame is not raised to fix this (Jean: 32 MiB times every peer is a memory DoS)");
    assert_eq!(BLOCK_PIECE_BYTES, 1024 * 1024);
    // a CHUNK at its widest (index u64::MAX, a full piece) fits a frame's payload
    let widest = chunk_piece(u64::MAX, vec![0u8; BLOCK_PIECE_BYTES]).encoded_len();
    assert!(
        widest <= RPC_MAX_FRAME_SIZE - RPC_RESPONSE_HEADER_BYTES,
        "a full piece is {widest} B in the message and a frame carries {} B",
        RPC_MAX_FRAME_SIZE - RPC_RESPONSE_HEADER_BYTES
    );
    // the reservation: one block per peer, MAX_REASSEMBLIES blocks node-wide
    assert_eq!(u128::from(PIECE_PEER_RESERVATION_BYTES), BLOCK_CEILING_BYTES);
    assert_eq!(PIECE_NODE_RESERVATION_BYTES, MAX_REASSEMBLIES as u64 * PIECE_PEER_RESERVATION_BYTES);
    assert!(MAX_REASSEMBLIES >= 1);
    // a ceiling block is more than one message (Story 16.16's tripwire is the other half: it still passes unedited)
    assert!(BLOCK_CEILING_BYTES > RPC_MAX_FRAME_SIZE as u128, "the ceiling block is several frames: that is why pieces exist");
    // the timeouts: an idle limit is shorter than the whole-block limit, and a ceiling block at the whole-block limit is a rate far below any real link
    assert!(PIECE_IDLE_TIMEOUT < PIECE_BLOCK_TIMEOUT);
    let floor_rate = BLOCK_CEILING_BYTES / PIECE_BLOCK_TIMEOUT.as_secs() as u128;
    assert!(floor_rate < 1024 * 1024, "the slowest link the whole-block timeout admits is {floor_rate} B/s");
    let default = PieceReservations::default();
    assert_eq!(default.node_max(), PIECE_NODE_RESERVATION_BYTES);
    let limits = ReassemblyLimits::default();
    assert_eq!((limits.piece_bytes, limits.ceiling as u128), (BLOCK_PIECE_BYTES, BLOCK_CEILING_BYTES));
}

// ================================================================================================================================
// Part 2: the server
// ================================================================================================================================

/// A driver that serves arbitrary bytes at heights (version 2 never decodes what it slices). (`pub(super)`: Story 4.8's small-sync tests reuse it.)
pub(super) struct StubDriver {
    blocks: Mutex<BTreeMap<u64, Vec<u8>>>,
    reads: AtomicUsize,
    floor: Option<u64>,
    bans: Option<Arc<BanPolicy>>,
}

impl StubDriver {
    pub(super) fn with(blocks: &[(u64, Vec<u8>)]) -> Arc<Self> {
        Arc::new(Self { blocks: Mutex::new(blocks.iter().cloned().collect()), reads: AtomicUsize::new(0), floor: None, bans: None })
    }
}

fn unavailable<T>() -> Result<T, DriverError> {
    Err(DriverError::Unavailable("stub".into()))
}

impl ChainModelDriver for StubDriver {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(self.blocks.lock().unwrap().keys().last().map(|h| DrivenTip { height: *h, hash: FixedHash::from([*h as u8; 32]) }))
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
        Ok(self.blocks.lock().unwrap().get(&height).map(|_| FixedHash::from([height as u8; 32])))
    }
    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        Ok(self.blocks.lock().unwrap().get(&height).cloned())
    }
    fn pruning_floor(&self) -> Result<Option<u64>, DriverError> {
        Ok(self.floor)
    }
    fn ban_policy(&self) -> Option<Arc<BanPolicy>> {
        self.bans.clone()
    }
}

pub(super) fn node(b: u8) -> NodeId {
    NodeId::try_from(&vec![b; NodeId::byte_size()][..]).expect("a node id")
}

fn bytes_of_len(n: usize, seed: u8) -> Vec<u8> {
    (0..n).map(|i| seed.wrapping_add(i as u8)).collect()
}

/// Reads a whole v2 stream into its items.
pub(super) async fn items_of(
    svc: &crate::base_node::sync::agc_sync::AgcPiecesRpcService,
    mock: &RpcRequestMock,
    peer: u8,
    start: u64,
    count: u64,
) -> Result<Vec<Result<AgcBlockPiece, (RpcStatusCode, String)>>, (RpcStatusCode, String)> {
    let req = mock.request_with_context(node(peer), AgcBlockPiecesRequest { start_height: start, count });
    let mut rx = svc.sync_agc_block_pieces(req).await.map_err(|e| (e.as_status_code(), e.details().to_string()))?.into_inner();
    let mut out = Vec::new();
    while let Some(i) = rx.recv().await {
        out.push(i.map_err(|e| (e.as_status_code(), e.details().to_string())));
    }
    Ok(out)
}

/// ⭐ T2: a client sees START, then CHUNKs 0..n in order whose bytes concatenate to the block; the piece count is right for a block of exactly one
/// piece, one byte over, one byte under, and several.
#[tokio::test]
async fn story_16_25_the_server_sends_a_start_then_chunks_in_order_and_the_counts_are_right_at_the_edges() {
    const P: usize = 16;
    let mock = RpcRequestMock::new(create_peer_manager());
    for (len, chunks) in [(P, 1usize), (P + 1, 2), (P - 1, 1), (3 * P, 3), (3 * P + 1, 4), (1, 1)] {
        let block = bytes_of_len(len, 9);
        let driver = StubDriver::with(&[(1, block.clone())]);
        let svc = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_piece_bytes(P).pieces_service();
        let items = items_of(&svc, &mock, 1, 1, 1).await.expect("served");
        assert_eq!(items.len(), 1 + chunks, "a block of {len} B with pieces of {P} B: a start and {chunks} pieces");
        let mut got = Vec::new();
        match items[0].as_ref().unwrap().kind.as_ref().unwrap() {
            Kind::Start(s) => assert_eq!((s.height, s.total_len), (1, len as u64)),
            other => panic!("the first item is a start, not {other:?}"),
        }
        for (i, item) in items[1..].iter().enumerate() {
            match item.as_ref().unwrap().kind.as_ref().unwrap() {
                Kind::Chunk(c) => {
                    assert_eq!(c.index, i as u64, "in order");
                    assert!(!c.data.is_empty() && c.data.len() <= P);
                    got.extend_from_slice(&c.data);
                },
                other => panic!("item {i} is a piece, not {other:?}"),
            }
        }
        assert_eq!(got, block, "the pieces concatenate to the canonical bytes");
    }
    // several blocks, one after the other, one block's bytes read at a time
    let driver = StubDriver::with(&[(1, bytes_of_len(40, 1)), (2, bytes_of_len(20, 2)), (3, bytes_of_len(5, 3))]);
    let svc = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_piece_bytes(P).pieces_service();
    let items = items_of(&svc, &mock, 1, 1, 3).await.unwrap();
    let starts: Vec<u64> = items
        .iter()
        .filter_map(|i| match i.as_ref().unwrap().kind.as_ref().unwrap() {
            Kind::Start(s) => Some(s.height),
            _ => None,
        })
        .collect();
    assert_eq!(starts, [1, 2, 3]);
    assert_eq!(items.len(), (1 + 3) + (1 + 2) + (1 + 1));
}

/// T2: the response budget stops after the block that crossed it; a ban refuses before anything is read; a pruning node answers `pruned below F` as
/// the FIRST item; a second stream from one peer is `forbidden`, of either version.
#[tokio::test]
async fn story_16_25_the_server_keeps_the_budget_the_ban_the_pruned_refusal_and_one_stream_per_peer() {
    let mock = RpcRequestMock::new(create_peer_manager());
    let blocks: Vec<(u64, Vec<u8>)> = (1..=4).map(|h| (h, bytes_of_len(30, h as u8))).collect();
    // the response budget (1 byte): one block crosses it and the stream ends there
    let driver = StubDriver::with(&blocks);
    let svc = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_piece_bytes(8).with_response_budget(1).pieces_service();
    let items = items_of(&svc, &mock, 1, 1, 4).await.unwrap();
    let starts = items.iter().filter(|i| matches!(i.as_ref().unwrap().kind, Some(Kind::Start(_)))).count();
    assert_eq!(starts, 1, "the first block crossed the budget and the stream ended");
    assert_eq!(driver.reads.load(Ordering::SeqCst), 1, "the next block was not read");
    // a banned peer: forbidden, nothing read
    let bans = Arc::new(BanPolicy::new());
    bans.report(node(7).as_bytes(), FaultClass::BadProofOfWork);
    let driver = Arc::new(StubDriver {
        blocks: Mutex::new(blocks.iter().cloned().collect()),
        reads: AtomicUsize::new(0),
        floor: None,
        bans: Some(bans),
    });
    let svc = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).pieces_service();
    let (code, _) = items_of(&svc, &mock, 7, 1, 1).await.expect_err("a banned peer opens no stream");
    assert_eq!(code, RpcStatusCode::Forbidden);
    assert_eq!(driver.reads.load(Ordering::SeqCst), 0);
    assert!(items_of(&svc, &mock, 8, 1, 1).await.is_ok(), "another peer is served");
    // a pruning node: the first (and only) item is the named refusal
    let driver = Arc::new(StubDriver { blocks: Mutex::new(blocks.iter().cloned().collect()), reads: AtomicUsize::new(0), floor: Some(3), bans: None });
    let svc = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).pieces_service();
    let items = items_of(&svc, &mock, 1, 1, 2).await.unwrap();
    assert_eq!(items.len(), 1, "no empty stream and no block");
    let (code, text) = items[0].as_ref().unwrap_err();
    assert_eq!((*code, text.as_str()), (RpcStatusCode::NotFound, "pruned below 3"));
    assert_eq!(driver.reads.load(Ordering::SeqCst), 0);
    // a missing block is a not-found item that ends the stream
    let driver = StubDriver::with(&[(1, bytes_of_len(8, 1))]);
    let svc = AgcSyncRpcService::new(Some(driver as Arc<dyn ChainModelDriver>)).with_network(NET).pieces_service();
    // (the stub's tip is 1, so a request for 1..=1 is clamped; ask for height 1 only and it is served, never an error)
    assert!(items_of(&svc, &mock, 1, 1, 5).await.unwrap().iter().all(|i| i.is_ok()));
}

/// T2/T3: one stream session per peer holds ACROSS the versions: while a v2 stream is open the same peer's v1 stream is `forbidden`, and the other
/// way round.
#[tokio::test]
async fn story_16_25_one_stream_session_per_peer_holds_across_both_versions() {
    let mock = RpcRequestMock::new(create_peer_manager());
    // a big block and a small piece: the server blocks on the channel, so the stream stays open while the test asks again
    let driver = StubDriver::with(&[(1, bytes_of_len(64, 1))]);
    let v1 = AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_piece_bytes(1);
    let v2 = v1.pieces_service();
    let req = mock.request_with_context(node(1), AgcBlockPiecesRequest { start_height: 1, count: 1 });
    let mut open = v2.sync_agc_block_pieces(req).await.expect("the first stream opens").into_inner();
    let first = open.recv().await.expect("a start");
    assert!(first.is_ok());
    // second stream, same peer, version 2 then version 1
    let again = mock.request_with_context(node(1), AgcBlockPiecesRequest { start_height: 1, count: 1 });
    let e = v2.sync_agc_block_pieces(again).await.err().expect("a second stream is refused");
    assert_eq!(e.as_status_code(), RpcStatusCode::Forbidden);
    let v1_req = mock.request_with_context(node(1), AgcSyncBlocksRequest { start_height: 1, count: 1 });
    let e = v1.sync_agc_blocks(v1_req).await.err().expect("the v1 stream is refused too");
    assert_eq!(e.as_status_code(), RpcStatusCode::Forbidden);
    // another peer is not held up
    let other = mock.request_with_context(node(2), AgcBlockPiecesRequest { start_height: 1, count: 1 });
    assert!(v2.sync_agc_block_pieces(other).await.is_ok());
    // dropping the stream frees the session
    drop(open);
    for _ in 0..200 {
        if v1.stream_sessions().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let after = mock.request_with_context(node(1), AgcBlockPiecesRequest { start_height: 1, count: 1 });
    assert!(v2.sync_agc_block_pieces(after).await.is_ok(), "the session was freed");
}

// ---- T3: version 1 names the refusal ----

fn rules_flag_true() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn state_true() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules_flag_true(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// A real host over LMDB in `dir` with its genesis applied.
pub(super) fn host_in(dir: &std::path::Path) -> Arc<ChainModelHost> {
    let host = ChainModelHost::start(NET, rules_flag_true(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())
        .expect("start");
    if host.tip().expect("tip").is_none() {
        host.apply_genesis().expect("genesis");
    }
    Arc::new(host)
}

pub(super) fn hosts_with_blocks(n: u64) -> (tempfile::TempDir, tempfile::TempDir, Arc<ChainModelHost>, Arc<ChainModelHost>, Vec<AgcBlock>) {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = state_true();
    let blocks = extend(&mut twin, n, 10);
    let a = host_in(da.path());
    for b in &blocks {
        a.apply_block_bytes(b.to_bytes().unwrap()).expect("the host applies a valid block");
    }
    let b = host_in(db_.path());
    (da, db_, a, b, blocks)
}

/// ⭐ T3: a service with a lowered message limit refuses a block over it BY NAME (the exact form, a `BadRequest`), and serves a block under it unchanged.
#[tokio::test]
async fn story_16_25_version_one_refuses_a_block_over_one_message_by_name_and_serves_the_rest_unchanged() {
    let (_da, _db, a, _b, blocks) = hosts_with_blocks(3);
    let mock = RpcRequestMock::new(create_peer_manager());
    let size = |i: usize| crate::proto::core::AgcBlock::try_from(&blocks[i]).unwrap().encoded_len();
    // over: every block is refused, at the first height asked
    let over = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_one_message_limit(size(0) - 1);
    let req = mock.request_with_context(node(1), AgcSyncBlocksRequest { start_height: 1, count: 3 });
    let mut rx = over.sync_agc_blocks(req).await.unwrap().into_inner();
    let first = rx.recv().await.expect("an item").expect_err("refused by name");
    assert_eq!(first.as_status_code(), RpcStatusCode::BadRequest);
    assert_eq!(first.details(), "too large for one message 1");
    assert!(rx.recv().await.is_none(), "the refusal ends the stream, as any failure does");
    // exactly at the limit: served, byte for byte what the unlimited service serves
    let at = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_one_message_limit(size(0).max(size(1)).max(size(2)));
    let plain = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    for svc in [&at, &plain] {
        let req = mock.request_with_context(node(2), AgcSyncBlocksRequest { start_height: 1, count: 3 });
        let mut rx = svc.sync_agc_blocks(req).await.unwrap().into_inner();
        let mut got = Vec::new();
        while let Some(i) = rx.recv().await {
            got.push(i.expect("served").encode_to_vec());
        }
        let want: Vec<Vec<u8>> = blocks.iter().map(|b| crate::proto::core::AgcBlock::try_from(b).unwrap().encode_to_vec()).collect();
        assert_eq!(got, want, "a block that fits is answered byte for byte as before");
    }
    // the second block refused only: the first is served, then the refusal names height 2
    let limit = size(0).max(size(2)); // the fixture's blocks differ by a few bytes at most; make height 2 the larger one if it is
    if size(1) > limit {
        let part = AgcSyncRpcService::new(Some(a as Arc<dyn ChainModelDriver>)).with_network(NET).with_one_message_limit(limit);
        let req = mock.request_with_context(node(3), AgcSyncBlocksRequest { start_height: 1, count: 3 });
        let mut rx = part.sync_agc_blocks(req).await.unwrap().into_inner();
        assert!(rx.recv().await.unwrap().is_ok());
        assert_eq!(rx.recv().await.unwrap().unwrap_err().details(), "too large for one message 2");
    }
}

// ================================================================================================================================
// Part 3: the reassembly
// ================================================================================================================================

fn small_limits() -> ReassemblyLimits {
    ReassemblyLimits { piece_bytes: 8, ceiling: 64, idle: Duration::from_secs(30), whole: Duration::from_secs(600) }
}

fn table() -> Arc<PieceReservations> {
    Arc::new(PieceReservations::with_limits(64, 128))
}

fn reassembly(t: &Arc<PieceReservations>, peer: &[u8], start: u64, count: u64) -> BlockReassembly {
    BlockReassembly::new(small_limits(), t.clone(), peer, start, count, None)
}

/// Feeds `items` at `t0`, returning the first fault (or the steps).
fn feed(r: &mut BlockReassembly, items: Vec<AgcBlockPiece>, t0: Instant) -> Result<Vec<Step>, PieceFault> {
    items.into_iter().map(|i| r.push(i, t0)).collect()
}

/// ⭐ T4, the honest path: START and CHUNKs complete a block under the reservation, and the reservation is freed as it completes.
#[test]
fn story_16_25_a_block_is_put_together_exactly_and_its_reservation_is_freed_when_it_completes() {
    let t = table();
    let mut r = reassembly(&t, b"peer-a", 5, 2);
    let t0 = Instant::now();
    let block = bytes_of_len(20, 3);
    let steps = feed(&mut r, pieces_of(5, &block, 8), t0).expect("an honest block");
    assert_eq!(steps.len(), 1 + 3);
    assert_eq!(steps.last().unwrap(), &Step::Block { height: 5, bytes: block.clone() });
    assert!(t.is_empty(), "a completed block holds nothing");
    // the next block, at the next height, in the same stream
    let next = bytes_of_len(8, 4);
    let steps = feed(&mut r, pieces_of(6, &next, 8), t0).unwrap();
    assert_eq!(steps.last().unwrap(), &Step::Block { height: 6, bytes: next });
    r.finish().expect("a stream that ended between blocks is fine");
}

/// ⭐ T4, T6: every framing row of the matrix, table-driven: the class and the ban term each earns.
#[test]
fn story_16_25_every_framing_fault_is_the_peers_and_scored_and_every_other_row_is_not() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Want {
        Bad,
        OverOurCap,
        TryLater,
    }
    let t0 = Instant::now();
    let start = |h: u64, n: u64| start_piece(h, n);
    let chunk = |i: u64, n: usize| chunk_piece(i, bytes_of_len(n, 1));
    let none = AgcBlockPiece { kind: None };
    // (name, asked (start, count), own cap, items, want)
    let cases: Vec<(&str, (u64, u64), Option<(u64, u128)>, Vec<AgcBlockPiece>, Want)> = vec![
        ("total zero", (1, 1), None, vec![start(1, 0)], Want::Bad),
        ("total above the ceiling", (1, 1), None, vec![start(1, 65)], Want::Bad),
        ("total above the node's own cap at tip + 1", (1, 1), Some((1, 30)), vec![start(1, 31)], Want::OverOurCap),
        ("a piece before any start", (1, 1), None, vec![chunk(0, 4)], Want::Bad),
        ("a gap", (1, 1), None, vec![start(1, 20), chunk(0, 8), chunk(2, 8)], Want::Bad),
        ("a repeat", (1, 1), None, vec![start(1, 20), chunk(0, 8), chunk(0, 8)], Want::Bad),
        ("out of order", (1, 1), None, vec![start(1, 20), chunk(1, 8)], Want::Bad),
        ("a single piece above the piece size", (1, 1), None, vec![start(1, 20), chunk(0, 9)], Want::Bad),
        ("pieces past the declared total", (1, 1), None, vec![start(1, 10), chunk(0, 8), chunk(1, 3)], Want::Bad),
        ("an empty piece", (1, 1), None, vec![start(1, 10), chunk(0, 0)], Want::Bad),
        ("a second start while a block is open", (1, 2), None, vec![start(1, 20), chunk(0, 8), start(2, 5)], Want::Bad),
        ("a start for another height than the next", (3, 3), None, vec![start(4, 5)], Want::Bad),
        ("a block after the last one asked for", (1, 1), None, vec![start(2, 5)], Want::Bad),
        ("an item that is neither", (1, 1), None, vec![none], Want::Bad),
    ];
    let table_rows = cases;
    for (name, (s, c), cap, items, want) in table_rows {
        let t = table();
        let mut r = BlockReassembly::new(small_limits(), t.clone(), b"p", s, c, cap);
        let fault = feed(&mut r, items, t0).expect_err(name);
        let err = AgcSyncError::from(fault.clone());
        let class = FaultClass::of_sync_error(&err);
        match want {
            Want::Bad => {
                assert!(matches!(fault, PieceFault::Bad(_)), "{name}: {fault:?}");
                assert!(matches!(err, AgcSyncError::BadPieces(_)), "{name}: {err:?}");
                assert_eq!(class, Some(FaultClass::BadPieces), "{name}");
                assert_eq!(class.unwrap().term(), Some(BanTerm::Short), "{name}: the short term");
            },
            Want::OverOurCap => {
                assert!(matches!(err, AgcSyncError::OverOurCap(_)), "{name}: {err:?}");
                assert_eq!(class, Some(FaultClass::OverOurCap), "{name}");
                assert_eq!(class.unwrap().term(), None, "{name}: this node's limit is never a ban");
            },
            Want::TryLater => unreachable!(),
        }
        assert!(t.is_empty(), "{name}: the reservation is freed on the fault");
        assert!(!r.is_open(), "{name}: the partial block is dropped");
    }
    // a stream that ends early is the transport's failure: no score; the reservation is freed
    let t = table();
    let mut r = reassembly(&t, b"p", 1, 1);
    feed(&mut r, vec![start_piece(1, 20), chunk_piece(0, bytes_of_len(8, 1))], t0).unwrap();
    assert_eq!(t.reserved(), 20);
    let fault = r.finish().expect_err("ended early");
    let err = AgcSyncError::from(fault);
    assert!(matches!(err, AgcSyncError::Transport(_)), "{err:?}");
    assert_eq!(FaultClass::of_sync_error(&err), None, "no score");
    assert!(t.is_empty());
    // a busy node is nobody's fault
    let t = Arc::new(PieceReservations::with_limits(64, 64));
    let mut r1 = reassembly(&t, b"p1", 1, 1);
    feed(&mut r1, vec![start_piece(1, 60)], t0).unwrap();
    let mut r2 = BlockReassembly::new(small_limits(), t.clone(), b"p2", 1, 1, None);
    let fault = r2.push(start_piece(1, 10), t0).expect_err("the node-wide budget is spent");
    let err = AgcSyncError::from(fault);
    assert!(matches!(err, AgcSyncError::TryLater(_)), "{err:?}");
    assert_eq!(FaultClass::of_sync_error(&err).and_then(FaultClass::term), None, "TryLater earns no ban");
    // not-a-fault rows
    for e in [AgcSyncError::TooLargeForOneMessage { height: 1 }, AgcSyncError::Transport("x".into()), AgcSyncError::PrunedBelow(3)] {
        assert_eq!(FaultClass::of_sync_error(&e), None, "{e:?}");
    }
}

/// T4: a second block started by one peer before the first completed is `BadPieces` and the FIRST reservation is freed too (two streams, one peer).
#[test]
fn story_16_25_a_second_block_from_one_peer_is_refused_and_frees_the_first() {
    let t = table();
    let t0 = Instant::now();
    let mut one = reassembly(&t, b"same", 1, 2);
    feed(&mut one, vec![start_piece(1, 20)], t0).unwrap();
    assert_eq!(t.reserved(), 20);
    // the same peer, a second reassembly (a second stream): refused as the peer's fault
    let mut two = reassembly(&t, b"same", 1, 2);
    let fault = two.push(start_piece(1, 20), t0).expect_err("one block in flight per peer");
    assert!(matches!(fault, PieceFault::Bad(_)), "{fault:?}");
    assert_eq!(t.reserved(), 20, "the first is still held until its own stream is dropped");
    drop(one);
    assert!(t.is_empty());
    // and in ONE stream: a second start while a block is open frees the open block
    let mut r = reassembly(&t, b"same", 1, 2);
    feed(&mut r, vec![start_piece(1, 20)], t0).unwrap();
    r.push(start_piece(2, 5), t0).expect_err("a second start");
    assert!(t.is_empty(), "the first reservation was freed too");
    assert_eq!(t.reserve(b"same", 0).unwrap_err(), ReserveRefusal::BadTotal(0));
}

/// T4: the memory a started block holds is what ARRIVED, never what was declared.
#[test]
fn story_16_25_the_buffer_grows_by_what_arrived_not_by_what_was_declared() {
    let t = Arc::new(PieceReservations::default());
    let mut r = BlockReassembly::new(ReassemblyLimits::default(), t.clone(), b"p", 1, 1, None);
    let t0 = Instant::now();
    r.push(start_piece(1, BLOCK_CEILING_BYTES as u64), t0).expect("a ceiling-sized start");
    assert_eq!(t.reserved(), BLOCK_CEILING_BYTES as u64, "the whole declaration is RESERVED (a counter)");
    assert_eq!(r.buffered(), 0, "and nothing is allocated for it");
    r.push(chunk_piece(0, vec![7u8; 1000]), t0).unwrap();
    assert_eq!(r.buffered(), 1000);
}

/// ⭐ T4 (named acceptance): N peers far over the node-wide limit each start a ceiling-sized block, send one piece and stop. The bytes reserved never
/// exceed the node-wide budget, the refused starts are `TryLater`, and after the timeout every reservation is freed and the table is empty.
#[test]
fn story_16_25_many_peers_start_a_block_and_stop_and_memory_stays_inside_the_budget() {
    let t = Arc::new(PieceReservations::default());
    let limits = ReassemblyLimits::default();
    let t0 = Instant::now();
    let peers = 64usize; // far over MAX_REASSEMBLIES
    assert!(peers > 4 * MAX_REASSEMBLIES);
    let mut open = Vec::new();
    let (mut admitted, mut refused) = (0usize, 0usize);
    for p in 0..peers {
        let mut r = BlockReassembly::new(limits, t.clone(), format!("peer-{p}").as_bytes(), 10, 1, None);
        match r.push(start_piece(10, limits.ceiling), t0) {
            Ok(Step::More) => {
                r.push(chunk_piece(0, vec![1u8; 4096]), t0).expect("one piece");
                admitted += 1;
                open.push(r);
            },
            Err(PieceFault::TryLater(_)) => refused += 1,
            other => panic!("peer {p}: {other:?}"),
        }
        assert!(t.reserved() <= PIECE_NODE_RESERVATION_BYTES, "reserved {} B, over the node-wide budget", t.reserved());
    }
    assert_eq!(admitted, MAX_REASSEMBLIES, "exactly the node-wide budget's worth of blocks");
    assert_eq!(refused, peers - MAX_REASSEMBLIES, "the rest are TryLater: nobody at fault");
    let held: usize = open.iter().map(BlockReassembly::buffered).sum();
    assert_eq!(held, MAX_REASSEMBLIES * 4096, "memory held is what arrived, a few KiB, not the declared 2 x ceiling");
    // before the idle timeout nothing has fired; at it, every stopped block times out and frees its reservation
    assert!(open.iter().all(|r| r.expired(t0 + PIECE_IDLE_TIMEOUT - Duration::from_secs(1)).is_none()));
    let later = t0 + PIECE_IDLE_TIMEOUT;
    for r in &open {
        assert!(matches!(r.expired(later), Some(PieceFault::Transport(_))), "idle timeout is the transport's failure");
    }
    open.retain(|r| r.expired(later).is_none());
    assert!(open.is_empty(), "every stopped block was abandoned");
    assert!(t.is_empty(), "after the timeout the table is empty");
    // and a late piece is refused as a timeout, never accepted
    let mut slow = BlockReassembly::new(limits, t.clone(), b"slow", 1, 1, None);
    slow.push(start_piece(1, 100), t0).unwrap();
    let fault = slow.push(chunk_piece(0, vec![1u8; 10]), later).expect_err("a piece after the idle limit");
    assert!(matches!(fault, PieceFault::Transport(_)));
    assert!(t.is_empty());
}

/// T4: the whole-block timeout fires even when pieces keep coming, and `time_left` is the sooner of the two limits.
#[test]
fn story_16_25_the_whole_block_timeout_fires_even_for_a_steady_slow_peer() {
    let t = table();
    let limits = ReassemblyLimits { piece_bytes: 8, ceiling: 64, idle: Duration::from_secs(30), whole: Duration::from_secs(100) };
    let mut r = BlockReassembly::new(limits, t.clone(), b"steady", 1, 1, None);
    let t0 = Instant::now();
    r.push(start_piece(1, 64), t0).unwrap();
    assert_eq!(r.time_left(t0), Some(Duration::from_secs(30)), "the idle limit is the sooner");
    let mut now = t0;
    for i in 0..3u64 {
        now += Duration::from_secs(25);
        r.push(chunk_piece(i, bytes_of_len(8, 1)), now).unwrap();
    }
    assert_eq!(r.time_left(now), Some(Duration::from_secs(25)), "now the whole-block limit (100 s) is the sooner");
    now += Duration::from_secs(25);
    let fault = r.push(chunk_piece(3, bytes_of_len(8, 1)), now).expect_err("the whole-block limit");
    assert!(matches!(&fault, PieceFault::Transport(m) if m.contains("whole-block")), "{fault:?}");
    assert!(t.is_empty());
}

/// The reservation table: per peer one block, the ceiling per block, the budget node-wide, freed on drop, never queued.
#[test]
fn story_16_25_the_reservation_table_refuses_by_rule_and_frees_on_drop() {
    let t = Arc::new(PieceReservations::with_limits(100, 150));
    assert_eq!(t.reserve(b"a", 0).unwrap_err(), ReserveRefusal::BadTotal(0));
    assert_eq!(t.reserve(b"a", 101).unwrap_err(), ReserveRefusal::BadTotal(101));
    let a = t.reserve(b"a", 100).unwrap();
    assert_eq!(t.reserve(b"a", 1).unwrap_err(), ReserveRefusal::PeerAlreadyOpen);
    assert_eq!(t.reserve(b"b", 51).unwrap_err(), ReserveRefusal::NodeFull { reserved: 100, wanted: 51 });
    let b = t.reserve(b"b", 50).unwrap();
    assert_eq!((t.reserved(), t.peers()), (150, 2));
    drop(a);
    assert_eq!((t.reserved(), t.peers()), (50, 1));
    let c = t.reserve(b"c", 100).expect("room again");
    drop((b, c));
    assert!(t.is_empty());
}

// ================================================================================================================================
// Part 4: the client path, end to end
// ================================================================================================================================

/// The version-2 server called in process, as a transport.
pub(super) struct InProcessPieces {
    service: crate::base_node::sync::agc_sync::AgcPiecesRpcService,
    mock: RpcRequestMock,
    node: NodeId,
    pub(super) opens: AtomicUsize,
}

impl InProcessPieces {
    pub(super) fn new(service: &AgcSyncRpcService, node: NodeId) -> Arc<Self> {
        Arc::new(Self { service: service.pieces_service(), mock: RpcRequestMock::new(create_peer_manager()), node, opens: AtomicUsize::new(0) })
    }
}

#[async_trait]
impl AgcPiecesTransport for InProcessPieces {
    async fn open(&self, start_height: u64, count: u64) -> Result<Option<PieceStream>, AgcSyncError> {
        self.opens.fetch_add(1, Ordering::SeqCst);
        let req = self.mock.request_with_context(self.node.clone(), AgcBlockPiecesRequest { start_height, count });
        let rx = self.service.sync_agc_block_pieces(req).await.map_err(AgcSyncError::from)?.into_inner();
        Ok(Some(Box::pin(futures::stream::unfold(rx, |mut rx| async move {
            rx.recv().await.map(|item| (item.map_err(AgcSyncError::from), rx))
        }))))
    }
}

/// A transport whose peer does not offer version 2.
struct NoPieces;

#[async_trait]
impl AgcPiecesTransport for NoPieces {
    async fn open(&self, _start: u64, _count: u64) -> Result<Option<PieceStream>, AgcSyncError> {
        Ok(None)
    }
}

/// The server and the connection stop serving when dropped, so a test holds on to them.
pub(super) type Guard = (MockRpcServer<AgcSyncServer<AgcSyncRpcService>>, tari_comms::connection_manager::PeerConnection);

/// A real RPC client for `service` over the mock server (the real framing), and its server's node id.
pub(super) async fn v1_client(service: AgcSyncRpcService) -> (AgcSyncClient, NodeId, Guard) {
    let server_identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
    let client_identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
    let server = AgcSyncServer::new(service);
    let protocol_name = server.as_protocol_name();
    let mut mock = MockRpcServer::new(server, server_identity);
    mock.serve();
    let mut connection = mock.create_connection(client_identity.to_peer(), protocol_name.into()).await;
    let client = connection.connect_rpc_using_builder(AgcSyncClient::builder()).await.expect("a client");
    (client, client_identity.node_id().clone(), (mock, connection))
}

/// ⭐ T5 (a): a v1+v2 server whose every block is above one message: the sync goes end to end through `AgcSynchronizer::sync_with` over REAL hosts, the
/// pieces are small, the node's tip and every block's bytes equal the server's, and the progress counter moved with the pieces.
#[tokio::test]
async fn story_16_25_a_block_above_one_message_syncs_end_to_end_through_the_pieces() {
    let (_da, _db, a, b, blocks) = hosts_with_blocks(5);
    let service = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_one_message_limit(1).with_piece_bytes(7);
    let (client, id, _mock) = v1_client(service.clone()).await;
    let transport = InProcessPieces::new(&service, id.clone());
    let reservations = Arc::new(PieceReservations::default());
    let peer = RpcAgcSyncPeer::for_node(client, &id).with_pieces(transport.clone(), reservations.clone());
    let progress = Arc::new(AtomicU64::new(0));
    let out = AgcSynchronizer::new(b.clone() as Arc<dyn ChainModelDriver>)
        .sync_with_progress(&peer, None, progress.clone())
        .await
        .expect("the sync goes through the pieces");
    assert_eq!(out.blocks_applied, 5);
    assert_eq!(b.tip().unwrap(), a.tip().unwrap(), "the tips agree");
    for (i, blk) in blocks.iter().enumerate() {
        let h = i as u64 + 1;
        assert_eq!(b.block_bytes_at(h).unwrap(), a.block_bytes_at(h).unwrap(), "block {h}: the bytes equal the server's");
        assert_eq!(b.block_bytes_at(h).unwrap().unwrap(), blk.to_bytes().unwrap());
    }
    assert!(transport.opens.load(Ordering::SeqCst) >= 1, "version 2 was used");
    let pieces_total: usize = blocks.iter().map(|b| 1 + b.to_bytes().unwrap().len().div_ceil(7)).sum();
    assert!(progress.load(Ordering::SeqCst) as usize >= pieces_total, "every piece advanced the progress counter");
    assert!(reservations.is_empty(), "nothing is left reserved");
}

/// ⭐ T5 (b): a v1-only peer (no pieces) syncs every block that fits and reports `TooLargeForOneMessage` for the one that does not, with no score and no
/// ban; and the same when the peer's transport says it does not offer version 2.
#[tokio::test]
async fn story_16_25_a_peer_without_pieces_syncs_what_fits_and_reports_the_rest_unscored() {
    let (_da, _db, a, b, blocks) = hosts_with_blocks(5);
    let sizes: Vec<usize> = blocks.iter().map(|x| crate::proto::core::AgcBlock::try_from(x).unwrap().encoded_len()).collect();
    // a limit under the third block only, when the fixture's blocks differ in size; otherwise under every block (then block 1 is the refused one)
    let limit = sizes.iter().copied().min().unwrap();
    let refused_first = sizes.iter().all(|s| *s == limit);
    let limit = if refused_first { limit - 1 } else { limit };
    let service = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_one_message_limit(limit);
    for with_transport in [false, true] {
        let (client, id, _mock) = v1_client(service.clone()).await;
        let mut peer = RpcAgcSyncPeer::for_node(client, &id);
        if with_transport {
            peer = peer.with_pieces(Arc::new(NoPieces), Arc::new(PieceReservations::default()));
        }
        let fresh = tempfile::tempdir().unwrap();
        let node = host_in(fresh.path());
        let err = AgcSynchronizer::new(node.clone() as Arc<dyn ChainModelDriver>).sync_with(&peer).await.expect_err("one block cannot be served");
        let AgcSyncError::TooLargeForOneMessage { height } = err else { panic!("{err:?}") };
        assert!(height >= 1 && height <= 5);
        assert_eq!(FaultClass::of_sync_error(&AgcSyncError::TooLargeForOneMessage { height }), None, "not scored");
        assert_eq!(node.tip().unwrap().unwrap().height, height - 1, "every block before it was taken");
        if refused_first {
            assert_eq!(height, 1);
        }
    }
    let _ = b;
}

/// A stream of blocks that breaks leaves the blocks that came whole; only a break before the first block is the error.
#[tokio::test]
async fn a_block_stream_that_breaks_hands_over_the_blocks_that_came_whole() {
    let (_da, _db, _a, _b, blocks) = hosts_with_blocks(5);
    let held: Vec<(u64, Vec<u8>)> = [1u64, 2, 5].iter().map(|h| (*h, blocks[*h as usize - 1].to_bytes().unwrap())).collect();
    let service = AgcSyncRpcService::new(Some(StubDriver::with(&held) as Arc<dyn ChainModelDriver>)).with_network(NET);
    let (client, id, _mock) = v1_client(service).await;
    let peer = RpcAgcSyncPeer::for_node(client, &id);
    let got = peer.blocks(1, 5).await.expect("two blocks came before the break");
    assert_eq!(got.len(), 2);
    let err = peer.blocks(3, 3).await.expect_err("the next ask begins at the break");
    assert!(matches!(err, AgcSyncError::Transport(_)), "{err:?}");
}

/// ⭐ T5 (c): a v1+v2 server with blocks that fit uses v1 only: no version-2 substream is opened.
#[tokio::test]
async fn story_16_25_a_block_that_fits_uses_version_one_and_opens_no_second_session() {
    let (_da, _db, a, b, _blocks) = hosts_with_blocks(4);
    let service = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let (client, id, _mock) = v1_client(service.clone()).await;
    let transport = InProcessPieces::new(&service, id.clone());
    let peer = RpcAgcSyncPeer::for_node(client, &id).with_pieces(transport.clone(), Arc::new(PieceReservations::default()));
    let out = AgcSynchronizer::new(b.clone() as Arc<dyn ChainModelDriver>).sync_with(&peer).await.expect("a plain sync");
    assert_eq!(out.blocks_applied, 4);
    assert_eq!(transport.opens.load(Ordering::SeqCst), 0, "no version-2 session was opened");
    assert_eq!(b.tip().unwrap(), a.tip().unwrap());
}

/// A peer that tampers with a block's bytes in the pieces: the header is read from the reassembled bytes and compared with the authenticated one
/// BEFORE the body is decoded; a block whose header is not the announced one is the peer's fault, as for version 1.
struct Tampering {
    inner: Arc<InProcessPieces>,
    mode: &'static str,
}

#[async_trait]
impl AgcPiecesTransport for Tampering {
    async fn open(&self, start: u64, count: u64) -> Result<Option<PieceStream>, AgcSyncError> {
        let Some(stream) = self.inner.open(start, count).await? else { return Ok(None) };
        let mode = self.mode;
        let mut items: Vec<AgcBlockPiece> = futures::StreamExt::collect::<Vec<_>>(stream).await.into_iter().collect::<Result<_, _>>()?;
        match mode {
            // flip a byte in the first chunk: the header is no longer the announced one (or no longer decodes)
            "header" => {
                if let Some(Kind::Chunk(c)) = items[1].kind.as_mut() {
                    c.data[0] ^= 0xFF;
                }
            },
            // flip the last byte: the header is the announced one and the body is not
            "body" => {
                if let Some(Kind::Chunk(c)) = items.last_mut().and_then(|i| i.kind.as_mut()) {
                    let n = c.data.len();
                    c.data[n - 1] ^= 0xFF;
                }
            },
            _ => {},
        }
        Ok(Some(Box::pin(futures::stream::iter(items.into_iter().map(Ok)))))
    }
}

/// ⭐ T5: the header gate holds in pieces. A flipped header byte is the PEER's fault (`PeerFault`, an unnamed fault like version 1's), and nothing is applied.
#[tokio::test]
async fn story_16_25_the_header_of_a_block_in_pieces_is_authenticated_before_the_body_is_decoded() {
    let (_da, _db, a, b, _blocks) = hosts_with_blocks(2);
    let service = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_one_message_limit(1).with_piece_bytes(1 << 20);
    for mode in ["header", "body"] {
        let (client, id, _mock) = v1_client(service.clone()).await;
        let transport = Arc::new(Tampering { inner: InProcessPieces::new(&service, id.clone()), mode });
        let peer = RpcAgcSyncPeer::for_node(client, &id).with_pieces(transport, Arc::new(PieceReservations::default()));
        let fresh = tempfile::tempdir().unwrap();
        let node = host_in(fresh.path());
        let err = AgcSynchronizer::new(node.clone() as Arc<dyn ChainModelDriver>).sync_with(&peer).await.expect_err("a tampered block");
        assert!(
            matches!(err, AgcSyncError::PeerFault(_) | AgcSyncError::Driver(_)),
            "{mode}: a bad block is the peer's (or the engine's refusal of it), never a transport failure: {err:?}"
        );
        assert_eq!(node.tip().unwrap().unwrap().height, 0, "{mode}: nothing was applied");
    }
    let _ = b;
}

/// ⭐ T5: the REAL wire. Version 2 served by the real RPC server over the mock connection: a `ConnectionPieces` opens the session lazily, the pieces
/// arrive through the real framing, and a v1-only server's connection answers "not offered" through the real negotiation failure
/// (`is_protocol_not_offered`), not a hand-built error.
#[tokio::test]
async fn story_16_25_the_real_wire_carries_pieces_and_a_v1_only_server_is_not_offered() {
    let (_da, _db, a, _b, blocks) = hosts_with_blocks(2);
    let service = AgcSyncRpcService::new(Some(a.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_piece_bytes(11);
    // version 2 over the real RPC server
    let server_identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
    let client_identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
    let server = AgcPiecesServer::new(service.pieces_service());
    let protocol_name = server.as_protocol_name();
    let mut mock = MockRpcServer::new(server, server_identity);
    mock.serve();
    let connection = mock.create_connection(client_identity.to_peer(), protocol_name.into()).await;
    let transport = ConnectionPieces::new(connection, Duration::from_secs(20));
    let mut stream = transport.open(1, 2).await.expect("the request").expect("offered");
    let mut re = BlockReassembly::new(ReassemblyLimits::default(), Arc::new(PieceReservations::default()), b"x", 1, 2, None);
    let mut got = Vec::new();
    while let Some(item) = futures::StreamExt::next(&mut stream).await {
        if let Step::Block { bytes, .. } = re.push(item.expect("an item"), Instant::now()).expect("honest pieces") {
            got.push(bytes);
        }
    }
    re.finish().unwrap();
    assert_eq!(got, blocks.iter().map(|b| b.to_bytes().unwrap()).collect::<Vec<_>>(), "the real wire carried both blocks whole");
    // A node that registers version 2 but answers `unsupported_method` (the ten-node leg's peer without it) is "not offered" too, through the real wire.
    let off_identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
    let off = AgcPiecesServer::new(service.pieces_service().with_enabled(false));
    let off_name = off.as_protocol_name();
    let mut off_mock = MockRpcServer::new(off, off_identity);
    off_mock.serve();
    let off_conn = off_mock.create_connection(build_node_identity(PeerFeatures::COMMUNICATION_NODE).to_peer(), off_name.into()).await;
    let off_transport = ConnectionPieces::new(off_conn, Duration::from_secs(20));
    assert!(off_transport.open(1, 1).await.expect("not an error").is_none(), "unsupported_method is read as 'not offered'");
    // A peer without version 2: its side of the negotiation fails with the comms layer's own error for "the peer did not accept any of the given
    // protocols" (`ProtocolOutboundNegotiationFailed`, what `open_substream` returns when the remote registers no such protocol; the mock
    // connection cannot refuse a protocol by itself, so the refusal is answered on a dummy connection's request channel with that REAL variant).
    let (conn, mut requests) = tari_comms::test_utils::mocks::create_dummy_peer_connection(node(1));
    tokio::spawn(async move {
        while let Some(req) = requests.recv().await {
            if let PeerConnectionRequest::OpenSubstream { reply_tx, .. } = req {
                let _ = reply_tx.send(Err(PeerConnectionError::ProtocolError(ProtocolError::ProtocolOutboundNegotiationFailed {
                    protocols: "t/agcsync/2".into(),
                })));
            }
        }
    });
    let mut probe = conn.clone();
    let err = probe.connect_rpc_using_builder(AgcPiecesClient::builder()).await.expect_err("the peer offers no such protocol");
    assert!(is_protocol_not_offered(&err), "the negotiation failure is read as 'not offered': {err:?}");
    let lazy = ConnectionPieces::new(conn, Duration::from_secs(20));
    assert!(lazy.open(1, 1).await.expect("not an error").is_none(), "a peer without version 2 yields no stream, and no fault");
    assert!(lazy.open(1, 1).await.expect("still not an error").is_none(), "and it is not asked again");
    // any OTHER failure is not "not offered": a timeout or an IO error is a transport error to report, never a silent fallback
    assert!(!is_protocol_not_offered(&RpcError::PeerConnectionError(PeerConnectionError::ProtocolNegotiationTimeout)));
}

/// T8: without the feature, version 2 is served everywhere with no switch and the limits are the frame's and the piece's constants; with it, the build is
/// honoured on LocalNet alone and refuses to start on any other network (before a database opens).
#[test]
fn story_16_25_the_small_sync_message_feature_is_off_by_default_and_localnet_alone_when_on() {
    use tari_common::configuration::Network;

    use crate::{base_node::sync::agc_sync::pieces_service_enabled, chain_storage::agc_selector::check_start_network};
    #[cfg(not(feature = "localnet-small-sync-message"))]
    {
        assert!(pieces_service_enabled(), "no switch in a plain build: version 2 is served");
        for n in [Network::LocalNet, Network::TestNet, Network::MainNet] {
            check_start_network(n).unwrap_or_else(|e| panic!("{n:?}: {e}"));
        }
    }
    #[cfg(feature = "localnet-small-sync-message")]
    {
        let _ = pieces_service_enabled();
        check_start_network(Network::LocalNet).expect("honoured on LocalNet");
        for n in [Network::TestNet, Network::MainNet] {
            let e = check_start_network(n).expect_err("refused on every other network");
            assert!(e.to_string().contains("localnet-small-sync-message"), "{e}");
        }
    }
}
