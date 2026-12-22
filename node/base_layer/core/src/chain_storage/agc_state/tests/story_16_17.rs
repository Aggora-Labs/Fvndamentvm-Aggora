// Copyright 2026. The AggoraCoin Project
//
// Story 16.17 (DW-849, D-814 §3): **the founder-checkpoint pending set cannot be filled by junk.**
//
// Before this story a checkpoint naming a block the node had not downloaded was kept pending after a key-membership check and NO signature
// check, so eight entries signed with garbage under a published founder key filled the set and a genuine checkpoint was refused `PendingFull`.
// The room's ruling (D-814 §3): a checkpoint is VERIFIED on admission to the pending list (after the cheap checks), and a height more than one
// epoch above the tip is refused without a verify (a far-future height would wait indefinitely and could not be a block this node is about to reach).
//
//   story_16_17_junk_cannot_fill_the_pending_set                  (the failing test of the story: eight junk, then a genuine one)
//   story_16_17_a_height_past_one_epoch_is_refused_unverified     (the far-future flood costs no verify)
//   story_16_17_junk_in_the_window_costs_one_verify_and_no_slot   (the price of admission is exactly one verify)
//   story_16_17_the_genuine_entries_survive_a_junk_flood          (valid waiting entries are kept, never evicted)
// Story 23.5: a founder key is hybrid; `TestKey` has the shape the Ed25519 `SigningKey` had.
use crate::chain_storage::authority_sig::test_keys::TestKey as SigningKey;

use super::*;
use crate::{
    blocks::genesis_block::agc_genesis_id,
    consensus::checkpoints::{
        self,
        sign_checkpoint,
        submit_checkpoint,
        Checkpoint,
        CheckpointError,
        CheckpointOutcome,
        CheckpointPolicy,
        CheckpointSignature,
        CheckpointStore,
        MAX_PENDING_CHECKPOINTS,
    },
};

const FOUNDER_SEED: [u8; 32] = [7u8; 32];

fn policy() -> CheckpointPolicy {
    let key = SigningKey::from_bytes(&FOUNDER_SEED).verifying_key().to_bytes();
    CheckpointPolicy::new(NET, vec![key], 1).expect("policy")
}

fn signed(height: u64, hash: FixedHash) -> Checkpoint {
    Checkpoint { height, block_hash: hash, signatures: vec![sign_checkpoint(NET, &agc_genesis_id(NET), &SigningKey::from_bytes(&FOUNDER_SEED).0, height, &hash)] }
}

/// A founder key with a signature that does not verify: it passes `precheck` and nothing else.
fn junk(height: u64, hash: FixedHash) -> Checkpoint {
    Checkpoint {
        height,
        block_hash: hash,
        signatures: vec![CheckpointSignature { key: SigningKey::from_bytes(&FOUNDER_SEED).verifying_key().to_bytes(), signature: [0xAB; 7_920] }],
    }
}

/// A node whose tip is 9 (epoch length 10 on LocalNet): the window a checkpoint may wait in is heights 10 to 19.
fn node() -> AgcChainState<ModelCheck> {
    let (mut x, _y, _) = two_states_sharing(6);
    extend(&mut x, 3, 100);
    assert_eq!(x.tip().unwrap().unwrap().height, 9);
    x
}

fn unknown(n: u8) -> FixedHash {
    FixedHash::from([n; 32])
}

#[test]
fn story_16_17_junk_cannot_fill_the_pending_set() {
    let x = node();
    let (p, store) = (policy(), CheckpointStore::default());
    // Eight junk checkpoints, each in the window, each for a block the node has not downloaded.
    for i in 0..MAX_PENDING_CHECKPOINTS as u8 {
        let outcome = submit_checkpoint(&x, &p, &store, &junk(10 + u64::from(i), unknown(i))).unwrap();
        assert_eq!(outcome, CheckpointOutcome::Ignored(CheckpointError::BadSignature), "junk {i} is refused on admission");
    }
    assert!(store.pending().is_empty(), "the junk took no slot");
    // The genuine one for a block not yet downloaded is pending.
    assert_eq!(submit_checkpoint(&x, &p, &store, &signed(12, unknown(99))).unwrap(), CheckpointOutcome::Pending);
    assert_eq!(store.pending().len(), 1);
}

#[test]
fn story_16_17_a_height_past_one_epoch_is_refused_unverified() {
    let x = node();
    let (p, store) = (policy(), CheckpointStore::default());
    let epoch = ConsensusConstants::agc_blocks_per_epoch(NET);
    let before = checkpoints::verify_calls();
    // tip 9 + one epoch = 19: the last height that may wait; one past it is refused, and a far-future one the same.
    let edge = 9 + epoch;
    for (i, height) in [edge + 1, edge + 2, 1_000, u64::MAX].into_iter().enumerate() {
        match submit_checkpoint(&x, &p, &store, &junk(height, unknown(i as u8))).unwrap() {
            CheckpointOutcome::Ignored(CheckpointError::TooFarAhead { height: h, tip, max_ahead }) => {
                assert_eq!((h, tip, max_ahead), (height, 9, epoch));
            },
            other => panic!("height {height}: {other:?}"),
        }
    }
    assert_eq!(checkpoints::verify_calls(), before, "far-future junk costs no signature verification");
    assert!(store.pending().is_empty());
    // The edge itself waits (a genuine one).
    assert_eq!(submit_checkpoint(&x, &p, &store, &signed(edge, unknown(1))).unwrap(), CheckpointOutcome::Pending);
}

#[test]
fn story_16_17_junk_in_the_window_costs_one_verify_and_no_slot() {
    let x = node();
    let (p, store) = (policy(), CheckpointStore::default());
    let before = checkpoints::verify_calls();
    for i in 0..20u8 {
        let _ = submit_checkpoint(&x, &p, &store, &junk(10 + u64::from(i % 10), unknown(i))).unwrap();
    }
    assert_eq!(checkpoints::verify_calls(), before + 20, "one verify each, the price of admission");
    assert!(store.pending().is_empty());
    // Shapes that cannot verify at all are refused by the cheap check: no verify.
    let none = Checkpoint { height: 11, block_hash: unknown(50), signatures: vec![] };
    assert!(matches!(
        submit_checkpoint(&x, &p, &store, &none).unwrap(),
        CheckpointOutcome::Ignored(CheckpointError::TooFewSignatures { .. })
    ));
    assert_eq!(checkpoints::verify_calls(), before + 20);
}

#[test]
fn story_16_17_the_genuine_entries_survive_a_junk_flood() {
    let x = node();
    let (p, store) = (policy(), CheckpointStore::default());
    for i in 0..3u8 {
        assert_eq!(submit_checkpoint(&x, &p, &store, &signed(10 + u64::from(i), unknown(i))).unwrap(), CheckpointOutcome::Pending);
    }
    for i in 0..200u16 {
        let height = 10 + u64::from(i % 10);
        let _ = submit_checkpoint(&x, &p, &store, &junk(height, unknown(100 + (i % 100) as u8))).unwrap();
        let _ = submit_checkpoint(&x, &p, &store, &junk(10_000 + u64::from(i), unknown(200))).unwrap();
    }
    let kept: Vec<u64> = store.pending().iter().map(|c| c.height).collect();
    assert_eq!(kept, vec![10, 11, 12], "the genuine entries are still waiting, in order");
    // A genuine one still fits.
    assert_eq!(submit_checkpoint(&x, &p, &store, &signed(15, unknown(7))).unwrap(), CheckpointOutcome::Pending);
}
