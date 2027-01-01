// Copyright 2026. The AggoraCoin Project
//
// Story 19.7 (D-834; AGC-07, package C-3): **the two timestamp limits, tested to the second.** A stamp must be STRICTLY above the median of the
// last `median_timestamp_count` (11) parents, and at most `clock + future_time_limit`. The clock is PLANTED (`TestHooks::clock`, which exists
// under `cfg(test)` alone) or handed to `check_timestamp_ftl`; no assertion here needs the wall clock to move, or to stand still.
//   cd node && cargo test --release --no-default-features -p tari_core --lib -- --test-threads=1 story_19_7_
use std::time::{SystemTime, UNIX_EPOCH};

use tari_node_components::blocks::BlockHeaderValidationError;

use super::*;
use crate::{blocks::agc_block::AgcHeaderView, validation::header::check_timestamp_ftl};

/// The stamps of blocks 0..=11, in seconds after the genesis stamp. Out of order on purpose (each is still above the median of its own
/// parents), so a median read without sorting, or the parent's stamp read as the median, gives another number. The highest is less than the
/// future time limit above every median, so that the rule on the highest parent never decides these cases; it has its own tests below.
const OFFSETS: [u64; 12] = [0, 25, 75, 62, 175, 150, 275, 225, 400, 325, 550, 450];

/// `(height of the block under test, the median of its parents as an offset, the fork point of the branch case)`. The medians are written out
/// by hand, not computed by the code under test.
/// - 1: the genesis alone.
/// - 2: two parents, 0 and 25: the floored mean, 12 (rounding up gives 13; the parent alone gives 25).
/// - 11: all of 0..=10, eleven values: 175 (a window of ten, without the genesis, gives 200).
/// - 12: parents 1..=11, the genesis gone: 225 (a window of twelve gives 200, one of ten gives 250).
const CASES: [(u64, u64, u64); 4] = [(1, 0, 0), (2, 12, 0), (11, 175, 5), (12, 225, 6)];

/// Where the node's own blocks above the fork are stamped in the branch cases: far above every branch stamp, so a median that read the chain
/// index above the fork, instead of the branch, would refuse the branch's `median + 1`.
const OTHER_CHAIN: u64 = 10_000;

/// The planted clock of the median cases, far enough after every stamp that the future limit cannot be what decides them.
const LATE: u64 = 100_000;

fn genesis_stamp() -> u64 {
    get_agc_genesis_block(NET).header.timestamp.as_u64()
}

/// A valid empty block on `s`'s tip in every respect but its stamp, which is `stamp` (re-mined, so the proof of work is genuine).
fn stamped(s: &mut AgcChainState<ModelCheck>, stamp: u64, key: u64) -> AgcBlock {
    let mut b = build(s, Build::new(Vec::new(), key));
    b.header.timestamp = EpochTime::from(stamp);
    mine(&mut b.header, false);
    b
}

/// A chain of `tip` blocks stamped by `OFFSETS`, reading the planted `clock`.
fn planted_chain(tip: u64, clock: u64) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    chain_stamped(&OFFSETS[1..=tip as usize], clock)
}

/// A chain whose blocks from height 1 are stamped by `offsets`, in seconds after the genesis stamp, reading the planted `clock`.
fn chain_stamped(offsets: &[u64], clock: u64) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let mut s = started(ModelCheck::default());
    s.hooks.clock = Some(clock);
    let blocks = (1..)
        .zip(offsets)
        .map(|(h, offset)| {
            let b = stamped(&mut s, genesis_stamp() + offset, 197_000 + h);
            s.apply_block(&b).expect("a planted block");
            b
        })
        .collect();
    (s, blocks)
}

/// A node `x` and a branch for it whose last block, at `height`, is stamped `stamp`. `x` shares blocks `1..=fork` with the branch and then
/// holds its own blocks up to `height`, stamped from `OTHER_CHAIN`. The branch is the planted chain's blocks `fork+1..height` and the block
/// under test, so its window is read partly from `x`'s chain index (up to the fork) and partly from the branch.
fn node_and_branch(height: u64, fork: u64, stamp: u64, clock: u64) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let (mut y, shared) = planted_chain(height - 1, clock);
    let mut x = started(ModelCheck::default());
    x.hooks.clock = Some(clock);
    for b in &shared[..fork as usize] {
        x.apply_block(b).expect("a shared block");
    }
    for h in (fork + 1)..=height {
        let b = stamped(&mut x, genesis_stamp() + OTHER_CHAIN + 10 * h, 198_000 + h);
        x.apply_block(&b).expect("the node's own block above the fork");
    }
    let mut branch = shared[fork as usize..].to_vec();
    branch.push(stamped(&mut y, stamp, 199_000 + height));
    (x, branch)
}

/// The refusal of a stamp not above the median, which names the median it was judged against.
fn is_not_above(median: u64) -> impl Fn(&AgcStateError) -> bool {
    move |e| match e {
        AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::InvalidTimestamp(why))) => {
            why.ends_with(&format!("less or equal than the median timestamp `{}`", EpochTime::from(median)))
        },
        _ => false,
    }
}

fn is_past_the_future_limit(e: &AgcStateError) -> bool {
    matches!(
        e,
        AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::InvalidTimestampFutureTimeLimit))
    )
}

/// The block under test, stamped `stamp` at `height` on the main chain: refused with `refusal` and nothing changed, or (`None`) applied.
fn main_chain_case(height: u64, stamp: u64, clock: u64, refusal: Option<&dyn Fn(&AgcStateError) -> bool>, what: &str) {
    let (mut s, _) = planted_chain(height - 1, clock);
    let b = stamped(&mut s, stamp, 199_000 + height);
    match refusal {
        Some(is_expected) => assert_rejected_and_unchanged(&mut s, &b, what, is_expected),
        None => {
            let applied = s.apply_block(&b).unwrap_or_else(|e| panic!("{what}: refused: {e:?}"));
            assert_eq!(applied.height, height, "{what}");
        },
    }
}

/// The same block as the last of a branch: refused with `refusal` before anything is written, or (`None`) the node switches to it.
fn branch_case(
    height: u64,
    fork: u64,
    stamp: u64,
    clock: u64,
    refusal: Option<&dyn Fn(&AgcStateError) -> bool>,
    what: &str,
) {
    let (mut x, branch) = node_and_branch(height, fork, stamp, clock);
    let before = fingerprint(&x);
    match refusal {
        Some(is_expected) => {
            let e = reorg_in_tests(&mut x, fork, &branch).expect_err(what);
            assert!(is_expected(&e), "{what}: got the wrong reason: {e:?}");
            assert_eq!(fingerprint(&x), before, "{what}: a refused branch must change nothing");
        },
        None => {
            reorg_in_tests(&mut x, fork, &branch).unwrap_or_else(|e| panic!("{what}: refused: {e:?}"));
            let want = branch.last().expect("a branch").header.hash_for_network(NET);
            assert_eq!(x.tip().unwrap(), Some(Tip { height, hash: want }), "{what}");
        },
    }
}

/// **The live path reads the system clock** (no clock planted, which is the default of every state, and the only thing a non-test build has:
/// the hook and the branch that reads it are `cfg(test)`). The clock is compared with `SystemTime`, and two blocks go through `apply_block`:
/// one stamped at `system clock + FTL`, one an hour past it. Neither needs the clock to move.
#[test]
fn story_19_7_the_live_path_reads_the_system_clock() {
    let system = || SystemTime::now().duration_since(UNIX_EPOCH).expect("after 1970").as_secs();
    let mut s = started(ModelCheck::default());
    assert_eq!(s.hooks.clock, None, "no clock is planted unless a test plants one");
    let before = system();
    let read = s.header_clock().as_u64();
    let after = system();
    assert!((before..=after).contains(&read), "the state's clock {read} is not the system clock ({before}..={after})");

    let ftl = rules().consensus_constants(1).future_time_limit_seconds();
    let b = stamped(&mut s, before + ftl + 3_600, 19_701);
    assert_rejected_and_unchanged(&mut s, &b, "an hour past the system clock's limit", is_past_the_future_limit);
    let b = stamped(&mut s, before + ftl, 19_702);
    s.apply_block(&b).expect("a stamp at the system clock's limit");

    // `ftl()`, which the header check no longer calls (the gRPC constants conversion does), is still the system clock plus the limit.
    let rules = rules();
    let before = system();
    let read = rules.consensus_constants(1).ftl().as_u64();
    let after = system();
    assert!((before + ftl..=after + ftl).contains(&read), "ftl() {read} is not the system clock plus {ftl}");
}

/// **The lower bound, main chain, heights 1, 2, 11 and 12:** the median less one and the median are refused, naming the error and the
/// median; the median plus one is accepted. Catches `<` for `<=` in the rule (the median accepted), a `+ 1` too many, a window of the wrong
/// length (see `CASES`), an unsorted median and a mean rounded up.
#[test]
fn story_19_7_the_median_is_refused_and_one_second_above_it_accepted_on_the_main_chain() {
    for (height, median, _) in CASES {
        let m = genesis_stamp() + median;
        let clock = genesis_stamp() + LATE;
        let refused = is_not_above(m);
        for stamp in [m - 1, m] {
            main_chain_case(height, stamp, clock, Some(&refused), &format!("height {height}, stamp {stamp}, median {m}"));
        }
        main_chain_case(height, m + 1, clock, None, &format!("height {height}, median {m} + 1"));
    }
}

/// **The lower bound on a branch** (`validate_branch`: the chain index up to the fork, the branch above it). Catches the same mistakes as the
/// main-chain test, and a window read from the chain being replaced.
#[test]
fn story_19_7_the_median_is_refused_and_one_second_above_it_accepted_on_a_branch() {
    for (height, median, fork) in CASES {
        let m = genesis_stamp() + median;
        let clock = genesis_stamp() + LATE;
        let refused = is_not_above(m);
        for stamp in [m - 1, m] {
            branch_case(height, fork, stamp, clock, Some(&refused), &format!("branch at {height}, stamp {stamp}, median {m}"));
        }
        branch_case(height, fork, m + 1, clock, None, &format!("branch at {height}, median {m} + 1"));
    }
}

/// **The upper bound, main chain:** the limit less one and the limit are accepted, the limit plus one is refused. Catches `>=` for `>` in the
/// rule (the limit refused) and a limit one second off either way.
#[test]
fn story_19_7_the_future_limit_is_accepted_and_one_second_past_it_refused_on_the_main_chain() {
    let ftl = rules().consensus_constants(1).future_time_limit_seconds();
    assert_eq!(ftl, 540, "LocalNet's limit");
    let clock = genesis_stamp() + LATE;
    let limit = clock + ftl;
    for (height, ..) in CASES {
        for stamp in [limit - 1, limit] {
            main_chain_case(height, stamp, clock, None, &format!("height {height}, stamp {stamp}, limit {limit}"));
        }
        main_chain_case(height, limit + 1, clock, Some(&is_past_the_future_limit), &format!("height {height}, limit {limit} + 1"));
    }
}

/// **The upper bound on a branch.** The same off-by-ones, in `validate_branch`'s use of the rule.
#[test]
fn story_19_7_the_future_limit_is_accepted_and_one_second_past_it_refused_on_a_branch() {
    let clock = genesis_stamp() + LATE;
    let limit = clock + rules().consensus_constants(1).future_time_limit_seconds();
    for (height, _, fork) in CASES {
        for stamp in [limit - 1, limit] {
            branch_case(height, fork, stamp, clock, None, &format!("branch at {height}, stamp {stamp}, limit {limit}"));
        }
        let what = format!("branch at {height}, limit {limit} + 1");
        branch_case(height, fork, limit + 1, clock, Some(&is_past_the_future_limit), &what);
    }
}

/// **The rule function with each network's own constants** (the limits of MainNet and TestNet, which no chain in these tests runs): 240 s on
/// both, 540 s on LocalNet, each to the second. `ftl_at` is the clock plus the limit and reads nothing else.
#[test]
fn story_19_7_each_networks_future_limit_to_the_second() {
    let now = EpochTime::from(2_000_000_000);
    for (network, ftl) in [(Network::MainNet, 240), (Network::TestNet, 240), (Network::LocalNet, 540)] {
        let rules = BaseNodeConsensusManager::builder(network).build().expect("rules");
        for (height, ..) in CASES {
            assert_eq!(rules.consensus_constants(height).ftl_at(now).as_u64(), 2_000_000_000 + ftl, "{network:?} {height}");
            let max = EpochTime::from(u64::MAX);
            assert_eq!(rules.consensus_constants(height).ftl_at(max), max, "{network:?} {height}: the sum saturates");
            let mut header = get_agc_genesis_block(network).header;
            header.height = height;
            for (past, accepted) in [(ftl - 1, true), (ftl, true), (ftl + 1, false)] {
                header.timestamp = EpochTime::from(now.as_u64() + past);
                let result = check_timestamp_ftl(&AgcHeaderView::new(&header, network), &rules, now);
                if accepted {
                    result.unwrap_or_else(|e| panic!("{network:?} height {height}, clock + {past}: {e:?}"));
                } else {
                    assert!(
                        matches!(
                            result,
                            Err(ValidationError::BlockHeaderError(
                                BlockHeaderValidationError::InvalidTimestampFutureTimeLimit
                            ))
                        ),
                        "{network:?} height {height}, clock + {past}: {result:?}"
                    );
                }
            }
        }
    }
}

/// **Refused for the future now, accepted once the clock passes, and never listed as bad**: through the byte door a relayed block uses,
/// and on a branch. The same bytes are offered both times. The control at the end shows the list does fill: a block that is at fault is
/// on it.
#[test]
fn story_19_7_a_block_refused_for_the_future_is_accepted_later_and_never_listed_as_bad() {
    let clock = genesis_stamp() + LATE;
    let ftl = rules().consensus_constants(1).future_time_limit_seconds();

    // The main chain.
    let (mut s, _) = planted_chain(2, clock);
    let b = stamped(&mut s, clock + ftl + 1, 19_710);
    let bytes = b.to_bytes().expect("block bytes");
    let before = fingerprint(&s);
    for attempt in 0..2 {
        let e = s.apply_block_bytes(&bytes).expect_err("one second past the limit");
        assert!(is_past_the_future_limit(&e), "attempt {attempt}: {e:?}");
        assert!(!e.is_the_blocks_fault(), "{e:?}");
        assert!(s.bad_blocks().is_empty(), "attempt {attempt}: listed as bad");
        assert!(!s.is_bad_block_bytes(&bytes));
        assert_eq!(fingerprint(&s), before);
    }
    s.hooks.clock = Some(clock + 1);
    s.apply_block_bytes(&bytes).expect("the same bytes, one second later");
    assert_eq!(s.tip_height().unwrap(), Some(3));
    assert!(s.bad_blocks().is_empty());

    // A branch.
    let (mut x, branch) = node_and_branch(11, 5, clock + ftl + 1, clock);
    let e = reorg_in_tests(&mut x, 5, &branch).expect_err("the branch's last block is one second past the limit");
    assert!(is_past_the_future_limit(&e), "{e:?}");
    assert!(x.bad_blocks().is_empty(), "a branch refused for the future is not listed");
    x.hooks.clock = Some(clock + 1);
    reorg_in_tests(&mut x, 5, &branch).expect("the same branch, one second later");
    assert_eq!(x.tip_height().unwrap(), Some(11));
    assert!(x.bad_blocks().is_empty());

    // The control. (Its stamp is its parent's plus 10 s, and the parent sits at the old limit, so the clock moves on first.)
    s.hooks.clock = Some(clock + 100);
    let at_fault = build(&mut s, Build { note_root: Some(small(19_711)), ..Build::new(Vec::new(), 19_711) });
    let e = s.apply_block(&at_fault).expect_err("a wrong note root");
    assert!(matches!(e, AgcStateError::NoteRootMismatch { .. }), "{e:?}");
    assert_eq!(s.bad_blocks().len(), 1, "a block at fault is listed");
}

/// A node at height 4 whose tip is stamped exactly at its limit, and a heavier branch from height 3 whose second block is refused only by
/// the apply (a wrong `note_root`), so the node rewinds, refuses it, and must put its old block back. Every branch stamp is early.
fn a_failing_reorg_over_a_tip_stamped_at_the_limit(clock: u64) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>, AgcBlock) {
    let (mut s, shared) = planted_chain(3, clock);
    let (mut y, _) = planted_chain(3, clock);
    assert_eq!(y.tip().unwrap(), s.tip().unwrap(), "the two states share blocks 1..=3: {}", shared.len());
    let ftl = rules().consensus_constants(4).future_time_limit_seconds();
    let old = stamped(&mut s, clock + ftl, 19_720);
    s.apply_block(&old).expect("the old tip, stamped at the limit");
    let first = stamped(&mut y, genesis_stamp() + 800, 19_721);
    y.apply_block(&first).expect("the branch's first block");
    let mut second = build(&mut y, Build { note_root: Some(small(19_722)), ..Build::new(Vec::new(), 19_722) });
    second.header.timestamp = EpochTime::from(genesis_stamp() + 900);
    mine(&mut second.header, false);
    (s, vec![first, second], old)
}

/// **A finding, recorded and not fixed (Story 19.7; DW-1322): a restore after a failed reorg, with the clock stepped back, poisons the
/// state.** The restore re-applies the node's own old blocks through `apply_block`, which judges the future limit against the clock of
/// NOW. A block accepted at the limit is past it once the clock has stepped back one second, so the re-apply is refused, the state is
/// poisoned (durably) at the fork point, and putting the clock right again does not cure it. A fix would change when a block is accepted,
/// so this story changes nothing: this test pins what happens today, and the fix, when ruled, changes it.
#[test]
fn story_19_7_finding_a_restore_with_the_clock_stepped_back_poisons_the_state() {
    let clock = genesis_stamp() + LATE;

    // The control: the clock has not moved. The reorg fails in the apply and the old branch is put back.
    let (mut s, branch, old) = a_failing_reorg_over_a_tip_stamped_at_the_limit(clock);
    let before = fingerprint(&s);
    let control_cause = match s.reorg_or_restore(3, &branch, std::slice::from_ref(&old)).expect("restored") {
        ReorgOutcome::Refused { cause, restored: true } => cause,
        other => panic!("the control must refuse and restore: {other:?}"),
    };
    assert!(matches!(control_cause, AgcStateError::NoteRootMismatch { .. }), "{control_cause:?}");
    assert_eq!(fingerprint(&s), before);
    assert_eq!(s.health(), StateHealth::Healthy);

    // The same, with the clock one second back.
    let (mut s, branch, old) = a_failing_reorg_over_a_tip_stamped_at_the_limit(clock);
    s.hooks.clock = Some(clock - 1);
    let e = s.reorg_or_restore(3, &branch, std::slice::from_ref(&old)).expect_err("the restore fails");
    let future = AgcStateError::Header(ValidationError::BlockHeaderError(
        BlockHeaderValidationError::InvalidTimestampFutureTimeLimit,
    ));
    match &e {
        AgcStateError::RestoreFailed { cause, restore } => {
            assert_eq!(cause, &control_cause.to_string(), "the reorg failed for the branch's own fault");
            assert_eq!(restore, &future.to_string(), "the node's own old block was refused for the future");
        },
        other => panic!("what happens today is RestoreFailed: {other:?}"),
    }
    assert_eq!(s.tip.map(|t| t.height), Some(3), "left at the fork point: its old tip is gone");
    assert!(matches!(s.health(), StateHealth::Poisoned(_)), "{:?}", s.health());
    assert!(read_poison(&*s.chain).expect("the marker reads").is_some(), "the poison is durable");
    assert_eq!(s.bad_blocks().len(), 1, "only the branch's faulty block is listed, never the node's own old block");
    // The clock put right does not cure it.
    s.hooks.clock = Some(clock);
    let again = s.apply_block(&old).expect_err("poisoned");
    assert!(matches!(again, AgcStateError::Poisoned(_)), "{again:?}");
}

/// Blocks 1..=4. The highest, block 3, is not the newest, and the median of all five stamps is 20, far below both. With LocalNet's limit of
/// 540 s the next stamp may be 1,460 at the lowest: against the parent alone (1,600) it would be 1,060, and by the median 21.
const ONE_HIGH: [u64; 4] = [10, 20, 2_000, 1_600];
const LOWEST_AFTER_ONE_HIGH: u64 = 1_460;

/// The refusal of a stamp too far below the highest parent, which names the lowest stamp allowed.
fn is_far_below_the_highest(lowest: u64) -> impl Fn(&AgcStateError) -> bool {
    move |e| match e {
        AgcStateError::Header(ValidationError::BlockHeaderError(BlockHeaderValidationError::InvalidTimestamp(why))) => {
            why.ends_with(&format!("below the highest of its last parents: the lowest allowed is `{}`", EpochTime::from(lowest)))
        },
        _ => false,
    }
}

/// **A stamp may be at most the future time limit below the HIGHEST of its last parents, on the main chain.** Catches a missing rule, a rule
/// on the parent alone, and a limit one second off either way.
#[test]
fn a_stamp_far_below_the_highest_parent_is_refused_on_the_main_chain() {
    let clock = genesis_stamp() + LATE;
    let lowest = genesis_stamp() + LOWEST_AFTER_ONE_HIGH;
    for stamp in [genesis_stamp() + 21, genesis_stamp() + 1_060, lowest - 1] {
        let (mut s, _) = chain_stamped(&ONE_HIGH, clock);
        let b = stamped(&mut s, stamp, 197_105);
        assert_rejected_and_unchanged(&mut s, &b, &format!("stamp {stamp}"), is_far_below_the_highest(lowest));
    }
    let (mut s, _) = chain_stamped(&ONE_HIGH, clock);
    let b = stamped(&mut s, lowest, 197_105);
    s.apply_block(&b).expect("the lowest stamp allowed");
}

/// **The same on a branch, by both doors of a branch** (the reorg of whole blocks, and the headers alone as sync hands them over). The node's
/// own blocks above the fork are stamped far higher, so a rule that read the chain being replaced would refuse the lowest legal stamp.
#[test]
fn a_stamp_far_below_the_highest_parent_is_refused_on_a_branch() {
    let clock = genesis_stamp() + LATE;
    let lowest = genesis_stamp() + LOWEST_AFTER_ONE_HIGH;
    let fork = 2;
    for (stamp, legal) in [(lowest - 1, false), (lowest, true)] {
        let (mut y, shared) = chain_stamped(&ONE_HIGH, clock);
        let (mut x, _) = chain_stamped(&ONE_HIGH[..fork as usize], clock);
        for h in (fork + 1)..=4 {
            let b = stamped(&mut x, genesis_stamp() + OTHER_CHAIN + 10 * h, 198_000 + h);
            x.apply_block(&b).expect("the node's own block above the fork");
        }
        let mut branch = shared[fork as usize..].to_vec();
        branch.push(stamped(&mut y, stamp, 197_105));
        let headers: Vec<_> = branch.iter().map(|b| b.header.clone()).collect();
        let by_headers = x.authenticate_branch_headers(fork, &headers);
        let before = fingerprint(&x);
        let by_blocks = reorg_in_tests(&mut x, fork, &branch);
        if legal {
            assert_eq!(by_headers.expect("the headers of a legal branch").len(), branch.len());
            by_blocks.expect("the lowest stamp allowed");
            assert_eq!(x.tip_height().unwrap(), Some(5));
        } else {
            let refused = is_far_below_the_highest(lowest);
            assert!(by_headers.as_ref().is_err_and(&refused), "{:?}", by_headers.err());
            assert!(by_blocks.as_ref().is_err_and(&refused), "{:?}", by_blocks.err());
            assert_eq!(fingerprint(&x), before, "a refused branch must change nothing");
        }
    }
}

/// **A template is always minable.** A machine whose clock went back after it took a block at the limit is handed the lowest legal stamp, not
/// its clock; a machine whose clock did not go back is handed its clock, which is never too low: this is why the rule's figure is the
/// future time limit.
#[test]
fn a_template_is_never_stamped_too_far_below_the_highest_parent() {
    let clock = genesis_stamp() + LATE;
    let ftl = rules().consensus_constants(1).future_time_limit_seconds();
    let (mut s, _) = chain_stamped(&[10, 20, LATE + ftl], clock);
    for (now, want) in [(clock - 100, clock), (clock - 1, clock), (clock, clock), (clock + 7, clock + 7)] {
        let mut b = build(&mut s, Build::new(Vec::new(), 197_204));
        let coinbase = CoinbaseOutput::new(small(77), tag(77)).unwrap();
        let preview = s.preview_block(&coinbase, &[], 1_000).expect("a preview");
        let stamp = s.template_header(&preview, now).expect("a template").timestamp;
        assert_eq!(stamp.as_u64(), want, "a clock {} s before the one that took the parents", clock.saturating_sub(now));
        b.header.timestamp = stamp;
        mine(&mut b.header, false);
        let parent = s.tip().unwrap().unwrap();
        s.authenticate_header_on(&b.header, parent.height, parent.hash, parent.height, &BranchSoFar::default())
            .unwrap_or_else(|e| panic!("the template at {now} is refused: {e:?}"));
    }
}
