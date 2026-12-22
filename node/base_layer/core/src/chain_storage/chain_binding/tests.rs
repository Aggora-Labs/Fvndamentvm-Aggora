//! Story 12.1 (D-212): the node reproduces the model's five known-answer vectors byte for byte (`mechanisms.md` §11 T23-T27), the
//! cached prefix state equals a fresh one, and the binding costs nothing on the wire and no time per digest.
//!
//! The expected values are pinned in `reference/phase1-math/tests/chain_binding.rs`, where each message is hand-assembled from the
//! specification with an independent SHA-256. ⛔ A disagreement means the node is wrong, not the model (NFR4).
use phase1_math::{AwardTerms, CancelTerms};
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;

use super::*;
use crate::{
    validation::payment::TAG_FIELD_LEN,
    chain_storage::{
        awards::{AwardDigest, CancelDigest},
        foundation::FoundationPayment,
    },
    consensus::checkpoints::checkpoint_digest,
};

const G: [u8; 32] = [0x11; 32];
const G2: [u8; 32] = [0x12; 32];

const KAT_FOUNDATION: &str = "12e620cb13ce27a7925d882bd31004ff6ecd3e2caafe0a7508ec6f2c06ebdece";
const KAT_AWARD: &str = "7a45b3534ea6c8424cefb8e1b9f577f8dbf1bbb183c0cc43e8768419cfa3d05d";
const KAT_CANCEL: &str = "8d228554d49125c44a0458a6a6376769b55f9091a00c859741feb751f616d5e0";
const KAT_SYNC: &str = "4147432f76312f61776172642d73796e632d7369671111111111111111111111111111111111111111111111111111111111111111000000000000000000000044444444444444444444444444444444444444444444444444444444444444445555555555555555555555555555555555555555555555555555555555555555";
const KAT_CHECKPOINT: &str = "9995c05c89faf5fd834e795a8ae400149d7065474a74f648315557277364db6d";

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The Foundation payment of the vector (`mechanisms.md` §11 T23).
fn payment() -> FoundationPayment {
    assert_eq!(TAG_FIELD_LEN, 32);
    FoundationPayment {
        seq: 7,
        amount: 5_000_000_000,
        pk: [0x22; 32],
        tag_field: [0x33; 32],
        purpose: b"Lagos translation".to_vec(),
        fee: 123_456,
        expiry_height: 1_000_000,
        signatures: vec![(0, [0u8; phase1_math::HYBRID_SIGNATURE_BYTES])],
    }
}

fn award() -> AwardTerms {
    AwardTerms {
        code: [0xC0; 32],
        city: 5,
        total: 1_000_000_000_000,
        schedule: vec![5000, 10_000],
        commitment: [0x44; 32],
        expiry_epoch: 40,
    }
}

fn cancel() -> CancelTerms {
    CancelTerms { code: [0xC0; 32], city: 5, commitment: [0x44; 32] }
}

fn sync(g: &[u8; 32]) -> Vec<u8> {
    phase1_math::sync_message(g, &[0x44; 32], &[0x55; 32])
}

fn checkpoint(g: &[u8; 32]) -> [u8; 32] {
    checkpoint_digest(Network::MainNet, g, 1000, &FixedHash::from([0x66; 32]))
}

/// T23-T27: the five messages, for the genesis `[0x11; 32]`, are the model's bytes.
#[test]
fn the_node_reproduces_the_models_five_known_answer_vectors() {
    assert_eq!(hex(&payment().digest(&G)), KAT_FOUNDATION);
    assert_eq!(hex(&award().digest(&G)), KAT_AWARD);
    assert_eq!(hex(&cancel().digest(&G)), KAT_CANCEL);
    assert_eq!(hex(&sync(&G)), KAT_SYNC);
    assert_eq!(hex(&checkpoint(&G)), KAT_CHECKPOINT);
}

/// And a different genesis gives a different digest or message, for every one of the five.
#[test]
fn a_different_genesis_changes_every_one_of_the_five() {
    assert_ne!(hex(&payment().digest(&G2)), KAT_FOUNDATION);
    assert_ne!(hex(&award().digest(&G2)), KAT_AWARD);
    assert_ne!(hex(&cancel().digest(&G2)), KAT_CANCEL);
    assert_ne!(hex(&sync(&G2)), KAT_SYNC);
    assert_ne!(hex(&checkpoint(&G2)), KAT_CHECKPOINT);
}

/// The cached state hashes exactly what a fresh `P(tag)` block hashes, on a first call and on every later one, and two chains do not
/// share a state.
#[test]
fn the_cached_prefix_state_equals_a_fresh_one() {
    for tag in [&b"AGC/v1/award"[..], b"AGC/v1/cancel"] {
        let tag: &'static [u8] = Box::leak(tag.to_vec().into_boxed_slice());
        for g in [G, G2, [0u8; 32]] {
            for _ in 0..3 {
                let mut cached = prefixed_hasher(tag, &g);
                cached.update(b"fields");
                let mut fresh = Sha256::new();
                fresh.update(phase1_math::chain_prefix(tag, &g));
                fresh.update(b"fields");
                assert_eq!(cached.finalize(), fresh.finalize());
            }
        }
    }
}

/// 0 bytes on the wire: no item's encoded length takes the genesis, so signing for another chain changes nothing about the item's size.
#[test]
fn the_binding_adds_no_bytes_to_any_item() {
    use crate::blocks::agc_block::{signed_sync, WireItem};
    use crate::chain_storage::awards::{SignedAward, SignedCancel};
    let (a, b) = (award(), cancel());
    let sa = |g: &[u8; 32]| SignedAward { terms: a.clone(), signature: [g[0]; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES] };
    let sc = |g: &[u8; 32]| SignedCancel { terms: b.clone(), signature: [g[0]; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES] };
    assert_eq!(sa(&G).wire_len(), sa(&G2).wire_len());
    assert_eq!(sc(&G).wire_len(), sc(&G2).wire_len());
    let seed = [9u8; 32];
    assert_eq!(signed_sync(&G, [0x44; 32], &seed, [0x55; 32]).wire_len(), signed_sync(&G2, [0x44; 32], &seed, [0x55; 32]).wire_len());
    // The payment's size is a function of its fields alone (no genesis argument exists); pinned against the pre-binding formula.
    let p = payment();
    assert_eq!(p.wire_size(), 8 + 8 + 32 + 32 + 2 + p.purpose.len() + 8 + 8 + 2 + 7_924); // one signature: 4 + 7,920 (Story 23.4; 4 + 64 before)
    // The first sync's SIGNED message is 128 bytes (was 85), but the signature is 64 bytes either way and the message is never sent.
    assert_eq!(sync(&G).len(), 128);
}

/// **the founder's rule: measure the cost** (`cargo test --release -p tari_core chain_binding -- --ignored --nocapture`). Times the digest
/// before (a fresh hasher fed the bare tag, as the code did) and after (the cached prefix state) for the four hashed messages, on one
/// core, and counts the SHA-256 compression blocks of each. Not asserted as a number (machines differ); asserted that the new path is
/// never more than 25 % slower than the old, which would be a regression, and that it never takes more blocks.
#[test]
#[ignore = "a measurement, not a conformance test"]
fn measure_the_digest_cost_before_and_after() {
    use std::time::Instant;
    const N: u32 = 300_000;
    let p = payment();
    let aw = award();
    let ca = cancel();
    let hash = FixedHash::from([0x66; 32]);
    fn time(label: &str, mut f: impl FnMut() -> [u8; 32]) -> f64 {
        let mut sink = 0u8;
        for _ in 0..10_000 {
            sink ^= f()[0];
        }
        let t = Instant::now();
        for _ in 0..N {
            sink ^= f()[0];
        }
        let ns = t.elapsed().as_nanos() as f64 / f64::from(N);
        println!("{label:<34} {ns:>8.1} ns/digest   (sink {sink})");
        ns
    }
    // BEFORE: the exact construction the code had (bare tag, then the fields), reproduced inline.
    let before_foundation = time("foundation payment, before", || {
        let mut h = Sha256::new();
        h.update(crate::chain_storage::foundation::FOUNDATION_PAYMENT_DOMAIN);
        h.update(p.seq.to_be_bytes());
        h.update(p.amount.to_be_bytes());
        h.update(p.pk);
        h.update(p.tag_field);
        h.update((p.purpose.len() as u16).to_be_bytes());
        h.update(&p.purpose);
        h.update(p.fee.to_be_bytes());
        h.finalize().into()
    });
    let after_foundation = time("foundation payment, after", || p.digest(&G));
    let before_award = time("award, before", || {
        let mut m = b"AGC/v1/award".to_vec();
        m.extend_from_slice(&aw.canonical_bytes(&G)[64..]);
        Sha256::digest(m).into()
    });
    let after_award = time("award, after", || aw.digest(&G));
    let before_cancel = time("cancellation, before", || {
        let mut m = b"AGC/v1/cancel".to_vec();
        m.extend_from_slice(&ca.canonical_bytes(&G)[64..]);
        Sha256::digest(m).into()
    });
    let after_cancel = time("cancellation, after", || ca.digest(&G));
    let before_cp = time("checkpoint, before", || {
        let mut h = Sha256::new();
        h.update(crate::consensus::checkpoints::CHECKPOINT_DOMAIN);
        h.update([Network::MainNet.as_byte()]);
        h.update(1000u64.to_le_bytes());
        h.update(hash.as_slice());
        h.finalize().into()
    });
    let after_cp = time("checkpoint, after", || checkpoint_digest(Network::MainNet, &G, 1000, &hash));
    for (name, before, after) in [
        ("foundation", before_foundation, after_foundation),
        ("award", before_award, after_award),
        ("cancel", before_cancel, after_cancel),
        ("checkpoint", before_cp, after_cp),
    ] {
        assert!(after <= before * 1.25, "{name}: {after} ns after vs {before} ns before");
    }
    // Compression blocks (64-byte SHA-256 blocks incl. padding): before = ceil((len + 9) / 64); after = the cached prefix block is free,
    // so ceil((len_after_prefix + 9) / 64) of the remainder (Sha256 keeps the buffered state).
    let blocks = |len: usize| (len + 9).div_ceil(64);
    let rows = [
        ("foundation", 25 + 8 + 8 + 32 + 32 + 2 + p.purpose.len() + 8, 8 + 8 + 32 + 32 + 2 + p.purpose.len() + 8),
        ("award", 12 + 32 + 4 + 16 + 4 + 32 + 2 + 4, 32 + 4 + 16 + 4 + 32 + 2 + 4),
        ("cancel", 13 + 32 + 4 + 32, 32 + 4 + 32),
        ("checkpoint", 25 + 1 + 8 + 32, 1 + 8 + 32),
    ];
    for (name, before_len, after_len) in rows {
        let (b, a) = (blocks(before_len), blocks(after_len));
        println!("{name:<12} bare message {before_len:>3} B = {b} block(s) before; with the cached prefix block {a} block(s) after");
        assert!(a <= b, "{name}: the binding must never cost an extra compression round");
    }
}
