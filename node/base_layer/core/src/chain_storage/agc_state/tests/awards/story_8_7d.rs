// Copyright 2026. The AggoraCoin Project
//
// Story 8.7d (D-206, the founder, 2026-10-21): **a Foundation payment is carried in a block.** The fourth body list, the order it freezes, the
// two I-10 constants, the lane's kind 5 and the template's order, and a reorg across a Foundation payment, an award and a cancellation.
//   cd node && cargo test --release -p tari_core --lib story_8_7d -- --test-threads=1
use super::{super::foundation_payment::{balance, build_fp, install, keys, one, pay, pay_until, reason}, *};
use crate::{
    agc_service::{build_template, AgcMempool, AgcMempoolError, ItemLane, Origin},
    chain_storage::{
        authority_sig::{hybrid_sign, reset_signature_memory, slh_dsa_verifications},
        foundation::{signature_verify_calls, FoundationPaymentError as E, FoundationStoreError},
    },
};

fn lane_pool() -> AgcMempool<ModelCheck> {
    AgcMempool::new(ModelCheck::default())
}

fn cb(seed: u64) -> CoinbaseOutput {
    CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk")
}

fn coin() -> u64 {
    COIN as u64
}

/// A block over `s`'s tip whose body is `body`, with whatever roots the caller says (a refusal that comes before the roots are compared
/// needs none that are true), mined.
fn mined<V: PaymentCheck>(s: &AgcChainState<V>, body: AgcBlockBody, note_root: Field) -> AgcBlock {
    let mut header = header_for(s, note_root, body.body_root_for_network(NET, 0).expect("a body with a root"));
    mine(&mut header, false);
    AgcBlock { header, body }
}

fn refused_as_blocks_fault(e: &AgcStateError) -> bool {
    e.is_the_blocks_fault()
}

/// **A refused Foundation payment is a verdict on the BLOCK** (the Story 2.18 precedent for an item): it lists the block as bad and is not
/// this node's fault, while the account's own failures (storage, a hash) stay the machine's. `agc_state_the_rejection_set_is_pinned` still
/// pins `Foundation` as a machine fault by variant; this is the one narrowing D-206 orders, by what the error carries.
#[test]
fn story_8_7d_a_refused_foundation_payment_is_the_blocks_fault_and_the_accounts_own_failures_are_not() {
    let verdicts = [
        E::BelowMinimum { amount: 1, min: COIN },
        E::TooManyInBlock { count: 3, max: 2 },
        E::WrongSequence { expected: 0, got: 1 },
        E::BadSignature { index: 0 },
        E::ExceedsBalance { needed: 2, balance: 1 },
        E::FeeBelowFloor { fee: 0, floor: 1, size: 1 },
        E::Expired { expiry_height: 1, height: 1 },
        E::ExpiryTooFar { expiry_height: u64::MAX, limit: 10_081 },
    ];
    for v in verdicts {
        let e = AgcStateError::Foundation(FoundationStoreError::Payment(v.clone()));
        assert_eq!(e.disposition(), Disposition::RefusesBlock, "{v:?}");
        assert!(e.is_the_blocks_fault() && !e.is_this_nodes_fault(), "{v:?}");
    }
    for machine in [
        AgcStateError::Foundation(FoundationStoreError::NotWritten),
        AgcStateError::Foundation(FoundationStoreError::BalanceOverflow),
        AgcStateError::Foundation(FoundationStoreError::Payment(E::Hash("x".into()))),
        AgcStateError::Foundation(FoundationStoreError::Payment(E::Overflow)),
    ] {
        assert_eq!(machine.disposition(), Disposition::MachineFault, "{machine:?}");
        assert!(!machine.is_the_blocks_fault() && machine.is_this_nodes_fault(), "{machine:?}");
    }
}

/// ⭐ **Acceptance: a Foundation payment in a block, and a second refused by name** (one a block since Story 17.16; two and a third before).
/// `body_root` commits to the list (a block stripped of it fails `BodyRootMismatch`), the balance and `paid` move, the note exists, the bytes
/// round-trip, and a block with two is `TooManyInBlock` at plan time and at apply, and it is the BLOCK's fault.
#[test]
fn story_8_7d_a_block_with_one_foundation_payment_commits_it_and_a_block_with_two_is_refused_by_name() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let (b0, leaves0) = (balance(&s), s.notes().unwrap().next_index());
    let ps = [pay(0, 4_000 * coin(), b"first", &one(&k[0]))];
    let block = build_fp(&mut s, &ps, 10);
    assert_eq!(block.body.foundation_payments, ps, "the payment rides in the body");
    assert_eq!(block.check_body_root_for_network(NET), Ok(()));
    let mut stripped = block.clone();
    stripped.body.foundation_payments.clear();
    assert!(format!("{:?}", s.apply_block(&stripped).unwrap_err()).contains("BodyRootMismatch"), "body_root commits to the list");
    assert_eq!((s.foundation().unwrap().paid(), balance(&s)), (0, b0), "a refused block wrote nothing");

    let applied = s.apply_block(&block).expect("one payment");
    assert_eq!(applied.leaves_appended, 1, "one note");
    assert_eq!((s.foundation().unwrap().paid(), s.notes().unwrap().next_index()), (1, leaves0 + 1));
    let spent: u128 = ps.iter().map(|p| u128::from(p.amount) + u128::from(p.fee)).sum();
    assert_eq!(balance(&s), b0 - spent);
    let back = AgcBlock::from_bytes(&block.to_bytes().unwrap()).unwrap();
    assert_eq!(back.hash_for_network(NET), block.hash_for_network(NET));
    assert_eq!(back.body.foundation_payments, ps.to_vec());

    // Two: refused by name when a template is judged, and when the block is applied.
    let two: Vec<_> = (1..3).map(|seq| pay(seq, coin(), b"second", &one(&k[0]))).collect();
    let err = s.preview_block_with_foundation(&cb(11), &[], &two, 1_000).unwrap_err();
    assert!(matches!(reason(&err), E::TooManyInBlock { count: 2, max: 1 }), "{err:?}");
    let body = AgcBlockBody { coinbase: Some(cb(11)), foundation_payments: two.clone(), ..Default::default() };
    let too_many = mined(&s, body, [0; 32]);
    let before = fingerprint(&s);
    let err = s.apply_block(&too_many).unwrap_err();
    assert!(matches!(reason(&err), E::TooManyInBlock { count: 2, max: 1 }), "{err:?}");
    assert!(refused_as_blocks_fault(&err), "a verdict on the block, never a machine fault");
    assert_eq!(fingerprint(&s), before);
}

/// ⭐ **Story 17.19 (DW-566): the expiry window through a real block and through `build_template`'s own height.** A block carrying a payment one past
/// `its height + FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` is refused as the BLOCK's fault and writes nothing; the template, which must judge at `tip + 1`,
/// carries a payment exactly at that edge, and omits a still-queued one whose `expiry_height` is the next block's height (a pool not yet revalidated).
#[test]
fn story_17_19_the_block_refuses_a_far_expiry_and_the_template_judges_the_window_at_the_next_height() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let next = s.tip_height().unwrap().unwrap() + 1;
    let window = phase1_math::FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS;
    let far = pay_until(0, 5 * coin(), b"too far", &one(&k[0]), next + window + 1);
    let body = AgcBlockBody { coinbase: Some(cb(10)), foundation_payments: vec![far], ..Default::default() };
    let block = mined(&s, body, [0; 32]);
    let before = fingerprint(&s);
    let err = s.apply_block(&block).unwrap_err();
    assert!(matches!(reason(&err), E::ExpiryTooFar { limit, .. } if *limit == next + window), "{err:?}");
    assert!(refused_as_blocks_fault(&err), "a verdict on the block, never a machine fault");
    assert_eq!(fingerprint(&s), before);

    // The far edge, through the template: a template that judged at the TIP height would silently leave this out.
    let edge = pay_until(0, 5 * coin(), b"at the edge", &one(&k[0]), next + window);
    let mut pool = lane_pool();
    pool.submit_foundation(edge.clone(), &mut s).expect("admitted at the window's end");
    let t = build_template(&pool, &mut s, &cb(11), 1_000).unwrap();
    assert_eq!(t.items.foundation_payments, vec![edge]);

    // The near edge: admitted while one block of life remains, then the chain moves and the pool is NOT revalidated.
    let short = pay_until(0, 5 * coin(), b"one block left", &one(&k[0]), next + 1);
    let mut stale = lane_pool();
    stale.submit_foundation(short.clone(), &mut s).expect("mineable in the next block");
    assert_eq!(build_template(&stale, &mut s, &cb(12), 1_000).unwrap().items.foundation_payments, vec![short]);
    extend(&mut s, 1, 20);
    assert_eq!(stale.lane().foundation_len(), 1, "still queued: this is the template's own filter, not the lane's eviction");
    assert!(build_template(&stale, &mut s, &cb(13), 1_000).unwrap().items.foundation_payments.is_empty(), "expiry == the next height: omitted");
}

/// ⭐ **Acceptance: a payment of one base unit less than the floor is refused by name at admission, at plan time and in
/// `authenticate_branch`** (before a reorg's rewind, so nothing is deleted for it).
#[test]
fn story_8_7d_a_payment_under_the_one_agc_floor_is_refused_by_name_at_admission_at_plan_time_and_in_a_reorg_branch() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let under = pay(0, coin() - 1, b"under the floor", &one(&k[0]));
    let is_floor = |e: &AgcStateError| matches!(reason(e), E::BelowMinimum { amount, min } if *amount == coin() - 1 && *min == COIN);
    // Plan time: a template is judged.
    let err = s.preview_block_with_foundation(&cb(10), &[], std::slice::from_ref(&under), 1_000).unwrap_err();
    assert!(is_floor(&err), "{err:?}");
    // Admission: the lane's kind 5.
    let mut pool = lane_pool();
    match pool.submit_foundation(under.clone(), &mut s).unwrap_err() {
        AgcMempoolError::ItemRefused(e) => assert!(is_floor(&e), "{e:?}"),
        other => panic!("expected a verdict, got {other:?}"),
    }
    assert_eq!(pool.lane().foundation_len(), 0, "nothing invalid is stored");
    // `authenticate_branch`: a branch block carrying it is refused before any rewind. The fork is at height 1 of a chain of 3.
    extend(&mut s, 3, 20);
    let mut fork = started(ModelCheck::default());
    extend(&mut fork, 1, 20);
    let body = AgcBlockBody { coinbase: Some(cb(77)), foundation_payments: vec![under], ..Default::default() };
    let bad = mined(&fork, body, [0; 32]);
    let before = fingerprint(&s);
    let err = s.choose_fork(1, std::slice::from_ref(&bad)).map(|_| ()).unwrap_err();
    assert!(is_floor(&err), "{err:?}");
    assert_eq!(fingerprint(&s), before, "refused before the rewind: the chain is untouched");
    // And the floor itself is a payment.
    let at_floor = pay(0, coin(), b"at the floor", &one(&k[0]));
    s.preview_block_with_foundation(&cb(10), &[], std::slice::from_ref(&at_floor), 1_000).expect("1 AGC is a payment");
}

/// ⭐ **The Foundation's bytes are INSIDE Mechanism 3's 5 % share, at apply time (D-206 item 4), not only in the honest template.** 4
/// cancellations are 31,952 B of the 32,768 B budget and fit alone (Story 23.3, D-846: 113 of 132 B in 14,916 B of 15,000 B before); one Foundation payment of more than the
/// 816 B left takes the block over, and it is refused as `M3_BLOCK_SHARE` (the block's fault, before any signature is looked at). Removing the Foundation term from `judge_items` fails this test.
#[test]
fn story_8_7d_the_foundation_payments_bytes_count_against_the_five_percent_share_when_a_block_is_judged() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let cancels = |n: u32| -> Vec<SignedCancel> {
        (0..n)
            .map(|i| SignedCancel {
                // 16 cities: at most 8 each (`MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK`), so only the byte budget is near.
                terms: CancelTerms { code: [0x0C; 32], city: i % 16, commitment: [i as u8; 32] },
                signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
            })
            .collect()
    };
    let item_reason = |e: &AgcStateError| match e {
        AgcStateError::Item { reason, .. } => reason.to_string(),
        other => format!("{other:?}"),
    };
    // The control: 4 cancellations fit the 32,768 B budget (D-146, D-846) and are refused later, for their absent signatures.
    let alone = AgcBlockBody { coinbase: Some(cb(30)), cancels: cancels(4), ..Default::default() };
    let e = s.apply_block(&mined(&s, alone, [0; 32])).unwrap_err();
    assert!(item_reason(&e).contains("signature"), "4 cancellations pass the share: {e:?}");
    // One Foundation payment more, and the share is over: the budget is the first refusal. The payment is judged by its bytes alone before anything else, and it
    // is larger than the 816 B left (a 256 B purpose and one hybrid signature: 100 + 256 + 7,924 = 8,280 B).
    let p = pay(0, coin(), &[b'x'; 256], &one(&k[0]));
    assert!(p.wire_size() > 816, "{} B", p.wire_size());
    let with = AgcBlockBody { coinbase: Some(cb(31)), cancels: cancels(4), foundation_payments: vec![p], ..Default::default() };
    let before = fingerprint(&s);
    let e = s.apply_block(&mined(&s, with.clone(), [0; 32])).unwrap_err();
    assert!(item_reason(&e).contains("M3_BLOCK_SHARE"), "the Foundation's bytes are counted: {e:?}");
    assert!(e.is_the_blocks_fault());
    let e = s.preview_body(&with, 1_000).unwrap_err();
    assert!(item_reason(&e).contains("M3_BLOCK_SHARE"), "and a template is judged the same way: {e:?}");
    assert_eq!(fingerprint(&s), before);
}

/// ⭐ **Acceptance: the test route and the block route do not disagree on one block** (this test fails by name if they do). One block
/// carries an award and a Foundation payment: applied as a block by `apply_block`, and through the test entry that carries the payments
/// separately. Every row is the same, and the order is the frozen one (the Foundation's notes are the block's last leaves).
#[test]
fn story_8_7d_foundation_payment_the_test_route_and_the_block_route_agree_on_one_block() {
    let k = keys(1);
    let _g = install(&k, 1);
    let key = &signer().0;
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut s, mut twin) = (awardable(d1.path()), awardable(d2.path()));
    arm(&mut s);
    arm(&mut twin);
    let award = signed_c(1, 10 * COIN, key);
    let ps = [pay(0, 5 * coin(), b"one", &one(&k[0]))];
    let body = AgcBlockBody { coinbase: Some(cb(70)), awards: vec![award.clone()], foundation_payments: ps.to_vec(), ..Default::default() };
    let preview = s.preview_body(&body, 1_000).expect("the template is judged in the block's order");
    let mut header = header_for(&s, preview.note_root, preview.body_root);
    mine(&mut header, false);
    let block = AgcBlock { header, body };

    let first = s.notes().unwrap().next_index();
    let applied = s.apply_block(&block).expect("the block route");
    let mut bare = block.clone();
    bare.body.foundation_payments.clear();
    let via_test = twin.apply_block_with_foundation_payments(&bare, &ps).expect("the test route");
    assert_eq!(applied.leaves_appended, via_test.leaves_appended);
    assert_eq!(applied.coinbase_amount, via_test.coinbase_amount, "the Foundation's fees join the block's fees on both");
    assert_same_rows(&s.snapshot().unwrap(), &twin.snapshot().unwrap(), "the two routes");
    assert_eq!(fingerprint(&s), fingerprint(&twin));
    // The award landed (a city item) and the Foundation's note is the last leaf of the block.
    assert!(s.awards().unwrap().get(&award.terms.commitment).unwrap().is_some());
    assert_eq!(s.notes().unwrap().next_index(), first + applied.leaves_appended as u64, "a matured coinbase's leaf, if any, and the Foundation's one");
    let record = s.record(applied.height).unwrap().unwrap();
    let offsets: Vec<u32> = record.public_notes.iter().map(|n| n.offset).collect();
    assert!(offsets.windows(2).all(|w| w[0] < w[1]), "the notes are in leaf order: {offsets:?}");
    assert_eq!(record.public_notes.last().expect("a public note").opening.amount, ps[0].amount, "the Foundation's note is last");
    assert_eq!(s.foundation().unwrap().paid(), 1);
}

/// ⭐ **Acceptance: a Foundation payment never delays or evicts an ordinary one.** The pool holds more ordinary payments than a block can
/// take, and the Foundation's lane holds a run: the template's ordinary payments are exactly those it picks with no Foundation payment
/// pending, and the Foundation's go in LAST (a separate list), at most `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` of them, in `seq` order.
#[test]
fn story_8_7d_a_full_block_loses_no_ordinary_payment_to_a_foundation_payment_and_the_template_takes_the_run_last() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    extend(&mut s, 2, 10);
    let root = root_now(&s);
    let (mut plain, mut with) = (lane_pool(), lane_pool());
    for n in 0..120u64 {
        plain.submit(payment(n, root), &s).expect("an ordinary payment");
        with.submit(payment(n, root), &s).expect("an ordinary payment");
    }
    // Rich fees (far over any marginal width penalty), so the Foundation's payments genuinely fit and the assertions below are not vacuous.
    let rich = |seq: u64| {
        let mut p = pay(seq, 5 * coin(), b"queued", &one(&k[0]));
        p.fee = 100 * coin();
        p.signatures = vec![(0, k[0].sign(&p.digest(&crate::chain_storage::chain_binding::test_genesis())).to_bytes())];
        p
    };
    let run: Vec<_> = (0..3).map(rich).collect();
    for p in &run {
        with.submit_foundation(p.clone(), &mut s).expect("a contiguous run from `paid`");
    }
    let before = fingerprint(&s);
    let t_plain = build_template(&plain, &mut s, &cb(60), 1_000).unwrap();
    let t_with = build_template(&with, &mut s, &cb(60), 1_000).unwrap();
    assert!(t_plain.payments.len() < 120, "the block is full: the pool holds more than it takes ({})", t_plain.payments.len());
    let nullifiers = |t: &crate::agc_service::AgcTemplate| t.payments.iter().map(|p| p.nullifier).collect::<Vec<_>>();
    assert_eq!(nullifiers(&t_with), nullifiers(&t_plain), "no ordinary payment is delayed, dropped or reordered for a Foundation payment");
    assert!(t_plain.items.foundation_payments.is_empty());
    assert_eq!(fingerprint(&s), before, "a template changes nothing");
    // Whatever the Foundation's go in, they are the first of the run, in `seq` order, and no more than the per-block rate.
    let carried = &t_with.items.foundation_payments;
    assert!(!carried.is_empty(), "the rich-fee case: the Foundation's payments DO fit, so the checks below are not vacuous");
    assert!(carried.len() <= phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK);
    assert_eq!(carried.as_slice(), &run[..carried.len()]);
    // The block the template describes applies, and the Foundation's payments are its last list.
    let mut header = header_for(&s, t_with.preview.note_root, t_with.preview.body_root);
    mine(&mut header, false);
    let body = AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
        coinbase: Some(t_with.coinbase),
        payments: t_with.payments.clone(),
        awards: t_with.items.awards.clone(),
        stage_actions: t_with.items.stage_actions.clone(),
        cancels: t_with.items.cancels.clone(),
        foundation_payments: carried.clone(),
        term_items: t_with.items.term_items.clone(),
        two_input_payments: t_with.two_input_payments.clone(),
    };
    s.apply_block(&AgcBlock { header, body }).expect("the template's block applies");
    assert_eq!(s.foundation().unwrap().paid(), carried.len() as u64);
}

/// The lane's kind 5: `seq` is checked at admission (it must be `paid` plus the run already pending), a repeat is pending, a bad
/// signature never gets in, the Foundation's quota is its own (it takes no city's slot and a full one refuses without evicting), and what a
/// block mines leaves.
#[test]
fn story_8_7d_the_lane_admits_kind_5_by_seq_in_its_own_quota_and_a_mined_payment_leaves() {
    let k = keys(2);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let mut pool = lane_pool();
    let p = |seq: u64| pay(seq, 5 * coin(), b"purpose", &one(&k[0]));
    // `seq` is checked at admission: a skip, then the run in order, a repeat, a signature that is not the signer's.
    let skip = pool.submit_foundation(p(1), &mut s).unwrap_err();
    assert!(matches!(&skip, AgcMempoolError::ItemRefused(e) if matches!(reason(e), E::WrongSequence { expected: 0, got: 1 })), "{skip:?}");
    pool.submit_foundation(p(0), &mut s).unwrap();
    pool.submit_foundation(p(1), &mut s).unwrap();
    assert!(matches!(pool.submit_foundation(p(0), &mut s), Err(AgcMempoolError::ItemPending)));
    let forged = pay(2, 5 * coin(), b"purpose", &one(&k[1]));
    let e = pool.submit_foundation(forged, &mut s).unwrap_err();
    assert!(matches!(&e, AgcMempoolError::ItemRefused(e) if matches!(reason(e), E::BadSignature { index: 0 })), "{e:?}");
    assert_eq!((pool.lane().foundation_len(), pool.lane().len()), (2, 0), "the Foundation's run is not a city item");
    // A peer's offer is charged to its budget like any item's, then admitted on the merits.
    pool.submit_foundation_from(&Origin::Peer(b"wallet".to_vec()), p(2), &mut s, 0).unwrap();
    assert_eq!(pool.lane().budget().tracked_senders(), 1);

    // Its own quota: full refuses by name and evicts nothing (a Foundation payment displaces nothing, and nothing displaces it).
    let mut small_lane = lane_pool();
    small_lane.set_lane_for_test(ItemLane::new().with_foundation_quota(2));
    small_lane.submit_foundation(p(0), &mut s).unwrap();
    small_lane.submit_foundation(p(1), &mut s).unwrap();
    assert!(matches!(small_lane.submit_foundation(p(2), &mut s), Err(AgcMempoolError::FoundationLaneFull)));
    assert_eq!(small_lane.lane().foundation_len(), 2);

    // Mined: a template carries the first (one a block since Story 17.16), the block applies, and the lane keeps the ones that still follow.
    let t = build_template(&pool, &mut s, &cb(62), 1_000).unwrap();
    assert_eq!(t.items.foundation_payments, vec![p(0)]);
    let mut header = header_for(&s, t.preview.note_root, t.preview.body_root);
    mine(&mut header, false);
    let body = AgcBlockBody { coinbase: Some(t.coinbase), foundation_payments: t.items.foundation_payments.clone(), ..Default::default() };
    s.apply_block(&AgcBlock { header, body }).unwrap();
    assert_eq!(pool.revalidate_foundation(&mut s).unwrap(), 1, "the one the block mined leaves");
    assert_eq!(pool.lane().foundation_payments(), vec![p(1), p(2)], "and the run that now follows stays");
}

/// `revalidate_foundation`: a payment older than `LANE_MAX_AGE_BLOCKS` leaves (aged), and the run is CUT at the first payment the apply's checks
/// would now refuse (`ItemRefused`): here a boundary's decay leaves the balance short of the second payment of a run that exactly spent it.
#[test]
fn story_8_7d_revalidate_foundation_ages_a_payment_out_and_cuts_the_run_at_a_refusal() {
    use crate::agc_service::item_lane::LANE_MAX_AGE_BLOCKS;
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let mut pool = lane_pool();
    // The cut: p0 takes about half the balance, p1 the rest (to the base unit), so both are admitted; the boundary at height 10 decays the balance.
    let b0 = balance(&s);
    let probe = pay(0, coin(), b"cut", &one(&k[0]));
    let half = u64::try_from(b0 / 2 - u128::from(probe.fee)).unwrap();
    let p0 = pay(0, half, b"cut", &one(&k[0]));
    let rest = u64::try_from(b0 - u128::from(p0.amount) - u128::from(p0.fee) - u128::from(probe.fee)).unwrap();
    let p1 = pay(1, rest, b"cut", &one(&k[0]));
    assert_eq!(u128::from(p0.amount) + u128::from(p0.fee) + u128::from(p1.amount) + u128::from(p1.fee), b0, "the run spends the balance exactly");
    pool.submit_foundation(p0.clone(), &mut s).unwrap();
    pool.submit_foundation(p1.clone(), &mut s).unwrap();
    assert_eq!(pool.revalidate_foundation(&mut s).unwrap(), 0, "nothing changed yet");
    extend(&mut s, 10, 10);
    assert!(balance(&s) < b0, "the boundary decayed the balance");
    assert_eq!(pool.revalidate_foundation(&mut s).unwrap(), 1, "the second no longer fits: the run is cut there");
    assert_eq!(pool.lane().foundation_payments(), vec![p0], "the first still follows and still fits");

    // The age: a payment admitted now is gone after LANE_MAX_AGE_BLOCKS + 1 more blocks, counted as dropped.
    let mut s = started(ModelCheck::default());
    let mut pool = lane_pool();
    pool.submit_foundation(pay(0, coin(), b"ages", &one(&k[0])), &mut s).unwrap();
    extend(&mut s, LANE_MAX_AGE_BLOCKS + 1, 1_000);
    assert_eq!(pool.revalidate_foundation(&mut s).unwrap(), 1);
    assert_eq!(pool.lane().foundation_len(), 0);
}

/// Story 12.9, at the lane: a queued payment whose `expiry_height` the next block reaches leaves on `revalidate_foundation`, and the lane
/// refuses a payment already at or past it by name. The lane judges at `tip + 1`, the height of the block a template would build.
#[test]
fn story_12_9_revalidate_foundation_drops_a_payment_the_next_block_would_expire_and_submit_refuses_one() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let mut pool = lane_pool();
    let tip = s.tip_height().unwrap().unwrap();
    let expiring = |expiry_height: u64| {
        let mut p = pay(0, coin(), b"expires", &one(&k[0]));
        p.expiry_height = expiry_height;
        let digest = p.digest(&crate::chain_storage::chain_binding::test_genesis());
        p.signatures = vec![(0, k[0].sign(&digest).to_bytes())];
        p
    };
    // Expiry at tip + 3: admitted now (the next block is tip + 1), still held after one block, gone once the next block would be tip + 3.
    pool.submit_foundation(expiring(tip + 3), &mut s).unwrap();
    extend(&mut s, 1, 1_000);
    assert_eq!(pool.revalidate_foundation(&mut s).unwrap(), 0, "the next block is tip + 2, below the expiry");
    extend(&mut s, 1, 2_000);
    assert_eq!(pool.revalidate_foundation(&mut s).unwrap(), 1, "the next block is the expiry height: the payment leaves");
    assert_eq!(pool.lane().foundation_len(), 0);
    // And one already at the next block's height never gets in.
    let next = s.tip_height().unwrap().unwrap() + 1;
    let e = pool.submit_foundation(expiring(next), &mut s).unwrap_err();
    assert!(matches!(&e, AgcMempoolError::ItemRefused(e) if matches!(reason(e), E::Expired { .. })), "{e:?}");
    pool.submit_foundation(expiring(next + 1), &mut s).expect("one block earlier than its expiry is admitted");
}

/// ⭐ **Review law (the Story 2.18 pattern): a reorg across a Foundation payment, an award and a cancellation restores `paid`, the
/// balance and the lane.** Two blocks carry (award + payment) and (cancellation + payment); both are rewound by a heavier-looking branch
/// that carries none of them; every counter is back, a payment queued behind them is DROPPED (not held) once `paid` moves, and the two
/// abandoned payments are offered back and then mined again by a template.
#[test]
fn story_8_7d_a_reorg_across_a_foundation_payment_an_award_and_a_cancel_restores_paid_the_balance_and_the_lane() {
    let k = keys(1);
    let _g = install(&k, 1);
    let key = &signer().0;
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (mut s, mut alt) = (awardable(d1.path()), awardable(d2.path()));
    arm(&mut s);
    arm(&mut alt);
    let (pre, pre_rows) = (fingerprint(&s), s.snapshot().unwrap());
    let (b0, tip0) = (balance(&s), s.tip_height().unwrap().unwrap());

    let award = signed_c(1, 10 * COIN, key);
    let p = |seq: u64| pay(seq, 5 * coin(), b"purpose", &one(&k[0]));
    // Block A: the award and the first payment. Block B: the cancellation of the award and the second payment.
    let body_a = AgcBlockBody { coinbase: Some(cb(70)), awards: vec![award.clone()], foundation_payments: vec![p(0)], ..Default::default() };
    let a = {
        let preview = s.preview_body(&body_a, 1_000).unwrap();
        let mut header = header_for(&s, preview.note_root, preview.body_root);
        mine(&mut header, false);
        AgcBlock { header, body: body_a }
    };
    s.apply_block(&a).unwrap();
    let body_b = AgcBlockBody {
        coinbase: Some(cb(71)),
        cancels: vec![cancel_of(&award, key)],
        foundation_payments: vec![p(1)],
        ..Default::default()
    };
    let b = {
        let preview = s.preview_body(&body_b, 1_000).unwrap();
        let mut header = header_for(&s, preview.note_root, preview.body_root);
        mine(&mut header, false);
        AgcBlock { header, body: body_b }
    };
    s.apply_block(&b).unwrap();
    assert_eq!(s.foundation().unwrap().paid(), 2);
    assert!(balance(&s) < b0);
    assert_ne!(fingerprint(&s), pre);

    // A payment queued behind them (seq 2) sits in the lane.
    let mut pool = lane_pool();
    pool.submit_foundation(p(2), &mut s).expect("seq 2 follows the two paid");

    // The competing branch carries none of it: three empty blocks from the same fork point.
    let branch: Vec<AgcBlock> = (0..3u64)
        .map(|i| {
            let blk = build(&mut alt, Build::new(Vec::new(), 200 + i));
            alt.apply_block(&blk).unwrap();
            blk
        })
        .collect();
    reorg_in_tests(&mut s, tip0, &branch).expect("the reorg");
    arm(&mut s);
    assert_eq!(s.foundation().unwrap().paid(), 0, "paid is back");
    assert_eq!(balance(&s), b0, "and so is the balance (the branch minted no Foundation payment)");
    assert!(s.foundation().unwrap().payment_record(0).unwrap().is_none() && s.foundation().unwrap().payment_record(1).unwrap().is_none());
    assert!(s.awards().unwrap().get(&award.terms.commitment).unwrap().is_none(), "the award went with its block");

    // The lane: the queued payment no longer follows `paid`, so it is dropped, not held; the abandoned payments come back in order.
    assert_eq!(pool.revalidate_foundation(&mut s).unwrap(), 1, "seq 2 does not follow paid = 0");
    assert_eq!(pool.lane().foundation_len(), 0);
    let back = pool.readd_items(&mut s, &[a.clone(), b.clone()]).unwrap();
    assert_eq!(pool.lane().foundation_payments(), vec![p(0), p(1)], "both abandoned payments are offered back, in `seq` order");
    assert_eq!(back.skipped, 1, "the cancellation of an award the new chain does not hold is skipped");
    let t = build_template(&pool, &mut s, &cb(63), 1_000).unwrap();
    assert_eq!(t.items.foundation_payments, vec![p(0)], "one a block, in `seq` order");

    // The state the reorg restored is the state of a node that never saw the payments, award or cancel, on every row; and the Foundation's own
    // rows (no boundary was crossed) are exactly the pre-state's.
    assert_eq!(fingerprint(&s), fingerprint(&alt), "the reorged node equals a node that only ever saw the branch");
    assert_same_rows(&s.snapshot().unwrap(), &alt.snapshot().unwrap(), "after the reorg");
    let foundation_rows = |rows: Vec<(AgcTable, Vec<u8>, Vec<u8>)>| rows.into_iter().filter(|r| r.0 == AgcTable::Foundation).collect::<Vec<_>>();
    assert_eq!(foundation_rows(s.snapshot().unwrap()), foundation_rows(pre_rows), "the Foundation's rows are the pre-state's");
    assert_ne!(fingerprint(&s), pre, "three blocks later, so the chain moved on");
}

/// Under the feature, a node on any network but LocalNet refuses to start BEFORE a database opens (the `failpoints` precedent): the host's
/// `start` is refused by name and not so much as a directory is made. Compiled only with `--features localnet-foundation-signer`.
#[cfg(feature = "localnet-foundation-signer")]
#[test]
fn story_8_7d_the_localnet_signer_feature_refuses_to_start_on_another_network_before_any_database_opens() {
    use tari_common::configuration::Network;
    use crate::chain_storage::agc_selector::{ChainModelError, ChainModelHost};
    for network in [Network::TestNet, Network::MainNet] {
        let dir = tempfile::tempdir().unwrap();
        let rules = BaseNodeConsensusManager::builder(network)
            .add_consensus_constants(ConsensusConstantsBuilder::new(network).build())
            .build()
            .expect("rules");
        let e = ChainModelHost::start(network, rules, dir.path(), LMDBConfig::default(), crate::proof_of_work::randomx_factory::RandomXFactory::default()).err().expect("refused");
        assert!(
            matches!(&e, ChainModelError::State(AgcStateError::Foundation(FoundationStoreError::LocalnetSignerOffLocalnet(_)))),
            "{network:?}: {e:?}"
        );
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0, "{network:?}: nothing was created before the refusal");
    }
}

// Story 23.4 (D-844 item 7, DW-1424): the pending run and the hybrid signature. Re-judging the run reads the memory of passes, and a second
// valid signature over a payment is never a second payment.

/// **A junk submission costs its own checks only.** Counted: the Ed25519 checks of the cheap pass and the SLH-DSA verifications. Without the
/// memory of passes, each offer below would re-verify the three payments already pending.
#[test]
fn story_23_4_a_junk_payment_does_not_re_verify_the_pending_run() {
    reset_signature_memory(); // this thread's memory only
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let mut pool = lane_pool();
    let p = |seq: u64| pay(seq, 5 * coin(), b"purpose", &one(&k[0]));
    let counts = || (signature_verify_calls(), slh_dsa_verifications());
    let cost_since = |before: (u64, u64)| (counts().0 - before.0, counts().1 - before.1);
    for seq in 0..3 {
        let before = counts();
        pool.submit_foundation(p(seq), &mut s).unwrap();
        assert_eq!(cost_since(before), (1, 1), "payment {seq}: its own signature, none of the {seq} pending ones");
    }
    // Junk in the Ed25519 half: one Ed25519 check, no SLH-DSA at all.
    let mut junk_ed = p(3);
    junk_ed.signatures[0].1[3] ^= 1;
    // A true Ed25519 half beside junk in the SLH-DSA half: one of each.
    let mut junk_slh = p(3);
    junk_slh.signatures[0].1[100] ^= 1;
    for (what, junk, cost) in [("Ed25519", junk_ed, (1, 0)), ("SLH-DSA", junk_slh, (1, 1))] {
        for origin in [Origin::Local, Origin::Peer(b"stranger".to_vec())] {
            let before = counts();
            let e = pool.submit_foundation_from(&origin, junk.clone(), &mut s, 0).unwrap_err();
            assert!(matches!(&e, AgcMempoolError::ItemRefused(e) if matches!(reason(e), E::BadSignature { index: 0 })), "{what}: {e:?}");
            assert_eq!(cost_since(before), cost, "junk in the {what} half, beside three pending payments");
        }
    }
    assert_eq!(pool.lane().foundation_len(), 3);
}

#[test]
fn story_23_4_a_second_valid_signature_does_not_apply_a_payment_twice() {
    reset_signature_memory();
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let mut pool = lane_pool();
    let first = pay(0, 5 * coin(), b"purpose", &one(&k[0]));
    let mut second = first.clone();
    second.signatures[0].1 = hybrid_sign(
        &k[0].0.ed_seed,
        &k[0].0.slh_seed_material,
        &first.digest(&crate::chain_storage::chain_binding::test_genesis()),
    );
    assert_ne!(second.signatures, first.signatures, "the same payment under another signature");
    s.check_foundation_chain(std::slice::from_ref(&second)).expect("and that signature is valid");

    // Pending: the lane holds one payment per `seq`, and refuses the other copy by a lookup.
    pool.submit_foundation(first.clone(), &mut s).unwrap();
    let before = slh_dsa_verifications();
    assert!(matches!(pool.submit_foundation(second.clone(), &mut s), Err(AgcMempoolError::ItemPending)));
    assert_eq!(slh_dsa_verifications(), before);
    assert_eq!(pool.lane().foundation_len(), 1);

    // Applied: charged once.
    let start = balance(&s);
    let block = build_fp(&mut s, std::slice::from_ref(&first), 10);
    s.apply_block(&block).expect("the payment applies");
    let after = balance(&s);
    assert_eq!(start - after, u128::from(first.amount) + u128::from(first.fee));
    // The other copy is a replay of `seq` 0 everywhere, before any signature of it is looked at.
    let before = slh_dsa_verifications();
    let mut late = lane_pool();
    let e = late.submit_foundation(second.clone(), &mut s).unwrap_err();
    assert!(matches!(&e, AgcMempoolError::ItemRefused(e) if matches!(reason(e), E::WrongSequence { expected: 1, got: 0 })), "{e:?}");
    let replay = AgcBlockBody { coinbase: Some(cb(11)), foundation_payments: vec![second], ..Default::default() };
    let e = s.apply_block(&mined(&s, replay, [0; 32])).unwrap_err();
    assert!(matches!(reason(&e), E::WrongSequence { expected: 1, got: 0 }), "{e:?}");
    assert_eq!(slh_dsa_verifications(), before);
    assert_eq!((balance(&s), s.foundation().unwrap().paid()), (after, 1), "nothing is applied or charged a second time");
}

/// A Foundation payment with nothing pending draws the full budget only if its Ed25519 halves pass.
#[test]
fn a_foundation_payment_with_a_wrong_ed25519_half_draws_only_a_cheap_check() {
    use crate::agc_service::item_lane::{ITEM_CHEAP_GLOBAL_BURST as CHEAP, ITEM_GLOBAL_BURST as FULL};
    reset_signature_memory();
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = started(ModelCheck::default());
    let mut pool = lane_pool();
    let from = Origin::Peer(b"stranger".to_vec());
    let good = pay(0, 5 * coin(), b"purpose", &one(&k[0]));
    let mut junk_ed = good.clone();
    junk_ed.signatures[0].1[3] ^= 1;
    let mut junk_slh = good.clone();
    junk_slh.signatures[0].1[100] ^= 1;
    for (junk, left) in [(junk_ed, (FULL, CHEAP - 1)), (junk_slh, (FULL - 1, CHEAP - 2))] {
        let e = pool.submit_foundation_from(&from, junk, &mut s, 0).unwrap_err();
        assert!(matches!(&e, AgcMempoolError::ItemRefused(e) if matches!(reason(e), E::BadSignature { index: 0 })), "{e:?}");
        assert_eq!(pool.lane().budget().checks_left(), left);
    }
    pool.submit_foundation_from(&from, good, &mut s, 0).expect("the genuine payment");
    assert_eq!(pool.lane().budget().checks_left(), (FULL - 2, CHEAP - 3));
}
