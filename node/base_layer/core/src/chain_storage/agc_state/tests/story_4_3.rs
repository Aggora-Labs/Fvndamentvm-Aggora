// Copyright 2026. The AggoraCoin Project
//
// Story 4.3 (D-200 WIRING): **the founder-checkpoint predicate, called from `AgcChainState::choose_fork`.** `evaluate_reorg` was built
// and unit-tested in Story 2.12; these tests drive the live reorg door itself (`choose_fork`, `reorg_or_restore`), which both the
// block-add and the header-sync routes reach. Localnet difficulty is 1, so a branch's work is its length.
//
// Every refusal here is asserted to have written nothing (I-8: a checkpoint only chooses between branches).
use super::*;
// Story 23.5: a founder key is hybrid; `TestKey` has the shape the Ed25519 `SigningKey` had.
use crate::chain_storage::authority_sig::test_keys::TestKey as SigningKey;

use crate::consensus::checkpoints::{
    checkpoint_digest,
    evaluate_reorg,
    receive_checkpoint,
    work_parity_honours,
    Checkpoint,
    CheckpointError,
    CheckpointOutcome,
    CheckpointPolicy,
    CheckpointSignature,
    CheckpointStore,
    ReorgVerdict,
};

fn signed(height: u64, hash: FixedHash) -> Checkpoint {
    let k = SigningKey::from_bytes(&[7u8; 32]);
    Checkpoint {
        height,
        block_hash: hash,
        signatures: vec![CheckpointSignature {
            key: k.verifying_key().to_bytes(),
            signature: k.sign(&checkpoint_digest(NET, &crate::chain_storage::chain_binding::test_genesis(), height, &hash)).to_bytes(),
        }],
    }
}

/// The chain index's hash at `h`.
fn hash_at(x: &AgcChainState<ModelCheck>, h: u64) -> FixedHash {
    FixedHash::from(x.record(h).unwrap().unwrap().hash)
}

/// Hold a checkpoint on the block `x` follows at `height` (as a verified checkpoint would be held).
fn hold(x: &AgcChainState<ModelCheck>, height: u64) {
    x.rules.checkpoint_store().insert(height, hash_at(x, height));
}

fn refused_by_checkpoint(e: &AgcStateError, height: u64) -> bool {
    matches!(e, AgcStateError::CheckpointRefused { height: h, .. } if *h == height)
}

/// (c) A checkpoint at or above the lowest new block, on the followed chain, refuses the reorg whatever its work.
#[test]
fn story_4_3_a_checkpoint_at_or_above_the_lowest_new_block_refuses_the_reorg_through_choose_fork_and_reorg_or_restore() {
    let (mut x, a, b, _) = forked(3, 4); // x: 7,8,9 ; y's branch: 7..=10 (strictly more work)
    // Without a checkpoint the heavier branch is chosen.
    assert!(x.choose_fork(6, &b).is_ok());
    hold(&x, 8);
    let pre = fingerprint(&x);
    let e = x.choose_fork(6, &b).expect_err("the checkpointed block would be unwound");
    assert!(refused_by_checkpoint(&e, 8), "{e:?}");
    assert_eq!(e.disposition(), Disposition::RefusesRewindOrReorg);
    assert_eq!(fingerprint(&x), pre, "nothing was written");
    // The same through the door the sync and block-add routes use.
    match x.reorg_or_restore(6, &b, &a).unwrap() {
        ReorgOutcome::Refused { cause, restored: false } => assert!(refused_by_checkpoint(&cause, 8), "{cause:?}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(fingerprint(&x), pre);
    // The "at" of "at or above": a fork point of 7 makes block 8, the checkpointed block, the lowest new block.
    let (mut x, a, _, _) = forked(3, 4);
    hold(&x, 8);
    let mut y = started(ModelCheck::default());
    for blk in x_common(7) {
        y.apply_block(&blk).unwrap();
    }
    let from7 = extend(&mut y, 3, 300); // 8,9,10: heavier than x's 8,9
    let pre = fingerprint(&x);
    match x.reorg_or_restore(7, &from7, &a[1..]).unwrap() {
        ReorgOutcome::Refused { cause, restored: false } => assert!(refused_by_checkpoint(&cause, 8), "{cause:?}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(fingerprint(&x), pre, "nothing was written");
}

/// The followed chain's blocks 1..=`upto`, rebuilt deterministically from a twin that shares them: the common 6 of
/// `two_states_sharing(6)` plus `extend(.., 100)`'s blocks, which is how every caller's followed chain was built (`forked` included).
fn x_common(upto: u64) -> Vec<AgcBlock> {
    let (_, mut twin, blocks) = two_states_sharing(6);
    let a = extend(&mut twin, upto - 6, 100);
    blocks.into_iter().chain(a).collect()
}

/// (d) A checkpoint on a fork the node never adopted (not the followed block at its height) binds nothing.
#[test]
fn story_4_3_a_checkpoint_on_a_branch_the_node_does_not_follow_refuses_nothing() {
    let (mut x, _a, b, _) = forked(3, 4);
    x.rules.checkpoint_store().insert(8, b[1].header.hash_for_network(NET)); // y's block 8, not x's
    let pre = fingerprint(&x);
    let choice = x.choose_fork(6, &b).expect("an off-chain checkpoint is never finality for the followed chain");
    assert_eq!((choice.fork_height(), choice.replaced_work(), choice.replacing_work()), (6, 3, 4));
    assert_eq!(fingerprint(&x), pre);
    x.reorg(&b, choice).expect("the reorg runs");
    assert_eq!(x.tip_height().unwrap(), Some(10));
}

/// (e) A reorg forking after the latest checkpoint follows normal fork choice, unchanged (the I/O matrix's second row), including
/// being refused as `NotHeavier` when it is not stronger.
#[test]
fn story_4_3_a_reorg_forking_after_the_checkpoint_follows_normal_fork_choice() {
    let (mut x, _, _) = two_states_sharing(6);
    let a = extend(&mut x, 3, 100); // 7,8,9
    hold(&x, 7);
    let pre = fingerprint(&x);
    // Fork at 8 (lowest new block 9): above the checkpoint at 7. Equal work: the comparer's own NotHeavier, not the checkpoint's.
    let mut y8 = started(ModelCheck::default());
    for blk in x_common(7) {
        y8.apply_block(&blk).unwrap();
    }
    y8.apply_block(&a[1]).unwrap();
    let equal = extend(&mut y8, 1, 400); // 9'
    let e = x.choose_fork(8, &equal).expect_err("equal work above the checkpoint is not stronger");
    assert!(matches!(e, AgcStateError::NotHeavier { .. }), "{e:?}");
    // A stronger one at the same fork point goes through.
    let mut longer = equal.clone();
    longer.push(build(&mut y8, Build::new(Vec::new(), 401)));
    y8.apply_block(longer.last().unwrap()).unwrap();
    let old = a[2..].to_vec();
    match x.reorg_or_restore(8, &longer, &old).unwrap() {
        ReorgOutcome::Switched(applied) => assert_eq!(applied.len(), 2),
        other => panic!("{other:?}"),
    }
    assert_ne!(fingerprint(&x), pre);
    assert_eq!(x.tip_height().unwrap(), Some(10));
}

/// The boundary between (c) and (e): a fork point AT the checkpoint's height keeps the checkpointed block (it is the common
/// ancestor), so the reorg unwinds nothing the checkpoint names and normal fork choice applies (finality-only, D-42).
#[test]
fn story_4_3_a_fork_point_at_the_checkpoint_height_unwinds_nothing_and_follows_normal_fork_choice() {
    let (mut x, _, _) = two_states_sharing(6);
    let a = extend(&mut x, 3, 100); // 7,8,9
    hold(&x, 7);
    let at7 = hash_at(&x, 7);
    let mut y = started(ModelCheck::default());
    for blk in x_common(7) {
        y.apply_block(&blk).unwrap();
    }
    let from7 = extend(&mut y, 3, 300); // 8',9',10': heavier than x's 8,9
    match x.reorg_or_restore(7, &from7, &a[1..]).unwrap() {
        ReorgOutcome::Switched(applied) => assert_eq!(applied.len(), 3),
        other => panic!("{other:?}"),
    }
    assert_eq!(x.tip_height().unwrap(), Some(10));
    assert_eq!(hash_at(&x, 7), at7, "the checkpointed block is still followed");
}

/// (a) The verdict tracks the fork's TOTAL work since the fork point as the fork grows block by block: refused while the named
/// (followed) branch still carries at least half of it, and the longer fork wins once it carries more than twice. There is no snapshot
/// at "the first block that crosses the tip" (R-1), and no window where growing honest work is penalised.
#[test]
fn story_4_3_the_verdict_tracks_the_forks_total_work_as_it_grows() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100); // 7,8,9: three blocks of work
    let b = extend(&mut y, 7, 200); // 7..=13
    hold(&x, 8);
    let pre = fingerprint(&x);
    for n in 4..=6usize {
        // 3 >= half of 4, 5, 6: honoured, so refused (even though the fork is the stronger chain from n = 4).
        let e = x.choose_fork(6, &b[..n]).expect_err("the checkpointed branch still carries half the work");
        assert!(refused_by_checkpoint(&e, 8), "n = {n}: {e:?}");
        assert!(work_parity_honours(3u64.into(), (n as u64).into()));
    }
    assert_eq!(fingerprint(&x), pre);
    // 3 < half of 7: the guard ignores the checkpoint, and normal fork choice (the fork is stronger) applies.
    assert!(!work_parity_honours(3u64.into(), 7u64.into()));
    let choice = x.choose_fork(6, &b).expect("the heaviest chain is followed once the checkpoint's branch is under half the work");
    assert_eq!((choice.replaced_work(), choice.replacing_work()), (3, 7));
    x.reorg(&b, choice).unwrap();
    assert_eq!(x.tip_height().unwrap(), Some(13));
}

/// (b) The JL-3 shape through `choose_fork`: a checkpoint that pins a CHEAP branch (here one block of work against a fork of five,
/// 20%; JL-3's 21,600 blocks at ~0.055% is the same inequality at scale: `ls7_cheap_fork.py`) is ignored and the node follows the heaviest
/// chain, so a coerced key cannot select a cheap branch. Exactly half is honoured.
#[test]
fn story_4_3_a_checkpoint_on_a_cheap_branch_is_ignored_and_exactly_half_is_honoured() {
    // Cheap: one block of work pinned, five on the fork.
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 1, 100);
    let b = extend(&mut y, 5, 200);
    hold(&x, 7);
    let choice = x.choose_fork(6, &b).expect("the cheap branch's checkpoint is ignored");
    assert_eq!((choice.replaced_work(), choice.replacing_work()), (1, 5));
    x.reorg(&b, choice).unwrap();
    assert_eq!(x.tip_height().unwrap(), Some(11));
    // Exactly half: two pinned against four on the fork is honoured.
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 2, 100);
    let b = extend(&mut y, 4, 200);
    hold(&x, 8);
    let pre = fingerprint(&x);
    let e = x.choose_fork(6, &b).expect_err("exactly half the work is honoured");
    assert!(refused_by_checkpoint(&e, 8), "{e:?}");
    assert_eq!(fingerprint(&x), pre);
    // And the predicate itself, directly, on the same state: just under half is ignored.
    let store = x.rules.checkpoint_store();
    let v = evaluate_reorg(&x, store, 7, || Ok(5u64.into())).unwrap();
    assert!(matches!(v, ReorgVerdict::IgnoredByParityGuard { height: 8, .. }), "{v:?}");
}

/// R-4: once the guard lets a reorg through, the held checkpoint names a block that is off the followed chain; a later VERIFIED
/// checkpoint for the block that is on it now must be accepted, not refused as a conflict until restart. A held entry that is still
/// on the chain is never displaced, and neither is a compiled one (`only_a_runtime_entry_can_be_replaced`).
#[test]
fn story_4_3_a_stale_held_checkpoint_gives_way_to_a_verified_one_on_the_new_chain() {
    let policy = CheckpointPolicy::new(NET, vec![SigningKey::from_bytes(&[7u8; 32]).verifying_key().to_bytes()], 1).unwrap();
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100); // 7,8,9
    let b = extend(&mut y, 7, 200); // 7..=13
    let old8 = hash_at(&x, 8);
    assert_eq!(receive_checkpoint(&x, &policy, x.rules.checkpoint_store(), &signed(8, old8)).unwrap(), CheckpointOutcome::Accepted);
    // A checkpoint for a block that is not on the followed chain is ignored (finality-only), whatever is held.
    let new8 = b[1].header.hash_for_network(NET);
    assert_eq!(
        receive_checkpoint(&x, &policy, x.rules.checkpoint_store(), &signed(8, new8)).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::NotOnFollowedChain(new8)),
    );
    // The guard lets the 7-block fork through (3 < half of 7) and the node follows it.
    let choice = x.choose_fork(6, &b).expect("under half the work: the checkpoint is ignored");
    x.reorg(&b, choice).unwrap();
    assert_eq!(hash_at(&x, 8), new8);
    // The held entry names a block that is off the chain now; the verified checkpoint for the block that is on it gives way.
    assert_eq!(x.rules.checkpoint_store().get(8), Some(old8));
    // Re-sending the stale held checkpoint is judged against the chain, as before Story 4.4: it is ignored, never "already held".
    let resent = receive_checkpoint(&x, &policy, x.rules.checkpoint_store(), &signed(8, old8)).unwrap();
    assert!(matches!(resent, CheckpointOutcome::Ignored(_)), "{resent:?}");
    assert_eq!(receive_checkpoint(&x, &policy, x.rules.checkpoint_store(), &signed(8, new8)).unwrap(), CheckpointOutcome::Accepted);
    assert_eq!(x.rules.checkpoint_store().get(8), Some(new8));
}

/// A branch LIGHTER than the followed chain that would unwind a held checkpoint reports `CheckpointRefused`, not `NotHeavier`: the
/// predicate runs before the comparer, and with the candidate as "heaviest" the followed branch carries more than half of it
/// (`CheckpointRefused`'s doc). Pinned because the sync route's classification of the refusal reads this variant (DW-507).
#[test]
fn story_4_3_a_lighter_branch_over_a_held_checkpoint_reports_checkpoint_refused_not_not_heavier() {
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100); // 7,8,9
    let b = extend(&mut y, 2, 200); // 7',8': lighter
    let e = x.choose_fork(6, &b).expect_err("a lighter branch is never followed");
    assert!(matches!(e, AgcStateError::NotHeavier { .. }), "without a checkpoint it is the comparer's refusal: {e:?}");
    hold(&x, 8);
    let pre = fingerprint(&x);
    let e = x.choose_fork(6, &b).expect_err("a lighter branch is never followed");
    assert!(refused_by_checkpoint(&e, 8), "with a checkpoint held the predicate refuses first: {e:?}");
    assert_eq!(fingerprint(&x), pre, "nothing was written");
}

/// R-4's refusal arm, through `receive_checkpoint`: a COMPILED entry whose block has left the followed chain never gives way. The
/// verified checkpoint for the block that is followed now is ignored as `ConflictsWithHeldCheckpoint`, and the store is unchanged.
#[test]
fn story_4_3_a_stale_compiled_checkpoint_never_gives_way() {
    let policy = CheckpointPolicy::new(NET, vec![SigningKey::from_bytes(&[7u8; 32]).verifying_key().to_bytes()], 1).unwrap();
    let (mut x, mut y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100); // 7,8,9
    let b = extend(&mut y, 7, 200); // 7..=13
    let old8 = hash_at(&x, 8);
    let compiled = CheckpointStore::with_compiled(&[(8, x.record(8).unwrap().unwrap().hash)]);
    // The node follows the heavier fork (`x`'s own store holds nothing), so the compiled block 8 is off the followed chain.
    let choice = x.choose_fork(6, &b).unwrap();
    x.reorg(&b, choice).unwrap();
    let new8 = hash_at(&x, 8);
    assert_ne!(new8, old8);
    assert_eq!(
        receive_checkpoint(&x, &policy, &compiled, &signed(8, new8)).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::ConflictsWithHeldCheckpoint(8)),
    );
    assert_eq!(compiled.get(8), Some(old8), "a compiled entry is never replaced");
}

/// ⚠️ SCOPE (and the name says so): this proves `choose_fork` fails closed on an unreadable chain index under a held checkpoint, NOT
/// that the predicate's own `map_err` arm ran. There is
/// no seam that reaches it: every record the predicate reads (`followed_hash_at`, `followed_work_above`) is read first by
/// `validate_branch`/`authenticate_branch`, which refuses with its own `CorruptRecord`/`MissingRecord` before the predicate is called.
/// Fails CLOSED: if the checkpoint predicate cannot read the followed chain (a chain-index record is missing under a held
/// checkpoint), `choose_fork` returns an error and writes nothing. It never reads the failure as "no checkpoint binds".
#[test]
fn story_4_3_an_unreadable_followed_chain_under_a_held_checkpoint_refuses_the_reorg_and_never_fails_open() {
    let (mut x, _a, b, _) = forked(3, 4);
    hold(&x, 8); // on the followed chain, so the predicate reads the followed chain's records
    x.chain.put(&height_key(8), b"garbage").expect("overwrite a chain record with bytes that do not decode, as a corrupt store would");
    // (`fingerprint` itself reads every record, so the check is the tip and a surviving record.)
    let (tip, r7) = (x.tip().unwrap(), x.record(7).unwrap());
    let e = x.choose_fork(6, &b).expect_err("an unreadable followed chain must not let the reorg through");
    assert!(matches!(e, AgcStateError::CorruptRecord(_)), "{e:?}");
    assert_eq!((x.tip().unwrap(), x.record(7).unwrap()), (tip, r7), "nothing was written");
}
