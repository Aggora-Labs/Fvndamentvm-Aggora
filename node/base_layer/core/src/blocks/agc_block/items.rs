// Copyright 2026. The AggoraCoin Project
//
// Story 2.18: **Mechanism 3's items in a block** (`docs/design.md` §2 "Extension lists"; D-123 §1, D-127, D-128).
//
// A block carries four lists beside its payments: **awards** (`SignedAward`), **stage actions** (a sync or a release),
// **cancellations** (`SignedCancel`) and (Story 8.7d, D-206) **the Foundation's payments** (`FoundationPayment`). Each item has ONE canonical wire encoding, defined here and nowhere else; the
// codec lays the lists out with it, `body_root` hashes it, the bad-block key streams it, the weight counts it, and a
// message (proto) carries it as opaque bytes that go through this same decode. So there is one statement of every
// item's bytes.
//
// ⛔ **The award FORMAT is `[CANDIDATE]` until Q-C13 (bearer or named recipient, `P5`, the founder's) is answered and Story
// 1.12 freezes it.** It is built as it stands (D-123 §3.5, no version byte): before genesis a format change costs a
// testnet reset.
//
// All integers are little-endian (as the rest of the block). A `SignedAward`'s *signed digest* (`AwardDigest`) keeps
// its own big-endian layout; the wire form is not what is signed, and a test holds the two to the same fields.
//
//   award   : code 32 ‖ city u32 ‖ total u128 ‖ expiry_epoch u32 ‖ C 32 ‖ n u8 ‖ schedule (n × u16) ‖ signature 64
//   sync    : tag 0x00 ‖ C 32 ‖ K1 32 ‖ payee 32 ‖ signature 64   (K1 = k1's PUBLIC key; k1 is never on the wire, D-132)
//   release : tag 0x01 ‖ C 32 ‖ k_i 32 ‖ bps u16
//   cancel  : code 32 ‖ city u32 ‖ C 32 ‖ signature 64
//   foundation payment : seq u64 ‖ amount u64 ‖ pk 32 ‖ tag_field 32 ‖ purpose_len u16 ‖ purpose ‖ fee u64 ‖ expiry_height u64 ‖ n u16 ‖
//                        n × (signer index u32 ‖ hybrid signature 7,920)   (Story 23.4: n at most MAX_FOUNDATION_SIGNATURES)
//                        (`mechanisms.md` §6.6 item 5's fields; its size is `FoundationPayment::wire_size`, which the fee is charged on)
//
// **The decode is bounded before it allocates (hook (b) for Story 9.1).** A list declares its count; the count times
// that item's MINIMUM encoded size must fit the bytes that remain, or the block is refused by name with nothing
// allocated for the count. This adds no constant. And **each list's encoded size is exposed**
// (`AgcBlockBody::awards_encoded_len` and its two siblings, inside `encoded_len`, D-38's one weight authority), so
// Story 9.1 can bound the lists' bytes without re-deriving them.
use blake2::Blake2b;
use digest::consts::U32;
use phase1_math::{AwardTerms, CancelTerms, MAX_CHECKPOINTS};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_hashing::BlocksHashDomain;
use tari_transaction_components::consensus::DomainSeparatedConsensusHasher;

use super::AgcBlockError;
// ⛔ This is the ONE file of the block module that names the award store's types
// (`agc_state_is_reachable_from_no_live_path` exempts it by name): it names `SignedAward`, `SignedCancel` and the
// signature width, which are data, and constructs no store. The rest of the module reaches them through the `use
// items::{..}` below.
pub(super) use crate::chain_storage::awards::{SignedAward, SignedCancel};
use crate::chain_storage::{
    city_keys::{CITY_SIGNATURE_BYTES, K1_KEY_BYTES, K1_SIGNATURE_BYTES},
    poseidon2::Field,
};
// Story 8.7d: the Foundation's payment is data too: this file names the type (to write and read its bytes) and constructs no account.
pub(super) use crate::chain_storage::foundation::{FoundationPayment, FOUNDATION_PURPOSE_MAX_BYTES, MAX_FOUNDATION_SIGNATURES};
// Story 10.2 (D-215): the Foundation's term decision (a seal or a chunk) is the fifth list's item; this file names the type to write and read
// its bytes and constructs no account.
pub(super) use crate::chain_storage::foundation::term::TermItem;
// The test module builds the rest of the term decision's types through this file (it names `foundation::` nowhere itself: the reachability guard).
#[cfg(test)]
pub(super) use crate::chain_storage::foundation::term::{TermDecisionChunk, TermDecisionSeal, TermEntry, TermRemoval};
use crate::validation::payment::TAG_FIELD_LEN;

/// The section names the errors carry, and the hasher label each list's root is made under.
pub const SECTION_AWARDS: &str = "awards";
pub const SECTION_STAGE_ACTIONS: &str = "stage actions";
pub const SECTION_CANCELS: &str = "cancellations";
pub const SECTION_FOUNDATION: &str = "Foundation payments";
pub const SECTION_TERM: &str = "term decision items";
pub const LABEL_AWARDS: &str = "agc_body.awards";
pub const LABEL_STAGE_ACTIONS: &str = "agc_body.stage_actions";
pub const LABEL_CANCELS: &str = "agc_body.cancels";
pub const LABEL_FOUNDATION: &str = "agc_body.foundation";
pub const LABEL_TERM: &str = "agc_body.term";

/// A stage action (D-47, D-132): the first sync binds the payee and shows `K1`, the PUBLIC key of `k1`, with `k1`'s signature
/// over `(C, payee)` (never `k1` itself, DW-157); a release shows the next link and its checkpoint. ⛔ Part of the format from Story 2.18 so the format is frozen once; Story 9.1 applies them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageAction {
    Sync { c: [u8; 32], k1_public: [u8; K1_KEY_BYTES], payee: Field, signature: [u8; K1_SIGNATURE_BYTES] },
    Release { c: [u8; 32], k_i: Field, bps: u16 },
}

/// ⭐ **Story 17.21 (D-828; `test-list7` only): the label of the test-only seventh list's root.** Distinct from every other label (a test lists them all).
#[cfg(feature = "test-list7")]
pub const LABEL_TEST_SEVENTH: &str = "agc_body.test_seventh";
#[cfg(feature = "test-list7")]
pub const SECTION_TEST_SEVENTH: &str = "test-only seventh list";

/// ⭐ **Story 17.21: the test-only seventh list's item**: an opaque FIXED-size record, a `u64` tag (LE) and 32 opaque bytes, 40 B on the wire. No fee, no state
/// effect, no signature, no lane, no route: the smallest item that can carry the property "a list that exists only from a height".
#[cfg(feature = "test-list7")]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TestSeventhItem {
    pub tag: u64,
    pub data: [u8; 32],
}

/// The most items a block may carry in the test-only seventh list.
#[cfg(feature = "test-list7")]
pub const TEST_LIST_MAX_ITEMS: usize = 8;

#[cfg(feature = "test-list7")]
impl WireItem for TestSeventhItem {
    const MIN_WIRE: usize = 40;
    const SECTION: &'static str = SECTION_TEST_SEVENTH;

    fn wire_len(&self) -> usize {
        Self::MIN_WIRE
    }

    fn write_wire(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.tag.to_le_bytes());
        out.extend_from_slice(&self.data);
    }

    fn read_wire(input: &mut &[u8]) -> Result<Self, &'static str> {
        let tag = u64::from_le_bytes(take_array::<8>(input)?);
        let data = take_array::<32>(input)?;
        Ok(TestSeventhItem { tag, data })
    }
}

/// One item of a block's extension lists: its wire encoding, whole.
pub trait WireItem: Sized {
    /// The list this item lives in (an error names it).
    const SECTION: &'static str;
    /// The fewest bytes one encoded item can take: what a declared count is bounded by before anything is allocated.
    const MIN_WIRE: usize;
    /// The exact length of this item's encoding, by arithmetic.
    fn wire_len(&self) -> usize;
    fn write_wire(&self, out: &mut Vec<u8>);
    /// Reads one item from the front of `input`, advancing it. `Err` names what is wrong.
    fn read_wire(input: &mut &[u8]) -> Result<Self, &'static str>;
}

fn take<'a>(input: &mut &'a [u8], n: usize) -> Result<&'a [u8], &'static str> {
    if input.len() < n {
        return Err("the item ends inside a field");
    }
    let (head, tail) = input.split_at(n);
    *input = tail;
    Ok(head)
}

fn take_array<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], &'static str> {
    Ok(take(input, N)?.try_into().expect("take returned exactly N bytes"))
}

impl WireItem for SignedAward {
    const MIN_WIRE: usize = 32 + 4 + 16 + 4 + 32 + 1 + CITY_SIGNATURE_BYTES;
    const SECTION: &'static str = SECTION_AWARDS;

    fn wire_len(&self) -> usize {
        Self::MIN_WIRE + 2 * self.terms.schedule.len()
    }

    fn write_wire(&self, out: &mut Vec<u8>) {
        let t = &self.terms;
        out.extend_from_slice(&t.code);
        out.extend_from_slice(&t.city.to_le_bytes());
        out.extend_from_slice(&t.total.to_le_bytes());
        out.extend_from_slice(&t.expiry_epoch.to_le_bytes());
        out.extend_from_slice(&t.commitment);
        // `check_wire_shape` has already refused a schedule that does not fit a byte: an item is encoded only after it.
        out.push(u8::try_from(t.schedule.len()).unwrap_or(u8::MAX));
        for bps in &t.schedule {
            out.extend_from_slice(&bps.to_le_bytes());
        }
        out.extend_from_slice(&self.signature);
    }

    fn read_wire(input: &mut &[u8]) -> Result<Self, &'static str> {
        let code = take_array::<32>(input)?;
        let city = u32::from_le_bytes(take_array(input)?);
        let total = u128::from_le_bytes(take_array(input)?);
        let expiry_epoch = u32::from_le_bytes(take_array(input)?);
        let commitment = take_array::<32>(input)?;
        let n = usize::from(take_array::<1>(input)?[0]);
        // A schedule above `MAX_CHECKPOINTS` can never be a stored award (D-52): refused here, so a count byte cannot
        // make the decode read or hold more than 2 x 16 bytes of schedule.
        if n > MAX_CHECKPOINTS {
            return Err("the schedule has more than MAX_CHECKPOINTS checkpoints");
        }
        let mut schedule = Vec::with_capacity(n);
        for _ in 0..n {
            schedule.push(u16::from_le_bytes(take_array(input)?));
        }
        let signature = take_array::<CITY_SIGNATURE_BYTES>(input)?;
        Ok(SignedAward {
            terms: AwardTerms {
                code,
                city,
                total,
                schedule,
                commitment,
                expiry_epoch,
            },
            signature,
        })
    }
}

impl WireItem for SignedCancel {
    const MIN_WIRE: usize = 32 + 4 + 32 + CITY_SIGNATURE_BYTES;
    const SECTION: &'static str = SECTION_CANCELS;

    fn wire_len(&self) -> usize {
        Self::MIN_WIRE
    }

    fn write_wire(&self, out: &mut Vec<u8>) {
        let t = &self.terms;
        out.extend_from_slice(&t.code);
        out.extend_from_slice(&t.city.to_le_bytes());
        out.extend_from_slice(&t.commitment);
        out.extend_from_slice(&self.signature);
    }

    fn read_wire(input: &mut &[u8]) -> Result<Self, &'static str> {
        let code = take_array::<32>(input)?;
        let city = u32::from_le_bytes(take_array(input)?);
        let commitment = take_array::<32>(input)?;
        let signature = take_array::<CITY_SIGNATURE_BYTES>(input)?;
        Ok(SignedCancel {
            terms: CancelTerms { code, city, commitment },
            signature,
        })
    }
}

impl WireItem for FoundationPayment {
    // seq 8 + amount 8 + pk 32 + tag_field + purpose_len 2 + fee 8 + expiry_height 8 + signature count 2, no purpose and no signature.
    const MIN_WIRE: usize = 68 + TAG_FIELD_LEN;
    const SECTION: &'static str = SECTION_FOUNDATION;

    fn wire_len(&self) -> usize {
        self.wire_size()
    }

    fn write_wire(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.seq.to_le_bytes());
        out.extend_from_slice(&self.amount.to_le_bytes());
        out.extend_from_slice(&self.pk);
        out.extend_from_slice(&self.tag_field);
        // A purpose or a signature set too long for its bound is written with a count the reader refuses (`check_wire_shape`).
        out.extend_from_slice(&u16::try_from(self.purpose.len()).unwrap_or(u16::MAX).to_le_bytes());
        out.extend_from_slice(&self.purpose);
        out.extend_from_slice(&self.fee.to_le_bytes());
        out.extend_from_slice(&self.expiry_height.to_le_bytes());
        out.extend_from_slice(&u16::try_from(self.signatures.len()).unwrap_or(u16::MAX).to_le_bytes());
        for (index, signature) in &self.signatures {
            out.extend_from_slice(&index.to_le_bytes());
            out.extend_from_slice(signature);
        }
    }

    fn read_wire(input: &mut &[u8]) -> Result<Self, &'static str> {
        let seq = u64::from_le_bytes(take_array(input)?);
        let amount = u64::from_le_bytes(take_array(input)?);
        let pk = take_array::<32>(input)?;
        let tag_field = take_array::<TAG_FIELD_LEN>(input)?;
        let purpose_len = usize::from(u16::from_le_bytes(take_array(input)?));
        // Bounded before anything is allocated: a length byte cannot make the decode hold more than the purpose's bound.
        if purpose_len > FOUNDATION_PURPOSE_MAX_BYTES {
            return Err("the purpose is longer than FOUNDATION_PURPOSE_MAX_BYTES");
        }
        let purpose = take(input, purpose_len)?.to_vec();
        let fee = u64::from_le_bytes(take_array(input)?);
        let expiry_height = u64::from_le_bytes(take_array(input)?);
        let n = usize::from(u16::from_le_bytes(take_array(input)?));
        // More signatures than an item may carry (D-846) are refused here; and each signature is read from the bytes that remain.
        if n > MAX_FOUNDATION_SIGNATURES {
            return Err("more signatures than MAX_FOUNDATION_SIGNATURES");
        }
        let mut signatures = Vec::with_capacity(n);
        for _ in 0..n {
            let index = u32::from_le_bytes(take_array(input)?);
            signatures.push((index, take_array::<{ phase1_math::HYBRID_SIGNATURE_BYTES }>(input)?));
        }
        Ok(FoundationPayment { seq, amount, pk, tag_field, purpose, fee, expiry_height, signatures })
    }
}

/// Story 10.2: a term item is a seal or a chunk, told apart by its first byte (`foundation/term.rs` is the one encoding).
impl WireItem for TermItem {
    const MIN_WIRE: usize = crate::chain_storage::foundation::term::TERM_ITEM_MIN_WIRE;
    const SECTION: &'static str = SECTION_TERM;

    fn wire_len(&self) -> usize {
        TermItem::wire_len(self)
    }

    fn write_wire(&self, out: &mut Vec<u8>) {
        TermItem::write_wire(self, out)
    }

    fn read_wire(input: &mut &[u8]) -> Result<Self, &'static str> {
        TermItem::read_wire(input)
    }
}

const TAG_SYNC: u8 = 0x00;
const TAG_RELEASE: u8 = 0x01;

impl WireItem for StageAction {
    // The shorter of the two forms (a release: tag + C + link + bps).
    const MIN_WIRE: usize = 1 + 32 + 32 + 2;
    const SECTION: &'static str = SECTION_STAGE_ACTIONS;

    fn wire_len(&self) -> usize {
        match self {
            StageAction::Sync { .. } => 1 + 32 + K1_KEY_BYTES + 32 + K1_SIGNATURE_BYTES,
            StageAction::Release { .. } => 1 + 32 + 32 + 2,
        }
    }

    fn write_wire(&self, out: &mut Vec<u8>) {
        match self {
            StageAction::Sync { c, k1_public, payee, signature } => {
                out.push(TAG_SYNC);
                out.extend_from_slice(c);
                out.extend_from_slice(k1_public);
                out.extend_from_slice(payee);
                out.extend_from_slice(signature);
            },
            StageAction::Release { c, k_i, bps } => {
                out.push(TAG_RELEASE);
                out.extend_from_slice(c);
                out.extend_from_slice(k_i);
                out.extend_from_slice(&bps.to_le_bytes());
            },
        }
    }

    fn read_wire(input: &mut &[u8]) -> Result<Self, &'static str> {
        match take_array::<1>(input)?[0] {
            TAG_SYNC => Ok(StageAction::Sync {
                c: take_array(input)?,
                k1_public: take_array(input)?,
                payee: take_array(input)?,
                signature: take_array(input)?,
            }),
            TAG_RELEASE => Ok(StageAction::Release {
                c: take_array(input)?,
                k_i: take_array(input)?,
                bps: u16::from_le_bytes(take_array(input)?),
            }),
            _ => Err("an unknown stage-action tag"),
        }
    }
}

/// An item that is refused on the way OUT for the reason it would be refused on the way in (a schedule that cannot be
/// written).
pub(super) fn check_wire_shape<T: WireItem>(item: &T, index: usize) -> Result<(), AgcBlockError> {
    let mut one = Vec::with_capacity(item.wire_len());
    item.write_wire(&mut one);
    let mut rest: &[u8] = &one;
    T::read_wire(&mut rest).map_err(|why| AgcBlockError::Item {
        section: T::SECTION,
        index,
        why,
    })?;
    Ok(())
}

/// The length of the whole list on the wire: the 4-byte count and every item.
pub fn list_encoded_len<T: WireItem>(items: &[T]) -> usize {
    items.iter().fold(4usize, |n, i| n.saturating_add(i.wire_len()))
}

/// The list's bytes: count (u32 LE) then each item. Refuses a list a decode would refuse.
pub(super) fn write_list<T: WireItem>(items: &[T], out: &mut Vec<u8>) -> Result<(), AgcBlockError> {
    let count = u32::try_from(items.len()).map_err(|_| AgcBlockError::TooLarge {
        found: usize::MAX,
        max: super::MAX_BLOCK_BYTES,
    })?;
    out.extend_from_slice(&count.to_le_bytes());
    for (index, item) in items.iter().enumerate() {
        check_wire_shape(item, index)?;
        item.write_wire(out);
    }
    Ok(())
}

/// Reads one list from the front of `rest`: the count, **bounded by the bytes that remain before anything is
/// allocated** (`count x MIN_WIRE <= remaining`), then the items. Returns the items and what follows.
pub(super) fn read_list<T: WireItem>(rest: &[u8]) -> Result<(Vec<T>, &[u8]), AgcBlockError> {
    if rest.len() < 4 {
        return Err(AgcBlockError::Truncated {
            section: T::SECTION,
            needed: 4,
            found: rest.len(),
        });
    }
    let (count_raw, mut body) = rest.split_at(4);
    let count = u32::from_le_bytes(count_raw.try_into().expect("4 bytes"));
    let needed = (count as usize).checked_mul(T::MIN_WIRE);
    if needed.map_or(true, |n| n > body.len()) {
        return Err(AgcBlockError::ListCountMismatch {
            section: T::SECTION,
            count,
            min_each: T::MIN_WIRE,
            found: body.len(),
        });
    }
    let mut items = Vec::with_capacity(count as usize);
    for index in 0..count as usize {
        items.push(T::read_wire(&mut body).map_err(|why| AgcBlockError::Item {
            section: T::SECTION,
            index,
            why,
        })?);
    }
    Ok((items, body))
}

/// The list's wire bytes as one preimage: count then each item (what the codec writes, so there is one encoding).
fn list_preimage<T: WireItem>(items: &[T]) -> Result<Vec<u8>, AgcBlockError> {
    let mut buf = Vec::with_capacity(list_encoded_len(items));
    write_list(items, &mut buf)?;
    Ok(buf)
}

/// **The root one extension list contributes to `body_root`** (`design.md` §2 "Extension lists"): a domain-separated
/// Blake2b-256 by the block hash's own hasher under the list's label and the network's byte, over the list's wire bytes
/// (count, then every item), length-prefixed as a byte string is, exactly like a transaction id. **An empty list hashes
/// the preimage `04 00 00 00 ‖ 00 00 00 00`** (length 4, count 0): a fixed value per network and label, pinned by a
/// known-answer vector, so a block without items has a deterministic root.
pub fn list_root<T: WireItem>(
    network: Network,
    label: &'static str,
    items: &[T],
) -> Result<FixedHash, AgcBlockError> {
    let preimage = list_preimage(items)?;
    Ok(
        DomainSeparatedConsensusHasher::<BlocksHashDomain, Blake2b<U32>>::new_with_network(label, network)
            .chain(&preimage)
            .finalize()
            .into(),
    )
}

/// The wire bytes of a whole tail of lists, awards then stage actions then cancellations then the Foundation's payments then (Story 10.2) the
/// term decision's items (what the codec writes after the payments, and what a compact-block announcement carries in one piece).
pub fn encode_lists(
    awards: &[SignedAward],
    stage_actions: &[StageAction],
    cancels: &[SignedCancel],
    foundation: &[FoundationPayment],
    term: &[TermItem],
) -> Result<Vec<u8>, AgcBlockError> {
    let mut out = Vec::with_capacity(
        list_encoded_len(awards)
            .saturating_add(list_encoded_len(stage_actions))
            .saturating_add(list_encoded_len(cancels))
            .saturating_add(list_encoded_len(foundation))
            .saturating_add(list_encoded_len(term)),
    );
    write_list(awards, &mut out)?;
    write_list(stage_actions, &mut out)?;
    write_list(cancels, &mut out)?;
    write_list(foundation, &mut out)?;
    write_list(term, &mut out)?;
    Ok(out)
}

/// The five lists of [`decode_lists`].
pub type DecodedLists = (Vec<SignedAward>, Vec<StageAction>, Vec<SignedCancel>, Vec<FoundationPayment>, Vec<TermItem>);

/// The five lists decoded from exactly `bytes` (no byte left over), each bounded by the bytes that remain.
pub fn decode_lists(bytes: &[u8]) -> Result<DecodedLists, AgcBlockError> {
    let (lists, rest) = decode_lists_prefix(bytes)?;
    if !rest.is_empty() {
        return Err(AgcBlockError::TrailingBytes { found: rest.len() });
    }
    Ok(lists)
}

/// Story 14.8a: the five lists decoded from the FRONT of `bytes`, and the bytes after them (in a block, the sixth list: the two-input payments).
pub fn decode_lists_prefix(bytes: &[u8]) -> Result<(DecodedLists, &[u8]), AgcBlockError> {
    let (awards, rest) = read_list::<SignedAward>(bytes)?;
    let (stage_actions, rest) = read_list::<StageAction>(rest)?;
    let (cancels, rest) = read_list::<SignedCancel>(rest)?;
    let (foundation, rest) = read_list::<FoundationPayment>(rest)?;
    let (term, rest) = read_list::<TermItem>(rest)?;
    Ok(((awards, stage_actions, cancels, foundation, term), rest))
}

/// The smallest the five empty ITEM lists can be: five counts. ⚠️ Story 14.8a: this is NOT the whole trailer of an empty block any more: the sixth list
/// (the two-input payments) adds its own count, `TWO_INPUT_COUNT_BYTES` (`codec.rs`), so an empty block's lists end in 24 zero bytes. Kept at five
/// because it is what Mechanism 3's byte budget subtracts (`judge_items`) and what the compact announcement's item tail carries: the item lists only.
pub const EMPTY_LISTS_WIRE_BYTES: usize = 5 * 4;

/// **The fee of one item (D-128, `mechanisms.md` §5 item 9): `FEE_PRICE_PER_BYTE x its wire size`**, derived and never
/// a field, so it cannot be misstated. The price is `phase1_math::FEE_PRICE_PER_BYTE` (D-25, its one definition); there
/// is no new constant.
pub fn item_fee<T: WireItem>(item: &T) -> u128 {
    phase1_math::FEE_PRICE_PER_BYTE.saturating_mul(item.wire_len() as u128)
}

/// A message's items (each the canonical wire bytes of ONE item) through the one decode: every item must read whole and
/// leave no byte over, so a message cannot say what a binary block cannot.
pub fn decode_message_items<T: WireItem>(raw: &[Vec<u8>]) -> Result<Vec<T>, AgcBlockError> {
    raw.iter()
        .enumerate()
        .map(|(index, bytes)| {
            let mut rest: &[u8] = bytes;
            let item = T::read_wire(&mut rest).map_err(|why| AgcBlockError::Item {
                section: T::SECTION,
                index,
                why,
            })?;
            if rest.is_empty() {
                Ok(item)
            } else {
                Err(AgcBlockError::Item {
                    section: T::SECTION,
                    index,
                    why: "bytes remain after the item",
                })
            }
        })
        .collect()
}

/// The wire bytes of each item of a list, one `Vec` per item (what a message carries).
pub fn encode_message_items<T: WireItem>(items: &[T]) -> Result<Vec<Vec<u8>>, AgcBlockError> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            check_wire_shape(item, index)?;
            let mut one = Vec::with_capacity(item.wire_len());
            item.write_wire(&mut one);
            Ok(one)
        })
        .collect()
}

impl StageAction {
    /// **Story 16.7 (promoted from the Story 9.7 test seam): the honest first sync of the award `c` for the seed `k1`**: `K1`, the payee and `k1`'s
    /// signature over `(G, C, payee)` (`phase1_math::sync_message`, chain-bound: D-212, `genesis` is `G`). `k1` itself goes nowhere. The one
    /// place a signer builds a sync: `agc_sign sync` calls it and builds no preimage.
    pub fn first_sync(genesis: &[u8; 32], c: [u8; 32], k1_seed: &[u8; 32], payee: Field) -> StageAction {
        use crate::chain_storage::city_keys::{ed25519_public_of, ed25519_sign};
        StageAction::Sync {
            c,
            k1_public: ed25519_public_of(k1_seed),
            payee,
            signature: ed25519_sign(k1_seed, &phase1_math::sync_message(genesis, &c, &payee)),
        }
    }

    /// **Story 16.7: whether a sync's signature verifies under its own `K1` for the chain `genesis`** (`Ed25519Strict` over `sync_message`: the check
    /// `phase1_math::check_sync` makes). ⚠️ It is the SIGNATURE only: that `K1` hashes to the award's `C` needs the award's code and expiry, which
    /// only the node holds (`check_sync`); a release is no signature, so it is `false` here.
    pub fn sync_signature_verifies(&self, genesis: &[u8; 32]) -> bool {
        use phase1_math::SignatureScheme;
        match self {
            StageAction::Sync { c, k1_public, payee, signature } => {
                crate::chain_storage::city_keys::Ed25519Strict::verify(k1_public, &phase1_math::sync_message(genesis, c, payee), signature)
            },
            StageAction::Release { .. } => false,
        }
    }
}

/// Test seam (Story 9.7, D-132): [`StageAction::first_sync`] under its old name.
#[cfg(test)]
pub(crate) fn signed_sync(genesis: &[u8; 32], c: [u8; 32], k1_seed: &[u8; 32], payee: Field) -> StageAction {
    StageAction::first_sync(genesis, c, k1_seed, payee)
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("LABEL_AWARDS", hex::encode(LABEL_AWARDS.as_bytes())),
        ("LABEL_STAGE_ACTIONS", hex::encode(LABEL_STAGE_ACTIONS.as_bytes())),
        ("LABEL_CANCELS", hex::encode(LABEL_CANCELS.as_bytes())),
        ("LABEL_FOUNDATION", hex::encode(LABEL_FOUNDATION.as_bytes())),
        ("LABEL_TERM", hex::encode(LABEL_TERM.as_bytes())),
        ("SignedAward::MIN_WIRE", SignedAward::MIN_WIRE.to_string()),
        ("SignedCancel::MIN_WIRE", SignedCancel::MIN_WIRE.to_string()),
        ("FoundationPayment::MIN_WIRE", FoundationPayment::MIN_WIRE.to_string()),
        ("TermItem::MIN_WIRE", TermItem::MIN_WIRE.to_string()),
        ("StageAction::MIN_WIRE", StageAction::MIN_WIRE.to_string()),
        ("TAG_SYNC", TAG_SYNC.to_string()),
        ("TAG_RELEASE", TAG_RELEASE.to_string()),
        ("EMPTY_LISTS_WIRE_BYTES", EMPTY_LISTS_WIRE_BYTES.to_string()),
    ]
}
