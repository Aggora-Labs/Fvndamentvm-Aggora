// Copyright 2026. The AggoraCoin Project
//
// ⭐ Story 21.31 (D-835, D-915): the node's half of the wallet's founder checkpoint check. `[CANDIDATE]`; nothing here clears I-9.
//
//     cargo test --release --locked -p tari_core --features localnet-checkpoint-signer story_21_31_ -- --test-threads=1
//
// The wallet (`wallet/src/founder.rs`) holds COPIES of what the node defines: the checkpoint digest, LocalNet's published public key, and (in its test) the
// published seed and SLH-DSA label it signs LocalNet checkpoints with at test time. These tests hold the copies to the node, so neither side can move alone:
//
// 1. The digest table `wallet/tests/data/checkpoint_digests.txt` (the wallet's test holds it to `founder::digest`) is held here to `checkpoint_digest`.
// 3. (review) The wire layout table `wallet/tests/data/checkpoint_wire.txt` is held here to `Checkpoint::to_wire`, as the wallet's test holds it to its own.
// 2. The wallet's LocalNet key literal is `localnet_checkpoint_signer::public_key()`; the seed and label the wallet's test signs with are the node's; a
//    checkpoint the node's LocalNet signer makes verifies under the node's own LocalNet policy and has the wire length the wallet decodes.
//
// ⚠️ The spec placed these in `consensus/checkpoints.rs`'s own test module; that file is a consensus path (`toolchain/consensus_paths.txt`) and this story
// touches none (D-915 condition 4), so they live in an integration test that reads the module's public API.
use std::path::Path;

use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_core::consensus::checkpoints::checkpoint_digest;

fn repo_file(rel: &str) -> String {
    let p = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").join(rel);
    std::fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Lets through: a wallet digest table (and so a wallet `founder::digest`) that differs from the node's `checkpoint_digest` for any network, genesis, height
/// or block hash.
#[test]
fn story_21_31_the_digest_is_the_nodes_digest_for_every_network() {
    let table = repo_file("wallet/tests/data/checkpoint_digests.txt");
    let mut rows = 0;
    for line in table.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let f: Vec<&str> = line.split_whitespace().collect();
        let network = match f[0] {
            "MainNet" => Network::MainNet,
            "TestNet" => Network::TestNet,
            "LocalNet" => Network::LocalNet,
            other => panic!("unknown network {other}"),
        };
        let genesis: [u8; 32] = unhex(f[1]).try_into().unwrap();
        let height: u64 = f[2].parse().unwrap();
        let block: [u8; 32] = unhex(f[3]).try_into().unwrap();
        assert_eq!(hex(&checkpoint_digest(network, &genesis, height, &FixedHash::from(block))), f[4], "{line}");
        rows += 1;
    }
    assert_eq!(rows, 3 * 2 * 3 * 2, "three networks, two genesis inputs, three heights, two block hashes");
}

/// Lets through: a node wire layout that differs from the wallet's (`wallet/tests/data/checkpoint_wire.txt`, which the wallet's test of the same name holds
/// to `founder::Checkpoint::to_wire`): each side round-trips its own bytes, so only the shared table catches a drift (review, 2026-12-11).
#[test]
fn story_21_31_the_wire_layout_is_the_nodes_byte_for_byte() {
    use sha2::Digest;
    use tari_core::consensus::checkpoints::{Checkpoint, CheckpointSignature};
    let table = repo_file("wallet/tests/data/checkpoint_wire.txt");
    let want = table.lines().find_map(|l| l.strip_prefix("sha256 ")).expect("the sha256 line").trim().to_string();
    let cp = Checkpoint {
        height: 7,
        block_hash: FixedHash::from([0x42u8; 32]),
        signatures: vec![
            CheckpointSignature { key: [0x11; 64], signature: [0x22; 7_920] },
            CheckpointSignature { key: [0x33; 64], signature: [0x44; 7_920] },
        ],
    };
    let wire = cp.to_wire().unwrap();
    assert_eq!(wire.len(), 41 + 2 * 7_984);
    assert_eq!(hex(sha2::Sha256::digest(&wire).as_slice()), want);
    assert_eq!(Checkpoint::from_wire(&wire).unwrap(), cp);
}

/// The 64-byte hex literal the wallet's `founder.rs` gives `name`.
#[cfg(feature = "localnet-checkpoint-signer")]
fn wallet_key_literal(source: &str, name: &str) -> String {
    let at = source.find(&format!("pub const {name}: HybridPublicKey =")).unwrap_or_else(|| panic!("{name} not in founder.rs"));
    let rest = &source[at..];
    let start = rest.find("hex64(b\"").expect("a hex64 literal") + 8;
    rest[start..start + 128].to_string()
}

/// Lets through: a wallet whose LocalNet key, or whose test signer, is not the node's published LocalNet key; or a node LocalNet checkpoint the wallet's
/// decoder would not take.
#[cfg(feature = "localnet-checkpoint-signer")]
#[test]
fn story_21_31_a_checkpoint_the_nodes_own_localnet_signer_made_verifies_in_the_wallet() {
    use tari_core::consensus::{
        checkpoints::{Checkpoint, CheckpointPolicy},
        localnet_checkpoint_signer::{self, LOCALNET_CHECKPOINT_SEED, LOCALNET_CHECKPOINT_SLH_LABEL},
    };
    let founder = repo_file("wallet/src/founder.rs");
    assert_eq!(wallet_key_literal(&founder, "LOCALNET_KEY"), hex(&localnet_checkpoint_signer::public_key()), "the wallet's LocalNet key literal");
    let wallet_test = repo_file("wallet/tests/story_21_31.rs");
    let seed = String::from_utf8(LOCALNET_CHECKPOINT_SEED.to_vec()).unwrap();
    let label = String::from_utf8(LOCALNET_CHECKPOINT_SLH_LABEL.to_vec()).unwrap();
    assert!(wallet_test.contains(&format!("const LOCALNET_SEED: [u8; 32] = *b\"{seed}\";")), "the wallet test signs with the node's seed");
    assert!(wallet_test.contains(&format!("const LOCALNET_SLH_LABEL: &[u8] = b\"{label}\";")), "and the node's SLH-DSA label");

    let hash = FixedHash::from([0x42u8; 32]);
    let cp = localnet_checkpoint_signer::sign(7, &hash);
    let policy = CheckpointPolicy::for_network(Network::LocalNet).unwrap();
    assert_eq!(policy.verify(&cp), Ok(()));
    let wire = cp.to_wire().unwrap();
    assert_eq!(wire.len(), 8_025, "the length the wallet's decoder takes for one signer");
    assert_eq!(Checkpoint::from_wire(&wire).unwrap(), cp);
    assert!(CheckpointPolicy::for_network(Network::TestNet).unwrap().verify(&cp).is_err(), "not another network's");
}
