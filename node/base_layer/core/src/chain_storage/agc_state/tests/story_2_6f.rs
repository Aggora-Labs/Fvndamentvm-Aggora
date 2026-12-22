// Copyright 2026. The AggoraCoin Project
//
// Story 2.6f (D-101): the tests of **driving the AGC engine from `BlockchainDatabase`** through the driver trait. Names start
// `agc_driver_` (so `cargo test -p tari_core agc_driver` selects them), except the two difficulty tests, which belong to the
// `agc_state_target_for_` family (DW-229).
//
// Every test that drives the engine does so with the flag TRUE (`rules_flag_true`): the host tests through the real
// `ChainModelHost` over LMDB, the reorg-path tests on an engine opened with the flag-true rules. The blocks are built in the test
// by a twin engine (coinbase-only where the real payment validator is behind the door). No peer, no wire, no sync (Story 2.6j).
use std::{sync::Arc, time::Duration};

use super::*;
use crate::{
    chain_storage::{
        agc_selector::{ChainModel, ChainModelError, ChainModelHost},
        chain_model_driver::{ChainModelDriver, ChainModelStatus, DrivenReorg, DriverError, DriverHealth},
    },
};

fn rules_flag_true() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET)
        .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
        .build()
        .expect("rules")
}

/// An in-memory engine opened with the flag-TRUE rules and its genesis applied: the twin that builds blocks, and the engine the
/// reorg-path tests drive.
fn state_true() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules_flag_true(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx())
        .expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn bytes_of(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| b.to_bytes().expect("bytes")).collect()
}

/// Two flag-true engines sharing their first `common` blocks.
fn two_states_true(common: u64) -> (AgcChainState<ModelCheck>, AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let mut x = state_true();
    let blocks = extend(&mut x, common, 10);
    let mut y = state_true();
    for b in &blocks {
        y.apply_block(b).unwrap();
    }
    (x, y, blocks)
}

/// A `ChainModelHandle` holding a real `ChainModelHost` (flag TRUE, LMDB in a temp dir), genesis applied through the handle.
/// (Story 2.14: it was built beside a `BlockchainDatabase`; the AGC host needs none.)
fn driven_db(dir: &std::path::Path) -> crate::chain_storage::chain_model_driver::ChainModelHandle {
    let cm = crate::chain_storage::chain_model_driver::ChainModelHandle::default();
    let host = ChainModelHost::start(NET, rules_flag_true(), dir, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).expect("start");
    cm.set(Arc::new(host));
    cm.apply_genesis().expect("genesis through the slot");
    cm
}

/// The names in `dir`, sorted: the on-disk form of "the model's environment is the only one written" (Story 2.14).
fn names_in(dir: &std::path::Path) -> Vec<std::ffi::OsString> {
    let mut v: Vec<_> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name()).collect();
    v.sort();
    v
}

fn as_state_error(e: &DriverError) -> &AgcStateError {
    e.model_error().and_then(|m| m.downcast_ref::<AgcStateError>()).expect("the model's own AgcStateError, whole")
}

// ---- apply -------------------------------------------------------------------------------------------------------------

/// **Apply.** A block's bytes entered through `BlockchainDatabase` come back as the engine's own `AppliedBlock`, field for field,
/// and its refusal comes back as the engine's own error, not a paraphrase. The LEGACY database is neither read nor written.
#[test]
fn agc_driver_apply_through_the_slot_returns_the_engines_outcome_whole_and_leaves_the_legacy_db_alone() {
    let mut twin = state_true();
    let genesis_twin_tip = twin.tip().unwrap().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let cm = driven_db(dir.path());
    assert_eq!(cm.tip().unwrap().unwrap().hash, genesis_twin_tip.hash, "same genesis as the twin");

    for i in 0..4 {
        let block = build(&mut twin, Build::new(Vec::new(), 10 + i));
        let want = twin.apply_block(&block).unwrap();
        let got = cm.apply_block_bytes(block.to_bytes().unwrap()).expect("a valid block");
        assert_eq!(
            (got.height, got.hash, got.note_root, got.leaves_appended, got.coinbase_amount, got.width_penalty, got.writes),
            (want.height, want.hash, want.note_root, want.leaves_appended, want.coinbase_amount, want.width_penalty, want.writes),
            "block {i}: the engine's outcome, field for field"
        );
    }
    let tip = cm.tip().unwrap().unwrap();
    assert_eq!((tip.height, tip.hash), (4, twin.tip().unwrap().unwrap().hash));

    // A block that does not build on the tip: refused, and the refusal is the engine's own error, not text of ours.
    let stale = {
        let mut other = state_true();
        extend(&mut other, 1, 99).remove(0)
    };
    let err = cm.apply_block_bytes(stale.to_bytes().unwrap()).expect_err("a block that does not build on the tip");
    let direct = twin.apply_block_bytes(&stale.to_bytes().unwrap()); // the twin sits at the same tip as the host
    assert_eq!(
        as_state_error(&err).to_string(),
        direct.expect_err("the engine refuses it too").to_string(),
        "the same refusal, whole"
    );
    // Garbage is the engine's decode error, whole.
    let err = cm.apply_block_bytes(vec![1, 2, 3]).expect_err("garbage");
    assert!(matches!(as_state_error(&err), AgcStateError::Block(_)), "{err:?}");

    // The model's environment is the only one written (authority statement): the data dir holds only the host's own directories.
    let mut own = vec![
        crate::chain_storage::agc_selector::agc_state_dir_in(dir.path()).file_name().unwrap().to_owned(),
        crate::chain_storage::agc_block_store::KeptBlockStore::dir_in(dir.path()).file_name().unwrap().to_owned(),
    ];
    own.sort();
    assert_eq!(names_in(dir.path()), own, "nothing but the model's own agc_state and agc_blocks was written");
}

/// **Slot empty.** The slot is empty; every entry point says so and does nothing; the status is "no other model". (Story 2.14:
/// this asserted the legacy database was unchanged; no legacy database is built now. Story 2.6u: the flag-false `start` half is
/// deleted with the flag. The name is kept so the test count and filters are unchanged.)
#[test]
fn agc_driver_with_the_slot_empty_every_entry_point_says_so_and_the_legacy_db_is_untouched() {
    let cm = crate::chain_storage::chain_model_driver::ChainModelHandle::default();
    assert!(!cm.is_set());
    assert!(matches!(cm.apply_block_bytes(vec![0]), Err(DriverError::NoChainModel)));
    assert!(matches!(cm.apply_genesis(), Err(DriverError::NoChainModel)));
    assert!(matches!(cm.choose_fork_bytes(0, vec![]), Err(DriverError::NoChainModel)));
    assert!(matches!(cm.reorg_or_restore_bytes(0, vec![], vec![]), Err(DriverError::NoChainModel)));
    assert!(matches!(cm.tip(), Err(DriverError::NoChainModel)));
    assert_eq!(cm.status(), ChainModelStatus::NoChainModel);
    assert!(!cm.status().is_unhealthy());
}

// ---- fork choice and reorg through the slot ---------------------------------------------------------------------------

/// **Fork choice and reorg, through the slot, with the ONE comparer.** A strictly heavier branch is chosen and switched to; an
/// equally heavy one is refused by the engine's own `NotHeavier`; a branch refused after the rewind restores the old chain.
#[test]
fn agc_driver_fork_choice_and_reorg_go_through_the_slot_and_the_one_comparer() {
    let (mut x, mut y, common) = two_states_true(3);
    let branch_a = extend(&mut x, 2, 100); // the node's chain: heights 4, 5
    let branch_b = extend(&mut y, 3, 200); // the rival: heights 4, 5, 6 (strictly more work)
    let weak = {
        let mut z = state_true();
        for b in &common {
            z.apply_block(b).unwrap();
        }
        extend(&mut z, 2, 300) // equal work to A
    };
    // A rival whose LAST block is refused at apply (a wrong note_root under a valid proof of work).
    let bad = {
        let mut z = state_true();
        for b in &common {
            z.apply_block(b).unwrap();
        }
        let mut v = extend(&mut z, 2, 400);
        v.push(build(&mut z, Build { note_root: Some(small(777)), ..Build::new(Vec::new(), 402) }));
        v
    };

    let dir = tempfile::tempdir().unwrap();
    let cm = driven_db(dir.path());
    for b in common.iter().chain(branch_a.iter()) {
        cm.apply_block_bytes(b.to_bytes().unwrap()).expect("the node's own chain");
    }
    let before = cm.tip().unwrap().unwrap();
    assert_eq!(before.height, 5);

    // Fork choice alone writes nothing, and says the heavier branch is heavier.
    let choice = cm.choose_fork_bytes(3, bytes_of(&branch_b)).expect("B is stronger");
    assert_eq!((choice.fork_height, choice.branch_len), (3, 3));
    assert!(choice.replacing_work > choice.replaced_work);
    assert_eq!(cm.tip().unwrap().unwrap(), before, "fork choice wrote nothing");
    // An equally heavy branch is the engine's own NotHeavier.
    let err = cm.choose_fork_bytes(3, bytes_of(&weak)).expect_err("equal work");
    assert!(matches!(as_state_error(&err), AgcStateError::NotHeavier { .. }), "{err:?}");
    assert_eq!(cm.tip().unwrap().unwrap(), before);

    // A branch refused after the rewind: the old chain is back, tip and all, and the node can carry on.
    match cm.reorg_or_restore_bytes(3, bytes_of(&bad), bytes_of(&branch_a)).expect("an outcome") {
        DrivenReorg::Refused { cause, restored } => {
            assert!(restored, "the rewind had happened, so the old branch was put back");
            assert!(matches!(as_state_error(&cause), AgcStateError::NoteRootMismatch { .. }), "{cause:?}");
        },
        other => panic!("the bad branch must be refused: {other:?}"),
    }
    assert_eq!(cm.tip().unwrap().unwrap(), before, "restored to the old tip");

    // The good branch switches, and the result is the twin's.
    match cm.reorg_or_restore_bytes(3, bytes_of(&branch_b), bytes_of(&branch_a)).expect("an outcome") {
        DrivenReorg::Switched(applied) => assert_eq!(applied.len(), 3),
        other => panic!("B is heavier: {other:?}"),
    }
    let tip = cm.tip().unwrap().unwrap();
    assert_eq!((tip.height, tip.hash), (6, y.tip().unwrap().unwrap().hash));
}

// ---- the health door (DW-228) -----------------------------------------------------------------------------------------

/// The first caller of `health()` is `ChainModelHandle::status`; it reports a healthy engine, a stuck engine and a
/// poisoned one as such.
#[test]
fn agc_driver_the_status_reports_healthy_stuck_and_poisoned() {
    let dir = tempfile::tempdir().unwrap();
    let cm = driven_db(dir.path());
    assert_eq!(cm.status(), ChainModelStatus::Healthy);

    let dir = tempfile::tempdir().unwrap();
    let (r, d) = (rules_flag_true(), dir.path().to_path_buf());
    let host = ChainModelHost::start_with(dir.path().join("agc_state"), move || {
        let mut m = ChainModel::select(NET, r, &d, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())?;
        {
            let ChainModel::Agc(s) = &mut m;
            s.mark_stuck_for_test(crate::chain_storage::agc_state::StuckReport {
                tip_height: 9,
                fork_height: 3,
                branch_len: 8,
                floor: 0,
                reason: "rewind too deep".into(),
                refusals: 1,
                branch_work: 77,
                branch_tip_height: 11,
                branch_tip_hash: [1; 32],
                fork_hash: [2; 32],
            });
        }
        Ok(m)
    })
    .unwrap();
    let cm = crate::chain_storage::chain_model_driver::ChainModelHandle::default();
    cm.set(Arc::new(host));
    assert!(matches!(cm.status(), ChainModelStatus::Stuck(ref s) if s.contains("rewind too deep")), "{:?}", cm.status());
    assert!(cm.status().is_unhealthy());
}

/// **DW-228 (a).** `health()` PANICS on the host thread. The first caller still reports UNHEALTHY, never healthy, on that call
/// and on every call after (the thread is gone), and every driving verb reports the engine unavailable, not a store failure.
#[test]
fn agc_driver_a_health_that_panics_on_the_host_thread_reads_as_unhealthy_never_healthy() {
    let dir = tempfile::tempdir().unwrap();
    let (r, d) = (rules_flag_true(), dir.path().to_path_buf());
    let host = ChainModelHost::start_with(dir.path().join("agc_state"), move || {
        let mut m = ChainModel::select(NET, r, &d, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())?;
        {
            let ChainModel::Agc(s) = &mut m;
            s.hooks.panic_on_health = true;
        }
        Ok(m)
    })
    .unwrap();
    let cm = crate::chain_storage::chain_model_driver::ChainModelHandle::default();
    cm.set(Arc::new(host));

    let first = cm.status();
    assert!(matches!(first, ChainModelStatus::Unavailable(_)), "the panicking health must read as unavailable: {first:?}");
    assert!(first.is_unhealthy());
    let second = cm.status();
    assert!(matches!(second, ChainModelStatus::Unavailable(_)), "and so must the next call, the thread being gone: {second:?}");
    assert!(
        matches!(cm.tip(), Err(DriverError::Unavailable(_))),
        "a dead engine is Unavailable, not a store failure with an empty path"
    );
}

/// **DW-228 (d).** A Health request queued behind a long command returns after its timeout instead of wedging its caller; repeated
/// polls while it is still queued do NOT queue more (they return busy at once: Story 2.17); and it answers once the thread is free.
/// The margins are wide on purpose: the thread is busy for 3 s, the timeout is 100 ms, and the bound asserted is 2 s.
#[test]
fn agc_driver_a_health_request_behind_a_long_command_times_out_instead_of_wedging() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = ChainModelHost::start(NET, rules_flag_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    host.set_health_timeout_for_test(Duration::from_millis(100));
    let busy = host.occupy_for_test(Duration::from_secs(3));
    let started = std::time::Instant::now();
    let err = host.health().expect_err("the thread is busy");
    assert!(matches!(err, ChainModelError::Unavailable(_)), "{err:?}");
    assert!(started.elapsed() < Duration::from_secs(2), "it returned at its timeout, not when the long command ended");
    assert!(host.health_in_flight_for_test(), "the timed-out request is still queued");
    // Repeated polls coalesce: none queues another, each returns at once.
    let again = std::time::Instant::now();
    for _ in 0..50 {
        assert!(matches!(ChainModelDriver::health(&host), Err(DriverError::Unavailable(ref w)) if w.starts_with(crate::chain_storage::chain_model_driver::HEALTH_BUSY_PREFIX)), "Story 2.17: busy");
    }
    assert!(again.elapsed() < Duration::from_secs(2), "50 polls did not each wait out a timeout");
    busy.recv().unwrap();
    // The one queued Health is served now (clearing the flag); then the host answers normally.
    let mut healthy = None;
    for _ in 0..100 {
        if let Ok(h) = ChainModelDriver::health(&host) {
            healthy = Some(h);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(healthy, Some(DriverHealth::Healthy), "free again: it answers");
    assert!(!host.health_in_flight_for_test());
}

/// **DW-228.** The host thread dies serving a long command while a Health request is queued behind it: that request is never
/// answered, so its in-flight flag is never cleared by the thread. The next poll must say the engine is GONE, not that a request
/// is "queued behind a long command" for ever.
#[test]
fn agc_driver_a_thread_that_dies_with_a_health_queued_reads_as_gone_not_busy() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = ChainModelHost::start(NET, rules_flag_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    host.set_health_timeout_for_test(Duration::from_millis(100));
    let busy = host.occupy_for_test(Duration::from_millis(500));
    host.panic_for_test();
    let err = host.health().expect_err("queued behind the sleep and the panic");
    assert!(matches!(err, ChainModelError::Unavailable(_)), "{err:?}");
    assert!(host.health_in_flight_for_test(), "the timed-out request is still queued");
    busy.recv().unwrap();
    for _ in 0..200 {
        if host.thread_finished_for_test() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(host.thread_finished_for_test(), "the panic ended the host thread");
    let err = host.health().expect_err("the thread is gone");
    assert!(err.to_string().contains("gone"), "a dead thread is gone, not busy: {err}");
    assert!(matches!(ChainModelDriver::health(&host), Err(DriverError::Unavailable(_))), "gone stays Unavailable (Story 2.17)");
}

/// **Story 2.17 (DW-330).** Through the real host: while another caller's Health is in flight on a LIVE thread, `try_status` says
/// BUSY (`Err`), never a status; once the thread serves it, the same call returns the engine's real answer. `status` still reads the
/// busy case as `Unavailable` (never Healthy). A DEAD thread is `Ok(Unavailable)` at once, not busy.
#[test]
fn agc_driver_try_status_tells_busy_from_gone() {
    let dir = tempfile::tempdir().unwrap();
    let mut host = ChainModelHost::start(NET, rules_flag_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    host.set_health_timeout_for_test(Duration::from_millis(100));
    let busy = host.occupy_for_test(Duration::from_millis(800));
    let _ = host.health().expect_err("the first Health times out behind the long command and stays queued");
    let cm = crate::chain_storage::chain_model_driver::ChainModelHandle::default();
    cm.set(Arc::new(host));
    assert!(cm.try_status().is_err(), "another Health is in flight on a live thread: busy");
    assert!(matches!(cm.status(), ChainModelStatus::Unavailable(_)), "and `status` never reads busy as healthy");
    busy.recv().unwrap();
    let mut answer = None;
    for _ in 0..200 {
        if let Ok(s) = cm.try_status() {
            answer = Some(s);
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(answer, Some(ChainModelStatus::Healthy), "free again: its own, real answer");

    let dir = tempfile::tempdir().unwrap();
    let mut host = ChainModelHost::start(NET, rules_flag_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    host.set_health_timeout_for_test(Duration::from_millis(100));
    let sleeping = host.occupy_for_test(Duration::from_millis(300));
    host.panic_for_test();
    let _ = host.health().expect_err("queued behind the sleep and the panic");
    sleeping.recv().unwrap();
    for _ in 0..200 {
        if host.thread_finished_for_test() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(host.thread_finished_for_test(), "the panic ended the host thread");
    let cm = crate::chain_storage::chain_model_driver::ChainModelHandle::default();
    cm.set(Arc::new(host));
    match cm.try_status() {
        Ok(ChainModelStatus::Unavailable(why)) => assert!(why.contains("gone"), "{why}"),
        other => panic!("a dead thread is gone at once, not busy: {other:?}"),
    }
}

// ---- Story 2.7's D-57 re-verifications, ON THE REORG PATH --------------------------------------------------------------

/// A crediting block on top of `s`, applied.
fn credit(s: &mut AgcChainState<ModelCheck>, specs: &[(u64, u32, u64)], key: u64) -> AgcBlock {
    apply_owing(s, specs, key)
}

/// **D-57 (3 and the money): demurrage crediting neither doubles nor vanishes across a reorg**, driven through the byte-level
/// `reorg_or_restore` with the REAL comparer, on an engine opened with the flag TRUE. City 5 loses branch A's credits, city 6 is
/// credited by B only (not 200 + 5), city 7 is credited by B. Every table equals a fresh build of branch B.
#[test]
fn agc_driver_a_reorg_through_the_byte_door_replaces_the_credits_and_neither_doubles_nor_loses_them() {
    let (mut x, mut y, _) = two_states_true(3);
    let a1 = credit(&mut x, &[(1, 5, 100), (2, 6, 200)], 100);
    let a2 = credit(&mut x, &[(3, 5, 1_000)], 101);
    let root_y = root_now(&y);
    let b1 = build(&mut y, Build::new(vec![owing(10, root_y, 6, 5), owing(11, root_y, 7, 6)], 200));
    y.apply_block(&b1).unwrap();
    let b2 = credit(&mut y, &[(12, 7, 4)], 201);
    let b3 = extend(&mut y, 1, 202).remove(0);
    let branch_b = vec![b1, b2, b3];
    assert_eq!(counters_of(&x, &[5, 6, 7]), vec![1_100, 200, 0]);

    let outcome = x.reorg_or_restore_bytes(3, &bytes_of(&branch_b), &bytes_of(&[a1, a2])).expect("an outcome");
    assert!(matches!(outcome, ReorgOutcome::Switched(ref a) if a.len() == 3), "{outcome:?}");
    assert_eq!(counters_of(&x, &[5, 6, 7]), vec![0, 5, 10], "5 lost A's credits; 6 holds B's 5 (not 205); 7 holds B's 6 + 4");
    assert_same_rows(&city_rows(&x), &city_rows(&y), "the city tables against a fresh build of branch B");
    assert_same_rows(&x.snapshot().unwrap(), &y.snapshot().unwrap(), "and every other table");
}

/// **D-57 (3), the refusal half:** a new branch whose last block is refused leaves the OLD chain's credits exactly as they were,
/// byte for byte (nothing doubled by the re-apply, nothing lost by the rewind).
#[test]
fn agc_driver_a_refused_reorg_restores_the_old_credits_byte_for_byte() {
    let (mut x, mut y, _) = two_states_true(3);
    let a1 = credit(&mut x, &[(1, 5, 100), (2, 6, 200)], 100);
    let a2 = credit(&mut x, &[(3, 5, 1_000)], 101);
    let pre = x.snapshot().unwrap();
    let root_y = root_now(&y);
    let b1 = build(&mut y, Build::new(vec![owing(10, root_y, 6, 5)], 200));
    y.apply_block(&b1).unwrap();
    let b2 = credit(&mut y, &[(12, 7, 4)], 201);
    let bad = build(&mut y, Build { note_root: Some(small(9)), ..Build::new(Vec::new(), 202) });
    let outcome = x.reorg_or_restore_bytes(3, &bytes_of(&[b1, b2, bad]), &bytes_of(&[a1, a2])).expect("an outcome");
    assert!(matches!(outcome, ReorgOutcome::Refused { restored: true, .. }), "{outcome:?}");
    assert_eq!(counters_of(&x, &[5, 6, 7]), vec![1_100, 200, 0]);
    assert_same_rows(&x.snapshot().unwrap(), &pre, "the whole store after a refused-and-restored reorg");
}

/// **D-57 (1), §5.2z, ON THE REORG PATH: counter writes sit inside the block's one atomic batch.** A fault at EVERY write index of
/// the first CREDITING block of the new branch (the first apply after the rewind) leaves either the restored old chain (every
/// table and every counter exactly as before) and never a counter ahead of or behind the chain index; with no fault the reorg
/// completes to the fresh build.
#[test]
fn agc_driver_a_fault_at_every_write_of_the_first_crediting_block_after_a_reorgs_rewind_leaves_the_old_chain() {
    let (mut x, mut y, common) = two_states_true(3);
    let a1 = credit(&mut x, &[(1, 5, 100), (2, 6, 200)], 100);
    let a2 = credit(&mut x, &[(3, 5, 1_000)], 101);
    let old = vec![a1, a2];
    let pre = x.snapshot().unwrap();
    let root_y = root_now(&y);
    let b1 = build(&mut y, Build::new(vec![owing(10, root_y, 6, 5), owing(11, root_y, 7, 6)], 200));
    let n = {
        let mut twin = state_true();
        for b in &common {
            twin.apply_block(b).unwrap();
        }
        twin.apply_block(&b1).unwrap().writes
    };
    y.apply_block(&b1).unwrap();
    let b2 = extend(&mut y, 1, 201).remove(0);
    let b3 = extend(&mut y, 1, 202).remove(0);
    let branch_b = vec![b1, b2, b3];
    let depth = old.len();
    for i in 0..=n {
        // The rewind is `depth` batches; the next batch is the first apply of the new branch: the crediting block.
        x.inject_fault_in_batch(depth, Some(i));
        let outcome = x.reorg_or_restore_bytes(3, &bytes_of(&branch_b), &bytes_of(&old));
        assert!(matches!(outcome, Ok(ReorgOutcome::Refused { restored: true, .. })), "write {i}: {outcome:?}");
        assert_eq!(counters_of(&x, &[5, 6, 7]), vec![1_100, 200, 0], "write {i} moved a counter");
        assert_eq!(x.cities().unwrap().tip_height(), x.tip_height().unwrap(), "write {i}: counters and chain at one height");
        assert_same_rows(&x.snapshot().unwrap(), &pre, &format!("a fault at write {i} left the store between"));
    }
    let outcome = x.reorg_or_restore_bytes(3, &bytes_of(&branch_b), &bytes_of(&old)).expect("no fault: completes");
    assert!(matches!(outcome, ReorgOutcome::Switched(_)), "{outcome:?}");
    assert_same_rows(&x.snapshot().unwrap(), &y.snapshot().unwrap(), "with no fault the reorg completes to the fresh build");
}

/// The byte door is bounded BEFORE it decodes (I-10): a branch longer than `MAX_BRANCH_LEN`, and a block over the byte cap, are
/// refused from their lengths alone, and a branch that does not decode is the engine's own decode error.
#[test]
fn agc_driver_the_byte_door_is_bounded_before_it_decodes() {
    let mut x = started(ModelCheck::default());
    extend(&mut x, 3, 10);
    let too_long: Vec<Vec<u8>> = vec![vec![0u8]; MAX_BRANCH_LEN as usize + 1];
    assert!(matches!(x.choose_fork_bytes(0, &too_long), Err(AgcStateError::BranchTooLong { .. })));
    assert!(matches!(x.reorg_or_restore_bytes(0, &too_long, &[]), Err(AgcStateError::BranchTooLong { .. })));
    assert!(matches!(x.choose_fork_bytes(0, &[vec![1, 2, 3]]), Err(AgcStateError::Block(_))));
    let before = fingerprint(&x);
    assert!(matches!(x.reorg_or_restore_bytes(0, &[vec![1, 2, 3]], &[]), Err(AgcStateError::Block(_))), "refused by the decode");
    assert_eq!(fingerprint(&x), before, "a branch that does not decode writes nothing");
    // A block over the byte CEILING (the one cap no block of any parent can exceed, Story 12.3) is refused from its length, before the
    // decoder sees it (zeros would fail the decode too, so a missing cap check shows up as `Block(_)` here), on both sides of a reorg.
    let ceiling = phase1_math::BLOCK_CEILING_BYTES;
    let over = vec![vec![0u8; usize::try_from(ceiling + 1).unwrap()]];
    assert!(matches!(x.choose_fork_bytes(0, &over), Err(AgcStateError::OverTheByteCap { .. })));
    assert!(matches!(x.reorg_or_restore_bytes(0, &over, &[]), Err(AgcStateError::OverTheByteCap { .. })));
    assert!(matches!(x.reorg_or_restore_bytes(0, &[], &over), Err(AgcStateError::OverTheByteCap { .. })));
    assert_eq!(fingerprint(&x), before, "a branch over the byte cap writes nothing");
}

/// **Story 12.3 (`map-consensus.md` §0 #3), the surge scenario:** the byte door measures a block against the loosest cap any block could
/// have, not against OUR tip's. A block over `max_block_bytes` as of our tip but within the ceiling is NOT refused by the door (consensus
/// holds it to the cap of ITS parent, in the apply); it reaches the decoder, which is what refuses these zeros. Before this story the door
/// answered `OverTheByteCap` here, which the synchronizer blamed on the peer.
#[test]
fn byte_door_a_block_over_our_tips_cap_but_within_the_ceiling_is_left_to_its_parents_cap() {
    let mut x = started(ModelCheck::default());
    extend(&mut x, 3, 10);
    let max = x.widths().unwrap().max_block_bytes().unwrap();
    assert!(max < phase1_math::BLOCK_CEILING_BYTES, "the premise: our tip's cap is below the ceiling");
    let over_ours = vec![vec![0u8; usize::try_from(max + 1).unwrap()]];
    let before = fingerprint(&x);
    for outcome in [
        x.choose_fork_bytes(0, &over_ours).map(|_| ()),
        x.reorg_or_restore_bytes(0, &over_ours, &[]).map(|_| ()),
        x.reorg_or_restore_bytes(0, &[], &over_ours).map(|_| ()),
    ] {
        assert!(!matches!(outcome, Err(AgcStateError::OverTheByteCap { .. })), "the door must not apply OUR tip's cap: {outcome:?}");
    }
    assert!(matches!(x.check_headers_bytes(0, &over_ours), Err(e) if !matches!(e, AgcStateError::OverTheByteCap { .. })));
    assert_eq!(fingerprint(&x), before);
}

/// **Story 12.3 (`map-consensus.md` §0 #5):** a branch whose first block IS our block at `fork + 1` is refused by one hash comparison, before
/// any header is proved and before any rewind, on all three routes that take a branch.
#[test]
fn identical_prefix_our_own_history_offered_back_is_refused_before_any_rewind() {
    let mut x = started(ModelCheck::default());
    let blocks = extend(&mut x, 4, 10);
    let before = fingerprint(&x);
    // our blocks 2..=4 offered as a branch from fork 1: their first is our block at height 2
    let branch = bytes_of(&blocks[1..]);
    assert!(matches!(x.choose_fork_bytes(1, &branch), Err(AgcStateError::IdenticalPrefix { fork: 1, height: 2 })));
    assert!(matches!(x.choose_fork(1, &blocks[1..]), Err(AgcStateError::IdenticalPrefix { fork: 1, height: 2 })));
    let old = bytes_of(&blocks[1..]);
    assert!(matches!(x.reorg_or_restore_bytes(1, &branch, &old), Err(AgcStateError::IdenticalPrefix { .. })));
    let headers: Vec<Vec<u8>> = blocks[1..].iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect();
    assert!(matches!(x.check_headers_bytes(1, &headers), Err(AgcStateError::IdenticalPrefix { .. })));
    assert_eq!(fingerprint(&x), before, "nothing was rewound or written");
    assert_eq!(AgcStateError::IdenticalPrefix { fork: 1, height: 2 }.disposition(), Disposition::RefusesRewindOrReorg);
}

// ---- DW-229: the difficulty differential, on a FORK BRANCH ------------------------------------------------------------

/// **DW-229 (b), the fork-branch half.** `target_for(parent, fork, branch)` with a NON-EMPTY branch is compared with the legacy
/// walk over a header chain that really forks, at EVERY height of the branch, for a fork deep enough that the window is full
/// (so the branch pushes samples out of the window) and for one shallow enough that it is not. A mismatch is a chain split.
#[test]
fn agc_state_target_for_equals_the_legacy_difficulty_walk_on_a_fork_branch() {
    use std::collections::HashMap;

    use tari_common_types::types::{FixedHash, HashOutput};
    use tari_node_components::blocks::{BlockHeader, BlockHeaderAccumulatedData, ChainHeader};

    use crate::chain_storage::legacy_difficulty_walk::{target_difficulty_for_next_block, ChainHeaderSource};
    use crate::chain_storage::ChainStorageError;

    struct MemoryChain(HashMap<HashOutput, ChainHeader>);
    impl ChainHeaderSource for MemoryChain {
        fn fetch_chain_header(&self, hash: &HashOutput) -> Result<ChainHeader, ChainStorageError> {
            self.0
                .get(hash)
                .cloned()
                .ok_or_else(|| ChainStorageError::UnexpectedResult(format!("no header for {hash}")))
        }
    }

    let rules = rules_unclamped();
    let capacity = rules.consensus_constants(1).difficulty_block_window() as usize + 1;
    let branch_len = capacity as u64 + 6; // the branch alone fills the window
    // Shallow, full, and the three forks where the shared prefix alone just under-fills, exactly fills and just over-fills it.
    let cap = capacity as u64;
    for fork in [5u64, cap - 1, cap, cap + 1, cap + 9] {
        let base: Vec<(u64, u64, u64)> = synthetic(fork).into_iter().map(|(t, target, _)| (t, target, target)).collect();
        let s = seeded_state(rules.clone(), &base);
        // The branch: other timestamps and other targets than the abandoned chain's would have had.
        // At 60 s (Story 19.13): about 49 s a block, under the abandoned chain's 60 s (it was 97 s under 120 s).
        let branch: Vec<WindowSample> = (1..=branch_len)
            .map(|k| {
                let timestamp = 1_000_000 + fork * 60 + k * 49 + (k * 53 % 31) * 5 / 2;
                let target = 130_000 + (k * 6_007) % 70_000;
                WindowSample { timestamp, target, adjusted: target }
            })
            .collect();

        // The legacy chain: the AGC genesis record, the shared prefix, then the branch, linked by hash.
        let genesis = s.require_record(0).unwrap();
        let mut triples = vec![(genesis.timestamp, genesis.target_difficulty)];
        triples.extend(base.iter().map(|(t, target, _)| (*t, *target)));
        triples.extend(branch.iter().map(|b| (b.timestamp, b.target)));
        let mut headers = HashMap::new();
        let mut hashes = Vec::new();
        let mut prev_hash = FixedHash::zero();
        for (height, (timestamp, target)) in triples.iter().enumerate() {
            let mut header = BlockHeader::new(0);
            header.pow = ProofOfWork::new(ALGO);
            header.timestamp = EpochTime::from(*timestamp);
            header.height = height as u64;
            header.prev_hash = prev_hash;
            let hash = header.hash();
            let mut accum = BlockHeaderAccumulatedData::genesis(hash, Default::default());
            accum.target_difficulty = Difficulty::from_u64(*target).unwrap();
            headers.insert(hash, ChainHeader::try_construct(header, accum).unwrap());
            hashes.push(hash);
            prev_hash = hash;
        }
        let legacy = MemoryChain(headers);

        for k in 0..=branch_len {
            let parent = fork + k;
            let window = target_difficulty_for_next_block(&legacy, &rules, ALGO, &hashes[parent as usize]).unwrap();
            let c = rules.consensus_constants(parent + 1);
            let want = window.calculate_pair(c.min_pow_difficulty(ALGO), c.max_pow_difficulty(ALGO));
            let got = s.target_for(parent, fork, &branch[..k as usize]).unwrap();
            assert_eq!(
                got, want,
                "AGC and the legacy walk disagree on a FORK BRANCH (fork {fork}, branch block {k}, height {}): A CHAIN SPLIT, escalate",
                parent + 1
            );
        }
    }
}

/// **DW-229 (b), the constants half.** The differential tests compare the two walks under ONE constants entry, so a height mix-up
/// (`consensus_constants(parent)` where `(height)` is meant) is invisible while every entry agrees. This pins that every entry of
/// every network agrees on everything the difficulty window reads. ⛔ **The first entry that changes one of these at a height
/// FAILS this test: that is the signal to extend the two `target_for` differential tests ACROSS that height (with the window
/// straddling it, on the main chain and on a fork branch) in the same change, and only then to relax the assertion for that field.**
#[test]
fn agc_state_no_constants_entry_changes_a_difficulty_constant_at_a_height() {
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        let rules = BaseNodeConsensusManager::builder(network).build().expect("rules");
        let entries = rules.consensus_constants_vec();
        let first = &entries[0];
        for (i, c) in entries.iter().enumerate() {
            let what = |f: &str| format!("{network:?} entry {i}: {f} differs from entry 0 - extend the target_for differential tests across this height (DW-229)");
            assert_eq!(c.difficulty_block_window(), first.difficulty_block_window(), "{}", what("difficulty_block_window"));
            assert_eq!(c.median_timestamp_count(), first.median_timestamp_count(), "{}", what("median_timestamp_count"));
            assert_eq!(c.min_pow_difficulty(ALGO), first.min_pow_difficulty(ALGO), "{}", what("min_pow_difficulty"));
            assert_eq!(c.max_pow_difficulty(ALGO), first.max_pow_difficulty(ALGO), "{}", what("max_pow_difficulty"));
            assert_eq!(c.pow_target_block_interval(ALGO), first.pow_target_block_interval(ALGO), "{}", what("target interval"));
            assert_eq!(c.pow_backoff_cap(), first.pow_backoff_cap(), "{}", what("pow_backoff_cap"));
            assert_eq!(c.max_randomx_seed_height(), first.max_randomx_seed_height(), "{}", what("max_randomx_seed_height"));
            // Story 19.7: the limit itself, not two `ftl()` readings: those differ whenever the clock ticks a second between them.
            assert_eq!(c.future_time_limit_seconds(), first.future_time_limit_seconds(), "{}", what("future_time_limit"));
        }
    }
}

/// **Story 12.17 (DW-576).** A panic on the chain-model thread fires the node's fatal signal (the node exits on it); the host's ordinary
/// `Drop` (a clean shutdown, which joins the thread) does NOT.
#[test]
fn a_host_thread_panic_fires_the_fatal_signal_and_a_clean_drop_does_not() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();

    // A clean drop: the guard stays silent.
    let dir = tempfile::tempdir().unwrap();
    let host = ChainModelHost::start(NET, rules_flag_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    let quiet = ChainModelDriver::fatal_signal(&host).expect("a host has a fatal signal");
    assert!(quiet.reason().is_none());
    drop(host);
    assert!(quiet.reason().is_none(), "a clean drop must not fire the guard: {:?}", quiet.reason());

    // A panic: the signal fires, with a reason.
    let dir = tempfile::tempdir().unwrap();
    let host = ChainModelHost::start(NET, rules_flag_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    let fatal = ChainModelDriver::fatal_signal(&host).unwrap();
    host.panic_for_test();
    let reason = rt.block_on(async { tokio::time::timeout(Duration::from_secs(5), fatal.wait()).await }).expect("fired within 5 s");
    assert!(reason.contains("agc-chain-model"), "{reason}");
}

/// **Story 12.27 (D-219; Vikram's `vikram_12_17_a_hung_chain_model_thread_fires_the_fatal_signal`, V12.17-1).** A chain-model thread that HANGS
/// (a `bb` read with no timeout stands in here as a long `Sleep` serving a command) never unwinds, so the 12.17 guard never fires. The
/// watchdog judges that a command is in flight with no heartbeat for the stall bound, and fires the same signal. The bound is shortened
/// for the test (the real one is `CHAIN_MODEL_STALL`).
#[test]
fn a_hung_chain_model_thread_fires_the_fatal_signal() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let mut host = ChainModelHost::start(NET, rules_flag_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    host.set_health_timeout_for_test(Duration::from_millis(200));
    host.set_stall_for_test(Duration::from_secs(1));
    let fatal = ChainModelDriver::fatal_signal(&host).unwrap();
    let _stuck = host.occupy_for_test(Duration::from_secs(9));
    let h = host.health();
    assert!(matches!(h, Err(ChainModelError::Unavailable(_))), "the host itself sees it: {h:?}");
    let reason = rt
        .block_on(async { tokio::time::timeout(Duration::from_secs(6), fatal.wait()).await })
        .expect("a chain-model thread stuck for 6 s fired no fatal signal: the node keeps its peers and never exits");
    assert!(reason.contains("no progress"), "{reason}");
}

/// **Story 12.27.** An idle host (empty queue) is never judged stuck, however short the bound; and it still answers afterwards.
#[test]
fn an_idle_host_never_fires_the_watchdog() {
    let dir = tempfile::tempdir().unwrap();
    let host = ChainModelHost::start(NET, rules_flag_true(), dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
    host.set_stall_for_test(Duration::from_millis(200));
    let fatal = ChainModelDriver::fatal_signal(&host).unwrap();
    std::thread::sleep(Duration::from_millis(1500));
    assert!(fatal.reason().is_none(), "an idle thread fired: {:?}", fatal.reason());
    assert!(host.health().is_ok());
}

/// **Story 12.27 (review patch 1).** The heartbeat call sites are real: a thread with a `Heartbeat` installed beats once for every block
/// the REAL `apply_authenticated` path applies (the host's `apply_block`), so deleting that `beat()` turns this red.
#[test]
fn applying_a_block_beats_the_installed_heartbeat() {
    use crate::chain_storage::chain_model_watchdog::{install, Heartbeat};
    let (_x, _y, blocks) = two_states_true(3);
    let mut z = state_true();
    let hb = Arc::new(Heartbeat::new());
    let _installed = install(hb.clone());
    let mut seen = hb.beats();
    for (i, b) in blocks.iter().enumerate() {
        z.apply_block(b).unwrap();
        let now = hb.beats();
        assert!(now > seen, "block {i}: an applied block did not beat the heartbeat");
        seen = now;
    }
}

/// **Story 12.27 (review patch 1).** `apply_authenticated` beats on ENTRY, before any `bb` call can: a block it refuses at once still beats
/// exactly once, so deleting that `beat()` turns this red even though the `bb` and VM points would still beat in the test above.
#[test]
fn apply_authenticated_beats_on_entry_before_any_bb_call() {
    use crate::chain_storage::chain_model_watchdog::{install, Heartbeat};
    let (_x, _y, blocks) = two_states_true(1);
    let mut z = state_true();
    let facts = z.authenticate_header(&blocks[0].header).expect("facts");
    let mut bad = blocks[0].clone();
    // A non-canonical coinbase key: refused by `check_shape`, the first thing after the entry beat, before any hash.
    bad.body.coinbase.as_mut().expect("a coinbase").pk = [0xFF; 32];
    let hb = Arc::new(Heartbeat::new());
    let _installed = install(hb.clone());
    let r = z.apply_authenticated(&bad, 0, facts);
    assert!(r.is_err(), "the doctored block is refused");
    assert_eq!(hb.beats(), 1, "entry beats once, and nothing else ran");
}
