//! AGC's note hash: the width-4 Poseidon2 permutation over the BN254 scalar field and AGC's tagged sponge (Story 14.3, Epic 14, D-233).
//!
//! `[CANDIDATE]`: research-grade, and nothing here clears I-9.
//!
//! **What it is.** The hash the pinned `bb`'s `poseidon2_hash` computes (`toolchain/pins.env` `BB_VERSION`), byte for byte, and the one
//! `circuits/payment/src/hash.nr` states: a state of 4 lanes, rate 3, capacity 1; the capacity lane starts at `N * 2^64` for `N` inputs;
//! the inputs are added into the three rate lanes, three at a time, with a permutation after each block, the last block zero-padded;
//! the output is lane 0. The first input of every AGC hash is its role's domain tag (`circuits/payment/README.md` section 3.2), which is
//! the caller's business: this crate hashes a list of field elements and knows no role.
//!
//! **The permutation** (Poseidon2, Grassi-Khovratovich-Schofnegger-Roy, with Horizen Labs' BN254 width-4 instance that Barretenberg
//! carries): `M_E` on the input; 4 full rounds (add 4 constants, `x^5` on every lane, `M_E`); 56 partial rounds (add a constant to
//! lane 0, `x^5` on lane 0 only, then `M_I = 1 + diag(d)`); 4 full rounds. `M_E` is the paper's `circ(5 7 1 3 / 4 6 1 1 / 1 3 5 7 / 1 1 4 6)`.
//! ⛔ **The constants in `constants.rs` were READ OUT OF THE PINNED `bb` BINARY and are PROVEN by the 100,000-input differential in
//! `circuits/payment/harness/tests/poseidon2_differential.rs`; none is "remembered from the paper"** (Frozen Heart class: a constant
//! nobody checked against the system it must match is a fork waiting for an input).
//!
//! **The boundary.** An input at or above the BN254 scalar modulus is REFUSED, never reduced (D-61 section 3): the pinned `bb` refuses
//! it, so a native hasher that quietly reduced it would be a consensus change. There is no I/O, no `unsafe`, and no panic on any input.

mod constants;

use ark_bn254::Fr;
use ark_ff::{AdditiveGroup as _, BigInteger, Field as _, PrimeField, Zero};
use std::sync::OnceLock;

/// A BN254 scalar-field element as 32 big-endian bytes, the form `bb`, the circuit's public-input words and the node all use.
pub type Field = [u8; 32];

/// The BN254 scalar modulus `r`, big-endian. A hash input at or above it is refused.
pub const BN254_FR_MODULUS_BE: Field = [
    0x30, 0x64, 0x4e, 0x72, 0xe1, 0x31, 0xa0, 0x29, 0xb8, 0x50, 0x45, 0xb6, 0x81, 0x81, 0x58, 0x5d, 0x28, 0x33, 0xe8, 0x48, 0x79, 0xb9, 0x70, 0x91,
    0x43, 0xe1, 0xf5, 0x93, 0xf0, 0x00, 0x00, 0x01,
];

/// Whether `f` is a field element, that is below the modulus (a big-endian comparison of equal-length arrays is numeric).
pub fn is_canonical(f: &Field) -> bool {
    f < &BN254_FR_MODULUS_BE
}

/// The only way hashing refuses an input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// Input `index` is at or above the BN254 scalar modulus (D-61 section 3). Refused BEFORE any hashing, as the pinned `bb` refuses it.
    NonCanonical { index: usize },
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NonCanonical { index } => write!(f, "poseidon2 input {index} is not a canonical BN254 field element (>= the modulus)"),
        }
    }
}

impl std::error::Error for Error {}

/// The paper's `M_E` for width 4.
const DEFAULT_MDS: [[u64; 4]; 4] = [[5, 7, 1, 3], [4, 6, 1, 1], [1, 3, 5, 7], [1, 1, 4, 6]];

/// The whole parameter set of the hash, as data, so a test can break one parameter at a time (CHECKLIST rule 6). Production uses [`Spec::agc`].
#[derive(Clone)]
pub(crate) struct Spec {
    /// Round constants of the initial full rounds, one row of four per round.
    pub(crate) rc_first: Vec<[Fr; 4]>,
    /// Round constants of the final full rounds.
    pub(crate) rc_last: Vec<[Fr; 4]>,
    /// One round constant per partial round.
    pub(crate) rc_internal: Vec<Fr>,
    /// The diagonal of the internal matrix (`M_I` is all-ones plus this diagonal).
    pub(crate) diag: [Fr; 4],
    /// The external matrix, small integers.
    pub(crate) mds: [[u64; 4]; 4],
    /// The S-box exponent.
    pub(crate) sbox: u64,
    /// The sponge rate (lanes absorbed per permutation); the capacity lane is lane `rate`.
    pub(crate) rate: usize,
    /// The capacity starts at `N << iv_shift`.
    pub(crate) iv_shift: u32,
}

/// A 64-digit lowercase hex string as a canonical field element. ⛔ **Fails LOUD** (panics) on a wrong length, a non-hex digit, or a value at or
/// above the modulus: these strings are this crate's own constants, so a malformed one is a build defect, and silently reading it as zero or
/// reducing it would be a different hash (a fork). It runs only when the production [`Spec`] is built, once.
fn fr_from_hex(s: &str) -> Fr {
    try_fr_from_hex(s).unwrap_or_else(|why| panic!("agc-poseidon2: bad constant {s:?}: {why}"))
}

pub(crate) fn try_fr_from_hex(s: &str) -> Result<Fr, &'static str> {
    if s.len() != 64 {
        return Err("not 64 hex digits");
    }
    let mut bytes = [0u8; 32];
    for (i, pair) in s.as_bytes().chunks(2).enumerate() {
        let nib = |c: u8| match c {
            b'0'..=b'9' => Ok(c - b'0'),
            b'a'..=b'f' => Ok(c - b'a' + 10),
            _ => Err("not a lowercase hex digit"),
        };
        bytes[i] = (nib(pair[0])? << 4) | nib(pair[1])?;
    }
    if !is_canonical(&bytes) {
        return Err("at or above the BN254 scalar modulus");
    }
    Ok(Fr::from_be_bytes_mod_order(&bytes))
}

impl Spec {
    pub(crate) fn agc() -> Spec {
        let row = |r: &[&str; 4]| [fr_from_hex(r[0]), fr_from_hex(r[1]), fr_from_hex(r[2]), fr_from_hex(r[3])];
        Spec {
            rc_first: constants::EXTERNAL_RC_FIRST.iter().map(row).collect(),
            rc_last: constants::EXTERNAL_RC_LAST.iter().map(row).collect(),
            rc_internal: constants::INTERNAL_RC.iter().map(|s| fr_from_hex(s)).collect(),
            diag: [
                fr_from_hex(constants::INTERNAL_DIAG[0]),
                fr_from_hex(constants::INTERNAL_DIAG[1]),
                fr_from_hex(constants::INTERNAL_DIAG[2]),
                fr_from_hex(constants::INTERNAL_DIAG[3]),
            ],
            mds: DEFAULT_MDS,
            sbox: 5,
            rate: 3,
            iv_shift: 64,
        }
    }

    fn sbox(&self, x: Fr) -> Fr {
        if self.sbox == 5 {
            let x2 = x.square();
            x2.square() * x
        } else {
            x.pow([self.sbox])
        }
    }

    /// `M_E` for the paper's matrix with additions only (the 8-addition form of its Appendix B), the production path.
    fn external_matrix_fast(s: &[Fr; 4]) -> [Fr; 4] {
        let t0 = s[0] + s[1];
        let t1 = s[2] + s[3];
        let t2 = s[1].double() + t1;
        let t3 = s[3].double() + t0;
        let t4 = t1.double().double() + t3;
        let t5 = t0.double().double() + t2;
        [t3 + t5, t5, t2 + t4, t4]
    }

    fn external_matrix(&self, s: &[Fr; 4]) -> [Fr; 4] {
        if self.mds == DEFAULT_MDS {
            return Self::external_matrix_fast(s);
        }
        self.external_matrix_generic(s)
    }

    /// `M_E` for any small-integer matrix: the form the mutant tests break one entry of.
    pub(crate) fn external_matrix_generic(&self, s: &[Fr; 4]) -> [Fr; 4] {
        let mut out = [Fr::zero(); 4];
        for (o, row) in out.iter_mut().zip(self.mds.iter()) {
            for (x, m) in s.iter().zip(row.iter()) {
                *o += *x * Fr::from(*m);
            }
        }
        out
    }

    fn full_round(&self, s: [Fr; 4], rc: &[Fr; 4]) -> [Fr; 4] {
        let t = [self.sbox(s[0] + rc[0]), self.sbox(s[1] + rc[1]), self.sbox(s[2] + rc[2]), self.sbox(s[3] + rc[3])];
        self.external_matrix(&t)
    }

    pub(crate) fn permute(&self, s: [Fr; 4]) -> [Fr; 4] {
        let mut s = self.external_matrix(&s);
        for rc in &self.rc_first {
            s = self.full_round(s, rc);
        }
        for rc in &self.rc_internal {
            s[0] = self.sbox(s[0] + rc);
            let sum = s[0] + s[1] + s[2] + s[3];
            for (x, d) in s.iter_mut().zip(self.diag.iter()) {
                *x = *x * d + sum;
            }
        }
        for rc in &self.rc_last {
            s = self.full_round(s, rc);
        }
        s
    }

    /// The sponge over already-canonical elements.
    pub(crate) fn sponge(&self, inputs: &[Fr]) -> Fr {
        // `rate` is 1..=3 and `iv_shift` below 128 by construction: `Spec::agc` fixes 3 and 64, and the mutant tests set other valid values.
        let rate = self.rate;
        let iv = Fr::from(inputs.len() as u64) * Fr::from(1u128 << self.iv_shift);
        let mut s = [Fr::zero(), Fr::zero(), Fr::zero(), iv];
        if inputs.is_empty() {
            return self.permute(s)[0];
        }
        for block in inputs.chunks(rate) {
            for (lane, x) in s.iter_mut().zip(block.iter()) {
                *lane += *x;
            }
            s = self.permute(s);
        }
        s[0]
    }
}

/// README section 3.4's `node(6, 7)`, the fail-fast known answer of the production [`Spec`].
const NODE_6_7: Field = [
    0x2d, 0xb4, 0xa3, 0x50, 0xd1, 0xff, 0x19, 0xe5, 0x53, 0x01, 0x8f, 0x4c, 0xd5, 0x01, 0x8f, 0xb7, 0x71, 0x75, 0xf7, 0xd4, 0x35, 0x0b, 0x5c, 0xae,
    0xb2, 0x00, 0xc7, 0x3e, 0x41, 0x2e, 0x13, 0xb7,
];

/// The `node(6, 7)` hash of a spec, as bytes.
pub(crate) fn node_6_7_of(spec: &Spec) -> Field {
    let mut tag = [0u8; 32];
    tag[32 - 11..].copy_from_slice(b"AGC/v1/node");
    let mut six = [0u8; 32];
    six[31] = 6;
    let mut seven = [0u8; 32];
    seven[31] = 7;
    to_field(spec.sponge(&[tag, six, seven].map(|f| Fr::from_be_bytes_mod_order(&f))))
}

fn spec() -> &'static Spec {
    static SPEC: OnceLock<Spec> = OnceLock::new();
    SPEC.get_or_init(|| {
        let spec = Spec::agc();
        // Replaces the start-up check the node's `bb` child used to get: a build whose tables are not the circuit's refuses to hash at all.
        assert!(
            node_6_7_of(&spec) == NODE_6_7,
            "agc-poseidon2: the production parameters do not reproduce README section 3.4's node(6, 7); refusing to hash (this would be a fork)"
        );
        spec
    })
}

/// `Fr` to its 32 big-endian bytes.
fn to_field(x: Fr) -> Field {
    let mut out = [0u8; 32];
    let be = x.into_bigint().to_bytes_be();
    let n = be.len().min(32);
    out[32 - n..].copy_from_slice(&be[be.len() - n..]);
    out
}

/// The hash of a list of field elements, exactly as the pinned `bb`'s `poseidon2_hash` computes it.
///
/// Every input is checked with [`is_canonical`] FIRST (D-61 section 3): the first one at or above the modulus is refused with its index
/// and nothing is hashed. There is no other failure.
pub fn hash(inputs: &[Field]) -> Result<Field, Error> {
    let mut fr = Vec::with_capacity(inputs.len());
    for (index, f) in inputs.iter().enumerate() {
        if !is_canonical(f) {
            return Err(Error::NonCanonical { index });
        }
        fr.push(Fr::from_be_bytes_mod_order(f));
    }
    Ok(to_field(spec().sponge(&fr)))
}

/// The domain tag of a ciphertext digest, `AGC/v1/ciphertext` (`circuits/plonk/payment/` `TagCiphertext`).
pub const TAG_CIPHERTEXT: &str = "AGC/v1/ciphertext";
/// Bytes of the compressed ephemeral public key `epk` (32): the first bytes of the handshake trailer (D-848 item 2). No digest binds it (Story 24.7a, D-904): `h`, the trailer's
/// hash, does. A caller remains in the wallet (`wallet/src/enc.rs`, `pair.rs`), which is why this constant stays.
pub const EPK_LEN: usize = 32;
/// Bytes of one output's ciphertext (D-234 section 2).
pub const CT_LEN: usize = 40;

// Story 17.27 (D-901, D-904, D-907) `[CANDIDATE]`, the running statement since Story 24.7a: the three functions of the payment statement (`circuits/plonk/REGISTRY.md` section 9), the ONE
// copy node and wallet call. The old 73-byte `ciphertext_digest` (`epk || ciphertext || tag`) and its `BLOB_LEN` were removed in Story 24.7a P7b: no caller was left.

/// The domain tag of the trailer hash `h`. No circuit hashes it: slot 0's digest absorbs its output.
pub const TAG_TRAILER: &str = "AGC/v1/trailer";
/// Bytes of one output's view tag in the new statement: both are 4 (D-907 item 1).
pub const PAIR_TAG_LEN: usize = 4;
/// Bytes of the handshake trailer a first payment carries (D-848 item 2), behind flag 1.
pub const HANDSHAKE_TRAILER_LEN: usize = 800;
/// Bytes of the blob a new digest binds: `ciphertext || tag`, 44 (no `epk`).
pub const PAIR_BLOB_LEN: usize = CT_LEN + PAIR_TAG_LEN;

/// `Poseidon2(role, len(bytes), words of bytes [, last])`: 31-byte big-endian words from the front, the last one shorter, never padded.
fn framed(role: &str, bytes: &[u8], last: Option<&Field>) -> Result<Field, Error> {
    let mut input = Vec::with_capacity(3 + bytes.len().div_ceil(31));
    input.push(tag(role));
    input.push(from_u64(bytes.len() as u64));
    for chunk in bytes.chunks(31) {
        let mut w = [0u8; 32];
        w[32 - chunk.len()..].copy_from_slice(chunk);
        input.push(w);
    }
    input.extend(last.copied());
    hash(&input)
}

/// `h`, the hash of `flag || trailer` in its canonical encoding: `None` is the one byte of flag 0; `Some` is flag 1 and the 800 bytes (801). There is no
/// other input: a flag or a length the encoding does not have cannot be written. It validates no byte of the trailer.
pub fn trailer_hash(trailer: Option<&[u8; HANDSHAKE_TRAILER_LEN]>) -> Result<Field, Error> {
    let mut bytes = Vec::with_capacity(1 + HANDSHAKE_TRAILER_LEN);
    match trailer {
        None => bytes.push(0),
        Some(t) => {
            bytes.push(1);
            bytes.extend_from_slice(t);
        },
    }
    framed(TAG_TRAILER, &bytes, None)
}

fn pair_blob(ciphertext: &[u8; CT_LEN], view_tag: &[u8; PAIR_TAG_LEN]) -> [u8; PAIR_BLOB_LEN] {
    let mut blob = [0u8; PAIR_BLOB_LEN];
    blob[..CT_LEN].copy_from_slice(ciphertext);
    blob[CT_LEN..].copy_from_slice(view_tag);
    blob
}

/// Slot 0's digest: `Poseidon2(TAG_CIPHERTEXT, 44, w0, w1, h)`. `trailer_hash` is [`trailer_hash`] of the bytes carried; one at or above the modulus is refused.
pub fn pair_digest_slot0(ciphertext: &[u8; CT_LEN], view_tag: &[u8; PAIR_TAG_LEN], trailer_hash: &Field) -> Result<Field, Error> {
    framed(TAG_CIPHERTEXT, &pair_blob(ciphertext, view_tag), Some(trailer_hash))
}

/// Slot 1's digest: `Poseidon2(TAG_CIPHERTEXT, 44, w0, w1)`. The sponge's capacity holds the number of inputs, so it is never slot 0's.
pub fn pair_digest_slot1(ciphertext: &[u8; CT_LEN], view_tag: &[u8; PAIR_TAG_LEN]) -> Result<Field, Error> {
    framed(TAG_CIPHERTEXT, &pair_blob(ciphertext, view_tag), None)
}

fn tag(name: &str) -> Field {
    let mut f = [0u8; 32];
    f[32 - name.len()..].copy_from_slice(name.as_bytes());
    f
}

fn from_u64(x: u64) -> Field {
    let mut f = [0u8; 32];
    f[24..].copy_from_slice(&x.to_be_bytes());
    f
}

/// Which single parameter [`hash_mutated`] breaks.
#[cfg(feature = "mutation-seam")]
#[derive(Clone, Copy, Debug)]
pub enum Mutation {
    InternalRoundConstant(usize),
    ExternalRoundConstant,
    MdsEntry(usize, usize),
    DiagonalEntry(usize),
}

/// TEST SEAM (feature `mutation-seam`, never on in a node or wallet): the hash of a spec with ONE parameter broken, for the harness to show its
/// differential against `bb` can fail.
#[cfg(feature = "mutation-seam")]
pub fn hash_mutated(inputs: &[Field], m: Mutation) -> Result<Field, Error> {
    let mut spec = Spec::agc();
    match m {
        Mutation::InternalRoundConstant(i) => spec.rc_internal[i] += Fr::from(1u64),
        Mutation::ExternalRoundConstant => spec.rc_first[0][0] += Fr::from(1u64),
        Mutation::MdsEntry(i, j) => spec.mds[i][j] += 1,
        Mutation::DiagonalEntry(i) => spec.diag[i] += Fr::from(1u64),
    }
    let mut fr = Vec::with_capacity(inputs.len());
    for (index, f) in inputs.iter().enumerate() {
        if !is_canonical(f) {
            return Err(Error::NonCanonical { index });
        }
        fr.push(Fr::from_be_bytes_mod_order(f));
    }
    Ok(to_field(spec.sponge(&fr)))
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("DEFAULT_MDS", DEFAULT_MDS.iter().map(|r| r.iter().map(ToString::to_string).collect::<Vec<_>>().join(",")).collect::<Vec<_>>().join(";")),
        ("TAG_CIPHERTEXT", TAG_CIPHERTEXT.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ("TAG_TRAILER", TAG_TRAILER.as_bytes().iter().map(|b| format!("{b:02x}")).collect::<String>()),
        ("EPK_LEN", EPK_LEN.to_string()),
    ]
}

#[cfg(test)]
mod tests;
