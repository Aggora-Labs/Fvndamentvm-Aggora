//! The verifying-key parser: every refusal names its check. Needs the corpus' payment key.

mod common;
use common::*;

use agc_plonk_verifier::{Error, VerifyingKey};

const SIZE: usize = 16;
const SIZE_INV: usize = 24;
const GENERATOR: usize = 56;
const NB_PUBLIC: usize = 88;
const COSET: usize = 96;
const S0: usize = 128;
const QL: usize = 224;
const QK: usize = 352;
const QCP_COUNT: usize = 384;
const KZG_G1: usize = 388;
const G2_0: usize = 420;
const G2_1: usize = 484;
const LINES: usize = 548;
const CCI_COUNT: usize = 34340;

fn key() -> Vec<u8> {
    load_corpus().vk_main
}

fn refused(b: &[u8]) -> String {
    match VerifyingKey::from_bytes(b) {
        Ok(_) => panic!("a key that must be refused was parsed"),
        Err(Error::Key(what)) => what.to_string(),
        Err(e) => panic!("not a Key refusal: {e}"),
    }
}

fn set(mut b: Vec<u8>, off: usize, v: &[u8]) -> Vec<u8> {
    b[off..off + v.len()].copy_from_slice(v);
    b
}

#[test]
fn key_row_the_real_key_parses_and_every_length_change_is_refused() {
    let k = key();
    assert_eq!(k.len(), 34_344);
    VerifyingKey::from_bytes(&k).unwrap();
    assert!(refused(&k[..k.len() - 1]).starts_with("KeyLength"));
    assert!(refused(&[k.clone(), vec![0]].concat()).starts_with("KeyLength"));
    assert!(refused(&[]).starts_with("KeyLength"));
}

#[test]
fn key_row_marker_and_version() {
    let k = key();
    assert!(refused(&set(k.clone(), 0, &[0, 0, 0, 0, 0, 0, 0, 1])).starts_with("KeyVersion"), "a legacy (unversioned) key");
    assert!(refused(&set(k.clone(), 8, &[0, 0, 0, 0, 0, 0, 0, 2])).starts_with("KeyVersion"));
    assert!(refused(&set(k, 8, &[0, 0, 0, 0, 0, 0, 0, 0])).starts_with("KeyVersion"));
}

#[test]
fn key_row_shape_of_the_domain() {
    let k = key();
    assert!(refused(&set(k.clone(), NB_PUBLIC, &[0, 0, 0, 0, 0, 0, 0, 11])).starts_with("Shape: NbPublicVariables"));
    assert_eq!(refused(&set(k.clone(), SIZE, &[0, 0, 0, 0, 0, 1, 0, 1])), "Shape: Size is not a power of two in range", "not a power of two");
    assert_eq!(refused(&set(k.clone(), SIZE, &[0, 0, 0, 0, 0, 0, 0, 1])), "Shape: Size is not a power of two in range", "too small");
    assert_eq!(refused(&set(k.clone(), SIZE, &[0, 0, 0, 0, 0, 0, 0, 16])), "Shape: Size is not a power of two in range", "16 < 2 * 12: a power of two, but smaller than the public inputs need");
    assert_eq!(refused(&set(k.clone(), SIZE, &[0, 0, 0, 0x10, 0, 0, 0, 0])), "Shape: Size is not a power of two in range", "2^32: above 2^28");
    assert_eq!(refused(&set(k.clone(), SIZE, &[0, 0, 0, 0, 0x20, 0, 0, 0])), "Shape: Size is not a power of two in range", "2^37");
    // 2^15: a power of two in range, but SizeInv and Generator belong to 2^16
    assert_eq!(refused(&set(k.clone(), SIZE, &[0, 0, 0, 0, 0, 0, 0x80, 0])), "Shape: SizeInv is not 1/Size");
    let mut one = [0u8; 32];
    one[31] = 1;
    assert!(refused(&set(k.clone(), SIZE_INV, &one)).starts_with("Shape: SizeInv"));
    assert!(refused(&set(k.clone(), GENERATOR, &one)).starts_with("Shape: Generator"), "1 has order 1");
    let mut two = [0u8; 32];
    two[31] = 2;
    assert!(refused(&set(k.clone(), GENERATOR, &two)).starts_with("Shape: Generator"));
    assert!(refused(&set(k.clone(), COSET, &one)).starts_with("Shape: CosetShift"), "the shift is inside the domain");
    // a field element >= r
    assert_eq!(refused(&set(k.clone(), SIZE_INV, &[0xff; 32])), "SizeInv");
    assert_eq!(refused(&set(k.clone(), GENERATOR, &[0xff; 32])), "Generator");
    assert_eq!(refused(&set(k.clone(), COSET, &[0xff; 32])), "CosetShift");
    // a shift u with u^n = -1 (a primitive 2n-th root of unity): u^2 lies in the domain
    use ark_ff::{BigInteger, FftField, PrimeField};
    let u = ark_bn254::Fr::get_root_of_unity(1 << 17).unwrap();
    let mut ub = [0u8; 32];
    ub.copy_from_slice(&u.into_bigint().to_bytes_be());
    assert!(refused(&set(k, COSET, &ub)).starts_with("Shape: CosetShift"));
}

#[test]
fn key_row_points() {
    let k = key();
    let x = off_curve_x();
    let mut off = x;
    off[0] |= 0x80;
    for (name, o) in [("S[0]", S0), ("S[1]", S0 + 32), ("S[2]", S0 + 64), ("Ql", QL), ("Qr", QL + 32), ("Qm", QL + 64), ("Qo", QL + 96), ("Qk", QK)] {
        assert_eq!(refused(&set(k.clone(), o, &off)), name, "off the curve");
        let mut ge_p = fq_modulus_be();
        ge_p[0] |= 0x80;
        assert_eq!(refused(&set(k.clone(), o, &ge_p)), name, "x >= p");
        let mut unc = k[o..o + 32].to_vec();
        unc[0] &= 0x3f;
        assert_eq!(refused(&set(k.clone(), o, &unc)), name, "flags 00");
    }
    // the identity IS legal in a key's commitment slot (a zero polynomial), in its one canonical form only
    let mut id = [0u8; 32];
    id[0] = 0x40;
    VerifyingKey::from_bytes(&set(k.clone(), QK, &id)).expect("identity Qk");
    id[31] = 1;
    assert_eq!(refused(&set(k.clone(), QK, &id)), "Qk");
}

#[test]
fn key_row_kzg_points() {
    let k = key();
    // G1 must be the generator: another valid point (Ql) in its place is refused by name
    let ql = k[QL..QL + 32].to_vec();
    assert_eq!(refused(&set(k.clone(), KZG_G1, &ql)), "Kzg: G1 is not the generator");
    let mut off = off_curve_x();
    off[0] |= 0x80;
    assert_eq!(refused(&set(k.clone(), KZG_G1, &off)), "Kzg.G1");
    // G2[0] must be the generator: replace by G2[1]
    let g21 = k[G2_1..G2_1 + 64].to_vec();
    assert_eq!(refused(&set(k.clone(), G2_0, &g21)), "Kzg: G2[0] is not the generator");
    // G2[1] off the curve / non-canonical / bad flags
    let mut bad = k[G2_1..G2_1 + 64].to_vec();
    bad[63] ^= 1;
    assert_eq!(refused(&set(k.clone(), G2_1, &bad)), "Kzg.G2[1]");
    let mut unc = k[G2_1..G2_1 + 64].to_vec();
    unc[0] &= 0x3f;
    assert_eq!(refused(&set(k.clone(), G2_1, &unc)), "Kzg.G2[1]");
    let mut inf = vec![0u8; 64];
    inf[0] = 0x40;
    assert_eq!(refused(&set(k.clone(), G2_1, &inf)), "Kzg.G2[1]");
    let mut ge_p = k[G2_1..G2_1 + 64].to_vec();
    ge_p[..32].copy_from_slice(&fq_modulus_be());
    ge_p[0] |= 0x80;
    assert_eq!(refused(&set(k.clone(), G2_1, &ge_p)), "Kzg.G2[1]");
    // an alias of a VALID point: a coordinate written as c + p, when that still fits under the two flag bits
    let flags = k[G2_1] & 0xc0;
    let mut tried = 0;
    for half in [0usize, 32] {
        let mut c = k[G2_1 + half..G2_1 + half + 32].to_vec();
        if half == 0 {
            c[0] &= 0x3f;
        }
        let mut carry = 0u16;
        let p = fq_modulus_be();
        let mut sum = [0u8; 32];
        for i in (0..32).rev() {
            let t = c[i] as u16 + p[i] as u16 + carry;
            sum[i] = t as u8;
            carry = t >> 8;
        }
        if carry == 0 && sum[0] & 0xc0 == 0 {
            let mut alias = k[G2_1..G2_1 + 64].to_vec();
            alias[half..half + 32].copy_from_slice(&sum);
            alias[0] |= flags;
            assert_eq!(refused(&set(k.clone(), G2_1, &alias)), "Kzg.G2[1]", "half {half}: c + p is not canonical");
            tried += 1;
        }
    }
    println!("G2 non-canonical aliases tried: {tried}");
}

#[test]
fn key_row_g2_point_off_the_prime_order_subgroup() {
    // Find an x in Fq2 on the twist curve but outside the r-torsion subgroup: the twist has a large cofactor, so nearly every point is.
    use ark_bn254::{Fq, Fq2, G2Affine};
    use ark_ec::short_weierstrass::SWCurveConfig;
    use ark_ff::{BigInteger, Field, PrimeField, Zero};
    let k = key();
    let mut t = 1u64;
    loop {
        let x = Fq2::new(Fq::from(t), Fq::from(1u64));
        let rhs = x.square() * x + <ark_bn254::g2::Config as SWCurveConfig>::COEFF_B;
        if let Some(y) = rhs.sqrt() {
            let p = G2Affine::new_unchecked(x, y);
            assert!(p.is_on_curve());
            if !p.is_in_correct_subgroup_assuming_on_curve() {
                let mut hi = x.c1.into_bigint().to_bytes_be();
                let lo = x.c0.into_bigint().to_bytes_be();
                // gnark writes A1 then A0; choose the sign flag the way the parser expects
                let largest = if y.c1.is_zero() { y.c0.into_bigint() > Fq::MODULUS_MINUS_ONE_DIV_TWO } else { y.c1.into_bigint() > Fq::MODULUS_MINUS_ONE_DIV_TWO };
                hi[0] |= if largest { 0xc0 } else { 0x80 };
                let mut enc = hi;
                enc.extend_from_slice(&lo);
                assert_eq!(refused(&set(k, G2_1, &enc)), "Kzg.G2[1]", "a twist point outside the subgroup");
                return;
            }
        }
        t += 1;
    }
}

#[test]
fn key_row_commitments_are_refused() {
    let k = key();
    assert!(refused(&set(k.clone(), QCP_COUNT, &[0, 0, 0, 1])).starts_with("Commitments"));
    assert!(refused(&set(k.clone(), CCI_COUNT, &[0, 0, 0, 1])).starts_with("Commitments"));
}

#[test]
fn key_row_the_pairing_line_cache_is_ignored_by_the_verifier_but_not_by_the_fingerprint() {
    let c = load_corpus();
    let h = &c.honest[0];
    let mut k = c.vk_main.clone();
    k[LINES + 1000] ^= 1;
    let a = VerifyingKey::from_bytes(&c.vk_main).unwrap();
    let b = VerifyingKey::from_bytes(&k).unwrap();
    assert_ne!(a.fingerprint(), b.fingerprint());
    agc_plonk_verifier::verify(&b, &h.proof, &h.inputs).unwrap();
}
