// Copyright 2026. The AggoraCoin Project
//
// Story 2.10 (D-115, DW-304): **the kept-block write precedes the engine commit, and a hole heals.**
//
// Before this story the host committed a block to the engine and only then wrote its kept-block file, so a kill between the two left an
// engine record with no file: a node that held a height it could not serve, could not reorganise away from, and refused every peer.
// Now the block is STAGED (and fsynced) first and PROMOTED after, a staged file is adopted at startup only if its header hash is the chain
// index's record, and a hole that remains is healed by rewinding the engine to the last servable height.
//
// Each kill-point test arms a REAL host with a `Failpoint` (under `cfg(test)` the host thread panics at the point; a panic unwinds, so
// the thread's destructors run, but every write this story orders is already fsynced or not yet made there, so the files on disk are
// the ones a SIGKILL leaves), then restarts a real host over the same directory and asserts it comes back with no unservable height. The real `kill` of a ten-node process is the live test's
// (`testnet/scripts/agc_live.py restart`, with `AGC_FAILPOINT`).
use std::time::Duration;

use super::*;
use crate::chain_storage::{
    agc_block_store::{Failpoint, FailpointName, KeptBlockStore, StageKey},
    agc_selector::{ChainModel, ChainModelHost},
    chain_model_driver::{ChainModelDriver, DriverHealth},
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

fn start_armed(dir: &std::path::Path, name: FailpointName, nth: u32) -> ChainModelHost {
    ChainModelHost::start_with_failpoint(NET, rules_true(), dir, LMDBConfig::default(), Failpoint::armed(name, nth), crate::proof_of_work::randomx_factory::RandomXFactory::default())
        .expect("start")
}

fn twin() -> AgcChainState<ModelCheck> {
    let mut t = AgcChainState::open_with(NET, rules_true(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx())
        .expect("open");
    t.apply_genesis().expect("genesis");
    t
}

fn bytes_of(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| b.to_bytes().unwrap()).collect()
}

fn chain_bytes(n: u64) -> Vec<Vec<u8>> {
    let mut t = twin();
    bytes_of(&extend(&mut t, n, 10))
}

/// `common` shared blocks, then the OLD branch (`old` blocks) and the NEW, heavier branch (`new` blocks) from the same fork.
fn forked(common: u64, old: u64, new: u64) -> (Vec<Vec<u8>>, Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let mut a = twin();
    let shared = extend(&mut a, common, 10);
    let mut b = twin();
    for blk in &shared {
        b.apply_block(blk).unwrap();
    }
    let old_branch = extend(&mut a, old, 100);
    let new_branch = extend(&mut b, new, 200);
    (bytes_of(&shared), bytes_of(&old_branch), bytes_of(&new_branch))
}

fn blocks_dir(dir: &std::path::Path) -> std::path::PathBuf {
    KeptBlockStore::dir_in(dir)
}

fn names(dir: &std::path::Path) -> Vec<String> {
    let mut v: Vec<String> =
        std::fs::read_dir(blocks_dir(dir)).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

fn staged_files(dir: &std::path::Path) -> Vec<String> {
    names(dir).into_iter().filter(|n| n.ends_with(".staged")).collect()
}

fn tip(h: &ChainModelHost) -> u64 {
    h.tip().unwrap().unwrap().height
}

/// What every restart must satisfy: nothing unservable, `healthy`, every height from 1 to the tip served and equal to the chain's.
fn assert_servable_prefix(h: &ChainModelHost, chain: &[Vec<u8>], what: &str) {
    let r = h.kept_block_report().unwrap();
    assert!(r.is_clean() && r.unservable().is_empty() && r.refused.is_none(), "{what}: {r:?}");
    assert_eq!(ChainModelDriver::health(h).unwrap(), DriverHealth::Healthy, "{what}");
    let t = tip(h);
    for height in 1..=t {
        assert_eq!(h.block_bytes_at(height).unwrap().as_ref(), Some(&chain[height as usize - 1]), "{what}: height {height} is served");
    }
}

fn applied_until_dead(h: &ChainModelHost, blocks: &[Vec<u8>]) {
    h.apply_genesis().expect("genesis");
    for b in blocks {
        if h.apply_block_bytes(b.clone()).is_err() {
            return;
        }
    }
}

// ---- Apply: a kill at each point ----------------------------------------------------------------------------------------------

/// `after_stage`: the block is staged and the engine has NOT committed. The restart sees the previous tip, sweeps the staged file, and
/// the same block applies afterwards.
#[test]
fn agc_2_10_kill_after_stage_leaves_the_previous_tip_and_sweeps_the_staged_file() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(4);
    let h = start_armed(dir.path(), FailpointName::AfterStage, 3);
    applied_until_dead(&h, &blocks);
    assert!(h.tip().is_err(), "the host died at the kill point");
    drop(h);
    assert_eq!(staged_files(dir.path()), vec![format!("{:020}.staged", 3)], "the staged block is on disk, with no hole");
    let h = start(dir.path());
    assert_eq!(tip(&h), 2);
    let r = h.kept_block_report().unwrap();
    assert_eq!((r.dropped_staged, r.adopted.len(), r.rewound_to), (1, 0, None), "{r:?}");
    assert!(staged_files(dir.path()).is_empty());
    assert_servable_prefix(&h, &blocks, "after_stage");
    assert_eq!(h.apply_block_bytes(blocks[2].clone()).unwrap().height, 3);
    assert_eq!(h.apply_block_bytes(blocks[3].clone()).unwrap().height, 4);
    assert_servable_prefix(&h, &blocks, "after_stage, then N+1");
}

/// `after_engine_commit`: THE defect. The engine holds block 3; its final file does not exist; the staged file does. The restart adopts
/// the staged file (its header hash is the index's record): no hole, no rewind, block 3 served, block 4 applies.
#[test]
fn agc_2_10_kill_after_the_engine_commit_adopts_the_staged_block_and_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(4);
    let h = start_armed(dir.path(), FailpointName::AfterEngineCommit, 3);
    applied_until_dead(&h, &blocks);
    assert!(h.tip().is_err());
    drop(h);
    assert!(!blocks_dir(dir.path()).join(format!("{:020}.agcblock", 3)).exists(), "the window: no final file");
    let h = start(dir.path());
    assert_eq!(tip(&h), 3, "the engine's commit survives: nothing is rewound");
    let r = h.kept_block_report().unwrap();
    assert_eq!((r.adopted.clone(), r.rewound_to), (vec![3], None), "{r:?}");
    assert_servable_prefix(&h, &blocks, "after_engine_commit");
    assert_eq!(h.apply_block_bytes(blocks[3].clone()).unwrap().height, 4);
    assert_servable_prefix(&h, &blocks, "after_engine_commit, then N+1");
}

/// `after_rename_before_dirsync`: the final name exists. The restart is clean, nothing to adopt, nothing to rewind.
#[test]
fn agc_2_10_kill_after_the_rename_before_the_directory_sync_is_clean() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(4);
    let h = start_armed(dir.path(), FailpointName::AfterRenameBeforeDirsync, 3);
    applied_until_dead(&h, &blocks);
    assert!(h.tip().is_err());
    drop(h);
    let h = start(dir.path());
    assert_eq!(tip(&h), 3);
    let r = h.kept_block_report().unwrap();
    assert_eq!((r.adopted.len(), r.dropped_staged, r.rewound_to), (0, 0, None), "{r:?}");
    assert_servable_prefix(&h, &blocks, "after_rename_before_dirsync");
    assert_eq!(h.apply_block_bytes(blocks[3].clone()).unwrap().height, 4);
}

// ---- Reorgs ---------------------------------------------------------------------------------------------------------------------

/// Three shared blocks, two old, three new. The host applies the old branch (5 applies), so the reorg is the 6th stage.
fn host_before_reorg(dir: &std::path::Path, name: FailpointName, nth: u32) -> (ChainModelHost, Vec<Vec<u8>>, Vec<Vec<u8>>, Vec<Vec<u8>>) {
    let (shared, old, new) = forked(3, 2, 3);
    let h = start_armed(dir, name, nth);
    h.apply_genesis().unwrap();
    for b in shared.iter().chain(&old) {
        h.apply_block_bytes(b.clone()).expect("applies");
    }
    (h, shared, old, new)
}

fn the_new_chain(shared: &[Vec<u8>], new: &[Vec<u8>]) -> Vec<Vec<u8>> {
    shared.iter().chain(new).cloned().collect()
}

/// `mid_reorg_after_commit`: the engine switched; the kept store still holds the OLD branch's copies at 4 and 5 and has no 6. The new
/// bodies are staged by hash. The restart adopts all three by their header hash: the node is on the new branch and serves it.
#[test]
fn agc_2_10_kill_mid_reorg_after_the_commit_adopts_the_new_branch_by_hash() {
    let dir = tempfile::tempdir().unwrap();
    let (h, shared, old, new) = host_before_reorg(dir.path(), FailpointName::MidReorgAfterCommit, 1);
    let _ = h.reorg_or_restore_bytes(3, new.clone(), old.clone());
    assert!(h.tip().is_err(), "the host died at the kill point");
    drop(h);
    assert_eq!(staged_files(dir.path()).len(), 3, "the new branch is staged by hash");
    let h = start(dir.path());
    assert_eq!(tip(&h), 6, "the committed new branch");
    let r = h.kept_block_report().unwrap();
    assert_eq!((r.adopted.clone(), r.rewound_to), (vec![4, 5, 6], None), "{r:?}");
    assert!(staged_files(dir.path()).is_empty());
    assert_servable_prefix(&h, &the_new_chain(&shared, &new), "mid_reorg_after_commit");
}

/// `mid_reorg_after_truncate`: the same, after the store forgot what is above the new tip.
#[test]
fn agc_2_10_kill_mid_reorg_after_the_truncate_adopts_the_new_branch_by_hash() {
    let dir = tempfile::tempdir().unwrap();
    let (h, shared, old, new) = host_before_reorg(dir.path(), FailpointName::MidReorgAfterTruncate, 1);
    let _ = h.reorg_or_restore_bytes(3, new.clone(), old.clone());
    assert!(h.tip().is_err());
    drop(h);
    let h = start(dir.path());
    assert_eq!(tip(&h), 6);
    assert_servable_prefix(&h, &the_new_chain(&shared, &new), "mid_reorg_after_truncate");
    assert_eq!(h.kept_block_report().unwrap().adopted, vec![4, 5, 6]);
}

/// DW-2388: a reorg queues its new tip for the relay only when the rest of its command is done, so that the relay's tip read can be
/// answered. Killed in that rest, the queue is still empty.
#[test]
fn dw_2388_a_reorg_offers_its_tip_only_once_it_can_answer_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let (h, _, old, new) = host_before_reorg(dir.path(), FailpointName::MidReorgAfterTruncate, 1);
    let queue = h.block_relay_queue().unwrap();
    while queue.try_pop().is_some() {}
    let _ = h.reorg_or_restore_bytes(3, new, old);
    assert!(h.tip().is_err(), "the host died at the kill point");
    assert!(queue.is_empty(), "the tip was offered while the command still had work to do");
}

/// `after_stage` in a reorg: staged, nothing committed. The restart is on the OLD branch with every old copy intact and the staged files
/// gone; the reorg then succeeds.
#[test]
fn agc_2_10_kill_after_stage_in_a_reorg_leaves_the_old_branch_served_and_the_reorg_still_works() {
    let dir = tempfile::tempdir().unwrap();
    // 5 applies stage first (stage 1 to 5); the reorg's stage is the 6th hit.
    let (h, shared, old, new) = host_before_reorg(dir.path(), FailpointName::AfterStage, 6);
    let _ = h.reorg_or_restore_bytes(3, new.clone(), old.clone());
    assert!(h.tip().is_err());
    drop(h);
    assert_eq!(staged_files(dir.path()).len(), 3);
    let h = start(dir.path());
    assert_eq!(tip(&h), 5, "the engine never committed the reorg");
    let old_chain = the_new_chain(&shared, &old);
    assert_servable_prefix(&h, &old_chain, "after_stage in a reorg");
    assert!(staged_files(dir.path()).is_empty());
    match h.reorg_or_restore_bytes(3, new.clone(), old).unwrap() {
        crate::chain_storage::chain_model_driver::DrivenReorg::Switched(_) => {},
        other => panic!("the reorg applies after the restart: {other:?}"),
    }
    assert_servable_prefix(&h, &the_new_chain(&shared, &new), "and then the reorg");
    assert!(staged_files(dir.path()).is_empty(), "promoted, nothing left staged");
}

/// Story 25.11: while a reorg is in progress (held here with the chain already on the new branch and the command not ended) a status
/// report is told the tip held before, at once, with `switching`; `tip()` still waits for the thread and then reads the new tip. Outside a
/// branch command, after a refused reorg and after the thread died in one, nothing is shown.
#[test]
fn story_25_11_a_report_is_answered_during_a_reorg_and_every_other_read_waits() {
    use std::sync::mpsc;
    let dir = tempfile::tempdir().unwrap();
    let (h, _, old, new) = host_before_reorg(dir.path(), FailpointName::AfterStage, 99);
    let before = h.tip().unwrap().expect("a tip");
    assert_eq!(before.height, 5);
    assert_eq!(h.report_tip_while_busy(), None, "idle: ask the thread");

    let h = std::sync::Arc::new(h);
    let (held, release) = h.hold_next_reorg_for_test();
    let reorg = {
        let (h, new, old) = (h.clone(), new.clone(), old.clone());
        std::thread::spawn(move || h.reorg_or_restore_bytes(3, new, old).map(|_| ()))
    };
    held.recv_timeout(Duration::from_secs(60)).expect("the reorg reached the hold");

    let busy = h.report_tip_while_busy().expect("shown while the reorg runs");
    assert_eq!((busy.tip, busy.switching, busy.health), (Some(before), true, DriverHealth::Healthy));
    let (waiting_tx, waiting_rx) = mpsc::channel();
    let waiter = {
        let h = h.clone();
        std::thread::spawn(move || waiting_tx.send(h.tip()))
    };
    assert!(matches!(waiting_rx.recv_timeout(Duration::from_millis(300)), Err(mpsc::RecvTimeoutError::Timeout)), "tip() waits");

    release.send(()).unwrap();
    reorg.join().unwrap().expect("the reorg");
    assert_eq!(h.report_tip_while_busy(), None, "cleared before the caller of the reorg has its reply");
    let after = waiting_rx.recv_timeout(Duration::from_secs(60)).expect("answered").unwrap().expect("a tip");
    assert_eq!(after.height, 6, "the waiting read is told the new chain");
    waiter.join().unwrap().unwrap();

    // Weighing and header checks clear what they showed, whether they accept or refuse.
    assert!(h.choose_fork_bytes(3, old.clone()).is_err(), "the lighter branch is refused");
    assert_eq!(h.report_tip_while_busy(), None);

    // A thread that dies inside a reorg leaves nothing shown: every later read asks it and is told it is gone.
    let dir = tempfile::tempdir().unwrap();
    let (h, _, old, new) = host_before_reorg(dir.path(), FailpointName::MidReorgAfterCommit, 1);
    let _ = h.reorg_or_restore_bytes(3, new, old);
    assert!(h.tip().is_err(), "the host died at the kill point");
    assert_eq!(h.report_tip_while_busy(), None);
}

/// With no kill, a reorg leaves exactly the new branch's copies and no staged file; a refused one leaves the old copies.
#[test]
fn agc_2_10_a_reorg_without_a_kill_promotes_every_staged_body_and_a_refused_one_discards_them() {
    let dir = tempfile::tempdir().unwrap();
    let (h, shared, old, new) = host_before_reorg(dir.path(), FailpointName::AfterStage, 99);
    // A refused branch (a bad note root in its last block): old copies stay, nothing stays staged.
    let mut bad_twin = twin();
    for b in &shared {
        bad_twin.apply_block(&AgcBlock::from_bytes(b).unwrap()).unwrap();
    }
    let mut bad = extend(&mut bad_twin, 2, 400);
    bad.push(build(&mut bad_twin, Build { note_root: Some(small(777)), ..Build::new(Vec::new(), 402) }));
    match h.reorg_or_restore_bytes(3, bytes_of(&bad), old.clone()).unwrap() {
        crate::chain_storage::chain_model_driver::DrivenReorg::Refused { restored, .. } => assert!(restored),
        other => panic!("{other:?}"),
    }
    assert!(staged_files(dir.path()).is_empty(), "{:?}", staged_files(dir.path()));
    assert_servable_prefix(&h, &the_new_chain(&shared, &old), "a refused reorg");
    match h.reorg_or_restore_bytes(3, new.clone(), old).unwrap() {
        crate::chain_storage::chain_model_driver::DrivenReorg::Switched(_) => {},
        other => panic!("{other:?}"),
    }
    assert!(staged_files(dir.path()).is_empty());
    assert_servable_prefix(&h, &the_new_chain(&shared, &new), "a switched reorg");
}

// ---- I-10: a junk block costs no disk write ----------------------------------------------------------------------------------------

/// A block without its proof of work never reaches the stage: with the kill armed at `after_stage`, the host SURVIVES the refusal
/// (had the junk been staged, it would have died there).
#[test]
fn agc_2_10_a_block_that_fails_the_header_gate_is_never_staged() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(3);
    let h = start_armed(dir.path(), FailpointName::AfterStage, 1);
    h.apply_genesis().unwrap();
    let mut junk = AgcBlock::from_bytes(&blocks[0]).unwrap();
    junk.header.nonce = junk.header.nonce.wrapping_add(1);
    assert!(h.apply_block_bytes(junk.to_bytes().unwrap()).is_err());
    assert!(h.tip().is_ok(), "the host did not reach the stage");
    assert!(staged_files(dir.path()).is_empty());
    // Not even the wrong parent: block 2 on the genesis.
    assert!(h.apply_block_bytes(blocks[1].clone()).is_err());
    assert!(h.tip().is_ok() && staged_files(dir.path()).is_empty());
}

/// ⛔ I-10: an AUTHENTIC header resent with a body that is not the one it commits to (`body_root`) is never staged, so one proof of work
/// cannot buy any number of staged writes. With the kill armed at `after_stage` the host survives every variant.
#[test]
fn agc_2_10_an_authentic_header_with_a_foreign_body_is_never_staged() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(3);
    let h = start_armed(dir.path(), FailpointName::AfterStage, 1);
    h.apply_genesis().unwrap();
    let header_len = crate::agc_service::header_gate::header_bytes_of(&blocks[0]).unwrap().len();
    for flip in 0..3usize {
        let mut junk = blocks[0].clone();
        // The last bytes of the coinbase's tag field: the header (and its proof of work) is untouched, the body is not its own.
        junk[header_len + 63 - flip] ^= 1;
        assert!(h.apply_block_bytes(junk).is_err(), "variant {flip} is refused");
        assert!(h.tip().is_ok(), "variant {flip}: the host did not reach the stage");
        assert!(staged_files(dir.path()).is_empty());
    }
    // The honest block with the same header still applies (the variants were not charged to it) and is served.
    drop(h);
    let h = start(dir.path());
    assert_eq!(h.apply_block_bytes(blocks[0].clone()).unwrap().height, 1);
    assert_servable_prefix(&h, &blocks, "after the foreign bodies");
}

/// A block whose header is authentic but whose body the engine refuses IS staged (it passed the gate) and the staged file is deleted.
#[test]
fn agc_2_10_a_block_the_engine_refuses_leaves_no_staged_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = twin();
    let bad = build(&mut t, Build { note_root: Some(small(777)), ..Build::new(Vec::new(), 10) });
    let good = chain_bytes(1);
    let h = start(dir.path());
    h.apply_genesis().unwrap();
    assert!(h.apply_block_bytes(bad.to_bytes().unwrap()).is_err());
    assert!(staged_files(dir.path()).is_empty(), "{:?}", staged_files(dir.path()));
    assert_eq!(tip(&h), 0);
    assert_eq!(h.apply_block_bytes(good[0].clone()).unwrap().height, 1);
    assert_servable_prefix(&h, &good, "after a refused block");
}

// ---- Startup: adoption by hash only, the sweep, the heal, the refusal -----------------------------------------------------------

/// ⛔ A staged file is adopted ONLY if its header hash is the chain index's record. A staged file carrying ANOTHER block's bytes (under the
/// right height name, and under a hash name that is not its hash) is dropped, and the hole it would have filled is healed.
#[test]
fn agc_2_10_a_staged_file_is_never_adopted_by_name_alone() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(4);
    {
        let h = start(dir.path());
        h.apply_genesis().unwrap();
        for b in &blocks[..3] {
            h.apply_block_bytes(b.clone()).unwrap();
        }
    }
    std::fs::remove_file(blocks_dir(dir.path()).join(format!("{:020}.agcblock", 3))).unwrap();
    let mut store = KeptBlockStore::in_directory(blocks_dir(dir.path())).unwrap();
    store.stage(StageKey::Height(3), &blocks[0]).unwrap(); // block 1's bytes under block 3's name
    store.stage(StageKey::Hash([7; 32]), &blocks[1]).unwrap(); // block 2's bytes under a hash that is not theirs
    drop(store);
    let h = start(dir.path());
    let r = h.kept_block_report().unwrap();
    assert!(r.adopted.is_empty() && r.missing == vec![3] && r.dropped_staged == 2, "{r:?}");
    assert_eq!(r.rewound_to, Some(2), "{r:?}");
    assert_eq!(tip(&h), 2);
    assert!(staged_files(dir.path()).is_empty());
    assert_servable_prefix(&h, &blocks, "a mis-named staged file");
}

/// A staged file above the tip is swept (a block staged and never committed).
#[test]
fn agc_2_10_a_staged_file_above_the_tip_is_swept() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(3);
    {
        let h = start(dir.path());
        h.apply_genesis().unwrap();
        h.apply_block_bytes(blocks[0].clone()).unwrap();
    }
    let mut store = KeptBlockStore::in_directory(blocks_dir(dir.path())).unwrap();
    store.stage(StageKey::Height(9), &blocks[2]).unwrap();
    drop(store);
    let h = start(dir.path());
    assert_eq!(h.kept_block_report().unwrap().dropped_staged, 1);
    assert!(staged_files(dir.path()).is_empty());
    assert_servable_prefix(&h, &blocks, "a stray staged file");
}

/// A hole in the middle heals to the last servable height (the blocks above it are re-applied by sync, not served around).
#[test]
fn agc_2_10_a_hole_in_the_middle_heals_to_the_last_servable_height() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(5);
    {
        let h = start(dir.path());
        h.apply_genesis().unwrap();
        for b in &blocks {
            h.apply_block_bytes(b.clone()).unwrap();
        }
    }
    std::fs::remove_file(blocks_dir(dir.path()).join(format!("{:020}.agcblock", 3))).unwrap();
    let h = start(dir.path());
    assert_eq!(tip(&h), 2);
    assert!(!blocks_dir(dir.path()).join(format!("{:020}.agcblock", 4)).exists(), "the files above the new tip are forgotten");
    assert_servable_prefix(&h, &blocks, "a hole at 3 of 5");
    for b in &blocks[2..] {
        h.apply_block_bytes(b.clone()).unwrap();
    }
    assert_eq!(tip(&h), 5);
    assert_servable_prefix(&h, &blocks, "re-applied");
}

/// ⛔ A hole the node may not heal (the rewind is refused: below the retention floor here) is NOT clean, the node is NOT `healthy`, and
/// the health string names the operator command.
#[test]
fn agc_2_10_a_hole_that_cannot_be_healed_is_refused_loudly_and_is_never_healthy() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(4);
    {
        let h = start(dir.path());
        h.apply_genesis().unwrap();
        for b in &blocks {
            h.apply_block_bytes(b.clone()).unwrap();
        }
    }
    std::fs::remove_file(blocks_dir(dir.path()).join(format!("{:020}.agcblock", 2))).unwrap();
    let (r, d) = (rules_true(), dir.path().to_path_buf());
    let h = ChainModelHost::start_with_blocks(dir.path().join("agc_state"), Some(blocks_dir(dir.path())), Failpoint::default(), move || {
        let mut m = ChainModel::select(NET, r, &d, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())?;
        {
            let ChainModel::Agc(s) = &mut m;
            s.hooks.rewind_floor_override = Some(2); // the rewind to 1 is below the floor
        }
        Ok(m)
    })
    .unwrap();
    let report = h.kept_block_report().unwrap();
    assert!(!report.is_clean() && report.rewound_to.is_none(), "{report:?}");
    assert!(report.refused.as_deref().is_some_and(|s| s.contains("--repair-agc-state")), "names the operator command: {report:?}");
    assert_eq!(tip(&h), 4, "nothing was rewound");
    match ChainModelDriver::health(&h).unwrap() {
        DriverHealth::Stuck(why) => assert!(why.contains("cannot serve") && why.contains("[2]"), "{why}"),
        other => panic!("a node that holds a height it cannot serve is not healthy: {other:?}"),
    }
}

/// The in-memory store (tests, a node with no directory) stages and promotes the same way.
#[test]
fn agc_2_10_the_memory_store_stages_and_promotes_like_the_directory_store() {
    let mut s = KeptBlockStore::in_memory();
    s.stage(StageKey::Height(1), b"one").unwrap();
    assert_eq!(s.get(1).unwrap(), None, "a staged block is not a kept block");
    s.promote(StageKey::Height(1), 1, &Failpoint::default()).unwrap();
    assert_eq!(s.get(1).unwrap().as_deref(), Some(&b"one"[..]));
    s.stage(StageKey::Hash([1; 32]), b"x").unwrap();
    assert_eq!(s.discard_all_staged().unwrap(), 1);
}

// ---- review patches --------------------------------------------------------------------------------------------------------

/// A REORG whose branch fails the header gate (a bumped nonce) is never staged: with the kill armed at `after_stage` the host survives
/// the refusal (the reorg's own stage would be the 6th hit, so arm for it), and nothing stays staged.
#[test]
fn agc_2_10_a_reorg_branch_that_fails_the_header_gate_is_never_staged() {
    let dir = tempfile::tempdir().unwrap();
    let (h, shared, old, new) = host_before_reorg(dir.path(), FailpointName::AfterStage, 6);
    let mut junk = new.clone();
    let mut blk = AgcBlock::from_bytes(&junk[2]).unwrap();
    blk.header.nonce = blk.header.nonce.wrapping_add(1);
    junk[2] = blk.to_bytes().unwrap();
    assert!(
        !matches!(
            h.reorg_or_restore_bytes(3, junk, old.clone()),
            Ok(crate::chain_storage::chain_model_driver::DrivenReorg::Switched(_))
        ),
        "a branch without its proof of work does not switch"
    );
    assert!(h.tip().is_ok(), "the host did not reach the stage");
    assert!(staged_files(dir.path()).is_empty(), "{:?}", staged_files(dir.path()));
    assert_servable_prefix(&h, &the_new_chain(&shared, &old), "after a junk branch");
}

/// The spec is parsed WITHOUT touching the process environment: other tests' hosts read `AGC_FAILPOINT` at their start, and a test
/// that set it would arm their kill points.
#[test]
fn agc_2_10_failpoint_env_parsing() {
    let parse = Failpoint::parse;
    for (name, point) in [
        ("after_stage", FailpointName::AfterStage),
        ("after_engine_commit", FailpointName::AfterEngineCommit),
        ("after_rename_before_dirsync", FailpointName::AfterRenameBeforeDirsync),
        ("mid_reorg_after_commit", FailpointName::MidReorgAfterCommit),
        ("mid_reorg_after_truncate", FailpointName::MidReorgAfterTruncate),
    ] {
        assert_eq!(parse(Some(name)).unwrap().armed_point(), Some((point, 1)), "{name}");
        assert_eq!(parse(Some(&format!("{name}:4"))).unwrap().armed_point(), Some((point, 4)), "{name}:4");
    }
    assert!(parse(Some("no_such_point")).is_err());
    assert!(parse(Some("after_stage:x")).is_err());
    assert!(parse(Some("after_stage:-1")).is_err());
    assert!(parse(Some("after_stage:0")).is_err(), "a count of 0 is refused, never silently raised to 1");
    assert!(std::panic::catch_unwind(|| Failpoint::armed(FailpointName::AfterStage, 0)).is_err(), "nor by `armed`");
    assert!(!parse(Some("")).unwrap().is_armed());
    assert!(!parse(None).unwrap().is_armed());
}

#[test]
fn agc_2_10_a_failpoint_is_armed_on_localnet_only() {
    use crate::chain_storage::agc_selector::failpoint_from;
    use tari_common::configuration::Network;
    let spec = || Failpoint::parse(Some("after_engine_commit:2"));
    assert_eq!(failpoint_from(Network::LocalNet, spec()).armed_point(), Some((FailpointName::AfterEngineCommit, 2)));
    for n in [Network::MainNet, Network::TestNet] {
        assert!(!failpoint_from(n, spec()).is_armed(), "{n}");
    }
    assert!(!failpoint_from(Network::LocalNet, Failpoint::parse(Some("bogus"))).is_armed(), "a bad spec arms nothing");
}

/// ⛔ I-10, the reorg path: a branch whose headers are authentic (chain + proof of work) but one of whose bodies is not the one its
/// header commits to (`body_root`) is never staged. Armed at the reorg's own stage (the 6th hit), the host survives.
#[test]
fn agc_2_10_a_reorg_branch_with_a_foreign_body_is_never_staged() {
    let dir = tempfile::tempdir().unwrap();
    let (h, shared, old, new) = host_before_reorg(dir.path(), FailpointName::AfterStage, 6);
    let mut junk = new.clone();
    let header_len = crate::agc_service::header_gate::header_bytes_of(&junk[2]).unwrap().len();
    junk[2][header_len + 63] ^= 1;
    assert!(
        !matches!(
            h.reorg_or_restore_bytes(3, junk, old.clone()),
            Ok(crate::chain_storage::chain_model_driver::DrivenReorg::Switched(_))
        ),
        "a branch with a foreign body does not switch"
    );
    assert!(h.tip().is_ok(), "the host did not reach the stage");
    assert!(staged_files(dir.path()).is_empty(), "{:?}", staged_files(dir.path()));
    assert_servable_prefix(&h, &the_new_chain(&shared, &old), "after a foreign-body branch");
}

fn host_with(dir: &std::path::Path, n: u64) -> Vec<Vec<u8>> {
    let blocks = chain_bytes(n);
    let h = start(dir);
    h.apply_genesis().unwrap();
    for b in &blocks {
        h.apply_block_bytes(b.clone()).unwrap();
    }
    blocks
}

fn assert_refused_not_rewound(h: &ChainModelHost, tip_was: u64, what: &str) {
    let r = h.kept_block_report().unwrap();
    assert!(r.refused.is_some() && r.rewound_to.is_none() && !r.is_clean(), "{what}: {r:?}");
    assert_eq!(tip(h), tip_was, "{what}: nothing was rewound");
    assert!(matches!(ChainModelDriver::health(h).unwrap(), DriverHealth::Stuck(_)), "{what}: never healthy");
}

/// ⛔ A kept file that cannot be READ (here: a directory where the file should be, so the read fails with EISDIR) is not a hole: the
/// file may be good. Nothing is swept and nothing is rewound; the node says it cannot vouch for what it serves.
#[test]
fn agc_2_10_an_unreadable_kept_file_is_never_a_reason_to_rewind() {
    let dir = tempfile::tempdir().unwrap();
    host_with(dir.path(), 5);
    let f = blocks_dir(dir.path()).join(format!("{:020}.agcblock", 3));
    std::fs::remove_file(&f).unwrap();
    std::fs::create_dir(&f).unwrap();
    let mut s = KeptBlockStore::in_directory(blocks_dir(dir.path())).unwrap();
    s.stage(StageKey::Height(9), b"a stray").unwrap();
    let h = start(dir.path());
    assert_refused_not_rewound(&h, 5, "an unreadable kept file");
    assert_eq!(staged_files(dir.path()).len(), 1, "nothing was swept");
    assert!(blocks_dir(dir.path()).join(format!("{:020}.agcblock", 5)).exists(), "nothing above it was forgotten");
}

/// ⛔ A staged copy that IS the committed block but cannot be promoted (the directory is read-only) may be the only copy: it is neither
/// swept nor replaced by a rewind.
#[test]
fn agc_2_10_a_matching_staged_copy_that_cannot_be_adopted_is_kept_and_nothing_is_rewound() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let blocks = host_with(dir.path(), 5);
    let bd = blocks_dir(dir.path());
    std::fs::write(bd.join(format!("{:020}.agcblock", 3)), &blocks[1]).unwrap(); // the wrong block at 3
    KeptBlockStore::in_directory(&bd).unwrap().stage(StageKey::Height(3), &blocks[2]).unwrap();
    std::fs::set_permissions(&bd, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(bd.join("probe"), b"").is_ok() {
        // Running as a user the permission bits do not bind (root): the rename cannot be made to fail this way.
        std::fs::set_permissions(&bd, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let h = start(dir.path());
    // The startup check runs on the host's thread after `start` returns; the report is answered only once it is done.
    let _ = h.kept_block_report().unwrap();
    std::fs::set_permissions(&bd, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert_refused_not_rewound(&h, 5, "an unadoptable staged copy");
    assert_eq!(staged_files(dir.path()), vec![format!("{:020}.staged", 3)], "the only good copy is kept");
}

/// ⛔ An in-memory store holds nothing from before this start, so its emptiness is never a reason to rewind committed history.
#[test]
fn agc_2_10_an_in_memory_store_never_rewinds_committed_history() {
    let dir = tempfile::tempdir().unwrap();
    host_with(dir.path(), 4);
    let (r, d) = (rules_true(), dir.path().to_path_buf());
    let h = ChainModelHost::start_with_blocks(dir.path().join("agc_state"), None, Failpoint::default(), move || {
        ChainModel::select(NET, r, &d, LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default())
    })
    .unwrap();
    assert_refused_not_rewound(&h, 4, "a memory store over a committed chain");
}

#[test]
fn agc_2_10_the_staged_sweep_counts_what_it_removed_and_ignores_other_files() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = KeptBlockStore::in_directory(blocks_dir(dir.path())).unwrap();
    s.put(1, b"kept").unwrap();
    s.stage(StageKey::Height(2), b"a").unwrap();
    s.stage(StageKey::Hash([3; 32]), b"b").unwrap();
    assert_eq!(s.discard_all_staged().unwrap(), 2);
    assert_eq!(s.get(1).unwrap().as_deref(), Some(&b"kept"[..]));
    assert!(staged_files(dir.path()).is_empty());
}

// ---- Story 2.15: the residuals of Story 2.10 ----------------------------------------------------------------------------------

/// ⛔ DW-309 (I-10): a block the engine has refused is on the bad-block list, and a RESEND of it writes nothing. The failpoint is armed at
/// the SECOND `after_stage`: the first refusal is staged (it passed the gate) and survives; had the resend been staged the host would die.
#[test]
fn agc_2_15_a_resend_of_a_listed_block_stages_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut t = twin();
    let bad = build(&mut t, Build { note_root: Some(small(777)), ..Build::new(Vec::new(), 10) }).to_bytes().unwrap();
    let h = start_armed(dir.path(), FailpointName::AfterStage, 2);
    h.apply_genesis().unwrap();
    assert!(h.apply_block_bytes(bad.clone()).is_err(), "the first send is refused by the engine");
    assert!(h.tip().is_ok(), "the first send was staged and the host survived the first hit");
    // The block really is on the list (so the resend below is stopped by the list, not by something else): the same refusal, on a twin.
    let mut listing = twin();
    assert!(listing.apply_block_bytes(&bad).is_err());
    assert!(listing.is_bad_block_bytes(&bad), "a refused block is listed");
    for resend in 0..3 {
        assert!(h.apply_block_bytes(bad.clone()).is_err(), "resend {resend} is refused");
        assert!(h.tip().is_ok(), "resend {resend}: the host did not reach the stage");
        assert!(staged_files(dir.path()).is_empty());
    }
}

/// DW-306: a stage that cannot be written and a keep that cannot be written (the directory is read-only) leave a committed height the
/// node cannot serve, and `health` says `Stuck`, not `Healthy`.
#[test]
fn agc_2_15_a_block_that_cannot_be_kept_makes_health_stuck() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(2);
    let h = start(dir.path());
    h.apply_genesis().unwrap();
    h.apply_block_bytes(blocks[0].clone()).unwrap();
    // Restores the directory's permissions however the test ends, so a panic does not leave a tempdir that cannot be removed.
    struct Writable(std::path::PathBuf);
    impl Drop for Writable {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }
    let bd = Writable(blocks_dir(dir.path()));
    std::fs::set_permissions(&bd.0, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(bd.0.join("probe"), b"").is_ok() {
        eprintln!("SKIPPED agc_2_15_a_block_that_cannot_be_kept_makes_health_stuck: running as root, the permission bits do not bind (DW-317)");
        return;
    }
    assert!(h.apply_block_bytes(blocks[1].clone()).is_ok(), "the engine commits the block; only its kept copy fails");
    let health = ChainModelDriver::health(&h).unwrap();
    drop(bd);
    assert!(matches!(health, DriverHealth::Stuck(_)), "{health:?}");
}

/// DW-307: a kept file above the tip (a kill between a reorg's commit and its `truncate_above`) is forgotten at startup.
#[test]
fn agc_2_15_a_kept_file_planted_above_the_tip_is_swept_at_startup() {
    let dir = tempfile::tempdir().unwrap();
    let blocks = chain_bytes(3);
    {
        let h = start(dir.path());
        h.apply_genesis().unwrap();
        h.apply_block_bytes(blocks[0].clone()).unwrap();
    }
    let planted = blocks_dir(dir.path()).join(format!("{:020}.agcblock", 5));
    std::fs::write(&planted, &blocks[2]).unwrap();
    let h = start(dir.path());
    let _ = h.kept_block_report().unwrap();
    assert!(!planted.exists(), "the file above the tip was forgotten");
    assert_eq!(h.block_bytes_at(5).unwrap(), None);
    assert_servable_prefix(&h, &blocks, "a planted file above the tip");
}

/// DW-309 on the reorg path: a branch containing a bad-listed block stages nothing (`branch_passes_header_gate`). The failpoint is
/// armed at the stage AFTER every apply and the bad block's own stage, so a staged branch would kill the host.
#[test]
fn agc_2_15_a_reorg_branch_containing_a_listed_block_stages_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (shared, old, _new) = forked(3, 2, 3);
    let mut t = twin();
    for b in &shared {
        t.apply_block_bytes(b).unwrap();
    }
    let bad = build(&mut t, Build { note_root: Some(small(777)), ..Build::new(Vec::new(), 10) }).to_bytes().unwrap();
    let mut listing = twin();
    for b in &shared {
        listing.apply_block_bytes(b).unwrap();
    }
    assert!(listing.apply_block_bytes(&bad).is_err());
    assert!(listing.is_bad_block_bytes(&bad), "a refused block is listed");
    // Hits: 3 shared + 1 for the bad block's first (refused, staged) send + 2 old = 6; the reorg's stage would be the 7th.
    let h = start_armed(dir.path(), FailpointName::AfterStage, 7);
    h.apply_genesis().unwrap();
    for b in &shared {
        h.apply_block_bytes(b.clone()).unwrap();
    }
    assert!(h.apply_block_bytes(bad.clone()).is_err(), "the first send is refused, and listed");
    for b in &old {
        h.apply_block_bytes(b.clone()).unwrap();
    }
    // ONE block, built on the shared tip: it chains and carries its proof of work, so only the bad-block list can stop its stage (a
    // longer branch with `bad` spliced in would fail the gate on linkage, with or without the list).
    let branch = vec![bad];
    assert!(
        !matches!(
            h.reorg_or_restore_bytes(3, branch, old.clone()),
            Ok(crate::chain_storage::chain_model_driver::DrivenReorg::Switched(_))
        ),
        "a branch with a listed block does not switch"
    );
    assert!(h.tip().is_ok(), "the host did not reach the stage");
    assert!(staged_files(dir.path()).is_empty(), "{:?}", staged_files(dir.path()));
    assert_servable_prefix(&h, &the_new_chain(&shared, &old), "after a branch with a listed block");
}
