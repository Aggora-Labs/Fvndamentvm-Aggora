//! Story 5.1a: `city_key[city]`, the trust root of Mechanism 3 (D-45 items 1 and 4;
//! `docs/design.md` §6.1a, §6.5a). Every case of the Story's I/O matrix, against real Ed25519 signatures.
//! The node (`chain_storage::city_keys`) stores this table and calls this rule; its tests run the same cases.
//! A failure means the spec is wrong, not the test.
//!
//! ⛔ No private key is committed. Every signing key here is read from the OS at run time and dropped with the test.

use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use phase1_math::*;
use std::io::Read;

/// The table's rule is under test here, not the hybrid scheme (`tests/hybrid_signature.rs` holds that): a city key is the 64-byte hybrid key
/// (Story 23.3, D-844), and this stand-in scheme checks the key's Ed25519 HALF against a 64-byte signature with `verify_strict`, the acceptance set
/// of `chain_storage::city_keys::Ed25519Strict`. The SLH-DSA half is a distinct filler (a key and its signature need not be real for the table).
struct Ed25519;
impl SignatureScheme for Ed25519 {
    fn verify(public_key: &CityPublicKey, msg: &[u8], signature: &[u8]) -> bool {
        let (ed, _slh) = key_halves(public_key);
        let (Ok(vk), Ok(sig)) = (VerifyingKey::from_bytes(ed), ed25519_dalek::Signature::from_slice(signature)) else {
            return false;
        };
        vk.verify_strict(msg, &sig).is_ok()
    }
}

/// A test signer's 64-byte city key: its Ed25519 public key, then a filler SLH-DSA half (the Ed25519 key reversed, distinct from every filler row).
fn city_key_of(k: &SigningKey) -> CityPublicKey {
    let ed = k.verifying_key().to_bytes();
    let mut key = [0u8; HYBRID_KEY_BYTES];
    key[..32].copy_from_slice(&ed);
    for (i, b) in ed.iter().rev().enumerate() {
        key[32 + i] = *b;
    }
    key
}

fn fresh_key() -> SigningKey {
    let mut seed = [0u8; 32];
    std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut seed)).expect("the OS random source");
    SigningKey::from_bytes(&seed)
}

/// A full-size table: city 0 and city 1 hold real keys; every other entry is a distinct filler (this model's table does
/// not judge whether a key is a curve point, the scheme does).
fn table_with(k0: &SigningKey, k1: &SigningKey) -> CityKeyTable {
    let mut keys: Vec<CityPublicKey> = (0..CITY_COUNT as u32)
        .map(|i| {
            let mut k = [0xA5u8; 64];
            k[..4].copy_from_slice(&i.to_be_bytes());
            k[32..36].copy_from_slice(&i.to_be_bytes());
            k
        })
        .collect();
    keys[0] = city_key_of(k0);
    keys[1] = city_key_of(k1);
    CityKeyTable::new(keys).expect("28,414 distinct keys")
}

/// A stand-in for an award's signed bytes: every field, so a one-byte change anywhere is a different award.
fn award_bytes(city: u32, total: u64, c: [u8; 32], expiry: u32) -> Vec<u8> {
    let mut m = b"AGC/v1/award".to_vec();
    m.extend_from_slice(&city.to_be_bytes());
    m.extend_from_slice(&total.to_be_bytes());
    m.extend_from_slice(&c);
    m.extend_from_slice(&expiry.to_be_bytes());
    m
}

#[test]
fn an_award_signed_by_the_key_at_city_key_of_its_city_verifies() {
    let (a, b) = (fresh_key(), fresh_key());
    let t = table_with(&a, &b);
    let msg = award_bytes(0, 6_000 * COIN as u64, [7; 32], 6);
    assert!(t.verify_city_sig::<Ed25519>(0, &msg, &a.sign(&msg).to_bytes()));
    let msg1 = award_bytes(1, 5, [8; 32], 6);
    assert!(t.verify_city_sig::<Ed25519>(1, &msg1, &b.sign(&msg1).to_bytes()));
}

#[test]
fn a_valid_signature_for_city_a_is_rejected_for_city_b() {
    let (a, b) = (fresh_key(), fresh_key());
    let t = table_with(&a, &b);
    let msg = award_bytes(0, 100, [1; 32], 6);
    let sig = a.sign(&msg).to_bytes();
    assert!(t.verify_city_sig::<Ed25519>(0, &msg, &sig));
    // The same signature, the same bytes, presented for the other city: checked against *that* city's entry.
    assert!(!t.verify_city_sig::<Ed25519>(1, &msg, &sig));
    assert!(!t.verify_city_sig::<Ed25519>(2, &msg, &sig));
    // And the award that names city 1 but carries city 0's signature.
    let msg_for_1 = award_bytes(1, 100, [1; 32], 6);
    assert!(!t.verify_city_sig::<Ed25519>(1, &msg_for_1, &a.sign(&msg_for_1).to_bytes()));
}

#[test]
fn an_award_for_a_city_not_on_the_roster_is_rejected() {
    let (a, b) = (fresh_key(), fresh_key());
    let t = table_with(&a, &b);
    let msg = award_bytes(CITY_COUNT as u32, 100, [1; 32], 6);
    // Even a signature that would verify under the placeholder an off-roster lookup uses is refused.
    for city in [CITY_COUNT as u32, CITY_COUNT as u32 + 1, u32::MAX] {
        assert!(!t.verify_city_sig::<Ed25519>(city, &msg, &a.sign(&msg).to_bytes()), "city {city}");
    }
    assert_eq!(t.get(CITY_COUNT as u32), None);
    assert_eq!(t.get(CITY_COUNT as u32 - 1).is_some(), true);
}

#[test]
fn any_single_byte_change_to_the_signed_award_fails_verification() {
    let (a, b) = (fresh_key(), fresh_key());
    let t = table_with(&a, &b);
    let msg = award_bytes(0, 123_456_789, [9; 32], 42);
    let sig = a.sign(&msg).to_bytes();
    assert!(t.verify_city_sig::<Ed25519>(0, &msg, &sig));
    for i in 0..msg.len() {
        let mut bad = msg.clone();
        bad[i] ^= 0x01;
        assert!(!t.verify_city_sig::<Ed25519>(0, &bad, &sig), "byte {i} of the award is not covered");
    }
    // And a changed signature byte, a short signature, a long one, an empty one.
    for i in 0..64 {
        let mut bad = sig;
        bad[i] ^= 0x80;
        assert!(!t.verify_city_sig::<Ed25519>(0, &msg, &bad), "signature byte {i}");
    }
    assert!(!t.verify_city_sig::<Ed25519>(0, &msg, &sig[..63]));
    assert!(!t.verify_city_sig::<Ed25519>(0, &msg, &[sig.as_slice(), &[0]].concat()));
    assert!(!t.verify_city_sig::<Ed25519>(0, &msg, &[]));
}

#[test]
fn after_a_repoint_an_award_under_the_old_key_is_rejected_and_the_new_key_is_accepted() {
    let (old, other) = (fresh_key(), fresh_key());
    let new = fresh_key();
    let mut t = table_with(&old, &other);
    let msg = award_bytes(0, 100, [3; 32], 6);
    let old_sig = old.sign(&msg).to_bytes();
    assert!(t.verify_city_sig::<Ed25519>(0, &msg, &old_sig));
    let before_other = *t.get(1).unwrap();
    let replaced = t.repoint(0, city_key_of(&new)).unwrap();
    assert_eq!(replaced, city_key_of(&old));
    assert!(!t.verify_city_sig::<Ed25519>(0, &msg, &old_sig), "the old key no longer authorises this city");
    assert!(t.verify_city_sig::<Ed25519>(0, &msg, &new.sign(&msg).to_bytes()));
    // Blast radius: exactly one city. Every other entry is untouched.
    assert_eq!(*t.get(1).unwrap(), before_other);
    assert!(t.verify_city_sig::<Ed25519>(1, &msg, &other.sign(&msg).to_bytes()));
    assert_eq!(t.repoint(CITY_COUNT as u32, [1; 64]), Err(CityKeyError::CityNotInRoster { city: CITY_COUNT as u32 }));
}

/// A checkpoint link is a hash, not a signature: `release_tranche` takes no signature, so a re-point cannot touch an award
/// the chain already holds. The model's `Award` is the chain's record of one, issued before the re-point.
#[test]
fn after_a_repoint_a_checkpoint_for_an_award_issued_under_the_old_key_is_still_accepted() {
    let (old, other) = (fresh_key(), fresh_key());
    let mut t = table_with(&old, &other);
    let mut treasury = Treasury::new(ANNUAL_DEPOSIT[2], 0);
    treasury.credit_demurrage(1_000 * COIN);
    treasury.open_epoch(1).unwrap();
    let mut award = Award::new(100 * COIN, 7);
    // Issued and claimed while the OLD key was the city's key.
    let msg = award_bytes(0, (100 * COIN) as u64, [4; 32], 7);
    assert!(t.verify_city_sig::<Ed25519>(0, &msg, &old.sign(&msg).to_bytes()));
    treasury.claim(&mut award, 1).unwrap();
    t.repoint(0, city_key_of(&fresh_key())).unwrap();
    assert!(!t.verify_city_sig::<Ed25519>(0, &msg, &old.sign(&msg).to_bytes()), "a new award under the old key is refused");
    // The checkpoint: no signature involved, so it pays.
    assert_eq!(treasury.release_tranche(&mut award, 5_000, 1).unwrap(), 50 * COIN);
    assert_eq!(treasury.release_tranche(&mut award, 10_000, 1).unwrap(), 50 * COIN);
    assert_eq!(award.released, award.total);
}

/// D-45 item 4: a shared key means one theft takes every treasury. The set is refused, by name, at construction.
#[test]
fn a_key_set_that_repeats_a_key_or_has_the_wrong_length_is_not_a_genesis() {
    let distinct = |n: usize| -> Vec<CityPublicKey> {
        (0..n as u32)
            .map(|i| {
                let mut k = [1u8; 64];
                k[..4].copy_from_slice(&i.to_be_bytes());
                k[32..36].copy_from_slice(&i.to_be_bytes());
                k
            })
            .collect()
    };
    assert!(CityKeyTable::new(distinct(CITY_COUNT)).is_ok());
    let mut dup = distinct(CITY_COUNT);
    dup[CITY_COUNT - 1] = dup[0];
    assert_eq!(CityKeyTable::new(dup), Err(CityKeyError::DuplicateKey { city: CITY_COUNT as u32 - 1 }));
    assert_eq!(CityKeyTable::new(vec![[9; 64]; CITY_COUNT]), Err(CityKeyError::DuplicateKey { city: 1 }), "one shared key repeated");
    assert_eq!(CityKeyTable::new(distinct(CITY_COUNT - 1)), Err(CityKeyError::WrongCount { found: CITY_COUNT - 1 }));
    assert_eq!(CityKeyTable::new(distinct(CITY_COUNT + 1)), Err(CityKeyError::WrongCount { found: CITY_COUNT + 1 }));
}

/// D-45 item 4 holds across a re-point: a key already held by another city is refused, by name, and the table is unchanged.
#[test]
fn a_repoint_to_another_citys_current_key_is_refused_and_changes_nothing() {
    let (a, b) = (fresh_key(), fresh_key());
    let mut t = table_with(&a, &b);
    let before = t.clone();
    assert_eq!(t.repoint(0, city_key_of(&b)), Err(CityKeyError::DuplicateKey { city: 0 }));
    assert_eq!(t.repoint(5, *before.get(6).unwrap()), Err(CityKeyError::DuplicateKey { city: 5 }));
    assert_eq!(t, before, "a refused re-point leaves every entry as it was");
    // Re-pointing a city to the key it already holds is not a second city holding it.
    assert_eq!(t.repoint(0, city_key_of(&a)), Ok(city_key_of(&a)));
    assert_eq!(t, before);
}

struct AcceptAll;
impl SignatureScheme for AcceptAll {
    fn verify(_: &CityPublicKey, _: &[u8], _: &[u8]) -> bool {
        true
    }
}

/// The roster guard is the table's own: with a scheme that accepts everything, an on-roster city verifies and an off-roster
/// city still does not, so the `false` comes from the guard and not from the scheme.
#[test]
fn the_off_roster_guard_refuses_even_when_the_scheme_accepts_everything() {
    let (a, b) = (fresh_key(), fresh_key());
    let t = table_with(&a, &b);
    assert_eq!(t.verify_city_sig::<AcceptAll>(0, b"m", b"s"), true);
    assert_eq!(t.verify_city_sig::<AcceptAll>(CITY_COUNT as u32 - 1, b"m", b"s"), true);
    assert_eq!(t.verify_city_sig::<AcceptAll>(CITY_COUNT as u32, b"m", b"s"), false);
    assert_eq!(t.verify_city_sig::<AcceptAll>(u32::MAX, b"m", b"s"), false);
}

/// Story 23.3 (D-844): "a key once used is never re-used" holds for EACH HALF. A table where two keys share only their Ed25519 half, or only their
/// SLH-DSA half, is not a genesis; a re-point to a key sharing either half with another city is refused; sharing a half with one's OWN current key is fine.
#[test]
fn each_half_of_a_city_key_is_distinct_across_the_table() {
    let distinct = || -> Vec<CityPublicKey> {
        (0..CITY_COUNT as u32)
            .map(|i| {
                let mut k = [1u8; 64];
                k[..4].copy_from_slice(&i.to_be_bytes());
                k[32..36].copy_from_slice(&i.to_be_bytes());
                k
            })
            .collect()
    };
    let last = CITY_COUNT - 1;
    // Only the Ed25519 half repeated.
    let mut same_ed = distinct();
    let first = same_ed[0];
    same_ed[last][..32].copy_from_slice(&first[..32]);
    assert_eq!(CityKeyTable::new(same_ed), Err(CityKeyError::DuplicateKey { city: last as u32 }));
    // Only the SLH-DSA half repeated.
    let mut same_slh = distinct();
    let first = same_slh[0];
    same_slh[last][32..].copy_from_slice(&first[32..]);
    assert_eq!(CityKeyTable::new(same_slh), Err(CityKeyError::DuplicateKey { city: last as u32 }));
    // A re-point shares a half with another city: refused, and nothing changes.
    let mut t = CityKeyTable::new(distinct()).expect("distinct halves");
    let before = t.clone();
    let mut ed_shared = *before.get(5).unwrap();
    ed_shared[..32].copy_from_slice(&before.get(6).unwrap()[..32]);
    assert_eq!(t.repoint(5, ed_shared), Err(CityKeyError::DuplicateKey { city: 5 }));
    let mut slh_shared = *before.get(5).unwrap();
    slh_shared[32..].copy_from_slice(&before.get(6).unwrap()[32..]);
    assert_eq!(t.repoint(5, slh_shared), Err(CityKeyError::DuplicateKey { city: 5 }));
    assert_eq!(t, before);
    // Changing only one half of its OWN key is not a duplicate of another city.
    let mut own_slh_changed = *before.get(5).unwrap();
    own_slh_changed[63] ^= 0x01;
    assert_eq!(t.repoint(5, own_slh_changed), Ok(*before.get(5).unwrap()));
}
