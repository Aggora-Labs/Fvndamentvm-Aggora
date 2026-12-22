// Story 16.24 (D-812, D-814): the city re-key batch at the ACCOUNT level: the wire, the two digests (`docs/mechanisms.md` §11 T32 and T33, recomputed by an
// independent Python snippet), every form row (with the signature verifications COUNTED), every state row by name, the two signature halves and the
// two-roles rule, key distinctness and retirement, the window, the fee, the rewind row for row, and the reserved keys of a later addition.
//   cd node && cargo test --release -p tari_core --lib foundation::rekey -- --test-threads=1
use std::sync::{Arc, Mutex};

use phase1_math::{BLOCKS_PER_EPOCH, CITY_COUNT, COIN, REKEY_BATCH_MAX_ENTRIES};

use super::*;
use crate::{
    chain_storage::{
        authority_sig::{test_keys::TestKey, HybridSecret},
        city_counters::Roster,
        foundation::{
            signature_verify_calls,
            term::{check_block_form, TermItem},
            FoundationPaymentError as E,
            BALANCE_KEY,
            SETTLED_KEY,
            SIGNERS_KEY,
        },
        kv::{KvStore, MemKvStore, StoreError},
    },
    consensus::checkpoints::TestFounderSetGuard,
};

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<MemKvStore>>, Arc<std::sync::atomic::AtomicU64>);

impl KvStore for Shared {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.0.lock().unwrap().get(key)
    }

    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.0.lock().unwrap().put(key, value)
    }

    fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
        self.0.lock().unwrap().delete(key)
    }

    fn seek_prefix(&self, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        self.1.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        self.0.lock().unwrap().seek_prefix(prefix, from)
    }
}

impl Shared {
    /// How many `get` and `seek_prefix` calls the store has served (the junk-batch cost test counts them).
    fn reads(&self) -> u64 {
        self.1.load(std::sync::atomic::Ordering::Relaxed)
    }

    fn rows(&self) -> String {
        format!("{:?}", self.0.lock().unwrap())
    }
}

const FSEED: [u8; 32] = [7; 32];
const CSEED: [u8; 32] = [9; 32];

/// The Foundation's hybrid secrets (Story 23.4): their Ed25519 seed is `FSEED`.
fn fsecret() -> HybridSecret {
    TestKey::from_bytes(&FSEED).0
}

/// The founder's hybrid secrets (Story 23.5): their Ed25519 seed is `CSEED`.
fn csecret() -> HybridSecret {
    TestKey::from_bytes(&CSEED).0
}

fn fset() -> FoundationSignerSet {
    FoundationSignerSet::new(vec![fsecret().public()], 1).unwrap()
}

/// A throwaway city key, hybrid (Story 23.3): both halves derived from the one-byte seed.
fn public(seed: u8) -> phase1_math::CityPublicKey {
    TestKey::from_bytes(&[seed; 32]).verifying_key().to_bytes()
}

/// The two 32-byte halves of a hybrid key: what the re-key rows and the reserved set are keyed by (Story 23.3, per-half distinctness).
fn halves(k: &phase1_math::CityPublicKey) -> ([u8; 32], [u8; 32]) {
    let (ed, slh) = phase1_math::key_halves(k);
    (*ed, *slh)
}

fn height_in(epoch: u32) -> u64 {
    u64::from(epoch) * BLOCKS_PER_EPOCH + 1
}

fn rate(city: u32) -> Option<u128> {
    Roster::frozen().expect("the frozen roster").get(city).map(|r| r.genesis_rate())
}

fn live(city: u32, _epoch: u32) -> Result<CityStanding, String> {
    Ok(if (city as usize) < CITY_COUNT { CityStanding::Live } else { CityStanding::NotOnRoster })
}

struct Rig {
    account: FoundationAccount,
    store: Shared,
    applied: u64,
    last_height: u64,
    _founder: TestFounderSetGuard,
}

impl Rig {
    fn with(balance: u128, founder: Vec<phase1_math::CityPublicKey>) -> Self {
        let set = fset();
        let mut store = Shared::default();
        store.put(&SIGNERS_KEY, &set.encode()).unwrap();
        store.put(&BALANCE_KEY, &balance.to_be_bytes()).unwrap();
        store.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
        let account = FoundationAccount::load(Box::new(store.clone()), &set).unwrap();
        Rig { account, store, applied: 0, last_height: 0, _founder: TestFounderSetGuard::install(founder, 1) }
    }

    fn new() -> Self {
        Self::with(1_000_000 * COIN, vec![csecret().public()])
    }

    fn genesis(&self) -> [u8; 32] {
        *self.account.chain_genesis()
    }

    /// A batch of `(city, key seed, revision)` entries signed by BOTH halves with the rig's two keys.
    fn batch(&self, entries: &[(u32, u8, u32)], not_after: u32) -> CityRekeyBatch {
        let mut b = CityRekeyBatch {
            not_after_epoch: not_after,
            reason_code: 3,
            reason_text: b"key lost".to_vec(),
            entries: entries.iter().map(|(city, seed, revision)| RekeyEntry { city: *city, new_key: public(*seed), revision: *revision }).collect(),
            foundation_signatures: Vec::new(),
            founder_signatures: Vec::new(),
        };
        b.sign_foundation_as(&self.genesis(), 0, &fsecret());
        b.sign_founder_as(&self.genesis(), 0, &csecret());
        b
    }

    fn apply(&mut self, epoch: u32, items: &[TermItem]) -> Result<u128, FoundationStoreError> {
        let height = height_in(epoch) + self.applied;
        let r = self.account.apply_term_items_with(height, items, &rate, &live);
        if r.is_ok() {
            self.applied += 1;
            self.last_height = height;
        }
        r
    }

    fn refusal(&mut self, epoch: u32, items: &[TermItem]) -> TermError {
        match self.apply(epoch, items) {
            Err(FoundationStoreError::Term(e)) => e,
            other => panic!("expected a term refusal, got {other:?}"),
        }
    }

    fn last_height(&self) -> u64 {
        self.last_height
    }
}

fn item(b: &CityRekeyBatch) -> TermItem {
    TermItem::Rekey(b.clone())
}

// ---- the two digests: §11 T32 and T33 ---------------------------------------------------------------------------------------------

fn t32_batch() -> CityRekeyBatch {
    CityRekeyBatch {
        not_after_epoch: 12,
        reason_code: 3,
        reason_text: b"key lost".to_vec(),
        entries: vec![
            RekeyEntry { city: 7, new_key: [0xA7; 64], revision: 1 },
            RekeyEntry { city: 9, new_key: [0xA9; 64], revision: 2 },
        ],
        foundation_signatures: Vec::new(),
        founder_signatures: Vec::new(),
    }
}

/// ⭐ §11 T32 and T33, recomputed by an independent Python snippet (`SHA-256(P(tag) ‖ 12 ‖ 3 ‖ 8 ‖ "key lost" ‖ 2 ‖ 7 ‖ key ‖ 1 ‖ 9 ‖ key ‖ 2)`, big-endian; Story 23.3: each key is the 64-byte hybrid key, and the Python snippet reproduces the 32-byte vectors this test pinned before).
#[test]
fn story_16_24_the_two_digests_are_the_pinned_vectors_and_differ_by_tag_and_by_chain() {
    let (g11, g12) = ([0x11u8; 32], [0x12u8; 32]);
    let b = t32_batch();
    assert_eq!(hex::encode(b.foundation_digest(&g11)), "4766d38c9949533e14d123c64f7afcfbeb626132a1a103f91e73a8b52699dae6", "T32");
    assert_eq!(hex::encode(b.foundation_digest(&g12)), "09aad7e64214a3516600ada2369d0bce2b04202656efedf9eeeee1a0f5d1f223", "T32, another chain");
    assert_eq!(hex::encode(b.founder_digest(&g11)), "a575a54d3383d3bd8edcc9811740038da7c4847eb4491d5601fce790873d8324", "T33");
    assert_eq!(hex::encode(b.founder_digest(&g12)), "f64b2551dd983a3dfa424d086cbd3223adde23b9b8e0fdc9ee2dd06a28c526a6", "T33, another chain");
    // Signatures are not in the digest; every field is.
    let mut signed = b.clone();
    signed.sign_foundation_as(&g11, 0, &fsecret());
    assert_eq!(signed.foundation_digest(&g11), b.foundation_digest(&g11));
    for (what, mutate) in [
        ("not_after_epoch", Box::new(|x: &mut CityRekeyBatch| x.not_after_epoch ^= 1) as Box<dyn Fn(&mut CityRekeyBatch)>),
        ("reason_code", Box::new(|x| x.reason_code ^= 1)),
        ("reason", Box::new(|x| x.reason_text[0] ^= 1)),
        ("city", Box::new(|x| x.entries[1].city ^= 1)),
        ("key", Box::new(|x| x.entries[0].new_key[31] ^= 1)),
        ("revision", Box::new(|x| x.entries[1].revision ^= 1)),
        ("an entry dropped", Box::new(|x| {
            x.entries.pop();
        })),
    ] {
        let mut x = b.clone();
        mutate(&mut x);
        assert_ne!(x.foundation_digest(&g11), b.foundation_digest(&g11), "{what} is covered by the Foundation digest");
        assert_ne!(x.founder_digest(&g11), b.founder_digest(&g11), "{what} is covered by the founder digest");
    }
    // The tags are distinct from every other signed message's, and short enough for the chain prefix.
    for other in [&b"AGC/v1/term-seal"[..], b"AGC-FOUNDER-CHECKPOINT-V1", b"AGC/v1/award", b"AGC/v1/cancel", b"AGC/v1/foundation-payment", b"AGC/v1/award-sync-sig"] {
        assert_ne!(REKEY_FOUNDATION_DOMAIN, other);
        assert_ne!(REKEY_FOUNDER_DOMAIN, other);
    }
    assert_ne!(REKEY_FOUNDATION_DOMAIN, REKEY_FOUNDER_DOMAIN);
    assert_eq!((REKEY_FOUNDATION_DOMAIN, REKEY_FOUNDER_DOMAIN), (&b"AGC/v1/rekey-foundation"[..], &b"AGC/v1/rekey-founder"[..]));
}

// ---- the wire ---------------------------------------------------------------------------------------------------------------------

#[test]
fn story_16_24_the_wire_round_trips_its_length_is_arithmetic_and_every_cut_is_an_error() {
    let rig = Rig::new();
    for n in [1usize, 2, REKEY_BATCH_MAX_ENTRIES] {
        let entries: Vec<(u32, u8, u32)> = (0..n as u32).map(|i| (i, 100 + (i % 100) as u8, 1)).collect();
        let b = rig.batch(&entries, 5);
        let it = item(&b);
        let wire = it.to_wire();
        assert_eq!(wire.len(), it.wire_len(), "wire_len IS the length written ({n} entries)");
        assert_eq!(wire[0], 0x02, "tag 0x02");
        let mut input: &[u8] = &wire;
        assert_eq!(TermItem::read_wire(&mut input), Ok(it.clone()));
        assert!(input.is_empty());
        if n == 1 {
            assert_eq!(wire.len(), 15_933 + b.reason_text.len(), "a single re-key under 1-of-1 sets is 15,933 + r bytes (Story 23.5; 8,077 + r with an Ed25519 founder signature, 221 + r with both Ed25519)");
            for cut in 0..wire.len() {
                let mut input: &[u8] = &wire[..cut];
                assert!(TermItem::read_wire(&mut input).is_err(), "cut at {cut}");
            }
        }
        if n == REKEY_BATCH_MAX_ENTRIES {
            assert!(wire.len() <= phase1_math::REKEY_ITEM_MAX_BYTES && wire.len() == 15_933 + 8 + (REKEY_BATCH_MAX_ENTRIES - 1) * 72, "a full batch: {}", wire.len());
            assert_eq!(b.check_form(), Ok(()));
        }
    }
    // The longest legal reason, the full batch of 119 entries under 1-of-1 sets: 13 + 256 + 119 x 72 + 2 x 7,924 = 24,685 bytes (Story 23.5: both signatures are
    // hybrid; 16,829 while the founder's was Ed25519, 8,973 when both were). The item bound (32,768) leaves room for the Foundation's second signature.
    let mut full = rig.batch(&(0..REKEY_BATCH_MAX_ENTRIES as u32).map(|i| (i, 100, 1)).collect::<Vec<_>>(), 5);
    full.reason_text = vec![b'x'; phase1_math::REMOVAL_REASON_MAX_BYTES];
    assert_eq!(full.wire_len(), 24_685);
    // A declared entry count the bound cannot back is refused before anything is allocated for it.
    let mut greedy = vec![0x02u8];
    greedy.extend_from_slice(&[0; 4 + 2]);
    greedy.extend_from_slice(&0u16.to_le_bytes());
    greedy.extend_from_slice(&u16::MAX.to_le_bytes());
    let mut input: &[u8] = &greedy;
    assert!(TermItem::read_wire(&mut input).is_err());
    // A reason longer than the bound is refused at the decode too.
    let mut long = vec![0x02u8];
    long.extend_from_slice(&[0; 4 + 2]);
    long.extend_from_slice(&u16::MAX.to_le_bytes());
    let mut input: &[u8] = &long;
    assert!(TermItem::read_wire(&mut input).is_err());
}

// ---- the form, before any signature --------------------------------------------------------------------------------------------

/// ⭐ Every form row is its own refusal, and none of them verifies one signature (the counter proves it).
#[test]
fn story_16_24_every_form_row_is_refused_by_name_with_zero_signature_verifications() {
    let mut rig = Rig::new();
    let ok = rig.batch(&[(4, 101, 1)], 5);
    let before = signature_verify_calls();
    let cases: Vec<(&str, Vec<TermItem>, Box<dyn Fn(&TermError) -> bool>)> = vec![
        ("no entry", vec![item(&CityRekeyBatch { entries: vec![], ..ok.clone() })], Box::new(|e| matches!(e, TermError::RekeyEntryCount { count: 0, .. }))),
        (
            "120 entries",
            vec![item(&CityRekeyBatch { entries: (0..120u32).map(|i| RekeyEntry { city: i, new_key: public(100), revision: 1 }).collect(), ..ok.clone() })],
            Box::new(|e| matches!(e, TermError::RekeyEntryCount { count: 120, .. })),
        ),
        (
            "over the item bound by signatures",
            vec![item(&CityRekeyBatch {
                entries: (0..REKEY_BATCH_MAX_ENTRIES as u32).map(|i| RekeyEntry { city: i, new_key: public(100), revision: 1 }).collect(),
                foundation_signatures: vec![(0, [1; phase1_math::HYBRID_SIGNATURE_BYTES]); 200],
                founder_signatures: vec![(0, [1; phase1_math::HYBRID_SIGNATURE_BYTES]); 200],
                ..ok.clone()
            })],
            Box::new(|e| matches!(e, TermError::RekeyTooLarge { .. })),
        ),
        (
            "entries not ascending",
            vec![item(&CityRekeyBatch { entries: vec![RekeyEntry { city: 9, ..ok.entries[0] }, RekeyEntry { city: 9, ..ok.entries[0] }], ..ok.clone() })],
            Box::new(|e| matches!(e, TermError::RekeyEntriesNotAscending { previous: 9, city: 9 })),
        ),
        (
            "a city at the id bound",
            vec![item(&CityRekeyBatch { entries: vec![RekeyEntry { city: phase1_math::CITY_ID_BOUND, ..ok.entries[0] }], ..ok.clone() })],
            Box::new(|e| matches!(e, TermError::RekeyCityOutOfBound { .. })),
        ),
        ("a blank reason", vec![item(&CityRekeyBatch { reason_text: b"  ".to_vec(), ..ok.clone() })], Box::new(|e| matches!(e, TermError::RekeyReasonMissing))),
        ("an empty reason", vec![item(&CityRekeyBatch { reason_text: Vec::new(), ..ok.clone() })], Box::new(|e| matches!(e, TermError::RekeyReasonMissing))),
        ("a reason of invalid UTF-8", vec![item(&CityRekeyBatch { reason_text: vec![0xff, 0xfe], ..ok.clone() })], Box::new(|e| matches!(e, TermError::RekeyReasonNotText))),
        ("a control character", vec![item(&CityRekeyBatch { reason_text: b"a\x07b".to_vec(), ..ok.clone() })], Box::new(|e| matches!(e, TermError::RekeyReasonNotText))),
        (
            "a reason over the bound",
            vec![item(&CityRekeyBatch { reason_text: vec![b'x'; 257], ..ok.clone() })],
            Box::new(|e| matches!(e, TermError::RekeyReasonTooLong { len: 257, .. })),
        ),
        ("five batches in a block", (0..5).map(|i| item(&rig.batch(&[(i, 101, 1)], 5))).collect(), Box::new(|e| matches!(e, TermError::TooManyRekeys { count: 5, .. }))),
        (
            "one city in two batches of a block",
            vec![item(&rig.batch(&[(4, 101, 1)], 5)), item(&rig.batch(&[(4, 102, 2)], 5))],
            Box::new(|e| matches!(e, TermError::RekeyCityTwiceInBlock { city: 4 })),
        ),
    ];
    for (what, items, check) in cases {
        let e = rig.refusal(5, &items);
        assert!(check(&e), "{what}: {e:?}");
    }
    assert_eq!(signature_verify_calls(), before, "not one signature was verified by any form refusal");
    // The order of the fifth list: a seal or a chunk after a re-key batch is `RekeyNotLast`.
    let chunk = TermItem::Chunk(crate::chain_storage::foundation::term::TermDecisionChunk {
        boundary_epoch: 300,
        index: 0,
        entries: vec![crate::chain_storage::foundation::term::TermEntry::Rate { city: 1, amount: 1 }],
        merkle_path: vec![],
    });
    assert_eq!(check_block_form(&[item(&ok), chunk.clone()]), Err(TermError::RekeyNotLast));
    assert_eq!(check_block_form(&[chunk, item(&ok)]), Ok(()), "a chunk then a re-key is the order");
    assert_eq!(check_block_form(&[item(&ok)]), Ok(()));
}

// ---- the state, by name ---------------------------------------------------------------------------------------------------------

/// A batch lands: the record and the named-key row are written, the fee is paid from the balance, and a rewind restores every row byte for byte.
#[test]
fn story_16_24_a_batch_writes_the_record_pays_its_fee_and_a_rewind_restores_every_row() {
    let mut rig = Rig::new();
    let rows0 = rig.store.rows();
    let balance0 = rig.account.balance().unwrap();
    let b = rig.batch(&[(4, 101, 1), (9, 102, 1)], 5);
    let fee = rig.apply(5, &[item(&b)]).unwrap();
    assert_eq!(fee, phase1_math::FEE_PRICE_PER_BYTE * item(&b).wire_len() as u128, "FEE_PRICE_PER_BYTE x the wire size");
    assert_eq!(rig.account.balance().unwrap(), balance0 - fee);
    let r = rig.account.rekey_record(4).unwrap().expect("a record");
    assert_eq!((r.record.latest.revision, r.record.latest.key, r.record.latest.switch_epoch, r.seal_height), (1, public(101), 5 + 3, rig.last_height()));
    assert_eq!(r.record.previous, None);
    for half in [halves(&public(102)).0, halves(&public(102)).1] {
        assert_eq!(rig.account.rekey_key_city(&half).unwrap(), Some(9), "both halves are named for ever");
    }
    assert_eq!(rig.account.rekey_key_city(&halves(&public(103)).0).unwrap(), None);
    assert_eq!(rig.account.rekey_key_city(&halves(&public(103)).1).unwrap(), None);
    assert!(rig.account.rekey_record(5).unwrap().is_none());
    assert_eq!(rig.account.rekey_named_keys().unwrap().len(), 4, "two keys, two halves each");
    assert_ne!(rig.store.rows(), rows0);
    assert!(rig.account.rollback_term_at(rig.last_height()).unwrap());
    assert_eq!(rig.store.rows(), rows0, "rows byte for byte");
    assert!(rig.account.rekey_record(4).unwrap().is_none());
    assert_eq!(rig.account.balance().unwrap(), balance0);
}

/// Replacement before the switch, a new re-key after it, and the revision rule: the record tracks the model's walk, and the retired key stays reserved.
#[test]
fn story_16_24_a_pending_re_key_is_replaced_a_switched_one_is_pushed_and_the_revision_never_goes_back() {
    let mut rig = Rig::new();
    rig.apply(10, &[item(&rig.batch(&[(4, 101, 1)], 10))]).unwrap();
    // The same signed batch again: the revision does not increase.
    let again = rig.batch(&[(4, 102, 1)], 11);
    assert!(matches!(rig.refusal(11, &[item(&again)]), TermError::RekeyRevisionNotNext { city: 4, latest: 1, got: 1 }));
    // A replacement at epoch 12 (< 13): the pending record is replaced, the clock restarts, the first key is never in force.
    rig.apply(12, &[item(&rig.batch(&[(4, 103, 2)], 12))]).unwrap();
    let r = rig.account.rekey_record(4).unwrap().unwrap().record;
    assert_eq!((r.latest.revision, r.latest.key, r.latest.switch_epoch, r.previous), (2, public(103), 15, None));
    assert_eq!(r.key_at(14, &public(50)), public(50), "r1's key is never in force");
    assert_eq!(rig.account.rekey_key_city(&halves(&public(101)).0).unwrap(), Some(4), "but it is reserved for ever");
    // A seal AT the switch epoch is a new re-key: the old one is already in force.
    rig.apply(15, &[item(&rig.batch(&[(4, 104, 3)], 15))]).unwrap();
    let r = rig.account.rekey_record(4).unwrap().unwrap().record;
    assert_eq!((r.latest.revision, r.latest.switch_epoch), (3, 18));
    assert_eq!(r.previous.map(|p| (p.revision, p.key, p.switch_epoch)), Some((2, public(103), 15)));
    // An older revision after a newer one is refused for ever; a third key of a retired one too.
    assert!(matches!(rig.refusal(40, &[item(&rig.batch(&[(4, 105, 2)], 40))]), TermError::RekeyRevisionNotNext { latest: 3, got: 2, .. }));
    assert!(matches!(rig.refusal(40, &[item(&rig.batch(&[(4, 101, 4)], 40))]), TermError::RekeyKeyNotDistinct { city: 4 }), "a retired key never returns, not even to its own city");
    assert!(matches!(rig.refusal(40, &[item(&rig.batch(&[(4, 103, 4)], 40))]), TermError::RekeyKeyNotDistinct { city: 4 }));
    assert!(matches!(rig.refusal(40, &[item(&rig.batch(&[(4, 104, 4)], 40))]), TermError::RekeyKeyNotDistinct { city: 4 }), "nor the key it holds");
}

#[test]
fn story_16_24_the_window_admits_not_after_minus_one_to_not_after_and_nothing_else() {
    let mut rig = Rig::new();
    assert!(matches!(rig.refusal(7, &[item(&rig.batch(&[(4, 101, 1)], 6))]), TermError::RekeyExpired { not_after_epoch: 6, epoch: 7 }));
    assert!(matches!(rig.refusal(7, &[item(&rig.batch(&[(4, 101, 1)], 9))]), TermError::RekeyTooEarly { not_after_epoch: 9, epoch: 7 }));
    assert!(matches!(rig.refusal(7, &[item(&rig.batch(&[(4, 101, 1)], 9))]), TermError::RekeyTooEarly { .. }));
    rig.apply(7, &[item(&rig.batch(&[(4, 101, 1)], 8))]).expect("not_after one epoch ahead");
    rig.apply(7, &[item(&rig.batch(&[(5, 102, 1)], 7))]).expect("not_after this very epoch");
}

#[test]
fn story_16_24_keys_must_be_usable_and_distinct_from_every_key_ever_used() {
    let mut rig = Rig::new();
    let genesis = crate::chain_storage::city_keys::CityKeySet::frozen_for(tari_common::configuration::Network::LocalNet).unwrap();
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    let mut try_key = |rig: &mut Rig, key: phase1_math::CityPublicKey| {
        b.entries[0].new_key = key;
        b.foundation_signatures.clear();
        b.founder_signatures.clear();
        b.sign_foundation_as(&rig.genesis(), 0, &fsecret());
        b.sign_founder_as(&rig.genesis(), 0, &csecret());
        rig.refusal(5, &[item(&b)])
    };
    assert!(matches!(try_key(&mut rig, [0u8; 64]), TermError::RekeyKeyUnusable { city: 4 }), "a small-order point");
    assert!(matches!(try_key(&mut rig, [0xFF; 64]), TermError::RekeyKeyUnusable { city: 4 }), "not a point, or not canonical");
    // Story 23.3 (D-844): a usable Ed25519 half with an SLH-DSA half that is all zero, or equal to the Ed25519 half, is not a usable key either.
    let fresh = public(101);
    assert!(matches!(try_key(&mut rig, [&fresh[..32], &[0u8; 32]].concat().try_into().unwrap()), TermError::RekeyKeyUnusable { city: 4 }), "an all-zero SLH-DSA half");
    assert!(matches!(try_key(&mut rig, [&fresh[..32], &fresh[..32]].concat().try_into().unwrap()), TermError::RekeyKeyUnusable { city: 4 }), "the two halves equal");
    assert!(matches!(try_key(&mut rig, *genesis.get(4).unwrap()), TermError::RekeyKeyNotDistinct { city: 4 }), "the city's own current key");
    assert!(matches!(try_key(&mut rig, *genesis.get(77).unwrap()), TermError::RekeyKeyNotDistinct { city: 4 }), "another city's key");
    // Per HALF (Story 23.3): a fresh key whose SLH-DSA half is another city's SLH-DSA half is refused, and so is one whose Ed25519 half is another city's.
    assert!(
        matches!(try_key(&mut rig, [&fresh[..32], &genesis.get(77).unwrap()[32..]].concat().try_into().unwrap()), TermError::RekeyKeyNotDistinct { city: 4 }),
        "another city's SLH-DSA half"
    );
    assert!(
        matches!(try_key(&mut rig, [&genesis.get(77).unwrap()[..32], &fresh[32..]].concat().try_into().unwrap()), TermError::RekeyKeyNotDistinct { city: 4 }),
        "another city's Ed25519 half"
    );
    let signer_as_half = |signer: HybridSecret| -> phase1_math::CityPublicKey { [&signer.public()[..32], &fresh[32..]].concat().try_into().unwrap() };
    assert!(matches!(try_key(&mut rig, signer_as_half(fsecret())), TermError::RekeyKeyNotDistinct { .. }), "a Foundation signer");
    assert!(matches!(try_key(&mut rig, signer_as_half(csecret())), TermError::RekeyKeyNotDistinct { .. }), "a founder checkpoint key");
    // Story 23.5: the founder key's SLH-DSA half is reserved too.
    let founder_slh: phase1_math::CityPublicKey = [&fresh[..32], &csecret().public()[32..]].concat().try_into().unwrap();
    assert!(matches!(try_key(&mut rig, founder_slh), TermError::RekeyKeyNotDistinct { .. }), "a founder checkpoint key's SLH-DSA half");
    // The same key for two entries of one batch, and for another city in a later block.
    let two = rig.batch(&[(4, 101, 1), (5, 101, 1)], 5);
    assert!(matches!(rig.refusal(5, &[item(&two)]), TermError::RekeyKeyNotDistinct { city: 5 }));
    rig.apply(5, &[item(&rig.batch(&[(4, 101, 1)], 5))]).unwrap();
    assert!(matches!(rig.refusal(5, &[item(&rig.batch(&[(6, 101, 1)], 5))]), TermError::RekeyKeyNotDistinct { city: 6 }), "a key a re-key named is another city's no more");
}

/// ⭐ The roster rules: a city on no roster, one not yet admitted, one removed. The WHOLE batch is refused and nothing is written.
#[test]
fn story_16_24_the_roster_rules_refuse_the_whole_batch_and_write_nothing() {
    let mut rig = Rig::new();
    let rows0 = rig.store.rows();
    let b = rig.batch(&[(4, 101, 1), (9, 102, 1), (12, 103, 1)], 5);
    let standing = |city: u32, _e: u32| -> Result<CityStanding, String> {
        Ok(match city {
            9 => CityStanding::Removed,
            12 => CityStanding::NotYetAdmitted { admission_epoch: 300 },
            c if (c as usize) >= CITY_COUNT => CityStanding::NotOnRoster,
            _ => CityStanding::Live,
        })
    };
    let run = |rig: &mut Rig, b: &CityRekeyBatch| rig.account.apply_term_items_with(height_in(5), &[item(b)], &rate, &standing);
    assert!(matches!(run(&mut rig, &b), Err(FoundationStoreError::Term(TermError::RekeyCityRemoved { city: 9 }))), "the removed city, though city 4 is fine");
    assert_eq!(rig.store.rows(), rows0, "nothing was written");
    let b2 = rig.batch(&[(4, 101, 1), (12, 103, 1)], 5);
    assert!(matches!(run(&mut rig, &b2), Err(FoundationStoreError::Term(TermError::CityNotYetAdmitted { city: 12, admission_epoch: 300, epoch: 5 }))));
    let b3 = rig.batch(&[(4, 101, 1), (50_000, 103, 1)], 5);
    assert!(matches!(run(&mut rig, &b3), Err(FoundationStoreError::Term(TermError::RekeyCityNotOnRoster { city: 50_000 }))));
    assert_eq!(rig.store.rows(), rows0);
    // A store that cannot be read is the machine's fault, never a verdict on the block.
    let broken = |_c: u32, _e: u32| -> Result<CityStanding, String> { Err("the roster could not be read".into()) };
    let e = rig.account.apply_term_items_with(height_in(5), &[item(&b2)], &rate, &broken).unwrap_err();
    assert!(matches!(&e, FoundationStoreError::Term(t) if !t.is_a_verdict_on_a_block()), "{e:?}");
}

/// ⭐ The two keys: each half must be present at its threshold; a signature under the wrong tag is a bad signature; the two roles share no key; a network
/// with no founder key can re-key nothing.
#[test]
fn story_16_24_both_halves_are_required_under_their_own_tags_and_the_two_roles_share_no_key() {
    let mut rig = Rig::new();
    let g = rig.genesis();
    let rows0 = rig.store.rows();
    // No Foundation signature, no founder signature.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.foundation_signatures.clear();
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFoundationSignature(E::ThresholdNotMet { have: 0, need: 1 })));
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.founder_signatures.clear();
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFounderSignature(E::ThresholdNotMet { have: 0, need: 1 })));
    // A Foundation signature made over the FOUNDER digest (the wrong tag): a bad signature, never accepted.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.foundation_signatures.clear();
    let wrong = fsecret().sign(&b.founder_digest(&g));
    b.foundation_signatures = vec![(0, wrong)];
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFoundationSignature(E::BadSignature { index: 0 })));
    // The founder half signed by the FOUNDATION's key under the founder tag: the founder set does not hold it.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.founder_signatures.clear();
    b.sign_founder_as(&g, 0, &fsecret());
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFounderSignature(E::BadSignature { index: 0 })));
    // A signer index outside the set, and indices not increasing.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.founder_signatures[0].0 = 3;
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFounderSignature(E::SignerIndexOutOfRange { index: 3, signers: 1 })));
    // One flipped byte of the batch after signing.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.reason_text[0] ^= 1;
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFoundationSignature(E::BadSignature { .. })));
    // Another chain's signatures.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.foundation_signatures.clear();
    b.founder_signatures.clear();
    b.sign_foundation_as(&[0x55; 32], 0, &fsecret());
    b.sign_founder_as(&[0x55; 32], 0, &csecret());
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFoundationSignature(E::BadSignature { .. })), "the same bytes on another chain verify nowhere (D-212)");
    assert_eq!(rig.store.rows(), rows0, "no refusal wrote anything");
    // The two roles by one key: the founder set holds the Foundation's own key; each half verifies under its own tag, and the batch is refused.
    let mut same = Rig::with(1_000_000 * COIN, vec![fsecret().public()]);
    let mut b = same.batch(&[(4, 101, 1)], 5);
    b.founder_signatures.clear();
    b.sign_founder_as(&same.genesis(), 0, &fsecret());
    assert!(matches!(same.refusal(5, &[item(&b)]), TermError::RekeySameKeyBothRoles));
    // No founder key at all (a LocalNet build without the feature): refused by name, never accepted.
    let mut none = Rig::with(1_000_000 * COIN, Vec::new());
    let b = none.batch(&[(4, 101, 1)], 5);
    assert!(matches!(none.refusal(5, &[item(&b)]), TermError::RekeyNoFounderKeys));
    // And the honest pair is accepted (once the other rigs' founder-set overrides are gone, newest first).
    drop(none);
    drop(same);
    rig.apply(5, &[item(&rig.batch(&[(4, 101, 1)], 5))]).expect("the honest pair");
}

#[test]
fn story_16_24_a_batch_the_balance_cannot_pay_is_refused_and_writes_nothing() {
    let b0 = Rig::new().batch(&[(4, 101, 1)], 5);
    let fee = phase1_math::FEE_PRICE_PER_BYTE * item(&b0).wire_len() as u128;
    let mut rig = Rig::with(fee - 1, vec![csecret().public()]);
    let rows0 = rig.store.rows();
    let b = rig.batch(&[(4, 101, 1)], 5);
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::ExceedsBalance { .. }));
    assert_eq!(rig.store.rows(), rows0);
    let mut rich = Rig::with(fee, vec![csecret().public()]);
    rich.apply(5, &[item(&rich.batch(&[(4, 101, 1)], 5))]).expect("exactly the fee");
    assert_eq!(rich.account.balance().unwrap(), 0);
}

/// A later term decision's ADDITION may not take a key a re-key named (`term_reserved_keys`), nor a founder key; `AddKeyNotDistinct` then follows.
#[test]
fn story_16_24_a_keys_a_re_key_named_is_reserved_against_a_later_addition() {
    let mut rig = Rig::new();
    let before = rig.account.term_reserved_keys().unwrap();
    assert!(!before.contains(&halves(&public(101)).0) && !before.contains(&halves(&public(101)).1));
    let (founder_ed, founder_slh) = halves(&csecret().public());
    assert!(before.contains(&founder_ed) && before.contains(&founder_slh), "both halves of the founder key, read from the one policy");
    rig.apply(5, &[item(&rig.batch(&[(4, 101, 1), (5, 102, 1)], 5))]).unwrap();
    let after = rig.account.term_reserved_keys().unwrap();
    assert!([101u8, 102].iter().all(|s| after.contains(&halves(&public(*s)).0) && after.contains(&halves(&public(*s)).1)));
    assert_eq!(after.len(), before.len() + 4, "two keys, two halves each");
}

/// A run (the pool's dry run) may hold a city twice: the second batch is judged against the first's record, so a replacement in one run works and an
/// equal revision is refused.
#[test]
fn story_16_24_a_run_judges_each_batch_against_the_ones_before_it() {
    let mut rig = Rig::new();
    let (b1, b2, b3) = (rig.batch(&[(4, 101, 1)], 5), rig.batch(&[(4, 102, 2)], 5), rig.batch(&[(4, 103, 2)], 5));
    let r = rig.account.apply_term_run_with(height_in(5), &[item(&b1), item(&b2)], &rate, &live);
    assert!(r.is_ok(), "{r:?}");
    assert_eq!(rig.account.rekey_record(4).unwrap().unwrap().record.latest.revision, 2);
    let mut rig = Rig::new();
    let r = rig.account.apply_term_run_with(height_in(5), &[item(&b1), item(&b2), item(&b3)], &rate, &live);
    assert!(matches!(r, Err(FoundationStoreError::Term(TermError::RekeyRevisionNotNext { latest: 2, got: 2, .. }))), "{r:?}");
}

#[test]
fn story_16_24_a_stored_record_round_trips_and_a_malformed_row_is_an_error() {
    let rec = StoredKeyRecord {
        record: CityKeyRecord {
            latest: KeyVersion { revision: 3, key: [3; 64], switch_epoch: 18 },
            previous: Some(KeyVersion { revision: 2, key: [2; 64], switch_epoch: 15 }),
        },
        seal_height: 12_345,
    };
    let row = encode_record(&rec);
    assert_eq!(row.len(), 153, "at most 153 bytes (Story 23.3: two 64-byte keys; 89 with 32-byte keys)");
    assert_eq!(decode_record(7, &row).unwrap(), rec);
    let one = StoredKeyRecord { record: CityKeyRecord { previous: None, ..rec.record }, ..rec };
    assert_eq!(encode_record(&one).len(), 81);
    assert_eq!(decode_record(7, &encode_record(&one)).unwrap(), one);
    for cut in [0usize, 10, 80, 82, 152] {
        assert!(decode_record(7, &row[..cut]).is_err(), "cut at {cut}");
    }
    let mut bad = row.clone();
    // The flag byte follows the seal height (8 bytes) and the latest version (4 + 64 + 4 since Story 23.3; 4 + 32 + 4 before).
    bad[8 + 72] = 2;
    assert!(decode_record(7, &bad).is_err(), "an unknown flag");
    assert!(decode_record(7, &[encode_record(&one), vec![0]].concat()).is_err(), "trailing bytes");
}

/// ⭐ TestNet runs the SAME code path (D-212, D-810 §7): over its own chain `G` and its own epoch length. A batch signed for TestNet's genesis is accepted
/// there; the same signatures made for another chain's `G` are a bad signature. (The keys are test seeds swapped in through the overrides: a real secret is
/// never in a test.)
#[test]
fn story_16_24_testnet_runs_the_same_code_path_under_its_own_chain_and_the_same_bytes_fail_on_another() {
    use tari_common::configuration::Network;
    let set = fset();
    let mut store = Shared::default();
    store.put(&SIGNERS_KEY, &set.encode()).unwrap();
    store.put(&BALANCE_KEY, &(1_000_000 * COIN).to_be_bytes()).unwrap();
    store.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    let mut account = FoundationAccount::load_for_epoch(Box::new(store), &set, Network::TestNet, 1_440).unwrap();
    let _founder = TestFounderSetGuard::install(vec![csecret().public()], 1);
    let (g_testnet, g_localnet) = (*account.chain_genesis(), crate::blocks::genesis_block::agc_genesis_id(Network::LocalNet));
    assert_ne!(g_testnet, g_localnet, "a signature for one network's chain is no other's");
    let make = |g: &[u8; 32]| {
        let mut b = CityRekeyBatch {
            not_after_epoch: 5,
            reason_code: 1,
            reason_text: b"testnet rehearsal".to_vec(),
            entries: vec![RekeyEntry { city: 4, new_key: public(101), revision: 1 }],
            foundation_signatures: Vec::new(),
            founder_signatures: Vec::new(),
        };
        b.sign_foundation_as(g, 0, &fsecret());
        b.sign_founder_as(g, 0, &csecret());
        b
    };
    let height = 5 * 1_440 + 1;
    let wrong = account.apply_term_items_with(height, &[item(&make(&g_localnet))], &rate, &live);
    assert!(matches!(wrong, Err(FoundationStoreError::Term(TermError::RekeyFoundationSignature(E::BadSignature { .. })))), "{wrong:?}");
    account.apply_term_items_with(height, &[item(&make(&g_testnet))], &rate, &live).expect("the same code accepts a batch bound to TestNet's own chain");
    let record = account.rekey_record(4).unwrap().unwrap().record;
    assert_eq!(record.latest.switch_epoch, 5 + phase1_math::REKEY_DELAY_EPOCHS, "the epoch is derived from TestNet's own epoch length");
}

// ---- F1 (Heiko, I-10): a junk batch is refused on its signatures BEFORE any store read -------------------------------------------

/// ⭐ A batch of 119 (`REKEY_BATCH_MAX_ENTRIES`) live ids and 119 distinct usable keys with a garbage Foundation signature and no founder half is refused in ONE verification and a
/// handful of store reads: the roster is not consulted (the standing closure is called 0 times), no decision chunk is re-read. Fails when the entries
/// loop (about 119 x several reads) runs before the signature sets.
#[test]
fn story_16_24_a_junk_batch_is_refused_on_its_signature_before_any_roster_or_store_read() {
    use std::sync::atomic::{AtomicU64, Ordering};
    let mut rig = Rig::new();
    let key_of = |i: u32| {
        let mut seed = [0u8; 32];
        seed[..4].copy_from_slice(&(i + 1).to_le_bytes());
        seed[31] = 0xEE;
        TestKey::from_bytes(&seed).verifying_key().to_bytes()
    };
    let junk = CityRekeyBatch {
        not_after_epoch: 5,
        reason_code: 3,
        reason_text: b"key lost".to_vec(),
        entries: (0..REKEY_BATCH_MAX_ENTRIES as u32).map(|i| RekeyEntry { city: i, new_key: key_of(i), revision: 1 }).collect(),
        foundation_signatures: vec![(0, [7; phase1_math::HYBRID_SIGNATURE_BYTES])],
        founder_signatures: Vec::new(),
    };
    assert_eq!(junk.check_form(), Ok(()));
    let standing_calls = AtomicU64::new(0);
    let counting = |city: u32, epoch: u32| {
        standing_calls.fetch_add(1, Ordering::Relaxed);
        live(city, epoch)
    };
    let (verifies0, reads0) = (signature_verify_calls(), rig.store.reads());
    let r = rig.account.apply_term_items_with(height_in(5), &[item(&junk)], &rate, &counting);
    assert!(
        matches!(r, Err(FoundationStoreError::Term(TermError::RekeyFoundationSignature(E::BadSignature { index: 0 })))),
        "refused on the Foundation half first: {r:?}"
    );
    assert_eq!(signature_verify_calls() - verifies0, 1, "one failed verification, then nothing");
    assert_eq!(standing_calls.load(Ordering::Relaxed), 0, "the roster was never consulted");
    let reads = rig.store.reads() - reads0;
    assert!(reads <= 8, "a handful of store reads (the balance, the signer set, the journal), not ~119 x k: {reads}");
    // The same batch with a missing founder half and a good Foundation half is refused on the founder half, still before any roster read.
    let mut half = junk.clone();
    half.foundation_signatures.clear();
    half.sign_foundation_as(&rig.genesis(), 0, &fsecret());
    let r = rig.account.apply_term_items_with(height_in(5), &[item(&half)], &rate, &counting);
    assert!(matches!(r, Err(FoundationStoreError::Term(TermError::RekeyFounderSignature(_)))), "{r:?}");
    assert_eq!(standing_calls.load(Ordering::Relaxed), 0, "still no roster read");
}

use crate::chain_storage::foundation::term;

// ---- F3 (b) (Heiko): key distinctness against a term decision's ADD keys, complete and incomplete -------------------------------

/// A decision of boundary 300 that adds `ADDS` cities (ids `CITY_COUNT ..`, one key each, 1 AGC a year each) and lowers city 0 by the same, so it sits
/// at the ceiling; it needs two chunks. Returns the signed seal, the chunks and the key of the LAST addition (it lands in the last chunk).
// Story 23.3 (D-844): an addition is 78 B (46 B with a 32-byte key), so a chunk of 4,096 B holds about 49 of them and 90 are two chunks (100 are three).
const ADDS: u32 = 90;

fn adding_key(i: u32) -> phase1_math::CityPublicKey {
    let mut seed = [0u8; 32];
    seed[..4].copy_from_slice(&(i + 1).to_le_bytes());
    seed[31] = 0xAD;
    TestKey::from_bytes(&seed).verifying_key().to_bytes()
}

fn two_chunk_decision(rig: &Rig) -> (term::TermDecisionSeal, Vec<term::TermDecisionChunk>) {
    let mut es = vec![term::TermEntry::Rate { city: 0, amount: u64::try_from(rate(0).unwrap()).unwrap() - u64::from(ADDS) }];
    for i in 0..ADDS {
        es.push(term::TermEntry::Add { city: CITY_COUNT as u32 + i, zone: 2, amount: 1, key: adding_key(i) });
    }
    let (chunks, root) = term::build_chunks(300, 1, &es).unwrap();
    assert_eq!(chunks.len(), 2, "the fixture needs a decision in two chunks");
    let mut seal = term::TermDecisionSeal {
        boundary_epoch: 300,
        revision: 1,
        chunk_count: 2,
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap(),
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    seal.sign_as(&rig.genesis(), 0, &fsecret());
    (seal, chunks)
}

/// ⭐ (i) A re-key naming a key that sits in an Add entry of a COMPLETE decision is refused `RekeyKeyNotDistinct`; (ii) a key a re-key named BEFORE the
/// decision's last chunk landed makes that chunk refuse (`AddKeyNotDistinct`) and the decision never completes; (iii) a re-key to a key that is NOT an
/// Add key leaves the decision completing normally, and the added cities and the re-key then coexist.
#[test]
fn story_16_24_a_re_key_key_and_a_decisions_add_keys_are_distinct_in_both_directions() {
    // The rig's `batch` takes a one-byte key seed; a re-key to an arbitrary key needs a batch built by hand.
    let rekey_to = |rig: &Rig, city: u32, key: phase1_math::CityPublicKey, revision: u32, not_after: u32| {
        let mut b = CityRekeyBatch {
            not_after_epoch: not_after,
            reason_code: 3,
            reason_text: b"key lost".to_vec(),
            entries: vec![RekeyEntry { city, new_key: key, revision }],
            foundation_signatures: Vec::new(),
            founder_signatures: Vec::new(),
        };
        b.sign_foundation_as(&rig.genesis(), 0, &fsecret());
        b.sign_founder_as(&rig.genesis(), 0, &csecret());
        b
    };
    // (i) complete, then a re-key to one of its Add keys.
    let mut rig = Rig::new();
    let (seal, chunks) = two_chunk_decision(&rig);
    rig.apply(280, &[TermItem::Seal(seal.clone())]).unwrap();
    rig.apply(281, &[TermItem::Chunk(chunks[0].clone())]).unwrap();
    rig.apply(281, &[TermItem::Chunk(chunks[1].clone())]).unwrap();
    assert_eq!(rig.account.term_added_before(u32::MAX).unwrap().len(), ADDS as usize, "the decision is complete");
    for pick in [0, ADDS - 1] {
        let b = rekey_to(&rig, 5, adding_key(pick), 1, 285);
        let e = rig.refusal(285, &[item(&b)]);
        assert_eq!(e, TermError::RekeyKeyNotDistinct { city: 5 }, "an Add key of a complete decision (entry {pick}): {e:?}");
    }
    // (iii) a key that is no Add key: accepted after the decision is complete, and the decision still reads whole.
    let b = rekey_to(&rig, 5, public(77), 1, 285);
    rig.apply(285, &[item(&b)]).unwrap();
    assert_eq!(rig.account.term_added_before(u32::MAX).unwrap().len(), ADDS as usize);
    assert!(rig.account.term_reserved_keys().unwrap().contains(&halves(&public(77)).0));

    // (ii) the re-key lands while the decision is INCOMPLETE and names the key the last chunk adds: the last chunk is refused, for good.
    let mut rig = Rig::new();
    let (seal, chunks) = two_chunk_decision(&rig);
    let last_key = adding_key(ADDS - 1);
    assert!(chunks[1].entries.iter().any(|e| matches!(e, term::TermEntry::Add { key, .. } if *key == last_key)), "the last Add is in the last chunk");
    rig.apply(280, &[TermItem::Seal(seal)]).unwrap();
    rig.apply(281, &[TermItem::Chunk(chunks[0].clone())]).unwrap();
    assert!(rig.account.term_added_before(u32::MAX).unwrap().is_empty(), "an incomplete decision adds nothing");
    let b = rekey_to(&rig, 5, last_key, 1, 282);
    rig.apply(282, &[item(&b)]).expect("an incomplete decision's key is not yet anyone's, so the re-key lands");
    let e = rig.refusal(283, &[TermItem::Chunk(chunks[1].clone())]);
    assert!(matches!(e, TermError::AddKeyNotDistinct { .. }), "the completing chunk is refused: {e:?}");
    assert!(rig.account.term_added_before(u32::MAX).unwrap().is_empty(), "the decision never completed");
}

/// A one-entry batch re-keying `city` to an arbitrary `key`, signed by both halves.
fn rekey_to_key(rig: &Rig, city: u32, key: phase1_math::CityPublicKey, revision: u32, not_after: u32) -> CityRekeyBatch {
    let mut b = CityRekeyBatch {
        not_after_epoch: not_after,
        reason_code: 3,
        reason_text: b"key lost".to_vec(),
        entries: vec![RekeyEntry { city, new_key: key, revision }],
        foundation_signatures: Vec::new(),
        founder_signatures: Vec::new(),
    };
    b.sign_foundation_as(&rig.genesis(), 0, &fsecret());
    b.sign_founder_as(&rig.genesis(), 0, &csecret());
    b
}

/// ⭐ J1 (Jean, blocker): the decision's COMPLETING chunk and a re-key to one of its Add keys in ONE block. The re-key's distinctness reads see the
/// block's own pending rows, so the re-key is refused as a block verdict (`RekeyKeyNotDistinct`), and the decision still re-judges whole afterwards
/// (otherwise `TermResolver::tables` would fail on a store read and every node would halt). The other order is pinned by
/// `story_16_24_a_re_key_key_and_a_decisions_add_keys_are_distinct_in_both_directions`.
#[test]
fn story_16_24_a_completing_chunk_and_a_re_key_to_its_add_key_in_one_block_is_refused_by_name() {
    let mut rig = Rig::new();
    let (seal, chunks) = two_chunk_decision(&rig);
    rig.apply(280, &[TermItem::Seal(seal.clone())]).unwrap();
    rig.apply(281, &[TermItem::Chunk(chunks[0].clone())]).unwrap();
    for pick in [ADDS - 1, 0] {
        let b = rekey_to_key(&rig, 5, adding_key(pick), 1, 285);
        let e = rig.refusal(285, &[TermItem::Chunk(chunks[1].clone()), item(&b)]);
        assert_eq!(e, TermError::RekeyKeyNotDistinct { city: 5 }, "entry {pick}: {e:?}");
        // A refused block wrote nothing: the decision is still incomplete.
        assert!(rig.account.term_added_before(u32::MAX).unwrap().is_empty());
    }
    // The same block with a key that is no Add key is fine, and the decision then re-judges whole.
    let b = rekey_to_key(&rig, 5, public(77), 1, 285);
    rig.apply(285, &[TermItem::Chunk(chunks[1].clone()), item(&b)]).expect("a re-key to a key no addition takes");
    let d = rig.account.decision_for(300).unwrap().expect("the decision is complete");
    assert!(rig.account.term_verify_complete(&d.seal, &d.chunks, &rate).is_ok(), "the decision re-judges whole after the re-key");
}

// ---- Story 16.39 (D-825 §2, DW-1054): a re-key's revision is exactly the city's latest + 1 --------------------------------------------

/// latest + 1 is accepted; latest, latest + 2 and `u32::MAX` are refused by name and write nothing; a replacement of a pending re-key at latest + 1
/// restarts the clock.
#[test]
fn story_16_39_only_the_next_revision_is_accepted_and_a_pending_one_is_replaced_by_it() {
    let mut rig = Rig::new();
    // A first re-key: only revision 1 (the base key is 0).
    for bad in [0, 2, u32::MAX] {
        let rows0 = rig.store.rows();
        let e = rig.refusal(10, &[item(&rig.batch(&[(4, 101, bad)], 10))]);
        assert!(matches!(e, TermError::RekeyRevisionNotNext { city: 4, latest: 0, got } if got == bad), "{e:?}");
        assert_eq!(rig.store.rows(), rows0, "a refusal writes nothing");
    }
    rig.apply(10, &[item(&rig.batch(&[(4, 101, 1)], 10))]).unwrap();
    // Pending at revision 1, switch epoch 13: 1, 3 and u32::MAX are refused; 2 replaces it and restarts the clock.
    for (bad, seed) in [(1, 102), (3, 103), (u32::MAX, 104)] {
        let e = rig.refusal(11, &[item(&rig.batch(&[(4, seed, bad)], 11))]);
        assert!(matches!(e, TermError::RekeyRevisionNotNext { city: 4, latest: 1, got } if got == bad), "{e:?}");
    }
    assert_eq!(rig.account.rekey_record(4).unwrap().unwrap().record.latest.switch_epoch, 13);
    rig.apply(11, &[item(&rig.batch(&[(4, 105, 2)], 11))]).unwrap();
    let r = rig.account.rekey_record(4).unwrap().unwrap().record;
    assert_eq!((r.latest.revision, r.latest.key, r.latest.switch_epoch, r.previous), (2, public(105), 14, None), "replaced; the clock restarted");
    // A batch refuses as a whole: a good entry beside a jump-ahead one writes nothing.
    let rows0 = rig.store.rows();
    let e = rig.refusal(11, &[item(&rig.batch(&[(4, 106, 3), (5, 107, 9)], 11))]);
    assert!(matches!(e, TermError::RekeyRevisionNotNext { city: 5, latest: 0, got: 9 }), "{e:?}");
    assert_eq!(rig.store.rows(), rows0);
}

/// A batch's entries are strictly ascending by city (the form check refuses a repeat), so two entries for one city in one batch cannot arise; a RUN of batches
/// is judged one after the other, each against the record the one before left.
#[test]
fn story_16_39_one_city_twice_in_a_batch_is_not_encodable_and_a_run_walks_one_revision_at_a_time() {
    let rig = Rig::new();
    let twice = rig.batch(&[(4, 101, 1), (4, 102, 2)], 5);
    assert_eq!(twice.check_form(), Err(TermError::RekeyEntriesNotAscending { previous: 4, city: 4 }), "strictly ascending by city: a city appears once");
    let mut rig = Rig::new();
    let (b1, b2) = (rig.batch(&[(4, 101, 1)], 5), rig.batch(&[(4, 102, 3)], 5));
    let r = rig.account.apply_term_run_with(height_in(5), &[item(&b1), item(&b2)], &rate, &live);
    assert!(matches!(r, Err(FoundationStoreError::Term(TermError::RekeyRevisionNotNext { latest: 1, got: 3, .. }))), "{r:?}");
}

/// The model and the node agree on every input of a table: the node accepts exactly when `CityKeyRecord::apply` does, and refuses with the model's pair.
#[test]
fn story_16_39_the_model_and_the_node_agree_on_a_table_of_inputs() {
    for (latest, got) in [(0u32, 0u32), (0, 1), (0, 2), (0, u32::MAX), (1, 0), (1, 1), (1, 2), (1, 3), (1, u32::MAX), (2, 1), (5, 6), (5, 7), (5, 5)] {
        let mut rig = Rig::new();
        // Walk the city up to `latest`, one revision at a time (the model's own rule), one epoch apart past the switch.
        let mut model: Option<CityKeyRecord> = None;
        for rev in 1..=latest {
            let epoch = rev * 4;
            rig.apply(epoch, &[item(&rig.batch(&[(4, 100 + rev as u8, rev)], epoch))]).unwrap();
            model = Some(CityKeyRecord::apply(model.as_ref(), epoch, rev, public(100 + rev as u8)).unwrap());
        }
        let epoch = latest * 4 + 4;
        let expected = CityKeyRecord::apply(model.as_ref(), epoch, got, public(200));
        let node = rig.apply(epoch, &[item(&rig.batch(&[(4, 200, got)], epoch))]);
        match (expected, node) {
            (Ok(m), Ok(_)) => assert_eq!(rig.account.rekey_record(4).unwrap().unwrap().record, m, "latest {latest}, got {got}"),
            (Err(RekeyError::RevisionNotNext { latest: l, got: g }), Err(FoundationStoreError::Term(TermError::RekeyRevisionNotNext { city: 4, latest: nl, got: ng }))) => {
                assert_eq!((l, g), (nl, ng), "latest {latest}, got {got}")
            },
            (m, n) => panic!("model and node disagree at latest {latest}, got {got}: {m:?} against {n:?}"),
        }
    }
}

/// **Story 18.19: the offline tool's check (`verify_halves`) and the block apply give ONE verdict** on every case that needs no chain state: the same
/// acceptance, and the same refusal by name. The apply does not call `verify_halves` (no consensus code changed), so this test is what holds them together.
#[test]
fn story_18_19_the_offline_check_agrees_with_the_apply() {
    let apply_error = |founder: Vec<phase1_math::CityPublicKey>, make: &dyn Fn(&Rig) -> CityRekeyBatch| {
        let mut rig = Rig::with(1_000_000 * COIN, founder);
        let batch = make(&rig);
        let foundation = fset();
        let founder_set = founder_set(rig.account.network).unwrap().expect("the rig installs a founder key");
        let offline = batch.verify_halves(&rig.genesis(), &foundation, &founder_set);
        let applied = match rig.apply(2, &[item(&batch)]) {
            Ok(_) => Ok(()),
            Err(FoundationStoreError::Term(e)) => Err(e),
            Err(other) => panic!("not a term verdict: {other:?}"),
        };
        assert_eq!(offline, applied);
        offline
    };
    let founder = || vec![csecret().public()];
    let good = |rig: &Rig| rig.batch(&[(5, 0x42, 1)], 2);
    assert_eq!(apply_error(founder(), &good), Ok(()));
    let cases: Vec<(&str, Box<dyn Fn(&Rig) -> CityRekeyBatch>)> = vec![
        ("the Foundation half by another key", Box::new(move |rig| {
            let mut b = good(rig);
            b.sign_foundation_as(&rig.genesis(), 0, &TestKey::from_bytes(&[0x55; 32]).0);
            b
        })),
        ("the founder half by the Foundation key", Box::new(move |rig| {
            let mut b = good(rig);
            b.sign_founder_as(&rig.genesis(), 0, &fsecret());
            b
        })),
        ("no founder half", Box::new(move |rig| {
            let mut b = good(rig);
            b.founder_signatures.clear();
            b
        })),
        ("no Foundation half", Box::new(move |rig| {
            let mut b = good(rig);
            b.foundation_signatures.clear();
            b
        })),
        ("a body changed after signing", Box::new(move |rig| {
            let mut b = good(rig);
            b.entries[0].city = 6;
            b
        })),
    ];
    for (what, make) in &cases {
        assert!(apply_error(founder(), make.as_ref()).is_err(), "{what}");
    }
    // One key in both roles, each signature valid under its own tag.
    let same = vec![fsecret().public()];
    let both = |rig: &Rig| {
        let mut b = good(rig);
        b.sign_founder_as(&rig.genesis(), 0, &fsecret());
        b
    };
    assert_eq!(apply_error(same, &both), Err(TermError::RekeySameKeyBothRoles));
    // The form rules (the wire's own check, which the apply's caller makes before the apply): the offline check makes it first.
    let rig = Rig::new();
    let mut empty = rig.batch(&[(5, 0x42, 1)], 2);
    empty.entries.clear();
    let founders = FounderKeySet::new(founder(), 1).unwrap();
    assert_eq!(empty.verify_halves(&rig.genesis(), &fset(), &founders), Err(empty.check_form().unwrap_err()));
}

/// **Story 23.3 (D-844, spec T2): a term decision's ADD key and a re-key's `new_key` are hybrid keys.** The wire entries are 78 and 72 bytes; a full re-key
/// batch fits the item bound (with the three hybrid signatures of Stories 23.4 and 23.5, D-846's arithmetic); an unusable key (all-zero SLH-DSA
/// half, equal halves, an Ed25519 half that is no point) is refused by name on both paths; and the two distinctness rules are per half: a re-key naming
/// another key's Ed25519 half, or its SLH-DSA half, is refused as not distinct.
#[test]
fn story_23_3_term_add_and_rekey_new_key_are_hybrid_keys() {
    use crate::chain_storage::foundation::term::{TermDecisionChunk, TermEntry, ADD_ENTRY_WIRE};
    // The widths.
    assert_eq!(phase1_math::HYBRID_KEY_BYTES, 64);
    assert_eq!(ADD_ENTRY_WIRE, 78, "kind 1 ‖ city 4 ‖ zone 1 ‖ amount 8 ‖ key 64");
    assert_eq!(REKEY_ENTRY_WIRE, 72, "city 4 ‖ key 64 ‖ revision 4");
    let add = TermEntry::Add { city: 40_000, zone: 1, amount: 5, key: public(1) };
    assert_eq!(add.wire_len(), ADD_ENTRY_WIRE);
    // The full batch. Since Stories 23.4 and 23.5 both halves' signatures are hybrid: 24,685 B with one Foundation signature, 32,609 B with the two an item may
    // carry (8,973 B when all were Ed25519). D-846's derivation, `3 x 7,924 + 405 + 119 x 72 = 32,745`, is conservative: its 405 B overhead already counts two
    // Ed25519 signatures that the hybrid ones replace. Exactly, 13 + 256 + 3 x 7,924 + 119 x 72 = 32,609 B, and the bound would hold 121 entries (32,753), not
    // 119: the limit is the ruled number, not the tightest one.
    assert_eq!(REKEY_BATCH_MAX_ENTRIES, 119);
    let fixed = 13 + phase1_math::REMOVAL_REASON_MAX_BYTES;
    let entries = REKEY_BATCH_MAX_ENTRIES * REKEY_ENTRY_WIRE;
    assert_eq!(fixed + 7_924 + FOUNDER_SIGNATURE_WIRE_BYTES + entries, 24_685, "one Foundation signature and the founder's");
    assert_eq!(fixed + 2 * 7_924 + FOUNDER_SIGNATURE_WIRE_BYTES + entries, 32_609, "the most Foundation signatures an item may carry");
    let mut full = Rig::new().batch(&[(0, 101, 1)], 12);
    full.entries = (0..REKEY_BATCH_MAX_ENTRIES as u32).map(|city| RekeyEntry { city, new_key: public(101), revision: 1 }).collect();
    full.reason_text = vec![b'a'; phase1_math::REMOVAL_REASON_MAX_BYTES];
    assert_eq!(item(&full).wire_len(), 24_685, "the wire's own length");
    assert_eq!(item(&full).to_wire().len(), 24_685);
    full.foundation_signatures.push((1, full.foundation_signatures[0].1));
    assert_eq!(item(&full).to_wire().len(), 32_609, "with the two Foundation signatures an item may carry");
    assert_eq!(full.check_form(), Ok(()), "the largest legal batch passes the form rules");
    assert_eq!(3 * 7_924 + 405 + entries, 32_745, "D-846's figure");
    let with_hybrid = fixed + 3 * 7_924 + entries;
    assert_eq!(with_hybrid, 32_609, "the exact wire with the three hybrid signatures");
    assert!(32_745 <= phase1_math::REKEY_ITEM_MAX_BYTES && with_hybrid <= phase1_math::REKEY_ITEM_MAX_BYTES);
    assert!(with_hybrid + 2 * REKEY_ENTRY_WIRE <= phase1_math::REKEY_ITEM_MAX_BYTES && with_hybrid + 3 * REKEY_ENTRY_WIRE > phase1_math::REKEY_ITEM_MAX_BYTES);
    assert_eq!(phase1_math::REKEY_ITEM_MAX_BYTES, phase1_math::M3_BLOCK_FLOOR_BYTES as usize);
    // The wire of a hybrid ADD chunk round-trips.
    let chunk = TermDecisionChunk { boundary_epoch: 300, index: 0, entries: vec![add], merkle_path: vec![] };
    let it = TermItem::Chunk(chunk);
    let wire = it.to_wire();
    assert_eq!(wire.len(), it.wire_len());
    let mut input: &[u8] = &wire;
    assert_eq!(TermItem::read_wire(&mut input), Ok(it));
    // The ADD path: an unusable key is refused by name (`check_form`), whatever is wrong with it.
    let good = public(1);
    let zero_slh = [&good[..32], &[0u8; 32][..]].concat();
    let equal = [&good[..32], &good[..32]].concat();
    let no_point = [&[0x02u8; 32][..], &good[32..]].concat();
    for (what, key) in [("all-zero SLH-DSA half", zero_slh.clone()), ("equal halves", equal.clone()), ("no Ed25519 point", no_point.clone())] {
        let chunk = TermDecisionChunk {
            boundary_epoch: 300,
            index: 0,
            entries: vec![TermEntry::Add { city: 40_000, zone: 1, amount: 5, key: key.clone().try_into().unwrap() }],
            merkle_path: vec![],
        };
        assert_eq!(chunk.check_form(), Err(TermError::AddKeyUnusable { city: 40_000 }), "ADD: {what}");
    }
    // The re-key path: the same three, refused by name with the state (the entry's city and revision are fine).
    let mut rig = Rig::new();
    for (what, key) in [("all-zero SLH-DSA half", zero_slh), ("equal halves", equal), ("no Ed25519 point", no_point)] {
        let mut b = rig.batch(&[(4, 101, 1)], 12);
        b.entries[0].new_key = key.try_into().unwrap();
        b.foundation_signatures.clear();
        b.founder_signatures.clear();
        b.sign_foundation_as(&rig.genesis(), 0, &fsecret());
        b.sign_founder_as(&rig.genesis(), 0, &csecret());
        assert_eq!(rig.refusal(12, &[item(&b)]), TermError::RekeyKeyUnusable { city: 4 }, "re-key: {what}");
    }
    // Distinctness per half. Key A is public(101); B shares A's Ed25519 half, C shares A's SLH-DSA half; both are otherwise usable keys.
    let (a, other) = (public(101), public(102));
    let shares_ed: phase1_math::CityPublicKey = [&a[..32], &other[32..]].concat().try_into().unwrap();
    let shares_slh: phase1_math::CityPublicKey = [&other[..32], &a[32..]].concat().try_into().unwrap();
    // Within one batch.
    for (what, second) in [("a shared Ed25519 half", shares_ed), ("a shared SLH-DSA half", shares_slh)] {
        let mut b = rig.batch(&[(4, 101, 1), (5, 102, 1)], 12);
        b.entries[1].new_key = second;
        b.foundation_signatures.clear();
        b.founder_signatures.clear();
        b.sign_foundation_as(&rig.genesis(), 0, &fsecret());
        b.sign_founder_as(&rig.genesis(), 0, &csecret());
        assert_eq!(rig.refusal(12, &[item(&b)]), TermError::RekeyKeyNotDistinct { city: 5 }, "within a batch: {what}");
    }
    // Against a key a re-key already named (it stays reserved for ever), then against a genesis key.
    rig.apply(12, &[item(&rig.batch(&[(4, 101, 1)], 12))]).unwrap();
    for (what, key) in [("a shared Ed25519 half", shares_ed), ("a shared SLH-DSA half", shares_slh)] {
        let mut b = rig.batch(&[(5, 102, 1)], 12);
        b.entries[0].new_key = key;
        b.foundation_signatures.clear();
        b.founder_signatures.clear();
        b.sign_foundation_as(&rig.genesis(), 0, &fsecret());
        b.sign_founder_as(&rig.genesis(), 0, &csecret());
        assert_eq!(rig.refusal(12, &[item(&b)]), TermError::RekeyKeyNotDistinct { city: 5 }, "against a named key: {what}");
    }
    // The rig's account runs on LocalNet, so its genesis table is LocalNet's.
    let genesis_key = *crate::chain_storage::city_keys::CityKeySet::frozen_for(tari_common::configuration::Network::LocalNet).unwrap().get(77).unwrap();
    for (what, key) in [
        ("a genesis Ed25519 half", [&genesis_key[..32], &other[32..]].concat()),
        ("a genesis SLH-DSA half", [&other[..32], &genesis_key[32..]].concat()),
    ] {
        let mut b = rig.batch(&[(6, 103, 1)], 12);
        b.entries[0].new_key = key.try_into().unwrap();
        b.foundation_signatures.clear();
        b.founder_signatures.clear();
        b.sign_foundation_as(&rig.genesis(), 0, &fsecret());
        b.sign_founder_as(&rig.genesis(), 0, &csecret());
        assert_eq!(rig.refusal(12, &[item(&b)]), TermError::RekeyKeyNotDistinct { city: 6 }, "against the genesis table: {what}");
    }
}

/// **Story 23.4 (D-844, DW-1572): a re-key's Foundation half is hybrid, and no SLH-DSA half is computed while any Ed25519 signature in the batch
/// is bad.** The founder half keeps its own ordering rule; a half of a Foundation signer's key is no new city key; and the wire bounds both halves'
/// signature counts (the founder's at exactly one since Story 23.5, D-846).
#[test]
fn story_23_4_a_rekeys_foundation_half_is_hybrid_and_judged_after_every_ed25519_half() {
    use crate::chain_storage::authority_sig::{reset_signature_memory, slh_dsa_verifications};
    let mut rig = Rig::new();
    let g = rig.genesis();
    let rows0 = rig.store.rows();
    let founders = FounderKeySet::new(vec![csecret().public()], 1).unwrap();
    // A good Ed25519 half with a bad SLH-DSA half is refused, by the apply and by the offline check.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.foundation_signatures[0].1[100] ^= 1;
    let bad = TermError::RekeyFoundationSignature(E::BadSignature { index: 0 });
    assert_eq!(b.verify_halves(&g, &fset(), &founders), Err(bad.clone()));
    assert_eq!(rig.refusal(5, &[item(&b)]), bad);
    // A bad founder signature beside a good Foundation signature costs no SLH-DSA.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.founder_signatures[0].1[3] ^= 1;
    reset_signature_memory();
    let before = slh_dsa_verifications();
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFounderSignature(E::BadSignature { index: 0 })));
    assert_eq!(slh_dsa_verifications() - before, 0, "no SLH-DSA half was computed before every Ed25519 signature passed");
    // One founder signature listed twice is not two signers: the founder half carries exactly one (Story 23.5, D-846), so the count refuses it first.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    let again = b.founder_signatures[0];
    b.founder_signatures.push(again);
    assert!(matches!(rig.refusal(5, &[item(&b)]), TermError::RekeyFounderSignature(E::TooManySignatures { have: 2, max: 1 })));
    // The Foundation signer's SLH-DSA half under a fresh Ed25519 half is not a distinct city key.
    let mut b = rig.batch(&[(4, 101, 1)], 5);
    b.entries[0].new_key = [&public(101)[..32], &fsecret().public()[32..]].concat().try_into().unwrap();
    b.foundation_signatures.clear();
    b.founder_signatures.clear();
    b.sign_foundation_as(&g, 0, &fsecret());
    b.sign_founder_as(&g, 0, &csecret());
    assert_eq!(rig.refusal(5, &[item(&b)]), TermError::RekeyKeyNotDistinct { city: 4 });
    assert_eq!(rig.store.rows(), rows0, "no refusal wrote anything");
    // The wire: at most two Foundation signatures, and exactly one founder signature.
    let reads = |b: &CityRekeyBatch| {
        let wire = item(b).to_wire();
        let mut input: &[u8] = &wire;
        TermItem::read_wire(&mut input).is_ok()
    };
    let good = rig.batch(&[(4, 101, 1)], 5);
    let mut b = good.clone();
    b.foundation_signatures = vec![good.foundation_signatures[0]; MAX_FOUNDATION_SIGNATURES];
    assert!(reads(&b));
    b.foundation_signatures.push(good.foundation_signatures[0]);
    assert!(!reads(&b), "a third Foundation signature does not decode");
    let mut b = good.clone();
    assert!(reads(&b), "one founder signature decodes");
    b.founder_signatures.push(good.founder_signatures[0]);
    assert!(!reads(&b), "one founder signature over the bound does not decode");
}

/// **Story 23.5 (D-844): a re-key needs both halves of both roles**, by the apply and by the offline check, and no SLH-DSA half is computed while any
/// Ed25519 signature of the batch is bad (DW-1572).
#[test]
fn story_23_5_a_rekey_needs_both_halves_of_both_roles() {
    use crate::chain_storage::authority_sig::{reset_signature_memory, slh_dsa_verifications};
    let mut rig = Rig::new();
    let g = rig.genesis();
    let rows0 = rig.store.rows();
    let founders = FounderKeySet::new(vec![csecret().public()], 1).unwrap();
    let good = rig.batch(&[(4, 101, 1)], 5);
    let foundation_bad = TermError::RekeyFoundationSignature(E::BadSignature { index: 0 });
    let founder_bad = TermError::RekeyFounderSignature(E::BadSignature { index: 0 });
    for (founder, want) in [(false, &foundation_bad), (true, &founder_bad)] {
        // Bytes 0 and 63 are in the Ed25519 half; 64, 4,000 and the last in the SLH-DSA half.
        for at in [0, 63, 64, 4_000, phase1_math::HYBRID_SIGNATURE_BYTES - 1] {
            let mut b = good.clone();
            let signatures = if founder { &mut b.founder_signatures } else { &mut b.foundation_signatures };
            signatures[0].1[at] ^= 1;
            reset_signature_memory();
            let before = slh_dsa_verifications();
            assert_eq!(rig.refusal(5, &[item(&b)]), *want, "founder {founder}, byte {at}");
            if at < 64 {
                assert_eq!(slh_dsa_verifications(), before, "no SLH-DSA half while an Ed25519 half is bad (founder {founder}, byte {at})");
            }
            reset_signature_memory();
            assert_eq!(b.verify_halves(&g, &fset(), &founders), Err(want.clone()), "the offline check, founder {founder}, byte {at}");
        }
    }
    // Each role's two halves must be over the one message: the founder's SLH-DSA half of another batch is no good here.
    let other = rig.batch(&[(5, 102, 1)], 5);
    let mut b = good.clone();
    b.founder_signatures[0].1[64..].copy_from_slice(&other.founder_signatures[0].1[64..]);
    assert_eq!(rig.refusal(5, &[item(&b)]), founder_bad);
    assert_eq!(rig.store.rows(), rows0, "no refusal wrote anything");
    rig.apply(5, &[item(&good)]).expect("both halves of both roles good: applied");
}

/// **Story 23.5 (D-846): a re-key's founder half carries exactly one signature.** None is refused, two are refused before any signature is judged
/// and do not decode off the wire, and no founder set can demand two.
#[test]
fn story_23_5_a_rekey_carries_exactly_one_founder_signature() {
    use crate::chain_storage::authority_sig::{reset_signature_memory, slh_dsa_verifications};
    let second = || TestKey::from_bytes(&[11; 32]).0;
    let two_keys = || vec![csecret().public(), second().public()];
    // No set can demand two; a 1-of-2 set is legal, and either key's one signature serves.
    assert!(matches!(
        FounderKeySet::new(two_keys(), 2),
        Err(FoundationStoreError::FounderThresholdAboveItemCap { threshold: 2, max: 1 })
    ));
    let mut rig = Rig::with(1_000_000 * COIN, two_keys());
    let g = rig.genesis();
    let rows0 = rig.store.rows();
    let good = rig.batch(&[(4, 101, 1)], 5);
    assert_eq!(item(&good).to_wire().len(), 15_933 + good.reason_text.len(), "one entry, one signature a role (8,077 + r before Story 23.5)");
    let mut none = good.clone();
    none.founder_signatures.clear();
    assert!(matches!(rig.refusal(5, &[item(&none)]), TermError::RekeyFounderSignature(E::ThresholdNotMet { have: 0, need: 1 })));
    // Two VALID signatures by two founder keys.
    let mut two = good.clone();
    two.sign_founder_as(&g, 1, &second());
    assert_eq!(two.founder_signatures.len(), 2);
    let want = TermError::RekeyFounderSignature(E::TooManySignatures { have: 2, max: 1 });
    reset_signature_memory();
    let before = slh_dsa_verifications();
    assert_eq!(two.check_form(), Err(want.clone()));
    assert_eq!(rig.refusal(5, &[item(&two)]), want);
    let founders = FounderKeySet::new(two_keys(), 1).unwrap();
    assert_eq!(two.verify_halves(&g, &fset(), &founders), Err(want));
    assert_eq!(slh_dsa_verifications(), before, "refused by the count, before any signature");
    let wire = item(&two).to_wire();
    let mut input: &[u8] = &wire;
    assert!(TermItem::read_wire(&mut input).is_err(), "two founder signatures do not decode");
    assert_eq!(rig.store.rows(), rows0, "no refusal wrote anything");
    let mut by_second = good.clone();
    by_second.founder_signatures.clear();
    by_second.sign_founder_as(&g, 1, &second());
    rig.apply(5, &[item(&by_second)]).expect("one signature, by the set's second key");
}

/// **Story 23.5: the two roles are two keys, half by half.** A founder key that shares the Foundation signer's Ed25519 half, or its SLH-DSA half,
/// with both signatures valid, is refused; two keys that share neither are accepted.
#[test]
fn story_23_5_a_key_in_both_roles_is_refused_half_by_half() {
    let foundation = fsecret();
    let founder = csecret();
    let shares_ed = HybridSecret { ed_seed: foundation.ed_seed, slh_seed_material: founder.slh_seed_material };
    let shares_slh = HybridSecret { ed_seed: founder.ed_seed, slh_seed_material: foundation.slh_seed_material };
    assert_eq!(shares_ed.public()[..32], foundation.public()[..32]);
    assert_eq!(shares_slh.public()[32..], foundation.public()[32..]);
    for (what, secret) in [("the Ed25519 half", shares_ed), ("the SLH-DSA half", shares_slh), ("the whole key", fsecret())] {
        let mut rig = Rig::with(1_000_000 * COIN, vec![secret.public()]);
        let g = rig.genesis();
        let rows0 = rig.store.rows();
        let mut b = rig.batch(&[(4, 101, 1)], 5);
        b.founder_signatures.clear();
        b.sign_founder_as(&g, 0, &secret);
        let founders = FounderKeySet::new(vec![secret.public()], 1).unwrap();
        assert_eq!(b.verify_halves(&g, &fset(), &founders), Err(TermError::RekeySameKeyBothRoles), "shared: {what}");
        assert_eq!(rig.refusal(5, &[item(&b)]), TermError::RekeySameKeyBothRoles, "shared: {what}");
        assert_eq!(rig.store.rows(), rows0);
    }
    let mut rig = Rig::new();
    let b = rig.batch(&[(4, 101, 1)], 5);
    rig.apply(5, &[item(&b)]).expect("two keys sharing no half");
}

/// **Story 23.5 (malleability): signing is hedged, so one batch has many valid signatures; a second submission with other signature bytes is
/// never applied again.** In one block the one-city-once rule refuses it; once the first is applied, the record's revision does, in the same epoch and later.
#[test]
fn story_23_5_a_second_valid_signature_does_not_apply_a_rekey_twice() {
    use crate::chain_storage::authority_sig::hybrid_sign;
    let mut rig = Rig::new();
    let g = rig.genesis();
    // `not_after_epoch` 6: includable in epochs 5 and 6 (`REKEY_VALID_EPOCHS`).
    let first = rig.batch(&[(4, 101, 1)], 6);
    // `HybridSecret::sign` is memoised in this crate's test builds: sign again through `hybrid_sign`, which draws fresh randomness.
    let again = |secret: HybridSecret, digest: [u8; 32]| hybrid_sign(&secret.ed_seed, &secret.slh_seed_material, &digest);
    let mut second = first.clone();
    second.foundation_signatures = vec![(0, again(fsecret(), first.foundation_digest(&g)))];
    second.founder_signatures = vec![(0, again(csecret(), first.founder_digest(&g)))];
    assert_ne!(second.foundation_signatures[0].1[..], first.foundation_signatures[0].1[..]);
    assert_ne!(second.founder_signatures[0].1[..], first.founder_signatures[0].1[..]);
    let founders = FounderKeySet::new(vec![csecret().public()], 1).unwrap();
    assert_eq!(second.verify_halves(&g, &fset(), &founders), Ok(()), "the second signing is valid on its own");
    // Both in one block: refused whole.
    let rows0 = rig.store.rows();
    assert_eq!(rig.refusal(5, &[item(&first), item(&second)]), TermError::RekeyCityTwiceInBlock { city: 4 });
    assert_eq!(rig.store.rows(), rows0);
    rig.apply(5, &[item(&first)]).expect("the first applies");
    let (rows1, balance) = (rig.store.rows(), rig.account.balance().unwrap());
    for epoch in [5, 6] {
        assert!(matches!(rig.refusal(epoch, &[item(&second)]), TermError::RekeyRevisionNotNext { city: 4, latest: 1, got: 1 }), "epoch {epoch}");
    }
    assert_eq!((rig.store.rows(), rig.account.balance().unwrap()), (rows1, balance), "applied once, paid once");
}

/// **Story 23.5: "never re-used" is per HALF, in both constructors that take the founder set.** Two keys that share only the Ed25519 half, or only
/// the SLH-DSA half, are refused by name by the checkpoint policy and by the re-key's founder set. (Story 23.7 moved it here from `consensus/checkpoints.rs`.)
#[test]
fn story_23_5_keys_sharing_one_half_are_refused_by_both_constructors() {
    use tari_common::configuration::Network;

    use crate::consensus::checkpoints::{CheckpointPolicy, CheckpointPolicyError};
    let key = |seed: u8| TestKey::from_bytes(&[seed; 32]).verifying_key().to_bytes();
    let (a, b) = (key(1), key(2));
    let joined = |ed_of: &HybridPublicKey, slh_of: &HybridPublicKey| {
        let mut k = *slh_of;
        k[..32].copy_from_slice(&ed_of[..32]);
        k
    };
    // The control: two keys of different halves are a set.
    assert!(CheckpointPolicy::new(Network::LocalNet, vec![a, b], 1).is_ok());
    assert!(FounderKeySet::new(vec![a, b], 1).is_ok());
    for (shares, other) in [("the Ed25519 half", joined(&a, &b)), ("the SLH-DSA half", joined(&b, &a))] {
        assert!(
            matches!(CheckpointPolicy::new(Network::LocalNet, vec![a, other], 1), Err(CheckpointPolicyError::RepeatedKey(0, 1))),
            "{shares}: the checkpoint policy"
        );
        assert!(
            matches!(FounderKeySet::new(vec![a, other], 1), Err(FoundationStoreError::DuplicateSigner { first: 0, second: 1 })),
            "{shares}: the founder key set"
        );
    }
}
