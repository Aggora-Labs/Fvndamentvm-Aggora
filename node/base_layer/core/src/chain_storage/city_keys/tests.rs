use std::collections::HashSet;

use curve25519_dalek::edwards::CompressedEdwardsY;
use ed25519_dalek::SigningKey;
use sha2::Sha512;

use super::*;
use crate::chain_storage::{
    authority_sig::{localnet_city_secret, test_keys::TestKey, HybridStrict},
    city_counters::{Roster, ROSTER_LEN},
    key_check::usable_key,
};

const SHA_FILE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../Resources/city-signing-keys.bin.sha256"
));

/// ⛔ No private key is committed anywhere: every signing key a test uses is drawn from the OS here and dropped with the test.
fn fresh_key() -> TestKey {
    TestKey::random()
}

/// The frozen set with cities 0 and 1 replaced by the public halves of two throwaway keypairs, as an engine over memory
/// that has had its genesis written. Every other city holds its placeholder key (whose private half nobody knows).
fn engine_with(k0: &TestKey, k1: &TestKey) -> CityKeys {
    let mut keys: Vec<CityPublicKey> = CityKeySet::frozen().unwrap().iter().copied().collect();
    keys[0] = k0.verifying_key().to_bytes();
    keys[1] = k1.verifying_key().to_bytes();
    let mut e = CityKeys::in_memory();
    e.write_set(Arc::new(CityKeySet::from_keys(keys).unwrap())).unwrap();
    e
}

/// A re-point, in memory only. ⚠️ There is no consensus path for it in this story (who may re-point after the MVP is open,
/// B.5), so production code has none; this runs `phase1_math::CityKeyTable::repoint` itself (NFR4: its guard, never a copy),
/// then holds the result to the genesis's key rules. This is how the matrix's re-point rows run.
fn repoint(e: &mut CityKeys, city: u32, new_key: CityPublicKey) {
    let mut table = e.set().unwrap().table.clone();
    table.repoint(city, new_key).expect("the model's re-point rule accepts this re-point");
    e.keys = Some(Arc::new(CityKeySet::from_keys(table.iter().copied().collect()).unwrap()));
}

/// An award's signed bytes, standing in for Story 5.2's encoding: every field, so a one-byte change is another award. ⭐ Story 23.3 (D-844): what a city signs
/// is a 32-byte DIGEST (`mechanisms.md` §1.5), so this is the SHA-256 of the fields, and a one-byte change to a field is another digest.
fn award_bytes(city: u32, total: u64, c: [u8; 32], expiry: u32) -> [u8; 32] {
    let mut m = b"AGC/v1/award".to_vec();
    m.extend_from_slice(&city.to_be_bytes());
    m.extend_from_slice(&total.to_be_bytes());
    m.extend_from_slice(&c);
    m.extend_from_slice(&expiry.to_be_bytes());
    Sha256::digest(&m).into()
}

/// A hybrid-width signature whose Ed25519 half is `ed` and whose SLH-DSA half is zeros: what a forgery attempt on the Ed25519 half looks like on the wire.
fn hybrid_wire(ed: &[u8; 64]) -> Vec<u8> {
    [ed.as_slice(), &[0u8; CITY_SIGNATURE_BYTES - 64]].concat()
}

#[test]
fn the_constant_is_the_committed_sha256_file_and_the_embedded_key_set_hashes_to_it() {
    assert_eq!(SHA_FILE.split_whitespace().next().unwrap(), CITY_KEYS_SHA256);
    assert_eq!(hex::encode(Sha256::digest(CITY_KEYS_BIN)), CITY_KEYS_SHA256);
    assert_eq!(CityKeySet::frozen().unwrap().len(), ROSTER_LEN);
    assert_eq!(CITY_COUNT, ROSTER_LEN, "the model's count is the roster's");
}

/// **D-45 item 4, asserted, not assumed:** the genesis table has 28,414 entries and 28,414 DISTINCT keys.
#[test]
fn the_genesis_table_has_28414_entries_and_28414_distinct_keys() {
    let set = CityKeySet::frozen().unwrap();
    assert_eq!(set.len(), 28_414);
    assert_eq!(CITY_KEYS_BIN.len(), 28_414 * CITY_KEY_BYTES);
    let distinct: HashSet<&CityPublicKey> = set.iter().collect();
    assert_eq!(distinct.len(), 28_414);
    // Through the written table too, not only the parsed file.
    let mut e = CityKeys::in_memory();
    e.write_genesis_keys().unwrap();
    let written: HashSet<CityPublicKey> = (0..28_414u32).map(|c| *e.key(c).unwrap()).collect();
    assert_eq!(written.len(), 28_414);
    assert_eq!(e.key(28_414), None, "off the roster there is no key");
}

/// One shared key repeated is exactly what D-45 item 4 forbids, and a set that does it cannot be constructed.
#[test]
fn a_set_with_a_repeated_key_a_wrong_count_or_an_unusable_key_is_not_a_genesis() {
    let frozen: Vec<CityPublicKey> = CityKeySet::frozen().unwrap().iter().copied().collect();
    let mut dup = frozen.clone();
    dup[7] = dup[3];
    assert!(matches!(CityKeySet::from_keys(dup), Err(CityKeyStoreError::NotAGenesis(_))));
    let shared = CityKeySet::from_keys(vec![frozen[0]; CITY_COUNT]);
    assert!(matches!(shared, Err(CityKeyStoreError::NotAGenesis(_))), "one shared key repeated");
    assert!(matches!(CityKeySet::from_keys(frozen[1..].to_vec()), Err(CityKeyStoreError::NotAGenesis(_))));
    // A small-order point (the identity, y = 1) verifies every signature under it: refused as a key.
    let mut identity = frozen.clone();
    identity[5][..32].copy_from_slice(&[1u8; 1].iter().chain([0u8; 31].iter()).copied().collect::<Vec<u8>>());
    assert!(matches!(
        CityKeySet::from_keys(identity),
        Err(CityKeyStoreError::BadKey { city: 5, .. })
    ));
    // The non-canonical spelling of the identity (y = 1 + p) is refused too. (Only y < 19 has a non-canonical alias, and no such
    // point is in the prime-order subgroup, so for a usable key the canonical check can never be the one that fires: it is the
    // belt beside the subgroup check's braces.)
    let mut alias_of_identity = [0xFFu8; 32];
    alias_of_identity[0] = 0xEE;
    alias_of_identity[31] = 0x7F;
    assert!(usable_key(&alias_of_identity).is_err(), "y = 1 + p spells the identity and must be refused");
    // Bytes that are not a curve point at all.
    let mut junk = frozen;
    junk[9][..32].copy_from_slice(&[0x02; 32]);
    assert!(matches!(CityKeySet::from_keys(junk), Err(CityKeyStoreError::BadKey { city: 9, .. })));
    assert!(matches!(CityKeySet::parse(&CITY_KEYS_BIN[..CITY_KEYS_BIN.len() - 1]), Err(CityKeyStoreError::Malformed(_))));
}

#[test]
fn a_tampered_key_file_is_refused_before_it_is_parsed() {
    let mut bad = CITY_KEYS_BIN.to_vec();
    bad[40] ^= 1;
    assert!(
        matches!(CityKeySet::verify_and_parse(&bad), Err(CityKeyStoreError::HashMismatch { .. })),
        "a one-bit edit is refused by its hash"
    );
    assert!(matches!(CityKeySet::verify_and_parse(&bad[..64]), Err(CityKeyStoreError::HashMismatch { .. })));
    assert!(CityKeySet::verify_and_parse(CITY_KEYS_BIN).is_ok());
}

/// The fixture is not trusted because a Python script made it. This derives every key a second time, in Rust, from the roster's
/// city_uids and the documented rule (`Resources/build_placeholder_city_keys.py`): hash to a point, multiply by the cofactor.
/// No scalar is ever chosen, so no private key for any of them exists.
#[test]
fn the_fixture_is_the_independent_rust_derivation_of_the_documented_rule_for_every_city() {
    let roster = Roster::frozen().unwrap();
    let set = CityKeySet::frozen().unwrap();
    for (city, rec) in roster.iter().enumerate() {
        let mut counter = 0u32;
        let derived = loop {
            let mut h = Sha512::new();
            h.update(b"AGC/v1/city-key-placeholder");
            h.update(rec.city_uid.to_be_bytes());
            h.update(counter.to_be_bytes());
            let mut y: [u8; 32] = h.finalize()[..32].try_into().unwrap();
            y[31] &= 0x7F;
            counter += 1;
            let Some(point) = CompressedEdwardsY(y).decompress() else { continue };
            if point.compress().to_bytes() != y {
                continue; // y >= p, non-canonical: the script skips it too (it negates x to make it even; here decompress
                          // already returns the even x, because the encoded sign bit is 0)
            }
            let point = point.mul_by_cofactor();
            if point.compress().to_bytes() == CompressedEdwardsY([1; 1].into_iter().chain([0; 31]).collect::<Vec<u8>>().try_into().unwrap()).to_bytes() {
                continue;
            }
            break point.compress().to_bytes();
        };
        // Story 23.3: the SLH-DSA half of row `i` is `SHA-256("AGC/v1/placeholder-city-slh" || i as u32 LE)`, a public label nobody can sign for.
        let slh: [u8; 32] = Sha256::new().chain_update(b"AGC/v1/placeholder-city-slh").chain_update((city as u32).to_le_bytes()).finalize().into();
        let want: CityPublicKey = [derived.as_slice(), slh.as_slice()].concat().try_into().unwrap();
        assert_eq!(set.get(city as u32).unwrap(), &want, "city {city} (city_uid {})", rec.city_uid);
    }
}

#[test]
fn the_genesis_writes_the_frozen_keys_once_and_a_second_write_is_refused() {
    let mut e = CityKeys::in_memory();
    assert!(!e.is_written());
    assert_eq!(e.verify_city_sig(0, b"m", &[0u8; 64]), false, "before the genesis nothing verifies");
    e.write_genesis_keys().unwrap();
    assert!(e.is_written());
    assert_eq!(e.set().unwrap(), &*CityKeySet::frozen().unwrap());
    assert!(matches!(e.write_genesis_keys(), Err(CityKeyStoreError::AlreadyWritten)));
    // The same through a fresh engine over a store that already holds the table: opened, and still not writable.
    let mut stored = MemKvStore::new();
    stored.put(&KEYS_KEY, &CityKeySet::frozen().unwrap().encode()).unwrap();
    stored.put(&KEYS_HASH_KEY, &hex::decode(CITY_KEYS_SHA256).unwrap()).unwrap();
    let mut again = CityKeys::from_store(Box::new(stored), Network::TestNet).unwrap();
    assert!(again.is_written());
    assert!(matches!(again.write_genesis_keys(), Err(CityKeyStoreError::AlreadyWritten)));
}

#[test]
fn a_stored_table_that_is_not_the_frozen_one_or_has_a_wrong_source_hash_is_refused_at_open() {
    let frozen = CityKeySet::frozen().unwrap().encode();
    let mut tampered = frozen.clone();
    tampered[100] ^= 1;
    let mut stored = MemKvStore::new();
    stored.put(&KEYS_KEY, &tampered).unwrap();
    stored.put(&KEYS_HASH_KEY, &hex::decode(CITY_KEYS_SHA256).unwrap()).unwrap();
    assert!(matches!(CityKeys::from_store(Box::new(stored), Network::TestNet), Err(CityKeyStoreError::StoredMismatch(_))));
    for hash in [vec![0u8; 32], vec![1u8]] {
        let mut stored = MemKvStore::new();
        stored.put(&KEYS_KEY, &frozen).unwrap();
        stored.put(&KEYS_HASH_KEY, &hash).unwrap();
        let err = CityKeys::from_store(Box::new(stored), Network::TestNet).err();
        assert!(matches!(err, Some(CityKeyStoreError::StoredMismatch(_))), "hash {hash:?}");
    }
}

/// A half-written table is refused by its own name, in both directions, and the lone row is never overwritten as if the table
/// were unwritten.
#[test]
fn a_hash_row_without_keys_and_keys_without_a_hash_row_are_each_refused_by_name() {
    let frozen = CityKeySet::frozen().unwrap().encode();
    let mut only_hash = MemKvStore::new();
    only_hash.put(&KEYS_HASH_KEY, &hex::decode(CITY_KEYS_SHA256).unwrap()).unwrap();
    assert!(matches!(CityKeys::from_store(Box::new(only_hash), Network::TestNet), Err(CityKeyStoreError::HashRowWithoutKeys)));
    let mut only_keys = MemKvStore::new();
    only_keys.put(&KEYS_KEY, &frozen).unwrap();
    assert!(matches!(CityKeys::from_store(Box::new(only_keys), Network::TestNet), Err(CityKeyStoreError::KeysWithoutHashRow)));
}

/// "By any path" (D-45 item 4, Story 5.1a): in this module's non-test source the key table is put to in exactly one function
/// (the table and its source hash) and deleted from nowhere.
#[test]
fn the_only_writer_of_the_key_table_is_the_one_the_story_names() {
    let src = include_str!("../city_keys.rs");
    let code: String = src
        .split("#[cfg(test)]\nmod tests;")
        .next()
        .unwrap()
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let count = |needle: &str| code.matches(needle).count();
    assert_eq!(count("store.put("), 2, "the table and its source hash, in write_set alone");
    assert_eq!(count("store.delete("), 0);
    assert_eq!(count("write_set("), 2, "its definition and its one caller, write_genesis_keys");
}

// ---- the matrix of `spec-5-1a`, against real Ed25519 signatures ------------------------------------------------------------

#[test]
fn an_award_signed_by_the_key_at_city_key_of_its_city_verifies() {
    let (a, b) = (fresh_key(), fresh_key());
    let e = engine_with(&a, &b);
    let msg = award_bytes(0, 6_000_000_000_000, [7; 32], 6);
    assert!(e.verify_city_sig(0, &msg, &a.sign(&msg).to_bytes()));
    let msg1 = award_bytes(1, 5, [8; 32], 6);
    assert!(e.verify_city_sig(1, &msg1, &b.sign(&msg1).to_bytes()));
}

#[test]
fn a_valid_signature_for_city_a_is_rejected_for_city_b() {
    let (a, b) = (fresh_key(), fresh_key());
    let e = engine_with(&a, &b);
    let msg = award_bytes(0, 100, [1; 32], 6);
    let sig = a.sign(&msg).to_bytes();
    assert!(e.verify_city_sig(0, &msg, &sig));
    assert!(!e.verify_city_sig(1, &msg, &sig), "checked against city 1's entry, which is not city 0's key");
    assert!(!e.verify_city_sig(2, &msg, &sig));
    let msg_for_1 = award_bytes(1, 100, [1; 32], 6);
    assert!(!e.verify_city_sig(1, &msg_for_1, &a.sign(&msg_for_1).to_bytes()));
}

#[test]
fn an_award_for_a_city_not_on_the_roster_is_rejected() {
    let (a, b) = (fresh_key(), fresh_key());
    let e = engine_with(&a, &b);
    let msg = award_bytes(28_414, 100, [1; 32], 6);
    for city in [28_414u32, 34_101, u32::MAX] {
        assert!(!e.verify_city_sig(city, &msg, &a.sign(&msg).to_bytes()), "city {city}");
    }
}

#[test]
fn any_single_byte_change_to_the_signed_award_fails_verification() {
    let (a, b) = (fresh_key(), fresh_key());
    let e = engine_with(&a, &b);
    let msg = award_bytes(0, 123_456_789, [9; 32], 42);
    let sig = a.sign(&msg).to_bytes();
    assert!(e.verify_city_sig(0, &msg, &sig));
    for i in 0..msg.len() {
        let mut bad = msg.clone();
        bad[i] ^= 0x01;
        assert!(!e.verify_city_sig(0, &bad, &sig), "byte {i} of the award is not covered");
    }
    for i in 0..CITY_SIGNATURE_BYTES {
        let mut bad = sig;
        bad[i] ^= 0x80;
        assert!(!e.verify_city_sig(0, &msg, &bad), "signature byte {i}");
    }
    assert!(!e.verify_city_sig(0, &msg, &sig[..CITY_SIGNATURE_BYTES - 1]));
    assert!(!e.verify_city_sig(0, &msg, &[sig.as_slice(), &[0]].concat()));
    assert!(!e.verify_city_sig(0, &msg, &[]));
}

#[test]
fn after_a_repoint_an_award_under_the_old_key_is_rejected_and_the_new_key_is_accepted() {
    let (old, other, new) = (fresh_key(), fresh_key(), fresh_key());
    let mut e = engine_with(&old, &other);
    let msg = award_bytes(0, 100, [3; 32], 6);
    let old_sig = old.sign(&msg).to_bytes();
    assert!(e.verify_city_sig(0, &msg, &old_sig));
    let neighbour = *e.key(1).unwrap();
    repoint(&mut e, 0, new.verifying_key().to_bytes());
    assert!(!e.verify_city_sig(0, &msg, &old_sig), "the old key no longer authorises this city");
    assert!(e.verify_city_sig(0, &msg, &new.sign(&msg).to_bytes()));
    assert_eq!(*e.key(1).unwrap(), neighbour, "exactly one city moved");
    assert!(e.verify_city_sig(1, &msg, &other.sign(&msg).to_bytes()));
}

/// A checkpoint link is a hash, not a signature: this story's verify entry is not on its path at all, which is the point.
/// The release arithmetic that pays a checkpoint takes no signature (`phase1_math::Treasury::release_tranche`), and the
/// model test `after_a_repoint_a_checkpoint_for_an_award_issued_under_the_old_key_is_still_accepted` runs it across a
/// re-point; here the node's side of the claim is pinned: the engine verifies *only* signatures, and a hash is not one.
#[test]
fn a_checkpoint_link_is_not_something_the_signature_check_accepts_or_needs() {
    let (a, b) = (fresh_key(), fresh_key());
    let e = engine_with(&a, &b);
    let link = [0x5Au8; 32];
    assert!(!e.verify_city_sig(0, &link, &link), "a 32-byte link is not a signature");
    assert!(!e.verify_city_sig(0, &link, &[link, link].concat()), "nor is a doubled one");
}

/// The signature does not carry the award with it: the same key signing two different awards gives two signatures, and
/// each verifies only its own (the replay of one under the other is refused, byte for byte).
#[test]
fn a_signature_over_one_award_is_not_valid_for_another_award_of_the_same_city() {
    let (a, b) = (fresh_key(), fresh_key());
    let e = engine_with(&a, &b);
    let small = award_bytes(0, 6_000, [1; 32], 6);
    let large = award_bytes(0, 60_000, [1; 32], 6);
    let sig_small = a.sign(&small).to_bytes();
    assert!(e.verify_city_sig(0, &small, &sig_small));
    assert!(!e.verify_city_sig(0, &large, &sig_small), "copying a signature onto a larger award does not match");
}

/// Strictness is real: a signature that plain Ed25519 verification accepts and `verify_strict` refuses. The key is the identity
/// (a small-order point, `y = 1`) with `R` = identity and `S` = 0, which satisfies `[S]B = R + [k]A` for every message. It is
/// forced into the table past `from_keys`' own refusal of such keys, so what is under test is the signature check alone.
#[test]
fn a_small_order_key_signature_that_plain_verification_accepts_is_refused_by_verify_city_sig() {
    use ed25519_dalek::{Signature as DalekSig, Verifier, VerifyingKey as DalekKey};
    let mut identity = [0u8; 32];
    identity[0] = 1;
    let mut sig = [0u8; 64];
    sig[0] = 1; // R = identity, S = 0
    let msg = award_bytes(3, 100, [2; 32], 6);
    let plain = DalekKey::from_bytes(&identity).unwrap().verify(&msg, &DalekSig::from_slice(&sig).unwrap());
    assert!(plain.is_ok(), "premise: plain verification accepts this forgery");
    let mut keys: Vec<CityPublicKey> = CityKeySet::frozen().unwrap().iter().copied().collect();
    keys[3][..32].copy_from_slice(&identity);
    let mut e = CityKeys::in_memory();
    e.keys = Some(Arc::new(CityKeySet { table: CityKeyTable::new(keys).unwrap() }));
    // The Ed25519 half is forged and the SLH-DSA half is zeros: the Ed25519 half is checked first and is what refuses (Story 23.3).
    assert!(!e.verify_city_sig(3, &msg, &hybrid_wire(&sig)), "verify_strict refuses the small-order key");
    assert!(!Ed25519Strict::verify(&identity, &msg, &sig));
}

/// The off-roster guard, observed at the node: city 28,414 is refused even for a signature that verifies under the placeholder
/// key an off-roster lookup uses (the all-zero key, a small-order point). Strictness already refuses that key, so the guard
/// itself cannot be observed through this scheme; it is `phase1_math`'s, which the node calls (NFR4), and the model test with
/// an accept-everything scheme is where it is observed. This pins that the node's verdict is the model's.
#[test]
fn an_off_roster_city_is_refused_by_the_engine_for_the_placeholder_keys_own_forgery() {
    use ed25519_dalek::{Signature as DalekSig, Verifier, VerifyingKey as DalekKey};
    let (a, b) = (fresh_key(), fresh_key());
    let e = engine_with(&a, &b);
    let mut sig = [0u8; 64];
    sig[0] = 1; // R = identity, S = 0: valid under a small-order key for a quarter of all messages
    let placeholder = DalekKey::from_bytes(&[0u8; 32]).unwrap();
    let msg = (0..64u32)
        .map(|expiry| award_bytes(28_414, 1, [0; 32], expiry))
        .find(|m| placeholder.verify(m, &DalekSig::from_slice(&sig).unwrap()).is_ok())
        .expect("premise: plain verification under the placeholder key accepts this forgery for some message");
    for city in [28_414, u32::MAX] {
        assert!(!e.verify_city_sig(city, &msg, &hybrid_wire(&sig)), "city {city}");
        assert_eq!(
            e.verify_city_sig(city, &msg, &sig),
            e.set().unwrap().table.verify_city_sig::<HybridStrict>(city, &msg, &hybrid_wire(&sig)),
            "the node's verdict is the model's"
        );
    }
}

// ============================================================================================================================
// Story 9.3 (D-129): the LocalNet-only key set, chosen at runtime by network

/// ⛔ **Fails by name if the TestNet or MainNet key set changes** (D-129 §2): the placeholder file's hash is pinned here as a
/// literal, independent of `CITY_KEYS_SHA256`, and both networks resolve to exactly that set.
#[test]
fn the_testnet_and_mainnet_key_set_is_unchanged() {
    // Story 1.24 (D-808's 28,414 cities; deliberately re-pinned): it was 039d1c2493dbde73d9782ecee9cba27c5d0c48f3efa6774fb35253a3fda466e9.
    // Story 23.3 (D-844, deliberately re-pinned again: the placeholder keys are hybrid, 64 bytes each): it was cf18f43b2af893dff447c6974a6a425f45663e19fa2f585b0080ba062283d334.
    const PINNED: &str = "80f0f51fae867b89697ba9e8bfc48b7a267a9c77d7320fa61025008690c4ace5";
    assert_eq!(CITY_KEYS_SHA256, PINNED);
    assert_eq!(hex::encode(Sha256::digest(CITY_KEYS_BIN)), PINNED);
    for network in [Network::TestNet, Network::MainNet] {
        assert_eq!(expected_sha256(network), PINNED, "{network}");
        assert_eq!(CityKeySet::frozen_for(network).unwrap().encode(), CITY_KEYS_BIN, "{network}");
    }
}

/// The LocalNet file is what its sha256 says, parses as a valid set, and is a different set from the placeholder.
#[test]
fn the_localnet_set_is_pinned_distinct_and_localnet_only() {
    const SHA: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../Resources/city-signing-keys-localnet.bin.sha256"
    ));
    assert_eq!(SHA.split_whitespace().next().unwrap(), CITY_KEYS_LOCALNET_SHA256);
    assert_eq!(hex::encode(Sha256::digest(CITY_KEYS_LOCALNET_BIN)), CITY_KEYS_LOCALNET_SHA256);
    let local = CityKeySet::frozen_for(Network::LocalNet).unwrap();
    assert_eq!(local.len(), ROSTER_LEN);
    assert_ne!(local.encode(), CityKeySet::frozen().unwrap().encode());
    assert_eq!(expected_sha256(Network::LocalNet), CITY_KEYS_LOCALNET_SHA256);
}

/// The published secret signs: the secrets of city `i` (`localnet_city_secret`: the Ed25519 seed `sha256(tag || i LE)` and the SLH-DSA seed material of
/// Story 23.3) make a hybrid signature that verifies under the LocalNet set and under no other network's set.
#[test]
fn a_localnet_award_signature_verifies_on_localnet_and_nowhere_else() {
    let msg: [u8; 32] = Sha256::digest(b"an award digest").into();
    let city = 7u32;
    let secret = localnet_city_secret(city);
    let sig = secret.sign(&msg);
    for (network, accepted) in [(Network::LocalNet, true), (Network::TestNet, false), (Network::MainNet, false)] {
        let mut e = CityKeys::from_store(Box::new(MemKvStore::new()), network).unwrap();
        e.write_genesis_keys().unwrap();
        assert_eq!(e.verify_city_sig(city, &msg, &sig), accepted, "{network}");
        assert_eq!(e.key(city).unwrap() == &secret.public(), accepted, "{network}");
    }
}

/// Every one of the 28,414 LocalNet keys has the Ed25519 half of its published seed, and a sample of them (every 281st city, the first and the last: 103
/// cities) has the SLH-DSA half of its published seed material too, not only the cities the other tests sample: a file regenerated by another rule (with its
/// sha256 updated) would leave some city's secret unpublished and fails here. ⚠️ Story 23.3: all 28,414 SLH-DSA halves are NOT generated here (one key
/// generation is about 80 ms, 38 minutes for the table on one core); `Resources/build_localnet_city_keys.py --verify --full` regenerates the whole table in
/// parallel (about 5 minutes on 8 threads) and `Resources/verify.sh` runs it.
#[test]
fn every_localnet_city_key_is_the_public_half_of_its_published_seed() {
    let set = CityKeySet::frozen_for(Network::LocalNet).unwrap();
    assert_eq!(set.iter().count(), ROSTER_LEN);
    for (i, key) in set.iter().enumerate() {
        let seed: [u8; 32] = Sha256::new()
            .chain_update(b"AGC/v1/localnet-city-key")
            .chain_update(u32::try_from(i).unwrap().to_le_bytes())
            .finalize()
            .into();
        assert_eq!(&key[..32], &SigningKey::from_bytes(&seed).verifying_key().to_bytes(), "city {i}: the Ed25519 half");
        if i % 281 == 0 || i == ROSTER_LEN - 1 {
            assert_eq!(key, &localnet_city_secret(u32::try_from(i).unwrap()).public(), "city {i}: the whole hybrid key");
        }
    }
}

/// A store written for one network is refused by an engine of the other: no LocalNet table can stand in a TestNet store.
#[test]
fn a_store_written_for_localnet_is_refused_on_testnet() {
    let mut local = CityKeys::from_store(Box::new(MemKvStore::new()), Network::LocalNet).unwrap();
    local.write_genesis_keys().unwrap();
    let mut stored = MemKvStore::new();
    stored.put(&KEYS_KEY, &local.set().unwrap().encode()).unwrap();
    stored.put(&KEYS_HASH_KEY, &hex::decode(CITY_KEYS_LOCALNET_SHA256).unwrap()).unwrap();
    assert!(CityKeys::from_store(Box::new(stored.clone()), Network::LocalNet).is_ok());
    for network in [Network::TestNet, Network::MainNet] {
        assert!(matches!(
            CityKeys::from_store(Box::new(stored.clone()), network),
            Err(CityKeyStoreError::StoredMismatch(_))
        ));
    }
}

// ---- Story 16.24 (the room's Q1): the PRE-REWIND check defers, and never refuses a valid branch ------------------------------------

/// ⭐ `could_have_signed` refuses only what no history could make valid: a bad signature on a city of the genesis roster with no record and no batch of the
/// branch naming it. It DEFERS (answers `true`) for a city a batch of the branch re-keys, for a city with a record in the store, for EVERY city when the
/// branch carries a term seal or chunk, and for a city past the genesis roster (a branch may add that id with another key).
#[test]
fn story_16_24_could_have_signed_defers_whenever_the_store_cannot_know_the_key_on_the_branch() {
    let (a, b) = (fresh_key(), fresh_key());
    let e = engine_with(&a, &b);
    let msg = award_bytes(0, 100, [1; 32], 6);
    let forged = b.sign(&msg).to_bytes();
    let honest = a.sign(&msg).to_bytes();
    let none = HashSet::new();
    assert_eq!(e.could_have_signed(0, &msg, &honest, &none, false).unwrap(), true, "the base key's signature passes");
    assert_eq!(e.could_have_signed(0, &msg, &forged, &none, false).unwrap(), false, "a stranger's signature on a never re-keyed city is refused early");
    let named: HashSet<u32> = [0u32].into_iter().collect();
    assert_eq!(e.could_have_signed(0, &msg, &forged, &named, false).unwrap(), true, "a batch of the branch names the city: deferred, the apply judges it");
    assert_eq!(e.could_have_signed(0, &msg, &forged, &none, true).unwrap(), true, "a term seal or chunk in the branch: deferred for every city");
    assert_eq!(e.could_have_signed(1, &msg, &forged, &none, true).unwrap(), true);
    let added = u32::try_from(CITY_COUNT).unwrap() + 3;
    assert_eq!(e.could_have_signed(added, &msg, &forged, &none, false).unwrap(), true, "a city past the genesis roster: a branch may add that id with another key");
    // The exact check still refuses what it must: `try_verify_city_sig_at` is untouched by the deferral.
    assert!(!e.try_verify_city_sig_at(0, 0, &msg, &forged).unwrap());
}

/// **Story 23.3 (D-844, spec T2): the key tables are 64-byte rows and their pins hold.** Both tables are `28,414 × 64` bytes, each hashes to its constant, its
/// `.sha256` file and the genesis manifest's line; the key and signature widths are the hybrid ones; the placeholder table's SLH-DSA half is the public label
/// derivation; a table whose width is wrong (the old 32-byte rows, a short or a long row) is refused.
#[test]
fn story_23_3_the_city_key_tables_are_64_byte_rows_and_their_pins_hold() {
    const PLACEHOLDER_FILE: &str = SHA_FILE;
    const LOCALNET_FILE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../Resources/city-signing-keys-localnet.bin.sha256"));
    assert_eq!((CITY_KEY_BYTES, CITY_SIGNATURE_BYTES), (64, 7_920));
    assert_eq!((K1_KEY_BYTES, K1_SIGNATURE_BYTES), (32, 64), "k1's widths stay: they are the Ed25519 half of a hybrid key, and k1 and the first sync are not hybrid");
    for (what, bin, constant, file, network) in [
        ("placeholder", CITY_KEYS_BIN, CITY_KEYS_SHA256, PLACEHOLDER_FILE, Network::MainNet),
        ("localnet", CITY_KEYS_LOCALNET_BIN, CITY_KEYS_LOCALNET_SHA256, LOCALNET_FILE, Network::LocalNet),
    ] {
        assert_eq!(bin.len(), 1_818_496, "{what}: 28,414 rows of 64 bytes");
        assert_eq!(bin.len(), CITY_COUNT * CITY_KEY_BYTES, "{what}");
        let found = hex::encode(Sha256::digest(bin));
        assert_eq!(found, constant, "{what}: the bytes hash to the constant");
        assert_eq!(file.split_whitespace().next().unwrap(), constant, "{what}: the .sha256 file is the constant");
        assert_eq!(expected_sha256(network), constant, "{what}");
        let manifest = crate::blocks::genesis_manifest::Inputs::for_network(network);
        assert_eq!(manifest.get("artifact.city_keys.sha256"), Some(constant), "{what}: the genesis manifest carries the same hash");
        assert_eq!(manifest.get("constant.CITY_KEY_BYTES"), Some("64"));
        assert_eq!(manifest.get("constant.CITY_SIGNATURE_BYTES"), Some("7920"));
        // A whole number of rows is required, and each row must be 64 bytes: the old 32-byte table is no genesis.
        assert!(matches!(CityKeySet::parse(&bin[..bin.len() - 1]), Err(CityKeyStoreError::Malformed(_))), "{what}: a short last row");
        let mut long = bin.to_vec();
        long.extend_from_slice(&[7u8; 1]);
        assert!(matches!(CityKeySet::parse(&long), Err(CityKeyStoreError::Malformed(_))), "{what}: a stray byte");
        let thirty_two: Vec<u8> = bin.chunks_exact(CITY_KEY_BYTES).flat_map(|r| r[..32].to_vec()).collect();
        assert_eq!(thirty_two.len(), CITY_COUNT * 32);
        assert!(CityKeySet::parse(&thirty_two).is_err(), "{what}: the Ed25519-only 32-byte table is not a genesis");
        assert!(matches!(CityKeySet::verify_and_parse_against(&thirty_two, constant), Err(CityKeyStoreError::HashMismatch { .. })), "{what}");
    }
    // The placeholder's SLH-DSA half of row i is SHA-256("AGC/v1/placeholder-city-slh" || i LE): a published label, no key nobody holds.
    let set = CityKeySet::frozen().unwrap();
    for (i, key) in set.iter().enumerate() {
        let want: [u8; 32] = Sha256::new().chain_update(b"AGC/v1/placeholder-city-slh").chain_update((i as u32).to_le_bytes()).finalize().into();
        assert_eq!(key[32..], want, "row {i}");
    }
    // A stored table whose width is wrong is refused at open, never read as keys.
    let mut stored = MemKvStore::new();
    stored.put(&KEYS_KEY, &set.encode()[..CITY_COUNT * 32]).unwrap();
    stored.put(&KEYS_HASH_KEY, &hex::decode(CITY_KEYS_SHA256).unwrap()).unwrap();
    assert!(matches!(CityKeys::from_store(Box::new(stored), Network::TestNet), Err(CityKeyStoreError::StoredMismatch(_))));
}

/// **Story 23.3 (D-844 item 3, spec T2): each half of a city key is distinct across the table** (the placeholder and the LocalNet table), and the set
/// constructor refuses a shared Ed25519 half and a shared SLH-DSA half separately, and a key that is not usable (`mechanisms.md` §1.5, DW-1581).
#[test]
fn story_23_3_each_half_of_a_city_key_is_distinct_across_the_table() {
    for (what, set) in [("placeholder", CityKeySet::frozen().unwrap()), ("localnet", CityKeySet::localnet().unwrap())] {
        let ed: HashSet<[u8; 32]> = set.iter().map(|k| k[..32].try_into().unwrap()).collect();
        let slh: HashSet<[u8; 32]> = set.iter().map(|k| k[32..].try_into().unwrap()).collect();
        assert_eq!((ed.len(), slh.len()), (28_414, 28_414), "{what}: 28,414 distinct Ed25519 halves and 28,414 distinct SLH-DSA halves");
        // No SLH half is an Ed25519 half of any key either (the halves of a key differ, and no key's half is another's other half).
        assert!(ed.is_disjoint(&slh), "{what}: no Ed25519 half equals any SLH-DSA half");
    }
    let frozen: Vec<CityPublicKey> = CityKeySet::frozen().unwrap().iter().copied().collect();
    // A shared Ed25519 half (another key's SLH half kept): refused as not a genesis.
    let mut shared_ed = frozen.clone();
    let ed3: [u8; 32] = frozen[3][..32].try_into().unwrap();
    shared_ed[7][..32].copy_from_slice(&ed3);
    assert!(matches!(CityKeySet::from_keys(shared_ed), Err(CityKeyStoreError::NotAGenesis(_))), "a shared Ed25519 half");
    // A shared SLH-DSA half (the Ed25519 half kept distinct): refused too, by the same name but a different cause.
    let mut shared_slh = frozen.clone();
    let slh3: [u8; 32] = frozen[3][32..].try_into().unwrap();
    shared_slh[7][32..].copy_from_slice(&slh3);
    assert!(matches!(CityKeySet::from_keys(shared_slh), Err(CityKeyStoreError::NotAGenesis(_))), "a shared SLH-DSA half");
    // The unmodified table still builds, so the two refusals above are the shared halves and nothing else.
    assert!(CityKeySet::from_keys(frozen.clone()).is_ok());
    // An unusable key: an all-zero SLH-DSA half, equal halves, an Ed25519 half that is no point.
    let mut zero_slh = frozen.clone();
    zero_slh[11][32..].copy_from_slice(&[0u8; 32]);
    assert!(matches!(CityKeySet::from_keys(zero_slh), Err(CityKeyStoreError::BadKey { city: 11, .. })), "an all-zero SLH-DSA half (DW-1581)");
    let mut equal = frozen.clone();
    let half: [u8; 32] = equal[13][..32].try_into().unwrap();
    equal[13][32..].copy_from_slice(&half);
    assert!(matches!(CityKeySet::from_keys(equal), Err(CityKeyStoreError::BadKey { city: 13, .. })), "equal halves");
    let mut no_point = frozen;
    no_point[17][..32].copy_from_slice(&[0x02; 32]);
    assert!(matches!(CityKeySet::from_keys(no_point), Err(CityKeyStoreError::BadKey { city: 17, .. })), "no Ed25519 point");
    assert!(usable_city_key(&[0u8; 64]).is_err() && usable_city_key(&CityKeySet::frozen().unwrap().get(0).copied().unwrap()).is_ok());
}

/// **Story 23.7 (D-844): no Ed25519-only width constant remains on an authority path.** Every authority key and signature is hybrid, so the old `KEY_BYTES`
/// (32) and `SIGNATURE_BYTES` (64) are deleted; the one Ed25519-only key left is `k1`'s, whose widths carry its name. Over every library source of
/// `tari_core`, of the node and of the consensus constants this fails when (1) either deleted name comes back, defined or used; (2) a new constant is made
/// from the Ed25519 half's width, other than `k1`'s two and the Foundation's compiled-in Ed25519 halves; (3) a key or signature width is written as a bare
/// 32 or 64; (4) `k1`'s widths are named off `k1`'s path.
#[test]
fn story_23_7_no_ed25519_only_width_constant_remains_on_an_authority_path() {
    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("a source directory") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if path.is_dir() {
                if name != "tests" {
                    sources(&path, out);
                }
            } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
                out.push(path);
            }
        }
    }
    let core = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = Vec::new();
    for (label, root) in [
        ("core", core.join("src")),
        ("agc_node", core.join("../../applications/agc_node/src")),
        ("consensus", core.join("../transaction_components/src/consensus")),
    ] {
        let mut found = Vec::new();
        sources(&root, &mut found);
        for path in found {
            let relative = path.strip_prefix(&root).expect("under its root").to_str().expect("a UTF-8 path").replace('\\', "/");
            files.push((format!("{label}/{relative}"), path));
        }
    }
    assert!(files.len() > 100, "the walk read the sources");

    // `k1`'s two widths, and the compiled-in Ed25519 HALVES the Foundation's hybrid key is assembled from.
    const FROM_THE_HALF: [&str; 4] = ["K1_KEY_BYTES", "K1_SIGNATURE_BYTES", "FOUNDATION_GENESIS_SIGNER_KEY", "FOUNDATION_GENESIS_SIGNER_KEY_TESTNET"];
    // `k1`'s path: the definition, the first sync's item and its judgement, and the two lists that carry the widths into the genesis.
    const K1_PATH: [&str; 5] = [
        "agc_node/consensus_register.rs",
        "core/blocks/agc_block/items.rs",
        "core/blocks/genesis_manifest.rs",
        "core/chain_storage/awards.rs",
        "core/chain_storage/city_keys.rs",
    ];
    let is_word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let (mut problems, mut named_k1) = (Vec::new(), std::collections::BTreeSet::new());
    for (name, path) in &files {
        let text = std::fs::read_to_string(path).expect("a source file");
        // Comments out (a trailing one too), then the library part: up to the file's inline test module.
        let uncommented: String = text.lines().map(|l| l.split("//").next().unwrap_or_default()).collect::<Vec<_>>().join("\n");
        let mut code = uncommented.as_str();
        for cut in ["#[cfg(test)]\nmod test {", "mod tests {"] {
            code = code.split(cut).next().unwrap_or_default();
        }
        let words: std::collections::BTreeSet<&str> = code.split(|c: char| !is_word(c)).collect();
        for deleted in ["KEY_BYTES", "SIGNATURE_BYTES"] {
            if words.contains(deleted) {
                problems.push(format!("{name} names `{deleted}`, the deleted Ed25519-only width"));
            }
        }
        if words.contains("K1_KEY_BYTES") || words.contains("K1_SIGNATURE_BYTES") {
            named_k1.insert(name.as_str());
        }
        // Every `const` item (not a const generic: only a visibility may stand before it on its line), to its `;`: its name, and what it is made of.
        for (at, _) in code.match_indices("const ") {
            let before = code[..at].rsplit('\n').next().unwrap_or_default().trim();
            if !["", "pub", "pub(crate)", "pub(super)"].contains(&before) && !before.starts_with("pub(in ") {
                continue;
            }
            let statement = &code[at + "const ".len()..];
            let constant: String = statement.chars().take_while(|c| is_word(*c)).collect();
            if constant.is_empty() || !statement[constant.len()..].trim_start().starts_with(':') {
                continue;
            }
            // Past a `;` inside an array type (`[u8; 32]`) to the one that ends the statement.
            let mut depth = 0i32;
            let end = statement
                .find(|c| {
                    match c {
                        '[' | '(' | '{' => depth += 1,
                        ']' | ')' | '}' => depth -= 1,
                        _ => {},
                    }
                    depth <= 0 && c == ';'
                })
                .unwrap_or(statement.len());
            let body = &statement[constant.len()..end];
            let from_the_half = body.contains("HYBRID_ED25519_KEY_BYTES") || body.contains("HYBRID_ED25519_SIGNATURE_BYTES");
            if from_the_half && !FROM_THE_HALF.contains(&constant.as_str()) {
                problems.push(format!("{name}: `{constant}` is made from the width of the Ed25519 half"));
            }
            // A typed literal (`32usize`, `32_usize`) is the same bare width.
            let value = body.rsplit('=').next().unwrap_or_default().trim().trim_end_matches("usize").trim_end_matches('_');
            if (constant.contains("KEY") || constant.contains("SIG")) && (value == "32" || value == "64") {
                problems.push(format!("{name}: `{constant}` writes a key or signature width as a bare {value}"));
            }
        }
    }
    for name in &named_k1 {
        if !K1_PATH.contains(name) {
            problems.push(format!("{name} names a width of `k1`'s off `k1`'s path"));
        }
    }
    for listed in K1_PATH {
        assert!(named_k1.contains(listed), "{listed} no longer names `k1`'s widths: move the list with it");
    }
    assert!(problems.is_empty(), "an Ed25519-only width is back on an authority path:\n{}", problems.join("\n"));
}

// ============================================================================================================================
// Story 6.7a (D-921 (c)): TestNet reads its own table file, which is a byte copy of MainNet's, and no manifest moves

/// **G2, G3 and the manifest half of G1.** The two embedded tables are the placeholder: each hashes to the one literal the committed `.sha256` files, the
/// constants and `expected_sha256` say, they are equal byte for byte, each network reads its own, and every network's `artifact.city_keys.*` lines and the
/// `MANIFEST.sha256` lines are pinned as literals taken at the parent commit: if the split moved a manifest, this fails by name and is not re-pinned
/// (the story's stop rule).
#[test]
fn story_6_7a_testnet_and_mainnet_tables_are_the_placeholder_and_the_manifest_does_not_move() {
    const PLACEHOLDER: &str = "80f0f51fae867b89697ba9e8bfc48b7a267a9c77d7320fa61025008690c4ace5";
    const TESTNET_FILE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../Resources/city-signing-keys-testnet.bin.sha256"));
    const MANIFEST_SHA: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../genesis/MANIFEST.sha256"));
    assert_eq!((CITY_KEYS_SHA256, CITY_KEYS_TESTNET_SHA256), (PLACEHOLDER, PLACEHOLDER), "both hashes are the one literal");
    assert_eq!(TESTNET_FILE.split_whitespace().next().unwrap(), PLACEHOLDER, "the TestNet .sha256 file");
    assert_eq!(TESTNET_FILE.split_whitespace().nth(1), Some("city-signing-keys-testnet.bin"), "the TestNet .sha256 file names its own table");
    assert_eq!(SHA_FILE.split_whitespace().next().unwrap(), PLACEHOLDER, "the MainNet .sha256 file");
    for (what, bin) in [("MainNet", CITY_KEYS_BIN), ("TestNet", CITY_KEYS_TESTNET_BIN)] {
        assert_eq!(bin.len(), 1_818_496, "{what}");
        assert_eq!(hex::encode(Sha256::digest(bin)), PLACEHOLDER, "{what}");
    }
    assert_eq!(CITY_KEYS_BIN, CITY_KEYS_TESTNET_BIN, "TestNet's table is a byte copy of MainNet's");
    assert_eq!(CityKeySet::testnet().unwrap().encode(), CITY_KEYS_TESTNET_BIN);
    assert_eq!(CityKeySet::frozen().unwrap().encode(), CITY_KEYS_BIN);
    assert_eq!(CityKeySet::frozen_for(Network::TestNet).unwrap().encode(), CITY_KEYS_TESTNET_BIN);
    assert_eq!(CityKeySet::frozen_for(Network::MainNet).unwrap().encode(), CITY_KEYS_BIN);
    assert_ne!(CityKeySet::frozen_for(Network::LocalNet).unwrap().encode(), CITY_KEYS_TESTNET_BIN, "LocalNet keeps its own");
    assert_eq!(expected_sha256(Network::TestNet), CITY_KEYS_TESTNET_SHA256);
    assert_eq!(expected_sha256(Network::MainNet), CITY_KEYS_SHA256);
    // A TestNet engine refuses any bytes but the TestNet file's: a store written with another table is refused, never opened.
    let mut other = CityKeySet::frozen_for(Network::TestNet).unwrap().encode();
    other[0] ^= 1;
    let mut stored = MemKvStore::new();
    stored.put(&KEYS_KEY, &other).unwrap();
    stored.put(&KEYS_HASH_KEY, &hex::decode(CITY_KEYS_TESTNET_SHA256).unwrap()).unwrap();
    assert!(matches!(CityKeys::from_store(Box::new(stored), Network::TestNet), Err(CityKeyStoreError::StoredMismatch(_))));
    assert!(matches!(CityKeySet::verify_and_parse_against(&other, CITY_KEYS_TESTNET_SHA256), Err(CityKeyStoreError::HashMismatch { .. })));

    // The manifest lines, as they were at the parent commit (9a1d90f4), pinned as literals.
    const PLACEHOLDER_STATUS: &str = "PLACEHOLDER (secret keys held by nobody; replaced before a real genesis)";
    for network in [Network::MainNet, Network::TestNet] {
        let manifest = crate::blocks::genesis_manifest::Inputs::for_network(network);
        assert_eq!(manifest.get("artifact.city_keys.sha256"), Some(PLACEHOLDER), "{network}");
        assert_eq!(manifest.get("artifact.city_keys.status"), Some(PLACEHOLDER_STATUS), "{network}");
    }
    let local = crate::blocks::genesis_manifest::Inputs::for_network(Network::LocalNet);
    assert_eq!(local.get("artifact.city_keys.sha256"), Some("f2af949c1e405067d3f2f6d37a96a2383b3128ee858465be5c98763813951db5"));
    assert_eq!(local.get("artifact.city_keys.status"), Some("PUBLISHED-WORTHLESS (secrets published on purpose, LocalNet only; D-129)"));
    // `MANIFEST.sha256` as at the parent: the digest of each generated file, none of which this story may move.
    for (line, want) in [
        ("MANIFEST.mainnet.inputs", "29366a49a200ff5ed87afae1f679d7ceda1ce6af9872b0f58337cfb715520635"),
        ("MANIFEST.testnet.inputs", "4b2c47e0b2158877d1514917d60cf1dd4d73d45c421a87c4199d79c570b74904"),
        ("MANIFEST.localnet.inputs", "7858e69a806f1f82d8621220ccacedca7c46abc79feaf3d5d799fa882acd3c4a"),
        ("MANIFEST.derived", "de1fafed8f93cf6fa31e0fc0d96ec70bef47dda779268bffc2d0a393dc8f7788"),
    ] {
        let found = MANIFEST_SHA.lines().find(|l| l.ends_with(line)).unwrap_or_else(|| panic!("MANIFEST.sha256 has no line for {line}"));
        assert_eq!(found.split_whitespace().next(), Some(want), "{line} moved: the table split moves no genesis (D-921 (c)); this is a finding, not something to re-pin");
    }
}

/// **Story 6.7a, the table parser (the one decoder this story's tool hands a table to).** The control parses; a table of 28,413 or of 28,415 rows, an empty
/// one, a short last row and a stray byte, a repeated Ed25519 half, a repeated SLH-DSA half and an all-zero SLH-DSA half are each refused, each by its own
/// name (the wrong count and the repeats are `NotAGenesis`, a width fault `Malformed`, an unusable row `BadKey`), and a repeat names the second city.
#[test]
fn story_6_7a_the_table_parser_refuses_a_table_of_the_wrong_length_and_a_repeated_half() {
    let rows: Vec<CityPublicKey> = CityKeySet::testnet().unwrap().iter().copied().collect();
    assert_eq!(rows.len(), CITY_COUNT);
    let table = |rows: &[CityPublicKey]| rows.concat();
    assert!(CityKeySet::parse(&table(&rows)).is_ok(), "the control: the TestNet table parses");

    let text = |e: CityKeyStoreError| e.to_string();
    for (what, short) in [("28,413 rows", rows[..CITY_COUNT - 1].to_vec()), ("no row", Vec::new()), ("one row", rows[..1].to_vec())] {
        let e = CityKeySet::parse(&table(&short)).unwrap_err();
        assert!(matches!(e, CityKeyStoreError::NotAGenesis(_)) && text(e).contains("WrongCount"), "{what}");
    }
    let mut long = rows.clone();
    long.push(fresh_key().verifying_key().to_bytes());
    let e = CityKeySet::parse(&table(&long)).unwrap_err();
    assert!(matches!(e, CityKeyStoreError::NotAGenesis(_)) && text(e).contains("WrongCount"), "28,415 rows");
    let whole = table(&rows);
    assert!(matches!(CityKeySet::parse(&whole[..whole.len() - 1]), Err(CityKeyStoreError::Malformed(_))), "a short last row");
    let mut stray = whole.clone();
    stray.push(0);
    assert!(matches!(CityKeySet::parse(&stray), Err(CityKeyStoreError::Malformed(_))), "a stray byte");

    let mut repeated_ed = rows.clone();
    let first_ed: [u8; 32] = rows[4][..32].try_into().unwrap();
    repeated_ed[5][..32].copy_from_slice(&first_ed);
    let e = CityKeySet::parse(&table(&repeated_ed)).unwrap_err();
    assert!(matches!(e, CityKeyStoreError::NotAGenesis(_)) && text(e).contains("city: 5"), "a repeated Ed25519 half names city 5");
    let mut repeated_slh = rows.clone();
    let first_slh: [u8; 32] = rows[8][32..].try_into().unwrap();
    repeated_slh[9][32..].copy_from_slice(&first_slh);
    let e = CityKeySet::parse(&table(&repeated_slh)).unwrap_err();
    assert!(matches!(e, CityKeyStoreError::NotAGenesis(_)) && text(e).contains("city: 9"), "a repeated SLH-DSA half names city 9");
    let mut zero = rows.clone();
    zero[7][32..].fill(0);
    let e = CityKeySet::parse(&table(&zero)).unwrap_err();
    assert!(matches!(e, CityKeyStoreError::BadKey { city: 7, why } if why.contains("all zero")), "an all-zero SLH-DSA half names city 7");
}
