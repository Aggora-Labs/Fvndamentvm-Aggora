// Copyright 2026. The AggoraCoin Project
//
// Story 17.15 (D-828; EA-2, DR-9), AIP-0002: **no key is too old, and the future-time limit fits a 60 s block.**
//
// The walk uses **TestNet's** constants. Until AIP-0002 they refused a key more than 8,256 blocks old; now no network has a limit. The ONE thing the walk
// changes is the RandomXM difficulty (min = max = `Difficulty::min()`; TestNet's floor of 60,000 hashes a header would need hours of RandomX), which the
// seed-age check never reads.
//
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 seed_age_walk_one_full_seed_lifetime ftl_plus_target_within_solve_time_cap
use tari_node_components::blocks::BlockHeaderValidationError;
use tari_transaction_components::consensus::{consensus_constants::AGC_TARGET_BLOCK_TIME, ConsensusConstants};

use super::*;
use crate::{
    proof_of_work::lwma_diff::LWMA_MAX_BLOCK_TIME_RATIO,
    validation::{
        header::{check_seed_age, check_timestamp_ftl},
        ValidationError,
    },
};

const TESTNET: Network = Network::TestNet;

/// One full life of a Monero seed on AGC, in AGC blocks at the target, with Monero's 64-block lag: (2,048 + 64) x 120 s / 60 s.
const ONE_SEED_LIFETIME: u64 = 4_224;
/// The oldest age TestNet and MainNet accepted before AIP-0002.
const FORMER_LIMIT: u64 = 8_256;
/// How far past it the walk goes.
const LAST_AGE: u64 = FORMER_LIMIT + 64;

/// TestNet's own constants, with the difficulty alone brought down to one hash.
fn testnet_walk_rules() -> BaseNodeConsensusManager {
    let constants = ConsensusConstantsBuilder::new(TESTNET)
        .clear_proof_of_work()
        .add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::min(),
            max_difficulty: Difficulty::min(),
            target_time: AGC_TARGET_BLOCK_TIME,
        })
        .build();
    BaseNodeConsensusManager::builder(TESTNET).add_consensus_constants(constants).build().expect("testnet walk rules")
}

fn testnet_mine(rules: &BaseNodeConsensusManager, header: &mut AgcBlockHeader, seed: &str) {
    header.pow = monero_pow_for(rules, header.height, header.merge_mining_hash_for_network(TESTNET), seed, None);
}

/// F1, S1-S5, S8. A seed first seen at height S = 1 (block 1 is APPLIED, so the state's own seed index holds it) is named by an honest merge-mined
/// header at **every** age from 0 to 64 blocks past the limit that AIP-0002 took away, and every one is accepted. Each header goes through the state's one implementation of the header checks
/// (`authenticate_header_on`: the median rule, the future limit, the seed index, `check_seed_age`, the LWMA target and a real RandomX verification),
/// and the shared `check_seed_age` is asked the same question directly: the two must agree. The same header is then asked of the check at the former
/// limit, which must still refuse it by name from `FORMER_LIMIT + 1` on: the check works, the constant is what switches it off.
#[test]
fn seed_age_walk_one_full_seed_lifetime() {
    let rules = testnet_walk_rules();
    let constants = rules.consensus_constants(1).clone();
    // The value is TestNet's own (the builder changed the difficulty only), and it is the same on every network.
    for (net, own) in [("mainnet", ConsensusConstants::mainnet()), ("testnet", ConsensusConstants::testnet()), ("localnet", ConsensusConstants::localnet())] {
        assert!(own.iter().all(|c| c.max_randomx_seed_height() == u64::MAX), "{net}");
    }
    assert_eq!(constants.max_randomx_seed_height(), u64::MAX);
    let former = ConsensusConstantsBuilder::new(TESTNET).with_max_randomx_seed_height(FORMER_LIMIT).build();

    let mut s: AgcChainState<ModelCheck> =
        AgcChainState::open_with(TESTNET, rules.clone(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    let seed = seed_for_height(1);
    let seed_bytes = hex::decode(&seed).unwrap();

    // Age 0: the block that first uses the seed.
    let cb = CoinbaseOutput::new(small(10), tag(10)).expect("canonical pk");
    let body = AgcBlockBody { coinbase: Some(cb), ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(&s, preview.note_root, preview.body_root);
    header.timestamp = EpochTime::from(s.record(0).unwrap().unwrap().timestamp + AGC_TARGET_BLOCK_TIME);
    testnet_mine(&rules, &mut header, &seed);
    let first = AgcBlock { header, body };
    s.apply_block(&first).expect("S1: an honest header at age 0");
    assert_eq!(s.seed_first_seen_height(&seed_bytes).unwrap(), Some(1), "the state's seed index holds the seed at S = 1");

    // Ages 1..=LAST_AGE, as headers on top of block 1. No body is applied: the seed-age check is a header rule, and `authenticate_header_on` with a
    // branch is exactly what a reorg's pre-check runs.
    // ⚠️ The future-time check reads the real clock, and the last stamp is about 8,500 s after the TestNet genesis stamp. So this walk needs a
    // genesis stamp at least about 2.3 hours old: a fresh or future-dated TestNet re-stamp fails it with `InvalidTimestampFutureTimeLimit`,
    // which says nothing about the seed-age check (`story_17_25.rs` `plant_genesis_stamp` is the way to pin the stamp if that happens).
    let mut branch = BranchSoFar::default();
    let mut parent = first.header.clone();
    let mut accepted = 0u64;
    for age in 1..=LAST_AGE {
        let mut h = parent.clone();
        h.height = 1 + age;
        h.prev_hash = parent.hash_for_network(TESTNET);
        // One second apart, not one target: the walk's difficulty is fixed and the seed-age check counts blocks, never time. At 60 s apart
        // the walk would span 5.7 days of stamps, and a TestNet genesis stamped more recently than that would fail the future-time check.
        h.timestamp = EpochTime::from(parent.timestamp.as_u64() + 1);
        testnet_mine(&rules, &mut h, &seed);
        let shared = check_seed_age(&AgcHeaderView::new(&h, TESTNET), 1, &constants);
        let state = s.authenticate_header_on(&h, parent.height, h.prev_hash, 1, &branch);
        let facts = state.unwrap_or_else(|e| panic!("the state refused a header at seed age {age}: {e:?}"));
        assert!(shared.is_ok(), "age {age}: the state accepts and check_seed_age refuses: {shared:?}");
        assert!(!facts.seed_is_new, "age {age}: the state's index holds the seed");
        let at_former = check_seed_age(&AgcHeaderView::new(&h, TESTNET), 1, &former);
        if age <= FORMER_LIMIT {
            assert!(at_former.is_ok(), "age {age}: {at_former:?}");
        } else {
            assert!(
                matches!(at_former, Err(ValidationError::BlockHeaderError(BlockHeaderValidationError::OldSeedHash))),
                "age {age}: the check does not refuse past a finite limit: {at_former:?}"
            );
        }
        branch.extend_with(&facts, h.height);
        accepted += 1;
        parent = h;
    }
    assert_eq!(accepted, LAST_AGE);
    assert!(accepted > FORMER_LIMIT && accepted >= ONE_SEED_LIFETIME, "the walk covers one full seed lifetime and passes the former limit");

    // The oldest age there can be: a block at the last height, on a key first seen at height 1.
    let mut last = parent.clone();
    last.height = u64::MAX;
    check_seed_age(&AgcHeaderView::new(&last, TESTNET), 1, &constants).expect("no age is too old");

    // S5: a key this chain has never seen has age 0 and passes, as before.
    let fresh = seed_for_height(2);
    let mut h = parent.clone();
    h.height = parent.height + 1;
    h.prev_hash = parent.hash_for_network(TESTNET);
    h.timestamp = EpochTime::from(parent.timestamp.as_u64() + AGC_TARGET_BLOCK_TIME);
    testnet_mine(&rules, &mut h, &fresh);
    let facts = s.authenticate_header_on(&h, parent.height, h.prev_hash, 1, &branch).expect("S5: a fresh key");
    assert!(facts.seed_is_new);
}

/// The future-time limit in seconds, as the constants hold it (the field is private; serde names it).
fn future_time_limit(c: &ConsensusConstants) -> u64 {
    serde_json::to_value(c).expect("constants serialise")["future_time_limit"].as_u64().expect("future_time_limit")
}

/// F1-F3, S6 (DR-9). A header stamped at the future limit must still be inside the LWMA's solve-time cap, or the time the cap clips is never
/// recovered and the chain runs slow. So `future_time_limit + target <= LWMA_MAX_BLOCK_TIME_RATIO x target` on every public network.
#[test]
fn ftl_plus_target_within_solve_time_cap() {
    let cap = LWMA_MAX_BLOCK_TIME_RATIO * AGC_TARGET_BLOCK_TIME;
    for (net, entries) in [(Network::TestNet, ConsensusConstants::testnet()), (Network::MainNet, ConsensusConstants::mainnet())] {
        for c in &entries {
            let ftl = future_time_limit(c);
            assert!(
                ftl + AGC_TARGET_BLOCK_TIME <= cap,
                "{net:?}: future_time_limit {ftl} + target {AGC_TARGET_BLOCK_TIME} exceeds the solve-time cap {cap}"
            );
            assert_eq!(ftl, 240, "{net:?}: F1");
        }
        // F3: the header check accepts a stamp exactly at the limit. One `now` is handed to both the stamp and the check (Story 19.7).
        let now = EpochTime::now();
        let rules = BaseNodeConsensusManager::builder(net).build().expect("rules");
        let mut header = AgcBlockHeader {
            version: 0,
            height: 1,
            prev_hash: FixedHash::zero(),
            timestamp: rules.consensus_constants(1).ftl_at(now),
            note_root: small(1),
            body_root: FixedHash::zero(),
            pow: ProofOfWork::new(PowAlgorithm::RandomXM),
            nonce: 0,
        };
        check_timestamp_ftl(&AgcHeaderView::new(&header, net), &rules, now).expect("F3: a header stamped at the limit is accepted");
        header.timestamp = EpochTime::from(rules.consensus_constants(1).ftl_at(now).as_u64() + 60);
        check_timestamp_ftl(&AgcHeaderView::new(&header, net), &rules, now).expect_err("past the limit is refused");
    }
    // S6: LocalNet keeps its own limit; it is not a public network and this story does not move it.
    assert_eq!(future_time_limit(&ConsensusConstants::localnet()[0]), 540);
}
