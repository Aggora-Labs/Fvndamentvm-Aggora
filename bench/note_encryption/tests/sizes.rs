//! The bytes one output adds to a transaction, asserted on a real encrypted output (Story 1.6, task 3).
//! `[MEASURED]`: these are `len()` of the serialised record, not arithmetic.

use note_encryption::block::{other_addresses, wallet};
use note_encryption::*;
use zcash_note_encryption::{Domain, EphemeralKeyBytes};

fn sample_output() -> (Output, Ivk, Note) {
    let ivk = wallet("size", 1);
    let note = Note { to: ivk.address(), value: 123_456_789, rseed: [9; 32], epoch: 7 };
    (encrypt(&note), ivk, note)
}

#[test]
fn one_output_is_152_bytes_of_which_120_are_the_note_encryption() {
    let (out, _, _) = sample_output();
    let wire = out.to_bytes();
    assert_eq!(wire.len(), 152);
    assert_eq!(wire.len(), OUTPUT_LEN);
    assert_eq!(out.bound_bytes().len(), 120);
    assert_eq!(ENCRYPTION_LEN, 120);
    assert_eq!(COMMITMENT_LEN, 32, "the commitment was already in the transaction");
}

#[test]
fn the_ciphertext_is_the_plaintext_and_poly1305s_tag_and_nothing_else() {
    let (out, _, _) = sample_output();
    assert_eq!(PLAINTEXT_LEN, 40, "value (8) and rseed (32): no memo, no version byte, no diversifier");
    assert_eq!(aead_overhead(), 16);
    assert_eq!(out.ct.0.len(), PLAINTEXT_LEN + 16);
    assert_eq!(out.ct.0.len(), 56);
}

#[test]
fn the_ephemeral_key_is_one_32_byte_compressed_grumpkin_point() {
    let (out, _, _) = sample_output();
    assert_eq!(out.epk.len(), 32);
    assert!(AgcDomain::epk(&EphemeralKeyBytes(out.epk)).is_some(), "it must decompress to a point");
}

#[test]
fn the_tag_field_is_32_bytes_with_byte_0_the_view_tag_and_the_rest_reserved() {
    let (out, ivk, _) = sample_output();
    assert_eq!(out.tag_field.len(), 32);
    let epk = AgcDomain::epk(&EphemeralKeyBytes(out.epk)).unwrap();
    let secret = AgcDomain::ka_agree_dec(&ivk, &epk);
    assert_eq!(out.tag_field[0], view_tag(&secret), "byte 0 is the view tag the recipient recomputes");
    assert!(out.tag_field[1..].iter().all(|b| *b == 0), "31 bytes reserved for tag lookup, zero for now");
}

#[test]
fn every_output_has_the_same_length_whatever_it_carries() {
    // Length must not leak: a zero value, a huge value and a different recipient all give 152 bytes.
    let others = other_addresses(3);
    for (i, value) in [0u64, 1, u64::MAX].into_iter().enumerate() {
        let n = Note { to: others[i].clone(), value, rseed: [i as u8; 32], epoch: 0 };
        assert_eq!(encrypt(&n).to_bytes().len(), OUTPUT_LEN);
    }
}

#[test]
fn what_story_2_4_calls_the_ciphertext_is_epk_then_the_aead_ciphertext_88_bytes() {
    // circuits/payment's CT_LEN (bind/payment.sh sets its scratch copy to PAYMENT_CT_LEN, read from bin/binding).
    let (out, _, _) = sample_output();
    let blob = out.payment_ct_bytes();
    assert_eq!(PAYMENT_CT_LEN, 88);
    assert_eq!(&blob[..32], &out.epk, "epk first: a relay that swaps it must break the digest");
    assert_eq!(&blob[32..], &out.ct.0[..], "then the AEAD ciphertext");
    // Together with the tag field, exactly the 120 B of encryption on the wire: nothing unbound, nothing twice.
    assert_eq!(PAYMENT_CT_LEN + TAG_FIELD_LEN, ENCRYPTION_LEN);
    let mut a = blob.to_vec();
    a.extend_from_slice(&out.tag_field);
    let (mut x, mut y) = (a.clone(), out.bound_bytes());
    x.sort_unstable();
    y.sort_unstable();
    assert_eq!(x, y, "the same bytes as bound_bytes(), in Story 2.4's order");
}

#[test]
fn throughput_py_types_the_same_output_layout_as_this_crate() {
    // throughput.py derives design.md §9, D-32 and Q-C28 from these four sizes. It types them as literals, so a layout
    // change here (an uncompressed epk, say) must fail a test until the script is changed with it.
    let py = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/throughput.py")).unwrap();
    let want = format!(
        "COMMITMENT_B, EPK_B, TAG_FIELD_B, CT_B = {COMMITMENT_LEN}, {EPK_LEN}, {TAG_FIELD_LEN}, {CIPHERTEXT_LEN}"
    );
    assert_eq!(py.lines().filter(|l| l.trim_end() == want).count(), 1, "throughput.py must carry exactly: {want}");
}
