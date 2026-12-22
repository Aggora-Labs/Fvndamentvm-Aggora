use std::sync::{Arc, OnceLock};

use phase1_math::{AwardRegistry, ChainState, Treasury, CITY_COUNT, COIN, MAX_CHECKPOINTS};

use super::*;
use crate::chain_storage::{
    authority_sig::test_keys::TestKey,
    city_keys::{CityKeySet, CityKeys},
    kv::MemKvStore,
};

/// ⛔ No private key is committed anywhere: these are drawn from the OS once per process and dropped with it.
fn fresh_key() -> TestKey {
    TestKey::random()
}

struct Keys {
    k0: TestKey,
    k1: TestKey,
    /// The frozen set with cities 0 and 1 holding the two throwaway keys' public halves.
    set: Arc<CityKeySet>,
}

/// Building a key set validates 28,414 points, so it is built once per process.
fn keys() -> &'static Keys {
    static K: OnceLock<Keys> = OnceLock::new();
    K.get_or_init(|| {
        let (k0, k1) = (fresh_key(), fresh_key());
        let mut all: Vec<phase1_math::CityPublicKey> = CityKeySet::frozen().unwrap().iter().copied().collect();
        all[0] = k0.verifying_key().to_bytes();
        all[1] = k1.verifying_key().to_bytes();
        Keys { k0, k1, set: Arc::new(CityKeySet::from_keys(all).unwrap()) }
    })
}

const EPOCH: u32 = 12;

/// An award store, city counters and key table at height 1, the block open, cities 0 and 1 opened for `epoch`.
struct Fx {
    awards: AwardStore,
    cities: CityCounters,
    keys: CityKeys,
    epoch: u32,
}

fn fixture_at(epoch: u32) -> Fx {
    let mut cities = CityCounters::in_memory();
    cities.write_genesis_roster().unwrap();
    cities.begin_block(0).unwrap();
    cities.commit_block().unwrap();
    let mut awards = AwardStore::in_memory();
    awards.begin_block(0).unwrap();
    awards.commit_block().unwrap();
    cities.begin_block(1).unwrap();
    cities.open_epoch(0, epoch).unwrap();
    cities.open_epoch(1, epoch).unwrap();
    awards.begin_block(1).unwrap();
    Fx { awards, cities, keys: CityKeys::with_set_for_test(keys().set.clone()), epoch }
}

fn fixture() -> Fx {
    fixture_at(EPOCH)
}

fn terms(city: u32, total: u128, c: u8) -> AwardTerms {
    AwardTerms {
        code: [0x0C; 32],
        city,
        total,
        schedule: vec![2500, 5000, 7500, 10_000],
        commitment: [c; 32],
        expiry_epoch: EPOCH + 6,
    }
}

fn sign(key: &TestKey, t: &AwardTerms) -> SignedAward {
    SignedAward { terms: t.clone(), signature: key.sign(&t.digest(&G)).to_bytes() }
}

fn own_key(city: u32) -> &'static TestKey {
    if city == 0 {
        &keys().k0
    } else {
        &keys().k1
    }
}

impl Fx {
    fn register(&mut self, a: &SignedAward) -> Result<(), AwardError> {
        self.awards.register(a, &self.keys, &mut self.cities, self.epoch)
    }

    fn cap(&self, city: u32) -> u128 {
        self.cities.state(city).unwrap().epoch_cap
    }

    fn counters(&self, city: u32) -> crate::chain_storage::city_counters::CityState {
        self.cities.state(city).unwrap()
    }
}

fn is_rule(e: &AwardError, needle: &str) -> bool {
    matches!(e, AwardError::Rule(m) if m.contains(needle))
}

/// Matrix row 1: a valid award, one signature from `city_key[city]`: registered, encumbered, stored under `C`.
#[test]
fn a_valid_award_signed_by_its_own_citys_key_is_registered_and_encumbered() {
    let mut fx = fixture();
    let before = fx.cities.available(0, EPOCH).unwrap();
    let t = terms(0, COIN, 1);
    fx.register(&sign(own_key(0), &t)).unwrap();
    let stored = fx.awards.get(&[1; 32]).unwrap().expect("stored under C");
    assert_eq!(stored.terms, t);
    assert_eq!(stored.award.encumbered, COIN);
    assert_eq!(stored.award.released, 0);
    assert_eq!(fx.cities.available(0, EPOCH).unwrap(), before - COIN, "the total is encumbered");
    assert_eq!(fx.counters(0).encumbered_total, COIN);
    assert!(fx.awards.get(&[2; 32]).unwrap().is_none());
}

/// Matrix row 2 and the cross-city test: the same bytes signed by another city's key are rejected, and nothing is written.
#[test]
fn a_signature_from_another_citys_key_is_rejected_and_writes_nothing() {
    let mut fx = fixture();
    let t = terms(0, COIN, 1);
    let snapshot = (fx.counters(0), fx.counters(1));
    let e = fx.register(&sign(&keys().k1, &t)).unwrap_err();
    assert!(is_rule(&e, "signature"), "{e:?}");
    // The reverse: city 1's award signed with city 0's key.
    let e = fx.register(&sign(&keys().k0, &terms(1, COIN, 2))).unwrap_err();
    assert!(is_rule(&e, "signature"), "{e:?}");
    // A key nobody holds.
    let e = fx.register(&sign(&fresh_key(), &t)).unwrap_err();
    assert!(is_rule(&e, "signature"), "{e:?}");
    assert!(fx.awards.get(&[1; 32]).unwrap().is_none());
    assert_eq!((fx.counters(0), fx.counters(1)), snapshot, "a rejected award encumbers nothing");
}

/// Matrix row 3, **field by field, not in aggregate**: sign the original, change exactly one field, and the signature no
/// longer verifies. Each is a valid award in every other respect, so the signature is the only thing that can refuse it.
#[test]
fn altering_any_single_field_of_a_signed_award_invalidates_its_signature() {
    let original = terms(0, COIN, 1);
    let signed = sign(own_key(0), &original);
    let mut variants: Vec<(&str, AwardTerms)> = vec![
        ("code", AwardTerms { code: [0x0D; 32], ..original.clone() }),
        ("city", AwardTerms { city: 1, ..original.clone() }),
        ("total", AwardTerms { total: original.total + 1, ..original.clone() }),
        ("commitment", AwardTerms { commitment: [9; 32], ..original.clone() }),
        ("expiry", AwardTerms { expiry_epoch: original.expiry_epoch + 1, ..original.clone() }),
        ("schedule (a value)", AwardTerms { schedule: vec![2500, 5000, 7600, 10_000], ..original.clone() }),
        ("schedule (its length)", AwardTerms { schedule: vec![2500, 5000, 10_000], ..original.clone() }),
    ];
    // One bit of the commitment, in each of its 32 bytes.
    for i in 0..32 {
        let mut c = original.commitment;
        c[i] ^= 1;
        variants.push(("commitment byte", AwardTerms { commitment: c, ..original.clone() }));
    }
    // One bit of the code, in each of its 32 bytes (D-59: omit `code` and a link is not bound to its own award).
    for i in 0..32 {
        let mut code = original.code;
        code[i] ^= 1;
        variants.push(("code byte", AwardTerms { code, ..original.clone() }));
    }
    for (what, v) in variants {
        assert_ne!(v.digest(&G), original.digest(&G), "{what}: the digest must cover this field");
        let mut fx = fixture();
        let forged = SignedAward { terms: v, signature: signed.signature };
        let e = fx.register(&forged).unwrap_err();
        assert!(is_rule(&e, "signature"), "{what}: {e:?}");
        assert!(fx.awards.get(&forged.terms.commitment).unwrap().is_none(), "{what}");
    }
    // And the original, untouched, registers.
    fixture().register(&signed).unwrap();
}

/// Matrix rows 4 and 5: the same award twice, and two different awards sharing a `C`: the second never registers.
#[test]
fn a_duplicate_c_can_never_register_a_second_award() {
    let mut fx = fixture();
    let t = terms(0, COIN, 1);
    fx.register(&sign(own_key(0), &t)).unwrap();
    let encumbered = fx.counters(0).encumbered_total;
    let e = fx.register(&sign(own_key(0), &t)).unwrap_err();
    assert!(is_rule(&e, "duplicate C"), "{e:?}");
    // A different, validly signed award with the same C, in the same city and in another.
    let e = fx.register(&sign(own_key(0), &terms(0, 2 * COIN, 1))).unwrap_err();
    assert!(is_rule(&e, "duplicate C"), "{e:?}");
    assert_eq!(fx.counters(0).encumbered_total, encumbered, "nothing more was encumbered");
    // Story 17.12 (DR-5): the identity is `(city, C)`. The same `C` bytes under ANOTHER city is no duplicate: a squat cannot make the genuine award one.
    fx.register(&sign(own_key(1), &terms(1, COIN, 1))).expect("another city's row under the same C bytes is its own award");
    assert_eq!(fx.counters(1).encumbered_total, COIN);
    assert_eq!(fx.awards.get_for(1, &[1; 32]).unwrap().unwrap().terms.city, 1);
    assert_eq!(fx.awards.get(&[1; 32]).unwrap().unwrap().terms, t, "the first award is the one stored");
}

/// Matrix row 6: above the cap is rejected, never clamped; exactly the cap is allowed.
#[test]
fn a_total_above_the_monthly_cap_is_rejected_not_clamped() {
    let mut fx = fixture();
    let cap = fx.cap(0);
    assert!(cap > 0);
    let e = fx.register(&sign(own_key(0), &terms(0, cap + 1, 1))).unwrap_err();
    assert!(matches!(e, AwardError::Cities(CityError::Rule(m)) if m.contains("cap")), "{e:?}");
    assert_eq!(fx.counters(0).encumbered_total, 0, "nothing was clamped into the fund");
    assert!(fx.awards.get(&[1; 32]).unwrap().is_none());
    fx.register(&sign(own_key(0), &terms(0, cap, 2))).expect("exactly the cap");
    // The cap is cumulative: the epoch has none left.
    assert!(fx.register(&sign(own_key(0), &terms(0, 1, 3))).is_err());
}

/// Matrix row 7: within the cap but above `available` (R-14). D-209: the plain cap is 10 % of what the city held when the epoch
/// opened, so a claim can only exceed `available` once the city has since spent; the row is set to that state (an outflow seeded
/// after the open), and a claim inside the cap but above what is left is refused for `available`.
#[test]
fn a_total_within_the_cap_but_above_available_is_rejected() {
    let mut fx = fixture();
    let cap = fx.cap(0);
    assert!(cap >= 2 * COIN);
    let avail = fx.cities.available(0, EPOCH).unwrap();
    fx.cities.tamper_state(0, |s| s.outflow += avail - COIN / 2);
    assert_eq!(fx.cities.available(0, EPOCH).unwrap(), COIN / 2);
    let e = fx.register(&sign(own_key(0), &terms(0, COIN, 1))).unwrap_err();
    assert!(matches!(e, AwardError::Cities(CityError::Rule(m)) if m.contains("available")), "{e:?}");
    assert!(fx.awards.get(&[1; 32]).unwrap().is_none());
    // And at epoch 0 nothing has accrued: the plain cap is 0, so nothing at all can be claimed.
    let mut young = fixture_at(0);
    assert_eq!((young.cities.available(0, 0).unwrap(), young.cap(0)), (0, 0));
    young.epoch = 0;
    let mut t = terms(0, COIN, 1);
    t.expiry_epoch = 6;
    assert!(young.register(&sign(own_key(0), &t)).is_err());
}

/// Matrix row 8, and D-52's cap on the number of checkpoints.
#[test]
fn a_schedule_must_be_strictly_increasing_end_at_10000_and_be_at_most_max_checkpoints_long() {
    let bad: Vec<Vec<u16>> = vec![
        vec![],
        vec![5000, 5000, 10_000],
        vec![7500, 5000, 10_000],
        vec![2500, 5000, 7500],
        vec![0, 10_000],
        vec![5000, 10_001],
        (1..=(MAX_CHECKPOINTS as u16 + 1)).map(|i| (u32::from(i) * 10_000 / (MAX_CHECKPOINTS as u32 + 1)) as u16).collect(),
    ];
    for schedule in bad {
        let mut fx = fixture();
        let t = AwardTerms { schedule: schedule.clone(), ..terms(0, COIN, 1) };
        let e = fx.register(&sign(own_key(0), &t)).unwrap_err();
        assert!(is_rule(&e, "schedule"), "{schedule:?}: {e:?}");
        assert!(fx.awards.get(&[1; 32]).unwrap().is_none());
        assert_eq!(fx.counters(0).encumbered_total, 0);
    }
    // The longest allowed schedule registers, and its stored record is the largest a record can be.
    let longest: Vec<u16> = (1..=MAX_CHECKPOINTS as u32).map(|i| (i * 10_000 / MAX_CHECKPOINTS as u32) as u16).collect();
    assert_eq!(longest.len(), MAX_CHECKPOINTS);
    let mut fx = fixture();
    let t = AwardTerms { schedule: longest, ..terms(0, COIN, 1) };
    fx.register(&sign(own_key(0), &t)).unwrap();
    let stored = fx.awards.get(&[1; 32]).unwrap().unwrap();
    assert_eq!(stored.encode().len(), MAX_RECORD_BYTES);
    // D-52's value is a fork if it moves: pinned here and in the model.
    assert_eq!(MAX_CHECKPOINTS, 16);
    assert_eq!(MAX_RECORD_BYTES, 156 + 65 + 8 + 4, "Story 5.3 adds the bound payee and the last verified link: 1 + 32 + 32; Story 9.12 adds the 8-byte sync height; Story 16.24 adds the 4-byte key revision");
}

/// Matrix row 9: an expiry already past is rejected; an expiry equal to the current epoch is the last day it can be claimed.
#[test]
fn an_expiry_already_past_is_rejected() {
    let mut fx = fixture();
    let past = AwardTerms { expiry_epoch: EPOCH - 1, ..terms(0, COIN, 1) };
    let e = fx.register(&sign(own_key(0), &past)).unwrap_err();
    // Story 9.1 (DW-342): the registration's own window check refuses it, before the claim would.
    assert!(matches!(e, AwardError::Rule(m) if m.contains("already past")), "{e:?}");
    assert!(fx.awards.get(&[1; 32]).unwrap().is_none());
    assert_eq!(fx.counters(0).encumbered_total, 0);
    let now = AwardTerms { expiry_epoch: EPOCH, ..terms(0, COIN, 2) };
    fx.register(&sign(own_key(0), &now)).expect("the last epoch it is claimable in");
}

/// Matrix row 10: a city not on the live roster is rejected. Story 10.4: the SHAPE bound is the circuit's `CITY_ID_BOUND` (an added city has an id past
/// the genesis roster), so an id past it is refused as not on the roster; an id below it that no decision added has no key, and its signature
/// verifies under none, so it is refused at the key (the live roster is genesis plus the added cities, and this fixture has none).
#[test]
fn a_city_not_on_the_roster_is_rejected() {
    let mut fx = fixture();
    for city in [phase1_math::CITY_ID_BOUND, u32::MAX] {
        let e = fx.register(&sign(own_key(0), &terms(city, COIN, 1))).unwrap_err();
        assert!(is_rule(&e, "roster"), "{e:?}");
    }
    for city in [CITY_COUNT as u32, phase1_math::CITY_ID_BOUND - 1] {
        let e = fx.register(&sign(own_key(0), &terms(city, COIN, 1))).unwrap_err();
        assert!(is_rule(&e, "signature does not verify"), "{e:?}");
    }
    assert!(fx.awards.get(&[1; 32]).unwrap().is_none());
}

/// Matrix row 11: an award registered after the city's key was re-pointed is rejected under the old key and accepted under
/// the new.
#[test]
fn after_a_repoint_the_old_key_is_rejected_and_the_new_one_accepted() {
    let new_key = fresh_key();
    let repointed = Arc::new(keys().set.repointed_for_test(0, new_key.verifying_key().to_bytes()));
    let mut fx = fixture();
    fx.keys = CityKeys::with_set_for_test(repointed);
    let t = terms(0, COIN, 1);
    let e = fx.register(&sign(own_key(0), &t)).unwrap_err();
    assert!(is_rule(&e, "signature"), "the old key: {e:?}");
    fx.register(&sign(&new_key, &t)).expect("the new key");
    // Before the re-point the same new-key signature was worthless.
    let mut before = fixture();
    assert!(before.register(&sign(&new_key, &t)).is_err());
}

/// A zero total can never encumber anything and is refused; since Story 9.1 (D-130) so is any total below `MIN_AWARD_TOTAL`.
#[test]
fn a_zero_total_is_rejected() {
    let mut fx = fixture();
    let e = fx.register(&sign(own_key(0), &terms(0, 0, 1))).unwrap_err();
    assert!(matches!(e, AwardError::Rule(m) if m.contains("MIN_AWARD_TOTAL")), "{e:?}");
    let e = fx.register(&sign(own_key(0), &terms(0, COIN - 1, 2))).unwrap_err();
    assert!(matches!(e, AwardError::Rule(m) if m.contains("MIN_AWARD_TOTAL")), "{e:?}");
    assert_eq!(fx.counters(0).encumbered_total, 0, "nothing moved");
    fx.register(&sign(own_key(0), &terms(0, COIN, 3))).expect("exactly 1 AGC is the smallest award");
}

/// A registration outside an open block is refused before anything is read.
#[test]
fn registering_with_no_open_block_is_refused() {
    let mut fx = fixture();
    fx.awards.commit_block().unwrap();
    let e = fx.register(&sign(own_key(0), &terms(0, COIN, 1))).unwrap_err();
    assert!(matches!(e, AwardError::NoOpenBlock), "{e:?}");
}

/// Cross-check against `phase1_math::AwardRegistry`: the same cases, the same verdict, and the same encumbrance afterwards.
#[test]
fn the_node_agrees_with_the_model_on_accepted_and_rejected_outcomes() {
    let rate = CityCounters::in_memory_rate_of_city0();
    let long: Vec<u16> = (1..=17u32).map(|i| (i * 10_000 / 17) as u16).collect();
    let cases: Vec<(&str, AwardTerms, usize)> = vec![
        ("valid", terms(0, COIN, 1), 0),
        ("wrong key", terms(0, COIN, 2), 1),
        ("bad schedule: not ending at 10000", AwardTerms { schedule: vec![2500, 5000], ..terms(0, COIN, 3) }, 0),
        ("bad schedule: too long", AwardTerms { schedule: long, ..terms(0, COIN, 4) }, 0),
        ("expired", AwardTerms { expiry_epoch: EPOCH - 1, ..terms(0, COIN, 5) }, 0),
        ("zero", terms(0, 0, 6), 0),
        ("off roster", terms(CITY_COUNT as u32, COIN, 7), 0),
        ("huge", terms(0, u128::MAX / 2, 8), 0),
    ];
    for (what, t, signer) in cases {
        let mut fx = fixture();
        let sk = if signer == 0 { &keys().k0 } else { &keys().k1 };
        let signed = sign(sk, &t);
        let mut treasury = Treasury::new(rate, 0);
        treasury.open_epoch(EPOCH).unwrap();
        let mut model = AwardRegistry::new();
        let sig_ok = fx.keys.verify_city_sig(t.city, &t.digest(&G), &signed.signature);
        let m = model.register(&mut treasury, &t, sig_ok, EPOCH);
        let n = fx.register(&signed);
        assert_eq!(m.is_ok(), n.is_ok(), "{what}: model {m:?}, node {n:?}");
        if t.city == 0 {
            assert_eq!(treasury.encumbered_total, fx.counters(0).encumbered_total, "{what}");
            assert_eq!(model.get(t.city, &t.commitment).is_some(), fx.awards.get(&t.commitment).unwrap().is_some(), "{what}");
        }
    }
    // Duplicate C, in both.
    let mut fx = fixture();
    let mut treasury = Treasury::new(rate, 0);
    treasury.open_epoch(EPOCH).unwrap();
    let mut model = AwardRegistry::new();
    let t = terms(0, COIN, 1);
    let s = sign(own_key(0), &t);
    assert!(model.register(&mut treasury, &t, true, EPOCH).is_ok() && fx.register(&s).is_ok());
    assert!(model.register(&mut treasury, &t, true, EPOCH).is_err() && fx.register(&s).is_err());
    assert_eq!(treasury.encumbered_total, fx.counters(0).encumbered_total);
}

/// The reorg undo: a block's awards go with it, and the counters go back (the city engine's own journal).
#[test]
fn rolling_back_the_block_removes_its_award_and_restores_the_row_byte_for_byte() {
    let mut fx = fixture();
    let t = terms(0, COIN, 1);
    fx.register(&sign(own_key(0), &t)).unwrap();
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    assert!(fx.awards.get(&[1; 32]).unwrap().is_some());
    fx.awards.rollback_to(0).unwrap();
    fx.cities.rollback_to(0).unwrap();
    assert!(fx.awards.get(&[1; 32]).unwrap().is_none());
    assert_eq!(fx.awards.tip_height(), Some(0));
    assert_eq!(fx.counters(0), Default::default());
    // And the award can register again, in a fresh block 1.
    fx.cities.begin_block(1).unwrap();
    fx.cities.open_epoch(0, EPOCH).unwrap();
    fx.awards.begin_block(1).unwrap();
    fx.register(&sign(own_key(0), &t)).expect("C is free again after the rollback");
}

#[test]
fn blocks_are_sequential_and_a_store_reopens_at_its_tip() {
    let mut store = AwardStore::in_memory();
    assert!(matches!(store.begin_block(1), Err(AwardError::NonSequentialHeight { expected: 0, got: 1 })));
    store.begin_block(0).unwrap();
    assert!(matches!(store.begin_block(0), Err(AwardError::BlockAlreadyOpen)));
    store.commit_block().unwrap();
    assert!(matches!(store.rollback_to(0), Err(AwardError::CannotRollForward(0))));
    assert!(matches!(AwardStore::in_memory().rollback_to(0), Err(AwardError::NoHistory)));
}

#[test]
fn a_corrupt_record_is_refused_not_misread() {
    let mut raw = MemKvStore::new();
    let t = terms(0, COIN, 1);
    let rec = StoredAward {
        terms: t.clone(),
        award: phase1_math::Award::new(COIN, t.expiry_epoch),
        chain: ChainState::default(),
        key_revision: 0,
    };
    let good = rec.encode();
    assert_eq!(StoredAward::decode(&good).unwrap().terms, t);
    for cut in [0, 10, good.len() - 1] {
        assert!(StoredAward::decode(&good[..cut]).is_err(), "truncated at {cut}");
    }
    let mut bad_flag = good.clone();
    *bad_flag.last_mut().unwrap() = 2;
    assert!(StoredAward::decode(&bad_flag).is_err());
    raw.put(&award_key(0, &[1; 32]), &good[..5]).unwrap();
    assert!(AwardStore::from_store(Box::new(raw)).unwrap().get_for(0, &[1; 32]).is_err());
}

/// "Nothing in this story performs a network call", and no judge registry, quorum or threshold appears (D-45); no
/// `recipient` field (I-3 / N-1). A source scan of the module's code lines.
#[test]
fn the_module_has_no_network_call_no_judge_and_no_recipient() {
    let code: String = include_str!("../awards.rs")
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();
    for banned in ["std::net", "tokio::net", "reqwest", "hyper", "http", "judge", "quorum", "threshold", "recipient"] {
        assert!(!code.contains(banned), "awards.rs must not mention `{banned}`");
    }
}

/// D-59 section 2: `code` has NO uniqueness rule. Two awards sharing a `code` with different `C` both register.
#[test]
fn two_awards_sharing_a_code_with_different_c_both_register() {
    let mut fx = fixture();
    let a = terms(0, COIN, 1);
    let b = terms(0, COIN, 2);
    assert_eq!(a.code, b.code);
    fx.register(&sign(own_key(0), &a)).unwrap();
    fx.register(&sign(own_key(0), &b)).unwrap();
    assert!(fx.awards.get(&[1; 32]).unwrap().is_some() && fx.awards.get(&[2; 32]).unwrap().is_some());
}

/// D-59: a shared link implies a shared head, which the duplicate-`C` rule already refuses.
#[test]
fn a_shared_link_forces_a_shared_c_and_the_duplicate_c_rule_refuses_it() {
    let code = [7u8; 32];
    let mut h = crate::chain_storage::poseidon2::Poseidon2::new().expect("the hasher");
    let k1 = h.progress_link(&code, 18, 0, &G, &[9; 32]).unwrap();
    let c = h.award_commitment(&code, &ed25519_public_of(&k1), 18, 0).unwrap();
    let mut fx = fixture();
    let first = AwardTerms { code, commitment: c, ..terms(0, COIN, 0) };
    let second = AwardTerms { code, commitment: c, ..terms(0, 2 * COIN, 0) };
    fx.register(&sign(own_key(0), &first)).unwrap();
    let e = fx.register(&sign(own_key(0), &second)).unwrap_err();
    assert!(is_rule(&e, "duplicate C"), "{e:?}");
}

/// The signed layout is what the social layer reproduces, so its byte order is pinned, not only its coverage: moving
/// `code` (D-59) or any other field changes this vector. Recomputed independently: SHA-256 over `P(b"AGC/v1/award") || [7; 32] ||
/// 3u32 || 5e9u128 || 42u32 || [9; 32] || 4u16 || 2500, 5000, 7500, 10000 (u16 each)`, all big-endian, `P` the 64-byte chain prefix
/// (D-212: tag, the chain's genesis hash, zeros). The vector is for the genesis `[0x11; 32]` (`mechanisms.md` §11).
#[test]
fn the_award_digest_matches_a_known_answer_vector() {
    let t = AwardTerms {
        code: [7; 32],
        city: 3,
        total: 5 * COIN,
        schedule: vec![2500, 5000, 7500, 10_000],
        commitment: [9; 32],
        expiry_epoch: 42,
    };
    let g = [0x11u8; 32];
    // 64 (the chain prefix) + 32 + 4 + 16 + 4 + 32 + 2 + 8: the digest's preimage grew by the prefix block alone; nothing on the wire did.
    assert_eq!(t.canonical_bytes(&g).len(), 64 + 110 - b"AGC/v1/award".len());
    assert_eq!(t.canonical_bytes(&g)[..12], *b"AGC/v1/award");
    assert_eq!(t.canonical_bytes(&g)[12..44], g);
    let hex = t.digest(&g).iter().map(|x| format!("{x:02x}")).collect::<String>();
    assert_eq!(hex, "6ff592b7b7507b54805531aa85439a31344dfe645558d812092f0411b5064cf7");
    assert_eq!(t.digest(&g), <[u8; 32]>::from(Sha256::digest(t.canonical_bytes(&g))), "the cached prefix state hashes what canonical_bytes says");
    assert_ne!(t.digest(&[0x12; 32]), t.digest(&g), "another chain's genesis gives another digest (D-212)");
}

/// **D-212 / Story 12.1:** an award, a cancellation and a first sync signed for ANOTHER chain are refused here, by the same reason as a
/// bad signature; the same items signed for THIS chain are accepted exactly as before. The store's genesis is the one set by
/// `set_chain_genesis` (what `AgcChainState` sets from the network).
#[test]
fn an_award_a_cancellation_and_a_first_sync_signed_for_another_chain_are_refused() {
    let other = [0x77u8; 32];
    // Award.
    let mut fx = fixture();
    let t = terms(0, TOTAL, 0x01);
    let foreign = SignedAward { terms: t.clone(), signature: own_key(0).sign(&t.digest(&other)).to_bytes() };
    assert!(is_rule(&fx.register(&foreign).unwrap_err(), "signature"));
    fx.register(&sign(own_key(0), &t)).expect("this chain's own signature is accepted");
    // The same store, moved to another chain: the award that verified a moment ago no longer does.
    let mut moved = fixture();
    moved.awards.set_chain_genesis(other);
    assert!(is_rule(&moved.register(&sign(own_key(0), &t)).unwrap_err(), "signature"));
    moved.register(&foreign).expect("and the one signed for the new chain is");
    // Cancellation.
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let ct = cancel_terms(0, &c);
    let foreign = SignedCancel { terms: ct.clone(), signature: own_key(0).sign(&ct.digest(&other)).to_bytes() };
    assert!(is_rule(&fx.cancel(&foreign).unwrap_err(), "signature"));
    // First sync.
    let sig = ed25519_sign(&k[1], &phase1_math::sync_message(&other, &c, &PAYEE));
    let e = fx.awards.sync(&c, &ed25519_public_of(&k[1]), PAYEE, &sig, fx.epoch, &mut h).unwrap_err();
    assert!(is_rule(&e, "signature by k1"), "{e:?}");
    fx.sync(&c, &k[1], &mut h).expect("this chain's own sync is accepted");
    fx.cancel(&sign_cancel(own_key(0), &ct)).expect("and its own cancellation");
}

// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────
// Story 5.3: releasing payment in stages against a hash chain. The hash is the node's one Poseidon2 handle (in process,
// `poseidon2/`), so these tests run the REAL chain, not a stand-in. `code` is sampled below the BN254 modulus (D-61 section 5).
// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

use crate::chain_storage::{
    city_keys::{ed25519_public_of, ed25519_sign, Ed25519Strict},
    poseidon2::{from_u64, Field, Poseidon2, Poseidon2Error},
};

/// A bare `AwardStore` carries the all-zero chain genesis (`set_chain_genesis` is called only by `AgcChainState`); signer and verifier agree on it.
const G: [u8; 32] = [0u8; 32];
const CODE: Field = [0x07; 32];
const THIRDS: [u16; 3] = [3333, 6666, 10_000];
/// A canonical field element (below the BN254 modulus, whose top byte is 0x30): a first sync refuses any other payee (DW-149).
const PAYEE: Field = [0x0A; 32];
/// 300 AGC: city 0's monthly cap at epoch 12 is 723.2 AGC (Lavāsān, Z4, 7,232 AGC a year since D-843, Story 1.26; 800 AGC at 8,000 under D-809,
/// Story 1.24; 400 AGC as a Z5 city under D-806), so the spec's 6,000 AGC worked example (Z1) lives in
/// `reference/phase1-math/tests/stages.rs`; this is its third-for-third scaling: 99.99 / 99.99 / 100.02.
const TOTAL: u128 = 300 * COIN;

fn hasher() -> Poseidon2 {
    Poseidon2::new().expect("the hasher")
}

/// A chain built backwards (D-47): `k[n + 1]` is `from_u64(seed)`, `k[i - 1] = progress_link(code, k[i])`, `C = commit(k[1])`.
/// Index 0 is unused so the indices read as the spec's `k1..k(n+1)`; checkpoint `i` (0-based) is released by `k[i + 2]`.
fn chain(h: &mut Poseidon2, code: Field, n: usize, seed: u64) -> (Vec<Field>, Field) {
    let mut k = vec![[0u8; 32]; n + 2];
    k[n + 1] = from_u64(seed);
    for i in (1..=n).rev() {
        k[i] = h.progress_link(&code, EPOCH + 6, 0, &G, &k[i + 1]).unwrap();
    }
    // D-132, D-134: `C` commits to `K1`, the PUBLIC key of the seed `k[1]`, and to the award's expiry (`chain_terms`: EPOCH + 6).
    let c = h.award_commitment(&code, &ed25519_public_of(&k[1]), EPOCH + 6, 0).unwrap();
    (k, c)
}

fn chain_terms(total: u128, code: Field, c: Field, schedule: &[u16]) -> AwardTerms {
    AwardTerms { code, city: 0, total, schedule: schedule.to_vec(), commitment: c, expiry_epoch: EPOCH + 6 }
}

/// A fixture with one award of `total` registered on a real chain, plus the chain's links, `C` and a hasher.
fn staged_award(total: u128, schedule: &[u16]) -> (Fx, Vec<Field>, Field, Poseidon2) {
    let mut h = hasher();
    let (k, c) = chain(&mut h, CODE, schedule.len(), 99);
    let mut fx = fixture();
    fx.register(&sign(own_key(0), &chain_terms(total, CODE, c, schedule))).unwrap();
    (fx, k, c, h)
}

impl Fx {
    /// The honest sync: `k1` (the SEED) signs `(C, PAYEE)`; the chain sees `K1`, the payee and the signature.
    fn sync(&mut self, c: &Field, k1: &Field, h: &mut Poseidon2) -> Result<(), AwardError> {
        self.sync_for(c, k1, PAYEE, h)
    }
    fn sync_for(&mut self, c: &Field, k1: &Field, payee: Field, h: &mut Poseidon2) -> Result<(), AwardError> {
        let sig = ed25519_sign(k1, &phase1_math::sync_message(&G, c, &payee));
        self.awards.sync(c, &ed25519_public_of(k1), payee, &sig, self.epoch, h)
    }
    fn release(&mut self, c: &Field, k: &Field, bps: u16, h: &mut Poseidon2) -> Result<Released, AwardError> {
        self.awards.release(c, k, bps, &mut self.cities, self.epoch, h)
    }
    fn staged(&self, c: &Field) -> StoredAward {
        self.awards.get(c).unwrap().expect("registered")
    }
}

/// Matrix row 1: `k1` with `H(TAG_AWARD_COMMIT, code, k1) = C`: payee bound, 0 paid, available and outflow unchanged.
#[test]
fn the_first_sync_binds_the_payee_and_pays_nothing() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let before = (fx.counters(0), fx.cities.available(0, EPOCH).unwrap());
    fx.sync(&c, &k[1], &mut h).unwrap();
    let s = fx.staged(&c);
    assert_eq!(s.chain.payee, Some(PAYEE));
    assert_eq!(s.chain.last_link, ed25519_public_of(&k[1]), "only the last verified link is stored: K1, the public key, until the first release links k2");
    assert!(!s.chain.linked);
    assert_eq!(s.award.released, 0);
    assert_eq!((fx.counters(0), fx.cities.available(0, EPOCH).unwrap()), before, "0 paid");
}

/// DW-149 (Story 2.19): the payee a first sync binds becomes a note's `pk`, which the hash refuses unless canonical (D-61), so a
/// non-canonical payee would strand the award at its first release. Refused at the sync, nothing staged; a canonical one binds.
#[test]
fn a_first_sync_naming_a_non_canonical_payee_is_refused_and_stages_nothing() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let before = fx.staged(&c).chain;
    let modulus = crate::validation::payment::BN254_FR_MODULUS_BE;
    for bad in [modulus, [0xAA; 32], [0xFF; 32]] {
        let e = fx.sync_for(&c, &k[1], bad, &mut h).unwrap_err();
        assert!(matches!(e, AwardError::Rule(m) if m.contains("canonical")), "{e:?}");
        assert_eq!(fx.staged(&c).chain, before, "a refused sync binds nothing");
    }
    // The largest canonical value binds.
    let mut largest = modulus;
    largest[31] -= 1;
    fx.sync_for(&c, &k[1], largest, &mut h).unwrap();
    assert_eq!(fx.staged(&c).chain.payee, Some(largest));
}

/// Story 2.19: the journal admits exactly one 1-byte key, the release counter. Any other single byte (the unjournaled
/// `META_TIP_HEIGHT` among them) is a corrupt record, never a before-image a rewind would write back.
#[test]
fn the_journal_admits_the_release_counter_and_no_other_one_byte_key() {
    let ok: BeforeImage = vec![(RELEASE_COUNT_KEY.to_vec(), Some(7u64.to_be_bytes().to_vec())), (RELEASE_COUNT_KEY.to_vec(), None)];
    assert_eq!(de_journal(&ser_journal(&ok)).unwrap(), ok);
    for key in [META_TIP_HEIGHT, [0x00], [0x05]] {
        let bad: BeforeImage = vec![(key.to_vec(), None)];
        assert!(matches!(de_journal(&ser_journal(&bad)), Err(AwardError::Corrupt(_))), "key {key:?}");
    }
}

/// Matrix rows 2 and 8 and the first acceptance criterion: The founder's thirds (scaled to 300 AGC: 99.99 / 99.99 / 100.02) pay exactly the
/// total, and a release converts encumbered into outflow without changing `available`.
#[test]
fn prems_thirds_pay_exactly_the_total_to_the_bound_payee_and_leave_available_unchanged() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    let avail = fx.cities.available(0, EPOCH).unwrap();
    let mut paid = Vec::new();
    for (i, &bps) in THIRDS.iter().enumerate() {
        let r = fx.release(&c, &k[i + 2], bps, &mut h).unwrap();
        assert_eq!(r.payee, PAYEE);
        paid.push(r.due);
        assert_eq!(fx.cities.available(0, EPOCH).unwrap(), avail, "a release does not change `available`");
        assert_eq!(fx.staged(&c).chain.last_link, k[i + 2]);
    }
    assert_eq!(paid, vec![99_990_000_000, 99_990_000_000, 100_020_000_000]);
    assert_eq!(paid.iter().sum::<u128>(), TOTAL);
    assert_eq!(fx.counters(0).outflow, TOTAL);
    assert_eq!(fx.counters(0).encumbered_total, fx.counters(0).disencumbered_total, "the encumbrance is fully converted");
    assert!(fx.staged(&c).award.settled);
}

/// Story 5.4 (D-13, D-52): a release mints `due` less what the city's collected demurrage covers, demurrage drawn first, and the
/// attribution is published in the city's `minted` counter. With no demurrage every tranche is minted whole.
#[test]
fn a_release_mints_only_the_part_collected_demurrage_does_not_cover() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.cities.credit(0, TOTAL / 2).unwrap();
    let mut minted = Vec::new();
    for (i, &bps) in THIRDS.iter().enumerate() {
        let r = fx.release(&c, &k[i + 2], bps, &mut h).unwrap();
        assert!(r.mint <= r.due);
        minted.push(r.mint);
    }
    // 150 AGC of demurrage against 99.99 / 99.99 / 100.02: covers the first whole and 50.01 of the second.
    assert_eq!(minted, vec![0, 49_980_000_000, 100_020_000_000]);
    assert_eq!(fx.counters(0).minted, TOTAL / 2);
    assert_eq!(fx.counters(0).outflow - fx.counters(0).minted, TOTAL / 2, "the demurrage drawn");
}

/// Matrix rows 3-5 and 7, and "no tranche is ever payable twice": replay, out of order, random bytes, a foreign chain.
#[test]
fn a_replayed_out_of_order_random_or_foreign_link_pays_nothing() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.release(&c, &k[2], 3333, &mut h).unwrap();
    let snap = (fx.counters(0), fx.staged(&c).chain, fx.staged(&c).award.released);
    let (other, _) = chain(&mut h, [0x08; 32], 3, 99); // another award's chain: same seed, different `code`
    assert_ne!(other[3], k[3]);
    let attempts: Vec<(&str, Field, u16)> = vec![
        ("replayed k2", k[2], 3333),
        ("replayed k2 at the next mark", k[2], 6666),
        ("k4 before k3", k[4], 10_000),
        ("k4 at the 66% mark", k[4], 6666),
        ("k3 at the wrong mark", k[3], 10_000),
        ("k1 (the previous link)", k[1], 6666),
        ("random bytes", [0x5A; 32], 6666),
        ("a foreign award's link", other[3], 6666),
        ("zeros", [0; 32], 6666),
    ];
    for (what, link, bps) in attempts {
        assert!(matches!(fx.release(&c, &link, bps, &mut h), Err(AwardError::Rule(_))), "{what}");
        assert_eq!((fx.counters(0), fx.staged(&c).chain, fx.staged(&c).award.released), snap, "{what}: nothing moved");
    }
    // And the chain is intact: the right link still pays.
    assert_eq!(fx.release(&c, &k[3], 6666, &mut h).unwrap().due, 99_990_000_000);
}

#[test]
fn a_replay_is_refused_for_the_ratchets_reason() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.release(&c, &k[2], 3333, &mut h).unwrap();
    let e = fx.release(&c, &k[2], 3333, &mut h).unwrap_err();
    assert!(is_rule(&e, "strictly increase"), "{e:?}");
}

/// A sync with the wrong `k1`, a second sync, and a release before any sync.
#[test]
fn only_the_right_k1_syncs_once_and_nothing_releases_before_it() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    assert!(fx.release(&c, &k[2], 3333, &mut h).is_err(), "no release before the first sync");
    for bad in [[0x5A; 32], k[2], k[3], [0; 32]] {
        assert!(matches!(fx.sync(&c, &bad, &mut h), Err(AwardError::Rule(_))));
        assert_eq!(fx.staged(&c).chain, ChainState::default());
    }
    assert!(is_rule(&fx.sync(&[0x33; 32], &k[1], &mut h).unwrap_err(), "no award"), "C is the key");
    fx.sync(&c, &k[1], &mut h).unwrap();
    // The first payee stays: a second sync, even by someone else, changes nothing.
    let e = fx.sync_for(&c, &k[1], [0xBB; 32], &mut h).unwrap_err();
    assert!(is_rule(&e, "already synced"), "{e:?}");
    assert_eq!(fx.staged(&c).chain.payee, Some(PAYEE));
}

/// Matrix row 9: after expiry nothing pays, the first sync included, and the remainder returns through the model's `expire`.
#[test]
fn nothing_is_payable_after_expiry_and_the_remainder_returns() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let late = EPOCH + 7;
    fx.epoch = late;
    let e = fx.sync(&c, &k[1], &mut h).unwrap_err();
    fx.epoch = EPOCH;
    assert!(is_rule(&e, "expired"), "a late first sync: {e:?}");
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.release(&c, &k[2], 3333, &mut h).unwrap();
    let e = fx.awards.release(&c, &k[3], 6666, &mut fx.cities, late, &mut h).unwrap_err();
    assert!(is_rule(&e, "expired"), "{e:?}");
    // The remainder has returned: expiry disencumbers what was not paid, and what was paid stays paid.
    let mut award = fx.staged(&c).award;
    fx.cities.open_epoch(0, late).unwrap(); // DW-142: an expiry names the open block's epoch
    let rem = fx.cities.expire(0, &mut award, late).unwrap();
    assert_eq!(rem, TOTAL - 99_990_000_000);
    assert!(award.settled);
}

/// Matrix row 10: a link submitted by someone other than the payee still pays, to the bound payee. The submitter is not an
/// input at all: the only address a release ever names is the one stored at the first sync.
#[test]
fn a_release_pays_the_bound_payee_whoever_submits_it() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    assert_eq!(fx.release(&c, &k[2], 3333, &mut h).unwrap().payee, PAYEE);
}

/// Matrix row 12 (R-14): a release that would exceed what the city's fund holds for it is rejected, and nothing moves. The
/// record is tampered to claim a total the claim never encumbered.
#[test]
fn a_release_that_would_breach_r14_is_rejected() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    let mut s = fx.staged(&c);
    s.terms.total *= 10;
    s.award.total *= 10;
    s.award.encumbered *= 10;
    fx.awards.store.put(&award_key(0, &c), &s.encode()).unwrap();
    let snap = fx.counters(0);
    let e = fx.release(&c, &k[2], 3333, &mut h).unwrap_err();
    assert!(matches!(e, AwardError::Cities(CityError::Rule(m)) if m.contains("encumbered")), "{e:?}");
    assert_eq!(fx.counters(0), snap);
    assert_eq!(fx.staged(&c).award.released, 0);
}

/// Matrix row 11 (D-61): a non-canonical link is "a random 32 bytes that does not verify". It pays nothing.
#[test]
fn a_non_canonical_link_pays_nothing() {
    use crate::validation::payment::BN254_FR_MODULUS_BE;
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    let snap = (fx.counters(0), fx.staged(&c).chain);
    for bad in [BN254_FR_MODULUS_BE, [0xFF; 32]] {
        let e = fx.release(&c, &bad, 3333, &mut h).unwrap_err();
        assert!(is_rule(&e, "refused its input"), "{e:?}");
        assert_eq!((fx.counters(0), fx.staged(&c).chain), snap);
    }
}

/// Matrix row 12 (D-61 section 5), SUPERSEDED by Story 17.12 (DR-21): an award whose `code` is non-canonical used to register and sit unclaimable;
/// it is now refused at registration, by name, beside the `C` check, and nothing is staged. `modulus - 1` registers (A6, A7).
#[test]
fn an_award_with_a_non_canonical_code_is_refused_at_registration_by_name() {
    use crate::validation::payment::BN254_FR_MODULUS_BE;
    let mut fx = fixture();
    let before = (fx.counters(0), fx.awards.pending.len());
    for bad_code in [[0xFF; 32], BN254_FR_MODULUS_BE] {
        let t = AwardTerms { code: bad_code, ..chain_terms(TOTAL, bad_code, [0x24; 32], &THIRDS) };
        let e = fx.register(&sign(own_key(0), &t)).unwrap_err();
        assert!(is_rule(&e, "code is not a canonical field element"), "{e:?}");
    }
    assert_eq!((fx.counters(0), fx.awards.pending.len()), before, "a refused award stages nothing and claims nothing");
    let mut below = BN254_FR_MODULUS_BE;
    below[31] -= 1;
    let t = AwardTerms { code: below, ..chain_terms(TOTAL, below, [0x25; 32], &THIRDS) };
    fx.register(&sign(own_key(0), &t)).expect("modulus - 1 is canonical");
}

/// D-61 section 7 (Jean): the POISONED-HASHER test. A stranger's bytes reach the node's one hasher through a release; this
/// fails if any of them can leave the handle unable to verify the next, valid block. 200 bad links, then a valid sync, a valid
/// release, and a known-answer hash, all on the SAME handle.
#[test]
fn bad_links_cannot_poison_the_one_hasher() {
    use crate::validation::payment::BN254_FR_MODULUS_BE;
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let mut rng = 0x9E3779B97F4A7C15u64;
    let mut bad = |i: usize| -> Field {
        let mut f = [0u8; 32];
        for b in f.iter_mut() {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            *b = (rng >> 24) as u8;
        }
        if i % 3 == 0 {
            f = BN254_FR_MODULUS_BE; // exactly the modulus
        } else {
            f[0] |= 0x31; // at or above the modulus's top byte
        }
        f
    };
    for i in 0..200 {
        let link = bad(i);
        assert!(fx.sync(&c, &link, &mut h).is_err());
    }
    fx.sync(&c, &k[1], &mut h).expect("the handle still verifies a valid k1");
    for i in 0..200 {
        let link = bad(i);
        assert!(fx.release(&c, &link, 3333, &mut h).is_err());
    }
    assert_eq!(fx.release(&c, &k[2], 3333, &mut h).expect("and a valid release").due, 99_990_000_000);
    assert_eq!(h.node(&from_u64(6), &from_u64(7)).unwrap(), crate::chain_storage::poseidon2::NODE_6_7);
}

/// A hasher that fails (for any reason) is a rejection: nothing is staged and the record is byte for byte as it was.
#[test]
fn a_failing_hasher_is_a_rejection_that_stages_nothing() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let dead = |_: &[Field]| -> Result<Field, Poseidon2Error> { Err(Poseidon2Error::NonCanonical { index: 0 }) };
    let raw = |fx: &Fx| fx.awards.store.get(&award_key(0, &c)).unwrap();
    let pending = fx.awards.pending.len();
    let before = raw(&fx);
    let sig = ed25519_sign(&k[1], &phase1_math::sync_message(&G, &c, &PAYEE));
    assert!(is_rule(&fx.awards.sync_with(dead, &c, &ed25519_public_of(&k[1]), PAYEE, &sig, EPOCH).unwrap_err(), "refused its input"));
    assert_eq!((raw(&fx), fx.awards.pending.len()), (before.clone(), pending));
    fx.sync(&c, &k[1], &mut h).unwrap();
    let (before, pending, snap) = (raw(&fx), fx.awards.pending.len(), fx.counters(0));
    let e = fx.awards.release_with(dead, &c, &k[2], 3333, &mut fx.cities, EPOCH).unwrap_err();
    assert!(is_rule(&e, "refused its input"), "{e:?}");
    assert_eq!((raw(&fx), fx.awards.pending.len(), fx.counters(0)), (before, pending, snap));
}

/// Fuzz: random schedules and chain lengths, each cumulative payout equals `total * bps / 10000` (the model's formula; the
/// model itself is cross-checked by `the_node_agrees_with_the_model_on_every_step_of_a_script`), tranches sum to `total`
/// exactly, and no tranche pays twice.
#[test]
fn fuzz_random_schedules_sum_to_exactly_the_total_and_never_pay_twice() {
    let mut h = hasher();
    let mut rng = 0xD1B54A32D192ED03u64;
    let mut next = move || {
        rng ^= rng << 13;
        rng ^= rng >> 7;
        rng ^= rng << 17;
        rng
    };
    for round in 0..40u64 {
        let n = 1 + (next() % MAX_CHECKPOINTS as u64) as usize;
        let mut marks = std::collections::BTreeSet::new();
        while marks.len() < n - 1 {
            marks.insert(1 + (next() % 9999) as u16);
        }
        let mut schedule: Vec<u16> = marks.into_iter().collect();
        schedule.push(10_000);
        let total = 1 + u128::from(next()) % (TOTAL);
        let (k, c) = chain(&mut h, CODE, n, round + 1);
        let mut fx = fixture();
        fx.register(&sign(own_key(0), &chain_terms(total, CODE, c, &schedule))).unwrap();
        fx.sync(&c, &k[1], &mut h).unwrap();
        let mut paid = 0u128;
        for (i, &bps) in schedule.iter().enumerate() {
            let due = fx.release(&c, &k[i + 2], bps, &mut h).unwrap().due;
            paid += due;
            assert_eq!(paid, total * u128::from(bps) / 10_000);
            assert!(fx.release(&c, &k[i + 2], bps, &mut h).is_err(), "round {round}: stage {i} paid twice");
        }
        assert_eq!(paid, total, "round {round}: no dust, schedule {schedule:?}");
        assert_eq!(fx.counters(0).outflow, total);
    }
}

/// Cross-check against `phase1_math::AwardRegistry`: the same script of valid and invalid steps gives the same verdicts,
/// the same payee and tranche, and the same counters.
#[test]
fn the_node_agrees_with_the_model_on_every_step_of_a_script() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let mut mh = hasher();
    let rate = CityCounters::in_memory_rate_of_city0();
    let mut treasury = Treasury::new(rate, 0);
    treasury.open_epoch(EPOCH).unwrap();
    let mut model = AwardRegistry::new();
    let t = chain_terms(TOTAL, CODE, c, &THIRDS);
    model.register(&mut treasury, &t, true, EPOCH).unwrap();

    enum Step {
        Sync(Field),
        Rel(Field, u16),
    }
    let script = vec![
        Step::Rel(k[2], 3333),
        Step::Sync([9; 32]),
        Step::Sync(k[1]),
        Step::Sync(k[1]),
        Step::Rel(k[3], 6666),
        Step::Rel([0xFF; 32], 3333),
        Step::Rel(k[2], 6666),
        Step::Rel(k[2], 3333),
        Step::Rel(k[2], 3333),
        Step::Rel(k[3], 6666),
        Step::Rel(k[4], 10_000),
        Step::Rel(k[4], 10_000),
    ];
    for (i, step) in script.iter().enumerate() {
        let (m, n) = match step {
            Step::Sync(k1) => (
                model
                    .sync::<Poseidon2Error, Ed25519Strict>(
                        |x| mh.sponge(x),
                        0,
                        &c,
                        &ed25519_public_of(k1),
                        PAYEE,
                        &ed25519_sign(k1, &phase1_math::sync_message(&G, &c, &PAYEE)),
                        EPOCH,
                        1,
                        &G,
                    )
                    .map(|()| None),
                fx.sync(&c, k1, &mut h).map(|()| None),
            ),
            Step::Rel(kk, bps) => (
                model.release(|x| mh.sponge(x), ed25519_public_of, &mut treasury, 0, &c, kk, *bps, EPOCH, 1, 0, &G).map(Some),
                fx.release(&c, kk, *bps, &mut h).map(|r| Some((r.payee, r.due))),
            ),
        };
        assert_eq!(m.is_ok(), n.is_ok(), "step {i}: model {m:?}, node {n:?}");
        // The same rule refuses: a node `Rule` carries the model's own message (one copy of the rules, NFR4).
        if let (Err(model_msg), Err(AwardError::Rule(node_msg))) = (&m, &n) {
            assert_eq!(model_msg, node_msg, "step {i}: refused for different reasons");
        }
        if let (Ok(a), Ok(b)) = (&m, &n) {
            assert_eq!(a, b, "step {i}");
        }
        assert_eq!(treasury.outflow, fx.counters(0).outflow, "step {i}");
        assert_eq!(treasury.encumbered_total - treasury.disencumbered_total, fx.counters(0).encumbered_total - fx.counters(0).disencumbered_total, "step {i}");
        assert_eq!(model.get(0, &c).unwrap().released, fx.staged(&c).award.released, "step {i}");
        assert_eq!(model.chain_state(0, &c).unwrap(), &fx.staged(&c).chain, "step {i}");
    }
    assert_eq!(fx.counters(0).outflow, TOTAL);
}

/// The reorg undo: a block's sync and release go with it, byte for byte.
#[test]
fn rolling_back_a_block_undoes_its_sync_and_release() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    let registered = fx.awards.store.get(&award_key(0, &c)).unwrap();
    let counters = fx.counters(0);
    fx.awards.begin_block(2).unwrap();
    fx.cities.begin_block(2).unwrap();
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.release(&c, &k[2], 3333, &mut h).unwrap();
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    assert_ne!(fx.awards.store.get(&award_key(0, &c)).unwrap(), registered);
    fx.awards.rollback_to(1).unwrap();
    fx.cities.rollback_to(1).unwrap();
    assert_eq!(fx.awards.store.get(&award_key(0, &c)).unwrap(), registered);
    assert_eq!(fx.counters(0), counters);
}

/// A chain whose final link `k(n+1)` is all zero (`from_u64(0)`, a canonical field element the social layer may pick) settles,
/// and the settled record still decodes: a zero last link is NOT corruption for a bound award, or a validly settled award
/// would read back `Corrupt` for ever.
#[test]
fn a_chain_whose_final_link_is_zero_settles_and_its_record_still_reads() {
    let mut h = hasher();
    let (k, c) = chain(&mut h, CODE, THIRDS.len(), 0);
    assert_eq!(k[THIRDS.len() + 1], [0u8; 32]);
    let mut fx = fixture();
    fx.register(&sign(own_key(0), &chain_terms(TOTAL, CODE, c, &THIRDS))).unwrap();
    fx.sync(&c, &k[1], &mut h).unwrap();
    for (i, &bps) in THIRDS.iter().enumerate() {
        fx.release(&c, &k[i + 2], bps, &mut h).unwrap();
    }
    let s = fx.staged(&c);
    assert!(s.award.settled);
    assert_eq!((s.chain.payee, s.chain.last_link), (Some(PAYEE), [0u8; 32]));
    assert_eq!(StoredAward::decode(&s.encode()).unwrap().chain, s.chain, "a bound record round-trips");
    assert!(is_rule(&fx.release(&c, &k[THIRDS.len() + 1], 10_000, &mut h).unwrap_err(), "settled"));
}

/// Boundaries: a sync or release with no block open is refused, and a corrupt chain state is refused, not misread.
#[test]
fn no_open_block_and_corrupt_chain_state_are_refused() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let good = fx.awards.store.get(&award_key(0, &c)).unwrap().unwrap();
    // The flag byte sits 66 from the end (flag 1 + payee 32 + link 32 + settled 1 = 66).
    let flag = good.len() - 66;
    let mut bad = good.clone();
    bad[flag] = 3;
    assert!(StoredAward::decode(&bad).is_err());
    let mut bad = good.clone();
    bad[flag + 1] = 1; // an unbound award that carries a payee
    assert!(StoredAward::decode(&bad).is_err());
    let mut bad = good.clone();
    bad[flag + 40] = 1; // ... or a link
    assert!(StoredAward::decode(&bad).is_err());
    fx.awards.commit_block().unwrap();
    assert!(matches!(fx.sync(&c, &k[1], &mut h), Err(AwardError::NoOpenBlock)));
    assert!(matches!(fx.release(&c, &k[2], 3333, &mut h), Err(AwardError::NoOpenBlock)));
}

/// AC: "the diff contains no network call and no signature verification in the per-stage path" (N-2). A source scan of
/// `sync_with` and `release_with`.
#[test]
fn the_per_stage_path_has_no_signature_check_and_no_network_call() {
    let src = include_str!("../awards.rs");
    // Story 9.7: the FIRST sync verifies one signature (k1's, `sync_core`); the per-stage path is the releases, from `release` on.
    let start = src.find("pub fn release(").unwrap();
    let end = src.find("pub fn commit_block").unwrap();
    let body: String =
        src[start..end].lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n").to_lowercase();
    for banned in [
        "verify_city_sig",
        "signature",
        "ed25519strict",
        "verify_strict",
        "ed25519_dalek",
        "city_keys",
        "citykeys",
        ".verify(",
        "std::net",
        "tokio",
        "reqwest",
        "hyper",
    ] {
        assert!(!body.contains(banned), "the stage path must not mention `{banned}`");
    }
    // The only Ed25519 the releases touch is the first release's scalar multiplication (`ed25519_public_of`), never a verify.
    assert_eq!(body.matches("ed25519").count(), body.matches("ed25519_public_of").count());
    // The first sync (`sync_with` up to `release`) verifies k1's signature and nothing else: no city signature, no network.
    let sync_start = src.find("pub fn sync_with").unwrap();
    let sync_body: String = src[sync_start..start]
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
        .to_lowercase();
    for banned in ["verify_city_sig", "std::net", "tokio", "reqwest", "hyper"] {
        assert!(!sync_body.contains(banned), "the first-sync path must not mention `{banned}`");
    }
}

/// Story 5.3 owes a fault-injection test: every release is written in the block's ONE atomic batch. Engines over a
/// `StagedChain`; for every write index of the sync's batch and of the release's batch, a fault leaves the committed rows
/// exactly as they were (and the engines, rebuilt from them, still accept the same block), and with no fault the batch lands.
#[test]
fn a_fault_at_every_write_of_a_sync_or_a_release_batch_leaves_the_committed_rows_untouched() {
    use crate::chain_storage::{
        atomic::{MemAtomicStore, StagedChain},
        kv::AgcTable,
    };
    type Engines = (AwardStore, CityCounters);
    let open = |sc: &StagedChain| -> Engines {
        (
            AwardStore::from_store(sc.table(AgcTable::Awards)).unwrap(),
            CityCounters::from_stores(
                sc.table(AgcTable::CityRoster),
                sc.table(AgcTable::CityCounters),
                sc.table(AgcTable::CityJournal),
            )
            .unwrap(),
        )
    };
    let mut h = hasher();
    let (k, c) = chain(&mut h, CODE, THIRDS.len(), 7);
    let sc = StagedChain::new(Box::new(MemAtomicStore::new()));
    let (mut awards, mut cities) = open(&sc);
    cities.write_genesis_roster().unwrap();
    for height in 0..=1u64 {
        cities.begin_block(height).unwrap();
        awards.begin_block(height).unwrap();
        if height == 1 {
            cities.open_epoch(0, EPOCH).unwrap();
            let t = chain_terms(TOTAL, CODE, c, &THIRDS);
            let keys = CityKeys::with_set_for_test(keys().set.clone());
            awards.register(&sign(own_key(0), &t), &keys, &mut cities, EPOCH).unwrap();
        }
        cities.commit_block().unwrap();
        awards.commit_block().unwrap();
        sc.commit().unwrap();
    }

    // The sync (height 2) and then the release (height 3): each is its own block, each its own batch.
    for height in [2u64, 3] {
        let stage = |awards: &mut AwardStore, cities: &mut CityCounters, h: &mut Poseidon2| {
            cities.begin_block(height).unwrap();
            awards.begin_block(height).unwrap();
            if height == 2 {
                awards
                    .sync(&c, &ed25519_public_of(&k[1]), PAYEE, &ed25519_sign(&k[1], &phase1_math::sync_message(&G, &c, &PAYEE)), EPOCH, h)
                    .unwrap();
            } else {
                assert_eq!(awards.release(&c, &k[2], 3333, cities, EPOCH, h).unwrap().due, 99_990_000_000);
            }
            cities.commit_block().unwrap();
            awards.commit_block().unwrap();
        };
        let pre = sc.snapshot().unwrap();
        let (mut awards, mut cities) = open(&sc);
        stage(&mut awards, &mut cities, &mut h);
        let n = sc.staged_len();
        assert!(n >= 3, "the batch carries the award row, the journal and the tip (and the counters on a release): {n}");
        sc.discard();
        for i in 0..=n {
            let (mut awards, mut cities) = open(&sc);
            stage(&mut awards, &mut cities, &mut h);
            sc.inject_fault_at(Some(i));
            assert!(sc.commit().is_err(), "height {height}: a fault at write {i} must fail the commit");
            sc.discard();
            assert_eq!(sc.snapshot().unwrap(), pre, "height {height}: a fault at write {i} left the rows between");
        }
        let (mut awards, mut cities) = open(&sc);
        stage(&mut awards, &mut cities, &mut h);
        assert_eq!(sc.commit().unwrap(), n);
        assert_ne!(sc.snapshot().unwrap(), pre);
    }
    let (awards, _) = open(&sc);
    let s = awards.get(&c).unwrap().unwrap();
    assert_eq!((s.award.released, s.chain.last_link), (99_990_000_000, k[2]));
}

// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────
// Story 5.7: cancel an award and release its encumbrance (`design.md` §6.5a, D-46 item 4, D-52).
// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

use phase1_math::CancelTerms;

fn cancel_terms(city: u32, c: &Field) -> CancelTerms {
    CancelTerms { code: CODE, city, commitment: *c }
}

fn sign_cancel(key: &TestKey, t: &CancelTerms) -> SignedCancel {
    SignedCancel { terms: t.clone(), signature: key.sign(&t.digest(&G)).to_bytes() }
}

impl Fx {
    fn cancel(&mut self, s: &SignedCancel) -> Result<u128, AwardError> {
        self.awards.cancel(s, &self.keys, &mut self.cities, self.epoch)
    }
    fn live(&self, city: u32) -> u128 {
        let s = self.counters(city);
        s.encumbered_total - s.disencumbered_total
    }
}

fn own_cancel(c: &Field) -> SignedCancel {
    sign_cancel(own_key(0), &cancel_terms(0, c))
}

/// Row 1: 0 tranches paid: the full total disencumbers, `outflow` does not move, the cap headroom already consumed is NOT
/// refunded, and the city can commit the money again within that same cap.
#[test]
fn a_cancellation_before_any_payment_disencumbers_the_whole_total_and_moves_no_money() {
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    let before = fx.counters(0);
    let avail_before = fx.cities.available(0, EPOCH).unwrap();
    assert_eq!(fx.cancel(&own_cancel(&c)).unwrap(), TOTAL);
    let after = fx.counters(0);
    assert_eq!(after.disencumbered_total, before.disencumbered_total + TOTAL);
    assert_eq!(after.outflow, before.outflow, "a cancellation moves no money");
    assert_eq!(after.minted, before.minted);
    assert_eq!(after.claimed_in_epoch, before.claimed_in_epoch, "cap headroom consumed is not refunded");
    assert_eq!(fx.live(0), 0);
    assert_eq!(fx.cities.available(0, EPOCH).unwrap(), avail_before + TOTAL);
    assert!(fx.staged(&c).award.settled);
    // The money can be committed again, only within the cap headroom that is left (723.2 - 300 = 423.2 AGC). City 0's frozen rate is
    // pinned here so a roster change re-baselines this test loudly instead of moving the cap under it.
    assert_eq!(CityCounters::in_memory_rate_of_city0(), 7_232 * COIN, "city 0 (Lavāsān) is Z4 at 7,232 AGC a year (D-843)");
    let e = fx.register(&sign(own_key(0), &terms(0, 424 * COIN, 0x21))).unwrap_err();
    assert!(matches!(&e, AwardError::Cities(CityError::Rule(m)) if m.contains("cap")), "cap headroom is not refunded: {e:?}");
    fx.register(&sign(own_key(0), &terms(0, 423 * COIN, 0x22))).unwrap();
}

/// Row 2: after two of three tranches only the remainder disencumbers; the worker keeps what was paid; `progress` stands.
#[test]
fn a_cancellation_after_two_tranches_disencumbers_only_the_remainder() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.release(&c, &k[2], 3333, &mut h).unwrap();
    fx.release(&c, &k[3], 6666, &mut h).unwrap();
    let paid = 99_990_000_000u128 * 2;
    let before = fx.counters(0);
    assert_eq!(fx.cancel(&own_cancel(&c)).unwrap(), TOTAL - paid);
    let after = fx.counters(0);
    assert_eq!(after.disencumbered_total, before.disencumbered_total + (TOTAL - paid));
    assert_eq!(after.outflow, before.outflow, "outflow is unchanged by a cancellation");
    assert_eq!(fx.live(0), 0);
    let s = fx.staged(&c);
    assert_eq!((s.award.released, s.award.progress_bps), (paid, 6666), "no clawback; the ratchet stands");
    assert_eq!(s.chain.payee, Some(PAYEE));
}

/// Row 3: the same cancellation twice: the second moves nothing and stages nothing.
#[test]
fn a_second_cancellation_of_the_same_code_moves_nothing() {
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    fx.cancel(&own_cancel(&c)).unwrap();
    let (counters, row) = (fx.counters(0), fx.awards.store.get(&award_key(0, &c)).unwrap());
    let pending = fx.awards.pending.len();
    let e = fx.cancel(&own_cancel(&c)).unwrap_err();
    assert!(format!("{e}").contains("settled"), "{e:?}");
    assert_eq!((fx.counters(0), fx.awards.store.get(&award_key(0, &c)).unwrap(), fx.awards.pending.len()), (counters, row, pending));
}

/// Row 4 (against 5.3's live release path): once cancelled no link is accepted, the first sync included, and nothing pays.
#[test]
fn no_link_is_accepted_after_a_cancellation() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.release(&c, &k[2], 3333, &mut h).unwrap();
    fx.cancel(&own_cancel(&c)).unwrap();
    let before = (fx.counters(0), fx.staged(&c).award.released);
    for (i, bps) in [(3usize, 6666u16), (4, 10_000)] {
        let e = fx.release(&c, &k[i], bps, &mut h).unwrap_err();
        assert!(is_rule(&e, "settled"), "{e:?}");
    }
    // Cancelled before the first sync: the true k1 is refused too.
    let (mut fx2, k2, c2, mut h2) = staged_award(TOTAL, &THIRDS);
    fx2.cancel(&own_cancel(&c2)).unwrap();
    assert!(is_rule(&fx2.sync(&c2, &k2[1], &mut h2).unwrap_err(), "settled"));
    // The refused sync bound no payee, so a release cannot even reach the settled check.
    let e = fx2.release(&c2, &k2[2], 3333, &mut h2).unwrap_err();
    assert!(is_rule(&e, "not been synced"), "{e:?}");
    assert_eq!((fx.counters(0), fx.staged(&c).award.released), before, "nothing paid");
}

/// Row 5: another city's key is rejected, and so is any change to a field of a genuine signature (a replay onto another
/// city, another award sharing the code, or another code).
#[test]
fn a_cancellation_not_signed_by_the_awards_own_city_key_is_rejected() {
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    let before = (fx.counters(0), fx.awards.store.get(&award_key(0, &c)).unwrap());
    // Signed by city 1's key, claiming city 0.
    let e = fx.cancel(&sign_cancel(own_key(1), &cancel_terms(0, &c))).unwrap_err();
    assert!(is_rule(&e, "signature"), "{e:?}");
    // A genuine city-1 cancellation (its own key) replayed with city changed to 0, or code / C changed.
    let genuine = sign_cancel(own_key(1), &cancel_terms(1, &c));
    for t in [
        CancelTerms { city: 0, ..genuine.terms.clone() },
        CancelTerms { code: [0x99; 32], ..genuine.terms.clone() },
        CancelTerms { commitment: [0x98; 32], ..genuine.terms.clone() },
    ] {
        let replay = SignedCancel { terms: t, signature: genuine.signature };
        assert!(is_rule(&fx.cancel(&replay).unwrap_err(), "signature"));
    }
    // An AWARD signature is not a cancellation (domain separation).
    let award_sig = own_key(0).sign(&terms(0, TOTAL, 0x01).digest(&G)).to_bytes();
    assert!(is_rule(&fx.cancel(&SignedCancel { terms: cancel_terms(0, &c), signature: award_sig }).unwrap_err(), "signature"));
    // A valid signature of city 1 over a cancel naming city 1 but an award of city 0: its own key, the wrong award.
    // Story 17.12: the award is `(city, C)`, so city 1's cancel names no award at all (there is no `(1, C)` row); it never reaches the code check.
    assert!(is_rule(&fx.cancel(&genuine).unwrap_err(), "no award is registered"));
    assert_eq!((fx.counters(0), fx.awards.store.get(&award_key(0, &c)).unwrap()), before);
    assert_ne!(cancel_terms(0, &c).canonical_bytes(&G)[..CANCEL_DIGEST_TAG.len()], terms(0, 1, 1).canonical_bytes(&G)[..CANCEL_DIGEST_TAG.len()]);
}

/// Row 6: an unknown code (no award under that `C`) is rejected, and so is a right `C` with a wrong `code`.
#[test]
fn a_cancellation_for_an_unknown_award_is_rejected() {
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    let e = fx.cancel(&sign_cancel(own_key(0), &cancel_terms(0, &[0x55; 32]))).unwrap_err();
    assert!(is_rule(&e, "no award"), "{e:?}");
    let wrong_code = CancelTerms { code: [0x66; 32], city: 0, commitment: c };
    assert!(is_rule(&fx.cancel(&sign_cancel(own_key(0), &wrong_code)).unwrap_err(), "not this award's own"));
    assert_eq!(fx.live(0), TOTAL);
}

/// Row 7: an expired award cannot be cancelled: past its expiry, and after the expiry sweep has settled it. ⛔ The sweep only
/// runs at `epoch > expiry_epoch`, and the expiry check runs before the settled check, so a cancel after a sweep is refused as
/// "expired" at every epoch the chain can reach; "already settled" is reached only by a second cancellation (row 3).
#[test]
fn an_already_expired_award_cannot_be_cancelled() {
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    // The boundary: the award's last live epoch (`expiry_epoch`) still cancels; the epoch after it does not.
    let (mut edge, _k, c_edge, _h) = staged_award(TOTAL, &THIRDS);
    let last = edge.staged(&c_edge).award.expiry_epoch;
    assert_eq!(edge.awards.cancel(&own_cancel(&c_edge), &edge.keys, &mut edge.cities, last).unwrap(), TOTAL);
    let late = last + 1;
    let e = fx.awards.cancel(&own_cancel(&c), &fx.keys, &mut fx.cities, late).unwrap_err();
    assert!(is_rule(&e, "expired"), "{e:?}");
    assert_eq!(fx.live(0), TOTAL, "nothing moved");
    let mut award = fx.staged(&c).award;
    fx.cities.open_epoch(0, late).unwrap(); // DW-142: an expiry names the open block's epoch
    fx.cities.expire(0, &mut award, late).unwrap();
    // The sweep settles the model's award; the stored row is settled by the same call in the engine that owns expiry.
    let mut stored = fx.staged(&c);
    stored.award = award;
    fx.awards.store.put(&award_key(0, &c), &stored.encode()).unwrap();
    let live = fx.live(0);
    assert_eq!(live, 0, "the sweep disencumbered the remainder");
    let e = fx.awards.cancel(&own_cancel(&c), &fx.keys, &mut fx.cities, late).unwrap_err();
    assert!(is_rule(&e, "expired"), "{e:?}");
    assert_eq!(fx.live(0), live, "expiry already disencumbered the remainder; a cancel adds nothing");
}

/// Row 8: a cancellation and a release in one block are decided by position; neither double-pays nor double-disencumbers.
#[test]
fn a_cancellation_racing_a_release_in_one_block_is_decided_by_position() {
    // Release first, then the cancellation: the release paid one tranche, the cancel disencumbers only the rest.
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    let r = fx.release(&c, &k[2], 3333, &mut h).unwrap();
    assert_eq!(fx.cancel(&own_cancel(&c)).unwrap(), TOTAL - r.due);
    assert_eq!((fx.counters(0).outflow, fx.counters(0).disencumbered_total), (r.due, TOTAL));
    assert_eq!(fx.live(0), 0);
    // Cancellation first, then the release: the release is refused and pays nothing.
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.cancel(&own_cancel(&c)).unwrap();
    let e = fx.release(&c, &k[2], 3333, &mut h).unwrap_err();
    assert!(is_rule(&e, "settled"), "{e:?}");
    assert_eq!((fx.counters(0).outflow, fx.counters(0).disencumbered_total), (0, TOTAL));
}

/// A cancellation is journalled: a reorg removes it byte for byte.
#[test]
fn rolling_back_a_block_undoes_its_cancellation() {
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    let registered = fx.awards.store.get(&award_key(0, &c)).unwrap();
    let counters = fx.counters(0);
    fx.awards.begin_block(2).unwrap();
    fx.cities.begin_block(2).unwrap();
    fx.cancel(&own_cancel(&c)).unwrap();
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    assert_ne!(fx.awards.store.get(&award_key(0, &c)).unwrap(), registered);
    fx.awards.rollback_to(1).unwrap();
    fx.cities.rollback_to(1).unwrap();
    assert_eq!(fx.awards.store.get(&award_key(0, &c)).unwrap(), registered);
    assert_eq!(fx.counters(0), counters);
}

/// A release and a cancellation of the same award in one block: the journal holds two before-images for one `C`, and a
/// rollback restores the oldest, so the row and the counters return to the block before.
#[test]
fn rolling_back_a_block_with_a_release_and_a_cancellation_of_one_award_restores_it() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    let synced = fx.awards.store.get(&award_key(0, &c)).unwrap();
    let counters = fx.counters(0);
    fx.awards.begin_block(2).unwrap();
    fx.cities.begin_block(2).unwrap();
    let r = fx.release(&c, &k[2], 3333, &mut h).unwrap();
    assert_eq!(fx.cancel(&own_cancel(&c)).unwrap(), TOTAL - r.due);
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    fx.awards.rollback_to(1).unwrap();
    fx.cities.rollback_to(1).unwrap();
    assert_eq!(fx.awards.store.get(&award_key(0, &c)).unwrap(), synced);
    assert_eq!(fx.counters(0), counters);
    assert!(!fx.staged(&c).award.settled);
}

/// No open block: refused.
#[test]
fn a_cancellation_with_no_open_block_is_refused() {
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    fx.awards.commit_block().unwrap();
    assert!(matches!(fx.cancel(&own_cancel(&c)), Err(AwardError::NoOpenBlock)));
}

/// Cross-check against `phase1_math::AwardRegistry::cancel` on the same script: verdicts, refusal reasons, remainders,
/// counters and the award's state agree on every step.
#[test]
fn the_node_agrees_with_the_model_on_every_cancellation_step() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let mut mh = hasher();
    let rate = CityCounters::in_memory_rate_of_city0();
    let mut treasury = Treasury::new(rate, 0);
    treasury.open_epoch(EPOCH).unwrap();
    let mut model = AwardRegistry::new();
    model.register(&mut treasury, &chain_terms(TOTAL, CODE, c, &THIRDS), true, EPOCH).unwrap();
    model
        .sync::<Poseidon2Error, Ed25519Strict>(
            |x| mh.sponge(x),
            0,
            &c,
            &ed25519_public_of(&k[1]),
            PAYEE,
            &ed25519_sign(&k[1], &phase1_math::sync_message(&G, &c, &PAYEE)),
            EPOCH,
            1,
            &G,
        )
        .unwrap();
    fx.sync(&c, &k[1], &mut h).unwrap();
    model.release(|x| mh.sponge(x), ed25519_public_of, &mut treasury, 0, &c, &k[2], 3333, EPOCH, 1, 0, &G).unwrap();
    fx.release(&c, &k[2], 3333, &mut h).unwrap();

    let good = own_cancel(&c);
    let steps: Vec<(SignedCancel, bool, u32)> = vec![
        (sign_cancel(own_key(1), &cancel_terms(0, &c)), false, EPOCH),
        (sign_cancel(own_key(0), &cancel_terms(0, &[0x55; 32])), true, EPOCH),
        (sign_cancel(own_key(0), &CancelTerms { code: [0x66; 32], city: 0, commitment: c }), true, EPOCH),
        // Epochs only move forward, as on the chain: the last live epoch cancels, a second cancellation is refused as
        // settled, and past expiry the expiry check answers first.
        (good.clone(), true, EPOCH + 6),
        (good.clone(), true, EPOCH + 6),
        (good.clone(), true, EPOCH + 7),
    ];
    for (i, (s, sig_ok, epoch)) in steps.iter().enumerate() {
        let m = model.cancel(&mut treasury, &s.terms, *sig_ok, *epoch);
        let n = fx.awards.cancel(s, &fx.keys, &mut fx.cities, *epoch);
        assert_eq!(m.is_ok(), n.is_ok(), "step {i}: model {m:?}, node {n:?}");
        match (&m, &n) {
            (Err(a), Err(AwardError::Rule(b))) | (Err(a), Err(AwardError::Cities(CityError::Rule(b)))) => {
                assert_eq!(a, b, "step {i}: refused for different reasons")
            },
            (Err(_), Err(other)) => panic!("step {i}: the node refused with a non-rule error {other:?}"),
            _ => {},
        }
        if let (Ok(a), Ok(b)) = (&m, &n) {
            assert_eq!(a, b, "step {i}");
        }
        assert_eq!(treasury.outflow, fx.counters(0).outflow, "step {i}");
        assert_eq!(treasury.disencumbered_total, fx.counters(0).disencumbered_total, "step {i}");
        assert_eq!(treasury.encumbered_total, fx.counters(0).encumbered_total, "step {i}");
        assert_eq!(model.get(0, &c).unwrap().settled, fx.staged(&c).award.settled, "step {i}");
        assert_eq!(model.get(0, &c).unwrap().progress_bps, fx.staged(&c).award.progress_bps, "step {i}");
    }
    // After the cancellation the model refuses a release for the same reason as the node, at the last epoch reached.
    fx.epoch = EPOCH + 7;
    let m = model.release(|x| mh.sponge(x), ed25519_public_of, &mut treasury, 0, &c, &k[3], 6666, fx.epoch, 1, 0, &G).unwrap_err();
    let n = fx.release(&c, &k[3], 6666, &mut h).unwrap_err();
    assert!(matches!(&n, AwardError::Rule(b) if *b == m), "{m} vs {n:?}");
}

/// Story 5.7 owes a fault-injection test: the cancellation lands in the block's ONE atomic batch. For every write index a
/// fault leaves the committed rows untouched, and with no fault the batch lands and the award is settled.
#[test]
fn a_fault_at_every_write_of_a_cancellation_batch_leaves_the_committed_rows_untouched() {
    use crate::chain_storage::{
        atomic::{MemAtomicStore, StagedChain},
        kv::AgcTable,
    };
    type Engines = (AwardStore, CityCounters);
    let open = |sc: &StagedChain| -> Engines {
        (
            AwardStore::from_store(sc.table(AgcTable::Awards)).unwrap(),
            CityCounters::from_stores(
                sc.table(AgcTable::CityRoster),
                sc.table(AgcTable::CityCounters),
                sc.table(AgcTable::CityJournal),
            )
            .unwrap(),
        )
    };
    let mut h = hasher();
    let (_k, c) = chain(&mut h, CODE, THIRDS.len(), 7);
    let sc = StagedChain::new(Box::new(MemAtomicStore::new()));
    let (mut awards, mut cities) = open(&sc);
    cities.write_genesis_roster().unwrap();
    let keyset = CityKeys::with_set_for_test(keys().set.clone());
    for height in 0..=1u64 {
        cities.begin_block(height).unwrap();
        awards.begin_block(height).unwrap();
        if height == 1 {
            cities.open_epoch(0, EPOCH).unwrap();
            let t = chain_terms(TOTAL, CODE, c, &THIRDS);
            awards.register(&sign(own_key(0), &t), &keyset, &mut cities, EPOCH).unwrap();
        }
        cities.commit_block().unwrap();
        awards.commit_block().unwrap();
        sc.commit().unwrap();
    }
    let stage = |awards: &mut AwardStore, cities: &mut CityCounters| {
        cities.begin_block(2).unwrap();
        awards.begin_block(2).unwrap();
        assert_eq!(awards.cancel(&own_cancel(&c), &keyset, cities, EPOCH).unwrap(), TOTAL);
        cities.commit_block().unwrap();
        awards.commit_block().unwrap();
    };
    let pre = sc.snapshot().unwrap();
    let (mut awards, mut cities) = open(&sc);
    stage(&mut awards, &mut cities);
    let n = sc.staged_len();
    assert!(n >= 4, "the batch carries the award row, the counters, both journals and the tips: {n}");
    sc.discard();
    for i in 0..=n {
        let (mut awards, mut cities) = open(&sc);
        stage(&mut awards, &mut cities);
        sc.inject_fault_at(Some(i));
        assert!(sc.commit().is_err(), "a fault at write {i} must fail the commit");
        sc.discard();
        assert_eq!(sc.snapshot().unwrap(), pre, "a fault at write {i} left the rows between");
    }
    let (mut awards, mut cities) = open(&sc);
    stage(&mut awards, &mut cities);
    assert_eq!(sc.commit().unwrap(), n);
    let (awards, cities) = open(&sc);
    assert!(awards.get(&c).unwrap().unwrap().award.settled);
    let st = cities.state(0).unwrap();
    assert_eq!((st.encumbered_total, st.disencumbered_total, st.outflow), (TOTAL, TOTAL, 0));
}

/// The signed cancellation digest is a known answer, so an encoding change is a visible fork.
#[test]
fn the_cancel_digest_matches_a_known_answer_vector_and_covers_every_field() {
    let t = cancel_terms(7, &[0x11; 32]);
    let g = [0x11u8; 32];
    let b = t.canonical_bytes(&g);
    assert_eq!(b.len(), 64 + 32 + 4 + 32, "the chain prefix, then code, city, C");
    assert!(b.starts_with(b"AGC/v1/cancel"));
    // The exact layout, pinned as a literal: P(tag) || code || city (big-endian) || C.
    let mut literal = b"AGC/v1/cancel".to_vec();
    literal.extend_from_slice(&g);
    literal.resize(64, 0);
    literal.extend_from_slice(&CODE);
    literal.extend_from_slice(&[0, 0, 0, 7]);
    literal.extend_from_slice(&[0x11; 32]);
    assert_eq!(b, literal);
    assert_eq!(t.digest(&g), <[u8; 32]>::from(Sha256::digest(&literal)));
    for other in [
        CancelTerms { code: [0x08; 32], ..t.clone() },
        CancelTerms { city: 8, ..t.clone() },
        CancelTerms { commitment: [0x12; 32], ..t.clone() },
    ] {
        assert_ne!(other.digest(&G), t.digest(&G));
    }
    assert_ne!(t.digest(&[0x12; 32]), t.digest(&g), "another chain's genesis gives another digest (D-212)");
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 9.1 (D-129, D-130): lazy expiry and pruning, the journal's retention, DW-142 and the stage fee.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// Every row of an award store, in key order (the store is a map, so this is its whole state).
fn dump(store: &AwardStore) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut out = Vec::new();
    let mut from: Vec<u8> = Vec::new();
    while let Some((k, v)) = store.store.seek_prefix(&[], &from).unwrap() {
        from = k.clone();
        from.push(0);
        out.push((k, v));
    }
    out
}

/// Closes the open block and opens the next one at `epoch`, with city 0's epoch opened (the boundary's work).
fn next_block(fx: &mut Fx, height: u64, epoch: u32) {
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    fx.cities.begin_block(height).unwrap();
    fx.cities.open_epoch(0, epoch).unwrap();
    fx.awards.begin_block(height).unwrap();
    fx.epoch = epoch;
}

/// A distinct `C` per index.
fn c_of(i: u32) -> Field {
    let mut c = [0u8; 32];
    c[..4].copy_from_slice(&i.to_be_bytes());
    c[31] = 0xEE;
    c
}

/// City 0 registers `n` awards of 1 AGC, award `i` expiring at `expiry(i)`, all in the open block.
fn register_many(fx: &mut Fx, n: u32, expiry: impl Fn(u32) -> u32) {
    for i in 0..n {
        let t = AwardTerms { expiry_epoch: expiry(i), ..chain_terms(COIN, CODE, c_of(i), &[10_000]) };
        fx.register(&sign(own_key(0), &t)).unwrap();
    }
}

fn pruned_count(fx: &Fx, n: u32) -> usize {
    (0..n).filter(|i| fx.awards.is_pruned(&c_of(*i)).unwrap()).count()
}

fn noop(_: &mut CityCounters, _: u32) -> Result<(), CityError> {
    Ok(())
}

/// ⭐ D-130 gap 3, `MAX_PRUNE_PER_BLOCK`: a city with more expired rows than the bound takes SEVERAL blocks, the OLDEST expiry goes
/// first, the freed encumbrance is exactly the pruned rows', and two independent stores doing the same thing hold identical bytes.
#[test]
fn a_touch_prunes_at_most_max_prune_per_block_rows_oldest_expiry_first_and_every_node_agrees() {
    let scenario = || {
        let mut fx = fixture();
        // 100 awards at each of expiry 12, 13, 14, registered at epoch 12 (the window allows up to 18).
        register_many(&mut fx, 300, |i| EPOCH + i / 100);
        let live0 = fx.live(0);
        assert_eq!(live0, 300 * COIN);
        // Epoch 15: all 300 have expired. Block 2 touches city 0.
        next_block(&mut fx, 2, EPOCH + 3);
        let n1 = fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH + 3, noop).unwrap();
        assert_eq!(n1, phase1_math::MAX_PRUNE_PER_BLOCK, "the bound, not the 300 that are waiting");
        assert_eq!(pruned_count(&fx, 300), 256);
        // Oldest first: all of expiry 12 and 13 (200 rows), then the first 56 (by C) of expiry 14.
        for i in 0..256 {
            assert!(fx.awards.is_pruned(&c_of(i)).unwrap(), "award {i} (expiry {}) is among the 256 oldest", EPOCH + i / 100);
        }
        assert!(!fx.awards.is_pruned(&c_of(256)).unwrap());
        assert_eq!(fx.live(0), live0 - 256 * COIN, "exactly the pruned rows' remainders are free again");
        // The next touch takes the 44 that are left; a third finds nothing.
        next_block(&mut fx, 3, EPOCH + 4);
        assert_eq!(fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH + 4, noop).unwrap(), 44, "a second block for the rest");
        next_block(&mut fx, 4, EPOCH + 5);
        assert_eq!(fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH + 5, noop).unwrap(), 0);
        assert_eq!(pruned_count(&fx, 300), 300);
        assert_eq!(fx.live(0), 0);
        fx
    };
    let (a, b) = (scenario(), scenario());
    assert_eq!(dump(&a.awards), dump(&b.awards), "two nodes that did the same things hold the same bytes");
}

/// An untouched city is never pruned (there is no sweep), a settled award is pruned at once on a touch whatever its expiry, an
/// unexpired unsettled one never is, and a pruned `C` is spent forever: registering, syncing, releasing and cancelling it all fail.
#[test]
fn pruning_is_by_touch_only_settled_rows_go_at_once_unexpired_live_rows_never_and_a_pruned_c_stays_spent() {
    let mut h = hasher();
    let mut fx = fixture();
    let (_, c) = chain(&mut h, CODE, 1, 5);
    let live = AwardTerms { expiry_epoch: EPOCH + 6, ..chain_terms(10 * COIN, CODE, c, &[10_000]) };
    fx.register(&sign(own_key(0), &live)).unwrap();
    register_many(&mut fx, 2, |_| EPOCH); // expires at 13
    // A settled award: sync and release it fully.
    let (k2, c2) = chain(&mut h, CODE, 1, 6);
    let settled = AwardTerms { expiry_epoch: EPOCH + 6, ..chain_terms(2 * COIN, CODE, c2, &[10_000]) };
    fx.register(&sign(own_key(0), &settled)).unwrap();
    fx.sync(&c2, &k2[1], &mut h).unwrap();
    fx.release(&c2, &k2[2], 10_000, &mut h).unwrap();
    assert!(fx.staged(&c2).award.settled);

    // Epoch 13, but city 0 is NOT touched: nothing is pruned, expired rows included (no sweep).
    next_block(&mut fx, 2, EPOCH + 1);
    let before_block_2 = dump(&fx.awards); // block 1 is committed, block 2 is open and has written nothing
    assert_eq!(fx.awards.prune_touched(&mut fx.cities, &[], EPOCH + 1, noop).unwrap(), 0);
    assert_eq!(pruned_count(&fx, 2), 0);
    // A touch: the settled row (expiry 18, far ahead) and the two expired rows (expiry 12) go; the live unexpired one stays.
    let before = fx.live(0);
    assert_eq!(fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH + 1, noop).unwrap(), 3);
    assert!(fx.awards.is_pruned(&c2).unwrap(), "a settled award is pruned though its expiry is 5 epochs away");
    assert_eq!(pruned_count(&fx, 2), 2);
    assert!(!fx.awards.is_pruned(&c).unwrap(), "an unexpired live award is never pruned");
    assert_eq!(fx.live(0), before - 2 * COIN, "only the expired remainders came back; the settled row freed nothing");
    // The tombstone is exactly the 32 bytes of C, and the row's get() is None.
    assert_eq!(fx.awards.store.get(&award_key(0, &c2)).unwrap().unwrap(), c2.to_vec());
    assert!(fx.awards.get(&c2).unwrap().is_none());
    // A pruned C is spent: a replay is a duplicate, and nothing else can reach it.
    let again = AwardTerms { expiry_epoch: EPOCH + 3, ..chain_terms(COIN, CODE, c2, &[10_000]) };
    assert!(is_rule(&fx.register(&sign(own_key(0), &again)).unwrap_err(), "duplicate C"));
    // Story 17.12: a tombstone has no `C` index entry, so a stage item for a pruned `C` finds no row ("no award is registered"); a cancel names its city and still reads the tombstone ("pruned").
    assert!(is_rule(&fx.sync(&c2, &k2[1], &mut h).unwrap_err(), "no award is registered"));
    assert!(is_rule(&fx.release(&c2, &k2[2], 10_000, &mut h).unwrap_err(), "no award is registered"));
    assert!(is_rule(&fx.awards.cancel(&own_cancel(&c2), &fx.keys, &mut fx.cities, fx.epoch).unwrap_err(), "pruned"));
    // Pruning a block's rows and rolling the block back restores every row and index entry.
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    fx.awards.rollback_to(1).unwrap();
    assert!(!fx.awards.is_pruned(&c2).unwrap(), "the rollback un-prunes");
    assert!(fx.awards.get(&c2).unwrap().unwrap().award.settled);
    assert_eq!(pruned_count(&fx, 2), 0);
    assert_eq!(dump(&fx.awards), before_block_2, "every row, index entry and journal record is exactly as before the block");
}

/// D-130 §3 gap 1: with retention the undo journal is evicted behind the tip (an item leaves no permanent journal bytes), a
/// rollback inside the window still restores rows AND index entries exactly, and one below it is refused by name.
#[test]
fn the_award_journal_is_evicted_past_the_retention_and_a_rollback_inside_it_restores_every_key() {
    let journal_keys = |s: &AwardStore| dump(s).iter().filter(|(k, _)| k.len() == 9 && k[0] == JOURNAL_PREFIX).count();
    let mut s = AwardStore::from_store_retaining(Box::new(MemKvStore::new()), 3).unwrap();
    for h in 0..10u64 {
        s.begin_block(h).unwrap();
        s.commit_block().unwrap();
    }
    assert_eq!(journal_keys(&s), 3, "only the retained heights keep a record: 7, 8, 9");
    // A rollback of two blocks (inside the window) works; a rollback of four is below what is kept.
    let e = s.rollback_to(5).unwrap_err();
    assert!(matches!(e, AwardError::MissingJournalRecord(_)), "{e:?}");
    s.rollback_to(7).unwrap();
    assert_eq!(s.tip_height(), Some(7));

    // With an award registered at the tip, the rollback removes the row AND its index entry.
    let mut fx = fixture();
    fx.awards = AwardStore::from_store_retaining(Box::new(MemKvStore::new()), 50).unwrap();
    fx.awards.begin_block(0).unwrap();
    fx.awards.commit_block().unwrap();
    fx.awards.begin_block(1).unwrap();
    let empty = dump(&fx.awards);
    register_many(&mut fx, 1, |_| EPOCH + 2);
    assert!(dump(&fx.awards).iter().any(|(k, _)| k[0] == LIVE_INDEX_PREFIX), "the live index entry is written");
    fx.awards.commit_block().unwrap();
    fx.awards.rollback_to(0).unwrap();
    let after: Vec<_> = dump(&fx.awards).into_iter().filter(|(k, _)| k[0] != JOURNAL_PREFIX && k[0] != 0xFF).collect();
    let before: Vec<_> = empty.into_iter().filter(|(k, _)| k[0] != JOURNAL_PREFIX && k[0] != 0xFF).collect();
    assert_eq!(after, before, "no row and no index entry survives the rollback");
}

/// DW-142 at the store: a release is bound to the open block's epoch. The award is live at the future epoch, so only the
/// counters' guard can refuse it, and nothing is staged.
#[test]
fn a_release_at_a_future_epoch_is_refused_and_stages_nothing() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    let rows = dump(&fx.awards);
    let city = fx.counters(0);
    let e = fx.awards.release(&c, &k[2], 3333, &mut fx.cities, EPOCH + 1, &mut h).unwrap_err();
    assert!(matches!(&e, AwardError::Cities(CityError::Rule(m)) if m.contains("not the open block's")), "{e:?}");
    assert_eq!(dump(&fx.awards), rows);
    assert_eq!(fx.counters(0), city);
    fx.release(&c, &k[2], 3333, &mut h).expect("the open block's own epoch");
}

/// D-128 on the stage actions: a sync and a release each pay their fee out of the city's treasury, outside the monthly cap (D-205, R-14 only), and a
/// city that cannot pay is refused with nothing staged.
#[test]
fn stage_actions_pay_their_fee_from_the_treasury_under_r14_and_outside_the_cap() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let (claimed0, outflow0) = (fx.counters(0).claimed_in_epoch, fx.counters(0).outflow);
    let (fee_sync, fee_release) = (7_000u128, 9_000u128);
    fx.awards
        .sync_paying(&c, &ed25519_public_of(&k[1]), PAYEE, &ed25519_sign(&k[1], &phase1_math::sync_message(&G, &c, &PAYEE)), EPOCH, &mut h, &mut fx.cities, fee_sync)
        .unwrap();
    assert_eq!(fx.counters(0).outflow, outflow0 + fee_sync);
    assert_eq!(fx.counters(0).claimed_in_epoch, claimed0, "a sync's fee does NOT count against the monthly cap (D-205)");
    let (rel, _) = fx.awards.release_paying(&c, &k[2], 3333, &mut fx.cities, EPOCH, &mut h, fee_release).unwrap();
    assert_eq!(fx.counters(0).outflow, outflow0 + fee_sync + rel.due + fee_release, "the tranche and the fee both leave the treasury");
    assert_eq!(fx.counters(0).claimed_in_epoch, claimed0, "nor does a release's, and the tranche itself is uncapped (D-45 item 6)");
    // A fee R-14 cannot cover (more than is available) refuses the release whole: neither the tranche nor the link moves.
    let rows = dump(&fx.awards);
    let city = fx.counters(0);
    let huge = fx.cities.available(0, EPOCH).unwrap() + 1;
    let e = fx.awards.release_paying(&c, &k[3], 6666, &mut fx.cities, EPOCH, &mut h, huge).unwrap_err();
    assert!(matches!(&e, AwardError::Cities(CityError::Rule(m)) if m.contains("fee")), "{e:?}");
    assert_eq!(dump(&fx.awards), rows);
    assert_eq!(fx.counters(0), city, "the tranche is not paid when its fee is refused");
}

/// ⭐ Prune ORDER across cities: cities 0 and 1 are both touched, 400 awards (200 each) with interleaved expiries and deliberate ties
/// on expiry across the two cities. The 256 pruned are exactly the first 256 of an independently sorted `(expiry, city, C)` list, and
/// two stores given the same inputs hold the same bytes.
#[test]
fn a_touch_of_two_cities_prunes_the_first_256_of_expiry_city_c_order_and_every_node_agrees() {
    let scenario = || {
        let mut fx = fixture();
        let mut all: Vec<(u32, u32, Field)> = Vec::new();
        for city in 0..2u32 {
            for i in 0..200u32 {
                // Expiries 12..=14, spread so that both cities have rows at every expiry (ties across cities), with C values that
                // interleave between the cities.
                let expiry = EPOCH + (i * 7 + city) % 3;
                let mut c = [0u8; 32];
                c[0] = ((i * 37 + city * 11) % 48) as u8; // below the modulus's top byte 0x30: a canonical C (D-135)
                c[1] = i as u8;
                c[2] = city as u8;
                c[31] = 0xAB;
                let t = AwardTerms { code: CODE, city, total: COIN, schedule: vec![10_000], commitment: c, expiry_epoch: expiry };
                fx.register(&sign(own_key(city), &t)).unwrap();
                all.push((expiry, city, c));
            }
        }
        next_block(&mut fx, 2, EPOCH + 3);
        fx.cities.open_epoch(1, EPOCH + 3).unwrap();
        let n = fx.awards.prune_touched(&mut fx.cities, &[0, 1], EPOCH + 3, noop).unwrap();
        assert_eq!(n, phase1_math::MAX_PRUNE_PER_BLOCK);
        let mut sorted = all.clone();
        sorted.sort();
        let expected: std::collections::BTreeSet<Field> = sorted.iter().take(256).map(|(_, _, c)| *c).collect();
        let pruned: std::collections::BTreeSet<Field> =
            all.iter().filter(|(_, _, c)| fx.awards.is_pruned(c).unwrap()).map(|(_, _, c)| *c).collect();
        assert_eq!(pruned, expected, "the pruned set is the first 256 of (expiry, city, C)");
        // The boundary falls inside a tie: some rows of the last pruned expiry were pruned and some were not.
        let last = sorted[255].0;
        assert!(sorted.iter().filter(|r| r.0 == last).count() > sorted.iter().take(256).filter(|r| r.0 == last).count());
        fx
    };
    let (a, b) = (scenario(), scenario());
    assert_eq!(dump(&a.awards), dump(&b.awards));
}

/// An award that has EXPIRED but not been pruned (no touch) cannot be synced or released, and the refusal charges no fee and stages
/// nothing: the model's expiry rule stands on its own, without the prune.
#[test]
fn a_stage_action_on_an_expired_but_unpruned_award_is_refused_and_charges_no_fee() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    let late = EPOCH + 7; // the award expires at EPOCH + 6
    next_block(&mut fx, 2, late);
    let (rows, city) = (dump(&fx.awards), fx.counters(0));
    let e = fx.awards.release_paying(&c, &k[2], 3333, &mut fx.cities, late, &mut h, 5_000).unwrap_err();
    assert!(is_rule(&e, "expired"), "{e:?}");
    assert_eq!(dump(&fx.awards), rows);
    assert_eq!(fx.counters(0), city, "no fee was charged");
}

/// One figure for a live row, computed from the constants: key 37 + record `MAX_RECORD_BYTES` + index key 41 + index value 1 + the `C` index entry 37 + 1
/// (350 since Story 17.12 keyed the row by `(city, C)`; 308 since Story 16.24's 4-byte key revision, 304 before).
#[test]
fn a_live_award_row_is_350_bytes_at_most_from_the_constants() {
    let index = index_key(LIVE_INDEX_PREFIX, 0, 0, &[0; 32]);
    assert_eq!(award_key(0, &[0; 32]).len() + MAX_RECORD_BYTES + index.len() + 1 + c_index_key(&[0; 32], 0).len() + 1, 350);
    assert_eq!(award_key(0, &[0; 32]).len() + TOMBSTONE_BYTES, 69, "a tombstone: key 37 + the 32-byte C");
}

// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────
// Story 9.7 (D-132, D-134, D-135): the first sync is signed by k1; k2 links to K1; C carries K1 (two halves) and the expiry.
// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// ⛔ REVIEW LAW (Jean, D-132 §3.3), at the state: a relay that copies a waiting sync and swaps the payee is refused and binds
/// nothing; the honest sync still binds the payee `k1` signed. And `K1` here is a key whose first byte is >= 0x30 (not a field
/// element as one value): it hashes as two halves (D-135).
#[test]
fn a_relay_that_copies_a_waiting_sync_and_swaps_the_payee_is_refused_and_binds_nothing() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    let k1_public = ed25519_public_of(&k[1]);
    assert!(
        k1_public >= crate::validation::payment::BN254_FR_MODULUS_BE,
        "the fixture's K1 must be at or above the modulus, or this test does not show the two-halves hashing"
    );
    let honest = ed25519_sign(&k[1], &phase1_math::sync_message(&G, &c, &PAYEE));
    let thief = [0x0B; 32];
    let before = fx.staged(&c).chain;
    let e = fx.awards.sync(&c, &k1_public, thief, &honest, fx.epoch, &mut h).unwrap_err();
    assert!(is_rule(&e, "signature by k1"), "{e:?}");
    // A relay signing with its OWN key: K1 is not the committed one.
    let own = [0x5A; 32];
    let e = fx.sync_for(&c, &own, thief, &mut h).unwrap_err();
    assert!(is_rule(&e, "does not equal C"), "{e:?}");
    assert_eq!(fx.staged(&c).chain, before, "nothing was bound");
    fx.awards.sync(&c, &k1_public, PAYEE, &honest, fx.epoch, &mut h).unwrap();
    assert_eq!(fx.staged(&c).chain.payee, Some(PAYEE));
}

/// D-135: a `K1` that is not a field element as one 256-bit value still syncs and releases, end to end.
#[test]
fn a_k1_that_is_not_a_field_element_as_one_value_syncs_and_releases() {
    let mut h = hasher();
    let mut found = 0;
    for seed in 1..200u64 {
        let (k, c) = chain(&mut h, CODE, THIRDS.len(), seed);
        let k1_public = ed25519_public_of(&k[1]);
        if k1_public < crate::validation::payment::BN254_FR_MODULUS_BE {
            continue;
        }
        found += 1;
        let mut fx = fixture();
        fx.register(&sign(own_key(0), &chain_terms(TOTAL, CODE, c, &THIRDS))).unwrap();
        fx.sync(&c, &k[1], &mut h).unwrap();
        assert_eq!(fx.release(&c, &k[2], 3333, &mut h).unwrap().due, 99_990_000_000);
        if found == 3 {
            return;
        }
    }
    assert!(found > 0, "no seed in 1..200 gave a K1 at or above the modulus: the test would prove nothing");
}

/// D-134: `C` carries the expiry. An award registered with an expiry other than the one `C` was built with can never sync.
#[test]
fn a_sync_against_an_award_registered_with_a_different_expiry_than_c_was_built_with_is_refused() {
    let mut h = hasher();
    let (k, c) = chain(&mut h, CODE, THIRDS.len(), 99); // C built with EPOCH + 6
    let mut fx = fixture();
    let mut t = chain_terms(TOTAL, CODE, c, &THIRDS);
    t.expiry_epoch = EPOCH + 5;
    fx.register(&sign(own_key(0), &t)).unwrap();
    let e = fx.sync(&c, &k[1], &mut h).unwrap_err();
    assert!(is_rule(&e, "does not equal C"), "{e:?}");
    assert_eq!(fx.staged(&c).chain, ChainState::default());
}

/// D-135 item 1b: registration refuses a `C` not below the modulus, before the duplicate-`C` check, and stages nothing.
#[test]
fn registration_refuses_a_non_canonical_c_before_the_duplicate_check() {
    use crate::validation::payment::BN254_FR_MODULUS_BE;
    let mut fx = fixture();
    let before = fx.counters(0);
    for bad in [BN254_FR_MODULUS_BE, [0x31; 32], [0xFF; 32]] {
        let e = fx.register(&sign(own_key(0), &AwardTerms { commitment: bad, ..terms(0, COIN, 0) })).unwrap_err();
        assert!(is_rule(&e, "not a canonical field element"), "{e:?}");
        assert!(fx.awards.get(&bad).unwrap().is_none());
    }
    assert_eq!(fx.counters(0), before, "nothing was encumbered");
    let mut largest = BN254_FR_MODULUS_BE;
    largest[31] -= 1;
    fx.register(&sign(own_key(0), &AwardTerms { commitment: largest, ..terms(0, COIN, 0) })).expect("r - 1 is canonical");
    // The model states the same bound.
    assert_eq!(BN254_FR_MODULUS_BE, phase1_math::HASH_FIELD_MODULUS_BE);
}

/// D-132: the first release links `k2` to `K1` (one scalar multiplication), and only then is `last_link` a hash-chain link. A `C`
/// that commits to a `K1` no chain element derives registers and syncs, and then can never release.
#[test]
fn the_first_release_links_k2_to_k1_and_a_stranger_k1_never_releases() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &THIRDS);
    fx.sync(&c, &k[1], &mut h).unwrap();
    assert!(!fx.staged(&c).chain.linked);
    fx.release(&c, &k[2], 3333, &mut h).unwrap();
    let s = fx.staged(&c);
    assert_eq!((s.chain.last_link, s.chain.linked), (k[2], true));
    assert_eq!(StoredAward::decode(&s.encode()).unwrap().chain, s.chain, "a linked record round-trips");
    fx.release(&c, &k[3], 6666, &mut h).unwrap();

    // A different award whose C commits to the PUBLIC key of a seed that is not progress_link(k2).
    let stranger = [0x77; 32];
    let c2 = h.award_commitment(&CODE, &ed25519_public_of(&stranger), EPOCH + 6, 0).unwrap();
    fx.register(&sign(own_key(0), &chain_terms(50 * COIN, CODE, c2, &THIRDS))).unwrap();
    fx.sync(&c2, &stranger, &mut h).unwrap();
    let e = fx.release(&c2, &k[2], 3333, &mut h).unwrap_err();
    assert!(is_rule(&e, "does not derive K1"), "{e:?}");
    assert_eq!(fx.staged(&c2).chain.payee, Some(PAYEE), "the sync stands; the release paid nothing");
    assert_eq!(fx.staged(&c2).award.released, 0);
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Story 9.6 (D-134 (b)): tombstones are dropped once their expiry has passed; a `C` pays at most once.
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// Bytes of the table that are award state: every row except the undo journal and the tip.
fn state_bytes(s: &AwardStore) -> usize {
    dump(s).iter().filter(|(k, _)| k[0] != JOURNAL_PREFIX && k[0] != META_TIP_HEIGHT[0]).map(|(k, v)| k.len() + v.len()).sum()
}

/// A tombstone is the row (37 + 32) and its index entry (41 + 1): 111 bytes (103 before Story 17.12's pair key), and exactly those two keys remain
/// (the live index entry and the `C` index entry go with the live row).
#[test]
fn a_tombstone_is_111_bytes_a_row_and_an_index_entry() {
    let mut fx = fixture();
    register_many(&mut fx, 1, |_| EPOCH);
    let before = state_bytes(&fx.awards);
    next_block(&mut fx, 2, EPOCH + 1);
    assert_eq!(fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH + 1, noop).unwrap(), 1);
    let rows: Vec<_> = dump(&fx.awards).into_iter().filter(|(k, _)| k[0] == AWARD_PREFIX || k[0] == TOMBSTONE_INDEX_PREFIX).collect();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>(), AWARD_KEY_BYTES + 32 + TOMBSTONE_INDEX_KEY_BYTES + 1);
    assert!(state_bytes(&fx.awards) < before, "the live row and its index entries are gone; 111 bytes remain");
    assert_eq!(fx.awards.tombstone_count().unwrap(), 1);
}

/// ⭐ Dropping is GLOBAL (nothing touches the city), oldest expiry first (ties by C), inside the budget; `epoch == expiry` keeps it.
#[test]
fn tombstones_drop_globally_oldest_expiry_first_inside_the_budget_and_never_at_the_expiry_epoch() {
    let mut fx = fixture();
    register_many(&mut fx, 300, |i| EPOCH + i / 100); // expiries 12, 13, 14
    next_block(&mut fx, 2, EPOCH + 3);
    assert_eq!(fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH + 3, noop).unwrap(), 256);
    assert_eq!(fx.awards.tombstone_count().unwrap(), 256);
    // The block's budget is shared: a block that pruned 256 rows drops nothing.
    assert_eq!(fx.awards.drop_tombstones(EPOCH + 3, 0).unwrap(), 0);
    // Block 3 touches no city. Budget 10: the 10 oldest (expiry 12, smallest C) go.
    next_block(&mut fx, 3, EPOCH + 4);
    assert_eq!(fx.awards.drop_tombstones(EPOCH + 4, 10).unwrap(), 10);
    for i in 0..10 {
        assert!(!fx.awards.is_pruned(&c_of(i)).unwrap() && fx.awards.store.get(&award_key(0, &c_of(i))).unwrap().is_none(), "{i}");
    }
    assert!(fx.awards.is_pruned(&c_of(10)).unwrap());
    // At epoch 14 nothing of expiry 14 is due (epoch == expiry): only the other 90 of expiry 12 and the 100 of 13.
    assert_eq!(fx.awards.drop_tombstones(EPOCH + 2, 1000).unwrap(), 90 + 100);
    assert!(fx.awards.is_pruned(&c_of(200)).unwrap(), "expiry 14 stays while epoch == 14");
    assert_eq!(fx.awards.tombstone_count().unwrap(), 56);
    assert_eq!(fx.awards.drop_tombstones(EPOCH + 2, 1000).unwrap(), 0, "one seek, nothing due");
    assert_eq!(fx.awards.drop_tombstones(EPOCH + 4, 1000).unwrap(), 56);
    assert_eq!(fx.awards.tombstone_count().unwrap(), 0);
    assert!(dump(&fx.awards).iter().all(|(k, _)| k[0] != TOMBSTONE_INDEX_PREFIX), "no tombstone index entry");
    assert_eq!(dump(&fx.awards).iter().filter(|(k, v)| k[0] == AWARD_PREFIX && v.len() == TOMBSTONE_BYTES).count(), 0, "no tombstone row");
}

/// A rewind restores the dropped tombstones byte for byte, and two nodes doing the same hold the same bytes.
#[test]
fn a_rewind_restores_dropped_tombstones_and_every_node_agrees() {
    let scenario = || {
        let mut fx = fixture();
        register_many(&mut fx, 5, |_| EPOCH);
        next_block(&mut fx, 2, EPOCH + 1);
        fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH + 1, noop).unwrap();
        next_block(&mut fx, 3, EPOCH + 2);
        let before = dump(&fx.awards);
        assert_eq!(fx.awards.drop_tombstones(EPOCH + 2, 3).unwrap(), 3);
        fx.awards.commit_block().unwrap();
        fx.cities.commit_block().unwrap();
        (fx, before)
    };
    let (mut a, before) = scenario();
    let (b, _) = scenario();
    assert_eq!(dump(&a.awards), dump(&b.awards));
    assert_eq!(a.awards.tombstone_count().unwrap(), 2);
    a.awards.rollback_to(2).unwrap();
    assert_eq!(a.awards.tombstone_count().unwrap(), 5);
    let strip = |d: Vec<(Vec<u8>, Vec<u8>)>| d.into_iter().filter(|(k, _)| k[0] != META_TIP_HEIGHT[0] && k[0] != JOURNAL_PREFIX).collect::<Vec<_>>();
    assert_eq!(strip(dump(&a.awards)), strip(before));
}

/// ⭐ A dropped `C` can never pay twice. While its tombstone lives it is a duplicate. After the drop the old expiry is refused by the window;
/// the city's own key registering the SAME `C` under another expiry gets a row whose first sync fails, because `C` binds the expiry (Story 9.7).
#[test]
fn a_dropped_c_registered_again_under_another_expiry_can_never_sync_or_pay() {
    let mut h = hasher();
    let mut fx = fixture();
    let (k, c) = chain(&mut h, CODE, 1, 5); // C commits to the expiry `chain` uses, EPOCH + 6 (`orig.expiry_epoch`)
    let orig = chain_terms(2 * COIN, CODE, c, &[10_000]);
    let expiry = orig.expiry_epoch;
    fx.register(&sign(own_key(0), &orig)).unwrap();
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.release(&c, &k[2], 10_000, &mut h).unwrap();
    next_block(&mut fx, 2, EPOCH + 1);
    assert_eq!(fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH + 1, noop).unwrap(), 1, "settled: pruned at once");
    assert_eq!(fx.awards.drop_tombstones(expiry, 256).unwrap(), 0, "epoch == expiry: the tombstone still guards");
    let other = AwardTerms { expiry_epoch: expiry + 3, ..orig.clone() };
    assert!(is_rule(&fx.register(&sign(own_key(0), &other)).unwrap_err(), "duplicate C"), "while the tombstone lives");
    next_block(&mut fx, 3, expiry + 1);
    assert_eq!(fx.awards.drop_tombstones(expiry + 1, 256).unwrap(), 1);
    assert!(is_rule(&fx.register(&sign(own_key(0), &orig)).unwrap_err(), "already past"), "the old expiry is refused by the window");
    fx.register(&sign(own_key(0), &other)).expect("the city's own key may register the C again");
    assert!(is_rule(&fx.sync(&c, &k[1], &mut h).unwrap_err(), "does not equal C"), "the first sync recomputes C with the registered expiry: it fails");
    assert!(fx.staged(&c).chain.payee.is_none());
    assert!(fx.release(&c, &k[2], 10_000, &mut h).is_err(), "nothing can be released");
}

/// The worst-case state size: awards expiring at once are pruned and dropped within a block, so the award state is flat however many
/// epochs pass; and a tombstone costs 111 B (Story 17.12: the pair key, +8 B), so the D-134 worst case (7 epochs x 64 x 21,600 rows) is 9,676,800 x 111 B ~ 1.07 GB, flat.
#[test]
fn the_award_state_is_flat_whatever_the_chains_age() {
    let mut fx = fixture();
    let mut sizes = Vec::new();
    for h in 1..=40u64 {
        let epoch = EPOCH + h as u32;
        if h > 1 {
            next_block(&mut fx, h, epoch);
        }
        // Rows registered the block before expire now; the prune turns them into tombstones and the drop removes them in the same block.
        let pruned = fx.awards.prune_touched(&mut fx.cities, &[0], epoch, noop).unwrap();
        fx.awards.drop_tombstones(epoch, phase1_math::MAX_PRUNE_PER_BLOCK - pruned).unwrap();
        for j in 0..8u32 {
            let t = AwardTerms { expiry_epoch: epoch, ..chain_terms(COIN, CODE, c_of(h as u32 * 8 + j), &[10_000]) };
            fx.register(&sign(own_key(0), &t)).unwrap();
        }
        sizes.push(state_bytes(&fx.awards));
    }
    assert!(sizes[5..].windows(2).all(|w| w[0] == w[1]), "flat after the first epochs: {sizes:?}");
    assert_eq!(fx.awards.tombstone_count().unwrap(), 0);
    let per_tombstone = (AWARD_KEY_BYTES + 32 + TOMBSTONE_INDEX_KEY_BYTES + 1) as u128;
    let rows = (phase1_math::MAX_AWARD_EXPIRY_EPOCHS as u128 + 1) * phase1_math::MAX_AWARDS_PER_BLOCK as u128 * u128::from(phase1_math::BLOCKS_PER_EPOCH);
    assert_eq!(rows, 9_676_800);
    assert_eq!(per_tombstone, 111);
    assert!(rows * per_tombstone < 1_100_000_000, "~1.07 GB (was ~997 MB before Story 17.12 widened the two keys by a city)");
}

/// The journal admits a tombstone index key (41 bytes: expiry, city, C).
#[test]
fn the_journal_admits_a_tombstone_index_key() {
    let ok: BeforeImage = vec![(tombstone_index_key(7, 3, &[9u8; 32]), None)];
    assert_eq!(de_journal(&ser_journal(&ok)).unwrap(), ok);
}

/// ⭐ The block's prune step shares ONE `MAX_PRUNE_PER_BLOCK` between row prunes and tombstone drops, prunes first: the call the judge
/// and the apply both make (`agc_state/mod.rs`). A block that prunes 256 rows drops nothing; the next one prunes the 44 left and drops
/// 212 of the due tombstones, the oldest expiry first; a block that touches no city drops the rest.
#[test]
fn prune_and_drop_shares_one_budget_row_prunes_first() {
    let mut fx = fixture();
    register_many(&mut fx, 300, |_| EPOCH); // all expire at EPOCH
    next_block(&mut fx, 2, EPOCH + 1);
    assert_eq!(fx.awards.prune_and_drop(&mut fx.cities, &[0], EPOCH + 1, noop).unwrap(), (256, 0), "the prunes take the whole budget");
    assert_eq!(fx.awards.tombstone_count().unwrap(), 256);
    next_block(&mut fx, 3, EPOCH + 2);
    assert_eq!(
        fx.awards.prune_and_drop(&mut fx.cities, &[0], EPOCH + 2, noop).unwrap(),
        (44, phase1_math::MAX_PRUNE_PER_BLOCK - 44),
        "the drops get what the prunes left"
    );
    assert_eq!(fx.awards.tombstone_count().unwrap(), 300 - (phase1_math::MAX_PRUNE_PER_BLOCK - 44));
    next_block(&mut fx, 4, EPOCH + 3);
    assert_eq!(fx.awards.prune_and_drop(&mut fx.cities, &[], EPOCH + 3, noop).unwrap(), (0, 300 - 212), "untouched: drops only");
    assert_eq!(fx.awards.tombstone_count().unwrap(), 0);
}

// ============================================================================================================================
// Story 9.3: the award-table digest (a read for the ten-node agreement check)

/// The digest moves with every public field of every award, and ⛔ NOT with the bound payee or the last link: a digest that carried the
/// payee would tie a release to the output it paid (I-7 as amended).
#[test]
fn the_award_table_digest_covers_the_public_rows_and_never_the_payee() {
    let empty = fixture().awards.public_table().unwrap();
    assert_eq!((empty.live, empty.settled, empty.tombstones, empty.releases_made), (0, 0, 0, 0));

    let mut fx = fixture();
    fx.register(&sign(own_key(0), &terms(0, COIN, 1))).unwrap();
    let one = fx.awards.public_table().unwrap();
    assert_eq!((one.live, one.settled, one.tombstones), (1, 0, 0));
    assert_ne!(one.digest, empty.digest);
    assert_eq!(fx.awards.public_table().unwrap(), one, "a read is deterministic");
    fx.register(&sign(own_key(1), &terms(1, COIN, 2))).unwrap();
    assert_ne!(fx.awards.public_table().unwrap().digest, one.digest, "a second award moves it");

    // Bind a payee by writing the stored record directly: the digest must not change with who it is, nor with the last link.
    let mut stored = fx.awards.get(&[1; 32]).unwrap().unwrap();
    let before = fx.awards.public_table().unwrap();
    stored.chain.payee = Some([7; 32]);
    let key = award_key(0, &[1; 32]);
    fx.awards.store.put(&key, &stored.encode()).unwrap();
    let bound = fx.awards.public_table().unwrap();
    assert_ne!(bound.digest, before.digest, "bound versus unbound is public (the first sync is in a block)");
    stored.chain.payee = Some([8; 32]);
    stored.chain.last_link = [9; 32];
    fx.awards.store.put(&key, &stored.encode()).unwrap();
    assert_eq!(fx.awards.public_table().unwrap(), bound, "the payee and the last link are not in the digest");

    // A progress change is public and moves it; a tombstone is counted.
    stored.award.released = 5;
    fx.awards.store.put(&key, &stored.encode()).unwrap();
    let released = fx.awards.public_table().unwrap();
    assert_ne!(released.digest, bound.digest);
    // The schedule and the code are public, signed terms: a node that stored either differently reports a different digest.
    stored.terms.schedule = vec![5000, 10_000];
    fx.awards.store.put(&key, &stored.encode()).unwrap();
    assert_ne!(fx.awards.public_table().unwrap().digest, released.digest, "the schedule is in the digest");
    stored.terms.code = [0xC1; 32];
    fx.awards.store.put(&key, &stored.encode()).unwrap();
    assert_ne!(fx.awards.public_table().unwrap().digest, released.digest, "the code is in the digest");
    fx.awards.store.put(&award_key(1, &[2; 32]), &[2; 32]).unwrap();
    let t = fx.awards.public_table().unwrap();
    assert_eq!((t.live, t.tombstones), (1, 1));
}

/// Story 9.3 (D-129): an award signed by the PUBLISHED LocalNet key (seed of city `i` = `sha256("AGC/v1/localnet-city-key" || i LE)`) is
/// registered on LocalNet and refused on TestNet and MainNet, where the same signature is checked against the placeholder set.
#[test]
fn a_localnet_award_is_registered_on_localnet_and_refused_on_testnet_and_mainnet() {
    use tari_common::configuration::Network;
    let seed: [u8; 32] = {
        let mut h = Sha256::new();
        h.update(b"AGC/v1/localnet-city-key");
        h.update(0u32.to_le_bytes());
        h.finalize().into()
    };
    let signer = TestKey(crate::chain_storage::authority_sig::localnet_city_secret(0));
    let _ = seed;
    for (network, accepted) in [(Network::LocalNet, true), (Network::TestNet, false), (Network::MainNet, false)] {
        let mut fx = fixture();
        fx.keys = CityKeys::from_store(Box::new(MemKvStore::new()), network).unwrap();
        fx.keys.write_genesis_keys().unwrap();
        let t = terms(0, COIN, 1);
        let result = fx.register(&sign(&signer, &t));
        if accepted {
            result.unwrap();
            assert!(fx.awards.get(&[1; 32]).unwrap().is_some());
        } else {
            let e = result.unwrap_err();
            assert!(is_rule(&e, "signature"), "{network}: {e:?}");
            assert!(fx.awards.get(&[1; 32]).unwrap().is_none(), "{network}: nothing was written");
        }
    }
}

// ---- Story 9.12 (D-204 P-2, D-205): a first release waits until its sync is `depth` blocks deep ----------------------------------

impl Fx {
    /// Closes the open block and opens the next one in both engines.
    fn next_block(&mut self) {
        self.awards.commit_block().unwrap();
        self.cities.commit_block().unwrap();
        let h = self.awards.tip_height().unwrap() + 1;
        self.awards.begin_block(h).unwrap();
        self.cities.begin_block(h).unwrap();
    }
}

const GATE: u64 = 4;

/// The sync is in block 1 (height 1 in the fixture). With depth 4 the first release is refused at heights 1..=5 by name, changes
/// nothing, and is accepted at height 6 (tip 5, four blocks past the sync); the second release is not gated at all.
#[test]
fn a_first_release_is_refused_until_its_sync_is_depth_blocks_deep() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &[3333, 6666, 10_000]);
    fx.awards.set_first_release_depth(GATE);
    fx.sync(&c, &k[1], &mut h).unwrap();
    assert_eq!(fx.staged(&c).chain.sync_height, 1);
    let mut height = 1;
    while height < 1 + GATE + 1 {
        let before = fx.staged(&c).chain.last_link;
        let e = fx.release(&c, &k[2], 3333, &mut h).unwrap_err();
        assert!(matches!(e, AwardError::Rule(m) if m == phase1_math::ERR_FIRST_RELEASE_TOO_SHALLOW), "height {height}: {e:?}");
        let s = fx.staged(&c);
        assert!(!s.chain.linked && s.chain.last_link == before && s.award.released == 0, "refusal changes nothing");
        fx.next_block();
        height += 1;
    }
    assert_eq!(height, 6);
    fx.release(&c, &k[2], 3333, &mut h).expect("tip 5 is GATE past the sync at 1");
    assert!(fx.staged(&c).chain.linked);
    // `k2` is public now; the later releases are not gated.
    fx.release(&c, &k[3], 6666, &mut h).unwrap();
}

/// **The attack, replayed (D-204 P-2).** Sync and the honest wallet's immediate first release sit in a branch a reorg replaces; the
/// attacker then wants to sync the same award for his own payee, which needs a signature by `k1 = H(TAG_PROGRESS_LINK, code, k2)`,
/// derivable by whoever sees the first release's `k2`.
/// CONTROL (depth 0): the release is accepted, `k2` is public, the attacker derives `k1`, and his sync on the replacing branch (award
/// registered, not synced) is ACCEPTED and binds his payee. WITH the rule: the early release is refused, nothing is published, and a
/// sync signed with only public values is refused; the honest sync still lands.
#[test]
fn the_replaced_branch_never_published_k1() {
    let attacker = [0x0E; 32]; // canonical (below the field modulus), like any real payee
    let sched = [3333, 6666, 10_000];
    let attacker_sync = |fx: &mut Fx, c: &Field, seed: &Field, h: &mut Poseidon2| {
        let sig = ed25519_sign(seed, &phase1_math::sync_message(&G, c, &attacker));
        fx.awards.sync(c, &ed25519_public_of(seed), attacker, &sig, fx.epoch, h)
    };

    // CONTROL: no wait.
    let (mut old, k, c, mut h) = staged_award(TOTAL, &sched);
    old.sync(&c, &k[1], &mut h).unwrap();
    old.release(&c, &k[2], 3333, &mut h).expect("depth 0 is the pre-9.12 rule: accepted at once");
    let derived_k1 = phase1_math::progress_link(|i| h.sponge(i), &CODE, EPOCH + 6, 0, &G, &k[2]).unwrap();
    assert_eq!(derived_k1, k[1], "anyone derives k1 from the published k2");
    let (mut replaced, _, c2, mut h2) = staged_award(TOTAL, &sched);
    assert_eq!(c2, c);
    attacker_sync(&mut replaced, &c2, &derived_k1, &mut h2).expect("control: the attacker's sync signed with the derived k1 is accepted");
    assert_eq!(replaced.staged(&c2).chain.payee, Some(attacker), "the award is HIS");

    // WITH the rule.
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &sched);
    fx.awards.set_first_release_depth(GATE);
    fx.sync(&c, &k[1], &mut h).unwrap();
    fx.next_block();
    assert!(fx.release(&c, &k[2], 3333, &mut h).is_err(), "the first release inside reorg reach is refused");
    assert!(!fx.staged(&c).chain.linked, "nothing was published");
    fx.awards.commit_block().unwrap();
    fx.cities.commit_block().unwrap();
    // The reorg: the branch holding the registration and the sync is replaced.
    fx.awards.rollback_to(0).unwrap();
    fx.cities.rollback_to(0).unwrap();
    assert!(fx.awards.get(&c).unwrap().is_none(), "the replaced branch's award, sync and sync height are gone");
    let (mut replaced, _, c2, mut h2) = staged_award(TOTAL, &sched);
    replaced.awards.set_first_release_depth(GATE);
    for guess in [ed25519_public_of(&k[1]), CODE, c2, attacker] {
        assert!(attacker_sync(&mut replaced, &c2, &guess, &mut h2).is_err(), "no public value signs for k1");
    }
    assert!(replaced.staged(&c2).chain.payee.is_none());
    replaced.sync(&c2, &k[1], &mut h2).expect("the honest sync still lands on the new branch");
}

/// The sync height is stored, survives a reopen of the store, is rolled back with the block, and is in the public table's digest.
#[test]
fn the_sync_height_is_stored_rolled_back_and_in_the_table_digest() {
    let (mut fx, k, c, mut h) = staged_award(TOTAL, &[3333, 6666, 10_000]);
    fx.next_block();
    let before = fx.awards.public_table().unwrap();
    fx.sync(&c, &k[1], &mut h).unwrap();
    assert_eq!(fx.staged(&c).chain.sync_height, 2);
    fx.awards.commit_block().unwrap();
    let after = fx.awards.public_table().unwrap();
    assert_ne!(after.digest, before.digest);
    // Reopen over the same rows: the height reads back.
    let rec = fx.awards.get(&c).unwrap().unwrap();
    assert_eq!(StoredAward::decode(&rec.encode()).unwrap().chain.sync_height, 2);
    // A digest that differs only by the height differs.
    let mut other = rec.clone();
    other.chain.sync_height = 3;
    fx.awards.store.put(&award_key(0, &c), &other.encode()).unwrap();
    assert_ne!(fx.awards.public_table().unwrap().digest, after.digest, "the height is public state");
    fx.awards.store.put(&award_key(0, &c), &rec.encode()).unwrap();
    // An unbound award carrying a height is corrupt.
    let mut bad = rec.clone();
    bad.chain = ChainState { sync_height: 5, ..ChainState::default() };
    assert!(StoredAward::decode(&bad.encode()).is_err());
    // Rolled back with its block.
    fx.awards.rollback_to(1).unwrap();
    assert_eq!(fx.staged(&c).chain.sync_height, 0);
}


/// Story 10.5 review: `encumbered_at` counts a live, unexpired award and nothing else: not one that expired (even unpruned), not a cancelled one
/// (cancelling settles it and moves it out of the live index), and not another city's.
#[test]
fn encumbered_at_counts_only_a_live_unexpired_award() {
    let mut fx = fixture();
    fx.register(&sign(own_key(0), &terms(0, COIN, 1))).unwrap();
    assert!(fx.awards.encumbered_at(0, EPOCH).unwrap(), "live");
    assert!(fx.awards.encumbered_at(0, EPOCH + 6).unwrap(), "at its expiry epoch");
    assert!(!fx.awards.encumbered_at(0, EPOCH + 7).unwrap(), "expired, unpruned: zero");
    assert!(!fx.awards.encumbered_at(1, EPOCH).unwrap(), "another city's award is not this city's");
    fx.cancel(&sign_cancel(own_key(0), &CancelTerms { code: [0x0C; 32], city: 0, commitment: [1; 32] })).unwrap();
    assert!(!fx.awards.encumbered_at(0, EPOCH).unwrap(), "a cancelled award is settled and no longer encumbers");
}

// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────
// Story 16.24 (D-812): the freeze and the void in the award store, with a key record in the Foundation table the counters' resolver reads.
// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

/// Gives `fx`'s counters a term source whose Foundation table holds a re-key record for `city`: the latest re-key is `revision` and takes effect at `switch`.
fn with_record(fx: &mut Fx, city: u32, revision: u32, switch: u32) {
    use crate::chain_storage::{
        foundation::{
            rekey::{put_record_for_test, StoredKeyRecord},
            FoundationAccount,
        },
        term_resolver::TermResolver,
    };
    use phase1_math::rekey::{CityKeyRecord, KeyVersion};
    let mut store = MemKvStore::new();
    let record = CityKeyRecord { latest: KeyVersion { revision, key: [7; 64], switch_epoch: switch }, previous: None };
    put_record_for_test(&mut store, city, &StoredKeyRecord { record, seal_height: 1 });
    let account = FoundationAccount::from_store_for_epoch(Box::new(store), tari_common::configuration::Network::LocalNet, 10).expect("an empty account opens");
    fx.cities.set_term_source(TermResolver::new(account));
}

/// ⭐ A pending re-key freezes the city's awards (a new award, a cancellation: each by name), a record in force voids the award registered before it (a
/// cancellation refused by name, `encumbered_at_with` counts it as zero), and the prune settles the void exactly as an expiry would: the remainder returns,
/// the row becomes a tombstone, and the award is not touched when it is not void.
#[test]
fn story_16_24_the_award_store_freezes_a_pending_re_key_and_voids_an_award_the_old_key_signed() {
    let mut fx = fixture();
    let a = sign(own_key(0), &terms(0, 10 * COIN, 1));
    fx.register(&a).unwrap();
    assert_eq!(fx.awards.get(&[1; 32]).unwrap().unwrap().key_revision, 0, "registered under the genesis key's revision");
    let cancel = |fx: &mut Fx| {
        let t = CancelTerms { code: [0x0C; 32], city: 0, commitment: [1; 32] };
        let signed = SignedCancel { signature: own_key(0).sign(&t.digest(&G)).to_bytes(), terms: t };
        fx.awards.cancel_paying(&signed, &fx.keys, &mut fx.cities, EPOCH, 0)
    };
    // PENDING (switch at epoch 20, now 12): nothing moves, by name.
    with_record(&mut fx, 0, 1, EPOCH + 8);
    let e = cancel(&mut fx).unwrap_err();
    assert!(is_rule(&e, "CityKeyBeingReplaced"), "{e:?}");
    let e = fx.register(&sign(own_key(0), &terms(0, COIN, 2))).unwrap_err();
    assert!(is_rule(&e, "CityKeyBeingReplaced"), "{e:?}");
    assert!(fx.awards.get(&[2; 32]).unwrap().is_none(), "a refused award writes nothing");
    // Another city is not frozen.
    fx.register(&sign(own_key(1), &terms(1, COIN, 3))).expect("city 1 has no record");
    // IN FORCE (switch at epoch 12 = now): A is void.
    with_record(&mut fx, 0, 1, EPOCH);
    let e = cancel(&mut fx).unwrap_err();
    assert!(is_rule(&e, "AwardVoided"), "{e:?}");
    assert!(fx.awards.encumbered_at(0, EPOCH).unwrap(), "revision 0 = no re-key in force: A encumbers");
    assert!(!fx.awards.encumbered_at_with(0, EPOCH, 1).unwrap(), "a voided award counts as zero, as an expired one does");
    assert!(fx.awards.encumbered_at_with(1, EPOCH, 0).unwrap(), "another city's award is not void (its own revision in force is 0)");
    // The new key's award registers under revision 1.
    fx.register(&sign(own_key(0), &terms(0, COIN, 4))).expect("a new award registers once the re-key is in force");
    assert_eq!(fx.awards.get(&[4; 32]).unwrap().unwrap().key_revision, 1);
    // The prune: the front of city 0's stream is A (expiry EPOCH + 6, NOT expired): it is a candidate only because it is void.
    let before = fx.counters(0);
    let pruned = fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH, |_, _| Ok(())).unwrap();
    assert!(pruned >= 1);
    assert!(fx.awards.is_pruned(&[1; 32]).unwrap(), "A is a tombstone");
    assert!(fx.awards.get(&[4; 32]).unwrap().is_some(), "the award under the new key is not touched");
    let after = fx.counters(0);
    assert_eq!(after.disencumbered_total - before.disencumbered_total, 10 * COIN, "the whole remainder returned (nothing was released)");
    assert_eq!(after.outflow, before.outflow, "a void pays nobody and burns nothing");
}

/// ⭐ (The room's test (a).) MORE void awards than the prune budget (`MAX_PRUNE_PER_BLOCK`): one touch prunes exactly the budget; the surplus stays encumbered
/// and is refused `AwardVoided` (the backstop arm of `check_key_state`, reachable here because the prune did not reach it); the NEXT touch drains it.
#[test]
fn story_16_24_more_void_awards_than_the_prune_budget_leave_a_surplus_refused_award_voided_that_the_next_touch_drains() {
    let mut fx = fixture();
    let n = u32::try_from(phase1_math::MAX_PRUNE_PER_BLOCK).unwrap() + 2;
    assert!(fx.cap(0) >= u128::from(n) * COIN, "city 0's cap {} must hold {n} awards of 1 AGC", fx.cap(0));
    let c_of = |i: u32| {
        let mut c = [0u8; 32];
        c[28..].copy_from_slice(&(i + 1).to_be_bytes()); // canonical (far below the field modulus) and distinct
        c
    };
    for i in 0..n {
        let t = AwardTerms { commitment: c_of(i), ..terms(0, COIN, 1) };
        fx.register(&sign(own_key(0), &t)).unwrap();
    }
    with_record(&mut fx, 0, 1, EPOCH);
    let pruned = fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH, |_, _| Ok(())).unwrap();
    assert_eq!(pruned, phase1_math::MAX_PRUNE_PER_BLOCK, "the block prunes its budget and no more");
    let owed = |fx: &Fx| fx.counters(0).encumbered_total - fx.counters(0).disencumbered_total;
    assert_eq!(owed(&fx), 2 * COIN, "the surplus is still encumbered");
    let surplus = c_of(n - 1);
    let t = CancelTerms { code: [0x0C; 32], city: 0, commitment: surplus };
    let signed = SignedCancel { signature: own_key(0).sign(&t.digest(&G)).to_bytes(), terms: t };
    let e = fx.awards.cancel_paying(&signed, &fx.keys, &mut fx.cities, EPOCH, 0).unwrap_err();
    assert!(is_rule(&e, "AwardVoided"), "{e:?}");
    assert!(fx.awards.get(&surplus).unwrap().is_some(), "a refused item changes nothing");
    let again = fx.awards.prune_touched(&mut fx.cities, &[0], EPOCH, |_, _| Ok(())).unwrap();
    assert_eq!(again, 2, "the next touch drains the surplus");
    assert_eq!(owed(&fx), 0);
    assert!(fx.awards.is_pruned(&surplus).unwrap());
}

/// **Story 17.13: ONE award both voided (a re-key in force) and expired (past its expiry at the touch) is pruned exactly once.** It is a candidate of two streams (the
/// revision stream, class 0, and the live stream, class 1); the second pop only advances its stream (`gone`). It disencumbers its remainder once and leaves neither the
/// live (`0x02`) nor the revision (`0x07`) index entry.
#[test]
fn story_17_13_an_award_both_voided_and_expired_is_pruned_exactly_once() {
    let mut fx = fixture();
    fx.register(&sign(own_key(0), &terms(0, 10 * COIN, 1))).unwrap(); // expiry EPOCH + 6, revision 0
    with_record(&mut fx, 0, 1, EPOCH);
    let late = EPOCH + 7;
    fx.cities.open_epoch(0, late).unwrap();
    assert_eq!(fx.awards.live_and_rev_index_counts().unwrap(), (1, 1));
    let before = fx.counters(0);
    let pruned = fx.awards.prune_touched(&mut fx.cities, &[0], late, |_, _| Ok(())).unwrap();
    assert_eq!(pruned, 1, "one award, one prune, though two streams name it");
    let after = fx.counters(0);
    assert_eq!(after.disencumbered_total - before.disencumbered_total, 10 * COIN, "its remainder returned once");
    assert!(fx.awards.is_pruned(&[1; 32]).unwrap(), "a tombstone");
    assert_eq!(fx.awards.live_and_rev_index_counts().unwrap(), (0, 0), "no 0x02 and no 0x07 entry left");
}

/// **Story 17.13: under the budget, VOIDED awards go before EXPIRED ones.** `MAX_PRUNE_PER_BLOCK` expired, non-voided awards with EARLY expiries and two voided awards
/// with LATER expiries on a re-keyed city: one touch prunes both voided ones and exactly the budget in all, so two of the expired remain.
#[test]
fn story_17_13_voided_awards_are_pruned_before_expired_ones_under_the_budget() {
    let mut fx = fixture();
    let budget = phase1_math::MAX_PRUNE_PER_BLOCK;
    let n = u32::try_from(budget).unwrap() + 2;
    assert!(fx.cap(0) >= u128::from(n) * COIN, "city 0's cap {} must hold {n} awards of 1 AGC", fx.cap(0));
    let c_of = |i: u32| {
        let mut c = [0u8; 32];
        c[28..].copy_from_slice(&(i + 1).to_be_bytes());
        c
    };
    // Two awards under revision 0 (later expiry), voided once the re-key is in force.
    for i in 0..2 {
        fx.register(&sign(own_key(0), &AwardTerms { commitment: c_of(i), ..terms(0, COIN, 1) })).unwrap();
    }
    with_record(&mut fx, 0, 1, EPOCH);
    // `budget` awards under revision 1 with an EARLIER expiry: not voided, expired at the touch.
    for i in 2..n {
        fx.register(&sign(own_key(0), &AwardTerms { commitment: c_of(i), expiry_epoch: EPOCH + 1, ..terms(0, COIN, 1) })).unwrap();
    }
    let late = EPOCH + 3;
    fx.cities.open_epoch(0, late).unwrap();
    let pruned = fx.awards.prune_touched(&mut fx.cities, &[0], late, |_, _| Ok(())).unwrap();
    assert_eq!(pruned, budget, "exactly the budget");
    assert!(fx.awards.is_pruned(&c_of(0)).unwrap() && fx.awards.is_pruned(&c_of(1)).unwrap(), "both voided awards went first");
    let left = (2..n).filter(|&i| fx.awards.get(&c_of(i)).unwrap().is_some()).count();
    assert_eq!(left, 2, "two of the expired awards wait for the next touch");
}

// ───────────── Story 17.12 (D-829 A1): an award's identity names its city, its expiry and its chain ─────────────

/// A2, A9 (DR-5): another city registers the victim's `C` FIRST. It is no duplicate of the genuine award (the key is `(city, C)`), it can never sync (its terms do not
/// hash to `C`), the genuine award syncs and releases through a stage item that names `C` alone, and the release moves only the genuine city's counters.
#[test]
fn award_identity_a_squat_is_harmless_and_the_genuine_award_still_syncs_and_pays() {
    let mut h = hasher();
    let (k, c) = chain(&mut h, CODE, THIRDS.len(), 99);
    let mut fx = fixture();
    let squat = AwardTerms { city: 1, code: [0x0D; 32], ..chain_terms(COIN, [0x0D; 32], c, &THIRDS) };
    fx.register(&sign(own_key(1), &squat)).expect("the squat registers: registration cannot see K1");
    fx.register(&sign(own_key(0), &chain_terms(TOTAL, CODE, c, &THIRDS))).expect("the genuine award is no duplicate of the squat");
    assert!(fx.awards.get_for(0, &c).unwrap().is_some() && fx.awards.get_for(1, &c).unwrap().is_some(), "both rows exist");
    let city1 = fx.counters(1);
    fx.sync(&c, &k[1], &mut h).expect("the stage item names C alone and finds the genuine row");
    assert_eq!(fx.awards.get_for(0, &c).unwrap().unwrap().chain.payee, Some(PAYEE));
    assert_eq!(fx.awards.get_for(1, &c).unwrap().unwrap().chain, ChainState::default(), "the squat never syncs");
    assert_eq!(fx.awards.sync_city(&c, &ed25519_public_of(&k[1]), &mut h).unwrap(), Some(0));
    let paid = fx.release(&c, &k[2], 3333, &mut h).expect("the genuine award releases");
    assert_eq!(paid.payee, PAYEE);
    assert_eq!(fx.counters(1), city1, "a release for one city moves only that one");
    assert_eq!(fx.awards.release_city(&c).unwrap(), Some(0));
}

/// The squat's own sync is refused: its terms (code, city) do not hash to the `C` it registered.
#[test]
fn award_identity_the_squats_own_sync_is_refused_as_not_hashing_to_c() {
    let mut h = hasher();
    let (k, c) = chain(&mut h, CODE, THIRDS.len(), 99);
    let mut fx = fixture();
    let squat = AwardTerms { city: 1, code: [0x0D; 32], ..chain_terms(COIN, [0x0D; 32], c, &THIRDS) };
    fx.register(&sign(own_key(1), &squat)).unwrap();
    let e = fx.sync(&c, &k[1], &mut h).unwrap_err();
    assert!(is_rule(&e, "does not equal C"), "{e:?}");
    assert_eq!(fx.awards.get_for(1, &c).unwrap().unwrap().chain, ChainState::default());
}

/// A3 (DR-1): the same `(code, K1)` is re-approved with a new expiry on the SAME tail seed. Every link differs, so the first approval's published `k2`
/// (and the `k1` any reader derives from it) syncs nothing of the second.
#[test]
fn award_identity_a_re_approval_on_the_same_tail_seed_is_a_different_chain_and_the_old_k1_syncs_nothing() {
    let mut h = hasher();
    let n = THIRDS.len();
    let (k_old, c_old) = chain(&mut h, CODE, n, 99); // expiry EPOCH + 6, city 0
    let new_expiry = EPOCH + 5;
    let mut k_new = vec![[0u8; 32]; n + 2];
    k_new[n + 1] = k_old[n + 1]; // the SAME tail seed
    for i in (1..=n).rev() {
        k_new[i] = h.progress_link(&CODE, new_expiry, 0, &G, &k_new[i + 1]).unwrap();
    }
    for i in 1..=n {
        assert_ne!(k_new[i], k_old[i], "link {i} differs under another expiry");
    }
    let c_new = h.award_commitment(&CODE, &ed25519_public_of(&k_new[1]), new_expiry, 0).unwrap();
    assert_ne!(c_new, c_old);
    let mut fx = fixture();
    fx.register(&sign(own_key(0), &chain_terms(TOTAL, CODE, c_old, &THIRDS))).unwrap();
    let reapproved = AwardTerms { expiry_epoch: new_expiry, ..chain_terms(TOTAL, CODE, c_new, &THIRDS) };
    fx.register(&sign(own_key(0), &reapproved)).unwrap();
    // The stranger read the first approval's first release: it knows k2, so k1 = link(k2) of the OLD chain. It tries to bind the NEW award.
    let stranger_k1 = h.progress_link(&CODE, EPOCH + 6, 0, &G, &k_old[2]).unwrap();
    assert_eq!(stranger_k1, k_old[1]);
    let e = fx.sync(&c_new, &stranger_k1, &mut h).unwrap_err();
    assert!(is_rule(&e, "does not equal C"), "{e:?}");
    fx.sync(&c_new, &k_new[1], &mut h).expect("the re-approval's own holder syncs");
}

/// A4, A5: a link made for another network, another city or another expiry is no link of this award.
#[test]
fn award_identity_a_link_for_another_network_city_or_expiry_releases_nothing() {
    let mut h = hasher();
    let (k, c) = chain(&mut h, CODE, THIRDS.len(), 99);
    let mut fx = fixture();
    fx.register(&sign(own_key(0), &chain_terms(TOTAL, CODE, c, &THIRDS))).unwrap();
    fx.sync(&c, &k[1], &mut h).unwrap();
    for (what, expiry, city, genesis) in [("network", EPOCH + 6, 0u32, [0x55u8; 32]), ("city", EPOCH + 6, 1, G), ("expiry", EPOCH + 5, 0, G)] {
        // The first release shows k2; the node links it to K1 through the hash of THIS award's context. Rebuild k2's chain under another context.
        let mut other = vec![[0u8; 32]; THIRDS.len() + 2];
        other[THIRDS.len() + 1] = k[THIRDS.len() + 1];
        for i in (1..=THIRDS.len()).rev() {
            other[i] = h.progress_link(&CODE, expiry, city, &genesis, &other[i + 1]).unwrap();
        }
        let e = fx.release(&c, &other[2], 3333, &mut h).unwrap_err();
        assert!(is_rule(&e, "does not derive K1"), "{what}: {e:?}");
    }
    fx.release(&c, &k[2], 3333, &mut h).expect("this award's own link releases");
}


// ───────────── Story 17.12, Jean's attack on the tests (testnet/results/story-17-12/jean.md, F1 and F2): a squat BELOW the genuine award, and a chained award outside city 0 ─────────────

/// Builds a chain for `city` (links absorb ctx = expiry<<32 | city).
fn chain_for_city(h: &mut Poseidon2, code: Field, n: usize, seed: u64, city: u32) -> (Vec<Field>, Field) {
    let mut k = vec![[0u8; 32]; n + 2];
    k[n + 1] = from_u64(seed);
    for i in (1..=n).rev() {
        k[i] = h.progress_link(&code, EPOCH + 6, city, &G, &k[i + 1]).unwrap();
    }
    let c = h.award_commitment(&code, &ed25519_public_of(&k[1]), EPOCH + 6, city).unwrap();
    (k, c)
}

/// the squat sits at a LOWER city id than the genuine award (the dev's squat test has the squat at the HIGHER id, so the first-live fallback
/// accidentally picks the genuine row). Genuine = city 1, squat = city 0, squat registered first.
#[test]
fn award_identity_squat_at_a_lower_city_id_does_not_capture_the_sync_or_the_release() {
    let mut h = hasher();
    let (k, c) = chain_for_city(&mut h, CODE, THIRDS.len(), 99, 1);
    let mut fx = fixture();
    let squat = AwardTerms { city: 0, code: [0x0D; 32], ..chain_terms(COIN, [0x0D; 32], c, &THIRDS) };
    fx.register(&sign(own_key(0), &squat)).expect("squat registers");
    let genuine = AwardTerms { city: 1, ..chain_terms(TOTAL, CODE, c, &THIRDS) };
    fx.register(&sign(own_key(1), &genuine)).expect("genuine is no duplicate");
    assert_eq!(fx.awards.sync_city(&c, &ed25519_public_of(&k[1]), &mut h).unwrap(), Some(1), "sync resolves to the genuine city");
    fx.sync(&c, &k[1], &mut h).expect("the genuine award syncs through C alone");
    assert_eq!(fx.awards.get_for(1, &c).unwrap().unwrap().chain.payee, Some(PAYEE));
    assert_eq!(fx.awards.get_for(0, &c).unwrap().unwrap().chain, ChainState::default());
    assert_eq!(fx.awards.release_city(&c).unwrap(), Some(1));
    let c0 = fx.counters(0);
    let paid = fx.release(&c, &k[2], 3333, &mut h).expect("genuine releases");
    assert_eq!(paid.payee, PAYEE);
    assert_eq!(fx.counters(0), c0, "the squat city's counters are untouched");
}

// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────
// Story 23.3 (D-844): a city's award and cancellation are signed HYBRID, and BOTH halves must verify.
//   cd node && cargo test --release -p tari_core --lib story_23_3_ -- --test-threads=1
// ─────────────────────────────────────────────────────────────────────────────────────────────────────────────────────────

use crate::blocks::agc_block::WireItem;
use crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES;

const ED_SIG: usize = phase1_math::HYBRID_ED25519_SIGNATURE_BYTES;

/// `sig` with its Ed25519 half and its SLH-DSA half each replaced as asked (`None` keeps the half).
fn spliced(sig: &[u8; CITY_SIGNATURE_BYTES], ed: Option<&[u8]>, slh: Option<&[u8]>) -> [u8; CITY_SIGNATURE_BYTES] {
    let mut out = *sig;
    if let Some(ed) = ed {
        out[..ED_SIG].copy_from_slice(ed);
    }
    if let Some(slh) = slh {
        out[ED_SIG..].copy_from_slice(slh);
    }
    out
}

/// The table of bad signatures every authority item is held to: `(name, signature, how many SLH-DSA verifications it may cost)`. The Ed25519 half is checked
/// FIRST (`mechanisms.md` §1.5 "Order"), so a bad Ed25519 half costs none; a good one with a bad SLH-DSA half costs exactly one.
fn bad_signatures(good: &[u8; CITY_SIGNATURE_BYTES], other: &[u8; CITY_SIGNATURE_BYTES]) -> Vec<(&'static str, [u8; CITY_SIGNATURE_BYTES], u64)> {
    let mut ed_flipped = *good;
    ed_flipped[0] ^= 1;
    let mut slh_flipped = *good;
    slh_flipped[ED_SIG + 100] ^= 1;
    vec![
        ("the Ed25519 half flipped", ed_flipped, 0),
        ("the Ed25519 half all zero (missing)", spliced(good, Some(&[0u8; ED_SIG]), None), 0),
        ("another key's Ed25519 half, this key's SLH-DSA half", spliced(good, Some(&other[..ED_SIG]), None), 0),
        ("the SLH-DSA half flipped", slh_flipped, 1),
        ("the SLH-DSA half all zero (missing)", spliced(good, None, Some(&[0u8; CITY_SIGNATURE_BYTES - ED_SIG])), 1),
        ("another key's SLH-DSA half, this key's Ed25519 half", spliced(good, None, Some(&other[ED_SIG..])), 1),
    ]
}

/// ⭐ **Acceptance 1 (award):** a LocalNet-style hybrid key signs an award and the node registers it; either half wrong or missing, and it is refused, and
/// nothing is written. A signature of the OLD width (an Ed25519 signature alone) is no award on the wire at all.
#[test]
fn story_23_3_a_city_award_needs_both_halves() {
    use crate::chain_storage::authority_sig::slh_dsa_verifications;
    let t = terms(0, COIN, 1);
    let good = sign(own_key(0), &t);
    let other = sign(own_key(1), &t);
    assert_eq!(good.signature.len(), 7_920, "ed25519 (64) || slh-dsa-sha2-128s (7,856)");
    // The good one registers (and its verification is remembered).
    let mut fx = fixture();
    fx.register(&good).expect("both halves verify");
    for (name, signature, slh_cost) in bad_signatures(&good.signature, &other.signature) {
        let mut fx = fixture();
        let before = (fx.counters(0), slh_dsa_verifications());
        let e = fx.register(&SignedAward { terms: t.clone(), signature }).unwrap_err();
        assert!(is_rule(&e, "signature"), "{name}: {e:?}");
        assert_eq!(slh_dsa_verifications() - before.1, slh_cost, "{name}: SLH-DSA verifications");
        assert_eq!(fx.counters(0), before.0, "{name}: nothing is written");
        assert!(fx.awards.get(&[1; 32]).unwrap().is_none(), "{name}: no award row");
    }
    // The old width: the wire's signature is 64 bytes, and the award does not decode (the form is exact).
    let mut wire = Vec::new();
    good.write_wire(&mut wire);
    assert_eq!(wire.len(), <SignedAward as WireItem>::MIN_WIRE + t.schedule.len() * 2, "the wire carries the full hybrid signature");
    let old_width: Vec<u8> = [&wire[..wire.len() - (CITY_SIGNATURE_BYTES - 64)]].concat();
    assert!(SignedAward::read_wire(&mut old_width.as_slice()).is_err(), "an Ed25519-only signature is not an award");
    assert!(SignedAward::read_wire(&mut wire.as_slice()).is_ok());
}

/// ⭐ **Acceptance 1 (cancellation):** the same table, for a cancellation of a staged award.
#[test]
fn story_23_3_a_cancellation_needs_both_halves() {
    use crate::chain_storage::authority_sig::slh_dsa_verifications;
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    let t = cancel_terms(0, &c);
    let good = sign_cancel(own_key(0), &t);
    let other = sign_cancel(own_key(1), &t);
    let before = (fx.counters(0), fx.awards.store.get(&award_key(0, &c)).unwrap());
    for (name, signature, slh_cost) in bad_signatures(&good.signature, &other.signature) {
        let counted = slh_dsa_verifications();
        let e = fx.cancel(&SignedCancel { terms: t.clone(), signature }).unwrap_err();
        assert!(is_rule(&e, "signature"), "{name}: {e:?}");
        assert_eq!(slh_dsa_verifications() - counted, slh_cost, "{name}: SLH-DSA verifications");
        assert_eq!((fx.counters(0), fx.awards.store.get(&award_key(0, &c)).unwrap()), before, "{name}: nothing is written");
    }
    let mut wire = Vec::new();
    good.write_wire(&mut wire);
    assert_eq!(wire.len(), <SignedCancel as WireItem>::MIN_WIRE);
    let old_width: Vec<u8> = wire[..wire.len() - (CITY_SIGNATURE_BYTES - 64)].to_vec();
    assert!(SignedCancel::read_wire(&mut old_width.as_slice()).is_err(), "an Ed25519-only signature is not a cancellation");
    fx.cancel(&good).expect("both halves verify");
    assert_eq!(fx.live(0), 0, "the cancellation took effect");
}

/// ⭐ **Acceptance 1 (malleability, D-844 item 7), the store's half:** SLH-DSA signatures are hedged, so ANY number of valid signatures exist over one digest. A
/// second valid signature on an award already registered is refused as a duplicate `C` and charges nothing; on a cancellation already applied it is refused
/// as nothing to cancel and charges nothing. (The lane's and the block's halves are in `agc_state/tests/awards/story_23_3.rs`.)
#[test]
fn story_23_3_a_second_valid_signature_does_not_apply_an_award_twice() {
    let t = terms(0, COIN, 1);
    let first = sign(own_key(0), &t);
    // A fresh hedged signature over the SAME digest by the SAME key: valid, and a different 7,920 bytes.
    let k = own_key(0);
    let second_bytes = crate::chain_storage::authority_sig::hybrid_sign(&k.0.ed_seed, &k.0.slh_seed_material, &t.digest(&G));
    assert_ne!(second_bytes, first.signature, "a hedged SLH-DSA signature differs every time");
    let second = SignedAward { terms: t.clone(), signature: second_bytes };
    assert!(second.verify_under_key(&k.verifying_key().to_bytes(), &G), "and it verifies");

    let mut fx = fixture();
    fx.register(&first).unwrap();
    let after_first = (fx.counters(0), fx.cap(0));
    let e = fx.register(&second).unwrap_err();
    assert!(is_rule(&e, "duplicate C"), "{e:?}");
    assert_eq!((fx.counters(0), fx.cap(0)), after_first, "no second encumbrance, no second fee");
    assert_eq!(fx.counters(0).encumbered_total, COIN);

    // The same for a cancellation: the second valid signature finds the award already cancelled.
    let (mut fx, _k, c, _h) = staged_award(TOTAL, &THIRDS);
    let ct = cancel_terms(0, &c);
    let first = sign_cancel(own_key(0), &ct);
    let second = SignedCancel {
        terms: ct.clone(),
        signature: crate::chain_storage::authority_sig::hybrid_sign(&k.0.ed_seed, &k.0.slh_seed_material, &ct.digest(&G)),
    };
    assert_ne!(first.signature, second.signature);
    assert!(second.verify_under_key(&k.verifying_key().to_bytes(), &G));
    fx.cancel(&first).unwrap();
    let after = fx.counters(0);
    assert!(fx.cancel(&second).is_err(), "the second signature cancels nothing more");
    assert_eq!(fx.counters(0), after, "and charges nothing");
}

// ============================================================================================================================
// Story 6.7a (D-921 (a)): an award signed by a key DERIVED from a city-key seed is judged by the network's own table and chain

/// What `agc_sign city-seed-make` and `city-table` derive (`city_ceremony::derive_city_material`), written out here a second time on purpose: this crate cannot
/// see the tool, and a test that called the tool's function would agree with itself. `network` is `testnet` or `mainnet`.
fn derived_secret(network: &str, master: &[u8; 32], city: u32) -> HybridSecret {
    use sha2::{Digest, Sha512};
    let hash = |kind: &str| {
        Sha512::new()
            .chain_update(format!("AGC/v1/{network}-city-{kind}").as_bytes())
            .chain_update(master)
            .chain_update(city.to_le_bytes())
            .finalize()
    };
    let (mut ed_seed, mut slh_seed_material) = ([0u8; 32], [0u8; 48]);
    ed_seed.copy_from_slice(&hash("ed")[..32]);
    slh_seed_material.copy_from_slice(&hash("slh")[..48]);
    HybridSecret { ed_seed, slh_seed_material }
}

/// **T5.** On TestNet, over a table whose city 1 holds the public key a DERIVED secret makes, an award for city 1 signed by that secret under TestNet's chain
/// is ACCEPTED and stored; one signed by LocalNet's published city-1 key, one signed by a key derived from ANOTHER seed, and one signed by the right key for
/// MainNet's chain are each refused by the signature rule and write nothing. The same award is refused by a MainNet engine over the same table (the signature
/// binds the chain: a key made for one network's ceremony signs nothing on the other's).
#[test]
fn story_6_7a_a_testnet_award_signed_by_a_derived_key_is_accepted_and_a_localnet_key_is_refused() {
    use tari_common::configuration::Network;

    use crate::{
        blocks::genesis_block::agc_genesis_id,
        chain_storage::city_keys::{hybrid_public_of, localnet_city_secret, HybridSecret},
    };

    let derived = derived_secret("testnet", &[0x11; 32], 1);
    let other_seed = derived_secret("testnet", &[0x22; 32], 1);
    let mut all: Vec<phase1_math::CityPublicKey> = CityKeySet::testnet().unwrap().iter().copied().collect();
    all[1] = hybrid_public_of(&derived.ed_seed, &derived.slh_seed_material);
    let set = Arc::new(CityKeySet::from_keys(all).expect("the derived key is a usable city key, distinct in both halves"));
    let (testnet, mainnet) = (agc_genesis_id(Network::TestNet), agc_genesis_id(Network::MainNet));
    assert_ne!(testnet, mainnet);
    let engine = |network: Network, genesis: [u8; 32]| {
        let mut fx = fixture();
        fx.keys = CityKeys::from_set_for_test(set.clone(), network);
        fx.awards.set_chain_genesis(genesis);
        fx
    };
    let t = terms(1, COIN, 1);
    let signed = |secret: &HybridSecret, genesis: [u8; 32]| SignedAward::sign(t.clone(), &genesis, secret);

    let mut fx = engine(Network::TestNet, testnet);
    fx.register(&signed(&derived, testnet)).expect("an award signed by the derived key, on TestNet's chain, is accepted");
    assert_eq!(fx.awards.get(&[1; 32]).unwrap().expect("stored under C").terms, t);

    let published = localnet_city_secret(1);
    for (what, secret, genesis) in [
        ("LocalNet's published city-1 key", &published, testnet),
        ("a key derived from another seed", &other_seed, testnet),
        ("the right key, signed for MainNet's chain", &derived, mainnet),
    ] {
        let mut fx = engine(Network::TestNet, testnet);
        let e = fx.register(&signed(secret, genesis)).unwrap_err();
        assert!(is_rule(&e, "signature"), "{what}: {e:?}");
        assert!(fx.awards.get(&[1; 32]).unwrap().is_none(), "{what}: a refused award is stored nowhere");
    }
    let mut fx = engine(Network::MainNet, mainnet);
    let e = fx.register(&signed(&derived, testnet)).unwrap_err();
    assert!(is_rule(&e, "signature"), "a TestNet signature on a MainNet engine: {e:?}");
}
