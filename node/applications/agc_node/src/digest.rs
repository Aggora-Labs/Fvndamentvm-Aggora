// Copyright 2026. The AggoraCoin Project
//
// Story 16.26 (D-817): **`agc_digest`'s library: the weekly chain-health record any operator can run.**
//
// What it is. One row per UTC day, built from WHOLE BLOCKS read from the operator's own node and, when the operator names one, from a second node of
// the operator's choosing (D-803). Every chain column is derived from block bytes by `tari_core`'s own fold (`PoolFold::step_facts`, Story 16.4) and
// `phase1_math`, never from a node's say-so; the two nodes' columns are compared and a day on which they differ names the column and both values.
// It answers one question: what is the chain costing a node, and is that moving without people using it?
//
// What it is not. It is READ-ONLY and keyless: it reads two read routes (or a block directory), writes only into its own `--out` directory
// (`digest-history.csv`, `digest-state.csv`, `NOTICE-<date>.txt` and one fold file and one weights file per node), takes no action, and nothing it
// writes is read by a node, a block template or a validity rule (a guard test greps for each: `digest_guards.rs`). It measures cost, not intent: its
// text never says why anyone sent a payment (a guard test reads every string literal of this file and of the binary).
//
// Honest gaps, named in the output rather than hidden: a figure a node cannot give is `not available` or `not computable`, never zero; a counter of a
// day the tool did not run is `not sampled`; a day with one node only is `NOT CROSS-CHECKED`.
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt::Write as _,
    fs,
    io::Write as _,
    net::IpAddr,
    path::{Path, PathBuf},
};

use tari_common::configuration::Network;
use tari_core::{
    blocks::{agc_block::AgcBlock, genesis_block::get_agc_genesis_block},
    chain_storage::agc_state::audit::{fold_for_network, fold_from_snapshot, AuditError, BlockFacts, FoldAwardRow, FoldSnapshot, PoolFold},
};
use tari_transaction_components::consensus::{consensus_constants::AGC_TARGET_BLOCK_TIME, ConsensusConstants};

use crate::grpc::agc_digest_routes::MAX_DIGEST_RANGE;

// ---- constants ---------------------------------------------------------------------------------------------------------------------------------------

/// The most blocks one run reads from one node (I-10: a hostile node can make the tool read at most this many in a run). Two years of blocks at the
/// 60 s target; a first run over a longer chain finishes on the next run, because the fold resumes after every closed day.
pub const DEFAULT_MAX_BLOCKS: u64 = 1_051_200;

pub const EXIT_CLEAN: u8 = 0;
pub const EXIT_NOTICE: u8 = 10;
pub const EXIT_DISAGREEMENT: u8 = 11;
pub const EXIT_ERROR: u8 = 12;
pub const EXIT_USAGE: u8 = 64;

/// The one fixed sentence about what the report is.
pub const DISCLAIMER: &str = "This report measures what the chain costs a node. It does not say why anyone sent a payment.";

/// The one fixed sentence about the projection columns.
pub const PROJECTION_SENTENCE: &str =
    "The projected year of disk is a projection from the median, not a measurement of a node's disk (Story 4.8 measures that, DW-803).";

/// The one fixed sentence about the counters.
pub const COUNTER_SENTENCE: &str = "Refusals, drops and archive counts are samples taken when the tool runs: a row holds the change since the previous run, \
     and a day the tool did not run says `not sampled`, never zero.";

pub const NOT_SAMPLED: &str = "not sampled";
pub const NOT_CROSS_CHECKED: &str = "NOT CROSS-CHECKED";

/// The history file's name, the state file's, and a notice file's prefix: the names no other crate may read (`digest_guards.rs`).
pub const HISTORY_FILE: &str = "digest-history.csv";
pub const STATE_FILE: &str = "digest-state.csv";
pub const NOTICE_PREFIX: &str = "NOTICE-";

const SECS_PER_DAY: u64 = 86_400;
const SECS_PER_YEAR: u64 = 365 * SECS_PER_DAY;

/// The blocks a year holds at the network's target block time (never a literal).
pub fn blocks_per_year() -> u128 {
    u128::from(SECS_PER_YEAR / AGC_TARGET_BLOCK_TIME)
}

// ---- dates -------------------------------------------------------------------------------------------------------------------------------------------

/// The UTC day number (days since 1970-01-01) of a Unix time.
pub fn day_of(unix: u64) -> u64 {
    unix / SECS_PER_DAY
}

/// `YYYY-MM-DD` of a day number (Hinnant's civil-from-days).
pub fn date_of(day: u64) -> String {
    let z = day as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    format!("{y:04}-{m:02}-{d:02}")
}

/// The day number of a `YYYY-MM-DD` date.
pub fn day_from_date(date: &str) -> Option<u64> {
    let mut it = date.split('-');
    let (y, m, d): (i64, i64, i64) = (it.next()?.parse().ok()?, it.next()?.parse().ok()?, it.next()?.parse().ok()?);
    if it.next().is_some() || !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    u64::try_from(days).ok().filter(|n| date_of(*n) == date)
}

// ---- one block, one day ------------------------------------------------------------------------------------------------------------------------------

/// What a block cost, as the fold derived it. `exact` is `None` when the block was read by a fold that does not hold the chain from height 1 (the
/// windows and the pool cannot be known): only the weight and the payments' own figures are then given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockRec {
    pub height: u64,
    /// The header's timestamp, seconds since the Unix epoch.
    pub timestamp: u64,
    /// The block's FEE WEIGHT (Story 17.18, the header left out): what the width rule reads, so what "above the median" is judged on.
    pub weight: u128,
    /// The whole block's bytes, header included: what the day added to a node's storage.
    pub block_bytes: u128,
    /// The fees the block's payments (both lists) pay.
    pub payment_fees: u128,
    /// The wire bytes of the block's payments (both lists).
    pub payment_wire_bytes: u128,
    pub exact: Option<Exact>,
}

/// The figures that need the whole chain behind the block.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exact {
    /// `M` as of the parent.
    pub effective_median: u128,
    pub short_median: u128,
    pub long_median: u128,
    pub penalty: u128,
    /// `(owed, epoch)` of every payment input (Story 24.7a: a payment carries no age; the epoch it names bounds every age it can have).
    pub payments: Vec<(u128, u32)>,
    pub pool: u128,
    pub in_tree: u128,
}

impl BlockRec {
    pub fn from_facts(f: &BlockFacts) -> BlockRec {
        BlockRec {
            height: f.height,
            timestamp: f.timestamp,
            weight: f.weight,
            block_bytes: f.encoded_bytes,
            payment_fees: f.payment_fees,
            payment_wire_bytes: f.payment_wire_bytes,
            exact: Some(Exact {
                effective_median: f.effective_median,
                short_median: f.short_median,
                long_median: f.long_median,
                penalty: f.penalty,
                payments: f.payments.clone(),
                pool: f.totals.pool,
                in_tree: f.totals.in_tree,
            }),
        }
    }
}

/// Whether each of the last `SHORT_WINDOW_BLOCKS` blocks was above the effective median as of its parent. Kept across days (and across runs).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WindowState {
    flags: VecDeque<bool>,
    above: u64,
}

impl WindowState {
    /// Joins a block's flag; returns how many of the last `SHORT_WINDOW_BLOCKS` blocks are above their medians.
    pub fn push(&mut self, above_median: bool) -> u64 {
        self.flags.push_back(above_median);
        self.above += u64::from(above_median);
        while self.flags.len() as u64 > phase1_math::SHORT_WINDOW_BLOCKS {
            if self.flags.pop_front() == Some(true) {
                self.above -= 1;
            }
        }
        self.above
    }

    pub fn above(&self) -> u64 {
        self.above
    }

    fn to_bits(&self) -> String {
        self.flags.iter().map(|f| if *f { '1' } else { '0' }).collect()
    }

    fn from_bits(bits: &str) -> Option<WindowState> {
        let mut w = WindowState::default();
        for c in bits.chars() {
            match c {
                '0' => w.push(false),
                '1' => w.push(true),
                _ => return None,
            };
        }
        Some(w)
    }
}

/// The columns that need the width windows behind the day.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowCols {
    /// The maximum over the day's blocks of `short median x 1000 / long median` (integer thousandths).
    pub short_over_long_max_milli: u128,
    /// True when at some block of the day the short median was more than twice the long one (exact, not the truncated ratio).
    pub short_over_twice_long: bool,
    /// Blocks among the last `SHORT_WINDOW_BLOCKS` above their effective median, after the day's last block, and the maximum over the day.
    pub above_median_last: u64,
    pub above_median_max: u64,
    /// `phase1_math::width_penalty` summed over the day.
    pub penalty_burned: u128,
    pub effective_median_close: u128,
    /// `[DERIVED]` Since Story 17.18 `M` is a median of FEE WEIGHTS, so each figure adds the headers back on top, unscaled. FULL: `M x
    /// blocks_per_year` plus the day's mean header bytes a block (`pow_data` included, which a miner can now add free of the width penalty) x
    /// `blocks_per_year`. PRUNED: `M x blocks_per_year` scaled by a pruned payment's bytes over a full one's, plus the 155 B stripped header a
    /// pruned record keeps (Story 15.2: no `pow_data`) x `blocks_per_year`.
    pub projected_year_bytes_full: u128,
    pub projected_year_bytes_pruned: u128,
}

/// The columns that need the pool total (the whole chain from height 1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoolCols {
    pub pool_close: u128,
    pub in_tree_close: u128,
    /// Aged spends with `(owed - 1) x W_n >= in_tree(h)` (`docs/security/soundness-break-playbook.md` section 7), per input, and the first height.
    pub tripwire_count: u64,
    pub tripwire_first_height: Option<u64>,
}

/// One day of one node's chain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DayRow {
    pub day: u64,
    pub blocks: u64,
    pub first_height: u64,
    pub last_height: u64,
    pub bytes_added: u128,
    pub payment_fees: u128,
    /// `FEE_PRICE_PER_BYTE x` the wire bytes of the day's payments.
    pub fee_floor_price: u128,
    /// The day's payments paid at least the floor price. Always true on a valid chain; `false` is printed as a plain anomaly.
    pub paid_floor: bool,
    /// `Err` is the reason the column could not be computed (`not computable: ...`).
    pub window: Result<WindowCols, String>,
    pub pool: Result<PoolCols, String>,
}

/// The names of the chain columns, in order (a history row's middle).
pub const CHAIN_COLUMNS: [&str; 19] = [
    "blocks",
    "first_height",
    "last_height",
    "bytes_added",
    "payment_fees",
    "fee_floor_price",
    "paid_floor",
    "short_over_long_max_milli",
    "short_over_twice_long",
    "above_median_last",
    "above_median_max",
    "penalty_burned",
    "effective_median_close",
    "projected_year_bytes_full",
    "projected_year_bytes_pruned",
    "pool_close",
    "in_tree_close",
    "tripwire_count",
    "tripwire_first_height",
];

impl DayRow {
    /// `(name, text)` for every chain column, in [`CHAIN_COLUMNS`]' order.
    pub fn chain_columns(&self) -> Vec<(&'static str, String)> {
        let mut v: Vec<String> = vec![
            self.blocks.to_string(),
            self.first_height.to_string(),
            self.last_height.to_string(),
            self.bytes_added.to_string(),
            self.payment_fees.to_string(),
            self.fee_floor_price.to_string(),
            self.paid_floor.to_string(),
        ];
        match &self.window {
            Ok(w) => v.extend([
                w.short_over_long_max_milli.to_string(),
                w.short_over_twice_long.to_string(),
                w.above_median_last.to_string(),
                w.above_median_max.to_string(),
                w.penalty_burned.to_string(),
                w.effective_median_close.to_string(),
                w.projected_year_bytes_full.to_string(),
                w.projected_year_bytes_pruned.to_string(),
            ]),
            Err(why) => v.extend(std::iter::repeat(why.clone()).take(8)),
        }
        match &self.pool {
            Ok(p) => v.extend([
                p.pool_close.to_string(),
                p.in_tree_close.to_string(),
                p.tripwire_count.to_string(),
                p.tripwire_first_height.map_or_else(|| "none".to_string(), |h| h.to_string()),
            ]),
            Err(why) => v.extend(std::iter::repeat(why.clone()).take(4)),
        }
        CHAIN_COLUMNS.iter().copied().zip(v).collect()
    }
}

/// Whether an aged spend of `owed` at `age` cannot be honest at a block whose tree holds `in_tree`: `(owed - 1) x W_n >= in_tree` with
/// `W_n = 2^64 / (2^64 - k(n))`, in integers (`(owed - 1) x 2^64 >= in_tree x (2^64 - k(n))`), `k` from the frozen table. An age of 0 shows nothing.
pub fn tripwire(owed: u128, age: u32, in_tree: u128, k: &phase1_math::KTable) -> bool {
    if age == 0 || owed == 0 {
        return false;
    }
    let deficit = phase1_math::SCALE.saturating_sub(k.k(age));
    if deficit == 0 {
        return false;
    }
    let lhs = (owed - 1).checked_mul(phase1_math::SCALE);
    let rhs = in_tree.checked_mul(deficit);
    match (lhs, rhs) {
        (Some(l), Some(r)) => l >= r,
        // The right side does not fit a u128, so it is larger than any left side that does.
        (Some(_), None) => false,
        // The left side overflows, so `owed - 1 >= 2^64`; the right side (a tree total times a deficit below 2^64) cannot reach that, so the spend is flagged.
        (None, _) => true,
    }
}

/// **A day's row from its blocks** (in height order, all of one UTC day). `window` carries the last `SHORT_WINDOW_BLOCKS` above-median flags in and
/// out. `not_computable` is the reason the exact columns would carry if a block has no `exact` part.
pub fn day_row(day: u64, recs: &[BlockRec], window: &mut WindowState, k: &phase1_math::KTable, not_computable: &str) -> DayRow {
    let bytes_added: u128 = recs.iter().map(|r| r.block_bytes).sum();
    let payment_fees: u128 = recs.iter().map(|r| r.payment_fees).sum();
    let wire: u128 = recs.iter().map(|r| r.payment_wire_bytes).sum();
    let fee_floor_price = phase1_math::FEE_PRICE_PER_BYTE * wire;
    let all_exact = !recs.is_empty() && recs.iter().all(|r| r.exact.is_some());
    let (win, pool) = if all_exact {
        let (mut ratio_max, mut twice, mut last_above, mut max_above) = (0u128, false, 0u64, 0u64);
        let (mut penalty, mut trip, mut first_trip) = (0u128, 0u64, None);
        for r in recs {
            let e = r.exact.as_ref().expect("all_exact");
            let ratio = e.short_median.saturating_mul(1_000) / e.long_median.max(1);
            ratio_max = ratio_max.max(ratio);
            twice |= e.short_median > 2 * e.long_median;
            last_above = window.push(r.weight > e.effective_median);
            max_above = max_above.max(last_above);
            penalty += e.penalty;
            // Story 24.7a (DW-2105): the call on `owed` alone, `tripwire(owed, min(epoch, 7,909), in_tree)`. ⚠️ It is WEAKER than the check on the true age
            // the statement used to carry: it assumes every spent note is as old as the chain (where the most is owed), so a false `owed` on a young
            // note passes unless it exceeds what the whole tree would owe at that greatest age; from epoch 7,909 on it says only `owed - 1 >= in_tree`,
            // and in epoch 0 it says nothing. A tripwire for a broken proof system, never a validity rule (`digest_tests` pins that it never fires on an
            // honest spend).
            let last_age = u32::try_from(k.len().saturating_sub(1)).unwrap_or(u32::MAX);
            for (owed, epoch) in &e.payments {
                if tripwire(*owed, (*epoch).min(last_age), e.in_tree, k) {
                    trip += 1;
                    first_trip.get_or_insert(r.height);
                }
            }
        }
        let close = recs.last().and_then(|r| r.exact.as_ref()).expect("all_exact");
        let body = close.effective_median * blocks_per_year();
        // `all_exact` is false for an empty day, so `recs` is not empty here.
        let headers = recs.iter().map(|r| r.block_bytes.saturating_sub(r.weight)).sum::<u128>() * blocks_per_year() / recs.len() as u128;
        let full = body + headers;
        let pruned = body * tari_core::blocks::agc_block::pruned::PRUNED_PAYMENT_BYTES as u128 / tari_core::validation::payment::PAIR_WIRE_LEN as u128
            + tari_core::blocks::agc_block::pruned::PRUNED_HEADER_BYTES as u128 * blocks_per_year();
        (
            Ok(WindowCols {
                short_over_long_max_milli: ratio_max,
                short_over_twice_long: twice,
                above_median_last: last_above,
                above_median_max: max_above,
                penalty_burned: penalty,
                effective_median_close: close.effective_median,
                projected_year_bytes_full: full,
                projected_year_bytes_pruned: pruned,
            }),
            Ok(PoolCols { pool_close: close.pool, in_tree_close: close.in_tree, tripwire_count: trip, tripwire_first_height: first_trip }),
        )
    } else {
        (Err(not_computable.to_string()), Err(not_computable.to_string()))
    };
    DayRow {
        day,
        blocks: recs.len() as u64,
        first_height: recs.first().map_or(0, |r| r.height),
        last_height: recs.last().map_or(0, |r| r.height),
        bytes_added,
        payment_fees,
        fee_floor_price,
        paid_floor: payment_fees >= fee_floor_price,
        window: win,
        pool,
    }
}

/// Why a day earns a notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoticeReason {
    /// The short median was more than twice the long median at some block.
    ShortOverTwiceLong,
    /// More than half the blocks of the short window were above the effective median at some block.
    HalfWindowAboveMedian,
}

/// **The notice rule.** Both thresholds are ratios of the window symbols: twice the long median, and more than `SHORT_WINDOW_BLOCKS / 2` blocks.
pub fn notice_reasons(w: &WindowCols) -> Vec<NoticeReason> {
    let mut v = Vec::new();
    if w.short_over_twice_long {
        v.push(NoticeReason::ShortOverTwiceLong);
    }
    if w.above_median_max > phase1_math::SHORT_WINDOW_BLOCKS / 2 {
        v.push(NoticeReason::HalfWindowAboveMedian);
    }
    v
}

// ---- sources -----------------------------------------------------------------------------------------------------------------------------------------

/// One whole block as a source gave it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceBlock {
    pub height: u64,
    /// The hash the source says the block has (`None` for a block directory, which has none).
    pub hash: Option<[u8; 32]>,
    pub bytes: Vec<u8>,
}

/// A page of blocks and where to continue.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Page {
    pub blocks: Vec<SourceBlock>,
    /// Heights whose block is too large for the route (named, not served).
    pub too_large: Vec<u64>,
    pub next_height: u64,
}

/// What a node says about itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Health {
    pub tip_height: u64,
    pub tip_hash: [u8; 32],
    pub prunes: bool,
    pub pruning_floor: u64,
    pub junk_proof_refusals: Option<u64>,
    pub payments_dropped_without_verification: Option<u64>,
    pub counted_since: Option<u64>,
    pub full_archive_peers: Option<u32>,
    pub peers_seen: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SourceError {
    /// The node holds no whole block at the height asked: it prunes below `floor`.
    Pruned { floor: u64 },
    /// The routes are off or not there (`PERMISSION_DENIED`, `UNIMPLEMENTED`): the operator must name them in `grpc_server_allow_methods`.
    Unreadable(String),
    Other(String),
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SourceError::Pruned { floor } => write!(f, "pruned below {floor}"),
            SourceError::Unreadable(s) | SourceError::Other(s) => f.write_str(s),
        }
    }
}

/// Where a node's blocks and health come from. The tool is the only caller; a node never calls it.
pub trait BlockSource {
    /// The name this node's files carry (`a` or `b`) is the caller's; this is the label for messages (an address or a directory).
    fn describe(&self) -> String;
    fn health(&mut self) -> Result<Health, SourceError>;
    /// The blocks of `[start, end)` as far as the source serves them in one piece; `end - start` is at most [`MAX_DIGEST_RANGE`].
    fn blocks(&mut self, start: u64, end: u64) -> Result<Page, SourceError>;
}

/// The one address check: a plain connection goes to a loopback address, and to any other only when the operator says `--allow-remote` (D-803).
pub fn check_address(addr: &str, allow_remote: bool) -> Result<String, String> {
    let uri = if addr.contains("://") { addr.to_string() } else { format!("http://{addr}") };
    let rest = uri.split("://").nth(1).unwrap_or("");
    let authority = rest.split('/').next().unwrap_or("");
    let host = match authority.strip_prefix('[') {
        Some(v6) => v6.split(']').next().unwrap_or(""),
        None => authority.rsplit_once(':').map_or(authority, |(h, _)| h),
    };
    let loopback = host.eq_ignore_ascii_case("localhost") || host.parse::<IpAddr>().map_or(false, |ip| ip.is_loopback());
    if !loopback && !allow_remote {
        return Err(format!(
            "{addr} is not a loopback address: a plain connection to another machine needs --allow-remote (the report trusts the node it reads, D-803)"
        ));
    }
    Ok(uri)
}

/// The route hint said once when a node's two read routes are not served.
const ROUTES_HINT: &str = "add `get_agc_block_range` and `get_agc_chain_health` to `grpc_server_allow_methods`";

/// How long the tool waits to connect to a node, and for each request after it (a node that does not answer cannot hold the tool).
pub const CONNECT_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(10);
pub const REQUEST_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

/// A node read over gRPC: `GetAgcBlockRange` and `GetAgcChainHealth`, and nothing else.
pub struct GrpcSource {
    addr: String,
    rt: tokio::runtime::Runtime,
    client: minotari_app_grpc::tari_rpc::base_node_client::BaseNodeClient<tonic::transport::Channel>,
}

impl GrpcSource {
    /// Connects (refused before any connection when the address is not loopback and `allow_remote` is false).
    pub fn connect(addr: &str, allow_remote: bool) -> Result<GrpcSource, String> {
        let uri = check_address(addr, allow_remote)?;
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|e| e.to_string())?;
        let endpoint = tonic::transport::Endpoint::from_shared(uri.clone())
            .map_err(|e| format!("{uri}: {e}"))?
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(REQUEST_TIMEOUT);
        let channel = rt.block_on(endpoint.connect()).map_err(|e| format!("cannot reach {uri}: {e}"))?;
        let client = minotari_app_grpc::tari_rpc::base_node_client::BaseNodeClient::new(channel)
            .max_decoding_message_size(tari_common::MAX_GRPC_MESSAGE_SIZE);
        Ok(GrpcSource { addr: uri, rt, client })
    }
}

pub(crate) fn source_error(status: tonic::Status) -> SourceError {
    use tonic::Code;
    match status.code() {
        Code::PermissionDenied | Code::Unimplemented => SourceError::Unreadable(format!("unreadable: {ROUTES_HINT}")),
        Code::NotFound => {
            let floor = status
                .message()
                .strip_prefix("pruned below ")
                .and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next())
                .and_then(|n| n.parse().ok());
            match floor {
                Some(floor) => SourceError::Pruned { floor },
                None => SourceError::Other(status.message().to_string()),
            }
        },
        _ => SourceError::Other(format!("{}: {}", status.code(), status.message())),
    }
}

fn hash32(v: &[u8], what: &str) -> Result<[u8; 32], SourceError> {
    v.try_into().map_err(|_| SourceError::Other(format!("the node's {what} is {} bytes, not 32", v.len())))
}

impl BlockSource for GrpcSource {
    fn describe(&self) -> String {
        self.addr.clone()
    }

    fn health(&mut self) -> Result<Health, SourceError> {
        let r = self
            .rt
            .block_on(self.client.get_agc_chain_health(minotari_app_grpc::tari_rpc::AgcChainHealthRequest {}))
            .map_err(source_error)?
            .into_inner();
        Ok(Health {
            tip_height: r.tip_height,
            tip_hash: hash32(&r.tip_hash, "tip hash")?,
            prunes: r.prunes,
            pruning_floor: r.pruning_floor,
            junk_proof_refusals: r.junk_proof_refusals,
            payments_dropped_without_verification: r.payments_dropped_without_verification,
            counted_since: r.counted_since,
            full_archive_peers: r.full_archive_peers,
            peers_seen: r.peers_seen,
        })
    }

    fn blocks(&mut self, start: u64, end: u64) -> Result<Page, SourceError> {
        let r = self
            .rt
            .block_on(self.client.get_agc_block_range(minotari_app_grpc::tari_rpc::AgcRangeRequest { start_height: start, end_height: end }))
            .map_err(source_error)?
            .into_inner();
        let mut blocks = Vec::with_capacity(r.blocks.len());
        for b in r.blocks {
            blocks.push(SourceBlock { height: b.height, hash: Some(hash32(&b.hash, "block hash")?), bytes: b.block });
        }
        Ok(Page { blocks, too_large: r.too_large, next_height: r.next_height })
    }
}

/// A node's block directory (`<height:020>.agcblock`, as `KeptBlockStore` keeps them), read-only. It never calls `KeptBlockStore::in_directory`, which
/// deletes a stale `.tmp` file: this reader deletes nothing.
pub struct DirSource {
    dir: PathBuf,
    network: Network,
    blocks: BTreeSet<u64>,
    pruned: BTreeSet<u64>,
}

fn height_of(name: &str, ext: &str) -> Option<u64> {
    let stem = name.strip_suffix(ext)?.strip_suffix('.')?;
    if stem.len() != 20 || !stem.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    stem.parse().ok()
}

impl DirSource {
    pub fn open(dir: &Path, network: Network) -> Result<DirSource, String> {
        let (mut blocks, mut pruned) = (BTreeSet::new(), BTreeSet::new());
        for entry in fs::read_dir(dir).map_err(|e| format!("cannot read the block directory {}: {e}", dir.display()))? {
            let name = entry.map_err(|e| e.to_string())?.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Some(h) = height_of(name, "agcblock") {
                blocks.insert(h);
            } else if let Some(h) = height_of(name, "agcpruned") {
                pruned.insert(h);
            }
        }
        Ok(DirSource { dir: dir.to_path_buf(), network, blocks, pruned })
    }

    fn read(&self, h: u64) -> Result<Vec<u8>, SourceError> {
        let file = self.dir.join(format!("{h:020}.agcblock"));
        fs::read(&file).map_err(|e| SourceError::Other(format!("cannot read {}: {e}", file.display())))
    }

    fn floor(&self) -> u64 {
        self.pruned.iter().next_back().map_or(0, |h| h + 1)
    }
}

impl BlockSource for DirSource {
    fn describe(&self) -> String {
        self.dir.display().to_string()
    }

    fn health(&mut self) -> Result<Health, SourceError> {
        let floor = self.floor();
        // The tip is the end of the run of block files that starts at the floor (or at height 1).
        let mut tip = floor.max(1).saturating_sub(1);
        while self.blocks.contains(&(tip + 1)) {
            tip += 1;
        }
        if tip == 0 {
            return Err(SourceError::Other(format!("no block file for height 1 in {}", self.dir.display())));
        }
        let bytes = self.read(tip)?;
        let block = AgcBlock::from_bytes(&bytes).map_err(|e| SourceError::Other(format!("the file for height {tip} does not decode: {e}")))?;
        let mut tip_hash = [0u8; 32];
        tip_hash.copy_from_slice(block.header.hash_for_network(self.network).as_slice());
        Ok(Health { tip_height: tip, tip_hash, prunes: floor > 0, pruning_floor: floor, ..Health::default() })
    }

    fn blocks(&mut self, start: u64, end: u64) -> Result<Page, SourceError> {
        let mut page = Page { next_height: start, ..Page::default() };
        for h in start..end {
            if self.blocks.contains(&h) {
                page.blocks.push(SourceBlock { height: h, hash: None, bytes: self.read(h)? });
                page.next_height = h + 1;
            } else if self.pruned.contains(&h) {
                return Err(SourceError::Pruned { floor: self.floor() });
            } else {
                break;
            }
        }
        Ok(page)
    }
}

// ---- the fold of one node ----------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The fold holds the chain from height 1: every column is exact.
    Complete,
    /// The fold began at `since` (the first block this tool could read): the windows and the pool are unknown, and are said to be.
    Partial { since: u64 },
}

/// The state of one node's fold between runs.
pub struct NodeFold {
    pub mode: Mode,
    pub next_height: u64,
    pub last_hash: Option<[u8; 32]>,
    pub fold: Option<PoolFold>,
    pub weights: Vec<u32>,
    pub window: WindowState,
}

/// What a run keeps of a fold at the end of its last closed day.
pub struct Saved {
    pub mode: Mode,
    pub next_height: u64,
    pub last_hash: Option<[u8; 32]>,
    pub snapshot: Option<FoldSnapshot>,
    pub weights_len: usize,
    pub window: WindowState,
}

fn genesis_hash(network: Network) -> [u8; 32] {
    let mut h = [0u8; 32];
    h.copy_from_slice(get_agc_genesis_block(network).hash_for_network(network).as_slice());
    h
}

impl NodeFold {
    /// A fold at the genesis: height 1 next.
    pub fn fresh(network: Network) -> NodeFold {
        NodeFold {
            mode: Mode::Complete,
            next_height: 1,
            last_hash: Some(genesis_hash(network)),
            fold: Some(fold_for_network(network)),
            weights: Vec::new(),
            window: WindowState::default(),
        }
    }

    fn partial_from(height: u64) -> NodeFold {
        NodeFold { mode: Mode::Partial { since: height }, next_height: height, last_hash: None, fold: None, weights: Vec::new(), window: WindowState::default() }
    }

    fn saved(&self) -> Saved {
        Saved {
            mode: self.mode.clone(),
            next_height: self.next_height,
            last_hash: self.last_hash,
            snapshot: self.fold.as_ref().map(PoolFold::snapshot),
            weights_len: self.weights.len(),
            window: self.window.clone(),
        }
    }

    fn not_computable(&self) -> String {
        match self.mode {
            Mode::Partial { since } => format!("not computable: no whole block below {since}"),
            Mode::Complete => "not computable".to_string(),
        }
    }
}

fn fold_file(out: &Path, label: &str) -> PathBuf {
    out.join(format!("digest-fold-{label}.state"))
}

fn weights_file(out: &Path, label: &str) -> PathBuf {
    out.join(format!("digest-weights-{label}.dat"))
}

fn hex32(h: &[u8; 32]) -> String {
    h.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

/// Writes a file whole through a temporary beside it, so a stop leaves the old file or the new one.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("tmp-write");
    let mut f = fs::File::create(&tmp).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    f.write_all(bytes).and_then(|()| f.sync_all()).map_err(|e| format!("cannot write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("cannot replace {}: {e}", path.display()))
}

impl Saved {
    fn persist(&self, out: &Path, label: &str, network: Network, weights: &[u32]) -> Result<(), String> {
        let mut s = String::from("agc_digest fold v1\n");
        let _ = writeln!(s, "network {network:?}");
        match &self.mode {
            Mode::Complete => s.push_str("mode complete\n"),
            Mode::Partial { since } => {
                let _ = writeln!(s, "mode partial {since}");
            },
        }
        let _ = writeln!(s, "next_height {}", self.next_height);
        let _ = writeln!(s, "last_hash {}", self.last_hash.as_ref().map_or_else(|| "none".to_string(), hex32));
        let _ = writeln!(s, "window {}", self.window.to_bits());
        if let Some(snap) = &self.snapshot {
            let _ = writeln!(s, "maturity {}", snap.maturity);
            let _ = writeln!(s, "generated {}", snap.generated);
            let _ = writeln!(s, "pool {}", snap.pool);
            let _ = writeln!(s, "immature {}", snap.immature);
            let recent: Vec<String> = snap.recent.iter().map(u128::to_string).collect();
            let _ = writeln!(s, "recent {}", recent.join(","));
            for r in &snap.awards {
                let _ = writeln!(
                    s,
                    "award {} {} {} {} {} {} {} {}",
                    hex32(&r.c),
                    r.city,
                    r.total,
                    r.progress_bps,
                    r.released,
                    r.expiry_epoch,
                    hex32(&r.code),
                    u8::from(r.bound)
                );
            }
            let bytes: Vec<u8> = weights[..self.weights_len].iter().flat_map(|w| w.to_le_bytes()).collect();
            write_atomic(&weights_file(out, label), &bytes)?;
        }
        write_atomic(&fold_file(out, label), s.as_bytes())
    }
}

/// Reads a node's fold from `--out`, or starts one at the genesis when there is none. A file that is not this tool's, or is for another network, or
/// whose weights do not match its height, is refused by name.
pub fn load_fold(out: &Path, label: &str, network: Network) -> Result<NodeFold, String> {
    let path = fold_file(out, label);
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(NodeFold::fresh(network)),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    let bad = |why: &str| format!("{} is not a fold this tool wrote ({why}): delete it to start the node's fold again", path.display());
    let mut lines = text.lines();
    if lines.next() != Some("agc_digest fold v1") {
        return Err(bad("wrong first line"));
    }
    let (mut net, mut mode, mut next, mut last, mut window) = (None, None, None, None, None);
    let (mut maturity, mut generated, mut pool, mut immature, mut recent) = (None, None, None, None, None);
    let mut awards = Vec::new();
    for line in lines {
        let (key, rest) = line.split_once(' ').unwrap_or((line, ""));
        match key {
            "network" => net = Some(rest.to_string()),
            "mode" => mode = Some(rest.to_string()),
            "next_height" => next = rest.parse::<u64>().ok(),
            "last_hash" => last = Some(if rest == "none" { None } else { Some(unhex32(rest).ok_or_else(|| bad("last_hash"))?) }),
            "window" => window = WindowState::from_bits(rest),
            "maturity" => maturity = rest.parse::<u64>().ok(),
            "generated" => generated = rest.parse::<u128>().ok(),
            "pool" => pool = rest.parse::<u128>().ok(),
            "immature" => immature = rest.parse::<u128>().ok(),
            "recent" => {
                recent = Some(if rest.is_empty() {
                    Vec::new()
                } else {
                    rest.split(',').map(|v| v.parse::<u128>().map_err(|_| bad("recent"))).collect::<Result<Vec<_>, _>>()?
                })
            },
            "award" => {
                let f: Vec<&str> = rest.split(' ').collect();
                let parsed = (|| {
                    Some(FoldAwardRow {
                        c: unhex32(f.first()?)?,
                        city: f.get(1)?.parse().ok()?,
                        total: f.get(2)?.parse().ok()?,
                        progress_bps: f.get(3)?.parse().ok()?,
                        released: f.get(4)?.parse().ok()?,
                        expiry_epoch: f.get(5)?.parse().ok()?,
                        code: unhex32(f.get(6)?)?,
                        bound: match *f.get(7)? {
                            "0" => false,
                            "1" => true,
                            _ => return None,
                        },
                    })
                })();
                awards.push(parsed.ok_or_else(|| bad("award (an older fold file: delete it to start the node's fold again)"))?);
            },
            _ => return Err(bad("an unknown line")),
        }
    }
    if net.as_deref() != Some(&format!("{network:?}")) {
        return Err(format!("{} is for network {}, this run is for {network:?}", path.display(), net.unwrap_or_default()));
    }
    let next_height = next.filter(|n| *n >= 1).ok_or_else(|| bad("next_height"))?;
    let last_hash = last.ok_or_else(|| bad("last_hash"))?;
    let window = window.ok_or_else(|| bad("window"))?;
    let mode = mode.ok_or_else(|| bad("mode"))?;
    if let Some(since) = mode.strip_prefix("mode partial ").or_else(|| mode.strip_prefix("partial ")) {
        let since = since.parse().map_err(|_| bad("mode"))?;
        return Ok(NodeFold { mode: Mode::Partial { since }, next_height, last_hash, fold: None, weights: Vec::new(), window });
    }
    if mode != "complete" {
        return Err(bad("mode"));
    }
    let snapshot = FoldSnapshot {
        next_height,
        maturity: maturity.ok_or_else(|| bad("maturity"))?,
        generated: generated.ok_or_else(|| bad("generated"))?,
        pool: pool.ok_or_else(|| bad("pool"))?,
        immature: immature.ok_or_else(|| bad("immature"))?,
        recent: recent.ok_or_else(|| bad("recent"))?,
        blocks_per_epoch: ConsensusConstants::agc_blocks_per_epoch(network),
        awards,
    };
    let raw = fs::read(weights_file(out, label)).map_err(|e| format!("cannot read the weights of node {label}: {e}"))?;
    if Some(raw.len() as u64) != (next_height - 1).checked_mul(4) {
        return Err(bad("the weights file does not match the height"));
    }
    let weights: Vec<u32> = raw.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect();
    let wide: Vec<u128> = weights.iter().map(|w| u128::from(*w)).collect();
    let fold = fold_from_snapshot(&snapshot, &wide).map_err(|e| format!("the fold of node {label} cannot be put back: {e}"))?;
    Ok(NodeFold { mode: Mode::Complete, next_height, last_hash, fold: Some(fold), weights, window })
}

// ---- reading one node --------------------------------------------------------------------------------------------------------------------------------

/// What a run needs to read a node.
pub struct ReadParams<'a> {
    pub network: Network,
    /// The day number of the run's own time: a day below it is closed.
    pub today: u64,
    pub max_blocks: u64,
    pub k: &'a phase1_math::KTable,
}

/// Everything one node gave in one run.
pub struct NodeRead {
    pub describe: String,
    pub health: Option<Health>,
    /// Every day the run touched, closed or not.
    pub days: BTreeMap<u64, DayRow>,
    pub closed: BTreeSet<u64>,
    /// The first height the tool could not read (and the floor it met): days between the last row and the first block read are unavailable.
    pub gap: Option<(u64, u64)>,
    /// The day of the first block read this run.
    pub first_read_day: Option<u64>,
    pub too_large: Vec<u64>,
    pub hashes: BTreeMap<u64, [u8; 32]>,
    /// Where to resume next run (the end of the last closed day), if this run closed one.
    pub checkpoint: Option<Saved>,
    pub weights: Vec<u32>,
    /// A named error that stops this node's totals (exit 12).
    pub fault: Option<String>,
    /// Why the node could not be read at all.
    pub unreadable: Option<String>,
    pub mode: Mode,
}

impl NodeRead {
    fn empty(describe: String, mode: Mode) -> NodeRead {
        NodeRead {
            describe,
            health: None,
            days: BTreeMap::new(),
            closed: BTreeSet::new(),
            gap: None,
            first_read_day: None,
            too_large: Vec::new(),
            hashes: BTreeMap::new(),
            checkpoint: None,
            weights: Vec::new(),
            fault: None,
            unreadable: None,
            mode,
        }
    }
}

fn light_rec(block: &AgcBlock, weight: u128, block_bytes: u128) -> BlockRec {
    let payment_fees: u128 =
        block.body.payments.iter().map(|p| u128::from(p.fee)).chain(block.body.two_input_payments.iter().map(|p| u128::from(p.fee))).sum();
    let payment_wire_bytes: u128 =
        block.body.payments.iter().map(|p| u128::from(p.wire_size())).chain(block.body.two_input_payments.iter().map(|p| u128::from(p.wire_size()))).sum();
    BlockRec { height: block.header.height, timestamp: block.header.timestamp.as_u64(), weight, block_bytes, payment_fees, payment_wire_bytes, exact: None }
}

/// **Reads one node**: its health, then its blocks from where its fold stopped, folding each and grouping them into UTC days.
pub fn read_node(src: &mut dyn BlockSource, mut fold: NodeFold, p: &ReadParams) -> NodeRead {
    let mut r = NodeRead::empty(src.describe(), fold.mode.clone());
    let health = match src.health() {
        Ok(h) => h,
        Err(e) => {
            r.unreadable = Some(e.to_string());
            return r;
        },
    };
    let floor = if health.prunes { health.pruning_floor } else { 0 };
    r.health = Some(health.clone());
    // Blocks below the node's floor are gone: the fold cannot continue across the gap, so it begins again at the floor and says what it cannot know.
    if floor > fold.next_height {
        r.gap = Some((fold.next_height, floor));
        fold = NodeFold::partial_from(floor);
        r.mode = fold.mode.clone();
    }
    let tip_end = health.tip_height.saturating_add(1);
    if fold.next_height > tip_end {
        r.fault = Some(format!(
            "the node's tip {} is behind the record already read (next height {}): the node was rolled back or replaced",
            health.tip_height, fold.next_height
        ));
        return r;
    }
    let end = tip_end.min(fold.next_height.saturating_add(p.max_blocks));
    let reached_tip = end == tip_end;
    let mut cur_day: Option<u64> = None;
    let mut day_recs: Vec<BlockRec> = Vec::new();
    let mut stopped = false;
    let mut cur = fold.next_height;

    // Finishes the day in progress: its row, and (a closed day) the state to resume from.
    macro_rules! finish_day {
        ($closed:expr) => {
            if let Some(d) = cur_day.take() {
                let nc = fold.not_computable();
                let row = day_row(d, &day_recs, &mut fold.window, p.k, &nc);
                r.days.insert(d, row);
                if $closed && d < p.today {
                    r.closed.insert(d);
                    r.checkpoint = Some(fold.saved());
                }
                day_recs.clear();
            }
        };
    }

    'pages: while cur < end && !stopped {
        let page_end = end.min(cur + MAX_DIGEST_RANGE);
        let page = match src.blocks(cur, page_end) {
            Ok(page) => page,
            Err(SourceError::Pruned { floor }) => {
                // The node pruned a block we still needed (it moved its floor since the health read).
                r.gap.get_or_insert((cur, floor));
                r.fault = Some(format!("the node holds no whole block below {floor}, and height {cur} was needed"));
                stopped = true;
                break;
            },
            Err(e) => {
                r.fault = Some(format!("the node could not give the blocks from height {cur}: {e}"));
                stopped = true;
                break;
            },
        };
        // A node cannot make the tool read more than it asked for: a longer page is a named fault, so `--max-blocks` and the range bound hold.
        if page.blocks.len() as u64 > page_end - cur {
            r.fault = Some(format!("the node gave {} blocks where at most {} were asked from height {cur}", page.blocks.len(), page_end - cur));
            stopped = true;
            break;
        }
        // Only a height inside the page asked for counts: a hostile node cannot stop the read by naming one outside it.
        let first_too_large = page.too_large.iter().copied().filter(|h| (cur..page_end).contains(h)).min();
        if let Some(h) = first_too_large {
            r.too_large.push(h);
        }
        let before = cur;
        for sb in page.blocks {
            if first_too_large.is_some_and(|t| sb.height > t) {
                stopped = true;
                break;
            }
            if sb.height != cur {
                r.fault = Some(format!("the node gave a block for height {} where {cur} was asked", sb.height));
                stopped = true;
                break 'pages;
            }
            let block = match AgcBlock::from_bytes(&sb.bytes) {
                Ok(b) => b,
                Err(e) => {
                    r.fault = Some(format!("the block bytes for height {cur} do not decode: {e}"));
                    stopped = true;
                    break 'pages;
                },
            };
            let hash = {
                let mut h = [0u8; 32];
                h.copy_from_slice(block.header.hash_for_network(p.network).as_slice());
                h
            };
            let (weight, block_bytes) = match block.fee_weight().and_then(|w| Ok((w as u128, block.encoded_len()? as u128))) {
                Ok(w) => w,
                Err(e) => {
                    r.fault = Some(format!("block {cur}: {e}"));
                    stopped = true;
                    break 'pages;
                },
            };
            let bad = if block.header.height != cur {
                Some(format!("the block for height {cur} says it is at height {}", block.header.height))
            } else if sb.hash.is_some_and(|h| h != hash) {
                Some(format!("the node's hash for height {cur} is not the hash of the block it served"))
            } else if fold.last_hash.is_some_and(|prev| block.header.prev_hash.as_slice() != prev) {
                Some(format!(
                    "block {cur} does not continue from the last block this tool folded (a reorganisation across a closed day, or another chain): delete the digest's fold files for this node to start it again"
                ))
            } else {
                block.check_body_root_for_network(p.network).err().map(|e| format!("block {cur}: the body is not the one its header commits to: {e}"))
            };
            if let Some(why) = bad {
                r.fault = Some(why);
                stopped = true;
                break 'pages;
            }
            // The day, never going backwards: a block stamped earlier than its predecessor's day belongs to the predecessor's day.
            let d = day_of(block.header.timestamp.as_u64()).max(cur_day.unwrap_or(0));
            if cur_day.is_some_and(|c| c != d) {
                // The fold is exactly at the end of the finished day here: this is where a closed day is kept.
                finish_day!(true);
            }
            cur_day = Some(d);
            r.first_read_day.get_or_insert(d);
            let rec = match fold.fold.as_mut() {
                Some(pool_fold) => match pool_fold.step_facts(&block) {
                    Ok((_, _, facts)) => BlockRec::from_facts(&facts),
                    Err(e @ AuditError::PoolUnderflow { .. }) => {
                        r.fault = Some(format!("the note-pool total fails at height {cur}: {e}; no further day of this node is totalled"));
                        stopped = true;
                        break 'pages;
                    },
                    Err(e) => {
                        r.fault = Some(format!("block {cur} is not the chain: {e}"));
                        stopped = true;
                        break 'pages;
                    },
                },
                None => light_rec(&block, weight, block_bytes),
            };
            if fold.fold.is_some() {
                fold.weights.push(u32::try_from(weight).unwrap_or(u32::MAX));
            }
            fold.last_hash = Some(hash);
            fold.next_height = cur + 1;
            r.hashes.insert(cur, hash);
            day_recs.push(rec);
            cur += 1;
        }
        if first_too_large.is_some() {
            stopped = true;
        } else if cur == before {
            r.fault = Some(format!("the node gave no block at height {cur}"));
            stopped = true;
        }
    }
    // The last day is closed only if every block of it was seen (the tip was reached, nothing stopped the read).
    let complete = reached_tip && !stopped && cur == end;
    finish_day!(complete);
    r.weights = fold.weights;
    r.mode = fold.mode;
    r
}

// ---- history, counters, state ------------------------------------------------------------------------------------------------------------------------

/// One run's reading of a node's counters.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sample {
    pub unix: u64,
    pub label: String,
    pub refusals: Option<u64>,
    pub dropped: Option<u64>,
    pub since: Option<u64>,
    pub archives: Option<u32>,
}

fn opt<T: std::fmt::Display>(v: &Option<T>) -> String {
    v.as_ref().map_or_else(|| "na".to_string(), ToString::to_string)
}

impl Sample {
    fn line(&self) -> String {
        format!("sample,{},{},{},{},{},{}", self.unix, self.label, opt(&self.refusals), opt(&self.dropped), opt(&self.since), opt(&self.archives))
    }

    fn parse(line: &str) -> Option<Sample> {
        let f: Vec<&str> = line.split(',').collect();
        if f.len() != 7 || f[0] != "sample" {
            return None;
        }
        let o = |s: &str| if s == "na" { Some(None) } else { s.parse().ok().map(Some) };
        Some(Sample {
            unix: f[1].parse().ok()?,
            label: f[2].to_string(),
            refusals: o(f[3])?,
            dropped: o(f[4])?,
            since: o(f[5])?,
            archives: f[6].parse().ok().map_or_else(|| if f[6] == "na" { Some(None) } else { None }, |v| Some(Some(v)))?,
        })
    }
}

/// The notices already given and the counter samples taken (`digest-state.csv`).
#[derive(Clone, Debug, Default)]
pub struct DigestState {
    pub notices: BTreeSet<String>,
    pub samples: Vec<Sample>,
}

impl DigestState {
    pub fn load(out: &Path) -> Result<DigestState, String> {
        let path = out.join(STATE_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(DigestState::default()),
            Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
        };
        let mut s = DigestState::default();
        for line in text.lines().filter(|l| !l.is_empty()) {
            if let Some(date) = line.strip_prefix("notice,") {
                s.notices.insert(date.to_string());
            } else if let Some(sample) = Sample::parse(line) {
                s.samples.push(sample);
            } else {
                return Err(format!("{} holds a line this tool did not write: {line:?}", path.display()));
            }
        }
        Ok(s)
    }

    pub fn save(&self, out: &Path, now: u64) -> Result<(), String> {
        let mut s = String::new();
        for d in &self.notices {
            let _ = writeln!(s, "notice,{d}");
        }
        // Samples older than about a year and a half are no day's counters any more.
        for sample in self.samples.iter().filter(|x| x.unix + 550 * SECS_PER_DAY >= now) {
            let _ = writeln!(s, "{}", sample.line());
        }
        write_atomic(&out.join(STATE_FILE), s.as_bytes())
    }

    /// `(refusals, dropped, archives)` for `label` on `day`: the change since the previous run, or why there is none.
    pub fn counters_on(&self, label: &str, day: u64) -> (String, String, String) {
        let mine: Vec<&Sample> = self.samples.iter().filter(|s| s.label == label).collect();
        let on_day: Vec<&&Sample> = mine.iter().filter(|s| day_of(s.unix) == day).collect();
        let (Some(first), Some(last)) = (on_day.first(), on_day.last()) else {
            return (NOT_SAMPLED.to_string(), NOT_SAMPLED.to_string(), NOT_SAMPLED.to_string());
        };
        let before = mine.iter().rev().find(|s| s.unix < first.unix);
        let delta = |now: Option<u64>, prev: Option<Option<u64>>, restarted: bool| -> String {
            match (now, prev) {
                (None, _) => "not available".to_string(),
                (Some(_), None) => "no earlier sample".to_string(),
                (Some(n), Some(p)) => match (restarted, p) {
                    // The node's process restarted since the previous sample: its counter began again at zero, so the new value is the change.
                    (true, _) => n.to_string(),
                    (false, Some(p)) => n.saturating_sub(p).to_string(),
                    (false, None) => "not available".to_string(),
                },
            }
        };
        let restarted = before.is_some_and(|b| b.since != last.since);
        let refusals = delta(last.refusals, before.map(|b| b.refusals), restarted);
        let dropped = delta(last.dropped, before.map(|b| b.dropped), restarted);
        let archives = last.archives.map_or_else(|| "not available".to_string(), |a| a.to_string());
        (refusals, dropped, archives)
    }
}

/// The history file's header.
pub fn history_header() -> String {
    let mut cols = vec!["date", "network", "cross_check"];
    cols.extend(CHAIN_COLUMNS);
    cols.extend(["refusals_a", "dropped_a", "archives_a", "refusals_b", "dropped_b", "archives_b", "note"]);
    cols.join(",")
}

/// The rows already in `digest-history.csv`, as text.
#[derive(Clone, Debug, Default)]
pub struct History {
    pub header: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

impl History {
    pub fn load(out: &Path, network: Network) -> Result<History, String> {
        let path = out.join(HISTORY_FILE);
        let text = match fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(History::default()),
            Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
        };
        let mut lines = text.lines();
        let header = lines.next().unwrap_or("");
        if header != history_header() {
            return Err(format!("{} does not begin with this tool's header", path.display()));
        }
        let rows: Vec<Vec<String>> = lines.filter(|l| !l.is_empty()).map(|l| l.split(',').map(str::to_string).collect()).collect();
        if let Some(last) = rows.last() {
            if last.get(1).map(String::as_str) != Some(&format!("{network:?}")) {
                return Err(format!(
                    "{} ends with a row for network {}, and this run is for {network:?}: use another --out directory",
                    path.display(),
                    last.get(1).cloned().unwrap_or_default()
                ));
            }
        }
        Ok(History { header: header.split(',').map(str::to_string).collect(), rows })
    }

    pub fn dates(&self) -> BTreeSet<String> {
        self.rows.iter().filter_map(|r| r.first().cloned()).collect()
    }

    pub fn last_day(&self) -> Option<u64> {
        self.rows.iter().filter_map(|r| r.first().and_then(|d| day_from_date(d))).max()
    }
}

// ---- the cross-check ---------------------------------------------------------------------------------------------------------------------------------

/// What comparing a day across two nodes found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Cross {
    /// Every column both nodes could compute is equal (`skipped` names the columns one node could not give).
    Agree { skipped: Vec<&'static str> },
    /// A column differs: its name and the two values.
    Differ { column: &'static str, a: String, b: String },
    /// The nodes are on different chains: the first height whose hashes differ.
    DifferentChain { height: u64 },
    /// The second node is behind (or holds no row for the day): not compared, never "agree".
    Behind,
    /// One node could not supply the day: not possible, by name.
    NotPossible(String),
}

/// Compares two nodes' rows of one day, column by column.
pub fn compare_rows(a: &DayRow, b: &DayRow) -> Cross {
    let (mut skipped, ca, cb) = (Vec::new(), a.chain_columns(), b.chain_columns());
    for ((name, va), (_, vb)) in ca.into_iter().zip(cb) {
        if va.starts_with("not ") || vb.starts_with("not ") {
            skipped.push(name);
        } else if va != vb {
            return Cross::Differ { column: name, a: va, b: vb };
        }
    }
    Cross::Agree { skipped }
}

/// The first height at which two nodes' hashes differ, over the heights both sources named (the blocks each read, and each node's tip).
pub fn first_differing_height(a: &BTreeMap<u64, [u8; 32]>, b: &BTreeMap<u64, [u8; 32]>) -> Option<u64> {
    a.iter().find(|(h, ha)| b.get(h).is_some_and(|hb| hb != *ha)).map(|(h, _)| *h)
}

// ---- a run -------------------------------------------------------------------------------------------------------------------------------------------

pub struct RunConfig {
    pub network: Network,
    pub out: PathBuf,
    pub max_blocks: u64,
    /// Unix seconds of the run (an argument, so a test fixes the day).
    pub now: u64,
}

/// What a run printed and how it ends.
#[derive(Debug, Default)]
pub struct RunReport {
    pub exit: u8,
    pub lines: Vec<String>,
    pub notices: Vec<String>,
    pub appended: Vec<String>,
}

fn pick(a: &str) -> String {
    a.replace(',', ";").replace(['\n', '\r'], " ")
}

fn notice_text(date: &str, row: &DayRow, w: &WindowCols, reasons: &[NoticeReason], second_day: bool, checked: &str) -> String {
    let mut s = format!("NOTICE {date}: an unusual figure in the chain's block widths");
    if second_day {
        s.push_str(" (the second day running)");
    }
    s.push_str(". ");
    for r in reasons {
        match r {
            NoticeReason::ShortOverTwiceLong => {
                let _ = write!(
                    s,
                    "The short median passed twice the long median at some block today (the largest ratio is {}.{:03} times). ",
                    w.short_over_long_max_milli / 1_000,
                    w.short_over_long_max_milli % 1_000
                );
            },
            NoticeReason::HalfWindowAboveMedian => {
                let _ = write!(
                    s,
                    "More than half of a window's {} blocks were above the effective median at some block today (up to {}). ",
                    phase1_math::SHORT_WINDOW_BLOCKS,
                    w.above_median_max
                );
            },
        }
    }
    let _ = write!(
        s,
        "The day so far: {} blocks, {} bytes added, {} atomic units of width penalty burned, an effective median of {} bytes at the close. {checked}. {DISCLAIMER}",
        row.blocks, row.bytes_added, w.penalty_burned, w.effective_median_close
    );
    s
}

/// **A run**: reads the node (and the second node, if one is named), builds the days, cross-checks them, appends the closed days to the history,
/// notes the day's notice once, and says how it ends. `Err` is a usage or configuration refusal (exit 64).
pub fn run(cfg: &RunConfig, a: &mut dyn BlockSource, mut b: Option<&mut dyn BlockSource>) -> Result<RunReport, String> {
    fs::create_dir_all(&cfg.out).map_err(|e| format!("cannot create {}: {e}", cfg.out.display()))?;
    let mut report = RunReport::default();
    let k = load_k_table()?;
    let today = day_of(cfg.now);
    let params = ReadParams { network: cfg.network, today, max_blocks: cfg.max_blocks, k: &k };
    let history = match History::load(&cfg.out, cfg.network) {
        Ok(h) => h,
        Err(e) => {
            report.exit = EXIT_ERROR;
            report.lines.push(format!("refused: {e}"));
            return Ok(report);
        },
    };
    let mut state = DigestState::load(&cfg.out)?;
    let fold_b_result = if b.is_some() { load_fold(&cfg.out, "b", cfg.network) } else { Ok(NodeFold::fresh(cfg.network)) };
    let (fold_a, fold_b) = match (load_fold(&cfg.out, "a", cfg.network), fold_b_result) {
        (Ok(x), Ok(y)) => (x, y),
        (Err(e), _) | (_, Err(e)) => {
            report.exit = EXIT_ERROR;
            report.lines.push(format!("refused: {e}"));
            return Ok(report);
        },
    };
    let ra = read_node(a, fold_a, &params);
    let rb = b.as_mut().map(|src| read_node(&mut **src, fold_b, &params));

    let mut exit = EXIT_CLEAN;
    let say = |lines: &mut Vec<String>, s: String| lines.push(s);
    for (label, r) in [("a", Some(&ra)), ("b", rb.as_ref())].into_iter().filter_map(|(l, r)| r.map(|r| (l, r))) {
        if let Some(why) = &r.unreadable {
            say(&mut report.lines, format!("node {label} ({}): {why}", r.describe));
        }
        if let Some(why) = &r.fault {
            exit = EXIT_ERROR;
            say(&mut report.lines, format!("node {label} ({}): {why}", r.describe));
        }
        for h in &r.too_large {
            // Days were left unread: that is never an all-clear.
            exit = EXIT_ERROR;
            say(&mut report.lines, format!("node {label}: the block at height {h} is too large for the route; the days from it are not read"));
        }
        if let Some((from, floor)) = r.gap {
            say(&mut report.lines, format!("node {label}: not available: pruned below {floor} (the tool needed height {from}); its figures begin at the floor"));
        }
    }
    if rb.is_none() {
        say(&mut report.lines, "no second node was named: every row is NOT CROSS-CHECKED".to_string());
    } else if rb.as_ref().is_some_and(|r| r.unreadable.is_some()) && ra.unreadable.is_none() {
        say(&mut report.lines, "the second node could not be read: the run is single-node and every row is NOT CROSS-CHECKED".to_string());
    }

    // The counters this run sampled.
    for (label, r) in [("a", Some(&ra)), ("b", rb.as_ref())].into_iter().filter_map(|(l, r)| r.map(|r| (l, r))) {
        if let Some(h) = &r.health {
            state.samples.push(Sample {
                unix: cfg.now,
                label: label.to_string(),
                refusals: h.junk_proof_refusals,
                dropped: h.payments_dropped_without_verification,
                since: h.counted_since,
                archives: h.full_archive_peers,
            });
        }
    }

    // Do the two nodes name the same chain? Their hashes at common heights, tips included, come first.
    let mut ha = ra.hashes.clone();
    let mut hb = rb.as_ref().map(|r| r.hashes.clone()).unwrap_or_default();
    if let Some(h) = &ra.health {
        ha.entry(h.tip_height).or_insert(h.tip_hash);
    }
    if let Some(h) = rb.as_ref().and_then(|r| r.health.as_ref()) {
        hb.entry(h.tip_height).or_insert(h.tip_hash);
    }
    let diverge = if rb.is_some() { first_differing_height(&ha, &hb) } else { None };
    if let Some(h) = diverge {
        exit = exit.max(EXIT_DISAGREEMENT);
        say(&mut report.lines, format!("the two nodes are on different chains: the first height whose hashes differ is {h}"));
    }

    // The days: every day either node touched, and the days a pruning node could not supply.
    let mut days: BTreeSet<u64> = ra.days.keys().chain(rb.iter().flat_map(|r| r.days.keys())).copied().collect();
    let last_known = history.last_day();
    if let Some(last) = last_known.filter(|_| ra.gap.is_some() || rb.as_ref().is_some_and(|r| r.gap.is_some())) {
        if let Some(first) = ra.first_read_day.into_iter().chain(rb.as_ref().and_then(|r| r.first_read_day)).min() {
            // Bounded: a block stamped far in the future cannot make the tool list years of days.
            if first > last && first - last <= 3_660 {
                days.extend(last + 1..first);
            }
        }
    }
    let have = history.dates();
    let mut new_rows: Vec<String> = Vec::new();
    let mut notices_today: Vec<(u64, String)> = Vec::new();
    let unavailable = |r: &NodeRead| -> String {
        match r.gap {
            Some((_, floor)) => format!("not available: pruned below {floor}"),
            None => "not available".to_string(),
        }
    };
    for day in days {
        let date = date_of(day);
        let (da, db) = (ra.days.get(&day), rb.as_ref().and_then(|r| r.days.get(&day)));
        // The rows of a day each node holds COMPLETE: a day cut by `--max-blocks`, or not yet over for the node, is not a row to print or compare.
        let ca = da.filter(|_| ra.closed.contains(&day));
        let cb = db.filter(|_| rb.as_ref().is_some_and(|r| r.closed.contains(&day)));
        let primary = ca.or(cb);
        let mut note = String::new();
        let check: String = match &rb {
            None => NOT_CROSS_CHECKED.to_string(),
            Some(rbr) if rbr.unreadable.is_some() => {
                note = format!("second node: {}", rbr.unreadable.clone().unwrap_or_default());
                NOT_CROSS_CHECKED.to_string()
            },
            Some(rbr) => match (ca, cb) {
                (Some(x), Some(y)) => {
                    if diverge.is_some_and(|h| x.last_height >= h || y.last_height >= h) {
                        note = format!("first differing height {}", diverge.unwrap_or(0));
                        "different chain".to_string()
                    } else {
                        match compare_rows(x, y) {
                            Cross::Agree { skipped } if skipped.is_empty() => "cross-checked".to_string(),
                            Cross::Agree { skipped } => {
                                note = format!("not possible for {}", skipped.join(" "));
                                "cross-checked in part".to_string()
                            },
                            Cross::Differ { column, a, b } => {
                                exit = exit.max(EXIT_DISAGREEMENT);
                                note = format!("{column}: node a {} / node b {}", pick(&a), pick(&b));
                                "DISAGREE".to_string()
                            },
                            other => format!("{other:?}"),
                        }
                    }
                },
                (Some(_), None) if rbr.gap.is_some() && rbr.first_read_day.is_some_and(|f| day < f) => {
                    note = format!("node b: {}; comparison not possible", unavailable(rbr));
                    NOT_CROSS_CHECKED.to_string()
                },
                (Some(_), None) => "second node behind; not compared".to_string(),
                (None, Some(_)) => {
                    note = format!("node a: {}; comparison not possible", if ra.unreadable.is_some() { ra.unreadable.clone().unwrap_or_default() } else { unavailable(&ra) });
                    NOT_CROSS_CHECKED.to_string()
                },
                (None, None) => NOT_CROSS_CHECKED.to_string(),
            },
        };

        // The notice (today and yesterday only, once per date): from whichever node holds the day, complete or not.
        if let Some(any) = da.or(db) {
            if let Ok(w) = &any.window {
                let reasons = notice_reasons(w);
                if !reasons.is_empty() && day + 1 >= today && !state.notices.contains(&date) {
                    let second = day.checked_sub(1).is_some_and(|d| state.notices.contains(&date_of(d)));
                    notices_today.push((day, notice_text(&date, any, w, &reasons, second, &check)));
                }
            }
            if !any.paid_floor {
                say(
                    &mut report.lines,
                    format!("{date}: an anomaly: the day's payments paid {} atomic units against a floor price of {}", any.payment_fees, any.fee_floor_price),
                );
            }
        }

        // Append the day when it is over, complete and not yet in the history (an existing date is never rewritten).
        if day >= today || have.contains(&date) {
            continue;
        }
        let chain: Vec<String> = match primary {
            Some(p) => p.chain_columns().into_iter().map(|(_, v)| v).collect(),
            None if da.is_none() && db.is_none() => {
                // A day nobody could supply: the pruning node's floor is the reason, named.
                let why = unavailable(if ra.gap.is_some() { &ra } else { rb.as_ref().unwrap_or(&ra) });
                CHAIN_COLUMNS.iter().map(|_| why.clone()).collect()
            },
            None => continue,
        };
        let (r_a, d_a, ar_a) = state.counters_on("a", day);
        let (r_b, d_b, ar_b) = if rb.is_some() {
            state.counters_on("b", day)
        } else {
            ("not available".to_string(), "not available".to_string(), "not available".to_string())
        };
        let mut fields = vec![date.clone(), format!("{:?}", cfg.network), check.clone()];
        fields.extend(chain);
        fields.extend([r_a, d_a, ar_a, r_b, d_b, ar_b, pick(&note)]);
        new_rows.push(fields.join(","));
        report.appended.push(date.clone());
    }

    // Notices: a message on stdout, a file, a marker, and exit 10 (unless something worse).
    for (day, text) in &notices_today {
        let date = date_of(*day);
        report.notices.push(text.clone());
        report.lines.push(text.clone());
        state.notices.insert(date.clone());
        fs::write(cfg.out.join(format!("{NOTICE_PREFIX}{date}.txt")), format!("{text}\n")).map_err(|e| format!("cannot write the notice: {e}"))?;
        exit = exit.max(EXIT_NOTICE);
    }
    // The operator's own node (a) must be readable: a run that read only the second node is never an all-clear, whatever it found.
    if ra.unreadable.is_some() {
        exit = EXIT_ERROR;
        report.lines.push("node a (the operator's own node) could not be read: this run is not an all-clear".to_string());
    }

    // Persist: history first, then the fold states (a stop between them re-reads a day already in the history, which is never rewritten).
    if !new_rows.is_empty() || !cfg.out.join(HISTORY_FILE).exists() {
        let mut text = String::new();
        // A run that stopped mid-append can leave a last row with no newline; end it so the next row is not glued on.
        if let Ok(old) = fs::read(cfg.out.join(HISTORY_FILE)) {
            if !old.is_empty() && !old.ends_with(b"\n") {
                text.push('\n');
            }
        }
        if !cfg.out.join(HISTORY_FILE).exists() {
            text.push_str(&history_header());
            text.push('\n');
        }
        for row in &new_rows {
            text.push_str(row);
            text.push('\n');
        }
        let mut f = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(cfg.out.join(HISTORY_FILE))
            .map_err(|e| format!("cannot write the history: {e}"))?;
        f.write_all(text.as_bytes()).map_err(|e| format!("cannot write the history: {e}"))?;
    }
    for (label, r) in [("a", Some(&ra)), ("b", rb.as_ref())].into_iter().filter_map(|(l, r)| r.map(|r| (l, r))) {
        if r.fault.is_none() {
            if let Some(saved) = &r.checkpoint {
                saved.persist(&cfg.out, label, cfg.network, &r.weights)?;
            }
        } else if let Some(saved) = &r.checkpoint {
            // A closed day before the fault is still good.
            saved.persist(&cfg.out, label, cfg.network, &r.weights)?;
        }
    }
    state.save(&cfg.out, cfg.now)?;
    for d in &report.appended {
        report.lines.push(format!("{d}: row written"));
    }
    report.exit = exit;
    if exit == EXIT_CLEAN {
        report.lines.push("no notice, no disagreement, no error".to_string());
    }
    Ok(report)
}

// ---- the week ----------------------------------------------------------------------------------------------------------------------------------------

/// The unit each history column is in (for `week`).
fn unit_of(column: &str) -> &'static str {
    match column {
        "bytes_added" | "effective_median_close" | "projected_year_bytes_full" | "projected_year_bytes_pruned" => "bytes",
        "payment_fees" | "fee_floor_price" | "penalty_burned" | "pool_close" | "in_tree_close" => "atomic units",
        "short_over_long_max_milli" => "thousandths",
        "blocks" | "above_median_last" | "above_median_max" | "tripwire_count" => "blocks or spends",
        "first_height" | "last_height" | "tripwire_first_height" => "height",
        "refusals_a" | "refusals_b" | "dropped_a" | "dropped_b" => "payments, change since last run",
        "archives_a" | "archives_b" => "peers",
        _ => "",
    }
}

/// **The last seven rows**, as a table: one line per column with its unit, one column per day.
pub fn week(out: &Path) -> Result<String, String> {
    let path = out.join(HISTORY_FILE);
    let text = fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e} (run `agc_digest run` first)", path.display()))?;
    let mut lines = text.lines();
    let header: Vec<&str> = lines.next().ok_or("the history is empty")?.split(',').collect();
    if header.join(",") != history_header() {
        return Err(format!("{} does not begin with this tool's header", path.display()));
    }
    let rows: Vec<Vec<&str>> = lines.filter(|l| !l.is_empty()).map(|l| l.split(',').collect()).collect();
    if rows.is_empty() {
        return Err("the history holds no day yet".to_string());
    }
    let last7 = &rows[rows.len().saturating_sub(7)..];
    let mut s = String::new();
    let _ = writeln!(s, "Chain health, the last {} days of {}", last7.len(), last7[0].get(1).copied().unwrap_or(""));
    let _ = writeln!(s, "{DISCLAIMER}");
    let _ = writeln!(s, "{PROJECTION_SENTENCE}");
    let _ = writeln!(s, "{COUNTER_SENTENCE}");
    let _ = writeln!(s);
    for (i, col) in header.iter().enumerate() {
        if *col == "network" {
            continue;
        }
        let unit = unit_of(col);
        let label = if unit.is_empty() { (*col).to_string() } else { format!("{col} ({unit})") };
        let cells: Vec<&str> = last7.iter().map(|r| r.get(i).copied().unwrap_or("")).collect();
        let _ = writeln!(s, "{label:<58} {}", cells.join(" | "));
    }
    for r in last7 {
        if r.get(header.len() - 1).is_some_and(|n| !n.is_empty()) {
            let _ = writeln!(s, "note {}: {}", r[0], r[header.len() - 1]);
        }
        if let Some(i) = header.iter().position(|c| *c == "paid_floor") {
            if r.get(i) == Some(&"false") {
                let _ = writeln!(s, "anomaly {}: the day's payments paid less than the fee floor price", r[0]);
            }
        }
    }
    Ok(s)
}

// ---- the k table -------------------------------------------------------------------------------------------------------------------------------------

/// D-6's frozen genesis table, from the exact file the node embeds (never rebuilt in process: `AGENTS.md`, "never regenerate it by any other method").
const K_TABLE_BYTES: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../reference/phase1-math/k_table.bin"));
const K_TABLE_LEN_BYTES: usize = 126_560;

/// The embedded file's bytes, for the test that holds them against the published sha256.
#[cfg(test)]
pub(crate) const K_TABLE_FOR_TEST: &[u8] = K_TABLE_BYTES;

pub(crate) fn load_k_table() -> Result<phase1_math::KTable, String> {
    if K_TABLE_BYTES.len() != K_TABLE_LEN_BYTES {
        return Err(format!("k_table.bin is {} bytes, expected exactly {K_TABLE_LEN_BYTES}", K_TABLE_BYTES.len()));
    }
    let k = phase1_math::KTable::from_le_bytes(K_TABLE_BYTES).map_err(|e| format!("k_table.bin: {e}"))?;
    // Known answers against the DEFINITION of k (the stepwise rule), so a wrong file cannot be loaded.
    for n in [0u32, 1, 2, 12, 240, 1_000] {
        if k.k(n) != phase1_math::k_stepwise(n) {
            return Err(format!("k_table.bin disagrees with the stepwise rule at n = {n}"));
        }
    }
    Ok(k)
}
