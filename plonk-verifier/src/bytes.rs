//! Field and point bytes. Every function is total: no indexing, no unwrap, no panic.

use ark_bn254::{Fq, Fr, G1Affine};
use ark_ec::AffineRepr;
use ark_ff::{BigInt, PrimeField};

/// 32 big-endian bytes to a 256-bit integer.
pub fn be_to_bigint(b: &[u8; 32]) -> BigInt<4> {
    let mut limbs = [0u64; 4];
    for (limb, chunk) in limbs.iter_mut().rev().zip(b.chunks_exact(8)) {
        *limb = u64::from_be_bytes(chunk.try_into().unwrap_or([0u8; 8]));
    }
    BigInt::new(limbs)
}

/// A 256-bit integer to 32 big-endian bytes.
pub fn bigint_to_be(v: &BigInt<4>) -> [u8; 32] {
    let mut out = [0u8; 32];
    for (chunk, limb) in out.chunks_exact_mut(8).zip(v.0.iter().rev()) {
        chunk.copy_from_slice(&limb.to_be_bytes());
    }
    out
}

/// `Some` only if the integer is `< p` (canonical).
pub fn fq_from_be(b: &[u8; 32]) -> Option<Fq> {
    Fq::from_bigint(be_to_bigint(b))
}

/// `Some` only if the integer is `< r` (canonical).
pub fn fr_from_be(b: &[u8; 32]) -> Option<Fr> {
    Fr::from_bigint(be_to_bigint(b))
}

/// A 32-byte hash reduced modulo `r` (gnark's `fr.Element.SetBytes`).
pub fn fr_reduce_be(b: &[u8; 32]) -> Fr {
    Fr::from_be_bytes_mod_order(b)
}

pub fn fr_to_be(x: &Fr) -> [u8; 32] {
    bigint_to_be(&x.into_bigint())
}

pub fn fq_to_be(x: &Fq) -> [u8; 32] {
    bigint_to_be(&x.into_bigint())
}

/// gnark's "lexicographically largest": the integer is greater than `(p-1)/2`.
pub fn fq_is_largest(y: &Fq) -> bool {
    y.into_bigint() > Fq::MODULUS_MINUS_ONE_DIV_TWO
}

/// gnark's `G1Affine.RawBytes()` (which `Marshal()` returns and the transcript binds): `x || y`, each 32 bytes big-endian and canonical,
/// with the flag bits `00`; the identity is 64 zero bytes.
pub fn g1_raw(p: &G1Affine) -> [u8; 64] {
    let mut out = [0u8; 64];
    if p.is_zero() {
        return out;
    }
    let (x, y) = match p.xy() {
        Some((x, y)) => (x, y),
        None => return out,
    };
    for (dst, src) in out.chunks_exact_mut(32).zip([fq_to_be(&x), fq_to_be(&y)]) {
        dst.copy_from_slice(&src);
    }
    out
}

/// Read `N` bytes at a constant offset.
pub fn take<const N: usize>(b: &[u8], off: usize) -> Option<&[u8; N]> {
    b.get(off..off.checked_add(N)?)?.try_into().ok()
}
