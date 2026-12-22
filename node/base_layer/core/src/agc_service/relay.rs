// Copyright 2026. The AggoraCoin Project
//
// Story 2.6c: compact-block relay for an AGC chain. Story 4.7 (D-815 §2, DW-517, DW-711, DW-854): **it runs on the live path, and a payment is named by
// its TRANSACTION id, salted and cut to 8 bytes.**
//
// Tari's relay names a transaction by its kernel's excess signature (`NewBlock`, `FetchMempoolTransactionsByExcessSigs`). An AGC payment has no
// kernel, so those messages cannot carry it. These are the AGC counterparts, **new types beside the old ones and not edits of them**.
//
// **The relay id is the transaction id.** `body_root` chains each payment's transaction id, which covers the proof bytes (D-86). A relay that named a
// payment by its nullifier (Story 2.6c) could not tell two valid proofs of one spend apart (DW-711): a node holding the other variant failed
// `body_root` on its first rebuild and re-fetched every payment it had taken from its pool. Now the id this module names a payment by is derived from
// `transaction_id_for_network` of the payment's own list (the one-input list's, or the two-input list's own label: D-813), so a variant the receiver
// holds is simply an id it does not hold, and exactly that payment is fetched, in the first round, never blamed on the peer.
//
// **On the wire the id is a SALTED 8-BYTE SHORT ID** (D-815 §2, BIP 152's construction): `H("agc_relay_short_id", network ‖ header_hash ‖ nonce ‖
// transaction_id)[..8]`, keyed per announcement by the announced header's hash and a nonce the announcer picks. 8 bytes, not 6: about 86,000 ids meet
// a full pool, and 2^64 keeps a false match negligible. An announcement shrinks about 4x (8 B an id against 32). The pool indexes by the FULL 32-byte
// id once, at admission; a receiver pays ONE keyed hash per pooled payment per announcement (measured: `docs/design.md` §9). A short id that matches
// two pooled payments, or none, is fetched whole from the announcer; two payments sharing a short id inside one announcement are the announcer's
// fault, and it re-picks the nonce (`pick_nonce`).
//
// **An announcement** (`AgcCompactBlock`) is the header, the coinbase output, the nonce, one short-id vector per payment list (the one-input list,
// then 14.8a's two-input list), and Mechanism 3's items in full.
//
// **Rebuilding** (`rebuild_block_with`) is the receiver's side, cheap on purpose (I-10, D-26). In this order: the counts (before any decode), the
// HEADER (its proof of work and its link, by the caller's gate: DW-345's open half), then the items are decoded, then the pool is asked ONCE for
// every id (a snapshot, never a lock held across the network: DW-518), and exactly the ids with no unique pool match are fetched from the announcer,
// ONE ROUND (`MAX_RELAY_FETCH_ROUNDS`; the old second round, which re-fetched every held payment, is gone because an id now binds the bytes). A round
// is split into requests whose REPLY fits both transport frames (`max_ids_per_fetch`), computed from the frame constants. Then the header's
// `body_root` is checked against the rebuilt body: if every id matched and it still fails, the peer lied about bytes, and it is the peer's fault.
//
// **Nothing here verifies a proof.** The receiver applies the rebuilt block through `AgcChainState::apply_block`, which judges every payment (and the
// bad-block list answers a block it has refused before): relay moves bytes, state decides.
//
// **The serving side** (`serve_fetch`) answers a request of at most `max_ids_per_fetch()` ids from the named block ALONE (the one this node
// announced, indexed once, `AnnouncedBlock`, never per request) and returns only what that block holds: **never from the pool** (Story 22.17, D-836:
// a fetch must not tell a peer what this node's pool holds). A request longer than that, or naming one id twice, is refused by name: what a peer
// chooses must not make this node work in proportion to something the peer did not pay for.
use std::collections::{HashMap, HashSet};

use bincode::Options;
use blake2::Blake2b;
use digest::{consts::U32, Digest};
use serde::{Deserialize, Serialize};
use tari_common::configuration::Network;
use tari_hashing::BlocksHashDomain;
use tari_transaction_components::consensus::DomainSeparatedConsensusHasher;

use super::mempool::AgcMempool;
use crate::{
    blocks::agc_block::{decode_lists, encode_lists, DecodedLists, AgcBlock, AgcBlockBody, AgcBlockError, AgcBlockHeader, CoinbaseOutput},
    chain_storage::agc_state::PaymentCheck,
    validation::payment::{AnyPayment, MAX_PAYMENT_WIRE_LEN, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN},
};

/// The most rounds of fetching one announcement ever costs: ONE (the payments with no unique pool match). Story 4.7 removed the second round
/// (Story 2.6c's re-fetch of every held payment when `body_root` failed): an id now binds the bytes, so a held variant is a miss in round one.
pub const MAX_RELAY_FETCH_ROUNDS: u8 = 1;

/// The bytes of a short id on the wire (D-815 §2).
pub const SHORT_ID_BYTES: usize = 8;

/// A salted short id (see the module comment).
pub type ShortId = [u8; SHORT_ID_BYTES];

/// The domain tag of the short id's keyed hash. REGISTERED beside the other labels (`docs/security/soundness-break-playbook.md`); a relay label, never a
/// consensus one: no header, `body_root` or genesis byte reads it.
pub const SHORT_ID_LABEL: &str = "agc_relay_short_id";

/// The messaging protocol's frame (`comms/core/src/protocol/messaging/protocol.rs`, `MAX_FRAME_LENGTH`, private there; a test reads the source and
/// fails if this copy drifts from it).
pub const MESSAGING_FRAME_BYTES: usize = 8 * 1024 * 1024;
/// The RPC frame (`tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE`, 6 MiB).
pub const RPC_FRAME_BYTES: usize = tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE;
/// The response-header overhead of an RPC frame (pinned from `tari_comms::protocol::rpc`; Story 16.16).
pub const REPLY_HEADER_BYTES: usize = 4 + 4 * 5;

const fn min_usize(a: usize, b: usize) -> usize {
    if a < b {
        a
    } else {
        b
    }
}

/// ⭐ **The most bytes one fetch REPLY may take: under BOTH frames** (D-815 §2). The smaller frame decides (the RPC one), less a header.
pub const FETCH_REPLY_CAP_BYTES: usize = min_usize(RPC_FRAME_BYTES, MESSAGING_FRAME_BYTES) - REPLY_HEADER_BYTES;

/// The most bytes one payment can take in a reply, the larger of the two shapes, in a `repeated bytes` element: its field tag (1 byte), its length
/// varint (2 bytes for a length of 128 to 16,383) and the bytes.
const fn reply_element_max() -> usize {
    // The longest payment is the two-input one behind flag 1 (1,593 B).
    1 + 2 + MAX_PAYMENT_WIRE_LEN
}

/// The most payments a block can hold: the ceiling over the SMALLEST a one-input payment is (751 B; a bound on a count uses the smaller length). An
/// announcement or a request naming more is not about any block that can exist.
pub fn max_payments_per_block() -> Result<usize, RelayError> {
    Ok(usize::try_from(phase1_math::BLOCK_CEILING_BYTES).unwrap_or(usize::MAX) / PAIR_WIRE_LEN)
}

/// The most two-input payments a block can carry (the ceiling over the smallest, 793 B).
fn max_two_input_per_block() -> usize {
    usize::try_from(phase1_math::BLOCK_CEILING_BYTES).unwrap_or(usize::MAX) / PAIR_TWO_INPUT_WIRE_LEN
}

/// ⭐ **The most ids ONE fetch request may name, so that its reply fits the frames** (D-815 §2): the reply cap over the largest payment's element,
/// and never more than a block can hold. Computed from the constants.
pub fn max_ids_per_fetch() -> Result<usize, RelayError> {
    Ok((FETCH_REPLY_CAP_BYTES / reply_element_max()).min(max_payments_per_block()?).max(1))
}

/// ⭐ **What one announced block may make a node fetch** (Story 4.7, T2; I-10, D-26): computed from the counts and the constants, never a literal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FetchBudget {
    /// At most this many payments: every id the announcement names.
    pub max_payments: usize,
    /// At most this many reply bytes of payments: each id's payment at its list's wire size, and never above `byte_cap` (the chain's own
    /// `max_block_bytes` for the next height, when the caller knows it; else the block ceiling). Story 17.18: that is the cap on the FEE
    /// WEIGHT, and it is right here without the header's allowance: payments are body bytes, every one of them inside the fee weight.
    pub max_bytes: u128,
    /// At most this many fetch requests: the ids over `max_ids_per_fetch`, rounded up. One ROUND, split under the frames.
    pub max_requests: usize,
}

/// The budget for an announcement of `ones` one-input ids and `twos` two-input ids. `byte_cap` is the chain's cap if known.
pub fn fetch_budget(ones: usize, twos: usize, byte_cap: Option<u128>) -> Result<FetchBudget, RelayError> {
    // A payment is 751 B, or 1,551 B behind flag 1 (793 or 1,593 for two inputs): the budget counts each id at its list's LARGER length, so a block of
    // first payments is never refused; the chain's own byte cap bounds it below.
    let each = crate::validation::payment::PAIR_FIRST_WIRE_LEN as u128;
    let structural = (ones as u128)
        .saturating_mul(each)
        .saturating_add((twos as u128).saturating_mul(crate::validation::payment::PAIR_TWO_INPUT_FIRST_WIRE_LEN as u128));
    let ceiling = byte_cap.unwrap_or(phase1_math::BLOCK_CEILING_BYTES).min(phase1_math::BLOCK_CEILING_BYTES);
    let max_payments = ones.saturating_add(twos);
    Ok(FetchBudget {
        max_payments,
        max_bytes: structural.min(ceiling),
        max_requests: max_payments.div_ceil(max_ids_per_fetch()?),
    })
}

/// Everything that can go wrong relaying a block, each a distinct, named reason.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum RelayError {
    #[error("the announcement names {found} payments, more than a block can hold ({max})")]
    TooManyShortIds { found: usize, max: usize },
    #[error("short id {index} of the announcement repeats an earlier one")]
    DuplicateShortId { index: usize },
    #[error("the request names {found} short ids, more than one reply can carry ({max})")]
    RequestTooLarge { found: usize, max: usize },
    /// The peer announced a block and then did not hold a payment of it: asked for once, never again.
    #[error("the announcing peer does not hold payment {} of its own block", hex::encode(.short_id))]
    MissingTransaction { short_id: ShortId },
    /// The peer sent a payment that was not asked for: more than was requested, and refused whole.
    #[error("the peer sent payment {} which was not requested", hex::encode(.short_id))]
    UnrequestedTransaction { short_id: ShortId },
    #[error("the peer sent payment {} twice", hex::encode(.short_id))]
    RepeatedTransaction { short_id: ShortId },
    /// The peer sent a payment of the other shape than the list its id was announced in.
    #[error("the peer sent payment {} in the wrong shape for its list", hex::encode(.short_id))]
    WrongShape { short_id: ShortId },
    /// The rebuilt body is not what the header's `body_root` commits to, with every id matched.
    #[error("the rebuilt body does not match the header's body_root, with every payment matched by id")]
    BodyRootMismatch,
    #[error("a genesis block has no coinbase and no payments to relay")]
    NotRelayable,
    /// No nonce made every short id of the block distinct within the attempts made (the announcer's failure, never a peer's).
    #[error("no nonce within {MAX_NONCE_ATTEMPTS} attempts gave this block distinct short ids")]
    NoDistinctNonce,
    /// The fetch's nonce is not the one this node announced the block under.
    #[error("the request's nonce is not the one this block was announced under")]
    NonceMismatch,
    /// A peer's answers crossed the fetch budget computed for the announcement.
    #[error("the peer's answers crossed the fetch budget ({0})")]
    OverBudget(String),
    /// The header gate refused the announcement's header (proof of work, or no known parent): before anything was decoded or fetched.
    #[error("the announced header was refused: {0}")]
    HeaderRefused(String),
    /// This node's own pool could not be read (its host thread did not answer): never a peer's fault.
    #[error("the pool could not be read: {0}")]
    Pool(String),
    #[error("block: {0}")]
    Block(AgcBlockError),
    #[error("peer: {0}")]
    Peer(String),
    #[error("message: {0}")]
    Decode(String),
}

impl From<AgcBlockError> for RelayError {
    fn from(e: AgcBlockError) -> Self {
        RelayError::Block(e)
    }
}

/// How many nonces `pick_nonce` tries before it gives up. With 8-byte ids a second try is already a 1-in-10^9 event.
pub const MAX_NONCE_ATTEMPTS: u64 = 64;

// ---- the short id ---------------------------------------------------------------------------------------------------------------------------

/// The key of one announcement's short ids: the announced header's hash and the announcer's nonce.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShortIdKey {
    pub header_hash: [u8; 32],
    pub nonce: u64,
}

#[cfg(test)]
thread_local! {
    /// Tests only: keep this many bytes of a short id and zero the rest, so a collision can be forced without 2^32 payments.
    static SHORT_ID_KEEP: std::cell::Cell<usize> = const { std::cell::Cell::new(SHORT_ID_BYTES) };
    /// Tests only: how many times the items of an announcement were decoded.
    static ITEM_DECODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Tests only: shorten the short id (this thread). `SHORT_ID_BYTES` restores it.
#[cfg(test)]
pub(crate) fn keep_short_id_bytes_for_test(n: usize) {
    SHORT_ID_KEEP.with(|k| k.set(n.min(SHORT_ID_BYTES)));
}

/// Tests only: how many announcements this thread has decoded the items of.
#[cfg(test)]
pub(crate) fn item_decodes_for_test() -> usize {
    ITEM_DECODES.with(|c| c.get())
}

/// ⭐ **The salted short id of a transaction id** under `key` (see the module comment). One keyed hash; the transaction id is the caller's.
pub fn salted_short_id(network: Network, key: &ShortIdKey, transaction_id: &[u8; 32]) -> ShortId {
    let digest: [u8; 32] = DomainSeparatedConsensusHasher::<BlocksHashDomain, Blake2b<U32>>::new_with_network(SHORT_ID_LABEL, network)
        .chain(&key.header_hash)
        .chain(&key.nonce)
        .chain(transaction_id)
        .finalize()
        .into();
    #[cfg_attr(not(test), allow(unused_mut))]
    let mut out: ShortId = [0; SHORT_ID_BYTES];
    out.copy_from_slice(&digest[..SHORT_ID_BYTES]);
    #[cfg(test)]
    SHORT_ID_KEEP.with(|k| out[k.get()..].fill(0));
    out
}

/// The relay id of a pooled or fetched payment: its TRANSACTION id, from its own list's function (a call, never a second hash).
pub fn relay_id(payment: &AnyPayment, network: Network) -> Result<[u8; 32], RelayError> {
    payment
        .transaction_id_for_network(network)
        .map_err(|e| RelayError::Block(AgcBlockError::Vk(e.to_string())))
}

/// The short id of a payment under `key`, or `None` if it has no id (the layout cannot encode it).
pub fn short_id_of(network: Network, key: &ShortIdKey, payment: &AnyPayment) -> Option<ShortId> {
    relay_id(payment, network).ok().map(|id| salted_short_id(network, key, &id))
}

/// The nonce an announcer STARTS from for a block: a keyed digest of the block's hash under this node's secret, so a block is announced under the
/// same nonce every time this node announces it (a fetch recomputes it) and a peer cannot choose it.
pub fn nonce_seed(secret: u64, header_hash: &[u8; 32]) -> u64 {
    let mut h = Blake2b::<U32>::new();
    h.update(b"agc_relay_nonce");
    h.update(secret.to_le_bytes());
    h.update(header_hash);
    let d = h.finalize();
    u64::from_le_bytes(d[..8].try_into().expect("8 of 32 bytes"))
}

/// The announcer's choice of nonce: the first of `seed`, `seed + 1`, ... under which every id of `transaction_ids` is DISTINCT (an id repeated inside
/// one announcement is the announcer's fault, so it re-picks). Returns the nonce and the short ids in order.
pub fn pick_nonce(network: Network, header_hash: [u8; 32], transaction_ids: &[[u8; 32]], seed: u64) -> Result<(u64, Vec<ShortId>), RelayError> {
    for attempt in 0..MAX_NONCE_ATTEMPTS {
        let nonce = seed.wrapping_add(attempt);
        let key = ShortIdKey { header_hash, nonce };
        let ids: Vec<ShortId> = transaction_ids.iter().map(|id| salted_short_id(network, &key, id)).collect();
        let mut seen = HashSet::with_capacity(ids.len());
        if ids.iter().all(|id| seen.insert(*id)) {
            return Ok((nonce, ids));
        }
    }
    Err(RelayError::NoDistinctNonce)
}

// ---- the messages ---------------------------------------------------------------------------------------------------------------------------

/// A block as announced: its header, its coinbase output, the nonce its short ids are salted with, and its payments' short ids in body order, one
/// vector per payment list.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgcCompactBlock {
    pub header: AgcBlockHeader,
    pub coinbase: CoinbaseOutput,
    /// ⭐ Story 4.7: the announcer's nonce. The ids are salted with `(hash of header, nonce)`.
    pub nonce: u64,
    /// The one-input list's payments, by short id, in body order.
    pub short_ids: Vec<ShortId>,
    /// ⭐ Story 4.7 (DW-854): the two-input list's payments, by short id, in list order (Story 14.8a carried them WHOLE until now, D-813 rule 5).
    pub two_input_short_ids: Vec<ShortId>,
    /// Story 2.18: the block's Mechanism 3 items, **in full**, as the five lists' canonical wire bytes (`encode_lists`; the Foundation's payments are
    /// the fourth, Story 8.7d; the term decision's items the fifth, Story 10.2): an item is in no pool a receiver could rebuild it from, so the
    /// announcement carries them, and the receiver decodes them with the block codec's own bounded decode, AFTER the header is checked.
    pub items: Vec<u8>,
}

/// The message asking a peer for payments by short id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FetchByShortIds {
    /// The nonce of the announcement the ids are salted with (the announced block's hash travels beside it in the RPC request).
    pub nonce: u64,
    pub short_ids: Vec<ShortId>,
}

/// The answer: the requested payments the peer holds (the ones it does not hold are simply absent), each in its list's shape.
#[derive(Clone, Debug)]
pub struct FetchedPayments {
    pub found: Vec<AnyPayment>,
}

/// The bytes a message may take before it is decoded: a generous header allowance plus 8 bytes an id, so a count that the bytes cannot back is
/// refused before anything is allocated for it. This is the bound of `FetchByShortIds`; it is the tightest correct one (ids only).
fn message_limit(max_ids: usize) -> u64 {
    64 * 1024 + SHORT_ID_BYTES as u64 * max_ids as u64
}

fn codec(max_ids: usize) -> impl Options {
    bincode::options().with_fixint_encoding().reject_trailing_bytes().with_limit(message_limit(max_ids))
}

/// The bytes handed in are refused by their LENGTH before any decode, if they exceed the message's own limit. (bincode's limit does not meter every
/// fixed-size element, so the length is checked here, where it costs nothing.)
fn check_len(bytes: &[u8], limit: u64) -> Result<(), RelayError> {
    if bytes.len() as u64 > limit {
        return Err(RelayError::Decode(format!("the message is {} bytes, over its limit of {limit}", bytes.len())));
    }
    Ok(())
}

/// The most bytes a block's Mechanism 3 items can take (Story 9.1, D-130, DW-345's budget half): `M3_BLOCK_SHARE` of the largest effective median there
/// can be (the block ceiling), plus the five lists' counts. A decoder that holds no state refuses, before it decodes, whatever no block could carry.
fn items_limit() -> u64 {
    (phase1_math::m3_block_budget_ceiling() as u64).saturating_add(crate::blocks::agc_block::EMPTY_LISTS_WIRE_BYTES as u64)
}

/// The announcement alone carries Mechanism 3's items, so ONLY its limit is widened, and by the Mechanism 3 byte budget (`items_limit`), never by the
/// whole block ceiling. Story 4.7: the two-input list is now ids (8 B each), inside the same ids bound.
pub(crate) fn announce_limit(max_ids: usize) -> u64 {
    message_limit(max_ids).saturating_add(items_limit())
}

fn announce_codec(max_ids: usize) -> impl Options {
    bincode::options().with_fixint_encoding().reject_trailing_bytes().with_limit(announce_limit(max_ids))
}

/// The most ids (both lists) an announcement's bytes are bounded for before they are decoded.
fn announce_max_ids() -> Result<usize, RelayError> {
    Ok(max_payments_per_block()?.saturating_add(max_two_input_per_block()))
}

impl AgcCompactBlock {
    /// The announcement of `block` for `network`, its short ids salted under a nonce picked from `seed` (see [`pick_nonce`]). A genesis block (no
    /// coinbase) is never relayed.
    pub fn from_block(block: &AgcBlock, network: Network, seed: u64) -> Result<Self, RelayError> {
        let coinbase = block.body.coinbase.ok_or(RelayError::NotRelayable)?;
        let header_hash: [u8; 32] = *block.header.hash_for_network(network);
        let ids = block_transaction_ids(block, network)?;
        let (nonce, mut short) = pick_nonce(network, header_hash, &ids, seed)?;
        let two_input_short_ids = short.split_off(block.body.payments.len());
        Ok(AgcCompactBlock {
            header: block.header.clone(),
            coinbase,
            nonce,
            short_ids: short,
            two_input_short_ids,
            items: encode_lists(&block.body.awards, &block.body.stage_actions, &block.body.cancels, &block.body.foundation_payments, &block.body.term_items)?,
        })
    }

    /// The key this announcement's ids are salted with.
    pub fn key(&self, network: Network) -> ShortIdKey {
        ShortIdKey { header_hash: *self.header.hash_for_network(network), nonce: self.nonce }
    }

    /// Every short id, the one-input list's first, then the two-input list's: the order the rebuild's slots follow.
    pub fn all_short_ids(&self) -> Vec<ShortId> {
        self.short_ids.iter().chain(self.two_input_short_ids.iter()).copied().collect()
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, RelayError> {
        announce_codec(self.short_ids.len() + self.two_input_short_ids.len())
            .serialize(self)
            .map_err(|e| RelayError::Decode(e.to_string()))
    }

    /// Decodes an announcement from bytes: bounded by the size a block's ids can take, no trailing bytes, and the shape rules a block's counts must
    /// meet. ⭐ Story 4.7: this decodes NO item (Mechanism 3's lists stay bytes until the header has been checked: DW-345's open half).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, RelayError> {
        let max = announce_max_ids()?;
        check_len(bytes, announce_limit(max))?;
        let msg: Self = announce_codec(max).deserialize(bytes).map_err(|e| RelayError::Decode(e.to_string()))?;
        msg.check_counts()?;
        Ok(msg)
    }

    /// The counts rule: each list at most a block's worth, both together at most a block's BYTES, none repeated. Before any lookup and before any
    /// item is decoded.
    pub fn check_counts(&self) -> Result<(), RelayError> {
        let max_one = max_payments_per_block()?;
        if self.short_ids.len() > max_one {
            return Err(RelayError::TooManyShortIds { found: self.short_ids.len(), max: max_one });
        }
        if self.two_input_short_ids.len() > max_two_input_per_block() {
            return Err(RelayError::TooManyShortIds { found: self.two_input_short_ids.len(), max: max_two_input_per_block() });
        }
        // Both lists at their SMALLEST length: the least bytes the named payments can take must fit a block.
        let bytes = (self.short_ids.len() as u128) * PAIR_WIRE_LEN as u128 + (self.two_input_short_ids.len() as u128) * PAIR_TWO_INPUT_WIRE_LEN as u128;
        if bytes > phase1_math::BLOCK_CEILING_BYTES {
            return Err(RelayError::TooManyShortIds { found: self.short_ids.len() + self.two_input_short_ids.len(), max: max_one });
        }
        let mut seen = HashSet::with_capacity(self.short_ids.len() + self.two_input_short_ids.len());
        for (index, id) in self.short_ids.iter().chain(self.two_input_short_ids.iter()).enumerate() {
            if !seen.insert(*id) {
                return Err(RelayError::DuplicateShortId { index });
            }
        }
        Ok(())
    }
}

/// The transaction id of every payment of `block`, the one-input list's first, then the two-input list's, each from its own list's function.
fn block_transaction_ids(block: &AgcBlock, network: Network) -> Result<Vec<[u8; 32]>, RelayError> {
    let mut ids = Vec::with_capacity(block.body.payments.len() + block.body.two_input_payments.len());
    for (index, p) in block.body.payments.iter().enumerate() {
        ids.push(*p.transaction_id_for_network(network).map_err(|source| AgcBlockError::Payment { index, source })?);
    }
    for (index, p) in block.body.two_input_payments.iter().enumerate() {
        ids.push(*p.transaction_id_for_network(network).map_err(|source| AgcBlockError::TwoInputPayment { index, source })?);
    }
    Ok(ids)
}

impl FetchByShortIds {
    pub fn to_bytes(&self) -> Result<Vec<u8>, RelayError> {
        codec(self.short_ids.len()).serialize(self).map_err(|e| RelayError::Decode(e.to_string()))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, RelayError> {
        let max = max_ids_per_fetch()?;
        check_len(bytes, message_limit(max))?;
        let msg: Self = codec(max).deserialize(bytes).map_err(|e| RelayError::Decode(e.to_string()))?;
        msg.check()?;
        Ok(msg)
    }

    pub(crate) fn check(&self) -> Result<(), RelayError> {
        let max = max_ids_per_fetch()?;
        if self.short_ids.len() > max {
            return Err(RelayError::RequestTooLarge { found: self.short_ids.len(), max });
        }
        let mut seen = HashSet::with_capacity(self.short_ids.len());
        for (index, id) in self.short_ids.iter().enumerate() {
            if !seen.insert(*id) {
                return Err(RelayError::DuplicateShortId { index });
            }
        }
        Ok(())
    }
}

// ---- the pool, as a relay sees it ----------------------------------------------------------------------------------------------------------

/// ⭐ **The pool a relay reads, as ONE snapshot call** (Story 4.7, DW-518). Given an announcement's key and the ids wanted, it returns for each id
/// the pooled payments (at most two: a second is proof the id is not unique) whose salted short id it is. It returns CLONES: no lock and no host
/// command outlives the call, so nothing is held across a fetch round trip. The node's implementation asks the host thread (the pool is not `Send`:
/// `chain_storage/agc_selector.rs`); a test's is a mempool.
pub trait PoolLookup {
    fn held(&self, network: Network, key: &ShortIdKey, wanted: &[ShortId]) -> Result<HashMap<ShortId, Vec<AnyPayment>>, RelayError>;
}

/// The lookup over a mempool: one pass over the relay index, one keyed hash per pooled payment (the transaction id is already indexed). Stops
/// collecting an id's candidates at two.
pub fn pool_held_by_short_ids<V: PaymentCheck>(
    mempool: &AgcMempool<V>,
    network: Network,
    key: &ShortIdKey,
    wanted: &[ShortId],
) -> HashMap<ShortId, Vec<AnyPayment>> {
    let wanted: HashSet<ShortId> = wanted.iter().copied().collect();
    let mut out: HashMap<ShortId, Vec<AnyPayment>> = HashMap::new();
    if wanted.is_empty() {
        return out;
    }
    let pool = mempool.pool();
    let same_network = pool.relay_network() == network;
    let mut take = |sid: ShortId, tx: &AnyPayment| {
        if wanted.contains(&sid) {
            let candidates = out.entry(sid).or_default();
            if candidates.len() < 2 {
                candidates.push(tx.clone());
            }
        }
    };
    for (id, tx) in pool.relay_entries() {
        if same_network {
            take(salted_short_id(network, key, id), tx);
        } else if let Ok(id) = relay_id(tx, network) {
            // The pool's index is for another network (a test, never a node): the id is worked out again, correct and slower.
            take(salted_short_id(network, key, &id), tx);
        }
    }
    out
}

impl<V: PaymentCheck + Send + 'static> PoolLookup for std::sync::Mutex<AgcMempool<V>> {
    fn held(&self, network: Network, key: &ShortIdKey, wanted: &[ShortId]) -> Result<HashMap<ShortId, Vec<AnyPayment>>, RelayError> {
        // The lock is taken for the lookup alone and released before the caller does anything else.
        let pool = self.lock().unwrap_or_else(|e| e.into_inner());
        Ok(pool_held_by_short_ids(&pool, network, key, wanted))
    }
}

/// The announcing peer, as the rebuilding node sees it: one call, asking for payments by short id.
pub trait RelayPeer {
    fn fetch(&mut self, request: &FetchByShortIds) -> Result<FetchedPayments, RelayError>;
}

/// A block this node announced, with its payments indexed **once** by short id, so serving a fetch is a lookup per id and never a scan of the block
/// per request. The ids are salted under the nonce `pick_nonce` chose.
pub struct AnnouncedBlock {
    block: AgcBlock,
    network: Network,
    key: ShortIdKey,
    /// short id -> (is two-input, index in its list)
    index: HashMap<ShortId, (bool, usize)>,
}

impl AnnouncedBlock {
    /// Indexes `block`'s payments under the nonce picked from `seed` (the same one `AgcCompactBlock::from_block` picks for this block and seed).
    pub fn new(block: AgcBlock, network: Network, seed: u64) -> Result<Self, RelayError> {
        let header_hash: [u8; 32] = *block.header.hash_for_network(network);
        let ids = block_transaction_ids(&block, network)?;
        let (nonce, short) = pick_nonce(network, header_hash, &ids, seed)?;
        let ones = block.body.payments.len();
        let index = short
            .into_iter()
            .enumerate()
            .map(|(i, sid)| (sid, if i < ones { (false, i) } else { (true, i - ones) }))
            .collect();
        Ok(AnnouncedBlock { block, network, key: ShortIdKey { header_hash, nonce }, index })
    }

    pub fn block(&self) -> &AgcBlock {
        &self.block
    }

    pub fn nonce(&self) -> u64 {
        self.key.nonce
    }

    pub fn key(&self) -> ShortIdKey {
        self.key
    }

    pub fn network(&self) -> Network {
        self.network
    }

    /// Whether `short_id` names a payment of this block.
    pub fn holds(&self, short_id: &ShortId) -> bool {
        self.index.contains_key(short_id)
    }

    /// The block's own payments for these ids, in the order asked, skipping an id the block does not hold. What a pusher sends in a compact push's
    /// second call.
    pub fn payments_for(&self, ids: &[ShortId]) -> Vec<AnyPayment> {
        ids.iter().filter_map(|id| self.get(id)).collect()
    }

    fn get(&self, short_id: &ShortId) -> Option<AnyPayment> {
        self.index.get(short_id).map(|(two, i)| {
            if *two {
                AnyPayment::Two(self.block.body.two_input_payments[*i].clone())
            } else {
                AnyPayment::One(self.block.body.payments[*i].clone())
            }
        })
    }
}

/// ⭐ **Story 4.7: a fresh secret for [`nonce_seed`]**, random per process (a peer cannot choose or predict a nonce).
pub fn new_relay_secret() -> u64 {
    rand::random()
}

/// ⭐ **Story 4.7 (T3): a block prepared for a compact push, once per block and shared by every peer's send.** The announcement's bytes (method 9's first
/// call) and the block's own payments by short id (what the second call sends if the peer lacks some). The decode of the whole block happens here, once,
/// never per peer. The nonce is picked from `secret` and the block's hash, as the serving side's is.
pub struct PreparedPush {
    announcement: Vec<u8>,
    announced: AnnouncedBlock,
}

impl PreparedPush {
    /// Prepares the block whose canonical bytes are `block_bytes` for `network`. `Err` if it does not decode or cannot be announced (it then travels
    /// whole, by method 8).
    pub fn new(block_bytes: &[u8], network: Network, secret: u64) -> Result<Self, RelayError> {
        let block = AgcBlock::from_bytes(block_bytes).map_err(RelayError::Block)?;
        let seed = nonce_seed(secret, &block.header.hash_for_network(network));
        let announcement = AgcCompactBlock::from_block(&block, network, seed)?.to_bytes()?;
        let announced = AnnouncedBlock::new(block, network, seed)?;
        Ok(PreparedPush { announcement, announced })
    }

    /// The announcement, as method 9's first call carries it.
    pub fn announcement(&self) -> &[u8] {
        &self.announcement
    }

    /// The wire bytes of the block's payments for the 8-byte ids a receiver said it lacks, in the order named. `None` if any id is not 8 bytes or names a
    /// payment this block does not hold (a peer asking for something that is not in the block gets the full push, not a guess).
    pub fn payments_for(&self, missing: &[Vec<u8>]) -> Option<Vec<Vec<u8>>> {
        let ids: Vec<ShortId> = missing.iter().map(|m| ShortId::try_from(m.as_slice()).ok()).collect::<Option<_>>()?;
        // A peer's `missing` list is untrusted: a repeated id would clone the same payment once per entry before any size check (an amplification
        // bounded only by the reply frame), and the receiver refuses a repeat anyway. Refuse the list before copying anything.
        let mut seen = HashSet::with_capacity(ids.len());
        if !ids.iter().all(|id| seen.insert(*id)) {
            return None;
        }
        let found = self.announced.payments_for(&ids);
        if found.len() != ids.len() {
            return None;
        }
        found.iter().map(|p| p.to_wire_bytes().ok()).collect()
    }
}

/// ⭐ **The serving side** (Story 22.17, D-836: a node's pool is not a public index). Answers `request` from **the named block alone**: the block this
/// node announced, under the nonce it announced it with. An id the block does not hold gets nothing, and no pool is asked: the nonce is this node's own,
/// so every id an honest asker names is one of this block's, and a pool answer would only tell a peer what this node holds. It cannot read a pool at all
/// (it is given none). The RECEIVER's rebuild from its own pool ([`RebuildPlan`]) is a different path. Returns what the block holds of what was asked,
/// in the order asked; a request is bounded so that the reply fits both frames (`max_ids_per_fetch`).
pub fn serve_fetch(announced: &AnnouncedBlock, request: &FetchByShortIds) -> Result<FetchedPayments, RelayError> {
    request.check()?;
    if request.nonce != announced.nonce() {
        return Err(RelayError::NonceMismatch);
    }
    Ok(FetchedPayments { found: announced.payments_for(&request.short_ids) })
}

/// A mempool borrowed as a PoolLookup (the in-process form: a test, or a caller that owns the pool on its own thread).
pub struct PoolRef<'a, V: PaymentCheck>(pub &'a AgcMempool<V>);

impl<V: PaymentCheck> PoolLookup for PoolRef<'_, V> {
    fn held(&self, network: Network, key: &ShortIdKey, wanted: &[ShortId]) -> Result<HashMap<ShortId, Vec<AnyPayment>>, RelayError> {
        Ok(pool_held_by_short_ids(self.0, network, key, wanted))
    }
}

/// What a rebuild did.
#[derive(Debug)]
pub struct RebuildReport {
    pub block: AgcBlock,
    /// Payments taken from this node's own pool.
    pub from_mempool: usize,
    /// Payments fetched from the peer (the ones with no unique pool match).
    pub fetched: usize,
    /// How many times the peer was asked in ROUNDS: 0 if the pool held every payment, else 1 (`MAX_RELAY_FETCH_ROUNDS`).
    pub fetch_rounds: u8,
    /// Always 0 since Story 4.7 (the second round that re-fetched held payments is gone). Kept so a reader of a report sees it.
    pub refetched: usize,
    /// How many fetch REQUESTS the one round was split into (the reply of each fits both frames).
    pub fetch_requests: usize,
    /// The payment bytes the peer sent.
    pub fetched_bytes: u128,
}

/// What a rebuild is told besides the announcement: the network, the gate for the header, and the chain's own byte cap if known.
pub struct RebuildContext<'a> {
    pub network: Network,
    /// ⭐ Story 4.7 (DW-345's open half): called with the announced header BEFORE any item is decoded and any id is fetched. It checks the proof of
    /// work and the link to a known parent, or that the header is the authenticated one. An `Err` ends the rebuild there.
    pub header_gate: &'a dyn Fn(&AgcBlockHeader) -> Result<(), RelayError>,
    /// The chain's own `max_block_bytes` for the next height, if the caller knows it (it only lowers the fetch budget). ⛔ Not
    /// `max_whole_block_bytes` (Story 17.18): it bounds payment bytes, never a block's whole length.
    pub byte_cap: Option<u128>,
}

impl<'a> RebuildContext<'a> {
    /// A context with no gate and no cap beyond the block ceiling (tests, and callers whose header is authenticated already).
    pub fn ungated(network: Network) -> RebuildContext<'static> {
        RebuildContext { network, header_gate: &|_| Ok(()), byte_cap: None }
    }
}

type Lists = DecodedLists;

/// ⭐ **A rebuild in progress, in steps the caller can put its own work between** (Story 4.7): `begin` (checks, gate, decode, ONE pool snapshot),
/// then `missing` and `take` (fetch from wherever the payments come from: a peer's fetch, or the payments a pusher sent), then `finish`.
pub struct RebuildPlan {
    network: Network,
    header: AgcBlockHeader,
    coinbase: CoinbaseOutput,
    key: ShortIdKey,
    ones: usize,
    ids: Vec<ShortId>,
    slots: Vec<Option<AnyPayment>>,
    missing: Vec<ShortId>,
    position: HashMap<ShortId, usize>,
    lists: Lists,
    from_pool: usize,
    fetched: usize,
    fetched_bytes: u128,
    budget: FetchBudget,
}

impl RebuildPlan {
    /// Checks the announcement, asks the header gate, decodes the items, and takes ONE snapshot of the pool for every id. In that order.
    pub fn begin(announce: &AgcCompactBlock, ctx: &RebuildContext<'_>, pool: &dyn PoolLookup) -> Result<Self, RelayError> {
        announce.check_counts()?;
        (ctx.header_gate)(&announce.header)?;
        #[cfg(test)]
        ITEM_DECODES.with(|c| c.set(c.get() + 1));
        let lists = decode_lists(&announce.items)?;
        let ids = announce.all_short_ids();
        let ones = announce.short_ids.len();
        let key = announce.key(ctx.network);
        let held = pool.held(ctx.network, &key, &ids)?;
        let mut slots = Vec::with_capacity(ids.len());
        let mut missing = Vec::new();
        let mut from_pool = 0;
        for (i, id) in ids.iter().enumerate() {
            let want_two = i >= ones;
            // A unique candidate of the right shape whose own short id this is. Two candidates (a collision), none, a wrong shape: fetched whole.
            let taken = match held.get(id).map(Vec::as_slice) {
                Some([tx]) if matches!(tx, AnyPayment::Two(_)) == want_two && short_id_of(ctx.network, &key, tx) == Some(*id) => Some(tx.clone()),
                _ => None,
            };
            match taken {
                Some(tx) => {
                    slots.push(Some(tx));
                    from_pool += 1;
                },
                None => {
                    slots.push(None);
                    missing.push(*id);
                },
            }
        }
        let position = ids.iter().enumerate().map(|(i, id)| (*id, i)).collect();
        let budget = fetch_budget(ones, announce.two_input_short_ids.len(), ctx.byte_cap)?;
        Ok(RebuildPlan {
            network: ctx.network,
            header: announce.header.clone(),
            coinbase: announce.coinbase,
            key,
            ones,
            ids,
            slots,
            missing,
            position,
            lists,
            from_pool,
            fetched: 0,
            fetched_bytes: 0,
            budget,
        })
    }

    /// The ids with no unique pool match: what is fetched, whole.
    pub fn missing(&self) -> &[ShortId] {
        &self.missing
    }

    pub fn key(&self) -> ShortIdKey {
        self.key
    }

    pub fn budget(&self) -> FetchBudget {
        self.budget
    }

    pub fn from_pool(&self) -> usize {
        self.from_pool
    }

    /// Puts the answer to a request for `asked` in its slots, refusing it whole if it holds anything not requested, anything twice, anything in the
    /// wrong shape for its list, or if the total crosses the fetch budget. Returns how many payments it placed.
    pub fn take(&mut self, asked: &[ShortId], answer: FetchedPayments) -> Result<usize, RelayError> {
        let asked_set: HashSet<&ShortId> = asked.iter().collect();
        let mut placed: HashSet<ShortId> = HashSet::with_capacity(answer.found.len());
        let mut staged: Vec<(usize, AnyPayment)> = Vec::with_capacity(answer.found.len());
        let mut bytes: u128 = 0;
        for tx in answer.found {
            let sid = short_id_of(self.network, &self.key, &tx).ok_or_else(|| RelayError::Peer("a payment with no id".into()))?;
            if !asked_set.contains(&sid) {
                return Err(RelayError::UnrequestedTransaction { short_id: sid });
            }
            if !placed.insert(sid) {
                return Err(RelayError::RepeatedTransaction { short_id: sid });
            }
            let i = *self.position.get(&sid).ok_or(RelayError::UnrequestedTransaction { short_id: sid })?;
            if matches!(tx, AnyPayment::Two(_)) != (i >= self.ones) {
                return Err(RelayError::WrongShape { short_id: sid });
            }
            bytes += u128::from(tx.wire_size());
            staged.push((i, tx));
        }
        if self.fetched.saturating_add(staged.len()) > self.budget.max_payments || self.fetched_bytes + bytes > self.budget.max_bytes {
            return Err(RelayError::OverBudget(format!(
                "{} payments and {} B against {} payments and {} B",
                self.fetched + staged.len(),
                self.fetched_bytes + bytes,
                self.budget.max_payments,
                self.budget.max_bytes
            )));
        }
        let n = staged.len();
        for (i, tx) in staged {
            self.slots[i] = Some(tx);
        }
        self.fetched += n;
        self.fetched_bytes += bytes;
        Ok(n)
    }

    /// The block, or the first id still unfilled (`MissingTransaction`), or `BodyRootMismatch` if every id matched and the root still fails.
    pub fn finish(self) -> Result<RebuildReport, RelayError> {
        self.finish_with(0, 0)
    }

    fn finish_with(self, rounds: u8, requests: usize) -> Result<RebuildReport, RelayError> {
        if let Some(i) = self.slots.iter().position(Option::is_none) {
            return Err(RelayError::MissingTransaction { short_id: self.ids[i] });
        }
        let (mut payments, mut two_input_payments) = (Vec::new(), Vec::new());
        for (i, slot) in self.slots.into_iter().enumerate() {
            match slot.expect("every slot is filled by now") {
                AnyPayment::One(tx) if i < self.ones => payments.push(tx),
                AnyPayment::Two(tx) if i >= self.ones => two_input_payments.push(tx),
                // `begin` and `take` place by shape; a slot of the wrong one cannot exist.
                _ => return Err(RelayError::Peer("a payment in the wrong list".into())),
            }
        }
        let (awards, stage_actions, cancels, foundation_payments, term_items) = self.lists;
        let block = AgcBlock::new(
            self.header,
            AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
                coinbase: Some(self.coinbase),
                payments,
                awards,
                stage_actions,
                cancels,
                foundation_payments,
                term_items,
                two_input_payments,
            },
        );
        block.check_shape()?;
        block.check_body_root_for_network(self.network).map_err(|_| RelayError::BodyRootMismatch)?;
        Ok(RebuildReport {
            block,
            from_mempool: self.from_pool,
            fetched: self.fetched,
            fetch_rounds: rounds,
            refetched: 0,
            fetch_requests: requests,
            fetched_bytes: self.fetched_bytes,
        })
    }
}

/// Rebuilds the announced block from `pool` and, for exactly the payments with no unique pool match, from `peer`. See the module comment: ONE round
/// (`MAX_RELAY_FETCH_ROUNDS`), split into requests whose replies fit both frames, each only for ids the announcement named. Verifies no proof.
pub fn rebuild_block_with(
    announce: &AgcCompactBlock,
    pool: &dyn PoolLookup,
    peer: &mut dyn RelayPeer,
    ctx: &RebuildContext<'_>,
) -> Result<RebuildReport, RelayError> {
    let mut plan = RebuildPlan::begin(announce, ctx, pool)?;
    let (mut rounds, mut requests) = (0u8, 0usize);
    let missing = plan.missing().to_vec();
    if !missing.is_empty() {
        rounds = 1;
        for batch in missing.chunks(max_ids_per_fetch()?) {
            if requests >= plan.budget().max_requests {
                return Err(RelayError::OverBudget("more requests than the budget".into()));
            }
            requests += 1;
            let answer = peer.fetch(&FetchByShortIds { nonce: announce.nonce, short_ids: batch.to_vec() })?;
            plan.take(batch, answer)?;
        }
    }
    plan.finish_with(rounds, requests)
}

/// [`rebuild_block_with`] over a mempool and no header gate: the in-process form (tests, and callers whose header is authenticated already).
pub fn rebuild_block<V: PaymentCheck>(
    announce: &AgcCompactBlock,
    mempool: &AgcMempool<V>,
    peer: &mut dyn RelayPeer,
    network: Network,
) -> Result<RebuildReport, RelayError> {
    rebuild_block_with(announce, &PoolRef(mempool), peer, &RebuildContext::ungated(network))
}

#[cfg(test)]
mod story_16_5_frame_tests {
    use super::*;

    /// Story 16.5's frame tripwire, moved here from `chain_storage/agc_state/tests/story_16_5.rs` (DW-848): a test outside
    /// this module that names the relay trips Story 2.6c's live-path guard. The announcement's pre-decode limit MUST cover
    /// the whole Mechanism 3 byte budget plus the five lists' counts, computed independently of `items_limit`.
    #[test]
    fn story_16_5_the_announce_limit_covers_the_items_budget() {
        let budget = phase1_math::m3_block_budget_ceiling() as u64 + crate::blocks::agc_block::EMPTY_LISTS_WIRE_BYTES as u64;
        assert!(announce_limit(0) >= budget, "the announcement limit covers the Mechanism 3 items budget");
    }
}

#[cfg(test)]
mod story_4_7_unit_tests {
    use super::*;

    /// The messaging frame this module copies is the comms source's own (a drifted copy would make the reply cap wrong without any test noticing).
    #[test]
    fn story_4_7_the_messaging_frame_copy_is_the_comms_constant() {
        let src = include_str!("../../../../comms/core/src/protocol/messaging/protocol.rs");
        assert!(src.contains("pub(super) const MAX_FRAME_LENGTH: usize = 8 * 1_024 * 1_024;"), "the messaging frame moved: update MESSAGING_FRAME_BYTES");
        assert_eq!(MESSAGING_FRAME_BYTES, 8 * 1_024 * 1_024);
        assert!(FETCH_REPLY_CAP_BYTES <= RPC_FRAME_BYTES - REPLY_HEADER_BYTES && FETCH_REPLY_CAP_BYTES <= MESSAGING_FRAME_BYTES - REPLY_HEADER_BYTES);
    }
}

