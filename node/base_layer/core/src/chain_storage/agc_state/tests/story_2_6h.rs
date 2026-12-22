// Copyright 2026. The AggoraCoin Project
//
// Story 2.6h (D-106): **the LocalNet flip's core-side tests.**
//
// 1. (Deleted by Story 2.6t with the legacy write doors it covered: `agc_2_6h_the_legacy_tip_never_advances_once_a_model_is_installed`.)
// 2. **The kill tests (D-94 section 4, D-106 section 4 item 6).** A node's AGC block lands in two places, in this order: (1) the
//    engine's own atomic commit (`<data_dir>/agc_state`, authoritative), then (2) the kept-block copy (`<data_dir>/agc_blocks`: a
//    temporary file, written and synced, renamed, the directory synced). A process killed between any two steps leaves a state on
//    disk. These tests do not send a signal: each one REPRODUCES, on disk, exactly what the kill leaves (the engine committed, the
//    file absent; a leftover temporary name; a final name on a torn file), restarts a real host over it, and asserts the node
//    either comes up consistent and says what it lacks, or refuses with a named error. Never "neither store" and never "both
//    stores" silently. (The real `kill -9` of a node process is the live test's, `testnet/scripts/agc_live.sh`.)
use super::*;
use crate::{
    chain_storage::{
        agc_block_store::KeptBlockStore,
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, DriverError},
    },
};

fn rules_true() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

fn start(dir: &std::path::Path) -> ChainModelHost {
    ChainModelHost::start(NET, rules_true(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start")
}

/// The first `n` blocks of one chain, as bytes (built by a twin engine).
fn chain_bytes(n: u64) -> Vec<Vec<u8>> {
    let mut twin = AgcChainState::open_with(NET, rules_true(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx())
        .expect("open");
    twin.apply_genesis().expect("genesis");
    extend(&mut twin, n, 10).iter().map(|b| b.to_bytes().unwrap()).collect()
}

/// A host over `dir` with genesis and `blocks[..upto]` applied; dropped, so the next `start` is a restart.
fn run_until(dir: &std::path::Path, blocks: &[Vec<u8>], upto: usize) {
    let h = start(dir);
    h.apply_genesis().expect("genesis");
    for b in &blocks[..upto] {
        h.apply_block_bytes(b.clone()).expect("apply");
    }
}

fn kept_file(dir: &std::path::Path, height: u64) -> std::path::PathBuf {
    KeptBlockStore::dir_in(dir).join(format!("{height:020}.agcblock"))
}

// ---- 2. the kill tests --------------------------------------------------------------------------------------------------

/// **Kill before the engine's commit.** The block was in flight and nothing was durable: the restart sees the previous tip, a clean
/// kept-block store, and the same block applies afterwards.
#[test]
fn agc_2_6h_kill_before_the_engine_commit_leaves_the_previous_tip_and_the_block_applies_after() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(3);
    run_until(dir.path(), &blocks, 2); // block 3 was in flight when the process died
    let h = start(dir.path());
    assert_eq!(h.tip().unwrap().unwrap().height, 2);
    let r = h.kept_block_report().unwrap();
    assert!(r.is_clean() && r.checked == 2, "{r:?}");
    assert_eq!(ChainModelDriver::health(&h).unwrap(), crate::chain_storage::chain_model_driver::DriverHealth::Healthy);
    assert_eq!(h.apply_block_bytes(blocks[2].clone()).unwrap().height, 3);
    assert!(h.kept_block_report().unwrap().is_clean());
}

/// **Kill after the engine's commit, before the kept-block file exists.** STRENGTHENED by Story 2.10 (D-115, DW-304): this test used to
/// pin "restarts AT N and names the gap", which is the defect written down as a pass (a node that holds a height it cannot serve cannot
/// reorganise away from it and refuses every peer). The restart now HEALS: the engine is rewound to the last servable height (2), the
/// node is a prefix of its own chain, reports itself clean and `healthy`, and block 3 applies again and is served.
#[test]
fn agc_2_6h_kill_after_the_engine_commit_before_the_block_file_heals_to_a_servable_prefix() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(4);
    run_until(dir.path(), &blocks, 3);
    std::fs::remove_file(kept_file(dir.path(), 3)).unwrap();
    let h = start(dir.path());
    assert_eq!(h.tip().unwrap().unwrap().height, 2, "the node is rewound to the last height it can serve");
    let r = h.kept_block_report().unwrap();
    assert_eq!(r.missing, vec![3], "the hole is reported: {r:?}");
    assert_eq!(r.rewound_to, Some(2), "{r:?}");
    assert!(r.is_clean() && r.unservable().is_empty(), "{r:?}");
    assert_eq!(ChainModelDriver::health(&h).unwrap(), crate::chain_storage::chain_model_driver::DriverHealth::Healthy);
    assert!(h.block_bytes_at(2).unwrap().is_some(), "the heights that ARE kept are served");
    assert_eq!(h.apply_block_bytes(blocks[2].clone()).unwrap().height, 3, "block 3 applies again");
    assert!(h.block_bytes_at(3).unwrap().is_some(), "and is served");
    assert_eq!(h.apply_block_bytes(blocks[3].clone()).unwrap().height, 4, "and the chain goes on");
    assert!(KeptBlockStore::in_directory(KeptBlockStore::dir_in(dir.path())).unwrap().get(4).unwrap().is_some());
}

/// **Kill between the temporary file and its rename.** A `.tmp` is on disk and the final name is not: the restart sweeps the
/// leftover, reports the height as missing (the copy never reached its name) and (Story 2.10) heals to the servable prefix.
#[test]
fn agc_2_6h_kill_between_the_temporary_file_and_its_rename_is_swept_and_reported() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(3);
    run_until(dir.path(), &blocks, 3);
    let final_name = kept_file(dir.path(), 3);
    let tmp = KeptBlockStore::dir_in(dir.path()).join(format!("{:020}.tmp", 3));
    std::fs::rename(&final_name, &tmp).unwrap(); // the bytes are on disk under the temporary name only
    let h = start(dir.path());
    // Ask the host first: its thread opens the block store (and sweeps) before it answers any command.
    let r = h.kept_block_report().unwrap();
    assert!(!tmp.exists(), "the leftover temporary name is swept");
    assert_eq!(r.missing, vec![3], "{r:?}");
    assert_eq!(r.rewound_to, Some(2), "{r:?}");
    assert_eq!(h.tip().unwrap().unwrap().height, 2, "no unservable height is left");
    assert_eq!(h.apply_block_bytes(blocks[2].clone()).unwrap().height, 3);
    assert!(h.block_bytes_at(3).unwrap().is_some());
}

/// **Kill after the engine's commit, with the block file torn** (a final name on a file that is empty, or ends inside the header).
/// The restart reports the height as MISMATCHED, never serves it as the chain's block, and (Story 2.10) heals to the servable prefix.
#[test]
fn agc_2_6h_kill_after_the_engine_commit_with_the_block_file_torn_in_the_header_is_never_served() {
    for keep in [0usize, 1, 40] {
        let dir = tempfile::tempdir().unwrap();
        let blocks = chain_bytes(3);
        run_until(dir.path(), &blocks, 3);
        let torn = &blocks[2][..keep];
        KeptBlockStore::in_directory(KeptBlockStore::dir_in(dir.path())).unwrap().put(3, torn).unwrap();
        let h = start(dir.path());
        assert_eq!(h.tip().unwrap().unwrap().height, 2, "keep {keep}: the node is rewound to what it can serve");
        let r = h.kept_block_report().unwrap();
        assert_eq!(r.mismatched, vec![3], "keep {keep}: {r:?}");
        assert_eq!(r.rewound_to, Some(2), "keep {keep}: {r:?}");
        assert!(r.is_clean(), "keep {keep}: {r:?}");
        assert_eq!(h.block_bytes_at(3).unwrap(), None, "keep {keep}: a torn block is not served");
        assert_eq!(h.apply_block_bytes(blocks[2].clone()).unwrap().height, 3, "keep {keep}: and block 3 applies again");
    }
}

/// **Kill after the engine's commit, with the block file torn AFTER its header** (the header is intact, the body is damaged). This
/// is the case the store documents: the copy IS served (the header matches the chain index), and the REQUESTER's engine refuses
/// it, because the header commits to the body. Damage costs the requester one download, never a wrong chain.
#[test]
fn agc_2_6h_a_block_file_torn_after_its_header_is_refused_by_the_requester_not_adopted() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(3);
    run_until(dir.path(), &blocks, 3);
    let mut damaged = blocks[2].clone();
    let last = damaged.len() - 1;
    damaged[last] ^= 0xff;
    KeptBlockStore::in_directory(KeptBlockStore::dir_in(dir.path())).unwrap().put(3, &damaged).unwrap();
    let h = start(dir.path());
    let served = h.block_bytes_at(3).unwrap();
    // The documented contract (agc_block_store.rs): a copy whose HEADER is intact is served; its body is the requester's to refuse.
    let bytes = served.expect("a copy with an intact header is served");
    let requester_dir = tempfile::tempdir().unwrap();
    run_until(requester_dir.path(), &blocks, 2);
    let requester = start(requester_dir.path());
    assert!(requester.apply_block_bytes(bytes).is_err(), "a requester refuses a block whose body is damaged");
    assert!(requester.apply_block_bytes(damaged).is_err(), "the damaged block is refused whoever sends it");
    assert_eq!(requester.tip().unwrap().unwrap().height, 2, "and the requester's chain did not move");
    assert_eq!(requester.apply_block_bytes(blocks[2].clone()).unwrap().height, 3, "the intact block still applies");
}

/// **Neither store, both stores.** A node whose engine store is gone but whose block copies remain does NOT silently start a second
/// chain beside them: the genesis guard (DW-237) refuses, with its named error. A node whose engine holds a chain is not given a
/// second genesis either.
#[test]
fn agc_2_6h_the_two_stores_are_never_silently_both_or_neither() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(2);
    run_until(dir.path(), &blocks, 2);
    // Neither: the engine's store is lost, the copies are not.
    std::fs::remove_dir_all(dir.path().join("agc_state")).unwrap();
    let h = start(dir.path());
    assert_eq!(h.tip().unwrap(), None, "the engine has no chain");
    let e = h.apply_genesis().expect_err("a fresh genesis beside leftover block copies is refused");
    assert!(matches!(e, DriverError::Model(_)), "{e:?}");
    assert_eq!(h.tip().unwrap(), None, "and the refusal wrote nothing");
    // Both: an engine that has a chain refuses a second genesis.
    let dir2 = tempfile::tempdir().unwrap();
    run_until(dir2.path(), &blocks, 1);
    let h2 = start(dir2.path());
    let before = h2.tip().unwrap();
    assert!(h2.apply_genesis().is_err());
    assert_eq!(h2.tip().unwrap(), before);
}
