//! [RESEARCH-GRADE] Story 24.2. The Poseidon2 parameters the two arithmetizations need.
//!
//! The round constants and the internal diagonal are NOT retyped: this module compiles AGC's own `poseidon2/src/constants.rs`
//! (read only), whose values are private to `agc-poseidon2`. The matrix `M_E` and the round counts are restated from that
//! crate's documentation; the known-answer tests (`story_24_2_*`) fail if anything here disagrees with `agc_poseidon2::hash`.

#[path = "../../../poseidon2/src/constants.rs"]
mod constants;

/// A BN254 scalar-field element as 32 big-endian bytes, `agc-poseidon2`'s form.
pub type Field = [u8; 32];

pub const HALF_FULL_ROUNDS: usize = 4;
pub const PARTIAL_ROUNDS: usize = 56;
pub const ROUNDS: usize = 2 * HALF_FULL_ROUNDS + PARTIAL_ROUNDS;

/// Poseidon2's external matrix for width 4.
pub const M_E: [[u64; 4]; 4] = [[5, 7, 1, 3], [4, 6, 1, 1], [1, 3, 5, 7], [1, 1, 4, 6]];

pub fn from_hex(s: &str) -> Field {
    assert_eq!(s.len(), 64, "a field constant is 64 hex digits");
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex");
    }
    out
}

/// One round of the permutation, as data.
#[derive(Clone, Copy, Debug)]
pub enum Round {
    /// Add four constants, `x^5` on every lane, `M_E`.
    Full([Field; 4]),
    /// Add one constant to lane 0, `x^5` on lane 0, then `M_I = ones + diag(d)`.
    Partial(Field),
}

/// The 64 rounds in order (the permutation applies `M_E` once before the first).
pub fn rounds() -> Vec<Round> {
    let row = |r: &[&str; 4]| [from_hex(r[0]), from_hex(r[1]), from_hex(r[2]), from_hex(r[3])];
    let mut out = Vec::with_capacity(ROUNDS);
    out.extend(constants::EXTERNAL_RC_FIRST.iter().map(|r| Round::Full(row(r))));
    out.extend(constants::INTERNAL_RC.iter().map(|s| Round::Partial(from_hex(s))));
    out.extend(constants::EXTERNAL_RC_LAST.iter().map(|r| Round::Full(row(r))));
    assert_eq!(out.len(), ROUNDS);
    out
}

pub fn internal_diag() -> [Field; 4] {
    let d = &constants::INTERNAL_DIAG;
    [from_hex(d[0]), from_hex(d[1]), from_hex(d[2]), from_hex(d[3])]
}
