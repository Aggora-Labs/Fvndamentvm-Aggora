// Copyright 2026. The AggoraCoin Project
//
// Story 12.15 (D-216 §2 items 1 and 6; DW-571, DW-568): the gate's time rules, tested with a fake peer and virtual time (`start_paused`). A
// `#[cfg(test)]` file of its own for the same reason as `agc_peer_sync_handoff_tests.rs`: the fake peer names the wire block types.
use std::{
    sync::{atomic::Ordering, Arc},
    time::Duration,
};

use tari_common_types::types::FixedHash;
use tari_comms::peer_manager::NodeId;
use tari_core::{
    agc_service::{BanPolicy, BlockRelayQueue, RelayBlock, SentLedger},
    blocks::agc_block::AgcBlock,
    base_node::sync::agc_sync::{AgcSyncError, AgcSyncPeer, AgcSynchronizer, AgcTipClaim},
    chain_storage::chain_model_driver::{
        ChainModelDriver,
        DrivenBlock,
        DrivenForkChoice,
        DrivenReorg,
        DrivenTemplate,
        DrivenTip,
        DriverError,
        DriverHealth,
    },
};
use tari_utilities::ByteArray;
use tokio::{sync::Semaphore, time};

use crate::{
    agc_block_relay::{dispatch_block, next_turn, still_the_tip, HELD_AT_MOST, MAX_CONCURRENT_SENDS},
    agc_relay::PeerSends,
    drop_counters::{count, DropReason},
    agc_peer_sync::sync_and_report,
    agc_sync_gate::{Lease, ZERO_WORK_LIMIT},
};

fn hash(b: u8) -> FixedHash {
    FixedHash::from([b; 32])
}

fn node(b: u8) -> NodeId {
    NodeId::try_from([b; NodeId::byte_size()].as_slice()).unwrap()
}

pub(crate) struct GenesisOnly;

impl ChainModelDriver for GenesisOnly {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(Some(DrivenTip { height: 0, hash: hash(0) }))
    }
    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        Ok(Some((DrivenTip { height: 0, hash: hash(0) }, Some(10))))
    }
    fn work_at(&self, _h: u64) -> Result<Option<u128>, DriverError> {
        Ok(Some(10))
    }
    fn hash_at(&self, h: u64) -> Result<Option<FixedHash>, DriverError> {
        Ok((h == 0).then(|| hash(0)))
    }
    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        unreachable!()
    }
    fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        unreachable!()
    }
    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        unreachable!()
    }
    fn health(&self) -> Result<DriverHealth, DriverError> {
        unreachable!()
    }
}

/// Claims `work` at height 100 (10 is what we hold, so a short sync then ends in an unnamed fault; above it, in `ClaimNotMet`) and answers its
/// split search only after `delay` of virtual time. `ticks` says when it reports verified work (it bumps the counter the real synchronizer
/// fills): each entry is a virtual instant, counted from the start of the split search, at which one step is verified.
struct SlowPeer {
    work: u128,
    delay: Duration,
    progress: Arc<std::sync::atomic::AtomicU64>,
    ticks: Vec<Duration>,
}

#[async_trait::async_trait]
impl AgcSyncPeer for SlowPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((100, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: 100, hash: hash(9), work: Some(self.work), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        // Story 20.11: the fork is found at once (a sync's ceiling is sized from it); the peer's slowness is in the headers it then serves.
        Ok(Some(0))
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlockHeader>, AgcSyncError> {
        let start = time::Instant::now();
        for t in &self.ticks {
            time::sleep_until(start + *t).await;
            self.progress.fetch_add(1, Ordering::SeqCst);
        }
        time::sleep_until(start + self.delay).await;
        // the peer then serves none, and the sync ends in a fault (the tests that finish this way claim the same work as ours, so `unmet` has nothing to judge by)
        Ok(Vec::new())
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlock>, AgcSyncError> {
        Ok(Vec::new())
    }
}

struct Run {
    peer: NodeId,
    bans: BanPolicy,
    lease: Lease,
    elapsed: Duration,
}

async fn run(delay: Duration, ticks: Vec<Duration>) -> Run {
    run_with(10, delay, ticks, Lease::detached(), BanPolicy::new()).await
}

async fn run_with(work: u128, delay: Duration, ticks: Vec<Duration>, lease: Lease, bans: BanPolicy) -> Run {
    let peer = node(77);
    let rpc = SlowPeer { work, delay, progress: lease.progress.clone(), ticks };
    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let ours = driver.tip_claim().unwrap();
    let theirs = rpc.tip_claim().await.unwrap();
    let synchronizer = AgcSynchronizer::new(driver);
    let t0 = time::Instant::now();
    sync_and_report(&peer, &rpc, theirs, &synchronizer, &ours, t0, Some(&bans), &lease).await;
    Run { peer, bans, lease, elapsed: t0.elapsed() }
}

#[tokio::test(start_paused = true)]
async fn a_fast_zero_work_liar_holds_the_gate_at_most_15s() {
    // It answered its tip at once and then does nothing verified for ever.
    let r = run(Duration::from_secs(10_000), vec![]).await;
    assert_eq!(r.elapsed, ZERO_WORK_LIMIT, "the holder loses the gate at 15 s");
    assert!(r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "its claims now read NotHeavier");
    assert!(
        r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now() + Duration::from_secs(3600)),
        "for ban_period (2 h), not for a poll"
    );
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now() + Duration::from_secs(2 * 3600 + 1)));
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "slowness is never a ban");
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "no work, not proven");
}

#[tokio::test(start_paused = true)]
async fn a_peer_dripping_one_block_per_59s_loses_the_gate() {
    // One verified step at 59 s: nothing in the first 15 s, so the 15 s rule ends it first.
    let r = run(Duration::from_secs(1_000), vec![Duration::from_secs(59)]).await;
    assert_eq!(r.elapsed, ZERO_WORK_LIMIT);
    assert!(r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()));
    assert!(!r.bans.is_banned(r.peer.as_bytes()));

    // A drip that gets its first block in at 14 s and then one per 59 s: it was left to the whole-sync ceiling (declared 100 blocks: 100 x 5 s + 30 s); since
    // Story 18.8 (DW-606) the pace floor cuts it first, so it is boxed like a zero-work holder (and still never banned, never `proven`).
    let drip: Vec<Duration> = (0..20).map(|k| Duration::from_secs(14 + 59 * k)).collect();
    let r = run(Duration::from_secs(5_000), drip).await;
    assert!(r.elapsed < crate::agc_sync_gate::sync_ceiling(100), "the pace floor ends it before the ceiling: {:?}", r.elapsed);
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "slowness is never a ban");
    assert!(r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "it dripped, so its claims read NotHeavier");
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "and it is not credited");
}

#[tokio::test(start_paused = true)]
async fn a_long_honest_branch_sync_past_60s_is_not_stalled_or_banned() {
    // A block verified every 5 s (`PER_BLOCK_BUDGET`, the ceiling's own rate: Story 18.8's pace floor is that rate) for 100 s, the sync still going at 60 s: ours did
    // not move (a branch is held to its end), and that is no stall.
    let ticks: Vec<Duration> = (1..=20).map(|i| crate::agc_sync_gate::PER_BLOCK_BUDGET * i).collect();
    let r = run(Duration::from_secs(100), ticks).await;
    assert!(r.elapsed > Duration::from_secs(60), "the sync ran past SYNC_TIMEOUT: {:?}", r.elapsed);
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "never a ban");
    assert_eq!(r.bans.banned_peers(), 0);
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "never boxed");
    // Story 20.5: this fake applies no block, so its steps earn no standing (`story_20_5_an_archive_cut_at_its_ceiling_is_proven` is the one that applies).
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "steps with no applied block are not proof");
}

#[tokio::test(start_paused = true)]
async fn a_peer_that_delivered_work_but_ended_in_a_banned_fault_is_not_proven() {
    // It verified a step, then its sync ended in ClaimNotMet (it claimed 1,000, we hold 10): a ban, and never an entry in the ledger.
    let r = run_with(1_000, Duration::from_secs(5), vec![Duration::from_secs(1)], Lease::detached(), BanPolicy::new()).await;
    assert!(r.lease.verified() > 0);
    assert!(r.bans.is_banned(r.peer.as_bytes()), "ClaimNotMet bans");
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "a banned peer is not proven");
}

#[tokio::test(start_paused = true)]
async fn a_peer_boxed_by_the_15s_rule_reads_not_heavier_takes_no_gate_and_returns_after_ban_period() {
    use crate::{
        agc_peer_sync::{decide, Decision, Verdict},
        agc_sync_gate::{Admit, SyncGate},
    };
    let gate = SyncGate::new(Arc::new(tari_core::agc_service::ProvenLedger::new()));
    let none = std::collections::HashSet::new();
    let ours = Some((DrivenTip { height: 0, hash: hash(0) }, Some(10)));
    let theirs = Some(AgcTipClaim { height: 100, hash: hash(9), work: Some(1_000), pruned_below: None, floor_advertised: true });
    let peer = node(77);
    // The real path: take the gate, run a sync that verifies nothing, and lose it at 15 s.
    let t0 = time::Instant::now();
    let ticket = match decide(&none, &peer, true, &theirs, &ours, &gate, t0) {
        Decision::Sync(t) => t,
        _ => panic!("a free gate goes to the only dialed claimant"),
    };
    let lease = ticket.lease().clone();
    let r = run_with(10, Duration::from_secs(10_000), vec![], lease, BanPolicy::new()).await;
    assert_eq!(r.elapsed, ZERO_WORK_LIMIT);
    drop(ticket);
    assert!(!gate.is_held());
    let now = time::Instant::now();
    assert!(matches!(decide(&none, &peer, true, &theirs, &ours, &gate, now), Decision::Skip(Verdict::NotHeavier)));
    assert!(!gate.is_held(), "a boxed peer takes no gate");
    // an unrelated peer still gets it
    assert!(matches!(gate.request(&node(5), crate::agc_sync_gate::Class::Dialed, 1, now), Admit::Granted(_)));
    // ban_period (2 h) later it is admitted again
    time::advance(Duration::from_secs(2 * 3600 + 1)).await;
    let later = time::Instant::now();
    assert!(matches!(decide(&none, &peer, true, &theirs, &ours, &gate, later), Decision::Sync(_)), "admitted again after ban_period");
}

#[tokio::test(start_paused = true)]
async fn a_cancelled_sync_returns_promptly_and_is_neither_banned_boxed_nor_proven() {
    let lease = Lease::detached();
    let cancel = lease.cancel.clone();
    let canceller = async move {
        time::sleep(Duration::from_secs(3)).await;
        cancel.notify_one();
    };
    let (r, ()) = tokio::join!(run_with(10, Duration::from_secs(10_000), vec![], lease, BanPolicy::new()), canceller);
    assert_eq!(r.elapsed, Duration::from_secs(3), "it stops when told, not at 15 s");
    assert_eq!(r.lease.verified(), 0);
    assert!(!r.bans.is_banned(r.peer.as_bytes()));
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()));
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()));
}

/// Story 6.4 (D-224): a peer that verifies some work (its headers pass the gate) and then ends its sync with `error`.
struct EndsWith {
    progress: Arc<std::sync::atomic::AtomicU64>,
    error: Arc<dyn Fn() -> AgcSyncError + Send + Sync>,
}

#[async_trait::async_trait]
impl AgcSyncPeer for EndsWith {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((100, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: 100, hash: hash(9), work: Some(10), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        // Verified work first (the real synchronizer counts a header past the proof-of-work gate), then the refusal.
        self.progress.fetch_add(3, Ordering::SeqCst);
        Err((self.error)())
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(Vec::new())
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlock>, AgcSyncError> {
        Ok(Vec::new())
    }
}

async fn run_ending_with(error: Arc<dyn Fn() -> AgcSyncError + Send + Sync>) -> Run {
    let (peer, lease, bans) = (node(78), Lease::detached(), BanPolicy::new());
    let rpc = EndsWith { progress: lease.progress.clone(), error };
    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let ours = driver.tip_claim().unwrap();
    let theirs = rpc.tip_claim().await.unwrap();
    let synchronizer = AgcSynchronizer::new(driver);
    let t0 = time::Instant::now();
    sync_and_report(&peer, &rpc, theirs, &synchronizer, &ours, t0, Some(&bans), &lease).await;
    Run { peer, bans, lease, elapsed: t0.elapsed() }
}

/// **A header-only pruned peer is never credited `proven`, and never banned.** It passed the header gate (verified work) and then answered
/// `not_found("pruned below F")` for the blocks. **Story 20.5 rewrote the control:** the same verified work ended by an ordinary transport
/// error is not credited either; the peer that IS credited is the one whose block this node applied before the same transport error.
#[tokio::test(start_paused = true)]
async fn a_pruned_peer_below_its_floor_is_never_credited_proven() {
    let r = run_ending_with(Arc::new(|| AgcSyncError::PrunedBelow(180))).await;
    assert!(r.lease.verified() > 0, "it did deliver verified headers");
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "a pruning node is nobody's fault: no ban");
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "headers without blocks prove nothing a node can use: no credit");
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "and no box either");

    let control = run_ending_with(Arc::new(|| AgcSyncError::Transport("the connection was reset".into()))).await;
    assert!(control.lease.verified() > 0 && !control.bans.is_banned(control.peer.as_bytes()));
    assert!(!control.lease.shared.proven.contains(control.peer.as_bytes()), "the same work, ended by an ordinary transport error, is not credited either");

    let applied = run_archive(GateDriver::new(10), Archive::cut_off(3, 1)).await;
    assert_eq!(applied.applied, 1);
    assert!(applied.lease.shared.proven.contains(applied.peer.as_bytes()), "an applied block, then the same transport error, is credited");
}

/// **Story 16.25: a peer that cannot serve a block in one message, and has delivered none, is not credited `proven` and never banned** (the
/// headers were good, the block is not its to give). Since Story 20.5 this follows from the applied-block rule, not from the answer: the case
/// with a block applied first is `story_20_5_an_applied_block_proves_a_peer_that_then_prunes_or_is_too_large`.
#[tokio::test(start_paused = true)]
async fn a_peer_too_large_for_one_message_is_never_credited_proven() {
    let r = run_ending_with(Arc::new(|| AgcSyncError::TooLargeForOneMessage { height: 7 })).await;
    assert!(r.lease.verified() > 0, "it did deliver verified headers");
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "not a fault: no ban");
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "no credit");
}

// ---- Story 16.30 (D-823): the two ends of a sync that were warned and never counted -----------------------------------------------------------------

/// `sync.no_work_box`: a peer that verifies nothing in `ZERO_WORK_LIMIT` is boxed, and the box is counted (only that reason moves).
#[tokio::test(start_paused = true)]
async fn story_16_30_a_zero_work_box_is_counted() {
    let _turn = crate::drop_counters::counter_turn();
    use crate::drop_counters::{count, DropReason};
    let (b, c) = (count(DropReason::SyncNoWorkBox), count(DropReason::SyncCeiling));
    let r = run(Duration::from_secs(10_000), vec![]).await;
    assert_eq!(r.elapsed, ZERO_WORK_LIMIT);
    assert_eq!((count(DropReason::SyncNoWorkBox) - b, count(DropReason::SyncCeiling) - c), (1, 0));
}

/// `sync.ceiling`: a peer that credits a burst of steps before `ZERO_WORK_LIMIT` and then does nothing is ended by the whole-sync ceiling, and that is counted (only that reason moves).
#[tokio::test(start_paused = true)]
async fn story_16_30_a_sync_that_reaches_its_ceiling_is_counted() {
    let _turn = crate::drop_counters::counter_turn();
    use crate::drop_counters::{count, DropReason};
    let (b, c) = (count(DropReason::SyncNoWorkBox), count(DropReason::SyncCeiling));
    // Story 18.8: it must be a peer the pace floor lets through, so its first 100 steps come in a burst at `first` (a header round credits many at once) and then nothing.
    let first = ZERO_WORK_LIMIT - Duration::from_secs(1);
    let burst: Vec<Duration> = (0..100).map(|_| first).collect();
    let r = run(Duration::from_secs(5_000), burst).await;
    // Story 20.11: the fork is found at 0 under a claim of 100, with no header gated yet, so the ceiling is for one batch of headers (`HEADER_ASK_BATCH` blocks).
    assert_eq!(r.elapsed, crate::agc_sync_gate::sync_ceiling(tari_core::base_node::sync::agc_sync::HEADER_ASK_BATCH));
    assert_eq!((count(DropReason::SyncNoWorkBox) - b, count(DropReason::SyncCeiling) - c), (0, 1));
}

/// `sync.no_connection_list`: the poll's round with no connection list is counted.
#[test]
fn story_16_30_a_poll_round_with_no_connection_list_is_counted() {
    let _turn = crate::drop_counters::counter_turn();
    use crate::drop_counters::{count, list_or_drop, DropReason};
    let before = count(DropReason::SyncNoConnectionList);
    let r: Result<Vec<()>, String> = Err("gone".into());
    assert!(list_or_drop(r, DropReason::SyncNoConnectionList, "no peer is polled this round").is_none());
    assert_eq!(count(DropReason::SyncNoConnectionList) - before, 1);
}

// ---- Story 18.8 (D-828, DW-606, DW-598) -------------------------------------------------------------------------------------------------------------

/// G6 (DW-606). The zero-work rule is checked at every step, not once. Bound (derived from the constants before the run): a peer that verifies ONE step and then
/// drips one every 14 s (just under D-216's 15 s) falls under the pace floor `(t - SYNC_SLACK) / PER_BLOCK_BUDGET` and is removed by `SYNC_SLACK + 3 x ZERO_WORK_LIMIT`
/// (75 s), against a ceiling of `sync_ceiling(100)` (530 s). The honest peer beside it (a step every `PER_BLOCK_BUDGET`, the ceiling's own rate, and the first inside
/// `ZERO_WORK_LIMIT`) is served to the end of its sync with no box. On the old code the drip ran to the ceiling.
#[tokio::test(start_paused = true)]
async fn the_zero_work_rule_is_checked_at_every_step() {
    use crate::agc_sync_gate::{pace_floor, sync_ceiling, PER_BLOCK_BUDGET, SYNC_SLACK};
    let bound = SYNC_SLACK + ZERO_WORK_LIMIT * 3;
    assert!(bound < sync_ceiling(100) / 4);
    assert_eq!(pace_floor(SYNC_SLACK), 0, "the line is zero until SYNC_SLACK");
    assert_eq!(pace_floor(sync_ceiling(100)), 100, "and at the ceiling it is the declared length: the ceiling's own rate");
    // control: the honest peer, one step per PER_BLOCK_BUDGET for 200 s, then its chain is ours and the sync ends
    let honest: Vec<Duration> = (1..=40).map(|i| PER_BLOCK_BUDGET * i).collect();
    let r = run(Duration::from_secs(200), honest).await;
    assert_eq!(r.elapsed, Duration::from_secs(200), "control: the honest peer runs to the end of its sync");
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "control: never boxed");
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "control: and with no applied block it is not proven either (Story 20.5)");
    // the attack: one step at 1 s, then one every 14 s
    let drip: Vec<Duration> = (0..400).map(|k| Duration::from_secs(1 + 14 * k)).collect();
    let r = run(Duration::from_secs(5_000), drip).await;
    println!("18.8 G6: the 14 s dripper is removed after {:?} (bound {bound:?}, ceiling {:?})", r.elapsed, sync_ceiling(100));
    assert!(r.elapsed <= bound, "the dripper held the gate for {:?}; the bound is {bound:?}", r.elapsed);
    assert!(r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "its claims read NotHeavier");
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "slowness is never a ban");
    assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "a dripper is not credited");
}

/// A peer that serves MORE headers than were asked for, claiming work it does not deliver. `ClaimNotMet` when it owes work, else the bare fault.
struct Oversize {
    work: u128,
}

#[async_trait::async_trait]
impl AgcSyncPeer for Oversize {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((100, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: 100, hash: hash(9), work: Some(self.work), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(Some(0))
    }
    async fn headers(&self, _: u64, asked: u64) -> Result<Vec<tari_core::proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok((0..asked + 1).map(|_| Default::default()).collect())
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlock>, AgcSyncError> {
        Ok(Vec::new())
    }
}

/// G7 (DW-598). An oversize batch from a peer that owes work goes through `fault_or_unmet`: `ClaimNotMet` (a ban), not a bare `PeerFault` (logged, not banned). Control:
/// the same oversize batch from a peer that owes NO work (it claims what we hold) stays an unnamed `PeerFault`.
#[tokio::test(start_paused = true)]
async fn an_oversize_batch_fault_goes_through_fault_or_unmet() {
    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    for (work, banned) in [(10u128, false), (1_000u128, true)] {
        let rpc = Oversize { work };
        let theirs = rpc.tip_claim().await.unwrap();
        let err = AgcSynchronizer::new(driver.clone()).sync_with_claim(&rpc, theirs.clone()).await.unwrap_err();
        if banned {
            assert!(matches!(err, AgcSyncError::ClaimNotMet { claimed: 1_000, delivered: 10 }), "owes work: {err:?}");
        } else {
            assert!(matches!(err, AgcSyncError::PeerFault(_)), "owes none: {err:?}");
        }
        let (peer, bans, lease) = (node(60), BanPolicy::new(), Lease::detached());
        let ours = driver.tip_claim().unwrap();
        sync_and_report(&peer, &rpc, theirs, &AgcSynchronizer::new(driver.clone()), &ours, time::Instant::now(), Some(&bans), &lease).await;
        assert_eq!(bans.is_banned(peer.as_bytes()), banned, "work {work}");
    }
}

// ---- Story 20.4 (D-834, E5, E8; DW-601) -------------------------------------------------------------------------------------------------------------

use std::sync::{atomic::AtomicU64, Mutex};

use tari_core::{
    agc_service::ban_policy::DEFAULT_SHORT_BAN_PERIOD,
    base_node::sync::agc_sync::{
        chunk_piece,
        pieces_of,
        start_piece,
        take_blocks_in_pieces,
        BlockAsk,
        PieceReservations,
        PieceRules,
        PieceSource,
        PieceStream,
        ReassemblyLimits,
        HEADER_ASK_BATCH,
        HEADER_GATE_CHUNK,
        MAX_UNVERIFIED_HEADER_BYTES,
        PREEMPTED_FLAG,
    },
    blocks::genesis_block::get_agc_genesis_block,
    proto,
};

use crate::agc_sync_gate::{piece_pace, sync_ceiling, PACE_CHECK, PER_BLOCK_BUDGET, SYNC_SLACK};

/// This node's tip in the piece scenarios (the height of the wire leg's shared prefix).
const FORK: u64 = 40;

/// A chain model whose header gate passes (or refuses) what it is shown, and whose `apply` takes the one block of the honest scenario.
struct GateDriver {
    tip: Mutex<DrivenTip>,
    work: AtomicU64,
    /// The work this node holds once a block is applied.
    work_after_apply: u64,
    refuse_headers: bool,
    /// Story 20.5: what a reorg does: `true` switches to the branch, `false` refuses it and restores ours.
    reorg_switches: bool,
    /// Story 20.5: the engine refuses every block it is asked to apply, and our tip stays.
    refuse_apply: bool,
    /// The longest prefix the header gate has passed.
    gated: Arc<AtomicU64>,
    /// The refusal of a branch that parts below our tip, when this node takes none (see [`past_the_cap`]).
    too_deep: Option<Box<dyn Fn() -> DriverError + Send + Sync>>,
    /// The headers of such a branch that were weighed for the stuck report.
    weighed: AtomicU64,
    /// How long this node needs to check a block above this height, and to weigh a branch.
    slow_apply: (u64, Duration),
    slow_choice: Duration,
    /// As the host does: each applied block goes on this queue, under a hash of its own, but the block at the given height takes the peer's tip hash.
    publish: Option<(Arc<BlockRelayQueue>, u64)>,
}

/// This node's own work takes `long`: the driver runs beside the paused clock, so it moves the clock itself.
fn work_for(long: Duration) {
    if !long.is_zero() {
        tokio::runtime::Handle::current().block_on(time::advance(long));
    }
}

impl GateDriver {
    fn new(work_after_apply: u64) -> Arc<Self> {
        Arc::new(Self {
            tip: Mutex::new(DrivenTip { height: FORK, hash: hash(40) }),
            work: AtomicU64::new(10),
            work_after_apply,
            refuse_headers: false,
            reorg_switches: false,
            refuse_apply: false,
            gated: Arc::new(AtomicU64::new(0)),
            too_deep: None,
            weighed: AtomicU64::new(0),
            slow_apply: (0, Duration::ZERO),
            slow_choice: Duration::ZERO,
            publish: None,
        })
    }
}

impl ChainModelDriver for GateDriver {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(Some(*self.tip.lock().unwrap()))
    }
    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        Ok(Some((*self.tip.lock().unwrap(), Some(u128::from(self.work.load(Ordering::SeqCst))))))
    }
    fn work_at(&self, _h: u64) -> Result<Option<u128>, DriverError> {
        Ok(Some(u128::from(self.work.load(Ordering::SeqCst))))
    }
    fn hash_at(&self, h: u64) -> Result<Option<FixedHash>, DriverError> {
        Ok((h <= self.tip.lock().unwrap().height).then(|| hash(h as u8)))
    }
    fn check_headers_bytes_from(&self, fork: u64, headers: Vec<Vec<u8>>, _from: Option<Vec<u8>>) -> Result<(), DriverError> {
        if self.refuse_headers {
            return Err(DriverError::Unavailable("refused".into()));
        }
        if let Some(refusal) = self.too_deep.as_ref().filter(|_| fork < self.tip.lock().unwrap().height) {
            return Err(refusal());
        }
        self.gated.fetch_max(headers.len() as u64, Ordering::SeqCst);
        Ok(())
    }
    fn report_unfollowable(&self, _: u64, headers: Vec<Vec<u8>>, _: bool, _: Option<Vec<u8>>) -> Result<(), DriverError> {
        self.weighed.fetch_max(headers.len() as u64, Ordering::SeqCst);
        Ok(())
    }
    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        if self.refuse_apply {
            return Err(DriverError::Unavailable("refused".into()));
        }
        if self.tip.lock().unwrap().height >= self.slow_apply.0 {
            work_for(self.slow_apply.1);
        }
        let mut tip = self.tip.lock().unwrap();
        let height = tip.height + 1;
        let mut of_block = 9;
        if let Some((queue, peer_tip)) = &self.publish {
            if height != *peer_tip {
                of_block = height as u8;
            }
            queue.push(RelayBlock { height, hash: [of_block; 32], bytes: Arc::new(bytes), from_peer: None });
        }
        *tip = DrivenTip { height, hash: hash(of_block) };
        self.work.store(self.work_after_apply, Ordering::SeqCst);
        Ok(DrivenBlock {
            height: tip.height,
            hash: tip.hash,
            note_root: [0; 32],
            leaves_appended: 0,
            coinbase_amount: 0,
            width_penalty: 0,
            writes: 0,
        })
    }
    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        Ok(Some(vec![height as u8]))
    }
    fn choose_fork_bytes(&self, fork_height: u64, branch: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        work_for(self.slow_choice);
        Ok(DrivenForkChoice { fork_height, branch_len: branch.len(), replaced_work: 1, replacing_work: 1_000_000 })
    }
    fn reorg_or_restore_bytes(&self, fork: u64, branch: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        if !self.reorg_switches {
            return Ok(DrivenReorg::Refused { cause: DriverError::Unavailable("refused".into()), restored: true });
        }
        *self.tip.lock().unwrap() = DrivenTip { height: fork + branch.len() as u64, hash: hash(9) };
        self.work.store(self.work_after_apply, Ordering::SeqCst);
        Ok(DrivenReorg::Switched(Vec::new()))
    }
    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        unreachable!()
    }
    fn health(&self) -> Result<DriverHealth, DriverError> {
        unreachable!()
    }
}

/// The one real block of these scenarios (LocalNet's AGC genesis, served as the block above our tip): its header message and canonical bytes.
fn a_block() -> (proto::core::AgcBlockHeader, Vec<u8>) {
    let block = get_agc_genesis_block(tari_common::configuration::Network::LocalNet);
    (proto::core::AgcBlockHeader::from(&block.header), block.to_bytes().expect("the genesis block encodes"))
}

/// The header served for `height`: [`a_block`]'s, with a time of its own, as two heights are two headers on a real chain. It still says height 0,
/// because only a genesis may have the body of `a_block`.
fn a_header(height: u64) -> proto::core::AgcBlockHeader {
    static BASE: std::sync::OnceLock<proto::core::AgcBlockHeader> = std::sync::OnceLock::new();
    let base = BASE.get_or_init(|| a_block().0);
    proto::core::AgcBlockHeader { timestamp: base.timestamp + height * 10_000, ..base.clone() }
}

/// The body of [`a_block`] under `header`.
fn a_block_under(header: proto::core::AgcBlockHeader) -> proto::core::AgcBlock {
    static BASE: std::sync::OnceLock<proto::core::AgcBlock> = std::sync::OnceLock::new();
    let base = BASE.get_or_init(|| proto::core::AgcBlock::try_from(&get_agc_genesis_block(tari_common::configuration::Network::LocalNet)).expect("it converts"));
    proto::core::AgcBlock { header: Some(header), ..base.clone() }
}

/// The node's own piece rules, on the network of `a_block`.
fn rules() -> PieceRules {
    PieceRules { pace: piece_pace(), network: tari_common::configuration::Network::LocalNet }
}

/// What the piece peer sends after its headers.
#[derive(Clone)]
struct PieceScript {
    /// Every piece of the stream, the START first, sent at once; each piece after it waits `gap`.
    items: Vec<proto::base_node::AgcBlockPiece>,
    gap: Duration,
    limits: ReassemblyLimits,
}

/// A peer `headers` blocks above our tip: it serves the header of `script`'s block and others above it, says its blocks come in pieces, and sends `script`
/// through the node's own reassembly and credit (`take_blocks_in_pieces`) under the node's own pace line.
struct PiecePeer {
    headers: u64,
    header: proto::core::AgcBlockHeader,
    script: PieceScript,
}

#[async_trait::async_trait]
impl AgcSyncPeer for PiecePeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((FORK + self.headers, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: FORK + self.headers, hash: hash(9), work: Some(1_000), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(Some(FORK))
    }
    async fn headers(&self, start: u64, asked: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok((start..start + asked).map(|h| if h == FORK + 1 { self.header.clone() } else { a_header(h) }).collect())
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        unreachable!("the synchronizer asks with authenticated headers")
    }
    async fn blocks_authenticated(&self, ask: &BlockAsk<'_>) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let (items, gap) = (self.script.items.clone(), self.script.gap);
        let stream: PieceStream = Box::pin(futures::stream::unfold((items.into_iter(), 0u64), move |(mut items, sent)| async move {
            let item = items.next()?;
            if sent > 0 {
                time::sleep(gap).await;
            }
            Some((Ok(item), (items, sent + 1)))
        }));
        let source = PieceSource {
            peer: b"piece-peer",
            limits: self.script.limits,
            reservations: Arc::new(PieceReservations::default()),
            rules: Some(rules()),
        };
        take_blocks_in_pieces(ask, ask.start, stream, source).await
    }
}

struct PieceRun {
    peer: NodeId,
    bans: BanPolicy,
    lease: Lease,
    elapsed: Duration,
    /// The progress counter at `sample_at`, while the sync was running.
    sampled: u64,
}

async fn run_pieces(driver: Arc<GateDriver>, rpc: PiecePeer, sample_at: Duration) -> PieceRun {
    let (peer, lease, bans) = (node(79), Lease::detached(), BanPolicy::new());
    let dyn_driver: Arc<dyn ChainModelDriver> = driver;
    let ours = dyn_driver.tip_claim().unwrap();
    let theirs = rpc.tip_claim().await.unwrap();
    let synchronizer = AgcSynchronizer::new(dyn_driver);
    let t0 = time::Instant::now();
    let progress = lease.progress.clone();
    let sync = async {
        sync_and_report(&peer, &rpc, theirs, &synchronizer, &ours, t0, Some(&bans), &lease).await;
        t0.elapsed()
    };
    let sample = async {
        time::sleep_until(t0 + sample_at).await;
        progress.load(Ordering::SeqCst)
    };
    let (elapsed, sampled) = tokio::join!(sync, sample);
    PieceRun { peer, bans, lease, elapsed, sampled }
}

fn boxed_at(r: &PieceRun, from_now: Duration) -> bool {
    r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now() + from_now)
}

/// E5. Valid headers, then a block "too large for one message" sent one 1-byte chunk every `PER_BLOCK_BUDGET`: exactly one step of the pace
/// line each, so on the old code, which counted each, it held the gate to the end of the ceiling (or the 600 s whole-block limit). Bound,
/// from the constants before the run: the one-header case is cut by `SYNC_SLACK` and two steps and one pace check, and so is the 100-header
/// case, because the pieces' own byte floor borrows nothing from the headers.
#[tokio::test(start_paused = true)]
async fn junk_pieces_do_not_keep_the_gate() {
    let bound = SYNC_SLACK + PER_BLOCK_BUDGET * 2 + PACE_CHECK;
    for headers in [1u64, 100] {
        assert!(bound < sync_ceiling(FORK + headers) / 4, "the bound is far below the declared ceiling");
        let mut items = vec![start_piece(FORK + 1, 4096)];
        items.extend((0..4095).map(|i| chunk_piece(i, vec![0])));
        let script = PieceScript { items, gap: PER_BLOCK_BUDGET, limits: ReassemblyLimits::default() };
        let rpc = PiecePeer { headers, header: a_block().0, script };
        let r = run_pieces(GateDriver::new(10), rpc, SYNC_SLACK - PACE_CHECK).await;
        println!("20.4 junk pieces, {headers} header(s): the gate was held {:?} (bound {bound:?})", r.elapsed);
        assert_eq!(r.sampled, headers, "{headers}: while the junk ran, only the verified headers had been credited");
        assert!(r.elapsed <= bound, "{headers}: junk pieces held the gate for {:?}; the bound is {bound:?}", r.elapsed);
        assert!(boxed_at(&r, Duration::ZERO), "{headers}: its claims read NotHeavier");
        assert!(!r.bans.is_banned(r.peer.as_bytes()), "{headers}: slowness is never a ban");
        assert!(!r.lease.shared.proven.contains(r.peer.as_bytes()), "{headers}: and it is not credited");
    }
}

/// The honest control. A block of two dozen full pieces, one every `PER_BLOCK_BUDGET` (the minimum rate: the pace floor of one step per
/// 5 s), at the tip, where one header gives the least headroom. It runs far past what that header alone would allow, so only the pieces'
/// credit keeps it. (The block is small and its "full piece" is scaled to it: both rules are relative to `limits.piece_bytes`.)
#[tokio::test(start_paused = true)]
async fn story_20_4_a_slow_honest_transfer_at_the_minimum_rate_is_not_stalled() {
    assert_eq!(
        ReassemblyLimits::default().piece_bytes,
        tari_core::base_node::sync::agc_sync::BLOCK_PIECE_BYTES,
        "the node's full piece is the server's"
    );
    let (header, bytes) = a_block();
    let piece_bytes = bytes.len().div_ceil(24);
    let limits = ReassemblyLimits { piece_bytes, ..ReassemblyLimits::default() };
    let items = pieces_of(FORK + 1, &bytes, piece_bytes);
    let chunks = items.len() as u64 - 1;
    let alone = SYNC_SLACK + PER_BLOCK_BUDGET * 2;
    let takes = PER_BLOCK_BUDGET * u32::try_from(chunks).unwrap();
    assert!(chunks >= 20 && takes > alone * 2 && takes < limits.whole, "{chunks} pieces take {takes:?}");
    let rpc = PiecePeer { headers: 1, header, script: PieceScript { items, gap: PER_BLOCK_BUDGET, limits } };
    let driver = GateDriver::new(1_000);
    let r = run_pieces(driver.clone(), rpc, takes - PACE_CHECK).await;
    assert!(r.elapsed >= takes, "the whole block crossed: {:?}", r.elapsed);
    assert_eq!(driver.tip().unwrap().unwrap().height, FORK + 1, "and was applied");
    assert!(r.sampled >= chunks - 1, "the pieces counted while the transfer ran: {}", r.sampled);
    assert_eq!(r.lease.verified(), 1 + chunks + 1, "kept once the block was the one announced: the header, each piece, the body");
    assert!(!boxed_at(&r, Duration::ZERO), "never called stalled");
    assert!(!r.bans.is_banned(r.peer.as_bytes()));
    assert!(r.lease.shared.proven.contains(r.peer.as_bytes()));
}

/// The forfeit. Every piece is full and on time and the block they make is not the one the header announced: what they earned while they ran
/// is taken back, and only the verified header stays. The control is the same transfer of the announced block, above.
#[tokio::test(start_paused = true)]
async fn story_20_4_a_block_that_fails_its_header_forfeits_its_pieces() {
    let (header, bytes) = a_block();
    let announced = proto::core::AgcBlockHeader { nonce: header.nonce.wrapping_add(1), ..header };
    let piece_bytes = bytes.len().div_ceil(6);
    let limits = ReassemblyLimits { piece_bytes, ..ReassemblyLimits::default() };
    let items = pieces_of(FORK + 1, &bytes, piece_bytes);
    let chunks = items.len() as u64 - 1;
    let rpc = PiecePeer { headers: 1, header: announced, script: PieceScript { items, gap: PER_BLOCK_BUDGET, limits } };
    let r = run_pieces(GateDriver::new(10), rpc, PER_BLOCK_BUDGET * u32::try_from(chunks).unwrap() - PACE_CHECK).await;
    assert!(r.sampled >= chunks, "provisional: the header and the full pieces counted while the block was open: {}", r.sampled);
    assert_eq!(r.lease.verified(), 1, "forfeited: only the header is left");
}

/// The forfeit, for the body. The header is the announced one, byte for byte, and the body under it is not the one its `body_root` binds
/// (the decoder alone does not say so): what the pieces earned is taken back. The control is the honest transfer above.
#[tokio::test(start_paused = true)]
async fn story_20_4_a_body_its_header_does_not_bind_forfeits_its_pieces() {
    let mut block = get_agc_genesis_block(tari_common::configuration::Network::LocalNet);
    block.header.body_root = hash(5);
    let header = proto::core::AgcBlockHeader::from(&block.header);
    let bytes = block.to_bytes().expect("it encodes");
    let piece_bytes = bytes.len().div_ceil(6);
    let limits = ReassemblyLimits { piece_bytes, ..ReassemblyLimits::default() };
    let items = pieces_of(FORK + 1, &bytes, piece_bytes);
    let chunks = items.len() as u64 - 1;
    let rpc = PiecePeer { headers: 1, header, script: PieceScript { items, gap: PER_BLOCK_BUDGET, limits } };
    let driver = GateDriver::new(10);
    let r = run_pieces(driver.clone(), rpc, PER_BLOCK_BUDGET * u32::try_from(chunks).unwrap() - PACE_CHECK).await;
    assert!(r.sampled >= chunks, "provisional while the block was open: {}", r.sampled);
    assert_eq!(r.lease.verified(), 1, "forfeited: only the header is left");
    assert_eq!(driver.tip().unwrap().unwrap().height, FORK, "and nothing was applied");
}

/// The ceiling is an exit that judges the claim. Full pieces on time, of a block that never completes, with no header credited: at the
/// ceiling the provisional credit is gone, the claim is unmet, and the peer is boxed for the short period. The control, a ceiling reached
/// with verified work, is `story_16_30_a_sync_that_reaches_its_ceiling_is_counted` (its counters show a ceiling and no box).
/// ⚠️ This pins the exit's rule through a fake peer, not a path a live peer is shown to reach (D-85 §5): the live synchronizer asks for
/// pieces after the header gate, whose passes are credited (a split it cannot follow is the exception), and a sync with no credit at
/// `ZERO_WORK_LIMIT` is cut before the shortest ceiling.
#[tokio::test(start_paused = true)]
async fn story_20_4_the_ceiling_judges_the_claim() {
    /// Pieces from inside the header request, so that no header is ever credited.
    struct NeverComplete {
        progress: Arc<std::sync::atomic::AtomicU64>,
    }
    #[async_trait::async_trait]
    impl AgcSyncPeer for NeverComplete {
        async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
            Ok(Some((100, hash(9))))
        }
        async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
            Ok(Some(AgcTipClaim { height: 100, hash: hash(9), work: Some(1_000), pruned_below: None, floor_advertised: true }))
        }
        async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
            // Story 20.11: the fork is found at once, so the ceiling is the declared 100 blocks'; the pieces come in the header request.
            Ok(Some(0))
        }
        async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
            let limits = ReassemblyLimits { piece_bytes: 8, ..ReassemblyLimits::default() };
            let stream: PieceStream = Box::pin(futures::stream::unfold(0u64, |sent| async move {
                if sent == 0 {
                    return Some((Ok(start_piece(1, 8 * 200)), 1));
                }
                time::sleep(PER_BLOCK_BUDGET).await;
                Some((Ok(chunk_piece(sent - 1, vec![0; 8])), sent + 1))
            }));
            let ask = BlockAsk { start: 1, count: 1, fork: 0, headers: &[], progress: &self.progress, start_block_cap: None, lanes: None };
            let source = PieceSource { peer: b"never", limits, reservations: Arc::new(PieceReservations::default()), rules: Some(rules()) };
            take_blocks_in_pieces(&ask, 1, stream, source).await.map(|_| Vec::new())
        }
        async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
            Ok(Vec::new())
        }
    }
    let (peer, lease, bans) = (node(80), Lease::detached(), BanPolicy::new());
    let rpc = NeverComplete { progress: lease.progress.clone() };
    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let ours = driver.tip_claim().unwrap();
    let theirs = rpc.tip_claim().await.unwrap();
    let t0 = time::Instant::now();
    sync_and_report(&peer, &rpc, theirs, &AgcSynchronizer::new(driver), &ours, t0, Some(&bans), &lease).await;
    assert_eq!(t0.elapsed(), sync_ceiling(HEADER_ASK_BATCH), "it ran to the ceiling: one batch of headers, none gated");
    assert_eq!(lease.verified(), 0, "nothing was kept");
    let now = time::Instant::now();
    assert!(lease.shared.boxed.is_boxed(peer.as_bytes(), now + DEFAULT_SHORT_BAN_PERIOD - Duration::from_secs(1)));
    assert!(!lease.shared.boxed.is_boxed(peer.as_bytes(), now + DEFAULT_SHORT_BAN_PERIOD + Duration::from_secs(1)), "the SHORT period");
    assert!(!bans.is_banned(peer.as_bytes()), "never a ban");
    assert!(!lease.shared.proven.contains(peer.as_bytes()));
}

/// A peer that claims `work` and ends its sync in `error` from its split search, after `steps` verified steps.
struct ExitsWith {
    work: u128,
    steps: u64,
    progress: Arc<std::sync::atomic::AtomicU64>,
    error: fn() -> AgcSyncError,
}

#[async_trait::async_trait]
impl AgcSyncPeer for ExitsWith {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((100, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: 100, hash: hash(9), work: Some(self.work), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.progress.fetch_add(self.steps, Ordering::SeqCst);
        Err((self.error)())
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        Ok(Vec::new())
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        Ok(Vec::new())
    }
}

/// Runs one such exit and returns `(boxed now, boxed after the short period, banned)`. We hold work 10.
async fn exit_of(work: u128, steps: u64, error: fn() -> AgcSyncError) -> (bool, bool, bool) {
    let (peer, lease, bans) = (node(81), Lease::detached(), BanPolicy::new());
    let rpc = ExitsWith { work, steps, progress: lease.progress.clone(), error };
    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let ours = driver.tip_claim().unwrap();
    let theirs = rpc.tip_claim().await.unwrap();
    sync_and_report(&peer, &rpc, theirs, &AgcSynchronizer::new(driver), &ours, time::Instant::now(), Some(&bans), &lease).await;
    let now = time::Instant::now();
    (
        lease.shared.boxed.is_boxed(peer.as_bytes(), now),
        lease.shared.boxed.is_boxed(peer.as_bytes(), now + DEFAULT_SHORT_BAN_PERIOD + Duration::from_secs(1)),
        bans.is_banned(peer.as_bytes()),
    )
}

/// E8, DW-601. A peer that claims more than we hold and hangs up is boxed for the short period and never banned. The honest controls: the
/// same hang-up after verified work, and one from a peer whose claim this node's chain already meets, are not boxed.
#[tokio::test(start_paused = true)]
async fn story_20_4_a_liar_that_hangs_up_is_boxed_for_the_short_period_and_never_banned() {
    let gone: fn() -> AgcSyncError = || AgcSyncError::Transport("the connection was reset".into());
    assert_eq!(exit_of(1_000, 0, gone).await, (true, false, false), "boxed, for the short period, no ban");
    assert_eq!(exit_of(1_000, 3, gone).await, (false, false, false), "control: it delivered verified work");
    assert_eq!(exit_of(10, 0, gone).await, (false, false, false), "control: nothing is unmet");
    assert_eq!(exit_of(1_000, PREEMPTED_FLAG, gone).await, (false, false, false), "control: this node took its gate first");
}

/// A piece stream under the byte floor is dripping: the LONG box and never a ban. When this node had already taken the gate, the same
/// answer boxes nobody.
#[tokio::test(start_paused = true)]
async fn story_20_4_a_slow_piece_stream_takes_the_long_box_unless_the_gate_was_taken() {
    let slow: fn() -> AgcSyncError = || AgcSyncError::SlowPieces("under the floor".into());
    assert_eq!(exit_of(1_000, 0, slow).await, (true, true, false), "still boxed after the short period, no ban");
    assert_eq!(exit_of(1_000, PREEMPTED_FLAG, slow).await, (false, false, false), "this node took its gate first");
}

/// An unnamed fault with no verified work is boxed, met claim or not, and is not banned for it. Controls: with verified work it is not; and
/// the exits that are nobody's fault box nobody.
#[tokio::test(start_paused = true)]
async fn story_20_4_an_unnamed_fault_with_no_verified_work_is_boxed_for_the_short_period() {
    let fault: fn() -> AgcSyncError = || AgcSyncError::PeerFault("unnamed".into());
    assert_eq!(exit_of(10, 0, fault).await, (true, false, false));
    assert_eq!(exit_of(1_000, 0, fault).await, (true, false, false), "an unmet claim here is still no ban");
    assert_eq!(exit_of(1_000, 3, fault).await, (false, false, false), "control: it delivered verified work");
    let nobodys: [fn() -> AgcSyncError; 3] = [
        || AgcSyncError::TryLater("a seed".into()),
        || AgcSyncError::OverOurCap("ours".into()),
        || AgcSyncError::PrunedBelow(7),
    ];
    for error in nobodys {
        assert_eq!(exit_of(1_000, 0, error).await, (false, false, false), "{}: nobody's fault", error());
    }
}

/// Records, at every request for headers, how many were asked for and how many served before it had not passed the header gate.
struct CountingHeaders {
    claim_headers: u64,
    served: AtomicU64,
    gated: Arc<AtomicU64>,
    asks: Mutex<Vec<(u64, u64)>>,
}

#[async_trait::async_trait]
impl AgcSyncPeer for CountingHeaders {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((FORK + self.claim_headers, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: FORK + self.claim_headers, hash: hash(9), work: Some(1_000), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(Some(FORK))
    }
    async fn headers(&self, start: u64, asked: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        let unverified = self.served.load(Ordering::SeqCst) - self.gated.load(Ordering::SeqCst);
        self.asks.lock().unwrap().push((asked, unverified));
        self.served.fetch_add(asked, Ordering::SeqCst);
        Ok((start..start + asked).map(a_header).collect())
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        Err(AgcSyncError::Transport("headers are all this test reads".into()))
    }
}

/// E8. Before any proof of work a peer makes this node hold at most one batch of headers: `HEADER_ASK_BATCH` messages,
/// `MAX_UNVERIFIED_HEADER_BYTES` at the largest an honest header encodes to (it was a whole round, `MAX_BRANCH_LEN` of them). A peer whose
/// first batch the gate refuses was asked once. The control: an honest round longer than a batch is gated whole, a batch at a time.
#[tokio::test(start_paused = true)]
async fn story_20_4_the_headers_held_before_any_proof_of_work_are_bounded() {
    let round = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;
    assert!(HEADER_ASK_BATCH >= HEADER_GATE_CHUNK && HEADER_ASK_BATCH * 16 < round);
    assert!(MAX_UNVERIFIED_HEADER_BYTES <= u128::from(HEADER_ASK_BATCH) * (u128::from(u16::MAX) + 256));
    assert!(MAX_UNVERIFIED_HEADER_BYTES < 5 * 1024 * 1024, "{MAX_UNVERIFIED_HEADER_BYTES} bytes");
    for refuse in [true, false] {
        let mut driver = GateDriver::new(10);
        Arc::get_mut(&mut driver).unwrap().refuse_headers = refuse;
        let peer = CountingHeaders {
            claim_headers: round,
            served: AtomicU64::new(0),
            gated: driver.gated.clone(),
            asks: Mutex::new(Vec::new()),
        };
        let claim = peer.tip_claim().await.unwrap();
        let gated = driver.gated.clone();
        let _ = AgcSynchronizer::new(driver).sync_with_claim(&peer, claim).await.expect_err("no block is served");
        let asks = peer.asks.lock().unwrap().clone();
        assert!(asks.iter().all(|(asked, unverified)| *asked <= HEADER_ASK_BATCH && *unverified == 0), "{asks:?}");
        if refuse {
            assert_eq!(asks, vec![(HEADER_ASK_BATCH, 0)], "the gate refused the first batch: nothing more was asked for");
        } else {
            assert_eq!(asks.len() as u64, round.div_ceil(HEADER_ASK_BATCH));
            assert_eq!(gated.load(Ordering::SeqCst), round, "every header was gated");
        }
    }
}

/// The batches are the node's own plan, so they do not spend `max_header_rounds`: with a cap of one request, an honest round of three
/// batches, each served whole, is still gated whole.
#[tokio::test(start_paused = true)]
async fn story_20_4_the_batches_of_a_long_honest_round_do_not_spend_the_request_cap() {
    let round = 3 * HEADER_ASK_BATCH;
    let driver = GateDriver::new(10);
    let gated = driver.gated.clone();
    let peer = CountingHeaders { claim_headers: round, served: AtomicU64::new(0), gated: gated.clone(), asks: Mutex::new(Vec::new()) };
    let claim = peer.tip_claim().await.unwrap();
    let _ = AgcSynchronizer::new(driver)
        .with_max_header_rounds(1)
        .sync_with_claim(&peer, claim)
        .await
        .expect_err("no block is served");
    assert_eq!(peer.asks.lock().unwrap().len(), 3, "one request a batch");
    assert_eq!(gated.load(Ordering::SeqCst), round, "every header was gated");
}

// ---- Story 20.5 (D-834, E4): "proven" means a block that was applied -----------------------------------------------------------------------------

use tari_core::agc_service::PROVEN_STANDING_PERIOD;

use crate::{
    agc_peer_sync::PROVEN_PEERS_PER_ADDRESS_RANGE,
    agc_sync_gate::{Class, SyncGate},
};

/// What an [`Archive`] does when asked for a block past the ones it serves.
#[derive(Clone, Copy)]
enum AfterBlocks {
    /// The connection is reset.
    Reset,
    /// It never answers.
    Silence,
    /// It serves a block that is not the one its header announced.
    WrongBlock,
    /// It answers that it prunes the block.
    Pruned,
    /// It answers that the block does not fit one message.
    TooLarge,
}

/// A peer `headers` blocks above `fork`: every header is one this node's gate passes (copied, as an attacker copies the
/// honest chain's next ones), and it serves the matching block for the first `serves` asks, one every `gap`.
struct Archive {
    fork: u64,
    headers: u64,
    serves: u64,
    gap: Duration,
    after: AfterBlocks,
    served: AtomicU64,
    /// Story 20.11: how long each request for headers takes (a slow link), so the bodies begin late.
    header_gap: Duration,
    /// Story 20.13: a thin link: each header takes this long to arrive, and `headers_credited` notes it as it does (the real peer's stream does).
    per_header: Duration,
    /// Story 20.13: the peer as it was before the fix: nothing is noted until the whole batch is here and gated.
    uncredited: bool,
}

impl Archive {
    fn new(headers: u64, serves: u64, gap: Duration, after: AfterBlocks) -> Self {
        Self { fork: FORK, headers, serves, gap, after, served: AtomicU64::new(0), header_gap: Duration::ZERO, per_header: Duration::ZERO, uncredited: false }
    }

    fn uncredited(mut self) -> Self {
        self.uncredited = true;
        self
    }

    fn with_per_header(mut self, per_header: Duration) -> Self {
        self.per_header = per_header;
        self
    }

    fn with_header_gap(mut self, header_gap: Duration) -> Self {
        self.header_gap = header_gap;
        self
    }

    /// Serves `serves` blocks at once and then loses the connection.
    fn cut_off(headers: u64, serves: u64) -> Self {
        Self::new(headers, serves, Duration::ZERO, AfterBlocks::Reset)
    }
}

#[async_trait::async_trait]
impl AgcSyncPeer for Archive {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((self.fork + self.headers, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: self.fork + self.headers, hash: hash(9), work: Some(1_000), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(points.iter().map(|(h, _)| *h).find(|h| *h <= self.fork))
    }
    async fn headers_credited(&self, start: u64, asked: u64, lanes: &tari_core::base_node::sync::agc_sync::SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        if self.uncredited {
            return self.headers(start, asked).await;
        }
        time::sleep(self.header_gap).await;
        let mut out = Vec::new();
        for height in start..start + asked {
            time::sleep(self.per_header).await;
            out.push(a_header(height));
            if !self.per_header.is_zero() {
                lanes.note_header_arrived();
            }
        }
        Ok(out)
    }
    /// The plain form (what the peer was before Story 20.13): the same arrival times, credited to nobody.
    async fn headers(&self, start: u64, asked: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        time::sleep(self.header_gap).await;
        time::sleep(self.per_header * u32::try_from(asked).unwrap()).await;
        Ok((start..start + asked).map(a_header).collect())
    }
    async fn blocks(&self, start: u64, asked: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let mut wrong = 0;
        if self.served.load(Ordering::SeqCst) >= self.serves {
            match self.after {
                AfterBlocks::Reset => return Err(AgcSyncError::Transport("the connection was reset".into())),
                AfterBlocks::Silence => std::future::pending::<()>().await,
                AfterBlocks::WrongBlock => wrong = 1,
                AfterBlocks::Pruned => return Err(AgcSyncError::PrunedBelow(180)),
                AfterBlocks::TooLarge => return Err(AgcSyncError::TooLargeForOneMessage { height: 7 }),
            }
        }
        time::sleep(self.gap).await;
        // one block an answer, except where a branch of several is asked of a peer that serves them all at once
        let n = if self.gap.is_zero() { asked.min(self.serves.saturating_sub(self.served.load(Ordering::SeqCst)).max(1)) } else { 1 };
        self.served.fetch_add(n, Ordering::SeqCst);
        Ok((start..start + n).map(|h| a_block_under(proto::core::AgcBlockHeader { nonce: a_header(h).nonce.wrapping_add(wrong), ..a_header(h) })).collect())
    }
}

struct ArchiveRun {
    peer: NodeId,
    bans: BanPolicy,
    lease: Lease,
    elapsed: Duration,
    /// Blocks of the branch or extension this node took.
    applied: u64,
}

/// One sync of `rpc` by identity `peer`, under `lease`.
async fn sync_of(driver: Arc<GateDriver>, rpc: &dyn AgcSyncPeer, peer: NodeId, lease: Lease) -> ArchiveRun {
    let before = driver.tip().unwrap().unwrap().height;
    let dyn_driver: Arc<dyn ChainModelDriver> = driver.clone();
    let ours = dyn_driver.tip_claim().unwrap();
    let theirs = rpc.tip_claim().await.unwrap();
    let bans = BanPolicy::new();
    let t0 = time::Instant::now();
    sync_and_report(&peer, rpc, theirs, &AgcSynchronizer::new(dyn_driver), &ours, t0, Some(&bans), &lease).await;
    let applied = driver.tip().unwrap().unwrap().height.saturating_sub(before);
    ArchiveRun { peer, bans, lease, elapsed: t0.elapsed(), applied }
}

async fn run_archive(driver: Arc<GateDriver>, rpc: Archive) -> ArchiveRun {
    sync_of(driver, &rpc, node(90), Lease::detached()).await
}

fn proven(r: &ArchiveRun) -> bool {
    r.lease.shared.proven.contains(r.peer.as_bytes())
}

/// A fresh sync's lease over the same ledger and box.
fn next_lease(shared: &Lease) -> Lease {
    Lease { shared: shared.shared.clone(), ..Lease::detached() }
}

/// The first failing test. One verified header and then a transport error: not proven. The same header again, from another identity:
/// nothing either. Neither is banned or boxed. ⚠️ This fake's header gate has no verified-header cache. The engine's cache sits behind that
/// gate and the node cannot tell its hit from a fresh check; what the test pins is that NO pass of the gate, first or repeated, earns standing.
#[tokio::test(start_paused = true)]
async fn story_20_5_a_transport_error_after_one_verified_header_earns_nothing_and_neither_does_the_cached_header() {
    let driver = GateDriver::new(10);
    let ledger = Lease::detached();
    for id in [91u8, 92] {
        let r = sync_of(driver.clone(), &Archive::cut_off(1, 0), node(id), next_lease(&ledger)).await;
        assert_eq!(r.lease.verified(), 1, "identity {id}: the one header passed the gate");
        assert_eq!(r.applied, 0);
        assert!(!proven(&r), "identity {id}: a header is not proof");
        assert!(!r.bans.is_banned(r.peer.as_bytes()), "a transport exit is never a ban");
        assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()));
    }
    assert!(ledger.shared.proven.is_empty());
}

/// E4. The victim is one block behind, and many identities replay the honest chain's next header, ending every way open to them: a hang-up,
/// silence, a block that is not the announced one. None gains standing, at the gate or at the RPC server. The control, from the same node:
/// the peer that delivers the block, which is applied, is proven for both.
#[tokio::test(start_paused = true)]
async fn story_20_5_replaying_the_next_header_gains_no_standing_when_one_block_behind() {
    let driver = GateDriver::new(1_000);
    let ledger = Lease::detached();
    let gate = SyncGate::new(ledger.shared.proven.clone());
    let identities = u8::try_from(PROVEN_PEERS_PER_ADDRESS_RANGE * 3).unwrap();
    for i in 0..identities {
        let after = [AfterBlocks::Reset, AfterBlocks::Silence, AfterBlocks::WrongBlock][usize::from(i % 3)];
        let rpc = Archive::new(1, 0, Duration::ZERO, after);
        let r = sync_of(driver.clone(), &rpc, node(100 + i), next_lease(&ledger)).await;
        assert_eq!(r.applied, 0, "identity {i}");
        assert_eq!(gate.class_of(&r.peer, false), Class::Inbound, "identity {i}: no standing at the gate");
        // the answer the peer-RPC server asks for before it lifts an address limit (`bootstrap.rs`)
        assert!(!ledger.shared.proven.contains(r.peer.as_bytes()), "identity {i}: and no exemption from the address limits");
    }
    assert!(ledger.shared.proven.is_empty(), "{identities} replayers, no entry");
    let honest = sync_of(driver.clone(), &Archive::cut_off(1, 1), node(99), next_lease(&ledger)).await;
    assert_eq!(honest.applied, 1, "control: the honest peer delivers the block");
    assert_eq!(gate.class_of(&honest.peer, false), Class::Proven);
    assert!(proven(&honest));
}

/// The honest archive feeding a far-behind node ends at the ceiling, with blocks still to serve. It applied blocks, so it is proven. ⭐ Story 20.11: the ceiling is
/// sized for the blocks above the fork (`headers`), not for the claimed height, and the peer is held to the rate of ITS OWN bodies: it serves one a
/// `PER_BLOCK_BUDGET` (the ceiling's rate, so never behind its lane), and runs out of ceiling because its headers took 14 s a batch, which spent the slack.
#[tokio::test(start_paused = true)]
async fn story_20_5_an_archive_cut_at_its_ceiling_is_proven() {
    let headers = 200u64;
    let ceiling = sync_ceiling(headers);
    let header_phase = Duration::from_secs(14) * u32::try_from(headers.div_ceil(HEADER_ASK_BATCH)).unwrap();
    assert!(header_phase + PER_BLOCK_BUDGET * u32::try_from(headers).unwrap() > ceiling, "it cannot finish inside its ceiling");
    let archive = Archive::new(headers, headers, PER_BLOCK_BUDGET, AfterBlocks::Reset).with_header_gap(Duration::from_secs(14));
    let r = run_archive(GateDriver::new(10), archive).await;
    assert_eq!(r.elapsed, ceiling, "it ran to the ceiling");
    assert!(r.applied > 0 && r.applied < headers, "{} blocks applied", r.applied);
    assert!(proven(&r));
    assert!(!r.bans.is_banned(r.peer.as_bytes()));
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()));
}

/// An applied block does not undo the two refusals that stood before: a peer cut for dripping, and one banned for the same sync.
#[tokio::test(start_paused = true)]
async fn story_20_5_an_applied_block_does_not_prove_a_dripper_or_a_banned_peer() {
    let dripper = run_archive(GateDriver::new(10), Archive::new(2, 1, Duration::ZERO, AfterBlocks::Silence)).await;
    assert_eq!(dripper.applied, 1);
    assert!(dripper.elapsed <= sync_ceiling(2), "cut under the pace floor, not at the ceiling: {:?}", dripper.elapsed);
    assert!(dripper.lease.shared.boxed.is_boxed(dripper.peer.as_bytes(), time::Instant::now()));
    assert!(!proven(&dripper));
    // its whole chain applied, and our work is still short of what it claimed: ClaimNotMet
    let liar = run_archive(GateDriver::new(10), Archive::cut_off(1, 1)).await;
    assert_eq!(liar.applied, 1);
    assert!(liar.bans.is_banned(liar.peer.as_bytes()));
    assert!(!proven(&liar));
}

/// A delivered block the engine REFUSES is not an applied one: it matched its announced header, our tip did not move, no standing.
#[tokio::test(start_paused = true)]
async fn story_20_5_a_block_the_engine_refuses_earns_nothing() {
    let mut driver = GateDriver::new(1_000);
    Arc::get_mut(&mut driver).unwrap().refuse_apply = true;
    let r = run_archive(driver, Archive::cut_off(1, 1)).await;
    assert!(r.lease.verified() >= 2, "the header passed the gate and the block matched it: {}", r.lease.verified());
    assert_eq!(r.applied, 0);
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "so no ban is what withholds the standing");
    assert!(!proven(&r));
}

/// What counts is the applied block, not the answer that ends the sync: a peer that delivered one and then said it prunes the next, or
/// cannot fit it in one message, is proven.
#[tokio::test(start_paused = true)]
async fn story_20_5_an_applied_block_proves_a_peer_that_then_prunes_or_is_too_large() {
    for (name, after) in [("pruned", AfterBlocks::Pruned), ("too large", AfterBlocks::TooLarge)] {
        let r = run_archive(GateDriver::new(10), Archive::new(3, 1, Duration::ZERO, after)).await;
        assert_eq!(r.applied, 1, "{name}");
        assert!(!r.bans.is_banned(r.peer.as_bytes()), "{name}");
        assert!(proven(&r), "{name}");
    }
}

/// A branch: a peer whose reorg this node switched to delivered applied blocks; one whose branch was refused and ours restored did not.
#[tokio::test(start_paused = true)]
async fn story_20_5_a_switched_branch_is_proof_and_a_restored_one_is_not() {
    for switches in [true, false] {
        let mut driver = GateDriver::new(1_000);
        Arc::get_mut(&mut driver).unwrap().reorg_switches = switches;
        let rpc = Archive { fork: FORK - 1, ..Archive::cut_off(2, 2) };
        let r = sync_of(driver, &rpc, node(93), Lease::detached()).await;
        assert_eq!(r.applied, u64::from(switches), "switches {switches}");
        assert_eq!(proven(&r), switches, "switches {switches}");
    }
}

/// Standing a sync earned ends after the stated period, at the gate and in the answer the RPC server asks for.
#[tokio::test(start_paused = true)]
async fn story_20_5_standing_from_a_sync_expires() {
    let ledger = Lease::detached();
    let gate = SyncGate::new(ledger.shared.proven.clone());
    let r = sync_of(GateDriver::new(1_000), &Archive::cut_off(1, 1), node(94), next_lease(&ledger)).await;
    assert_eq!(r.applied, 1);
    assert_eq!(gate.class_of(&r.peer, false), Class::Proven);
    time::advance(PROVEN_STANDING_PERIOD - Duration::from_secs(1)).await;
    assert_eq!(gate.class_of(&r.peer, false), Class::Proven, "just before the period ends");
    time::advance(Duration::from_secs(1)).await;
    assert_eq!(gate.class_of(&r.peer, false), Class::Inbound);
    assert!(!proven(&r), "standing expired");
}

/// Story 20.10: the gate's no-progress cap reads `Lease::moved_tip`, which `sync_and_report` sets when a block was applied by a sync not cut for dripping or a banned
/// fault. An applied block sets it; a dripper, a banned peer, a refused block, zero applied blocks and a transport error do not.
#[tokio::test(start_paused = true)]
async fn story_20_10_the_tip_moved_flag_is_set_only_by_an_applied_block_of_a_sync_not_cut_for_cause() {
    let moved = |r: &ArchiveRun| r.lease.moved_tip.load(Ordering::SeqCst);
    let applied = run_archive(GateDriver::new(1_000), Archive::cut_off(1, 1)).await;
    assert_eq!(applied.applied, 1);
    assert!(moved(&applied), "a block applied: the grant moved the tip");
    let none = run_archive(GateDriver::new(1_000), Archive::cut_off(1, 0)).await;
    assert_eq!(none.applied, 0);
    assert!(!moved(&none), "no block applied");
    let dripper = run_archive(GateDriver::new(10), Archive::new(2, 1, Duration::ZERO, AfterBlocks::Silence)).await;
    assert_eq!(dripper.applied, 1);
    assert!(!moved(&dripper), "an applied block, then cut for dripping");
    let liar = run_archive(GateDriver::new(10), Archive::cut_off(1, 1)).await;
    assert!(liar.bans.is_banned(liar.peer.as_bytes()));
    assert!(!moved(&liar), "an applied block, then banned for the same sync");
    let mut driver = GateDriver::new(1_000);
    Arc::get_mut(&mut driver).unwrap().refuse_apply = true;
    let refused = run_archive(driver, Archive::cut_off(1, 1)).await;
    assert!(!moved(&refused), "a block the engine refused");
}

// ---- Story 20.11 (D-834, E7): the ceiling is for the fork found, and headers and bodies have their own pace lanes ----------------------------------

use crate::agc_sync_gate::{lane_behind, pace_floor, MAX_TURN};


/// Our height in the 20.11 scenarios: above one branch (1,440), where the old code's declared length read the claim and gave a one-block sync two hours.
const HIGH: u64 = 2_000;

/// A chain model at height [`HIGH`] whose every height is known (the peer's sync finds the fork where it says).
struct HighDriver;

impl ChainModelDriver for HighDriver {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(Some(DrivenTip { height: HIGH, hash: hash(0) }))
    }
    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        Ok(Some((DrivenTip { height: HIGH, hash: hash(0) }, Some(10))))
    }
    fn work_at(&self, _h: u64) -> Result<Option<u128>, DriverError> {
        Ok(Some(10))
    }
    fn hash_at(&self, _h: u64) -> Result<Option<FixedHash>, DriverError> {
        Ok(Some(hash(0)))
    }
    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        unreachable!()
    }
    fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        unreachable!()
    }
    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        unreachable!()
    }
    fn health(&self) -> Result<DriverHealth, DriverError> {
        unreachable!()
    }
}

/// A peer whose chain parts from ours at `fork` and reaches `HIGH + above` (a claim `above` blocks ahead of us). It credits a burst of header units at 1 s (so the 15 s
/// rule is satisfied and the pace line is not behind at the ceiling) and then serves nothing, so the sync runs to its ceiling.
struct AheadPeer {
    fork: u64,
    above: u64,
    progress: Arc<AtomicU64>,
}

#[async_trait::async_trait]
impl AgcSyncPeer for AheadPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((HIGH + self.above, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: HIGH + self.above, hash: hash(9), work: Some(10), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(points.iter().map(|(h, _)| *h).find(|h| *h <= self.fork))
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        time::sleep(Duration::from_secs(1)).await;
        // a burst of verified header units, more than the pace line reaches inside any ceiling (1,440 blocks: 1,440 units at 7,230 s)
        self.progress.fetch_add(2_000, Ordering::SeqCst);
        std::future::pending::<()>().await;
        Ok(Vec::new())
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        Ok(Vec::new())
    }
}

async fn ceiling_of(fork: u64, above: u64) -> Duration {
    let (peer, lease, bans) = (node(81), Lease::detached(), BanPolicy::new());
    let rpc = AheadPeer { fork, above, progress: lease.progress.clone() };
    let driver: Arc<dyn ChainModelDriver> = Arc::new(HighDriver);
    let ours = driver.tip_claim().unwrap();
    let theirs = rpc.tip_claim().await.unwrap();
    let t0 = time::Instant::now();
    sync_and_report(&peer, &rpc, theirs, &AgcSynchronizer::new(driver), &ours, t0, Some(&bans), &lease).await;
    assert!(!bans.is_banned(peer.as_bytes()), "a ceiling is never a ban");
    t0.elapsed()
}

/// E7. At a height above one branch, a claim ONE block ahead whose fork is our own tip gets a ceiling near 35 s. On the old code the declared length
/// was `claimed - (ours - 1,440)` = 1,440 for any claim above our height, so this sync ran 7,230 s.
#[tokio::test(start_paused = true)]
async fn story_20_11_a_claim_one_block_ahead_above_1440_gets_a_ceiling_near_35s() {
    assert!(HIGH > tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS);
    let ran = ceiling_of(HIGH, 1).await;
    assert_eq!(ran, sync_ceiling(1), "one block above the fork: one block's ceiling");
    assert_eq!(ran, Duration::from_secs(35));
}

/// The declared length is read from the fork the split search found, whatever the claim's height says about ours.
#[tokio::test(start_paused = true)]
async fn story_20_11_the_declared_length_comes_from_the_fork_found() {
    // the chains part one block below our tip (fork 1,999) and the peer's tip is 5 above ours (2,005): 6 blocks above the fork
    assert_eq!(ceiling_of(HIGH - 1, 5).await, sync_ceiling(6));
    // the chains part at our tip (fork 2,000) and the peer's tip is 40 above it: 40 blocks above the fork
    assert_eq!(ceiling_of(HIGH, 40).await, sync_ceiling(40));
}

/// A claim is not a ceiling: a peer that claims a chain of a million blocks above a fork and serves no header the gate passes is declared one batch of headers
/// (`HEADER_ASK_BATCH`), not one branch (two hours). The longest a grant may be held is still the one Story 20.10's stated bound uses (`MAX_TURN`).
#[tokio::test(start_paused = true)]
async fn story_20_11_a_huge_claim_with_no_verified_header_is_declared_one_batch() {
    let ran = ceiling_of(HIGH, 1_000_000).await;
    assert_eq!(ran, sync_ceiling(HEADER_ASK_BATCH));
    assert!(ran < Duration::from_secs(400), "{ran:?}");
}

/// The longest hold of a grant is the one Story 20.10's stated bound uses.
#[test]
fn story_20_11_the_widest_ceiling_is_the_longest_turn_of_the_stated_bound() {
    assert_eq!(sync_ceiling(tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS), MAX_TURN);
}

/// `sync_ceiling` clamps the declared length to one block through one branch.
#[test]
fn story_20_11_sync_ceiling_clamps_the_declared_length() {
    use tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS as MAX;
    assert_eq!(sync_ceiling(0), sync_ceiling(1));
    assert_eq!(sync_ceiling(MAX + 1), sync_ceiling(MAX));
    assert_eq!(sync_ceiling(u64::MAX), sync_ceiling(MAX));
    assert_eq!(sync_ceiling(usize::MAX as u64), sync_ceiling(MAX));
}

/// Driving the lanes by hand across a restarted round: the time in each lane and the units earned there add up over the rounds, a restart gives no fresh grace, and
/// units earned in a body phase are never read as header units.
#[tokio::test(start_paused = true)]
async fn story_20_11_the_lanes_accumulate_across_rounds() {
    use tari_core::base_node::sync::agc_sync::SyncLanes;
    let (lanes, progress) = (SyncLanes::new(), AtomicU64::new(0));
    let t0 = time::Instant::now();
    let secs = Duration::from_secs;
    lanes.begin_round(&progress);
    progress.store(10, Ordering::SeqCst); // 10 header units
    time::sleep(secs(20)).await;
    let r = lanes.read(10, time::Instant::now(), t0);
    assert_eq!((r.in_bodies, r.time, r.units), (false, secs(20), 10));
    lanes.begin_bodies(&progress);
    progress.store(14, Ordering::SeqCst); // 4 body units
    time::sleep(secs(30)).await;
    let r = lanes.read(14, time::Instant::now(), t0);
    assert_eq!((r.in_bodies, r.time, r.units), (true, secs(30), 4), "the bodies' units are not header units");
    // the round restarts: the header lane resumes at 20 s, with the 10 header units and none of the 4 body units
    lanes.begin_round(&progress);
    time::sleep(secs(5)).await;
    let r = lanes.read(14, time::Instant::now(), t0);
    assert_eq!((r.in_bodies, r.time, r.units), (false, secs(25), 10), "no fresh grace: the header time is 20 + 5 s");
    progress.store(16, Ordering::SeqCst); // 2 more header units
    lanes.begin_bodies(&progress);
    time::sleep(secs(10)).await;
    let r = lanes.read(16, time::Instant::now(), t0);
    assert_eq!((r.in_bodies, r.time, r.units), (true, secs(40), 4), "the body lane resumes at 30 s with its 4 units");
}

/// A full counted piece declares one more unit; the ceiling read through the clamp never passes one branch.
#[tokio::test(start_paused = true)]
async fn story_20_11_each_full_piece_declares_one_unit() {
    use tari_core::base_node::sync::agc_sync::{SyncLanes, MAX_AGC_SYNC_HEADERS};
    let (_, bytes) = a_block();
    let piece_bytes = bytes.len().div_ceil(6);
    let limits = ReassemblyLimits { piece_bytes, ..ReassemblyLimits::default() };
    let items = pieces_of(FORK + 1, &bytes, piece_bytes);
    // the last chunk completes the block (a `Step::Block`, credited but not a `More`), so only the chunks before it can declare
    let lens: Vec<usize> = items
        .iter()
        .filter_map(|p| match &p.kind {
            Some(proto::base_node::agc_block_piece::Kind::Chunk(c)) => Some(c.data.len()),
            _ => None,
        })
        .collect();
    let full = lens[..lens.len() - 1].iter().filter(|l| **l >= piece_bytes).count() as u64;
    assert!(full >= 3, "{full} full pieces");
    let (lanes, progress) = (SyncLanes::new(), AtomicU64::new(0));
    let stream: PieceStream = Box::pin(futures::stream::iter(items.into_iter().map(Ok)));
    let ask = BlockAsk { start: FORK + 1, count: 1, fork: FORK, headers: &[], progress: &progress, start_block_cap: None, lanes: Some(&lanes) };
    let source = PieceSource { peer: b"piece-lanes", limits, reservations: Arc::new(PieceReservations::default()), rules: Some(rules()) };
    let _ = take_blocks_in_pieces(&ask, FORK + 1, stream, source).await;
    assert_eq!(lanes.declared(), full, "one unit for each full piece that counted");
    assert!(sync_ceiling(lanes.declared().min(MAX_AGC_SYNC_HEADERS)) <= sync_ceiling(MAX_AGC_SYNC_HEADERS));
}

/// The header lane's line is over the time the SYNC has spent in the lane (summed over its rounds by `SyncLanes`, so a restarted round regains no grace), read here
/// before any round began: 10 units are ahead of the line at 40 s and behind it at 90 s.
#[tokio::test(start_paused = true)]
async fn story_20_11_the_header_line_is_over_the_time_in_the_lane() {
    use tari_core::base_node::sync::agc_sync::SyncLanes;
    let lanes = SyncLanes::new();
    let t0 = time::Instant::now();
    let r = lanes.read(10, t0, t0);
    assert_eq!((r.in_bodies, r.units), (false, 10));
    assert_eq!(pace_floor(Duration::from_secs(40)), 2);
    assert!(!lane_behind(&lanes, 10, t0 + Duration::from_secs(40), t0));
    assert!(lane_behind(&lanes, 10, t0 + Duration::from_secs(90), t0), "(90 - 30) / 5 = 12 units of line");
}

/// Headers and bodies have separate lanes. A burst of copied headers (100 units in one second) earns the header lane's units and pre-pays NOTHING of the bodies' pace:
/// a peer that then delivers one body in 20 s is behind its body line well before the ceiling. On the old code the 100 header units sat ahead of the line until
/// `(t - 30) / 5` passed 100 + the bodies, so this sync ran to the 530 s ceiling.
#[tokio::test(start_paused = true)]
async fn story_20_11_a_burst_of_copied_headers_does_not_pre_pay_the_bodies_pace() {
    let headers = 100u64;
    let slow = Duration::from_secs(20);
    let r = run_archive(GateDriver::new(10), Archive::new(headers, headers, slow, AfterBlocks::Reset)).await;
    assert!(r.elapsed < sync_ceiling(headers) / 4, "cut by the body lane, far before the ceiling: {:?}", r.elapsed);
    assert!(r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "a dripper's claims read NotHeavier");
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "slowness is never a ban");
    assert!(!proven(&r), "and a dripper is not credited");
}

/// The lanes, as pure arithmetic: the header lane's line runs from the round's start, the body lane's from the bodies' start, over the units earned in each.
#[tokio::test(start_paused = true)]
async fn story_20_11_the_lane_lines_are_per_phase() {
    use tari_core::base_node::sync::agc_sync::SyncLanes;
    let lanes = SyncLanes::new();
    let t0 = time::Instant::now();
    assert!(!lane_behind(&lanes, 0, t0, t0), "nothing verified: the 15 s rule's case, not the lane's");
    // 100 header units at once; the header lane (no round begun: from the sync's start) is ahead
    assert!(!lane_behind(&lanes, 100, t0 + Duration::from_secs(500), t0));
    assert!(lane_behind(&lanes, 100, t0 + Duration::from_secs(600), t0), "100 units against (600 - 30) / 5 = 114");
    assert_eq!(pace_floor(Duration::from_secs(600)), 114);
}

/// No honest node is starved: a far-behind node syncing a long branch from one archive that serves a block per `PER_BLOCK_BUDGET` (the ceiling's own rate, so
/// 1,440 blocks in 7,200 s against a ceiling of 7,230 s) is neither cut nor boxed. The figure it relies on: a block takes at most [`PER_BLOCK_BUDGET`], which
/// `time_budgets.rs` shows the median-floor block meets on THIN hardware. A peer SLOWER than that is cut (a drip), which is the rule's point.
#[tokio::test(start_paused = true)]
async fn story_20_11_a_long_honest_sync_at_the_budget_rate_is_not_cut() {
    let headers = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;
    // headers are asked for in batches; each takes 1 s on a slow link
    let archive = Archive::new(headers, headers, PER_BLOCK_BUDGET, AfterBlocks::Reset).with_header_gap(Duration::from_secs(1));
    let r = run_archive(GateDriver::new(1_000), archive).await;
    assert_eq!(r.applied, headers, "every block was applied");
    assert!(r.elapsed < sync_ceiling(headers), "it finished inside its ceiling: {:?}", r.elapsed);
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "never boxed");
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "never banned");
}

// ---- Story 20.13 (D-834, E10): a slow honest peer is not punished ---------------------------------------------------------------------------------

/// The first failing test, and its guard. An honest peer on a thin link: its two headers take 10 s each (20 s for the batch, over `ZERO_WORK_LIMIT`). **Before the
/// fix** (`.uncredited()`: its headers count only once the whole batch is here and gated) it had verified nothing at 15 s and was boxed for two hours; **after**, each
/// header arriving re-arms the 15 s rule (it is "still arriving", not verified work), so it holds the gate, delivers its block and is credited. The peer itself is the same.
#[tokio::test(start_paused = true)]
async fn story_20_13_an_honest_header_download_over_15s_is_boxed_before_the_fix_and_is_not_after() {
    let archive = || Archive::cut_off(2, 1).with_per_header(Duration::from_secs(10));
    let before = run_archive(GateDriver::new(10), archive().uncredited()).await;
    assert_eq!(before.elapsed, ZERO_WORK_LIMIT, "before the fix the 15 s rule cut it");
    assert!(before.lease.shared.boxed.is_boxed(before.peer.as_bytes(), time::Instant::now()), "and boxed it for the ban period");

    let after = run_archive(GateDriver::new(10), archive()).await;
    assert!(after.elapsed >= Duration::from_secs(20), "it ran its whole download: {:?}", after.elapsed);
    assert_eq!(after.applied, 1, "and its block was applied");
    assert!(!after.lease.shared.boxed.is_boxed(after.peer.as_bytes(), time::Instant::now()), "never boxed");
    assert!(!after.bans.is_banned(after.peer.as_bytes()), "never banned");
    assert!(proven(&after), "an applied block is its proof");
}

/// No liar is helped: an arrived header is not verified work. A peer that claims heavy work and sends no header is still cut at 15 s and boxed;
/// one that sends a header every 14 s re-arms the 15 s rule each time and then falls under the header lane's line (arrived headers count there) and is cut as a dripper, boxed, never proven.
#[tokio::test(start_paused = true)]
async fn story_20_13_a_liar_that_serves_nothing_or_drips_headers_is_still_boxed() {
    let silent = run_archive(GateDriver::new(10), Archive::cut_off(2, 0).with_per_header(Duration::from_secs(10_000))).await;
    assert_eq!(silent.elapsed, ZERO_WORK_LIMIT, "no header, no credit: the 15 s rule");
    assert!(silent.lease.shared.boxed.is_boxed(silent.peer.as_bytes(), time::Instant::now()));
    assert_eq!(silent.lease.verified(), 0, "nothing it did counts");

    let dripper = run_archive(GateDriver::new(10), Archive::cut_off(HEADER_ASK_BATCH, 0).with_per_header(Duration::from_secs(14))).await;
    assert!(dripper.elapsed < sync_ceiling(HEADER_ASK_BATCH), "the pace line cuts it before the ceiling: {:?}", dripper.elapsed);
    assert!(dripper.lease.shared.boxed.is_boxed(dripper.peer.as_bytes(), time::Instant::now()), "boxed");
    assert!(!dripper.bans.is_banned(dripper.peer.as_bytes()), "never a ban");
    assert!(!proven(&dripper));
    assert_eq!(dripper.lease.verified(), 0, "an arrived header is no verified work");
}

/// A batch the header gate refuses leaves no credit behind: a peer that streams a whole batch of bad headers over a long time earns nothing from it.
#[tokio::test(start_paused = true)]
async fn story_20_13_a_batch_the_gate_refuses_keeps_no_credit() {
    let mut driver = GateDriver::new(10);
    Arc::get_mut(&mut driver).unwrap().refuse_headers = true;
    let r = run_archive(driver, Archive::cut_off(2, 0).with_per_header(Duration::from_secs(3))).await;
    assert_eq!(r.lease.verified(), 0, "headers that arrived and failed the gate are no verified work");
    assert!(!proven(&r));
}

/// The arrived-header counter (review pass 2): headers that arrived count in the header lane's pace line and nowhere else; settling moves them to verified
/// without double counting, and clearing forgets the unverified. Fails if `settle_arrived` or `clear_arrived` stops subtracting, or `lane_behind` stops reading `arrived`.
#[tokio::test(start_paused = true)]
async fn story_20_13_the_arrived_counter_settles_and_clears() {
    use tari_core::base_node::sync::agc_sync::SyncLanes;
    let lanes = SyncLanes::new();
    for _ in 0..5 {
        lanes.note_header_arrived();
    }
    assert_eq!(lanes.arrived(), 5);
    lanes.settle_arrived(3);
    assert_eq!(lanes.arrived(), 2, "three passed the gate and are verified now");
    lanes.settle_arrived(10);
    assert_eq!(lanes.arrived(), 0, "never below zero");
    for _ in 0..4 {
        lanes.note_header_arrived();
    }
    lanes.clear_arrived();
    assert_eq!(lanes.arrived(), 0, "headers never verified are forgotten");
    // Arrived headers are not verified work, but they are in the pace line: with none arrived and none verified there is no line to be behind.
    let now = time::Instant::now();
    assert!(!lane_behind(&lanes, 0, now, now));
}

/// A boxed peer is released on proof: the first sync of it that shows verified work (here an applied block) lifts the box an earlier cut left. Control: a sync that
/// shows none (cut at 15 s) leaves it boxed.
#[tokio::test(start_paused = true)]
async fn story_20_13_a_boxed_peer_is_released_on_proof() {
    let ledger = Lease::detached();
    let now = time::Instant::now();
    ledger.shared.boxed.insert(node(90).as_bytes(), now + Duration::from_secs(2 * 3600), now);
    let none = sync_of(GateDriver::new(10), &Archive::cut_off(2, 0).with_per_header(Duration::from_secs(10_000)), node(90), next_lease(&ledger)).await;
    assert!(none.lease.shared.boxed.is_boxed(none.peer.as_bytes(), time::Instant::now()), "control: no work, still boxed");
    let r = sync_of(GateDriver::new(10), &Archive::cut_off(2, 1), node(90), next_lease(&ledger)).await;
    assert_eq!(r.applied, 1);
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "released on proof");
    assert!(proven(&r));
}

/// The honest cases at the node's own code (the live legs are not possible here: the serve mode of `agc_hostile_peer` is a fast serve, and a slow link, a pruned or
/// a deeper-fork peer need the main machine's two-host runs): a pruned peer on a thin link, and one whose blocks this node cannot take in one message, are neither
/// banned nor boxed nor credited.
#[tokio::test(start_paused = true)]
async fn story_20_13_a_pruned_peer_on_a_thin_link_is_neither_banned_nor_boxed() {
    for after in [AfterBlocks::Pruned, AfterBlocks::TooLarge] {
        let r = run_archive(GateDriver::new(10), Archive::new(2, 0, Duration::ZERO, after).with_per_header(Duration::from_secs(10))).await;
        assert!(r.lease.verified() > 0, "its headers passed the gate");
        assert!(!r.bans.is_banned(r.peer.as_bytes()));
        assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()));
        assert!(!proven(&r), "headers alone earn no standing (Story 20.5)");
    }
}

/// A peer that claims heavy work, finds the split, sends `burst` junk headers (one every `gap`) and then stalls for ever.
struct JunkThenStall {
    burst: u64,
    gap: Duration,
}

#[async_trait::async_trait]
impl AgcSyncPeer for JunkThenStall {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((FORK + 64, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: FORK + 64, hash: hash(9), work: Some(1_000), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(Some(FORK))
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        unreachable!("the sync asks through headers_credited")
    }
    async fn headers_credited(&self, _: u64, _: u64, lanes: &tari_core::base_node::sync::agc_sync::SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        for _ in 0..self.burst {
            time::sleep(self.gap).await;
            lanes.note_header_arrived();
        }
        std::future::pending().await
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        Ok(Vec::new())
    }
}

async fn junk_sync(burst: u64, gap: Duration, lease: &Lease) -> (Duration, BanPolicy, NodeId) {
    let (peer, bans) = (node(95), BanPolicy::new());
    let rpc = JunkThenStall { burst, gap };
    let driver: Arc<dyn ChainModelDriver> = GateDriver::new(10);
    let ours = driver.tip_claim().unwrap();
    let theirs = rpc.tip_claim().await.unwrap();
    let t0 = time::Instant::now();
    sync_and_report(&peer, &rpc, theirs, &AgcSynchronizer::new(driver), &ours, t0, Some(&bans), lease).await;
    (t0.elapsed(), bans, peer)
}

/// Vikram's finding, failing first: header credit must not disarm the 15 s rule for good. A peer that sends a burst of junk headers (1 s apart) and then stalls is cut
/// `ZERO_WORK_LIMIT` after its LAST header and boxed; a single header and then a stall is the same; the arrived headers are no verified work.
#[tokio::test(start_paused = true)]
async fn story_20_13_junk_headers_then_a_stall_are_cut_15s_after_the_last_header() {
    for (burst, last) in [(5u64, 5u64), (1, 1), (40, 40)] {
        let lease = Lease::detached();
        let (elapsed, bans, peer) = junk_sync(burst, Duration::from_secs(1), &lease).await;
        assert_eq!(elapsed, Duration::from_secs(last) + ZERO_WORK_LIMIT, "{burst} headers: cut 15 s after the last");
        assert!(lease.shared.boxed.is_boxed(peer.as_bytes(), time::Instant::now()), "{burst} headers: boxed");
        assert_eq!(lease.verified(), 0, "{burst} headers: nothing verified");
        assert!(!bans.is_banned(peer.as_bytes()));
    }
}

/// And while it is still arriving it does not make the gate un-pre-emptable: a Proven waiter takes it (the progress counter is verified work only).
#[tokio::test(start_paused = true)]
async fn story_20_13_arrived_headers_do_not_stop_a_proven_waiter_taking_the_gate() {
    let lease = Lease::detached();
    let (cancel, lanes) = (lease.cancel.clone(), lease.lanes.clone());
    let pre = {
        let lease = lease.clone();
        async move {
            time::sleep(Duration::from_secs(10)).await;
            assert!(lanes.arrived() >= 5, "headers have arrived");
            assert!(lease.try_preempt(), "and the gate can still be taken");
            cancel.notify_one();
        }
    };
    let ((elapsed, _, peer), ()) = tokio::join!(junk_sync(5, Duration::from_secs(1), &lease), pre);
    assert_eq!(elapsed, Duration::from_secs(10), "it stopped when the gate was taken");
    assert!(!lease.shared.boxed.is_boxed(peer.as_bytes(), time::Instant::now()), "a pre-empted sync boxes nobody");
}

/// Release on proof, the three edges. (a) Header-only verified work that ends in "pruned" (nobody's fault) lifts a box an earlier sync left. (b) A sync that verified a
/// header and was then judged a fault (an unmet claim, banned) leaves the box. (c) A dripper that verified headers is boxed by its own sync and stays boxed: the box
/// its own cut set is not undone (remove the `Dripping` arm of `releases_box` and this fails).
#[tokio::test(start_paused = true)]
async fn story_20_13_release_on_proof_edges() {
    let boxed_ledger = || {
        let l = Lease::detached();
        let now = time::Instant::now();
        l.shared.boxed.insert(node(90).as_bytes(), now + Duration::from_secs(2 * 3600), now);
        l
    };
    // (a)
    let ledger = boxed_ledger();
    let r = sync_of(GateDriver::new(10), &Archive::new(2, 0, Duration::ZERO, AfterBlocks::Pruned), node(90), next_lease(&ledger)).await;
    assert!(r.lease.verified() > 0 && r.applied == 0);
    assert!(!r.lease.shared.boxed.is_boxed(node(90).as_bytes(), time::Instant::now()), "(a) header-only verified work released the box");
    // (b)
    let ledger = boxed_ledger();
    let r = run_with(1_000, Duration::from_secs(5), vec![Duration::from_secs(1)], next_lease(&ledger), BanPolicy::new()).await;
    assert!(r.lease.verified() > 0 && r.bans.is_banned(r.peer.as_bytes()));
    assert!(r.lease.shared.boxed.is_boxed(node(90).as_bytes(), time::Instant::now()), "(b) a faulted sync leaves the box");
    // (c)
    let ledger = boxed_ledger();
    let r = sync_of(GateDriver::new(10), &Archive::new(2, 1, Duration::ZERO, AfterBlocks::Silence), node(90), next_lease(&ledger)).await;
    assert!(r.lease.verified() > 0, "it verified its headers");
    assert!(r.lease.shared.boxed.is_boxed(node(90).as_bytes(), time::Instant::now()), "(c) the dripper's own box stands");
    assert!(!proven(&r));
}

/// The wrapper the live poll uses forwards `headers_credited`: headers arrive in the inner peer's stream and are seen in the lanes while the call is still running.
#[tokio::test(start_paused = true)]
async fn story_20_13_the_compact_wrapper_forwards_the_arrival_of_headers() {
    use std::collections::HashMap;
    use tari_core::{
        agc_service::relay::{PoolLookup, RelayError},
        base_node::sync::agc_sync::{AgcCompactTransport, CompactSyncPeer, SyncLanes},
    };
    struct Inner;
    #[async_trait::async_trait]
    impl AgcSyncPeer for Inner {
        async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
            Ok(None)
        }
        async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
            Ok(None)
        }
        async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
            unreachable!("only the crediting form is asked")
        }
        async fn headers_credited(&self, _: u64, count: u64, lanes: &SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
            let mut out = Vec::new();
            for _ in 0..count {
                time::sleep(Duration::from_secs(1)).await;
                out.push(Default::default());
                lanes.note_header_arrived();
            }
            Ok(out)
        }
        async fn blocks(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
            Ok(Vec::new())
        }
    }
    #[async_trait::async_trait]
    impl AgcCompactTransport for Inner {
        async fn compact_blocks(&self, _: u64, _: u64) -> Result<Vec<tari_core::agc_service::AgcCompactBlock>, AgcSyncError> {
            unreachable!()
        }
        async fn fetch_payments(
            &self,
            _: u64,
            _: FixedHash,
            _: &tari_core::agc_service::relay::FetchByShortIds,
        ) -> Result<tari_core::agc_service::relay::FetchedPayments, AgcSyncError> {
            unreachable!()
        }
    }
    struct NoPool;
    impl PoolLookup for NoPool {
        fn held(
            &self,
            _: tari_common::configuration::Network,
            _: &tari_core::agc_service::relay::ShortIdKey,
            _: &[tari_core::agc_service::relay::ShortId],
        ) -> Result<HashMap<tari_core::agc_service::relay::ShortId, Vec<tari_core::validation::payment::AnyPayment>>, RelayError> {
            Ok(HashMap::new())
        }
    }
    let peer = CompactSyncPeer::new(Arc::new(Inner), Arc::new(NoPool), tari_common::configuration::Network::LocalNet);
    let lanes = SyncLanes::new();
    let watcher = async {
        time::sleep(Duration::from_millis(2_500)).await;
        assert_eq!(lanes.arrived(), 2, "two headers are in while the call still runs");
    };
    let (got, ()) = tokio::join!(peer.headers_credited(1, 4, &lanes), watcher);
    assert_eq!(got.unwrap().len(), 4);
    assert_eq!(lanes.arrived(), 4);
}

// ---- Story 20.14 (D-834, E14; DW-415): the node's own tables, kept across a restart --------------------------------------------------------------------

fn standing_tables_of(
    proven: &Arc<tari_core::agc_service::ProvenLedger>,
    bans: &Arc<BanPolicy>,
    boxed: &Arc<crate::agc_sync_gate::NotHeavierBox>,
) -> crate::agc_standing::Tables {
    crate::agc_standing::Tables { proven: proven.clone(), bans: bans.clone(), boxed: boxed.clone(), ranges: Arc::new(crate::agc_range_penalty::RangePenalties::new()) }
}

/// E14: a node that restarted must not give the gate to a stranger over a peer it had already proven, and must not let a boxed or a banned peer back
/// in. The control: the same restart with no file does all three.
#[tokio::test(start_paused = true)]
async fn restart_does_not_hand_the_gate_to_strangers() {
    use crate::{
        agc_standing::StandingFile,
        agc_sync_gate::{Admit, Class, NotHeavierBox, SyncGate},
    };
    use tari_core::agc_service::{FaultClass, ProvenLedger};

    let dir = tempfile::tempdir().unwrap();
    let file = StandingFile::in_data_dir(dir.path(), tari_common::configuration::Network::LocalNet);
    let (honest, stranger, boxed, banned) = (node(1), node(2), node(3), node(4));

    // the node before the restart has learned all three
    let (proven, bans, nh) = (Arc::new(ProvenLedger::new()), Arc::new(BanPolicy::new()), Arc::new(NotHeavierBox::new()));
    proven.record(honest.as_bytes());
    nh.insert(boxed.as_bytes(), time::Instant::now() + Duration::from_secs(3_600), time::Instant::now());
    assert!(bans.report(banned.as_bytes(), FaultClass::BadProofOfWork));
    file.save(&standing_tables_of(&proven, &bans, &nh)).unwrap();

    // the restart WITH the file
    let (proven, bans, nh) = (Arc::new(ProvenLedger::new()), Arc::new(BanPolicy::new()), Arc::new(NotHeavierBox::new()));
    let report = file.load(&standing_tables_of(&proven, &bans, &nh));
    assert_eq!((report.refused, report.proven, report.bans, report.boxes), (None, 1, 1, 1));
    let gate = SyncGate::with_box(proven, nh);
    let t = time::Instant::now();
    assert_eq!(gate.class_of(&honest, false), Class::Proven, "the peer that delivered a block is still proven");
    assert!(matches!(gate.request_in(&stranger, Class::Inbound, false, None, t), Admit::Busy));
    assert!(
        matches!(gate.request_in(&honest, gate.class_of(&honest, false), false, None, t), Admit::Granted(_)),
        "the proven peer, not the stranger, takes the gate"
    );
    assert!(gate.is_boxed(&boxed, t), "a boxed peer is still boxed");
    assert!(bans.is_banned(banned.as_bytes()), "a banned peer is still banned");

    // the control: the same restart with NO file hands the gate to whoever asked first
    let (proven, bans, nh) = (Arc::new(ProvenLedger::new()), Arc::new(BanPolicy::new()), Arc::new(NotHeavierBox::new()));
    let gate = SyncGate::with_box(proven, nh);
    assert_eq!(gate.class_of(&honest, false), Class::Inbound);
    assert!(matches!(gate.request_in(&stranger, Class::Inbound, false, None, t), Admit::Busy));
    assert!(matches!(gate.request_in(&honest, Class::Inbound, false, None, t), Admit::Busy));
    let later = t + crate::agc_peer_sync::POLL_INTERVAL;
    assert!(matches!(gate.request_in(&stranger, Class::Inbound, false, None, later), Admit::Granted(_)), "without the file the stranger who asked first wins");
    assert!(!gate.is_boxed(&boxed, t) && !bans.is_banned(banned.as_bytes()));
}

/// Story 25.9 (DW-2364): the resync from scratch deletes the chain and leaves `agc_standing.dat`. On an empty chain the bans, boxes and penalised ranges come
/// back and the proven peers do not, and the next write no longer holds them; the anchors, a file of their own, still read. The control: with a block above the
/// genesis the same file gives the proven peer back.
#[tokio::test(start_paused = true)]
async fn story_25_9_an_empty_chain_restores_bans_boxes_and_anchors_but_no_proven_peer() {
    use crate::{
        agc_anchors::AnchorFile,
        agc_standing::{self, StandingFile},
        agc_sync_gate::NotHeavierBox,
    };
    use tari_core::agc_service::{FaultClass, ProvenLedger};

    let dir = tempfile::tempdir().unwrap();
    let net = tari_common::configuration::Network::LocalNet;
    let file = StandingFile::in_data_dir(dir.path(), net);
    let (old_branch, boxed, banned) = (node(1), node(3), node(4));
    let range: std::net::IpAddr = "203.0.0.0".parse().unwrap();

    let (proven, bans, nh) = (Arc::new(ProvenLedger::new()), Arc::new(BanPolicy::new()), Arc::new(NotHeavierBox::new()));
    proven.record(old_branch.as_bytes());
    nh.insert(boxed.as_bytes(), time::Instant::now() + Duration::from_secs(3_600), time::Instant::now());
    assert!(bans.report(banned.as_bytes(), FaultClass::BadProofOfWork));
    let before = standing_tables_of(&proven, &bans, &nh);
    before.ranges.restore(range, 3);
    file.save(&before).unwrap();
    AnchorFile::in_data_dir(dir.path(), net).save(&[old_branch.clone()]).unwrap();
    let saved = std::fs::read(file.path()).unwrap();

    for (driver, keeps_proven) in [(&HighDriver as &dyn ChainModelDriver, true), (&GenesisOnly, false)] {
        std::fs::write(file.path(), &saved).unwrap();
        let (proven, bans, nh) = (Arc::new(ProvenLedger::new()), Arc::new(BanPolicy::new()), Arc::new(NotHeavierBox::new()));
        let tables = standing_tables_of(&proven, &bans, &nh);
        let shutdown = tari_shutdown::Shutdown::new();
        // the file is read before `start` returns: the task it spawns has not run yet
        let task = agc_standing::start(file.clone(), tables.clone(), driver, shutdown.to_signal());
        assert_eq!(proven.contains(old_branch.as_bytes()), keeps_proven, "the proven peer is restored only on a chain with blocks (expected {keeps_proven})");
        assert!(bans.is_banned(banned.as_bytes()), "a ban comes back");
        assert!(nh.is_boxed(boxed.as_bytes(), time::Instant::now()), "a box comes back");
        assert_eq!(tables.ranges.score_at(range, time::Instant::now()), 3, "a range penalty comes back");
        assert_eq!(AnchorFile::in_data_dir(dir.path(), net).load(), Ok(vec![old_branch.clone()]), "the anchors come back");
        task.abort();
        let _ = task.await;
        // what the next write holds
        file.save(&tables).unwrap();
        let again = Arc::new(ProvenLedger::new());
        let report = file.load(&standing_tables_of(&again, &Arc::new(BanPolicy::new()), &Arc::new(NotHeavierBox::new())));
        assert_eq!((report.proven, report.bans, report.boxes, report.ranges), (usize::from(keeps_proven), 1, 1, 1));
    }
}

/// The real tables are capped on disk exactly as in memory: the file after an attacker's flood is no larger than the stated maximum, and it reads back.
#[tokio::test(start_paused = true)]
async fn story_20_14_the_real_tables_fill_the_file_to_its_stated_maximum_and_no_further() {
    use crate::{agc_standing::StandingFile, agc_sync_gate::NotHeavierBox};
    use tari_core::agc_service::{FaultClass, ProvenLedger};

    let dir = tempfile::tempdir().unwrap();
    let file = StandingFile::in_data_dir(dir.path(), tari_common::configuration::Network::LocalNet);
    let id = |i: u32| {
        let mut v = vec![0u8; NodeId::byte_size()];
        v[..4].copy_from_slice(&i.to_be_bytes());
        v
    };
    let (proven, bans, nh) = (Arc::new(ProvenLedger::new()), Arc::new(BanPolicy::new()), Arc::new(NotHeavierBox::new()));
    let now = time::Instant::now();
    for i in 0..3_000u32 {
        proven.record(&id(i));
        nh.insert(&id(i), now + Duration::from_secs(1_000), now);
        bans.report(&id(i), FaultClass::BadProofOfWork);
    }
    let tables = standing_tables_of(&proven, &bans, &nh);
    file.save(&tables).unwrap();
    let size = std::fs::metadata(file.path()).unwrap().len();
    assert!(size <= tables.max_file_bytes());
    // 1,024 + 1,024 + 1,024 rows (every table full) of 21 bytes, no range rows, a 35-byte header (version 2, Story 20.19), an 8-byte trailer
    assert_eq!(size, 35 + 3 * 1_024 * (NodeId::byte_size() as u64 + 8) + 8);
    assert_eq!(tables.max_file_bytes(), 35 + (1_040 + 1_024 + 1_024) * (NodeId::byte_size() as u64 + 8) + 1_024 * 21 + 8, "the stated largest size, from the caps");
    let (proven, bans, nh) = (Arc::new(ProvenLedger::new()), Arc::new(BanPolicy::new()), Arc::new(NotHeavierBox::new()));
    let report = file.load(&standing_tables_of(&proven, &bans, &nh));
    assert_eq!((report.refused, proven.len(), bans.banned_peers(), nh.len()), (None, 1_024, 1_024, 1_024));
}

/// The wiring: the gate the sync loop builds sits over the node's ONE proven ledger and ONE box, the very tables `agc_standing` writes and reads.
#[test]
fn story_20_14_the_sync_loops_gate_uses_the_tables_the_standing_file_keeps() {
    let gate = crate::agc_peer_sync::node_sync_gate();
    assert!(Arc::ptr_eq(&gate.shared().boxed, &crate::agc_peer_sync::node_not_heavier_box()), "the gate's box is the node's box");
    assert!(Arc::ptr_eq(&gate.shared().proven, &crate::agc_peer_sync::node_proven_ledger()), "the gate's ledger is the node's ledger");
}

/// The production constructor `node_standing_tables` (called by `run_base_node`) binds the node's own singletons to the file's three slots, not copies.
#[test]
fn story_20_14_the_node_standing_tables_are_the_nodes_own_tables() {
    let bans = Arc::new(BanPolicy::new());
    let t = crate::agc_peer_sync::node_standing_tables(Some(bans.clone()));
    let addr = |a: &Arc<dyn crate::agc_standing::StandingTable>| Arc::as_ptr(a) as *const ();
    assert_eq!(addr(&t.proven), Arc::as_ptr(&crate::agc_peer_sync::node_proven_ledger()) as *const (), "slot proven");
    assert_eq!(addr(&t.bans), Arc::as_ptr(&bans) as *const (), "slot bans");
    assert_eq!(addr(&t.boxed), Arc::as_ptr(&crate::agc_peer_sync::node_not_heavier_box()) as *const (), "slot boxes");
    // no ban policy: the slot exists and holds nothing, and nothing panics
    let none = crate::agc_peer_sync::node_standing_tables(None);
    assert!(none.bans.snapshot().is_empty());
}

/// `NotHeavierBox`'s snapshot and restore edges: an expired box is not written, nothing left or a key that is not a node id is not restored.
#[tokio::test(start_paused = true)]
async fn story_20_14_the_box_snapshot_and_restore_keep_only_live_node_ids() {
    use crate::agc_sync_gate::NotHeavierBox;
    let b = NotHeavierBox::new();
    let now = time::Instant::now();
    let key = vec![7u8; tari_comms::peer_manager::NodeId::byte_size()];
    let old = vec![8u8; tari_comms::peer_manager::NodeId::byte_size()];
    b.insert(&key, now + Duration::from_secs(100), now);
    b.insert(&old, now + Duration::from_secs(10), now);
    time::advance(Duration::from_secs(20)).await;
    let snap = b.snapshot();
    assert_eq!(snap.len(), 1, "the expired box is not written");
    assert_eq!(snap[0].0, key);
    let fresh = NotHeavierBox::new();
    assert!(!fresh.restore(&key, Duration::ZERO), "nothing left is nothing restored");
    assert!(!fresh.restore(&[1u8; 3], Duration::from_secs(5)), "a key that is not a node id is refused");
    assert_eq!(fresh.len(), 0);
    assert!(fresh.restore(&key, Duration::from_secs(5)));
    assert!(fresh.is_boxed(&key, time::Instant::now()));
}

/// `agc_standing::start` over real tables: a change is written within one `SAVE_INTERVAL`, and a later change is written once more at shutdown, which
/// the caller waits for through the returned handle.
#[tokio::test(start_paused = true)]
async fn story_20_14_the_standing_task_writes_a_change_each_interval_and_once_more_at_shutdown() {
    use crate::{
        agc_standing::{self, StandingFile, SAVE_INTERVAL},
        agc_sync_gate::NotHeavierBox,
    };
    use tari_core::agc_service::ProvenLedger;

    let dir = tempfile::tempdir().unwrap();
    let net = tari_common::configuration::Network::LocalNet;
    let file = StandingFile::in_data_dir(dir.path(), net);
    let (proven, bans, nh) = (Arc::new(ProvenLedger::new()), Arc::new(BanPolicy::new()), Arc::new(NotHeavierBox::new()));
    let (a, b) = (node(11), node(12));
    // does the file now hold `peer` as proven? (read into fresh tables, as a restart would)
    // ⚠️ It reads a COPY. `load` is the start-up read: it first removes the temp files beside the file, and beside the task's own file that is the
    // task's half-written one. Its rename then fails, it retries only a SAVE_INTERVAL later, and this test failed about one run in twelve.
    let holds = |peer: &NodeId| {
        let copy = tempfile::tempdir().unwrap();
        std::fs::copy(dir.path().join(agc_standing::FILE_NAME), copy.path().join(agc_standing::FILE_NAME)).unwrap();
        let fresh = Arc::new(ProvenLedger::new());
        let t = standing_tables_of(&fresh, &Arc::new(BanPolicy::new()), &Arc::new(NotHeavierBox::new()));
        let r = StandingFile::in_data_dir(copy.path(), net).load(&t);
        r.refused.is_none() && fresh.contains(peer.as_bytes())
    };
    let shutdown = tari_shutdown::Shutdown::new();
    let task = agc_standing::start(file, standing_tables_of(&proven, &bans, &nh), &GenesisOnly, shutdown.to_signal());
    // the first tick is immediate: let it pass over the empty tables, then change one
    time::advance(Duration::from_millis(1)).await;
    // DW-1462: wait until that first (empty) write has LANDED before the change and the next tick. Under paused time a tick missed while the
    // first write was still running is delayed by a whole further SAVE_INTERVAL (MissedTickBehavior::Delay), and the loop below only advances
    // by milliseconds: the test was a coin toss. Waiting for the file is a fixed order, not a weaker assertion.
    let mut first_write = false;
    for _ in 0..200 {
        if dir.path().join(agc_standing::FILE_NAME).exists() {
            first_write = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        time::advance(Duration::from_millis(1)).await;
    }
    assert!(first_write, "the first tick writes the (empty) tables at once");
    proven.record(a.as_bytes());
    time::advance(SAVE_INTERVAL).await;
    let mut written = false;
    for _ in 0..200 {
        if holds(&a) {
            written = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        time::advance(Duration::from_millis(1)).await;
    }
    assert!(written, "a change is on disk within one SAVE_INTERVAL");
    // a later change, then the shutdown: the final write is awaited through the handle
    proven.record(b.as_bytes());
    shutdown.trigger();
    // (real waiting: under paused time a timeout would fire while the blocking write is still running)
    for _ in 0..500 {
        if task.is_finished() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
        tokio::task::yield_now().await;
    }
    assert!(task.is_finished(), "the task ends at shutdown");
    task.await.unwrap();
    assert!(holds(&b) && holds(&a), "the final write holds both");
}

/// Story 20.16 (DW-617, Vikram's read): the reservation branch of `poll_one`, `outbound || forced.contains(peer)`, now `reserve_our_slot`. A peer this
/// node dialled, or one it NAMES, takes a reserved slot (and the seed-credit mark); an inbound stranger takes none. With the branch deleted (or its
/// `forced` half) the first assertions fail.
#[tokio::test]
async fn story_20_16_dw_617_reserve_our_slot_reserves_only_for_dialled_or_named_peers() {
    use crate::agc_peer_sync::reserve_our_slot;
    use std::collections::HashSet;

    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let (named, dialled, stranger) = (node(21), node(22), node(23));
    let forced: HashSet<NodeId> = [named.clone()].into_iter().collect();
    let none: HashSet<NodeId> = HashSet::new();
    let gate = SyncGate::new(Arc::new(tari_core::agc_service::ProvenLedger::new()));
    let proven = gate.shared().proven.clone();
    assert_eq!(proven.outbound_len(), 0);

    reserve_our_slot(false, false, &named, &forced, &gate, &driver).await;
    assert_eq!(proven.outbound_len(), 1, "a NAMED peer takes a reserved slot even on an inbound connection");
    reserve_our_slot(true, false, &dialled, &none, &gate, &driver).await;
    assert_eq!(proven.outbound_len(), 2, "a peer this node dialled takes one");
    reserve_our_slot(false, false, &stranger, &forced, &gate, &driver).await;
    assert_eq!(proven.outbound_len(), 2, "an inbound stranger takes none: the peer cannot ask for a reserved slot");
}

/// Story 27.8 (DW-1485): a peer in `pinned_peers` alone (not in `force_sync_peers`) takes the reserved slot on an inbound connection too. Which of two
/// mutual dials survives is decided by node id, so an operator's named peer is often the inbound one.
#[tokio::test]
async fn story_27_8_a_pinned_peer_on_an_inbound_connection_takes_a_reserved_slot() {
    use crate::agc_peer_sync::reserve_our_slot;
    use std::collections::HashSet;

    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let gate = SyncGate::new(Arc::new(tari_core::agc_service::ProvenLedger::new()));
    let proven = gate.shared().proven.clone();
    reserve_our_slot(false, true, &node(24), &HashSet::new(), &gate, &driver).await;
    assert_eq!(proven.outbound_len(), 1, "a PINNED peer takes a reserved slot even on an inbound connection");
}

// ---- Story 20.19 (D-834, E15): a penalty that follows the address range --------------------------------------------------------------------------

mod story_20_19 {

    use std::{str::FromStr, sync::Arc};

    use tari_comms::peer_manager::NodeId;
    use tari_core::agc_service::ProvenLedger;
    use tari_utilities::ByteArray;

    use std::{net::IpAddr, time::Duration};

    use tari_comms::{
        connection_manager::{pool_address_group, PoolAddressGroup},
        multiaddr::Multiaddr,
    };
    use tokio::time::Instant;

    use crate::agc_range_penalty::{
        penalisable_range,
        RangePenalties,
        LONG_BAN_UNITS,
        MAX_RANGES_PENALISED,
        MAX_PEERS_SEEN,
        MAX_UNITS,
        PENALTY_THRESHOLD,
        SHORT_BAN_UNITS,
        UNIT_DECAY,
    };
    use crate::agc_ban::units_for;
    use tari_core::agc_service::FaultClass;
    use crate::agc_sync_gate::{Admit, Class, SyncGate};

    fn addr(s: &str) -> Multiaddr {
        Multiaddr::from_str(s).unwrap()
    }

    fn node(i: u32) -> NodeId {
        let mut b = [0u8; NodeId::byte_size()];
        b[..4].copy_from_slice(&i.to_le_bytes());
        NodeId::try_from(b.as_slice()).unwrap()
    }

    fn group(s: &str) -> Option<PoolAddressGroup> {
        pool_address_group(&addr(s), &[])
    }

    fn range_of(s: &str) -> IpAddr {
        penalisable_range(&addr(s)).unwrap()
    }

    fn gate_with(ranges: &Arc<RangePenalties>, proven: &Arc<ProvenLedger>) -> Arc<SyncGate> {
        SyncGate::with_tables(proven.clone(), Arc::new(crate::agc_sync_gate::NotHeavierBox::new()), ranges.clone())
    }

    /// E15, the main test. A banned identity returns from a NEW key on the same range: it is a stranger of the lowest class. An identity of an unrelated range is
    /// an ordinary stranger. Control: with no ban, both are ordinary strangers.
    #[tokio::test(start_paused = true)]
    async fn story_20_19_a_banned_identity_returning_on_the_same_range_is_a_lowest_class_stranger() {
        let ranges = Arc::new(RangePenalties::new());
        let proven = Arc::new(ProvenLedger::new());
        let gate = gate_with(&ranges, &proven);
        let (same, other) = (group("/ip4/203.0.113.7/tcp/1"), group("/ip4/198.51.100.7/tcp/1"));
        let now = Instant::now();
        // control: nothing banned
        assert_eq!(gate.class_of_in(&node(1), false, same, now), Class::Inbound);
        assert_eq!(gate.class_of_in(&node(2), false, other, now), Class::Inbound);
        // the first identity (a different key) is banned for a protocol fault, from an address of that range
        assert!(ranges.note_ban(range_of("/ip4/203.0.113.9/tcp/9"), units_for(FaultClass::BadProofOfWork), now));
        assert_eq!(gate.class_of_in(&node(3), false, same, now), Class::Penalised, "a new key on the banned range is the lowest class");
        assert_eq!(gate.class_of_in(&node(4), false, group("/ip4/203.0.200.1/tcp/1"), now), Class::Penalised, "the range is the /16, not the address");
        assert_eq!(gate.class_of_in(&node(5), false, other, now), Class::Inbound, "an unrelated range is not");
        assert_eq!(gate.class_of_in(&node(6), false, None, now), Class::Inbound, "a source with no range (loopback) is not");
    }

    /// The penalty decays over its stated time, and one short ban is not enough: two are.
    #[tokio::test(start_paused = true)]
    async fn story_20_19_the_penalty_decays_over_its_stated_time() {
        let ranges = RangePenalties::new();
        let t = Instant::now();
        let r = range_of("/ip4/203.0.113.7/tcp/1");
        assert!(ranges.note_ban(r, units_for(FaultClass::StalledStream), t));
        assert!(!ranges.is_penalised(group("/ip4/203.0.113.7/tcp/1"), t), "one short ban is below the threshold");
        assert!(ranges.note_ban(r, units_for(FaultClass::StalledStream), t));
        assert!(ranges.is_penalised(group("/ip4/203.0.113.7/tcp/1"), t), "two short bans are over it");
        assert!(!ranges.note_ban(r, units_for(FaultClass::NotHeavier), t), "a class that never bans adds nothing");
        let other = range_of("/ip4/198.51.100.7/tcp/1");
        ranges.note_ban(other, units_for(FaultClass::BadProofOfWork), t);
        let g = group("/ip4/198.51.100.7/tcp/1");
        assert!(ranges.is_penalised(g, t));
        assert!(ranges.is_penalised(g, t + UNIT_DECAY * 2 - Duration::from_secs(1)), "still over after two steps less a second: 4 - 1 = 3");
        assert!(ranges.is_penalised(g, t + UNIT_DECAY * 2), "4 - 2 = 2 is still the threshold");
        assert!(!ranges.is_penalised(g, t + UNIT_DECAY * 3), "4 - 3 = 1: clean below the threshold");
        assert_eq!(ranges.score_at(other, t + UNIT_DECAY * 4), 0);
        // repeated bans never hold a range longer than MAX_UNITS
        for _ in 0..100 {
            ranges.note_ban(other, units_for(FaultClass::BadProofOfWork), t);
        }
        assert_eq!(ranges.score_at(other, t), MAX_UNITS);
        assert!(!ranges.is_penalised(g, t + UNIT_DECAY * MAX_UNITS));
    }

    /// The table is bounded, and many small penalties cannot flush a real one: a table full of one-unit ranges takes no more one-unit ranges and never drops a
    /// range that is over the threshold. Only a LONG ban's range replaces the lowest. Control: a table with room records the newcomer.
    #[tokio::test(start_paused = true)]
    async fn story_20_19_the_table_is_bounded_and_small_penalties_never_flush_a_real_one() {
        let ranges = RangePenalties::new();
        let t = Instant::now();
        let ip = |i: usize| IpAddr::from([10 + (i / 65_536) as u8, (i / 256 % 256) as u8, (i % 256) as u8, 0]);
        let real = ip(5_000);
        assert!(ranges.note_ban(real, units_for(FaultClass::BadProofOfWork), t), "control: room for a newcomer");
        for i in 0..MAX_RANGES_PENALISED * 2 {
            ranges.note_ban(ip(i), units_for(FaultClass::StalledStream), t);
            assert!(ranges.len() <= MAX_RANGES_PENALISED);
        }
        assert_eq!(ranges.len(), MAX_RANGES_PENALISED);
        assert!(ranges.score_at(real, t) >= PENALTY_THRESHOLD, "the real penalty survived 2,048 small ones");
        assert!(!ranges.note_ban(ip(9_999), units_for(FaultClass::StalledStream), t), "an equal newcomer is not recorded");
        // a long ban from a range of its own replaces the lowest (a one-unit range), never the real one
        assert!(ranges.note_ban(ip(9_998), units_for(FaultClass::BadProofOfWork), t));
        assert_eq!(ranges.len(), MAX_RANGES_PENALISED);
        assert!(ranges.score_at(real, t) >= PENALTY_THRESHOLD);
        // a decayed range makes room
        assert!(ranges.note_ban(ip(9_997), units_for(FaultClass::StalledStream), t + UNIT_DECAY * 2));
    }

    /// One bad and one honest identity on ONE address range. The bad one is banned; the honest one, new on the same range, is of the lowest class and is STILL
    /// served: polling every tick behind another stranger of an ordinary range, it goes second, and is granted the gate, never refused.
    #[tokio::test(start_paused = true)]
    async fn story_20_19_an_honest_peer_behind_a_shared_address_is_lowered_never_shut_out() {
        use crate::agc_peer_sync::POLL_INTERVAL;

        let ranges = Arc::new(RangePenalties::new());
        let proven = Arc::new(ProvenLedger::new());
        let gate = gate_with(&ranges, &proven);
        let shared = group("/ip4/203.0.113.7/tcp/1");
        let elsewhere = group("/ip4/198.51.100.7/tcp/1");
        let t = Instant::now();
        let (bad, honest, ordinary) = (node(1), node(2), node(3));
        ranges.note_ban(range_of("/ip4/203.0.113.7/tcp/1"), units_for(FaultClass::BadProofOfWork), t);
        let Admit::Granted(holder) = gate.request_in(&node(100), Class::Dialed, true, None, t) else { panic!("free gate") };
        let mut holder = Some(holder);
        let mut served = Vec::new();
        let mut ordinary_served = false;
        for tick in 0..20u32 {
            let now = t + POLL_INTERVAL * tick;
            if tick == 2 {
                holder = None; // the dialled holder's sync ends
            }
            let _ = &holder;
            let class_h = gate.class_of_in(&honest, false, shared, now);
            assert_eq!(class_h, Class::Penalised);
            if let Admit::Granted(g) = gate.request_in(&honest, class_h, false, shared, now) {
                served.push("honest");
                drop(g);
                break;
            }
            if !ordinary_served {
                let class_o = gate.class_of_in(&ordinary, false, elsewhere, now);
                assert_eq!(class_o, Class::Inbound);
                if let Admit::Granted(g) = gate.request_in(&ordinary, class_o, false, elsewhere, now) {
                    served.push("ordinary");
                    ordinary_served = true;
                    drop(g);
                }
            }
        }
        assert_eq!(served, vec!["ordinary", "honest"], "the honest identity on the penalised range is served, only after the other stranger");
        // the penalty refuses nobody: the banned identity's key is as lowered as any new one on that range
        assert_eq!(gate.class_of_in(&bad, false, shared, t), Class::Penalised);
    }

    /// The penalty is never aimed at a neighbour the node trusts: a PROVEN peer, a peer this node DIALLED and a PINNED / `force_sync_peers` peer on a penalised
    /// range keep their classes. Each is its own assertion; control: a stranger on the same range is lowered.
    #[tokio::test(start_paused = true)]
    async fn story_20_19_a_dialled_pinned_or_proven_peer_is_never_lowered() {
        use std::collections::HashSet;

        use crate::agc_peer_sync::{decide_in, Decision};
        use tari_common_types::types::FixedHash;
        use tari_core::{base_node::sync::agc_sync::AgcTipClaim, chain_storage::chain_model_driver::DrivenTip};

        let ranges = Arc::new(RangePenalties::new());
        let proven = Arc::new(ProvenLedger::new());
        let gate = gate_with(&ranges, &proven);
        let g = group("/ip4/203.0.113.7/tcp/1");
        let t = Instant::now();
        ranges.note_ban(range_of("/ip4/203.0.113.7/tcp/1"), units_for(FaultClass::BadProofOfWork), t);
        let (stranger, proven_peer, dialled, pinned) = (node(1), node(2), node(3), node(4));
        proven.record(proven_peer.as_bytes());
        assert_eq!(gate.class_of_in(&stranger, false, g, t), Class::Penalised, "control: a stranger of that range is lowered");
        assert_eq!(gate.class_of_in(&proven_peer, false, g, t), Class::Proven, "a proven peer keeps its class");
        assert_eq!(gate.class_of_in(&dialled, true, g, t), Class::Dialed, "a peer this node dialled keeps its class");
        // pinned (20.16) is `forced`: the decision reads it as dialled, even on an inbound connection with a range
        let ours = Some((DrivenTip { height: 10, hash: FixedHash::from([1; 32]) }, Some(100u128)));
        let claim = Some(AgcTipClaim { height: 10, hash: FixedHash::from([2; 32]), work: Some(500), pruned_below: None, floor_advertised: true });
        let forced: HashSet<NodeId> = [pinned.clone()].into_iter().collect();
        let Decision::Sync(ticket) = decide_in(&forced, &pinned, false, g, &claim, &ours, &gate, t) else {
            panic!("a pinned peer on a penalised range is served at once as a dialled peer, with no seasoning")
        };
        drop(ticket);
        // and the penalised stranger of the same range is not served at once (seasoning), as before
        let none = HashSet::new();
        assert!(matches!(decide_in(&none, &stranger, false, g, &claim, &ours, &gate, t), Decision::GateBusy));
    }

    /// The range a penalty is kept under is the one `pool_address_group` reads, and never a loopback, an onion or a name.
    #[test]
    fn story_20_19_only_an_ip_range_is_penalised_and_it_is_the_pools_range() {
        assert_eq!(range_of("/ip4/203.0.113.7/tcp/1"), range_of("/ip4/203.0.200.9/tcp/2"));
        assert_ne!(range_of("/ip4/203.0.113.7/tcp/1"), range_of("/ip4/198.51.100.7/tcp/1"));
        assert!(penalisable_range(&addr("/ip4/127.0.0.1/tcp/1")).is_none(), "loopback has no range");
        assert!(penalisable_range(&addr("/dns4/example.org/tcp/1")).is_none(), "a name has none");
        assert!(penalisable_range(&addr("/ip6/2001:db8::1/tcp/1")).is_some());
        let onion = "/onion3/vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd:1234";
        assert!(penalisable_range(&addr(onion)).is_none(), "one onion ban must not penalise every Tor user");
        let ranges = RangePenalties::new();
        assert!(!ranges.is_penalised(Some(PoolAddressGroup::Onion), Instant::now()));
        assert!(!ranges.is_penalised(None, Instant::now()));
    }

    /// The table is kept across a restart with 20.14's file: a node that banned an identity, restarted, and met a new key on the same range still reads it as
    /// the lowest class; the control is a restart with no file.
    #[tokio::test(start_paused = true)]
    async fn story_20_19_the_penalty_survives_a_restart() {
        use crate::agc_standing::{StandingFile, Tables};

        let dir = tempfile::tempdir().unwrap();
        let file = StandingFile::in_data_dir(dir.path(), tari_common::configuration::Network::LocalNet);
        let tables = |ranges: &Arc<RangePenalties>| Tables {
            proven: Arc::new(ProvenLedger::new()),
            bans: Arc::new(tari_core::agc_service::BanPolicy::new()),
            boxed: Arc::new(crate::agc_sync_gate::NotHeavierBox::new()),
            ranges: ranges.clone(),
        };
        let before = Arc::new(RangePenalties::new());
        assert!(before.note_ban(range_of("/ip4/203.0.113.7/tcp/1"), units_for(FaultClass::BadProofOfWork), Instant::now()));
        file.save(&tables(&before)).unwrap();
        let g = group("/ip4/203.0.113.7/tcp/1");
        // restart: a new table, the file read back
        let after = Arc::new(RangePenalties::new());
        let r = file.load(&tables(&after));
        assert_eq!((r.ranges, r.refused), (1, None));
        let gate = gate_with(&after, &Arc::new(ProvenLedger::new()));
        assert_eq!(gate.class_of_in(&node(9), false, g, Instant::now()), Class::Penalised);
        // control: a restart with no file hands the range back clean
        let blank = Arc::new(RangePenalties::new());
        let gate = gate_with(&blank, &Arc::new(ProvenLedger::new()));
        assert_eq!(gate.class_of_in(&node(9), false, g, Instant::now()), Class::Inbound);
    }

    /// The production binding: the node's gate, its ban sink and its standing file read ONE table.
    #[test]
    fn story_20_19_the_gate_and_the_standing_file_read_the_nodes_one_table() {
        let t = crate::agc_peer_sync::node_standing_tables(None);
        let own = crate::agc_peer_sync::node_range_penalties();
        assert!(Arc::ptr_eq(&t.ranges, &own));
        assert!(Arc::ptr_eq(&crate::agc_peer_sync::node_sync_gate().shared().ranges, &own));
    }

    /// Each ban class adds what the module comment says, and a class that never bans adds nothing.
    #[test]
    fn story_20_19_the_units_a_ban_adds() {
        assert_eq!(units_for(FaultClass::BadProofOfWork), LONG_BAN_UNITS);
        assert_eq!(units_for(FaultClass::StalledStream), SHORT_BAN_UNITS);
        assert_eq!(units_for(FaultClass::NotHeavier), 0);
        assert!(LONG_BAN_UNITS >= PENALTY_THRESHOLD && SHORT_BAN_UNITS < PENALTY_THRESHOLD && MAX_UNITS >= LONG_BAN_UNITS);
    }

    /// The operator's PINNED peer (Story 20.16) that `force_sync_peers` does NOT name: its inbound connection on a penalised range is a dialled peer with no range
    /// (`dial_origin`), served at once; the control, the same address unpinned, is a stranger lowered to the lowest class.
    #[tokio::test(start_paused = true)]
    async fn story_20_19_a_pinned_peer_that_is_not_force_synced_is_never_lowered() {
        use std::collections::HashSet;

        use tari_common_types::types::FixedHash;
        use tari_core::{agc_service::ProvenLedger, base_node::sync::agc_sync::AgcTipClaim, chain_storage::chain_model_driver::DrivenTip};

        use crate::agc_peer_sync::{decide_in, dial_origin, Decision};
        use crate::agc_sync_gate::SyncGate;

        let ranges = Arc::new(RangePenalties::new());
        let gate = SyncGate::with_tables(Arc::new(ProvenLedger::new()), Arc::new(crate::agc_sync_gate::NotHeavierBox::new()), ranges.clone());
        let a = addr("/ip4/203.0.113.7/tcp/1");
        let t = Instant::now();
        ranges.note_ban(range_of("/ip4/203.0.113.7/tcp/1"), units_for(FaultClass::BadProofOfWork), t);
        let (pinned, stranger) = (node(1), node(2));
        let ours = Some((DrivenTip { height: 10, hash: FixedHash::from([1; 32]) }, Some(100u128)));
        let claim = Some(AgcTipClaim { height: 10, hash: FixedHash::from([2; 32]), work: Some(500), pruned_below: None, floor_advertised: true });
        let none: HashSet<NodeId> = HashSet::new();
        // control: an unpinned inbound peer has the range, and so the penalty
        let (dialled, range) = dial_origin(false, false, &a, &[]);
        assert!(!dialled && range.is_some());
        assert_eq!(gate.class_of_in(&stranger, dialled, range, t), Class::Penalised);
        // pinned: dialled, no range, the class a dialled peer has, and a grant at its first ask
        let (dialled, range) = dial_origin(false, true, &a, &[]);
        assert!(dialled && range.is_none());
        assert_eq!(gate.class_of_in(&pinned, dialled, range, t), Class::Dialed);
        assert!(matches!(decide_in(&none, &pinned, dialled, range, &claim, &ours, &gate, t), Decision::Sync(_)));
    }

    /// A ban that arrives after the peer hung up is carried to the range the poll last saw it on, and the map of what was seen is bounded.
    #[tokio::test(start_paused = true)]
    async fn story_20_19_a_peer_that_hangs_up_is_still_read_by_the_range_it_was_seen_on() {
        let ranges = RangePenalties::new();
        let t = Instant::now();
        let (hostile, unseen) = (node(1), node(2));
        ranges.observe(hostile.as_bytes(), range_of("/ip4/203.0.113.7/tcp/1"), t);
        assert_eq!(ranges.last_seen_range(hostile.as_bytes(), t), Some(range_of("/ip4/203.0.200.9/tcp/1")), "the /16 it was seen on");
        assert_eq!(ranges.last_seen_range(hostile.as_bytes(), t + crate::agc_range_penalty::SEEN_TTL), None, "older than SEEN_TTL: not returned, the map being far from full");
        assert_eq!(ranges.last_seen_range(unseen.as_bytes(), t), None, "a peer the poll never saw has no range: none is invented");
        for i in 0..(MAX_PEERS_SEEN as u32 * 2) {
            ranges.observe(node(1_000 + i).as_bytes(), range_of("/ip4/198.51.100.7/tcp/1"), t + Duration::from_secs(i as u64));
        }
        assert!(ranges.last_seen_range(node(1_000 + MAX_PEERS_SEEN as u32 * 2 - 1).as_bytes(), t + Duration::from_secs(MAX_PEERS_SEEN as u64 * 2)).is_some());
        assert_eq!(ranges.seen_len(), MAX_PEERS_SEEN);
    }
}

/// A peer whose split search finds nothing, not even the genesis: what a peer of another genesis answers.
struct NoSharedBlock;

#[async_trait::async_trait]
impl AgcSyncPeer for NoSharedBlock {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((100, hash(9))))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        Ok(Some(AgcTipClaim { height: 100, hash: hash(9), work: Some(1_000), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, _: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(None)
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlockHeader>, AgcSyncError> {
        unreachable!("no split, no headers")
    }
    async fn blocks(&self, _: u64, _: u64) -> Result<Vec<tari_core::proto::core::AgcBlock>, AgcSyncError> {
        unreachable!("no split, no blocks")
    }
}

/// Story 28.9: the sync with such a peer is counted, and the count makes one console notice, not one per poll.
#[tokio::test]
async fn story_28_9_a_peer_sharing_not_even_the_genesis_is_said_on_the_console_once_an_hour() {
    use std::time::Instant;

    use tari_core::base_node::sync::agc_sync::other_genesis_count;

    use crate::agc_state_ops::OtherGenesisNotice;

    let driver: Arc<dyn ChainModelDriver> = Arc::new(GenesisOnly);
    let theirs = NoSharedBlock.tip_claim().await.unwrap();
    let before = other_genesis_count();
    AgcSynchronizer::new(driver).sync_with_claim(&NoSharedBlock, theirs).await.expect_err("no common block");
    assert!(other_genesis_count() > before);

    let mut notice = OtherGenesisNotice::default();
    let t = Instant::now();
    assert!(notice.due(0, t).is_none(), "nothing seen, nothing said");
    let said = notice.due(1, t).expect("the first sighting");
    assert!(said.contains("another genesis") && said.contains("`git pull && make node`"), "{said}");
    assert!(notice.due(2, t + Duration::from_secs(60)).is_none(), "not again within the hour");
    assert!(notice.due(2, t + Duration::from_secs(7_200)).is_none(), "nothing new");
    assert!(notice.due(3, t + Duration::from_secs(7_200)).is_some(), "still happening");
}

// ---- a branch deeper than this node will take ----------------------------------------------------------------------------------------

/// The real engine's refusal of a branch it cannot follow. The rewind cap is a day of blocks, so it is taken from the engine's other
/// bound of the same kind (a branch longer than the cap), which the synchronizer reads the same way.
fn past_the_cap() -> Box<dyn Fn() -> DriverError + Send + Sync> {
    use tari_core::{chain_storage::agc_selector::ChainModelHost, consensus::BaseNodeConsensusManager, proof_of_work::randomx_factory::RandomXFactory};
    let net = tari_common::configuration::Network::LocalNet;
    let dir = tempfile::tempdir().unwrap();
    let rules = BaseNodeConsensusManager::builder(net).build().unwrap();
    let host = ChainModelHost::start(net, rules, dir.path(), tari_storage::lmdb_store::LMDBConfig::default(), RandomXFactory::default()).unwrap();
    ChainModelDriver::apply_genesis(&host).unwrap();
    let too_long = usize::try_from(tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS).unwrap() + 1;
    Box::new(move || {
        let _held = &dir;
        host.check_headers_bytes(0, vec![vec![0u8]; too_long]).expect_err("longer than a branch may be")
    })
}

fn too_deep_driver(work_after_apply: u64) -> Arc<GateDriver> {
    let mut driver = GateDriver::new(work_after_apply);
    Arc::get_mut(&mut driver).unwrap().too_deep = Some(past_the_cap());
    driver
}

/// A peer whose chain parts from ours below our tip. A header takes `per_header`, unless it is one of those that already came in an
/// earlier sync and `remembers` is set: that stands for a node whose own hashing is the slow part, and which does not hash a header twice.
struct DeepPeer {
    headers: u64,
    per_header: Duration,
    remembers: bool,
    came: AtomicU64,
    /// Serve this many headers above the fork and no more, and claim another tip at each ask: every round then ends in "the peer moved".
    moves_after: Option<u64>,
    /// First serve the one block above our tip, on our chain, and only then show the deep branch.
    extends_first: bool,
    extended: std::sync::atomic::AtomicBool,
    tips: AtomicU64,
    /// Send this many headers of the deep branch, then nothing more.
    stalls_after: Option<u64>,
    /// Once headers have come, claim another tip only this many blocks above the fork, and stay there.
    then_only: Option<u64>,
}

impl DeepPeer {
    fn new(headers: u64, per_header: Duration) -> Self {
        Self {
            headers,
            per_header,
            remembers: false,
            came: AtomicU64::new(0),
            moves_after: None,
            extends_first: false,
            extended: Default::default(),
            tips: AtomicU64::new(0),
            stalls_after: None,
            then_only: None,
        }
    }

    fn on_our_chain(&self) -> bool {
        self.extends_first && !self.extended.load(Ordering::SeqCst)
    }

    fn fork(&self) -> u64 {
        if self.on_our_chain() { FORK } else { FORK - 2 }
    }
}

#[async_trait::async_trait]
impl AgcSyncPeer for DeepPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let (height, tip, work) = if self.on_our_chain() {
            (FORK + 1, hash(98), 1_000)
        } else {
            let asked = if self.moves_after.is_some() { self.tips.fetch_add(1, Ordering::SeqCst) } else { 0 };
            let moved = if self.then_only.is_some() { self.came.load(Ordering::SeqCst).min(1) } else { asked };
            let headers = if moved > 0 { self.then_only.unwrap_or(self.headers) } else { self.headers };
            (FORK - 2 + headers, hash(100 + u8::try_from(moved % 100).unwrap()), 2_000)
        };
        Ok(Some(AgcTipClaim { height, hash: tip, work: Some(work), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(points.iter().map(|(h, _)| *h).find(|h| *h <= self.fork()))
    }
    async fn headers_credited(&self, start: u64, asked: u64, lanes: &tari_core::base_node::sync::agc_sync::SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        let before = start - self.fork() - 1;
        let serve = self.moves_after.map_or(asked, |most| most.saturating_sub(before).min(asked));
        for i in before + 1..=before + serve {
            if self.stalls_after.is_some_and(|n| i > n) {
                std::future::pending::<()>().await;
            }
            if !(self.remembers && i <= self.came.load(Ordering::SeqCst)) {
                time::sleep(self.per_header).await;
            }
            self.came.fetch_max(i, Ordering::SeqCst);
            lanes.note_header_arrived();
        }
        Ok((start..start + serve).map(a_header).collect())
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        unreachable!("the synchronizer asks with its lanes")
    }
    async fn blocks(&self, start: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        assert!(self.on_our_chain(), "no body of a branch that is too deep is asked for");
        self.extended.store(true, Ordering::SeqCst);
        Ok(vec![a_block_under(a_header(start))])
    }
}

/// Held aside for the short period only, not banned, not credited, and nothing of it for the standing file.
fn assert_aside_and_not_kept(r: &ArchiveRun) {
    let (boxed, now) = (&r.lease.shared.boxed, time::Instant::now());
    assert!(boxed.is_boxed(r.peer.as_bytes(), now));
    assert!(!boxed.is_boxed(r.peer.as_bytes(), now + DEFAULT_SHORT_BAN_PERIOD + Duration::from_secs(1)), "for the short period only");
    assert!(boxed.snapshot().is_empty(), "a restart forgets it: the chain may be another one by then");
    assert!(!r.bans.is_banned(r.peer.as_bytes()) && !proven(r));
}

/// A peer that sends one good header every 5 s of a branch this node will never take holds the gate for the ceiling of ONE batch. Each
/// batch used to raise the ceiling by another, so the same drip held it for two hours.
#[tokio::test(start_paused = true)]
async fn a_slow_header_drip_of_a_branch_too_deep_holds_the_gate_for_one_batch_only() {
    let _turn = crate::drop_counters::counter_turn();
    let whole = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;
    let r = sync_of(too_deep_driver(10), &DeepPeer::new(whole, PER_BLOCK_BUDGET), node(90), Lease::detached()).await;
    assert_eq!(r.elapsed, sync_ceiling(HEADER_ASK_BATCH));
    assert_eq!(r.lease.verified(), 0, "none of it is work done for this node");
    assert_aside_and_not_kept(&r);
}

/// Nor does a new round lengthen the hold: a peer that says its tip moved each time a batch is in, or is one header short of being in.
#[tokio::test(start_paused = true)]
async fn a_peer_that_keeps_moving_without_verified_work_does_not_lengthen_its_ceiling() {
    let _turn = crate::drop_counters::counter_turn();
    for most in [HEADER_ASK_BATCH, HEADER_ASK_BATCH - 1] {
        let whole = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;
        let peer = DeepPeer { moves_after: Some(most), ..DeepPeer::new(whole, Duration::from_millis(4_500)) };
        let r = sync_of(too_deep_driver(10), &peer, node(90), Lease::detached()).await;
        assert_eq!(r.elapsed, sync_ceiling(HEADER_ASK_BATCH), "{most} headers a round");
        assert_eq!(r.lease.verified(), 0, "{most} headers a round");
    }
}

/// A peer whose link stalls after it showed the deep branch is boxed for the long period, as any peer that stalls, but the box is not
/// kept: after a resync it is one of the peers to ask.
#[tokio::test(start_paused = true)]
async fn a_peer_that_stalls_after_a_branch_too_deep_is_boxed_and_not_kept() {
    let _turn = crate::drop_counters::counter_turn();
    let peer = DeepPeer { stalls_after: Some(HEADER_ASK_BATCH), ..DeepPeer::new(2 * HEADER_ASK_BATCH, Duration::from_millis(10)) };
    let r = sync_of(too_deep_driver(10), &peer, node(90), Lease::detached()).await;
    let (boxed, now) = (&r.lease.shared.boxed, time::Instant::now());
    assert!(r.elapsed < sync_ceiling(HEADER_ASK_BATCH), "cut for the stall, not at the ceiling: {:?}", r.elapsed);
    assert!(boxed.is_boxed(r.peer.as_bytes(), now + DEFAULT_SHORT_BAN_PERIOD + Duration::from_secs(1)), "for the long period");
    assert!(boxed.snapshot().is_empty(), "a restart forgets it");
    assert!(!r.bans.is_banned(r.peer.as_bytes()));
}

/// A round that verified nothing gives no more time, and it takes none back: a peer on a thin link whose chain is replaced by a short one
/// while its first headers arrive is heard to the end.
#[tokio::test(start_paused = true)]
async fn a_new_round_of_fewer_blocks_does_not_shorten_the_ceiling() {
    let _turn = crate::drop_counters::counter_turn();
    let peer =
        DeepPeer { moves_after: Some(HEADER_ASK_BATCH - 1), then_only: Some(2), ..DeepPeer::new(HEADER_ASK_BATCH, Duration::from_millis(700)) };
    let driver = too_deep_driver(10);
    let r = sync_of(driver.clone(), &peer, node(90), Lease::detached()).await;
    assert!(r.elapsed > sync_ceiling(2), "the case needs a first round longer than the second one's own ceiling: {:?}", r.elapsed);
    assert_eq!(driver.weighed.load(Ordering::SeqCst), 2, "the second round was heard to its end");
}

/// The short ceiling does not keep a slow node from its verdict. It needs longer than one ceiling for the whole branch; it is cut once,
/// and at the next ask it goes on from the headers it already proved, and the whole of what it asked for is weighed for the stuck report.
#[tokio::test(start_paused = true)]
async fn a_node_too_slow_for_one_ceiling_judges_a_branch_too_deep_at_a_later_ask() {
    let _turn = crate::drop_counters::counter_turn();
    let whole = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;
    let peer = DeepPeer { remembers: true, ..DeepPeer::new(whole, Duration::from_millis(400)) };
    let (driver, ledger) = (too_deep_driver(10), Lease::detached());
    let first = sync_of(driver.clone(), &peer, node(90), next_lease(&ledger)).await;
    assert_eq!(first.elapsed, sync_ceiling(HEADER_ASK_BATCH), "the case needs a node slower than one ceiling");
    assert_eq!(driver.weighed.load(Ordering::SeqCst), 0);
    let second = sync_of(driver.clone(), &peer, node(90), next_lease(&ledger)).await;
    assert!(second.elapsed < sync_ceiling(HEADER_ASK_BATCH), "{:?}", second.elapsed);
    assert_eq!(driver.weighed.load(Ordering::SeqCst), whole);
    assert_aside_and_not_kept(&second);
}

/// A peer whose block this node applied in the same sync is not set aside for the deep branch it shows next: it is a peer that delivers.
#[tokio::test(start_paused = true)]
async fn a_peer_that_applied_a_block_before_its_branch_too_deep_is_not_set_aside() {
    let _turn = crate::drop_counters::counter_turn();
    let driver = too_deep_driver(1_000);
    let peer = DeepPeer { extends_first: true, ..DeepPeer::new(HEADER_ASK_BATCH, Duration::ZERO) };
    let r = sync_of(driver.clone(), &peer, node(90), Lease::detached()).await;
    assert_eq!(driver.weighed.load(Ordering::SeqCst), HEADER_ASK_BATCH, "it did reach the branch it cannot follow");
    assert_eq!(r.applied, 1);
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()));
    assert!(proven(&r));
}

// ---- the sync's time is for new work -------------------------------------------------------------------------------------------------

/// A peer that shows the same `shows` headers in every round and claims another tip at each ask. With `more` it claims a longer chain than
/// it shows, so a round ends for want of headers; without, a round ends for want of the first body. It waits `wait` before the headers
/// of each round but the first.
struct Repeater {
    shows: u64,
    more: u64,
    wait: Duration,
    /// Serve this many bodies of a round before it says its tip moved.
    bodies: u64,
    fork: u64,
    tips: AtomicU64,
    rounds: AtomicU64,
}

impl Repeater {
    fn new(shows: u64, more: u64, wait: Duration) -> Self {
        Self { shows, more, wait, bodies: 0, fork: FORK, tips: AtomicU64::new(0), rounds: AtomicU64::new(0) }
    }
}

#[async_trait::async_trait]
impl AgcSyncPeer for Repeater {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        let tip = hash(100 + u8::try_from(self.tips.fetch_add(1, Ordering::SeqCst) % 100).unwrap());
        Ok(Some(AgcTipClaim { height: self.fork + self.shows + self.more, hash: tip, work: Some(1_000), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        Ok(points.iter().map(|(h, _)| *h).find(|h| *h <= self.fork))
    }
    async fn headers(&self, start: u64, asked: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        if start == self.fork + 1 && self.rounds.fetch_add(1, Ordering::SeqCst) > 0 {
            time::sleep(self.wait).await;
        }
        Ok((start..start + asked).filter(|h| *h <= self.fork + self.shows).map(a_header).collect())
    }
    async fn blocks(&self, start: u64, _: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        if start > self.fork + self.bodies {
            return Ok(Vec::new());
        }
        time::sleep(PER_BLOCK_BUDGET).await;
        Ok(vec![a_block_under(a_header(start))])
    }
}

async fn hold_of(peer: Repeater) -> ArchiveRun {
    let r = sync_of(GateDriver::new(10), &peer, node(90), Lease::detached()).await;
    println!("held for {:?}: {} header(s), {} more claimed, {} body(ies), {} verified", r.elapsed, peer.shows, peer.more, peer.bodies, r.lease.verified());
    r
}

/// Headers shown again are not new work: a peer that shows many headers once, and then the same ones each time it says its tip moved,
/// is set aside like one whose branch cannot be taken. The wait between rounds is well inside every other line.
#[tokio::test(start_paused = true)]
async fn dw_2423_headers_shown_again_do_not_keep_the_gate() {
    let _turn = crate::drop_counters::counter_turn();
    let whole = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;
    let many = whole / HEADER_ASK_BATCH * HEADER_ASK_BATCH;
    let r = hold_of(Repeater::new(many, whole - many, Duration::from_secs(60))).await;
    // The lanes are read at every `PACE_CHECK`: one reading late to start, one late to end.
    assert!(r.elapsed <= crate::agc_sync_gate::NOTHING_NEW_LIMIT + 2 * PACE_CHECK, "{:?}", r.elapsed);
    assert_eq!(r.lease.verified(), many, "each header is counted once");
    assert_aside_and_not_kept(&r);
}

/// Nor does a header shown again make the ceiling longer than what was shown allows.
#[tokio::test(start_paused = true)]
async fn dw_2423_a_few_headers_shown_again_do_not_lengthen_the_ceiling() {
    let _turn = crate::drop_counters::counter_turn();
    let r = hold_of(Repeater::new(1, 0, Duration::from_secs(4))).await;
    assert!(r.elapsed <= sync_ceiling(2), "{:?}", r.elapsed);
    assert_eq!(r.lease.verified(), 1);
}

/// Nor do the bodies of a branch served again.
#[tokio::test(start_paused = true)]
async fn dw_2423_a_body_served_again_does_not_lengthen_the_ceiling() {
    let _turn = crate::drop_counters::counter_turn();
    let branch = Repeater { bodies: 1, fork: FORK - 1, ..Repeater::new(2, 0, Duration::ZERO) };
    let r = hold_of(branch).await;
    assert!(r.elapsed <= sync_ceiling(4), "{:?}", r.elapsed);
}

/// Bodies served again are not new work either, however long the ceiling: the peer shows a whole branch of headers, which is worth two hours,
/// and then the same bodies of it in every round.
#[tokio::test(start_paused = true)]
async fn dw_2423_bodies_served_again_under_a_long_ceiling_do_not_keep_the_gate() {
    let _turn = crate::drop_counters::counter_turn();
    let whole = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;
    let r = hold_of(Repeater { bodies: 127, fork: FORK - 1, ..Repeater::new(whole, 0, Duration::ZERO) }).await;
    let new_work = 127 * PER_BLOCK_BUDGET;
    assert!(r.elapsed <= new_work + sync_ceiling(HEADER_ASK_BATCH) + 3 * PACE_CHECK, "{:?}", r.elapsed);
    assert_aside_and_not_kept(&r);
}

/// What an honest peer's chain does in mid-sync: when it is asked for a header (or a body) at `at` blocks above the fork, it answers nothing,
/// because it just replaced all but its first `keep` blocks, and it now holds `len`.
#[derive(Clone, Copy)]
struct Moves {
    body: bool,
    at: u64,
    keep: u64,
    len: u64,
}

/// An honest peer that serves whatever its chain holds, and whose chain moves as `script` says. Once this node holds all of it, it finds
/// `finds` blocks, `grows` times.
struct LivePeer {
    fork: u64,
    chain: Mutex<Vec<proto::core::AgcBlockHeader>>,
    script: Mutex<std::collections::VecDeque<Moves>>,
    /// The last height both chains hold.
    shared: AtomicU64,
    versions: AtomicU64,
    grows: AtomicU64,
    finds: u64,
    /// Every answer takes this long, a header this much more, and one the node never proved before this much more again.
    round_trip: Duration,
    per_header: Duration,
    per_new_header: Duration,
    per_body: Duration,
    proved: Mutex<std::collections::HashSet<u64>>,
}

impl LivePeer {
    fn new(fork: u64, len: u64, script: Vec<Moves>) -> Self {
        let peer = Self {
            fork,
            chain: Mutex::default(),
            script: Mutex::new(script.into()),
            shared: AtomicU64::new(fork),
            versions: AtomicU64::new(0),
            grows: AtomicU64::new(0),
            finds: 0,
            round_trip: Duration::from_millis(200),
            per_header: Duration::ZERO,
            per_new_header: Duration::ZERO,
            per_body: Duration::ZERO,
            proved: Mutex::default(),
        };
        peer.replace(0, len);
        peer
    }

    /// Keep `keep` blocks above the fork and mine on to `len`.
    fn replace(&self, keep: u64, len: u64) {
        let version = self.versions.fetch_add(1, Ordering::SeqCst) + 1;
        let mut chain = self.chain.lock().unwrap();
        chain.truncate(usize::try_from(keep).unwrap());
        for height in self.fork + keep + 1..=self.fork + len {
            let header = a_header(height);
            chain.push(proto::core::AgcBlockHeader { timestamp: header.timestamp + version, ..header });
        }
        self.shared.fetch_min(self.fork + keep, Ordering::SeqCst);
    }

    fn len(&self) -> u64 {
        self.chain.lock().unwrap().len() as u64
    }

    /// Does the chain move at this ask, for `asked` headers or bodies from `start`?
    fn moved(&self, body: bool, start: u64, asked: u64) -> bool {
        let mut script = self.script.lock().unwrap();
        let next = script.front().copied().filter(|m| m.body == body && start <= self.fork + m.at && self.fork + m.at < start + asked);
        if let Some(m) = next {
            script.pop_front();
            self.replace(m.keep, m.len);
        }
        next.is_some()
    }
}

#[async_trait::async_trait]
impl AgcSyncPeer for LivePeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        time::sleep(self.round_trip).await;
        if self.shared.load(Ordering::SeqCst) == self.fork + self.len() && self.grows.load(Ordering::SeqCst) > 0 {
            self.grows.fetch_sub(1, Ordering::SeqCst);
            self.replace(self.len(), self.len() + self.finds);
        }
        // the fake chain model calls the tip of a chain it took `hash(9)`
        let all_taken = self.shared.load(Ordering::SeqCst) == self.fork + self.len();
        let tip = if all_taken { hash(9) } else { hash(100 + u8::try_from(self.versions.load(Ordering::SeqCst) % 100).unwrap()) };
        Ok(Some(AgcTipClaim { height: self.fork + self.len(), hash: tip, work: Some(1_000), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        time::sleep(self.round_trip).await;
        Ok(points.iter().map(|(h, _)| *h).find(|h| *h <= self.shared.load(Ordering::SeqCst)))
    }
    async fn headers_credited(&self, start: u64, asked: u64, lanes: &tari_core::base_node::sync::agc_sync::SyncLanes) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        time::sleep(self.round_trip).await;
        if self.moved(false, start, asked) {
            return Ok(Vec::new());
        }
        let from = usize::try_from(start - self.fork - 1).unwrap();
        let out: Vec<_> = self.chain.lock().unwrap().iter().skip(from).take(usize::try_from(asked).unwrap()).cloned().collect();
        for h in &out {
            let new = self.proved.lock().unwrap().insert(h.timestamp);
            time::sleep(self.per_header + if new { self.per_new_header } else { Duration::ZERO }).await;
            lanes.note_header_arrived();
        }
        Ok(out)
    }
    async fn headers(&self, _: u64, _: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        unreachable!("the synchronizer asks with its lanes")
    }
    async fn blocks(&self, start: u64, asked: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        time::sleep(self.round_trip).await;
        if self.moved(true, start, 1) {
            return Ok(Vec::new());
        }
        time::sleep(self.per_body).await;
        assert!(asked > 0);
        let header = self.chain.lock().unwrap()[usize::try_from(start - self.fork - 1).unwrap()].clone();
        // an extension's block is this node's as soon as it is served; a side branch is taken whole, at its last block
        if self.fork == FORK || start == self.fork + self.len() {
            self.shared.store(start, Ordering::SeqCst);
        }
        Ok(vec![a_block_under(header)])
    }
}

/// The sync took the whole of the peer's chain, and the peer lost nothing by it.
async fn taken_whole(name: &str, peer: &LivePeer) -> ArchiveRun {
    taken_whole_by(GateDriver::new(1_000), name, peer).await
}

async fn taken_whole_by(mut driver: Arc<GateDriver>, name: &str, peer: &LivePeer) -> ArchiveRun {
    Arc::get_mut(&mut driver).unwrap().reorg_switches = true;
    let r = sync_of(driver.clone(), peer, node(90), Lease::detached()).await;
    println!("{name}: {:?}", r.elapsed);
    assert_eq!(driver.tip().unwrap().unwrap().height, peer.fork + peer.len(), "{name}");
    assert!(peer.script.lock().unwrap().is_empty(), "{name}: every move of the script was played");
    assert!(!r.lease.shared.boxed.is_boxed(r.peer.as_bytes(), time::Instant::now()), "{name}: not set aside");
    assert!(!r.bans.is_banned(r.peer.as_bytes()), "{name}");
    assert!(proven(&r), "{name}");
    r
}

/// A thin link brings 1,440 headers in 41 s, and the peer's tip is replaced near the end of them, twice.
#[tokio::test(start_paused = true)]
async fn dw_2423_a_tip_that_moves_while_a_slow_link_brings_a_whole_branch_is_heard_to_the_end() {
    let _turn = crate::drop_counters::counter_turn();
    let whole = tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS;
    let again = Moves { body: false, at: whole - 1, keep: whole - 2, len: whole };
    let peer = LivePeer { per_header: Duration::from_millis(28), per_body: Duration::from_secs(1), ..LivePeer::new(FORK, whole, vec![again, again]) };
    let r = taken_whole("a thin link", &peer).await;
    assert!(r.elapsed > Duration::from_secs(3 * 38 + 1_440), "the case needs the headers to come three times: {:?}", r.elapsed);
}

/// The peer itself reorganises while this node takes its chain: while it extends ours, and while it is a branch off ours, whose bodies
/// are then asked for again.
#[tokio::test(start_paused = true)]
async fn dw_2423_a_peer_that_reorganises_in_mid_sync_is_followed() {
    let _turn = crate::drop_counters::counter_turn();
    for fork in [FORK, FORK - 3] {
        let reorg = Moves { body: true, at: 80, keep: 70, len: 101 };
        let peer = LivePeer { per_body: Duration::from_secs(4), ..LivePeer::new(fork, 100, vec![reorg]) };
        taken_whole(if fork == FORK { "a reorganised extension" } else { "a reorganised branch" }, &peer).await;
    }
}

/// A node that hashes a header in 1.5 s (no JIT) and does not hash one twice, on a chain whose tip moves as it goes.
#[tokio::test(start_paused = true)]
async fn dw_2423_a_node_slow_to_hash_is_not_cut() {
    let _turn = crate::drop_counters::counter_turn();
    let again = Moves { body: false, at: 599, keep: 590, len: 601 };
    let peer = LivePeer {
        per_header: Duration::from_millis(28),
        per_new_header: Duration::from_millis(1_500),
        per_body: Duration::from_secs(2),
        ..LivePeer::new(FORK, 600, vec![again])
    };
    taken_whole("a slow node", &peer).await;
}

/// Near the tip a sync is many short rounds, each with one or two new blocks, over a slow round trip.
#[tokio::test(start_paused = true)]
async fn dw_2423_many_quick_rounds_near_the_tip_are_not_cut() {
    let _turn = crate::drop_counters::counter_turn();
    for finds in [1, 2] {
        let peer = LivePeer { finds, grows: AtomicU64::new(300), round_trip: Duration::from_millis(700), ..LivePeer::new(FORK, 1, Vec::new()) };
        taken_whole("near the tip", &peer).await;
    }
}

/// A short branch over a slow link, whose last block is replaced three times while its bodies come: the headers that must come again are not
/// new work, but the peer is not dripping.
#[tokio::test(start_paused = true)]
async fn dw_2423_a_short_branch_sent_again_over_a_slow_link_is_not_a_drip() {
    let _turn = crate::drop_counters::counter_turn();
    let again = Moves { body: true, at: 40, keep: 39, len: 40 };
    let peer = LivePeer {
        per_header: Duration::from_millis(2_500),
        round_trip: Duration::from_millis(50),
        ..LivePeer::new(FORK - 1, 40, vec![again, again, again])
    };
    taken_whole("a short branch", &peer).await;
}

/// The time with nothing new is the time spent waiting for the peer: this node's own switch to a branch, however long, is not held against
/// the peer that sent it. The same time spent waiting in the body phase is.
#[tokio::test(start_paused = true)]
async fn dw_2423_this_nodes_own_switch_is_not_time_with_nothing_new() {
    use crate::agc_sync_gate::{NothingNew, NOTHING_NEW_LIMIT};
    for switching in [true, false] {
        let (lanes, progress) = (tari_core::base_node::sync::agc_sync::SyncLanes::new(), AtomicU64::new(1));
        let mut nothing_new = NothingNew::default();
        lanes.begin_round(&progress);
        lanes.begin_bodies(&progress);
        if switching {
            lanes.own_work_begins();
        }
        time::sleep(2 * NOTHING_NEW_LIMIT).await;
        assert_eq!(nothing_new.too_long(&lanes, 1, time::Instant::now()), !switching);
        lanes.begin_round(&progress);
        time::sleep(NOTHING_NEW_LIMIT + Duration::from_secs(1)).await;
        assert!(nothing_new.too_long(&lanes, 1, time::Instant::now()), "the next round waits for the peer again");
    }
}

/// The same through a whole sync, and for the blocks of an extension: 300 blocks this node checks at once, then 100 that take it 6 s each. The
/// peer needs 3 s a block throughout, which is inside the pace.
#[tokio::test(start_paused = true)]
async fn a_peer_is_not_set_aside_for_the_time_this_node_checks_its_blocks() {
    let _turn = crate::drop_counters::counter_turn();
    let mut driver = GateDriver::new(1_000);
    Arc::get_mut(&mut driver).unwrap().slow_apply = (FORK + 300, Duration::from_secs(6));
    let peer = LivePeer { per_body: Duration::from_secs(3), ..LivePeer::new(FORK, 400, Vec::new()) };
    let r = taken_whole_by(driver, "slow checks", &peer).await;
    assert!(r.elapsed >= Duration::from_secs(300 * 3 + 100 * 9), "the checks took their time: {:?}", r.elapsed);
}

/// And for a branch that this node weighs for longer than a peer may bring nothing new.
#[tokio::test(start_paused = true)]
async fn a_peer_is_not_set_aside_for_the_time_this_node_weighs_its_branch() {
    let _turn = crate::drop_counters::counter_turn();
    let mut driver = GateDriver::new(1_000);
    Arc::get_mut(&mut driver).unwrap().slow_choice = Duration::from_secs(700);
    let r = taken_whole_by(driver, "a slow choice", &LivePeer::new(FORK - 1, 400, Vec::new())).await;
    assert!(r.elapsed >= Duration::from_secs(700), "the choice took its time: {:?}", r.elapsed);
}

// ---- what the block push announces of a sync ------------------------------------------------------------------------------------

/// A node whose applied blocks go to the push's queue, and the push's own turns (`next_turn`, `still_the_tip`, `dispatch_block`) with one peer
/// and a sender that only writes down what it is given: `(height, when)`.
struct Push {
    driver: Arc<GateDriver>,
    queue: Arc<BlockRelayQueue>,
    lease: Lease,
    sent: Arc<Mutex<Vec<(u64, time::Instant)>>>,
    started: time::Instant,
}

impl Push {
    /// A node under a peer `blocks` above it. `watching`: the push reads the sync's own catch-up; without it, one no sync ever writes to.
    fn new(blocks: u64, watching: bool) -> Self {
        let queue = Arc::new(BlockRelayQueue::new_blocks());
        let mut driver = GateDriver::new(1_000);
        Arc::get_mut(&mut driver).unwrap().publish = Some((queue.clone(), FORK + blocks));
        let lease = Lease::detached();
        let catch_up = if watching { lease.shared.catch_up.clone() } else { Arc::default() };
        let sent: Arc<Mutex<Vec<(u64, time::Instant)>>> = Arc::default();
        let (dyn_driver, turns, log): (Arc<dyn ChainModelDriver>, _, _) = (driver.clone(), queue.clone(), sent.clone());
        tokio::spawn(async move {
            let (mut held, mut ledger, peer_sends) = (None, SentLedger::new(), PeerSends::default());
            let permits = Arc::new(Semaphore::new(MAX_CONCURRENT_SENDS));
            let (failed_tx, _failed_rx) = tokio::sync::mpsc::unbounded_channel();
            loop {
                let block = next_turn(&turns, &catch_up, &mut held).await;
                if still_the_tip(&dyn_driver, &block).await {
                    let log = log.clone();
                    dispatch_block(&block, vec![(node(1), ())], &mut ledger, &permits, &peer_sends, &failed_tx, move |_, _, b: RelayBlock| {
                        log.lock().unwrap().push((b.height, time::Instant::now()));
                        std::future::ready(true)
                    });
                }
            }
        });
        Self { driver, queue, lease, sent, started: time::Instant::now() }
    }

    async fn sync(&self, rpc: &Archive) -> ArchiveRun {
        let lease = Lease { shared: self.lease.shared.clone(), ..Lease::detached() };
        let run = sync_of(self.driver.clone(), rpc, node(90), lease).await;
        time::sleep(HELD_AT_MOST * 2).await;
        run
    }

    /// The heights announced, as blocks above where the node began.
    fn announced(&self) -> Vec<u64> {
        self.sent.lock().unwrap().iter().map(|(h, _)| h - FORK).collect()
    }

    fn announced_after(&self) -> Vec<Duration> {
        self.sent.lock().unwrap().iter().map(|(_, at)| *at - self.started).collect()
    }
}

/// The bytes of the block whose header is `a_header(n)`.
fn bytes_under(n: u64) -> Vec<u8> {
    AgcBlock::try_from(a_block_under(a_header(n))).expect("it converts").to_bytes().expect("it encodes")
}

const STEP: Duration = Duration::from_secs(1);

#[tokio::test(start_paused = true)]
async fn block_relay_a_sync_of_many_blocks_announces_only_its_last() {
    let _turn = crate::drop_counters::counter_turn();
    let before = count(DropReason::BlockRelayCatchingUp);
    let push = Push::new(6, true);
    let run = push.sync(&Archive::new(6, 6, STEP, AfterBlocks::Reset)).await;
    assert_eq!(run.applied, 6);
    assert_eq!(push.announced(), [6]);
    assert_eq!(push.announced_after(), [STEP * 6], "and as soon as it is applied");
    assert_eq!(count(DropReason::BlockRelayCatchingUp) - before, 5, "each block held back is counted");
    // The control: the same sync, and a push that is told nothing of it, announces every block. Each is the tip at its turn.
    let blind = Push::new(6, false);
    blind.sync(&Archive::new(6, 6, STEP, AfterBlocks::Reset)).await;
    assert_eq!(blind.announced(), [1, 2, 3, 4, 5, 6]);
}

#[tokio::test(start_paused = true)]
async fn block_relay_a_sync_of_one_block_is_announced_at_once() {
    let _turn = crate::drop_counters::counter_turn();
    let before = count(DropReason::BlockRelayCatchingUp);
    let push = Push::new(1, true);
    push.sync(&Archive::new(1, 1, STEP, AfterBlocks::Reset)).await;
    assert_eq!((push.announced(), push.announced_after()), (vec![1], vec![STEP]));
    assert_eq!(count(DropReason::BlockRelayCatchingUp), before, "never held");
}

#[tokio::test(start_paused = true)]
async fn block_relay_a_mined_or_pushed_block_during_a_long_sync_is_announced() {
    let _turn = crate::drop_counters::counter_turn();
    let push = Push::new(6, true);
    let (driver, queue, catch_up) = (push.driver.clone(), push.queue.clone(), push.lease.shared.catch_up.clone());
    let others = tokio::spawn(async move {
        // The host's part for a block that is not the sync's: it becomes the tip and goes on the queue.
        let offer = |mark: u8, bytes: Vec<u8>, from_peer: Option<Vec<u8>>| {
            let mut tip = driver.tip.lock().unwrap();
            tip.hash = hash(mark);
            queue.push(RelayBlock { height: tip.height, hash: [mark; 32], bytes: Arc::new(bytes), from_peer });
        };
        time::sleep(STEP * 5 / 2).await;
        assert!(!catch_up.has_more_behind(&bytes_under(999)));
        offer(200, bytes_under(999), None);
        time::sleep(STEP * 2).await;
        // One of the sync's own blocks, but a peer pushed it.
        assert!(catch_up.has_more_behind(&bytes_under(FORK + 4)), "a block the sync brings with more behind it");
        offer(201, bytes_under(FORK + 4), Some(node(8).as_bytes().to_vec()));
    });
    push.sync(&Archive::new(6, 6, STEP, AfterBlocks::Reset)).await;
    others.await.unwrap();
    assert_eq!(push.announced(), [2, 4, 6], "the mined block, the pushed one, and the sync's last");
    assert_eq!(push.announced_after(), [STEP * 5 / 2, STEP * 9 / 2, STEP * 6]);
}

#[tokio::test(start_paused = true)]
async fn block_relay_a_cut_sync_announces_the_block_it_was_cut_on() {
    let _turn = crate::drop_counters::counter_turn();
    let push = Push::new(6, true);
    let run = push.sync(&Archive::new(6, 3, STEP, AfterBlocks::Reset)).await;
    assert_eq!(run.applied, 3);
    assert_eq!((push.announced(), push.announced_after()), (vec![3], vec![run.elapsed]), "when the sync ends, and not later");
    assert!(run.elapsed < HELD_AT_MOST);
}

/// A peer that stops serving keeps the sync open until the pace line cuts it. It cannot keep the node silent about a block that long.
#[tokio::test(start_paused = true)]
async fn block_relay_a_stalled_sync_holds_a_block_no_longer_than_its_bound() {
    let _turn = crate::drop_counters::counter_turn();
    let push = Push::new(6, true);
    let run = push.sync(&Archive::new(6, 3, STEP, AfterBlocks::Silence)).await;
    assert!(run.elapsed > STEP * 3 + HELD_AT_MOST, "the sync was still running: {:?}", run.elapsed);
    assert_eq!((push.announced(), push.announced_after()), (vec![3], vec![STEP * 3 + HELD_AT_MOST]));
}

// ---- a long catch-up is compared with the other peers --------------------------------------------------------------------------------

use std::{collections::HashSet, sync::atomic::AtomicBool};

use tari_core::{
    base_node::sync::agc_sync::{ExtensionCredit, Neighbours, EXTENSION_CREDIT, EXTENSION_CREDIT_AT_START, LOOK_ANSWER_LIMIT, LOOK_SHORT_LIMIT, UNHEARD_LIMIT, UNHEARD_WAIT},
    blocks::agc_block::AgcBlockHeader,
    chain_storage::chain_model_driver::HeaderTrail,
};

use crate::{
    agc_peer_sync::{decide, in_order, Connected, Decision, NodeNeighbours, Session},
};

/// The blocks every chain below shares.
const SHARED: u64 = 50;

/// A chain of chained headers. The work of a block is its nonce, so the fake engine below can read it off any header.
#[derive(Clone)]
struct Chain {
    /// By height.
    headers: Vec<proto::core::AgcBlockHeader>,
    hashes: Vec<FixedHash>,
}

fn id_of(header: &proto::core::AgcBlockHeader) -> FixedHash {
    AgcBlockHeader::try_from(header.clone()).unwrap().mining_hash()
}

impl Chain {
    fn genesis() -> Self {
        let header = proto::core::AgcBlockHeader { nonce: 1, ..a_header(0) };
        Self { hashes: vec![id_of(&header)], headers: vec![header] }
    }

    fn height(&self) -> u64 {
        self.headers.len() as u64 - 1
    }

    fn work(&self, height: u64) -> u128 {
        self.headers[..=height as usize].iter().map(|h| u128::from(h.nonce)).sum()
    }

    /// The first `keep` blocks of this chain and `blocks` more of `work` each. `tag` tells two branches apart.
    fn branch(&self, keep: u64, blocks: u64, work: u64, tag: u64) -> Self {
        let mut chain = Self { headers: self.headers[..=keep as usize].to_vec(), hashes: self.hashes[..=keep as usize].to_vec() };
        for height in keep + 1..=keep + blocks {
            let base = a_header(height);
            chain.push(proto::core::AgcBlockHeader { prev_hash: chain.hashes.last().unwrap().to_vec(), nonce: work, timestamp: base.timestamp + tag, ..base });
        }
        chain
    }

    fn push(&mut self, header: proto::core::AgcBlockHeader) {
        self.hashes.push(id_of(&header));
        self.headers.push(header);
    }
}

fn shared_chain() -> Chain {
    Chain::genesis().branch(0, SHARED, 10, 0)
}

/// The cheap branch: longer than this node can rewind, and lighter than [`honest_chain`].
fn cheap_chain() -> Chain {
    shared_chain().branch(SHARED, 1_500, 1, 1)
}

fn honest_chain() -> Chain {
    shared_chain().branch(SHARED, 300, 10, 2)
}

/// An engine over [`Chain`]: it checks that headers chain, follows the most work and goes back no further than the real one.
struct ChainDriver {
    chain: Mutex<Chain>,
    credit: Arc<ExtensionCredit>,
    past_the_cap: Box<dyn Fn() -> DriverError + Send + Sync>,
}

impl ChainDriver {
    /// A node that has just started on `chain`.
    fn started(chain: Chain) -> Arc<Self> {
        Arc::new(Self { chain: Mutex::new(chain), credit: Arc::default(), past_the_cap: past_the_cap() })
    }

    fn height(&self) -> u64 {
        self.chain.lock().unwrap().height()
    }

    fn is_on(&self, chain: &Chain) -> bool {
        self.chain.lock().unwrap().hashes == chain.hashes
    }

    fn taken(height: u64, hash: FixedHash) -> DrivenBlock {
        DrivenBlock { height, hash, note_root: [0; 32], leaves_appended: 0, coinbase_amount: 0, width_penalty: 0, writes: 0 }
    }

    fn decoded(bytes: &[u8]) -> proto::core::AgcBlockHeader {
        proto::core::AgcBlockHeader::from(&AgcBlock::decode_header(bytes).unwrap().0)
    }
}

impl ChainModelDriver for ChainDriver {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        let chain = self.chain.lock().unwrap();
        Ok(Some(DrivenTip { height: chain.height(), hash: *chain.hashes.last().unwrap() }))
    }
    fn tip_claim(&self) -> Result<Option<(DrivenTip, Option<u128>)>, DriverError> {
        let tip = self.tip()?.unwrap();
        Ok(Some((tip, self.work_at(tip.height)?)))
    }
    fn work_at(&self, height: u64) -> Result<Option<u128>, DriverError> {
        let chain = self.chain.lock().unwrap();
        Ok((height <= chain.height()).then(|| chain.work(height)))
    }
    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        Ok(self.chain.lock().unwrap().hashes.get(height as usize).copied())
    }
    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        let header = self.chain.lock().unwrap().headers.get(height as usize).cloned();
        Ok(header.map(|h| AgcBlock::try_from(a_block_under(h)).unwrap().to_bytes().unwrap()))
    }
    fn extension_credit(&self) -> Option<Arc<ExtensionCredit>> {
        Some(self.credit.clone())
    }
    fn extend_trail(&self, mut trail: HeaderTrail, headers: Vec<Vec<u8>>, _: Option<Vec<u8>>) -> Result<Option<(HeaderTrail, Option<DriverError>)>, DriverError> {
        assert_eq!(self.hash_at(trail.fork.height)?, Some(trail.fork.hash), "a trail begins on this node's chain");
        for bytes in headers {
            let header = Self::decoded(&bytes);
            if header.prev_hash != trail.tip.hash.to_vec() {
                return Ok(Some((trail, Some(DriverError::Model("a header that does not chain".into())))));
            }
            trail.tip = DrivenTip { height: trail.tip.height + 1, hash: id_of(&header) };
            trail.work += u128::from(header.nonce);
        }
        Ok(Some((trail, None)))
    }
    fn check_headers_bytes_from(&self, fork: u64, headers: Vec<Vec<u8>>, _: Option<Vec<u8>>) -> Result<(), DriverError> {
        let chain = self.chain.lock().unwrap();
        let mut parent = chain.hashes[fork as usize];
        for (i, bytes) in headers.iter().enumerate() {
            let header = Self::decoded(bytes);
            let own_block = i == 0 && chain.hashes.get(fork as usize + 1) == Some(&id_of(&header));
            if own_block || header.prev_hash != parent.to_vec() {
                return Err(DriverError::Model("a header that does not belong here".into()));
            }
            parent = id_of(&header);
        }
        if chain.height() - fork > tari_core::base_node::sync::agc_sync::MAX_AGC_SYNC_HEADERS {
            return Err((self.past_the_cap)());
        }
        Ok(())
    }
    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unreachable!()
    }
    fn apply_block_bytes(&self, bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        let header = Self::decoded(&bytes);
        let mut chain = self.chain.lock().unwrap();
        if header.prev_hash != chain.hashes.last().unwrap().to_vec() {
            return Err(DriverError::Model("a block that does not build on the tip".into()));
        }
        chain.push(header);
        Ok(Self::taken(chain.height(), *chain.hashes.last().unwrap()))
    }
    fn choose_fork_bytes(&self, fork: u64, branch: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        let chain = self.chain.lock().unwrap();
        let replaced_work = chain.work(chain.height()) - chain.work(fork);
        let replacing_work = branch.iter().map(|b| u128::from(Self::decoded(b).nonce)).sum();
        assert!(replacing_work > replaced_work, "no scenario here offers a lighter branch");
        Ok(DrivenForkChoice { fork_height: fork, branch_len: branch.len(), replaced_work, replacing_work })
    }
    fn reorg_or_restore_bytes(&self, fork: u64, branch: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        let mut chain = self.chain.lock().unwrap();
        let mut switched = chain.branch(fork, 0, 0, 0);
        branch.iter().for_each(|b| switched.push(Self::decoded(b)));
        *chain = switched;
        Ok(DrivenReorg::Switched(branch.iter().enumerate().map(|(i, _)| Self::taken(fork + 1 + i as u64, chain.hashes[fork as usize + 1 + i])).collect()))
    }
    fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
        unreachable!()
    }
    fn health(&self) -> Result<DriverHealth, DriverError> {
        unreachable!()
    }
}

/// A peer that serves `chain`, each answer after `delay`, and writes down what it was asked.
struct ChainPeer {
    id: NodeId,
    chain: Chain,
    delay: Duration,
    /// The work it says it has, if that is not the truth.
    claims: Option<u128>,
    /// It serves headers that do not chain.
    junk: bool,
    /// This node has a session with it.
    open: AtomicBool,
    asked: Mutex<Vec<String>>,
}

impl ChainPeer {
    fn new(id: u8, chain: &Chain) -> Arc<Self> {
        Self::slow(id, chain, Duration::ZERO)
    }

    fn slow(id: u8, chain: &Chain, delay: Duration) -> Arc<Self> {
        Arc::new(Self::plain(id, chain, delay))
    }

    fn liar(id: u8) -> Arc<Self> {
        let chain = Chain::genesis().branch(0, 3_000, 1, 3);
        Arc::new(Self { claims: Some(u128::MAX / 2), junk: true, ..Self::plain(id, &chain, Duration::ZERO) })
    }

    fn plain(id: u8, chain: &Chain, delay: Duration) -> Self {
        Self { id: node(id), chain: chain.clone(), delay, claims: None, junk: false, open: AtomicBool::new(true), asked: Mutex::default() }
    }

    fn served_blocks(&self) -> bool {
        self.asked().iter().any(|a| a.starts_with("blocks"))
    }

    async fn answer(&self, asked: String) {
        self.asked.lock().unwrap().push(asked);
        time::sleep(self.delay).await;
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }
}

#[async_trait::async_trait]
impl AgcSyncPeer for ChainPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(self.tip_claim().await?.map(|c| (c.height, c.hash)))
    }
    async fn tip_claim(&self) -> Result<Option<AgcTipClaim>, AgcSyncError> {
        self.answer("tip".into()).await;
        let height = self.chain.height();
        let work = self.claims.unwrap_or_else(|| self.chain.work(height));
        Ok(Some(AgcTipClaim { height, hash: self.chain.hashes[height as usize], work: Some(work), pruned_below: None, floor_advertised: true }))
    }
    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        assert!(!points.is_empty() && points.len() <= 64 && points.windows(2).all(|w| w[0].0 > w[1].0), "a request no node refuses");
        self.answer(format!("split {points:?}")).await;
        Ok(points.iter().find(|(h, hash)| self.chain.hashes.get(*h as usize) == Some(hash)).map(|(h, _)| *h))
    }
    async fn headers(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        self.answer(format!("headers {start} {count}")).await;
        let skipped = u64::from(self.junk);
        Ok((start + skipped..start + skipped + count).filter_map(|h| self.chain.headers.get(h as usize).cloned()).collect())
    }
    async fn blocks(&self, start: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        self.answer(format!("blocks {start} {count}")).await;
        Ok((start..start + count).filter_map(|h| self.chain.headers.get(h as usize).cloned().map(a_block_under)).collect())
    }
    fn origin(&self) -> Option<Vec<u8>> {
        Some(self.id.as_bytes().to_vec())
    }
}

/// The node keeps the fake peers as it keeps its sessions, so the looks below go through its own choice of whom to ask.
impl Session for Arc<ChainPeer> {
    fn is_open(&self) -> bool {
        self.open.load(Ordering::SeqCst)
    }
    fn as_peer(&self, _: &NodeId) -> Arc<dyn AgcSyncPeer> {
        self.clone()
    }
}

fn neighbours_of(peers: &[Arc<ChainPeer>], gate: &Arc<SyncGate>, bans: &Arc<BanPolicy>) -> Arc<NodeNeighbours<Arc<ChainPeer>>> {
    let sessions = peers.iter().map(|p| (p.id.clone(), p.clone())).collect();
    let neighbours = NodeNeighbours::new(Arc::new(Mutex::new(sessions)), gate.clone(), Some(bans.clone()));
    neighbours.now_connected(peers.iter().map(|p| Connected { peer: p.id.clone(), chosen: true, range: None }).collect());
    Arc::new(neighbours)
}

/// A node with its gate, its synchronizer and its peers, from one start to the next.
struct Node {
    driver: Arc<ChainDriver>,
    synchronizer: AgcSynchronizer,
    gate: Arc<SyncGate>,
    bans: Arc<BanPolicy>,
    peers: Vec<Arc<ChainPeer>>,
}

impl Node {
    fn start(driver: Arc<ChainDriver>, peers: &[Arc<ChainPeer>], compares: bool) -> Self {
        let gate = SyncGate::new(Arc::new(tari_core::agc_service::ProvenLedger::new()));
        let bans = Arc::new(BanPolicy::new());
        let mut synchronizer = AgcSynchronizer::new(driver.clone());
        if compares {
            synchronizer = synchronizer.with_neighbours(neighbours_of(peers, &gate, &bans));
        }
        Self { driver, synchronizer, gate, bans, peers: peers.to_vec() }
    }

    /// The poll's part for one peer: ask its tip, decide, sync under the gate.
    async fn poll(&self, peer: &Arc<ChainPeer>) {
        if self.bans.is_banned(peer.id.as_bytes()) {
            return;
        }
        let (ours, theirs) = (self.driver.tip_claim().unwrap(), peer.tip_claim().await.unwrap());
        let now = time::Instant::now();
        if let Decision::Sync(ticket) = decide(&HashSet::new(), &peer.id, true, &theirs, &ours, &self.gate, now) {
            sync_and_report(&peer.id, peer.as_ref(), theirs, &self.synchronizer, &ours, now, Some(&self.bans), ticket.lease()).await;
        }
    }

    /// `rounds` of the poll; the first peer always gets the first turn.
    async fn run(&self, rounds: usize) {
        for _ in 0..rounds {
            for peer in &self.peers {
                self.poll(peer).await;
            }
            time::sleep(Duration::from_secs(5)).await;
        }
    }
}

/// The attack, and the same without the change: there the node ends on the cheap branch, too far along it to come back.
#[tokio::test(start_paused = true)]
async fn a_node_behind_leaves_a_cheap_long_branch_for_the_chain_with_more_work() {
    let (cheap, honest) = (cheap_chain(), honest_chain());
    assert!(honest.work(honest.height()) > cheap.work(cheap.height()));
    for compares in [false, true] {
        let driver = ChainDriver::started(shared_chain());
        let peers = [ChainPeer::new(1, &cheap), ChainPeer::new(2, &honest)];
        let node = Node::start(driver.clone(), &peers, compares);
        node.run(4).await;
        assert_eq!(driver.is_on(&honest), compares, "compares: {compares}, height {}", driver.height());
        assert_eq!(driver.is_on(&cheap), !compares, "compares: {compares}, height {}", driver.height());
        assert!(!node.bans.is_banned(peers[0].id.as_bytes()), "a peer may believe its chain");
    }
}

#[tokio::test(start_paused = true)]
async fn a_slow_honest_peer_is_still_heard() {
    let (cheap, honest) = (cheap_chain(), honest_chain());
    let driver = ChainDriver::started(shared_chain());
    let peers = [ChainPeer::new(1, &cheap), ChainPeer::slow(2, &honest, Duration::from_millis(1_500))];
    let node = Node::start(driver.clone(), &peers, true);
    node.poll(&peers[0]).await;
    assert_eq!(driver.height(), SHARED + EXTENSION_CREDIT_AT_START, "the first look stopped it");
    node.run(4).await;
    assert!(driver.is_on(&honest), "height {}", driver.height());
}

/// A chain that began small and grew: its first 1,600 blocks are light, and it goes on with heavy ones.
fn grown_chain() -> Chain {
    shared_chain().branch(SHARED, 1_600, 1, 2).branch(SHARED + 1_600, 400, 10, 2)
}

/// A branch from an old block. It outweighs as many blocks of the grown chain as one branch may hold, and it is far lighter than all of it.
fn old_branch() -> Chain {
    shared_chain().branch(SHARED, 500, 4, 1)
}

/// Two chains are compared to their ends. By their first 1,440 blocks the old branch wins.
#[tokio::test(start_paused = true)]
async fn an_old_cheap_branch_does_not_pull_a_node_off_the_chain_with_more_work() {
    let (old, grown) = (old_branch(), grown_chain());
    assert!(old.work(old.height()) > grown.work(SHARED + 1_440) && old.work(old.height()) < grown.work(grown.height()));
    for boast in [None, Some(u128::MAX / 2)] {
        let driver = ChainDriver::started(shared_chain());
        let rival = Arc::new(ChainPeer { claims: boast, ..ChainPeer::plain(1, &old, Duration::ZERO) });
        let honest = ChainPeer::new(2, &grown);
        let node = Node::start(driver.clone(), &[honest.clone(), rival.clone()], true);
        node.poll(&honest).await;
        assert!(driver.is_on(&grown), "height {}", driver.height());
        assert!(!node.gate.is_boxed(&honest.id, time::Instant::now()), "the honest peer keeps its turns");
        assert!(rival.asked().iter().any(|a| a.starts_with("headers")) && !rival.served_blocks(), "it was heard, and not followed");
    }
}

/// The other way round: the old branch has the turn, and the honest chain must prove itself far past the point where one branch ends.
#[tokio::test(start_paused = true)]
async fn a_node_on_an_old_cheap_branch_leaves_it_whatever_its_peer_claims() {
    for boast in [None, Some(u128::MAX / 2)] {
        let driver = ChainDriver::started(shared_chain());
        let hostile = Arc::new(ChainPeer { claims: boast, ..ChainPeer::plain(1, &old_branch(), Duration::ZERO) });
        let honest = ChainPeer::new(2, &grown_chain());
        let node = Node::start(driver.clone(), &[hostile.clone(), honest], true);
        node.poll(&hostile).await;
        assert_eq!(driver.height(), SHARED + EXTENSION_CREDIT_AT_START);
        assert_eq!(node.bans.is_banned(hostile.id.as_bytes()), boast.is_some(), "only the false claim is a fault");
        node.run(3).await;
        assert!(driver.is_on(&grown_chain()), "height {}", driver.height());
    }
}

/// Being asked is no turn: the one honest peer is asked although it was set aside.
#[tokio::test(start_paused = true)]
async fn a_peer_that_is_set_aside_is_still_asked() {
    let (hostile, honest) = (ChainPeer::new(1, &cheap_chain()), ChainPeer::new(2, &honest_chain()));
    let driver = ChainDriver::started(shared_chain());
    let node = Node::start(driver.clone(), &[hostile.clone(), honest.clone()], true);
    let now = time::Instant::now();
    node.gate.shared().boxed.set_aside(honest.id.as_bytes(), now + Duration::from_secs(240), now);
    node.poll(&hostile).await;
    assert_eq!(driver.height(), SHARED + EXTENSION_CREDIT_AT_START);
    node.run(4).await;
    assert!(driver.is_on(&honest_chain()), "height {}", driver.height());
}

/// Nobody but the hostile peer has a session at first. The node stops while it can still go back, and an honest peer comes in time.
#[tokio::test(start_paused = true)]
async fn a_node_nobody_answers_waits_before_the_point_of_no_return() {
    let (hostile, honest) = (ChainPeer::new(1, &cheap_chain()), ChainPeer::new(2, &shared_chain().branch(SHARED, 1_600, 10, 2)));
    honest.open.store(false, Ordering::SeqCst);
    let driver = ChainDriver::started(shared_chain());
    let node = Node::start(driver.clone(), &[hostile.clone(), honest.clone()], true);
    tokio::join!(node.poll(&hostile), async {
        time::sleep(UNHEARD_WAIT / 2).await;
        assert!(driver.height() > SHARED + UNHEARD_LIMIT - EXTENSION_CREDIT && driver.height() <= SHARED + UNHEARD_LIMIT, "height {}", driver.height());
        honest.open.store(true, Ordering::SeqCst);
    });
    assert!(driver.height() <= SHARED + UNHEARD_LIMIT, "height {}", driver.height());
    node.run(4).await;
    assert!(driver.is_on(&honest.chain), "height {}", driver.height());
}

/// The node's own choice of whom to ask: an open session, no ban, no box for conduct, and not the peer it syncs from.
#[tokio::test(start_paused = true)]
async fn a_look_asks_every_open_peer_that_is_neither_banned_nor_boxed_for_its_conduct() {
    let peers: Vec<_> = (1..=6).map(|id| ChainPeer::new(id, &Chain::genesis())).collect();
    let (gate, bans) = (SyncGate::new(Arc::new(tari_core::agc_service::ProvenLedger::new())), Arc::new(BanPolicy::new()));
    let neighbours = neighbours_of(&peers, &gate, &bans);
    let (now, later) = (time::Instant::now(), time::Instant::now() + Duration::from_secs(240));
    peers[1].open.store(false, Ordering::SeqCst);
    neighbours.misled(node(3).as_bytes(), &AgcSyncError::BadProofOfWork("none".into()));
    gate.shared().boxed.insert(node(4).as_bytes(), later, now);
    gate.shared().boxed.set_aside(node(5).as_bytes(), later, now);
    let asked: Vec<_> = neighbours.others(Some(node(1).as_bytes())).iter().filter_map(|p| p.origin()).collect();
    assert_eq!(asked, [5, 6].map(|id| node(id).as_bytes().to_vec()).to_vec());
}

/// The same branch offered as a switch, which takes it in one step. The honest peer is on this node's own chain.
#[tokio::test(start_paused = true)]
async fn a_switch_to_a_cheap_long_branch_is_compared_first() {
    let (cheap, honest) = (cheap_chain(), honest_chain());
    let driver = ChainDriver::started(shared_chain().branch(SHARED, 20, 10, 2));
    let peers = [ChainPeer::new(1, &cheap), ChainPeer::new(2, &honest)];
    let node = Node::start(driver.clone(), &peers, true);
    node.poll(&peers[0]).await;
    assert_eq!(driver.height(), SHARED + 20, "nothing was taken from the cheap branch");
    node.run(3).await;
    assert!(driver.is_on(&honest), "height {}", driver.height());
}

#[tokio::test(start_paused = true)]
async fn one_single_peer_is_followed_to_its_tip_after_one_wait() {
    let chain = cheap_chain();
    let driver = ChainDriver::started(Chain::genesis());
    let node = Node::start(driver.clone(), &[ChainPeer::new(1, &chain)], true);
    let started = time::Instant::now();
    node.poll(&node.peers[0]).await;
    assert!(driver.is_on(&chain), "height {}", driver.height());
    // Nobody else answers, so it waits once for somebody to, and then goes on alone to the end.
    assert!(started.elapsed() >= UNHEARD_WAIT && started.elapsed() < UNHEARD_WAIT + Duration::from_secs(5), "{:?}", started.elapsed());
}

/// One peer claims the most work there is and serves headers that prove nothing; another never answers.
#[tokio::test(start_paused = true)]
async fn peers_that_prove_nothing_delay_a_sync_by_a_bounded_time() {
    let chain = shared_chain().branch(SHARED, 800, 10, 2);
    let driver = ChainDriver::started(shared_chain());
    let peers = [ChainPeer::new(1, &chain), ChainPeer::liar(2), ChainPeer::slow(3, &chain, Duration::from_secs(1_000_000))];
    let node = Node::start(driver.clone(), &peers, true);
    let started = time::Instant::now();
    node.poll(&peers[0]).await;
    assert!(driver.is_on(&chain), "height {}", driver.height());
    // Six looks. The silent peer gets its full time in the first two and in the sixth.
    assert_eq!(1 + (800 - EXTENSION_CREDIT_AT_START) / EXTENSION_CREDIT, 6);
    let bound = LOOK_ANSWER_LIMIT * 3 + LOOK_SHORT_LIMIT * 3 + Duration::from_secs(2);
    assert!(started.elapsed() <= bound, "{:?}", started.elapsed());
    assert!(node.gate.is_boxed(&peers[1].id, time::Instant::now()) && !node.gate.is_boxed(&peers[2].id, time::Instant::now()));
}

#[tokio::test(start_paused = true)]
async fn a_node_a_few_blocks_behind_makes_the_requests_it_always_made() {
    let chain = shared_chain().branch(SHARED, 5, 10, 2);
    let mut asked = Vec::new();
    for compares in [false, true] {
        let driver = ChainDriver::started(shared_chain());
        let peers = [ChainPeer::new(1, &chain), ChainPeer::new(2, &honest_chain())];
        let node = Node::start(driver.clone(), &peers, compares);
        node.poll(&peers[0]).await;
        assert!(driver.is_on(&chain));
        assert!(peers[1].asked().is_empty(), "nobody else is asked");
        asked.push(peers[0].asked());
    }
    assert_eq!(asked[0], asked[1]);
}

/// The credit is not kept on disk. A node stopped again and again at its first stop goes on a little further each time, and still looks.
#[tokio::test(start_paused = true)]
async fn a_restart_at_a_stop_does_not_lead_past_the_way_back() {
    let (cheap, honest) = (cheap_chain(), honest_chain());
    let mut chain = shared_chain();
    for restart in 1..=3 {
        let driver = ChainDriver::started(chain);
        let peers = [ChainPeer::new(1, &cheap), ChainPeer::new(2, &honest)];
        let node = Node::start(driver.clone(), &peers, true);
        node.poll(&peers[0]).await;
        assert_eq!(driver.height(), SHARED + restart * EXTENSION_CREDIT_AT_START);
        chain = driver.chain.lock().unwrap().clone();
    }
    let driver = ChainDriver::started(chain);
    Node::start(driver.clone(), &[ChainPeer::new(1, &cheap), ChainPeer::new(2, &honest)], true).run(4).await;
    assert!(driver.is_on(&honest), "height {}", driver.height());
}

#[test]
fn the_chosen_peers_are_asked_first_and_then_one_stranger_of_each_range() {
    let stranger = |b, address: &str| Connected {
        peer: node(b),
        chosen: false,
        range: tari_comms::connection_manager::pool_address_group(&address.parse().unwrap(), &[]),
    };
    let asked = in_order(vec![
        stranger(1, "/ip4/203.0.113.1/tcp/1"),
        stranger(2, "/ip4/203.0.114.1/tcp/1"),
        Connected { peer: node(3), chosen: true, range: None },
        stranger(4, "/ip4/198.51.100.1/tcp/1"),
        stranger(5, "/ip4/127.0.0.1/tcp/1"),
        stranger(6, "/ip4/127.0.0.1/tcp/2"),
    ]);
    assert_eq!(asked, [3, 1, 4, 5, 6].map(node).to_vec());
}

#[tokio::test(start_paused = true)]
async fn a_peer_that_proved_more_is_released_from_its_box_and_one_that_misled_is_set_aside() {
    let gate = SyncGate::new(Arc::new(tari_core::agc_service::ProvenLedger::new()));
    let bans = Arc::new(BanPolicy::new());
    let neighbours = neighbours_of(&[], &gate, &bans);
    let now = time::Instant::now();
    neighbours.misled(node(1).as_bytes(), &AgcSyncError::PeerFault("another header".into()));
    assert!(gate.is_boxed(&node(1), now) && !bans.is_banned(node(1).as_bytes()));
    neighbours.proved_heavier(node(1).as_bytes());
    assert!(!gate.is_boxed(&node(1), now));
    neighbours.misled(node(2).as_bytes(), &AgcSyncError::BadProofOfWork("none".into()));
    assert!(bans.is_banned(node(2).as_bytes()), "a header without its work is the ban it is in a sync");
}
