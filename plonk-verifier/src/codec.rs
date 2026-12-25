//! The strict proof codec (Story 14.5). **One legal encoding per proof**: every other byte string is refused, by name.
//!
//! The 512-byte proof is gnark v0.16.4's `Proof` serialisation without its two 4-byte slice counts (a `6` after the batched opening's
//! point and a `0` at the end, both implied by a key with no commitments): nine compressed G1 points and seven scalars, in this order.
//!
//! | offset | len | slot |
//! |---|---|---|
//! | 0, 32, 64 | 32 | `LRO[0..3]` (commitments to the wire polynomials l, r, o) |
//! | 96 | 32 | `Z` (the permutation polynomial) |
//! | 128, 160, 192 | 32 | `H[0..3]` (the three parts of the quotient) |
//! | 224 | 32 | `BatchedOpening.H` (the KZG quotient of the batched opening at ζ) |
//! | 256 .. 448 | 6 x 32 | `claimed[0..6]`: the linearised polynomial, l, r, o, s1, s2, each at ζ |
//! | 448 | 32 | `ShiftedOpening.H` (the KZG quotient of the opening of Z at ωζ) |
//! | 480 | 32 | `ShiftedOpening.claimed` (Z(ωζ)) |
//!
//! A point is gnark-crypto's compressed G1: 32 bytes, the big-endian `x` with two flag bits in the top of byte 0. Only `10` (the smaller
//! square root of `x^3 + 3` for `y`) and `11` (the larger) are legal; `00` (uncompressed, which would also change the length) and `01` (the
//! identity) are refused. `x` must be `< p`. A scalar is 32 big-endian bytes and must be `< r`.

use ark_bn254::{Fq, Fr, G1Affine};
use ark_ec::AffineRepr;
use ark_ff::Field;

use crate::bytes::{fq_from_be, fq_is_largest, fq_to_be, fr_from_be, fr_to_be, take};
use crate::error::Error;

/// A proof is exactly this long.
pub const PROOF_LEN: usize = 512;
pub const POINT_LEN: usize = 32;
pub const SCALAR_LEN: usize = 32;
/// The number of public inputs of the ONE-input payment statement, in `circuits/plonk/README.md` order (Story 24.7a, the cutover: the pair-key
/// circuit's ten; the old statement's twelve, with the public age and `k`, are gone).
pub const PUBLIC_INPUTS: usize = 10;
/// The number of public inputs of the TWO-input payment statement, in `circuits/plonk/README.md` order (the cutover's thirteen; the old seventeen are gone).
pub const PUBLIC_INPUTS_TWO: usize = 13;

pub(crate) const FLAG_MASK: u8 = 0b1100_0000;
pub(crate) const FLAG_UNCOMPRESSED: u8 = 0b0000_0000;
pub(crate) const FLAG_SMALLEST: u8 = 0b1000_0000;
pub(crate) const FLAG_LARGEST: u8 = 0b1100_0000;
pub(crate) const FLAG_INFINITY: u8 = 0b0100_0000;

/// The names of the nine point slots, in wire order of the proof (the batched opening's point sits before the scalars, the shifted one after).
pub const POINT_SLOTS: [&str; 9] = ["LRO[0]", "LRO[1]", "LRO[2]", "Z", "H[0]", "H[1]", "H[2]", "BatchedOpening.H", "ShiftedOpening.H"];
/// The names of the seven scalar slots.
pub const SCALAR_SLOTS: [&str; 7] = [
    "claimed[0] (linearised polynomial)",
    "claimed[1] (l)",
    "claimed[2] (r)",
    "claimed[3] (o)",
    "claimed[4] (s1)",
    "claimed[5] (s2)",
    "ShiftedOpening.claimed (Z(w*zeta))",
];
/// Byte offset of each point slot in the 512 bytes.
pub const POINT_OFFSETS: [usize; 9] = [0, 32, 64, 96, 128, 160, 192, 224, 448];
/// Byte offset of each scalar slot in the 512 bytes.
pub const SCALAR_OFFSETS: [usize; 7] = [256, 288, 320, 352, 384, 416, 480];

/// A parsed proof. Every field is canonical, on the curve, and (for points) not the identity.
///
/// DW-1020: the fields are crate-private. A caller outside the crate gets a `Proof` only from `Proof::from_bytes` (every field then canonical and checked) and
/// serialises it with `to_bytes`; it cannot build one by hand. The feature `internals` (off by default; the crate's own tests enable it through a
/// dev-dependency on itself) makes them `pub` for the forgery and hostile tests.
macro_rules! proof_struct {
    ($vis:vis) => {
        #[derive(Clone, Debug, PartialEq, Eq)]
        pub struct Proof {
            $vis lro: [G1Affine; 3],
            $vis z: G1Affine,
            $vis h: [G1Affine; 3],
            $vis batched_h: G1Affine,
            $vis claimed: [Fr; 6],
            $vis shifted_h: G1Affine,
            $vis shifted_claimed: Fr,
        }
    };
}
#[cfg(feature = "internals")]
proof_struct!(pub);
#[cfg(not(feature = "internals"))]
proof_struct!(pub(crate));

/// Decode a compressed G1 point. `allow_identity` is true only for a verifying key's commitments (a zero polynomial commits to the identity);
/// no slot of a proof allows it.
pub(crate) fn decode_g1(b: &[u8; POINT_LEN], slot: &'static str, allow_identity: bool) -> Result<G1Affine, Error> {
    let flags = b.first().copied().unwrap_or(0) & FLAG_MASK;
    if flags == FLAG_UNCOMPRESSED {
        return Err(Error::PointUncompressed { slot });
    }
    if flags == FLAG_INFINITY {
        // gnark also requires every other bit to be zero in this form, so the identity has exactly one encoding.
        let mut rest = *b;
        if let Some(first) = rest.first_mut() {
            *first &= !FLAG_MASK;
        }
        if !allow_identity {
            return Err(Error::PointIdentity { slot });
        }
        if rest.iter().any(|&v| v != 0) {
            return Err(Error::PointXNotCanonical { slot });
        }
        return Ok(G1Affine::zero());
    }
    let mut xb = *b;
    if let Some(first) = xb.first_mut() {
        *first &= !FLAG_MASK;
    }
    let x = fq_from_be(&xb).ok_or(Error::PointXNotCanonical { slot })?;
    // y^2 = x^3 + 3 on BN254's G1.
    let y2 = x.square() * x + Fq::from(3u64);
    let y = y2.sqrt().ok_or(Error::PointNotOnCurve { slot })?;
    let want_largest = flags == FLAG_LARGEST;
    let y = if fq_is_largest(&y) == want_largest { y } else { -y };
    // After the flip the root must really be the one the flag names (it cannot be for y = 0, which is no point of this group).
    if fq_is_largest(&y) != want_largest {
        return Err(Error::PointSignFlag { slot });
    }
    let p = G1Affine::new_unchecked(x, y);
    if !p.is_on_curve() {
        return Err(Error::PointNotOnCurve { slot });
    }
    if !p.is_in_correct_subgroup_assuming_on_curve() {
        return Err(Error::PointNotInSubgroup { slot });
    }
    Ok(p)
}

/// gnark-crypto's `G1Affine.Bytes()`.
pub(crate) fn encode_g1(p: &G1Affine) -> [u8; POINT_LEN] {
    let (x, y) = match p.xy() {
        Some(xy) => xy,
        None => {
            let mut out = [0u8; POINT_LEN];
            if let Some(first) = out.first_mut() {
                *first = FLAG_INFINITY;
            }
            return out;
        }
    };
    let mut out = fq_to_be(&x);
    if let Some(first) = out.first_mut() {
        *first |= if fq_is_largest(&y) { FLAG_LARGEST } else { FLAG_SMALLEST };
    }
    out
}

pub(crate) fn decode_fr(b: &[u8; SCALAR_LEN], slot: &'static str) -> Result<Fr, Error> {
    fr_from_be(b).ok_or(Error::ScalarNotCanonical { slot })
}

impl Proof {
    /// Parse exactly 512 bytes. Refusals name the slot and the rule; a successful parse re-encodes to the same 512 bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Proof, Error> {
        if bytes.len() != PROOF_LEN {
            return Err(Error::ProofLength { got: bytes.len() });
        }
        let pt = |i: usize| -> Result<G1Affine, Error> {
            let slot = POINT_SLOTS.get(i).copied().ok_or(Error::Internal)?;
            let off = POINT_OFFSETS.get(i).copied().ok_or(Error::Internal)?;
            let b = take::<POINT_LEN>(bytes, off).ok_or(Error::Internal)?;
            decode_g1(b, slot, false)
        };
        let sc = |i: usize| -> Result<Fr, Error> {
            let slot = SCALAR_SLOTS.get(i).copied().ok_or(Error::Internal)?;
            let off = SCALAR_OFFSETS.get(i).copied().ok_or(Error::Internal)?;
            let b = take::<SCALAR_LEN>(bytes, off).ok_or(Error::Internal)?;
            decode_fr(b, slot)
        };
        let proof = Proof {
            lro: [pt(0)?, pt(1)?, pt(2)?],
            z: pt(3)?,
            h: [pt(4)?, pt(5)?, pt(6)?],
            batched_h: pt(7)?,
            claimed: [sc(0)?, sc(1)?, sc(2)?, sc(3)?, sc(4)?, sc(5)?],
            shifted_h: pt(8)?,
            shifted_claimed: sc(6)?,
        };
        if proof.to_bytes().as_slice() != bytes {
            return Err(Error::NotTheOnlyEncoding);
        }
        Ok(proof)
    }

    /// The 512 bytes. The inverse of `from_bytes` on every proof `from_bytes` accepts.
    pub fn to_bytes(&self) -> [u8; PROOF_LEN] {
        let mut out = [0u8; PROOF_LEN];
        let pts = [
            &self.lro[0], &self.lro[1], &self.lro[2], &self.z, &self.h[0], &self.h[1], &self.h[2], &self.batched_h, &self.shifted_h,
        ];
        for (p, off) in pts.into_iter().zip(POINT_OFFSETS) {
            put(&mut out, off, &encode_g1(p));
        }
        let scs = [
            &self.claimed[0], &self.claimed[1], &self.claimed[2], &self.claimed[3], &self.claimed[4], &self.claimed[5], &self.shifted_claimed,
        ];
        for (s, off) in scs.into_iter().zip(SCALAR_OFFSETS) {
            put(&mut out, off, &fr_to_be(s));
        }
        out
    }
}

fn put(out: &mut [u8], off: usize, v: &[u8; 32]) {
    if let Some(dst) = out.get_mut(off..off.saturating_add(32)) {
        dst.copy_from_slice(v);
    }
}

/// Parse the public inputs: each exactly 32 big-endian bytes and `< r`.
pub fn parse_public_inputs(inputs: &[[u8; 32]]) -> Result<Vec<Fr>, Error> {
    let mut out = Vec::with_capacity(inputs.len());
    for (index, b) in inputs.iter().enumerate() {
        out.push(fr_from_be(b).ok_or(Error::PublicInputNotCanonical { index })?);
    }
    Ok(out)
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("POINT_LEN", POINT_LEN.to_string()),
        ("SCALAR_LEN", SCALAR_LEN.to_string()),
        ("FLAG_MASK", FLAG_MASK.to_string()),
        ("FLAG_UNCOMPRESSED", FLAG_UNCOMPRESSED.to_string()),
        ("FLAG_SMALLEST", FLAG_SMALLEST.to_string()),
        ("FLAG_LARGEST", FLAG_LARGEST.to_string()),
        ("FLAG_INFINITY", FLAG_INFINITY.to_string()),
        ("POINT_OFFSETS", POINT_OFFSETS.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")),
        ("SCALAR_OFFSETS", SCALAR_OFFSETS.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")),
    ]
}
