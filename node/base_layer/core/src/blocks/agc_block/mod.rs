// Copyright 2026. The AggoraCoin Project
//
// Story 2.6a: AGC's block, header, coinbase and genesis, defined **beside** the inherited Mimblewimble
// `Block`/`BlockHeader`/`Transaction` (the *expand* step of a Parallel Change, D-41). There is no model flag
// any more (Story 2.6u removed `ConsensusConstants::agc_note_model`, true on every network since Stories 2.6h and 2.6l), so a
// node reaches these types through `ChainModel::select` and the chain-model driver; `agc_block_types_are_reachable_from_no_live_path`
// (tests.rs) still bounds which files may name them. Removing the old types is Stories 2.6m and 2.6n's (D-106).
//
// **What a block is.** A header, one coinbase output `(pk, tag_field)` (none in the genesis), and payments:
// `PaymentTransaction`, Story 2.6's type, reused and not forked. Each payment is a Noir proof; every node verifies
// every proof (D-8).
//
// **How the header commits to the body: `note_root` plus `body_root`** (D-41 items 2 and 6, as amended a second time on
// 2026-09-28; the proof bytes bound by D-86, 2026-10-09). **The rule: the header commits to every field of every
// payment, the proof bytes included, and to the coinbase.**
// - `note_root` is the note tree's root *after* this block: the *set and order* of payments, through the leaves they
//   append in consensus order (`note_leaves`), and the matured coinbase note of block `h - M`.
// - `body_root` is what `note_root` cannot be. A note leaf is only a commitment, so a payer who holds the witness can
//   re-prove one spend with another `city` (the circuit only range-checks it), another `root` from the window that
//   holds the note, or another consistent ciphertext and tag field, all under an unchanged `note_root`: two bodies
//   would share one block hash, and Story 2.7 would credit different cities. (The first attempt at this story
//   demonstrated that with real proofs; its "each payment is self-authenticating through its proof" was true of
//   outputs, fee, `owed`, `age` and `epoch`, and false of those.) So `body_root` covers, in body order, the count,
//   the coinbase `(pk, tag_field)`, and for each payment its transaction id
//   (`PaymentTransaction::transaction_id_for_network`: a hash of the whole compressed canonical encoding, the proof
//   bytes included; D-86). It is a domain-separated
//   Blake2b hash **outside the circuit**, made by the block hash's own hasher, so it is not a sixth Poseidon2 tag and
//   needs no new circuit or vk. Its byte encoding is `body_root_for_network`'s doc, and known-answer vectors pin it.
// The tamper matrix (`tests.rs`) attacks both claims with real proofs. If any tamper survived, the header would need
// a fuller body commitment: halt and escalate.
//
// ⭐ **The header binds the proof bytes (D-86, the founder, 2026-10-09; it did not before).** A payer can make many valid
// proofs of one statement (zero-knowledge randomness, H-7), and with the bytes outside the header hash a payer could
// retransmit a block with another valid proof, at an unchanged block hash, which made a bad-block list either charge
// once (and refuse the honest variant) or charge per variant (and admit the attack: ~46,295 verifications for one
// proof of work). Chaining the transaction id makes a proof-variant a different body, a different header, and a block
// that needs **fresh proof of work**. No header field was added. ⚠️ The nullifier remains the double-spend guard, and
// consensus state is identical whichever valid proof a payment carries: what changed is what the *block* names.
//
// ⭐ **The header hash binds a HASH of `pow_data` (Story 15.1, DW-107, the founder 2026-11-06).** The block hash chains the mining hash, the
// algorithm byte, `H(pow_data)` (`LABEL_POW_DATA`) and the nonce, so a node may later keep the digest and drop the bytes (Story 15.2).
// D-86's property survives: headers equal but for `pow_data` hash differently. This saves no bytes: `pow_data` is still in the header.
//
// **Integers are little-endian, a field element is 32 bytes big-endian** (as borsh writes the header and `bb` writes a
// field). **The block hash is the header hash**, under its own domain and the network's byte, like every hash here.
use blake2::Blake2b;
use borsh::{BorshDeserialize, BorshSerialize};
use digest::consts::U32;
use serde::{Deserialize, Serialize};
use tari_common::configuration::Network;
use tari_common_types::types::{BlockHash, FixedHash};
use tari_hashing::BlocksHashDomain;
use tari_transaction_components::{
    consensus::DomainSeparatedConsensusHasher,
    tari_proof_of_work::{PowAlgorithm, ProofOfWork},
};
use tari_utilities::epoch_time::EpochTime;

use crate::{
    chain_storage::poseidon2::Field,
    validation::payment::{is_canonical_field, PaymentTransaction, TwoInputPayment, WireError, TAG_FIELD_LEN},
};

pub use codec::{max_whole_block_bytes, EMPTY_BODY_BYTES, MAX_AGC_HEADER_BYTES, MAX_AGC_POW_DATA_BYTES, MAX_BLOCK_BYTES, TWO_INPUT_COUNT_BYTES};
#[cfg(test)]
pub(crate) use codec::{AGC_HEADER_FIXED_BYTES, AGC_MAX_COINBASE_EXTRA_BYTES};

mod codec;
mod header_view;
mod items;
pub mod lists;
mod notes;
pub mod pruned;

use items::{FoundationPayment, SignedAward, SignedCancel, TermItem};
#[cfg(feature = "test-list7")]
pub use items::{TestSeventhItem, LABEL_TEST_SEVENTH, TEST_LIST_MAX_ITEMS};

pub use header_view::AgcHeaderView;
pub use lists::{list_set, ListId, ListSlot, SlotState, GENESIS_VERSION};
#[cfg(test)]
pub(crate) use items::signed_sync;
pub use items::{
    DecodedLists,
    decode_lists,
    decode_lists_prefix,
    decode_message_items,
    encode_lists,
    encode_message_items,
    item_fee,
    list_encoded_len,
    // Story 16.6 (D-803 2c), VISIBILITY ONLY: the list root and its labels, so a status reply can serve the preimage of `body_root` built by this
    // module's own function. No logic line moved.
    list_root,
    LABEL_AWARDS,
    LABEL_CANCELS,
    LABEL_FOUNDATION,
    LABEL_STAGE_ACTIONS,
    LABEL_TERM,
    StageAction,
    WireItem,
    EMPTY_LISTS_WIRE_BYTES,
    SECTION_AWARDS,
    SECTION_CANCELS,
    SECTION_FOUNDATION,
    SECTION_STAGE_ACTIONS,
    SECTION_TERM,
};
pub use notes::{
    derive_coinbase_note,
    derive_release_note,
    note_leaves,
    note_leaves_for_network,
    note_leaves_with_two_input,
    release_note_opening,
    NoteDeriveError,
    CoinbaseNote,
    NoteLeaf,
    PublicOpening,
    EMPTY_NOTE_ROOT_DEPTH_40,
};

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("LABEL_HEADER", hex::encode(LABEL_HEADER.as_bytes())),
        ("LABEL_MINING", hex::encode(LABEL_MINING.as_bytes())),
        ("LABEL_POW_DATA", hex::encode(LABEL_POW_DATA.as_bytes())),
        ("LABEL_BODY", hex::encode(LABEL_BODY.as_bytes())),
        ("LABEL_TWO_INPUT", hex::encode(LABEL_TWO_INPUT.as_bytes())),
    ]
}

/// Story 26.2: the manifest values of this module and of its private children.
pub(crate) fn all_genesis_values() -> Vec<(&'static str, String)> {
    [genesis_values(), codec::genesis_values(), items::genesis_values(), lists::genesis_values(), notes::genesis_values()].concat()
}

#[cfg(test)]
pub(crate) mod tests;

#[cfg(test)]
mod genesis_manifest_tests;

/// The domain-separation labels (the network's byte is appended by `DomainSeparatedConsensusHasher`). Distinct from
/// the inherited `block_header`, so an AGC header can never collide with a Mimblewimble one.
const LABEL_HEADER: &str = "agc_block_header";
const LABEL_MINING: &str = "agc_block_header.mining";
/// Story 15.1 (DW-107): the digest of a header's `pow_data`, which the header hash chains in place of the raw bytes.
const LABEL_POW_DATA: &str = "agc_block_header.pow_data";
const LABEL_BODY: &str = "agc_body";
/// ⭐ **Story 14.8a (D-222 item 1, D-813 item 1): the SIXTH list's root label**, the two-input payments'. Distinct from every other label (the five list
/// labels of `items.rs`, `agc_body`, the header's three and both transaction-id labels; a test lists them all).
pub(crate) const LABEL_TWO_INPUT: &str = "agc_body.two_input";

fn hasher(label: &'static str, network: Network) -> DomainSeparatedConsensusHasher<BlocksHashDomain, Blake2b<U32>> {
    DomainSeparatedConsensusHasher::new_with_network(label, network)
}

/// Everything that can be wrong with an AGC block, a coinbase, or the derivation of a note, each a distinct, named
/// reason. A payment's own decode reason is carried whole, so the codec's named rejections stay visible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum AgcBlockError {
    /// Above the 2^29 B ceiling (`phase1_math::BLOCK_CEILING_BYTES`, D-25), refused before anything is parsed.
    #[error("a block is at most {max} bytes, got {found}")]
    TooLarge { found: usize, max: usize },
    /// The bytes end inside a section.
    #[error("the block ends inside its {section}: needed {needed} bytes, found {found}")]
    Truncated { section: &'static str, needed: usize, found: usize },
    #[error("the header does not decode: {0}")]
    HeaderDecode(String),
    #[error("the header cannot be encoded: {0}")]
    HeaderEncode(String),
    /// The header decoded, but is not what its own encoding would write back: a block has one encoding.
    #[error("the header is not the canonical encoding of what it decodes to")]
    HeaderNotCanonical,
    /// The declared payment count does not fit the bytes that follow (each payment is at least `each` bytes: the shortest, 751 B).
    #[error("the block declares {count} payments of at least {each} bytes each, but {found} bytes follow the count")]
    PaymentCountMismatch { count: u32, each: usize, found: usize },
    #[error("payment {index}: {source}")]
    Payment { index: usize, source: WireError },
    /// Story 14.8a: a payment of the SIXTH list (the two-input payments) does not decode, or cannot be encoded; its own reason is carried whole.
    #[error("two-input payment {index}: {source}")]
    TwoInputPayment { index: usize, source: WireError },
    /// Story 14.8a: the declared two-input count does not fit the bytes that follow it exactly (at least 793 B each; the sixth list is the block's last).
    #[error("the block declares {count} two-input payments of at least {each} bytes each, but {found} bytes follow the count")]
    TwoInputCountMismatch { count: u32, each: usize, found: usize },
    /// A block has exactly one coinbase output (none in the genesis), never two (I-10: each extra free output is
    /// state a miner imposes for nothing).
    #[error("a block has exactly one coinbase output (none in the genesis), got {found}")]
    CoinbaseOutputCount { found: usize },
    #[error("the coinbase public key is not a canonical field element (it is >= the BN254 scalar modulus)")]
    CoinbaseNonCanonicalPk,
    #[error("the coinbase {field} is {found} bytes, expected exactly {expected}")]
    CoinbaseFieldLength { field: &'static str, expected: usize, found: usize },
    /// A block above the genesis must carry its coinbase; the genesis must carry none (FR3: nothing is allocated).
    #[error("height {height}: the coinbase is {}", placement(.present))]
    CoinbasePlacement { height: u64, present: bool },
    /// The genesis must be empty: no coinbase, no payments and no Mechanism 3 item.
    #[error("the genesis block must have no payments and no items, got {found}")]
    GenesisNotEmpty { found: usize },
    /// Story 2.18, hook (b): a list declares more items than the bytes that remain can hold at that item's smallest size. Refused
    /// before anything is allocated for the count.
    #[error("the {section} list declares {count} items of at least {min_each} bytes each, but only {found} bytes remain")]
    ListCountMismatch { section: &'static str, count: u32, min_each: usize, found: usize },
    /// Story 2.18: one item of an extension list does not decode (or would not decode if it were written).
    #[error("{section} item {index}: {why}")]
    Item { section: &'static str, index: usize, why: &'static str },
    /// Story 17.20: the header's `version` has no entry in the list-set table (`lists::LIST_SETS`): no root and no wire layout exists for it.
    #[error("the block's version {0} has no list set")]
    UnknownListSet(u16),
    /// Story 17.20: a list RETIRED in this version's set carries items; its count must be zero.
    #[error("version {version}: the {list} list is retired and must be empty")]
    ListRetired { list: &'static str, version: u16 },
    /// Story 17.20: a list that is not in this version's set carries items (it has no root and no count to put them in).
    #[error("version {version}: the {list} list is not in the version's list set")]
    ListNotInSet { list: &'static str, version: u16 },
    /// Story 17.20: the pruned record's layout is version 0's; a block of another list set cannot be pruned until its layout exists.
    #[error("version {0}: the pruned record has no layout for this list set")]
    ListSetNotPrunable(u16),
    /// Story 17.21: bytes remain after a list that must be the LAST of its version's set (version 1's test-only seventh list): its count must account for
    /// EXACTLY the remaining bytes. Named, so it is never mistaken for a short count of another list.
    #[error("the {list} must be the block's last list, but {found} bytes remain after it")]
    LastListTail { list: &'static str, found: usize },
    /// Bytes remain after the last list: a block has exactly one encoding.
    #[error("{found} bytes remain after the last list of the block")]
    TrailingBytes { found: usize },
    /// The header's `body_root` is not the `body_root` of this body: the coinbase or a payment (any field, the
    /// proof bytes included) was swapped or altered, or the payments were dropped, added or reordered.
    #[error("the header's body_root does not commit to this body")]
    BodyRootMismatch,
    /// A coinbase maturity of 0 would append a block's own coinbase note in the block that mined it.
    #[error("the coinbase maturity must be at least 1 block")]
    ZeroMaturity,
    /// A derived coinbase amount that a note cannot hold: the circuit's `amount` is a `u64`.
    #[error("the coinbase amount {amount} does not fit a note's u64 amount")]
    CoinbaseAmountTooLarge { amount: u128 },
    /// Story 2.19: a stage release's `due` that a note cannot hold (registration bounds an award's total at u64, so this is a defence).
    #[error("the release amount {due} does not fit a note's u64 amount")]
    ReleaseAmountTooLarge { due: u128 },
    /// The matured coinbase given (or missing) is not the note of block `height - maturity`.
    #[error(
        "height {height}, maturity {maturity}: expected the matured coinbase of block {expected:?}, given {given:?}"
    )]
    MaturedCoinbase { height: u64, maturity: u64, expected: Option<u64>, given: Option<u64> },
    /// A 32-byte field of a message (proto) has another length.
    #[error("{field} is {found} bytes, expected exactly {expected}")]
    BadFieldLength { field: &'static str, expected: usize, found: usize },
    /// A field of a message (proto) is not a valid value of its type (an unknown algorithm, a missing message).
    #[error("{0}")]
    Invalid(String),
    /// The embedded genesis verification key failed its own check, so no payment layout can be trusted.
    #[error("the genesis verification key is unusable: {0}")]
    Vk(String),
}

fn placement(present: &bool) -> &'static str {
    if *present {
        "present, but the genesis carries none"
    } else {
        "missing"
    }
}

/// The one coinbase output of a block, `(pk, tag_field)`: **all the miner chooses** (D-41 item 6). The node derives
/// the rest of the note (`derive_coinbase_note`): `amount = reward + fees - P`, `r = height`, `stamp =
/// epoch_at_height_in(height, blocks_per_epoch)` (the network's epoch length). A wallet finds its coinbase notes by `pk` in the block, not by view tag; a miner should
/// use a fresh `pk` per block (guidance, not consensus).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CoinbaseOutput {
    /// A canonical field element (`< r`): the note's owner key, `H(TAG_PK, sk)` for the miner's secret key.
    pub pk: Field,
    /// Exactly 32 bytes (D-17), content unconstrained: the tag field of the coinbase note.
    pub tag_field: [u8; TAG_FIELD_LEN],
}

impl CoinbaseOutput {
    /// Refuses a `pk` that is not a canonical field element.
    pub fn new(pk: Field, tag_field: [u8; TAG_FIELD_LEN]) -> Result<Self, AgcBlockError> {
        if is_canonical_field(&pk) {
            Ok(CoinbaseOutput { pk, tag_field })
        } else {
            Err(AgcBlockError::CoinbaseNonCanonicalPk)
        }
    }

    /// The boundary a message (proto) crosses: the shape of a coinbase output, each violation a named reason
    /// (a `pk` or tag field of the wrong length, a `pk` that is not canonical).
    pub fn from_slices(pk: &[u8], tag_field: &[u8]) -> Result<Self, AgcBlockError> {
        let pk: Field = pk
            .try_into()
            .map_err(|_| AgcBlockError::CoinbaseFieldLength { field: "pk", expected: 32, found: pk.len() })?;
        let tag_field: [u8; TAG_FIELD_LEN] = tag_field.try_into().map_err(|_| AgcBlockError::CoinbaseFieldLength {
            field: "tag_field",
            expected: TAG_FIELD_LEN,
            found: tag_field.len(),
        })?;
        Self::new(pk, tag_field)
    }
}

/// The header's `body_root` (D-41 item 2, second amendment; **amended by D-86, the founder, 2026-10-09: the proof bytes are
/// bound**): a domain-separated Blake2b-256, outside the circuit, made by the block hash's own hasher
/// (`DomainSeparatedConsensusHasher<BlocksHashDomain, Blake2b<U32>>`) under the label `agc_body` and the network's byte, so
/// a body of one network is never another's and it is **not** a Poseidon2 tag (the circuit and its five-tag registry are
/// unchanged, and so is the vk). It commits to **the coinbase and, for every payment, its transaction id**
/// ([`PaymentTransaction::transaction_id_for_network`]: a hash of the whole compressed canonical encoding, public inputs
/// **and proof bytes**), so a proof-variant of a payment is a different body, a different header and a different block
/// needing fresh proof of work.
///
/// **The byte encoding** (every integer little-endian, as borsh writes it; fixed-size throughout, so no two bodies
/// share a preimage):
///
/// ```text
/// [domain tag: len u64 ‖ "com.tari.base_layer.core.blocks" ‖ ".v0." ‖ "agc_body.n<network byte>"]   (tari_crypto's)
/// count            u32     the number of payments
/// coinbase present u8      0 = none (the genesis only), 1 = one output
/// [ pk 32 B ‖ tag_field 32 B ]                                    only when the coinbase is present
/// for each payment, in body order:
///   its transaction id, 32 B  (`PaymentTransaction::transaction_id_for_network`, validation/payment/wire.rs)
/// ```
///
/// A payment the layout cannot hold has no wire bytes, so the body has no `body_root` (refused by name, with its index).
///
/// ⭐ **Why the id and not 392 statement bytes plus a `proof_root` field (D-86).** The proof bytes were left out of
/// `body_root` (H-7) and the attack that left open (one valid proof of work, a bad proof, change one proof byte and
/// resubmit: ~46,295 verifications for the price of one proof of work) was a speed attack. Chaining the id that has
/// existed since Story 2.4 adds **no header field** and costs the transaction nothing (the proof is already on the wire). It
/// is **not** free for the node to *check*: the outer hash takes 32 B a payment instead of 392, but each id is itself a hash of
/// the payment's whole encoding (6,920 B then; 778 B from Story 14.8; 751 B, or 1,551 B behind a trailer, since Story 24.7a), so `body_root` of a full block is one pass over the block's bytes, measured at ~0.6 s
/// for 46,296 payments on the reference laptop against ~0.04 s before (Jean's I-10 measurement:
/// `agc_block_binding_the_proof_bytes_costs_one_pass_of_hashing_and_no_verification_i10_measurement`), about 0.2% of the ~270
/// core-seconds of verification the same block costs. The nullifier remains the double-spend guard.
///
/// ⚠️ This clears no I-9 gate: it is a Blake2b hash outside the circuit and touches no witness, constraint or vk.
///
/// ⭐ **Story 2.18: the extension lists (`design.md` §2 "Extension lists").** After the payments, the hash absorbs **one 32-byte
/// list root for each extension list, in a fixed order**: awards, stage actions, cancellations. A list's root is
/// `list_root` (`items.rs`): a Blake2b-256 under the label `agc_body.awards` / `agc_body.stage_actions` / `agc_body.cancels` and
/// the network's byte, over the list's wire bytes (the u32 LE count, then every item, length-prefixed as a byte string is). An
/// EMPTY list is the hash, under its label, of the preimage `04 00 00 00 ‖ 00 00 00 00` (the byte string's u32 LE length 4, then the u32 LE count 0): a fixed, documented value, pinned by a known-answer vector, so a
/// block without items keeps a deterministic root. **Story 8.7d's Foundation-payment list slots in as a FOURTH root at the end,
/// under its own label, with no second scheme**: appending a list appends one root, and no existing root moves.
///
/// ```text
/// ...the payments' transaction ids, as above...
/// awards_root          32 B   list_root("agc_body.awards", awards)
/// stage_actions_root   32 B   list_root("agc_body.stage_actions", stage actions)
/// cancels_root         32 B   list_root("agc_body.cancels", cancellations)
/// foundation_root      32 B   list_root("agc_body.foundation", Foundation payments)   (Story 8.7d, D-206)
/// term_root            32 B   list_root("agc_body.term", term decision items)         (Story 10.2, D-215)
/// two_input_root       32 B   two_input_root_from_ids(two-input transaction ids)     (Story 14.8a, D-813)
/// ```
///
/// ⭐ **Story 14.8a: the SIXTH root, the two-input payments', appended LAST (D-222: appending a list moves no existing root).** Unlike the five item lists'
/// roots it is built from TRANSACTION IDS, not wire bytes (D-813 item 1), as the first list's payments enter this hash: so a pruned record, which keeps
/// statement + `H(proof)` and not the proof, rebuilds it. `two_input_root = H("agc_body.two_input", network ‖ u32 LE count ‖ id_0 ‖ … ‖ id_{n-1})`, each id
/// the two-input transaction id (`agc_transaction.two_input`). An empty list is `H("agc_body.two_input", network ‖ 00 00 00 00)`, pinned by a known answer.
pub fn body_root_for_network(
    network: Network,
    version: u16,
    coinbase: Option<&CoinbaseOutput>,
    payments: &[PaymentTransaction],
) -> Result<FixedHash, AgcBlockError> {
    body_root_with_lists(network, version, coinbase, payments, &[], &[], &[], &[], &[], &[])
}

/// ⭐ **Story 17.21 (`test-list7` only): [`body_root_with_lists`] for a body that also carries the test-only seventh list.** The one implementation of the fold; the
/// function without the extra list passes none.
#[cfg(feature = "test-list7")]
#[allow(clippy::too_many_arguments)]
pub fn body_root_with_lists_and_test_seventh(
    network: Network,
    version: u16,
    coinbase: Option<&CoinbaseOutput>,
    payments: &[PaymentTransaction],
    awards: &[SignedAward],
    stage_actions: &[StageAction],
    cancels: &[SignedCancel],
    foundation: &[FoundationPayment],
    term: &[TermItem],
    two_input: &[TwoInputPayment],
    test_seventh: &[TestSeventhItem],
) -> Result<FixedHash, AgcBlockError> {
    let (ids, two_input_ids) = payment_ids(network, payments, two_input)?;
    body_root_from_ids_and_test_seventh(network, version, coinbase, &ids, awards, stage_actions, cancels, foundation, term, &two_input_ids, test_seventh)
}

/// [`body_root_for_network`] for a body that carries Mechanism 3 items (Story 2.18) and two-input payments (Story 14.8a): the one implementation.
#[allow(clippy::too_many_arguments)]
pub fn body_root_with_lists(
    network: Network,
    version: u16,
    coinbase: Option<&CoinbaseOutput>,
    payments: &[PaymentTransaction],
    awards: &[SignedAward],
    stage_actions: &[StageAction],
    cancels: &[SignedCancel],
    foundation: &[FoundationPayment],
    term: &[TermItem],
    two_input: &[TwoInputPayment],
) -> Result<FixedHash, AgcBlockError> {
    let (ids, two_input_ids) = payment_ids(network, payments, two_input)?;
    body_root_from_ids(network, version, coinbase, &ids, awards, stage_actions, cancels, foundation, term, &two_input_ids)
}

/// The transaction ids of the one-input and the two-input payments, each refusal naming its index.
fn payment_ids(
    network: Network,
    payments: &[PaymentTransaction],
    two_input: &[TwoInputPayment],
) -> Result<(Vec<FixedHash>, Vec<FixedHash>), AgcBlockError> {
    let mut ids = Vec::with_capacity(payments.len());
    for (index, payment) in payments.iter().enumerate() {
        ids.push(
            payment
                .transaction_id_for_network(network)
                .map_err(|source| AgcBlockError::Payment { index, source })?,
        );
    }
    Ok((ids, two_input_ids_for_network(network, two_input)?))
}

/// The transaction id of every two-input payment, in list order (`TwoInputPayment::transaction_id_for_network`), each refusal naming its index.
pub fn two_input_ids_for_network(network: Network, two_input: &[TwoInputPayment]) -> Result<Vec<FixedHash>, AgcBlockError> {
    two_input
        .iter()
        .enumerate()
        .map(|(index, p)| p.transaction_id_for_network(network).map_err(|source| AgcBlockError::TwoInputPayment { index, source }))
        .collect()
}

/// **The sixth list's root (Story 14.8a, D-813 item 1), from the two-input payments' transaction ids**: `H("agc_body.two_input", network ‖ u32 LE count ‖
/// id_0 ‖ … ‖ id_{n-1})`. The one definition; [`body_root_from_ids`] absorbs it last.
pub fn two_input_root_from_ids(network: Network, ids: &[FixedHash]) -> Result<FixedHash, AgcBlockError> {
    let count = u32::try_from(ids.len()).map_err(|_| AgcBlockError::TooLarge { found: usize::MAX, max: MAX_BLOCK_BYTES })?;
    let mut h = hasher(LABEL_TWO_INPUT, network);
    h.update_consensus_encode(&count);
    for id in ids {
        h.update_consensus_encode(id);
    }
    Ok(h.finalize().into())
}

/// **The one implementation of `body_root`, from the payments' transaction IDS** (Story 6.4 split it out of [`body_root_with_lists`], which
/// computes the ids and calls this). A pruned block keeps the 32-byte id of each payment and not its proof, so the id is all it has; the root
/// it recomputes is therefore the same function, not a copy of it.
///
/// ⭐ **Story 17.20: a function of the header's `version`.** The roots folded after the coinbase and the payment ids are the version's ordered
/// list set (`lists::list_set`), each list's root in the table's order; a list outside the set has no root, a retired list's root is folded
/// and its items must be none. A version with no table entry is `UnknownListSet`. **At version 0 the value is, byte for byte, what the
/// fixed six-root fold gave before.**
#[allow(clippy::too_many_arguments)]
pub fn body_root_from_ids(
    network: Network,
    version: u16,
    coinbase: Option<&CoinbaseOutput>,
    ids: &[FixedHash],
    awards: &[SignedAward],
    stage_actions: &[StageAction],
    cancels: &[SignedCancel],
    foundation: &[FoundationPayment],
    term: &[TermItem],
    two_input_ids: &[FixedHash],
) -> Result<FixedHash, AgcBlockError> {
    body_root_fold(
        network,
        version,
        coinbase,
        ids,
        awards,
        stage_actions,
        cancels,
        foundation,
        term,
        two_input_ids,
        #[cfg(feature = "test-list7")]
        &[],
    )
}

/// Story 17.21 (`test-list7` only): [`body_root_from_ids`] with the test-only seventh list's items.
#[cfg(feature = "test-list7")]
#[allow(clippy::too_many_arguments)]
pub fn body_root_from_ids_and_test_seventh(
    network: Network,
    version: u16,
    coinbase: Option<&CoinbaseOutput>,
    ids: &[FixedHash],
    awards: &[SignedAward],
    stage_actions: &[StageAction],
    cancels: &[SignedCancel],
    foundation: &[FoundationPayment],
    term: &[TermItem],
    two_input_ids: &[FixedHash],
    test_seventh: &[TestSeventhItem],
) -> Result<FixedHash, AgcBlockError> {
    body_root_fold(network, version, coinbase, ids, awards, stage_actions, cancels, foundation, term, two_input_ids, test_seventh)
}

/// The one fold behind [`body_root_from_ids`] (the list-set loop below is the only one).
#[allow(clippy::too_many_arguments)]
fn body_root_fold(
    network: Network,
    version: u16,
    coinbase: Option<&CoinbaseOutput>,
    ids: &[FixedHash],
    awards: &[SignedAward],
    stage_actions: &[StageAction],
    cancels: &[SignedCancel],
    foundation: &[FoundationPayment],
    term: &[TermItem],
    two_input_ids: &[FixedHash],
    #[cfg(feature = "test-list7")] test_seventh: &[TestSeventhItem],
) -> Result<FixedHash, AgcBlockError> {
    let set = lists::resolve(version)?;
    lists::check_lists_allowed(set, version, |list| match list {
        ListId::Awards => awards.len(),
        ListId::StageActions => stage_actions.len(),
        ListId::Cancels => cancels.len(),
        ListId::Foundation => foundation.len(),
        ListId::Term => term.len(),
        ListId::TwoInput => two_input_ids.len(),
        #[cfg(feature = "test-list7")]
        ListId::TestSeventh => test_seventh.len(),
    })?;
    let count = u32::try_from(ids.len())
        .map_err(|_| AgcBlockError::TooLarge { found: usize::MAX, max: MAX_BLOCK_BYTES })?;
    let mut h = hasher(LABEL_BODY, network);
    h.update_consensus_encode(&count);
    match coinbase {
        None => h.update_consensus_encode(&0u8),
        Some(c) => {
            h.update_consensus_encode(&1u8);
            h.update_consensus_encode(&c.pk);
            h.update_consensus_encode(&c.tag_field);
        },
    }
    for id in ids {
        h.update_consensus_encode(id);
    }
    for slot in set {
        let root = match slot.list {
            ListId::Awards => items::list_root(network, items::LABEL_AWARDS, awards)?,
            ListId::StageActions => items::list_root(network, items::LABEL_STAGE_ACTIONS, stage_actions)?,
            ListId::Cancels => items::list_root(network, items::LABEL_CANCELS, cancels)?,
            ListId::Foundation => items::list_root(network, items::LABEL_FOUNDATION, foundation)?,
            ListId::Term => items::list_root(network, items::LABEL_TERM, term)?,
            // Story 14.8a: the two-input root is built from transaction ids.
            ListId::TwoInput => two_input_root_from_ids(network, two_input_ids)?,
            // Story 17.21: the test-only seventh list's root, by the same `list_root` construction as the five item lists.
            #[cfg(feature = "test-list7")]
            ListId::TestSeventh => items::list_root(network, items::LABEL_TEST_SEVENTH, test_seventh)?,
        };
        h.update_consensus_encode(&root);
    }
    Ok(h.finalize().into())
}

/// AGC's block header (D-41): the inherited `version`, `height`, `prev_hash`, `timestamp`, `pow` and `nonce`, plus
/// `note_root` and `body_root`. Every Mimblewimble root and offset (`input_mr`, `output_mr`, `block_output_mr`,
/// `output_smt_size`, `kernel_mr`, `kernel_mmr_size`, `total_kernel_offset`, `total_script_offset`) is absent.
/// The header hash binds `H(pow_data)`, not the raw bytes (Story 15.1, DW-107); the bytes stay in the header and the
/// wire size is unchanged. ⚠️ Genesis-frozen once shipped.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, BorshSerialize, BorshDeserialize)]
pub struct AgcBlockHeader {
    pub version: u16,
    /// Height since the genesis (height 0).
    pub height: u64,
    pub prev_hash: BlockHash,
    pub timestamp: EpochTime,
    /// The note tree's root after this block's leaves are appended (`note_leaves`): a BN254 field element, the
    /// Poseidon2 root of `circuits/plonk/REGISTRY.md` §3.3, **not** a Blake2b hash.
    pub note_root: Field,
    /// `body_root_for_network` of this block's body: the coinbase and every payment's transaction id (so every payment field, the proof bytes included, D-86).
    pub body_root: FixedHash,
    /// The merge-mining proof; AGC accepts Monero RandomX only (Story 2.2).
    pub pow: ProofOfWork,
    pub nonce: u64,
}

impl AgcBlockHeader {
    /// The boundary a message (proto) crosses, shared by every conversion so none has its own copy of the rules:
    /// `prev_hash`, `note_root` and `body_root` must each be exactly 32 bytes, and `version` must fit a `u16`.
    /// (`note_root` is not required to be canonical here: no honest recomputation ever equals a non-canonical one, so
    /// the comparison with the recomputed root is what refuses it.)
    pub fn from_parts(
        version: u32,
        height: u64,
        prev_hash: &[u8],
        timestamp: u64,
        note_root: &[u8],
        body_root: &[u8],
        pow: ProofOfWork,
        nonce: u64,
    ) -> Result<Self, AgcBlockError> {
        let field32 = |field: &'static str, bytes: &[u8]| -> Result<Field, AgcBlockError> {
            bytes
                .try_into()
                .map_err(|_| AgcBlockError::BadFieldLength { field, expected: 32, found: bytes.len() })
        };
        Ok(AgcBlockHeader {
            version: u16::try_from(version).map_err(|_| AgcBlockError::Invalid("header version too large".into()))?,
            height,
            prev_hash: FixedHash::from(field32("prev_hash", prev_hash)?),
            timestamp: EpochTime::from(timestamp),
            note_root: field32("note_root", note_root)?,
            body_root: FixedHash::from(field32("body_root", body_root)?),
            pow,
            nonce,
        })
    }

    /// What the merge-mining tag commits to: everything except the proof of work and the nonce, so mining can vary
    /// them (as `BlockHeader::mining_hash`).
    pub fn mining_hash_for_network(&self, network: Network) -> FixedHash {
        Self::mining_hash_of_parts(
            network,
            self.version,
            self.height,
            &self.prev_hash,
            self.timestamp,
            &self.note_root,
            &self.body_root,
        )
    }

    /// The mining hash from its parts, the ONE definition site of its formula (Story 15.2): a node that keeps a pruned header (no `pow`, no
    /// `nonce`) recomputes the block hash from these without building a throwaway header.
    pub fn mining_hash_of_parts(
        network: Network,
        version: u16,
        height: u64,
        prev_hash: &BlockHash,
        timestamp: EpochTime,
        note_root: &Field,
        body_root: &FixedHash,
    ) -> FixedHash {
        hasher(LABEL_MINING, network)
            .chain(&version)
            .chain(&height)
            .chain(prev_hash)
            .chain(&timestamp)
            .chain(note_root)
            .chain(body_root)
            .finalize()
            .into()
    }

    pub fn mining_hash(&self) -> FixedHash {
        self.mining_hash_for_network(Network::get_current_or_user_setting_or_default())
    }

    /// As `BlockHeader::merge_mining_hash`: the mining hash.
    pub fn merge_mining_hash(&self) -> FixedHash {
        self.mining_hash()
    }

    /// [`AgcBlockHeader::merge_mining_hash`] under a named network (the mining hash for that network).
    pub fn merge_mining_hash_for_network(&self, network: Network) -> FixedHash {
        self.mining_hash_for_network(network)
    }

    /// The digest of `pow_data` (Story 15.1, DW-107, the founder 2026-11-06): Blake2b-256 under `LABEL_POW_DATA` and the
    /// network's byte (`DomainSeparatedConsensusHasher`), over the borsh encoding of `pow_data`: a `u32` little-endian
    /// length, then the bytes. The header hash chains this digest, not the bytes, so a node that keeps the digest may
    /// later drop the bytes (Story 15.2) and still name the header. The one definition site of this digest.
    pub fn pow_data_digest_for_network(&self, network: Network) -> FixedHash {
        hasher(LABEL_POW_DATA, network).chain(&self.pow.pow_data).finalize().into()
    }

    /// The header hash from its parts, the one definition site of the formula (D-38): under `LABEL_HEADER` and the
    /// network's byte, the mining hash, the algorithm byte exactly as `ProofOfWork` encodes it, the digest of
    /// `pow_data`, and the nonce (`u64` little-endian). A node that holds only the digest calls this (Story 15.2).
    pub fn header_hash_of_parts(
        network: Network,
        mining_hash: &FixedHash,
        pow_algo: PowAlgorithm,
        pow_data_digest: &FixedHash,
        nonce: u64,
    ) -> FixedHash {
        hasher(LABEL_HEADER, network)
            .chain(mining_hash)
            .chain(&pow_algo)
            .chain(pow_data_digest)
            .chain(&nonce)
            .finalize()
            .into()
    }

    /// The block hash: the mining hash, the algorithm, the digest of `pow_data` and the nonce, under this header's own
    /// domain (Story 15.1). `pow_data` is still carried in full and still read raw by the proof-of-work check.
    pub fn hash_for_network(&self, network: Network) -> FixedHash {
        Self::header_hash_of_parts(
            network,
            &self.mining_hash_for_network(network),
            self.pow.pow_algo,
            &self.pow_data_digest_for_network(network),
            self.nonce,
        )
    }

    pub fn hash(&self) -> FixedHash {
        self.hash_for_network(Network::get_current_or_user_setting_or_default())
    }

    pub fn timestamp(&self) -> EpochTime {
        self.timestamp
    }

    pub fn pow_algo(&self) -> PowAlgorithm {
        self.pow.pow_algo
    }
}

/// A block's body: the coinbase output (`None` only in the genesis), the payments, and (Story 2.18) the three Mechanism 3
/// lists, in consensus order, then (Story 8.7d) the Foundation's payments. ⛔ The order ACROSS the lists is a consensus rule
/// (`design.md` §2.6): awards, then stage actions, then cancellations, then Foundation payments, each in list position. ⛔ The award format is `[CANDIDATE]` until Q-C13 and Story 1.12.
#[derive(Clone, Debug, Default)]
pub struct AgcBlockBody {
    pub coinbase: Option<CoinbaseOutput>,
    pub payments: Vec<PaymentTransaction>,
    /// New awards (`SignedAward`): each registers and claims under the city's cap, and pays its fee (D-128).
    pub awards: Vec<SignedAward>,
    /// Stage syncs and releases (Story 9.1): each is judged before staging and applied in the block's one batch, paying its fee (D-128).
    pub stage_actions: Vec<StageAction>,
    /// Cancellations (`SignedCancel`).
    pub cancels: Vec<SignedCancel>,
    /// **Story 8.7d (D-206): the Foundation's payments to people**, the FOURTH list, in `seq` order. At most `FOUNDATION_MAX_PAYMENTS_PER_BLOCK`
    /// (`mechanisms.md` §2); each at least `MIN_FOUNDATION_PAYMENT`; bytes inside M3's 5 % share. Applied LAST in a block.
    pub foundation_payments: Vec<FoundationPayment>,
    /// **Story 10.2 (D-208, D-215): the Foundation's term decision**, the FIFTH list: at most one seal (first) and `TERM_CHUNKS_PER_BLOCK` chunks
    /// (`mechanisms.md` §3 item 9); bytes inside M3's 5 % share; the Foundation's balance pays their fee. Applied LAST in a block, after the
    /// Foundation's payments. ⭐ **Story 16.24 (D-812): and, after any seal and chunk, at most `REKEY_ITEMS_PER_BLOCK` city re-key batches** (tag
    /// `0x02`, `mechanisms.md` §5 item 11): the list is "the Foundation's signed items", and its label is NOT renamed (a rename would move every
    /// `body_root`); a block without a batch pays 0 bytes for the new kind.
    pub term_items: Vec<TermItem>,
    /// ⭐ **Story 14.8a (D-234 section 3, D-222's first real use, D-813): the two-input payments**, the SIXTH list, LAST on the wire and in `body_root`
    /// (ids-based). Each spends two notes under the two-input key; its two nullifiers join the ONE nullifier set (I-11) with the first list's; its two
    /// `(city, owed, age)` tuples are credited right after the one-input payments' credits, and its two outputs enter the tree right after theirs
    /// (`design.md` §2.6: the wire order and the effect order differ on purpose).
    pub two_input_payments: Vec<TwoInputPayment>,
    /// ⭐ **Story 17.21 (D-828; `test-list7` only): the test-only SEVENTH list**, in a version-1 body only (a non-empty list at a version whose set lacks it is
    /// refused by name, `ListNotInSet`). The field does not exist in a build without the feature, so the default body, its wire bytes and its `body_root`
    /// are what Story 17.20 pins.
    #[cfg(feature = "test-list7")]
    pub test_seventh: Vec<TestSeventhItem>,
}

impl AgcBlockBody {
    /// The `body_root` of this body, the value the header's `body_root` must equal ([`body_root_for_network`]).
    /// ⭐ Story 17.20: `version` is the header's (the list set is a function of it).
    pub fn body_root_for_network(&self, network: Network, version: u16) -> Result<FixedHash, AgcBlockError> {
        #[cfg(feature = "test-list7")]
        return body_root_with_lists_and_test_seventh(
            network,
            version,
            self.coinbase.as_ref(),
            &self.payments,
            &self.awards,
            &self.stage_actions,
            &self.cancels,
            &self.foundation_payments,
            &self.term_items,
            &self.two_input_payments,
            &self.test_seventh,
        );
        #[cfg(not(feature = "test-list7"))]
        body_root_with_lists(
            network,
            version,
            self.coinbase.as_ref(),
            &self.payments,
            &self.awards,
            &self.stage_actions,
            &self.cancels,
            &self.foundation_payments,
            &self.term_items,
            &self.two_input_payments,
        )
    }

    pub fn body_root(&self, version: u16) -> Result<FixedHash, AgcBlockError> {
        self.body_root_for_network(Network::get_current_or_user_setting_or_default(), version)
    }

    /// **Story 14.8a (I-11): every nullifier this body spends, in EFFECT order**: each one-input payment's, then each two-input payment's a, then b. The
    /// ONE enumeration the state's duplicate check and its insertion pass share, so they cannot disagree about which nullifiers a block spends.
    pub fn spent_nullifiers(&self) -> impl Iterator<Item = Field> + '_ {
        self.payments.iter().map(|p| p.nullifier).chain(self.two_input_payments.iter().flat_map(|p| p.nullifiers()))
    }

    /// **Story 14.8a: every `(city, owed)` this body's payments credit, in EFFECT order**: each one-input payment's tuple, then each two-input payment's
    /// tuple a, then tuple b (`design.md` §2.6). The ONE enumeration the judging pass, the apply and the public audit share.
    pub fn payment_credits(&self) -> impl Iterator<Item = (u32, u64)> + '_ {
        self.payments.iter().map(|p| (u32::from(p.city), p.owed)).chain(
            self.two_input_payments
                .iter()
                .flat_map(|p| p.tuples().into_iter().map(|(_, city, owed)| (city, owed))),
        )
    }

    /// The transaction id of every two-input payment (the sixth list), in list order.
    pub fn two_input_ids_for_network(&self, network: Network) -> Result<Vec<FixedHash>, AgcBlockError> {
        two_input_ids_for_network(network, &self.two_input_payments)
    }

    /// The transaction id of every ONE-input payment, in body order (`PaymentTransaction::transaction_id_for_network`).
    pub fn transaction_ids_for_network(&self, network: Network) -> Result<Vec<FixedHash>, AgcBlockError> {
        self.payments
            .iter()
            .enumerate()
            .map(|(index, p)| {
                p.transaction_id_for_network(network)
                    .map_err(|source| AgcBlockError::Payment { index, source })
            })
            .collect()
    }

    pub fn transaction_ids(&self) -> Result<Vec<FixedHash>, AgcBlockError> {
        self.transaction_ids_for_network(Network::get_current_or_user_setting_or_default())
    }

    /// The note-tree leaves this block appends at `height`, in consensus order: first the matured coinbase note of
    /// block `height - maturity`, then each one-input payment's `out0` and `out1`, then (Story 14.8a) each two-input payment's.
    /// See [`note_leaves_with_two_input`]. `maturity` is `AGC_COINBASE_MATURITY` (`note_leaves_for_network` reads it for a network).
    pub fn note_leaves(
        &self,
        height: u64,
        maturity: u64,
        matured_coinbase: Option<&CoinbaseNote>,
    ) -> Result<Vec<NoteLeaf>, AgcBlockError> {
        note_leaves_with_two_input(height, maturity, matured_coinbase, &self.payments, &self.two_input_payments)
    }

    /// [`AgcBlockBody::note_leaves`] with `maturity` read from `AGC_COINBASE_MATURITY` for `network`.
    pub fn note_leaves_for_network(
        &self,
        network: Network,
        height: u64,
        matured_coinbase: Option<&CoinbaseNote>,
    ) -> Result<Vec<NoteLeaf>, AgcBlockError> {
        note_leaves_with_two_input(
            height,
            tari_transaction_components::consensus::ConsensusConstants::agc_coinbase_maturity(network),
            matured_coinbase,
            &self.payments,
            &self.two_input_payments,
        )
    }

    /// Story 14.8a: the bytes of the two-input list on the wire (its `u32` count and every payment at its own length: 793 or 1,593 B), a term of [`encoded_len`](Self::encoded_len).
    pub fn two_input_encoded_len(&self) -> usize {
        codec::two_input_list_len(&self.two_input_payments)
    }
}

/// An AGC block.
#[derive(Clone, Debug)]
pub struct AgcBlock {
    pub header: AgcBlockHeader,
    pub body: AgcBlockBody,
}

/// The structural rules that need only the **counts** of a block's sections and its height, so they can run before any
/// payment is decoded or built (D-26/I-10: cheap before expensive), on the binary path (`from_bytes`, right after the
/// count is read) and on the message path (`from_message`) by this one function: at most one coinbase output, never
/// two (each extra free output is state a miner imposes for nothing); the genesis has no coinbase and no payment (FR3:
/// nothing is allocated at genesis); every block above it has exactly one coinbase.
pub(crate) fn check_declared_shape(
    height: u64,
    coinbase: usize,
    payments: usize,
    items: usize,
) -> Result<(), AgcBlockError> {
    if coinbase > 1 {
        return Err(AgcBlockError::CoinbaseOutputCount { found: coinbase });
    }
    match (height, coinbase) {
        (0, 1) => Err(AgcBlockError::CoinbasePlacement { height, present: true }),
        (0, _) if payments > 0 || items > 0 => {
            Err(AgcBlockError::GenesisNotEmpty { found: payments.saturating_add(items) })
        },
        (h, 0) if h > 0 => Err(AgcBlockError::CoinbasePlacement { height, present: false }),
        _ => Ok(()),
    }
}

/// How many items of each extension list a block declares, for the rules that need only counts (Story 2.18).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ListCounts {
    pub awards: usize,
    pub stage_actions: usize,
    pub cancels: usize,
    pub foundation: usize,
    pub term: usize,
    /// Story 17.21 (`test-list7` only).
    #[cfg(feature = "test-list7")]
    pub test_seventh: usize,
}

impl ListCounts {
    pub(crate) fn total(&self) -> usize {
        self.awards.saturating_add(self.stage_actions).saturating_add(self.cancels).saturating_add(self.foundation).saturating_add(self.term)
    }
}

impl AgcBlock {
    pub fn new(header: AgcBlockHeader, body: AgcBlockBody) -> Self {
        AgcBlock { header, body }
    }

    /// The one boundary every message (proto: p2p and gRPC) crosses, so no conversion has its own copy of the rules.
    /// A proto3 message cannot say "exactly one coinbase", "exactly 32 bytes" or "a canonical field element", so:
    ///
    /// 1. **by count and height alone, before anything is built** (`check_declared_shape`): a second coinbase output,
    ///    a coinbase in the genesis or none above it, and **payments or items in a height-0 block** are refused by name;
    /// 2. **bounded by the ceiling before any payment is built** (`codec::check_declared_size`): a message whose
    ///    payments could not fit `phase1_math::BLOCK_CEILING_BYTES` is refused before the first proof is decoded
    ///    (each payment costs a curve-point decode, and a message is as unauthenticated as bytes are);
    /// 3. then the coinbase, then every payment, through the checks a binary decode makes (`CoinbaseOutput::from_slices`,
    ///    `PaymentTransaction::into_canonical`: the proof first), each failure naming its payment's index.
    pub fn from_message<C, P>(
        header: AgcBlockHeader,
        coinbase: Vec<C>,
        payments: Vec<P>,
        awards: Vec<Vec<u8>>,
        stage_actions: Vec<Vec<u8>>,
        cancels: Vec<Vec<u8>>,
        foundation_payments: Vec<Vec<u8>>,
        term_items: Vec<Vec<u8>>,
        two_input_payments: Vec<Vec<u8>>,
    ) -> Result<Self, AgcBlockError>
    where
        CoinbaseOutput: TryFrom<C, Error = AgcBlockError>,
        PaymentTransaction: TryFrom<P, Error = WireError>,
    {
        let counts = ListCounts {
            awards: awards.len(),
            stage_actions: stage_actions.len(),
            cancels: cancels.len(),
            foundation: foundation_payments.len(),
            term: term_items.len(),
            // The message (proto) form has no seventh list: an empty one (a version-1 block with none) is all a message can say.
            #[cfg(feature = "test-list7")]
            test_seventh: 0,
        };
        // Story 14.8a: a two-input payment is a payment (the genesis carries none of either shape).
        check_declared_shape(header.height, coinbase.len(), payments.len().saturating_add(two_input_payments.len()), counts.total())?;
        codec::check_declared_size(&header, coinbase.len(), payments.len(), counts, two_input_payments.len())?;
        let coinbase = coinbase.into_iter().next().map(CoinbaseOutput::try_from).transpose()?;
        // Each item arrives as its canonical wire encoding and goes through the SAME decode a binary block does (`WireItem`),
        // and must be exactly one item: no byte left over.
        let awards = items::decode_message_items::<SignedAward>(&awards)?;
        let stage_actions = items::decode_message_items::<StageAction>(&stage_actions)?;
        let cancels = items::decode_message_items::<SignedCancel>(&cancels)?;
        let foundation_payments = items::decode_message_items::<FoundationPayment>(&foundation_payments)?;
        let term_items = items::decode_message_items::<TermItem>(&term_items)?;
        let payments = payments
            .into_iter()
            .enumerate()
            .map(|(index, p)| {
                PaymentTransaction::try_from(p).map_err(|source| AgcBlockError::Payment { index, source })
            })
            .collect::<Result<Vec<_>, _>>()?;
        // Story 14.8a: each element is ONE two-input payment's canonical wire encoding (793 B, or 1,593 B behind a trailer), through the SAME decode a binary block uses (byte 0's
        // reserved range, the exact length, the proof's codec, the five field elements): a message cannot say what a block cannot.
        let two_input_payments = two_input_payments
            .iter()
            .enumerate()
            .map(|(index, w)| TwoInputPayment::from_wire_bytes(w).map_err(|source| AgcBlockError::TwoInputPayment { index, source }))
            .collect::<Result<Vec<_>, _>>()?;
        let block = AgcBlock {
            header,
            body: AgcBlockBody {
                coinbase,
                payments,
                awards,
                stage_actions,
                cancels,
                foundation_payments,
                term_items,
                two_input_payments,
                #[cfg(feature = "test-list7")]
                test_seventh: Vec::new(),
            },
        };
        block.check_shape()?;
        Ok(block)
    }

    /// The block hash: the header's.
    pub fn hash_for_network(&self, network: Network) -> FixedHash {
        self.header.hash_for_network(network)
    }

    pub fn hash(&self) -> FixedHash {
        self.header.hash()
    }

    /// The coinbase's shape follows the height: every block above the genesis has exactly one, and the genesis has
    /// none and no payments (FR3: nothing is allocated at genesis). A coinbase `pk` must be a canonical field element:
    /// the encoder and the outbound conversions refuse what the decoder refuses. **And the ceiling**: a block whose
    /// canonical encoding would exceed `MAX_BLOCK_BYTES` is refused by its counts (`TooLarge`), before a payment is
    /// encoded or a message is built, so a node never writes or sends a block its own decoder refuses.
    pub fn check_shape(&self) -> Result<(), AgcBlockError> {
        let coinbase = usize::from(self.body.coinbase.is_some());
        let counts = ListCounts {
            awards: self.body.awards.len(),
            stage_actions: self.body.stage_actions.len(),
            cancels: self.body.cancels.len(),
            foundation: self.body.foundation_payments.len(),
            term: self.body.term_items.len(),
            #[cfg(feature = "test-list7")]
            test_seventh: self.body.test_seventh.len(),
        };
        #[cfg(feature = "test-list7")]
        if counts.test_seventh > TEST_LIST_MAX_ITEMS {
            return Err(AgcBlockError::Item { section: items::SECTION_TEST_SEVENTH, index: TEST_LIST_MAX_ITEMS, why: "more items than TEST_LIST_MAX_ITEMS" });
        }
        let two_input = self.body.two_input_payments.len();
        check_declared_shape(self.header.height, coinbase, self.body.payments.len().saturating_add(two_input), counts.total())?;
        codec::check_declared_size(&self.header, coinbase, self.body.payments.len(), counts, two_input)?;
        // The size above counts each item at its SMALLEST (all a message's counts can say before an item is built). The items
        // are built here, so the ceiling is also checked at the body's EXACT length (D-38's one weight authority): an award's
        // schedule makes it longer than its minimum, and a block this node would refuse to encode must not pass.
        let exact = self.encoded_len()?;
        if exact > codec::MAX_BLOCK_BYTES {
            return Err(AgcBlockError::TooLarge { found: exact, max: codec::MAX_BLOCK_BYTES });
        }
        if let Some(coinbase) = &self.body.coinbase {
            if !is_canonical_field(&coinbase.pk) {
                return Err(AgcBlockError::CoinbaseNonCanonicalPk);
            }
        }
        Ok(())
    }

    /// The header's `body_root` must be the `body_root` of this body: the check that closes the whole family of
    /// "same block hash, different body" tampers (D-41 item 2, second amendment). A swapped coinbase `pk` or
    /// `tag_field`, and a payment's `city`, `root`, ciphertext or tag field re-proved by its payer, all break it, and
    /// since D-86 so does a different valid proof of the same statement. A body the layout cannot hold has no `body_root` and is refused by name.
    pub fn check_body_root_for_network(&self, network: Network) -> Result<(), AgcBlockError> {
        if self.header.body_root == self.body.body_root_for_network(network, self.header.version)? {
            Ok(())
        } else {
            Err(AgcBlockError::BodyRootMismatch)
        }
    }

    pub fn check_body_root(&self) -> Result<(), AgcBlockError> {
        self.check_body_root_for_network(Network::get_current_or_user_setting_or_default())
    }
}

/// Story 26.9: the header's two hashes and its proof-of-work digest.
pub(crate) fn kat_header(k: &mut crate::blocks::genesis_kats::Kat, network: Network) {
    let mut header = crate::blocks::genesis_kats::sample::header();
    for data in [vec![], vec![0x76u8; 40]] {
        header.pow.pow_data = data.try_into().expect("short");
        {
            let algo = PowAlgorithm::RandomXM;
            header.pow.pow_algo = algo;
            let digest = header.pow_data_digest_for_network(network);
            let mining = AgcBlockHeader::mining_hash_of_parts(
                network,
                header.version,
                header.height,
                &header.prev_hash,
                header.timestamp,
                &header.note_root,
                &header.body_root,
            );
            k.bytes(digest.as_slice());
            k.bytes(mining.as_slice());
            k.bytes(AgcBlockHeader::header_hash_of_parts(network, &mining, algo, &digest, header.nonce).as_slice());
        }
    }
}

/// Story 26.9: the root of each list of the body and the fold of the roots, each list empty and one at a time non-empty. The body
/// with every list filled is Story 26.10's.
pub(crate) fn kat_body_root(k: &mut crate::blocks::genesis_kats::Kat, network: Network) {
    use crate::{
        blocks::genesis_kats::sample,
        chain_storage::foundation::term::TermItem,
    };
    let mut put = |root: Result<FixedHash, AgcBlockError>| k.opt(root.ok().map(|r| r.to_vec()));
    let ids: [FixedHash; 3] = [[1; 32].into(), [2; 32].into(), [3; 32].into()];
    for n in 0..=ids.len() {
        put(two_input_root_from_ids(network, &ids[..n]));
    }
    let awards = [sample::signed_award(1), sample::signed_award(3)];
    let cancels = [sample::signed_cancel()];
    let stages = [StageAction::Release { c: [5; 32], k_i: [6; 32], bps: 7 }];
    let foundation = [sample::foundation()];
    let term = [TermItem::Rekey(sample::rekey())];
    put(list_root(network, "agc_body.awards", &awards));
    put(list_root(network, "agc_body.term", &term));
    let coinbase = sample::coinbase();
    for filled in 0..8usize {
        put(body_root_fold(
            network,
            1,
            (filled == 1).then_some(&coinbase),
            if filled == 2 { &ids } else { &[] },
            if filled == 3 { &awards } else { &[] },
            if filled == 4 { &stages } else { &[] },
            if filled == 5 { &cancels } else { &[] },
            if filled == 6 { &foundation } else { &[] },
            if filled == 7 { &term } else { &[] },
            &[],
            #[cfg(feature = "test-list7")]
            &[],
        ));
    }
    put(body_root_fold(
        network,
        2,
        None,
        &[],
        &[],
        &[],
        &[],
        &[],
        &[],
        &ids,
        #[cfg(feature = "test-list7")]
        &[],
    ));

    // Story 26.10: one body with EVERY list filled, its root and its bytes.
    use crate::{
        blocks::genesis_kats::{golden, PAYMENT, PAYMENT_TWO},
        validation::payment::TwoInputPayment,
    };
    let body = AgcBlockBody {
        coinbase: Some(sample::coinbase()),
        payments: vec![PaymentTransaction::from_wire_bytes(&golden(PAYMENT).wire).expect("decodes")],
        awards: vec![sample::signed_award(2)],
        stage_actions: vec![StageAction::Release { c: [5; 32], k_i: [6; 32], bps: 7 }],
        cancels: vec![sample::signed_cancel()],
        foundation_payments: vec![sample::foundation()],
        term_items: vec![TermItem::Rekey(sample::rekey())],
        two_input_payments: vec![TwoInputPayment::from_wire_bytes(&golden(PAYMENT_TWO).wire).expect("decodes")],
        ..AgcBlockBody::default()
    };
    put(body.body_root_for_network(network, lists::GENESIS_VERSION));
    let block = AgcBlock { header: AgcBlockHeader { version: lists::GENESIS_VERSION, ..sample::header() }, body };
    let bytes = block.to_bytes().ok();
    k.opt(bytes.as_ref());
    k.opt(bytes.and_then(|b| AgcBlock::from_bytes(&b).ok()).and_then(|b| b.to_bytes().ok()));
}
