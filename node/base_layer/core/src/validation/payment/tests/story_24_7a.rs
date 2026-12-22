// Copyright 2026. The AggoraCoin Project
//
// Story 24.7a, P4 (D-909 section 2 item 3, D-907 item 4, DW-2102/2104/2106/2111) `[CANDIDATE]`: the node's tests of the pair-key codec as the ONLY codec.
//
// The real-proof tests take REAL proofs from the committed corpora `plonk-verifier/corpus/corpus.txt` and `corpus2/corpus2.txt` (made by gnark's own prover under
// the real Ignition-point keys that the node compiles in, Story 24.7a P3) and the statements they prove from `circuits/plonk/testdata/cases.json` and
// `cases2.json`; no test here proves anything. Every real verification runs the validator `PaymentValidator::new()` builds: the compiled-in keys, pinned by their
// sha256. The state-machine tests use the test-only stand-in proof (`PaymentValidator::standin()`), which accepts a proof iff it is the stand-in proof of the
// statement words, so a changed word is a refused proof there as it is under the real key.
//
// Nothing here shows a circuit sound; it shows the node reads, orders and refuses the bytes as D-901, D-904, D-907 and D-909 say (I-9).
use serde_json::Value;
use tari_common::configuration::Network;

use super::*;
use crate::{
    chain_storage::{nullifiers::NullifierSet, roots::RootWindow},
    validation::payment::{standin_proof, wire_pair::TRAILER_HASHES},
};

const CORPUS_ONE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plonk-verifier/corpus/corpus.txt"));
const CORPUS_TWO: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plonk-verifier/corpus2/corpus2.txt"));
const CASES_ONE: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../circuits/plonk/testdata/cases.json"));
const CASES_TWO: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../circuits/plonk/testdata/cases2.json"));
/// One proof of each OLD circuit (`old_circuit_proofs.txt` says where from).
const OLD_PROOFS: &str = include_str!("old_circuit_proofs.txt");
/// `circuits/plonk/REGISTRY.md` section 9: `h` of the flag-0 trailer and of the 800 bytes of pattern 7 behind flag 1.
const H_FLAG_0: &str = "0x035d39663f7cbb3a470afd2d838bd2b02493b6f25157fd208cbd00463ca59592";
const H_HANDSHAKE: &str = "0x0d12d0b1db8738bfa72fdc7bd330689c0dd30686fc06e0e82362601d5516104e";
/// The pins of the keys the node ran before Story 24.7a: no source of the payment path may name them again.
const OLD_ONE_INPUT_PIN: &str = "0d7f428a1c3248f8e87ea7e3d46506126f443137ab1e97d2d29b56a7e5c85ec4";
const OLD_TWO_INPUT_PIN: &str = "b2ed8dff885bafd32c518ef8c36d822287079a97e30ec5456feb0779dfcc7f8d";

fn unhex(s: &str) -> Vec<u8> {
    hex::decode(s.strip_prefix("0x").unwrap_or(s)).expect("hex")
}

fn array<const N: usize>(w: &Value, key: &str) -> [u8; N] {
    unhex(w[key].as_str().expect(key)).try_into().expect(key)
}

fn number<T: std::str::FromStr>(w: &Value, key: &str) -> T
where T::Err: std::fmt::Debug {
    w[key].as_str().expect(key).parse().expect(key)
}

fn handshake() -> Box<[u8; PAIR_TRAILER_LEN]> {
    Box::new(std::array::from_fn(|i| ((i * 7 + 7) % 256) as u8))
}

fn carried_of(w: &Value) -> PairCarried {
    let trailer = match w["trailer_hash"].as_str().expect("trailer_hash") {
        H_FLAG_0 => None,
        H_HANDSHAKE => Some(handshake()),
        other => panic!("a trailer hash with no known preimage: {other}"),
    };
    PairCarried { ct0: array(w, "cipher0"), tag0: array(w, "tag0"), ct1: array(w, "cipher1"), tag1: array(w, "tag1"), trailer }
}

/// A real proof of the corpus: `(name, proof, public input words)`.
fn corpus_proof(corpus: &str, name: &str) -> (Vec<u8>, Vec<Field>) {
    let l = corpus.lines().find(|l| l.starts_with(&format!("honest {name} "))).unwrap_or_else(|| panic!("no honest case {name}"));
    let f: Vec<&str> = l.split_whitespace().collect();
    (unhex(f[2]), f[3].split(',').map(|w| unhex(w).try_into().expect("32 bytes")).collect())
}

fn case(file: &str, name: &str) -> Value {
    let v: Value = serde_json::from_str(file).expect("the vector file");
    v["cases"].as_array().unwrap().iter().find(|c| c["name"] == name).unwrap_or_else(|| panic!("no case {name}")).clone()
}

/// The four REAL payments: one input and two inputs, flag 0 and flag 1, each a committed real proof with the statement it proves.
fn real_payments() -> (Vec<PaymentTransaction>, Vec<TwoInputPayment>) {
    let (mut ones, mut twos) = (Vec::new(), Vec::new());
    for name in ["valid", "handshake_trailer"] {
        let w = &case(CASES_ONE, name)["w"];
        let (proof, words) = corpus_proof(CORPUS_ONE, name);
        let tx = PaymentTransaction {
            root: array(w, "root"),
            nullifier: array(w, "nullifier"),
            out0: array(w, "out0"),
            out1: array(w, "out1"),
            epoch: number(w, "epoch"),
            city: number(w, "city"),
            fee: number(w, "fee"),
            owed: number(w, "owed"),
            carried: carried_of(w),
            proof,
        };
        assert_eq!(tx.statement_words().unwrap().to_vec(), words, "the node derives the statement the real proof proves ({name}, one input)");
        ones.push(tx);
        let w = &case(CASES_TWO, name)["w"];
        let (proof, words) = corpus_proof(CORPUS_TWO, name);
        let tx = TwoInputPayment {
            root: array(w, "root"),
            nf_a: array(w, "nf_a"),
            nf_b: array(w, "nf_b"),
            out0: array(w, "out0"),
            out1: array(w, "out1"),
            epoch: number(w, "epoch"),
            city_a: number(w, "city_a"),
            owed_a: number(w, "owed_a"),
            city_b: number(w, "city_b"),
            owed_b: number(w, "owed_b"),
            fee: number(w, "fee"),
            carried: carried_of(w),
            proof,
        };
        assert_eq!(tx.statement_words().unwrap().to_vec(), words, "the node derives the statement the real proof proves ({name}, two inputs)");
        twos.push(tx);
    }
    (ones, twos)
}

fn real() -> PaymentValidator {
    let v = PaymentValidator::new().expect("the real validator: the pinned keys, in process");
    assert!(v.is_real());
    v
}

/// The proof half of validation (the codec check, the statement words, the SNARK), which is where a statement byte is bound. The cheap half decides on the
/// fee, the epoch, the roots and the nullifiers first and is covered by its own tests below.
fn proof_verdict(v: &mut PaymentValidator, wire: &[u8], two_inputs: bool) -> Result<(), String> {
    if two_inputs {
        let tx = TwoInputPayment::from_wire_bytes_deferring_proof(wire).map_err(|e| format!("codec: {e}"))?;
        v.validate_two_input_proof(&tx).map_err(|e| format!("{e:?}"))
    } else {
        let tx = PaymentTransaction::from_wire_bytes_deferring_proof(wire).map_err(|e| format!("codec: {e}"))?;
        v.validate_proof(&tx).map_err(|e| format!("{e:?}"))
    }
}

/// ⭐ **D-907 item 4, over the real validator, for each of the four lengths (751, 1,551, 793, 1,593).** Control first: the unchanged real payment is accepted by the
/// real proof check. Then EVERY byte of the statement (the fields, the flag, the carried ciphertexts and tags, the whole 800 B trailer) is changed three ways
/// (one bit, the high bit, every bit): each change is refused, by the codec or by the proof check, never accepted. No statement byte is unbound.
#[test]
fn story_24_7a_every_statement_byte_changed_is_refused_at_each_of_the_four_lengths() {
    let (ones, twos) = real_payments();
    let mut v = real();
    let mut lengths = Vec::new();
    for (two_inputs, wire) in ones
        .iter()
        .map(|t| (false, t.to_wire_bytes().unwrap()))
        .chain(twos.iter().map(|t| (true, t.to_wire_bytes().unwrap())))
    {
        let len = wire.len();
        lengths.push(len);
        assert_eq!(proof_verdict(&mut v, &wire, two_inputs), Ok(()), "control: the real payment of {len} B is accepted by the real proof check");
        let (mut refused_by_codec, mut refused_by_proof) = (0usize, 0usize);
        for at in 0..len - PROOF_LEN {
            for mask in [0x01u8, 0x80, 0xFF] {
                let mut b = wire.clone();
                b[at] ^= mask;
                match proof_verdict(&mut v, &b, two_inputs) {
                    Ok(()) => panic!("byte {at} of the {len} B payment, mask {mask:#04x}, was ACCEPTED: the statement does not bind it"),
                    Err(e) if e.starts_with("codec") => refused_by_codec += 1,
                    Err(e) => {
                        assert!(e.contains("ProofVerificationFailed"), "byte {at} of {len}: refused for another reason: {e}");
                        refused_by_proof += 1;
                    },
                }
            }
        }
        // The control that the loop is not passing by refusing everything at the codec: nearly every byte reaches the SNARK.
        assert!(refused_by_proof > 2 * (len - PROOF_LEN), "{len} B: {refused_by_codec} by the codec, {refused_by_proof} by the proof check");
    }
    assert_eq!(lengths, [751, 1_551, 793, 1_593]);
}

/// D-909 item 3: **a proof of the OLD circuit in a 751 or 793 B body is refused** (and in the 1,551 and 1,593 B bodies): it is a canonical proof, so it passes
/// the strict codec, and it verifies under neither key the node compiles in.
#[test]
fn story_24_7a_a_proof_of_the_old_circuit_in_a_new_body_is_refused() {
    let mut old: Vec<(bool, Vec<u8>)> = Vec::new();
    for l in OLD_PROOFS.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()) {
        let (shape, proof) = l.split_once(' ').expect("shape proof");
        old.push((shape == "two", unhex(proof)));
    }
    assert_eq!(old.len(), 2, "one old proof of each shape");
    let (ones, twos) = real_payments();
    let mut v = real();
    for (two_inputs, proof) in old {
        assert_eq!(proof.len(), PROOF_LEN);
        assert!(agc_plonk_verifier::Proof::from_bytes(&proof).is_ok(), "an old proof is canonical: the codec is not what refuses it");
        for first in [false, true] {
            let wire = if two_inputs {
                let mut tx = twos[usize::from(first)].clone();
                tx.proof = proof.clone();
                tx.to_wire_bytes().unwrap()
            } else {
                let mut tx = ones[usize::from(first)].clone();
                tx.proof = proof.clone();
                tx.to_wire_bytes().unwrap()
            };
            assert!([751, 1_551, 793, 1_593].contains(&wire.len()));
            let want = Err(format!("{:?}", RejectReason::ProofVerificationFailed));
            assert_eq!(proof_verdict(&mut v, &wire, two_inputs), want, "an old-circuit proof in a {} B body", wire.len());
        }
    }
}

/// The stand-in payments of both shapes with a trailer (flag 1) and without it, each with its own stand-in proof, accepted by the stand-in proof check.
fn standin_one(first: bool) -> PaymentTransaction {
    let (ones, _) = real_payments();
    let mut tx = ones[usize::from(first)].clone();
    tx.proof = standin_proof(&tx.statement_words().unwrap());
    tx
}

fn standin_two(first: bool) -> TwoInputPayment {
    let (_, twos) = real_payments();
    let mut tx = twos[usize::from(first)].clone();
    tx.proof = standin_proof(&tx.statement_words().unwrap());
    tx
}

/// D-901 item 1 and D-907 item 4 at the validator: a trailer STRIPPED, REPLACED or ADDED, a flag flipped alone, and bytes APPENDED are each refused, in both
/// shapes. (The flag and the trailer are bound by `h` in slot 0's digest, so changing them changes `ct0`'s digest; the flag alone changes the length.)
#[test]
fn story_24_7a_a_trailer_stripped_replaced_or_added_a_flag_flipped_and_appended_bytes_are_refused() {
    let mut v = PaymentValidator::standin();
    for two_inputs in [false, true] {
        let bytes = |first: bool| if two_inputs { standin_two(first).to_wire_bytes().unwrap() } else { standin_one(first).to_wire_bytes().unwrap() };
        let flag_at = if two_inputs { 192 } else { 150 };
        let statement = if two_inputs { 281 } else { 239 };
        let (plain, first) = (bytes(false), bytes(true));
        assert_eq!(proof_verdict(&mut v, &plain, two_inputs), Ok(()), "control: flag 0");
        assert_eq!(proof_verdict(&mut v, &first, two_inputs), Ok(()), "control: flag 1");
        let wrong_proof = Err(format!("{:?}", RejectReason::ProofVerificationFailed));

        // Stripped: the trailer's 800 bytes removed and the flag cleared: a well-formed flag-0 payment, whose digest is another one.
        let mut stripped = first.clone();
        stripped.drain(statement..statement + PAIR_TRAILER_LEN);
        stripped[flag_at] = 0;
        assert_eq!(stripped.len(), plain.len());
        assert_eq!(proof_verdict(&mut v, &stripped, two_inputs), wrong_proof, "a trailer stripped");

        // Added: 800 bytes inserted and the flag set on a flag-0 payment.
        let mut added = plain.clone();
        let at = statement;
        added.splice(at..at, handshake().iter().copied());
        added[flag_at] = 1;
        assert_eq!(added.len(), first.len());
        assert_eq!(proof_verdict(&mut v, &added, two_inputs), wrong_proof, "a trailer added");

        // Replaced: one byte of the trailer, then the whole trailer.
        for byte in [0usize, 31, 32, 799] {
            let mut replaced = first.clone();
            replaced[statement + byte] ^= 0x01;
            assert_eq!(proof_verdict(&mut v, &replaced, two_inputs), wrong_proof, "trailer byte {byte} changed");
        }
        let mut replaced = first.clone();
        replaced[statement..statement + PAIR_TRAILER_LEN].fill(0);
        assert_eq!(proof_verdict(&mut v, &replaced, two_inputs), wrong_proof, "a trailer replaced");

        // The flag flipped alone (the length no longer fits it), in both directions.
        let mut b = plain.clone();
        b[flag_at] = 1;
        assert_eq!(proof_verdict(&mut v, &b, two_inputs), Err(format!("codec: {}", WireError::WrongLength { expected: first.len(), found: plain.len() })));
        let mut b = first.clone();
        b[flag_at] = 0;
        assert_eq!(proof_verdict(&mut v, &b, two_inputs), Err(format!("codec: {}", WireError::WrongLength { expected: plain.len(), found: first.len() })));

        // Appended bytes, of any value, to either length.
        for base in [&plain, &first] {
            for extra in [0u8, 1, 0xFF] {
                let mut b = base.clone();
                b.push(extra);
                assert_eq!(
                    proof_verdict(&mut v, &b, two_inputs),
                    Err(format!("codec: {}", WireError::WrongLength { expected: base.len(), found: base.len() + 1 })),
                    "one byte appended to {} B",
                    base.len()
                );
            }
        }
    }
}

fn nf(n: u8) -> Field {
    let mut f = [0u8; 32];
    f[31] = n;
    f
}

/// A payment of each shape that passes every cheap check at height 1 against a window holding its root and a nullifier set holding none of its nullifiers, with
/// a stand-in proof; and the window and set it passes against.
fn passing() -> (PaymentTransaction, TwoInputPayment, RootWindow, NullifierSet) {
    let mut one = standin_one(true);
    let mut two = standin_two(true);
    one.epoch = phase1_math::epoch_at_height(1);
    one.fee = u64::MAX;
    one.city = 0;
    two.epoch = one.epoch;
    two.fee = u64::MAX;
    two.city_a = 0;
    two.city_b = 1;
    two.root = one.root;
    two.nf_a = nf(10);
    two.nf_b = nf(11);
    one.nullifier = nf(12);
    one.proof = standin_proof(&one.statement_words().unwrap());
    two.proof = standin_proof(&two.statement_words().unwrap());
    let mut roots = RootWindow::in_memory();
    roots.push(0, one.root).unwrap();
    (one, two, roots, NullifierSet::in_memory())
}

/// ⭐ **DW-2111 (I-10): the cheap checks run before the proof's codec check and before the statement words.** The statement words hash the 800 B trailer (about
/// 0.5 ms of the ~0.75 ms a junk payment could otherwise make a node spend), so a payment a cheap check refuses must not reach them. Each refusal below carries a
/// proof that is garbage: were the codec check to run first the reason would be `ProofDecodeRejected`, and the thread-local counter of trailer hashes shows
/// that none ran.
#[test]
fn story_24_7a_the_cheap_checks_refuse_before_the_proof_decode_and_the_trailer_hash() {
    let (one, two, mut roots, mut nulls) = passing();
    nulls.begin_block(0).unwrap();
    nulls.insert_if_absent(nf(99)).unwrap();
    nulls.commit_block().unwrap();
    let mut v = PaymentValidator::standin();
    let hashes = || TRAILER_HASHES.with(|c| c.get());

    // Control: it passes, and only then is the trailer hashed.
    let before = hashes();
    assert_eq!(v.validate(&one, 1, &roots, &nulls), Ok(()));
    assert!(hashes() > before, "the control passes the cheap checks and reaches the statement words");

    let garbage = vec![0xABu8; PROOF_LEN - 1];
    let refused = |v: &mut PaymentValidator, tx: &PaymentTransaction, roots: &RootWindow, nulls: &NullifierSet, want: RejectReason| {
        let before = hashes();
        let mut tx = tx.clone();
        tx.proof = garbage.clone();
        assert_eq!(v.validate(&tx, 1, roots, nulls), Err(want.clone()));
        assert_eq!(hashes(), before, "{want:?}: the trailer was hashed for a payment a cheap check refuses");
    };
    // The fee floor, on the whole length (the trailer is paid for).
    let mut tx = one.clone();
    tx.fee = 0;
    refused(&mut v, &tx, &roots, &nulls, RejectReason::FeeBelowFloor { fee: 0, wire_size: 1_550, required: phase1_math::FEE_PRICE_PER_BYTE * 1_550 });
    // The epoch.
    let mut tx = one.clone();
    tx.epoch += 1;
    refused(&mut v, &tx, &roots, &nulls, RejectReason::WrongEpoch { claimed: tx.epoch, expected: one.epoch });
    // A field at or above the modulus (a payment built in memory can hold one).
    let mut tx = one.clone();
    tx.out0 = BN254_FR_MODULUS_BE;
    refused(&mut v, &tx, &roots, &nulls, RejectReason::NonCanonicalField { field: "out0" });
    // The root window.
    let mut tx = one.clone();
    tx.root = [0x09; 32];
    refused(&mut v, &tx, &roots, &nulls, RejectReason::RootNotInWindow);
    // A spent nullifier.
    let mut tx = one.clone();
    tx.nullifier = nf(99);
    refused(&mut v, &tx, &roots, &nulls, RejectReason::NullifierAlreadySpent);
    // Past all of them, a garbage proof is refused by the proof's own codec, before the words.
    let before = hashes();
    let mut tx = one.clone();
    tx.proof = garbage.clone();
    assert!(matches!(v.validate(&tx, 1, &roots, &nulls), Err(RejectReason::ProofDecodeRejected(_))));
    assert_eq!(hashes(), before, "the proof's codec check runs before the statement words");
    // The same order for the two-input payment.
    let before = hashes();
    let mut tx = two.clone();
    tx.proof = garbage.clone();
    tx.fee = 0;
    assert!(matches!(v.validate_two_input(&tx, 1, &roots, &nulls), Err(RejectReason::FeeBelowFloor { .. })));
    let mut tx = two.clone();
    tx.proof = garbage.clone();
    tx.nf_b = nf(99);
    assert_eq!(v.validate_two_input(&tx, 1, &roots, &nulls), Err(RejectReason::NullifierAlreadySpent));
    assert_eq!(hashes(), before, "a two-input payment refused by a cheap check hashes no trailer either");
    let _ = (&mut roots, &mut nulls);
}

/// DW-2104 (D-813 item 3): **`nf_a < nf_b` strictly**. Equal nullifiers and the other order are refused by the node, with one reason, before the root window, the
/// nullifier set and the proof; the sorted pair passes. The wire order is the writer's, so either order is read (the codec is not the rule).
#[test]
fn story_24_7a_equal_or_unordered_nullifiers_are_refused_and_the_sorted_pair_passes() {
    let (_, two, roots, nulls) = passing();
    let mut v = PaymentValidator::standin();
    assert_eq!(v.validate_two_input(&two, 1, &roots, &nulls), Ok(()), "control: nf_a < nf_b");
    for (a, b) in [(nf(11), nf(10)), (nf(10), nf(10)), ([0x20; 32], [0x10; 32])] {
        let mut tx = two.clone();
        tx.nf_a = a;
        tx.nf_b = b;
        tx.root = [0x09; 32]; // not in the window either: the ORDER is decided first
        tx.proof = vec![0xAB; PROOF_LEN];
        assert_eq!(v.validate_two_input(&tx, 1, &roots, &nulls), Err(RejectReason::NullifiersNotCanonical), "{a:?} {b:?}");
    }
    // Strictly ascending as 32-byte big-endian values, not as little-endian ones: 0x0100.. is above 0x00ff..
    let mut tx = two.clone();
    tx.nf_a = {
        let mut f = [0u8; 32];
        f[30] = 0x01;
        f
    };
    tx.nf_b = {
        let mut f = [0u8; 32];
        f[31] = 0xFF;
        f
    };
    tx.proof = standin_proof(&tx.statement_words().unwrap());
    assert_eq!(v.validate_two_input(&tx, 1, &roots, &nulls), Err(RejectReason::NullifiersNotCanonical), "0x0100 > 0x00ff as big-endian");
}

/// DW-2106: **no `as` narrowing of a city from `u32` to `u16`.** A city of a message that does not fit the wire's two bytes is refused by name, at the boundary, and
/// never wrapped into another city (65,536 would wrap to 0); one that fits is carried exactly.
#[test]
fn story_24_7a_a_city_above_the_wire_width_is_refused_never_narrowed() {
    assert_eq!(city_to_wire("city", 65_535), Ok(u16::MAX));
    assert_eq!(city_to_wire("city", 0), Ok(0));
    for city in [65_536u32, 65_537, 131_072, u32::MAX] {
        assert_eq!(city_to_wire("city", city), Err(WireError::FieldTooWide { field: "city", value: u64::from(city), bytes: 2 }));
    }
    let tx = standin_one(false);
    let parts = |city: u32| MessageParts {
        root: &tx.root,
        epoch: tx.epoch,
        city,
        fee: tx.fee,
        owed: tx.owed,
        nullifier: &tx.nullifier,
        out0: &tx.out0,
        out1: &tx.out1,
        ct0: &tx.carried.ct0,
        tag0: &tx.carried.tag0,
        ct1: &tx.carried.ct1,
        tag1: &tx.carried.tag1,
        trailer: &[],
    };
    for city in [65_536u32, 70_000] {
        assert_eq!(
            PaymentTransaction::from_message_parts(parts(city), tx.proof.clone()),
            Err(WireError::FieldTooWide { field: "city", value: u64::from(city), bytes: 2 })
        );
    }
    let back = PaymentTransaction::from_message_parts(parts(u32::from(tx.city)), tx.proof.clone()).unwrap();
    assert_eq!(back, tx);
    // No `as u16` narrowing of a city is left in the payment path or its callers (the guard reads their non-test source).
    for (file, src) in payment_path_sources() {
        for (n, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            assert!(!code.contains("city as u16") && !code.contains("city_a as u16") && !code.contains("city_b as u16"), "{file}:{} narrows a city with `as`", n + 1);
        }
    }
}

/// The non-test source of every file of the payment path: each file read up to its first `#[cfg(test)]`.
fn payment_path_sources() -> Vec<(String, String)> {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut out = Vec::new();
    for dir in ["validation/payment", "blocks/agc_block", "agc_service"] {
        for entry in std::fs::read_dir(root.join(dir)).expect("a source directory") {
            let path = entry.expect("an entry").path();
            if path.extension().and_then(|e| e.to_str()) != Some("rs") {
                continue;
            }
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            if name == "tests.rs" || name.ends_with("_tests.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&path).expect("source");
            let text = text.split("#[cfg(test)]").next().unwrap_or("").to_string();
            out.push((format!("{dir}/{name}"), text));
        }
    }
    out
}

/// ⭐ **D-909 item 3, the guard (Story 14.8's precedent): the old paths are gone.** `wire.rs` and `wire2.rs` do not exist; no non-test source of the payment path, the
/// block codec or the pool reads `k_table.bin`, names a `KTable`, derives a `k`, reads an age, or names a length of the old statement; the old key pins appear in
/// no source of the node's payment path or genesis manifest (the manifest's `artifact.k_table.sha256`, which is NOT the payment path, stays).
#[test]
fn story_24_7a_the_old_paths_are_gone() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/validation/payment");
    for gone in ["wire.rs", "wire2.rs"] {
        assert!(!dir.join(gone).exists(), "{gone} is a removed codec");
    }
    let forbidden = [
        "k_table.bin",
        "KTable",
        "k_table(",
        "k_stepwise",
        "NON_PROOF_WIRE_BYTES",
        "TWO_INPUT_STATEMENT_LEN",
        "TWO_INPUT_WIRE_LEN",
        "transaction_wire_bytes",
        "AgeExceedsWireWidth",
        "BadCiphertextLength",
        "BadTagLength",
        "pub age:",
        "OLD_PIN",
        OLD_ONE_INPUT_PIN,
        OLD_TWO_INPUT_PIN,
    ];
    let sources = payment_path_sources();
    assert!(sources.iter().any(|(f, _)| f == "validation/payment/wire_pair.rs") && sources.len() > 8, "the guard reads the payment path");
    for (file, full) in &sources {
        // Comments may say what was removed; the code may not name it.
        let src = &full.lines().map(|l| l.split("//").next().unwrap_or("")).collect::<Vec<_>>().join("\n");
        // The guard names these strings itself; only non-test source is read, and this file is a test file.
        for word in forbidden {
            // An ALL-CAPS identifier is looked for as a whole word (`TWO_INPUT_WIRE_LEN` is inside the new `PAIR_TWO_INPUT_WIRE_LEN`).
            let whole_word = word.chars().all(|c| c.is_ascii_uppercase() || c == '_');
            let mut from = 0;
            while let Some(i) = src[from..].find(word) {
                let at = from + i;
                let inside = src[..at].chars().next_back().map_or(false, |c| c.is_ascii_alphanumeric() || c == '_');
                assert!(whole_word && inside, "{file} still names `{word}`");
                from = at + word.len();
            }
        }
        // A bare `WIRE_LEN` or `TAG_LEN` / `EPK_LEN` of the old codec (the new constants are all `PAIR_`-prefixed or `MAX_PAYMENT_WIRE_LEN`).
        for (n, line) in src.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("");
            for old in ["WIRE_LEN", "TAG_LEN", "EPK_LEN"] {
                let mut from = 0;
                while let Some(i) = code[from..].find(old) {
                    let at = from + i;
                    let before = code[..at].chars().next_back();
                    let ok = matches!(before, Some('_')) || before.map_or(false, |c| c.is_ascii_alphanumeric());
                    assert!(ok, "{file}:{} names the old `{old}`", n + 1);
                    from = at + old.len();
                }
            }
        }
    }
    let manifest = include_str!("../../../blocks/genesis_manifest.rs");
    let prefix = manifest.split("#[cfg(test)]").next().unwrap();
    for pin in [OLD_ONE_INPUT_PIN, OLD_TWO_INPUT_PIN] {
        assert!(!prefix.contains(pin), "the genesis manifest names an old key pin");
    }
    assert!(prefix.contains("artifact.k_table.sha256"), "the k table's digest stays an artifact line: it is not the payment path");
    // The compiled-in pins are the new ones.
    assert_ne!(GENESIS_VK_SHA256, OLD_ONE_INPUT_PIN);
    assert_ne!(GENESIS_VK_TWO_INPUT_SHA256, OLD_TWO_INPUT_PIN);
}

/// Story 24.7a: the payment codec reads no age: a payment's wire bytes, its statement words, its id and a block's record of it are all the same with any age, because
/// no age exists in them; and the type has no such field (the guard above reads the source). The statement words are ten (one input) and thirteen (two inputs).
#[test]
fn story_24_7a_the_statement_has_ten_and_thirteen_words_and_no_age() {
    assert_eq!(standin_one(false).statement_words().unwrap().len(), 10);
    assert_eq!(standin_two(false).statement_words().unwrap().len(), 13);
    assert_eq!((PAIR_PUBLIC_INPUTS, PAIR_TWO_INPUT_PUBLIC_INPUTS), (10, 13));
    // The six protos that carry a payment or an output say nothing of an age or a `k` except as reserved names.
    let protos = [
        include_str!("../../../proto/transaction.proto"),
        include_str!("../../../proto/block.proto"),
        include_str!("../../../../../../applications/minotari_app_grpc/proto/transaction.proto"),
        include_str!("../../../../../../applications/minotari_app_grpc/proto/block.proto"),
        include_str!("../../../../../../applications/minotari_app_grpc/proto/base_node.proto"),
    ];
    for (i, text) in protos.iter().enumerate() {
        let mut inside_agc = false;
        for (n, line) in text.lines().enumerate() {
            let code = line.split("//").next().unwrap_or("").trim();
            if code.starts_with("message ") {
                inside_agc = code.contains("Agc");
            }
            if !inside_agc || code.starts_with("reserved") {
                continue;
            }
            for banned in [" age =", " k =", " k_index =", " epk ="] {
                assert!(!code.contains(banned), "proto {i}, line {}: an AGC message names `{}`", n + 1, banned.trim());
            }
        }
    }
}

/// A payment of each flag in a pruned record: the record keeps the statement (the trailer in it) and `H(proof)`, the id of a FIRST payment (flag 1) is rebuilt from
/// them equal to the full payment's, and a changed trailer byte in the record is another id (so another body root: the record cannot be doctored).
#[test]
fn story_24_7a_a_pruned_first_payment_rebuilds_its_id_and_a_changed_trailer_byte_is_another_id() {
    use crate::blocks::agc_block::pruned::{PrunedPayment, PrunedTwoInput};
    let net = Network::LocalNet;
    for first in [false, true] {
        let tx = standin_one(first);
        let wire = tx.to_wire_bytes().unwrap();
        let id = transaction_id_of_wire_bytes(net, &wire);
        let kept = PrunedPayment { proof_digest: proof_digest(&tx.proof), statement: tx.to_statement_bytes() };
        assert_eq!(kept.statement.len(), if first { 1_039 } else { 239 });
        assert_eq!(kept.id(net), id, "a pruned payment (flag {}) rebuilds its id", u8::from(first));
        if first {
            for at in [239usize, 240, 270, 271, 1_038] {
                let mut doctored = kept.clone();
                doctored.statement[at] ^= 0x01;
                assert_ne!(doctored.id(net), id, "trailer byte {} of the kept statement is in the id", at - 239);
            }
            let mut doctored = kept.clone();
            doctored.statement[150] = 0; // the flag
            assert_ne!(doctored.id(net), id);
        }
        let tx = standin_two(first);
        let wire = tx.to_wire_bytes().unwrap();
        let id = two_input_transaction_id_of_wire_bytes(net, &wire);
        let kept = PrunedTwoInput { proof_digest: proof_digest(&tx.proof), statement: tx.to_statement_bytes() };
        assert_eq!(kept.statement.len(), if first { 1_081 } else { 281 });
        assert_eq!(kept.id(net), id);
        if first {
            let mut doctored = kept.clone();
            doctored.statement[281 + 400] ^= 0x01;
            assert_ne!(doctored.id(net), id);
        }
    }
}
