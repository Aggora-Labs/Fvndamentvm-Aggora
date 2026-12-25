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
    let poll = crate::agc_peer_sync::poll_one(
        conn,
        peer,
        true,
        false,
        &synchronizer,
        driver,
        &gate,
        &forced,
        None,
        &reservations,
        &clients,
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
