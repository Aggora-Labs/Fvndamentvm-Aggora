// Copyright 2026. The AggoraCoin Project
//
// Story 18.13 (D-828, D-827 R12): **a stuck node says so.** Item 1: a split past the rewind cap is reported stuck at a constant difficulty too (DW-1095), by a
// like-for-like comparison that changes only what the node SAYS. Item 2: a verifier fault met applying a block moves the ONE report-only counter (DW-1053) and the
// block is not bad-listed. (Item 3, the critical tasks, is in `applications/agc_node/src/critical_tasks.rs`.)
//   cd node && cargo test --release --no-default-features -p tari_core --lib story_18_13 -- --test-threads=1
use std::sync::{Arc, Mutex};

use super::*;
use crate::validation::payment::{note_verifier_fault, verifier_fault_count, PaymentTransaction};

/// Two states sharing six blocks, each then extended by `own` and `other` blocks at the test network's constant difficulty.
fn past_the_cap(own: u64, other: u64) -> (AgcChainState<ModelCheck>, Vec<AgcBlock>) {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, own, 100_000);
    let branch = extend(&mut y, other, 200_000);
    (x, branch)
}

/// S1 and S3. The recorded case of Story 16.17 (`partition_past_cap`): the losing side is as long as the winner and both are past the cap.
#[test]
fn a_split_past_the_cap_at_constant_difficulty_reports_stuck() {
    let n = MAX_BRANCH_LEN + 2;
    let (mut x, branch) = past_the_cap(n, n);

    // S3: a wrong proof of work inside the prefix, or a branch that does not chain, is never reported.
    let mut bad_pow = branch.clone();
    bad_pow[2].header.pow = monero_pow_for(&rules(), bad_pow[2].header.height, FixedHash::from([7u8; 32]), &seed_for_height(1), None);
    x.choose_fork(6, &bad_pow).expect_err("refused");
    assert!(x.stuck().is_none(), "no proof of work, no report (D-82)");
    let junk: Vec<AgcBlock> = std::iter::repeat(branch[0].clone()).take(branch.len()).collect();
    x.choose_fork(6, &junk).expect_err("refused");
    assert!(x.stuck().is_none(), "a branch that does not chain is not reported");

    // S1: authenticated, past the cap, the node's own side as long: the node says so.
    let tip_before = x.tip().unwrap();
    x.choose_fork(6, &branch).expect_err("a branch this node cannot follow is still refused");
    let report = x.stuck().expect("the like-for-like prefix is as heavy as this node's own blocks: reported");
    assert_eq!((report.fork_height, report.branch_len, report.refusals), (6, n, 1));
    assert_eq!(report.branch_tip_height, 6 + MAX_BRANCH_LEN, "only the authenticated prefix is compared");
    assert!(matches!(x.health(), StateHealth::Stuck(_)), "the health read says stuck");
    assert_eq!(x.tip().unwrap(), tip_before, "a report decides no fork: the node stays where it was");
}

/// Vikram's finding V18.13-1: a report raised by the like-for-like rule must outlive the node's own next block (and a restart), or `--repair-agc-state` refuses
/// NOT STUCK a minute later. The clearing bar (`clear_stuck_if_reached`) is the report's `branch_work`, which is the PREFIX's work.
#[test]
fn a_like_for_like_report_survives_the_nodes_own_next_block() {
    let n = MAX_BRANCH_LEN + 2;
    let (mut x, branch) = past_the_cap(n, n);
    x.choose_fork(6, &branch).expect_err("refused");
    assert!(x.stuck().is_some(), "reported");
    x.clear_stuck_if_reached(); // what a restart does with a restored note
    assert!(x.stuck().is_some(), "still stuck after a restart's clearing check");
    extend(&mut x, 1, 300_000); // the node's own next block, which runs the same check
    assert!(x.stuck().is_some(), "still stuck after the node's own next block");
}

/// S2: the like-for-like span is HEAVIER on this node's side, so nothing is reported.
#[test]
fn a_split_past_the_cap_with_a_lighter_prefix_is_not_reported() {
    let n = MAX_BRANCH_LEN + 2;
    let (mut x, branch) = past_the_cap(n, n);
    for h in 7..=(6 + MAX_BRANCH_LEN) {
        let mut record = x.require_record(h).unwrap();
        record.target_difficulty += 1;
        x.write_record(h, &record).unwrap();
    }
    x.commit_unaligned_for_fixture().unwrap();
    x.choose_fork(6, &branch).expect_err("refused");
    assert!(x.stuck().is_none(), "the branch prefix is lighter than the same number of this node's blocks");
    assert!(matches!(x.health(), StateHealth::Healthy));
}

/// S4 and S5: a split exactly at the cap follows (no report); the old rule's real-difficulty case is reported as before.
#[test]
fn a_split_at_the_cap_follows_and_the_old_rule_still_reports() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100);
    let heavier = extend(&mut y, 4, 200);
    x.set_max_rewind_depth(3);
    x.choose_fork(6, &heavier).expect("exactly at the cap is a reorg");
    assert!(x.stuck().is_none(), "S4: no report");

    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 4, 100);
    let deeper = extend(&mut y, 5, 200);
    x.set_max_rewind_depth(3);
    assert!(matches!(x.choose_fork(6, &deeper), Err(AgcStateError::RewindTooDeep { .. })));
    let report = x.stuck().expect("S5: reported by the old rule");
    assert_eq!((report.branch_len, report.branch_work, report.refusals), (5, 5, 1));
    assert!(report.reason.contains("deeper than MAX_REWIND_DEPTH"), "{}", report.reason);
}

fn state_with_faulting(on: Arc<Mutex<Option<Vec<u8>>>>, workers: Option<usize>) -> AgcChainState<PaymentValidator> {
    let mut v = PaymentValidator::faulting_on(on);
    if let Some(w) = workers {
        v = v.with_forced_workers(w);
    }
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), v, randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    extend(&mut s, 3, 10);
    s
}

fn honest_one<V: PaymentCheck>(s: &AgcChainState<V>, n: u64) -> PaymentTransaction {
    let height = s.tip_height().unwrap().unwrap() + 1;
    PaymentTransaction { epoch: phase1_math::epoch_at_height_in(height, EPOCH_LEN), ..payment(n, root_now(s)) }.sealed_standin()
}

/// V1: a fault met applying a block (inline, and by the parallel path's worker-died verdict) moves the counter once per verdict; the block is not listed and
/// the tip is unchanged. V2: an invalid proof (the sender's fault) does not move it. V3: an `Internal` of the node's own does not.
#[test]
fn a_verifier_fault_met_applying_a_block_raises_verifier_fault_and_is_not_bad_listed() {
    let on = Arc::new(Mutex::new(None));
    let mut s = state_with_faulting(on.clone(), None);
    let ones: Vec<PaymentTransaction> = (1..=3).map(|n| honest_one(&s, n)).collect();
    *on.lock().unwrap() = Some(ones[1].proof.clone());
    let b = build(&mut s, Build::unchecked(ones.clone(), 30));
    let bytes = b.to_bytes().unwrap();
    let tip = s.tip().unwrap();
    let before = verifier_fault_count();
    let e = s.apply_block_bytes(&bytes).expect_err("the verifier faulted on position 1");
    assert!(matches!(&e, AgcStateError::Payment { reason: RejectReason::VerifierUnavailable(_), .. }), "{e:?}");
    assert_eq!(verifier_fault_count(), before + 1, "V1: the fault is counted where it is made");
    assert_eq!(s.bad_blocks().len(), 0, "V1: never listed");
    assert_eq!(s.tip().unwrap(), tip, "V1: the tip is unchanged");

    // V2: a bad proof is the sender's fault.
    *on.lock().unwrap() = None;
    let mut bad = ones.clone();
    bad[1].proof[256 + 31] ^= 1;
    let b = build(&mut s, Build::unchecked(bad, 31));
    let before = verifier_fault_count();
    let e = s.apply_block_bytes(&b.to_bytes().unwrap()).expect_err("a bad proof");
    assert!(matches!(&e, AgcStateError::Payment { reason: RejectReason::ProofVerificationFailed, .. }), "{e:?}");
    assert_eq!(verifier_fault_count(), before, "V2: an invalid proof does not move the counter");
    assert_eq!(s.bad_blocks().len(), 1, "the invalid block is listed");

    // V3: Internal.
    let before = verifier_fault_count();
    note_verifier_fault(&RejectReason::Internal("disk".into()));
    assert_eq!(verifier_fault_count(), before, "V3");
}

/// The worker-died verdict (the parallel path) is counted too.
#[test]
fn a_worker_that_dies_applying_a_block_is_counted_as_a_verifier_fault() {
    let on = Arc::new(Mutex::new(None));
    let mut s = {
        let v = PaymentValidator::panicking(on.clone()).with_forced_workers(4);
        let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), v, randomx()).expect("open");
        s.apply_genesis().expect("genesis");
        extend(&mut s, 3, 10);
        s
    };
    let ones: Vec<PaymentTransaction> = (1..=8).map(|n| honest_one(&s, n)).collect();
    *on.lock().unwrap() = Some(ones[5].proof.clone());
    let b = build(&mut s, Build::unchecked(ones, 40));
    let before = verifier_fault_count();
    let e = s.apply_block_bytes(&b.to_bytes().unwrap()).expect_err("never completed");
    assert!(matches!(&e, AgcStateError::Payment { reason: RejectReason::VerifierUnavailable(_), .. }), "{e:?}");
    assert_eq!(verifier_fault_count(), before + 1);
    assert_eq!(s.bad_blocks().len(), 0);
}

/// A WHOLE branch (not truncated) that is lighter, refused by `cannot_follow`, is never reported, whatever the like-for-like rule says of truncated ones.
#[test]
fn a_whole_lighter_branch_refused_for_depth_is_not_reported() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 6, 100);
    let lighter = extend(&mut y, 3, 200);
    assert!(lighter.len() as u64 <= MAX_BRANCH_LEN);
    x.set_max_rewind_depth(3);
    assert!(matches!(x.choose_fork(6, &lighter), Err(AgcStateError::RewindTooDeep { .. })));
    assert!(x.stuck().is_none());
    assert!(matches!(x.health(), StateHealth::Healthy));
}

/// The like-for-like boundary: a tie reports (S1 above); this node's span ONE UNIT heavier than the prefix does not.
#[test]
fn a_prefix_one_unit_lighter_over_the_like_for_like_span_is_not_reported() {
    let n = MAX_BRANCH_LEN + 2;
    let (mut x, branch) = past_the_cap(n, n);
    let mut record = x.require_record(7).unwrap();
    record.target_difficulty += 1;
    x.write_record(7, &record).unwrap();
    x.commit_unaligned_for_fixture().unwrap();
    x.choose_fork(6, &branch).expect_err("refused");
    assert!(x.stuck().is_none(), "one unit lighter is not reported");
}

/// The report a sync makes from headers alone, told that the peer's chain goes on. "It goes on" is the peer's word, so the prefix
/// must be as heavy as this node's blocks above the fork AND as its newest: old history that was mined easier proves nothing.
#[test]
fn a_report_from_headers_needs_the_prefix_to_reach_this_nodes_newest_blocks_too() {
    let n = MAX_BRANCH_LEN + 2;
    let (mut x, branch) = past_the_cap(n, n);
    let headers: Vec<Vec<u8>> = branch[..MAX_BRANCH_LEN as usize].iter().map(|b| borsh::to_vec(&b.header).unwrap()).collect();

    // The whole of a branch this long is lighter than all of this node's blocks above the fork: nothing to say.
    x.report_unfollowable_headers(6, &headers, false).expect("weighed");
    assert!(x.stuck().is_none(), "a whole lighter branch is not reported");

    // This node's newest block is one unit harder than the prefix's span of the same length just above the fork.
    let tip = x.tip().unwrap().expect("a tip").height;
    let honest = x.require_record(tip).unwrap();
    let mut harder = x.require_record(tip).unwrap();
    harder.target_difficulty += 1;
    x.write_record(tip, &harder).unwrap();
    x.commit_unaligned_for_fixture().unwrap();
    x.report_unfollowable_headers(6, &headers, true).expect("weighed");
    assert!(x.stuck().is_none(), "lighter than the newest blocks: not reported");

    x.write_record(tip, &honest).unwrap();
    x.commit_unaligned_for_fixture().unwrap();
    x.report_unfollowable_headers(6, &headers, true).expect("weighed");
    let report = x.stuck().expect("as heavy as both spans: reported");
    assert_eq!((report.fork_height, report.branch_len, report.branch_tip_height), (6, MAX_BRANCH_LEN + 1, 6 + MAX_BRANCH_LEN));
    x.clear_stuck_if_reached();
    assert!(x.stuck().is_some(), "a report on a cut branch is not cleared by reaching the prefix's work");
}
