//! `ct_binding()`: ⚠️ **a labelled alternative, not AGC's binding.** AGC binds each output's ciphertext with Story 2.4's
//! in-circuit Poseidon2 digest (`circuits/payment/`; `bind/payment.sh`). This is the one-public-input construction
//! `bind/bind.sh` measured on the superseded `archive/experiments/money-flow/noir/pay`, kept as an input to Story 2.4's pending operator action on
//! the digests. Under THAT construction the circuit checks nothing about the hash, so the only thing standing between a
//! relay and a swapped ciphertext would be that this function changes whenever any bound byte does. These tests are that
//! property.
//!
//! `[CANDIDATE]` The hash is BLAKE2b-256, personalised `AGC_ct_bind`, over `epk || tag field || ciphertext` of each output
//! in order, truncated to 31 bytes and written big-endian in 32 (so it is a BN254 field element).

use note_encryption::block::{other_addresses, wallet};
use note_encryption::*;
use zcash_note_encryption::note_bytes::NoteBytesData;

fn real_pair() -> (Output, Output) {
    let alice = wallet("bind", 0);
    let bob = other_addresses(1).remove(0);
    let a = encrypt(&Note { to: bob, value: 40_000_000_000, rseed: [1; 32], epoch: 3 });
    let b = encrypt(&Note { to: alice.address(), value: 54_250_380_000, rseed: [2; 32], epoch: 3 });
    (a, b)
}

/// Flip byte `pos` (0..120 = epk, tag field, ciphertext, in the order `bound_bytes()` lays them out) of `o`.
fn flip(o: &Output, pos: usize) -> Output {
    let mut o = o.clone();
    match pos {
        0..=31 => o.epk[pos] ^= 1,
        32..=63 => o.tag_field[pos - 32] ^= 1,
        64..=119 => o.ct.0[pos - 64] ^= 1,
        _ => panic!("position {pos} is outside the 120 bound bytes"),
    }
    o
}

#[test]
fn flip_helper_touches_exactly_one_bound_byte() {
    let (a, _) = real_pair();
    for pos in 0..ENCRYPTION_LEN {
        let (x, y) = (a.bound_bytes(), flip(&a, pos).bound_bytes());
        let diff: Vec<usize> = (0..x.len()).filter(|&i| x[i] != y[i]).collect();
        assert_eq!(diff, [pos], "the helper must change bound byte {pos} and no other");
    }
}

#[test]
fn flipping_any_single_bound_byte_of_either_output_changes_the_binding() {
    let (a, b) = real_pair();
    let honest = ct_binding(&[&a, &b]);
    for pos in 0..ENCRYPTION_LEN {
        // epk is bytes 0..32, the tag field 32..64 (byte 32 is the view tag), the ciphertext 64..120
        assert_ne!(ct_binding(&[&flip(&a, pos), &b]), honest, "byte {pos} of the FIRST output is not bound");
        assert_ne!(ct_binding(&[&a, &flip(&b, pos)]), honest, "byte {pos} of the SECOND output is not bound");
    }
}

#[test]
fn every_bit_of_a_byte_matters_not_only_the_lowest() {
    let (a, b) = real_pair();
    let honest = ct_binding(&[&a, &b]);
    for bit in 0..8 {
        for pos in [0usize, 31, 32, 33, 63, 64, 119] {
            let mut o = a.clone();
            match pos {
                0..=31 => o.epk[pos] ^= 1 << bit,
                32..=63 => o.tag_field[pos - 32] ^= 1 << bit,
                _ => o.ct.0[pos - 64] ^= 1 << bit,
            }
            assert_ne!(ct_binding(&[&o, &b]), honest, "bit {bit} of byte {pos}");
        }
    }
}

#[test]
fn the_commitment_is_not_in_the_binding_because_the_circuit_already_has_it() {
    // The commitment is a public OUTPUT of the payment circuit, bound by the proof itself; ct_binding covers what the
    // circuit does not see. If this ever fails, the binding has quietly grown to cover it (fine, but say so in the README).
    let (a, b) = real_pair();
    let mut a2 = a.clone();
    a2.cm.0[0] ^= 1;
    assert_eq!(ct_binding(&[&a2, &b]), ct_binding(&[&a, &b]));
}

#[test]
fn swapping_the_two_outputs_changes_the_binding() {
    let (a, b) = real_pair();
    assert_ne!(a.bound_bytes(), b.bound_bytes());
    assert_ne!(ct_binding(&[&a, &b]), ct_binding(&[&b, &a]));
}

#[test]
fn dropping_or_duplicating_an_output_changes_the_binding() {
    let (a, b) = real_pair();
    let both = ct_binding(&[&a, &b]);
    assert_ne!(ct_binding(&[&a]), both, "dropping the second");
    assert_ne!(ct_binding(&[&b]), both, "dropping the first");
    assert_ne!(ct_binding(&[&a, &a]), ct_binding(&[&a]), "duplicating");
    assert_ne!(ct_binding(&[]), both);
    assert_ne!(ct_binding(&[]), ct_binding(&[&a]));
}

#[test]
fn the_top_byte_is_zero_so_it_is_a_bn254_field_element() {
    // 31 bytes of hash, big-endian in 32: below 2^248, far below BN254's modulus (~2^253.6).
    let (a, b) = real_pair();
    assert_eq!(ct_binding(&[&a, &b])[0], 0);
    // ... for any input, not only a lucky one
    for i in 0..300u32 {
        let mut o = a.clone();
        o.epk[..4].copy_from_slice(&i.to_le_bytes());
        assert_eq!(ct_binding(&[&o, &b])[0], 0, "input {i}");
        assert_eq!(ct_binding(&[&o])[0], 0, "input {i}, one output");
    }
    assert_eq!(ct_binding(&[])[0], 0);
}

#[test]
fn it_is_deterministic() {
    let (a, b) = real_pair();
    assert_eq!(ct_binding(&[&a, &b]), ct_binding(&[&a, &b]));
}

/// A known-answer vector from an INDEPENDENT implementation: Python's `hashlib.blake2b(data, digest_size=32,
/// person=b"AGC_ct_bind")` over the 240 bound bytes below, first 31 bytes, one leading zero byte.
///
/// ```python
/// a = bytes([0x01])*32 + bytes([0xa5]) + bytes([0x02])*31 + bytes([0x03])*56
/// b = bytes([0x11])*32 + bytes([0x5a]) + bytes([0x12])*31 + bytes([0x13])*56
/// bytes([0]) + hashlib.blake2b(a + b, digest_size=32, person=b"AGC_ct_bind").digest()[:31]
/// ```
fn fixed(epk: u8, tag0: u8, tag: u8, ct: u8) -> Output {
    let mut tag_field = [tag; 32];
    tag_field[0] = tag0;
    Output { cm: Commitment([0; 32]), epk: [epk; 32], tag_field, ct: NoteBytesData([ct; CIPHERTEXT_LEN]) }
}

fn unhex(s: &str) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

#[test]
fn known_answer_vectors_from_an_independent_blake2b() {
    let a = fixed(0x01, 0xa5, 0x02, 0x03);
    let b = fixed(0x11, 0x5a, 0x12, 0x13);
    assert_eq!(a.bound_bytes().len(), 120);
    assert_eq!(ct_binding(&[&a, &b]), unhex("00f5e6f32f262cddafc347158275d4c65b4513ab22cb71f96e78be319e9d5f57"));
    assert_eq!(ct_binding(&[&a]), unhex("00f2bfa842e88ca6feab6dbec25020ea5e431ac2a3c4716295344f49e82ce5bf"));
    assert_eq!(ct_binding(&[&b, &a]), unhex("006f293bd160565c5df86f921f0fc04874a2b42f3df036857df6e667c3ccf64c"));
    assert_eq!(ct_binding(&[]), unhex("0096c6e70feac5c0245d3a5d7e7fd684b03a001d25b61d93039a968f849825b1"));
}
