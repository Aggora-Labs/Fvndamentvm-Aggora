// Story 16.7: the signing steps beside the Foundation's digests (`sign_as`, `verify_signatures`), the signature rule's duplicate-signer guarantees,
// and (under `localnet-foundation-multisig`) the published 2-of-3 LocalNet test set meeting the account's own check.
use tari_common::configuration::Network;

use super::{term::TermDecisionSeal, *};
use crate::chain_storage::authority_sig::{test_keys::TestKey, HybridSecret};
use phase1_math::HYBRID_SIGNATURE_BYTES;

const COIN: u128 = phase1_math::COIN;
const SEEDS: [[u8; 32]; 3] = [[0x11; 32], [0x22; 32], [0x33; 32]];

/// The hybrid secrets of seed `n` (Story 23.4).
fn secret(n: usize) -> HybridSecret {
    TestKey::from_bytes(&SEEDS[n]).0
}

fn set_2_of_3() -> FoundationSignerSet {
    FoundationSignerSet::new((0..3).map(|n| secret(n).public()).collect(), 2).unwrap()
}

fn g() -> [u8; 32] {
    crate::blocks::genesis_block::agc_genesis_id(Network::LocalNet)
}

fn payment(signatures: usize) -> FoundationPayment {
    let mut p = FoundationPayment {
        seq: 0,
        amount: COIN as u64,
        pk: [1; 32].map(|b| b & 0x1f),
        tag_field: [7; TAG_FIELD_LEN],
        purpose: b"Lagos translation of the wallet guide".to_vec(),
        fee: 0,
        expiry_height: 10_000,
        signatures: (0..signatures as u32).map(|i| (i, [0u8; HYBRID_SIGNATURE_BYTES])).collect(),
    };
    p.fee = u64::try_from(p.fee_floor()).unwrap();
    p.signatures.clear();
    p
}

fn seal() -> TermDecisionSeal {
    TermDecisionSeal {
        boundary_epoch: 300,
        revision: 1,
        chunk_count: 0,
        merkle_root: term::empty_root(),
        total: 1,
        removals: Vec::new(),
        signatures: Vec::new(),
    }
}

/// `sign_as` puts each signature at its index and keeps the list sorted, replaces a repeated signer in place (never a second copy), and what it
/// signs is exactly `digest`: the result passes the node's own signature rule.
#[test]
fn story_16_7_sign_as_keeps_the_list_sorted_and_a_signer_is_one_entry() {
    let set = set_2_of_3();
    let mut p = payment(2);
    p.sign_as(&g(), 2, &secret(2));
    p.sign_as(&g(), 0, &secret(0));
    assert_eq!(p.signatures.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 2], "sorted by index whatever the signing order");
    assert_eq!(p.verify_signatures(&set, &g()), Ok(()));
    let before = p.signatures.clone();
    p.sign_as(&g(), 2, &secret(2));
    assert_eq!(p.signatures, before, "signing again at an index replaces, never appends (a test key remembers its signature)");
    // The same for a seal.
    let mut s = seal();
    s.sign_as(&g(), 1, &secret(1));
    s.sign_as(&g(), 0, &secret(0));
    assert_eq!(s.signatures.iter().map(|(i, _)| *i).collect::<Vec<_>>(), vec![0, 1]);
    assert_eq!(s.verify_signatures(&set, &g()), Ok(()));
    // A signature is for the digest it was made over: the seal's does not verify as the payment's and the payment's not as the seal's.
    let mut crossed = payment(0);
    crossed.signatures = s.signatures.clone();
    assert!(crossed.verify_signatures(&set, &g()).is_err());
    let mut crossed = seal();
    crossed.signatures = p.signatures.clone();
    assert!(crossed.verify_signatures(&set, &g()).is_err());
}

/// ⭐ **A duplicate signer never counts twice** (the I/O matrix): `[(0,s),(0,s)]` and `[(1,s1),(0,s0)]` are `SignerIndicesNotIncreasing`,
/// `[(0,s0)]` alone is `ThresholdNotMet`, a signature at an index that holds another key is `BadSignature`, and one key at two indices is not a set.
#[test]
fn story_16_7_a_duplicate_or_out_of_order_signer_is_refused_by_the_signature_rule() {
    let set = set_2_of_3();
    let digest_of = |s: &TermDecisionSeal| s.digest(&g());
    let mut base = seal();
    base.sign_as(&g(), 0, &secret(0));
    let s0 = base.signatures[0].1;
    base.sign_as(&g(), 1, &secret(1));
    let s1 = base.signatures[1].1;
    let digest = digest_of(&base);
    let judge = |list: &[(u32, [u8; HYBRID_SIGNATURE_BYTES])]| check_signature_set(&set, &digest, list);
    assert_eq!(judge(&[(0, s0), (0, s0)]), Err(FoundationPaymentError::SignerIndicesNotIncreasing { previous: 0, index: 0 }));
    assert_eq!(judge(&[(1, s1), (0, s0)]), Err(FoundationPaymentError::SignerIndicesNotIncreasing { previous: 1, index: 0 }));
    assert_eq!(judge(&[(0, s0)]), Err(FoundationPaymentError::ThresholdNotMet { have: 1, need: 2 }));
    assert_eq!(judge(&[]), Err(FoundationPaymentError::ThresholdNotMet { have: 0, need: 2 }));
    assert_eq!(judge(&[(0, s0), (1, s1)]), Ok(()));
    assert_eq!(judge(&[(0, s1), (1, s1)]), Err(FoundationPaymentError::BadSignature { index: 0 }));
    assert_eq!(judge(&[(0, s0), (3, s1)]), Err(FoundationPaymentError::SignerIndexOutOfRange { index: 3, signers: 3 }));
    let k = secret(0).public();
    assert!(matches!(FoundationSignerSet::new(vec![k, k], 1), Err(FoundationStoreError::DuplicateSigner { first: 0, second: 1 })));
    assert!(matches!(FoundationSignerSet::new(vec![k, secret(1).public(), k], 2), Err(FoundationStoreError::DuplicateSigner { first: 0, second: 2 })));
}

/// The fee is inside the digest and `wire_size` counts every signature: a 2-signature payment whose fee covers ONE is refused by name, so the fee of an
/// m-of-n payment must be fixed for `threshold` signatures before the first partial is signed.
#[test]
fn story_16_7_a_two_signature_payment_whose_fee_covers_one_is_refused() {
    let mut p = payment(0);
    p.signatures = vec![(0, [0u8; HYBRID_SIGNATURE_BYTES])];
    let one_signature_floor = p.fee_floor();
    p.fee = u64::try_from(one_signature_floor).unwrap();
    p.signatures = vec![(0, [0u8; HYBRID_SIGNATURE_BYTES]), (1, [0u8; HYBRID_SIGNATURE_BYTES])];
    assert_eq!(
        check_block_form(std::slice::from_ref(&p)),
        Err(FoundationPaymentError::FeeBelowFloor { fee: p.fee, floor: p.fee_floor(), size: p.wire_size() })
    );
    p.fee = u64::try_from(p.fee_floor()).unwrap();
    assert_eq!(check_block_form(std::slice::from_ref(&p)), Ok(()), "the floor for two signatures is accepted");
}

/// Neither signer feature is in any `default` list (the `story_12_30.rs` style), the module of the seeds is behind the feature and the second and
/// third seeds sit in `localnet_signer.rs` only.
#[test]
fn story_16_7_the_multisig_feature_is_in_no_default_list_and_its_seeds_are_in_one_gated_module() {
    for (name, manifest) in [
        ("tari_core", include_str!("../../../Cargo.toml")),
        ("agc_node", include_str!("../../../../../applications/agc_node/Cargo.toml")),
    ] {
        let default_line = manifest.lines().find(|l| l.starts_with("default = ")).expect("the default features");
        for feature in ["localnet-foundation-signer", "localnet-foundation-multisig", "localnet-checkpoint-signer"] {
            assert!(!default_line.contains(feature), "{name}: {default_line}");
        }
        assert!(manifest.contains("localnet-foundation-multisig = [\"localnet-foundation-signer\""), "{name}: the multisig feature implies the parent feature (and so every gate of it)");
    }
    let source = include_str!("../foundation.rs");
    assert!(!source.contains("AGC-LOCALNET-WORTHLESS"), "the seeds' bytes belong in `localnet_signer.rs` only");
    let module = include_str!("localnet_signer.rs");
    for (seed, gate) in [("-FDN-KEY-2", "localnet-foundation-multisig"), ("-FDN-KEY-3", "localnet-foundation-multisig")] {
        let at = module.find(seed).unwrap_or_else(|| panic!("{seed} is published in localnet_signer.rs"));
        let line_start = module[..at].rfind("\n#[cfg(").expect("a cfg line above the seed's constant");
        assert!(module[line_start..at].contains(gate), "the constant holding {seed} is gated by {gate}");
    }
    // Without any feature, no network's set holds the second or third seed's key (a default build cannot resolve them).
    #[cfg(not(feature = "localnet-foundation-signer"))]
    for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
        let set = FoundationSignerSet::genesis_for(network).unwrap();
        for seed in [b"AGC-LOCALNET-WORTHLESS-FDN-KEY-2", b"AGC-LOCALNET-WORTHLESS-FDN-KEY-3"] {
            let published = crate::chain_storage::city_keys::ed25519_public_of(seed);
            assert!(!set.halves().any(|h| h == published), "{network:?}");
        }
        assert_eq!((set.signers().len(), set.threshold()), (1, 1), "{network:?}: MainNet's, TestNet's and the placeholder set stay 1-of-1");
    }
}

/// MainNet's and TestNet's Foundation sets are 1-of-1 and are the keys in `Public_keys/`, whatever else this story adds: the multisig feature touches
/// LocalNet's test set alone. (Without any feature; under the features those networks are refused before this runs.)
#[cfg(not(feature = "localnet-foundation-signer"))]
#[test]
fn story_16_7_mainnet_and_testnet_signer_sets_are_untouched() {
    let main = FoundationSignerSet::genesis_for(Network::MainNet).unwrap();
    assert_eq!((main.signers().to_vec(), main.threshold()), (vec![genesis_signer_key(Network::MainNet)], GENESIS_THRESHOLD));
    assert_eq!(main.halves().next(), Some(FOUNDATION_GENESIS_SIGNER_KEY), "the Ed25519 half is the key in the file");
    let test = FoundationSignerSet::genesis_for(Network::TestNet).unwrap();
    assert_eq!((test.signers().to_vec(), test.threshold()), (vec![genesis_signer_key(Network::TestNet)], GENESIS_THRESHOLD));
    assert_eq!(test.halves().next(), Some(FOUNDATION_GENESIS_SIGNER_KEY_TESTNET), "the Ed25519 half is the key in the file");
}

/// ⭐ **Under `localnet-foundation-multisig` the LocalNet genesis set is 2-of-3 over three published keys, and two partials pass the account's own
/// check:** indices 0 and 2 (not contiguous) are accepted, one partial is `ThresholdNotMet`, a repeated index is `SignerIndicesNotIncreasing`, and
/// every other network is still refused before a database opens.
#[cfg(feature = "localnet-foundation-multisig")]
#[test]
fn story_16_7_multisig_the_localnet_genesis_set_is_two_of_three_and_two_partials_pass_the_account() {
    use localnet_signer::{multisig_public_keys, multisig_secrets, LOCALNET_SIGNER_SEED, LOCALNET_SIGNER_SEED_2, LOCALNET_SIGNER_SEED_3, MULTISIG_THRESHOLD};
    let [s1, s2, s3] = multisig_secrets();
    let set = FoundationSignerSet::genesis_for(Network::LocalNet).unwrap();
    assert_eq!((set.signers().to_vec(), set.threshold()), (multisig_public_keys(), 2));
    assert_eq!(MULTISIG_THRESHOLD, 2);
    assert_eq!(set.signers().len(), 3);
    assert_eq!(set.signers()[0], localnet_signer::public_key(), "index 0 is the 1-of-1 key's");
    assert_eq!(FoundationSignerSet::genesis(), set);
    // The seeds are 32 ASCII bytes, so `grep -a` finds them in a binary that carries them.
    for (seed, text) in [(LOCALNET_SIGNER_SEED, "KEY-1"), (LOCALNET_SIGNER_SEED_2, "KEY-2"), (LOCALNET_SIGNER_SEED_3, "KEY-3")] {
        assert!(seed.iter().all(u8::is_ascii_graphic) && std::str::from_utf8(&seed).unwrap().ends_with(text));
    }
    let mut account = FoundationAccount::in_memory();
    account.write_genesis().unwrap();
    account.settle_boundary(0).unwrap();
    assert_eq!(account.signer_set().unwrap(), &set);
    let make = |parts: &[(u32, &HybridSecret)]| {
        let mut p = payment(2);
        for (i, secret) in parts {
            p.sign_as(&g(), *i, secret);
        }
        p
    };
    let check = |p: &FoundationPayment| account.check_payments(1, 1_000 * COIN, std::slice::from_ref(p));
    assert!(matches!(check(&make(&[(0, &s1), (2, &s3)])), Ok(PaymentsOutcome { paid_after: 1, .. })));
    assert!(matches!(
        check(&make(&[(0, &s1)])),
        Err(FoundationStoreError::Payment(FoundationPaymentError::ThresholdNotMet { have: 1, need: 2 }))
    ));
    let mut dup = make(&[(0, &s1)]);
    dup.signatures.push(dup.signatures[0]);
    assert!(matches!(check(&dup), Err(FoundationStoreError::Payment(FoundationPaymentError::SignerIndicesNotIncreasing { .. }))));
    let mut reversed = make(&[(1, &s2), (2, &s3)]);
    reversed.signatures.reverse();
    assert!(matches!(check(&reversed), Err(FoundationStoreError::Payment(FoundationPaymentError::SignerIndicesNotIncreasing { .. }))));
    // The 1-of-1 helper signs ONE signature, which the 2-of-3 set refuses: the parent feature's 1-of-1 tests do not hold under this feature.
    let mut one = payment(2);
    localnet_signer::sign_payment(&mut one);
    assert!(matches!(check(&one), Err(FoundationStoreError::Payment(FoundationPaymentError::ThresholdNotMet { .. }))));
    // Every gate of the parent feature applies unchanged.
    for network in [Network::TestNet, Network::MainNet] {
        assert!(matches!(FoundationSignerSet::genesis_for(network), Err(FoundationStoreError::LocalnetSignerOffLocalnet(_))), "{network:?}");
    }
}

/// Under the feature the set's seeds are distinct and so are their keys (`FoundationSignerSet::new` would refuse otherwise), and a term seal signed by
/// two of them passes the seal's own rule.
#[cfg(feature = "localnet-foundation-multisig")]
#[test]
fn story_16_7_multisig_a_seal_signed_by_two_of_the_three_passes() {
    use localnet_signer::multisig_secrets;
    let [s1, s2, _] = multisig_secrets();
    let set = FoundationSignerSet::genesis_for(Network::LocalNet).unwrap();
    let mut s = seal();
    s.sign_as(&g(), 1, &s2);
    assert!(s.verify_signatures(&set, &g()).is_err(), "one of two");
    s.sign_as(&g(), 0, &s1);
    assert_eq!(s.verify_signatures(&set, &g()), Ok(()));
}
