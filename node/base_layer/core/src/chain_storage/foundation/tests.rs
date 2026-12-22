use super::*;
use crate::chain_storage::{authority_sig::test_keys::TestKey, key_check::usable_key};
use phase1_math::HYBRID_SIGNATURE_BYTES;
use tari_common::configuration::Network;

/// `ed ‖ slh` as one hybrid key.
fn hybrid_of(ed: [u8; 32], slh: [u8; 32]) -> SignerKey {
    let mut k = [0u8; 64];
    k[..32].copy_from_slice(&ed);
    k[32..].copy_from_slice(&slh);
    k
}

fn key(n: u8) -> SignerKey {
    // Distinct usable keys: cofactor multiples of hash-derived points, as the placeholder is, each with its own SLH-DSA half.
    for counter in 0u8..=255 {
        let mut h = Sha256::new();
        h.update(b"foundation test signer");
        h.update([n, counter]);
        let candidate: [u8; 32] = h.finalize().into();
        if let Some(p) = CompressedEdwardsY(candidate).decompress() {
            let p = p.mul_by_cofactor();
            if !p.is_small_order() {
                let slh: [u8; 32] = Sha256::new().chain_update(b"foundation test signer slh").chain_update([n]).finalize().into();
                return hybrid_of(p.compress().to_bytes(), slh);
            }
        }
    }
    unreachable!()
}

/// Matrix row 1: a fresh store holds the table, balance zero, the genesis signer set.
#[test]
fn foundation_a_fresh_store_has_balance_zero_and_the_genesis_signer_set_after_genesis() {
    let mut e = FoundationAccount::in_memory();
    assert!(!e.is_written());
    assert_eq!(e.balance(), None);
    e.write_genesis().unwrap();
    assert!(e.is_written());
    assert_eq!(e.balance(), Some(0));
    let set = e.signer_set().unwrap();
    assert_eq!(set, &FoundationSignerSet::genesis());
    assert_eq!((set.signers().len(), set.threshold()), (1, 1), "1-of-1");
}

/// Matrix row 2: written once, never rewritable, including through a fresh engine over a store that already holds it.
#[test]
fn foundation_the_genesis_writes_once_and_a_second_write_is_refused() {
    let mut e = FoundationAccount::in_memory();
    e.write_genesis().unwrap();
    assert!(matches!(e.write_genesis(), Err(FoundationStoreError::AlreadyWritten)));
    let mut stored = MemKvStore::new();
    stored.put(&SIGNERS_KEY, &FoundationSignerSet::genesis().encode()).unwrap();
    stored.put(&BALANCE_KEY, &0u128.to_be_bytes()).unwrap();
    let mut again = FoundationAccount::from_store(Box::new(stored)).unwrap();
    assert!(again.is_written());
    assert_eq!(again.balance(), Some(0));
    assert!(matches!(again.write_genesis(), Err(FoundationStoreError::AlreadyWritten)));
}

/// The stored account must be the genesis one: another signer set or a lone row is refused at open. (Story 8.4: a nonzero balance
/// is accepted only beside a settled pointer, since only a boundary makes it nonzero; `check_aligned` holds the pointer to the chain.)
#[test]
fn foundation_a_stored_account_that_is_not_the_genesis_one_is_refused_at_open() {
    let other = FoundationSignerSet::new(vec![key(1)], 1).unwrap();
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &other.encode()).unwrap();
    s.put(&BALANCE_KEY, &0u128.to_be_bytes()).unwrap();
    assert!(matches!(FoundationAccount::from_store(Box::new(s)), Err(FoundationStoreError::StoredMismatch(_))));

    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &FoundationSignerSet::genesis().encode()).unwrap();
    s.put(&BALANCE_KEY, &1u128.to_be_bytes()).unwrap();
    assert!(matches!(FoundationAccount::from_store(Box::new(s)), Err(FoundationStoreError::StoredMismatch(_))));
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &FoundationSignerSet::genesis().encode()).unwrap();
    s.put(&BALANCE_KEY, &1u128.to_be_bytes()).unwrap();
    s.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    assert_eq!(FoundationAccount::from_store(Box::new(s)).unwrap().balance(), Some(1));

    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &FoundationSignerSet::genesis().encode()).unwrap();
    assert!(matches!(FoundationAccount::from_store(Box::new(s)), Err(FoundationStoreError::PartialWrite)));
    let mut s = MemKvStore::new();
    s.put(&BALANCE_KEY, &0u128.to_be_bytes()).unwrap();
    assert!(matches!(FoundationAccount::from_store(Box::new(s)), Err(FoundationStoreError::PartialWrite)));

    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &[1, 2, 3]).unwrap();
    s.put(&BALANCE_KEY, &0u128.to_be_bytes()).unwrap();
    assert!(matches!(FoundationAccount::from_store(Box::new(s)), Err(FoundationStoreError::Malformed(_))));

    // A balance row that is not 16 bytes.
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &FoundationSignerSet::genesis().encode()).unwrap();
    s.put(&BALANCE_KEY, &0u64.to_be_bytes()).unwrap();
    assert!(matches!(FoundationAccount::from_store(Box::new(s)), Err(FoundationStoreError::Malformed(_))));
}

/// Matrix row 6: 1-of-1 is accepted, and 2-of-3 parses and stores, so m-of-n needs no format change.
#[test]
fn foundation_a_1_of_1_set_is_accepted_and_a_2_of_3_set_parses_and_stores() {
    let one = FoundationSignerSet::new(vec![key(1)], 1).unwrap();
    assert_eq!(FoundationSignerSet::parse(&one.encode()).unwrap(), one);

    let three = FoundationSignerSet::new(vec![key(1), key(2), key(3)], 2).unwrap();
    assert_eq!(three.threshold(), 2);
    let bytes = three.encode();
    assert_eq!(bytes.len(), 8 + 3 * 64);
    assert_eq!(FoundationSignerSet::parse(&bytes).unwrap(), three);

    // And it stores and reads back through the engine, with the same row layout as the 1-of-1.
    let mut e = FoundationAccount::in_memory();
    e.write_set(three.clone()).unwrap();
    assert_eq!(e.signer_set().unwrap(), &three);
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &bytes).unwrap();
    s.put(&BALANCE_KEY, &0u128.to_be_bytes()).unwrap();
    let loaded = FoundationAccount::load(Box::new(s), &three).unwrap();
    assert_eq!(loaded.signer_set().unwrap(), &three);
}

/// Matrix row 7: threshold 0, or above the signers, is rejected; so are empty, repeated and unusable sets.
#[test]
fn foundation_threshold_zero_or_above_the_signers_is_rejected() {
    assert!(matches!(FoundationSignerSet::new(vec![key(1)], 0), Err(FoundationStoreError::ThresholdZero)));
    assert!(matches!(
        FoundationSignerSet::new(vec![key(1)], 2),
        Err(FoundationStoreError::ThresholdAboveSigners { threshold: 2, signers: 1 })
    ));
    assert!(matches!(
        FoundationSignerSet::new(vec![key(1), key(2), key(3)], 4),
        Err(FoundationStoreError::ThresholdAboveSigners { .. })
    ));
    assert!(matches!(FoundationSignerSet::new(vec![], 1), Err(FoundationStoreError::NoSigners)));
    assert!(matches!(
        FoundationSignerSet::new(vec![key(1), key(1)], 1),
        Err(FoundationStoreError::DuplicateSigner { first: 0, second: 1 })
    ));
    // The identity point (small order) is no key.
    let mut identity = key(1);
    identity[..32].fill(0);
    identity[0] = 1;
    assert!(matches!(
        FoundationSignerSet::new(vec![identity], 1),
        Err(FoundationStoreError::BadSigner { index: 0, .. })
    ));
    // The same rules hold on the parse path: a stored row cannot smuggle in a set `new` refuses.
    let mut bad = FoundationSignerSet::new(vec![key(1)], 1).unwrap().encode();
    bad[..4].copy_from_slice(&0u32.to_be_bytes());
    assert!(matches!(FoundationSignerSet::parse(&bad), Err(FoundationStoreError::ThresholdZero)));
    bad[..4].copy_from_slice(&2u32.to_be_bytes());
    assert!(matches!(FoundationSignerSet::parse(&bad), Err(FoundationStoreError::ThresholdAboveSigners { .. })));
    // A header that lies about its length, in both directions.
    let good = FoundationSignerSet::new(vec![key(1)], 1).unwrap().encode();
    assert!(matches!(FoundationSignerSet::parse(&good[..good.len() - 1]), Err(FoundationStoreError::Malformed(_))));
    let mut long = good.clone();
    long.push(0);
    assert!(matches!(FoundationSignerSet::parse(&long), Err(FoundationStoreError::Malformed(_))));
}

/// The raw point of an OpenSSH `ssh-ed25519` public-key line: base64 of `string "ssh-ed25519" || string key`.
fn raw_key_of_openssh_line(line: &str) -> [u8; 32] {
    let b64 = line.split_whitespace().nth(1).expect("an OpenSSH public key line has a base64 field");
    let mut bits = 0u32;
    let mut n = 0u32;
    let mut blob = Vec::new();
    for c in b64.bytes().filter(|c| *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            other => panic!("not base64: {other}"),
        };
        bits = (bits << 6) | u32::from(v);
        n += 6;
        if n >= 8 {
            n -= 8;
            blob.push((bits >> n) as u8);
            bits &= (1 << n) - 1;
        }
    }
    let len = u32::from_be_bytes(blob[..4].try_into().unwrap()) as usize;
    assert_eq!(&blob[4..4 + len], b"ssh-ed25519");
    let rest = &blob[4 + len..];
    assert_eq!(u32::from_be_bytes(rest[..4].try_into().unwrap()), 32, "an Ed25519 key is 32 bytes");
    rest[4..36].try_into().unwrap()
}

/// ⭐ **DW-500 / D-210: the compiled Foundation key IS the key in `Public_keys/`.** The constant is read back from the committed OpenSSH
/// file by value, so a typo or a stale copy fails here by name; and it is a usable key (a canonical prime-order point), 1-of-1.
#[test]
fn foundation_genesis_signer_is_the_key_in_public_keys() {
    let file = include_str!("../../../../../../Public_keys/Mainnet_Keys/id_ed25519_foundationKey.pub");
    assert_eq!(FOUNDATION_GENESIS_SIGNER_KEY, raw_key_of_openssh_line(file), "the constant must equal Public_keys/Mainnet_Keys/id_ed25519_foundationKey.pub");
    usable_key(&FOUNDATION_GENESIS_SIGNER_KEY).expect("a usable, prime-order key");
    assert_ne!(FOUNDATION_GENESIS_SIGNER_KEY, placeholder_signer());
    let set = FoundationSignerSet::genesis_for(Network::MainNet).unwrap();
    // Story 23.4: the compiled signer is hybrid. Its Ed25519 half is the key in the file; its SLH-DSA half is the placeholder (the hash of a public label, for which
    // nobody holds a secret) until Story 23.8, so no MainNet Foundation signature verifies before then.
    assert_eq!((set.signers(), set.threshold()), (&[hybrid_of(FOUNDATION_GENESIS_SIGNER_KEY, placeholder_slh_half(Network::MainNet))][..], 1), "MainNet: 1-of-1, the real Ed25519 key beside the placeholder");
    // The checkpoint key is a DIFFERENT key (two roles, two keys): the two files must never be the same point.
    let checkpoint = raw_key_of_openssh_line(include_str!("../../../../../../Public_keys/Mainnet_Keys/id_ed25519_checkpointKey.pub"));
    assert_ne!(FOUNDATION_GENESIS_SIGNER_KEY, checkpoint, "the Foundation and the founder checkpoints use different keys");
}

/// ⭐ **D-212 §4 / Story 12.1: TestNet's Foundation signer IS the key in `Public_keys/Testnet_Keys/`**, by value, 1-of-1; it is usable,
/// it is not MainNet's, and no network but MainNet maps to MainNet's key.
#[test]
fn foundation_genesis_signer_testnet_is_the_key_in_public_keys() {
    let file = include_str!("../../../../../../Public_keys/Testnet_Keys/testnet_foundation_key.pub");
    assert_eq!(
        FOUNDATION_GENESIS_SIGNER_KEY_TESTNET,
        raw_key_of_openssh_line(file),
        "the constant must equal Public_keys/Testnet_Keys/testnet_foundation_key.pub"
    );
    usable_key(&FOUNDATION_GENESIS_SIGNER_KEY_TESTNET).expect("a usable, prime-order key");
    assert_ne!(FOUNDATION_GENESIS_SIGNER_KEY_TESTNET, FOUNDATION_GENESIS_SIGNER_KEY, "TestNet leaves the founder's real key");
    assert_ne!(FOUNDATION_GENESIS_SIGNER_KEY_TESTNET, placeholder_signer());
    let set = FoundationSignerSet::genesis_for(Network::TestNet).unwrap();
    // Story 23.4: the Ed25519 half is the file's key, the SLH-DSA half TestNet's own placeholder (nobody can sign with it until Story 23.8).
    assert_eq!((set.signers(), set.threshold()), (&[hybrid_of(FOUNDATION_GENESIS_SIGNER_KEY_TESTNET, placeholder_slh_half(Network::TestNet))][..], 1), "TestNet: 1-of-1 on its own key");
    for network in [Network::TestNet, Network::LocalNet] {
        let set = FoundationSignerSet::genesis_for(network).unwrap();
        assert!(!set.halves().any(|h| h == FOUNDATION_GENESIS_SIGNER_KEY), "{network:?} must not carry MainNet's Foundation key");
    }
}

#[test]
fn foundation_the_placeholder_genesis_signer_is_a_usable_deterministic_key() {
    let a = placeholder_signer();
    assert_eq!(a, placeholder_signer());
    usable_key(&a).unwrap();
}

// ============================================================================================================================
// Story 8.4: the epoch boundary. `settle_boundary` is the only function that changes the balance; `rollback_to` is its inverse.
// ============================================================================================================================

use phase1_math::{foundation::FoundationState, BLOCKS_PER_EPOCH as EPOCH, COIN};

fn genesis_account() -> FoundationAccount {
    let mut e = FoundationAccount::in_memory();
    e.write_genesis().unwrap();
    e
}

/// Every row the account holds, in key order: how a test compares two states byte for byte.
fn rows(e: &FoundationAccount) -> Vec<(Vec<u8>, Option<Vec<u8>>)> {
    let mut keys: Vec<Vec<u8>> = vec![SIGNERS_KEY.to_vec(), BALANCE_KEY.to_vec(), SETTLED_KEY.to_vec()];
    keys.extend((0..40u64).map(|i| journal_key(i * EPOCH).to_vec()));
    keys.into_iter().map(|k| { let v = e.store.get(&k).unwrap(); (k, v) }).collect()
}

/// The genesis block is the first boundary: the first mint, BEFORE the first decay; the credits are 300 distinct cities, each the
/// equal share; the remainder stays; and the reference model agrees to the unit.
#[test]
fn foundation_boundary_the_genesis_mints_before_it_decays_and_splits_equally() {
    let mut e = genesis_account();
    let credits = e.settle_boundary(0).unwrap();
    let mint = 3_000_000 * COIN;
    let owed = mint - mint * 995 / 1000;
    assert_eq!(owed, 15_000 * COIN, "the decay is taken OF the minted 3M, not of 0");
    assert_eq!(credits.len(), 300);
    let each = owed / 300;
    assert!(credits.iter().all(|(_, a)| *a == each));
    let distinct: std::collections::BTreeSet<u32> = credits.iter().map(|(c, _)| *c).collect();
    assert_eq!(distinct.len(), 300, "300 different cities");
    assert_eq!(e.balance(), Some(mint - each * 300), "only what was credited left; the remainder stayed");
    assert_eq!(e.tip_height(), Some(0));
    let mut model = FoundationState::new();
    model.settle_epoch(&frozen_permutation().unwrap(), 0);
    assert_eq!(e.balance(), Some(model.balance));
}

/// Any height that is not a boundary does nothing, a boundary cannot be skipped or repeated, and a refusal changes nothing.
#[test]
fn foundation_boundary_only_boundaries_in_order_once_each() {
    let mut e = genesis_account();
    assert!(matches!(e.settle_boundary(EPOCH), Err(FoundationStoreError::OutOfOrder { .. })), "the genesis boundary comes first");
    e.settle_boundary(0).unwrap();
    let before = rows(&e);
    for bad in [1, 2, EPOCH - 1, EPOCH + 1, 2 * EPOCH - 1] {
        assert!(matches!(e.settle_boundary(bad), Err(FoundationStoreError::NotABoundary(_))), "{bad}");
    }
    assert!(matches!(e.settle_boundary(0), Err(FoundationStoreError::OutOfOrder { .. })), "once each");
    assert!(matches!(e.settle_boundary(2 * EPOCH), Err(FoundationStoreError::OutOfOrder { .. })), "none skipped");
    assert_eq!(rows(&e), before, "a refusal writes nothing");
}

/// The mint falls on epochs divisible by 12 and on no other, and the balance follows the reference model through three years.
#[test]
fn foundation_boundary_mints_only_in_year_epochs_and_tracks_the_model() {
    let mut e = genesis_account();
    let perm = frozen_permutation().unwrap();
    let mut model = FoundationState::new();
    for epoch in 0..37u64 {
        let before = e.balance().unwrap();
        let credits = e.settle_boundary(epoch * EPOCH).unwrap();
        let (_, expected) = model.settle_epoch(&perm, epoch);
        let expected: Vec<(u32, u128)> = expected.iter().map(|(c, a)| (u32::from(*c), *a)).collect();
        assert_eq!(credits, expected, "epoch {epoch}");
        assert_eq!(e.balance(), Some(model.balance), "epoch {epoch}");
        if epoch % 12 != 0 {
            assert!(e.balance().unwrap() < before, "epoch {epoch}: no mint, so the balance only falls");
        }
    }
}

/// Undoing a boundary puts back every row byte for byte, and re-applying it gives the same bytes and the same credits.
#[test]
fn foundation_boundary_a_rewind_restores_exactly_and_a_reapply_is_identical() {
    let mut e = genesis_account();
    let mut snapshots = Vec::new();
    let mut credits = Vec::new();
    for epoch in 0..14u64 {
        credits.push(e.settle_boundary(epoch * EPOCH).unwrap());
        snapshots.push(rows(&e));
    }
    // Rewind across every boundary, newest first, one at a time (a state's rewind is one block per batch).
    for epoch in (1..14u64).rev() {
        e.rollback_to(epoch * EPOCH - 1).unwrap();
        assert_eq!(rows(&e), snapshots[epoch as usize - 1], "back to just after boundary {}", epoch - 1);
    }
    assert_eq!(rows(&e), snapshots[0]);
    // Re-applying every boundary gives the same credits and the same bytes.
    for epoch in 1..14u64 {
        assert_eq!(e.settle_boundary(epoch * EPOCH).unwrap(), credits[epoch as usize], "boundary {epoch}");
        assert_eq!(rows(&e), snapshots[epoch as usize], "re-applied boundary {epoch} is the same bytes");
    }
    let before = rows(&e);
    e.rollback_to(13 * EPOCH).unwrap();
    assert_eq!(rows(&e), before, "a rewind to the boundary block itself undoes nothing");
    // And a deep rewind spanning several boundaries at once is exact, in order.
    e.rollback_to(9 * EPOCH + 5).unwrap();
    assert_eq!(rows(&e), snapshots[9]);
    e.rollback_to(0).unwrap();
    assert_eq!(rows(&e), snapshots[0]);
}

/// A missing before-image is an error, not a guess.
#[test]
fn foundation_boundary_a_missing_before_image_is_refused() {
    let mut e = genesis_account();
    e.settle_boundary(0).unwrap();
    e.settle_boundary(EPOCH).unwrap();
    e.store.delete(&journal_key(EPOCH)).unwrap();
    assert!(matches!(e.rollback_to(EPOCH - 1), Err(FoundationStoreError::MissingJournalRecord(h)) if h == EPOCH));
}

/// A reload from the store gives the same account (the balance and the pointer are on disk).
#[test]
fn foundation_boundary_the_state_survives_a_reload() {
    let mut e = genesis_account();
    for epoch in 0..3u64 {
        e.settle_boundary(epoch * EPOCH).unwrap();
    }
    let (balance, tip) = (e.balance(), e.tip_height());
    let reloaded = FoundationAccount::from_store(e.store).unwrap();
    assert_eq!((reloaded.balance(), reloaded.tip_height()), (balance, tip));
    assert_eq!(tip, Some(2 * EPOCH));
}

/// The embedded permutation is the one the sha256 file pins, and is the Fisher-Yates derivation of the embedded roster.
#[test]
fn foundation_boundary_the_embedded_permutation_is_the_frozen_one() {
    let sha = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../reference/phase1-math/city_permutation.bin.sha256")).unwrap();
    assert!(sha.starts_with(PERMUTATION_SHA256));
    let roster = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../Resources/city-zone-roster.csv"));
    assert_eq!(*frozen_permutation().unwrap(), phase1_math::permutation::derive_permutation(roster));
}

/// A stored balance with no settled pointer, and a pointer that is not a boundary height, are refused at open by type.
#[test]
fn foundation_boundary_a_balance_without_a_pointer_and_a_pointer_off_a_boundary_are_refused_at_open() {
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &FoundationSignerSet::genesis().encode()).unwrap();
    s.put(&BALANCE_KEY, &5u128.to_be_bytes()).unwrap();
    assert!(matches!(FoundationAccount::from_store(Box::new(s)), Err(FoundationStoreError::StoredMismatch(_))));

    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &FoundationSignerSet::genesis().encode()).unwrap();
    s.put(&BALANCE_KEY, &5u128.to_be_bytes()).unwrap();
    s.put(&SETTLED_KEY, &(EPOCH + 1).to_be_bytes()).unwrap();
    assert!(matches!(FoundationAccount::from_store(Box::new(s)), Err(FoundationStoreError::NotABoundary(h)) if h == EPOCH + 1));
}

/// A corrupt balance row too large for the decay's `* 995` is refused by name, not a panic inside the arithmetic, and writes nothing.
#[test]
fn foundation_boundary_a_balance_too_large_to_decay_is_an_error_not_a_crash() {
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &FoundationSignerSet::genesis().encode()).unwrap();
    // Epoch 1 mints nothing, so only the multiply by 995 can overflow.
    s.put(&BALANCE_KEY, &(u128::MAX / phase1_math::STEP_NUM + 1).to_be_bytes()).unwrap();
    s.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    let mut e = FoundationAccount::from_store(Box::new(s)).unwrap();
    let before = rows(&e);
    assert!(matches!(e.settle_boundary(EPOCH), Err(FoundationStoreError::BalanceOverflow)));
    assert_eq!(rows(&e), before, "a refusal writes nothing");
}

// Story 8.6: supply accounting for the unconditional mint (D-66 §15, D-70)

/// The reported issuance is `3,000,000 AGC x year boundaries crossed`, exactly, at every epoch, however much has decayed, and it
/// equals what this store actually minted (its balance plus everything it credited to cities); a rewind gives back exactly the
/// figure of the epoch it lands on, and the figure is derived (no row of its own).
#[test]
fn supply_foundation_cumulative_issuance_is_exactly_the_mint_times_boundaries_crossed() {
    let mut e = FoundationAccount::in_memory();
    assert_eq!(e.cumulative_issuance(), None, "nothing written, nothing issued");
    e.write_genesis().unwrap();
    assert_eq!(e.cumulative_issuance(), None, "written, but no boundary settled yet");
    let mint = 3_000_000 * COIN;
    let mut credited: u128 = 0;
    for epoch in 0..(12 * 5 + 3u64) {
        credited += e.settle_boundary(epoch * EPOCH).unwrap().iter().map(|c| c.1).sum::<u128>();
        let crossed = u128::from(epoch / 12) + 1;
        assert_eq!(e.cumulative_issuance(), Some(crossed * mint), "epoch {epoch}");
        assert_eq!(e.balance().unwrap() + credited, crossed * mint, "epoch {epoch}: the store minted exactly that, held + credited");
        assert!(e.balance().unwrap() < crossed * mint, "the balance has decayed outward; the issuance has not shrunk");
    }
    let keys = rows(&e);
    e.rollback_to(13 * EPOCH).unwrap();
    assert_eq!(e.cumulative_issuance(), Some(2 * mint), "epoch 13 is past the second boundary (epoch 12)");
    e.rollback_to(11 * EPOCH).unwrap();
    assert_eq!(e.cumulative_issuance(), Some(mint));
    assert_ne!(rows(&e), keys);
    for epoch in 12..(12 * 5 + 3u64) {
        e.settle_boundary(epoch * EPOCH).unwrap();
    }
    assert_eq!(rows(&e), keys, "a re-apply is byte-identical, issuance included");
    assert_eq!(e.cumulative_issuance(), Some(6 * mint));
}

/// Story 8.5: a payment before-image that claims more payments than the account has made is `Malformed`, refused BEFORE any write:
/// the balance and the `paid` counter are untouched, and the journal row is left for the operator to see.
#[test]
fn foundation_payment_a_malformed_payment_journal_is_refused_before_any_write() {
    let mut e = genesis_account();
    let mut before = [0u8; 24];
    before[..16].copy_from_slice(&7u128.to_be_bytes());
    before[16..].copy_from_slice(&3u64.to_be_bytes());
    e.store.put(&payment_journal_key(5), &before).unwrap();
    let balance = e.balance();
    let rows_before = (rows(&e), e.store.get(&PAID_KEY).unwrap(), e.store.get(&payment_journal_key(5)).unwrap());
    assert!(matches!(e.rollback_payments_at(5), Err(FoundationStoreError::Malformed(_))));
    let rows_after = (rows(&e), e.store.get(&PAID_KEY).unwrap(), e.store.get(&payment_journal_key(5)).unwrap());
    assert_eq!(rows_after, rows_before, "nothing written");
    assert_eq!((e.paid(), e.balance()), (0, balance), "nor in memory");
}

/// A before-image that claims the block paid nothing, or whose records belong to another block, is refused before any write: an
/// undo never deletes a payment record that is not the rewound block's.
#[test]
fn foundation_payment_an_undo_deletes_only_the_rewound_blocks_records() {
    let journal = |balance: u128, paid: u64| {
        let mut before = [0u8; 24];
        before[..16].copy_from_slice(&balance.to_be_bytes());
        before[16..].copy_from_slice(&paid.to_be_bytes());
        before
    };
    // Zero payments to undo (`paid` equals the counter): a block that paid nothing writes no before-image.
    let mut e = genesis_account();
    e.store.put(&payment_journal_key(5), &journal(7, 0)).unwrap();
    let snapshot = (rows(&e), e.store.get(&payment_journal_key(5)).unwrap());
    assert!(matches!(e.rollback_payments_at(5), Err(FoundationStoreError::Malformed(_))));
    assert_eq!((rows(&e), e.store.get(&payment_journal_key(5)).unwrap()), snapshot, "nothing written");
    // One payment made, its record at height 4, but the before-image at 5 claims it: refused, the record survives.
    let mut e = genesis_account();
    let mut record = Vec::new();
    record.extend_from_slice(&4u64.to_be_bytes());
    record.extend_from_slice(&9u64.to_be_bytes());
    record.extend_from_slice(&1u64.to_be_bytes());
    record.extend_from_slice(b"work");
    e.store.put(&payment_record_key(0), &record).unwrap();
    e.store.put(&PAID_KEY, &1u64.to_be_bytes()).unwrap();
    e.written.as_mut().unwrap().paid = 1;
    e.store.put(&payment_journal_key(5), &journal(7, 0)).unwrap();
    let balance = e.balance();
    let state = |e: &FoundationAccount| {
        let get = |k: &[u8]| e.store.get(k).unwrap();
        (rows(e), get(&PAID_KEY), get(&payment_record_key(0)), get(&payment_journal_key(5)))
    };
    let snapshot = state(&e);
    assert!(matches!(e.rollback_payments_at(5), Err(FoundationStoreError::Malformed(m)) if m.contains("at Some(4)")));
    assert_eq!(state(&e), snapshot, "nothing written");
    assert_eq!((e.paid(), e.balance()), (1, balance), "nor in memory");
    // The same rows with the record at 5 undo exactly.
    record[..8].copy_from_slice(&5u64.to_be_bytes());
    e.store.put(&payment_record_key(0), &record).unwrap();
    assert!(e.rollback_payments_at(5).unwrap());
    assert_eq!((e.paid(), e.balance()), (0, Some(7)));
    assert!(e.store.get(&payment_record_key(0)).unwrap().is_none());
}

/// ⛔ The signed digest's exact bytes and the wire size's exact count (`mechanisms.md` §6.6 item 5), pinned by a known answer:
/// the director's signing tool must reproduce them byte for byte, and the fee floor and the block weight read the wire size.
/// Every other test signs with `digest()` itself, so a layout change would move signer and verifier together unseen.
#[test]
fn foundation_payment_the_signed_digest_and_the_wire_size_are_pinned_by_a_known_answer() {
    let mut pk = [0u8; 32];
    pk[24..].copy_from_slice(&3u64.to_be_bytes());
    let p = FoundationPayment {
        seq: 1,
        amount: 2,
        pk,
        tag_field: [4u8; TAG_FIELD_LEN],
        purpose: b"x".to_vec(),
        fee: 5,
        expiry_height: 9,
        signatures: vec![(0, [0u8; HYBRID_SIGNATURE_BYTES])],
    };
    // The preimage, stated field by field from §6.6 item 5: u64s and the u16 length big-endian, `pk` and `tag_field` raw.
    let g = [0x11u8; 32];
    let mut preimage = phase1_math::chain_prefix(b"AGC/v1/foundation-payment", &g).to_vec();
    preimage.extend_from_slice(&1u64.to_be_bytes());
    preimage.extend_from_slice(&2u64.to_be_bytes());
    preimage.extend_from_slice(&pk);
    preimage.extend_from_slice(&[4u8; 32]);
    preimage.extend_from_slice(&1u16.to_be_bytes());
    preimage.extend_from_slice(b"x");
    preimage.extend_from_slice(&5u64.to_be_bytes());
    preimage.extend_from_slice(&9u64.to_be_bytes());
    let expected: [u8; 32] = Sha256::digest(&preimage).into();
    assert_eq!(p.digest(&g), expected);
    let hex: String = p.digest(&g).iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, "55c5c4185363819eaf6f661bc8ba1b79ec87bc621c5ee554454dbad803a60e20");
    assert_ne!(p.digest(&[0x12u8; 32]), expected, "another chain's genesis gives another digest (D-212)");
    // seq 8 + amount 8 + pk 32 + tag 32 + purpose_len 2 + purpose 1 + fee 8 + expiry_height 8 + signature count 2 + one (index 4 + hybrid signature 7,920;
    // Story 23.4: it was 64, a 169 B payment).
    assert_eq!(p.wire_size(), 8 + 8 + 32 + 32 + 2 + 1 + 8 + 8 + 2 + 7_924);
    assert_eq!(p.wire_size(), 8_025);
    // Story 23.4: exactly 7,856 bytes more than before (169), and the floor exactly FEE_PRICE_PER_BYTE x 7,856 more.
    assert_eq!(p.fee_floor(), phase1_math::FEE_PRICE_PER_BYTE * 8_025);
    assert_eq!(p.fee_floor() - phase1_math::FEE_PRICE_PER_BYTE * 169, phase1_math::FEE_PRICE_PER_BYTE * 7_856);
}

/// ⛔ The purpose's two code-point lists, pinned in full (`mechanisms.md` §6.6 item 6): every listed code point, every range edge
/// and the neighbour just outside it. These lists are frozen at genesis, so dropping a code point, narrowing a range or
/// swapping in a Unicode property (`char::is_whitespace`, `is_control`, `is_alphanumeric`) must fail here.
#[test]
fn foundation_payment_the_purpose_code_point_lists_are_pinned_in_full() {
    const NOT_TEXT: &[(u32, u32)] = &[
        (0x0000, 0x001F),
        (0x007F, 0x009F),
        (0x061C, 0x061C),
        (0x200E, 0x200F),
        (0x2028, 0x2029),
        (0x202A, 0x202E),
        (0x2066, 0x2069),
        (0xFFF9, 0xFFFB),
    ];
    const BLANK: &[(u32, u32)] = &[
        (0x00A0, 0x00A0),
        (0x00AD, 0x00AD),
        (0x034F, 0x034F),
        (0x115F, 0x1160),
        (0x1680, 0x1680),
        (0x17B4, 0x17B5),
        (0x180B, 0x180F),
        (0x2000, 0x200D),
        (0x202F, 0x202F),
        (0x205F, 0x2064),
        (0x2800, 0x2800),
        (0x3000, 0x3000),
        (0x3164, 0x3164),
        (0xFE00, 0xFE0F),
        (0xFEFF, 0xFEFF),
        (0xFFA0, 0xFFA0),
        (0x1D173, 0x1D17A),
        (0xE0000, 0xE007F),
        (0xE0100, 0xE01EF),
    ];
    let listed = |list: &[(u32, u32)], c: u32| list.iter().any(|(lo, hi)| (*lo..=*hi).contains(&c));
    // Every code point in a range, and both neighbours of every range.
    let mut probes: Vec<u32> = Vec::new();
    for (lo, hi) in NOT_TEXT.iter().chain(BLANK) {
        probes.extend(*lo..=*hi);
        probes.extend([lo.saturating_sub(1), hi + 1]);
    }
    // ASCII in full, and characters a Unicode property would classify differently from the lists.
    probes.extend(0x00..=0x7F);
    probes.extend([0x0085, 0x00B7, 0x0300, 0x0660, 0x0E3F, 0x2010, 0x2060, 0x3001, 0xFF10, 0x1F600, 0x10FFFF]);
    for cp in probes {
        let Some(c) = char::from_u32(cp) else { continue };
        let not_text = listed(NOT_TEXT, cp);
        let blank = !not_text && ((c.is_ascii() && !c.is_ascii_alphanumeric()) || listed(BLANK, cp));
        assert_eq!(purpose_char_is_not_text(c), not_text, "U+{cp:04X} not text");
        // Blank is consulted only for characters that passed the not-text rule.
        if !not_text {
            assert_eq!(purpose_char_is_blank(c), blank, "U+{cp:04X} blank");
        }
    }
    // No code point is on both lists.
    for (lo, hi) in BLANK {
        for cp in *lo..=*hi {
            assert!(!listed(NOT_TEXT, cp), "U+{cp:04X} is on both lists");
        }
    }
}

/// Story 8.7a (D-89 §2): the account's boundaries are multiples of ITS epoch length. At 10 blocks, height 10 is the next boundary and
/// mainnet's epoch length (43,200 since Story 1.25; 21,600 at 120 s) is out of order; at mainnet's length the very same calls answer the way they did
/// before this story (`from_store` is mainnet's, byte for byte the same as `from_store_for_epoch(.., BLOCKS_PER_EPOCH)`).
#[test]
fn foundation_epoch_boundaries_are_multiples_of_the_accounts_epoch_length() {
    let mut short = FoundationAccount::from_store_for_epoch(Box::new(MemKvStore::new()), Network::LocalNet, 10).unwrap();
    short.write_genesis().unwrap();
    short.settle_boundary(0).unwrap();
    assert!(matches!(short.settle_boundary(5), Err(FoundationStoreError::NotABoundary(5))));
    assert!(matches!(short.settle_boundary(20), Err(FoundationStoreError::OutOfOrder { .. })));
    assert!(matches!(short.settle_boundary(phase1_math::BLOCKS_PER_EPOCH), Err(FoundationStoreError::OutOfOrder { .. })));
    let before = short.balance();
    short.settle_boundary(10).unwrap();
    assert_eq!(short.tip_height(), Some(10));
    assert_eq!(short.cumulative_issuance(), Some(phase1_math::foundation::cumulative_issuance(1)));
    short.rollback_to(0).unwrap();
    assert_eq!((short.tip_height(), short.balance()), (Some(0), before), "the rewind restores the balance and the pointer");

    // Mainnet: the default constructor and the explicit mainnet length are one account, and `BLOCKS_PER_EPOCH` (43,200) is the first boundary after 0.
    let mut a = FoundationAccount::in_memory();
    let mut b = FoundationAccount::from_store_for_epoch(Box::new(MemKvStore::new()), Network::LocalNet, phase1_math::BLOCKS_PER_EPOCH).unwrap();
    for acct in [&mut a, &mut b] {
        acct.write_genesis().unwrap();
        acct.settle_boundary(0).unwrap();
        assert!(matches!(acct.settle_boundary(10), Err(FoundationStoreError::NotABoundary(10))));
        acct.settle_boundary(phase1_math::BLOCKS_PER_EPOCH).unwrap();
    }
    assert_eq!((a.balance(), a.tip_height()), (b.balance(), b.tip_height()));
    assert_eq!(a.blocks_per_epoch(), 43_200, "mainnet's epoch since Story 1.25 (21,600 at 120 s)");
    assert_eq!(a.blocks_per_epoch(), phase1_math::BLOCKS_PER_EPOCH);
}

// ============================================================================================================================
// Story 8.7d (D-206): m-of-n by unit test, the 1 AGC floor, and the LocalNet signer's gate.
// ============================================================================================================================

/// A signed payment of `amount`, seq `seq`, with the signatures of the listed `(index, key)` pairs, at exactly the fee floor.
fn signed_payment(seq: u64, amount: u64, signers: &[(u32, &TestKey)]) -> FoundationPayment {
    let mut p = FoundationPayment {
        seq,
        amount,
        pk: [seq as u8 + 1; 32].map(|b| b & 0x1f),
        tag_field: [seq as u8; TAG_FIELD_LEN],
        purpose: b"Lagos translation of the wallet guide".to_vec(),
        fee: 0,
        expiry_height: 10_000,
        signatures: signers.iter().map(|(i, _)| (*i, [0u8; HYBRID_SIGNATURE_BYTES])).collect(),
    };
    p.fee = u64::try_from(p.fee_floor()).unwrap();
    let digest = p.digest(&crate::chain_storage::chain_binding::test_genesis());
    p.signatures = signers.iter().map(|(i, k)| (*i, k.sign(&digest).to_bytes())).collect();
    p
}

/// Story 17.19 (DW-566, D-829 A5): a payment's `expiry_height` is at most `height + FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS` (10,080). At the limit it is accepted (P1);
/// one past it, and `u64::MAX`, are refused by name with nothing written and no overflow (P2); at or past its expiry it is refused as before (P3).
#[test]
fn foundation_payment_expiry_window() {
    let key = TestKey::from_bytes(&[4; 32]);
    let set = FoundationSignerSet::new(vec![key.verifying_key().to_bytes()], 1).unwrap();
    let mut st = MemKvStore::new();
    st.put(&SIGNERS_KEY, &set.encode()).unwrap();
    st.put(&BALANCE_KEY, &(1_000 * COIN).to_be_bytes()).unwrap();
    st.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    let mut account = FoundationAccount::load(Box::new(st), &set).unwrap();
    let window = phase1_math::FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS;
    assert_eq!(window, 10_080);
    let with_expiry = |expiry: u64| {
        let mut p = signed_payment(0, COIN as u64, &[(0, &key)]);
        p.expiry_height = expiry;
        let digest = p.digest(&crate::chain_storage::chain_binding::test_genesis());
        p.signatures = vec![(0, key.sign(&digest).to_bytes())];
        p
    };
    let h = 100u64;
    account.check_payments(h, 1_000 * COIN, &[with_expiry(h + window)]).expect("P1: exactly height + 10,080 is accepted");
    for far in [h + window + 1, u64::MAX] {
        let r = account.check_payments(h, 1_000 * COIN, &[with_expiry(far)]);
        assert!(
            matches!(r, Err(FoundationStoreError::Payment(FoundationPaymentError::ExpiryTooFar { expiry_height, limit })) if expiry_height == far && limit == h + window),
            "P2: {far}: {r:?}"
        );
    }
    // A height near the top of u64 does not overflow: the limit saturates, and u64::MAX is then at the limit, not past it.
    let r = account.check_payments(u64::MAX - 1, 1_000 * COIN, &[with_expiry(u64::MAX)]);
    assert!(r.is_ok(), "the limit saturates: {r:?}");
    // P3: at or past the expiry is `Expired`, as before.
    let r = account.check_payments(h, 1_000 * COIN, &[with_expiry(h)]);
    assert!(matches!(r, Err(FoundationStoreError::Payment(FoundationPaymentError::Expired { .. }))), "P3: {r:?}");
    // The apply refuses it too and writes nothing.
    let paid = account.paid();
    assert!(matches!(
        account.apply_payments(h, &[with_expiry(u64::MAX)]),
        Err(FoundationStoreError::Payment(FoundationPaymentError::ExpiryTooFar { .. }))
    ));
    assert_eq!(account.paid(), paid, "nothing written");
}

/// ⭐ **m-of-n, proved by a unit test and never run live** (D-206 §1, Jean's soft dissent kept): three keys, threshold two, over
/// `FoundationSignerSet::new` and `apply_payments`. ⚠️ **No block runs this live**: every network starts 1-of-1 (and LocalNet's key is
/// the published worthless one), so the first time an m-of-n set meets a real block is MainNet. Two valid signatures pay; one does not;
/// a signature from a key outside the set, or two that repeat an index, never pays; and the balance only moves for the payment that passed.
#[test]
fn story_8_7d_two_of_three_pays_with_two_signatures_and_refuses_one_over_the_account_not_a_block() {
    let keys: Vec<TestKey> = (1..=3u8).map(|n| TestKey::from_bytes(&[n; 32])).collect();
    let set = FoundationSignerSet::new(keys.iter().map(|k| k.verifying_key().to_bytes()).collect(), 2).unwrap();
    assert_eq!((set.signers().len(), set.threshold()), (3, 2));
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &set.encode()).unwrap();
    s.put(&BALANCE_KEY, &(100 * COIN).to_be_bytes()).unwrap();
    s.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    let mut account = FoundationAccount::load(Box::new(s), &set).unwrap();
    let coin = COIN as u64;

    let one_sig = signed_payment(0, 5 * coin, &[(0, &keys[0])]);
    assert!(matches!(
        account.apply_payments(1, std::slice::from_ref(&one_sig)),
        Err(FoundationStoreError::Payment(FoundationPaymentError::ThresholdNotMet { have: 1, need: 2 }))
    ));
    assert_eq!((account.balance(), account.paid()), (Some(100 * COIN), 0), "a refused payment writes nothing");
    let stranger = TestKey::from_bytes(&[9; 32]);
    let outsider = signed_payment(0, 5 * coin, &[(0, &keys[0]), (1, &stranger)]);
    assert!(matches!(
        account.apply_payments(1, std::slice::from_ref(&outsider)),
        Err(FoundationStoreError::Payment(FoundationPaymentError::BadSignature { index: 1 }))
    ));
    // Two valid signatures, indices 0 and 2 (not contiguous) and then 1 and 2, in two payments of one block.
    let first = signed_payment(0, 5 * coin, &[(0, &keys[0]), (2, &keys[2])]);
    let second = signed_payment(1, 7 * coin, &[(1, &keys[1]), (2, &keys[2])]);
    account.apply_payments(1, &[first.clone(), second.clone()]).expect("two valid signatures pay");
    let spent = u128::from(first.amount) + u128::from(first.fee) + u128::from(second.amount) + u128::from(second.fee);
    assert_eq!((account.balance(), account.paid()), (Some(100 * COIN - spent), 2));
    // A signature does not travel: the first payment's signatures on another amount are a BadSignature, never a payment.
    let mut moved = signed_payment(2, 5 * coin, &[(0, &keys[0]), (1, &keys[1])]);
    moved.amount += 1;
    assert!(matches!(
        account.apply_payments(2, std::slice::from_ref(&moved)),
        Err(FoundationStoreError::Payment(FoundationPaymentError::BadSignature { .. }))
    ));
}

/// **D-212 / Story 12.1:** a Foundation payment signed for ANOTHER chain is `BadSignature` here, and the same payment signed for this
/// account's own chain is accepted: a TestNet payment is not a MainNet payment. Nothing else about the payment changes (its `wire_size`
/// and fee floor do not take the genesis at all).
#[test]
fn a_foundation_payment_signed_for_another_chain_is_refused() {
    let key = TestKey::from_bytes(&[4; 32]);
    let set = FoundationSignerSet::new(vec![key.verifying_key().to_bytes()], 1).unwrap();
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &set.encode()).unwrap();
    s.put(&BALANCE_KEY, &(100 * COIN).to_be_bytes()).unwrap();
    s.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    let account = FoundationAccount::load(Box::new(s), &set).unwrap();
    let own = signed_payment(0, COIN as u64, &[(0, &key)]);
    account.check_payments(1, 50 * COIN, std::slice::from_ref(&own)).expect("signed for this chain: accepted exactly as before");
    let mut foreign = own.clone();
    foreign.signatures = vec![(0, key.sign(&foreign.digest(&[0x77; 32])).to_bytes())];
    assert_eq!((foreign.wire_size(), foreign.fee_floor()), (own.wire_size(), own.fee_floor()), "0 bytes and no fee change");
    assert!(matches!(
        account.check_payments(1, 50 * COIN, std::slice::from_ref(&foreign)),
        Err(FoundationStoreError::Payment(FoundationPaymentError::BadSignature { index: 0 }))
    ));
    // Each network's account is bound to its OWN genesis: no two networks share one.
    let ids: Vec<[u8; 32]> = [Network::MainNet, Network::TestNet, Network::LocalNet].map(crate::blocks::genesis_block::agc_genesis_id).to_vec();
    assert!(ids[0] != ids[1] && ids[1] != ids[2] && ids[0] != ids[2], "three networks, three chain identities");
    assert_eq!(account.chain_genesis(), &ids[2]);
}

/// **D-212 §5 item 2 / Story 12.1: the founder checkpoint key sets are pinned to their files by value.** MainNet's set is one key whose Ed25519
/// half is `Public_keys/Mainnet_Keys/id_ed25519_checkpointKey.pub` and TestNet's one whose Ed25519 half is `Public_keys/Testnet_Keys/testnet_checkpoint_key.pub`,
/// 1-of-1 each; no other network carries MainNet's half; and the four keys (Foundation and checkpoint, on MainNet and TestNet) are all
/// distinct and usable (canonical, prime-order). Story 23.5: the SLH-DSA half is the placeholder
/// `SHA-256("AGC/v1/placeholder-founder-slh" ‖ network byte)` until Story 23.8.
#[test]
fn founder_checkpoint_keys_are_the_keys_in_public_keys_and_all_four_keys_are_distinct() {
    use tari_transaction_components::consensus::ConsensusConstants;
    let main_cp = raw_key_of_openssh_line(include_str!("../../../../../../Public_keys/Mainnet_Keys/id_ed25519_checkpointKey.pub"));
    let test_cp = raw_key_of_openssh_line(include_str!("../../../../../../Public_keys/Testnet_Keys/testnet_checkpoint_key.pub"));
    let hybrid = |ed: [u8; 32], network: Network| -> phase1_math::CityPublicKey {
        use sha2::{Digest, Sha256};
        let slh: [u8; 32] = Sha256::new().chain_update(b"AGC/v1/placeholder-founder-slh").chain_update([network.as_byte()]).finalize().into();
        [ed, slh].concat().try_into().unwrap()
    };
    assert_eq!(ConsensusConstants::founder_checkpoint_keys(Network::MainNet), &[hybrid(main_cp, Network::MainNet)][..], "MainNet: its file's key and the placeholder");
    assert_eq!(ConsensusConstants::founder_checkpoint_keys(Network::TestNet), &[hybrid(test_cp, Network::TestNet)][..], "TestNet: its file's key and the placeholder");
    assert!(ConsensusConstants::founder_checkpoint_keys(Network::TestNet).iter().all(|k| k[..32] != main_cp));
    assert!(ConsensusConstants::founder_checkpoint_keys(Network::LocalNet).iter().all(|k| k[..32] != main_cp));
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        assert_eq!(ConsensusConstants::founder_checkpoint_threshold(network), 1, "{network:?}: 1-of-1");
    }
    let four = [FOUNDATION_GENESIS_SIGNER_KEY, FOUNDATION_GENESIS_SIGNER_KEY_TESTNET, main_cp, test_cp];
    for (i, a) in four.iter().enumerate() {
        usable_key(a).unwrap_or_else(|e| panic!("key {i} is unusable: {e}"));
        for b in four.iter().skip(i + 1) {
            assert_ne!(a, b, "the four keys must be pairwise distinct");
        }
    }
}

/// `MIN_FOUNDATION_PAYMENT` and `FOUNDATION_MAX_PAYMENTS_PER_BLOCK`, by name, from the list alone (what a reorg runs before its rewind).
#[test]
fn story_8_7d_the_block_form_check_names_the_count_and_the_floor() {
    let key = TestKey::from_bytes(&[4; 32]);
    let ok = |seq| signed_payment(seq, COIN as u64, &[(0, &key)]);
    check_block_form(&[]).expect("an empty list");
    check_block_form(&[ok(0)]).expect("one at the floor");
    assert_eq!(phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK, 1, "Story 17.16, D-829 A3");
    assert_eq!(
        check_block_form(&[ok(0), ok(1)]),
        Err(FoundationPaymentError::TooManyInBlock { count: 2, max: phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK })
    );
    let under = signed_payment(0, COIN as u64 - 1, &[(0, &key)]);
    assert_eq!(
        check_block_form(&[under]),
        Err(FoundationPaymentError::BelowMinimum { amount: COIN as u64 - 1, min: phase1_math::MIN_FOUNDATION_PAYMENT })
    );
}

/// ⭐ **A default-features build cannot resolve the LocalNet signer's seed** (D-206 §1, Jean's gate). The seed's module is compiled only under
/// the `localnet-foundation-signer` feature, no default or release profile enables it, and without it the genesis signer is the
/// placeholder whatever the network. Fails by name if any of the three stops being true.
#[cfg(not(feature = "localnet-foundation-signer"))]
#[test]
fn foundation_localnet_seed_is_unreachable_in_a_default_features_build() {
    assert!(!cfg!(feature = "localnet-foundation-signer"));
    // The seed is repeated here, in a TEST, so the check is by value: no genesis set on any network holds the key it derives.
    let seed: [u8; 32] = *b"AGC-LOCALNET-WORTHLESS-FDN-KEY-1";
    let published = ed25519_dalek::SigningKey::from_bytes(&seed).verifying_key().to_bytes();
    // Story 23.4: the SLH-DSA material the same signer is derived with, repeated here too (the module that holds the label is not in this build).
    let slh_label = b"AGC/v1/localnet-foundation-slh";
    let material: [u8; 48] = sha2::Sha512::new().chain_update(slh_label).chain_update(1u32.to_le_bytes()).finalize()[..48].try_into().unwrap();
    let published_hybrid = crate::chain_storage::authority_sig::hybrid_public_of(&seed, &material);
    for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
        let set = FoundationSignerSet::genesis_for(network).expect("a default build has a genesis signer on every network");
        assert!(!set.halves().any(|h| h == published || h == published_hybrid[32..]), "{network:?}: a default-features build resolved the LocalNet seed's key");
        let want = hybrid_of(
            match network {
                Network::MainNet => FOUNDATION_GENESIS_SIGNER_KEY,
                Network::TestNet => FOUNDATION_GENESIS_SIGNER_KEY_TESTNET,
                _ => placeholder_signer(),
            },
            placeholder_slh_half(network),
        );
        assert_eq!(set.signers(), &[want], "{network:?}: The founder's real key on MainNet, TestNet's own key on TestNet (D-212), the placeholder (no private half) elsewhere");
        check_signer_feature_network(network).expect("without the feature no network is refused");
    }
    // By source: the module is declared behind the feature and no default feature enables it.
    let source = include_str!("../foundation.rs");
    let at = source.find("pub mod localnet_signer;").expect("the module declaration");
    let before = &source[..at];
    assert!(
        before.trim_end().ends_with("#[cfg(feature = \"localnet-foundation-signer\")]"),
        "the seed's module must be gated by the feature, on the line before its declaration"
    );
    let manifest = include_str!("../../../Cargo.toml");
    let default_line = manifest.lines().find(|l| l.starts_with("default = ")).expect("the default features");
    assert!(!default_line.contains("localnet-foundation-signer"), "{default_line}");
    // And the one module that holds the seed names nothing else of the crate's non-test code.
    assert!(!source.contains("AGC-LOCALNET-WORTHLESS"), "the seed's bytes belong in `localnet_signer.rs` only");
}

/// Under the feature: the LocalNet genesis signer is the published key, 1-of-1, and a payment it signs passes the account's own check.
/// (Story 16.7: not under `localnet-foundation-multisig`, whose LocalNet set is 2-of-3; `story_16_7_multisig_` tests that one.)
#[cfg(all(feature = "localnet-foundation-signer", not(feature = "localnet-foundation-multisig")))]
#[test]
fn foundation_localnet_signer_is_the_published_key_one_of_one_and_signs_a_payment_the_account_accepts() {
    let set = FoundationSignerSet::genesis_for(Network::LocalNet).unwrap();
    assert_eq!((set.signers().to_vec(), set.threshold()), (vec![localnet_signer::public_key()], 1));
    assert_eq!(FoundationSignerSet::genesis(), set);
    let mut p = FoundationPayment {
        seq: 0,
        amount: COIN as u64,
        pk: [1; 32].map(|b| b & 0x1f),
        tag_field: [7; TAG_FIELD_LEN],
        purpose: b"Lagos translation of the wallet guide".to_vec(),
        fee: 0,
        expiry_height: 10_000,
        // One signature's bytes are in the fee's size, so the placeholder is there before the floor is computed.
        signatures: vec![(0, [0u8; HYBRID_SIGNATURE_BYTES])],
    };
    p.fee = u64::try_from(p.fee_floor()).unwrap();
    localnet_signer::sign_payment(&mut p);
    let mut account = FoundationAccount::in_memory();
    account.write_genesis().unwrap();
    account.settle_boundary(0).unwrap();
    // The account's own check accepts it: the form, the floor, the sequence and the signature are all the published key's.
    assert!(matches!(
        account.check_payments(1, 1_000 * COIN, std::slice::from_ref(&p)),
        Ok(PaymentsOutcome { paid_after: 1, .. })
    ));
}

/// Under the feature, any other network is refused, by name, before anything else (the node calls this before a database opens).
#[cfg(feature = "localnet-foundation-signer")]
#[test]
fn foundation_localnet_signer_feature_refuses_every_network_but_localnet() {
    check_signer_feature_network(Network::LocalNet).expect("LocalNet is the one network that honours it");
    for network in [Network::TestNet, Network::MainNet] {
        let e = FoundationSignerSet::genesis_for(network).unwrap_err();
        assert!(matches!(e, FoundationStoreError::LocalnetSignerOffLocalnet(_)), "{network:?}: {e:?}");
        assert!(matches!(check_signer_feature_network(network), Err(FoundationStoreError::LocalnetSignerOffLocalnet(_))));
        assert!(e.to_string().contains("LocalNet"), "{e}");
    }
}

/// Story 12.9 (D-213 §3 item 5, `mechanisms.md` §6.6 item 5): a payment at its `expiry_height` is refused by name, one block earlier
/// it is accepted, and the height is inside the signed digest (so it cannot be moved without the signers).
#[test]
fn story_12_9_a_payment_at_its_expiry_height_is_refused_and_one_block_earlier_is_accepted() {
    let key = TestKey::from_bytes(&[4; 32]);
    let set = FoundationSignerSet::new(vec![key.verifying_key().to_bytes()], 1).unwrap();
    let mut st = MemKvStore::new();
    st.put(&SIGNERS_KEY, &set.encode()).unwrap();
    st.put(&BALANCE_KEY, &(1_000 * COIN).to_be_bytes()).unwrap();
    st.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    let mut account = FoundationAccount::load(Box::new(st), &set).unwrap();
    let mut p = signed_payment(0, COIN as u64, &[(0, &key)]);
    p.expiry_height = 50;
    {
        let digest = p.digest(&crate::chain_storage::chain_binding::test_genesis());
        p.signatures = vec![(0, key.sign(&digest).to_bytes())];
    }
    account.check_payments(49, 1_000 * COIN, std::slice::from_ref(&p)).expect("one block before its expiry: accepted");
    for h in [50, 51, u64::MAX] {
        assert!(
            matches!(
                account.check_payments(h, 1_000 * COIN, std::slice::from_ref(&p)),
                Err(FoundationStoreError::Payment(FoundationPaymentError::Expired { expiry_height: 50, height })) if height == h
            ),
            "height {h}"
        );
    }
    assert!(
        matches!(
            account.apply_payments(50, std::slice::from_ref(&p)),
            Err(FoundationStoreError::Payment(FoundationPaymentError::Expired { expiry_height: 50, height: 50 }))
        ),
        "the apply refuses it too, by name"
    );
    // The height is signed: moving it breaks the signature.
    let mut moved = p.clone();
    moved.expiry_height = 51;
    assert!(matches!(
        account.check_payments(49, 1_000 * COIN, std::slice::from_ref(&moved)),
        Err(FoundationStoreError::Payment(FoundationPaymentError::BadSignature { .. }))
    ));
}

// ============================================================================================================================
// Story 23.4 (D-844, D-846): the Foundation signer is hybrid. A signature needs BOTH halves; an item carries at most two; every
// Ed25519 half is checked before any SLH-DSA half is computed (DW-1572).
// ============================================================================================================================

use crate::{
    blocks::agc_block::{decode_message_items, encode_message_items},
    chain_storage::authority_sig::{reset_signature_memory, slh_dsa_verifications},
};

/// A byte of the Ed25519 half, and one of the SLH-DSA half, of a hybrid signature.
const IN_ED25519_HALF: usize = 3;
const IN_SLH_DSA_HALF: usize = 100;

/// A funded account whose genesis set is `keys` at `threshold`.
fn funded_account(keys: &[TestKey], threshold: u32) -> FoundationAccount {
    let set = FoundationSignerSet::new(keys.iter().map(|k| k.verifying_key().to_bytes()).collect(), threshold).unwrap();
    let mut s = MemKvStore::new();
    s.put(&SIGNERS_KEY, &set.encode()).unwrap();
    s.put(&BALANCE_KEY, &(100 * COIN).to_be_bytes()).unwrap();
    s.put(&SETTLED_KEY, &0u64.to_be_bytes()).unwrap();
    FoundationAccount::load(Box::new(s), &set).unwrap()
}

/// `p` with one byte of signature number `entry` changed.
fn flipped(p: &FoundationPayment, entry: usize, at: usize) -> FoundationPayment {
    let mut p = p.clone();
    p.signatures[entry].1[at] ^= 1;
    p
}

fn refused_as<T>(r: Result<T, FoundationStoreError>) -> FoundationPaymentError {
    match r {
        Err(FoundationStoreError::Payment(e)) => e,
        Err(other) => panic!("expected a payment refusal, got {other:?}"),
        Ok(_) => panic!("expected a payment refusal, got an acceptance"),
    }
}

#[test]
fn story_23_4_a_foundation_payment_needs_both_halves_of_each_signature() {
    let keys = [TestKey::from_bytes(&[21; 32]), TestKey::from_bytes(&[22; 32])];
    let mut account = funded_account(&keys, 2);
    let good = signed_payment(0, COIN as u64, &[(0, &keys[0]), (1, &keys[1])]);
    assert_eq!(good.signatures[0].1.len(), 7_920);
    for entry in 0..2 {
        for at in [IN_ED25519_HALF, IN_SLH_DSA_HALF, HYBRID_SIGNATURE_BYTES - 1] {
            let e = refused_as(account.apply_payments(1, &[flipped(&good, entry, at)]));
            assert!(matches!(e, FoundationPaymentError::BadSignature { index } if index as usize == entry), "entry {entry}, byte {at}: {e:?}");
        }
    }
    // The halves of two signers do not mix: signer 1's SLH-DSA half under signer 0's Ed25519 half.
    let mut mixed = good.clone();
    let other = mixed.signatures[1].1;
    mixed.signatures[0].1[64..].copy_from_slice(&other[64..]);
    assert!(matches!(refused_as(account.apply_payments(1, &[mixed])), FoundationPaymentError::BadSignature { index: 0 }));
    // An Ed25519 signature alone, with nothing where the SLH-DSA half goes, pays nothing.
    let mut ed_only = good.clone();
    ed_only.signatures[0].1[64..].fill(0);
    assert!(matches!(refused_as(account.apply_payments(1, &[ed_only])), FoundationPaymentError::BadSignature { index: 0 }));
    assert_eq!((account.balance(), account.paid()), (Some(100 * COIN), 0), "a refused payment writes nothing");
    account.apply_payments(1, std::slice::from_ref(&good)).expect("both halves of both signatures: paid");
    assert_eq!(account.paid(), 1);
}

#[test]
fn story_23_4_an_item_carries_at_most_two_foundation_signatures() {
    assert_eq!((MAX_FOUNDATION_SIGNATURES, MAX_SIGNERS, FOUNDATION_SIGNATURE_WIRE_BYTES), (2, 8, 7_924));
    let keys: Vec<TestKey> = (1..=9u8).map(|n| TestKey::from_bytes(&[40 + n; 32])).collect();
    let public: Vec<SignerKey> = keys.iter().map(|k| k.verifying_key().to_bytes()).collect();
    // A threshold above the two an item can carry is no set, however many signers it has; a set holds at most eight keys.
    assert!(matches!(
        FoundationSignerSet::new(public[..3].to_vec(), 3),
        Err(FoundationStoreError::ThresholdAboveItemCap { threshold: 3, max: 2 })
    ));
    FoundationSignerSet::new(public[..8].to_vec(), 2).expect("eight signers at 2");
    assert!(matches!(FoundationSignerSet::new(public.clone(), 2), Err(FoundationStoreError::TooManySigners(9))));

    // Three valid signatures of a 2-of-3 set: refused by their number, with no SLH-DSA computed.
    let mut account = funded_account(&keys[..3], 2);
    let three = signed_payment(0, COIN as u64, &[(0, &keys[0]), (1, &keys[1]), (2, &keys[2])]);
    reset_signature_memory();
    let before = slh_dsa_verifications();
    assert!(matches!(
        refused_as(account.apply_payments(1, std::slice::from_ref(&three))),
        FoundationPaymentError::TooManySignatures { have: 3, max: 2 }
    ));
    assert_eq!(slh_dsa_verifications(), before);
    assert_eq!((account.balance(), account.paid()), (Some(100 * COIN), 0));

    // The wire: a third signature is neither written nor read.
    assert!(encode_message_items(std::slice::from_ref(&three)).is_err());
    let two = signed_payment(0, COIN as u64, &[(0, &keys[0]), (1, &keys[1])]);
    let wire = encode_message_items(std::slice::from_ref(&two)).unwrap().remove(0);
    assert_eq!(wire.len(), two.wire_size());
    assert_eq!(decode_message_items::<FoundationPayment>(std::slice::from_ref(&wire)).unwrap(), vec![two.clone()]);
    let mut patched = wire.clone();
    let count_at = patched.len() - 2 * FOUNDATION_SIGNATURE_WIRE_BYTES - 2;
    assert_eq!(&patched[count_at..count_at + 2], &[2, 0]);
    patched[count_at] = 3;
    patched.extend_from_slice(&wire[wire.len() - FOUNDATION_SIGNATURE_WIRE_BYTES..]);
    assert!(decode_message_items::<FoundationPayment>(&[patched]).is_err());
    account.apply_payments(1, std::slice::from_ref(&two)).expect("two signatures pay");
}

/// DW-1572. The first entry is wholly valid and the second has a bad Ed25519 half: a rule that judged entry by entry would pay for the first
/// entry's SLH-DSA verification before it saw the junk.
#[test]
fn story_23_4_every_ed25519_half_is_checked_before_any_slh_dsa_half() {
    let keys = [TestKey::from_bytes(&[51; 32]), TestKey::from_bytes(&[52; 32])];
    let account = funded_account(&keys, 2);
    let good = signed_payment(0, COIN as u64, &[(0, &keys[0]), (1, &keys[1])]);
    reset_signature_memory();
    let before = slh_dsa_verifications();
    let e = refused_as(account.check_payments(1, 50 * COIN, &[flipped(&good, 1, IN_ED25519_HALF)]));
    assert!(matches!(e, FoundationPaymentError::BadSignature { index: 1 }), "{e:?}");
    assert_eq!(slh_dsa_verifications() - before, 0, "no SLH-DSA half was computed before every Ed25519 half passed");
    // Nor when the threshold is not met.
    let one = signed_payment(0, COIN as u64, &[(0, &keys[0])]);
    assert!(matches!(
        refused_as(account.check_payments(1, 50 * COIN, &[one])),
        FoundationPaymentError::ThresholdNotMet { have: 1, need: 2 }
    ));
    assert_eq!(slh_dsa_verifications() - before, 0);
    // The control: the counter does count, once per signature of a payment that passes.
    account.check_payments(1, 50 * COIN, std::slice::from_ref(&good)).expect("valid");
    assert_eq!(slh_dsa_verifications() - before, 2);
}

#[test]
fn story_23_4_the_signer_set_stores_hybrid_keys_and_its_placeholders_hold() {
    // The row: threshold, count, then 64 bytes a key.
    let (a, b) = (key(1), key(2));
    let set = FoundationSignerSet::new(vec![a, b], 2).unwrap();
    let row = set.encode();
    assert_eq!(row.len(), 8 + 2 * 64);
    assert_eq!((&row[..8], &row[8..72], &row[72..]), (&[0, 0, 0, 2, 0, 0, 0, 2][..], &a[..], &b[..]));
    assert_eq!(FoundationSignerSet::parse(&row).unwrap(), set);
    // The layout of 32-byte keys is refused.
    let old = [&[0, 0, 0, 1, 0, 0, 0, 1][..], &a[..32]].concat();
    assert!(matches!(FoundationSignerSet::parse(&old), Err(FoundationStoreError::Malformed(_))));
    // Each half is admitted as `usable_hybrid_key` says, and no half serves two keys.
    let mut empty_slh = a;
    empty_slh[32..].fill(0);
    let mut equal_halves = a;
    equal_halves.copy_within(..32, 32);
    for bad in [empty_slh, equal_halves] {
        assert!(matches!(FoundationSignerSet::new(vec![bad], 1), Err(FoundationStoreError::BadSigner { index: 0, .. })));
    }
    let half = |k: &SignerKey, at: usize| <[u8; 32]>::try_from(&k[at..at + 32]).unwrap();
    for reused in [hybrid_of(half(&a, 0), half(&b, 32)), hybrid_of(half(&b, 0), half(&a, 32)), hybrid_of(half(&b, 0), half(&a, 0))] {
        assert!(matches!(
            FoundationSignerSet::new(vec![a, reused], 1),
            Err(FoundationStoreError::DuplicateSigner { first: 0, second: 1 })
        ));
    }

    // MainNet and TestNet: the Ed25519 half is the existing key, the SLH-DSA half the public hash nobody can sign with (until Story 23.8).
    let placeholder = |network: Network| -> [u8; 32] {
        Sha256::new().chain_update(b"AGC/v1/placeholder-foundation-slh").chain_update([network.as_byte()]).finalize().into()
    };
    let expected = [
        (Network::MainNet, FOUNDATION_GENESIS_SIGNER_KEY),
        (Network::TestNet, FOUNDATION_GENESIS_SIGNER_KEY_TESTNET),
        (Network::LocalNet, placeholder_signer()),
    ];
    for (network, ed) in expected {
        let signer = genesis_signer_key(network);
        assert_eq!(signer, hybrid_of(ed, placeholder(network)), "{network:?}");
        assert_eq!(placeholder_slh_half(network), placeholder(network));
        FoundationSignerSet::new(vec![signer], 1).expect("a set the node can store");
    }
    assert_ne!(placeholder(Network::MainNet), placeholder(Network::TestNet));
}
