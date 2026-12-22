// Copyright 2026. The AggoraCoin Project
//
// Story 4.4 (D-202): **checkpoint retirement by rule**, `R = min(R_a, R_b)` (`docs/security/launch-security.md` Part A). Two layers:
//
//  * the PURE rule (`retirement::compute`) over synthetic header sequences, at the epoch length 10 that localnet uses, so the 13th
//    smallest of 24, the 24-epoch floor, the one-way latch and a branch's own `R` are exact;
//  * the STATE: a real localnet chain (difficulty 1, so `E_k = 1` and `H = 1` graduates it) driven through `receive_checkpoint` and
//    `choose_fork`: a checkpoint received after `R` is advisory (warned, never held), one held before `R` still refuses, and the
//    operator's opt-in keeps enforcing.
//
// Nothing here needs a network: every property is a pure function of header fields (A.2).
use super::*;

// Story 23.5: a founder key is hybrid; `TestKey` has the shape the Ed25519 `SigningKey` had.
use crate::chain_storage::authority_sig::test_keys::TestKey as SigningKey;

use super::super::retirement::{self, Retirement};
use crate::consensus::checkpoints::{
    checkpoint_digest,
    receive_checkpoint,
    Checkpoint,
    CheckpointOutcome,
    CheckpointPolicy,
    CheckpointSignature,
};

const P: u64 = 10; // localnet's blocks per epoch
const H: u64 = 100;

/// Accumulated difficulty `A(h)` of a chain whose every block in epoch `k` has difficulty `means[k]` (epochs beyond the list repeat the
/// last), for heights `0..=tip`.
fn acc_of(means: &[u128], tip: u64) -> Vec<u128> {
    let mut a = Vec::new();
    let mut sum = 0u128;
    for h in 0..=tip {
        sum += means[((h / P) as usize).min(means.len() - 1)];
        a.push(sum);
    }
    a
}

fn run(acc: &[u128], generated: &[u128], tip: u64) -> Retirement {
    retirement::compute(
        P,
        H,
        tip,
        |h| Ok(acc.get(h as usize).copied()),
        |h| Ok(generated.get(h as usize).copied()),
    )
    .unwrap()
}

fn no_emission(tip: u64) -> Vec<u128> {
    vec![0; tip as usize + 1]
}

/// Epochs `0..24` where the first `n_high` are at `H` and the rest below it, then `tail` epochs more at `tail_mean`.
fn epochs(n_high: usize, tail: usize, tail_mean: u128) -> Vec<u128> {
    let mut m: Vec<u128> = (0..24).map(|i| if i < n_high { u128::from(H) } else { u128::from(H) - 1 }).collect();
    m.extend(std::iter::repeat(tail_mean).take(tail));
    m
}

#[test]
fn story_4_4_below_h_and_below_the_deadline_nothing_retires() {
    let tip = 50 * P;
    let r = run(&acc_of(&epochs(0, 26, u128::from(H) - 1), tip), &no_emission(tip), tip);
    assert_eq!(r, Retirement { r_a: None, r_b: None });
    assert_eq!(r.height(), None);
}

/// A.1: the UPPER median is the 13th smallest of 24, so 12 epochs at or above `H` graduate and 11 do not (D-29: blocking takes 13 below).
#[test]
fn story_4_4_twelve_of_twenty_four_at_or_above_h_graduates_and_eleven_does_not() {
    let tip = 24 * P;
    // 12 epochs below H and 12 at or above: sorted ascending the 13th smallest (index 12) is the first of the high ones.
    let mut means = vec![u128::from(H) - 1; 12];
    means.extend(vec![u128::from(H); 12]);
    assert_eq!(run(&acc_of(&means, tip), &no_emission(tip), tip).r_a, Some(24 * P), "12 at or above: graduates");
    // 11 at or above and 13 below: the 13th smallest is still below.
    let mut means = vec![u128::from(H) - 1; 13];
    means.extend(vec![u128::from(H); 11]);
    assert_eq!(run(&acc_of(&means, tip), &no_emission(tip), tip).r_a, None, "11 at or above: does not");
}

/// Nothing before 24 epochs, and `R_a` reads headers only up to `h - 1`: boundary 240 is decidable from tip 239, not from 238.
#[test]
fn story_4_4_nothing_before_24_epochs_and_the_boundary_reads_only_the_headers_below_it() {
    let means = [u128::from(H) * 10];
    let acc = acc_of(&means, 400);
    assert_eq!(run(&acc, &no_emission(400), 238).r_a, None, "23 epochs complete: too early");
    assert_eq!(run(&acc, &no_emission(400), 239).r_a, Some(240), "24 complete epochs, from headers up to 239");
    assert_eq!(run(&acc, &no_emission(400), 240).r_a, Some(240), "R, R+1: the same R");
    assert_eq!(run(&acc, &no_emission(400), 400).r_a, Some(240), "later tips never move it (the FIRST boundary)");
}

/// A.4: one-way. `H` reached, then every later epoch collapses below it: `R` has not moved.
#[test]
fn story_4_4_a_hashrate_dip_after_h_does_not_un_retire() {
    let high_then_dead = epochs(24, 30, 1);
    let acc = acc_of(&high_then_dead, 54 * P);
    let at_graduation = run(&acc, &no_emission(54 * P), 24 * P);
    assert_eq!(at_graduation.r_a, Some(24 * P));
    for tip in [24 * P + 1, 30 * P, 40 * P, 54 * P] {
        assert_eq!(run(&acc, &no_emission(54 * P), tip).r_a, Some(24 * P), "tip {tip}");
    }
}

/// A.4: a reorg is not a reversal. Two branches share a prefix; each has its own `R`, from its own headers.
#[test]
fn story_4_4_a_branch_forking_before_r_computes_its_own_r() {
    // Original chain: strong from the start, so R_a = 240.
    let strong = acc_of(&[u128::from(H) * 2], 400);
    assert_eq!(run(&strong, &no_emission(400), 400).r_a, Some(240));
    // A branch that shares the first 100 blocks (10 epochs) then runs below H never graduates, and one that graduates later does so
    // at a later boundary: R is that branch's own.
    let fork = 99usize;
    let join = |tail_mean: u128| -> Vec<u128> {
        let mut a = strong[..=fork].to_vec();
        let mut sum = a[fork];
        for _ in (fork as u64 + 1)..=400 {
            sum += tail_mean;
            a.push(sum);
        }
        a
    };
    let weak_branch = join(1);
    assert_eq!(run(&weak_branch, &no_emission(400), 400).r_a, None, "the branch's own headers never reach H");
    let late_branch = join(u128::from(H) * 2);
    assert_eq!(run(&late_branch, &no_emission(400), 400).r_a, Some(240), "same prefix and tail as the original: the same R");
    // Epochs 0..=9 strong (shared), 10..=23 weak, then strong again: the median needs 12 high of the window, which only exists later.
    let means: Vec<u128> = (0..40).map(|k| if k < 10 || k >= 24 { u128::from(H) * 2 } else { 1 }).collect();
    let acc = acc_of(&means, 40 * P);
    let later = run(&acc, &no_emission(40 * P), 40 * P).r_a.expect("graduates once 12 strong epochs are in the window");
    assert!(later > 24 * P, "a different branch, a different (later) R: {later}");
    assert_eq!(later % P, 0);
}

/// `R_b`: block 7,650,100 at 60 s (Story 1.25; 3,825,050 at 120 s), found by the same replay `reference/phase1-math/tests/emission.rs` pins, and independent of `R_a`.
#[test]
fn story_4_4_r_b_is_block_7_650_100_and_agrees_with_the_replay() {
    let mut generated = vec![0u128];
    for _ in 1..=7_650_110u64 {
        let g = *generated.last().unwrap();
        generated.push(g + phase1_math::block_reward(g));
    }
    let no_acc = vec![0u128; generated.len()];
    let at = |tip: u64| {
        retirement::compute(P, H, tip, |h| Ok(no_acc.get(h as usize).copied()), |h| Ok(generated.get(h as usize).copied())).unwrap()
    };
    assert_eq!(at(7_650_099).r_b, None, "the block before it does not qualify");
    assert_eq!(at(7_650_100).r_b, Some(7_650_100), "R - 0: the block that takes the total to 90% is R");
    assert_eq!(at(7_650_110).r_b, Some(7_650_100), "later tips do not move it");
    assert_eq!(at(7_650_110).height(), Some(7_650_100), "R_a never fired");
    // The predicate and the pinned constant agree (launch-security.md A.1).
    assert!(retirement::r_b_holds(generated[7_650_100]) && !retirement::r_b_holds(generated[7_650_099]));
    assert_eq!(generated[7_650_100], 15_469_608_288_163_943_606, "the figure `emission.rs` pins");
    // `T` itself is the replay's: the first tail block starts at `T` (its reward is the 300 AGC floor at 60 s), and the last main-curve block,
    // still above the floor, ends there (`emission.rs`, `the_main_curve_ends_and_the_tail_begins_exactly_where_computed`).
    let t = tari_transaction_components::consensus::consensus_constants::AGC_MAIN_CURVE_TOTAL;
    assert_eq!(phase1_math::block_reward(t), phase1_math::TAIL_REWARD, "T is where the tail begins");
    let last_main = phase1_math::block_reward(t - 300_000_062_968);
    assert!(last_main > phase1_math::TAIL_REWARD && t - 300_000_062_968 + last_main == t, "the main curve's last block ends at T");
    // R is the minimum of the two.
    let acc = acc_of(&[u128::from(H) * 2], 7_650_110);
    let both = retirement::compute(P, H, 7_650_110, |h| Ok(acc.get(h as usize).copied()), |h| Ok(generated.get(h as usize).copied())).unwrap();
    assert_eq!((both.r_a, both.r_b, both.height()), (Some(240), Some(7_650_100), Some(240)));
}

/// A corrupt index (a missing record at or below the tip) is an error, never "not retired".
#[test]
fn story_4_4_a_missing_record_is_an_error_not_a_quiet_no() {
    let acc = acc_of(&[1], 100);
    let r = retirement::compute(P, H, 100, |h| Ok(acc.get(h as usize).copied()), |_| Ok(None));
    assert!(matches!(r, Err(AgcStateError::CorruptRecord(_))), "{r:?}");
}

// ---- the state ---------------------------------------------------------------------------------------------------

fn signer() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn policy() -> CheckpointPolicy {
    CheckpointPolicy::new(NET, vec![signer().verifying_key().to_bytes()], 1).unwrap()
}

fn signed(height: u64, hash: FixedHash) -> Checkpoint {
    let k = signer();
    Checkpoint {
        height,
        block_hash: hash,
        signatures: vec![CheckpointSignature {
            key: k.verifying_key().to_bytes(),
            signature: k.sign(&checkpoint_digest(NET, &crate::chain_storage::chain_binding::test_genesis(), height, &hash)).to_bytes(),
        }],
    }
}

fn hash_at(x: &AgcChainState<ModelCheck>, h: u64) -> FixedHash {
    FixedHash::from(x.record(h).unwrap().unwrap().hash)
}

/// `common` shared blocks, then the two states diverge: `a_len` blocks on `x` and `b_len` on `y`. `H = 1` on both: localnet's
/// difficulty is 1, so every epoch's mean is 1 and `R_a` fires at the first possible boundary, height 240.
fn graduating(common: u64, a_len: u64, b_len: u64) -> (AgcChainState<ModelCheck>, AgcChainState<ModelCheck>, Vec<AgcBlock>, Vec<AgcBlock>) {
    let (mut x, mut y, _) = two_states_sharing(common);
    x.set_retirement_h(1);
    y.set_retirement_h(1);
    let a = extend(&mut x, a_len, 100_000);
    let b = extend(&mut y, b_len, 200_000);
    (x, y, a, b)
}

#[test]
fn story_4_4_the_index_carries_the_running_difficulty_total() {
    let (mut x, _, _) = two_states_sharing(5);
    extend(&mut x, 3, 100);
    for h in 0..=8u64 {
        let want: u128 = (0..=h).map(|i| u128::from(x.record(i).unwrap().unwrap().target_difficulty)).sum();
        assert_eq!(x.record(h).unwrap().unwrap().accumulated_difficulty, want, "A({h})");
    }
}

#[test]
fn story_4_4_before_r_checkpoints_bind_exactly_as_before() {
    let (mut x, _, _) = two_states_sharing(6);
    x.set_retirement_h(1);
    extend(&mut x, 3, 100); // tip 9: far below 239
    assert_eq!(x.retirement().unwrap(), Retirement::default());
    assert!(!x.checkpoints_retired().unwrap());
    let h8 = hash_at(&x, 8);
    assert_eq!(receive_checkpoint(&x, &policy(), x.rules.checkpoint_store(), &signed(8, h8)).unwrap(), CheckpointOutcome::Accepted);
    assert_eq!(x.rules.checkpoint_store().get(8), Some(h8));
}

/// Determinism (A.2): two states built independently from the identical blocks compute the identical `R`.
#[test]
fn story_4_4_two_independent_states_fed_the_same_blocks_compute_the_same_r() {
    // Every state-level `R` below (240, and 238/239 either side of it) assumes localnet's epoch is the `P` the pure tests use.
    assert_eq!(tari_transaction_components::consensus::consensus_constants::ConsensusConstants::agc_blocks_per_epoch(NET), P);
    let (mut x, mut y, _) = two_states_sharing(238);
    x.set_retirement_h(1);
    y.set_retirement_h(1);
    assert_eq!(x.retirement().unwrap().r_a, None, "tip 238: only 23 epochs are complete");
    let more = extend(&mut x, 2, 300);
    for b in &more {
        y.apply_block(b).unwrap();
    }
    assert_eq!(x.tip_height().unwrap(), Some(240));
    assert_eq!(x.retirement().unwrap(), y.retirement().unwrap());
    assert_eq!(x.retirement().unwrap().r_a, Some(240));
}

/// `launch-security.md` Part D: "the height `R` itself, `R - 1` and `R + 1` (binding checkpoints at `R - 1`, none at `R`)". With
/// `R = 240`, a checkpoint received at tip 239 is held and binds; one received at tip 240, and at 241, is advisory and held nowhere.
#[test]
fn story_4_4_a_checkpoint_received_at_r_minus_1_binds_and_one_received_at_r_or_r_plus_1_does_not() {
    let (mut x, _, _) = two_states_sharing(239);
    x.set_retirement_h(1);
    assert_eq!((x.tip_height().unwrap(), x.retirement().unwrap().height()), (Some(239), Some(240)), "R is known at R - 1");
    assert!(!x.checkpoints_retired().unwrap(), "tip R - 1: not retired");
    let h238 = hash_at(&x, 238);
    assert_eq!(receive_checkpoint(&x, &policy(), x.rules.checkpoint_store(), &signed(238, h238)).unwrap(), CheckpointOutcome::Accepted);
    assert_eq!(x.rules.checkpoint_store().get(238), Some(h238), "received at R - 1: held, binding");
    extend(&mut x, 1, 400);
    assert!(x.checkpoints_retired().unwrap(), "tip R: retired");
    let h239 = hash_at(&x, 239);
    assert_eq!(
        receive_checkpoint(&x, &policy(), x.rules.checkpoint_store(), &signed(239, h239)).unwrap(),
        CheckpointOutcome::Advisory { agrees_with_followed_chain: true }
    );
    assert_eq!(x.rules.checkpoint_store().get(239), None, "received at R: advisory, held nowhere");
    extend(&mut x, 1, 500);
    let h240 = hash_at(&x, 240);
    assert_eq!(
        receive_checkpoint(&x, &policy(), x.rules.checkpoint_store(), &signed(240, h240)).unwrap(),
        CheckpointOutcome::Advisory { agrees_with_followed_chain: true }
    );
    assert_eq!(x.rules.checkpoint_store().get(240), None, "received at R + 1: advisory, held nowhere");
    assert_eq!(x.rules.checkpoint_store().get(238), Some(h238), "the one held at R - 1 is still held");
}

/// After `R` a new checkpoint is advisory: warned about, never held, never binding. With the operator's opt-in it is held and binds.
#[test]
fn story_4_4_after_r_a_new_checkpoint_is_advisory_unless_the_operator_opts_in() {
    let (mut x, _, a, _) = graduating(241, 3, 0);
    assert_eq!(a.len(), 3);
    assert!(x.checkpoints_retired().unwrap(), "R = 240 <= tip 244");
    let h243 = hash_at(&x, 243);
    let store = x.rules.checkpoint_store();
    // It agrees with the chain: advisory, true.
    assert_eq!(
        receive_checkpoint(&x, &policy(), store, &signed(243, h243)).unwrap(),
        CheckpointOutcome::Advisory { agrees_with_followed_chain: true }
    );
    // It names a block the node does not follow: advisory, false (and the node keeps its chain).
    let other = FixedHash::from([9u8; 32]);
    assert_eq!(
        receive_checkpoint(&x, &policy(), store, &signed(243, other)).unwrap(),
        CheckpointOutcome::Advisory { agrees_with_followed_chain: false }
    );
    assert_eq!(store.get(243), None, "an advisory checkpoint is never held");
    assert!(store.is_empty());
    // The opt-in: the same checkpoint is now held (and would bind).
    x.set_enforce_retired_checkpoints(true);
    let store = x.rules.checkpoint_store();
    assert_eq!(receive_checkpoint(&x, &policy(), store, &signed(243, h243)).unwrap(), CheckpointOutcome::Accepted);
    assert_eq!(store.get(243), Some(h243));
}

/// A checkpoint HELD before `R` keeps refusing the reorg it named, after `R`; a post-`R` checkpoint never refuses anything with the
/// flag off, and refuses with it on.
#[test]
fn story_4_4_a_checkpoint_held_before_r_still_refuses_after_r_and_a_post_r_one_is_only_advisory() {
    // Common prefix 232; x runs 232 -> 238 and y forks to 232 -> 244 (heavier). R = 240 on both, reached only past the fork.
    let (mut x, _y, a, b) = graduating(232, 6, 12);
    assert_eq!((x.tip_height().unwrap(), x.checkpoints_retired().unwrap()), (Some(238), false));
    // Held while the chain is below R: block 234 (on x's chain, above the fork at 232).
    let h234 = hash_at(&x, 234);
    assert_eq!(receive_checkpoint(&x, &policy(), x.rules.checkpoint_store(), &signed(234, h234)).unwrap(), CheckpointOutcome::Accepted);
    // The chain grows past R (240).
    let more = extend(&mut x, 4, 300_000); // tip 242
    assert!(x.checkpoints_retired().unwrap());
    let _ = (&a, &more);
    let pre = fingerprint(&x);
    // y's 12 blocks from 233..=244 outweigh x's 233..=242 (10), but the checkpoint HELD before R still refuses.
    let e = x.choose_fork(232, &b).expect_err("a checkpoint held before R still binds the history it named");
    assert!(matches!(e, AgcStateError::CheckpointRefused { height: 234, .. }), "{e:?}");
    assert_eq!(fingerprint(&x), pre, "nothing was written");
    // Re-received after R, the checkpoint held before R is reported as held, never as advisory.
    assert_eq!(receive_checkpoint(&x, &policy(), x.rules.checkpoint_store(), &signed(234, h234)).unwrap(), CheckpointOutcome::AlreadyHeld);
    // A NEW checkpoint (block 240, after R) is advisory and does not add a refusal at its own height.
    let h240 = hash_at(&x, 240);
    assert_eq!(
        receive_checkpoint(&x, &policy(), x.rules.checkpoint_store(), &signed(240, h240)).unwrap(),
        CheckpointOutcome::Advisory { agrees_with_followed_chain: true }
    );
    assert_eq!(x.rules.checkpoint_store().get(240), None);
}

/// With the checkpoint's own block above the fork, only a post-`R` checkpoint stands in the way: advisory with the flag off (the
/// heavier branch is followed), refusing with it on.
#[test]
fn story_4_4_a_post_r_checkpoint_refuses_a_reorg_only_with_the_enforcement_flag() {
    let (mut off, _y, _a, b) = graduating(240, 3, 6);
    let mut on = {
        let (mut x, _, _) = two_states_sharing(240);
        x.set_retirement_h(1);
        extend(&mut x, 3, 100_000);
        x
    };
    on.set_enforce_retired_checkpoints(true);
    for x in [&off, &on] {
        assert!(x.checkpoints_retired().unwrap());
    }
    let (h242_off, h242_on) = (hash_at(&off, 242), hash_at(&on, 242));
    assert_eq!(
        receive_checkpoint(&off, &policy(), off.rules.checkpoint_store(), &signed(242, h242_off)).unwrap(),
        CheckpointOutcome::Advisory { agrees_with_followed_chain: true }
    );
    assert_eq!(receive_checkpoint(&on, &policy(), on.rules.checkpoint_store(), &signed(242, h242_on)).unwrap(), CheckpointOutcome::Accepted);
    // Flag off: nothing held, so the heavier fork (6 blocks against 3) is chosen.
    let choice = off.choose_fork(240, &b).expect("an advisory checkpoint binds nothing");
    off.reorg(&b, choice).unwrap();
    assert_eq!(off.tip_height().unwrap(), Some(246));
    // Flag on: the checkpoint is held, and the same reorg is refused.
    let e = on.choose_fork(240, &b).expect_err("enforced by the operator's opt-in");
    assert!(matches!(e, AgcStateError::CheckpointRefused { height: 242, .. }), "{e:?}");
}
