// Copyright 2026. The AggoraCoin Project
//
// Story 16.16 (category 12, DW-519, DW-553): **relay tripwires: the frame and the fetch path.** Tests only on the frame; serving policy on the fetch.
//
// Part 1 (T1, T2): the FRAME TRIPWIRE. DW-553: the RPC frame (`RPC_MAX_FRAME_SIZE`, 6 MiB) must carry the largest block the chain permits at the median
// the network can reach, in the form each path sends it (a sync stream item is a protobuf `AgcBlock`; a push body is the binary block inside a request;
// a fetch answer is `repeated bytes` of payments). Nothing fails before that day; this test computes the day from the constants, fails the day a
// reachable block stops fitting, and says which path failed and what to do (DW-553 stays OPEN: the chunked transport is built when this fires, in the
// shape the founder picks). It EXTENDS Story 16.5's `story_16_5_a_block_fits_a_frame_up_to_a_stated_median_and_the_relay_limit_fits_the_rpc_frame` (which
// counts wire bytes and pins 3 MiB) and lives here, not in `story_16_5.rs`, because Story 1.25 edits that file at the same time (hand-off #5 §5).
// ⛔ Every per-block figure is computed from `phase1_math`, the node's constants and the real encoders; the ONE literal is the headroom policy.
//
// Part 2 (T4, T5): the FETCH BUDGET (DW-519, Astra F03). Method 6 (`fetch_agc_payments`) re-read and re-indexed a whole block per tiny request, with a
// ONE-block cache an alternation of two heights defeated, and no ban check, budget or response cap. These tests call the real service in process.
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 story_16_16
use std::{
    collections::BTreeMap,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
        Mutex,
        OnceLock,
    },
    time::{Duration, Instant},
};

use async_trait::async_trait;
use phase1_math::{
    m3_block_budget,
    max_block_bytes,
    BLOCK_CEILING_BYTES,
    MEDIAN_FLOOR_BYTES,
    SURGE_FACTOR,
};
use prost::Message as _;
use tari_comms::{
    peer_manager::NodeId,
    protocol::rpc::{mock::RpcRequestMock, RpcStatus, RpcStatusCode, RPC_MAX_FRAME_SIZE},
};
use tari_transaction_components::tari_proof_of_work::PowData;
use tari_utilities::ByteArray;

use super::*;
use crate::{
    agc_service::{
        ban_policy::{BanPolicy, FaultClass},
        build_template,
        item_relay::{max_wire_bytes, BLOCK_QUEUE_CAP, KIND_AWARD, KIND_FOUNDATION, KIND_PAYMENT, KIND_TERM_CHUNK},
        relay::{max_payments_per_block, MAX_RELAY_FETCH_ROUNDS},
        nonce_seed,
        salted_short_id,
        AgcCompactBlock,
        AgcMempool,
        AnnouncedBlock,
        FetchByShortIds,
        FetchedPayments,
        ShortId,
    },
    base_node::sync::agc_sync::{
        accept_announcement,
        decode_fetched,
        fetch_request,
        AgcCompactTransport,
        AgcSyncError,
        AgcSyncPeer,
        AgcSyncRpcService,
        AgcSyncService,
        CompactSyncPeer,
        FETCH_CACHE_BYTES,
        FETCH_CACHE_SLOTS,
        FETCH_HIT_UNIT_BYTES,
        FETCH_RESPONSE_CAP_BYTES,
        FETCH_WINDOW_BYTES,
        FETCH_WINDOW_REQUESTS,
        MAX_AGC_SYNC_RESPONSE_BYTES,
        RPC_RESPONSE_HEADER_BYTES,
    },
    blocks::agc_block::{AgcBlockBody, WireItem},
    chain_storage::{
        awards::SignedCancel,
        chain_model_driver::{
            ChainModelDriver,
            DrivenBlock,
            DrivenForkChoice,
            DrivenReorg,
            DrivenTemplate,
            DrivenTip,
            DriverError,
            DriverHealth,
        },
        foundation::{term::TERM_ITEM_MIN_WIRE, FoundationPayment},
    },
    proto,
    proto::base_node::{AgcFetchPaymentsRequest, AgcSyncBlocksRequest, AgcSyncHeadersRequest},
    test_helpers::create_peer_manager,
    validation::payment::PAIR_WIRE_LEN,
};

// ================================================================================================================================
// Part 1: the frame tripwire
// ================================================================================================================================

/// What the real encoders measured (T1), once.
struct Expansion {
    /// A payment on the wire (`PAIR_WIRE_LEN`, 751 B, Story 24.7a).
    pay_wire: usize,
    /// The WORST protobuf cost of one payment as an element of `AgcBlockBody.payments` (tag, length, and every varint field at its widest).
    pay_proto: usize,
    /// What the same element costs for the fixture's ordinary values (reported, not used).
    pay_proto_typical: usize,
    /// Everything of a block message that does not grow with the payments: the header with the MAXIMAL `pow_data` (65,535 B), the coinbase, and the
    /// message wrappers (tag plus a length varint of up to 5 B for the header and the body).
    fixed_proto: usize,
    /// The binary block's header (with the maximal `pow_data`) and coinbase and counts, the part of a pushed block that is not payments or items.
    fixed_wire: usize,
    /// The fewest bytes one element of any of the five Mechanism 3 lists can take (`WireItem::MIN_WIRE`).
    min_item: usize,
    /// The fixture's measured sizes: the binary block and its protobuf form.
    fixture_wire: usize,
    fixture_proto: usize,
    fixture_payments: usize,
}

/// `x` mines a block of `n` payments (a copy of Story 4.5's `mined_block_of`, which is private to that file: the fixture is a REAL mined block, not a
/// synthetic size).
fn mined_block_of(n: u64) -> AgcBlock {
    let (mut x, _y, _) = two_states_sharing(4);
    let root = root_now(&x);
    let mut px = AgcMempool::new(ModelCheck::default());
    for i in 1..=n {
        px.submit(payment(i, root), &x).unwrap();
    }
    let cb = CoinbaseOutput::new(small(700), tag(700)).unwrap();
    let t = build_template(&px, &mut x, &cb, 1_000).expect("template");
    assert_eq!(t.payments.len() as u64, n, "every payment fits the template");
    let mut header = header_for(&x, t.preview.note_root, t.preview.body_root);
    mine(&mut header, false);
    let block = AgcBlock { header, body: AgcBlockBody { coinbase: Some(cb), payments: t.payments.clone(), ..Default::default() } };
    x.apply_block(&block).expect("the miner applies its own block");
    block
}

/// `(wire_len, proto_len)` of a real block: its binary encoding and its `proto::core::AgcBlock` message (the form method 4 streams).
fn lens(block: &AgcBlock) -> (usize, usize) {
    let wire = block.to_bytes().expect("a mined block encodes").len();
    let proto = proto::core::AgcBlock::try_from(block).expect("a mined block converts").encoded_len();
    (wire, proto)
}

fn with_pow_data(block: &AgcBlock, bytes: usize) -> AgcBlock {
    let mut b = block.clone();
    b.header.pow.pow_data = PowData::from_bytes_truncate(&vec![0xAB; bytes]);
    assert_eq!(b.header.pow.pow_data.len(), bytes, "the header holds the pow_data asked for");
    b
}

/// ⭐ **T1: the overhead, measured from real encoders.** The arithmetic, stated:
///
/// * A block's wire size is at most `B = max_block_bytes(M)` (`min(2M, BLOCK_CEILING_BYTES)`). Its protobuf form is each payment re-encoded as an
///   `AgcPaymentTransaction` element (`pay_proto` bytes at the WIDEST varints: `epoch` `u32::MAX`, `city` 65,535, `fee` and `owed` `u64::MAX`)
///   in place of `pay_wire` (751) bytes, so payments expand by AT MOST `pay_proto / pay_wire`. The whole of `B` is scaled by that ratio (a safe upper
///   bound: the coinbase and the lists' counts are inside `B` and expand no more than a payment does).
/// * The Mechanism 3 lists are `repeated bytes`: an element costs 1 tag byte plus a length varint of at most 5 B over its wire bytes (6 B), and a
///   block carries at most `m3_block_budget(M) / min_item` of them (`min_item` the smallest `WireItem::MIN_WIRE` of the five lists), added on top.
/// * The header with the maximal `pow_data` (65,535 B) and the coinbase are added once, with the message wrappers.
/// * The RPC response header (24 B) is added last.
///
/// `proto_len >= wire_len` is asserted for the fixture so the bound cannot be a shrink.
fn expansion() -> &'static Expansion {
    static E: OnceLock<Expansion> = OnceLock::new();
    E.get_or_init(|| {
        let block = mined_block_of(3);
        let (fixture_wire, fixture_proto) = lens(&block);
        let pay_wire = PAIR_WIRE_LEN;
        assert!(fixture_wire >= block.body.payments.len() * pay_wire, "the fixture's wire size holds its payments");

        // one payment as an element of the body message: the difference of two bodies
        let element = |p: &PaymentTransaction| {
            let m = proto::types::AgcPaymentTransaction::try_from(p).expect("a canonical payment converts");
            let body = |k: usize| proto::core::AgcBlockBody { payments: vec![m.clone(); k], ..Default::default() }.encoded_len();
            body(2) - body(1)
        };
        let typical = &block.body.payments[0];
        let widest = PaymentTransaction { epoch: u32::MAX, city: 65_535, fee: u64::MAX, owed: u64::MAX, ..typical.clone() };
        let (pay_proto_typical, pay_proto) = (element(typical), element(&widest));
        assert!(pay_proto >= pay_proto_typical && pay_proto >= pay_wire, "the worst element is not a shrink");

        // the part of a block that is not payments or items
        let maxed = with_pow_data(&block, 65_535);
        let empty = AgcBlock { header: maxed.header.clone(), body: AgcBlockBody { coinbase: block.body.coinbase.clone(), ..Default::default() } };
        let (fixed_wire, fixed_proto) = lens(&empty);
        let min_item = [
            <crate::chain_storage::awards::SignedAward as WireItem>::MIN_WIRE,
            <crate::blocks::agc_block::StageAction as WireItem>::MIN_WIRE,
            <SignedCancel as WireItem>::MIN_WIRE,
            <FoundationPayment as WireItem>::MIN_WIRE,
            TERM_ITEM_MIN_WIRE,
        ]
        .into_iter()
        .min()
        .expect("five lists");
        assert!(min_item > 1, "the smallest list element is more than a byte");
        // The spec asked for `proto_len >= wire_len` here, so the bound could not be a shrink. It does NOT hold for ordinary values (measured: the protobuf form of
        // the 3-payment fixture is a few bytes SMALLER than the binary block, because a varint `fee` is shorter than the wire's fixed 8 and 2 bytes), so it is
        // restated as the two things it was for: the WORST element is at least a wire payment (asserted above), and the bound over the fixture is at least what
        // the fixture's protobuf form measured (a bound that is not an under-estimate).
        let fixed_proto = fixed_proto + 2 * 6;
        let bound = (fixture_wire as u128 * pay_proto as u128).div_ceil(pay_wire as u128) + fixed_proto as u128;
        assert!(bound >= fixture_proto as u128, "the bound ({bound}) is below the measured protobuf form of the fixture ({fixture_proto})");
        Expansion { pay_wire, pay_proto, pay_proto_typical, fixed_proto, fixed_wire, min_item, fixture_wire, fixture_proto, fixture_payments: block.body.payments.len() }
    })
}

/// The varint length of `n` (prost's own).
fn varint_len(n: usize) -> usize {
    prost::encoding::encoded_len_varint(n as u64)
}

/// A path a block crosses, with the bytes the largest legal block at median `m` takes on it, header included.
struct Path {
    name: &'static str,
    bytes: u128,
}

/// The three paths of DW-553 at median `m`: (a) a sync stream item, (b) a push body, (c) a fetch answer.
fn paths(m: u128) -> [Path; 3] {
    let e = expansion();
    let b = max_block_bytes(m);
    let header = RPC_RESPONSE_HEADER_BYTES as u128;
    // (a) `sync_agc_blocks` streams one `proto::core::AgcBlock` per item, one item a frame: payments scaled by their worst expansion, the lists' elements'
    // framing on top, the header (maximal `pow_data`) and coinbase once, the RPC header last.
    let payments = (b * e.pay_proto as u128).div_ceil(e.pay_wire as u128);
    let items = m3_block_budget(m).div_ceil(e.min_item as u128) * 6;
    let sync_item = payments + items + e.fixed_proto as u128 + header;
    // (b) `push_agc_block` carries the binary block as `bytes block` of a request: the block, a maximal header on top of it, the field's tag and length.
    let push_body = b + e.fixed_wire as u128 + 1 + 5 + header;
    // (c) `fetch_agc_payments` answers `repeated bytes payments`: at most `B / pay_wire` of them, each its bytes plus a tag and a length varint.
    let n = b / e.pay_wire as u128;
    let fetch_answer = n * (e.pay_wire + 1 + varint_len(e.pay_wire)) as u128 + header;
    [
        Path { name: "the sync stream item (method 4, one protobuf AgcBlock a frame)", bytes: sync_item },
        Path { name: "the push body (method 8, `bytes block` of a request)", bytes: push_body },
        Path { name: "the fetch answer (method 6, `repeated bytes payments`)", bytes: fetch_answer },
    ]
}

/// The largest `m` in `[lo, hi)` for which `fits` holds, given that it holds at `lo` and not at `hi` and is monotone.
fn largest_fitting(mut lo: u128, mut hi: u128, fits: impl Fn(u128) -> bool) -> u128 {
    assert!(fits(lo), "the search starts from a median that fits");
    assert!(!fits(hi), "the search ends at a median that does not");
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if fits(mid) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

const DW_553: &str = "DW-553 trigger: build the chunked transport (stream a block in frames, or a per-protocol frame cap; the founder picks the shape)";

/// ⭐ **T2: the frame tripwire (extends Story 16.5).** The largest block the chain permits at a median fits the RPC frame, on every path it crosses, up to
/// a median `T` far above any the launch can reach; this FAILS the day a reachable median's largest block no longer fits (it names the path and DW-553).
#[test]
fn story_16_16_the_largest_legal_block_fits_the_frame_up_to_a_median_the_launch_cannot_reach() {
    // The headroom policy, the ONE literal-shaped figure of this test: how many times the launch median must be able to grow before the frame binds.
    // At `SURGE_FACTOR` x per long-term window the effective median can grow SURGE_FACTOR-fold a window (`phase1_math::effective_median`), so a launch floor that
    // already sat at `T / SURGE_FACTOR` would leave exactly one window of warning; two full surge windows is the least warning worth having, and it is
    // computed from the constant, so a re-derived surge factor re-derives the policy, never below the literal floor of 100 just below (Story 17.28).
    const REQUIRED_HEADROOM: u128 = SURGE_FACTOR * SURGE_FACTOR;
    // Story 17.28 (D-919 item 1; D-920 Q2, derive AND floor): a POLICY figure carried over from the factor 10 (10 x 10), NOT derived from the constant. Lowering
    // the factor to 3 drops the derived policy to 9; the demanded headroom must not fall with it (D-838 item 5), so the test requires the larger of the two.
    const HEADROOM_AT_FACTOR_10: u128 = 100;
    let required_headroom = REQUIRED_HEADROOM.max(HEADROOM_AT_FACTOR_10);
    // DW-553's own human trigger, pinned as the ledger states it (`deferred-work.md`, DW-553 `reason`): "effective median on any public network passes 1 MiB".
    const DW_553_HUMAN_TRIGGER_MEDIAN: u128 = 1024 * 1024;
    // Story 16.5's pinned `FRAME_SAFE_MEDIAN` (`story_16_5.rs`, wire bytes alone): the figure this test must not contradict. NOT a definition here.
    const STORY_16_5_FRAME_SAFE_MEDIAN: u128 = 3 * 1024 * 1024;
    // The response-header allowance, pinned from `comms/core/src/protocol/rpc/mod.rs` `max_response_payload_size` (a private `const fn`: 4 field ids,
    // 3 u32 varints and the payload length varint, 24 B), as Story 16.5 pinned the messaging frame.
    assert_eq!(RPC_RESPONSE_HEADER_BYTES, 24, "the RPC response-header allowance moved: re-derive it from comms/core/src/protocol/rpc/mod.rs:41-49");
    assert_eq!(FETCH_RESPONSE_CAP_BYTES, RPC_MAX_FRAME_SIZE - 24, "the fetch answer cap is a frame's payload");

    let frame = RPC_MAX_FRAME_SIZE as u128;
    let e = expansion();
    eprintln!(
        "story_16_16 T1: fixture {} B wire / {} B proto ({} payments of {} B); payment element {} B proto typical, {} B worst vs {} B wire; fixed proto {} B, fixed wire {} B, min item {} B",
        e.fixture_wire, e.fixture_proto, e.fixture_payments, e.pay_wire, e.pay_proto_typical, e.pay_proto, e.pay_wire, e.fixed_proto, e.fixed_wire, e.min_item
    );
    let fits = |m: u128| paths(m).iter().all(|p| p.bytes <= frame);
    let first_failure = |m: u128| paths(m).into_iter().find(|p| p.bytes > frame).map(|p| p.name).unwrap_or("none");

    // (a) the tripwire median T: monotone search, T fits and T + 1 does not.
    let t = largest_fitting(MEDIAN_FLOOR_BYTES, BLOCK_CEILING_BYTES, fits);
    assert!(fits(t) && !fits(t + 1), "T is the largest fitting median");
    // the ceiling block is far over the frame: transport must change before the median gets there
    assert!(!fits(BLOCK_CEILING_BYTES), "the ceiling block does not fit one frame ({})", first_failure(BLOCK_CEILING_BYTES));
    // and the relay's own bound on a fetch's ids is the block ceiling's
    let each = e.pay_wire as u128;
    assert_eq!(BLOCK_CEILING_BYTES / each, max_payments_per_block().expect("a payment has a wire size") as u128, "the fetch path's payment count at the ceiling is the relay's bound");

    // it agrees with Story 16.5 (wire bytes alone: the largest median whose maximum block fits the frame) and cannot contradict it
    let wire_safe = largest_fitting(MEDIAN_FLOOR_BYTES, BLOCK_CEILING_BYTES, |m| max_block_bytes(m) <= frame);
    assert!(wire_safe >= STORY_16_5_FRAME_SAFE_MEDIAN, "Story 16.5's pinned frame-safe median {STORY_16_5_FRAME_SAFE_MEDIAN} is above what the frame carries in wire bytes ({wire_safe})");
    assert!(t <= wire_safe, "the protobuf and RPC overhead can only lower the median that fits ({t} > {wire_safe})");
    let slack = paths(wire_safe).iter().map(|p| p.bytes.saturating_sub(max_block_bytes(wire_safe))).max().expect("three paths").div_ceil(2);
    assert!(
        t >= STORY_16_5_FRAME_SAFE_MEDIAN - slack,
        "T ({t}) is below Story 16.5's {STORY_16_5_FRAME_SAFE_MEDIAN} by more than the derived overhead at that size ({slack}): {}",
        first_failure(STORY_16_5_FRAME_SAFE_MEDIAN)
    );

    // (b) the launch: the floor, and the highest median the first window can reach (SURGE_FACTOR x the long-term median, at least the floor), fit on every path.
    for m in [MEDIAN_FLOOR_BYTES, SURGE_FACTOR * MEDIAN_FLOOR_BYTES] {
        for p in paths(m) {
            assert!(
                p.bytes <= frame,
                "{} carries {} B for the largest block at median {m}, over the {frame} B frame. {DW_553}",
                p.name,
                p.bytes
            );
        }
    }

    // (c) every relay kind (and the term chunk, awards and Foundation bounds among them) fits one frame alone: a request is `kind` (1 + 5) and `wire` (1 + 5).
    let mut seen = 0;
    for kind in 0..=255u32 {
        if let Some(bound) = max_wire_bytes(kind) {
            seen += 1;
            assert!(bound + 12 + RPC_RESPONSE_HEADER_BYTES <= RPC_MAX_FRAME_SIZE, "relay kind {kind}: an item of {bound} B no longer fits one RPC frame with its request framing. {DW_553}");
        }
    }
    for kind in [KIND_PAYMENT, KIND_AWARD, KIND_FOUNDATION, KIND_TERM_CHUNK] {
        assert!(max_wire_bytes(kind).is_some(), "kind {kind} is a relay kind: the scan above is not vacuous for it");
    }
    assert!(seen >= 7, "the scan found {seen} relay kinds, fewer than the seven the node defines");

    // (d) the headroom: how many times the launch median can grow before the tripwire fires.
    let headroom = t / MEDIAN_FLOOR_BYTES;
    eprintln!(
        "story_16_16 T2: T = {t} B of median ({} MiB); headroom over the floor {headroom}x ({}x over the first window's top, {} B); required {required_headroom}x (derived {REQUIRED_HEADROOM}x, floor {HEADROOM_AT_FACTOR_10}x); wire-only median {wire_safe}; slack {slack}",
        t as f64 / 1_048_576.0,
        t / (SURGE_FACTOR * MEDIAN_FLOOR_BYTES),
        SURGE_FACTOR * MEDIAN_FLOOR_BYTES
    );
    assert!(
        headroom >= required_headroom,
        "the frame binds at a median of {t} B, only {headroom}x the floor ({MEDIAN_FLOOR_BYTES} B); {required_headroom}x is required (two full surge windows, {REQUIRED_HEADROOM}x, and at least the {HEADROOM_AT_FACTOR_10}x carried over from the factor 10). First to fail above T: {}. {DW_553}",
        first_failure(t + 1)
    );

    // (e) DW-553's own trigger fires first: the human trigger (a 1 MiB median) is at most half of T, so the ledger's warning comes before this test does.
    assert!(
        t >= 2 * DW_553_HUMAN_TRIGGER_MEDIAN,
        "T ({t}) is under twice DW-553's own 1 MiB trigger: the ledger's human warning would no longer come first. {DW_553}"
    );
}

/// The tripwire is not a number: a larger frame moves `T` with it, and a larger block ceiling cannot move it past the frame (the search is over the
/// constants). Exercised on the model's own arithmetic: the maximal block of the tripwire median, in every path, is at most the frame, and one byte of median
/// more is over it on at least one.
#[test]
fn story_16_16_the_tripwire_median_is_the_edge_of_the_frame_on_exactly_the_binding_path() {
    let frame = RPC_MAX_FRAME_SIZE as u128;
    let t = largest_fitting(MEDIAN_FLOOR_BYTES, BLOCK_CEILING_BYTES, |m| paths(m).iter().all(|p| p.bytes <= frame));
    assert!(paths(t).iter().all(|p| p.bytes <= frame));
    let over: Vec<_> = paths(t + 1).into_iter().filter(|p| p.bytes > frame).map(|p| p.name).collect();
    assert!(!over.is_empty(), "one byte of median more must break at least one path");
    // the sync stream item (protobuf, with a maximal header) is the binding one: the answer a block is least likely to survive
    assert!(over.iter().any(|n| n.contains("sync stream item")), "the binding path is the sync stream item, not {over:?}");
}

// ================================================================================================================================
// Part 2: the fetch path
// ================================================================================================================================

/// A driver that serves a map of blocks (heights to blocks) and COUNTS every whole-block read.
struct CountingDriver {
    blocks: Mutex<BTreeMap<u64, AgcBlock>>,
    reads: AtomicUsize,
    bans: Option<Arc<BanPolicy>>,
    /// When set, `block_bytes_at` fails (after counting the call): a driver fault.
    fail_reads: std::sync::atomic::AtomicBool,
    /// When set, `block_bytes_at` answers `None` while `hash_at` still names the block: a kept-block gap (counted like any read).
    hide_bytes: std::sync::atomic::AtomicBool,
}

impl CountingDriver {
    fn new(blocks: impl IntoIterator<Item = AgcBlock>) -> Arc<Self> {
        Self::with_bans(blocks, None)
    }

    fn with_bans(blocks: impl IntoIterator<Item = AgcBlock>, bans: Option<Arc<BanPolicy>>) -> Arc<Self> {
        Arc::new(Self { blocks: Mutex::new(blocks.into_iter().map(|b| (b.header.height, b)).collect()), reads: AtomicUsize::new(0), bans, fail_reads: Default::default(), hide_bytes: Default::default() })
    }

    fn reads(&self) -> usize {
        self.reads.load(Ordering::SeqCst)
    }
}

fn unavailable<T>() -> Result<T, DriverError> {
    Err(DriverError::Unavailable("stub".into()))
}

impl ChainModelDriver for CountingDriver {
    fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
        Ok(self.blocks.lock().unwrap().values().last().map(|b| DrivenTip { height: b.header.height, hash: b.hash_for_network(NET) }))
    }

    fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
        unavailable()
    }

    fn apply_block_bytes(&self, _bytes: Vec<u8>) -> Result<DrivenBlock, DriverError> {
        unavailable()
    }

    fn choose_fork_bytes(&self, _f: u64, _b: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
        unavailable()
    }

    fn reorg_or_restore_bytes(&self, _f: u64, _n: Vec<Vec<u8>>, _o: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
        unavailable()
    }

    fn build_template(&self, _c: Vec<u8>, _h: usize) -> Result<DrivenTemplate, DriverError> {
        unavailable()
    }

    fn health(&self) -> Result<DriverHealth, DriverError> {
        unavailable()
    }

    fn hash_at(&self, height: u64) -> Result<Option<FixedHash>, DriverError> {
        Ok(self.blocks.lock().unwrap().get(&height).map(|b| b.hash_for_network(NET)))
    }

    fn block_bytes_at(&self, height: u64) -> Result<Option<Vec<u8>>, DriverError> {
        self.reads.fetch_add(1, Ordering::SeqCst);
        if self.fail_reads.load(Ordering::SeqCst) {
            return Err(DriverError::Unavailable("a failing read".into()));
        }
        if self.hide_bytes.load(Ordering::SeqCst) {
            return Ok(None);
        }
        Ok(self.blocks.lock().unwrap().get(&height).map(|b| b.to_bytes().unwrap()))
    }

    fn ban_policy(&self) -> Option<Arc<BanPolicy>> {
        self.bans.clone()
    }
}

/// A refusal, readable in a failure message (an `RpcStatus` Debug prints its details as bytes).
#[derive(Debug)]
struct Refusal {
    code: RpcStatusCode,
    details: String,
}

/// The real server called in process, with the driver it reads through.
/// Story 4.7: the relay secret the rigs' services keep (so a test can derive a block's nonce).
const RIG_SECRET: u64 = 0x16_16;

struct Rig {
    service: AgcSyncRpcService,
    mock: RpcRequestMock,
    driver: Arc<CountingDriver>,
}

fn node(b: u8) -> NodeId {
    NodeId::try_from(&vec![b; NodeId::byte_size()][..]).expect("a node id")
}

fn peer_bytes(b: u8) -> Vec<u8> {
    node(b).as_bytes().to_vec()
}

impl Rig {
    fn new(driver: Arc<CountingDriver>, configure: impl FnOnce(AgcSyncRpcService) -> AgcSyncRpcService) -> Self {
        // Story 4.7 (mechanical, the ids only): the service knows its network and keeps a KNOWN relay secret, so the salted id of a fixture payment can be worked
        // out here (`salted`). Every budget assertion below is unchanged.
        let service = configure(AgcSyncRpcService::new(Some(driver.clone() as Arc<dyn ChainModelDriver>)).with_network(NET).with_relay_secret(RIG_SECRET));
        Self { service, mock: RpcRequestMock::new(create_peer_manager()), driver }
    }

    /// Story 4.7: the nonce and the salted ids this service announces the block `(height, hash)` under, for the fixture payments named by nullifier (an unknown
    /// nullifier, or a block the driver does not hold, gets an id nobody holds).
    fn salted(&self, height: u64, hash: FixedHash, ids: &[Field]) -> (u64, Vec<ShortId>) {
        let block = self.driver.blocks.lock().unwrap().get(&height).cloned().filter(|b| hash_of(b) == hash);
        let Some(block) = block else { return (0, vec![[0; 8]; ids.len()]) };
        let announced = AnnouncedBlock::new(block.clone(), NET, nonce_seed(RIG_SECRET, &hash)).unwrap();
        let key = announced.key();
        let by_nullifier = |f: &Field| {
            block
                .body
                .payments
                .iter()
                .find(|p| &p.nullifier == f)
                .map_or([0; 8], |p| salted_short_id(NET, &key, &p.transaction_id_for_network(NET).unwrap()))
        };
        (announced.nonce(), ids.iter().map(by_nullifier).collect())
    }

    /// One fetch of `ids` from `height`/`hash`, as `peer` (a byte, so two peers are two node ids).
    async fn fetch(&self, peer: u8, height: u64, hash: FixedHash, ids: &[Field]) -> Result<Vec<Vec<u8>>, Refusal> {
        let (nonce, short_ids) = self.salted(height, hash, ids);
        let msg = fetch_request(height, hash, FetchByShortIds { nonce, short_ids }.to_bytes().unwrap());
        self.service
            .fetch_agc_payments(self.mock.request_with_context(node(peer), msg))
            .await
            .map(|r| r.into_message().payments)
            .map_err(|e| Refusal { code: e.as_status_code(), details: e.details().to_string() })
    }
}

/// A block of three payments and its first payment's short id; the same block at other heights (a driver does not check the work, and the service
/// decodes and indexes what it reads, so each height is a distinct `(height, hash)` over the same payments).
fn fixture() -> &'static (AgcBlock, Vec<Field>) {
    static F: OnceLock<(AgcBlock, Vec<Field>)> = OnceLock::new();
    F.get_or_init(|| {
        let block = mined_block_of(3);
        let ids = block.body.payments.iter().map(PaymentTransaction::short_id).collect();
        (block, ids)
    })
}

fn at_height(block: &AgcBlock, height: u64) -> AgcBlock {
    let mut b = block.clone();
    b.header.height = height;
    b
}

fn hash_of(block: &AgcBlock) -> FixedHash {
    block.hash_for_network(NET)
}

fn read_len(block: &AgcBlock) -> u64 {
    block.to_bytes().unwrap().len() as u64
}

/// ⭐ The fetch constants are chosen BY RELATION to the constants they depend on, so a re-derived block ceiling, relay round count or relay queue
/// cannot leave an honest relay meeting its own budget (Story 16.16, DW-519). (Here and not in `push_slots.rs`: naming the relay's constants outside
/// the guard's allowlist trips Story 2.6c's live-path guard, DW-848.)
#[test]
fn story_16_16_the_fetch_budget_is_chosen_by_relation_to_what_an_honest_relay_needs() {
    assert!(u128::from(FETCH_WINDOW_BYTES) >= BLOCK_CEILING_BYTES, "one honest miss of the largest legal block always fits the window");
    assert!(
        FETCH_WINDOW_BYTES <= 4 * MAX_AGC_SYNC_RESPONSE_BYTES,
        "the bytes bound a peer's reads to a small multiple of one sync request's (the header window's own bound)"
    );
    assert!(
        FETCH_WINDOW_REQUESTS >= 2 * u64::from(MAX_RELAY_FETCH_ROUNDS) * BLOCK_QUEUE_CAP as u64,
        "an honest relay asks at most MAX_RELAY_FETCH_ROUNDS rounds for each of BLOCK_QUEUE_CAP announced blocks, twice over"
    );
    assert!(FETCH_HIT_UNIT_BYTES >= 1 && FETCH_HIT_UNIT_BYTES * FETCH_WINDOW_REQUESTS < FETCH_WINDOW_BYTES, "hits alone never spend the byte budget before the request budget");
}

/// The refusal in `r`, or a panic that does not print the payments an unexpected success carried.
fn refused(r: Result<Vec<Vec<u8>>, Refusal>, what: &str) -> Refusal {
    match r {
        Err(e) => e,
        Ok(v) => panic!("{what}: expected a refusal, but {} payments were served", v.len()),
    }
}

fn why(e: &Refusal) -> String {
    format!("{:?}: {}", e.code, e.details)
}

fn retry_later(e: &Refusal) -> bool {
    e.details.contains("retry later")
}

/// ⭐ (a) **The DW-519 shape.** One id asked at alternating heights re-read and re-indexed a whole block per request (a ONE-block cache). Now the cache holds
/// `FETCH_CACHE_SLOTS` blocks: 40 requests alternating between two heights read each block once.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_alternating_heights_read_each_block_once_not_once_per_request() {
    let (block, ids) = fixture();
    let (a, b) = (at_height(block, 1), at_height(block, 2));
    let rig = Rig::new(CountingDriver::new([a.clone(), b.clone()]), |s| s);
    for i in 0..40 {
        let target = if i % 2 == 0 { &a } else { &b };
        let got = rig.fetch(1, target.header.height, hash_of(target), &ids[..1]).await.expect("served");
        assert_eq!(got.len(), 1, "request {i} is answered");
    }
    assert_eq!(rig.driver.reads(), 2, "40 alternating requests read {} blocks, exactly the 2 distinct ones", rig.driver.reads());
}

/// The cache is bounded and least-recently-used: reads equal the distinct `(height, hash)` pairs up to the cache size, and a pair pushed out is read again.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_the_cache_holds_its_slots_and_drops_the_least_recently_used() {
    let (block, ids) = fixture();
    let blocks: Vec<_> = (1..=(FETCH_CACHE_SLOTS as u64 + 1)).map(|h| at_height(block, h)).collect();
    let rig = Rig::new(CountingDriver::new(blocks.clone()), |s| s);
    // exactly the cache's size, cycled: each read once
    for round in 0..3 {
        for b in &blocks[..FETCH_CACHE_SLOTS] {
            rig.fetch(1, b.header.height, hash_of(b), &ids[..1]).await.expect("served");
        }
        assert_eq!(rig.driver.reads(), FETCH_CACHE_SLOTS, "round {round}: a working set the size of the cache is read once");
    }
    // LRU, not FIFO: the cycle left the order 0, 1, 2, 3 (oldest first). TOUCH the oldest (a hit: no read), so it is now the newest and block 1 the oldest.
    rig.fetch(1, blocks[0].header.height, hash_of(&blocks[0]), &ids[..1]).await.expect("served");
    assert_eq!(rig.driver.reads(), FETCH_CACHE_SLOTS, "the touch is a hit");
    // one more height pushes out the least recently used, which is now block 1 and NOT the touched block 0 (a FIFO would drop block 0)
    let extra = &blocks[FETCH_CACHE_SLOTS];
    rig.fetch(1, extra.header.height, hash_of(extra), &ids[..1]).await.expect("served");
    assert_eq!(rig.driver.reads(), FETCH_CACHE_SLOTS + 1);
    rig.fetch(1, blocks[0].header.height, hash_of(&blocks[0]), &ids[..1]).await.expect("served");
    assert_eq!(rig.driver.reads(), FETCH_CACHE_SLOTS + 1, "the touched entry survived: still a hit");
    rig.fetch(1, blocks[1].header.height, hash_of(&blocks[1]), &ids[..1]).await.expect("served");
    assert_eq!(rig.driver.reads(), FETCH_CACHE_SLOTS + 2, "the untouched next-oldest entry was the one dropped: a miss");
    assert!(u128::from(FETCH_CACHE_BYTES) >= BLOCK_CEILING_BYTES, "one block at the ceiling always fits the cache's byte bound");
}

/// ⭐ (b) + (c) **Many heights, one peer: the window.** A peer asking one id at more distinct heights than the cache holds makes a miss each time; when its
/// byte budget is spent the next request is refused "retry later" BEFORE any block read, and another peer is served.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_a_peer_asking_at_many_heights_is_refused_retry_later_before_any_read_and_another_peer_is_served() {
    let (block, ids) = fixture();
    let blocks: Vec<_> = (1..=(FETCH_CACHE_SLOTS as u64 + 8)).map(|h| at_height(block, h)).collect();
    let len = read_len(&blocks[0]);
    assert!(blocks.iter().all(|b| read_len(b) == len), "every height's block is read at one length");
    let misses_allowed = 3u64;
    let rig = Rig::new(CountingDriver::new(blocks.clone()), |s| s.with_fetch_window(Duration::from_secs(3600), misses_allowed * len, 1_000));
    let mut refused_at = None;
    for i in 0..(10 * blocks.len()) {
        let b = &blocks[i % blocks.len()];
        match rig.fetch(1, b.header.height, hash_of(b), &ids[..1]).await {
            Ok(_) => {},
            Err(e) => {
                assert!(retry_later(&e), "a spent window is `retry later`, not a verdict: {}", why(&e));
                assert_ne!(e.code, RpcStatusCode::Forbidden, "no ban");
                refused_at = Some(i);
                break;
            },
        }
    }
    let refused_at = refused_at.expect("the window must be spent by a peer that keeps missing");
    assert_eq!(rig.driver.reads(), misses_allowed as usize, "the reads stop at the window's budget ({refused_at} requests answered)");
    // NO further block read for the spent peer
    for i in 0..5 {
        let b = &blocks[i % blocks.len()];
        let e = refused(rig.fetch(1, b.header.height, hash_of(b), &ids[..1]).await, "a spent window");
        assert!(retry_later(&e), "{}", why(&e));
    }
    assert_eq!(rig.driver.reads(), misses_allowed as usize, "a refused request reads no block");
    // another peer is unaffected by the first one's spent window
    let b = &blocks[0];
    let got = rig.fetch(2, b.header.height, hash_of(b), &ids[..1]).await.expect("peer 2 is served");
    assert_eq!(got.len(), 1);
}

/// (b') the request budget alone also spends a window (a peer of tiny hits).
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_the_request_count_spends_a_window_too() {
    let (block, ids) = fixture();
    let a = at_height(block, 1);
    let rig = Rig::new(CountingDriver::new([a.clone()]), |s| s.with_fetch_window(Duration::from_secs(3600), u64::MAX / 2, 5));
    for _ in 0..5 {
        rig.fetch(1, 1, hash_of(&a), &ids[..1]).await.expect("within the request budget");
    }
    let e = refused(rig.fetch(1, 1, hash_of(&a), &ids[..1]).await, "the sixth request");
    assert!(retry_later(&e), "{}", why(&e));
    assert_eq!(rig.driver.reads(), 1, "the repeated asks were cache hits");
    rig.fetch(2, 1, hash_of(&a), &ids[..1]).await.expect("another peer's window is its own");
}

/// Story 16.16 review: a driver failure is not free. A peer whose requests make the chain model fail on the block read is charged a request and a unit each
/// time, so it meets its window like any other.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_a_failing_block_read_is_charged_and_spends_the_window() {
    let (block, ids) = fixture();
    let a = at_height(block, 1);
    let driver = CountingDriver::new([a.clone()]);
    driver.fail_reads.store(true, Ordering::SeqCst);
    let rig = Rig::new(driver, |s| s.with_fetch_window(Duration::from_secs(3600), 100 * FETCH_HIT_UNIT_BYTES, 3));
    for i in 0..3 {
        let e = refused(rig.fetch(1, 1, hash_of(&a), &ids[..1]).await, "a failing read");
        assert!(!retry_later(&e), "request {i} fails on the read: {}", why(&e));
    }
    let left = rig.service.fetch_windows().remaining(&peer_bytes(1), Instant::now());
    assert_eq!((left.requests, 100 * FETCH_HIT_UNIT_BYTES - left.bytes), (0, 3 * FETCH_HIT_UNIT_BYTES), "each failure charged a request and a unit");
    let e = refused(rig.fetch(1, 1, hash_of(&a), &ids[..1]).await, "a spent window");
    assert!(retry_later(&e), "{}", why(&e));
    assert_eq!(rig.driver.reads(), 3, "the fourth request reads nothing");
}

/// Story 16.16 review: a block the node cannot read (a kept-block gap: `hash_at` names it, `block_bytes_at` answers `None`) is not free either. Each such request is
/// charged a request and a unit, so a peer asking for it meets its window, and the refused request reads nothing.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_a_block_the_node_does_not_hold_is_charged_and_spends_the_window() {
    let (block, ids) = fixture();
    let a = at_height(block, 1);
    let driver = CountingDriver::new([a.clone()]);
    driver.hide_bytes.store(true, Ordering::SeqCst);
    let rig = Rig::new(driver, |s| s.with_fetch_window(Duration::from_secs(3600), 100 * FETCH_HIT_UNIT_BYTES, 3));
    for i in 0..3 {
        let e = refused(rig.fetch(1, 1, hash_of(&a), &ids[..1]).await, "an unheld block");
        assert!(!retry_later(&e), "request {i} is refused as not held, not as a spent window: {}", why(&e));
    }
    let left = rig.service.fetch_windows().remaining(&peer_bytes(1), Instant::now());
    assert_eq!((left.requests, 100 * FETCH_HIT_UNIT_BYTES - left.bytes), (0, 3 * FETCH_HIT_UNIT_BYTES), "each charged a request and a unit");
    let e = refused(rig.fetch(1, 1, hash_of(&a), &ids[..1]).await, "a spent window");
    assert!(retry_later(&e), "{}", why(&e));
    assert_eq!(rig.driver.reads(), 3, "the fourth request reads nothing");
}

/// Story 16.16 review: the cache's BYTE bound is applied to what a miss READ, through the service. With a bound of one block's read length plus a little,
/// two cached blocks cannot both stay (the oldest goes though slots are spare), and with the bound at two blocks' length both stay.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_the_service_counts_the_bytes_a_miss_read_against_the_cache_bound() {
    let (block, ids) = fixture();
    let (a, b) = (at_height(block, 1), at_height(block, 2));
    let len = read_len(&a);
    assert_eq!(len, read_len(&b), "the two fixture blocks read the same length");
    assert!(FETCH_CACHE_SLOTS > 2);
    async fn ask(rig: &Rig, x: &AgcBlock, ids: &[Field]) {
        rig.fetch(1, x.header.height, hash_of(x), &ids[..1]).await.expect("served");
    }
    // bound just over one block: A then B leaves only B, so A is a miss again
    let rig = Rig::new(CountingDriver::new([a.clone(), b.clone()]), |s| s.with_fetch_cache_bytes(len + 1));
    ask(&rig, &a, ids).await;
    ask(&rig, &b, ids).await;
    assert_eq!(rig.driver.reads(), 2);
    ask(&rig, &b, ids).await;
    assert_eq!(rig.driver.reads(), 2, "the newest stays");
    ask(&rig, &a, ids).await;
    assert_eq!(rig.driver.reads(), 3, "the oldest was dropped to fit the byte bound: a miss");
    // bound of two blocks: both stay
    let rig = Rig::new(CountingDriver::new([a.clone(), b.clone()]), |s| s.with_fetch_cache_bytes(2 * len));
    ask(&rig, &a, ids).await;
    ask(&rig, &b, ids).await;
    ask(&rig, &a, ids).await;
    ask(&rig, &b, ids).await;
    assert_eq!(rig.driver.reads(), 2, "exactly the bound is kept");
}

/// ⭐ (d) **A tiny request cannot cost a whole block.** A miss charges the block's read length (what the node read), a hit only a small fixed unit.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_a_miss_charges_the_blocks_read_length_and_a_hit_a_small_fixed_unit() {
    let (block, ids) = fixture();
    let a = at_height(block, 1);
    let len = read_len(&a);
    assert!(len > FETCH_HIT_UNIT_BYTES, "the fixture block ({len} B) is larger than a hit's unit, or the difference shows nothing");
    let budget = 100 * len;
    let rig = Rig::new(CountingDriver::new([a.clone()]), |s| s.with_fetch_window(Duration::from_secs(3600), budget, 1_000));
    let windows = rig.service.fetch_windows();
    let left = |rig: &Rig| windows.remaining(&peer_bytes(1), Instant::now());
    assert_eq!(left(&rig).bytes, budget);
    rig.fetch(1, 1, hash_of(&a), &ids[..1]).await.expect("a miss");
    let after_miss = left(&rig);
    assert_eq!(budget - after_miss.bytes, len, "one ID asked, one WHOLE block read: the charge is the block's read length");
    assert_eq!(after_miss.requests, 999);
    rig.fetch(1, 1, hash_of(&a), &ids[..1]).await.expect("a hit");
    let after_hit = left(&rig);
    assert_eq!(after_miss.bytes - after_hit.bytes, FETCH_HIT_UNIT_BYTES, "a hit charges the fixed unit only");
    assert_eq!(after_hit.requests, 998);
    assert_eq!(rig.driver.reads(), 1);
}

/// (e) **The response cap.** An answer that would exceed the cap is refused by name, never truncated into something that looks complete.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_an_answer_over_the_response_cap_is_refused_by_name_not_truncated() {
    let (block, ids) = fixture();
    let a = at_height(block, 1);
    let each = PAIR_WIRE_LEN;
    let element = each + 1 + varint_len(each);
    // a cap that holds two payments' elements and not three (a lowered cap, so no 6 MiB block is built)
    let rig = Rig::new(CountingDriver::new([a.clone()]), |s| s.with_fetch_limits(2 * element));
    let two = rig.fetch(1, 1, hash_of(&a), &ids[..2]).await.expect("two payments fit the cap");
    assert_eq!(two.len(), 2);
    assert!(two.iter().all(|p| p.len() == each), "each payment is whole");
    let e = refused(rig.fetch(1, 1, hash_of(&a), &ids[..3]).await, "three payments over the cap");
    assert!(e.details.contains("response cap"), "refused by name: {}", why(&e));
    // the request's own bound is unchanged: more ids than a block can hold is still refused as before
    let too_many = vec![small(1); max_payments_per_block().unwrap() + 1];
    let e = refused(rig.fetch(1, 1, hash_of(&a), &too_many).await, "a request longer than a block can be");
    assert_eq!(e.code, RpcStatusCode::BadRequest);
    // at the real cap, a real block's answer fits (the default service is not lowered)
    let rig = Rig::new(CountingDriver::new([a.clone()]), |s| s);
    assert_eq!(rig.fetch(1, 1, hash_of(&a), &ids).await.expect("the whole block's payments").len(), ids.len());
}

/// (g) **The order: a banned peer is refused first** (ban, then budget, then work). A banned peer whose window is also spent is told it is banned, is not
/// charged, and no block is read; an unbanned peer is untouched.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_a_banned_peer_is_refused_before_the_budget_is_read() {
    let (block, ids) = fixture();
    let a = at_height(block, 1);
    let bans = Arc::new(BanPolicy::new());
    let driver = CountingDriver::with_bans([a.clone()], Some(bans.clone()));
    let rig = Rig::new(driver, |s| s.with_fetch_window(Duration::from_secs(3600), 1, 1));
    // peer 1's window is spent (one request of the one allowed), and then peer 1 is banned
    rig.service.fetch_windows().charge(&peer_bytes(1), 10, Instant::now());
    assert!(rig.service.fetch_windows().remaining(&peer_bytes(1), Instant::now()).is_spent());
    assert!(bans.report(&peer_bytes(1), FaultClass::BadProofOfWork), "the fault bans");
    let before = rig.service.fetch_windows().remaining(&peer_bytes(1), Instant::now());
    let e = refused(rig.fetch(1, 1, hash_of(&a), &ids[..1]).await, "banned");
    assert_eq!(e.code, RpcStatusCode::Forbidden, "the ban answers before the budget does: {}", why(&e));
    assert!(!retry_later(&e));
    assert_eq!(rig.service.fetch_windows().remaining(&peer_bytes(1), Instant::now()), before, "a refused request is not charged");
    assert_eq!(rig.driver.reads(), 0, "and reads nothing");
    // an unbanned peer is served
    rig.fetch(2, 1, hash_of(&a), &ids[..1]).await.expect("peer 2 is not banned");
}

// ---- (f) the honest leg: a cold receiver's rebuild is served within the DEFAULT budget, byte for byte -----------------------------

#[derive(Clone, Default)]
struct SendCheck;

impl PaymentCheck for SendCheck {
    fn set_blocks_per_epoch(&mut self, _blocks_per_epoch: u64) {}

    fn check(&mut self, tx: &PaymentTransaction, _height: u64, roots: &RootWindow, nullifiers: &NullifierSet) -> Result<(), RejectReason> {
        if !roots.contains(&tx.root).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::RootNotInWindow);
        }
        if nullifiers.contains(&tx.nullifier).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::NullifierAlreadySpent);
        }
        Ok(())
    }

    // Story 14.8a made the two-input check REQUIRED on the trait; this stand-in mirrors `check` for it (the honest leg sends one-input payments only).
    fn check_two_input(
        &mut self,
        tx: &crate::validation::payment::TwoInputPayment,
        _height: u64,
        roots: &RootWindow,
        nullifiers: &NullifierSet,
    ) -> Result<(), RejectReason> {
        if !roots.contains(&tx.root).map_err(|e| RejectReason::Internal(e.to_string()))? {
            return Err(RejectReason::RootNotInWindow);
        }
        for nf in tx.nullifiers() {
            if nullifiers.contains(&nf).map_err(|e| RejectReason::Internal(e.to_string()))? {
                return Err(RejectReason::NullifierAlreadySpent);
            }
        }
        Ok(())
    }
}

fn status(e: RpcStatus) -> AgcSyncError {
    AgcSyncError::Transport(e.to_string())
}

#[async_trait]
impl AgcSyncPeer for Rig {
    async fn tip(&self) -> Result<Option<(u64, FixedHash)>, AgcSyncError> {
        unreachable!("the honest leg rebuilds blocks only")
    }

    async fn find_split(&self, _points: Vec<(u64, FixedHash)>) -> Result<Option<u64>, AgcSyncError> {
        unreachable!("the honest leg rebuilds blocks only")
    }

    async fn headers(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlockHeader>, AgcSyncError> {
        let req = self.mock.request_with_context(node(9), AgcSyncHeadersRequest { start_height, count });
        let mut rx = self.service.sync_agc_headers(req).await.map_err(status)?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(status)?);
        }
        Ok(out)
    }

    async fn blocks(&self, start_height: u64, count: u64) -> Result<Vec<proto::core::AgcBlock>, AgcSyncError> {
        let req = self.mock.request_with_context(node(9), AgcSyncBlocksRequest { start_height, count });
        let mut rx = self.service.sync_agc_blocks(req).await.map_err(status)?.into_inner();
        let mut out = Vec::new();
        while let Some(item) = rx.recv().await {
            out.push(item.map_err(status)?);
        }
        Ok(out)
    }
}

#[async_trait]
impl AgcCompactTransport for Rig {
    async fn compact_blocks(&self, start_height: u64, count: u64) -> Result<Vec<AgcCompactBlock>, AgcSyncError> {
        let req = self.mock.request_with_context(node(9), AgcSyncBlocksRequest { start_height, count });
        let mut rx = self.service.sync_agc_blocks_compact(req).await.map_err(status)?.into_inner();
        let (mut out, mut bytes) = (Vec::new(), 0u128);
        while let Some(item) = rx.recv().await {
            let m = item.map_err(status)?;
            accept_announcement(&mut out, &mut bytes, count, &m.announcement)?;
        }
        Ok(out)
    }

    async fn fetch_payments(&self, height: u64, hash: FixedHash, request: &FetchByShortIds) -> Result<FetchedPayments, AgcSyncError> {
        let msg: AgcFetchPaymentsRequest = fetch_request(height, hash, request.to_bytes().unwrap());
        let r = self
            .service
            .fetch_agc_payments(self.mock.request_with_context(node(9), msg))
            .await
            .map_err(status)?
            .into_message();
        decode_fetched(request, &r.payments)
    }
}

/// ⭐ (f) **An honest receiver is never refused.** A cold receiver rebuilds an announced block by fetching every payment (the compact path of Story 4.5), and
/// then asks `MAX_RELAY_FETCH_ROUNDS` more rounds for the same block, as an honest rebuild whose first round did not match `body_root` would: every
/// answer is served, whole, by the DEFAULT budget, the rebuilt block is byte for byte the block that was mined, and the budget is far from spent.
#[tokio::test(flavor = "multi_thread")]
async fn story_16_16_an_honest_two_round_rebuild_is_served_within_the_default_budget_byte_for_byte() {
    let block = mined_block_of(8);
    let height = block.header.height;
    let rig = Arc::new(Rig::new(CountingDriver::new([block.clone()]), |s| s));
    let full = rig.blocks(height, 1).await.expect("the full path");
    let pool = Arc::new(Mutex::new(AgcMempool::new(SendCheck)));
    let rebuilt = CompactSyncPeer::new(rig.clone(), pool, NET).blocks(height, 1).await.expect("the compact path");
    assert_eq!(rebuilt, full, "the compact path hands the synchronizer the very block the full path does");
    assert_eq!(AgcBlock::try_from(rebuilt[0].clone()).unwrap().to_bytes().unwrap(), block.to_bytes().unwrap(), "byte for byte the block that was mined");

    let ids: Vec<_> = block.body.payments.iter().map(PaymentTransaction::short_id).collect();
    let wire: Vec<_> = block.body.payments.iter().map(|p| p.to_wire_bytes().unwrap()).collect();
    for round in 0..MAX_RELAY_FETCH_ROUNDS {
        let got = rig.fetch(9, height, hash_of(&block), &ids).await.unwrap_or_else(|e| panic!("round {round} was refused: {}", why(&e)));
        assert_eq!(got, wire, "round {round}: the payments, whole and in the order asked");
    }
    // the budget: the rebuild above and these rounds cost a miss and some hits, nowhere near the window
    let left = rig.service.fetch_windows().remaining(&peer_bytes(9), Instant::now());
    let budget = rig.service.fetch_windows().byte_budget();
    assert!(left.bytes > budget - budget / 8, "an honest rebuild spent {} of {budget} budget bytes", budget - left.bytes);
    assert!(left.requests > 0 && !left.is_spent());
    // an honest relay's whole queue of announced blocks, each fetched in two rounds, fits the request budget
    let rounds = 2 * MAX_RELAY_FETCH_ROUNDS as u64 * BLOCK_QUEUE_CAP as u64;
    assert!(rig.service.fetch_windows().remaining(&peer_bytes(7), Instant::now()).requests >= rounds);
}
