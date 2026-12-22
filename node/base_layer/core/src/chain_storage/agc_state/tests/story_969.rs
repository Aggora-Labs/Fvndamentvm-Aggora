// Copyright 2026. The AggoraCoin Project
//
// DW-969 (high): **the sync credits verified work per header-gate chunk.** A first round of up to `MAX_BRANCH_LEN` (1,440) headers used to
// be proved in ONE call of the engine's header gate and credited only after the whole call, so a modest CPU (or ten RandomX VMs on one box)
// ran past D-216's 15 s with no verified progress and the sync lost the gate as `NoWork`. `sync_inner` now judges CUMULATIVE PREFIXES of
// `HEADER_GATE_CHUNK` headers and credits each prefix's NEW headers as it passes. Not consensus: no header, rule or wire byte moves.
//
// The nodes are REAL `ChainModelHost`s over LMDB; the peer is the real `AgcSyncRpcService` in process; the only double is a `Spy` driver
// that records every call of the header gate (length, progress at the time) and may refuse or delay the call it is told to.
use std::{
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
        Mutex,
    },
    time::{Duration, Instant},
};

use super::*;
use crate::{
    base_node::sync::agc_sync::{AgcSyncError, AgcSynchronizer, HEADER_GATE_CHUNK},
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{
            ChainModelDriver,
            DriverError,
            DrivenBlock,
            DrivenForkChoice,
            DrivenReorg,
            DrivenTemplate,
            DrivenTip,
            DriverHealth,
        },
    },
};

/// What the spy does to the header-gate call with this 0-based index.
enum Act {
    Pass,
    Fail(fn() -> AgcStateError),
    /// Delegate, then hold the host thread this long first (a slow RandomX gate).
    Slow(Duration),
}

struct Spy {
    inner: Arc<ChainModelHost>,
    /// `(prefix length, progress counter when the call began)` per call.
    calls: Mutex<Vec<(usize, u64)>>,
    progress: Arc<AtomicU64>,
    plan: Box<dyn Fn(usize) -> Act + Send + Sync>,
}

impl Spy {
    fn new(inner: &Arc<ChainModelHost>, progress: &Arc<AtomicU64>, plan: impl Fn(usize) -> Act + Send + Sync + 'static) -> Arc<Self> {
        Arc::new(Self { inner: inner.clone(), calls: Default::default(), progress: progress.clone(), plan: Box::new(plan) })
    }

    fn lens(&self) -> Vec<usize> {
        self.calls.lock().unwrap().iter().map(|c| c.0).collect()
    }
}

impl ChainModelDriver for Spy {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        self.inner.tip()
    }
    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        ChainModelDriver::apply_genesis(self.inner.as_ref())
    }
    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        self.inner.apply_block_bytes(bytes)
    }
    fn max_block_bytes(&self) -> Result<u128, DriverError> {
        self.inner.max_block_bytes()
    }
    fn choose_fork_bytes(&self, f: u64, b: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        self.inner.choose_fork_bytes(f, b)
    }
    fn reorg_or_restore_bytes(&self, f: u64, n: Vec<Vec<u8>>, o: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        self.inner.reorg_or_restore_bytes(f, n, o)
    }
    fn build_template(&self, c: Vec<u8>, h: usize) -> Result<DrivenTemplate, DriverError> {
        self.inner.build_template(c, h)
    }
    fn health(&self) -> Result<DriverHealth, DriverError> {
        ChainModelDriver::health(self.inner.as_ref())
    }
    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        self.inner.tip_claim()
    }
    fn work_at(&self, h: u64) -> Result<Option<u128>, DriverError> {
        self.inner.work_at(h)
    }
    fn hash_at(&self, h: u64) -> Result<Option<FixedHash>, DriverError> {
        self.inner.hash_at(h)
    }
    fn block_bytes_at(&self, h: u64) -> Result<Option<Vec<u8>>, DriverError> {
        self.inner.block_bytes_at(h)
    }
    fn header_bytes_at(&self, h: u64) -> Result<Option<(Vec<u8>, u64)>, DriverError> {
        self.inner.header_bytes_at(h)
    }
    fn pruning_floor(&self) -> Result<Option<u64>, DriverError> {
        self.inner.pruning_floor()
    }
    fn check_headers_bytes_from(&self, fork: u64, headers: Vec<Vec<u8>>, from: Option<Vec<u8>>) -> Result<(), DriverError> {
        let index = {
            let mut calls = self.calls.lock().unwrap();
            calls.push((headers.len(), self.progress.load(Ordering::SeqCst)));
            calls.len() - 1
        };
        match (self.plan)(index) {
            Act::Pass => {},
            Act::Fail(e) => return Err(DriverError::Model(Box::new(e()))),
            Act::Slow(d) => std::thread::sleep(d),
        }
        self.inner.check_headers_bytes_from(fork, headers, from)
    }
}

fn host_over(dir: &std::path::Path, blocks: &[AgcBlock]) -> Arc<ChainModelHost> {
    let h = Arc::new(ChainModelHost::start(NET, rules(), dir, LMDBConfig::default(), randomx()).expect("start"));
    // (The shared factory: the VM for the test seed is built once per binary, so a timing test measures the gate and not the VM build.)
    h.apply_genesis().expect("genesis");
    for b in blocks {
        h.apply_block_bytes(b.to_bytes().unwrap()).expect("a valid block");
    }
    h
}

struct World {
    /// The peer that has `common + a_rest`.
    a: Arc<ChainModelHost>,
    /// The syncing node, which has `common + b_rest`.
    b: Arc<ChainModelHost>,
    _dirs: (tempfile::TempDir, tempfile::TempDir),
}

/// Two nodes sharing `common` blocks, then the peer holds `a_rest` more and the syncing node `b_rest` of its own.
fn world(common: u64, a_rest: u64, b_rest: u64) -> World {
    let mut twin = state_over(randomx());
    let shared = extend(&mut twin, common, 10);
    let a_tail = extend(&mut twin, a_rest, 1_000);
    let mut twin_b = state_over(randomx());
    for b in &shared {
        twin_b.apply_block(b).unwrap();
    }
    let b_tail = extend(&mut twin_b, b_rest, 900_000);
    let dirs = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = host_over(dirs.0.path(), &[shared.clone(), a_tail].concat());
    let b = host_over(dirs.1.path(), &[shared, b_tail].concat());
    World { a, b, _dirs: dirs }
}

fn state_over(factory: RandomXFactory) -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), factory).expect("open");
    s.apply_genesis().expect("genesis");
    s
}

fn new_progress() -> Arc<AtomicU64> {
    Arc::new(AtomicU64::new(0))
}

async fn run(spy: &Arc<Spy>, a: &Arc<ChainModelHost>, progress: &Arc<AtomicU64>) -> Result<crate::base_node::sync::agc_sync::AgcSyncOutcome, AgcSyncError> {
    let peer = super::story_2_6j::ServicePeer::new(a);
    AgcSynchronizer::new(spy.clone()).sync_with_progress(&peer, None, progress.clone()).await
}

fn bad_pow() -> AgcStateError {
    AgcStateError::Header(crate::validation::ValidationError::BlockHeaderError(
        tari_node_components::blocks::BlockHeaderValidationError::ProofOfWorkError(
            tari_transaction_components::tari_proof_of_work::PowError::InvalidProofOfWork,
        ),
    ))
}

fn seed_refused() -> AgcStateError {
    AgcStateError::SeedNotAdmitted { reason: "the sender's new-seed budget is spent" }
}

fn too_deep() -> AgcStateError {
    AgcStateError::RewindTooDeep { depth: 3, max: 2 }
}

fn expected_lens(want: usize) -> Vec<usize> {
    let c = HEADER_GATE_CHUNK as usize;
    let mut v: Vec<usize> = (1..=want / c).map(|i| i * c).collect();
    if want % c != 0 {
        v.push(want);
    }
    v
}

// ---- 1: progress per verified chunk -----------------------------------------------------------------------------------------

/// ⭐ A whole-length (1,440-header) first round: the gate is called with growing prefixes, the progress counter holds the headers verified
/// BEFORE each call (chunk by chunk, never the whole batch at the end), and the total credited for headers is exactly `want`.
#[tokio::test]
async fn sync_credits_progress_per_verified_header_chunk() {
    let want = 1_440usize;
    let w = world(0, want as u64, 0);
    let progress = new_progress();
    let spy = Spy::new(&w.b, &progress, |_| Act::Pass);
    let out = run(&spy, &w.a, &progress).await.expect("the sync succeeds");
    assert_eq!(out.tip.height, want as u64);
    assert_eq!(spy.lens(), expected_lens(want), "cumulative prefixes of {HEADER_GATE_CHUNK}, the last the whole batch");
    let seen: Vec<u64> = spy.calls.lock().unwrap().iter().map(|c| c.1).collect();
    let lens = spy.lens();
    let credit_before: Vec<u64> = std::iter::once(0).chain(lens[..lens.len() - 1].iter().map(|l| *l as u64)).collect();
    assert_eq!(seen, credit_before, "each call began with exactly the previous chunks credited, nothing double counted");
    // Headers credited once each (want), plus one per body.
    assert_eq!(progress.load(Ordering::SeqCst), 2 * want as u64);
}

// ---- 2: each header is hashed once ------------------------------------------------------------------------------------------

#[test]
fn gate_is_passed_with_cumulative_prefixes_and_each_header_is_hashed_once() {
    let mut twin = state_over(RandomXFactory::new(2));
    let headers: Vec<Vec<u8>> = extend(&mut twin, 300, 10).iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect();
    let s = state_over(randomx());
    let pow = s.hooks.pow_verifications.get();
    for end in expected_lens(headers.len()) {
        s.check_headers_bytes(0, &headers[..end]).expect("a prefix of a valid branch passes");
    }
    assert_eq!(s.hooks.pow_verifications.get() - pow, 300, "every header paid RandomX exactly once across the prefix calls");
}

// ---- 3: a bad proof of work in chunk k --------------------------------------------------------------------------------------

/// A peer that serves valid chunks and then an invalid one is refused as `BadProofOfWork` (never pardoned) and is credited only for the
/// valid prefix.
#[tokio::test]
async fn a_bad_proof_of_work_in_chunk_k_is_bad_proof_of_work_and_credits_chunks_before_it() {
    let w = world(0, 300, 0);
    let progress = new_progress();
    let spy = Spy::new(&w.b, &progress, |i| if i == 1 { Act::Fail(bad_pow) } else { Act::Pass });
    let err = run(&spy, &w.a, &progress).await.expect_err("chunk 2 is refused");
    assert!(matches!(err, AgcSyncError::BadProofOfWork(_)), "{err:?}");
    assert_eq!(spy.lens(), vec![HEADER_GATE_CHUNK as usize, 2 * HEADER_GATE_CHUNK as usize], "the sync ended at the bad chunk");
    assert_eq!(progress.load(Ordering::SeqCst), HEADER_GATE_CHUNK, "credited for the first chunk's verified headers and no more");
    assert_eq!(w.b.tip().unwrap().unwrap().height, 0, "nothing applied");
}

// ---- 4: cannot-follow does not end the loop ---------------------------------------------------------------------------------

/// "This node cannot follow the split" in the FIRST chunk is not the peer's fault and does not stop the proving: the later prefixes are still
/// judged (the headers handed on are all proved) and the branch reaches fork choice whole.
#[tokio::test]
async fn cannot_follow_in_the_first_chunk_still_proves_the_rest() {
    let w = world(2, 300, 3);
    let progress = new_progress();
    let spy = Spy::new(&w.b, &progress, |i| if i == 0 { Act::Fail(too_deep) } else { Act::Pass });
    let out = run(&spy, &w.a, &progress).await.expect("the later prefixes pass and the branch wins");
    assert_eq!(spy.lens(), expected_lens(300), "every prefix was judged, none skipped");
    assert_eq!(out.tip.height, 302);
    let seen: Vec<u64> = spy.calls.lock().unwrap().iter().map(|c| c.1).collect();
    assert_eq!(seen[1], 0, "the refused first chunk was not credited");
}

// ---- 5: a reorg branch reaches fork choice whole ----------------------------------------------------------------------------

#[tokio::test]
async fn reorg_branch_of_many_headers_reaches_fork_choice_whole_in_one_round() {
    let w = world(2, 300, 3);
    let progress = new_progress();
    let spy = Spy::new(&w.b, &progress, |_| Act::Pass);
    let out = run(&spy, &w.a, &progress).await.expect("the heavier branch wins");
    assert_eq!(out.reorg_fork_height, Some(2), "one reorg from the fork, the whole 300-block branch in it");
    assert_eq!(out.tip.height, 302);
    assert_eq!(w.b.tip().unwrap().unwrap().hash, w.a.tip().unwrap().unwrap().hash);
    assert_eq!(spy.lens(), expected_lens(300), "one round of prefixes");
}

// ---- 6: the first credit lands inside the zero-work limit -------------------------------------------------------------------

/// The emulation of `agc_peer_sync::sync_and_report`'s zero-work rule, in the order of events and not a hard clock (the machine's RandomX
/// speed is not under test): when does the first verified credit appear, relative to the end of the whole batch? With the fix it appears
/// after about ONE chunk's gate, long before the whole batch is done (the old code credited at the very end, so first credit == end). The
/// control: a first chunk that is itself slower than the limit has no credit until that chunk ends, so the rule would still bite.
async fn first_credit_and_end(per_chunk_first: Duration, per_chunk: Duration) -> (Duration, Duration) {
    let w = world(0, 300, 0); // several chunks of HEADER_GATE_CHUNK, the last the whole 300
    let progress = new_progress();
    let first = per_chunk_first;
    let spy = Spy::new(&w.b, &progress, move |i| Act::Slow(if i == 0 { first } else { per_chunk }));
    let started = Instant::now();
    let task = {
        let (spy, a, progress) = (spy.clone(), w.a.clone(), progress.clone());
        tokio::spawn(async move { run(&spy, &a, &progress).await })
    };
    let mut first_credit = None;
    while !task.is_finished() {
        if first_credit.is_none() && progress.load(Ordering::SeqCst) > 0 {
            first_credit = Some(started.elapsed());
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    task.await.unwrap().expect("the sync succeeds");
    (first_credit.expect("some credit was seen while the sync ran"), started.elapsed())
}

#[tokio::test]
async fn a_slow_gate_makes_its_first_credit_long_before_the_whole_batch_is_done() {
    let (credit, end) = first_credit_and_end(Duration::from_millis(500), Duration::from_millis(1_500)).await;
    // The later chunks hold the host for at least 3 s between them; the first credit cannot have waited for them.
    assert!(end > credit + Duration::from_millis(2_500), "first credit at {credit:?}, whole batch done at {end:?}");
}

#[tokio::test]
async fn control_a_first_chunk_that_is_itself_slow_earns_nothing_until_it_ends() {
    let (credit, _) = first_credit_and_end(Duration::from_millis(2_000), Duration::from_millis(0)).await;
    assert!(credit >= Duration::from_millis(2_000), "no credit before the first chunk is proved: {credit:?}");
}

// ---- 7: a seed refused in a later chunk -------------------------------------------------------------------------------------

#[tokio::test]
async fn seed_not_admitted_in_a_later_chunk_is_try_later_and_keeps_earlier_credit() {
    let w = world(0, 300, 0);
    let progress = new_progress();
    let spy = Spy::new(&w.b, &progress, |i| if i == 1 { Act::Fail(seed_refused) } else { Act::Pass });
    let err = run(&spy, &w.a, &progress).await.expect_err("chunk 2 is refused for its seed");
    assert!(matches!(err, AgcSyncError::TryLater(_)), "retry later, never a fault: {err:?}");
    assert_eq!(spy.lens(), vec![HEADER_GATE_CHUNK as usize, 2 * HEADER_GATE_CHUNK as usize]);
    assert_eq!(progress.load(Ordering::SeqCst), HEADER_GATE_CHUNK, "the verified first chunk keeps its credit");
    assert_eq!(w.b.tip().unwrap().unwrap().height, 0, "nothing applied");
}
