// Copyright 2026. The AggoraCoin Project
//
// Story 19.4 (D-834, F6): **how many 256 MiB RandomX caches a chain's keys make a syncing node build, and what they cost.** A measurement: it changes no
// rule. Its figures are `testnet/results/story-19-4/RESULTS.md`, an input of Story 19.2's brief.
//
// What runs is the node's own: a fresh `ChainModelHost` on TestNet, synced by the real `AgcSynchronizer` (header gate, then bodies), with the factory a
// node starts with (`RandomXFactory::for_node`, 5 slots: `agc_node`'s default `max_randomx_vms`), real header authentication, real RandomX and the real
// seed budget, charged to the serving peer. As in `story_17_15.rs`, the ONE rule changed is the RandomXM difficulty (min = max = `Difficulty::min()`);
// TestNet's seed-age limit is its own. The peer serves from memory, so no time here is a network's.
//
// The chain served is a fixture: its builder is told each header is already measured (a planted entry in ITS verified set), so building it costs no
// RandomX. The syncing node is told nothing and measures every header itself.
//
//   cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 --nocapture story_19_4_
use std::{
    sync::Arc,
    time::{Duration, Instant},
};

use async_trait::async_trait;
use tari_transaction_components::consensus::{consensus_constants::AGC_TARGET_BLOCK_TIME, ConsensusConstants};

use super::{pow_gate::SeedEvent, *};
use crate::{
    base_node::sync::agc_sync::{AgcSyncError, AgcSyncPeer, AgcSynchronizer},
    chain_storage::{
        agc_selector::{agc_state_dir_in, ChainModel, ChainModelHost},
        chain_model_driver::ChainModelDriver,
    },
    proto,
};

const TESTNET: Network = Network::TestNet;
/// `agc_node`'s default `base_node.max_randomx_vms` (`applications/agc_node/src/config.rs`).
const NODE_VM_SLOTS: usize = 5;
const PEER: [u8; 32] = [19; 32];

/// Chain 1: this many blocks, each on a key of its own.
const DISTINCT_BLOCKS: u64 = 256;

// Chain 2: Monero's rotation. ⚠️ The node has constants for Monero's key epoch, key lag and block target (`MONERO_SEED_EPOCH_BLOCKS`,
// `MONERO_SEED_LAG_BLOCKS`, `MONERO_TARGET_BLOCK_TIME` in `consensus_constants.rs`), but they are private to another crate, so they are written
// again here. The test checks ONE combination of them, `2 x (epoch x Monero target / AGC target) + lag`, against the seed-age limit the node derives
// from its own: a change in the node that keeps that sum would pass, so no copy is pinned one by one. `AGC_TARGET_BLOCK_TIME` is read from the node.
const MONERO_TARGET_SECS: u64 = 120;
/// Monero blocks one RandomX key lasts (`SEEDHASH_EPOCH_BLOCKS`).
const MONERO_KEY_EPOCH: u64 = 2_048;
/// Monero blocks between the block that gives a key and the first block mined with it (`SEEDHASH_EPOCH_LAG`).
const MONERO_KEY_LAG: u64 = 64;
/// AGC blocks one Monero key lasts, at both targets: 2,048 x 120 / 60 = 4,096.
const AGC_BLOCKS_PER_KEY: u64 = MONERO_KEY_EPOCH * MONERO_TARGET_SECS / AGC_TARGET_BLOCK_TIME;
/// AGC blocks either side of a switch in which both keys are mined, **alternating** (miners on different Monero tips, a Monero reorg across the
/// switch). ⚠️ A modelling choice, and a harsh one: the lag's length, 128 AGC blocks, with the key changing at EVERY block inside it.
const BOTH_LIVE: u64 = MONERO_KEY_LAG * MONERO_TARGET_SECS / AGC_TARGET_BLOCK_TIME;
/// The AGC heights the two switches fall at, one whole key lifetime apart.
const FIRST_SWITCH: u64 = 256;
const SECOND_SWITCH: u64 = FIRST_SWITCH + AGC_BLOCKS_PER_KEY;
const ROTATION_BLOCKS: u64 = SECOND_SWITCH + 256;

/// The key (0, 1 or 2) of the AGC block at `height` on the rotating chain.
fn rotation_key(height: u64) -> u64 {
    let mut key = 0;
    for switch in [FIRST_SWITCH, SECOND_SWITCH] {
        if height >= switch + BOTH_LIVE {
            key += 1;
        } else if height + BOTH_LIVE >= switch {
            return key + height % 2;
        }
    }
    key
}

fn rules_at_minimum_difficulty() -> BaseNodeConsensusManager {
    let constants = ConsensusConstantsBuilder::new(TESTNET)
        .clear_proof_of_work()
        .add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::min(),
            max_difficulty: Difficulty::min(),
            target_time: AGC_TARGET_BLOCK_TIME,
        })
        .build();
    BaseNodeConsensusManager::builder(TESTNET).add_consensus_constants(constants).build().expect("testnet rules at minimum difficulty")
}

/// The chain a peer serves: `blocks[i]` is the block at height `i + 1`.
struct ServedChain {
    hashes: Vec<FixedHash>,
    blocks: Vec<AgcBlock>,
}

/// `n` empty blocks on TestNet's genesis, the block at height `h` merge mined under `seed_of(h)`.
fn fixture(rules: &BaseNodeConsensusManager, n: u64, seed_of: impl Fn(u64) -> String) -> ServedChain {
    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(TESTNET, rules.clone(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    let mut hashes = vec![s.tip().unwrap().unwrap().hash];
    let mut blocks = Vec::with_capacity(n as usize);
    // One second apart: the difficulty is fixed, and every stamp stays in the past (the TestNet genesis stamp must be `n` seconds old: see
    // `story_17_15.rs` on the same constraint).
    let mut timestamp = s.record(0).unwrap().unwrap().timestamp;
    for height in 1..=n {
        let cb = CoinbaseOutput::new(small(1_000 + height), tag(1_000 + height)).expect("canonical pk");
        let body = AgcBlockBody { coinbase: Some(cb), ..Default::default() };
        let preview = s.preview_body(&body, 1_000).expect("preview");
        let mut header = header_for(&s, preview.note_root, preview.body_root);
        timestamp += 1;
        header.timestamp = EpochTime::from(timestamp);
        header.pow = monero_pow_for(rules, header.height, header.merge_mining_hash_for_network(TESTNET), &seed_of(height), None);
        s.verified.lock().unwrap().insert(header.hash_for_network(TESTNET), 1);
        let block = AgcBlock { header, body };
        s.apply_block(&block).expect("a valid fixture block");
        hashes.push(s.tip().unwrap().unwrap().hash);
        blocks.push(block);
    }
    assert_eq!(s.hooks.pow_verifications.get(), 0, "the fixture cost no RandomX hash");
    ServedChain { hashes, blocks }
}

struct MemoryPeer(ServedChain);

impl MemoryPeer {
    fn range(&self, start: u64, count: u64) -> &[AgcBlock] {
        let from = (start as usize - 1).min(self.0.blocks.len());
        let to = (from + count as usize).min(self.0.blocks.len());
        &self.0.blocks[from..to]
    }
}

#[async_trait]
impl AgcSyncPeer for MemoryPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((self.0.blocks.len() as u64, *self.0.hashes.last().unwrap())))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(points.into_iter().find(|(h, hash)| self.0.hashes.get(*h as usize) == Some(hash)).map(|(h, _)| h))
    }

    async fn headers(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(self.range(start, count).iter().map(|b| proto::core::AgcBlockHeader::from(&b.header)).collect())
    }

    async fn blocks(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        Ok(self.range(start, count).iter().map(|b| proto::core::AgcBlock::try_from(b).expect("a block converts")).collect())
    }

    fn origin(&self) -> Option<Vec<u8>> {
        Some(PEER.to_vec())
    }
}

/// What one sync of a fresh node did, read from the node's own factory and seed budget.
struct Measured {
    blocks: u64,
    distinct_keys: usize,
    builds: u64,
    build_times: Vec<Duration>,
    sync_time: Duration,
    events: Vec<SeedEvent>,
    credits_at_end: u8,
}

async fn sync_a_fresh_node(name: &str, rules: BaseNodeConsensusManager, chain: ServedChain, distinct_keys: usize) -> Measured {
    let blocks = chain.blocks.len() as u64;
    let tip_hash = *chain.hashes.last().unwrap();
    let (factory, flags_line) = RandomXFactory::for_node(NODE_VM_SLOTS, false);
    let dir = tempfile::tempdir().unwrap();
    // The node's own host, through its test entry: the served blocks are kept in memory and no checkpoint file is read (a running node writes each kept
    // block to a file, which no count here depends on). The test keeps a handle on the host's seed budget, to read it afterwards.
    let (budget_tx, budget_rx) = std::sync::mpsc::channel();
    let (host_rules, host_factory, data_dir) = (rules, factory.clone(), dir.path().to_path_buf());
    let host = Arc::new(
        ChainModelHost::start_with(agc_state_dir_in(dir.path()), move || {
            let model = ChainModel::select(TESTNET, host_rules, &data_dir, LMDBConfig::default(), host_factory)?;
            {
                let ChainModel::Agc(state) = &model;
                budget_tx.send(state.seeds.clone()).expect("the test is waiting");
            }
            Ok(model)
        })
        .expect("a TestNet host"),
    );
    let budget = budget_rx.recv().expect("the host's seed budget");
    host.apply_genesis().expect("genesis");
    assert_eq!(factory.builds().unwrap(), 0, "a node with its genesis alone has built nothing");

    let peer = MemoryPeer(chain);
    let started = Instant::now();
    let outcome = AgcSynchronizer::new(host.clone()).sync_with(&peer).await.expect("the sync runs to the end");
    let sync_time = started.elapsed();
    assert_eq!((outcome.blocks_applied, outcome.tip.height, outcome.tip.hash), (blocks, blocks, tip_hash), "the whole chain");

    let m = Measured {
        blocks,
        distinct_keys,
        builds: factory.builds().unwrap(),
        build_times: factory.build_times(),
        sync_time,
        events: budget.events(),
        credits_at_end: budget.credits(&PEER),
    };
    report(name, &flags_line, &m);
    m
}

fn count(events: &[SeedEvent], what: impl Fn(&SeedEvent) -> bool) -> usize {
    events.iter().filter(|e| what(e)).count()
}

fn report(name: &str, flags_line: &str, m: &Measured) {
    let mut sorted = m.build_times.clone();
    sorted.sort();
    let total: Duration = sorted.iter().sum();
    let ms = |d: Duration| d.as_secs_f64() * 1_000.0;
    println!("story-19-4 [{name}] {flags_line}");
    println!(
        "story-19-4 [{name}] blocks={} distinct_keys={} vm_slots={NODE_VM_SLOTS} builds={} sync_seconds={:.1} build_seconds={:.1} build_share={:.1}%",
        m.blocks,
        m.distinct_keys,
        m.builds,
        m.sync_time.as_secs_f64(),
        total.as_secs_f64(),
        100.0 * total.as_secs_f64() / m.sync_time.as_secs_f64(),
    );
    println!(
        "story-19-4 [{name}] build_ms min={:.0} median={:.0} mean={:.0} p95={:.0} max={:.0}",
        ms(sorted[0]),
        ms(sorted[sorted.len() / 2]),
        ms(total) / sorted.len() as f64,
        ms(sorted[(sorted.len() * 95).div_ceil(100) - 1]),
        ms(sorted[sorted.len() - 1]),
    );
    println!(
        "story-19-4 [{name}] budget: spent_stranger_token={} spent_credit={} refused={} burned={} earned={} (balance after earn: 1 in {}, 2 in {}) \
         credits_held_at_end={}",
        count(&m.events, |e| *e == SeedEvent::SpentStranger),
        count(&m.events, |e| *e == SeedEvent::SpentCredit),
        count(&m.events, |e| *e == SeedEvent::Refused),
        count(&m.events, |e| *e == SeedEvent::Burned),
        count(&m.events, |e| matches!(e, SeedEvent::Earned { .. })),
        count(&m.events, |e| *e == SeedEvent::Earned { balance: 1 }),
        count(&m.events, |e| *e == SeedEvent::Earned { balance: 2 }),
        m.credits_at_end,
    );
}

/// **Chain 1 (F6).** Every block on a key of its own: one build a block, and the budget never refuses one, because each verified header gives back
/// the credit its build took. The first build alone draws on the strangers' bucket.
#[tokio::test]
async fn story_19_4_a_chain_of_distinct_keys_is_measured() {
    let rules = rules_at_minimum_difficulty();
    let chain = fixture(&rules, DISTINCT_BLOCKS, seed_for_height);
    let m = sync_a_fresh_node("distinct-keys", rules, chain, DISTINCT_BLOCKS as usize).await;

    assert_eq!(m.builds, DISTINCT_BLOCKS);
    assert_eq!(m.build_times.len() as u64, m.builds);
    // The whole record, in order: pay, verify, earn; once per header.
    let mut expected = vec![SeedEvent::SpentStranger, SeedEvent::Earned { balance: 1 }];
    for _ in 1..DISTINCT_BLOCKS {
        expected.extend([SeedEvent::SpentCredit, SeedEvent::Earned { balance: 1 }]);
    }
    assert_eq!(m.events, expected);
    assert_eq!(m.credits_at_end, 1);
}

/// **Chain 2.** Monero's rotation: three keys over two switches, both keys of a switch alternating around it. One build a key.
#[tokio::test]
async fn story_19_4_a_chain_at_moneros_rotation_is_measured() {
    let rules = rules_at_minimum_difficulty();
    assert_eq!((AGC_BLOCKS_PER_KEY, BOTH_LIVE), (4_096, 128));
    // The node's limit is 2 x (Monero's epoch at both targets) + Monero's lag (D-829 A3).
    assert_eq!(ConsensusConstants::testnet()[0].max_randomx_seed_height(), 2 * AGC_BLOCKS_PER_KEY + MONERO_KEY_LAG);
    // The oldest age a key reaches on this chain stays inside TestNet's own seed-age limit.
    assert!(AGC_BLOCKS_PER_KEY + 2 * BOTH_LIVE <= ConsensusConstants::testnet()[0].max_randomx_seed_height());
    assert_eq!(rules.consensus_constants(1).max_randomx_seed_height(), ConsensusConstants::testnet()[0].max_randomx_seed_height());
    let changes = (2..=ROTATION_BLOCKS).filter(|h| rotation_key(*h) != rotation_key(h - 1)).count();
    println!("story-19-4 [monero-rotation] the key differs from the block before at {changes} heights");
    // Both keys of a switch really alternate: a clean switch at one height would change the key twice, not 510 times.
    assert_eq!(changes, 510);
    assert_eq!((rotation_key(1), rotation_key(ROTATION_BLOCKS)), (0, 2));

    let chain = fixture(&rules, ROTATION_BLOCKS, |h| seed_for_height(rotation_key(h)));
    let m = sync_a_fresh_node("monero-rotation", rules, chain, 3).await;

    assert_eq!(m.builds, 3, "one cache a key: both keys of a switch stay in the node's slots");
    assert_eq!(count(&m.events, |e| *e == SeedEvent::SpentStranger), 1);
    assert_eq!(count(&m.events, |e| *e == SeedEvent::SpentCredit), 2);
    assert_eq!(count(&m.events, |e| matches!(e, SeedEvent::Earned { .. })) as u64, ROTATION_BLOCKS);
    assert_eq!(count(&m.events, |e| matches!(e, SeedEvent::Refused | SeedEvent::Burned)), 0);
    assert_eq!(count(&m.events, |e| *e == SeedEvent::Earned { balance: 1 }), 1);
    assert_eq!(count(&m.events, |e| *e == SeedEvent::Earned { balance: 2 }) as u64, ROTATION_BLOCKS - 1);
    assert_eq!((m.build_times.len() as u64, m.credits_at_end), (m.builds, 2));
}
