// Copyright 2026. The AggoraCoin Project
//
// Story 16.26: the tests of `digest.rs` over a MOCK CHAIN of real, hash-linked blocks (built here, held in memory, served through a mock `BlockSource`).
// The chain columns are checked against hand-computed literals; the notice rule against the day it must fire on; the cross-check against two nodes that
// agree, lag, differ in a chain and differ in one column.
//   cd node && cargo test --release -p agc_node --lib -- --test-threads=1 digest
use std::path::Path;

use tari_common::configuration::Network;
use tari_core::{
    blocks::{
        agc_block::{AgcBlock, AgcBlockBody, AgcBlockHeader, CoinbaseOutput},
        genesis_block::get_agc_genesis_block,
    },
    validation::payment::{PairCarried, PaymentTransaction, CT_LEN, PAIR_TAG_LEN, PAIR_WIRE_LEN},
};
use tari_common_types::types::FixedHash;
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
use tari_utilities::epoch_time::EpochTime;

use crate::digest::*;

const NET: Network = Network::LocalNet;
/// 2026-11-01 00:00:00 UTC.
const D0: u64 = 20_758;

fn field(n: u64) -> [u8; 32] {
    let mut f = [0u8; 32];
    f[24..].copy_from_slice(&n.to_be_bytes());
    f
}

fn payment(n: u64, epoch: u32, owed: u64) -> PaymentTransaction {
    PaymentTransaction {
        root: field(1),
        nullifier: field(1_000 + n),
        out0: field(2_000_000 + n),
        out1: field(3_000_000 + n),
        epoch,
        city: 3,
        fee: 1_000_000_000,
        owed,
        carried: PairCarried { ct0: [0; CT_LEN], tag0: [0; PAIR_TAG_LEN], ct1: [0; CT_LEN], tag1: [0; PAIR_TAG_LEN], trailer: None },
        proof: well_formed_proof(),
    }
}

/// 512 bytes the codec reads as a proof (nine points as compressed encodings, the rest canonical scalars): not a proof that verifies, which the fold never asks.
fn well_formed_proof() -> Vec<u8> {
    let mut p = vec![0u8; 512];
    for o in [0usize, 32, 64, 96, 128, 160, 192, 224, 448] {
        p[o] = 0x80;
        p[o + 31] = 1;
    }
    p[256 + 31] = 1;
    p
}

/// A chain of real blocks, hash-linked from the network's genesis.
struct Chain {
    blocks: Vec<(Vec<u8>, [u8; 32])>,
    prev: FixedHash,
    n: u64,
    /// The node's own width windows, followed block by block, so a block can be filled to exactly twice the effective median.
    widths: tari_core::chain_storage::block_width::BlockWidthWindows,
}

impl Chain {
    fn new() -> Chain {
        Chain {
            blocks: Vec::new(),
            prev: get_agc_genesis_block(NET).hash_for_network(NET),
            n: 0,
            widths: tari_core::chain_storage::block_width::BlockWidthWindows::in_memory(),
        }
    }

    /// The next block at Unix time `ts` with `payments` payments in epoch `epoch` owing `owed` (nothing is added to the chain).
    fn make(&self, ts: u64, payments: usize, epoch: u32, owed: u64) -> AgcBlock {
        let height = self.blocks.len() as u64 + 1;
        // The tree holds nothing until the first coinbases mature (LocalNet's maturity is 2): a payment before then would spend notes that do not exist,
        // which the fold names as an underflow. The first three blocks of every chain here carry none.
        let payments = if height <= 3 { 0 } else { payments };
        let ps: Vec<PaymentTransaction> = (0..payments as u64).map(|i| payment(self.n + i + 1, epoch, owed)).collect();
        let mut pk = [0u8; 32];
        pk[31] = 1;
        let body = AgcBlockBody { coinbase: Some(CoinbaseOutput::new(pk, [7; 32]).unwrap()), payments: ps, ..Default::default() };
        let header = AgcBlockHeader {
            version: 0,
            height,
            prev_hash: self.prev,
            timestamp: EpochTime::from(ts),
            note_root: [0; 32],
            body_root: body.body_root_for_network(NET, 0).unwrap(),
            pow: ProofOfWork::new(PowAlgorithm::RandomXM),
            nonce: 0,
        };
        AgcBlock { header, body }
    }

    fn commit(&mut self, block: AgcBlock) {
        self.n += block.body.payments.len() as u64;
        self.prev = block.header.hash_for_network(NET);
        let mut h = [0u8; 32];
        h.copy_from_slice(self.prev.as_slice());
        let bytes = block.to_bytes().unwrap();
        self.widths.push(block.header.height, block.fee_weight().unwrap() as u128).unwrap();
        self.blocks.push((bytes, h));
    }

    /// One block at Unix time `ts` with `payments` payments in epoch `epoch` owing `owed`.
    fn push(&mut self, ts: u64, payments: usize, epoch: u32, owed: u64) {
        let block = self.make(ts, payments, epoch, owed);
        self.commit(block);
    }

    /// One block filled as far as the chain allows: as many payments as fit under twice the effective median as of its parent (`max_block_bytes`).
    fn push_max(&mut self, ts: u64) {
        let limit = self.widths.max_block_bytes().unwrap();
        let mut n = (limit / PAIR_WIRE_LEN as u128) as usize;
        while n > 0 && self.make(ts, n, 0, 0).fee_weight().unwrap() as u128 > limit {
            n -= 1;
        }
        self.push(ts, n, 0, 0);
    }

    /// `blocks` blocks on `day` (a day number), one second apart, each with `payments` payments.
    fn day(&mut self, day: u64, blocks: usize, payments: usize) {
        for i in 0..blocks {
            self.push(day * 86_400 + 3_600 + i as u64, payments, 0, 0);
        }
    }

    /// `blocks` blocks on `day`, each as full as allowed.
    fn day_max(&mut self, day: u64, blocks: usize) {
        for i in 0..blocks {
            self.push_max(day * 86_400 + 3_600 + i as u64);
        }
    }
}

/// A node serving a chain (up to `limit` blocks, none below `floor`).
#[derive(Clone)]
struct Mock {
    blocks: Vec<(Vec<u8>, [u8; 32])>,
    limit: usize,
    floor: u64,
    refusals: Option<u64>,
    since: u64,
    unreadable: bool,
    /// A height the route calls too large: not served, named; the blocks after it ARE served (as the real route does).
    too_large: Option<u64>,
}

impl Mock {
    fn new(chain: &Chain) -> Mock {
        Mock { limit: chain.blocks.len(), blocks: chain.blocks.clone(), floor: 0, refusals: Some(0), since: 1_000, unreadable: false, too_large: None }
    }
}

impl BlockSource for Mock {
    fn describe(&self) -> String {
        "mock".to_string()
    }

    fn health(&mut self) -> Result<Health, SourceError> {
        if self.unreadable {
            return Err(SourceError::Unreadable("unreadable: add `get_agc_block_range` and `get_agc_chain_health` to `grpc_server_allow_methods`".into()));
        }
        let tip = self.limit as u64;
        Ok(Health {
            tip_height: tip,
            tip_hash: self.blocks.get(self.limit.wrapping_sub(1)).map_or([0; 32], |b| b.1),
            prunes: self.floor > 0,
            pruning_floor: self.floor,
            junk_proof_refusals: self.refusals,
            payments_dropped_without_verification: Some(0),
            counted_since: Some(self.since),
            full_archive_peers: Some(2),
            peers_seen: Some(5),
        })
    }

    fn blocks(&mut self, start: u64, end: u64) -> Result<Page, SourceError> {
        if self.floor > 0 && start < self.floor {
            return Err(SourceError::Pruned { floor: self.floor });
        }
        let mut page = Page { next_height: start, ..Page::default() };
        for h in start..end.min(self.limit as u64 + 1) {
            if self.too_large == Some(h) {
                page.too_large.push(h);
                page.next_height = h + 1;
                continue;
            }
            let (bytes, hash) = self.blocks[h as usize - 1].clone();
            page.blocks.push(SourceBlock { height: h, hash: Some(hash), bytes });
            page.next_height = h + 1;
        }
        Ok(page)
    }
}

fn cfg(out: &Path, now: u64) -> RunConfig {
    RunConfig { network: NET, out: out.to_path_buf(), max_blocks: DEFAULT_MAX_BLOCKS, now }
}

fn at(day: u64) -> u64 {
    day * 86_400 + 43_200
}

fn go(out: &Path, now: u64, a: &mut Mock, b: Option<&mut Mock>) -> RunReport {
    let b: Option<&mut dyn BlockSource> = b.map(|b| b as &mut dyn BlockSource);
    run(&cfg(out, now), a, b).expect("the run")
}

fn history(out: &Path) -> Vec<Vec<String>> {
    let text = std::fs::read_to_string(out.join(HISTORY_FILE)).unwrap_or_default();
    text.lines().skip(1).map(|l| l.split(',').map(str::to_string).collect()).collect()
}

fn col(row: &[String], name: &str) -> String {
    let h = history_header();
    let i = h.split(',').position(|c| c == name).expect("a column");
    row[i].clone()
}

/// A quiet week: seven days of five blocks of two payments each.
fn quiet_week() -> Chain {
    let mut c = Chain::new();
    for d in 0..7 {
        c.day(D0 + d, 5, 2);
    }
    c
}

#[test]
fn the_history_header_is_the_chain_columns_between_the_fixed_ones() {
    let h = history_header();
    let cols: Vec<&str> = h.split(',').collect();
    assert_eq!(&cols[..3], ["date", "network", "cross_check"]);
    assert_eq!(&cols[3..3 + CHAIN_COLUMNS.len()], CHAIN_COLUMNS);
    assert_eq!(cols.last(), Some(&"note"));
}

#[test]
fn dates_round_trip() {
    assert_eq!(date_of(D0), "2026-11-01");
    assert_eq!(day_from_date("2026-11-01"), Some(D0));
    assert_eq!(date_of(0), "1970-01-01");
    assert_eq!(date_of(19_782), "2024-02-29");
    assert_eq!(day_from_date("2024-02-29"), Some(19_782));
    assert_eq!(day_from_date("2026-02-30"), None);
    for d in [0, 59, 60, 365, 11_016, 20_758, 40_000] {
        assert_eq!(day_from_date(&date_of(d)), Some(d));
    }
}

/// The ratio rules are symbols, never literals: the half-window threshold is half the short window, and the projection uses the target block time.
#[test]
fn the_notice_thresholds_are_the_window_symbols() {
    let w = |above, twice| WindowCols {
        short_over_long_max_milli: 0,
        short_over_twice_long: twice,
        above_median_last: above,
        above_median_max: above,
        penalty_burned: 0,
        effective_median_close: 0,
        projected_year_bytes_full: 0,
        projected_year_bytes_pruned: 0,
    };
    let half = phase1_math::SHORT_WINDOW_BLOCKS / 2;
    assert_eq!(notice_reasons(&w(half, false)), vec![], "exactly half is not more than half");
    assert_eq!(notice_reasons(&w(half + 1, false)), vec![NoticeReason::HalfWindowAboveMedian]);
    assert_eq!(notice_reasons(&w(0, true)), vec![NoticeReason::ShortOverTwiceLong]);
    // After Story 1.25 the window is 200 and half of it is 100 (D-817: "more than 100 of the last 200").
    assert_eq!((phase1_math::SHORT_WINDOW_BLOCKS, half), (200, 100));
    assert_eq!(blocks_per_year(), 525_600, "the blocks a year at the 60 s target");
}

#[test]
fn the_k_table_is_the_frozen_file_and_the_tripwire_is_the_playbooks_inequality() {
    let k = load_k_table().expect("the frozen table");
    assert_eq!(k.k(0), phase1_math::SCALE);
    // W_1 is about 200: a spend at age 1 owing `owed` held more than (owed - 1) x 200 units. With 999 units in the tree, owed 6 implies >= 1,000.
    let w1 = phase1_math::SCALE / (phase1_math::SCALE - k.k(1));
    assert!((199..=201).contains(&w1), "W_1 is {w1}");
    assert!(tripwire(6, 1, 999, &k), "(6 - 1) x W_1 >= 999");
    assert!(!tripwire(4, 1, 999, &k), "(4 - 1) x W_1 is 600 < 999");
    assert!(!tripwire(1_000_000, 0, 1, &k), "age 0 shows nothing");
    assert!(!tripwire(0, 5, 0, &k), "owed 0 shows nothing");
    // Beyond the table's end k is zero: W is 1, the test is owed - 1 >= in_tree.
    assert!(tripwire(11, 60_000, 10, &k) && !tripwire(10, 60_000, 10, &k));
    // The file's sha256 is the published one.
    use sha2::Digest;
    let sha = hex::encode(sha2::Sha256::digest(super::digest::K_TABLE_FOR_TEST));
    assert_eq!(sha, "dd653c0e9a1dfe213070ed16276689193de7ef042650f9520188f61779249561");
}

/// **Story 17.27 (D-837 item 1): the bound the tripwire has once the age leaves the statement** (the caller switches at Story 24.7a; `tripwire` does not
/// change). The node will know `owed` and the block's epoch, not the note's age. A stamp is at least 0, so no note a spend can name is older than the epoch,
/// and the table ends at 7,909. So the call, per tuple, is `tripwire(owed, min(epoch, 7,909), in_tree)`. It never fires on an honest spend, because the
/// deficit never falls with age and no note holds more than the tree.
///
/// ⚠️ **It is WEAKER than today's check on the true age.** It assumes every spent note is as old as the chain, where the most is owed: a forged `owed` on a
/// young note passes unless it exceeds what the whole tree would owe at that greatest age. From epoch 7,909 on it says only `owed - 1 >= in_tree`, and in
/// epoch 0 it says nothing. It remains a tripwire for a broken proof system, never a validity rule.
#[test]
fn story_17_27_the_tripwire_on_owed_alone_never_fires_on_an_honest_spend() {
    let k = load_k_table().expect("the frozen table");
    let last = u32::try_from(k.len() - 1).unwrap();
    assert_eq!(last, 7_909);
    // The premise of the bound.
    for age in 0..last {
        assert!(k.k(age + 1) <= k.k(age), "the deficit falls between age {age} and the next");
    }
    let bound = |epoch: u32| epoch.min(last);

    // Every honest spend: any age up to the block's epoch (the circuit holds no age above 8,191), the note as large as the whole tree (the tightest case).
    // With two inputs each tuple is judged alone, and each note is no larger than the tree.
    let coin = phase1_math::COIN;
    let amounts = [0u128, 1, 2, 199, 200, 201, coin, 1_000 * coin, u128::from(u64::MAX)];
    for epoch in (0..=300u32).chain([7_908, 7_909, 7_910, 8_191, 100_000, u32::MAX]) {
        for age in 0..=epoch.min(8_191) {
            for amount in amounts {
                let owed = phase1_math::owed(amount, k.k(age));
                for in_tree in [amount, amount + 1, amount.saturating_mul(1_000)] {
                    assert!(!tripwire(owed, bound(epoch), in_tree, &k), "epoch {epoch}, age {age}, amount {amount}, tree {in_tree}");
                }
            }
        }
    }

    // The weakening, shown: a spend today's check flags at its true age 1 is silent when all that is known is that the chain is 100 epochs old.
    assert!(tripwire(6, 1, 999, &k));
    assert!(!tripwire(6, bound(100), 999, &k));
    // In epoch 0 nothing can be told from `owed`, however large.
    assert!(!tripwire(u128::from(u64::MAX), bound(0), 1, &k));
    // It can still fire: past the table's end, more owed than the tree holds.
    assert!(tripwire(1_001, bound(8_000), 999, &k) && !tripwire(999, bound(8_000), 999, &k));
}

/// **Story 24.7a (DW-2105): the digest's tripwire is called on `(owed, epoch)`, the pair a payment now carries** (the statement holds no age). `day_row` reads each
/// block's `payments: vec![(owed, epoch)]` and counts a tripwire for a forged `owed` above the bound `tripwire(owed, min(epoch, 7,909), in_tree)`, and none for an
/// honest spend (a note no larger than the tree, no older than the block's epoch). The weakening is shown too: in epoch 0 nothing is flagged, however large.
#[test]
fn story_24_7a_the_digest_tripwire_is_called_on_owed_and_the_epoch_bound() {
    let k = load_k_table().expect("the frozen table");
    let floor = phase1_math::MEDIAN_FLOOR_BYTES;
    let in_tree: u128 = 999;
    let rec = |height, payments: Vec<(u128, u32)>| BlockRec {
        height,
        timestamp: 0,
        weight: 1_000,
        block_bytes: 1_500,
        payment_fees: 0,
        payment_wire_bytes: 0,
        exact: Some(Exact {
            effective_median: floor,
            short_median: floor,
            long_median: floor,
            penalty: 0,
            payments,
            pool: 10_000_000,
            in_tree,
        }),
    };
    let epoch = 100u32;
    // The honest spends: the whole tree's worth of note at every age up to the block's epoch, and the same note at the epoch itself.
    let honest: Vec<(u128, u32)> =
        [0u32, 1, 50, epoch].into_iter().map(|age| (phase1_math::owed(in_tree, k.k(age)), epoch)).collect();
    assert!(honest.iter().all(|(owed, e)| !tripwire(*owed, *e, in_tree, &k)), "premise: the bound does not flag an honest spend");
    // The forged one: more owed than the whole tree would owe at the greatest age the epoch allows.
    let forged_owed = in_tree;
    assert!(tripwire(forged_owed, epoch, in_tree, &k), "premise: the bound flags a forged `owed` of the whole tree at epoch {epoch}");

    let mut w = WindowState::default();
    let row = day_row(D0, &[rec(10, honest.clone())], &mut w, &k, "not computable: test");
    let pool = row.pool.expect("pool columns");
    assert_eq!((pool.tripwire_count, pool.tripwire_first_height), (0, None), "an honest block counts none");

    let recs = vec![rec(10, honest.clone()), rec(11, vec![(forged_owed, epoch)]), rec(12, vec![(forged_owed, epoch), honest[3], (forged_owed + 1, epoch)])];
    let row = day_row(D0, &recs, &mut WindowState::default(), &k, "not computable: test");
    let pool = row.pool.expect("pool columns");
    assert_eq!(pool.tripwire_count, 3, "one forged spend in block 11, two in block 12, the honest ones none");
    assert_eq!(pool.tripwire_first_height, Some(11), "the first block with a forged spend");

    // The weakening: the call has only the epoch, so in epoch 0 a forged `owed` shows nothing, and an `owed` of 1 is never flagged.
    let row = day_row(D0, &[rec(10, vec![(u128::from(u64::MAX), 0)])], &mut WindowState::default(), &k, "");
    assert_eq!(row.pool.expect("pool columns").tripwire_count, 0, "in epoch 0 `owed` alone says nothing");
    let row = day_row(D0, &[rec(10, vec![(1, epoch)])], &mut WindowState::default(), &k, "");
    assert_eq!(row.pool.expect("pool columns").tripwire_count, 0, "an `owed` of 1 is never a tripwire");
}

#[test]
fn a_day_row_has_hand_computed_figures_and_a_penalty_day_burns_the_penalty() {
    let k = load_k_table().unwrap();
    let mut w = WindowState::default();
    let floor = phase1_math::MEDIAN_FLOOR_BYTES;
    let rec = |height, weight: u128, payments: Vec<(u128, u32)>, in_tree| BlockRec {
        height,
        timestamp: 0,
        weight,
        // Story 17.18: the bytes a block adds are its whole length, the fee weight plus a header; here a 500 B header.
        block_bytes: weight + 500,
        payment_fees: 5_000,
        payment_wire_bytes: 5,
        exact: Some(Exact {
            effective_median: floor,
            short_median: floor,
            long_median: floor,
            penalty: phase1_math::width_penalty(weight, floor),
            payments,
            pool: 10_000_000,
            in_tree,
        }),
    };
    // A quiet block, a block 2,000 B over the median, and a block with an aged spend whose owed implies more than the tree holds.
    let recs = vec![rec(10, 1_000, vec![], 9_000_000), rec(11, floor + 2_000, vec![(7, 3)], 9_000_000), rec(12, 2_000, vec![(6, 1), (4, 1)], 999)];
    let row = day_row(D0, &recs, &mut w, &k, "not computable: test");
    assert_eq!((row.blocks, row.first_height, row.last_height), (3, 10, 12));
    assert_eq!(row.bytes_added, 1_000 + floor + 2_000 + 2_000 + 3 * 500, "whole bytes, headers included; the medians and the penalty read the weights");
    assert_eq!(row.payment_fees, 15_000);
    assert_eq!(row.fee_floor_price, 894 * 15, "FEE_PRICE_PER_BYTE x the wire bytes");
    assert!(row.paid_floor);
    let win = row.window.expect("exact columns");
    let penalty = phase1_math::width_penalty(floor + 2_000, floor);
    assert!(penalty > 0);
    assert_eq!(win.penalty_burned, penalty, "only the wide block burns: 894 x 2000^2 / 27230");
    assert_eq!(penalty, 894 * 2_000 * 2_000 / floor);
    assert_eq!((win.above_median_last, win.above_median_max), (1, 1));
    assert_eq!((win.short_over_long_max_milli, win.short_over_twice_long), (1_000, false));
    assert_eq!(win.effective_median_close, floor);
    assert_eq!(win.projected_year_bytes_full, floor * 525_600 + 500 * 525_600, "the median's body bytes plus the day's mean header");
    assert_eq!(
        win.projected_year_bytes_pruned,
        floor * 525_600 * 271 / 751 + 155 * 525_600,
        "PRUNED_PAYMENT_BYTES over the one-input wire length, plus the stripped header a pruned record keeps"
    );
    let pool = row.pool.expect("pool columns");
    assert_eq!((pool.pool_close, pool.in_tree_close, pool.tripwire_count, pool.tripwire_first_height), (10_000_000, 999, 1, Some(12)));
    // A day of a fold that does not hold the chain says why, in the exact columns, and never a zero.
    let light = BlockRec { exact: None, ..recs[0].clone() };
    let row = day_row(D0, &[light], &mut WindowState::default(), &k, "not computable: no whole block below 77");
    assert_eq!(row.window, Err("not computable: no whole block below 77".to_string()));
    assert_eq!(row.pool, Err("not computable: no whole block below 77".to_string()));
    assert_eq!(row.bytes_added, 1_500, "the columns that need no history are still given");
    // The 1.25-independent ratio: the short median twice the long one exactly is not over it.
    let mut e = recs[0].exact.clone().unwrap();
    e.short_median = 2 * floor;
    let r = BlockRec { exact: Some(e.clone()), ..recs[0].clone() };
    assert!(!day_row(D0, &[r], &mut WindowState::default(), &k, "").window.unwrap().short_over_twice_long);
    e.short_median = 2 * floor + 1;
    let r = BlockRec { exact: Some(e), ..recs[0].clone() };
    let win = day_row(D0, &[r], &mut WindowState::default(), &k, "").window.unwrap();
    assert!(win.short_over_twice_long);
    assert_eq!(win.short_over_long_max_milli, 2_000, "the displayed ratio truncates; the rule does not");
}

#[test]
fn a_quiet_week_writes_seven_rows_and_no_notice() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    let r = go(out.path(), at(D0 + 7), &mut a, None);
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    assert!(r.notices.is_empty());
    let rows = history(out.path());
    assert_eq!(rows.len(), 7);
    let first = &rows[0];
    assert_eq!((first[0].as_str(), first[1].as_str(), first[2].as_str()), ("2026-11-01", "LocalNet", "NOT CROSS-CHECKED"));
    assert_eq!((col(first, "blocks").as_str(), col(first, "first_height").as_str(), col(first, "last_height").as_str()), ("5", "1", "5"));
    assert_eq!(col(first, "paid_floor"), "true");
    assert_eq!(col(first, "above_median_max"), "0");
    assert_eq!(col(first, "penalty_burned"), "0");
    assert_eq!(col(first, "short_over_twice_long"), "false");
    assert_eq!(col(first, "tripwire_count"), "0");
    assert_eq!(col(first, "effective_median_close"), phase1_math::MEDIAN_FLOOR_BYTES.to_string());
    let bytes: u128 = chain.blocks[..5].iter().map(|b| b.0.len() as u128).sum();
    assert_eq!(col(first, "bytes_added"), bytes.to_string(), "the day's bytes are the blocks' encoded lengths");
    // Never twice: the same run again appends nothing and leaves the file as it was.
    let before = std::fs::read(out.path().join(HISTORY_FILE)).unwrap();
    let again = go(out.path(), at(D0 + 7), &mut Mock::new(&chain), None);
    assert!(again.appended.is_empty());
    assert_eq!(std::fs::read(out.path().join(HISTORY_FILE)).unwrap(), before, "an existing date is never rewritten");
    let week = week(out.path()).unwrap();
    assert!(week.contains(DISCLAIMER) && week.contains(PROJECTION_SENTENCE) && week.contains("bytes_added (bytes)"));
}

/// The surge day: 260 blocks each filled to twice the effective median (the most the chain allows; the median climbs as they fill its window). It is `today`, so it is not yet a row; the notice is. Once, as a message and a
/// file, with exit 10; the same date again gives no second notice; the next day's run writes the surge day's row.
#[test]
fn a_surge_day_gives_one_notice_one_file_exit_10_and_never_a_second() {
    let out = tempfile::tempdir().unwrap();
    let mut chain = Chain::new();
    chain.day(D0, 5, 2);
    chain.day_max(D0 + 1, 260);
    let today = at(D0 + 1);
    let mut a = Mock::new(&chain);
    let r = go(out.path(), today, &mut a, None);
    assert_eq!(r.exit, EXIT_NOTICE, "{:?}", r.lines);
    assert_eq!(r.notices.len(), 1);
    let text = &r.notices[0];
    assert!(text.starts_with("NOTICE 2026-11-02: an unusual figure"), "{text}");
    assert!(text.contains("twice the long median") && text.contains("More than half"), "{text}");
    assert!(text.contains(DISCLAIMER));
    assert_eq!(std::fs::read_to_string(out.path().join("NOTICE-2026-11-02.txt")).unwrap().trim_end(), text.as_str());
    assert_eq!(history(out.path()).len(), 1, "the surge day is not over: only the quiet day is a row");
    // The same day again: the condition still holds, the notice does not repeat.
    let again = go(out.path(), today + 600, &mut Mock::new(&chain), None);
    assert!(again.notices.is_empty(), "{:?}", again.notices);
    assert_eq!(again.exit, EXIT_CLEAN);
    // The next day's run writes the surge day, with the figures.
    let next = go(out.path(), at(D0 + 2), &mut Mock::new(&chain), None);
    assert!(next.notices.is_empty());
    let rows = history(out.path());
    assert_eq!(rows.len(), 2);
    let surge = &rows[1];
    assert_eq!(surge[0], "2026-11-02");
    assert_eq!(col(surge, "short_over_twice_long"), "true");
    assert!(col(surge, "short_over_long_max_milli").parse::<u128>().unwrap() > 2_000);
    assert!(col(surge, "above_median_max").parse::<u64>().unwrap() > phase1_math::SHORT_WINDOW_BLOCKS / 2);
    assert!(col(surge, "penalty_burned").parse::<u128>().unwrap() > 0);
}

/// The half-window rule alone: 101 blocks of 40 payments (28 kB, above the 27,230 B median) lift no short median over twice the long one, but more
/// than half the window is above its median.
#[test]
fn more_than_half_the_window_above_the_median_gives_a_notice_without_the_ratio() {
    let out = tempfile::tempdir().unwrap();
    let mut chain = Chain::new();
    chain.day(D0, 104, 40);
    let r = go(out.path(), at(D0), &mut Mock::new(&chain), None);
    assert_eq!(r.exit, EXIT_NOTICE, "{:?}", r.lines);
    assert!(r.notices[0].contains("More than half") && !r.notices[0].contains("twice the long median"), "{}", r.notices[0]);
    // 100 such blocks (exactly half) give none (the first three blocks of a chain carry no payment).
    let out = tempfile::tempdir().unwrap();
    let mut chain = Chain::new();
    chain.day(D0, 103, 40);
    let r = go(out.path(), at(D0), &mut Mock::new(&chain), None);
    assert_eq!((r.exit, r.notices.len()), (EXIT_CLEAN, 0), "exactly half the window is not more than half");
}

/// The same condition the next day is a new day and a new notice, and says it is the second day running.
#[test]
fn the_same_condition_the_next_day_is_a_new_notice_for_a_new_day() {
    let out = tempfile::tempdir().unwrap();
    let mut chain = Chain::new();
    chain.day(D0, 104, 40);
    chain.day(D0 + 1, 104, 40);
    let mut a = Mock::new(&chain);
    a.limit = 104; // only day one exists on day one
    let first = go(out.path(), at(D0), &mut a, None);
    assert_eq!(first.notices.len(), 1);
    // Day two: nothing of day one is lost (day one is now a row), and day two notices once, as the second day running.
    let second = go(out.path(), at(D0 + 1), &mut Mock::new(&chain), None);
    let day_two: Vec<&String> = second.notices.iter().filter(|n| n.starts_with("NOTICE 2026-11-02")).collect();
    assert_eq!(day_two.len(), 1, "{:?}", second.notices);
    assert!(day_two[0].contains("second day running"), "{}", day_two[0]);
    assert_eq!(second.exit, EXIT_NOTICE);
}

#[test]
fn two_nodes_on_one_chain_are_cross_checked_and_a_lagging_one_is_not_called_agreeing() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let r = go(out.path(), at(D0 + 7), &mut Mock::new(&chain), Some(&mut Mock::new(&chain)));
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    let rows = history(out.path());
    assert_eq!(rows.len(), 7);
    assert!(rows.iter().all(|r| r[2] == "cross-checked"), "{:?}", rows.iter().map(|r| r[2].clone()).collect::<Vec<_>>());
    // A second node three days behind: the days it lacks are never "agree".
    let out = tempfile::tempdir().unwrap();
    let mut b = Mock::new(&chain);
    b.limit = 20; // days 0 to 3 are whole (5 blocks each); day 4 starts at block 21
    let r = go(out.path(), at(D0 + 7), &mut Mock::new(&chain), Some(&mut b));
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    let checks: Vec<String> = history(out.path()).iter().map(|r| r[2].clone()).collect();
    assert_eq!(&checks[..4], ["cross-checked"; 4]);
    assert!(checks[4..].iter().all(|c| c == "second node behind; not compared"), "{checks:?}");
}

#[test]
fn two_nodes_on_different_chains_name_the_first_differing_height_and_exit_11() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    // The second node's chain differs from block 8 (one more payment): every hash from there differs.
    let mut other = Chain::new();
    for (i, _) in chain.blocks.iter().enumerate() {
        let (day, k) = (D0 + (i / 5) as u64, i % 5);
        other.push(day * 86_400 + 3_600 + k as u64, if i + 1 == 8 { 3 } else { 2 }, 0, 0);
    }
    let r = go(out.path(), at(D0 + 7), &mut Mock::new(&chain), Some(&mut Mock::new(&other)));
    assert_eq!(r.exit, EXIT_DISAGREEMENT, "{:?}", r.lines);
    assert!(r.lines.iter().any(|l| l.contains("different chains") && l.contains("is 8")), "{:?}", r.lines);
    let rows = history(out.path());
    assert_eq!(rows[0][2], "cross-checked", "the day before the first differing height is still compared");
    assert!(rows[1..].iter().all(|r| r[2] == "different chain"), "{:?}", rows.iter().map(|r| r[2].clone()).collect::<Vec<_>>());
    assert!(rows[1][rows[1].len() - 1].contains("first differing height 8"));
}

/// A node whose own fold is wrong in ONE column (here its stored pool total): the column is named against the day and the exit is 11.
#[test]
fn a_second_node_that_differs_in_one_column_is_named_by_that_column() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    // Run 1 on day 3's close (days 0 to 2 are rows), both nodes; then corrupt node b's saved pool total.
    let mut a = Mock::new(&chain);
    let mut b = Mock::new(&chain);
    a.limit = 15;
    b.limit = 15;
    let r = go(out.path(), at(D0 + 3), &mut a, Some(&mut b));
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    let path = out.path().join("digest-fold-b.state");
    let text = std::fs::read_to_string(&path).unwrap();
    let edited: String =
        text.lines().map(|l| if let Some(v) = l.strip_prefix("pool ") { format!("pool {}", v.parse::<u128>().unwrap() + 1) } else { l.to_string() }).collect::<Vec<_>>().join("\n");
    std::fs::write(&path, edited + "\n").unwrap();
    let r = go(out.path(), at(D0 + 7), &mut Mock::new(&chain), Some(&mut Mock::new(&chain)));
    assert_eq!(r.exit, EXIT_DISAGREEMENT, "{:?}", r.lines);
    let rows = history(out.path());
    let day3 = &rows[3];
    assert_eq!(day3[2], "DISAGREE");
    assert!(day3[day3.len() - 1].starts_with("pool_close: node a "), "the column is named with both values: {}", day3[day3.len() - 1]);
    // The two nodes agree on every column that is not the pool: the rest of the row is the first node's.
    assert_eq!(col(day3, "blocks"), "5");
}

#[test]
fn compare_rows_names_the_first_column_that_differs_and_skips_what_a_node_cannot_give() {
    let k = load_k_table().unwrap();
    let rec = |w: u128| BlockRec {
        height: 1,
        timestamp: 0,
        weight: w,
        block_bytes: w,
        payment_fees: 0,
        payment_wire_bytes: 0,
        exact: Some(Exact {
            effective_median: 27_230,
            short_median: 27_230,
            long_median: 27_230,
            penalty: 0,
            payments: vec![],
            pool: 5,
            in_tree: 5,
        }),
    };
    let a = day_row(1, &[rec(100)], &mut WindowState::default(), &k, "");
    let mut b = a.clone();
    assert_eq!(compare_rows(&a, &b), Cross::Agree { skipped: vec![] });
    b.bytes_added += 1;
    assert_eq!(compare_rows(&a, &b), Cross::Differ { column: "bytes_added", a: "100".into(), b: "101".into() });
    let mut c = a.clone();
    c.pool = Err("not computable: no whole block below 9".into());
    assert_eq!(compare_rows(&a, &c), Cross::Agree { skipped: vec!["pool_close", "in_tree_close", "tripwire_count", "tripwire_first_height"] });
    assert_eq!(first_differing_height(&[(3, [1; 32]), (4, [2; 32])].into(), &[(3, [1; 32]), (4, [9; 32])].into()), Some(4));
    assert_eq!(first_differing_height(&[(3, [1; 32])].into(), &[(4, [9; 32])].into()), None, "no common height compares nothing");
}

/// A pruning node: the exact columns are `not computable`, never zero, and the columns that need no history are still given.
#[test]
fn a_pruning_node_says_not_computable_and_never_zero() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    a.floor = 11; // days 0 and 1 (blocks 1 to 10) are gone
    let r = go(out.path(), at(D0 + 7), &mut a, None);
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    assert!(r.lines.iter().any(|l| l.contains("not available: pruned below 11")), "{:?}", r.lines);
    let rows = history(out.path());
    assert_eq!(rows.len(), 5, "days 2 to 6");
    let first = &rows[0];
    assert_eq!(first[0], "2026-11-03");
    for c in ["short_over_long_max_milli", "above_median_max", "penalty_burned", "pool_close", "tripwire_count"] {
        assert_eq!(col(first, c), "not computable: no whole block below 11", "{c}");
    }
    let bytes: u128 = chain.blocks[10..15].iter().map(|b| b.0.len() as u128).sum();
    assert_eq!(col(first, "bytes_added"), bytes.to_string(), "a partial fold counts whole bytes too, headers included");
    assert_eq!(col(first, "paid_floor"), "true");
    // Never a notice from a figure that is not computed.
    assert!(r.notices.is_empty());
    // A later run resumes from the closed day (its fold is partial, and says so again).
    let again = go(out.path(), at(D0 + 8), &mut a, None);
    assert_eq!(again.exit, EXIT_CLEAN, "{:?}", again.lines);
}

/// A tool that has not run for days on a pruning node: those days are `not available`, and the counters of days it did not run are `not sampled`.
#[test]
fn days_the_tool_missed_on_a_pruning_node_are_not_available_and_not_sampled() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    a.limit = 10; // day 0 and day 1 exist
    let r = go(out.path(), at(D0 + 2), &mut a, None);
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    assert_eq!(history(out.path()).len(), 2);
    // Four days later the node's floor has moved past days 2 to 4 (blocks 11 to 25): the tool never read them.
    let mut a = Mock::new(&chain);
    a.floor = 26;
    let r = go(out.path(), at(D0 + 7), &mut a, None);
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    let rows = history(out.path());
    let by_date: std::collections::BTreeMap<String, Vec<String>> = rows.into_iter().map(|r| (r[0].clone(), r)).collect();
    for date in ["2026-11-03", "2026-11-04", "2026-11-05"] {
        assert_eq!(col(&by_date[date], "bytes_added"), "not available: pruned below 26", "{date}");
    }
    // The first run was on 11-03 (its own sample, with nothing before it); the tool did not run on 11-04 or 11-05.
    assert_eq!(col(&by_date["2026-11-03"], "refusals_a"), "no earlier sample");
    for date in ["2026-11-04", "2026-11-05", "2026-11-06"] {
        assert_eq!(col(&by_date[date], "refusals_a"), NOT_SAMPLED, "{date}: the tool did not run that day");
    }
    assert_eq!(col(&by_date["2026-11-02"], "refusals_a"), NOT_SAMPLED, "the first run was a day later");
}

#[test]
fn counters_are_deltas_between_runs_and_a_restart_is_not_a_negative_number() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    a.limit = 5;
    a.refusals = Some(10);
    go(out.path(), at(D0), &mut a, None); // sample on day 0: 10
    a.limit = 10;
    a.refusals = Some(17);
    go(out.path(), at(D0 + 1), &mut a, None); // sample on day 1: 17 (a delta of 7); day 0 closes with its own sample
    a.limit = 15;
    a.refusals = Some(3);
    a.since = 2_000; // the node's process restarted: its counter began again
    go(out.path(), at(D0 + 2), &mut a, None);
    go(out.path(), at(D0 + 3), &mut a, None);
    let rows = history(out.path());
    assert_eq!(col(&rows[0], "refusals_a"), "no earlier sample", "the first sample has nothing before it");
    assert_eq!(col(&rows[1], "refusals_a"), "7");
    assert_eq!(col(&rows[2], "refusals_a"), "3", "after a restart the counter began at zero, so its value is the change");
}

#[test]
fn a_history_for_another_network_is_refused_by_name() {
    let out = tempfile::tempdir().unwrap();
    std::fs::write(out.path().join(HISTORY_FILE), format!("{}\n2026-10-01,MainNet,NOT CROSS-CHECKED\n", history_header())).unwrap();
    // A short row is a row all the same: the network column decides.
    let r = go(out.path(), at(D0 + 7), &mut Mock::new(&quiet_week()), None);
    assert_eq!(r.exit, EXIT_ERROR);
    assert!(r.lines[0].contains("MainNet") && r.lines[0].contains("LocalNet"), "{:?}", r.lines);
}

#[test]
fn an_unreadable_node_is_said_once_and_the_run_goes_on_single_node() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut b = Mock::new(&chain);
    b.unreadable = true;
    let r = go(out.path(), at(D0 + 7), &mut Mock::new(&chain), Some(&mut b));
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    assert_eq!(r.lines.iter().filter(|l| l.contains("grpc_server_allow_methods")).count(), 1, "said once");
    assert!(history(out.path()).iter().all(|r| r[2] == "NOT CROSS-CHECKED"));
    // Both unreadable is an error, not a calm week.
    let out = tempfile::tempdir().unwrap();
    let (mut a, mut b) = (Mock::new(&chain), Mock::new(&chain));
    a.unreadable = true;
    b.unreadable = true;
    assert_eq!(go(out.path(), at(D0 + 7), &mut a, Some(&mut b)).exit, EXIT_ERROR);
}

#[test]
fn a_remote_address_needs_allow_remote_and_a_loopback_one_does_not() {
    for ok in ["127.0.0.1:18142", "http://127.0.0.1:18142", "localhost:18142", "[::1]:18142", "http://[::1]:18142/"] {
        assert!(check_address(ok, false).is_ok(), "{ok}");
    }
    for bad in ["192.168.1.5:18142", "http://node.example.org:18142", "10.0.0.1:1"] {
        let e = check_address(bad, false).unwrap_err();
        assert!(e.contains("--allow-remote"), "{e}");
        assert_eq!(check_address(bad, true).is_ok(), true);
    }
}

#[test]
fn a_block_directory_returns_the_blocks_the_mock_does_and_refuses_a_pruned_height_and_a_gap() {
    let chain = quiet_week();
    let dir = tempfile::tempdir().unwrap();
    for (i, (bytes, _)) in chain.blocks.iter().enumerate() {
        std::fs::write(dir.path().join(format!("{:020}.agcblock", i + 1)), bytes).unwrap();
    }
    // A stale temporary file is left exactly where it was (the reader deletes nothing).
    std::fs::write(dir.path().join(format!("{:020}.agcblock.tmp", 99)), b"x").unwrap();
    let mut d = DirSource::open(dir.path(), NET).unwrap();
    let mut m = Mock::new(&chain);
    let (pd, pm) = (d.blocks(3, 9).unwrap(), m.blocks(3, 9).unwrap());
    assert_eq!(pd.blocks.iter().map(|b| (b.height, b.bytes.clone())).collect::<Vec<_>>(), pm.blocks.iter().map(|b| (b.height, b.bytes.clone())).collect::<Vec<_>>());
    assert_eq!(d.health().unwrap().tip_height, 35);
    assert!(dir.path().join(format!("{:020}.agcblock.tmp", 99)).exists());
    // A gap ends the page, and a pruned record is refused by name.
    std::fs::remove_file(dir.path().join(format!("{:020}.agcblock", 6))).unwrap();
    let mut d = DirSource::open(dir.path(), NET).unwrap();
    assert_eq!(d.blocks(4, 9).unwrap().next_height, 6, "the page stops before the gap");
    std::fs::write(dir.path().join(format!("{:020}.agcpruned", 2)), b"p").unwrap();
    std::fs::remove_file(dir.path().join(format!("{:020}.agcblock", 2))).unwrap();
    let mut d = DirSource::open(dir.path(), NET).unwrap();
    assert_eq!(d.blocks(1, 4), Err(SourceError::Pruned { floor: 3 }));
}

#[test]
fn a_run_over_a_block_directory_gives_the_same_rows_as_one_over_the_mock() {
    let chain = quiet_week();
    let dir = tempfile::tempdir().unwrap();
    for (i, (bytes, _)) in chain.blocks.iter().enumerate() {
        std::fs::write(dir.path().join(format!("{:020}.agcblock", i + 1)), bytes).unwrap();
    }
    let (o1, o2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut d = DirSource::open(dir.path(), NET).unwrap();
    let r1 = run(&cfg(o1.path(), at(D0 + 7)), &mut d, None).unwrap();
    go(o2.path(), at(D0 + 7), &mut Mock::new(&chain), None);
    assert_eq!(r1.exit, EXIT_CLEAN, "{:?}", r1.lines);
    let strip = |rows: Vec<Vec<String>>| -> Vec<Vec<String>> { rows.into_iter().map(|mut r| { r.truncate(r.len() - 7); r }).collect() };
    assert_eq!(strip(history(o1.path())), strip(history(o2.path())));
}

/// A block whose bytes are not the block its header names, or whose body is not the one its header commits to, is refused by name (exit 12).
#[test]
fn a_node_that_serves_a_block_that_is_not_the_chain_is_named_not_totalled() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    // The route's hash for block 7 is another block's hash.
    a.blocks[6].1 = chain.blocks[7].1;
    let r = go(out.path(), at(D0 + 7), &mut a, None);
    assert_eq!(r.exit, EXIT_ERROR, "{:?}", r.lines);
    assert!(r.lines.iter().any(|l| l.contains("hash for height 7")), "{:?}", r.lines);
    // A day before the fault is still a row (days it read whole).
    assert_eq!(history(out.path()).len(), 1);
}

#[test]
fn the_fold_resumes_across_runs_and_gives_the_rows_of_one_long_run() {
    let chain = quiet_week();
    let (whole, split) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    go(whole.path(), at(D0 + 7), &mut Mock::new(&chain), None);
    for (limit, day) in [(10, 2), (23, 4), (35, 7)] {
        let mut a = Mock::new(&chain);
        a.limit = limit;
        go(split.path(), at(D0 + day), &mut a, None);
    }
    let strip = |rows: Vec<Vec<String>>| -> Vec<Vec<String>> { rows.into_iter().map(|mut r| { r.truncate(r.len() - 7); r }).collect() };
    assert_eq!(strip(history(whole.path())), strip(history(split.path())), "resuming from the saved fold changes no figure");
    // Story 17.18: what is saved, and read back into both median windows, is each block's FEE WEIGHT, never its whole length. Blocks here are
    // far under the floor median, so no row would show the difference.
    let saved: Vec<u128> = std::fs::read(split.path().join("digest-weights-a.dat"))
        .unwrap()
        .chunks_exact(4)
        .map(|c| u128::from(u32::from_le_bytes(c.try_into().unwrap())))
        .collect();
    let fee_weights: Vec<u128> = chain.blocks.iter().map(|(b, _)| AgcBlock::from_bytes(b).unwrap().fee_weight().unwrap() as u128).collect();
    assert_eq!(saved, fee_weights);
    // A saved fold for another network is refused by name.
    let path = split.path().join("digest-fold-a.state");
    let text = std::fs::read_to_string(&path).unwrap().replace("network LocalNet", "network MainNet");
    std::fs::write(&path, text).unwrap();
    let r = go(split.path(), at(D0 + 8), &mut Mock::new(&chain), None);
    assert_eq!(r.exit, EXIT_ERROR);
}

#[test]
fn the_text_of_every_notice_and_the_week_say_cost_and_nothing_about_why() {
    let out = tempfile::tempdir().unwrap();
    let mut chain = Chain::new();
    chain.day(D0, 104, 40);
    let r = go(out.path(), at(D0), &mut Mock::new(&chain), None);
    assert!(r.notices[0].ends_with(DISCLAIMER));
    assert!(r.notices[0].contains("an unusual figure"));
}

/// A block the route calls too large stops the read at that height and is named; the blocks after it are not folded; the days before it are rows.
#[test]
fn a_block_too_large_for_the_route_stops_the_read_there_and_is_named() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    a.too_large = Some(13); // the third block of day 2
    let r = go(out.path(), at(D0 + 7), &mut a, None);
    assert_eq!(r.exit, EXIT_ERROR, "days left unread are never an all-clear: {:?}", r.lines);
    assert!(!r.lines.iter().any(|l| l.contains("no notice, no disagreement, no error")), "{:?}", r.lines);
    assert!(r.lines.iter().any(|l| l.contains("block at height 13 is too large for the route")), "{:?}", r.lines);
    assert_eq!(history(out.path()).len(), 2, "only days 0 and 1 are rows");
    let fold = std::fs::read_to_string(out.path().join("digest-fold-a.state")).unwrap();
    assert!(fold.contains("next_height 11\n"), "the fold stopped at the end of day 1: {fold}");
}

/// A node whose tip is behind the record already read (rolled back or replaced) is a named error, never a quiet clean run.
#[test]
fn a_node_whose_tip_is_behind_the_record_already_read_is_a_named_error() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    go(out.path(), at(D0 + 7), &mut Mock::new(&chain), None);
    let mut short = Chain::new();
    short.day(D0, 5, 10);
    let r = go(out.path(), at(D0 + 8), &mut Mock::new(&short), None);
    assert_eq!(r.exit, EXIT_ERROR, "{:?}", r.lines);
    assert!(r.lines.iter().any(|l| l.contains("is behind the record already read")), "{:?}", r.lines);
}

/// `--max-blocks` smaller than a day: the cut day is neither a row nor a checkpoint, and the next run completes it with the figures of one long run.
#[test]
fn a_run_cut_by_max_blocks_inside_a_day_writes_no_row_for_it_and_the_next_run_completes_it() {
    let chain = quiet_week();
    let (whole, cut) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    go(whole.path(), at(D0 + 7), &mut Mock::new(&chain), None);
    let small = RunConfig { max_blocks: 12, ..cfg(cut.path(), at(D0 + 7)) };
    let r = run(&small, &mut Mock::new(&chain), None).unwrap();
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    assert_eq!(history(cut.path()).len(), 2, "blocks 11 and 12 are a piece of day 2, which is not a row");
    let fold = std::fs::read_to_string(cut.path().join("digest-fold-a.state")).unwrap();
    assert!(fold.contains("next_height 11\n"), "the checkpoint is the end of day 1, not the cut: {fold}");
    go(cut.path(), at(D0 + 7), &mut Mock::new(&chain), None);
    let strip = |rows: Vec<Vec<String>>| -> Vec<Vec<String>> { rows.into_iter().map(|mut r| { r.truncate(r.len() - 7); r }).collect() };
    assert_eq!(strip(history(whole.path())), strip(history(cut.path())));
}

/// A saved fold against a chain that differs after its checkpoint: exit 12, the message names the break, and no row is appended.
#[test]
fn a_saved_fold_against_a_chain_that_does_not_continue_from_it_is_refused() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    a.limit = 15;
    go(out.path(), at(D0 + 3), &mut a, None);
    assert_eq!(history(out.path()).len(), 3);
    // A reorganisation across the closed day: the same first 11 blocks, then another chain, so block 16 no longer names the block 15 the fold saved.
    let mut other = Chain::new();
    for i in 0..35usize {
        let (day, k) = (D0 + (i / 5) as u64, i % 5);
        other.push(day * 86_400 + 3_600 + k as u64, if i >= 11 { 3 } else { 2 }, 0, 0);
    }
    assert_eq!(other.blocks[10].1, chain.blocks[10].1);
    assert_ne!(other.blocks[14].1, chain.blocks[14].1);
    let r = go(out.path(), at(D0 + 7), &mut Mock::new(&other), None);
    assert_eq!(r.exit, EXIT_ERROR, "{:?}", r.lines);
    assert!(r.lines.iter().any(|l| l.contains("does not continue")), "{:?}", r.lines);
    assert_eq!(history(out.path()).len(), 3, "no row is appended from the other chain");
}

/// A node that gives more blocks than the page asked for is a named fault.
#[test]
fn a_node_that_gives_a_longer_page_than_asked_is_refused() {
    struct Greedy(Mock);
    impl BlockSource for Greedy {
        fn describe(&self) -> String {
            "greedy".into()
        }
        fn health(&mut self) -> Result<Health, SourceError> {
            Ok(Health { tip_height: 20, ..self.0.health()? })
        }
        fn blocks(&mut self, start: u64, end: u64) -> Result<Page, SourceError> {
            self.0.blocks(start, end + 3)
        }
    }
    let out = tempfile::tempdir().unwrap();
    let mut g = Greedy(Mock::new(&quiet_week()));
    let r = run(&cfg(out.path(), at(D0 + 7)), &mut g, None).unwrap();
    assert_eq!(r.exit, EXIT_ERROR, "{:?}", r.lines);
    assert!(r.lines.iter().any(|l| l.contains("blocks where at most")), "{:?}", r.lines);
}

/// A hostile tip of `u64::MAX` does not overflow, and `--max-blocks` still binds.
#[test]
fn a_tip_of_u64_max_does_not_overflow_and_max_blocks_binds() {
    struct Hostile(Mock);
    impl BlockSource for Hostile {
        fn describe(&self) -> String {
            "hostile".into()
        }
        fn health(&mut self) -> Result<Health, SourceError> {
            Ok(Health { tip_height: u64::MAX, ..self.0.health()? })
        }
        fn blocks(&mut self, start: u64, end: u64) -> Result<Page, SourceError> {
            self.0.blocks(start, end)
        }
    }
    let out = tempfile::tempdir().unwrap();
    let mut h = Hostile(Mock::new(&quiet_week()));
    let c = RunConfig { max_blocks: 7, ..cfg(out.path(), at(D0 + 7)) };
    let r = run(&c, &mut h, None).unwrap();
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
}

/// The operator's own node unreadable while the second reads fine is never an all-clear.
#[test]
fn an_unreadable_node_a_with_a_fine_node_b_is_exit_12() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    a.unreadable = true;
    let r = go(out.path(), at(D0 + 7), &mut a, Some(&mut Mock::new(&chain)));
    assert_eq!(r.exit, EXIT_ERROR, "{:?}", r.lines);
    assert!(!r.lines.iter().any(|l| l.contains("no notice, no disagreement, no error")), "{:?}", r.lines);
}

/// A corrupt fold file is a named refusal, not a panic.
#[test]
fn a_fold_file_with_height_zero_or_a_huge_height_is_a_named_error() {
    let out = tempfile::tempdir().unwrap();
    let chain = quiet_week();
    let mut a = Mock::new(&chain);
    a.limit = 10;
    go(out.path(), at(D0 + 2), &mut a, None);
    let path = out.path().join("digest-fold-a.state");
    let good = std::fs::read_to_string(&path).unwrap();
    for bad in ["next_height 0", "next_height 18446744073709551615"] {
        std::fs::write(&path, good.replace("next_height 11", bad)).unwrap();
        let e = load_fold(out.path(), "a", NET).map(|_| ()).unwrap_err();
        assert!(e.contains("not a fold this tool wrote") || e.contains("weights"), "{e}");
    }
}

/// How a route's refusals read to the tool.
#[test]
fn source_error_reads_the_routes_real_refusals() {
    use crate::digest::source_error;
    let pruned = tonic::Status::not_found("pruned below 500: this node holds no whole block at height 498; ask from 500 (the pruning floor) or read another node");
    assert_eq!(source_error(pruned), SourceError::Pruned { floor: 500 });
    for s in [tonic::Status::permission_denied("no"), tonic::Status::unimplemented("no")] {
        match source_error(s) {
            SourceError::Unreadable(m) => assert!(m.contains("grpc_server_allow_methods")),
            other => panic!("{other:?}"),
        }
    }
    assert!(matches!(source_error(tonic::Status::not_found("something else")), SourceError::Other(_)));
    assert!(matches!(source_error(tonic::Status::internal("x")), SourceError::Other(_)));
}

/// Story 18.14 review (c): a fold that holds awards (one registered, bound by a sync) goes through its state file and comes back the same, and a state file from before
/// 18.14 (the 4-field `award` line) is refused by name, with the way out.
#[test]
fn a_fold_holding_awards_round_trips_its_state_file_and_an_old_award_line_is_refused() {
    use phase1_math::AwardTerms;
    use tari_core::blocks::agc_block::StageAction;
    let out = tempfile::tempdir().unwrap();
    let mut chain = Chain::new();
    let ts = |i: u64| D0 * 86_400 + 3_600 + i;
    for i in 0..3 {
        chain.push(ts(i), 0, 0, 0);
    }
    let c = [9u8; 32];
    let terms = AwardTerms { code: [1; 32], city: 3, total: 2_000_000_000, schedule: vec![10_000], commitment: c, expiry_epoch: 5 };
    let mut with_award = chain.make(ts(3), 0, 0, 0);
    with_award.body.awards.push(crate::authority_sign::award_for_test(NET, terms));
    with_award.header.body_root = with_award.body.body_root_for_network(NET, with_award.header.version).unwrap();
    chain.commit(with_award);
    let mut with_sync = chain.make(ts(4), 0, 0, 0);
    with_sync.body.stage_actions.push(StageAction::Sync { c, k1_public: [2; 32], payee: field(5), signature: [0u8; 64] });
    with_sync.header.body_root = with_sync.body.body_root_for_network(NET, with_sync.header.version).unwrap();
    chain.commit(with_sync);
    chain.push(ts(5), 0, 0, 0);

    let mut a = Mock::new(&chain);
    go(out.path(), at(D0 + 2), &mut a, None);
    let state = out.path().join("digest-fold-a.state");
    let text = std::fs::read_to_string(&state).unwrap();
    assert!(text.lines().any(|l| l.starts_with("award ")), "the fold holds an award:\n{text}");
    let first = load_fold(out.path(), "a", NET).expect("the state file loads").fold.expect("complete").snapshot();
    assert_eq!(first.awards.len(), 1);
    let row = &first.awards[0];
    assert_eq!((row.c, row.city, row.total, row.expiry_epoch, row.code, row.bound), (c, 3, 2_000_000_000, 5, [1; 32], true), "the bound row survives the file");
    // Written again and read again (a later run with nothing new to fold): the same snapshot.
    let before = std::fs::read(&state).unwrap();
    go(out.path(), at(D0 + 3), &mut Mock::new(&chain), None);
    let second = load_fold(out.path(), "a", NET).unwrap().fold.unwrap().snapshot();
    assert_eq!(first, second, "save, load, save, load changes nothing");
    let _ = before;
    // The 4-field line of the old format.
    let old: String = text
        .lines()
        .map(|l| if l.starts_with("award ") { format!("award {} 2000000000 0 0", l.split(' ').nth(1).unwrap()) } else { l.to_string() })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n";
    std::fs::write(&state, old).unwrap();
    let e = load_fold(out.path(), "a", NET).map(|_| ()).unwrap_err();
    assert!(e.contains("older fold file"), "{e}");
}

// ---- Story 17.25: a genesis stamped ahead of the clock ------------------------------------------------------------------------------------------------

/// **Story 17.25 (D-828), R1, the digest.** It never reads the genesis stamp itself (it folds from height 1); what it meets is a clock BEFORE the
/// launch: a chain with the genesis alone, and blocks whose day is later than the run's own day. No underflow, no row for a day that is not over,
/// no row before the launch day.
#[test]
fn every_reader_of_the_genesis_timestamp_survives_a_future_stamp() {
    // The launch at 00:30 on day D0; the clock one hour before it, 23:30 the day before.
    let launch = D0 * 86_400 + 1_800;
    let clock = launch - 3_600;
    assert_eq!((day_of(launch), day_of(clock)), (D0, D0 - 1));
    let out = tempfile::tempdir().unwrap();
    // The genesis alone: nothing to fold, twice.
    let empty = Chain::new();
    for _ in 0..2 {
        let r = go(out.path(), clock, &mut Mock::new(&empty), None);
        assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
        assert!(r.appended.is_empty() && r.notices.is_empty() && history(out.path()).is_empty(), "{:?}", r.lines);
    }
    // Blocks stamped after the launch, read by a clock that is still before it (the future time limit lets a stamp run ahead of a clock).
    let mut chain = Chain::new();
    for i in 0..3 {
        chain.push(launch + 1 + i, 0, 0, 0);
    }
    let r = go(out.path(), clock, &mut Mock::new(&chain), None);
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    assert!(r.appended.is_empty() && r.notices.is_empty() && history(out.path()).is_empty(), "a day ahead of the clock is not over: {:?}", r.lines);
    // The day after the launch day: exactly the launch day's row, from height 1.
    let r = go(out.path(), at(D0 + 1), &mut Mock::new(&chain), None);
    assert_eq!(r.exit, EXIT_CLEAN, "{:?}", r.lines);
    let rows = history(out.path());
    assert_eq!(rows.len(), 1, "{rows:?}");
    assert_eq!(rows[0][0], date_of(D0));
    assert_eq!((col(&rows[0], "blocks").as_str(), col(&rows[0], "first_height").as_str()), ("3", "1"));
    assert!(week(out.path()).unwrap().contains(&date_of(D0)));
}
