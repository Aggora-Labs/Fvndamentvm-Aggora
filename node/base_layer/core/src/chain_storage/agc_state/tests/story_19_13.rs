// Copyright 2026. The AggoraCoin Project
//
// Story 19.13 (D-834; AGC-07, AGC-08, AGC-28; package C-5): **fork choice on branches whose difficulty really differs**, and the LWMA at
// AGC's 60 s target. Until this story fork choice met real proofs of work only where every target was equal, so work was length.
//
// THE PATH. A branch is taken or refused by the route a live node takes: two real `ChainModelHost`s over LMDB, the real
// `AgcSyncRpcService` as the peer and the real `AgcSynchronizer`: the header gate (each header's real RandomX against the target the
// BRANCH's own LWMA window owes it), the bodies, `choose_fork_bytes`, then `reorg_or_restore_bytes`. Nothing skips the proof of work or
// the target check; `skip_fork_choice` is not set. The in-process peer (`ServicePeer`) states NO work claim (the trait's default), so the
// synchronizer's checks of a claim against what is delivered are not exercised here.
//
// THE FIXTURE. min difficulty `F` = 5, max 2^40, target 60 s. Every branch forks at height 6 (`FORK`): the genesis and a common prefix of
// six blocks stamped 60, 1, 1, 1, 10 and 30 s after their parents (targets 5, 5, 6, 7, 8, 9). The targets are the LWMA's own under Story
// 19.3's rise cap, steered by the stamps alone. A block's work is its target.
//
//   branch  stamps after the parent (s)  targets       blocks  work above the fork  tip target
//   CHEAP3  360, 360, 360                10, 5, 5      3       20                   5
//   DEAR2   1, 60                        10, 11        2       21                   11
//   EQUAL3  200, 110, 1                  10, 6, 5      3       21                   5
//   OTHER3  240, 1, 1                    10, 5, 6      3       21                   6
//   LONG3   1, 150, 1                    10, 11, 10    3       31                   10
//
// ⭐ STORY 19.3 (D-857 (a)) REBASED THIS FIXTURE. Until then every branch forked at height 1 from a floor of 20 and DEAR2's second block owed
// 58. The 1.010 rise cap lets a target under 100 rise by ONE a block, so from a common tip at the floor no shorter branch can outweigh a
// longer one (each block is at least the floor, and a rise is at most one). The common prefix climbs off the floor first, so a slow branch
// can fall below the fork's tip while a fast one rises: every relation the five tests stand on (heavier and shorter, heavier and longer with
// a cheaper tip and mean, equal work at greater and equal height, a branch block under its own target) holds again, on the capped rule.
//
// NOT COVERED HERE. Every fork case's window holds at most 10 rows and keeps the genesis: no fork-choice case has a full or sliding
// window, or a later fork. `target_for` on such a branch is compared with the legacy walk in `story_2_6f.rs`
// (`agc_state_target_for_equals_the_legacy_difficulty_walk_on_a_fork_branch`). In the T2 comparisons over more than a few rows, the
// `synthetic` stamps all advance and stay under the 360 s cap: a stamp that does not advance and a capped solve are met only in short
// hand-made windows (T2 and the vectors), never at the edge of a full window.
//
// "FIRST SEEN", as the code has it: `fork_choice::decide` (`agc_state/fork_choice.rs`) builds a `ForkChoice` only when the comparer says
// `Ordering::Greater`. The comparer is `strongest_chain().by_accumulated_difficulty().then().by_height().then().by_monero_randomx_difficulty()`
// (`consensus/base_node_consensus_manager.rs`, `build`), and `fork_choice::presented` gives the third key the same number as the first.
// So equal work at equal height is `Equal`, which is refused: the chain the node already applied, the one it saw first, stays. No hash,
// stamp or per-block difficulty breaks the tie.
//
// SCOPE. This is the engine and the synchronizer. The node's poll (`agc_node/src/agc_peer_sync.rs`, `judge`) starts a sync only toward a
// claim of MORE work, so it does not itself go looking for an equal-work, higher chain (DW-1388).
//   cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 story_19_13_
use std::{path::Path, sync::Arc};

use super::{story_2_6j::ServicePeer, *};
use crate::{
    base_node::sync::agc_sync::{AgcSyncError, AgcSyncOutcome, AgcSynchronizer},
    blocks::agc_block::AgcHeaderView,
    chain_storage::{
        agc_selector::ChainModelHost,
        chain_model_driver::{ChainModelDriver, DriverError},
    },
};

/// The floor difficulty of the fixture (Story 19.3: 5, so a prefix of six blocks climbs to 9 under the rise cap; it was 20).
const F: u64 = 5;
/// AGC's block target (D-805).
const TARGET_TIME: u64 = 60;
// The vectors and the table below are worked at 60 s: if the production target moves, this stops compiling.
const _: () = assert!(TARGET_TIME == tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME);
const MAX_DIFFICULTY: u64 = 1 << 40;
/// The height every branch forks from: the tip of the common prefix.
const FORK: u64 = 6;
/// The common prefix above the genesis: each block's stamp after its parent's, and the target it owes (the LWMA's own under the rise cap).
const PREFIX_SPACINGS: [u64; 6] = [TARGET_TIME, 1, 1, 1, 10, 30];
const PREFIX_TARGETS: [u64; 6] = [F, 5, 6, 7, 8, 9];
const _: () = assert!(PREFIX_SPACINGS.len() as u64 == FORK);
/// The most nonces a grind tries. A block at difficulty `d` takes about `d` hashes; the dearest here is 11 (P(failure) below 1e-100).
const GRIND_LIMIT: u32 = 4_000;

/// One branch above the fork: its stamps (seconds after the parent's) and the target each block owes, written out as numbers.
struct Branch {
    name: &'static str,
    spacings: &'static [u64],
    targets: &'static [u64],
    coinbase_key: u64,
}

impl Branch {
    fn work(&self) -> u128 {
        self.targets.iter().map(|t| u128::from(*t)).sum()
    }

    fn len(&self) -> u64 {
        self.targets.len() as u64
    }
}

const CHEAP3: Branch = Branch { name: "CHEAP3", spacings: &[360, 360, 360], targets: &[10, 5, 5], coinbase_key: 191_300 };
const DEAR2: Branch = Branch { name: "DEAR2", spacings: &[1, 60], targets: &[10, 11], coinbase_key: 191_310 };
const EQUAL3: Branch = Branch { name: "EQUAL3", spacings: &[200, 110, 1], targets: &[10, 6, 5], coinbase_key: 191_320 };
const OTHER3: Branch = Branch { name: "OTHER3", spacings: &[240, 1, 1], targets: &[10, 5, 6], coinbase_key: 191_330 };
const LONG3: Branch = Branch { name: "LONG3", spacings: &[1, 150, 1], targets: &[10, 11, 10], coinbase_key: 191_340 };

fn lwma_rules(min: u64, max: u64) -> BaseNodeConsensusManager {
    rules_with(|b| {
        b.clear_proof_of_work().add_proof_of_work(ALGO, PowAlgorithmConstants {
            min_difficulty: Difficulty::from_u64(min).unwrap(),
            max_difficulty: Difficulty::from_u64(max).unwrap(),
            target_time: TARGET_TIME,
        })
    })
}

fn fork_rules() -> BaseNodeConsensusManager {
    lwma_rules(F, MAX_DIFFICULTY)
}

fn genesis_stamp() -> u64 {
    get_agc_genesis_block(NET).header.timestamp.as_u64()
}

fn engine() -> AgcChainState<ModelCheck> {
    let mut s = AgcChainState::open_with(NET, fork_rules(), Box::new(MemAtomicStore::new()), ModelCheck::default(), randomx())
        .expect("open");
    s.apply_genesis().expect("genesis");
    s
}

/// `block` with Monero's own nonce set to `nonce`: the header and the body are unchanged.
fn with_nonce(rules: &BaseNodeConsensusManager, mut block: AgcBlock, nonce: u32) -> AgcBlock {
    let hash = block.header.merge_mining_hash_for_network(NET);
    block.header.pow = monero_pow_for(rules, block.header.height, hash, &seed_for_height(1), Some(nonce));
    block
}

/// The first nonce whose real RandomX difficulty, by the function the live path calls, is in `at_least..below`.
fn grind(s: &AgcChainState<ModelCheck>, template: &AgcBlock, at_least: u64, below: u64) -> AgcBlock {
    let rules = fork_rules();
    (0..GRIND_LIMIT)
        .map(|nonce| with_nonce(&rules, template.clone(), nonce))
        .find(|block| {
            let view = AgcHeaderView::new(&block.header, NET);
            let achieved = monero_randomx_difficulty(&view, &randomx(), &s.aux_chain_id(), &rules)
                .expect("a well formed proof of work")
                .as_u64();
            achieved >= at_least && achieved < below
        })
        .unwrap_or_else(|| panic!("no nonce within {GRIND_LIMIT} achieves {at_least}..{below}"))
}

/// An unmined valid empty block on `s`'s tip stamped `stamp`, after asserting that the LWMA asks `want_target` of it.
fn template_at(s: &mut AgcChainState<ModelCheck>, stamp: u64, key: u64, want_target: u64) -> AgcBlock {
    let tip = s.tip().unwrap().unwrap();
    let target = s.target_for(tip.height, tip.height, &[]).unwrap();
    assert_eq!(target.base, target.adjusted, "AGC has no backoff");
    assert_eq!(target.adjusted.as_u64(), want_target, "the LWMA's target for height {}", tip.height + 1);
    let mut b = build(s, Build::new(Vec::new(), key));
    b.header.timestamp = EpochTime::from(stamp);
    b
}

/// The common prefix (heights 1 to `FORK`) every branch forks from, each block ground to its own target.
fn common_blocks() -> Vec<AgcBlock> {
    let mut s = engine();
    let mut stamp = genesis_stamp();
    (0..PREFIX_SPACINGS.len())
        .map(|i| {
            stamp += PREFIX_SPACINGS[i];
            let template = template_at(&mut s, stamp, 191_290 + i as u64, PREFIX_TARGETS[i]);
            let block = grind(&s, &template, PREFIX_TARGETS[i], u64::MAX);
            s.apply_block(&block).expect("a common block");
            block
        })
        .collect()
}

/// `branch`'s blocks on top of `common`, each ground to its own target and applied to a builder engine.
fn mined(common: &[AgcBlock], branch: &Branch) -> Vec<AgcBlock> {
    let mut s = engine();
    for b in common {
        s.apply_block(b).expect("a common block");
    }
    let mut stamp = common.last().expect("a prefix").header.timestamp.as_u64();
    (0..branch.targets.len())
        .map(|i| {
            stamp += branch.spacings[i];
            let target = branch.targets[i];
            let template = template_at(&mut s, stamp, branch.coinbase_key + i as u64, target);
            let block = grind(&s, &template, target, u64::MAX);
            s.apply_block(&block).unwrap_or_else(|e| panic!("{} block {i}: {e:?}", branch.name));
            assert_eq!(s.record(block.header.height).unwrap().unwrap().target_difficulty, target, "the recorded work");
            block
        })
        .collect()
}

/// A real node over LMDB in `dir`: the genesis, `common`, then `blocks`, applied in that order (so they are what it saw first).
fn node_holding(dir: &Path, common: &[AgcBlock], blocks: &[AgcBlock]) -> Arc<ChainModelHost> {
    let host = ChainModelHost::start(NET, fork_rules(), dir, LMDBConfig::default(), randomx()).expect("start");
    host.apply_genesis().expect("genesis");
    for b in common.iter().chain(blocks) {
        host.apply_block_bytes(b.to_bytes().expect("bytes")).expect("the node applies its own chain");
    }
    Arc::new(host)
}

fn encoded(blocks: &[AgcBlock]) -> Vec<Vec<u8>> {
    blocks.iter().map(|b| b.to_bytes().expect("bytes")).collect()
}

/// The tip's hash, and the work the node's chain has accumulated above the fork.
fn tip_and_work_above_fork(node: &ChainModelHost) -> (u64, FixedHash, u128) {
    let (tip, total) = node.tip_claim().expect("claim").expect("a tip");
    let at_fork = node.work_at(FORK).expect("work").expect("the fork point");
    (tip.height, tip.hash, total.expect("a node keeps its work") - at_fork)
}

/// The node's own fork choice, asked about `branch`, must refuse it as not heavier with exactly these two sums.
fn assert_not_heavier(node: &ChainModelHost, branch: &[AgcBlock], replaced_want: u128, replacing_want: u128, what: &str) {
    let e = node.choose_fork_bytes(FORK, encoded(branch)).expect_err(what);
    match e.model_error().and_then(|m| m.downcast_ref::<AgcStateError>()) {
        Some(AgcStateError::NotHeavier { replaced, replacing }) => {
            assert_eq!((*replaced, *replacing), (replaced_want, replacing_want), "{what}: the two sums of work");
        },
        _ => panic!("{what}: the wrong reason: {e:?}"),
    }
}

/// **One case through the live route.** A node that holds `held` (seen first) syncs from a peer that holds `offered`. `replaces` says what
/// must happen. The tip and the work are read from the node, and its fork choice is then asked about the branch it does not follow.
async fn offer(common: &[AgcBlock], held: (&Branch, &[AgcBlock]), offered: (&Branch, &[AgcBlock]), replaces: bool) {
    let what = format!("a node on {} offered {}", held.0.name, offered.0.name);
    let (ours_dir, theirs_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let ours = node_holding(ours_dir.path(), common, held.1);
    let theirs = node_holding(theirs_dir.path(), common, offered.1);
    for (node, (branch, blocks)) in [(&ours, held), (&theirs, offered)] {
        let tip_hash = blocks.last().unwrap().header.hash_for_network(NET);
        assert_eq!(tip_and_work_above_fork(node), (FORK + branch.len(), tip_hash, branch.work()), "{what}: {}", branch.name);
    }

    let driver: Arc<dyn ChainModelDriver> = ours.clone();
    let sync = AgcSynchronizer::new(driver);
    let outcome: AgcSyncOutcome = sync.sync_with(&ServicePeer::new(&theirs)).await.unwrap_or_else(|e| panic!("{what}: {e:?}"));
    assert!(!outcome.branch_truncated && !outcome.cannot_follow, "{what}: the whole branch was judged: {outcome:?}");

    let (follows, other) = if replaces { (offered, held) } else { (held, offered) };
    assert_eq!(outcome.peer_not_heavier, !replaces, "{what}: {outcome:?}");
    assert_eq!(outcome.reorg_fork_height, replaces.then_some(FORK), "{what}: {outcome:?}");
    assert_eq!(outcome.blocks_applied, if replaces { offered.0.len() } else { 0 }, "{what}: {outcome:?}");
    let tip_hash = follows.1.last().unwrap().header.hash_for_network(NET);
    assert_eq!(tip_and_work_above_fork(&ours), (FORK + follows.0.len(), tip_hash, follows.0.work()), "{what}: the chain followed");

    // A refused branch offered again to the SAME node is refused again.
    if !replaces {
        let again = sync.sync_with(&ServicePeer::new(&theirs)).await.unwrap_or_else(|e| panic!("{what}, again: {e:?}"));
        assert!(again.peer_not_heavier && again.reorg_fork_height.is_none() && again.blocks_applied == 0, "{what}, again: {again:?}");
        assert_eq!(tip_and_work_above_fork(&ours).1, tip_hash, "{what}: the second offer changed nothing");
    }

    // The branch it does not follow: after a switch this is the old chain, which must not take the node back.
    assert_not_heavier(&ours, other.1, follows.0.work(), other.0.work(), &what);
    assert_eq!(tip_and_work_above_fork(&ours).1, tip_hash, "{what}: asking changed nothing");
}

// ---- T1: the fork choice -----------------------------------------------------------------------------------------------------

/// **Heavier and shorter wins.** DEAR2 (2 blocks, targets 10 + 11, work 21) against CHEAP3 (3 blocks, 10 + 5 + 5, work 20), both ways.
/// A work-blind choice (the longest wins) would keep CHEAP3 in the first direction and take it in the second.
#[tokio::test]
async fn story_19_13_a_heavier_shorter_branch_replaces_a_longer_one_and_the_longer_lighter_one_is_refused() {
    assert_eq!((DEAR2.len(), DEAR2.work(), CHEAP3.len(), CHEAP3.work()), (2, 21, 3, 20));
    let common = common_blocks();
    let (dear, cheap) = (mined(&common, &DEAR2), mined(&common, &CHEAP3));
    offer(&common, (&CHEAP3, &cheap), (&DEAR2, &dear), true).await;
    offer(&common, (&DEAR2, &dear), (&CHEAP3, &cheap), false).await;
}

/// **Heavier and longer wins.** LONG3 (3 blocks, 10 + 11 + 10, work 31) against DEAR2 (2 blocks, work 21), both ways. Here "the longest
/// wins" agrees, so the wrong rules this one catches are others: DEAR2 has the dearer tip (11 against 10) and the dearer mean block (10.5
/// against 10.33), so a choice that ranks branches by either, in place of the sum, answers the opposite in both directions.
#[tokio::test]
async fn story_19_13_a_heavier_longer_branch_replaces_a_shorter_one_with_dearer_blocks_and_not_the_reverse() {
    assert_eq!((LONG3.len(), LONG3.work(), DEAR2.len(), DEAR2.work()), (3, 31, 2, 21));
    assert!(DEAR2.targets.last() > LONG3.targets.last() && DEAR2.work() * 3 > LONG3.work() * 2);
    let common = common_blocks();
    let (dear, long) = (mined(&common, &DEAR2), mined(&common, &LONG3));
    offer(&common, (&DEAR2, &dear), (&LONG3, &long), true).await;
    offer(&common, (&LONG3, &long), (&DEAR2, &dear), false).await;
}

/// **Equal work, greater height replaces; the lower height does not.** EQUAL3 (3 blocks, 10 + 6 + 5) and DEAR2 (2 blocks, 10 + 11), work
/// 21 each. A length-blind choice (work alone, so a tie keeps the first seen) would keep DEAR2 in the first direction. The second
/// direction catches "the other branch wins a tie" and "the dearer tip wins a tie" (11 against 5).
#[tokio::test]
async fn story_19_13_equal_work_with_greater_height_replaces_and_with_lower_height_is_refused() {
    assert_eq!((EQUAL3.len(), EQUAL3.work(), DEAR2.len(), DEAR2.work()), (3, 21, 2, 21));
    let common = common_blocks();
    let (equal, dear) = (mined(&common, &EQUAL3), mined(&common, &DEAR2));
    offer(&common, (&DEAR2, &dear), (&EQUAL3, &equal), true).await;
    offer(&common, (&EQUAL3, &equal), (&DEAR2, &dear), false).await;
}

/// **Equal work, equal height: the first seen stays** (the head of this file says what that is in the code). EQUAL3 (10 + 6 + 5) and
/// OTHER3 (10 + 5 + 6): 3 blocks and work 21 each, with different blocks, targets and stamps. Each node keeps what it applied first,
/// both ways, so no tie-break on content can pass both: a lower or higher hash, a dearer tip or an earlier tip stamp would each switch in
/// one direction, and "the latest seen wins" would switch in both. A node offered the same branch a second time refuses it again.
#[tokio::test]
async fn story_19_13_equal_work_and_equal_height_keeps_the_first_seen_from_either_side() {
    assert_eq!((EQUAL3.len(), EQUAL3.work()), (OTHER3.len(), OTHER3.work()));
    let common = common_blocks();
    let (equal, other) = (mined(&common, &EQUAL3), mined(&common, &OTHER3));
    offer(&common, (&EQUAL3, &equal), (&OTHER3, &other), false).await;
    offer(&common, (&OTHER3, &other), (&EQUAL3, &equal), false).await;
}

/// **The control: on this route a dear block cannot be claimed with a cheap proof of work.** DEAR2's second block owes 11. Re-mined to
/// reach the floor (5) and not 11, the branch would still "carry" work 21 if the target check were skipped or read the floor. The sync
/// ends on the bad proof of work, and the node, which holds the lighter CHEAP3, does not move.
#[tokio::test]
async fn story_19_13_a_branch_block_that_misses_its_own_target_gives_the_branch_nothing() {
    let common = common_blocks();
    let (dear, cheap) = (mined(&common, &DEAR2), mined(&common, &CHEAP3));
    let mut builder = engine();
    for b in &common {
        builder.apply_block(b).expect("a common block");
    }
    builder.apply_block(&dear[0]).expect("DEAR2's first block");
    let underworked = grind(&builder, &dear[1], F, DEAR2.targets[1]);

    // The peer cannot apply such a block either, so its bytes are served by hand over its honest first block.
    let (ours_dir, theirs_dir) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let ours = node_holding(ours_dir.path(), &common, &cheap);
    let theirs = node_holding(theirs_dir.path(), &common, &dear[..1]);
    let e = theirs.apply_block_bytes(underworked.to_bytes().unwrap()).expect_err("the peer's own engine refuses it");
    assert!(AgcStateError::is_bad_proof_of_work_in(&e), "the peer's reason is the proof of work: {e:?}");
    let bad = vec![dear[0].clone(), underworked];
    let before = tip_and_work_above_fork(&ours);

    let e = ours.check_headers_bytes(FORK, bad.iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect());
    let e = e.expect_err("the header gate");
    assert!(AgcStateError::is_bad_proof_of_work_in(&e), "the gate's reason is the proof of work: {e:?}");
    let e = ours.choose_fork_bytes(FORK, encoded(&bad)).expect_err("fork choice");
    assert!(matches!(e, DriverError::Model(_)) && AgcStateError::is_bad_proof_of_work_in(&e), "fork choice's reason: {e:?}");

    let driver: Arc<dyn ChainModelDriver> = ours.clone();
    let e = AgcSynchronizer::new(driver)
        .sync_with(&LyingPeer { honest: ServicePeer::new(&theirs), second: bad[1].clone() })
        .await
        .expect_err("the sync");
    assert!(matches!(e, AgcSyncError::BadProofOfWork(_)), "{e:?}");
    assert_eq!(tip_and_work_above_fork(&ours), before, "the node did not move");
}

/// A peer serving an honest chain of height `FORK + 1` with one block, `second`, added at height `FORK + 2` by hand.
struct LyingPeer {
    honest: ServicePeer,
    second: AgcBlock,
}

#[async_trait::async_trait]
impl crate::base_node::sync::agc_sync::AgcSyncPeer for LyingPeer {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        Ok(Some((self.second.header.height, self.second.header.hash_for_network(NET))))
    }

    async fn find_split(&self, points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        self.honest.find_split(points).await
    }

    async fn headers(&self, start: u64, count: u64) -> Result<Vec<crate::proto::core::AgcBlockHeader>, AgcSyncError> {
        let mut out = self.honest.headers(start, count).await?;
        if start + (out.len() as u64) == self.second.header.height && (out.len() as u64) < count {
            out.push(crate::proto::core::AgcBlock::try_from(&self.second).expect("converts").header.expect("a header"));
        }
        Ok(out)
    }

    async fn blocks(&self, start: u64, count: u64) -> Result<Vec<crate::proto::core::AgcBlock>, AgcSyncError> {
        let mut out = self.honest.blocks(start, count).await?;
        if start + (out.len() as u64) == self.second.header.height && (out.len() as u64) < count {
            out.push(crate::proto::core::AgcBlock::try_from(&self.second).expect("converts"));
        }
        Ok(out)
    }
}

// ---- T2: the next target as pure arithmetic (D-53) -----------------------------------------------------------------------------

/// LWMA-1 written out here, sharing no code with the node: `rows` are `(timestamp, target)`, oldest first, the target the block cleared
/// (AGC has no backoff). The oldest row of the window gives only its stamp. `next = floor(floor(sum(d) / n) * (n(n+1)/2 * T) /
/// sum(i * solve_i))`, with a stamp that does not advance counted as 1 s after the one before, a solve capped at `6 T`, then clamped.
/// Story 19.3 (D-857 (a)): then the rise cap, written out here too, BEFORE the clamp: at most `max(floor(p * 1010 / 1000), p + 1)` over
/// the newest row's target `p` (the parent's recorded target).
fn by_arithmetic(rows: &[(u64, u64)], window: usize, min: u64, max: u64) -> u64 {
    let rows = &rows[rows.len().saturating_sub(window + 1)..];
    if rows.len() <= 1 {
        return min;
    }
    let lwma = lwma_by_arithmetic(rows, window, min, u64::MAX);
    let parent = u128::from(rows[rows.len() - 1].1);
    let bound = (parent * 1010 / 1000).max(parent + 1);
    u64::try_from(u128::from(lwma).min(bound)).expect("at most the lwma").clamp(min, max)
}

/// The LWMA alone (no rise cap), as `by_arithmetic` was before Story 19.3: the figure the node's own `LinearWeightedMovingAverage` gives.
fn lwma_by_arithmetic(rows: &[(u64, u64)], window: usize, min: u64, max: u64) -> u64 {
    let rows = &rows[rows.len().saturating_sub(window + 1)..];
    if rows.len() <= 1 {
        return min;
    }
    let n = (rows.len() - 1) as u128;
    let average = rows[1..].iter().map(|(_, d)| u128::from(*d)).sum::<u128>() / n;
    let mut previous = rows[0].0;
    let mut weighted = 0u128;
    for (i, (stamp, _)) in rows[1..].iter().enumerate() {
        let now = (*stamp).max(previous + 1);
        weighted += u128::from((now - previous).min(6 * TARGET_TIME)) * (i as u128 + 1);
        previous = now;
    }
    let raw = average * (n * (n + 1) / 2 * u128::from(TARGET_TIME)) / weighted;
    u64::try_from(raw).unwrap_or(u64::MAX).clamp(min, max)
}

/// The node's own LWMA over `rows`, with no chain state: the window the consensus manager makes, filled oldest first.
fn by_the_node(rules: &BaseNodeConsensusManager, rows: &[(u64, u64)]) -> u64 {
    let mut window = rules.new_target_difficulty(ALGO, 1).expect("a window");
    for (stamp, target) in rows {
        let d = Difficulty::from_u64(*target).unwrap();
        window.add_back(EpochTime::from(*stamp), d, d);
    }
    let c = rules.consensus_constants(1);
    let pair = window.calculate_pair(c.min_pow_difficulty(ALGO), c.max_pow_difficulty(ALGO));
    assert_eq!(pair.base, pair.adjusted);
    pair.adjusted.as_u64()
}

/// The node's own LWMA over `rows` with no rise cap (Story 19.3): the `LinearWeightedMovingAverage` the window holds, clamped as the window
/// clamped it before the cap.
fn by_the_nodes_lwma(rules: &BaseNodeConsensusManager, rows: &[(u64, u64)]) -> u64 {
    use tari_transaction_components::tari_proof_of_work::DifficultyAdjustment;
    let c = rules.consensus_constants(1);
    let mut lwma =
        crate::proof_of_work::lwma_diff::LinearWeightedMovingAverage::new(c.difficulty_block_window() as usize, c.pow_target_block_interval(ALGO)).expect("an lwma");
    for (stamp, target) in rows {
        let d = Difficulty::from_u64(*target).unwrap();
        lwma.add_back(EpochTime::from(*stamp), d, d);
    }
    let (min, max) = (c.min_pow_difficulty(ALGO), c.max_pow_difficulty(ALGO));
    lwma.get_difficulty().unwrap_or(min).max(min).min(max).as_u64()
}

/// `n + 1` rows `gap` seconds apart, each at difficulty `d`.
fn steady(n: u64, gap: u64, d: u64) -> Vec<(u64, u64)> {
    (0..=n).map(|i| (i * gap, d)).collect()
}

/// **D-53: the next target is arithmetic over stamps and targets, tested with no state at all**, at the 60 s target: known answers worked
/// by hand, then the node's function against the formula above over short, full and overfull windows. Last, the state's `target_for`
/// over a seeded chain index gives the same number.
#[test]
fn story_19_13_the_next_target_at_60_s_is_the_same_as_pure_arithmetic() {
    let rules = lwma_rules(1, 1 << 62);
    let window = rules.consensus_constants(1).difficulty_block_window() as usize;
    assert_eq!(rules.consensus_constants(1).pow_target_block_interval(ALGO), 60);
    // Story 19.3 (D-857 (a)): each case has two answers, the LWMA's own figure (the node's `LinearWeightedMovingAverage`) and the next
    // target after the 1.010 rise cap (the node's window). A fall is never capped; a rise over the parent's 1,000 stops at 1,010.
    let known: [(&str, Vec<(u64, u64)>, u64, u64); 6] = [
        ("on target", steady(10, 60, 1_000), 1_000, 1_000),
        // Each stamp counts as 1 s after the one before: 1000 * 360 / (1 + 2 + 3 = 6) = 60000; capped at 1,010.
        ("stamps that do not advance", vec![(500, 1_000), (500, 1_000), (400, 1_000), (400, 1_000)], 60_000, 1_010),
        ("twice as fast doubles", steady(10, 30, 1_000), 2_000, 1_010),
        ("twice as slow halves", steady(10, 120, 1_000), 500, 500),
        ("a solve counts at most 360 s", steady(10, 100_000, 1_000), 1_000 / 6, 1_000 / 6),
        // 1000 * 360 / (60*1 + 60*2 + 10*3 = 210) = 1714; with the 10 s solve first, 1000 * 360 / (10 + 120 + 180 = 310) = 1161.
        ("the newest solve weighs most", vec![(0, 1_000), (60, 1_000), (120, 1_000), (130, 1_000)], 1_714, 1_010),
    ];
    for (what, rows, lwma, want) in &known {
        assert_eq!(by_the_nodes_lwma(&rules, rows), *lwma, "{what}: the node's LWMA");
        assert_eq!(lwma_by_arithmetic(rows, window, 1, 1 << 62), *lwma, "{what}: the LWMA's formula");
        assert_eq!(by_the_node(&rules, rows), *want, "{what}: the node");
        assert_eq!(by_arithmetic(rows, window, 1, 1 << 62), *want, "{what}: the formula");
    }
    assert_eq!(by_the_nodes_lwma(&rules, &[(0, 1_000), (10, 1_000), (70, 1_000), (130, 1_000)]), 1_161);
    assert_eq!(by_the_node(&rules, &[(0, 1_000), (10, 1_000), (70, 1_000), (130, 1_000)]), 1_010);

    // No row or one row gives the minimum; the minimum and the maximum clamp.
    let clamps = [(7, 1 << 62, steady(0, 60, 1_000)[..0].to_vec(), 7), (7, 1 << 62, steady(0, 60, 1_000), 7),
        (900, 1 << 62, steady(10, 120, 1_000), 900), (1, 1_005, steady(10, 30, 1_000), 1_005)];
    // (Story 19.3: the ceiling case's maximum was 1,500 against the LWMA's 2,000; the rise cap now stops that window at 1,010, so the
    // maximum is put under the cap, at 1,005, to keep a ceiling that binds.)
    for (min, max, rows, want) in clamps {
        assert_eq!(by_the_node(&lwma_rules(min, max), &rows), want, "min {min}, max {max}: the node");
        assert_eq!(by_arithmetic(&rows, window, min, max), want, "min {min}, max {max}: the formula");
    }

    let samples: Vec<(u64, u64)> = synthetic(200).into_iter().map(|(stamp, target, _)| (stamp, target)).collect();
    for len in [2, 3, 12, window, window + 1, window + 2, 120, 200] {
        let rows = &samples[..len];
        assert_eq!(by_the_node(&rules, rows), by_arithmetic(rows, window, 1, 1 << 62), "{len} rows");
    }

    // The state, over a chain index seeded with the same rows above its real genesis (no block, no proof of work).
    let chain: Vec<(u64, u64, u64)> = synthetic(120).into_iter().map(|(stamp, target, _)| (stamp, target, target)).collect();
    let state_rules = rules_unclamped();
    assert_eq!(state_rules.consensus_constants(1).pow_target_block_interval(ALGO), 60, "the differential fixtures run at 60 s");
    let s = seeded_state(state_rules, &chain);
    let rows: Vec<(u64, u64)> = chain.iter().map(|(stamp, target, _)| (*stamp, *target)).collect();
    let got = s.target_for(120, 120, &[]).unwrap().adjusted.as_u64();
    assert_eq!(got, by_arithmetic(&rows, window, 1, 1 << 40), "target_for against the formula");
}

// ---- T3: the vectors both machines run (DW-183) ----------------------------------------------------------------------------------

/// The committed file: inputs and answers, with the machine that recorded them in its name. Each LWMA answer is also checked against
/// `by_arithmetic` above; a pass of the test below on a machine is that machine's node computing every answer in it.
const VECTORS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../testnet/results/story-19-13/vectors-server.txt");

fn csv<T: ToString>(items: impl IntoIterator<Item = T>) -> String {
    items.into_iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")
}

/// One LWMA vector's line, its answer computed by the node.
fn lwma_line(name: &str, min: u64, max: u64, rows: &[(u64, u64)]) -> String {
    let rules = lwma_rules(min, max);
    let window = rules.consensus_constants(1).difficulty_block_window() as usize;
    let next = by_the_node(&rules, rows);
    assert_eq!(by_arithmetic(rows, window, min, max), next, "{name}: the formula");
    format!(
        "lwma|{name}|target_time={TARGET_TIME}|window={window}|min={min}|max={max}|samples={}|next={next}",
        csv(rows.iter().map(|(t, d)| format!("{t}:{d}"))),
    )
}

/// A branch's targets from the node's LWMA over the genesis (stamp 0, target 1), the common prefix and the branch's own blocks.
fn node_targets(branch: &Branch) -> Vec<u64> {
    let rules = fork_rules();
    let mut rows = vec![(0, 1)];
    for (gap, want) in PREFIX_SPACINGS.iter().zip(PREFIX_TARGETS) {
        let target = by_the_node(&rules, &rows);
        assert_eq!(target, want, "the prefix's target at height {}", rows.len());
        rows.push((rows[rows.len() - 1].0 + gap, target));
    }
    branch
        .spacings
        .iter()
        .map(|gap| {
            let target = by_the_node(&rules, &rows);
            rows.push((rows[rows.len() - 1].0 + gap, target));
            target
        })
        .collect()
}

/// One fork-choice vector's line: the targets from the node's LWMA, the sums and the verdict from `fork_choice::decide` with the node's
/// production comparer (`decide` reads the branch's length and its targets; the blocks and hashes are stand-ins).
fn fork_line(name: &str, held: &Branch, offered: &Branch) -> String {
    let (held_targets, offered_targets) = (node_targets(held), node_targets(offered));
    assert_eq!((held_targets.as_slice(), offered_targets.as_slice()), (held.targets, offered.targets), "{name}: the table's targets");
    let facts: Vec<HeaderFacts> = offered_targets
        .iter()
        .map(|t| HeaderFacts { timestamp: 0, target: *t, adjusted: *t, seed: Vec::new(), seed_is_new: false })
        .collect();
    let branch = vec![build_stub(); offered_targets.len()];
    let tip = Tip { height: FORK + held.len(), hash: FixedHash::from([1u8; 32]) };
    let decided = fork_choice::decide(
        fork_rules().chain_strength_comparer(),
        FORK,
        tip,
        &held_targets,
        &branch,
        vec![FixedHash::from([2u8; 32]); offered_targets.len()],
        facts,
        false,
    );
    let (verdict, held_work, offered_work) = match decided {
        Ok(choice) => ("replace", choice.replaced_work(), choice.replacing_work()),
        Err(AgcStateError::NotHeavier { replaced, replacing }) => ("keep", replaced, replacing),
        Err(e) => panic!("{name}: {e:?}"),
    };
    let window = fork_rules().consensus_constants(1).difficulty_block_window();
    format!(
        "fork|{name}|target_time={TARGET_TIME}|window={window}|min={F}|max={MAX_DIFFICULTY}|held_spacings={}|offered_spacings={}|held_targets={}|offered_targets={}|held_work={held_work}|offered_work={offered_work}|verdict={verdict}",
        csv(held.spacings),
        csv(offered.spacings),
        csv(held_targets),
        csv(offered_targets),
    )
}

/// Every vector, as this machine computes it, in the file's order.
fn computed_vectors() -> Vec<String> {
    const HI: u64 = 1 << 62;
    let uneven: Vec<(u64, u64)> = [0u64, 47, 73, 59, 61, 5, 360, 1]
        .iter()
        .scan((0u64, 0u64), |(stamp, k), gap| {
            *stamp += gap;
            let row = (*stamp, 1_000_000_000_000_000 + *k * 999_999_937);
            *k += 1;
            Some(row)
        })
        .collect();
    let synthetic_rows: Vec<(u64, u64)> = synthetic(120).into_iter().map(|(stamp, target, _)| (stamp, target)).collect();
    vec![
        lwma_line("on_target", 1, HI, &steady(10, 60, 1_000)),
        lwma_line("twice_as_fast", 1, HI, &steady(10, 30, 1_000)),
        lwma_line("twice_as_slow", 1, HI, &steady(10, 120, 1_000)),
        lwma_line("solve_time_capped_at_six_targets", 1, HI, &steady(10, 100_000, 1_000)),
        lwma_line("stamps_that_do_not_advance", 1, HI, &[(500, 1_000), (500, 1_000), (400, 1_000), (400, 1_000)]),
        lwma_line("newest_solve_weighs_most_fast_last", 1, HI, &[(0, 1_000), (60, 1_000), (120, 1_000), (130, 1_000)]),
        lwma_line("newest_solve_weighs_most_fast_first", 1, HI, &[(0, 1_000), (10, 1_000), (70, 1_000), (130, 1_000)]),
        lwma_line("held_at_the_floor", 900, HI, &steady(10, 120, 1_000)),
        lwma_line("held_at_the_ceiling", 1, 1_005, &steady(10, 30, 1_000)),
        lwma_line("large_difficulties", 1, HI, &uneven),
        lwma_line("synthetic_120_over_a_full_window", 1, HI, &synthetic_rows),
        fork_line("heavier_shorter_wins", &CHEAP3, &DEAR2),
        fork_line("lighter_longer_loses", &DEAR2, &CHEAP3),
        fork_line("heavier_longer_wins", &DEAR2, &LONG3),
        fork_line("lighter_shorter_loses", &LONG3, &DEAR2),
        fork_line("equal_work_greater_height_wins", &DEAR2, &EQUAL3),
        fork_line("equal_work_lower_height_loses", &EQUAL3, &DEAR2),
        fork_line("equal_work_equal_height_keeps_first_a", &EQUAL3, &OTHER3),
        fork_line("equal_work_equal_height_keeps_first_b", &OTHER3, &EQUAL3),
    ]
}

/// **DW-183, the vectors' part:** what this machine computes equals the committed file, line for line. Run on the same commit on another
/// machine, a pass is equality. A failure names the vector whose answer left the formula or the table (asserted while the lines are
/// computed), or else the first line that differs (or the two line counts).
#[test]
fn story_19_13_the_lwma_and_fork_choice_vectors_match_the_committed_file() {
    let text = std::fs::read_to_string(VECTORS).unwrap_or_else(|e| panic!("{VECTORS}: {e}"));
    let committed: Vec<&str> = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).collect();
    let computed = computed_vectors();
    for (i, (want, got)) in committed.iter().zip(&computed).enumerate() {
        assert_eq!(got, want, "vector {i}: this machine (left) differs from the committed answer (right)");
    }
    assert_eq!(computed.len(), committed.len(), "the number of vectors");
}
