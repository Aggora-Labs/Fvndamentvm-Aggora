// Copyright 2026. The AggoraCoin Project
//
// Story 2.5: a small, storage-agnostic byte-key/byte-value interface shared by `notes.rs`, `roots.rs` and
// `nullifiers.rs`, so each of those modules' logic (the tree, the window, the set) is written once and tested
// once against `MemKvStore`, and the exact same logic runs against `LmdbKvStore` for persistence. This is the
// storage layer the Code Map asks for ("replace those tables"); it deliberately does not yet reach into
// `lmdb_db.rs`'s `BlockchainBackend`/`LMDBDatabase` — see the story's `context:` docs and the final report for
// why that wiring (Task 3, "the spike's most entangled area") is left for a follow-up.
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use lmdb_zero::{db, error as lmdb_error, put, traits::LmdbResultExt, Environment, ReadTransaction, WriteTransaction};
use tari_storage::lmdb_store::{LMDBBuilder, LMDBConfig, LMDBDatabase, LMDBError, LMDBStore};

/// The stable token a disk-full refusal carries in every log line and `Display` (Story 16.12): the runbook and an alert match it.
pub const DISK_FULL_TOKEN: &str = "AGC_STORAGE_DISK_FULL";
/// The stable token a corrupt-record refusal carries (Story 16.12).
pub const CORRUPT_TOKEN: &str = "AGC_STORAGE_CORRUPT";

/// Why a storage operation was refused. A fault is NAMED here, never a verdict on a block (`AgcStateError::disposition()` keeps every
/// storage error a `MachineFault`).
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("storage backend error: {0}")]
    Backend(String),
    /// The filesystem refused a write for want of space: `ENOSPC`, `EDQUOT` or `EFBIG`, classified by the OS error code and never by message text
    /// (Story 16.12). The write did not happen: LMDB aborts its transaction; the kept-block store writes a temporary file first.
    #[error("AGC_STORAGE_DISK_FULL: the filesystem refused a write ({0}); free space and restart, nothing was half-written")]
    DiskFull(String),
    /// A stored value that does not decode or fails its own length or format check (Story 16.12). A refusal, not a repair: the
    /// operator's recovery is `agc_node --repair-agc-state` or a resync from scratch.
    #[error("AGC_STORAGE_CORRUPT: table {table}, key 0x{key_hex}: {why}")]
    Corrupt { table: String, key_hex: String, why: String },
}

impl StoreError {
    /// A [`StoreError::Corrupt`] naming where it was found.
    pub fn corrupt(table: impl Into<String>, key: &[u8], why: impl Into<String>) -> Self {
        let key_hex = key.iter().map(|b| format!("{b:02x}")).collect::<String>();
        StoreError::Corrupt { table: table.into(), key_hex, why: why.into() }
    }

    /// True for [`StoreError::DiskFull`].
    pub fn is_disk_full(&self) -> bool {
        matches!(self, StoreError::DiskFull(_))
    }
}

/// The raw OS error codes that mean "the disk will not take this write": `EFBIG` 27, `ENOSPC` 28, `EDQUOT` 122 (Linux).
pub fn is_disk_full_os_code(code: i32) -> bool {
    matches!(code, 27 | 28 | 122)
}

/// Whether an `io::Error` is a full disk, by kind or by raw OS code (never by message text).
pub fn io_error_is_disk_full(e: &std::io::Error) -> bool {
    matches!(
        e.kind(),
        std::io::ErrorKind::StorageFull | std::io::ErrorKind::FileTooLarge | std::io::ErrorKind::QuotaExceeded
    ) || e.raw_os_error().is_some_and(is_disk_full_os_code)
}

impl From<lmdb_error::Error> for StoreError {
    fn from(e: lmdb_error::Error) -> Self {
        match e {
            lmdb_error::Error::Code(c) if is_disk_full_os_code(c) => StoreError::DiskFull(e.to_string()),
            e => StoreError::Backend(e.to_string()),
        }
    }
}

impl From<LMDBError> for StoreError {
    fn from(e: LMDBError) -> Self {
        match e {
            LMDBError::DatabaseError { source } => source.into(),
            // `with_write_transaction` keeps only the Display of a failed commit; compare it with the exact Display of
            // each disk-full code (the technique `is_map_full` uses for `MDB_MAP_FULL`).
            LMDBError::CommitError(msg)
                if [27, 28, 122].iter().any(|c| msg == lmdb_error::Error::Code(*c).to_string()) =>
            {
                StoreError::DiskFull(msg)
            },
            e => StoreError::Backend(e.to_string()),
        }
    }
}

/// One write, part of an atomic `apply_batch`: two related keys (an entry and a tip pointer moving together,
/// `block_width.rs`'s own review finding) must never be observable half-written, even across a crash between
/// them.
pub enum KvOp<'a> {
    Put(&'a [u8], &'a [u8]),
    Delete(&'a [u8]),
}

/// A flat byte-key/byte-value store. `notes.rs`/`roots.rs`/`nullifiers.rs` build their own key encodings on top
/// of this (a level+index, a height, a nullifier); none of them assume anything about the backend.
pub trait KvStore {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError>;
    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError>;
    fn delete(&mut self, key: &[u8]) -> Result<(), StoreError>;

    /// Applies every op in `ops`, all or nothing. The default (sequential) fallback is correct but not atomic;
    /// it is fine for a backend with no partial-write hazard across a crash (`MemKvStore`, never persisted).
    /// `LmdbKvStore` overrides it with one real LMDB write transaction.
    fn apply_batch(&mut self, ops: &[KvOp]) -> Result<(), StoreError> {
        for op in ops {
            match op {
                KvOp::Put(k, v) => self.put(k, v)?,
                KvOp::Delete(k) => self.delete(k)?,
            }
        }
        Ok(())
    }

    /// **Story 9.1 (D-129): the first row at or after `from` whose key starts with `prefix`** (`None` if there is none), in key
    /// order. It is how lazy expiry finds a city's oldest prunable award without a scan: one seek, never a walk. Required, so a store that cannot
    /// seek says so in its own `impl` (an `Err`) and a caller fails loudly rather than silently pruning nothing.
    fn seek_prefix(&self, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError>;
}

/// The first key at or after `from` in `map` that starts with `prefix` (shared by the in-memory views).
pub(crate) fn first_with_prefix<'a, V>(
    map: &'a BTreeMap<Vec<u8>, V>,
    prefix: &[u8],
    from: &[u8],
) -> Option<(&'a Vec<u8>, &'a V)> {
    let start = if from < prefix { prefix } else { from };
    map.range::<[u8], _>((std::ops::Bound::Included(start), std::ops::Bound::Unbounded))
        .next()
        .filter(|(k, _)| k.starts_with(prefix))
}

/// The default, in-memory backend: what every unit test in this story runs against. Fast, and exactly as
/// correct as `LmdbKvStore` for the logic above it, since both implement the same trait.
#[derive(Default, Debug, Clone)]
pub struct MemKvStore {
    map: BTreeMap<Vec<u8>, Vec<u8>>,
}

impl MemKvStore {
    pub fn new() -> Self {
        Self::default()
    }
}

#[cfg(test)]
impl MemKvStore {
    /// How many keys are exactly `len` bytes long (a test's way to count one key family).
    pub(crate) fn keys_of_len(&self, len: usize) -> usize {
        self.map.keys().filter(|k| k.len() == len).count()
    }
}

impl KvStore for MemKvStore {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.map.get(key).cloned())
    }

    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.map.insert(key.to_vec(), value.to_vec());
        Ok(())
    }

    fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
        self.map.remove(key);
        Ok(())
    }

    fn seek_prefix(&self, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        Ok(first_with_prefix(&self.map, prefix, from).map(|(k, v)| (k.clone(), v.clone())))
    }
}

/// **A scratch view over another store** (Story 2.18, D-127 §3.2): reads fall through to `base`, writes land in memory and
/// nowhere else. It is how the pre-stage judging pass runs a block's Mechanism 3 items "over scratch city and award rows": the
/// ordinary engines run over it, so there is ONE implementation of every rule, and dropping the view forgets every write. It
/// never reaches `base`, whatever is done to it.
pub struct OverlayKvStore {
    base: Box<dyn KvStore>,
    /// `Some` = written, `None` = deleted, over `base`.
    delta: BTreeMap<Vec<u8>, Option<Vec<u8>>>,
}

impl OverlayKvStore {
    pub fn over(base: Box<dyn KvStore>) -> Self {
        OverlayKvStore { base, delta: BTreeMap::new() }
    }
}

impl KvStore for OverlayKvStore {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        match self.delta.get(key) {
            Some(v) => Ok(v.clone()),
            None => self.base.get(key),
        }
    }

    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        self.delta.insert(key.to_vec(), Some(value.to_vec()));
        Ok(())
    }

    fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
        self.delta.insert(key.to_vec(), None);
        Ok(())
    }

    /// The merge of the base's next row and the delta's: the smaller key wins (a delta entry shadows the base's), and a deleted
    /// key is skipped by seeking again just past it.
    fn seek_prefix(&self, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        merged_seek(
            prefix,
            from,
            |at| first_with_prefix(&self.delta, prefix, at).map(|(k, v)| (k.clone(), v.clone())),
            |p, f| self.base.seek_prefix(p, f),
        )
    }
}

/// Seeks across a base store and an overlay of writes (`Some` = written, `None` = deleted) laid over it: the first live row at
/// or after `from` under `prefix`. Used by every layered store (the judging pass's scratch view, the block's staging).
pub(crate) fn merged_seek(
    prefix: &[u8],
    from: &[u8],
    delta_first: impl Fn(&[u8]) -> Option<(Vec<u8>, Option<Vec<u8>>)>,
    base_seek: impl Fn(&[u8], &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError>,
) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
    let mut at: Vec<u8> = from.to_vec();
    loop {
        let base_hit = base_seek(prefix, &at)?;
        let delta_hit = delta_first(&at);
        // The smaller key; on a tie the overlay's entry shadows the base's.
        let take_delta = match (&base_hit, &delta_hit) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some((bk, _)), Some((dk, _))) => dk <= bk,
        };
        if take_delta {
            let (k, v) = delta_hit.expect("take_delta implies a delta hit");
            match v {
                Some(v) => return Ok(Some((k, v))),
                None => {
                    // Deleted in the overlay: look again just past it.
                    at = k;
                    at.push(0);
                },
            }
        } else {
            return Ok(base_hit);
        }
    }
}

/// The paths this process has an LMDB environment of AGC's open on, **one environment per path** (D-55, fact 2 of the
/// resize invariant in `atomic.rs`). `LMDBStore::resize` is `unsafe` because `mdb_env_set_mapsize` needs *no* transaction in
/// the process on that environment; two live environments on one file make that unprovable. Every constructor in this file
/// (`open_standalone`, `open_chain_state_env`) claims its path here, and **every [`LmdbKvStore`] handle holds the claim**
/// (an `Arc`), so the path frees only when the last handle, clones included, is gone.
mod registry {
    use super::*;

    static OPEN: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

    pub(super) struct Registration {
        path: PathBuf,
    }

    impl Registration {
        pub(super) fn claim(path: &Path) -> Result<Arc<Registration>, StoreError> {
            std::fs::create_dir_all(path).map_err(|e| StoreError::Backend(format!("{}: {e}", path.display())))?;
            let canonical =
                path.canonicalize().map_err(|e| StoreError::Backend(format!("{}: {e}", path.display())))?;
            let mut open = OPEN.lock().unwrap_or_else(|e| e.into_inner());
            if !open.insert(canonical.clone()) {
                return Err(StoreError::Backend(format!(
                    "{} is already open in this process: a second environment on one LMDB file would break the resize \
                     invariant (atomic.rs)",
                    canonical.display()
                )));
            }
            Ok(Arc::new(Registration { path: canonical }))
        }
    }

    impl Drop for Registration {
        fn drop(&mut self) {
            OPEN.lock().unwrap_or_else(|e| e.into_inner()).remove(&self.path);
        }
    }
}

/// One named LMDB database inside a (possibly shared) environment, built on `tari_storage::lmdb_store`'s
/// public `LMDBDatabase` (the same type `lmdb_db.rs` uses), so this story's tables are opened, resized and
/// locked exactly the way every other Tari-inherited table is. `open_chain_state_env` below opens all of this
/// story's tables in one environment, the same one-environment-many-named-databases shape as
/// `lmdb_db.rs::build_lmdb_store`. Keys and values are raw bytes: `Vec<u8>` round-trips through this crate's
/// own (de)serialisation, which is all that matters since nothing outside this process reads the encoding.
#[derive(Clone)]
pub struct LmdbKvStore {
    db: LMDBDatabase,
    /// The table's name, so a corrupt value is refused WITH the table (Story 16.12).
    name: String,
    env: Arc<Environment>,
    /// Held by every handle: the path stays claimed while any of them, or any clone, is alive. Declared last, so the
    /// environment is released before the path becomes available again.
    _registration: Arc<registry::Registration>,
}

impl LmdbKvStore {
    /// Opens (creating if needed) one named database in its own single-database environment. Mostly useful for
    /// tests and standalone tools; `open_chain_state_env` is the one a node process should use, so the note
    /// tree, the root window and the nullifier set share one environment and one file.
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn open_standalone(path: impl AsRef<Path>, name: &str) -> Result<Self, StoreError> {
        let registration = registry::Registration::claim(path.as_ref())?;
        let store = LMDBBuilder::new()
            .set_path(path)
            .set_env_config(LMDBConfig::default())
            .set_max_number_of_databases(1)
            .add_database(name, db::CREATE)
            .build()?;
        let db = store.get_handle(name).expect("just added");
        Ok(LmdbKvStore::from_database(name, db, &store, registration))
    }

    fn from_database(name: &str, db: LMDBDatabase, store: &LMDBStore, registration: Arc<registry::Registration>) -> Self {
        LmdbKvStore { db, name: name.to_string(), env: store.env(), _registration: registration }
    }

    /// The table's name (`agc_roots`, ...): what a `Corrupt` refusal names.
    pub(crate) fn table_name(&self) -> &str {
        &self.name
    }

    /// The environment this table lives in: what `atomic.rs` opens its one write transaction on, across tables.
    pub(crate) fn env_arc(&self) -> Arc<Environment> {
        self.env.clone()
    }

    /// This table's database handle, for a transaction that spans tables.
    pub(crate) fn database(&self) -> tari_storage::lmdb_store::DatabaseRef {
        self.db.db()
    }
}

impl KvStore for LmdbKvStore {
    fn seek_prefix(&self, _prefix: &[u8], _from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        Err(StoreError::Backend("this store cannot seek by prefix (only the award table's backends need it)".into()))
    }

    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        let txn = ReadTransaction::new(self.env.clone())?;
        let access = txn.access();
        match access.get::<[u8], [u8]>(&self.db.db(), key).to_opt()? {
            None => Ok(None),
            Some(raw) => decode_stored(&self.name, key, raw).map(Some),
        }
    }

    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        // ⛔ DW-123 (Story 16.12): never `self.db.insert`. The inherited `LMDBDatabase::insert` grows the map with an `unsafe`
        // `LMDBStore::resize` on a `Clone` handle; the batch path never resizes (D-55). A guard test scans this file for it.
        self.apply_batch(&[KvOp::Put(key, value)])
    }

    fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
        // `LMDBDatabase::remove` errors on a missing key (it does not `.to_opt()` the NOTFOUND code); `KvStore`
        // promises the idempotent delete `MemKvStore` gives for free, so check first — but the check and the
        // removal must happen inside one write transaction, or a concurrent get/put on a cloned handle could
        // observe (or act on) the key between this store's own check and its removal.
        self.db
            .with_write_transaction(|mut txn| {
                if txn.exists(key)? {
                    txn.delete(key)?;
                }
                Ok(())
            })
            .map_err(StoreError::from)
    }

    /// One real LMDB write transaction for the whole batch: every put and delete commits together, or (on any
    /// error) none of them do -- so a crash never leaves, say, a deleted height with the tip pointer still
    /// naming it, or a newly-pushed entry with the tip still pointing at the height before it.
    ///
    /// ⛔ **It does not grow the map** (D-55). It used to, through a second `unsafe` `LMDBStore::resize` whose comment said
    /// "this store's callers hold no other write transaction open": the framing `atomic.rs` documents as wrong (the
    /// requirement is no transaction of *any* kind), and one nothing here can prove, since this handle is `Clone` and two
    /// clones take `&mut` independently. The one resize on AGC's consensus path is `LmdbAtomicStore::commit_batch`'s, which owns its
    /// environment outright (the inherited `LMDBDatabase::insert` resize is another, off AGC's path: DW-123); a batch that overflows the map here returns [`StoreError`] naming that.
    fn apply_batch(&mut self, ops: &[KvOp]) -> Result<(), StoreError> {
        self.write_batch(ops).map_err(|e| {
            if matches!(e, lmdb_error::Error::Code(lmdb_error::MAP_FULL)) {
                StoreError::Backend(
                    "the LMDB map is full: this handle never resizes it (only `LmdbAtomicStore` does, because it owns its \
                     environment); open the state through `LmdbAtomicStore`"
                        .into(),
                )
            } else {
                StoreError::from(e)
            }
        })
    }
}

/// Test-only classifier for LMDB's `MDB_MAP_FULL` (at a put, or as a failed commit's `Display`). Production no longer
/// resizes in `apply_batch` (DW-123: only `LmdbAtomicStore::commit_batch` does, on its own argument), so nothing
/// outside the tests calls it; it stays to pin the two shapes `MAP_FULL` is reported in.
#[cfg(test)]
fn is_map_full(e: &LMDBError) -> bool {
    match e {
        LMDBError::DatabaseError {
            source: lmdb_error::Error::Code(lmdb_error::MAP_FULL),
        } => true,
        LMDBError::CommitError(msg) => *msg == lmdb_error::Error::Code(lmdb_error::MAP_FULL).to_string(),
        _ => false,
    }
}

/// Decodes one stored value: a bincode `Vec<u8>` (a little-endian `u64` length, then that many bytes), **strictly**: a length that
/// is not exactly the rest of the record, or a record shorter than its prefix, is [`StoreError::Corrupt`] naming the table and key.
/// Nothing is allocated from the length before it is checked against the bytes actually present. Shared by every reader of a table.
pub(crate) fn decode_stored(table: &str, key: &[u8], raw: &[u8]) -> Result<Vec<u8>, StoreError> {
    let Some((prefix, body)) = raw.split_first_chunk::<8>() else {
        return Err(StoreError::corrupt(table, key, format!("the stored record is {} bytes, shorter than its 8-byte length prefix", raw.len())));
    };
    let declared = u64::from_le_bytes(*prefix);
    if declared != body.len() as u64 {
        return Err(StoreError::corrupt(
            table,
            key,
            format!("the record declares {declared} value bytes and holds {}", body.len()),
        ));
    }
    Ok(body.to_vec())
}

impl LmdbKvStore {
    /// One write transaction over every op: commits them all, or (on any error) none. Written on `lmdb_zero` directly (the way
    /// `atomic.rs` writes) so a refusal keeps its OS error code and is classified as [`StoreError::DiskFull`] by code. The value
    /// encoding is the one `LMDBDatabase::insert` wrote: a bincode `Vec<u8>`.
    fn write_batch(&self, ops: &[KvOp]) -> Result<(), lmdb_error::Error> {
        let db = self.db.db();
        let txn = WriteTransaction::new(self.env.clone())?;
        {
            let mut access = txn.access();
            for op in ops {
                match op {
                    KvOp::Put(k, v) => {
                        let encoded = bincode::serialize(&v.to_vec())
                            .map_err(|e| lmdb_error::Error::ValRejected(e.to_string()))?;
                        access.put(&db, *k, &encoded, put::Flags::empty())?;
                    },
                    KvOp::Delete(k) => {
                        access.del_key(&db, *k).to_opt()?;
                    },
                }
            }
        }
        txn.commit()
    }
}

/// The tables of AGC's consensus state, as one closed set: what an [`AtomicStore`] batch can name, and so what one block's
/// write is atomic **across**. Adding a table means adding it here, to `ChainStateLmdb`, to `TABLE_NAMES`, and to a
/// fault-injection test (`design.md` §5.2z).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AgcTable {
    NotesCells,
    NotesTagFields,
    NotesTagByte0,
    NotesTagIndex,
    NotesJournal,
    Roots,
    Nullifiers,
    NullifiersByHeight,
    BlockWidths,
    Chain,
    /// Story 2.7: the frozen roster (one row, written once, at genesis).
    CityRoster,
    /// Story 2.7: `demurrage_in[city]` (an absent row is zero).
    CityCounters,
    /// Story 2.7: per height, the before-image of every counter the block touched (the reorg undo).
    CityJournal,
    /// Story 5.1a: `city_key[city]`, the one Ed25519 public key per city (one row, written once, at genesis).
    CityKeys,
    /// Story 5.2: the registered awards by `C`, and their per-height undo journal.
    Awards,
    /// Story 8.3: the Foundation's public balance and its threshold signer set (written at genesis). Story 8.4: the balance changes at
    /// each epoch boundary, with a settled pointer and a before-image row per boundary (the signer set is still write-once).
    Foundation,
}

impl AgcTable {
    /// Every table, in the order of `TABLE_NAMES`.
    pub const ALL: [AgcTable; 16] = [
        AgcTable::NotesCells,
        AgcTable::NotesTagFields,
        AgcTable::NotesTagByte0,
        AgcTable::NotesTagIndex,
        AgcTable::NotesJournal,
        AgcTable::Roots,
        AgcTable::Nullifiers,
        AgcTable::NullifiersByHeight,
        AgcTable::BlockWidths,
        AgcTable::Chain,
        AgcTable::CityRoster,
        AgcTable::CityCounters,
        AgcTable::CityJournal,
        AgcTable::CityKeys,
        AgcTable::Awards,
        AgcTable::Foundation,
    ];

    /// The LMDB database name.
    pub const fn name(self) -> &'static str {
        match self {
            AgcTable::NotesCells => "agc_notes_cells",
            AgcTable::NotesTagFields => "agc_notes_tag_fields",
            AgcTable::NotesTagByte0 => "agc_notes_tag_byte0",
            AgcTable::NotesTagIndex => "agc_notes_tag_index",
            AgcTable::NotesJournal => "agc_notes_journal",
            AgcTable::Roots => "agc_roots",
            AgcTable::Nullifiers => "agc_nullifiers",
            AgcTable::NullifiersByHeight => "agc_nullifiers_by_height",
            AgcTable::BlockWidths => "agc_block_widths",
            AgcTable::Chain => "agc_chain",
            AgcTable::CityRoster => "agc_city_roster",
            AgcTable::CityCounters => "agc_city_counters",
            AgcTable::CityJournal => "agc_city_journal",
            AgcTable::CityKeys => "agc_city_keys",
            AgcTable::Awards => "agc_awards",
            AgcTable::Foundation => "agc_foundation",
        }
    }
}

/// The sixteen named tables AGC's consensus state needs, all in one LMDB environment (one file, one set of locks):
/// three for the note tree (cells, tag fields, the byte-0 index — the reverse full-tag index is its own table
/// so a lookup by tag never touches the others), one for its per-block undo journal, one for the root window,
/// two for the nullifier set (membership, and the per-height index rollback needs), one for Story 2.6's
/// block-width history (D-25, D-30, D-31, D-34: the short/long-term windows the fee/median-width rule needs), and, from
/// Story 2.6b, one for the chain index (per height: the block hash, the header facts the difficulty and timestamp rules
/// read, the pending coinbase, the cumulative emission, and the Monero seed index), and, from Story 2.7, three for the
/// cities (the frozen roster, written once at genesis; `demurrage_in` per city; and the counters' per-block undo journal), and, from
/// Story 5.1a, one for the cities' signing keys (`city_key[city]`, written once at genesis), and, from
/// Story 5.2, one for the registered awards and their undo journal, and, from Story 8.3, one for the Foundation account (its
/// public balance and signer set, written once at genesis).
///
/// ⛔ **Every table here is written in the block's one atomic batch** (`design.md` §5.2z, D-50): see
/// [`AtomicStore`]. A table added later is not finished until it is in [`AgcTable`] and a fault-injection test covers it.
pub struct ChainStateLmdb {
    pub notes_cells: LmdbKvStore,
    pub notes_tag_fields: LmdbKvStore,
    pub notes_tag_byte0: LmdbKvStore,
    pub notes_tag_index: LmdbKvStore,
    pub notes_journal: LmdbKvStore,
    pub roots: LmdbKvStore,
    pub nullifiers: LmdbKvStore,
    pub nullifiers_by_height: LmdbKvStore,
    pub block_widths: LmdbKvStore,
    pub chain: LmdbKvStore,
    pub city_roster: LmdbKvStore,
    pub city_counters: LmdbKvStore,
    pub city_journal: LmdbKvStore,
    pub city_keys: LmdbKvStore,
    pub awards: LmdbKvStore,
    pub foundation: LmdbKvStore,
}

const TABLE_NAMES: [&str; 16] = [
    "agc_notes_cells",
    "agc_notes_tag_fields",
    "agc_notes_tag_byte0",
    "agc_notes_tag_index",
    "agc_notes_journal",
    "agc_roots",
    "agc_nullifiers",
    "agc_nullifiers_by_height",
    "agc_block_widths",
    "agc_chain",
    "agc_city_roster",
    "agc_city_counters",
    "agc_city_journal",
    "agc_city_keys",
    "agc_awards",
    "agc_foundation",
];

/// Opens AGC's sixteen tables in one environment at `path`. **One environment per path in this process** (it is refused if the
/// path is already open): see the `registry` module.
pub fn open_chain_state_env(path: impl AsRef<Path>, config: LMDBConfig) -> Result<ChainStateLmdb, StoreError> {
    let registration = registry::Registration::claim(path.as_ref())?;
    let mut builder = LMDBBuilder::new()
        .set_path(path)
        .set_env_config(config)
        .set_max_number_of_databases(TABLE_NAMES.len());
    for name in TABLE_NAMES {
        builder = builder.add_database(name, db::CREATE);
    }
    let store = builder.build()?;
    let get = |name: &str| -> LmdbKvStore {
        let d = store
            .get_handle(name)
            .unwrap_or_else(|| panic!("table {name} was just created"));
        LmdbKvStore::from_database(name, d, &store, registration.clone())
    };
    Ok(ChainStateLmdb {
        notes_cells: get("agc_notes_cells"),
        notes_tag_fields: get("agc_notes_tag_fields"),
        notes_tag_byte0: get("agc_notes_tag_byte0"),
        notes_tag_index: get("agc_notes_tag_index"),
        notes_journal: get("agc_notes_journal"),
        roots: get("agc_roots"),
        nullifiers: get("agc_nullifiers"),
        nullifiers_by_height: get("agc_nullifiers_by_height"),
        block_widths: get("agc_block_widths"),
        chain: get("agc_chain"),
        city_roster: get("agc_city_roster"),
        city_counters: get("agc_city_counters"),
        city_journal: get("agc_city_journal"),
        city_keys: get("agc_city_keys"),
        awards: get("agc_awards"),
        foundation: get("agc_foundation"),
    })
}

impl ChainStateLmdb {
    /// The table named by `table`.
    pub fn table(&self, table: AgcTable) -> &LmdbKvStore {
        match table {
            AgcTable::NotesCells => &self.notes_cells,
            AgcTable::NotesTagFields => &self.notes_tag_fields,
            AgcTable::NotesTagByte0 => &self.notes_tag_byte0,
            AgcTable::NotesTagIndex => &self.notes_tag_index,
            AgcTable::NotesJournal => &self.notes_journal,
            AgcTable::Roots => &self.roots,
            AgcTable::Nullifiers => &self.nullifiers,
            AgcTable::NullifiersByHeight => &self.nullifiers_by_height,
            AgcTable::BlockWidths => &self.block_widths,
            AgcTable::Chain => &self.chain,
            AgcTable::CityRoster => &self.city_roster,
            AgcTable::CityCounters => &self.city_counters,
            AgcTable::CityJournal => &self.city_journal,
            AgcTable::CityKeys => &self.city_keys,
            AgcTable::Awards => &self.awards,
            AgcTable::Foundation => &self.foundation,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mem_store_round_trips() {
        let mut s = MemKvStore::new();
        assert_eq!(s.get(b"a").unwrap(), None);
        s.put(b"a", b"1").unwrap();
        assert_eq!(s.get(b"a").unwrap(), Some(b"1".to_vec()));
        s.delete(b"a").unwrap();
        assert_eq!(s.get(b"a").unwrap(), None);
    }

    #[test]
    fn lmdb_store_round_trips_and_persists() {
        let dir = tempfile::tempdir().expect("tempdir");
        {
            let mut s = LmdbKvStore::open_standalone(dir.path(), "t").expect("open");
            assert_eq!(s.get(b"k").unwrap(), None);
            s.put(b"k", b"value").unwrap();
            assert_eq!(s.get(b"k").unwrap(), Some(b"value".to_vec()));
        }
        // Reopen: LMDB persisted to disk, unlike MemKvStore.
        {
            let s = LmdbKvStore::open_standalone(dir.path(), "t").expect("reopen");
            assert_eq!(s.get(b"k").unwrap(), Some(b"value".to_vec()));
        }
    }

    /// `apply_batch` does not grow a full map (D-55: the second `unsafe` resize was deleted). A batch that does not fit
    /// fails by name and leaves nothing behind; the map-growing path is `LmdbAtomicStore`'s alone.
    #[test]
    fn apply_batch_on_a_full_map_fails_by_name_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = LMDBConfig::new_from_mb(1, 1, 0, false, tari_storage::lmdb_store::DEFAULT_LMDB_COMPACTION_MIN_FREE_BYTES);
        let mut env = open_chain_state_env(dir.path(), config).expect("open env");
        let value = vec![7u8; 64 * 1024];
        let mut failed = None;
        for i in 0u32..64 {
            // 64 x 64 KB = 4 MB, four times the initial map: it must run out.
            let key = i.to_be_bytes();
            if let Err(e) = env.block_widths.apply_batch(&[KvOp::Put(&key, &value), KvOp::Put(b"tip", &key)]) {
                failed = Some((i, e));
                break;
            }
        }
        let (i, e) = failed.expect("a 1 MB map filled with 4 MB must refuse a batch");
        assert!(e.to_string().contains("map is full"), "{e}");
        assert_eq!(env.block_widths.get(&i.to_be_bytes()).unwrap(), None, "the failed batch left its put behind");
        assert!(i > 0, "earlier batches landed");
        assert_eq!(env.block_widths.get(b"tip").unwrap(), Some((i - 1).to_be_bytes().to_vec()), "and the tip is the last good batch");
    }

    /// **One environment per path** (D-55, fact 2 of the resize invariant): a second environment on an open path is refused
    /// whichever constructor is used, and the path frees only when the *last* handle is gone, a clone of one table included.
    #[test]
    fn a_second_environment_on_an_open_path_is_refused_until_every_handle_is_gone() {
        let dir = tempfile::tempdir().expect("tempdir");
        let env = open_chain_state_env(dir.path(), LMDBConfig::default()).expect("first");
        assert!(open_chain_state_env(dir.path(), LMDBConfig::default()).is_err(), "a second chain-state env");
        assert!(LmdbKvStore::open_standalone(dir.path(), "t").is_err(), "a standalone store on the same path");
        let clone = env.roots.clone();
        drop(env);
        assert!(open_chain_state_env(dir.path(), LMDBConfig::default()).is_err(), "a live clone still holds the path");
        drop(clone);
        open_chain_state_env(dir.path(), LMDBConfig::default()).expect("free once every handle is gone");
    }

    /// The whole point of the LMDB override: a batch whose later op fails leaves none of its earlier ops
    /// behind. A key over LMDB's 511-byte limit fails the second put with `MDB_BAD_VALSIZE` inside the same
    /// write transaction as the first; the trait's default (one `put` at a time) would have kept `a`.
    #[test]
    fn apply_batch_is_all_or_nothing_when_a_later_op_fails() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).expect("open env");
        env.block_widths.put(b"tip", b"old").unwrap();
        let oversized_key = [0u8; 600];
        let result = env.block_widths.apply_batch(&[
            KvOp::Put(b"a", b"1"),
            KvOp::Delete(b"tip"),
            KvOp::Put(&oversized_key, b"x"),
        ]);
        assert!(result.is_err(), "a key over LMDB's limit must fail the batch");
        assert_eq!(env.block_widths.get(b"a").unwrap(), None, "an earlier put in a failed batch must not persist");
        assert_eq!(
            env.block_widths.get(b"tip").unwrap(),
            Some(b"old".to_vec()),
            "an earlier delete in a failed batch must not persist"
        );
    }

    /// `apply_batch` resizes on `MDB_MAP_FULL` whether the write or the commit reported it. A commit-time
    /// overflow is not reproducible on demand, so the classifier itself is checked against both shapes.
    #[test]
    fn map_full_is_recognised_at_put_and_at_commit() {
        let at_put = LMDBError::DatabaseError {
            source: lmdb_error::Error::Code(lmdb_error::MAP_FULL),
        };
        let at_commit = LMDBError::CommitError(lmdb_error::Error::Code(lmdb_error::MAP_FULL).to_string());
        let other = LMDBError::CommitError(lmdb_error::Error::Code(lmdb_error::BAD_VALSIZE).to_string());
        assert!(is_map_full(&at_put));
        assert!(is_map_full(&at_commit));
        assert!(!is_map_full(&other));
    }

    /// A commit-time ENOSPC / EDQUOT / EFBIG comes back from `with_write_transaction` as `CommitError(String)`;
    /// it must classify as `DiskFull`, any other commit error as `Backend` (review of Story 16.12).
    #[test]
    fn a_commit_time_disk_full_is_typed_and_other_commit_errors_are_not() {
        for code in [27, 28, 122] {
            let e = LMDBError::CommitError(lmdb_error::Error::Code(code).to_string());
            assert!(matches!(StoreError::from(e), StoreError::DiskFull(_)), "code {code}");
        }
        let other = LMDBError::CommitError(lmdb_error::Error::Code(lmdb_error::BAD_VALSIZE).to_string());
        assert!(matches!(StoreError::from(other), StoreError::Backend(_)));
    }

    #[test]
    fn chain_state_env_opens_every_table_independently() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut env = open_chain_state_env(dir.path(), LMDBConfig::default()).expect("open env");
        env.notes_cells.put(b"a", b"1").unwrap();
        env.roots.put(b"a", b"2").unwrap();
        env.block_widths.put(b"a", b"3").unwrap();
        // Same key, different tables: no collision.
        assert_eq!(env.notes_cells.get(b"a").unwrap(), Some(b"1".to_vec()));
        assert_eq!(env.roots.get(b"a").unwrap(), Some(b"2".to_vec()));
        assert_eq!(env.block_widths.get(b"a").unwrap(), Some(b"3".to_vec()));
        assert_eq!(env.nullifiers.get(b"a").unwrap(), None);
        assert_eq!(env.chain.get(b"a").unwrap(), None);
        // Every table the atomic batch can name is one the environment opened.
        for table in AgcTable::ALL {
            assert_eq!(env.table(table).get(b"never written").unwrap(), None, "{}", table.name());
        }
        assert_eq!(AgcTable::ALL.len(), TABLE_NAMES.len());
        for (table, name) in AgcTable::ALL.iter().zip(TABLE_NAMES) {
            assert_eq!(table.name(), name);
        }
    }
}
