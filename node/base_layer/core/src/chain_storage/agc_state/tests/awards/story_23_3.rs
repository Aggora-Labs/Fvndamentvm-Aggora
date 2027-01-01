// Copyright 2026. The AggoraCoin Project
//
// Story 23.3 (D-844, `docs/mechanisms.md` §1.5): the ORDER of checks for a city's items and the lane's signature memory, through the live state.
//   * DW-1571: a copy of an award or a cancellation already pending in the lane or already applied is refused by a LOOKUP: before a check token is spent and
//     before any signature is checked. Its Ed25519 half is the original's (published), its SLH-DSA half is junk, and it must cost no SLH-DSA verification.
//   * D-844 item 7 (malleability): a second VALID signature on the same award or cancellation (SLH-DSA signatures are hedged, so any number exist) is never
//     applied twice and never charged a second fee, through the lane and through the block's own judgement.
//   * DW-1577: after a block the lane re-judges its items, and a signature that already verified is not verified again.
//   cd node && cargo test --release -p tari_core --lib story_23_3_ -- --test-threads=1
use super::*;
use crate::{
    agc_service::{build_template, AgcMempool, AgcMempoolError, AgcTemplate, LaneItem, Origin},
    chain_storage::authority_sig::{hybrid_sign, reset_signature_memory, signature_memory_stats, slh_dsa_verifications, HybridSecret},
};

fn pool() -> AgcMempool<ModelCheck> {
    AgcMempool::new(ModelCheck::default())
}

fn coinbase(seed: u64) -> CoinbaseOutput {
    CoinbaseOutput::new(small(seed), tag(seed)).expect("canonical pk")
}

fn block_of(s: &AgcChainState<ModelCheck>, t: &AgcTemplate) -> AgcBlock {
    let mut header = header_for(s, t.preview.note_root, t.preview.body_root);
    mine(&mut header, false);
    AgcBlock {
        header,
        body: AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
            coinbase: Some(t.coinbase),
            payments: t.payments.clone(),
            awards: t.items.awards.clone(),
            stage_actions: t.items.stage_actions.clone(),
            cancels: t.items.cancels.clone(),
            foundation_payments: t.items.foundation_payments.clone(),
            term_items: t.items.term_items.clone(),
            two_input_payments: t.two_input_payments.clone(),
        },
    }
}

/// Mines the lane's items into the next block on `s`.
fn mine_lane(lane: &AgcMempool<ModelCheck>, s: &mut AgcChainState<ModelCheck>, seed: u64) -> AgcBlock {
    let t = build_template(lane, s, &coinbase(seed), 1_000).unwrap();
    let block = block_of(s, &t);
    s.apply_block(&block).expect("the block the template described applies");
    block
}

/// 7,856 bytes of junk for an SLH-DSA half: deterministic, not a signature.
fn junk_slh() -> Vec<u8> {
    (0..phase1_math::HYBRID_SLH_DSA_SIGNATURE_BYTES).map(|i| (i.wrapping_mul(31) ^ (i >> 3)) as u8).collect()
}

/// A copy of `signature` with the SLH-DSA half replaced by junk: the attacker's copy of a published item.
fn with_junk_slh(signature: &[u8; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES]) -> [u8; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES] {
    let mut out = *signature;
    out[phase1_math::HYBRID_ED25519_SIGNATURE_BYTES..].copy_from_slice(&junk_slh());
    out
}

fn secret_of(key: &TestKey) -> HybridSecret {
    key.0.clone()
}

fn genesis() -> [u8; 32] {
    crate::chain_storage::chain_binding::test_genesis()
}

/// ⭐ **Acceptance 2, and DW-1571.** For an award and for a cancellation, in each of the three places a copy can meet its original: (1) PENDING in the lane,
/// (2) APPLIED in a block, (3) already in the SAME block. Each copy carries the original's published Ed25519 half and a junk SLH-DSA half, and each is refused
/// with ZERO SLH-DSA verifications; the lane's budget (the global bucket and the senders it tracks) is untouched, which is "no check token spent".
#[test]
fn story_23_3_a_copy_of_a_pending_or_applied_item_is_refused_before_any_signature_check() {
    reset_signature_memory(); // this thread's memory only: the counts below are this test's alone (a test key's signature is memoised, so another test may offer the same bytes)
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    let stranger = Origin::Peer(b"a stranger".to_vec());
    let (award, second) = (signed_c(1, 10 * COIN, key), signed_c(2, 10 * COIN, key));
    let (award_copy, _second_copy) = (
        SignedAward { terms: award.terms.clone(), signature: with_junk_slh(&award.signature) },
        SignedAward { terms: second.terms.clone(), signature: with_junk_slh(&second.signature) },
    );
    assert_ne!(award_copy.signature, award.signature);

    // The lane's budget and the SLH-DSA count, to compare around each refused copy.
    let observe = |lane: &AgcMempool<ModelCheck>| (format!("{:?}", lane.lane().budget()), lane.lane().budget().tracked_senders(), slh_dsa_verifications());
    let refused_for_free = |lane: &mut AgcMempool<ModelCheck>, s: &mut AgcChainState<ModelCheck>, item: LaneItem, what: &str| -> AgcMempoolError {
        let before = observe(lane);
        let e = lane.submit_item_from(&stranger, item, s, 0).unwrap_err();
        assert_eq!(observe(lane), before, "{what}: no SLH-DSA verification and no check token (the budget is untouched)");
        e
    };

    // ---- (1) PENDING: the original is in the lane; its copy is the lane's own refusal, a map lookup.
    lane.submit_item(LaneItem::Award(award.clone()), &mut s).expect("the original is admitted");
    lane.submit_item(LaneItem::Award(second.clone()), &mut s).expect("the second award is admitted");
    let e = refused_for_free(&mut lane, &mut s, LaneItem::Award(award_copy.clone()), "a junk copy of a pending award");
    assert!(matches!(e, AgcMempoolError::ItemPending), "{e:?}");
    // Even the EXACT copy (a valid signature) is refused as pending, still before any check.
    let e = refused_for_free(&mut lane, &mut s, LaneItem::Award(award.clone()), "an exact copy of a pending award");
    assert!(matches!(e, AgcMempoolError::ItemPending), "{e:?}");

    // ---- (3) IN THE SAME BLOCK: a block's judgement pre-checks `(city, C)` before the signature. `third` is signed here (not yet verified), the copy follows it.
    let third = signed_c(3, 10 * COIN, key);
    let third_copy = SignedAward { terms: third.terms.clone(), signature: with_junk_slh(&third.signature) };
    let before = slh_dsa_verifications();
    let e = s.check_items(&[third.clone(), third_copy], &[], &[]).unwrap_err();
    assert!(is_item(&e, "award", "duplicate C"), "{e:?}");
    assert!(matches!(e, AgcStateError::Item { index: 1, .. }), "the COPY is blamed: {e:?}");
    assert_eq!(slh_dsa_verifications() - before, 1, "the original's signature once, the copy's none (a copy checked first would cost a second verification)");

    // ---- (2) APPLIED: the block mines both awards; their copies are refused by a lookup.
    mine_lane(&lane, &mut s, 70);
    assert!(s.awards().unwrap().get(&award.terms.commitment).unwrap().is_some());
    lane.revalidate_items(&mut s).unwrap();
    assert!(lane.lane().is_empty());
    let e = refused_for_free(&mut lane, &mut s, LaneItem::Award(award_copy.clone()), "a junk copy of an applied award");
    assert!(is_refused_with(&e, "duplicate C"), "{e:?}");
    // And in a block's own judgement: a copy of an applied award (the row is live with its expiry ahead) costs no SLH-DSA verification either.
    let before = slh_dsa_verifications();
    let e = s.check_items(&[award_copy.clone()], &[], &[]).unwrap_err();
    assert!(is_item(&e, "award", "duplicate C"), "{e:?}");
    assert_eq!(slh_dsa_verifications() - before, 0, "a block refuses an applied award's copy by a lookup");

    // ---- the same three places for a CANCELLATION. `second` is cancelled and the cancellation applied; its copy is a lookup.
    let cancel = {
        let t = phase1_math::CancelTerms { code: second.terms.code, city: second.terms.city, commitment: second.terms.commitment };
        SignedCancel::sign(t, &genesis(), &secret_of(key))
    };
    let cancel_copy = SignedCancel { terms: cancel.terms.clone(), signature: with_junk_slh(&cancel.signature) };
    lane.submit_item(LaneItem::Cancel(cancel.clone()), &mut s).expect("the cancellation is admitted");
    let e = refused_for_free(&mut lane, &mut s, LaneItem::Cancel(cancel_copy.clone()), "a junk copy of a pending cancellation");
    assert!(matches!(e, AgcMempoolError::ItemPending), "{e:?}");
    mine_lane(&lane, &mut s, 71);
    lane.revalidate_items(&mut s).unwrap();
    let e = refused_for_free(&mut lane, &mut s, LaneItem::Cancel(cancel_copy.clone()), "a junk copy of an applied cancellation");
    assert!(is_refused_with(&e, "already settled"), "{e:?}");
    let before = slh_dsa_verifications();
    let e = s.check_items(&[], &[], &[cancel_copy]).unwrap_err();
    assert!(is_item(&e, "cancellation", "already settled"), "{e:?}");
    assert_eq!(slh_dsa_verifications() - before, 0, "a block refuses a copy of a settled cancellation by a lookup");

    // The control: a junk-SLH signature on an item that is NOT a copy is refused by the signature, and it DOES cost one SLH-DSA verification (the Ed25519 half
    // is the real one), so the zeros above are the order of checks and not a verifier that never runs.
    let fresh = signed_c(4, 10 * COIN, key);
    let junk = SignedAward { terms: fresh.terms.clone(), signature: with_junk_slh(&fresh.signature) };
    let before = slh_dsa_verifications();
    let e = lane.submit_item_from(&stranger, LaneItem::Award(junk), &mut s, 0).unwrap_err();
    assert!(is_refused_with(&e, "signature"), "{e:?}");
    assert_eq!(slh_dsa_verifications() - before, 1);
}

fn is_refused_with(e: &AgcMempoolError, needle: &str) -> bool {
    matches!(e, AgcMempoolError::ItemRefused(x) if x.to_string().contains(needle))
}

/// ⭐ **Acceptance 1, the lane's and the block's half of malleability (D-844 item 7).** The same award, then the same cancellation, offered again with a SECOND
/// valid signature (a fresh hedged SLH-DSA signature over the same digest: valid, and different bytes): never applied twice, never charged a second fee.
#[test]
fn story_23_3_a_second_valid_signature_does_not_apply_an_award_twice_through_the_lane_and_the_block() {
    reset_signature_memory();
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    let award = signed_c(1, 10 * COIN, key);
    let resign = |a: &SignedAward| SignedAward {
        terms: a.terms.clone(),
        signature: hybrid_sign(&key.0.ed_seed, &key.0.slh_seed_material, &a.terms.digest(&genesis())),
    };
    let twin = resign(&award);
    assert_ne!(twin.signature, award.signature, "a second, different signature");
    assert!(twin.verify_under_key(&key.verifying_key().to_bytes(), &genesis()), "and a VALID one");

    // The lane: the second is the same slot.
    lane.submit_item(LaneItem::Award(award.clone()), &mut s).unwrap();
    assert!(matches!(lane.submit_item(LaneItem::Award(twin.clone()), &mut s).unwrap_err(), AgcMempoolError::ItemPending));
    // Both in one block: the block's judgement refuses the second as a duplicate `C`, before its signature, and applies nothing.
    let before = fingerprint(&s);
    let e = s.check_items(&[award.clone(), twin.clone()], &[], &[]).unwrap_err();
    assert!(is_item(&e, "award", "duplicate C") && matches!(e, AgcStateError::Item { index: 1, .. }), "{e:?}");
    assert_eq!(fingerprint(&s), before, "judging changes nothing");

    // Apply the first; the second, offered after, is refused by the lane (applied) and by the block's judgement.
    mine_lane(&lane, &mut s, 72);
    lane.revalidate_items(&mut s).unwrap();
    let outflow = |s: &AgcChainState<ModelCheck>| {
        let row = s.cities().unwrap().state(CITY).unwrap();
        (row.encumbered_total, row.outflow)
    };
    let after_first = (outflow(&s), fingerprint(&s));
    let e = lane.submit_item(LaneItem::Award(twin.clone()), &mut s).unwrap_err();
    assert!(is_refused_with(&e, "duplicate C"), "{e:?}");
    let e = s.check_items(&[twin], &[], &[]).unwrap_err();
    assert!(is_item(&e, "award", "duplicate C"), "{e:?}");
    assert_eq!((outflow(&s), fingerprint(&s)), after_first, "no second encumbrance and no second fee");
    assert_eq!(after_first.0 .0, 10 * COIN, "encumbered once");

    // The cancellation: the same, after it has been applied.
    let cancel_of = |a: &SignedAward, fresh: bool| {
        let t = phase1_math::CancelTerms { code: a.terms.code, city: a.terms.city, commitment: a.terms.commitment };
        let signature = if fresh { hybrid_sign(&key.0.ed_seed, &key.0.slh_seed_material, &t.digest(&genesis())) } else { key.sign(&t.digest(&genesis())).to_bytes() };
        SignedCancel { terms: t, signature }
    };
    let (first, second) = (cancel_of(&award, false), cancel_of(&award, true));
    assert_ne!(first.signature, second.signature);
    assert!(second.verify_under_key(&key.verifying_key().to_bytes(), &genesis()));
    lane.submit_item(LaneItem::Cancel(first), &mut s).unwrap();
    assert!(matches!(lane.submit_item(LaneItem::Cancel(second.clone()), &mut s).unwrap_err(), AgcMempoolError::ItemPending));
    mine_lane(&lane, &mut s, 73);
    lane.revalidate_items(&mut s).unwrap();
    let after_cancel = (outflow(&s), fingerprint(&s));
    let e = lane.submit_item(LaneItem::Cancel(second.clone()), &mut s).unwrap_err();
    assert!(is_refused_with(&e, "already settled"), "{e:?}");
    let e = s.check_items(&[], &[], &[second]).unwrap_err();
    assert!(is_item(&e, "cancellation", "already settled"), "{e:?}");
    assert_eq!((outflow(&s), fingerprint(&s)), after_cancel, "no second disencumbrance and no second fee");
}

/// ⭐ **DW-1577: revalidation verifies no signature twice.** Four awards are admitted (each hybrid signature verified once and remembered), a block is applied,
/// and `revalidate_items` re-judges all four: it reaches the SLH-DSA verification ZERO times and the signature memory answers instead.
#[test]
fn story_23_3_revalidation_after_a_block_verifies_no_signature_twice() {
    reset_signature_memory(); // this thread's memory only: the counts below are this test's alone (a test key's signature is memoised, so another test may offer the same bytes)
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    let awards: Vec<SignedAward> = (1..=4u8).map(|n| signed_c(n, 5 * COIN, key)).collect();
    let before = slh_dsa_verifications();
    for a in &awards {
        lane.submit_item(LaneItem::Award(a.clone()), &mut s).unwrap();
    }
    assert!(slh_dsa_verifications() - before >= 4, "admission verifies each signature (the memory was emptied at the start, and is this thread's)");
    // A block with none of them in it (the template of an EMPTY lane): the tip moves, the lane's four items stay pending.
    let empty = pool();
    let t = build_template(&empty, &mut s, &coinbase(74), 1_000).unwrap();
    let block = block_of(&s, &t);
    s.apply_block(&block).unwrap();
    assert_eq!(lane.lane().len(), 4);
    let (verified, hits) = (slh_dsa_verifications(), signature_memory_stats().hits);
    let r = lane.revalidate_items(&mut s).unwrap();
    assert_eq!((r.dropped_stale, r.dropped_aged, lane.lane().len()), (0, 0, 4), "all four still pass");
    assert_eq!(slh_dsa_verifications(), verified, "re-judging a full lane ran no SLH-DSA verification");
    assert!(signature_memory_stats().hits - hits >= 4, "the memory answered for each item");
    // A signature the memory has NOT seen is verified in full: the memory is keyed by (key, digest, signature), so a different signature misses.
    let one = signed_c(5, 5 * COIN, key);
    let hedged = SignedAward { terms: one.terms.clone(), signature: hybrid_sign(&key.0.ed_seed, &key.0.slh_seed_material, &one.terms.digest(&genesis())) };
    lane.submit_item(LaneItem::Award(one), &mut s).unwrap();
    let before = slh_dsa_verifications();
    s.check_items(&[hedged], &[], &[]).expect("a second valid signature on the same digest passes the state's check, as a fresh verification");
    assert_eq!(slh_dsa_verifications() - before, 1, "a different signature is a miss");
}

/// Many senders whose awards carry a wrong Ed25519 half cost no SLH-DSA, so they leave the budget for SLH-DSA to the honest. Fourteen senders at their full
/// rate are twice what that budget refills; every honest award here is a new sender's, with no credit.
#[test]
fn a_flood_of_wrong_ed25519_halves_does_not_leave_honest_items_over_budget() {
    use crate::agc_service::item_lane::ITEM_SENDER_REFILL_PER_SEC;
    reset_signature_memory();
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    let honest: Vec<SignedAward> = (1..=6u8).map(|n| signed_c(n, 5 * COIN, key)).collect();
    let mut junk = signed_c(20, 5 * COIN, key);
    junk.signature[0] ^= 1;
    let mut junk_answers = Vec::new();
    let mut admitted = 0;
    let before = slh_dsa_verifications();
    for second in 0..12u64 {
        for turn in 0..ITEM_SENDER_REFILL_PER_SEC {
            for attacker in 0..14u32 {
                let from = Origin::Peer(attacker.to_be_bytes().to_vec());
                let now = second * 1_000 + turn * 200;
                junk_answers.push(lane.submit_item_from(&from, LaneItem::Award(junk.clone()), &mut s, now).unwrap_err());
            }
        }
        // At the very instant of the flood's last offers, so no refill has passed that the flood did not have first.
        if second % 2 == 1 {
            let from = Origin::Peer(format!("honest {second}").into_bytes());
            let item = LaneItem::Award(honest[(second / 2) as usize].clone());
            let now = second * 1_000 + (ITEM_SENDER_REFILL_PER_SEC - 1) * 200;
            if lane.submit_item_from(&from, item, &mut s, now).is_ok() {
                admitted += 1;
            }
        }
    }
    assert_eq!(admitted, honest.len(), "honest awards admitted during the flood");
    assert!(junk_answers.iter().all(|e| is_refused_with(e, "signature")), "the junk is still judged, and refused for its signature");
    assert_eq!(slh_dsa_verifications() - before, honest.len() as u64, "the junk cost no SLH-DSA verification");
}

/// A true Ed25519 half beside a junk SLH-DSA half is refused as before and costs what it did: a full check of the node's and of the sender's. A wrong
/// Ed25519 half costs the sender the same and the node only a cheap check. For an award and for a cancellation.
#[test]
fn a_true_ed25519_half_over_junk_is_refused_and_charged_the_full_check() {
    reset_signature_memory();
    let key = &signer().0;
    let dir = tempfile::tempdir().unwrap();
    let mut s = awardable(dir.path());
    arm(&mut s);
    let mut lane = pool();
    let from = Origin::Peer(b"a stranger".to_vec());
    let award = signed_c(1, 10 * COIN, key);
    let cancel = SignedCancel::sign(
        phase1_math::CancelTerms { code: award.terms.code, city: award.terms.city, commitment: award.terms.commitment },
        &genesis(),
        &secret_of(key),
    );
    let mut wrong_award = award.clone();
    wrong_award.signature[0] ^= 1;
    let mut wrong_cancel = cancel.clone();
    wrong_cancel.signature[0] ^= 1;
    let junk_award = LaneItem::Award(SignedAward { terms: award.terms.clone(), signature: with_junk_slh(&award.signature) });
    let junk_cancel = LaneItem::Cancel(SignedCancel { terms: cancel.terms.clone(), signature: with_junk_slh(&cancel.signature) });

    let (mut full, mut cheap) = (crate::agc_service::item_lane::ITEM_GLOBAL_BURST, crate::agc_service::item_lane::ITEM_CHEAP_GLOBAL_BURST);
    for (what, item, charged_full, verifications) in [
        ("a junk SLH-DSA half on an award", junk_award.clone(), 1, 1),
        ("a junk SLH-DSA half on a cancellation", junk_cancel, 1, 1),
        ("a wrong Ed25519 half on an award", LaneItem::Award(wrong_award), 0, 0),
        ("a wrong Ed25519 half on a cancellation", LaneItem::Cancel(wrong_cancel), 0, 0),
    ] {
        let before = slh_dsa_verifications();
        let e = lane.submit_item_from(&from, item, &mut s, 0).unwrap_err();
        assert!(is_refused_with(&e, "signature"), "{what}: {e:?}");
        assert_eq!(slh_dsa_verifications() - before, verifications, "{what}");
        (full, cheap) = (full - charged_full, cheap - 1);
        assert_eq!(lane.lane().budget().checks_left(), (full, cheap), "{what}");
    }
    // The sender's own quota pays for all of them alike: four are spent, so the rest of the burst and no more.
    let left = crate::agc_service::item_lane::ITEM_SENDER_BURST - 4;
    let refused = (0..left + 1)
        .map(|_| lane.submit_item_from(&from, junk_award.clone(), &mut s, 0).unwrap_err())
        .take_while(|e| is_refused_with(e, "signature"))
        .count();
    assert_eq!(refused as u64, left);
}
