// Copyright 2026. The AggoraCoin Project
//
// Story 16.22 (D-805 section 6): **a payment of a pooled note that is a CONFLICT is verified once, held beside the pool and relayed once; a proof
// variant is the same payment; nothing here moves a consensus rule.** Fixtures are Story 2.6c's (`ModelCheck`, `payment`, `extend`, `started`).
//   cd node && cargo test --release -p tari_core --lib story_16_22 -- --test-threads=1
use std::sync::Arc;

use super::*;
use crate::{
    agc_service::{same_payment_by_fields, AgcMempool, AgcMempoolError, Origin, MAX_HELD_CONFLICTS},
    chain_storage::chain_model_driver::{ChainModelDriver, DrivenPendingIs, PaymentSubmitError},
    validation::payment::{AnyPayment, MempoolRejectReason, TwoInputPayment},
};

fn peer(n: u32) -> Origin<Vec<u8>> {
    Origin::Peer(n.to_be_bytes().to_vec())
}

fn one(p: PaymentTransaction) -> AnyPayment {
    AnyPayment::One(p)
}

fn good(n: u64, root: Field) -> PaymentTransaction {
    PaymentTransaction { proof: proof_of(1), ..payment(n, root) }
}

/// The same note (same nullifier) with a different fee: a conflict, whose proof the stand-in check accepts.
fn conflict_of(n: u64, root: Field, fee: u64) -> PaymentTransaction {
    PaymentTransaction { fee, proof: proof_of(2), ..payment(n, root) }
}

fn rig(check: ModelCheck) -> (AgcChainState<ModelCheck>, AgcMempool<ModelCheck>, Field) {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let root = root_now(&s);
    (s, AgcMempool::new(check), root)
}

fn is_nullifier_conflict(r: &Result<crate::agc_service::SubmitOutcome, AgcMempoolError>) -> bool {
    matches!(r, Err(AgcMempoolError::Pool(MempoolRejectReason::NullifierConflict)))
}

// ---- T1: same or conflict, by fields -----------------------------------------------------------------------------------------

#[test]
fn story_16_22_a_proof_variant_is_the_same_payment_and_each_single_field_change_is_a_conflict() {
    let root = small(9);
    let base = payment(1, root);
    let variant = PaymentTransaction { proof: proof_of(77), ..base.clone() };
    assert!(same_payment_by_fields(&one(base.clone()), &one(variant)), "a proof variant is the same payment (DW-711)");
    assert!(same_payment_by_fields(&one(base.clone()), &one(base.clone())));
    let changed = [
        PaymentTransaction { root: small(10), ..base.clone() },
        PaymentTransaction { epoch: 1, ..base.clone() },
        // Story 24.7a P4: removed, the age is gone.
        PaymentTransaction { city: 1, ..base.clone() },
        PaymentTransaction { fee: base.fee + 1, ..base.clone() },
        PaymentTransaction { owed: 1, ..base.clone() },
        PaymentTransaction { nullifier: small(5), ..base.clone() },
        PaymentTransaction { out0: small(5), ..base.clone() },
        PaymentTransaction { out1: small(5), ..base.clone() },
        PaymentTransaction { carried: PairCarried { ct0: [0xAA; CT_LEN], ..base.carried.clone() }, ..base.clone() },
        PaymentTransaction { carried: PairCarried { tag0: [base.carried.tag0[0] ^ 1, 0, 0, 0], ..base.carried.clone() }, ..base.clone() },
        PaymentTransaction { carried: PairCarried { ct1: [0xAA; CT_LEN], ..base.carried.clone() }, ..base.clone() },
        PaymentTransaction { carried: PairCarried { tag1: [base.carried.tag1[0] ^ 1, 0, 0, 0], ..base.carried.clone() }, ..base.clone() },
        PaymentTransaction { carried: PairCarried { trailer: Some(Box::new([7; 800])), ..base.carried.clone() }, ..base.clone() },
    ];
    for (i, c) in changed.into_iter().enumerate() {
        assert!(!same_payment_by_fields(&one(base.clone()), &one(c)), "field change {i} is a conflict");
    }
    let t = two_input(1, root);
    let t_variant = TwoInputPayment { proof: proof_of(77), ..t.clone() };
    assert!(same_payment_by_fields(&AnyPayment::Two(t.clone()), &AnyPayment::Two(t_variant)));
    assert!(!same_payment_by_fields(&AnyPayment::Two(t.clone()), &AnyPayment::Two(TwoInputPayment { fee: t.fee + 1, ..t.clone() })));
    assert!(!same_payment_by_fields(&AnyPayment::Two(t), &one(base)), "the shapes are never the same payment");
}

// ---- T2: hold one conflict, relay it once ------------------------------------------------------------------------------------

/// The matrix rows "a conflict with a valid proof" and "1,000 further conflicts": the first conflict costs ONE verification and is held; every
/// later one (and a proof variant of the pooled payment) is refused by a lookup, so the verification count does not move.
#[test]
fn story_16_22_a_thousand_conflicts_cost_one_verification_and_one_hold() {
    let check = ModelCheck::default();
    let (s, mut pool, root) = rig(check.clone());
    let pooled = good(1, root);
    assert!(pool.submit_or_hold_conflict(&peer(1), pooled.clone(), &s, 1_000).result.is_ok());
    assert_eq!(check.calls.get(), 1);

    // A proof variant of the pooled payment: the same payment; not held, no proof work.
    let variant = PaymentTransaction { proof: proof_of(9), ..pooled.clone() };
    let out = pool.submit_or_hold_conflict(&peer(2), variant, &s, 1_000);
    assert!(is_nullifier_conflict(&out.result) && !out.held);
    assert_eq!((check.calls.get(), pool.conflicts().len()), (1, 0));

    // The conflict: verified once, held, reported held.
    let out = pool.submit_or_hold_conflict(&peer(2), conflict_of(1, root, 900_000), &s, 1_000);
    assert!(out.result.is_ok() && out.held, "{:?}", out.result);
    assert_eq!((check.calls.get(), pool.conflicts().len()), (2, 1));
    assert!(pool.conflicts().holds(&pooled.nullifier));
    assert_eq!(pool.len(), 1, "the conflict is held BESIDE the pool, never in it");
    assert_eq!(pool.pool().ordered().count(), 1, "a template takes only pooled payments");

    // 1,000 further conflicts, from 1,000 senders: each refused before any proof work, none held, none relayed.
    for i in 0..1_000u32 {
        let out = pool.submit_or_hold_conflict(&peer(100 + i), conflict_of(1, root, 900_001 + u64::from(i)), &s, 1_000);
        assert!(is_nullifier_conflict(&out.result) && !out.held, "conflict {i}: {:?}", out.result);
    }
    assert_eq!(check.calls.get(), 2, "1,000 more conflicts: the verification count rose by zero");
    assert_eq!(pool.conflicts().len(), 1);
    // A proof variant of the HELD conflict is refused as well.
    let out = pool.submit_or_hold_conflict(&peer(7), PaymentTransaction { proof: proof_of(8), ..conflict_of(1, root, 900_000) }, &s, 1_000);
    assert!(!out.held);
    assert_eq!(check.calls.get(), 2);
}

/// A conflict whose proof fails is junk: scored to its sender exactly as `submit_from` would, never held.
#[test]
fn story_16_22_a_conflict_with_an_invalid_proof_is_junk_scored_to_its_sender_and_not_held() {
    let check = ModelCheck { refuse_proof_first_byte: Some(0xFF), ..ModelCheck::default() };
    let (s, mut pool, root) = rig(check.clone());
    pool.submit_or_hold_conflict(&peer(1), good(1, root), &s, 1_000);
    let before = check.calls.get();
    let junk = PaymentTransaction { fee: 900_000, proof: proof_of(0xFF), ..payment(1, root) };
    let out = pool.submit_or_hold_conflict(&peer(5), junk, &s, 1_000);
    assert!(matches!(out.result, Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed))), "{:?}", out.result);
    assert!(!out.held && pool.conflicts().is_empty());
    assert_eq!(check.calls.get(), before + 1);
    // The same sender's later junk conflicts are scored until it is dropped: its fourth bad proof drops it (as in `submit_from`).
    let mut dropped = false;
    for i in 0..6u64 {
        let out = pool.submit_or_hold_conflict(&peer(5), PaymentTransaction { fee: 900_001 + i, proof: proof_of(0xFF), ..payment(1, root) }, &s, 1_000);
        dropped |= format!("{:?}", out.action).contains("Drop");
    }
    assert!(dropped, "a sender of junk conflicts is scored down like any junk sender");
}

/// An honest relayer is not punished: it relays many verified conflicts (one per pooled nullifier) and is never scored, never dropped.
#[test]
fn story_16_22_a_peer_that_relays_verified_conflicts_is_not_scored() {
    let check = ModelCheck::default();
    let (s, mut pool, root) = rig(check.clone());
    for n in 1..=6u64 {
        pool.submit_or_hold_conflict(&peer(1), good(n, root), &s, 1_000);
    }
    let relayer = peer(9);
    for n in 1..=6u64 {
        let out = pool.submit_or_hold_conflict(&relayer, conflict_of(n, root, 900_000 + n), &s, 1_000 + n);
        assert!(out.held, "conflict {n}: {:?}", out.result);
        assert_eq!(format!("{:?}", out.action), "Keep", "an honest relayer is never dropped");
    }
    assert_eq!(pool.conflicts().len(), 6);
    // The refusals it gets afterwards (a second conflict for a held nullifier) are plain refusals, not scored either.
    let out = pool.submit_or_hold_conflict(&relayer, conflict_of(1, root, 950_000), &s, 2_000);
    assert!(is_nullifier_conflict(&out.result));
    assert_eq!(format!("{:?}", out.action), "Keep");
}

/// A conflict is dropped with the pooled payment: mined, evicted, or after a reorg.
#[test]
fn story_16_22_a_held_conflict_is_dropped_when_its_nullifier_leaves_the_pool() {
    // mined
    let (mut s, mut pool, root) = rig(ModelCheck::default());
    let (p1, p2) = (good(1, root), good(2, root));
    pool.submit_or_hold_conflict(&peer(1), p1.clone(), &s, 1_000);
    pool.submit_or_hold_conflict(&peer(1), p2.clone(), &s, 1_000);
    assert!(pool.submit_or_hold_conflict(&peer(2), conflict_of(1, root, 900_000), &s, 1_000).held);
    assert!(pool.submit_or_hold_conflict(&peer(2), conflict_of(2, root, 900_000), &s, 1_000).held);
    let block = build(&mut s, Build::new(vec![p1.clone()], 50));
    s.apply_block(&block).unwrap();
    pool.on_block_applied(&s).unwrap();
    assert!(!pool.conflicts().holds(&p1.nullifier), "the mined payment's conflict is gone");
    assert!(pool.conflicts().holds(&p2.nullifier), "the other stays");
    // after a reorg revalidation (the path every reorg takes first)
    let block = build(&mut s, Build::new(vec![p2.clone()], 60));
    s.apply_block(&block).unwrap();
    pool.on_reorg(&s, &[]).unwrap();
    assert!(pool.conflicts().is_empty());

    // evicted: a pool that holds one payment, and a higher-fee payment takes its slot
    let (s, _, root) = rig(ModelCheck::default());
    let one_payment = u128::from(good(1, root).wire_size());
    let mut pool = AgcMempool::with_byte_limit(ModelCheck::default(), one_payment);
    let cheap = PaymentTransaction { fee: 800_000, ..good(1, root) };
    pool.submit_or_hold_conflict(&peer(1), cheap, &s, 1_000);
    assert!(pool.submit_or_hold_conflict(&peer(2), conflict_of(1, root, 700_000), &s, 1_000).held);
    let rich = PaymentTransaction { fee: 5_000_000, ..good(2, root) };
    let out = pool.submit_or_hold_conflict(&peer(3), rich, &s, 1_000);
    assert!(out.result.is_ok(), "{:?}", out.result);
    assert!(pool.conflicts().is_empty(), "the evicted payment's conflict left with it");
}

#[test]
fn story_16_22_a_payment_of_a_note_the_pool_does_not_hold_is_an_ordinary_submission() {
    let check = ModelCheck::default();
    let (s, mut pool, root) = rig(check.clone());
    let out = pool.submit_or_hold_conflict(&peer(1), good(3, root), &s, 1_000);
    assert!(out.result.is_ok() && !out.held);
    assert_eq!(pool.len(), 1);
    assert!(pool.conflicts().is_empty());
    assert!(MAX_HELD_CONFLICTS <= crate::agc_service::payment_conflict::POOL_ENTRY_BOUND);
}

/// A held conflict always has a pooled nullifier to be pruned by: the table refuses an empty key list (a debug assertion), and a held entry
/// leaves as soon as its one nullifier does.
#[test]
#[cfg(debug_assertions)]
#[should_panic(expected = "never be pruned")]
fn story_16_22_the_table_refuses_a_hold_with_no_pooled_nullifier() {
    let mut t = crate::agc_service::ConflictTable::new();
    t.insert(one(payment(1, small(1))), Vec::new());
}

// ---- the host's submit path and status read, over the stand-in verifier -----------------------------------------------------
//
// The host builds its own `PaymentValidator` (real proofs), which these tests cannot prove for; they call the host's own functions
// (`submit_payment`, `pending_detail`) over a state and pool whose validator is the stand-in, which is the whole of what the host's arm does
// before it publishes: it publishes when the answer is `Ok` OR the conflict was held. The ten-node leg is the orchestrator's.

fn sealed(p: PaymentTransaction) -> PaymentTransaction {
    p.sealed_standin()
}

/// The pooled payment is relayed (answer Ok); a conflict is answered as a refusal that says it was held and reported held (the arm relays it
/// once, from the sender that offered it); a flood of further conflicts is a plain `NullifierConflict`, never held; the status read says
/// pending-is-this / pending-is-other and conflict-seen.
#[test]
fn story_16_22_the_hosts_submit_path_holds_one_conflict_and_the_status_read_says_which_payment_is_pooled() {
    use crate::{agc_service::BanPolicy, chain_storage::agc_selector::{pending_detail, submit_payment}, validation::payment::PaymentValidator};
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), PaymentValidator::standin(), randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    extend(&mut s, 3, 10);
    let height = s.tip_height().unwrap().unwrap() + 1;
    let epoch = phase1_math::epoch_at_height_in(height, EPOCH_LEN);
    let root = root_now(&s);
    let mut pool = Ok(AgcMempool::new(PaymentValidator::standin()));
    let bans = BanPolicy::new();
    let wire = |p: &PaymentTransaction| p.to_wire_bytes().expect("wire");
    let pooled = sealed(PaymentTransaction { epoch, ..payment(1, root) });
    let other = sealed(PaymentTransaction { epoch, fee: 900_000, ..payment(1, root) });

    let (answer, held) = submit_payment(&mut pool, &s, false, &wire(&pooled), vec![1], &bans);
    assert!(answer.is_ok() && !held, "{answer:?}");
    let mine = pending_detail(pool.as_ref().ok(), &pooled.nullifier, &wire(&pooled));
    assert_eq!((mine.pending_is, mine.conflict_seen), (DrivenPendingIs::This, false));

    // A proof variant of the pooled payment: refused as today, not held, so not relayed.
    let variant = PaymentTransaction { proof: proof_of(5), ..pooled.clone() };
    let (answer, held) = submit_payment(&mut pool, &s, false, &wire(&variant), vec![2], &bans);
    assert!(matches!(answer, Err(PaymentSubmitError::Refused(ref m)) if m == "NullifierConflict") && !held, "{answer:?}");
    assert!(!pending_detail(pool.as_ref().ok(), &pooled.nullifier, &wire(&pooled)).conflict_seen);

    // The conflict: refused as a payment (it is not pooled), held, and the arm relays it.
    let (answer, held) = submit_payment(&mut pool, &s, false, &wire(&other), vec![3], &bans);
    match answer {
        Err(PaymentSubmitError::Refused(m)) => assert!(m.starts_with("NullifierConflict") && m.contains("held beside"), "{m}"),
        o => panic!("{o:?}"),
    }
    assert!(held, "the host publishes it: the one relay publication");

    // A flood of further conflicts: none held, so none published.
    for i in 0..200u64 {
        let c = sealed(PaymentTransaction { epoch, fee: 900_001 + i, ..payment(1, root) });
        let (answer, held) = submit_payment(&mut pool, &s, false, &wire(&c), vec![10 + (i % 5) as u8], &bans);
        assert!(matches!(answer, Err(PaymentSubmitError::Refused(ref m)) if m == "NullifierConflict") && !held, "conflict {i}: {answer:?}");
    }

    let mine = pending_detail(pool.as_ref().ok(), &pooled.nullifier, &wire(&pooled));
    assert_eq!((mine.pending_is, mine.conflict_seen), (DrivenPendingIs::This, true));
    let theirs = pending_detail(pool.as_ref().ok(), &pooled.nullifier, &wire(&other));
    assert_eq!((theirs.pending_is, theirs.conflict_seen), (DrivenPendingIs::Other, true));
    assert_eq!(pending_detail(pool.as_ref().ok(), &pooled.nullifier, &[]).pending_is, DrivenPendingIs::NotAsked);
    assert_eq!(pending_detail(pool.as_ref().ok(), &pooled.nullifier, &[7; 10]).pending_is, DrivenPendingIs::NotAsked, "bytes that do not decode compare nothing");
    assert_eq!(pending_detail(None, &pooled.nullifier, &[]), Default::default());
    assert_eq!(bans.banned_peers(), 0, "nobody is banned for relaying a conflict");
    let _ = Arc::new(());
}

/// No consensus file moved: the work is in `agc_service` and the host. (The same statement as the story's `git diff --stat`, held by a grep.)
#[test]
fn story_16_22_the_conflict_table_lives_beside_the_pool_and_the_template_never_reads_it() {
    let src = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/agc_service/template.rs")).expect("template.rs");
    assert!(!src.contains("conflicts"), "a template takes only pooled payments");
}

/// ⭐ **Story 16.36 (D-823), B6b:** an attacker holds the conflict table at its cap (`MAX_HELD_CONFLICTS`: a verified conflict for each of that many pooled
/// payments). Bound: a payment that conflicts with nothing is admitted to the pool as an ordinary submission at once (the conflict table is beside the pool and
/// never read by `submit_from`); only a further CONFLICT is refused, by a lookup. Control: the same unrelated payment with the table empty.
#[test]
fn story_16_36_b6b_a_full_conflict_table_never_blocks_an_unrelated_payment() {
    let (s, mut control, root) = rig(ModelCheck::default());
    assert!(control.submit_or_hold_conflict(&peer(1), good(900_000, root), &s, 1_000).result.is_ok(), "control: an unrelated payment, empty table");
    let (s, mut pool, root) = rig(ModelCheck::default());
    let mut now = 1_000u64;
    // One peer per submission, a second apart, so the verification budget is never what limits the fill.
    let step = 1_000u64;
    for n in 1..=MAX_HELD_CONFLICTS as u64 {
        now += step;
        let out = pool.submit_or_hold_conflict(&peer(n as u32), good(n, root), &s, now);
        assert!(out.result.is_ok(), "pooling payment {n}: {:?}", out.result);
        now += step;
        let out = pool.submit_or_hold_conflict(&peer(1_000_000 + n as u32), conflict_of(n, root, 900_000), &s, now);
        assert!(out.held, "holding conflict {n}: {:?}", out.result);
    }
    assert!(pool.conflicts().is_full());
    // A further conflict is refused by a lookup (the table is full) ...
    now += step;
    let out = pool.submit_or_hold_conflict(&peer(2_000_000), conflict_of(1, root, 950_000), &s, now);
    assert!(is_nullifier_conflict(&out.result) && !out.held);
    // ... and an unrelated payment is admitted all the same.
    let before = pool.len();
    now += step;
    let out = pool.submit_or_hold_conflict(&peer(3_000_000), good(900_000, root), &s, now);
    assert!(out.result.is_ok() && !out.held, "an unrelated payment past a full conflict table: {:?}", out.result);
    assert_eq!(pool.len(), before + 1);
}
