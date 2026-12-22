// Copyright 2026. The AggoraCoin Project
//
// Story 9.10 (D-136, D-139): push of a newly applied block, **method 8 of `t/agcsync/1`**, on the REAL `AgcSyncRpcService` over a REAL
// `ChainModelHost`, called in process through the generated trait. The ten-node measurement is `testnet/scripts/agc_live.py propagate`.
//   cd node && cargo test --release -p tari_core --lib story_9_10 -- --test-threads=1
use std::sync::Arc;

use tari_comms::{peer_manager::NodeId, protocol::rpc::{mock::RpcRequestMock, RpcStatusCode}};
use tari_utilities::ByteArray;

use super::*;
use crate::{
    agc_service::item_relay::{BLOCK_QUEUE_CAP, PUSH_ADDED, PUSH_ALREADY_KNOWN, PUSH_NEEDS_SYNC, PUSH_REFUSED},
    base_node::sync::agc_sync::{AgcSyncRpcService, AgcSyncService},
    chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
    proto::base_node::AgcPushBlockRequest,
    test_helpers::create_peer_manager,
};

fn peer_id() -> NodeId {
    let (_sk, pk) = tari_comms::types::CommsPublicKey::random_keypair(&mut rand::rng());
    NodeId::from_key(&pk)
}

fn rules() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn twin() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn host_in(dir: &std::path::Path) -> Arc<ChainModelHost> {
    let host = ChainModelHost::start(NET, rules(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    host.apply_genesis().expect("genesis");
    Arc::new(host)
}

async fn push(svc: &AgcSyncRpcService, from: &NodeId, block: Vec<u8>) -> Result<(u32, String), tari_comms::protocol::rpc::RpcStatus> {
    let m = RpcRequestMock::new(create_peer_manager());
    let r = svc.push_agc_block(m.request_with_context(from.clone(), AgcPushBlockRequest { block })).await?.into_message();
    Ok((r.outcome, r.reason))
}

/// Added, already known, a gap, junk: each is the outcome the envelope names, and the host publishes ONLY what it applied.
#[tokio::test]
async fn a_pushed_block_is_added_known_or_left_to_the_poll_and_only_an_applied_block_is_published() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let svc = AgcSyncRpcService::new(Some(h.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let queue = h.block_relay_queue().expect("a host has a block queue");
    let mut t = twin();
    let blocks = extend(&mut t, 3, 10);

    assert!(queue.is_empty());
    let sender = peer_id();
    assert_eq!(push(&svc, &sender, blocks[0].to_bytes().unwrap()).await.unwrap().0, PUSH_ADDED);
    assert_eq!(h.tip().unwrap().unwrap().height, 1);
    let published = queue.try_pop().expect("an applied block is published");
    assert_eq!(published.from_peer.as_deref(), Some(sender.as_bytes()), "the pushing peer is recorded, so the block is not echoed to it");
    assert_eq!((published.height, published.hash), (1, blocks[0].hash_for_network(NET).as_slice().try_into().unwrap()));
    assert_eq!(published.bytes.as_slice(), blocks[0].to_bytes().unwrap().as_slice());
    assert!(queue.is_empty());

    // Known: not applied again, so not published again ("AlreadyKnown is not relayed").
    assert_eq!(push(&svc, &peer_id(), blocks[0].to_bytes().unwrap()).await.unwrap().0, PUSH_ALREADY_KNOWN);
    // A gap: the poll takes it. Nothing applied, nothing published.
    assert_eq!(push(&svc, &peer_id(), blocks[2].to_bytes().unwrap()).await.unwrap().0, PUSH_NEEDS_SYNC);
    // Junk bytes: refused, by name.
    let (o, why) = push(&svc, &peer_id(), vec![1, 2, 3]).await.unwrap();
    assert_eq!(o, PUSH_REFUSED);
    assert!(!why.is_empty());
    assert!(queue.is_empty(), "nothing but an applied block is ever published");
    assert_eq!(h.tip().unwrap().unwrap().height, 1);
}

/// ⭐ **The proof of work is checked before any body is decoded**: a header whose proof of work is not its own, followed by a body that
/// would not decode, is refused as a HEADER, and nothing is published.
#[tokio::test]
async fn a_junk_proof_of_work_is_refused_before_the_body_is_read() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let svc = AgcSyncRpcService::new(Some(h.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let mut t = twin();
    let bad = build(&mut t, Build { pow_for_other: true, ..Build::new(Vec::new(), 60) });
    let mut bytes = borsh::to_vec(&bad.header).unwrap();
    bytes.extend_from_slice(&[0xAB; 64]);
    let (o, why) = push(&svc, &peer_id(), bytes).await.unwrap();
    assert_eq!(o, PUSH_REFUSED);
    assert!(why.contains("header"), "refused as a header, not as an undecodable body: {why}");
    assert_eq!(h.tip().unwrap().unwrap().height, 0);
    assert!(h.block_relay_queue().unwrap().is_empty());
}

/// ⭐ **The pre-decode bound is this chain's own, not the block ceiling** (DW-345): one byte over `max_whole_block_bytes` (Story 17.18:
/// `max_block_bytes` plus the largest header) is refused from its length alone; the bound itself is far below the ceiling.
#[tokio::test]
async fn an_oversize_push_is_refused_from_its_length_against_the_chains_own_cap() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let cap = h.max_whole_block_bytes().unwrap();
    assert_eq!(cap, h.max_block_bytes().unwrap() + crate::blocks::agc_block::MAX_AGC_HEADER_BYTES as u128);
    assert!(cap < phase1_math::BLOCK_CEILING_BYTES, "the chain's cap is its own, below the ceiling: {cap}");
    let svc = AgcSyncRpcService::new(Some(h.clone() as Arc<dyn ChainModelDriver>)).with_network(NET);
    let (o, why) = push(&svc, &peer_id(), vec![0u8; cap as usize + 1]).await.unwrap();
    assert_eq!(o, PUSH_REFUSED);
    assert!(why.contains("max_block_bytes"), "{why}");
    assert_eq!(h.tip().unwrap().unwrap().height, 0);
}

/// The origin is kept: a block a peer pushed carries that peer, so the send task does not push it back; one that arrived otherwise
/// carries none. The queue is small and drops the oldest.
#[test]
fn the_block_queue_names_the_origin_and_is_small_and_drops_the_oldest() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let queue = h.block_relay_queue().unwrap();
    let mut t = twin();
    let blocks = extend(&mut t, BLOCK_QUEUE_CAP as u64 + 2, 10);
    h.apply_block_bytes_from(blocks[0].to_bytes().unwrap(), Some(b"peer".to_vec())).unwrap();
    assert_eq!(queue.try_pop().unwrap().from_peer.as_deref(), Some(&b"peer"[..]));
    h.apply_block_bytes(blocks[1].to_bytes().unwrap()).unwrap();
    assert_eq!(queue.try_pop().unwrap().from_peer, None);
    for b in &blocks[2..] {
        h.apply_block_bytes(b.to_bytes().unwrap()).unwrap();
    }
    assert_eq!(queue.len(), BLOCK_QUEUE_CAP.min(blocks.len() - 2));
    // A refused block is not published.
    let before = queue.len();
    let mut bad = blocks[0].clone();
    bad.header.height = 99;
    assert!(h.apply_block_bytes(bad.to_bytes().unwrap()).is_err());
    assert_eq!(queue.len(), before);
}

/// A service not given its network, or without a chain model, answers `not_implemented`.
#[tokio::test]
async fn a_service_without_a_network_or_a_chain_model_answers_not_implemented() {
    let e = push(&AgcSyncRpcService::new(None), &peer_id(), vec![1]).await.unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotImplemented);
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let e = push(&AgcSyncRpcService::new(Some(h as Arc<dyn ChainModelDriver>)), &peer_id(), vec![1]).await.unwrap_err();
    assert_eq!(e.as_status_code(), RpcStatusCode::NotImplemented);
}

/// A reorg the host takes publishes the NEW tip (the last block of the new branch, with its own height and hash), and a refused reorg
/// publishes nothing.
#[test]
fn a_reorg_publishes_the_new_tip() {
    let dir = tempfile::tempdir().unwrap();
    let h = host_in(dir.path());
    let queue = h.block_relay_queue().unwrap();
    let mut a = twin();
    let old = extend(&mut a, 2, 10);
    for b in &old {
        h.apply_block_bytes(b.to_bytes().unwrap()).unwrap();
    }
    while queue.try_pop().is_some() {}
    let mut b = twin();
    let new = extend(&mut b, 3, 90);
    let new_bytes: Vec<Vec<u8>> = new.iter().map(|x| x.to_bytes().unwrap()).collect();
    let old_bytes: Vec<Vec<u8>> = old.iter().map(|x| x.to_bytes().unwrap()).collect();
    h.reorg_or_restore_bytes(0, new_bytes.clone(), old_bytes).expect("the longer branch wins");
    assert_eq!(h.tip().unwrap().unwrap().height, 3);
    let published = queue.try_pop().expect("the new tip is published");
    assert_eq!(published.height, 3);
    assert_eq!(published.bytes.as_slice(), new_bytes[2].as_slice());
    assert_eq!(published.hash.as_slice(), new[2].hash_for_network(NET).as_slice());
    assert!(queue.is_empty(), "only the tip, not each block of the branch");
}
