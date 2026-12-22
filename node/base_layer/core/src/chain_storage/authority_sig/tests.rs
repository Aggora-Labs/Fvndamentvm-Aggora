// Copyright 2026. The AggoraCoin Project
//
// Story 23.2 (D-844, `docs/mechanisms.md` §1.5 and §11 T35-T36): the node's hybrid verifier and the hybrid key check.
// ⚠️ Every seed here is a published, worthless test seed. A failure means the code is wrong: §1.5 wins, the model is
// the tie-breaker.

use std::{
    hint::black_box,
    time::{Duration, Instant},
};

use curve25519_dalek::{
    Scalar,
    constants::{ED25519_BASEPOINT_POINT, EIGHT_TORSION},
    edwards::CompressedEdwardsY,
};
use ed25519_dalek::Verifier as _;
use sha2::{Digest, Sha256, Sha512};

use super::*;
use crate::chain_storage::key_check::usable_hybrid_key;

const MECHANISMS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../docs/mechanisms.md"));
/// §11 T35.
const KAT_PUBLIC_KEY: &str = "2dd83746e2f89831a5066d43b2a4a00cecb1ddc7f1acb976d019b1a5a3778daa8c146ed63b72ba8f109c79c19615817bc0e064b1198881c232afbbb74c1993db";
/// §11 T36.
const KAT_SIGNATURE_SHA256: &str = "471d5afabca06617ebf9c72bcd43d5866759da9f8fd455f0b340828a114fd553";

const ED_SIG: usize = HYBRID_ED25519_SIGNATURE_BYTES;

/// A signer built from published seeds, by §11 T35's rule: SHA-256 of the Ed25519 label, the first 48 bytes of SHA-512
/// of the SLH one.
struct TestSigner {
    ed: [u8; 32],
    slh: [u8; 48],
}

impl TestSigner {
    fn from_labels(ed_label: &str, slh_label: &str) -> Self {
        let mut slh = [0u8; 48];
        slh.copy_from_slice(&Sha512::digest(slh_label.as_bytes())[..48]);
        Self {
            ed: Sha256::digest(ed_label.as_bytes()).into(),
            slh,
        }
    }

    fn kat() -> Self {
        Self::from_labels("AGC/v1/test-hybrid-ed", "AGC/v1/test-hybrid-slh")
    }

    fn other() -> Self {
        Self::from_labels("AGC/v1/test-hybrid-ed-2", "AGC/v1/test-hybrid-slh-2")
    }

    fn public_key(&self) -> HybridPublicKey {
        hybrid_public_of(&self.ed, &self.slh)
    }

    fn sign(&self, msg: &[u8; 32]) -> Vec<u8> {
        hybrid_sign(&self.ed, &self.slh, msg).to_vec()
    }

    /// The Ed25519 half alone, over a message of any length.
    fn ed_sign(&self, msg: &[u8]) -> Vec<u8> {
        SigningKey::from_bytes(&self.ed).sign(msg).to_bytes().to_vec()
    }

    /// The SLH-DSA half alone, deterministic, over a message of any length under any context.
    fn slh_sign(&self, msg: &[u8], context: &[u8]) -> Vec<u8> {
        slh_signing_key(&self.slh)
            .try_sign_with_context(msg, context, None)
            .expect("signs")
            .to_bytes()
            .to_vec()
    }
}

fn verifies(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
    HybridStrict::verify(public_key, msg, signature)
}

/// The verdict, and how many times this thread reached the SLH-DSA verification while giving it.
fn counted(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> (bool, u64) {
    let before = SLH_DSA_VERIFICATIONS.with(std::cell::Cell::get);
    let verdict = verifies(public_key, msg, signature);
    (verdict, SLH_DSA_VERIFICATIONS.with(std::cell::Cell::get) - before)
}

fn join_key(ed: &[u8], slh: &[u8]) -> HybridPublicKey {
    [ed, slh].concat().try_into().expect("64 bytes")
}

fn flipped(bytes: &[u8], at: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    out[at] ^= 0x01;
    out
}

/// `len` bytes that look like nothing, a function of `label`.
fn noise(label: &str, len: usize) -> Vec<u8> {
    (0u32..)
        .flat_map(|i| Sha256::digest([label.as_bytes(), &i.to_le_bytes()[..]].concat()))
        .take(len)
        .collect()
}

/// The group order `l`, little-endian: `s + l` is the non-canonical spelling of `s`.
const L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14, 0, 0, 0, 0, 0, 0,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];

fn with_non_canonical_s(signature: &[u8]) -> Vec<u8> {
    let mut out = signature.to_vec();
    let mut carry = 0u16;
    for (i, add) in L.iter().enumerate() {
        let sum = u16::from(out[32 + i]) + u16::from(*add) + carry;
        out[32 + i] = sum as u8;
        carry = sum >> 8;
    }
    assert_eq!(carry, 0);
    out
}

/// `y = 1`: the identity, a small-order point.
fn identity() -> [u8; 32] {
    let mut out = [0u8; 32];
    out[0] = 1;
    out
}

/// `y = 1 + p`: the non-canonical spelling of the identity.
fn identity_alias() -> [u8; 32] {
    let mut out = [0xFF; 32];
    out[0] = 0xEE;
    out[31] = 0x7F;
    out
}

/// A key `A = aB` and an Ed25519 signature `(r, s = k·a)` with `r` an encoding of the identity: `s·B = identity + k·A`
/// holds, so only a rule about `R` itself can refuse it.
fn identity_r_forgery(r: [u8; 32], msg: &[u8; 32]) -> ([u8; 32], Vec<u8>) {
    let a = Scalar::from(0x0123_4567_89ab_cdefu64);
    let public = (a * ED25519_BASEPOINT_POINT).compress().to_bytes();
    let hram: [u8; 64] = Sha512::new()
        .chain_update(r)
        .chain_update(public)
        .chain_update(msg)
        .finalize()
        .into();
    let s = Scalar::from_bytes_mod_order_wide(&hram) * a;
    (public, [r, s.to_bytes()].concat())
}

#[test]
fn hybrid_strict_accepts_the_mechanisms_known_answer() {
    let row = |start: &str| {
        MECHANISMS
            .lines()
            .find(|l| l.starts_with(start))
            .unwrap_or_else(|| panic!("no row {start}"))
    };
    assert!(row("| `HYBRID_KEY_BYTES` |").contains("**64**"));
    assert!(row("| `HYBRID_SIGNATURE_BYTES` |").contains("**7 920**"));
    assert_eq!((HYBRID_KEY_BYTES, HYBRID_SIGNATURE_BYTES), (64, 7_920));
    assert!(row("| T35 |").contains(KAT_PUBLIC_KEY));
    assert!(row("| T36 |").contains(KAT_SIGNATURE_SHA256));

    let signer = TestSigner::kat();
    let pk = signer.public_key();
    assert_eq!(hex::encode(pk), KAT_PUBLIC_KEY, "T35");
    let msg: [u8; 32] = Sha256::digest(b"AGC/v1/test-hybrid-message").into();
    let signature = hybrid_sign_deterministic(&signer.ed, &signer.slh, &msg);
    assert_eq!(hex::encode(Sha256::digest(signature)), KAT_SIGNATURE_SHA256, "T36");
    assert!(verifies(&pk, &msg, &signature));
    // A hedged signature is another signature over the same message and verifies the same way.
    let hedged = signer.sign(&msg);
    assert_ne!(hedged, signature.to_vec());
    assert!(verifies(&pk, &msg, &hedged));
    // Fresh randomness each time: a signer with a constant `addrnd` would pass the two lines above.
    assert_ne!(hedged, signer.sign(&msg), "two hedged signatures over one message");

    // T36's refusals. The halves swapped; one byte short and one over.
    let (ed, slh) = signature.split_at(ED_SIG);
    assert!(!verifies(&pk, &msg, &[slh, ed].concat()), "the halves swapped");
    assert!(!verifies(&pk, &msg, &signature[..7_919]), "7,919 bytes");
    assert!(!verifies(&pk, &msg, &[&signature[..], &[0]].concat()), "7,921 bytes");
    // Every one of the 7,920 bytes of the signature, and of the 64 of the key, changed one at a time.
    for at in 0..HYBRID_KEY_BYTES {
        let key: HybridPublicKey = flipped(&pk, at).try_into().expect("64 bytes");
        assert!(!verifies(&key, &msg, &signature), "key byte {at}");
    }
    let workers = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    let refused: usize = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|worker| {
                let (pk, msg, signature) = (&pk, &msg, &signature);
                scope.spawn(move || {
                    let mut refused = 0;
                    for at in (worker..HYBRID_SIGNATURE_BYTES).step_by(workers) {
                        assert!(!verifies(pk, msg, &flipped(signature, at)), "signature byte {at}");
                        refused += 1;
                    }
                    refused
                })
            })
            .collect();
        handles
            .into_iter()
            .map(|h| h.join().expect("every altered byte is refused"))
            .sum()
    });
    assert_eq!(refused, 7_920);
}

#[test]
fn hybrid_strict_refuses_every_malformed_key_and_signature() {
    let signer = TestSigner::kat();
    let pk = signer.public_key();
    let msg = [0x5A; 32];
    let good = signer.sign(&msg);
    assert!(verifies(&pk, &msg, &good));
    let (ed, slh) = good.split_at(ED_SIG);
    let (pk_ed, pk_slh) = pk.split_at(HYBRID_ED25519_KEY_BYTES);

    // Wrong lengths.
    for n in [0, 63, 64, 7_856, 7_919] {
        assert!(!verifies(&pk, &msg, &good[..n]), "a {n}-byte signature");
    }
    assert!(
        !verifies(&pk, &msg, &[good.as_slice(), &[0]].concat()),
        "a 7,921-byte signature"
    );
    // A message that is not 32 bytes, even when both halves really sign it.
    for n in [0usize, 31, 33] {
        let m = vec![0x5A; n];
        let both = [signer.ed_sign(&m), signer.slh_sign(&m, HYBRID_CONTEXT)].concat();
        assert!(!verifies(&pk, &m, &both), "a {n}-byte message");
    }
    // Halves swapped, in the signature and in the key; equal halves of a key.
    assert!(!verifies(&pk, &msg, &[slh, ed].concat()), "signature halves swapped");
    assert!(!verifies(&join_key(pk_slh, pk_ed), &msg, &good), "key halves swapped");
    assert!(
        !verifies(&join_key(pk_ed, pk_ed), &msg, &good),
        "equal halves (Ed25519)"
    );
    assert!(
        !verifies(&join_key(pk_slh, pk_slh), &msg, &good),
        "equal halves (SLH-DSA)"
    );
    // One half of the key another signer's; a zero SLH-DSA half.
    let other = TestSigner::other().public_key();
    assert!(
        !verifies(&join_key(&other[..32], pk_slh), &msg, &good),
        "another Ed25519 key"
    );
    assert!(
        !verifies(&join_key(pk_ed, &other[32..]), &msg, &good),
        "another SLH-DSA key"
    );
    assert!(!verifies(&join_key(pk_ed, &[0; 32]), &msg, &good), "a zero SLH-DSA key");
    // The SLH-DSA half signed under no context or another one.
    for context in [&b""[..], b"AGC/v1/authoritY"] {
        let sig = [ed, &signer.slh_sign(&msg, context)].concat();
        assert!(!verifies(&pk, &msg, &sig), "SLH-DSA under context {context:?}");
    }
    // An Ed25519 key that is no point.
    assert!(
        !verifies(&join_key(&[0x02; 32], pk_slh), &msg, &good),
        "an undecodable Ed25519 key"
    );

    // The strict rules of the Ed25519 half, each with a REAL SLH-DSA half, so only the Ed25519 half can be what
    // refuses. A small-order key: R = identity, s = 0 satisfies the plain equation for every message.
    let mut forged = [0u8; 64];
    forged[0] = 1;
    let lax = |key: &[u8; 32], sig: &[u8]| {
        VerifyingKey::from_bytes(key)
            .expect("decodes")
            .verify(&msg, &Signature::from_slice(sig).expect("64 bytes"))
            .is_ok()
    };
    assert!(lax(&identity(), &forged), "premise: the lax check takes it");
    assert!(
        !verifies(&join_key(&identity(), pk_slh), &msg, &[&forged[..], slh].concat()),
        "small-order key"
    );
    // A small-order R under a good key.
    let (key, signature) = identity_r_forgery(identity(), &msg);
    assert!(lax(&key, &signature), "premise: the lax check takes a small-order R");
    assert!(
        !verifies(&join_key(&key, pk_slh), &msg, &[signature.as_slice(), slh].concat()),
        "small-order R"
    );
    // A non-canonical R (the identity spelled y = 1 + p), with the `s` that matches those very bytes.
    let (key, signature) = identity_r_forgery(identity_alias(), &msg);
    assert!(
        !verifies(&join_key(&key, pk_slh), &msg, &[signature.as_slice(), slh].concat()),
        "non-canonical R"
    );
    // A non-canonical s: the valid one plus the group order.
    assert!(!verifies(&pk, &msg, &with_non_canonical_s(&good)), "non-canonical s");
}

#[test]
fn hybrid_strict_never_runs_slh_dsa_after_an_ed25519_failure() {
    let signer = TestSigner::kat();
    let pk = signer.public_key();
    let (pk_ed, pk_slh) = pk.split_at(HYBRID_ED25519_KEY_BYTES);
    let msg = [0x5A; 32];
    let good = signer.sign(&msg);
    let (ed, slh) = good.split_at(ED_SIG);

    // The seam counts: a valid signature runs SLH-DSA once, and so does a COPIED Ed25519 half with junk after it
    // (DW-1571).
    assert_eq!(counted(&pk, &msg, &good), (true, 1));
    let junk = noise("AGC/v1/test-hybrid-junk", HYBRID_SLH_DSA_SIGNATURE_BYTES);
    assert_eq!(
        counted(&pk, &msg, &[ed, &junk].concat()),
        (false, 1),
        "the order does not spare a copied Ed25519 half"
    );

    // Every refusal before the SLH-DSA half, each with the REAL SLH-DSA half behind it: zero calls.
    for (why, bad_ed) in [
        ("a flipped R", flipped(ed, 0)),
        ("a flipped s", flipped(ed, 32)),
        ("another key", TestSigner::other().ed_sign(&msg)),
        ("another message", signer.ed_sign(&[0x5B; 32])),
        ("zeros", vec![0; 64]),
        ("noise", noise("AGC/v1/test-hybrid-junk-ed", 64)),
        ("a non-canonical s", with_non_canonical_s(ed)),
    ] {
        assert_eq!(
            counted(&pk, &msg, &[bad_ed.as_slice(), slh].concat()),
            (false, 0),
            "{why}"
        );
    }
    let mut forged = [0u8; 64];
    forged[0] = 1;
    assert_eq!(
        counted(&join_key(&identity(), pk_slh), &msg, &[&forged[..], slh].concat()),
        (false, 0),
        "small-order key"
    );
    assert_eq!(
        counted(&join_key(&[0x02; 32], pk_slh), &msg, &good),
        (false, 0),
        "an undecodable key"
    );
    assert_eq!(
        counted(&join_key(pk_ed, pk_ed), &msg, &good),
        (false, 0),
        "equal halves"
    );
    assert_eq!(counted(&pk, &msg, &good[..7_919]), (false, 0), "a short signature");
    assert_eq!(
        counted(&pk, &msg, &[good.as_slice(), &[0]].concat()),
        (false, 0),
        "a long signature"
    );
    assert_eq!(counted(&pk, &msg[..31], &good), (false, 0), "a short message");
}

/// The median of `rounds` timed batches of each of the two checks, taken turn and turn about so a loaded machine slows
/// both alike.
fn medians(mut plain: impl FnMut() -> bool, mut hybrid: impl FnMut() -> bool) -> (Duration, Duration) {
    const ROUNDS: usize = 201;
    const BATCH: usize = 16;
    let time = |check: &mut dyn FnMut() -> bool| {
        let started = Instant::now();
        for _ in 0..BATCH {
            assert!(!black_box(check()), "every check here is a refusal");
        }
        started.elapsed()
    };
    let (mut a, mut b) = (Vec::with_capacity(ROUNDS), Vec::with_capacity(ROUNDS));
    for round in 0..ROUNDS {
        if round % 2 == 0 {
            a.push(time(&mut plain));
            b.push(time(&mut hybrid));
        } else {
            b.push(time(&mut hybrid));
            a.push(time(&mut plain));
        }
    }
    a.sort_unstable();
    b.sort_unstable();
    (a[ROUNDS / 2], b[ROUNDS / 2])
}

#[test]
fn hybrid_strict_junk_costs_at_most_twice_an_ed25519_refusal() {
    let signer = TestSigner::kat();
    let pk = signer.public_key();
    let ed_key: [u8; 32] = pk[..32].try_into().expect("32 bytes");
    let msg = [0x5A; 32];
    // Two junk hybrid signatures. The first Ed25519 half is well formed and wrong (a real signature over another
    // message), so its refusal runs the whole Ed25519 equation: the dearest junk a sender without a valid half can
    // offer. The second is noise.
    for (why, bad_ed) in [
        ("a well-formed wrong Ed25519 half", signer.ed_sign(&[0x5B; 32])),
        ("noise", noise("AGC/v1/test-hybrid-junk-ed", 64)),
    ] {
        let junk = [
            bad_ed.as_slice(),
            &noise("AGC/v1/test-hybrid-junk", HYBRID_SLH_DSA_SIGNATURE_BYTES),
        ]
        .concat();
        let bad_ed: [u8; 64] = bad_ed.try_into().expect("64 bytes");
        assert_eq!(counted(&pk, &msg, &junk), (false, 0));
        // The plain Ed25519 refusal of the very same 64 bytes: decode the key, then `verify_strict`.
        let (plain, hybrid) = medians(
            || {
                VerifyingKey::from_bytes(black_box(&ed_key))
                    .expect("a key")
                    .verify_strict(black_box(&msg), &Signature::from_bytes(black_box(&bad_ed)))
                    .is_ok()
            },
            || verifies(black_box(&pk), black_box(&msg), black_box(&junk)),
        );
        // For the noise half the plain refusal can be very cheap (it may stop at decoding); the bound holds either way.
        assert!(
            hybrid <= plain * 2,
            "{why}: a junk hybrid refusal took {hybrid:?}, a plain Ed25519 refusal {plain:?}"
        );
    }
}

#[test]
fn usable_hybrid_key_refuses_equal_halves_and_a_bad_ed25519_half() {
    let pk = TestSigner::kat().public_key();
    let (ed, slh) = pk.split_at(HYBRID_ED25519_KEY_BYTES);
    assert_eq!(usable_hybrid_key(&pk), Ok(()));
    // Any 32 bytes but all zero are an SLH-DSA half; one bit apart from the Ed25519 half is apart.
    for half in [[0xFF; 32], identity()] {
        assert_eq!(usable_hybrid_key(&join_key(ed, &half)), Ok(()), "SLH-DSA half {half:?}");
    }
    assert_eq!(usable_hybrid_key(&join_key(ed, &flipped(ed, 31))), Ok(()));
    assert_eq!(usable_hybrid_key(&join_key(ed, ed)), Err("the two halves are equal"));
    assert_eq!(
        usable_hybrid_key(&join_key(ed, &[0; 32])),
        Err("the SLH-DSA half is all zero")
    );

    // The Ed25519 half, held to `usable_key`: no point, small order, a non-canonical spelling, mixed order.
    let point = CompressedEdwardsY(ed.try_into().expect("32 bytes"))
        .decompress()
        .expect("a point");
    let mixed = (point + EIGHT_TORSION[1]).compress().to_bytes();
    assert!(
        VerifyingKey::from_bytes(&mixed).is_ok(),
        "premise: the signature library takes a mixed-order key"
    );
    for (why, bad) in [
        ("no point", [0x02; 32]),
        ("identity", identity()),
        ("non-canonical", identity_alias()),
        ("mixed order", mixed),
    ] {
        assert!(usable_hybrid_key(&join_key(&bad, slh)).is_err(), "{why}");
    }
}

/// The model's scheme, as `reference/phase1-math/tests/hybrid_signature.rs` writes `HybridScheme`: the model's rule
/// (`verify_hybrid`) over its own two halves, written here apart from the node's.
fn model_verifies(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
    phase1_math::verify_hybrid(
        public_key,
        msg,
        signature,
        |key, msg, signature| {
            let Ok(key) = VerifyingKey::from_bytes(key) else {
                return false;
            };
            key.verify_strict(msg, &Signature::from_bytes(signature)).is_ok()
        },
        |key, context, msg, signature| {
            let (Ok(key), Ok(signature)) = (
                SlhVerifyingKey::<Sha2_128s>::try_from(key.as_slice()),
                SlhSignature::<Sha2_128s>::try_from(signature.as_slice()),
            ) else {
                return false;
            };
            key.try_verify_with_context(msg, context, &signature).is_ok()
        },
    )
}

const MODEL_MESSAGES: usize = 50;
const VARIANTS: usize = 20;

struct Signed {
    signer: TestSigner,
    key: HybridPublicKey,
    msg: [u8; 32],
    signature: Vec<u8>,
}

/// Variant `v` of case `i`: the key, message and signature to judge, and the verdict §1.5 gives.
fn variant(all: &[Signed], i: usize, v: usize) -> (HybridPublicKey, Vec<u8>, Vec<u8>, bool) {
    let c = &all[i];
    let next = &all[(i + 1) % all.len()];
    let (ed, slh) = c.signature.split_at(ED_SIG);
    let (mut key, mut msg, mut sig) = (c.key, c.msg.to_vec(), c.signature.clone());
    let slh_at = ED_SIG + (i * 397 + v) % HYBRID_SLH_DSA_SIGNATURE_BYTES;
    match v {
        0 => return (key, msg, sig, true),
        1 => sig = flipped(&sig, i % 32),
        2 => sig = flipped(&sig, 32 + i % 31),
        3 => sig = flipped(&sig, ED_SIG + i % 16),
        4 => sig = flipped(&sig, slh_at),
        5 => sig = flipped(&sig, HYBRID_SIGNATURE_BYTES - 1),
        6 => msg = flipped(&msg, i % 32),
        7 => key = flipped(&key, i % 32).try_into().expect("64 bytes"),
        8 => key = flipped(&key, 32 + i % 32).try_into().expect("64 bytes"),
        9 => sig.truncate((i * 157) % HYBRID_SIGNATURE_BYTES),
        10 => sig.push(i as u8),
        11 => sig = [slh, ed].concat(),
        12 => key = join_key(&c.key[32..], &c.key[..32]),
        13 => key = join_key(&c.key[..32], &c.key[..32]),
        14 => sig = [next.signer.ed_sign(&c.msg).as_slice(), slh].concat(),
        15 => sig = [ed, &next.signature[ED_SIG..]].concat(),
        16 => sig = [ed, &[0; HYBRID_SLH_DSA_SIGNATURE_BYTES]].concat(),
        17 => sig = [&[0; ED_SIG][..], slh].concat(),
        18 => msg.truncate(31),
        19 => sig = with_non_canonical_s(&sig),
        _ => unreachable!("there are {VARIANTS} variants"),
    }
    (key, msg, sig, false)
}

#[test]
fn hybrid_strict_agrees_with_the_model_on_1000_generated_cases() {
    let workers = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    // Signing is the slow half: 50 key pairs and signatures (hedged, so no run repeats the last one's bytes), spread
    // over the cores.
    let make = |i: usize| {
        let signer = TestSigner::from_labels(
            &format!("AGC/v1/test-hybrid-node-ed-{i}"),
            &format!("AGC/v1/test-hybrid-node-slh-{i}"),
        );
        let msg: [u8; 32] = Sha256::digest(format!("AGC/v1/test-hybrid-node-message-{i}").as_bytes()).into();
        let (key, signature) = (signer.public_key(), signer.sign(&msg));
        Signed {
            signer,
            key,
            msg,
            signature,
        }
    };
    let mut all: Vec<(usize, Signed)> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..workers)
            .map(|w| {
                scope.spawn(move || {
                    (w..MODEL_MESSAGES)
                        .step_by(workers)
                        .map(|i| (i, make(i)))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        handles.into_iter().flat_map(|h| h.join().expect("signs")).collect()
    });
    all.sort_by_key(|(i, _)| *i);
    let all: Vec<Signed> = all.into_iter().map(|(_, s)| s).collect();

    let (mut cases, mut accepted) = (0, 0);
    for i in 0..all.len() {
        for v in 0..VARIANTS {
            let (key, msg, sig, want) = variant(&all, i, v);
            let node = verifies(&key, &msg, &sig);
            assert_eq!(
                node,
                model_verifies(&key, &msg, &sig),
                "case {i}, variant {v}: the node and the model part"
            );
            assert_eq!(node, want, "case {i}, variant {v}: not §1.5's verdict");
            cases += 1;
            accepted += usize::from(node);
        }
    }
    assert_eq!((cases, accepted), (1_000, MODEL_MESSAGES));
}

// ----------------------------------------------------------------------------------------------------------------------------
// Story 23.3 (DW-1577), after review: the memory of signatures that passed. Each test empties this thread's memory first (the seam is per thread).

/// ⭐ A refusal is never remembered: a signature that fails is refused again on a second offer, and checked in full both times.
#[test]
fn story_23_3_a_refused_signature_is_refused_again_and_never_remembered() {
    reset_signature_memory();
    let (signer, msg) = (TestSigner::kat(), [9u8; 32]);
    let public = signer.public_key();
    // The SLH-DSA half is corrupted: the Ed25519 half passes, so the SLH-DSA check is reached each time.
    let bad = flipped(&signer.sign(&msg), HYBRID_ED25519_SIGNATURE_BYTES + 5);
    let slh = || SLH_DSA_VERIFICATIONS.with(std::cell::Cell::get);
    let before = slh();
    assert!(!verify_remembered(&public, &msg, &bad));
    assert!(!verify_remembered(&public, &msg, &bad), "refused again on a second offer");
    assert_eq!(slh() - before, 2, "both offers were checked in full: a failure is never a hit");
    assert_eq!(signature_memory_len(), 0, "and nothing was remembered");
}

/// ⭐ A signature remembered under key A is not accepted under key B (the memory's key covers the public key), and is checked in full.
#[test]
fn story_23_3_a_signature_remembered_under_one_key_is_not_accepted_under_another() {
    reset_signature_memory();
    let (a, b, msg) = (TestSigner::kat(), TestSigner::other(), [3u8; 32]);
    let sig = a.sign(&msg);
    let slh = || SLH_DSA_VERIFICATIONS.with(std::cell::Cell::get);
    let before = slh();
    assert!(verify_remembered(&a.public_key(), &msg, &sig));
    assert_eq!(signature_memory_len(), 1);
    assert!(verify_remembered(&a.public_key(), &msg, &sig), "under key A the second offer is a hit");
    assert_eq!(slh() - before, 1, "one verification for the two offers under A");
    let hits = signature_memory_stats().hits;
    // Key B: the Ed25519 half refuses (a signature by A's seed under B's key), so no hit, and the verdict is the verifier's.
    assert!(!verify_remembered(&b.public_key(), &msg, &sig), "the same bytes under key B are refused");
    assert_eq!(signature_memory_stats().hits, hits, "and that was no hit");
    assert_eq!(signature_memory_len(), 1, "nothing was added for B");
}

/// ⭐ The memory is bounded: after more than `SIGNATURE_MEMORY_ENTRIES` passes it holds at most that many, the oldest gone and the newest kept. (The passes are
/// inserted through `remember`, the one place `verify_remembered` writes: an SLH-DSA signature costs about a second to make.)
#[test]
fn story_23_3_the_signature_memory_never_holds_more_than_its_bound() {
    reset_signature_memory();
    let key_of = |i: u32| -> [u8; 32] { Sha256::digest(i.to_le_bytes()).into() };
    let total = SIGNATURE_MEMORY_ENTRIES as u32 + 100;
    with_memory(|table| {
        for i in 0..total {
            remember(table, key_of(i));
            assert!(table.by_key.len() <= SIGNATURE_MEMORY_ENTRIES && table.by_key.len() == table.by_tick.len());
        }
        assert_eq!(table.by_key.len(), SIGNATURE_MEMORY_ENTRIES, "full, not over");
        assert!(!table.by_key.contains_key(&key_of(0)) && !table.by_key.contains_key(&key_of(99)), "the oldest are out");
        assert!(table.by_key.contains_key(&key_of(100)) && table.by_key.contains_key(&key_of(total - 1)), "the rest, and the newest, are in");
    });
    assert!(signature_memory_len() <= SIGNATURE_MEMORY_ENTRIES);
}
