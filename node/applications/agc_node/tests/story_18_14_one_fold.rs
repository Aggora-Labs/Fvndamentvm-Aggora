// Copyright 2026. The AggoraCoin Project
//
// Story 18.14 (D-828, S8): **the weekly digest and the supply-audit tool use the ONE fold.** Both reach `tari_core`'s `PoolFold` only through
// `audit::fold_for_network` and `audit::fold_from_snapshot` (and `SupplyAudit`, which is built on them); this test fails if either file builds its own.
use std::{path::Path, process::Command};

fn source(rel: &str) -> String {
    std::fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// Code lines only: a comment may name the constructors.
fn code(text: &str) -> String {
    text.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n")
}

#[test]
fn the_digest_and_the_audit_tool_use_one_fold() {
    let digest = code(&source("src/digest.rs"));
    let tool = code(&source("src/bin/agc_supply_audit.rs"));
    for (name, text) in [("digest.rs", &digest), ("agc_supply_audit.rs", &tool)] {
        for own in ["PoolFold::new", "PoolFold::restore", "PoolFold {"] {
            assert!(!text.contains(own), "{name} builds its own fold with `{own}`: use audit::fold_for_network / fold_from_snapshot / SupplyAudit");
        }
    }
    assert!(digest.contains("fold_for_network(") && digest.contains("fold_from_snapshot("), "the digest reaches the fold through the shared constructors");
    assert!(tool.contains("SupplyAudit::"), "the tool folds through SupplyAudit");
}

/// The binary is built, prints usage errors as 64, and a directory with no blocks or a wrong snapshot hash is a named error, exit 12 (S6, S7).
#[test]
fn the_tool_exits_12_on_a_named_error_and_64_on_usage() {
    let exe = env!("CARGO_BIN_EXE_agc_supply_audit");
    let dir = std::env::temp_dir().join(format!("agc-supply-audit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let run = |args: &[&str]| Command::new(exe).args(args).output().unwrap();
    let blocks = dir.to_str().unwrap();
    let out = run(&["--network", "localnet", "--blocks", blocks]);
    assert_eq!(out.status.code(), Some(12), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(String::from_utf8_lossy(&out.stderr).contains("no block file for height 1"));
    // A snapshot anchor without a named hash is usage; with a wrong one it is refused before a block is read.
    let snap = dir.join("snap.txt");
    std::fs::write(&snap, "agc_supply_anchor v1\n").unwrap();
    let out = run(&["--network", "localnet", "--blocks", blocks, "--anchor", snap.to_str().unwrap()]);
    assert_eq!(out.status.code(), Some(64));
    let out = run(&["--network", "localnet", "--blocks", blocks, "--anchor", snap.to_str().unwrap(), "--snapshot-sha256", &"0".repeat(64)]);
    assert_eq!(out.status.code(), Some(12));
    assert!(String::from_utf8_lossy(&out.stderr).contains("sha256"), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(run(&["--network", "nowhere", "--blocks", blocks]).status.code(), Some(64));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---- the binary's success path ------------------------------------------------------------------------------------------------------------------------

use tari_common::configuration::Network;
use tari_core::blocks::{
    agc_block::{AgcBlock, AgcBlockBody, AgcBlockHeader, CoinbaseOutput},
    genesis_block::get_agc_genesis_block,
};
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
use tari_utilities::epoch_time::EpochTime;

/// `n` hash-linked coinbase-only blocks from LocalNet's genesis, written as `<height:020>.agcblock` files of `heights`.
fn write_chain(dir: &Path, n: u64, heights: std::ops::RangeInclusive<u64>) {
    let net = Network::LocalNet;
    let mut prev = get_agc_genesis_block(net).hash_for_network(net);
    for height in 1..=n {
        let mut pk = [0u8; 32];
        pk[31] = 1;
        let body = AgcBlockBody { coinbase: Some(CoinbaseOutput::new(pk, [7; 32]).unwrap()), ..Default::default() };
        let header = AgcBlockHeader {
            version: 0,
            height,
            prev_hash: prev,
            timestamp: EpochTime::from(1_800_000_000 + height),
            note_root: [0; 32],
            body_root: body.body_root_for_network(net, 0).unwrap(),
            pow: ProofOfWork::new(PowAlgorithm::RandomXM),
            nonce: 0,
        };
        let block = AgcBlock { header, body };
        prev = block.header.hash_for_network(net);
        if heights.contains(&height) {
            std::fs::write(dir.join(format!("{height:020}.agcblock")), block.to_bytes().unwrap()).unwrap();
        }
    }
}

/// Exit 0 from genesis over a block directory (printing the anchor, pool, Foundation and city rows); `--write-snapshot` then a run from that snapshot over only the later blocks, under the
/// named hash, prints the same figures; a snapshot is never written over its own anchor.
#[test]
fn the_tool_exits_0_from_genesis_and_from_a_named_snapshot() {
    let exe = env!("CARGO_BIN_EXE_agc_supply_audit");
    let root = std::env::temp_dir().join(format!("agc-supply-ok-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (all, head, tail) = (root.join("all"), root.join("head"), root.join("tail"));
    for d in [&all, &head, &tail] {
        std::fs::create_dir_all(d).unwrap();
    }
    write_chain(&all, 6, 1..=6);
    write_chain(&head, 6, 1..=3);
    write_chain(&tail, 6, 4..=6);
    let run = |args: &[&str]| Command::new(exe).args(args).output().unwrap();
    let text = |o: &std::process::Output| String::from_utf8_lossy(&o.stdout).to_string();
    // The limit lines are not figures: a run from a snapshot checks less than a genesis run.
    let limits = ["anchor ", "snapshot_sha256", "checked ", "not_checked "];
    let figures = |t: &str| t.lines().filter(|l| !limits.iter().any(|p| l.starts_with(p))).collect::<Vec<_>>().join("\n");

    let full = run(&["--network", "localnet", "--blocks", all.to_str().unwrap()]);
    assert_eq!(full.status.code(), Some(0), "{}", String::from_utf8_lossy(&full.stderr));
    let full_text = text(&full);
    assert!(full_text.starts_with("anchor genesis\nheight 6\n"), "{full_text}");
    for key in ["tip_hash ", "generated ", "pool ", "in_tree ", "foundation_balance ", "foundation_outflow ", "city 0 ", "city 28413 "] {
        assert!(full_text.contains(key), "{key}: {full_text}");
    }

    // The report says what a clean exit does and does not cover.
    assert!(full_text.contains("\nchecked no nullifier is spent twice in the blocks above the anchor\n"), "{full_text}");
    assert!(full_text.contains("\nchecked no city minted more than it was entitled to, by the node's own city rules\ncities "), "{full_text}");

    let snap = root.join("snap.txt");
    let wrote = run(&["--network", "localnet", "--blocks", head.to_str().unwrap(), "--write-snapshot", snap.to_str().unwrap()]);
    assert_eq!(wrote.status.code(), Some(0), "{}", String::from_utf8_lossy(&wrote.stderr));
    let sha = text(&wrote).lines().find_map(|l| l.strip_prefix("snapshot_sha256 ").map(str::to_string)).expect("the hash is printed");
    assert_eq!(sha.len(), 64);
    assert!(!root.join("snap.tmp-write").exists(), "the temporary file is gone: the write was atomic");

    let resumed = run(&["--network", "localnet", "--blocks", tail.to_str().unwrap(), "--anchor", snap.to_str().unwrap(), "--snapshot-sha256", &sha]);
    assert_eq!(resumed.status.code(), Some(0), "{}", String::from_utf8_lossy(&resumed.stderr));
    let resumed_text = text(&resumed);
    assert!(resumed_text.contains(&format!("anchor snapshot {sha} (next height 4)")), "{resumed_text}");
    assert!(resumed_text.contains("\nnot_checked whether a city's new coins stay within its entitlement\ncities "), "{resumed_text}");
    assert_eq!(figures(&resumed_text), figures(&full_text), "from a snapshot at 3 the figures are the genesis run's");

    // A snapshot is never written over its own anchor (usage, and the file is untouched).
    let before = std::fs::read(&snap).unwrap();
    let clash = run(&["--network", "localnet", "--blocks", tail.to_str().unwrap(), "--anchor", snap.to_str().unwrap(), "--snapshot-sha256", &sha, "--write-snapshot", snap.to_str().unwrap()]);
    assert_eq!(clash.status.code(), Some(64), "{}", String::from_utf8_lossy(&clash.stderr));
    assert_eq!(std::fs::read(&snap).unwrap(), before);
    let _ = std::fs::remove_dir_all(&root);
}
