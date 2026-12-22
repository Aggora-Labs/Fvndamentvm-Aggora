//! Story 14.7: the verifier's SECOND SHAPE (13 public inputs, the two-input circuit; 17 before Story 24.7a, the one cutover) against gnark v0.16.4's `Verify`, on the oracle's corpus2
//! (circuits/plonk/cmd/agc-plonk-oracle `corpus2`). Same rule as differential.rs: Rust looser than gnark NEVER passes; Rust stricter passes only for the
//! cases the corpus tags with an asymmetry, which this file lists. The one-input corpus and tests are untouched.

mod common;
use common::*;

use agc_plonk_verifier::{verify, Error, Shape, VerifyingKey, PUBLIC_INPUTS, PUBLIC_INPUTS_TWO};
use std::path::PathBuf;

/// toolchain/pins.env PLONK2_VK_SHA256 (Story 24.7a: the pair-key circuit's key under the Ignition points; circuits/plonk/results/setup-24-7a.txt).
const PINNED_TWO_INPUT_VK_SHA256: &str = "bb483429bd2e760be00c7400f4d36764d0cd29f9bc1b0d616859621a711df709";

struct Honest2 {
    name: String,
    proof: Vec<u8>,
    inputs: Vec<[u8; 32]>,
    proof_flips: Vec<u8>,
    input_flips: Vec<u8>,
}
struct Case2 {
    id: String,
    gnark_accepts: bool,
    asym: Option<String>,
    key: String,
    proof: Vec<u8>,
    inputs: Vec<[u8; 32]>,
}
struct Corpus2 {
    vk_two: Vec<u8>,
    vk_two_sha256: String,
    vk_one: Vec<u8>,
    honest: Vec<Honest2>,
    cases: Vec<Case2>,
}

fn dir2() -> PathBuf {
    match std::env::var_os("AGC_PLONK_CORPUS2") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("corpus2"),
    }
}

fn inputs_of(s: &str) -> Vec<[u8; 32]> {
    if s == "-" {
        return vec![];
    }
    s.split(',').map(|h| hex_decode(h).try_into().expect("an input is 32 bytes")).collect()
}

fn load2() -> Corpus2 {
    let dir = dir2();
    let text = std::fs::read_to_string(dir.join("corpus2.txt")).unwrap_or_else(|e| {
        panic!(
            "prerequisite missing: {}/corpus2.txt ({e}). Make it with: (cd circuits/plonk && go run -mod=vendor ./cmd/agc-plonk setup -circuit two -out $SCRATCH/keys2 && \
             go run -mod=vendor ./cmd/agc-plonk setup -out $SCRATCH/keys1 && go run -mod=vendor ./cmd/agc-plonk-oracle corpus2 -keys2 $SCRATCH/keys2 -keys1 $SCRATCH/keys1 \
             -out ../../plonk-verifier/corpus2); see plonk-verifier/README.md",
            dir.display()
        )
    });
    let mut c = Corpus2 { vk_two: vec![], vk_two_sha256: String::new(), vk_one: vec![], honest: vec![], cases: vec![] };
    for line in text.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = line.split_whitespace().collect();
        match f[0] {
            "vk" => {
                let bytes = std::fs::read(dir.join(f[2])).expect("vk file");
                if f[1] == "two" {
                    c.vk_two = bytes;
                    c.vk_two_sha256 = f[3].to_string();
                } else {
                    c.vk_one = bytes;
                }
            }
            "honest" => c.honest.push(Honest2 {
                name: f[1].into(),
                proof: hex_decode(f[2]),
                inputs: inputs_of(f[3]),
                proof_flips: f[4].as_bytes().to_vec(),
                input_flips: f[5].as_bytes().to_vec(),
            }),
            "case" => c.cases.push(Case2 {
                id: f[1].into(),
                gnark_accepts: f[2] == "accept",
                asym: if f[3] == "-" { None } else { Some(f[3].into()) },
                key: f[4].into(),
                proof: if f[5] == "-" { vec![] } else { hex_decode(f[5]) },
                inputs: inputs_of(f[6]),
            }),
            other => panic!("unknown corpus record {other}"),
        }
    }
    c
}

fn two(c: &Corpus2) -> VerifyingKey {
    VerifyingKey::from_bytes_for(Shape::TwoInput, &c.vk_two).expect("the two-input key parses as the two-input shape")
}
fn one(c: &Corpus2) -> VerifyingKey {
    VerifyingKey::from_bytes(&c.vk_one).expect("the one-input key parses")
}
fn accepts(vk: &VerifyingKey, proof: &[u8], inputs: &[[u8; 32]]) -> bool {
    verify(vk, proof, inputs).is_ok()
}

#[test]
fn the_two_input_key_is_the_pinned_cutover_key_and_has_13_inputs_in_a_2_pow_17_domain() {
    let c = load2();
    let vk = two(&c);
    assert_eq!(hex_encode(&vk.fingerprint()), c.vk_two_sha256);
    assert_eq!(c.vk_two_sha256, PINNED_TWO_INPUT_VK_SHA256, "toolchain/pins.env PLONK2_VK_SHA256");
    assert_eq!(vk.size(), 1 << 17);
    assert_eq!(vk.public_inputs(), PUBLIC_INPUTS_TWO);
    assert_eq!(vk.shape(), Shape::TwoInput);
    assert_eq!(hex_encode(&one(&c).fingerprint()), PINNED_PAYMENT_VK_SHA256, "the one-input key is the pinned cutover key");
}

#[test]
fn a_key_is_read_for_the_shape_the_caller_names_and_for_no_other() {
    let c = load2();
    // the one-input reader (the old API) refuses the two-input key, by name; and the reverse
    match VerifyingKey::from_bytes(&c.vk_two) {
        Err(Error::Key(what)) => assert_eq!(what, "Shape: NbPublicVariables is not 10"),
        _ => panic!("the two-input key was parsed as a one-input key"),
    }
    match VerifyingKey::from_bytes_for(Shape::TwoInput, &c.vk_one) {
        Err(Error::Key(what)) => assert_eq!(what, "Shape: NbPublicVariables is not 13"),
        _ => panic!("the one-input key was parsed as a two-input key"),
    }
    assert_eq!(VerifyingKey::from_bytes_for(Shape::OneInput, &c.vk_one).unwrap().public_inputs(), PUBLIC_INPUTS);
}

#[test]
fn honest_two_input_proofs_are_accepted_and_no_honest_proof_carries_the_identity() {
    let c = load2();
    let vk = two(&c);
    assert!(c.honest.len() >= 5, "at least five distinct honest two-input proofs");
    let mut seen = std::collections::HashSet::new();
    for h in &c.honest {
        assert!(seen.insert(h.proof.clone()), "{}: distinct proofs", h.name);
        assert_eq!(h.inputs.len(), 13);
        verify(&vk, &h.proof, &h.inputs).unwrap_or_else(|e| panic!("{}: an honest proof is refused: {e}", h.name));
        for off in agc_plonk_verifier::POINT_OFFSETS {
            assert_ne!(h.proof[off] & 0xc0, 0x40, "{}: an honest proof carries the identity", h.name);
        }
    }
}

#[test]
fn every_bit_flip_of_every_two_input_proof_gets_gnarks_verdict() {
    let c = load2();
    let vk = two(&c);
    let mut total = 0usize;
    for h in &c.honest {
        assert_eq!(h.proof_flips.len(), 4096);
        for i in 0..4096 {
            let gnark = h.proof_flips[i] == b'1';
            let rust = accepts(&vk, &flip(&h.proof, i), &h.inputs);
            total += 1;
            assert!(!(rust && !gnark), "{}: bit {i}: Rust ACCEPTS what gnark refuses", h.name);
            assert_eq!(rust, gnark, "{}: bit {i}: no asymmetry is expected on a single bit flip of a proof", h.name);
        }
    }
    println!("{total} proof bit flips compared, all equal to gnark's");
}

#[test]
fn every_bit_flip_of_every_public_input_gets_gnarks_verdict_and_each_tuple_is_bound() {
    let c = load2();
    let vk = two(&c);
    let mut total = 0usize;
    for h in &c.honest {
        assert_eq!(h.input_flips.len(), 13 * 256);
        for k in 0..13 {
            for j in 0..256 {
                let gnark = h.input_flips[k * 256 + j] == b'1';
                let mut inputs = h.inputs.clone();
                inputs[k] = flip(&inputs[k], j).try_into().unwrap();
                let rust = accepts(&vk, &h.proof, &inputs);
                total += 1;
                assert_eq!(rust, gnark, "{}: input {k} bit {j}", h.name);
                assert!(!rust, "{}: input {k} bit {j}: a flipped input still verifies (a tuple is not bound)", h.name);
            }
        }
    }
    println!("{total} public-input bit flips compared, all equal to gnark's (every city and owed of both inputs is bound)");
}

#[test]
fn the_other_variants_get_gnarks_verdict_and_the_asymmetries_are_exactly_the_listed_ones() {
    let c = load2();
    let (vk2, vk1) = (two(&c), one(&c));
    let mut listed: Vec<String> = vec![];
    let mut accepted_by_both = vec![];
    for case in &c.cases {
        let vk = if case.key == "one" { &vk1 } else { &vk2 };
        let rust = accepts(vk, &case.proof, &case.inputs);
        assert!(!(rust && !case.gnark_accepts), "{}: Rust ACCEPTS what gnark refuses", case.id);
        if case.gnark_accepts && !rust {
            assert!(case.asym.is_some(), "{}: gnark accepts, Rust refuses, and the case is not a listed asymmetry", case.id);
            listed.push(format!("{} ({})", case.id, case.asym.clone().unwrap()));
        } else if case.gnark_accepts && rust {
            accepted_by_both.push(case.id.clone());
        }
    }
    println!("{} cases compared; accepted by both: {accepted_by_both:?}; asymmetries: {listed:?}", c.cases.len());
    assert_eq!(accepted_by_both, vec!["one_proof_on_one_key".to_string()]);
    let mut want: Vec<String> = vec!["gnark_native_520 (length_512_only)".to_string()];
    want.extend((0..13).map(|k| format!("input_{k}_plus_r (input_alias_refused)")));
    assert_eq!(listed, want);
}

#[test]
fn a_proof_under_the_other_circuits_key_is_refused_by_name_in_both_directions() {
    let c = load2();
    let (vk2, vk1) = (two(&c), one(&c));
    let find = |id: &str| c.cases.iter().find(|x| x.id == id).unwrap();
    let a = find("one_proof_on_two_key");
    assert_eq!(a.inputs.len(), 10);
    assert_eq!(verify(&vk2, &a.proof, &a.inputs).unwrap_err(), Error::PublicInputCount { got: 10, want: 13 });
    let b = find("two_proof_on_one_key");
    assert_eq!(b.inputs.len(), 13);
    assert_eq!(verify(&vk1, &b.proof, &b.inputs).unwrap_err(), Error::PublicInputCount { got: 13, want: 10 });
    // the right COUNT does not help: padded or cut inputs reach the algebra and fail there, whatever the proof
    let pad = find("one_proof_padded_inputs_on_two_key");
    assert!(verify(&vk2, &pad.proof, &pad.inputs).is_err());
    let cut = find("two_proof_cut_inputs_on_one_key");
    assert!(verify(&vk1, &cut.proof, &cut.inputs).is_err());
    // a two-input proof under the two-input key but with 12 or 14 inputs is refused by count
    let h = &c.honest[0];
    assert_eq!(verify(&vk2, &h.proof, &h.inputs[..12]).unwrap_err(), Error::PublicInputCount { got: 12, want: 13 });
    let mut more = h.inputs.clone();
    more.push([0u8; 32]);
    assert_eq!(verify(&vk2, &h.proof, &more).unwrap_err(), Error::PublicInputCount { got: 14, want: 13 });
}

#[test]
fn the_nullifiers_or_the_tuples_exchanged_are_refused() {
    let c = load2();
    let vk = two(&c);
    for id in ["nullifiers_exchanged", "tuples_exchanged"] {
        let k = c.cases.iter().find(|x| x.id == id).unwrap();
        assert!(!k.gnark_accepts);
        assert!(!accepts(&vk, &k.proof, &k.inputs), "{id}");
    }
}
