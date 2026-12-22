//! The primitives under the pair-key format (Story 24.7a): the commitment randomness `note_r`, the BLAKE2b helper, the Grumpkin point rules, the keystream and the scan key.
//! ⭐ The D-234 note format that lived here (one `epk` a transaction, a 1-byte view tag, `seal_tx`, `open_tx`, `Esk`) is GONE: the wallet's only note format is
//! `src/pair.rs`'s, `docs/note-encryption.md` section "The pair-key format (D-848)".
//!
//! `rseed` -> `r` (the commitment randomness) is `note_r`: BLAKE2b-256 "AGC_note_r", top 3 bits cleared, a big-endian BN254 element (unchanged since Story 3.2).
//! `[CANDIDATE]`; nothing clears I-9. ⚠️ `ark-ec`'s scalar multiplication is variable-time and `ivk` is secret (DW-814).
use crate::hash::{Field, Hasher};
use crate::keys::Keys;
use agc_constants::Network;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use zeroize::Zeroizing;
use crate::pair::PairKeys;
use ark_ec::AffineRepr;
use ark_ff::{BigInteger, Field as _, PrimeField};
use ark_grumpkin::{Affine, Fq};
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize, Compress, Validate};
use blake2b_simd::Params;

pub const VALUE_LEN: usize = 8;
pub const RSEED_LEN: usize = 32;
// ONE definition of the three sizes the digest binds, in the crate the node calls too (`agc-poseidon2`): `epk` 32, ciphertext 40 (`value` 8 + `rseed` 32, no AEAD
// tag: D-234 section 1), `epk || ciphertext || tag` 73. Re-exported, never restated.
pub use agc_poseidon2::{CT_LEN, EPK_LEN};
const _: () = assert!(VALUE_LEN + RSEED_LEN == CT_LEN);

/// The commitment randomness `r` from `rseed`, as the circuit's big-endian field element (below 2^253, so canonical).
pub fn note_r(rseed: &[u8; 32]) -> Field {
    let mut b: Field = blake2b(b"AGC_note_r", &[], &[rseed], 32).try_into().unwrap();
    b[0] &= 0x1f;
    b
}


fn blake2b(personal: &[u8], key: &[u8], parts: &[&[u8]], out_len: usize) -> Vec<u8> {
    let mut p = Params::new();
    p.hash_length(out_len).personal(personal);
    if !key.is_empty() {
        p.key(key);
    }
    let mut st = p.to_state();
    for part in parts {
        st.update(part);
    }
    st.finalize().as_bytes().to_vec()
}

/// The shared secret: the x-coordinate of the agreed point, little-endian. `None` for the identity.
pub fn shared_secret_x(p: &Affine) -> Option<[u8; 32]> {
    let x: Fq = p.x()?;
    Some(x.into_bigint().to_bytes_le().try_into().expect("32 bytes"))
}

/// A Grumpkin point that is on the curve and not the identity (cofactor 1: every such point has prime order).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point(Affine);

impl Point {
    pub fn new(p: Affine) -> Option<Self> {
        (!p.is_zero() && p.is_on_curve()).then_some(Point(p))
    }
    pub fn get(&self) -> &Affine {
        &self.0
    }
}

/// Story 22.12 (D-836): how many Foundation payee keys past the highest one handed out or found a scan looks for (the epic's "stored index plus a gap of 20").
pub const FOUNDATION_GAP: u32 = 20;

/// The highest Foundation payee index the wallet hands out or derives a window for: 100,000 keys is far beyond any payee, and it keeps a counter near `u32::MAX` (a damaged or hostile
/// file) from making a scan derive four billion keys.
pub const FOUNDATION_MAX_INDEX: u32 = 100_000;

/// The Foundation payee keys a scan looks for: `{ foundation_pk(i) : i < next + FOUNDATION_GAP }`, where `next` is the larger of the stored hand-out counter and one more
/// than the highest index found. The window moves on a find.
struct FoundationWindow {
    root: Zeroizing<[u8; 32]>,
    network: Network,
    /// The keys are derived for every index below this.
    derived_to: u32,
    /// `max(stored counter, 1 + highest index found)`.
    next: u32,
    index_of: HashMap<Field, u32>,
}

impl FoundationWindow {
    fn derive_to_window(&mut self, h: &mut Hasher) -> Result<(), crate::hash::HashError> {
        let want = self.next.min(FOUNDATION_MAX_INDEX).saturating_add(FOUNDATION_GAP);
        while self.derived_to < want {
            let i = self.derived_to;
            // A zero secret (2^-248) is skipped: it names no key.
            if let Ok(sk) = Keys::foundation_secret_of(&self.root, self.network, i) {
                self.index_of.insert(h.pk(&sk)?, i);
            }
            self.derived_to += 1;
        }
        Ok(())
    }
}

/// What the wallet scans with: its receiving keys (the pair keys, with the change secret and the ML-KEM key) and the commitment key the sender committed to.
pub struct ScanKey {
    pair: PairKeys,
    pub pk: Field,
    /// Story 9.13 (D-141 2.3): the award keys this wallet bound, so the public-note pass also keeps a release paid to one of them, and the change of a payment that
    /// spent a note under one is looked for under it (DW-2100). Empty for a wallet that bound none. ⭐ Story 22.12: a SET, so [`ScanKey::owns_pk`] is a lookup, not a scan.
    pub award_pks: HashSet<Field>,
    /// Story 22.12: the root of the one-time keys of the blocks this wallet mines, and the network: `pk_h` of a coinbase note is derived from the note's own `r`.
    coinbase: Option<(Zeroizing<[u8; 32]>, Network)>,
    /// Story 22.12: the Foundation payee window (behind a lock because a find moves it while the scan holds the key by reference).
    foundation: Option<Mutex<FoundationWindow>>,
}

impl Clone for ScanKey {
    fn clone(&self) -> Self {
        ScanKey {
            pair: self.pair.clone(),
            pk: self.pk,
            award_pks: self.award_pks.clone(),
            coinbase: self.coinbase.clone(),
            foundation: self.foundation.as_ref().map(|m| {
                let w = m.lock().unwrap_or_else(|e| e.into_inner());
                Mutex::new(FoundationWindow { root: w.root.clone(), network: w.network, derived_to: w.derived_to, next: w.next, index_of: w.index_of.clone() })
            }),
        }
    }
}

/// A field element as the height it names: `Some` only if it is below 2^64 (a coinbase note's `r` is its mined height).
pub fn height_of(r: &Field) -> Option<u64> {
    if r[..24].iter().any(|b| *b != 0) {
        return None;
    }
    Some(u64::from_be_bytes(r[24..].try_into().expect("8 bytes")))
}

impl ScanKey {
    pub fn from_keys(keys: &Keys) -> Option<Self> {
        let window = FoundationWindow { root: Zeroizing::new(*keys.foundation_root_key()), network: keys.network(), derived_to: 0, next: 0, index_of: HashMap::new() };
        Some(ScanKey {
            pair: keys.pair_keys().clone(),
            pk: keys.address().pk,
            award_pks: HashSet::new(),
            coinbase: Some((Zeroizing::new(*keys.coinbase_root_key()), keys.network())),
            foundation: Some(Mutex::new(window)),
        })
    }

    /// Adds the award keys the public-note pass also matches (Story 9.13).
    pub fn with_award_pks(mut self, pks: impl IntoIterator<Item = Field>) -> Self {
        self.award_pks = pks.into_iter().collect();
        self
    }

    /// Story 22.12: the Foundation hand-out counter the wallet file holds, which the payee window starts from.
    pub fn with_foundation_next(self, next: u32) -> Self {
        if let Some(m) = &self.foundation {
            let mut w = m.lock().unwrap_or_else(|e| e.into_inner());
            w.next = w.next.max(next);
        }
        self
    }

    /// Does a public note paid to `pk` belong to this wallet: the address key, a bound award key or a Foundation payee key in the window? Set lookups only.
    /// (A coinbase key is found by the note's `r`: [`ScanKey::owns_coinbase`].)
    pub fn owns_pk(&self, pk: &Field) -> bool {
        *pk == self.pk || self.award_pks.contains(pk) || self.foundation.as_ref().is_some_and(|m| m.lock().unwrap_or_else(|e| e.into_inner()).index_of.contains_key(pk))
    }

    /// Story 22.12: makes the Foundation window as wide as the counter says. A scan calls it before it looks at a block.
    pub fn prepare(&self, h: &mut Hasher) -> Result<(), crate::hash::HashError> {
        match &self.foundation {
            Some(m) => m.lock().unwrap_or_else(|e| e.into_inner()).derive_to_window(h),
            None => Ok(()),
        }
    }

    /// Story 22.12 (T2/T3): is this public note a coinbase of this wallet's? Its `r` is the height it was mined at (never above the height of the block that holds it);
    /// `pk_r` is derived from the root and compared with the note's key: one HMAC and one hash. No gap limit, no list.
    pub fn owns_coinbase(&self, pk: &Field, r: &Field, block_height: u64, h: &mut Hasher) -> Result<bool, crate::hash::HashError> {
        let Some((root, network)) = &self.coinbase else { return Ok(false) };
        let Some(mined) = height_of(r) else { return Ok(false) };
        if mined > block_height {
            return Ok(false);
        }
        // A zero secret (2^-248) names no key, so it owns nothing; any hash error is the caller's.
        match Keys::coinbase_secret_of(root, *network, mined) {
            Ok(sk) => Ok(h.pk(&sk)? == *pk),
            Err(_) => Ok(false),
        }
    }

    /// Story 22.12: a note was found under Foundation payee key `pk`: the window moves to one past its index (and is widened at the next [`ScanKey::prepare`]).
    pub fn foundation_found(&self, pk: &Field) -> bool {
        let Some(m) = &self.foundation else { return false };
        let mut w = m.lock().unwrap_or_else(|e| e.into_inner());
        match w.index_of.get(pk).copied() {
            Some(i) => {
                w.next = w.next.max(i + 1);
                true
            },
            None => false,
        }
    }

    /// Story 22.12: `max(stored counter, 1 + the highest index found)`, which the wallet file takes after a scan so a hand-out never reuses a key that was paid.
    pub fn foundation_next(&self) -> u32 {
        self.foundation.as_ref().map_or(0, |m| m.lock().unwrap_or_else(|e| e.into_inner()).next)
    }

    pub fn pair_keys(&self) -> &PairKeys {
        &self.pair
    }
}

fn point_to_bytes(p: &Affine) -> [u8; EPK_LEN] {
    let mut b = [0u8; EPK_LEN];
    p.serialize_compressed(&mut b[..]).expect("a compressed Grumpkin point is 32 bytes");
    b
}


/// Decode a compressed `epk`. With `served_y` (D-33 item 8: a node may serve `epk` uncompressed to save the square root),
/// the served `y` is CHECKED against the `x` the chain holds before it is used: `y² = x³ − 17` on Grumpkin, and the point
/// `(x, y)` must compress back to exactly the chain's 32 bytes, which fixes `x` and the sign flag (arkworks' flag, the
/// encoding D-17's `epk` uses; so `−y` re-compresses to the other flag and is refused). Without the check a node could serve a
/// point on another curve and learn bits of `ivk` from which ciphertexts the wallet then fetches (an invalid-curve oracle).
pub fn decode_epk(compressed: &[u8; 32], served_y: Option<&[u8; 32]>) -> Option<Point> {
    let p = match served_y {
        None => Affine::deserialize_with_mode(&compressed[..], Compress::Yes, Validate::No).ok()?,
        Some(y) => {
            // The flag bits live in the top two bits of the last byte; x is what remains.
            let mut xb = *compressed;
            xb[31] &= 0x3f;
            let x = Fq::deserialize_uncompressed(&xb[..]).ok()?;
            let y = Fq::deserialize_uncompressed(&y[..]).ok()?;
            if y.square() != x.square() * x - Fq::from(17u64) {
                return None;
            }
            Affine::new_unchecked(x, y)
        }
    };
    let p = Point::new(p)?;
    // Rejects a second encoding of the point, and (for a served y) a wrong sign.
    (point_to_bytes(p.get()) == *compressed).then_some(p)
}


/// The 40 B keystream of one output's key.
pub fn keystream(key: &[u8; 32]) -> [u8; CT_LEN] {
    blake2b(b"AGC_note_ks2", key, &[], 64)[..CT_LEN].try_into().expect("40 bytes")
}

/// Story 16.2 (room item 6, DW-837's condition): the cofactor of Grumpkin is 1, proved here and not cited from a registry. `decode_epk` reads with
/// `Validate::No` and `Point::new` checks only "on the curve and not the identity"; that is a sound check for the prime-order group only if every
/// on-curve point has order `r`. So: (1) `r * P` is the identity for decompressed non-identity points, hence `r` is a multiple of the order of each
/// (and, `r` being prime, the order is `r`); (2) `r` lies in the Hasse interval of the base field `p`, `|r - (p + 1)| <= 2 sqrt(p)`, an interval about
/// 2^128 wide while `r` is about 2^254, so the group order is exactly `r` (any other multiple of `r` is outside the interval): cofactor 1.
#[cfg(test)]
mod cofactor {
    use super::*;
    use ark_ec::{CurveGroup, PrimeGroup};
    use ark_ff::{BigInt, Zero};
    use ark_grumpkin::{Fr as Scalar, Projective};

    /// `r` is Grumpkin's group order (`Fr`'s modulus), `p` the base field (`Fq`'s modulus). |r - (p+1)| = d, and d^2 <= 4p is the Hasse bound.
    #[test]
    fn r_lies_in_the_hasse_interval_of_the_base_field() {
        let r: BigInt<4> = Scalar::MODULUS;
        let p: BigInt<4> = Fq::MODULUS;
        let mut p1 = p;
        assert!(!p1.add_with_carry(&BigInt::<4>::one()));
        // r > p + 1 on this curve (the trace is negative); take the difference the right way round whichever it is.
        let (big, small) = if r > p1 { (r, p1) } else { (p1, r) };
        let mut d = big;
        assert!(!d.sub_with_borrow(&small));
        assert!(d.0[2] == 0 && d.0[3] == 0, "|r - (p+1)| must fit in 128 bits");
        // d^2 <= 4p, computed on 256-bit limbs: d^2 (at most 256 bits), 4p (at most 256 bits since p < 2^254).
        let (lo, hi) = d.mul(&d);
        let d2 = {
            let mut limbs = [0u64; 8];
            limbs[..4].copy_from_slice(&lo.0);
            limbs[4..].copy_from_slice(&hi.0);
            limbs
        };
        let mut p4 = p;
        p4.mul2();
        p4.mul2();
        let mut four_p = [0u64; 8];
        four_p[..4].copy_from_slice(&p4.0);
        let le = d2.iter().rev().cmp(four_p.iter().rev()) != std::cmp::Ordering::Greater;
        assert!(le, "r is outside the Hasse interval of p: the group order could be a larger multiple of r");
        // r is about 2^254 and the interval about 2^128 wide, so no other multiple of r fits in it.
        assert!(r.num_bits() >= 253 && d.num_bits() <= 128);
    }

    fn assert_prime_order(p: &Affine) {
        assert!(!p.is_zero() && p.is_on_curve());
        let r = Scalar::MODULUS;
        // r * P through the integer scalar (Scalar cannot hold r: it is zero mod r).
        let rp = p.mul_bigint(r);
        assert!(rp.is_zero(), "r * P is not the identity");
    }

    #[test]
    fn r_times_a_decoded_point_is_the_identity() {
        // The generator.
        assert_prime_order(&Affine::generator());
        // Random valid epks from the encoder (what an honest sender publishes), decoded by the wallet's own decoder.
        for n in 0..8u64 {
            let esk = Scalar::from(0x1234_5678_9abc_def1u64 + n);
            let epk = point_to_bytes(&(Projective::generator() * esk).into_affine());
            let p = decode_epk(&epk, None).expect("an honest epk decodes");
            assert_prime_order(p.get());
        }
        // A point decompressed from an x the encoder never produced (about half of all x are on the curve): found by trying x = 2, 3, ...,
        // so it is "any point on the curve", not one chosen from the group by construction.
        let mut found = 0;
        for x in 2u64..40 {
            let mut b = [0u8; 32];
            b[..8].copy_from_slice(&x.to_le_bytes());
            if let Ok(p) = Affine::deserialize_with_mode(&b[..], Compress::Yes, Validate::No) {
                assert_prime_order(&p);
                // And the wallet's decoder accepts it, so the group-membership claim covers what the decoder lets through.
                if let Some(q) = decode_epk(&point_to_bytes(&p), None) {
                    assert_eq!(*q.get(), p);
                }
                found += 1;
            }
        }
        assert!(found >= 5, "too few decompressible x in 2..40 ({found})");
    }

    /// Today's behaviour, named: an off-curve encoding and the identity are REFUSED (None) by `decode_epk`; nothing is multiplied first.
    #[test]
    fn decode_epk_refuses_off_curve_and_identity_today() {
        // Identity: the arkworks compressed identity is the zero x with the infinity flag (bit 6 of the last byte).
        let mut id = [0u8; 32];
        id[31] = 0x40;
        assert!(decode_epk(&id, None).is_none(), "the identity must be refused");
        assert!(decode_epk(&point_to_bytes(&Affine::zero()), None).is_none());
        // Off-curve: an x with no y (x^3 - 17 a non-residue), flags clear; some small x must fail to decompress or be refused.
        let mut refused = 0;
        for x in 1u64..40 {
            let mut b = [0u8; 32];
            b[..8].copy_from_slice(&x.to_le_bytes());
            if Affine::deserialize_with_mode(&b[..], Compress::Yes, Validate::No).is_err() {
                assert!(decode_epk(&b, None).is_none(), "off-curve x={x} accepted");
                refused += 1;
            }
        }
        assert!(refused >= 5, "found too few off-curve x ({refused})");
        // A non-canonical x (>= p): refused.
        assert!(decode_epk(&[0xff; 32], None).is_none());
    }
}
