//! The verifying key: gnark v0.16.4's `VerifyingKey.WriteTo` (key version 1), read from bytes the caller supplies. **No key is committed to
//! this repository**; the cutover story decides how a node embeds one, and a caller pins the key by its sha256 (`VerifyingKey::fingerprint`).
//!
//! Layout, big-endian, in order: `0u64` marker, `1u64` version, `Size u64`, `SizeInv` (32), `Generator` (32), `NbPublicVariables u64`,
//! `CosetShift` (32), `S[0..3]` (3 x 32, compressed G1), `Ql Qr Qm Qo Qk` (5 x 32), the `Qcp` count `u32` (must be 0), `Kzg.G1` (32),
//! `Kzg.G2[0..2]` (2 x 64, compressed G2), the precomputed pairing lines (`2 x 2 x 66 x 128` = 33,792 B), the
//! `CommitmentConstraintIndexes` count `u32` (must be 0).
//!
//! The pairing lines are gnark's cache and are NOT used (arkworks derives its own from `G2`): they are skipped by length, so two keys that
//! differ only there give the same verdicts. The key's identity is the sha256 of ALL its bytes, which a caller pins.

use ark_bn254::{Bn254, Fq2, Fr, G1Affine, G2Affine};
use ark_ec::pairing::Pairing;
use ark_ec::short_weierstrass::SWCurveConfig;
use ark_ec::AffineRepr;
use ark_ff::{Field, One, Zero};
use sha2::{Digest, Sha256};

use crate::bytes::{fq_from_be, fq_is_largest, fr_from_be, take};
use crate::codec::{decode_g1, FLAG_LARGEST, FLAG_MASK, FLAG_SMALLEST, PUBLIC_INPUTS, PUBLIC_INPUTS_TWO};
use crate::error::Error;

/// gnark's key serialisation version this crate reads.
const KEY_VERSION: u64 = 1;
/// Bytes of the `Lines` cache: `2 * 2 * len(bn254.LoopCounter) * sizeof(LineEvaluationAff)` = 2 * 2 * 66 * 128.
const LINES_LEN: usize = 2 * 2 * 66 * 128;
/// The domain is at most 2^28 (the exponent ζ^(n+2) stays far from any overflow).
const MAX_LOG_SIZE: u32 = 28;

/// The statement shapes this verifier knows: a CLOSED set. A key is read for ONE shape, chosen by the caller (never inferred from the key's own count), and a
/// verification under it takes exactly that shape's number of public inputs. There is no "any count".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// One spent note: 10 public inputs (Story 14.4; the pair-key circuit since Story 24.7a, which replaced the old twelve).
    OneInput,
    /// Two spent notes: 13 public inputs (Story 14.7; likewise, the old seventeen are gone).
    TwoInput,
}

impl Shape {
    /// The number of public inputs of this shape.
    pub fn public_inputs(self) -> usize {
        match self {
            Shape::OneInput => PUBLIC_INPUTS,
            Shape::TwoInput => PUBLIC_INPUTS_TWO,
        }
    }
}

pub struct VerifyingKey {
    pub(crate) shape: Shape,
    pub(crate) size: u64,
    pub(crate) size_inv: Fr,
    pub(crate) generator: Fr,
    pub(crate) coset_shift: Fr,
    pub(crate) s: [G1Affine; 3],
    pub(crate) ql: G1Affine,
    pub(crate) qr: G1Affine,
    pub(crate) qm: G1Affine,
    pub(crate) qo: G1Affine,
    pub(crate) qk: G1Affine,
    pub(crate) g1: G1Affine,
    pub(crate) g2_prepared: [<Bn254 as Pairing>::G2Prepared; 2],
    fingerprint: [u8; 32],
}

fn decode_g2(b: &[u8; 64], slot: &'static str) -> Result<G2Affine, Error> {
    let flags = b.first().copied().unwrap_or(0) & FLAG_MASK;
    if flags != FLAG_SMALLEST && flags != FLAG_LARGEST {
        return Err(Error::Key(slot));
    }
    let mut hi = [0u8; 32];
    let mut lo = [0u8; 32];
    let (h, l) = b.split_at(32);
    hi.copy_from_slice(h);
    lo.copy_from_slice(l);
    if let Some(first) = hi.first_mut() {
        *first &= !FLAG_MASK;
    }
    // gnark writes `X.A1 || X.A0`, the flags in the top of A1.
    let a1 = fq_from_be(&hi).ok_or(Error::Key(slot))?;
    let a0 = fq_from_be(&lo).ok_or(Error::Key(slot))?;
    let x = Fq2::new(a0, a1);
    let rhs = x.square() * x + <ark_bn254::g2::Config as SWCurveConfig>::COEFF_B;
    let y = rhs.sqrt().ok_or(Error::Key(slot))?;
    let largest = |y: &Fq2| if y.c1.is_zero() { fq_is_largest(&y.c0) } else { fq_is_largest(&y.c1) };
    let want_largest = flags == FLAG_LARGEST;
    let y = if largest(&y) == want_largest { y } else { -y };
    if largest(&y) != want_largest {
        return Err(Error::Key(slot));
    }
    let p = G2Affine::new_unchecked(x, y);
    if !p.is_on_curve() || !p.is_in_correct_subgroup_assuming_on_curve() {
        return Err(Error::Key(slot));
    }
    Ok(p)
}

struct Cursor<'a> {
    b: &'a [u8],
    off: usize,
}

impl<'a> Cursor<'a> {
    fn u64(&mut self) -> Result<u64, Error> {
        let v = take::<8>(self.b, self.off).ok_or(Error::Key("KeyLength: truncated"))?;
        self.off += 8;
        Ok(u64::from_be_bytes(*v))
    }
    fn u32(&mut self) -> Result<u32, Error> {
        let v = take::<4>(self.b, self.off).ok_or(Error::Key("KeyLength: truncated"))?;
        self.off += 4;
        Ok(u32::from_be_bytes(*v))
    }
    fn fr(&mut self, what: &'static str) -> Result<Fr, Error> {
        let v = take::<32>(self.b, self.off).ok_or(Error::Key("KeyLength: truncated"))?;
        self.off += 32;
        fr_from_be(v).ok_or(Error::Key(what))
    }
    fn g1(&mut self, what: &'static str) -> Result<G1Affine, Error> {
        let v = take::<32>(self.b, self.off).ok_or(Error::Key("KeyLength: truncated"))?;
        self.off += 32;
        decode_g1(v, what, true).map_err(|_| Error::Key(what))
    }
    fn g2(&mut self, what: &'static str) -> Result<G2Affine, Error> {
        let v = take::<64>(self.b, self.off).ok_or(Error::Key("KeyLength: truncated"))?;
        self.off += 64;
        decode_g2(v, what)
    }
    fn skip(&mut self, n: usize) -> Result<(), Error> {
        if self.b.len().saturating_sub(self.off) < n {
            return Err(Error::Key("KeyLength: truncated"));
        }
        self.off += n;
        Ok(())
    }
}

impl VerifyingKey {
    /// Parse a gnark v0.16.4 PLONK verifying key for a circuit with 10 public inputs (`from_bytes_for` for another shape) and no commitments. Refuses, by name: a wrong
    /// version, a wrong or truncated or extended length, a non-canonical field element or point, an off-curve or wrong-subgroup point, a
    /// domain that is not a power of two with a primitive root, a coset shift inside the domain, commitments (Bsb22), and a KZG key whose
    /// `G1`/`G2[0]` are not the generators.
    pub fn from_bytes(bytes: &[u8]) -> Result<VerifyingKey, Error> {
        Self::from_bytes_for(Shape::OneInput, bytes)
    }

    /// As `from_bytes`, for the named shape: the key must have exactly that shape's number of public inputs (`Shape: NbPublicVariables is not 10` or `... 13`).
    /// A caller pins the key's `fingerprint()` as well (Heiko, DW-813): the shape check alone does not say WHICH circuit of that shape.
    pub fn from_bytes_for(shape: Shape, bytes: &[u8]) -> Result<VerifyingKey, Error> {
        let mut c = Cursor { b: bytes, off: 0 };
        if c.u64()? != 0 {
            return Err(Error::Key("KeyVersion: unversioned (legacy) key"));
        }
        if c.u64()? != KEY_VERSION {
            return Err(Error::Key("KeyVersion: not version 1"));
        }
        let size = c.u64()?;
        let size_inv = c.fr("SizeInv")?;
        let generator = c.fr("Generator")?;
        let nb_public = c.u64()?;
        let coset_shift = c.fr("CosetShift")?;
        let s = [c.g1("S[0]")?, c.g1("S[1]")?, c.g1("S[2]")?];
        let ql = c.g1("Ql")?;
        let qr = c.g1("Qr")?;
        let qm = c.g1("Qm")?;
        let qo = c.g1("Qo")?;
        let qk = c.g1("Qk")?;
        if c.u32()? != 0 {
            return Err(Error::Key("Commitments: Qcp is not empty"));
        }
        let g1 = c.g1("Kzg.G1")?;
        let g2_0 = c.g2("Kzg.G2[0]")?;
        let g2_1 = c.g2("Kzg.G2[1]")?;
        c.skip(LINES_LEN)?;
        if c.u32()? != 0 {
            return Err(Error::Key("Commitments: CommitmentConstraintIndexes is not empty"));
        }
        if c.off != bytes.len() {
            return Err(Error::Key("KeyLength: trailing bytes"));
        }

        if nb_public != shape.public_inputs() as u64 {
            return Err(Error::Key(match shape {
                Shape::OneInput => "Shape: NbPublicVariables is not 10",
                Shape::TwoInput => "Shape: NbPublicVariables is not 13",
            }));
        }
        if size < 2 * nb_public || !size.is_power_of_two() || size.trailing_zeros() > MAX_LOG_SIZE {
            return Err(Error::Key("Shape: Size is not a power of two in range"));
        }
        if size_inv * Fr::from(size) != Fr::one() {
            return Err(Error::Key("Shape: SizeInv is not 1/Size"));
        }
        // generator has order exactly `size` iff it is a size-th root of unity and generator^(size/2) = -1.
        if generator.pow([size]) != Fr::one() || generator.pow([size / 2]) != -Fr::one() {
            return Err(Error::Key("Shape: Generator is not a primitive root of the domain"));
        }
        // the cosets H, uH, u^2 H are distinct iff u^n is neither 1 nor -1.
        let un = coset_shift.pow([size]);
        if un == Fr::one() || un == -Fr::one() {
            return Err(Error::Key("Shape: CosetShift lies in the domain"));
        }
        if g1 != G1Affine::generator() {
            return Err(Error::Key("Kzg: G1 is not the generator"));
        }
        if g2_0 != G2Affine::generator() {
            return Err(Error::Key("Kzg: G2[0] is not the generator"));
        }
        if g2_1.is_zero() {
            return Err(Error::Key("Kzg: G2[1] is the identity"));
        }
        let mut fingerprint = [0u8; 32];
        fingerprint.copy_from_slice(&Sha256::digest(bytes));
        Ok(VerifyingKey {
            shape,
            size,
            size_inv,
            generator,
            coset_shift,
            s,
            ql,
            qr,
            qm,
            qo,
            qk,
            g1,
            g2_prepared: [g2_0.into(), g2_1.into()],
            fingerprint,
        })
    }

    /// The sha256 of every byte of the key as it was read: what a caller pins.
    pub fn fingerprint(&self) -> [u8; 32] {
        self.fingerprint
    }

    /// The number of public inputs of this key's shape (10 or 13).
    pub fn public_inputs(&self) -> usize {
        self.shape.public_inputs()
    }

    /// The shape the key was read for.
    pub fn shape(&self) -> Shape {
        self.shape
    }

    /// The domain size.
    pub fn size(&self) -> u64 {
        self.size
    }
}
