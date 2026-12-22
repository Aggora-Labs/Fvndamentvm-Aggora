// Copyright 2026. The AggoraCoin Project
//
// Story 19.9 (D-834; packages C-6 and C-7 and finding F7 of the AGC-07 report; D-912): **replays and Monero's
// version-raise day are tested end to end.** Real RandomX through `AgcChainState`, at difficulty `D` = 32 (Story 12.7's
// rig), never TestNet's 60,000:
//   * T2: a version-17 header is judged by its work alone at MainNet's constants; a coinbase output with a target tag
//     this release does not decode is refused by name WITHOUT a ban (D-912), while a malformed prefix stays a Long ban;
//   * T6: a block mined for TestNet's merge-mining hash is refused by a MainNet state by name; one unit of Monero work
//     counts under one RandomX key only;
//   * DW-2292: a header refused for its seed budget or for low work takes no slot of the unknown-version warning set.
// The verdict table of the deletion, its guards and the slot check are in `proof_of_work/monero_rx/story_19_9.rs`.
// Names carry `story_19_9_` (and `dw2292_`) so the story's filter finds them. `#[serial]` where the process-wide
// warning set is read or written.
//
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 story_19_9_ dw2292_
use std::time::Instant;

use borsh::BorshSerialize;
use monero::{VarInt, blockdata::transaction::TxIn, consensus::Encodable};
use tari_node_components::blocks::BlockHeaderValidationError;
use tari_transaction_components::{
    BanPeriod,
    consensus::PowVariant,
    tari_proof_of_work::{PowData, PowError},
};
use tari_utilities::ByteArray;

use super::*;
use crate::{
    agc_service::FaultClass,
    chain_storage::chain_model_driver::DriverError,
    proof_of_work::monero_rx::{
        CoinbasePrefix,
        CoinbasePrefixMode,
        MergeMineError,
        reset_unknown_monero_versions_for_test,
        unknown_monero_versions_for_test,
    },
    test_helpers::merge_mining::monero_pow_for_major_version,
};

/// The difficulty every test here runs at (Story 12.7's choice: a grind of about `D` RandomX hashes).
const D: u64 = 32;
/// The most nonces a grind may try (P(no success in 4,000 at D = 32) is below 1e-50).
const GRIND_LIMIT: u32 = 4_000;

/// `network`'s own consensus entry, with its proof-of-work row pinned at exactly `d` (`min == max`, so the retarget
/// cannot move it; the `target_time` of Story 12.7's rig, which with `min == max` nothing reads), under `network`'s own
/// manager.
fn rules_for(network: Network, d: u64) -> BaseNodeConsensusManager {
    let entry = ConsensusConstantsBuilder::new(network)
        .clear_proof_of_work()
        .add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(d).unwrap(),
            max_difficulty: Difficulty::from_u64(d).unwrap(),
            target_time: 120,
        })
        .build();
    BaseNodeConsensusManager::builder(network)
        .add_consensus_constants(entry)
        .build()
        .expect("rules")
}

fn state_for(network: Network, rules: BaseNodeConsensusManager, factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(
        network,
        rules,
        Box::new(MemAtomicStore::new()),
        ModelCheck::default(),
        factory,
    )
    .expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// `block` with its proof of work re-made: committing to `block`'s merge-mining hash FOR `mined_for`, under RandomX key
/// `seed`, the Monero header at `major`, with Monero's nonce `nonce`.
fn remade(
    rules: &BaseNodeConsensusManager,
    mut block: AgcBlock,
    mined_for: Network,
    seed: &str,
    major: u64,
    nonce: u32,
) -> AgcBlock {
    let hash = block.header.merge_mining_hash_for_network(mined_for);
    block.header.pow = monero_pow_for_major_version(rules, block.header.height, hash, seed, Some(nonce), major);
    block
}

/// The difficulty `block`'s header achieves as a `network` header (its RandomX hash under its own key), measured by the
/// function the live path calls, through a factory of its own so the state's factory is left as the test set it.
fn achieved_as(network: Network, aux_chain_id: &FixedHash, rules: &BaseNodeConsensusManager, block: &AgcBlock) -> u64 {
    let view = AgcHeaderView::new(&block.header, network);
    monero_randomx_difficulty(&view, &randomx(), aux_chain_id, rules)
        .expect("a well formed proof of work")
        .as_u64()
}

/// The first nonce whose block meets `D` and the first that misses it, both judged as `network` headers.
fn grind(
    network: Network,
    aux_chain_id: &FixedHash,
    rules: &BaseNodeConsensusManager,
    make: impl Fn(u32) -> AgcBlock,
) -> (AgcBlock, AgcBlock) {
    let (mut good, mut bad) = (None, None);
    for nonce in 0..GRIND_LIMIT {
        let candidate = make(nonce);
        let achieved = achieved_as(network, aux_chain_id, rules, &candidate);
        if achieved >= D && good.is_none() {
            good = Some(candidate);
        } else if achieved < D && bad.is_none() {
            bad = Some(candidate);
        }
        if good.is_some() && bad.is_some() {
            break;
        }
    }
    (
        good.expect("a nonce reaching the target"),
        bad.expect("a nonce missing the target"),
    )
}

fn peer(n: u8) -> Option<Vec<u8>> {
    Some(vec![n; 32])
}

fn is_too_low(e: &AgcStateError) -> bool {
    matches!(
        e,
        AgcStateError::Header(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::ProofOfWorkError(PowError::AchievedDifficultyTooLow { .. })
        ))
    )
}

/// Drains the strangers' new-seed bucket (two tokens) with two never-built keys, so the next never-seen key a stranger
/// brings is refused.
fn drain_the_strangers_bucket(s: &AgcChainState<ModelCheck>) {
    for k in 0u8..2 {
        s.seeds
            .admit(Some(&[0xd0; 32]), &[0xd0, k], Instant::now())
            .expect("the bucket's own two tokens");
    }
}

// ---- T2: the Monero-side legs, at MainNet's constants
// -----------------------------------------------------------------------------

/// ⭐ T2 (1), what Story 19.2c built (D-905 question 4). Wrong rule caught: the Monero version made a refusal again
/// (the mutant of T9). At MainNet's entry under MainNet's manager, on a MainNet state, a header whose Monero block has
/// major version 17 and RandomX v1 work meeting the target is APPLIED; the same body at version 17 whose v1 work misses
/// the target is refused `AchievedDifficultyTooLow` like any bad work, in the bad-proof-of-work class, and its sender
/// is banned; the control is the same at version 16. No RandomX v2 header is built here: under Story 19.2c (D-905) a
/// v2-mined header is judged exactly this way, as v1 work that misses the target, so this is the verdict it gets.
#[test]
#[serial_test::serial]
fn story_19_9_a_version_17_header_is_judged_by_its_work_alone_at_mainnet_constants() {
    let network = Network::MainNet;
    let rules = rules_for(network, D);
    let entry = rules.consensus_constants(1);
    assert_eq!(
        entry.randomx_v2_first_major_version(),
        None,
        "MainNet's entry names no Monero version"
    );
    assert_eq!(entry.pow_variant(), PowVariant::RandomXv1);
    for major in [17u64, 16] {
        let mut s = state_for(network, rules.clone(), randomx());
        let base = build(&mut s, Build::new(Vec::new(), 10));
        let aux = s.aux_chain_id();
        let (good, bad) = grind(network, &aux, &rules, |n| {
            remade(&rules, base.clone(), network, &seed_for_height(1), major, n)
        });

        let before = fingerprint(&s);
        let e = s.apply_block(&bad).expect_err("work below the target");
        assert!(is_too_low(&e), "version {major}: refused as bad work: {e:?}");
        assert!(e.is_bad_proof_of_work(), "version {major}: the bad-proof-of-work class");
        let class = FaultClass::of_push_refusal(&DriverError::Model(Box::new(e)));
        assert_eq!(class, Some(FaultClass::BadProofOfWork), "version {major}");
        assert!(
            class.and_then(FaultClass::term).is_some(),
            "version {major}: its sender is banned"
        );
        assert_eq!(
            fingerprint(&s),
            before,
            "version {major}: a refused block changes nothing"
        );

        s.apply_block(&good)
            .unwrap_or_else(|e| panic!("version {major} with v1 work meeting the target is accepted: {e:?}"));
        assert_eq!(s.tip().unwrap().unwrap().height, 1, "version {major}");
    }
}

/// The honest block's proof of work with its coinbase prefix replaced by `prefix` (the prefix is judged before the
/// merkle root).
fn with_prefix(block: &AgcBlock, prefix: Vec<u8>) -> AgcBlock {
    let mode = CoinbasePrefixMode::for_height(&rules(), block.header.height);
    let mut p = MoneroPowData::deserialize_with_mode(&mut block.header.pow.pow_data.as_bytes(), mode)
        .expect("the honest proof decodes");
    p.coinbase_prefix = CoinbasePrefix::Prefix(prefix.try_into().expect("within the prefix bound"));
    let mut bytes = Vec::new();
    BorshSerialize::serialize(&p, &mut bytes).unwrap();
    let mut b = block.clone();
    b.header.pow.pow_data = PowData::try_from(bytes).expect("within the pow data bound");
    b
}

/// `version | unlock_time | one Gen input | ` and then `rest`, raw.
fn prefix_head_then(rest: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    VarInt(2).consensus_encode(&mut bytes).unwrap();
    VarInt(60).consensus_encode(&mut bytes).unwrap();
    vec![TxIn::Gen { height: VarInt(7) }]
        .consensus_encode(&mut bytes)
        .unwrap();
    bytes.extend_from_slice(rest);
    bytes
}

/// A MainNet state at difficulty `D` with an honest block for height 1 (work committing to its MainNet merge-mining
/// hash, ground to `D`).
fn mainnet_state_and_honest_block() -> (AgcChainState<ModelCheck>, AgcBlock) {
    let rules = rules_for(Network::MainNet, D);
    let mut s = state_for(Network::MainNet, rules.clone(), randomx());
    let base = build(&mut s, Build::new(Vec::new(), 10));
    let aux = s.aux_chain_id();
    let (good, _) = grind(Network::MainNet, &aux, &rules, |n| {
        remade(&rules, base.clone(), Network::MainNet, &seed_for_height(1), 16, n)
    });
    (s, good)
}

/// One output: amount 1, then `tag`, then 32 bytes a future decoder would read.
fn output_with_tag(tag: u8) -> Vec<u8> {
    let mut out = vec![0x01, tag];
    out.extend_from_slice(&[0x5a; 32]);
    out
}

/// ⭐ T2 (2), D-912 Q2 as the room narrowed it, at MainNet's entry on a MainNet state. Wrong rule caught: a Monero hard
/// fork that adds an output type (as `ToTaggedKey` was added in 2022) making every AGC node ban every honest peer that
/// relays the new work. A coinbase whose one output carries target tag 0x04 (neither `ToKey` 0x02 nor `ToTaggedKey`
/// 0x03), or whose second output does after a valid `ToTaggedKey` first, is refused `UnknownOutputTargetTag` naming the
/// output and the tag, with NO ban reason, in no ban class, and the block is NOT put on the bad-block list; the same
/// peer's next valid header and block are accepted. The other half: a prefix whose output amount varint is cut short is
/// still `NonCanonicalCoinbasePrefix`, a Long ban.
#[test]
fn story_19_9_a_future_shaped_coinbase_output_is_refused_by_name_and_its_classification_is_pinned() {
    let (mut s, honest) = mainnet_state_and_honest_block();
    // Count 1: the one output has tag 0x04.
    let mut one = vec![0x01];
    one.extend(output_with_tag(0x04));
    // Count 2: a valid `ToTaggedKey` output (tag 0x03, key, view tag), then an output with tag 0x05.
    let mut two = vec![0x02];
    two.extend(output_with_tag(0x03));
    two.push(0x5a);
    two.extend(output_with_tag(0x05));

    s.set_origin(peer(1));
    let before = fingerprint(&s);
    for (outputs, fragment, tag) in [(one, "output 0 of 1", "0x04"), (two, "output 1 of 2", "0x05")] {
        let future = with_prefix(&honest, prefix_head_then(&outputs));
        let future_bytes = future.to_bytes().unwrap();
        for (what, e) in [
            (
                "the header",
                s.check_headers_bytes(0, &[borsh::to_vec(&future.header).unwrap()])
                    .expect_err("an unknown output tag"),
            ),
            (
                "the block",
                s.apply_block_bytes(&future_bytes).expect_err("an unknown output tag"),
            ),
        ] {
            match &e {
                AgcStateError::Header(
                    v @ ValidationError::MergeMineError(MergeMineError::UnknownOutputTargetTag(t)),
                ) => {
                    assert!(
                        t.contains(fragment) && t.contains(tag),
                        "{fragment} {what}: the text names the output and its tag: {t}"
                    );
                    assert!(v.get_ban_reason().is_none(), "{fragment} {what}: no ban reason");
                },
                other => panic!("{fragment} {what}: refused by name: {other:?}"),
            }
            assert!(
                !e.is_bad_proof_of_work(),
                "{fragment} {what}: not the bad-proof-of-work class"
            );
            assert!(
                !e.is_the_blocks_fault(),
                "{fragment} {what}: never a verdict that lists the block"
            );
            let class = FaultClass::of_push_refusal(&DriverError::Model(Box::new(e)));
            assert!(
                class.and_then(FaultClass::term).is_none(),
                "{fragment} {what}: no ban period"
            );
        }
        assert!(
            !s.is_bad_block_bytes(&future_bytes),
            "{fragment}: the bad-block list does not hold it"
        );
    }
    assert_eq!(fingerprint(&s), before, "a refused block changes nothing");

    // The same peer's next valid header, and its block, are accepted.
    s.check_headers_bytes(0, &[borsh::to_vec(&honest.header).unwrap()])
        .expect("the same peer's next valid header is accepted");
    s.apply_block_bytes(&honest.to_bytes().unwrap()).expect("and its block");
    assert_eq!(s.tip().unwrap().unwrap().height, 1);

    // The other half of the ruling: a malformed prefix (an output amount varint cut short) stays a Long ban.
    let (mut s, honest) = mainnet_state_and_honest_block();
    let malformed = with_prefix(&honest, prefix_head_then(&[0x01, 0x80]));
    let e = s.apply_block(&malformed).expect_err("a malformed prefix");
    match &e {
        AgcStateError::Header(v @ ValidationError::MergeMineError(MergeMineError::NonCanonicalCoinbasePrefix(_))) => {
            assert_eq!(
                v.get_ban_reason().map(|b| b.ban_duration),
                Some(BanPeriod::Long),
                "a malformed prefix is a Long ban"
            );
        },
        other => panic!("refused NonCanonicalCoinbasePrefix: {other:?}"),
    }
}

// ---- T6: the two replay tests
// ----------------------------------------------------------------------------------------------------

/// ⭐ T6 (1). Wrong rule caught: a merge-mining hash that does not bind the network, so one Monero solution mined for
/// TestNet is spendable on MainNet. A TestNet state at difficulty `D` accepts its block mined for TestNet (the
/// control). On a MainNet state at the same difficulty, a block whose Monero work commits to the block's TestNet
/// merge-mining hash, ground to meet `D`, is refused by name: the tag in the coinbase is not the one a MainNet node
/// computes for the header. The four engines are untouched and the header is not cached; the same body with work
/// committing to its MainNet hash is then accepted (the second control).
#[test]
fn story_19_9_a_block_mined_for_testnet_is_refused_by_a_mainnet_state_by_name() {
    let seed = seed_for_height(1);

    // The control: TestNet accepts work mined for TestNet.
    let testnet_rules = rules_for(Network::TestNet, D);
    let mut t = state_for(Network::TestNet, testnet_rules.clone(), randomx());
    let base_t = build(&mut t, Build::new(Vec::new(), 10));
    let t_aux = t.aux_chain_id();
    let (good_t, _) = grind(Network::TestNet, &t_aux, &testnet_rules, |n| {
        remade(&testnet_rules, base_t.clone(), Network::TestNet, &seed, 16, n)
    });
    t.apply_block(&good_t)
        .expect("a TestNet state accepts work mined for TestNet");
    assert_eq!(t.tip().unwrap().unwrap().height, 1);

    // The replay: on MainNet, work committing to the header's TestNet merge-mining hash, ground to meet `D` as TestNet
    // would measure it.
    let mainnet_rules = rules_for(Network::MainNet, D);
    let mut m = state_for(Network::MainNet, mainnet_rules.clone(), randomx());
    let base_m = build(&mut m, Build::new(Vec::new(), 10));
    assert_ne!(
        base_m.header.merge_mining_hash_for_network(Network::TestNet),
        base_m.header.merge_mining_hash_for_network(Network::MainNet),
        "the merge-mining hash binds the network"
    );
    let (mined_for_testnet, _) = grind(Network::TestNet, &t_aux, &testnet_rules, |n| {
        remade(&mainnet_rules, base_m.clone(), Network::TestNet, &seed, 16, n)
    });
    let before = fingerprint(&m);
    let e = m
        .apply_block(&mined_for_testnet)
        .expect_err("work mined for TestNet on a MainNet state");
    match &e {
        AgcStateError::Header(ValidationError::MergeMineError(MergeMineError::ValidationError(t))) => {
            assert!(
                t.starts_with("Aux chain merkle proof rejected: the proof reconstructs root ") &&
                    t.contains(" but the merge mining tag commits to "),
                "the tag commits to the TestNet hash, not the root a MainNet node reconstructs: {t}"
            );
        },
        other => panic!("refused by name as a merge-mining refusal: {other:?}"),
    }
    assert_eq!(fingerprint(&m), before, "the four engines are untouched");
    assert_eq!(m.verified_header_count(), 0, "a refused header is not cached");

    // The second control: the same body, its work committing to its MainNet hash.
    let m_aux = m.aux_chain_id();
    let (good_m, _) = grind(Network::MainNet, &m_aux, &mainnet_rules, |n| {
        remade(&mainnet_rules, base_m.clone(), Network::MainNet, &seed, 16, n)
    });
    m.apply_block(&good_m)
        .expect("a MainNet state accepts work mined for MainNet");
    assert_eq!(m.tip().unwrap().unwrap().height, 1);
}

/// ⭐ T6 (2). Wrong rule caught: Monero work measured under a RandomX key other than the one the block names, so one
/// unit of work counts twice. One Monero block (one hashing blob, one nonce) whose RandomX hash under key K1 meets `D`
/// and under K2 does not (the nonce is ground for both, deterministic for the fixture) is refused
/// `AchievedDifficultyTooLow` when it names K2, and applied when it names K1. A third key this state has never seen,
/// brought by a stranger whose new-seed bucket is spent, is refused by the seed rules by name (`SeedNotAdmitted`,
/// Stories 12.2 and 19.5): never measured.
#[test]
fn story_19_9_one_unit_of_monero_work_under_two_randomx_keys_counts_for_one_key_only() {
    let rules = rules_at_d();
    let (k1, k2, k3) = (seed_for_height(1), seed_for_height(2), seed_for_height(3));
    let factory = RandomXFactory::new(4);
    let mut s = state_for(NET, rules.clone(), factory);
    let base = build(&mut s, Build::new(Vec::new(), 10));
    let aux = s.aux_chain_id();

    let mut found = None;
    for nonce in 0..GRIND_LIMIT {
        let under_k1 = remade(&rules, base.clone(), NET, &k1, 16, nonce);
        let under_k2 = remade(&rules, base.clone(), NET, &k2, 16, nonce);
        if achieved_as(NET, &aux, &rules, &under_k1) >= D && achieved_as(NET, &aux, &rules, &under_k2) < D {
            found = Some((under_k1, under_k2));
            break;
        }
    }
    let (under_k1, under_k2) = found.expect("a nonce meeting D under K1 and missing it under K2");
    // One unit of work: the two differ in the key alone (the hashing blob, and so the nonce, is the same).
    let monero_of = |b: &AgcBlock| {
        let mode = CoinbasePrefixMode::for_height(&rules, 1);
        MoneroPowData::deserialize_with_mode(&mut b.header.pow.pow_data.as_bytes(), mode).expect("decodes")
    };
    let (p1, p2) = (monero_of(&under_k1), monero_of(&under_k2));
    assert_eq!(p1.header.nonce, p2.header.nonce);
    assert_eq!(p1.merkle_root, p2.merkle_root);
    assert_ne!(p1.randomx_key, p2.randomx_key);

    let before = fingerprint(&s);
    let e = s.apply_block(&under_k2).expect_err("the work does not meet D under K2");
    assert!(is_too_low(&e), "judged on its hash under K2: {e:?}");
    assert_eq!(fingerprint(&s), before);
    assert_eq!(s.verified_header_count(), 0);

    // A never-seen key from a stranger whose bucket is spent: refused by the seed rules, before any measurement.
    let under_k3 = remade(&rules, base.clone(), NET, &k3, 16, 0);
    drain_the_strangers_bucket(&s);
    s.set_origin(peer(3));
    let pow = s.hooks.pow_verifications.get();
    let e = s
        .check_headers_bytes(0, &[borsh::to_vec(&under_k3.header).unwrap()])
        .expect_err("a never-seen key, no budget");
    assert!(
        matches!(e, AgcStateError::SeedNotAdmitted { .. }),
        "refused by the seed rules by name: {e:?}"
    );
    assert_eq!(s.hooks.pow_verifications.get(), pow, "never measured");
    s.set_origin(None);
    s.seeds.begin_command();

    s.apply_block(&under_k1)
        .expect("the work meets D under K1, the key it names");
    assert_eq!(s.tip().unwrap().unwrap().height, 1);
}

/// LocalNet's own entry with its proof-of-work row pinned at `D` (Story 12.7's `rules_at`).
fn rules_at_d() -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(D).unwrap(),
            max_difficulty: Difficulty::from_u64(D).unwrap(),
            target_time: 120,
        })
    })
}

// ---- DW-2292
// -----------------------------------------------------------------------------------------------------------------------

/// ⭐ DW-2292 (V19.2c-1). Wrong rule caught: the unknown-version warning taken before the work is judged, so a peer
/// sending headers of unknown versions it never did the work for fills the eight warning slots and a real version-raise
/// day goes unnoticed. A version-99 header refused for its seed budget, and then for low work, takes no slot; the same
/// version with work meeting the target, applied, takes one.
#[test]
#[serial_test::serial]
fn dw2292_a_header_refused_for_seed_budget_or_low_work_takes_no_warning_slot() {
    let rules = rules_at_d();
    let seed = seed_for_height(1);
    let mut twin = state_for(NET, rules.clone(), randomx());
    let base = build(&mut twin, Build::new(Vec::new(), 10));
    let aux = twin.aux_chain_id();
    let (good, bad) = grind(NET, &aux, &rules, |n| remade(&rules, base.clone(), NET, &seed, 99, n));

    // A factory of its own, so the key is never-seen to this state and the seed budget is asked.
    let mut s = state_for(NET, rules, RandomXFactory::new(2));
    reset_unknown_monero_versions_for_test();

    drain_the_strangers_bucket(&s);
    s.set_origin(peer(7));
    let e = s
        .check_headers_bytes(0, &[borsh::to_vec(&bad.header).unwrap()])
        .expect_err("no budget for a never-seen key");
    assert!(
        matches!(e, AgcStateError::SeedNotAdmitted { .. }),
        "refused for the seed budget: {e:?}"
    );
    assert!(
        unknown_monero_versions_for_test().is_empty(),
        "a header refused for its seed budget takes no warning slot"
    );
    s.set_origin(None);
    s.seeds.begin_command();

    let e = s.apply_block(&bad).expect_err("work below the target");
    assert!(is_too_low(&e), "refused for low work: {e:?}");
    assert!(
        unknown_monero_versions_for_test().is_empty(),
        "a header refused for low work takes no warning slot"
    );

    s.apply_block(&good)
        .expect("version 99 with work meeting the target is accepted");
    assert_eq!(
        unknown_monero_versions_for_test(),
        vec![99],
        "the version is noted once the work has cleared the target"
    );
    reset_unknown_monero_versions_for_test();
}
