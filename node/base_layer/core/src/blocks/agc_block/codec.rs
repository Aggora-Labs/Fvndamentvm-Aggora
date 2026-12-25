// Copyright 2026. The AggoraCoin Project
//
// Story 2.6a: the canonical byte encoding of an AGC block: one encoding per block, so one hash and one set of
// transaction ids.
//
//   header (borsh) | coinbase (pk 32 B ‖ tag_field 32 B; absent at height 0) | payment count (u32) | payments |
//   award count (u32) | awards | stage-action count (u32) | stage actions | cancellation count (u32) | cancellations |
//   Foundation-payment count (u32) | Foundation payments (Story 8.7d, D-206) |
//   term-item count (u32) | term decision items (Story 10.2, D-215) |
//   two-input count (u32) | two-input payments (Story 14.8a, D-813; 793 or 1,593 B each since Story 24.7a, as its own flag says, no length prefix)
//
// - The header is borsh's encoding of `AgcBlockHeader` (the inherited consensus encoding of a header): integers
//   little-endian, `note_root` and `body_root` 32 bytes, `pow` and `nonce` as `ProofOfWork` writes them.
// - Whether the coinbase is present follows from `height` (none in the genesis, one above it), so there is no flag
//   byte and no second way to write it.
// - The count is a `u32`, little-endian. ⭐ **Story 24.7a: a payment is 751 B, or 1,551 B behind flag 1** (`validation::payment::wire_pair`; no length prefix: the flag
//   inside the payment, at a fixed offset, says which). The payments are read one after another by their flags, so a decode takes `count x 751` as the least the
//   bytes must hold (a bound on a COUNT uses the smaller length) before anything is allocated, and each payment is then exactly as long as its flag says; a block
//   whose payments do not end where its next list begins has no encoding.
// - **Story 2.18: three extension lists follow the payments (Story 8.7d adds a fourth, the Foundation's payments; Story 10.2 a fifth, the term decision's items)** (`items.rs` is their one encoding): awards, stage actions,
//   cancellations (then the Foundation's payments and the term items), each a `u32` count then its items. A list's count is bounded by the bytes that remain (count x the item's
//   minimum size) before anything is allocated, and no byte may follow the last list.
// - ⭐ **Story 14.8a (D-222's first real use): the SIXTH list, the two-input payments, is appended LAST** (after the term items): a `u32` count, then
//   that many payments (`TwoInputPayment`: 793 or 1,593 B as each one's flag says, no length prefix). Being last, its count must account for EXACTLY the
//   bytes that remain (`TwoInputCountMismatch` if the bytes cannot hold them, `TrailingBytes` if they are more). An empty block's lists therefore end in TWENTY-FOUR zero bytes (six counts), not twenty: every
//   block grows by 4 B. The five item lists' counts stay `EMPTY_LISTS_WIRE_BYTES` (what Mechanism 3's budget subtracts); the sixth count is
//   `TWO_INPUT_COUNT_BYTES`, a separate term (one definition each).
// - A block is at most `phase1_math::BLOCK_CEILING_BYTES` (2^25 B at the 60 s block, D-815 section 1; 2^26 B at 120 s), refused before it is parsed.
//
// **Decoding runs the cheap structural checks first** (size, header, the coinbase's shape and canonical `pk`, the
// count, and a genesis that declares payments), **then each payment's own decode**, which checks the proof *first*
// (`PaymentTransaction::from_wire_bytes`): a non-canonical proof is rejected here, by the codec's own named reason,
// before any state is consulted and long before a verifier runs. Nothing in this file calls a verifier or the note
// tree.
//
// **Encoding refuses what decoding refuses**: `to_bytes` runs each payment through the same decode it would meet on
// the other side, and re-checks the coinbase's shape, so a node never writes a block it would itself reject.
use borsh::BorshDeserialize;

use super::{
    check_declared_shape,
    items::{list_encoded_len, read_list, write_list},
    lists::{self, ListId, SlotState},
    AgcBlock,
    AgcBlockBody,
    AgcBlockError,
    AgcBlockHeader,
    CoinbaseOutput,
    FoundationPayment,
    ListCounts,
    SignedAward,
    SignedCancel,
    StageAction,
    TermItem,
    WireItem,
};
#[cfg(feature = "test-list7")]
use super::TestSeventhItem;
use crate::validation::payment::{one_input_len_at, two_input_len_at, PaymentTransaction, TwoInputPayment, PAIR_TWO_INPUT_WIRE_LEN, PAIR_WIRE_LEN, TAG_FIELD_LEN};
use tari_transaction_components::consensus::consensus_constants::MAX_MONERO_COINBASE_PREFIX_SIZE;

/// Story 14.8a: the sixth list's count, a `u32`: the 4 B every block grows by.
pub const TWO_INPUT_COUNT_BYTES: usize = 4;

/// The bytes of a two-input list on the wire: its count and each payment at its own length (793 B, or 1,593 B with a trailer). The one place that arithmetic lives.
pub(super) fn two_input_list_len(payments: &[TwoInputPayment]) -> usize {
    TWO_INPUT_COUNT_BYTES.saturating_add(payments.iter().map(|p| p.wire_size() as usize).fold(0usize, usize::saturating_add))
}

/// `phase1_math::BLOCK_CEILING_BYTES` (2^25, D-815 section 1: it was 2^26 at 120 s) as a `usize`: the widest block the median rule can ever permit. It
/// **is** that constant, not a copy of its value (the tie is compile-time), so a change to the ceiling is a change here.
pub const MAX_BLOCK_BYTES: usize = phase1_math::BLOCK_CEILING_BYTES as usize;
const _: () = assert!(
    phase1_math::BLOCK_CEILING_BYTES <= usize::MAX as u128,
    "the block ceiling must fit a usize, or MAX_BLOCK_BYTES would truncate it"
);

// ---- Story 17.18 (D-829 A4, DR-3): the fee weight, and the largest header ---------------------------------------------------------------
//
// A block's **fee weight** is its encoded length minus its header's (`pow_data` included): [`AgcBlock::fee_weight`], the ONE helper. The
// width penalty, both median windows and the 2x-median block limit read it. The 2^25 B ceiling stays on the whole encoding. A valid block can
// therefore be LONGER than `max_block_bytes(M)` by its header, so a check made from received bytes before a decode allows the largest header
// on top: [`max_whole_block_bytes`].
//
// The largest header a VALID block can carry, from what the proof-of-work check accepts (`MoneroPowData::from_header` demands that `pow_data` be
// exactly the canonical encoding of the parts below, nothing left over). The `PowData` TYPE allows 65,535 B (`NOT_BEFORE_PROOF_BYTES_SIZE`): a header
// between the two bounds decodes and never verifies, so no valid block carries one. A test serializes the worst case of every part and holds
// these figures equal to it (`largest_header_plus_empty_body_fits_the_ceiling`).

/// The AGC header without the bytes of `pow_data`: version 2, height 8, `prev_hash` 32, timestamp 8, `note_root` 32, `body_root` 32, the
/// algorithm byte 1, `pow_data`'s `u32` length 4, nonce 8.
pub(crate) const AGC_HEADER_FIXED_BYTES: usize = 2 + 8 + 32 + 8 + 32 + 32 + 1 + 4 + 8;
/// The Monero block header: three VarInts at their widest (10 B each), `prev_id` 32, nonce 4.
const MONERO_BLOCK_HEADER_MAX_BYTES: usize = 3 * 10 + 32 + 4;
/// The RandomX key: a length byte and at most 60 bytes.
const RANDOMX_KEY_MAX_BYTES: usize = 1 + 60;
/// The Monero transaction count (2) and transaction merkle root (32).
const MONERO_COUNT_AND_ROOT_BYTES: usize = 2 + 32;
/// One merkle proof (the coinbase's, and the aux chain's): the count byte, at most 31 hashes of 32 B, and the path bitmap's `u32` VarInt.
const MONERO_MERKLE_PROOF_MAX_BYTES: usize = 1 + 31 * 32 + 5;
/// The most bytes of the Monero coinbase's extra field (the merge-mining tag lives in it): every AGC network's `max_extra_field_size`
/// (a test holds them equal).
pub(crate) const AGC_MAX_COINBASE_EXTRA_BYTES: usize = 200;
/// The largest `pow_data` the proof-of-work check accepts: the parts above, the coinbase prefix at `MAX_MONERO_COINBASE_PREFIX_SIZE` and the
/// extra field, each of the last two behind its `u32` length.
pub const MAX_AGC_POW_DATA_BYTES: usize = MONERO_BLOCK_HEADER_MAX_BYTES +
    RANDOMX_KEY_MAX_BYTES +
    MONERO_COUNT_AND_ROOT_BYTES +
    MONERO_MERKLE_PROOF_MAX_BYTES +
    (4 + MAX_MONERO_COINBASE_PREFIX_SIZE) +
    (4 + AGC_MAX_COINBASE_EXTRA_BYTES) +
    MONERO_MERKLE_PROOF_MAX_BYTES;
/// **The largest header a valid block can carry** (46,544 B today).
pub const MAX_AGC_HEADER_BYTES: usize = AGC_HEADER_FIXED_BYTES + MAX_AGC_POW_DATA_BYTES;
/// An empty body above the genesis at version 0: the coinbase (pk and tag field), the payment count, and the six list counts. These are also
/// the only bytes of any version-0 body that pay no fee (a test holds the figure equal to the encoder's).
pub const EMPTY_BODY_BYTES: usize = (32 + TAG_FIELD_LEN) + 4 + super::EMPTY_LISTS_WIRE_BYTES + TWO_INPUT_COUNT_BYTES;
// The largest header plus an empty body fits under the absolute ceiling, so no header the protocol asks for can by itself make a block too
// large. Inputs: `AGC_HEADER_FIXED_BYTES`, `MAX_MONERO_COINBASE_PREFIX_SIZE`, `AGC_MAX_COINBASE_EXTRA_BYTES` (the merge-mining tag), the two
// Monero merkle proofs, the Monero header, the RandomX key, the count and root, `EMPTY_BODY_BYTES`, against `MAX_BLOCK_BYTES`.
const _: () = assert!(
    MAX_AGC_HEADER_BYTES + EMPTY_BODY_BYTES <= MAX_BLOCK_BYTES,
    "the largest header (AGC_HEADER_FIXED_BYTES + MAX_AGC_POW_DATA_BYTES, which holds MAX_MONERO_COINBASE_PREFIX_SIZE, AGC_MAX_COINBASE_EXTRA_BYTES \
     and two Monero merkle proofs) plus EMPTY_BODY_BYTES must fit under MAX_BLOCK_BYTES"
);
// And the type that carries `pow_data` can hold the largest one (`PowData`'s bound is `u16::MAX`; a test holds it).
const _: () = assert!(MAX_AGC_POW_DATA_BYTES <= u16::MAX as usize, "PowData cannot hold the largest valid pow_data");

/// **The most WHOLE bytes a valid block can take** where the limit on its fee weight is `max_fee_weight` (`max_block_bytes(M)` at its height):
/// that limit plus the largest header, never above the absolute ceiling. For a length check made BEFORE a decode, and for nothing else: the exact
/// limit on the fee weight is judged after the header is decoded.
pub fn max_whole_block_bytes(max_fee_weight: u128) -> u128 {
    max_fee_weight.saturating_add(MAX_AGC_HEADER_BYTES as u128).min(phase1_math::BLOCK_CEILING_BYTES)
}

/// The bytes the payments of one list occupy, read off their own flags: `count` payments one after another, each as long as `len_at` says of its first bytes.
/// Returns `(the payments' bytes, the bytes after them)`. A cheap scan (a flag per payment, no decode): the payments' own decode runs after the lists.
fn scan_payments<'a>(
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

fn payment_error(index: usize, source: crate::validation::payment::WireError) -> AgcBlockError {
    AgcBlockError::Payment { index, source }
}

fn two_input_error(index: usize, source: crate::validation::payment::WireError) -> AgcBlockError {
    AgcBlockError::TwoInputPayment { index, source }
}

/// Bounds a block declared by a *message* by the ceiling, before any payment is built from it: the size its canonical
/// encoding would have (header, coinbase, count, `payments` fixed-size payments), against `MAX_BLOCK_BYTES`. A payment
/// costs a curve-point decode to build, so a message of more than the ceiling can hold must not reach the first one.
pub(super) fn check_declared_size(
    header: &AgcBlockHeader,
    coinbase: usize,
    payments: usize,
    lists_counts: ListCounts,
    two_input: usize,
) -> Result<(), AgcBlockError> {
    let each = PAIR_WIRE_LEN; // a bound on a COUNT: the smallest a payment can be
    // Story 17.20: the list set is the header's version's. A version without an entry, an item in a list outside the set or in a retired one
    // is refused here, before anything is allocated or decoded (the same check on the message path and the binary path).
    let set = lists::resolve(header.version)?;
    lists::check_lists_allowed(set, header.version, |list| match list {
        ListId::Awards => lists_counts.awards,
        ListId::StageActions => lists_counts.stage_actions,
        ListId::Cancels => lists_counts.cancels,
        ListId::Foundation => lists_counts.foundation,
        ListId::Term => lists_counts.term,
        ListId::TwoInput => two_input,
        #[cfg(feature = "test-list7")]
        ListId::TestSeventh => lists_counts.test_seventh,
    })?;
    let header_len = borsh::to_vec(header).map_err(|e| AgcBlockError::HeaderEncode(e.to_string()))?.len();
    // The lists at their SMALLEST (each declared item at its minimum size): a lower bound on what the message encodes to. At version 0:
    // six counts (24 B), the five item lists' minimums, the two-input payments at their smallest.
    let list_floor = lists::counts_wire_bytes(set)
        .saturating_add(lists_counts.awards.saturating_mul(SignedAward::MIN_WIRE))
        .saturating_add(lists_counts.stage_actions.saturating_mul(StageAction::MIN_WIRE))
        .saturating_add(lists_counts.cancels.saturating_mul(SignedCancel::MIN_WIRE))
        .saturating_add(lists_counts.foundation.saturating_mul(FoundationPayment::MIN_WIRE))
        .saturating_add(lists_counts.term.saturating_mul(TermItem::MIN_WIRE))
        .saturating_add(two_input.saturating_mul(PAIR_TWO_INPUT_WIRE_LEN));
    #[cfg(feature = "test-list7")]
    let list_floor = list_floor.saturating_add(lists_counts.test_seventh.saturating_mul(<TestSeventhItem as WireItem>::MIN_WIRE));
    let declared = header_len
        .saturating_add(coinbase.saturating_mul(32 + TAG_FIELD_LEN))
        .saturating_add(4)
        .saturating_add(payments.saturating_mul(each))
        .saturating_add(list_floor);
    if declared > MAX_BLOCK_BYTES {
        return Err(AgcBlockError::TooLarge { found: declared, max: MAX_BLOCK_BYTES });
    }
    Ok(())
}

impl AgcBlock {
    /// The canonical encoding (layout above). Refuses a block whose shape is wrong (`check_shape`: the coinbase's
    /// placement and a canonical `pk`), a payment that `from_bytes` would refuse (`PaymentTransaction::from_wire_bytes`:
    /// the wire layout, the proof's canonical encoding, canonical field elements), and a block above the ceiling.
    pub fn to_bytes(&self) -> Result<Vec<u8>, AgcBlockError> {
        self.check_shape()?;
        let count = u32::try_from(self.body.payments.len())
            .map_err(|_| AgcBlockError::TooLarge { found: usize::MAX, max: MAX_BLOCK_BYTES })?;
        let mut out = borsh::to_vec(&self.header).map_err(|e| AgcBlockError::HeaderEncode(e.to_string()))?;
        if let Some(coinbase) = &self.body.coinbase {
            out.extend_from_slice(&coinbase.pk);
            out.extend_from_slice(&coinbase.tag_field);
        }
        out.extend_from_slice(&count.to_le_bytes());
        out.reserve(PAIR_WIRE_LEN.saturating_mul(self.body.payments.len()));
        for (index, payment) in self.body.payments.iter().enumerate() {
            let wire = payment.to_wire_bytes().map_err(|source| AgcBlockError::Payment { index, source })?;
            // What the decoder would refuse (a non-canonical proof, a field element at or above `r`) is refused here.
            PaymentTransaction::from_wire_bytes(&wire).map_err(|source| AgcBlockError::Payment { index, source })?;
            out.extend_from_slice(&wire);
        }
        // Story 17.20: the lists of the header's version's set, in the table's order (`check_shape` already refused a version without an entry
        // and any item in a list outside the set or retired).
        for slot in lists::resolve(self.header.version)? {
            match slot.list {
                ListId::Awards => write_list(&self.body.awards, &mut out)?,
                ListId::StageActions => write_list(&self.body.stage_actions, &mut out)?,
                ListId::Cancels => write_list(&self.body.cancels, &mut out)?,
                ListId::Foundation => write_list(&self.body.foundation_payments, &mut out)?,
                ListId::Term => write_list(&self.body.term_items, &mut out)?,
                ListId::TwoInput => {
                    // Story 14.8a: its count, then each payment (793 or 1,593 B) through the decode it would meet on the other side.
                    let two_count = u32::try_from(self.body.two_input_payments.len())
                        .map_err(|_| AgcBlockError::TooLarge { found: usize::MAX, max: MAX_BLOCK_BYTES })?;
                    out.extend_from_slice(&two_count.to_le_bytes());
                    for (index, payment) in self.body.two_input_payments.iter().enumerate() {
                        let wire = payment.to_wire_bytes().map_err(|source| AgcBlockError::TwoInputPayment { index, source })?;
                        TwoInputPayment::from_wire_bytes(&wire).map_err(|source| AgcBlockError::TwoInputPayment { index, source })?;
                        out.extend_from_slice(&wire);
                    }
                },
                #[cfg(feature = "test-list7")]
                ListId::TestSeventh => write_list(&self.body.test_seventh, &mut out)?,
            }
        }
        if out.len() > MAX_BLOCK_BYTES {
            return Err(AgcBlockError::TooLarge { found: out.len(), max: MAX_BLOCK_BYTES });
        }
        Ok(out)
    }

    /// Decodes a block, rejecting anything that is not exactly what [`AgcBlock::to_bytes`] writes.
    ///
    /// This is [`AgcBlock::decode_header`] then [`AgcBlock::decode_body`], in one call, for a caller that has already
    /// decided it wants the payments. A node applying a block from an unauthenticated peer calls the two separately,
    /// and checks the header's proof of work in between (Story 2.6b; D-26/I-10).
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AgcBlockError> {
        let (header, rest) = Self::decode_header(bytes)?;
        Self::decode_body(header, rest)
    }

    /// The first half of [`AgcBlock::from_bytes`]: the ceiling on the whole input, then **the header only**, checked to
    /// re-encode to exactly the bytes it was read from (one encoding). Returns the header and the bytes after it.
    /// **Nothing after the header is read**, so a caller can authenticate the header (its proof of work, its
    /// `prev_hash`) before a single payment is decoded: a decode of up to the 2^25 B ceiling, some 44,000 payments (751 B each at the least) each
    /// costing a proof decode, must not be free to an unauthenticated sender (Story 2.6b, I-10).
    pub fn decode_header(bytes: &[u8]) -> Result<(AgcBlockHeader, &[u8]), AgcBlockError> {
        if bytes.len() > MAX_BLOCK_BYTES {
            return Err(AgcBlockError::TooLarge { found: bytes.len(), max: MAX_BLOCK_BYTES });
        }
        // The header, then a check that it re-encodes to exactly the bytes it was read from: one encoding.
        let mut rest: &[u8] = bytes;
        let header =
            AgcBlockHeader::deserialize_reader(&mut rest).map_err(|e| AgcBlockError::HeaderDecode(e.to_string()))?;
        let header_len = bytes.len() - rest.len();
        let again = borsh::to_vec(&header).map_err(|e| AgcBlockError::HeaderEncode(e.to_string()))?;
        if bytes.get(..header_len) != Some(again.as_slice()) {
            return Err(AgcBlockError::HeaderNotCanonical);
        }
        Ok((header, rest))
    }

    /// The second half of [`AgcBlock::from_bytes`]: the coinbase, the count and the payments that follow `header`, with
    /// every check `from_bytes` makes, in the same order.
    pub fn decode_body(header: AgcBlockHeader, rest: &[u8]) -> Result<Self, AgcBlockError> {
        // Story 17.20: the lists on the wire are the header's version's; a version with no table entry is refused before the body is read.
        let set = lists::resolve(header.version)?;
        // The coinbase: present exactly above the genesis.
        let coinbase_bytes = if header.height == 0 { 0 } else { 32 + TAG_FIELD_LEN };
        let (coinbase_raw, rest) = split(rest, coinbase_bytes, "coinbase")?;

        // The coinbase output's shape (a canonical `pk`) is a cheap check, so it runs before any payment is decoded.
        let coinbase = if coinbase_raw.is_empty() {
            None
        } else {
            let (pk, tag_field) = coinbase_raw.split_at(32);
            Some(CoinbaseOutput::from_slices(pk, tag_field)?)
        };

        // The count. Then the rules that need only the counts and the height (a genesis that declares payments is
        // refused here, by name, before a single payment is decoded), then the whole of what the count must account for.
        let (count_raw, rest) = split(rest, 4, "payment count")?;
        let count = u32::from_le_bytes(count_raw.try_into().map_err(|_| AgcBlockError::Truncated {
            section: "payment count",
            needed: 4,
            found: count_raw.len(),
        })?);
        check_declared_shape(header.height, usize::from(coinbase.is_some()), count as usize, 0)?;
        let each = PAIR_WIRE_LEN; // the least a payment is: a bound on a COUNT uses the smaller length
        let needed = (count as usize).checked_mul(each);
        if needed.map_or(true, |n| n > rest.len()) {
            return Err(AgcBlockError::PaymentCountMismatch { count, each, found: rest.len() });
        }
        // The payments, one after another by their own flags (a flag and a length per payment, no decode yet).
        let (payments_raw, tail) = scan_payments(rest, count as usize, one_input_len_at, payment_error)?;

        // The lists of the version's set, in the table's order, each bounded by the bytes that remain before anything is allocated (hook (b)), and
        // no byte after the last. They are cheap (no curve point, no hash), so they are read before a single payment is decoded. A RETIRED list's
        // count is read first and must be zero, before any of its items is parsed (`ListRetired`).
        let (mut awards, mut stage_actions, mut cancels) = (Vec::new(), Vec::new(), Vec::new());
        let (mut foundation_payments, mut term_items) = (Vec::new(), Vec::new());
        let mut two_input_raw: &[u8] = &[];
        let mut two_input_count = 0usize;
        #[cfg(feature = "test-list7")]
        let mut test_seventh: Vec<TestSeventhItem> = Vec::new();
        let mut tail = tail;
        for slot in set {
            if slot.state == SlotState::Retired {
                let (count_raw, _) = split(tail, 4, slot.list.name())?;
                if u32::from_le_bytes(count_raw.try_into().expect("4 bytes")) != 0 {
                    return Err(AgcBlockError::ListRetired { list: slot.list.name(), version: header.version });
                }
            }
            match slot.list {
                ListId::Awards => (awards, tail) = read_list::<SignedAward>(tail)?,
                ListId::StageActions => (stage_actions, tail) = read_list::<StageAction>(tail)?,
                ListId::Cancels => (cancels, tail) = read_list::<SignedCancel>(tail)?,
                ListId::Foundation => (foundation_payments, tail) = read_list::<FoundationPayment>(tail)?,
                ListId::Term => (term_items, tail) = read_list::<TermItem>(tail)?,
                ListId::TwoInput => {
                    // Story 14.8a (Story 24.7a: two lengths): the count is bounded by the bytes that remain before any is scanned, at the SMALLEST a payment
                    // is: more than fit is `TwoInputCountMismatch`. Each is then as long as its flag says. (Being the LAST list, bytes left after the
                    // count's payments are `TrailingBytes` below: a block has one encoding.)
                    let (two_count_raw, rest) = split(tail, TWO_INPUT_COUNT_BYTES, "two-input count")?;
                    let two_count = u32::from_le_bytes(two_count_raw.try_into().expect("4 bytes"));
                    let two_needed = (two_count as usize).checked_mul(PAIR_TWO_INPUT_WIRE_LEN);
                    if two_needed.map_or(true, |n| n > rest.len()) {
                        return Err(AgcBlockError::TwoInputCountMismatch { count: two_count, each: PAIR_TWO_INPUT_WIRE_LEN, found: rest.len() });
                    }
                    (two_input_raw, tail) = scan_payments(rest, two_count as usize, two_input_len_at, two_input_error)?;
                    two_input_count = two_count as usize;
                },
                // Story 17.21: version 1's LAST list. Its count must account for EXACTLY the bytes that remain (the rule that is the two-input list's at
                // version 0): more items than fit is `ListCountMismatch` (the count is bounded by the bytes before anything is allocated), fewer is `LastListTail`.
                #[cfg(feature = "test-list7")]
                ListId::TestSeventh => {
                    (test_seventh, tail) = read_list::<TestSeventhItem>(tail)?;
                    if !tail.is_empty() {
                        return Err(AgcBlockError::LastListTail { list: slot.list.name(), found: tail.len() });
                    }
                },
            }
        }
        if !tail.is_empty() {
            return Err(AgcBlockError::TrailingBytes { found: tail.len() });
        }
        let two_count = two_input_count;
        let items = awards.len() + stage_actions.len() + cancels.len() + foundation_payments.len() + term_items.len();
        check_declared_shape(header.height, usize::from(coinbase.is_some()), (count as usize).saturating_add(two_count), items)?;

        // Each payment's own decode checks its proof first (the codec's named reasons).
        let mut payments = Vec::with_capacity(count as usize);
        let mut at = payments_raw;
        for index in 0..count as usize {
            let (chunk, after) = at.split_at(one_input_len_at(at).map_err(|source| payment_error(index, source))?);
            at = after;
            payments.push(PaymentTransaction::from_wire_bytes(chunk).map_err(|source| AgcBlockError::Payment { index, source })?);
        }

        // Story 14.8a: then each two-input payment's own decode (the proof first, as for the first list).
        let mut two_input_payments = Vec::with_capacity(two_count);
        let mut at = two_input_raw;
        for index in 0..two_count {
            let (chunk, after) = at.split_at(two_input_len_at(at).map_err(|source| two_input_error(index, source))?);
            at = after;
            two_input_payments.push(TwoInputPayment::from_wire_bytes(chunk).map_err(|source| AgcBlockError::TwoInputPayment { index, source })?);
        }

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
                test_seventh,
            },
        };
        block.check_shape()?;
        Ok(block)
    }

    /// The length of this block's canonical encoding, by arithmetic (the header, then [`AgcBlockBody::encoded_len`]),
    /// without encoding a payment. It is the whole block, what the absolute ceiling (`MAX_BLOCK_BYTES`) is checked against.
    /// ⛔ It is NOT the block's weight for the width rule: that is [`fee_weight`](Self::fee_weight) (Story 17.18). A test holds it
    /// equal to `to_bytes()?.len()`.
    pub fn encoded_len(&self) -> Result<usize, AgcBlockError> {
        let header_len = borsh::to_vec(&self.header).map_err(|e| AgcBlockError::HeaderEncode(e.to_string()))?.len();
        Ok(header_len.saturating_add(self.fee_weight()?))
    }

    /// ⭐ **The block's fee weight** (Story 17.18, D-829 A4; `mechanisms.md` §2): its encoded length minus its header's (`pow_data`
    /// included), that is, the body's encoded length, by arithmetic. It is the weight `W` of the width rule (D-25): what the two
    /// medians are medians of, what `max_block_bytes` caps, and what the width penalty is charged on. **The one helper**: no use
    /// recomputes it. The header is the protocol's to ask for (a merge-mined header carries Monero's coinbase), so it is not the miner's weight.
    pub fn fee_weight(&self) -> Result<usize, AgcBlockError> {
        self.body.encoded_len(self.header.version)
    }
}

impl AgcBlockBody {
    /// The length of the body's canonical encoding, by arithmetic: the coinbase if there is one, the 4-byte count, each
    /// payment at its own size (751 or 1,551 B), then the four lists (Story 2.18; Story 8.7d adds the Foundation's payments, so there is ONE weight, not two). **The one place that arithmetic lives**: this IS a block's fee weight
    /// (Story 17.18), and a block's whole length is a header's length plus it, whether the block arrived as bytes, was decoded already,
    /// or is a template whose header is not mined yet (D-38: one authority for the weight).
    ///
    /// ⭐ Story 17.20: the lists counted are the `version`'s set (a list outside it takes no bytes), so the weight is the canonical length at every version.
    pub fn encoded_len(&self, version: u16) -> Result<usize, AgcBlockError> {
        let set = lists::resolve(version)?;
        let mut len = usize::from(self.coinbase.is_some())
            .saturating_mul(32 + TAG_FIELD_LEN)
            .saturating_add(4)
            .saturating_add(self.payments.iter().map(|p| p.wire_size() as usize).fold(0usize, usize::saturating_add));
        for slot in set {
            len = len.saturating_add(match slot.list {
                ListId::Awards => self.awards_encoded_len(),
                ListId::StageActions => self.stage_actions_encoded_len(),
                ListId::Cancels => self.cancels_encoded_len(),
                ListId::Foundation => self.foundation_encoded_len(),
                ListId::Term => self.term_encoded_len(),
                ListId::TwoInput => self.two_input_encoded_len(),
                #[cfg(feature = "test-list7")]
                ListId::TestSeventh => list_encoded_len(&self.test_seventh),
            });
        }
        Ok(len)
    }

    /// **Hook (a) for Story 9.1: the awards list's bytes on the wire** (its count and every item), a term of
    /// [`encoded_len`](Self::encoded_len), so a bound on the lists' bytes never re-derives them.
    pub fn awards_encoded_len(&self) -> usize {
        list_encoded_len(&self.awards)
    }

    /// The stage-actions list's bytes on the wire (a term of [`encoded_len`](Self::encoded_len)).
    pub fn stage_actions_encoded_len(&self) -> usize {
        list_encoded_len(&self.stage_actions)
    }

    /// The cancellations list's bytes on the wire (a term of [`encoded_len`](Self::encoded_len)).
    pub fn cancels_encoded_len(&self) -> usize {
        list_encoded_len(&self.cancels)
    }

    /// The Foundation-payments list's bytes on the wire (a term of [`encoded_len`](Self::encoded_len), Story 8.7d): its count and every
    /// payment at its `wire_size`.
    pub fn foundation_encoded_len(&self) -> usize {
        list_encoded_len(&self.foundation_payments)
    }

    /// The term-decision list's bytes on the wire (a term of [`encoded_len`](Self::encoded_len), Story 10.2): its count and every seal and chunk.
    pub fn term_encoded_len(&self) -> usize {
        list_encoded_len(&self.term_items)
    }
}

/// `bytes` split at `n`, or a `Truncated` error naming the section.
fn split<'a>(bytes: &'a [u8], n: usize, section: &'static str) -> Result<(&'a [u8], &'a [u8]), AgcBlockError> {
    if bytes.len() < n {
        return Err(AgcBlockError::Truncated { section, needed: n, found: bytes.len() });
    }
    Ok(bytes.split_at(n))
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("TWO_INPUT_COUNT_BYTES", TWO_INPUT_COUNT_BYTES.to_string()),
        ("AGC_HEADER_FIXED_BYTES", AGC_HEADER_FIXED_BYTES.to_string()),
        ("MONERO_BLOCK_HEADER_MAX_BYTES", MONERO_BLOCK_HEADER_MAX_BYTES.to_string()),
        ("RANDOMX_KEY_MAX_BYTES", RANDOMX_KEY_MAX_BYTES.to_string()),
        ("MONERO_COUNT_AND_ROOT_BYTES", MONERO_COUNT_AND_ROOT_BYTES.to_string()),
        ("MONERO_MERKLE_PROOF_MAX_BYTES", MONERO_MERKLE_PROOF_MAX_BYTES.to_string()),
        ("AGC_MAX_COINBASE_EXTRA_BYTES", AGC_MAX_COINBASE_EXTRA_BYTES.to_string()),
        ("MAX_AGC_POW_DATA_BYTES", MAX_AGC_POW_DATA_BYTES.to_string()),
        ("MAX_AGC_HEADER_BYTES", MAX_AGC_HEADER_BYTES.to_string()),
        ("EMPTY_BODY_BYTES", EMPTY_BODY_BYTES.to_string()),
    ]
}
