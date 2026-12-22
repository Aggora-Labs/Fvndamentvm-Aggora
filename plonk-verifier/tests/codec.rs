//! The strict codec: one test per row of the legal-encoding table (README), none needing the corpus or a key.
//! Every test is named `row_*`; the mutation suite (mutants.py) names the test that must go red when a check is deleted.

mod common;
use common::*;

use agc_plonk_verifier::{parse_public_inputs, Error, Proof, POINT_SLOTS, SCALAR_SLOTS};

fn expect_err(b: &[u8]) -> Error {
    match Proof::from_bytes(b) {
        Ok(_) => panic!("parsed what must be refused"),
        Err(e) => e,
    }
}

#[test]
fn row_synthetic_proof_parses_and_round_trips() {
    let b = synthetic_proof();
    let p = Proof::from_bytes(&b).expect("the synthetic proof is legal");
    assert_eq!(p.to_bytes(), b);
}

#[test]
fn row_length_is_exactly_512() {
    let b = synthetic_proof();
    assert!(matches!(expect_err(&[]), Error::ProofLength { got: 0 }));
    assert!(matches!(expect_err(&b[..1]), Error::ProofLength { got: 1 }));
    assert!(matches!(expect_err(&b[..511]), Error::ProofLength { got: 511 }));
    let mut long = b.to_vec();
    long.push(0);
    assert!(matches!(expect_err(&long), Error::ProofLength { got: 513 }));
    // gnark's own serialisation is 520 B: a different encoding of one proof, refused
    long.extend_from_slice(&[0u8; 7]);
    assert!(matches!(expect_err(&long), Error::ProofLength { got: 520 }));
    assert!(matches!(expect_err(&vec![0u8; 1 << 20]), Error::ProofLength { got: 1_048_576 }));
}

#[test]
fn row_point_x_at_or_above_p_in_each_slot() {
    let p = fq_modulus_be();
    let mut all_ones = [0xffu8; 32];
    all_ones[0] = 0x3f; // x = 2^254 - 1, flags left to the caller
    for slot in 0..9 {
        for x in [p, all_ones] {
            for flag in [0x80u8, 0xc0] {
                let mut b = synthetic_proof();
                let off = point_offset(slot);
                b[off..off + 32].copy_from_slice(&x);
                b[off] |= flag;
                assert_eq!(expect_err(&b), Error::PointXNotCanonical { slot: POINT_SLOTS[slot] }, "slot {slot}");
            }
        }
        // p + 1, p + 2: also above
        let mut x = p;
        x[31] = x[31].wrapping_add(1);
        let mut b = synthetic_proof();
        let off = point_offset(slot);
        b[off..off + 32].copy_from_slice(&x);
        b[off] |= 0x80;
        assert_eq!(expect_err(&b), Error::PointXNotCanonical { slot: POINT_SLOTS[slot] });
    }
}

#[test]
fn row_scalar_at_or_above_r_in_each_slot() {
    let r = fr_modulus_be();
    for slot in 0..7 {
        for v in [r, [0xffu8; 32]] {
            let mut b = synthetic_proof();
            let off = scalar_offset(slot);
            b[off..off + 32].copy_from_slice(&v);
            assert_eq!(expect_err(&b), Error::ScalarNotCanonical { slot: SCALAR_SLOTS[slot] }, "slot {slot}");
        }
        // r - 1 is legal
        let mut v = r;
        v[31] -= 1;
        let mut b = synthetic_proof();
        let off = scalar_offset(slot);
        b[off..off + 32].copy_from_slice(&v);
        Proof::from_bytes(&b).expect("r - 1 is a legal scalar");
    }
}

#[test]
fn row_flags_00_uncompressed_is_refused_in_each_slot() {
    for slot in 0..9 {
        let mut b = synthetic_proof();
        b[point_offset(slot)] &= 0x3f;
        assert_eq!(expect_err(&b), Error::PointUncompressed { slot: POINT_SLOTS[slot] });
    }
}

#[test]
fn row_flags_01_identity_is_refused_in_each_slot() {
    for slot in 0..9 {
        // the canonical identity encoding
        let mut b = synthetic_proof();
        let off = point_offset(slot);
        b[off..off + 32].copy_from_slice(&[0u8; 32]);
        b[off] = 0x40;
        assert_eq!(expect_err(&b), Error::PointIdentity { slot: POINT_SLOTS[slot] });
        // flags 01 with anything else in the slot is refused too
        let mut b = synthetic_proof();
        b[off] = (b[off] & 0x3f) | 0x40;
        assert_eq!(expect_err(&b), Error::PointIdentity { slot: POINT_SLOTS[slot] });
    }
}

#[test]
fn row_flags_10_and_11_are_the_two_legal_sign_forms_and_each_is_one_point() {
    for slot in 0..9 {
        let b = synthetic_proof();
        let off = point_offset(slot);
        let base = Proof::from_bytes(&b).unwrap();
        let mut flipped = b;
        flipped[off] ^= 0x40; // 10 <-> 11: the negated point, a different but legal point
        let other = Proof::from_bytes(&flipped).expect("the other sign form is legal");
        assert_ne!(base, other, "slot {slot}: the two sign flags are two points");
        assert_eq!(other.to_bytes(), flipped);
    }
}

#[test]
fn row_point_off_the_curve_in_each_slot() {
    let x = off_curve_x();
    for slot in 0..9 {
        for flag in [0x80u8, 0xc0] {
            let mut b = synthetic_proof();
            let off = point_offset(slot);
            b[off..off + 32].copy_from_slice(&x);
            b[off] |= flag;
            assert_eq!(expect_err(&b), Error::PointNotOnCurve { slot: POINT_SLOTS[slot] }, "slot {slot}");
        }
    }
}

#[test]
fn row_public_input_at_or_above_r_for_each_input() {
    let r = fr_modulus_be();
    for index in 0..10 {
        for v in [r, [0xffu8; 32]] {
            let mut inputs = vec![[0u8; 32]; 10];
            inputs[index] = v;
            assert_eq!(parse_public_inputs(&inputs).unwrap_err(), Error::PublicInputNotCanonical { index });
        }
    }
    let mut ok = r;
    ok[31] -= 1;
    assert!(parse_public_inputs(&vec![ok; 10]).is_ok());
}

#[test]
fn row_round_trip_and_no_two_byte_strings_parse_to_one_proof() {
    // Over a large fixed-seed sample of single and multiple byte changes of a legal proof: whenever the result parses, it re-encodes to
    // exactly the input. That is injectivity: if a and b both parse to P then a = encode(P) = b.
    let base = synthetic_proof();
    let mut rng = Rng(0x9e3779b97f4a7c15);
    let mut parsed = 0u32;
    for _ in 0..60_000 {
        let mut b = base;
        for _ in 0..1 + rng.below(3) {
            let i = rng.below(512) as usize;
            b[i] = rng.next() as u8;
        }
        if let Ok(p) = Proof::from_bytes(&b) {
            parsed += 1;
            assert_eq!(p.to_bytes(), b);
        }
    }
    assert!(parsed > 100, "the sample must exercise the accepting path (parsed {parsed})");
}
