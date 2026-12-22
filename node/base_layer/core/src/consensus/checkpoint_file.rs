// Copyright 2026. The AggoraCoin Project
//
// Story 12.30 (D-231 §2 (1), (2); closes DW-213, DW-514): **the node's file of founder checkpoints.**
//
// What it holds: the SIGNED runtime checkpoints a node has accepted (held) and the ones still waiting for a block it has not downloaded
// (pending), each in `Checkpoint`'s wire form, never as a bare `(height, hash)` pair. What it does not hold: the compiled-in list (that is
// in the binary), anything consensus reads, or any key.
//
// * **Written atomically (the Story 12.25 shape).** A temp file in the same directory, created `create_new` at 0600, written, `fsync`ed,
//   renamed over the target, and the directory `fsync`ed. A crash at any step leaves the old file or the new one whole, never a truncated one.
//   A symlink or a directory at the target is refused, never followed or replaced.
// * **Read after the chain is open, and every signature is verified again.** A file is bytes on a disk somebody can write to; the signature is
//   what makes an entry a founder's. An entry that fails is refused and reported, the rest are restored; a file that does not parse, is for
//   another network, or is over `MAX_FILE_BYTES` is refused whole. A refusal restores LESS, never more: a checkpoint only ever forbids a reorg.
// * **A restored held checkpoint comes back HELD** (`CheckpointStore::restore_held`), not through `receive_checkpoint`, whose retirement branch
//   would call it a newly received advisory once the chain has passed `R` (Story 4.4; DW-514).
//
// I-8: nothing here can touch a coin. It reads and writes one file of signed `(height, hash)` statements and a store of them.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use log::*;
use tari_common::configuration::Network;

use super::checkpoints::{
    Checkpoint,
    CheckpointPolicy,
    CheckpointStore,
    CheckpointWireError,
    MAX_CHECKPOINT_WIRE_BYTES,
    PendingInsert,
    StoreInsert,
    StoredCheckpoints,
};

const LOG_TARGET: &str = "c::consensus::checkpoint_file";

/// The file's name inside the node's data directory.
pub const FILE_NAME: &str = "founder_checkpoints.dat";

const MAGIC: &[u8; 8] = b"AGC-CKPT";
/// **Version 2 since Story 23.5** (hybrid records: a 64-byte key and a 7,920-byte signature a signer). A file an older build wrote (version 1:
/// Ed25519 records) is REFUSED WHOLE by its version, at ERROR, and nothing in it is trusted: its signatures could not verify under the hybrid
/// founder keys anyway. The operator submits a current checkpoint again; the next write replaces the old file.
const VERSION: u8 = 2;
/// `magic 8 | version 1 | network 1 | held u32 LE | pending u32 LE`.
const HEADER_BYTES: usize = 8 + 1 + 1 + 4 + 4;

/// The most the file may hold and still be read: a bound on what a start-up reads, whatever is on the disk. ⚠️ Since Story 23.5 a one-signer
/// checkpoint is 8,025 bytes (137 before), so this holds about 8,300 of them (about 2,090 with four signers each), against 14.55 years of binding
/// checkpoints (`launch-security.md` Part A): about one and a half a day. Past it the write is refused and the operator is told ("NOT SAVED").
/// The number is unchanged by Story 23.5, which may not move a limit D-846 did not rule (DW-1668).
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Where the file of the node whose data directory is `data_dir` lives. ⛔ Pass the node's `data_dir`, as `agc_state_dir_in` takes it.
pub fn path_in(data_dir: &Path) -> PathBuf {
    data_dir.join(FILE_NAME)
}

/// What a [`CheckpointFile::load`] did.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LoadReport {
    /// Held checkpoints put back (not counting any the store already had, such as the compiled list's).
    pub restored_held: usize,
    /// Pending checkpoints put back.
    pub restored_pending: usize,
    /// `(height, why)` of every stored checkpoint refused: a signature that no longer verifies, a key outside the founder set, a conflict with
    /// the compiled list, or no room in the pending set.
    pub refused: Vec<(u64, String)>,
    /// The whole file was refused (it did not parse, it is for another network, it is too large, or it is not a plain file).
    pub file_refused: Option<String>,
}

impl LoadReport {
    /// Did everything the file held come back?
    pub fn is_clean(&self) -> bool {
        self.refused.is_empty() && self.file_refused.is_none()
    }
}

/// The file of one node.
#[derive(Debug, Clone)]
pub struct CheckpointFile {
    path: PathBuf,
    network: Network,
}

impl CheckpointFile {
    /// The file in `data_dir` of a node on `network`. Nothing is created until the first [`save`](Self::save).
    pub fn in_data_dir(data_dir: &Path, network: Network) -> Self {
        Self { path: path_in(data_dir), network }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Writes `store`'s signed held and pending checkpoints, atomically, replacing the file.
    pub fn save(&self, store: &CheckpointStore) -> io::Result<()> {
        let bytes = encode(self.network, &store.stored())?;
        // Story 16.12: a refusal (a full disk) names the file; the kind is kept so a caller can still tell a full disk apart.
        write_atomic(&self.path, &bytes).map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", self.path.display())))
    }

    /// Puts back what the file holds, into `store`, verifying every signature against `policy`. **Call it after the chain is open.** A file
    /// that is not there is an empty report. An I/O error other than that is returned; the caller logs it and carries on with the compiled list.
    pub fn load(&self, policy: &CheckpointPolicy, store: &CheckpointStore) -> io::Result<LoadReport> {
        sweep_temp_files(&self.path);
        let mut report = LoadReport::default();
        let meta = match fs::symlink_metadata(&self.path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(report),
            Err(e) => return Err(e),
        };
        if !meta.is_file() {
            report.file_refused = Some(format!("{} is not a plain file (a symlink or a directory is never followed)", self.path.display()));
            return Ok(report);
        }
        if meta.len() > MAX_FILE_BYTES {
            report.file_refused = Some(format!("{} is {} bytes, over the {MAX_FILE_BYTES} this node reads", self.path.display(), meta.len()));
            return Ok(report);
        }
        let bytes = fs::read(&self.path)?;
        let stored = match decode(self.network, &bytes) {
            Ok(s) => s,
            Err(why) => {
                report.file_refused = Some(why);
                return Ok(report);
            },
        };
        for checkpoint in &stored.held {
            if let Err(why) = policy.verify(checkpoint) {
                report.refused.push((checkpoint.height, format!("held checkpoint: {why}")));
                continue;
            }
            match store.restore_held(checkpoint) {
                StoreInsert::Inserted => report.restored_held += 1,
                StoreInsert::AlreadyHeld => {},
                StoreInsert::Conflict => report.refused.push((
                    checkpoint.height,
                    "held checkpoint: a different block is already held at this height (the compiled-in list's)".to_string(),
                )),
            }
        }
        for checkpoint in &stored.pending {
            if let Err(why) = policy.precheck(checkpoint).and_then(|()| policy.verify(checkpoint)) {
                report.refused.push((checkpoint.height, format!("pending checkpoint: {why}")));
                continue;
            }
            match store.hold_pending(checkpoint) {
                PendingInsert::Inserted => report.restored_pending += 1,
                PendingInsert::Duplicate => {},
                PendingInsert::Full => report.refused.push((checkpoint.height, "pending checkpoint: the pending set is full".to_string())),
            }
        }
        // What was just put back is what the file holds: it is not a change to write.
        let _ = store.take_changed();
        Ok(report)
    }

    /// [`load`](Self::load), and every outcome said in the log: the node's start-up calls this. Never fails the start: a node whose file cannot be read
    /// carries on with the compiled-in list and the operator's resubmission, and says so at ERROR.
    pub fn load_and_log(&self, policy: &CheckpointPolicy, store: &CheckpointStore) -> LoadReport {
        match self.load(policy, store) {
            Ok(report) => {
                if let Some(why) = &report.file_refused {
                    error!(target: LOG_TARGET, "the founder checkpoint file was REFUSED whole and nothing was restored from it: {why}");
                }
                for (height, why) in &report.refused {
                    error!(target: LOG_TARGET, "a stored founder checkpoint at height {height} was REFUSED on load and is not held: {why}");
                }
                if report.restored_held > 0 || report.restored_pending > 0 {
                    info!(
                        target: LOG_TARGET,
                        "founder checkpoints restored from {}: {} held, {} pending",
                        self.path.display(), report.restored_held, report.restored_pending
                    );
                }
                report
            },
            Err(e) => {
                error!(
                    target: LOG_TARGET,
                    "the founder checkpoint file {} could not be read ({e}): this node starts with the compiled-in list only", self.path.display()
                );
                LoadReport { file_refused: Some(e.to_string()), ..LoadReport::default() }
            },
        }
    }
}

fn encode(network: Network, stored: &StoredCheckpoints) -> io::Result<Vec<u8>> {
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    out.push(VERSION);
    out.push(network.as_byte());
    for n in [stored.held.len(), stored.pending.len()] {
        out.extend_from_slice(&u32::try_from(n).map_err(|_| io::Error::other("too many founder checkpoints to write"))?.to_le_bytes());
    }
    for checkpoint in stored.held.iter().chain(stored.pending.iter()) {
        let wire = checkpoint.to_wire().map_err(|e| io::Error::other(e.to_string()))?;
        out.extend_from_slice(&u16::try_from(wire.len()).expect("bounded by MAX_CHECKPOINT_WIRE_BYTES").to_le_bytes());
        out.extend_from_slice(&wire);
    }
    if out.len() as u64 > MAX_FILE_BYTES {
        return Err(io::Error::other(format!("the founder checkpoint file would be {} bytes, over the {MAX_FILE_BYTES} this node reads back", out.len())));
    }
    Ok(out)
}

/// Strict: the exact length, every record's length in range, nothing after the last record.
fn decode(network: Network, bytes: &[u8]) -> Result<StoredCheckpoints, String> {
    if bytes.len() < HEADER_BYTES {
        return Err(format!("{} bytes, fewer than the {HEADER_BYTES}-byte header", bytes.len()));
    }
    if &bytes[..8] != MAGIC {
        return Err("not a founder checkpoint file (bad magic)".to_string());
    }
    if bytes[8] != VERSION {
        return Err(format!("version {} (this node reads version {VERSION})", bytes[8]));
    }
    if bytes[9] != network.as_byte() {
        return Err(format!("written for network byte {} but this node is {network:?} (byte {})", bytes[9], network.as_byte()));
    }
    let held = u32::from_le_bytes(bytes[10..14].try_into().expect("4 bytes")) as usize;
    let pending = u32::from_le_bytes(bytes[14..18].try_into().expect("4 bytes")) as usize;
    let mut rest = &bytes[HEADER_BYTES..];
    let mut records = Vec::new();
    // Each record is at least 2 + the wire header, so a count the remaining bytes cannot hold is refused before anything is allocated.
    let total = held.checked_add(pending).ok_or("record counts overflow")?;
    if total > rest.len() / (2 + super::checkpoints::CHECKPOINT_WIRE_HEADER_BYTES) {
        return Err(format!("the header names {total} records but {} bytes cannot hold them", rest.len()));
    }
    for index in 0..total {
        if rest.len() < 2 {
            return Err(format!("record {index} is cut short"));
        }
        let len = usize::from(u16::from_le_bytes([rest[0], rest[1]]));
        rest = &rest[2..];
        if len > MAX_CHECKPOINT_WIRE_BYTES || len > rest.len() {
            return Err(format!("record {index} claims {len} bytes ({} remain)", rest.len()));
        }
        let checkpoint = Checkpoint::from_wire(&rest[..len]).map_err(|e: CheckpointWireError| format!("record {index}: {e}"))?;
        records.push(checkpoint);
        rest = &rest[len..];
    }
    if !rest.is_empty() {
        return Err(format!("{} bytes follow the last record", rest.len()));
    }
    let pending_records = records.split_off(held);
    Ok(StoredCheckpoints { held: records, pending: pending_records })
}

/// The steps of an atomic write, in order. In tests a step can be made to fail (a simulated crash).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WriteStep {
    TempCreated,
    Written,
    Synced,
}

#[cfg(test)]
thread_local! {
    static FAIL_AT: std::cell::Cell<Option<WriteStep>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn step(step: WriteStep) -> io::Result<()> {
    if FAIL_AT.with(|f| f.get()) == Some(step) {
        return Err(io::Error::other(format!("simulated crash after {step:?}")));
    }
    Ok(())
}

#[cfg(not(test))]
#[inline(always)]
fn step(_step: WriteStep) -> io::Result<()> {
    Ok(())
}

/// **Tests only:** make the next write fail right after the named step (`TempCreated`, `Written` or `Synced`), as a crash there would; `None` clears it.
#[cfg(test)]
pub(crate) fn fail_at_for_test(step: Option<&str>) {
    FAIL_AT.with(|f| {
        f.set(step.map(|s| match s {
            "TempCreated" => WriteStep::TempCreated,
            "Written" => WriteStep::Written,
            "Synced" => WriteStep::Synced,
            other => panic!("no write step called {other}"),
        }))
    });
}

/// A name for the temp file: same directory (so the rename is atomic), hidden, unique per process and call.
fn temp_path_for(path: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    path.with_file_name(format!(".{FILE_NAME}.{}.{}.tmp", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed)))
}

/// Best effort: a crash between creating a temp file and renaming it leaves one behind. They hold nothing the file does not.
fn sweep_temp_files(path: &Path) {
    let (Some(dir), Some(name)) = (path.parent(), path.file_name().and_then(|n| n.to_str())) else {
        return;
    };
    let prefix = format!(".{name}.");
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let file_name = entry.file_name();
        let Some(file_name) = file_name.to_str() else {
            continue;
        };
        if file_name.starts_with(&prefix) && file_name.ends_with(".tmp") && entry.file_type().is_ok_and(|t| t.is_file()) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn write_atomic(path: &Path, contents: &[u8]) -> io::Result<()> {
    // A symlink (even a dangling one) or a directory at the path is refused, never followed or replaced.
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
        // `create_new` is `O_CREAT | O_EXCL`: it fails on any existing name, a symlink included, so the temp file is never somebody else's.
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = options.open(&tmp)?;
        step(WriteStep::TempCreated)?;
        file.write_all(contents)?;
        step(WriteStep::Written)?;
        file.sync_all()?;
        step(WriteStep::Synced)?;
        drop(file);
        // The COMMIT POINT: once the rename succeeded the new file is in place, so what follows is best effort.
        fs::rename(&tmp, path)?;
        #[cfg(unix)]
        if let Some(dir) = path.parent() {
            let dir = if dir.as_os_str().is_empty() { Path::new(".") } else { dir };
            if let Err(e) = fs::File::open(dir).and_then(|d| d.sync_all()) {
                debug!(target: LOG_TARGET, "could not fsync the directory after the commit (ignored): {e}");
            }
        }
        Ok(())
    })();
    if result.is_err() {
        // A real crash would leave the temp file (the next load sweeps it); a failure that we survive does not.
        #[cfg(test)]
        let crashed = FAIL_AT.with(|f| f.get()).is_some();
        #[cfg(not(test))]
        let crashed = false;
        if !crashed {
            let _ = fs::remove_file(&tmp);
        }
    }
    result
}
