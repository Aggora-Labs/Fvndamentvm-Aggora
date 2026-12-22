// Copyright 2026. The AggoraCoin Project
//
// Story 19.2c (D-905 question 4, D-912): **a Monero version number nobody has confirmed refuses no block.** Through `AgcChainState`, with real
// RandomX: a version-17 header is judged by its work alone while the entry names no number (MainNet's entry as shipped); a version-17 header
// without the work fails as bad work and its sender is banned; where an entry DOES name a number, a header refused for its version spends no
// seed token, builds no VM, lists no block and bans nobody. Names carry `story_19_2c_` so the story's `cargo test` filter finds them.
//
// The tests that verify a header of a Monero version above the known maximum note it in the process-wide warning set
// (`note_unknown_monero_version`), so they are `#[serial]` with the helpers test that counts that set.
use tari_node_components::blocks::BlockHeaderValidationError;
use tari_transaction_components::{consensus::PowVariant, tari_proof_of_work::PowError};

use super::*;
use crate::{
    agc_service::{
        header_gate::{block_header_gate, header_bytes_of, BlockGate},
        FaultClass,
    },
    chain_storage::chain_model_driver::DriverError,
    proof_of_work::monero_rx::MergeMineError,
    test_helpers::merge_mining::monero_pow_for_major_version,
};

/// The difficulty the work tests run at (Story 12.7's choice: a grind of about `D` RandomX hashes).
const D: u64 = 32;
/// The most nonces a grind may try (P(no success in 4,000 at D = 32) is below 1e-50).
const GRIND_LIMIT: u32 = 4_000;

/// MainNet's consensus entry AS SHIPPED (it names no Monero version for RandomX v2, and schedules RandomX v1), with its
/// proof-of-work row replaced the way Story 12.7's `rules_at` replaces it: the floor and ceiling at exactly `d` (`min == max`)
/// and that rig's `target_time` of 120 (MainNet ships 60, D-805; with `min == max` the difficulty is `d` whatever the target, and
/// the rule under test reads neither). The state runs on `NET`.
fn mainnet_entry_rules_at(d: u64) -> BaseNodeConsensusManager {
    let entry = ConsensusConstantsBuilder::new(Network::MainNet)
        .clear_proof_of_work()
        .add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(d).unwrap(),
            max_difficulty: Difficulty::from_u64(d).unwrap(),
            target_time: 120,
        })
        .build();
    assert_eq!(entry.randomx_v2_first_major_version(), None, "MainNet's entry names no number");
    assert_eq!(entry.pow_variant(), PowVariant::RandomXv1);
    BaseNodeConsensusManager::builder(NET).add_consensus_constants(entry).build().expect("rules")
}

/// `NET`'s own rules with an entry that names 17 as the first Monero version of RandomX v2 (and still schedules v1).
fn rules_naming_17() -> BaseNodeConsensusManager {
    rules_with(|b| b.with_randomx_v2_first_major_version(Some(17)))
}

fn state_on(rules: BaseNodeConsensusManager, factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules, Box::new(MemAtomicStore::new()), ModelCheck::default(), factory).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// `block` with its proof of work re-made for `seed`, the Monero header's `major_version` set to `major` before the nonce is ground.
fn with_version(rules: &BaseNodeConsensusManager, mut block: AgcBlock, seed: &str, major: u64, nonce: Option<u32>) -> AgcBlock {
    let hash = block.header.merge_mining_hash_for_network(NET);
    block.header.pow = monero_pow_for_major_version(rules, block.header.height, hash, seed, nonce, major);
    block
}

/// The difficulty `block`'s header achieves, measured by the function the live path calls.
fn achieved_by(s: &AgcChainState<ModelCheck>, rules: &BaseNodeConsensusManager, block: &AgcBlock) -> u64 {
    let view = AgcHeaderView::new(&block.header, NET);
    monero_randomx_difficulty(&view, &randomx(), &s.aux_chain_id(), rules).expect("a well formed proof of work").as_u64()
}

/// Grinds Monero's nonce on `base` at Monero major version `major`: the first block that reaches `D` and the first that misses it.
fn grind(s: &AgcChainState<ModelCheck>, rules: &BaseNodeConsensusManager, base: &AgcBlock, major: u64) -> (AgcBlock, AgcBlock) {
    let (mut good, mut bad) = (None, None);
    for nonce in 0..GRIND_LIMIT {
        let candidate = with_version(rules, base.clone(), &seed_for_height(1), major, Some(nonce));
        let achieved = achieved_by(s, rules, &candidate);
        if achieved >= D && good.is_none() {
            good = Some(candidate);
        } else if achieved < D && bad.is_none() {
            bad = Some(candidate);
        }
        if good.is_some() && bad.is_some() {
            break;
        }
    }
    (good.expect("a nonce reaching the target"), bad.expect("a nonce missing the target"))
}

fn peer(n: u8) -> Option<Vec<u8>> {
    Some(vec![n; 32])
}

fn is_version_refusal(e: &AgcStateError) -> bool {
    matches!(
        e,
        AgcStateError::Header(ValidationError::MergeMineError(MergeMineError::MoneroVersionRefused { major_version: 17, first_v2: 17, scheduled: "RandomXv1" }))
    )
}

/// ⭐ The epic's first test (D-905 question 4, item 1). Wrong rule caught: the old `>= 17` refusal, which would stop merge mining the day
/// Monero raises its version although neither the proof of work nor the formats changed. At MainNet's entry as shipped, a block whose Monero
/// header has major version 17 and whose RandomX v1 work meets the target is APPLIED; the control is the same body at version 16.
#[test]
#[serial_test::serial]
fn story_19_2c_a_version_17_header_with_v1_work_is_accepted_at_mainnet_constants() {
    let rules = mainnet_entry_rules_at(D);
    for major in [17u64, 16] {
        let mut s = state_on(rules.clone(), randomx());
        let base = build(&mut s, Build::new(Vec::new(), 10));
        let (good, _) = grind(&s, &rules, &base, major);
        s.apply_block(&good).unwrap_or_else(|e| panic!("version {major} with v1 work meeting the target is accepted: {e:?}"));
        assert_eq!(s.tip().unwrap().unwrap().height, 1, "version {major}");
    }
}

/// D-905 (stated and tested; Story 19.9 pins it end to end): what a header whose work is not RandomX v1 work does to this node. Its version
/// is not refused (no entry names a number), so its work is judged under v1, and work that does not meet the target under v1 fails as ANY bad
/// work does: `AchievedDifficultyTooLow`, the bad-proof-of-work class, and its sender is banned. Wrong rule caught: a version that excuses
/// bad work, or a v2-mined header treated as anything but bad work.
#[test]
#[serial_test::serial]
fn story_19_2c_a_version_17_header_without_the_work_is_refused_as_bad_work_and_banned() {
    let rules = mainnet_entry_rules_at(D);
    let mut s = state_on(rules.clone(), randomx());
    let base = build(&mut s, Build::new(Vec::new(), 10));
    let (_, bad) = grind(&s, &rules, &base, 17);
    let e = s.apply_block(&bad).expect_err("work below the target");
    assert!(
        matches!(
            e,
            AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::ProofOfWorkError(
                PowError::AchievedDifficultyTooLow { .. }
            )))
        ),
        "refused as bad work: {e:?}"
    );
    assert!(e.is_bad_proof_of_work(), "the bad-proof-of-work class");
    let class = FaultClass::of_push_refusal(&DriverError::Model(Box::new(e)));
    assert_eq!(class, Some(FaultClass::BadProofOfWork));
    assert!(class.and_then(FaultClass::term).is_some(), "its sender is banned");
}

/// D-905 item 3 and D-912: where an entry names 17, a version-17 header (v2 named, v1 scheduled) is refused by name BEFORE the seed budget
/// is charged and before any RandomX machine is built, and never lists a bad block. Wrong rule caught: the old order (the refusal after the
/// seed budget, a ban plus a burned credit), or a refusal that lists the block.
#[test]
fn story_19_2c_a_refused_version_spends_no_seed_token_builds_no_vm_and_lists_no_block() {
    let rules = rules_naming_17();
    let seed = format!("{:064x}", 1);
    let mut twin = state_on(rules.clone(), RandomXFactory::new(2));
    let base = build(&mut twin, Build::new(Vec::new(), 100));
    let refused = with_version(&rules, base.clone(), &seed, 17, None);
    let honest = with_version(&rules, base, &seed, 16, None);
    let refused_header = borsh::to_vec(&refused.header).unwrap();
    let refused_bytes = refused.to_bytes().unwrap();

    let factory = RandomXFactory::new(3);
    let mut s = state_on(rules, factory.clone());
    let builds = factory.builds().unwrap();
    s.seeds.earn(&[1; 32]);
    let pow = s.hooks.pow_verifications.get();
    for id in 0..50u8 {
        s.set_origin(peer(id));
        let e = s.check_headers_bytes(0, &[refused_header.clone()]).expect_err("refused for its version");
        assert!(is_version_refusal(&e), "refused by name, never for the budget: {e:?}");
        assert!(!e.is_bad_proof_of_work(), "not the bad-proof-of-work class");
        assert!(!e.is_the_blocks_fault(), "never a verdict that lists the block");
    }
    // The block itself, pushed: the same refusal, and nothing is listed.
    s.set_origin(peer(51));
    let e = s.apply_block_bytes(&refused_bytes).expect_err("refused for its version");
    assert!(is_version_refusal(&e), "{e:?}");
    assert!(!s.is_bad_block_bytes(&refused_bytes), "the bad-block list does not hold it");
    assert_eq!(factory.builds().unwrap() - builds, 0, "no VM was built");
    assert_eq!(s.hooks.pow_verifications.get() - pow, 0, "no RandomX hash was taken");
    assert_eq!(s.seeds.credits(&[1; 32]), 1, "the credit holder lost nothing");
    assert_eq!(s.tip().unwrap().unwrap().height, 0, "nothing was applied");

    // A second honest stranger still gets its build: the bucket was not spent.
    s.set_origin(peer(60));
    s.check_headers_bytes(0, &[borsh::to_vec(&honest.header).unwrap()]).expect("an honest version-16 header with a new seed is admitted");
    assert_eq!(factory.builds().unwrap() - builds, 1);
}

/// D-905 item 2: the version refusal through the ban policy is no ban, and through the push gate is not a proof-of-work refusal (so the host
/// does not short-circuit it as one). Wrong rule caught: the variant added to `is_bad_proof_of_work`, or `get_ban_reason` returning a ban.
#[test]
fn story_19_2c_the_version_refusal_is_not_a_ban_in_the_policy() {
    let rules = rules_naming_17();
    let mut twin = state_on(rules.clone(), RandomXFactory::new(2));
    let base = build(&mut twin, Build::new(Vec::new(), 100));
    let refused = with_version(&rules, base, &seed_for_height(1), 17, None);

    let s = state_on(rules, randomx());
    let e = s.check_headers_bytes(0, &[header_bytes_of(&refused.to_bytes().unwrap()).expect("a header")]).expect_err("refused");
    assert!(is_version_refusal(&e), "{e:?}");
    if let AgcStateError::Header(v) = &e {
        assert!(v.get_ban_reason().is_none(), "no ban reason");
    }
    let class = FaultClass::of_push_refusal(&DriverError::Model(Box::new(e)));
    assert_eq!(class, None, "no fault class that bans");
    assert!(class.and_then(FaultClass::term).is_none(), "no BanPeriod");
    let gate = block_header_gate(&s, 0, &refused.to_bytes().unwrap());
    assert!(!matches!(gate, BlockGate::PowRefused(_)), "not a proof-of-work refusal at the gate: {gate:?}");
}
