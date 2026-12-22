// Copyright 2026. The AggoraCoin Project
//
// Story 2.6d, DW-166 (D-81 §7): **the poison marker must not live only in the store it is marking.**
//
// `poison()` used to write the durable marker (DW-127) into the very LMDB environment that may be faulty. If that write failed,
// only a log line remained and a restart opened UNMARKED over the store that caused the poison. The marker's whole purpose is
// to survive the thing that set it, so it now has a second home: **a sidecar file next to the environment's data, written
// before the store marker is tried** (the in-memory poison, then this file, then the store row), by a different mechanism (a
// plain file, written to a temporary name, `fsync`ed, renamed over the final name, and the directory `fsync`ed), so an LMDB
// failure (a full map, a failed transaction, a corrupt page) cannot take it down with the row.
//
// What it is **not**: it is not a second source of truth about the chain, it holds no consensus data, and it is read only as a
// yes/no with a reason. Opening a store over a present sidecar is refused (`AgcStateError::DurablyPoisoned`) whether or not the
// store itself still carries its marker; only `repair_rewind`, naming a height, removes it (after the store passes the alignment
// check), exactly like the row. A resync from scratch deletes the whole directory and so the sidecar, which is correct: a fresh
// store is not poisoned.
use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};

/// The sidecar's file name inside a store's directory.
pub const SIDECAR_FILE_NAME: &str = "agc_state.poisoned";

const MAGIC: &str = "AGC-POISON-1";

/// What the sidecar records: why, and where the chain index was (if the writer knew).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PoisonNote {
    pub magic: String,
    pub reason: String,
    pub tip_height: Option<u64>,
}

impl PoisonNote {
    /// The reason in one line, as the open refuses with it (the same shape as the store marker's).
    pub fn describe(&self) -> String {
        match self.tip_height {
            Some(h) => format!("{} (the chain index was at height {h})", self.reason),
            None => self.reason.clone(),
        }
    }
}

/// A poison marker file, beside a store.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoisonSidecar {
    path: PathBuf,
}

impl PoisonSidecar {
    /// The sidecar of the store whose environment lives in `store_dir`: a file in that directory, **not** a row of the
    /// environment.
    pub fn in_dir(store_dir: impl AsRef<Path>) -> Self {
        PoisonSidecar { path: store_dir.as_ref().join(SIDECAR_FILE_NAME) }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `Ok(Some(_))` if the sidecar is present. **A sidecar that cannot be read is still a sidecar**: the store is not opened
    /// over it, and the note says it was unreadable.
    pub fn read(&self) -> io::Result<Option<PoisonNote>> {
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => {
                return Ok(Some(PoisonNote {
                    magic: MAGIC.into(),
                    reason: format!("the poison sidecar {} is present and unreadable ({e})", self.path.display()),
                    tip_height: None,
                }))
            },
        };
        Ok(Some(serde_json::from_slice(&bytes).unwrap_or_else(|e| PoisonNote {
            magic: MAGIC.into(),
            reason: format!("the poison sidecar {} is present and unparseable ({e})", self.path.display()),
            tip_height: None,
        })))
    }

    /// Writes the note durably: a temporary file, `fsync`, rename over the final name, `fsync` of the directory. **The first
    /// reason wins**: an existing sidecar is left as it is (a later fault does not rewrite why the first one happened).
    pub fn write(&self, reason: &str, tip_height: Option<u64>) -> io::Result<()> {
        if self.path.exists() {
            return Ok(());
        }
        let note = PoisonNote { magic: MAGIC.into(), reason: reason.to_string(), tip_height };
        let bytes = serde_json::to_vec_pretty(&note).map_err(io::Error::other)?;
        let dir = self.path.parent().ok_or_else(|| io::Error::other("the sidecar has no directory"))?;
        let tmp = dir.join(format!("{SIDECAR_FILE_NAME}.tmp"));
        // Story 16.12: a refusal (a full disk) names the file, keeps its kind, and leaves no temporary file; the first reason, if any, is
        // never touched because the final name is reached only by the rename below.
        let named = |e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", self.path.display()));
        let written = (|| {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(named(e));
        }
        fs::rename(&tmp, &self.path).map_err(named)?;
        sync_dir(dir)
    }

    /// Removes the sidecar (idempotent). Called only by the operator's repair, after the store passes its alignment check.
    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => {},
            Err(e) if e.kind() == io::ErrorKind::NotFound => {},
            Err(e) => return Err(e),
        }
        match self.path.parent() {
            Some(dir) => sync_dir(dir),
            None => Ok(()),
        }
    }
}

#[cfg(unix)]
fn sync_dir(dir: &Path) -> io::Result<()> {
    fs::File::open(dir)?.sync_all()
}

#[cfg(not(unix))]
fn sync_dir(_dir: &Path) -> io::Result<()> {
    Ok(())
}

/// Reads the sidecar of the AGC state stored in `store_dir` **without opening the store**: how a node's start-up and its
/// readiness report learn that the chain state is poisoned (DW-165).
pub fn poison_note_in(store_dir: impl AsRef<Path>) -> io::Result<Option<PoisonNote>> {
    PoisonSidecar::in_dir(store_dir).read()
}

// ---- Story 2.6p: the STUCK note ---------------------------------------------------------------------------------------------
//
// A node that cannot follow the heaviest chain (D-62 section 2) holds that fact only in memory (`AgcChainState::stuck`), and the
// operator's resync is an OFFLINE command: it runs while the node is stopped and could not otherwise tell a stuck node from a
// healthy one. So the engine also writes this note, beside the store, when it raises the report, and removes it when the report
// clears or a repair succeeds. Like the poison sidecar it is a plain file, it holds no consensus data, and nothing consensus reads
// it: it only lets the command refuse a node that is NOT stuck, and name the highest height a resync may target.
//
// Review (follow-up pass): the note carries the WHOLE report, including the work the node must reach, and the engine restores the
// report from it when it opens. Otherwise a restart forgot the report, nothing could clear the note again, and a node that later
// caught up on its own kept a note that told the offline command it was still stuck.

/// The stuck note's file name inside a store's directory.
pub const STUCK_FILE_NAME: &str = "agc_state.stuck";

const STUCK_MAGIC: &str = "AGC-STUCK-1";

/// What the stuck note records.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StuckNote {
    pub magic: String,
    /// This node's tip when it refused.
    pub tip_height: u64,
    /// The fork point of the branch it could not follow: a resync must rewind to this height or below.
    pub fork_height: u64,
    /// The last authenticated block of the refused branch.
    pub branch_tip_height: u64,
    /// The lowest rewind target the node could have used (the root window's retention floor) when it refused.
    pub floor: u64,
    /// The refusal itself, rendered.
    pub reason: String,
    /// How many blocks the refused branch held.
    pub branch_len: u64,
    /// How many refusals of this kind there had been when the note was written.
    pub refusals: u64,
    /// The work above the fork point of the refused branch: what this node's own chain must reach before it is no longer stuck.
    pub branch_work: u128,
    /// The header hash of the last authenticated block of the refused branch.
    pub branch_tip_hash: [u8; 32],
    /// The hash of the fork point (the chain it forks from must still be this node's, or the report stays).
    pub fork_hash: [u8; 32],
}

impl StuckNote {
    pub fn new(tip_height: u64, fork_height: u64, branch_tip_height: u64, floor: u64, reason: &str) -> Self {
        StuckNote {
            magic: STUCK_MAGIC.into(),
            tip_height,
            fork_height,
            branch_tip_height,
            floor,
            reason: reason.into(),
            branch_len: 0,
            refusals: 0,
            branch_work: 0,
            branch_tip_hash: [0u8; 32],
            fork_hash: [0u8; 32],
        }
    }
}

/// The stuck note of the store whose environment lives in a directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StuckSidecar {
    path: PathBuf,
}

impl StuckSidecar {
    pub fn in_dir(store_dir: impl AsRef<Path>) -> Self {
        StuckSidecar { path: store_dir.as_ref().join(STUCK_FILE_NAME) }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// `Ok(None)` if absent; `Err` if present and unreadable or unparseable (the caller must not treat that as "not stuck").
    pub fn read(&self) -> io::Result<Option<StuckNote>> {
        let bytes = match fs::read(&self.path) {
            Ok(b) => b,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        };
        let note: StuckNote = serde_json::from_slice(&bytes).map_err(io::Error::other)?;
        if note.magic != STUCK_MAGIC {
            return Err(io::Error::other(format!("the stuck note {} has the wrong magic {:?}", self.path.display(), note.magic)));
        }
        Ok(Some(note))
    }

    /// Writes the note durably (temporary file, `fsync`, rename, directory `fsync`), replacing an older one: the newest refusal is
    /// the one the operator must act on.
    pub fn write(&self, note: &StuckNote) -> io::Result<()> {
        let bytes = serde_json::to_vec_pretty(note).map_err(io::Error::other)?;
        let dir = self.path.parent().ok_or_else(|| io::Error::other("the stuck note has no directory"))?;
        let tmp = dir.join(format!("{STUCK_FILE_NAME}.tmp"));
        // Story 16.12: a refusal (a full disk) names the file, keeps its kind, and leaves no temporary file; the first reason, if any, is
        // never touched because the final name is reached only by the rename below.
        let named = |e: io::Error| io::Error::new(e.kind(), format!("{}: {e}", self.path.display()));
        let written = (|| {
            let mut f = fs::File::create(&tmp)?;
            f.write_all(&bytes)?;
            f.sync_all()
        })();
        if let Err(e) = written {
            let _ = fs::remove_file(&tmp);
            return Err(named(e));
        }
        fs::rename(&tmp, &self.path).map_err(named)?;
        sync_dir(dir)
    }

    /// Removes the note (idempotent).
    pub fn clear(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Ok(()) => {},
            Err(e) if e.kind() == io::ErrorKind::NotFound => {},
            Err(e) => return Err(e),
        }
        match self.path.parent() {
            Some(dir) => sync_dir(dir),
            None => Ok(()),
        }
    }
}

/// Reads the stuck note of the AGC state stored in `store_dir` without opening the store.
pub fn stuck_note_in(store_dir: impl AsRef<Path>) -> io::Result<Option<StuckNote>> {
    StuckSidecar::in_dir(store_dir).read()
}
