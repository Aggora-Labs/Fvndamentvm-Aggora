// Copyright 2026. The AggoraCoin Project
//
// Story 2.6p (D-108): the operator's resync for a node stuck behind a deep split. The command is `--repair-agc-state <H>` /
// `--confirm-repair <H>`; what this story adds is the engine's stuck NOTE (so an offline command can tell a stuck node from a
// healthy one), the gate in front of the repair, and the operator text. The depth cap itself is not touched.
use super::*;
use crate::chain_storage::agc_state::{
    check_repair_allowed,
    resync_instruction,
    sidecar::{stuck_note_in, StuckSidecar, STUCK_FILE_NAME},
    RepairKind,
    RepairPlan,
};

fn lmdb(dir: &std::path::Path) -> Box<dyn crate::chain_storage::atomic::AtomicStore> {
    Box::new(crate::chain_storage::atomic::LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap())
}

fn open_at(dir: &std::path::Path) -> AgcChainState<ModelCheck> {
    AgcChainState::open_with(NET, rules(), lmdb(dir), ModelCheck::default(), randomx()).expect("opens")
}

fn plan(dir: &std::path::Path, to: u64) -> Result<RepairPlan, AgcStateError> {
    AgcChainState::<ModelCheck>::repair_plan(NET, rules(), lmdb(dir), ModelCheck::default(), randomx(), to)
}

fn repair(dir: &std::path::Path, to: u64) -> Result<crate::chain_storage::agc_state::RepairReport, AgcStateError> {
    AgcChainState::<ModelCheck>::repair_rewind(
        NET,
        rules(),
        lmdb(dir),
        ModelCheck::default(),
        randomx(),
        to,
        &RepairConfirmation::naming(to),
    )
}

/// An on-disk node at height 12 (6 shared + 6 of its own) that has refused a heavier 7-block branch forking at 6 because its
/// depth bound is 3. Returns the dir's node (open), the winning branch and the shared prefix.
fn stuck_on_disk(dir: &std::path::Path) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>, Vec<AgcBlock>) {
    let mut x = open_at(dir);
    x.apply_genesis().unwrap();
    let common = extend(&mut x, 6, 10);
    let mut y = started(ModelCheck::default());
    for b in &common {
        y.apply_block(b).unwrap();
    }
    extend(&mut x, 6, 100);
    let winner = extend(&mut y, 7, 200);
    x.set_max_rewind_depth(3);
    x.choose_fork(6, &winner).expect_err("deeper than this node follows");
    assert!(x.stuck().is_some());
    (x, winner, common)
}

/// A stuck node leaves a note beside its store, and the log line names the command and the height.
#[test]
fn agc_2_6p_a_stuck_node_leaves_a_note_the_offline_command_can_read() {
    let dir = tempfile::tempdir().unwrap();
    let (x, _, _) = stuck_on_disk(dir.path());
    let note = stuck_note_in(dir.path()).unwrap().expect("the note is written when the report is raised");
    assert_eq!((note.tip_height, note.fork_height, note.branch_tip_height), (12, 6, 13));
    assert_eq!(note.floor, x.stuck().unwrap().floor);
    let text = resync_instruction(6, 0);
    assert!(text.contains("--repair-agc-state 6") && text.contains("--confirm-repair 6"), "{text}");
    // Measured on ten nodes: a node repaired without named peers synced the losing chain again from a companion still on it.
    assert!(text.contains("force_sync_peers"), "{text}");
    let below = resync_instruction(3, 10);
    assert!(below.contains("agc_state") && below.contains("agc_blocks") && !below.contains("--confirm-repair"), "{below}");
    // DW-2362: a wiped node keeps the standing of its old companions, so without named peers it can go back to the chain it left
    assert!(below.contains("force_sync_peers"), "{below}");
}

/// **End to end:** a node refused at depth follows the heavier chain after the command, a node that is NOT stuck refuses the
/// command, and a height above the refused fork is refused by name.
#[test]
fn agc_2_6p_a_stuck_node_follows_the_heavier_chain_after_the_command_and_a_healthy_node_refuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let (x, winner, _) = stuck_on_disk(dir.path());
    drop(x);

    // The wrong height: above the refused branch's fork point. Named, and nothing is written.
    let p = plan(dir.path(), 10).expect("a plan");
    let e = check_repair_allowed(dir.path(), &p).expect_err("above the fork");
    assert!(e.to_string().contains("above the fork point 6"), "{e}");
    assert_eq!(open_at(dir.path()).tip_height().unwrap(), Some(12), "refusal wrote nothing");

    // The right height: the dry run lists exactly the six blocks above the fork, and the gate says stuck.
    let p = plan(dir.path(), 6).unwrap();
    assert_eq!((p.from_height, p.to_height, p.discards.len()), (12, 6, 6));
    assert!(matches!(check_repair_allowed(dir.path(), &p), Ok(RepairKind::Stuck(n)) if n.fork_height == 6));
    repair(dir.path(), 6).expect("the confirmed repair runs");
    assert!(stuck_note_in(dir.path()).unwrap().is_none(), "the note is gone after a repair");

    // The node restarts at the fork and now takes the heavier chain, with the ordinary depth bound back in force.
    let mut s = open_at(dir.path());
    assert_eq!(s.tip_height().unwrap(), Some(6));
    s.check_aligned().unwrap();
    for b in &winner {
        s.apply_block(b).unwrap();
    }
    assert_eq!(s.tip_height().unwrap(), Some(13));
    assert!(s.stuck().is_none());
    drop(s);

    // A node that is NOT stuck (and not poisoned) refuses, by name, and keeps its chain.
    let p = plan(dir.path(), 8).unwrap();
    let e = check_repair_allowed(dir.path(), &p).expect_err("not stuck");
    assert!(e.to_string().contains("NOT STUCK"), "{e}");
    assert_eq!(open_at(dir.path()).tip_height().unwrap(), Some(13));
}

/// A poisoned store is still repairable without a note (the 2.6d rule), and an unreadable note is not "not stuck".
#[test]
fn agc_2_6p_poison_still_repairs_and_an_unreadable_note_is_not_read_as_healthy() {
    let dir = tempfile::tempdir().unwrap();
    let poisoned = RepairPlan { from_height: 4, to_height: 2, discards: vec![], marker: Some("rebuild failed".into()) };
    assert!(matches!(check_repair_allowed(dir.path(), &poisoned), Ok(RepairKind::Poisoned)));
    let healthy = RepairPlan { marker: None, ..poisoned };
    std::fs::write(dir.path().join(STUCK_FILE_NAME), b"garbage").unwrap();
    let e = check_repair_allowed(dir.path(), &healthy).expect_err("unreadable");
    assert!(e.to_string().contains("could not be read"), "{e}");
    StuckSidecar::in_dir(dir.path()).clear().unwrap();
    let e = check_repair_allowed(dir.path(), &healthy).expect_err("no note and no poison");
    assert!(e.to_string().contains("NOT STUCK"), "{e}");
}

/// **Kill test.** The repair rewinds one atomic batch per block and clears the note LAST. A kill part-way (modelled by stopping
/// the same per-block rewind after three blocks) leaves a store that restarts consistent, still marked stuck, and the command can
/// simply be run again.
#[test]
fn agc_2_6p_a_kill_part_way_through_the_resync_restarts_consistent_and_the_command_runs_again() {
    let dir = tempfile::tempdir().unwrap();
    let (mut x, winner, _) = stuck_on_disk(dir.path());
    x.set_max_rewind_depth(100);
    x.rewind_to(9).expect("three blocks rewound, then the process dies");
    drop(x);

    let s = open_at(dir.path());
    assert_eq!(s.tip_height().unwrap(), Some(9));
    s.check_aligned().expect("every state between batches is a chain state");
    drop(s);
    assert!(stuck_note_in(dir.path()).unwrap().is_some(), "the note outlives a repair that did not finish");

    let p = plan(dir.path(), 6).unwrap();
    assert_eq!((p.from_height, p.discards.len()), (9, 3));
    assert!(check_repair_allowed(dir.path(), &p).is_ok());
    repair(dir.path(), 6).unwrap();
    let mut s = open_at(dir.path());
    for b in &winner {
        s.apply_block(b).unwrap();
    }
    assert_eq!(s.tip_height().unwrap(), Some(13));
}

/// A node that reaches the refused branch's work by itself is no longer stuck, and its note goes with the report.
#[test]
fn agc_2_6p_the_note_goes_when_the_node_reaches_the_refused_branchs_work() {
    let dir = tempfile::tempdir().unwrap();
    let (mut x, _, _) = stuck_on_disk(dir.path());
    extend(&mut x, 2, 400);
    assert!(x.stuck().is_none());
    assert!(stuck_note_in(dir.path()).unwrap().is_none());
}

/// Review patch 1: a note with the wrong magic is an unreadable note, never "not stuck".
#[test]
fn agc_2_6p_a_stuck_note_with_the_wrong_magic_is_unreadable() {
    let dir = tempfile::tempdir().unwrap();
    let sc = StuckSidecar::in_dir(dir.path());
    let mut note = crate::chain_storage::agc_state::sidecar::StuckNote::new(12, 6, 13, 0, "x");
    sc.write(&note).unwrap();
    assert!(sc.read().unwrap().is_some());
    note.magic = "SOMETHING-ELSE".into();
    sc.write(&note).unwrap();
    assert!(sc.read().is_err(), "wrong magic is an error");
    let healthy = RepairPlan { from_height: 4, to_height: 2, discards: vec![], marker: None };
    assert!(check_repair_allowed(dir.path(), &healthy).unwrap_err().to_string().contains("could not be read"));
}

/// Review patch 4: a fork point below the floor names the from-scratch procedure, not an empty range.
#[test]
fn agc_2_6p_a_fork_below_the_floor_points_to_the_resync_from_scratch() {
    let dir = tempfile::tempdir().unwrap();
    StuckSidecar::in_dir(dir.path())
        .write(&crate::chain_storage::agc_state::sidecar::StuckNote::new(900, 5, 906, 100, "too deep"))
        .unwrap();
    let plan = RepairPlan { from_height: 900, to_height: 5, discards: vec![], marker: None };
    let text = check_repair_allowed(dir.path(), &plan).unwrap_err().to_string();
    assert!(text.contains("agc_blocks") && text.contains("no height satisfies") && !text.contains("from 100 to 5"), "{text}");
}

// ---- review patch 3: the whole command, on an on-disk stuck store with kept-block files -----------------------------------

use crate::chain_storage::agc_state::operator::{run_repair, RepairCommandError};

fn run(state_dir: &std::path::Path, h: u64, confirm: Option<u64>) -> Result<String, RepairCommandError> {
    run_repair(NET, state_dir, h, confirm, LMDBConfig::default(), &|| Ok(ModelCheck::default()))
}

fn kept_heights(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
    v.sort();
    v
}

#[test]
fn agc_2_6p_the_command_end_to_end_on_a_stuck_store_with_kept_blocks() {
    let data = tempfile::tempdir().unwrap();
    let state = data.path().join("agc_state");
    std::fs::create_dir_all(&state).unwrap();
    let blocks = data.path().join("agc_blocks");
    std::fs::create_dir_all(&blocks).unwrap();
    for h in 0..=12u64 {
        std::fs::write(blocks.join(format!("{h:020}.agcblock")), b"dummy").unwrap();
    }
    let (x, _, _) = stuck_on_disk(&state);
    drop(x);
    let kept_before = kept_heights(&blocks);

    // (a) the dry run says STUCK and writes nothing.
    let text = run(&state, 6, None).expect("dry run");
    assert!(text.contains("STUCK") && text.contains("DRY RUN"), "{text}");
    assert_eq!(kept_heights(&blocks), kept_before);
    assert!(stuck_note_in(&state).unwrap().is_some());
    assert_eq!(open_at(&state).tip_height().unwrap(), Some(12));

    // (b) a height above the fork is an input error and nothing changes.
    let e = run(&state, 10, Some(10)).expect_err("above the fork");
    assert!(matches!(&e, RepairCommandError::Input(m) if m.contains("above the fork point 6")), "{e:?}");
    // A mistyped confirmation is refused too.
    assert!(matches!(run(&state, 6, Some(7)), Err(RepairCommandError::Input(_))));
    assert_eq!(kept_heights(&blocks), kept_before);
    assert_eq!(open_at(&state).tip_height().unwrap(), Some(12));

    // (d) the confirmed run at the fork height.
    let text = run(&state, 6, Some(6)).expect("repair");
    assert!(text.contains("REPAIRED") && text.contains("forgotten") && text.contains("force_sync_peers"), "{text}");
    assert!(stuck_note_in(&state).unwrap().is_none());
    assert_eq!(open_at(&state).tip_height().unwrap(), Some(6));
    let names = kept_heights(&blocks);
    assert_eq!(names.len(), 7, "heights 0..=6 remain: {names:?}");
    assert!(names.iter().all(|n| n.as_str() <= "00000000000000000006.agcblock"));

    // (c) the same store is no longer stuck: the command refuses it.
    let e = run(&state, 3, Some(3)).expect_err("not stuck");
    assert!(matches!(&e, RepairCommandError::Input(m) if m.contains("NOT STUCK")), "{e:?}");
    assert_eq!(open_at(&state).tip_height().unwrap(), Some(6));
}

/// Review patch 2: a missing kept-blocks directory is said, and a trim that fails is a WARNING after a successful repair.
#[test]
fn agc_2_6p_the_kept_block_trim_never_turns_a_committed_repair_into_an_error() {
    let data = tempfile::tempdir().unwrap();
    let state = data.path().join("agc_state");
    std::fs::create_dir_all(&state).unwrap();
    let (x, _, _) = stuck_on_disk(&state);
    drop(x);
    let text = run(&state, 6, Some(6)).expect("repair");
    assert!(text.contains("REPAIRED") && text.contains("Kept blocks directory not found; nothing trimmed"), "{text}");

    // A "directory" that cannot be trimmed: make agc_blocks hold an entry named like a block that is a non-removable directory.
    let data = tempfile::tempdir().unwrap();
    let state = data.path().join("agc_state");
    std::fs::create_dir_all(&state).unwrap();
    let blocks = data.path().join("agc_blocks");
    std::fs::create_dir_all(blocks.join(format!("{:020}.agcblock", 9))).unwrap();
    std::fs::write(blocks.join(format!("{:020}.agcblock", 9)).join("x"), b"x").unwrap();
    let (x, _, _) = stuck_on_disk(&state);
    drop(x);
    let text = run(&state, 6, Some(6)).expect("still Ok: the repair committed");
    assert!(text.contains("REPAIRED") && text.contains("WARNING") && text.contains("could not be trimmed"), "{text}");
    assert_eq!(open_at(&state).tip_height().unwrap(), Some(6));
}

// ---- follow-up review: the note survives a restart, and a restarted node that catches up clears it ------------------------

/// A node that was stuck when it stopped reopens STUCK (readiness says so), and when its own chain then reaches the refused
/// branch's work the note is removed, so the offline command answers NOT STUCK. Before the fix the reopened node forgot the
/// report, nothing could clear the note, and a caught-up node was still offered a resync.
#[test]
fn agc_2_6p_a_restarted_stuck_node_stays_stuck_and_clears_its_note_when_it_catches_up() {
    let dir = tempfile::tempdir().unwrap();
    let (x, _, _) = stuck_on_disk(dir.path());
    let before = x.stuck().cloned().expect("stuck");
    drop(x);

    let mut s = open_at(dir.path());
    assert_eq!(s.stuck(), Some(&before), "the report is restored whole from the note");
    assert!(matches!(s.health(), StateHealth::Stuck(_)), "readiness says stuck after a restart");
    extend(&mut s, 2, 400);
    assert!(s.stuck().is_none(), "the restarted node reached the refused branch's work");
    drop(s);
    assert!(stuck_note_in(dir.path()).unwrap().is_none(), "and its note went with the report");
    let p = plan(dir.path(), 8).unwrap();
    let e = check_repair_allowed(dir.path(), &p).expect_err("not stuck any more");
    assert!(e.to_string().contains("NOT STUCK"), "{e}");
    assert!(open_at(dir.path()).stuck().is_none(), "and a second restart is not stuck either");
}

/// The note round-trips every field of the report, the largest work included.
#[test]
fn agc_2_6p_the_stuck_note_round_trips_the_whole_report() {
    let dir = tempfile::tempdir().unwrap();
    let sc = StuckSidecar::in_dir(dir.path());
    let note = crate::chain_storage::agc_state::sidecar::StuckNote {
        branch_len: 7,
        refusals: 3,
        branch_work: u128::MAX,
        branch_tip_hash: [9u8; 32],
        fork_hash: [4u8; 32],
        ..crate::chain_storage::agc_state::sidecar::StuckNote::new(12, 6, 13, 2, "deep")
    };
    sc.write(&note).unwrap();
    assert_eq!(sc.read().unwrap(), Some(note));
}

/// A note that is missing while the report stands (its first write failed, or it was removed by hand) is written again at the
/// next refusal of the same fork.
#[test]
fn agc_2_6p_a_missing_note_is_written_again_at_the_next_refusal() {
    let dir = tempfile::tempdir().unwrap();
    let (mut x, winner, _) = stuck_on_disk(dir.path());
    StuckSidecar::in_dir(dir.path()).clear().unwrap();
    x.choose_fork(6, &winner).expect_err("still deeper than this node follows");
    assert!(x.stuck().is_some());
    assert_eq!(stuck_note_in(dir.path()).unwrap().map(|n| n.fork_height), Some(6));
}

// ---- second follow-up review: an unreadable note at start-up, a leftover note on a caught-up node, an empty plan -----------

/// An unreadable note never stops a node from starting (a liveness path): the open succeeds, the node is not marked stuck on a
/// guess, and the note is left for the operator, not deleted.
#[test]
fn agc_2_6p_an_unreadable_note_does_not_stop_a_healthy_node_from_starting() {
    let dir = tempfile::tempdir().unwrap();
    let mut x = open_at(dir.path());
    x.apply_genesis().unwrap();
    extend(&mut x, 3, 10);
    drop(x);
    std::fs::write(dir.path().join(STUCK_FILE_NAME), b"garbage").unwrap();
    let s = open_at(dir.path());
    assert!(s.stuck().is_none(), "an unreadable note is not read as stuck");
    assert!(matches!(s.health(), StateHealth::Healthy));
    assert!(dir.path().join(STUCK_FILE_NAME).exists(), "the note is left for the operator");
}

/// A note left behind by a node that had already caught up (its removal failed) does not open that node as stuck: the open runs
/// the catch-up check once and removes it.
#[test]
fn agc_2_6p_a_leftover_note_on_a_caught_up_node_is_cleared_at_start_up() {
    let dir = tempfile::tempdir().unwrap();
    let (mut x, _, _) = stuck_on_disk(dir.path());
    let note = stuck_note_in(dir.path()).unwrap().expect("a note");
    extend(&mut x, 2, 400);
    assert!(x.stuck().is_none(), "caught up");
    drop(x);
    StuckSidecar::in_dir(dir.path()).write(&note).unwrap();
    let s = open_at(dir.path());
    assert!(s.stuck().is_none(), "a caught-up node opens healthy");
    assert!(matches!(s.health(), StateHealth::Healthy));
    assert!(stuck_note_in(dir.path()).unwrap().is_none(), "and the leftover note is removed");
}

/// A plan that discards nothing says so, rather than printing an empty range.
#[test]
fn agc_2_6p_an_empty_plan_says_it_discards_nothing() {
    let p = RepairPlan { from_height: 6, to_height: 6, discards: vec![], marker: None };
    let text = crate::chain_storage::agc_state::operator::render_plan(&p);
    assert!(text.contains("would discard NO blocks"), "{text}");
    assert!(!text.contains("7..=6"), "{text}");
}
