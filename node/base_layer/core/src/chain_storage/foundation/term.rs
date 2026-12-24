// Copyright 2026. The AggoraCoin Project
//
// Story 10.2 (D-208, D-211, D-214, D-215): **a Foundation term decision, carried in a block: sealed first, then uploaded in chunks.**
// `docs/mechanisms.md` §3 item 9 is the rule; §2 defines every constant used here (`DECISION_NOTICE_EPOCHS`, `REMOVAL_WINDOW_EPOCHS`,
// `REMOVAL_REASON_MAX_BYTES`, `TERM_CHUNKS_PER_BLOCK`, `TERM_CHUNK_MAX_BYTES`, `TERM_SEAL_MAX_REVISIONS`, `TERM_MAX_CHUNKS`,
// `TERM_SEAL_MAX_BYTES`), and this file defines none of them.
//
// **The two messages.**
//
// * The SEAL is small and carries the Foundation's m-of-n signature (the SAME signer set and the SAME rule as a Foundation payment:
//   `check_signature_set`). It commits to a Merkle root over the chunks, the chunk count, the `total` yearly accrual the decision
//   makes, and the removals with their public reasons. A boundary's seals carry a `revision` (1 to 8), each EXACTLY the latest plus
//   one (Story 17.19, EA-6): "the last seal wins" means the last INCLUDED, so without a revision an old valid seal could be replayed
//   inside the window (Jean, D-214).
// * A CHUNK is unsigned: `boundary_epoch`, `index`, typed entries and a Merkle path to the seal's root. It names no revision and no chunk
//   count: both come from the seal, and the leaf commits to them, so a chunk of another revision fails the path. Anyone may relay a chunk
//   and nobody can forge or race one, because it is checked against a root the Foundation signed (Heiko, D-211 §1.5).
//
// **The tree.** RFC 6962/9162 shape, fixed by `chunk_count` alone (the split at the largest power of two below the size, so there is no
// duplicate-last padding), with SEPARATE domain tags for a leaf and a node. A leaf commits `(boundary, revision, index, chunk_count,
// entries)`. An empty tree (a seal with no chunks: a decision of removals only, or the Foundation withdrawing an earlier decision) has its
// own root.
//
// **The rules the chain enforces are arithmetic, never legitimacy** (`mechanisms.md` §3 item 3): the signature, the ceiling, the Merkle
// root, the cutoff, the removal window, ascending city ids, no entry equal to the genesis rate, the running sum, the exact total at
// completion. A removal's reason is recorded and public and is never judged.
//
// **The state, and who owns it.** This story OWNS the pending seal and the received chunk set, in rows of this table, rewindable by an
// undo log under `journal_key(height)`: every key a block's term items write is journalled with its before-image, and the Foundation's
// balance (which pays the items' fee) with it. Applying a decision (the accrual, the removal) is Story 10.3's and 10.5's: this file only
// answers `decision_for(boundary)`.
//
//   rows (first byte; none of these collides with the account's 1-byte or 9-byte keys of the 0x00-0x30 families):
//   0x40 ‖ boundary (4, BE)                                  → the latest accepted seal: height (8, BE) ‖ the seal's wire bytes
//   0x50 ‖ boundary (4) ‖ revision (4)                       → progress: chunks received (4, BE) ‖ sum of their entries' amounts (16, BE)
//   0x60 ‖ boundary (4) ‖ revision (4) ‖ index (4)           → one received chunk's wire bytes
//   0x70 ‖ height (8, BE)                                     → the undo log of the block at that height
//   0x80 ‖ height (8, BE)                                     → the PUBLIC RECORD of the block's term fees: the fee the Foundation paid (16, BE).
//                                                              The audit replays the Foundation's balance from these, as from the payments' records.
//
// ⛔ Chunks of a superseded revision stay in the table (their rows are bounded: 8 revisions of at most `TERM_MAX_CHUNKS` chunks of
// `TERM_CHUNK_MAX_BYTES`, per boundary, and every one was paid for by the Foundation's own fee). Only the latest seal's revision is read.
// ⛔ A seal may name only THE NEXT boundary (`NotTheNextBoundary`): a decision lasts one term (§3 item 5), and a seal for a boundary
// many terms away would only be state for nothing.
use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use super::{
    check_signature_set,
    purpose_char_is_blank,
    purpose_char_is_not_text,
    put_signature,
    FoundationAccount,
    FoundationPaymentError,
    FoundationSignature,
    FoundationStoreError,
    FOUNDATION_SIGNATURE_WIRE_BYTES,
    MAX_FOUNDATION_SIGNATURES,
};
use super::rekey::{CityRekeyBatch, StandingFn, TAG_REKEY};
use crate::chain_storage::{authority_sig::HybridSecret, key_check::usable_hybrid_key};

/// The domain tag of the digest the Foundation's signers sign over a seal (`P(tag)` of `mechanisms.md` §1.2 begins it, D-212).
pub const TERM_SEAL_DOMAIN: &[u8] = b"AGC/v1/term-seal";
const _: () = assert!(TERM_SEAL_DOMAIN.len() <= phase1_math::CHAIN_TAG_MAX_BYTES);
/// The Merkle tree's separate tags: a leaf, an interior node, and the root of a tree with no leaf.
pub const TERM_LEAF_DOMAIN: &[u8] = b"AGC/v1/term-leaf";
pub const TERM_NODE_DOMAIN: &[u8] = b"AGC/v1/term-node";
pub const TERM_EMPTY_DOMAIN: &[u8] = b"AGC/v1/term-empty";

const SEAL_KEY: u8 = 0x40;
const PROGRESS_KEY: u8 = 0x50;
const CHUNK_KEY: u8 = 0x60;
const TERM_JOURNAL_KEY: u8 = 0x70;
const TERM_FEE_KEY: u8 = 0x80;

/// The wire tags of a [`TermItem`] (the byte that opens it).
const TAG_SEAL: u8 = 0x00;
const TAG_CHUNK: u8 = 0x01;
/// The wire kinds of a [`TermEntry`].
const ENTRY_RATE: u8 = 0x00;
const ENTRY_ADD: u8 = 0x01;

/// The wire sizes of the entries: a rate (kind, city, amount) and an addition (kind, city, zone, amount, key). ⭐ Story 23.3 (D-844): an added city's key is the
/// 64-byte hybrid key (`mechanisms.md` §1.5), so an addition is 78 bytes, not 46.
pub const RATE_ENTRY_WIRE: usize = 1 + 4 + 8;
pub const ADD_ENTRY_WIRE: usize = 1 + 4 + 1 + 8 + phase1_math::HYBRID_KEY_BYTES;
/// A chunk's fixed part: tag, boundary, index, entry count, path count.
const CHUNK_FIXED_WIRE: usize = 1 + 4 + 4 + 2 + 1;
/// The fewest bytes one term item can take (an empty chunk): what a declared list count is bounded by before anything is allocated.
pub const TERM_ITEM_MIN_WIRE: usize = CHUNK_FIXED_WIRE;
/// A seal's fixed part: tag, boundary, revision, chunk count, root, total, removal count, signature count.
const SEAL_FIXED_WIRE: usize = 1 + 4 + 4 + 4 + 32 + 8 + 2 + 2;
/// The deepest Merkle path a seal of `TERM_MAX_CHUNKS` leaves can need.
pub const MAX_PATH_LEN: usize = 8;
const _: () = assert!(1usize << MAX_PATH_LEN >= phase1_math::TERM_MAX_CHUNKS as usize);
/// The most entries a chunk can hold, by its size bound: what a decode checks a declared count against before it allocates.
const MAX_ENTRIES_PER_CHUNK: usize = phase1_math::TERM_CHUNK_MAX_BYTES / RATE_ENTRY_WIRE;
/// A removal's fixed part: city, reason code, reason length.
const REMOVAL_FIXED_WIRE: usize = 4 + 2 + 2;
// ⭐ Story 23.4 (D-846): a seal that carries the most signatures an item may carry fits its limit, with room for its removals
// (`24,576 − 57 − 2 × 7,924 = 8,671` bytes of them).
const _: () = assert!(SEAL_FIXED_WIRE + MAX_FOUNDATION_SIGNATURES * FOUNDATION_SIGNATURE_WIRE_BYTES <= phase1_math::TERM_SEAL_MAX_BYTES);

/// Every reason a term item is refused, each its own named reason. A block carrying one is refused as the block's fault.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TermError {
    // ---- the list's form (no state) ----
    #[error("a block carries {count} term seals, over the one it may carry")]
    TooManySeals { count: usize },
    #[error("a block carries {count} term chunks, over TERM_CHUNKS_PER_BLOCK ({max})")]
    TooManyChunks { count: usize, max: usize },
    #[error("the block's seal is not the first of its term items: the seal comes before the chunks it commits")]
    SealNotFirst,
    #[error("boundary epoch {boundary} is not a term boundary above genesis (a multiple of DECISION_TERM_EPOCHS, at least one term)")]
    NotATermBoundary { boundary: u32 },
    #[error("revision {revision} is outside 1 to TERM_SEAL_MAX_REVISIONS ({max})")]
    RevisionOutOfRange { revision: u32, max: u32 },
    #[error("a seal commits to {count} chunks, over TERM_MAX_CHUNKS ({max})")]
    ChunkCountOverBound { count: u32, max: u32 },
    #[error("a seal is {len} bytes on the wire, over TERM_SEAL_MAX_BYTES ({max})")]
    SealTooLarge { len: usize, max: usize },
    #[error("a chunk is {len} bytes on the wire, over TERM_CHUNK_MAX_BYTES ({max})")]
    ChunkTooLarge { len: usize, max: usize },
    #[error("the decision's total {total} exceeds CITY_ACCRUAL_CEILING ({ceiling})")]
    CeilingExceeded { total: u128, ceiling: u128 },
    #[error("the removals are not in strictly increasing city order (city {city} after {previous})")]
    RemovalsNotAscending { previous: u32, city: u32 },
    #[error("removal of city {city}: the id is at or past CITY_ID_BOUND")]
    RemovalCityOutOfBound { city: u32 },
    #[error("removal of city {city} carries no reason (empty, or only spaces, punctuation or invisible characters): a reason is mandatory and public")]
    RemovalReasonMissing { city: u32 },
    #[error("removal of city {city}: the reason is {len} bytes, over REMOVAL_REASON_MAX_BYTES ({max})")]
    RemovalReasonTooLong { city: u32, len: usize, max: usize },
    #[error("removal of city {city}: the reason is not readable text (invalid UTF-8, or a control or bidi character)")]
    RemovalReasonNotText { city: u32 },
    #[error("a chunk carries no entry")]
    EmptyChunk,
    #[error("the entries are not in strictly increasing city order (city {city} after {previous})")]
    EntriesNotAscending { previous: u32, city: u32 },
    #[error("entry for city {city}: the id is at or past CITY_ID_BOUND")]
    EntryCityOutOfBound { city: u32 },
    #[error("addition of city {city}: zone {zone} is not one of the five")]
    AddZoneOutOfRange { city: u32, zone: u8 },
    #[error("addition of city {city}: the key is not a usable public key")]
    AddKeyUnusable { city: u32 },
    #[error("a Merkle path of {len} hashes, over the {max} a seal of TERM_MAX_CHUNKS leaves needs")]
    PathTooLong { len: usize, max: usize },
    // ---- the state's rules ----
    #[error("a seal at epoch {epoch} must name the next boundary, {expected}, and names {boundary}")]
    NotTheNextBoundary { boundary: u32, expected: u64, epoch: u32 },
    #[error("a seal for boundary {boundary} was offered at epoch {epoch}, after the cutoff (DECISION_NOTICE_EPOCHS before the boundary)")]
    SealAfterCutoff { boundary: u32, epoch: u32 },
    #[error("a chunk for boundary {boundary} was offered at epoch {epoch}, after the cutoff (DECISION_NOTICE_EPOCHS before the boundary)")]
    ChunkAfterCutoff { boundary: u32, epoch: u32 },
    #[error("a seal that removes a city for boundary {boundary} was offered at epoch {epoch}, outside REMOVAL_WINDOW_EPOCHS (the last two years of the term)")]
    RemovalOutsideWindow { boundary: u32, epoch: u32 },
    #[error("seal revision {got} is not the next one: the boundary's latest revision is {latest}, and a seal MUST be exactly the next one (latest + 1), so an older seal is never replayed and none is skipped")]
    RevisionNotNext { latest: u32, got: u32 },
    #[error("the seal's signatures: {0}")]
    Signature(FoundationPaymentError),
    #[error("a chunk for boundary {boundary} arrived with no seal recorded for it: the seal comes first")]
    NoSealForChunk { boundary: u32 },
    #[error("chunk index {index} is outside the seal's {count} chunks")]
    ChunkIndexOutOfRange { index: u32, count: u32 },
    #[error("chunk {index} of boundary {boundary} was already received")]
    DuplicateChunk { boundary: u32, index: u32 },
    #[error("chunk {index} does not belong to the sealed decision: its leaf and Merkle path do not reach the seal's root")]
    ChunkNotInSeal { index: u32 },
    #[error("the cities are not in strictly increasing order across chunks {before} and {after} (city {city} after {previous})")]
    CitiesNotAscendingAcrossChunks { before: u32, after: u32, previous: u32, city: u32 },
    #[error("city {city} is both removed by the seal and given an entry by a chunk")]
    EntryForRemovedCity { city: u32 },
    #[error("city {city} is not on the genesis roster, so it cannot take a rate entry")]
    RateEntryNotARosterCity { city: u32 },
    #[error("the rate entry for city {city} equals its genesis rate: a decision lists only what differs")]
    RateEntryEqualsGenesis { city: u32 },
    #[error("city {city} is on the genesis roster, so it cannot be added")]
    AddEntryOnRoster { city: u32 },
    #[error("city {city} was already added by an earlier decision: a city id is never reused")]
    AddEntryAlreadyAdded { city: u32 },
    #[error("addition of city {city}: ids are allocated strictly in sequence and the next free id is {expected}")]
    AddNotSequential { city: u32, expected: u32 },
    #[error("addition of city {city}: the key is the key of a genesis city, an earlier addition, the Foundation or the founder checkpoints (or another addition of this decision): one key per city")]
    AddKeyNotDistinct { city: u32 },
    #[error("the chunk would take the running sum of entry amounts to {running}, past the seal's total {total}")]
    SumExceedsTotal { running: u128, total: u64 },
    #[error("the complete decision totals {computed} but the seal says {sealed}")]
    TotalMismatch { computed: i128, sealed: u64 },
    #[error("the term items' fees of {needed} exceed the Foundation's balance {balance}")]
    ExceedsBalance { needed: u128, balance: u128 },
    // ---- the city re-key (Story 16.24, D-812; `mechanisms.md` §5 item 11) ----
    #[error("a re-key batch names {count} cities: from 1 to REKEY_BATCH_MAX_ENTRIES ({max}) are allowed")]
    RekeyEntryCount { count: usize, max: usize },
    #[error("a re-key batch is {len} bytes on the wire, over REKEY_ITEM_MAX_BYTES ({max})")]
    RekeyTooLarge { len: usize, max: usize },
    #[error("a block carries {count} re-key batches, over REKEY_ITEMS_PER_BLOCK ({max})")]
    TooManyRekeys { count: usize, max: usize },
    #[error("city {city} is named by two re-key batches of one block")]
    RekeyCityTwiceInBlock { city: u32 },
    #[error("the re-key entries are not in strictly increasing city order (city {city} after {previous})")]
    RekeyEntriesNotAscending { previous: u32, city: u32 },
    #[error("re-key entry for city {city}: the id is at or past CITY_ID_BOUND")]
    RekeyCityOutOfBound { city: u32 },
    #[error("a re-key batch carries no reason (empty, or only spaces, punctuation or invisible characters): a reason is mandatory and public")]
    RekeyReasonMissing,
    #[error("a re-key reason is {len} bytes, over REMOVAL_REASON_MAX_BYTES ({max})")]
    RekeyReasonTooLong { len: usize, max: usize },
    #[error("a re-key reason is not readable text (invalid UTF-8, or a control or bidi character)")]
    RekeyReasonNotText,
    #[error("a re-key batch comes before a term seal or chunk: the fifth list is a seal, then chunks, then re-key batches")]
    RekeyNotLast,
    #[error("the re-key batch expired: not_after_epoch {not_after_epoch} is before the block's epoch {epoch}")]
    RekeyExpired { not_after_epoch: u32, epoch: u32 },
    #[error("the re-key batch is not includable yet: not_after_epoch {not_after_epoch} is more than REKEY_VALID_EPOCHS past the block's epoch {epoch}")]
    RekeyTooEarly { not_after_epoch: u32, epoch: u32 },
    #[error("re-key of city {city}: it is on no roster")]
    RekeyCityNotOnRoster { city: u32 },
    #[error("re-key of city {city}: it is admitted at epoch {admission_epoch}, after the block's epoch {epoch} (CityNotYetAdmitted)")]
    CityNotYetAdmitted { city: u32, admission_epoch: u32, epoch: u32 },
    #[error("re-key of city {city}: the Foundation removed it, and a removed city cannot be re-keyed")]
    RekeyCityRemoved { city: u32 },
    #[error("re-key of city {city}: revision {got} is not the next one after the city's latest {latest}: a revision is exactly the latest + 1, so an old re-key is never replayed and none can jump ahead")]
    RekeyRevisionNotNext { city: u32, latest: u32, got: u32 },
    #[error("re-key of city {city}: the new key is not a usable public key")]
    RekeyKeyUnusable { city: u32 },
    #[error("re-key of city {city}: the new key is already used (a genesis or added city's, a Foundation signer's, a founder checkpoint key, one a re-key ever named, or another entry's): a key is never assigned twice")]
    RekeyKeyNotDistinct { city: u32 },
    #[error("the re-key's Foundation signatures: {0}")]
    RekeyFoundationSignature(FoundationPaymentError),
    #[error("the re-key's founder signatures: {0}")]
    RekeyFounderSignature(FoundationPaymentError),
    #[error("this network has no founder checkpoint key, so no re-key can verify (a LocalNet build without the localnet-checkpoint-signer feature)")]
    RekeyNoFounderKeys,
    #[error("one key, or a half of one, serves both roles of the re-key: the two roles must be two different keys")]
    RekeySameKeyBothRoles,
    // ---- the machine's ----
    #[error("the Foundation's counters overflowed")]
    Overflow,
    #[error("a term undo log already exists for height {height}: a block's term items are applied once")]
    JournalAlreadyExists { height: u64 },
    #[error("a term row is malformed: {0}")]
    Malformed(String),
}

impl TermError {
    /// `true` if the refusal is a verdict on a block that carries the item (every rule above); `false` for the machine's own faults.
    pub fn is_a_verdict_on_a_block(&self) -> bool {
        !matches!(self, TermError::Overflow | TermError::Malformed(_) | TermError::JournalAlreadyExists { .. })
    }
}

/// One city's entry in a chunk (typed, so Story 10.4 does not rebuild the format). Amounts are annual, in base units.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TermEntry {
    /// A roster city accrues `amount` a year in the term. ⛔ Never equal to the city's genesis rate.
    Rate { city: u32, amount: u64 },
    /// A new city, not on the genesis roster: its `zone`, its annual `amount` and its 64-byte hybrid signing `key` (Story 10.4 admits it; Story 23.3 made it hybrid).
    Add { city: u32, zone: u8, amount: u64, key: phase1_math::CityPublicKey },
}

impl TermEntry {
    pub fn city(&self) -> u32 {
        match self {
            TermEntry::Rate { city, .. } | TermEntry::Add { city, .. } => *city,
        }
    }

    pub fn amount(&self) -> u64 {
        match self {
            TermEntry::Rate { amount, .. } | TermEntry::Add { amount, .. } => *amount,
        }
    }

    pub fn wire_len(&self) -> usize {
        match self {
            TermEntry::Rate { .. } => RATE_ENTRY_WIRE,
            TermEntry::Add { .. } => ADD_ENTRY_WIRE,
        }
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            TermEntry::Rate { city, amount } => {
                out.push(ENTRY_RATE);
                out.extend_from_slice(&city.to_le_bytes());
                out.extend_from_slice(&amount.to_le_bytes());
            },
            TermEntry::Add { city, zone, amount, key } => {
                out.push(ENTRY_ADD);
                out.extend_from_slice(&city.to_le_bytes());
                out.push(*zone);
                out.extend_from_slice(&amount.to_le_bytes());
                out.extend_from_slice(key);
            },
        }
    }

    fn read(input: &mut &[u8]) -> Result<Self, &'static str> {
        match take_array::<1>(input)?[0] {
            ENTRY_RATE => Ok(TermEntry::Rate {
                city: u32::from_le_bytes(take_array(input)?),
                amount: u64::from_le_bytes(take_array(input)?),
            }),
            ENTRY_ADD => Ok(TermEntry::Add {
                city: u32::from_le_bytes(take_array(input)?),
                zone: take_array::<1>(input)?[0],
                amount: u64::from_le_bytes(take_array(input)?),
                key: take_array(input)?,
            }),
            _ => Err("an unknown term-entry kind"),
        }
    }
}

/// One removal in a seal: the city, a reason code and the public reason text (at most `REMOVAL_REASON_MAX_BYTES`). The chain records it
/// and never judges it (`mechanisms.md` §3 item 8).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermRemoval {
    pub city: u32,
    pub reason_code: u16,
    pub reason_text: Vec<u8>,
}

/// **The seal** (`TermDecisionSeal`, Story 10.2): what the Foundation signs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermDecisionSeal {
    /// The first epoch of the term this decision is for: a multiple of `DECISION_TERM_EPOCHS`, at least one term.
    pub boundary_epoch: u32,
    /// Exactly the boundary's latest revision plus one (1 for the first), from 1 to `TERM_SEAL_MAX_REVISIONS` (Story 17.19, EA-6).
    pub revision: u32,
    pub chunk_count: u32,
    /// The Merkle root over the chunks' leaves (`merkle_root`); the empty root when `chunk_count` is 0.
    pub merkle_root: [u8; 32],
    /// The term's summed yearly accrual under this decision, in base units (a removed city counts at its genesis rate, D-215 item 3 (iii)): at most
    /// `CITY_ACCRUAL_CEILING`. Checked exactly when the last chunk lands.
    pub total: u64,
    /// Strictly ascending by city.
    pub removals: Vec<TermRemoval>,
    /// `(signer index, hybrid signature)` over [`TermDecisionSeal::digest`], indices strictly increasing, at most
    /// `MAX_FOUNDATION_SIGNATURES` (Story 23.4).
    pub signatures: Vec<(u32, FoundationSignature)>,
}

/// **A chunk** (`TermDecisionChunk`, Story 10.2): unsigned, bound to the seal by its path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TermDecisionChunk {
    pub boundary_epoch: u32,
    pub index: u32,
    /// Strictly ascending by city across ALL chunks of the decision.
    pub entries: Vec<TermEntry>,
    /// The audit path from this chunk's leaf to the seal's root (RFC 9162).
    pub merkle_path: Vec<[u8; 32]>,
}

/// One item of the fifth body list: a term seal, a term chunk, or (Story 16.24, D-812) a city re-key batch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermItem {
    Seal(TermDecisionSeal),
    Chunk(TermDecisionChunk),
    /// A city re-key batch (`foundation/rekey.rs`, `mechanisms.md` §5 item 11): tag `0x02`, 0 bytes a block that carries none.
    Rekey(CityRekeyBatch),
}

pub(super) fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], &'static str> {
    if input.len() < n {
        return Err("the item ends inside a field");
    }
    let (head, tail) = input.split_at(n);
    *input = tail;
    Ok(head)
}

pub(super) fn take_array<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], &'static str> {
    Ok(take(input, N)?.try_into().expect("take returned exactly N bytes"))
}

fn sha(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    for p in parts {
        h.update(p);
    }
    h.finalize().into()
}

/// The entries as they are committed in a leaf and written in a chunk: a 2-byte count then each entry (little-endian, as the wire).
fn entries_bytes(entries: &[TermEntry]) -> Vec<u8> {
    let mut out = Vec::with_capacity(2 + entries.iter().map(TermEntry::wire_len).sum::<usize>());
    out.extend_from_slice(&u16::try_from(entries.len()).unwrap_or(u16::MAX).to_le_bytes());
    for e in entries {
        e.write(&mut out);
    }
    out
}

/// The leaf of chunk `index` of the decision `(boundary, revision, chunk_count)`: `SHA-256(TERM_LEAF_DOMAIN ‖ boundary ‖ revision ‖ index ‖
/// chunk_count ‖ entries)`, the four integers 4-byte big-endian and the entries as they are on the wire.
pub fn leaf_hash(boundary: u32, revision: u32, index: u32, chunk_count: u32, entries: &[TermEntry]) -> [u8; 32] {
    sha(&[
        TERM_LEAF_DOMAIN,
        &boundary.to_be_bytes(),
        &revision.to_be_bytes(),
        &index.to_be_bytes(),
        &chunk_count.to_be_bytes(),
        &entries_bytes(entries),
    ])
}

/// An interior node: `SHA-256(TERM_NODE_DOMAIN ‖ left ‖ right)`.
pub fn node_hash(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    sha(&[TERM_NODE_DOMAIN, left, right])
}

/// The root of a tree with no leaf (a seal with no chunk).
pub fn empty_root() -> [u8; 32] {
    sha(&[TERM_EMPTY_DOMAIN])
}

/// The largest power of two strictly below `n` (`n >= 2`).
fn split_point(n: usize) -> usize {
    let mut k = 1usize;
    while k * 2 < n {
        k *= 2;
    }
    k
}

/// The Merkle root over `leaves` (RFC 9162 `MTH`): the split at the largest power of two below the size, so the shape is a function of
/// the leaf count alone and nothing is duplicated. `empty_root()` for no leaf.
pub fn merkle_root(leaves: &[[u8; 32]]) -> [u8; 32] {
    match leaves.len() {
        0 => empty_root(),
        1 => leaves[0],
        n => {
            let k = split_point(n);
            node_hash(&merkle_root(&leaves[..k]), &merkle_root(&leaves[k..]))
        },
    }
}

/// The audit path of leaf `index` (RFC 9162 `PATH`), the sibling hashes from the leaf up. `None` if `index` is out of range.
pub fn merkle_path(leaves: &[[u8; 32]], index: usize) -> Option<Vec<[u8; 32]>> {
    if index >= leaves.len() {
        return None;
    }
    if leaves.len() == 1 {
        return Some(Vec::new());
    }
    let k = split_point(leaves.len());
    if index < k {
        let mut path = merkle_path(&leaves[..k], index)?;
        path.push(merkle_root(&leaves[k..]));
        Some(path)
    } else {
        let mut path = merkle_path(&leaves[k..], index - k)?;
        path.push(merkle_root(&leaves[..k]));
        Some(path)
    }
}

/// Whether `path` takes `leaf` at `index` of a tree of `size` leaves to `root` (RFC 9162 §2.1.3.2). A path of the wrong length for that
/// shape is `false`.
pub fn verify_path(leaf: &[u8; 32], index: u64, size: u64, path: &[[u8; 32]], root: &[u8; 32]) -> bool {
    if size == 0 || index >= size {
        return false;
    }
    let (mut fnn, mut sn) = (index, size - 1);
    let mut r = *leaf;
    for p in path {
        if sn == 0 {
            return false;
        }
        if fnn & 1 == 1 || fnn == sn {
            r = node_hash(p, &r);
            if fnn & 1 == 0 {
                while fnn & 1 == 0 && fnn != 0 {
                    fnn >>= 1;
                    sn >>= 1;
                }
            }
        } else {
            r = node_hash(&r, p);
        }
        fnn >>= 1;
        sn >>= 1;
    }
    sn == 0 && r == *root
}

impl TermDecisionSeal {
    /// The bytes of the removals as they are signed and written: count (2) then each `(city u32, code u16, text_len u16, text)`.
    fn removals_digest_bytes(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&u16::try_from(self.removals.len()).unwrap_or(u16::MAX).to_be_bytes());
        for r in &self.removals {
            out.extend_from_slice(&r.city.to_be_bytes());
            out.extend_from_slice(&r.reason_code.to_be_bytes());
            out.extend_from_slice(&u16::try_from(r.reason_text.len()).unwrap_or(u16::MAX).to_be_bytes());
            out.extend_from_slice(&r.reason_text);
        }
        out
    }

    /// DW-440: SHA-256 of what the chunk root does not cover: the seal's `total` and its removal list (the signed bytes).
    pub(crate) fn content_hash(&self) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(self.total.to_be_bytes());
        h.update(self.removals_digest_bytes());
        h.finalize().into()
    }

    /// **The digest the Foundation's signers sign** (D-214, D-215): `SHA-256(P(TERM_SEAL_DOMAIN) ‖ boundary ‖ revision ‖ chunk_count ‖ root ‖
    /// total ‖ removals)`, `P` being the chain prefix of `mechanisms.md` §1.2 over `genesis` (D-212), every integer big-endian. The
    /// signatures are not in it. Nothing here is sent: `G` adds no byte to the wire.
    pub fn digest(&self, genesis: &[u8; 32]) -> [u8; 32] {
        let mut h = crate::chain_storage::chain_binding::prefixed_hasher(TERM_SEAL_DOMAIN, genesis);
        h.update(self.boundary_epoch.to_be_bytes());
        h.update(self.revision.to_be_bytes());
        h.update(self.chunk_count.to_be_bytes());
        h.update(self.merkle_root);
        h.update(self.total.to_be_bytes());
        h.update(self.removals_digest_bytes());
        h.finalize().into()
    }

    /// **Story 16.7: signs this seal as signer `index` of the Foundation's set with the hybrid secrets `secret` (Story 23.4), over
    /// [`digest`](Self::digest) and no other bytes** (the chunks are never signed: the seal's Merkle root commits them). The signature replaces
    /// any at that index; the list stays sorted by index. See `FoundationPayment::sign_as`.
    pub fn sign_as(&mut self, genesis: &[u8; 32], index: u32, secret: &HybridSecret) {
        let signature = secret.sign(&self.digest(genesis));
        put_signature(&mut self.signatures, index, signature);
    }

    /// **Story 16.7: the node's own signature rule for a seal** ([`check_signature_set`], the function `apply` calls), judged against `set` for the
    /// chain `genesis`.
    pub fn verify_signatures(&self, set: &super::FoundationSignerSet, genesis: &[u8; 32]) -> Result<(), super::FoundationPaymentError> {
        check_signature_set(set, &self.digest(genesis), &self.signatures)
    }

    pub fn wire_len(&self) -> usize {
        SEAL_FIXED_WIRE +
            self.removals.iter().map(|r| REMOVAL_FIXED_WIRE + r.reason_text.len()).sum::<usize>() +
            FOUNDATION_SIGNATURE_WIRE_BYTES * self.signatures.len()
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.push(TAG_SEAL);
        out.extend_from_slice(&self.boundary_epoch.to_le_bytes());
        out.extend_from_slice(&self.revision.to_le_bytes());
        out.extend_from_slice(&self.chunk_count.to_le_bytes());
        out.extend_from_slice(&self.merkle_root);
        out.extend_from_slice(&self.total.to_le_bytes());
        // A count or length that does not fit its field is written saturated, and `check_form` refuses it (the wire would read back differently).
        out.extend_from_slice(&u16::try_from(self.removals.len()).unwrap_or(u16::MAX).to_le_bytes());
        for r in &self.removals {
            out.extend_from_slice(&r.city.to_le_bytes());
            out.extend_from_slice(&r.reason_code.to_le_bytes());
            out.extend_from_slice(&u16::try_from(r.reason_text.len()).unwrap_or(u16::MAX).to_le_bytes());
            out.extend_from_slice(&r.reason_text);
        }
        out.extend_from_slice(&u16::try_from(self.signatures.len()).unwrap_or(u16::MAX).to_le_bytes());
        for (index, signature) in &self.signatures {
            out.extend_from_slice(&index.to_le_bytes());
            out.extend_from_slice(signature);
        }
    }

    /// Reads a seal AFTER its tag byte.
    fn read(input: &mut &[u8]) -> Result<Self, &'static str> {
        let boundary_epoch = u32::from_le_bytes(take_array(input)?);
        let revision = u32::from_le_bytes(take_array(input)?);
        let chunk_count = u32::from_le_bytes(take_array(input)?);
        let merkle_root = take_array::<32>(input)?;
        let total = u64::from_le_bytes(take_array(input)?);
        let n = usize::from(u16::from_le_bytes(take_array(input)?));
        // Bounded BEFORE anything is allocated: a count cannot make the decode hold more than a seal can be.
        if n > phase1_math::TERM_SEAL_MAX_BYTES / REMOVAL_FIXED_WIRE {
            return Err("more removals than a seal can hold");
        }
        let mut removals = Vec::with_capacity(n.min(input.len() / REMOVAL_FIXED_WIRE));
        for _ in 0..n {
            let city = u32::from_le_bytes(take_array(input)?);
            let reason_code = u16::from_le_bytes(take_array(input)?);
            let len = usize::from(u16::from_le_bytes(take_array(input)?));
            if len > phase1_math::REMOVAL_REASON_MAX_BYTES {
                return Err("a removal reason longer than REMOVAL_REASON_MAX_BYTES");
            }
            removals.push(TermRemoval { city, reason_code, reason_text: take(input, len)?.to_vec() });
        }
        let s = usize::from(u16::from_le_bytes(take_array(input)?));
        if s > MAX_FOUNDATION_SIGNATURES {
            return Err("more signatures than MAX_FOUNDATION_SIGNATURES");
        }
        let mut signatures = Vec::with_capacity(s);
        for _ in 0..s {
            signatures.push((
                u32::from_le_bytes(take_array(input)?),
                take_array::<{ phase1_math::HYBRID_SIGNATURE_BYTES }>(input)?,
            ));
        }
        Ok(TermDecisionSeal { boundary_epoch, revision, chunk_count, merkle_root, total, removals, signatures })
    }

    /// The checks that need no state.
    pub fn check_form(&self) -> Result<(), TermError> {
        check_boundary(self.boundary_epoch)?;
        if self.revision == 0 || self.revision > phase1_math::TERM_SEAL_MAX_REVISIONS {
            return Err(TermError::RevisionOutOfRange { revision: self.revision, max: phase1_math::TERM_SEAL_MAX_REVISIONS });
        }
        if self.chunk_count > phase1_math::TERM_MAX_CHUNKS {
            return Err(TermError::ChunkCountOverBound { count: self.chunk_count, max: phase1_math::TERM_MAX_CHUNKS });
        }
        let len = self.wire_len();
        if len > phase1_math::TERM_SEAL_MAX_BYTES {
            return Err(TermError::SealTooLarge { len, max: phase1_math::TERM_SEAL_MAX_BYTES });
        }
        if u128::from(self.total) > phase1_math::CITY_ACCRUAL_CEILING {
            return Err(TermError::CeilingExceeded { total: u128::from(self.total), ceiling: phase1_math::CITY_ACCRUAL_CEILING });
        }
        let mut previous: Option<u32> = None;
        for r in &self.removals {
            if let Some(p) = previous.filter(|p| *p >= r.city) {
                return Err(TermError::RemovalsNotAscending { previous: p, city: r.city });
            }
            previous = Some(r.city);
            if r.city >= phase1_math::CITY_ID_BOUND {
                return Err(TermError::RemovalCityOutOfBound { city: r.city });
            }
            check_reason(r)?;
        }
        Ok(())
    }
}

/// A boundary is a multiple of `DECISION_TERM_EPOCHS`, at least one term (term 0 is genesis's own).
fn check_boundary(boundary: u32) -> Result<(), TermError> {
    if boundary == 0 || !phase1_math::is_term_boundary(boundary) {
        return Err(TermError::NotATermBoundary { boundary });
    }
    Ok(())
}

/// A removal's reason is present, bounded and readable: the SAME predicates as a Foundation payment's purpose (`mechanisms.md` §6.6 item 6),
/// so a reason is public text a watcher can read. Whether it is TRUE is never checked.
fn check_reason(r: &TermRemoval) -> Result<(), TermError> {
    if r.reason_text.len() > phase1_math::REMOVAL_REASON_MAX_BYTES {
        return Err(TermError::RemovalReasonTooLong {
            city: r.city,
            len: r.reason_text.len(),
            max: phase1_math::REMOVAL_REASON_MAX_BYTES,
        });
    }
    let text = std::str::from_utf8(&r.reason_text).map_err(|_| TermError::RemovalReasonNotText { city: r.city })?;
    if text.chars().any(purpose_char_is_not_text) {
        return Err(TermError::RemovalReasonNotText { city: r.city });
    }
    if text.chars().all(purpose_char_is_blank) {
        return Err(TermError::RemovalReasonMissing { city: r.city });
    }
    Ok(())
}

impl TermDecisionChunk {
    pub fn wire_len(&self) -> usize {
        CHUNK_FIXED_WIRE + self.entries.iter().map(TermEntry::wire_len).sum::<usize>() + 32 * self.merkle_path.len()
    }

    fn write(&self, out: &mut Vec<u8>) {
        out.push(TAG_CHUNK);
        out.extend_from_slice(&self.boundary_epoch.to_le_bytes());
        out.extend_from_slice(&self.index.to_le_bytes());
        out.extend_from_slice(&u16::try_from(self.entries.len()).unwrap_or(u16::MAX).to_le_bytes());
        for e in &self.entries {
            e.write(out);
        }
        out.push(u8::try_from(self.merkle_path.len()).unwrap_or(u8::MAX));
        for h in &self.merkle_path {
            out.extend_from_slice(h);
        }
    }

    /// Reads a chunk AFTER its tag byte.
    fn read(input: &mut &[u8]) -> Result<Self, &'static str> {
        let boundary_epoch = u32::from_le_bytes(take_array(input)?);
        let index = u32::from_le_bytes(take_array(input)?);
        let n = usize::from(u16::from_le_bytes(take_array(input)?));
        if n > MAX_ENTRIES_PER_CHUNK {
            return Err("more entries than a chunk can hold");
        }
        let mut entries = Vec::with_capacity(n.min(input.len() / RATE_ENTRY_WIRE));
        for _ in 0..n {
            entries.push(TermEntry::read(input)?);
        }
        let p = usize::from(take_array::<1>(input)?[0]);
        if p > MAX_PATH_LEN {
            return Err("a Merkle path longer than a seal of TERM_MAX_CHUNKS leaves needs");
        }
        let mut merkle_path = Vec::with_capacity(p);
        for _ in 0..p {
            merkle_path.push(take_array::<32>(input)?);
        }
        Ok(TermDecisionChunk { boundary_epoch, index, entries, merkle_path })
    }

    /// This chunk's leaf under the seal that commits it (`revision` and `chunk_count` are the seal's).
    pub fn leaf(&self, revision: u32, chunk_count: u32) -> [u8; 32] {
        leaf_hash(self.boundary_epoch, revision, self.index, chunk_count, &self.entries)
    }

    /// The checks that need no state.
    pub fn check_form(&self) -> Result<(), TermError> {
        check_boundary(self.boundary_epoch)?;
        let len = self.wire_len();
        if len > phase1_math::TERM_CHUNK_MAX_BYTES {
            return Err(TermError::ChunkTooLarge { len, max: phase1_math::TERM_CHUNK_MAX_BYTES });
        }
        if self.entries.is_empty() {
            return Err(TermError::EmptyChunk);
        }
        if self.merkle_path.len() > MAX_PATH_LEN {
            return Err(TermError::PathTooLong { len: self.merkle_path.len(), max: MAX_PATH_LEN });
        }
        let mut previous: Option<u32> = None;
        for e in &self.entries {
            let city = e.city();
            if let Some(p) = previous.filter(|p| *p >= city) {
                return Err(TermError::EntriesNotAscending { previous: p, city });
            }
            previous = Some(city);
            if city >= phase1_math::CITY_ID_BOUND {
                return Err(TermError::EntryCityOutOfBound { city });
            }
            if let TermEntry::Add { zone, key, .. } = e {
                // Story 1.24: the zone of an added city is for display only (its amount is the entry's own); it must still be one of the five.
                if phase1_math::zone_amount(usize::from(*zone)).is_none() {
                    return Err(TermError::AddZoneOutOfRange { city, zone: *zone });
                }
                // A key must be a usable hybrid key: its Ed25519 half a canonical prime-order point (the city key table's own rule), the two halves
                // different and the SLH-DSA half not all zero, so a city cannot be added with a key nobody could ever sign for, or a small-order one anybody could.
                if usable_hybrid_key(key).is_err() {
                    return Err(TermError::AddKeyUnusable { city });
                }
            }
        }
        Ok(())
    }
}

impl TermItem {
    /// The exact length of this item's encoding, by arithmetic: what its fee is charged on and what the block's weight counts.
    pub fn wire_len(&self) -> usize {
        match self {
            TermItem::Seal(s) => s.wire_len(),
            TermItem::Chunk(c) => c.wire_len(),
            TermItem::Rekey(r) => r.wire_len(),
        }
    }

    pub fn write_wire(&self, out: &mut Vec<u8>) {
        match self {
            TermItem::Seal(s) => s.write(out),
            TermItem::Chunk(c) => c.write(out),
            TermItem::Rekey(r) => r.write(out),
        }
    }

    pub fn read_wire(input: &mut &[u8]) -> Result<Self, &'static str> {
        match take_array::<1>(input)?[0] {
            TAG_SEAL => TermDecisionSeal::read(input).map(TermItem::Seal),
            TAG_CHUNK => TermDecisionChunk::read(input).map(TermItem::Chunk),
            TAG_REKEY => CityRekeyBatch::read(input).map(TermItem::Rekey),
            _ => Err("an unknown term-item tag"),
        }
    }

    pub fn to_wire(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.wire_len());
        self.write_wire(&mut out);
        out
    }

    pub fn check_form(&self) -> Result<(), TermError> {
        match self {
            TermItem::Seal(s) => s.check_form(),
            TermItem::Chunk(c) => c.check_form(),
            TermItem::Rekey(r) => r.check_form(),
        }
    }

    /// The boundary the item is for; `None` for a re-key batch, which is for no term boundary.
    pub fn boundary(&self) -> Option<u32> {
        match self {
            TermItem::Seal(s) => Some(s.boundary_epoch),
            TermItem::Chunk(c) => Some(c.boundary_epoch),
            TermItem::Rekey(_) => None,
        }
    }
}

/// **The checks on a block's term items that are a function of the list alone** (Story 10.2): at most one seal, and it first; at most
/// `TERM_CHUNKS_PER_BLOCK` chunks (counted before anything else, so a long list costs nothing); then each item's form. No state, no
/// signature: a reorg runs it BEFORE its rewind (`authenticate_branch`) and `plan_block` runs the very same function.
///
/// ⭐ Story 16.24: and at most `REKEY_ITEMS_PER_BLOCK` re-key batches, all AFTER any seal and chunk (`RekeyNotLast`), and no city in two of them. The counts
/// come before anything else, so a long list costs nothing.
pub fn check_block_form(items: &[TermItem]) -> Result<(), TermError> {
    let seals = items.iter().filter(|i| matches!(i, TermItem::Seal(_))).count();
    let rekeys = items.iter().filter(|i| matches!(i, TermItem::Rekey(_))).count();
    let chunks = items.len() - seals - rekeys;
    if seals > 1 {
        return Err(TermError::TooManySeals { count: seals });
    }
    if chunks > phase1_math::TERM_CHUNKS_PER_BLOCK {
        return Err(TermError::TooManyChunks { count: chunks, max: phase1_math::TERM_CHUNKS_PER_BLOCK });
    }
    if rekeys > phase1_math::REKEY_ITEMS_PER_BLOCK {
        return Err(TermError::TooManyRekeys { count: rekeys, max: phase1_math::REKEY_ITEMS_PER_BLOCK });
    }
    if seals == 1 && !matches!(items.first(), Some(TermItem::Seal(_))) {
        return Err(TermError::SealNotFirst);
    }
    let mut seen_rekey = false;
    for item in items {
        match item {
            TermItem::Rekey(_) => seen_rekey = true,
            _ if seen_rekey => return Err(TermError::RekeyNotLast),
            _ => {},
        }
    }
    items.iter().try_for_each(TermItem::check_form)?;
    let mut cities = std::collections::HashSet::new();
    for item in items {
        if let TermItem::Rekey(batch) = item {
            for e in &batch.entries {
                if !cities.insert(e.city) {
                    return Err(TermError::RekeyCityTwiceInBlock { city: e.city });
                }
            }
        }
    }
    Ok(())
}

/// The genesis annual rate of a roster city, or `None` for a city that is not on the genesis roster.
pub type GenesisRate<'a> = &'a dyn Fn(u32) -> Option<u128>;

/// **Tests only:** a roster standing from the genesis rate table alone: a city with a genesis rate is `Live`, any other is `NotOnRoster`. (The live roster
/// also holds added cities and knows removals: production reads them from `CityCounters`.)
#[cfg(test)]
pub(crate) fn standing_from_rates<'a>(
    rate_of: GenesisRate<'a>,
) -> impl Fn(u32, u32) -> Result<super::rekey::CityStanding, String> + 'a {
    move |city, _epoch| Ok(if rate_of(city).is_some() { super::rekey::CityStanding::Live } else { super::rekey::CityStanding::NotOnRoster })
}

/// **Story 10.4 (D-208, D-215 item 2): a city a complete decision ADDED.** It is admitted at `boundary` (its `admission_epoch`: it accrues
/// zero in that epoch and `amount / 12` a month after), in the zone and with the key the entry names. ⛔ Never stored: the decision store is
/// the one table and the added cities are read from it (`term_resolver`), so a rewind that undoes the decision undoes the city.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AddedCity {
    pub city: u32,
    pub zone: u8,
    /// The annual amount the decision gives it for the term that begins at `boundary`.
    pub amount: u64,
    pub key: phase1_math::CityPublicKey,
    pub boundary: u32,
}

/// **The exact check of a COMPLETE decision** (the seal and every chunk, in index order): the cities strictly ascending across chunks, no
/// removed city with an entry, each rate entry on the roster and different from its genesis rate, each addition off it, and the total
/// the seal says equal to the one computed: `CITY_ACCRUAL_CEILING` (the genesis schedule's total over the roster; a removed city still counts at
/// its genesis rate, Story 10.5, D-215 item 3 (iii)), plus each rate entry's difference and each addition's amount. Story 10.3 calls it again before it applies.
///
/// This form knows no earlier additions (a decision of the first term that adds); [`verify_complete_with`] is the full rule.
pub fn verify_complete(seal: &TermDecisionSeal, chunks: &[TermDecisionChunk], rate_of: GenesisRate<'_>) -> Result<(), TermError> {
    verify_complete_with(seal, chunks, rate_of, &[], &|_| false)
}

/// **[`verify_complete`] with what Story 10.4 adds** (`mechanisms.md` §3 items 7 and 9): `earlier` are the cities every EARLIER decision
/// admitted, in id order, and `reserved` says whether a key is one this decision may not give a city (a genesis city's, the Foundation's, a
/// founder checkpoint's). Beyond `verify_complete`'s rules: a rate entry may name an earlier-added city (its default is ZERO, D-215 item 2,
/// so `amount` 0 is "equal to the default" and refused, and the entry adds its whole amount to the total); an addition must carry the NEXT
/// free id (`CITY_COUNT + earlier.len()` for the first, then one more each: ids are strictly sequential and never reused, so a duplicate, a
/// gap or an id already used is its own refusal); and its key must be distinct from every earlier addition's, every other addition's of this
/// decision and every `reserved` key (the usable-point rule is the chunk's own form check).
pub fn verify_complete_with(
    seal: &TermDecisionSeal,
    chunks: &[TermDecisionChunk],
    rate_of: GenesisRate<'_>,
    earlier: &[AddedCity],
    reserved: &dyn Fn(&[u8; 32]) -> bool,
) -> Result<(), TermError> {
    use phase1_math::key_halves;
    // Story 10.5 (D-215 item 3 (iii)): ⛔ a city this seal REMOVES counts at its DEFAULT rate, so it subtracts nothing here. A removal is applied
    // only if the city has no encumbrance and one that is not is SKIPPED (the city keeps accruing), so the ceiling is judged as if every removal
    // were skipped and the term's real accrual can never pass it (DW-433). A removal therefore frees no room in the decision that makes it.
    let mut computed: i128 = i128::try_from(phase1_math::CITY_ACCRUAL_CEILING).map_err(|_| TermError::Overflow)?;
    let was_added = |city: u32| earlier.iter().any(|a| a.city == city);
    // Story 23.3 (D-844): distinctness is per HALF: a half already used by an earlier addition, another of this decision or any reserved key refuses the addition.
    let mut keys: std::collections::HashSet<[u8; 32]> = earlier.iter().flat_map(|a| {
        let (ed, slh) = key_halves(&a.key);
        [*ed, *slh]
    }).collect();
    let mut next_free = u32::try_from(phase1_math::CITY_COUNT + earlier.len()).map_err(|_| TermError::Overflow)?;
    let mut last: Option<(u32, u32)> = None;
    for chunk in chunks {
        for e in &chunk.entries {
            let city = e.city();
            if let Some((before, previous)) = last.filter(|(_, p)| *p >= city) {
                return Err(TermError::CitiesNotAscendingAcrossChunks { before, after: chunk.index, previous, city });
            }
            last = Some((chunk.index, city));
            if seal.removals.binary_search_by_key(&city, |r| r.city).is_ok() {
                return Err(TermError::EntryForRemovedCity { city });
            }
            match (e, rate_of(city)) {
                (TermEntry::Rate { amount, .. }, Some(rate)) => {
                    if u128::from(*amount) == rate {
                        return Err(TermError::RateEntryEqualsGenesis { city });
                    }
                    computed += i128::from(*amount) - i128::try_from(rate).map_err(|_| TermError::Overflow)?;
                },
                (TermEntry::Rate { amount, .. }, None) if was_added(city) => {
                    if *amount == 0 {
                        return Err(TermError::RateEntryEqualsGenesis { city });
                    }
                    computed += i128::from(*amount);
                },
                (TermEntry::Rate { .. }, None) => return Err(TermError::RateEntryNotARosterCity { city }),
                (TermEntry::Add { .. }, Some(_)) => return Err(TermError::AddEntryOnRoster { city }),
                (TermEntry::Add { .. }, None) if was_added(city) => return Err(TermError::AddEntryAlreadyAdded { city }),
                (TermEntry::Add { amount, key, .. }, None) => {
                    if city != next_free {
                        return Err(TermError::AddNotSequential { city, expected: next_free });
                    }
                    let (ed, slh) = key_halves(key);
                    if reserved(ed) || reserved(slh) || keys.contains(ed) || keys.contains(slh) {
                        return Err(TermError::AddKeyNotDistinct { city });
                    }
                    keys.insert(*ed);
                    keys.insert(*slh);
                    next_free += 1;
                    computed += i128::from(*amount);
                },
            }
        }
    }
    if computed != i128::from(seal.total) {
        return Err(TermError::TotalMismatch { computed, sealed: seal.total });
    }
    Ok(())
}

/// A decision whose seal is the latest of its boundary and whose every chunk has landed: what Story 10.3 applies at the boundary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompleteDecision {
    pub seal: TermDecisionSeal,
    /// In index order, `seal.chunk_count` of them.
    pub chunks: Vec<TermDecisionChunk>,
}

impl CompleteDecision {
    /// **Story 10.4: the cities this decision adds**, ascending by id (the entries are ascending across chunks), each admitted at the seal's boundary.
    pub fn additions(&self) -> Vec<AddedCity> {
        let boundary = self.seal.boundary_epoch;
        self.chunks
            .iter()
            .flat_map(|c| c.entries.iter())
            .filter_map(|e| match e {
                TermEntry::Add { city, zone, amount, key } => Some(AddedCity { city: *city, zone: *zone, amount: *amount, key: *key, boundary }),
                TermEntry::Rate { .. } => None,
            })
            .collect()
    }
}

/// Builds the chunks of a decision from its entries, strictly ascending by city, each chunk as full as `TERM_CHUNK_MAX_BYTES` allows
/// (leaving room for the deepest path), and the Merkle root over them. The seal is the caller's to build and sign: `chunk_count`,
/// `merkle_root` and `total` come from here. ⛔ A wallet or a test tool, never a consensus path.
pub fn build_chunks(
    boundary_epoch: u32,
    revision: u32,
    entries: &[TermEntry],
) -> Result<(Vec<TermDecisionChunk>, [u8; 32]), TermError> {
    let budget = phase1_math::TERM_CHUNK_MAX_BYTES - CHUNK_FIXED_WIRE - 32 * MAX_PATH_LEN;
    let mut groups: Vec<Vec<TermEntry>> = Vec::new();
    let mut used = 0usize;
    for e in entries {
        if groups.is_empty() || used + e.wire_len() > budget {
            groups.push(Vec::new());
            used = 0;
        }
        used += e.wire_len();
        groups.last_mut().expect("a group was just pushed").push(*e);
    }
    let count = u32::try_from(groups.len()).map_err(|_| TermError::Overflow)?;
    if count > phase1_math::TERM_MAX_CHUNKS {
        return Err(TermError::ChunkCountOverBound { count, max: phase1_math::TERM_MAX_CHUNKS });
    }
    let leaves: Vec<[u8; 32]> =
        groups.iter().enumerate().map(|(i, g)| leaf_hash(boundary_epoch, revision, i as u32, count, g)).collect();
    let root = merkle_root(&leaves);
    let chunks = groups
        .into_iter()
        .enumerate()
        .map(|(i, entries)| TermDecisionChunk {
            boundary_epoch,
            index: i as u32,
            entries,
            merkle_path: merkle_path(&leaves, i).expect("the index is in range"),
        })
        .collect();
    Ok((chunks, root))
}

// ---- the account's side: rows, apply, undo ---------------------------------------------------------------------------------------

fn seal_key(boundary: u32) -> Vec<u8> {
    let mut k = vec![SEAL_KEY];
    k.extend_from_slice(&boundary.to_be_bytes());
    k
}

fn progress_key(boundary: u32, revision: u32) -> Vec<u8> {
    let mut k = vec![PROGRESS_KEY];
    k.extend_from_slice(&boundary.to_be_bytes());
    k.extend_from_slice(&revision.to_be_bytes());
    k
}

fn chunk_key(boundary: u32, revision: u32, index: u32) -> Vec<u8> {
    let mut k = vec![CHUNK_KEY];
    k.extend_from_slice(&boundary.to_be_bytes());
    k.extend_from_slice(&revision.to_be_bytes());
    k.extend_from_slice(&index.to_be_bytes());
    k
}

fn term_fee_key(height: u64) -> Vec<u8> {
    let mut k = vec![TERM_FEE_KEY];
    k.extend_from_slice(&height.to_be_bytes());
    k
}

fn term_journal_key(height: u64) -> Vec<u8> {
    let mut k = vec![TERM_JOURNAL_KEY];
    k.extend_from_slice(&height.to_be_bytes());
    k
}

/// The writes a block's term items make, held in memory until all of them have passed (all or nothing), read through by the checks.
#[derive(Default)]
pub(super) struct Pending {
    pub(super) rows: BTreeMap<Vec<u8>, Option<Vec<u8>>>,
}

/// Story 10.3: which decision a boundary has (see [`FoundationAccount::term_decision_stamp`]). The Merkle root commits every chunk, so
/// equal stamps mean equal decisions. ⛔ DW-440 (Heiko M-1): the root commits the CHUNKS only; the seal's own `total` and removal list are
/// in `seal_content`, so two seals that agree on the chunks and differ in their removals are different decisions to every cache.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TermDecisionStamp {
    pub revision: u32,
    pub merkle_root: [u8; 32],
    pub chunk_count: u32,
    /// SHA-256 of the seal's `total` and its removal list as signed (`removals_digest_bytes`).
    pub seal_content: [u8; 32],
}

/// A stored seal and the height of the block that carried it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredSeal {
    pub height: u64,
    pub seal: TermDecisionSeal,
}

fn malformed(why: impl Into<String>) -> FoundationStoreError {
    TermError::Malformed(why.into()).into()
}

impl FoundationAccount {
    pub(super) fn term_get(&self, pending: &Pending, key: &[u8]) -> Result<Option<Vec<u8>>, FoundationStoreError> {
        match pending.rows.get(key) {
            Some(v) => Ok(v.clone()),
            None => Ok(self.store.get(key)?),
        }
    }

    fn term_seal_in(&self, pending: &Pending, boundary: u32) -> Result<Option<StoredSeal>, FoundationStoreError> {
        let Some(row) = self.term_get(pending, &seal_key(boundary))? else { return Ok(None) };
        if row.len() < 8 {
            return Err(malformed(format!("the seal row of boundary {boundary} was {} bytes", row.len())));
        }
        let height = u64::from_be_bytes(row[..8].try_into().expect("8 bytes"));
        let mut rest = &row[8..];
        match TermItem::read_wire(&mut rest) {
            Ok(TermItem::Seal(seal)) if rest.is_empty() => Ok(Some(StoredSeal { height, seal })),
            _ => Err(malformed(format!("the seal row of boundary {boundary} is not one seal"))),
        }
    }

    fn term_chunk_in(
        &self,
        pending: &Pending,
        boundary: u32,
        revision: u32,
        index: u32,
    ) -> Result<Option<TermDecisionChunk>, FoundationStoreError> {
        let Some(row) = self.term_get(pending, &chunk_key(boundary, revision, index))? else { return Ok(None) };
        let mut rest = row.as_slice();
        match TermItem::read_wire(&mut rest) {
            Ok(TermItem::Chunk(c)) if rest.is_empty() => Ok(Some(c)),
            _ => Err(malformed(format!("the chunk row {index} of boundary {boundary} is not one chunk"))),
        }
    }

    fn term_progress_in(&self, pending: &Pending, boundary: u32, revision: u32) -> Result<(u32, u128), FoundationStoreError> {
        let Some(row) = self.term_get(pending, &progress_key(boundary, revision))? else { return Ok((0, 0)) };
        let row: [u8; 20] = row.try_into().map_err(|_| malformed("a progress row was not 20 bytes"))?;
        Ok((u32::from_be_bytes(row[..4].try_into().expect("4")), u128::from_be_bytes(row[4..].try_into().expect("16"))))
    }

    /// The latest accepted seal for `boundary`, with the height of its block (`None` if no seal was ever recorded).
    pub fn term_seal(&self, boundary: u32) -> Result<Option<StoredSeal>, FoundationStoreError> {
        self.term_seal_in(&Pending::default(), boundary)
    }

    /// How many chunks of the latest seal for `boundary` have landed (0 with no seal).
    pub fn term_chunks_received(&self, boundary: u32) -> Result<u32, FoundationStoreError> {
        let pending = Pending::default();
        match self.term_seal_in(&pending, boundary)? {
            Some(s) => Ok(self.term_progress_in(&pending, boundary, s.seal.revision)?.0),
            None => Ok(0),
        }
    }

    /// **The decision that applies at `boundary`**, or `None` for the genesis schedule: the LATEST seal for it, if and only if every one of
    /// its chunks has landed. ⛔ An incomplete replacement seal gives `None`, NOT the earlier seal it replaced: the last seal wins, and a
    /// Foundation that replaced a decision and did not finish uploading the replacement has decided nothing (D-211). Story 10.3 reads it
    /// at the boundary; it re-runs [`verify_complete`] before it applies anything.
    pub fn decision_for(&self, boundary: u32) -> Result<Option<CompleteDecision>, FoundationStoreError> {
        self.decision_for_in(&Pending::default(), boundary)
    }

    /// [`decision_for`](Self::decision_for) read THROUGH a block's `pending` rows (a seal or chunk the block itself carried is seen).
    pub(super) fn decision_for_in(&self, pending: &Pending, boundary: u32) -> Result<Option<CompleteDecision>, FoundationStoreError> {
        let Some(StoredSeal { seal, .. }) = self.term_seal_in(pending, boundary)? else { return Ok(None) };
        if self.term_progress_in(pending, boundary, seal.revision)?.0 != seal.chunk_count {
            return Ok(None);
        }
        let mut chunks = Vec::with_capacity(seal.chunk_count as usize);
        for index in 0..seal.chunk_count {
            let chunk = self
                .term_chunk_in(pending, boundary, seal.revision, index)?
                .ok_or_else(|| malformed(format!("chunk {index} of boundary {boundary} is counted but missing")))?;
            chunks.push(chunk);
        }
        Ok(Some(CompleteDecision { seal, chunks }))
    }

    /// **Story 10.3: every boundary that has a stored seal**, ascending. A seal may name only the NEXT boundary, so this is one row per
    /// term the Foundation ever acted in: a handful, for ever. One seek per row, never a walk of the chunks.
    pub fn term_sealed_boundaries(&self) -> Result<Vec<u32>, FoundationStoreError> {
        self.term_sealed_boundaries_in(&Pending::default())
    }

    /// [`term_sealed_boundaries`](Self::term_sealed_boundaries) with the seal rows of a block's `pending` added (a seal row is never deleted).
    pub(super) fn term_sealed_boundaries_in(&self, pending: &Pending) -> Result<Vec<u32>, FoundationStoreError> {
        let mut out = std::collections::BTreeSet::new();
        let mut from = vec![SEAL_KEY];
        while let Some((key, _)) = self.store.seek_prefix(&[SEAL_KEY], &from)? {
            let b: [u8; 4] = key.get(1..).and_then(|k| k.try_into().ok()).ok_or_else(|| malformed("a seal row's key is not 5 bytes"))?;
            out.insert(u32::from_be_bytes(b));
            from = key;
            from.push(0);
        }
        for (key, value) in pending.rows.range(vec![SEAL_KEY]..vec![SEAL_KEY + 1]) {
            if value.is_some() {
                let b: [u8; 4] = key.get(1..).and_then(|k| k.try_into().ok()).ok_or_else(|| malformed("a pending seal row's key is not 5 bytes"))?;
                out.insert(u32::from_be_bytes(b));
            }
        }
        Ok(out.into_iter().collect())
    }

    /// **Story 10.4: every city the COMPLETE decisions of boundaries BEFORE `boundary` admitted**, ascending by id (boundaries ascend and each
    /// decision's additions ascend, and ids are sequential). A decision may name only the next boundary, so every earlier boundary's decision
    /// is final (its cutoff passed a term ago): this is what a decision for `boundary` is judged against.
    pub fn term_added_before(&self, boundary: u32) -> Result<Vec<AddedCity>, FoundationStoreError> {
        self.term_added_before_in(&Pending::default(), boundary)
    }

    /// [`term_added_before`](Self::term_added_before) read THROUGH a block's `pending` rows: a decision the block's own last chunk completes counts.
    /// The re-key's distinctness test needs it (Jean's J1: a completing chunk and a re-key to one of its Add keys in one block).
    pub(super) fn term_added_before_in(&self, pending: &Pending, boundary: u32) -> Result<Vec<AddedCity>, FoundationStoreError> {
        let mut out = Vec::new();
        for b in self.term_sealed_boundaries_in(pending)?.into_iter().filter(|b| *b < boundary) {
            if let Some(d) = self.decision_for_in(pending, b)? {
                out.extend(d.additions());
            }
        }
        Ok(out)
    }

    /// **Story 10.4: the keys an addition may not take** (D-215, the room's rule: one key per city, never shared with the Foundation or the founder
    /// checkpoints): the genesis city key set of this account's network, the Foundation's signers and the founder checkpoint keys. ⭐ Story 23.3 (D-844):
    /// a set of 32-BYTE HALVES (a city key contributes its Ed25519 half and its SLH-DSA half, a re-key's `new_key` likewise), because "never re-used" is per
    /// half. A set of at most about 60,000 halves, built only when a decision actually adds a city.
    pub fn term_reserved_keys(&self) -> Result<std::collections::HashSet<[u8; 32]>, FoundationStoreError> {
        let set = crate::chain_storage::city_keys::CityKeySet::frozen_for(self.network)
            .map_err(|e| malformed(format!("the genesis city key set: {e}")))?;
        let mut out: std::collections::HashSet<[u8; 32]> = set
            .iter()
            .flat_map(|k| {
                let (ed, slh) = phase1_math::key_halves(k);
                [*ed, *slh]
            })
            .collect();
        if let Some(w) = &self.written {
            // Story 23.4: both halves of every signer's key.
            out.extend(w.signers.halves());
        }
        // The founder checkpoint set from its ONE reader (Story 16.24: `CheckpointPolicy`, so the LocalNet build feature and the test override are
        // seen), and every key a city re-key ever named (a retired key never returns, D-814 §1 (f)).
        let policy = crate::consensus::checkpoints::CheckpointPolicy::for_network(self.network)
            .map_err(|e| malformed(format!("the founder checkpoint policy: {e}")))?;
        // Story 23.5 (D-844): both halves of every founder key.
        out.extend(policy.keys().iter().flat_map(|k| {
            let (ed, slh) = phase1_math::key_halves(k);
            [*ed, *slh]
        }));
        out.extend(self.rekey_named_keys()?);
        Ok(out)
    }

    /// **Story 10.3: the identity of the decision that applies at `boundary`**, or `None` for the genesis schedule: the latest seal's
    /// `(revision, merkle_root, chunk_count)`, if and only if every one of its chunks has landed. Two reads (the seal row and its progress
    /// row), so a reader can tell in O(1) that a decision it cached is still THE decision; a replacement seal or a rewind changes it.
    pub fn term_decision_stamp(&self, boundary: u32) -> Result<Option<TermDecisionStamp>, FoundationStoreError> {
        let pending = Pending::default();
        let Some(StoredSeal { seal, .. }) = self.term_seal_in(&pending, boundary)? else { return Ok(None) };
        if self.term_progress_in(&pending, boundary, seal.revision)?.0 != seal.chunk_count {
            return Ok(None);
        }
        Ok(Some(TermDecisionStamp {
            revision: seal.revision,
            merkle_root: seal.merkle_root,
            chunk_count: seal.chunk_count,
            seal_content: seal.content_hash(),
        }))
    }

    /// **The term fees the Foundation has paid, as `(height, fee)` in height order** (the public records `0x80 ‖ height`): what the audit replays
    /// the Foundation's balance from, beside the payments' records. A row that is malformed is an error, never skipped.
    pub fn term_fee_records(&self) -> Result<Vec<(u64, u128)>, FoundationStoreError> {
        let mut out = Vec::new();
        let mut from = vec![TERM_FEE_KEY];
        while let Some((key, value)) = self.store.seek_prefix(&[TERM_FEE_KEY], &from)? {
            let height: [u8; 8] =
                key.get(1..).and_then(|k| k.try_into().ok()).ok_or_else(|| malformed("a term fee record's key is not 9 bytes"))?;
            let fee: [u8; 16] = value.try_into().map_err(|_| malformed("a term fee record is not 16 bytes"))?;
            out.push((u64::from_be_bytes(height), u128::from_be_bytes(fee)));
            from = key;
            from.push(0);
        }
        Ok(out)
    }

    /// **Applies a block's term items** (Story 10.2): re-checks them all against the state, then writes the seal and chunk rows, the
    /// undo log and the balance, or writes nothing. The Foundation's balance pays every item's fee (`FEE_PRICE_PER_BYTE x wire_len`, the
    /// derived fee of Mechanism 3's items); the sum is returned, and joins the block's fees. `rate_of` is the genesis annual rate of a
    /// roster city. Call it AFTER `apply_payments` in the block (the last effect of a block).
    pub fn apply_term_items_with(
        &mut self,
        height: u64,
        items: &[TermItem],
        rate_of: GenesisRate<'_>,
        standing: StandingFn<'_>,
    ) -> Result<u128, FoundationStoreError> {
        self.apply_term(height, items, rate_of, standing, true)
    }

    /// **Tests only:** [`apply_term_items_with`](Self::apply_term_items_with) over a roster that is the genesis rate table's own (a city with a rate is
    /// live, any other is on no roster). Story 16.24 added the standing argument; production passes the real one (`CityCounters`).
    #[cfg(test)]
    pub fn apply_term_items(&mut self, height: u64, items: &[TermItem], rate_of: GenesisRate<'_>) -> Result<u128, FoundationStoreError> {
        let standing = standing_from_rates(rate_of);
        self.apply_term(height, items, rate_of, &standing, true)
    }

    /// The same judgement for a RUN of items that is not one block (the pool's dry run over its pending items): the per-block counts
    /// (`TERM_CHUNKS_PER_BLOCK`, one seal, the seal first) are not applied, every other rule is. Meant for a scratch account.
    pub fn apply_term_run_with(
        &mut self,
        height: u64,
        items: &[TermItem],
        rate_of: GenesisRate<'_>,
        standing: StandingFn<'_>,
    ) -> Result<u128, FoundationStoreError> {
        self.apply_term(height, items, rate_of, standing, false)
    }

    /// **Tests only:** [`apply_term_run_with`](Self::apply_term_run_with) over [`standing_from_rates`].
    #[cfg(test)]
    pub fn apply_term_run(&mut self, height: u64, items: &[TermItem], rate_of: GenesisRate<'_>) -> Result<u128, FoundationStoreError> {
        let standing = standing_from_rates(rate_of);
        self.apply_term(height, items, rate_of, &standing, false)
    }

    fn apply_term(
        &mut self,
        height: u64,
        items: &[TermItem],
        rate_of: GenesisRate<'_>,
        standing: StandingFn<'_>,
        block_limits: bool,
    ) -> Result<u128, FoundationStoreError> {
        if items.is_empty() {
            return Ok(0);
        }
        if block_limits {
            check_block_form(items)?;
        } else {
            items.iter().try_for_each(TermItem::check_form)?;
        }
        let balance_before = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?.balance;
        // A height's undo log is written once: a second apply at the same height would overwrite the first's before-images and make the
        // first block's rewind wrong. Refused by name, before anything is judged or written.
        if self.store.get(&term_journal_key(height))?.is_some() {
            return Err(TermError::JournalAlreadyExists { height }.into());
        }
        let epoch = phase1_math::epoch_at_height_in(height, self.blocks_per_epoch);
        let mut pending = Pending::default();
        let mut balance = balance_before;
        let mut fees = 0u128;
        for item in items {
            let fee = phase1_math::FEE_PRICE_PER_BYTE.checked_mul(item.wire_len() as u128).ok_or(TermError::Overflow)?;
            balance = balance
                .checked_sub(fee)
                .ok_or(TermError::ExceedsBalance { needed: fees.saturating_add(fee), balance: balance_before })?;
            fees += fee;
            match item {
                TermItem::Seal(s) => self.term_apply_seal(&mut pending, height, epoch, s, rate_of)?,
                TermItem::Chunk(c) => self.term_apply_chunk(&mut pending, epoch, c, rate_of)?,
                TermItem::Rekey(r) => self.term_apply_rekey(&mut pending, height, epoch, r, standing)?,
            }
        }
        // The block's term fees are a public record beside the payments' (the audit replays the balance from both); the undo log covers it.
        pending.rows.insert(term_fee_key(height), Some(fees.to_be_bytes().to_vec()));
        // Everything passed: the undo log first (each touched key's before-image), then the writes, then the balance.
        let mut journal = Vec::new();
        journal.extend_from_slice(&balance_before.to_be_bytes());
        journal.extend_from_slice(&u32::try_from(pending.rows.len()).map_err(|_| TermError::Overflow)?.to_be_bytes());
        for key in pending.rows.keys() {
            journal.push(u8::try_from(key.len()).map_err(|_| TermError::Overflow)?);
            journal.extend_from_slice(key);
            match self.store.get(key)? {
                None => journal.push(0),
                Some(v) => {
                    journal.push(1);
                    journal.extend_from_slice(&u32::try_from(v.len()).map_err(|_| TermError::Overflow)?.to_be_bytes());
                    journal.extend_from_slice(&v);
                },
            }
        }
        self.store.put(&term_journal_key(height), &journal)?;
        for (key, value) in &pending.rows {
            match value {
                Some(v) => self.store.put(key, v)?,
                None => self.store.delete(key)?,
            }
        }
        self.store.put(&super::BALANCE_KEY, &balance.to_be_bytes())?;
        self.written.as_mut().expect("checked above").balance = balance;
        Ok(fees)
    }

    fn term_apply_seal(
        &self,
        pending: &mut Pending,
        height: u64,
        epoch: u32,
        seal: &TermDecisionSeal,
        rate_of: GenesisRate<'_>,
    ) -> Result<(), FoundationStoreError> {
        let boundary = seal.boundary_epoch;
        let expected = (u64::from(phase1_math::term_of(epoch)) + 1) * u64::from(phase1_math::DECISION_TERM_EPOCHS);
        if u64::from(boundary) != expected {
            return Err(TermError::NotTheNextBoundary { boundary, expected, epoch }.into());
        }
        if u64::from(epoch) + u64::from(phase1_math::DECISION_NOTICE_EPOCHS) > u64::from(boundary) {
            return Err(TermError::SealAfterCutoff { boundary, epoch }.into());
        }
        if !seal.removals.is_empty() && !phase1_math::removal_window_open(boundary, epoch) {
            return Err(TermError::RemovalOutsideWindow { boundary, epoch }.into());
        }
        // Story 17.19 (EA-6): exactly latest + 1, or 1 with no seal. 0 and a ninth were refused by `check_form` as out of range; the rule is the model's
        // one function (`phase1_math::seal_revision_accepted`), so the fuzzer and the node cannot part.
        let latest = self.term_seal_in(pending, boundary)?.map_or(0, |l| l.seal.revision);
        if !phase1_math::seal_revision_accepted(latest, seal.revision) {
            return Err(TermError::RevisionNotNext { latest, got: seal.revision }.into());
        }
        let w = self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        check_signature_set(&w.signers, &seal.digest(&self.genesis), &seal.signatures)
            .map_err(TermError::Signature)?;
        // A seal that commits to no chunk is complete the moment it lands, so its total is judged now: a decision of removals alone.
        if seal.chunk_count == 0 {
            if seal.merkle_root != empty_root() {
                return Err(TermError::ChunkNotInSeal { index: 0 }.into());
            }
            verify_complete(seal, &[], rate_of)?;
        }
        let mut row = Vec::with_capacity(8 + seal.wire_len());
        row.extend_from_slice(&height.to_be_bytes());
        TermItem::Seal(seal.clone()).write_wire(&mut row);
        pending.rows.insert(seal_key(boundary), Some(row));
        Ok(())
    }

    fn term_apply_chunk(
        &self,
        pending: &mut Pending,
        epoch: u32,
        chunk: &TermDecisionChunk,
        rate_of: GenesisRate<'_>,
    ) -> Result<(), FoundationStoreError> {
        let boundary = chunk.boundary_epoch;
        let Some(StoredSeal { seal, .. }) = self.term_seal_in(pending, boundary)? else {
            return Err(TermError::NoSealForChunk { boundary }.into());
        };
        if u64::from(epoch) + u64::from(phase1_math::DECISION_NOTICE_EPOCHS) > u64::from(boundary) {
            return Err(TermError::ChunkAfterCutoff { boundary, epoch }.into());
        }
        if chunk.index >= seal.chunk_count {
            return Err(TermError::ChunkIndexOutOfRange { index: chunk.index, count: seal.chunk_count }.into());
        }
        if self.term_get(pending, &chunk_key(boundary, seal.revision, chunk.index))?.is_some() {
            return Err(TermError::DuplicateChunk { boundary, index: chunk.index }.into());
        }
        let leaf = chunk.leaf(seal.revision, seal.chunk_count);
        if !verify_path(&leaf, u64::from(chunk.index), u64::from(seal.chunk_count), &chunk.merkle_path, &seal.merkle_root) {
            return Err(TermError::ChunkNotInSeal { index: chunk.index }.into());
        }
        // Order across chunks: against the neighbours already received (the rest is checked when the last chunk lands).
        let (first, last) = match (chunk.entries.first(), chunk.entries.last()) {
            (Some(f), Some(l)) => (f.city(), l.city()),
            _ => return Err(TermError::EmptyChunk.into()),
        };
        if let Some(before) = chunk.index.checked_sub(1) {
            if let Some(prev) = self.term_chunk_in(pending, boundary, seal.revision, before)? {
                if let Some(p) = prev.entries.last().map(TermEntry::city).filter(|p| *p >= first) {
                    return Err(TermError::CitiesNotAscendingAcrossChunks { before, after: chunk.index, previous: p, city: first }.into());
                }
            }
        }
        if let Some(next) = self.term_chunk_in(pending, boundary, seal.revision, chunk.index + 1)? {
            if let Some(n) = next.entries.first().map(TermEntry::city).filter(|n| *n <= last) {
                return Err(TermError::CitiesNotAscendingAcrossChunks { before: chunk.index, after: chunk.index + 1, previous: last, city: n }.into());
            }
        }
        // Per-entry rules that need the seal or the roster. The cities EARLIER decisions added are read once, and only if an entry names a
        // city off the genesis roster (a decision of rate entries alone never reads them).
        let mut earlier: Option<Vec<AddedCity>> = None;
        let mut sum: u128 = 0;
        for e in &chunk.entries {
            let city = e.city();
            if seal.removals.binary_search_by_key(&city, |r| r.city).is_ok() {
                return Err(TermError::EntryForRemovedCity { city }.into());
            }
            let rate = rate_of(city);
            let was_added = match (rate, &mut earlier) {
                (Some(_), _) => false,
                (None, Some(list)) => list.iter().any(|a| a.city == city),
                (None, slot @ None) => {
                    let list = self.term_added_before(boundary)?;
                    let hit = list.iter().any(|a| a.city == city);
                    *slot = Some(list);
                    hit
                },
            };
            match (e, rate) {
                (TermEntry::Rate { amount, .. }, Some(rate)) => {
                    if u128::from(*amount) == rate {
                        return Err(TermError::RateEntryEqualsGenesis { city }.into());
                    }
                },
                (TermEntry::Rate { amount, .. }, None) if was_added => {
                    if *amount == 0 {
                        return Err(TermError::RateEntryEqualsGenesis { city }.into());
                    }
                },
                (TermEntry::Rate { .. }, None) => return Err(TermError::RateEntryNotARosterCity { city }.into()),
                (TermEntry::Add { .. }, Some(_)) => return Err(TermError::AddEntryOnRoster { city }.into()),
                (TermEntry::Add { .. }, None) if was_added => return Err(TermError::AddEntryAlreadyAdded { city }.into()),
                (TermEntry::Add { .. }, None) => {},
            }
            sum += u128::from(e.amount());
        }
        let (received, running) = self.term_progress_in(pending, boundary, seal.revision)?;
        let running = running.checked_add(sum).ok_or(TermError::Overflow)?;
        if running > u128::from(seal.total) {
            return Err(TermError::SumExceedsTotal { running, total: seal.total }.into());
        }
        let received = received + 1;
        let mut row = Vec::with_capacity(chunk.wire_len());
        TermItem::Chunk(chunk.clone()).write_wire(&mut row);
        pending.rows.insert(chunk_key(boundary, seal.revision, chunk.index), Some(row));
        let mut progress = Vec::with_capacity(20);
        progress.extend_from_slice(&received.to_be_bytes());
        progress.extend_from_slice(&running.to_be_bytes());
        pending.rows.insert(progress_key(boundary, seal.revision), Some(progress));
        // The last chunk completes the decision: judge it exactly, as a whole, so an inconsistent seal can never be called complete.
        if received == seal.chunk_count {
            let mut all = Vec::with_capacity(seal.chunk_count as usize);
            for index in 0..seal.chunk_count {
                all.push(
                    self.term_chunk_in(pending, boundary, seal.revision, index)?
                        .ok_or_else(|| malformed(format!("chunk {index} of boundary {boundary} is counted but missing")))?,
                );
            }
            // Read through the STORE: correct because a block's re-keys come after all its chunks (`RekeyNotLast`), so no key this block's re-keys
            // named is pending yet; the re-key side (`term_apply_rekey`) reads this block's pending decision rows, so the two directions meet (J1).
            self.term_verify_complete(&seal, &all, rate_of)?;
        }
        Ok(())
    }

    /// **[`verify_complete_with`] over this store's own history** (Story 10.4): the cities the earlier decisions admitted and the keys no
    /// addition may take are read from the store, and only if the decision has an entry off the genesis roster. The one judgement the last chunk's
    /// landing and Story 10.3's first read of a decision both make, so the two cannot disagree.
    pub fn term_verify_complete(
        &self,
        seal: &TermDecisionSeal,
        chunks: &[TermDecisionChunk],
        rate_of: GenesisRate<'_>,
    ) -> Result<(), FoundationStoreError> {
        let off_roster = chunks.iter().flat_map(|c| c.entries.iter()).any(|e| rate_of(e.city()).is_none());
        if !off_roster {
            return Ok(verify_complete(seal, chunks, rate_of)?);
        }
        let earlier = self.term_added_before(seal.boundary_epoch)?;
        let has_adds = chunks.iter().flat_map(|c| c.entries.iter()).any(|e| matches!(e, TermEntry::Add { .. }));
        let reserved = if has_adds { self.term_reserved_keys()? } else { std::collections::HashSet::new() };
        Ok(verify_complete_with(seal, chunks, rate_of, &earlier, &|k| reserved.contains(k))?)
    }

    /// Undoes the term items the block at exactly `height` applied (a no-op, one lookup, if it applied none): the exact inverse of
    /// [`apply_term_items`](Self::apply_term_items), row for row, the balance included. In a block that also paid or settled a boundary
    /// call this FIRST (the term items are the block's last effect).
    pub fn rollback_term_at(&mut self, height: u64) -> Result<bool, FoundationStoreError> {
        self.written.as_ref().ok_or(FoundationStoreError::NotWritten)?;
        let Some(row) = self.store.get(&term_journal_key(height))? else { return Ok(false) };
        if row.len() < 20 {
            return Err(malformed(format!("the term undo log at {height} was {} bytes", row.len())));
        }
        let balance = u128::from_be_bytes(row[..16].try_into().expect("16"));
        let count = u32::from_be_bytes(row[16..20].try_into().expect("4")) as usize;
        let mut at = 20usize;
        let mut undo: Vec<(Vec<u8>, Option<Vec<u8>>)> = Vec::new();
        let bad = || malformed(format!("the term undo log at {height} is truncated"));
        for _ in 0..count {
            let klen = usize::from(*row.get(at).ok_or_else(bad)?);
            let key = row.get(at + 1..at + 1 + klen).ok_or_else(bad)?.to_vec();
            at += 1 + klen;
            let flag = *row.get(at).ok_or_else(bad)?;
            at += 1;
            let value = if flag == 0 {
                None
            } else {
                let vlen = u32::from_be_bytes(row.get(at..at + 4).ok_or_else(bad)?.try_into().expect("4")) as usize;
                let v = row.get(at + 4..at + 4 + vlen).ok_or_else(bad)?.to_vec();
                at += 4 + vlen;
                Some(v)
            };
            undo.push((key, value));
        }
        if at != row.len() {
            return Err(malformed(format!("the term undo log at {height} has {} bytes after its last entry", row.len() - at)));
        }
        // Checked whole before a write, so a malformed log stages nothing.
        for (key, value) in &undo {
            match value {
                Some(v) => self.store.put(key, v)?,
                None => self.store.delete(key)?,
            }
        }
        self.store.put(&super::BALANCE_KEY, &balance.to_be_bytes())?;
        self.store.delete(&term_journal_key(height))?;
        self.written.as_mut().expect("checked above").balance = balance;
        Ok(true)
    }
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("TERM_SEAL_DOMAIN", hex::encode(TERM_SEAL_DOMAIN)),
        ("TERM_LEAF_DOMAIN", hex::encode(TERM_LEAF_DOMAIN)),
        ("TERM_NODE_DOMAIN", hex::encode(TERM_NODE_DOMAIN)),
        ("TERM_EMPTY_DOMAIN", hex::encode(TERM_EMPTY_DOMAIN)),
        ("TAG_SEAL", TAG_SEAL.to_string()),
        ("TAG_CHUNK", TAG_CHUNK.to_string()),
        ("ENTRY_RATE", ENTRY_RATE.to_string()),
        ("ENTRY_ADD", ENTRY_ADD.to_string()),
        ("RATE_ENTRY_WIRE", RATE_ENTRY_WIRE.to_string()),
        ("ADD_ENTRY_WIRE", ADD_ENTRY_WIRE.to_string()),
        ("CHUNK_FIXED_WIRE", CHUNK_FIXED_WIRE.to_string()),
        ("TERM_ITEM_MIN_WIRE", TERM_ITEM_MIN_WIRE.to_string()),
        ("SEAL_FIXED_WIRE", SEAL_FIXED_WIRE.to_string()),
        ("MAX_PATH_LEN", MAX_PATH_LEN.to_string()),
        ("MAX_ENTRIES_PER_CHUNK", MAX_ENTRIES_PER_CHUNK.to_string()),
        ("REMOVAL_FIXED_WIRE", REMOVAL_FIXED_WIRE.to_string()),
    ]
}

#[cfg(test)]
mod tests;
