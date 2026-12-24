//! AGC's PLONK payment-proof verifier and strict proof codec (Story 14.5, Epic 14, D-233 and D-234). `[CANDIDATE]`: nothing here is audited
//! (I-9), and nothing in it claims soundness or zero knowledge (Story 14.10 attacks those).
//!
//! A pure-Rust port of gnark v0.16.4's PLONK verifier (`backend/plonk/bn254/verify.go`) and gnark-crypto v0.22.0's KZG batch verifier, for
//! exactly two statement shapes, a CLOSED set chosen by the key (`Shape`): the 10-public-input one-note payment circuit of `circuits/plonk/payment` and (Story 14.7) the 13-public-input two-note circuit (both the pair-key circuits since Story 24.7a, the one cutover; the old 12 and 17 are gone) of `circuits/plonk/payment2`, both commitment-free. gnark is the test oracle and is
//! never part of a build of this crate. No I/O, no randomness, no Go.
//!
//! ```text
//! let vk = VerifyingKey::from_bytes(vk_bytes)?;           // once; the caller pins vk.fingerprint()
//! verify(&vk, proof_bytes, &public_inputs)?;             // proof_bytes: exactly 512 B; public_inputs: 10 x 32 B big-endian, each < r
//! ```
#![forbid(unsafe_code)]

mod bytes;
mod codec;
mod error;
mod transcript;
mod verify;
mod vk;

pub use codec::{parse_public_inputs, Proof, POINT_OFFSETS, POINT_SLOTS, PROOF_LEN, PUBLIC_INPUTS, PUBLIC_INPUTS_TWO, SCALAR_OFFSETS, SCALAR_SLOTS};
pub use error::Error;
pub use verify::verify;
/// Story 26.9: the live transcript's challenges, for the genesis manifest's known-answer line.
#[doc(hidden)]
pub use verify::transcript_values;
// DW-1020: `verify_parsed` (a proof built by hand, not by `Proof::from_bytes`) and the forger's `seam` are for the crate's own tests only: the feature
// `internals` is off by default and enabled by the dev-dependency on this crate in Cargo.toml, so no downstream build sees them.
#[cfg(feature = "internals")]
pub use verify::verify_parsed;
#[cfg(feature = "internals")]
#[doc(hidden)]
pub use verify::seam;
pub use vk::{Shape, VerifyingKey};

/// Story 26.2 (D-919, D-925): the rules of this crate that the genesis manifest carries.
pub fn genesis_values() -> Vec<(&'static str, String)> {
    [codec::genesis_values(), verify::genesis_values()].concat()
}
