// Copyright 2026. The AggoraCoin Project
//
// Story 20.14 (D-834, E14; closes DW-415): **a restart is not the attacker's best moment.** The node writes to disk, whole, what it has learned about
// its peers, and reads it back at start-up WITH THE TIME EACH ENTRY HAS LEFT:
//
// * the proven ledger (who delivered a block this node applied, and how long that standing lasts, Story 20.5),
// * AGC's bans (`BanPolicy`'s ledger, which the relay, push and stream doors consult),
// * the `NotHeavier` boxes (peers that lost the sync gate with no verified work). A peer only set aside because its branch cannot be taken from
//   this node's chain is NOT written: a repair or a resync changes that chain. And the sync loop frees the peers `force_sync_peers` names.
//
// ⛔ **Node-local policy, never consensus.** The file is under the node's data directory, not in the chain database; no wire format, validity rule
// or constant moves. **Seed credits (`pow_gate.rs`, DW-612) are NOT kept** (see the Spec Change Log of Story 20.14): a path of `consensus_paths.txt`,
// a window of at most 120 s, and state an attacker could grow (I-10).
//
// ## The file (version 2; version 1 still loads)
//
// `magic "AGC-STND" 8 | version 2 | network 1 | key length 1 | saved at (unix seconds) u64 LE | proven u32 | bans u32 | boxes u32 | ranges u32`, then each
// table's rows (`key | remaining seconds u64 LE`), then the range rows (`family 1 (4 or 6) | address 16 | score u32 LE`, Story 20.19: the penalties by address
// range, `agc_range_penalty`), then a 64-bit FNV-1a of everything before it. **Version 1 (Story 20.14) has no `ranges` count and no range rows**; it is read as a
// file with none (the migration: `decode` reads the header by version, and the next write is version 2). A version above 2 is refused by name. Strict: the exact length, counts within each table's
// cap and checked against the length BEFORE anything is allocated, no duplicate key in a table, every key the length of a node id.
//
// ## Time
//
// A row stores what it has LEFT when the file is written. At load, the time the node was down counts as passed (`now - saved at`); a clock that
// went backwards counts as none, so a row is never longer than it was. A row that has run out is dropped; one longer than its table's longest
// period is cut to it (a hostile or damaged file cannot make a ban last for ever).
//
// ## An empty chain (Story 25.9, DW-2364)
//
// A node whose chain holds nothing above the genesis (brand new, wiped for a resync from scratch, or rewound to 0) restores the bans, the boxes and
// the penalised ranges and **no proven peer**: a peer proved itself by a block this chain no longer holds, and after a wipe it may be a peer of the
// branch the node is leaving, which would be asked first and lead the fresh sync back to it. The next write holds the live tables, so the rows are
// gone from the file too. Anchors are a file of their own (`agc_anchors.rs`) and are not touched.
//
// ## Refusal
//
// A file that is corrupt, truncated, over-long, foreign (magic, version, network) or hostile is refused BY NAME in the log (ERROR) and the node
// starts EMPTY, never half-loaded, never by panic. A write that fails (a full disk, a read-only directory) is logged (WARN) and never stops the node.
//
// ## Written whole
//
// The Story 12.25 pattern (as `consensus::checkpoint_file`): a temp file in the same directory, `create_new` at 0600, written, `fsync`ed, renamed
// over the target, directory `fsync`ed. A symlink or a directory at the target is refused.
//
// ## Bounds (listed in `testnet/results/story-16-36/inventory.md`)
//
// Range rows: at most `MAX_RANGES_PENALISED` (1,024), 21 bytes each. Rows: at most each table's own cap (`StandingTable::cap`: `PROVEN_SNAPSHOT_ROWS` 1,040, `MAX_BANNED` 1,024, `NOT_HEAVIER_TRACKED` 1,024); each row
// `key_len + 8` bytes. The tables are named by trait, not by type: `ProvenLedger` and `BanPolicy` implement it in `agc_peer_sync.rs`, `NotHeavierBox` in
// `agc_sync_gate.rs`, where the node's AGC types already live.
use std::{
    collections::HashSet,
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use log::*;
use tari_comms::peer_manager::NodeId;
use tari_core::chain_storage::chain_model_driver::ChainModelDriver;
use tari_shutdown::ShutdownSignal;

use crate::agc_range_penalty::{RangePenalties, MAX_RANGES_PENALISED, MAX_UNITS, UNIT_DECAY};

const LOG_TARGET: &str = "agc::standing";

/// The file's name inside the node's data directory.
pub const FILE_NAME: &str = "agc_standing.dat";

const MAGIC: &[u8; 8] = b"AGC-STND";
/// The version this node writes. Version 1 (Story 20.14, no penalties by address range) is still read.
const VERSION: u8 = 2;
const FIRST_VERSION: u8 = 1;
/// Version 2: `magic 8 | version 1 | network 1 | key length 1 | saved at 8 | four counts 16`.
const HEADER_BYTES: usize = 8 + 1 + 1 + 1 + 8 + 16;
/// Version 1: the same with three counts.
const HEADER_BYTES_V1: usize = HEADER_BYTES - 4;
/// A range row: `family 1 | address 16 | score u32`.
const RANGE_ROW_BYTES: usize = 1 + 16 + 4;
const TRAILER_BYTES: usize = 8;
const ROW_VALUE_BYTES: usize = 8;

/// How often the file is rewritten (when it changed) while the node runs. A restart loses at most this much of what was learned.
pub const SAVE_INTERVAL: Duration = Duration::from_secs(60);

/// One of the node's tables of standing: what the file keeps of it, and how much.
pub trait StandingTable: Send + Sync {
    /// The most rows the table (and so the file) holds.
    fn cap(&self) -> usize;
    /// The longest time a row can have left: a longer one in a file is cut to it.
    fn longest(&self) -> Duration;
    /// Every live row and the time it has left.
    fn snapshot(&self) -> Vec<(Vec<u8>, Duration)>;
    /// Put one row back with `remaining` time left. Returns whether it was kept.
    fn restore(&self, peer: &[u8], remaining: Duration) -> bool;
}

/// A table with nothing to keep (a node with no ban policy).
pub struct NullTable(pub usize);

impl StandingTable for NullTable {
    fn cap(&self) -> usize {
        self.0
    }

    fn longest(&self) -> Duration {
        Duration::ZERO
    }

    fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
        Vec::new()
    }

    fn restore(&self, _peer: &[u8], _remaining: Duration) -> bool {
        false
    }
}

/// A table that is written as it is and takes nothing back from the file (Story 25.9).
struct TakesNothingBack(Arc<dyn StandingTable>);

impl StandingTable for TakesNothingBack {
    fn cap(&self) -> usize {
        self.0.cap()
    }

    fn longest(&self) -> Duration {
        self.0.longest()
    }

    fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
        self.0.snapshot()
    }

    fn restore(&self, _peer: &[u8], _remaining: Duration) -> bool {
        false
    }
}

/// The three tables, as lists of `(peer, time left)`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Rows {
    pub proven: Vec<(Vec<u8>, Duration)>,
    pub bans: Vec<(Vec<u8>, Duration)>,
    pub boxes: Vec<(Vec<u8>, Duration)>,
    /// Story 20.19: each penalised address range (its first address) and its score as of the write.
    pub ranges: Vec<(std::net::IpAddr, u32)>,
}

/// What a load did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LoadReport {
    pub proven: usize,
    pub bans: usize,
    pub boxes: usize,
    /// Story 20.19: penalised address ranges put back.
    pub ranges: usize,
    /// Rows that had run out while the node was down.
    pub expired: usize,
    /// The whole file was refused, and why: the node starts empty.
    pub refused: Option<String>,
}

/// The tables of one node: the proven ledger, AGC's bans, the `NotHeavier` boxes.
#[derive(Clone)]
pub struct Tables {
    pub proven: Arc<dyn StandingTable>,
    pub bans: Arc<dyn StandingTable>,
    pub boxed: Arc<dyn StandingTable>,
    /// Story 20.19: the penalties by address range.
    pub ranges: Arc<RangePenalties>,
}

impl Tables {
    /// The three tables of node-id rows, then the range table's cap.
    fn caps(&self) -> [usize; 4] {
        [self.proven.cap(), self.bans.cap(), self.boxed.cap(), MAX_RANGES_PENALISED]
    }

    /// The largest size of the file: the header, every table's cap of rows of a node id and a time, the trailer.
    pub fn max_file_bytes(&self) -> u64 {
        let c = self.caps();
        (HEADER_BYTES + (c[0] + c[1] + c[2]) * (NodeId::byte_size() + ROW_VALUE_BYTES) + c[3] * RANGE_ROW_BYTES + TRAILER_BYTES) as u64
    }

    fn rows(&self) -> Rows {
        let valid = |rows: Vec<(Vec<u8>, Duration)>| rows.into_iter().filter(|(k, _)| k.len() == NodeId::byte_size()).collect::<Vec<_>>();
        Rows { proven: valid(self.proven.snapshot()), bans: valid(self.bans.snapshot()), boxes: valid(self.boxed.snapshot()), ranges: self.ranges.snapshot() }
    }
}

/// The file of one node.
#[derive(Debug, Clone)]
pub struct StandingFile {
    path: PathBuf,
    network: u8,
}

fn unix_now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl StandingFile {
    pub fn in_data_dir(data_dir: &Path, network: tari_common::configuration::Network) -> Self {
        Self { path: data_dir.join(FILE_NAME), network: network.as_byte() }
    }

    #[cfg(test)]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes `rows` as of `saved_at` (unix seconds), whole.
    pub fn save_rows(&self, rows: &Rows, saved_at: u64, caps: [usize; 4]) -> io::Result<()> {
        let bytes = encode(self.network, saved_at, rows, caps)?;
        write_atomic(&self.path, &bytes).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", self.path.display())))
    }

    /// Writes the tables' live rows. Never panics; a failure is returned.
    #[cfg(test)]
    pub fn save(&self, tables: &Tables) -> io::Result<()> {
        self.save_rows(&tables.rows(), unix_now(), tables.caps())
    }

    /// Reads the file and puts every row that is left into `tables`. A file that is not there is an empty report. Anything wrong with the file
    /// refuses it whole (`refused`), and nothing is put back.
    pub fn load(&self, tables: &Tables) -> LoadReport {
        self.load_at(tables, unix_now())
    }

    /// [`load`](Self::load) with the wall clock given (unix seconds).
    pub fn load_at(&self, tables: &Tables, now_unix: u64) -> LoadReport {
        let mut report = LoadReport::default();
        sweep_temp_files(&self.path);
        let meta = match fs::symlink_metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return report,
            Err(e) => {
                report.refused = Some(format!("{} could not be inspected: {e}", self.path.display()));
                return report;
            },
        };
        if !meta.is_file() {
            report.refused = Some(format!("{} is not a plain file (a symlink or a directory is never followed)", self.path.display()));
            return report;
        }
        let max = tables.max_file_bytes();
        if meta.len() > max {
            report.refused = Some(format!("{} is {} bytes, over the {max} this node reads", self.path.display(), meta.len()));
            return report;
        }
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) => {
                report.refused = Some(format!("{} could not be read: {e}", self.path.display()));
                return report;
            },
        };
        let (saved_at, rows) = match decode(self.network, &bytes, tables.caps()) {
            Ok(d) => d,
            Err(why) => {
                report.refused = Some(why);
                return report;
            },
        };
        // The time the node was down has passed. A clock that went back counts as no time: no row is ever longer than it was.
        let down = Duration::from_secs(now_unix.saturating_sub(saved_at));
        let mut put_back = |table: &Arc<dyn StandingTable>, rows: &[(Vec<u8>, Duration)]| {
            let mut kept = 0;
            for (peer, remaining) in rows {
                let left = (*remaining).min(table.longest()).saturating_sub(down);
                if left.is_zero() {
                    report.expired += 1;
                } else if table.restore(peer, left) {
                    kept += 1;
                }
            }
            kept
        };
        let (proven, bans, boxes) = (put_back(&tables.proven, &rows.proven), put_back(&tables.bans, &rows.bans), put_back(&tables.boxed, &rows.boxes));
        // Story 20.19: a range's score loses a unit for each whole `UNIT_DECAY` the node was down (a clock gone back: none), and is cut to the most a range holds.
        let steps = u32::try_from(down.as_secs() / UNIT_DECAY.as_secs()).unwrap_or(u32::MAX);
        let mut ranges = 0;
        for (range, score) in &rows.ranges {
            let left = (*score).min(MAX_UNITS).saturating_sub(steps);
            if left == 0 {
                report.expired += 1;
            } else if tables.ranges.restore(*range, left) {
                ranges += 1;
            }
        }
        report.proven = proven;
        report.bans = bans;
        report.boxes = boxes;
        report.ranges = ranges;
        report
    }

    /// [`load`](Self::load), and every outcome said in the log. Never fails the start.
    pub fn load_and_log(&self, tables: &Tables) -> LoadReport {
        let report = self.load(tables);
        match &report.refused {
            Some(why) => error!(
                target: LOG_TARGET,
                "the standing file was REFUSED whole and nothing was restored from it: this node starts with no proven peers, no bans, no boxes and no penalised ranges: {why}"
            ),
            None if report.proven + report.bans + report.boxes + report.ranges + report.expired > 0 => info!(
                target: LOG_TARGET,
                "standing restored from {}: {} proven, {} banned, {} boxed, {} penalised address ranges ({} had run out)",
                self.path.display(), report.proven, report.bans, report.boxes, report.ranges, report.expired
            ),
            None => {},
        }
        report
    }
}

/// Reads the file into `tables`, then keeps it current (every [`SAVE_INTERVAL`] when it changed, and once more at shutdown). The returned task ends
/// when `shutdown` fires. On an empty chain (`driver`'s tip is the genesis, or there is none) no proven peer is read back (Story 25.9); a tip that
/// cannot be read is not taken for an empty chain.
pub fn start(file: StandingFile, tables: Tables, driver: &dyn ChainModelDriver, mut shutdown: ShutdownSignal) -> tokio::task::JoinHandle<()> {
    let empty_chain = match driver.tip() {
        Ok(tip) => tip.is_none_or(|t| t.height == 0),
        Err(_) => false,
    };
    if empty_chain {
        info!(target: LOG_TARGET, "the chain holds no block above the genesis: no proven peer is restored from the standing file");
        file.load_and_log(&Tables { proven: Arc::new(TakesNothingBack(tables.proven.clone())), ..tables.clone() });
    } else {
        file.load_and_log(&tables);
    }
    tokio::spawn(async move {
        let mut last: Option<Vec<HashSet<Vec<u8>>>> = None;
        let mut interval = tokio::time::interval(SAVE_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            let done = tokio::select! {
                _ = interval.tick() => false,
                _ = &mut shutdown => true,
            };
            let rows = tables.rows();
            // Times left shrink as the clock runs: which rows exist, not their seconds, decides whether anything changed.
            let mut keys: Vec<HashSet<Vec<u8>>> = [&rows.proven, &rows.bans, &rows.boxes].iter().map(|t| t.iter().map(|(k, _)| k.clone()).collect()).collect();
            // a range's score is part of its key (it changes only by a ban or a whole decay step), so a second ban on a listed range is saved
            keys.push(rows.ranges.iter().map(|(ip, score)| format!("{ip}:{score}").into_bytes()).collect());
            if last.as_ref() != Some(&keys) || done {
                let (f, caps) = (file.clone(), tables.caps());
                match tokio::task::spawn_blocking(move || f.save_rows(&rows, unix_now(), caps)).await {
                    Ok(Ok(())) => last = Some(keys),
                    Ok(Err(e)) => warn!(target: LOG_TARGET, "could not write the standing file ({e}); the node carries on, and retries"),
                    Err(e) => warn!(target: LOG_TARGET, "the standing file write did not finish ({e})"),
                }
            }
            if done {
                break;
            }
        }
    })
}

pub(crate) fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf29ce484222325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100000001b3))
}

fn encode(network: u8, saved_at: u64, rows: &Rows, table_caps: [usize; 4]) -> io::Result<Vec<u8>> {
    let key_len = NodeId::byte_size();
    let caps = [(rows.proven.len(), table_caps[0]), (rows.bans.len(), table_caps[1]), (rows.boxes.len(), table_caps[2]), (rows.ranges.len(), table_caps[3])];
    if caps.iter().any(|(n, cap)| n > cap) {
        return Err(io::Error::other("a table is over its cap: not written"));
    }
    let mut out = Vec::with_capacity(
        HEADER_BYTES + (rows.proven.len() + rows.bans.len() + rows.boxes.len()) * (key_len + ROW_VALUE_BYTES) + rows.ranges.len() * RANGE_ROW_BYTES + TRAILER_BYTES,
    );
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(network);
    out.push(u8::try_from(key_len).expect("a node id is short"));
    out.extend_from_slice(&saved_at.to_le_bytes());
    for (n, _) in caps {
        out.extend_from_slice(&u32::try_from(n).expect("under the cap").to_le_bytes());
    }
    for (key, remaining) in rows.proven.iter().chain(&rows.bans).chain(&rows.boxes) {
        if key.len() != key_len {
            return Err(io::Error::other("a key is not a node id: not written"));
        }
        out.extend_from_slice(key);
        // Rounded UP: a row with a fraction of a second left must not read as none left (the longest it can then live is a second more).
        let secs = remaining.as_secs().saturating_add(u64::from(remaining.subsec_nanos() > 0));
        out.extend_from_slice(&secs.to_le_bytes());
    }
    for (range, score) in &rows.ranges {
        let (family, octets) = match range {
            std::net::IpAddr::V4(v4) => (4u8, std::net::Ipv4Addr::to_ipv6_mapped(v4).octets()),
            std::net::IpAddr::V6(v6) => (6u8, v6.octets()),
        };
        out.push(family);
        out.extend_from_slice(&octets);
        out.extend_from_slice(&(*score).min(MAX_UNITS).to_le_bytes());
    }
    let sum = fnv1a(&out);
    out.extend_from_slice(&sum.to_le_bytes());
    Ok(out)
}

/// Strict. Every count is checked against its cap and against the length BEFORE any row is read or allocated. **The migration (Story 20.19):** the header is read
/// by version. Version 1 (Story 20.14) has three counts and no range rows and is read as a file with no penalised ranges; version 2 has four counts and the range
/// rows. Any other version is refused by name.
fn decode(network: u8, bytes: &[u8], caps: [usize; 4]) -> Result<(u64, Rows), String> {
    // the shortest file is a version 1 file with no rows
    if bytes.len() < HEADER_BYTES_V1 + TRAILER_BYTES {
        return Err(format!("the standing file is {} bytes, fewer than the {} of an empty one", bytes.len(), HEADER_BYTES_V1 + TRAILER_BYTES));
    }
    if &bytes[..8] != MAGIC {
        return Err("the standing file is not one (bad magic)".to_string());
    }
    let version = bytes[8];
    if !(FIRST_VERSION..=VERSION).contains(&version) {
        return Err(format!("the standing file is version {version} (this node reads versions {FIRST_VERSION} to {VERSION})"));
    }
    let header = if version == 1 { HEADER_BYTES_V1 } else { HEADER_BYTES };
    if bytes.len() < header + TRAILER_BYTES {
        return Err(format!("the standing file is {} bytes, fewer than the {} of an empty one", bytes.len(), header + TRAILER_BYTES));
    }
    if bytes[9] != network {
        return Err(format!("the standing file was written for network byte {} but this node is on byte {network}", bytes[9]));
    }
    let key_len = usize::from(bytes[10]);
    if key_len != NodeId::byte_size() {
        return Err(format!("the standing file's keys are {key_len} bytes, a node id is {}", NodeId::byte_size()));
    }
    let saved_at = u64::from_le_bytes(bytes[11..19].try_into().expect("8 bytes"));
    let count = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes")) as usize;
    let (n_proven, n_bans, n_boxes) = (count(19), count(23), count(27));
    let n_ranges = if version == 1 { 0 } else { count(31) };
    for (name, n, cap) in [("proven", n_proven, caps[0]), ("bans", n_bans, caps[1]), ("boxes", n_boxes, caps[2]), ("ranges", n_ranges, caps[3])] {
        if n > cap {
            return Err(format!("the standing file names {n} {name} rows, over this node's cap of {cap}"));
        }
    }
    let row = key_len + ROW_VALUE_BYTES;
    let expected = header + (n_proven + n_bans + n_boxes) * row + n_ranges * RANGE_ROW_BYTES + TRAILER_BYTES;
    if bytes.len() != expected {
        return Err(format!("the standing file is {} bytes but its header names rows that make {expected}", bytes.len()));
    }
    let (body, trailer) = bytes.split_at(bytes.len() - TRAILER_BYTES);
    if fnv1a(body) != u64::from_le_bytes(trailer.try_into().expect("8 bytes")) {
        return Err("the standing file's checksum does not match (corrupt)".to_string());
    }
    let mut rest = &body[header..];
    let mut take = |n: usize, table: &str| -> Result<Vec<(Vec<u8>, Duration)>, String> {
        let mut seen = HashSet::with_capacity(n);
        let mut out = Vec::with_capacity(n);
        for _ in 0..n {
            let (key, tail) = rest.split_at(key_len);
            let secs = u64::from_le_bytes(tail[..ROW_VALUE_BYTES].try_into().expect("8 bytes"));
            rest = &tail[ROW_VALUE_BYTES..];
            if !seen.insert(key.to_vec()) {
                return Err(format!("the standing file names a peer twice in its {table} table"));
            }
            out.push((key.to_vec(), Duration::from_secs(secs)));
        }
        Ok(out)
    };
    let proven = take(n_proven, "proven")?;
    let bans = take(n_bans, "bans")?;
    let boxes = take(n_boxes, "boxes")?;
    let mut ranges = Vec::with_capacity(n_ranges);
    let mut seen = HashSet::with_capacity(n_ranges);
    for _ in 0..n_ranges {
        let (family, tail) = (rest[0], &rest[1..]);
        let octets: [u8; 16] = tail[..16].try_into().expect("16 bytes");
        let score = u32::from_le_bytes(tail[16..20].try_into().expect("4 bytes"));
        rest = &tail[20..];
        let ip = match family {
            4 => match std::net::Ipv6Addr::from(octets).to_ipv4_mapped() {
                Some(v4) => std::net::IpAddr::V4(v4),
                None => return Err("the standing file names an IPv4 range whose address is not one".to_string()),
            },
            6 => std::net::IpAddr::V6(std::net::Ipv6Addr::from(octets)),
            other => return Err(format!("the standing file names an address range of family {other} (4 or 6)")),
        };
        if !seen.insert(ip) {
            return Err("the standing file names an address range twice".to_string());
        }
        ranges.push((ip, score));
    }
    Ok((saved_at, Rows { proven, bans, boxes, ranges }))
}

pub(crate) fn temp_path_for(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or(FILE_NAME);
    path.with_file_name(format!(".{name}.{}.{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)))
}

/// Best effort: a crash between creating a temp file and renaming it leaves one behind; it holds nothing the file does not.
pub(crate) fn sweep_temp_files(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else { return };
    let prefix = format!(".{name}.");
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let n = entry.file_name();
        if n.to_str().is_some_and(|n| n.starts_with(&prefix) && n.ends_with(".tmp")) && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub(crate) fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    match fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => return Err(io::Error::other(format!("{} is a symlink: refused", path.display()))),
        Ok(m) if !m.is_file() => return Err(io::Error::other(format!("{} is not a plain file: refused", path.display()))),
        Ok(_) => {},
        Err(e) if e.kind() == io::ErrorKind::NotFound => {},
        Err(e) => return Err(e),
    }
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty() && !d.exists()) {
        fs::create_dir_all(dir)?;
    }
    let tmp = temp_path_for(path);
    let result = (|| {
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        file.write_all(contents)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&tmp, path)?;
        #[cfg(unix)]
        if let Some(dir) = path.parent() {
            let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
            let _ = fs::File::open(dir).and_then(|d| d.sync_all());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    result
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tari_common::configuration::Network;

    use super::*;

    const NET: Network = Network::LocalNet;
    const CAPS: [usize; 4] = [8, 5, 4, MAX_RANGES_PENALISED];
    const LONGEST: Duration = Duration::from_secs(7_200);

    /// A table that keeps `(peer, time left)` as the file gives it. The real tables' own tests are in `agc_peer_sync_gate_tests.rs`.
    struct Fake {
        cap: usize,
        rows: Mutex<Vec<(Vec<u8>, Duration)>>,
    }

    impl Fake {
        fn new(cap: usize) -> Arc<Self> {
            Arc::new(Self { cap, rows: Mutex::new(Vec::new()) })
        }

        fn put(&self, peer: &[u8], left: Duration) {
            self.rows.lock().unwrap().push((peer.to_vec(), left));
        }

        fn has(&self, peer: &[u8]) -> Option<Duration> {
            self.rows.lock().unwrap().iter().find(|(p, _)| p == peer).map(|r| r.1)
        }

        fn len(&self) -> usize {
            self.rows.lock().unwrap().len()
        }
    }

    impl StandingTable for Fake {
        fn cap(&self) -> usize {
            self.cap
        }

        fn longest(&self) -> Duration {
            LONGEST
        }

        fn snapshot(&self) -> Vec<(Vec<u8>, Duration)> {
            self.rows.lock().unwrap().clone()
        }

        fn restore(&self, peer: &[u8], remaining: Duration) -> bool {
            let mut r = self.rows.lock().unwrap();
            if r.len() >= self.cap {
                return false;
            }
            r.push((peer.to_vec(), remaining));
            true
        }
    }

    fn id(i: u32) -> Vec<u8> {
        let mut v = vec![0u8; NodeId::byte_size()];
        v[..4].copy_from_slice(&i.to_be_bytes());
        v
    }

    fn fakes() -> (Tables, [Arc<Fake>; 3]) {
        let f = [Fake::new(CAPS[0]), Fake::new(CAPS[1]), Fake::new(CAPS[2])];
        (Tables { proven: f[0].clone(), bans: f[1].clone(), boxed: f[2].clone(), ranges: Arc::new(RangePenalties::new()) }, f)
    }

    fn file(dir: &tempfile::TempDir) -> StandingFile {
        StandingFile::in_data_dir(dir.path(), NET)
    }

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn story_20_14_the_round_trip_keeps_the_time_each_row_has_left() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (before, b) = fakes();
        b[0].put(&id(1), secs(6_000));
        b[1].put(&id(2), secs(240));
        b[2].put(&id(3), secs(1_000));
        f.save_rows(&before.rows(), 5_000, CAPS).unwrap();
        // 100 s later by the wall clock
        let (after, a) = fakes();
        let r = f.load_at(&after, 5_100);
        assert_eq!((r.proven, r.bans, r.boxes, r.expired, r.refused), (1, 1, 1, 0, None));
        assert_eq!(a[0].has(&id(1)), Some(secs(5_900)));
        assert_eq!(a[1].has(&id(2)), Some(secs(140)));
        assert_eq!(a[2].has(&id(3)), Some(secs(900)));
    }

    #[test]
    fn story_20_14_a_row_with_a_fraction_of_a_second_left_is_rounded_up_not_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (before, b) = fakes();
        b[1].put(&id(1), Duration::from_millis(400));
        f.save_rows(&before.rows(), 1_000, CAPS).unwrap();
        let (after, a) = fakes();
        let r = f.load_at(&after, 1_000);
        assert_eq!((r.bans, r.expired), (1, 0));
        assert_eq!(a[1].has(&id(1)), Some(secs(1)));
    }

    #[test]
    fn story_20_14_a_row_that_ran_out_while_the_node_was_down_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (before, b) = fakes();
        b[0].put(&id(1), secs(100));
        b[0].put(&id(2), secs(10_000));
        b[1].put(&id(3), secs(100));
        b[2].put(&id(4), secs(100));
        f.save_rows(&before.rows(), 1_000, CAPS).unwrap();
        let (after, a) = fakes();
        let r = f.load_at(&after, 1_100);
        assert_eq!((r.proven, r.bans, r.boxes, r.expired), (1, 0, 0, 3), "exactly 100 s down: 100 s left is none left");
        assert!(a[0].has(&id(1)).is_none() && a[1].has(&id(3)).is_none());
        assert_eq!(a[0].has(&id(2)), Some(LONGEST - secs(100)), "and a row longer than the table's longest is cut to it first");
    }

    #[test]
    fn story_20_14_a_clock_that_went_back_never_lengthens_a_row() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (before, b) = fakes();
        b[1].put(&id(3), secs(7_000));
        b[1].put(&id(4), secs(u64::MAX));
        f.save_rows(&before.rows(), 100_000_000, CAPS).unwrap();
        let (after, a) = fakes();
        // the wall clock is a year BEHIND the time of the write
        f.load_at(&after, 100_000_000 - 365 * 86_400);
        assert_eq!(a[1].has(&id(3)), Some(secs(7_000)), "no more than what remained");
        assert_eq!(a[1].has(&id(4)), Some(LONGEST), "and a claim of u64::MAX seconds is cut to the longest");
    }

    #[test]
    fn story_20_14_each_corrupt_file_is_refused_by_name_and_the_node_starts_empty() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (before, b) = fakes();
        b[0].put(&id(1), secs(500));
        b[1].put(&id(2), secs(500));
        b[2].put(&id(3), secs(500));
        f.save_rows(&before.rows(), 1_000, CAPS).unwrap();
        let good = fs::read(f.path()).unwrap();
        let flip = |at: usize, v: u8| {
            let mut c = good.clone();
            c[at] ^= v;
            c
        };
        let mut trailing = good.clone();
        trailing.extend_from_slice(&[0; 3]);
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            ("truncated", good[..good.len() - 5].to_vec(), "bytes but its header"),
            ("too short", good[..10].to_vec(), "fewer than"),
            ("foreign", flip(0, 0xff), "bad magic"),
            ("version", flip(8, 0x08), "version 10"),
            ("network", flip(9, 0xff), "network byte"),
            ("key length", flip(10, 0x01), "keys are"),
            ("bit flip", flip(HEADER_BYTES + 3, 1), "checksum"),
            ("trailing", trailing, "bytes but its header"),
        ];
        for (name, bytes, why) in cases {
            fs::write(f.path(), &bytes).unwrap();
            let (t, a) = fakes();
            let r = f.load(&t);
            let refused = r.refused.unwrap_or_else(|| panic!("{name}: not refused"));
            assert!(refused.contains(why), "{name}: `{refused}` should name `{why}`");
            assert_eq!((r.proven, r.bans, r.boxes), (0, 0, 0), "{name}: starts empty");
            assert!(a.iter().all(|t| t.len() == 0), "{name}: nothing half-loaded");
        }
        fs::remove_file(f.path()).unwrap();
        assert_eq!(f.load(&fakes().0), LoadReport::default(), "no file at all is not a refusal");
    }

    /// A hostile file: counts of millions with no bytes behind them, counts over each cap with the bytes present, the same id twice (with a checksum
    /// that is right for the hostile contents). Each is refused by name; the loader never allocates by what the header says.
    #[test]
    fn story_20_14_a_hostile_file_cannot_make_the_loader_allocate_without_bound() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let key_len = NodeId::byte_size();
        let build = |counts: [u32; 3], rows: usize, dup: bool| {
            let mut b = Vec::new();
            b.extend_from_slice(MAGIC);
            b.extend_from_slice(&[VERSION, NET.as_byte(), key_len as u8]);
            b.extend_from_slice(&0u64.to_le_bytes());
            for c in counts {
                b.extend_from_slice(&c.to_le_bytes());
            }
            b.extend_from_slice(&0u32.to_le_bytes()); // version 2's fourth count: no ranges
            for i in 0..rows {
                b.extend_from_slice(&id(if dup { 7 } else { i as u32 }));
                b.extend_from_slice(&500u64.to_le_bytes());
            }
            let sum = fnv1a(&b);
            b.extend_from_slice(&sum.to_le_bytes());
            b
        };
        let cases = [
            ("huge counts, no rows", build([u32::MAX, u32::MAX, u32::MAX], 0, false), "over this node's cap"),
            ("over the cap of bans", build([0, CAPS[1] as u32 + 1, 0], CAPS[1] + 1, false), "over this node's cap"),
            ("over the cap of proven", build([CAPS[0] as u32 + 1, 0, 0], CAPS[0] + 1, false), "over this node's cap"),
            ("rows short of the counts", build([3, 0, 0], 1, false), "header names rows"),
            ("one id twice", build([0, 3, 0], 3, true), "twice"),
        ];
        for (name, bytes, why) in cases {
            fs::write(f.path(), &bytes).unwrap();
            let (t, a) = fakes();
            let r = f.load(&t);
            assert!(r.refused.as_deref().is_some_and(|m| m.contains(why)), "{name}: {:?}", r.refused);
            assert!(a.iter().all(|t| t.len() == 0), "{name}: nothing half-loaded");
        }
        // a file over the largest size is refused before it is read
        let (t, _) = fakes();
        fs::write(f.path(), vec![0u8; t.max_file_bytes() as usize + 1]).unwrap();
        assert!(f.load(&t).refused.unwrap().contains("over the"));
        // a symlink at the path is never followed, and never written through
        #[cfg(unix)]
        {
            fs::remove_file(f.path()).unwrap();
            let other = dir.path().join("other");
            fs::write(&other, build([0, 0, 0], 0, false)).unwrap();
            std::os::unix::fs::symlink(&other, f.path()).unwrap();
            assert!(f.load(&t).refused.unwrap().contains("not a plain file"));
            assert!(f.save(&t).is_err(), "and a write is refused too");
        }
    }

    #[test]
    fn story_20_14_the_file_is_bounded_by_the_caps_and_its_largest_size_is_the_stated_one() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (t, b) = fakes();
        for i in 0..CAPS[1] as u32 {
            b[1].put(&id(i), secs(60));
        }
        f.save(&t).unwrap();
        assert!(fs::metadata(f.path()).unwrap().len() <= t.max_file_bytes());
        // a table over its cap is not written at all (the caller's tables are capped; this is the second wall)
        b[1].put(&id(99), secs(60));
        assert!(f.save(&t).is_err());
        assert_eq!(t.max_file_bytes(), (HEADER_BYTES + (8 + 5 + 4) * (NodeId::byte_size() + 8) + MAX_RANGES_PENALISED * RANGE_ROW_BYTES + TRAILER_BYTES) as u64);
    }

    #[test]
    fn story_20_14_a_write_that_fails_is_an_error_not_a_panic_and_leaves_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (t, b) = fakes();
        b[0].put(&id(1), secs(60));
        f.save(&t).unwrap();
        let before = fs::read(f.path()).unwrap();
        // a directory where the file should go: refused, nothing replaced
        let blocked = StandingFile { path: dir.path().join("sub"), network: NET.as_byte() };
        fs::create_dir(blocked.path()).unwrap();
        assert!(blocked.save(&t).is_err());
        // a directory that cannot be created (its parent is a file)
        let nowhere = StandingFile { path: f.path().join("x").join(FILE_NAME), network: NET.as_byte() };
        assert!(nowhere.save(&t).is_err());
        assert_eq!(fs::read(f.path()).unwrap(), before, "the old file is whole");
        // leftover temp files are swept at the next load
        let stale = dir.path().join(format!(".{FILE_NAME}.1.1.tmp"));
        fs::write(&stale, b"junk").unwrap();
        let _ = f.load(&fakes().0);
        assert!(!stale.exists());
    }

    #[test]
    fn story_20_14_a_row_whose_key_is_not_a_node_id_is_never_written() {
        let (t, b) = fakes();
        b[0].put(b"not a node id at all", secs(60));
        b[0].put(&id(1), secs(60));
        assert_eq!(t.rows().proven.len(), 1);
    }

    // ---- Story 20.19 (D-834, E15): the penalties by address range ---------------------------------------------------------------------------------

    fn ip(s: &str) -> std::net::IpAddr {
        s.parse().unwrap()
    }

    /// The ranges round trip with the score the down time leaves them (one unit a `UNIT_DECAY`; a clock gone back loses none; a score over `MAX_UNITS` is cut; a
    /// score gone is dropped), for an IPv4 and an IPv6 range.
    #[test]
    fn story_20_19_the_penalised_ranges_round_trip_and_decay_with_the_time_down() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (before, _) = fakes();
        before.ranges.restore(ip("203.0.0.0"), 4);
        before.ranges.restore(ip("2001:db8::"), 3);
        before.ranges.restore(ip("198.51.0.0"), 1);
        f.save_rows(&before.rows(), 100_000_000, CAPS).unwrap();
        let down = UNIT_DECAY.as_secs() * 2 + 5;
        let (after, _) = fakes();
        let r = f.load_at(&after, 100_000_000 + down);
        assert_eq!((r.ranges, r.expired, r.refused), (2, 1, None));
        let now = tokio::time::Instant::now();
        assert_eq!(after.ranges.score_at(ip("203.0.0.0"), now), 2, "4 minus two whole units");
        assert_eq!(after.ranges.score_at(ip("2001:db8::"), now), 1);
        assert_eq!(after.ranges.score_at(ip("198.51.0.0"), now), 0, "1 minus two: gone");
        // a clock that went back loses nothing
        let (again, _) = fakes();
        f.load_at(&again, 100_000_000 - 365 * 86_400);
        assert_eq!(again.ranges.score_at(ip("203.0.0.0"), now), 4);
        // a score of u32::MAX in a hostile file is cut to what a range can hold
        let (big, _) = fakes();
        big.ranges.restore(ip("9.9.0.0"), u32::MAX);
        assert_eq!(big.ranges.score_at(ip("9.9.0.0"), now), MAX_UNITS);
    }

    /// The migration: a version 1 file (Story 20.14's, three counts, no range rows) still loads, with no ranges, and the next write is version 2.
    #[test]
    fn story_20_19_a_version_1_file_still_loads_and_the_next_write_is_version_2() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let mut b = Vec::new();
        b.extend_from_slice(MAGIC);
        b.extend_from_slice(&[1, NET.as_byte(), NodeId::byte_size() as u8]);
        b.extend_from_slice(&1_000u64.to_le_bytes());
        for c in [1u32, 1, 0] {
            b.extend_from_slice(&c.to_le_bytes());
        }
        for (i, secs) in [(1u32, 500u64), (2, 300)] {
            b.extend_from_slice(&id(i));
            b.extend_from_slice(&secs.to_le_bytes());
        }
        let sum = fnv1a(&b);
        b.extend_from_slice(&sum.to_le_bytes());
        fs::write(f.path(), &b).unwrap();
        let (t, a) = fakes();
        let r = f.load_at(&t, 1_100);
        assert_eq!((r.proven, r.bans, r.boxes, r.ranges, r.refused), (1, 1, 0, 0, None), "a v1 file loads whole");
        assert_eq!(a[0].has(&id(1)), Some(secs(400)));
        assert_eq!(a[1].has(&id(2)), Some(secs(200)));
        assert_eq!(t.ranges.len(), 0);
        t.ranges.restore(ip("203.0.0.0"), 3);
        f.save(&t).unwrap();
        assert_eq!(fs::read(f.path()).unwrap()[8], 2, "the next write is version 2");
        let (t2, _) = fakes();
        assert_eq!(f.load(&t2).ranges, 1);
        // a v1 file truncated, or with a bad checksum, is refused as ever
        let mut cut = b.clone();
        cut.truncate(b.len() - 3);
        fs::write(f.path(), &cut).unwrap();
        assert!(f.load(&fakes().0).refused.is_some());
        // and a version past this node's is refused by name
        let mut future = b.clone();
        future[8] = 3;
        fs::write(f.path(), &future).unwrap();
        assert!(f.load(&fakes().0).refused.unwrap().contains("version 3"));
    }

    /// A hostile range section: a count over the cap, a duplicate range, a family that is neither 4 nor 6, an IPv4 range whose bytes are not an address: each refused by
    /// name, nothing half-loaded.
    #[test]
    fn story_20_19_a_hostile_range_section_is_refused_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let build = |count: u32, rows: &[(u8, [u8; 16], u32)]| {
            let mut b = Vec::new();
            b.extend_from_slice(MAGIC);
            b.extend_from_slice(&[VERSION, NET.as_byte(), NodeId::byte_size() as u8]);
            b.extend_from_slice(&0u64.to_le_bytes());
            for c in [0u32, 0, 0, count] {
                b.extend_from_slice(&c.to_le_bytes());
            }
            for (fam, oct, score) in rows {
                b.push(*fam);
                b.extend_from_slice(oct);
                b.extend_from_slice(&score.to_le_bytes());
            }
            let sum = fnv1a(&b);
            b.extend_from_slice(&sum.to_le_bytes());
            b
        };
        let v4 = std::net::Ipv4Addr::new(203, 0, 0, 0).to_ipv6_mapped().octets();
        let cases = [
            ("a huge count", build(u32::MAX, &[]), "over this node's cap"),
            ("over the cap", build(MAX_RANGES_PENALISED as u32 + 1, &[]), "over this node's cap"),
            ("the same range twice", build(2, &[(4, v4, 3), (4, v4, 3)]), "range twice"),
            ("family 9", build(1, &[(9, v4, 3)]), "family 9"),
            ("not an IPv4 address", build(1, &[(4, [1; 16], 3)]), "not one"),
        ];
        for (name, bytes, why) in cases {
            fs::write(f.path(), &bytes).unwrap();
            let (t, _) = fakes();
            let r = f.load(&t);
            assert!(r.refused.as_deref().is_some_and(|m| m.contains(why)), "{name}: {:?}", r.refused);
            assert_eq!((r.ranges, t.ranges.len()), (0, 0), "{name}: nothing half-loaded");
        }
        // control: one good row loads
        fs::write(f.path(), build(1, &[(4, v4, 3)])).unwrap();
        let (t, _) = fakes();
        assert_eq!(f.load_at(&t, 0).ranges, 1);
    }

    /// Story 20.19: a second ban on a range that is already listed changes its score and is written at the next interval (the change key holds the score).
    #[tokio::test(start_paused = true)]
    async fn story_20_19_a_second_ban_on_a_listed_range_is_saved() {
        let dir = tempfile::tempdir().unwrap();
        let f = file(&dir);
        let (t, _) = fakes();
        t.ranges.restore(ip("203.0.0.0"), 2);
        let shutdown = tari_shutdown::Shutdown::new();
        let task = start(f.clone(), t.clone(), &crate::agc_peer_sync_gate_tests::GenesisOnly, shutdown.to_signal());
        tokio::time::sleep(SAVE_INTERVAL + Duration::from_secs(1)).await;
        let read = |at: u64| {
            let (x, _) = fakes();
            f.load_at(&x, at);
            x.ranges.score_at(ip("203.0.0.0"), tokio::time::Instant::now())
        };
        assert_eq!(read(unix_now()), 2);
        t.ranges.note_ban(ip("203.0.0.0"), 4, tokio::time::Instant::now());
        tokio::time::sleep(SAVE_INTERVAL + Duration::from_secs(1)).await;
        // read the file as it is now, BEFORE the shutdown write, so only the interval save can have put the new score there
        assert_eq!(read(unix_now()), 6, "the second ban was written without waiting for shutdown");
        drop(shutdown);
        let _ = task.await;
    }
}
