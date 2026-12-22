// Copyright 2026. The AggoraCoin Project
//
// Story 16.5 (category 05, DW-830): constants that depend on each other are tested together, and the state is differentially tested against the model.
//
// **DW-830 was a limit derived from a constant that moved under it.** D-142 cut the median floor from 300,000 B to 27,230 B; the Mechanism 3 budget is a
// percentage of the median, so it fell to 1,361 B, under every term chunk and seal, and nothing failed until a suite run by luck. D-146 added the flat floor
// (`M3_BLOCK_FLOOR_BYTES`). Story 1.25 (the 60 s constants) will move the block target, the epoch and the per-block figures: THIS FILE MUST STAY GREEN
// AFTER IT, and a red here after 1.25 means a figure was re-derived wrongly or a pin needs its relation re-derived, which is the point.
//
// Part 1 (T2): the largest LEGAL item of each kind, judged through the state at the floor median, at the crossover and at the ceiling (a synthetic window).
// Part 2 (T4, T5): the randomised differential of the chain state against `phase1_math`. See `differential` below.
//
// ⛔ Tests only. Every limit is read from `phase1_math` / the node; the pins live in `reference/phase1-math/tests/constants_coupling.rs` (ONE table).
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 story_16_5_
use crate::chain_storage::authority_sig::test_keys::TestKey;
use phase1_math::{
    m3_block_budget, m3_block_budget_ceiling, BLOCK_CEILING_BYTES, FOUNDATION_MAX_PAYMENTS_PER_BLOCK, M3_BLOCK_FLOOR_BYTES, MAX_AWARDS_PER_BLOCK,
    MAX_AWARDS_PER_CITY_PER_BLOCK, MAX_CHECKPOINTS, MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK, MEDIAN_FLOOR_BYTES, REMOVAL_REASON_MAX_BYTES,
    TERM_CHUNKS_PER_BLOCK, TERM_CHUNK_MAX_BYTES, TERM_SEAL_MAX_BYTES,
};
use serde::Serialize;

use super::{super::foundation_payment::{install, keys}, *};
use crate::{
    blocks::agc_block::{WireItem, EMPTY_LISTS_WIRE_BYTES},
    chain_storage::{
        block_width::BlockWidthWindows,
        foundation::{
            term::{TermDecisionChunk, TermDecisionSeal, TermEntry, TermItem, TermRemoval, MAX_PATH_LEN, RATE_ENTRY_WIRE},
            FoundationPayment, FOUNDATION_PURPOSE_MAX_BYTES, FOUNDATION_SIGNATURE_WIRE_BYTES, MAX_FOUNDATION_SIGNATURES, MAX_SIGNERS,
        },
        kv::{KvStore, MemKvStore},
    },
};

// ================================================================================================================================
// Part 1: the largest legal item, through the state
// ================================================================================================================================

/// `bincode` layout of `block_width::Entry` (private there): the raw width and the clamped long-term weight, both `u128`. Seeding a store with it is
/// how a test gets a median the pushes cannot reach (the long window clamps growth to 1.7 x per window).
#[derive(Serialize)]
struct WidthEntry {
    raw: u128,
    long_term: u128,
}

/// A window whose short and long medians are BOTH `median` (every entry of the long window is `median`). The tip is one long window high so no floor prefill remains.
pub(super) fn synthetic_widths(median: u128) -> BlockWidthWindows {
    let mut store = MemKvStore::new();
    let bytes = bincode::serialize(&WidthEntry { raw: median, long_term: median }).unwrap();
    for h in 1..=phase1_math::LONG_WINDOW_BLOCKS {
        store.put(&h.to_be_bytes(), &bytes).unwrap();
    }
    store.put(&[0xFF], &phase1_math::LONG_WINDOW_BLOCKS.to_be_bytes()).unwrap();
    let w = BlockWidthWindows::from_store(Box::new(store)).unwrap();
    assert_eq!(w.effective_median().unwrap(), median, "the synthetic window's effective median");
    w
}

fn is_budget(e: &AgcStateError) -> bool {
    matches!(e, AgcStateError::Item { kind: "items", reason, .. } if reason.contains("M3_BLOCK_SHARE"))
}

fn body_with(awards: Vec<crate::chain_storage::awards::SignedAward>, foundation: Vec<FoundationPayment>, term: Vec<TermItem>) -> AgcBlockBody {
    AgcBlockBody { coinbase: Some(CoinbaseOutput::new(small(1), tag(1)).unwrap()), awards, foundation_payments: foundation, term_items: term, ..Default::default() }
}

/// Judges `body` on `s`; every body here carries junk signatures, so the only question is WHICH refusal.
fn judge(s: &mut AgcChainState<ModelCheck>, body: &AgcBlockBody) -> AgcStateError {
    s.preview_body(body, 1_000).expect_err("a body of junk signatures never passes judging")
}

fn junk_award(city: u32, i: u32, schedule_len: usize) -> crate::chain_storage::awards::SignedAward {
    use crate::chain_storage::awards::SignedAward;
    SignedAward {
        terms: phase1_math::AwardTerms {
            code: [0x0C; 32],
            city,
            total: COIN_UNITS,
            schedule: (1..=schedule_len as u16).collect(),
            commitment: [i as u8 | 1; 32],
            expiry_epoch: 6,
        },
        signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES],
    }
}
const COIN_UNITS: u128 = phase1_math::COIN;

/// A Foundation payment of exactly `wire` bytes, UNSIGNED (wire = 100 + purpose): the filler of a test of the byte budget. Legal in SHAPE (purpose at most
/// `FOUNDATION_PURPOSE_MAX_BYTES`). (Story 23.4: a signature is 7,924 B, so signatures can no longer fill an arbitrary remainder.)
fn payment_of_wire(wire: usize, seq: u64) -> FoundationPayment {
    let fixed = <FoundationPayment as WireItem>::MIN_WIRE;
    assert!(wire >= fixed);
    let purpose = wire - fixed;
    assert!(purpose <= FOUNDATION_PURPOSE_MAX_BYTES, "wire {wire}");
    payment_with(0, purpose, seq, wire)
}

/// A Foundation payment of `sigs` junk signatures and a purpose of `purpose` bytes, NOT held to `MAX_FOUNDATION_SIGNATURES`: the byte budget is judged before any
/// shape rule, so a test of the budget's own arithmetic can name a signature count the item cap would refuse (`wire` is what the caller expects it to weigh).
fn payment_with(sigs: usize, purpose: usize, seq: u64, wire: usize) -> FoundationPayment {
    let p = FoundationPayment {
        seq,
        amount: phase1_math::COIN as u64,
        pk: small(5_000 + seq),
        tag_field: tag(seq),
        purpose: vec![b'x'; purpose],
        fee: 0,
        expiry_height: 10_000,
        signatures: (0..sigs as u32).map(|i| (i, [0u8; phase1_math::HYBRID_SIGNATURE_BYTES])).collect(),
    };
    assert_eq!(p.wire_size(), wire);
    p
}

/// Items whose list encodings sum to EXACTLY `total` bytes (the five counts are not charged): awards at the largest legal schedule to take the bulk, then unsigned
/// Foundation payments to absorb the remainder to the byte. The budget check precedes every other check, so the count limits do not matter to it.
fn items_summing_to(total: usize) -> (Vec<crate::chain_storage::awards::SignedAward>, Vec<FoundationPayment>) {
    let award_wire = <crate::chain_storage::awards::SignedAward as WireItem>::MIN_WIRE + 2 * MAX_CHECKPOINTS;
    let fixed = <FoundationPayment as WireItem>::MIN_WIRE;
    let max_wire = fixed + FOUNDATION_PURPOSE_MAX_BYTES;
    // The awards take the bulk and leave between `max_wire` and `max_wire + award_wire` for the payments, which split it evenly.
    let n = if total > max_wire { (total - max_wire) / award_wire } else { 0 };
    let awards: Vec<_> = (0..n as u32).map(|i| junk_award(i / MAX_AWARDS_PER_CITY_PER_BLOCK as u32, i, MAX_CHECKPOINTS)).collect();
    let rest = total - n * award_wire;
    assert!(rest >= fixed, "remainder {rest}");
    let k = rest.div_ceil(max_wire);
    let payments: Vec<_> = (0..k).map(|i| payment_of_wire(rest / k + usize::from(i < rest % k), i as u64)).collect();
    assert_eq!(payments.iter().map(FoundationPayment::wire_size).sum::<usize>(), rest, "the remainder is absorbed to the byte");
    (awards, payments)
}

fn encoded_items(body: &AgcBlockBody) -> usize {
    body.awards_encoded_len() + body.stage_actions_encoded_len() + body.cancels_encoded_len() + body.foundation_encoded_len() + body.term_encoded_len() - EMPTY_LISTS_WIRE_BYTES
}

/// A state at height 0 whose windows have the given effective median (`None`: the genesis prefill, the floor median).
fn state_at_median(median: Option<u128>) -> AgcChainState<ModelCheck> {
    let mut s = started(ModelCheck::default());
    if let Some(m) = median {
        s.widths = synthetic_widths(m);
        assert_eq!(s.widths().unwrap().effective_median().unwrap(), m);
    }
    s
}

/// ⭐ **Story 1.25 (P4): the node-side figures that move with the block target are pinned by LITERAL here**, so the mutation check
/// (`node/scripts/constants_coupling_mutants.py`, stage 2 runs `story_16_5_`) sees a one-unit move of any of them. The relations are the 60 s target's
/// (`docs/mechanisms.md` section 2): the rewind depth is one day of blocks, the root window is the short median window, the coinbase maturity and the
/// first-release wait of mainnet are the rewind depth.
#[test]
fn story_16_5_the_node_side_window_depth_and_target_are_pinned_by_literal() {
    use tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME;
    assert_eq!(AGC_TARGET_BLOCK_TIME, 60);
    assert_eq!(MAX_REWIND_DEPTH, 1_440);
    assert_eq!(crate::chain_storage::roots::ROOT_WINDOW_LEN, 200);
    assert_eq!(MAX_REWIND_DEPTH * AGC_TARGET_BLOCK_TIME, 86_400, "one day of blocks");
    assert_eq!(crate::chain_storage::roots::ROOT_WINDOW_LEN, phase1_math::SHORT_WINDOW_BLOCKS, "the root window is the short median window");
    assert_eq!(ConsensusConstants::agc_coinbase_maturity(Network::MainNet), MAX_REWIND_DEPTH);
    assert_eq!(ConsensusConstants::agc_first_release_depth(Network::MainNet), MAX_REWIND_DEPTH);
}

/// ⭐ **The byte budget is exact at every median: at the floor, at both sides of the share's crossover and at the ceiling.** For each, items totalling exactly the
/// budget are NOT refused as `items`; one byte more IS. The budget read is the function the state calls (`m3_block_budget`), against the median the state holds.
#[test]
fn story_16_5_the_mechanism_3_byte_budget_is_exact_at_the_floor_the_crossover_and_the_ceiling() {
    let k = keys(1);
    let _g = install(&k, 1);
    let cases: [(&str, Option<u128>, u128); 5] = [
        ("the floor median (the genesis prefill)", None, M3_BLOCK_FLOOR_BYTES),
        // Story 23.3 (D-846): the floor is 32,768 B, so the share (5 %) governs from a median of 655,360 B (it was 16,384 B and 327,680 B).
        ("one under the share's crossover", Some(655_359), M3_BLOCK_FLOOR_BYTES),
        ("the share's crossover", Some(655_360), M3_BLOCK_FLOOR_BYTES),
        ("one over the crossover (the share governs)", Some(655_400), 32_770),
        ("the block ceiling", Some(BLOCK_CEILING_BYTES), m3_block_budget_ceiling()),
    ];
    for (what, median, want) in cases {
        let mut s = state_at_median(median);
        let m = s.widths().unwrap().effective_median().unwrap();
        assert_eq!(m3_block_budget(m), want, "{what}: the budget at median {m}");
        let budget = want as usize;
        let (awards, payments) = items_summing_to(budget);
        let body = body_with(awards, payments, Vec::new());
        assert_eq!(encoded_items(&body), budget, "{what}: the items total exactly the budget");
        let e = judge(&mut s, &body);
        assert!(!is_budget(&e), "{what}: exactly the budget ({budget} B) must NOT be refused as `items`: {e:?}");
        let (awards, payments) = items_summing_to(budget + 1);
        let body = body_with(awards, payments, Vec::new());
        assert_eq!(encoded_items(&body), budget + 1);
        let e = judge(&mut s, &body);
        assert!(is_budget(&e), "{what}: one byte over ({} B) IS refused as `items`: {e:?}", budget + 1);
    }
    // The ceiling's budget is what the relay's pre-decode limit derives from: 5 % of 2^25 (Story 1.25; 3,355,443 at the old 2^26).
    assert_eq!(m3_block_budget_ceiling(), 1_677_721);
    assert_eq!(m3_block_budget_ceiling(), BLOCK_CEILING_BYTES * phase1_math::M3_BLOCK_SHARE_PERCENT / 100, "the figure above is the share of the ceiling");
}

/// A term seal of EXACTLY `TERM_SEAL_MAX_BYTES`: removals with reasons of `REMOVAL_REASON_MAX_BYTES`, one signature (the form a 1-of-1 Foundation signs).
fn seal_of_max_size() -> TermDecisionSeal {
    let mut removals = Vec::new();
    let mut seal = TermDecisionSeal {
        boundary_epoch: phase1_math::DECISION_TERM_EPOCHS,
        revision: 1,
        chunk_count: 1,
        merkle_root: [0; 32],
        total: 0,
        removals: Vec::new(),
        signatures: vec![(0, [0u8; phase1_math::HYBRID_SIGNATURE_BYTES])],
    };
    let mut city = 100u32;
    while seal.wire_len() + (8 + REMOVAL_REASON_MAX_BYTES) <= TERM_SEAL_MAX_BYTES {
        removals.push(TermRemoval { city, reason_code: 1, reason_text: vec![b'a'; REMOVAL_REASON_MAX_BYTES] });
        seal.removals = removals.clone();
        city += 1;
    }
    // One more removal with a shorter reason takes up the remainder to the byte.
    let room = TERM_SEAL_MAX_BYTES - seal.wire_len();
    assert!(room >= 8 + 1, "room {room}");
    removals.push(TermRemoval { city, reason_code: 1, reason_text: vec![b'a'; room - 8] });
    seal.removals = removals;
    assert_eq!(seal.wire_len(), TERM_SEAL_MAX_BYTES, "a seal of exactly the bound");
    seal
}

/// The LARGEST term chunk the wire can form within `TERM_CHUNK_MAX_BYTES`: a Merkle path, rate entries (13 B) and addition entries (78 B since Story 23.3, 46 B before).
/// ⚠️ Story 23.3: 78 = 6 x 13, so the two entry widths share the factor 13 and the bound itself is reachable only when the room left by the path is a multiple of 13; a hash
/// is 32 B, and no path of 0 to `MAX_PATH_LEN` hashes leaves such a room at 4,096 B. The chunk takes the path whose room is closest to a multiple of 13 (largest path on a
/// tie) and fills it: it is within 12 B of the bound, and `chunk_slack` is that difference (a block of the bound's items is smaller by it, never larger).
fn chunk_of_max_size() -> TermDecisionChunk {
    let add_wire = TermEntry::Add { city: 0, zone: 0, amount: 0, key: [0; 64] }.wire_len();
    let fixed_of = |path_len: usize| TermDecisionChunk { boundary_epoch: phase1_math::DECISION_TERM_EPOCHS, index: 0, entries: Vec::new(), merkle_path: vec![[7u8; 32]; path_len] }.wire_len();
    let path_len = (0..=MAX_PATH_LEN).rev().min_by_key(|p| (TERM_CHUNK_MAX_BYTES - fixed_of(*p)) % RATE_ENTRY_WIRE).unwrap();
    let room = TERM_CHUNK_MAX_BYTES - fixed_of(path_len);
    let fill = room - room % RATE_ENTRY_WIRE;
    let b = 3.min(fill / add_wire);
    let a = (fill - b * add_wire) / RATE_ENTRY_WIRE;
    let roster = phase1_math::CITY_COUNT as u32;
    let mut entries: Vec<TermEntry> = (0..a as u32).map(|city| TermEntry::Rate { city, amount: 1 + u64::from(city) }).collect();
    for i in 0..b as u32 {
        let key = TestKey::from_bytes(&[i as u8 + 1; 32]).verifying_key().to_bytes();
        entries.push(TermEntry::Add { city: roster + i, zone: 0, amount: 1, key });
    }
    let c = TermDecisionChunk { boundary_epoch: phase1_math::DECISION_TERM_EPOCHS, index: 0, entries, merkle_path: vec![[7u8; 32]; path_len] };
    assert!(c.wire_len() <= TERM_CHUNK_MAX_BYTES && TERM_CHUNK_MAX_BYTES - c.wire_len() < RATE_ENTRY_WIRE, "a chunk within one rate entry of the bound: {} B", c.wire_len());
    c
}

/// How many bytes short of `TERM_CHUNK_MAX_BYTES` the largest formable chunk is (0 to 12: see `chunk_of_max_size`).
fn chunk_slack() -> usize {
    TERM_CHUNK_MAX_BYTES - chunk_of_max_size().wire_len()
}

/// ⭐ **A whole term decision rides the floor budget and nothing else does with it.** A maximal seal, a maximal chunk, and a maximal seal with two maximal chunks
/// (24,576 + 2 x 4,096 = 32,768 B since Story 23.3, D-846) are each carried by the budget at the floor median; they are refused later by their OWN rules (a removal outside its window, no seal for a
/// chunk), never as `items`. One byte more is `items`. The same block is admitted at the crossover and at the ceiling.
#[test]
fn story_16_5_a_maximal_seal_and_two_maximal_chunks_fit_the_floor_budget_to_the_byte() {
    let k = keys(1);
    let _g = install(&k, 1);
    let seal = seal_of_max_size();
    let chunk = chunk_of_max_size();
    let chunk2 = TermDecisionChunk { index: 1, ..chunk.clone() };
    assert_eq!(TERM_SEAL_MAX_BYTES + TERM_CHUNKS_PER_BLOCK * TERM_CHUNK_MAX_BYTES, M3_BLOCK_FLOOR_BYTES as usize, "the whole decision IS the floor budget (deliberate)");
    for (what, median) in [("floor", None), ("crossover", Some(327_680u128)), ("ceiling", Some(BLOCK_CEILING_BYTES))] {
        let mut s = state_at_median(median);
        for (name, items) in [
            ("a maximal seal alone", vec![TermItem::Seal(seal.clone())]),
            ("a maximal chunk alone", vec![TermItem::Chunk(chunk.clone())]),
            ("a maximal seal and two maximal chunks", vec![TermItem::Seal(seal.clone()), TermItem::Chunk(chunk.clone()), TermItem::Chunk(chunk2.clone())]),
        ] {
            let body = body_with(Vec::new(), Vec::new(), items);
            let e = judge(&mut s, &body);
            assert!(!is_budget(&e), "{what}, {name}: must be carried by the budget, refused (if at all) by its own rule: {e:?}");
            assert!(matches!(e, AgcStateError::Foundation(FoundationStoreError::Term(_))), "{what}, {name}: refused by a TERM rule, got {e:?}");
        }
    }
    // Floor only: the full decision plus ONE more byte (a Foundation payment of the smallest wire plus a 1-byte-shorter seal is not needed: any extra item pushes it over).
    let mut s = state_at_median(None);
    let extra = payment_of_wire(<FoundationPayment as WireItem>::MIN_WIRE, 0);
    let body = body_with(Vec::new(), vec![extra.clone()], vec![TermItem::Seal(seal.clone()), TermItem::Chunk(chunk.clone()), TermItem::Chunk(chunk2.clone())]);
    assert_eq!(encoded_items(&body), M3_BLOCK_FLOOR_BYTES as usize - 2 * chunk_slack() + extra.wire_size(), "the decision is the floor budget less the chunks' slack, plus the extra payment");
    assert!(2 * chunk_slack() < extra.wire_size(), "the extra payment is larger than the slack, so the block is over");
    assert!(is_budget(&judge(&mut s, &body)), "a full decision and anything more is over the floor budget");
    // The per-block counts: three maximal chunks are 12,288 B, inside the budget, so the COUNT refuses them (by its own named reason, never as `items`).
    let three = body_with(Vec::new(), Vec::new(), vec![TermItem::Chunk(chunk.clone()), TermItem::Chunk(chunk2.clone()), TermItem::Chunk(TermDecisionChunk { index: 2, ..chunk })]);
    let e = judge(&mut s, &three);
    assert!(matches!(&e, AgcStateError::Foundation(FoundationStoreError::Term(crate::chain_storage::foundation::term::TermError::TooManyChunks { .. }))), "{e:?}");
}

/// ⭐ **The most awards a block may carry at the longest legal schedule (8,041 B each since Story 23.3, D-844; 185 B before) are bounded by the byte budget or by the count,
/// whichever is smaller, at every median; one more is refused by that bound.** `MAX_AWARDS_PER_BLOCK` (32 since Story 1.25, D-816; 64 at 120 s) is no longer reachable at
/// the floor: D-846's floor of 32,768 B is FOUR such awards, and 32 of them are 257,312 B, a budget a median of 5,146,240 B gives. At the ceiling the budget (1,677,721 B) holds
/// 208 and the count binds. The awards name 16 cities (the per-city limit), carry junk signatures, and are refused by the signature, never as `items`.
#[test]
fn story_16_5_the_most_awards_a_block_may_carry_at_the_longest_schedule_fit_every_budget() {
    let k = keys(1);
    let _g = install(&k, 1);
    let award_wire = <crate::chain_storage::awards::SignedAward as WireItem>::MIN_WIRE + 2 * MAX_CHECKPOINTS;
    assert_eq!(award_wire, 8_041, "the largest legal award");
    assert_eq!(M3_BLOCK_FLOOR_BYTES as usize / award_wire, 4, "RELATION D-846: the floor budget is four of the largest awards");
    assert!(MAX_AWARDS_PER_BLOCK * award_wire > M3_BLOCK_FLOOR_BYTES as usize, "RELATION the count of {MAX_AWARDS_PER_BLOCK} is not reachable at the floor budget ({} B vs {})", MAX_AWARDS_PER_BLOCK * award_wire, M3_BLOCK_FLOOR_BYTES);
    assert!(MAX_AWARDS_PER_BLOCK * award_wire <= m3_block_budget_ceiling() as usize, "RELATION the count is reachable at the ceiling budget");
    let mut seen_budget_bind = false;
    let mut seen_count_bind = false;
    for median in [None, Some(655_680u128), Some(BLOCK_CEILING_BYTES)] {
        let mut s = state_at_median(median);
        let budget = m3_block_budget(s.widths().unwrap().effective_median().unwrap()) as usize;
        let fit = (budget / award_wire).min(MAX_AWARDS_PER_BLOCK);
        let make = |n: usize| (0..n as u32).map(|i| junk_award(i / MAX_AWARDS_PER_CITY_PER_BLOCK as u32, i, MAX_CHECKPOINTS)).collect::<Vec<_>>();
        let ok = body_with(make(fit), Vec::new(), Vec::new());
        let e = judge(&mut s, &ok);
        assert!(!is_budget(&e) && matches!(e, AgcStateError::Item { kind: "award", .. }), "{fit} awards (the most the budget {budget} and the count allow): refused by an award's own rule, not the budget or the count: {e:?}");
        assert!(!matches!(&e, AgcStateError::Item { reason, .. } if reason.contains("MAX_AWARDS_PER_BLOCK")), "{e:?}");
        let over = body_with(make(fit + 1), Vec::new(), Vec::new());
        let e = judge(&mut s, &over);
        if fit == MAX_AWARDS_PER_BLOCK {
            seen_count_bind = true;
            assert!(matches!(&e, AgcStateError::Item { kind: "award", reason, .. } if reason.contains("MAX_AWARDS_PER_BLOCK")), "one award more: the count: {e:?}");
        } else {
            seen_budget_bind = true;
            assert!(is_budget(&e), "one award more than the budget {budget} holds: the budget: {e:?}");
        }
    }
    assert!(seen_budget_bind && seen_count_bind, "the floor shows the budget binding and the ceiling the count");
}

/// ⭐ **Cancellations against the floor budget, and the per-city count.** A cancellation is 7,988 B since Story 23.3 (132 B before), so the floor budget (32,768 B) holds
/// FOUR of them and `MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK` (8) is reachable by cancellations only from a budget of 63,904 B; at the ceiling it is the count that refuses
/// the ninth. (The 124/125 byte pin at the floor is `agc_state_the_mechanism_3_byte_budget_is_the_flat_floor_...`, reused, not copied.)
#[test]
fn story_16_5_a_full_per_city_set_of_stage_items_fits_the_floor_budget() {
    use crate::chain_storage::awards::SignedCancel;
    let k = keys(1);
    let _g = install(&k, 1);
    let cancel = |i: u32| SignedCancel { terms: phase1_math::CancelTerms { code: [0x0C; 32], city: 7, commitment: [i as u8 | 1; 32] }, signature: [0; phase1_math::HYBRID_SIGNATURE_BYTES] };
    let make = |n: usize| AgcBlockBody { coinbase: Some(CoinbaseOutput::new(small(1), tag(1)).unwrap()), cancels: (0..n as u32).map(cancel).collect(), ..Default::default() };
    let wire = <SignedCancel as WireItem>::MIN_WIRE;
    assert_eq!(wire, 7_988);
    assert_eq!(M3_BLOCK_FLOOR_BYTES as usize / wire, 4, "RELATION D-846: the floor budget is four cancellations");
    assert!(MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK * wire > M3_BLOCK_FLOOR_BYTES as usize, "RELATION the per-city count is not reachable by cancellations at the floor budget");
    // At the floor: four fit (refused by their own rule, not the budget), five are the budget.
    let mut s = state_at_median(None);
    let e = judge(&mut s, &make(4));
    assert!(!is_budget(&e) && !matches!(&e, AgcStateError::Item { reason, .. } if reason.contains("MAX_STAGE_ITEMS")), "four cancellations at the floor: {e:?}");
    let e = judge(&mut s, &make(5));
    assert!(is_budget(&e), "five cancellations are over the floor budget: {e:?}");
    // At the ceiling the budget is no object: the full per-city set fits, and one more is the per-city count.
    let mut s = state_at_median(Some(BLOCK_CEILING_BYTES));
    let e = judge(&mut s, &make(MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK));
    assert!(!is_budget(&e) && !matches!(&e, AgcStateError::Item { reason, .. } if reason.contains("MAX_STAGE_ITEMS")), "the full per-city set of cancellations: {e:?}");
    let e = judge(&mut s, &make(MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK + 1));
    assert!(matches!(&e, AgcStateError::Item { reason, .. } if reason.contains("MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK")), "one more: the per-city count: {e:?}");
}

/// The Foundation's payments carry a signature set of 7,924 B a signature (Story 23.4; 68 B before). At the floor budget, `FOUNDATION_MAX_PAYMENTS_PER_BLOCK` payments with the longest purpose carry at
/// most this many signatures each (and one more is `items`): the largest council the budget can pay at the floor median. READ, not assumed.
#[test]
fn story_16_5_the_foundations_payments_fit_the_floor_budget_up_to_a_stated_signature_count() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = state_at_median(None);
    let fixed = <FoundationPayment as WireItem>::MIN_WIRE + FOUNDATION_PURPOSE_MAX_BYTES;
    let per_payment = M3_BLOCK_FLOOR_BYTES as usize / FOUNDATION_MAX_PAYMENTS_PER_BLOCK;
    let max_sigs_each = (per_payment - fixed) / FOUNDATION_SIGNATURE_WIRE_BYTES;
    let max_sigs_one = (M3_BLOCK_FLOOR_BYTES as usize - fixed) / FOUNDATION_SIGNATURE_WIRE_BYTES;
    // The figures this story states (they follow from the constants; a change must be read, not just updated).
    assert_eq!((max_sigs_each, max_sigs_one), (4, 4), "RELATION (budget / payments per block - 356) / 7,924 and (budget - 356) / 7,924 (476 with 68 B signatures before Story 23.4)");
    // ⭐ DW-844's relation, as D-846 leaves it: an item carries at most `MAX_FOUNDATION_SIGNATURES`, BELOW both figures, so the budget is never what stops a legal
    // signer set from paying.
    assert!(MAX_FOUNDATION_SIGNATURES <= max_sigs_each && MAX_FOUNDATION_SIGNATURES <= max_sigs_one, "RELATION MAX_FOUNDATION_SIGNATURES ({MAX_FOUNDATION_SIGNATURES}) <= the signatures a block's largest-purpose payments carry ({max_sigs_each})");
    // The budget's own arithmetic, with signature counts above the cap (the budget check precedes the cap, so these are judged by the budget alone).
    let pay = |sigs: usize, seq: u64| payment_with(sigs, FOUNDATION_PURPOSE_MAX_BYTES, seq, fixed + FOUNDATION_SIGNATURE_WIRE_BYTES * sigs);
    for (n, sigs) in [(1usize, max_sigs_one), (FOUNDATION_MAX_PAYMENTS_PER_BLOCK, max_sigs_each)] {
        let ps: Vec<_> = (0..n as u64).map(|i| pay(sigs, i)).collect();
        let e = judge(&mut s, &body_with(Vec::new(), ps, Vec::new()));
        assert!(!is_budget(&e), "{n} payment(s) of {sigs} signatures each fit the floor budget: {e:?}");
        let ps: Vec<_> = (0..n as u64).map(|i| pay(if i == 0 { sigs + 1 } else { sigs }, i)).collect();
        // One more signature on one payment: one pair of figures can be a few bytes under the budget (the remainder), so push each payment up until the sum passes.
        let total: usize = ps.iter().map(|p| p.wire_size()).sum();
        assert!(total > M3_BLOCK_FLOOR_BYTES as usize, "re-derive: {n} payments of {sigs} signatures plus one no longer overshoot the floor budget ({total} B)");
        assert!(is_budget(&judge(&mut s, &body_with(Vec::new(), ps, Vec::new()))), "{n} payments one signature over");
    }
    let over: Vec<_> = (0..FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u64).map(|i| pay(max_sigs_each + 1, i)).collect();
    assert!(is_budget(&judge(&mut s, &body_with(Vec::new(), over, Vec::new()))), "a full block of payments one signature over each is over the floor budget");
}

/// ⛔ **DW-844 (filed by this story): a Foundation payment signed by the LARGEST legal signer set does not fit the floor budget.** `MAX_SIGNERS` is 255 and a payment
/// must carry at least the threshold's signatures, 68 B each: 100 + 256 + 255 x 68 = 17,696 B, over `M3_BLOCK_FLOOR_BYTES` (16,384 B) and so refused as `items` at every
/// median below the share's crossover, FOREVER, whatever the director does: a signer set of more than 235 signers (or a threshold over 235) cannot pay anyone, and the
/// budget was derived from a median, not from this. Constants are the founder's (D-146 precedent): not fixed here. Un-ignore when DW-844 is resolved.
/// ⭐ Un-ignored by Story 1.25 (DW-844 resolved: `MAX_SIGNERS` 255 -> 64), and it now asserts what DW-844 asked: a block's largest legal payments
/// (`FOUNDATION_MAX_PAYMENTS_PER_BLOCK` of them: one since Story 17.16, two before) fit `M3_BLOCK_FLOOR_BYTES`.
#[test]
fn story_16_5_a_foundation_payment_at_the_largest_legal_signer_set_fits_the_floor_budget() {
    let k = keys(1);
    let _g = install(&k, 1);
    let mut s = state_at_median(None);
    let largest = <FoundationPayment as WireItem>::MIN_WIRE + FOUNDATION_PURPOSE_MAX_BYTES + FOUNDATION_SIGNATURE_WIRE_BYTES * MAX_FOUNDATION_SIGNATURES;
    let p = payment_with(MAX_FOUNDATION_SIGNATURES, FOUNDATION_PURPOSE_MAX_BYTES, 0, largest);
    assert!(p.wire_size() as u128 <= M3_BLOCK_FLOOR_BYTES, "the largest legal payment is {} B, the floor budget {M3_BLOCK_FLOOR_BYTES} B", p.wire_size());
    let wire = p.wire_size();
    assert!(!is_budget(&judge(&mut s, &body_with(Vec::new(), vec![p], Vec::new()))));
    assert!(
        phase1_math::FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u128 * wire as u128 <= M3_BLOCK_FLOOR_BYTES,
        "a block's largest legal Foundation payments ({wire} B each) fit the floor budget"
    );
}

/// The coupling the budget has to the rest of a floor block: after the whole Mechanism 3 budget the block still has room for at least one 751 B payment (Story 24.7a).
#[test]
fn story_16_5_a_floor_block_leaves_room_for_a_payment_after_the_whole_budget() {
    let s = state_at_median(None);
    let m = s.widths().unwrap().effective_median().unwrap();
    assert_eq!(m, MEDIAN_FLOOR_BYTES);
    assert!(s.widths().unwrap().max_block_bytes().unwrap() >= m3_block_budget(m) + crate::validation::payment::PAIR_WIRE_LEN as u128, "max_block_bytes - budget >= 751 B at the floor");
}

/// ⭐ **The frames.** A block weighs at most `2M`; the RPC frame (6 MiB) carries a block only up to a median of 3 MiB, and the message frame (8 MiB) is above the RPC frame.
/// What `M` can reach before a block no longer fits one RPC frame is named here as a TRIPWIRE, not a fix: the fix is transport, owned by the relay story (16.16, DW-553).
#[test]
fn story_16_5_a_block_fits_a_frame_up_to_a_stated_median_and_the_relay_limit_fits_the_rpc_frame() {
    use tari_comms::protocol::rpc::RPC_MAX_FRAME_SIZE;
    // `MAX_FRAME_LENGTH` (messaging) is `pub(super)` in tari_comms: pinned here as a literal, its value stated in `node/comms/core/src/protocol/messaging/protocol.rs:106`.
    const MESSAGING_MAX_FRAME_LENGTH: usize = 8 * 1_024 * 1_024;
    assert_eq!(RPC_MAX_FRAME_SIZE, 6 * 1024 * 1024, "RPC_MAX_FRAME_SIZE moved: re-derive the frame tripwire below");
    assert!(RPC_MAX_FRAME_SIZE <= MESSAGING_MAX_FRAME_LENGTH, "RELATION RPC_MAX_FRAME_SIZE <= MAX_FRAME_LENGTH");
    // The largest median whose maximum block (2M) fits one RPC frame.
    const FRAME_SAFE_MEDIAN: u128 = 3 * 1024 * 1024;
    assert!(phase1_math::max_block_bytes(FRAME_SAFE_MEDIAN) as usize <= RPC_MAX_FRAME_SIZE, "a block at the tripwire median fits one RPC frame");
    assert!(phase1_math::max_block_bytes(FRAME_SAFE_MEDIAN + 1) as usize > RPC_MAX_FRAME_SIZE, "one byte of median more and the block no longer does: that median is the tripwire");
    assert!(
        phase1_math::max_block_bytes(BLOCK_CEILING_BYTES) as usize > RPC_MAX_FRAME_SIZE,
        "the ceiling block (64 MiB) is far over one RPC frame: transport must chunk a block above a 3 MiB median (DW-553, Story 16.16)"
    );
    // The relay's pre-decode limit for a block's items is the ceiling budget plus the five counts: it must fit one frame by itself.
    assert!(m3_block_budget_ceiling() as usize + EMPTY_LISTS_WIRE_BYTES <= RPC_MAX_FRAME_SIZE, "the relay's items limit fits the RPC frame");
    // That the relay's announcement limit covers this budget is asserted inside the relay module itself
    // (`relay.rs`, `story_16_5_the_announce_limit_covers_the_items_budget`): naming the relay from here trips
    // Story 2.6c's live-path guard (DW-848).
}

// ================================================================================================================================
// Part 2: the randomised differential of the state against the model (T4, T5)
// ================================================================================================================================
//
// WHAT IS COMPARED. A small `Model` (below) built ONLY from `phase1_math`'s public items (`Treasury`, `Award`, `AwardTerms`, `FoundationState`,
// `next_checkpoint`, `block_reward`, the roster's rates and the frozen permutation, both read from the committed files and not from the node) is driven by the same events as the
// chain state, in the node's order (`mvp_replay.rs` header: boundary settle, payments' credits, awards, stage actions, cancellations, the Foundation's payments, the term
// decision). It models the MONEY rules; signatures, hash chains and proofs are the node's, and the model takes the node's word for a wire size (a fee is
// `FEE_PRICE_PER_BYTE x wire_len`).
//
// WHAT IS EXERCISED. Eight fixed seeds, each a chain of mixed blocks on LocalNet's 10-block epoch: payments with random `(city, owed)`, awards (the cap's exact edge among them),
// first syncs, releases, cancellations, Foundation payments, term decisions, and DELIBERATELY ILLEGAL items (over the cap, a replayed sync, a skipped checkpoint, a stage on a pruned
// award, an overdrawn Foundation payment, a replayed Foundation sequence, a replayed seal revision, a duplicate chunk, a block over the byte budget, a repeated nullifier).
//
// AFTER EVERY BLOCK the tip, `generated_after`, the Foundation's balance, paid count and cumulative issuance, the full row of every city the model touched plus a rotating sample (all
// 28,414 at every epoch boundary and at the end) and every award row agree. AFTER EVERY REFUSED BLOCK the model's verdict was refusal, preview and apply gave the SAME refusal, and the
// state's fingerprint (every row of every table) is the one before it. At seeded points `rewind_to(h)` restores the recorded digest of every table and the model is rewound to match; the chain
// continues on a different branch.

use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
    sync::Arc,
};

use phase1_math::{
    foundation::{cumulative_issuance, FoundationState},
    next_checkpoint, Award, AwardTerms, Treasury, CITY_COUNT, COIN, FEE_PRICE_PER_BYTE, MIN_FOUNDATION_PAYMENT,
};

use crate::{
    blocks::agc_block::{item_fee, signed_sync, StageAction},
    chain_storage::{
        awards::{AwardDigest, CancelDigest, SignedAward, SignedCancel},
        city_counters::CityState,
        city_keys::{ed25519_public_of, CityKeySet, CityKeys},
        foundation::term::build_chunks,
        poseidon2::{from_u64, Field},
    },
};

/// The fixed seeds of the differential.
const SEEDS: std::ops::RangeInclusive<u64> = 1..=8;
/// Blocks per seed (a chain of this many blocks above the genesis, refused attempts not counted): 40 keeps four epoch boundaries (10, 20, 30, 40) and the whole run near a minute
/// (every block's proof of work is a RandomX hash, ~45 ms, and refused blocks are applied too).
const BLOCKS_PER_SEED: usize = 40;
/// Cities that hold throwaway keys (every award, sync and cancel is signed for one of them) and take most of the payments.
pub(super) const CITIES: [u32; 6] = [5, 6, 7, 8, 9, 10];
const BOUNDARY: u32 = phase1_math::DECISION_TERM_EPOCHS;
/// How often a block's table digest is recorded for a later rewind to check (see `Harness::history`).
const DIGEST_EVERY: u64 = 5;

const ROSTER_CSV: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../Resources/city-zone-roster.csv"));
const PERMUTATION_BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../reference/phase1-math/city_permutation.bin"));

/// With `STORY_16_5_TRACE=<file>` set, appends one line of progress to that file (the test's own stderr is captured by the harness).
pub(super) fn trace_line(line: &str) {
    use std::io::Write;
    if let Some(path) = std::env::var_os("STORY_16_5_TRACE") {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "{line}");
        }
    }
}

/// A seeded xorshift64* (no new dependency; the style of `foundation/term/tests.rs`).
struct Rng(u64);
impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n.max(1)
    }
    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }
}

/// Every roster city's genesis rate in base units, from the committed CSV (its last column, whole AGC).
pub(super) fn roster_rates() -> Rc<Vec<u128>> {
    let rates: Vec<u128> = ROSTER_CSV
        .lines()
        .skip(1)
        .filter(|l| !l.is_empty())
        .map(|l| l.rsplit(',').next().unwrap().parse::<u128>().expect("agc_per_year") * COIN)
        .collect();
    assert_eq!(rates.len(), CITY_COUNT);
    Rc::new(rates)
}

/// One award as the model keeps it.
#[derive(Clone)]
pub(super) struct MAward {
    pub(super) city: u32,
    pub(super) award: Award,
    pub(super) schedule: Vec<u16>,
    pub(super) expiry: u32,
    pub(super) synced: bool,
}

/// What the harness asks of the model, in the node's order inside a block.
#[derive(Clone, Debug)]
pub(super) enum Ev {
    Pay { city: u32, owed: u64 },
    Award { c: [u8; 32], city: u32, total: u128, expiry: u32, schedule: Vec<u16>, fee: u128 },
    Sync { c: [u8; 32], city: u32, fee: u128 },
    Release { c: [u8; 32], city: u32, bps: u16, fee: u128 },
    Cancel { c: [u8; 32], city: u32, fee: u128 },
    FPay { seq: u64, amount: u64, fee: u64 },
    /// A term decision's items in one block: `seal` is `Some((revision, fee))` and `chunk` is `Some((revision, fee))`, in that order.
    Term { seal: Option<(u32, u128)>, chunk: Option<(u32, u128)> },
}

/// The model of the chain's money rules. Everything is `Clone` so a height's model is a value (a rewind restores one).
#[derive(Clone)]
pub(super) struct Model {
    pub(super) epoch_blocks: u64,
    pub(super) rates: Rc<Vec<u128>>,
    pub(super) perm: Rc<Vec<u16>>,
    pub(super) found: FoundationState,
    /// The epoch the Foundation has settled through (`None` before the genesis).
    pub(super) settled: Option<u64>,
    pub(super) paid: u64,
    /// The last epoch opened for every city: from epoch 1 on, the first block of an epoch opens it for ALL cities (`open_epoch_all`), epoch 0 is never opened.
    pub(super) marker: u32,
    pub(super) cities: BTreeMap<u32, Treasury>,
    /// Story 17.12: keyed by `(city, C)`, the award's identity.
    pub(super) awards: BTreeMap<(u32, [u8; 32]), MAward>,
    pub(super) generated: u128,
    pub(super) height: u64,
    /// The term decision for the next boundary: the latest sealed revision and whether its one chunk has landed.
    pub(super) term_rev: u32,
    pub(super) term_landed: bool,
    /// The cities already pruned in THIS block: the node prunes a touched city's settled and expired awards once, BEFORE the block's items, so an award an
    /// item settles stays a row until a later block touches the city.
    pub(super) pruned_in_block: BTreeSet<u32>,
}

impl Model {
    pub(super) fn new(epoch_blocks: u64) -> Self {
        let perm = phase1_math::permutation::permutation_from_le_bytes(PERMUTATION_BYTES).expect("the frozen permutation");
        Model {
            epoch_blocks,
            rates: roster_rates(),
            perm: Rc::new(perm),
            found: FoundationState::new(),
            settled: None,
            paid: 0,
            marker: 0,
            cities: BTreeMap::new(),
            awards: BTreeMap::new(),
            generated: 0,
            height: 0,
            term_rev: 0,
            term_landed: false,
            pruned_in_block: BTreeSet::new(),
        }
    }

    /// The award registered under `c` (16.5's own generator never squats, so `c` names one row; 17.8 reads by `(city, c)`).
    pub(super) fn by_c(&self, c: &[u8; 32]) -> Option<&MAward> {
        self.awards.iter().find(|((_, k), _)| k == c).map(|(_, a)| a)
    }

    pub(super) fn epoch(&self, h: u64) -> u32 {
        phase1_math::epoch_at_height_in(h, self.epoch_blocks)
    }

    /// A city's treasury, created at its genesis rate on first use and opened for the current epoch if the boundary has opened it (never before: epoch 0).
    pub(super) fn fetch(&mut self, c: u32) -> Result<&mut Treasury, String> {
        let rate = *self.rates.get(c as usize).ok_or_else(|| format!("city {c} is not on the roster"))?;
        let marker = self.marker;
        let t = self.cities.entry(c).or_insert_with(|| Treasury::new(rate, 0));
        if marker >= 1 && t.cap_epoch != Some(marker) {
            t.open_epoch(marker).map_err(|e| format!("city {c}: {e}"))?;
        }
        Ok(t)
    }

    /// A touched city: opened, then its settled and expired awards pruned (`mechanisms.md` §5 item 10: before the items).
    pub(super) fn touch(&mut self, c: u32, epoch: u32) -> Result<(), String> {
        self.fetch(c)?;
        if !self.pruned_in_block.insert(c) {
            return Ok(());
        }
        let labels: Vec<(u32, [u8; 32])> = self.awards.iter().filter(|(_, a)| a.city == c).map(|(l, _)| *l).collect();
        for l in labels {
            let row = self.awards.get(&l).expect("listed").clone();
            if row.award.settled {
                self.awards.remove(&l);
            } else if epoch > row.expiry {
                let mut a = row.award.clone();
                let t = self.cities.get_mut(&c).expect("fetched");
                t.expire(&mut a, epoch).map_err(|e| format!("city {c}: pruning: {e}"))?;
                self.awards.remove(&l);
            }
        }
        Ok(())
    }

    /// The block's first effect: if `height` opens an epoch the Foundation settles (mint if due, decay, the split over its 300 cities) after every city's epoch opens.
    pub(super) fn begin_block(&mut self, height: u64) -> Result<(), String> {
        let epoch = self.epoch(height);
        self.pruned_in_block.clear();
        if height % self.epoch_blocks == 0 {
            if epoch >= 1 {
                self.marker = epoch;
            }
            let (_, credits) = self.found.settle_epoch(&self.perm, u64::from(epoch));
            self.settled = Some(u64::from(epoch));
            for (c, amount) in credits {
                self.touch(u32::from(c), epoch)?;
                self.fetch(u32::from(c))?.credit_demurrage(amount);
            }
        }
        self.height = height;
        self.generated += phase1_math::block_reward(self.generated);
        Ok(())
    }

    /// Applies one event at the model's current height; on `Err` the model may be partly changed (the caller discards it).
    pub(super) fn apply(&mut self, ev: &Ev) -> Result<(), String> {
        let epoch = self.epoch(self.height);
        match ev {
            Ev::Pay { city, owed } => {
                self.touch(*city, epoch)?;
                self.fetch(*city)?.credit_demurrage(u128::from(*owed));
                Ok(())
            },
            Ev::Award { c, city, total, expiry, schedule, fee } => {
                self.touch(*city, epoch)?;
                let terms = AwardTerms { code: [0; 32], city: *city, total: *total, schedule: schedule.clone(), commitment: *c, expiry_epoch: *expiry };
                terms.validate_shape().map_err(str::to_string)?;
                terms.check_expiry_window(epoch).map_err(str::to_string)?;
                if self.awards.contains_key(&(*city, *c)) {
                    return Err("award: duplicate C".into());
                }
                let mut award = Award::new(*total, *expiry);
                let mut t = self.fetch(*city)?.clone();
                t.claim(&mut award, epoch).map_err(str::to_string)?;
                t.charge_fee(*fee, epoch).map_err(str::to_string)?;
                *self.cities.get_mut(city).expect("fetched") = t;
                self.awards.insert((*city, *c), MAward { city: *city, award, schedule: schedule.clone(), expiry: *expiry, synced: false });
                Ok(())
            },
            Ev::Sync { c, city, fee } => {
                let (city, key) = (*city, (*city, *c));
                self.awards.get(&key).ok_or("sync: no live award")?;
                self.touch(city, epoch)?;
                let row = self.awards.get(&key).ok_or("sync: no live award (pruned)")?.clone();
                if row.award.settled || epoch > row.expiry {
                    return Err("sync: settled or expired".into());
                }
                if row.synced {
                    return Err("sync: already synced".into());
                }
                let mut t = self.fetch(city)?.clone();
                t.charge_fee_uncapped(*fee, epoch).map_err(str::to_string)?;
                *self.cities.get_mut(&city).expect("fetched") = t;
                self.awards.get_mut(&key).expect("present").synced = true;
                Ok(())
            },
            Ev::Release { c, city, bps, fee } => {
                let (city, key) = (*city, (*city, *c));
                self.awards.get(&key).ok_or("release: no live award")?;
                self.touch(city, epoch)?;
                let row = self.awards.get(&key).ok_or("release: no live award (pruned)")?.clone();
                if !row.synced {
                    return Err("release: not synced".into());
                }
                if next_checkpoint(&row.schedule, row.award.progress_bps) != Some(*bps) {
                    return Err("release: not the next checkpoint".into());
                }
                let mut award = row.award.clone();
                let mut t = self.fetch(city)?.clone();
                t.release_tranche_minting(&mut award, *bps, epoch).map_err(str::to_string)?;
                t.charge_fee_uncapped(*fee, epoch).map_err(str::to_string)?;
                *self.cities.get_mut(&city).expect("fetched") = t;
                self.awards.get_mut(&key).expect("present").award = award;
                Ok(())
            },
            Ev::Cancel { c, city, fee } => {
                let (city, key) = (*city, (*city, *c));
                self.awards.get(&key).ok_or("cancel: no live award")?;
                self.touch(city, epoch)?;
                let row = self.awards.get(&key).ok_or("cancel: no live award (pruned)")?.clone();
                if epoch > row.expiry {
                    return Err("cancel: expired".into());
                }
                let mut award = row.award.clone();
                let mut t = self.fetch(city)?.clone();
                t.cancel(&mut award).map_err(str::to_string)?;
                t.charge_fee_uncapped(*fee, epoch).map_err(str::to_string)?;
                *self.cities.get_mut(&city).expect("fetched") = t;
                self.awards.get_mut(&key).expect("present").award = award;
                Ok(())
            },
            Ev::FPay { seq, amount, fee } => {
                if *seq != self.paid {
                    return Err(format!("foundation payment: sequence {seq}, expected {}", self.paid));
                }
                if u128::from(*amount) < MIN_FOUNDATION_PAYMENT {
                    return Err("foundation payment: below the minimum".into());
                }
                let needed = u128::from(*amount) + u128::from(*fee);
                self.found.balance = self.found.balance.checked_sub(needed).ok_or("foundation payment: exceeds the balance")?;
                self.paid += 1;
                Ok(())
            },
            Ev::Term { seal, chunk } => {
                if let Some((rev, fee)) = seal {
                    if !phase1_math::seal_revision_accepted(self.term_rev, *rev) {
                        return Err(format!("term: seal revision {rev} after {}", self.term_rev));
                    }
                    self.found.balance = self.found.balance.checked_sub(*fee).ok_or("term: the fee exceeds the balance")?;
                    self.term_rev = *rev;
                    self.term_landed = false;
                }
                if let Some((rev, fee)) = chunk {
                    if self.term_rev == 0 || *rev != self.term_rev || self.term_landed {
                        return Err("term: no seal for this chunk, or a duplicate".into());
                    }
                    self.found.balance = self.found.balance.checked_sub(*fee).ok_or("term: the fee exceeds the balance")?;
                    self.term_landed = true;
                }
                Ok(())
            },
        }
    }

    /// What the node must hold for city `c` right now (a city never touched is a fresh treasury opened for the current epoch).
    pub(super) fn expected_row(&self, c: u32) -> CityState {
        let mut t = self.cities.get(&c).cloned().unwrap_or_else(|| Treasury::new(self.rates[c as usize], 0));
        if self.marker >= 1 && t.cap_epoch != Some(self.marker) {
            t.open_epoch(self.marker).expect("the model opens a city at the boundary");
        }
        CityState {
            demurrage_in: t.demurrage_in,
            outflow: t.outflow,
            encumbered_total: t.encumbered_total,
            disencumbered_total: t.disencumbered_total,
            epoch_cap: t.epoch_cap,
            claimed_in_epoch: t.claimed_in_epoch,
            cap_epoch: t.cap_epoch,
            minted: t.minted,
            removed_epoch: None,
        }
    }
}

/// The largest total the model accepts for an award from `city` at its current height (the cap, `available` and the fee), by bisection on a clone; 0 if none.
pub(super) fn max_award_total(m: &Model, city: u32, fee: u128) -> u128 {
    let epoch = m.epoch(m.height);
    let mut probe = m.clone();
    if probe.touch(city, epoch).is_err() {
        return 0;
    }
    let t0 = probe.fetch(city).expect("fetched").clone();
    let ok = |total: u128| -> bool {
        let mut t = t0.clone();
        let mut a = Award::new(total, epoch + 1);
        total >= phase1_math::MIN_AWARD_TOTAL && t.claim(&mut a, epoch).is_ok() && t.charge_fee(fee, epoch).is_ok()
    };
    if !ok(phase1_math::MIN_AWARD_TOTAL) {
        return 0;
    }
    let (mut lo, mut hi) = (phase1_math::MIN_AWARD_TOTAL, t0.try_available(epoch).unwrap_or(0).saturating_add(1));
    while lo + 1 < hi {
        let mid = lo + (hi - lo) / 2;
        if ok(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// How many checkpoints the model has released on an award: the next release names `k[releases + 2]` and the schedule's `releases`-th entry.
pub(super) fn releases_made(a: &MAward) -> usize {
    a.schedule.iter().filter(|b| **b <= a.award.progress_bps).count()
}

/// What the harness remembers of an award it created, to build its later items.
struct Meta {
    award: SignedAward,
    /// `k[1..=n+1]` (index 0 unused).
    k: Vec<Field>,
    city: u32,
    schedule: Vec<u16>,
}

/// What a differential run counted (printed per seed; the coverage assertion reads it).
#[derive(Default, Clone, Debug)]
struct Tally {
    blocks: usize,
    pays: usize,
    awards: usize,
    syncs: usize,
    releases: usize,
    cancels: usize,
    fpays: usize,
    terms: usize,
    refused: usize,
    refused_kinds: BTreeSet<&'static str>,
    rollbacks: usize,
    rollbacks_across_boundary: usize,
    full_compares: usize,
}

/// The throwaway signing key of `city` (the repoint rule refuses two cities with one key, so each of `CITIES` has its own).
pub(super) fn key_for(city: u32) -> TestKey {
    let i = CITIES.iter().position(|c| *c == city).expect("a city that holds a throwaway key") as u8;
    TestKey::from_bytes(&[0x16 + i; 32])
}

/// The city key set with `CITIES` repointed to their throwaway keys, built once (each repoint validates a point).
pub(super) fn armed_keys() -> Arc<CityKeySet> {
    use std::sync::OnceLock;
    static S: OnceLock<Arc<CityKeySet>> = OnceLock::new();
    S.get_or_init(|| {
        // One `from_keys` (it validates all 28,414 points, seconds each): the frozen keys with the cities of `CITIES` replaced.
        let mut keys: Vec<phase1_math::CityPublicKey> = CityKeySet::frozen().unwrap().iter().copied().collect();
        for c in CITIES {
            keys[c as usize] = key_for(c).verifying_key().to_bytes();
        }
        let set = CityKeySet::from_keys(keys).expect("distinct, usable keys");
        Arc::new(set)
    })
    .clone()
}

pub(super) fn arm_all(s: &mut AgcChainState<ModelCheck>) {
    s.city_keys = CityKeys::with_set_for_test(armed_keys());
}

pub(super) fn sign_award(t: AwardTerms) -> SignedAward {
    let sig = key_for(t.city).sign(&t.digest(&crate::chain_storage::chain_binding::test_genesis())).to_bytes();
    SignedAward { terms: t, signature: sig }
}

pub(super) fn sign_cancel(award: &SignedAward) -> SignedCancel {
    let t = phase1_math::CancelTerms { code: award.terms.code, city: award.terms.city, commitment: award.terms.commitment };
    SignedCancel { signature: key_for(t.city).sign(&t.digest(&crate::chain_storage::chain_binding::test_genesis())).to_bytes(), terms: t }
}

/// A new signed award with a four-checkpoint hash chain whose seed is `seed`, from `city`.
fn new_award(s: &mut AgcChainState<ModelCheck>, seed: u64, city: u32, total: u128, expiry: u32) -> Meta {
    let code = from_u64(0xC0DE);
    let schedule = vec![2500u16, 5000, 7500, 10_000];
    let n = schedule.len();
    let mut k = vec![[0u8; 32]; n + 2];
    k[n + 1] = from_u64(seed);
    for i in (1..=n).rev() {
        k[i] = s.hasher.progress_link(&code, expiry, city, &crate::chain_storage::chain_binding::test_genesis(), &k[i + 1]).unwrap();
    }
    let c = s.hasher.award_commitment(&code, &ed25519_public_of(&k[1]), expiry, city).unwrap();
    let terms = AwardTerms { code, city, total, schedule: schedule.clone(), commitment: c, expiry_epoch: expiry };
    Meta { award: sign_award(terms), k, city, schedule }
}

/// `(digest of every row)` of the state: what a rewind must restore.
pub(super) fn state_digest(s: &AgcChainState<ModelCheck>) -> (usize, String) {
    digest(&s.snapshot().unwrap())
}

/// One planned block: its body, the events that mirror it for the model, and what the harness meant it to be.
struct Plan {
    body: AgcBlockBody,
    evs: Vec<Ev>,
    /// The model's refusal, if any event was refused (the block is predicted refused).
    model_refusal: Option<String>,
    /// A refusal only the node has a rule for (a byte budget, a repeated nullifier): the block is predicted refused whatever the model says.
    node_only: Option<&'static str>,
    kinds: Vec<&'static str>,
}

struct Harness {
    s: AgcChainState<ModelCheck>,
    model: Model,
    rng: Rng,
    key: Vec<TestKey>,
    /// Per height: the state's digest and the model, the two things a rewind must restore.
    /// The digest is taken at genesis and at every height where `height % DIGEST_EVERY == DIGEST_EVERY - 1` (a digest of all ~28,600 rows is the dearest step of a block): a rewind targets only those.
    history: Vec<(Option<(usize, String)>, Model)>,
    metas: BTreeMap<[u8; 32], Meta>,
    seed_ctr: u64,
    nullifier_ctr: u64,
    tally: Tally,
    seed: u64,
    probed_epoch0: bool,
}

impl Harness {
    fn new(seed: u64, keys: Vec<TestKey>) -> Self {
        let t0 = std::time::Instant::now();
        let trace = |what: &str| trace_line(&format!("seed {seed} setup: {what} at {:?}", t0.elapsed()));
        let mut s = started(ModelCheck::default());
        trace("started");
        arm_all(&mut s);
        trace("armed");
        super::relax_first_release(&mut s);
        let mut model = Model::new(s.blocks_per_epoch());
        model.begin_block(0).unwrap();
        // The genesis settles epoch 0 (mint, decay, the split); it is the model's height 0 and mints no block reward.
        model.generated = 0;
        let mut h = Harness {
            s,
            model,
            rng: Rng::new(seed),
            key: keys,
            history: Vec::new(),
            metas: BTreeMap::new(),
            seed_ctr: seed * 1_000_000,
            nullifier_ctr: seed * 1_000_000,
            tally: Tally::default(),
            seed,
            probed_epoch0: false,
        };
        let d = state_digest(&h.s);
        h.history.push((Some(d), h.model.clone()));
        trace("digest");
        h.compare(true, "genesis");
        trace("compared");
        h
    }

    fn tip(&self) -> u64 {
        self.s.tip_height().unwrap().unwrap()
    }

    /// The state against the model. `full` walks every one of the 28,414 cities (every epoch boundary and the end); otherwise the cities the model touched plus a rotating sample.
    fn compare(&mut self, full: bool, when: &str) {
        let ctx = |what: &str| format!("seed {} height {} ({when}): {what}", self.seed, self.model.height);
        assert_eq!(self.tip(), self.model.height, "{}", ctx("tip height"));
        let rec = self.s.record(self.model.height).unwrap().unwrap();
        assert_eq!(rec.generated_after, self.model.generated, "{}", ctx("generated_after (the block reward's running total)"));
        assert_eq!(self.s.foundation().unwrap().balance().unwrap(), self.model.found.balance, "{}", ctx("the Foundation's balance"));
        assert_eq!(self.s.foundation().unwrap().paid(), self.model.paid, "{}", ctx("the Foundation's paid count"));
        let settled = self.model.settled.expect("settled at genesis");
        assert_eq!(self.s.foundation_cumulative_issuance().unwrap(), Some(cumulative_issuance(settled)), "{}", ctx("the Foundation's cumulative issuance"));
        let mut ids: BTreeSet<u32> = self.model.cities.keys().copied().collect();
        if full {
            ids.extend(0..CITY_COUNT as u32);
            self.tally.full_compares += 1;
        } else {
            let base = (self.model.height as u32 * 37) % (CITY_COUNT as u32 - 64);
            ids.extend(base..base + 64);
            ids.extend(CITIES);
        }
        let mut node_minted: u128 = 0;
        let mut model_minted: u128 = 0;
        for c in ids {
            let (got, want) = (self.s.cities().unwrap().state(c).unwrap(), self.model.expected_row(c));
            assert_eq!(got, want, "{}", ctx(&format!("city {c}'s row")));
            node_minted += got.minted;
            model_minted += want.minted;
        }
        assert_eq!(node_minted, model_minted, "{}", ctx("Sigma minted over the compared cities"));
        if full {
            // The TOTAL SUPPLY: block rewards + what the zone entitlements minted + the Foundation's mint, in full over all cities. No coin is burned (D-13).
            let supply_node = rec.generated_after + node_minted + self.s.foundation_cumulative_issuance().unwrap().unwrap();
            let supply_model = self.model.generated + model_minted + cumulative_issuance(settled);
            assert_eq!(supply_node, supply_model, "{}", ctx("the total supply"));
        }
        for (c, meta) in &self.metas {
            let stored = self.s.awards().unwrap().get_for(meta.city, c).unwrap();
            match (self.model.awards.get(&(meta.city, *c)), stored) {
                (Some(m), Some(n)) => {
                    let (a, b) = (&m.award, &n.award);
                    assert_eq!((a.total, a.progress_bps, a.released, a.expiry_epoch, a.encumbered, a.settled), (b.total, b.progress_bps, b.released, b.expiry_epoch, b.encumbered, b.settled), "{}", ctx(&format!("the award of city {}", meta.city)));
                    assert_eq!(m.synced, n.chain.payee.is_some(), "{}", ctx("the sync flag"));
                },
                (None, None) => {},
                (m, n) => panic!("{}", ctx(&format!("award presence differs: model {} / node {} (city {})", m.is_some(), n.is_some(), meta.city))),
            }
        }
    }

    fn fresh_nullifier(&mut self) -> u64 {
        self.nullifier_ctr += 1;
        self.nullifier_ctr
    }

    /// Builds the next block's plan. Each event is applied to a scratch model as it is chosen (so the generator can aim at the cap's exact edge) and a refusal is recorded.
    fn plan(&mut self) -> Plan {
        let h = self.tip() + 1;
        let epoch = self.model.epoch(h);
        let mut m = self.model.clone();
        m.begin_block(h).unwrap();
        let root = root_now(&self.s);
        self.seed_ctr += 1;
        let cb = CoinbaseOutput::new(small(self.seed_ctr), tag(self.seed_ctr)).expect("canonical pk");
        let mut body = AgcBlockBody { coinbase: Some(cb), ..Default::default() };
        let mut evs: Vec<Ev> = Vec::new();
        let mut kinds: Vec<&'static str> = Vec::new();
        let mut refusal: Option<String> = None;
        let mut node_only: Option<&'static str> = None;
        macro_rules! push_ev {
            ($ev:expr) => {{
                let ev = $ev;
                if refusal.is_none() {
                    if let Err(e) = m.apply(&ev) {
                        refusal = Some(e);
                    }
                }
                evs.push(ev);
            }};
        }

        // 1. Payments (the credits that fund the cities).
        let pays = if self.rng.chance(45) { 1 + self.rng.below(3) as usize } else { 0 };
        for _ in 0..pays {
            let city = if self.rng.chance(80) { CITIES[self.rng.below(CITIES.len() as u64) as usize] } else { self.rng.below(CITY_COUNT as u64) as u32 };
            let owed = 1_000_000_000 + self.rng.below(2_000_000_000_000);
            let n = self.fresh_nullifier();
            body.payments.push(owing(n, root, city, owed));
            push_ev!(Ev::Pay { city, owed });
            kinds.push("payment");
        }

        // 2. Awards (epoch 1 and later: epoch 0 is never opened, so an award there is refused: one probe of that, below).
        if epoch >= 1 && self.rng.chance(40) {
            for _ in 0..1 + self.rng.below(2) {
                let city = CITIES[self.rng.below(CITIES.len() as u64) as usize];
                let expiry = epoch + self.rng.below(3) as u32;
                self.seed_ctr += 1;
                let seed = self.seed_ctr;
                // The fee of an award is one wire size (four checkpoints), known from a throwaway one.
                let fee = item_fee(&new_award(&mut self.s, seed, city, COIN, expiry).award);
                let max = max_award_total(&m, city, fee);
                let total = match self.rng.below(4) {
                    0 if max > 0 => max,                    // exactly the cap
                    1 if max > 0 => max + 1,                // one unit over
                    _ if max > COIN => COIN + u128::from(self.rng.below(u64::try_from(max - COIN).unwrap_or(u64::MAX))),
                    _ => COIN,
                };
                let meta = new_award(&mut self.s, seed, city, total, expiry);
                let c = meta.award.terms.commitment;
                body.awards.push(meta.award.clone());
                push_ev!(Ev::Award { c, city, total, expiry, schedule: meta.schedule.clone(), fee });
                self.metas.entry(c).or_insert(meta);
                kinds.push("award");
            }
        } else if epoch == 0 && h == 3 && !self.probed_epoch0 {
            self.probed_epoch0 = true;
            let seed = self.seed_ctr + 7;
            let meta = new_award(&mut self.s, seed, CITIES[0], COIN, 0);
            let fee = item_fee(&meta.award);
            let c = meta.award.terms.commitment;
            body.awards.push(meta.award.clone());
            push_ev!(Ev::Award { c, city: CITIES[0], total: COIN, expiry: 0, schedule: meta.schedule.clone(), fee });
            self.metas.entry(c).or_insert(meta);
            kinds.push("award at epoch 0 (not opened)");
        }

        // 3. Stage actions: a first sync, and a release of the next checkpoint (never two on one award in a block).
        let mut staged: BTreeSet<[u8; 32]> = BTreeSet::new();
        let live: Vec<[u8; 32]> = m.awards.iter().filter(|(_, a)| !a.award.settled && epoch <= a.expiry).map(|((_, c), _)| *c).collect();
        if !live.is_empty() && self.rng.chance(40) {
            let pick = live[self.rng.below(live.len() as u64) as usize];
            let a = m.by_c(&pick).expect("live").clone();
            if !a.synced && self.metas.contains_key(&pick) && staged.insert(pick) {
                let meta = &self.metas[&pick];
                let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), pick, &meta.k[1], [9; 32]);
                let fee = item_fee(&sync);
                body.stage_actions.push(sync);
                push_ev!(Ev::Sync { c: pick, city: self.metas[&pick].city, fee });
                kinds.push("sync");
            }
        }
        for c in live.iter().filter(|c| m.by_c(c).map_or(false, |a| a.synced) && !staged.contains(*c)).copied().collect::<Vec<_>>() {
            if !self.rng.chance(50) {
                continue;
            }
            let a = m.by_c(&c).expect("live").clone();
            let (meta_k_i, bps) = match (self.metas.get(&c), next_checkpoint(&a.schedule, a.award.progress_bps)) {
                (Some(meta), Some(bps)) => (meta.k[releases_made(&a) + 2], bps),
                _ => continue,
            };
            let action = StageAction::Release { c, k_i: meta_k_i, bps };
            let fee = item_fee(&action);
            staged.insert(c);
            body.stage_actions.push(action);
            push_ev!(Ev::Release { c, city: self.metas[&c].city, bps, fee });
            kinds.push("release");
            if body.stage_actions.len() >= 3 {
                break;
            }
        }

        // 4. A cancellation of a live, unsettled award.
        if self.rng.chance(12) {
            let cand: Vec<[u8; 32]> = m.awards.iter().filter(|((_, c), a)| !a.award.settled && epoch <= a.expiry && !staged.contains(c) && a.award.released == 0).map(|((_, c), _)| *c).collect();
            if !cand.is_empty() {
                let c = cand[self.rng.below(cand.len() as u64) as usize];
                let cancel = sign_cancel(&self.metas[&c].award);
                let fee = item_fee(&cancel);
                body.cancels.push(cancel);
                push_ev!(Ev::Cancel { c, city: self.metas[&c].city, fee });
                kinds.push("cancel");
            }
        }

        // 5. The Foundation's payments (at most FOUNDATION_MAX_PAYMENTS_PER_BLOCK).
        if self.rng.chance(15) {
            for i in 0..1 + self.rng.below(FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u64) {
                let seq = self.model.paid + i;
                let amount = (1 + self.rng.below(5_000)) * COIN as u64;
                let purpose: Vec<u8> = (0..1 + self.rng.below(200)).map(|j| b'a' + (j % 26) as u8).collect();
                let p = foundation_pay(seq, amount, &purpose, &self.key[0]);
                let fee = p.fee;
                body.foundation_payments.push(p);
                push_ev!(Ev::FPay { seq, amount, fee });
                kinds.push("foundation payment");
            }
        }

        // 6. The Foundation's term decision: a fresh seal and its one chunk.
        if self.rng.chance(10) {
            let rev = m.term_rev + 1;
            let delta = 1 + self.rng.below(1_000);
            let (seal, chunks) = term_decision(&self.key[0], rev, delta, self.model.rates[0] as u64);
            let (fs, fc) = (FEE_PRICE_PER_BYTE * seal.wire_len() as u128, FEE_PRICE_PER_BYTE * chunks[0].wire_len() as u128);
            body.term_items = vec![TermItem::Seal(seal), TermItem::Chunk(chunks[0].clone())];
            push_ev!(Ev::Term { seal: Some((rev, fs)), chunk: Some((rev, fc)) });
            kinds.push("term decision");
        }

        // 7. Deliberately illegal items (the block is then predicted refused; the legal items above must roll back with it).
        if self.rng.chance(22) {
            match self.rng.below(10) {
                0 => {
                    // One unit over the cap.
                    let city = CITIES[self.rng.below(CITIES.len() as u64) as usize];
                    let expiry = epoch + 1;
                    self.seed_ctr += 1;
                    let seed = self.seed_ctr;
                    let fee = item_fee(&new_award(&mut self.s, seed, city, COIN, expiry).award);
                    let max = max_award_total(&m, city, fee);
                    if epoch >= 1 && max > 0 {
                        let meta = new_award(&mut self.s, seed, city, max + 1, expiry);
                        let c = meta.award.terms.commitment;
                        body.awards.push(meta.award.clone());
                        push_ev!(Ev::Award { c, city, total: max + 1, expiry, schedule: meta.schedule.clone(), fee });
                        self.metas.entry(c).or_insert(meta);
                        kinds.push("illegal: an award one unit over the cap");
                    }
                },
                1 => {
                    // A replayed first sync.
                    let synced: Vec<[u8; 32]> = m.awards.iter().filter(|((_, c), a)| a.synced && !a.award.settled && epoch <= a.expiry && !staged.contains(c)).map(|((_, c), _)| *c).collect();
                    if let Some(c) = synced.first().copied() {
                        let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &self.metas[&c].k[1], [9; 32]);
                        let fee = item_fee(&sync);
                        body.stage_actions.push(sync);
                        push_ev!(Ev::Sync { c, city: self.metas[&c].city, fee });
                        kinds.push("illegal: a replayed sync");
                    }
                },
                2 => {
                    // A release that skips a checkpoint.
                    let synced: Vec<[u8; 32]> = m.awards.iter().filter(|((_, c), a)| a.synced && !a.award.settled && epoch <= a.expiry && !staged.contains(c) && a.award.progress_bps < 7500).map(|((_, c), _)| *c).collect();
                    if let Some(c) = synced.first().copied() {
                        let meta = &self.metas[&c];
                        let a = m.by_c(&c).expect("synced");
                        let next = next_checkpoint(&a.schedule, a.award.progress_bps).expect("a checkpoint left");
                        let skipped = a.schedule.iter().copied().find(|b| *b > next).expect("a later checkpoint");
                        let action = StageAction::Release { c, k_i: meta.k[releases_made(a) + 2], bps: skipped };
                        let fee = item_fee(&action);
                        body.stage_actions.push(action);
                        push_ev!(Ev::Release { c, city: self.metas[&c].city, bps: skipped, fee });
                        kinds.push("illegal: a skipped checkpoint");
                    }
                },
                3 => {
                    // A sync on an award that is no longer live (pruned or settled and pruned by the touch).
                    let gone: Vec<[u8; 32]> = self.metas.keys().filter(|c| m.by_c(c).is_none()).copied().collect();
                    if let Some(c) = gone.first().copied() {
                        let sync = signed_sync(&crate::chain_storage::chain_binding::test_genesis(), c, &self.metas[&c].k[1], [9; 32]);
                        let fee = item_fee(&sync);
                        body.stage_actions.push(sync);
                        push_ev!(Ev::Sync { c, city: self.metas[&c].city, fee });
                        kinds.push("illegal: a stage action on a pruned award");
                    }
                },
                4 => {
                    // An overdrawn Foundation payment: one unit more than the balance can pay with the fee.
                    let probe = foundation_pay(m.paid, COIN as u64, b"over", &self.key[0]);
                    let amount = u64::try_from(m.found.balance.saturating_sub(u128::from(probe.fee)) + 1).unwrap_or(u64::MAX);
                    let p = foundation_pay(m.paid, amount, b"overdrawn", &self.key[0]);
                    let fee = p.fee;
                    body.foundation_payments.push(p);
                    push_ev!(Ev::FPay { seq: m.paid, amount, fee });
                    kinds.push("illegal: an overdrawn Foundation payment");
                },
                5 => {
                    // A replayed Foundation sequence number.
                    let seq = m.paid.wrapping_add(1);
                    let p = foundation_pay(seq, COIN as u64, b"replay", &self.key[0]);
                    let fee = p.fee;
                    body.foundation_payments.push(p);
                    push_ev!(Ev::FPay { seq, amount: COIN as u64, fee });
                    kinds.push("illegal: a skipped Foundation sequence number");
                },
                6 if body.term_items.is_empty() => {
                    // A replayed seal revision (and one past TERM_SEAL_MAX_REVISIONS).
                    let rev = if m.term_rev >= 1 && self.rng.chance(60) {
                        m.term_rev
                    } else if m.term_rev + 2 <= phase1_math::TERM_SEAL_MAX_REVISIONS && self.rng.chance(50) {
                        m.term_rev + 2 // a skip (Story 17.19)
                    } else {
                        phase1_math::TERM_SEAL_MAX_REVISIONS + 1
                    };
                    let (seal, _chunks) = term_decision(&self.key[0], rev, 5, self.model.rates[0] as u64);
                    let fs = FEE_PRICE_PER_BYTE * seal.wire_len() as u128;
                    body.term_items = vec![TermItem::Seal(seal)];
                    push_ev!(Ev::Term { seal: Some((rev, fs)), chunk: None });
                    kinds.push("illegal: a replayed, skipped or out-of-range seal revision");
                },
                7 => {
                    // A duplicate chunk of the latest decision.
                    if m.term_rev >= 1 && m.term_landed && body.term_items.is_empty() {
                        let (_seal, chunks) = term_decision(&self.key[0], m.term_rev, 5, self.model.rates[0] as u64);
                        let fc = FEE_PRICE_PER_BYTE * chunks[0].wire_len() as u128;
                        body.term_items = vec![TermItem::Chunk(chunks[0].clone())];
                        push_ev!(Ev::Term { seal: None, chunk: Some((m.term_rev, fc)) });
                        kinds.push("illegal: a duplicate term chunk");
                    }
                },
                8 => {
                    // A block over the byte budget (125 cancellations, each with a hybrid signature, are far over the floor budget).
                    body.cancels = (0..125u32).map(|i| SignedCancel { terms: phase1_math::CancelTerms { code: [0x0C; 32], city: i % 12, commitment: [i as u8 | 1; 32] }, signature: [0; crate::chain_storage::city_keys::CITY_SIGNATURE_BYTES] }).collect();
                    node_only = Some("items over the byte budget");
                    kinds.push("illegal: a block over the byte budget");
                },
                _ => {
                    // The same nullifier twice in one block.
                    let n = self.fresh_nullifier();
                    body.payments.push(owing(n, root, CITIES[0], 5_000_000_000));
                    body.payments.push(owing(n, root, CITIES[1], 5_000_000_000));
                    node_only = Some("a repeated nullifier");
                    kinds.push("illegal: a repeated nullifier");
                },
            }
        }
        Plan { body, evs, model_refusal: refusal, node_only, kinds }
    }

    /// Plays one block against the node and the model, and compares. Returns whether it was accepted.
    fn step(&mut self) -> bool {
        let plan = self.plan();
        let predicted_refusal = plan.model_refusal.clone().or(plan.node_only.map(str::to_string));
        let h = self.tip() + 1;
        match predicted_refusal {
            None => {
                let preview = self.s.preview_body(&plan.body, 1_000).unwrap_or_else(|e| {
                    panic!("seed {} height {h}: the model accepts {:?} but the node refuses the template: {e:?}", self.seed, plan.kinds);
                });
                let mut header = header_for(&self.s, preview.note_root, preview.body_root);
                mine(&mut header, false);
                let block = AgcBlock { header, body: plan.body.clone() };
                self.s.apply_block(&block).unwrap_or_else(|e| panic!("seed {} height {h}: the model accepts {:?} but the node refuses the block: {e:?}", self.seed, plan.kinds));
                self.model.begin_block(h).unwrap();
                for ev in &plan.evs {
                    self.model.apply(ev).expect("the scratch model accepted it");
                }
                for kind in &plan.kinds {
                    match *kind {
                        "payment" => self.tally.pays += 1,
                        "award" => self.tally.awards += 1,
                        "sync" => self.tally.syncs += 1,
                        "release" => self.tally.releases += 1,
                        "cancel" => self.tally.cancels += 1,
                        "foundation payment" => self.tally.fpays += 1,
                        "term decision" => self.tally.terms += 1,
                        _ => {},
                    }
                }
                self.tally.blocks += 1;
                let d = (h % DIGEST_EVERY == DIGEST_EVERY - 1).then(|| state_digest(&self.s));
                self.history.truncate(h as usize);
                self.history.push((d, self.model.clone()));
                let boundary = h % self.s.blocks_per_epoch() == 0;
                self.compare(boundary, &format!("after {:?}", plan.kinds));
                true
            },
            Some(why) => {
                let fp = fingerprint(&self.s);
                let e1 = self.s.preview_body(&plan.body, 1_000).expect_err(&format!("seed {} height {h}: predicted refused ({why}) for {:?}, but the node's template passed", self.seed, plan.kinds));
                // The same body in a header that binds its own body root (the note root is a dummy: judging refuses before roots are compared).
                let body_root = plan.body.body_root_for_network(NET, 0).expect("a body root");
                let mut header = header_for(&self.s, [0u8; 32], body_root);
                mine(&mut header, false);
                let block = AgcBlock { header, body: plan.body.clone() };
                let e2 = self.s.apply_block(&block).expect_err("the node refuses what the model refuses");
                assert_eq!(format!("{e1:?}"), format!("{e2:?}"), "seed {} height {h}: preview and apply refuse for different reasons", self.seed);
                assert!(e2.is_the_blocks_fault(), "seed {} height {h}: a refusal of the block's content is the block's fault: {e2:?}", self.seed);
                assert_eq!(fingerprint(&self.s), fp, "seed {} height {h}: a refused block ({why}: {e2:?}) changed the state", self.seed);
                self.tally.refused += 1;
                for k in &plan.kinds {
                    if k.starts_with("illegal") || k.contains("not opened") {
                        self.tally.refused_kinds.insert(k);
                    }
                }
                self.compare(false, &format!("after refusing {:?}", plan.kinds));
                false
            },
        }
    }

    /// Rewinds `depth` blocks, checks the digest of every table is the one recorded at the target, rewinds the model, and carries on.
    fn rewind(&mut self, target: u64) {
        let tip = self.tip();
        let boundary_crossed = (target + 1..=tip).any(|h| h % self.s.blocks_per_epoch() == 0);
        self.s.rewind_to(target).expect("a rewind inside MAX_REWIND_DEPTH");
        arm_all(&mut self.s);
        let (digest_then, model_then) = self.history[target as usize].clone();
        assert_eq!(Some(state_digest(&self.s)), digest_then, "seed {}: rewinding to {target} did not restore every table", self.seed);
        self.model = model_then;
        self.history.truncate(target as usize + 1);
        self.tally.rollbacks += 1;
        if boundary_crossed {
            self.tally.rollbacks_across_boundary += 1;
        }
        self.compare(true, &format!("after rewinding to {target}"));
    }
}

/// A Foundation payment of `amount` with `purpose` signed by the 1-of-1 signer, at exactly the fee floor.
fn foundation_pay(seq: u64, amount: u64, purpose: &[u8], key: &TestKey) -> FoundationPayment {
    super::super::foundation_payment::pay(seq, amount, purpose, &[(0, key)])
}

/// A signed seal for the next boundary lowering city `0` by `delta` (from its genesis `rate`), and its one chunk.
fn term_decision(k: &TestKey, revision: u32, delta: u64, rate0: u64) -> (TermDecisionSeal, Vec<TermDecisionChunk>) {
    let es = vec![TermEntry::Rate { city: 0, amount: rate0 - delta }];
    let (chunks, root) = build_chunks(BOUNDARY, revision, &es).unwrap();
    let mut seal = TermDecisionSeal {
        boundary_epoch: BOUNDARY,
        revision,
        chunk_count: u32::try_from(chunks.len()).unwrap(),
        merkle_root: root,
        total: u64::try_from(phase1_math::CITY_ACCRUAL_CEILING).unwrap() - delta,
        removals: Vec::new(),
        signatures: Vec::new(),
    };
    let digest = seal.digest(&crate::chain_storage::chain_binding::test_genesis());
    seal.signatures = vec![(0, k.sign(&digest).to_bytes())];
    (seal, chunks)
}

/// ⭐ **The differential.** See the section header: every table, the total supply, every refusal and every rollback agree with the model, across eight seeds.
#[test]
fn story_16_5_differential_the_state_equals_the_model_after_every_block_refusal_and_rollback() {
    let started_at = std::time::Instant::now();
    let mut total = Tally::default();
    let mut kinds_seen: BTreeSet<&'static str> = BTreeSet::new();
    for seed in SEEDS {
        let keys = keys(1);
        let _g = install(&keys, 1);
        let mut h = Harness::new(seed, keys);
        let seed_started = std::time::Instant::now();
        let mut accepted = 0usize;
        while accepted < BLOCKS_PER_SEED {
            let t0 = std::time::Instant::now();
            let ok = h.step();
            trace_line(&format!("seed {seed} block {} {} in {:?}", h.tip(), if ok { "accepted" } else { "refused" }, t0.elapsed()));
            if ok {
                accepted += 1;
            }
            // Seeded rollbacks: at two points a seed, a rewind of 1 to 12 blocks; even seeds aim across an epoch boundary.
            if (accepted == 20 || accepted == 36) && h.tally.rollbacks < if accepted == 20 { 1 } else { 2 } {
                let tip = h.tip();
                // A target whose table digest was recorded, 1 to 12 blocks back; even seeds aim at the block before the last epoch boundary (a rewind across it) when it is in reach.
                let recorded = |t: u64| h.history[t as usize].0.is_some();
                let across = (tip / h.s.blocks_per_epoch() * h.s.blocks_per_epoch()).checked_sub(1).filter(|t| tip - t <= 12 && *t >= 1 && recorded(*t));
                let target = match across {
                    Some(t) if seed % 2 == 0 => t,
                    _ => (tip.saturating_sub(12)..tip).rev().find(|t| recorded(*t)).expect("a recorded height within 12 blocks"),
                };
                h.rewind(target);
            }
        }
        h.compare(true, "the end");
        let t = &h.tally;
        eprintln!(
            "story_16_5 seed {seed}: {} blocks ({} payments, {} awards, {} syncs, {} releases, {} cancels, {} foundation payments, {} term decisions), {} refused ({:?}), {} rollbacks ({} across an epoch boundary), {} full walks, {:?}",
            t.blocks, t.pays, t.awards, t.syncs, t.releases, t.cancels, t.fpays, t.terms, t.refused, t.refused_kinds, t.rollbacks, t.rollbacks_across_boundary, t.full_compares, seed_started.elapsed()
        );
        total.blocks += t.blocks;
        total.pays += t.pays;
        total.awards += t.awards;
        total.syncs += t.syncs;
        total.releases += t.releases;
        total.cancels += t.cancels;
        total.fpays += t.fpays;
        total.terms += t.terms;
        total.refused += t.refused;
        total.rollbacks += t.rollbacks;
        total.rollbacks_across_boundary += t.rollbacks_across_boundary;
        kinds_seen.extend(t.refused_kinds.iter().copied());
    }
    eprintln!("story_16_5 differential: {total:?} refused kinds {kinds_seen:?} in {:?}", started_at.elapsed());
    for (name, n) in [
        ("payments", total.pays),
        ("awards", total.awards),
        ("first syncs", total.syncs),
        ("releases", total.releases),
        ("cancellations", total.cancels),
        ("Foundation payments", total.fpays),
        ("term decisions", total.terms),
        ("refused blocks", total.refused),
        ("rollbacks", total.rollbacks),
        ("rollbacks across an epoch boundary (at least two)", total.rollbacks_across_boundary.saturating_sub(1)),
    ] {
        assert!(n > 0, "a differential that never produced {name} proves nothing about it: {total:?}");
    }
    assert!(kinds_seen.len() >= 6, "at least six kinds of illegal item were refused: {kinds_seen:?}");
}

/// The node-side limits no `phase1_math` pin covers, pinned where the relations above read them (a change is a fork; re-derive the relations that name it).
#[test]
fn story_16_5_the_node_side_limits_the_relations_read_are_pinned() {
    assert_eq!(FOUNDATION_PURPOSE_MAX_BYTES, 256, "mechanisms.md section 2 FOUNDATION_PURPOSE_MAX_BYTES: the fixed part of a maximal Foundation payment (356 B) and the signature counts above follow from it");
    assert_eq!(MAX_SIGNERS, 8, "the largest signer set (Story 23.4; 64 since Story 1.25 and DW-844, 255 before)");
    assert_eq!(MAX_FOUNDATION_SIGNATURES, 2, "D-846: at most two Foundation signatures an item, so a largest payment is 16,204 B and two fit the floor budget");
    assert_eq!(FOUNDATION_SIGNATURE_WIRE_BYTES, 7_924, "index 4 and the 7,920 B hybrid signature");
    assert_eq!(<FoundationPayment as WireItem>::MIN_WIRE + FOUNDATION_PURPOSE_MAX_BYTES + FOUNDATION_SIGNATURE_WIRE_BYTES * MAX_FOUNDATION_SIGNATURES, 16_204);
    assert_eq!(MAX_PATH_LEN, 8, "a path of 8 hashes spans TERM_MAX_CHUNKS = 256 leaves");
    assert_eq!(RATE_ENTRY_WIRE, 13, "the 13 bytes a rate entry takes, in mechanisms.md section 2's TERM_MAX_CHUNKS derivation");
    assert_eq!(<FoundationPayment as WireItem>::MIN_WIRE, 100);
    assert_eq!(<crate::chain_storage::awards::SignedAward as WireItem>::MIN_WIRE, 8_009, "Story 23.3 (D-844): 89 B of terms and the 7,920 B hybrid signature (153 B with a 64 B signature)");
    assert_eq!(<crate::chain_storage::awards::SignedCancel as WireItem>::MIN_WIRE, 7_988, "Story 23.3 (D-844): 68 B of terms and the 7,920 B hybrid signature (132 B before)");
    assert_eq!(EMPTY_LISTS_WIRE_BYTES, 20, "five list counts of four bytes");
}
