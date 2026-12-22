//! Story 23.1 (D-844, `docs/mechanisms.md` §1.5 and §11 T35-T36): the hybrid authority signature, Ed25519 AND SLH-DSA-SHA2-128s,
//! against real signatures. The RULE is `phase1_math::verify_hybrid`; [`HybridScheme`] below supplies its two halves, as
//! `tests/city_keys.rs` supplies Ed25519 (both crates are dev-dependencies: the library has no runtime dependency, D-60).
//! The SLH-DSA half (`slh-dsa`) is checked against NIST's ACVP vectors and against a second implementation (`fips205`).
//! A failure means the spec is wrong, not the test.
//!
//! ⚠️ Every seed here is a published, worthless test seed. `[CANDIDATE]`; nothing clears I-9.

use ed25519_dalek::{Signer, SigningKey, Verifier, VerifyingKey};
use fips205::slh_dsa_sha2_128s as second;
use fips205::traits::{KeyGen, SerDes, Signer as _, Verifier as _};
use phase1_math::*;
use serde_json::Value;
use sha2::{Digest, Sha224, Sha256, Sha384, Sha512, Sha512_224, Sha512_256};
use sha3::digest::{ExtendableOutput, Update, XofReader};
use sha3::{Sha3_224, Sha3_256, Sha3_384, Sha3_512, Shake128, Shake256};
use slh_dsa::{Sha2_128s, Signature as SlhSignature, SigningKey as SlhSigningKey, VerifyingKey as SlhVerifyingKey};
use std::cell::RefCell;

// ─────────────────────────────────────────────────────────────────────────────────────────────
// The two halves, and the scheme
// ─────────────────────────────────────────────────────────────────────────────────────────────

/// The Ed25519 half, as the node checks it today (`chain_storage::city_keys::Ed25519Strict`): `verify_strict`.
fn ed25519_half(key: &[u8; 32], msg: &[u8; 32], signature: &[u8; 64]) -> bool {
    let Ok(key) = VerifyingKey::from_bytes(key) else { return false };
    key.verify_strict(msg, &ed25519_dalek::Signature::from_bytes(signature)).is_ok()
}

/// The SLH-DSA half: FIPS 205 pure verification with a context string, by `slh-dsa`. `false` on any bytes that do not decode.
fn slh_dsa_half(key: &[u8], context: &[u8], msg: &[u8], signature: &[u8]) -> bool {
    let (Ok(key), Ok(signature)) = (SlhVerifyingKey::<Sha2_128s>::try_from(key), SlhSignature::<Sha2_128s>::try_from(signature))
    else {
        return false;
    };
    key.try_verify_with_context(msg, context, &signature).is_ok()
}

struct HybridScheme;
impl SignatureScheme<HybridPublicKey> for HybridScheme {
    fn verify(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
        verify_hybrid(public_key, msg, signature, ed25519_half, |k, ctx, m, s| slh_dsa_half(k, ctx, m, s))
    }
}

fn verifies(public_key: &HybridPublicKey, msg: &[u8], signature: &[u8]) -> bool {
    HybridScheme::verify(public_key, msg, signature)
}

/// A hybrid signer built from published seeds.
struct HybridSigner {
    ed: SigningKey,
    slh: SlhSigningKey<Sha2_128s>,
}

impl HybridSigner {
    /// `slh_seed` is FIPS 205 key generation's `SK.seed ‖ SK.prf ‖ PK.seed`, 16 bytes each.
    fn from_seeds(ed_seed: [u8; 32], slh_seed: &[u8; 48]) -> Self {
        let slh = SlhSigningKey::<Sha2_128s>::slh_keygen_internal(&slh_seed[..16], &slh_seed[16..32], &slh_seed[32..]);
        Self { ed: SigningKey::from_bytes(&ed_seed), slh }
    }

    /// The signer of §11 T35's rule, under any label: SHA-256 of the Ed25519 label, the first 48 bytes of SHA-512 of the SLH one.
    fn from_labels(ed_label: &str, slh_label: &str) -> Self {
        let ed_seed: [u8; 32] = Sha256::digest(ed_label.as_bytes()).into();
        Self::from_seeds(ed_seed, &seed48(slh_label.as_bytes()))
    }

    fn ed_public(&self) -> [u8; 32] {
        self.ed.verifying_key().to_bytes()
    }

    fn slh_public(&self) -> [u8; 32] {
        let key: &SlhVerifyingKey<Sha2_128s> = self.slh.as_ref();
        let mut out = [0u8; 32];
        out.copy_from_slice(&key.to_bytes());
        out
    }

    fn public_key(&self) -> HybridPublicKey {
        join_key(&self.ed_public(), &self.slh_public())
    }

    fn ed_sign(&self, msg: &[u8]) -> Vec<u8> {
        self.ed.sign(msg).to_bytes().to_vec()
    }

    /// `addrnd = None` is the deterministic variant; `Some(16 bytes)` is the hedged one.
    fn slh_sign(&self, msg: &[u8], context: &[u8], addrnd: Option<&[u8]>) -> Vec<u8> {
        self.slh.try_sign_with_context(msg, context, addrnd).expect("a context of at most 255 bytes").to_bytes().to_vec()
    }

    /// The hybrid signature, SLH-DSA half deterministic.
    fn sign(&self, msg: &[u8]) -> Vec<u8> {
        [self.ed_sign(msg), self.slh_sign(msg, HYBRID_CONTEXT, None)].concat()
    }
}

fn seed48(label: &[u8]) -> [u8; 48] {
    let mut out = [0u8; 48];
    out.copy_from_slice(&Sha512::digest(label)[..48]);
    out
}

fn join_key(ed: &[u8; 32], slh: &[u8; 32]) -> HybridPublicKey {
    let mut out = [0u8; HYBRID_KEY_BYTES];
    out[..32].copy_from_slice(ed);
    out[32..].copy_from_slice(slh);
    out
}

fn flipped(bytes: &[u8], at: usize) -> Vec<u8> {
    let mut out = bytes.to_vec();
    out[at] ^= 0x01;
    out
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    assert!(s.len() % 2 == 0, "odd hex");
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).expect("hex")).collect()
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// NIST ACVP
// ─────────────────────────────────────────────────────────────────────────────────────────────

const KEY_GEN_PROMPT: &str = include_str!("vectors/slh-dsa-sha2-128s/keyGen.prompt.json");
const KEY_GEN_EXPECTED: &str = include_str!("vectors/slh-dsa-sha2-128s/keyGen.expectedResults.json");
const SIG_VER_PROMPT: &str = include_str!("vectors/slh-dsa-sha2-128s/sigVer.prompt.json");
const SIG_VER_EXPECTED: &str = include_str!("vectors/slh-dsa-sha2-128s/sigVer.expectedResults.json");
const SIG_GEN_PROMPT: &str = include_str!("vectors/slh-dsa-sha2-128s/sigGen.prompt.json");
const SIG_GEN_EXPECTED: &str = include_str!("vectors/slh-dsa-sha2-128s/sigGen.expectedResults.json");

/// The vendored files, by the hashes their README records.
const VECTOR_PINS: [(&str, &str); 6] = [
    (KEY_GEN_PROMPT, "f866ae7a8b18a52c8fa8414bffa217706b391a5a8566933e7c76127ec6990c6e"),
    (KEY_GEN_EXPECTED, "dfb8af886b7be77cc16bf988831aecb379af797f452201ba0cc33efe89ee2634"),
    (SIG_VER_PROMPT, "22c6d11e06785f82e2339fba136944aa214594c8aab4bfd85ae40678aa373012"),
    (SIG_VER_EXPECTED, "09c5bd88880f1f54dc917d4fc3ac3c87aab6d911cfd65c58ebdf5816b901ef5f"),
    (SIG_GEN_PROMPT, "78a0a4c686ef05b0164212ecfed0e1bfdf24c4a73987c2dc3aae9d727f7094b3"),
    (SIG_GEN_EXPECTED, "0c726afff2c02873f79d1de92979f2ae85b69c27c03b07657f4e2f70f78295bb"),
];

fn text<'a>(v: &'a Value, field: &str) -> &'a str {
    v[field].as_str().unwrap_or_else(|| panic!("field {field} is not a string"))
}

fn bytes_of(v: &Value, field: &str) -> Vec<u8> {
    unhex(text(v, field))
}

/// Every `(group, case, expected)` of one prompt file and its results, paired by `tgId` and `tcId`.
fn cases(prompt: &str, expected: &str) -> Vec<(Value, Value, Value)> {
    let prompt: Value = serde_json::from_str(prompt).expect("the prompt file parses");
    let expected: Value = serde_json::from_str(expected).expect("the results file parses");
    let mut out = Vec::new();
    for group in prompt["testGroups"].as_array().expect("testGroups") {
        assert_eq!(text(group, "parameterSet"), "SLH-DSA-SHA2-128s");
        let results = expected["testGroups"]
            .as_array()
            .expect("testGroups")
            .iter()
            .find(|g| g["tgId"] == group["tgId"])
            .expect("a result group for the prompt group");
        let tests = group["tests"].as_array().expect("tests");
        assert_eq!(tests.len(), results["tests"].as_array().expect("tests").len());
        for case in tests {
            let result =
                results["tests"].as_array().expect("tests").iter().find(|t| t["tcId"] == case["tcId"]).expect("a result for the case");
            out.push((group.clone(), case.clone(), result.clone()));
        }
    }
    out
}

/// FIPS 205 Algorithm 23: the DER OID of the pre-hash function and `PH_M`.
fn pre_hash(name: &str, msg: &[u8]) -> (Vec<u8>, Vec<u8>) {
    fn xof<H: Default + Update + ExtendableOutput>(msg: &[u8], n: usize) -> Vec<u8> {
        let mut h = H::default();
        h.update(msg);
        let mut out = vec![0u8; n];
        h.finalize_xof().read(&mut out);
        out
    }
    let (arc, digest) = match name {
        "SHA2-256" => (0x01, Sha256::digest(msg).to_vec()),
        "SHA2-384" => (0x02, Sha384::digest(msg).to_vec()),
        "SHA2-512" => (0x03, Sha512::digest(msg).to_vec()),
        "SHA2-224" => (0x04, Sha224::digest(msg).to_vec()),
        "SHA2-512/224" => (0x05, Sha512_224::digest(msg).to_vec()),
        "SHA2-512/256" => (0x06, Sha512_256::digest(msg).to_vec()),
        "SHA3-224" => (0x07, Sha3_224::digest(msg).to_vec()),
        "SHA3-256" => (0x08, Sha3_256::digest(msg).to_vec()),
        "SHA3-384" => (0x09, Sha3_384::digest(msg).to_vec()),
        "SHA3-512" => (0x0A, Sha3_512::digest(msg).to_vec()),
        "SHAKE-128" => (0x0B, xof::<Shake128>(msg, 32)),
        "SHAKE-256" => (0x0C, xof::<Shake256>(msg, 64)),
        other => panic!("an unknown pre-hash {other}"),
    };
    (vec![0x06, 0x09, 0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x02, arc], digest)
}

/// 0: `external` + `pure`; 1: `external` + `preHash`; 2: `internal`.
fn kind_of(group: &Value) -> usize {
    match (text(group, "signatureInterface"), group["preHash"].as_str()) {
        ("external", Some("pure")) => 0,
        ("external", Some("preHash")) => 1,
        ("internal", _) => 2,
        other => panic!("an unknown group kind {other:?}"),
    }
}

/// The message FIPS 205's internal algorithms see for a group of the `internal` or `external` + `preHash` kind; `None` for
/// the `external` + `pure` kind, which goes through the context-string interface the hybrid rule uses.
fn internal_message(group: &Value, case: &Value) -> Option<Vec<u8>> {
    let msg = bytes_of(case, "message");
    match (text(group, "signatureInterface"), group["preHash"].as_str()) {
        ("internal", _) => Some(msg),
        ("external", Some("pure")) => None,
        ("external", Some("preHash")) => {
            let context = bytes_of(case, "context");
            let (oid, digest) = pre_hash(text(case, "hashAlg"), &msg);
            let length = u8::try_from(context.len()).expect("a context of at most 255 bytes");
            Some([vec![0x01, length], context, oid, digest].concat())
        },
        other => panic!("an unknown group kind {other:?}"),
    }
}

#[test]
fn hybrid_slh_half_matches_the_nist_acvp_vectors() {
    for (file, pin) in VECTOR_PINS {
        assert_eq!(hex(&Sha256::digest(file.as_bytes())), pin, "a vendored vector file is not the one its README records");
    }

    // keyGen: both implementations derive NIST's key pair from NIST's three seeds.
    let mut keys = 0;
    for (_, case, result) in cases(KEY_GEN_PROMPT, KEY_GEN_EXPECTED) {
        let seed = |field: &str| -> [u8; 16] { bytes_of(&case, field).try_into().expect("16 bytes") };
        let (sk_seed, sk_prf, pk_seed) = (seed("skSeed"), seed("skPrf"), seed("pkSeed"));
        let (want_sk, want_pk) = (bytes_of(&result, "sk"), bytes_of(&result, "pk"));
        let ours = SlhSigningKey::<Sha2_128s>::slh_keygen_internal(&sk_seed, &sk_prf, &pk_seed);
        let public: &SlhVerifyingKey<Sha2_128s> = ours.as_ref();
        assert_eq!(ours.to_bytes().to_vec(), want_sk, "slh-dsa, keyGen tcId {}", case["tcId"]);
        assert_eq!(public.to_bytes().to_vec(), want_pk, "slh-dsa, keyGen tcId {}", case["tcId"]);
        let (pk, sk) = second::KG::keygen_from_seed(&sk_seed, &sk_prf, &pk_seed);
        assert_eq!(sk.into_bytes().to_vec(), want_sk, "fips205, keyGen tcId {}", case["tcId"]);
        assert_eq!(pk.into_bytes().to_vec(), want_pk, "fips205, keyGen tcId {}", case["tcId"]);
        keys += 1;
    }
    assert_eq!(keys, 10, "keyGen case count");

    // sigVer: every case gives NIST's verdict. The counts are pinned so a cut file cannot pass.
    // `[external pure, external pre-hash, internal]`, so a lost or mislabelled group fails on its own.
    let (mut kinds, mut pure_accepted, mut accepted, mut refused) = ([0; 3], 0, 0, 0);
    for (group, case, result) in cases(SIG_VER_PROMPT, SIG_VER_EXPECTED) {
        let want = result["testPassed"].as_bool().expect("testPassed");
        let (pk, signature) = (bytes_of(&case, "pk"), bytes_of(&case, "signature"));
        let kind = kind_of(&group);
        kinds[kind] += 1;
        pure_accepted += usize::from(kind == 0 && want);
        let got = match internal_message(&group, &case) {
            None => {
                let (context, msg) = (bytes_of(&case, "context"), bytes_of(&case, "message"));
                // The second implementation gives the same verdict (its signature type is exactly 7,856 bytes wide).
                let other = match (<[u8; 32]>::try_from(pk.as_slice()), <[u8; 7856]>::try_from(signature.as_slice())) {
                    (Ok(pk), Ok(sig)) => second::PublicKey::try_from_bytes(pk).expect("a key").verify(&msg, &sig, &context),
                    _ => false,
                };
                assert_eq!(other, want, "fips205, sigVer tcId {}", case["tcId"]);
                slh_dsa_half(&pk, &context, &msg, &signature)
            },
            Some(m) => {
                match (SlhVerifyingKey::<Sha2_128s>::try_from(pk.as_slice()), SlhSignature::<Sha2_128s>::try_from(signature.as_slice())) {
                    (Ok(pk), Ok(sig)) => pk.slh_verify_internal(&[m.as_slice()], &sig).is_ok(),
                    _ => false,
                }
            },
        };
        assert_eq!(got, want, "slh-dsa, sigVer tcId {}", case["tcId"]);
        if want {
            accepted += 1;
        } else {
            refused += 1;
        }
    }
    assert_eq!((kinds, pure_accepted, accepted, refused), ([14, 14, 14], 2, 6, 36), "sigVer case counts");

    // sigGen, deterministic groups: the signature bytes are NIST's.
    let mut kinds = [0; 3];
    for (group, case, result) in cases(SIG_GEN_PROMPT, SIG_GEN_EXPECTED) {
        assert_eq!(group["deterministic"].as_bool(), Some(true));
        let sk_bytes = bytes_of(&case, "sk");
        let sk = SlhSigningKey::<Sha2_128s>::try_from(sk_bytes.as_slice()).expect("a 64-byte signing key");
        let want = bytes_of(&result, "signature");
        kinds[kind_of(&group)] += 1;
        let got = match internal_message(&group, &case) {
            None => {
                let (context, msg) = (bytes_of(&case, "context"), bytes_of(&case, "message"));
                let other = second::PrivateKey::try_from_bytes(sk_bytes.as_slice().try_into().expect("64 bytes")).expect("a key");
                let other = other.try_sign(&msg, &context, false).expect("signs");
                assert_eq!(other.as_slice(), want.as_slice(), "fips205, sigGen tcId {}", case["tcId"]);
                sk.try_sign_with_context(&msg, &context, None).expect("signs").to_bytes().to_vec()
            },
            Some(m) => {
                sk.slh_sign_internal(&[m.as_slice()], None).to_bytes().to_vec()
            },
        };
        assert!(got == want, "slh-dsa, sigGen tcId {}: the signature bytes differ", case["tcId"]);
    }
    assert_eq!(kinds, [7, 12, 7], "sigGen case counts");
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// The differential against fips205
// ─────────────────────────────────────────────────────────────────────────────────────────────

const DIFF_MESSAGES: usize = 1_000;
const DIFF_KEYS: usize = 10;

/// Message `i`: both signers' deterministic bytes agree, both verifiers accept them, and both refuse one altered case.
fn differential_case(i: usize, ours: &HybridSigner, theirs: &(second::PublicKey, second::PrivateKey)) {
    let msg: [u8; 32] = Sha256::digest(format!("AGC/v1/test-hybrid-diff-message-{i}").as_bytes()).into();
    let a = ours.slh_sign(&msg, HYBRID_CONTEXT, None);
    let b = theirs.1.try_sign(&msg, HYBRID_CONTEXT, false).expect("fips205 signs");
    assert!(a.as_slice() == b.as_slice(), "message {i}: the deterministic signatures differ");

    let pk = ours.slh_public();
    let both = |pk: &[u8; 32], context: &[u8], msg: &[u8; 32], sig: &[u8]| -> (bool, bool) {
        let first = slh_dsa_half(pk, context, msg, sig);
        let other = second::PublicKey::try_from_bytes(*pk).expect("32 bytes are a key").verify(
            msg,
            sig.try_into().expect("7,856 bytes"),
            context,
        );
        (first, other)
    };
    assert_eq!(both(&pk, HYBRID_CONTEXT, &msg, &a), (true, true), "message {i}: the signature");
    // One alteration each: a signature byte, a message bit, the context, a key byte. `i % 4` picks the kind, so the position comes
    // from `j = i / 4`: the signature offsets step across the 7,856 bytes, and every message and key byte is reached.
    let j = i / 4;
    let altered = match i % 4 {
        0 => both(&pk, HYBRID_CONTEXT, &msg, &flipped(&a, (j * 7_919) % HYBRID_SLH_DSA_SIGNATURE_BYTES)),
        1 => {
            let mut other = msg;
            other[j % 32] ^= 0x80;
            both(&pk, HYBRID_CONTEXT, &other, &a)
        },
        2 => both(&pk, b"AGC/v1/authoritY", &msg, &a),
        _ => {
            let mut other = pk;
            other[j % 32] ^= 0x01;
            both(&other, HYBRID_CONTEXT, &msg, &a)
        },
    };
    assert_eq!(altered, (false, false), "message {i}: an altered case");
}

#[test]
fn hybrid_slh_half_agrees_with_fips205_on_1000_messages() {
    let keys: Vec<_> = (0..DIFF_KEYS)
        .map(|k| {
            let seed = seed48(format!("AGC/v1/test-hybrid-diff-key-{k}").as_bytes());
            let ours = HybridSigner::from_seeds([0x11; 32], &seed);
            let part = |from: usize| -> [u8; 16] { seed[from..from + 16].try_into().expect("16 bytes") };
            let theirs = second::KG::keygen_from_seed(&part(0), &part(16), &part(32));
            assert_eq!(theirs.0.clone().into_bytes(), ours.slh_public(), "key {k}: the public keys differ");
            (ours, theirs)
        })
        .collect();
    let workers = std::thread::available_parallelism().map_or(1, |n| n.get());
    let done = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for worker in 0..workers {
            let (keys, done) = (&keys, &done);
            scope.spawn(move || {
                for i in (worker..DIFF_MESSAGES).step_by(workers) {
                    let (ours, theirs) = &keys[i % DIFF_KEYS];
                    differential_case(i, ours, theirs);
                    done.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            });
        }
    });
    assert_eq!(done.into_inner(), DIFF_MESSAGES);
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// The rule
// ─────────────────────────────────────────────────────────────────────────────────────────────

#[test]
fn hybrid_verifies_only_when_both_halves_verify() {
    let signer = HybridSigner::from_labels("AGC/v1/test-hybrid-ed", "AGC/v1/test-hybrid-slh");
    let other = HybridSigner::from_labels("AGC/v1/test-hybrid-ed-2", "AGC/v1/test-hybrid-slh-2");
    let pk = signer.public_key();
    let (msg, msg2) = ([0x5A; 32], [0x5B; 32]);
    let ed = signer.ed_sign(&msg);
    let slh = signer.slh_sign(&msg, HYBRID_CONTEXT, None);
    let join = |ed: &[u8], slh: &[u8]| [ed, slh].concat();

    let good = join(&ed, &slh);
    assert_eq!(good.len(), HYBRID_SIGNATURE_BYTES);
    assert!(verifies(&pk, &msg, &good));
    // A hedged SLH-DSA half is a different signature and verifies the same way.
    let hedged = signer.slh_sign(&msg, HYBRID_CONTEXT, Some(&[0x77; 16]));
    assert_ne!(hedged, slh);
    assert!(verifies(&pk, &msg, &join(&ed, &hedged)));

    // The Ed25519 half wrong, the SLH-DSA half right.
    for (why, bad_ed) in [
        ("a flipped bit", flipped(&ed, 0)),
        ("another key", other.ed_sign(&msg)),
        ("another message", signer.ed_sign(&msg2)),
    ] {
        assert!(!verifies(&pk, &msg, &join(&bad_ed, &slh)), "Ed25519 half: {why}");
    }
    // The SLH-DSA half wrong, the Ed25519 half right.
    for (why, bad_slh) in [
        ("a flipped first byte", flipped(&slh, 0)),
        ("a flipped last byte", flipped(&slh, slh.len() - 1)),
        ("another key", other.slh_sign(&msg, HYBRID_CONTEXT, None)),
        ("another message", signer.slh_sign(&msg2, HYBRID_CONTEXT, None)),
        ("an empty context", signer.slh_sign(&msg, b"", None)),
        ("another context", signer.slh_sign(&msg, b"AGC/v1/authoritY", None)),
    ] {
        assert!(!verifies(&pk, &msg, &join(&ed, &bad_slh)), "SLH-DSA half: {why}");
    }
    // Both wrong; both right but for another message.
    assert!(!verifies(&pk, &msg, &other.sign(&msg)));
    assert!(!verifies(&pk, &msg2, &good));
    // One half of the key replaced.
    assert!(!verifies(&join_key(&other.ed_public(), &signer.slh_public()), &msg, &good));
    assert!(!verifies(&join_key(&signer.ed_public(), &other.slh_public()), &msg, &good));
}

#[test]
fn hybrid_refuses_every_malformed_key_and_signature() {
    let signer = HybridSigner::from_labels("AGC/v1/test-hybrid-ed", "AGC/v1/test-hybrid-slh");
    let pk = signer.public_key();
    let msg = [0x5A; 32];
    let good = signer.sign(&msg);
    assert!(verifies(&pk, &msg, &good));
    let (ed, slh) = good.split_at(HYBRID_ED25519_SIGNATURE_BYTES);

    // Halves swapped, in the signature and in the key.
    assert!(!verifies(&pk, &msg, &[slh, ed].concat()), "signature halves swapped");
    assert!(!verifies(&join_key(&signer.slh_public(), &signer.ed_public()), &msg, &good), "key halves swapped");
    // Truncated and over-long.
    for n in [0, 63, 64, HYBRID_SLH_DSA_SIGNATURE_BYTES, 7_919] {
        assert!(!verifies(&pk, &msg, &good[..n]), "a {n}-byte signature");
    }
    let long = [good.as_slice(), &[0]].concat();
    assert_eq!(long.len(), 7_921);
    assert!(!verifies(&pk, &msg, &long), "a 7,921-byte signature");
    // A message that is not 32 bytes, even when both halves really sign it.
    for n in [0usize, 31, 33] {
        let m = vec![0x5A; n];
        assert!(!verifies(&pk, &m, &signer.sign(&m)), "a {n}-byte message");
    }

    // A key whose halves are equal. No real signature can exist for one, so the verifiers here accept everything: the refusal is
    // the rule's own, and neither is called.
    let calls = RefCell::new(0);
    let accept_all = |key: &HybridPublicKey| {
        verify_hybrid(
            key,
            &msg,
            &good,
            |_, _, _| {
                *calls.borrow_mut() += 1;
                true
            },
            |_, _, _, _| {
                *calls.borrow_mut() += 1;
                true
            },
        )
    };
    for half in [signer.ed_public(), signer.slh_public(), [0u8; 32]] {
        assert!(!accept_all(&join_key(&half, &half)), "equal halves");
    }
    assert_eq!(*calls.borrow(), 0);
    assert!(accept_all(&pk), "the same doubles accept a key whose halves differ");
    // Halves that differ in one bit are two halves.
    let half = signer.ed_public();
    let near: [u8; 32] = flipped(&half, 31).try_into().expect("32 bytes");
    assert!(accept_all(&join_key(&half, &near)));

    // The Ed25519 half's strict rules. The identity point as the key, with R = identity and s = 0, satisfies the plain
    // verification equation for EVERY message; strict verification refuses it.
    let mut identity = [0u8; 32];
    identity[0] = 1;
    let mut forged_ed = [0u8; 64];
    forged_ed[0] = 1;
    let weak = VerifyingKey::from_bytes(&identity).expect("the identity decodes");
    assert!(weak.verify(&msg, &ed25519_dalek::Signature::from_bytes(&forged_ed)).is_ok(), "the lax check would take it");
    assert!(!verifies(&join_key(&identity, &signer.slh_public()), &msg, &[&forged_ed[..], slh].concat()), "small-order key");
    // A non-canonical `s`: the valid one plus the group order.
    const L: [u8; 32] = [
        0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        0, 0, 0, 0, 0x10,
    ];
    let mut s_plus_l = good.clone();
    let mut carry = 0u16;
    for (i, add) in L.iter().enumerate() {
        let sum = u16::from(s_plus_l[32 + i]) + u16::from(*add) + carry;
        s_plus_l[32 + i] = sum as u8;
        carry = sum >> 8;
    }
    assert_eq!(carry, 0);
    assert!(!verifies(&pk, &msg, &s_plus_l), "non-canonical s");
}

#[test]
fn hybrid_checks_the_ed25519_half_first() {
    let signer = HybridSigner::from_labels("AGC/v1/test-hybrid-ed", "AGC/v1/test-hybrid-slh");
    let other = HybridSigner::from_labels("AGC/v1/test-hybrid-ed-2", "AGC/v1/test-hybrid-slh-2");
    let pk = signer.public_key();
    let msg = [0x5A; 32];
    let good = signer.sign(&msg);

    // The real Ed25519 half and a counting double for the SLH-DSA half; `log` records the order of the calls.
    let log: RefCell<Vec<&str>> = RefCell::new(Vec::new());
    let run = |signature: &[u8], slh_verdict: bool| -> (bool, Vec<&str>) {
        log.borrow_mut().clear();
        let verdict = verify_hybrid(
            &pk,
            &msg,
            signature,
            |k, m, s| {
                log.borrow_mut().push("ed25519");
                ed25519_half(k, m, s)
            },
            |key, context, m, s| {
                log.borrow_mut().push("slh-dsa");
                assert_eq!(*key, signer.slh_public(), "the second half of the key");
                assert_eq!(context, b"AGC/v1/authority");
                assert_eq!(*m, msg, "both halves judge the same message");
                assert_eq!(s.as_slice(), &good[HYBRID_ED25519_SIGNATURE_BYTES..]);
                slh_verdict
            },
        );
        (verdict, log.borrow().clone())
    };

    assert_eq!(run(&good, true), (true, vec!["ed25519", "slh-dsa"]));
    assert_eq!(run(&good, false), (false, vec!["ed25519", "slh-dsa"]), "the SLH-DSA verdict is the answer");
    // The Ed25519 half wrong: the SLH-DSA half is never computed, even by a double that would accept.
    let slh = &good[HYBRID_ED25519_SIGNATURE_BYTES..];
    for (why, bad_ed) in [
        ("a flipped R", flipped(&good[..64], 0)),
        ("a flipped s", flipped(&good[..64], 32)),
        ("another key", other.ed_sign(&msg)),
        ("another message", signer.ed_sign(&[0x5B; 32])),
        ("zeros", vec![0u8; 64]),
    ] {
        assert_eq!(run(&[bad_ed.as_slice(), slh].concat(), true), (false, vec!["ed25519"]), "{why}");
    }
    // A signature of the wrong length costs neither check.
    assert_eq!(run(&good[..7_919], true), (false, vec![]));
    assert_eq!(run(&[good.as_slice(), &[0]].concat(), true), (false, vec![]));
}

// ─────────────────────────────────────────────────────────────────────────────────────────────
// Known answers
// ─────────────────────────────────────────────────────────────────────────────────────────────

const MECHANISMS: &str = include_str!("../../../docs/mechanisms.md");
const KAT_PUBLIC_KEY: &str = "2dd83746e2f89831a5066d43b2a4a00cecb1ddc7f1acb976d019b1a5a3778daa8c146ed63b72ba8f109c79c19615817bc0e064b1198881c232afbbb74c1993db";
const KAT_SIGNATURE_SHA256: &str = "471d5afabca06617ebf9c72bcd43d5866759da9f8fd455f0b340828a114fd553";

fn row(start: &str) -> &'static str {
    MECHANISMS.lines().find(|l| l.starts_with(start)).unwrap_or_else(|| panic!("mechanisms.md has no line starting {start}"))
}

#[test]
fn hybrid_known_answers_match_mechanisms_section_11() {
    // §11 T35: the key.
    let signer = HybridSigner::from_labels("AGC/v1/test-hybrid-ed", "AGC/v1/test-hybrid-slh");
    let pk = signer.public_key();
    assert_eq!(hex(&pk), KAT_PUBLIC_KEY);
    let t35 = row("| T35 |");
    for needed in ["AGC/v1/test-hybrid-ed", "AGC/v1/test-hybrid-slh", "first 48 bytes of SHA-512", KAT_PUBLIC_KEY] {
        assert!(t35.contains(needed), "T35 does not state {needed}");
    }
    // §11 T36: the deterministic signature, from both implementations.
    let msg: [u8; 32] = Sha256::digest(b"AGC/v1/test-hybrid-message").into();
    let signature = signer.sign(&msg);
    assert_eq!(signature.len(), 7_920);
    assert_eq!(hex(&Sha256::digest(&signature)), KAT_SIGNATURE_SHA256);
    let t36 = row("| T36 |");
    for needed in ["AGC/v1/test-hybrid-message", "AGC/v1/authority", KAT_SIGNATURE_SHA256] {
        assert!(t36.contains(needed), "T36 does not state {needed}");
    }
    let seed = seed48(b"AGC/v1/test-hybrid-slh");
    let part = |from: usize| -> [u8; 16] { seed[from..from + 16].try_into().expect("16 bytes") };
    let (their_pk, their_sk) = second::KG::keygen_from_seed(&part(0), &part(16), &part(32));
    assert_eq!(their_pk.into_bytes(), signer.slh_public());
    let theirs = their_sk.try_sign(&msg, HYBRID_CONTEXT, false).expect("signs");
    assert!(theirs.as_slice() == &signature[HYBRID_ED25519_SIGNATURE_BYTES..]);
    // And the vector verifies, and is refused as T36 says.
    assert!(verifies(&pk, &msg, &signature));
    let (ed, slh) = signature.split_at(HYBRID_ED25519_SIGNATURE_BYTES);
    assert!(!verifies(&pk, &msg, &flipped(&signature, 0)), "T36: the Ed25519 half altered");
    assert!(!verifies(&pk, &msg, &flipped(&signature, HYBRID_ED25519_SIGNATURE_BYTES)), "T36: the SLH-DSA half altered");
    assert!(!verifies(&pk, &msg, &[slh, ed].concat()), "T36: the halves swapped");
    assert!(!verifies(&pk, &msg, &signature[..7_919]), "T36: 7,919 bytes");
    assert!(!verifies(&pk, &msg, &[signature.as_slice(), &[0]].concat()), "T36: 7,921 bytes");
    // §1.5 states the widths and the context the model compiles in.
    assert!(row("| `HYBRID_KEY_BYTES` |").contains("**64**"));
    assert!(row("| `HYBRID_SIGNATURE_BYTES` |").contains("**7 920**"));
    assert_eq!((HYBRID_KEY_BYTES, HYBRID_SIGNATURE_BYTES), (64, 7_920));
    assert_eq!(HYBRID_CONTEXT, b"AGC/v1/authority");
    let section = MECHANISMS.split("### 1.5 ").nth(1).expect("section 1.5").split("\n## 2. ").next().expect("its end");
    assert!(section.contains("`AGC/v1/authority`"), "section 1.5 states the context string");
}
