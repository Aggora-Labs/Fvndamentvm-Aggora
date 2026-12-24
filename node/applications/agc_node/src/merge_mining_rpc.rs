// Copyright 2026. The AggoraCoin Project
//
// Story 19.14 (D-834, D-858, D-912 Q4): **the node answers P2Pool's first two merge-mining calls** over JSON-RPC, on a port of its own, OFF by default and
// LOOPBACK by default: `merge_mining_get_chain_id` (the chain id, the ticker, the denomination) and `merge_mining_get_aux_block` (a template P2Pool puts in its
// aux merkle tree: `aux_blob`, `aux_diff`, `aux_hash`, `aux_height`).
//
// Story 19.15 (D-834): **the third call, `merge_mining_submit_solution`**, turns a share P2Pool found into an AGC block. From what P2Pool sends (its `blob`,
// the Monero block template as `get_block_template_blob` writes it, patched with the nonce, the extra nonce and the merge-mining root; its aux `merkle_proof`
// and `path`; its `seed_hash`) the port builds AGC's proof-of-work data (`monero_rx::construct_monero_data`, then the aux proof P2Pool sent put in its place
// through the proof's own Borsh layout, so that no file of `proof_of_work/` is edited), puts it into the held template (`agc_blocks::with_pow_data`) and
// applies the block through the node's one submit path (`agc_blocks::submit`). The node judges the block by its ordinary rules; this port only refuses, by
// name, what it can tell is wrong before that (an unknown, expired, already accepted or stale template; a malformed request). The bit order of P2Pool's
// `path` is AGC's (P2Pool v4.18.1 `src/merkle.cpp:376-392` `verify_merkle_proof` reads bit `depth - d - 1` at level `d`, as `calculate_root` does), so the
// path is carried as it is. At most [`SUBMIT_IN_FLIGHT`] solution is applied at once and [`SUBMIT_RATE`] a second: an apply with a seed the node has never
// seen costs it a RandomX build, uncharged (the apply's origin is the node's own, `pow_gate.rs`), so this bound is the port's.
//
// ⭐ **The NODE names the payee, never P2Pool (D-858).** P2Pool v4.18.1 writes the request into a fixed 1,023-byte buffer and silently drops an `address`
// longer than about 763 characters, and AGC's pair address is about 1,188; a short stable key would link every block a miner finds and undo Story 22.12's
// one-time coinbase keys. So the payee of the block at height H is the key the operator's key file holds for H (`HEIGHT PK_HEX TAG_HEX`, the file
// `agc-wallet coinbase-keys` writes and `agc_miner --coinbase-keys` reads), one fresh key a height. A height the file does not cover is REFUSED (never padded
// with a repeated, default, null or burn payee). A key the node has handed out is written to a used set in its data directory before the template is
// answered, and a key file that reuses one at another height is refused at start-up, across restarts and crashes. P2Pool's `address` is a LABEL: its length and
// characters are checked, it may be held to an operator-configured value, and it has no authority over the payee. The node never echoes a key or a tag in
// a reply or a log line.
//
// A coinbase output is `(pk, tag_field)` and nothing else (`CoinbaseOutput`, Story 2.6a; 22.12's builder adds no handshake trailer): a public coinbase note is
// found by the wallet by its `pk` and the height its `r` names, never by its tag, so nothing per block beyond the file's line is needed (D-858 item 6).
//
// ⛔ **This file names no AGC block type and calls no driver verb** (test 25 reads it): the template comes through `grpc::agc_blocks::template`, the tip
// through `grpc::agc_blocks::respond_tip` and the apply through `grpc::agc_blocks::submit`, the allowlisted callers of the driver; the proto messages are
// named by the aliases `ProtoCoinbase`, `ProtoBlock` and `ProtoTemplate`. The first two calls change no node state but the module's own cache and the
// used-key file; the third applies a block through the node's one submit path. Every bound here is a SERVING policy, never consensus.
// `[CANDIDATE]`; nothing clears I-9.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    fs::{File, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
        Mutex,
    },
    time::{Duration, Instant},
};

use axum::{
    body::Bytes,
    extract::State,
    http::{header, StatusCode},
    response::IntoResponse,
    routing::post,
    Router,
};
use log::{debug, error, info, warn};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_core::{
    chain_storage::chain_model_driver::ChainModelHandle,
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{self, CoinbasePrefixMode, FixedByteArray, MergeMineError},
    AuxChainHashes,
};
use tari_shutdown::ShutdownSignal;
use tari_utilities::hex::Hex;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tower_http::limit::RequestBodyLimitLayer;

use crate::{
    config::BaseNodeConfig,
    grpc::agc_blocks::{ProtoBlock, ProtoTemplate},
    ProtoCoinbase,
};

const LOG_TARGET: &str = "agc::merge_mining_rpc";

/// ⭐ The methods this port knows, the one list (`surface.rs` parses it: a method added here without a row in `TABLE` turns
/// `story_16_14_every_reachable_method_is_listed` red).
pub const METHODS: &[&str] = &["merge_mining_get_chain_id", "merge_mining_get_aux_block", "merge_mining_submit_solution"];

/// The largest request body of the first two calls, refused before it is parsed (the label and the other fields are under 1,100 bytes).
pub const MERGE_MINING_RPC_MAX_BODY: usize = 8_192;
/// ⭐ Story 19.15: the largest body of `merge_mining_submit_solution` (a Monero block template of at most [`MAX_SUBMIT_BLOB_BYTES`] as hex, the aux proof and
/// the other fields), and the router's limit. A body over [`MERGE_MINING_RPC_MAX_BODY`] reaches the parser only if it names this method, and is refused
/// after the parse if its method is another: the first two calls keep their cap of 8,192.
pub const MERGE_MINING_RPC_MAX_SUBMIT_BODY: usize = 600_000;
/// Story 19.15: the largest Monero block template `blob` accepted, in bytes (a template's header, miner transaction and transaction hashes are far smaller:
/// P2Pool's coinbase of 1,000 outputs is about 44 kB, and 8,192 transaction hashes 256 kB).
pub const MAX_SUBMIT_BLOB_BYTES: usize = 262_144;
/// Story 19.15: the longest aux `merkle_proof` accepted: `MAX_MERKLE_TREE_PROOF_SIZE - 1` (`monero_rx/merkle_tree.rs`, the bound the proof's own
/// `BorshDeserialize` applies: a branch of 32 or more is refused there).
pub const MAX_AUX_PROOF_LEN: usize = 31;
/// Story 19.15: solutions applied at once. A second while one is applied is refused at once (`-32000`), never queued.
pub const SUBMIT_IN_FLIGHT: usize = 1;
/// Story 19.15: solutions a second the port accepts (a burst of the same). An apply with a seed the node has never seen costs a RandomX build the node does
/// not charge to anyone (the apply is the node's own work, `pow_gate.rs`): this is the bound on it.
pub const SUBMIT_RATE: u64 = 2;
/// Story 19.15: the accepted `aux_hash` values remembered, so that a replay is refused as already accepted (the newest wins).
pub const ACCEPTED_REMEMBERED: usize = 64;
/// Story 19.15: the longest the port waits for the node to apply a block. Past it the request is answered `-32000` (the apply, if it is still running,
/// finishes on its own task, which holds [`SUBMIT_IN_FLIGHT`] until it ends: a second submit meanwhile is refused `-32000`, and after it a replay of an
/// accepted solution is refused as already accepted; the apply's late outcome is logged).
pub const SUBMIT_TIMEOUT_SECS: u64 = 120;
/// Requests a second the whole port refills (P2Pool polls twice a second per aux chain: 20 serves ten pools).
pub const MERGE_MINING_RPC_RATE: u64 = 20;
/// The bucket's depth.
pub const MERGE_MINING_RPC_BURST: u64 = 40;
/// Requests served at once; past it a request is refused at once (`-32000`), never queued.
pub const MERGE_MINING_RPC_IN_FLIGHT: usize = 4;
/// The deepest JSON nesting read, checked by a bounded scan before the parser runs (serde_json's own limit is 128).
pub const MERGE_MINING_RPC_MAX_DEPTH: usize = 8;
/// Templates held, the oldest dropped first.
pub const TEMPLATE_CACHE_MAX: usize = 16;
/// How long a held template is kept, whether or not its parent is still the tip (Story 19.15 refuses a solution for it BY NAME as stale).
pub const TEMPLATE_CACHE_SECS: u64 = 600;
/// A poll on an unchanged tip is answered from the held template while it is younger than this; then a fresh one is built (new payments).
pub const TEMPLATE_REUSE_SECS: u64 = 30;
/// ⭐ D-858 item 3: the longest label. P2Pool v4.18.1 writes the request into `char buf[log::Stream::BUF_SIZE + 1]` (`BUF_SIZE` = 1,023,
/// `src/log.h:39`; `src/merge_mining_client_json_rpc.cpp:224`) and DROPS a piece that does not fit (`log.h:102-112`); the rest of the request is 260
/// bytes at a 7-digit Monero height. (At an 8-digit height, about the year 2041, the limit is 762.)
pub const MAX_LABEL_CHARS: usize = 763;
/// P2Pool's request buffer at the pin (`P2POOL_COMMIT` of `toolchain/pins.env`), less its terminating zero.
pub const P2POOL_REQUEST_BUF: usize = 1_023;
/// The bytes of a `merge_mining_get_aux_block` request around the address, at a 7-digit Monero height (the Spec Change Log's count).
pub const P2POOL_REQUEST_FIXED: usize = 260;
const _: () = assert!(MAX_LABEL_CHARS + P2POOL_REQUEST_FIXED <= P2POOL_REQUEST_BUF);
/// D-858 item 2: the most keys one key file may carry (about 69 days of 60 s blocks).
pub const MAX_KEY_ENTRIES: usize = 100_000;
/// The longest line of a key file: a 20-digit height, two 64-digit hex fields, separators and slack.
pub const MAX_KEY_LINE_BYTES: usize = 160;
/// The largest key file, refused before it is read.
pub const MAX_KEY_FILE_BYTES: u64 = (MAX_KEY_ENTRIES * MAX_KEY_LINE_BYTES) as u64;
/// D-858 item 2 (Ege): a warning when no more than this share of the key file's window is left.
pub const LOW_WATER_PERCENT: usize = 10;
/// A template that comes back for another height than the key it was asked with (a block landed meanwhile) is asked for again with that height's key, at
/// most this many times.
pub const TEMPLATE_RETRIES: u32 = 3;
/// ⭐ Review patch 6: the longest the port waits for the node's tip read or one template build. Past it the request is answered `-32000` and the build
/// lock and the request's permit are released (the node's own blocking call, if it is still running, keeps its `MAX_CONCURRENT_BLOCKING_CALLS` permit
/// until it ends: that bound is the node's, not this port's).
pub const TEMPLATE_BUILD_TIMEOUT_SECS: u64 = 30;
/// The used-key file, in the node's data directory.
pub const USED_KEYS_FILE: &str = "merge_mining_used_keys.txt";
/// `merge_mining_get_chain_id`'s ticker.
pub const TICKER: &str = "AGC";
/// `merge_mining_get_chain_id`'s denomination: atomic units a coin (`COIN` = 1e9; P2Pool accepts a power of ten up to 10^19).
pub const DENOMINATION: u64 = 1_000_000_000;

/// The JSON-RPC error codes of the spec's "The calls".
pub const PARSE_ERROR: i64 = -32_700;
pub const INVALID_REQUEST: i64 = -32_600;
pub const METHOD_NOT_FOUND: i64 = -32_601;
pub const INVALID_PARAMS: i64 = -32_602;
/// The node cannot serve now: no tip, no key for the height, a template error, a busy bound.
pub const CANNOT_SERVE: i64 = -32_000;
/// The port's request budget is spent.
pub const OVER_BUDGET: i64 = -32_001;
/// Story 19.15: no template with this `aux_hash` is held (it expired, was never served, or was already accepted).
pub const UNKNOWN_TEMPLATE: i64 = -32_002;
/// Story 19.15: the template was built on a block that is no longer the tip.
pub const STALE_TEMPLATE: i64 = -32_003;
/// Story 19.15: the node refused the block; the message names the class and carries the node's own reason.
pub const NODE_REFUSED: i64 = -32_004;

/// A refusal: the JSON-RPC `error` object.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub fn new(code: i64, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

fn cannot(message: impl Into<String>) -> RpcError {
    RpcError::new(CANNOT_SERVE, message)
}

/// The clock the budget and the cache read (a test plants one).
pub type Clock = Arc<dyn Fn() -> Instant + Send + Sync>;

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The budget
// ---------------------------------------------------------------------------------------------------------------------------------------------------

/// A token bucket in thousandths of a request: [`MERGE_MINING_RPC_RATE`] a second, [`MERGE_MINING_RPC_BURST`] deep, one for the whole port (and, Story
/// 19.15, [`SUBMIT_RATE`] a second for the submit).
#[derive(Debug)]
pub struct Bucket {
    milli: u64,
    last: Instant,
    rate: u64,
    cap: u64,
}

impl Bucket {
    /// The port's bucket.
    pub fn new(now: Instant) -> Self {
        Self::with_rate(MERGE_MINING_RPC_RATE, MERGE_MINING_RPC_BURST, now)
    }

    /// A bucket of `rate` a second, `burst` deep, full at `now`.
    pub fn with_rate(rate: u64, burst: u64, now: Instant) -> Self {
        let cap = burst.saturating_mul(1_000);
        Self { milli: cap, last: now, rate, cap }
    }

    /// Takes one request's token at `now`, or says there is none.
    pub fn take(&mut self, now: Instant) -> bool {
        let elapsed_ms = u64::try_from(now.saturating_duration_since(self.last).as_millis()).unwrap_or(u64::MAX);
        if elapsed_ms > 0 {
            // RATE tokens a second is RATE thousandths a millisecond.
            self.milli = self.milli.saturating_add(elapsed_ms.saturating_mul(self.rate)).min(self.cap);
            self.last = self.last.checked_add(Duration::from_millis(elapsed_ms)).unwrap_or(now);
        }
        if self.milli >= 1_000 {
            self.milli -= 1_000;
            true
        } else {
            false
        }
    }
}

/// The port's request budget: the bucket, then the in-flight bound. Checked before the body is parsed, so a refused request costs no parse and no build.
pub struct Budget {
    bucket: Mutex<Bucket>,
    in_flight: Arc<Semaphore>,
    /// What the refusals name: the port's budget, or (Story 19.15) the submit's.
    submit: bool,
}

impl Budget {
    /// The port's budget.
    pub fn new(now: Instant) -> Self {
        Self { bucket: Mutex::new(Bucket::new(now)), in_flight: Arc::new(Semaphore::new(MERGE_MINING_RPC_IN_FLIGHT)), submit: false }
    }

    /// Story 19.15: the submit's own budget, inside the port's: [`SUBMIT_IN_FLIGHT`] at once, [`SUBMIT_RATE`] a second.
    pub fn for_submit(now: Instant) -> Self {
        Self {
            bucket: Mutex::new(Bucket::with_rate(SUBMIT_RATE, SUBMIT_RATE, now)),
            in_flight: Arc::new(Semaphore::new(SUBMIT_IN_FLIGHT)),
            submit: true,
        }
    }

    /// Admits one request at `now`; the permit is held until the reply is written. The in-flight permit is taken FIRST, so a request refused as busy
    /// spends no token of the rate (review patch 5); a request refused by the bucket gives its permit back at once.
    pub fn admit(&self, now: Instant) -> Result<OwnedSemaphorePermit, RpcError> {
        let permit = self.in_flight()?;
        self.take_rate(now)?;
        Ok(permit)
    }

    /// The in-flight bound alone (Story 19.15 review patch 3: the submit takes it first and its rate token only after the cheap checks).
    pub fn in_flight(&self) -> Result<OwnedSemaphorePermit, RpcError> {
        self.in_flight.clone().try_acquire_owned().map_err(|_| {
            cannot(if self.submit {
                format!("the node is already applying {SUBMIT_IN_FLIGHT} solution (SUBMIT_IN_FLIGHT); retry shortly")
            } else {
                format!("the merge-mining port is already serving {MERGE_MINING_RPC_IN_FLIGHT} requests; retry shortly")
            })
        })
    }

    /// One token of the rate alone, at `now`.
    pub fn take_rate(&self, now: Instant) -> Result<(), RpcError> {
        if self.bucket.lock().unwrap_or_else(|e| e.into_inner()).take(now) {
            return Ok(());
        }
        Err(RpcError::new(
            OVER_BUDGET,
            if self.submit {
                format!("the merge-mining port's submit budget is spent (SUBMIT_RATE {SUBMIT_RATE} solutions a second)")
            } else {
                format!("the merge-mining port's budget is spent ({MERGE_MINING_RPC_RATE} requests a second, a burst of {MERGE_MINING_RPC_BURST}); poll more slowly")
            },
        ))
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The key file (D-858 items 1 and 2)
// ---------------------------------------------------------------------------------------------------------------------------------------------------

/// The one-time coinbase keys the node pays, by height. A refusal names a line or a height, never a key.
#[derive(Debug, Clone)]
pub struct KeyFile {
    keys: BTreeMap<u64, ([u8; 32], [u8; 32])>,
    fingerprint: String,
}

fn hex32(s: &str) -> Option<[u8; 32]> {
    if s.len() != 64 {
        return None;
    }
    hex::decode(s).ok()?.try_into().ok()
}

/// A `pk` the node can pay: a canonical BN254 scalar-field element (below `r`), as the template's boundary requires.
fn is_canonical(pk: &[u8; 32]) -> bool {
    pk < &tari_core::validation::payment::BN254_FR_MODULUS_BE
}

impl KeyFile {
    /// Parses the text of a key file: `HEIGHT PK_HEX TAG_HEX` a line, blank lines skipped, at most [`MAX_KEY_ENTRIES`] keys; a duplicate height or a
    /// duplicate key refuses the whole file.
    pub fn parse(text: &str) -> Result<Self, String> {
        Self::parse_capped(text, MAX_KEY_ENTRIES)
    }

    fn parse_capped(text: &str, max: usize) -> Result<Self, String> {
        let mut keys: BTreeMap<u64, ([u8; 32], [u8; 32])> = BTreeMap::new();
        let mut seen: HashMap<[u8; 32], u64> = HashMap::new();
        let mut first_row: Option<(u64, [u8; 32], [u8; 32])> = None;
        for (i, raw) in text.lines().enumerate() {
            let line = i + 1;
            let t = raw.trim();
            if t.is_empty() {
                continue;
            }
            if keys.len() >= max {
                return Err(format!("line {line}: the key file has more than {max} keys; cut it into pieces"));
            }
            if raw.len() > MAX_KEY_LINE_BYTES {
                return Err(format!("line {line}: longer than {MAX_KEY_LINE_BYTES} bytes"));
            }
            let parts: Vec<&str> = t.split_whitespace().collect();
            if parts.len() != 3 {
                return Err(format!("line {line}: want `HEIGHT PK_HEX TAG_HEX`, got {} field(s)", parts.len()));
            }
            let height: u64 = parts[0].parse().map_err(|_| format!("line {line}: the height is not a number"))?;
            let pk = hex32(parts[1]).ok_or_else(|| format!("line {line}: the pk is not 64 hex digits"))?;
            let tag = hex32(parts[2]).ok_or_else(|| format!("line {line}: the tag is not 64 hex digits"))?;
            if !is_canonical(&pk) {
                return Err(format!("line {line}: the pk of height {height} is not a canonical field element (at or above r)"));
            }
            if keys.contains_key(&height) {
                return Err(format!("line {line}: height {height} appears twice"));
            }
            if let Some(other) = seen.get(&pk) {
                return Err(format!("line {line}: the key of height {height} repeats the key of height {other}: a key is paid once"));
            }
            seen.insert(pk, height);
            keys.insert(height, (pk, tag));
            first_row.get_or_insert((height, pk, tag));
        }
        let (first_height, first_pk, first_tag) = first_row.ok_or("the key file holds no key")?;
        let (lo, hi) = (*keys.keys().next().unwrap_or(&first_height), *keys.keys().next_back().unwrap_or(&first_height));
        let mut h = Sha256::new();
        h.update(b"AGC/merge-mining-rpc/key-file/v1");
        h.update(lo.to_le_bytes());
        h.update(hi.to_le_bytes());
        h.update(first_height.to_le_bytes());
        h.update(first_pk);
        h.update(first_tag);
        let fingerprint = hex::encode(&h.finalize()[..16]);
        Ok(Self { keys, fingerprint })
    }

    /// Reads and parses `path`; a file over [`MAX_KEY_FILE_BYTES`] is refused before it is read.
    pub fn load(path: &Path) -> Result<Self, String> {
        let size = std::fs::metadata(path).map_err(|e| format!("{}: {e}", path.display()))?.len();
        if size > MAX_KEY_FILE_BYTES {
            return Err(format!("{}: {size} bytes, over the {MAX_KEY_FILE_BYTES}-byte limit ({MAX_KEY_ENTRIES} keys)", path.display()));
        }
        let mut text = String::new();
        File::open(path)
            .and_then(|f| f.take(MAX_KEY_FILE_BYTES + 1).read_to_string(&mut text))
            .map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn get(&self, height: u64) -> Option<([u8; 32], [u8; 32])> {
        self.keys.get(&height).copied()
    }

    pub fn first(&self) -> u64 {
        self.keys.keys().next().copied().unwrap_or(0)
    }

    pub fn last(&self) -> u64 {
        self.keys.keys().next_back().copied().unwrap_or(0)
    }

    pub fn len(&self) -> usize {
        self.keys.len()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// The keys for heights above `height`.
    pub fn left_above(&self, height: u64) -> usize {
        height.checked_add(1).map_or(0, |from| self.keys.range(from..).count())
    }

    /// D-858 item 3 (Ege): a label an operator may give P2Pool and set as `merge_mining_expected_label`: 32 hex digits of a hash of the height range and the
    /// first row ONLY (two files with the same range and first row and different later rows share it). A hash, never a key.
    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    fn pks(&self) -> HashSet<[u8; 32]> {
        self.keys.values().map(|(pk, _)| *pk).collect()
    }
}

/// The keys this node has handed out in a template, persisted one line a key (`HEIGHT PK_HEX`, appended and synced BEFORE the template is answered).
/// In memory only the keys of the current key file are kept, so memory is bounded by [`MAX_KEY_ENTRIES`]; the file grows by one line a height served
/// (about 80 bytes a block, 42 MB a year at 60 s blocks).
pub struct UsedKeys {
    path: PathBuf,
    by_pk: HashMap<[u8; 32], u64>,
}

impl UsedKeys {
    /// Reads the used set at `path` (none yet is empty) and refuses `keys` if any of its keys was used at another height. A last line with no newline is
    /// a write a crash cut short, before its template was answered: it is ignored and CUT from the file (`set_len`, then `fsync`) so the next record starts a
    /// line of its own; any other malformed line refuses the file by name. ⚠️ The set protects ONE data directory: a wiped data directory, or a second
    /// node given the same key file, has no record of what was handed out, and a key can then be paid twice.
    pub fn load(path: &Path, keys: &KeyFile) -> Result<Self, String> {
        let wanted = keys.pks();
        let mut by_pk = HashMap::new();
        match File::open(path) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {},
            Err(e) => return Err(format!("{}: {e}", path.display())),
            Ok(f) => {
                let mut reader = BufReader::new(f);
                let mut buf = Vec::new();
                let mut line = 0usize;
                // The bytes of the whole lines read so far: a torn tail is cut back to here, so the next append starts a line of its own.
                let mut whole: u64 = 0;
                let mut torn = false;
                loop {
                    buf.clear();
                    let n = (&mut reader)
                        .take(MAX_KEY_LINE_BYTES as u64 + 1)
                        .read_until(b'\n', &mut buf)
                        .map_err(|e| format!("{}: {e}", path.display()))?;
                    if n == 0 {
                        break;
                    }
                    line += 1;
                    if buf.last() != Some(&b'\n') {
                        if n > MAX_KEY_LINE_BYTES {
                            return Err(format!("{} line {line}: longer than {MAX_KEY_LINE_BYTES} bytes", path.display()));
                        }
                        warn!(
                            target: LOG_TARGET,
                            "{} line {line}: a torn last line (a crash during its write, before its template was answered) is cut off",
                            path.display()
                        );
                        torn = true;
                        break;
                    }
                    whole += n as u64;
                    let text = std::str::from_utf8(&buf).map_err(|_| format!("{} line {line}: not text", path.display()))?.trim();
                    let mut parts = text.split_whitespace();
                    let (Some(h), Some(pk), None) = (parts.next(), parts.next(), parts.next()) else {
                        return Err(format!("{} line {line}: want `HEIGHT PK_HEX`", path.display()));
                    };
                    let height: u64 = h.parse().map_err(|_| format!("{} line {line}: the height is not a number", path.display()))?;
                    let pk = hex32(pk).ok_or_else(|| format!("{} line {line}: the pk is not 64 hex digits", path.display()))?;
                    if wanted.contains(&pk) {
                        by_pk.entry(pk).or_insert(height);
                    }
                }
                if torn {
                    // Review patch 1: cut the torn tail before anything is appended after it (an append would merge into it and the next start would refuse
                    // the file).
                    OpenOptions::new()
                        .write(true)
                        .open(path)
                        .and_then(|f| f.set_len(whole).and_then(|()| f.sync_all()))
                        .map_err(|e| format!("{}: cutting the torn last line: {e}", path.display()))?;
                }
            },
        }
        let used = Self { path: path.to_path_buf(), by_pk };
        for (height, (pk, _)) in &keys.keys {
            used.check(*height, pk).map_err(|e| format!("the key file is refused: {e}"))?;
        }
        Ok(used)
    }

    /// Refuses `pk` if it was handed out for another height than `height` (the same height again is a competing template: one miner at one height links
    /// nothing, D-858 item 5).
    pub fn check(&self, height: u64, pk: &[u8; 32]) -> Result<(), String> {
        match self.by_pk.get(pk) {
            Some(h) if *h != height => Err(format!(
                "the key for height {height} was already used for height {h} ({}): a key is paid once; write a new file with agc-wallet coinbase-keys",
                self.path.display()
            )),
            _ => Ok(()),
        }
    }

    /// Records `pk` as handed out for `height`, synced to disk before it returns. `Ok(true)` when it is new, `Ok(false)` when it was already recorded for
    /// this height.
    pub fn record(&mut self, height: u64, pk: &[u8; 32]) -> Result<bool, String> {
        self.check(height, pk)?;
        if self.by_pk.contains_key(pk) {
            return Ok(false);
        }
        let mut f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .map_err(|e| format!("the used-key file {}: {e}", self.path.display()))?;
        f.write_all(format!("{height} {}\n", hex::encode(pk)).as_bytes())
            .and_then(|()| f.sync_data())
            .map_err(|e| format!("the used-key file {}: {e}", self.path.display()))?;
        self.by_pk.insert(*pk, height);
        Ok(true)
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The label (D-858 item 3)
// ---------------------------------------------------------------------------------------------------------------------------------------------------

/// What the node accepts as P2Pool's `address`. It never decides the payee.
#[derive(Debug, Clone, Default)]
pub struct LabelPolicy {
    pub expected: Option<String>,
    pub allow_empty: bool,
}

/// The characters a label may hold: ASCII letters, digits and `- _ . :`. Nothing P2Pool would have to escape in its JSON.
pub fn label_char_ok(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':')
}

/// A label's own shape: at most [`MAX_LABEL_CHARS`], of [`label_char_ok`] characters.
pub fn check_label_shape(label: &str) -> Result<(), String> {
    // The character set first (review patch 11): past it every character is one ASCII byte, so the length below counts characters.
    if !label.chars().all(label_char_ok) {
        return Err("the address label holds a character other than ASCII letters, digits and - _ . :".into());
    }
    if label.len() > MAX_LABEL_CHARS {
        return Err(format!("the address label is {} characters, over {MAX_LABEL_CHARS} (P2Pool's request buffer)", label.len()));
    }
    Ok(())
}

impl LabelPolicy {
    pub fn check(&self, label: &str) -> Result<(), String> {
        check_label_shape(label)?;
        if label.is_empty() && !self.allow_empty {
            return Err("the address label is empty (P2Pool drops an address over 763 characters); set merge_mining_allow_empty_label to accept it".into());
        }
        if let Some(want) = &self.expected {
            if label != want {
                return Err("the address label is not the one this node expects (merge_mining_expected_label): is this pool pointed at the right node?".into());
            }
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The template cache
// ---------------------------------------------------------------------------------------------------------------------------------------------------

/// One held template. Story 19.15 finds it by `aux_hash`.
#[derive(Debug, Clone)]
pub struct Held {
    pub aux_hash: [u8; 32],
    pub height: u64,
    pub parent: [u8; 32],
    pub pk: [u8; 32],
    pub diff: u64,
    pub created: Instant,
    pub template: ProtoTemplate,
}

impl Held {
    /// `aux_blob`: `aux_hash || height u64 big-endian || parent hash`, 72 bytes, opaque to P2Pool; Story 19.15 checks it against what it holds.
    pub fn blob(&self) -> [u8; 72] {
        let mut b = [0u8; 72];
        b[..32].copy_from_slice(&self.aux_hash);
        b[32..40].copy_from_slice(&self.height.to_be_bytes());
        b[40..].copy_from_slice(&self.parent);
        b
    }

    fn reply(&self) -> Value {
        json!({
            "aux_blob": hex::encode(self.blob()),
            "aux_diff": self.diff,
            "aux_hash": hex::encode(self.aux_hash),
            "aux_height": self.height,
        })
    }
}

/// The held templates, keyed by `aux_hash`: at most [`TEMPLATE_CACHE_MAX`], each for [`TEMPLATE_CACHE_SECS`].
#[derive(Debug, Default)]
pub struct Templates {
    held: VecDeque<Held>,
}

impl Templates {
    fn live(created: Instant, now: Instant, secs: u64) -> bool {
        now.saturating_duration_since(created) < Duration::from_secs(secs)
    }

    /// Drops what is older than [`TEMPLATE_CACHE_SECS`].
    pub fn purge(&mut self, now: Instant) {
        self.held.retain(|h| Self::live(h.created, now, TEMPLATE_CACHE_SECS));
    }

    /// Holds `held`, dropping the expired, any entry of the same hash, and then the oldest past the cap.
    pub fn insert(&mut self, held: Held, now: Instant) {
        self.purge(now);
        self.held.retain(|h| h.aux_hash != held.aux_hash);
        while self.held.len() >= TEMPLATE_CACHE_MAX {
            self.held.pop_front();
        }
        self.held.push_back(held);
    }

    /// The newest template built on `parent` that is younger than [`TEMPLATE_REUSE_SECS`].
    pub fn current(&self, parent: &[u8; 32], now: Instant) -> Option<&Held> {
        self.held.iter().rev().find(|h| &h.parent == parent && Self::live(h.created, now, TEMPLATE_REUSE_SECS))
    }

    /// The held template of `aux_hash`, if it is not expired (Story 19.15's lookup).
    pub fn by_hash(&self, aux_hash: &[u8; 32], now: Instant) -> Option<&Held> {
        self.held.iter().find(|h| &h.aux_hash == aux_hash && Self::live(h.created, now, TEMPLATE_CACHE_SECS))
    }

    /// Story 19.15: drops the template of `aux_hash` (its solution was accepted), saying whether one was held.
    pub fn remove(&mut self, aux_hash: &[u8; 32]) -> bool {
        let before = self.held.len();
        self.held.retain(|h| &h.aux_hash != aux_hash);
        self.held.len() != before
    }

    pub fn len(&self) -> usize {
        self.held.len()
    }

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The chain, as this port sees it
// ---------------------------------------------------------------------------------------------------------------------------------------------------

/// What the port asks of the node. The node's own is [`NodeSource`]; a test plants another.
#[async_trait::async_trait]
pub trait ChainSource: Send + Sync {
    /// The aux-chain id, `None` when the process runs another network than the node's.
    fn chain_id(&self) -> Option<[u8; 32]>;
    /// The tip's height and hash.
    async fn tip(&self) -> Result<(u64, [u8; 32]), String>;
    /// A template paying `coinbase`.
    async fn template(&self, coinbase: ProtoCoinbase) -> Result<ProtoTemplate, String>;
    /// Story 19.15: the Monero coinbase wire format a header at `height` must use (`CoinbasePrefixMode::for_height` under the node's rules).
    fn coinbase_prefix_mode(&self, height: u64) -> CoinbasePrefixMode;
    /// Story 19.15: `block` with `pow_data` (the Borsh bytes of a `MoneroPowData`) as its proof of work, applied through the node's one submit path: the
    /// applied height and hash.
    async fn submit_pow(&self, block: ProtoBlock, pow_data: Vec<u8>) -> Result<(u64, [u8; 32]), SubmitFailure>;
}

/// Story 19.15: the class of a status from `agc_blocks::submit` (review patch 2; a pure function so a test pins it): `busy()` (the shared
/// MAX_CONCURRENT_BLOCKING_CALLS slots: refused when full, not queued), a node not ready and an internal fault are [`SubmitFailure::Busy`]; every other
/// status is the node's refusal of the block.
pub fn submit_failure_of(status: &tonic::Status) -> SubmitFailure {
    match status.code() {
        tonic::Code::ResourceExhausted | tonic::Code::Unavailable | tonic::Code::Internal => SubmitFailure::Busy(status.message().to_string()),
        _ => SubmitFailure::Refused(status.message().to_string()),
    }
}

/// Story 19.15: why a solution did not become a block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitFailure {
    /// The proof of work could not be put into the template (for example, it is over the header's proof-of-work size): the caller's data, not the node's
    /// judgment.
    Assemble(String),
    /// The node refused the block: its own reason, whole.
    Refused(String),
    /// The node could not judge the block now (its blocking-call slots are full, it is not ready, or it failed inside): a transient answer (`-32000`),
    /// not a refusal of the block (review patch 2).
    Busy(String),
}

/// The node's chain, through the three allowlisted gRPC helpers (`agc_blocks::respond_tip`, `agc_blocks::template`, `agc_blocks::submit`) and their bounds.
pub struct NodeSource {
    pub network: Network,
    pub chain_model: ChainModelHandle,
    /// Story 19.15: the node's consensus rules (the coinbase wire format of a height). [`NodeSource::new`] builds the network's, as the node's own start-up
    /// does (`builder.rs`).
    pub rules: BaseNodeConsensusManager,
}

impl NodeSource {
    /// The node's chain on `network`, with the network's consensus rules.
    pub fn new(network: Network, chain_model: ChainModelHandle) -> Result<Self, String> {
        let rules = BaseNodeConsensusManager::builder(network).build().map_err(|e| format!("the consensus rules of {network}: {e}"))?;
        Ok(Self { network, chain_model, rules })
    }
}

#[async_trait::async_trait]
impl ChainSource for NodeSource {
    fn chain_id(&self) -> Option<[u8; 32]> {
        tari_core::blocks::genesis_block::aux_chain_unique_id(self.network).and_then(|id| <[u8; 32]>::try_from(id.as_slice()).ok())
    }

    async fn tip(&self) -> Result<(u64, [u8; 32]), String> {
        let tip = crate::grpc::agc_blocks::respond_tip(self.chain_model.driver()).await.map_err(|s| s.message().to_string())?;
        let hash = <[u8; 32]>::try_from(tip.hash.as_slice()).map_err(|_| format!("the tip hash is {} bytes, not 32", tip.hash.len()))?;
        Ok((tip.height, hash))
    }

    async fn template(&self, coinbase: ProtoCoinbase) -> Result<ProtoTemplate, String> {
        crate::grpc::agc_blocks::template(self.chain_model.driver(), coinbase).await.map_err(|s| s.message().to_string())
    }

    fn coinbase_prefix_mode(&self, height: u64) -> CoinbasePrefixMode {
        CoinbasePrefixMode::for_height(&self.rules, height)
    }

    async fn submit_pow(&self, block: ProtoBlock, pow_data: Vec<u8>) -> Result<(u64, [u8; 32]), SubmitFailure> {
        let mined = crate::grpc::agc_blocks::with_pow_data(block, pow_data).map_err(SubmitFailure::Assemble)?;
        let applied = crate::grpc::agc_blocks::submit(self.chain_model.driver(), mined).await.map_err(|s| submit_failure_of(&s))?;
        // The block IS applied once `submit` answers Ok: a malformed hash in the answer is logged, never reported as a refusal (review patch 6).
        let hash = <[u8; 32]>::try_from(applied.block_hash.as_slice()).unwrap_or_else(|_| {
            warn!(
                target: LOG_TARGET,
                "the node applied the block at height {} but answered a block hash of {} bytes, not 32; logged as zeros",
                applied.height,
                applied.block_hash.len()
            );
            [0u8; 32]
        });
        Ok((applied.height, hash))
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// Story 19.15: P2Pool's aux proof, and the refusals the call can meet
// ---------------------------------------------------------------------------------------------------------------------------------------------------

/// P2Pool's aux-chain merkle proof in the Borsh layout of AGC's proof (`monero_rx/merkle_tree.rs`, `impl BorshSerialize for MerkleProof`:
/// `varint(branch length) || each 32-byte hash || varint(path)`). Opaque: the call decodes it into `MoneroPowData::aux_chain_merkle_proof`, whose type has
/// no public constructor, so the proof's own `BorshDeserialize` (and its bound on the branch) builds it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuxProof(Vec<u8>);

impl AuxProof {
    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// The unsigned LEB128 varint of `integer_encoding` (`VarIntWriter::write_varint`), which `MerkleProof`'s Borsh layout uses for both the length and the path.
fn write_varint(mut v: u64, out: &mut Vec<u8>) {
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            return;
        }
        out.push(byte | 0x80);
    }
}

/// ⭐ Story 19.15 T1: P2Pool's `merkle_proof` and `path` as AGC's aux proof. **The path is carried as it is**: P2Pool's `verify_merkle_proof`
/// (v4.18.1 `src/merkle.cpp:376-392`) reads bit `depth - d - 1` at level `d`, exactly as AGC's `MerkleProof::calculate_root` does, and P2Pool's
/// `merkle_hash_with_proof` (`src/merkle.cpp:142-222`) builds the path in that order (`story_19_15_the_aux_proof_bit_order_is_p2pools_and_agcs_alike`).
/// A branch over [`MAX_AUX_PROOF_LEN`] is refused here, as the proof's own decoder would.
pub fn convert_aux_proof(branch: &[[u8; 32]], path: u32) -> Result<AuxProof, String> {
    if branch.len() > MAX_AUX_PROOF_LEN {
        return Err(format!("`merkle_proof` has {} hashes, over {MAX_AUX_PROOF_LEN}", branch.len()));
    }
    check_path_bits(branch.len(), path)?;
    let mut out = Vec::with_capacity(branch.len() * 32 + 10);
    write_varint(branch.len() as u64, &mut out);
    for hash in branch {
        out.extend_from_slice(hash);
    }
    write_varint(u64::from(path), &mut out);
    Ok(AuxProof(out))
}

/// Review patch 5: a `path` with a bit set at or above the proof's length names a leaf the proof cannot reach (P2Pool never sends one); refused before any
/// proof-of-work work. `len` is at most [`MAX_AUX_PROOF_LEN`] (31), so the shift is defined.
fn check_path_bits(len: usize, path: u32) -> Result<(), String> {
    if len < 32 && (u64::from(path) >> len) != 0 {
        return Err(format!("`path` {path} has a bit set at or above the proof's length ({len} hashes)"));
    }
    Ok(())
}

/// ⭐ Story 19.15 T3: the class of a `MergeMineError` the call itself meets (decoding the blob, building the proof-of-work data). Exhaustive, NO wildcard
/// arm: a variant added to `error.rs` does not compile here until it has a class (and a row in the test table).
pub fn merge_mine_class(e: &MergeMineError) -> &'static str {
    match e {
        MergeMineError::SerializedPowDataDoesNotMatch(_) => "SerializedPowDataDoesNotMatch",
        MergeMineError::SerializeError(_) => "SerializeError",
        MergeMineError::DeserializeError(_) => "DeserializeError",
        MergeMineError::HashingError(_) => "HashingError",
        MergeMineError::RandomXVMFactoryError(_) => "RandomXVMFactoryError",
        MergeMineError::ValidationError(_) => "ValidationError",
        MergeMineError::HexError(_) => "HexError",
        MergeMineError::InvalidMerkleRoot => "InvalidMerkleRoot",
        MergeMineError::CoinbasePrefixTooLarge { .. } => "CoinbasePrefixTooLarge",
        MergeMineError::NonCanonicalCoinbasePrefix(_) => "NonCanonicalCoinbasePrefix",
        MergeMineError::UnknownOutputTargetTag(_) => "UnknownOutputTargetTag",
        MergeMineError::DifficultyError(_) => "DifficultyError",
        MergeMineError::ZeroAuxChains => "ZeroAuxChains",
        MergeMineError::UnsupportedPowVariant(_) => "UnsupportedPowVariant",
        MergeMineError::MoneroVersionRefused { .. } => "MoneroVersionRefused",
        MergeMineError::MerkleTreeParamsError(_) => "MerkleTreeParamsError",
    }
}

/// ⭐ Story 19.15 T3: the class of a NODE refusal, read from the node's own reason text (the apply's error reaches this port as the gRPC status message:
/// `AgcStateError` over `ValidationError` over `MergeMineError`). The markers are the fixed parts of each error's `Display` (`monero_rx/error.rs`,
/// `PowError`, `BlockHeaderValidationError::OldSeedHash`, `AgcStateError`); `story_19_15_the_node_refusal_classifier_names_every_variant` formats one value
/// of each variant and checks this reads it back, so a reworded error turns that test red. The most specific marker is tried first.
pub fn node_refusal_class(reason: &str) -> &'static str {
    const MARKERS: &[(&[&str], &str)] = &[
        // MergeMineError, most specific first ("Validation error: " is the catch-all of the aux-chain check).
        (&["Serialized POWData does not match"], "SerializedPowDataDoesNotMatch"),
        (&["Monero PoW data did not contain a valid merkle root"], "InvalidMerkleRoot"),
        (&["Monero coinbase transaction prefix is ", " bytes, which is more than the ", " bytes allowed"], "CoinbasePrefixTooLarge"),
        (&["not a canonical, self-delimiting coinbase prefix"], "NonCanonicalCoinbasePrefix"),
        (&["coinbase output target tag is not one this release decodes"], "UnknownOutputTargetTag"),
        (&["Cannot mine with 0 aux chains"], "ZeroAuxChains"),
        (&["has no verifier in this build"], "UnsupportedPowVariant"),
        (&["is not the variant this AGC height schedules"], "MoneroVersionRefused"),
        (&["Merkle Tree Parameters error"], "MerkleTreeParamsError"),
        (&["RandomX VM factory error"], "RandomXVMFactoryError"),
        (&["Hashing of Monero data failed"], "HashingError"),
        (&["Error deserializing Monero data"], "DeserializeError"),
        (&["Serialization error"], "SerializeError"),
        (&["Hex conversion error"], "HexError"),
        // The state's own refusals a header can meet (before the two generic markers below, which a wrapping error's text might also hold).
        (&["not achieved. Achieved difficulty"], "AchievedDifficultyTooLow"),
        (&["Achieved difficulty is below the minimum"], "AchievedDifficultyBelowMin"),
        (&["Monero seed hash too old"], "OldSeedHash"),
        (&["its VM is not admitted now"], "SeedNotAdmitted"),
        (&["cannot follow the tip at"], "WrongHeight"),
        (&["Invalid difficulty"], "DifficultyError"),
        (&["Validation error"], "ValidationError"),
    ];
    // every part of a marker must appear (the CoinbasePrefixTooLarge text shares its opening with NonCanonicalCoinbasePrefix)
    MARKERS.iter().find(|(parts, _)| parts.iter().all(|p| reason.contains(p))).map_or("Other", |(_, class)| class)
}

/// The validated `params` of `merge_mining_submit_solution`.
struct SubmitParams {
    aux_blob: Vec<u8>,
    aux_hash: [u8; 32],
    blob: String,
    merkle_proof: Vec<[u8; 32]>,
    path: u32,
    seed_hash: [u8; 32],
}

/// Step 1: types and lengths; `-32602` on any failure. The blob's hex and its Monero decoding are step 3.
fn submit_params(params: Option<&Value>) -> Result<SubmitParams, RpcError> {
    let bad = |m: String| RpcError::new(INVALID_PARAMS, m);
    let p = params.and_then(Value::as_object).ok_or_else(|| {
        bad("`params` must be an object with aux_blob, aux_hash, blob, merkle_proof, path and seed_hash".into())
    })?;
    let hash = |name: &str| -> Result<[u8; 32], RpcError> {
        p.get(name).and_then(Value::as_str).and_then(hex32).ok_or_else(|| bad(format!("`{name}` must be a string of 64 hex digits")))
    };
    let aux_blob = p
        .get("aux_blob")
        .and_then(Value::as_str)
        .filter(|s| s.len() == 144)
        .and_then(|s| hex::decode(s).ok())
        .ok_or_else(|| bad("`aux_blob` must be the 144 hex digits merge_mining_get_aux_block returned".into()))?;
    let aux_hash = hash("aux_hash")?;
    let seed_hash = hash("seed_hash")?;
    let proof = p.get("merkle_proof").and_then(Value::as_array).ok_or_else(|| bad("`merkle_proof` must be an array".into()))?;
    if proof.len() > MAX_AUX_PROOF_LEN {
        return Err(bad(format!("`merkle_proof` has {} hashes, over {MAX_AUX_PROOF_LEN}", proof.len())));
    }
    let merkle_proof = proof
        .iter()
        .map(|v| v.as_str().and_then(hex32))
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| bad("every hash of `merkle_proof` must be a string of 64 hex digits".into()))?;
    let path = p
        .get("path")
        .and_then(Value::as_u64)
        .and_then(|v| u32::try_from(v).ok())
        .ok_or_else(|| bad("`path` must be an unsigned integer of at most 32 bits".into()))?;
    let blob = p.get("blob").and_then(Value::as_str).ok_or_else(|| bad("`blob` must be a string of hex".into()))?;
    if blob.len() > 2 * MAX_SUBMIT_BLOB_BYTES {
        return Err(bad(format!("`blob` is over {MAX_SUBMIT_BLOB_BYTES} bytes (MAX_SUBMIT_BLOB_BYTES)")));
    }
    check_path_bits(merkle_proof.len(), path).map_err(bad)?;
    Ok(SubmitParams { aux_blob, aux_hash, blob: blob.to_string(), merkle_proof, path, seed_hash })
}

/// Steps 3 and 4: P2Pool's `blob`, `merkle_proof`, `path` and `seed_hash` as the Borsh bytes of AGC's `MoneroPowData` for the template whose merge-mining
/// hash is `aux_hash`, at `height`. The proof-of-work data is built from the blob as the node's own miner builds it (`construct_monero_data`, with a
/// one-leaf aux tree that is discarded), then the aux proof P2Pool sent is put in its place. The seed is `seed_hash`, never the blob's own.
pub fn pow_data_from_p2pool(
    blob_hex: &str,
    aux_hash: &[u8; 32],
    branch: &[[u8; 32]],
    path: u32,
    seed_hash: &[u8; 32],
    mode: CoinbasePrefixMode,
) -> Result<Vec<u8>, RpcError> {
    let block = monero_rx::deserialize_monero_block_from_hex(blob_hex).map_err(|e| {
        let class = merge_mine_class(&e);
        let what = if matches!(e, MergeMineError::HexError(_)) { "blob is not hex" } else { "blob is not a Monero block" };
        RpcError::new(INVALID_PARAMS, format!("{what} ({class}): {e}"))
    })?;
    let seed = FixedByteArray::from_hex(&hex::encode(seed_hash)).map_err(|e| RpcError::new(INVALID_PARAMS, format!("`seed_hash`: {e}")))?;
    let leaf = monero::Hash::from_slice(aux_hash);
    let dummy = AuxChainHashes::try_from(vec![leaf]).map_err(|e| cannot(format!("a one-leaf aux tree: {e}")))?;
    let mut data = monero_rx::construct_monero_data(block, seed, dummy, FixedHash::from(*aux_hash), mode).map_err(|e| {
        RpcError::new(INVALID_PARAMS, format!("blob cannot be made into AGC's proof of work ({}): {e}", merge_mine_class(&e)))
    })?;
    let proof = convert_aux_proof(branch, path).map_err(|e| RpcError::new(INVALID_PARAMS, e))?;
    data.aux_chain_merkle_proof =
        borsh::from_slice(proof.as_bytes()).map_err(|e| RpcError::new(INVALID_PARAMS, format!("`merkle_proof` and `path` are not an aux proof: {e}")))?;
    borsh::to_vec(&data).map_err(|e| cannot(format!("encoding the proof of work: {e}")))
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The service
// ---------------------------------------------------------------------------------------------------------------------------------------------------

/// What the port counted (a test reads them; a log line says them).
#[derive(Debug, Default)]
pub struct Counters {
    /// Bodies handed to the JSON parser.
    pub parsed: AtomicU64,
    /// Templates asked of the node.
    pub builds: AtomicU64,
    /// Degraded (coinbase-only) templates served.
    pub degraded: AtomicU64,
    /// Story 19.15: solutions applied as blocks.
    pub submit_accepted: AtomicU64,
    /// Story 19.15: solutions the node refused (`-32004`).
    pub submit_refused: AtomicU64,
    /// Story 19.15: solutions for a template whose parent is no longer the tip (`-32003`).
    pub submit_stale: AtomicU64,
    /// Story 19.15: solutions for no held template (`-32002`).
    pub submit_unknown: AtomicU64,
    /// Story 19.15: applies that outlived [`SUBMIT_TIMEOUT_SECS`] (answered `-32000`; the apply goes on).
    pub submit_timed_out: AtomicU64,
}

/// The validated `params` of `merge_mining_get_aux_block`.
struct AuxParams {
    label: String,
}

/// The JSON-RPC service behind the port.
pub struct Service {
    source: Arc<dyn ChainSource>,
    keys: KeyFile,
    used: Mutex<UsedKeys>,
    labels: LabelPolicy,
    templates: Arc<Mutex<Templates>>,
    build: tokio::sync::Mutex<()>,
    budget: Budget,
    /// Story 19.15: the submit's own budget, inside the port's.
    submit_budget: Budget,
    /// Story 19.15: the last [`ACCEPTED_REMEMBERED`] accepted `aux_hash` values, newest last.
    accepted: Arc<Mutex<VecDeque<[u8; 32]>>>,
    clock: Clock,
    warned_missing: AtomicU64,
    pub counters: Arc<Counters>,
}

/// The deepest nesting of `body`, by a scan that reads each byte once and skips strings.
pub fn json_depth(body: &[u8]) -> usize {
    let (mut depth, mut max, mut in_str, mut esc) = (0usize, 0usize, false, false);
    for &b in body {
        if in_str {
            if esc {
                esc = false;
            } else if b == b'\\' {
                esc = true;
            } else if b == b'"' {
                in_str = false;
            }
            continue;
        }
        match b {
            b'"' => in_str = true,
            b'{' | b'[' => {
                depth += 1;
                max = max.max(depth);
            },
            b'}' | b']' => depth = depth.saturating_sub(1),
            _ => {},
        }
    }
    max
}

/// Story 19.15: whether `body` holds the quoted method name `merge_mining_submit_solution` anywhere (one linear scan, before any parse): only such a body
/// may be larger than [`MERGE_MINING_RPC_MAX_BODY`]. The method is checked again after the parse.
fn names_submit(body: &[u8]) -> bool {
    const NEEDLE: &[u8] = b"\"merge_mining_submit_solution\"";
    body.windows(NEEDLE.len()).any(|w| w == NEEDLE)
}

fn envelope(id: &Value, outcome: Result<Value, RpcError>) -> Value {
    match outcome {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": e.code, "message": e.message}}),
    }
}

fn hex_param(params: &serde_json::Map<String, Value>, name: &str, allow_empty: bool) -> Result<(), RpcError> {
    let bad = || RpcError::new(INVALID_PARAMS, format!("`{name}` must be a string of 64 hex digits"));
    let s = params.get(name).and_then(Value::as_str).ok_or_else(bad)?;
    if (allow_empty && s.is_empty()) || hex32(s).is_some() {
        Ok(())
    } else {
        Err(bad())
    }
}

fn aux_params(params: Option<&Value>) -> Result<AuxParams, RpcError> {
    let p = params
        .and_then(Value::as_object)
        .ok_or_else(|| RpcError::new(INVALID_PARAMS, "`params` must be an object with address, aux_hash, height and prev_id"))?;
    let label = p
        .get("address")
        .and_then(Value::as_str)
        .ok_or_else(|| RpcError::new(INVALID_PARAMS, "`address` must be a string"))?
        .to_string();
    hex_param(p, "aux_hash", true)?;
    p.get("height")
        .and_then(Value::as_u64)
        .ok_or_else(|| RpcError::new(INVALID_PARAMS, "`height` must be an unsigned integer (the Monero height)"))?;
    hex_param(p, "prev_id", false)?;
    Ok(AuxParams { label })
}

/// The template's height and parent hash, from its header.
fn header_of(template: &ProtoTemplate) -> Result<(u64, [u8; 32]), RpcError> {
    let h = template
        .block
        .as_ref()
        .and_then(|b| b.header.as_ref())
        .ok_or_else(|| cannot("the node built a template with no header"))?;
    let parent = <[u8; 32]>::try_from(h.prev_hash.as_slice()).map_err(|_| cannot("the template's parent hash is not 32 bytes"))?;
    Ok((h.height, parent))
}

impl Service {
    pub fn new(source: Arc<dyn ChainSource>, keys: KeyFile, used: UsedKeys, labels: LabelPolicy, clock: Clock) -> Self {
        let now = clock();
        Self {
            source,
            keys,
            used: Mutex::new(used),
            labels,
            templates: Arc::new(Mutex::new(Templates::default())),
            build: tokio::sync::Mutex::new(()),
            budget: Budget::new(now),
            submit_budget: Budget::for_submit(now),
            accepted: Arc::new(Mutex::new(VecDeque::new())),
            clock,
            warned_missing: AtomicU64::new(0),
            counters: Arc::new(Counters::default()),
        }
    }

    pub fn budget(&self) -> &Budget {
        &self.budget
    }

    /// The number of templates held (a test reads it).
    pub fn held(&self) -> usize {
        self.templates.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    /// The held template of `aux_hash` (Story 19.15's lookup).
    pub fn held_by_hash(&self, aux_hash: &[u8; 32]) -> Option<Held> {
        let now = (self.clock)();
        self.templates.lock().unwrap_or_else(|e| e.into_inner()).by_hash(aux_hash, now).cloned()
    }

    /// Story 19.15: whether `aux_hash` is among the accepted ones remembered.
    pub fn was_accepted(&self, aux_hash: &[u8; 32]) -> bool {
        self.accepted.lock().unwrap_or_else(|e| e.into_inner()).contains(aux_hash)
    }

    /// One request body in, one JSON-RPC reply out. The order is the budget's: the body's size, the bucket and the in-flight bound, the depth, and only then
    /// the parser and the method. Story 19.15: a body over [`MERGE_MINING_RPC_MAX_BODY`] (and at most [`MERGE_MINING_RPC_MAX_SUBMIT_BODY`]) reaches the
    /// parser only if it names `merge_mining_submit_solution`, and is refused after the parse if its method is another.
    pub async fn handle(&self, body: &[u8]) -> Value {
        if body.len() > MERGE_MINING_RPC_MAX_SUBMIT_BODY {
            return envelope(&Value::Null, Err(RpcError::new(INVALID_REQUEST, format!("the body is over {MERGE_MINING_RPC_MAX_SUBMIT_BODY} bytes"))));
        }
        let large = body.len() > MERGE_MINING_RPC_MAX_BODY;
        if large && !names_submit(body) {
            return envelope(&Value::Null, Err(RpcError::new(INVALID_REQUEST, format!("the body is over {MERGE_MINING_RPC_MAX_BODY} bytes"))));
        }
        let _permit = match self.budget.admit((self.clock)()) {
            Ok(p) => p,
            Err(e) => {
                debug!(target: LOG_TARGET, "refused a request: {}", e.message);
                return envelope(&Value::Null, Err(e));
            },
        };
        // Review patch 4: a body over MERGE_MINING_RPC_MAX_BODY that names the submit spends the submit's rate token HERE, before its parse of up to
        // 600,000 bytes, so full-size parses run at most at SUBMIT_RATE; the call then does not spend a second token for it.
        if large {
            if let Err(e) = self.submit_budget.take_rate((self.clock)()) {
                debug!(target: LOG_TARGET, "refused a large submit body: {}", e.message);
                return envelope(&Value::Null, Err(e));
            }
        }
        if json_depth(body) > MERGE_MINING_RPC_MAX_DEPTH {
            return envelope(&Value::Null, Err(RpcError::new(INVALID_REQUEST, format!("the request nests deeper than {MERGE_MINING_RPC_MAX_DEPTH}"))));
        }
        self.counters.parsed.fetch_add(1, Ordering::Relaxed);
        let request: Value = match serde_json::from_slice(body) {
            Ok(v) => v,
            Err(e) => return envelope(&Value::Null, Err(RpcError::new(PARSE_ERROR, format!("not JSON: {e}")))),
        };
        let Some(obj) = request.as_object() else {
            let why = if request.is_array() { "a batch is not served: send one request" } else { "the request is not a JSON object" };
            return envelope(&Value::Null, Err(RpcError::new(INVALID_REQUEST, why)));
        };
        let id = match obj.get("id") {
            None => Value::Null,
            Some(v) if v.is_object() || v.is_array() => {
                return envelope(&Value::Null, Err(RpcError::new(INVALID_REQUEST, "`id` must be a string, a number or null")));
            },
            Some(v) => v.clone(),
        };
        if obj.get("jsonrpc").is_some_and(|v| v.as_str() != Some("2.0")) {
            return envelope(&id, Err(RpcError::new(INVALID_REQUEST, "`jsonrpc` must be \"2.0\"")));
        }
        let Some(method) = obj.get("method").and_then(Value::as_str) else {
            return envelope(&id, Err(RpcError::new(INVALID_REQUEST, "`method` must be a string")));
        };
        if large && method != "merge_mining_submit_solution" {
            return envelope(&id, Err(RpcError::new(INVALID_REQUEST, format!("the body is over {MERGE_MINING_RPC_MAX_BODY} bytes"))));
        }
        let outcome = match method {
            "merge_mining_get_chain_id" => self.chain_id(),
            "merge_mining_get_aux_block" => self.aux_block(obj.get("params")).await,
            "merge_mining_submit_solution" => self.submit_solution(obj.get("params"), large).await,
            _ => Err(RpcError::new(METHOD_NOT_FOUND, "unknown method")),
        };
        envelope(&id, outcome)
    }

    /// ⭐ Story 19.15: `merge_mining_submit_solution`, the six steps of the spec in order. Each refusal names its reason, none panics, and none changes the
    /// node; a refusal keeps the template held (P2Pool may send a better solution for it).
    ///
    /// The order (review patch 3): the submit's in-flight bound ([`SUBMIT_IN_FLIGHT`]) first, held until the apply really ends; then the cheap checks
    /// (the fields, the held template, its `aux_blob`, the tip); only then one token of [`SUBMIT_RATE`] (unless `rate_paid`: a large body paid it in
    /// [`Service::handle`] before its parse), so a junk submit does not starve the real one; then the proof-of-work data and the apply.
    async fn submit_solution(&self, params: Option<&Value>, rate_paid: bool) -> Result<Value, RpcError> {
        let permit = self.submit_budget.in_flight()?;
        // 1. Types and lengths.
        let p = submit_params(params)?;
        // 2. The held template.
        let held = match self.held_by_hash(&p.aux_hash) {
            Some(h) => h,
            None => {
                if self.was_accepted(&p.aux_hash) {
                    return Err(RpcError::new(UNKNOWN_TEMPLATE, "no template with this aux_hash is held: it was already accepted"));
                }
                // a replay of an accepted solution is not an unknown template (follow-up review): only the rest are counted
                self.counters.submit_unknown.fetch_add(1, Ordering::Relaxed);
                return Err(RpcError::new(
                    UNKNOWN_TEMPLATE,
                    "no template with this aux_hash is held (it expired, was never served, or was already accepted)",
                ));
            },
        };
        if p.aux_blob.as_slice() != held.blob().as_slice() {
            return Err(RpcError::new(INVALID_PARAMS, "aux_blob does not belong to this aux_hash"));
        }
        if let Some(stale) = self.stale(&held).await? {
            return Err(stale);
        }
        if !rate_paid {
            self.submit_budget.take_rate((self.clock)())?;
        }
        // 3 and 4. The Monero block, and AGC's proof-of-work data from it and P2Pool's proof.
        let pow = pow_data_from_p2pool(&p.blob, &held.aux_hash, &p.merkle_proof, p.path, &p.seed_hash, self.source.coinbase_prefix_mode(held.height))?;
        let block = held.template.block.clone().ok_or_else(|| cannot("the held template has no block"))?;
        // 5. The node's one submit path, on a task of its own that owns the in-flight permit and does step 6 itself (review patch 1): a reply that times
        // out does not end the apply, so the permit is freed, and the template dropped and remembered, only when the apply really ends.
        let (source, templates, accepted, counters, aux_hash, height) =
            (self.source.clone(), self.templates.clone(), self.accepted.clone(), self.counters.clone(), held.aux_hash, held.height);
        // set when the reply has timed out, so the apply logs a late refusal itself (follow-up review: nobody else will)
        let replied = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let late = replied.clone();
        let apply = tokio::spawn(async move {
            let _permit = permit;
            let outcome = source.submit_pow(block, pow).await;
            if let (Err(failure), true) = (&outcome, late.load(Ordering::SeqCst)) {
                warn!(
                    target: LOG_TARGET,
                    "a solution for height {height} whose reply had timed out was not applied: {failure:?}; aux_hash {}..",
                    hex::encode(&aux_hash[..8])
                );
            }
            if let Ok((height, hash)) = &outcome {
                // 6. Accepted: the template is dropped and its hash remembered.
                templates.lock().unwrap_or_else(|e| e.into_inner()).remove(&aux_hash);
                {
                    let mut accepted = accepted.lock().unwrap_or_else(|e| e.into_inner());
                    accepted.retain(|a| a != &aux_hash);
                    accepted.push_back(aux_hash);
                    while accepted.len() > ACCEPTED_REMEMBERED {
                        accepted.pop_front();
                    }
                }
                counters.submit_accepted.fetch_add(1, Ordering::Relaxed);
                info!(
                    target: LOG_TARGET,
                    "merge-mined block accepted from P2Pool: height {height}, block {}, aux_hash {}..",
                    hex::encode(hash),
                    hex::encode(&aux_hash[..8])
                );
            }
            outcome
        });
        let applied = match tokio::time::timeout(Duration::from_secs(SUBMIT_TIMEOUT_SECS), apply).await {
            Err(_) => {
                replied.store(true, Ordering::SeqCst);
                self.counters.submit_timed_out.fetch_add(1, Ordering::Relaxed);
                warn!(
                    target: LOG_TARGET,
                    "the node did not apply the block for height {} within SUBMIT_TIMEOUT_SECS ({SUBMIT_TIMEOUT_SECS} s); the apply goes on and its result is kept",
                    held.height
                );
                return Err(cannot(format!(
                    "the node did not apply the block within SUBMIT_TIMEOUT_SECS ({SUBMIT_TIMEOUT_SECS} s); the apply goes on, and if it succeeds the template \
                     is dropped and a replay is refused as already accepted"
                )));
            },
            Ok(Err(e)) => return Err(cannot(format!("the apply task failed: {e}"))),
            Ok(Ok(outcome)) => outcome,
        };
        match applied {
            Ok(_) => Ok(json!({"status": "accepted"})),
            Err(SubmitFailure::Assemble(why)) => Err(RpcError::new(INVALID_PARAMS, format!("the proof of work does not fit the template: {why}"))),
            Err(SubmitFailure::Busy(why)) => {
                warn!(target: LOG_TARGET, "the node could not judge a solution for height {} now: {why}", held.height);
                Err(cannot(format!("the node cannot judge the block now, retry shortly: {why}")))
            },
            Err(SubmitFailure::Refused(why)) => {
                // Review patch 6: a refusal because the tip moved during the apply is the stale answer, not the node's verdict on the solution.
                match self.stale(&held).await {
                    Ok(Some(stale)) => return Err(stale),
                    Ok(None) => {},
                    // the refusal is still the node's; the tip read that would have named a moved tip failed, and says so (follow-up review)
                    Err(e) => warn!(target: LOG_TARGET, "after the node refused a solution for height {}, the tip could not be read: {}", held.height, e.message),
                }
                let class = node_refusal_class(&why);
                self.counters.submit_refused.fetch_add(1, Ordering::Relaxed);
                warn!(target: LOG_TARGET, "the node refused a solution for height {} ({class}): {why}", held.height);
                Err(RpcError::new(NODE_REFUSED, format!("the node refused the block ({class}): {why}")))
            },
        }
    }

    /// `-32003` when the tip is no longer `held`'s parent (counted), `None` when it still is; the tip read is bounded.
    async fn stale(&self, held: &Held) -> Result<Option<RpcError>, RpcError> {
        let (_, tip_hash) = tokio::time::timeout(Self::timeout(), self.source.tip())
            .await
            .map_err(|_| cannot(format!("the node did not read its tip within TEMPLATE_BUILD_TIMEOUT_SECS ({TEMPLATE_BUILD_TIMEOUT_SECS} s)")))?
            .map_err(|e| cannot(format!("the node cannot read its tip: {e}")))?;
        if tip_hash == held.parent {
            return Ok(None);
        }
        self.counters.submit_stale.fetch_add(1, Ordering::Relaxed);
        Ok(Some(RpcError::new(
            STALE_TEMPLATE,
            format!("the template was built on block {}; the tip is {}", hex::encode(held.parent), hex::encode(tip_hash)),
        )))
    }

    fn timeout() -> Duration {
        Duration::from_secs(TEMPLATE_BUILD_TIMEOUT_SECS)
    }

    fn chain_id(&self) -> Result<Value, RpcError> {
        let id = self
            .source
            .chain_id()
            .ok_or_else(|| cannot("the node cannot name its chain: the process runs another network than the node's (a node bug)"))?;
        Ok(json!({"chain_id": hex::encode(id), "ticker": TICKER, "denomination": DENOMINATION}))
    }

    fn cached(&self, tip_hash: &[u8; 32]) -> Option<Value> {
        let now = (self.clock)();
        self.templates.lock().unwrap_or_else(|e| e.into_inner()).current(tip_hash, now).map(Held::reply)
    }

    /// The key of `height`, or the refusal (logged once a height) that names the height and the file's range, never a key.
    fn key_for(&self, height: u64) -> Result<([u8; 32], [u8; 32]), RpcError> {
        self.keys.get(height).ok_or_else(|| {
            let why = format!(
                "the key file has no key for height {height} (it covers heights {} to {}): no template is built and no other key is paid; write the next \
                 file with agc-wallet coinbase-keys --from {height} and RESTART the node (the key file is read only at start-up)",
                self.keys.first(),
                self.keys.last()
            );
            if self.warned_missing.swap(height, Ordering::Relaxed) != height {
                warn!(target: LOG_TARGET, "{why}");
            }
            cannot(why)
        })
    }

    async fn aux_block(&self, params: Option<&Value>) -> Result<Value, RpcError> {
        let p = aux_params(params)?;
        self.labels.check(&p.label).map_err(|e| RpcError::new(INVALID_PARAMS, e))?;
        // Review patch 3: a port that cannot name its chain serves no template either (P2Pool would put it in a slot it cannot verify).
        let chain_id = self
            .source
            .chain_id()
            .ok_or_else(|| cannot("the node cannot name its chain: the process runs another network than the node's (a node bug)"))?;
        let (tip_height, tip_hash) = tokio::time::timeout(Self::timeout(), self.source.tip())
            .await
            .map_err(|_| cannot(format!("the node did not read its tip within TEMPLATE_BUILD_TIMEOUT_SECS ({TEMPLATE_BUILD_TIMEOUT_SECS} s)")))?
            .map_err(|e| cannot(format!("the node cannot read its tip: {e}")))?;
        if let Some(reply) = self.cached(&tip_hash) {
            return Ok(reply);
        }
        // One build at a time: a second request that waited here is answered from what the first built.
        let _build = self.build.lock().await;
        if let Some(reply) = self.cached(&tip_hash) {
            return Ok(reply);
        }
        let mut want = tip_height.checked_add(1).ok_or_else(|| cannot("the tip is at the largest height"))?;
        for attempt in 0..=TEMPLATE_RETRIES {
            let (pk, tag) = self.key_for(want)?;
            self.used.lock().unwrap_or_else(|e| e.into_inner()).check(want, &pk).map_err(cannot)?;
            self.counters.builds.fetch_add(1, Ordering::Relaxed);
            let template = tokio::time::timeout(Self::timeout(), self.source.template(ProtoCoinbase { pk: pk.to_vec(), tag_field: tag.to_vec() }))
                .await
                .map_err(|_| cannot(format!("the node did not build a template within TEMPLATE_BUILD_TIMEOUT_SECS ({TEMPLATE_BUILD_TIMEOUT_SECS} s)")))?
                .map_err(|e| cannot(format!("the node could not build a template: {e}")))?;
            let (height, parent) = header_of(&template)?;
            if height != want {
                if attempt == TEMPLATE_RETRIES {
                    return Err(cannot(format!(
                        "the template is for height {height} but its key was for height {want}, after {TEMPLATE_RETRIES} new asks: the tip keeps moving"
                    )));
                }
                want = height;
                continue;
            }
            let aux_hash = <[u8; 32]>::try_from(template.merge_mining_hash.as_slice())
                .map_err(|_| cannot("the node's template carries no 32-byte merge-mining hash"))?;
            if template.target_difficulty == 0 {
                return Err(cannot("the node's template carries no target difficulty"));
            }
            if template.chain_id.as_slice() != chain_id.as_slice() {
                return Err(cannot("the template's chain id is not the chain id this port names (a node bug)"));
            }
            let new = self.used.lock().unwrap_or_else(|e| e.into_inner()).record(want, &pk).map_err(cannot)?;
            if new {
                let left = self.keys.left_above(want);
                if left * 100 <= self.keys.len() * LOW_WATER_PERCENT {
                    warn!(
                        target: LOG_TARGET,
                        "the merge-mining key file has {left} key(s) left above height {want} (it ends at height {}): write the next file soon",
                        self.keys.last()
                    );
                }
            }
            if template.degraded {
                let n = self.counters.degraded.fetch_add(1, Ordering::Relaxed) + 1;
                warn!(
                    target: LOG_TARGET,
                    "served P2Pool a coinbase-only template for height {want} after the node dropped {} payment(s) (D-85 section 7); {n} degraded so far",
                    template.payments_dropped
                );
            }
            let now = (self.clock)();
            let held = Held { aux_hash, height, parent, pk, diff: template.target_difficulty, created: now, template };
            let reply = held.reply();
            self.templates.lock().unwrap_or_else(|e| e.into_inner()).insert(held, now);
            return Ok(reply);
        }
        Err(cannot("no template was built"))
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------
// The listener
// ---------------------------------------------------------------------------------------------------------------------------------------------------

/// The routes: `POST /json_rpc` (P2Pool's path) and `POST /` and nothing else. The body limit refuses a body over [`MERGE_MINING_RPC_MAX_SUBMIT_BODY`]
/// before the handler reads it (Story 19.15: the submit's cap; the first two calls' cap of [`MERGE_MINING_RPC_MAX_BODY`] is the handler's, before its
/// parse).
pub fn router(service: Arc<Service>) -> Router {
    Router::new()
        .route("/", post(handle_http))
        .route("/json_rpc", post(handle_http))
        .layer(RequestBodyLimitLayer::new(MERGE_MINING_RPC_MAX_SUBMIT_BODY))
        .with_state(service)
}

async fn handle_http(State(service): State<Arc<Service>>, body: Bytes) -> impl IntoResponse {
    let reply = service.handle(&body).await;
    (StatusCode::OK, [(header::CONTENT_TYPE, "application/json")], reply.to_string())
}

/// Whether `addr` may be bound: loopback always; any other address only with the non-default flag, and then with the warning returned (D-912 Q4).
pub fn bind_policy(addr: SocketAddr, allow_non_loopback: bool) -> Result<Option<String>, String> {
    // `to_canonical`: an IPv4-mapped IPv6 address (`::ffff:127.0.0.1`) is the IPv4 address it maps.
    if addr.ip().to_canonical().is_loopback() {
        return Ok(None);
    }
    if !allow_non_loopback {
        return Err(format!(
            "merge_mining_rpc_listen_address {addr} is not a loopback address: set merge_mining_rpc_allow_non_loopback = true to bind it (the port has no \
             authentication)"
        ));
    }
    Ok(Some(format!(
        "the merge-mining port listens on {addr}, beyond loopback: it has NO authentication, and anyone who can reach it can ask for templates"
    )))
}

/// **Starts the port if the operator configured it**: `Ok(None)` when `merge_mining_rpc_listen_address` is not set (nothing is read, built or bound).
/// Refused, with nothing bound, on a node with no chain model, and for every refusal of [`start_with`]. The returned task is the server; the caller
/// supervises it as a critical task (`critical_tasks::MERGE_MINING_RPC`).
pub async fn start(
    config: &BaseNodeConfig,
    chain_model: ChainModelHandle,
    shutdown: ShutdownSignal,
) -> Result<Option<(SocketAddr, tokio::task::JoinHandle<()>)>, String> {
    if config.merge_mining_rpc_listen_address.is_none() {
        return Ok(None);
    }
    let Some(_) = chain_model.driver() else {
        return Err("merge_mining_rpc_listen_address is set but this node runs no AGC chain model: the merge-mining port is not bound".into());
    };
    let source = Arc::new(NodeSource::new(config.network, chain_model)?);
    start_with(config, source, shutdown).await.map(Some)
}

/// The configured start over any [`ChainSource`] (review patch 8: a test drives it with a planted chain). Refused, with nothing bound, for a
/// non-loopback address without the flag, a missing or bad key file, a key file that reuses a used key, or a bad expected label. An EMPTY expected label
/// means not set (review patch 2). Warns when the key file has no key above the tip, or is already at its low water.
pub async fn start_with(
    config: &BaseNodeConfig,
    source: Arc<dyn ChainSource>,
    shutdown: ShutdownSignal,
) -> Result<(SocketAddr, tokio::task::JoinHandle<()>), String> {
    let addr = config.merge_mining_rpc_listen_address.ok_or("merge_mining_rpc_listen_address is not set")?;
    let warning = bind_policy(addr, config.merge_mining_rpc_allow_non_loopback)?;
    let path = config.merge_mining_coinbase_keys.as_ref().ok_or(
        "merge_mining_rpc_listen_address is set but merge_mining_coinbase_keys is not: the node names each block's payee from its key file (D-858); write one \
         with agc-wallet coinbase-keys",
    )?;
    let keys = KeyFile::load(path).map_err(|e| format!("merge_mining_coinbase_keys: {e}"))?;
    let used = UsedKeys::load(&config.data_dir.join(USED_KEYS_FILE), &keys)?;
    let expected = config.merge_mining_expected_label.clone().filter(|l| !l.is_empty());
    if let Some(label) = &expected {
        check_label_shape(label).map_err(|e| format!("merge_mining_expected_label: {e}"))?;
    }
    let labels = LabelPolicy { expected, allow_empty: config.merge_mining_allow_empty_label };
    let tip = tokio::time::timeout(Duration::from_secs(TEMPLATE_BUILD_TIMEOUT_SECS), source.tip()).await.ok().and_then(Result::ok).map(|(h, _)| h);
    info!(
        target: LOG_TARGET,
        "merge-mining key file: {} key(s) for heights {} to {}{}; fingerprint {} (of the height range and the first row only; a label P2Pool may send, \
         merge_mining_expected_label)",
        keys.len(),
        keys.first(),
        keys.last(),
        tip.map(|t| format!(", {} above the tip {t}", keys.left_above(t))).unwrap_or_default(),
        keys.fingerprint()
    );
    if let Some(t) = tip {
        let left = keys.left_above(t);
        if left == 0 {
            warn!(
                target: LOG_TARGET,
                "the merge-mining key file has NO key above the tip {t} (it ends at height {}): every template will be refused; write a new file and restart",
                keys.last()
            );
        } else if left * 100 <= keys.len() * LOW_WATER_PERCENT {
            warn!(
                target: LOG_TARGET,
                "the merge-mining key file has only {left} key(s) above the tip {t} (it ends at height {}): write the next file soon (read only at start-up)",
                keys.last()
            );
        }
    }
    let service = Arc::new(Service::new(source, keys, used, labels, Arc::new(Instant::now)));
    let listener = tokio::net::TcpListener::bind(addr).await.map_err(|e| format!("merge_mining_rpc_listen_address {addr}: {e}"))?;
    let bound = listener.local_addr().map_err(|e| e.to_string())?;
    if let Some(w) = warning {
        warn!(target: LOG_TARGET, "{w}");
    }
    info!(
        target: LOG_TARGET,
        "the merge-mining JSON-RPC port listens at {bound} (merge_mining_get_chain_id, merge_mining_get_aux_block, merge_mining_submit_solution)"
    );
    let listener = crate::bounded_listener::BoundedListener::new(listener, "merge-mining JSON-RPC", Some(crate::bounded_listener::HTTP_PATIENCE));
    let serving = tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, router(service)).with_graceful_shutdown(shutdown).await {
            error!(target: LOG_TARGET, "the merge-mining JSON-RPC port stopped: {e}");
        }
    });
    Ok((bound, serving))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;

    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::{TcpListener, TcpStream},
        time::timeout,
    };

    use super::*;

    // ---- the planted chain and clock ----

    struct Fake {
        chain_id: Option<[u8; 32]>,
        tip: Mutex<(u64, [u8; 32])>,
        fail: Mutex<Option<String>>,
        degraded: AtomicBool,
        diff: u64,
        /// The tip moves up one block at the start of this many template calls (a block landing during the build).
        advance: AtomicU64,
        asked: Mutex<Vec<([u8; 32], [u8; 32])>>,
        /// A build that never answers (a hung driver).
        hang: AtomicBool,
        /// Story 19.15: the proof-of-work bytes of every block submitted, in order.
        submitted: Mutex<Vec<Vec<u8>>>,
        /// Story 19.15: the node's answer to a submit, when it refuses.
        refuse: Mutex<Option<SubmitFailure>>,
        /// Story 19.15: a submit waits for a permit of this, when set (a slow apply).
        gate: Mutex<Option<Arc<Semaphore>>>,
    }

    const ID: [u8; 32] = [0x1d; 32];

    fn tip_hash(h: u64) -> [u8; 32] {
        let mut b = [0x77; 32];
        b[24..].copy_from_slice(&h.to_be_bytes());
        b
    }

    impl Fake {
        fn at(height: u64) -> Arc<Self> {
            Arc::new(Self {
                chain_id: Some(ID),
                tip: Mutex::new((height, tip_hash(height))),
                fail: Mutex::new(None),
                degraded: AtomicBool::new(false),
                diff: 123_456_789,
                advance: AtomicU64::new(0),
                asked: Mutex::new(Vec::new()),
                hang: AtomicBool::new(false),
                submitted: Mutex::new(Vec::new()),
                refuse: Mutex::new(None),
                gate: Mutex::new(None),
            })
        }

        fn submitted(&self) -> Vec<Vec<u8>> {
            self.submitted.lock().unwrap().clone()
        }

        fn set_tip(&self, height: u64) {
            *self.tip.lock().unwrap() = (height, tip_hash(height));
        }

        fn asked(&self) -> Vec<([u8; 32], [u8; 32])> {
            self.asked.lock().unwrap().clone()
        }
    }

    /// The merge-mining hash the fake gives a template: a hash of its height, parent and payee, so two payees are two hashes.
    fn fake_hash(height: u64, parent: &[u8; 32], pk: &[u8]) -> [u8; 32] {
        let mut h = Sha256::new();
        h.update(height.to_be_bytes());
        h.update(parent);
        h.update(pk);
        h.finalize().into()
    }

    #[async_trait::async_trait]
    impl ChainSource for Fake {
        fn chain_id(&self) -> Option<[u8; 32]> {
            self.chain_id
        }

        async fn tip(&self) -> Result<(u64, [u8; 32]), String> {
            Ok(*self.tip.lock().unwrap())
        }

        async fn template(&self, coinbase: ProtoCoinbase) -> Result<ProtoTemplate, String> {
            self.asked
                .lock()
                .unwrap()
                .push((coinbase.pk.clone().try_into().unwrap(), coinbase.tag_field.clone().try_into().unwrap()));
            if let Some(e) = self.fail.lock().unwrap().clone() {
                return Err(e);
            }
            if self.hang.load(Ordering::SeqCst) {
                std::future::pending::<()>().await;
            }
            if self.advance.load(Ordering::SeqCst) > 0 {
                self.advance.fetch_sub(1, Ordering::SeqCst);
                let (h, _) = *self.tip.lock().unwrap();
                self.set_tip(h + 1);
            }
            let (h, parent) = *self.tip.lock().unwrap();
            let mut block = crate::grpc::agc_blocks::ProtoBlock::default();
            let mut head = block.header.take().unwrap_or_default();
            head.height = h + 1;
            head.prev_hash = parent.to_vec();
            block.header = Some(head);
            let mut body = block.body.take().unwrap_or_default();
            body.coinbase.push(coinbase.clone());
            block.body = Some(body);
            let degraded = self.degraded.load(Ordering::SeqCst);
            Ok(ProtoTemplate {
                block: Some(block),
                degraded,
                payments_dropped: u64::from(degraded) * 7,
                target_difficulty: self.diff,
                merge_mining_hash: fake_hash(h + 1, &parent, &coinbase.pk).to_vec(),
                chain_id: self.chain_id.unwrap_or_default().to_vec(),
            })
        }

        fn coinbase_prefix_mode(&self, _height: u64) -> CoinbasePrefixMode {
            CoinbasePrefixMode::Derived
        }

        /// Records the proof of work; then, unless told to refuse, the block becomes the tip (its height, and the hash the fake gives that height).
        async fn submit_pow(&self, block: ProtoBlock, pow_data: Vec<u8>) -> Result<(u64, [u8; 32]), SubmitFailure> {
            self.submitted.lock().unwrap().push(pow_data);
            let gate = self.gate.lock().unwrap().clone();
            if let Some(gate) = gate {
                let _held = gate.acquire().await;
            }
            if let Some(why) = self.refuse.lock().unwrap().clone() {
                return Err(why);
            }
            let h = block.header.map(|h| h.height).unwrap_or_default();
            self.set_tip(h);
            Ok((h, tip_hash(h)))
        }
    }

    struct Planted {
        base: Instant,
        ms: AtomicU64,
    }

    impl Planted {
        fn new() -> Arc<Self> {
            Arc::new(Self { base: Instant::now(), ms: AtomicU64::new(0) })
        }

        fn clock(self: &Arc<Self>) -> Clock {
            let p = self.clone();
            Arc::new(move || p.base + Duration::from_millis(p.ms.load(Ordering::SeqCst)))
        }

        fn advance(&self, ms: u64) {
            self.ms.fetch_add(ms, Ordering::SeqCst);
        }

        fn now(&self) -> Instant {
            self.base + Duration::from_millis(self.ms.load(Ordering::SeqCst))
        }
    }

    /// A canonical key for `height` (top byte 0x10, below r's 0x30) and its tag.
    fn pk_of(height: u64) -> [u8; 32] {
        let mut b = [0x10; 32];
        b[24..].copy_from_slice(&height.to_be_bytes());
        b
    }

    fn tag_of(height: u64) -> [u8; 32] {
        let mut b = [0xA5; 32];
        b[24..].copy_from_slice(&height.to_be_bytes());
        b
    }

    /// A key file in `agc-wallet coinbase-keys`' format for heights `from` to `from + n - 1`.
    fn key_text(from: u64, n: u64) -> String {
        (from..from + n).map(|h| format!("{h} {} {}\n", hex::encode(pk_of(h)), hex::encode(tag_of(h)))).collect()
    }

    struct Rig {
        fake: Arc<Fake>,
        clock: Arc<Planted>,
        service: Arc<Service>,
        dir: tempfile::TempDir,
    }

    fn rig_with(fake: Arc<Fake>, keys: &str, labels: LabelPolicy) -> Rig {
        let dir = tempfile::tempdir().unwrap();
        let keys = KeyFile::parse(keys).unwrap();
        let used = UsedKeys::load(&dir.path().join(USED_KEYS_FILE), &keys).unwrap();
        let clock = Planted::new();
        let service = Arc::new(Service::new(fake.clone(), keys, used, labels, clock.clock()));
        Rig { fake, clock, service, dir }
    }

    /// A node at tip 100 with keys for heights 101 to 200, any non-empty label.
    fn rig() -> Rig {
        rig_with(Fake::at(100), &key_text(101, 100), LabelPolicy::default())
    }

    fn aux_req(label: &str, aux_hash: &str) -> Vec<u8> {
        json!({"jsonrpc": "2.0", "id": "0", "method": "merge_mining_get_aux_block",
               "params": {"address": label, "aux_hash": aux_hash, "height": 3_600_000u64, "prev_id": "ab".repeat(32)}})
        .to_string()
        .into_bytes()
    }

    const ZERO: &str = "0000000000000000000000000000000000000000000000000000000000000000";

    fn code(v: &Value) -> Option<i64> {
        v["error"]["code"].as_i64()
    }

    fn builds(r: &Rig) -> u64 {
        r.service.counters.builds.load(Ordering::SeqCst)
    }

    // ---- T1: the envelope and the budget ----

    /// 1. Lets through: a body read whole and parsed before its size is judged (a memory and CPU lever for any caller).
    #[tokio::test]
    async fn story_19_14_a_body_over_8192_bytes_is_refused_before_it_is_parsed() {
        let r = rig();
        let over = vec![b' '; MERGE_MINING_RPC_MAX_BODY + 1];
        let v = r.service.handle(&over).await;
        assert_eq!(code(&v), Some(INVALID_REQUEST), "{v}");
        assert_eq!(r.service.counters.parsed.load(Ordering::SeqCst), 0, "the oversized body reached the parser");
        // exactly the cap is read (and is not JSON)
        let v = r.service.handle(&vec![b'x'; MERGE_MINING_RPC_MAX_BODY]).await;
        assert_eq!(code(&v), Some(PARSE_ERROR), "{v}");
        assert_eq!(r.service.counters.parsed.load(Ordering::SeqCst), 1);
        // Story 19.15: the router's limit is the submit's (600,000 B), so over the router an 8,193-byte body of another method reaches the handler, which
        // still refuses it before the parser; a body over the submit's cap is refused by the router (413)
        let (addr, server) = serve(r.service.clone()).await;
        let (status, body) = send(addr, "POST", "/json_rpc", &over).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(code(&serde_json::from_str::<Value>(&body).unwrap()), Some(INVALID_REQUEST), "{body}");
        assert_eq!(r.service.counters.parsed.load(Ordering::SeqCst), 1, "the 8,193-byte body reached the parser");
        let (status, _) = send(addr, "POST", "/json_rpc", &vec![b' '; MERGE_MINING_RPC_MAX_SUBMIT_BODY + 1]).await;
        assert_eq!(status, 413);
        assert_eq!(r.service.counters.parsed.load(Ordering::SeqCst), 1, "the router let the oversized body through to the parser");
        server.abort();
    }

    /// 2. Lets through: a parser error that is not -32700, a batch served (one request multiplying into many), or an id that is dropped or reflected as a
    /// structure.
    #[tokio::test]
    async fn story_19_14_not_json_is_32700_an_array_is_32600_and_the_id_is_echoed_or_null() {
        let r = rig();
        let v = r.service.handle(b"{not json").await;
        assert_eq!((code(&v), v["id"].clone()), (Some(PARSE_ERROR), Value::Null), "{v}");
        let v = r.service.handle(br#"[{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}]"#).await;
        assert_eq!((code(&v), v["id"].clone()), (Some(INVALID_REQUEST), Value::Null), "{v}");
        let v = r.service.handle(br#""a string""#).await;
        assert_eq!(code(&v), Some(INVALID_REQUEST), "{v}");
        let v = r.service.handle(br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}"#).await;
        assert_eq!(v["id"], json!("0"), "P2Pool's string id is echoed: {v}");
        let v = r.service.handle(br#"{"jsonrpc":"2.0","id":7,"method":"merge_mining_get_chain_id"}"#).await;
        assert_eq!(v["id"], json!(7), "{v}");
        let v = r.service.handle(br#"{"jsonrpc":"2.0","id":{"x":1},"method":"merge_mining_get_chain_id"}"#).await;
        assert_eq!((code(&v), v["id"].clone()), (Some(INVALID_REQUEST), Value::Null), "a structured id is refused, not reflected: {v}");
        let v = r.service.handle(br#"{"jsonrpc":"1.0","id":3,"method":"merge_mining_get_chain_id"}"#).await;
        assert_eq!((code(&v), v["id"].clone()), (Some(INVALID_REQUEST), json!(3)), "{v}");
        let v = r.service.handle(br#"{"jsonrpc":"2.0","id":3}"#).await;
        assert_eq!(code(&v), Some(INVALID_REQUEST), "{v}");
        // deeper than the bound is refused before the parser
        let parsed = r.service.counters.parsed.load(Ordering::SeqCst);
        let deep = format!("{}{}", "[".repeat(MERGE_MINING_RPC_MAX_DEPTH + 1), "]".repeat(MERGE_MINING_RPC_MAX_DEPTH + 1));
        let v = r.service.handle(deep.as_bytes()).await;
        assert_eq!(code(&v), Some(INVALID_REQUEST), "{v}");
        assert_eq!(r.service.counters.parsed.load(Ordering::SeqCst), parsed, "a too-deep body reached the parser");
        assert_eq!(json_depth(br#"{"a":"[[[[[[[[[[[["}"#), 1, "brackets inside a string do not count");
        assert_eq!(json_depth(br#"{"a":"\"[[[[[[[[[[[["}"#), 1, "an escaped quote does not end the string");
        assert_eq!(builds(&r), 0);
    }

    /// 3. Lets through: an unknown method answered as something else, or a listed method that is not dispatched. (Story 19.15 serves the submit: it was
    /// `-32601` until then; a submit with malformed params is now `-32602` and builds and submits nothing.)
    #[tokio::test]
    async fn story_19_14_an_unknown_method_is_32601_and_every_listed_method_is_dispatched() {
        let r = rig();
        let v = r.service.handle(br#"{"jsonrpc":"2.0","id":"0","method":"getblocktemplate"}"#).await;
        assert_eq!(code(&v), Some(METHOD_NOT_FOUND), "{v}");
        let v = r
            .service
            .handle(br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_submit_solution","params":{"aux_blob":"","aux_hash":"","aux_merkle_proof":[],"aux_merkle_proof_path":0,"blob":""}}"#)
            .await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "{v}");
        assert_eq!(builds(&r), 0);
        assert!(r.fake.submitted().is_empty());
        // every listed method is dispatched (none answers "unknown method")
        for m in METHODS.iter() {
            let v = r.service.handle(json!({"jsonrpc": "2.0", "id": 1, "method": m}).to_string().as_bytes()).await;
            assert_ne!(code(&v), Some(METHOD_NOT_FOUND), "{m} is listed but not dispatched: {v}");
        }
    }

    /// 4. Lets through: a template built for a request whose fields are missing or of the wrong type (the cost paid before the request was understood).
    #[tokio::test]
    async fn story_19_14_params_that_are_not_an_object_or_miss_a_field_are_32602() {
        let r = rig();
        let good = json!({"address": "pool-1", "aux_hash": ZERO, "height": 3_600_000u64, "prev_id": "ab".repeat(32)});
        let mut cases: Vec<(String, Value)> = vec![("params an array".into(), json!([1, 2])), ("params a string".into(), json!("x"))];
        for field in ["address", "aux_hash", "height", "prev_id"] {
            let mut p = good.clone();
            p.as_object_mut().unwrap().remove(field);
            cases.push((format!("no {field}"), p));
        }
        for (field, bad) in [
            ("address", json!(5)),
            ("aux_hash", json!("zz".repeat(32))),
            ("aux_hash", json!("00".repeat(31))),
            ("height", json!(-1)),
            ("height", json!("3600000")),
            ("prev_id", json!("ab".repeat(31))),
            ("prev_id", json!("")),
        ] {
            let mut p = good.clone();
            p[field] = bad.clone();
            cases.push((format!("{field} = {bad}"), p));
        }
        for (what, params) in cases {
            let body = json!({"jsonrpc": "2.0", "id": "0", "method": "merge_mining_get_aux_block", "params": params}).to_string();
            let v = r.service.handle(body.as_bytes()).await;
            assert_eq!(code(&v), Some(INVALID_PARAMS), "{what}: {v}");
        }
        let v = r.service.handle(br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_aux_block"}"#).await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "no params: {v}");
        assert_eq!(builds(&r), 0, "a malformed request built a template");
        // the good one, and an empty aux_hash (the start), are served
        for aux in [ZERO, ""] {
            let v = r.service.handle(&aux_req("pool-1", aux)).await;
            assert!(v.get("result").is_some(), "{v}");
        }
    }

    /// 5. Lets through: a flooder who costs the node a parse and a build for every request.
    #[tokio::test]
    async fn story_19_14_the_bucket_refuses_the_twenty_first_request_in_a_second_with_32001_and_builds_nothing() {
        let clock = Planted::new();
        let mut b = Bucket::new(clock.now());
        for i in 0..MERGE_MINING_RPC_BURST {
            assert!(b.take(clock.now()), "burst request {i}");
        }
        assert!(!b.take(clock.now()), "past the burst at one instant");
        // then, over one second, MERGE_MINING_RPC_RATE (20) more and not the twenty-first
        let mut served = 0;
        for _ in 0..20 {
            clock.advance(50);
            served += u64::from(b.take(clock.now()));
        }
        assert_eq!(served, MERGE_MINING_RPC_RATE);
        assert!(!b.take(clock.now()), "the twenty-first request in the second");
        // through the service: a spent bucket refuses with -32001 before any parse or build
        let r = rig();
        for _ in 0..MERGE_MINING_RPC_BURST {
            r.service.handle(&aux_req("pool-1", ZERO)).await;
        }
        let (parsed, built) = (r.service.counters.parsed.load(Ordering::SeqCst), builds(&r));
        assert_eq!(built, 1, "the burst was served from one template");
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(code(&v), Some(OVER_BUDGET), "{v}");
        assert_eq!((r.service.counters.parsed.load(Ordering::SeqCst), builds(&r)), (parsed, built), "a refused request was parsed or built");
        // the honest control: a poll at P2Pool's rate (2 a second) is always served
        r.clock.advance(60_000);
        for _ in 0..120 {
            r.clock.advance(500);
            let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
            assert!(v.get("result").is_some(), "an honest poll was refused: {v}");
        }
    }

    /// 6. Lets through: requests that queue without bound and hold the node's threads.
    #[tokio::test]
    async fn story_19_14_at_most_four_requests_are_in_flight() {
        let r = rig();
        let now = r.clock.now();
        let held: Vec<_> = (0..MERGE_MINING_RPC_IN_FLIGHT).map(|_| r.service.budget().admit(now).expect("within the bound")).collect();
        let e = r.service.budget().admit(now).expect_err("a fifth in flight");
        assert_eq!(e.code, CANNOT_SERVE);
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert_eq!(builds(&r), 0);
        drop(held);
        assert!(r.service.handle(&aux_req("pool-1", ZERO)).await.get("result").is_some(), "the permits came back");
        // review patch 5: a busy refusal spends no token of the rate (the permit is taken first)
        let clock = Planted::new();
        let b = Budget::new(clock.now());
        let held: Vec<_> = (0..MERGE_MINING_RPC_IN_FLIGHT).map(|_| b.admit(clock.now()).unwrap()).collect();
        for _ in 0..100 {
            assert_eq!(b.admit(clock.now()).unwrap_err().code, CANNOT_SERVE);
        }
        drop(held);
        for i in 0..(MERGE_MINING_RPC_BURST - MERGE_MINING_RPC_IN_FLIGHT as u64) {
            drop(b.admit(clock.now()).unwrap_or_else(|e| panic!("token {i} was spent by a busy refusal: {e:?}")));
        }
        assert_eq!(b.admit(clock.now()).unwrap_err().code, OVER_BUDGET, "and the burst is exactly spent");
    }

    // ---- T2 ----

    /// 7. Lets through: a chain id other than the genesis id the merge-mining tag commits to, or a denomination P2Pool refuses.
    #[tokio::test]
    async fn story_19_14_get_chain_id_returns_the_genesis_id_ticker_and_denomination() {
        let r = rig();
        let v = r.service.handle(br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}"#).await;
        assert_eq!(v["result"], json!({"chain_id": hex::encode(ID), "ticker": "AGC", "denomination": 1_000_000_000u64}), "{v}");
        assert_eq!(u128::from(DENOMINATION), phase1_math::COIN, "the denomination is COIN");
        // the node's own source names the genesis id, the value the template carries (aux_chain_unique_id), in a process running the network
        let network = Network::get_current_or_user_setting_or_default();
        let node = NodeSource::new(network, ChainModelHandle::default()).unwrap();
        let want = tari_core::blocks::genesis_block::aux_chain_unique_id(network).expect("the process runs its own network");
        assert_eq!(node.chain_id().map(hex::encode), Some(hex::encode(want.as_slice())));
    }

    /// 8. Lets through: an empty or wrong chain id when the process's network is not the node's (P2Pool would put AGC in the wrong slot).
    #[tokio::test]
    async fn story_19_14_get_chain_id_is_an_error_when_the_process_network_is_not_the_nodes() {
        let fake = Arc::new(Fake { chain_id: None, ..Arc::try_unwrap(Fake::at(100)).ok().unwrap() });
        let r = rig_with(fake, &key_text(101, 10), LabelPolicy::default());
        let v = r.service.handle(br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}"#).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert!(v["error"]["message"].as_str().unwrap().contains("cannot name its chain"), "{v}");
        assert!(v.get("result").is_none());
        // review patch 3: and no template is served either
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert!(v["error"]["message"].as_str().unwrap().contains("cannot name its chain"), "{v}");
        assert_eq!(builds(&r), 0);
        // the node's own source: another network than the process's names nothing
        let other = if Network::get_current_or_user_setting_or_default() == Network::MainNet { Network::LocalNet } else { Network::MainNet };
        assert_eq!(NodeSource::new(other, ChainModelHandle::default()).unwrap().chain_id(), None);
    }

    // ---- T3 ----

    /// 9. Lets through: a reply whose diff, hash or blob is not the held template's (P2Pool mines for a block the node will not accept).
    #[tokio::test]
    async fn story_19_14_get_aux_block_returns_blob_diff_hash_and_height_of_the_held_template() {
        let r = rig();
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        let res = &v["result"];
        let want_hash = fake_hash(101, &tip_hash(100), &pk_of(101));
        assert_eq!(res["aux_hash"], json!(hex::encode(want_hash)), "{v}");
        assert_eq!(res["aux_diff"].as_u64(), Some(r.fake.diff), "the template's target, as a JSON unsigned integer");
        assert_eq!(res["aux_height"].as_u64(), Some(101));
        let blob = hex::decode(res["aux_blob"].as_str().unwrap()).unwrap();
        assert_eq!(blob.len(), 72);
        assert_eq!(&blob[..32], &want_hash);
        assert_eq!(&blob[32..40], &101u64.to_be_bytes());
        assert_eq!(&blob[40..], &tip_hash(100));
        assert!(res.get("aux_reward").is_none() && res.get("aux_fees").is_none(), "the reward fields are omitted (Open Question 4)");
        let held = r.service.held_by_hash(&want_hash).expect("held by its hash");
        assert_eq!((held.height, held.pk), (101, pk_of(101)));
        // the reply's hash is the template's merge-mining hash as given, never a hash of the blob
        assert_eq!(held.template.merge_mining_hash, want_hash.to_vec());
    }

    /// 10. Lets through (m1): a template built for every poll (P2Pool polls twice a second), or one reused after it is too old to carry new payments.
    #[tokio::test]
    async fn story_19_14_the_same_request_twice_inside_thirty_seconds_builds_one_template() {
        let r = rig();
        let a = r.service.handle(&aux_req("pool-1", ZERO)).await;
        r.clock.advance(29_000);
        let b = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(a["result"], b["result"]);
        assert_eq!(builds(&r), 1);
        r.clock.advance(1_000);
        r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(builds(&r), 2, "a template 30 s old is built again");
        // the same height: the same key (one miner at one height links nothing), recorded once
        let asked = r.fake.asked();
        assert_eq!(asked[0], asked[1]);
        let used = std::fs::read_to_string(r.dir.path().join(USED_KEYS_FILE)).unwrap();
        assert_eq!(used.lines().count(), 1, "{used}");
    }

    /// 11. Lets through: a poll that carries the held hash changing what P2Pool holds.
    #[tokio::test]
    async fn story_19_14_a_request_with_the_current_aux_hash_changes_nothing() {
        let r = rig();
        let first = r.service.handle(&aux_req("pool-1", ZERO)).await;
        let held = first["result"]["aux_hash"].as_str().unwrap().to_string();
        let again = r.service.handle(&aux_req("pool-1", &held)).await;
        assert_eq!(again["result"]["aux_hash"], json!(held));
        assert_eq!(again["result"], first["result"]);
        assert_eq!((builds(&r), r.service.held()), (1, 1));
    }

    /// 12. Lets through (m6): a template on a stale tip served after a block landed, or the old template dropped before Story 19.15 can refuse its solution
    /// as stale by name.
    #[tokio::test]
    async fn story_19_14_a_moved_tip_builds_a_fresh_template_and_keeps_the_old_one_for_its_time() {
        let r = rig();
        let a = r.service.handle(&aux_req("pool-1", ZERO)).await;
        r.fake.set_tip(101);
        r.clock.advance(1_000);
        let b = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_ne!(a["result"]["aux_hash"], b["result"]["aux_hash"]);
        assert_eq!(b["result"]["aux_height"].as_u64(), Some(102));
        assert_eq!(builds(&r), 2);
        assert_eq!(r.fake.asked()[1].0, pk_of(102), "the new height is paid to its own key");
        let old = hex32(a["result"]["aux_hash"].as_str().unwrap()).unwrap();
        assert!(r.service.held_by_hash(&old).is_some(), "the old template is kept for its time");
        r.clock.advance(TEMPLATE_CACHE_SECS * 1_000);
        assert!(r.service.held_by_hash(&old).is_none(), "and dropped after it");
    }

    fn held_at(n: u64, created: Instant) -> Held {
        Held {
            aux_hash: fake_hash(n, &[0; 32], &[]),
            height: n,
            parent: tip_hash(n - 1),
            pk: pk_of(n),
            diff: 1,
            created,
            template: ProtoTemplate::default(),
        }
    }

    /// 13. Lets through (m7): a cache that grows with every block (or every flooder's poll) and holds templates for ever.
    #[test]
    fn story_19_14_the_cache_holds_sixteen_and_drops_the_oldest_and_after_600_seconds() {
        let clock = Planted::new();
        let mut t = Templates::default();
        for n in 1..=(TEMPLATE_CACHE_MAX as u64 + 1) {
            t.insert(held_at(n, clock.now()), clock.now());
            clock.advance(1_000);
        }
        assert_eq!(t.len(), TEMPLATE_CACHE_MAX);
        assert!(t.by_hash(&held_at(1, clock.now()).aux_hash, clock.now()).is_none(), "the oldest went first");
        assert!(t.by_hash(&held_at(2, clock.now()).aux_hash, clock.now()).is_some());
        clock.advance(TEMPLATE_CACHE_SECS * 1_000);
        t.purge(clock.now());
        assert!(t.is_empty(), "every template is past {TEMPLATE_CACHE_SECS} s");
        // re-inserting a hash replaces it, never duplicates it
        t.insert(held_at(5, clock.now()), clock.now());
        t.insert(held_at(5, clock.now()), clock.now());
        assert_eq!(t.len(), 1);
    }

    /// 14. Lets through: a coinbase-only template hidden from the operator, or refused (P2Pool would then mine nothing for AGC).
    #[tokio::test]
    async fn story_19_14_a_degraded_template_is_served_and_logged() {
        let r = rig();
        r.fake.degraded.store(true, Ordering::SeqCst);
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert!(v.get("result").is_some(), "{v}");
        assert_eq!(r.service.counters.degraded.load(Ordering::SeqCst), 1, "counted (and logged with it)");
    }

    /// 15. Lets through: a node error swallowed into an empty result (P2Pool would treat it as "unchanged" and keep a dead job).
    #[tokio::test]
    async fn story_19_14_a_template_error_is_32000_with_the_nodes_reason() {
        let r = rig();
        *r.fake.fail.lock().unwrap() = Some("the AGC chain model is unavailable: syncing".into());
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert!(v["error"]["message"].as_str().unwrap().contains("syncing"), "{v}");
        assert!(v.get("result").is_none());
        assert_eq!(r.service.held(), 0);
        assert!(!r.dir.path().join(USED_KEYS_FILE).exists(), "a key is recorded only for a template that is answered");
    }

    /// 16 (rewritten by D-858). Lets through: a label that names the payee (a P2Pool, or anyone who can reach the port, redirecting the coinbase).
    #[tokio::test]
    async fn story_19_14_the_label_never_names_the_payee() {
        let r = rig();
        let a = r.service.handle(&aux_req("pool-1", ZERO)).await;
        let b = r.service.handle(&aux_req("someone-else", ZERO)).await;
        assert_eq!(a["result"], b["result"], "the label changes nothing: the payee is the key file's");
        assert_eq!(builds(&r), 1, "a second label built no second template (the cache is keyed by the tip and the hash, never the label)");
        r.fake.set_tip(101);
        r.service.handle(&aux_req("4AttackerMoneroAddressxxxxxxxxxxxxxxxxxxxxxx", ZERO)).await;
        for (pk, tag) in r.fake.asked() {
            let h = u64::from_be_bytes(pk[24..].try_into().unwrap());
            assert_eq!((pk, tag), (pk_of(h), tag_of(h)), "every template paid the key file's key of its height");
        }
    }

    // ---- T4, rewritten by D-858 ----

    /// 17 (rewritten). Lets through: a key file in the wallet's own format read wrongly, or a height paid to another height's key or tag.
    #[tokio::test]
    async fn story_19_14_the_wallets_key_file_names_the_payee_of_each_height() {
        // the shape `agc-wallet coinbase-keys --from 101 --count 2` prints (wallet/src/main.rs `coinbase_keys`: `{height} {pk hex} {64 zero digits}`)
        let text = format!("101 {} {}\n\n102 {} {}\n", hex::encode(pk_of(101)), "00".repeat(32), hex::encode(pk_of(102)), "00".repeat(32));
        let keys = KeyFile::parse(&text).unwrap();
        assert_eq!((keys.first(), keys.last(), keys.len()), (101, 102, 2));
        assert_eq!(keys.get(102), Some((pk_of(102), [0; 32])));
        assert_eq!(keys.get(103), None);
        assert_eq!(keys.fingerprint().len(), 32);
        assert!(!text.contains(keys.fingerprint()));
        let r = rig_with(Fake::at(100), &text, LabelPolicy::default());
        r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(r.fake.asked(), vec![(pk_of(101), [0; 32])], "the template pays the file's key and tag for its height");
    }

    /// 18 (rewritten). Lets through: a key file that pays one key twice, a key the template refuses, or a file large enough to cost the node its memory.
    #[test]
    fn story_19_14_every_malformed_key_file_is_refused_by_name() {
        let k = |h: u64| hex::encode(pk_of(h));
        let t = |h: u64| hex::encode(tag_of(h));
        let modulus = hex::encode(tari_core::validation::payment::BN254_FR_MODULUS_BE);
        let cases: Vec<(&str, String, &str)> = vec![
            ("empty", String::new(), "holds no key"),
            ("two fields", format!("1 {}\n", k(1)), "got 2 field(s)"),
            ("four fields", format!("1 {} {} x\n", k(1), t(1)), "got 4 field(s)"),
            ("a height that is not a number", format!("x1 {} {}\n", k(1), t(1)), "not a number"),
            ("a short pk", format!("1 {} {}\n", &k(1)[2..], t(1)), "pk is not 64 hex"),
            ("a pk that is not hex", format!("1 {}zz {}\n", &k(1)[2..], t(1)), "pk is not 64 hex"),
            ("a short tag", format!("1 {} {}\n", k(1), &t(1)[2..]), "tag is not 64 hex"),
            ("a pk at r", format!("1 {modulus} {}\n", t(1)), "not a canonical field element"),
            ("a duplicate height", format!("1 {} {}\n1 {} {}\n", k(1), t(1), k(2), t(2)), "height 1 appears twice"),
            ("a duplicate key", format!("1 {} {}\n2 {} {}\n", k(1), t(1), k(1), t(2)), "repeats the key of height 1"),
            ("a line too long", format!("1 {} {}{}\n", k(1), t(1), " ".repeat(MAX_KEY_LINE_BYTES)), "longer than"),
        ];
        for (what, text, want) in cases {
            let e = KeyFile::parse(&text).expect_err(what);
            assert!(e.contains(want), "{what}: {e}");
            assert!(!e.contains(&k(1)) && !e.contains(&k(2)), "{what}: the refusal echoes a key: {e}");
        }
        // more entries than the cap (the real cap is MAX_KEY_ENTRIES; the same code path at a cap of 3)
        assert!(KeyFile::parse_capped(&key_text(1, 4), 3).unwrap_err().contains("more than 3 keys"));
        assert!(KeyFile::parse_capped(&key_text(1, 3), 3).is_ok());
        // a file over the byte limit is refused before it is read (sparse, so the test writes nothing)
        let dir = tempfile::tempdir().unwrap();
        let big = dir.path().join("big.txt");
        File::create(&big).unwrap().set_len(MAX_KEY_FILE_BYTES + 1).unwrap();
        assert!(KeyFile::load(&big).unwrap_err().contains("over the"));
        assert_eq!(MAX_KEY_FILE_BYTES, 16_000_000);
    }

    /// 19 (rewritten). Lets through: a label longer than P2Pool can send (it would arrive empty, with no error on the pool's side).
    #[test]
    fn story_19_14_the_longest_label_fits_the_pools_request_buffer_as_read_at_the_pin() {
        // the request P2Pool v4.18.1 writes (`merge_mining_client_json_rpc.cpp:224-231`) at a 7-digit Monero height, less the address
        let before = r#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_aux_block","params":{"address":""#;
        let after = format!(r#"","aux_hash":"{ZERO}","height":3600000,"prev_id":"{ZERO}"}}}}"#);
        assert_eq!(before.len() + after.len(), P2POOL_REQUEST_FIXED);
        assert!(MAX_LABEL_CHARS + P2POOL_REQUEST_FIXED <= P2POOL_REQUEST_BUF, "the longest label fits P2Pool's request buffer");
        assert_eq!(MAX_LABEL_CHARS + P2POOL_REQUEST_FIXED, P2POOL_REQUEST_BUF, "and is the longest that does");
        assert!(check_label_shape(&"a".repeat(MAX_LABEL_CHARS)).is_ok());
        assert!(check_label_shape(&"a".repeat(MAX_LABEL_CHARS + 1)).is_err());
        // the fingerprint the node suggests is a label that passes
        assert!(check_label_shape(KeyFile::parse(&key_text(1, 2)).unwrap().fingerprint()).is_ok());
    }

    /// 20 (rewritten). Lets through: a pool pointed at the wrong node serving silently, an empty (dropped) label accepted without the operator's say, or a label
    /// P2Pool would have to escape.
    #[tokio::test]
    async fn story_19_14_a_wrong_empty_or_unescaped_label_is_refused_by_name() {
        let r = rig_with(Fake::at(100), &key_text(101, 10), LabelPolicy { expected: Some("pool-a".into()), allow_empty: false });
        for (label, why) in [
            ("pool-b", "not the one this node expects"),
            ("", "empty"),
            ("pool a", "a character other than"),
            ("pool\"a", "a character other than"),
            ("pööl", "a character other than"),
        ] {
            let v = r.service.handle(&aux_req(label, ZERO)).await;
            assert_eq!(code(&v), Some(INVALID_PARAMS), "{label:?}: {v}");
            assert!(v["error"]["message"].as_str().unwrap().contains(why), "{label:?}: {v}");
        }
        let long = "a".repeat(MAX_LABEL_CHARS + 1);
        assert_eq!(code(&r.service.handle(&aux_req(&long, ZERO)).await), Some(INVALID_PARAMS));
        assert_eq!(builds(&r), 0);
        assert!(r.service.handle(&aux_req("pool-a", ZERO)).await.get("result").is_some());
        // an empty label only when the operator allows it
        let open = rig_with(Fake::at(100), &key_text(101, 10), LabelPolicy { expected: None, allow_empty: true });
        assert!(open.service.handle(&aux_req("", ZERO)).await.get("result").is_some());
    }

    /// D-858 item 1. Lets through: a height the file does not cover paid to a repeated, default, null or burn key.
    #[tokio::test]
    async fn story_19_14_a_height_past_the_key_file_is_refused_never_padded() {
        let r = rig_with(Fake::at(110), &key_text(101, 10), LabelPolicy::default());
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        let msg = v["error"]["message"].as_str().unwrap();
        assert!(msg.contains("no key for height 111") && msg.contains("101 to 110"), "{msg}");
        assert_eq!(builds(&r), 0, "no template was built with any key");
        assert!(r.fake.asked().is_empty());
        // and the low end: a tip below the file's first height is refused the same way
        let low = rig_with(Fake::at(50), &key_text(101, 10), LabelPolicy::default());
        assert_eq!(code(&low.service.handle(&aux_req("pool-1", ZERO)).await), Some(CANNOT_SERVE));
    }

    /// D-858 item 2 (Jean). Lets through: a key paid twice because the node restarted with a file that reuses one.
    #[tokio::test]
    async fn story_19_14_a_key_used_before_a_restart_is_refused_after_it() {
        let r = rig();
        r.service.handle(&aux_req("pool-1", ZERO)).await;
        let path = r.dir.path().join(USED_KEYS_FILE);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("101 {}\n", hex::encode(pk_of(101))), "recorded before the reply");
        // a restart with the same file at the same height loads (a competing template at one height reuses its key)
        let same = KeyFile::parse(&key_text(101, 100)).unwrap();
        assert!(UsedKeys::load(&path, &same).is_ok());
        // a restart with a file that pays height 101's key at height 105 is refused, naming heights, never the key
        let reused = format!("105 {} {}\n", hex::encode(pk_of(101)), hex::encode(tag_of(105)));
        let e = UsedKeys::load(&path, &KeyFile::parse(&reused).unwrap()).err().expect("a reused key");
        assert!(e.contains("height 105") && e.contains("height 101"), "{e}");
        assert!(!e.contains(&hex::encode(pk_of(101))), "the refusal echoes the key: {e}");
        // a torn last line (a crash during its write) is ignored AND cut (review patch 1): the next record starts its own line, and the next restart loads
        std::fs::write(&path, format!("101 {}\n102 {}", hex::encode(pk_of(101)), &hex::encode(pk_of(102))[..10])).unwrap();
        let mut torn = UsedKeys::load(&path, &same).expect("a torn tail is not a refusal");
        assert_eq!(std::fs::read_to_string(&path).unwrap(), format!("101 {}\n", hex::encode(pk_of(101))), "the torn tail is cut");
        assert_eq!(torn.record(102, &pk_of(102)), Ok(true));
        let again = UsedKeys::load(&path, &same).expect("the restart after next loads");
        assert_eq!(again.by_pk.get(&pk_of(102)), Some(&102), "the key recorded after the cut is held");
        assert_eq!(again.by_pk.get(&pk_of(101)), Some(&101));
        assert!(again.check(103, &pk_of(102)).is_err());
        std::fs::write(&path, "101 nothex\n").unwrap();
        assert!(UsedKeys::load(&path, &same).is_err());
        // and the in-memory set refuses the same reuse while running
        let mut used = UsedKeys::load(&r.dir.path().join("fresh.txt"), &same).unwrap();
        assert_eq!(used.record(101, &pk_of(101)), Ok(true));
        assert_eq!(used.record(101, &pk_of(101)), Ok(false));
        assert!(used.record(102, &pk_of(101)).is_err());
    }

    /// Lets through: a block that landed during the build paid to the key of the height before it (one key at two heights).
    #[tokio::test]
    async fn story_19_14_a_template_for_another_height_than_its_key_is_asked_again_with_that_heights_key() {
        let r = rig();
        r.fake.advance.store(1, Ordering::SeqCst);
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(v["result"]["aux_height"].as_u64(), Some(102), "{v}");
        let asked = r.fake.asked();
        assert_eq!(asked.iter().map(|(pk, _)| *pk).collect::<Vec<_>>(), vec![pk_of(101), pk_of(102)]);
        let used = std::fs::read_to_string(r.dir.path().join(USED_KEYS_FILE)).unwrap();
        assert_eq!(used, format!("102 {}\n", hex::encode(pk_of(102))), "only the key of the template answered is recorded");
        // a tip that keeps moving is refused after the retries
        r.fake.advance.store(u64::from(TEMPLATE_RETRIES) + 1, Ordering::SeqCst);
        r.clock.advance(31_000);
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
    }

    /// D-858 item 2 (Jean). Lets through: a key or a tag echoed to whoever can reach the port.
    #[tokio::test]
    async fn story_19_14_no_reply_echoes_a_key_or_a_tag() {
        let r = rig_with(Fake::at(100), &key_text(101, 2), LabelPolicy::default());
        let mut replies = Vec::new();
        replies.push(r.service.handle(&aux_req("pool-1", ZERO)).await);
        replies.push(r.service.handle(br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}"#).await);
        r.fake.set_tip(101);
        replies.push(r.service.handle(&aux_req("pool-1", ZERO)).await);
        r.fake.set_tip(102);
        replies.push(r.service.handle(&aux_req("pool-1", ZERO)).await);
        assert_eq!(code(replies.last().unwrap()), Some(CANNOT_SERVE), "the file is exhausted");
        for v in &replies {
            let text = v.to_string();
            for h in 101..=103 {
                assert!(!text.contains(&hex::encode(pk_of(h))) && !text.contains(&hex::encode(tag_of(h))), "a key or tag in {text}");
            }
        }
    }

    // ---- T5: the listener ----

    async fn serve(service: Arc<Service>) -> (SocketAddr, tokio::task::JoinHandle<std::io::Result<()>>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        (addr, tokio::spawn(async move { axum::serve(listener, router(service)).await }))
    }

    /// One HTTP/1.0 request; the status code and the body. Bounded, so a misbehaving server fails the test by name.
    async fn send(addr: SocketAddr, method: &str, path: &str, body: &[u8]) -> (u16, String) {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let head = format!("{method} {path} HTTP/1.0\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n", body.len());
        stream.write_all(head.as_bytes()).await.unwrap();
        let _ = stream.write_all(body).await;
        let mut reply = Vec::new();
        let _ = timeout(Duration::from_secs(30), stream.read_to_end(&mut reply)).await.expect("no reply within 30 s");
        let reply = String::from_utf8_lossy(&reply).to_string();
        let code = reply.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or_else(|| panic!("no status in {reply:?}"));
        (code, reply.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default())
    }

    /// 21. Lets through: a port that listens on a node whose operator never asked for it, or one that starts without a key file or a chain model.
    #[tokio::test]
    async fn story_19_14_the_port_is_off_unless_configured_and_a_default_node_binds_nothing() {
        let shutdown = tari_shutdown::Shutdown::new();
        let default = BaseNodeConfig::default();
        assert_eq!(default.merge_mining_rpc_listen_address, None);
        assert!(!default.merge_mining_rpc_allow_non_loopback && !default.merge_mining_allow_empty_label);
        let loaded = {
            let cfg = config::Config::builder().build().unwrap();
            <BaseNodeConfig as tari_common::DefaultConfigLoader>::load_from(&cfg).expect("an empty config loads")
        };
        assert_eq!(loaded.merge_mining_rpc_listen_address, None);
        assert!(matches!(start(&default, ChainModelHandle::default(), shutdown.to_signal()).await, Ok(None)));
        assert!(matches!(start(&loaded, ChainModelHandle::default(), shutdown.to_signal()).await, Ok(None)));
        // configured, on a node with no chain model: refused, nothing bound
        let mut on = BaseNodeConfig::default();
        on.merge_mining_rpc_listen_address = Some("127.0.0.1:0".parse().unwrap());
        let e = start(&on, ChainModelHandle::default(), shutdown.to_signal()).await.err().expect("refused");
        assert!(e.contains("no AGC chain model"), "{e}");
        // the key is read where the HTTP port's is: the config file
        let cfg = config::Config::builder()
            .add_source(config::File::from_str(
                "[base_node]\nmerge_mining_rpc_listen_address = \"127.0.0.1:18145\"\nmerge_mining_coinbase_keys = \"keys.txt\"\nmerge_mining_expected_label = \"pool-a\"\n",
                config::FileFormat::Toml,
            ))
            .build()
            .unwrap();
        let set = <BaseNodeConfig as tari_common::DefaultConfigLoader>::load_from(&cfg).expect("the keys load");
        assert_eq!(set.merge_mining_rpc_listen_address, Some("127.0.0.1:18145".parse().unwrap()));
        assert_eq!(set.merge_mining_coinbase_keys, Some(PathBuf::from("keys.txt")));
        assert_eq!(set.merge_mining_expected_label.as_deref(), Some("pool-a"));
    }

    /// 22. Lets through: a port with no authentication opened beyond loopback without the operator's flag, or silently with it.
    #[test]
    fn story_19_14_a_non_loopback_bind_warns() {
        for lo in ["127.0.0.1:18145", "[::1]:18145", "[::ffff:127.0.0.1]:18145"] {
            assert_eq!(bind_policy(lo.parse().unwrap(), false), Ok(None), "{lo}");
        }
        let wide: SocketAddr = "0.0.0.0:18145".parse().unwrap();
        let e = bind_policy(wide, false).unwrap_err();
        assert!(e.contains("merge_mining_rpc_allow_non_loopback"), "{e}");
        let w = bind_policy(wide, true).unwrap().expect("a warning");
        assert!(w.contains("0.0.0.0:18145") && w.contains("NO authentication"), "{w}");
        assert!(bind_policy("192.168.1.5:18145".parse().unwrap(), true).unwrap().is_some());
    }

    /// 23. Lets through: another verb or path reaching the handler (a GET served from a browser's page, say).
    #[tokio::test]
    async fn story_19_14_get_and_other_paths_are_refused() {
        let r = rig();
        let (addr, server) = serve(r.service.clone()).await;
        let chain_id = br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}"#;
        for path in ["/json_rpc", "/"] {
            let (status, body) = send(addr, "POST", path, chain_id).await;
            assert_eq!(status, 200, "POST {path}: {body}");
            assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["result"]["ticker"], json!("AGC"));
            for verb in ["GET", "PUT", "DELETE"] {
                assert_eq!(send(addr, verb, path, b"").await.0, 405, "{verb} {path}");
            }
        }
        assert_eq!(send(addr, "POST", "/other", chain_id).await, (404, String::new()));
        assert_eq!(send(addr, "GET", "/get_agc_tip", b"").await, (404, String::new()));
        assert_eq!(r.service.counters.parsed.load(Ordering::SeqCst), 2, "only the two POSTs reached the handler");
        server.abort();
    }

    /// Review patch 6. Lets through: a hung driver holding the build lock and every permit of the port for ever.
    #[tokio::test(start_paused = true)]
    async fn story_19_14_a_hung_build_is_refused_after_its_timeout_and_frees_the_port() {
        let r = rig();
        r.fake.hang.store(true, Ordering::SeqCst);
        let v = r.service.handle(&aux_req("pool-1", ZERO)).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert!(v["error"]["message"].as_str().unwrap().contains("TEMPLATE_BUILD_TIMEOUT_SECS"), "{v}");
        assert!(!r.dir.path().join(USED_KEYS_FILE).exists(), "no key is recorded for a build that never answered");
        // the build lock and the permit came back: the next request builds
        r.fake.hang.store(false, Ordering::SeqCst);
        assert!(r.service.handle(&aux_req("pool-1", ZERO)).await.get("result").is_some());
    }

    /// Review patch 8. Lets through: a configured port that starts on a bad configuration, or a good one that does not answer on its socket.
    #[tokio::test]
    async fn story_19_14_a_configured_start_refuses_each_bad_config_and_serves_a_good_one() {
        let shutdown = tari_shutdown::Shutdown::new();
        let dir = tempfile::tempdir().unwrap();
        let keys = dir.path().join("keys.txt");
        std::fs::write(&keys, key_text(101, 100)).unwrap();
        let mut good = BaseNodeConfig::default();
        good.data_dir = dir.path().join("data");
        std::fs::create_dir_all(&good.data_dir).unwrap();
        good.merge_mining_rpc_listen_address = Some("127.0.0.1:0".parse().unwrap());
        good.merge_mining_coinbase_keys = Some(keys.clone());
        let source = || Fake::at(100) as Arc<dyn ChainSource>;
        // a bind beyond loopback without the flag
        let mut c = good.clone();
        c.merge_mining_rpc_listen_address = Some("0.0.0.0:0".parse().unwrap());
        let e = start_with(&c, source(), shutdown.to_signal()).await.err().expect("0.0.0.0 without the flag");
        assert!(e.contains("merge_mining_rpc_allow_non_loopback"), "{e}");
        // no key file
        let mut c = good.clone();
        c.merge_mining_coinbase_keys = None;
        let e = start_with(&c, source(), shutdown.to_signal()).await.err().expect("no key file");
        assert!(e.contains("merge_mining_coinbase_keys is not"), "{e}");
        // a malformed expected label (an empty one is "not set")
        let mut c = good.clone();
        c.merge_mining_expected_label = Some("pool a".into());
        let e = start_with(&c, source(), shutdown.to_signal()).await.err().expect("a bad expected label");
        assert!(e.contains("merge_mining_expected_label"), "{e}");
        // a key file that reuses a key the data directory recorded at another height
        let mut c = good.clone();
        c.data_dir = dir.path().join("used");
        std::fs::create_dir_all(&c.data_dir).unwrap();
        std::fs::write(c.data_dir.join(USED_KEYS_FILE), format!("90 {}\n", hex::encode(pk_of(101)))).unwrap();
        let e = start_with(&c, source(), shutdown.to_signal()).await.err().expect("a reused key");
        assert!(e.contains("height 101") && e.contains("height 90"), "{e}");
        // the good one (with an empty expected label, which is not set) binds loopback and answers over its socket
        let mut c = good.clone();
        c.merge_mining_expected_label = Some(String::new());
        let (addr, serving) = start_with(&c, source(), shutdown.to_signal()).await.expect("a good configuration starts");
        assert!(addr.ip().is_loopback() && addr.port() != 0);
        let (status, body) = send(addr, "POST", "/json_rpc", br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}"#).await;
        assert_eq!(status, 200, "{body}");
        assert_eq!(serde_json::from_str::<Value>(&body).unwrap()["result"]["chain_id"], json!(hex::encode(ID)));
        let (_, body) = send(addr, "POST", "/json_rpc", &aux_req("any-label", ZERO)).await;
        assert!(serde_json::from_str::<Value>(&body).unwrap().get("result").is_some(), "an empty expected label refuses nothing: {body}");
        serving.abort();
    }

    /// 25. Lets through: this module growing its own path into the chain (an AGC block type or a driver verb outside the allowlisted helpers).
    #[test]
    fn story_19_14_the_module_names_no_block_type_and_no_driver_verb() {
        let src = include_str!("merge_mining_rpc.rs");
        for needle in [
            concat!("Agc", "Block"),
            concat!("Coinbase", "Output"),
            concat!("build", "_template"),
            concat!("apply_block", "_bytes"),
            concat!("agc", "_service::"),
            concat!("agc", "_state::"),
            concat!("Agc", "Mempool"),
            concat!(".dri", "ver()."),
        ] {
            let hits: Vec<_> = src.lines().enumerate().filter(|(_, l)| !l.trim_start().starts_with("//") && l.contains(needle)).map(|(n, _)| n + 1).collect();
            assert!(hits.is_empty(), "merge_mining_rpc.rs names `{needle}` on lines {hits:?}");
        }
        // the two allowlisted helpers are the way in
        assert!(src.contains(concat!("agc_blocks::", "template(")) && src.contains(concat!("agc_blocks::", "respond_tip(")));
        // Story 19.15: the submit goes in through the node's one submit path, and only through it
        assert!(src.contains(concat!("agc_blocks::", "submit(")) && src.contains(concat!("agc_blocks::", "with_pow_data(")));
    }

    // =================================================================================================================================================
    // Story 19.15: merge_mining_submit_solution
    // =================================================================================================================================================

    use monero::{
        blockdata::transaction::{ExtraField, RawExtraField, SubField},
        VarInt,
    };
    use tari_core::{
        chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
        proof_of_work::{
            monero_rx::{MerkleTreeParameters, MoneroPowData},
            randomx_factory::{RandomXFactory, RandomXVMFactoryError},
        },
    };
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::{
        consensus::{consensus_constants::PowAlgorithmConstants, ConsensusConstantsBuilder},
        tari_proof_of_work::{Difficulty, DifficultyError, PowAlgorithm, PowError},
    };

    use crate::{
        miner_pow::{CANNED_SEED, CANNED_TEMPLATE},
        miner_solve::{SolveMode, Solver},
    };

    /// ⭐ **P2Pool's own code, transcribed for the stand-in** from the source at the pin (`P2POOL_COMMIT` of `toolchain/pins.env`, v4.18.1 abc83359; the
    /// tree `testnet/scripts/fetch_p2pool.sh` fetches), file and line named on each function. It is NOT AGC's `create_merkle_proof` or
    /// `insert_aux_chain_mr_and_info_into_block`: the point is that what P2Pool builds, AGC reads.
    mod p2pool {
        use sha2::{Digest, Sha256};

        pub type H = [u8; 32];

        /// `keccak(data, size, out)` of `src/keccak.cpp`: Monero's `cn_fast_hash`, Keccak-256.
        pub fn keccak(data: &[u8]) -> H {
            monero::Hash::new(data).to_bytes()
        }

        fn keccak2(a: &H, b: &H) -> H {
            let mut t = [0u8; 64];
            t[..32].copy_from_slice(a);
            t[32..].copy_from_slice(b);
            keccak(&t)
        }

        /// `writeVarint` of `src/util.h`: seven bits a byte, the low ones first.
        pub fn write_varint(mut v: u64, out: &mut Vec<u8>) {
            while v >= 0x80 {
                out.push((v as u8 & 0x7f) | 0x80);
                v >>= 7;
            }
            out.push(v as u8);
        }

        /// `PoolBlock::encode_merkle_tree_data`, `src/pool_block.h:226-233`.
        pub fn encode_merkle_tree_data(n_aux_chains: u32, nonce: u32) -> u64 {
            let mut n_bits = 1u32;
            while (1u32 << n_bits) < n_aux_chains && n_bits < 8 {
                n_bits += 1;
            }
            u64::from(n_bits - 1) | (u64::from(n_aux_chains - 1) << 3) | (u64::from(nonce) << (3 + n_bits))
        }

        /// The merge-mining tag P2Pool writes into the coinbase's `tx_extra`, `src/block_template.cpp:976-980`: `TX_EXTRA_MERGE_MINING_TAG` (3), the size
        /// byte `m_merkleTreeDataSize + HASH_SIZE`, the varint of `encode_merkle_tree_data`, the 32-byte root. One chain is P2Pool's data for one chain
        /// (`n_aux_chains - 1 = 0`, nonce 0): the varint 0.
        pub fn tag(n_aux_chains: u32, nonce: u32, root: &H) -> Vec<u8> {
            let mut data = Vec::new();
            write_varint(encode_merkle_tree_data(n_aux_chains, nonce), &mut data);
            let mut t = vec![0x03, (data.len() + 32) as u8];
            t.extend_from_slice(&data);
            t.extend_from_slice(root);
            t
        }

        /// `get_aux_slot`, `src/merkle.cpp:401-418`: `SHA256(id | nonce LE | 'm')`, its first four bytes read little-endian, mod `n`.
        pub fn get_aux_slot(id: &H, nonce: u32, n_aux_chains: u32) -> u32 {
            if n_aux_chains <= 1 {
                return 0;
            }
            let mut buf = Vec::with_capacity(37);
            buf.extend_from_slice(id);
            buf.extend_from_slice(&nonce.to_le_bytes());
            buf.push(b'm');
            let res = Sha256::digest(&buf);
            u32::from_le_bytes([res[0], res[1], res[2], res[3]]) % n_aux_chains
        }

        /// `find_aux_nonce`, `src/merkle.cpp:420-452`: the first nonce from `start` that puts every chain in a slot of its own, and (the stand-in's one
        /// addition, so a test can ask for a non-empty proof) that `also` accepts.
        pub fn find_aux_nonce(ids: &[H], start: u32, also: impl Fn(u32) -> bool) -> u32 {
            let n = ids.len() as u32;
            let mut i = start;
            loop {
                let mut slots = vec![false; ids.len()];
                let distinct = ids.iter().all(|id| {
                    let k = get_aux_slot(id, i, n) as usize;
                    !std::mem::replace(&mut slots[k], true)
                });
                if distinct && also(i) {
                    return i;
                }
                i = i.checked_add(1).expect("a nonce exists");
            }
        }

        /// `merkle_hash`, `src/merkle.cpp:27-67`.
        pub fn merkle_hash(hashes: &[H]) -> H {
            let count = hashes.len();
            match count {
                0 => [0; 32],
                1 => hashes[0],
                2 => keccak2(&hashes[0], &hashes[1]),
                _ => {
                    let mut cnt = 1usize;
                    loop {
                        cnt <<= 1;
                        if cnt > count {
                            break;
                        }
                    }
                    cnt >>= 1;
                    let mut tmp = vec![[0u8; 32]; cnt];
                    let k = cnt * 2 - count;
                    tmp[..k].copy_from_slice(&hashes[..k]);
                    let (mut i, mut j) = (k, k);
                    while j < cnt {
                        tmp[j] = keccak2(&hashes[i], &hashes[i + 1]);
                        i += 2;
                        j += 1;
                    }
                    while cnt > 2 {
                        cnt >>= 1;
                        let (mut i, mut j) = (0, 0);
                        while j < cnt {
                            tmp[j] = keccak2(&tmp[i], &tmp[i + 1]);
                            i += 2;
                            j += 1;
                        }
                    }
                    keccak2(&tmp[0], &tmp[1])
                },
            }
        }

        /// `merkle_hash_with_proof` by index, `src/merkle.cpp:142-222` (what `BlockTemplate::get_aux_proof`, `src/block_template.cpp:1349-1407`,
        /// answers P2Pool's submit with): the proof, the path and the root.
        pub fn merkle_hash_with_proof(hashes: &[H], index: usize) -> (Vec<H>, u32, H) {
            let count = hashes.len();
            assert!(index < count);
            let mut proof = Vec::new();
            let mut path = 0u32;
            match count {
                1 => (proof, path, hashes[0]),
                2 => {
                    proof.push(hashes[index ^ 1]);
                    path = index as u32;
                    (proof, path, keccak2(&hashes[0], &hashes[1]))
                },
                _ => {
                    let mut h2 = hashes[index];
                    let mut cnt = 1usize;
                    loop {
                        cnt <<= 1;
                        if cnt > count {
                            break;
                        }
                    }
                    cnt >>= 1;
                    let mut tmp = vec![[0u8; 32]; cnt];
                    let k = cnt * 2 - count;
                    tmp[..k].copy_from_slice(&hashes[..k]);
                    let (mut i, mut j) = (k, k);
                    while j < cnt {
                        tmp[j] = keccak2(&hashes[i], &hashes[i + 1]);
                        if hashes[i] == h2 {
                            proof.push(hashes[i + 1]);
                            h2 = tmp[j];
                        } else if hashes[i + 1] == h2 {
                            proof.push(hashes[i]);
                            h2 = tmp[j];
                            path = 1;
                        }
                        i += 2;
                        j += 1;
                    }
                    while cnt >= 2 {
                        cnt >>= 1;
                        let (mut i, mut j) = (0, 0);
                        while j < cnt {
                            let t = keccak2(&tmp[i], &tmp[i + 1]);
                            if tmp[i] == h2 {
                                proof.push(tmp[i + 1]);
                                h2 = t;
                                path <<= 1;
                            } else if tmp[i + 1] == h2 {
                                proof.push(tmp[i]);
                                h2 = t;
                                path = (path << 1) | 1;
                            }
                            tmp[j] = t;
                            i += 2;
                            j += 1;
                        }
                    }
                    (proof, path, tmp[0])
                },
            }
        }

        /// `verify_merkle_proof(hash, proof, path, root)`, `src/merkle.cpp:376-394`: bit `depth - d - 1` of the path at level `d`.
        pub fn verify_merkle_proof(mut h: H, proof: &[H], path: u32, root: &H) -> bool {
            let depth = proof.len();
            for (d, p) in proof.iter().enumerate() {
                h = if (path >> (depth - d - 1)) & 1 == 1 { keccak2(p, &h) } else { keccak2(&h, p) };
            }
            &h == root
        }
    }

    const NET: Network = Network::LocalNet;
    /// The stand-in's target in the end-to-end tests: a few light-mode hashes a block.
    const E2E_DIFFICULTY: u64 = 16;

    fn seed_bytes() -> [u8; 32] {
        hex32(CANNED_SEED).expect("the canned seed is 32 bytes")
    }

    /// LocalNet's rules with the RandomX target fixed at `difficulty` (`min == max`, so the retarget cannot move it), as `miner_solve`'s tests do.
    fn rules_at(difficulty: u64) -> BaseNodeConsensusManager {
        let constants = ConsensusConstantsBuilder::new(NET)
            .clear_proof_of_work()
            .add_proof_of_work(PowAlgorithm::RandomXM, PowAlgorithmConstants {
                min_difficulty: Difficulty::from_u64(difficulty).unwrap(),
                max_difficulty: Difficulty::from_u64(difficulty).unwrap(),
                target_time: 60,
            })
            .build();
        BaseNodeConsensusManager::builder(NET).add_consensus_constants(constants).build().unwrap()
    }

    /// A real node (the chain-model host on LMDB, the real engine, its real apply and RandomX check) behind the port, with keys for heights 1 to 20.
    struct NodeRig {
        service: Arc<Service>,
        source: Arc<NodeSource>,
        _dir: tempfile::TempDir,
    }

    fn node_rig(difficulty: u64) -> NodeRig {
        let rules = rules_at(difficulty);
        let dir = tempfile::tempdir().unwrap();
        let chain = dir.path().join("chain");
        std::fs::create_dir_all(&chain).unwrap();
        let host = ChainModelHost::start(NET, rules.clone(), &chain, LMDBConfig::default(), RandomXFactory::default()).unwrap();
        ChainModelDriver::apply_genesis(&host).unwrap();
        let handle = ChainModelHandle::default();
        handle.set(Arc::new(host));
        let source = Arc::new(NodeSource { network: NET, chain_model: handle, rules });
        let keys = KeyFile::parse(&key_text(1, 20)).unwrap();
        let used = UsedKeys::load(&dir.path().join(USED_KEYS_FILE), &keys).unwrap();
        // a clock that moves one second at every read, so the port's and the submit's buckets refill between the calls of a test
        let base = Instant::now();
        let ticks = Arc::new(AtomicU64::new(0));
        let clock: Clock = Arc::new(move || base + Duration::from_secs(ticks.fetch_add(1, Ordering::SeqCst)));
        let service = Arc::new(Service::new(source.clone(), keys, used, LabelPolicy::default(), clock));
        NodeRig { service, source, _dir: dir }
    }

    /// What the stand-in holds after P2Pool's first two calls.
    struct Job {
        chain_id: [u8; 32],
        aux_blob: String,
        aux_hash: [u8; 32],
        diff: u64,
        height: u64,
    }

    /// The stand-in's calls 1 and 2: `merge_mining_get_chain_id`, then `merge_mining_get_aux_block` with its label.
    async fn job_of(service: &Service) -> Job {
        let c = service.handle(br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}"#).await;
        let chain_id = hex32(c["result"]["chain_id"].as_str().unwrap_or_else(|| panic!("no chain id: {c}"))).unwrap();
        let v = service.handle(&aux_req("pool-1", ZERO)).await;
        let r = &v["result"];
        Job {
            chain_id,
            aux_blob: r["aux_blob"].as_str().unwrap_or_else(|| panic!("no template: {v}")).to_string(),
            aux_hash: hex32(r["aux_hash"].as_str().unwrap()).unwrap(),
            diff: r["aux_diff"].as_u64().unwrap(),
            height: r["aux_height"].as_u64().unwrap(),
        }
    }

    /// The stand-in's call 3, in P2Pool's own field order (`src/merge_mining_client_json_rpc.cpp:361-375`).
    fn submit_body(job: &Job, blob: &str, proof: &[[u8; 32]], path: u32) -> Vec<u8> {
        let proof: Vec<String> = proof.iter().map(hex::encode).collect();
        json!({"jsonrpc": "2.0", "id": "0", "method": "merge_mining_submit_solution", "params": {
            "aux_blob": job.aux_blob, "aux_hash": hex::encode(job.aux_hash), "blob": blob, "merkle_proof": proof, "path": path, "seed_hash": CANNED_SEED}})
        .to_string()
        .into_bytes()
    }

    /// The stand-in's Monero block as hex: the canned template (the bytes the node's own test helper uses) with `tag` appended to the coinbase's
    /// `tx_extra` (where P2Pool writes it, after the extra nonce: `src/block_template.cpp:969-980`), `mutate` applied, and, when a solver is given, its
    /// Monero nonce ground by Story 19.11's solver until the hash meets the target.
    fn stand_in_blob(tag: &[u8], mutate: impl FnOnce(&mut monero::Block), solve: Option<(&mut Solver, u64, [u8; 32])>) -> String {
        let mut block = monero_rx::deserialize_monero_block_from_hex(CANNED_TEMPLATE).unwrap();
        block.miner_tx.prefix.extra.0.extend_from_slice(tag);
        mutate(&mut block);
        if let Some((solver, diff, leaf)) = solve {
            let mut data = monero_rx::construct_monero_data(
                block.clone(),
                FixedByteArray::from_hex(CANNED_SEED).unwrap(),
                AuxChainHashes::try_from(vec![monero::Hash::from_slice(&leaf)]).unwrap(),
                FixedHash::from(leaf),
                CoinbasePrefixMode::Derived,
            )
            .unwrap();
            let s = solver.solve(&mut data, diff, 0).expect("a nonce that meets the target");
            block.header.nonce = s.nonce;
        }
        hex::encode(monero::consensus::serialize(&block))
    }

    /// A one-chain tag (P2Pool's layout) committing to `leaf`.
    fn one_chain_tag(leaf: &[u8; 32]) -> Vec<u8> {
        p2pool::tag(1, 0, &p2pool::merkle_hash(&[*leaf]))
    }

    /// One call, on a task of its own: a panic in the call fails the test BY NAME instead of passing as a refusal.
    async fn call(service: &Arc<Service>, body: Vec<u8>) -> Value {
        let s = service.clone();
        tokio::spawn(async move { s.handle(&body).await }).await.expect("the call panicked")
    }

    fn message(v: &Value) -> String {
        v["error"]["message"].as_str().unwrap_or_default().to_string()
    }

    /// AGC's reading of P2Pool's proof: the root and the leaf position `calculate_root_with_pos` derives with the depth
    /// binding (always on since Story 19.9; every AGC network ran it), after [`convert_aux_proof`] and the proof's
    /// own Borsh decoder.
    fn agc_root_of(proof: &[[u8; 32]], path: u32, leaf: &[u8; 32], chains: u8) -> Result<([u8; 32], u32), String> {
        let mut data = monero_rx::construct_monero_data(
            monero_rx::deserialize_monero_block_from_hex(CANNED_TEMPLATE).unwrap(),
            FixedByteArray::from_hex(CANNED_SEED).unwrap(),
            AuxChainHashes::try_from(vec![monero::Hash::from_slice(leaf)]).unwrap(),
            FixedHash::from(*leaf),
            CoinbasePrefixMode::Derived,
        )
        .unwrap();
        data.aux_chain_merkle_proof = borsh::from_slice(convert_aux_proof(proof, path)?.as_bytes()).map_err(|e| e.to_string())?;
        data.aux_chain_merkle_proof
            .calculate_root_with_pos(&monero::Hash::from_slice(leaf), chains)
            .map(|(root, pos)| (root.to_bytes(), pos))
            .map_err(|e| e.to_string())
    }

    fn leaf(i: usize) -> [u8; 32] {
        p2pool::keccak(format!("leaf {i}").as_bytes())
    }

    // ---- T1: the conversion and its bit order ----

    /// T1 test 1. Lets through: a conversion that changes P2Pool's path, so a solution for any slot but the first is refused (or, worse, one for another
    /// slot accepted). For every tree of 1 to 8 leaves and every leaf: P2Pool's proof verifies under P2Pool's `verify_merkle_proof`, and AGC reads the same
    /// root and the same position from it, the path carried as it is.
    #[test]
    fn story_19_15_the_aux_proof_bit_order_is_p2pools_and_agcs_alike() {
        for count in 1..=8usize {
            let leaves: Vec<[u8; 32]> = (0..count).map(leaf).collect();
            let root = p2pool::merkle_hash(&leaves);
            for index in 0..count {
                let (proof, path, root2) = p2pool::merkle_hash_with_proof(&leaves, index);
                assert_eq!(root2, root, "P2Pool's two root functions agree ({count} leaves)");
                assert!(p2pool::verify_merkle_proof(leaves[index], &proof, path, &root), "P2Pool verifies its own proof ({count}, {index})");
                assert_eq!(
                    agc_root_of(&proof, path, &leaves[index], count as u8),
                    Ok((root, index as u32)),
                    "AGC reads P2Pool's proof of leaf {index} of {count} (path {path:#b}) to the same root and position"
                );
            }
        }
        // the three-leaf tree the spec names: P2Pool's paths are 0, 1 and 3
        let leaves: Vec<[u8; 32]> = (0..3).map(leaf).collect();
        let paths: Vec<u32> = (0..3).map(|i| p2pool::merkle_hash_with_proof(&leaves, i).1).collect();
        assert_eq!(paths, vec![0, 1, 3]);
    }

    /// The low `depth` bits of `path`, reversed: the conversion a different bit order would have needed.
    fn reverse_low(path: u32, depth: usize) -> u32 {
        (0..depth).filter(|b| (path >> b) & 1 == 1).fold(0, |r, b| r | (1 << (depth - 1 - b)))
    }

    /// T1 test 2 (mutant m3). Lets through: a conversion that reverses the path. The orders were settled from both sides, not assumed: with the reversal
    /// switched on, AGC's reading FAILS for exactly the leaves whose path is not a palindrome; in the three-leaf tree that is leaf 1 (path 1 becomes 2).
    #[test]
    fn story_19_15_a_reversed_path_fails_for_the_leaves_where_the_orders_differ() {
        for count in [3usize, 5, 8] {
            let leaves: Vec<[u8; 32]> = (0..count).map(leaf).collect();
            let root = p2pool::merkle_hash(&leaves);
            let mut differ = Vec::new();
            for index in 0..count {
                let (proof, path, _) = p2pool::merkle_hash_with_proof(&leaves, index);
                let reversed = reverse_low(path, proof.len());
                let read = agc_root_of(&proof, reversed, &leaves[index], count as u8);
                if reversed == path {
                    assert_eq!(read, Ok((root, index as u32)), "a palindrome path reads the same either way");
                } else {
                    assert_ne!(read, Ok((root, index as u32)), "leaf {index} of {count}: the reversed path {reversed:#b} must not read as {path:#b}");
                    differ.push(index);
                }
            }
            assert!(!differ.is_empty(), "{count} leaves: some path must tell the orders apart");
            if count == 3 {
                assert_eq!(differ, vec![1], "in the three-leaf tree only leaf 1 tells the orders apart");
            }
        }
    }

    /// T1 test 3. Lets through: a proof longer than AGC's decoder takes slipping through as something else, or a path above 31 bits mangled.
    #[test]
    fn story_19_15_the_conversion_is_the_proofs_own_borsh_layout_and_its_bound() {
        let branch = [[7u8; 32]; MAX_AUX_PROOF_LEN + 1];
        assert!(convert_aux_proof(&branch, 0).is_err(), "32 hashes");
        // review patch 5: a path bit at or above the proof's length is refused (31 hashes: bit 31 is above), a legal 31-bit path is carried
        assert!(convert_aux_proof(&branch[..MAX_AUX_PROOF_LEN], u32::MAX).is_err(), "bit 31 with 31 hashes");
        assert!(convert_aux_proof(&[], 2).is_err() && convert_aux_proof(&branch[..1], 4).is_err() && convert_aux_proof(&branch[..1], 2).is_err());
        assert!(convert_aux_proof(&[], 0).is_ok() && convert_aux_proof(&branch[..1], 1).is_ok());
        let legal = u32::MAX >> 1;
        let ok = convert_aux_proof(&branch[..MAX_AUX_PROOF_LEN], legal).unwrap();
        let mut data = monero_rx::construct_monero_data(
            monero_rx::deserialize_monero_block_from_hex(CANNED_TEMPLATE).unwrap(),
            FixedByteArray::from_hex(CANNED_SEED).unwrap(),
            AuxChainHashes::try_from(vec![monero::Hash::from_slice(&[1; 32])]).unwrap(),
            FixedHash::from([1u8; 32]),
            CoinbasePrefixMode::Derived,
        )
        .unwrap();
        data.aux_chain_merkle_proof = borsh::from_slice(ok.as_bytes()).unwrap();
        assert_eq!((data.aux_chain_merkle_proof.branch().len(), data.aux_chain_merkle_proof.path()), (MAX_AUX_PROOF_LEN, legal));
        assert!(data.aux_chain_merkle_proof.branch().iter().all(|h| h.to_bytes() == [7u8; 32]));
        // the same layout at 32 hashes is refused by the proof's own decoder: the bound is the decoder's, not only this module's
        let mut long = Vec::new();
        write_varint(32, &mut long);
        for h in &branch {
            long.extend_from_slice(h);
        }
        write_varint(0, &mut long);
        let decoded: Result<(), _> = borsh::from_slice(&long).map(|p| data.aux_chain_merkle_proof = p);
        assert!(decoded.is_err(), "MerkleProof's BorshDeserialize refuses a branch of 32");
        // the varints are integer_encoding's LEB128
        let mut v = Vec::new();
        write_varint(300, &mut v);
        assert_eq!(v, vec![0xac, 0x02]);
        let mut p = Vec::new();
        p2pool::write_varint(300, &mut p);
        assert_eq!(p, v, "P2Pool's writeVarint is the same encoding");
    }

    // ---- T2: the call ----

    /// A fake-chain rig holding one template (height 101 on tip 100) and the stand-in's one-chain solution for it.
    async fn fake_job() -> (Rig, Job, String) {
        let r = rig();
        let job = job_of(&r.service).await;
        let blob = stand_in_blob(&one_chain_tag(&job.aux_hash), |_| {}, None);
        (r, job, blob)
    }

    /// T2 test 4 (mutants m1, m7). Lets through: a solution applied with another seed than P2Pool's or another proof than P2Pool's, or a template kept
    /// after its block was accepted.
    #[tokio::test]
    async fn story_19_15_a_solution_is_applied_and_the_template_is_dropped_and_remembered() {
        let (r, job, _) = fake_job().await;
        // a three-leaf proof, to see that the proof and the path are carried as P2Pool sent them
        let proof = [[0xA1u8; 32], [0xB2u8; 32]];
        let blob = stand_in_blob(&p2pool::tag(3, 0, &[0x33; 32]), |_| {}, None);
        let v = call(&r.service, submit_body(&job, &blob, &proof, 1)).await;
        assert_eq!(v["result"], json!({"status": "accepted"}), "{v}");
        let pow = r.fake.submitted();
        assert_eq!(pow.len(), 1);
        let data = MoneroPowData::deserialize_with_mode(&mut pow[0].as_slice(), CoinbasePrefixMode::Derived).expect("the pow data decodes");
        assert_eq!(data.randomx_key(), &seed_bytes(), "the seed is P2Pool's seed_hash (m7)");
        assert_eq!(data.aux_chain_merkle_proof.path(), 1);
        assert_eq!(data.aux_chain_merkle_proof.branch().iter().map(|h| h.to_bytes()).collect::<Vec<_>>(), proof.to_vec());
        assert!(r.service.held_by_hash(&job.aux_hash).is_none(), "the template is dropped (m1)");
        assert!(r.service.was_accepted(&job.aux_hash));
        assert_eq!(r.fake.tip.lock().unwrap().0, job.height, "the block became the tip");
        // the reply is the one P2Pool reads: result.status, a string
        assert!(v.get("error").is_none());
    }

    /// T2 test 5. Lets through: a solution for a template the node never served, or one held past its time, reaching the node.
    #[tokio::test]
    async fn story_19_15_an_unknown_or_expired_aux_hash_is_refused_by_name() {
        let (r, job, blob) = fake_job().await;
        let other = Job { chain_id: job.chain_id, aux_blob: hex::encode([0x5au8; 72]), aux_hash: [0x5a; 32], diff: job.diff, height: job.height };
        let v = call(&r.service, submit_body(&other, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(UNKNOWN_TEMPLATE), "{v}");
        assert!(message(&v).contains("no template with this aux_hash is held"), "{v}");
        r.clock.advance((TEMPLATE_CACHE_SECS + 1) * 1_000);
        let v = call(&r.service, submit_body(&job, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(UNKNOWN_TEMPLATE), "an expired template: {v}");
        assert!(r.fake.submitted().is_empty(), "nothing reached the node");
    }

    /// T2 test 6 (mutant m4). Lets through: a solution submitted with the blob of another template.
    #[tokio::test]
    async fn story_19_15_an_aux_blob_of_another_template_is_refused() {
        let (r, first, blob) = fake_job().await;
        r.fake.set_tip(101);
        r.clock.advance(1_000);
        let second = job_of(&r.service).await;
        assert_ne!(first.aux_hash, second.aux_hash);
        let mixed = Job { aux_blob: first.aux_blob.clone(), ..second };
        let v = call(&r.service, submit_body(&mixed, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "{v}");
        assert!(message(&v).contains("aux_blob does not belong to this aux_hash"), "{v}");
        assert!(r.fake.submitted().is_empty());
        assert!(r.service.held_by_hash(&mixed.aux_hash).is_some(), "a refusal keeps the template");
    }

    /// T2 test 7 (mutant m2). Lets through: a solution for a template whose parent is no longer the tip reaching the node, or refused without saying why.
    #[tokio::test]
    async fn story_19_15_a_template_on_a_moved_tip_is_refused_as_stale_by_name() {
        let (r, job, blob) = fake_job().await;
        r.fake.set_tip(101);
        let v = call(&r.service, submit_body(&job, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(STALE_TEMPLATE), "{v}");
        let m = message(&v);
        assert!(m.contains(&hex::encode(tip_hash(100))) && m.contains(&hex::encode(tip_hash(101))), "names both blocks: {m}");
        assert!(r.fake.submitted().is_empty(), "a stale solution never reaches the node");
        assert!(r.service.held_by_hash(&job.aux_hash).is_some(), "kept for its time");
    }

    /// T2 test 8 (mutant m1). Lets through: a replayed solution reaching the node again, or forgotten while it should be remembered.
    #[tokio::test]
    async fn story_19_15_a_replay_of_an_accepted_solution_is_refused_as_already_accepted() {
        let (r, job, blob) = fake_job().await;
        let body = submit_body(&job, &blob, &[], 0);
        assert_eq!(call(&r.service, body.clone()).await["result"]["status"], json!("accepted"));
        let v = call(&r.service, body).await;
        assert_eq!(code(&v), Some(UNKNOWN_TEMPLATE), "{v}");
        assert!(message(&v).contains("already accepted"), "{v}");
        assert_eq!(r.fake.submitted().len(), 1, "the replay never reached the node");
        // the newest ACCEPTED_REMEMBERED are remembered and the oldest is forgotten
        let mut hashes = vec![job.aux_hash];
        for _ in 0..ACCEPTED_REMEMBERED {
            r.clock.advance(1_000);
            let j = job_of(&r.service).await;
            let b = stand_in_blob(&one_chain_tag(&j.aux_hash), |_| {}, None);
            assert_eq!(call(&r.service, submit_body(&j, &b, &[], 0)).await["result"]["status"], json!("accepted"));
            hashes.push(j.aux_hash);
        }
        assert!(!r.service.was_accepted(&hashes[0]), "the oldest of {} is forgotten", ACCEPTED_REMEMBERED + 1);
        assert!(hashes[1..].iter().all(|h| r.service.was_accepted(h)));
    }

    /// T2 test 9 (mutant m5). Lets through: two applies at once (an unbounded RandomX build per call for anyone who holds a template), or a flood of
    /// solutions faster than the node can judge them.
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_one_submit_in_flight_and_two_a_second() {
        let (r, job, blob) = fake_job().await;
        let gate = Arc::new(Semaphore::new(0));
        *r.fake.gate.lock().unwrap() = Some(gate.clone());
        let body = submit_body(&job, &blob, &[], 0);
        let first = {
            let s = r.service.clone();
            let b = body.clone();
            tokio::spawn(async move { s.handle(&b).await })
        };
        // the first is inside the node's apply
        for _ in 0..1_000 {
            if !r.fake.submitted().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        assert_eq!(r.fake.submitted().len(), 1, "the first submit reached the node");
        // the same solution at once: refused, never queued
        let v = call(&r.service, body.clone()).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert!(message(&v).contains("SUBMIT_IN_FLIGHT"), "{v}");
        gate.add_permits(1);
        let v = first.await.expect("no panic");
        assert_eq!(v["result"]["status"], json!("accepted"), "one wins: {v}");
        assert_eq!(r.fake.submitted().len(), 1, "and only one reached the node");
        // the rate: SUBMIT_RATE a second, then -32001 until it refills
        let clock = Planted::new();
        let b = Budget::for_submit(clock.now());
        for i in 0..SUBMIT_RATE {
            drop(b.admit(clock.now()).unwrap_or_else(|e| panic!("submit {i}: {e:?}")));
        }
        assert_eq!(b.admit(clock.now()).unwrap_err().code, OVER_BUDGET, "the third in a second");
        clock.advance(500);
        assert!(b.admit(clock.now()).is_ok(), "half a second refills one");
        assert_eq!(SUBMIT_IN_FLIGHT, 1);
    }

    /// Review patch 3. Lets through: junk submits (malformed fields, an unknown template, a stale one) spending the submit's rate, so a flood of them
    /// starves P2Pool's real solution.
    #[tokio::test]
    async fn story_19_15_a_junk_submit_spends_no_rate_token() {
        let (r, job, blob) = fake_job().await;
        let unknown = Job { chain_id: job.chain_id, aux_blob: hex::encode([0x5au8; 72]), aux_hash: [0x5a; 32], diff: job.diff, height: job.height };
        for _ in 0..(SUBMIT_RATE * 5) {
            assert_eq!(code(&call(&r.service, submit_body(&unknown, &blob, &[], 0)).await), Some(UNKNOWN_TEMPLATE));
            assert_eq!(code(&call(&r.service, br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_submit_solution","params":{}}"#.to_vec()).await), Some(INVALID_PARAMS));
        }
        // the clock has not moved: the real solution still has its token
        assert_eq!(call(&r.service, submit_body(&job, &blob, &[], 0)).await["result"]["status"], json!("accepted"));
        assert_eq!(r.service.counters.submit_unknown.load(Ordering::SeqCst), SUBMIT_RATE * 5);
        assert_eq!(r.service.counters.submit_accepted.load(Ordering::SeqCst), 1);
    }

    /// Review patch 1. Lets through: a reply that times out freeing the in-flight bound while the node's apply goes on (two applies at once), or an apply
    /// that succeeds after the timeout leaving its template held and its replay unrecognised.
    #[tokio::test(start_paused = true)]
    async fn story_19_15_a_timed_out_apply_keeps_the_in_flight_bound_and_finishes_its_bookkeeping() {
        let (r, job, blob) = fake_job().await;
        let gate = Arc::new(Semaphore::new(0));
        *r.fake.gate.lock().unwrap() = Some(gate.clone());
        let body = submit_body(&job, &blob, &[], 0);
        // the runtime's paused clock moves past SUBMIT_TIMEOUT_SECS while the apply waits on the gate
        let v = call(&r.service, body.clone()).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert!(message(&v).contains("SUBMIT_TIMEOUT_SECS"), "{v}");
        assert_eq!(r.service.counters.submit_timed_out.load(Ordering::SeqCst), 1);
        assert!(r.service.held_by_hash(&job.aux_hash).is_some(), "the template is held while the apply goes on");
        assert!(!r.service.was_accepted(&job.aux_hash));
        // a second submit meanwhile: refused by the in-flight bound, never a second apply
        r.clock.advance(1_000);
        let v = call(&r.service, body.clone()).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert!(message(&v).contains("SUBMIT_IN_FLIGHT"), "{v}");
        assert_eq!(r.fake.submitted().len(), 1, "one apply");
        // the apply ends: the template is dropped and remembered as accepted
        gate.add_permits(1);
        for _ in 0..1_000 {
            if r.service.was_accepted(&job.aux_hash) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert!(r.service.was_accepted(&job.aux_hash), "the late apply's bookkeeping ran");
        assert!(r.service.held_by_hash(&job.aux_hash).is_none());
        // and the bound is free again
        assert!(r.service.submit_budget.in_flight().is_ok());
    }

    /// Review patch 2. Lets through: a busy node (its blocking-call slots full, not ready, an internal fault) answered as a refusal of the block.
    #[tokio::test]
    async fn story_19_15_a_busy_node_is_32000_not_a_refusal() {
        let (r, job, blob) = fake_job().await;
        *r.fake.refuse.lock().unwrap() = Some(SubmitFailure::Busy("the node is busy: MAX_CONCURRENT_BLOCKING_CALLS".into()));
        let v = call(&r.service, submit_body(&job, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(CANNOT_SERVE), "{v}");
        assert!(message(&v).contains("retry shortly") && message(&v).contains("MAX_CONCURRENT_BLOCKING_CALLS"), "{v}");
        assert!(r.service.held_by_hash(&job.aux_hash).is_some());
        assert_eq!(r.service.counters.submit_refused.load(Ordering::SeqCst), 0);
    }

    /// Follow-up review. Lets through: the service never charging [`SUBMIT_RATE`] (the call's own token after the cheap checks, or a large body's token
    /// before its parse): the rate test above runs on a `Budget` of its own, so neither charge would turn it red.
    #[tokio::test]
    async fn story_19_15_the_service_charges_submit_rate_to_good_and_large_submits() {
        let (r, job, blob) = fake_job().await;
        // the node refuses, so the tip stays and the template stays held: the same solution can be sent again
        *r.fake.refuse.lock().unwrap() = Some(SubmitFailure::Refused("the achieved difficulty is below the target".into()));
        let body = submit_body(&job, &blob, &[], 0);
        let parsed = || r.service.counters.parsed.load(Ordering::SeqCst);
        // the call's own token: SUBMIT_RATE solutions reach the node in one instant, the next is refused before the node
        for i in 0..SUBMIT_RATE {
            let v = call(&r.service, body.clone()).await;
            assert_eq!(code(&v), Some(NODE_REFUSED), "submit {i}: {v}");
        }
        let v = call(&r.service, body.clone()).await;
        assert_eq!(code(&v), Some(OVER_BUDGET), "the third in one instant: {v}");
        assert!(message(&v).contains("SUBMIT_RATE"), "{v}");
        assert_eq!(r.fake.submitted().len(), SUBMIT_RATE as usize, "the third never reached the node");
        // a body over MERGE_MINING_RPC_MAX_BODY pays its token before the parse: the third is refused unparsed
        r.clock.advance(1_000);
        let mut large = body.clone();
        let len = large.len().max(MERGE_MINING_RPC_MAX_BODY + 1);
        large.resize(len, b' ');
        for i in 0..SUBMIT_RATE {
            let v = call(&r.service, large.clone()).await;
            assert_eq!(code(&v), Some(NODE_REFUSED), "large submit {i}: {v}");
        }
        let before = parsed();
        let v = call(&r.service, large).await;
        assert_eq!(code(&v), Some(OVER_BUDGET), "the third large body in one instant: {v}");
        assert!(message(&v).contains("SUBMIT_RATE"), "{v}");
        assert_eq!(parsed(), before, "the third large body reached the parser");
        assert_eq!(r.fake.submitted().len(), 2 * SUBMIT_RATE as usize);
    }

    /// Follow-up review. Lets through: a node that is busy, not ready or failing inside answered as a refusal of the block (the busy test above plants
    /// [`SubmitFailure::Busy`] in the fake, so [`NodeSource`]'s mapping of the gRPC status never runs there).
    #[test]
    fn story_19_15_a_submit_status_is_busy_or_refused_by_its_code() {
        use tonic::{Code, Status};
        for c in [Code::ResourceExhausted, Code::Unavailable, Code::Internal] {
            assert_eq!(submit_failure_of(&Status::new(c, "why")), SubmitFailure::Busy("why".into()), "{c:?}");
        }
        for c in [Code::InvalidArgument, Code::FailedPrecondition, Code::AlreadyExists, Code::Unknown] {
            assert_eq!(submit_failure_of(&Status::new(c, "why")), SubmitFailure::Refused("why".into()), "{c:?}");
        }
    }

    /// Review patch 6. Lets through: a refusal caused by the tip moving during the apply reported as the node's verdict on the solution.
    #[tokio::test]
    async fn story_19_15_a_refusal_after_the_tip_moved_is_stale() {
        let (r, job, blob) = fake_job().await;
        *r.fake.refuse.lock().unwrap() = Some(SubmitFailure::Refused("a block at height 101 cannot follow the tip at 101".into()));
        let gate = Arc::new(Semaphore::new(0));
        *r.fake.gate.lock().unwrap() = Some(gate.clone());
        let task = {
            let s = r.service.clone();
            let b = submit_body(&job, &blob, &[], 0);
            tokio::spawn(async move { s.handle(&b).await })
        };
        for _ in 0..1_000 {
            if !r.fake.submitted().is_empty() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        r.fake.set_tip(101);
        gate.add_permits(1);
        let v = task.await.expect("no panic");
        assert_eq!(code(&v), Some(STALE_TEMPLATE), "{v}");
        assert_eq!(r.service.counters.submit_refused.load(Ordering::SeqCst), 0);
    }

    /// T2 test 10. Lets through: a submit too large to carry a real template, or the first two calls given the submit's larger cap.
    #[tokio::test]
    async fn story_19_15_the_submit_body_may_be_600000_bytes_and_the_others_stay_8192() {
        let (r, job, _) = fake_job().await;
        let parsed = || r.service.counters.parsed.load(Ordering::SeqCst);
        let before = parsed();
        // another method over 8,192: refused before the parser
        let mut big = br#"{"jsonrpc":"2.0","id":"0","method":"merge_mining_get_chain_id"}"#.to_vec();
        big.resize(MERGE_MINING_RPC_MAX_BODY + 1, b' ');
        assert_eq!(code(&r.service.handle(&big).await), Some(INVALID_REQUEST));
        assert_eq!(parsed(), before, "parsed");
        // ... and one that names the submit only inside a string: parsed, then refused because its method is another
        let sneaky = json!({"jsonrpc": "2.0", "id": "0", "method": "merge_mining_get_chain_id", "x": "merge_mining_submit_solution", "pad": " ".repeat(9_000)}).to_string();
        assert!(sneaky.len() > MERGE_MINING_RPC_MAX_BODY && names_submit(sneaky.as_bytes()));
        let v = r.service.handle(sneaky.as_bytes()).await;
        assert_eq!(code(&v), Some(INVALID_REQUEST), "{v}");
        assert!(v.get("result").is_none());
        // a submit with a blob of MAX_SUBMIT_BLOB_BYTES (about 525 kB of JSON) is read and judged by the call (here: not a Monero block)
        let blob = "00".repeat(MAX_SUBMIT_BLOB_BYTES);
        let body = submit_body(&job, &blob, &[[1; 32]; MAX_AUX_PROOF_LEN], 0);
        assert!(body.len() > MERGE_MINING_RPC_MAX_BODY && body.len() <= MERGE_MINING_RPC_MAX_SUBMIT_BODY, "{}", body.len());
        let v = call(&r.service, body).await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "{v}");
        assert!(message(&v).contains("not a Monero block"), "{v}");
        // a blob one byte over is refused by length
        r.clock.advance(1_000);
        let v = call(&r.service, submit_body(&job, &"00".repeat(MAX_SUBMIT_BLOB_BYTES + 1), &[], 0)).await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "{v}");
        assert!(message(&v).contains("MAX_SUBMIT_BLOB_BYTES"), "{v}");
        // a body over the submit's cap is refused before the parser
        let before = parsed();
        let mut huge = submit_body(&job, "", &[], 0);
        huge.resize(MERGE_MINING_RPC_MAX_SUBMIT_BODY + 1, b' ');
        assert_eq!(code(&r.service.handle(&huge).await), Some(INVALID_REQUEST));
        assert_eq!(parsed(), before);
        assert!(r.fake.submitted().is_empty());
        assert_eq!(MAX_SUBMIT_BLOB_BYTES / 32, 8_192, "the blob cap holds at most 8,192 transaction hashes, far under the u16 count");
    }

    /// Lets through: a node refusal answered as success, as another code, or without the node's reason; or a refusal that drops the template.
    #[tokio::test]
    async fn story_19_15_a_node_refusal_is_32004_with_its_class_and_the_nodes_reason() {
        let (r, job, blob) = fake_job().await;
        let reason = "header: Error in merge mine data:Validation error: Expected merge mining tag was not found in Monero coinbase transaction";
        *r.fake.refuse.lock().unwrap() = Some(SubmitFailure::Refused(reason.into()));
        let v = call(&r.service, submit_body(&job, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(NODE_REFUSED), "{v}");
        assert!(message(&v).contains("(ValidationError)") && message(&v).contains(reason), "{v}");
        assert!(r.service.held_by_hash(&job.aux_hash).is_some() && !r.service.was_accepted(&job.aux_hash));
        assert_eq!(r.fake.tip.lock().unwrap().0, 100, "the tip did not move");
        // a proof of work that cannot be put into the template is the caller's, not the node's
        r.clock.advance(1_000);
        *r.fake.refuse.lock().unwrap() = Some(SubmitFailure::Assemble("the pow data is over 65,535 bytes".into()));
        let v = call(&r.service, submit_body(&job, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "{v}");
    }

    // ---- T5: the adversarial table of the call ----

    /// T5. Lets through: a malformed submit that builds, submits, panics, drops the template or is answered with anything but -32602 naming its field.
    #[tokio::test]
    async fn story_19_15_every_malformed_submit_is_refused_by_name() {
        let (r, job, blob) = fake_job().await;
        let good: Value = serde_json::from_slice(&submit_body(&job, &blob, &[], 0)).unwrap();
        let header_only = hex::encode(monero::consensus::serialize(&monero_rx::deserialize_monero_block_from_hex(CANNED_TEMPLATE).unwrap().header));
        let h = |n: usize| "ab".repeat(n);
        let cases: Vec<(&str, &str, Value, &str)> = vec![
            ("merkle_proof of 33 hashes", "merkle_proof", json!(vec![h(32); 33]), "over 31"),
            ("merkle_proof of 32 hashes", "merkle_proof", json!(vec![h(32); 32]), "over 31"),
            ("a proof hash of 31 bytes", "merkle_proof", json!([h(31)]), "merkle_proof"),
            ("a proof hash of 33 bytes", "merkle_proof", json!([h(33)]), "merkle_proof"),
            ("a proof hash not hex", "merkle_proof", json!(["zz".repeat(32)]), "merkle_proof"),
            ("merkle_proof not an array", "merkle_proof", json!(h(32)), "merkle_proof"),
            ("path above u32", "path", json!(u64::from(u32::MAX) + 1), "path"),
            ("path negative", "path", json!(-1), "path"),
            ("path a float", "path", json!(1.5), "path"),
            ("path a string", "path", json!("1"), "path"),
            ("blob empty", "blob", json!(""), "not a Monero block"),
            ("blob odd-length hex", "blob", json!("abc"), "blob is not hex"),
            ("blob not hex", "blob", json!("zz"), "blob is not hex"),
            ("blob a Monero header with no miner transaction", "blob", json!(header_only), "not a Monero block"),
            ("blob with a trailing byte", "blob", json!(format!("{blob}00")), "not a Monero block"),
            ("blob not a string", "blob", json!(5), "blob"),
            ("seed_hash of 31 bytes", "seed_hash", json!(h(31)), "seed_hash"),
            ("seed_hash of 33 bytes", "seed_hash", json!(h(33)), "seed_hash"),
            ("aux_blob of 71 bytes", "aux_blob", json!(h(71)), "aux_blob"),
            ("aux_blob not hex", "aux_blob", json!("zz".repeat(72)), "aux_blob"),
            ("aux_hash of 31 bytes", "aux_hash", json!(h(31)), "aux_hash"),
            ("aux_hash of 33 bytes", "aux_hash", json!(h(33)), "aux_hash"),
            ("aux_hash not hex", "aux_hash", json!("zz".repeat(32)), "aux_hash"),
            ("seed_hash not hex", "seed_hash", json!("zz".repeat(32)), "seed_hash"),
            ("aux_blob of 73 bytes", "aux_blob", json!(h(73)), "aux_blob"),
            ("aux_blob of odd length", "aux_blob", json!(format!("{}a", h(72))), "aux_blob"),
            ("path 2 with an empty proof", "path", json!(2), "path"),
        ];
        let mut i = 0u64;
        for (what, field, bad, want) in cases {
            let mut body = good.clone();
            body["params"][field] = bad;
            r.clock.advance(1_000); // the submit's rate
            let v = call(&r.service, body.to_string().into_bytes()).await;
            assert_eq!(code(&v), Some(INVALID_PARAMS), "{what}: {v}");
            assert!(message(&v).contains(want), "{what}: {v}");
            i += 1;
        }
        for field in ["aux_blob", "aux_hash", "blob", "merkle_proof", "path", "seed_hash"] {
            let mut body = good.clone();
            body["params"].as_object_mut().unwrap().remove(field);
            r.clock.advance(1_000);
            let v = call(&r.service, body.to_string().into_bytes()).await;
            assert_eq!(code(&v), Some(INVALID_PARAMS), "no {field}: {v}");
            i += 1;
        }
        for params in [json!([1]), json!("x"), Value::Null] {
            let mut body = good.clone();
            body["params"] = params;
            r.clock.advance(1_000);
            assert_eq!(code(&call(&r.service, body.to_string().into_bytes()).await), Some(INVALID_PARAMS));
        }
        // path 4 with a one-hash proof (review patch 5): the bit is above the proof's length
        let mut body = good.clone();
        body["params"]["merkle_proof"] = json!([h(32)]);
        body["params"]["path"] = json!(4);
        r.clock.advance(1_000);
        let v = call(&r.service, body.to_string().into_bytes()).await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "path 4, one hash: {v}");
        assert!(message(&v).contains("at or above the proof's length"), "{v}");
        assert!(i > 30);
        assert!(r.fake.submitted().is_empty(), "no malformed submit reached the node");
        assert!(r.service.held_by_hash(&job.aux_hash).is_some(), "and the template is still held");
        assert_eq!(r.fake.tip.lock().unwrap().0, 100);
        // the good one still works after all of that
        r.clock.advance(1_000);
        assert_eq!(call(&r.service, good.to_string().into_bytes()).await["result"]["status"], json!("accepted"));
    }

    // ---- T3: every refusal monero_rx knows ----

    /// Where a `MergeMineError` variant meets this call.
    #[derive(Debug)]
    enum Reached {
        /// The call itself refuses it: the field P2Pool sends that is corrupted, the code, and the test that shows it.
        Call { field: &'static str, code: i64, test: &'static str },
        /// The node refuses it on apply (`-32004`, the class in the message): the corruption and the test that shows it.
        Node { corrupt: &'static str, test: &'static str },
        /// The call cannot reach it, and why.
        Never(&'static str),
    }

    /// ⭐ The table of T3, written from `monero_rx/error.rs` (15 variants at 4b8f... the build; Story 19.2c added `MoneroVersionRefused`, the 16th) and
    /// `grep -n "MergeMineError::" node/base_layer/core/src/proof_of_work/monero_rx/*.rs`. Exhaustive, NO wildcard arm: a variant added later does not
    /// compile here until it has a row.
    fn row_of(e: &MergeMineError) -> Reached {
        use Reached::{Call, Never, Node};
        match e {
            MergeMineError::SerializedPowDataDoesNotMatch(_) => Never(
                "raised when a header's pow bytes do not re-serialize to themselves; the call encodes the data itself (borsh::to_vec of the value it built), \
                 so the node compares like with like",
            ),
            MergeMineError::SerializeError(_) => Never(
                "raised for a Monero block of more than u16::MAX transactions; MAX_SUBMIT_BLOB_BYTES (262,144) holds at most 8,192 hashes (and by \
                 encoding into a Vec, which cannot fail)",
            ),
            MergeMineError::DeserializeError(_) => Never(
                "raised by insert_aux_chain_mr_and_info_into_block (the node's own tag builder, not called here) and by the node's decode of pow bytes \
                 this call encoded",
            ),
            MergeMineError::HashingError(_) => Never(
                "raised by tree_hash on an empty or impossibly large tree and by the tag builder's length check; a decoded block always has its \
                 coinbase and at most 8,192 hashes here",
            ),
            MergeMineError::RandomXVMFactoryError(_) => Never(
                "the node failing to build a RandomX machine: a fault of the node, not a field P2Pool sends; were it to happen it is answered -32004, \
                 class RandomXVMFactoryError",
            ),
            MergeMineError::ValidationError(_) => {
                Node { corrupt: "the tag: absent, twice, or committing to another chain's root (and step 3: a blob that is not a Monero block, -32602)", test: "story_19_15_refuses_validation_error" }
            },
            MergeMineError::HexError(_) => Call { field: "blob (not hex, odd length)", code: INVALID_PARAMS, test: "story_19_15_refuses_hex_error" },
            MergeMineError::InvalidMerkleRoot => {
                Node { corrupt: "the miner transaction's version (1: the node hashes the coinbase as a version 2 transaction)", test: "story_19_15_refuses_invalid_merkle_root" }
            },
            MergeMineError::CoinbasePrefixTooLarge { .. } => {
                Call { field: "blob (a coinbase with 1,200 outputs)", code: INVALID_PARAMS, test: "story_19_15_refuses_coinbase_prefix_too_large" }
            },
            MergeMineError::NonCanonicalCoinbasePrefix(_) => Never(
                "the call re-encodes the coinbase prefix from the decoded transaction (consensus_encode is canonical), so a non-canonical encoding in the \
                 blob never reaches the node",
            ),
            MergeMineError::UnknownOutputTargetTag(_) => Never(
                "Story 19.9 (D-912): the call decodes the blob with monero-rs, which refuses an output target tag it does \
                 not know (a ValidationError, -32602) before any prefix is encoded, so the node only ever decodes a \
                 prefix whose tags this call wrote",
            ),
            MergeMineError::DifficultyError(_) => Never("little_endian_difficulty fails only on an all-zero RandomX hash"),
            MergeMineError::ZeroAuxChains => Never(
                "raised only by insert_aux_chain_mr_and_info_into_block (the node's own tag builder); a tag declaring zero chains is refused by the \
                 parameter decoder (MerkleTreeParamsError) or the aux-chain check (ValidationError)",
            ),
            MergeMineError::UnsupportedPowVariant(_) => Never("no network schedules RandomXv2, the one variant without a verifier"),
            MergeMineError::MoneroVersionRefused { .. } => Never(
                "Story 19.2c (D-905): no shipped entry names a Monero version for RandomX v2, and the refusal is reachable only where an entry names one",
            ),
            MergeMineError::MerkleTreeParamsError(_) => {
                Node { corrupt: "the tag's parameters (two chains in a non-canonical width)", test: "story_19_15_refuses_merkle_tree_params_error" }
            },
        }
    }

    /// One value of every variant of `MergeMineError`, with the class the call names it by.
    fn samples() -> Vec<MergeMineError> {
        vec![
            MergeMineError::SerializedPowDataDoesNotMatch("x".into()),
            MergeMineError::SerializeError("x".into()),
            MergeMineError::DeserializeError("x".into()),
            MergeMineError::HashingError("x".into()),
            MergeMineError::RandomXVMFactoryError(RandomXVMFactoryError::PoisonedLockError),
            MergeMineError::ValidationError("x".into()),
            MergeMineError::HexError("x".into()),
            MergeMineError::InvalidMerkleRoot,
            MergeMineError::CoinbasePrefixTooLarge { size: 2, max: 1 },
            MergeMineError::NonCanonicalCoinbasePrefix("x".into()),
            MergeMineError::UnknownOutputTargetTag("x".into()),
            MergeMineError::DifficultyError(DifficultyError::DivideByZero),
            MergeMineError::ZeroAuxChains,
            MergeMineError::UnsupportedPowVariant("RandomXv2".into()),
            MergeMineError::MoneroVersionRefused { major_version: 17, first_v2: 17, scheduled: "RandomXv1" },
            MergeMineError::from(MerkleTreeParameters::new(0, 0).unwrap_err()),
        ]
    }

    /// T3 test 11. Lets through: a variant of `MergeMineError` that no row names (a refusal nobody checked this call against).
    #[test]
    fn story_19_15_every_merge_mine_error_variant_has_a_row() {
        let src = include_str!("merge_mining_rpc.rs");
        let samples = samples();
        let classes: BTreeMap<&str, ()> = samples.iter().map(|e| (merge_mine_class(e), ())).collect();
        assert_eq!(classes.len(), 16, "one sample a variant, each its own class");
        let mut reachable = 0;
        for e in &samples {
            match row_of(e) {
                Reached::Call { field, code, test } => {
                    assert!(!field.is_empty() && code == INVALID_PARAMS);
                    assert!(src.contains(&format!("fn {test}(")), "{e:?}: its test `{test}` does not exist");
                    reachable += 1;
                },
                Reached::Node { corrupt, test } => {
                    assert!(!corrupt.is_empty());
                    assert!(src.contains(&format!("fn {test}(")), "{e:?}: its test `{test}` does not exist");
                    reachable += 1;
                },
                Reached::Never(why) => assert!(why.len() > 20, "{e:?}: an unreachable variant says why"),
            }
        }
        assert_eq!(reachable, 5);
        assert_eq!(CoinbasePrefixMode::for_height(&rules_at(1), 1), CoinbasePrefixMode::Derived, "no legacy coinbase on LocalNet");
    }

    /// T3 test 12. Lets through: a node refusal named by the wrong class (the operator reads "ValidationError" for a seed too old, say), or a reworded
    /// error the classifier no longer reads.
    #[test]
    fn story_19_15_the_node_refusal_classifier_names_every_variant() {
        for e in samples() {
            // the shape the node's reason reaches this port in: AgcStateError::Header over ValidationError::MergeMineError
            let reason = format!("header: Error in merge mine data:{e}");
            assert_eq!(node_refusal_class(&reason), merge_mine_class(&e), "{reason}");
        }
        let too_low = PowError::AchievedDifficultyTooLow { target: Difficulty::from_u64(16).unwrap(), achieved: Difficulty::from_u64(2).unwrap() };
        assert_eq!(node_refusal_class(&format!("header: {too_low}")), "AchievedDifficultyTooLow");
        let below = PowError::AchievedDifficultyBelowMin { minimum: Difficulty::from_u64(16).unwrap(), achieved: Difficulty::from_u64(2).unwrap() };
        assert_eq!(node_refusal_class(&format!("header: {below}")), "AchievedDifficultyBelowMin");
        // the real OldSeedHash value, as the node formats it inside AgcStateError::Header
        let old = tari_core::validation::ValidationError::BlockHeaderError(tari_node_components::blocks::BlockHeaderValidationError::OldSeedHash);
        assert_eq!(node_refusal_class(&format!("header: {old}")), "OldSeedHash");
        // AgcStateError::WrongHeight and AgcStateError::SeedNotAdmitted cannot be built here: their path names the state module, which this file may not
        // name (story_19_14_the_module_names_no_block_type_and_no_driver_verb and tari_core's agc_state_is_reachable_from_no_live_path). Their Display
        // texts are typed, and the source is read so a reworded error turns this red.
        let state_src = include_str!("../../../base_layer/core/src/chain_storage/agc_state/mod.rs");
        assert!(state_src.contains(r#"#[error("a block at height {got} cannot follow the tip at {tip}")]"#), "WrongHeight's text moved");
        assert!(
            state_src.contains(r#"#[error("the header's RandomX seed is new to this chain and its VM is not admitted now ({reason}): try again later")]"#),
            "SeedNotAdmitted's text moved"
        );
        assert_eq!(
            node_refusal_class("the header's RandomX seed is new to this chain and its VM is not admitted now (budget): try again later"),
            "SeedNotAdmitted"
        );
        assert_eq!(node_refusal_class("a block at height 7 cannot follow the tip at 5"), "WrongHeight");
        assert_eq!(node_refusal_class("something else"), "Other");
        // negative cases: an unrelated message that shares a word with a marker is Other
        assert_eq!(node_refusal_class("the peer sent 300 bytes, which is more than the window"), "Other");
        assert_eq!(node_refusal_class("10 bytes allowed for the label"), "Other");
    }

    /// The node rig's first template and the steps every reachable-variant test checks: the code, the class in the message, no panic (the call runs on a
    /// task of its own), and the node unchanged (its tip) with the template still held.
    async fn refused_by_node_rig(r: &NodeRig, job: &Job, blob: String, want_code: i64, want_class: &str) {
        let tip = r.source.tip().await.unwrap();
        let v = call(&r.service, submit_body(job, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(want_code), "{want_class}: {v}");
        assert!(message(&v).contains(&format!("({want_class})")), "the class is named: {v}");
        assert_eq!(r.source.tip().await.unwrap(), tip, "{want_class}: the tip moved");
        assert!(r.service.held_by_hash(&job.aux_hash).is_some(), "{want_class}: the template was dropped");
    }

    /// T3: `HexError`. Lets through: a blob that is not hex decoded as something, or a panic on it (mutant m6: an `unwrap` on the hex decode).
    #[tokio::test]
    async fn story_19_15_refuses_hex_error() {
        let (r, job, _) = fake_job().await;
        for blob in ["abc", "zz", "0g"] {
            r.clock.advance(1_000);
            let v = call(&r.service, submit_body(&job, blob, &[], 0)).await;
            assert_eq!(code(&v), Some(INVALID_PARAMS), "{blob}: {v}");
            assert!(message(&v).contains("(HexError)"), "{blob}: {v}");
        }
        assert!(r.fake.submitted().is_empty() && r.service.held_by_hash(&job.aux_hash).is_some());
    }

    /// T3: `CoinbasePrefixTooLarge`. Lets through: a coinbase over the node's prefix bound sent to the node (or a panic building it).
    #[tokio::test]
    async fn story_19_15_refuses_coinbase_prefix_too_large() {
        let (r, job, _) = fake_job().await;
        let blob = stand_in_blob(
            &one_chain_tag(&job.aux_hash),
            |b| {
                let out = b.miner_tx.prefix.outputs[0].clone();
                b.miner_tx.prefix.outputs = vec![out; 1_200];
            },
            None,
        );
        assert!(blob.len() / 2 <= MAX_SUBMIT_BLOB_BYTES);
        let v = call(&r.service, submit_body(&job, &blob, &[], 0)).await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "{v}");
        assert!(message(&v).contains("(CoinbasePrefixTooLarge)"), "{v}");
        assert!(r.fake.submitted().is_empty() && r.service.held_by_hash(&job.aux_hash).is_some());
    }

    /// T3: `ValidationError`, at the call (a blob that is not a block) and at the node (the tag absent, twice, or committing to another chain's root).
    /// Lets through: a block whose Monero coinbase does not commit to this template applied, or the refusal answered as anything but -32004 named.
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_refuses_validation_error() {
        let r = node_rig(1);
        let job = job_of(&r.service).await;
        let tag = one_chain_tag(&job.aux_hash);
        let twice: Vec<u8> = tag.iter().chain(tag.iter()).copied().collect();
        let other_root = one_chain_tag(&[0x99; 32]);
        for (what, t) in [("no tag", Vec::new()), ("two tags", twice), ("another chain's root", other_root)] {
            let blob = stand_in_blob(&t, |_| {}, None);
            eprintln!("{what}");
            refused_by_node_rig(&r, &job, blob, NODE_REFUSED, "ValidationError").await;
        }
        // at the call: a blob that decodes as no Monero block
        let v = call(&r.service, submit_body(&job, "00", &[], 0)).await;
        assert_eq!(code(&v), Some(INVALID_PARAMS), "{v}");
        assert!(message(&v).contains("(ValidationError)") && message(&v).contains("not a Monero block"), "{v}");
        // the honest control: the right tag is accepted on the same template
        let good = stand_in_blob(&tag, |_| {}, None);
        assert_eq!(call(&r.service, submit_body(&job, &good, &[], 0)).await["result"]["status"], json!("accepted"));
    }

    /// T3: `InvalidMerkleRoot`. Lets through: a Monero block whose transaction root does not hold the coinbase the node hashes.
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_refuses_invalid_merkle_root() {
        let r = node_rig(1);
        let job = job_of(&r.service).await;
        let blob = stand_in_blob(
            &one_chain_tag(&job.aux_hash),
            |b| {
                b.miner_tx.prefix.version = VarInt(1);
                b.miner_tx.signatures = vec![];
                b.miner_tx.rct_signatures = monero::util::ringct::RctSig { sig: None, p: None };
            },
            None,
        );
        refused_by_node_rig(&r, &job, blob, NODE_REFUSED, "InvalidMerkleRoot").await;
    }

    /// T3: `MerkleTreeParamsError`. Lets through: a tag whose parameters are not their canonical encoding (one Monero proof of work standing behind
    /// several readings of the tag).
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_refuses_merkle_tree_params_error() {
        let r = node_rig(1);
        let job = job_of(&r.service).await;
        // two chains, nonce 0: P2Pool's (canonical) encoding is 8; the width field one wider (n_bits 2) is 9, the same parameters
        assert_eq!(p2pool::encode_merkle_tree_data(2, 0), 8);
        let mut tag = vec![0x03, 33, 9];
        tag.extend_from_slice(&p2pool::merkle_hash(&[job.aux_hash, [0x44; 32]]));
        let blob = stand_in_blob(&tag, |_| {}, None);
        refused_by_node_rig(&r, &job, blob, NODE_REFUSED, "MerkleTreeParamsError").await;
    }

    /// T3: the state's own `AchievedDifficultyTooLow`. Lets through: a share below AGC's target applied as a block (P2Pool sends a share that meets
    /// `aux_diff`; anything below it is the node's to refuse).
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_refuses_achieved_difficulty_too_low() {
        let r = node_rig(1 << 40);
        let job = job_of(&r.service).await;
        assert_eq!(job.diff, 1 << 40);
        let blob = stand_in_blob(&one_chain_tag(&job.aux_hash), |_| {}, None);
        refused_by_node_rig(&r, &job, blob, NODE_REFUSED, "AchievedDifficultyTooLow").await;
    }

    // ---- T4: F10, the tag's size byte ----

    /// T4 test 13 (F10 a). Lets through: a tag P2Pool writes for 1, 2, 3 or 8 chains read differently by AGC. AGC's decoder (the monero crate's
    /// `SubField` decoder, which `try_parse_extra_bounded` calls for tag 3 with the same cursor movement) returns the varint and root of the layout; the
    /// parameter decoder reads P2Pool's chain count and nonce, and AGC's canonical form IS P2Pool's encoding (so the strict decoder accepts it); and the
    /// node accepts a block carrying each tag, with P2Pool's proof for AGC's slot.
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_p2pools_tag_layout_is_read_where_agc_expects_it_for_one_two_three_and_eight_chains() {
        let r = node_rig(1);
        for n in [1u32, 2, 3, 8] {
            let job = job_of(&r.service).await;
            let mut ids = vec![job.chain_id];
            ids.extend((1..n).map(|i| [i as u8; 32]));
            let nonce = p2pool::find_aux_nonce(&ids, 0, |_| true);
            let mut leaves = vec![[0u8; 32]; n as usize];
            for (k, id) in ids.iter().enumerate() {
                leaves[p2pool::get_aux_slot(id, nonce, n) as usize] = if k == 0 { job.aux_hash } else { leaf(100 + k) };
            }
            let slot = p2pool::get_aux_slot(&job.chain_id, nonce, n) as usize;
            let root = p2pool::merkle_hash(&leaves);
            let (proof, path, _) = p2pool::merkle_hash_with_proof(&leaves, slot);
            let tag = p2pool::tag(n, nonce, &root);
            // the decoder
            let params = p2pool::encode_merkle_tree_data(n, nonce);
            let parsed = ExtraField::try_parse(&RawExtraField(tag.clone())).expect("a P2Pool tag parses");
            assert_eq!(parsed.0, vec![SubField::MergeMining(VarInt(params), monero::Hash::from_slice(&root))], "{n} chains");
            assert_eq!(tag[1] as usize, tag.len() - 2, "P2Pool's size byte is the size of what follows");
            if n > 1 {
                let p = MerkleTreeParameters::from_varint(VarInt(params)).expect("the strict decoder accepts P2Pool's encoding");
                assert_eq!((u32::from(p.number_of_chains()), p.aux_nonce()), (n, nonce));
                assert_eq!(p.to_varint(), VarInt(params), "AGC's canonical form is P2Pool's");
            } else {
                assert_eq!(params, 0, "one chain is the varint 0, AGC's one-chain case");
            }
            // the node
            let blob = stand_in_blob(&tag, |_| {}, None);
            let v = call(&r.service, submit_body(&job, &blob, &proof, path)).await;
            assert_eq!(v["result"]["status"], json!("accepted"), "{n} chains (slot {slot}, path {path}): {v}");
        }
    }

    /// The committed driver output of Story 19.12 (P2Pool's own code at the pin built the tag and the proof), referenced, not copied.
    const P2POOL_DRIVER_OUTPUT: &str = include_str!("../../../base_layer/core/tests/data/story_19_12/p2pool_driver_output.txt");

    fn driver_field<'a>(name: &str) -> &'a str {
        P2POOL_DRIVER_OUTPUT
            .lines()
            .find_map(|l| l.strip_prefix(&format!("{name}=")))
            .unwrap_or_else(|| panic!("the driver output has no {name}="))
    }

    /// T4 test 14 (F10 b). Lets through: the tag P2Pool's own code built at the pin (Story 19.12's fixture) read by AGC as anything but what P2Pool says
    /// it wrote; or this file's transcription of P2Pool drifting from P2Pool.
    #[test]
    fn story_19_15_the_tag_p2pool_built_at_the_pin_is_read_as_its_driver_says() {
        let args: Vec<&str> = P2POOL_DRIVER_OUTPUT.lines().next().unwrap().strip_prefix("args: ").unwrap().split_whitespace().collect();
        let (sidechain_id, chain_id, mm_hash) = (hex32(args[1]).unwrap(), hex32(args[2]).unwrap(), hex32(args[3]).unwrap());
        let tag = hex::decode(driver_field("tag")).unwrap();
        let root = hex32(driver_field("root")).unwrap();
        let proof = hex32(driver_field("proof")).unwrap();
        let (nonce, n, tree_data, path, slot): (u32, u32, u64, u32, u32) = (
            driver_field("nonce").parse().unwrap(),
            driver_field("n_chains").parse().unwrap(),
            driver_field("tree_data").parse().unwrap(),
            driver_field("path").parse().unwrap(),
            driver_field("slot").parse().unwrap(),
        );
        // AGC's decoder reads P2Pool's bytes
        let parsed = ExtraField::try_parse(&RawExtraField(tag.clone())).expect("P2Pool's tag parses");
        assert_eq!(parsed.0, vec![SubField::MergeMining(VarInt(tree_data), monero::Hash::from_slice(&root))]);
        assert_eq!(tag[1] as usize, tag.len() - 2, "the size byte P2Pool wrote is the size of what follows");
        let p = MerkleTreeParameters::from_varint(VarInt(tree_data)).unwrap();
        assert_eq!((u32::from(p.number_of_chains()), p.aux_nonce()), (n, nonce));
        // the transcription is byte for byte P2Pool's
        assert_eq!(p2pool::encode_merkle_tree_data(n, nonce), tree_data);
        assert_eq!(p2pool::tag(n, nonce, &root), tag);
        assert_eq!(p2pool::get_aux_slot(&chain_id, nonce, n), slot);
        // P2Pool's proof for AGC's leaf verifies under P2Pool's rule and under AGC's, at AGC's slot
        assert!(p2pool::verify_merkle_proof(mm_hash, &[proof], path, &root));
        assert_eq!(agc_root_of(&[proof], path, &mm_hash, n as u8), Ok((root, slot)));
        let mut leaves = vec![[0u8; 32]; 2];
        leaves[slot as usize] = mm_hash;
        leaves[1 - slot as usize] = proof;
        assert_eq!(p2pool::merkle_hash(&leaves), root);
        assert_ne!(sidechain_id, chain_id);
    }

    /// ⭐ T4 test 15 (F10, the size byte). **Records what AGC does with a tag whose size byte is wrong and the content unchanged: it IGNORES the byte**
    /// (the monero crate 0.21 `SubField::consensus_decode`, `blockdata/transaction.rs:849-853`, reads it and throws it away; `try_parse_extra_bounded` calls
    /// that decoder for tag 3), so one too small, one too large, 0 and 255 all read as the same tag and the same following field, and the node ACCEPTS a
    /// block carrying each. `monerod`'s `parse_tx_extra` reads the tag as a length-prefixed string and parses the depth and root inside it
    /// (`tx_extra_merge_mining_tag::do_serialize`, `src/cryptonote_basic/tx_extra.h`): a wrong size byte makes it read a different span, so Monero reads
    /// such a tag differently, or not at all. `[UNVERIFIED]`: the Monero source is not in this tree (only the v0.18.5.1 binaries); the statement is from
    /// the Monero source as remembered, not read at a pinned revision. This is the finding F10 expected; it is a ledger entry for the room and NO edit
    /// of the decoder here (a decoder change is a validity rule). P2Pool itself always writes the right byte (tests 13 and 14).
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_agc_ignores_the_tags_size_byte_and_the_record_says_what_monero_does() {
        let root = [0x5c; 32];
        let honest = p2pool::tag(1, 0, &root);
        let following = [0x02u8, 0x02, 0xAA, 0xBB]; // an extra nonce after the tag
        let read = |size: u8| {
            let mut bytes = honest.clone();
            bytes[1] = size;
            bytes.extend_from_slice(&following);
            ExtraField::try_parse(&RawExtraField(bytes))
        };
        let want = read(honest[1]).expect("the honest tag parses");
        assert_eq!(want.0, vec![SubField::MergeMining(VarInt(0), monero::Hash::from_slice(&root)), SubField::Nonce(vec![0xAA, 0xBB])]);
        for size in [honest[1] - 1, honest[1] + 1, 0, 255] {
            assert_eq!(
                read(size).as_ref(),
                Ok(&want),
                "size byte {size}: AGC reads the same tag and the same next field (DW-2019; invert this test if the room changes the decoder rule)"
            );
        }
        // and the node accepts a block whose tag carries each wrong size byte
        let r = node_rig(1);
        for size in [honest[1] - 1, honest[1] + 1, 0, 255] {
            let job = job_of(&r.service).await;
            let mut tag = one_chain_tag(&job.aux_hash);
            tag[1] = size;
            let blob = stand_in_blob(&tag, |_| {}, None);
            let v = call(&r.service, submit_body(&job, &blob, &[], 0)).await;
            assert_eq!(
                v["result"]["status"],
                json!("accepted"),
                "size byte {size}: the node reads the tag as if the byte were right (F10, DW-2019; invert this test if the room changes the decoder rule): {v}"
            );
        }
    }

    // ---- T6: the three calls end to end, with a scripted P2Pool stand-in and Story 19.11's solver ----

    /// The stand-in's run against a real node at [`E2E_DIFFICULTY`]: calls 1 and 2, the Monero block with P2Pool's tag over `n` chains (AGC's leaf and
    /// `n - 1` others, in the slots `get_aux_slot` gives; the nonce chosen so that AGC's proof is `want_path`), the nonce ground by the solver, P2Pool's
    /// proof and path for AGC's slot, call 3. Then the block is the tip, the coinbase pays the key file's key of its height, and the same solution again is
    /// refused by name.
    async fn end_to_end(n: u32, want_path: Option<u32>) {
        let r = node_rig(E2E_DIFFICULTY);
        let mut solver = Solver::new(SolveMode::Light, 2).unwrap();
        let tip = r.source.tip().await.unwrap();
        let job = job_of(&r.service).await;
        assert_eq!((job.diff, job.height), (E2E_DIFFICULTY, tip.0 + 1));
        let held = r.service.held_by_hash(&job.aux_hash).expect("held");
        let coinbase = held.template.block.as_ref().and_then(|b| b.body.as_ref()).map(|b| b.coinbase.clone()).unwrap_or_default();
        assert_eq!(coinbase.iter().map(|c| c.pk.clone()).collect::<Vec<_>>(), vec![pk_of(job.height).to_vec()], "the key file's key of the height");
        let mut ids = vec![job.chain_id];
        ids.extend((1..n).map(|i| p2pool::keccak(format!("another chain {i}").as_bytes())));
        let nonce = p2pool::find_aux_nonce(&ids, 0, |nonce| {
            want_path.is_none_or(|p| {
                let mut leaves = vec![[0u8; 32]; n as usize];
                for (k, id) in ids.iter().enumerate() {
                    leaves[p2pool::get_aux_slot(id, nonce, n) as usize] = leaf(k);
                }
                p2pool::merkle_hash_with_proof(&leaves, p2pool::get_aux_slot(&job.chain_id, nonce, n) as usize).1 == p
            })
        });
        let mut leaves = vec![[0u8; 32]; n as usize];
        for (k, id) in ids.iter().enumerate() {
            leaves[p2pool::get_aux_slot(id, nonce, n) as usize] = if k == 0 { job.aux_hash } else { leaf(200 + k) };
        }
        let slot = p2pool::get_aux_slot(&job.chain_id, nonce, n) as usize;
        let root = p2pool::merkle_hash(&leaves);
        let (proof, path, _) = p2pool::merkle_hash_with_proof(&leaves, slot);
        assert!(p2pool::verify_merkle_proof(job.aux_hash, &proof, path, &root), "the stand-in's proof verifies under P2Pool's rule");
        if let Some(p) = want_path {
            assert_eq!(path, p);
        }
        if n == 1 {
            assert!(proof.is_empty() && path == 0);
        } else {
            assert!(!proof.is_empty() && path != 0, "the three-chain run exercises the bit order");
        }
        let blob = stand_in_blob(&p2pool::tag(n, nonce, &root), |_| {}, Some((&mut solver, job.diff, job.aux_hash)));
        let body = submit_body(&job, &blob, &proof, path);
        // the third call goes through the port's real router (on loopback, as http/server.rs's tests drive theirs)
        let (addr, server) = serve(r.service.clone()).await;
        let (status, reply) = send(addr, "POST", "/json_rpc", &body).await;
        assert_eq!(status, 200, "{reply}");
        let v: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(v["result"], json!({"status": "accepted"}), "{n} chains: {v}");
        let after = r.source.tip().await.unwrap();
        assert_eq!(after.0, job.height, "the block is the tip");
        assert_ne!(after.1, tip.1);
        assert_eq!(held.parent, tip.1, "built on the old tip");
        // the same solution again: refused by name, and nothing moves
        let (_, reply) = send(addr, "POST", "/json_rpc", &body).await;
        server.abort();
        let v: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(code(&v), Some(UNKNOWN_TEMPLATE), "{v}");
        assert!(message(&v).contains("already accepted"), "{v}");
        assert_eq!(r.source.tip().await.unwrap(), after);
    }

    /// T6, one aux chain (the stand-in's calls 1 and 2 through `Service::handle`, call 3 through the router): the proof is empty and the path 0. Lets through: a pool's solution that never becomes a block.
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_the_three_calls_end_to_end_with_a_p2pool_stand_in_and_one_aux_chain() {
        end_to_end(1, None).await;
    }

    /// T6, three aux chains, AGC in slot 1 (P2Pool's path 1, the path whose reading tells the bit orders apart). Lets through: a solution from a pool that
    /// merge-mines AGC beside other chains refused (or applied for another slot).
    #[tokio::test(flavor = "multi_thread")]
    async fn story_19_15_the_three_calls_end_to_end_with_a_p2pool_stand_in_and_three_aux_chains() {
        end_to_end(3, Some(1)).await;
    }
}
