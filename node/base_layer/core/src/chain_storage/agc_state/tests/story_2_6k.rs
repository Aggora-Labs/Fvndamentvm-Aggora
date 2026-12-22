// Copyright 2026. The AggoraCoin Project
//
// Story 2.6k (D-106): the kept-block store is crash-safe (DW-245), and the genesis has a driver-level guard (DW-237).
// DW-248 (a limit of ours is not the peer's fault) is tested beside the synchronizer (`dw_248_tests`) and in `story_2_6j`.
use super::*;
use crate::chain_storage::{
    agc_block_store::KeptBlockStore,
    agc_selector::{ChainModelHost, GenesisRefused},
    chain_model_driver::{ChainModelDriver, DriverError},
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

/// A host over `dir` holding genesis plus `n` blocks; dropped, so the next `start` is a restart.
fn populate(dir: &std::path::Path, n: u64) -> Vec<Vec<u8>> {
    let mut twin = AgcChainState::open_with(NET, rules_true(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx())
        .expect("open");
    twin.apply_genesis().expect("genesis");
    let blocks = extend(&mut twin, n, 10);
    let h = start(dir);
    h.apply_genesis().expect("genesis");
    let bytes: Vec<Vec<u8>> = blocks.iter().map(|b| b.to_bytes().unwrap()).collect();
    for b in &bytes {
        h.apply_block_bytes(b.clone()).expect("apply");
    }
    bytes
}

fn kept(dir: &std::path::Path) -> KeptBlockStore {
    KeptBlockStore::in_directory(KeptBlockStore::dir_in(dir)).unwrap()
}

#[test]
fn agc_2_6k_a_clean_restart_reports_clean() {
    let dir = tempfile::tempdir().unwrap();
    populate(dir.path(), 3);
    let r = start(dir.path()).kept_block_report().unwrap();
    assert!(r.is_clean(), "{r:?}");
    assert_eq!(r.checked, 3);
}

#[test]
fn agc_2_6k_a_torn_kept_block_is_reported_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    populate(dir.path(), 3);
    kept(dir.path()).put(2, b"").unwrap();
    let h = start(dir.path());
    let r = h.kept_block_report().unwrap();
    assert_eq!(r.mismatched, vec![2], "{r:?}");
    // Story 2.10 (D-115): reported AND healed. The engine is rewound to height 1, the last height with a good copy.
    assert_eq!(r.rewound_to, Some(1), "{r:?}");
    assert!(r.is_clean() && r.unservable().is_empty(), "{r:?}");
    assert_eq!(h.tip().unwrap().unwrap().height, 1);
    assert_eq!(h.block_bytes_at(2).unwrap(), None, "and it is not served around");
}

#[test]
fn agc_2_6k_a_missing_kept_block_is_reported_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    populate(dir.path(), 3);
    std::fs::remove_file(KeptBlockStore::dir_in(dir.path()).join(format!("{:020}.agcblock", 1))).unwrap();
    let h = start(dir.path());
    let r = h.kept_block_report().unwrap();
    assert_eq!(r.missing, vec![1], "{r:?}");
    // Story 2.10: healed to the genesis, the last height that needs no copy.
    assert!(r.mismatched.is_empty() && r.is_clean() && r.rewound_to == Some(0), "{r:?}");
    assert_eq!(h.tip().unwrap().unwrap().height, 0);
}

#[test]
fn agc_2_6k_a_kept_block_with_the_wrong_hash_is_reported_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let bytes = populate(dir.path(), 3);
    kept(dir.path()).put(3, &bytes[0]).unwrap();
    let h = start(dir.path());
    let r = h.kept_block_report().unwrap();
    assert_eq!(r.mismatched, vec![3], "{r:?}");
    assert!(r.is_clean() && r.rewound_to == Some(2), "{r:?}");
    assert_eq!(h.tip().unwrap().unwrap().height, 2);
}

#[test]
fn agc_2_6k_a_crash_leftover_tmp_does_not_survive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    populate(dir.path(), 2);
    let tmp = KeptBlockStore::dir_in(dir.path()).join(format!("{:020}.tmp", 3));
    std::fs::write(&tmp, b"half").unwrap();
    let r = start(dir.path()).kept_block_report().unwrap();
    assert!(!tmp.exists());
    assert!(r.is_clean(), "{r:?}");
}

fn refusal_of(e: DriverError) -> String {
    match e {
        DriverError::Model(m) => m.downcast_ref::<GenesisRefused>().map(|g| format!("{g:?}")).unwrap_or_else(|| format!("other: {m}")),
        other => format!("not a model refusal: {other}"),
    }
}

#[test]
fn agc_2_6k_apply_genesis_refuses_a_second_call() {
    let dir = tempfile::tempdir().unwrap();
    let h = start(dir.path());
    h.apply_genesis().expect("the first");
    let before = h.tip().unwrap();
    assert_eq!(refusal_of(h.apply_genesis().unwrap_err()), "SecondCall");
    assert_eq!(h.tip().unwrap(), before, "and nothing changed");
}

#[test]
fn agc_2_6k_apply_genesis_refuses_a_non_empty_chain_state() {
    let dir = tempfile::tempdir().unwrap();
    populate(dir.path(), 1);
    // A restart: a fresh host (no memory of an earlier call) over a store that already has a tip.
    let h = start(dir.path());
    assert_eq!(refusal_of(h.apply_genesis().unwrap_err()), "StateNotEmpty");
}

#[test]
fn agc_2_6k_apply_genesis_refuses_a_non_empty_block_store() {
    let dir = tempfile::tempdir().unwrap();
    kept(dir.path()).put(5, b"somebody's block").unwrap();
    let h = start(dir.path());
    assert_eq!(h.tip().unwrap(), None, "the chain state is empty");
    assert_eq!(refusal_of(h.apply_genesis().unwrap_err()), "StoreNotEmpty");
    assert_eq!(h.tip().unwrap(), None, "a refusal writes nothing");
}
