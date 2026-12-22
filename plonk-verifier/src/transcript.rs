//! gnark's Fiat-Shamir transcript (`gnark-crypto/fiat-shamir`, v0.22.0), reproduced byte for byte.
//!
//! `NewTranscript(sha256, "gamma", "beta", "alpha", "zeta")`; a challenge's value is
//! `SHA-256(name || previous_challenge_value (absent for the first) || binding_0 || binding_1 || ...)` where the previous value is the raw
//! 32-byte hash output (not reduced) and the bindings are written in the order they were bound. A challenge scalar is the 32 hash bytes
//! reduced modulo r (`fr.Element.SetBytes`). Every point is bound as gnark's `Marshal()`: 64 bytes `x || y`, the identity 64 zero bytes;
//! every scalar as its 32 canonical big-endian bytes.
//!
//! The folding challenge of the batched opening (`kzg.deriveGamma`) is a SECOND transcript with the single challenge `"gamma"`.

use ark_bn254::{Fr, G1Affine};
use sha2::{Digest, Sha256};

use crate::bytes::{fr_reduce_be, fr_to_be, g1_raw};

/// One challenge: its name, the previous challenge's raw value, and what it binds.
pub(crate) struct Challenge(Sha256);

impl Challenge {
    pub(crate) fn new(name: &str, previous: Option<&[u8; 32]>) -> Challenge {
        let mut h = Sha256::new();
        h.update(name.as_bytes());
        if let Some(p) = previous {
            h.update(p);
        }
        Challenge(h)
    }

    pub(crate) fn bind_point(&mut self, p: &G1Affine) {
        self.0.update(g1_raw(p));
    }

    pub(crate) fn bind_scalar(&mut self, s: &Fr) {
        self.0.update(fr_to_be(s));
    }

    /// The 32 raw hash bytes (the next challenge binds these) and the reduced scalar.
    pub(crate) fn finish(self) -> ([u8; 32], Fr) {
        let mut out = [0u8; 32];
        out.copy_from_slice(&self.0.finalize());
        (out, fr_reduce_be(&out))
    }
}
