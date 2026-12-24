// Copyright 2026. The AggoraCoin Project
//
// Story 17.27 (D-828, D-837, D-901, D-904, D-907), made the ONLY payment codec by Story 24.7a (T4): the codec, the statement words and the transaction id of
// the payment, both shapes. `wire.rs` (778 B) and `wire2.rs` (822 B), the running statement's codecs, are GONE; `PaymentTransaction` and `TwoInputPayment`
// are the types of this file, and a guard test (`story_24_7a_the_old_paths_are_gone`) keeps the old paths out.
//
// **The layout** (integers little-endian, a field element 32 bytes big-endian; no version byte, no length prefix; the flag alone says whether the trailer is there):
//
// | one input: bytes | offset | field | two inputs: bytes | offset | field |
// |---|---|---|---|---|---|
// | 32 | 0 | `root` | 32 | 0 | `root` |
// | 32 | 32 | `nullifier` | 32, 32 | 32, 64 | `nf_a`, `nf_b` |
// | 32, 32 | 64, 96 | `out0`, `out1` | 32, 32 | 96, 128 | `out0`, `out1` |
// | 4 | 128 | `epoch` | 4 | 160 | `epoch` |
// | 2 | 132 | `city` | 2, 8 | 164, 166 | `city_a`, `owed_a` |
// | 8 | 134 | `fee` | 2, 8 | 174, 176 | `city_b`, `owed_b` |
// | 8 | 142 | `owed` | 8 | 184 | `fee` |
// | 1 | 150 | `flag`, 0 or 1 | 1 | 192 | `flag` |
// | 40, 4 | 151, 191 | `ct0`, `tag0` | 40, 4 | 193, 233 | `ct0`, `tag0` |
// | 40, 4 | 195, 235 | `ct1`, `tag1` | 40, 4 | 237, 277 | `ct1`, `tag1` |
// | 800 or 0 | 239 | the trailer, only if the flag is 1 | 800 or 0 | 281 | the trailer |
// | 512 | 239 or 1,039 | the proof | 512 | 281 or 1,081 | the proof |
//
// Lengths 751 and 1,551; 793 and 1,593: no other length is a payment, and dispatch is by length (D-813). The outputs are two SLOTS, 0 and 1: nothing here says
// which is the recipient's.
//
// **Byte 0 is the top byte of `root`, so it is at most `0x30`; `0x31..=0xFF` is RESERVED (Story 13.8, D-222, Q-C39)**, refused first, before anything else is read.
//
// **What is bound, and by what.** The public inputs are 10 and 13 (`circuits/plonk/REGISTRY.md` section 9). There is no age and no `k`: no path of the node
// reads `k_table.bin` to validate a payment. The circuits take any private `h`, so **`h` binds nothing by itself**: it is bound only because
// [`PaymentTransaction::statement_words`] derives it from the `flag || trailer` the payment carries, and takes none from a caller or from the wire. No curve
// point and no ML-KEM byte is validated (the node never learns the handshake).
//
// **Not this codec's rules:** the order of the two nullifiers (D-813, a validity rule: `PaymentValidator`), two equal outputs (the block's and the pool's,
// DW-1895), the roster.
//
// **The transaction id** is over the whole encoding, split where the proof begins (512 B from the end, whatever the trailer): a pruned record keeps the
// statement (trailer included) and `H(proof)` and rebuilds it.
//
// `[CANDIDATE]`; nothing here is audited (I-9).
use blake2::Blake2b;
use digest::{consts::U32, Digest};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_hashing::BlocksHashDomain;
use tari_transaction_components::consensus::DomainSeparatedConsensusHasher;

use crate::chain_storage::poseidon2::{from_u64, Field};

/// The BN254 scalar-field modulus `r`, as 32 big-endian bytes (`0x30644e72...f0000001`; a test checks it against its
/// decimal form). A public input, an output commitment or a public key at or above it is not a field element.
pub const BN254_FR_MODULUS_BE: [u8; 32] = [
    0x30, 0x64, 0x4e, 0x72, 0xe1, 0x31, 0xa0, 0x29, 0xb8, 0x50, 0x45, 0xb6, 0x81, 0x81, 0x58, 0x5d, 0x28, 0x33, 0xe8, 0x48, 0x79, 0xb9, 0x70, 0x91, 0x43, 0xe1, 0xf5,
    0x93, 0xf0, 0x00, 0x00, 0x01,
];

/// True iff `f` (32 big-endian bytes) is below the BN254 scalar modulus: the one representative of its residue.
/// (Lexicographic comparison of equal-length big-endian byte strings is numeric comparison.) The verifier refuses a public
/// input at or above `r` itself (`PublicInputNotCanonical`); this makes the refusal early, named, and part of the encoding.
pub fn is_canonical_field(f: &Field) -> bool {
    f < &BN254_FR_MODULUS_BE
}

/// The proof, 512 B (`agc_plonk_verifier::PROOF_LEN`).
pub const PROOF_LEN: usize = agc_plonk_verifier::PROOF_LEN;

/// The first byte of a payment that no payment can have: the top byte of `r` is `0x30`, so `0x31..=0xFF` is reserved (D-222).
pub const RESERVED_BYTE0_MIN: u8 = BN254_FR_MODULUS_BE[0] + 1;
// The docs, the error text and the tests all say 0x31 (207 values); a change to the modulus must break the build, not go stale.
const _: () = assert!(RESERVED_BYTE0_MIN == 0x31);

/// One output's ciphertext, 40 B (D-234 section 2; `agc_poseidon2::CT_LEN`).
pub const CT_LEN: usize = agc_poseidon2::CT_LEN;

/// The domain label of a two-input payment's transaction id: distinct from the one-input `agc_transaction`, so the two lists' ids can never be confused
/// (D-222 item 1: a new list has its own transaction-id label).
pub const LABEL_TWO_INPUT_TRANSACTION: &str = "agc_transaction.two_input";

/// One output's view tag, 4 B (both, D-907 item 1).
pub const PAIR_TAG_LEN: usize = agc_poseidon2::PAIR_TAG_LEN;
/// The handshake trailer, 800 B, present only behind flag 1.
pub const PAIR_TRAILER_LEN: usize = agc_poseidon2::HANDSHAKE_TRAILER_LEN;
/// The flag and the two outputs' ciphertexts and tags: what both shapes carry after their own fields.
const CARRIED_LEN: usize = 1 + 2 * (CT_LEN + PAIR_TAG_LEN);

const FLAG_AT_ONE: usize = 4 * 32 + 4 + 2 + 8 + 8;
const FLAG_AT_TWO: usize = 5 * 32 + 4 + 2 * (2 + 8) + 8;

/// The statement of a one-input payment with no trailer, 239 B.
pub const PAIR_STATEMENT_LEN: usize = FLAG_AT_ONE + CARRIED_LEN;
/// A one-input payment on the wire with no trailer, 751 B.
pub const PAIR_WIRE_LEN: usize = PAIR_STATEMENT_LEN + PROOF_LEN;
/// A first payment (flag 1) with one input, 1,551 B.
pub const PAIR_FIRST_WIRE_LEN: usize = PAIR_WIRE_LEN + PAIR_TRAILER_LEN;
/// The statement of a two-input payment with no trailer, 281 B.
pub const PAIR_TWO_INPUT_STATEMENT_LEN: usize = FLAG_AT_TWO + CARRIED_LEN;
/// A two-input payment on the wire with no trailer, 793 B.
pub const PAIR_TWO_INPUT_WIRE_LEN: usize = PAIR_TWO_INPUT_STATEMENT_LEN + PROOF_LEN;
/// A first payment (flag 1) with two inputs, 1,593 B.
pub const PAIR_TWO_INPUT_FIRST_WIRE_LEN: usize = PAIR_TWO_INPUT_WIRE_LEN + PAIR_TRAILER_LEN;
/// The public inputs of the one-input circuit (`circuits/plonk/payment`).
pub const PAIR_PUBLIC_INPUTS: usize = 10;
/// The public inputs of the two-input circuit (`circuits/plonk/payment2`).
pub const PAIR_TWO_INPUT_PUBLIC_INPUTS: usize = 13;
/// The largest a payment of either shape is on the wire: what a bound on BYTES uses (a bound on a COUNT uses the smallest, [`PAIR_WIRE_LEN`]).
pub const MAX_PAYMENT_WIRE_LEN: usize = PAIR_TWO_INPUT_FIRST_WIRE_LEN;

const _: () = assert!(FLAG_AT_ONE == 150 && FLAG_AT_TWO == 192);
const _: () = assert!(PAIR_STATEMENT_LEN == 239 && PAIR_WIRE_LEN == 751 && PAIR_FIRST_WIRE_LEN == 1_551);
const _: () = assert!(PAIR_TWO_INPUT_STATEMENT_LEN == 281 && PAIR_TWO_INPUT_WIRE_LEN == 793 && PAIR_TWO_INPUT_FIRST_WIRE_LEN == 1_593);
const _: () = assert!(PAIR_PUBLIC_INPUTS == agc_plonk_verifier::PUBLIC_INPUTS && PAIR_TWO_INPUT_PUBLIC_INPUTS == agc_plonk_verifier::PUBLIC_INPUTS_TWO);
// A submission is dispatched by exact length (D-813 item 4): the four lengths differ from each other.
const _: () = {
    let all = [PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN];
    let mut i = 0;
    while i < all.len() {
        let mut j = i + 1;
        while j < all.len() {
            assert!(all[i] != all[j], "two payment encodings have one length");
            j += 1;
        }
        i += 1;
    }
};

/// Why bytes are not a payment, or a payment cannot be encoded. Each is a distinct, named reason.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WireError {
    /// Byte 0 is in the reserved range `0x31..=0xFF` (D-222), refused before anything else is read. A property of the bytes only (never this node's fault).
    #[error("byte 0 is {byte:#04x}, in the reserved range 0x31..=0xff (a payment's first byte is at most 0x30)")]
    ReservedRange { byte: u8 },
    /// Too short to hold the flag, so no length can be implied.
    #[error("{found} bytes do not reach the flag at offset {flag_at}")]
    NoFlag { flag_at: usize, found: usize },
    #[error("the flag is {flag}, not 0 or 1")]
    BadFlag { flag: u8 },
    /// Not the length the shape and the flag imply (trailing bytes included).
    #[error("expected exactly {expected} bytes, got {found}")]
    WrongLength { expected: usize, found: usize },
    #[error("the proof is not canonical: {0}")]
    Proof(agc_plonk_verifier::Error),
    #[error("{field} is not a canonical field element (it is >= the BN254 scalar modulus)")]
    NonCanonicalField { field: &'static str },
    /// A variable-length field of a message (a proto) has the wrong length.
    #[error("{field} is {found} bytes, expected exactly {expected}")]
    BadLength { field: &'static str, expected: usize, found: usize },
    /// A value above what its wire width holds (the `city`'s 2 bytes): refused, never narrowed (DW-2106).
    #[error("{field} = {value} does not fit its {bytes}-byte wire width")]
    FieldTooWide { field: &'static str, value: u64, bytes: usize },
    /// The hash refused an input (a fault of this node, never of a sender: every input the codec hands it is below the modulus).
    #[error("hashing the statement: {0}")]
    Hash(#[from] agc_poseidon2::Error),
}

/// A 32-byte field of a message (proto), or the reason it is not one: the shared boundary of every conversion from a message into a payment.
pub fn field_from_slice(field: &'static str, bytes: &[u8]) -> Result<Field, WireError> {
    bytes.try_into().map_err(|_| WireError::BadLength { field, expected: 32, found: bytes.len() })
}

/// A city of a message (proto, a `u32`) as the wire's `u16`: refused by name when it does not fit, never narrowed with `as` (DW-2106).
pub fn city_to_wire(field: &'static str, city: u32) -> Result<u16, WireError> {
    u16::try_from(city).map_err(|_| WireError::FieldTooWide { field, value: u64::from(city), bytes: 2 })
}

/// What both shapes carry after their own fields: the two outputs' bytes and the optional trailer. The flag is `trailer.is_some()`, so no other flag exists in memory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairCarried {
    pub ct0: [u8; CT_LEN],
    pub tag0: [u8; PAIR_TAG_LEN],
    pub ct1: [u8; CT_LEN],
    pub tag1: [u8; PAIR_TAG_LEN],
    pub trailer: Option<Box<[u8; PAIR_TRAILER_LEN]>>,
}

impl PairCarried {
    fn trailer_len(&self) -> usize {
        if self.trailer.is_some() {
            PAIR_TRAILER_LEN
        } else {
            0
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.push(u8::from(self.trailer.is_some()));
        out.extend_from_slice(&self.ct0);
        out.extend_from_slice(&self.tag0);
        out.extend_from_slice(&self.ct1);
        out.extend_from_slice(&self.tag1);
        if let Some(t) = &self.trailer {
            out.extend_from_slice(t.as_slice());
        }
    }

    /// From the bytes after the flag's offset; [`check_shape`] checked the flag and the length first.
    fn read(r: &mut Reader<'_>) -> Self {
        let flag = r.array::<1>()[0];
        let ct0 = r.array();
        let tag0 = r.array();
        let ct1 = r.array();
        let tag1 = r.array();
        let trailer = (flag == 1).then(|| Box::new(r.array()));
        PairCarried { ct0, tag0, ct1, tag1, trailer }
    }

    /// The last two public inputs: slot 0's digest, which absorbs `h` of the `flag || trailer` held here, and slot 1's.
    fn digests(&self) -> Result<[Field; 2], WireError> {
        #[cfg(test)]
        TRAILER_HASHES.with(|c| c.set(c.get() + 1));
        let h = agc_poseidon2::trailer_hash(self.trailer.as_deref())?;
        Ok([
            agc_poseidon2::pair_digest_slot0(&self.ct0, &self.tag0, &h)?,
            agc_poseidon2::pair_digest_slot1(&self.ct1, &self.tag1)?,
        ])
    }
}

/// Tests only (DW-2111): how many times this thread hashed a `flag || trailer`, so a test can show a refusal came BEFORE the hash.
#[cfg(test)]
thread_local! {
    pub(crate) static TRAILER_HASHES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// Tests only (DW-2111, Story 24.7a P7b): how many times this thread decoded a 512 B proof, so a test can show the submission path refused a payment BEFORE the decode.
#[cfg(test)]
thread_local! {
    pub(crate) static PROOF_DECODES: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// The proof's own codec (one legal encoding), the one place every payment's proof is decoded by the node's codec.
fn decode_proof_bytes(proof: &[u8]) -> Result<(), WireError> {
    #[cfg(test)]
    PROOF_DECODES.with(|c| c.set(c.get() + 1));
    agc_plonk_verifier::Proof::from_bytes(proof).map(|_| ()).map_err(WireError::Proof)
}

/// A cursor; every read is in bounds because [`check_shape`] checked the length first.
struct Reader<'a> {
    rest: &'a [u8],
}

impl Reader<'_> {
    fn array<const N: usize>(&mut self) -> [u8; N] {
        let (head, tail) = self.rest.split_at(N);
        self.rest = tail;
        head.try_into().expect("N bytes")
    }

    fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.array())
    }

    fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.array())
    }

    fn u64(&mut self) -> u64 {
        u64::from_le_bytes(self.array())
    }
}

/// The flag and the length it implies: `bytes` is exactly `flag_at + CARRIED_LEN`, plus the trailer if the flag is 1, plus `after` (the proof, or nothing).
fn check_shape(bytes: &[u8], flag_at: usize, after: usize) -> Result<(), WireError> {
    let flag = *bytes.get(flag_at).ok_or(WireError::NoFlag { flag_at, found: bytes.len() })?;
    let trailer = match flag {
        0 => 0,
        1 => PAIR_TRAILER_LEN,
        flag => return Err(WireError::BadFlag { flag }),
    };
    let expected = flag_at + CARRIED_LEN + trailer + after;
    if bytes.len() != expected {
        return Err(WireError::WrongLength { expected, found: bytes.len() });
    }
    Ok(())
}

/// A wire encoding split into its statement and its 512 B proof: byte 0, then the flag, then the length, then (when `decode_proof`) the proof's own codec.
/// DW-2111: the submission path passes `false` and decodes the proof only after its cheap checks ([`PaymentTransaction::check_proof_encoding`]).
fn split_wire(bytes: &[u8], flag_at: usize, decode_proof: bool) -> Result<(&[u8], &[u8]), WireError> {
    if let Some(&b0) = bytes.first() {
        if b0 >= RESERVED_BYTE0_MIN {
            return Err(WireError::ReservedRange { byte: b0 });
        }
    }
    check_shape(bytes, flag_at, PROOF_LEN)?;
    let (statement, proof) = bytes.split_at(bytes.len() - PROOF_LEN);
    if decode_proof {
        decode_proof_bytes(proof)?;
    }
    Ok((statement, proof))
}

fn check_fields(fields: &[(&'static str, &Field)]) -> Result<(), WireError> {
    match fields.iter().find(|(_, value)| !is_canonical_field(value)) {
        Some(&(field, _)) => Err(WireError::NonCanonicalField { field }),
        None => Ok(()),
    }
}

fn check_proof_len(proof: &[u8]) -> Result<(), WireError> {
    if proof.len() != PROOF_LEN {
        return Err(WireError::Proof(agc_plonk_verifier::Error::ProofLength { got: proof.len() }));
    }
    Ok(())
}

/// The length of the one-input payment that STARTS `bytes`, from its flag alone: 751 or 1,551 (a block's payments are read one after another, each as long as
/// its own flag says). Refuses a `bytes` too short to hold the flag, a flag other than 0 and 1, and a `bytes` shorter than the length the flag implies. It checks
/// nothing else: the payment's own decode does.
pub fn one_input_len_at(bytes: &[u8]) -> Result<usize, WireError> {
    len_at(bytes, FLAG_AT_ONE, PAIR_STATEMENT_LEN + PROOF_LEN)
}

/// As [`one_input_len_at`], for the two-input payment: 793 or 1,593.
pub fn two_input_len_at(bytes: &[u8]) -> Result<usize, WireError> {
    len_at(bytes, FLAG_AT_TWO, PAIR_TWO_INPUT_STATEMENT_LEN + PROOF_LEN)
}

/// The length of the one-input STATEMENT that starts `bytes` (a pruned record's): 239, or 1,039 behind flag 1.
pub fn one_input_statement_len_at(bytes: &[u8]) -> Result<usize, WireError> {
    len_at(bytes, FLAG_AT_ONE, PAIR_STATEMENT_LEN)
}

/// As [`one_input_statement_len_at`], for the two-input statement: 281, or 1,081.
pub fn two_input_statement_len_at(bytes: &[u8]) -> Result<usize, WireError> {
    len_at(bytes, FLAG_AT_TWO, PAIR_TWO_INPUT_STATEMENT_LEN)
}

fn len_at(bytes: &[u8], flag_at: usize, flag_0_len: usize) -> Result<usize, WireError> {
    let flag = *bytes.get(flag_at).ok_or(WireError::NoFlag { flag_at, found: bytes.len() })?;
    let len = match flag {
        0 => flag_0_len,
        1 => flag_0_len + PAIR_TRAILER_LEN,
        flag => return Err(WireError::BadFlag { flag }),
    };
    if bytes.len() < len {
        return Err(WireError::WrongLength { expected: len, found: bytes.len() });
    }
    Ok(len)
}

/// The fields of a ONE-input payment as a message (proto) holds them: byte strings and a `u32` city. [`PaymentTransaction::from_message_parts`] turns them into
/// a payment by the codec's own checks.
pub struct MessageParts<'a> {
    pub root: &'a [u8],
    pub epoch: u32,
    pub city: u32,
    pub fee: u64,
    pub owed: u64,
    pub nullifier: &'a [u8],
    pub out0: &'a [u8],
    pub out1: &'a [u8],
    pub ct0: &'a [u8],
    pub tag0: &'a [u8],
    pub ct1: &'a [u8],
    pub tag1: &'a [u8],
    /// Empty (flag 0) or exactly 800 B (flag 1).
    pub trailer: &'a [u8],
}

fn fixed<const N: usize>(field: &'static str, bytes: &[u8]) -> Result<[u8; N], WireError> {
    bytes.try_into().map_err(|_| WireError::BadLength { field, expected: N, found: bytes.len() })
}

impl PairCarried {
    /// The carried bytes of a message: every length checked by name, the trailer empty or exactly 800 B.
    pub fn from_message_parts(
        ct0: &[u8],
        tag0: &[u8],
        ct1: &[u8],
        tag1: &[u8],
        trailer: &[u8],
    ) -> Result<Self, WireError> {
        let trailer = match trailer.len() {
            0 => None,
            PAIR_TRAILER_LEN => Some(Box::new(fixed::<PAIR_TRAILER_LEN>("trailer", trailer)?)),
            found => return Err(WireError::BadLength { field: "trailer", expected: PAIR_TRAILER_LEN, found }),
        };
        Ok(PairCarried {
            ct0: fixed("ct0", ct0)?,
            tag0: fixed("tag0", tag0)?,
            ct1: fixed("ct1", ct1)?,
            tag1: fixed("tag1", tag1)?,
            trailer,
        })
    }
}

/// A one-input payment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaymentTransaction {
    pub root: Field,
    pub nullifier: Field,
    pub out0: Field,
    pub out1: Field,
    pub epoch: u32,
    /// The wire holds the city in 2 bytes; a larger id is refused where it is read, never narrowed (DW-2106).
    pub city: u16,
    pub fee: u64,
    pub owed: u64,
    pub carried: PairCarried,
    /// 512 B; empty only in a value read from statement bytes.
    pub proof: Vec<u8>,
}

impl PaymentTransaction {
    /// The statement's length on the wire: 239 B, or 1,039 B with the trailer.
    pub fn statement_len(&self) -> usize {
        PAIR_STATEMENT_LEN + self.carried.trailer_len()
    }

    /// The whole payment's size on the wire (the fee floor charges all of it, trailer included): 751 B, or 1,551 B with a trailer, for a proof of its length.
    pub fn wire_size(&self) -> u64 {
        (self.statement_len() + self.proof.len()) as u64
    }

    /// The compact-relay short id (D-22 item 6): the nullifier, unique among live payments of either shape (a nullifier never repeats, I-11).
    pub fn short_id(&self) -> Field {
        self.nullifier
    }

    /// The one nullifier it spends.
    pub fn nullifiers(&self) -> [Field; 1] {
        [self.nullifier]
    }

    /// The two output commitments, in leaf order (slot 0, slot 1).
    pub fn outputs(&self) -> [Field; 2] {
        [self.out0, self.out1]
    }

    /// The flag: 1 iff the payment carries the handshake trailer.
    pub fn flag(&self) -> u8 {
        u8::from(self.carried.trailer.is_some())
    }

    /// A payment from the fields of a message (proto) and its proof: the city is checked against its 2-byte width (never narrowed, DW-2106), every length by
    /// name, and the result is run through the canonical encoding and back ([`PaymentTransaction::into_canonical`]), so every other check is the binary decode's own.
    pub fn from_message_parts(m: MessageParts<'_>, proof: Vec<u8>) -> Result<Self, WireError> {
        PaymentTransaction {
            root: field_from_slice("root", m.root)?,
            nullifier: field_from_slice("nullifier", m.nullifier)?,
            out0: field_from_slice("out0", m.out0)?,
            out1: field_from_slice("out1", m.out1)?,
            epoch: m.epoch,
            city: city_to_wire("city", m.city)?,
            fee: m.fee,
            owed: m.owed,
            carried: PairCarried::from_message_parts(m.ct0, m.tag0, m.ct1, m.tag1, m.trailer)?,
            proof,
        }
        .into_canonical()
    }

    /// Everything except the proof: 239 B, or 1,039 B with the trailer. The one definition of the layout.
    pub fn to_statement_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.statement_len());
        out.extend_from_slice(&self.root);
        out.extend_from_slice(&self.nullifier);
        out.extend_from_slice(&self.out0);
        out.extend_from_slice(&self.out1);
        out.extend_from_slice(&self.epoch.to_le_bytes());
        out.extend_from_slice(&self.city.to_le_bytes());
        out.extend_from_slice(&self.fee.to_le_bytes());
        out.extend_from_slice(&self.owed.to_le_bytes());
        self.carried.write(&mut out);
        out
    }

    /// The canonical encoding. It does not check that a field element is canonical (decoding does, and a test needs to be able to write the bad bytes).
    pub fn to_wire_bytes(&self) -> Result<Vec<u8>, WireError> {
        check_proof_len(&self.proof)?;
        let mut out = self.to_statement_bytes();
        out.extend_from_slice(&self.proof);
        Ok(out)
    }

    /// Refuses whatever [`PaymentTransaction::from_wire_bytes`] would refuse, by the same code: what an encoder calls before it writes a payment out (a block's
    /// `to_bytes`, the outbound message conversions), so a node never sends what it would itself refuse to read (DW-2102).
    pub fn check_canonical(&self) -> Result<(), WireError> {
        Self::from_wire_bytes(&self.to_wire_bytes()?).map(|_| ())
    }

    /// Runs a payment built from a message (proto) through the canonical encoding and back, so that it passes every check a binary decode makes by the same
    /// code, with no second implementation of the rules to drift (DW-2102).
    pub fn into_canonical(self) -> Result<Self, WireError> {
        Self::from_wire_bytes(&self.to_wire_bytes()?)
    }

    /// Decodes one payment: 751 B (flag 0) or 1,551 B (flag 1), and nothing else. Byte 0 first, then the flag and the length, then the proof's own codec,
    /// then the four field elements. Nothing here calls a verifier.
    pub fn from_wire_bytes(bytes: &[u8]) -> Result<Self, WireError> {
        let (statement, proof) = split_wire(bytes, FLAG_AT_ONE, true)?;
        let mut tx = Self::from_statement_bytes(statement)?;
        tx.proof = proof.to_vec();
        Ok(tx)
    }

    /// [`PaymentTransaction::from_wire_bytes`] without the proof's codec check (DW-2111): byte 0, the flag, the length and the field elements are checked, the
    /// proof is kept as bytes. **The caller must call [`PaymentTransaction::check_proof_encoding`] before it relies on the proof**; the validator does, after its
    /// cheap checks and before the statement words. A block's decode never uses this.
    pub fn from_wire_bytes_deferring_proof(bytes: &[u8]) -> Result<Self, WireError> {
        let (statement, proof) = split_wire(bytes, FLAG_AT_ONE, false)?;
        let mut tx = Self::from_statement_bytes(statement)?;
        tx.proof = proof.to_vec();
        Ok(tx)
    }

    /// The proof's own codec check (one legal encoding): the half of decoding [`PaymentTransaction::from_wire_bytes_deferring_proof`] left out.
    pub fn check_proof_encoding(&self) -> Result<(), WireError> {
        decode_proof_bytes(&self.proof)
    }

    /// From the statement bytes a pruned record keeps (239 B, or 1,039 B with the trailer). The result has NO proof and cannot be encoded or verified.
    pub fn from_statement_bytes(bytes: &[u8]) -> Result<Self, WireError> {
        check_shape(bytes, FLAG_AT_ONE, 0)?;
        let mut r = Reader { rest: bytes };
        let (root, nullifier, out0, out1) = (r.array(), r.array(), r.array(), r.array());
        check_fields(&[("root", &root), ("nullifier", &nullifier), ("out0", &out0), ("out1", &out1)])?;
        Ok(PaymentTransaction {
            root,
            nullifier,
            out0,
            out1,
            epoch: r.u32(),
            city: r.u16(),
            fee: r.u64(),
            owed: r.u64(),
            carried: PairCarried::read(&mut r),
            proof: Vec::new(),
        })
    }

    /// The ten public inputs, in the order of `circuits/plonk/REGISTRY.md` section 9: `root, nullifier, out0, out1, epoch, city, fee, owed, ct0, ct1`.
    /// The two digests, and the `h` that slot 0's absorbs, are derived here from the bytes this payment carries.
    pub fn statement_words(&self) -> Result<[Field; PAIR_PUBLIC_INPUTS], WireError> {
        let [ct0, ct1] = self.carried.digests()?;
        Ok([
            self.root,
            self.nullifier,
            self.out0,
            self.out1,
            from_u64(u64::from(self.epoch)),
            from_u64(u64::from(self.city)),
            from_u64(self.fee),
            from_u64(self.owed),
            ct0,
            ct1,
        ])
    }

    /// The transaction id, under the process-wide network setting ([`transaction_id_of_wire_bytes`]).
    pub fn transaction_id(&self) -> Result<FixedHash, WireError> {
        self.transaction_id_for_network(Network::get_current_or_user_setting_or_default())
    }

    /// The transaction id for a network ([`transaction_id_of_wire_bytes`]).
    pub fn transaction_id_for_network(&self, network: Network) -> Result<FixedHash, WireError> {
        Ok(transaction_id_of_wire_bytes(network, &self.to_wire_bytes()?))
    }
}

/// Which of a two-input payment's two tuples a refusal names (the I/O matrix: "tuple named").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TupleSlot {
    A,
    B,
}

/// A two-input payment. The two nullifiers have ONE order, strictly ascending (D-813 item 3, DW-2104): the order is a validity rule
/// (`PaymentValidator::validate_two_input`), not the codec's, so either order is written and read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TwoInputPayment {
    pub root: Field,
    /// The smaller nullifier (strictly below `nf_b` as 32-byte big-endian values, D-813): the note in slot a.
    pub nf_a: Field,
    pub nf_b: Field,
    pub out0: Field,
    pub out1: Field,
    pub epoch: u32,
    pub city_a: u16,
    pub owed_a: u64,
    pub city_b: u16,
    pub owed_b: u64,
    pub fee: u64,
    pub carried: PairCarried,
    /// 512 B; empty only in a value read from statement bytes.
    pub proof: Vec<u8>,
}

impl TwoInputPayment {
    /// The statement's length on the wire: 281 B, or 1,081 B with the trailer.
    pub fn statement_len(&self) -> usize {
        PAIR_TWO_INPUT_STATEMENT_LEN + self.carried.trailer_len()
    }

    /// The whole payment's size on the wire (the fee floor charges all of it): 793 B, or 1,593 B with a trailer, for a proof of its length.
    pub fn wire_size(&self) -> u64 {
        (self.statement_len() + self.proof.len()) as u64
    }

    /// The two nullifiers, in slot order (a, b).
    pub fn nullifiers(&self) -> [Field; 2] {
        [self.nf_a, self.nf_b]
    }

    /// The two output commitments, in leaf order (slot 0, slot 1).
    pub fn outputs(&self) -> [Field; 2] {
        [self.out0, self.out1]
    }

    /// The flag: 1 iff the payment carries the handshake trailer.
    pub fn flag(&self) -> u8 {
        u8::from(self.carried.trailer.is_some())
    }

    /// The two published `(city, owed)` tuples (K-2 as amended by D-234 section 4 and D-904: no age), in slot order.
    pub fn tuples(&self) -> [(TupleSlot, u32, u64); 2] {
        [(TupleSlot::A, u32::from(self.city_a), self.owed_a), (TupleSlot::B, u32::from(self.city_b), self.owed_b)]
    }

    /// D-813 item 3 (DW-2104): the nullifiers are STRICTLY ascending as 32-byte big-endian values (a byte-wise comparison of equal-length big-endian strings is
    /// the numeric one). Equal nullifiers are not ascending.
    pub fn nullifiers_are_canonical(&self) -> bool {
        self.nf_a < self.nf_b
    }

    /// The compact-relay short id (D-22 item 6): the first nullifier, unique among live payments of either shape (a nullifier never repeats, I-11).
    pub fn short_id(&self) -> Field {
        self.nf_a
    }

    /// Everything except the proof: 281 B, or 1,081 B with the trailer.
    pub fn to_statement_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.statement_len());
        out.extend_from_slice(&self.root);
        out.extend_from_slice(&self.nf_a);
        out.extend_from_slice(&self.nf_b);
        out.extend_from_slice(&self.out0);
        out.extend_from_slice(&self.out1);
        out.extend_from_slice(&self.epoch.to_le_bytes());
        out.extend_from_slice(&self.city_a.to_le_bytes());
        out.extend_from_slice(&self.owed_a.to_le_bytes());
        out.extend_from_slice(&self.city_b.to_le_bytes());
        out.extend_from_slice(&self.owed_b.to_le_bytes());
        out.extend_from_slice(&self.fee.to_le_bytes());
        self.carried.write(&mut out);
        out
    }

    /// The canonical encoding. It does not check that a field element is canonical (decoding does).
    pub fn to_wire_bytes(&self) -> Result<Vec<u8>, WireError> {
        check_proof_len(&self.proof)?;
        let mut out = self.to_statement_bytes();
        out.extend_from_slice(&self.proof);
        Ok(out)
    }

    /// Refuses whatever [`TwoInputPayment::from_wire_bytes`] would refuse, by the same code (DW-2102).
    pub fn check_canonical(&self) -> Result<(), WireError> {
        Self::from_wire_bytes(&self.to_wire_bytes()?).map(|_| ())
    }

    /// As [`PaymentTransaction::into_canonical`].
    pub fn into_canonical(self) -> Result<Self, WireError> {
        Self::from_wire_bytes(&self.to_wire_bytes()?)
    }

    /// Decodes one payment: 793 B (flag 0) or 1,593 B (flag 1), and nothing else.
    pub fn from_wire_bytes(bytes: &[u8]) -> Result<Self, WireError> {
        let (statement, proof) = split_wire(bytes, FLAG_AT_TWO, true)?;
        let mut tx = Self::from_statement_bytes(statement)?;
        tx.proof = proof.to_vec();
        Ok(tx)
    }

    /// As [`PaymentTransaction::from_wire_bytes_deferring_proof`] (DW-2111).
    pub fn from_wire_bytes_deferring_proof(bytes: &[u8]) -> Result<Self, WireError> {
        let (statement, proof) = split_wire(bytes, FLAG_AT_TWO, false)?;
        let mut tx = Self::from_statement_bytes(statement)?;
        tx.proof = proof.to_vec();
        Ok(tx)
    }

    /// The proof's own codec check (see [`PaymentTransaction::check_proof_encoding`]).
    pub fn check_proof_encoding(&self) -> Result<(), WireError> {
        decode_proof_bytes(&self.proof)
    }

    /// From the statement bytes a pruned record keeps (281 B, or 1,081 B with the trailer). The result has NO proof.
    pub fn from_statement_bytes(bytes: &[u8]) -> Result<Self, WireError> {
        check_shape(bytes, FLAG_AT_TWO, 0)?;
        let mut r = Reader { rest: bytes };
        let (root, nf_a, nf_b, out0, out1) = (r.array(), r.array(), r.array(), r.array(), r.array());
        check_fields(&[("root", &root), ("nf_a", &nf_a), ("nf_b", &nf_b), ("out0", &out0), ("out1", &out1)])?;
        Ok(TwoInputPayment {
            root,
            nf_a,
            nf_b,
            out0,
            out1,
            epoch: r.u32(),
            city_a: r.u16(),
            owed_a: r.u64(),
            city_b: r.u16(),
            owed_b: r.u64(),
            fee: r.u64(),
            carried: PairCarried::read(&mut r),
            proof: Vec::new(),
        })
    }

    /// The thirteen public inputs: `root, nf_a, nf_b, out0, out1, epoch, city_a, owed_a, city_b, owed_b, fee, ct0, ct1`.
    pub fn statement_words(&self) -> Result<[Field; PAIR_TWO_INPUT_PUBLIC_INPUTS], WireError> {
        let [ct0, ct1] = self.carried.digests()?;
        Ok([
            self.root,
            self.nf_a,
            self.nf_b,
            self.out0,
            self.out1,
            from_u64(u64::from(self.epoch)),
            from_u64(u64::from(self.city_a)),
            from_u64(self.owed_a),
            from_u64(u64::from(self.city_b)),
            from_u64(self.owed_b),
            from_u64(self.fee),
            ct0,
            ct1,
        ])
    }

    /// The transaction id for a network ([`two_input_transaction_id_of_wire_bytes`]).
    pub fn transaction_id_for_network(&self, network: Network) -> Result<FixedHash, WireError> {
        Ok(two_input_transaction_id_of_wire_bytes(network, &self.to_wire_bytes()?))
    }
}

/// `H(proof)`: Blake2b-256 of a payment's compressed proof bytes. What a pruned record keeps in place of the proof.
pub fn proof_digest(proof: &[u8]) -> [u8; 32] {
    Blake2b::<U32>::digest(proof).into()
}

/// The label of a one-input payment's transaction id.
const TRANSACTION_LABEL: &str = "agc_transaction";

fn id_of_parts(label: &'static str, network: Network, statement: &[u8], proof_digest: &[u8; 32]) -> FixedHash {
    let statement_digest: [u8; 32] = Blake2b::<U32>::digest(statement).into();
    DomainSeparatedConsensusHasher::<BlocksHashDomain, Blake2b<U32>>::new_with_network(label, network)
        .chain(&statement_digest)
        .chain(proof_digest)
        .finalize()
        .into()
}

/// The id from its two inputs: the statement bytes (trailer included) and `H(proof)`: `H(domain ‖ H(statement) ‖ H(proof))` (Story 13.9, D-225), under the
/// label `agc_transaction` and the network's byte. This and [`transaction_id_of_wire_bytes`] are the ONLY places a one-input id is computed.
pub fn transaction_id_of_parts(network: Network, statement: &[u8], proof_digest: &[u8; 32]) -> FixedHash {
    id_of_parts(TRANSACTION_LABEL, network, statement, proof_digest)
}

/// The two-input id from its two inputs, under its own label `agc_transaction.two_input` (a new list has its own label, D-222 item 1).
pub fn two_input_transaction_id_of_parts(network: Network, statement: &[u8], proof_digest: &[u8; 32]) -> FixedHash {
    id_of_parts(LABEL_TWO_INPUT_TRANSACTION, network, statement, proof_digest)
}

/// The id of an encoded one-input payment: the bytes split where the proof begins (512 B from the end, whatever the trailer), so a pruned record rebuilds it from
/// the statement and `H(proof)`.
pub fn transaction_id_of_wire_bytes(network: Network, wire: &[u8]) -> FixedHash {
    let (statement, proof) = wire.split_at(wire.len().saturating_sub(PROOF_LEN));
    transaction_id_of_parts(network, statement, &proof_digest(proof))
}

/// The two-input id: as [`transaction_id_of_wire_bytes`], under the two-input label.
pub fn two_input_transaction_id_of_wire_bytes(network: Network, wire: &[u8]) -> FixedHash {
    let (statement, proof) = wire.split_at(wire.len().saturating_sub(PROOF_LEN));
    two_input_transaction_id_of_parts(network, statement, &proof_digest(proof))
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("CARRIED_LEN", CARRIED_LEN.to_string()),
        ("FLAG_AT_ONE", FLAG_AT_ONE.to_string()),
        ("FLAG_AT_TWO", FLAG_AT_TWO.to_string()),
        ("TRANSACTION_LABEL", hex::encode(TRANSACTION_LABEL.as_bytes())),
    ]
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;
    use crate::validation::payment::{standin_proof, BN254_FR_MODULUS_BE};

    /// The vector files of the new statement (Story 17.26a): the expected public inputs. They hold no wire bytes, no flag and no trailer.
    const CASES_ONE: &str = include_str!("../../../../../../circuits/plonk/testdata/cases.json");
    const CASES_TWO: &str = include_str!("../../../../../../circuits/plonk/testdata/cases2.json");
    /// `circuits/plonk/REGISTRY.md` section 9's known answers of `h`: flag 0, and flag 1 with 800 bytes of pattern 7.
    const H_FLAG_0: &str = "0x035d39663f7cbb3a470afd2d838bd2b02493b6f25157fd208cbd00463ca59592";
    const H_HANDSHAKE: &str = "0x0d12d0b1db8738bfa72fdc7bd330689c0dd30686fc06e0e82362601d5516104e";

    fn handshake() -> Box<[u8; PAIR_TRAILER_LEN]> {
        Box::new(std::array::from_fn(|i| ((i * 7 + 7) % 256) as u8))
    }

    fn carried(first: bool) -> PairCarried {
        PairCarried {
            ct0: [6; CT_LEN],
            tag0: [10, 11, 12, 13],
            ct1: [14; CT_LEN],
            tag1: [15, 16, 17, 18],
            trailer: first.then(handshake),
        }
    }

    fn one(first: bool) -> PaymentTransaction {
        PaymentTransaction {
            root: [1; 32],
            nullifier: [2; 32],
            out0: [4; 32],
            out1: [5; 32],
            epoch: 0x0102_0304,
            city: 12_345,
            fee: u64::MAX,
            owed: 7,
            carried: carried(first),
            proof: standin_proof(&[[0u8; 32]; PAIR_PUBLIC_INPUTS]),
        }
    }

    fn two(first: bool) -> TwoInputPayment {
        TwoInputPayment {
            root: [1; 32],
            nf_a: [2; 32],
            nf_b: [3; 32],
            out0: [4; 32],
            out1: [5; 32],
            epoch: 0x0102_0304,
            city_a: 12_345,
            owed_a: 7,
            city_b: 23_456,
            owed_b: 8,
            fee: u64::MAX,
            carried: carried(first),
            proof: standin_proof(&[[0u8; 32]; PAIR_TWO_INPUT_PUBLIC_INPUTS]),
        }
    }

    /// Decode, then the statement words: what a node would do with the bytes before any proof check.
    type Decode = fn(&[u8]) -> Result<Vec<Field>, WireError>;

    fn decode_one(b: &[u8]) -> Result<Vec<Field>, WireError> {
        Ok(PaymentTransaction::from_wire_bytes(b)?.statement_words()?.to_vec())
    }

    fn decode_two(b: &[u8]) -> Result<Vec<Field>, WireError> {
        Ok(TwoInputPayment::from_wire_bytes(b)?.statement_words()?.to_vec())
    }

    struct Shape4 {
        wire: Vec<u8>,
        flag_at: usize,
        len: usize,
        other_flag_len: usize,
        two_inputs: bool,
        decode: Decode,
    }

    fn four() -> Vec<Shape4> {
        let mut out = Vec::new();
        for (first, len, other) in [(false, 751, 1_551), (true, 1_551, 751)] {
            let wire = one(first).to_wire_bytes().unwrap();
            out.push(Shape4 { wire, flag_at: 150, len, other_flag_len: other, two_inputs: false, decode: decode_one });
        }
        for (first, len, other) in [(false, 793, 1_593), (true, 1_593, 793)] {
            let wire = two(first).to_wire_bytes().unwrap();
            out.push(Shape4 { wire, flag_at: 192, len, other_flag_len: other, two_inputs: true, decode: decode_two });
        }
        out
    }

    #[test]
    fn story_17_27_the_four_lengths_round_trip() {
        assert_eq!(
            [PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN],
            [751, 1_551, 793, 1_593]
        );
        for first in [false, true] {
            let extra = if first { 800 } else { 0 };
            let tx = one(first);
            let b = tx.to_wire_bytes().unwrap();
            assert_eq!(b.len(), 751 + extra);
            for (at, want) in [(0, &[1u8; 32][..]), (32, &[2; 32]), (64, &[4; 32]), (96, &[5; 32])] {
                assert_eq!(&b[at..at + 32], want);
            }
            assert_eq!(&b[128..132], &[4, 3, 2, 1]);
            assert_eq!(&b[132..134], &12_345u16.to_le_bytes());
            assert_eq!(&b[134..142], &u64::MAX.to_le_bytes());
            assert_eq!(&b[142..150], &7u64.to_le_bytes());
            assert_eq!(b[150], u8::from(first));
            assert_eq!(&b[151..191], &[6; 40]);
            assert_eq!(&b[191..195], &[10, 11, 12, 13]);
            assert_eq!(&b[195..235], &[14; 40]);
            assert_eq!(&b[235..239], &[15, 16, 17, 18]);
            if first {
                assert_eq!(&b[239..1_039], handshake().as_slice());
            }
            assert_eq!(&b[239 + extra..], tx.proof.as_slice());
            let back = PaymentTransaction::from_wire_bytes(&b).unwrap();
            assert_eq!(back, tx);
            assert_eq!(back.to_wire_bytes().unwrap(), b);
            assert_eq!(tx.to_statement_bytes(), b[..239 + extra]);
            let pruned = PaymentTransaction::from_statement_bytes(&b[..239 + extra]).unwrap();
            assert_eq!(pruned, PaymentTransaction { proof: Vec::new(), ..tx.clone() });
            assert_eq!(
                pruned.to_wire_bytes(),
                Err(WireError::Proof(agc_plonk_verifier::Error::ProofLength { got: 0 }))
            );

            let tx = two(first);
            let b = tx.to_wire_bytes().unwrap();
            assert_eq!(b.len(), 793 + extra);
            for (at, want) in [(0, 1u8), (32, 2), (64, 3), (96, 4), (128, 5)] {
                assert_eq!(&b[at..at + 32], &[want; 32]);
            }
            assert_eq!(&b[160..164], &[4, 3, 2, 1]);
            assert_eq!(&b[164..166], &12_345u16.to_le_bytes());
            assert_eq!(&b[166..174], &7u64.to_le_bytes());
            assert_eq!(&b[174..176], &23_456u16.to_le_bytes());
            assert_eq!(&b[176..184], &8u64.to_le_bytes());
            assert_eq!(&b[184..192], &u64::MAX.to_le_bytes());
            assert_eq!(b[192], u8::from(first));
            assert_eq!(&b[193..233], &[6; 40]);
            assert_eq!(&b[233..237], &[10, 11, 12, 13]);
            assert_eq!(&b[237..277], &[14; 40]);
            assert_eq!(&b[277..281], &[15, 16, 17, 18]);
            if first {
                assert_eq!(&b[281..1_081], handshake().as_slice());
            }
            assert_eq!(&b[281 + extra..], tx.proof.as_slice());
            assert_eq!(TwoInputPayment::from_wire_bytes(&b).unwrap(), tx);
            assert_eq!(tx.to_statement_bytes(), b[..281 + extra]);
            let pruned = TwoInputPayment::from_statement_bytes(&b[..281 + extra]).unwrap();
            assert_eq!(pruned, TwoInputPayment { proof: Vec::new(), ..tx.clone() });

            // The order of the nullifiers is a validity rule (D-813), not the codec's: either order is written and read.
            let swapped = TwoInputPayment { nf_a: tx.nf_b, nf_b: tx.nf_a, ..tx.clone() };
            assert_eq!(TwoInputPayment::from_wire_bytes(&swapped.to_wire_bytes().unwrap()).unwrap(), swapped);
        }
    }

    #[test]
    fn story_17_27_every_other_length_flag_and_trailing_byte_is_refused() {
        for s in four() {
            assert_eq!(s.wire.len(), s.len);
            assert!((s.decode)(&s.wire).is_ok());
            for len in (0usize..=1_700).filter(|&l| l != s.len) {
                let mut b = s.wire.clone();
                b.resize(len, 0);
                let want = if len <= s.flag_at {
                    WireError::NoFlag { flag_at: s.flag_at, found: len }
                } else {
                    WireError::WrongLength { expected: s.len, found: len }
                };
                assert_eq!((s.decode)(&b), Err(want), "{} bytes cut or padded to {len}", s.len);
            }
            // One trailing byte, of any value.
            for extra in [0u8, 1, 0xFF] {
                let mut b = s.wire.clone();
                b.push(extra);
                assert_eq!((s.decode)(&b), Err(WireError::WrongLength { expected: s.len, found: s.len + 1 }));
            }
            // Every flag but 0 and 1.
            for flag in 2..=255u8 {
                let mut b = s.wire.clone();
                b[s.flag_at] = flag;
                assert_eq!((s.decode)(&b), Err(WireError::BadFlag { flag }));
            }
            // The other legal flag, over the same bytes: the length no longer fits it.
            let mut b = s.wire.clone();
            b[s.flag_at] ^= 1;
            assert_eq!((s.decode)(&b), Err(WireError::WrongLength { expected: s.other_flag_len, found: s.len }));
            // D-222's reserved range of byte 0, first, whatever follows.
            for b0 in RESERVED_BYTE0_MIN..=0xFF {
                for mut v in [s.wire.clone(), s.wire[..100].to_vec(), vec![0xFF; 6_920], vec![0]] {
                    v[0] = b0;
                    assert_eq!((s.decode)(&v), Err(WireError::ReservedRange { byte: b0 }));
                }
            }
            // The proof's own codec: an uncompressed point flag in its first slot.
            let mut b = s.wire.clone();
            b[s.len - PROOF_LEN] &= 0x3F;
            assert!(matches!((s.decode)(&b), Err(WireError::Proof(_))), "{}", s.len);
            // Neither shape reads the other's bytes.
            let other: Decode = if s.two_inputs { decode_one } else { decode_two };
            assert!(other(&s.wire).is_err(), "{} bytes read as the other shape", s.len);

            // The statement reader (a pruned record) refuses the same things.
            let statement = &s.wire[..s.len - PROOF_LEN];
            let read = |b: &[u8]| -> Result<(), WireError> {
                if s.two_inputs {
                    TwoInputPayment::from_statement_bytes(b).map(|_| ())
                } else {
                    PaymentTransaction::from_statement_bytes(b).map(|_| ())
                }
            };
            let n = statement.len();
            assert_eq!(read(statement), Ok(()));
            assert_eq!(read(&statement[..n - 1]), Err(WireError::WrongLength { expected: n, found: n - 1 }));
            assert_eq!(read(&s.wire[..n + 1]), Err(WireError::WrongLength { expected: n, found: n + 1 }));
            assert_eq!(read(&statement[..s.flag_at]), Err(WireError::NoFlag { flag_at: s.flag_at, found: s.flag_at }));
            let mut b = statement.to_vec();
            b[s.flag_at] = 2;
            assert_eq!(read(&b), Err(WireError::BadFlag { flag: 2 }));
        }
        // The two encodings of before Story 24.7a (778 B and 822 B, history) are refused by both new decoders.
        for len in [778usize, 822] {
            let mut b = vec![0u8; len];
            b[0] = 1;
            assert!(decode_one(&b).is_err() && decode_two(&b).is_err(), "{len}");
        }
        // The encoder refuses a proof of the wrong length.
        for got in [0usize, 511, 513] {
            let mut tx = one(false);
            tx.proof.resize(got, 0);
            let mut tx2 = two(true);
            tx2.proof.resize(got, 0);
            let want = WireError::Proof(agc_plonk_verifier::Error::ProofLength { got });
            assert_eq!(tx.to_wire_bytes(), Err(want.clone()));
            assert_eq!(tx2.to_wire_bytes(), Err(want));
        }
    }

    #[test]
    fn story_17_27_a_field_at_or_above_the_modulus_is_refused() {
        let mut above = BN254_FR_MODULUS_BE;
        above[31] += 1;
        let mut below = BN254_FR_MODULUS_BE;
        below[31] -= 1;
        for s in four() {
            let fields: &[(&str, usize)] = if s.two_inputs {
                &[("root", 0), ("nf_a", 32), ("nf_b", 64), ("out0", 96), ("out1", 128)]
            } else {
                &[("root", 0), ("nullifier", 32), ("out0", 64), ("out1", 96)]
            };
            for &(field, at) in fields {
                for value in [BN254_FR_MODULUS_BE, above, [0xFF; 32]] {
                    // Byte 0 above 0x30 is the reserved range, which is refused first.
                    if at == 0 && value[0] >= RESERVED_BYTE0_MIN {
                        continue;
                    }
                    let mut b = s.wire.clone();
                    b[at..at + 32].copy_from_slice(&value);
                    assert_eq!((s.decode)(&b), Err(WireError::NonCanonicalField { field }), "{field} of {}", s.len);
                }
                let mut b = s.wire.clone();
                b[at..at + 32].copy_from_slice(&below);
                assert!((s.decode)(&b).is_ok(), "r - 1 is a field element: {field} of {}", s.len);
            }
        }
    }

    fn unhex(s: &str) -> Vec<u8> {
        hex::decode(s.strip_prefix("0x").unwrap_or(s)).expect("hex")
    }

    fn array<const N: usize>(w: &Value, key: &str) -> [u8; N] {
        unhex(w[key].as_str().expect(key)).try_into().expect(key)
    }

    fn number<T: std::str::FromStr>(w: &Value, key: &str) -> T
    where T::Err: std::fmt::Debug {
        w[key].as_str().expect(key).parse().expect(key)
    }

    fn carried_of(w: &Value) -> PairCarried {
        let trailer = match w["trailer_hash"].as_str().expect("trailer_hash") {
            H_FLAG_0 => None,
            H_HANDSHAKE => Some(handshake()),
            other => panic!("a trailer hash with no known preimage: {other}"),
        };
        PairCarried {
            ct0: array(w, "cipher0"),
            tag0: array(w, "tag0"),
            ct1: array(w, "cipher1"),
            tag1: array(w, "tag1"),
            trailer,
        }
    }

    /// The accept cases whose `trailer_hash` is the hash of a `flag || trailer`: all but the one that holds the hash of no bytes, excluded by name.
    fn accepted(file: &str, order: &[&str], excluded: usize) -> Vec<Value> {
        let v: Value = serde_json::from_str(file).expect("the vector file");
        let public: Vec<&str> = v["layout"]["public_inputs"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        assert_eq!(public, order);
        let all: Vec<Value> = v["cases"].as_array().unwrap().iter().filter(|c| c["expect"] == "accept").cloned().collect();
        let kept: Vec<Value> = all.iter().filter(|c| c["name"] != "trailer_hash_p_minus_1").cloned().collect();
        assert_eq!(all.len() - kept.len(), excluded);
        kept
    }

    fn words_of(w: &Value, order: &[&str]) -> Vec<Field> {
        order
            .iter()
            .map(|key| {
                let s = w[*key].as_str().expect(key);
                if s.starts_with("0x") {
                    array(w, key)
                } else {
                    from_u64(number(w, key))
                }
            })
            .collect()
    }

    #[test]
    fn story_17_27_the_statement_words_equal_the_vector_files_public_inputs() {
        let order = ["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"];
        let cases = accepted(CASES_ONE, &order, 1);
        assert_eq!(cases.len(), 30);
        let mut lengths = std::collections::BTreeSet::new();
        for case in &cases {
            let w = &case["w"];
            let tx = PaymentTransaction {
                root: array(w, "root"),
                nullifier: array(w, "nullifier"),
                out0: array(w, "out0"),
                out1: array(w, "out1"),
                epoch: number(w, "epoch"),
                city: number(w, "city"),
                fee: number(w, "fee"),
                owed: number(w, "owed"),
                carried: carried_of(w),
                proof: standin_proof(&[[0u8; 32]; PAIR_PUBLIC_INPUTS]),
            };
            let wire = tx.to_wire_bytes().unwrap();
            lengths.insert(wire.len());
            assert_eq!(decode_one(&wire).unwrap(), words_of(w, &order), "{}", case["name"]);
        }
        assert_eq!(lengths.into_iter().collect::<Vec<_>>(), [751, 1_551]);

        let order = ["root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"];
        let cases = accepted(CASES_TWO, &order, 0);
        assert_eq!(cases.len(), 13);
        let mut lengths = std::collections::BTreeSet::new();
        for case in &cases {
            let w = &case["w"];
            let tx = TwoInputPayment {
                root: array(w, "root"),
                nf_a: array(w, "nf_a"),
                nf_b: array(w, "nf_b"),
                out0: array(w, "out0"),
                out1: array(w, "out1"),
                epoch: number(w, "epoch"),
                city_a: number(w, "city_a"),
                owed_a: number(w, "owed_a"),
                city_b: number(w, "city_b"),
                owed_b: number(w, "owed_b"),
                fee: number(w, "fee"),
                carried: carried_of(w),
                proof: standin_proof(&[[0u8; 32]; PAIR_TWO_INPUT_PUBLIC_INPUTS]),
            };
            let wire = tx.to_wire_bytes().unwrap();
            lengths.insert(wire.len());
            assert_eq!(decode_two(&wire).unwrap(), words_of(w, &order), "{}", case["name"]);
        }
        assert_eq!(lengths.into_iter().collect::<Vec<_>>(), [793, 1_593]);
    }

    /// D-907 item 4: no unbound byte. For each of the four lengths, changing any one statement byte is refused or changes a statement word.
    #[test]
    fn story_17_27_every_statement_byte_changes_a_statement_word_or_is_refused() {
        for s in four() {
            let words = (s.decode)(&s.wire).unwrap();
            let mut changed_a_word = 0;
            for at in 0..s.len - PROOF_LEN {
                for mask in [0x01u8, 0x80, 0xFF] {
                    let mut b = s.wire.clone();
                    b[at] ^= mask;
                    if let Ok(got) = (s.decode)(&b) {
                        assert_ne!(got, words, "byte {at} of the {} B payment, mask {mask:#04x}, is bound by no word", s.len);
                        changed_a_word += 1;
                    }
                }
            }
            // The control: nearly every change is read and changes a word, so the loop is not passing by refusing everything.
            assert!(changed_a_word > 2 * (s.len - PROOF_LEN), "{changed_a_word}");
        }
        // The whole trailer stripped, added or replaced (D-901 item 1): each well formed, each another `ct0`, and nothing else moves.
        let plain = one(false).statement_words().unwrap();
        let first = one(true).statement_words().unwrap();
        let mut other = one(true);
        other.carried.trailer = Some(Box::new([0; PAIR_TRAILER_LEN]));
        let other = other.statement_words().unwrap();
        for (a, b) in [(plain, first), (plain, other), (first, other)] {
            assert_ne!(a[8], b[8]);
            assert_eq!(a[..8], b[..8]);
            assert_eq!(a[9], b[9]);
        }
        let (plain, first) = (two(false).statement_words().unwrap(), two(true).statement_words().unwrap());
        assert_ne!(plain[11], first[11]);
        assert_eq!(plain[..11], first[..11]);
        assert_eq!(plain[12], first[12]);
    }

    #[test]
    fn story_17_27_the_id_splits_where_the_proof_begins() {
        let net = Network::LocalNet;
        for s in four() {
            let split = s.len - PROOF_LEN;
            let (of_wire, of_parts): (fn(Network, &[u8]) -> FixedHash, fn(Network, &[u8], &[u8; 32]) -> FixedHash) =
                if s.two_inputs {
                    (two_input_transaction_id_of_wire_bytes, two_input_transaction_id_of_parts)
                } else {
                    (transaction_id_of_wire_bytes, transaction_id_of_parts)
                };
            let id = of_wire(net, &s.wire);
            assert_eq!(id, of_parts(net, &s.wire[..split], &proof_digest(&s.wire[split..])), "{}", s.len);
            assert_ne!(id, of_wire(Network::MainNet, &s.wire), "the network byte");
            let (method, rebuilt) = if s.two_inputs {
                let tx = TwoInputPayment::from_wire_bytes(&s.wire).unwrap();
                let pruned = TwoInputPayment::from_statement_bytes(&s.wire[..split]).unwrap();
                (tx.transaction_id_for_network(net).unwrap(), pruned.to_statement_bytes())
            } else {
                let tx = PaymentTransaction::from_wire_bytes(&s.wire).unwrap();
                let pruned = PaymentTransaction::from_statement_bytes(&s.wire[..split]).unwrap();
                (tx.transaction_id_for_network(net).unwrap(), pruned.to_statement_bytes())
            };
            assert_eq!(method, id);
            // A pruned record keeps the statement (the trailer in it) and `H(proof)`, and rebuilds the id.
            assert_eq!(of_parts(net, &rebuilt, &proof_digest(&s.wire[split..])), id);
            // The first and the last byte of the statement and of the proof are each in the id.
            for at in [0, s.flag_at, split - 1, split, s.len - 1] {
                let mut b = s.wire.clone();
                b[at] ^= 1;
                assert_ne!(of_wire(net, &b), id, "byte {at} of {}", s.len);
            }
        }
        // The two shapes' labels differ.
        let wire = one(false).to_wire_bytes().unwrap();
        assert_ne!(transaction_id_of_wire_bytes(net, &wire), two_input_transaction_id_of_wire_bytes(net, &wire));
    }
}

/// Story 26.9: the shape checks every wire passes before any field is read, and the id of its parts.
pub(crate) fn kat_wire_shapes(k: &mut crate::blocks::genesis_kats::Kat, one: &[u8], two: &[u8]) {
    for (wire, flag_at, after) in [(one, FLAG_AT_ONE, PROOF_LEN), (two, FLAG_AT_TWO, PROOF_LEN)] {
        for flag in [0u8, 1, 2] {
            let mut bytes = wire.to_vec();
            bytes[flag_at] = flag;
            k.flag(check_shape(&bytes, flag_at, after).is_ok());
            k.flag(PaymentTransaction::from_wire_bytes(&bytes).is_ok());
            k.flag(TwoInputPayment::from_wire_bytes(&bytes).is_ok());
        }
        for len in [0, flag_at, wire.len() - 1, wire.len(), wire.len() + 1] {
            let mut bytes = wire.to_vec();
            bytes.resize(len, 0);
            k.flag(check_shape(&bytes, flag_at, after).is_ok());
        }
    }
    for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        k.bytes(id_of_parts("agc-kat", network, one, &[0x81; 32]).as_slice());
    }
}
