// Copyright 2026. The AggoraCoin Project
//
// Story 27.8 (DW-1485): **strangers cannot use up the mining-key budget.** A block on a RandomX key this node has not built costs a build (a 256 MiB
// cache), and every peer without a build credit shares one small budget for those (`pow_gate.rs`: two at once, then one every 90 seconds). Strangers
// keep it empty with blocks on new keys whose work falls short. A peer this node chose must still get its honest block in.
//
// The REAL push handlers over the REAL chain model and real RandomX. The stand-in is the network: each call states what the server would have read
// from the connection.
use std::{
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

use tari_comms::protocol::rpc::SessionOrigin;
use tari_storage::lmdb_store::LMDBConfig;
use tari_transaction_components::{
    consensus::{consensus_constants::PowAlgorithmConstants, ConsensusConstantsBuilder},
    tari_proof_of_work::{Difficulty, PowAlgorithm},
};

use super::service::AgcSyncRpcService;
use crate::{
    agc_service::{
        item_relay::{PUSH_ADDED, PUSH_NEEDS_SYNC, PUSH_REFUSED},
        AgcCompactBlock,
    },
    blocks::agc_block::{AgcBlock, AgcHeaderView},
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, DrivenTemplate},
    },
    consensus::BaseNodeConsensusManager,
    proof_of_work::{monero_randomx_difficulty, randomx_factory::RandomXFactory},
    proto::base_node::{AgcPushBlockRequest, AgcPushCompactRequest},
    test_helpers::merge_mining::monero_pow_for,
    validation::payment::TAG_FIELD_LEN,
};

const NET: tari_common::configuration::Network = tari_common::configuration::Network::LocalNet;
/// High enough that a junk block's work misses it, low enough that the honest block is found in a few dozen hashes.
const TARGET: u64 = 32;
/// ⭐ **The bound, stated before the run:** a chosen peer's honest block is in this node's chain within 30 seconds of its first push, while strangers
/// keep pushing. It is a third of the 90 seconds one build takes to come back to the strangers' budget, so a pass cannot be that refill.
const BOUND: Duration = Duration::from_secs(30);
const RETRY_EVERY: Duration = Duration::from_millis(500);

fn rules() -> BaseNodeConsensusManager {
    let target = Difficulty::from_u64(TARGET).unwrap();
    let constants = ConsensusConstantsBuilder::new(NET)
        .clear_proof_of_work()
        .add_proof_of_work(PowAlgorithm::RandomXM, PowAlgorithmConstants {
            min_difficulty: target,
            max_difficulty: target,
            target_time: 120,
        })
        .build();
    BaseNodeConsensusManager::builder(NET).add_consensus_constants(constants).build().expect("localnet rules")
}

/// The template's block, merge mined under `seed` with Monero's `nonce`. Every seed is one the node has never seen.
fn mined(rules: &BaseNodeConsensusManager, template: &DrivenTemplate, seed: u64, nonce: u32) -> AgcBlock {
    let mut block = AgcBlock::from_bytes(&template.block_bytes).unwrap();
    let mm_hash = block.header.merge_mining_hash_for_network(NET);
    block.header.pow = monero_pow_for(rules, block.header.height, mm_hash, &format!("{seed:064x}"), Some(nonce));
    block
}

/// The first nonce whose work clears the target (`honest`) or misses it (junk).
fn ground(rules: &BaseNodeConsensusManager, template: &DrivenTemplate, seed: u64, honest: bool) -> AgcBlock {
    let factory = RandomXFactory::new(1);
    (0..2_000)
        .map(|nonce| mined(rules, template, seed, nonce))
        .find(|block| {
            let view = AgcHeaderView::new(&block.header, NET);
            let work = monero_randomx_difficulty(&view, &factory, &template.chain_id.into(), rules).unwrap();
            (work.as_u64() >= TARGET) == honest
        })
        .expect("a nonce")
}

/// An inbound peer nobody chose, on an address range of its own.
fn stranger(n: u16) -> (Vec<u8>, SessionOrigin) {
    let [a, b] = n.to_be_bytes();
    let ip = std::net::IpAddr::from([100 + a, b, 0, 0]);
    let mut id = vec![0xaa; 32];
    id[..2].copy_from_slice(&n.to_be_bytes());
    (id, SessionOrigin { dialled: false, range: Some(tari_comms::connection_manager::PoolAddressGroup::Ip(ip)) })
}

async fn push(svc: &AgcSyncRpcService, sender: Vec<u8>, origin: SessionOrigin, block: &AgcBlock) -> (u32, String) {
    let request = AgcPushBlockRequest { block: block.to_bytes().unwrap() };
    let answer = svc.push_block_from(sender, origin, request).await.unwrap().into_message();
    (answer.outcome, answer.reason)
}

async fn push_compact(svc: &AgcSyncRpcService, sender: Vec<u8>, origin: SessionOrigin, block: &AgcBlock) -> (u32, String) {
    let announcement = AgcCompactBlock::from_block(block, NET, 0).unwrap().to_bytes().unwrap();
    let request = AgcPushCompactRequest { announcement, payments: Vec::new() };
    let answer = svc.push_compact_block_from(sender, origin, request).await.unwrap().into_message();
    (answer.outcome, answer.reason)
}

/// A node at its genesis whose strangers' budget is empty and is being asked again and again.
struct Attacked {
    svc: AgcSyncRpcService,
    host: Arc<ChainModelHost>,
    factory: RandomXFactory,
    honest: AgcBlock,
    stop: Arc<AtomicBool>,
    flood: tokio::task::JoinHandle<()>,
    flooded: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
}

async fn attacked(chosen: Vec<Vec<u8>>) -> Attacked {
    let rules = rules();
    let dir = tempfile::tempdir().unwrap();
    let factory = RandomXFactory::new(5);
    let host = Arc::new(ChainModelHost::start(NET, rules.clone(), dir.path(), LMDBConfig::default(), factory.clone()).unwrap());
    host.apply_genesis().unwrap();
    let template = host.build_template(vec![0; 32 + TAG_FIELD_LEN], 1_000).unwrap();
    let svc = AgcSyncRpcService::new(Some(host.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_chosen_peers(chosen);

    // Strangers drain their budget: two real builds for blocks whose work falls short.
    let built_before = factory.builds().unwrap();
    for n in 0..2 {
        let (id, origin) = stranger(n);
        let (outcome, reason) = push(&svc, id, origin, &ground(&rules, &template, 100 + u64::from(n), false)).await;
        assert_eq!(outcome, PUSH_REFUSED, "junk was built and missed its target: {reason}");
    }
    assert_eq!(factory.builds().unwrap() - built_before, 2);
    let (id, origin) = stranger(2);
    let (outcome, reason) = push(&svc, id, origin, &mined(&rules, &template, 102, 0)).await;
    assert_eq!(outcome, PUSH_NEEDS_SYNC, "{reason}");
    assert!(reason.contains("new-seed budget"), "the strangers' budget is empty: {reason}");

    // And they do not stop: a new identity, range and key every time, so whatever comes back to the budget is asked for at once.
    let stop = Arc::new(AtomicBool::new(false));
    let flooded = Arc::new(AtomicUsize::new(0));
    let flood = {
        let (svc, rules, template, stop, flooded) = (svc.clone(), rules.clone(), template.clone(), stop.clone(), flooded.clone());
        tokio::spawn(async move {
            let mut n = 3u16;
            while !stop.load(Ordering::SeqCst) {
                let (id, origin) = stranger(n);
                push(&svc, id, origin, &mined(&rules, &template, 100 + u64::from(n), 0)).await;
                flooded.fetch_add(1, Ordering::SeqCst);
                n += 1;
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
    };
    let honest = ground(&rules, &template, 1, true);
    Attacked { svc, host, factory, honest, stop, flood, flooded, _dir: dir }
}

impl Attacked {
    fn height(&self) -> u64 {
        self.host.tip().unwrap().unwrap().height
    }

    async fn end(self) {
        self.stop.store(true, Ordering::SeqCst);
        self.flood.await.unwrap();
    }
}

/// An inbound peer the operator named lands its honest block inside [`BOUND`]. The control first: the same block from an inbound peer nobody named,
/// retried for the whole bound, never gets in, so the attack was real and the chosen share is what let the block through.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn story_27_8_a_named_peers_block_lands_while_strangers_keep_the_key_budget_empty() {
    let named = vec![7u8; 32];
    let node = attacked(vec![named.clone()]).await;
    let builds = node.factory.builds().unwrap();

    // The control.
    let (id, origin) = stranger(9_000);
    let started = Instant::now();
    let mut refused_for_the_budget = 0u32;
    while started.elapsed() < BOUND {
        let (outcome, reason) = push(&node.svc, id.clone(), origin, &node.honest).await;
        assert_eq!(outcome, PUSH_NEEDS_SYNC, "a peer nobody chose: {reason}");
        refused_for_the_budget += u32::from(reason.contains("new-seed budget"));
        tokio::time::sleep(RETRY_EVERY).await;
    }
    assert!(refused_for_the_budget > 0, "refused for the budget, not only for want of a slot");
    assert_eq!(node.height(), 0);
    assert_eq!(node.factory.builds().unwrap(), builds, "nothing was built for a stranger");

    // The chosen peer, inbound, on the same node and under the same attack.
    let (_, inbound) = stranger(9_001);
    let started = Instant::now();
    loop {
        let (outcome, reason) = push(&node.svc, named.clone(), inbound, &node.honest).await;
        if outcome == PUSH_ADDED {
            break;
        }
        assert!(started.elapsed() < BOUND, "not in after {BOUND:?}: outcome {outcome}, {reason}");
        tokio::time::sleep(RETRY_EVERY).await;
    }
    let took = started.elapsed();
    assert!(took < BOUND, "landed, but after {took:?}");
    println!("story 27.8: the named peer's block landed after {took:?}; {} stranger pushes so far", node.flooded.load(Ordering::SeqCst));
    assert_eq!(node.height(), 1);
    node.end().await;
}

/// The other chosen peer: one this node dialled, whose block arrives before the sync poll has reached it, by the compact push.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn story_27_8_a_dialled_peers_compact_block_lands_before_any_poll_has_reached_it() {
    let node = attacked(Vec::new()).await;
    let (id, mut origin) = stranger(9_002);
    origin.dialled = true;
    let started = Instant::now();
    loop {
        let (outcome, reason) = push_compact(&node.svc, id.clone(), origin, &node.honest).await;
        if outcome == PUSH_ADDED {
            break;
        }
        assert!(started.elapsed() < BOUND, "not in after {BOUND:?}: outcome {outcome}, {reason}");
        tokio::time::sleep(RETRY_EVERY).await;
    }
    let took = started.elapsed();
    assert!(took < BOUND, "landed, but after {took:?}");
    println!("story 27.8: the dialled peer's block landed after {took:?}");
    assert_eq!(node.height(), 1);
    node.end().await;
}
