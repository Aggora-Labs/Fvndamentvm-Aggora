//! Story 3.3c: the wallet's one concrete [`Transport`], over gRPC, to an `agc_node` that serves the AGC payment methods.
//!
//! ⛔ **A transport is a wire, not an import.** Nothing from `node/` is a dependency of this crate (D-41 item 3; the guard is
//! `tests/no_node_dependency.rs`). The node's messages are re-declared below with `prost::Message` derives and the field numbers
//! of `node/applications/minotari_app_grpc/proto/base_node.proto`, so the two agree by wire format and by a test against a real
//! node (`agc_node`'s `agc_payment_e2e`), never by a shared type.
//!
//! # What the node says, and what this does with it
//!
//! * **Refused (`INVALID_ARGUMENT`):** the node's own reason, whole. [`TransportError::Rejected`], printed verbatim.
//! * **Anything else that is not OK** (`RESOURCE_EXHAUSTED`: the node did not check the proof; `UNAVAILABLE`; `PERMISSION_DENIED`: a
//!   method the node does not serve, or a ban; `UNIMPLEMENTED`; a connection that never opened): not a verdict on the payment.
//!   [`TransportError::Unreachable`]: the payment stays on disk and may be offered again, here or to another node.
//!
//! # Inclusion, DW-232
//!
//! This transport answers `true` only when, by the node's figures, the payment is deep: the nullifier is spent in a block that is at least `depth` blocks
//! below the node's tip. ⭐ Story 21.4 (D-835): `depth` is [`SAFE_DEPTH_FLOOR`] (1,440, one figure on every network: the node's own rewind cap), whatever
//! `safe_depth` the node says: by that figure a node can neither shorten the wait nor make the wallet wait for ever.
//! ⭐ **Story 21.9 (D-835): none of this decides anything any more.** [`crate::submit::settle`] moves the outbox file to the archive on the record the
//! wallet's OWN scan made of the payment (`inclusion.rs`), at that depth below the wallet's own tip. What the node says here, and the evidence it serves,
//! is kept with the archive and said where it differs.
//!
//! **A payment spent by a DIFFERENT transaction** (the same note, offered twice with different randomness, one mined) is
//! spent under the nullifier, which is the NOTE's. DW-271 (Story 3.3d): the status request carries the whole payment, so the node
//! says WHICH payment its block holds. When it is another one, [`Transport::inclusion`] says `Superseded`. A node that cannot say which
//! (`Unknown`, or an older node that sends nothing) is `NotYet`. Since Story 21.9 `confirm` says "superseded" only when the wallet's own
//! scan read a block that lists the payment's nullifier and holds neither of its outputs.
use crate::enc::CT_LEN;
use crate::evidence::{self, Evidence, Listed};
use crate::hash::Field;
use crate::node_sync::NodeSync;
use crate::scan::{BlockMeta, ChainSource, HeaderAnswer, CompactOutput, FullOutput, PublicNote, SourceError, Tip};
use crate::send::wire_nullifier;
use crate::submit::{EvidenceState, Inclusion, NodeClaim, PendingIs, Transport, TransportError};
pub use crate::term::TermView;
use std::collections::BTreeMap;
use std::time::Duration;
use tonic::{client::Grpc, codec::ProstCodec, transport::Endpoint, Code, Request};

/// The depth a payment must have before this wallet forgets it (the node's `MAX_REWIND_DEPTH`: 1,440 since Story 1.25, 720 at 120 s; since Story 21.4 it is
/// the floor AND the cap: no `safe_depth` moves it). A copy on purpose: this crate imports nothing from the node. The node's
/// `agc_payment_e2e` test pins the two equal. It is also how far below its checked height one node's word may take the wallet back
/// (Story 21.2, `store::ROLLBACK_CAP`).
pub const SAFE_DEPTH_FLOOR: u64 = 1_440;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
/// The time a node may spend on a request before its answer starts to travel. A submit makes the node verify a proof, and the node may be busy with a block:
/// generous, but not for ever. (The figure of the request limit this wallet had before Story 21.6, which ended at the response headers.)
const NODE_WORK_ALLOWANCE: Duration = Duration::from_secs(60);

/// **Story 21.6 (D-835): the largest answer this wallet reads, set as the client's decode limit.** ⭐ **Story 24.7a (D-910) bounded the answer that was the
/// largest: the pass-1 read (`GetAgcEncryptedOutputs`) is now paged by the node under [`MAX_PASS_ONE_PAGE_BYTES`] (4 MiB) of ENCODED bytes, whatever a block
/// holds** (a first payment's 800 B handshake trailer made one block at the block ceiling about 17 MB, over this limit and the node's own 8 MiB encoding limit:
/// no node could have served it and no wallet read it). Also inside this limit: the inclusion evidence of a status reply (the node's `MAX_EVIDENCE_BYTES`, about
/// 1.45 MB), a page of city counters ([`MAX_CITY_PAGE_SIZE`]), a pass-2 read ([`CIPHERTEXT_BATCH`]) and a term reply (its named removals come from a decision of at
/// most `TERM_MAX_CHUNKS` chunks of `TERM_CHUNK_MAX_BYTES`, 1 MiB, beside a short entry for each removed city). The node's own gRPC encoding limit is 8 MiB.
/// ⚠️ NOT bounded in bytes by the node: `GetAgcPublicNotes` (DW-359, open). A range of it over this limit is refused.
pub const MAX_ANSWER_BYTES: usize = 6 * 1024 * 1024;

/// **Story 24.7a (D-910): the most ENCODED bytes this wallet accepts in one pass-1 answer, 4 MiB**: a copy on purpose (this crate imports nothing from the node) of the
/// node's `MAX_PASS_ONE_ANSWER_BYTES`, which `agc_node`'s test holds equal. A page over it is a protocol error, measured by `encoded_len` on the decoded answer.
pub const MAX_PASS_ONE_PAGE_BYTES: usize = 4 * 1024 * 1024;

/// Story 24.7a (D-910): the most pages one block may take before the wallet stops reading it. An honest node serves a block at the ceiling in at most 6 (17 MB of a
/// block of first payments over 4 MiB pages); a node that goes on past this is stalling the scan.
const MAX_PAGES_PER_BLOCK: usize = 64;

/// Story 24.7a (D-910): how many times one block is read again from its start because its hash, first index or leaf count changed between two pages (a reorg
/// between them) before the scan stops with "the chain changed under the scan".
const CHANGED_BLOCK_ATTEMPTS: usize = 3;

/// The most bytes one encrypted output takes in a pass-1 answer, without a trailer (Story 24.7a, D-904): its offset (6: key and a 5-byte varint), its 4-byte view tag (6)
/// and the entry's own framing (2).
const ENCRYPTED_OUTPUT_ANSWER_BYTES: u128 = 14;
/// Story 21.19: the most bytes one nullifier takes in a pass-1 answer: its 32 bytes and the entry's framing (2).
const NULLIFIER_ANSWER_BYTES: u128 = 34;
/// Room in a pass-1 answer for everything that is not an output or a nullifier: the tip, the node's caps, `next_height`, `next_cursor` and the block's own fields.
const ANSWER_FIXED_BYTES: u128 = 1_024;
/// What each payment with no trailer adds to a pass-1 answer: two outputs, and one nullifier or two.
const ONE_INPUT_ANSWER_BYTES: u128 = 2 * ENCRYPTED_OUTPUT_ANSWER_BYTES + NULLIFIER_ANSWER_BYTES;
const TWO_INPUT_ANSWER_BYTES: u128 = 2 * ENCRYPTED_OUTPUT_ANSWER_BYTES + 2 * NULLIFIER_ANSWER_BYTES;
// A two-input REPEAT payment costs the most answer bytes per byte of block among the payments with no trailer (a first payment adds its 803 B trailer and is paged:
// no count of outputs bounds an answer, only bytes do).
const _: () = assert!(TWO_INPUT_ANSWER_BYTES * crate::pair_pay::WIRE_LEN as u128 >= ONE_INPUT_ANSWER_BYTES * crate::pair_pay::WIRE_LEN_TWO as u128);
// The per-page bound sits inside what the wallet decodes and what the node encodes (8 MiB), with room for a page's fixed fields.
const _: () = assert!(MAX_PASS_ONE_PAGE_BYTES as u128 + ANSWER_FIXED_BYTES <= MAX_ANSWER_BYTES as u128);
const _: () = assert!(MAX_ANSWER_BYTES <= 8 * 1024 * 1024);

/// **The slowest link this wallet is sized for, in bits a second, from the node to the wallet: 2 Mbit/s** `[ESTIMATE]`. No figure is ruled for the link
/// between a wallet and its node; this is Story 21.6's choice. It is the SLOWER direction of the THIN profile of D-822 (10 Mbit down, 2 Mbit up, 50 ms),
/// which is the answer's direction when a wallet away from home reaches a node on such a line: the answer travels up the node's line.
pub const SLOWEST_LINK_BITS_PER_SEC: u64 = 2_000_000;

/// **Story 21.6: the deadline of one whole call: connect, request, response headers, body and trailers.** The time to connect, plus the node's time to start
/// answering, plus the time [`MAX_ANSWER_BYTES`] takes at [`SLOWEST_LINK_BITS_PER_SEC`] (26 s, rounded up): 5 + 60 + 26 = 91 s. It is one figure for every
/// method. It bounds each call, not a command: a scan makes many.
pub const CALL_DEADLINE: Duration = Duration::from_secs(
    CONNECT_TIMEOUT.as_secs() + NODE_WORK_ALLOWANCE.as_secs() + (MAX_ANSWER_BYTES as u64 * 8).div_ceil(SLOWEST_LINK_BITS_PER_SEC),
);

/// What `localhost` is connected to as (the node binds the IPv4 loopback).
const LOCALHOST_LITERAL: &str = "127.0.0.1";

// ---- the node's messages, declared here (field numbers from base_node.proto, Story 3.3c) --------------------------------------

#[derive(Clone, PartialEq, prost::Message)]
struct SubmitAgcPaymentRequest {
    #[prost(bytes = "vec", tag = "1")]
    payment: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct SubmitAgcPaymentResponse {
    /// Story 21.20 (D-835, T15), ADDITIVE, fields 1..2: the node's own word that it follows the network's tip, and the age of its tip in seconds. An older node
    /// sends neither (`synced` is `None`): read as unknown, never as synced (`node_sync.rs`).
    #[prost(bool, optional, tag = "1")]
    synced: Option<bool>,
    #[prost(uint64, tag = "2")]
    tip_age_secs: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcPaymentStatusRequest {
    #[prost(bytes = "vec", tag = "1")]
    nullifier: Vec<u8>,
    /// Story 3.3d (DW-271): the whole payment, so the node can say which payment spent the nullifier.
    #[prost(bytes = "vec", tag = "2")]
    payment: Vec<u8>,
    /// Story 16.6 (D-803 2c), ADDITIVE: ask for the inclusion evidence (served only for an included payment).
    #[prost(bool, tag = "3")]
    with_evidence: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcPaymentStatusResponse {
    /// 0 unknown, 1 pending, 2 included.
    #[prost(int32, tag = "1")]
    state: i32,
    #[prost(uint64, tag = "2")]
    included_height: u64,
    #[prost(uint64, tag = "3")]
    tip_height: u64,
    #[prost(uint64, tag = "4")]
    safe_depth: u64,
    /// 0 not asked, 1 this payment, 2 a different payment, 3 the node does not know (`AgcSpentBy`).
    #[prost(int32, tag = "5")]
    spent_by: i32,
    // Story 16.6 (D-803 2c), ADDITIVE, fields 6..13: the inclusion evidence (see `evidence.rs`). An older node sends none (empty `block_hash`).
    #[prost(bytes = "vec", tag = "6")]
    block_hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "7")]
    header: Vec<u8>,
    #[prost(bytes = "vec", tag = "8")]
    payment_ids: Vec<u8>,
    #[prost(bytes = "vec", tag = "9")]
    two_input_ids: Vec<u8>,
    #[prost(bytes = "vec", tag = "10")]
    coinbase: Vec<u8>,
    #[prost(bytes = "vec", tag = "11")]
    list_roots: Vec<u8>,
    #[prost(uint32, tag = "12")]
    position: u32,
    /// 0 the one-input payments, 1 the two-input payments, 2 not in this block.
    #[prost(uint32, tag = "13")]
    position_list: u32,
    /// Story 16.22 (D-805 section 6), ADDITIVE: when pending, 0 not asked, 1 the pool holds this payment, 2 a different payment of the same coin (`AgcPendingIs`).
    #[prost(int32, tag = "14")]
    pending_is: i32,
    /// Story 16.22, ADDITIVE: the node holds a verified conflicting payment of the same coin beside its pool.
    #[prost(bool, tag = "15")]
    conflict_seen: bool,
    /// Story 21.20 (D-835, T15), ADDITIVE, fields 16..17: the node's own word that it follows the network's tip, and the age of its tip in seconds. An older node
    /// sends neither (`synced` is `None`): read as unknown, never as synced (`node_sync.rs`).
    #[prost(bool, optional, tag = "16")]
    synced: Option<bool>,
    #[prost(uint64, tag = "17")]
    tip_age_secs: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcCityCounterResponse {
    #[prost(string, tag = "1")]
    demurrage_in: String,
    #[prost(string, tag = "2")]
    outflow: String,
    // Story 11.3, ADDITIVE (tags 3..): the node's own cap figures. An older node sends none of them (empty strings).
    #[prost(string, tag = "3")]
    epoch_cap: String,
    #[prost(string, tag = "4")]
    claimed_in_epoch: String,
    #[prost(bool, tag = "5")]
    cap_open: bool,
    #[prost(uint32, tag = "6")]
    cap_epoch: u32,
    #[prost(string, tag = "7")]
    available: String,
}

// Story 16.9 (DW-522): the paged read of EVERY city's counters. Field numbers from base_node.proto (`AgcCityCountersRequest` and its answer). The request
// carries a page index and never a city: what this wallet sends is a function of the chain.

#[derive(Clone, PartialEq, prost::Message)]
struct AgcCityCountersRequest {
    #[prost(uint32, tag = "1")]
    page: u32,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcCityCountersResponse {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint32, tag = "3")]
    total_cities: u32,
    #[prost(uint32, tag = "4")]
    page_size: u32,
    #[prost(uint32, tag = "5")]
    page: u32,
    #[prost(message, repeated, tag = "6")]
    cities: Vec<AgcCityCounterResponse>,
    /// Story 21.20 (D-835, T15), ADDITIVE, fields 7..8: the node's own word that it follows the network's tip, and the age of its tip in seconds. An older node
    /// sends neither (`synced` is `None`): read as unknown, never as synced (`node_sync.rs`).
    #[prost(bool, optional, tag = "7")]
    synced: Option<bool>,
    #[prost(uint64, tag = "8")]
    tip_age_secs: u64,
}

// Story 10.6 (D-208, D-211): the term-decision read. Field numbers from base_node.proto (`AgcTermRequest` and its answer).

#[derive(Clone, PartialEq, prost::Message)]
struct AgcTermRequest {
    #[prost(bool, tag = "1")]
    with_city: bool,
    #[prost(uint32, tag = "2")]
    city: u32,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcTermSealMsg {
    #[prost(uint32, tag = "1")]
    revision: u32,
    #[prost(uint32, tag = "2")]
    chunk_count: u32,
    #[prost(uint32, tag = "3")]
    chunks_received: u32,
    #[prost(bool, tag = "4")]
    complete: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcTermRemovalMsg {
    #[prost(uint32, tag = "1")]
    city: u32,
    #[prost(uint32, tag = "2")]
    reason_code: u32,
    #[prost(bytes = "vec", tag = "3")]
    reason_text: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcRemovedCityMsg {
    #[prost(uint32, tag = "1")]
    city: u32,
    #[prost(uint32, tag = "2")]
    removed_epoch: u32,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcTermCityMsg {
    #[prost(uint32, tag = "1")]
    city: u32,
    #[prost(string, tag = "2")]
    annual_rate: String,
    #[prost(bool, tag = "4")]
    removed: bool,
    #[prost(uint32, tag = "5")]
    removed_epoch: u32,
    #[prost(bool, tag = "6")]
    named_for_removal: bool,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcTermResponse {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(uint32, tag = "2")]
    tip_epoch: u32,
    #[prost(uint32, tag = "3")]
    term: u32,
    #[prost(uint64, tag = "4")]
    next_boundary: u64,
    #[prost(uint64, tag = "5")]
    epochs_to_boundary: u64,
    #[prost(bool, tag = "6")]
    has_seal: bool,
    #[prost(message, optional, tag = "7")]
    seal: Option<AgcTermSealMsg>,
    #[prost(message, repeated, tag = "8")]
    named_for_removal: Vec<AgcTermRemovalMsg>,
    #[prost(message, repeated, tag = "9")]
    removed: Vec<AgcRemovedCityMsg>,
    #[prost(bool, tag = "10")]
    has_city: bool,
    #[prost(message, optional, tag = "11")]
    city: Option<AgcTermCityMsg>,
    /// Story 21.20 (D-835, T15), ADDITIVE, fields 12..13: the node's own word that it follows the network's tip, and the age of its tip in seconds. An older node
    /// sends neither (`synced` is `None`): read as unknown, never as synced (`node_sync.rs`).
    #[prost(bool, optional, tag = "12")]
    synced: Option<bool>,
    #[prost(uint64, tag = "13")]
    tip_age_secs: u64,
}

/// The most cities a node may name in one answer. A seal is at most 8,192 bytes and a removal is at least 8, so a node that sends more is lying
/// or broken: refused, never rendered.
const MAX_NAMED: usize = 1_024;

// Story 9.2 (D-131): the public-note read. Field numbers from base_node.proto (`AgcPublicNotesRequest` and its answer).

#[derive(Clone, PartialEq, prost::Message)]
struct AgcPublicNotesRequest {
    #[prost(uint64, tag = "1")]
    start_height: u64,
    #[prost(uint64, tag = "2")]
    end_height: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcPublicNotesResponse {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(message, repeated, tag = "4")]
    blocks: Vec<AgcPublicBlock>,
    /// Story 3.7, ADDITIVE: the note tree's root as of `tip_hash`. An older node sends none (empty).
    #[prost(bytes = "vec", tag = "5")]
    tip_note_root: Vec<u8>,
    /// Story 21.20 (D-835, T15), ADDITIVE, fields 6..7: the node's own word that it follows the network's tip, and the age of its tip in seconds. An older node
    /// sends neither (`synced` is `None`): read as unknown, never as synced (`node_sync.rs`).
    #[prost(bool, optional, tag = "6")]
    synced: Option<bool>,
    #[prost(uint64, tag = "7")]
    tip_age_secs: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcPublicBlock {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    prev_hash: Vec<u8>,
    #[prost(uint32, tag = "4")]
    epoch: u32,
    #[prost(uint64, tag = "5")]
    first_index: u64,
    #[prost(uint32, tag = "6")]
    output_count: u32,
    #[prost(message, repeated, tag = "7")]
    notes: Vec<AgcPublicNoteMsg>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcPublicNoteMsg {
    #[prost(uint64, tag = "1")]
    leaf_index: u64,
    #[prost(bytes = "vec", tag = "2")]
    pk: Vec<u8>,
    #[prost(uint64, tag = "3")]
    amount: u64,
    #[prost(bytes = "vec", tag = "4")]
    r: Vec<u8>,
    #[prost(uint32, tag = "5")]
    stamp: u32,
    #[prost(bytes = "vec", tag = "6")]
    commitment: Vec<u8>,
    #[prost(bytes = "vec", tag = "7")]
    tag_field: Vec<u8>,
}

// Story 9.5 (D-131): the encrypted-output reads. Field numbers from base_node.proto (`AgcEncryptedOutputsRequest` ... `AgcCiphertext`).

#[derive(Clone, PartialEq, prost::Message)]
struct AgcEncryptedOutputsRequest {
    #[prost(uint64, tag = "1")]
    start_height: u64,
    #[prost(uint64, tag = "2")]
    end_height: u64,
    /// Story 24.7a (D-910): where to continue inside a block an earlier answer stopped in the middle of.
    #[prost(message, optional, tag = "3")]
    cursor: Option<AgcPassOneCursorMsg>,
}

/// Story 24.7a (D-910): a place inside a block's payment run.
#[derive(Clone, PartialEq, prost::Message)]
struct AgcPassOneCursorMsg {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(uint32, tag = "2")]
    payment_index: u32,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcEncryptedOutputsResponse {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    // Field 4 (`max_outputs`) is no longer set by the node (Story 24.7a, D-910): the bound is in bytes, and this wallet holds its own.
    #[prost(message, repeated, tag = "5")]
    blocks: Vec<AgcEncryptedBlockMsg>,
    #[prost(uint64, tag = "6")]
    next_height: u64,
    /// Story 24.7a (D-910): present exactly when the last block is partial.
    #[prost(message, optional, tag = "7")]
    next_cursor: Option<AgcPassOneCursorMsg>,
    /// Story 21.20 (D-835, T15), ADDITIVE, fields 9..10: the node's own word that it follows the network's tip, and the age of its tip in seconds. An older node
    /// sends neither (`synced` is `None`): read as unknown, never as synced (`node_sync.rs`).
    #[prost(bool, optional, tag = "9")]
    synced: Option<bool>,
    #[prost(uint64, tag = "10")]
    tip_age_secs: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcEncryptedBlockMsg {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    first_index: u64,
    #[prost(uint32, tag = "4")]
    output_count: u32,
    #[prost(message, repeated, tag = "5")]
    outputs: Vec<AgcEncryptedOutputMsg>,
    /// Story 21.19: empty from a node that predates the field.
    #[prost(bytes = "vec", repeated, tag = "6")]
    nullifiers: Vec<Vec<u8>>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcEncryptedOutputMsg {
    #[prost(uint32, tag = "1")]
    offset: u32,
    // Story 24.7a (D-904): field 2 (the epk) is reserved in the node's message; the 4-byte view tag is field 3 and the handshake trailer field 4.
    #[prost(uint32, tag = "3")]
    tag: u32,
    /// The payment's 800 B handshake trailer, on its slot 0 output only, when it is a first payment; empty otherwise.
    #[prost(bytes = "vec", tag = "4")]
    trailer: Vec<u8>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcCiphertextsRequest {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(uint32, repeated, tag = "2")]
    positions: Vec<u32>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcCiphertextsResponse {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(bytes = "vec", tag = "2")]
    hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_positions: u64,
    #[prost(message, repeated, tag = "4")]
    outputs: Vec<AgcCiphertextMsg>,
    /// Story 21.20 (D-835, T15), ADDITIVE, fields 5..6: the node's own word that it follows the network's tip, and the age of its tip in seconds. An older node
    /// sends neither (`synced` is `None`): read as unknown, never as synced (`node_sync.rs`).
    #[prost(bool, optional, tag = "5")]
    synced: Option<bool>,
    #[prost(uint64, tag = "6")]
    tip_age_secs: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcCiphertextMsg {
    #[prost(uint32, tag = "1")]
    offset: u32,
    #[prost(bytes = "vec", tag = "2")]
    commitment: Vec<u8>,
    #[prost(bytes = "vec", tag = "3")]
    ciphertext: Vec<u8>,
}

const SUBMIT: &str = "/tari.rpc.BaseNode/SubmitAgcPayment";
const STATUS: &str = "/tari.rpc.BaseNode/GetAgcPaymentStatus";
/// Story 16.9: the paged read of every city. (The node's named, one-city route is never called from this crate: a request that names a city tells the node
/// which city the wallet cares about. `tests/queries.rs` greps this crate's source for it.)
const CITY_PAGES: &str = "/tari.rpc.BaseNode/GetAgcCityCounters";
const TERM: &str = "/tari.rpc.BaseNode/GetAgcTerm";
const PUBLIC_NOTES: &str = "/tari.rpc.BaseNode/GetAgcPublicNotes";
const ENCRYPTED_OUTPUTS: &str = "/tari.rpc.BaseNode/GetAgcEncryptedOutputs";
const CIPHERTEXTS: &str = "/tari.rpc.BaseNode/GetAgcCiphertexts";
const HEADER_RANGE: &str = "/tari.rpc.BaseNode/GetAgcHeaderRange";
const BLOCK_RANGE: &str = "/tari.rpc.BaseNode/GetAgcBlockRange";
/// ⭐ Story 21.31 (D-915): the node's read-only founder checkpoint route. The request is empty: every wallet sends the same bytes.
const FOUNDER_CHECKPOINT: &str = "/tari.rpc.BaseNode/GetAgcFounderCheckpoint";

/// **Story 21.20: a reply that carries the node's `synced` and `tip_age_secs`.** [`GrpcTransport::call`] reads them off every reply it decodes and keeps the
/// last ([`GrpcTransport::node_sync`]).
trait SyncCarrier {
    fn sync_fields(&self) -> NodeSync;
}

macro_rules! sync_carriers {
    ($($t:ty),* $(,)?) => {$(
        impl SyncCarrier for $t {
            fn sync_fields(&self) -> NodeSync {
                NodeSync::from_wire(self.synced, self.tip_age_secs)
            }
        }
    )*};
}

sync_carriers!(
    SubmitAgcPaymentResponse,
    AgcPaymentStatusResponse,
    AgcCityCountersResponse,
    AgcTermResponse,
    AgcPublicNotesResponse,
    AgcEncryptedOutputsResponse,
    AgcCiphertextsResponse,
    AgcHeaderRangeResponse,
);

/// Story 21.18: how many headers the chain source asks for at a time. The node's cap is the same at the time of writing; a smaller one is obeyed.
pub const HEADER_WINDOW: u64 = 128;

#[derive(Clone, PartialEq, prost::Message)]
struct AgcHeaderRangeRequest {
    #[prost(uint64, tag = "1")]
    start_height: u64,
    #[prost(uint64, tag = "2")]
    end_height: u64,
}

#[derive(Clone, PartialEq, prost::Message)]
struct AgcHeaderRangeResponse {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(bytes = "vec", repeated, tag = "4")]
    headers: Vec<Vec<u8>>,
    /// Story 21.20 (D-835, T15), ADDITIVE, fields 5..6: the node's own word that it follows the network's tip, and the age of its tip in seconds. An older node
    /// sends neither (`synced` is `None`): read as unknown, never as synced (`node_sync.rs`).
    #[prost(bool, optional, tag = "5")]
    synced: Option<bool>,
    #[prost(uint64, tag = "6")]
    tip_age_secs: u64,
}

/// `AgcRangeRequest` (base_node.proto): the blocks in `[start_height, end_height)`, whole.
#[derive(Clone, PartialEq, prost::Message)]
struct AgcRangeRequest {
    #[prost(uint64, tag = "1")]
    start_height: u64,
    #[prost(uint64, tag = "2")]
    end_height: u64,
}

/// `AgcRangeBlock` (base_node.proto). Its `hash` (tag 2) is not declared: the wallet hashes the header in `block` itself.
#[derive(Clone, PartialEq, prost::Message)]
pub struct AgcRangeBlock {
    #[prost(uint64, tag = "1")]
    pub height: u64,
    #[prost(bytes = "vec", tag = "3")]
    pub block: Vec<u8>,
}

/// `AgcRangeResponse` (base_node.proto), the fields this wallet reads.
#[derive(Clone, PartialEq, prost::Message)]
pub struct AgcRangeResponse {
    #[prost(uint64, tag = "1")]
    pub tip_height: u64,
    /// The blocks served, in height order. A page stops at the node's byte bound.
    #[prost(message, repeated, tag = "6")]
    pub blocks: Vec<AgcRangeBlock>,
    /// The first height neither served nor named in `too_large`.
    #[prost(uint64, tag = "7")]
    pub next_height: u64,
    /// Heights whose block alone is over the node's byte bound: not served.
    #[prost(uint64, repeated, tag = "8")]
    pub too_large: Vec<u64>,
}

/// ⭐ Story 21.31: `GetAgcFounderCheckpointRequest {}` (base_node.proto): no field, so it names nothing.
#[derive(Clone, PartialEq, prost::Message)]
struct GetAgcFounderCheckpointRequest {}

/// ⭐ Story 21.31: `GetAgcFounderCheckpointResponse` (base_node.proto): the wire form of the newest SIGNED checkpoint the node holds (empty: none), and the node's
/// word on whether binding checkpoints have retired on its chain.
#[derive(Clone, PartialEq, prost::Message)]
struct GetAgcFounderCheckpointResponse {
    #[prost(bytes = "vec", tag = "1")]
    checkpoint: Vec<u8>,
    #[prost(bool, tag = "2")]
    retired: bool,
}

/// Story 21.18: a node's answer to `GetAgcHeaderRange`, shape-checked: `headers[i]` is the header of block `start + i`, each 155 B, content unchecked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeaderPage {
    pub max_range: u64,
    pub headers: Vec<Vec<u8>>,
}

/// Story 21.18: why no headers came.
#[derive(Debug)]
pub enum HeaderRefusal {
    /// The node does not have the method (older), or does not allow it.
    NotOffered,
    /// A pruning node: it serves no header below this height.
    Pruned(u64),
    Failed(TransportError),
}

fn header_refusal(e: TransportError) -> HeaderRefusal {
    if let TransportError::Unreachable(m) = &e {
        // `status_error` writes the node's text, then the status code it came with: the code is what is read, at the end.
        let is = |code: Code| m.ends_with(&format!("({code})"));
        if is(Code::Unimplemented) || is(Code::PermissionDenied) {
            return HeaderRefusal::NotOffered;
        }
        if is(Code::NotFound) {
            let floor = m.strip_prefix("pruned below ").and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|d| d.parse().ok());
            if let Some(floor) = floor {
                return HeaderRefusal::Pruned(floor);
            }
        }
    }
    HeaderRefusal::Failed(e)
}

fn decode_header_range(start: u64, end: u64, r: AgcHeaderRangeResponse) -> Result<HeaderPage, TransportError> {
    let asked = end.saturating_sub(start).min(HEADER_WINDOW);
    if r.headers.len() as u64 > asked {
        return Err(TransportError::Protocol(format!("the node sent {} headers where at most {asked} were asked for", r.headers.len())));
    }
    if let Some(bad) = r.headers.iter().find(|h| h.len() != evidence::STRIPPED_HEADER_BYTES) {
        return Err(TransportError::Protocol(format!("a served header is {} bytes, not {}", bad.len(), evidence::STRIPPED_HEADER_BYTES)));
    }
    Ok(HeaderPage { max_range: r.max_range, headers: r.headers })
}

/// How many blocks of encrypted outputs the chain source asks for at a time (Story 9.5). The node's own cap is larger (`max_range`, 32 at
/// the time of writing) and it may serve fewer (its byte bound); a node that reports a smaller cap is obeyed.
pub const ENCRYPTED_WINDOW: u64 = 16;

/// The most positions the chain source asks for in one pass-2 request when the node has not said (the node's cap, 4,096 at the time of
/// writing, is obeyed when it is smaller).
pub const CIPHERTEXT_BATCH: u64 = 1_024;

/// Story 16.9: how many times a counter read is started again when its pages disagree about the tip (a block landed between two pages), before it is an error.
pub const CITY_READ_ATTEMPTS: usize = 3;
/// Story 16.9: a node that claims more cities than this, or more pages than [`MAX_CITY_PAGES`], is not believed and nothing is asked of it (the live roster
/// is 28,414 cities; a page holds 1,000 at the time of writing).
const MAX_CITIES: u32 = 1 << 20;
const MAX_CITY_PAGES: u32 = 4_096;
/// The most cities one page may hold: a node that says it serves more is not believed. A page of this size, every figure at its longest, is under 1 MB,
/// well inside [`MAX_ANSWER_BYTES`].
const MAX_CITY_PAGE_SIZE: u32 = 4_096;

/// A block cannot append more leaves than this: a node that claims more is not believed, and nothing is allocated for it.
///
/// ⭐ **Story 22.10: what this bounds, and what it does not.** It bounds `output_count`, the TOTAL leaves of a block, public ones included, and is the allocation
/// guard of [`GrpcChainSource::block_leaves`] (`vec![None; output_count]`). It is NOT the byte cap's figure and is not lowered to it: the byte cap bounds the
/// ENCRYPTED outputs ([`max_encrypted_outputs`], 89,358), but a public leaf (a stage-action release) can be as short as 67 B, so the byte cap alone allows more
/// than 300,000 of them; the real limit there is the chain's per-city item limits, which this wallet does not hold (a ledger entry, Story 22.10 T8).
pub const MAX_BLOCK_LEAVES: u32 = 300_000;

/// ⭐ **Story 22.10 (D-836, finding L15): the most encrypted outputs a block can hold**, with the shortest payment (751 B, two outputs) filling the byte ceiling:
/// `2 * (BLOCK_CEILING_BYTES / WIRE_LEN)`, 89,358 (a block of two-input payments, 793 B, holds 84,626). Computed from the constants, never a copy of the figure.
/// A pass-1 page that lists more encrypted outputs for a block than this is refused before the block is stored and before any ciphertext is asked for, so a node
/// cannot flood a candidate address with sealed outputs beyond what a block can carry.
pub fn max_encrypted_outputs() -> usize {
    2 * (phase1_math::BLOCK_CEILING_BYTES as usize / crate::pair_pay::WIRE_LEN)
}

/// ⭐ **Story 22.10: the most nullifiers a block can list**: two-input payments (793 B) publish two each, so a block of them lists
/// `2 * (BLOCK_CEILING_BYTES / WIRE_LEN_TWO)`, 84,626 (one-input payments list half as many a byte). Never more than [`max_encrypted_outputs`].
pub fn max_nullifiers() -> usize {
    2 * (phase1_math::BLOCK_CEILING_BYTES as usize / crate::pair_pay::WIRE_LEN_TWO)
}

/// ⭐ **Story 22.10 (D-836, finding L15): the most encrypted outputs one BURST of the gRPC source holds** (about 19 MB of ciphertexts and commitments at 72 B each).
/// A burst is the run of blocks of one pass-1 window whose ciphertexts are asked for back to back before the first of them is processed; it is cut before the block
/// that would pass this many encrypted outputs, and never holds less than one whole block (one block holds at most [`max_encrypted_outputs`]). The cut is a function
/// of the chain and of this constant, never of what the wallet holds, so every wallet sends the same requests at the same points of its scan.
pub const BURST_OUTPUT_BUDGET: usize = 262_144;

/// How many blocks the chain source asks for at a time. The node's own cap is larger (`max_range`, 256 at the time of writing); a node
/// that reports a smaller one is obeyed, never overrun.
pub const PUBLIC_NOTES_WINDOW: u64 = 128;

/// ⭐ **Story 22.9 (D-836, finding L12): where the window that holds `height` starts.** Every window this wallet asks a node for (public notes, pass 1, headers)
/// starts at a multiple of its span counted from block 1: `1 + ((height - 1) / span) * span` (and `0` for height `0`; a `span` of 0 is read as 1). Alignment is by the
/// wallet's own constants, never by a number a node says, so two wallets of one build that stopped at different heights inside one window send the same bytes.
pub fn window_start(height: u64, span: u64) -> u64 {
    if height == 0 {
        return 0;
    }
    let span = span.max(1);
    1 + ((height - 1) / span) * span
}

/// ⭐ Story 22.9: the smallest `--scan-bucket`, and the width of the pass-1 window, which is the default bucket: sixteen blocks, about sixteen minutes at the 60 s block.
pub const SCAN_BUCKET_MIN: u64 = ENCRYPTED_WINDOW;
/// ⭐ Story 22.9: the widest `--scan-bucket` (a bucket of this many blocks costs up to this many blocks of download a scan).
pub const SCAN_BUCKET_MAX: u64 = 8_192;

/// ⭐ Story 22.9: `--scan-bucket`'s value: a whole number of blocks, a multiple of 16, from 16 to 8,192.
pub fn parse_scan_bucket(text: &str) -> Result<u64, String> {
    let bad = || format!("--scan-bucket needs a whole number of blocks that is a multiple of {SCAN_BUCKET_MIN}, from {SCAN_BUCKET_MIN} to {SCAN_BUCKET_MAX} (got {text:?})");
    let n: u64 = text.trim().parse().map_err(|_| bad())?;
    if n < SCAN_BUCKET_MIN || n > SCAN_BUCKET_MAX || n % SCAN_BUCKET_MIN != 0 {
        return Err(bad());
    }
    Ok(n)
}

/// ⭐ Story 22.9: the one line printed before a scan that was given a `--scan-bucket` of `blocks`.
pub fn scan_bucket_line(blocks: u64) -> String {
    format!(
        "This scan starts from a block that is a multiple of {blocks}, so the node learns where this wallet stopped only to within {blocks} blocks. It reads up to {} blocks again each time.",
        blocks.saturating_sub(1)
    )
}

/// One block of a public-note read, as this wallet keeps it: the block's meta and its public notes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicBlock {
    pub meta: BlockMeta,
    pub notes: Vec<PublicNote>,
}

/// What a node answers to `GetAgcPublicNotes`, checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicNotesPage {
    pub tip: Tip,
    /// Story 3.7: the node's note-tree root at `tip`; `None` from a node that predates the field.
    pub tip_note_root: Option<Field>,
    /// The widest range the node serves in one request.
    pub max_range: u64,
    /// The blocks of the asked range that exist, in height order, contiguous from the first asked.
    pub blocks: Vec<PublicBlock>,
}

/// One encrypted output as pass 1 serves it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncryptedOutput {
    /// Position among the block's leaves.
    pub offset: u32,
    /// The 4-byte view tag (D-904).
    pub tag: [u8; 4],
    /// The handshake trailer of a first payment, on its slot 0 output; `None` everywhere else.
    pub trailer: Option<Box<[u8; crate::pair::TRAILER_LEN]>>,
}

/// One block of a pass-1 read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncryptedBlock {
    pub height: u64,
    pub hash: Field,
    pub first_index: u64,
    pub output_count: u32,
    pub outputs: Vec<EncryptedOutput>,
    /// Story 21.19: the nullifiers the block's payments publish, in the block's order. Empty with outputs present: the node did not say.
    pub nullifiers: Vec<Field>,
}

/// **Story 24.7a (D-910): a place inside a block's payment run**: the block's height and the index of a payment among the block's payments (both lists, in the
/// block's order). A pass-1 read goes on from one; the node names it in `next_cursor`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PassOneCursor {
    pub height: u64,
    pub payment_index: u32,
}

/// What a node answers to `GetAgcEncryptedOutputs`, checked: ONE PAGE. ⭐ Story 24.7a (D-910): the last block may be PARTIAL (a whole number of payments, then
/// `next_cursor`), and the first, when a cursor was sent, is the continuation of the block that cursor names. A block is read only once complete: see
/// [`GrpcChainSource`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncryptedPage {
    pub tip: Tip,
    pub max_range: u64,
    /// Contiguous from the first height asked; may stop short of the range (the node's byte bound).
    pub blocks: Vec<EncryptedBlock>,
    /// The first height not served whole: the last block's, when it is partial.
    pub next_height: u64,
    /// Set exactly when the last block is partial: where the next page starts.
    pub next_cursor: Option<PassOneCursor>,
}

/// What a node answers to `GetAgcCiphertexts`, checked: one entry per position asked, in the order asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CiphertextPage {
    pub hash: Field,
    pub max_positions: u64,
    pub outputs: Vec<FullOutput>,
}

/// Where a payment is, as a node reports it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaymentState {
    /// Neither in the node's pool nor spent on its chain.
    Unknown,
    /// In the node's mempool.
    Pending,
    /// Its nullifier was spent in the block at this height.
    Included { height: u64 },
}

/// Which payment spent the nullifier, as the node answers (Story 3.3d, DW-271).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpentBy {
    /// The node compared nothing (not included, or a node older than DW-271).
    NotAsked,
    /// The block holds exactly this payment.
    This,
    /// The block spent the nullifier with a different payment.
    Other,
    /// The node could not read the block back.
    Unknown,
}

/// A node's answer to "where is this payment".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaymentStatus {
    pub state: PaymentState,
    pub tip_height: u64,
    /// The deepest reorganisation the node says it will follow. Story 21.4: decoded and decides nothing.
    pub safe_depth: u64,
    /// Meaningful when `state` is `Included`.
    pub spent_by: SpentBy,
    /// Story 16.22: meaningful when `state` is `Pending`; `NotAsked` from a node that predates it.
    pub pending_is: PendingIs,
    /// Story 16.22: meaningful when `state` is `Pending`.
    pub conflict_seen: bool,
    /// ⭐ Story 21.20 (D-835, T15): what the node said of its own sync state in this reply. A node that is not synced is not decisive (`node_sync.rs`).
    pub sync: NodeSync,
}

/// A city's public counters on a node's chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityCounter {
    /// The sum of every `owed` credited to the city.
    pub demurrage_in: u128,
    pub outflow: u128,
    /// Story 11.3: the node's cap figures, `None` from a node that predates them.
    pub cap: Option<CityCap>,
}

/// Story 11.3: what the NODE reports of a city's commitment cap (`mechanisms.md` §2, D-209). Read, never recomputed here (NFR4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CityCap {
    /// The plain 10 % cap the node froze at the boundary of `cap_epoch`.
    pub epoch_cap: u128,
    /// What the city has already claimed (awards and their fees) against it in `cap_epoch`.
    pub claimed_in_epoch: u128,
    /// The epoch the cap was opened for; `None` before the first block after genesis opens one.
    pub cap_epoch: Option<u32>,
    /// The city's `available` at the node's tip epoch.
    pub available: u128,
}

impl CityCap {
    /// What may still be claimed this epoch: `epoch_cap - claimed_in_epoch` (0 when no epoch is open yet).
    pub fn headroom(&self) -> u128 {
        if self.cap_epoch.is_none() {
            return 0;
        }
        self.epoch_cap.saturating_sub(self.claimed_in_epoch)
    }
}

/// **What the transport makes of a node address the user typed**, before anything is opened: [`GrpcTransport::new_with_tls`] and [`endpoints`] (D-917) read
/// it through [`node_address`] alone, so the address the second-node check classifies is the address a connection is made to.
struct NodeAddress {
    /// The user's address, with `http://` when it named no scheme, without its user part, and with `https` in lower case once it is known to be TLS.
    uri: String,
    /// Story 21.6: where the connection is really made ([`dial_address`]).
    dial: String,
    /// Whether the connection is TLS with the certificate pinned (Story 21.24b).
    is_tls: bool,
}

/// The transport's one parse of a node address: [`check_node_address`], then [`without_user_part`] and [`dial_address`].
fn node_address(node: &str, allow_plaintext: bool, tls: Option<&crate::pinned_tls::PinnedTls>) -> Result<NodeAddress, TransportError> {
    let uri = if node.contains("://") { node.to_string() } else { format!("http://{node}") };
    // Parsed now, so a malformed address is refused before anything is offered to anyone.
    let parsed = uri.parse::<tonic::transport::Uri>().map_err(|e| TransportError::Unreachable(format!("{node:?} is not a node address: {e}")))?;
    let is_tls = check_node_address(&parsed, allow_plaintext, tls)?;
    let uri = without_user_part(uri, &parsed);
    // The scheme is written in lower case once it is known to be `https`, so `dial` can name the plain endpoint tonic is handed (`connect_pinned`).
    let uri = match (is_tls, uri.get(5..)) { (true, Some(rest)) => format!("https{rest}"), _ => uri };
    let dial = dial_address(&uri, &parsed);
    Ok(NodeAddress { uri, dial, is_tls })
}

/// The pinned connection names its port: there is no silent 443 (the node's gRPC port is its own).
const HTTPS_NEEDS_PORT: &str = "the https node address needs an explicit :PORT";

/// A resolver: the IP addresses of a host name (the system's by default, a table in a test). Story 21.23; moved here from `twonodes.rs` by D-917.
pub type Resolver<'a> = &'a dyn Fn(&str, u16) -> std::io::Result<Vec<std::net::IpAddr>>;

/// The system's resolver, asked for the host the user typed and nothing else. Story 21.23; moved here from `twonodes.rs` by D-917 (DW-2288).
pub fn system_resolver(host: &str, port: u16) -> std::io::Result<Vec<std::net::IpAddr>> {
    use std::net::ToSocketAddrs;
    Ok((host, port).to_socket_addrs()?.map(|s| s.ip()).collect())
}

/// **The endpoints (resolved socket addresses) an address names, as THIS transport connects to them** (Story 21.23's classifier, moved into the transport by
/// D-917, DW-2288). The address is read by the transport's own parse ([`node_address`]: [`check_node_address`] under the process's pin, then [`dial_address`]),
/// so the classifier judges the address that is dialled: only the exact host `localhost` (any case) is the literal [`LOCALHOST_LITERAL`] and never resolved; any
/// other name (`x.localhost`, `localhost.`) is handed to the resolver, as the connection hands it; an `http` address without a port is port 80, as tonic
/// dials it; an `https` address without a port is refused, as [`GrpcTransport`] refuses it. The plaintext rule is not judged here (the transport judges it
/// when it is built): only the address. Only the host the user typed is resolved; a failure is said by name ([`crate::words::endpoint_unresolved`]).
/// ⚠️ D-917 (i), filed: the check and the dial resolve separately, so a resolver that answers differently the second time is not seen.
pub fn endpoints(addr: &str, resolve: Resolver<'_>) -> Result<Vec<std::net::SocketAddr>, String> {
    let said = |why: &str| crate::words::endpoint_unresolved(addr, why);
    let a = node_address(addr, true, crate::pinned_tls::node_tls()).map_err(|e| match e {
        TransportError::Rejected(m) | TransportError::Unreachable(m) | TransportError::Malformed(m) | TransportError::Protocol(m) => said(&m),
    })?;
    let parsed = a.dial.parse::<tonic::transport::Uri>().map_err(|e| said(&format!("not a node address: {e}")))?;
    let host = unbracketed(parsed.host().ok_or_else(|| said("no host in the address"))?);
    let port = match parsed.port_u16() {
        Some(p) => p,
        None if a.is_tls => return Err(said(HTTPS_NEEDS_PORT)),
        None => 80,
    };
    let ips: Vec<std::net::IpAddr> = match host.parse::<std::net::IpAddr>() {
        Ok(ip) => vec![ip],
        Err(_) => resolve(host, port).map_err(|e| said(&e.to_string()))?,
    };
    if ips.is_empty() {
        return Err(said("the name resolved to no address"));
    }
    Ok(ips.into_iter().map(|ip| std::net::SocketAddr::new(ip.to_canonical(), port)).collect())
}

/// A [`Transport`] to one node. It opens no connection until it is used, and a use that cannot connect is `Unreachable`.
///
/// ⚠️ It owns a small single-threaded async runtime and BLOCKS the calling thread on it. Call it from a plain thread (the CLI,
/// a test's `spawn_blocking`), never from inside another runtime's async task.
pub struct GrpcTransport {
    uri: String,
    /// Story 21.6: the address a connection is really made to: `uri`, with `localhost` written as the literal loopback address ([`dial_address`]).
    dial: String,
    /// Story 21.6: the deadline of one whole call, [`CALL_DEADLINE`] (a test may shorten it).
    deadline: Duration,
    rt: tokio::runtime::Runtime,
    final_depth: Option<u64>,
    /// Story 16.6: the network's wire byte the evidence is checked under (the id and body root are domain-separated by it); the default is MainNet's.
    network: agc_constants::Network,
    /// Story 16.6 (D-803 2b): the user passed `--allow-plaintext`, so a non-loopback address was accepted. Kept so a library path that opens a second
    /// connection to the same node (the scan inside a send) is held to the same decision.
    plaintext_ok: bool,
    /// ⭐ Story 22.9: the user's `--scan-bucket` (0: none), kept here so the scan inside a send or a sweep is built under the same setting as the command's own.
    scan_bucket: u64,
    /// **Story 21.24b: `Some` when this node is reached over TLS with its certificate pinned** (an `https://` address and the user's pin). The only place the
    /// node's credentials live; a plain `http` transport has `None` and sends none.
    tls: Option<crate::pinned_tls::PinnedTls>,
    /// Story 16.9: a stand-in for the socket, for tests (`scripted`). `None` in every real use.
    wire: Option<ScriptedWire>,
    /// **Story 21.20 (D-835, T15): the sync fields of the last reply this transport decoded** (any route). `NodeSync::UNKNOWN` before the first.
    seen_sync: std::sync::Mutex<NodeSync>,
}

/// Story 16.9: what a scripted transport sends a request to: the method path and the request's protobuf bytes, answered with the response's protobuf
/// bytes. A test records the bytes (they are exactly what a node would have received) and plays the node.
pub type ScriptedWire = Box<dyn Fn(&str, &[u8]) -> Result<Vec<u8>, TransportError> + Send + Sync>;

impl GrpcTransport {
    /// `node` is `host:port` or a full `http://host:port` URI. ⛔ **Story 16.6 (D-803 2b): a plaintext address that is not loopback is REFUSED** (before any
    /// connection) unless built with [`GrpcTransport::new_with`]`(node, true)`: this wallet has no TLS (DW-270), so a bare `host:port` beyond this machine
    /// would carry payments, addresses and the user's queries in the clear.
    pub fn new(node: &str) -> Result<GrpcTransport, TransportError> {
        GrpcTransport::new_with(node, false)
    }

    /// [`GrpcTransport::new`] where `allow_plaintext` is the user's explicit `--allow-plaintext`.
    pub fn new_with(node: &str, allow_plaintext: bool) -> Result<GrpcTransport, TransportError> {
        GrpcTransport::new_with_tls(node, allow_plaintext, crate::pinned_tls::node_tls().cloned())
    }

    /// **Story 21.24b: [`GrpcTransport::new_with`] with the pin given as a value** (the command line's is the process-wide one, [`crate::pinned_tls::node_tls`]). With a
    /// pin, the address must be `https://`; without one, `https://` is refused by name as in Story 18.1.
    pub fn new_with_tls(node: &str, allow_plaintext: bool, tls: Option<crate::pinned_tls::PinnedTls>) -> Result<GrpcTransport, TransportError> {
        let NodeAddress { uri, dial, is_tls } = node_address(node, allow_plaintext, tls.as_ref())?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| TransportError::Unreachable(format!("cannot start the transport: {e}")))?;
        Ok(GrpcTransport {
            uri,
            dial,
            deadline: CALL_DEADLINE,
            rt,
            final_depth: None,
            network: agc_constants::Network::MainNet,
            plaintext_ok: allow_plaintext,
            scan_bucket: 0,
            tls: if is_tls { tls } else { None },
            wire: None,
            seen_sync: std::sync::Mutex::new(NodeSync::UNKNOWN),
        })
    }

    /// Whether the user accepted plaintext for this node (`--allow-plaintext`): a second connection to it (a scan) is built under the same decision.
    pub fn plaintext_allowed(&self) -> bool {
        self.plaintext_ok
    }

    /// ⭐ **Story 22.9: the user's `--scan-bucket BLOCKS`** (0: none). The scan a command makes through this transport starts from a block that is a multiple of it, so
    /// the node learns where this wallet stopped only to within that many blocks ([`GrpcChainSource::with_scan_bucket`]).
    pub fn with_scan_bucket(mut self, blocks: u64) -> GrpcTransport {
        self.scan_bucket = blocks;
        self
    }

    /// The `--scan-bucket` this transport carries (0: none).
    pub fn scan_bucket(&self) -> u64 {
        self.scan_bucket
    }

    /// The network whose wire byte the evidence is checked under (the default is MainNet's, as the CLI's `--network` is).
    pub fn with_network(mut self, network: agc_constants::Network) -> GrpcTransport {
        self.network = network;
        self
    }

    /// `host:port`, as the words name this node.
    pub fn node_name(&self) -> String {
        self.uri.split("://").last().unwrap_or(&self.uri).trim_end_matches('/').to_string()
    }

    /// **A transport with no socket: every request's bytes go to `wire`, and its answer's bytes come back** (Story 16.9). It exists so a test can record
    /// what a wallet SENDS and play the node; the encoding and the checks on the answer are the real ones. Not for use outside tests.
    #[doc(hidden)]
    pub fn scripted(wire: ScriptedWire) -> GrpcTransport {
        let rt = tokio::runtime::Builder::new_current_thread().build().expect("a runtime");
        GrpcTransport {
            uri: "scripted".into(),
            dial: String::new(),
            deadline: CALL_DEADLINE,
            rt,
            final_depth: None,
            network: agc_constants::Network::MainNet,
            plaintext_ok: false,
            scan_bucket: 0,
            tls: None,
            wire: Some(wire),
            seen_sync: std::sync::Mutex::new(NodeSync::UNKNOWN),
        }
    }

    /// **A TEST DEPTH, for tests and the local test tools only** (otherwise the needed depth is [`SAFE_DEPTH_FLOOR`]). No command of the shipped wallet calls
    /// it (`tests/trust_words.rs`). Under a test depth shorter than the cap, the depth is counted to the node's tip alone, not also to the wallet's scanned
    /// tip (the local tools confirm with wallets that did not scan that far), and the words call it a "test depth". A payment forgotten at depth 2 and
    /// reorganised away is mined nowhere: never for a person's money.
    #[doc(hidden)]
    pub fn with_final_depth(mut self, depth: u64) -> GrpcTransport {
        self.final_depth = Some(depth);
        self
    }

    /// **A TEST DEADLINE, for tests and the local test tools only** (otherwise [`CALL_DEADLINE`]). No command of the shipped wallet calls it
    /// (`tests/hostile_node.rs`).
    #[doc(hidden)]
    pub fn with_call_deadline(mut self, deadline: Duration) -> GrpcTransport {
        self.deadline = deadline;
        self
    }

    /// **Story 21.20 (D-835, T15): what the node said of its own sync state on the last reply this transport decoded**, on any route (`NodeSync::UNKNOWN` before
    /// the first, and after a reply from an older node that carries neither field). The words say it whenever it is not current ([`crate::words::node_state`]).
    pub fn node_sync(&self) -> NodeSync {
        *self.seen_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Keeps a decoded reply's sync fields: the ONE place they are read off a reply.
    fn note_sync<Resp: SyncCarrier>(&self, reply: Resp) -> Resp {
        *self.seen_sync.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = reply.sync_fields();
        reply
    }

    fn call<Req, Resp>(&self, path: &'static str, body: Req) -> Result<Resp, TransportError>
    where
        Req: prost::Message + Send + Sync + 'static,
        Resp: prost::Message + SyncCarrier + Default + Send + Sync + 'static,
    {
        self.call_unstamped(path, body).map(|reply| self.note_sync(reply))
    }

    pub(crate) fn call_unstamped<Req, Resp>(&self, path: &'static str, body: Req) -> Result<Resp, TransportError>
    where
        Req: prost::Message + Send + Sync + 'static,
        Resp: prost::Message + Default + Send + Sync + 'static,
    {
        if let Some(wire) = &self.wire {
            let answer = wire(path, &prost::Message::encode_to_vec(&body))?;
            return Resp::decode(answer.as_slice()).map_err(|e| TransportError::Protocol(format!("the reply does not decode: {e}")));
        }
        // `block_on` inside another runtime's task panics; say so instead.
        if tokio::runtime::Handle::try_current().is_ok() {
            return Err(TransportError::Unreachable(
                "the transport blocks its thread and cannot be called from inside an async runtime; call it from a plain thread".into(),
            ));
        }
        self.rt.block_on(async {
            // Story 21.6: ONE deadline over the whole exchange. A limit on the endpoint or the request ends at the response headers, and a node that
            // then never sends the body held the wallet for ever.
            tokio::time::timeout(self.deadline, self.exchange(path, body))
                .await
                .unwrap_or_else(|_| Err(TransportError::Unreachable(crate::words::call_deadline_passed(&self.node_name(), self.deadline))))
        })
    }

    /// One request and its whole answer over a new connection. It has no limit of time of its own: [`Self::call`] holds it to the deadline.
    async fn exchange<Req, Resp>(&self, path: &'static str, body: Req) -> Result<Resp, TransportError>
    where
        Req: prost::Message + Send + Sync + 'static,
        Resp: prost::Message + Default + Send + Sync + 'static,
    {
        let channel = match &self.tls {
            None => Endpoint::from_shared(self.dial.clone())
                .map_err(|e| TransportError::Unreachable(e.to_string()))?
                .connect_timeout(CONNECT_TIMEOUT)
                .connect()
                .await
                .map_err(|e| {
                    let note = if self.dial == self.uri { String::new() } else { format!(" ({})", crate::words::LOCALHOST_IS_IPV4) };
                    TransportError::Unreachable(format!("cannot reach {}: {e}{note}", self.uri))
                })?,
            Some(tls) => self.connect_pinned(tls).await?,
        };
        let mut client = Grpc::new(channel).max_decoding_message_size(MAX_ANSWER_BYTES);
        client.ready().await.map_err(|e| TransportError::Unreachable(format!("{}: {e}", self.uri)))?;
        let codec: ProstCodec<Req, Resp> = ProstCodec::default();
        // Read as a stream, and ONE message taken: the library's `unary` reads and drops every further message, so the size limit would hold for each message
        // and not for the answer.
        let mut request = Request::new(body);
        // Story 21.24b: the node's credentials go on a connection that passed the pin check, and on no other (`self.tls` is `Some` only for one).
        if let Some(auth) = self.tls.as_ref().and_then(|t| t.auth()) {
            let mut value = tonic::metadata::AsciiMetadataValue::try_from(auth).map_err(|_| TransportError::Unreachable(crate::words::NODE_AUTH_SHAPE.into()))?;
            value.set_sensitive(true);
            request.metadata_mut().insert("authorization", value);
        }
        let mut answers = client
            .server_streaming(request, tonic::codegen::http::uri::PathAndQuery::from_static(path), codec)
            .await
            .map_err(status_error)?
            .into_inner();
        let answer = answers.message().await.map_err(status_error)?.ok_or_else(|| status_error(tonic::Status::internal("Missing response message.")))?;
        // The end of the answer: its trailers' status is read here too.
        if answers.message().await.map_err(status_error)?.is_some() {
            return Err(TransportError::Protocol(crate::words::SECOND_ANSWER.into()));
        }
        Ok(answer)
    }

    /// **Story 21.24b: the pinned TLS connection.** The wallet makes the TCP and TLS connection itself ([`crate::pinned_tls`]: the certificate's SHA-256 against the
    /// user's pin, no name, no chain, no expiry) and hands tonic the finished stream. A certificate that is not the pinned one fails the handshake here, so no
    /// request has been written; the error says so, with the hash it saw.
    async fn connect_pinned(&self, tls: &crate::pinned_tls::PinnedTls) -> Result<tonic::transport::Channel, TransportError> {
        use tokio::net::TcpStream;
        let why: crate::pinned_tls::Why = Default::default();
        let config = crate::pinned_tls::client_config(tls.pin, why.clone()).map_err(TransportError::Unreachable)?;
        let connector = tokio_rustls::TlsConnector::from(config);
        // tonic is given the plain form of the address; the TLS is the connector's.
        let plain = match self.dial.strip_prefix("https") {
            Some(rest) => format!("http{rest}"),
            None => return Err(TransportError::Unreachable("internal: a pinned address is not https".into())),
        };
        let service = tower::service_fn(move |uri: tonic::transport::Uri| {
            let connector = connector.clone();
            async move {
                let host = unbracketed(uri.host().unwrap_or_default()).to_string();
                // No silent 443: the node's gRPC port is its own, so the address must name it.
                let port = uri.port_u16().ok_or_else(|| std::io::Error::other(HTTPS_NEEDS_PORT))?;
                // The TCP connect AND the handshake share one deadline: a peer that accepts and then stays silent must not hang the wallet.
                let stream = tokio::time::timeout(CONNECT_TIMEOUT, async {
                    let tcp = TcpStream::connect((host.as_str(), port)).await?;
                    tcp.set_nodelay(true).ok();
                    // The name is given to the library only because it asks for one: the pin verifier ignores it.
                    let name = rustls::pki_types::ServerName::try_from(host.clone()).map_err(|e| std::io::Error::other(format!("not a host name or address: {e}")))?;
                    connector.connect(name, tcp).await
                })
                .await
                .map_err(|_| std::io::Error::new(std::io::ErrorKind::TimedOut, "the connection and handshake took too long"))??;
                Ok::<_, std::io::Error>(hyper_util::rt::TokioIo::new(stream))
            }
        });
        let result = Endpoint::from_shared(plain)
            .map_err(|e| TransportError::Unreachable(e.to_string()))?
            .connect_timeout(CONNECT_TIMEOUT)
            .connect_with_connector(service)
            .await;
        result.map_err(|e| {
            let said = why.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
            TransportError::Unreachable(match said {
                Some(words) => format!("cannot trust {}: {words}", self.uri),
                None => format!("cannot reach {} over TLS: {e}", self.uri),
            })
        })
    }

    /// Where the payment with these wire bytes is.
    pub fn status(&self, wire: &[u8]) -> Result<PaymentStatus, TransportError> {
        // A malformed LOCAL file is not the node's verdict (`Rejected` is reserved for that): it is its own error.
        let nullifier = wire_nullifier(wire).ok_or_else(|| TransportError::Malformed(format!("{} bytes cannot be a payment", wire.len())))?;
        decode_status(self.call(STATUS, AgcPaymentStatusRequest { nullifier: nullifier.to_vec(), payment: wire.to_vec(), with_evidence: false })?)
    }

    /// **Story 16.6 (D-803 2c): where the payment is, with the inclusion evidence** the node serves for an included one. The evidence is `None` from a node
    /// that predates it, or that cannot stand behind its kept copy of the block; its SHAPE is checked here ([`decode_evidence`]), its content by
    /// [`crate::evidence::check`].
    pub fn status_with_evidence(&self, wire: &[u8]) -> Result<(PaymentStatus, Option<Evidence>), TransportError> {
        let nullifier = wire_nullifier(wire).ok_or_else(|| TransportError::Malformed(format!("{} bytes cannot be a payment", wire.len())))?;
        let reply: AgcPaymentStatusResponse =
            self.call(STATUS, AgcPaymentStatusRequest { nullifier: nullifier.to_vec(), payment: wire.to_vec(), with_evidence: true })?;
        let evidence = decode_evidence(&reply)?;
        Ok((decode_status(reply)?, evidence))
    }

    /// A city's public counters: what the wallet's `owed` actually did on chain.
    ///
    /// ⭐ **Story 16.9 (DW-522, I-7): the node is never asked for this city.** The wallet reads EVERY page of every city's counters, in order, from page 0 to
    /// the last the node's own `total_cities` says (the request is a page index, a function of the chain), and picks `city` LOCALLY. Every page of one read
    /// must carry the same tip (height and hash), the same total and the same page size; a read whose pages disagree is started again, at most
    /// [`CITY_READ_ATTEMPTS`] times, then it is an error: counters are never stitched across two tips. A city outside the roster is refused here, by
    /// the local pick (`Malformed`), after the whole read. A node without the route (`UNIMPLEMENTED`, `PERMISSION_DENIED`) is `Unreachable`: this wallet
    /// says it cannot read counters and does NOT fall back to the named route.
    pub fn city_counter(&self, city: u32) -> Result<CityCounter, TransportError> {
        let all = self.every_city_counter()?;
        match all.get(city as usize) {
            Some(c) => Ok(*c),
            None => Err(TransportError::Malformed(format!("city {city} is not on the roster ({} cities)", all.len()))),
        }
    }

    /// DW-970: every roster city's counters from ONE paged read (the same checked read [`Self::city_counter`] makes, retried the same way), for a caller that
    /// wants many cities and must not pay a whole read for each.
    pub fn every_city_counter(&self) -> Result<Vec<CityCounter>, TransportError> {
        let mut last = String::new();
        for _ in 0..CITY_READ_ATTEMPTS {
            match self.read_every_city()? {
                Ok(all) => return Ok(all),
                Err(why) => last = why,
            }
        }
        Err(TransportError::Protocol(format!(
            "the node's counter pages disagreed about the tip in every one of {CITY_READ_ATTEMPTS} attempts ({last}): nothing was stitched"
        )))
    }

    /// One whole counter read: `Ok(Ok(all cities))`, or `Ok(Err(why))` when the pages disagree about the chain (the caller may try again), or a transport or
    /// protocol error.
    fn read_every_city(&self) -> Result<Result<Vec<CityCounter>, String>, TransportError> {
        let mut first: Option<CounterPageHead> = None;
        let mut all: Vec<CityCounter> = Vec::new();
        let mut index = 0u32;
        loop {
            let r: AgcCityCountersResponse = self.call(CITY_PAGES, counter_page_request(index))?;
            let head = counter_page_head(index, &r)?;
            match &first {
                Some(f) if *f != head => {
                    return Ok(Err(format!(
                        "page {index} says tip {} at height {} with {} cities, page 0 said {} at height {} with {}",
                        hex_of(&head.tip_hash),
                        head.tip_height,
                        head.total_cities,
                        hex_of(&f.tip_hash),
                        f.tip_height,
                        f.total_cities
                    )));
                },
                _ => {},
            }
            let want = u64::from(head.total_cities).saturating_sub(all.len() as u64).min(u64::from(head.page_size)) as usize;
            if r.cities.len() != want {
                return Err(proto_err(format!("counter page {index} holds {} cities, the roster puts {want} on it", r.cities.len())));
            }
            for c in &r.cities {
                all.push(city_counter_of(c)?);
            }
            let pages = head.total_cities.div_ceil(head.page_size);
            first.get_or_insert(head);
            index += 1;
            if index >= pages {
                if all.len() != head_total(&first) {
                    return Err(proto_err(format!("the counter pages hold {} cities, the node said {}", all.len(), head_total(&first))));
                }
                return Ok(Ok(all));
            }
        }
    }

    /// **Story 10.6: the Foundation's term decision, as a node reports it** (`GetAgcTerm`), with `city`'s own standing when one is asked for. The
    /// answer is CHECKED before it is returned (see [`decode_term`]). A node that predates the route answers `UNIMPLEMENTED` or `PERMISSION_DENIED`,
    /// which is `Unreachable`: the caller says it could not check, and does not pretend the city is fine.
    ///
    /// ⛔ **Story 21.5 (the AGC-17 report's L13): the wallet passes `None`, always**, and finds its own city in the whole answer (`term::notice_for`):
    /// a request that names a city tells the node which city the user holds. `Some` is for the node's own tests of its per-city answer.
    pub fn term(&self, city: Option<u32>) -> Result<TermView, TransportError> {
        let r: AgcTermResponse = self.call(TERM, AgcTermRequest { with_city: city.is_some(), city: city.unwrap_or(0) })?;
        decode_term(city, r)
    }

    /// Story 9.2 (D-131): the public notes of the blocks in `[start, end)` and the node's tip. The answer is CHECKED before anything
    /// is returned: every hash is 32 bytes, the blocks are the asked heights in order with no gap, none is above the node's own tip,
    /// and a node that serves more blocks than were asked for is a protocol error (never silently accepted).
    pub fn public_notes(&self, start: u64, end: u64) -> Result<PublicNotesPage, TransportError> {
        let r: AgcPublicNotesResponse = self.call(PUBLIC_NOTES, AgcPublicNotesRequest { start_height: start, end_height: end })?;
        decode_public_notes(start, end, r)
    }

    /// Story 9.5 (D-131), pass 1: the view tag (and a first payment's trailer) of every encrypted output of the blocks in `[start, end)`, and each block's
    /// nullifiers. ⭐ Story 24.7a (D-910): ONE PAGE, under [`MAX_PASS_ONE_PAGE_BYTES`], that may end inside a block; `cursor` (the previous page's
    /// `next_cursor`) says where inside `start`'s block to go on. CHECKED before anything is returned (see [`decode_encrypted_outputs`]).
    pub fn encrypted_outputs(&self, start: u64, end: u64, cursor: Option<PassOneCursor>) -> Result<EncryptedPage, TransportError> {
        let r: AgcEncryptedOutputsResponse = self.call(
            ENCRYPTED_OUTPUTS,
            AgcEncryptedOutputsRequest {
                start_height: start,
                end_height: end,
                cursor: cursor.map(|c| AgcPassOneCursorMsg { height: c.height, payment_index: c.payment_index }),
            },
        )?;
        decode_encrypted_outputs(start, end, cursor, r)
    }

    /// Story 9.5 (D-131), pass 2: the commitment and ciphertext of the outputs at `positions` of block `height`, in the order asked.
    pub fn ciphertexts(&self, height: u64, positions: &[u32]) -> Result<CiphertextPage, TransportError> {
        let r: AgcCiphertextsResponse = self.call(CIPHERTEXTS, AgcCiphertextsRequest { height, positions: positions.to_vec() })?;
        decode_ciphertexts(height, positions, r)
    }

    /// **Story 21.18: the headers of the blocks in `[start, end)`**, in the stripped form. The request names a range and nothing of this wallet's.
    pub fn header_range(&self, start: u64, end: u64) -> Result<HeaderPage, HeaderRefusal> {
        let r: AgcHeaderRangeResponse = self.call(HEADER_RANGE, AgcHeaderRangeRequest { start_height: start, end_height: end }).map_err(header_refusal)?;
        decode_header_range(start, end, r).map_err(HeaderRefusal::Failed)
    }

    /// The whole blocks in `[start, end)` (`GetAgcBlockRange`), for `check-blocks`. A node refuses this read as it refuses a header range, so the refusals are the
    /// same type. Nothing in the answer is checked here: `blocks.rs` checks the bytes.
    pub fn block_range(&self, start: u64, end: u64) -> Result<AgcRangeResponse, HeaderRefusal> {
        self.call_unstamped(BLOCK_RANGE, AgcRangeRequest { start_height: start, end_height: end }).map_err(header_refusal)
    }

    /// ⭐ **Story 21.31 (D-915): the founder checkpoint the node holds** (`GetAgcFounderCheckpoint`, an empty request, asked once a `scan` or `rescan`). Nothing of it is
    /// believed here: `founder::take_served` checks it against the key compiled into this wallet. A node that does not offer the route serves none.
    pub fn founder_checkpoint(&self) -> crate::founder::Served {
        use crate::founder::Served;
        match self.call_unstamped::<_, GetAgcFounderCheckpointResponse>(FOUNDER_CHECKPOINT, GetAgcFounderCheckpointRequest {}) {
            Ok(r) => Served::Answer { checkpoint: r.checkpoint, retired: r.retired },
            Err(e) => match header_refusal(e) {
                HeaderRefusal::NotOffered => Served::NotOffered,
                HeaderRefusal::Pruned(_) => Served::Failed("the node refused the read".into()),
                HeaderRefusal::Failed(TransportError::Rejected(m) | TransportError::Unreachable(m) | TransportError::Malformed(m) | TransportError::Protocol(m)) => {
                    Served::Failed(m)
                },
            },
        }
    }

    /// **Story 21.23: the node's own identity key** (`Identify`: it is the node's word about itself, and it catches a misconfiguration only: a proxy relays
    /// it, and one operator can run two keys). The request is empty, so it names nothing of this wallet.
    pub fn identify(&self) -> Result<Vec<u8>, TransportError> {
        crate::twonodes::identify(self)
    }

    /// What to do with a status (DW-271): wait unless the payment is deep enough to forget AND the node said whose it is.
    fn verdict(&self, status: &PaymentStatus) -> Inclusion {
        if !self.is_final(status) {
            return Inclusion::NotYet;
        }
        match status.spent_by {
            SpentBy::This => Inclusion::Included,
            SpentBy::Other => Inclusion::Superseded,
            // Deep, but not known to be ours: forgetting it could lose a payment, claiming it could be a lie.
            SpentBy::NotAsked | SpentBy::Unknown => Inclusion::NotYet,
        }
    }

    /// How deep a payment must be: [`SAFE_DEPTH_FLOOR`], or a test's own depth. Nothing a node says is in it (Story 21.4).
    fn needed_depth(&self) -> u64 {
        self.final_depth.unwrap_or(SAFE_DEPTH_FLOOR)
    }

    /// `true` once `status` says, by the NODE's own tip, that the payment is deep enough to forget (see the module comment).
    fn is_final(&self, status: &PaymentStatus) -> bool {
        let PaymentState::Included { height } = status.state else { return false };
        status.tip_height.checked_sub(height).is_some_and(|below| below >= self.needed_depth())
    }
}

/// Story 16.9: the request for counter page `index`. A pure function of the index: it has no city, no key and no wallet state in it.
fn counter_page_request(index: u32) -> AgcCityCountersRequest {
    AgcCityCountersRequest { page: index }
}

/// What every page of one counter read must agree on.
#[derive(Clone, PartialEq, Eq)]
struct CounterPageHead {
    tip_height: u64,
    tip_hash: Field,
    total_cities: u32,
    page_size: u32,
}

fn head_total(h: &Option<CounterPageHead>) -> usize {
    h.as_ref().map_or(0, |h| h.total_cities as usize)
}

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A counter page's own checks (not the cross-page tip check): the page asked for, a 32-byte tip hash, and a roster size and page size inside the bounds
/// this wallet believes, so a hostile node cannot make the reader loop or allocate without limit.
fn counter_page_head(index: u32, r: &AgcCityCountersResponse) -> Result<CounterPageHead, TransportError> {
    if r.page != index {
        return Err(proto_err(format!("the node sent counter page {} where page {index} was asked for", r.page)));
    }
    if r.page_size == 0 || r.page_size > MAX_CITY_PAGE_SIZE {
        return Err(proto_err(format!("the node says a counter page holds {} cities, outside 1..={MAX_CITY_PAGE_SIZE}", r.page_size)));
    }
    if r.total_cities == 0 || r.total_cities > MAX_CITIES {
        return Err(proto_err(format!("the node says the roster has {} cities", r.total_cities)));
    }
    if r.total_cities.div_ceil(r.page_size) > MAX_CITY_PAGES {
        return Err(proto_err(format!("{} cities in pages of {} is more than the {MAX_CITY_PAGES} pages this wallet reads", r.total_cities, r.page_size)));
    }
    Ok(CounterPageHead { tip_height: r.tip_height, tip_hash: field32("a tip hash", &r.tip_hash)?, total_cities: r.total_cities, page_size: r.page_size })
}

/// One counter entry, checked: every figure a decimal number; the cap figures come together or not at all (an empty `epoch_cap` is a node that predates
/// Story 11.3).
fn city_counter_of(r: &AgcCityCounterResponse) -> Result<CityCounter, TransportError> {
    let parse = |what: &str, s: &str| {
        s.parse::<u128>().map_err(|_| TransportError::Protocol(format!("the node sent {what} {s:?}, which is not a number")))
    };
    let cap = if r.epoch_cap.is_empty() {
        None
    } else {
        Some(CityCap {
            epoch_cap: parse("epoch_cap", &r.epoch_cap)?,
            claimed_in_epoch: parse("claimed_in_epoch", &r.claimed_in_epoch)?,
            cap_epoch: r.cap_open.then_some(r.cap_epoch),
            available: parse("available", &r.available)?,
        })
    };
    Ok(CityCounter { demurrage_in: parse("demurrage_in", &r.demurrage_in)?, outflow: parse("outflow", &r.outflow)?, cap })
}

/// **Story 16.6 (D-803 2b): the plaintext rule.** A node address is accepted when it is LITERALLY loopback (`127.0.0.0/8`, `::1`, or the name `localhost`,
/// which [`dial_address`] connects to as `127.0.0.1`: so for no address judged loopback is a name resolved, and no resolver's answer decides what is
/// loopback or where such a connection goes) or when the user passed `--allow-plaintext`. The host judged is the URI's own host, the one connected to: a
/// user part (`127.0.0.1@evil`) is no part of it. Anything else, including an explicit
/// `http://` to a non-loopback host, is refused with [`crate::words::PLAINTEXT_REFUSAL`]. ⛔ Story 18.1 (EA-4, DR-18): this build has no TLS, so every scheme
/// but `http` (`https`, `ftp`, any case) is refused BY NAME before any connection, even with `--allow-plaintext`: a user who types `https://` must not believe
/// the wallet is encrypting.
pub fn check_plaintext(uri: &tonic::transport::Uri, allow_plaintext: bool) -> Result<(), TransportError> {
    check_node_address(uri, allow_plaintext, None).map(|_| ())
}

/// **Story 21.24b: [`check_plaintext`] with the user's pin.** Returns whether the connection is TLS. `https` is accepted ONLY with a pin (`tls` is `Some`), and then
/// it needs no `--allow-plaintext` (the pin replaces the plaintext rule and the name check); without a pin it is refused by name, as before. With a pin, an
/// `http` address is refused with its own message (a pin is for a certificate, and `http` has none). Every other scheme is refused by name either way.
pub fn check_node_address(uri: &tonic::transport::Uri, allow_plaintext: bool, tls: Option<&crate::pinned_tls::PinnedTls>) -> Result<bool, TransportError> {
    let scheme = uri.scheme_str().unwrap_or("http");
    let is_https = scheme.eq_ignore_ascii_case("https");
    let is_http = scheme.eq_ignore_ascii_case("http");
    if !is_http && !(is_https && tls.is_some()) {
        return Err(TransportError::Unreachable(crate::words::scheme_refusal(scheme)));
    }
    if is_http && tls.is_some() {
        return Err(TransportError::Unreachable(crate::words::pin_with_http(&uri.to_string())));
    }
    // Story 21.6: before the host is judged (and with the flag too), the host must be all there is before the port.
    if let Some(authority) = uri.authority() {
        let host_and_port = authority.as_str().rsplit('@').next().unwrap_or_default();
        if !only_a_port_follows(host_and_port, authority.host()) {
            return Err(TransportError::Unreachable(crate::words::not_host_and_port(host_and_port)));
        }
    }
    if is_https {
        return Ok(true);
    }
    if allow_plaintext {
        return Ok(false);
    }
    match uri.host() {
        Some(host) if is_loopback_host(host) => Ok(false),
        Some(host) => Err(TransportError::Unreachable(format!("{host}: {}", crate::words::PLAINTEXT_REFUSAL))),
        None => Err(TransportError::Unreachable(format!("no host in the node address: {}", crate::words::PLAINTEXT_REFUSAL))),
    }
}

/// Whether two node addresses name the same endpoint (scheme, case and a trailing slash ignored): the one sameness the wallet can see.
pub fn same_address(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().trim_end_matches('/').to_ascii_lowercase().replace("http://", "");
    norm(a) == norm(b)
}

/// **Story 21.6: whether `host_and_port` is `host`, then nothing or `:PORT`.** The `http` library accepts text between a bracketed host and its port
/// (`[localhost].evil:1`) and reports the bracket alone as the host: the host judged would not be the host dialled ([`dial_address`] would have written
/// `127.0.0.1.evil`, a name anybody may own).
fn only_a_port_follows(host_and_port: &str, host: &str) -> bool {
    host_and_port.strip_prefix(host).is_some_and(|rest| rest.is_empty() || rest.strip_prefix(':').is_some_and(|port| port.parse::<u16>().is_ok()))
}

/// **Story 21.6: `uri` without its user part.** A user part is no part of the host: it is neither sent to the node nor part of
/// [`GrpcTransport::node_name`] (`127.0.0.1@evil` would read as loopback), and the wallet sends no credentials. (The command line's own sentences name the
/// node as the user typed it.)
fn without_user_part(uri: String, parsed: &tonic::transport::Uri) -> String {
    let Some((_, host_and_port)) = parsed.authority().and_then(|a| a.as_str().rsplit_once('@')) else { return uri };
    let scheme = parsed.scheme_str().unwrap_or("http");
    let path = parsed.path_and_query().map_or("", |p| p.as_str());
    format!("{scheme}://{host_and_port}{path}")
}

/// **Story 21.6: where a connection to `uri` is really made.** The user's own address, except that the host `localhost` (any case) is written as the
/// literal [`LOCALHOST_LITERAL`], so the system never resolves it: the node binds IPv4, and a resolver that answered `::1` would hand the wallet to whoever
/// bound that port.
fn dial_address(uri: &str, parsed: &tonic::transport::Uri) -> String {
    let (Some(host), Some(authority)) = (parsed.host(), parsed.authority()) else { return uri.to_string() };
    if !unbracketed(host).eq_ignore_ascii_case("localhost") {
        return uri.to_string();
    }
    // The authority is `[user@]host[:port]`: keep exactly what follows the host.
    let host_and_port = authority.as_str().rsplit('@').next().unwrap_or_default();
    let port = host_and_port.strip_prefix(host).unwrap_or_default();
    let scheme = parsed.scheme_str().unwrap_or("http");
    let path = parsed.path_and_query().map_or("", |p| p.as_str());
    format!("{scheme}://{LOCALHOST_LITERAL}{port}{path}")
}

fn unbracketed(host: &str) -> &str {
    host.trim_start_matches('[').trim_end_matches(']')
}

/// Literal loopback: `localhost` (any case), a `127.x.x.x` address, or `::1` (bracketed or not). Nothing else.
pub fn is_loopback_host(host: &str) -> bool {
    let h = unbracketed(host);
    if h.eq_ignore_ascii_case("localhost") {
        return true;
    }
    match h.parse::<std::net::IpAddr>() {
        Ok(std::net::IpAddr::V4(v4)) => v4.octets()[0] == 127,
        Ok(std::net::IpAddr::V6(v6)) => v6 == std::net::Ipv6Addr::LOCALHOST,
        Err(_) => false,
    }
}

/// The evidence of a status reply, SHAPE-checked: `None` when the node sent none (no block hash and no header); an error when it sent a part without
/// the rest or something no honest node sends. Content is [`crate::evidence::check`]'s.
fn decode_evidence(r: &AgcPaymentStatusResponse) -> Result<Option<Evidence>, TransportError> {
    if r.block_hash.is_empty() && r.header.is_empty() {
        let stray = !(r.payment_ids.is_empty() && r.two_input_ids.is_empty() && r.coinbase.is_empty() && r.list_roots.is_empty());
        return if stray { Err(proto_err("the node sent parts of an evidence without a block hash or a header".into())) } else { Ok(None) };
    }
    let listed = match r.position_list {
        0 => Listed::OneInput,
        1 => Listed::TwoInput,
        2 => Listed::NotInBlock,
        other => return Err(proto_err(format!("the node sent an evidence list this wallet does not know ({other})"))),
    };
    if r.header.len() > evidence::MAX_HEADER_BYTES {
        return Err(proto_err(format!("the node's evidence header is {} bytes, over the {} this wallet reads", r.header.len(), evidence::MAX_HEADER_BYTES)));
    }
    Ok(Some(Evidence {
        block_hash: field32("an evidence block hash", &r.block_hash)?,
        header: r.header.clone(),
        payment_ids: r.payment_ids.clone(),
        two_input_ids: r.two_input_ids.clone(),
        coinbase: r.coinbase.clone(),
        list_roots: r.list_roots.clone(),
        position: r.position,
        listed,
    }))
}

/// A node's status answer, checked. An unknown state, or an inclusion the node's own tip contradicts (height 0, or above the tip),
/// is [`TransportError::Protocol`]: never read as `Included`, so a self-contradicting node cannot make `confirm` forget a payment.
fn decode_status(r: AgcPaymentStatusResponse) -> Result<PaymentStatus, TransportError> {
    let state = match r.state {
        0 => PaymentState::Unknown,
        1 => PaymentState::Pending,
        2 => PaymentState::Included { height: r.included_height },
        other => return Err(TransportError::Protocol(format!("the node sent a payment state this wallet does not know ({other})"))),
    };
    if let PaymentState::Included { height } = state {
        if height == 0 || height > r.tip_height {
            return Err(TransportError::Protocol(format!(
                "the node says the payment is included at height {height} with its tip at {}: inconsistent",
                r.tip_height
            )));
        }
    }
    // An `spent_by` this wallet does not know is a node speaking a newer protocol: never read as `This`.
    let spent_by = match r.spent_by {
        0 => SpentBy::NotAsked,
        1 => SpentBy::This,
        2 => SpentBy::Other,
        3 => SpentBy::Unknown,
        other => return Err(TransportError::Protocol(format!("the node sent a spent-by this wallet does not know ({other})"))),
    };
    // Story 16.22: a `pending_is` this wallet does not know is a node speaking a newer protocol: never read as `This` ("seen").
    let (pending_is, conflict_seen) = if state == PaymentState::Pending {
        let is = match r.pending_is {
            0 => PendingIs::NotAsked,
            1 => PendingIs::This,
            2 => PendingIs::Other,
            other => return Err(TransportError::Protocol(format!("the node sent a pending-is this wallet does not know ({other})"))),
        };
        (is, r.conflict_seen)
    } else {
        (PendingIs::NotAsked, false)
    };
    Ok(PaymentStatus { state, tip_height: r.tip_height, safe_depth: r.safe_depth, spent_by, pending_is, conflict_seen, sync: NodeSync::from_wire(r.synced, r.tip_age_secs) })
}

fn field32(what: &str, b: &[u8]) -> Result<Field, TransportError> {
    <Field>::try_from(b).map_err(|_| TransportError::Protocol(format!("the node sent {what} of {} bytes, not 32", b.len())))
}

/// Decodes the protobuf bytes of a `GetAgcTerm` answer through this crate's own declared messages and checks them like [`GrpcTransport::term`]. Public so
/// a test beside the node's own types can encode an answer with THEM and prove the two agree by wire format (guarding hand-copied tag numbers).
pub fn decode_term_bytes(asked: Option<u32>, bytes: &[u8]) -> Result<TermView, TransportError> {
    use prost::Message;
    let r = AgcTermResponse::decode(bytes).map_err(|e| TransportError::Protocol(format!("the node's term answer does not decode: {e}")))?;
    decode_term(asked, r)
}

/// A node's term answer, checked: the notice arithmetic is consistent, a city is answered only when asked and is the one asked, a removal list is
/// within bounds, and every number parses. Anything else is a `Protocol` error, never a guess.
fn decode_term(asked: Option<u32>, r: AgcTermResponse) -> Result<TermView, TransportError> {
    use crate::term::{CityTerm, NamedRemoval};
    let bad = |why: String| Err(TransportError::Protocol(why));
    if r.next_boundary.checked_sub(u64::from(r.tip_epoch)) != Some(r.epochs_to_boundary) || r.epochs_to_boundary == 0 {
        return bad(format!(
            "the node says the next boundary is epoch {} and {} epochs away from epoch {}",
            r.next_boundary, r.epochs_to_boundary, r.tip_epoch
        ));
    }
    if r.named_for_removal.len() > MAX_NAMED || r.removed.len() > MAX_NAMED * 8 {
        return bad(format!("the node named {} cities for removal and {} removed, more than a decision can hold", r.named_for_removal.len(), r.removed.len()));
    }
    if r.has_seal != r.seal.is_some() || (!r.has_seal && !r.named_for_removal.is_empty()) {
        return bad("the node's seal flag and its seal disagree".into());
    }
    if let Some(s) = &r.seal {
        if s.chunks_received > s.chunk_count {
            return bad(format!("the node says {} chunks landed of {} sealed", s.chunks_received, s.chunk_count));
        }
    }
    // A city is named once and removed once: a list with a repeat is a broken node, not two facts.
    let mut seen = std::collections::BTreeSet::new();
    if !r.named_for_removal.iter().all(|n| seen.insert(n.city)) {
        return bad("the node named a city for removal twice".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    if !r.removed.iter().all(|n| seen.insert(n.city)) {
        return bad("the node listed a city as removed twice".into());
    }
    // A removal lands at a term boundary, never at epoch 0. The per-city answer's flag and epoch were checked against each other; the list the wallet
    // now reads instead (Story 21.5) is held to the same.
    if r.removed.iter().any(|c| c.removed_epoch == 0) {
        return bad("the node listed a city as removed at epoch 0".into());
    }
    let mut named = Vec::with_capacity(r.named_for_removal.len());
    for n in &r.named_for_removal {
        let code = u16::try_from(n.reason_code).map_err(|_| TransportError::Protocol(format!("a reason code {} is not 16 bits", n.reason_code)))?;
        named.push(NamedRemoval { city: n.city, reason_code: code, reason: crate::words::inert(&String::from_utf8_lossy(&n.reason_text)) });
    }
    let city = match (asked, r.has_city, r.city) {
        (None, false, None) => None,
        (Some(a), true, Some(c)) if c.city == a => {
            let annual_rate = c
                .annual_rate
                .parse::<u128>()
                .map_err(|_| TransportError::Protocol(format!("the node sent a rate {:?}, which is not a number", c.annual_rate)))?;
            if c.removed != (c.removed_epoch != 0) {
                return bad("the node's removed flag and removed epoch disagree".into());
            }
            if c.named_for_removal != r.named_for_removal.iter().any(|n| n.city == c.city) {
                return bad("the node's named-for-removal flag and its named list disagree".into());
            }
            Some(CityTerm { city: c.city, annual_rate, removed_epoch: c.removed.then_some(c.removed_epoch), named_for_removal: c.named_for_removal })
        },
        _ => return bad("the node answered for a city that was not asked about, or did not answer for the one that was".into()),
    };
    Ok(TermView {
        tip_height: r.tip_height,
        tip_epoch: r.tip_epoch,
        term: r.term,
        next_boundary: r.next_boundary,
        epochs_to_boundary: r.epochs_to_boundary,
        sealed: r.has_seal,
        complete: r.seal.as_ref().is_some_and(|s| s.complete && s.chunks_received == s.chunk_count),
        named_for_removal: named,
        removed: r.removed.into_iter().map(|c| (c.city, c.removed_epoch)).collect(),
        city,
    })
}

/// A node's public-note answer, checked (see [`GrpcTransport::public_notes`]).
fn decode_public_notes(start: u64, end: u64, r: AgcPublicNotesResponse) -> Result<PublicNotesPage, TransportError> {
    let tip = Tip { height: r.tip_height, hash: field32("a tip hash", &r.tip_hash)? };
    let tip_note_root = if r.tip_note_root.is_empty() { None } else { Some(field32("a note root", &r.tip_note_root)?) };
    if r.max_range == 0 {
        return Err(TransportError::Protocol("the node says it serves ranges of 0 blocks".into()));
    }
    if r.blocks.len() as u64 > end.saturating_sub(start) {
        return Err(TransportError::Protocol(format!(
            "the node sent {} blocks for a range of {}",
            r.blocks.len(),
            end.saturating_sub(start)
        )));
    }
    let mut blocks = Vec::with_capacity(r.blocks.len());
    for (i, b) in r.blocks.into_iter().enumerate() {
        let want = start
            .checked_add(i as u64)
            .ok_or_else(|| TransportError::Protocol("the node's block heights run past the last height".into()))?;
        if b.height != want {
            return Err(TransportError::Protocol(format!("the node sent block {} where block {want} was due", b.height)));
        }
        if b.height > tip.height {
            return Err(TransportError::Protocol(format!("the node sent block {} above its own tip {}", b.height, tip.height)));
        }
        let meta = BlockMeta {
            height: b.height,
            hash: field32("a block hash", &b.hash)?,
            prev_hash: field32("a parent hash", &b.prev_hash)?,
            epoch: b.epoch,
            first_index: b.first_index,
            output_count: b.output_count,
        };
        if let Some(prev) = blocks.last() {
            let prev: &PublicBlock = prev;
            if b.height > 0 && meta.prev_hash != prev.meta.hash {
                return Err(TransportError::Protocol(format!("block {} does not name block {} as its parent", b.height, prev.meta.height)));
            }
            if block_end(prev.meta.height, prev.meta.first_index, prev.meta.output_count) != Some(meta.first_index) {
                return Err(TransportError::Protocol(format!("block {} does not start where block {} ends", b.height, prev.meta.height)));
            }
        }
        if meta.output_count > MAX_BLOCK_LEAVES {
            return Err(TransportError::Protocol(format!("the node says block {} has {} leaves", b.height, meta.output_count)));
        }
        let mut notes = Vec::with_capacity(b.notes.len());
        for n in b.notes {
            notes.push(PublicNote {
                leaf_index: n.leaf_index,
                pk: field32("a note key", &n.pk)?,
                amount: n.amount,
                r: field32("a note r", &n.r)?,
                stamp: n.stamp,
                commitment: field32("a commitment", &n.commitment)?,
            });
        }
        blocks.push(PublicBlock { meta, notes });
    }
    Ok(PublicNotesPage { tip, tip_note_root, max_range: r.max_range, blocks })
}

fn proto_err(m: String) -> TransportError {
    TransportError::Protocol(m)
}

/// ⭐ **Story 21.19, THE COUNT RULE.** A payment appends two encrypted outputs and publishes one nullifier or two, so a block lists at most one nullifier per
/// encrypted output and at least one per two. NONE at all is what a node from before the field sends: it is let through here and refused, by its own name, where a
/// block that has payments is read (`GrpcChainSource::block_nullifiers`). ⭐ Story 24.7a (D-910): run on a COMPLETE block only (on a page that is a whole block, or
/// on the block put together from its pages), never on a page of one.
fn check_nullifier_count(height: u64, outputs: usize, listed: usize) -> Result<(), TransportError> {
    // ⭐ Story 22.10: the byte cap bounds both lists, on the whole block as on a page of it.
    check_block_bounds(height, outputs, listed)?;
    if listed > outputs || (listed > 0 && listed < outputs.div_ceil(2)) {
        return Err(proto_err(format!(
            "block {height}: the node lists {listed} nullifiers for {outputs} encrypted outputs; a payment has two outputs and one or two nullifiers",
        )));
    }
    Ok(())
}

/// ⭐ **Story 22.10 (finding L15): the byte cap's bound on what a block lists** ([`max_encrypted_outputs`], [`max_nullifiers`]), run on every page and on a block put
/// together from its pages, before anything is stored and before any ciphertext is asked for.
fn check_block_bounds(height: u64, outputs: usize, nullifiers: usize) -> Result<(), TransportError> {
    if outputs > max_encrypted_outputs() {
        return Err(proto_err(format!(
            "block {height}: the node lists {outputs} encrypted outputs, more than the {} a block's byte cap allows",
            max_encrypted_outputs()
        )));
    }
    if nullifiers > max_nullifiers() {
        return Err(proto_err(format!("block {height}: the node lists {nullifiers} nullifiers, more than the {} a block's byte cap allows", max_nullifiers())));
    }
    Ok(())
}

/// A node's pass-1 PAGE, checked: no more than [`MAX_PASS_ONE_PAGE_BYTES`] encoded bytes (Story 24.7a, D-910); the blocks are the heights asked from `start`, in
/// order and with no gap, none above the node's own tip; every hash is 32 bytes; the offsets are strictly increasing and inside the block; consecutive blocks'
/// leaf spans are contiguous; (Story 21.19) every nullifier is 32 bytes; and the page ends where it says it does. ⭐ **D-910, the cursor:** the first block of a
/// page that answers a `cursor` is the continuation of the block it names (at least one payment); the last block is partial exactly when `next_cursor` is
/// set, and then the cursor is the payment after the last this page served (none skipped, none repeated, and it ADVANCES); a partial page holds a whole number
/// of payments (two outputs each). The count of nullifiers is checked only for a block this page holds whole. A node that breaks any of it is a protocol error,
/// never believed.
fn decode_encrypted_outputs(start: u64, end: u64, cursor: Option<PassOneCursor>, r: AgcEncryptedOutputsResponse) -> Result<EncryptedPage, TransportError> {
    let tip = Tip { height: r.tip_height, hash: field32("a tip hash", &r.tip_hash)? };
    if r.max_range == 0 {
        return Err(proto_err("the node says it serves encrypted outputs in ranges of 0 blocks".into()));
    }
    let size = prost::Message::encoded_len(&r);
    if size > MAX_PASS_ONE_PAGE_BYTES {
        return Err(proto_err(format!("the node sent a pass-1 answer of {size} bytes, over the {MAX_PASS_ONE_PAGE_BYTES} an answer holds")));
    }
    if r.blocks.len() as u64 > end.saturating_sub(start) {
        return Err(proto_err(format!("the node sent {} blocks for a range of {}", r.blocks.len(), end.saturating_sub(start))));
    }
    if cursor.is_some() && r.blocks.is_empty() {
        return Err(proto_err("the node sent no payment where it was asked to go on from a cursor".into()));
    }
    let count = r.blocks.len();
    let partial_tail = r.next_cursor.is_some();
    let mut blocks: Vec<EncryptedBlock> = Vec::with_capacity(count);
    for (i, b) in r.blocks.into_iter().enumerate() {
        let want = start.checked_add(i as u64).ok_or_else(|| proto_err("the node's block heights run past the last height".into()))?;
        if b.height != want {
            return Err(proto_err(format!("the node sent block {} where block {want} was due", b.height)));
        }
        if b.height > tip.height {
            return Err(proto_err(format!("the node sent block {} above its own tip {}", b.height, tip.height)));
        }
        if b.output_count > MAX_BLOCK_LEAVES {
            return Err(proto_err(format!("the node says block {} has {} leaves", b.height, b.output_count)));
        }
        if let Some(prev) = blocks.last() {
            if block_end(prev.height, prev.first_index, prev.output_count) != Some(b.first_index) {
                return Err(proto_err(format!("block {} does not start where block {} ends", b.height, prev.height)));
            }
        }
        // ⭐ Story 22.10: before anything of the block is built or kept.
        check_block_bounds(b.height, b.outputs.len(), b.nullifiers.len())?;
        let mut outputs = Vec::with_capacity(b.outputs.len());
        let mut last: Option<u32> = None;
        for o in b.outputs {
            if o.offset >= b.output_count || last.is_some_and(|l| o.offset <= l) {
                return Err(proto_err(format!("block {}: an output at offset {} is out of place", b.height, o.offset)));
            }
            last = Some(o.offset);
            let trailer = match o.trailer.len() {
                0 => None,
                crate::pair::TRAILER_LEN => Some(Box::new(<[u8; crate::pair::TRAILER_LEN]>::try_from(o.trailer.as_slice()).expect("800 bytes"))),
                n => return Err(proto_err(format!("the node sent a handshake trailer of {n} bytes, not {}", crate::pair::TRAILER_LEN))),
            };
            outputs.push(EncryptedOutput { offset: o.offset, tag: o.tag.to_be_bytes(), trailer });
        }
        let continuing = i == 0 && cursor.is_some();
        let partial = partial_tail && i + 1 == count;
        if continuing || partial {
            // A page of a block is whole payments: two outputs each (the cursor counts payments), and a continuation holds at least one.
            if outputs.len() % 2 != 0 {
                return Err(proto_err(format!("block {}: a page holds {} encrypted outputs, an odd count: every payment appends exactly two leaves", b.height, outputs.len())));
            }
            if continuing && outputs.is_empty() {
                return Err(proto_err(format!("block {}: the node sent no payment where it was asked to go on from a cursor", b.height)));
            }
        } else {
            check_nullifier_count(b.height, outputs.len(), b.nullifiers.len())?;
        }
        let nullifiers = b.nullifiers.iter().map(|n| field32("a nullifier", n)).collect::<Result<Vec<_>, _>>()?;
        blocks.push(EncryptedBlock {
            height: b.height,
            hash: field32("a block hash", &b.hash)?,
            first_index: b.first_index,
            output_count: b.output_count,
            outputs,
            nullifiers,
        });
    }
    let next_cursor = match r.next_cursor {
        Some(nc) => {
            let last = blocks.last().ok_or_else(|| proto_err("the node gave a cursor and no block it stopped in".into()))?;
            // Where the last block's payments of THIS page begin: the cursor's, if it is the block the cursor named; else its first.
            let from = if blocks.len() == 1 { cursor.map_or(0, |c| c.payment_index) } else { 0 };
            let served = (last.outputs.len() / 2) as u32;
            if served == 0 {
                return Err(proto_err(format!("block {}: the node stopped in it without serving a payment: the read cannot advance", last.height)));
            }
            let at = from.checked_add(served);
            if nc.height != last.height || r.next_height != last.height || Some(nc.payment_index) != at {
                return Err(proto_err(format!(
                    "the node's cursor (block {}, payment {}) is not where its page ends (block {}, payment {}): a payment was skipped or repeated",
                    nc.height,
                    nc.payment_index,
                    last.height,
                    from.saturating_add(served)
                )));
            }
            Some(PassOneCursor { height: nc.height, payment_index: nc.payment_index })
        },
        None => {
            if start.checked_add(blocks.len() as u64) != Some(r.next_height) {
                return Err(proto_err(format!(
                    "the node says the next height is {} after {} blocks from {start}",
                    r.next_height,
                    blocks.len()
                )));
            }
            None
        },
    };
    Ok(EncryptedPage { tip, max_range: r.max_range, blocks, next_height: r.next_height, next_cursor })
}

/// A node's pass-2 answer, checked: the block asked for, one entry per position in the order asked, a 32-byte commitment and a
/// ciphertext of exactly [`CT_LEN`] bytes each.
fn decode_ciphertexts(height: u64, positions: &[u32], r: AgcCiphertextsResponse) -> Result<CiphertextPage, TransportError> {
    if r.height != height {
        return Err(proto_err(format!("the node sent block {} where block {height} was asked for", r.height)));
    }
    if r.max_positions == 0 {
        return Err(proto_err("the node says it serves 0 positions at a time".into()));
    }
    if r.outputs.len() != positions.len() {
        return Err(proto_err(format!("asked for {} outputs, the node sent {}", positions.len(), r.outputs.len())));
    }
    let mut outputs = Vec::with_capacity(positions.len());
    for (&p, o) in positions.iter().zip(r.outputs) {
        if o.offset != p {
            return Err(proto_err(format!("the node sent position {} where {p} was asked for", o.offset)));
        }
        let ciphertext: [u8; CT_LEN] = o
            .ciphertext
            .as_slice()
            .try_into()
            .map_err(|_| proto_err(format!("the node sent a ciphertext of {} bytes, not {CT_LEN}", o.ciphertext.len())))?;
        outputs.push(FullOutput { commitment: field32("a commitment", &o.commitment)?, ciphertext });
    }
    Ok(CiphertextPage { hash: field32("a block hash", &r.hash)?, max_positions: r.max_positions, outputs })
}

/// Story 16.13: thin entry points for the fuzzers (`fuzz/`), compiled ONLY with the `fuzzing` cargo feature (off by default and in every release profile).
/// Each decodes raw bytes into the private response message with prost, exactly as the transport does, and calls the private reader a node's reply goes
/// through. Nothing here changes an existing function; the results are the readers' own, dropped to `()` so no private type leaks.
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzz_entry {
    use super::*;
    use prost::Message;

    fn undecodable(e: prost::DecodeError) -> TransportError {
        TransportError::Protocol(format!("the reply does not decode: {e}"))
    }

    pub fn status(bytes: &[u8]) -> Result<(), TransportError> {
        let reply = AgcPaymentStatusResponse::decode(bytes).map_err(undecodable)?;
        // Story 16.6: the evidence a status reply carries is read by the same entry, shape-checked and then content-checked as the transport does.
        if let Some(e) = decode_evidence(&reply)? {
            let _ = evidence::check(&e, &[0u8; crate::pair_pay::WIRE_LEN], evidence::network_byte(agc_constants::Network::LocalNet));
        }
        decode_status(reply).map(|_| ())
    }

    pub fn public_notes(start: u64, end: u64, bytes: &[u8]) -> Result<(), TransportError> {
        decode_public_notes(start, end, AgcPublicNotesResponse::decode(bytes).map_err(undecodable)?).map(|_| ())
    }

    pub fn encrypted_outputs(start: u64, end: u64, bytes: &[u8]) -> Result<(), TransportError> {
        decode_encrypted_outputs(start, end, None, AgcEncryptedOutputsResponse::decode(bytes).map_err(undecodable)?).map(|_| ())
    }

    pub fn ciphertexts(height: u64, positions: &[u32], bytes: &[u8]) -> Result<(), TransportError> {
        decode_ciphertexts(height, positions, AgcCiphertextsResponse::decode(bytes).map_err(undecodable)?).map(|_| ())
    }
}

fn source_error(e: TransportError) -> SourceError {
    SourceError(match e {
        TransportError::Rejected(m) | TransportError::Unreachable(m) | TransportError::Malformed(m) => m,
        TransportError::Protocol(m) => format!("the node broke the protocol: {m}"),
    })
}

/// **The wallet's gRPC [`ChainSource`]** (Story 9.2, D-131; encrypted outputs Story 9.5), over `GetAgcPublicNotes`,
/// `GetAgcEncryptedOutputs` and `GetAgcCiphertexts`. Block meta and the PUBLIC notes (coinbase, Foundation, release) come from the first;
/// pass 1 of the scan (`compact_outputs`, the `epk` and view tag of each encrypted output) from the second; pass 2 (`full_outputs`, the
/// commitment and ciphertext of the block's encrypted outputs, ALL of them since Story 16.9, fetched in pass 1's step) from the third. It serves encrypted outputs, so the scanner runs both passes over it and a
/// wallet that earlier scanned a node that did not serve them is rescanned from the public-only mark (`scan::sync`).
///
/// The public-note read is windowed ([`PUBLIC_NOTES_WINDOW`] blocks per request, forgotten by `tip()`), and so is the pass-1 read
/// ([`ENCRYPTED_WINDOW`]) and the header read ([`HEADER_WINDOW`]). ⭐ **Story 22.9 (L12): every window is ALIGNED**: it starts at a multiple of its span counted from block 1
/// ([`window_start`], by the wallet's own constants, never a number a node says), so a request names the window that holds a height and not the height, and the scan's
/// cover read (`scan::ChainSource::cover_from`) makes the requests of two wallets that stopped in one bucket the same bytes: they are a function of the chain, the tip and the
/// bucket, not of what this wallet holds or where it stopped to within a bucket. ⛔ **One scan's windows must come from one chain (DW-356).** Inside a page every block's `prev_hash` is the
/// hash of the block before it and its leaf span starts where the last one ended; across two windows the new window's first block is
/// checked against the last block of the one before; the block at the tip's height must carry the tip's hash; and every pass-1 block
/// must be the SAME block (hash, first leaf, leaf count) as the public-note read of that height. Any failure is an error naming the
/// cause: nothing from a block the source cannot tie to the tip it read is believed, and the scan can simply be run again.
///
/// ⭐ **Story 22.10 (D-836, finding L15): a window is read as a BURST, then processed.** The ciphertexts of every block of a pass-1 window are the one read that used to
/// be made block by block, between the processing of two blocks, so the gap before block `h + 1`'s request held block `h`'s work, which depends on what the block
/// holds for this wallet. Now the first block of a run asks, back to back and in the order a scan would have asked, for the public-note window, the header window and
/// the ciphertexts of EVERY block of the run (the blocks of the pass-1 window from there, cut before the block that would pass [`BURST_OUTPUT_BUDGET`] encrypted
/// outputs, never less than one block); the run's ciphertexts are kept (`kept`), and the scan then processes the run with no request left to send inside it. The run
/// and its cut are a function of the chain, the tip, the node's caps and the wallet's constants, never of what the wallet holds; the bytes and the order of every
/// request are the ones a scan always made, only the later blocks' ciphertext requests are sent earlier. `keep_from` is the run's first height: a public-note or
/// header window that starts inside a run keeps the run's earlier blocks, so none is asked for again in the middle of processing. ⚠️ **The residual** (to be said,
/// never hidden): the gap BETWEEN two bursts holds the work of the whole run (at most 16 blocks), so a node that times it still learns how much work the run took,
/// which grows with the matches in it; inside a burst the gaps are the network's. No delay is added; the wall-clock signal is not measured by this crate (Story 22.21
/// measures it against a recording node). Memory: a burst holds the ciphertexts of its run, about 19 MB at the budget.
/// Like [`GrpcTransport`], it BLOCKS the calling thread and must be called from a plain thread.
pub struct GrpcChainSource {
    transport: GrpcTransport,
    window: BTreeMap<u64, PublicBlock>,
    /// The node's own cap, once it has said it (a smaller one than [`PUBLIC_NOTES_WINDOW`] shrinks the window).
    max_range: u64,
    enc_window: BTreeMap<u64, EncryptedBlock>,
    enc_max_range: u64,
    /// ⭐ Story 24.7a (D-910): the block pass 1 was reading when the last page ended inside it, as far as it has been read, and the index of the next payment to ask
    /// for. A block enters `enc_window` only when complete, so the scan's checks (the count of outputs and of nullifiers, the leaf partition) see whole blocks.
    enc_partial: Option<(EncryptedBlock, u32)>,
    /// The node's pass-2 cap, once it has said it.
    max_positions: u64,
    /// The tip `tip()` last read: the block at this height, when a window holds it, must carry this hash.
    tip: Option<Tip>,
    /// Story 3.7: the node's note root as of that tip, read in the same answer.
    tip_root: Option<Field>,
    /// The last block of the last public window read: (height, hash, first leaf past it).
    link: Option<(u64, Field, u64)>,
    /// Story 16.9 (DW-361), ⭐ Story 22.10: the commitment and ciphertext of EVERY encrypted output of every block of the current burst, by height (ascending) and then by
    /// position (ascending), fetched together in the burst so a block is asked for the same way whatever this wallet holds; `full_outputs` and `block_leaves` answer from
    /// it. A block with no encrypted output has no entry. Dropped when the next burst starts, so the keep is one run at most (at the budget, 72 B an output).
    kept: Vec<(u64, Vec<(u32, FullOutput)>)>,
    /// ⭐ Story 22.10: the first height of the current burst: the public-note and header windows keep the blocks at or above it when a new window loads inside the run
    /// (`u64::MAX` before any burst, and after `tip()`: a new window then replaces the old, as before).
    keep_from: u64,
    /// ⭐ Story 22.10: the heights (first, last) the current burst covers, whether or not each has ciphertexts to keep.
    burst: Option<(u64, u64)>,
    /// ⭐ Story 22.10: the most encrypted outputs one burst holds ([`BURST_OUTPUT_BUDGET`]; [`GrpcChainSource::with_burst_budget`] changes it for a test).
    burst_budget: usize,
    /// Story 21.18: the headers of the last range read, by height (forgotten by `tip()`).
    header_window: BTreeMap<u64, Vec<u8>>,
    header_max_range: u64,
    /// Story 21.18: the node has no header read: not asked again.
    headers_not_offered: bool,
    /// Story 21.18: a pruning node serves no header below this height (0: it has refused none).
    header_floor: u64,
    /// ⭐ Story 22.9: the user's `--scan-bucket` (0: none): the width, in blocks, of the bucket the scan's cover read starts from ([`GrpcChainSource::cover_from`]).
    scan_bucket: u64,
    /// ⭐ Story 22.9: the height the last pass-1 read ended before (where a read that goes on forward starts), forgotten by `tip()`.
    enc_next: Option<u64>,
}

/// The leaf index at which the block after `height` must start: `first_index + output_count`, and **one more for the genesis** (Story 16.38, D-824 section 1): the genesis holds the
/// network's first leaf (index 0), which no block's leaf list counts, so block 1 starts at leaf 1 although block 0 lists none. (A wallet's scan starts at block 1 and seeds its own tree
/// with that leaf; only a read that spans the genesis meets this.)
fn block_end(height: u64, first_index: u64, output_count: u32) -> Option<u64> {
    first_index.checked_add(u64::from(output_count))?.checked_add(u64::from(height == 0))
}

impl GrpcChainSource {
    /// **Story 16.38: the network whose first note-tree leaf this source seeds the wallet's tree with** (`agc_constants::agc_network_leaf`, compiled in, never
    /// read from the node). The default is MainNet's, as the CLI's `--network` is, and as [`GrpcTransport::with_network`]'s: a wallet scanning a TestNet or LocalNet
    /// node without saying so builds a tree that does not match that node's root and is refused by name ([`scan::ScanError::TreeMismatch`]); a wallet file whose
    /// tree was already seeded for another network is refused first, as [`scan::ScanError::OtherLaunch`] (Story 21.2).
    pub fn with_network(mut self, network: agc_constants::Network) -> GrpcChainSource {
        self.transport = self.transport.with_network(network);
        self
    }

    pub fn new(node: &str) -> Result<GrpcChainSource, TransportError> {
        Ok(GrpcChainSource::from_transport(GrpcTransport::new(node)?))
    }

    /// [`GrpcChainSource::new`] where `allow_plaintext` is the user's explicit `--allow-plaintext` (Story 16.6).
    pub fn new_with(node: &str, allow_plaintext: bool) -> Result<GrpcChainSource, TransportError> {
        Ok(GrpcChainSource::from_transport(GrpcTransport::new_with(node, allow_plaintext)?))
    }

    /// A chain source over a transport the caller built (Story 16.9: a test's scripted transport).
    #[doc(hidden)]
    pub fn from_transport(transport: GrpcTransport) -> GrpcChainSource {
        GrpcChainSource {
            transport,
            window: BTreeMap::new(),
            max_range: PUBLIC_NOTES_WINDOW,
            enc_window: BTreeMap::new(),
            enc_max_range: ENCRYPTED_WINDOW,
            enc_partial: None,
            max_positions: CIPHERTEXT_BATCH,
            tip: None,
            tip_root: None,
            link: None,
            kept: Vec::new(),
            keep_from: u64::MAX,
            burst: None,
            burst_budget: BURST_OUTPUT_BUDGET,
            header_window: BTreeMap::new(),
            header_max_range: HEADER_WINDOW,
            headers_not_offered: false,
            header_floor: 0,
            scan_bucket: 0,
            enc_next: None,
        }
    }

    /// ⭐ **Story 22.10: the most encrypted outputs one burst holds** ([`BURST_OUTPUT_BUDGET`] by default; never less than one whole block). For a test: no flag.
    #[doc(hidden)]
    pub fn with_burst_budget(mut self, outputs: usize) -> GrpcChainSource {
        self.burst_budget = outputs;
        self
    }

    /// ⭐ **Story 22.9: widen the bucket the scan's start is rounded down to, from 16 blocks to `blocks`** (0: the default). The scan then reads the blocks of the
    /// bucket below its resume height again and discards them, so a node learns where this wallet stopped only to within `blocks` blocks, at a download of up to
    /// `blocks - 1` blocks a scan.
    pub fn with_scan_bucket(mut self, blocks: u64) -> GrpcChainSource {
        self.scan_bucket = blocks;
        self
    }

    /// **Story 16.9 (DW-361): every encrypted output's ciphertext of block `height`**, asked for in leaf order in chunks of the node's cap. The positions
    /// are the block's encrypted outputs, which pass 1 has just made public, so the request is a function of the block and not of this wallet: a block with
    /// no survivor is asked for exactly like a block with one, and a block with no encrypted output is not asked for at all. Each answer must be for the
    /// block pass 1 read (`want`).
    fn fetch_whole_block(&mut self, height: u64, want: Field, offsets: &[u32]) -> Result<BTreeMap<u32, FullOutput>, SourceError> {
        let mut out = BTreeMap::new();
        for chunk in offsets.chunks(self.max_positions.clamp(1, CIPHERTEXT_BATCH) as usize) {
            let page = self.transport.ciphertexts(height, chunk).map_err(source_error)?;
            self.max_positions = page.max_positions.clamp(1, CIPHERTEXT_BATCH);
            if page.hash != want {
                return Err(SourceError(format!(
                    "the chain changed under the scan: block {height} is not the block this source read; run the scan again"
                )));
            }
            if page.outputs.len() != chunk.len() {
                return Err(SourceError(format!(
                    "the node broke the protocol: asked for {} ciphertexts of block {height}, it sent {}",
                    chunk.len(),
                    page.outputs.len()
                )));
            }
            for (&p, o) in chunk.iter().zip(page.outputs) {
                if out.insert(p, o).is_some() {
                    return Err(SourceError(format!("the node broke the protocol: position {p} of block {height} was asked for twice")));
                }
            }
        }
        Ok(out)
    }

    /// ⭐ Story 22.10: the ciphertexts kept for block `height` by the current burst, by position (ascending); `None` when the burst holds none for it.
    fn kept_of(&self, height: u64) -> Option<&Vec<(u32, FullOutput)>> {
        self.kept.binary_search_by_key(&height, |(h, _)| *h).ok().map(|i| &self.kept[i].1)
    }

    /// ⭐ **Story 22.10 (D-836, finding L15): the burst that holds block `height`: made if it has not been, nothing otherwise.** The run is `height` and the blocks after
    /// it that the pass-1 window holds, as many as keep the running total of encrypted outputs within `burst_budget` (the first always goes in). For the block of
    /// the run, in height order, it makes the three reads a scan would make for it one after the other and in the same order and nothing else: the public-note
    /// window (a request only at a window start), the header window (the answer is dropped and the window filled, as the cover read does) and the ciphertexts of
    /// every encrypted output. The ciphertexts are kept, the previous run's dropped. A failure on a block AFTER the first ends the run before it (the scan meets that
    /// block in its turn, in a burst of its own, and has that block's error then, with the blocks before it stored); a failure on the first is the scan's.
    fn read_burst(&mut self, height: u64) -> Result<(), SourceError> {
        if self.burst.is_some_and(|(first, last)| (first..=last).contains(&height)) {
            return Ok(());
        }
        // What a scan reads for the block before its ciphertexts.
        self.load(height)?;
        self.load_encrypted(height)?;
        let mut run = vec![height];
        let mut total = self.enc_window.get(&height).map_or(0, |b| b.outputs.len());
        while let Some(next) = run.last().and_then(|h| h.checked_add(1)) {
            let Some(block) = self.enc_window.get(&next) else { break };
            if total.saturating_add(block.outputs.len()) > self.burst_budget {
                break;
            }
            total += block.outputs.len();
            run.push(next);
        }
        self.kept.clear();
        self.burst = None;
        self.keep_from = height;
        let mut last = height;
        for &b in &run {
            match self.read_one(b) {
                Ok(entry) => {
                    if let Some(all) = entry {
                        self.kept.push((b, all));
                    }
                    last = b;
                },
                Err(e) if b == height => return Err(e),
                Err(_) => break,
            }
        }
        self.burst = Some((height, last));
        Ok(())
    }

    /// ⭐ Story 22.10: one block of a burst, as a scan reads it: the public-note window, the header window (dropped answer), the block's two reads held to each other,
    /// then every ciphertext. `None`: the block has no encrypted output, so nothing is asked for.
    fn read_one(&mut self, height: u64) -> Result<Option<Vec<(u32, FullOutput)>>, SourceError> {
        let public = self.load(height)?.clone();
        let _ = self.block_header(height);
        let enc = self.load_encrypted(height)?.clone();
        // Held to each other BEFORE any ciphertext is asked for, as `compact_outputs` always did.
        leaves_of_block(height, &public, &enc)?;
        let offsets: Vec<u32> = enc.outputs.iter().map(|o| o.offset).collect();
        if offsets.is_empty() {
            return Ok(None);
        }
        let all = self.fetch_whole_block(height, public.meta.hash, &offsets)?;
        Ok(Some(all.into_iter().collect()))
    }

    /// Makes sure block `height` is in the window, asking the node for the window it starts. A height above the node's tip is not served.
    fn load(&mut self, height: u64) -> Result<&PublicBlock, SourceError> {
        if !self.window.contains_key(&height) {
            let span = self.max_range.clamp(1, PUBLIC_NOTES_WINDOW);
            // ⭐ Story 22.9 (L12): the window that holds `height`, aligned to a multiple of its span counted from block 1, so the request does not name the height this
            // wallet stopped at. A height BELOW the window (`reconcile` compares stored blocks from the highest) is the window below it: a deep walk still costs one
            // request per window, not one per block.
            let start = window_start(height, span);
            let page = self.transport.public_notes(start, start.saturating_add(span)).map_err(source_error)?;
            self.max_range = page.max_range.clamp(1, PUBLIC_NOTES_WINDOW);
            self.check_window(&page.blocks)?;
            // ⭐ Story 22.10: a window that starts inside a burst's run keeps the run's earlier blocks (they are processed after it is read); before any burst
            // and after `tip()` `keep_from` is `u64::MAX`, so the old window is replaced whole, as before.
            let keep = self.keep_from;
            self.window.retain(|h, _| *h >= keep);
            for b in page.blocks {
                self.window.insert(b.meta.height, b);
            }
        }
        self.window.get(&height).ok_or_else(|| SourceError(format!("the node has no block {height}")))
    }

    /// DW-356: the checks that tie a new window to the one before it and to the tip (the checks inside a page are `decode_public_notes`').
    fn check_window(&mut self, blocks: &[PublicBlock]) -> Result<(), SourceError> {
        let (Some(first), Some(last)) = (blocks.first(), blocks.last()) else { return Ok(()) };
        if let Some((height, hash, end)) = self.link {
            if height.checked_add(1) == Some(first.meta.height) && (first.meta.prev_hash != hash || first.meta.first_index != end) {
                return Err(SourceError(format!(
                    "the chain changed under the scan: block {} does not follow the block {height} this source read before it; run the scan again",
                    first.meta.height
                )));
            }
        }
        if let Some(tip) = self.tip {
            if let Some(b) = blocks.iter().find(|b| b.meta.height == tip.height) {
                if b.meta.hash != tip.hash {
                    return Err(SourceError(format!(
                        "the chain changed under the scan: block {} is not the tip this source read; run the scan again",
                        tip.height
                    )));
                }
            }
        }
        let end = block_end(last.meta.height, last.meta.first_index, last.meta.output_count)
            .ok_or_else(|| SourceError(format!("block {} ends past the last leaf index", last.meta.height)))?;
        self.link = Some((last.meta.height, last.meta.hash, end));
        Ok(())
    }

    /// Makes sure block `height`'s encrypted outputs are in the pass-1 window (forward only: pass 1 runs on the block being scanned).
    fn load_encrypted(&mut self, height: u64) -> Result<&EncryptedBlock, SourceError> {
        if !self.enc_window.contains_key(&height) {
            self.read_encrypted(height)?;
        }
        self.enc_window.get(&height).ok_or_else(|| SourceError(format!("the node has no block {height}")))
    }

    /// ⭐ **Story 24.7a (D-910): reads block `height` from the node, page by page, and the blocks after it that the pages carry.** A page ends where the node's
    /// byte bound falls, inside a block when it must; this follows `next_cursor` until the block is whole, and puts into the window only blocks that are whole
    /// (a partial block at the end of a page waits in `enc_partial` for the read of its own height). Across the pages of one block:
    /// - the block's hash, first index and leaf count must be equal on every page, or the block is read again from its start (a reorg between two pages), up
    ///   to [`CHANGED_BLOCK_ATTEMPTS`] times, and then the scan stops;
    /// - each page must begin at the leaf after the one the page before ended on (a payment run is contiguous: a page dropped or repeated is refused);
    /// - a block takes no more than [`MAX_PAGES_PER_BLOCK`] pages;
    /// - the block's counts of outputs and nullifiers are checked once, on the whole block.
    ///
    /// ⭐ **Story 22.9 (L12): the first page starts at the ALIGNED window that holds `height`** ([`window_start`] by [`ENCRYPTED_WINDOW`], the wallet's constant),
    /// not at `height`, unless this read goes on forward from where the last one ended or from a partial block. The blocks of the window below `height` are kept
    /// in the window beside it (the scan's cover read takes them). A node whose cap is below the window serves fewer blocks than were asked for: the read goes on
    /// from the page's end until `height` is held, one request a page.
    fn read_encrypted(&mut self, height: u64) -> Result<(), SourceError> {
        let span = self.enc_max_range.clamp(1, ENCRYPTED_WINDOW);
        self.enc_window.clear();
        let mut partial = self.enc_partial.take().filter(|(b, _)| b.height == height);
        // Where the next request without a cursor starts.
        let mut next_start = match &partial {
            Some((b, _)) => b.height,
            None if self.enc_next == Some(height) => height,
            None => window_start(height, ENCRYPTED_WINDOW),
        };
        let (mut restarts, mut pages) = (0usize, 0usize);
        loop {
            let cursor = partial.as_ref().map(|(b, next)| PassOneCursor { height: b.height, payment_index: *next });
            let start = cursor.map_or(next_start, |c| c.height);
            pages += 1;
            if pages > MAX_PAGES_PER_BLOCK + restarts * MAX_PAGES_PER_BLOCK {
                return Err(SourceError(format!("the node has not finished serving block {height} in {MAX_PAGES_PER_BLOCK} pages: it is stalling this scan")));
            }
            let span_now = self.enc_max_range.clamp(1, span);
            let page = self.transport.encrypted_outputs(start, start.saturating_add(span_now), cursor).map_err(source_error)?;
            self.enc_max_range = page.max_range.clamp(1, ENCRYPTED_WINDOW);
            let (count, partial_tail) = (page.blocks.len(), page.next_cursor.is_some());
            let mut changed = false;
            for (i, b) in page.blocks.into_iter().enumerate() {
                let joined = if i == 0 && cursor.is_some() {
                    let (mut whole, next) = partial.take().expect("a cursor was sent, so a partial block is held");
                    if whole.hash != b.hash || whole.first_index != b.first_index || whole.output_count != b.output_count {
                        changed = true;
                        break;
                    }
                    let (after, begins) = (whole.outputs.last().map(|o| o.offset), b.outputs.first().map(|o| o.offset));
                    if after.and_then(|o| o.checked_add(1)) != begins {
                        return Err(SourceError(format!(
                            "block {height}: the node's page begins at leaf offset {begins:?} where the last one ended at {after:?}: a page was skipped or repeated; run the scan again"
                        )));
                    }
                    let added = (b.outputs.len() / 2) as u32;
                    // ⭐ Story 22.10: the joined block is held to the byte cap's bound too, before it grows by this page.
                    check_block_bounds(whole.height, whole.outputs.len() + b.outputs.len(), whole.nullifiers.len() + b.nullifiers.len()).map_err(source_error)?;
                    whole.outputs.extend(b.outputs);
                    whole.nullifiers.extend(b.nullifiers);
                    (whole, next.saturating_add(added))
                } else {
                    let payments = (b.outputs.len() / 2) as u32;
                    (b, payments)
                };
                if i + 1 == count && partial_tail {
                    partial = Some(joined);
                } else {
                    // The block is whole: the checks that need all of it.
                    check_nullifier_count(joined.0.height, joined.0.outputs.len(), joined.0.nullifiers.len()).map_err(source_error)?;
                    self.enc_window.insert(joined.0.height, joined.0);
                }
            }
            if changed {
                restarts += 1;
                if restarts > CHANGED_BLOCK_ATTEMPTS {
                    return Err(SourceError(format!(
                        "the chain changed under the scan: block {height} was not the same block on every page of the node's answer ({restarts} reads of it); run the scan again"
                    )));
                }
                // The block that changed is read again from its start (a cursor names the block it goes on in).
                next_start = start;
                partial = None;
                continue;
            }
            // A page that ends on a block boundary: the next one starts at the block after it. One that ends inside a block goes on with its cursor.
            if partial.is_none() {
                next_start = start.saturating_add(count as u64);
            }
            if self.enc_window.contains_key(&height) {
                self.enc_partial = partial;
                self.enc_next = Some(partial_height_or(&self.enc_partial, next_start));
                return Ok(());
            }
            if count == 0 || (next_start > self.tip.map_or(u64::MAX, |t| t.height) && partial.is_none()) {
                return Err(SourceError(format!("the node has no block {height}")));
            }
        }
    }
}

/// The height the next forward pass-1 read starts at: the partial block's, when a page ended inside one, else `next`.
fn partial_height_or(partial: &Option<(EncryptedBlock, u32)>, next: u64) -> u64 {
    partial.as_ref().map_or(next, |(b, _)| b.height)
}

impl ChainSource for GrpcChainSource {
    fn node_sync(&self) -> NodeSync {
        self.transport.node_sync()
    }

    fn node_name(&self) -> String {
        self.transport.node_name()
    }

    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.window.clear();
        self.enc_window.clear();
        self.enc_partial = None;
        self.enc_next = None;
        self.kept.clear();
        self.burst = None;
        self.keep_from = u64::MAX;
        self.header_window.clear();
        self.link = None;
        let page = self.transport.public_notes(0, 0).map_err(source_error)?;
        // The node's cap, learned before the first window is asked for, so a node with a cap below the window is never overrun.
        self.max_range = page.max_range.clamp(1, PUBLIC_NOTES_WINDOW);
        // Story 3.7: a node that serves no note root cannot be spent against (the wallet could not check the tree it proves membership in): refused
        // here, before a block is read, with the reason.
        let Some(root) = page.tip_note_root else {
            return Err(SourceError(
                "this node is too old to spend against: GetAgcPublicNotes carries no tip_note_root, so this wallet cannot check its note tree against the chain. Nothing was scanned.".into(),
            ));
        };
        self.tip = Some(page.tip);
        self.tip_root = Some(root);
        Ok(page.tip)
    }

    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        Ok(self.load(height)?.meta)
    }

    /// Story 21.18: from a range of [`HEADER_WINDOW`] headers, never past the tip. The tip's own header is read first, alone. ⭐ Story 22.9 (L12): the range is the
    /// ALIGNED window that holds the height (`window_start`), not one that starts at it, so the request does not name the height this wallet stopped at; a pruning
    /// node's floor inside the window starts the range at the floor (a function of the node, the same for every wallet of it).
    fn block_header(&mut self, height: u64) -> Result<HeaderAnswer, SourceError> {
        if self.headers_not_offered {
            return Ok(HeaderAnswer::Unavailable(crate::words::HEADERS_NOT_OFFERED.into()));
        }
        if height < self.header_floor {
            return Ok(HeaderAnswer::Unavailable(crate::words::headers_pruned_below(self.header_floor)));
        }
        if let Some(h) = self.header_window.get(&height) {
            return Ok(HeaderAnswer::Header(h.clone()));
        }
        let tip = self.tip.map_or(u64::MAX, |t| t.height);
        let span = if height == tip { 1 } else { self.header_max_range.clamp(1, HEADER_WINDOW) };
        let mut start = if height == tip { height } else { window_start(height, span) }.max(self.header_floor);
        let mut asked_floor = false;
        loop {
            let end = start.saturating_add(span).min(tip.saturating_add(1));
            match self.transport.header_range(start, end) {
                Ok(page) => {
                    self.header_max_range = page.max_range.clamp(1, HEADER_WINDOW);
                    // ⭐ Story 22.10: as `load`: a header window that starts inside a burst's run keeps the run's earlier headers.
                    let keep = self.keep_from;
                    self.header_window.retain(|h, _| *h >= keep);
                    let served = page.headers.len() as u64;
                    self.header_window.extend((start..).zip(page.headers));
                    if let Some(h) = self.header_window.get(&height) {
                        return Ok(HeaderAnswer::Header(h.clone()));
                    }
                    // Story 21.18 (re-held by the owed run of 2026-12-10): a node may serve fewer headers than asked (its read budget). Since Story 22.9 the
                    // window starts at or below `height`, so a short page can stop below it: ask again from the next height it did not serve (a function of
                    // the node's budget, the same for every wallet of it). An empty page serves nothing and is refused.
                    if served > 0 && start.saturating_add(served) <= height {
                        start = start.saturating_add(served);
                        continue;
                    }
                    return Err(SourceError(format!("the node served no header for block {height}")));
                },
                Err(HeaderRefusal::NotOffered) => {
                    self.headers_not_offered = true;
                    return Ok(HeaderAnswer::Unavailable(crate::words::HEADERS_NOT_OFFERED.into()));
                },
                // The floor is above the height asked: the node serves nothing of what is wanted.
                Err(HeaderRefusal::Pruned(floor)) if floor > height => {
                    self.header_floor = floor;
                    return Ok(HeaderAnswer::Unavailable(crate::words::headers_pruned_below(floor)));
                },
                // The aligned start fell below a pruning node's floor and the height wanted did not: ask again from the floor, once.
                Err(HeaderRefusal::Pruned(floor)) if !asked_floor && start < floor => {
                    self.header_floor = floor;
                    asked_floor = true;
                    start = floor;
                },
                // A floor at or below the start asked would refuse nothing: that node contradicts itself.
                Err(HeaderRefusal::Pruned(floor)) => return Err(SourceError(format!("the node refused block {height}'s header as below its floor {floor}"))),
                Err(HeaderRefusal::Failed(e)) => return Err(source_error(e)),
            }
        }
    }

    /// ⭐ **Story 22.9 (L12): where the scan's cover read starts for a scan that resumes at `height`**: the start of the bucket that holds it, the wider of the
    /// pass-1 window (16 blocks, the wallet's own constant, never the node's cap) and `--scan-bucket`. A first scan (`height` 1 or 0) has none.
    fn cover_from(&self, height: u64) -> u64 {
        if height <= 1 {
            return height;
        }
        window_start(height, ENCRYPTED_WINDOW.max(self.scan_bucket))
    }

    /// Pass 1: every leaf of the block, in leaf order. The node serves the ENCRYPTED outputs; the block's public notes (read from the
    /// public-note window) take the other positions as a placeholder `epk` that is no curve point, which pass 1 counts as malformed and
    /// drops. The two sets must PARTITION the block's leaves exactly: a leaf neither claims, or both claim, is a source that contradicts
    /// itself.
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        // Story 16.9: pass 2's data for the whole block now, in pass 1's step (see `fetch_whole_block`); ⭐ Story 22.10: for the whole RUN of blocks the burst holds,
        // which is read at the first of them and not again.
        self.read_burst(height)?;
        let public = self.load(height)?.clone();
        let enc = self.load_encrypted(height)?.clone();
        leaves_of_block(height, &public, &enc)
    }

    /// ⭐ **Story 22.10: the burst that holds block `height`, made if it has not been** (the scan's `read_block`).
    fn read_block(&mut self, height: u64) -> Result<(), SourceError> {
        self.read_burst(height)
    }

    /// Pass 2: answered from what pass 1's step already fetched for the block (Story 16.9), so asking for the survivors sends the node nothing. A
    /// position that is not one of the block's encrypted outputs is refused, as the node would.
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        let Some(kept) = self.kept_of(height) else {
            return Err(SourceError(format!("no ciphertexts are kept for block {height}: pass 1 must read a block before pass 2 asks for its outputs")));
        };
        positions
            .iter()
            .map(|p| {
                kept.binary_search_by_key(p, |(offset, _)| *offset)
                    .ok()
                    .map(|i| kept[i].1.clone())
                    .ok_or_else(|| SourceError(format!("block {height} has no encrypted output at position {p}")))
            })
            .collect()
    }

    /// Story 21.19: from the pass-1 read the scan already made (no request of its own). ⛔ A block that has payments and lists no nullifier is a node
    /// that did not answer (one from before the field, or one that withholds the list), and is never read as "no coin was spent": the scan stops at it,
    /// and nothing of it is stored. A pruning node serves the same list below its floor, from the statements it keeps; a block it cannot serve at all is
    /// its error, and the scan stops there the same way.
    fn block_nullifiers(&mut self, height: u64) -> Result<Vec<Field>, SourceError> {
        let node = self.transport.node_name();
        let block = self.load_encrypted(height)?;
        if block.nullifiers.is_empty() && !block.outputs.is_empty() {
            return Err(SourceError(crate::words::spends_not_served(&node, height)));
        }
        Ok(block.nullifiers.clone())
    }

    fn public_notes(&mut self, height: u64) -> Result<Vec<PublicNote>, SourceError> {
        Ok(self.load(height)?.notes.clone())
    }

    fn serves_tree(&self) -> bool {
        true
    }

    fn served_by(&self) -> String {
        self.transport.node_name()
    }

    /// Story 16.38: this wallet's own network's first leaf, compiled in (never the node's word for it).
    fn genesis_leaf(&self) -> Option<Field> {
        Some(agc_constants::agc_network_leaf(self.transport.network))
    }

    /// Story 21.1: this wallet's own network ([`GrpcChainSource::with_network`]), which the scan holds every served epoch to.
    fn network(&self) -> agc_constants::Network {
        self.transport.network
    }

    /// Story 3.7: every leaf's commitment of the block, in leaf order, from what the scan already fetched: the public notes' served commitments and the
    /// encrypted outputs' ones kept by pass 1's step. Each leaf is exactly one of the two (the same partition `leaves_of_block` requires); a gap or a
    /// double is a source that contradicts itself. Adds no request.
    fn block_leaves(&mut self, height: u64) -> Result<Option<Vec<Field>>, SourceError> {
        // ⭐ Story 22.10: a scan asks for the leaves BEFORE it tries any output, after `read_block`; a source driven without it (a wrapper) makes the burst here.
        self.read_burst(height)?;
        let public = self.load(height)?.clone();
        let meta = public.meta;
        if meta.output_count > MAX_BLOCK_LEAVES {
            return Err(SourceError(format!("the node says block {height} has {} leaves, more than a block can hold", meta.output_count)));
        }
        let mut dense: Vec<Option<Field>> = vec![None; meta.output_count as usize];
        for n in &public.notes {
            let slot = n
                .leaf_index
                .checked_sub(meta.first_index)
                .and_then(|o| usize::try_from(o).ok())
                .and_then(|o| dense.get_mut(o))
                .ok_or_else(|| SourceError(format!("block {height} serves a public note at leaf {}, outside its leaves", n.leaf_index)))?;
            if slot.replace(n.commitment).is_some() {
                return Err(SourceError(format!("block {height}: leaf {} is served twice", n.leaf_index)));
            }
        }
        let offsets: Vec<u32> = self.enc_window.get(&height).map(|b| b.outputs.iter().map(|o| o.offset).collect()).unwrap_or_default();
        if !offsets.is_empty() {
            let Some(kept) = self.kept_of(height) else {
                return Err(SourceError(format!("block {height}: the ciphertexts pass 1 fetched are not kept; run the scan again")));
            };
            for off in offsets {
                let f = kept
                    .binary_search_by_key(&off, |(offset, _)| *offset)
                    .ok()
                    .map(|i| &kept[i].1)
                    .ok_or_else(|| SourceError(format!("block {height} has no ciphertext kept at position {off}")))?;
                let slot = dense
                    .get_mut(off as usize)
                    .ok_or_else(|| SourceError(format!("block {height} serves an encrypted output at offset {off}, outside its leaves")))?;
                if slot.replace(f.commitment).is_some() {
                    return Err(SourceError(format!("block {height}: leaf {} is served twice", meta.first_index + u64::from(off))));
                }
            }
        }
        dense
            .into_iter()
            .enumerate()
            .map(|(i, c)| c.ok_or_else(|| SourceError(format!("block {height}: leaf {} has no commitment served", meta.first_index + i as u64))))
            .collect::<Result<Vec<_>, _>>()
            .map(Some)
    }

    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        Ok(self.tip_root)
    }
}
/// Pass 1's leaves of one block, from the node's two reads of it (the public notes and the encrypted outputs). Factored out of
/// [`GrpcChainSource::compact_outputs`] so the derivation is tested without a node (Story 14.8 review).
///
/// ⭐ Story 24.7a: the output's SLOT in its payment (0 or 1) is derived from the block's leaf order: a block's payments append their two outputs adjacently, and every public
/// leaf sits outside the payment run, so among the block's ENCRYPTED outputs in leaf order (the decoder has already required strictly increasing offsets inside the block)
/// even ranks are slot 0 and odd ranks are slot 1. Refused, as a source that contradicts itself: an odd count, and a pair whose SLOT 1 carries a handshake trailer (the node
/// serves it on slot 0 only), since a trailer on slot 1 means the parity is misaligned from there on.
fn leaves_of_block(height: u64, public: &PublicBlock, enc: &EncryptedBlock) -> Result<Vec<CompactOutput>, SourceError> {
    let meta = public.meta;
    if enc.hash != meta.hash || enc.first_index != meta.first_index || enc.output_count != meta.output_count {
        return Err(SourceError(format!(
            "the chain changed under the scan: the node's two reads of block {height} are not the same block; run the scan again"
        )));
    }
    if enc.outputs.len() % 2 != 0 {
        return Err(SourceError(format!(
            "block {height} serves {} encrypted outputs, an odd count: every payment appends exactly two leaves (recipient then change)",
            enc.outputs.len()
        )));
    }
    for pair in enc.outputs.chunks(2) {
        if pair[1].trailer.is_some() {
            return Err(SourceError(format!(
                "block {height}: the output at offset {} carries a handshake trailer on a payment's second output, so the outputs are not aligned in pairs",
                pair[1].offset
            )));
        }
    }
    let mut dense: Vec<Option<CompactOutput>> = vec![None; meta.output_count as usize];
    for (rank, o) in enc.outputs.iter().enumerate() {
        let slot = dense
            .get_mut(o.offset as usize)
            .ok_or_else(|| SourceError(format!("block {height} serves an encrypted output at offset {}, outside its leaves", o.offset)))?;
        if slot.is_some() {
            return Err(SourceError(format!("block {height} serves two encrypted outputs at offset {}", o.offset)));
        }
        *slot = Some(CompactOutput { tag: o.tag, trailer: o.trailer.clone(), encrypted: true, slot: (rank % 2) as u8 });
    }
    for n in &public.notes {
        let slot = n
            .leaf_index
            .checked_sub(meta.first_index)
            .and_then(|o| usize::try_from(o).ok())
            .and_then(|o| dense.get_mut(o))
            .ok_or_else(|| SourceError(format!("block {height} serves a public note at leaf {}, outside its leaves", n.leaf_index)))?;
        if slot.is_some() {
            return Err(SourceError(format!("block {height}: leaf {} is served as both an encrypted output and a public note", n.leaf_index)));
        }
        *slot = Some(CompactOutput { tag: [0; 4], trailer: None, encrypted: false, slot: 0 });
    }
    dense
        .into_iter()
        .enumerate()
        .map(|(i, o)| o.ok_or_else(|| SourceError(format!("block {height}: leaf {} is neither an encrypted output nor a public note", meta.first_index + i as u64))))
        .collect()
}

/// How the transport library begins its own refusal of an answer over the decode limit (`tonic` 0.13, `codec/decode.rs`). A test over the wire holds it.
const OVER_DECODE_LIMIT: &str = "Error, decoded message length too large";

/// A node's non-OK answer. Only `INVALID_ARGUMENT` is a verdict on the payment, carrying the node's own reason. (An answer over the decode limit arrives
/// here too, as the library's `OUT_OF_RANGE`: it is named. A node that sends that text itself gets the same refusal.)
fn status_error(s: tonic::Status) -> TransportError {
    match s.code() {
        // Story 18.1: a node's text is escaped before it can reach a terminal.
        Code::InvalidArgument => TransportError::Rejected(crate::words::inert(s.message())),
        Code::OutOfRange if s.message().starts_with(OVER_DECODE_LIMIT) => {
            TransportError::Protocol(crate::words::answer_too_large(MAX_ANSWER_BYTES, s.message()))
        },
        code => TransportError::Unreachable(format!("{} ({code})", crate::words::inert(s.message()))),
    }
}

/// Story 21.18: whether `e` passes every check of [`evidence::check`] under a network other than `own`.
fn holds_on_another_network(e: &Evidence, wire: &[u8], own: agc_constants::Network) -> bool {
    use agc_constants::Network;
    [Network::MainNet, Network::TestNet, Network::LocalNet].into_iter().any(|n| n != own && evidence::check(e, wire, evidence::network_byte(n)).is_ok())
}

impl Transport for GrpcTransport {
    fn test_final_depth(&self) -> Option<u64> {
        self.final_depth
    }

    fn submit(&self, wire: &[u8]) -> Result<(), TransportError> {
        self.call::<_, SubmitAgcPaymentResponse>(SUBMIT, SubmitAgcPaymentRequest { payment: wire.to_vec() }).map(|_| ())
    }

    fn is_included(&self, wire: &[u8]) -> Result<bool, TransportError> {
        Ok(self.inclusion(wire)? == Inclusion::Included)
    }

    fn inclusion(&self, wire: &[u8]) -> Result<Inclusion, TransportError> {
        Ok(self.verdict(&self.status(wire)?))
    }

    /// **Story 16.6: the verdict, whose word it is and what the node showed for it.** The evidence is asked for only once the verdict is a decision (the node
    /// reads and hashes a whole block for it), and the second answer must say what the first did: a node whose answer moved between the two asks is not
    /// believed, and the caller asks again.
    fn inclusion_report(&self, wire: &[u8]) -> Result<NodeClaim, TransportError> {
        let status = self.status(wire)?;
        let inclusion = self.verdict(&status);
        let mut claim = NodeClaim {
            node: self.node_name(),
            inclusion,
            pending: status.state == PaymentState::Pending,
            pending_is: status.pending_is,
            conflict_seen: status.conflict_seen,
            spent_by: status.spent_by,
            height: match status.state {
                PaymentState::Included { height } => Some(height),
                _ => None,
            },
            tip_height: Some(status.tip_height),
            needed_depth: Some(self.needed_depth()),
            safe_depth: Some(status.safe_depth),
            // The node's word alone so far: `submit::settle` puts it against the wallet's own scanned tip.
            scanned_tip: None,
            unchecked_to: None,
            block_hash: None,
            evidence: EvidenceState::NotOffered,
            sync: status.sync,
        };
        if inclusion == Inclusion::NotYet {
            return Ok(claim);
        }
        let (again, evidence) = self.status_with_evidence(wire)?;
        // Story 21.4: the claim keeps the second answer's tip, so a tip that fell below the depth the verdict rested on is a moved answer too.
        if again.state != status.state || again.spent_by != status.spent_by || !self.is_final(&again) {
            return Err(TransportError::Protocol("the node's answer changed between two asks; ask again".into()));
        }
        claim.tip_height = Some(again.tip_height);
        claim.evidence = match evidence {
            None => EvidenceState::Missing,
            Some(e) => {
                claim.block_hash = Some(e.block_hash);
                match evidence::check(&e, wire, evidence::network_byte(self.network)) {
                    Ok(checked) if claim.height.is_some_and(|h| h != checked.height) => {
                        EvidenceState::Failed(format!("its header is for block {}, not block {}", checked.height, claim.height.unwrap_or(0)))
                    },
                    Ok(checked) if inclusion == Inclusion::Included && !checked.payment_placed => {
                        EvidenceState::Failed("it does not place this payment in the block it names".into())
                    },
                    Ok(checked) if inclusion == Inclusion::Superseded && checked.payment_placed => {
                        EvidenceState::Failed("it says a different payment was mined, yet its evidence places this payment in the block".into())
                    },
                    Ok(checked) => EvidenceState::Consistent(e, checked),
                    // Story 21.18 (DW-956): evidence that holds together under another network's byte means the wrong --network, not a lying node.
                    Err(why) => EvidenceState::Failed(if holds_on_another_network(&e, wire, self.network) {
                        crate::words::wrong_genesis(self.network)
                    } else {
                        why
                    }),
                }
            },
        };
        Ok(claim)
    }
}

#[cfg(test)]
mod tests {
    /// Story 16.38: a read that spans the genesis meets the network's first leaf, which no block lists: block 1 starts at leaf 1 after a genesis that lists none.
    #[test]
    fn block_end_counts_the_networks_first_leaf_at_the_genesis_only() {
        assert_eq!(block_end(0, 0, 0), Some(1));
        assert_eq!(block_end(5, 10, 3), Some(13));
        assert_eq!(block_end(0, u64::MAX, 0), None, "no wrap");
    }

    use super::*;
    use prost::Message;

    /// **Story 21.18 (DW-956):** evidence that holds together under another network's byte is the wallet's wrong `--network`, said as that; evidence that
    /// holds under none is still what it was, evidence that does not check.
    #[test]
    fn story_21_18_evidence_of_another_network_is_said_as_the_wrong_network_and_not_as_a_lie() {
        use agc_constants::Network;
        let wire = vec![0xC3u8; crate::pair_pay::WIRE_LEN];
        let e = evidence::forge_for_test(evidence::network_byte(Network::LocalNet), &wire, 2, 4);
        assert!(holds_on_another_network(&e, &wire, Network::MainNet));
        assert!(!holds_on_another_network(&e, &wire, Network::LocalNet), "its own network is not another one");
        let mut broken = e.clone();
        broken.block_hash[0] ^= 1;
        assert!(!holds_on_another_network(&broken, &wire, Network::MainNet), "a lie is still a lie");
        let why = crate::words::wrong_genesis(Network::MainNet);
        assert_eq!(why, "this node serves a chain whose genesis is not MainNet's: check --network");
        assert!(why.starts_with(crate::words::WRONG_GENESIS_LEAD));
    }

    /// Story 21.18 (DW-956), through the status read itself: a node whose evidence holds on another network gives the claim the wrong-network words.
    #[test]
    fn story_21_18_a_status_reply_of_another_network_reaches_the_claim_as_the_wrong_network() {
        use agc_constants::Network;
        let wire = vec![0xC3u8; crate::pair_pay::WIRE_LEN];
        let e = evidence::forge_for_test(evidence::network_byte(Network::LocalNet), &wire, 2, 4);
        let reply = AgcPaymentStatusResponse {
            state: 2,
            included_height: 7,
            tip_height: 1_000_000,
            safe_depth: 1_440,
            spent_by: 1,
            block_hash: e.block_hash.to_vec(),
            header: e.header.clone(),
            payment_ids: e.payment_ids.clone(),
            two_input_ids: e.two_input_ids.clone(),
            coinbase: e.coinbase.clone(),
            list_roots: e.list_roots.clone(),
            position: e.position,
            position_list: match e.listed {
                Listed::OneInput => 0,
                Listed::TwoInput => 1,
                Listed::NotInBlock => 2,
            },
            pending_is: 0,
            conflict_seen: false, ..Default::default()
        };
        let bytes = prost::Message::encode_to_vec(&reply);
        let node = GrpcTransport::scripted(Box::new(move |_: &str, _: &[u8]| Ok(bytes.clone()))).with_network(Network::MainNet);
        let claim = node.inclusion_report(&wire).expect("an answer");
        assert_eq!(claim.evidence, EvidenceState::Failed(crate::words::wrong_genesis(Network::MainNet)));
    }

    /// Story 21.18: the three refusals of the header read are told apart by the status code, and a header of another length is no answer.
    #[test]
    fn story_21_18_the_header_read_tells_a_missing_route_from_a_floor_and_from_a_failure() {
        let at = |code: Code, m: &str| header_refusal(status_error(tonic::Status::new(code, m)));
        assert!(matches!(at(Code::Unimplemented, ""), HeaderRefusal::NotOffered));
        assert!(matches!(at(Code::PermissionDenied, "`get_agc_header_range` method not made available"), HeaderRefusal::NotOffered));
        assert!(matches!(at(Code::NotFound, "pruned below 77: this node serves no header for a lower block"), HeaderRefusal::Pruned(77)));
        assert!(matches!(at(Code::NotFound, "no such thing"), HeaderRefusal::Failed(_)));
        assert!(matches!(at(Code::ResourceExhausted, "busy (Operation is not implemented or not supported)"), HeaderRefusal::Failed(_)), "the code, not the node's text");
        let page = |n: usize, len: usize| AgcHeaderRangeResponse { tip_height: 9, tip_hash: vec![], max_range: 128, headers: vec![vec![0; len]; n], ..Default::default() };
        assert_eq!(decode_header_range(1, 3, page(2, 155)).unwrap().headers.len(), 2);
        assert!(decode_header_range(1, 3, page(3, 155)).is_err(), "more than asked");
        assert!(decode_header_range(1, 3, page(1, 154)).is_err());
    }

    /// Story 16.22: a `pending_is` the wallet does not know is a protocol error, never read as "seen".
    #[test]
    fn an_unknown_pending_is_is_refused_and_known_ones_decode() {
        let r = |pending_is| AgcPaymentStatusResponse { state: 1, tip_height: 5, safe_depth: 720, pending_is, ..Default::default() };
        assert!(matches!(decode_status(r(3)), Err(TransportError::Protocol(_))));
        assert_eq!(decode_status(r(1)).unwrap().pending_is, PendingIs::This);
        assert_eq!(decode_status(r(2)).unwrap().pending_is, PendingIs::Other);
        assert_eq!(decode_status(r(0)).unwrap().pending_is, PendingIs::NotAsked);
    }

    fn status(state: PaymentState, tip_height: u64, safe_depth: u64) -> PaymentStatus {
        PaymentStatus { state, tip_height, safe_depth, spent_by: SpentBy::This, pending_is: PendingIs::NotAsked, conflict_seen: false, sync: NodeSync::UNKNOWN }
    }

    fn term_answer(city: Option<AgcTermCityMsg>) -> AgcTermResponse {
        AgcTermResponse {
            tip_height: 2_790,
            tip_epoch: 279,
            term: 0,
            next_boundary: 300,
            epochs_to_boundary: 21,
            has_seal: true,
            seal: Some(AgcTermSealMsg { revision: 1, chunk_count: 2, chunks_received: 2, complete: true }),
            named_for_removal: vec![AgcTermRemovalMsg { city: 7, reason_code: 3, reason_text: b"idle for a term".to_vec() }],
            removed: vec![AgcRemovedCityMsg { city: 4, removed_epoch: 250 }],
            has_city: city.is_some(),
            city, ..Default::default()
        }
    }

    fn city_msg(city: u32, removed_epoch: u32) -> AgcTermCityMsg {
        AgcTermCityMsg { city, annual_rate: "77".into(), removed: removed_epoch != 0, removed_epoch, named_for_removal: city == 7 }
    }

    /// Story 10.6: a consistent answer decodes into what the wallet shows; an inconsistent one is a `Protocol` error, never a guess.
    #[test]
    fn a_term_answer_is_checked_before_the_wallet_believes_it() {
        let v = decode_term(Some(7), term_answer(Some(city_msg(7, 0)))).unwrap();
        assert_eq!((v.epochs_to_boundary, v.next_boundary, v.sealed, v.complete), (21, 300, true, true));
        assert_eq!(v.named_for_removal[0].reason, "idle for a term");
        assert_eq!(v.removed, vec![(4, 250)]);
        let c = v.city.unwrap();
        assert_eq!((c.city, c.annual_rate, c.removed_epoch, c.named_for_removal), (7, 77, None, true));
        assert_eq!(decode_term(Some(4), term_answer(Some(city_msg(4, 250)))).unwrap().city.unwrap().removed_epoch, Some(250));
        assert!(decode_term(None, term_answer(None)).unwrap().city.is_none());
        let protocol = |r: Result<TermView, TransportError>| matches!(r, Err(TransportError::Protocol(_)));
        // The notice arithmetic must add up, or the wallet would print a countdown nobody computed.
        let mut r = term_answer(None);
        r.epochs_to_boundary = 20;
        assert!(protocol(decode_term(None, r)));
        // A city answered that was not asked for, one asked for but not answered, and a different city than the one asked.
        assert!(protocol(decode_term(None, term_answer(Some(city_msg(7, 0))))));
        assert!(protocol(decode_term(Some(7), term_answer(None))));
        assert!(protocol(decode_term(Some(8), term_answer(Some(city_msg(7, 0))))));
        // A rate that is not a number; a removal with no epoch; a seal flag with no seal; more cities than a seal can hold; a reason code over 16 bits.
        let mut c = city_msg(7, 0);
        c.annual_rate = "lots".into();
        assert!(protocol(decode_term(Some(7), term_answer(Some(c)))));
        let mut c = city_msg(7, 0);
        c.removed = true;
        assert!(protocol(decode_term(Some(7), term_answer(Some(c)))));
        let mut r = term_answer(None);
        r.seal = None;
        assert!(protocol(decode_term(None, r)));
        let mut r = term_answer(None);
        r.named_for_removal = vec![AgcTermRemovalMsg::default(); MAX_NAMED + 1];
        assert!(protocol(decode_term(None, r)));
        let mut r = term_answer(None);
        r.named_for_removal[0].reason_code = 70_000;
        assert!(protocol(decode_term(None, r)));
        // More chunks landed than were sealed; a city named or listed removed twice.
        let mut r = term_answer(None);
        r.seal = Some(AgcTermSealMsg { revision: 1, chunk_count: 2, chunks_received: 3, complete: true });
        assert!(protocol(decode_term(None, r)));
        let mut r = term_answer(None);
        r.named_for_removal.push(r.named_for_removal[0].clone());
        assert!(protocol(decode_term(None, r)));
        let mut r = term_answer(None);
        r.removed.push(r.removed[0].clone());
        assert!(protocol(decode_term(None, r)));
        // Story 21.5: the wallet judges by the removed list, so its limit is pinned at one past (`tests/cli_send.rs` has a list at the limit decode).
        let mut r = term_answer(None);
        r.removed = (0..=MAX_NAMED as u32 * 8).map(|city| AgcRemovedCityMsg { city, removed_epoch: 250 }).collect();
        assert!(protocol(decode_term(None, r)));
        // The city's flag must match the named list, both ways; a removed epoch without the removed flag is a contradiction.
        let mut c = city_msg(7, 0);
        c.named_for_removal = false;
        assert!(protocol(decode_term(Some(7), term_answer(Some(c)))), "named in the list, flag false");
        let mut c = city_msg(9, 0);
        c.named_for_removal = true;
        assert!(protocol(decode_term(Some(9), term_answer(Some(c)))), "flag true, absent from the list");
        let mut c = city_msg(4, 250);
        c.removed = false;
        assert!(protocol(decode_term(Some(4), term_answer(Some(c)))), "an epoch with no removed flag");
        // An incomplete seal is not complete however the node words it.
        let mut r = term_answer(None);
        r.seal = Some(AgcTermSealMsg { revision: 1, chunk_count: 2, chunks_received: 1, complete: true });
        assert!(!decode_term(None, r).unwrap().complete);
    }

    #[test]
    fn only_invalid_argument_is_a_verdict_and_its_reason_is_verbatim() {
        let rejected = status_error(tonic::Status::invalid_argument("NullifierAlreadySpent"));
        assert_eq!(rejected, TransportError::Rejected("NullifierAlreadySpent".into()));
        for s in [
            tonic::Status::resource_exhausted("budget"),
            tonic::Status::unavailable("down"),
            tonic::Status::permission_denied("banned"),
            tonic::Status::unimplemented("legacy node"),
            tonic::Status::internal("store"),
        ] {
            assert!(matches!(status_error(s), TransportError::Unreachable(_)));
        }
    }

    #[test]
    fn a_payment_is_forgotten_only_when_it_is_deep_enough_and_a_node_cannot_shorten_that() {
        let t = GrpcTransport::new("127.0.0.1:1").unwrap();
        let at = |h| PaymentState::Included { height: h };
        // Story 1.25: the floor is 1,440 (a day at 60 s; 720 at 120 s).
        assert!(!t.is_final(&status(PaymentState::Unknown, 5_000, 1_440)));
        assert!(!t.is_final(&status(PaymentState::Pending, 5_000, 1_440)));
        assert!(!t.is_final(&status(at(100), 100, 1_440)), "in the tip block");
        assert!(!t.is_final(&status(at(100), 1_539, 1_440)), "1,439 blocks below");
        assert!(t.is_final(&status(at(100), 1_540, 1_440)), "1,440 below");
        assert!(!t.is_final(&status(at(100), 1_539, 720)), "a node that reports the old 720 is floored to 1,440: 1,439 below is not deep enough");
        assert!(!t.is_final(&status(at(100), 1_000, 0)), "a node that claims depth 0 is not believed");
        assert!(!t.is_final(&status(at(100), 1_000, 3)));
        // Story 21.4: a node cannot demand MORE either (before it, `safe_depth` 2,000 raised the wait).
        assert!(t.is_final(&status(at(100), 5_000, 2_000)));
        assert!(t.is_final(&status(at(100), 2_099, 2_000)), "1,999 below is past the cap of 1,440, whatever the node's safe_depth");
        assert!(!t.is_final(&status(at(900), 100, 1_440)), "a tip below the inclusion height is a node contradicting itself");
        let shallow = GrpcTransport::new("127.0.0.1:1").unwrap().with_final_depth(2);
        assert!(!shallow.is_final(&status(at(100), 101, 720)));
        assert!(shallow.is_final(&status(at(100), 102, 720)));
    }

    #[test]
    fn a_node_answer_that_breaks_the_protocol_is_never_read_as_included() {
        let r = |state, included_height, tip_height| AgcPaymentStatusResponse { state, included_height, tip_height, safe_depth: 720, spent_by: 1, ..Default::default() };
        assert_eq!(decode_status(r(0, 0, 5_000)).unwrap().state, PaymentState::Unknown);
        assert_eq!(decode_status(r(1, 0, 5_000)).unwrap().state, PaymentState::Pending);
        assert_eq!(decode_status(r(2, 100, 5_000)).unwrap(), status(PaymentState::Included { height: 100 }, 5_000, 720));
        assert_eq!(decode_status(r(2, 5_000, 5_000)).unwrap().state, PaymentState::Included { height: 5_000 }, "in the tip block");
        for (bad, why) in [(r(3, 0, 5_000), "an unknown state"), (r(-1, 0, 5_000), "a negative state"), (r(2, 0, 5_000), "included at height 0"), (r(2, 5_001, 5_000), "included above the tip")] {
            assert!(matches!(decode_status(bad), Err(TransportError::Protocol(_))), "{why}");
        }
    }

    /// ⭐ **Story 21.4 (D-835, finding T14, I/O rows D4 and D5): the needed depth is [`crate::store::ROLLBACK_CAP`] whatever `safe_depth` a node says.** A node
    /// that says a huge one cannot make the wallet wait for ever, and one that says a small one cannot make it forget early.
    #[test]
    fn story_21_4_a_nodes_safe_depth_cannot_raise_the_needed_depth_above_the_cap() {
        use prost::Message;
        let cap = crate::store::ROLLBACK_CAP;
        let t = GrpcTransport::new("127.0.0.1:1").unwrap();
        for safe in [0, 720, cap - 1, cap, cap + 1, 2_000, u64::MAX] {
            let at = PaymentState::Included { height: 100 };
            assert!(t.is_final(&status(at, 100 + cap, safe)), "safe_depth {safe}: {cap} below is deep enough");
            assert!(!t.is_final(&status(at, 100 + cap - 1, safe)), "safe_depth {safe}: one short is not");
            let scripted = GrpcTransport::scripted(Box::new(move |_, _| {
                Ok(AgcPaymentStatusResponse { state: 2, included_height: 7, tip_height: 7 + cap, safe_depth: safe, spent_by: 1, ..Default::default() }.encode_to_vec())
            }));
            let claim = scripted.inclusion_report(&vec![0x11u8; crate::pair_pay::WIRE_LEN]).unwrap();
            assert_eq!((claim.needed_depth, claim.inclusion), (Some(cap), Inclusion::Included), "safe_depth {safe}");
        }
    }

    /// DW-271: a deep payment is `Included` only if the node says the block holds THIS payment; a different payment of the same
    /// note is `Superseded`; a node that cannot say leaves it `NotYet`; and nothing is decided before it is deep.
    #[test]
    fn a_payment_that_lost_is_superseded_never_included() {
        let t = GrpcTransport::new("127.0.0.1:1").unwrap().with_final_depth(2);
        let at = |h| PaymentState::Included { height: h };
        let with = |spent_by, tip| PaymentStatus { state: at(100), tip_height: tip, safe_depth: 720, spent_by, pending_is: PendingIs::NotAsked, conflict_seen: false, sync: NodeSync::UNKNOWN };
        assert_eq!(t.verdict(&with(SpentBy::This, 102)), Inclusion::Included);
        assert_eq!(t.verdict(&with(SpentBy::Other, 102)), Inclusion::Superseded);
        assert_eq!(t.verdict(&with(SpentBy::Unknown, 102)), Inclusion::NotYet);
        assert_eq!(t.verdict(&with(SpentBy::NotAsked, 102)), Inclusion::NotYet, "an older node sends nothing: not a claim either way");
        assert_eq!(t.verdict(&with(SpentBy::Other, 101)), Inclusion::NotYet, "a loser is not declared lost while a reorg could still change it");
        assert_eq!(t.verdict(&with(SpentBy::This, 101)), Inclusion::NotYet);
        for state in [PaymentState::Unknown, PaymentState::Pending] {
            let s = PaymentStatus { state, tip_height: 5_000, safe_depth: 720, spent_by: SpentBy::Other, pending_is: PendingIs::NotAsked, conflict_seen: false, sync: NodeSync::UNKNOWN };
            assert_eq!(t.verdict(&s), Inclusion::NotYet);
        }
    }

    /// Story 21.8: the committed fuzz seed of the stripped header decodes, and its content check passes under LocalNet: the fuzzer starts behind the
    /// header's second form and both hashes, not in front of a refusal.
    #[test]
    fn story_21_8_the_fuzz_seed_with_a_stripped_header_reaches_the_accept_branch() {
        use prost::Message;
        let seed = include_bytes!("../../fuzz/seeds/wallet_status/py-evidence-stripped-header");
        let reply = AgcPaymentStatusResponse::decode(seed.as_slice()).unwrap();
        assert_eq!(reply.encode_to_vec(), seed, "canonical protobuf");
        let e = decode_evidence(&reply).unwrap().expect("evidence");
        assert_eq!(e.header.len(), evidence::STRIPPED_HEADER_BYTES);
        let checked = evidence::check(&e, &[0u8; crate::pair_pay::WIRE_LEN], evidence::network_byte(agc_constants::Network::LocalNet)).expect("it holds together");
        assert!(checked.block_hash_matches_header && !checked.payment_placed);
    }

    /// Story 16.6: a status reply with no evidence is `None` (an older node), a reply with only part of one is a protocol error, and a list this wallet does not
    /// know is refused; the request carries the flag at field 3 and the reply's new fields sit at 6 to 13 (the node's own types are held to the same numbers by
    /// `agc_payment_e2e`).
    #[test]
    fn the_evidence_of_a_status_reply_is_shape_checked_and_an_older_node_sends_none() {
        use prost::Message;
        let base = AgcPaymentStatusResponse { state: 2, included_height: 100, tip_height: 200, safe_depth: 720, spent_by: 1, ..Default::default() };
        assert_eq!(decode_evidence(&base).unwrap(), None, "an older node: no evidence, not an error");
        let whole = AgcPaymentStatusResponse { block_hash: vec![1; 32], header: vec![2; 140], payment_ids: vec![3; 64], list_roots: vec![4; 160], position: 1, ..base.clone() };
        let e = decode_evidence(&whole).unwrap().expect("evidence");
        assert_eq!((e.position, e.listed, e.payment_ids.len()), (1, Listed::OneInput, 64));
        let stray = AgcPaymentStatusResponse { payment_ids: vec![3; 32], ..base.clone() };
        assert!(matches!(decode_evidence(&stray), Err(TransportError::Protocol(_))), "parts without a block hash or header");
        assert!(matches!(decode_evidence(&AgcPaymentStatusResponse { position_list: 3, ..whole.clone() }), Err(TransportError::Protocol(_))));
        assert!(matches!(decode_evidence(&AgcPaymentStatusResponse { block_hash: vec![1; 31], ..whole.clone() }), Err(TransportError::Protocol(_))));
        assert!(matches!(decode_evidence(&AgcPaymentStatusResponse { header: vec![0; evidence::MAX_HEADER_BYTES + 1], ..whole.clone() }), Err(TransportError::Protocol(_))));
        // The wire numbers: the flag is field 3 of the request (a `0x18` tag, varint 1) and the block hash field 6 of the reply (`0x32`).
        assert_eq!(AgcPaymentStatusRequest { nullifier: vec![], payment: vec![], with_evidence: true }.encode_to_vec(), vec![0x18, 1]);
        assert_eq!(AgcPaymentStatusResponse { block_hash: vec![9], ..Default::default() }.encode_to_vec(), vec![0x32, 1, 9]);
        assert_eq!(AgcPaymentStatusResponse { position_list: 2, ..Default::default() }.encode_to_vec(), vec![0x68, 2]);
    }

    /// Story 16.6: the report says whose word it is and what the node showed. Scripted wire (no socket): an included, deep, `This` answer; evidence asked only
    /// AFTER the verdict is a decision; an answer that moved between the two asks is not believed.
    #[test]
    fn an_inclusion_report_asks_for_evidence_only_once_decided_and_refuses_an_answer_that_moved() {
        use prost::Message;
        use std::sync::{Arc, Mutex};
        let asked: Arc<Mutex<Vec<bool>>> = Arc::default();
        let log = asked.clone();
        let wire = vec![0x11u8; crate::pair_pay::WIRE_LEN];
        let evidence = evidence::forge_for_test(evidence::network_byte(agc_constants::Network::MainNet), &wire, 0, 2);
        let served = evidence.clone();
        let t = GrpcTransport::scripted(Box::new(move |_, bytes| {
            let r = AgcPaymentStatusRequest::decode(bytes).unwrap();
            log.lock().unwrap().push(r.with_evidence);
            let mut out = AgcPaymentStatusResponse { state: 2, included_height: 7, tip_height: 5_000, safe_depth: 1_440, spent_by: 1, ..Default::default() };
            if r.with_evidence {
                out.block_hash = served.block_hash.to_vec();
                out.header = served.header.clone();
                out.payment_ids = served.payment_ids.clone();
                out.coinbase = served.coinbase.clone();
                out.list_roots = served.list_roots.clone();
                out.position = served.position;
            }
            Ok(out.encode_to_vec())
        }));
        let claim = t.inclusion_report(&wire).unwrap();
        assert_eq!(claim.inclusion, Inclusion::Included);
        assert_eq!((claim.height, claim.depth(), claim.needed_depth), (Some(7), Some(4_993), Some(1_440)));
        assert!(matches!(claim.evidence, EvidenceState::Consistent(..)), "{:?}", claim.evidence);
        assert_eq!(*asked.lock().unwrap(), vec![false, true], "the plain status first, the evidence only once it is a decision");
        // A shallow answer is not a decision: no evidence is asked for.
        let shallow = GrpcTransport::scripted(Box::new(|_, _| {
            Ok(AgcPaymentStatusResponse { state: 2, included_height: 7, tip_height: 9, safe_depth: 1_440, spent_by: 1, ..Default::default() }.encode_to_vec())
        }));
        let c = shallow.inclusion_report(&wire).unwrap();
        assert_eq!((c.inclusion, c.evidence), (Inclusion::NotYet, EvidenceState::NotOffered));
        // An answer that changes between the two asks (a reorganisation, or a node that lies inconsistently) is refused.
        let flips = Arc::new(Mutex::new(0u32));
        let moving = GrpcTransport::scripted(Box::new(move |_, bytes| {
            let r = AgcPaymentStatusRequest::decode(bytes).unwrap();
            let state = if r.with_evidence { 1 } else { 2 };
            *flips.lock().unwrap() += 1;
            Ok(AgcPaymentStatusResponse { state, included_height: if state == 2 { 7 } else { 0 }, tip_height: 5_000, safe_depth: 1_440, spent_by: 1, ..Default::default() }.encode_to_vec())
        }));
        assert!(matches!(moving.inclusion_report(&wire), Err(TransportError::Protocol(_))));
        // Story 21.4: so is one whose tip falls, between the two asks, below the depth the verdict rested on.
        let sinking = GrpcTransport::scripted(Box::new(|_, bytes| {
            let tip_height = if AgcPaymentStatusRequest::decode(bytes).unwrap().with_evidence { 9 } else { 5_000 };
            Ok(AgcPaymentStatusResponse { state: 2, included_height: 7, tip_height, safe_depth: 1_440, spent_by: 1, ..Default::default() }.encode_to_vec())
        }));
        assert!(matches!(sinking.inclusion_report(&wire), Err(TransportError::Protocol(_))));
    }

    #[test]
    fn a_spent_by_the_wallet_does_not_know_is_a_protocol_error() {
        let r = |spent_by| AgcPaymentStatusResponse { state: 2, included_height: 100, tip_height: 200, safe_depth: 720, spent_by, ..Default::default() };
        assert_eq!(decode_status(r(0)).unwrap().spent_by, SpentBy::NotAsked);
        assert_eq!(decode_status(r(1)).unwrap().spent_by, SpentBy::This);
        assert_eq!(decode_status(r(2)).unwrap().spent_by, SpentBy::Other);
        assert_eq!(decode_status(r(3)).unwrap().spent_by, SpentBy::Unknown);
        for bad in [4, -1] {
            assert!(matches!(decode_status(r(bad)), Err(TransportError::Protocol(_))), "{bad}");
        }
    }

    fn msg_block(height: u64) -> AgcPublicBlock {
        AgcPublicBlock {
            height,
            hash: vec![height as u8; 32],
            prev_hash: vec![height.wrapping_sub(1) as u8; 32],
            epoch: 3,
            first_index: height,
            output_count: 1,
            notes: vec![AgcPublicNoteMsg { leaf_index: height, pk: vec![1; 32], amount: 9, r: vec![2; 32], stamp: 3, commitment: vec![4; 32], tag_field: vec![0; 32] }],
        }
    }

    fn page(tip_height: u64, blocks: Vec<AgcPublicBlock>) -> AgcPublicNotesResponse {
        AgcPublicNotesResponse { tip_height, tip_hash: vec![7; 32], max_range: 256, blocks, tip_note_root: vec![8; 32], ..Default::default() }
    }

    #[test]
    fn a_public_notes_answer_is_checked_before_it_is_believed() {
        let ok = decode_public_notes(5, 8, page(100, vec![msg_block(5), msg_block(6)])).unwrap();
        assert_eq!((ok.tip.height, ok.max_range, ok.blocks.len()), (100, 256, 2));
        assert_eq!((ok.blocks[1].meta.height, ok.blocks[1].notes[0].leaf_index, ok.blocks[1].notes[0].amount), (6, 6, 9));
        assert!(decode_public_notes(0, 0, page(100, vec![])).unwrap().blocks.is_empty(), "an empty range is the tip read");
        let bad = |r: AgcPublicNotesResponse| matches!(decode_public_notes(5, 8, r), Err(TransportError::Protocol(_)));
        assert!(bad(page(100, vec![msg_block(5), msg_block(7)])), "a gap");
        assert!(bad(page(100, vec![msg_block(6)])), "not the first asked");
        assert!(bad(page(100, vec![msg_block(5), msg_block(6), msg_block(7), msg_block(8)])), "more than were asked");
        assert!(bad(page(5, vec![msg_block(5), msg_block(6)])), "above the node's own tip");
        let mut short = msg_block(5);
        short.hash.pop();
        assert!(bad(page(100, vec![short])), "a 31-byte hash");
        let mut short_pk = msg_block(5);
        short_pk.notes[0].pk = vec![1; 33];
        assert!(bad(page(100, vec![short_pk])), "a 33-byte key");
        let mut r = page(100, vec![]);
        r.tip_hash = vec![1; 5];
        assert!(bad(r), "a short tip hash");
        let mut zero = page(100, vec![msg_block(5)]);
        zero.max_range = 0;
        assert!(bad(zero), "a node that serves ranges of 0 blocks");
        // Story 3.7: the tip's note root is 32 bytes, or absent (an older node); any other length is a broken node.
        assert_eq!(ok.tip_note_root, Some([8; 32]));
        let mut older = page(100, vec![]);
        older.tip_note_root = vec![];
        assert_eq!(decode_public_notes(0, 0, older).unwrap().tip_note_root, None);
        let mut short_root = page(100, vec![]);
        short_root.tip_note_root = vec![8; 31];
        assert!(matches!(decode_public_notes(0, 0, short_root), Err(TransportError::Protocol(_))), "a 31-byte note root");
    }

    #[test]
    fn the_chain_source_serves_encrypted_outputs_and_a_node_that_is_not_there_is_an_error_never_an_empty_chain() {
        let mut src = GrpcChainSource::new("127.0.0.1:1").unwrap();
        assert!(src.serves_encrypted_outputs());
        assert!(src.tip().is_err());
        assert!(src.block_meta(1).is_err());
        assert!(src.compact_outputs(1).is_err());
        assert!(src.full_outputs(1, &[0]).is_err());
    }

    fn enc_block(height: u64) -> AgcEncryptedBlockMsg {
        AgcEncryptedBlockMsg {
            height,
            hash: vec![height as u8; 32],
            first_index: 3 * height,
            output_count: 3,
            outputs: vec![
                AgcEncryptedOutputMsg { offset: 1, tag: 200, trailer: vec![7; crate::pair::TRAILER_LEN] },
                AgcEncryptedOutputMsg { offset: 2, tag: 3, trailer: vec![] },
            ],
            nullifiers: vec![vec![6; 32]],
        }
    }

    /// A block of `leaves` leaves from leaf 1000: a public note at each offset in `public`, and the rest encrypted outputs, consecutive pairs being one payment's two
    /// outputs, the first of each pair carrying a handshake trailer (the pair's number in every byte) as a first payment's slot 0 output does.
    fn mixed_block(leaves: u32, public: &[u32]) -> (PublicBlock, EncryptedBlock) {
        let meta = BlockMeta { height: 9, hash: [9; 32], prev_hash: [8; 32], epoch: 0, first_index: 1_000, output_count: leaves };
        let notes = public
            .iter()
            .map(|&o| PublicNote { leaf_index: 1_000 + u64::from(o), pk: [1; 32], amount: 5, r: [2; 32], stamp: 0, commitment: [3; 32] })
            .collect();
        let outputs = (0..leaves)
            .filter(|o| !public.contains(o))
            .enumerate()
            .map(|(rank, offset)| EncryptedOutput {
                offset,
                tag: [0, 0, 0, offset as u8],
                trailer: (rank % 2 == 0).then(|| Box::new([10 + (rank / 2) as u8; crate::pair::TRAILER_LEN])),
            })
            .collect();
        (PublicBlock { meta, notes }, EncryptedBlock { height: 9, hash: [9; 32], first_index: 1_000, output_count: leaves, outputs, nullifiers: Vec::new() })
    }

    /// ⭐ **Story 14.8 review, as Story 24.7a moves it: the slot (0 or 1) the gRPC source derives from leaf order.** A block with a public note first and two
    /// payments after it yields slots 0, 1, 0, 1 on the four encrypted leaves (the second payment starting again at 0), the public leaf is marked not encrypted; an
    /// odd count, a handshake trailer on a slot 1 output (a misaligned run), an offset past the block and two outputs at one offset are refused as a source that
    /// contradicts itself.
    #[test]
    fn the_source_derives_each_outputs_index_from_leaf_order_and_refuses_a_misaligned_block() {
        let (public, enc) = mixed_block(5, &[0]);
        let leaves = leaves_of_block(9, &public, &enc).expect("a well-formed block");
        assert_eq!(leaves.len(), 5);
        assert!(!leaves[0].encrypted && leaves[0].trailer.is_none(), "the public note's leaf");
        assert_eq!(leaves[1..].iter().map(|l| l.slot).collect::<Vec<_>>(), vec![0, 1, 0, 1], "slot 0, slot 1, slot 0, slot 1");
        assert_eq!(leaves[1..].iter().map(|l| l.tag).collect::<Vec<_>>(), vec![[0, 0, 0, 1], [0, 0, 0, 2], [0, 0, 0, 3], [0, 0, 0, 4]], "each leaf keeps its own tag");
        assert_eq!((leaves[1].trailer.as_deref().map(|t| t[0]), leaves[2].trailer.is_none()), (Some(10), true), "the first payment's trailer is on its slot 0 output");
        assert_eq!((leaves[3].trailer.as_deref().map(|t| t[0]), leaves[4].trailer.is_none()), (Some(11), true), "the second payment's trailer is on its slot 0 output");
        // Public notes at both ends of the payment run: the parity is over the encrypted outputs only.
        let (public, enc) = mixed_block(6, &[0, 5]);
        let idx: Vec<u8> = leaves_of_block(9, &public, &enc).unwrap()[1..5].iter().map(|l| l.slot).collect();
        assert_eq!(idx, vec![0, 1, 0, 1]);

        let refused = |public: &PublicBlock, enc: &EncryptedBlock, why: &str| {
            let e = leaves_of_block(9, public, enc).expect_err(why);
            assert!(e.0.contains("block 9"), "{why}: {e}");
        };
        let (public, mut enc) = mixed_block(5, &[0]);
        enc.outputs.pop();
        let mut public_odd = public.clone();
        public_odd.notes.push(PublicNote { leaf_index: 1_004, pk: [1; 32], amount: 5, r: [2; 32], stamp: 0, commitment: [3; 32] });
        refused(&public_odd, &enc, "an odd count of encrypted outputs");
        let (public, mut enc) = mixed_block(5, &[0]);
        enc.outputs[1].trailer = Some(Box::new([99; crate::pair::TRAILER_LEN]));
        refused(&public, &enc, "a handshake trailer on a payment's second output");
        let (public, mut enc) = mixed_block(5, &[0]);
        enc.outputs[3].offset = 7;
        refused(&public, &enc, "an offset past the block's leaves");
        let (public, mut enc) = mixed_block(5, &[0]);
        enc.outputs[1].offset = 1;
        refused(&public, &enc, "two outputs at one offset");
        let (public, mut enc) = mixed_block(5, &[0]);
        enc.hash = [7; 32];
        refused(&public, &enc, "the two reads are not the same block");
    }

    fn enc_page(tip_height: u64, blocks: Vec<AgcEncryptedBlockMsg>, next_height: u64) -> AgcEncryptedOutputsResponse {
        AgcEncryptedOutputsResponse { tip_height, tip_hash: vec![7; 32], max_range: 32, blocks, next_height, next_cursor: None, ..Default::default() }
    }

    #[test]
    fn an_encrypted_outputs_answer_is_checked_before_it_is_believed() {
        let ok = decode_encrypted_outputs(5, 8, None, enc_page(100, vec![enc_block(5), enc_block(6)], 7)).unwrap();
        assert_eq!((ok.tip.height, ok.max_range, ok.next_height, ok.next_cursor, ok.blocks.len()), (100, 32, 7, None, 2));
        assert_eq!((ok.blocks[1].height, ok.blocks[1].outputs[0].offset, ok.blocks[1].outputs[0].tag), (6, 1, 200u32.to_be_bytes()));
        let short = decode_encrypted_outputs(5, 8, None, enc_page(100, vec![enc_block(5)], 6)).unwrap();
        assert_eq!(short.blocks.len(), 1, "a node may stop short of the range (its byte bound) and say where");
        assert!(decode_encrypted_outputs(0, 0, None, enc_page(100, vec![], 0)).unwrap().blocks.is_empty());
        let bad = |r: AgcEncryptedOutputsResponse| matches!(decode_encrypted_outputs(5, 8, None, r), Err(TransportError::Protocol(_)));
        assert!(bad(enc_page(100, vec![enc_block(5), enc_block(7)], 7)), "a gap");
        assert!(bad(enc_page(100, vec![enc_block(6)], 7)), "not the first asked");
        assert!(bad(enc_page(100, vec![enc_block(5), enc_block(6), enc_block(7), enc_block(8)], 9)), "more than were asked");
        assert!(bad(enc_page(5, vec![enc_block(5), enc_block(6)], 7)), "above the node's own tip");
        assert!(bad(enc_page(100, vec![enc_block(5), enc_block(6)], 8)), "a next height that is not where the blocks end");
        let mut gap = enc_block(6);
        gap.first_index += 1;
        assert!(bad(enc_page(100, vec![enc_block(5), gap], 7)), "leaf spans must be contiguous");
        let mut dup = enc_block(5);
        dup.outputs[1].offset = 1;
        assert!(bad(enc_page(100, vec![dup], 6)), "offsets strictly increasing");
        let mut outside = enc_block(5);
        outside.outputs[1].offset = 3;
        assert!(bad(enc_page(100, vec![outside], 6)), "an offset past the block's leaves");
        let mut trailer = enc_block(5);
        trailer.outputs[0].trailer.pop();
        assert!(bad(enc_page(100, vec![trailer], 6)), "a 799-byte handshake trailer");
        let mut huge = enc_block(5);
        huge.output_count = u32::MAX;
        assert!(bad(enc_page(100, vec![huge], 6)), "a block that claims more leaves than a block can hold");
        // Story 21.19 (I/O row N5): a nullifier of another width, and more or fewer than the block's two outputs (one payment) can publish.
        assert_eq!(ok.blocks[0].nullifiers, vec![[6u8; 32]]);
        let listing = |n: Vec<Vec<u8>>| {
            let mut b = enc_block(5);
            b.nullifiers = n;
            enc_page(100, vec![b], 6)
        };
        for width in [31, 33, 0] {
            assert!(bad(listing(vec![vec![6; width]])), "a {width}-byte nullifier");
        }
        assert_eq!(decode_encrypted_outputs(5, 8, None, listing(vec![vec![6; 32], vec![7; 32]])).unwrap().blocks[0].nullifiers.len(), 2, "one two-input payment");
        assert!(bad(listing(vec![vec![6; 32]; 3])), "more nullifiers than outputs");
        let mut four = enc_block(5);
        four.output_count = 5;
        four.outputs.extend([3, 4].map(|offset| AgcEncryptedOutputMsg { offset, tag: 1, trailer: vec![] }));
        assert!(bad(enc_page(100, vec![four], 6)), "one nullifier cannot cover two payments");
        let mut bare = enc_block(5);
        bare.output_count = 3;
        bare.outputs.clear();
        assert!(bad(enc_page(100, vec![bare], 6)), "a nullifier in a block with no payment");
        assert!(decode_encrypted_outputs(5, 8, None, listing(vec![])).unwrap().blocks[0].nullifiers.is_empty(), "none: an older node, refused where the block is read");
        // Story 24.7a (D-910): no count of outputs bounds an answer, only encoded bytes, and a node's old `max_outputs` (field 4, set or not) is not read.
        assert!(decode_encrypted_outputs(5, 8, None, enc_page(100, vec![enc_block(5), enc_block(6)], 7)).is_ok());
    }

    #[test]
    fn a_ciphertexts_answer_is_checked_before_it_is_believed() {
        let out = |offset: u32| AgcCiphertextMsg { offset, commitment: vec![offset as u8; 32], ciphertext: vec![9; CT_LEN] };
        let page = |height, outputs| AgcCiphertextsResponse { height, hash: vec![4; 32], max_positions: 4_096, outputs, ..Default::default() };
        let ok = decode_ciphertexts(6, &[2, 1], page(6, vec![out(2), out(1)])).unwrap();
        assert_eq!((ok.max_positions, ok.outputs.len(), ok.outputs[0].commitment[0]), (4_096, 2, 2), "in the order asked");
        let bad = |r: AgcCiphertextsResponse| matches!(decode_ciphertexts(6, &[2, 1], r), Err(TransportError::Protocol(_)));
        assert!(bad(page(7, vec![out(2), out(1)])), "another block");
        assert!(bad(page(6, vec![out(1), out(2)])), "another order");
        assert!(bad(page(6, vec![out(2)])), "fewer than asked");
        assert!(bad(page(6, vec![out(2), out(1), out(1)])), "more than asked");
        let mut short = out(1);
        short.ciphertext.pop();
        assert!(bad(page(6, vec![out(2), short])), "a 55-byte ciphertext");
        let mut c = out(2);
        c.commitment.push(0);
        assert!(bad(page(6, vec![c, out(1)])), "a 33-byte commitment");
        let mut zero = page(6, vec![out(2), out(1)]);
        zero.max_positions = 0;
        assert!(bad(zero));
    }

    fn pub_block(height: u64, prev: u8, first_index: u64, count: u32) -> PublicBlock {
        PublicBlock {
            meta: BlockMeta { height, hash: [height as u8; 32], prev_hash: [prev; 32], epoch: 0, first_index, output_count: count },
            notes: Vec::new(),
        }
    }

    /// Story 9.5 review: heights at the end of the u64 range are refused or ignored, never wrapped.
    #[test]
    fn heights_at_the_end_of_the_range_do_not_overflow() {
        let mut last = enc_block(0);
        last.height = u64::MAX;
        let r = enc_page(u64::MAX, vec![last], 0);
        assert!(matches!(decode_encrypted_outputs(u64::MAX, u64::MAX, None, r), Err(TransportError::Protocol(_))), "a next height past the last");
        let mut src = GrpcChainSource::new("127.0.0.1:1").unwrap();
        src.link = Some((u64::MAX, [1; 32], 0));
        src.check_window(&[pub_block(0, 0, 0, 1)]).unwrap();
    }

    /// DW-356: the first block of a new window must follow the last block of the one before, and the block at the tip's height must be
    /// the tip. A reorganisation between two window reads cannot slip a block of the other chain in.
    #[test]
    fn a_window_is_tied_to_the_one_before_it_and_to_the_tip() {
        let mut src = GrpcChainSource::new("127.0.0.1:1").unwrap();
        src.tip = Some(Tip { height: 10, hash: [10; 32] });
        src.check_window(&[pub_block(4, 3, 0, 2), pub_block(5, 4, 2, 1)]).unwrap();
        assert_eq!(src.link, Some((5, [5; 32], 3)));
        // Block 6 follows block 5: fine.
        src.check_window(&[pub_block(6, 5, 3, 2)]).unwrap();
        // After a reorg the next window's first block names another parent.
        src.link = Some((6, [6; 32], 5));
        assert!(src.check_window(&[pub_block(7, 99, 5, 1)]).unwrap_err().0.contains("changed under the scan"));
        // Or starts at another leaf.
        src.link = Some((6, [6; 32], 5));
        assert!(src.check_window(&[pub_block(7, 6, 6, 1)]).unwrap_err().0.contains("changed under the scan"));
        // A walk downwards (a window that does not start right after the link) is not a link.
        src.link = Some((20, [20; 32], 50));
        src.check_window(&[pub_block(3, 2, 0, 1)]).unwrap();
        // The block at the tip's height must be the tip.
        src.link = None;
        assert!(src.check_window(&[pub_block(10, 9, 0, 0)]).is_ok());
        let mut other = pub_block(10, 9, 0, 0);
        other.meta.hash = [77; 32];
        assert!(src.check_window(&[other]).unwrap_err().0.contains("not the tip"));
    }

    #[test]
    fn two_public_note_blocks_in_one_page_must_chain() {
        let mut second = msg_block(6);
        second.prev_hash = vec![99; 32];
        assert!(matches!(decode_public_notes(5, 8, page(100, vec![msg_block(5), second])), Err(TransportError::Protocol(_))), "a wrong parent");
        let mut third = msg_block(6);
        third.first_index += 1;
        assert!(matches!(decode_public_notes(5, 8, page(100, vec![msg_block(5), third])), Err(TransportError::Protocol(_))), "a leaf gap");
    }

    /// Story 16.38: block 0 lists no leaf but the network's first leaf is index 0, so block 1 starts at leaf 1 (accepted) and at leaf 0 is a protocol error, in both reads.
    #[test]
    fn a_page_across_the_genesis_must_start_block_one_at_the_networks_first_leafs_successor() {
        let pub_pair = |first_of_one: u64| {
            let genesis = AgcPublicBlock { height: 0, hash: vec![0; 32], prev_hash: vec![0; 32], epoch: 0, first_index: 0, output_count: 0, notes: vec![] };
            let one = AgcPublicBlock { height: 1, hash: vec![1; 32], prev_hash: vec![0; 32], epoch: 0, first_index: first_of_one, output_count: 0, notes: vec![] };
            page(10, vec![genesis, one])
        };
        assert_eq!(decode_public_notes(0, 2, pub_pair(1)).unwrap().blocks.len(), 2, "block 1 at leaf 1 follows the genesis");
        assert!(matches!(decode_public_notes(0, 2, pub_pair(0)), Err(TransportError::Protocol(_))), "block 1 at leaf 0 would overlap the network's first leaf");
        let enc_pair = |first_of_one: u64| {
            let genesis = AgcEncryptedBlockMsg { height: 0, hash: vec![0; 32], first_index: 0, output_count: 0, outputs: vec![], nullifiers: vec![] };
            let one = AgcEncryptedBlockMsg { height: 1, hash: vec![1; 32], first_index: first_of_one, output_count: 0, outputs: vec![], nullifiers: vec![] };
            enc_page(10, vec![genesis, one], 2)
        };
        assert_eq!(decode_encrypted_outputs(0, 2, None, enc_pair(1)).unwrap().blocks.len(), 2);
        assert!(matches!(decode_encrypted_outputs(0, 2, None, enc_pair(0)), Err(TransportError::Protocol(_))));
    }

    /// Story 21.6 (I/O row T3, by arithmetic and by real encoding): the largest answers the node bounds are inside the decode limit, the largest one is
    /// accepted by the reader, and the deadline leaves it time to arrive on the slowest link after the connect and the node's own work.
    #[test]
    fn story_21_6_the_largest_honest_answer_fits_the_limit_and_arrives_within_the_deadline() {
        use prost::Message;
        let ceiling = phase1_math::BLOCK_CEILING_BYTES as usize;
        // Story 21.19: the block that makes the longest answer is full of two-input payments (two nullifiers each). One full of one-input payments has
        // the most outputs; both are encoded below.
        assert_eq!(2 * (ceiling / crate::pair_pay::WIRE_LEN), 89_358);
        let outputs = 2 * (ceiling / crate::pair_pay::WIRE_LEN_TWO);
        assert_eq!(outputs, 84_626);
        // The longest encoding of every field: offsets of three varint bytes (the last `outputs` of the widest block this wallet reads) and a tag of 255.
        let first = MAX_BLOCK_LEAVES - outputs as u32;
        let block = AgcEncryptedBlockMsg {
            height: u64::MAX - 1,
            hash: vec![0xFF; 32],
            first_index: u64::MAX / 2,
            output_count: MAX_BLOCK_LEAVES,
            outputs: (first..MAX_BLOCK_LEAVES).map(|offset| AgcEncryptedOutputMsg { offset, tag: 255, trailer: vec![] }).collect(),
            nullifiers: vec![vec![0xFF; 32]; outputs],
        };
        let one_input = {
            let outputs = 2 * (ceiling / crate::pair_pay::WIRE_LEN);
            AgcEncryptedBlockMsg {
                outputs: (MAX_BLOCK_LEAVES - outputs as u32..MAX_BLOCK_LEAVES).map(|offset| AgcEncryptedOutputMsg { offset, tag: 255, trailer: vec![] }).collect(),
                nullifiers: vec![vec![0xFF; 32]; outputs / 2],
                ..block.clone()
            }
        };
        let reply = AgcEncryptedOutputsResponse {
            tip_height: u64::MAX,
            tip_hash: vec![0xFF; 32],
            max_range: u64::MAX,
            blocks: vec![block],
            next_height: u64::MAX,
            next_cursor: None, ..Default::default()
        };
        let size = reply.encoded_len();
        let one_input_size = AgcEncryptedOutputsResponse { blocks: vec![one_input], ..reply.clone() }.encoded_len();
        assert!(one_input_size < size, "the two-input block makes the longer answer: {one_input_size} B against {size} B");
        assert!(size as u128 <= outputs as u128 / 2 * TWO_INPUT_ANSWER_BYTES + ANSWER_FIXED_BYTES, "{size} B");
        // Story 24.7a (D-910): the longest honest block of repeat payments is one page, and a page is under the per-page bound, itself inside the decode limit.
        assert!(size > 3_500_000 && size <= MAX_PASS_ONE_PAGE_BYTES && MAX_PASS_ONE_PAGE_BYTES < MAX_ANSWER_BYTES, "{size} B");
        // The node's `MAX_GRPC_MESSAGE_SIZE`, its encoding limit: a copy on purpose (this crate imports nothing from the node), which `agc_node`'s
        // constants test holds to be no smaller than what this wallet reads.
        assert!(MAX_ANSWER_BYTES <= 8 * 1024 * 1024);
        assert_eq!(decode_encrypted_outputs(u64::MAX - 1, u64::MAX, None, reply).unwrap().blocks[0].outputs.len(), outputs);
        // Two more of the bounded answers: a page of city counters, encoded at its worst, and a status reply's evidence, estimated from its caps. (The term
        // reply and the pass-2 read are not computed here.)
        let longest = u128::MAX.to_string();
        let city = AgcCityCounterResponse {
            demurrage_in: longest.clone(),
            outflow: longest.clone(),
            epoch_cap: longest.clone(),
            claimed_in_epoch: longest.clone(),
            cap_open: true,
            cap_epoch: u32::MAX,
            available: longest,
        };
        let page = AgcCityCountersResponse {
            tip_height: u64::MAX,
            tip_hash: vec![0xFF; 32],
            total_cities: u32::MAX,
            page_size: u32::MAX,
            page: u32::MAX,
            cities: vec![city; MAX_CITY_PAGE_SIZE as usize], ..Default::default()
        };
        assert!(page.encoded_len() < 1_000_000, "a counter page is {} B", page.encoded_len());
        assert!(evidence::MAX_HEADER_BYTES + 32 * (ceiling / crate::pair_pay::WIRE_LEN) + 1_024 < MAX_ANSWER_BYTES);
        // The deadline: connect, the node's work, then the whole limit at the slowest link.
        let transfer = Duration::from_secs_f64(MAX_ANSWER_BYTES as f64 * 8.0 / SLOWEST_LINK_BITS_PER_SEC as f64);
        assert!(CALL_DEADLINE >= CONNECT_TIMEOUT + NODE_WORK_ALLOWANCE + transfer, "{CALL_DEADLINE:?} against {transfer:?} of transfer");
        assert_eq!(CALL_DEADLINE, Duration::from_secs(91));
        assert_eq!(GrpcTransport::new("127.0.0.1:1").unwrap().deadline, CALL_DEADLINE, "a transport nobody shortened holds the real deadline");
    }

    /// Story 21.6 (I/O rows L2, L3): the address dialled, whatever the system's resolver would have said. Only the name `localhost` is rewritten.
    #[test]
    fn story_21_6_only_the_name_localhost_is_rewritten_to_the_literal_address() {
        let dial = |node: &str| GrpcTransport::new_with(node, true).unwrap().dial;
        assert_eq!(dial("localhost:18142"), "http://127.0.0.1:18142/");
        assert_eq!(dial("LOCALHOST:1"), "http://127.0.0.1:1/");
        assert_eq!(dial("http://LocalHost:1/"), "http://127.0.0.1:1/");
        assert_eq!(dial("localhost"), "http://127.0.0.1/");
        assert_eq!(dial("localhost@localhost:7"), "http://127.0.0.1:7/");
        for as_typed in ["127.0.0.1:1", "127.8.8.8:1", "[::1]:1", "localhost.example.org:1", "example.org:1"] {
            assert_eq!(dial(as_typed), format!("http://{as_typed}"));
        }
        // A user part is dropped for every host, from the address dialled and from the node's name.
        let evil = GrpcTransport::new_with("localhost@evil:1", true).unwrap();
        assert_eq!((evil.dial.as_str(), evil.node_name().as_str()), ("http://evil:1/", "evil:1"));
        // The words still name the node as the user typed it.
        assert_eq!(GrpcTransport::new("localhost:18142").unwrap().node_name(), "localhost:18142");
        // Row L3: the loopback addresses are accepted as before, without `--allow-plaintext`.
        for loopback in ["127.0.0.1:1", "127.8.8.8:1", "[::1]:1", "LOCALHOST:1"] {
            assert!(GrpcTransport::new(loopback).is_ok(), "{loopback} is loopback");
        }
    }

    #[test]
    fn an_address_is_taken_with_or_without_a_scheme_and_a_malformed_one_is_refused() {
        assert!(GrpcTransport::new("127.0.0.1:18142").is_ok());
        assert!(GrpcTransport::new("http://127.0.0.1:18142").is_ok());
        assert!(matches!(GrpcTransport::new("not an address"), Err(TransportError::Unreachable(_))));
    }

    #[test]
    fn a_node_that_is_not_there_is_unreachable_never_a_verdict() {
        // Port 1 on loopback: nothing listens.
        let t = GrpcTransport::new("127.0.0.1:1").unwrap();
        assert!(matches!(t.submit(&[0u8; 6_920]), Err(TransportError::Unreachable(_))));
        assert!(matches!(t.is_included(&[0u8; 6_920]), Err(TransportError::Unreachable(_))));
        // Bytes that cannot hold a nullifier are refused before any connection is tried.
        assert!(matches!(t.is_included(&[0u8; 10]), Err(TransportError::Malformed(_))));
    }

    #[test]
    fn called_from_inside_a_runtime_it_refuses_instead_of_panicking() {
        let t = GrpcTransport::new("127.0.0.1:1").unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        let e = rt.block_on(async { t.submit(&[0u8; 6_920]) }).unwrap_err();
        assert!(matches!(&e, TransportError::Unreachable(m) if m.contains("async runtime")), "{e:?}");
    }

    // ---- Story 24.7a (D-910): pass 1 is read in PAGES; a block is checked only when it is whole -----------------------------------------------------------------

    /// A scripted chain of blocks of first payments: block `h` (from `FIRST`) holds `payments[h - FIRST]` of them, a payment's outputs at offsets `2j` and `2j + 1`,
    /// its trailer on the first, one nullifier each. `page` is the node under test: it gets the request and the number of this request.
    const FIRST: u64 = 5;

    fn chain_block(height: u64, payments: &[usize], from: usize, to: usize) -> AgcEncryptedBlockMsg {
        let n = payments[(height - FIRST) as usize];
        let first_index = 1 + 2 * payments[..(height - FIRST) as usize].iter().sum::<usize>() as u64;
        AgcEncryptedBlockMsg {
            height,
            hash: vec![height as u8; 32],
            first_index,
            output_count: 2 * n as u32,
            outputs: (from..to)
                .flat_map(|j| {
                    [
                        AgcEncryptedOutputMsg { offset: 2 * j as u32, tag: j as u32, trailer: vec![j as u8; crate::pair::TRAILER_LEN] },
                        AgcEncryptedOutputMsg { offset: 2 * j as u32 + 1, tag: !(j as u32), trailer: vec![] },
                    ]
                })
                .collect(),
            nullifiers: (from..to).map(|j| vec![j as u8; 32]).collect(),
        }
    }

    /// The honest page of `per_page` payments: from the request's cursor (or its first block's start), across blocks, ending inside a block when the count falls
    /// there, with the cursor that says so.
    fn honest_page(payments: &[usize], per_page: usize, req: &AgcEncryptedOutputsRequest) -> AgcEncryptedOutputsResponse {
        let tip = FIRST + payments.len() as u64 - 1;
        let (mut height, mut from, mut room) = (req.start_height, req.cursor.as_ref().map_or(0, |c| c.payment_index as usize), per_page);
        let (mut blocks, mut next_cursor) = (Vec::new(), None);
        while height <= tip && height < req.end_height && room > 0 {
            let n = payments[(height - FIRST) as usize];
            let take = (n - from).min(room);
            blocks.push(chain_block(height, payments, from, from + take));
            room -= take;
            if from + take < n {
                next_cursor = Some(AgcPassOneCursorMsg { height, payment_index: (from + take) as u32 });
                break;
            }
            height += 1;
            from = 0;
        }
        let next_height = next_cursor.as_ref().map_or(height, |c| c.height);
        AgcEncryptedOutputsResponse { tip_height: tip, tip_hash: vec![7; 32], max_range: 32, blocks, next_height, next_cursor, ..Default::default() }
    }

    type Seen = std::sync::Arc<std::sync::Mutex<Vec<Option<(u64, u32)>>>>;

    /// A chain source whose node is `page(request, nth request)`; the cursors it was sent are in the returned log.
    fn paged_source(page: impl Fn(&AgcEncryptedOutputsRequest, usize) -> AgcEncryptedOutputsResponse + Send + Sync + 'static) -> (GrpcChainSource, Seen) {
        let seen: Seen = Default::default();
        let log = seen.clone();
        let wire: ScriptedWire = Box::new(move |_, body| {
            let req = AgcEncryptedOutputsRequest::decode(body).expect("a request");
            let mut log = log.lock().unwrap();
            log.push(req.cursor.as_ref().map(|c| (c.height, c.payment_index)));
            Ok(page(&req, log.len() - 1).encode_to_vec())
        });
        let mut source = GrpcChainSource::from_transport(GrpcTransport::scripted(wire));
        // Story 22.9: a first read starts at the window that holds its height; these chains begin at `FIRST`, so the read is one that goes on forward from there.
        source.enc_next = Some(FIRST);
        (source, seen)
    }

    /// ⭐ A block that spans three pages is read through its cursors and put together whole: every output and nullifier once, in order; the blocks after it that the
    /// last page carried are kept, and the partial block at the end of that page waits for its own height and is asked for from where it stopped.
    #[test]
    fn story_24_7a_a_block_in_pages_is_put_together_whole_and_a_partial_tail_waits_for_its_height() {
        let chain = vec![7usize, 3, 4];
        let (mut src, seen) = paged_source(move |req, _| honest_page(&chain, 3, req));
        let b = src.load_encrypted(5).unwrap().clone();
        assert_eq!((b.height, b.output_count, b.outputs.len(), b.nullifiers.len()), (5, 14, 14, 7));
        assert!(b.outputs.iter().enumerate().all(|(k, o)| o.offset == k as u32 && o.trailer.is_some() == (k % 2 == 0)), "in order, trailers on slot 0");
        assert_eq!(b.nullifiers, (0..7u8).map(|j| [j; 32]).collect::<Vec<_>>());
        assert_eq!(*seen.lock().unwrap(), vec![None, Some((5, 3)), Some((5, 6))], "the cursors the wallet sent: each the previous page's");
        // The last page held block 5's seventh payment and then two payments of block 6 (a partial tail): kept, not in the window.
        assert!(!src.enc_window.contains_key(&6) && src.enc_partial.as_ref().map(|(b, n)| (b.height, *n)) == Some((6, 2)));
        let c = src.load_encrypted(6).unwrap().clone();
        assert_eq!((c.outputs.len(), c.nullifiers.len()), (6, 3));
        assert_eq!(seen.lock().unwrap().len(), 4, "block 6 cost one more request, from payment 2");
        assert_eq!(seen.lock().unwrap()[3], Some((6, 2)));
        assert_eq!(src.load_encrypted(7).unwrap().outputs.len(), 8);
        // A scan that ends and starts again forgets the tail.
        let (mut again, _) = paged_source(move |req, _| honest_page(&[7, 3, 4], 3, req));
        again.load_encrypted(5).unwrap();
        again.enc_partial = None;
        assert_eq!(again.load_encrypted(6).unwrap().outputs.len(), 6);
    }

    /// A page over the byte bound is refused, measured by `encoded_len` (the old static assertion, as a check on every page).
    #[test]
    fn story_24_7a_a_page_over_the_byte_bound_is_refused_by_its_encoded_length() {
        let mut big = enc_page(100, vec![enc_block(5)], 6);
        big.blocks[0].outputs[1].trailer = vec![1; MAX_PASS_ONE_PAGE_BYTES];
        assert!(big.encoded_len() > MAX_PASS_ONE_PAGE_BYTES);
        let e = decode_encrypted_outputs(5, 8, None, big).unwrap_err();
        assert!(matches!(&e, TransportError::Protocol(m) if m.contains("over the 4194304")), "{e:?}");
        assert!(decode_encrypted_outputs(5, 8, None, enc_page(100, vec![enc_block(5)], 6)).is_ok());
    }

    /// The lying node of Story 21.13, on the cursor: one that does not advance, one that skips a payment, one that repeats one, one that serves none.
    #[test]
    fn story_24_7a_a_cursor_that_does_not_advance_or_skips_or_repeats_is_refused() {
        let chain = [7usize, 3];
        let at = |h: u64, i: u32| Some(PassOneCursor { height: h, payment_index: i });
        let bad = |r: AgcEncryptedOutputsResponse, c: Option<PassOneCursor>| matches!(decode_encrypted_outputs(5, 8, c, r), Err(TransportError::Protocol(_)));
        let req = |c: Option<(u64, u32)>| AgcEncryptedOutputsRequest { start_height: 5, end_height: 8, cursor: c.map(|(height, payment_index)| AgcPassOneCursorMsg { height, payment_index }) };
        // Controls: honest pages decode, both the first (no cursor) and a continuation.
        let first = decode_encrypted_outputs(5, 8, None, honest_page(&chain, 3, &req(None))).unwrap();
        assert_eq!(first.next_cursor, at(5, 3));
        let next = decode_encrypted_outputs(5, 8, at(5, 3), honest_page(&chain, 3, &req(Some((5, 3))))).unwrap();
        assert_eq!(next.next_cursor, at(5, 6));
        // The cursor that comes back unchanged, or lower: the read cannot advance.
        for lie in [3u32, 0, 1] {
            let mut r = honest_page(&chain, 3, &req(Some((5, 3))));
            r.next_cursor = Some(AgcPassOneCursorMsg { height: 5, payment_index: lie });
            assert!(bad(r, at(5, 3)), "next_cursor {lie} after serving 3 payments from 3");
        }
        // A cursor that jumps over payments the page did not serve (a page dropped), or stops short of what it served (a payment repeated).
        for lie in [7u32, 99, 5] {
            let mut r = honest_page(&chain, 3, &req(Some((5, 3))));
            r.next_cursor = Some(AgcPassOneCursorMsg { height: 5, payment_index: lie });
            assert!(bad(r, at(5, 3)), "next_cursor {lie}");
        }
        let mut other_block = honest_page(&chain, 3, &req(None));
        other_block.next_cursor = Some(AgcPassOneCursorMsg { height: 6, payment_index: 3 });
        assert!(bad(other_block, None), "a cursor into a block the page did not stop in");
        let mut wrong_height = honest_page(&chain, 3, &req(None));
        wrong_height.next_height = 6;
        assert!(bad(wrong_height, None), "a partial block is the next height");
        // A page that serves nothing to a cursor, or a cursor with no payment in the block it stopped in.
        let mut nothing = honest_page(&chain, 3, &req(Some((5, 3))));
        nothing.blocks.clear();
        assert!(bad(nothing, at(5, 3)), "no block");
        let mut empty = honest_page(&chain, 3, &req(Some((5, 3))));
        empty.blocks[0].outputs.clear();
        empty.blocks[0].nullifiers.clear();
        assert!(bad(empty, at(5, 3)), "a block with no payment");
        let mut odd = honest_page(&chain, 3, &req(None));
        odd.blocks[0].outputs.pop();
        assert!(bad(odd, None), "a partial page of an odd count of outputs");
    }

    /// A node that drops a page, repeats one, or serves a payment out of place is detected where the pages are put together.
    #[test]
    fn story_24_7a_a_node_that_drops_or_repeats_a_page_is_detected() {
        let chain = vec![9usize];
        // Honest control.
        let c = chain.clone();
        let (mut ok, _) = paged_source(move |req, _| honest_page(&c, 3, req));
        assert_eq!(ok.load_encrypted(5).unwrap().outputs.len(), 18);
        // Drops page two: it answers the request for payments from 3 with the payments from 6, and says the cursor is 9 (consistent in itself).
        let c = chain.clone();
        let (mut drop, _) = paged_source(move |req, _| {
            let mut r = honest_page(&c, 3, req);
            if req.cursor.as_ref().is_some_and(|c| c.payment_index == 3) {
                r.blocks[0] = chain_block(5, &c, 6, 9);
                r.next_cursor = None;
                r.next_height = 6;
            }
            r
        });
        let e = drop.load_encrypted(5).unwrap_err();
        assert!(e.0.contains("skipped or repeated"), "{e}");
        // Repeats page one for the request for payments from 3.
        let c = chain.clone();
        let (mut repeat, _) = paged_source(move |req, _| {
            let mut r = honest_page(&c, 3, req);
            if req.cursor.is_some() {
                r.blocks[0] = chain_block(5, &c, 0, 3);
                r.next_cursor = Some(AgcPassOneCursorMsg { height: 5, payment_index: 6 });
            }
            r
        });
        assert!(repeat.load_encrypted(5).unwrap_err().0.contains("skipped or repeated"));
        // A block the node never finishes: the read stops at the page cap, not never.
        let (mut endless, seen) = paged_source(move |req, _| honest_page(&[1_000], 1, req));
        assert!(endless.load_encrypted(5).unwrap_err().0.contains("stalling"));
        assert_eq!(seen.lock().unwrap().len(), MAX_PAGES_PER_BLOCK, "and it stops asking at the cap");
    }

    /// A block that is not the same on every page (a reorg between two) is read again from its start; one that keeps changing stops the scan.
    #[test]
    fn story_24_7a_a_block_that_changes_between_pages_is_read_again_and_then_refused() {
        let chain = vec![9usize];
        // One reorg, then a settled chain: the block is read again from payment 0 and comes out whole, as the NEW block.
        let c = chain.clone();
        let (mut once, seen) = paged_source(move |req, n| {
            let mut r = honest_page(&c, 3, req);
            if n >= 1 {
                r.blocks.iter_mut().for_each(|b| b.hash = vec![0xAB; 32]);
            }
            r
        });
        let b = once.load_encrypted(5).unwrap().clone();
        assert_eq!((b.hash, b.outputs.len(), b.nullifiers.len()), ([0xAB; 32], 18, 9), "the whole block, of the chain that settled");
        assert_eq!(*seen.lock().unwrap(), vec![None, Some((5, 3)), None, Some((5, 3)), Some((5, 6))], "the second page differed: started again from the start");
        // The first index moves, or the leaf count: the same.
        for tweak in [0u8, 1] {
            let c = chain.clone();
            let (mut moved, _) = paged_source(move |req, n| {
                let mut r = honest_page(&c, 3, req);
                if n % 2 == 1 {
                    r.blocks.iter_mut().for_each(|b| if tweak == 0 { b.first_index += 1 } else { b.output_count += 2 });
                }
                r
            });
            let e = moved.load_encrypted(5).unwrap_err();
            assert!(e.0.contains("changed under the scan"), "{e}");
        }
        // A node that never settles: refused after the attempts, with the reads counted.
        let c = chain.clone();
        let (mut never, seen) = paged_source(move |req, n| {
            let mut r = honest_page(&c, 3, req);
            if req.cursor.is_some() {
                r.blocks.iter_mut().for_each(|b| b.hash = vec![100 + n as u8; 32]);
            }
            r
        });
        let e = never.load_encrypted(5).unwrap_err();
        assert!(e.0.contains("changed under the scan") && e.0.contains(&format!("{} reads", CHANGED_BLOCK_ATTEMPTS + 1)), "{e}");
        assert_eq!(seen.lock().unwrap().len(), 2 * (CHANGED_BLOCK_ATTEMPTS + 1), "two requests a read");
    }

    /// The counts of outputs and nullifiers are checked on the WHOLE block: a partial page may hold any consistent share, and a block whose total is wrong is
    /// refused when it completes, naming the block.
    #[test]
    fn story_24_7a_the_counts_are_checked_only_once_the_block_is_whole() {
        let chain = vec![6usize];
        let c = chain.clone();
        let (mut ok, _) = paged_source(move |req, _| {
            // The middle page lists no nullifier at all: a partial page is not judged on its own.
            let mut r = honest_page(&c, 2, req);
            if req.cursor.as_ref().is_some_and(|c| c.payment_index == 2) {
                r.blocks[0].nullifiers.clear();
            }
            r
        });
        // ... but the whole block lists 4 nullifiers for 12 outputs: fewer than one a payment pair needs (6): refused when it completes.
        let e = ok.load_encrypted(5).unwrap_err();
        assert!(e.0.contains("block 5") && e.0.contains("lists 4 nullifiers for 12 encrypted outputs"), "{e}");
        // A whole-block page is still judged at once, as before.
        let mut r = enc_page(100, vec![enc_block(5)], 6);
        r.blocks[0].nullifiers = vec![vec![6; 32]; 3];
        assert!(matches!(decode_encrypted_outputs(5, 8, None, r), Err(TransportError::Protocol(_))));
    }

    // ---- Story 22.10 (D-836, finding L15): the byte cap bounds what a block lists ---------------------------------------------------------------------------

    /// ⭐ A block put together from pages is held to the byte cap's bound on the JOIN, not only page by page: block 5 holds `max_encrypted_outputs() + 2` outputs in
    /// three pages, each well under the bound and the page limit, and the read is refused at the page that would pass it, naming the block and the count, before the
    /// block enters the window. Wrong behaviour this would let through: a node that floods a candidate address with sealed outputs one honest-looking page at a time.
    #[test]
    fn story_22_10_a_block_joined_across_pages_past_the_byte_cap_is_refused() {
        let payments = max_encrypted_outputs() / 2 + 1;
        let per_page = 15_000usize;
        let (mut src, seen) = paged_source(move |req, _| {
            let from = req.cursor.as_ref().map_or(0, |c| c.payment_index as usize);
            let take = per_page.min(payments - from);
            let block = AgcEncryptedBlockMsg {
                height: FIRST,
                hash: vec![FIRST as u8; 32],
                first_index: 1,
                output_count: 2 * payments as u32,
                outputs: (from..from + take)
                    .flat_map(|j| {
                        [
                            AgcEncryptedOutputMsg { offset: 2 * j as u32, tag: j as u32 + 1, trailer: vec![] },
                            AgcEncryptedOutputMsg { offset: 2 * j as u32 + 1, tag: !(j as u32), trailer: vec![] },
                        ]
                    })
                    .collect(),
                nullifiers: (from..from + take).map(|j| vec![j as u8; 32]).collect(),
            };
            let next_cursor = (from + take < payments).then(|| AgcPassOneCursorMsg { height: FIRST, payment_index: (from + take) as u32 });
            let next_height = if next_cursor.is_some() { FIRST } else { FIRST + 1 };
            AgcEncryptedOutputsResponse { tip_height: FIRST, tip_hash: vec![7; 32], max_range: 32, blocks: vec![block], next_height, next_cursor, ..Default::default() }
        });
        let e = src.load_encrypted(FIRST).unwrap_err();
        assert!(e.0.contains("block 5") && e.0.contains(&format!("{}", 2 * payments)) && e.0.contains("byte cap"), "{e}");
        assert_eq!(seen.lock().unwrap().len(), 3, "two pages were taken and the third refused at its join");
        assert!(!src.enc_window.contains_key(&FIRST), "the block never entered the window");
    }

    /// ⭐ The widest block the cap allows is accepted by the decoder, at both widths: `max_encrypted_outputs()` outputs of one-input payments and
    /// `2 * (ceiling / WIRE_LEN_TWO)` of two-input ones (the 21.6 figures, computed here from the constants), each with the nullifiers its payments publish; one
    /// output more, or one nullifier more than the cap allows, is refused. Wrong behaviour this would let through: a bound off by one, either way.
    #[test]
    fn story_22_10_the_widest_block_the_cap_allows_is_read() {
        let ceiling = phase1_math::BLOCK_CEILING_BYTES as usize;
        let (one, two) = (2 * (ceiling / crate::pair_pay::WIRE_LEN), 2 * (ceiling / crate::pair_pay::WIRE_LEN_TWO));
        assert_eq!((one, two), (89_358, 84_626));
        assert_eq!((one, two), (max_encrypted_outputs(), max_nullifiers()));
        let block = |outputs: usize, nullifiers: usize| AgcEncryptedBlockMsg {
            height: 5,
            hash: vec![5; 32],
            first_index: 1,
            output_count: MAX_BLOCK_LEAVES,
            outputs: (MAX_BLOCK_LEAVES - outputs as u32..MAX_BLOCK_LEAVES).map(|offset| AgcEncryptedOutputMsg { offset, tag: 255, trailer: vec![] }).collect(),
            nullifiers: vec![vec![0xFF; 32]; nullifiers],
        };
        let read = |outputs: usize, nullifiers: usize| decode_encrypted_outputs(5, 8, None, enc_page(100, vec![block(outputs, nullifiers)], 6));
        assert_eq!(read(one, one / 2).unwrap().blocks[0].outputs.len(), one, "one-input payments fill the ceiling");
        assert_eq!(read(two, two).unwrap().blocks[0].outputs.len(), two, "two-input payments fill it too");
        let e = read(one + 1, one / 2).unwrap_err();
        assert!(matches!(&e, TransportError::Protocol(m) if m.contains("block 5") && m.contains(&format!("{}", one + 1))), "{e:?}");
        // One nullifier more than any block can list, with no output listed at all (a node that sends the list alone).
        let e = read(0, two + 1).unwrap_err();
        assert!(matches!(&e, TransportError::Protocol(m) if m.contains("block 5") && m.contains(&format!("{}", two + 1))), "{e:?}");
    }

    /// ⭐ The encrypted bound is the byte cap and the total leaf bound stays: `max_encrypted_outputs()` is `2 * (ceiling / WIRE_LEN)` and nothing else; the flat
    /// `MAX_BLOCK_LEAVES` is not below it and still refuses a block that claims more TOTAL leaves (a public leaf can be as short as 67 B, so the byte cap alone does not
    /// bound the total). Wrong behaviour this would let through: the flat figure used for the encrypted outputs, or lowered to the byte cap's for the total.
    #[test]
    fn story_22_10_the_encrypted_bound_is_the_byte_cap_and_the_total_leaf_bound_stays() {
        assert_eq!(max_encrypted_outputs(), 2 * (phase1_math::BLOCK_CEILING_BYTES as usize / crate::pair_pay::WIRE_LEN));
        assert!(MAX_BLOCK_LEAVES as usize > max_encrypted_outputs());
        let claims = |leaves: u32| {
            let block = AgcEncryptedBlockMsg { height: 5, hash: vec![5; 32], first_index: 1, output_count: leaves, outputs: vec![], nullifiers: vec![] };
            decode_encrypted_outputs(5, 8, None, enc_page(100, vec![block], 6))
        };
        assert!(claims(MAX_BLOCK_LEAVES).is_ok(), "the total bound is the flat figure, inclusive");
        assert!(matches!(claims(MAX_BLOCK_LEAVES + 1), Err(TransportError::Protocol(m)) if m.contains("leaves")));
        assert!(check_block_bounds(5, max_encrypted_outputs(), max_nullifiers()).is_ok());
        assert!(check_block_bounds(5, max_encrypted_outputs() + 1, 0).is_err() && check_block_bounds(5, 0, max_nullifiers() + 1).is_err());
    }
}
