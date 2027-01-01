// Copyright 2026. The AggoraCoin Project
//
// Story 2.20: **the mempool lane for Mechanism 3's items** (awards, stage actions, cancellations), beside the `PaymentMempool`.
//
// What it is: a bounded, arrival-ordered list of items that were valid, ALONE, on the tip when they came in (the check is
// `AgcChainState::check_items`, i.e. the apply's own `judge_items` over scratch rows: no second rule set), plus the conflict keys
// that keep two items for the same slot out. It owns no rule of its own about an item; it only decides what the pool holds.
//
// **The order and the eviction (D-128, `mechanisms.md` §5 item 9).** Every item pays the SAME per-byte price, from its CITY's
// treasury, so there is no fee to rank by. The lane therefore keeps ARRIVAL ORDER within its byte budget and, when it is full,
// **evicts the oldest first**; an item also leaves when it is older than `LANE_MAX_AGE_BLOCKS`. This is mempool policy, not
// consensus: a block is judged by `judge_items` whatever order the lane chose.
//
// **Conflict keys.** An award and a cancellation are keyed by `C` (one pending award per `C`, one pending cancellation per `C`);
// a stage action by `(C, bps)` for a release and by `C` alone for the (single) first sync. First seen keeps the slot; there is no
// replace.
//
// ⛔ **THE I-10 ANSWER (D-26): who can fill this lane without real use, and what does it cost the node?**
//
//  1. *Only a holder of a city's signing key can get a new item PAST the check*: an award and a cancellation are signed by the
//     city's one key (a published table, `city_keys.rs`), a sync by `k1` (whose public key the award committed to in `C`) and a
//     release shows the next link of a hash chain it must derive. An item that fails is refused and NEVER stored, so the lane's
//     size is bounded by what key holders submit, not by what a stranger sends.
//  2. *A key holder's items cost this node a bounded amount, not nothing to the holder*: every item pays
//     `FEE_PRICE_PER_BYTE x its size` from its CITY's treasury when it is MINED (D-128), counts against the city's 10% monthly
//     cap, and a city can only hold what it has (R-14). ⚠️ An item that is valid alone but never mined (say, one of many awards
//     that together exceed the city's cap) pays NOTHING, so a holder CAN fill the lane for free. What bounds the node is the lane's
//     own caps, by BYTES (`LANE_MAX_BYTES`) and by COUNT (`LANE_MAX_ITEMS`), with the oldest evicted: the holder costs this node's
//     memory nothing beyond them, but can displace other cities' pending items (there is no per-city quota; a fairness limit,
//     not an I-10 one).
//  3. *The CPU a stranger CAN spend is a signature check, and that is budgeted.* `JunkProofDefence` budgets PROOF verifications
//     (`VERIFY_COST_US` 6,400 us); an item's check is, since Story 23.3 (D-844), a HYBRID verification (Ed25519 first, then SLH-DSA: 0.12 ms for a wrong
//     Ed25519 half, 0.6 ms to 1.9 ms for a copied Ed25519 half over junk, 0.8 ms to 2.5 ms (median) for junk ground against the verifier, Story 23.3's
//     measurement) or a Poseidon2 link derivation plus a few reads, which this lane rounds up to `ITEM_CHECK_COST_US`
//     (3,000 us). It has its OWN token buckets (`CheckBudget`):
//     a global one that can take at most `ITEM_GLOBAL_REFILL_PER_SEC x ITEM_CHECK_COST_US` = 0.1 core, however many senders
//     there are, and a per-sender one so one sender cannot spend the global one alone. The cheap refusals (a conflict key already
//     pending, an item bigger than the lane) come BEFORE a token is spent and cost a map lookup.
//     **The Ed25519 half first, under its own small charge.** An item with a hybrid signature first spends one CHEAP check (`ITEM_CHEAP_CHECK_COST_US`,
//     its own buckets: per sender and for the node, half of the node's kept for senders with credit). Only an item whose Ed25519 half passes then spends from
//     the global bucket above, which prices SLH-DSA. A wrong Ed25519 half costs its sender one check of its own quota and a credit, and the node's SLH-DSA
//     budget nothing, so a flood of them cannot empty it. Charging is all that the first look decides: the verdict is still the apply's own check.
//     ⚠️ Left: a published, genuine Ed25519 half on a broken SLH-DSA half passes the first step and draws the global bucket as before (unless the item is
//     pending or applied here); and stage actions and term chunks, which carry no hybrid signature, still draw it for a check that runs no SLH-DSA.
//     DW-977: strangers together can only take the node's budget down to `ITEM_RESERVED`; the rest is for senders with CREDIT, which an item that passed
//     its check earns (and a peer that has relayed `GRADUATION_VALID` payments that verified starts with). A credit is spent on each check, so what a sender
//     draws from the reserve is at most `ITEM_CREDIT_PER_VALID` checks for each valid item it brought. The SLH-DSA total is what it was: a tenth of a core,
//     and the cheap step's is a second tenth.
//     ⚠️ What is left: a peer that has brought this node nothing valid yet still competes with the strangers for its first item.
//  4. *Revalidation is bounded by the same caps, and does not re-verify a signature it has verified* (Story 23.3): after a block the lane re-judges at
//     most `LANE_MAX_ITEMS` items, but a hybrid signature that verified once is REMEMBERED (`authority_sig::verify_remembered`, keyed by the hash of the
//     key, the digest and the signature, so a different signature or key is a miss), so a re-judge is rules and reads, not an SLH-DSA verify. And the
//     bytes cap (`LANE_MAX_BYTES`, four floor blocks) holds at most about 16 hybrid items: the worst re-judge WITHOUT the memory is about 16 x 3 ms.
//     A copy of an item that is pending (the conflict key) or applied (`AgcChainState::refuse_applied_copy_for_lane`) is refused by a lookup BEFORE a
//     token is spent and before any signature is checked (DW-1571).
//  5. *Block validation never waits on this lane* (as with the junk-proof defence): `AgcChainState` does not know it exists.
//
// ⚠️ `[RESEARCH-GRADE]`: the numbers are placeholders for Story 6.3 to measure; the shape is the requirement.
use std::collections::{BTreeMap, HashMap};

use sha2::{Digest, Sha256};

use phase1_math::{MAX_AWARDS_PER_BLOCK, MAX_AWARDS_PER_CITY_PER_BLOCK, MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK};

use crate::{
    blocks::agc_block::{StageAction, WireItem},
    chain_storage::{awards::{SignedAward, SignedCancel}, foundation::{term::TermItem, FoundationPayment}},
};

// ⭐ **Story 8.7d (D-206): the Foundation's payments ride this lane as KIND 5, with their OWN quota and apart from the city items.**
// The Foundation has no city, so `LANE_MAX_ITEMS_PER_CITY` does not apply, and a Foundation payment never takes a slot from, or evicts, a
// city's item (nor an ordinary payment, which is in a different pool altogether). What admits one: its `seq` is exactly `paid` plus the
// payments already pending (so the pending ones are a contiguous run from the account's counter), and the apply's own checks pass over
// the whole run (the form and the 1 AGC floor, the signatures, the balance). It leaves when a block mines it, when a reorg moves `paid`
// so that it no longer follows (DROPPED, not held), or when it is older than `LANE_MAX_AGE_BLOCKS`. A template takes at most
// `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` of the run, last, after every ordinary payment that fits.
//
// ⛔ I-10 (D-26): who can fill it without real use? Only the holder of the Foundation's signing key can get a payment past the check
// (a hybrid signature since Story 23.4, verified once and then remembered by `authority_sig::verify_remembered`, so the pending run costs no
// second verification; the new payment's check is charged to the same `CheckBudget` as any item), so the lane is bounded by
// `LANE_MAX_FOUNDATION` payments of at most `MAX_FOUNDATION_WIRE_BYTES` each, and a stranger can fill none of it.

/// The most Foundation payments the lane holds at once: a contiguous run from the account's counter. One block takes
/// `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` (1 since Story 17.16), so 16 is sixteen blocks of the director's queue.
pub const LANE_MAX_FOUNDATION: usize = 16;
/// The most bytes one Foundation payment can take on the wire: the largest legal payment (⭐ Story 23.4, D-846): the fixed fields, the longest
/// purpose and `MAX_FOUNDATION_SIGNATURES` hybrid signatures, `100 + 256 + 2 × 7,924` = 16,204 B. Enforced by the relay and the gRPC route
/// before any work.
pub const MAX_FOUNDATION_WIRE_BYTES: usize = <FoundationPayment as WireItem>::MIN_WIRE +
    crate::chain_storage::foundation::FOUNDATION_PURPOSE_MAX_BYTES +
    crate::chain_storage::foundation::MAX_FOUNDATION_SIGNATURES * crate::chain_storage::foundation::FOUNDATION_SIGNATURE_WIRE_BYTES;
const _: () = assert!(MAX_FOUNDATION_WIRE_BYTES == 16_204);
// A block's worth of the largest payment fits the Mechanism 3 floor budget (Story 1.25's relation, DW-844).
const _: () = assert!(phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK * MAX_FOUNDATION_WIRE_BYTES <= phase1_math::M3_BLOCK_FLOOR_BYTES as usize);

// ⭐ **Story 10.2 (D-215): the Foundation's term decision rides this lane as KINDS 6 (a seal) and 7 (a chunk), in their OWN quota** and apart from
// the city items and the Foundation's payments: a term item never takes a slot from, or evicts, one of those. What admits one: the apply's own
// checks pass over the whole pending run plus this item (a seal's signatures, notice and revision; a chunk's seal, Merkle path and running sum), so
// a chunk before its seal gets the named refusal `NoSealForChunk`. It leaves when a block mines it (the run no longer accepts it), when a newer seal
// makes it stale, or when it is older than `LANE_MAX_AGE_BLOCKS`. A template takes the longest prefix of the run a block may carry (one seal,
// first, and `TERM_CHUNKS_PER_BLOCK` chunks), never evicting anything.
//
// ⛔ I-10 (D-26): who can fill it without real use? Only the holder of the Foundation's signing key can get a SEAL past the check; a chunk passes only
// if it reaches the root of a seal the Foundation signed, so a stranger can forge none. The lane is bounded by `LANE_MAX_TERM` items of at most
// `MAX_TERM_WIRE_BYTES` each, and every item that is MINED costs the Foundation its per-byte fee.

/// The most term-decision items the lane holds at once (a run in arrival order): two chunks a block, so sixteen blocks of one decision's upload.
pub const LANE_MAX_TERM: usize = 32;
/// **Jean's J2 (I-10): the most city re-key batches (kind 9) the term quota holds at once**: two blocks of a drain (`2 * REKEY_ITEMS_PER_BLOCK`). The pool
/// re-judges the whole pending term run on every submission and after every block, and a batch is the dear item (two signature verifies and up to 384
/// entry checks), so a queue of 32 valid batches would make every junk submission cost 32 batch applies. The whole roster is 74 batches: it queues 8 at a
/// time as blocks drain it. A ninth is refused `TermFull`; seals and chunks are unaffected (they count only under `LANE_MAX_TERM`).
pub const LANE_MAX_REKEY: usize = 2 * phase1_math::REKEY_ITEMS_PER_BLOCK;
/// The most bytes one term item can take on the wire: a seal (`TERM_SEAL_MAX_BYTES`); a chunk is bounded by `TERM_CHUNK_MAX_BYTES`. Enforced by the
/// relay and the gRPC route before any work.
pub const MAX_TERM_WIRE_BYTES: usize = phase1_math::TERM_SEAL_MAX_BYTES;
/// The most bytes one term CHUNK can take on the wire (`TERM_CHUNK_MAX_BYTES`): the gRPC route's bound for kind 7.
pub const MAX_TERM_CHUNK_WIRE_BYTES: usize = phase1_math::TERM_CHUNK_MAX_BYTES;
const _: () = assert!(MAX_TERM_CHUNK_WIRE_BYTES <= MAX_TERM_WIRE_BYTES);
// ⭐ Story 23.3 (D-846): the coupled constants move together, each relation asserted where the node reads it. A term seal and the two chunks a block may carry
// are exactly the Mechanism 3 floor budget; a full re-key batch rides alone at the floor; the batch cap and the entry size leave the batch inside it; an ADD
// entry (a 64-byte hybrid key) fits a chunk.
const _: () = assert!(
    phase1_math::TERM_SEAL_MAX_BYTES + 2 * phase1_math::TERM_CHUNK_MAX_BYTES == phase1_math::M3_BLOCK_FLOOR_BYTES as usize,
    "a seal and two chunks are the floor budget"
);
const _: () = assert!(phase1_math::REKEY_ITEM_MAX_BYTES == phase1_math::M3_BLOCK_FLOOR_BYTES as usize, "a full re-key batch rides alone at the floor");
const _: () = assert!(
    4 + phase1_math::HYBRID_KEY_BYTES + 4 == 72 &&
        13 + phase1_math::REMOVAL_REASON_MAX_BYTES +
            crate::chain_storage::foundation::MAX_FOUNDATION_SIGNATURES * crate::chain_storage::foundation::FOUNDATION_SIGNATURE_WIRE_BYTES +
            crate::chain_storage::foundation::rekey::FOUNDER_SIGNATURE_WIRE_BYTES +
            119 * 72 <=
            phase1_math::REKEY_ITEM_MAX_BYTES,
    "119 re-key entries of 72 B, the longest reason, two Foundation signatures and one founder signature fit the batch bound"
);
const _: () = assert!(phase1_math::REKEY_BATCH_MAX_ENTRIES == 119);
const _: () = assert!(crate::chain_storage::foundation::term::ADD_ENTRY_WIRE == 78 && crate::chain_storage::foundation::term::ADD_ENTRY_WIRE < phase1_math::TERM_CHUNK_MAX_BYTES);
/// **Story 16.24: the most bytes one city re-key batch can take on the wire** (`REKEY_ITEM_MAX_BYTES`, the Mechanism 3 floor). Enforced by the relay and the
/// gRPC route (kind 9) before any work. The lane's term quota counts items, so the most the lane holds is `LANE_MAX_REKEY` of these (J2).
pub const MAX_TERM_REKEY_WIRE_BYTES: usize = phase1_math::REKEY_ITEM_MAX_BYTES;

/// The most bytes of items the lane holds. Four blocks' worth of Mechanism 3 at the 32,768 B floor budget (`M3_BLOCK_FLOOR_BYTES`, D-846; it was 64 KiB
/// at the 15,000 B floor, about four blocks too, before the 7,920 B hybrid signature made one award 8 KB).
pub const LANE_MAX_BYTES: usize = 4 * (phase1_math::M3_BLOCK_FLOOR_BYTES as usize);
/// The most bytes one item can take on the wire, which the gRPC route enforces before any work. The largest legal item is an award
/// with `MAX_CHECKPOINTS` checkpoints (a compile-time assertion below pins that it fits): 8,009 B of fixed part with the hybrid signature (Story 23.3, D-844)
/// plus the schedule. It was 1,024.
pub const MAX_ITEM_WIRE_BYTES: usize = 8 * 1024;
const _: () = assert!(<SignedAward as WireItem>::MIN_WIRE + 2 * phase1_math::MAX_CHECKPOINTS <= MAX_ITEM_WIRE_BYTES);
const _: () = assert!(<StageAction as WireItem>::MIN_WIRE + 32 + 64 <= MAX_ITEM_WIRE_BYTES, "the sync is the longer stage form");
const _: () = assert!(<SignedCancel as WireItem>::MIN_WIRE <= MAX_ITEM_WIRE_BYTES);

/// The most items the lane holds: what revalidation after a block re-judges.
pub const LANE_MAX_ITEMS: usize = 512;
/// **Story 9.9 (DW-377, D-138): the most items one city may hold in the lane at once.** One eighth of the lane, so at least eight cities
/// are needed to fill it. A node-local I-10 bound, NOT consensus: relay makes one city's lane-filling network-wide, and without it a
/// single city's key holder could occupy all `LANE_MAX_ITEMS` slots of every node. One block takes at most
/// `MAX_AWARDS_PER_CITY_PER_BLOCK` (2 since Story 1.25; 4 at 120 s) awards and `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK` (8 since Story 17.16; 16 at 120 s) stage
/// actions and cancellations together for a city, 10 items (20 at 120 s), so 64 holds more than six blocks' worth of one city's real need.
pub const LANE_MAX_ITEMS_PER_CITY: usize = LANE_MAX_ITEMS / 8;
const _: () = assert!(LANE_MAX_ITEMS_PER_CITY >= MAX_AWARDS_PER_CITY_PER_BLOCK + MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK);
/// An item admitted more than this many blocks ago leaves the lane: the reorg depth cap, `MAX_REWIND_DEPTH`, by reference.
pub const LANE_MAX_AGE_BLOCKS: u64 = crate::chain_storage::agc_state::MAX_REWIND_DEPTH;
/// What checking one item costs a core, rounded up. ⭐ **Story 23.3 (D-844): 3,000 `[ESTIMATE]`**, priced from the WORST of the junk cases, not from
/// the Ed25519 cost (the Ed25519 half of an item is public, so a copy of a published signature passes it and runs one SLH-DSA verify, DW-1571).
/// Measured on one i5-1135G7 core (`bench/hybrid-verify/README.md`, Stories 23.2 and 23.3), medians: a wrong Ed25519 half is refused in 0.12 ms; a copied
/// Ed25519 half over RANDOM junk runs one SLH-DSA verify, 0.60 ms with SHA-NI and 1.9 ms with software SHA-256; and junk GROUND against the verifier (the
/// WOTS+ chains made long: 1.46 times the chain steps of random junk, DW-1583, Story 23.3's `ground` module of `hybrid_verify_bench`) runs 0.77 ms with SHA-NI
/// and 2.5 ms with software SHA-256 forced (a pessimistic stand-in: the real i7-8700 without SHA instructions is 0.80 ms). 3,000 covers the median of the worst measured case with 18 % to spare; it does NOT cover that case's p99 (3.4 ms
/// without SHA instructions), which is the right reading for a RATE: the budget below is a tenth of a core a second, an average, and a forger who grinds
/// every junk signature pays for the grinding. A core slower than the one measured needs it measured again. A price per item, not per signature: an
/// award or a cancellation carries one hybrid signature; a Foundation item (Story 23.4, D-846) may carry two Foundation signatures, and a second SLH-DSA verify
/// FOR THAT LIST is possible only under a signer set of two keys or more (under a 1-of-1 set a second signature index is out of range and costs no SLH-DSA).
/// ⚠️ **A city re-key batch is different (Story 23.5):** it carries a Foundation half AND a founder half, so even under the 1-of-1 sets every network starts
/// with it can run TWO SLH-DSA verifies (three with two Foundation signatures under a larger set), which this one price does not count. In every case the
/// sender must already hold a valid Ed25519 half for each verify (every Ed25519 half is checked before any SLH-DSA half, DW-1572).
///
/// With it the lane stays a tenth of a core: [`ITEM_GLOBAL_REFILL_PER_SEC`] is 33 (33 x 3,000 us = 99,000 us) and [`ITEM_GLOBAL_BURST`] at most 333 (the
/// one-core-second assertion below). [`ITEM_SENDER_REFILL_PER_SEC`] is 5, so at least seven senders are needed to take the whole global rate (at 10 a
/// second, four could). The burst (300) is below [`LANE_MAX_ITEMS`] and [`MAX_REORG_ITEM_READD`]. A PEER's flood is refused `ItemOverBudget` once the bucket is
/// empty (the lane's ordinary answer). The re-offer of a reorg's abandoned items (`readd_items`) is the node's own (`Origin::Local`): it charges no budget, so it is
/// bounded by [`MAX_REORG_ITEM_READD`] (512) checks, each remembered once it passes (`authority_sig::verify_remembered`), not by the bucket.
pub const ITEM_CHECK_COST_US: u64 = 3_000;
/// Story 23.3 (DW-1577): the signature memory (`authority_sig::SIGNATURE_MEMORY_ENTRIES`) holds at least four lanes' worth of passes, so a full lane's items stay
/// remembered with room for the items of the blocks between two re-judgements.
const _: () = assert!(crate::chain_storage::authority_sig::SIGNATURE_MEMORY_ENTRIES >= 4 * LANE_MAX_ITEMS);
/// Checks a second the whole node spends on lane admission: 33 x 3,000 us = 99,000 us = a tenth of a core.
pub const ITEM_GLOBAL_REFILL_PER_SEC: u64 = 33;
pub const ITEM_GLOBAL_BURST: u64 = 300;
/// One sender's quota.
pub const ITEM_SENDER_REFILL_PER_SEC: u64 = 5;
pub const ITEM_SENDER_BURST: u64 = 40;
/// Senders tracked (attacker-influenced state is capped, I-10); the least recently seen is evicted, one without credit first.
pub const MAX_TRACKED_SENDERS: usize = 256;
/// DW-977: the part of the global burst that only a sender with credit may draw: half.
pub const ITEM_RESERVED: u64 = ITEM_GLOBAL_BURST / 2;
/// DW-977: the checks one valid item earns its sender from the reserve, and the most a sender may hold.
pub const ITEM_CREDIT_PER_VALID: u64 = 4;
pub const ITEM_CREDIT_MAX: u64 = ITEM_SENDER_BURST;
const _: () = assert!(ITEM_SENDER_BURST <= ITEM_RESERVED && ITEM_SENDER_BURST <= ITEM_GLOBAL_BURST - ITEM_RESERVED, "either half holds one sender's burst");
// **The cheap step: the Ed25519 half of a hybrid signature, before the item may draw the budget above.** Node policy, never consensus.
/// What one item's first look costs a core, rounded up `[ESTIMATE]`: a wrong Ed25519 half is refused in 0.12 ms, and the apply's check, which then gives the
/// verdict, looks at it again; an item may carry three such halves (two Foundation signatures and a founder's). So 500 us covers four of them and a few reads.
pub const ITEM_CHEAP_CHECK_COST_US: u64 = 500;
/// Cheap checks a second the whole node spends: 200 x 500 us = a tenth of a core, beside the tenth above. It is far above the 33 full checks a second, so a
/// few senders cannot take it: at 5 a second each, strangers need 40 of them.
pub const ITEM_CHEAP_GLOBAL_REFILL_PER_SEC: u64 = 200;
pub const ITEM_CHEAP_GLOBAL_BURST: u64 = 2_000;
/// The part of the cheap burst that only a sender with credit may draw: half, as [`ITEM_RESERVED`] is of the full one. Senders without an item that passed
/// cannot take it, however many identities and addresses they use.
pub const ITEM_CHEAP_RESERVED: u64 = ITEM_CHEAP_GLOBAL_BURST / 2;
// One sender's cheap quota is its full one (`ITEM_SENDER_REFILL_PER_SEC`, `ITEM_SENDER_BURST`): an honest item takes one of each.
const _: () = assert!(ITEM_CHEAP_GLOBAL_REFILL_PER_SEC * ITEM_CHEAP_CHECK_COST_US <= MAX_ADMISSION_CPU_US_PER_SEC);
const _: () = assert!(ITEM_CHEAP_GLOBAL_BURST * ITEM_CHEAP_CHECK_COST_US <= 1_000_000, "the burst is at most one core-second");
const _: () = assert!(ITEM_CHEAP_GLOBAL_REFILL_PER_SEC > ITEM_GLOBAL_REFILL_PER_SEC, "the cheap step must not be the narrower one");
const _: () = assert!(ITEM_SENDER_BURST <= ITEM_CHEAP_RESERVED && ITEM_SENDER_BURST <= ITEM_CHEAP_GLOBAL_BURST - ITEM_CHEAP_RESERVED);
/// The most items of an abandoned branch a reorg offers back (each is a check).
pub const MAX_REORG_ITEM_READD: usize = LANE_MAX_ITEMS;

/// The most CPU each step of the lane's admission can take, however large the flood: a tenth of a core.
const MAX_ADMISSION_CPU_US_PER_SEC: u64 = 100_000;
const _: () = assert!(ITEM_GLOBAL_REFILL_PER_SEC * ITEM_CHECK_COST_US <= MAX_ADMISSION_CPU_US_PER_SEC);
const _: () = assert!(ITEM_GLOBAL_BURST * ITEM_CHECK_COST_US <= 1_000_000, "the burst is at most one core-second");
const _: () = assert!(ITEM_SENDER_BURST <= ITEM_GLOBAL_BURST);

/// One item of Mechanism 3, whichever list it will ride in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LaneItem {
    Award(SignedAward),
    Stage(StageAction),
    Cancel(SignedCancel),
}

/// The slot an item occupies; two items with one key conflict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LaneKey {
    /// Story 17.12: an award is `(city, C)`, so another city's registration of the same `C` bytes is no conflict (a squat cannot keep the genuine award out of the lane).
    Award(u32, [u8; 32]),
    Cancel(u32, [u8; 32]),
    Sync([u8; 32]),
    Release([u8; 32], u16),
}

impl LaneItem {
    pub fn key(&self) -> LaneKey {
        match self {
            LaneItem::Award(a) => LaneKey::Award(a.terms.city, a.terms.commitment),
            LaneItem::Cancel(c) => LaneKey::Cancel(c.terms.city, c.terms.commitment),
            LaneItem::Stage(StageAction::Sync { c, .. }) => LaneKey::Sync(*c),
            LaneItem::Stage(StageAction::Release { c, bps, .. }) => LaneKey::Release(*c, *bps),
        }
    }

    /// The city the item names itself, when its wire form does (an award or a cancellation). A stage action names none: its city is
    /// its award's, known only after the check.
    pub fn city_hint(&self) -> Option<u32> {
        match self {
            LaneItem::Award(a) => Some(a.terms.city),
            LaneItem::Cancel(c) => Some(c.terms.city),
            LaneItem::Stage(_) => None,
        }
    }

    /// The item's wire size: what it takes of the lane and of a block.
    pub fn wire_len(&self) -> usize {
        match self {
            LaneItem::Award(a) => a.wire_len(),
            LaneItem::Cancel(c) => c.wire_len(),
            LaneItem::Stage(s) => s.wire_len(),
        }
    }
}

/// Why the lane itself (before any check) will not take an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LaneRefusal {
    /// An item with this key is already pending (first seen keeps the slot).
    Pending,
    /// The item alone is bigger than the whole lane.
    TooLarge,
    /// **Story 9.9 (DW-377):** the item's city already holds `LANE_MAX_ITEMS_PER_CITY` items in the lane.
    CityFull,
    /// **Story 8.7d (D-206):** the lane already holds `LANE_MAX_FOUNDATION` Foundation payments.
    FoundationFull,
    /// **Story 10.2 (D-215):** the lane already holds `LANE_MAX_TERM` term-decision items.
    TermFull,
}

#[derive(Clone, Copy, Debug)]
struct Tokens {
    milli: u64,
    last_ms: u64,
}

impl Tokens {
    fn full(burst: u64, now_ms: u64) -> Self {
        Tokens { milli: burst * 1_000, last_ms: now_ms }
    }

    fn refill(&mut self, now_ms: u64, per_sec: u64, burst: u64) {
        let elapsed = now_ms.saturating_sub(self.last_ms);
        self.last_ms = self.last_ms.max(now_ms);
        self.milli = self.milli.saturating_add(elapsed.saturating_mul(per_sec)).min(burst * 1_000);
    }

    fn has_one(&self) -> bool {
        self.milli >= 1_000
    }
}

/// The signature-cost tier of the I-10 answer: global and per-sender token buckets, in checks, for the full check and for the cheap step before it.
#[derive(Debug)]
pub struct CheckBudget {
    global: Tokens,
    /// The node's cheap checks (the Ed25519 half).
    cheap: Tokens,
    senders: HashMap<Vec<u8>, Sender>,
}

#[derive(Clone, Copy, Debug)]
struct Sender {
    own: Tokens,
    /// This sender's cheap checks. Apart from `own`, so an item that passes its cheap step and then finds no full check left is still counted.
    cheap: Tokens,
    /// DW-977: how many more checks this sender may draw from the reserve.
    credit: u64,
}

impl CheckBudget {
    fn new() -> Self {
        CheckBudget { global: Tokens::full(ITEM_GLOBAL_BURST, 0), cheap: Tokens::full(ITEM_CHEAP_GLOBAL_BURST, 0), senders: HashMap::new() }
    }

    /// The record of `sender`, made on first sight (evicting one if the table is full), its quotas refilled to `now_ms`.
    fn track<'a>(senders: &'a mut HashMap<Vec<u8>, Sender>, sender: &[u8], known: bool, now_ms: u64) -> &'a mut Sender {
        if !senders.contains_key(sender) && senders.len() >= MAX_TRACKED_SENDERS {
            if let Some(oldest) = senders.iter().min_by_key(|(_, s)| (s.credit > 0, s.own.last_ms)).map(|(k, _)| k.clone()) {
                senders.remove(&oldest);
            }
        }
        let s = senders.entry(sender.to_vec()).or_insert_with(|| Sender {
            own: Tokens::full(ITEM_SENDER_BURST, now_ms),
            cheap: Tokens::full(ITEM_SENDER_BURST, now_ms),
            credit: if known { ITEM_CREDIT_PER_VALID } else { 0 },
        });
        s.own.refill(now_ms, ITEM_SENDER_REFILL_PER_SEC, ITEM_SENDER_BURST);
        s.cheap.refill(now_ms, ITEM_SENDER_REFILL_PER_SEC, ITEM_SENDER_BURST);
        s
    }

    /// Spends one CHEAP check for `sender`, to look at an item's Ed25519 half; otherwise spends nothing and says no. A sender whose full quota is spent gets
    /// none (there is nothing its item could go on to), and a sender without credit may not take the node's cheap bucket below [`ITEM_CHEAP_RESERVED`].
    /// A credit is not spent here: [`admit`](Self::admit) or [`ed25519_refused`](Self::ed25519_refused) follows.
    pub fn admit_cheap(&mut self, sender: &[u8], known: bool, now_ms: u64) -> bool {
        self.cheap.refill(now_ms, ITEM_CHEAP_GLOBAL_REFILL_PER_SEC, ITEM_CHEAP_GLOBAL_BURST);
        let s = Self::track(&mut self.senders, sender, known, now_ms);
        let from_reserve = self.cheap.milli < (ITEM_CHEAP_RESERVED + 1) * 1_000;
        if !s.own.has_one() || !s.cheap.has_one() || !self.cheap.has_one() || (from_reserve && s.credit == 0) {
            return false;
        }
        s.cheap.milli -= 1_000;
        self.cheap.milli -= 1_000;
        true
    }

    /// The item `sender` was let in for had a wrong Ed25519 half: one check of its own quota and a credit, as a refused item has always cost it, and
    /// nothing of the node's full budget.
    pub fn ed25519_refused(&mut self, sender: &[u8]) {
        if let Some(s) = self.senders.get_mut(sender) {
            s.own.milli = s.own.milli.saturating_sub(1_000);
            s.credit = s.credit.saturating_sub(1);
        }
    }

    /// Spends one check for `sender` if both its bucket and the node's have one; otherwise spends nothing and says no. A sender without credit may not take
    /// the node's bucket below [`ITEM_RESERVED`]. `known`: the sender has shown real use elsewhere (a graduated relayer of payments); it starts with one valid
    /// item's credit when it is first tracked, and never gets it twice while it is.
    pub fn admit(&mut self, sender: &[u8], known: bool, now_ms: u64) -> bool {
        self.global.refill(now_ms, ITEM_GLOBAL_REFILL_PER_SEC, ITEM_GLOBAL_BURST);
        let s = Self::track(&mut self.senders, sender, known, now_ms);
        let from_reserve = self.global.milli < (ITEM_RESERVED + 1) * 1_000;
        if !s.own.has_one() || !self.global.has_one() || (from_reserve && s.credit == 0) {
            return false;
        }
        if from_reserve {
            s.credit -= 1;
        }
        s.own.milli -= 1_000;
        self.global.milli -= 1_000;
        true
    }

    /// Whole checks left in the node's own two buckets, as of the last charge: (full, cheap). For tests and a node's measurements.
    pub fn checks_left(&self) -> (u64, u64) {
        (self.global.milli / 1_000, self.cheap.milli / 1_000)
    }

    /// DW-977: an item `sender` brought passed its check.
    pub fn passed(&mut self, sender: &[u8]) {
        if let Some(s) = self.senders.get_mut(sender) {
            s.credit = s.credit.saturating_add(ITEM_CREDIT_PER_VALID).min(ITEM_CREDIT_MAX);
        }
    }

    /// Senders currently tracked.
    pub fn tracked_senders(&self) -> usize {
        self.senders.len()
    }
}

/// An item as the lane holds it.
#[derive(Clone, Debug)]
pub struct LaneEntry {
    pub item: LaneItem,
    /// The city the item is for: an award's or cancellation's own `city`; for a stage action, its award's, read from the award row
    /// when it was admitted (the wire form names none, and a `C` belongs to one city for ever). The selection needs it because the
    /// block counts stage actions and cancellations together PER CITY (`MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK`).
    pub city: u32,
    /// The height of the tip when it was admitted.
    pub admitted_at: u64,
    bytes: usize,
}

/// The items chosen for one block, in the block's list order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ItemSelection {
    pub awards: Vec<SignedAward>,
    pub stage_actions: Vec<StageAction>,
    pub cancels: Vec<SignedCancel>,
    /// Story 8.7d: the Foundation's payments, in `seq` order. The lane's `select_for_block` leaves this empty (the template chooses
    /// them last, once the ordinary payments are in: `select_foundation`).
    pub foundation_payments: Vec<FoundationPayment>,
    /// Story 10.2: the term decision's items (a seal first, then chunks). Like the Foundation's payments, chosen LAST by the template.
    pub term_items: Vec<TermItem>,
}

impl ItemSelection {
    pub fn is_empty(&self) -> bool {
        self.awards.is_empty() &&
            self.stage_actions.is_empty() &&
            self.cancels.is_empty() &&
            self.foundation_payments.is_empty() &&
            self.term_items.is_empty()
    }

    /// The items' wire bytes (the five counts are not here), Foundation payments and term items included.
    pub fn item_bytes(&self) -> usize {
        self.mechanism3_bytes() + self.foundation_bytes() + self.term_bytes()
    }

    /// The Mechanism 3 items' wire bytes alone (awards, stage actions, cancellations).
    pub fn mechanism3_bytes(&self) -> usize {
        self.awards.iter().map(|a| a.wire_len()).sum::<usize>() +
            self.stage_actions.iter().map(|s| s.wire_len()).sum::<usize>() +
            self.cancels.iter().map(|c| c.wire_len()).sum::<usize>()
    }

    /// The Foundation payments' wire bytes alone.
    pub fn foundation_bytes(&self) -> usize {
        self.foundation_payments.iter().map(|p| p.wire_len()).sum()
    }

    /// The term decision's items' wire bytes alone.
    pub fn term_bytes(&self) -> usize {
        self.term_items.iter().map(|t| t.wire_len()).sum()
    }
}

/// A term item as the lane holds it.
#[derive(Clone, Debug)]
pub struct TermEntry {
    pub item: TermItem,
    /// The height of the tip when it was admitted.
    pub admitted_at: u64,
}

/// What identifies a pending term item: the hash of its wire bytes (the same bytes twice conflict; the same index of another revision does not).
type TermKey = [u8; 32];

fn term_key(item: &TermItem) -> TermKey {
    Sha256::digest(item.to_wire()).into()
}

/// A Foundation payment as the lane holds it.
#[derive(Clone, Debug)]
pub struct FoundationEntry {
    pub payment: FoundationPayment,
    /// The height of the tip when it was admitted.
    pub admitted_at: u64,
}

/// The lane: arrival-ordered, bounded, with conflict keys.
#[derive(Debug)]
pub struct ItemLane {
    /// By arrival sequence, oldest first.
    entries: BTreeMap<u64, LaneEntry>,
    keys: HashMap<LaneKey, u64>,
    bytes: usize,
    next_seq: u64,
    max_bytes: usize,
    max_items: usize,
    max_per_city: usize,
    /// How many entries each city holds (a city with none has no row).
    per_city: HashMap<u32, usize>,
    /// Story 8.7d: the Foundation's pending payments by `seq`, apart from the city items (their own quota, `max_foundation`).
    foundation: BTreeMap<u64, FoundationEntry>,
    max_foundation: usize,
    /// Story 10.2: the pending term-decision items by arrival sequence (their own quota, `max_term`).
    term: BTreeMap<u64, TermEntry>,
    term_keys: HashMap<TermKey, u64>,
    max_term: usize,
    next_term_seq: u64,
    budget: CheckBudget,
}

impl Default for ItemLane {
    fn default() -> Self {
        Self::new()
    }
}

impl ItemLane {
    pub fn new() -> Self {
        Self::with_limits(LANE_MAX_BYTES, LANE_MAX_ITEMS)
    }

    pub fn with_limits(max_bytes: usize, max_items: usize) -> Self {
        ItemLane {
            entries: BTreeMap::new(),
            keys: HashMap::new(),
            bytes: 0,
            next_seq: 0,
            max_bytes,
            max_items,
            max_per_city: LANE_MAX_ITEMS_PER_CITY,
            per_city: HashMap::new(),
            foundation: BTreeMap::new(),
            max_foundation: LANE_MAX_FOUNDATION,
            term: BTreeMap::new(),
            term_keys: HashMap::new(),
            max_term: LANE_MAX_TERM,
            next_term_seq: 0,
            budget: CheckBudget::new(),
        }
    }

    /// A lane with another Foundation quota (tests, and nothing else: production uses `LANE_MAX_FOUNDATION`).
    pub fn with_foundation_quota(mut self, max_foundation: usize) -> Self {
        self.max_foundation = max_foundation;
        self
    }

    /// A lane with another term-item quota (tests, and nothing else: production uses `LANE_MAX_TERM`).
    pub fn with_term_quota(mut self, max_term: usize) -> Self {
        self.max_term = max_term;
        self
    }

    /// A lane with another per-city quota (tests, and nothing else: production uses `LANE_MAX_ITEMS_PER_CITY`).
    pub fn with_city_quota(mut self, max_per_city: usize) -> Self {
        self.max_per_city = max_per_city;
        self
    }

    /// How many items `city` holds in the lane.
    pub fn held_by_city(&self, city: u32) -> usize {
        self.per_city.get(&city).copied().unwrap_or(0)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn contains(&self, key: &LaneKey) -> bool {
        self.keys.contains_key(key)
    }

    pub fn budget(&self) -> &CheckBudget {
        &self.budget
    }

    /// The lane's own refusal, which costs a lookup and spends no budget.
    pub fn would_admit(&self, item: &LaneItem) -> Result<(), LaneRefusal> {
        if self.keys.contains_key(&item.key()) {
            return Err(LaneRefusal::Pending);
        }
        if item.wire_len() > self.max_bytes {
            return Err(LaneRefusal::TooLarge);
        }
        // The quota, as early as the item says its city (a lookup; before any check budget is spent).
        if item.city_hint().is_some_and(|c| self.held_by_city(c) >= self.max_per_city) {
            return Err(LaneRefusal::CityFull);
        }
        Ok(())
    }

    /// Spends one check of `sender`'s budget (and the node's). `false` = over budget; nothing was spent.
    pub fn charge(&mut self, sender: &[u8], known: bool, now_ms: u64) -> bool {
        self.budget.admit(sender, known, now_ms)
    }

    /// Spends one cheap check of `sender`'s and the node's ([`CheckBudget::admit_cheap`]). `false` = over budget; nothing was spent.
    pub fn charge_cheap(&mut self, sender: &[u8], known: bool, now_ms: u64) -> bool {
        self.budget.admit_cheap(sender, known, now_ms)
    }

    /// The item `sender` was let in for had a wrong Ed25519 half ([`CheckBudget::ed25519_refused`]).
    pub fn ed25519_refused(&mut self, sender: &[u8]) {
        self.budget.ed25519_refused(sender);
    }

    /// DW-977: the item `sender` was charged for passed its check.
    pub fn passed(&mut self, sender: &[u8]) {
        self.budget.passed(sender);
    }

    /// Stores `item`, evicting the OLDEST entries until it fits. Returns how many were evicted. **Refuses** (and changes nothing) an
    /// item whose key is already held or that is bigger than the whole lane, so the lane's bounds and its one-entry-per-key rule hold
    /// whatever the caller did before (`would_admit` is the same test, asked earlier to spare the check).
    pub fn insert(&mut self, item: LaneItem, city: u32, admitted_at: u64) -> Result<usize, LaneRefusal> {
        self.would_admit(&item)?;
        // A stage action's city is known only here: refuse it before anything is evicted, so a full city cannot push another's items out.
        if self.held_by_city(city) >= self.max_per_city {
            return Err(LaneRefusal::CityFull);
        }
        let bytes = item.wire_len();
        let mut evicted = 0usize;
        while self.bytes.saturating_add(bytes) > self.max_bytes || self.entries.len() >= self.max_items {
            let Some(oldest) = self.entries.keys().next().copied() else { break };
            self.remove(oldest);
            evicted += 1;
        }
        let seq = self.next_seq;
        self.next_seq += 1;
        self.keys.insert(item.key(), seq);
        self.bytes += bytes;
        *self.per_city.entry(city).or_insert(0) += 1;
        self.entries.insert(seq, LaneEntry { item, city, admitted_at, bytes });
        Ok(evicted)
    }

    fn remove(&mut self, seq: u64) -> Option<LaneEntry> {
        let entry = self.entries.remove(&seq)?;
        self.keys.remove(&entry.item.key());
        self.bytes -= entry.bytes;
        if let Some(n) = self.per_city.get_mut(&entry.city) {
            *n -= 1;
            if *n == 0 {
                self.per_city.remove(&entry.city);
            }
        }
        Some(entry)
    }

    /// Every entry, oldest first, with its sequence (the handle `drop_seq` takes).
    pub fn snapshot(&self) -> Vec<(u64, LaneEntry)> {
        self.entries.iter().map(|(s, e)| (*s, e.clone())).collect()
    }

    pub fn drop_seq(&mut self, seq: u64) -> bool {
        self.remove(seq).is_some()
    }

    // ---- Story 8.7d (D-206): the Foundation's payments, kind 5, in their own quota ------------------------------------------------

    /// The lane's own refusal of a Foundation payment: its `seq` already pending, the payment bigger than any can be, or the quota full.
    /// A lookup that spends no budget.
    pub fn foundation_would_admit(&self, payment: &FoundationPayment) -> Result<(), LaneRefusal> {
        if self.foundation.contains_key(&payment.seq) {
            return Err(LaneRefusal::Pending);
        }
        if payment.wire_size() > MAX_FOUNDATION_WIRE_BYTES {
            return Err(LaneRefusal::TooLarge);
        }
        if self.foundation.len() >= self.max_foundation {
            return Err(LaneRefusal::FoundationFull);
        }
        Ok(())
    }

    /// Stores `payment`. The lane never evicts to make room (a Foundation payment displaces nothing, and nothing displaces it): a
    /// full quota is refused.
    pub fn insert_foundation(&mut self, payment: FoundationPayment, admitted_at: u64) -> Result<(), LaneRefusal> {
        self.foundation_would_admit(&payment)?;
        self.foundation.insert(payment.seq, FoundationEntry { payment, admitted_at });
        Ok(())
    }

    /// The pending Foundation payments in `seq` order (cloned).
    pub fn foundation_payments(&self) -> Vec<FoundationPayment> {
        self.foundation.values().map(|e| e.payment.clone()).collect()
    }

    /// The pending Foundation entries in `seq` order.
    pub fn foundation_snapshot(&self) -> Vec<FoundationEntry> {
        self.foundation.values().cloned().collect()
    }

    /// How many Foundation payments are pending.
    pub fn foundation_len(&self) -> usize {
        self.foundation.len()
    }

    pub fn drop_foundation(&mut self, seq: u64) -> bool {
        self.foundation.remove(&seq).is_some()
    }

    /// The first `max` pending Foundation payments, in `seq` order: what a template offers for the block's LAST list. A selection only:
    /// the template judges it as the apply would.
    pub fn select_foundation(&self, max: usize) -> Vec<FoundationPayment> {
        self.foundation.values().take(max).map(|e| e.payment.clone()).collect()
    }

    // ---- Story 10.2 (D-215): the Foundation's term decision, kinds 6 and 7, in their own quota ----------------------------------------

    /// The lane's own refusal of a term item: the same bytes already pending, an item bigger than any can be, or the quota full. A lookup that
    /// spends no budget.
    pub fn term_would_admit(&self, item: &TermItem) -> Result<(), LaneRefusal> {
        if self.term_keys.contains_key(&term_key(item)) {
            return Err(LaneRefusal::Pending);
        }
        let bound = match item {
            TermItem::Seal(_) => MAX_TERM_WIRE_BYTES,
            TermItem::Chunk(_) => phase1_math::TERM_CHUNK_MAX_BYTES,
            TermItem::Rekey(_) => MAX_TERM_REKEY_WIRE_BYTES,
        };
        if item.wire_len() > bound {
            return Err(LaneRefusal::TooLarge);
        }
        if self.term.len() >= self.max_term {
            return Err(LaneRefusal::TermFull);
        }
        if matches!(item, TermItem::Rekey(_)) && self.term.values().filter(|e| matches!(e.item, TermItem::Rekey(_))).count() >= LANE_MAX_REKEY {
            return Err(LaneRefusal::TermFull);
        }
        Ok(())
    }

    /// Stores `item` at the end of the run. The lane never evicts to make room (a term item displaces nothing, and nothing displaces it): a
    /// full quota is refused.
    pub fn insert_term(&mut self, item: TermItem, admitted_at: u64) -> Result<(), LaneRefusal> {
        self.term_would_admit(&item)?;
        let seq = self.next_term_seq;
        self.next_term_seq += 1;
        self.term_keys.insert(term_key(&item), seq);
        self.term.insert(seq, TermEntry { item, admitted_at });
        Ok(())
    }

    /// The pending term items in arrival order (cloned): the run a new item is judged after.
    pub fn term_items(&self) -> Vec<TermItem> {
        self.term.values().map(|e| e.item.clone()).collect()
    }

    /// The pending term entries with their sequence (the handle `drop_term` takes), oldest first.
    pub fn term_snapshot(&self) -> Vec<(u64, TermEntry)> {
        self.term.iter().map(|(s, e)| (*s, e.clone())).collect()
    }

    pub fn term_len(&self) -> usize {
        self.term.len()
    }

    /// **Story 17.16 (DW-1043): whether a city re-key batch waits ANYWHERE in the term run**, not only in the prefix the next block may carry: a batch
    /// behind a seal and chunks still needs the term items ahead of it to drain, so the template's reserve starts as soon as the batch is queued.
    pub fn holds_rekey(&self) -> bool {
        self.term.values().any(|e| matches!(e.item, TermItem::Rekey(_)))
    }

    pub fn drop_term(&mut self, seq: u64) -> bool {
        match self.term.remove(&seq) {
            Some(e) => {
                self.term_keys.remove(&term_key(&e.item));
                true
            },
            None => false,
        }
    }

    /// **The term items for a block's LAST list**: the longest prefix of the pending run (so each item is valid after the ones before it) that
    /// one block may carry: at most one seal and it first, at most `TERM_CHUNKS_PER_BLOCK` chunks, and at most `budget` wire bytes. A selection
    /// only: the template judges it as the apply would.
    pub fn select_term(&self, budget: usize) -> Vec<TermItem> {
        let (mut out, mut used, mut chunks, mut rekeys) = (Vec::new(), 0usize, 0usize, 0usize);
        for entry in self.term.values() {
            let size = entry.item.wire_len();
            if used.saturating_add(size) > budget {
                break;
            }
            match &entry.item {
                // A second seal, or a seal after a chunk, belongs to a later block: the prefix ends here.
                TermItem::Seal(_) if !out.is_empty() => break,
                // Story 16.24: a seal or chunk after a re-key batch belongs to a later block (the order is seal, chunks, re-keys), and a block takes at most
                // `REKEY_ITEMS_PER_BLOCK` batches and no city twice.
                TermItem::Chunk(_) if rekeys > 0 => break,
                TermItem::Chunk(_) if chunks >= phase1_math::TERM_CHUNKS_PER_BLOCK => break,
                TermItem::Chunk(_) => chunks += 1,
                TermItem::Seal(_) => {},
                TermItem::Rekey(_) if rekeys >= phase1_math::REKEY_ITEMS_PER_BLOCK => break,
                TermItem::Rekey(b) if out.iter().any(|o| matches!(o, TermItem::Rekey(p) if p.entries.iter().any(|e| b.entries.iter().any(|f| f.city == e.city)))) => {
                    break
                },
                TermItem::Rekey(_) => rekeys += 1,
            }
            used += size;
            out.push(entry.item.clone());
        }
        out
    }

    /// Items for a block, in arrival order, whose wire bytes total at most `budget` and which respect the counts the block refuses
    /// past: `MAX_AWARDS_PER_BLOCK`, `MAX_AWARDS_PER_CITY_PER_BLOCK`, and `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK` for a city's stage
    /// actions and cancellations TOGETHER (the block's own rule, `judge_items`). A selection that over-filled a city would be refused
    /// item by item in the template, and a busy city alone could then spend the template's whole item-drop bound.
    /// An item that does not fit is SKIPPED and a later, smaller one may still go in. The result is only a selection: the template
    /// judges it as the apply would and drops what is refused.
    pub fn select_for_block(&self, budget: usize) -> ItemSelection {
        self.select_for_block_where(budget, |_, _| true)
    }

    /// [`select_for_block`](Self::select_for_block) with one more say, for the template (Story 23.7, D-849 item 4): `admit(taken, bytes)`
    /// is asked of every item that fits the byte budget and the block's counts, in arrival order, with how many items the selection holds
    /// already and this item's wire bytes. A refused item is SKIPPED, like one that does not fit, and counts against nothing.
    pub fn select_for_block_where(&self, budget: usize, mut admit: impl FnMut(usize, usize) -> bool) -> ItemSelection {
        let mut out = ItemSelection::default();
        let (mut used, mut taken) = (0usize, 0usize);
        let (mut awards_per_city, mut stage_items_per_city) = (HashMap::<u32, usize>::new(), HashMap::<u32, usize>::new());
        for entry in self.entries.values() {
            if used.saturating_add(entry.bytes) > budget {
                continue;
            }
            let (counts, city, limit) = match &entry.item {
                LaneItem::Award(a) => {
                    if out.awards.len() >= MAX_AWARDS_PER_BLOCK {
                        continue;
                    }
                    (&mut awards_per_city, a.terms.city, MAX_AWARDS_PER_CITY_PER_BLOCK)
                },
                LaneItem::Cancel(_) | LaneItem::Stage(_) => (&mut stage_items_per_city, entry.city, MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK),
            };
            if counts.get(&city).copied().unwrap_or(0) >= limit || !admit(taken, entry.bytes) {
                continue;
            }
            *counts.entry(city).or_insert(0) += 1;
            match &entry.item {
                LaneItem::Award(a) => out.awards.push(a.clone()),
                LaneItem::Cancel(c) => out.cancels.push(c.clone()),
                LaneItem::Stage(s) => out.stage_actions.push(*s),
            }
            used += entry.bytes;
            taken += 1;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use phase1_math::AwardTerms;

    use super::*;

    fn award(c: u8, city: u32) -> LaneItem {
        LaneItem::Award(SignedAward {
            terms: AwardTerms {
                code: [0; 32],
                city,
                total: 1,
                schedule: vec![10_000],
                commitment: [c; 32],
                expiry_epoch: 1,
            },
            signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
        })
    }

    fn release(c: u8, bps: u16) -> LaneItem {
        LaneItem::Stage(StageAction::Release { c: [c; 32], k_i: [0; 32], bps })
    }

    #[test]
    fn a_city_at_its_quota_is_refused_before_anything_is_evicted_and_a_removal_gives_the_room_back() {
        let mut lane = ItemLane::new().with_city_quota(2);
        assert_eq!(lane.insert(award(1, 7), 7, 0), Ok(0));
        assert_eq!(lane.insert(award(2, 7), 7, 0), Ok(0));
        assert_eq!(lane.would_admit(&award(3, 7)), Err(LaneRefusal::CityFull), "an award names its city, so the lookup refuses it early");
        // A stage action names no city: the quota is enforced at the insert, once the check has found it.
        assert_eq!(lane.would_admit(&release(9, 100)), Ok(()));
        assert_eq!(lane.insert(release(9, 100), 7, 0), Err(LaneRefusal::CityFull));
        assert_eq!(lane.insert(award(4, 8), 8, 0), Ok(0), "another city is unaffected");
        assert_eq!((lane.len(), lane.held_by_city(7), lane.held_by_city(8)), (3, 2, 1));
        let first = lane.snapshot()[0].0;
        assert!(lane.drop_seq(first));
        assert_eq!(lane.held_by_city(7), 1);
        assert_eq!(lane.insert(award(3, 7), 7, 1), Ok(0));
    }

    #[test]
    fn story_23_7_a_refused_item_is_skipped_counts_against_nothing_and_the_walk_goes_on() {
        let mut lane = ItemLane::new();
        for c in 1..=3 {
            assert_eq!(lane.insert(award(c, 7), 7, 0), Ok(0));
        }
        assert_eq!(lane.insert(release(9, 100), 7, 0), Ok(0));
        // Room for two awards and the release exactly, and the city's own limit is two awards a block.
        assert_eq!(MAX_AWARDS_PER_CITY_PER_BLOCK, 2, "the premise");
        let budget = 2 * award(1, 7).wire_len() + release(9, 100).wire_len();
        let mut asked = Vec::new();
        let sel = lane.select_for_block_where(budget, |taken, _| {
            asked.push(taken);
            asked.len() != 1
        });
        // The first award is refused. Had it used the city's count or the bytes, the third could not go in; had it ended the walk, nothing would.
        assert_eq!((sel.awards.len(), sel.stage_actions.len()), (2, 1));
        assert_eq!(sel.awards.iter().map(|a| a.terms.commitment[0]).collect::<Vec<_>>(), [2, 3]);
        assert_eq!(asked, [0, 0, 1, 2], "`taken` counts only what the selection holds");
    }

    #[test]
    fn the_quota_is_an_eighth_of_the_lane_and_covers_a_real_cities_need_of_a_block() {
        assert_eq!(LANE_MAX_ITEMS_PER_CITY, 64);
        assert!(LANE_MAX_ITEMS_PER_CITY >= MAX_AWARDS_PER_CITY_PER_BLOCK + MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK);
    }

    #[test]
    fn keys_separate_awards_cancels_syncs_and_releases_and_a_release_by_bps() {
        assert_ne!(award(1, 0).key(), release(1, 100).key());
        assert_ne!(release(1, 100).key(), release(1, 200).key());
        assert_eq!(release(1, 100).key(), release(1, 100).key());
        let mut lane = ItemLane::new();
        lane.insert(award(1, 0), 0, 0).unwrap();
        assert_eq!(lane.would_admit(&award(1, 0)), Err(LaneRefusal::Pending), "one pending award per (city, C)");
        // Story 17.12 (DR-5): the same `C` bytes under ANOTHER city is another award, so a squat cannot keep the genuine one out of the lane.
        assert_eq!(lane.would_admit(&award(1, 3)), Ok(()));
        assert_ne!(award(1, 0).key(), award(1, 3).key());
        assert_eq!(lane.would_admit(&release(1, 100)), Ok(()));
    }

    #[test]
    fn a_full_lane_evicts_the_oldest_first_and_stays_within_its_bytes_and_count() {
        let one = award(0, 0).wire_len();
        let mut lane = ItemLane::with_limits(one * 3, 100);
        for c in 1..=3u8 {
            assert_eq!(lane.insert(award(c, 0), 0, 0), Ok(0));
        }
        assert_eq!(lane.insert(award(4, 0), 0, 1), Ok(1), "the fourth displaces exactly the first");
        assert!(!lane.contains(&award(1, 0).key()) && lane.contains(&award(2, 0).key()) && lane.contains(&award(4, 0).key()));
        assert_eq!((lane.len(), lane.bytes()), (3, one * 3));
        let mut by_count = ItemLane::with_limits(1_000_000, 2);
        for c in 1..=5u8 {
            by_count.insert(award(c, 0), 0, 0).unwrap();
        }
        assert_eq!(by_count.len(), 2);
        assert!(by_count.contains(&award(5, 0).key()) && by_count.contains(&award(4, 0).key()));
    }

    #[test]
    fn an_item_bigger_than_the_whole_lane_is_refused_before_any_budget_is_spent() {
        let lane = ItemLane::with_limits(10, 10);
        assert_eq!(lane.would_admit(&award(1, 0)), Err(LaneRefusal::TooLarge));
    }

    #[test]
    fn selection_keeps_arrival_order_within_the_byte_budget_and_the_per_city_counts() {
        let mut lane = ItemLane::new();
        for c in 1..=6u8 {
            lane.insert(award(c, 7), 7, 0).unwrap();
        }
        let sel = lane.select_for_block(usize::MAX);
        assert_eq!(sel.awards.len(), MAX_AWARDS_PER_CITY_PER_BLOCK, "MAX_AWARDS_PER_CITY_PER_BLOCK awards for one city (2 since Story 1.25, 4 at 120 s), the rest wait");
        assert_eq!(
            sel.awards.iter().map(|a| a.terms.commitment[0]).collect::<Vec<_>>(),
            (1..=MAX_AWARDS_PER_CITY_PER_BLOCK as u8).collect::<Vec<_>>(),
            "oldest first"
        );
        let one = award(0, 0).wire_len();
        assert_eq!(lane.select_for_block(one * 2).awards.len(), 2, "within the byte budget");
        assert!(lane.select_for_block(one - 1).is_empty());
    }

    #[test]
    fn the_check_budget_is_per_sender_and_global_and_refills() {
        let mut b = CheckBudget::new();
        let t0 = 1_000_000;
        let granted = (0..1_000).filter(|_| b.admit(b"a", false, t0)).count() as u64;
        assert_eq!(granted, ITEM_SENDER_BURST, "one sender gets its burst and no more");
        assert!(b.admit(b"b", false, t0), "another sender is not starved by the first");
        assert!(!b.admit(b"a", false, t0));
        assert!(b.admit(b"a", false, t0 + 1_000), "a second later the sender has refilled");
        // The global bucket caps the whole node however many senders ask.
        let mut g = CheckBudget::new();
        let total = (0..10_000u32).filter(|i| g.admit(&i.to_be_bytes(), false, t0)).count() as u64;
        assert_eq!(total, ITEM_GLOBAL_BURST - ITEM_RESERVED, "10,000 strangers get at most the unreserved half of the burst between them (DW-977)");
        assert!(g.tracked_senders() <= MAX_TRACKED_SENDERS);
        // And with the reserve drawn too, by senders that have all earned it, never one check more than the burst.
        let known = (0..10_000u32).filter(|i| g.admit(&(20_000 + i).to_be_bytes(), true, t0)).count() as u64;
        assert_eq!(total + known, ITEM_GLOBAL_BURST, "the reserve is part of the node's budget, not on top of it");
    }

    /// DW-977: credit is earned by valid items and spent by checks, so a sender that turns to junk loses the reserve, and one refresh of a known peer's first
    /// credit is not a second one.
    #[test]
    fn dw_977_credit_is_four_checks_for_each_valid_item_and_no_more() {
        let t0 = 1_000_000;
        let drained = || {
            let mut b = CheckBudget::new();
            assert_eq!((0..10_000u32).filter(|i| b.admit(&i.to_be_bytes(), false, t0)).count() as u64, ITEM_GLOBAL_BURST - ITEM_RESERVED);
            b
        };
        let draws = |b: &mut CheckBudget, known| (0..100).filter(|_| b.admit(b"peer", known, t0)).count() as u64;
        assert_eq!(draws(&mut drained(), false), 0, "a stranger");
        let mut b = drained();
        assert_eq!(draws(&mut b, true), ITEM_CREDIT_PER_VALID, "a known peer");
        assert_eq!(draws(&mut b, true), 0, "and not again while it is tracked");
        b.passed(b"peer");
        assert_eq!(draws(&mut b, false), ITEM_CREDIT_PER_VALID, "one valid item");
        for _ in 0..1_000 {
            b.passed(b"peer");
        }
        assert_eq!(draws(&mut b, false), ITEM_SENDER_BURST - 2 * ITEM_CREDIT_PER_VALID, "a store of credit never lifts the sender's own quota");
        b.passed(b"nobody");
        assert_eq!(b.tracked_senders(), MAX_TRACKED_SENDERS, "credit tracks nobody new");
    }

    /// However many senders ask, the cheap step runs no more than its buckets hold, and senders without credit cannot take the half kept from them. It never
    /// touches the full checks' budget.
    #[test]
    fn a_flood_cannot_take_more_than_the_cheap_step_allows_or_the_part_kept_for_senders_with_credit() {
        let t0 = 1_000_000;
        let mut b = CheckBudget::new();
        let mut flood = |b: &mut CheckBudget, from: u32, known, now| {
            (from..from + 10_000).filter(|i| b.admit_cheap(&i.to_be_bytes(), known, now)).count() as u64
        };
        let strangers = ITEM_CHEAP_GLOBAL_BURST - ITEM_CHEAP_RESERVED;
        assert_eq!(flood(&mut b, 0, false, t0), strangers);
        assert!(b.admit_cheap(b"earned", true, t0), "a sender with credit is let in when strangers have taken all they can");
        assert_eq!(flood(&mut b, 20_000, true, t0), ITEM_CHEAP_RESERVED - 1, "never one more than the burst, whoever asks");
        assert_eq!(flood(&mut b, 40_000, false, t0 + 1_000), 0, "a second's refill goes to the part kept back first");
        assert_eq!(flood(&mut b, 60_000, true, t0 + 1_000), ITEM_CHEAP_GLOBAL_REFILL_PER_SEC);
        assert!(b.tracked_senders() <= MAX_TRACKED_SENDERS);
        assert_eq!(b.checks_left(), (ITEM_GLOBAL_BURST, 0), "the full checks' budget is untouched");
    }

    /// One sender's cheap checks are its own quota, whether they come to a wrong Ed25519 half (which also costs the quota and a credit) or find no full
    /// check left.
    #[test]
    fn a_senders_cheap_checks_are_bounded_by_its_own_quota_and_a_wrong_half_costs_it() {
        let t0 = 1_000_000;
        let mut b = CheckBudget::new();
        assert_eq!((0..100).filter(|_| b.admit_cheap(b"a", false, t0)).count() as u64, ITEM_SENDER_BURST, "looked at, never charged further");
        let mut b = CheckBudget::new();
        let mut looked = 0;
        while b.admit_cheap(b"a", true, t0) {
            b.ed25519_refused(b"a");
            looked += 1;
        }
        assert_eq!(looked, ITEM_SENDER_BURST);
        assert!(!b.admit(b"a", false, t0), "its full quota is spent with it");
        assert_eq!(b.senders[b"a".as_slice()].credit, 0, "and its credit");
        assert_eq!(b.checks_left().0, ITEM_GLOBAL_BURST, "nothing of the node's full budget");
    }

    fn cancel(c: u8, city: u32) -> LaneItem {
        LaneItem::Cancel(SignedCancel {
            terms: phase1_math::CancelTerms { code: [0; 32], city, commitment: [c; 32] },
            signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
        })
    }

    #[test]
    fn the_largest_legal_items_fit_the_wire_bound() {
        let widest = SignedAward {
            terms: AwardTerms {
                code: [0; 32],
                city: 0,
                total: 1,
                schedule: vec![1; phase1_math::MAX_CHECKPOINTS],
                commitment: [1; 32],
                expiry_epoch: 1,
            },
            signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
        };
        let sync = StageAction::Sync { c: [0; 32], k1_public: [0; 32], payee: [0; 32], signature: [0; 64] };
        let release = StageAction::Release { c: [0; 32], k_i: [0; 32], bps: 1 };
        for (what, len) in [
            ("an award with MAX_CHECKPOINTS checkpoints", widest.wire_len()),
            ("a sync", sync.wire_len()),
            ("a release", release.wire_len()),
            ("a cancel", cancel(1, 0).wire_len()),
        ] {
            assert!(len <= MAX_ITEM_WIRE_BYTES, "{what} is {len} bytes, over {MAX_ITEM_WIRE_BYTES}");
        }
    }

    #[test]
    fn insert_refuses_rather_than_exceed_the_bounds_or_overwrite_a_key() {
        let one = award(0, 0).wire_len();
        let mut lane = ItemLane::with_limits(one, 10);
        assert_eq!(lane.insert(award(1, 0), 0, 0), Ok(0));
        assert_eq!(lane.insert(award(1, 0), 5, 0), Err(LaneRefusal::Pending), "a held key is never overwritten");
        let mut tiny = ItemLane::with_limits(one - 1, 10);
        assert_eq!(tiny.insert(award(1, 0), 0, 0), Err(LaneRefusal::TooLarge), "an item bigger than the lane is never stored");
        assert_eq!((tiny.len(), tiny.bytes(), lane.len(), lane.bytes()), (0, 0, 1, one));
    }

    #[test]
    fn selection_caps_awards_per_block_and_a_citys_stage_actions_and_cancels_together() {
        // Story 23.3 (D-844): a hybrid award is 8,009 B, so the real lane (131,072 B) holds 16 of them and its BYTE cap, not the per-block cap, would bind.
        // A lane sized for the item count alone shows the per-block cap, which is what this test is about.
        let roomy = || ItemLane::with_limits(LANE_MAX_ITEMS * award(0, 0).wire_len(), LANE_MAX_ITEMS);
        let mut lane = roomy();
        // 70 awards for 70 different cities: only the per-block cap binds.
        for n in 0..70u8 {
            lane.insert(award(n + 1, u32::from(n)), u32::from(n), 0).unwrap();
        }
        assert_eq!(lane.select_for_block(usize::MAX).awards.len(), MAX_AWARDS_PER_BLOCK);
        // City 3: 5 cancellations and 30 releases, each release on its OWN C (a busy city paying many tasks). The block counts
        // them TOGETHER per city, so the selection stops at 8 for city 3, oldest first, whatever the number of distinct C.
        let mut lane = roomy();
        for n in 0..5u8 {
            lane.insert(cancel(n + 1, 3), 3, 0).unwrap();
        }
        for n in 0..30u8 {
            lane.insert(release(100 + n, 2500), 3, 0).unwrap();
        }
        // City 4's one release is not crowded out by city 3.
        lane.insert(release(200, 2500), 4, 0).unwrap();
        let sel = lane.select_for_block(usize::MAX);
        assert_eq!(sel.cancels.len(), 5, "the older cancellations all go");
        assert_eq!(sel.cancels.len() + sel.stage_actions.len(), MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK + 1, "8 for city 3, 1 for city 4");
        assert!(sel.stage_actions.contains(&StageAction::Release { c: [200; 32], k_i: [0; 32], bps: 2500 }));
        assert!(sel.stage_actions.contains(&StageAction::Release { c: [102; 32], k_i: [0; 32], bps: 2500 }), "city 3's 8th goes");
        assert!(!sel.stage_actions.contains(&StageAction::Release { c: [103; 32], k_i: [0; 32], bps: 2500 }), "city 3's 9th waits");
    }

    fn term_seal(removals: usize, reason_len: usize) -> TermItem {
        use crate::chain_storage::foundation::term::{TermDecisionSeal, TermRemoval};
        TermItem::Seal(TermDecisionSeal {
            boundary_epoch: 300,
            revision: 1,
            chunk_count: 1,
            merkle_root: [1; 32],
            total: 1,
            removals: (0..removals as u32).map(|city| TermRemoval { city, reason_code: 0, reason_text: vec![b'x'; reason_len] }).collect(),
            signatures: vec![(0, [2; phase1_math::HYBRID_SIGNATURE_BYTES])],
        })
    }

    fn term_chunk(index: u32, entries: u32) -> TermItem {
        use crate::chain_storage::foundation::term::{TermDecisionChunk, TermEntry};
        TermItem::Chunk(TermDecisionChunk {
            boundary_epoch: 300,
            index,
            entries: (0..entries).map(|city| TermEntry::Rate { city, amount: 1 }).collect(),
            merkle_path: Vec::new(),
        })
    }

    /// Story 10.2: the lane's own refusals of a term item, reached directly (the lane judges no rule, only its bounds): a seal over `TERM_SEAL_MAX_BYTES`
    /// and a chunk over `TERM_CHUNK_MAX_BYTES` are `TooLarge`, exactly at the bound is not, the same bytes twice are `Pending`, a full quota is `TermFull`.
    #[test]
    fn a_term_item_over_its_own_wire_bound_is_too_large_and_the_quota_and_conflict_are_the_lanes() {
        let bound_seal = phase1_math::TERM_SEAL_MAX_BYTES;
        // Story 23.3 (D-846): the seal's bound is 24,576 B (8,192 B before), so it takes 100 removals of 256 B reasons to pass it.
        let big_seal = term_seal(100, 256);
        assert!(big_seal.wire_len() > bound_seal, "{} bytes", big_seal.wire_len());
        assert_eq!(ItemLane::new().term_would_admit(&big_seal), Err(LaneRefusal::TooLarge));
        let big_chunk = term_chunk(0, 320);
        assert!(big_chunk.wire_len() > phase1_math::TERM_CHUNK_MAX_BYTES, "{} bytes", big_chunk.wire_len());
        assert_eq!(ItemLane::new().term_would_admit(&big_chunk), Err(LaneRefusal::TooLarge));
        // A chunk between the two bounds is still too large for a CHUNK (the seal's bound is not the chunk's).
        let mid = term_chunk(0, 5 * 64);
        assert!(mid.wire_len() > phase1_math::TERM_CHUNK_MAX_BYTES && mid.wire_len() <= bound_seal);
        assert_eq!(ItemLane::new().term_would_admit(&mid), Err(LaneRefusal::TooLarge));
        let ok = term_chunk(0, 100);
        assert_eq!(ItemLane::new().term_would_admit(&ok), Ok(()));
        let mut lane = ItemLane::new().with_term_quota(1);
        lane.insert_term(ok.clone(), 0).unwrap();
        assert_eq!(lane.term_would_admit(&ok), Err(LaneRefusal::Pending));
        assert_eq!(lane.term_would_admit(&term_chunk(1, 100)), Err(LaneRefusal::TermFull));
        assert_eq!(lane.insert_term(big_chunk, 0), Err(LaneRefusal::TooLarge));
        assert_eq!(lane.term_len(), 1);
    }

    /// Story 10.2: `select_term` takes the longest PREFIX of the run one block may carry: it stops at a second seal, at a seal after a chunk, at the
    /// third chunk, and at the first item the byte budget cannot hold (a later, smaller one does not jump the queue).
    #[test]
    fn select_term_cuts_the_run_at_a_prefix_a_block_may_carry() {
        let run = |items: &[TermItem]| {
            let mut lane = ItemLane::new();
            for i in items {
                lane.insert_term(i.clone(), 0).unwrap();
            }
            lane
        };
        let (s1, mut s2) = (term_seal(0, 1), term_seal(0, 1));
        if let TermItem::Seal(s) = &mut s2 {
            s.revision = 2;
        }
        let c = |i| term_chunk(i, 3);
        // A seal and two chunks; the third chunk waits.
        let lane = run(&[s1.clone(), c(0), c(1), c(2)]);
        assert_eq!(lane.select_term(usize::MAX), vec![s1.clone(), c(0), c(1)]);
        assert_eq!(phase1_math::TERM_CHUNKS_PER_BLOCK, 2);
        // Chunks alone: two, then stop.
        assert_eq!(run(&[c(0), c(1), c(2)]).select_term(usize::MAX), vec![c(0), c(1)]);
        // A second seal ends the prefix, even with room: it is the next block's.
        assert_eq!(run(&[s1.clone(), s2.clone(), c(0)]).select_term(usize::MAX), vec![s1.clone()]);
        // A seal after a chunk ends the prefix (the seal comes first in a block).
        assert_eq!(run(&[c(0), s1.clone()]).select_term(usize::MAX), vec![c(0)]);
        // The byte budget: exactly the first two fit; the third would not, and a smaller item after it does not jump the queue.
        let two = s1.wire_len() + c(0).wire_len();
        assert_eq!(run(&[s1.clone(), c(0), c(1)]).select_term(two), vec![s1.clone(), c(0)]);
        assert_eq!(run(&[s1.clone(), term_chunk(0, 200), term_chunk(1, 1)]).select_term(s1.wire_len() + 100), vec![s1.clone()]);
        assert!(run(&[s1.clone()]).select_term(s1.wire_len() - 1).is_empty());
        assert_eq!(ItemLane::new().select_term(usize::MAX), Vec::new());
    }

    /// A city re-key batch of `n` entries starting at city `first` (a lane test: nothing here is signed, the lane judges only its bounds).
    fn term_rekey(first: u32, n: u32) -> TermItem {
        use crate::chain_storage::foundation::rekey::{CityRekeyBatch, RekeyEntry};
        TermItem::Rekey(CityRekeyBatch {
            not_after_epoch: 5,
            reason_code: 1,
            reason_text: b"lost".to_vec(),
            entries: (first..first + n).map(|city| RekeyEntry { city, new_key: [3; 64], revision: 1 }).collect(),
            foundation_signatures: vec![(0, [1; phase1_math::HYBRID_SIGNATURE_BYTES])],
            founder_signatures: vec![(0, [2; phase1_math::HYBRID_SIGNATURE_BYTES])],
        })
    }

    /// ⭐ Story 16.24: a re-key batch rides the term quota under its own byte bound (`REKEY_ITEM_MAX_BYTES`), and `select_term` keeps the order seal, chunks,
    /// re-keys, at most `REKEY_ITEMS_PER_BLOCK` batches, and no city in two batches of one block.
    #[test]
    fn story_16_24_a_re_key_batch_rides_the_term_quota_and_the_template_keeps_its_order_and_limits() {
        assert_eq!(MAX_TERM_REKEY_WIRE_BYTES, phase1_math::REKEY_ITEM_MAX_BYTES);
        let full = term_rekey(0, phase1_math::REKEY_BATCH_MAX_ENTRIES as u32);
        assert!(full.wire_len() <= MAX_TERM_REKEY_WIRE_BYTES, "a full batch is admissible: {} bytes", full.wire_len());
        assert_eq!(ItemLane::new().term_would_admit(&full), Ok(()));
        // Story 23.3 (D-846): the bound is 32,768 B and an entry 72 B, so a batch past it holds more than 455 entries.
        let too_big = term_rekey(0, phase1_math::REKEY_BATCH_MAX_ENTRIES as u32 + 400);
        assert!(too_big.wire_len() > MAX_TERM_REKEY_WIRE_BYTES);
        assert_eq!(ItemLane::new().term_would_admit(&too_big), Err(LaneRefusal::TooLarge));
        let run = |items: &[TermItem]| {
            let mut lane = ItemLane::new();
            for i in items {
                lane.insert_term(i.clone(), 0).unwrap();
            }
            lane
        };
        let (seal, c0, c1) = (term_seal(0, 1), term_chunk(0, 3), term_chunk(1, 3));
        let (r0, r1, r2, r3, r4) = (term_rekey(0, 2), term_rekey(10, 2), term_rekey(20, 2), term_rekey(30, 2), term_rekey(40, 2));
        // The order: seal, chunks, re-keys, all in one block.
        assert_eq!(run(&[seal.clone(), c0.clone(), c1.clone(), r0.clone()]).select_term(usize::MAX), vec![seal.clone(), c0.clone(), c1.clone(), r0.clone()]);
        // A chunk after a re-key is the next block's.
        assert_eq!(run(&[r0.clone(), c0.clone()]).select_term(usize::MAX), vec![r0.clone()]);
        // At most `REKEY_ITEMS_PER_BLOCK` batches: the fifth waits.
        assert_eq!(phase1_math::REKEY_ITEMS_PER_BLOCK, 4);
        assert_eq!(run(&[r0.clone(), r1.clone(), r2.clone(), r3.clone(), r4]).select_term(usize::MAX), vec![r0.clone(), r1, r2, r3]);
        // A city named by two batches goes to two blocks (the second batch ends the prefix).
        let overlapping = term_rekey(1, 2);
        assert_eq!(run(&[r0.clone(), overlapping]).select_term(usize::MAX), vec![r0]);
        // The byte budget cuts the prefix before a batch that does not fit.
        assert_eq!(run(&[full.clone()]).select_term(full.wire_len() - 1), Vec::new());
    }

    /// Story 17.16: the template's re-key reserve starts as soon as a batch is queued, also behind a seal and chunks that fill a block's run, and ends
    /// when the batch leaves.
    #[test]
    fn story_17_16_a_re_key_batch_behind_a_term_upload_still_starts_the_reserve() {
        let mut lane = ItemLane::new();
        for item in [term_seal(0, 1), term_chunk(0, 3), term_chunk(1, 3), term_chunk(2, 3)] {
            lane.insert_term(item, 0).unwrap();
        }
        assert!(!lane.holds_rekey(), "an upload alone starts no reserve");
        let batch = term_rekey(0, 2);
        lane.insert_term(batch.clone(), 0).unwrap();
        assert!(!lane.select_term(usize::MAX).contains(&batch), "the batch is not in the next block's run");
        assert!(lane.holds_rekey(), "and the reserve is on: the run ahead of it drains first");
        let seq = lane.term_snapshot().last().unwrap().0;
        assert!(lane.drop_term(seq));
        assert!(!lane.holds_rekey());
    }

    /// ⭐ Jean's J2: the lane holds at most `LANE_MAX_REKEY` (8) re-key batches; the ninth is `TermFull`, a seal or chunk still fits beside them, and a
    /// batch the drain removed frees a slot.
    #[test]
    fn story_16_24_the_lane_holds_at_most_eight_pending_re_key_batches() {
        assert_eq!(LANE_MAX_REKEY, 8);
        let mut lane = ItemLane::new();
        for i in 0..LANE_MAX_REKEY as u32 {
            lane.insert_term(term_rekey(i * 10, 2), 0).unwrap();
        }
        assert_eq!(lane.insert_term(term_rekey(1000, 2), 0), Err(LaneRefusal::TermFull));
        assert_eq!(lane.term_would_admit(&term_rekey(1000, 2)), Err(LaneRefusal::TermFull));
        assert_eq!(lane.insert_term(term_seal(0, 1), 0), Ok(()), "a seal rides beside a full re-key queue");
        assert_eq!(lane.insert_term(term_chunk(0, 3), 0), Ok(()));
        let first = lane.term_snapshot().into_iter().find(|(_, e)| matches!(e.item, TermItem::Rekey(_))).unwrap().0;
        assert!(lane.drop_term(first));
        assert_eq!(lane.insert_term(term_rekey(1000, 2), 0), Ok(()), "a drained batch frees its slot");
    }

    #[test]
    fn an_item_that_does_not_fit_is_skipped_and_a_later_smaller_one_still_goes_in() {
        let mut lane = ItemLane::new();
        lane.insert(cancel(2, 1), 1, 0).unwrap(); // 132 B, oldest
        lane.insert(award(1, 0), 0, 0).unwrap(); // 155 B: does not fit after the cancel
        lane.insert(release(3, 7), 0, 0).unwrap(); // 67 B: fits again
        let (cancel_len, award_len, release_len) = (cancel(0, 0).wire_len(), award(0, 0).wire_len(), release(0, 0).wire_len());
        let budget = cancel_len + release_len + 1;
        assert!(award_len > release_len && cancel_len + award_len > budget);
        let sel = lane.select_for_block(budget);
        assert!(sel.awards.is_empty(), "the award does not fit and is skipped");
        assert_eq!((sel.cancels.len(), sel.stage_actions.len()), (1, 1), "the later, smaller release still goes in");
        assert_eq!(sel.item_bytes(), cancel_len + release_len);
        assert_eq!(lane.len(), 3, "selecting removes nothing");
    }

    // ---- Story 16.36 (D-823): B2 and B2b, each with its honest control in the same function ------------------------------------------------------

    /// B2. The attacker is every other tracked sender (`MAX_TRACKED_SENDERS - 1` of them, so the honest sender is never evicted), each hammering at line
    /// rate, each within its own bucket, the whole lot draining the global one. The honest sender offers one valid item a second. Bound (derived): the
    /// honest sender, far under `ITEM_SENDER_REFILL_PER_SEC`, is admitted at every offer, because the global bucket refills one check every
    /// `1000 / ITEM_GLOBAL_REFILL_PER_SEC` ms and the honest sender's offers are a second apart. DW-977: the attackers, going first each millisecond, take every
    /// token down to `ITEM_RESERVED` and none below it; the honest sender, whose items pass, draws from the reserve. Its FIRST item came before the flood (a
    /// peer that has brought nothing valid yet still competes with the strangers: the last assertion says so, so that nobody reads more into this).
    #[test]
    fn story_16_36_b2_many_senders_within_their_own_quotas_cannot_starve_an_honest_sender() {
        const _: () = assert!(ITEM_SENDER_REFILL_PER_SEC < ITEM_GLOBAL_REFILL_PER_SEC && (MAX_TRACKED_SENDERS as u64 - 1) * ITEM_SENDER_REFILL_PER_SEC > ITEM_GLOBAL_REFILL_PER_SEC);
        let secs = 20u64;
        let start = 1_000_000u64;
        let honest = b"honest-sender".to_vec();
        // Control: no attacker.
        let mut b = CheckBudget::new();
        let ok = (0..secs).filter(|s| b.admit(&honest, false, start + s * 1_000)).count() as u64;
        assert_eq!(ok, secs, "control: with no attacker every honest offer is admitted");
        // Attacked.
        let mut b = CheckBudget::new();
        let attackers: Vec<Vec<u8>> = (0..MAX_TRACKED_SENDERS as u32 - 1).map(|i| i.to_be_bytes().to_vec()).collect();
        assert!(b.admit(&honest, false, start));
        b.passed(&honest);
        let (mut ok, mut offered, mut taken) = (0u64, 0u64, 0u64);
        for t in 0..secs * 1_000 {
            let now = start + t;
            for a in &attackers {
                if b.admit(a, false, now) {
                    taken += 1;
                }
            }
            if t % 1_000 == 999 {
                offered += 1;
                if b.admit(&honest, false, now) {
                    b.passed(&honest);
                    ok += 1;
                }
            }
        }
        println!("16.36 B2: attackers took {taken} checks in {secs} s; the honest sender was admitted {ok} of {offered}");
        assert_eq!(ok, offered, "the honest sender was admitted {ok} of {offered} offers while {} senders drained the global bucket", attackers.len());
        assert!(taken + ok < ITEM_GLOBAL_BURST + secs * ITEM_GLOBAL_REFILL_PER_SEC, "and the node spent no more than its budget");
        assert!(!b.admit(b"a peer not heard from before", false, start + secs * 1_000 - 1), "the limit that is left: a stranger's first item under this flood");
    }

    /// B2b. One city's key holder fills its quota (`LANE_MAX_ITEMS_PER_CITY`) and keeps offering. Bound: every other city's valid item is admitted at once
    /// and none is evicted, and the attacker's own held items stay exactly at the quota (a refusal evicts nothing, `CityFull`). Control: the honest city on an
    /// empty lane.
    #[test]
    fn story_16_36_b2b_one_city_filling_its_quota_never_evicts_or_blocks_another_citys_item() {
        const _: () = assert!(LANE_MAX_ITEMS_PER_CITY <= 200, "the test's commitment bytes must stay distinct");
        // Story 23.3 (D-844): at about 8 KB an award the real lane's byte cap evicts before the quota can bind; a lane sized for its item count shows the quota.
        let roomy = || ItemLane::with_limits(LANE_MAX_ITEMS * award(0, 0).wire_len(), LANE_MAX_ITEMS);
        let mut lane = roomy();
        assert_eq!(lane.insert(award(250, 8), 8, 0), Ok(0), "control: the honest city's item on an empty lane");
        let mut lane = roomy();
        for c in 0..LANE_MAX_ITEMS_PER_CITY as u8 {
            assert_eq!(lane.insert(award(c, 7), 7, 0), Ok(0));
        }
        assert_eq!(lane.held_by_city(7), LANE_MAX_ITEMS_PER_CITY);
        for c in LANE_MAX_ITEMS_PER_CITY as u8..=u8::MAX {
            assert_eq!(lane.insert(award(c, 7), 7, 1), Err(LaneRefusal::CityFull), "the attacker's item {c}");
            assert_eq!(lane.insert(release(c, 100), 7, 1), Err(LaneRefusal::CityFull), "a stage action naming the attacker's city");
        }
        let before = lane.len();
        for n in 0..10u8 {
            assert_eq!(lane.insert(award(200 + n, 100 + u32::from(n)), 100 + u32::from(n), 2), Ok(0), "honest city {n}: admitted, nothing evicted");
        }
        assert_eq!(lane.len(), before + 10);
        assert_eq!(lane.held_by_city(7), LANE_MAX_ITEMS_PER_CITY, "the attacker keeps its quota and not one slot more");
    }

    /// Story 23.3 (D-844, DW-1577): at about 8 KB an award the real lane's byte cap (`LANE_MAX_BYTES`, 131,072 B) holds sixteen, not 512; the seventeenth evicts the oldest.
    /// The bound a re-judging pass pays for is therefore this byte cap, the lane's own, and no longer the item count.
    #[test]
    fn story_23_3_the_real_lane_holds_sixteen_hybrid_awards_and_the_byte_cap_evicts_the_oldest() {
        let one = award(0, 0).wire_len();
        assert_eq!(one, 8_011, "8,009 B with no checkpoint, 2 B a checkpoint");
        assert_eq!(LANE_MAX_BYTES / one, 16);
        let mut lane = ItemLane::new();
        for c in 0..16u8 {
            assert_eq!(lane.insert(award(c, 7 + u32::from(c)), 7 + u32::from(c), 0), Ok(0), "award {c}");
        }
        assert_eq!(lane.insert(award(100, 99), 99, 1), Ok(1), "the seventeenth evicts the oldest");
        assert_eq!((lane.len(), lane.bytes()), (16, 16 * one));
    }
}
