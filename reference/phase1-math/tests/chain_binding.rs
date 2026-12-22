//! Story 12.1 (D-212, `mechanisms.md` §1.2 and §11): every signed message is bound to its chain by the 64-byte chain prefix
//! `P(tag) = tag ‖ G ‖ 0x00…`.
//!
//! The five known-answer vectors below are rebuilt BYTE BY BYTE from the specification (this file hand-assembles each message and
//! hashes it with an independent SHA-256), so they are the model's side of the conformance rule: the node's own tests reproduce
//! the same hex from its production code (`chain_storage::chain_binding::tests`). ⛔ A disagreement means the node is wrong (NFR4).
use phase1_math::{chain_prefix, sync_message, CHAIN_PREFIX_BYTES, TAG_SYNC_SIGNATURE};
use sha2::{Digest, Sha256};

/// The fixed test chain of `mechanisms.md` §11: 32 bytes of `0x11`, and a second chain to show the binding.
const G: [u8; 32] = [0x11; 32];
const G2: [u8; 32] = [0x12; 32];

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn prefix(tag: &str, g: &[u8; 32]) -> Vec<u8> {
    let mut p = tag.as_bytes().to_vec();
    p.extend_from_slice(g);
    p.resize(64, 0);
    p
}

/// The Foundation payment of the vector: seq 7, 5 AGC, pk = 0x22.., tag_field = 0x33.., purpose "Lagos translation", fee 123456, expiry_height 1_000_000.
fn foundation(g: &[u8; 32]) -> String {
    let mut m = prefix("AGC/v1/foundation-payment", g);
    m.extend_from_slice(&7u64.to_be_bytes());
    m.extend_from_slice(&5_000_000_000u64.to_be_bytes());
    m.extend_from_slice(&[0x22; 32]);
    m.extend_from_slice(&[0x33; 32]);
    let purpose = b"Lagos translation";
    m.extend_from_slice(&(purpose.len() as u16).to_be_bytes());
    m.extend_from_slice(purpose);
    m.extend_from_slice(&123_456u64.to_be_bytes());
    m.extend_from_slice(&1_000_000u64.to_be_bytes());
    hex(&Sha256::digest(&m))
}

/// The award of the vector: code 0xC0.., city 5, total 1000 AGC, expiry 40, C = 0x44.., schedule [5000, 10000].
fn award(g: &[u8; 32]) -> String {
    let mut m = prefix("AGC/v1/award", g);
    m.extend_from_slice(&[0xC0; 32]);
    m.extend_from_slice(&5u32.to_be_bytes());
    m.extend_from_slice(&1_000_000_000_000u128.to_be_bytes());
    m.extend_from_slice(&40u32.to_be_bytes());
    m.extend_from_slice(&[0x44; 32]);
    m.extend_from_slice(&2u16.to_be_bytes());
    m.extend_from_slice(&5000u16.to_be_bytes());
    m.extend_from_slice(&10_000u16.to_be_bytes());
    hex(&Sha256::digest(&m))
}

/// The cancellation of the vector: code 0xC0.., city 5, C = 0x44...
fn cancel(g: &[u8; 32]) -> String {
    let mut m = prefix("AGC/v1/cancel", g);
    m.extend_from_slice(&[0xC0; 32]);
    m.extend_from_slice(&5u32.to_be_bytes());
    m.extend_from_slice(&[0x44; 32]);
    hex(&Sha256::digest(&m))
}

/// The first sync of the vector: C = 0x44.., payee = 0x55... The message is signed raw (Ed25519 hashes it itself): 128 bytes.
fn sync(g: &[u8; 32]) -> String {
    let mut m = prefix("AGC/v1/award-sync-sig", g);
    m.extend_from_slice(&[0x44; 32]);
    m.extend_from_slice(&[0x55; 32]);
    assert_eq!(m.len(), 128);
    hex(&m)
}

/// The checkpoint of the vector: MainNet's network byte is 0xA5 (`Network::as_byte`), height 1000,
/// block hash 0x66...
fn checkpoint(g: &[u8; 32]) -> String {
    let mut m = prefix("AGC-FOUNDER-CHECKPOINT-V1", g);
    m.push(0xA5);
    m.extend_from_slice(&1000u64.to_le_bytes());
    m.extend_from_slice(&[0x66; 32]);
    hex(&Sha256::digest(&m))
}

#[test]
fn the_prefix_is_tag_then_genesis_then_zeros_in_exactly_64_bytes() {
    let p = chain_prefix(b"AGC/v1/award", &G);
    assert_eq!(p.len(), CHAIN_PREFIX_BYTES);
    assert_eq!(&p[..12], b"AGC/v1/award");
    assert_eq!(&p[12..44], &G);
    assert!(p[44..].iter().all(|b| *b == 0));
    // A 32-byte tag fills the first half exactly.
    let p = chain_prefix(&[b'T'; 32], &G);
    assert_eq!(&p[..32], &[b'T'; 32]);
    assert_eq!(&p[32..], &G);
}

#[test]
#[should_panic(expected = "at most 32 bytes")]
fn a_tag_over_32_bytes_is_refused() {
    let _ = chain_prefix(&[b'T'; 33], &G);
}

#[test]
fn every_tag_in_use_fits_and_the_sync_message_starts_with_its_prefix() {
    for tag in [
        &b"AGC/v1/foundation-payment"[..],
        b"AGC/v1/award",
        b"AGC/v1/cancel",
        TAG_SYNC_SIGNATURE,
        b"AGC-FOUNDER-CHECKPOINT-V1",
    ] {
        assert!(tag.len() <= 32, "{}", String::from_utf8_lossy(tag));
        assert_eq!(chain_prefix(tag, &G).to_vec(), prefix(std::str::from_utf8(tag).unwrap(), &G));
    }
    let m = sync_message(&G, &[0x44; 32], &[0x55; 32]);
    assert_eq!(hex(&m), sync(&G));
}

/// `mechanisms.md` §11 T23-T27. The values are pinned in the document and in the node's tests.
#[test]
fn known_answer_vectors_are_pinned_and_a_different_genesis_changes_every_one() {
    assert_eq!(foundation(&G), KAT_FOUNDATION);
    assert_eq!(award(&G), KAT_AWARD);
    assert_eq!(cancel(&G), KAT_CANCEL);
    assert_eq!(sync(&G), KAT_SYNC);
    assert_eq!(checkpoint(&G), KAT_CHECKPOINT);
    assert_ne!(foundation(&G2), KAT_FOUNDATION);
    assert_ne!(award(&G2), KAT_AWARD);
    assert_ne!(cancel(&G2), KAT_CANCEL);
    assert_ne!(sync(&G2), KAT_SYNC);
    assert_ne!(checkpoint(&G2), KAT_CHECKPOINT);
}

const KAT_FOUNDATION: &str = "12e620cb13ce27a7925d882bd31004ff6ecd3e2caafe0a7508ec6f2c06ebdece";
const KAT_AWARD: &str = "7a45b3534ea6c8424cefb8e1b9f577f8dbf1bbb183c0cc43e8768419cfa3d05d";
const KAT_CANCEL: &str = "8d228554d49125c44a0458a6a6376769b55f9091a00c859741feb751f616d5e0";
const KAT_SYNC: &str = "4147432f76312f61776172642d73796e632d7369671111111111111111111111111111111111111111111111111111111111111111000000000000000000000044444444444444444444444444444444444444444444444444444444444444445555555555555555555555555555555555555555555555555555555555555555";
const KAT_CHECKPOINT: &str = "9995c05c89faf5fd834e795a8ae400149d7065474a74f648315557277364db6d";
