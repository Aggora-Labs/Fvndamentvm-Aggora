// Copyright 2026. The AggoraCoin Project
//
// Story 19.12 (D-834, F10; package C-2 of the AGC-07 report), deliverable C: **one AGC header mined at TestNet's floor (60,000), from a real `monerod`
// template carrying several transactions, with a merge-mining tag and aux proof built by P2Pool's own code, goes through `apply_block` at TestNet's
// constants; the same header with ONE BIT of the Monero nonce changed is refused as below the target.** [CANDIDATE]; nothing here clears I-9.
//
// The fixture is `tests/data/story_19_12/` (its manifest names the command that made it, `testnet/scripts/make_floor_fixture.sh`, and the genesis id it
// was made under). It NAMES that genesis id through the block's `prev_hash` and the chain id in the tag: when the genesis moves the fixture is remade, and the
// first test says so. One header at the floor proves the PATH, not the network: it shows that real RandomX at the real floor, a real coinbase with a P2Pool tag
// and a P2Pool aux proof pass AGC's own header check; it says nothing about propagation or about miners that are not this one.
// The clock is planted with 19.7's hook (`TestHooks::clock`): the block's stamp is the day it was mined, and no assertion reads the wall clock.
//   cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 story_19_12_
use sha2::{Digest, Sha256};
use tari_node_components::blocks::BlockHeaderValidationError;
use tari_transaction_components::tari_proof_of_work::{PowData, PowError};
use tari_utilities::ByteArray;

use super::*;
use crate::{
    blocks::{agc_block::AgcHeaderView, genesis_block::agc_genesis_id},
    proof_of_work::monero_rx::{monero_randomx_difficulty, CoinbasePrefixMode, MoneroPowData},
    validation::ValidationError,
};

const TESTNET: Network = Network::TestNet;
const REGENERATE: &str = "testnet/scripts/make_floor_fixture.sh";

macro_rules! fixture_file {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_19_12/", $name)) as &'static [u8]
    };
}

const SUMS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_19_12/SHA256SUMS"));

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn testnet_rules() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(TESTNET).build().expect("TestNet rules")
}

/// Every committed file's sha256 against SHA256SUMS, FIRST; then the genesis id the fixture was made under against this tree's.
fn check_fixture() -> serde_json::Value {
    for (name, bytes) in [
        ("floor_block.bin", fixture_file!("floor_block.bin")),
        ("monero_template.json", fixture_file!("monero_template.json")),
        ("p2pool_driver_output.txt", fixture_file!("p2pool_driver_output.txt")),
        ("manifest.json", fixture_file!("manifest.json")),
        ("randomx_vectors.tsv", fixture_file!("randomx_vectors.tsv")),
    ] {
        let want = SUMS.lines().find_map(|l| l.strip_suffix(&format!("  {name}"))).unwrap_or_else(|| panic!("SHA256SUMS commits no sha256 for {name}"));
        assert_eq!(hex_of(&Sha256::digest(bytes)), want, "{name} changed without SHA256SUMS: restore it, or remake the fixture with {REGENERATE}");
    }
    let manifest: serde_json::Value = serde_json::from_slice(fixture_file!("manifest.json")).unwrap();
    let now = hex_of(&agc_genesis_id(TESTNET));
    assert_eq!(
        manifest["genesis_id"].as_str().unwrap(),
        now,
        "the fixture predates a genesis move: it was made under genesis id {}, this tree's TestNet genesis id is {now}: remake it with {REGENERATE}",
        manifest["genesis_id"]
    );
    manifest
}

/// A TestNet state with its genesis applied, the clock planted at the fixture block's stamp (the day it was mined).
fn testnet_state(stamp: u64) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(TESTNET, testnet_rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s.hooks.clock = Some(stamp);
    s
}

fn proof_of_work_of(block: &AgcBlock) -> MoneroPowData {
    let mode = CoinbasePrefixMode::for_height(&testnet_rules(), block.header.height);
    MoneroPowData::deserialize_with_mode(&mut block.header.pow.pow_data.as_bytes(), mode).expect("the fixture's proof decodes")
}

/// ⭐ The fixture is whole, made under this tree's genesis, and says what it is: the block is one above the genesis, the target is TestNet's floor, the
/// Monero block holds several transactions, and the tag in its coinbase is the one P2Pool's code printed (the driver's answer is committed beside it).
#[test]
fn story_19_12_the_fixture_is_whole_and_names_what_it_is() {
    let manifest = check_fixture();
    let block = AgcBlock::from_bytes(fixture_file!("floor_block.bin")).expect("the fixture block decodes");
    assert_eq!(block.header.height, 1);
    assert_eq!(hex_of(block.header.prev_hash.as_slice()), manifest["genesis_id"].as_str().unwrap(), "the block sits on the genesis the manifest names");
    assert_eq!(manifest["target_difficulty"].as_u64(), Some(60_000), "TestNet's floor");
    assert_eq!(testnet_rules().consensus_constants(1).min_pow_difficulty(tari_transaction_components::tari_proof_of_work::PowAlgorithm::RandomXM).as_u64(), 60_000);
    let pow = proof_of_work_of(&block);
    assert!(pow.transaction_count >= 4, "a real Monero block of several transactions, not {}", pow.transaction_count);
    assert_eq!(u64::from(pow.transaction_count), manifest["monero_transactions_in_block"].as_u64().unwrap());
    // P2Pool's tag, byte for byte, in the coinbase the proof carries
    let tag = manifest["p2pool_tag"].as_str().unwrap();
    assert!(String::from_utf8_lossy(fixture_file!("p2pool_driver_output.txt")).contains(&format!("tag={tag}")), "the committed driver output names the tag");
    let mut extra = Vec::new();
    monero::consensus::Encodable::consensus_encode(&pow.coinbase_tx_extra, &mut extra).unwrap();
    let tag_bytes: Vec<u8> = (0..tag.len()).step_by(2).map(|i| u8::from_str_radix(&tag[i..i + 2], 16).expect("the tag is hex")).collect();
    assert!(extra.windows(tag_bytes.len()).any(|w| w == tag_bytes.as_slice()), "the coinbase's extra field does not carry P2Pool's tag {tag}");
    // P2Pool's aux proof, hash for hash and path, is the one the block carries, and it rebuilds P2Pool's root from the merge-mining hash
    let driver = String::from_utf8_lossy(fixture_file!("p2pool_driver_output.txt")).into_owned();
    let p2pool_proof: Vec<&str> = driver.lines().filter_map(|l| l.strip_prefix("proof=")).collect();
    let block_proof: Vec<String> = pow.aux_chain_merkle_proof.branch().iter().map(|h| hex_of(h.as_bytes())).collect();
    assert_eq!(block_proof, p2pool_proof, "the aux proof's hashes are P2Pool's");
    let p2pool_path: u32 = driver.lines().find_map(|l| l.strip_prefix("path=")).expect("the driver output names the path").parse().unwrap();
    assert_eq!(pow.aux_chain_merkle_proof.path(), p2pool_path, "the aux proof's path is P2Pool's");
    let hex_bytes = |h: &str| -> Vec<u8> { (0..h.len()).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).expect("hex")).collect() };
    let mm_hash = monero::Hash::from_slice(&hex_bytes(manifest["merge_mining_hash"].as_str().unwrap()));
    assert_eq!(
        hex_of(pow.aux_chain_merkle_proof.calculate_root(&mm_hash).as_bytes()),
        manifest["p2pool_root"].as_str().unwrap(),
        "AGC's merge-mining hash and P2Pool's aux proof rebuild P2Pool's root"
    );
    // the chain id the tag was built for is this tree's TestNet chain id
    let s = testnet_state(block.header.timestamp.as_u64());
    assert_eq!(hex_of(s.aux_chain_id().as_slice()), manifest["chain_id"].as_str().unwrap(), "the fixture's chain id is this tree's: remake it with {REGENERATE}");
    // the seed the proof names is the real daemon's: the manifest's and the template's `seed_hash`
    let template: serde_json::Value = serde_json::from_slice(fixture_file!("monero_template.json")).unwrap();
    let seed = hex_of(pow.randomx_key());
    assert_eq!(seed, manifest["randomx_seed"].as_str().unwrap(), "the proof's RandomX key is the manifest's seed");
    assert_eq!(seed, template["template"]["result"]["seed_hash"].as_str().unwrap(), "the proof's RandomX key is the monerod template's seed_hash");
}

/// ⭐ The floor block is accepted through `apply_block` at TestNet's constants, real RandomX, the clock planted at its stamp; the difficulty its hash achieves
/// is the manifest's and is at least the floor.
#[test]
fn story_19_12_a_header_mined_at_testnets_floor_goes_through_apply_block() {
    let manifest = check_fixture();
    let block = AgcBlock::from_bytes(fixture_file!("floor_block.bin")).unwrap();
    let mut s = testnet_state(block.header.timestamp.as_u64());
    let achieved = monero_randomx_difficulty(&AgcHeaderView::new(&block.header, TESTNET), &randomx(), &s.aux_chain_id(), &testnet_rules())
        .expect("a well formed proof of work")
        .as_u64();
    assert!(achieved >= 60_000, "achieved {achieved}");
    assert_eq!(Some(achieved), manifest["achieved_difficulty"].as_u64(), "the manifest names the difficulty this hash achieves");
    s.apply_block(&block).expect("the floor block is accepted");
    let tip = s.tip().unwrap().unwrap();
    assert_eq!(tip.height, 1);
}

/// ⭐ The SAME header with ONE BIT of the Monero nonce changed (bit 0) is refused `AchievedDifficultyTooLow`, achieved below 60,000, and changes nothing.
#[test]
fn story_19_12_the_same_header_with_one_bit_of_the_nonce_changed_is_refused_below_the_target() {
    let manifest = check_fixture();
    let good = AgcBlock::from_bytes(fixture_file!("floor_block.bin")).unwrap();
    let mut bad = good.clone();
    let mut pow = proof_of_work_of(&good);
    pow.header.nonce ^= 1;
    assert_eq!(pow.header.nonce ^ 1, manifest["monero_nonce"].as_u64().unwrap() as u32, "one bit, the solved nonce's bit 0");
    bad.header.pow.pow_data = PowData::try_from(borsh::to_vec(&pow).unwrap()).unwrap();
    assert_ne!(bad.header.pow.pow_data, good.header.pow.pow_data);

    let mut s = testnet_state(good.header.timestamp.as_u64());
    let before = fingerprint(&s);
    for attempt in ["first offer", "second offer"] {
        match s.apply_block(&bad).expect_err(attempt) {
            AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::ProofOfWorkError(PowError::AchievedDifficultyTooLow {
                achieved,
                target,
            }))) => {
                assert_eq!(target.as_u64(), 60_000, "{attempt}");
                assert!(achieved.as_u64() < 60_000, "{attempt}: achieved {achieved}");
                assert_eq!(Some(achieved.as_u64()), manifest["flipped_nonce_bit0_achieved_difficulty"].as_u64(), "{attempt}: the manifest measured it too");
            },
            other => panic!("{attempt}: the wrong reason: {other:?}"),
        }
        assert_eq!(fingerprint(&s), before, "{attempt}: a refused block changes nothing");
    }
    // the control: the good header is still accepted by the same state
    s.apply_block(&good).expect("the unflipped header is accepted");
}
