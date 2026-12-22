// Copyright 2026. The AggoraCoin Project
//
// Story 10.4 (D-208, D-211, D-215 item 2): **a decision adds a city, through the live chain state.** The account-level tests
// (`foundation::term::tests::story_10_3::story_10_4_*`) prove the rules and the store; these prove the WIRING: a payment naming an added city is
// refused by name before its admission epoch and accepted from it, its demurrage lands in the city's counter and the audit agrees, the epoch opens for
// the city, and a reorg that drops the decision drops the city.
//   cd node && cargo test --release -p tari_core --lib story_10_4 -- --test-threads=1
use crate::chain_storage::authority_sig::test_keys::TestKey;

use super::{super::foundation_payment::{install, keys}, *};
use crate::chain_storage::foundation::term::{build_chunks, TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem};

const BOUNDARY: u32 = 300;
const ADDED: u32 = phase1_math::CITY_COUNT as u32;

fn rate(city: u32) -> u64 {
    let roster = crate::chain_storage::city_counters::Roster::frozen().expect("the frozen roster");
    u64::try_from(roster.get(city).expect("a roster city").genesis_rate()).unwrap()
}

/// A signed seal for the next boundary that adds city 28,414 (zone 2, 1,000 a year) and lowers city 0 by the same, so it sits at the ceiling.
fn adding_decision(k: &TestKey) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let key = TestKey::from_bytes(&[0x42; 32]).verifying_key().to_bytes();
    let es = vec![
        TermEntry::Rate { city: 0, amount: rate(0) - 1_000 },
        TermEntry::Add { city: ADDED, zone: 2, amount: 1_000, key },
    ];
    let (chunks, root) = build_chunks(BOUNDARY, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision: 1,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap(),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k.sign(&digest).to_bytes())];
    (seal, chunks)
}

fn term_block<V: PaymentCheck>(s: &mut AgcChainState<V>, term: Vec<TermItem>, seed: u64) -> AgcBlock {
    let cb = CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk");
    let body = AgcBlockBody { coinbase: Some(cb), term_items: term, ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("preview");
    let mut header = header_for(s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    AgcBlock { header, body }
}

/// Plain blocks until the NEXT block is the first of `epoch`'s predecessor... precisely: until the next block's epoch is `epoch`.
fn run_to_epoch<V: PaymentCheck>(s: &mut AgcChainState<V>, epoch: u32, mut seed: u64) -> u64 {
    let bpe = s.blocks_per_epoch();
    while phase1_math::epoch_at_height_in(s.tip_height().unwrap().unwrap() + 1, bpe) < epoch {
        let b = build(s, Build::new(Vec::new(), seed));
        s.apply_block(&b).unwrap();
        seed += 1;
    }
    seed
}

/// ⭐ **A payment naming an added city: refused by name the epoch before its admission, accepted from it; its demurrage lands in the city's
/// counter; the epoch is opened for it; every audit walks the live roster and agrees.** An id nobody added is refused as `CityNotOnRoster`, and
/// a refused block changes nothing and is the block's fault.
#[test]
fn story_10_4_a_payment_to_an_added_city_is_refused_before_its_epoch_and_lands_from_it() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (seal, chunks) = adding_decision(&k[0]);
    let a = term_block(&mut s, vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())], 90);
    s.apply_block(&a).unwrap();
    assert_eq!(s.cities().unwrap().live_len().unwrap(), phase1_math::CITY_COUNT + 1);

    // The epoch before admission: the mempool's check and the block's own both refuse by name.
    let seed = run_to_epoch(&mut s, BOUNDARY - 1, 1_000);
    assert_eq!(
        s.check_payment_city(ADDED, BOUNDARY - 1),
        Err(RejectReason::CityNotYetAdmitted { city: ADDED, admission_epoch: BOUNDARY }),
    );
    let mut early = payment(1, root_now(&s));
    early.city = ADDED as u16;
    early.owed = 1_234;
    let b = build(&mut s, Build::unchecked(vec![early.clone()], seed));
    assert_rejected_and_unchanged(&mut s, &b, "a payment naming a city admitted next epoch", |e| {
        matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::CityNotYetAdmitted { city, admission_epoch: BOUNDARY } } if *city == ADDED)
            && e.is_the_blocks_fault()
    });
    let mut nobody = payment(2, root_now(&s));
    nobody.city = (ADDED + 1) as u16;
    let b = build(&mut s, Build::unchecked(vec![nobody], seed + 1));
    assert_rejected_and_unchanged(&mut s, &b, "a payment naming an id nobody added", |e| {
        matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::CityNotOnRoster { city } } if *city == ADDED + 1) && e.is_the_blocks_fault()
    });
    // (An id at the circuit's bound cannot be built into a block: the wire holds a u16, so it is refused as a wire error, and `CityOutOfRange`
    // is the validator's test.)
    // ⭐ Story 14.8a (DW-827): a TWO-input payment naming the not-yet-admitted city on its tuple b is refused by the same function, the tuple named,
    // on the block path and the pool path.
    let mut two = two_input(3, root_now(&s));
    two.city_b = ADDED as u16;
    two.owed_b = 77;
    let b = build(&mut s, Build::unchecked(Vec::new(), seed + 2).with_two_input(vec![two.clone()]));
    assert_rejected_and_unchanged(&mut s, &b, "a two-input payment naming a city admitted next epoch on tuple b", |e| {
        matches!(e, AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::Tuple { slot: crate::validation::payment::TupleSlot::B, reason } }
            if **reason == RejectReason::CityNotYetAdmitted { city: ADDED, admission_epoch: BOUNDARY }) && e.is_the_blocks_fault()
    });
    two.epoch = BOUNDARY - 1;
    let mut pool = crate::agc_service::mempool::AgcMempool::new(ModelCheck::default());
    let refused = pool.submit(two, &s);
    assert!(
        matches!(&refused, Err(crate::agc_service::mempool::AgcMempoolError::Rejected(RejectReason::Tuple { slot: crate::validation::payment::TupleSlot::B, reason }))
            if **reason == RejectReason::CityNotYetAdmitted { city: ADDED, admission_epoch: BOUNDARY }),
        "{refused:?}"
    );

    // From the epoch of admission it is accepted, and the first block of the epoch opens the epoch for the new city too.
    let seed = run_to_epoch(&mut s, BOUNDARY, seed + 10);
    assert_eq!(s.check_payment_city(ADDED, BOUNDARY), Ok(()));
    let mut ok = payment(4, root_now(&s));
    ok.city = ADDED as u16;
    ok.owed = 1_234;
    let b = build(&mut s, Build::new(vec![ok], seed));
    let opened = phase1_math::epoch_at_height_in(b.header.height, s.blocks_per_epoch());
    assert_eq!(opened, BOUNDARY, "the payment's block is the first of the epoch of admission");
    s.apply_block(&b).unwrap();
    assert_eq!(s.cities().unwrap().demurrage_in(ADDED).unwrap(), 1_234);
    assert_eq!(s.cities().unwrap().state(ADDED).unwrap().cap_epoch, Some(BOUNDARY), "the epoch was opened for the added city");
    assert_eq!(s.cities().unwrap().available(ADDED, BOUNDARY).unwrap(), 1_234, "zero accrual in the epoch of admission, plus the demurrage collected");
    crate::chain_storage::agc_state::audit::audit_entitlement(&s).expect("the full walk over the live roster agrees");
}

/// ⭐ **A reorg that drops the decision drops the city**: the node that lived through the decision and was reorged away from it equals one that only
/// ever saw the branch, and a payment naming the city is `CityNotOnRoster` again.
#[test]
fn story_10_4_a_reorg_drops_the_added_city() {
    let k = keys(1);
    let _g = install(&k, 1);
    let (mut s, mut alt) = (started(ModelCheck::default()), started(ModelCheck::default()));
    let tip0 = s.tip_height().unwrap().unwrap();
    let pre = fingerprint(&s);
    let (seal, chunks) = adding_decision(&k[0]);
    let a = term_block(&mut s, vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())], 90);
    s.apply_block(&a).unwrap();
    assert_eq!(s.check_payment_city(ADDED, BOUNDARY), Ok(()));
    assert_ne!(fingerprint(&s), pre);
    let branch: Vec<AgcBlock> = (0..2u64)
        .map(|i| {
            let blk = build(&mut alt, Build::new(Vec::new(), 300 + i));
            alt.apply_block(&blk).unwrap();
            blk
        })
        .collect();
    reorg_in_tests(&mut s, tip0, &branch).expect("the reorg");
    assert_eq!(s.check_payment_city(ADDED, BOUNDARY), Err(RejectReason::CityNotOnRoster { city: ADDED }));
    assert_eq!(s.cities().unwrap().live_len().unwrap(), phase1_math::CITY_COUNT);
    assert_eq!(fingerprint(&s), fingerprint(&alt));
}

/// ⭐ **The mempool applies the same rule before any proof** (`AgcMempool::submit`): a payment naming a city admitted at the next block's epoch's
/// successor is refused by name, and one naming it in the epoch of admission is admitted.
#[test]
fn story_10_4_the_mempool_refuses_an_unadmitted_city_and_admits_it_from_its_epoch() {
    use crate::agc_service::mempool::{AgcMempool, AgcMempoolError};
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (seal, chunks) = adding_decision(&k[0]);
    let a = term_block(&mut s, vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())], 90);
    s.apply_block(&a).unwrap();
    let mut pool = AgcMempool::new(ModelCheck::default());
    // The next block is of epoch 299: a payment naming the city is for epoch 299, before its admission.
    let seed = run_to_epoch(&mut s, BOUNDARY - 1, 1_000);
    let mut early = payment(1, root_now(&s));
    early.city = ADDED as u16;
    early.epoch = BOUNDARY - 1;
    let refused = pool.submit(early, &s);
    assert!(
        matches!(&refused, Err(AgcMempoolError::Rejected(RejectReason::CityNotYetAdmitted { city, admission_epoch: BOUNDARY })) if *city == ADDED),
        "{refused:?}"
    );
    assert_eq!(pool.len(), 0);
    // The next block is of epoch 300: the same payment, naming the epoch of admission, is admitted.
    run_to_epoch(&mut s, BOUNDARY, seed);
    let mut ok = payment(2, root_now(&s));
    ok.city = ADDED as u16;
    ok.epoch = BOUNDARY;
    pool.submit(ok, &s).expect("a payment to a city in the epoch it is admitted");
    assert_eq!(pool.len(), 1);
    // A pending payment whose city is still valid survives the next block's revalidation; one naming an id nobody added never got in.
    let mut nobody = payment(3, root_now(&s));
    nobody.city = (ADDED + 1) as u16;
    nobody.epoch = BOUNDARY;
    assert!(matches!(pool.submit(nobody, &s), Err(AgcMempoolError::Rejected(RejectReason::CityNotOnRoster { .. }))));
}

// ==========================================================================================================================================
// Review patch (Story 10.4): the junk-proof score, the mempool's eviction, and an award and the audits through the live state.
// ==========================================================================================================================================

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

/// The decoy decision of the eviction test: the SAME wire size as `adding_decision` (one seal, one chunk), so the Foundation pays the same fee, the
/// block's coinbase is the same note, and every note root after it is the same as on the chain that carries the real one; but it adds no city.
/// (It removes city 7 with a reason of the length that makes up the bytes of the addition it replaces: 78 bytes since Story 23.3 (8 and a 70-byte reason), 46 with a 32-byte key; since Story 10.5 the removal is applied at the boundary, which no payment of the test names.)
fn decoy_decision(k: &TestKey) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    use crate::chain_storage::foundation::term::TermRemoval;
    let es = vec![TermEntry::Rate { city: 0, amount: rate(0) - 1_000 }];
    let (chunks, root) = build_chunks(BOUNDARY, 1, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision: 1,
        chunk_count: 1,
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap() - 1_000, // Story 10.5 (D-215 iii): the removed city 7 still counts at its default rate
        removals: vec![TermRemoval { city: 7, reason_code: 1, reason_text: vec![b'x'; 70] }],
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k.sign(&digest).to_bytes())];
    (seal, chunks)
}

/// ⭐ **The mempool evicts a payment whose city a reorg removed** (`on_block_applied`), and keeps one that is still valid. Two chains agree on every block
/// but one: the real chain carries the decision that adds city 28,414 (epoch 280), the other a decoy of the same wire size that adds nothing, so the note
/// roots and epochs are identical and the ONLY thing that makes the payment stale after the reorg is its city.
#[test]
fn story_10_4_the_mempool_evicts_a_payment_to_a_city_a_reorg_removed_and_keeps_a_valid_one() {
    use crate::agc_service::AgcMempool;
    let k = keys(1);
    let _g = install(&k, 1);
    let (mut s, mut alt) = (started(ModelCheck::default()), started(ModelCheck::default()));
    // Both chains: the same plain blocks up to epoch 280.
    let mut common = Vec::new();
    let seed = run_collect(&mut s, 280, 1_000, &mut common);
    for b in &common {
        alt.apply_block(b).unwrap();
    }
    let fork = s.tip_height().unwrap().unwrap();
    let (seal, chunks) = adding_decision(&k[0]);
    let real = term_block(&mut s, vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())], seed);
    s.apply_block(&real).unwrap();
    let (dseal, dchunks) = decoy_decision(&k[0]);
    let decoy = term_block(&mut alt, vec![TermItem::Seal(dseal), TermItem::Chunk(dchunks[0].clone())], seed);
    alt.apply_block(&decoy).unwrap();
    assert_eq!(real.body.coinbase, decoy.body.coinbase, "equal wire sizes: the Foundation pays the same fee, so the coinbase note is the same");
    // Both chains: the same plain blocks to the last block before epoch 300.
    let mut branch = vec![decoy];
    run_collect(&mut alt, BOUNDARY, seed + 1, &mut branch);
    run_collect(&mut s, BOUNDARY, seed + 1, &mut Vec::new());
    assert_eq!(s.tip_height().unwrap(), alt.tip_height().unwrap());
    assert_eq!(root_now(&s), root_now(&alt), "the two chains hold the same note root: the pooled payments' root is valid on both");

    let mut pool = AgcMempool::new(ModelCheck::default());
    let mut to_added = payment(1, root_now(&s));
    to_added.city = ADDED as u16;
    to_added.epoch = BOUNDARY;
    let mut to_genesis = payment(2, root_now(&s));
    to_genesis.city = 0;
    to_genesis.epoch = BOUNDARY;
    let (nf_added, nf_genesis) = (to_added.nullifier, to_genesis.nullifier);
    pool.submit(to_added, &s).expect("the city is admitted at this epoch on the chain that carries the decision");
    pool.submit(to_genesis, &s).unwrap();
    assert_eq!(pool.len(), 2);
    assert_eq!(pool.on_block_applied(&s).unwrap(), Vec::<Field>::new(), "on the chain that holds the decision, nothing is stale");

    // The reorg drops the decision. The pool is revalidated against the new chain.
    reorg_in_tests(&mut s, fork, &branch).expect("the reorg");
    assert_eq!(s.cities().unwrap().live_len().unwrap(), phase1_math::CITY_COUNT, "the added city is gone");
    let dropped = pool.on_block_applied(&s).unwrap();
    assert_eq!(dropped, vec![nf_added], "only the payment to the removed city is evicted");
    assert_eq!(pool.len(), 1);
    assert!(pool.get(&nf_genesis).is_some(), "a still-valid payment survives");
    assert!(pool.get(&nf_added).is_none());
}

/// ⭐ **Through the live state: an award for an added city verifies under the key its decision gave it, and the audits count the city.** A payment puts
/// demurrage in the added city's counter in the epoch of admission; the next epoch, an award signed by the decision's key registers (a wrong key is
/// refused by name and changes nothing); `audit_city_counters` replays the chain and agrees; and `total_minted` and the entitlement audit walk the added
/// city's row (a mint written to it is seen by both).
#[test]
fn story_10_4_an_award_for_an_added_city_verifies_under_the_decisions_key_and_the_audits_count_the_city() {
    use crate::{
        chain_storage::{
            agc_state::audit::{audit_city_counters, audit_entitlement, AuditError},
            awards::SignedAward,
            mint::total_minted,
        },
    };
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let mut chain = Vec::new();
    let (seal, chunks) = adding_decision(&k[0]);
    let a = term_block(&mut s, vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())], 90);
    s.apply_block(&a).unwrap();
    chain.push(a);
    let seed = run_collect(&mut s, BOUNDARY, 1_000, &mut chain);
    // The first block of epoch 300 carries 100 AGC of demurrage into the added city.
    let mut pay = payment(1, root_now(&s));
    pay.city = ADDED as u16;
    pay.owed = u64::try_from(100 * COIN).unwrap();
    let b = build(&mut s, Build::new(vec![pay], seed));
    s.apply_block(&b).unwrap();
    chain.push(b);
    assert_eq!(s.cities().unwrap().demurrage_in(ADDED).unwrap(), 100 * COIN);
    // The next epoch's cap is 10 % of what the city has by then.
    let seed = run_collect(&mut s, BOUNDARY + 1, seed + 1, &mut chain);
    let (template, _, _) = super::chained_award(&mut s, 23, COIN, &TestKey::from_bytes(&[0x42; 32]), BOUNDARY + 4);
    let sign_with = |n: u8| {
        let mut terms = template.terms.clone();
        terms.city = ADDED;
        let key = TestKey::from_bytes(&[n; 32]);
        SignedAward { signature: key.sign(&terms.digest(&crate::chain_storage::chain_binding::test_genesis())).to_bytes(), terms }
    };
    // A signature by any key but the decision's is refused at plan time, by name, and changes nothing.
    let wrong = build(&mut s, Build::unchecked(Vec::new(), seed).with_items(vec![sign_with(0x43)], vec![]));
    assert_rejected_and_unchanged(&mut s, &wrong, "an award for an added city signed by another key", |e| {
        matches!(e, AgcStateError::Item { kind: "award", reason, .. } if reason.contains("does not verify")) && e.is_the_blocks_fault()
    });
    // Under the decision's key it registers, and the city's encumbrance rises.
    let good = build(&mut s, Build::new(Vec::new(), seed).with_items(vec![sign_with(0x42)], vec![]));
    s.apply_block(&good).unwrap();
    chain.push(good);
    assert_eq!(s.cities().unwrap().state(ADDED).unwrap().encumbered_total, COIN, "the award claimed its total against the added city's treasury");

    // The audits walk the live roster: the replay of every payment agrees with every counter, the added city's included.
    audit_city_counters(&s, chain.iter()).expect("the counters are the sum of the payments, the added city's too");
    audit_entitlement(&s).expect("the entitlement walk agrees");
    assert_eq!(total_minted(s.cities().unwrap()).unwrap(), 0);
    // A mint written into the added city's row alone is seen by `total_minted` and by the entitlement audit (neither stops at the genesis roster).
    s.cities.tamper_state(ADDED, |row| row.minted = 5 * COIN);
    assert_eq!(total_minted(s.cities().unwrap()).unwrap(), 5 * COIN);
    assert!(matches!(audit_entitlement(&s), Err(AuditError::Entitlement(v)) if v.city == ADDED));
}
