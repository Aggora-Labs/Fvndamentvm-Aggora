// Copyright 2026. The AggoraCoin Project
//
// Story 2.6j (D-105): **the bytes a node serves to a syncing peer.**
//
// The engine (`agc_state`) keeps a chain INDEX, not blocks: after a block is applied its bytes are gone, and `reorg_or_restore`
// says in so many words that the CALLER owns the old branch's blocks. A node that answers a peer's `sync_blocks` therefore needs
// the bytes somewhere. This is that place, and it is deliberately NOT the chain state:
//
// - It is a **cache of what the engine accepted**, written by the host's thread after the engine's own atomic commit and never
//   before it. The engine's environment (`<data_dir>/agc_state`) stays the one authoritative environment (the authority statement
//   at the top of `chain_model_driver`); a block store behind it is a derived copy, so there is no second source of truth to keep
//   atomic, and DW-226's crash question does not arise: if the process dies between the commit and the copy the block is simply
//   not served until the node next applies that height, and a peer asks someone else.
// - **A served block is checked against the chain index at the moment it is read** (the host compares its HEADER's hash to the
//   engine's record), so a stale copy, or one whose header is damaged, is never served as the chain's block. ⚠️ The body is not
//   re-checked on read: a copy whose header is intact and whose body is damaged on disk IS served, and the requester's engine
//   refuses it (the header commits to the body through `body_root`), so damage costs the requester one download, never a wrong
//   chain.
// - One file per height under `<data_dir>/agc_blocks`, written through a temporary name and renamed, so a reader never sees half a
//   block. Nothing here is consensus; nothing reads it but the host.
//
// **Story 6.4 (D-224): a node that opts in (`prune_proofs`) keeps, below its rewind floor, a PRUNED RECORD in place of the block
// (`blocks::agc_block::pruned`): the header, the coinbase, each payment's 32 B id and its statement (239 B, or 1,039 B behind a trailer; 266 B before Story 24.7a), and the extension lists; the
// 512 B proofs are gone. It lives in `<height>.agcpruned`, a different name from a block's `<height>.agcblock`, so the two can never be
// mistaken for each other: `get` returns a block or nothing, and only `get_kept` says which of block, record or nothing is there. The
// record is written and made durable BEFORE the block's file is removed, so a kill leaves the block, the record or both, never neither.
// Which heights to prune is the host's rule (`prune_kept_blocks`, below `rewind_floor()`); this store knows no chain.**
//
// **Story 2.10 (D-115, DW-304): write-ahead.** The copy used to be written AFTER the engine's commit, so a kill between the two left
// an engine record with no file. Now the host STAGES the block (`<height>.staged`, or `h-<hash>.staged` for a reorg's branch: fsynced,
// directory fsynced) BEFORE the engine commits, and PROMOTES it (a rename into the final name) after. A kill between leaves an extra
// file and no hole; startup adopts a staged file only when its header hash equals the chain index's record, and drops the rest.
use std::{
    collections::BTreeMap,
    io,
    path::{Path, PathBuf},
};

/// Where block bytes are kept: in memory (tests, and a node that has no directory) or one file per height.
#[derive(Debug)]
pub enum KeptBlockStore {
    Memory { blocks: BTreeMap<u64, Vec<u8>>, staged: BTreeMap<String, Vec<u8>>, pruned: BTreeMap<u64, Vec<u8>> },
    Directory(PathBuf),
}

/// **Story 6.4: what is kept at a height.** A node that prunes keeps a [`crate::blocks::agc_block::pruned`] record in place of the block
/// below its floor, under a different file name, so the two can never be mistaken for each other: [`KeptBlockStore::get`] returns a
/// block's bytes or nothing, and only [`KeptBlockStore::get_kept`] says which of the three this is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kept {
    /// The whole block, proofs included.
    Full(Vec<u8>),
    /// A pruned record: no proofs. Never a block.
    Pruned(Vec<u8>),
    Absent,
}

/// What a staged block is filed under: a single block's height (`Apply`), or its hash (a reorg's branch, whose heights may be
/// taken by the old branch's copies until the engine has committed).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StageKey {
    Height(u64),
    Hash([u8; 32]),
}

impl StageKey {
    fn stem(&self) -> String {
        match self {
            StageKey::Height(h) => format!("{h:020}"),
            StageKey::Hash(hash) => {
                let mut s = String::from("h-");
                for b in hash {
                    s.push_str(&format!("{b:02x}"));
                }
                s
            },
        }
    }
}

/// **Story 2.10 (D-115): a deterministic kill point**, for the tests that prove the write-ahead holds. It exists ONLY in a build with
/// the `failpoints` feature or under `cfg(test)`; in every other build [`Failpoint::hit`] is an empty function and the type holds
/// nothing, so no consensus build can carry one. Armed once, at the host's start (`AGC_FAILPOINT=<name>[:<nth hit>]`, LocalNet only).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailpointName {
    AfterStage,
    AfterEngineCommit,
    AfterRenameBeforeDirsync,
    MidReorgAfterCommit,
    MidReorgAfterTruncate,
    /// Story 12.28: inside the kept-block recovery (a panic there must still fire the fatal signal).
    InKeptBlockRecovery,
}

/// See [`FailpointName`].
#[derive(Clone, Debug, Default)]
pub struct Failpoint {
    #[cfg(any(test, feature = "failpoints"))]
    armed: Option<(FailpointName, u32)>,
    #[cfg(any(test, feature = "failpoints"))]
    hits: std::cell::Cell<u32>,
}

#[cfg(any(test, feature = "failpoints"))]
impl Failpoint {
    /// Dies at the `nth` (1-based) time `name` is reached.
    pub fn armed(name: FailpointName, nth: u32) -> Self {
        assert!(nth >= 1, "a kill point fires at a hit counted from 1");
        Failpoint { armed: Some((name, nth)), hits: std::cell::Cell::new(0) }
    }

    /// `AGC_FAILPOINT=<name>[:<nth>]`, read once. An unknown name is an error, never silently ignored.
    pub fn from_env() -> Result<Self, String> {
        Self::parse(std::env::var("AGC_FAILPOINT").ok().as_deref())
    }

    /// The value of `AGC_FAILPOINT` (`None`: unset), parsed as [`Failpoint::from_env`] parses it.
    pub fn parse(v: Option<&str>) -> Result<Self, String> {
        let Some(v) = v else { return Ok(Self::default()) };
        if v.is_empty() {
            return Ok(Self::default());
        }
        let (name, nth) = match v.split_once(':') {
            Some((n, k)) => match k.parse::<u32>().map_err(|e| format!("AGC_FAILPOINT count {k:?}: {e}"))? {
                0 => return Err("AGC_FAILPOINT count 0: a kill point fires at a hit counted from 1".into()),
                k => (n, k),
            },
            None => (v, 1),
        };
        let name = match name {
            "after_stage" => FailpointName::AfterStage,
            "after_engine_commit" => FailpointName::AfterEngineCommit,
            "after_rename_before_dirsync" => FailpointName::AfterRenameBeforeDirsync,
            "mid_reorg_after_commit" => FailpointName::MidReorgAfterCommit,
            "mid_reorg_after_truncate" => FailpointName::MidReorgAfterTruncate,
            "in_kept_block_recovery" => FailpointName::InKeptBlockRecovery,
            other => return Err(format!("AGC_FAILPOINT names no kill point: {other:?}")),
        };
        Ok(Self::armed(name, nth))
    }

    /// The armed point and the hit it fires on, if any.
    pub fn armed_point(&self) -> Option<(FailpointName, u32)> {
        self.armed
    }

    /// Whether any kill point is armed.
    pub fn is_armed(&self) -> bool {
        self.armed.is_some()
    }
}

impl Failpoint {
    /// The process dies HERE (`abort`: no destructor, no flush, what a SIGKILL leaves on disk), if this is the armed point's armed hit.
    /// Under `cfg(test)` the host thread panics instead, so the test can restart a host. ⚠️ A panic UNWINDS: the host thread's
    /// destructors (the LMDB environment, the store handles) do run. Every write this story orders is already fsynced or not yet
    /// made at each point, so the files a test then reads are the ones a SIGKILL leaves, but the process-level kill is shown only by
    /// the live test (`agc_live.py restart`).
    #[inline]
    pub fn hit(&self, name: FailpointName) {
        #[cfg(any(test, feature = "failpoints"))]
        if let Some((armed, nth)) = self.armed {
            if armed == name {
                let seen = self.hits.get() + 1;
                self.hits.set(seen);
                if seen == nth {
                    log::error!(target: "agc::host", "FAILPOINT {name:?}: dying here on purpose (Story 2.10 test build)");
                    #[cfg(test)]
                    panic!("failpoint {name:?}");
                    #[cfg(not(test))]
                    std::process::abort();
                }
            }
        }
        #[cfg(not(any(test, feature = "failpoints")))]
        let _ = name;
    }
}

/// Writes `bytes` to `tmp` and fsyncs it. **On any failure the temporary file is removed** (Story 16.12): a full disk leaves no `.tmp` behind and
/// the final name, which is only ever reached by a rename after this succeeds, is never touched.
fn write_synced(tmp: &Path, bytes: &[u8]) -> io::Result<()> {
    use std::io::Write;
    let written = (|| {
        let mut f = std::fs::File::create(tmp)?;
        f.write_all(bytes)?;
        f.sync_all()
    })();
    if written.is_err() {
        let _ = std::fs::remove_file(tmp);
    }
    written
}

/// How a host logs a kept-block store error: a full disk (`ENOSPC`, `EDQUOT`, `EFBIG`, by OS code) carries the stable token
/// `AGC_STORAGE_DISK_FULL`, so the runbook and an alert match it (Story 16.12).
pub fn describe_io_error(e: &io::Error) -> String {
    if crate::chain_storage::kv::io_error_is_disk_full(e) {
        format!("{}: {e}", crate::chain_storage::kv::DISK_FULL_TOKEN)
    } else {
        e.to_string()
    }
}

impl KeptBlockStore {
    pub fn in_memory() -> Self {
        KeptBlockStore::Memory { blocks: BTreeMap::new(), staged: BTreeMap::new(), pruned: BTreeMap::new() }
    }

    /// `<data_dir>/agc_blocks`, beside `agc_state` and the legacy `db`. Created if absent.
    pub fn in_directory(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        std::fs::create_dir_all(&path)?;
        // DW-245: a `.tmp` is a `put` that never reached its rename (a crash). It is never read, and it is garbage.
        // Best effort: an entry that cannot be read is skipped, so the sweep can never turn a disk store into a memory one.
        for entry in std::fs::read_dir(&path)?.filter_map(Result::ok) {
            if entry.file_name().to_str().is_some_and(|n| n.ends_with(".tmp")) && entry.file_type().is_ok_and(|t| t.is_file()) {
                // A stale `.tmp` that cannot be removed is never read; it must not stop the node from opening its store.
                if let Err(e) = std::fs::remove_file(entry.path()) {
                    log::warn!(target: "agc::host", "could not remove the stale {:?}: {e}", entry.path());
                }
            }
        }
        Ok(KeptBlockStore::Directory(path))
    }

    /// Whether no block is kept at any height.
    pub fn is_empty(&self) -> io::Result<bool> {
        match self {
            KeptBlockStore::Memory { blocks, pruned, .. } => Ok(blocks.is_empty() && pruned.is_empty()),
            KeptBlockStore::Directory(dir) => {
                for entry in std::fs::read_dir(dir)? {
                    if entry?.file_name().to_str().is_some_and(|n| n.ends_with(".agcblock") || n.ends_with(".agcpruned")) {
                        return Ok(false);
                    }
                }
                Ok(true)
            },
        }
    }

    /// The directory of the store: `<data_dir>/agc_blocks`.
    pub fn dir_in(data_dir: &Path) -> PathBuf {
        data_dir.join("agc_blocks")
    }

    fn file(dir: &Path, height: u64) -> PathBuf {
        dir.join(format!("{height:020}.agcblock"))
    }

    /// Story 6.4: a pruned record's file. A different extension from a block's, so a record is never read as a block.
    fn pruned_file(dir: &Path, height: u64) -> PathBuf {
        dir.join(format!("{height:020}.agcpruned"))
    }

    /// Keeps `bytes` as the block at `height`, replacing whatever was there.
    pub fn put(&mut self, height: u64, bytes: &[u8]) -> io::Result<()> {
        match self {
            KeptBlockStore::Memory { blocks, pruned, .. } => {
                blocks.insert(height, bytes.to_vec());
                pruned.remove(&height);
                Ok(())
            },
            KeptBlockStore::Directory(dir) => {
                let target = Self::file(dir, height);
                let tmp = dir.join(format!("{height:020}.tmp"));
                // DW-245: the bytes reach the disk BEFORE the name does, and the name reaches the disk before `put` returns. Without
                // the first a power cut can leave the final name on a zero-length file; without the second, no file at all.
                write_synced(&tmp, bytes)?;
                std::fs::rename(&tmp, &target)?;
                // A directory can be opened and synced on Unix only; elsewhere the rename's durability is the platform's.
                #[cfg(unix)]
                std::fs::File::open(&*dir)?.sync_all()?;
                // Story 6.4: a block kept at a height supersedes a pruned record of it (a block is never pruned at a height a reorg can reach,
                // so this is a defence).
                remove_if_present(&Self::pruned_file(dir, height))?;
                Ok(())
            },
        }
    }

    fn staged_file(dir: &Path, key: &StageKey) -> PathBuf {
        dir.join(format!("{}.staged", key.stem()))
    }

    /// **Write-ahead (Story 2.10).** Stages `bytes` under `key`: the bytes reach the disk, then the name, then the name's directory
    /// entry. The final copy at any height is never touched, so a reorg's restore still finds the old branch's bodies.
    pub fn stage(&mut self, key: StageKey, bytes: &[u8]) -> io::Result<()> {
        match self {
            KeptBlockStore::Memory { staged, .. } => {
                staged.insert(key.stem(), bytes.to_vec());
                Ok(())
            },
            KeptBlockStore::Directory(dir) => {
                let target = Self::staged_file(dir, &key);
                let tmp = dir.join(format!("{}.tmp", key.stem()));
                write_synced(&tmp, bytes)?;
                std::fs::rename(&tmp, &target)?;
                #[cfg(unix)]
                std::fs::File::open(&*dir)?.sync_all()?;
                Ok(())
            },
        }
    }

    /// The staged bytes under `key`, if any.
    pub fn get_staged(&self, key: &StageKey) -> io::Result<Option<Vec<u8>>> {
        match self {
            KeptBlockStore::Memory { staged, .. } => Ok(staged.get(&key.stem()).cloned()),
            KeptBlockStore::Directory(dir) => match std::fs::read(Self::staged_file(dir, key)) {
                Ok(b) => Ok(Some(b)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e),
            },
        }
    }

    /// **Promotes** the staged block under `key` to the final copy at `height`: a rename (replacing whatever was there), then the
    /// directory sync. The bytes were made durable when they were staged. A kill between the rename and the sync leaves the final
    /// name or the staged one, never neither.
    pub fn promote(&mut self, key: StageKey, height: u64, fp: &Failpoint) -> io::Result<()> {
        match self {
            KeptBlockStore::Memory { blocks, staged, pruned } => {
                let bytes = staged.remove(&key.stem()).ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "nothing staged"))?;
                blocks.insert(height, bytes);
                pruned.remove(&height);
                Ok(())
            },
            KeptBlockStore::Directory(dir) => {
                std::fs::rename(Self::staged_file(dir, &key), Self::file(dir, height))?;
                fp.hit(FailpointName::AfterRenameBeforeDirsync);
                #[cfg(unix)]
                std::fs::File::open(&*dir)?.sync_all()?;
                remove_if_present(&Self::pruned_file(dir, height))?;
                Ok(())
            },
        }
    }

    /// Deletes the staged block under `key` (the engine refused it, or it lost a fork). Absent is fine.
    pub fn discard(&mut self, key: StageKey) -> io::Result<()> {
        match self {
            KeptBlockStore::Memory { staged, .. } => {
                staged.remove(&key.stem());
                Ok(())
            },
            KeptBlockStore::Directory(dir) => match std::fs::remove_file(Self::staged_file(dir, &key)) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
                Err(e) => Err(e),
            },
        }
    }

    /// Deletes EVERY staged block (startup, after adoption: what is left matched no chain-index record). Returns how many.
    pub fn discard_all_staged(&mut self) -> io::Result<usize> {
        match self {
            KeptBlockStore::Memory { staged, .. } => {
                let n = staged.len();
                staged.clear();
                Ok(n)
            },
            KeptBlockStore::Directory(dir) => {
                // Best effort: one entry that cannot be read or removed is logged and skipped, never an abort of the sweep.
                let mut n = 0;
                for entry in std::fs::read_dir(&*dir)?.filter_map(|e| match e {
                    Ok(e) => Some(e),
                    Err(e) => {
                        log::warn!(target: "agc::host", "could not read a directory entry while sweeping staged blocks: {e}");
                        None
                    },
                }) {
                    if entry.file_name().to_str().is_some_and(|name| name.ends_with(".staged")) {
                        match std::fs::remove_file(entry.path()) {
                            Ok(()) => n += 1,
                            Err(e) => log::warn!(target: "agc::host", "could not remove the staged block {:?}: {e}", entry.path()),
                        }
                    }
                }
                Ok(n)
            },
        }
    }

    /// The **block** kept for `height`, if any: a whole block's bytes, never a pruned record (a pruned height answers `None`, "not held").
    pub fn get(&self, height: u64) -> io::Result<Option<Vec<u8>>> {
        match self {
            KeptBlockStore::Memory { blocks, .. } => Ok(blocks.get(&height).cloned()),
            KeptBlockStore::Directory(dir) => match std::fs::read(Self::file(dir, height)) {
                Ok(b) => Ok(Some(b)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e),
            },
        }
    }

    /// The first `len` bytes of the block kept for `height` (all of it if it is shorter), for a reader that wants the header alone. A whole block
    /// only, as [`get`](Self::get). The file carries no checksum of its own: what is read is checked against the chain index, header by header.
    pub fn get_front(&self, height: u64, len: usize) -> io::Result<Option<Vec<u8>>> {
        use std::io::Read;
        match self {
            KeptBlockStore::Memory { blocks, .. } => Ok(blocks.get(&height).map(|b| b[..b.len().min(len)].to_vec())),
            KeptBlockStore::Directory(dir) => match std::fs::File::open(Self::file(dir, height)) {
                Ok(f) => {
                    let mut front = Vec::new();
                    f.take(len as u64).read_to_end(&mut front)?;
                    Ok(Some(front))
                },
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(e) => Err(e),
            },
        }
    }

    /// **Story 6.4: what is kept for `height`**, and which kind it is. A whole block wins if both exist (a prune that died between writing
    /// the record and removing the block leaves both; the block is the superset, and the next prune finishes the job).
    pub fn get_kept(&self, height: u64) -> io::Result<Kept> {
        if let Some(bytes) = self.get(height)? {
            return Ok(Kept::Full(bytes));
        }
        match self {
            KeptBlockStore::Memory { pruned, .. } => Ok(pruned.get(&height).cloned().map_or(Kept::Absent, Kept::Pruned)),
            KeptBlockStore::Directory(dir) => match std::fs::read(Self::pruned_file(dir, height)) {
                Ok(b) => Ok(Kept::Pruned(b)),
                Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Kept::Absent),
                Err(e) => Err(e),
            },
        }
    }

    /// **Story 6.4: replaces the block kept at `height` with its pruned record.** The record reaches the disk (bytes, then name, then the
    /// directory entry) BEFORE the block's file is removed, so a kill at any point leaves the block, the record, or both, never neither.
    /// Idempotent. The caller owns the rule that `height` is below the floor; this store does not know the chain.
    pub fn replace_with_pruned(&mut self, height: u64, record: &[u8]) -> io::Result<()> {
        match self {
            KeptBlockStore::Memory { blocks, pruned, .. } => {
                pruned.insert(height, record.to_vec());
                blocks.remove(&height);
                Ok(())
            },
            KeptBlockStore::Directory(dir) => {
                let target = Self::pruned_file(dir, height);
                let tmp = dir.join(format!("{height:020}.tmp"));
                write_synced(&tmp, record)?;
                std::fs::rename(&tmp, &target)?;
                #[cfg(unix)]
                std::fs::File::open(&*dir)?.sync_all()?;
                remove_if_present(&Self::file(dir, height))?;
                #[cfg(unix)]
                std::fs::File::open(&*dir)?.sync_all()?;
                Ok(())
            },
        }
    }

    /// **Story 6.4: whether any height holds a pruned record.** A node that holds one cannot serve the whole block at that height, whatever its
    /// policy now says (a node that pruned and was then restarted without `prune_proofs` still answers "pruned below F", not "I do not hold it").
    pub fn has_pruned_records(&self) -> io::Result<bool> {
        match self {
            KeptBlockStore::Memory { pruned, .. } => Ok(!pruned.is_empty()),
            KeptBlockStore::Directory(dir) => {
                for entry in std::fs::read_dir(dir)? {
                    if entry?.file_name().to_str().is_some_and(|n| n.ends_with(".agcpruned")) {
                        return Ok(true);
                    }
                }
                Ok(false)
            },
        }
    }

    /// **Story 6.4:** the lowest height that still holds a WHOLE block (what a prune has yet to reach), if any. One listing of the directory.
    pub fn lowest_full_height(&self) -> io::Result<Option<u64>> {
        match self {
            KeptBlockStore::Memory { blocks, .. } => Ok(blocks.keys().next().copied()),
            KeptBlockStore::Directory(dir) => {
                let mut lowest: Option<u64> = None;
                for entry in std::fs::read_dir(dir)? {
                    let entry = entry?;
                    let name = entry.file_name();
                    let Some(stem) = name.to_str().and_then(|n| n.strip_suffix(".agcblock")) else { continue };
                    if let Ok(h) = stem.parse::<u64>() {
                        lowest = Some(lowest.map_or(h, |l| l.min(h)));
                    }
                }
                Ok(lowest)
            },
        }
    }

    /// Forgets every height above `tip` (a reorg to a shorter chain, or a rewind): blocks and pruned records alike.
    pub fn truncate_above(&mut self, tip: u64) -> io::Result<()> {
        match self {
            KeptBlockStore::Memory { blocks, pruned, .. } => {
                let _ = blocks.split_off(&(tip.saturating_add(1)));
                let _ = pruned.split_off(&(tip.saturating_add(1)));
                Ok(())
            },
            KeptBlockStore::Directory(dir) => {
                for entry in std::fs::read_dir(&*dir)? {
                    let entry = entry?;
                    let name = entry.file_name();
                    let Some(name) = name.to_str() else { continue };
                    let Some(stem) = name.strip_suffix(".agcblock").or_else(|| name.strip_suffix(".agcpruned")) else { continue };
                    if let Ok(h) = stem.parse::<u64>() {
                        if h > tip {
                            std::fs::remove_file(entry.path())?;
                        }
                    }
                }
                Ok(())
            },
        }
    }
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exercise(mut s: KeptBlockStore) {
        assert_eq!(s.get(3).unwrap(), None);
        s.put(3, b"three").unwrap();
        s.put(4, b"four").unwrap();
        s.put(5, b"five").unwrap();
        assert_eq!(s.get(4).unwrap().as_deref(), Some(&b"four"[..]));
        s.put(4, b"FOUR").unwrap();
        assert_eq!(s.get(4).unwrap().as_deref(), Some(&b"FOUR"[..]), "a put replaces");
        s.truncate_above(4).unwrap();
        assert_eq!(s.get(5).unwrap(), None, "truncate_above forgets the heights above");
        assert!(s.get(3).unwrap().is_some() && s.get(4).unwrap().is_some(), "and keeps the rest");
    }

    #[test]
    fn agc_block_store_memory_and_directory_behave_alike() {
        exercise(KeptBlockStore::in_memory());
        let dir = tempfile::tempdir().unwrap();
        exercise(KeptBlockStore::in_directory(KeptBlockStore::dir_in(dir.path())).unwrap());
    }

    #[test]
    fn agc_block_store_a_put_leaves_no_tmp_and_reads_back_the_bytes_put() {
        let dir = tempfile::tempdir().unwrap();
        let path = KeptBlockStore::dir_in(dir.path());
        let mut s = KeptBlockStore::in_directory(&path).unwrap();
        s.put(7, b"seven").unwrap();
        assert_eq!(s.get(7).unwrap().as_deref(), Some(&b"seven"[..]));
        let names: Vec<String> =
            std::fs::read_dir(&path).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert!(names.iter().all(|n| !n.ends_with(".tmp")), "{names:?}");
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn agc_block_store_a_stale_tmp_is_gone_after_reopening() {
        let dir = tempfile::tempdir().unwrap();
        let path = KeptBlockStore::dir_in(dir.path());
        KeptBlockStore::in_directory(&path).unwrap().put(1, b"one").unwrap();
        std::fs::write(path.join(format!("{:020}.tmp", 2)), b"half a bl").unwrap();
        let s = KeptBlockStore::in_directory(&path).unwrap();
        assert!(!path.join(format!("{:020}.tmp", 2)).exists());
        assert_eq!(s.get(2).unwrap(), None);
        assert_eq!(s.get(1).unwrap().as_deref(), Some(&b"one"[..]), "a real block is untouched");
        assert!(!s.is_empty().unwrap());
    }

    #[test]
    fn agc_block_store_directory_survives_a_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = KeptBlockStore::dir_in(dir.path());
        KeptBlockStore::in_directory(&path).unwrap().put(9, b"nine").unwrap();
        assert_eq!(KeptBlockStore::in_directory(&path).unwrap().get(9).unwrap().as_deref(), Some(&b"nine"[..]));
    }
}
