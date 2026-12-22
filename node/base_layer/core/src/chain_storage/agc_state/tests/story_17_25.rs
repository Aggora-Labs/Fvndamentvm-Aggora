// Story 17.25 (D-828, DR-2): **a genesis stamped at the launch instant `T_L`.** The rules that bound what can be mined before and at the launch
// already exist; these tests hold them at the launch instant and change none of them. Then the readers of the genesis stamp are run with the
// stamp PLANTED AHEAD of the clock.
//
// **How a clock is "planted".** Story 19.7's seam: `check_timestamp_ftl` takes its `now`, and a `cfg(test)` state reads
// `TestHooks::clock`. So "the clock reads `T_L - FTL - 1`" is exactly that. FTL is read from the network's own constants, never a literal.
// The last test plants only the genesis stamp, relative to the system clock.
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 block_1_stamped_at_or_before_genesis_is_refused \
//       a_clock_before_the_launch_minus_ftl a_launch_at_100_khs_from_t_l every_reader_of_the_genesis_timestamp
// The node's readers: cd node && cargo test --release -p agc_node --no-default-features --lib -- --test-threads=1 genesis_timestamp story_17_25
use tari_node_components::blocks::BlockHeaderValidationError;

use super::*;
use crate::{blocks::agc_block::AgcHeaderView, validation::header::check_timestamp_ftl};

fn clock() -> u64 {
    EpochTime::now().as_u64()
}

/// The future time limit in seconds of `network`'s constants at `height`.
fn ftl_secs(network: Network, height: u64) -> u64 {
    let rules = BaseNodeConsensusManager::builder(network).build().expect("rules");
    rules.consensus_constants(height).future_time_limit_seconds()
}

/// Plants the genesis stamp: rewrites record 0 of a genesis-only state (the readers all take the stamp from this record).
fn plant_genesis_stamp<V: PaymentCheck>(s: &mut AgcChainState<V>, t_l: u64) {
    assert_eq!(s.tip().unwrap().expect("a tip").height, 0, "only a genesis-only chain can have its stamp planted");
    let mut r = s.record(0).unwrap().unwrap();
    r.timestamp = t_l;
    s.write_record(0, &r).expect("stage record 0");
    s.commit_staged().expect("commit record 0");
    assert_eq!(s.record(0).unwrap().unwrap().timestamp, t_l);
}

/// A valid empty block 1 in every respect but its stamp, which is `stamp` (re-mined, so the proof of work is genuine).
fn block_1_stamped(s: &mut AgcChainState<ModelCheck>, stamp: u64) -> AgcBlock {
    let mut b = build(s, Build::new(Vec::new(), 17_25));
    b.header.timestamp = EpochTime::from(stamp);
    mine(&mut b.header, false);
    b
}

fn is_not_above_the_median(e: &AgcStateError) -> bool {
    matches!(e, AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::InvalidTimestamp(_))))
}

fn is_past_the_future_limit(e: &AgcStateError) -> bool {
    matches!(
        e,
        AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::InvalidTimestampFutureTimeLimit))
    )
}

/// T1. The rule: a stamp must be STRICTLY above the median of the last `median_timestamp_count` parents, counted from the genesis; for block 1 the
/// window is the genesis alone.
#[test]
fn block_1_stamped_at_or_before_genesis_is_refused() {
    let mut s = started(ModelCheck::default());
    let genesis = s.record(0).unwrap().unwrap().timestamp;
    assert_eq!(genesis, get_agc_genesis_block(NET).header.timestamp.as_u64());
    for stamp in [genesis, genesis - 1, genesis - 3_600, 0] {
        let b = block_1_stamped(&mut s, stamp);
        assert_rejected_and_unchanged(&mut s, &b, &format!("block 1 stamped {stamp}, genesis {genesis}"), is_not_above_the_median);
    }
    // The control: one second after the genesis stamp, the same block is accepted.
    let b = block_1_stamped(&mut s, genesis + 1);
    s.apply_block(&b).expect("block 1 stamped one second after the genesis");
}

/// T2 and T3. The rule: a node refuses a stamp above `its clock + future_time_limit` (strictly above: the limit itself is accepted).
#[test]
fn a_clock_before_the_launch_minus_ftl_refuses_a_stamp_after_it() {
    // The rule function the node runs, with each network's own constants.
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        let rules = BaseNodeConsensusManager::builder(network).build().expect("rules");
        let ftl = ftl_secs(network, 1);
        assert!(ftl > 0, "{network:?}");
        let mut header = get_agc_genesis_block(network).header;
        header.height = 1;
        let now = clock();
        let judge = |stamp: u64| {
            let mut h = header.clone();
            h.timestamp = EpochTime::from(stamp);
            check_timestamp_ftl(&AgcHeaderView::new(&h, network), &rules, EpochTime::from(now)).is_ok()
        };
        // The clock reads T_L - FTL - 1, so T_L = now + FTL + 1.
        let t_l = now + ftl + 1;
        assert_eq!((judge(t_l + 1), judge(t_l)), (false, false), "{network:?}: at T_L - FTL - 1 neither T_L + 1 nor T_L passes");
        // The clock reads T_L - FTL, so T_L = now + FTL: the boundary, a stamp of exactly clock + FTL, is accepted.
        assert!(judge(now + ftl), "{network:?}: at T_L - FTL a block stamped T_L passes the future time limit");
    }

    // The live path, on a chain whose genesis IS stamped at the planted launch: block 1 is the first block of the launch.
    let ftl = ftl_secs(NET, 1);
    let mut s = started(ModelCheck::default());
    let now = clock();
    let t_l = now + ftl + 1;
    plant_genesis_stamp(&mut s, t_l);
    s.hooks.clock = Some(now);
    let b = block_1_stamped(&mut s, t_l + 1);
    assert_rejected_and_unchanged(&mut s, &b, "the clock is before T_L - FTL: block 1 stamped T_L + 1", is_past_the_future_limit);
    // And the first clock at which ANY block 1 can be accepted is `T_L + 1 - FTL` (block 1 must be above T_L: T1).
    let mut s = started(ModelCheck::default());
    let now = clock();
    let t_l = now + ftl - 1;
    plant_genesis_stamp(&mut s, t_l);
    s.hooks.clock = Some(now);
    let at_launch = block_1_stamped(&mut s, t_l);
    assert_rejected_and_unchanged(&mut s, &at_launch, "block 1 stamped at T_L itself", is_not_above_the_median);
    let b = block_1_stamped(&mut s, t_l + 1);
    s.apply_block(&b).expect("from the clock T_L + 1 - FTL a block 1 stamped T_L + 1 is accepted");
}

/// T4. **Story 17.9's zero-gap launch with honest hashrate at the assumed launch figure** (100 kH/s, D-816), from `T_L`, on the node's REAL
/// difficulty function (`new_target_difficulty` -> `add_back` -> `calculate_pair`, the three calls `target_for` makes) with the MainNet
/// constants. Exact solves (a block takes `difficulty / hashrate`) and true stamps; block 1 stamped above the median as the node requires.
/// "No stall": no block takes longer than the solve-time cap, and the first 100 blocks arrive no slower on average than the lab's steady-state
/// tolerance (L4: 3 %) above the target. They arrive FASTER than the target on average, because the floor is a tenth of the equilibrium and
/// (Story 19.3) the rise cap lets the target climb at most 1.010 a block.
#[test]
fn a_launch_at_100_khs_from_t_l_does_not_stall() {
    use tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME;

    use crate::proof_of_work::lwma_diff::LWMA_MAX_BLOCK_TIME_RATIO;

    const HASHRATE: u64 = 100_000;
    const BLOCKS: usize = 100;
    let rules = BaseNodeConsensusManager::builder(Network::MainNet).build().expect("mainnet rules");
    let constants = rules.consensus_constants(1);
    let (min, max) = (constants.min_pow_difficulty(ALGO), constants.max_pow_difficulty(ALGO));
    let ftl = ftl_secs(Network::MainNet, 1) as f64;
    let t_l = get_agc_genesis_block(Network::MainNet).header.timestamp.as_u64();

    let mut window = rules.new_target_difficulty(ALGO, 1).expect("a window");
    // The genesis entry as `apply_genesis` records it: the floor.
    window.add_back(EpochTime::from(t_l), min, min);
    let mut stamps = vec![t_l];
    let mut now = t_l as f64;
    let mut solves = Vec::new();
    for _ in 0..BLOCKS {
        let target = window.calculate_pair(min, max);
        let solve = target.adjusted.as_u64() as f64 / HASHRATE as f64;
        now += solve;
        solves.push(solve);
        let mut recent: Vec<u64> = stamps[stamps.len().saturating_sub(constants.median_timestamp_count())..].to_vec();
        recent.sort_unstable();
        let stamp = (now.floor() as u64).max(recent[recent.len() / 2] + 1);
        assert!(stamp as f64 <= now + ftl, "an honest stamp is within the future time limit");
        stamps.push(stamp);
        window.add_back(EpochTime::from(stamp), target.base, target.adjusted);
    }
    let target_time = AGC_TARGET_BLOCK_TIME as f64;
    let mean = (now - t_l as f64) / BLOCKS as f64;
    let longest = solves.iter().copied().fold(0.0, f64::max);
    let tail = solves[BLOCKS - 10..].iter().sum::<f64>() / 10.0;
    println!(
        "launch at {HASHRATE} H/s: first block {:.1} s, mean of {BLOCKS} {mean:.2} s, longest {longest:.2} s, mean of the last 10 {tail:.2} s",
        solves[0]
    );
    assert!(mean <= target_time * 1.03, "stall: the first {BLOCKS} blocks average {mean:.2} s (target {target_time})");
    assert!(
        longest < (AGC_TARGET_BLOCK_TIME * LWMA_MAX_BLOCK_TIME_RATIO) as f64,
        "stall: one block took {longest:.2} s"
    );
    // The figure `docs/security/launch-security.md` states: no block of the 100 takes longer than the target (60 s, to the printed precision).
    assert!(longest < target_time + 0.005, "the longest block took {longest:.2} s");
    // Today's figure, pinned: 10.23 s (Story 19.3, D-857 (a) and (c); it was 57.11 s before the rise cap). The 1.010 cap lets the target
    // climb from the floor of 600,000 at most 1.010 a block, about 231 blocks to the 6,000,000 equilibrium of 100 kH/s, so the first 100
    // blocks arrive FAST (D-857 (c): "a launch miner gets about 643 blocks in the first hour"). It is far UNDER the target, so it is outside
    // a two-sided 3 % and the assertion above is one-sided on purpose: a stall is slowness. `docs/security/launch-security.md` Part E states it.
    assert!((mean - 10.23).abs() < 0.05, "the launch figure moved: {mean:.2} s");
}

/// **R1 and R2, the engine's readers of the genesis stamp**, with the stamp planted one hour AHEAD of the clock: the median window, the template's
/// stamp, the header checks (and the refusal they give), the health, and the checkpoint retirement (which reads heights, accumulated difficulty
/// and the minted total, `agc_state/retirement.rs`, and no timestamp). The node's readers (alerts, digest) have tests of this name in `agc_node`.
/// The difficulty window with the genesis as its front entry is T4's.
#[test]
fn every_reader_of_the_genesis_timestamp_survives_a_future_stamp() {
    let mut s = started(ModelCheck::default());
    let retirement_before = (s.retirement().unwrap(), s.checkpoints_retired().unwrap());
    let now = clock();
    let t_l = now + 3_600;
    plant_genesis_stamp(&mut s, t_l);

    // The median of the parents (the genesis alone).
    assert_eq!(s.median_timestamp_of_parents().unwrap().as_u64(), t_l);
    // The template's stamp: `max(now, median + 1)`: no subtraction, one second after the launch.
    let payments: Vec<PaymentTransaction> = Vec::new();
    let cb = CoinbaseOutput::new(small(1), tag(1)).unwrap();
    let preview = s.preview_block(&cb, &payments, 1_000).expect("a preview before the launch");
    assert_eq!(s.template_header(&preview, now).unwrap().timestamp.as_u64(), t_l + 1);
    // That block is refused before the launch by the future time limit: a refusal, never a panic, a poison or a change of state.
    let b = block_1_stamped(&mut s, t_l + 1);
    assert_rejected_and_unchanged(&mut s, &b, "the template's block, an hour early", is_past_the_future_limit);
    // A block stamped at the clock (an honest pre-launch miner) is refused by the median rule.
    let b = block_1_stamped(&mut s, now);
    assert_rejected_and_unchanged(&mut s, &b, "a block stamped at the clock, an hour early", is_not_above_the_median);
    // The health is still healthy.
    assert_eq!(s.health(), StateHealth::Healthy);
    // R2: the checkpoint retirement does not move with the stamp.
    assert_eq!((s.retirement().unwrap(), s.checkpoints_retired().unwrap()), retirement_before);
}
