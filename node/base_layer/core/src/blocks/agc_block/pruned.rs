// Copyright 2026. The AggoraCoin Project
//
// Story 6.4 (D-224): **the pruned record: a kept block with its payments' proofs dropped.**
//
// A node that runs with `prune_proofs` keeps, for a block below its rewind floor (`RootWindow::rewind_floor`, the tip minus
// `MAX_REWIND_DEPTH`), this record instead of the block's bytes. A payment is 751 B of which the proof is 512 B (68 %; 1,551 B behind a trailer, Story 24.7a; it was 778 B (66 %) from Story 14.8, D-234, and 6,920 B of which 6,528 B proof before), and a node has
// verified that proof once, when it applied the block; nothing that is consensus reads it again below the floor.
//
//   magic (8) | stripped header (155 B, Story 15.2: no `pow_data`, its digest instead) | coinbase (pk 32 B ‖ tag_field 32 B; absent at height 0) | payment count (u32 LE) |
//   per payment: H(proof) (32 B, Story 13.9) ‖ statement (everything before the proof: 239 B, or 1,039 B behind flag 1, the TRAILER INCLUDED: recovery from the seed needs it, D-848, and the id covers it) |
//   the five extension lists, byte for byte as a block writes them |
//   two-input count (u32 LE) | per two-input payment: H(proof) (32 B) ‖ statement (281 B, or 1,081 B behind flag 1): 313 B or 1,113 B
//
// **What is kept, and why each piece.** The stripped header (Story 15.2, DW-107): every header field but `pow_data`, in its place the
// digest `H(pow_data)` that Story 15.1's header hash chains. The block hash is recomputed from these ([`PrunedHeader::hash_for_network`], which
// calls the one formula [`AgcBlockHeader::header_hash_of_parts`]), and a record is checked against the chain index by it exactly as a full
// block is; the Monero coinbase prefix (1.7 KB to 28 KB a block on P2Pool) is gone. The header service never serves a header from a record (the one exception is the stripped header in a payment status's inclusion evidence, Story 21.8): its proof of
// work cannot be re-checked without the bytes, so a pruned node answers `pruned below F` for a header below its floor. The statement: the ciphertexts a wallet scans, the commitments, the city. The 32-byte `H(proof)`: the id is
// `H(domain ‖ H(statement) ‖ H(proof))` (Story 13.9, D-225), so statement + `H(proof)` rebuild it with no proof, and `body_root` chains it (D-86),
// so it is what lets the record prove it belongs to its header AND ties each statement to its id (`PrunedBlock::check_body_root`, which is the SAME function as a block's, [`super::body_root_from_ids`]).
// The lists: they are small, and they are consensus data a wallet may read. 424 B a payment, not 356 (D-87 §5).
//
// **A pruned record is never a block.** It has its own magic, its own file name in the store, and no function here turns it back into
// an [`super::AgcBlock`]: it cannot be served to a peer as a block, applied, or relayed. Every reader of the kept bytes is told which it
// got (`KeptBlockStore::get_kept`), and a reader that wants a block asks for one (`get`) and is told "not held".
use borsh::{BorshDeserialize, BorshSerialize};
use tari_common::configuration::Network;
use tari_common_types::types::{BlockHash, FixedHash};
use tari_utilities::epoch_time::EpochTime;

use super::{
    body_root_from_ids,
    codec::TWO_INPUT_COUNT_BYTES,
    items::{decode_lists_prefix, DecodedLists},
    AgcBlock,
    AgcBlockError,
    AgcBlockHeader,
    CoinbaseOutput,
    MAX_BLOCK_BYTES,
};
use crate::chain_storage::poseidon2::Field;
use tari_transaction_components::tari_proof_of_work::PowAlgorithm;

use crate::validation::payment::{
    proof_digest,
    one_input_len_at,
    one_input_statement_len_at,
    transaction_id_of_parts,
    two_input_len_at,
    two_input_statement_len_at,
    two_input_transaction_id_of_parts,
    PaymentTransaction,
    TwoInputPayment,
    PAIR_STATEMENT_LEN,
    PAIR_TWO_INPUT_STATEMENT_LEN,
    PAIR_TWO_INPUT_WIRE_LEN,
    PAIR_WIRE_LEN,
    TAG_FIELD_LEN,
};

/// The first bytes of a pruned record. Eight bytes; the last is the format version: 1 kept the id, 2 kept `H(proof)` with the 392 B
/// statement of the 6,920 B payment, 3 (Story 14.8, D-234) keeps `H(proof)` with the 266 B statement of the 778 B payment, 4 (Story 14.8a) adds the
/// sixth list (each two-input payment as `H(proof)` and its 310 B statement), 5 (Story 15.2) replaces the header by the 155 B stripped header
/// ([`PrunedHeader`]: no `pow_data`, its digest instead), **6 (Story 24.7a, D-904) keeps each payment's statement at the length its flag says (239 or 1,039 B;
/// 281 or 1,081 B), the handshake trailer included**. A record of an older version is refused as not a pruned record, never misread at the new offsets.
pub const PRUNED_MAGIC: [u8; 8] = *b"AGCPRN\x00\x06";

/// What one payment costs in a pruned record with NO trailer (flag 0): `H(proof)` and its 239 B statement (the id is rebuilt from them, Story 13.9),
/// **271 B** of its 751 B. A first payment (flag 1) costs [`PRUNED_FIRST_PAYMENT_BYTES`]: the trailer is kept (D-848, the Supervised brief's I-10 question).
/// A bound on a COUNT of entries uses this, the smallest. `design.md` §9.
pub const PRUNED_PAYMENT_BYTES: usize = 32 + PAIR_STATEMENT_LEN;
/// What one first payment (flag 1) costs in a pruned record: `H(proof)` and its 1,039 B statement, **1,071 B** of its 1,551 B.
pub const PRUNED_FIRST_PAYMENT_BYTES: usize = PRUNED_PAYMENT_BYTES + crate::validation::payment::PAIR_TRAILER_LEN;
/// What one TWO-input payment with no trailer costs in a pruned record: `H(proof)` and its 281 B statement, **313 B** (of its 793 B).
pub const PRUNED_TWO_INPUT_BYTES: usize = 32 + PAIR_TWO_INPUT_STATEMENT_LEN;
/// What one first TWO-input payment costs in a pruned record: **1,113 B** (of its 1,593 B).
pub const PRUNED_FIRST_TWO_INPUT_BYTES: usize = PRUNED_TWO_INPUT_BYTES + crate::validation::payment::PAIR_TRAILER_LEN;
const _: () = assert!(PRUNED_PAYMENT_BYTES == 271 && PRUNED_FIRST_PAYMENT_BYTES == 1_071);
const _: () = assert!(PRUNED_TWO_INPUT_BYTES == 313 && PRUNED_FIRST_TWO_INPUT_BYTES == 1_113);

/// What a stripped header costs in a record, fixed: `version` 2 + `height` 8 + `prev_hash` 32 + `timestamp` 8 + `note_root` 32 + `body_root` 32 +
/// `pow_algo` 1 + `H(pow_data)` 32 + `nonce` 8 = **155 B**, whatever the length of the `pow_data` it replaces (asserted in a test).
pub const PRUNED_HEADER_BYTES: usize = 155;

/// **A header without its `pow_data`** (Story 15.2, DW-107): the fields of [`AgcBlockHeader`] in the same order and borsh encoding, with the
/// `pow_data` bytes replaced by their digest (`AgcBlockHeader::pow_data_digest_for_network`). It names the same block
/// ([`Self::hash_for_network`]) and links to its neighbours by `prev_hash`, and it is local policy: never on the wire, never turned back
/// into a header.
#[derive(Clone, Debug, PartialEq, Eq, BorshSerialize, BorshDeserialize)]
pub struct PrunedHeader {
    pub version: u16,
    pub height: u64,
    pub prev_hash: BlockHash,
    pub timestamp: EpochTime,
    pub note_root: Field,
    pub body_root: FixedHash,
    pub pow_algo: PowAlgorithm,
    /// `H(pow_data)`, Story 15.1's digest.
    pub pow_data_digest: FixedHash,
    pub nonce: u64,
}

impl PrunedHeader {
    /// The stripped form of a full header under `network`.
    pub fn from_header(network: Network, h: &AgcBlockHeader) -> Self {
        PrunedHeader {
            version: h.version,
            height: h.height,
            prev_hash: h.prev_hash,
            timestamp: h.timestamp,
            note_root: h.note_root,
            body_root: h.body_root,
            pow_algo: h.pow.pow_algo,
            pow_data_digest: h.pow_data_digest_for_network(network),
            nonce: h.nonce,
        }
    }

    /// The block hash, from the kept parts: Story 15.1's one formula over the mining hash (one formula too) and the digest.
    pub fn hash_for_network(&self, network: Network) -> FixedHash {
        let mining = AgcBlockHeader::mining_hash_of_parts(
            network,
            self.version,
            self.height,
            &self.prev_hash,
            self.timestamp,
            &self.note_root,
            &self.body_root,
        );
        AgcBlockHeader::header_hash_of_parts(network, &mining, self.pow_algo, &self.pow_data_digest, self.nonce)
    }

    /// The fixed [`PRUNED_HEADER_BYTES`] encoding.
    pub fn encode(&self) -> Vec<u8> {
        borsh::to_vec(self).expect("a fixed-size header encodes")
    }

    /// Decodes exactly one stripped header from the front of `bytes`, returning it and the bytes after it. Short bytes are refused.
    pub fn decode(bytes: &[u8]) -> Result<(Self, &[u8]), PrunedError> {
        let (raw, rest) = split(bytes, PRUNED_HEADER_BYTES, "header")?;
        let header = Self::try_from_slice(raw).map_err(|e| AgcBlockError::HeaderDecode(e.to_string()))?;
        Ok((header, rest))
    }
}

/// Why a pruned record could not be made or read.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrunedError {
    /// The bytes do not start with [`PRUNED_MAGIC`].
    #[error("these bytes are not a pruned record")]
    NotPruned,
    /// The block (or the record) is malformed; the codec's own reason is carried whole.
    #[error("{0}")]
    Block(#[from] AgcBlockError),
    /// The record ends inside a section.
    #[error("the pruned record ends inside its {section}: needed {needed} bytes, found {found}")]
    Truncated { section: &'static str, needed: usize, found: usize },
    /// The ids, coinbase and lists do not hash to the header's `body_root`: the bytes are not this header's body.
    #[error("the pruned record does not commit to its header: its body_root differs from the header's")]
    BodyRootMismatch,
    /// The stripped header does not hash to the full header's hash: nothing is pruned (the record must name the same block).
    #[error("the stripped header does not hash to the block's hash")]
    HeaderHashMismatch,
    /// A statement did not decode (it is a fixed layout, so this is damage).
    #[error("statement {index} does not decode: {why}")]
    Statement { index: usize, why: String },
}

/// One payment of a pruned block: the digest of its dropped proof, and the statement it proved (239 B, or 1,039 B with the trailer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrunedPayment {
    pub proof_digest: [u8; 32],
    pub statement: Vec<u8>,
}

impl PrunedPayment {
    /// The payment's transaction id, rebuilt from the statement and `H(proof)` (identical to the full payment's).
    pub fn id(&self, network: Network) -> FixedHash {
        transaction_id_of_parts(network, &self.statement, &self.proof_digest)
    }
}

/// Story 14.8a: one two-input payment of a pruned block: the digest of its dropped proof, and its statement (281 B, or 1,081 B with the trailer).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PrunedTwoInput {
    pub proof_digest: [u8; 32],
    pub statement: Vec<u8>,
}

impl PrunedTwoInput {
    /// The two-input transaction id, rebuilt from the statement and `H(proof)` (identical to the full payment's).
    pub fn id(&self, network: Network) -> FixedHash {
        two_input_transaction_id_of_parts(network, &self.statement, &self.proof_digest)
    }
}

/// A pruned block, decoded.
#[derive(Clone, Debug)]
pub struct PrunedBlock {
    pub header: PrunedHeader,
    pub coinbase: Option<CoinbaseOutput>,
    pub payments: Vec<PrunedPayment>,
    /// The five lists, decoded from the bytes the record kept.
    pub lists: DecodedLists,
    /// Story 14.8a: the sixth list, as `H(proof)` and statement each.
    pub two_input: Vec<PrunedTwoInput>,
}

/// True iff `bytes` is (or claims to be) a pruned record: it starts with the magic.
pub fn is_pruned_record(bytes: &[u8]) -> bool {
    bytes.starts_with(&PRUNED_MAGIC)
}

/// `count` payments one after another by their flags: `(their bytes, the bytes after them)`. `len_at` reads one payment's length off its first bytes.
fn scan<'a>(
    mut rest: &'a [u8],
    count: usize,
    len_at: fn(&[u8]) -> Result<usize, crate::validation::payment::WireError>,
    wrap: fn(usize, crate::validation::payment::WireError) -> AgcBlockError,
) -> Result<(&'a [u8], &'a [u8]), AgcBlockError> {
    let whole = rest;
    let mut used = 0usize;
    for index in 0..count {
        let len = len_at(rest).map_err(|source| wrap(index, source))?;
        used += len;
        rest = &rest[len..];
    }
    Ok(whole.split_at(used))
}

fn split<'a>(bytes: &'a [u8], n: usize, section: &'static str) -> Result<(&'a [u8], &'a [u8]), PrunedError> {
    if bytes.len() < n {
        return Err(PrunedError::Truncated { section, needed: n, found: bytes.len() });
    }
    Ok(bytes.split_at(n))
}

/// **Makes the pruned record of a full block's bytes.** The block's payments are hashed (their ids), the five lists are decoded, and the
/// body root the ids, the coinbase and the lists give MUST equal the header's: so a damaged full file is never pruned (the damage would be
/// made permanent) and the record that is returned provably belongs to its header. No proof is decoded or verified: the block was applied.
pub fn prune_block_bytes(network: Network, full: &[u8]) -> Result<Vec<u8>, PrunedError> {
    let (header, rest) = AgcBlock::decode_header(full)?;
    // Story 17.20: the record's layout is version 0's list set; any other is refused by name (the root recompute below reads the header's version).
    super::lists::require_pruned_layout(header.version)?;
    let stripped = PrunedHeader::from_header(network, &header);
    if stripped.hash_for_network(network) != header.hash_for_network(network) {
        return Err(PrunedError::HeaderHashMismatch);
    }
    let coinbase_len = if header.height == 0 { 0 } else { 32 + TAG_FIELD_LEN };
    let (coinbase_raw, rest) = split(rest, coinbase_len, "coinbase")?;
    let coinbase = if coinbase_raw.is_empty() {
        None
    } else {
        let (pk, tag_field) = coinbase_raw.split_at(32);
        Some(CoinbaseOutput::from_slices(pk, tag_field)?)
    };
    let (count_raw, rest) = split(rest, 4, "payment count")?;
    let count = u32::from_le_bytes(count_raw.try_into().expect("4 bytes"));
    let each = PAIR_WIRE_LEN; // a bound on a COUNT: the smallest a payment is
    let needed = (count as usize).checked_mul(each);
    if needed.map_or(true, |n| n > rest.len()) {
        return Err(AgcBlockError::PaymentCountMismatch { count, each, found: rest.len() }.into());
    }
    let (payments_raw, tail) = scan(rest, count as usize, one_input_len_at, |index, source| AgcBlockError::Payment { index, source })?;
    let ((awards, stage_actions, cancels, foundation, term), two_tail) = decode_lists_prefix(tail)?;
    let lists_raw = &tail[..tail.len() - two_tail.len()];
    // Story 14.8a: the sixth list, as a block writes it (its count accounts for exactly the bytes that remain).
    let (two_count_raw, two_raw) = split(two_tail, TWO_INPUT_COUNT_BYTES, "two-input count")?;
    let two_count = u32::from_le_bytes(two_count_raw.try_into().expect("4 bytes"));
    if (two_count as usize).checked_mul(PAIR_TWO_INPUT_WIRE_LEN).map_or(true, |n| n > two_raw.len()) {
        return Err(AgcBlockError::TwoInputCountMismatch { count: two_count, each: PAIR_TWO_INPUT_WIRE_LEN, found: two_raw.len() }.into());
    }
    let (two_payments_raw, two_after) = scan(two_raw, two_count as usize, two_input_len_at, |index, source| AgcBlockError::TwoInputPayment { index, source })?;
    if !two_after.is_empty() {
        return Err(AgcBlockError::TrailingBytes { found: two_after.len() }.into());
    }

    let mut out = Vec::with_capacity(
        PRUNED_MAGIC.len() +
            PRUNED_HEADER_BYTES +
            coinbase_raw.len() +
            4 +
            (payments_raw.len() + count as usize * 32).saturating_sub(count as usize * crate::validation::payment::PROOF_LEN) +
            lists_raw.len() +
            TWO_INPUT_COUNT_BYTES +
            (two_payments_raw.len() + two_count as usize * 32).saturating_sub(two_count as usize * crate::validation::payment::PROOF_LEN),
    );
    out.extend_from_slice(&PRUNED_MAGIC);
    out.extend_from_slice(&stripped.encode());
    out.extend_from_slice(coinbase_raw);
    out.extend_from_slice(&count.to_le_bytes());
    let mut ids = Vec::with_capacity(count as usize);
    let mut at = payments_raw;
    for index in 0..count as usize {
        let len = one_input_len_at(at).map_err(|source| AgcBlockError::Payment { index, source })?;
        let (chunk, after) = at.split_at(len);
        at = after;
        let (statement, proof) = chunk.split_at(len - crate::validation::payment::PROOF_LEN);
        let digest = proof_digest(proof);
        out.extend_from_slice(&digest);
        out.extend_from_slice(statement);
        ids.push(transaction_id_of_parts(network, statement, &digest));
    }
    out.extend_from_slice(lists_raw);
    out.extend_from_slice(two_count_raw);
    let mut two_ids = Vec::with_capacity(two_count as usize);
    let mut at = two_payments_raw;
    for index in 0..two_count as usize {
        let len = two_input_len_at(at).map_err(|source| AgcBlockError::TwoInputPayment { index, source })?;
        let (chunk, after) = at.split_at(len);
        at = after;
        let (statement, proof) = chunk.split_at(len - crate::validation::payment::PROOF_LEN);
        let digest = proof_digest(proof);
        out.extend_from_slice(&digest);
        out.extend_from_slice(statement);
        two_ids.push(two_input_transaction_id_of_parts(network, statement, &digest));
    }
    let root = body_root_from_ids(network, header.version, coinbase.as_ref(), &ids, &awards, &stage_actions, &cancels, &foundation, &term, &two_ids)?;
    if root != header.body_root {
        return Err(PrunedError::BodyRootMismatch);
    }
    Ok(out)
}

impl PrunedBlock {
    /// The stripped header of a pruned record and the bytes after it. Reads nothing else.
    pub fn decode_header(bytes: &[u8]) -> Result<(PrunedHeader, &[u8]), PrunedError> {
        let rest = bytes.strip_prefix(&PRUNED_MAGIC).ok_or(PrunedError::NotPruned)?;
        PrunedHeader::decode(rest)
    }

    /// Decodes a pruned record, rejecting anything that is not exactly what [`prune_block_bytes`] writes. It does NOT check the body root
    /// against the header (that is [`PrunedBlock::check_body_root`], which needs the network).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, PrunedError> {
        if bytes.len() > MAX_BLOCK_BYTES {
            return Err(AgcBlockError::TooLarge { found: bytes.len(), max: MAX_BLOCK_BYTES }.into());
        }
        let (header, rest) = Self::decode_header(bytes)?;
        super::lists::require_pruned_layout(header.version)?;
        let coinbase_len = if header.height == 0 { 0 } else { 32 + TAG_FIELD_LEN };
        let (coinbase_raw, rest) = split(rest, coinbase_len, "coinbase")?;
        let coinbase = if coinbase_raw.is_empty() {
            None
        } else {
            let (pk, tag_field) = coinbase_raw.split_at(32);
            Some(CoinbaseOutput::from_slices(pk, tag_field)?)
        };
        let (count_raw, rest) = split(rest, 4, "payment count")?;
        let count = u32::from_le_bytes(count_raw.try_into().expect("4 bytes"));
        // Bounded by the bytes that remain before anything is allocated, at the SMALLEST an entry is (a bound on a COUNT uses the smaller length).
        let needed = (count as usize).checked_mul(PRUNED_PAYMENT_BYTES);
        if needed.map_or(true, |n| n > rest.len()) {
            return Err(PrunedError::Truncated {
                section: "payments",
                needed: needed.unwrap_or(usize::MAX),
                found: rest.len(),
            });
        }
        // Each entry is `H(proof)` then a statement as long as ITS flag says (239 B, or 1,039 B behind flag 1).
        let mut payments = Vec::with_capacity(count as usize);
        let mut tail = rest;
        for index in 0..count as usize {
            let (digest, after) = split(tail, 32, "payments")?;
            let len = one_input_statement_len_at(after).map_err(|e| PrunedError::Statement { index, why: e.to_string() })?;
            let (statement, after) = after.split_at(len);
            tail = after;
            payments.push(PrunedPayment { proof_digest: digest.try_into().expect("32 bytes"), statement: statement.to_vec() });
        }
        let (lists, two_tail) = decode_lists_prefix(tail)?;
        // Story 14.8a: the sixth list's count, then exactly that many entries (each as long as its flag says), and nothing after.
        let (two_count_raw, two_raw) = split(two_tail, TWO_INPUT_COUNT_BYTES, "two-input count")?;
        let two_count = u32::from_le_bytes(two_count_raw.try_into().expect("4 bytes"));
        let two_needed = (two_count as usize).checked_mul(PRUNED_TWO_INPUT_BYTES);
        if two_needed.map_or(true, |n| n > two_raw.len()) {
            return Err(PrunedError::Truncated { section: "two-input payments", needed: two_needed.unwrap_or(usize::MAX), found: two_raw.len() });
        }
        let mut two_input = Vec::with_capacity(two_count as usize);
        let mut tail = two_raw;
        for index in 0..two_count as usize {
            let (digest, after) = split(tail, 32, "two-input payments")?;
            let len = two_input_statement_len_at(after).map_err(|e| PrunedError::Statement { index, why: e.to_string() })?;
            let (statement, after) = after.split_at(len);
            tail = after;
            two_input.push(PrunedTwoInput { proof_digest: digest.try_into().expect("32 bytes"), statement: statement.to_vec() });
        }
        if !tail.is_empty() {
            return Err(AgcBlockError::TrailingBytes { found: tail.len() }.into());
        }
        Ok(PrunedBlock { header, coinbase, payments, lists, two_input })
    }

    /// The body root the record's ids, coinbase and lists give: the same function as a full block's ([`body_root_from_ids`]).
    pub fn body_root(&self, network: Network) -> Result<FixedHash, PrunedError> {
        let ids: Vec<FixedHash> = self.payments.iter().map(|p| p.id(network)).collect();
        let two_ids: Vec<FixedHash> = self.two_input.iter().map(|p| p.id(network)).collect();
        let (awards, stage_actions, cancels, foundation, term) = &self.lists;
        Ok(body_root_from_ids(network, self.header.version, self.coinbase.as_ref(), &ids, awards, stage_actions, cancels, foundation, term, &two_ids)?)
    }

    /// Whether the record belongs to its header: its body root is the header's.
    pub fn check_body_root(&self, network: Network) -> Result<(), PrunedError> {
        if self.body_root(network)? == self.header.body_root {
            Ok(())
        } else {
            Err(PrunedError::BodyRootMismatch)
        }
    }

    /// The payments as statements: every field of a payment except the proof, which is EMPTY. What a wallet-facing read needs (ciphertexts,
    /// tags, commitments, the city). ⛔ Not payments a node may verify, relay or encode; see [`PaymentTransaction::from_statement_bytes`].
    pub fn statements(&self) -> Result<Vec<PaymentTransaction>, PrunedError> {
        self.payments
            .iter()
            .enumerate()
            .map(|(index, p)| {
                PaymentTransaction::from_statement_bytes(&p.statement)
                    .map_err(|e| PrunedError::Statement { index, why: e.to_string() })
            })
            .collect()
    }

    /// Story 14.8a: the sixth list's payments as statements (no proof): what a wallet-facing read needs of them. The same caveat as [`Self::statements`].
    pub fn two_input_statements(&self) -> Result<Vec<TwoInputPayment>, PrunedError> {
        self.two_input
            .iter()
            .enumerate()
            .map(|(index, p)| {
                TwoInputPayment::from_statement_bytes(&p.statement).map_err(|e| PrunedError::Statement { index, why: e.to_string() })
            })
            .collect()
    }
}
