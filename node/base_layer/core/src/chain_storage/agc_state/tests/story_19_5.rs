// Copyright 2026. The AggoraCoin Project
//
// Story 19.5 (D-834; the report's F5, and DW-1134 and DW-1249): **a fresh node's first sync cannot be starved of a RandomX build, and the pin
// window rebuilt after a restart or a rewind is the live one.** Node policy only: what a header or block must be is unchanged.
use std::{collections::VecDeque, sync::Arc};

use tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME;

use super::{
    pow_gate::{SeedEvent, PIN_WINDOW, SEED_BUCKET_BURST},
    *,
};
use crate::{
    base_node::sync::agc_sync::{AgcSyncError, AgcSyncPeer, AgcSynchronizer},
    chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
    proto,
};

fn state_over(factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), factory).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn seed_hex(n: u64) -> String {
    format!("{n:064x}")
}

fn key(seed: &str) -> Vec<u8> {
    hex::decode(seed).unwrap()
}

/// A block on `s`'s tip merge mined under `seed`. Not applied.
fn seeded_block(s: &mut AgcChainState<ModelCheck>, coinbase_seed: u64, seed: &str) -> AgcBlock {
    let mut b = build(s, Build::new(Vec::new(), coinbase_seed));
    b.header.pow = monero_pow_for(&rules(), b.header.height, b.header.merge_mining_hash_for_network(NET), seed, None);
    b
}

// ---- F5: the dialled allowance --------------------------------------------------------------------------------------------

const TARGET: u64 = 32;

fn rules_at_difficulty(d: u64) -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(d).unwrap(),
            max_difficulty: Difficulty::from_u64(d).unwrap(),
            target_time: 120,
        })
    })
}

/// A height-1 header under `seed` whose RandomX hash clears [`TARGET`] (`honest`) or misses it (junk).
fn ground_header(rules: &BaseNodeConsensusManager, seed: &str, honest: bool) -> Vec<u8> {
    let mut twin = state_over(randomx());
    let mut block = build(&mut twin, Build::new(Vec::new(), 10));
    let mm_hash = block.header.merge_mining_hash_for_network(NET);
    let aux = twin.aux_chain_id();
    let factory = RandomXFactory::new(1);
    for nonce in 0..2_000u32 {
        block.header.pow = monero_pow_for(rules, block.header.height, mm_hash, seed, Some(nonce));
        let achieved = monero_randomx_difficulty(&AgcHeaderView::new(&block.header, NET), &factory, &aux, rules).unwrap();
        if (achieved.as_u64() >= TARGET) == honest {
            return borsh::to_vec(&block.header).unwrap();
        }
    }
    panic!("no nonce found");
}

/// ⭐ AC 1 (F5): the strangers' bucket is drained by junk headers on unseen keys (real builds that end below the target); at genesis, a
/// valid header from a peer this node DIALLED is still admitted, and the same header from an inbound peer is not.
#[test]
fn story_19_5_a_dialled_peers_first_header_is_admitted_with_the_strangers_bucket_drained_by_junk() {
    let rules = rules_at_difficulty(TARGET);
    let junk: Vec<Vec<u8>> = (0..=u64::from(SEED_BUCKET_BURST)).map(|i| ground_header(&rules, &seed_hex(100 + i), false)).collect();
    let honest = ground_header(&rules, &seed_hex(1), true);

    let factory = RandomXFactory::new(5);
    let dir = tempfile::tempdir().unwrap();
    let host = ChainModelHost::start(NET, rules, dir.path(), LMDBConfig::default(), factory.clone()).unwrap();
    host.apply_genesis().unwrap();
    let dialled = vec![5u8; 32];
    host.mark_outbound_peer(dialled.clone()).unwrap();

    let base = factory.builds().unwrap();
    for (i, header) in junk.iter().take(SEED_BUCKET_BURST as usize).enumerate() {
        let e = host.check_headers_bytes_from(0, vec![header.clone()], Some(vec![40 + i as u8; 32])).expect_err("junk");
        assert!(!AgcStateError::is_seed_not_admitted_in(&e), "junk {i} was built and failed its target: {e:?}");
    }
    assert_eq!(factory.builds().unwrap() - base, u64::from(SEED_BUCKET_BURST));
    let e = host.check_headers_bytes_from(0, vec![junk[SEED_BUCKET_BURST as usize].clone()], Some(vec![60; 32])).expect_err("no token left");
    assert!(AgcStateError::is_seed_not_admitted_in(&e), "the bucket is drained: {e:?}");

    // The honest header from an inbound identity: refused, it draws on the drained bucket.
    let e = host.check_headers_bytes_from(0, vec![honest.clone()], Some(vec![61; 32])).expect_err("an inbound peer");
    assert!(AgcStateError::is_seed_not_admitted_in(&e), "{e:?}");
    assert_eq!(factory.builds().unwrap() - base, u64::from(SEED_BUCKET_BURST), "nothing built for it");

    host.check_headers_bytes_from(0, vec![honest], Some(dialled)).expect("the dialled peer's first header is admitted at genesis");
    assert_eq!(factory.builds().unwrap() - base, u64::from(SEED_BUCKET_BURST) + 1);
}

/// A peer that serves a real chain and names itself.
struct NamedPeer {
    inner: super::story_2_6j::ServicePeer,
    id: Vec<u8>,
}

#[async_trait::async_trait]
impl AgcSyncPeer for NamedPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        self.inner.tip().await
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.inner.find_split(points).await
    }

    async fn headers(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.inner.headers(start, count).await
    }

    async fn blocks(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.inner.blocks(start, count).await
    }

    fn origin(&self) -> Option<Vec<u8>> {
        Some(self.id.clone())
    }
}

/// The honest control: a fresh node with one dialled peer starts and syncs, through the real synchronizer, though strangers have emptied
/// their bucket first.
#[tokio::test]
async fn story_19_5_a_fresh_node_with_one_dialled_peer_syncs_with_the_strangers_bucket_empty() {
    let (a_dir, b_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = Arc::new(ChainModelHost::start(NET, rules(), a_dir.path(), LMDBConfig::default(), RandomXFactory::default()).unwrap());
    a.apply_genesis().unwrap();
    // Two keys: the first block's, then the key every later block uses.
    let mut twin = state_over(RandomXFactory::new(4));
    for (i, seed) in [1u64, 2, 2].into_iter().enumerate() {
        let block = seeded_block(&mut twin, 100 + i as u64, &seed_hex(seed));
        twin.apply_block(&block).unwrap();
        a.apply_block_bytes(block.to_bytes().unwrap()).unwrap();
    }

    let factory = RandomXFactory::new(5);
    let b = Arc::new(ChainModelHost::start(NET, rules(), b_dir.path(), LMDBConfig::default(), factory.clone()).unwrap());
    b.apply_genesis().unwrap();
    // Strangers' headers on keys of their own spend the whole bucket.
    for i in 0..u64::from(SEED_BUCKET_BURST) {
        let mut other = state_over(randomx());
        let header = borsh::to_vec(&seeded_block(&mut other, 500 + i, &seed_hex(200 + i)).header).unwrap();
        b.check_headers_bytes_from(0, vec![header], Some(vec![70 + i as u8; 32])).expect("a token");
    }
    // The premise: the bucket really is empty, so one more stranger is refused.
    let mut other = state_over(randomx());
    let header = borsh::to_vec(&seeded_block(&mut other, 600, &seed_hex(299)).header).unwrap();
    let e = b.check_headers_bytes_from(0, vec![header], Some(vec![90; 32])).expect_err("no token left");
    assert!(AgcStateError::is_seed_not_admitted_in(&e), "{e:?}");
    let dialled = vec![9u8; 32];
    b.mark_outbound_peer(dialled.clone()).unwrap();
    let peer = NamedPeer { inner: super::story_2_6j::ServicePeer::new(&a), id: dialled };
    AgcSynchronizer::new(b.clone()).sync_with(&peer).await.expect("the fresh node syncs from its dialled peer");
    assert_eq!(b.tip().unwrap().unwrap().height, 3);
}

/// At the state: the build for the dialled peer is paid from its allowance, not from a credit or the strangers' bucket.
#[test]
fn story_19_5_the_state_charges_a_dialled_peers_build_to_its_allowance() {
    let mut twin = state_over(RandomXFactory::new(2));
    let header = borsh::to_vec(&seeded_block(&mut twin, 100, &seed_hex(1)).header).unwrap();
    let s = state_over(RandomXFactory::new(3));
    let peer = vec![8u8; 32];
    s.mark_outbound_peer(&peer);
    s.set_origin(Some(peer));
    s.check_headers_bytes(0, &[header]).expect("admitted");
    assert_eq!(s.seeds.events().first(), Some(&SeedEvent::SpentDialled));
}

// ---- DW-1134, DW-1249: the rebuilt pin window ------------------------------------------------------------------------------

fn lmdb_state(dir: &std::path::Path, factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        factory,
    )
    .unwrap()
}

/// ⭐ DW-1134: a fresh key X in one block, then the honest key A again (a key already seen). A chain longer than the window, X at tip-60.
/// The window rebuilt by a rewind, and by a restart from disk, is the live one, block for block, and A keeps the pin. (Rebuilt from first
/// uses alone, X was carried over every block after it and took 61 votes of 100.)
#[test]
fn story_19_5_the_rebuilt_pin_window_equals_the_live_one_after_a_rewind_and_a_restart() {
    let (a, x) = (seed_hex(1), seed_hex(2));
    let tip = PIN_WINDOW as u64 + 10;
    let x_height = tip - 60;
    let dir = tempfile::tempdir().unwrap();
    let factory = RandomXFactory::new(3);
    let mut s = lmdb_state(dir.path(), factory.clone());
    s.apply_genesis().unwrap();
    let mut live_one_below_tip = VecDeque::new();
    for height in 1..=tip {
        let seed = if height == x_height { &x } else { &a };
        let block = seeded_block(&mut s, 100 + height, seed);
        s.apply_block(&block).unwrap();
        if height == tip - 1 {
            live_one_below_tip = s.recent_seeds.clone();
        }
    }
    assert_eq!(s.recent_seeds.len(), PIN_WINDOW);
    assert_eq!(s.recent_seeds.iter().filter(|k| **k == key(&x)).count(), 1);
    assert!(factory.is_pinned(&key(&a)).unwrap());

    s.rewind_to(tip - 1).unwrap();
    assert_eq!(s.recent_seeds, live_one_below_tip, "after a rewind");
    assert!(factory.is_pinned(&key(&a)).unwrap(), "the honest key keeps the pin after a rewind");

    drop(s);
    let factory = RandomXFactory::new(3);
    let s = lmdb_state(dir.path(), factory.clone());
    assert_eq!(s.recent_seeds, live_one_below_tip, "after a restart");
    assert!(factory.is_pinned(&key(&a)).unwrap(), "the honest key keeps the pin after a restart");
}

/// ⭐ DW-1249, at TestNet's own seed-age limit: one honest key from block 1 to the last height that may name it (age 8,256), with one
/// fresh key 50 blocks below the tip. The honest key keeps the pin through a rewind and through the rebuild a restart runs. The headers
/// are told to be already measured (as in `story_19_4`), so no RandomX is spent; everything else is the live path.
#[test]
fn story_19_5_the_pin_reaches_a_key_as_old_as_testnets_seed_age_limit() {
    const TESTNET: Network = Network::TestNet;
    let constants = ConsensusConstantsBuilder::new(TESTNET)
        .clear_proof_of_work()
        .add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::min(),
            max_difficulty: Difficulty::min(),
            target_time: AGC_TARGET_BLOCK_TIME,
        })
        .build();
    let rules = BaseNodeConsensusManager::builder(TESTNET).add_consensus_constants(constants).build().expect("testnet rules");
    let limit = rules.consensus_constants(1).max_randomx_seed_height();
    assert_eq!(limit, ConsensusConstants::testnet()[0].max_randomx_seed_height(), "the constant in force");
    let tip = limit + 1;
    let (honest, fresh) = (seed_hex(1), seed_hex(2));

    let factory = RandomXFactory::new(3);
    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(TESTNET, rules.clone(), Box::new(MemAtomicStore::new()), ModelCheck::default(), factory.clone()).expect("open");
    s.apply_genesis().expect("genesis");
    let mut timestamp = s.record(0).unwrap().unwrap().timestamp;
    for height in 1..=tip {
        let cb = CoinbaseOutput::new(small(1_000 + height), tag(1_000 + height)).expect("canonical pk");
        let body = AgcBlockBody { coinbase: Some(cb), ..Default::default() };
        let preview = s.preview_body(&body, 1_000).expect("preview");
        let mut header = header_for(&s, preview.note_root, preview.body_root);
        timestamp += 1;
        header.timestamp = EpochTime::from(timestamp);
        let seed = if height == tip - 50 { &fresh } else { &honest };
        header.pow = monero_pow_for(&rules, header.height, header.merge_mining_hash_for_network(TESTNET), seed, None);
        s.verified.lock().unwrap().insert(header.hash_for_network(TESTNET), 1);
        s.apply_block(&AgcBlock { header, body }).expect("a valid block, the oldest key still inside its age");
    }
    assert!(factory.is_pinned(&key(&honest)).unwrap());

    s.rewind_to(tip - 1).unwrap();
    assert!(factory.is_pinned(&key(&honest)).unwrap(), "after a rewind");
    let window = s.recent_seeds.clone();
    assert_eq!(window.iter().filter(|k| **k == key(&honest)).count(), PIN_WINDOW - 1);

    // What `open` runs on a restart, with the live window and the pin gone first.
    s.recent_seeds.clear();
    factory.unpin().unwrap();
    s.repin_tip_seed();
    assert!(factory.is_pinned(&key(&honest)).unwrap(), "after the restart's rebuild");
    assert_eq!(s.recent_seeds, window);
    assert_eq!(factory.builds().unwrap(), 0, "no RandomX was spent");
}

/// A rewind that stops part-way (a store fault in its third batch) still leaves the window of the tip it reached, on the live object.
#[test]
fn story_19_5_a_rewind_that_stops_part_way_leaves_the_window_of_the_tip_it_reached() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = lmdb_state(dir.path(), RandomXFactory::new(3));
    s.apply_genesis().unwrap();
    let mut live_at_three = VecDeque::new();
    for height in 1..=5u64 {
        let block = seeded_block(&mut s, 100 + height, &seed_hex(height));
        s.apply_block(&block).unwrap();
        if height == 3 {
            live_at_three = s.recent_seeds.clone();
        }
    }
    s.inject_fault_in_batch(2, Some(5));
    assert!(s.rewind_to(0).is_err());
    assert_eq!(s.tip_height().unwrap(), Some(3), "two blocks undone, the third failed");
    assert_eq!(s.recent_seeds, live_at_three);
}
