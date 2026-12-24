// Copyright 2026. The AggoraCoin Project
//
// Story 25.4 (DW-2380): a long reorg shows the chain-model watchdog its progress. Ten nodes ended themselves in a 1,420-block reorg
// ("no heartbeat for 120s"): only an APPLIED block beat, and the branch checks and the rewind are as long. Names start `story_25_4_`.
use std::{sync::Arc, time::Instant};

use super::*;
use crate::chain_storage::{
    agc_block_store::{Failpoint, KeptBlockStore, StageKey},
    chain_model_driver::ChainModelFatal,
    chain_model_watchdog::{install, spawn_watchdog, Heartbeat},
};

fn fresh() -> AgcChainState<ModelCheck> {
    let mut s = mem_state(ModelCheck::default());
    s.apply_genesis().expect("genesis");
    s
}

/// `x` and `y` share `common` blocks; then `y` holds `own` of its own and `x` holds `own + 1` others, which are returned.
fn forked(y: &mut AgcChainState<ModelCheck>, common: u64, own: u64) -> Vec<AgcBlock> {
    let mut x = fresh();
    for b in extend(&mut x, common, 10) {
        y.apply_block(&b).expect("common");
    }
    extend(y, own, 100_000);
    extend(&mut x, own + 1, 200_000)
}

fn headers_of(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| borsh::to_vec(&b.header).expect("header")).collect()
}

fn beats_of<T>(f: impl FnOnce() -> T) -> (T, u64) {
    let hb = Arc::new(Heartbeat::new());
    let _installed = install(hb.clone());
    let out = f();
    (out, hb.beats())
}

#[test]
fn story_25_4_a_rewind_beats_once_for_every_block_it_undoes() {
    let mut s = fresh();
    extend(&mut s, 12, 10);
    let (r, beats) = beats_of(|| s.rewind_to(2));
    r.expect("rewind");
    assert!(beats >= 10, "10 blocks undone, {beats} beats");
}

#[test]
fn story_25_4_a_branch_check_beats_once_for_every_header() {
    let mut y = fresh();
    let branch = forked(&mut y, 2, 9);
    let headers = headers_of(&branch);
    // Already measured, as in the reorg command (the sync gate checked them first). A first check beats by building no VM but asking for one
    // (`randomx_factory.rs`); a cached one did not beat at all.
    y.check_headers_bytes(2, &headers).expect("first look");
    let (r, beats) = beats_of(|| y.check_headers_bytes(2, &headers));
    r.expect("headers");
    assert!(beats >= 10, "10 headers checked, {beats} beats");
    let (r, beats) = beats_of(|| y.choose_fork(2, &branch).map(|_| ()));
    r.expect("choice");
    assert!(beats >= 10, "10 blocks checked before the choice, {beats} beats");
}

/// A beat is for a FINISHED unit: a header that is refused, and everything after it, beats nothing.
#[test]
fn story_25_4_a_check_that_stops_beats_only_for_what_it_finished() {
    let mut y = fresh();
    let mut branch = forked(&mut y, 2, 5);
    branch[3].header.timestamp = EpochTime::from(0);
    for i in 4..branch.len() {
        branch[i].header.prev_hash = branch[i - 1].header.hash_for_network(NET);
    }
    let headers = headers_of(&branch[..4]);
    y.check_headers_bytes(2, &headers[..3]).expect("the first three, cached from here on");
    let (r, beats) = beats_of(|| y.check_headers_bytes(2, &headers));
    assert!(r.is_err(), "the fourth header is refused");
    assert_eq!(beats, 3, "three headers passed");
}

/// The beats are for progress only: once a loop stops finishing units, the watchdog fires as before.
#[test]
fn story_25_4_a_loop_that_stands_still_still_fires() {
    let mut s = fresh();
    extend(&mut s, 3, 10);
    let hb = Arc::new(Heartbeat::new());
    hb.set_stall_for_test(std::time::Duration::from_millis(400));
    let fatal = Arc::new(ChainModelFatal::new());
    let _installed = install(hb.clone());
    let _command = hb.command();
    spawn_watchdog(&hb, fatal.clone()).expect("watchdog");
    s.rewind_to(1).expect("rewind");
    assert!(fatal.reason().is_none(), "the rewind made progress");
    std::thread::sleep(std::time::Duration::from_millis(1500));
    assert!(fatal.reason().is_some_and(|r| r.contains("no progress")), "nothing moved since");
}

/// **Measurement, not a check** (`--ignored`): the time each stage of one reorg takes, on a real LMDB store and a real block directory.
/// `AGC_25_4_DEPTH` (default 200) blocks are undone and one more applied. Put `TMPDIR` on a real disk. Blocks are coinbase-only.
#[test]
#[ignore = "a measurement: run by name, --release"]
fn story_25_4_measure_the_stages_of_a_reorg() {
    let n: u64 = std::env::var("AGC_25_4_DEPTH").ok().and_then(|v| v.parse().ok()).unwrap_or(200);
    let dir = tempfile::tempdir().unwrap();
    let mut y = AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir.path().join("db"), LMDBConfig::default()).unwrap()),
        ModelCheck::default(),
        randomx(),
    )
    .expect("open");
    y.apply_genesis().expect("genesis");
    let branch = forked(&mut y, 2, n);
    let mut blocks = KeptBlockStore::in_directory(&dir.path().join("blocks")).unwrap();
    let headers = headers_of(&branch);
    let bytes: Vec<Vec<u8>> = branch.iter().map(|b| b.to_bytes().expect("bytes")).collect();
    let keys: Vec<StageKey> = branch.iter().map(|b| StageKey::Hash(b.header.hash_for_network(NET).as_slice().try_into().unwrap())).collect();
    let timed = |what: &str, units: usize, f: &mut dyn FnMut()| {
        let t = Instant::now();
        f();
        let s = t.elapsed().as_secs_f64();
        println!("story_25_4 {what}: {units} units, {s:.2} s, {:.2} ms each", s * 1000.0 / units as f64);
    };
    let len = branch.len();
    timed("header check, first time (RandomX)", len, &mut || y.check_headers_bytes(2, &headers).expect("headers"));
    timed("header check, cached", len, &mut || y.check_headers_bytes(2, &headers).expect("headers"));
    timed("stage block to disk", len, &mut || {
        for (k, b) in keys.iter().zip(&bytes) {
            blocks.stage(*k, b).expect("stage");
        }
    });
    let mut choice = None;
    timed("fork choice (cached headers)", len, &mut || choice = Some(y.choose_fork(2, &branch).expect("choice")));
    timed("undo block", n as usize, &mut || y.rewind_to(2).expect("rewind"));
    timed("apply block", len, &mut || {
        for b in &branch {
            y.apply_block(b).expect("apply");
        }
    });
    timed("promote staged block", len, &mut || {
        for (i, k) in keys.iter().enumerate() {
            blocks.promote(*k, 3 + i as u64, &Failpoint::default()).expect("promote");
        }
    });
}
