// Copyright 2026. The AggoraCoin Project
//
// Story 24.3 (D-845): **D-222's proof replacement hook against a proof of the measured size.** Which limits a block, a relayed item, the mempool
// lane, the sync and the fee rule put on an item as large as the measured migration proofs, and that no node of this release reads or accepts one.
// ⛔ **Nothing here activates a list:** the item is opaque bytes whose byte 0 is in the reserved range, appended by hand to a real version-0 block as a
// seventh `u32` count of 1 and the item. A limit that REFUSES it is this story's result (DW-1404, DW-2120 to DW-2122), not a failure: the test asserts
// the refusal. The table is in `docs/security/quantum-playbook.md`. `[CANDIDATE]`; nothing here is audited (I-9) and nothing makes AGC quantum-safe.
//   cd node && cargo test --release -p tari_core --lib story_24_3_ -- --test-threads=1
use tari_comms::protocol::rpc::{RpcStatusCode, RPC_MAX_FRAME_SIZE};

use super::*;
use crate::{
    agc_service::{
        item_lane::{
            LANE_MAX_BYTES,
            MAX_FOUNDATION_WIRE_BYTES,
            MAX_ITEM_WIRE_BYTES,
            MAX_TERM_CHUNK_WIRE_BYTES,
            MAX_TERM_REKEY_WIRE_BYTES,
            MAX_TERM_WIRE_BYTES,
        },
        item_relay::{max_wire_bytes, KIND_PAYMENT, KIND_TERM_REKEY, RELAY_QUEUE_CAP},
        relay::{announce_limit, FETCH_REPLY_CAP_BYTES, MESSAGING_FRAME_BYTES, RPC_FRAME_BYTES},
        RelayItem,
        RelayQueue,
    },
    base_node::sync::agc_sync::{
        pieces_of,
        AgcSyncRpcService,
        BLOCK_PIECE_BYTES,
        FETCH_CACHE_BYTES,
        FETCH_RESPONSE_CAP_BYTES,
        FETCH_WINDOW_BYTES,
        HEADER_WINDOW_BYTES,
        MAX_AGC_SYNC_RESPONSE_BYTES,
        PIECE_PEER_RESERVATION_BYTES,
        SERVING_WINDOW_BYTES,
    },
    blocks::agc_block::{
        list_set,
        decode_lists,
        lists::{require_pruned_layout, TEST_RETIRES_TERM},
        max_whole_block_bytes,
        AgcBlockError,
        EMPTY_BODY_BYTES,
        EMPTY_LISTS_WIRE_BYTES,
        MAX_AGC_HEADER_BYTES,
    },
    chain_storage::block_width::BlockWidthWindows,
    proto::base_node::AgcRelayItemRequest,
    validation::{
        payment::{AnyPayment, TwoInputPayment, WireError, BN254_FR_MODULUS_BE, DEFAULT_MEMPOOL_MAX_BYTES},
        ValidationError,
    },
};

/// The largest sample of prover B, bytes. `[MEASURED]` (`bench/pq-migration-proof/RESULTS.md`); that proof is NOT zero-knowledge.
const PROVER_B_BYTES: usize = 67_754;
/// The largest sample of prover A, bytes, zero-knowledge. `[MEASURED]`, same file.
const PROVER_A_BYTES: usize = 325_869;
/// The story's placeholder: half over prover A's largest sample. `[ESTIMATE]`, not a measured proof.
const PLACEHOLDER_BYTES: usize = 488_804;
const SIZES: [usize; 3] = [PROVER_B_BYTES, PROVER_A_BYTES, PLACEHOLDER_BYTES];
/// What a seventh list adds to a body around its one item: the list's `u32` count. The item carries no length prefix here.
const SEVENTH_COUNT_BYTES: usize = 4;

/// The first byte of the range D-222 reserved: one above the first byte of BN254's modulus, so no field element and no payment starts with it.
fn reserved_byte0() -> u8 {
    BN254_FR_MODULUS_BE[0] + 1
}

/// Opaque bytes of `size`: no proof, no format, byte 0 in the reserved range.
fn placeholder(size: usize) -> Vec<u8> {
    let mut item: Vec<u8> = (0..size).map(|i| (i % 251) as u8).collect();
    item[0] = reserved_byte0();
    item
}

/// A chain at height 3 on the floor median, and a valid coinbase-only version-0 block for height 4.
fn base() -> (AgcChainState<ModelCheck>, AgcBlock) {
    let mut s = started(ModelCheck::default());
    extend(&mut s, 3, 10);
    let v0 = build(&mut s, Build::new(Vec::new(), 20));
    (s, v0)
}

/// `v0`'s bytes with a seventh list of ONE item of `size` bytes after its last list.
fn with_placeholder(v0: &AgcBlock, size: usize) -> Vec<u8> {
    let mut bytes = v0.to_bytes().unwrap();
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&placeholder(size));
    bytes
}

fn header_len(block: &AgcBlock) -> usize {
    borsh::to_vec(&block.header).unwrap().len()
}

/// The fee weight (the bytes after the header) of a coinbase-only block carrying the one item.
fn fee_weight_of(size: usize) -> u128 {
    (EMPTY_BODY_BYTES + SEVENTH_COUNT_BYTES + size) as u128
}

/// The smallest effective median at which such a block is within `max_block_bytes`.
fn smallest_median_for(size: usize) -> u128 {
    fee_weight_of(size).div_ceil(2)
}

/// At the floor median the block is refused by the node's own size gates, for all three sizes: A and the placeholder on their length alone,
/// before the header is read; B passes that and is refused on its fee weight once the header is decoded.
#[test]
fn story_24_3_a_block_with_the_placeholder_is_refused_at_the_floor() {
    let (mut s, v0) = base();
    let floor = phase1_math::MEDIAN_FLOOR_BYTES;
    assert_eq!(s.widths().unwrap().effective_median().unwrap(), floor);
    let max_weight = s.max_block_bytes().unwrap();
    assert_eq!(max_weight, phase1_math::max_block_bytes(floor));
    let max_whole = s.max_whole_block_bytes().unwrap();
    assert_eq!(max_whole, max_whole_block_bytes(max_weight));
    assert_eq!((max_weight, max_whole), (54_460, 101_004), "the table's figures");
    assert!(s.received_bytes_within_caps(&v0.to_bytes().unwrap()), "the control: the block without the list passes");

    let mut refused_on_length = Vec::new();
    for size in SIZES {
        let bytes = with_placeholder(&v0, size);
        let (whole, weight) = (bytes.len() as u128, fee_weight_of(size));
        assert_eq!((bytes.len() - header_len(&v0)) as u128, weight);
        assert!(!s.received_bytes_within_caps(&bytes), "DW-1404: {size} B must not fit a floor block");
        assert!(check_block_size(weight, whole, max_weight).is_err(), "DW-1404: {size} B");

        let before = fingerprint(&s);
        let refused = s.apply_block_bytes(&bytes).expect_err("DW-1404: a floor block cannot carry it");
        let (bytes_judged, max_judged) = if whole > max_whole { (whole, max_whole) } else { (weight, max_weight) };
        assert!(
            matches!(refused, AgcStateError::OverTheByteCap { bytes, max } if bytes == bytes_judged && max == max_judged),
            "DW-1404: {size} B: {refused:?}"
        );
        assert_eq!(fingerprint(&s), before);
        refused_on_length.push(whole > max_whole);
    }
    assert_eq!(refused_on_length, [false, true, true], "the order of the two gates");
    // B passes the length check only under a header this short; a header may be longer, and then B is refused there too.
    assert_eq!(max_whole - fee_weight_of(PROVER_B_BYTES), 33_154);
    assert!(MAX_AGC_HEADER_BYTES as u128 > 33_154);

    // The largest item a floor block's byte caps take.
    let largest = usize::try_from(max_weight).unwrap() - EMPTY_BODY_BYTES - SEVENTH_COUNT_BYTES;
    assert_eq!(largest, 54_364);
    assert!(s.received_bytes_within_caps(&with_placeholder(&v0, largest)));
    assert!(!s.received_bytes_within_caps(&with_placeholder(&v0, largest + 1)));
}

/// At a raised median the same bytes pass the byte caps. The smallest such median for each size, and the block is still not a block.
#[test]
fn story_24_3_a_block_with_the_placeholder_passes_the_byte_caps_at_a_raised_median() {
    let floor = phase1_math::MEDIAN_FLOOR_BYTES;
    let surge = phase1_math::SURGE_FACTOR;
    let mut smallest_medians = Vec::new();
    let mut long_medians_needed = Vec::new();
    for size in SIZES {
        let (mut s, v0) = base();
        let bytes = with_placeholder(&v0, size);
        let (whole, weight) = (bytes.len() as u128, fee_weight_of(size));
        let smallest = smallest_median_for(size);
        assert!(smallest > floor, "{size} B: refused at the floor");
        // How the median gets there (Story 17.28, D-919 item 1, D-920 Q3). B is reachable by the short window alone: no more than the surge factor
        // times the floor. At `SURGE_FACTOR` 3 (it was 10, when all three were) A and the placeholder are NOT: the LONG median must rise first, to
        // `ceil(smallest / SURGE_FACTOR)`, above the floor, before the short window can lift the effective median to `smallest`.
        if size == PROVER_B_BYTES {
            assert!(smallest <= surge * floor, "B is reachable by the short window alone");
        } else {
            let long_median_needed = smallest.div_ceil(surge);
            assert!(smallest > surge * floor, "{size} B is out of the short window's reach from a floor-level long median");
            assert!(long_median_needed > floor, "{size} B: the long median must rise first");
            assert!(smallest <= surge * long_median_needed && smallest > surge * (long_median_needed - 1), "{size} B: the least long median that reaches it");
            long_medians_needed.push(long_median_needed);
        }

        s.widths = BlockWidthWindows::in_memory_with_prefill(smallest - 1);
        assert!(!s.received_bytes_within_caps(&bytes), "DW-1404: {size} B one byte of median short");
        let refused = s.apply_block_bytes(&bytes).expect_err("over the cap");
        assert!(
            matches!(refused, AgcStateError::OverTheByteCap { bytes, max } if bytes == weight && max == 2 * (smallest - 1)),
            "DW-1404: {size} B: {refused:?}"
        );

        s.widths = BlockWidthWindows::in_memory_with_prefill(smallest);
        assert_eq!(s.widths().unwrap().effective_median().unwrap(), smallest);
        assert!(s.received_bytes_within_caps(&bytes), "{size} B at a median of {smallest}");
        check_block_size(weight, whole, s.max_block_bytes().unwrap()).expect("the two size rules pass");
        assert!(whole <= phase1_math::BLOCK_CEILING_BYTES);
        // Past the size gates, the body decode refuses the bytes after the last list.
        let refused = s.apply_block_bytes(&bytes).expect_err("no list set of this release has a seventh list");
        assert!(
            matches!(refused, AgcStateError::Block(AgcBlockError::TrailingBytes { found }) if found == SEVENTH_COUNT_BYTES + size),
            "{size} B: {refused:?}"
        );
        smallest_medians.push(smallest);
    }
    assert_eq!(smallest_medians, [33_925, 162_983, 244_450], "the table's figures");
    assert_eq!(long_medians_needed, [54_328, 81_484], "Story 17.28: the long medians A and the placeholder need first (2.0 x and 3.0 x the floor)");
}

/// No decoder of this release reads the item, in a block or on its own, and no node accepts it.
#[test]
fn story_24_3_no_v1_node_reads_the_placeholder() {
    let (mut s, v0) = base();
    s.widths = BlockWidthWindows::in_memory_with_prefill(smallest_median_for(PLACEHOLDER_BYTES));
    let tip = s.tip().unwrap();
    for size in SIZES {
        let bytes = with_placeholder(&v0, size);
        assert!(s.received_bytes_within_caps(&bytes), "so what refuses it below is not a size rule");
        let before = fingerprint(&s);
        let refused = s.apply_block_bytes(&bytes).expect_err("not a block");
        assert!(matches!(refused, AgcStateError::Block(AgcBlockError::TrailingBytes { .. })), "{size} B: {refused:?}");
        assert_eq!(fingerprint(&s), before);
        let decoded = AgcBlock::from_bytes(&bytes);
        assert!(matches!(decoded, Err(AgcBlockError::TrailingBytes { found }) if found == SEVENTH_COUNT_BYTES + size), "{size} B");

        // Offered on its own as a payment, of either shape.
        let item = placeholder(size);
        let reserved = Some(WireError::ReservedRange { byte: reserved_byte0() });
        assert_eq!(PaymentTransaction::from_wire_bytes(&item).err(), reserved);
        assert_eq!(TwoInputPayment::from_wire_bytes(&item).err(), reserved);
        assert_eq!(AnyPayment::from_wire_bytes(&item).err(), reserved);
    }

    // Under the first header version this release has no list set for (what D-222's fork would take).
    let unknown = (0u16..).find(|v| list_set(*v).is_none()).unwrap();
    let mut header = v0.header.clone();
    header.version = unknown;
    mine(&mut header, false);
    let mut bytes = borsh::to_vec(&header).unwrap();
    bytes.extend_from_slice(&with_placeholder(&v0, PROVER_B_BYTES)[header_len(&v0)..]);
    let refused = s.apply_block_bytes(&bytes).expect_err("an unknown version");
    assert!(
        matches!(refused, AgcStateError::Header(ValidationError::InvalidBlockchainVersion { version }) if version == unknown),
        "{refused:?}"
    );
    let (decoded_header, rest) = AgcBlock::decode_header(&bytes).unwrap();
    let decoded = AgcBlock::decode_body(decoded_header, rest);
    assert!(matches!(decoded, Err(AgcBlockError::UnknownListSet(v)) if v == unknown));
    // A pruning node has no record layout for it either, nor for a version that HAS a list set other than version 0's (the test build's own such set).
    assert!(matches!(require_pruned_layout(unknown), Err(AgcBlockError::UnknownListSet(v)) if v == unknown));
    assert!(list_set(TEST_RETIRES_TERM).is_some());
    assert!(matches!(require_pruned_layout(TEST_RETIRES_TERM), Err(AgcBlockError::ListSetNotPrunable(v)) if v == TEST_RETIRES_TERM));
    assert_eq!(s.tip().unwrap(), tip, "nothing was accepted");
}

/// The widest block with no payment: the coinbase, the counts (a seventh's too) and a full Mechanism 3 budget.
fn widest_without_payments(median: u128) -> u128 {
    (EMPTY_BODY_BYTES + SEVENTH_COUNT_BYTES) as u128 + phase1_math::m3_block_budget(median)
}

/// With payments stopped, a block's weight is bounded by the Mechanism 3 budget, so a median that starts at the floor never rises to what even prover B
/// needs, however long the chain runs. ⚠️ A chain that had been busy is different: its long-term median falls slowly (the long-term clamp), so the item
/// still fits there for a long time, about two years for B from a median of 244,450. `[DERIVED]` from the node's own windows.
#[test]
fn story_24_3_with_payments_stopped_no_median_reaches_the_placeholder() {
    let floor = phase1_math::MEDIAN_FLOOR_BYTES;
    let mut windows = BlockWidthWindows::in_memory_with_prefill(floor);
    let mut highest = floor;
    for height in 1..=phase1_math::LONG_WINDOW_BLOCKS + phase1_math::SHORT_WINDOW_BLOCKS {
        let median = windows.effective_median().unwrap();
        let widest = widest_without_payments(median);
        assert!(widest <= windows.max_block_bytes().unwrap());
        windows.push(height, widest).unwrap();
        highest = highest.max(windows.effective_median().unwrap());
    }
    assert_eq!(highest, (EMPTY_BODY_BYTES + SEVENTH_COUNT_BYTES) as u128 + phase1_math::M3_BLOCK_FLOOR_BYTES);
    assert_eq!((highest, phase1_math::max_block_bytes(highest)), (32_864, 65_728), "the table's figures");
    assert_eq!(windows.effective_median().unwrap(), highest, "settled");
    for size in SIZES {
        assert!(fee_weight_of(size) > phase1_math::max_block_bytes(highest), "DW-1404: {size} B never fits once payments stop");
    }

    // A chain that had been busy at the median the placeholder needs, and whose payments then stop.
    let busy = smallest_median_for(PLACEHOLDER_BYTES);
    let mut windows = BlockWidthWindows::in_memory_with_prefill(busy);
    let (needs_a, needs_b) = (smallest_median_for(PROVER_A_BYTES), smallest_median_for(PROVER_B_BYTES));
    let (mut below_p, mut below_a, mut below_b) = (None, None, None);
    for height in 1..=3 * phase1_math::LONG_WINDOW_BLOCKS {
        let median = windows.effective_median().unwrap();
        if median < busy {
            below_p.get_or_insert(height - 1);
        }
        if median < needs_a {
            below_a.get_or_insert(height - 1);
        }
        if median < needs_b {
            below_b = Some(height - 1);
            break;
        }
        windows.push(height, widest_without_payments(median)).unwrap();
    }
    let (below_a, below_b) = (below_a.expect("A stops fitting"), below_b.expect("B stops fitting"));
    let below_p: u64 = below_p.expect("the placeholder stops fitting");
    // A and the placeholder stop fitting after about half a long window (half a year); B after about two long windows (two years).
    let near = |height: u64, at: u64| height.abs_diff(at) <= phase1_math::SHORT_WINDOW_BLOCKS;
    assert!(near(below_p, phase1_math::LONG_WINDOW_BLOCKS / 2), "{below_p}");
    assert!(near(below_a, phase1_math::LONG_WINDOW_BLOCKS / 2), "{below_a}");
    assert!(near(below_b, 2 * phase1_math::LONG_WINDOW_BLOCKS), "{below_b}");
}

/// In a block that holds only the coinbase and the item, a fee at the payment floor price per byte of the item covers the width penalty wherever the block
/// fits, by the node's own coinbase rule. Beside other bytes above the median it does not always: the item's own share of the penalty can be more.
#[test]
fn story_24_3_the_fee_covers_the_width_penalty_where_the_block_fits() {
    let (mut s, _) = base();
    let tip = s.tip().unwrap().unwrap().height;
    let prev = s.record(tip).unwrap().unwrap();
    for size in SIZES {
        let weight = fee_weight_of(size);
        let fee = phase1_math::FEE_PRICE_PER_BYTE * size as u128;
        assert!(u64::try_from(fee).is_ok(), "a fee field holds it");
        let smallest = smallest_median_for(size);
        for median in [smallest, smallest * 3 / 2, weight] {
            s.widths = BlockWidthWindows::in_memory_with_prefill(median);
            check_block_size(weight, weight, s.max_block_bytes().unwrap()).expect("it fits at this median");
            let economics = s.economics(&prev, fee, weight).expect("the fee covers the penalty");
            assert!(economics.penalty <= fee, "{size} B at {median}");
            if weight > median {
                assert!(economics.penalty > 0);
                let unpaid = s.economics(&prev, 0, weight);
                assert!(matches!(unpaid, Err(AgcStateError::FeesBelowWidthPenalty { .. })), "{size} B at {median}");
            }
        }
    }
    assert_eq!(phase1_math::FEE_PRICE_PER_BYTE * PLACEHOLDER_BYTES as u128, 436_990_776, "about 0.437 AGC `[DERIVED]`");

    // B added to a block that already holds 300,000 B at a median of 200,000: it fits, and the penalty it adds is above its floor fee.
    let (median, other) = (200_000u128, 300_000u128);
    let with_item = other + (SEVENTH_COUNT_BYTES + PROVER_B_BYTES) as u128;
    assert!(with_item <= phase1_math::max_block_bytes(median));
    let added = phase1_math::width_penalty(with_item, median) - phase1_math::width_penalty(other, median);
    assert!(added > phase1_math::FEE_PRICE_PER_BYTE * PROVER_B_BYTES as u128, "a rule that charges the item its marginal penalty leaves it out");
}

/// The relay's per-item bounds, the item lane, the Mechanism 3 byte budget, the payment pool and the relay queue against the three sizes.
#[tokio::test]
async fn story_24_3_relay_mempool_and_lane_limits_against_the_placeholder() {
    // The relay: nine kinds, each with a bound below even prover B, and no kind for anything else.
    let kinds: Vec<u32> = (0..=64).filter(|k| max_wire_bytes(*k).is_some()).collect();
    assert_eq!(kinds, (KIND_PAYMENT..=KIND_TERM_REKEY).collect::<Vec<_>>(), "DW-1404: a new item has no kind");
    let largest_kind = kinds.iter().filter_map(|k| max_wire_bytes(*k)).max().unwrap();
    assert_eq!(largest_kind, MAX_TERM_REKEY_WIRE_BYTES);
    assert!(largest_kind < PROVER_B_BYTES, "DW-1404: no relay kind takes any of the three sizes");
    // The peer's door: refused as a bad request before the node is asked anything.
    let door = AgcSyncRpcService::new(None);
    for kind in KIND_PAYMENT..=KIND_TERM_REKEY + 1 {
        for size in SIZES {
            let request = AgcRelayItemRequest { kind, wire: placeholder(size) };
            let refused = door.relay_item(vec![7; 13], request).await.err().expect("DW-1404: refused");
            assert_eq!(refused.as_status_code(), RpcStatusCode::BadRequest, "kind {kind}, {size} B");
        }
    }
    let control = door.relay_item(vec![7; 13], AgcRelayItemRequest { kind: KIND_PAYMENT, wire: vec![1] }).await.err().expect("no driver");
    assert_ne!(control.as_status_code(), RpcStatusCode::BadRequest, "the control: a small item gets past the size check");

    // The item lane: its whole byte bound, which is all it asks of an award, a stage action or a cancellation, would hold one B. The per-item bounds of
    // today's kinds, which the relay and gRPC doors apply, are all below B. The lane has no variant for a new item.
    assert!(PROVER_B_BYTES <= LANE_MAX_BYTES && PROVER_A_BYTES > LANE_MAX_BYTES && PLACEHOLDER_BYTES > LANE_MAX_BYTES, "DW-1404");
    for bound in [MAX_ITEM_WIRE_BYTES, MAX_FOUNDATION_WIRE_BYTES, MAX_TERM_WIRE_BYTES, MAX_TERM_CHUNK_WIRE_BYTES, MAX_TERM_REKEY_WIRE_BYTES] {
        assert!(bound < PROVER_B_BYTES, "DW-1404: {bound}");
    }

    // The Mechanism 3 byte budget, if a fork counted the item inside it: none at the floor; each size from 20 times its length of median.
    let mut from_median = Vec::new();
    for size in SIZES {
        let size = size as u128;
        assert!(size > phase1_math::m3_block_budget(phase1_math::MEDIAN_FLOOR_BYTES), "DW-1404: {size} B");
        let smallest = size * 100 / phase1_math::M3_BLOCK_SHARE_PERCENT;
        assert!(phase1_math::m3_block_budget(smallest) >= size && phase1_math::m3_block_budget(smallest - 1) < size);
        assert!(size <= phase1_math::m3_block_budget_ceiling());
        from_median.push(smallest);
    }
    assert_eq!(from_median, [1_355_080, 6_517_380, 9_776_080], "the table's figures");

    // A compact announcement's tail of items: its length bound (`items_limit`, private: its formula) would hold a few, but the tail is decoded as exactly
    // the five item lists, so a sixth thing in it is refused.
    assert!(decode_lists(&[0u8; EMPTY_LISTS_WIRE_BYTES]).is_ok(), "the control: five empty lists");
    for size in SIZES {
        let mut items = vec![0u8; EMPTY_LISTS_WIRE_BYTES];
        items.extend_from_slice(&1u32.to_le_bytes());
        items.extend_from_slice(&placeholder(size));
        let decoded = decode_lists(&items);
        assert!(matches!(decoded, Err(AgcBlockError::TrailingBytes { found }) if found == SEVENTH_COUNT_BYTES + size), "DW-1404: {size} B");
    }
    let tail = phase1_math::m3_block_budget_ceiling() as u64 + EMPTY_LISTS_WIRE_BYTES as u64;
    assert!(announce_limit(0) >= tail);
    assert_eq!(SIZES.map(|size| tail / size as u64), [24, 5, 3]);

    // The payment pool takes payments only (`AnyPayment`); its byte bound would hold this many.
    for size in SIZES {
        assert!(AnyPayment::from_wire_bytes(&placeholder(size)).is_err(), "DW-1404: the pool cannot hold it");
    }
    assert_eq!(SIZES.map(|size| DEFAULT_MEMPOOL_MAX_BYTES / size as u128), [247, 51, 34]);

    // The relay queue is bounded in ITEMS, not in bytes.
    let queue = RelayQueue::new();
    let held = 40u8;
    for n in 0..held {
        let mut wire = placeholder(PLACEHOLDER_BYTES);
        wire[1] = n;
        queue.push(RelayItem { kind: KIND_TERM_REKEY + 1, wire, from_peer: None });
    }
    assert_eq!((queue.len(), queue.dropped()), (usize::from(held), 0), "DW-2121: nothing is dropped for its bytes");
    assert_eq!(RELAY_QUEUE_CAP * PLACEHOLDER_BYTES, 500_535_296, "DW-2121: a full queue of such items `[DERIVED]`");
}

/// Every frame, sync, piece and branch limit the block's bytes meet passes all three sizes.
#[test]
fn story_24_3_the_frames_and_sync_limits_pass_the_placeholder() {
    let (_, v0) = base();
    for size in SIZES {
        let bytes = with_placeholder(&v0, size);
        let len = bytes.len();
        for frame in [RPC_MAX_FRAME_SIZE, RPC_FRAME_BYTES, MESSAGING_FRAME_BYTES, FETCH_REPLY_CAP_BYTES, FETCH_RESPONSE_CAP_BYTES] {
            assert!(len <= frame, "{size} B against {frame}");
        }
        assert_eq!(pieces_of(4, &bytes, BLOCK_PIECE_BYTES).len(), 2, "a start and one chunk");
        let len = len as u64;
        for budget in [
            MAX_AGC_SYNC_RESPONSE_BYTES,
            PIECE_PEER_RESERVATION_BYTES,
            FETCH_CACHE_BYTES,
            HEADER_WINDOW_BYTES,
            FETCH_WINDOW_BYTES,
            SERVING_WINDOW_BYTES,
        ] {
            assert!(len <= budget, "{size} B against {budget}");
        }
        assert!(u128::from(len) <= phase1_math::BLOCK_CEILING_BYTES);
        // A branch of the deepest rewind in which every block carries one.
        assert!(u128::from(len) * u128::from(MAX_BRANCH_LEN) <= MAX_BRANCH_BYTES, "{size} B");
    }
}
