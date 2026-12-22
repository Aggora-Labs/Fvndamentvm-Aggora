// Copyright 2026. The AggoraCoin Project
//
// Story 10.5 (D-208, D-211, D-215 item 3): **a decision removes a city at the Foundation's discretion, through the live chain state.** The account-level
// tests (`foundation::term::tests::story_10_3::story_10_5_*`) prove the rules, the flag and the encumbrance test; these prove the WIRING: the freeze in
// a real block, the flag written by the last block of the epoch before the boundary, a spend naming the removed city refused (by the block and by the
// pool), and a reorg that swaps one removal for another.
//   cd node && cargo test --release -p tari_core --lib story_10_5 -- --test-threads=1
use crate::chain_storage::authority_sig::test_keys::TestKey;

use super::{super::foundation_payment::{install, keys}, *};
use crate::chain_storage::foundation::term::{empty_root, TermDecisionSeal, TermItem, TermRemoval};

const BOUNDARY: u32 = 300;

/// A signed seal for the next boundary that names `cities` for removal (each with the same `reason_len`-byte public reason) and nothing else: no chunk.
fn removal_seal(k: &TestKey, revision: u32, cities: &[u32], reason_len: usize) -> TermDecisionSeal {
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision,
        chunk_count: 0,
        merkle_root: empty_root(),
        // ⛔ D-215 item 3 (iii): a removed city counts at its default rate, so a removal-only decision totals the ceiling.
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap(),
        removals: cities.iter().map(|c| TermRemoval { city: *c, reason_code: 1, reason_text: vec![b'x'; reason_len] }).collect(),
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k.sign(&digest).to_bytes())];
    seal
}

fn term_block<V: PaymentCheck>(s: &mut AgcChainState<V>, term: Vec<TermItem>, seed: u64) -> AgcBlock {
    let cb = CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk");
    let body = AgcBlockBody { coinbase: Some(cb), term_items: term, ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    AgcBlock { header, body }
}

/// Plain blocks until the next block's epoch is `epoch`, each also pushed on `chain` (so an audit can replay them).
fn run_collect<V: PaymentCheck>(s: &mut AgcChainState<V>, epoch: u32, mut seed: u64, chain: &mut Vec<AgcBlock>) -> u64 {
    let bpe = s.blocks_per_epoch();
    while phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, bpe) < epoch {
        let b = build(s, Build::new(Vec::new(), seed));
        s.apply_block(&b).unwrap();
        chain.push(b);
        seed += 1;
    }
    seed
}

fn next_epoch<V: PaymentCheck>(s: &AgcChainState<V>) -> u32 {
    phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, s.blocks_per_epoch())
}

fn removed<V: PaymentCheck>(s: &AgcChainState<V>, city: u32) -> Option<u32> {
    s.cities().unwrap().removed_epoch(city).unwrap()
}

/// ⭐ **Through the live chain: a sealed removal freezes the city's new awards, a replacement seal lifts the freeze, the LAST block of epoch 299 writes the
/// flag (and no earlier block does), and from epoch 300 a spend naming the city is refused by the block and by the pool, by name.** The audits agree, and
/// the city accrues nothing after the removal epoch.
#[test]
fn story_10_5_a_sealed_removal_freezes_new_awards_flags_the_city_at_the_boundary_and_refuses_spends() {
    use crate::{
        agc_service::mempool::{AgcMempool, AgcMempoolError},
        chain_storage::agc_state::audit::{audit_city_counters, audit_entitlement},
    };
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    super::arm(&mut s);
    let key = &super::signer().0;
    let city = super::CITY;
    let mut chain = Vec::new();
    let mut seed = run_collect(&mut s, 281, 1_000, &mut chain);

    // The seal lands in epoch 281 (inside the removal window, before the cutoff).
    let a = term_block(&mut s, vec![TermItem::Seal(removal_seal(&k[0], 1, &[city], 40))], seed);
    s.apply_block(&a).unwrap();
    chain.push(a);
    seed += 1;
    assert_eq!(removed(&s, city), None, "a seal removes nothing: the flag is written at the end of the epoch before the boundary");

    // I18: from the seal, the named city registers no new award; the refusal is the block's fault and changes nothing.
    let epoch = next_epoch(&s);
    let (frozen_award, _, _) = super::chained_award(&mut s, 23, COIN, key, epoch + 3);
    let b = build(&mut s, Build::unchecked(Vec::new(), seed).with_items(vec![frozen_award.clone()], vec![]));
    assert_rejected_and_unchanged(&mut s, &b, "a new award for a city the Foundation's seal names for removal", |e| {
        matches!(e, AgcStateError::Item { kind: "award", reason, .. } if reason.contains("named for removal")) && e.is_the_blocks_fault()
    });

    // I23: a replacement seal that names nobody lifts the freeze at once, and the award registers.
    let b = term_block(&mut s, vec![TermItem::Seal(removal_seal(&k[0], 2, &[], 0))], seed);
    s.apply_block(&b).unwrap();
    chain.push(b);
    seed += 1;
    let epoch = next_epoch(&s);
    let (award, _, _) = super::chained_award(&mut s, 24, COIN, key, epoch + 3);
    let b = build(&mut s, Build::new(Vec::new(), seed).with_items(vec![award], vec![]));
    s.apply_block(&b).unwrap();
    chain.push(b);
    seed += 1;
    assert_eq!(s.cities().unwrap().state(city).unwrap().encumbered_total, COIN);

    // The Foundation changes its mind again, still inside the window: revision 3 names the city, and the freeze is back.
    let b = term_block(&mut s, vec![TermItem::Seal(removal_seal(&k[0], 3, &[city], 40))], seed);
    s.apply_block(&b).unwrap();
    chain.push(b);
    seed += 1;
    let epoch = next_epoch(&s);
    let (again, _, _) = super::chained_award(&mut s, 25, COIN, key, epoch + 3);
    let b = build(&mut s, Build::unchecked(Vec::new(), seed).with_items(vec![again], vec![]));
    assert_rejected_and_unchanged(&mut s, &b, "frozen again by the third revision", |e| {
        matches!(e, AgcStateError::Item { kind: "award", reason, .. } if reason.contains("named for removal"))
    });

    // Plain blocks up to, but not including, the last block of epoch 299: the flag is not written by any of them.
    let bpe = s.blocks_per_epoch();
    let last = u64::from(BOUNDARY) * bpe - 1;
    while s.tip_height().unwrap().unwrap() + 1 < last {
        let b = build(&mut s, Build::new(Vec::new(), seed));
        s.apply_block(&b).unwrap();
        chain.push(b);
        seed += 1;
    }
    assert_eq!(next_epoch(&s), BOUNDARY - 1);
    assert_eq!(removed(&s, city), None);
    // The last block of epoch 299 writes it.
    let b = build(&mut s, Build::new(Vec::new(), seed));
    assert_eq!(b.header.height, last);
    s.apply_block(&b).unwrap();
    chain.push(b);
    seed += 1;
    assert_eq!(removed(&s, city), Some(BOUNDARY), "removed from the boundary's epoch");
    assert_eq!(s.cities().unwrap().state(city).unwrap().encumbered_total, COIN, "its counters stay readable (the award expired, unpruned, and counted as zero)");

    // I21: a spend naming the removed city is refused from epoch 300, by name; the epoch before it was not.
    assert_eq!(next_epoch(&s), BOUNDARY);
    assert_eq!(s.check_payment_city(city, BOUNDARY - 1), Ok(()));
    assert_eq!(s.check_payment_city(city, BOUNDARY), Err(RejectReason::CityRemoved { city }));
    assert_eq!(s.check_payment_city(0, BOUNDARY), Ok(()), "any other city is untouched");
    let mut to_removed = payment(1, root_now(&s));
    to_removed.city = city as u16;
    to_removed.owed = 1_234;
    let b = build(&mut s, Build::unchecked(vec![to_removed.clone()], seed));
    assert_rejected_and_unchanged(&mut s, &b, "a payment naming a city the Foundation removed", |e| {
        matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::CityRemoved { city: c } } if *c == super::CITY) && e.is_the_blocks_fault()
    });
    // ⭐ Story 14.8a (DW-827): a TWO-input payment naming the removed city on its tuple a is refused by the same function, the tuple named, on the
    // block path and the pool path.
    let mut two = two_input(9, root_now(&s));
    two.city_a = city as u16;
    two.owed_a = 55;
    let b = build(&mut s, Build::unchecked(Vec::new(), seed).with_two_input(vec![two.clone()]));
    assert_rejected_and_unchanged(&mut s, &b, "a two-input payment naming a removed city on tuple a", |e| {
        matches!(e, AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::Tuple { slot: crate::validation::payment::TupleSlot::A, reason } }
            if **reason == RejectReason::CityRemoved { city: super::CITY }) && e.is_the_blocks_fault()
    });
    two.epoch = BOUNDARY;
    let mut two_pool = AgcMempool::new(ModelCheck::default());
    let refused_two = two_pool.submit(two, &s);
    assert!(
        matches!(&refused_two, Err(AgcMempoolError::Rejected(RejectReason::Tuple { slot: crate::validation::payment::TupleSlot::A, reason }))
            if **reason == RejectReason::CityRemoved { city: super::CITY }),
        "{refused_two:?}"
    );
    // The pool refuses it before any proof, by name; a payment to another city is admitted.
    let mut pool = AgcMempool::new(ModelCheck::default());
    to_removed.epoch = BOUNDARY;
    let refused = pool.submit(to_removed, &s);
    assert!(matches!(&refused, Err(AgcMempoolError::Rejected(RejectReason::CityRemoved { city: c })) if *c == city), "{refused:?}");
    assert_eq!(pool.len(), 0);
    let mut elsewhere = payment(2, root_now(&s));
    elsewhere.city = 0;
    elsewhere.owed = 1_234;
    elsewhere.epoch = BOUNDARY;
    pool.submit(elsewhere.clone(), &s).expect("a payment to a city nobody removed");
    let d0 = s.cities().unwrap().demurrage_in(0).unwrap();
    let b = build(&mut s, Build::new(vec![elsewhere], seed));
    s.apply_block(&b).unwrap();
    chain.push(b);
    seed += 1;
    assert!(s.cities().unwrap().demurrage_in(0).unwrap() >= d0 + 1_234, "the payment to a city nobody removed landed");

    // The city accrues nothing from the removal epoch: its available funds at any later epoch are what they were at the boundary.
    let at = |e: u32| s.cities().unwrap().available(city, e).unwrap();
    assert_eq!(at(BOUNDARY + 50), at(BOUNDARY));
    assert_eq!(at(BOUNDARY + 5_000), at(BOUNDARY));
    assert!(at(BOUNDARY) > at(BOUNDARY - 10), "and what accrued before it is kept");
    audit_entitlement(&s).expect("the entitlement walk agrees: the removed city is cut at its removal epoch");
    audit_city_counters(&s, chain.iter()).expect("the counters are the sum of the payments");
}

/// ⭐ **A reorg restores a removed city, and removes the one the other branch removed.** Two chains agree on every block but one: the real chain carries a
/// seal that names the first city, the other a seal of the SAME wire size that names the second, so the note roots and epochs are identical and the only
/// difference is which city the boundary flags. After the reorg the node equals one that only ever saw the branch.
#[test]
fn story_10_5_a_reorg_restores_a_removed_city_and_removes_the_other_branchs() {
    let k = keys(1);
    let _g = install(&k, 1);
    let (mut s, mut alt) = (started(ModelCheck::default()), started(ModelCheck::default()));
    let mut common = Vec::new();
    let seed = run_collect(&mut s, 281, 1_000, &mut common);
    for b in &common {
        alt.apply_block(b).unwrap();
    }
    let fork = s.tip_height().unwrap().unwrap();
    let (first, second) = (7u32, 8u32);
    let real = term_block(&mut s, vec![TermItem::Seal(removal_seal(&k[0], 1, &[first], 40))], seed);
    s.apply_block(&real).unwrap();
    let decoy = term_block(&mut alt, vec![TermItem::Seal(removal_seal(&k[0], 1, &[second], 40))], seed);
    alt.apply_block(&decoy).unwrap();
    assert_eq!(real.body.coinbase, decoy.body.coinbase, "equal wire sizes: the Foundation pays the same fee, so the coinbase note is the same");
    let mut branch = vec![decoy];
    run_collect(&mut alt, BOUNDARY, seed + 1, &mut branch);
    run_collect(&mut s, BOUNDARY, seed + 1, &mut Vec::new());
    // One more plain block on each chain: the tip is now MID-epoch, so the pool's check cannot lean on "the next block opens an epoch".
    let extra = build(&mut alt, Build::new(Vec::new(), seed + 5_000));
    alt.apply_block(&extra).unwrap();
    branch.push(extra.clone());
    let extra_s = build(&mut s, Build::new(Vec::new(), seed + 5_000));
    s.apply_block(&extra_s).unwrap();
    assert_eq!(s.tip_height().unwrap(), alt.tip_height().unwrap());
    assert_eq!((removed(&s, first), removed(&s, second)), (Some(BOUNDARY), None));
    assert_eq!((removed(&alt, first), removed(&alt, second)), (None, Some(BOUNDARY)));

    // The pool holds a payment to the city that is NOT removed on this chain (and one to an untouched city); the reorg removes it.
    let mut pool = crate::agc_service::AgcMempool::new(ModelCheck::default());
    let mut to_second = payment(1, root_now(&s));
    to_second.city = second as u16;
    to_second.epoch = BOUNDARY;
    let mut to_zero = payment(2, root_now(&s));
    to_zero.city = 0;
    to_zero.epoch = BOUNDARY;
    let (nf_second, nf_zero) = (to_second.nullifier, to_zero.nullifier);
    pool.submit(to_second, &s).expect("on this chain the second city is not removed");
    pool.submit(to_zero, &s).unwrap();
    assert_eq!(pool.on_block_applied(&s).unwrap(), Vec::<Field>::new(), "nothing is stale on the chain that holds the first removal");

    reorg_in_tests(&mut s, fork, &branch).expect("the reorg");
    let dropped = pool.on_reorg(&s, &[]).unwrap().dropped_stale;
    assert_eq!(dropped, vec![nf_second], "only the payment to the city the other branch removed is evicted, by name from the removal epoch");
    assert!(pool.get(&nf_zero).is_some() && pool.get(&nf_second).is_none());
    assert_eq!((removed(&s, first), removed(&s, second)), (None, Some(BOUNDARY)), "the first city is restored, the second is removed");
    assert_eq!(s.check_payment_city(first, BOUNDARY), Ok(()));
    assert_eq!(s.check_payment_city(second, BOUNDARY), Err(RejectReason::CityRemoved { city: second }));
    assert_eq!(fingerprint(&s), fingerprint(&alt), "the reorged node equals one that only ever saw the branch");
}

/// ⭐ **Through `apply_block`: of two cities a seal names, the one with a live, unexpired award at the boundary is SKIPPED and the other is flagged, and
/// the block that decides it is accepted** (a skipped removal is never a refusal, I19). No consistent chain can arrange the award (the freeze stops a
/// named city registering one that outlives the boundary), so it is planted into the award table the way an award registered before the seal would be.
#[test]
fn story_10_5_a_block_flags_the_unencumbered_city_and_skips_the_one_with_a_live_award() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (held, free) = (5u32, 6u32);
    let mut chain = Vec::new();
    let mut seed = run_collect(&mut s, 281, 1_000, &mut chain);
    let a = term_block(&mut s, vec![TermItem::Seal(removal_seal(&k[0], 1, &[held, free], 40))], seed);
    s.apply_block(&a).unwrap();
    seed += 1;
    let bpe = s.blocks_per_epoch();
    let last = u64::from(BOUNDARY) * bpe - 1;
    while s.tip_height().unwrap().unwrap() + 1 < last {
        let b = build(&mut s, Build::new(Vec::new(), seed));
        s.apply_block(&b).unwrap();
        seed += 1;
    }
    // A live award for `held` that expires AFTER the boundary; `free` has none (and one that expired, unpruned, would count as zero).
    s.awards.plant_live_award_for_test(held, BOUNDARY + 1, 7).unwrap();
    s.awards.plant_live_award_for_test(free, BOUNDARY - 5, 8).unwrap();
    s.commit_unaligned_for_fixture().unwrap();
    assert!(s.awards.encumbered_at(held, BOUNDARY).unwrap() && !s.awards.encumbered_at(free, BOUNDARY).unwrap());
    let b = build(&mut s, Build::new(Vec::new(), seed));
    assert_eq!(b.header.height, last);
    s.apply_block(&b).expect("a skipped removal does not refuse the block");
    assert_eq!(removed(&s, held), None, "the city with work in flight is not flagged");
    assert_eq!(removed(&s, free), Some(BOUNDARY), "the other is");
    assert_eq!(s.check_payment_city(held, BOUNDARY), Ok(()));
    assert_eq!(s.check_payment_city(free, BOUNDARY), Err(RejectReason::CityRemoved { city: free }));
}
