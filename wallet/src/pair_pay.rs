//! ⭐ **Story 24.7a (D-904, D-907, D-909): THE wallet's payment.** The bytes, public inputs and witness JSON of the pair-key payment in both shapes, the reader of those
//! bytes, and the builders that choose the notes, make the outputs, prove and write the payment. `[CANDIDATE]`: nothing here is audited (I-9). It replaced
//! `plonk_pay.rs` (the 778 B and 822 B payments of D-234) at the cutover: no old format survives in the wallet.
//!
//! ```text
//! one input:  root 32 | nullifier 32 | out0 32 | out1 32 | epoch 4 | city 2 | fee 8 | owed 8
//!             | flag 1 | ct0 40 | tag0 4 | ct1 40 | tag1 4 | trailer 800 if the flag is 1 | proof 512               751 or 1,551 B
//! two inputs: root | nf_a | nf_b | out0 | out1 | epoch 4 | city_a 2 | owed_a 8 | city_b 2 | owed_b 8 | fee 8
//!             | flag 1 | ct0 40 | tag0 4 | ct1 40 | tag1 4 | trailer 800 if the flag is 1 | proof 512               793 or 1,593 B
//! ```
//!
//! Integers little-endian, field elements big-endian. **No age and no `k` is on the wire** (D-837 item 1, D-904): they are private witnesses, and `owed` is public.
//! The outputs are two SLOTS, 0 and 1, never a recipient's and a change: the circuit binds neither to a key, so **the wallet's own rule is what keeps the change**
//! (DW-2100, DW-2101): the change is committed to the SPENT NOTE's own key, in whichever slot, and sealed under the wallet's change secret, which no one holding only
//! `sk` or `sk_C` has. ⭐ **Which slot holds the change is the wallet's coin (Story 22.3, D-837 item 2): [`choose_slot`] draws it for each payment, one unbiased bit from the
//! operating system's generator, so the slot labels neither output;** the roles come back by name (`recipient_commitment`, `change_commitment`, `change_note`) and the wallet's scan
//! tries every output against both of its tags. The trailer of a first payment belongs to the PAYMENT: slot 0's digest absorbs its hash whichever role slot 0 has. A pre-prove self-check runs this wallet's own scan rule over the payment before it is proved, and refuses a payment whose change it would not find.
//! The writer refuses what the node refuses (DW-2110) and orders a pair's nullifiers with their cities, owed and inputs together (DW-2104, D-813).
use crate::enc::note_r;
use crate::hash::{from_u64, Field, HashError, Hasher};
use crate::keys::{Address, Keys};
use crate::note::Note;
use crate::pair::{open_change, seal_change, seal_change_nobody_holds, PairAddress, PairOutput, CT_LEN, RECIPIENT_TAG_LEN, TRAILER_LEN};
use crate::pair_state::{PairTx, Payee, Payer};
use crate::plonk_prover::{Figures, PlonkProve, Witness};
use crate::send::{
    fee_for_size, fresh_rseed, owed_for, root_through, select_note_with, BuiltPayment, CityDraw, Membership, Paid, PaymentRequest, SelectPolicy, Selection, SendError, SpendSettings,
    MAX_AGE, ROSTER_SIZE, TREE_DEPTH,
};
use crate::view::k_table;
use agc_plonk_verifier::{verify, VerifyingKey, PROOF_LEN};
use phase1_math::k_tree::{FrozenKTree, K_TREE_DEPTH};
use std::sync::OnceLock;
use zeroize::Zeroizing;

const _: () = assert!(TRAILER_LEN == agc_poseidon2::HANDSHAKE_TRAILER_LEN && RECIPIENT_TAG_LEN == agc_poseidon2::PAIR_TAG_LEN);

/// The flag and the two outputs' ciphertexts and tags.
const CARRIED_LEN: usize = 1 + 2 * (CT_LEN + RECIPIENT_TAG_LEN);
/// Before the trailer and the proof: one input, 239 B.
pub const STATEMENT_LEN: usize = 4 * 32 + 4 + 2 + 8 + 8 + CARRIED_LEN;
/// Before the trailer and the proof: two inputs, 281 B.
pub const STATEMENT_LEN_2: usize = 5 * 32 + 4 + 2 * (2 + 8) + 8 + CARRIED_LEN;
const _: () = assert!(STATEMENT_LEN == 239 && STATEMENT_LEN_2 == 281);
/// A repeat payment with one input: 751 B.
pub const WIRE_LEN: usize = STATEMENT_LEN + PROOF_LEN;
/// A first payment (flag 1) with one input: 1,551 B.
pub const WIRE_LEN_FIRST: usize = WIRE_LEN + TRAILER_LEN;
/// A repeat payment with two inputs: 793 B.
pub const WIRE_LEN_TWO: usize = STATEMENT_LEN_2 + PROOF_LEN;
/// A first payment with two inputs: 1,593 B.
pub const WIRE_LEN_TWO_FIRST: usize = WIRE_LEN_TWO + TRAILER_LEN;
const _: () = assert!(WIRE_LEN == 751 && WIRE_LEN_FIRST == 1_551 && WIRE_LEN_TWO == 793 && WIRE_LEN_TWO_FIRST == 1_593);

// Offsets, written out so a reorder fails a test rather than moving a field silently. One input.
pub const OFF_ROOT: usize = 0;
pub const OFF_NULLIFIER: usize = 32;
pub const OFF_OUT0: usize = 64;
pub const OFF_OUT1: usize = 96;
pub const OFF_EPOCH: usize = 128;
pub const OFF_CITY: usize = 132;
pub const OFF_FEE: usize = 134;
pub const OFF_OWED: usize = 142;
pub const OFF_FLAG: usize = 150;
pub const OFF_CT0: usize = 151;
pub const OFF_TAG0: usize = 191;
pub const OFF_CT1: usize = 195;
pub const OFF_TAG1: usize = 235;
pub const OFF_TRAILER: usize = 239;
// Two inputs.
pub const OFF2_ROOT: usize = 0;
pub const OFF2_NULLIFIER_A: usize = 32;
pub const OFF2_NULLIFIER_B: usize = 64;
pub const OFF2_OUT0: usize = 96;
pub const OFF2_OUT1: usize = 128;
pub const OFF2_EPOCH: usize = 160;
pub const OFF2_CITY_A: usize = 164;
pub const OFF2_OWED_A: usize = 166;
pub const OFF2_CITY_B: usize = 174;
pub const OFF2_OWED_B: usize = 176;
pub const OFF2_FEE: usize = 184;
pub const OFF2_FLAG: usize = 192;
pub const OFF2_CT0: usize = 193;
pub const OFF2_TAG0: usize = 233;
pub const OFF2_CT1: usize = 237;
pub const OFF2_TAG1: usize = 277;
pub const OFF2_TRAILER: usize = 281;
const _: () = assert!(OFF_FLAG == 4 * 32 + 4 + 2 + 8 + 8 && OFF_TRAILER == STATEMENT_LEN && OFF2_FLAG == 5 * 32 + 4 + 2 * (2 + 8) + 8 && OFF2_TRAILER == STATEMENT_LEN_2);

/// Which circuit a payment's bytes are of, by length alone (D-813: the four lengths are all different).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    One,
    Two,
}

/// The shape and whether it carries a handshake trailer (flag 1) of a payment of exactly `len` bytes; any other length is no payment.
pub fn shape_of_len(len: usize) -> Option<(Shape, bool)> {
    match len {
        WIRE_LEN => Some((Shape::One, false)),
        WIRE_LEN_FIRST => Some((Shape::One, true)),
        WIRE_LEN_TWO => Some((Shape::Two, false)),
        WIRE_LEN_TWO_FIRST => Some((Shape::Two, true)),
        _ => None,
    }
}

/// `0x31..=0xFF` as a payment's first byte is reserved (D-222): a field below the modulus starts at most `0x30`.
pub const BN254_FR_MODULUS_BE: [u8; 32] = [
    0x30, 0x64, 0x4e, 0x72, 0xe1, 0x31, 0xa0, 0x29, 0xb8, 0x50, 0x45, 0xb6, 0x81, 0x81, 0x58, 0x5d, 0x28, 0x33, 0xe8, 0x48, 0x79, 0xb9, 0x70, 0x91, 0x43, 0xe1, 0xf5, 0x93,
    0xf0, 0x00, 0x00, 0x01,
];

fn canonical(f: &Field) -> bool {
    f < &BN254_FR_MODULUS_BE
}

/// Why the writer refused: each is something the node would refuse too, found before a proof is spent on it.
#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum PairPayError {
    /// DW-1895: neither circuit refuses two equal output commitments; the block and the pool do, so the wallet never writes such a payment.
    #[error("EqualOutputs: the two output commitments are equal")]
    EqualOutputs,
    #[error("ProofLength: a proof is exactly {PROOF_LEN} bytes, got {0}")]
    ProofLength(usize),
    /// DW-2110: a field at or above the BN254 modulus (a public input, an output commitment): the node refuses it before anything else.
    #[error("NonCanonicalField: {0} is not below the BN254 scalar modulus")]
    NonCanonicalField(&'static str),
    /// DW-2110, DW-2104 (D-813 item 3): a two-input payment's nullifiers are equal or not strictly ascending as 32-byte big-endian values.
    #[error("NullifiersNotAscending: a two-input payment's nullifiers must be strictly ascending")]
    NullifiersNotAscending,
    #[error("Hash: {0}")]
    Hash(#[from] HashError),
}

/// What opens one output slot: the key it is committed to, its value and its blinding.
#[derive(Clone)]
pub struct Opening {
    pub pk: Field,
    pub value: u64,
    pub r: Field,
}

/// The private part of one spent note, as the circuit takes it.
#[derive(Clone)]
pub struct PairInput {
    pub amount: u64,
    pub r_in: Field,
    pub stamp: u32,
    pub index: u64,
    /// Siblings in the note tree, bottom level first.
    pub path: [Field; TREE_DEPTH],
    pub age: u32,
    /// The frozen table's entry for `age`, and its path in the `k` tree (`circuits/plonk/REGISTRY.md` section 8).
    pub k: u128,
    pub k_path: [Field; K_TREE_DEPTH],
}

/// A one-input payment of the new layout, without its proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairStatement {
    pub root: Field,
    pub nullifier: Field,
    pub epoch: u32,
    pub city: u16,
    pub fee: u64,
    pub owed: u64,
    pub out0: PairOutput,
    pub out1: PairOutput,
    /// The handshake trailer of a first payment; `None` is flag 0.
    pub trailer: Option<[u8; TRAILER_LEN]>,
}

/// A two-input payment of the new layout, without its proof.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairStatement2 {
    pub root: Field,
    pub nf_a: Field,
    pub nf_b: Field,
    pub epoch: u32,
    pub city_a: u16,
    pub owed_a: u64,
    pub city_b: u16,
    pub owed_b: u64,
    pub fee: u64,
    pub out0: PairOutput,
    pub out1: PairOutput,
    pub trailer: Option<[u8; TRAILER_LEN]>,
}

fn distinct(out0: &PairOutput, out1: &PairOutput) -> Result<(), PairPayError> {
    if out0.commitment == out1.commitment {
        return Err(PairPayError::EqualOutputs);
    }
    Ok(())
}

/// DW-2110: the field checks of the node's decode, run over what is about to be written. A byte 0 above `0x30` is a root at or above the modulus.
fn fields_ok(fields: &[(&'static str, &Field)]) -> Result<(), PairPayError> {
    match fields.iter().find(|(_, f)| !canonical(f)) {
        Some((name, _)) => Err(PairPayError::NonCanonicalField(name)),
        None => Ok(()),
    }
}

/// `h`, then slot 0's digest (which absorbs it) and slot 1's.
fn digests(out0: &PairOutput, out1: &PairOutput, trailer: Option<&[u8; TRAILER_LEN]>) -> Result<(Field, Field, Field), PairPayError> {
    let h = agc_poseidon2::trailer_hash(trailer).map_err(HashError::from)?;
    let ct0 = agc_poseidon2::pair_digest_slot0(&out0.ciphertext, &out0.tag, &h).map_err(HashError::from)?;
    let ct1 = agc_poseidon2::pair_digest_slot1(&out1.ciphertext, &out1.tag).map_err(HashError::from)?;
    Ok((h, ct0, ct1))
}

/// The flag and the two outputs' carried bytes, the trailer and the proof: what both shapes end with.
fn write_tail(wire: &mut Vec<u8>, out0: &PairOutput, out1: &PairOutput, trailer: Option<&[u8; TRAILER_LEN]>, proof: &[u8]) {
    wire.push(u8::from(trailer.is_some()));
    for out in [out0, out1] {
        wire.extend_from_slice(&out.ciphertext);
        wire.extend_from_slice(&out.tag);
    }
    if let Some(t) = trailer {
        wire.extend_from_slice(t);
    }
    wire.extend_from_slice(proof);
}

fn check_proof(proof: &[u8]) -> Result<(), PairPayError> {
    if proof.len() != PROOF_LEN {
        return Err(PairPayError::ProofLength(proof.len()));
    }
    Ok(())
}

fn plain_hex(f: &[u8]) -> String {
    f.iter().map(|b| format!("{b:02x}")).collect()
}

/// A field element, quoted.
fn fe(f: &Field) -> String {
    format!("\"0x{}\"", plain_hex(f))
}

/// A number, quoted and in decimal (never a leading zero: Go reads one as octal).
fn num(n: impl std::fmt::Display) -> String {
    format!("\"{n}\"")
}

fn list(v: &[Field]) -> String {
    v.iter().map(fe).collect::<Vec<_>>().join(",")
}

/// The members of one spent note, each name ending in `suffix` (empty, `_a` or `_b`). It holds no spend key.
fn input_members(i: &PairInput, suffix: &str) -> String {
    let s = suffix;
    format!(
        "\"amount{s}\":{},\"r_in{s}\":{},\"stamp{s}\":{},\"index{s}\":{},\"path{s}\":[{}],\"age{s}\":{},\"k{s}\":{},\"k_path{s}\":[{}]",
        num(i.amount),
        fe(&i.r_in),
        num(i.stamp),
        num(i.index),
        list(&i.path),
        num(i.age),
        num(i.k),
        list(&i.k_path),
    )
}

/// The members of the two outputs' openings and carried bytes, and `h`.
fn output_members(openings: &[Opening; 2], out0: &PairOutput, out1: &PairOutput, h: &Field) -> String {
    let [o0, o1] = openings;
    format!(
        "\"pk0\":{},\"v0\":{},\"r0\":{},\"pk1\":{},\"v1\":{},\"r1\":{},\"cipher0\":\"{}\",\"tag0\":\"{}\",\"cipher1\":\"{}\",\"tag1\":\"{}\",\"trailer_hash\":{}",
        fe(&o0.pk),
        num(o0.value),
        fe(&o0.r),
        fe(&o1.pk),
        num(o1.value),
        fe(&o1.r),
        plain_hex(&out0.ciphertext),
        plain_hex(&out0.tag),
        plain_hex(&out1.ciphertext),
        plain_hex(&out1.tag),
        fe(h),
    )
}

impl PairStatement {
    /// What the node's decode refuses, refused first (DW-2110): a field at or above the modulus, and two equal outputs.
    pub fn check(&self) -> Result<(), PairPayError> {
        fields_ok(&[("root", &self.root), ("nullifier", &self.nullifier), ("out0", &self.out0.commitment), ("out1", &self.out1.commitment)])?;
        distinct(&self.out0, &self.out1)
    }

    /// The ten public inputs: `root, nullifier, out0, out1, epoch, city, fee, owed, ct0, ct1`.
    pub fn words(&self) -> Result<[Field; 10], PairPayError> {
        self.check()?;
        let (_, ct0, ct1) = digests(&self.out0, &self.out1, self.trailer.as_ref())?;
        Ok([
            self.root,
            self.nullifier,
            self.out0.commitment,
            self.out1.commitment,
            from_u64(u64::from(self.epoch)),
            from_u64(u64::from(self.city)),
            from_u64(self.fee),
            from_u64(self.owed),
            ct0,
            ct1,
        ])
    }

    /// The payment on the wire: 751 B, or 1,551 B with the trailer. Refuses what the node refuses (a field at or above the modulus, two equal outputs) and a proof
    /// that is not 512 B; it does not check the proof.
    pub fn wire(&self, proof: &[u8]) -> Result<Vec<u8>, PairPayError> {
        self.check()?;
        check_proof(proof)?;
        let mut wire = Vec::new();
        for f in [&self.root, &self.nullifier, &self.out0.commitment, &self.out1.commitment] {
            wire.extend_from_slice(f);
        }
        wire.extend_from_slice(&self.epoch.to_le_bytes());
        wire.extend_from_slice(&self.city.to_le_bytes());
        wire.extend_from_slice(&self.fee.to_le_bytes());
        wire.extend_from_slice(&self.owed.to_le_bytes());
        write_tail(&mut wire, &self.out0, &self.out1, self.trailer.as_ref(), proof);
        Ok(wire)
    }

    /// The JSON the one-input prover reads (`circuits/plonk/payment/assign.go` `Witness`, field for field). It holds `sk`, so it is a zeroed-on-drop buffer.
    pub fn witness(&self, sk: &Field, input: &PairInput, openings: &[Opening; 2]) -> Result<Witness, PairPayError> {
        distinct(&self.out0, &self.out1)?;
        let (h, ct0, ct1) = digests(&self.out0, &self.out1, self.trailer.as_ref())?;
        let json = format!(
            "{{\"root\":{},\"nullifier\":{},\"out0\":{},\"out1\":{},\"epoch\":{},\"city\":{},\"fee\":{},\"owed\":{},\"ct0\":{},\"ct1\":{},\"sk\":{},{},{}}}",
            fe(&self.root),
            fe(&self.nullifier),
            fe(&self.out0.commitment),
            fe(&self.out1.commitment),
            num(self.epoch),
            num(self.city),
            num(self.fee),
            num(self.owed),
            fe(&ct0),
            fe(&ct1),
            fe(sk),
            input_members(input, ""),
            output_members(openings, &self.out0, &self.out1, &h),
        );
        Ok(Witness::from_json(Zeroizing::new(json.into_bytes())))
    }
}

impl PairStatement2 {
    /// What the node's decode and validator refuse, refused first (DW-2110, DW-2104): a field at or above the modulus, two equal outputs, and nullifiers that are
    /// equal or not strictly ascending.
    pub fn check(&self) -> Result<(), PairPayError> {
        fields_ok(&[("root", &self.root), ("nf_a", &self.nf_a), ("nf_b", &self.nf_b), ("out0", &self.out0.commitment), ("out1", &self.out1.commitment)])?;
        distinct(&self.out0, &self.out1)?;
        if self.nf_a >= self.nf_b {
            return Err(PairPayError::NullifiersNotAscending);
        }
        Ok(())
    }

    /// The thirteen public inputs: `root, nf_a, nf_b, out0, out1, epoch, city_a, owed_a, city_b, owed_b, fee, ct0, ct1`.
    pub fn words(&self) -> Result<[Field; 13], PairPayError> {
        self.check()?;
        let (_, ct0, ct1) = digests(&self.out0, &self.out1, self.trailer.as_ref())?;
        Ok([
            self.root,
            self.nf_a,
            self.nf_b,
            self.out0.commitment,
            self.out1.commitment,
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

    /// The payment on the wire: 793 B, or 1,593 B with the trailer. Refuses what the node refuses, including nullifiers that are not strictly ascending.
    pub fn wire(&self, proof: &[u8]) -> Result<Vec<u8>, PairPayError> {
        self.check()?;
        check_proof(proof)?;
        let mut wire = Vec::new();
        for f in [&self.root, &self.nf_a, &self.nf_b, &self.out0.commitment, &self.out1.commitment] {
            wire.extend_from_slice(f);
        }
        wire.extend_from_slice(&self.epoch.to_le_bytes());
        wire.extend_from_slice(&self.city_a.to_le_bytes());
        wire.extend_from_slice(&self.owed_a.to_le_bytes());
        wire.extend_from_slice(&self.city_b.to_le_bytes());
        wire.extend_from_slice(&self.owed_b.to_le_bytes());
        wire.extend_from_slice(&self.fee.to_le_bytes());
        write_tail(&mut wire, &self.out0, &self.out1, self.trailer.as_ref(), proof);
        Ok(wire)
    }

    /// The JSON the two-input prover reads (`circuits/plonk/payment2/assign.go` `Witness`). `inputs` is `[a, b]`, in the order of `nf_a`, `nf_b`.
    pub fn witness(&self, sk: &Field, inputs: &[PairInput; 2], openings: &[Opening; 2]) -> Result<Witness, PairPayError> {
        distinct(&self.out0, &self.out1)?;
        let (h, ct0, ct1) = digests(&self.out0, &self.out1, self.trailer.as_ref())?;
        let json = format!(
            "{{\"root\":{},\"nf_a\":{},\"nf_b\":{},\"out0\":{},\"out1\":{},\"epoch\":{},\"city_a\":{},\"owed_a\":{},\"city_b\":{},\"owed_b\":{},\"fee\":{},\
\"ct0\":{},\"ct1\":{},\"sk\":{},{},{},{}}}",
            fe(&self.root),
            fe(&self.nf_a),
            fe(&self.nf_b),
            fe(&self.out0.commitment),
            fe(&self.out1.commitment),
            num(self.epoch),
            num(self.city_a),
            num(self.owed_a),
            num(self.city_b),
            num(self.owed_b),
            num(self.fee),
            fe(&ct0),
            fe(&ct1),
            fe(sk),
            input_members(&inputs[0], "_a"),
            input_members(&inputs[1], "_b"),
            output_members(openings, &self.out0, &self.out1, &h),
        );
        Ok(Witness::from_json(Zeroizing::new(json.into_bytes())))
    }
}

// ---- the reader (DW-2103): the statement a node would build from a payment's bytes ----------------------------------------------------------------------

/// Why a payment's bytes were refused by the wallet's reader, which holds them to the checks of the node's decode.
#[derive(Debug, thiserror::Error)]
pub enum WireRefusal {
    #[error("Length: a payment is {WIRE_LEN}, {WIRE_LEN_FIRST}, {WIRE_LEN_TWO} or {WIRE_LEN_TWO_FIRST} bytes (by its shape and its flag), got {0}")]
    Length(usize),
    #[error("ReservedRange: byte 0 is {0:#04x}, in the reserved range 0x31..=0xff")]
    ReservedRange(u8),
    #[error("BadFlag: the flag is {0}, not 0 or 1")]
    BadFlag(u8),
    #[error("NonCanonicalField: {0} is not below the BN254 scalar modulus")]
    NonCanonicalField(&'static str),
    #[error("Hash: {0}")]
    Hash(#[from] HashError),
    #[error("Proof: the PLONK verifier refuses it ({0})")]
    Proof(agc_plonk_verifier::Error),
    /// A tuple names a city off the roster (the node refuses it too, by name, before any proof).
    #[error("CityNotOnRoster: tuple {slot} names city {city}, which is not below {ROSTER_SIZE}")]
    CityNotOnRoster { slot: char, city: u32 },
    /// A two-input payment's nullifiers are not strictly ascending (the node refuses it before any proof).
    #[error("NullifiersNotCanonical: a two-input payment's nullifiers must be strictly ascending as 32-byte big-endian values")]
    NullifiersNotCanonical,
}

fn le32(b: &[u8]) -> u32 {
    u32::from_le_bytes(b.try_into().expect("4 bytes"))
}
fn le16(b: &[u8]) -> u16 {
    u16::from_le_bytes(b.try_into().expect("2 bytes"))
}
fn le64(b: &[u8]) -> u64 {
    u64::from_le_bytes(b.try_into().expect("8 bytes"))
}
fn field(b: &[u8]) -> Field {
    b.try_into().expect("32 bytes")
}

/// The flag and the length it implies, checked as the node's `check_shape` does: byte 0, then the flag, then the exact length.
fn shape_of(wire: &[u8], flag_at: usize, flag_0_len: usize) -> Result<bool, WireRefusal> {
    if let Some(&b0) = wire.first() {
        if b0 > BN254_FR_MODULUS_BE[0] {
            return Err(WireRefusal::ReservedRange(b0));
        }
    }
    let flag = *wire.get(flag_at).ok_or(WireRefusal::Length(wire.len()))?;
    let first = match flag {
        0 => false,
        1 => true,
        f => return Err(WireRefusal::BadFlag(f)),
    };
    if wire.len() != flag_0_len + if first { TRAILER_LEN } else { 0 } {
        return Err(WireRefusal::Length(wire.len()));
    }
    Ok(first)
}

fn out_of(wire: &[u8], commitment_at: usize, ct_at: usize, tag_at: usize) -> PairOutput {
    PairOutput {
        commitment: field(&wire[commitment_at..commitment_at + 32]),
        ciphertext: wire[ct_at..ct_at + CT_LEN].try_into().expect("40 bytes"),
        tag: wire[tag_at..tag_at + RECIPIENT_TAG_LEN].try_into().expect("4 bytes"),
    }
}

fn trailer_of(wire: &[u8], at: usize, first: bool) -> Option<[u8; TRAILER_LEN]> {
    first.then(|| wire[at..at + TRAILER_LEN].try_into().expect("800 bytes"))
}

/// **The wallet's reader of a one-input payment (DW-2103):** the statement a node builds from the bytes, held to the node's decode (byte 0, the flag, the exact
/// length, canonical fields, a city on the roster). The inverse of [`PairStatement::wire`].
pub fn statement_of_wire(wire: &[u8]) -> Result<PairStatement, WireRefusal> {
    let first = shape_of(wire, OFF_FLAG, WIRE_LEN)?;
    let s = PairStatement {
        root: field(&wire[OFF_ROOT..OFF_ROOT + 32]),
        nullifier: field(&wire[OFF_NULLIFIER..OFF_NULLIFIER + 32]),
        epoch: le32(&wire[OFF_EPOCH..OFF_EPOCH + 4]),
        city: le16(&wire[OFF_CITY..OFF_CITY + 2]),
        fee: le64(&wire[OFF_FEE..OFF_FEE + 8]),
        owed: le64(&wire[OFF_OWED..OFF_OWED + 8]),
        out0: out_of(wire, OFF_OUT0, OFF_CT0, OFF_TAG0),
        out1: out_of(wire, OFF_OUT1, OFF_CT1, OFF_TAG1),
        trailer: trailer_of(wire, OFF_TRAILER, first),
    };
    fields_ok(&[("root", &s.root), ("nullifier", &s.nullifier), ("out0", &s.out0.commitment), ("out1", &s.out1.commitment)]).map_err(|e| match e {
        PairPayError::NonCanonicalField(f) => WireRefusal::NonCanonicalField(f),
        _ => unreachable!("fields_ok names only a field"),
    })?;
    if u32::from(s.city) >= ROSTER_SIZE {
        return Err(WireRefusal::CityNotOnRoster { slot: 'a', city: u32::from(s.city) });
    }
    Ok(s)
}

/// The same for a two-input payment: also the order of the nullifiers and both cities.
pub fn statement_of_wire2(wire: &[u8]) -> Result<PairStatement2, WireRefusal> {
    let first = shape_of(wire, OFF2_FLAG, WIRE_LEN_TWO)?;
    let s = PairStatement2 {
        root: field(&wire[OFF2_ROOT..OFF2_ROOT + 32]),
        nf_a: field(&wire[OFF2_NULLIFIER_A..OFF2_NULLIFIER_A + 32]),
        nf_b: field(&wire[OFF2_NULLIFIER_B..OFF2_NULLIFIER_B + 32]),
        epoch: le32(&wire[OFF2_EPOCH..OFF2_EPOCH + 4]),
        city_a: le16(&wire[OFF2_CITY_A..OFF2_CITY_A + 2]),
        owed_a: le64(&wire[OFF2_OWED_A..OFF2_OWED_A + 8]),
        city_b: le16(&wire[OFF2_CITY_B..OFF2_CITY_B + 2]),
        owed_b: le64(&wire[OFF2_OWED_B..OFF2_OWED_B + 8]),
        fee: le64(&wire[OFF2_FEE..OFF2_FEE + 8]),
        out0: out_of(wire, OFF2_OUT0, OFF2_CT0, OFF2_TAG0),
        out1: out_of(wire, OFF2_OUT1, OFF2_CT1, OFF2_TAG1),
        trailer: trailer_of(wire, OFF2_TRAILER, first),
    };
    fields_ok(&[("root", &s.root), ("nf_a", &s.nf_a), ("nf_b", &s.nf_b), ("out0", &s.out0.commitment), ("out1", &s.out1.commitment)]).map_err(|e| match e {
        PairPayError::NonCanonicalField(f) => WireRefusal::NonCanonicalField(f),
        _ => unreachable!("fields_ok names only a field"),
    })?;
    if s.nf_a >= s.nf_b {
        return Err(WireRefusal::NullifiersNotCanonical);
    }
    for (slot, city) in [('a', s.city_a), ('b', s.city_b)] {
        if u32::from(city) >= ROSTER_SIZE {
            return Err(WireRefusal::CityNotOnRoster { slot, city: u32::from(city) });
        }
    }
    Ok(s)
}

/// The node's check of a one-input payment's bytes as a library: the statement from the bytes, the proof from the last 512, the pinned key. `Ok` is accept. The key
/// must be the pinned one (`vk.fingerprint()` against `PLONK_VK_SHA256`): the verifier does not force a pin (DW-813), the caller does.
pub fn verify_wire(vk: &VerifyingKey, wire: &[u8]) -> Result<PairStatement, WireRefusal> {
    let s = statement_of_wire(wire)?;
    let words = s.words().map_err(|e| match e {
        PairPayError::Hash(h) => WireRefusal::Hash(h),
        _ => unreachable!("the reader checked the fields"),
    })?;
    verify(vk, &wire[wire.len() - PROOF_LEN..], &words).map_err(WireRefusal::Proof)?;
    Ok(s)
}

/// The same for a two-input payment, under the two-input key.
pub fn verify_wire2(vk: &VerifyingKey, wire: &[u8]) -> Result<PairStatement2, WireRefusal> {
    let s = statement_of_wire2(wire)?;
    let words = s.words().map_err(|e| match e {
        PairPayError::Hash(h) => WireRefusal::Hash(h),
        _ => unreachable!("the reader checked the fields"),
    })?;
    verify(vk, &wire[wire.len() - PROOF_LEN..], &words).map_err(WireRefusal::Proof)?;
    Ok(s)
}

// ---- the builders --------------------------------------------------------------------------------------------------------------------------------------

/// The frozen table and the depth-13 tree over it (`circuits/plonk/REGISTRY.md` section 8), built once: the circuit's `k` is checked against the tree's root.
fn k_tree() -> Result<&'static (phase1_math::KTable, FrozenKTree), SendError> {
    static T: OnceLock<Result<(phase1_math::KTable, FrozenKTree), String>> = OnceLock::new();
    T.get_or_init(|| {
        let table = k_table()?;
        let tree = FrozenKTree::build(&table, |inputs: &[Field]| agc_poseidon2::hash(inputs)).map_err(|e| format!("the k tree could not be built: {e}"))?;
        Ok((table, tree))
    })
    .as_ref()
    .map_err(|e| SendError::Io(e.clone()))
}

/// The root of the k tree this wallet builds its lookup paths in: the constant the circuits carry (`circuits/plonk/payment/kroot_gen.go`).
pub fn k_tree_root() -> Result<Field, SendError> {
    Ok(k_tree()?.1.root())
}

/// `(k, its path in the k tree)` for `age`: the private lookup of the circuit (D-837 item 1). An age the tree does not hold (8,192 and above) is refused.
fn k_entry(age: u32) -> Result<(u128, [Field; K_TREE_DEPTH]), SendError> {
    let (table, tree) = k_tree()?;
    let path = tree.path(age).ok_or(SendError::TooOld(age))?;
    Ok((table.k(age), path))
}

fn tree_path(m: &Membership) -> Result<[Field; TREE_DEPTH], SendError> {
    m.path.as_slice().try_into().map_err(|_| SendError::BadMembership)
}

fn pair_input(note: &Note, m: &Membership, age: u32) -> Result<PairInput, SendError> {
    let (k, k_path) = k_entry(age)?;
    Ok(PairInput { amount: note.amount, r_in: note.r, stamp: note.stamp, index: m.index, path: tree_path(m)?, age, k, k_path })
}

fn pair_err(e: crate::pair::PairError) -> SendError {
    match e {
        crate::pair::PairError::Hash(h) => SendError::Hash(h),
        other => SendError::Io(other.to_string()),
    }
}

/// ⭐ **Story 22.3 (D-837 item 2, D-904): the slot of the payment's main output, 0 or 1: one unbiased bit from the operating system's generator, drawn once for each
/// payment** (a one-input payment, a two-input payment and a sweep alike). Never a function of the amount, the recipient, the seed or the notes: nothing but the generator
/// decides it, so the slot of an output no longer says which is the change (it does not make payments unlinkable: a repeated recipient tag, a first payment's trailer, and the
/// change's later spend by city, `owed` and epoch are marks of their own, see `circuits/plonk/REGISTRY.md`). The circuit binds neither slot to a key and the bytes give the
/// tags one width, so the slot is the one thing that could have said; the leaf order in the block is the slot order. A test that needs a given order calls the `_in_slot`
/// builders; no production path chooses the slot any other way.
pub fn choose_slot() -> usize {
    use rand::RngCore;
    usize::from(rand::rngs::OsRng.next_u32() & 1 == 1)
}

/// Where the main output goes: to another wallet (its recipient tag, a handshake if the payer holds no pair with it) or to this wallet's own address.
pub enum Dest<'a> {
    /// An ordinary payment to `to`.
    Pay(&'a PairAddress),
    /// A sweep: the main output is this wallet's own, sealed as change is (found by the change secret, no pair and **no handshake to itself**, DW-1833).
    Own,
}

/// The two outputs of a payment, in their slots, and what the wallet keeps of each.
struct Made {
    out: [PairOutput; 2],
    openings: [Opening; 2],
    trailer: Option<[u8; TRAILER_LEN]>,
    main: PairOutput,
    chg: PairOutput,
    main_pk: Field,
    rseed_main: [u8; 32],
    r_main: Field,
    r_chg: Field,
}

/// Seals the main output and the change. ⭐ The change is committed to `spent_pk`, **the spent note's own key** (DW-2100: the circuit no longer binds it, so this rule does),
/// and sealed under the wallet's change secret; a change of 0 goes to a secret drawn now and thrown away (a wallet rule, DW-2101: the circuit does not make it). `slot` is the
/// slot of the main output (0 or 1): the circuit binds neither. ⭐ The builders draw it with [`choose_slot`] (Story 22.3), so which slot holds the change is a coin the wallet
/// tosses, and what is returned is by ROLE (`main`, `chg`), never by position.
#[allow(clippy::too_many_arguments)]
fn make_outputs(h: &mut Hasher, keys: &Keys, payer: &mut Payer, dest: &Dest, v: u64, change: u64, spent_pk: &Field, epoch: u32, slot: usize) -> Result<Made, SendError> {
    if slot > 1 {
        return Err(SendError::SelfCheck(format!("an output slot is 0 or 1, got {slot}")));
    }
    let (rseed_main, rseed_chg) = (fresh_rseed(), fresh_rseed());
    let (r_main, r_chg) = (note_r(&rseed_main), note_r(&rseed_chg));
    let cs = keys.pair_keys().change_secret();
    let (main, trailer, main_pk) = match dest {
        Dest::Pay(to) => {
            let o = payer.pay(h, to, v, &rseed_main, epoch).map_err(pair_err)?;
            (o.output, o.trailer, to.pk)
        }
        Dest::Own => {
            let pk = keys.address().pk;
            (seal_change(h, cs, &pk, v, &rseed_main, epoch)?, None, pk)
        }
    };
    let chg = if change > 0 { seal_change(h, cs, spent_pk, change, &rseed_chg, epoch)? } else { seal_change_nobody_holds(h, spent_pk, 0, &rseed_chg, epoch)? };
    let (main_open, chg_open) = (Opening { pk: main_pk, value: v, r: r_main }, Opening { pk: *spent_pk, value: change, r: r_chg });
    let (out, openings) = if slot == 0 { ([main.clone(), chg.clone()], [main_open, chg_open]) } else { ([chg.clone(), main.clone()], [chg_open, main_open]) };
    Ok(Made { out, openings, trailer, main, chg, main_pk, rseed_main, r_main, r_chg })
}

/// ⭐ **The pre-prove self-check (DW-2100):** the wallet's own scan rule, run over the payment about to be proved. The change must be found under the spent note's key with
/// the amount and blinding the wallet recorded, and a sweep's main output must be found as the wallet's own. A payment whose change this wallet would not find is refused
/// before a proof is spent on it, not discovered after the coins are gone.
fn self_check(h: &mut Hasher, keys: &Keys, made: &Made, spent_pk: &Field, v: u64, change: u64, own: bool, epoch: u32) -> Result<(), SendError> {
    let mut payee = Payee::new(keys.pair_keys().clone()).with_extra_pks([*spent_pk]);
    let tx = PairTx { epoch, trailer: made.trailer.map(|t| t.to_vec()), outputs: made.out.to_vec() };
    let found = payee.process_block(h, &[tx], 1).map_err(|e| SendError::SelfCheck(e.to_string()))?;
    let finds = |cm: &Field, pk: &Field, amount: u64, r: &Field| found.iter().any(|f| f.note.commitment == *cm && f.note.pk == *pk && f.note.amount == amount && f.note.r == *r && f.note.stamp == epoch);
    if change > 0 && !finds(&made.chg.commitment, spent_pk, change, &made.r_chg) {
        return Err(SendError::SelfCheck("this wallet's own scan would not find the change of this payment under the spent note's key".into()));
    }
    if own && !finds(&made.main.commitment, &made.main_pk, v, &made.r_main) {
        return Err(SendError::SelfCheck("this wallet's own scan would not find the sweep's output".into()));
    }
    Ok(())
}

/// What spending one note costs and returns, checked here against the table: the selection's age and owed are the note's own at this epoch.
fn check_selection(note: &Note, sel: &Selection, epoch: u32) -> Result<(), SendError> {
    let (table, _) = k_tree()?;
    let (age, o) = owed_for(table, note, epoch)?;
    if (age, o) != (sel.age, sel.owed) {
        return Err(SendError::SelfCheck("the selection does not match the note at this epoch".into()));
    }
    Ok(())
}

fn check_membership(h: &mut Hasher, note: &Note, m: &Membership) -> Result<(), SendError> {
    // The index is exactly TREE_DEPTH bits (the circuit decomposes it into 40): a higher bit is refused here, before the prover is spawned.
    if m.path.len() != TREE_DEPTH || m.index >> TREE_DEPTH != 0 || root_through(h, &note.commitment, m)? != m.root {
        return Err(SendError::BadMembership);
    }
    Ok(())
}

/// The first payment of a pair carries 800 B more, and the fee floor is per byte: the length a one-input payment will have.
pub fn one_input_len(first: bool) -> usize {
    if first {
        WIRE_LEN_FIRST
    } else {
        WIRE_LEN
    }
}

/// The length a two-input payment will have.
pub fn two_input_len(first: bool) -> usize {
    if first {
        WIRE_LEN_TWO_FIRST
    } else {
        WIRE_LEN_TWO
    }
}

fn proved_words(proved: &crate::plonk_prover::PlonkProof, words: &[Field]) -> Result<(), SendError> {
    if proved.public_inputs != words {
        return Err(SendError::SelfCheck("the proof's public inputs are not the statement built, in order".into()));
    }
    Ok(())
}

/// ⭐ Builds, proves and writes the ONE-input payment that spends `note` under `sk`, paying `v` to `dest` (the general spend: [`build_payment_one`] and [`build_sweep`] choose
/// the note and call it). `sel` is what spending it costs and `sel.fee` is the fee floor of the length this payment will have. `slot` is the main output's slot, 0 or 1.
/// Refuses before proving: a note that is not under `sk`, a city off the roster, a membership proof that does not lead to its root, a note that does not cover `v` and its
/// cost, and a payment whose change this wallet's scan would not find. The wallet's pair state is moved only if the whole payment is built.
#[allow(clippy::too_many_arguments)]
pub fn spend_one(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    note: &Note,
    sk: &Field,
    dest: Dest,
    v: u64,
    sel: &Selection,
    city: u32,
    epoch: u32,
    membership: &dyn Fn(&Note) -> Option<Membership>,
    prover: &dyn PlonkProve,
    slot: usize,
) -> Result<BuiltPayment, SendError> {
    spend_one_with(h, keys, payer, note, sk, dest, v, sel, city, epoch, membership, prover, slot, None)
}

/// [`spend_one`] with the city of a tuple that owes nothing drawn (Story 22.8): `draw` says, for the tuple's `owed`, which city it publishes ([`CityDraw::city_for`]); `None`
/// publishes `city` as given, which is what a sweep wants (its caller drew the city already, so the term check could name it before anything was proved). `city` is the
/// user's chosen city and is checked against the roster whichever city is published.
#[allow(clippy::too_many_arguments)]
pub fn spend_one_with(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    note: &Note,
    sk: &Field,
    dest: Dest,
    v: u64,
    sel: &Selection,
    city: u32,
    epoch: u32,
    membership: &dyn Fn(&Note) -> Option<Membership>,
    prover: &dyn PlonkProve,
    slot: usize,
    draw: Option<&mut CityDraw<'_>>,
) -> Result<BuiltPayment, SendError> {
    if city >= ROSTER_SIZE {
        return Err(SendError::CityNotOnRoster(city));
    }
    if h.pk(sk)? != note.pk || !note.verify(h)? {
        return Err(SendError::NotMyNote);
    }
    check_selection(note, sel, epoch)?;
    let m = membership(note).ok_or(SendError::BadMembership)?;
    check_membership(h, note, &m)?;
    let change = note
        .amount
        .checked_sub(v)
        .and_then(|x| x.checked_sub(sel.owed))
        .and_then(|x| x.checked_sub(sel.fee))
        .ok_or_else(|| SendError::SelfCheck("the selected note does not cover amount + owed + fee".into()))?;
    let mut working = payer.clone();
    let made = make_outputs(h, keys, &mut working, &dest, v, change, &note.pk, epoch, slot)?;
    if made.r_main == note.r || made.r_chg == note.r || made.r_main == made.r_chg {
        return Err(SendError::SelfCheck("two blinding factors coincide; the random source is broken".into()));
    }
    let len = one_input_len(made.trailer.is_some());
    if sel.fee != fee_for_size(len) {
        let assumed = [WIRE_LEN, WIRE_LEN_FIRST].into_iter().find(|l| fee_for_size(*l) == sel.fee).unwrap_or(0);
        return Err(SendError::SizeMoved { assumed, actual: len });
    }
    self_check(h, keys, &made, &note.pk, v, change, matches!(dest, Dest::Own), epoch)?;
    let nullifier = note.nullifier(h, sk)?;
    // ⭐ Story 22.8: a tuple that owes nothing credits no city, so the city it publishes is drawn (or the user's own, with `--publish-my-city`); one that owes publishes `city`.
    let published = match draw {
        Some(d) => d.city_for(sel.owed, city)?,
        None => city,
    };
    let city16 = u16::try_from(published).map_err(|_| SendError::CityNotOnRoster(published))?;
    let stmt = PairStatement {
        root: m.root,
        nullifier,
        epoch,
        city: city16,
        fee: sel.fee,
        owed: sel.owed,
        out0: made.out[0].clone(),
        out1: made.out[1].clone(),
        trailer: made.trailer,
    };
    let words = stmt.words().map_err(|e| SendError::SelfCheck(e.to_string()))?;
    let w = stmt.witness(sk, &pair_input(note, &m, sel.age)?, &made.openings).map_err(|e| SendError::SelfCheck(e.to_string()))?;
    prover.approve(&Figures { amount: v, fee: sel.fee, change, published: vec![(u32::from(city16), sel.owed)] })?;
    let proved = prover.prove(&w)?;
    proved_words(&proved, &words)?;
    let wire = stmt.wire(&proved.proof).map_err(|e| SendError::SelfCheck(e.to_string()))?;
    if wire.len() != len {
        return Err(SendError::SizeMoved { assumed: len, actual: wire.len() });
    }
    *payer = working;
    let change_note = Note { pk: note.pk, amount: change, r: made.r_chg, stamp: epoch, commitment: made.chg.commitment, leaf_index: None };
    let recipient = match &dest {
        Dest::Pay(to) => Address { pk: to.pk, pk_d: to.pk_d },
        Dest::Own => *keys.address(),
    };
    let paid = Paid { recipient, amount: v, rseed: made.rseed_main, stamp: epoch };
    Ok(BuiltPayment {
        wire,
        statement: stmt,
        selection: sel.clone(),
        nullifier,
        change_note,
        recipient_r: made.r_main,
        change_r: made.r_chg,
        recipient_commitment: made.main.commitment,
        change_commitment: made.chg.commitment,
        warnings: sel.warning.iter().cloned().collect(),
        paid,
    })
}

/// Build, prove and write one one-input payment: the wallet's default send when one note covers the cost. `exclude` is the wallet's award keys (a release note is never
/// selected by an ordinary payment, Story 9.13). The fee is the floor of this payment's own length, which is 800 B more when `payer` holds no confirmed pair with the
/// recipient (a first payment, D-848). Refuses before proving: zero amount, a city off the roster, a note that does not cover the cost (the shortfall is named: no
/// single note, never a padded second input).
pub fn build_payment_one(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    prover: &dyn PlonkProve,
) -> Result<BuiltPayment, SendError> {
    build_payment_one_in_slot(h, keys, payer, notes, exclude, membership, req, prover, choose_slot())
}

/// [`build_payment_one`] under the user's [`SpendSettings`] (Story 22.8).
#[allow(clippy::too_many_arguments)]
pub fn build_payment_one_with(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    prover: &dyn PlonkProve,
    settings: &SpendSettings,
) -> Result<BuiltPayment, SendError> {
    build_payment_one_in_slot_with(h, keys, payer, notes, exclude, membership, req, prover, choose_slot(), settings, &mut rand::rngs::OsRng)
}

/// [`build_payment_one`] with the main output's slot named (0 or 1): the seam for a test that needs an order. The production builder draws it with [`choose_slot`].
#[allow(clippy::too_many_arguments)]
pub fn build_payment_one_in_slot(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    prover: &dyn PlonkProve,
    slot: usize,
) -> Result<BuiltPayment, SendError> {
    build_payment_one_in_slot_with(h, keys, payer, notes, exclude, membership, req, prover, slot, &SpendSettings::default(), &mut rand::rngs::OsRng)
}

/// [`build_payment_one_in_slot`] under the user's [`SpendSettings`], with the generator of the city draw named (Story 22.8): the seam for a test that needs the draw repeatable.
/// The production builders pass the operating system's.
#[allow(clippy::too_many_arguments)]
pub fn build_payment_one_in_slot_with(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    prover: &dyn PlonkProve,
    slot: usize,
    settings: &SpendSettings,
    rng: &mut dyn rand::RngCore,
) -> Result<BuiltPayment, SendError> {
    if req.amount == 0 {
        return Err(SendError::ZeroAmount);
    }
    let fee = fee_for_size(one_input_len(payer.will_handshake(&req.recipient)));
    let sel = select_note_with(notes, req.epoch, req.amount, fee, exclude, settings.policy())?;
    let mut draw = CityDraw { settings, rng };
    spend_one_with(h, keys, payer, &notes[sel.index], keys.spend_key(), Dest::Pay(&req.recipient), req.amount, &sel, req.city, req.epoch, membership, prover, slot, Some(&mut draw))
}

/// Story 9.13 (D-141 2.4, W-2): spends ONE award (release) note, alone, entirely to this wallet's own address, publishing `city` and `owed` as the table gives and the
/// per-byte fee. `sk` is the award key `sk_C` (`Keys::award_secret`); it must open `note`. ⭐ The main output is sealed under the change secret and carries **no handshake**
/// (DW-1833: a sweep is 751 B, not 1,551 B, and is not marked by a trailer to oneself); the change is worth 0 and goes to a secret drawn now and thrown away (a wallet
/// rule, DW-2101). Nothing here picks `city`: `send::random_roster_city` does, and a caller must not substitute the wallet's default.
#[allow(clippy::too_many_arguments)]
pub fn build_sweep_one(
    h: &mut Hasher,
    keys: &Keys,
    note: &Note,
    sk: &Field,
    epoch: u32,
    city: u32,
    membership: &dyn Fn(&Note) -> Option<Membership>,
    prover: &dyn PlonkProve,
) -> Result<BuiltPayment, SendError> {
    build_sweep_one_in_slot(h, keys, note, sk, epoch, city, membership, prover, choose_slot())
}

/// [`build_sweep_one`] with the main output's slot named (0 or 1): the seam for a test that needs an order.
#[allow(clippy::too_many_arguments)]
pub fn build_sweep_one_in_slot(
    h: &mut Hasher,
    keys: &Keys,
    note: &Note,
    sk: &Field,
    epoch: u32,
    city: u32,
    membership: &dyn Fn(&Note) -> Option<Membership>,
    prover: &dyn PlonkProve,
    slot: usize,
) -> Result<BuiltPayment, SendError> {
    let (table, _) = k_tree()?;
    let fee = fee_for_size(WIRE_LEN);
    let (age, o) = owed_for(table, note, epoch)?;
    let cost = u128::from(o) + u128::from(fee);
    if u128::from(note.amount) <= cost {
        return Err(SendError::Insufficient { shortfall: cost + 1 - u128::from(note.amount), needed: cost + 1, closest_covers: u128::from(note.amount), fee });
    }
    let sel = Selection { index: 0, age, owed: o, fee, warning: None };
    // A sweep makes no pair: the payer state it is handed is thrown away.
    spend_one(h, keys, &mut Payer::new(), note, sk, Dest::Own, note.amount - o - fee, &sel, city, epoch, membership, prover, slot)
}

// ---- two inputs ------------------------------------------------------------------------------------------------------------------------------------------

/// The two notes chosen to pay together, and what spending them costs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairSelection {
    /// Indexes into the slice handed to the selector, `a < b`.
    pub a: usize,
    pub b: usize,
    pub age_a: u32,
    pub age_b: u32,
    pub owed_a: u64,
    pub owed_b: u64,
    pub fee: u64,
    pub warning: Option<String>,
}

/// The pair policy. Used ONLY after no single note covers `amount + owed + fee` (see [`build_payment_plonk`]). Over the notes whose `pk` is not in `exclude`
/// (the wallet's award keys, as for one note): two DISTINCT notes (distinct commitments) that together cover `amount + owed_a + owed_b + fee`. Prefers a pair of
/// which neither is at age 0 (a note received this epoch owes nothing, which the payment publishes), then the smallest total, as the one-note policy prefers the smallest
/// covering note. Never pads: a pair has exactly two real notes. Refuses with the shortfall named when no pair covers.
pub fn select_pair_excluding(notes: &[Note], epoch: u32, amount: u64, fee: u64, exclude: &[Field]) -> Result<PairSelection, SendError> {
    select_pair_with(notes, epoch, amount, fee, exclude, SelectPolicy::AgeOneFirst)
}

/// [`select_pair_excluding`] under a named [`SelectPolicy`] (Story 22.8): the default prefers a pair of which neither is at age 0; `AgeZeroFirst` prefers a pair with a note at age 0.
/// Every refusal, shortfall and exclusion rule is the same under both.
pub fn select_pair_with(notes: &[Note], epoch: u32, amount: u64, fee: u64, exclude: &[Field], policy: SelectPolicy) -> Result<PairSelection, SendError> {
    let (t, _) = k_tree()?;
    // (index, age, owed) of every note that can be spent today and is not an award key's; a zero note adds nothing and is skipped.
    let mut usable: Vec<(usize, u32, u64)> = vec![];
    for (i, n) in notes.iter().enumerate() {
        if exclude.contains(&n.pk) || n.amount == 0 {
            continue;
        }
        let Some(age) = epoch.checked_sub(n.stamp).filter(|a| *a <= MAX_AGE) else { continue };
        let o = phase1_math::owed(u128::from(n.amount), t.k(age));
        usable.push((i, age, u64::try_from(o).expect("owed <= amount < 2^64")));
    }
    let mut best: Option<((bool, u128), PairSelection)> = None; // the key's bool is false for the preferred class
    let mut closest: Option<(u128, u128)> = None; // (total, needed) of the pair with the smallest shortfall
    for x in 0..usable.len() {
        for y in x + 1..usable.len() {
            let ((i, age_a, owed_a), (j, age_b, owed_b)) = (usable[x], usable[y]);
            if notes[i].commitment == notes[j].commitment {
                continue; // one note twice is not two notes (the circuit refuses it too)
            }
            let total = u128::from(notes[i].amount) + u128::from(notes[j].amount);
            let needed = u128::from(amount) + u128::from(owed_a) + u128::from(owed_b) + u128::from(fee);
            if closest.map_or(true, |(tt, nd)| needed.saturating_sub(total) < nd.saturating_sub(tt)) {
                closest = Some((total, needed));
            }
            if total < needed {
                continue;
            }
            let young = age_a == 0 || age_b == 0;
            let key = (if policy == SelectPolicy::AgeOneFirst { young } else { !young }, total);
            if best.as_ref().map_or(true, |(k, _)| key < *k) {
                let warning = (young && policy == SelectPolicy::AgeOneFirst).then(|| crate::send::AGE_ZERO_WARNING.to_string());
                let sel = if i < j {
                    PairSelection { a: i, b: j, age_a, age_b, owed_a, owed_b, fee, warning }
                } else {
                    PairSelection { a: j, b: i, age_a: age_b, age_b: age_a, owed_a: owed_b, owed_b: owed_a, fee, warning }
                };
                best = Some((key, sel));
            }
        }
    }
    if let Some((_, sel)) = best {
        return Ok(sel);
    }
    let (covers, needed) = closest.unwrap_or((0, u128::from(amount) + u128::from(fee)));
    Err(SendError::Insufficient { shortfall: needed - covers, needed, closest_covers: covers, fee })
}

/// A finished two-input payment. Nothing here has been sent anywhere.
#[derive(Clone, Debug)]
pub struct BuiltPayment2 {
    pub wire: Vec<u8>,
    pub statement: PairStatement2,
    pub selection: PairSelection,
    pub nullifiers: [Field; 2],
    /// The change note, for the wallet to keep once the chain has it.
    pub change_note: Note,
    pub recipient_r: Field,
    pub change_r: Field,
    pub recipient_commitment: Field,
    pub change_commitment: Field,
    pub warnings: Vec<String>,
    /// Story 21.26a: what the sender's store records of the recipient's output.
    pub paid: Paid,
}

impl BuiltPayment2 {
    /// Story 21.26a: the record of this payment, built for `network`, as the sender's store keeps it (`Store::record_sent`).
    pub fn sent_record(&self, network: agc_constants::Network) -> crate::store::SentRecord {
        crate::store::SentRecord::new(&self.paid, self.recipient_commitment, self.change_commitment, &self.wire, network)
    }
}

/// Build, prove (with the TWO-input prover) and write the payment that spends the two notes `sel` names, paying `req.amount` to `req.recipient`. Both notes are the
/// wallet's own and are proved under ONE root. ⭐ **The nullifiers are put in the node's order (D-813 item 3, DW-2104): strictly ascending, by SWAPPING the two inputs with
/// their tuples** (the circuit is symmetric in them). Refuses before proving: zero amount, a city off the roster, a note that is not this wallet's, a membership proof that
/// does not lead to its root, two membership proofs under DIFFERENT roots, two equal leaf indices, and a pair that does not cover the cost. `slot` is the main output's slot.
#[allow(clippy::too_many_arguments)]
pub fn spend_two(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    sel: &PairSelection,
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    prover: &dyn PlonkProve,
    slot: usize,
) -> Result<BuiltPayment2, SendError> {
    spend_two_with(h, keys, payer, notes, sel, membership, req, prover, slot, None)
}

/// [`spend_two`] with the city of each tuple that owes nothing drawn (Story 22.8): `draw` says, for each tuple's own `owed`, which city it publishes, **on its own** (two
/// draws, which may coincide; a tuple that owes publishes `req.city`). The draws are made AFTER the inputs are put in the node's nullifier order, tuple `a` then tuple `b`.
/// `None` publishes `req.city` on both, as before.
#[allow(clippy::too_many_arguments)]
pub fn spend_two_with(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    sel: &PairSelection,
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    prover: &dyn PlonkProve,
    slot: usize,
    draw: Option<&mut CityDraw<'_>>,
) -> Result<BuiltPayment2, SendError> {
    if req.amount == 0 {
        return Err(SendError::ZeroAmount);
    }
    if req.city >= ROSTER_SIZE {
        return Err(SendError::CityNotOnRoster(req.city));
    }
    let (table, _) = k_tree()?;
    let first = payer.will_handshake(&req.recipient);
    let len = two_input_len(first);
    let fee = fee_for_size(len);
    if sel.fee != fee {
        return Err(SendError::SelfCheck("the pair was selected for a different fee than this payment pays".into()));
    }
    let (na, nb) = (notes.get(sel.a).ok_or(SendError::NotMyNote)?, notes.get(sel.b).ok_or(SendError::NotMyNote)?);
    if sel.a == sel.b || na.commitment == nb.commitment {
        return Err(SendError::SelfCheck("a two-input payment needs two different notes".into()));
    }
    let sk = keys.spend_key();
    for n in [na, nb] {
        if h.pk(sk)? != n.pk || !n.verify(h)? {
            return Err(SendError::NotMyNote);
        }
    }
    let (ma, mb) = (membership(na).ok_or(SendError::BadMembership)?, membership(nb).ok_or(SendError::BadMembership)?);
    check_membership(h, na, &ma)?;
    check_membership(h, nb, &mb)?;
    if ma.root != mb.root || ma.index == mb.index {
        return Err(SendError::BadMembership); // one root, two leaves
    }
    let ((age_a, owed_a), (age_b, owed_b)) = (owed_for(table, na, req.epoch)?, owed_for(table, nb, req.epoch)?);
    if (owed_a, owed_b, age_a, age_b) != (sel.owed_a, sel.owed_b, sel.age_a, sel.age_b) {
        return Err(SendError::SelfCheck("the pair's selection does not match the notes at this epoch".into()));
    }
    // ⭐ ONE order for the pair, strictly ascending nullifiers, met by SWAPPING the inputs with their tuples together (DW-2104): the note with the smaller nullifier goes in
    // slot a, with its own membership, age and owed. Equal nullifiers are one note.
    let (mut na, mut nb, mut ma, mut mb) = (na, nb, ma, mb);
    let (mut age_a, mut age_b, mut owed_a, mut owed_b) = (age_a, age_b, owed_a, owed_b);
    let (mut nf_a, mut nf_b) = (na.nullifier(h, sk)?, nb.nullifier(h, sk)?);
    if nf_a == nf_b {
        return Err(SendError::SelfCheck("the two notes have one nullifier".into()));
    }
    if nf_a > nf_b {
        std::mem::swap(&mut na, &mut nb);
        std::mem::swap(&mut ma, &mut mb);
        std::mem::swap(&mut age_a, &mut age_b);
        std::mem::swap(&mut owed_a, &mut owed_b);
        std::mem::swap(&mut nf_a, &mut nf_b);
    }
    let v = req.amount;
    let change = (u128::from(na.amount) + u128::from(nb.amount))
        .checked_sub(u128::from(v) + u128::from(owed_a) + u128::from(owed_b) + u128::from(fee))
        .and_then(|c| u64::try_from(c).ok())
        .ok_or_else(|| SendError::SelfCheck("the selected pair does not cover amount + owed + fee (or its change is not a u64)".into()))?;
    let mut working = payer.clone();
    // Both notes are under the wallet's one key, so the change is under it too.
    let made = make_outputs(h, keys, &mut working, &Dest::Pay(&req.recipient), v, change, &na.pk, req.epoch, slot)?;
    if [&na.r, &nb.r].iter().any(|r| **r == made.r_main || **r == made.r_chg) || made.r_main == made.r_chg {
        return Err(SendError::SelfCheck("two blinding factors coincide; the random source is broken".into()));
    }
    if made.trailer.is_some() != first {
        return Err(SendError::SizeMoved { assumed: len, actual: two_input_len(made.trailer.is_some()) });
    }
    self_check(h, keys, &made, &na.pk, v, change, false, req.epoch)?;
    // ⭐ Story 22.8: each tuple takes its own city: the user's for a tuple that owes, a draw of its own for a tuple that owes nothing.
    let (city_a, city_b) = match draw {
        Some(d) => (d.city_for(owed_a, req.city)?, d.city_for(owed_b, req.city)?),
        None => (req.city, req.city),
    };
    let city16 = |c: u32| u16::try_from(c).map_err(|_| SendError::CityNotOnRoster(c));
    let stmt = PairStatement2 {
        root: ma.root,
        nf_a,
        nf_b,
        epoch: req.epoch,
        city_a: city16(city_a)?,
        owed_a,
        city_b: city16(city_b)?,
        owed_b,
        fee,
        out0: made.out[0].clone(),
        out1: made.out[1].clone(),
        trailer: made.trailer,
    };
    let words = stmt.words().map_err(|e| SendError::SelfCheck(e.to_string()))?;
    let inputs = [pair_input(na, &ma, age_a)?, pair_input(nb, &mb, age_b)?];
    let w = stmt.witness(sk, &inputs, &made.openings).map_err(|e| SendError::SelfCheck(e.to_string()))?;
    prover.approve(&Figures { amount: v, fee, change, published: vec![(u32::from(stmt.city_a), owed_a), (u32::from(stmt.city_b), owed_b)] })?;
    let proved = prover.prove(&w)?;
    proved_words(&proved, &words)?;
    let wire = stmt.wire(&proved.proof).map_err(|e| SendError::SelfCheck(e.to_string()))?;
    if wire.len() != len {
        return Err(SendError::SizeMoved { assumed: len, actual: wire.len() });
    }
    *payer = working;
    let change_note = Note { pk: na.pk, amount: change, r: made.r_chg, stamp: req.epoch, commitment: made.chg.commitment, leaf_index: None };
    let paid = Paid { recipient: Address { pk: req.recipient.pk, pk_d: req.recipient.pk_d }, amount: v, rseed: made.rseed_main, stamp: req.epoch };
    Ok(BuiltPayment2 {
        wire,
        statement: stmt,
        selection: sel.clone(),
        nullifiers: [nf_a, nf_b],
        change_note,
        recipient_r: made.r_main,
        change_r: made.r_chg,
        recipient_commitment: made.main.commitment,
        change_commitment: made.chg.commitment,
        warnings: sel.warning.iter().cloned().collect(),
        paid,
    })
}

/// What [`build_payment_plonk`] built: the circuit is the selection's, never the caller's.
#[derive(Clone, Debug)]
pub enum BuiltPlonk {
    One(BuiltPayment),
    Two(BuiltPayment2),
}

impl BuiltPlonk {
    /// Story 21.26a: [`BuiltPayment::sent_record`] of whichever shape was built.
    pub fn sent_record(&self, network: agc_constants::Network) -> crate::store::SentRecord {
        match self {
            BuiltPlonk::One(b) => b.sent_record(network),
            BuiltPlonk::Two(b) => b.sent_record(network),
        }
    }
}

/// THE SELECTION RULE (D-234 section 3): the one-input circuit whenever ONE note covers `amount + owed + fee`; the two-input circuit ONLY when no single note does and two
/// do; otherwise [`SendError::Insufficient`], and never a padded input. Each circuit is proved by its own pinned prover. Each fee is the floor of the length that payment
/// will have: 751 / 1,551 B for one input, 793 / 1,593 B for two, the longer when `payer` holds no confirmed pair with the recipient. A paying amount that needs three or
/// more notes takes more than one transaction: this builds none.
#[allow(clippy::too_many_arguments)]
pub fn build_payment_plonk(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    one: &dyn PlonkProve,
    two: &dyn PlonkProve,
) -> Result<BuiltPlonk, SendError> {
    build_payment_plonk_in_slot(h, keys, payer, notes, exclude, membership, req, one, two, choose_slot())
}

/// [`build_payment_plonk`] under the user's [`SpendSettings`] (Story 22.8): the selection policy, the city of each tuple that owes nothing, the cities never drawn.
#[allow(clippy::too_many_arguments)]
pub fn build_payment_plonk_with(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    one: &dyn PlonkProve,
    two: &dyn PlonkProve,
    settings: &SpendSettings,
) -> Result<BuiltPlonk, SendError> {
    build_payment_plonk_in_slot_with(h, keys, payer, notes, exclude, membership, req, one, two, choose_slot(), settings, &mut rand::rngs::OsRng)
}

/// [`build_payment_plonk`] with the main output's slot named (0 or 1), for either circuit: the seam for a test that needs an order. The selection rule is the same.
#[allow(clippy::too_many_arguments)]
pub fn build_payment_plonk_in_slot(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    one: &dyn PlonkProve,
    two: &dyn PlonkProve,
    slot: usize,
) -> Result<BuiltPlonk, SendError> {
    build_payment_plonk_in_slot_with(h, keys, payer, notes, exclude, membership, req, one, two, slot, &SpendSettings::default(), &mut rand::rngs::OsRng)
}

/// [`build_payment_plonk_in_slot`] under the user's [`SpendSettings`], with the generator of the city draws named (Story 22.8): the seam for a test that needs the draws
/// repeatable. The production builders pass the operating system's.
#[allow(clippy::too_many_arguments)]
pub fn build_payment_plonk_in_slot_with(
    h: &mut Hasher,
    keys: &Keys,
    payer: &mut Payer,
    notes: &[Note],
    exclude: &[Field],
    membership: &dyn Fn(&Note) -> Option<Membership>,
    req: &PaymentRequest,
    one: &dyn PlonkProve,
    two: &dyn PlonkProve,
    slot: usize,
    settings: &SpendSettings,
    rng: &mut dyn rand::RngCore,
) -> Result<BuiltPlonk, SendError> {
    let first = payer.will_handshake(&req.recipient);
    let policy = settings.policy();
    match select_note_with(notes, req.epoch, req.amount, fee_for_size(one_input_len(first)), exclude, policy) {
        Ok(_) => build_payment_one_in_slot_with(h, keys, payer, notes, exclude, membership, req, one, slot, settings, rng).map(BuiltPlonk::One),
        Err(insufficient @ SendError::Insufficient { .. }) => match select_pair_with(notes, req.epoch, req.amount, fee_for_size(two_input_len(first)), exclude, policy) {
            Ok(sel) => {
                let mut draw = CityDraw { settings, rng };
                spend_two_with(h, keys, payer, notes, &sel, membership, req, two, slot, Some(&mut draw)).map(BuiltPlonk::Two)
            },
            // no pair either: the one-note refusal, which names the shortfall of the closest single note
            Err(SendError::Insufficient { .. }) => Err(insufficient),
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
    }
}

/// Opens an output as this wallet's change under `pk`: for a test or a tool that holds the change secret and wants the plaintext of a change it was handed.
pub fn open_change_of(h: &mut Hasher, keys: &Keys, pk: &Field, out: &PairOutput, epoch: u32) -> Result<Option<crate::pair::Plain>, HashError> {
    open_change(h, keys.pair_keys().change_secret(), pk, out, epoch)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    const CASES_ONE: &str = include_str!("../../circuits/plonk/testdata/cases.json");
    const CASES_TWO: &str = include_str!("../../circuits/plonk/testdata/cases2.json");
    /// `circuits/plonk/REGISTRY.md` section 9's known answers of `h`: flag 0, and flag 1 with 800 bytes of pattern 7.
    const H_FLAG_0: &str = "0x035d39663f7cbb3a470afd2d838bd2b02493b6f25157fd208cbd00463ca59592";
    const H_HANDSHAKE: &str = "0x0d12d0b1db8738bfa72fdc7bd330689c0dd30686fc06e0e82362601d5516104e";

    fn bytes<const N: usize>(v: &Value) -> [u8; N] {
        let s = v.as_str().expect("a string");
        let s = s.strip_prefix("0x").unwrap_or(s);
        assert_eq!(s.len(), 2 * N);
        std::array::from_fn(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).expect("hex"))
    }

    fn number<T: std::str::FromStr>(v: &Value) -> T
    where
        T::Err: std::fmt::Debug,
    {
        v.as_str().expect("a string").parse().expect("a number")
    }

    fn path<const N: usize>(v: &Value) -> [Field; N] {
        let a = v.as_array().expect("a path");
        assert_eq!(a.len(), N);
        std::array::from_fn(|i| bytes(&a[i]))
    }

    /// The accept cases whose `trailer_hash` is the hash of a `flag || trailer`: all but the one that holds the hash of no bytes.
    fn accepted(file: &str) -> Vec<Value> {
        let v: Value = serde_json::from_str(file).expect("the vector file");
        v["cases"].as_array().unwrap().iter().filter(|c| c["expect"] == "accept" && c["name"] != "trailer_hash_p_minus_1").cloned().collect()
    }

    fn trailer_of(w: &Value) -> Option<[u8; TRAILER_LEN]> {
        match w["trailer_hash"].as_str().unwrap() {
            H_FLAG_0 => None,
            H_HANDSHAKE => Some(std::array::from_fn(|i| ((i * 7 + 7) % 256) as u8)),
            other => panic!("a trailer hash with no known preimage: {other}"),
        }
    }

    fn output(w: &Value, slot: usize) -> PairOutput {
        PairOutput { commitment: bytes(&w[format!("out{slot}")]), ciphertext: bytes(&w[format!("cipher{slot}")]), tag: bytes(&w[format!("tag{slot}")]) }
    }

    fn openings(w: &Value) -> [Opening; 2] {
        std::array::from_fn(|i| Opening { pk: bytes(&w[format!("pk{i}")]), value: number(&w[format!("v{i}")]), r: bytes(&w[format!("r{i}")]) })
    }

    fn input(w: &Value, suffix: &str) -> PairInput {
        let m = |name: &str| &w[format!("{name}{suffix}")];
        PairInput {
            amount: number(m("amount")),
            r_in: bytes(m("r_in")),
            stamp: number(m("stamp")),
            index: number(m("index")),
            path: path(m("path")),
            age: number(m("age")),
            k: number(m("k")),
            k_path: path(m("k_path")),
        }
    }

    fn statement(w: &Value) -> PairStatement {
        PairStatement {
            root: bytes(&w["root"]),
            nullifier: bytes(&w["nullifier"]),
            epoch: number(&w["epoch"]),
            city: number(&w["city"]),
            fee: number(&w["fee"]),
            owed: number(&w["owed"]),
            out0: output(w, 0),
            out1: output(w, 1),
            trailer: trailer_of(w),
        }
    }

    fn statement2(w: &Value) -> PairStatement2 {
        PairStatement2 {
            root: bytes(&w["root"]),
            nf_a: bytes(&w["nf_a"]),
            nf_b: bytes(&w["nf_b"]),
            epoch: number(&w["epoch"]),
            city_a: number(&w["city_a"]),
            owed_a: number(&w["owed_a"]),
            city_b: number(&w["city_b"]),
            owed_b: number(&w["owed_b"]),
            fee: number(&w["fee"]),
            out0: output(w, 0),
            out1: output(w, 1),
            trailer: trailer_of(w),
        }
    }

    fn json(w: &Witness) -> Value {
        serde_json::from_slice(w.as_bytes()).expect("the witness is JSON")
    }

    #[test]
    fn story_17_27_the_wallet_writes_the_witness_the_vector_files_hold() {
        let one = accepted(CASES_ONE);
        assert_eq!(one.len(), 30);
        for case in &one {
            let w = &case["w"];
            let written = statement(w).witness(&bytes(&w["sk"]), &input(w, ""), &openings(w)).unwrap();
            assert_eq!(&json(&written), w, "{}", case["name"]);
        }
        let two = accepted(CASES_TWO);
        assert_eq!(two.len(), 13);
        for case in &two {
            let w = &case["w"];
            let written = statement2(w).witness(&bytes(&w["sk"]), &[input(w, "_a"), input(w, "_b")], &openings(w)).unwrap();
            assert_eq!(&json(&written), w, "{}", case["name"]);
        }
    }

    #[test]
    fn story_17_27_the_wallet_refuses_two_equal_outputs() {
        let proof = [0u8; PROOF_LEN];

        let case = &accepted(CASES_ONE)[0];
        let w = &case["w"];
        let (sk, spent, opened) = (bytes(&w["sk"]), input(w, ""), openings(w));
        let mut s = statement(w);
        assert!(s.wire(&proof).is_ok() && s.witness(&sk, &spent, &opened).is_ok(), "the control");
        // Equal ciphertexts and tags are not equal outputs.
        s.out1 = PairOutput { commitment: s.out1.commitment, ..s.out0.clone() };
        assert!(s.wire(&proof).is_ok() && s.witness(&sk, &spent, &opened).is_ok());
        // Equal commitments are, whatever else differs.
        let mut s = statement(w);
        s.out1.commitment = s.out0.commitment;
        assert_eq!(s.wire(&proof), Err(PairPayError::EqualOutputs));
        assert_eq!(s.witness(&sk, &spent, &opened).err(), Some(PairPayError::EqualOutputs));

        let case = &accepted(CASES_TWO)[0];
        let w = &case["w"];
        let (sk, spent, opened) = (bytes(&w["sk"]), [input(w, "_a"), input(w, "_b")], openings(w));
        let mut s = statement2(w);
        assert!(s.wire(&proof).is_ok() && s.witness(&sk, &spent, &opened).is_ok(), "the control");
        s.out1.commitment = s.out0.commitment;
        assert_eq!(s.wire(&proof), Err(PairPayError::EqualOutputs));
        assert_eq!(s.witness(&sk, &spent, &opened).err(), Some(PairPayError::EqualOutputs));

        // And a proof of the wrong length is refused by name, by both writers.
        let one = accepted(CASES_ONE);
        for got in [0, PROOF_LEN - 1, PROOF_LEN + 1] {
            assert_eq!(statement(&one[0]["w"]).wire(&vec![0; got]), Err(PairPayError::ProofLength(got)));
            assert_eq!(statement2(w).wire(&vec![0; got]), Err(PairPayError::ProofLength(got)));
        }
    }

    // Story 25.6: what the choice of two coins promises. The selector reads only each note's key, amount, stamp and commitment, so these notes are written by hand.
    // Every note of age 1 owes 0.5 % of its amount rounded UP against the frozen k table, which is one atomic unit above the round figure: 200, 300 and 500 AGC owe
    // 1_000_000_001, 1_500_000_001 and 2_500_000_001 (ceil(amount * (2^64 - k(1)) / 2^64), k(1) read from reference/phase1-math/k_table.bin).
    const AGC: u64 = 1_000_000_000;
    const NOW: u32 = 10;
    const FEE: u64 = 1_000;

    fn coin(id: u8, amount: u64, age: u32) -> Note {
        Note { pk: [1; 32], amount, r: [0; 32], stamp: NOW - age, commitment: [id; 32], leaf_index: None }
    }

    fn choose(notes: &[Note], amount: u64) -> Result<PairSelection, SendError> {
        select_pair_with(notes, NOW, amount, FEE, &[], SelectPolicy::AgeOneFirst)
    }

    /// The refusal's four figures: what is missing, what was needed, what the named coins hold, and the fee.
    fn refusal(notes: &[Note], amount: u64) -> (u128, u128, u128, u64) {
        match choose(notes, amount) {
            Err(SendError::Insufficient { shortfall, needed, closest_covers, fee }) => (shortfall, needed, closest_covers, fee),
            other => panic!("expected a shortfall, got {other:?}"),
        }
    }

    #[test]
    fn story_25_6_a_pair_covers_to_the_last_atomic_unit_and_not_one_below() {
        let notes = [coin(1, 300 * AGC, 1), coin(2, 500 * AGC, 1)];
        // 800 AGC held, less 1_500_000_001 and 2_500_000_001 owed and the fee of 1_000.
        let most = 795_999_998_998;
        assert_eq!(
            choose(&notes, most).expect("an exact cover pays"),
            PairSelection { a: 0, b: 1, age_a: 1, age_b: 1, owed_a: 1_500_000_001, owed_b: 2_500_000_001, fee: FEE, warning: None }
        );
        assert_eq!(refusal(&notes, most + 1), (1, u128::from(800 * AGC) + 1, u128::from(800 * AGC), FEE));
    }

    #[test]
    fn story_25_6_the_refusal_names_the_pair_that_falls_short_by_least() {
        // All received this epoch, so nothing is owed. The pairs hold 300, 400 and 500 AGC: the last one looked at is the nearest.
        let notes = [coin(1, 100 * AGC, 0), coin(2, 200 * AGC, 0), coin(3, 300 * AGC, 0)];
        assert_eq!(refusal(&notes, 1_000 * AGC), (500_000_001_000, 1_000_000_001_000, 500_000_000_000, FEE));
    }

    #[test]
    fn story_25_6_of_two_pairs_equally_short_the_first_in_the_wallets_order_is_named() {
        // The third coin is worth, after the 1_000_000_001 it owes, exactly what the second holds. So the pairs (0, 1) and (0, 2) are short by the same amount but
        // hold and need different figures; which pair is named must not depend on anything but the wallet's order.
        let notes = [coin(1, 300 * AGC, 0), coin(2, 198_999_999_999, 0), coin(3, 200 * AGC, 1)];
        assert_eq!(refusal(&notes, 1_000 * AGC), (501_000_001_001, 1_000_000_001_000, 498_999_999_999, FEE));
    }

    #[test]
    fn story_25_6_of_equal_pairs_the_first_in_the_wallets_order_is_chosen() {
        let notes = [coin(1, 300 * AGC, 1), coin(2, 300 * AGC, 1), coin(3, 300 * AGC, 1)];
        let sel = choose(&notes, 500 * AGC).expect("any two cover");
        assert_eq!((sel.a, sel.b), (0, 1));
    }

    #[test]
    fn story_25_6_with_no_two_coins_to_look_at_the_whole_amount_and_fee_are_short() {
        // One coin (however large) is not a pair, and neither are none: nothing is counted as held.
        let whole = u128::from(1_000 * AGC + FEE);
        assert_eq!(refusal(&[], 1_000 * AGC), (whole, whole, 0, FEE));
        assert_eq!(refusal(&[coin(1, 5_000 * AGC, 1)], 1_000 * AGC), (whole, whole, 0, FEE));
    }
}
