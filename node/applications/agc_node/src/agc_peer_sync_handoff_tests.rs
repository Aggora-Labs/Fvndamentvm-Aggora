// Copyright 2026. The AggoraCoin Project
//
// Story 12.14 (DW-570): the poll's hand-off, tested with a fake peer and a fake chain model. A `#[cfg(test)]` file of its own (declared
// in `lib.rs` under that attribute, so compiled into no node) because the fake driver implements the trait's `build_template` verb and the
// fake peer names the wire block types, which the reachability guards allow only in files named EXACTLY.
use std::sync::Arc;

use tari_common_types::types::FixedHash;
use tari_comms::peer_manager::NodeId;
use tari_core::{
    agc_service::BanPolicy,
    base_node::sync::agc_sync::{AgcSyncError, AgcSyncPeer, AgcSynchronizer, AgcTipClaim},
    chain_storage::chain_model_driver::{
        ChainModelDriver,
        DrivenBlock,
        DrivenForkChoice,
        DrivenReorg,
        DrivenTemplate,
        DrivenTip,
        DriverError,
        DriverHealth,
    },
};
use tari_utilities::ByteArray;
use tokio::time;

use crate::agc_peer_sync::sync_and_report;

fn hash(b: u8) -> FixedHash {
    FixedHash::from([b; 32])
}

fn node(b: u8) -> NodeId {
    NodeId::try_from([b; NodeId::byte_size()].as_slice()).unwrap()
}

/// A chain model with only a genesis (height 0, work 10) that answers the verbs a sync that fails early makes.
struct GenesisOnly;

impl ChainModelDriver for GenesisOnly {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(Some(DrivenTip { height: 0, hash: hash(0) }))
    }
    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        Ok(Some((DrivenTip { height: 0, hash: hash(0) }, Some(10))))
    }
    fn work_at(&self, _h: u64) -> Result<Option<u128>, DriverError> {
        Ok(Some(10))
    }
    fn hash_at(&self, h: u64) -> Result<Option<FixedHash>, DriverError> {
        Ok((h == 0).then(|| hash(0)))
    }
    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        unreachable!()
    }
    fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        unreachable!()
    }
    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        unreachable!()
    }
    fn health(&self) -> Result<DriverHealth, DriverError> {
        unreachable!()
    }
}

/// Claims heavy work on its FIRST tip answer (the poll's), then none; serves no headers.
struct SilentAfterPoll {
    asked: std::sync::atomic::AtomicBool,
}

#[async_trait::async_trait]
impl AgcSyncPeer for SilentAfterPoll {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((5, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let first = !self.asked.swap(true, std::sync::atomic::Ordering::SeqCst);
        Ok(Some(AgcTipClaim { height: 5, hash: hash(9), work: first.then_some(1_000), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(Some(0))
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(Vec::new())
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlock>, AgcSyncError> {
        Ok(Vec::new())
    }
}

/// Story 12.14 (DW-570): the poll's claim is handed to the sync. A peer that claims heavy work on the poll and then goes silent ends
/// the sync in `ClaimNotMet`, and `sync_and_report` (the seam `poll_one` calls) bans it.
#[tokio::test]
async fn claim_pinning_the_poll_handoff_bans_a_peer_that_claims_on_the_poll_only() {
    let bans = BanPolicy::new();
    let peer = node(77);
    let rpc = SilentAfterPoll { asked: Default::default() };
    let theirs = rpc.tip_claim().await.unwrap();
    assert_eq!(theirs.unwrap().work, Some(1_000));
    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let ours = driver.tip_claim().unwrap();
    // the sync itself, without the seam, to see the named error
    let err = AgcSynchronizer::new(driver.clone())
        .sync_with_claim(&SilentAfterPoll { asked: std::sync::atomic::AtomicBool::new(true) }, theirs)
        .await
        .unwrap_err();
    assert!(matches!(err, AgcSyncError::ClaimNotMet { claimed: 1_000, delivered: 10 }), "{err:?}");
    sync_and_report(&peer, &rpc, theirs, &AgcSynchronizer::new(driver.clone()), &ours, time::Instant::now(), Some(&bans), &crate::agc_sync_gate::Lease::detached())
        .await;
    assert!(bans.is_banned(peer.as_bytes()), "ClaimNotMet from the pinned poll claim is a ban");
}

/// The reaper never takes a strongly held connection, so a peer that is slow to answer the tip request must not be
/// held.
#[tokio::test]
async fn a_peer_that_stalls_its_tip_answer_is_not_held_against_the_reaper() {
    let peer = node(5);
    let (conn, mut requests) = tari_comms::test_utils::mocks::create_dummy_peer_connection(peer.clone());
    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let synchronizer = AgcSynchronizer::new(driver.clone());
    let gate = crate::agc_sync_gate::SyncGate::new(Arc::new(tari_core::agc_service::ProvenLedger::new()));
    let (forced, reservations, clients) = (Default::default(), Default::default(), Default::default());
    let held = conn.clone_weak();
    let chain_watch = Default::default();
    let poll = crate::agc_peer_sync::poll_one(
        conn,
        peer,
        true,
        false,
        &synchronizer,
        driver,
        &gate,
        &forced,
        &[],
        None,
        &reservations,
        &clients,
        &chain_watch,
        tari_common::configuration::Network::LocalNet,
    );
    tokio::pin!(poll);
    let request = tokio::select! {
        _ = &mut poll => panic!("the poll ended before it asked for a substream"),
        request = requests.recv() => request.unwrap(),
    };
    assert!(!held.is_strongly_held());
    // the request dropped unanswered ends the poll
    drop(request);
    poll.await;
}

#[tokio::test]
async fn a_granted_sync_holds_a_live_connection_and_skips_a_closed_one() {
    let (conn, requests) = tari_comms::test_utils::mocks::create_dummy_peer_connection(node(5));
    let pin = crate::agc_peer_sync::pin_for_sync(&conn).unwrap();
    assert!(conn.is_strongly_held());
    drop(pin);
    assert!(!conn.is_strongly_held());
    drop(requests);
    assert!(crate::agc_peer_sync::pin_for_sync(&conn).is_none());
}

// ---- a peer whose branch this node will not take is set aside for a short time ---------------------------------------------
//
// Two real nodes over LMDB, each with its own mined blocks, the peer served by the real sync service. Loopback in one process.

mod set_aside {
    use std::{
        collections::HashSet,
        sync::atomic::{AtomicUsize, Ordering},
        time::Duration,
    };

    use tari_common::configuration::Network;
    use tari_comms::protocol::rpc::{mock::RpcRequestMock, RpcStatus};
    use tari_core::{
        agc_service::{ban_policy::DEFAULT_SHORT_BAN_PERIOD, ProvenLedger},
        base_node::sync::agc_sync::{claim_from_tip_response, AgcSyncRpcService, AgcSyncService, MAX_AGC_SYNC_HEADERS},
        chain_storage::agc_selector::ChainModelHost,
        consensus::BaseNodeConsensusManager,
        proof_of_work::randomx_factory::RandomXFactory,
        proto::{
            self,
            base_node::{AgcChainPoint, AgcFindChainSplitRequest, AgcSyncBlocksRequest, AgcSyncHeadersRequest},
        },
        test_helpers::create_peer_manager,
    };
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::{
        consensus::{consensus_constants::PowAlgorithmConstants, ConsensusConstantsBuilder},
        tari_proof_of_work::{Difficulty, PowAlgorithm},
    };

    use super::*;
    use crate::{
        agc_peer_sync::{decide, Decision, Verdict},
        agc_sync_gate::SyncGate,
        grpc::agc_blocks::{submit, template, ProtoCoinbase},
        miner_pow::{build_pow_data, encode_pow_data, MoneroTemplate},
    };

    const NET: Network = Network::LocalNet;

    pub(super) struct Node {
        pub(super) host: Arc<ChainModelHost>,
        _dir: tempfile::TempDir,
    }

    /// A node with `blocks` coinbase-only blocks of difficulty 1 above the genesis; `tag` keeps two nodes' blocks apart.
    pub(super) async fn mined(blocks: u8, tag: u8) -> Node {
        let one = Difficulty::from_u64(1).unwrap();
        let constants = ConsensusConstantsBuilder::new(NET)
            .clear_proof_of_work()
            .add_proof_of_work(PowAlgorithm::RandomXM, PowAlgorithmConstants { min_difficulty: one, max_difficulty: one, target_time: 60 })
            .build();
        let rules = BaseNodeConsensusManager::builder(NET).add_consensus_constants(constants).build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let host = Arc::new(ChainModelHost::start(NET, rules.clone(), dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
        ChainModelDriver::apply_genesis(host.as_ref()).unwrap();
        let driver: Arc<dyn ChainModelDriver> = host.clone();
        for n in 1..=blocks {
            let mut pk = vec![0u8; 32];
            pk[30] = tag;
            pk[31] = n;
            let answer = template(Some(driver.clone()), ProtoCoinbase { pk, tag_field: vec![tag; 32] }).await.expect("template");
            let block = answer.block.expect("block");
            let height = block.header.as_ref().unwrap().height;
            let mm = crate::merge_mining_hash_of(&block, NET).expect("merge-mining hash");
            let (data, _) = build_pow_data(&rules, height, mm, MoneroTemplate::canned().unwrap()).unwrap();
            let block = crate::with_pow_data(block, encode_pow_data(&data).unwrap()).expect("with pow");
            submit(Some(driver.clone()), block).await.expect("the node takes its own block");
        }
        Node { host, _dir: dir }
    }

    /// The real sync service over a node, called in process.
    struct WirePeer {
        service: AgcSyncRpcService,
        mock: RpcRequestMock,
        bodies_asked: AtomicUsize,
    }

    impl WirePeer {
        fn over(node: &Node) -> Self {
            let driver: Arc<dyn ChainModelDriver> = node.host.clone();
            Self {
                service: AgcSyncRpcService::new(Some(driver)),
                mock: RpcRequestMock::new(create_peer_manager()),
                bodies_asked: AtomicUsize::new(0),
            }
        }
    }

    fn status(e: RpcStatus) -> AgcSyncError {
        AgcSyncError::Transport(e.to_string())
    }

    #[async_trait::async_trait]
    impl AgcSyncPeer for WirePeer {
        async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
            Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
        }

        async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
            let r = self.service.get_agc_tip(self.mock.request_with_context(Default::default(), ())).await.map_err(status)?;
            claim_from_tip_response(&r.into_message())
        }

        async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
            let msg = AgcFindChainSplitRequest {
                points: points.into_iter().map(|(height, h)| AgcChainPoint { height, hash: h.to_vec() }).collect(),
            };
            let r = self.service.find_agc_chain_split(self.mock.request_with_context(Default::default(), msg)).await.map_err(status)?;
            let r = r.into_message();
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
            self.bodies_asked.fetch_add(1, Ordering::SeqCst);
            let req = self.mock.request_with_context(Default::default(), AgcSyncBlocksRequest { start_height, count });
            let mut rx = self.service.sync_agc_blocks(req).await.map_err(status)?.into_inner();
            let mut out = Vec::new();
            while let Some(item) = rx.recv().await {
                out.push(item.map_err(status)?);
            }
            Ok(out)
        }
    }

    /// A node's own driver. With `past_the_cap`, it refuses a branch as the engine refuses one it cannot follow: the rewind cap is
    /// a day of blocks, so the refusal is taken from the real engine's other bound of the same kind (a branch longer than the cap).
    struct Own {
        host: Arc<ChainModelHost>,
        past_the_cap: bool,
    }

    impl Own {
        fn refusal(&self) -> DriverError {
            let too_long = vec![vec![0u8]; usize::try_from(MAX_AGC_SYNC_HEADERS).unwrap() + 1];
            self.host.check_headers_bytes(0, too_long).expect_err("longer than a branch may be")
        }
    }

    impl ChainModelDriver for Own {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            self.host.tip()
        }
        fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
            self.host.tip_claim()
        }
        fn work_at(&self, h: u64) -> Result<Option<u128>, DriverError> {
            self.host.work_at(h)
        }
        fn hash_at(&self, h: u64) -> Result<Option<FixedHash>, DriverError> {
            self.host.hash_at(h)
        }
        fn block_bytes_at(&self, h: u64) -> Result<Option<Vec<u8>>, DriverError> {
            self.host.block_bytes_at(h)
        }
        fn max_whole_block_bytes(&self) -> Result<u128, DriverError> {
            self.host.max_whole_block_bytes()
        }
        fn check_headers_bytes_from(&self, fork: u64, headers: Vec<Vec<u8>>, from: Option<Vec<u8>>) -> Result<(), DriverError> {
            if self.past_the_cap {
                return Err(self.refusal());
            }
            self.host.check_headers_bytes_from(fork, headers, from)
        }
        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            ChainModelDriver::apply_genesis(self.host.as_ref())
        }
        fn apply_block_bytes(&self, b: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            self.host.apply_block_bytes(b)
        }
        fn choose_fork_bytes(&self, f: u64, b: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            if self.past_the_cap {
                return Err(self.refusal());
            }
            self.host.choose_fork_bytes(f, b)
        }
        fn reorg_or_restore_bytes(&self, f: u64, n: Vec<Vec<u8>>, o: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            self.host.reorg_or_restore_bytes(f, n, o)
        }
        fn build_template(&self, c: Vec<u8>, h: usize) -> Result<DrivenTemplate, DriverError> {
            self.host.build_template(c, h)
        }
        fn health(&self) -> Result<DriverHealth, DriverError> {
            ChainModelDriver::health(self.host.as_ref())
        }
    }

    /// One poll of `peer`, as `poll_one` makes it once it has the claim: the gate's decision, then the sync under its lease.
    async fn poll(
        forced: &HashSet<NodeId>,
        id: &NodeId,
        peer: &WirePeer,
        synchronizer: &AgcSynchronizer,
        ours: &Option<(DrivenTip, Option<u128>)>,
        theirs: Option<AgcTipClaim>,
        gate: &Arc<SyncGate>,
        bans: &BanPolicy,
    ) {
        let now = time::Instant::now();
        let Decision::Sync(ticket) = decide(forced, id, true, &theirs, ours, gate, now) else { panic!("this poll is to sync") };
        sync_and_report(id, peer, theirs, synchronizer, ours, now, Some(bans), ticket.lease()).await;
    }

    /// The peer is held aside: whatever tip it claims next, it reads not heavier, and only for the short period. It is not banned.
    fn assert_set_aside(forced: &HashSet<NodeId>, id: &NodeId, ours: &Option<(DrivenTip, Option<u128>)>, gate: &Arc<SyncGate>, bans: &BanPolicy) {
        let other = Some(AgcTipClaim { height: 999, hash: hash(9), work: Some(u128::MAX), pruned_below: None, floor_advertised: true });
        let now = time::Instant::now();
        assert!(
            matches!(decide(forced, id, true, &other, ours, gate, now), Decision::Skip(Verdict::NotHeavier)),
            "a new claimed tip does not open the box"
        );
        assert!(!gate.is_boxed(id, now + DEFAULT_SHORT_BAN_PERIOD + Duration::from_secs(1)), "for the short period only");
        assert!(!bans.is_banned(id.as_bytes()), "an honest peer on the other side of a split looks the same: never a ban");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_branch_past_the_rewind_cap_costs_no_body_and_sets_the_peer_aside() {
        let (a, b) = (mined(6, 1).await, mined(3, 2).await);
        let id = node(21);
        // The same for a peer the operator named.
        for forced in [HashSet::new(), [id.clone()].into_iter().collect::<HashSet<_>>()] {
            let peer = WirePeer::over(&a);
            let driver: Arc<dyn ChainModelDriver> = Arc::new(Own { host: b.host.clone(), past_the_cap: true });
            let ours = driver.tip_claim().unwrap();
            let theirs = peer.tip_claim().await.unwrap();
            let (gate, bans) = (SyncGate::new(Arc::new(ProvenLedger::new())), BanPolicy::new());
            poll(&forced, &id, &peer, &AgcSynchronizer::new(driver.clone()), &ours, theirs, &gate, &bans).await;
            assert_eq!(peer.bodies_asked.load(Ordering::SeqCst), 0, "no body of a branch that cannot be applied");
            assert_eq!(driver.tip_claim().unwrap(), ours);
            assert_set_aside(&forced, &id, &ours, &gate, &bans);
        }
    }

    /// Only a branch's worth of a longer chain is judged at once. When that part is not heavier nothing changes by asking again.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_cut_branch_that_is_not_heavier_sets_the_peer_aside() {
        let (a, b) = (mined(6, 1).await, mined(3, 2).await);
        let (id, none) = (node(22), HashSet::new());
        let peer = WirePeer::over(&a);
        let driver: Arc<dyn ChainModelDriver> = b.host.clone();
        let ours = driver.tip_claim().unwrap();
        let theirs = peer.tip_claim().await.unwrap();
        let (gate, bans) = (SyncGate::new(Arc::new(ProvenLedger::new())), BanPolicy::new());
        let synchronizer = AgcSynchronizer::new(driver.clone()).with_max_branch_len(2);
        poll(&none, &id, &peer, &synchronizer, &ours, theirs, &gate, &bans).await;
        assert_eq!(driver.tip_claim().unwrap(), ours, "nothing was taken");
        assert_set_aside(&none, &id, &ours, &gate, &bans);
    }

    /// Unchanged: a heavier branch within the cap is taken, and its peer is not set aside.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_heavier_branch_within_the_cap_is_taken_and_its_peer_is_not_set_aside() {
        let (a, b) = (mined(4, 1).await, mined(2, 2).await);
        let (id, none) = (node(23), HashSet::new());
        let peer = WirePeer::over(&a);
        let driver: Arc<dyn ChainModelDriver> = b.host.clone();
        let ours = driver.tip_claim().unwrap();
        let theirs = peer.tip_claim().await.unwrap();
        let (gate, bans) = (SyncGate::new(Arc::new(ProvenLedger::new())), BanPolicy::new());
        poll(&none, &id, &peer, &AgcSynchronizer::new(driver.clone()), &ours, theirs, &gate, &bans).await;
        assert_eq!(driver.tip_claim().unwrap(), a.host.tip_claim().unwrap());
        assert!(!gate.is_boxed(&id, time::Instant::now()));
    }
    /// A peer that says the chains part at the genesis, whatever it holds, and serves the real headers from there. With `altered` it
    /// claims one block only, and serves the header of this node's own block with another proof of work (difficulty is 1 here, so any will do).
    struct LowSplit {
        inner: WirePeer,
        altered: bool,
        tips: AtomicUsize,
    }

    #[async_trait::async_trait]
    impl AgcSyncPeer for LowSplit {
        async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
            Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
        }
        async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
            let n = self.tips.fetch_add(1, Ordering::SeqCst) % 100;
            Ok(self.inner.tip_claim().await?.map(|c| AgcTipClaim {
                height: if self.altered { 1 } else { c.height },
                hash: hash(100 + u8::try_from(n).unwrap()),
                ..c
            }))
        }
        async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
            Ok(points.iter().any(|(h, _)| *h == 0).then_some(0))
        }
        async fn headers(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
            time::sleep(Duration::from_millis(200)).await;
            let mut out = self.inner.headers(start, count).await?;
            if self.altered {
                let pow = &mut out[0].pow.as_mut().unwrap().pow_data;
                let mut monero = <monero::BlockHeader as monero::consensus::Decodable>::consensus_decode(&mut &pow[..]).unwrap();
                let len = monero::consensus::serialize(&monero).len();
                monero.nonce = monero.nonce.wrapping_add(1);
                *pow = [monero::consensus::serialize(&monero), pow[len..].to_vec()].concat();
            }
            Ok(out)
        }
        async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
            self.inner.bodies_asked.fetch_add(1, Ordering::SeqCst);
            Ok(Vec::new())
        }
    }

    /// This node's own headers earn nothing, whatever height a peer says the chains part at: the engine refuses a branch that begins with a
    /// block of ours, and our own block with another proof of work, which passes the gate, is no new one.
    #[tokio::test(flavor = "multi_thread")]
    async fn dw_2423_a_split_answered_too_low_earns_nothing_for_this_nodes_own_headers() {
        let (a, b) = (mined(6, 1).await, mined(0, 1).await);
        for h in 1..=3 {
            b.host.apply_block_bytes(a.host.block_bytes_at(h).unwrap().unwrap()).unwrap();
        }
        let driver: Arc<dyn ChainModelDriver> = b.host.clone();
        let ours = driver.tip_claim().unwrap();
        // The engine alone holds the first leg, whatever the sync counts; the second is what the sync itself must refuse to count.
        for altered in [false, true] {
            let peer = LowSplit { inner: WirePeer::over(&a), altered, tips: AtomicUsize::new(0) };
            let theirs = peer.tip_claim().await.unwrap();
            let lanes = tari_core::base_node::sync::agc_sync::SyncLanes::new();
            let progress = Arc::new(std::sync::atomic::AtomicU64::new(0));
            let owed = tari_core::base_node::sync::agc_sync::OwedClaim::pinned(theirs);
            let end = AgcSynchronizer::new(driver.clone())
                .with_max_rounds(5)
                .sync_owing(&peer, theirs, progress.clone(), &owed, &Default::default(), &lanes)
                .await;
            println!("altered {altered}: {} credited, ended {end:?}", progress.load(Ordering::SeqCst));
            assert_eq!(progress.load(Ordering::SeqCst), 0, "altered {altered}");
            let passed_the_gate = peer.inner.bodies_asked.load(Ordering::SeqCst) > 0;
            assert_eq!(passed_the_gate, altered, "a body is asked for only when the headers passed the gate");
        }
        assert_eq!(driver.tip_claim().unwrap(), ours);
    }

    /// A repair and a resync both end in a restart, on another chain, and the peer that was set aside is then the one to ask. It is asked
    /// at the first poll, named by the operator or not, on an empty chain and on one with blocks. A box a peer earned by its conduct is
    /// still there after the same restart.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_peer_set_aside_is_asked_at_the_first_poll_after_a_restart() {
        use crate::{
            agc_range_penalty::RangePenalties,
            agc_standing::{self, StandingFile, Tables},
            agc_sync_gate::NotHeavierBox,
        };
        let (a, b, wiped) = (mined(6, 1).await, mined(3, 2).await, mined(0, 3).await);
        let (id, idler) = (node(24), node(25));
        let peer = WirePeer::over(&a);
        let before: Arc<dyn ChainModelDriver> = Arc::new(Own { host: b.host.clone(), past_the_cap: true });
        let ours = before.tip_claim().unwrap();
        let theirs = peer.tip_claim().await.unwrap();
        let (gate, bans) = (SyncGate::new(Arc::new(ProvenLedger::new())), Arc::new(BanPolicy::new()));
        poll(&HashSet::new(), &id, &peer, &AgcSynchronizer::new(before), &ours, theirs.clone(), &gate, &bans).await;
        assert_set_aside(&HashSet::new(), &id, &ours, &gate, &bans);
        let now = time::Instant::now();
        gate.shared().boxed.insert(idler.as_bytes(), now + Duration::from_secs(3_600), now);

        let tables = |proven: &Arc<ProvenLedger>, boxed: &Arc<NotHeavierBox>| Tables {
            proven: proven.clone(),
            bans: bans.clone(),
            boxed: boxed.clone(),
            ranges: Arc::new(RangePenalties::new()),
        };
        for (after, driver) in [("a resync", wiped.host.clone()), ("a repair", b.host.clone())] {
            for forced in [HashSet::new(), [id.clone()].into_iter().collect::<HashSet<_>>()] {
                let dir = tempfile::tempdir().unwrap();
                let file = StandingFile::in_data_dir(dir.path(), NET);
                file.save(&tables(&gate.shared().proven, &gate.shared().boxed)).unwrap();
                let (proven, boxed) = (Arc::new(ProvenLedger::new()), Arc::new(NotHeavierBox::new()));
                let shutdown = tari_shutdown::Shutdown::new();
                let task = agc_standing::start(file, tables(&proven, &boxed), driver.as_ref(), shutdown.to_signal());
                let restarted = SyncGate::with_box(proven, boxed);
                let (now, ours) = (time::Instant::now(), driver.tip_claim().unwrap());
                assert!(restarted.is_boxed(&idler, now), "{after}: a box earned by conduct is kept");
                assert!(
                    matches!(decide(&forced, &id, true, &theirs, &ours, &restarted, now), Decision::Sync(_)),
                    "{after}, {} named peer(s): asked at the first poll",
                    forced.len()
                );
                task.abort();
                let _ = task.await;
            }
        }
    }
}

// ---- the search for a node that keeps every block (`archive_search.rs`) --------------------------------------------------------
//
// Through the real poll loop, connectivity manager and peer pool, over in-memory connections.

mod archive_search_poll {
    use std::time::{Duration, Instant};

    use tari_common::configuration::Network;
    use tari_common_sqlite::connection::{DbConnection, DbConnectionUrl};
    use tari_comms::{
        peer_manager::{
            database::{PeerDatabaseSql, MIGRATIONS},
            PeerFeatures,
            PeerFlags,
        },
        protocol::rpc::RpcServer,
        test_utils::node_identity::build_node_identity,
        transports::MemoryTransport,
        CommsBuilder,
        CommsNode,
        RefKind,
        UnspawnedCommsNode,
    };
    use tari_comms_dht::{Dht, DhtConfig};
    use tari_core::base_node::sync::agc_sync::create_agc_sync_rpc_service;
    use tari_shutdown::{Shutdown, ShutdownSignal};

    use super::{set_aside::mined, *};

    /// A node over the same chain as an archive, which has pruned block 1.
    struct Pruned(Arc<dyn ChainModelDriver>);

    impl ChainModelDriver for Pruned {
        fn pruning_floor(&self) -> Result<Option<u64>, DriverError> {
            Ok(Some(2))
        }
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            self.0.tip()
        }
        fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
            self.0.tip_claim()
        }
        fn work_at(&self, h: u64) -> Result<Option<u128>, DriverError> {
            self.0.work_at(h)
        }
        fn hash_at(&self, h: u64) -> Result<Option<FixedHash>, DriverError> {
            self.0.hash_at(h)
        }
        fn block_bytes_at(&self, h: u64) -> Result<Option<Vec<u8>>, DriverError> {
            if h < 2 { Ok(None) } else { self.0.block_bytes_at(h) }
        }
        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            unreachable!()
        }
        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            unreachable!()
        }
        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            unreachable!()
        }
        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            unreachable!()
        }
        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
            unreachable!()
        }
        fn health(&self) -> Result<DriverHealth, DriverError> {
            unreachable!()
        }
    }

    /// The seeds are not dialled by the connectivity manager here, as on a node that has reached one and has outbound peers enough.
    fn comms(stop: ShutdownSignal) -> UnspawnedCommsNode {
        let identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
        let db = DbConnection::connect_temp_file_and_migrate(MIGRATIONS).unwrap();
        CommsBuilder::new()
            .allow_test_addresses()
            .with_listener_address(identity.first_public_address().unwrap())
            .with_shutdown_signal(stop)
            .with_peer_storage(PeerDatabaseSql::new(db, &identity.to_peer()).unwrap())
            .with_node_identity(identity)
            .with_proactive_dialing_enabled(false)
            .build()
            .unwrap()
    }

    async fn serving(driver: Arc<dyn ChainModelDriver>, stop: ShutdownSignal) -> CommsNode {
        comms(stop)
            .add_protocol_extension(RpcServer::new().add_service(create_agc_sync_rpc_service(Some(driver))))
            .spawn_with_transport(MemoryTransport)
            .await
            .unwrap()
    }

    async fn is_connected(node: &CommsNode, to: &NodeId) -> bool {
        node.connectivity().get_connection(to.clone(), RefKind::Weak).await.unwrap().is_some_and(|c| c.is_connected())
    }

    /// A new node's pool is full of peers that prune. The one node that still has the first blocks is a seed it is not connected to.
    #[tokio::test(flavor = "multi_thread")]
    async fn archive_search_poll_a_new_node_among_twelve_pruned_peers_syncs_from_an_idle_seed() {
        const POOL: usize = 12;
        let stop = Shutdown::new();
        let (archive, new) = (mined(2, 1).await, mined(0, 2).await);
        let whole: Arc<dyn ChainModelDriver> = archive.host.clone();
        let ours: Arc<dyn ChainModelDriver> = new.host.clone();

        let node = comms(stop.to_signal());
        let mut config = DhtConfig::default_local_test();
        config.num_neighbouring_nodes = 0;
        config.num_random_nodes = POOL;
        config.network_discovery.enabled = false;
        let dht_dir = tempfile::tempdir().unwrap();
        let (outbound, _messages) = tokio::sync::mpsc::unbounded_channel();
        let _dht = Dht::builder()
            .with_config(config)
            .with_database_url(DbConnectionUrl::file(dht_dir.path().join("dht.db")))
            .with_outbound_sender(outbound)
            .build(node.node_identity(), node.peer_manager(), node.connectivity(), node.shutdown_signal())
            .await
            .unwrap();
        let node = node.spawn_with_transport(MemoryTransport).await.unwrap();

        let mut pruned = Vec::new();
        for _ in 0..POOL {
            let peer = serving(Arc::new(Pruned(whole.clone())), stop.to_signal()).await;
            node.peer_manager().add_or_update_peer(peer.node_identity().to_peer()).await.unwrap();
            node.connectivity().dial_peer(peer.node_identity().node_id().clone(), RefKind::Weak).await.unwrap();
            pruned.push(peer);
        }
        let seed = serving(whole.clone(), stop.to_signal()).await;
        let seed_id = seed.node_identity().node_id().clone();
        let mut row = seed.node_identity().to_peer();
        row.add_flags(PeerFlags::SEED);
        node.peer_manager().add_or_update_peer(row).await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;

        // The pool is full: an ordinary dial of the seed is closed at once
        let _dialled = node.connectivity().dial_peer(seed_id.clone(), RefKind::Weak).await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert!(!is_connected(&node, &seed_id).await, "the control: nothing holds this connection, and the pool has no place");

        // The first refusal and the dial take a poll each, and the seed is asked at the first or second poll after that, when its connection has settled: about
        // 10 s, and 2 s more if the pool closed it twice. Without the early turn it waits for twelve others, 2 s each; without the second dial, a minute.
        const LIMIT: Duration = Duration::from_secs(25);
        let sync = crate::agc_peer_sync::spawn(ours.clone(), node.clone(), stop.to_signal(), vec![], vec![], Network::LocalNet);
        let started = Instant::now();
        let mut connected_at = None;
        while ours.tip().unwrap() != whole.tip().unwrap() {
            assert!(started.elapsed() < LIMIT, "still at {:?}; seed connected at {connected_at:?}", ours.tip().unwrap());
            match (is_connected(&node, &seed_id).await, connected_at) {
                (true, None) => connected_at = Some(started.elapsed()),
                // The pool was faster than the handle: it is dialled again
                (false, Some(at)) if started.elapsed() < at + Duration::from_secs(1) => connected_at = None,
                (false, Some(at)) => panic!("the seed's connection, up at {at:?}, was closed at {:?} before the sync", started.elapsed()),
                _ => {},
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        println!("seed connected after {connected_at:?}, tip reached after {:?}", started.elapsed());
        for peer in &pruned {
            assert!(is_connected(&node, peer.node_identity().node_id()).await, "no peer lost its place for it");
        }
        drop(stop);
        sync.await.unwrap();
    }
}
