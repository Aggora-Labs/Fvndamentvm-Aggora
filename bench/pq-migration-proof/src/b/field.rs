//! [RESEARCH-GRADE] Story 24.2. The BN254 scalar field as a Winterfell `StarkField`.
//!
//! A WRAPPER ONLY: every field operation, the generator and the 2-adic root are `ark-bn254`'s. Nothing here is hand-written
//! field arithmetic. The only integer type written here (`U256`) is what Winterfell uses for exponents and the modulus.

use core::fmt;
use core::ops::{Add, AddAssign, BitAnd, Div, DivAssign, Mul, MulAssign, Neg, Shl, Shr, ShrAssign, Sub, SubAssign};

use ark_ff::{AdditiveGroup, BigInteger, FftField, Field as ArkField, PrimeField};
use winter_math::{ExtensibleField, FieldElement, StarkField};
use winter_utils::{AsBytes, ByteReader, ByteWriter, Deserializable, DeserializationError, Randomizable, Serializable};

use ark_bn254::Fr;

/// A 256-bit unsigned integer, little-endian limbs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct U256(pub [u64; 4]);

impl PartialOrd for U256 {
    fn partial_cmp(&self, o: &Self) -> Option<core::cmp::Ordering> {
        Some(self.0.iter().rev().cmp(o.0.iter().rev()))
    }
}
impl From<u32> for U256 {
    fn from(x: u32) -> Self {
        U256([u64::from(x), 0, 0, 0])
    }
}
impl From<u64> for U256 {
    fn from(x: u64) -> Self {
        U256([x, 0, 0, 0])
    }
}
impl Shr<u32> for U256 {
    type Output = U256;
    fn shr(self, n: u32) -> U256 {
        let (words, bits) = ((n / 64) as usize, n % 64);
        let mut out = [0u64; 4];
        for i in 0..4usize.saturating_sub(words) {
            out[i] = self.0[i + words] >> bits;
            if bits > 0 && i + words + 1 < 4 {
                out[i] |= self.0[i + words + 1] << (64 - bits);
            }
        }
        U256(out)
    }
}
impl Shl<u32> for U256 {
    type Output = U256;
    fn shl(self, n: u32) -> U256 {
        let (words, bits) = ((n / 64) as usize, n % 64);
        let mut out = [0u64; 4];
        for i in words..4 {
            out[i] = self.0[i - words] << bits;
            if bits > 0 && i > words {
                out[i] |= self.0[i - words - 1] >> (64 - bits);
            }
        }
        U256(out)
    }
}
impl ShrAssign for U256 {
    fn shr_assign(&mut self, n: U256) {
        *self = if n.0[1..] == [0, 0, 0] && n.0[0] < 256 { *self >> n.0[0] as u32 } else { U256([0; 4]) };
    }
}
impl BitAnd for U256 {
    type Output = U256;
    fn bitand(self, o: U256) -> U256 {
        U256(core::array::from_fn(|i| self.0[i] & o.0[i]))
    }
}

/// An element of the BN254 scalar field.
#[derive(Clone, Copy, PartialEq, Eq, Default)]
#[repr(transparent)]
pub struct F254(pub Fr);

impl F254 {
    pub fn from_be32(f: &[u8; 32]) -> F254 {
        // Reduces mod p. A caller that takes bytes from outside checks they are canonical first (`Public::is_canonical`).
        F254(Fr::from_be_bytes_mod_order(f))
    }
    pub fn to_be32(self) -> [u8; 32] {
        let mut out = [0u8; 32];
        out.copy_from_slice(&self.0.into_bigint().to_bytes_be());
        out
    }
    fn from_canonical_le(bytes: &[u8]) -> Option<F254> {
        if bytes.len() != 32 {
            return None;
        }
        let x = F254(Fr::from_le_bytes_mod_order(bytes));
        (x.0.into_bigint().to_bytes_le() == bytes).then_some(x)
    }
}

impl fmt::Debug for F254 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}
impl fmt::Display for F254 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

macro_rules! binop {
    ($tr:ident, $f:ident, $atr:ident, $af:ident, $op:tt) => {
        impl $tr for F254 {
            type Output = F254;
            #[inline]
            fn $f(self, o: F254) -> F254 {
                F254(self.0 $op o.0)
            }
        }
        impl $atr for F254 {
            #[inline]
            fn $af(&mut self, o: F254) {
                *self = *self $op o;
            }
        }
    };
}
binop!(Add, add, AddAssign, add_assign, +);
binop!(Sub, sub, SubAssign, sub_assign, -);
binop!(Mul, mul, MulAssign, mul_assign, *);

impl Div for F254 {
    type Output = F254;
    fn div(self, o: F254) -> F254 {
        self * o.inv()
    }
}
impl DivAssign for F254 {
    fn div_assign(&mut self, o: F254) {
        *self = *self / o;
    }
}
impl Neg for F254 {
    type Output = F254;
    fn neg(self) -> F254 {
        F254(-self.0)
    }
}

impl From<u8> for F254 {
    fn from(x: u8) -> F254 {
        F254(Fr::from(x))
    }
}
impl From<u16> for F254 {
    fn from(x: u16) -> F254 {
        F254(Fr::from(x))
    }
}
impl From<u32> for F254 {
    fn from(x: u32) -> F254 {
        F254(Fr::from(x))
    }
}
impl TryFrom<u64> for F254 {
    type Error = String;
    fn try_from(x: u64) -> Result<F254, String> {
        Ok(F254(Fr::from(x)))
    }
}
impl TryFrom<u128> for F254 {
    type Error = String;
    fn try_from(x: u128) -> Result<F254, String> {
        Ok(F254(Fr::from(x)))
    }
}
impl<'a> TryFrom<&'a [u8]> for F254 {
    type Error = DeserializationError;
    fn try_from(bytes: &'a [u8]) -> Result<F254, DeserializationError> {
        F254::from_canonical_le(bytes).ok_or_else(|| DeserializationError::InvalidValue("not a canonical BN254 scalar".into()))
    }
}

impl AsBytes for F254 {
    fn as_bytes(&self) -> &[u8] {
        // SAFETY: a plain-old-data view of the 32 bytes of `self` (internal form; never used as a canonical encoding because
        // `IS_CANONICAL` is false, so hashing serializes elements instead).
        unsafe { core::slice::from_raw_parts((self as *const F254).cast::<u8>(), core::mem::size_of::<F254>()) }
    }
}

const _: () = assert!(core::mem::size_of::<F254>() == 32);

impl Serializable for F254 {
    fn write_into<W: ByteWriter>(&self, target: &mut W) {
        target.write_bytes(&self.0.into_bigint().to_bytes_le());
    }
    fn get_size_hint(&self) -> usize {
        32
    }
}
impl Deserializable for F254 {
    fn read_from<R: ByteReader>(source: &mut R) -> Result<Self, DeserializationError> {
        let bytes: [u8; 32] = source.read_array()?;
        F254::try_from(&bytes[..])
    }
}

impl Randomizable for F254 {
    const VALUE_SIZE: usize = 32;
    fn from_random_bytes(source: &[u8]) -> Option<F254> {
        // Rejection sampling below the modulus, after clearing the two bits a 254-bit value cannot use.
        let mut b: [u8; 32] = source.get(..32)?.try_into().ok()?;
        b[31] &= 0x3f;
        F254::from_canonical_le(&b)
    }
}

impl FieldElement for F254 {
    type PositiveInteger = U256;
    type BaseField = F254;
    const EXTENSION_DEGREE: usize = 1;
    const ELEMENT_BYTES: usize = 32;
    const IS_CANONICAL: bool = false;
    const ZERO: F254 = F254(<Fr as AdditiveGroup>::ZERO);
    const ONE: F254 = F254(<Fr as ArkField>::ONE);

    fn double(self) -> F254 {
        F254(AdditiveGroup::double(&self.0))
    }
    fn square(self) -> F254 {
        F254(ArkField::square(&self.0))
    }
    fn inv(self) -> F254 {
        F254(ArkField::inverse(&self.0).unwrap_or(<Fr as AdditiveGroup>::ZERO))
    }
    fn conjugate(&self) -> F254 {
        *self
    }
    fn base_element(&self, i: usize) -> F254 {
        assert_eq!(i, 0);
        *self
    }
    fn slice_as_base_elements(elements: &[F254]) -> &[F254] {
        elements
    }
    fn slice_from_base_elements(elements: &[F254]) -> &[F254] {
        elements
    }
    fn elements_as_bytes(elements: &[F254]) -> &[u8] {
        // SAFETY: as `as_bytes`; `F254` is 32 bytes (asserted above) with no padding.
        unsafe { core::slice::from_raw_parts(elements.as_ptr().cast::<u8>(), core::mem::size_of_val(elements)) }
    }
    unsafe fn bytes_as_elements(_bytes: &[u8]) -> Result<&[F254], DeserializationError> {
        Err(DeserializationError::InvalidValue("F254 is not read from raw memory".into()))
    }
}

impl StarkField for F254 {
    const MODULUS: U256 = U256(Fr::MODULUS.0);
    const MODULUS_BITS: u32 = Fr::MODULUS_BIT_SIZE;
    const GENERATOR: F254 = F254(<Fr as FftField>::GENERATOR);
    const TWO_ADICITY: u32 = <Fr as FftField>::TWO_ADICITY;
    const TWO_ADIC_ROOT_OF_UNITY: F254 = F254(<Fr as FftField>::TWO_ADIC_ROOT_OF_UNITY);

    fn get_modulus_le_bytes() -> Vec<u8> {
        Fr::MODULUS.to_bytes_le()
    }
    fn as_int(&self) -> U256 {
        U256(self.0.into_bigint().0)
    }
}

/// No extension is used over a 254-bit field; Winterfell asks for the impls and checks `is_supported`.
macro_rules! no_extension {
    ($n:literal) => {
        impl ExtensibleField<$n> for F254 {
            fn mul(_: [F254; $n], _: [F254; $n]) -> [F254; $n] {
                unimplemented!("F254 has no extension here")
            }
            fn mul_base(_: [F254; $n], _: F254) -> [F254; $n] {
                unimplemented!("F254 has no extension here")
            }
            fn frobenius(_: [F254; $n]) -> [F254; $n] {
                unimplemented!("F254 has no extension here")
            }
            fn is_supported() -> bool {
                false
            }
        }
    };
}
no_extension!(2);
no_extension!(3);

#[cfg(test)]
mod tests {
    // [RESEARCH-GRADE]
    use super::*;

    #[test]
    fn story_24_2_the_wrapped_field_is_bn254_scalar_with_its_two_adic_root() {
        let r = F254::TWO_ADIC_ROOT_OF_UNITY;
        assert_eq!(F254::TWO_ADICITY, 28);
        assert_eq!(r.exp(U256::from(1u32) << 28), F254::ONE);
        assert_ne!(r.exp(U256::from(1u32) << 27), F254::ONE);
        let mut modulus = F254::get_modulus_le_bytes();
        modulus.reverse();
        assert_eq!(modulus, agc_poseidon2::BN254_FR_MODULUS_BE.to_vec());
        assert!(F254::try_from(&F254::get_modulus_le_bytes()[..]).is_err(), "the modulus is not an element");
    }

    #[test]
    fn story_24_2_the_exponent_type_and_the_challenge_sampling() {
        // Shifts and masks that cross the 64-bit words.
        let x = U256([0x8000_0000_0000_0001, 0x1234, 0, 0x8000_0000_0000_0000]);
        assert_eq!(x >> 63, U256([0x2469, 0, 0, 1]));
        assert_eq!(x << 1, U256([2, 0x2469, 0, 0]));
        assert_eq!(x >> 64, U256([0x1234, 0, 0x8000_0000_0000_0000, 0]));
        assert_eq!(x << 64, U256([0, 0x8000_0000_0000_0001, 0x1234, 0]));
        assert_eq!(x & U256::from(1u32), U256::from(1u32));
        assert!(U256([0, 1, 0, 0]) > U256([u64::MAX, 0, 0, 0]));
        // Rejection sampling: short input and a value of p or more are refused, the two top bits are cleared.
        assert!(F254::from_random_bytes(&[0u8; 31]).is_none());
        let mut p = F254::get_modulus_le_bytes();
        assert!(F254::from_random_bytes(&p).is_none(), "p");
        p[0] -= 1;
        assert_eq!(F254::from_random_bytes(&p), Some(-F254::ONE), "p - 1");
        let mut one = [0u8; 32];
        (one[0], one[31]) = (1, 0xc0);
        assert_eq!(F254::from_random_bytes(&one), Some(F254::ONE));
    }
}
