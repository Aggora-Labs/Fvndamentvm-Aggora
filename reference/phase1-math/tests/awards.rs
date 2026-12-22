//! Story 5.2: registering an award (D-45, D-47, D-52; `docs/design.md` §6.1a, §6.4, §5.2a). One test per row of the spec's
//! I/O matrix, against the model. The node's `chain_storage::awards` is cross-checked against these outcomes.
use phase1_math::*;

/// D-60: the model implements no hash. This is a stand-in sponge (FNV-1a over the inputs, in order, spread to 32 bytes)
/// that is deterministic and order/tag-sensitive, which is all the RULE tests need. The real Poseidon2 known answers
/// are pinned in the node (`chain_storage/poseidon2.rs`), through the node's one handle.
fn toy(inputs: &[[u8; 32]]) -> Result<[u8; 32], ()> {
    let mut out = [0u8; 32];
    for (lane, o) in out.iter_mut().enumerate() {
        let mut h: u64 = 0xcbf29ce484222325 ^ lane as u64;
        for i in inputs.iter().flatten() {
            h = (h ^ *i as u64).wrapping_mul(0x100000001b3);
        }
        *o = (h >> 40) as u8;
    }
    out[0] &= 0x1f; // below the field modulus, as a real hash output is (D-135 item 1b)
    Ok(out)
}
fn commit(code: &[u8; 32], k: &[u8; 32]) -> [u8; 32] { award_commitment(toy, code, k, 18, 0).unwrap() }
fn link(code: &[u8; 32], k: &[u8; 32]) -> [u8; 32] { progress_link(toy, code, 18, 0, &[0x11; 32], k).unwrap() }

const COIN_: u128 = COIN;

/// A Z1 city (index 0), epoch 12 opened: a year of deposits, cap = max(10% of available, one month).
fn treasury() -> Treasury {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(12).unwrap();
    t
}

fn terms(total: u128, c: u8) -> AwardTerms {
    AwardTerms {
        code: [0x0C; 32],
        city: 0,
        total,
        schedule: vec![2500, 5000, 7500, 10_000],
        commitment: [c; 32],
        expiry_epoch: 18,
    }
}

#[test]
fn a_valid_award_registers_and_encumbers() {
    let mut t = treasury();
    let before = t.available(12);
    let mut r = AwardRegistry::new();
    r.register(&mut t, &terms(COIN_, 1), true, 12).unwrap();
    assert_eq!(t.available(12), before - COIN_);
    assert_eq!(r.get(0, &[1; 32]).unwrap().encumbered, COIN_);
}

#[test]
fn a_bad_signature_registers_nothing() {
    let mut t = treasury();
    let snap = t.clone();
    let mut r = AwardRegistry::new();
    assert!(r.register(&mut t, &terms(COIN_, 1), false, 12).is_err());
    assert!(r.is_empty());
    assert_eq!(t.encumbered_total, snap.encumbered_total);
}

#[test]
fn a_duplicate_c_is_rejected_and_encumbers_nothing_more() {
    let mut t = treasury();
    let mut r = AwardRegistry::new();
    r.register(&mut t, &terms(COIN_, 1), true, 12).unwrap();
    let after_first = t.encumbered_total;
    // The same award again, and a different award sharing only C.
    assert_eq!(r.register(&mut t, &terms(COIN_, 1), true, 12), Err("award: duplicate C"));
    assert_eq!(r.register(&mut t, &terms(2 * COIN_, 1), true, 12), Err("award: duplicate C"));
    assert_eq!(t.encumbered_total, after_first);
    assert_eq!(r.len(), 1);
}

#[test]
fn above_the_cap_is_rejected_not_clamped() {
    let mut t = treasury();
    let cap = t.epoch_cap;
    let mut r = AwardRegistry::new();
    assert!(r.register(&mut t, &terms(cap + 1, 1), true, 12).is_err());
    assert_eq!(t.encumbered_total, 0, "nothing was clamped into the fund");
    r.register(&mut t, &terms(cap, 2), true, 12).expect("exactly the cap is allowed");
}

#[test]
fn within_the_cap_but_above_available_is_rejected() {
    // Epoch 0 is opened with nothing accrued: the floor cap is a month's deposit, available is zero.
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(0).unwrap();
    let mut r = AwardRegistry::new();
    assert!(r.register(&mut t, &terms(1, 1), true, 0).is_err());
    assert!(r.is_empty());
}

#[test]
fn schedule_rules() {
    let ok = terms(COIN_, 1);
    assert!(ok.validate_shape().is_ok());
    for bad in [
        vec![],
        vec![5000, 5000, 10_000],
        vec![7500, 5000, 10_000],
        vec![2500, 5000, 7500],
        vec![0, 10_000],
        vec![5000, 10_001],
        vec![10_000, 10_000],
    ] {
        let t = AwardTerms { schedule: bad.clone(), ..ok.clone() };
        assert!(t.validate_shape().is_err(), "{bad:?}");
    }
    assert!(AwardTerms { schedule: vec![10_000], ..ok.clone() }.validate_shape().is_ok());
}

#[test]
fn the_checkpoint_cap_is_exactly_max_checkpoints() {
    assert_eq!(MAX_CHECKPOINTS, 16);
    let sched = |n: usize| -> Vec<u16> {
        // n strictly increasing marks ending at 10000
        (1..=n).map(|i| (i * 10_000 / n) as u16).collect()
    };
    let base = terms(COIN_, 1);
    assert!(AwardTerms { schedule: sched(MAX_CHECKPOINTS), ..base.clone() }.validate_shape().is_ok());
    assert!(AwardTerms { schedule: sched(MAX_CHECKPOINTS + 1), ..base }.validate_shape().is_err());
}

#[test]
fn an_expired_expiry_is_rejected() {
    let mut t = treasury();
    let mut r = AwardRegistry::new();
    let late = AwardTerms { expiry_epoch: 11, ..terms(COIN_, 1) };
    assert!(r.register(&mut t, &late, true, 12).is_err());
    assert!(r.is_empty());
}

#[test]
fn a_city_off_the_roster_is_rejected() {
    let mut t = treasury();
    let mut r = AwardRegistry::new();
    let off = AwardTerms { city: CITY_ID_BOUND, ..terms(COIN_, 1) };
    assert!(r.register(&mut t, &off, true, 12).is_err());
}

#[test]
fn two_awards_sharing_a_code_with_different_c_both_register() {
    // D-59 section 2: `code` has no uniqueness rule.
    let mut t = treasury();
    let mut r = AwardRegistry::new();
    r.register(&mut t, &terms(COIN_, 1), true, 12).unwrap();
    r.register(&mut t, &terms(COIN_, 2), true, 12).unwrap();
    assert_eq!(r.len(), 2);
}

#[test]
fn a_shared_link_forces_a_shared_c_and_is_caught_by_the_duplicate_c_rule() {
    // Same code, same k2 => same k1 => same K1 => same C (and the same expiry); the second award is refused as a duplicate C.
    let code = [7u8; 32];
    let k2 = [9u8; 32];
    let k1 = link(&code, &k2);
    let c = commit(&code, &k1);
    assert_eq!(c, commit(&code, &link(&code, &k2)));
    let mut t = treasury();
    let mut r = AwardRegistry::new();
    let mk = |total| AwardTerms { code, commitment: c, ..terms(total, 0) };
    r.register(&mut t, &mk(COIN_), true, 12).unwrap();
    assert_eq!(r.register(&mut t, &mk(2 * COIN_), true, 12), Err("award: duplicate C"));
}

#[test]
fn the_two_tags_are_distinct_and_give_different_outputs_on_the_same_input() {
    assert_ne!(TAG_AWARD_COMMIT, TAG_PROGRESS_LINK);
    let (code, k) = ([1u8; 32], [2u8; 32]);
    assert_ne!(commit(&code, &k), link(&code, &k));
}

#[test]
fn code_is_absorbed_by_both_derivations() {
    let k = [2u8; 32];
    assert_ne!(commit(&[1; 32], &k), commit(&[3; 32], &k));
    assert_ne!(link(&[1; 32], &k), link(&[3; 32], &k));
}

#[test]
fn the_derivations_absorb_tag_code_k_in_that_order_and_nothing_else() {
    // The RULE (D-59/D-60, D-134, D-135): the commitment's sponge sees exactly [tag, code, K1_hi, K1_lo, expiry_epoch, city], the link's
    // exactly [tag, code, ctx, G_hi, G_lo, k], the tag as its big-endian ASCII field element.
    let (code, k) = ([7u8; 32], [9u8; 32]);
    let mut seen = Vec::new();
    award_commitment(|i: &[[u8; 32]]| { seen.push(i.to_vec()); Ok::<_, ()>([0; 32]) }, &code, &k, 18, 0).unwrap();
    progress_link(|i: &[[u8; 32]]| { seen.push(i.to_vec()); Ok::<_, ()>([0; 32]) }, &code, 18, 0, &[0x11; 32], &k).unwrap();
    let (hi, lo) = split_k1(&k);
    assert_eq!(seen[0], vec![tag_field(TAG_AWARD_COMMIT), code, hi, lo, epoch_field(18), city_field(0)]);
    let (g_hi, g_lo) = split_k1(&[0x11; 32]);
    assert_eq!(seen[1], vec![tag_field(TAG_PROGRESS_LINK), code, link_ctx(18, 0), g_hi, g_lo, k]);
    assert_eq!(&tag_field(TAG_AWARD_COMMIT)[32 - 19..], b"AGC/v1/award-commit");
    assert_eq!(&tag_field(TAG_PROGRESS_LINK)[32 - 20..], b"AGC/v1/progress-link");
}

/// Story 5.7: the model's cancellation. Atomic, terminal, moves no money, and refuses in the node's order.
#[test]
fn a_cancellation_disencumbers_the_remainder_and_is_terminal_and_atomic() {
    let mut t = treasury();
    let mut r = AwardRegistry::new();
    r.register(&mut t, &terms(COIN_, 1), true, 12).unwrap();
    let live = t.encumbered_total - t.disencumbered_total;
    let c = |code: u8, city: u32, sig: bool, epoch: u32, t: &mut Treasury, r: &mut AwardRegistry| {
        r.cancel(t, &CancelTerms { code: [code; 32], city, commitment: [1; 32] }, sig, epoch)
    };
    let snap = (t.clone().outflow, t.disencumbered_total);
    assert_eq!(c(0x0C, 0, false, 12, &mut t, &mut r), Err("cancel: the signature does not verify under the city's own key"));
    let unknown = r.cancel(&mut t, &CancelTerms { code: [0x0C; 32], city: 0, commitment: [2; 32] }, true, 12);
    assert_eq!(unknown, Err("cancel: no award is registered under this C"));
    assert_eq!(c(0x0D, 0, true, 12, &mut t, &mut r), Err("cancel: the code or city is not this award's own"));
    assert_eq!(c(0x0C, 1, true, 12, &mut t, &mut r), Err("cancel: no award is registered under this C"), "another city's key names another award: (city, C) is the identity");
    assert_eq!(c(0x0C, 0, true, 19, &mut t, &mut r), Err("cancel: award has expired"));
    assert!(!r.get(0, &[1; 32]).unwrap().settled, "a refusal leaves the award live");
    assert_eq!((t.outflow, t.disencumbered_total), snap, "a refusal changes nothing");
    // The boundary: the award's last live epoch (`expiry_epoch` = 18) still cancels.
    assert_eq!(c(0x0C, 0, true, 18, &mut t, &mut r), Ok(live));
    assert!(r.get(0, &[1; 32]).unwrap().settled, "terminal");
    assert_eq!((t.outflow, t.disencumbered_total), (snap.0, snap.1 + live), "no money moves");
    assert_eq!(c(0x0C, 0, true, 12, &mut t, &mut r), Err("award is already settled"), "a second cancellation moves nothing");
    assert_eq!(t.disencumbered_total, snap.1 + live);
}

/// Story 2.19: a release pays a NOTE and a note's amount is a u64, so an award's total is bounded by `u64::MAX` at REGISTRATION (a
/// release is `due <= total`, so no release of an accepted award can fail on the width). The largest total a note holds is accepted.
#[test]
fn an_award_total_above_a_notes_u64_amount_is_refused_at_registration() {
    assert_eq!(terms(u128::from(u64::MAX) + 1, 1).validate_shape(), Err("award: the total does not fit a note's u64 amount"));
    assert_eq!(terms(u128::MAX, 1).validate_shape(), Err("award: the total does not fit a note's u64 amount"));
    assert_eq!(terms(u128::from(u64::MAX), 1).validate_shape(), Ok(()));
}

/// Story 9.7 (D-135): `K1` enters as two big-endian 128-bit halves, so a key whose first byte is >= 0x30 (not a field element as
/// one 256-bit value) still hashes, every half is canonical, and the split is injective.
#[test]
fn k1_enters_as_two_big_endian_128_bit_halves_and_every_key_hashes() {
    let mut k1 = [0u8; 32];
    for (i, b) in k1.iter_mut().enumerate() {
        *b = 0xF0 + (i as u8 % 13);
    }
    assert!(k1 >= HASH_FIELD_MODULUS_BE, "this key is not a field element as one value");
    let (hi, lo) = split_k1(&k1);
    assert_eq!(&hi[..16], &[0u8; 16]);
    assert_eq!(&lo[..16], &[0u8; 16]);
    assert_eq!(&hi[16..], &k1[..16]);
    assert_eq!(&lo[16..], &k1[16..]);
    assert!(hi < HASH_FIELD_MODULUS_BE && lo < HASH_FIELD_MODULUS_BE);
    // Injective: swapping the halves or flipping any byte changes the pair.
    let mut swapped = [0u8; 32];
    swapped[..16].copy_from_slice(&k1[16..]);
    swapped[16..].copy_from_slice(&k1[..16]);
    assert_ne!(split_k1(&swapped), (hi, lo));
    // And it hashes (the sponge here refuses non-canonical input like the node's).
    let guarded = |i: &[[u8; 32]]| {
        if i.iter().any(|f| *f >= HASH_FIELD_MODULUS_BE) { Err(()) } else { toy(i) }
    };
    assert!(award_commitment(guarded, &[1; 32], &k1, 18, 0).is_ok());
}

/// Story 9.7 (D-134): the expiry is inside `C`.
#[test]
fn the_expiry_epoch_is_inside_c() {
    let (code, k1) = ([7u8; 32], [9u8; 32]);
    assert_ne!(award_commitment(toy, &code, &k1, 18, 0).unwrap(), award_commitment(toy, &code, &k1, 19, 0).unwrap());
    assert_eq!(epoch_field(18)[28..], 18u32.to_be_bytes());
}

/// Story 9.7 (D-135, item 1b): registration refuses a `C` not below the modulus, before the duplicate-`C` rule.
#[test]
fn a_non_canonical_c_is_refused_at_registration_before_the_duplicate_rule() {
    let mut t = treasury();
    let mut r = AwardRegistry::new();
    let bad = AwardTerms { commitment: HASH_FIELD_MODULUS_BE, ..terms(COIN_, 1) };
    let msg = Err("award: C is not a canonical field element, so no hash outputs it");
    assert_eq!(r.register(&mut t, &bad, true, 12), msg);
    let mut p_minus_1 = HASH_FIELD_MODULUS_BE;
    p_minus_1[31] -= 1;
    assert_eq!(r.register(&mut t, &AwardTerms { commitment: [0xFF; 32], ..bad.clone() }, true, 12), msg);
    assert!(r.is_empty());
    r.register(&mut t, &AwardTerms { commitment: p_minus_1, ..terms(COIN_, 1) }, true, 12).expect("r - 1 is canonical");
}

#[test]
fn the_sync_signature_tag_is_distinct_and_the_message_is_tag_c_payee() {
    assert_ne!(TAG_SYNC_SIGNATURE, TAG_AWARD_COMMIT);
    assert_ne!(TAG_SYNC_SIGNATURE, TAG_PROGRESS_LINK);
    assert_ne!(TAG_SYNC_SIGNATURE, phase1_math::TAG_CITY_PERMUTATION);
    // The spelling and the README registry's hex are pinned, not compared with themselves (circuits/payment/README.md §3).
    assert_eq!(TAG_SYNC_SIGNATURE, b"AGC/v1/award-sync-sig");
    let hex: String = TAG_SYNC_SIGNATURE.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, "4147432f76312f61776172642d73796e632d736967");
    // The signed bytes, built by hand: the chain prefix (tag, G, zero padding to 64 bytes), then C, then the payee (D-212).
    let (c, payee, g) = ([1u8; 32], [2u8; 32], [0x11u8; 32]);
    let mut expected = b"AGC/v1/award-sync-sig".to_vec();
    expected.extend_from_slice(&g);
    expected.resize(64, 0);
    expected.extend_from_slice(&c);
    expected.extend_from_slice(&payee);
    assert_eq!(expected.len(), 128);
    assert_eq!(sync_message(&g, &c, &payee), expected);
    assert_ne!(sync_message(&[0x12; 32], &c, &payee), expected, "another chain's genesis gives another message");
    assert_ne!(sync_message(&g, &payee, &c), expected, "C and the payee are not interchangeable");
}

// ───────────── Story 17.12 (D-829 A1): an award's identity names its city, its expiry and its chain ─────────────
const GEN: [u8; 32] = [0x11; 32];

fn terms_for(city: u32, code: [u8; 32], c: [u8; 32], total: u128) -> AwardTerms {
    AwardTerms { code, city, total, schedule: vec![10_000], commitment: c, expiry_epoch: 18 }
}

/// A1: the same `(code, K1, expiry)` under two cities gives two different `C`, and each registers under its own city.
#[test]
fn award_identity_two_cities_two_commitments_and_neither_blocks_the_other() {
    let (code, k1) = ([0x0C; 32], [9u8; 32]);
    let c0 = award_commitment(toy, &code, &k1, 18, 0).unwrap();
    let c1 = award_commitment(toy, &code, &k1, 18, 1).unwrap();
    assert_ne!(c0, c1);
    let (mut t0, mut t1) = (Treasury::new(ANNUAL_DEPOSIT[0], 0), Treasury::new(ANNUAL_DEPOSIT[0], 0));
    t0.open_epoch(12).unwrap();
    t1.open_epoch(12).unwrap();
    let mut r = AwardRegistry::new();
    r.register(&mut t0, &terms_for(0, code, c0, COIN_), true, 12).unwrap();
    r.register(&mut t1, &terms_for(1, code, c1, COIN_), true, 12).unwrap();
    assert_eq!(r.len(), 2);
}

/// A2 and A9: another city registering the victim's `C` first is not a duplicate of the victim's genuine award (the key is `(city, C)`),
/// the same `C` bytes under two cities are two live rows, and the squat's own first sync is refused (its `C` is not the hash of its terms).
#[test]
fn award_identity_a_squat_is_harmless_and_the_genuine_award_is_not_a_duplicate() {
    let (code, k1) = ([0x0C; 32], [9u8; 32]);
    let c_victim = award_commitment(toy, &code, &k1, 18, 0).unwrap();
    let (mut tv, mut ts) = (Treasury::new(ANNUAL_DEPOSIT[0], 0), Treasury::new(ANNUAL_DEPOSIT[0], 0));
    tv.open_epoch(12).unwrap();
    ts.open_epoch(12).unwrap();
    let mut r = AwardRegistry::new();
    r.register(&mut ts, &terms_for(1, [0xEE & 0x1F; 32], c_victim, COIN_), true, 12).unwrap();
    r.register(&mut tv, &terms_for(0, code, c_victim, COIN_), true, 12).expect("the genuine award is no duplicate");
    assert_eq!((r.get(0, &c_victim).is_some(), r.get(1, &c_victim).is_some()), (true, true));
    // The squatter's sync: its terms (code, city 1) hash to a different C than the one it registered.
    let state = ChainState::default();
    let award = r.get(1, &c_victim).unwrap().clone();
    let squat_terms = terms_for(1, [0xEE & 0x1F; 32], c_victim, COIN_);
    struct Yes;
    impl SignatureScheme<[u8; 32]> for Yes {
        fn verify(_: &[u8; 32], _: &[u8], _: &[u8]) -> bool { true }
    }
    let e = check_sync::<(), Yes>(toy, &squat_terms, &award, &state, &k1, &[5; 32], &[0; 64], 12, &GEN).unwrap_err();
    assert!(e.contains("does not equal C"), "{e}");
}

/// A3, A4, A5: the link names the expiry, the city and the chain.
#[test]
fn award_identity_a_link_differs_by_expiry_city_and_network() {
    let (code, k) = ([0x0C; 32], [9u8; 32]);
    let base = progress_link(toy, &code, 18, 0, &GEN, &k).unwrap();
    assert_ne!(base, progress_link(toy, &code, 19, 0, &GEN, &k).unwrap(), "a re-approval with a new expiry: another chain (DR-1)");
    assert_ne!(base, progress_link(toy, &code, 18, 1, &GEN, &k).unwrap(), "another city");
    assert_ne!(base, progress_link(toy, &code, 18, 0, &[0x22; 32], &k).unwrap(), "another network");
    // ctx is (expiry << 32) | city, big-endian, zero-extended.
    let mut want = [0u8; 32];
    want[24..].copy_from_slice(&((18u64 << 32) | 3).to_be_bytes());
    assert_eq!(link_ctx(18, 3), want);
}

/// A6, A7: a `code` at or above the modulus is refused by name at registration; modulus - 1 is accepted.
#[test]
fn award_identity_code_must_be_canonical() {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(12).unwrap();
    let mut r = AwardRegistry::new();
    assert_eq!(r.register(&mut t, &terms_for(0, HASH_FIELD_MODULUS_BE, [1; 32], COIN_), true, 12), Err(ERR_CODE_NOT_CANONICAL));
    assert_eq!(r.register(&mut t, &terms_for(0, [0xFF; 32], [1; 32], COIN_), true, 12), Err(ERR_CODE_NOT_CANONICAL));
    let mut below = HASH_FIELD_MODULUS_BE;
    below[31] -= 1;
    r.register(&mut t, &terms_for(0, below, [1; 32], COIN_), true, 12).unwrap();
}

/// A8: a pruned `(city, C)` is still refused; the same `C` under another city is not.
#[test]
fn award_identity_a_tombstone_is_keyed_by_the_pair() {
    let code = [0x0C; 32];
    let (mut t0, mut t1) = (Treasury::new(ANNUAL_DEPOSIT[0], 0), Treasury::new(ANNUAL_DEPOSIT[0], 0));
    t0.open_epoch(12).unwrap();
    t1.open_epoch(12).unwrap();
    let mut r = AwardRegistry::new();
    r.register(&mut t0, &terms_for(0, code, [3; 32], COIN_), true, 12).unwrap();
    t0.open_epoch(19).unwrap();
    r.prune(&mut t0, 0, &[3; 32], 19).unwrap();
    assert!(r.is_pruned(0, &[3; 32]) && !r.is_pruned(1, &[3; 32]));
    assert_eq!(r.register(&mut t0, &terms_for(0, code, [3; 32], COIN_), true, 12), Err("award: duplicate C"));
    r.register(&mut t1, &terms_for(1, code, [3; 32], COIN_), true, 12).unwrap();
}
