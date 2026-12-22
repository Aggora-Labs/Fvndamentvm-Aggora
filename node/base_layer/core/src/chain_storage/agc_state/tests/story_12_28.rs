// Copyright 2026. The AggoraCoin Project
//
// Story 12.28 (D-219; V12.17-2, V12.17-4): a runtime-poisoned chain state ends the node with exit code 115 (`DbInconsistentState`), after
// its sidecar is down; the first reason wins, and the exit code follows the reason. A panic inside the kept-block recovery (which runs
// after `start` has returned `Ok`) still fires the signal (M6).
use std::{sync::Arc, time::Duration};

use super::*;
use crate::chain_storage::{
    agc_block_store::{Failpoint, FailpointName},
    agc_selector::{agc_state_dir_in, ChainModelHost},
    agc_state::sidecar::poison_note_in,
    chain_model_driver::{ChainModelDriver, ChainModelFatal, FATAL_EXIT_CODE_DEFAULT, FATAL_EXIT_CODE_POISONED},
};

fn rules_true() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

/// Poisons a state on `dir` the way a failed rebuild does (a commit that fails and a rebuild that fails), with `fatal` installed first.
fn poison_by_failed_rebuild(dir: &std::path::Path, fatal: &Arc<ChainModelFatal>) {
    let mut s = reopen(dir);
    s.set_fatal_signal(fatal.clone());
    s.apply_genesis().unwrap();
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    let block = build(&mut s, Build::new(vec![payment(1, root)], 77));
    assert!(fatal.reason().is_none(), "a healthy state fires nothing");
    s.inject_fault_at(Some(0));
    s.hooks.fail_reload = true;
    let err = s.apply_block(&block).expect_err("the commit fails and so does the rebuild");
    assert!(matches!(err, AgcStateError::Poisoned(_)), "{err:?}");
}

/// **V12.17-2.** A runtime poison fires the fatal signal with 115, and only AFTER the sidecar is durable: a waiter woken by the signal
/// finds the sidecar already on disk. RED if `poison` fires no signal, fires 102, or fires before the sidecar is written.
#[test]
fn a_runtime_poison_exits_115_after_the_sidecar_is_durable() {
    let dir = tempfile::tempdir().unwrap();
    let fatal = Arc::new(ChainModelFatal::new());
    let waiter = {
        let fatal = fatal.clone();
        let path = dir.path().to_path_buf();
        std::thread::spawn(move || {
            let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
            let reason = rt.block_on(async { tokio::time::timeout(Duration::from_secs(20), fatal.wait()).await }).expect("the signal fires");
            (reason, poison_note_in(&path).unwrap())
        })
    };
    poison_by_failed_rebuild(dir.path(), &fatal);
    let (reason, note) = waiter.join().unwrap();
    assert!(note.is_some(), "the sidecar was already on disk when the signal woke the waiter");
    assert!(reason.contains("the rebuild from the store failed"), "{reason}");
    assert_eq!(fatal.exit_code(), Some(115));
    assert_eq!(FATAL_EXIT_CODE_POISONED, 115);
    assert_eq!(FATAL_EXIT_CODE_DEFAULT, 102);
}

/// **M4 (Vikram's `vikram_12_17_the_first_reason_wins`), and checklist rule 10.** The first fire wins, reason AND code, whichever of a stall
/// (102) and a poison (115) comes first; a state poisoned twice keeps its first reason.
#[test]
fn the_first_reason_wins() {
    let f = ChainModelFatal::new();
    f.fire("first");
    f.fire("second");
    f.fire_with_code("third", 115);
    assert_eq!((f.reason().as_deref(), f.exit_code()), (Some("first"), Some(102)));

    // A stall first, then a poison: 102 stays.
    let stall_first = Arc::new(ChainModelFatal::new());
    stall_first.fire("stalled");
    let mut s = state_true_for_12_28();
    s.set_fatal_signal(stall_first.clone());
    s.poison_for_test("poisoned later".into());
    assert_eq!((stall_first.reason().as_deref(), stall_first.exit_code()), (Some("stalled"), Some(102)));

    // A poison first, then a stall: 115 stays.
    let poison_first = Arc::new(ChainModelFatal::new());
    let mut s = state_true_for_12_28();
    s.set_fatal_signal(poison_first.clone());
    s.poison_for_test("poisoned first".into());
    s.poison_for_test("poisoned second".into());
    poison_first.fire("stalled later");
    assert_eq!(poison_first.exit_code(), Some(115));
    let reason = poison_first.reason().unwrap();
    assert!(reason.contains("poisoned first") && !reason.contains("second") && !reason.contains("stalled"), "{reason}");
}

fn state_true_for_12_28() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules_true(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// A state with no host installed fires nothing and still poisons (every other test's shape).
#[test]
fn a_state_with_no_signal_still_poisons_quietly() {
    let mut s = state_true_for_12_28();
    s.poison_for_test("no host".into());
    assert!(matches!(s.live(), Err(AgcStateError::Poisoned(_))));
}

/// Rule 8 and the host's wiring: a poison of the HOSTED state reaches the node's signal (the host installs it before any command), with
/// 115, and the sidecar is on disk. RED if the host does not call `set_fatal_signal`.
#[test]
fn a_hosted_state_that_is_poisoned_fires_the_hosts_signal_with_115() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let host = ChainModelHost::start(NET, rules_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    let fatal = ChainModelDriver::fatal_signal(&host).unwrap();
    host.poison_for_test("a hosted poison");
    let reason = rt.block_on(async { tokio::time::timeout(Duration::from_secs(5), fatal.wait()).await }).expect("fired");
    assert!(reason.contains("a hosted poison"), "{reason}");
    assert_eq!(fatal.exit_code(), Some(115));
    assert!(poison_note_in(agc_state_dir_in(dir.path())).unwrap().is_some(), "the sidecar is down");
}

/// **M6 (V12.17-4).** A panic INSIDE the kept-block recovery, which runs after `start` has returned `Ok`, fires the signal (the guard is
/// held from the thread's first line). RED if the `UnwindGuard` is taken only just before the command loop.
#[test]
fn a_panic_in_kept_block_recovery_exits_nonzero() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let host = ChainModelHost::start_with_failpoint(
        NET,
        rules_true(),
        dir.path(),
        LMDBConfig::default(),
        Failpoint::armed(FailpointName::InKeptBlockRecovery, 1),
        crate::proof_of_work::randomx_factory::RandomXFactory::default(),
    )
    .expect("start returns Ok before the recovery runs");
    let fatal = ChainModelDriver::fatal_signal(&host).unwrap();
    let reason = rt.block_on(async { tokio::time::timeout(Duration::from_secs(10), fatal.wait()).await }).expect("the panic in recovery fired the signal");
    assert!(reason.contains("agc-chain-model"), "{reason}");
    assert_ne!(fatal.exit_code().unwrap(), 0, "the exit is non-zero");
}
