// Copyright 2026. The AggoraCoin Project
//
// Story 2.6j (D-105): the tests of **AGC's chain between peers**: the sync server (`AgcSyncRpcService`), the synchronizer
// (`AgcSynchronizer`), the announced-block handler (`AgcAnnounceHandler`), the engine's header-first gate on the byte door (DW-236)
// and the async bound on the driver (DW-235). Names start `agc_sync_` / `agc_gate_`.
//
// Every node here is a REAL `ChainModelHost` over LMDB; the peer is the REAL `AgcSyncRpcService` called in
// process (the same code the RPC server runs, through the generated trait), so a sync here is the sync code, not a stand-in.
// The blocks are built in the test by a twin engine (coinbase-only, where the real payment validator is behind the door).
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use async_trait::async_trait;
use tari_comms::protocol::rpc::{mock::RpcRequestMock, RpcStatusCode};

use super::*;
use crate::{
    base_node::{
        comms_interface::{AgcAnnounceHandler, AgcAnnounceError, AgcAnnounceOutcome},
        sync::agc_sync::{
            AgcSyncError,
            AgcSyncPeer,
            AgcSyncRpcService,
            AgcSyncService,
            AgcSyncState,
            AgcSynchronizer,
            MAX_AGC_SYNC_BLOCKS,
        },
    },
    chain_storage::{
        agc_block_store::KeptBlockStore,
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, DrivenReorg, DriverError},
    },
    proto,
    proto::base_node::{AgcFindChainSplitRequest, AgcChainPoint, AgcSyncBlocksRequest, AgcSyncHeadersRequest},
    test_helpers::create_peer_manager,
};

fn rules_flag_true() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn state_true() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules_flag_true(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx())
        .expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn bytes_of(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| b.to_bytes().expect("bytes")).collect()
}

/// A real host over LMDB in `dir` with its genesis applied (or already there, on a restart).
fn host_in(dir: &std::path::Path) -> Arc<ChainModelHost> {
    let host = ChainModelHost::start(NET, rules_flag_true(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    if host.tip().expect("tip").is_none() {
        host.apply_genesis().expect("genesis");
    }
    Arc::new(host)
}

fn driver_of(h: &Arc<ChainModelHost>) -> Arc<dyn ChainModelDriver> {
    h.clone()
}

fn apply_all(h: &ChainModelHost, blocks: &[AgcBlock]) {
    for b in blocks {
        h.apply_block_bytes(b.to_bytes().unwrap()).expect("the host applies a valid block");
    }
}

/// The real server, called in process through the generated trait.
pub(super) struct ServicePeer {
    service: AgcSyncRpcService,
    mock: RpcRequestMock,
    blocks_asked: AtomicUsize,
}

impl ServicePeer {
    pub(super) fn new(host: &Arc<ChainModelHost>) -> Self {
        Self {
            service: AgcSyncRpcService::new(Some(driver_of(host))),
            mock: RpcRequestMock::new(create_peer_manager()),
            blocks_asked: AtomicUsize::new(0),
        }
    }
}

fn status(e: tari_comms::protocol::rpc::RpcStatus) -> AgcSyncError {
    AgcSyncError::Transport(e.to_string())
}

#[async_trait]
impl AgcSyncPeer for ServicePeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        let r = self.service.get_agc_tip(self.mock.request_with_context(Default::default(), ())).await.map_err(status)?.into_message();
        Ok(r.has_tip.then(|| (r.height, FixedHash::try_from(r.hash.as_slice()).unwrap())))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        let msg = AgcFindChainSplitRequest {
            points: points.into_iter().map(|(height, h)| AgcChainPoint { height, hash: h.to_vec() }).collect(),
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
        let req = self.mock.request_with_context(Default::default(), AgcSyncHeadersRequest { start_height, count });
        let mut rx = self.service.sync_agc_headers(req).await.map_err(status)?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(status)?);
        }
        Ok(out)
    }

    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.blocks_asked.fetch_add(1, Ordering::SeqCst);
        let req = self.mock.request_with_context(Default::default(), AgcSyncBlocksRequest { start_height, count });
        let mut rx = self.service.sync_agc_blocks(req).await.map_err(status)?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(status)?);
        }
        Ok(out)
    }
}

/// Reopens a host's directory as an engine and checks it is aligned. The host must be dropped first (one open of an LMDB path).
fn reopened_aligned(dir: &std::path::Path) -> AgcChainState<ModelCheck> {
    let s = AgcChainState::open_with(
        NET,
        rules_flag_true(),
        Box::new(LmdbAtomicStore::open(crate::chain_storage::agc_selector::agc_state_dir_in(dir), LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    )
    .expect("reopen");
    s.check_aligned().expect("the reopened store is aligned");
    s
}

fn assert_same_chain(a: &AgcChainState<ModelCheck>, b: &AgcChainState<ModelCheck>) {
    assert_eq!(a.tip().unwrap(), b.tip().unwrap(), "same tip");
    assert_eq!(a.note_root().unwrap(), b.note_root().unwrap(), "same note root");
    assert_same_rows(&a.snapshot().unwrap(), &b.snapshot().unwrap(), "two nodes that synced hold the same rows, byte for byte");
}

// ---- the two-node sync ---------------------------------------------------------------------------------------------

/// ⭐ **The acceptance test.** Node B has only its genesis; node A has a chain. B syncs from A through the REAL sync code (the real
/// server, the real synchronizer, the real driver on both sides), and the two `AgcChainState`s agree byte for byte
/// (`check_aligned` on both, then every row compared).
#[tokio::test]
async fn agc_sync_a_node_catches_up_to_a_peer_and_the_two_states_agree_byte_for_byte() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 7, 10);
    {
        let a = host_in(da.path());
        apply_all(&a, &blocks);
        let b = host_in(db_.path());
        let peer = ServicePeer::new(&a);
        let sync = AgcSynchronizer::new(driver_of(&b));
        assert_eq!(sync.state(), AgcSyncState::Idle);

        let out = sync.sync_with(&peer).await.expect("the sync runs");
        assert_eq!(out.blocks_applied, 7);
        assert_eq!(out.reorg_fork_height, None, "an extension, not a reorg");
        assert!(!out.peer_not_heavier);
        assert_eq!(out.tip.height, 7);
        assert_eq!(out.tip, a.tip().unwrap().unwrap(), "the same tip as the peer");
        assert_eq!(sync.state(), AgcSyncState::Idle, "and the machine is back at rest");

        // Again: already level, nothing to do, nothing asked of the peer's blocks.
        let asked = peer.blocks_asked.load(Ordering::SeqCst);
        let again = sync.sync_with(&peer).await.expect("level");
        assert_eq!(again.blocks_applied, 0);
        assert_eq!(peer.blocks_asked.load(Ordering::SeqCst), asked, "a level node downloads no body");

        // B keeps what it took, so it can serve it on (a restart of B is below).
        assert!(b.block_bytes_at(7).unwrap().is_some());
    }
    let (sa, sb) = (reopened_aligned(da.path()), reopened_aligned(db_.path()));
    assert_same_chain(&sa, &sb);
    assert_same_chain(&sb, &twin);
}

/// A chain longer than one request's worth of blocks is taken across requests (the server's `MAX_AGC_SYNC_BLOCKS`).
#[tokio::test]
async fn agc_sync_takes_a_chain_longer_than_one_blocks_request_across_several() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let n = MAX_AGC_SYNC_BLOCKS + 5;
    let mut twin = state_true();
    let blocks = extend(&mut twin, n, 10);
    let a = host_in(da.path());
    apply_all(&a, &blocks);
    let b = host_in(db_.path());
    let peer = ServicePeer::new(&a);
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.expect("sync");
    assert_eq!(out.blocks_applied, n);
    assert!(peer.blocks_asked.load(Ordering::SeqCst) >= 2, "more than one blocks request");
    assert_eq!(b.tip().unwrap(), a.tip().unwrap());
}

/// **A fork.** Both nodes share `common` blocks; A then built a longer branch than B did. B syncs from A: header-first, then a
/// reorg through fork choice (the ONE comparer), and afterwards B holds A's chain, in its engine AND in what it serves.
#[tokio::test]
async fn agc_sync_a_node_on_a_shorter_fork_reorganises_onto_the_peers_heavier_chain() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states_true_j(3);
    let a_branch = extend(&mut x, 5, 50);
    let b_branch = extend(&mut y, 2, 70);
    {
        let a = host_in(da.path());
        apply_all(&a, &common);
        apply_all(&a, &a_branch);
        let b = host_in(db_.path());
        apply_all(&b, &common);
        apply_all(&b, &b_branch);
        assert_ne!(a.tip().unwrap(), b.tip().unwrap());

        let peer = ServicePeer::new(&a);
        let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.expect("sync");
        assert_eq!(out.reorg_fork_height, Some(3), "the chains parted after the common blocks");
        assert_eq!(out.blocks_applied, 5);
        assert_eq!(b.tip().unwrap(), a.tip().unwrap());
        // What B serves now is the new branch, not the one it abandoned.
        for (i, blk) in a_branch.iter().enumerate() {
            assert_eq!(b.block_bytes_at(4 + i as u64).unwrap().unwrap(), blk.to_bytes().unwrap(), "height {}", 4 + i);
        }
    }
    assert_same_chain(&reopened_aligned(da.path()), &reopened_aligned(db_.path()));
}

/// A peer whose chain is NOT stronger is not a fault and takes nothing: B has the longer fork.
#[tokio::test]
async fn agc_sync_a_peer_with_a_lighter_fork_is_not_a_fault_and_takes_nothing() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states_true_j(3);
    let a_branch = extend(&mut x, 2, 50);
    let b_branch = extend(&mut y, 5, 70);
    let a = host_in(da.path());
    apply_all(&a, &common);
    apply_all(&a, &a_branch);
    let b = host_in(db_.path());
    apply_all(&b, &common);
    apply_all(&b, &b_branch);
    let before = b.tip().unwrap();
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&ServicePeer::new(&a)).await.expect("not an error");
    assert!(out.peer_not_heavier);
    assert_eq!((out.blocks_applied, out.reorg_fork_height), (0, None));
    assert_eq!(b.tip().unwrap(), before, "B's chain is untouched");
}

/// A peer that is simply behind us: nothing to take.
#[tokio::test]
async fn agc_sync_a_peer_behind_us_costs_us_no_body() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 4, 10);
    let a = host_in(da.path());
    apply_all(&a, &blocks[..2]);
    let b = host_in(db_.path());
    apply_all(&b, &blocks);
    let peer = ServicePeer::new(&a);
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.unwrap();
    assert_eq!((out.blocks_applied, out.peer_not_heavier), (0, false));
    assert_eq!(peer.blocks_asked.load(Ordering::SeqCst), 0);
}

fn two_states_true_j(common: u64) -> (AgcChainState<ModelCheck>, AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let mut x = state_true();
    let blocks = extend(&mut x, common, 10);
    let mut y = state_true();
    for b in &blocks {
        y.apply_block(b).unwrap();
    }
    (x, y, blocks)
}

/// **The block store survives a restart**: a node that restarts still serves what it kept.
#[test]
fn agc_sync_the_blocks_a_node_kept_are_served_after_a_restart_and_only_if_they_are_the_chains() {
    let dir = tempfile::tempdir().unwrap();
    let mut twin = state_true();
    let blocks = extend(&mut twin, 3, 10);
    {
        let h = host_in(dir.path());
        apply_all(&h, &blocks);
        assert_eq!(h.block_bytes_at(2).unwrap().unwrap(), blocks[1].to_bytes().unwrap());
        assert_eq!(h.block_bytes_at(0).unwrap(), None, "the genesis is never served");
        assert_eq!(h.block_bytes_at(4).unwrap(), None, "nor a height above the tip");
    }
    let h = host_in(dir.path());
    assert_eq!(h.tip().unwrap().unwrap().height, 3);
    assert_eq!(h.block_bytes_at(3).unwrap().unwrap(), blocks[2].to_bytes().unwrap(), "kept on disk across a restart");
    // A kept file that is not the chain's block at its height is not served (a stale or damaged copy).
    let wrong = blocks[0].to_bytes().unwrap();
    KeptBlockStore::in_directory(KeptBlockStore::dir_in(dir.path())).unwrap().put(3, &wrong).unwrap();
    assert_eq!(h.block_bytes_at(3).unwrap(), None, "checked against the chain index on every read");
}

// ---- the server's own bounds ------------------------------------------------------------------------------------------

/// Flag false: every method answers `not_implemented`, and nothing is read.
#[tokio::test]
async fn agc_sync_with_no_chain_model_every_method_is_not_implemented() {
    let svc = AgcSyncRpcService::new(None);
    let mock = RpcRequestMock::new(create_peer_manager());
    let e = svc.get_agc_tip(mock.request_with_context(Default::default(), ())).await.unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotImplemented);
    let e = svc
        .sync_agc_blocks(mock.request_with_context(Default::default(), AgcSyncBlocksRequest { start_height: 1, count: 1 }))
        .await
        .map(|_| ())
        .unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotImplemented);
}

/// The server clamps what a requester asks for and refuses what no honest node sends.
#[tokio::test]
async fn agc_sync_the_server_clamps_ranges_and_refuses_malformed_requests() {
    let dir = tempfile::tempdir().unwrap();
    let mut twin = state_true();
    let blocks = extend(&mut twin, 5, 10);
    let a = host_in(dir.path());
    apply_all(&a, &blocks);
    let peer = ServicePeer::new(&a);

    // A huge count is clamped to the tip.
    assert_eq!(peer.blocks(1, u64::MAX).await.unwrap().len(), 5);
    assert_eq!(peer.headers(3, 1_000_000).await.unwrap().len(), 3);
    // A start above the tip is an empty answer, not an error.
    assert!(peer.blocks(99, 5).await.unwrap().is_empty());
    // The genesis is never served.
    let e = peer.blocks(0, 1).await.unwrap_err();
    assert!(e.to_string().to_lowercase().contains("genesis"), "{e}");

    // A find request with no points, or points that do not descend, is a bad request.
    let svc = &peer.service;
    for points in [
        vec![],
        vec![AgcChainPoint { height: 1, hash: vec![0; 32] }, AgcChainPoint { height: 2, hash: vec![0; 32] }],
        (0..200).map(|i| AgcChainPoint { height: 1000 - i, hash: vec![0; 32] }).collect(),
        vec![AgcChainPoint { height: 3, hash: vec![0; 31] }],
    ] {
        let req = peer.mock.request_with_context(Default::default(), AgcFindChainSplitRequest { points });
        let e = svc.find_agc_chain_split(req).await.unwrap_err();
        assert_eq!(e.as_status_code(), RpcStatusCode::BadRequest);
    }
    // A point the server does not hold is simply "not found", and a point it holds is found.
    let tip = a.tip().unwrap().unwrap();
    assert_eq!(peer.find_split(vec![(9, FixedHash::from([1u8; 32])), (tip.height, tip.hash)]).await.unwrap(), Some(tip.height));
    assert_eq!(peer.find_split(vec![(tip.height, FixedHash::from([1u8; 32]))]).await.unwrap(), None);
}

// ---- a hostile peer ----------------------------------------------------------------------------------------------------

/// Wraps a real peer and lets a test tamper with what it sends.
struct Tampered {
    inner: ServicePeer,
    swap_header_at: Option<usize>,
    swap_block_with: Option<proto::core::AgcBlock>,
    blocks_asked: AtomicUsize,
}

#[async_trait]
impl AgcSyncPeer for Tampered {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }
    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        let mut h = self.inner.headers(s, c).await?;
        if let Some(i) = self.swap_header_at {
            // A header that chains but whose proof of work is for another header.
            let mut hdr = AgcBlockHeader::try_from(h[i].clone()).unwrap();
            hdr.nonce = hdr.nonce.wrapping_add(1);
            h[i] = proto::core::AgcBlockHeader::from(&hdr);
        }
        Ok(h)
    }
    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.blocks_asked.fetch_add(1, Ordering::SeqCst);
        let mut b = self.inner.blocks(s, c).await?;
        if let (Some(other), false) = (&self.swap_block_with, b.is_empty()) {
            b[0] = other.clone();
        }
        Ok(b)
    }
}

/// ⭐ **DW-236, the header-first order.** A peer whose headers do not carry the proof of work they claim is refused at the
/// headers: this node never asks it for a single body.
#[tokio::test]
async fn agc_sync_a_peer_without_the_work_for_its_headers_is_refused_before_any_body_is_asked_for() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 4, 10);
    let a = host_in(da.path());
    apply_all(&a, &blocks);
    let b = host_in(db_.path());
    let peer = Tampered { inner: ServicePeer::new(&a), swap_header_at: Some(3), swap_block_with: None, blocks_asked: AtomicUsize::new(0) };
    let err = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.expect_err("the headers do not hold up");
    assert!(matches!(err, AgcSyncError::PeerFault(_)), "{err:?}");
    assert_eq!(peer.blocks_asked.load(Ordering::SeqCst), 0, "not one body was asked for");
    assert_eq!(b.tip().unwrap().unwrap().height, 0, "and nothing was applied");
}

/// A block that is not the block its (already authenticated) header announced is refused before its payments are decoded.
#[tokio::test]
async fn agc_sync_a_block_that_is_not_the_one_its_header_announced_is_refused() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 3, 10);
    let mut other = state_true();
    let foreign = extend(&mut other, 3, 90);
    let a = host_in(da.path());
    apply_all(&a, &blocks);
    let b = host_in(db_.path());
    let swap = proto::core::AgcBlock::try_from(&foreign[0]).unwrap();
    let peer = Tampered { inner: ServicePeer::new(&a), swap_header_at: None, swap_block_with: Some(swap), blocks_asked: AtomicUsize::new(0) };
    let err = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.expect_err("a different block");
    assert!(matches!(err, AgcSyncError::PeerFault(ref m) if m.contains("announced")), "{err:?}");
    assert_eq!(b.tip().unwrap().unwrap().height, 0);
}

// ---- the engine's gate on the byte door (DW-236) -------------------------------------------------------------------------

/// ⭐ **DW-236 (a): proof of work FIRST on the byte door.** A branch whose chain is fine and whose header has a proof of work that is
/// not its own, followed by bytes that could not decode as payments: the refusal is the HEADER's, and it cost one verification (the
/// first bad header stops the walk), never a payment decode.
#[test]
fn agc_gate_the_byte_door_proves_every_header_before_it_decodes_any_body() {
    let mut s = state_true();
    let common = extend(&mut s, 3, 10);
    // The branch is built on the common prefix by a twin that has applied it.
    let mut twin = state_true();
    for b in &common {
        twin.apply_block(b).unwrap();
    }
    let good = extend(&mut twin, 2, 40);
    let bad = build(&mut twin, Build { pow_for_other: true, ..Build::new(Vec::new(), 60) });
    let mut bad_bytes = borsh::to_vec(&bad.header).unwrap();
    bad_bytes.extend_from_slice(&[0xCD; 4_000]); // "payments" that decode to nothing: the old door met THIS first
    let branch = vec![good[0].to_bytes().unwrap(), good[1].to_bytes().unwrap(), bad_bytes];

    let pow = s.hooks.pow_verifications.get();
    let before = fingerprint(&s);
    let err = s.choose_fork_bytes(3, &branch).expect_err("a header without its proof of work");
    assert!(matches!(err, AgcStateError::Header(_)), "the header's refusal, not a body decode: {err:?}");
    assert_eq!(s.hooks.pow_verifications.get() - pow, 3, "two good headers and the bad one: three proofs, no more");
    assert_eq!(fingerprint(&s), before);

    // The same through the reorg door.
    let old = bytes_of(&[]);
    let err = s.reorg_or_restore_bytes(3, &branch, &old).expect_err("same refusal");
    assert!(matches!(err, AgcStateError::Header(_)), "{err:?}");
}

/// A branch of junk headers costs the sender what it cost: the first bad header ends the walk, however many follow.
#[test]
fn agc_gate_a_branch_of_junk_costs_one_proof_not_one_per_block() {
    let mut s = state_true();
    extend(&mut s, 2, 10);
    // A chain of valid-looking but unproven headers on the tip: only the first is checked.
    let tip = s.tip().unwrap().unwrap();
    let proto = build(&mut s, Build { pow_for_other: true, ..Build::new(Vec::new(), 30) });
    let mut branch = Vec::new();
    for i in 0..50u64 {
        let mut h = proto.header.clone();
        h.height = tip.height + 1 + i;
        let mut bytes = borsh::to_vec(&h).unwrap();
        bytes.extend_from_slice(&[0xEE; 2_000]);
        branch.push(bytes);
    }
    let pow = s.hooks.pow_verifications.get();
    let err = s.choose_fork_bytes(tip.height, &branch).expect_err("junk");
    // Block 0 chains and is the only one whose proof is looked at; block 1 does not chain from block 0's hash.
    assert!(matches!(err, AgcStateError::Header(_) | AgcStateError::BranchDoesNotChain { .. }), "{err:?}");
    assert!(s.hooks.pow_verifications.get() - pow <= 1, "at most one proof for fifty junk blocks");
}

/// ⭐ **DW-236 (a): the total-bytes cap**, from lengths alone: no header is read, no proof is checked.
#[test]
fn agc_gate_a_branch_over_the_total_bytes_cap_is_refused_from_its_lengths_alone() {
    let mut s = state_true();
    let mut twin = state_true();
    let branch = extend(&mut twin, 4, 10);
    let bytes = bytes_of(&branch);
    let one: u128 = bytes[0].len() as u128;
    s.set_max_branch_bytes(one * 3);
    let pow = s.hooks.pow_verifications.get();
    let err = s.choose_fork_bytes(0, &bytes).expect_err("four blocks do not fit three blocks' bytes");
    assert!(matches!(err, AgcStateError::OverTheByteCap { .. }), "{err:?}");
    assert_eq!(s.hooks.pow_verifications.get(), pow, "no proof of work was looked at");
    // The same branch, three blocks, fits.
    assert!(s.choose_fork_bytes(0, &bytes[..3]).is_ok());
    // And the old branch the caller holds is held to the same total.
    let err = s.reorg_or_restore_bytes(0, &bytes[..1], &bytes).expect_err("the old branch is capped too");
    assert!(matches!(err, AgcStateError::OverTheByteCap { .. }), "{err:?}");
}

/// ⭐ **I-10 / D-26, the property:** one peer cannot make this node do work it did not pay for. A branch an attacker can make for
/// free (every header without its proof of work) is refused having cost at most one proof; a branch that costs the attacker real
/// work is the only kind that costs this node more. (The total-bytes bound above is the memory half.)
#[test]
fn agc_gate_the_cost_of_a_refused_branch_is_bounded_by_the_work_the_sender_paid() {
    let mut s = state_true();
    let mut twin = state_true();
    let honest = extend(&mut twin, 6, 10);
    let pow = s.hooks.pow_verifications.get();
    s.choose_fork_bytes(0, &bytes_of(&honest)).expect("an honest branch is judged");
    // Story 12.2 (D-55 §B.3): the gate's measurement is remembered, so fork choice re-compares and re-hashes nothing: one hash a header.
    assert_eq!(s.hooks.pow_verifications.get() - pow, 6, "six headers, six RandomX hashes, however many doors they pass");
}

/// The header-first gate a sync calls: chained, proved, and nothing written.
#[test]
fn agc_gate_check_headers_bytes_accepts_proven_headers_and_refuses_the_rest_without_writing() {
    let s = state_true();
    let mut twin = state_true();
    let blocks = extend(&mut twin, 3, 10);
    let headers: Vec<Vec<u8>> = blocks.iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect();
    let before = fingerprint(&s);
    s.check_headers_bytes(0, &headers).expect("three proven, chained headers");
    assert_eq!(fingerprint(&s), before, "nothing written");
    // A header with something after it is not a header.
    let mut padded = headers.clone();
    padded[1].push(0);
    assert!(s.check_headers_bytes(0, &padded).is_err());
    // Out of order does not chain.
    let swapped = vec![headers[1].clone(), headers[0].clone()];
    assert!(matches!(s.check_headers_bytes(0, &swapped), Err(AgcStateError::BranchDoesNotChain { .. })));
    // A fork above the tip, and an empty list, are refused by name.
    assert!(matches!(s.check_headers_bytes(9, &headers), Err(AgcStateError::ForkAboveTip { .. })));
    assert!(matches!(s.check_headers_bytes(0, &[]), Err(AgcStateError::EmptyBranch)));
}

/// Through the driver: the host runs the gate on its own thread.
#[test]
fn agc_gate_the_host_answers_the_header_gate_and_the_history_verbs() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 3, 10);
    let headers: Vec<Vec<u8>> = blocks.iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect();
    h.check_headers_bytes(0, headers.clone()).expect("good headers");
    assert!(matches!(h.check_headers_bytes(0, vec![vec![1, 2, 3]]), Err(DriverError::Model(_))));
    assert_eq!(h.hash_at(0).unwrap(), h.tip().unwrap().map(|t| t.hash));
    assert_eq!(h.hash_at(5).unwrap(), None);
    apply_all(&h, &blocks);
    assert_eq!(h.hash_at(2).unwrap(), Some(blocks[1].hash_for_network(NET)));
}

// ---- DW-235: the async path never parks a worker behind the engine ---------------------------------------------------------

struct NullPeer;

#[async_trait]
impl AgcSyncPeer for NullPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(None)
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(None)
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(vec![])
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        Ok(vec![])
    }
}

/// ⭐ **DW-235.** The host's thread is busy for 400 ms (a long apply, as far as a queued command can tell). On a SINGLE-THREADED
/// runtime, a synchronizer and a server that block in the async path would park the only worker for that long and a ticker would
/// not tick; run under `spawn_blocking`, the ticker keeps time.
#[tokio::test(flavor = "current_thread")]
async fn agc_sync_a_busy_engine_does_not_park_the_async_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let ticks = Arc::new(AtomicUsize::new(0));
    let t = ticks.clone();
    let ticker = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_millis(20)).await;
            t.fetch_add(1, Ordering::SeqCst);
        }
    });
    let _busy = h.occupy_for_test(Duration::from_millis(400));

    // The synchronizer's first driver call queues behind the sleep.
    let sync = AgcSynchronizer::new(driver_of(&h));
    let _ = sync.sync_with(&NullPeer).await.expect("level with nobody");
    let during_sync = ticks.load(Ordering::SeqCst);
    assert!(during_sync >= 8, "the runtime kept ticking while the engine was busy: {during_sync} ticks in ~400 ms");

    // And the server. (The peer is built first: its set-up is synchronous and would eat the window.)
    let peer = ServicePeer::new(&h);
    let _busy = h.occupy_for_test(Duration::from_millis(400));
    let before = ticks.load(Ordering::SeqCst);
    let _ = peer.tip().await.expect("the server answers once the engine does");
    let gained = ticks.load(Ordering::SeqCst) - before;
    assert!(gained >= 8, "and the server did not park the worker either: {gained} ticks");
    ticker.abort();
}

// ---- the announced-block handler ------------------------------------------------------------------------------------------

#[tokio::test]
async fn agc_sync_an_announced_block_is_applied_recognised_or_sent_to_sync() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let handler = AgcAnnounceHandler::new(driver_of(&h), NET);
    let mut twin = state_true();
    let blocks = extend(&mut twin, 3, 10);
    let mut other = state_true();
    let fork = extend(&mut other, 3, 90);

    // The next block on the tip is applied.
    match handler.handle_new_block_bytes(blocks[0].to_bytes().unwrap()).await.unwrap() {
        AgcAnnounceOutcome::Added(a) => assert_eq!(a.height, 1),
        o => panic!("{o:?}"),
    }
    // The same block again is recognised and costs nothing.
    assert!(matches!(
        handler.handle_new_block_bytes(blocks[0].to_bytes().unwrap()).await.unwrap(),
        AgcAnnounceOutcome::AlreadyKnown
    ));
    // A block two ahead cannot be applied here: sync.
    assert!(matches!(
        handler.handle_new_block_bytes(blocks[2].to_bytes().unwrap()).await.unwrap(),
        AgcAnnounceOutcome::NeedsSync { announced_height: 3 }
    ));
    // A sibling of a block we hold: sync (the sync finds the fork and fork choice decides).
    assert!(matches!(
        handler.handle_new_block_bytes(fork[0].to_bytes().unwrap()).await.unwrap(),
        AgcAnnounceOutcome::NeedsSync { announced_height: 1 }
    ));
    // Garbage is the sender's fault, by name, and nothing moved.
    assert!(matches!(handler.handle_new_block_bytes(vec![1, 2, 3]).await, Err(AgcAnnounceError::Malformed(_))));
    // A block on the tip with a proof of work that is not its own is refused by the engine.
    let mut bad = build(&mut twin, Build { pow_for_other: true, ..Build::new(Vec::new(), 77) });
    bad.header.height = 2;
    bad.header.prev_hash = h.tip().unwrap().unwrap().hash;
    assert!(matches!(handler.handle_new_block_bytes(bad.to_bytes().unwrap()).await, Err(AgcAnnounceError::Refused(_))));
    assert_eq!(h.tip().unwrap().unwrap().height, 1);
}

/// A push is applied with nobody else asked. So a node that took as many blocks as it may sends the next one to a sync, which asks first.
#[tokio::test]
async fn agc_sync_a_pushed_block_past_the_credit_is_left_to_a_sync() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let handler = AgcAnnounceHandler::new(driver_of(&h), NET);
    let mut twin = state_true();
    let blocks = extend(&mut twin, 3, 10);
    let credit = h.extension_credit().expect("the host keeps one");
    let before = credit.left();
    assert!(matches!(handler.handle_new_block_bytes(blocks[0].to_bytes().unwrap()).await.unwrap(), AgcAnnounceOutcome::Added(_)));
    assert_eq!(credit.left(), before - 1, "a pushed block counts");
    credit.spend(before);
    assert!(
        matches!(handler.handle_new_block_bytes(blocks[1].to_bytes().unwrap()).await.unwrap(), AgcAnnounceOutcome::Added(_)),
        "a node whose sync asks nobody is not held up"
    );
    credit.arm();
    let pushed = blocks[2].to_bytes().unwrap();
    assert!(matches!(handler.handle_new_block_bytes(pushed.clone()).await.unwrap(), AgcAnnounceOutcome::NeedsSync { announced_height: 3 }));
    credit.restore();
    assert!(matches!(handler.handle_new_block_bytes(pushed).await.unwrap(), AgcAnnounceOutcome::Added(_)));
}

/// A trail goes on from call to call, its work is the work the chain counts, and a header that does not hold stops it where it was.
#[test]
fn agc_gate_a_trail_of_headers_adds_up_to_the_work_of_the_chain() {
    use crate::chain_storage::chain_model_driver::{DrivenTip, HeaderTrail};
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 5, 10);
    let headers: Vec<Vec<u8>> = blocks.iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect();
    let genesis = h.tip().unwrap().unwrap();
    let start = HeaderTrail::at(genesis, h.work_at(0).unwrap().unwrap());
    let (trail, refused) = h.extend_trail(start, headers[..2].to_vec(), None).unwrap().expect("the engine follows trails");
    assert!(refused.is_none(), "{refused:?}");
    // The header after the next one does not chain: the one before it still counts.
    let (trail, refused) = h.extend_trail(trail, vec![headers[2].clone(), headers[4].clone()], None).unwrap().unwrap();
    assert!(refused.is_some());
    assert_eq!(trail.tip.height, 3);
    let (trail, refused) = h.extend_trail(trail, headers[3..].to_vec(), None).unwrap().unwrap();
    assert!(refused.is_none(), "{refused:?}");
    assert_eq!(h.tip().unwrap(), Some(genesis), "nothing was written");
    apply_all(&h, &blocks);
    assert_eq!(h.tip().unwrap(), Some(trail.tip));
    assert_eq!(h.work_at(5).unwrap(), Some(trail.work));
    // A trail from a block that is not this chain's is worth nothing.
    let elsewhere = HeaderTrail::at(DrivenTip { height: 1, hash: genesis.hash }, 1);
    assert!(h.extend_trail(elsewhere, headers[1..2].to_vec(), None).unwrap().unwrap().1.is_some());
}

// ---- review patches (items 1-8) ------------------------------------------------------------------------------------------

/// (8a) A sibling deeper than the fork bound is dropped without work; (6) an absurd height is `TooFarAhead`, not a sync.
#[tokio::test]
async fn agc_sync_an_announced_block_too_deep_or_too_far_ahead_is_dropped_without_work() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 3, 10);
    apply_all(&h, &blocks);
    let mut other = state_true();
    let fork = extend(&mut other, 1, 90);
    // The bound is injected: a sibling at height 1 under a tip of 3 is a fork of depth 2.
    let handler = AgcAnnounceHandler::new(driver_of(&h), NET).with_max_rewind_depth(1);
    assert!(matches!(handler.handle_new_block_bytes(fork[0].to_bytes().unwrap()).await.unwrap(), AgcAnnounceOutcome::TooOld));
    // With the real bound the same sibling is worth a sync.
    let handler = AgcAnnounceHandler::new(driver_of(&h), NET);
    assert!(matches!(
        handler.handle_new_block_bytes(fork[0].to_bytes().unwrap()).await.unwrap(),
        AgcAnnounceOutcome::NeedsSync { announced_height: 1 }
    ));
    // An announcement with an absurd height is not a reason to sync.
    let mut far = blocks[2].clone();
    far.header.height = 3 + crate::chain_storage::agc_state::MAX_BRANCH_LEN + 1;
    assert!(matches!(handler.handle_new_block_bytes(far.to_bytes().unwrap()).await.unwrap(), AgcAnnounceOutcome::TooFarAhead));
    // Past the block ceiling, it is refused from its length before a header is read.
    let huge = vec![0u8; (phase1_math::BLOCK_CEILING_BYTES + 1) as usize];
    assert!(matches!(handler.handle_new_block_bytes(huge).await, Err(AgcAnnounceError::Malformed(_))));
}

/// (8b) The response budget stops the server's stream early, and a sync still completes by asking again.
#[tokio::test]
async fn agc_sync_the_response_budget_stops_a_stream_early_and_the_sync_asks_again() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 5, 10);
    let a = host_in(da.path());
    apply_all(&a, &blocks);
    let b = host_in(db_.path());
    let mut peer = ServicePeer::new(&a);
    peer.service = AgcSyncRpcService::new(Some(driver_of(&a))).with_response_budget(1);
    assert_eq!(peer.blocks(1, 5).await.unwrap().len(), 1, "one byte of budget: the first block crosses it and the stream ends");
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.expect("sync");
    assert_eq!(out.blocks_applied, 5);
    assert!(peer.blocks_asked.load(Ordering::SeqCst) >= 5, "one block a request");
}

/// (8c) The synchronizer's own byte bound bounds a HELD branch, and only that. Follow-up review (2026-10-15): the extension half
/// of this test used to assert a `PeerFault`, which pinned a defect: an extension is applied block by block and holds nothing
/// (`MAX_BRANCH_BYTES`'s own doc says it "never meets this"), so an honest peer whose next 720 blocks weigh more than 1 GiB (blocks
/// of ~1.5 MB, far below the byte cap at scale) was reported a ban candidate. The extension half now proves the opposite.
#[tokio::test]
async fn agc_sync_the_byte_bound_faults_a_held_branch_and_never_an_extension() {
    let (da, db_, dc) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states_true_j(2);
    let a_branch = extend(&mut x, 4, 50);
    let b_branch = extend(&mut y, 1, 70);
    let a = host_in(da.path());
    apply_all(&a, &common);
    apply_all(&a, &a_branch);
    // Extension path: nothing is held, so the bound does not apply and the honest peer's chain is taken.
    let fresh = host_in(db_.path());
    let out = AgcSynchronizer::new(driver_of(&fresh)).with_max_bytes(1).sync_with(&ServicePeer::new(&a)).await.expect("an extension");
    assert_eq!(out.blocks_applied, 6);
    assert_eq!(fresh.tip().unwrap(), a.tip().unwrap());
    // Branch path: the branch is held until fork choice, so the bound applies.
    let forked = host_in(dc.path());
    apply_all(&forked, &common);
    apply_all(&forked, &b_branch);
    let err = AgcSynchronizer::new(driver_of(&forked)).with_max_bytes(1).sync_with(&ServicePeer::new(&a)).await.unwrap_err();
    // DW-248 (Story 2.6k): the branch is over THIS node's cap, which an honest peer cannot know: not a ban candidate.
    assert!(matches!(err, AgcSyncError::OverOurCap(_)), "{err:?}");
}

/// Applies the next block to OUR host from inside the peer's `blocks`, as the announce handler could, then answers honestly.
struct Mover {
    inner: ServicePeer,
    ours: Arc<ChainModelHost>,
    inject: std::sync::Mutex<Option<Vec<u8>>>,
    surplus: bool,
}

#[async_trait]
impl AgcSyncPeer for Mover {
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
        if let Some(bytes) = self.inject.lock().unwrap().take() {
            self.ours.apply_block_bytes(bytes).expect("the announce path applied a block");
        }
        let mut b = self.inner.blocks(s, c).await?;
        if self.surplus {
            let extra = b.last().cloned().expect("a block");
            b.push(extra);
        }
        Ok(b)
    }
}

/// (2) Our tip moves under a round: the round restarts and an honest peer is NOT faulted. (1/8e) With the round cap at one, the same
/// scenario ends with a `Transport` error instead of running on.
#[tokio::test]
async fn agc_sync_a_tip_that_moved_restarts_the_round_and_the_round_cap_ends_a_sync() {
    let mut twin = state_true();
    let blocks = extend(&mut twin, 4, 10);
    for cap in [None, Some(1u32)] {
        let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let a = host_in(da.path());
        apply_all(&a, &blocks);
        let b = host_in(db_.path());
        let peer = Mover {
            inner: ServicePeer::new(&a),
            ours: b.clone(),
            inject: std::sync::Mutex::new(Some(blocks[0].to_bytes().unwrap())),
            surplus: false,
        };
        let mut sync = AgcSynchronizer::new(driver_of(&b));
        if let Some(c) = cap {
            sync = sync.with_max_rounds(c);
        }
        match cap {
            None => {
                let out = sync.sync_with(&peer).await.expect("an honest peer is not faulted for OUR tip moving");
                assert_eq!(out.blocks_applied, 3, "block 1 came from the other path, 2..4 from the sync");
                assert_eq!(b.tip().unwrap(), a.tip().unwrap());
            },
            Some(_) => {
                let err = sync.sync_with(&peer).await.unwrap_err();
                assert!(matches!(err, AgcSyncError::Transport(ref m) if m.contains("rounds")), "{err:?}");
            },
        }
    }
}

/// (3/8e) More blocks than were asked for is the peer's fault, and nothing past the range is applied.
#[tokio::test]
async fn agc_sync_surplus_blocks_beyond_the_requested_range_are_the_peers_fault() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = state_true();
    let blocks = extend(&mut twin, 3, 10);
    let a = host_in(da.path());
    apply_all(&a, &blocks);
    let b = host_in(db_.path());
    let peer = Mover { inner: ServicePeer::new(&a), ours: b.clone(), inject: std::sync::Mutex::new(None), surplus: true };
    let err = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.unwrap_err();
    assert!(matches!(err, AgcSyncError::PeerFault(ref m) if m.contains("got")), "{err:?}");
    assert_eq!(b.tip().unwrap().unwrap().height, 0, "not one of them was applied");
}

struct LyingFork;

#[async_trait]
impl AgcSyncPeer for LyingFork {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((2, FixedHash::from([9u8; 32]))))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(Some(5))
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        unreachable!("refused before any header is asked for")
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        unreachable!()
    }
}

/// (5) A fork point above the peer's own claimed tip is the peer's fault.
#[tokio::test]
async fn agc_sync_a_fork_point_above_the_peers_own_tip_is_the_peers_fault() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let err = AgcSynchronizer::new(driver_of(&h)).sync_with(&LyingFork).await.unwrap_err();
    assert!(matches!(err, AgcSyncError::PeerFault(_)), "{err:?}");
}

/// (8d) The byte door given a branch OUT of bounds: with valid headers it still reaches fork choice (the D-82 stuck report is raised,
/// as it was before the gate); with a bad header the bound error comes back and nothing is raised or decoded.
#[test]
fn agc_gate_an_out_of_bounds_branch_with_valid_headers_still_reaches_the_stuck_report() {
    let mut s = state_true();
    extend(&mut s, 3, 10);
    s.set_max_rewind_depth(1);
    let mut twin = state_true();
    let longer = extend(&mut twin, 5, 40); // from the genesis: depth 3 from our tip, heavier
    let err = s.choose_fork_bytes(0, &bytes_of(&longer)).expect_err("too deep");
    assert!(matches!(err, AgcStateError::RewindTooDeep { .. }), "{err:?}");
    assert!(s.stuck().is_some(), "an authenticated, heavier branch we cannot follow is reported stuck (D-82)");

    let mut t = state_true();
    extend(&mut t, 3, 10);
    t.set_max_rewind_depth(1);
    let mut twin = state_true();
    let mut branch = bytes_of(&extend(&mut twin, 2, 40));
    let bad = build(&mut twin, Build { pow_for_other: true, ..Build::new(Vec::new(), 60) });
    let mut bytes = borsh::to_vec(&bad.header).unwrap();
    bytes.extend_from_slice(&[0xCD; 4_000]);
    branch.push(bytes);
    let err = t.choose_fork_bytes(0, &branch).expect_err("too deep");
    assert!(matches!(err, AgcStateError::RewindTooDeep { .. }), "the bound error, not a body decode or a header error: {err:?}");
    assert!(t.stuck().is_none(), "an unauthenticated branch raises nothing");
}

// ---- follow-up review (2026-10-15): where the chains part, and a split this node cannot follow --------------------------------

/// A real host whose engine has a lower rewind bound (`set_max_rewind_depth`), with its genesis applied. Blocks are kept in memory.
fn host_with_depth(dir: &std::path::Path, depth: u64) -> Arc<ChainModelHost> {
    use crate::chain_storage::agc_selector::{agc_state_dir_in, ChainModel};
    let (r, d) = (rules_flag_true(), dir.to_path_buf());
    let host = ChainModelHost::start_with(agc_state_dir_in(dir), move || {
        let mut m = ChainModel::select(NET, r, &d, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())?;
        {
            let ChainModel::Agc(s) = &mut m;
            s.set_max_rewind_depth(depth);
        }
        Ok(m)
    })
    .expect("start");
    host.apply_genesis().expect("genesis");
    Arc::new(host)
}

/// **The split is the REAL fork, not the first sampled point the peer holds.** B's tip is 9 and the chains part at 3; B sends
/// 9, 8, 7, 5, 1, 0 and the first of those A holds is 1. Taken as the fork, that would rewind two shared blocks and read a
/// 6-block split as an 8-block one: with B's rewind bound at 6, an honest, heavier peer was refused as `RewindTooDeep` and reported a
/// `PeerFault`. Narrowed, the fork is 3 and the reorg is made. (At full size: a 600-block split read as 1,024 > `MAX_REWIND_DEPTH`.)
#[tokio::test]
async fn agc_sync_a_split_between_two_sampled_points_is_narrowed_to_the_real_fork() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states_true_j(3);
    let a_branch = extend(&mut x, 8, 50);
    let b_branch = extend(&mut y, 6, 70);
    let a = host_in(da.path());
    apply_all(&a, &common);
    apply_all(&a, &a_branch);
    let b = host_with_depth(db_.path(), 6);
    apply_all(&b, &common);
    apply_all(&b, &b_branch);
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&ServicePeer::new(&a)).await.expect("an honest heavier peer");
    assert_eq!(out.reorg_fork_height, Some(3), "the real fork, not the sampled point 1");
    assert_eq!(out.blocks_applied, 8);
    assert!(!out.cannot_follow);
    assert_eq!(b.tip().unwrap(), a.tip().unwrap());
}

/// Answers the sparse request honestly and every narrowing ask with a height it was not asked about.
struct LyingNarrow {
    inner: ServicePeer,
}

#[async_trait]
impl AgcSyncPeer for LyingNarrow {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }
    async fn find_split(&self, p: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        if p.len() == 1 {
            return Ok(Some(p[0].0 + 1));
        }
        self.inner.find_split(p).await
    }
    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(s, c).await
    }
    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
}

/// A peer that answers a narrowing ask with a height it was not asked about is the peer's fault, and nothing is downloaded.
#[tokio::test]
async fn agc_sync_a_peer_that_answers_a_narrowing_ask_with_another_height_is_the_peers_fault() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states_true_j(3);
    let a_branch = extend(&mut x, 8, 50);
    let b_branch = extend(&mut y, 6, 70);
    let a = host_in(da.path());
    apply_all(&a, &common);
    apply_all(&a, &a_branch);
    let b = host_in(db_.path());
    apply_all(&b, &common);
    apply_all(&b, &b_branch);
    let before = b.tip().unwrap();
    let peer = LyingNarrow { inner: ServicePeer::new(&a) };
    let err = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.unwrap_err();
    assert!(matches!(err, AgcSyncError::PeerFault(ref m) if m.contains("answered height")), "{err:?}");
    assert_eq!(peer.inner.blocks_asked.load(Ordering::SeqCst), 0);
    assert_eq!(b.tip().unwrap(), before);
}

/// ⭐ **An honest peer on a split deeper than this node will take is NOT a fault, and the node SAYS SO** (D-92 §2: "refused, stays
/// put, says so"). Before the follow-up review the header gate returned `RewindTooDeep` before it authenticated anything, the sync
/// turned that into a `PeerFault` (a ban candidate), and the stuck report (D-82) was never raised on the sync path. Now the gate
/// authenticates first, the bodies go to fork choice, and the engine's health reads `Stuck`.
#[tokio::test]
async fn agc_sync_an_honest_peer_on_a_split_deeper_than_this_node_takes_is_not_a_fault_and_the_node_says_so() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states_true_j(1);
    let a_branch = extend(&mut x, 6, 50);
    let b_branch = extend(&mut y, 4, 70);
    let a = host_in(da.path());
    apply_all(&a, &common);
    apply_all(&a, &a_branch);
    let b = host_with_depth(db_.path(), 2);
    apply_all(&b, &common);
    apply_all(&b, &b_branch);
    let before = b.tip().unwrap();
    assert_eq!(b.health().unwrap(), StateHealth::Healthy);

    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&ServicePeer::new(&a)).await.expect("not the peer's fault");
    assert!(out.cannot_follow);
    assert_eq!((out.blocks_applied, out.reorg_fork_height, out.peer_not_heavier), (0, None, false));
    assert_eq!(b.tip().unwrap(), before, "refused, stays put");
    assert!(matches!(b.health().unwrap(), StateHealth::Stuck(_)), "says so: {:?}", b.health());
}

/// The same deep split, but the peer's headers do not carry their proof of work: the gate now authenticates before it returns the
/// bound, so this IS the peer's fault, no body is asked for, and nothing is reported stuck.
#[tokio::test]
async fn agc_sync_a_deep_split_whose_headers_lack_their_work_is_the_peers_fault_and_raises_nothing() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states_true_j(1);
    let a_branch = extend(&mut x, 6, 50);
    let b_branch = extend(&mut y, 4, 70);

    // The engine's gate, directly: past the bound, proven headers get the bound; a header without its work gets its own error.
    let mut s = state_true();
    s.set_max_rewind_depth(2);
    for blk in common.iter().chain(b_branch.iter()) {
        s.apply_block(blk).unwrap();
    }
    let mut headers: Vec<Vec<u8>> = a_branch.iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect();
    assert!(
        matches!(s.check_headers_bytes(1, &headers), Err(AgcStateError::RewindTooDeep { .. })),
        "proven headers past the bound: the bound"
    );
    let mut last = a_branch[5].header.clone();
    last.nonce = last.nonce.wrapping_add(1);
    headers[5] = borsh::to_vec(&last).unwrap();
    let err = s.check_headers_bytes(1, &headers).expect_err("a header without its proof of work");
    assert!(!matches!(err, AgcStateError::RewindTooDeep { .. }), "the header's own error, not the bound: {err:?}");

    // Through the sync: a peer serving that header.
    let a = host_in(da.path());
    apply_all(&a, &common);
    apply_all(&a, &a_branch);
    let b = host_with_depth(db_.path(), 2);
    apply_all(&b, &common);
    apply_all(&b, &b_branch);
    let peer = Tampered { inner: ServicePeer::new(&a), swap_header_at: Some(5), swap_block_with: None, blocks_asked: AtomicUsize::new(0) };
    let err = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.unwrap_err();
    assert!(matches!(err, AgcSyncError::PeerFault(_)), "{err:?}");
    assert_eq!(peer.blocks_asked.load(Ordering::SeqCst), 0, "no body asked for");
    assert_eq!(b.health().unwrap(), StateHealth::Healthy, "nothing raised");
}

/// After a reorg refused AFTER the rewind (the old chain restored), the node still serves its OWN blocks, byte for byte: the
/// served copies were never overwritten by the refused branch (`resync_blocks`), so a later reorg can still put them back.
#[test]
fn agc_sync_a_refused_and_restored_reorg_leaves_the_old_blocks_served() {
    let dir = tempfile::tempdir().unwrap();
    let (mut x, mut y, common) = two_states_true_j(3);
    let ours = extend(&mut x, 2, 100);
    let mut bad = extend(&mut y, 2, 400);
    bad.push(build(&mut y, Build { note_root: Some(small(777)), ..Build::new(Vec::new(), 402) }));
    let h = host_in(dir.path());
    apply_all(&h, &common);
    apply_all(&h, &ours);
    match h.reorg_or_restore_bytes(3, bytes_of(&bad), bytes_of(&ours)).expect("an outcome") {
        DrivenReorg::Refused { restored, .. } => assert!(restored),
        other => panic!("the bad branch must be refused: {other:?}"),
    }
    for (i, blk) in ours.iter().enumerate() {
        assert_eq!(h.block_bytes_at(4 + i as u64).unwrap().unwrap(), blk.to_bytes().unwrap(), "height {}", 4 + i);
    }
    assert_eq!(h.block_bytes_at(6).unwrap(), None, "nothing of the refused branch above the tip");
}

/// A driver over a real host that, the first time it is asked to apply, first applies ANOTHER block (as a sync on another task
/// could), so our tip moves between the handler's read and its apply.
struct RacingDriver {
    inner: Arc<ChainModelHost>,
    first: std::sync::Mutex<Option<Vec<u8>>>,
}

impl ChainModelDriver for RacingDriver {
    fn tip(&self) -> Result<Option<crate::chain_storage::chain_model_driver::DrivenTip>, DriverError> {
        self.inner.tip()
    }
    fn apply_genesis(&self) -> Result<crate::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
        ChainModelDriver::apply_genesis(self.inner.as_ref())
    }
    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<crate::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
        if let Some(other) = self.first.lock().unwrap().take() {
            self.inner.apply_block_bytes(other).expect("the other path applied its block");
        }
        self.inner.apply_block_bytes(bytes)
    }
    fn choose_fork_bytes(
        &self,
        f: u64,
        b: Vec<Vec<u8>>,
    ) -> Result<crate::chain_storage::chain_model_driver::DrivenForkChoice, DriverError> {
        self.inner.choose_fork_bytes(f, b)
    }
    fn reorg_or_restore_bytes(&self, f: u64, n: Vec<Vec<u8>>, o: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        self.inner.reorg_or_restore_bytes(f, n, o)
    }
    fn build_template(
        &self,
        c: Vec<u8>,
        h: usize,
    ) -> Result<crate::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
        self.inner.build_template(c, h)
    }
    fn health(&self) -> Result<crate::chain_storage::chain_model_driver::DriverHealth, DriverError> {
        ChainModelDriver::health(self.inner.as_ref())
    }
    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        self.inner.hash_at(height)
    }
}

/// An honest block announced on our tip, refused only because OUR tip moved before it was applied (a sibling arrived by another
/// path), is NOT the sender's fault: the handler says `NeedsSync`, never `Refused`. And a failure of this node's own model is
/// `Local`, never `Refused`.
#[tokio::test]
async fn agc_sync_an_announced_block_refused_because_our_tip_moved_is_not_the_senders_fault() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let mut twin = state_true();
    let ours = extend(&mut twin, 1, 10);
    let mut other = state_true();
    let theirs = extend(&mut other, 1, 90);
    let racing = Arc::new(RacingDriver { inner: h.clone(), first: std::sync::Mutex::new(Some(ours[0].to_bytes().unwrap())) });
    let handler = AgcAnnounceHandler::new(racing, NET);
    match handler.handle_new_block_bytes(theirs[0].to_bytes().unwrap()).await {
        Ok(AgcAnnounceOutcome::NeedsSync { announced_height: 1 }) => {},
        o => panic!("an honest sibling that lost a race is not the sender's fault: {o:?}"),
    }
    assert_eq!(h.tip().unwrap().unwrap().hash, ours[0].hash_for_network(NET), "the other path's block stands");

    // No genesis on this node: our own state, not the sender's fault.
    let empty = tempfile::tempdir().unwrap();
    let bare = Arc::new(ChainModelHost::start(NET, rules_flag_true(), empty.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap());
    let handler = AgcAnnounceHandler::new(driver_of(&bare), NET);
    assert!(matches!(handler.handle_new_block_bytes(theirs[0].to_bytes().unwrap()).await, Err(AgcAnnounceError::Local(_))));
}

// ---- a split past the rewind cap: headers are enough to refuse it, and to say so --------------------------------------------

/// Once the headers show that the switch would be deeper than this node will take, no body is asked for, whether the peer's
/// branch is the heavier or the lighter one. A heavier one is still reported.
#[tokio::test]
async fn agc_sync_a_split_past_the_rewind_cap_downloads_no_body() {
    for peer_len in [6u64, 3] {
        let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (mut x, mut y, common) = two_states_true_j(1);
        let a_branch = extend(&mut x, peer_len, 50);
        let b_branch = extend(&mut y, 4, 70);
        let a = host_in(da.path());
        apply_all(&a, &common);
        apply_all(&a, &a_branch);
        let b = host_with_depth(db_.path(), 2);
        apply_all(&b, &common);
        apply_all(&b, &b_branch);
        let before = b.tip().unwrap();
        let peer = ServicePeer::new(&a);

        let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.expect("not the peer's fault");
        assert!(out.cannot_follow, "{out:?}");
        assert_eq!(peer.blocks_asked.load(Ordering::SeqCst), 0, "no body of a branch that cannot be applied");
        assert_eq!(b.tip().unwrap(), before);
        let health = b.health().unwrap();
        assert_eq!(matches!(health, StateHealth::Stuck(_)), peer_len > 4, "stuck exactly for the heavier one: {health:?}");
    }
}

/// The sync holds at most one branch's worth of a longer peer chain. A split past the cap is then judged like for like, from the
/// headers it does hold, and the report outlives the node's own next block.
#[tokio::test]
async fn agc_sync_a_split_past_the_cap_on_a_longer_peer_chain_reports_stuck() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states_true_j(1);
    let a_branch = extend(&mut x, 10, 50);
    let b_branch = extend(&mut y, 8, 70);
    let a = host_in(da.path());
    apply_all(&a, &common);
    apply_all(&a, &a_branch);
    let b = host_with_depth(db_.path(), 2);
    apply_all(&b, &common);
    apply_all(&b, &b_branch);

    let out = AgcSynchronizer::new(driver_of(&b))
        .with_max_branch_len(4)
        .sync_with(&ServicePeer::new(&a))
        .await
        .expect("not the peer's fault");
    assert!(out.cannot_follow, "{out:?}");
    assert!(matches!(b.health().unwrap(), StateHealth::Stuck(_)), "says so: {:?}", b.health());
    apply_all(&b, &extend(&mut y, 1, 90));
    assert!(matches!(b.health().unwrap(), StateHealth::Stuck(_)), "and still says so after its own next block: {:?}", b.health());
}

// ---- second follow-up review (2026-10-15): whose fault, and a branch longer than one round ---------------------------------------

/// A driver over a real host that fails as THIS node would (a store fault, a verifier outage) on fork choice or inside the reorg,
/// and otherwise answers through the host.
struct FaultyDriver {
    inner: Arc<ChainModelHost>,
    fail_choose: bool,
}

fn injected_fault() -> DriverError {
    DriverError::ModelFault(Box::new(AgcStateError::CorruptRecord("injected: this node's own store".into())))
}

impl ChainModelDriver for FaultyDriver {
    fn tip(&self) -> Result<Option<crate::chain_storage::chain_model_driver::DrivenTip>, DriverError> {
        self.inner.tip()
    }
    fn apply_genesis(&self) -> Result<crate::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
        ChainModelDriver::apply_genesis(self.inner.as_ref())
    }
    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<crate::chain_storage::chain_model_driver::DrivenBlock, DriverError> {
        self.inner.apply_block_bytes(bytes)
    }
    fn choose_fork_bytes(
        &self,
        f: u64,
        b: Vec<Vec<u8>>,
    ) -> Result<crate::chain_storage::chain_model_driver::DrivenForkChoice, DriverError> {
        if self.fail_choose {
            return Err(injected_fault());
        }
        self.inner.choose_fork_bytes(f, b)
    }
    fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        Ok(DrivenReorg::Refused { cause: injected_fault(), restored: true })
    }
    fn build_template(
        &self,
        c: Vec<u8>,
        h: usize,
    ) -> Result<crate::chain_storage::chain_model_driver::DrivenTemplate, DriverError> {
        self.inner.build_template(c, h)
    }
    fn health(&self) -> Result<crate::chain_storage::chain_model_driver::DriverHealth, DriverError> {
        ChainModelDriver::health(self.inner.as_ref())
    }
    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        self.inner.hash_at(height)
    }
    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        self.inner.block_bytes_at(height)
    }
    fn check_headers_bytes(&self, fork_height: u64, headers: Vec<Vec<u8>>) -> Result<(), DriverError> {
        self.inner.check_headers_bytes(fork_height, headers)
    }
}

/// ⭐ A failure of THIS node during fork choice or inside the reorg is a `Driver` error, never a `PeerFault`: an honest peer is not
/// made a ban candidate for our own store. (Before the fix the host mapped every fork-choice error to `Model`, and a `Refused`
/// reorg was always the peer's, so both cases below were `PeerFault`.) And the host still hands a REFUSAL of the branch back as
/// `Model`, so a lighter branch is still told apart.
#[tokio::test]
async fn agc_sync_this_nodes_own_failure_during_fork_choice_or_the_reorg_is_never_the_peers_fault() {
    for fail_choose in [true, false] {
        let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (mut x, mut y, common) = two_states_true_j(3);
        let a_branch = extend(&mut x, 5, 50);
        let b_branch = extend(&mut y, 2, 70);
        let a = host_in(da.path());
        apply_all(&a, &common);
        apply_all(&a, &a_branch);
        let b = host_in(db_.path());
        apply_all(&b, &common);
        apply_all(&b, &b_branch);
        let before = b.tip().unwrap();
        let faulty: Arc<dyn ChainModelDriver> = Arc::new(FaultyDriver { inner: b.clone(), fail_choose });
        let err = AgcSynchronizer::new(faulty).sync_with(&ServicePeer::new(&a)).await.unwrap_err();
        assert!(
            matches!(err, AgcSyncError::Driver(DriverError::ModelFault(_))),
            "our own fault (fail_choose: {fail_choose}) stays ours: {err:?}"
        );
        assert_eq!(b.tip().unwrap(), before);
    }
    // The real host: a branch that is not heavier is a refusal (`Model`), not this node's fault.
    let dir = tempfile::tempdir().unwrap();
    let (mut x, mut y, common) = two_states_true_j(3);
    let ours = extend(&mut x, 5, 50);
    let lighter = extend(&mut y, 2, 70);
    let h = host_in(dir.path());
    apply_all(&h, &common);
    apply_all(&h, &ours);
    let err = h.choose_fork_bytes(3, bytes_of(&lighter)).expect_err("not heavier");
    assert!(matches!(err, DriverError::Model(_)), "{err:?}");
    // And the real host's own state (no genesis) is `ModelFault` on both verbs. Mapping them back to `Model` fails this.
    let empty = tempfile::tempdir().unwrap();
    let bare = ChainModelHost::start(NET, rules_flag_true(), empty.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    let e = bare.choose_fork_bytes(0, bytes_of(&lighter)).expect_err("no genesis");
    assert!(matches!(e, DriverError::ModelFault(_)), "{e:?}");
    let e = bare.reorg_or_restore_bytes(0, bytes_of(&lighter), vec![]).expect_err("no genesis");
    assert!(matches!(e, DriverError::ModelFault(_)), "{e:?}");
}

/// A peer that reorganises WHILE it streams headers: the server reads each header separately, so the first header comes from the
/// chain it had and the rest from the chain it moved to, and they do not chain. That is the peer's own reorg, not a lie: the round
/// restarts against its new tip and the sync completes. (Before the fix the header gate's refusal was a `PeerFault`.)
struct ReorgingMidStream {
    first: ServicePeer,
    then: ServicePeer,
    moved: std::sync::atomic::AtomicBool,
}

impl ReorgingMidStream {
    fn now(&self) -> &ServicePeer {
        if self.moved.load(Ordering::SeqCst) {
            &self.then
        } else {
            &self.first
        }
    }
}

#[async_trait]
impl AgcSyncPeer for ReorgingMidStream {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.now().tip().await
    }
    async fn find_split(&self, p: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.now().find_split(p).await
    }
    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        if self.moved.swap(true, Ordering::SeqCst) {
            return self.then.headers(s, c).await;
        }
        let mut mixed = self.first.headers(s, c).await?;
        let later = self.then.headers(s, c).await?;
        mixed.truncate(1);
        mixed.extend(later.into_iter().skip(1));
        Ok(mixed)
    }
    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.now().blocks(s, c).await
    }
}

#[tokio::test]
async fn agc_sync_a_peer_that_reorganises_while_it_streams_headers_is_not_a_fault() {
    let (d1, d2, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut one = state_true();
    let chain_one = extend(&mut one, 3, 10);
    let mut two = state_true();
    let chain_two = extend(&mut two, 4, 90);
    let a1 = host_in(d1.path());
    apply_all(&a1, &chain_one);
    let a2 = host_in(d2.path());
    apply_all(&a2, &chain_two);
    let b = host_in(db_.path());
    let peer = ReorgingMidStream {
        first: ServicePeer::new(&a1),
        then: ServicePeer::new(&a2),
        moved: std::sync::atomic::AtomicBool::new(false),
    };
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.expect("the peer's own reorg is not its fault");
    assert_eq!(out.blocks_applied, 4);
    assert_eq!(b.tip().unwrap(), a2.tip().unwrap(), "B follows the chain the peer moved to");
}

/// ⭐ **A peer branch longer than one round's worth** (`with_max_branch_len`, standing in for `MAX_BRANCH_LEN` = 720). Both share
/// three blocks; the peer has six more. (a) We have five: the peer's first four are lighter, so the answer is UNDECIDED
/// (`branch_truncated`), never `peer_not_heavier`, and nothing is taken. (b) We have three: the first four are already heavier, so the
/// reorg is made to height 7 and the next round extends to the peer's tip.
#[tokio::test]
async fn agc_sync_a_peer_branch_longer_than_one_round_is_truncated_or_taken_round_by_round() {
    for ours_len in [5u64, 3] {
        let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let (mut x, mut y, common) = two_states_true_j(3);
        let a_branch = extend(&mut x, 6, 50);
        let b_branch = extend(&mut y, ours_len, 70);
        let a = host_in(da.path());
        apply_all(&a, &common);
        apply_all(&a, &a_branch);
        let b = host_in(db_.path());
        apply_all(&b, &common);
        apply_all(&b, &b_branch);
        let before = b.tip().unwrap();
        let out = AgcSynchronizer::new(driver_of(&b))
            .with_max_branch_len(4)
            .sync_with(&ServicePeer::new(&a))
            .await
            .expect("an honest peer is never a fault here");
        if ours_len == 5 {
            assert!(out.branch_truncated, "a lighter PREFIX is undecided: {out:?}");
            assert!(!out.peer_not_heavier, "and never reported as the whole branch being lighter");
            assert_eq!((out.blocks_applied, out.reorg_fork_height), (0, None));
            assert_eq!(b.tip().unwrap(), before, "nothing taken");
        } else {
            assert!(!out.branch_truncated && !out.peer_not_heavier, "{out:?}");
            assert_eq!(out.reorg_fork_height, Some(3), "the heavier prefix was taken by a reorg");
            assert_eq!(out.blocks_applied, 6, "four by the reorg, two by the next round's extension");
            assert_eq!(b.tip().unwrap(), a.tip().unwrap());
        }
    }
}
