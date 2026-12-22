// Copyright 2026. The AggoraCoin Project
//
// A person paid out of a city starts at age 0, END TO END (D-13, D-127 §1). A city treasury holds no coins, so nothing in it decays; the
// coin a stage release creates is NEW, stamped with the epoch of the block that releases it. Spent in that same epoch it therefore has
// age 0 and owes NO demurrage (`k(0)` is the whole scale). This file runs the whole path through the live state with the payment validator:
// award -> first sync (binding the payee's `pk`) -> release -> the payee spends the release note. ⭐ Story 14.8: the spend carries the TEST-ONLY
// stand-in proof of its statement (`PaymentValidator::standin()`; the node's tests cannot prove), so what is pinned HERE is the chain's side: the served
// opening hashes to the leaf, age 0 owes nothing, the node accepts the spend and credits the chosen city ZERO. That the CIRCUIT agrees `owed` is the
// minimum, so that age 0 owes 0, is the Go circuit's (`circuits/plonk/payment/` cases) and is not re-run here (deleted-tests register).
//   cd node && cargo test --release -p tari_core --lib release_age_zero -- --test-threads=1
use super::standin::{honest_owed, note_of, nullifier_of};
use super::*;
use crate::{
    blocks::agc_block::{signed_sync, StageAction},
    validation::payment::PaymentValidator,
};

/// The same on-disk chain, reopened with the stand-in payment validator (the awards helpers all open it with the test double).
fn reopen_real(dir: &std::path::Path) -> AgcChainState<PaymentValidator> {
    AgcChainState::open_with(
        NET,
        rules(),
        Box::new(LmdbAtomicStore::open(dir, LMDBConfig::default()).unwrap()),
        PaymentValidator::standin(),
        randomx(),
    )
    .unwrap()
}

/// ⭐ **The release note is born at age 0, and its first spend in that epoch owes nothing.** The block that releases is in epoch 1 (NOT
/// epoch 0, so a note stamped 0 would show an age of 1 and owe demurrage); the payee spends the note in the same epoch with a real
/// proof; the node accepts it, and the city that receives the demurrage is credited ZERO.
#[test]
fn release_age_zero_a_release_note_spent_in_its_own_epoch_owes_nothing_and_the_node_accepts_it() {
    let dir = tempfile::tempdir().unwrap();
    drop(awardable_epoch_1(dir.path(), COIN, 500 * COIN));
    let mut s = reopen_real(dir.path());
    arm(&mut s);
    relax_first_release(&mut s);

    // The payee is a real key pair, so it can spend what it is paid.
    let (sk, payee) = super::super::standin::miner(41);
    let key = &signer().0;
    let (award, k, c) = chained_award(&mut s, 33, 10 * COIN, key, 6);
    let a = build(&mut s, Build::new(Vec::new(), 91).with_items(vec![award], vec![]));
    s.apply_block(&a).unwrap();
    let mut sync = Build::new(Vec::new(), 92);
    sync.stage_actions = vec![signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &k[1], payee)];
    let sb = build(&mut s, sync);
    s.apply_block(&sb).unwrap();
    let mut rel = Build::new(Vec::new(), 93);
    rel.stage_actions = vec![StageAction::Release { c, k_i: k[2], bps: 2500 }];
    let rb = build(&mut s, rel);
    let released = s.apply_block(&rb).expect("the release block applies");

    // The note the release created: public data, stamped with the releasing block's epoch.
    let release_epoch = phase1_math::epoch_at_height_in(released.height, s.blocks_per_epoch());
    assert_eq!(release_epoch, 1, "the release is in epoch 1, so a wrong stamp of 0 cannot hide");
    let read = s.public_notes_range(released.height, released.height + 1).unwrap();
    let note = read.blocks[0].notes.iter().find(|n| n.opening.pk == payee).expect("the release note is served");
    let (o, index) = (note.opening.clone(), note.leaf_index);
    assert_eq!(o.stamp, release_epoch, "born in the epoch that released it");
    assert_eq!(u128::from(o.amount), 10 * COIN * 2500 / 10_000, "the whole tranche, with nothing taken");
    assert_eq!(note_of(&payee, o.amount, &o.r, o.stamp), o.commitment, "the served opening hashes to its commitment");
    assert_eq!(s.notes().unwrap().commitment(index).unwrap(), Some(o.commitment), "and to the tree's leaf");

    // The payee spends it in the NEXT block, which is still epoch 1: age = epoch - stamp = 0, so nothing is owed.
    let epoch = phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, s.blocks_per_epoch());
    assert_eq!(epoch, o.stamp, "the spend is in the epoch the note was born in");
    let age = epoch - o.stamp;
    let owed = honest_owed(o.amount, age);
    assert_eq!((age, owed), (0, 0), "age 0 owes nothing");
    assert!(honest_owed(o.amount, 1) > 0, "the control: one epoch later the same note WOULD owe demurrage");

    let (fee, v) = (1_000_000u64, 1_000_000_000u64);
    let change = o.amount - owed - fee - v;
    let (to_pk, r_to, r_chg) = (small(8_100), small(9_100), small(9_600));
    let city_credited = 12u32;
    let nullifier = nullifier_of(&sk, &o.commitment, &o.r);
    let pay = PaymentTransaction {
        root: s.note_root().unwrap(),
        epoch,
        city: city_credited as u16,
        fee,
        owed,
        nullifier,
        out0: note_of(&to_pk, v, &r_to, epoch),
        out1: note_of(&payee, change, &r_chg, epoch),
        carried: crate::validation::payment::PairCarried {
            ct0: std::array::from_fn(|i| (i + 7) as u8),
            tag0: [7, 0, 0, 0],
            ct1: std::array::from_fn(|i| (i * 3 + 7) as u8),
            tag1: [8, 0, 0, 0],
            trailer: None,
        },
        proof: Vec::new(),
    }
    .sealed_standin();
    let _ = index;

    // The node, with the validator, accepts it; the nullifier is spent; the city the holder chose is credited NOTHING.
    let credited_before = s.cities().unwrap().state(city_credited).unwrap().demurrage_in;
    let block = super::super::standin::build_with_pk(&mut s, small(1), vec![pay]);
    s.apply_block(&block).expect("the node accepts the spend of a release note at age 0");
    assert!(s.nullifiers().unwrap().contains(&nullifier).unwrap(), "the note is spent");
    assert_eq!(
        s.cities().unwrap().state(city_credited).unwrap().demurrage_in,
        credited_before,
        "no demurrage was credited: the money was not decaying while it waited in the treasury"
    );
}
