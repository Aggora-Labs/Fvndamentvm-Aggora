// Copyright 2026. The AggoraCoin Project
//
// Story 2.12: **the founder-checkpoint decision, read off the AGC chain index.** `consensus::checkpoints` no longer names the legacy
// backend: it reads a `CheckpointChainView`, which `AgcChainState` implements from its chain records. These are the predicate tests
// over a forked `AgcChainState`; each asserts the state is byte-identical afterwards (I-8: a checkpoint only chooses between branches).
// Nothing here touches `choose_fork`, `agc_selector` or `agc_peer_sync`: which branch a node follows is Story 4.3's (D-18).
// Story 23.5: a founder key is hybrid; `TestKey` has the shape the Ed25519 `SigningKey` had.
use crate::chain_storage::authority_sig::test_keys::TestKey as SigningKey;
use primitive_types::U512;

use super::*;
use crate::consensus::checkpoints::{
    checkpoint_digest,
    evaluate_reorg,
    receive_checkpoint,
    Checkpoint,
    CheckpointChainView,
    CheckpointError,
    CheckpointOutcome,
    CheckpointPolicy,
    CheckpointSignature,
    CheckpointStore,
    ReorgVerdict,
};

fn key() -> SigningKey {
    SigningKey::from_bytes(&[7u8; 32])
}

fn policy() -> CheckpointPolicy {
    CheckpointPolicy::new(NET, vec![key().verifying_key().to_bytes()], 1).expect("policy")
}

fn cp(height: u64, hash: FixedHash) -> Checkpoint {
    Checkpoint {
        height,
        block_hash: hash,
        signatures: vec![CheckpointSignature {
            key: key().verifying_key().to_bytes(),
            signature: key().sign(&checkpoint_digest(NET, &crate::chain_storage::chain_binding::test_genesis(), height, &hash)).to_bytes(),
        }],
    }
}

fn hash_at(x: &AgcChainState<ModelCheck>, h: u64) -> FixedHash {
    FixedHash::from(x.record(h).unwrap().unwrap().hash)
}

/// `x` follows branch A (heights 7..=9 on top of a common 6); returns it and a block hash of branch B at height 7.
fn followed() -> (AgcChainState<ModelCheck>, FixedHash) {
    let (x, _a, b, _) = forked(3, 3);
    let b7 = b[0].header.hash_for_network(NET);
    (x, b7)
}

fn hold(x: &AgcChainState<ModelCheck>, store: &CheckpointStore, height: u64) {
    let out = receive_checkpoint(x, &policy(), store, &cp(height, hash_at(x, height))).expect("read");
    assert_eq!(out, CheckpointOutcome::Accepted);
}

#[test]
fn the_view_reads_the_followed_chain_only() {
    let (x, b7) = followed();
    let pre = fingerprint(&x);
    assert_eq!(CheckpointChainView::tip_height(&x).unwrap(), Some(9));
    assert_eq!(x.followed_hash_at(8).unwrap(), Some(hash_at(&x, 8)));
    assert_eq!(x.followed_hash_at(10).unwrap(), None, "above the tip is unknown");
    assert_ne!(x.followed_hash_at(7).unwrap(), Some(b7), "the other branch's block is not the followed one");
    let t = |h: u64| u128::from(x.record(h).unwrap().unwrap().target_difficulty);
    assert_eq!(x.followed_work_above(6).unwrap(), Some(U512::from(t(7) + t(8) + t(9))));
    assert_eq!(x.followed_work_above(9).unwrap(), Some(U512::zero()));
    assert_eq!(x.followed_work_above(10).unwrap(), None);
    assert_eq!(fingerprint(&x), pre);
}

#[test]
fn a_held_checkpoint_refuses_a_heavier_fork_at_or_below_it_and_a_fork_above_it_is_allowed() {
    let (x, _) = followed();
    let pre = x.snapshot().unwrap();
    let store = CheckpointStore::default();
    // Nothing held: the fork's work is never asked for.
    let v = evaluate_reorg(&x, &store, 7, || panic!("the fork's work is asked for only if a checkpoint binds")).unwrap();
    assert_eq!(v, ReorgVerdict::Allowed);
    hold(&x, &store, 8);
    let own = x.followed_work_above(6).unwrap().unwrap();
    // A fork whose first new block is 7 would unwind the checkpointed block 8, and carries as much work: refused.
    let v = evaluate_reorg(&x, &store, 7, || Ok(own)).unwrap();
    assert_eq!(v, ReorgVerdict::Refused { height: 8, hash: hash_at(&x, 8) });
    // A fork whose first new block IS the checkpointed height replaces it too: refused (the "at" of "at or below").
    let at = x.followed_work_above(7).unwrap().unwrap();
    let v = evaluate_reorg(&x, &store, 8, || Ok(at)).unwrap();
    assert_eq!(v, ReorgVerdict::Refused { height: 8, hash: hash_at(&x, 8) });
    // A fork whose first new block is 9 leaves block 8 alone: normal fork choice.
    let v = evaluate_reorg(&x, &store, 9, || Ok(U512::from(u64::MAX))).unwrap();
    assert_eq!(v, ReorgVerdict::Allowed);
    assert_eq!(x.snapshot().unwrap(), pre, "a checkpoint decision writes nothing");
}

#[test]
fn a_checkpoint_on_a_branch_below_half_the_work_is_ignored_by_the_parity_guard() {
    let (x, _) = followed();
    let pre = x.snapshot().unwrap();
    let store = CheckpointStore::default();
    hold(&x, &store, 8);
    let own = x.followed_work_above(6).unwrap().unwrap();
    // Exactly half still honours; just under half is ignored.
    let v = evaluate_reorg(&x, &store, 7, || Ok(own * U512::from(2u64))).unwrap();
    assert!(matches!(v, ReorgVerdict::Refused { .. }));
    let v = evaluate_reorg(&x, &store, 7, || Ok(own * U512::from(2u64) + U512::one())).unwrap();
    assert_eq!(v, ReorgVerdict::IgnoredByParityGuard { height: 8, hash: hash_at(&x, 8) });
    assert_eq!(x.snapshot().unwrap(), pre);
}

#[test]
fn a_checkpoint_the_chain_cannot_vouch_for_is_ignored_and_changes_nothing() {
    let (x, b7) = followed();
    let pre = x.snapshot().unwrap();
    let store = CheckpointStore::default();
    // Above the tip: the node has never seen it.
    let h = FixedHash::from([9u8; 32]);
    assert_eq!(
        receive_checkpoint(&x, &policy(), &store, &cp(50, h)).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::UnknownBlock(h))
    );
    // A wrong hash at a height the chain has: not on the followed chain.
    assert_eq!(
        receive_checkpoint(&x, &policy(), &store, &cp(7, b7)).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::NotOnFollowedChain(b7))
    );
    // Genesis can never bind.
    assert_eq!(
        receive_checkpoint(&x, &policy(), &store, &cp(0, hash_at(&x, 0))).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::GenesisCannotBind)
    );
    // Nothing was held, so the heavier fork is allowed.
    assert_eq!(evaluate_reorg(&x, &store, 7, || Ok(U512::from(u64::MAX))).unwrap(), ReorgVerdict::Allowed);
    assert_eq!(x.snapshot().unwrap(), pre);
}
