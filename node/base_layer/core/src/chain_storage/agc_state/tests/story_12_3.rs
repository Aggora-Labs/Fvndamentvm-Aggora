// Copyright 2026. The AggoraCoin Project
//
// Story 12.3 (D-213): **sync follows a heavier claim; the byte door measures each block against its parent; an identical-prefix branch
// costs one comparison.** Names carry `claimed_work`, `identical_prefix`, `byte_door` (the last two also live in `story_2_6f.rs`, beside
// the door tests they amend) and `agc_sync_` so the story's `cargo test` filters find them.
//
// As in `story_2_6j.rs`, every node is a REAL `ChainModelHost` over LMDB and the peer is the REAL `AgcSyncRpcService` called in process.
use std::{sync::Arc, time::Duration};

use async_trait::async_trait;
use tari_comms::protocol::rpc::{mock::RpcRequestMock, RpcStatusCode};

use super::*;
use crate::{
    base_node::sync::agc_sync::{
        decode_work,
        encode_work,
        AgcSyncError,
        AgcSyncPeer,
        AgcSyncRpcService,
        AgcSyncService,
        AgcSynchronizer,
        AgcTipClaim,
        MAX_CLAIMED_WORK_BYTES,
    },
    chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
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

fn driver_of(h: &Arc<ChainModelHost>) -> Arc<dyn ChainModelDriver> {
    h.clone()
}

fn apply_all(h: &ChainModelHost, blocks: &[AgcBlock]) {
    for b in blocks {
        h.apply_block_bytes(b.to_bytes().unwrap()).expect("the host applies a valid block");
    }
}

fn two_states(common: u64) -> (AgcChainState<ModelCheck>, AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let mut x = state_here();
    let blocks = extend(&mut x, common, 10);
    let mut y = state_here();
    for b in &blocks {
        y.apply_block(b).unwrap();
    }
    (x, y, blocks)
}

fn status(e: tari_comms::protocol::rpc::RpcStatus) -> AgcSyncError {
    AgcSyncError::Transport(e.to_string())
}

/// The real server in process, whose claimed work can be inflated by `bump` (a peer that lies about its tip).
struct ClaimPeer {
    service: AgcSyncRpcService,
    mock: RpcRequestMock,
    bump: u128,
}

impl ClaimPeer {
    fn new(host: &Arc<ChainModelHost>, bump: u128) -> Self {
        Self { service: AgcSyncRpcService::new(Some(driver_of(host))).with_network(NET), mock: RpcRequestMock::new(create_peer_manager()), bump }
    }

    async fn tip_response(&self) -> proto::base_node::AgcTipResponse {
        self.service.get_agc_tip(self.mock.request_with_context(Default::default(), ())).await.unwrap().into_message()
    }
}

#[async_trait]
impl AgcSyncPeer for ClaimPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let r = self.tip_response().await;
        if !r.has_tip {
            return Ok(None);
        }
        let work = decode_work(&r.claimed_work).map_err(AgcSyncError::PeerFault)?.map(|w| w + self.bump);
        Ok(Some(AgcTipClaim { height: r.height, hash: FixedHash::try_from(r.hash.as_slice()).unwrap(), work, pruned_below: None, floor_advertised: r.floor_advertised }))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        let msg = AgcFindChainSplitRequest {
            points: points.into_iter().map(|(height, h)| AgcChainPoint { height, hash: h.to_vec() }).collect(),
        };
        let r = self.service.find_agc_chain_split(self.mock.request_with_context(Default::default(), msg)).await.map_err(status)?.into_message();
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
        let req = self.mock.request_with_context(Default::default(), AgcSyncBlocksRequest { start_height, count });
        let mut rx = self.service.sync_agc_blocks(req).await.map_err(status)?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(status)?);
        }
        Ok(out)
    }
}

// ---- the claim on the wire ---------------------------------------------------------------------------------------------------

#[test]
fn claimed_work_round_trips_is_at_most_sixteen_bytes_and_a_second_spelling_is_refused() {
    for w in [1u128, 255, 256, 0x0102_0304, u64::MAX as u128, u128::MAX] {
        let b = encode_work(w);
        assert!(b.len() <= MAX_CLAIMED_WORK_BYTES && b[0] != 0);
        assert_eq!(decode_work(&b), Ok(Some(w)));
    }
    assert_eq!(decode_work(&[]), Ok(None), "empty is no claim");
    assert!(encode_work(0).is_empty());
    assert!(decode_work(&[0, 1]).is_err(), "a leading zero is a second spelling of one number");
    assert!(decode_work(&[1u8; 17]).is_err(), "more than a u128");
}

/// AC 5: the tip response grows by at most 72 bytes (here 18), and carries the work the chain index holds.
#[tokio::test]
async fn claimed_work_the_tip_response_carries_the_chains_work_and_grows_by_at_most_72_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let mut twin = state_here();
    let blocks = extend(&mut twin, 3, 10);
    let host = host_in(dir.path());
    apply_all(&host, &blocks);
    let r = ClaimPeer::new(&host, 0).tip_response().await;
    let tip_work = host.work_at(3).unwrap().expect("the work at the tip");
    assert!(tip_work > 0);
    assert_eq!(decode_work(&r.claimed_work), Ok(Some(tip_work)));
    assert_eq!(host.tip_claim().unwrap().unwrap().1, Some(tip_work), "the pair is read in one call");
    let with = prost::Message::encoded_len(&r);
    let without = prost::Message::encoded_len(&proto::base_node::AgcTipResponse { claimed_work: Vec::new(), ..r.clone() });
    assert!(with - without <= 72, "the tip response grew by {} bytes", with - without);
    eprintln!("tip response: {without} bytes before, {with} bytes after ({} more)", with - without);
    assert_eq!(host.work_at(99).unwrap(), None, "above the tip there is no work");
}

// ---- the claim rule in a sync ---------------------------------------------------------------------------------------------

#[tokio::test]
async fn claimed_work_an_honest_claim_is_met_by_an_extension_and_by_a_reorg() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 4, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&ClaimPeer::new(&a, 0)).await.expect("an honest claim");
    assert_eq!(out.blocks_applied, 4);
    assert_eq!(b.tip().unwrap(), a.tip().unwrap());

    let (dc, dd) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states(3);
    let (a_branch, b_branch) = (extend(&mut x, 5, 50), extend(&mut y, 2, 70));
    let (c, d) = (host_in(dc.path()), host_in(dd.path()));
    apply_all(&c, &common);
    apply_all(&c, &a_branch);
    apply_all(&d, &common);
    apply_all(&d, &b_branch);
    let out = AgcSynchronizer::new(driver_of(&d)).sync_with(&ClaimPeer::new(&c, 0)).await.expect("an honest claim on a heavier branch");
    assert_eq!((out.reorg_fork_height, out.blocks_applied), (Some(3), 5));
}

/// [`ClaimPeer`] that answers its tip `answers` times and then hangs up, as a peer closes a session left idle during a long reorg.
struct HangsUp {
    peer: ClaimPeer,
    answers: std::sync::atomic::AtomicUsize,
}

impl HangsUp {
    fn after(answers: usize, host: &Arc<ChainModelHost>) -> Self {
        Self { peer: ClaimPeer::new(host, 0), answers: answers.into() }
    }
}

#[async_trait]
impl AgcSyncPeer for HangsUp {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        use std::sync::atomic::Ordering::SeqCst;
        if self.answers.fetch_update(SeqCst, SeqCst, |n| n.checked_sub(1)).is_err() {
            return Err(AgcSyncError::Transport("Remote peer unexpectedly closed the RPC connection".into()));
        }
        self.peer.tip_claim().await
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.peer.find_split(points).await
    }

    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.peer.headers(start_height, count).await
    }

    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.peer.blocks(start_height, count).await
    }
}

/// DW-2362: a peer that hangs up AFTER this node applied its whole chain does not cost the node the record of what it did: the reorg is reported, with its fork.
/// A peer that never answers, and one that hangs up while it still owes work, are errors as before.
#[tokio::test]
async fn dw_2362_a_peer_that_hangs_up_after_a_reorg_does_not_lose_the_reorgs_record() {
    let (mut x, mut y, common) = two_states(3);
    let (heavier, ours) = (extend(&mut x, 5, 50), extend(&mut y, 2, 70));
    let (dc, dd, de) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (c, d, e) = (host_in(dc.path()), host_in(dd.path()), host_in(de.path()));
    for (host, branch) in [(&c, &heavier), (&d, &ours)] {
        apply_all(host, &common);
        apply_all(host, branch);
    }
    let never = AgcSynchronizer::new(driver_of(&d)).sync_with(&HangsUp::after(0, &c)).await;
    assert!(matches!(never, Err(AgcSyncError::Transport(_))), "{never:?}");

    let out = AgcSynchronizer::new(driver_of(&d)).sync_with(&HangsUp::after(1, &c)).await.expect("the reorg is done, whatever the peer does next");
    assert_eq!((out.reorg_fork_height, out.blocks_applied), (Some(3), 5));
    assert_eq!(d.tip().unwrap(), c.tip().unwrap());

    // Two blocks a round: after the first round the peer still owes the work of the rest, and hanging up then is not a finished sync.
    let owing = AgcSynchronizer::new(driver_of(&e)).with_max_branch_len(2).sync_with(&HangsUp::after(1, &c)).await;
    assert!(matches!(owing, Err(AgcSyncError::Transport(_))), "{owing:?}");
    assert_eq!(e.tip().unwrap().unwrap().height, 2, "what it applied stays applied");
}

/// A peer that claims one more unit of work than its chain carries is `ClaimNotMet`: for an extension (after the blocks it delivered), for a
/// branch BEFORE anything is rewound, and for a branch that turns out not to be heavier.
#[tokio::test]
async fn claimed_work_a_claim_the_headers_do_not_carry_is_claim_not_met_and_a_branch_is_refused_before_the_rewind() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 3, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let err = AgcSynchronizer::new(driver_of(&b)).sync_with(&ClaimPeer::new(&a, 1)).await.unwrap_err();
    assert!(matches!(err, AgcSyncError::ClaimNotMet { claimed, delivered } if claimed == delivered + 1), "{err:?}");

    // a heavier branch with an inflated claim: refused before B rewinds
    let (dc, dd) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states(3);
    let (a_branch, b_branch) = (extend(&mut x, 5, 50), extend(&mut y, 2, 70));
    let (c, d) = (host_in(dc.path()), host_in(dd.path()));
    apply_all(&c, &common);
    apply_all(&c, &a_branch);
    apply_all(&d, &common);
    apply_all(&d, &b_branch);
    let before = d.tip().unwrap();
    let err = AgcSynchronizer::new(driver_of(&d)).sync_with(&ClaimPeer::new(&c, 1)).await.unwrap_err();
    assert!(matches!(err, AgcSyncError::ClaimNotMet { .. }), "{err:?}");
    assert_eq!(d.tip().unwrap(), before, "nothing was rewound for a claim the headers do not carry");

    // a lighter branch that claims to be heavier than ours is a liar, not a peer that "merely has no heavier chain"
    let (de, df) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states(3);
    let (light, heavy) = (extend(&mut x, 2, 50), extend(&mut y, 5, 70));
    let (e, f) = (host_in(de.path()), host_in(df.path()));
    apply_all(&e, &common);
    apply_all(&e, &light);
    apply_all(&f, &common);
    apply_all(&f, &heavy);
    let ours = f.tip_claim().unwrap().unwrap().1.unwrap();
    let truth = e.tip_claim().unwrap().unwrap().1.unwrap();
    assert!(truth < ours);
    let honest = AgcSynchronizer::new(driver_of(&f)).sync_with(&ClaimPeer::new(&e, 0)).await.expect("an honest lighter peer is no fault");
    assert!(honest.peer_not_heavier);
    let err = AgcSynchronizer::new(driver_of(&f)).sync_with(&ClaimPeer::new(&e, ours - truth + 1)).await.unwrap_err();
    assert!(matches!(err, AgcSyncError::ClaimNotMet { .. }), "{err:?}");
}

// ---- the server: one stream per peer, a metered header read ---------------------------------------------------------------

/// AC 4: a second concurrent stream from one peer is refused; the place is free again once the first ends.
#[tokio::test]
async fn agc_sync_a_second_concurrent_stream_from_one_peer_is_refused_and_the_place_frees_when_the_first_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut twin = state_here();
    // more blocks than the stream's channel holds, so an unread stream stays open
    let blocks = extend(&mut twin, 20, 10);
    let host = host_in(dir.path());
    apply_all(&host, &blocks);
    let service = AgcSyncRpcService::new(Some(driver_of(&host))).with_network(NET);
    let mock = RpcRequestMock::new(create_peer_manager());
    let ask = |start: u64, count: u64| mock.request_with_context(Default::default(), AgcSyncBlocksRequest { start_height: start, count });

    let mut first = service.sync_agc_blocks(ask(1, 20)).await.expect("the first stream").into_inner();
    let second = service.sync_agc_blocks(ask(1, 20)).await;
    assert!(matches!(&second, Err(s) if s.as_status_code() == RpcStatusCode::Forbidden), "the second is refused: {:?}", second.err());
    let headers = service
        .sync_agc_headers(mock.request_with_context(Default::default(), AgcSyncHeadersRequest { start_height: 1, count: 3 }))
        .await;
    assert!(headers.is_err(), "a header stream is a stream too: one at a time per peer");
    assert_eq!(service.stream_sessions().len(), 1);

    let mut n = 0;
    while let Some(item) = first.recv().await {
        item.expect("a block");
        n += 1;
    }
    assert_eq!(n, 20);
    for _ in 0..100 {
        if service.stream_sessions().is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert!(service.stream_sessions().is_empty(), "the place is free once the first ended");
    service.sync_agc_blocks(ask(1, 2)).await.expect("the peer may stream again");
}

/// A header read is metered: a budget of one byte stops the stream after the first header, and the sync asks again from where it stopped.
#[tokio::test]
async fn agc_sync_a_header_read_is_metered_and_the_sync_asks_for_the_rest() {
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut twin = state_here();
    let blocks = extend(&mut twin, 5, 10);
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let mut peer = ClaimPeer::new(&a, 0);
    peer.service = AgcSyncRpcService::new(Some(driver_of(&a))).with_network(NET).with_response_budget(1);
    assert_eq!(peer.headers(1, 5).await.unwrap().len(), 1, "one byte of budget: the first header's block crosses it and the stream ends");
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&peer).await.expect("sync");
    assert_eq!(out.blocks_applied, 5);
    assert_eq!(b.tip().unwrap(), a.tip().unwrap());
}

// ---- the header re-ask loop is bounded; the is_prefix guards; the "more headers than asked" fault ------------------------------

/// Delegates every verb to a `ClaimPeer`, except as a wrapper overrides it.
struct Trickle(ClaimPeer);
struct Overfull(ClaimPeer);

macro_rules! delegate_but_headers {
    ($t:ty) => {
        #[async_trait]
        impl AgcSyncPeer for $t {
            async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
                self.0.tip().await
            }
            async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
                self.0.tip_claim().await
            }
            async fn find_split(&self, p: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
                self.0.find_split(p).await
            }
            async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
                self.0.blocks(s, c).await
            }
            async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
                self.shaped(self.0.headers(s, c).await?)
            }
        }
    };
}

impl Trickle {
    /// One header a call, however many were asked for.
    fn shaped(&self, mut h: Vec<proto::core::AgcBlockHeader>) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        h.truncate(1);
        Ok(h)
    }
}
impl Overfull {
    /// One more header than was asked for.
    fn shaped(&self, mut h: Vec<proto::core::AgcBlockHeader>) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        let extra = h.last().cloned().expect("a header");
        h.push(extra);
        Ok(h)
    }
}
delegate_but_headers!(Trickle);
delegate_but_headers!(Overfull);

#[tokio::test]
async fn agc_sync_a_peer_that_trickles_one_header_a_call_hits_the_round_cap_and_is_the_peers_fault() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 5, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let err = AgcSynchronizer::new(driver_of(&b))
        .with_max_header_rounds(2)
        .sync_with(&Trickle(ClaimPeer::new(&a, 0)))
        .await
        .unwrap_err();
    assert!(matches!(err, AgcSyncError::PeerFault(ref m) if m.contains("requests")), "{err:?}");
    assert_eq!(b.tip().unwrap().unwrap().height, 0, "no body was asked for");
    // within the cap a trickling peer is merely slow: five calls collect five headers and the sync completes
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with(&Trickle(ClaimPeer::new(&a, 0))).await.expect("slow, not faulty");
    assert_eq!(out.blocks_applied, 5);
}

#[tokio::test]
async fn agc_sync_more_headers_than_were_asked_for_is_the_peers_fault() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 3, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let err = AgcSynchronizer::new(driver_of(&b)).sync_with(&Overfull(ClaimPeer::new(&a, 0))).await.unwrap_err();
    // Story 18.8 (DW-598): this peer claimed the work of a chain it then did not deliver (it padded the batch instead), so the exit goes through `fault_or_unmet`: it owes
    // work, and the named fault (a ban) is `ClaimNotMet`, not the bare `PeerFault` a peer owing NOTHING would earn (`an_oversize_batch_fault_goes_through_fault_or_unmet`).
    assert!(matches!(err, AgcSyncError::ClaimNotMet { .. }), "{err:?}");
    assert_eq!(b.tip().unwrap().unwrap().height, 0);
}

/// The `is_prefix` guard: a peer chain longer than one round's branch is judged by its first round only, whose work is below the claim for
/// the WHOLE chain. That is no `ClaimNotMet`: the round is `branch_truncated`, nothing is taken, nobody is faulted.
#[tokio::test]
async fn claimed_work_a_truncated_longer_than_one_branch_peer_chain_does_not_raise_claim_not_met() {
    let (dc, dd) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states(3);
    let (peer_branch, our_branch) = (extend(&mut x, 6, 50), extend(&mut y, 4, 70));
    let (peer, ours) = (host_in(dc.path()), host_in(dd.path()));
    apply_all(&peer, &common);
    apply_all(&peer, &peer_branch);
    apply_all(&ours, &common);
    apply_all(&ours, &our_branch);
    let before = ours.tip().unwrap();
    // an honest claim for the whole 6-block branch, one round of 2 blocks, which is not heavier than our 4
    let out = AgcSynchronizer::new(driver_of(&ours))
        .with_max_branch_len(2)
        .sync_with(&ClaimPeer::new(&peer, 0))
        .await
        .expect("a truncated honest peer is not a liar");
    assert!(out.branch_truncated && !out.peer_not_heavier, "{out:?}");
    assert_eq!(ours.tip().unwrap(), before, "nothing was taken");
}

// ---- measurements (printed with eprintln; `cargo test ... -- --nocapture`) --------------------------------------------------

fn headers_bytes(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect()
}

fn block_bytes(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| b.to_bytes().unwrap()).collect()
}

/// (a) a heavier honest branch costs N proof-of-work hashes through the gate, fork choice and the reorg together; (b) our own history offered
/// back costs none (one comparison, `IdenticalPrefix`).
#[test]
fn identical_prefix_measure_hashes_per_sync_for_a_heavier_branch_and_for_our_own_history() {
    let mut twin = state_here();
    let branch = extend(&mut twin, 6, 10);
    let (hb, bb) = (headers_bytes(&branch), block_bytes(&branch));

    // (a) a node with two blocks of its own meets a heavier honest branch of six
    let mut s = state_here();
    let own = extend(&mut s, 2, 90);
    let base = s.hooks.pow_verifications.get();
    s.check_headers_bytes(0, &hb).expect("the gate");
    s.choose_fork_bytes(0, &bb).expect("fork choice");
    match s.reorg_or_restore_bytes(0, &bb, &block_bytes(&own)).expect("the reorg") {
        ReorgOutcome::Switched(done) => assert_eq!(done.len(), 6),
        other => panic!("{other:?}"),
    }
    let (a_hashes, a_blocks) = (s.hooks.pow_verifications.get() - base, branch.len() as u64);
    assert_eq!(a_hashes, a_blocks, "(a) N headers cost exactly N hashes");

    // (b) the same node is offered its own history back as a branch from height 2
    let base = s.hooks.pow_verifications.get();
    let tip = s.tip().unwrap().unwrap().height;
    let again = block_bytes(&branch[2..]);
    assert!(matches!(s.check_headers_bytes(2, &headers_bytes(&branch[2..])), Err(AgcStateError::IdenticalPrefix { .. })));
    assert!(matches!(s.choose_fork_bytes(2, &again), Err(AgcStateError::IdenticalPrefix { .. })));
    assert!(matches!(s.reorg_or_restore_bytes(2, &again, &again), Err(AgcStateError::IdenticalPrefix { .. })));
    let b_hashes = s.hooks.pow_verifications.get() - base;
    assert_eq!(b_hashes, 0, "(b) our own history costs one comparison and no hash");
    assert_eq!(s.tip().unwrap().unwrap().height, tip, "no rewind");
    eprintln!("hashes per sync: (a) heavier honest branch of {a_blocks} blocks = {a_hashes}; (b) our own history offered back = {b_hashes}");
}

/// (c) **the surge scenario** (`map-consensus.md` §0 #3), end to end at the engine (the host's payment validator needs real proofs, which a
/// block of 200 payments cannot afford here; the synchronizer adds only the classification, tested above). A surge of wide blocks raises the
/// effective median on the honest chain; our own chain then narrowed, so OUR tip's cap is below the cap its parent gave the honest branch's
/// first block. That block is over our tip's cap and within its parent's: the byte door used to refuse the branch (and the sync blamed the
/// peer); now the branch is accepted and nobody is faulted.
#[test]
fn byte_door_surge_a_branch_block_over_our_tips_cap_but_within_its_parents_is_accepted() {
    let wire = payment(0, root_now(&state_here())).wire_size() as usize;
    let n_wide = 53_000 / wire; // a wide block that fits the FIRST cap (54,460) and sits above the median floor
    let rich = |start: u64, count: usize, root| -> Vec<_> {
        (0..count as u64)
            .map(|i| {
                let mut p = payment(start + i, root);
                p.fee = 2_000_000_000; // so the fees cover the width penalty (D-34)
                p
            })
            .collect()
    };
    let (mut x, mut y) = (state_here(), state_here());
    // More than half of the short window is wide (51 of the old 100, 101 of Story 1.25's 200), so the surge raises the median; our own chain then narrows
    // by half a window of ordinary blocks (50, 100), which takes the surge back out of the majority. Derived, so a change of the window keeps the scenario.
    let surge = phase1_math::SHORT_WINDOW_BLOCKS / 2 + 1;
    let narrow = phase1_math::SHORT_WINDOW_BLOCKS / 2;
    for i in 0..surge {
        let root = root_now(&x);
        let b = build(&mut x, Build::new(rich(i * 1_000, n_wide, root), 100 + i));
        x.apply_block(&b).expect("a wide block");
        y.apply_block(&b).expect("the same on the twin");
    }
    let fork = surge;
    let cap_parent = y.widths().unwrap().max_block_bytes().unwrap();
    let ours = extend(&mut x, narrow, 500);
    let cap_ours = x.widths().unwrap().max_block_bytes().unwrap();
    assert!(cap_ours < cap_parent, "the premise: the surge is behind OUR tip ({cap_ours} vs {cap_parent})");

    // the honest branch's first block: over our tip's cap, within its own parent's
    let m = ((cap_ours as usize + 5_500) / wire).max(n_wide + 1);
    let root = root_now(&y);
    let first = build(&mut y, Build::new(rich(900_000, m, root), 600));
    let size = first.encoded_len().unwrap() as u128;
    assert!(size > cap_ours && size <= cap_parent, "the premise: {cap_ours} < {size} <= {cap_parent}");
    y.apply_block(&first).expect("valid on its own parent");
    let mut branch = vec![first];
    branch.extend(extend(&mut y, narrow, 700));

    let (new, old) = (block_bytes(&branch), block_bytes(&ours));
    let base = x.hooks.pow_verifications.get();
    x.check_headers_bytes(fork, &headers_bytes(&branch)).expect("the header gate");
    x.choose_fork_bytes(fork, &new).expect("fork choice: nothing is over any ceiling, and the branch is heavier");
    match x.reorg_or_restore_bytes(fork, &new, &old).expect("no fault anywhere") {
        ReorgOutcome::Switched(done) => assert_eq!(done.len(), branch.len()),
        other => panic!("{other:?}"),
    }
    assert_eq!(x.tip().unwrap(), y.tip().unwrap());
    eprintln!(
        "surge: block of {size} bytes over our tip's cap {cap_ours}, within its parent's {cap_parent}: accepted; {} hashes for {} headers",
        x.hooks.pow_verifications.get() - base,
        branch.len()
    );
}

// ---- Story 12.14: Vikram's V12.3-1 repro (cases a and b), in the tree ----------------------------------------------------------------

/// (a) A liar whose plain `tip()` answers a new hash each time.
struct FlippingLiar {
    inner: ClaimPeer,
    asks: std::sync::atomic::AtomicU8,
}

#[async_trait]
impl AgcSyncPeer for FlippingLiar {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        let n = self.asks.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Ok(self.inner.tip_claim().await?.map(|c| (c.height, FixedHash::from([n.wrapping_add(1); 32]))))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        self.inner.tip_claim().await
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }

    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(s, c).await
    }

    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
}

/// (b) A liar that claims only once (the poll's ask) and then says nothing about work.
struct OnceLiar {
    inner: ClaimPeer,
    asked: std::sync::atomic::AtomicBool,
}

#[async_trait]
impl AgcSyncPeer for OnceLiar {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let first = !self.asked.swap(true, std::sync::atomic::Ordering::SeqCst);
        Ok(self.inner.tip_claim().await?.map(|c| AgcTipClaim { work: if first { c.work } else { None }, ..c }))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }

    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(s, c).await
    }

    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
}

/// The lighter-branch liar of story_12_3.rs:225-240: `e` holds the lighter branch, `f` (us) the heavier.
fn lighter_liar_setup() -> (tempfile::TempDir, tempfile::TempDir, Arc<ChainModelHost>, Arc<ChainModelHost>, u128) {
    let (de, df) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states(3);
    let (light, heavy) = (extend(&mut x, 2, 50), extend(&mut y, 5, 70));
    let (e, f) = (host_in(de.path()), host_in(df.path()));
    apply_all(&e, &common);
    apply_all(&e, &light);
    apply_all(&f, &common);
    apply_all(&f, &heavy);
    let ours = f.tip_claim().unwrap().unwrap().1.unwrap();
    let truth = e.tip_claim().unwrap().unwrap().1.unwrap();
    (de, df, e, f, ours - truth + 1)
}

/// Story 12.14 (DW-570, V12.3-1 case a): a liar that answers a new tip hash to every plain `tip()` no longer reads as "an honest reorg":
/// the sync is judged against the claim, and it is `ClaimNotMet`.
#[tokio::test]
async fn vikram_12_3_a_liar_that_flips_its_tip_hash_is_claim_not_met() {
    let (_de, _df, e, f, bump) = lighter_liar_setup();
    let liar = FlippingLiar { inner: ClaimPeer::new(&e, bump), asks: Default::default() };
    let poll = liar.tip_claim().await.unwrap();
    let r = AgcSynchronizer::new(driver_of(&f)).sync_with_claim(&liar, poll).await;
    assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "{r:?}");
}

/// Story 12.14 (DW-570, V12.3-1 case b): a liar that claims only to the poll is judged against the poll's claim, pinned for the sync.
#[tokio::test]
async fn vikram_12_3_a_liar_that_claims_only_to_the_poll_is_claim_not_met() {
    let (_de, _df, e, f, bump) = lighter_liar_setup();
    let liar = OnceLiar { inner: ClaimPeer::new(&e, bump), asked: Default::default() };
    // The poll's ask: a claim heavier than ours, so `judge` says Sync (agc_peer_sync.rs `judge`).
    let poll = liar.tip_claim().await.unwrap().unwrap();
    assert!(poll.work.unwrap() > f.tip_claim().unwrap().unwrap().1.unwrap());
    let r = AgcSynchronizer::new(driver_of(&f)).sync_with_claim(&liar, Some(poll)).await;
    assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "{r:?}");
}


// ---- Story 12.14: cases c and d, the bad-proof-of-work header, and the honest peers the fix must not ban -----------------------------------

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// A peer whose tip claims `extra` more HEIGHT than its chain has (a claim past `fork + MAX_BRANCH_LEN`), the rest delegated.
struct HeightLiar {
    inner: ClaimPeer,
    extra: u64,
}

#[async_trait]
impl AgcSyncPeer for HeightLiar {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(self.inner.tip_claim().await?.map(|c| AgcTipClaim { height: c.height + self.extra, ..c }))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }

    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(s, c).await
    }

    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
}

/// A peer that serves no headers (`no_headers`) or answers `find_split` with nothing (`no_ancestor`).
struct Mute {
    inner: ClaimPeer,
    no_headers: bool,
    no_ancestor: bool,
}

#[async_trait]
impl AgcSyncPeer for Mute {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        self.inner.tip_claim().await
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        if self.no_ancestor {
            return Ok(None);
        }
        self.inner.find_split(points).await
    }

    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        if self.no_headers {
            return Ok(Vec::new());
        }
        self.inner.headers(s, c).await
    }

    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
}

/// (c) A claim above `fork + MAX_BRANCH_LEN` (here the round is lowered to 2) whose chain delivers less: the prefix path skips the work
/// check, and the short answer used to be an unnamed `PeerFault`. It is `ClaimNotMet`.
#[tokio::test]
async fn claim_escape_c_height_past_branch_len() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 3, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let liar = HeightLiar { inner: ClaimPeer::new(&a, 1), extra: 10 };
    let poll = liar.tip_claim().await.unwrap();
    let r = AgcSynchronizer::new(driver_of(&b)).with_max_branch_len(2).sync_with_claim(&liar, poll).await;
    assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "{r:?}");
    // the same chain, claimed honestly in full, is no fault
    let honest = ClaimPeer::new(&a, 0);
    let poll = honest.tip_claim().await.unwrap();
    let out = AgcSynchronizer::new(driver_of(&b)).with_max_branch_len(2).sync_with_claim(&honest, poll).await.expect("honest");
    assert_eq!(b.tip().unwrap(), a.tip().unwrap());
    assert_eq!(out.blocks_applied, 1, "two blocks were applied by the failed attempt; one is left");
}

/// (d) A peer that claimed more work than ours and serves no headers, or no common ancestor: `ClaimNotMet`, not an unnamed fault.
#[tokio::test]
async fn claim_escape_d_no_headers() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 3, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    for (no_headers, no_ancestor) in [(true, false), (false, true)] {
        let peer = Mute { inner: ClaimPeer::new(&a, 0), no_headers, no_ancestor };
        let poll = peer.tip_claim().await.unwrap();
        let r = AgcSynchronizer::new(driver_of(&b)).sync_with_claim(&peer, poll).await;
        assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "no_headers={no_headers} no_ancestor={no_ancestor}: {r:?}");
        assert_eq!(b.tip().unwrap().unwrap().height, 0);
    }
    // a poll claim WITHOUT work pins nothing, but the peer's own first-round claim then pins the sync (the real chain's work, here)
    let peer = Mute { inner: ClaimPeer::new(&a, 0), no_headers: true, no_ancestor: false };
    let r = AgcSynchronizer::new(driver_of(&b)).sync_with_claim(&peer, Some(AgcTipClaim { work: None, ..peer.tip_claim().await.unwrap().unwrap() })).await;
    assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "the first round's own claim pins the sync: {r:?}");
}

/// A peer that serves its headers and then withholds every block body.
struct NoBodies {
    inner: ClaimPeer,
}

#[async_trait]
impl AgcSyncPeer for NoBodies {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        self.inner.tip_claim().await
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }

    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(s, c).await
    }

    async fn blocks(&self, _s: u64, _c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        Ok(Vec::new())
    }
}

/// A peer that claimed more work than ours, served valid headers and then no bodies is `ClaimNotMet`, on the replacing path and on the
/// prefix path (the round lowered to 2), not an unnamed `PeerFault`.
#[tokio::test]
async fn claim_escape_withheld_bodies_after_headers_is_claim_not_met() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 3, 10);
    let da = tempfile::tempdir().unwrap();
    let a = host_in(da.path());
    apply_all(&a, &blocks);
    for branch_len in [None, Some(2)] {
        let db_ = tempfile::tempdir().unwrap();
        let b = host_in(db_.path());
        let peer = NoBodies { inner: ClaimPeer::new(&a, 0) };
        let poll = peer.tip_claim().await.unwrap();
        let mut sync = AgcSynchronizer::new(driver_of(&b));
        if let Some(n) = branch_len {
            sync = sync.with_max_branch_len(n);
        }
        let r = sync.sync_with_claim(&peer, poll).await;
        assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "branch_len={branch_len:?}: {r:?}");
    }
}

/// Serves the chain's headers with the proof of work of the last one broken, and changes its tip (hash) on every claim after the first,
/// which is exactly what the old `peer_moved` pardon read as an honest reorganisation.
struct PowLiar {
    inner: ClaimPeer,
    claims: AtomicUsize,
    header_asks: AtomicUsize,
    /// A header that chains on the real one below it and carries a proof of work that is for another header.
    bad: AgcBlockHeader,
}

#[async_trait]
impl AgcSyncPeer for PowLiar {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let n = self.claims.fetch_add(1, Ordering::SeqCst);
        Ok(self.inner.tip_claim().await?.map(|c| if n == 0 { c } else { AgcTipClaim { hash: FixedHash::from([n as u8; 32]), ..c } }))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }

    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.header_asks.fetch_add(1, Ordering::SeqCst);
        let mut h = self.inner.headers(s, c).await?;
        // The LAST header is replaced (the gate chains the whole branch before it proves any).
        let last = h.len() - 1;
        h[last] = proto::core::AgcBlockHeader::from(&self.bad);
        Ok(h)
    }

    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
}

/// DW-572: a header with bad proof of work is never pardoned by `peer_moved`. The sync ends on the first round (one header request, so one
/// RandomX check: the gate stops at the first bad header), with the peer's fault in its own ban class.
#[tokio::test]
async fn a_bad_pow_header_in_a_sync_round_is_the_peers_fault_and_costs_one_hash_per_id() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 4, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let mut below = state_here();
    for b in &blocks[..3] {
        below.apply_block(b).unwrap();
    }
    let bad = build(&mut below, Build { pow_for_other: true, ..Build::new(Vec::new(), 99) }).header;
    let liar = PowLiar { inner: ClaimPeer::new(&a, 0), claims: Default::default(), header_asks: Default::default(), bad };
    let poll = liar.tip_claim().await.unwrap();
    let started = std::time::Instant::now();
    let r = AgcSynchronizer::new(driver_of(&b)).sync_with_claim(&liar, poll).await;
    eprintln!("DW-572: a sync that ends on a bad-proof-of-work header took {:?} (one round)", started.elapsed());
    assert!(matches!(r, Err(AgcSyncError::BadProofOfWork(_))), "{r:?}");
    assert_eq!(liar.header_asks.load(Ordering::SeqCst), 1, "one round, one header request: the pardon did not restart the round");
    assert_eq!(b.tip().unwrap().unwrap().height, 0);
    // its ban class is pinned in `ban_policy.rs` (`ban_class_a_syncs_errors_ban_only_when_the_claim_was_not_met`)
}

/// An honest peer that serves from `first` until a sync asks for its bodies, then from `second` (it reorganised onto a heavier chain, or
/// extended, in between).
struct Moving {
    first: ClaimPeer,
    second: ClaimPeer,
    flipped: AtomicBool,
}

impl Moving {
    fn now(&self) -> &ClaimPeer {
        if self.flipped.load(Ordering::SeqCst) {
            &self.second
        } else {
            &self.first
        }
    }
}

#[async_trait]
impl AgcSyncPeer for Moving {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.now().tip().await
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        self.now().tip_claim().await
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.now().find_split(points).await
    }

    async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.now().headers(s, c).await
    }

    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.flipped.store(true, Ordering::SeqCst);
        self.now().blocks(s, c).await
    }
}

/// Builds `common` blocks both hosts share, then a branch of `first_len` on the peer's first chain and `second_len` (heavier) on its
/// second. Returns (our host, first, second, dirs).
fn moving_setup(
    common: u64,
    first_len: u64,
    second_len: u64,
) -> (Vec<tempfile::TempDir>, Arc<ChainModelHost>, Arc<ChainModelHost>, Arc<ChainModelHost>) {
    let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
    let (mut x, mut y, shared) = two_states(common);
    let (light, heavy) = (extend(&mut x, first_len, 50), extend(&mut y, second_len, 5_000));
    let (ours, first, second) = (host_in(dirs[0].path()), host_in(dirs[1].path()), host_in(dirs[2].path()));
    apply_all(&ours, &shared);
    apply_all(&first, &shared);
    apply_all(&first, &light);
    apply_all(&second, &shared);
    apply_all(&second, &heavy);
    (dirs, ours, first, second)
}

/// A peer whose tip moves up mid-sync, with a claim at least what it owed, is pardoned: no error, and we end on its tip.
#[tokio::test]
async fn honest_peer_that_extends_mid_sync_is_not_banned() {
    // the second chain is the first plus more blocks: the same host, extended while the sync is running
    let mut twin = state_here();
    let all = extend(&mut twin, 8, 10);
    let dirs: Vec<_> = (0..2).map(|_| tempfile::tempdir().unwrap()).collect();
    let (a, b) = (host_in(dirs[0].path()), host_in(dirs[1].path()));
    apply_all(&a, &all[..5]);
    struct Extends {
        peer: ClaimPeer,
        host: Arc<ChainModelHost>,
        rest: Vec<AgcBlock>,
        done: AtomicBool,
    }
    #[async_trait]
    impl AgcSyncPeer for Extends {
        async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
            self.peer.tip().await
        }
        async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
            self.peer.tip_claim().await
        }
        async fn find_split(&self, p: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
            self.peer.find_split(p).await
        }
        async fn headers(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
            let out = self.peer.headers(s, c).await?;
            if !self.done.swap(true, Ordering::SeqCst) {
                apply_all(&self.host, &self.rest);
            }
            Ok(out)
        }
        async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
            self.peer.blocks(s, c).await
        }
    }
    let peer = Extends { peer: ClaimPeer::new(&a, 0), host: a.clone(), rest: all[5..].to_vec(), done: AtomicBool::new(false) };
    let poll = peer.tip_claim().await.unwrap();
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with_claim(&peer, poll).await.expect("an honest peer that extends is no fault");
    assert_eq!(out.blocks_applied, 8);
    assert_eq!(b.tip().unwrap(), a.tip().unwrap());
}

/// A peer that reorganises onto a HEAVIER chain mid-sync (its bodies no longer match the headers it served) is pardoned, because its new
/// claim is at least what it owed; the next round takes the new chain. Here the new chain is 720 headers (`MAX_BRANCH_LEN`) long, served
/// through a metered response (`with_response_budget`, a smaller budget than `MAX_AGC_SYNC_RESPONSE_BYTES` = 64 MiB, which empty blocks
/// cannot reach), so the headers arrive over several requests.
#[tokio::test]
async fn honest_peer_that_reorgs_heavier_mid_sync_is_not_banned() {
    for (second_len, budget) in [(5u64, None), (crate::chain_storage::agc_state::MAX_BRANCH_LEN, Some(40_000u64))] {
        let (_dirs, ours, first, second) = moving_setup(2, 3, second_len);
        let mut second_peer = ClaimPeer::new(&second, 0);
        if let Some(b) = budget {
            second_peer.service = AgcSyncRpcService::new(Some(driver_of(&second))).with_network(NET).with_response_budget(b);
        }
        let peer = Moving { first: ClaimPeer::new(&first, 0), second: second_peer, flipped: AtomicBool::new(false) };
        let poll = peer.tip_claim().await.unwrap();
        let out = AgcSynchronizer::new(driver_of(&ours))
            .sync_with_claim(&peer, poll)
            .await
            .unwrap_or_else(|e| panic!("an honest peer that reorganised heavier is no fault (len {second_len}): {e:?}"));
        assert_eq!(out.blocks_applied, second_len);
        assert_eq!(ours.tip().unwrap(), second.tip().unwrap());
    }
}

// ---- Story 12.14 review patches ---------------------------------------------------------------------------------------------------

/// Changes its tip hash on every claim, always claiming at least what it owed, and serves no headers: every round is "pardoned" as a peer
/// that moved, so only the rounds cap ends the sync.
struct Churn {
    inner: ClaimPeer,
    n: AtomicUsize,
}

#[async_trait]
impl AgcSyncPeer for Churn {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }

    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let n = self.n.fetch_add(1, Ordering::SeqCst) as u64;
        Ok(self.inner.tip_claim().await?.map(|c| AgcTipClaim { hash: FixedHash::from([(n % 250) as u8 + 1; 32]), ..c }))
    }

    async fn find_split(&self, p: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(p).await
    }

    async fn headers(&self, _s: u64, _c: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(Vec::new())
    }

    async fn blocks(&self, s: u64, c: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(s, c).await
    }
}

/// A peer that owes work and keeps changing its tip with a claim at least `owed` is pardoned each round; the rounds cap ends the sync and,
/// because our work is below what it owes, the error is `ClaimNotMet`, not `Transport`. Without a claim owed, the cap stays `Transport`.
#[tokio::test]
async fn a_peer_that_keeps_moving_with_a_claim_at_least_owed_ends_in_claim_not_met_at_the_rounds_cap() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 3, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let peer = Churn { inner: ClaimPeer::new(&a, 0), n: Default::default() };
    let poll = peer.tip_claim().await.unwrap();
    let r = AgcSynchronizer::new(driver_of(&b)).with_max_rounds(3).sync_with_claim(&peer, poll).await;
    assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "{r:?}");
    assert!(peer.n.load(Ordering::SeqCst) > 3, "the rounds were pardoned, not ended by the first short answer");
    // a peer that never claimed any work owes none: the cap is the network's, as before
    struct NoWork(Churn);
    #[async_trait]
    impl AgcSyncPeer for NoWork {
        async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
            self.0.tip().await
        }
        async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
            Ok(self.0.tip_claim().await?.map(|c| AgcTipClaim { work: None, ..c }))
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
    let quiet = NoWork(Churn { inner: ClaimPeer::new(&a, 0), n: Default::default() });
    let r = AgcSynchronizer::new(driver_of(&b)).with_max_rounds(3).sync_with(&quiet).await;
    assert!(matches!(r, Err(AgcSyncError::Transport(_))), "{r:?}");
}

/// The two "nothing to fetch" exits: the peer's tip IS ours, or lies on our chain (the peer is behind us). A peer that claimed more work
/// than we hold at either is a liar.
#[tokio::test]
async fn a_peer_that_is_behind_us_or_at_our_tip_but_claimed_more_work_is_claim_not_met() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 4, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks[..2]);
    apply_all(&b, &blocks);
    let (theirs, ours) = (a.tip_claim().unwrap().unwrap().1.unwrap(), b.tip_claim().unwrap().unwrap().1.unwrap());
    // behind us (fork == the peer's height): honest is no fault; a claim above our work is
    let honest = ClaimPeer::new(&a, 0);
    let poll = honest.tip_claim().await.unwrap();
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with_claim(&honest, poll).await.expect("an honest peer behind us");
    assert_eq!(out.blocks_applied, 0);
    let liar = ClaimPeer::new(&a, ours - theirs + 1);
    let poll = liar.tip_claim().await.unwrap();
    let r = AgcSynchronizer::new(driver_of(&b)).sync_with_claim(&liar, poll).await;
    assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "behind us: {r:?}");
    // at our tip (peer_hash == local.hash)
    let same = tempfile::tempdir().unwrap();
    let c = host_in(same.path());
    apply_all(&c, &blocks);
    let liar = ClaimPeer::new(&c, 1);
    let poll = liar.tip_claim().await.unwrap();
    let r = AgcSynchronizer::new(driver_of(&b)).sync_with_claim(&liar, poll).await;
    assert!(matches!(r, Err(AgcSyncError::ClaimNotMet { .. })), "at our tip: {r:?}");
}

/// Story 12.15 (DW-568): the progress counter is verified headers (past the proof-of-work gate) plus matched bodies, and nothing else.
#[tokio::test]
async fn sync_with_progress_counts_verified_headers_plus_matched_bodies() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 4, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let peer = ClaimPeer::new(&a, 0);
    let poll = peer.tip_claim().await.unwrap();
    let progress = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let out = AgcSynchronizer::new(driver_of(&b)).sync_with_progress(&peer, poll, progress.clone()).await.expect("an honest extension");
    assert_eq!(out.blocks_applied, 4);
    assert_eq!(progress.load(Ordering::SeqCst), 4 + 4, "4 headers past proof of work + 4 bodies matched");
}

/// Story 12.15 (DW-568): a heavier BRANCH sync counts too, through the held-branch loop, not only the extension loop.
#[tokio::test]
async fn sync_with_progress_counts_a_branch_sync_through_the_held_branch_loop() {
    let (dc, dd) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut x, mut y, common) = two_states(3);
    let (a_branch, b_branch) = (extend(&mut x, 5, 50), extend(&mut y, 2, 70));
    let (c, d) = (host_in(dc.path()), host_in(dd.path()));
    apply_all(&c, &common);
    apply_all(&c, &a_branch);
    apply_all(&d, &common);
    apply_all(&d, &b_branch);
    let peer = ClaimPeer::new(&c, 0);
    let poll = peer.tip_claim().await.unwrap();
    let progress = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let out = AgcSynchronizer::new(driver_of(&d)).sync_with_progress(&peer, poll, progress.clone()).await.expect("a heavier branch");
    assert_eq!((out.reorg_fork_height, out.blocks_applied), (Some(3), 5));
    assert_eq!(progress.load(Ordering::SeqCst), 5 + 5, "5 branch headers past proof of work + 5 bodies matched");
}

/// Story 12.15: a header that fails proof of work verifies nothing, so the counter stays 0 and the sync gate is never held by it.
#[tokio::test]
async fn sync_with_progress_stays_zero_when_a_header_fails_proof_of_work() {
    let mut twin = state_here();
    let blocks = extend(&mut twin, 4, 10);
    let (da, db_) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (host_in(da.path()), host_in(db_.path()));
    apply_all(&a, &blocks);
    let mut below = state_here();
    for b in &blocks[..3] {
        below.apply_block(b).unwrap();
    }
    let bad = build(&mut below, Build { pow_for_other: true, ..Build::new(Vec::new(), 99) }).header;
    let liar = PowLiar { inner: ClaimPeer::new(&a, 0), claims: Default::default(), header_asks: Default::default(), bad };
    let poll = liar.tip_claim().await.unwrap();
    let progress = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let r = AgcSynchronizer::new(driver_of(&b)).sync_with_progress(&liar, poll, progress.clone()).await;
    assert!(matches!(r, Err(AgcSyncError::BadProofOfWork(_))), "{r:?}");
    assert_eq!(progress.load(Ordering::SeqCst), 0, "nothing verified");
}

// ---- Story 12.22 (DW-573): the header-read budget is per peer over a window ----------------------------------------------------

/// Two header requests from one peer inside the window draw on ONE budget: the second is served only the remainder, a third is told to
/// retry, and (a peer's window being its own) another peer is untouched.
#[tokio::test]
async fn back_to_back_header_requests_share_one_per_peer_window() {
    let da = tempfile::tempdir().unwrap();
    let mut twin = state_here();
    let blocks = extend(&mut twin, 8, 10);
    let a = host_in(da.path());
    apply_all(&a, &blocks);
    // Measure what one block costs to read, then size the window at about 3.5 blocks.
    let probe = ClaimPeer::new(&a, 0);
    let cost = {
        let d = driver_of(&a);
        d.header_bytes_at(1).unwrap().unwrap().1
    };
    let window = cost * 7 / 2;
    let mut peer = probe;
    peer.service = AgcSyncRpcService::new(Some(driver_of(&a))).with_network(NET).with_header_window(Duration::from_secs(3600), window);
    let first = peer.headers(1, 8).await.unwrap().len() as u64;
    assert!(first >= 3 && first < 8, "the first request stops after the block that crossed the window: {first}");
    let second = peer.headers(1, 8).await;
    let served = first + second.as_ref().map(|h| h.len() as u64).unwrap_or(0);
    assert!(served * cost <= window + cost, "together they read at most the window's budget (plus the block that crossed it)");
    let third = peer.headers(1, 8).await;
    assert!(third.is_err(), "a spent window is told to retry, not served a second full budget");
    assert!(format!("{third:?}").contains("retry later"));
    // another peer has its own window
    let windows = peer.service.header_windows();
    assert_eq!(windows.remaining(b"someone else", std::time::Instant::now()), window);
}

/// An honest sync of a 720-header branch is served in full and never meets the window.
#[tokio::test]
async fn honest_720_header_sync_stays_inside_the_header_window() {
    let da = tempfile::tempdir().unwrap();
    let mut twin = state_here();
    let blocks = extend(&mut twin, crate::chain_storage::agc_state::MAX_BRANCH_LEN, 10);
    let a = host_in(da.path());
    apply_all(&a, &blocks);
    let peer = ClaimPeer::new(&a, 0);
    let got = peer.headers(1, crate::chain_storage::agc_state::MAX_BRANCH_LEN).await.unwrap();
    assert_eq!(got.len() as u64, crate::chain_storage::agc_state::MAX_BRANCH_LEN);
}
