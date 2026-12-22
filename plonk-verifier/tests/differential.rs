//! The differential: the Rust verdict against gnark v0.16.4's `Verify`, on the oracle's corpus (circuits/plonk/cmd/agc-plonk-oracle).
//! Rust looser than gnark NEVER passes. Rust stricter passes only for the cases the corpus tags with an asymmetry, which this file lists.

mod common;
use common::*;

use agc_plonk_verifier::{verify, Error, Proof, VerifyingKey, POINT_OFFSETS, POINT_SLOTS};

fn accepts(vk: &VerifyingKey, proof: &[u8], inputs: &[[u8; 32]]) -> bool {
    verify(vk, proof, inputs).is_ok()
}

#[test]
fn the_payment_key_is_the_pinned_cutover_key() {
    let c = load_corpus();
    let vk = main_vk(&c);
    assert_eq!(hex_encode(&vk.fingerprint()), c.vk_main_sha256);
    assert_eq!(c.vk_main_sha256, PINNED_PAYMENT_VK_SHA256, "toolchain/pins.env PLONK_VK_SHA256 (Story 24.7a, the pair-key circuit): vk sha256 f23f200e...ae2f");
    assert_eq!(vk.size(), 1 << 16);
    assert_eq!(vk.public_inputs(), 10);
}

#[test]
fn honest_proofs_are_accepted_and_no_honest_proof_carries_the_identity() {
    let c = load_corpus();
    let vk = main_vk(&c);
    assert!(c.honest.len() >= 5, "at least five distinct honest proofs");
    let mut seen = std::collections::HashSet::new();
    let mut identity_per_slot = [0usize; 9];
    for h in &c.honest {
        assert!(seen.insert(h.proof.clone()), "{}: distinct proofs", h.name);
        verify(&vk, &h.proof, &h.inputs).unwrap_or_else(|e| panic!("{}: an honest proof is refused: {e}", h.name));
        for (slot, off) in POINT_OFFSETS.iter().enumerate() {
            if h.proof[*off] & 0xc0 == 0x40 || h.proof[*off..*off + 32].iter().skip(1).all(|&b| b == 0) && h.proof[*off] & 0x3f == 0 {
                identity_per_slot[slot] += 1;
            }
        }
    }
    // the start-gate measurement: the table row for every slot says "refused" because this is zero for every slot
    for (slot, n) in identity_per_slot.iter().enumerate() {
        println!("identity in slot {:<18}: {} of {} honest proofs", POINT_SLOTS[slot], n, c.honest.len());
        assert_eq!(*n, 0, "an honest proof carries the identity in slot {}: a FINDING for the room, not a quiet exception", POINT_SLOTS[slot]);
    }
}

#[test]
fn every_bit_flip_of_every_proof_gets_gnarks_verdict() {
    let c = load_corpus();
    let vk = main_vk(&c);
    let mut total = 0usize;
    let mut stricter: Vec<String> = vec![];
    for h in &c.honest {
        assert_eq!(h.proof_flips.len(), 4096);
        for i in 0..4096 {
            let gnark = h.proof_flips[i] == b'1';
            let rust = accepts(&vk, &flip(&h.proof, i), &h.inputs);
            total += 1;
            assert!(!(rust && !gnark), "{}: bit {i}: Rust ACCEPTS what gnark refuses", h.name);
            if gnark && !rust {
                stricter.push(format!("{} proof bit {i}", h.name));
            }
        }
    }
    println!("{total} proof bit flips compared; Rust stricter than gnark on {} of them: {:?}", stricter.len(), stricter);
    assert!(stricter.is_empty(), "no asymmetry is expected on a single bit flip of a proof");
}

#[test]
fn every_bit_flip_of_every_public_input_gets_gnarks_verdict() {
    let c = load_corpus();
    let vk = main_vk(&c);
    let mut total = 0usize;
    for h in &c.honest {
        assert_eq!(h.input_flips.len(), 10 * 256);
        for k in 0..10 {
            for j in 0..256 {
                let gnark = h.input_flips[k * 256 + j] == b'1';
                let mut inputs = h.inputs.clone();
                inputs[k] = flip(&inputs[k], j).try_into().unwrap();
                let rust = accepts(&vk, &h.proof, &inputs);
                total += 1;
                assert_eq!(rust, gnark, "{}: input {k} bit {j}", h.name);
            }
        }
    }
    println!("{total} public-input bit flips compared, all equal to gnark's");
}

/// The cases the corpus lists with gnark's verdict. Asymmetries are named: gnark's own 520 B serialisation (a different encoding of the
/// same proof) and a public input written as v + r (gnark's reducing reader sees the same field element).
#[test]
fn the_other_variants_get_gnarks_verdict_and_the_asymmetries_are_exactly_the_listed_ones() {
    let c = load_corpus();
    let main = main_vk(&c);
    let toy = VerifyingKey::from_bytes(&c.vk_toy).expect("the toy key parses");
    assert_eq!(hex_encode(&toy.fingerprint()), c.vk_toy_sha256);
    let mut listed: Vec<String> = vec![];
    let mut accepted_by_both = vec![];
    for case in &c.cases {
        let vk = if case.key == "toy" { &toy } else { &main };
        let rust = accepts(vk, &case.proof, &case.inputs);
        assert!(!(rust && !case.gnark_accepts), "{}: Rust ACCEPTS what gnark refuses", case.id);
        if case.gnark_accepts && !rust {
            assert!(case.asym.is_some(), "{}: gnark accepts, Rust refuses, and the case is not a listed asymmetry", case.id);
            listed.push(format!("{} ({})", case.id, case.asym.clone().unwrap()));
        } else if case.gnark_accepts && rust {
            accepted_by_both.push(case.id.clone());
        }
    }
    println!("{} cases compared", c.cases.len());
    println!("accepted by both: {accepted_by_both:?}");
    println!("ASYMMETRIES (Rust stricter, by name): {listed:?}");
    assert_eq!(accepted_by_both, vec!["toy_proof_on_toy_key".to_string()]);
    let mut want: Vec<String> = vec!["gnark_native_520 (length_512_only)".to_string()];
    want.extend((0..10).map(|k| format!("input_{k}_plus_r (input_alias_refused)")));
    assert_eq!(listed, want);
}

#[test]
fn the_key_for_a_different_circuit_accepts_its_own_proof_and_only_that() {
    let c = load_corpus();
    let toy = VerifyingKey::from_bytes(&c.vk_toy).unwrap();
    let main = main_vk(&c);
    let t = c.cases.iter().find(|x| x.id == "toy_proof_on_toy_key").unwrap();
    verify(&toy, &t.proof, &t.inputs).expect("the toy proof under the toy key");
    assert_eq!(verify(&main, &t.proof, &t.inputs).unwrap_err(), Error::AlgebraicRelation);
    let h = &c.honest[0];
    assert!(verify(&toy, &h.proof, &h.inputs).is_err());
}

#[test]
fn a_wrong_number_of_public_inputs_is_refused_by_name() {
    let c = load_corpus();
    let vk = main_vk(&c);
    let h = &c.honest[0];
    assert_eq!(verify(&vk, &h.proof, &h.inputs[..9]).unwrap_err(), Error::PublicInputCount { got: 9, want: 10 });
    let mut more = h.inputs.clone();
    more.push([0u8; 32]);
    assert_eq!(verify(&vk, &h.proof, &more).unwrap_err(), Error::PublicInputCount { got: 11, want: 10 });
    assert_eq!(verify(&vk, &h.proof, &[]).unwrap_err(), Error::PublicInputCount { got: 0, want: 10 });
}

#[test]
fn the_parsed_honest_proofs_round_trip() {
    let c = load_corpus();
    for h in &c.honest {
        let p = Proof::from_bytes(&h.proof).unwrap();
        assert_eq!(p.to_bytes().as_slice(), h.proof.as_slice());
    }
}
