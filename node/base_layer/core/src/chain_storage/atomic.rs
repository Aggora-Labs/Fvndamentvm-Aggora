// Copyright 2026. The AggoraCoin Project
//
// Story 2.6b: **one atomic write per block, across every table of AGC's consensus state** (`design.md` §5.2z, D-50).
//
// Stories 2.5 and 2.6 gave four engines (the note tree, the root window, the nullifier set and the width windows) that
// each commit their own writes. Nothing made a block's writes to all of them one event, so a crash between two left them
// at different heights: a consensus split the moment anything reads them (DW-61, DW-62). This file is the fix, in three
// parts:
//
// - [`AtomicStore`]: the storage under every table. `commit_batch` applies a batch **across all tables, all or
//   nothing**: one LMDB write transaction ([`LmdbAtomicStore`]), or an in-memory equivalent that undoes what it did if a
//   write fails ([`MemAtomicStore`]). Under `cfg(test)` or the `fault-injection` feature it carries a fault hook.
// - [`StagedChain`]: the engines write through it. A table handed out by [`StagedChain::table`] is a [`KvStore`] whose
//   writes are **staged** (held in memory, visible to the engines' own reads) and reach disk only when the caller calls
//   [`StagedChain::commit`], once, for the whole block. The engines keep their own code and their own tests: what changed
//   is *when their writes persist*, which is now the caller's decision, not each engine's.
// - the fault hook: `inject_fault_at(Some(i))` makes the write at index `i` of the next batch fail, and
//   `i == batch length` fails just before the commit. In every case nothing persists. **It does not exist in a shipped
//   build** (D-53): it is a required method of a public trait, so it is `cfg`-gated out, not merely documented as tests-only.
//
// ⛔ **The `unsafe` in `LmdbAtomicStore::commit_batch` and the one invariant it rests on (D-53 §6, restated D-55).**
// `LMDBStore::resize` calls `mdb_env_set_mapsize`, which requires that **no transaction of any kind is active in this
// process on that environment**. The condition is not "this store is the only *writer*" (the wording the code inherited from
// `kv.rs`, which D-55 removed from there too): a read transaction held across the resize is exactly as undefined. The
// argument is four facts. Each is stated here as what it is, and by what it is enforced:
//
//   1. **No handle to *this store's* environment exists outside it.** `LmdbAtomicStore::env` is a private field, no method
//      hands out a table, a clone or the `Arc<Environment>`, and `open` is the only constructor. (`ChainStateLmdb`'s
//      fields are `pub` and `LmdbKvStore` is `Clone`: true of the *type*, irrelevant to *this instance*, which nothing
//      outside this file can reach.) Enforced by visibility.
//   2. **One environment per path in the process.** `open_chain_state_env`, behind every constructor, claims the canonical
//      path in a registry (`kv.rs`) and every table handle, clones included, holds the claim, so a second environment on
//      the same file cannot be built while any handle lives. Enforced at runtime; **the only fact with a test**
//      (`a_second_environment_on_an_open_path_is_refused_until_every_handle_is_gone`, `kv.rs`).
//   3. **No read is in flight when a resize runs.** Every read transaction (`get`, `snapshot`) is created and dropped inside
//      one method call, and `commit_batch` takes `&mut self`. Used directly, the borrow checker is the barrier; used through
//      [`StagedChain`] (the only way a node uses it), **the `Mutex` is the barrier, at runtime**: `get`, `commit` and
//      `snapshot` all take the one lock. (An earlier version of this comment said the borrow checker, which is not what
//      guards the live route.)
//   4. **`try_write`'s own write transaction is gone before the resize**: it is dropped, so aborted, when the function
//      returns its error. Enforced by scope and `Drop`.
//
// Facts 1, 3 and 4 are properties of the code's shape (visibility, a lock, a `Drop`): they cannot have a test that proves
// them, and nothing here claims one does. Change the shape and this comment is false.
// ⛔ **The fault hook is not in a shipped build, and this is what makes that true** (D-55: D-53 credited the claim and
// nothing enforced it). The gate is keyed on the **feature**, not on `debug_assertions` (D-56: a testnet node is a shipped
// build, and `[profile.release] debug-assertions = true` is a routine testnet profile): any non-test build with the
// feature on does not compile.)
#[cfg(all(feature = "fault-injection", not(test)))]
compile_error!(
    "the `fault-injection` feature is for tests and debug builds only: it makes the chain state's writes fail on command, \
     and it must not exist in a shipped build"
);

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex, MutexGuard},
};

#[cfg(any(test, feature = "fault-injection"))]
use lmdb_zero::ReadTransaction;
use lmdb_zero::{error as lmdb_error, put, traits::LmdbResultExt, WriteTransaction};
use tari_storage::lmdb_store::{LMDBConfig, LMDBStore};

use super::agc_state::sidecar::PoisonSidecar;
use super::kv::{decode_stored, open_chain_state_env, AgcTable, ChainStateLmdb, KvStore, StoreError};

/// One write of a staged batch: `value == None` is a delete (idempotent: deleting an absent key is not an error).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedOp {
    pub table: AgcTable,
    pub key: Vec<u8>,
    pub value: Option<Vec<u8>>,
}

/// One row of a snapshot: `(table, key, value)`.
pub type Row = (AgcTable, Vec<u8>, Vec<u8>);

/// The storage under all of AGC's consensus tables, written one whole batch at a time.
pub trait AtomicStore: Send {
    fn get(&self, table: AgcTable, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError>;

    /// **Where this store's poison marker also lives, outside the store itself** (DW-166, D-81 §7): a file beside the
    /// environment's data, so a fault in the store that stops the in-store marker from being written does not stop this one.
    /// `None` for a store that has no directory (the in-memory store, unless a test gives it one).
    fn poison_sidecar(&self) -> Option<PoisonSidecar> {
        None
    }

    /// Applies every op, in order, across every table named: **all of them or none of them**. A failure at any point
    /// (including an injected fault) leaves the store exactly as it was.
    fn commit_batch(&mut self, ops: &[StagedOp]) -> Result<(), StoreError>;

    /// **Story 9.1:** the first committed row of `table` at or after `from` whose key starts with `prefix` (see
    /// [`KvStore::seek_prefix`]). Staged writes are not seen: the staging layer merges them.
    fn seek_prefix(&self, table: AgcTable, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError>;

    /// **Tests only** (`cfg(test)` or the `fault-injection` feature). Makes the write at `index` of the next
    /// `commit_batch` fail (the batch is then abandoned, as a crash at that write would abandon it). `index ==
    /// ops.len()` fails after the last write and before the commit; an index past that is a bug in the test and panics
    /// (a fault that can never fire would silently inject nothing). One-shot: the fault clears when it fires.
    #[cfg(any(test, feature = "fault-injection"))]
    fn inject_fault_at(&mut self, index: Option<usize>) {
        self.inject_fault_in_batch(0, index);
    }

    /// **Tests only.** The same, aimed at a later batch: `batches_to_skip` commits pass untouched, then the fault fires in
    /// the next one. How a test faults the second block of a multi-block rewind. `None` disarms.
    #[cfg(any(test, feature = "fault-injection"))]
    fn inject_fault_in_batch(&mut self, batches_to_skip: usize, index: Option<usize>);

    /// Every committed row of every table, sorted, as `(table, key, value)`, **read in one transaction** so it is a single
    /// point in the store's history. It is the oracle for every determinism and crash assertion, which is why it is
    /// point-in-time and not a table-by-table read. `cfg`-gated like the fault hook: nothing shipped reads a whole store.
    #[cfg(any(test, feature = "fault-injection"))]
    fn snapshot(&self) -> Result<Vec<Row>, StoreError>;
}

#[cfg(any(test, feature = "fault-injection"))]
fn injected(index: usize) -> StoreError {
    StoreError::Backend(format!("injected fault at write index {index}"))
}

/// A fault armed for some later batch.
#[cfg(any(test, feature = "fault-injection"))]
#[derive(Clone, Copy, Debug, Default)]
struct FaultPlan {
    armed: Option<(usize, usize)>,
}

#[cfg(any(test, feature = "fault-injection"))]
impl FaultPlan {
    fn arm(&mut self, batches_to_skip: usize, index: Option<usize>) {
        self.armed = index.map(|i| (batches_to_skip, i));
    }

    /// Called once per batch: the write index to fail in *this* batch, if the plan says so.
    fn next(&mut self, batch_len: usize) -> Option<usize> {
        match self.armed {
            Some((0, index)) => {
                self.armed = None;
                assert!(
                    index <= batch_len,
                    "fault index {index} is past the end of a {batch_len}-write batch: it could never fire"
                );
                Some(index)
            },
            Some((skip, index)) => {
                self.armed = Some((skip - 1, index));
                None
            },
            None => None,
        }
    }
}

/// The in-memory equivalent of the LMDB environment: what every non-LMDB test runs against. Atomic the way LMDB is:
/// a batch that fails part-way is undone, so the maps are as they were.
#[derive(Default)]
pub struct MemAtomicStore {
    tables: BTreeMap<AgcTable, BTreeMap<Vec<u8>, Vec<u8>>>,
    /// A directory for the poison sidecar (tests only give one; the in-memory store has none otherwise).
    sidecar_dir: Option<std::path::PathBuf>,
    #[cfg(any(test, feature = "fault-injection"))]
    faults: FaultPlan,
}

impl MemAtomicStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// An in-memory store whose poison sidecar lives in `dir` (so a test can poison it and reopen).
    pub fn with_poison_sidecar_in(dir: impl Into<std::path::PathBuf>) -> Self {
        MemAtomicStore { sidecar_dir: Some(dir.into()), ..Self::default() }
    }

    #[cfg(any(test, feature = "fault-injection"))]
    fn take_fault(&mut self, batch_len: usize) -> Option<usize> {
        self.faults.next(batch_len)
    }

    #[cfg(not(any(test, feature = "fault-injection")))]
    fn take_fault(&mut self, _batch_len: usize) -> Option<usize> {
        None
    }
}

impl AtomicStore for MemAtomicStore {
    fn poison_sidecar(&self) -> Option<PoisonSidecar> {
        self.sidecar_dir.as_ref().map(PoisonSidecar::in_dir)
    }

    fn get(&self, table: AgcTable, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        Ok(self.tables.get(&table).and_then(|t| t.get(key)).cloned())
    }

    fn seek_prefix(&self, table: AgcTable, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        Ok(self
            .tables
            .get(&table)
            .and_then(|t| super::kv::first_with_prefix(t, prefix, from))
            .map(|(k, v)| (k.clone(), v.clone())))
    }

    fn commit_batch(&mut self, ops: &[StagedOp]) -> Result<(), StoreError> {
        let fault = self.take_fault(ops.len());
        // The prior value of every key touched, in the order touched, so a failure can put them back.
        let mut undo: Vec<(AgcTable, Vec<u8>, Option<Vec<u8>>)> = Vec::with_capacity(ops.len());
        let mut failed: Option<StoreError> = None;
        for (i, op) in ops.iter().enumerate() {
            if fault == Some(i) {
                failed = Some(fault_error(i));
                break;
            }
            let t = self.tables.entry(op.table).or_default();
            let prior = match &op.value {
                Some(v) => t.insert(op.key.clone(), v.clone()),
                None => t.remove(&op.key),
            };
            undo.push((op.table, op.key.clone(), prior));
        }
        if failed.is_none() && fault == Some(ops.len()) {
            failed = Some(fault_error(ops.len()));
        }
        if let Some(e) = failed {
            for (table, key, prior) in undo.into_iter().rev() {
                let t = self.tables.entry(table).or_default();
                match prior {
                    Some(v) => {
                        t.insert(key, v);
                    },
                    None => {
                        t.remove(&key);
                    },
                }
            }
            return Err(e);
        }
        Ok(())
    }

    #[cfg(any(test, feature = "fault-injection"))]
    fn inject_fault_in_batch(&mut self, batches_to_skip: usize, index: Option<usize>) {
        self.faults.arm(batches_to_skip, index);
    }

    #[cfg(any(test, feature = "fault-injection"))]
    fn snapshot(&self) -> Result<Vec<Row>, StoreError> {
        let mut out = Vec::new();
        for (table, rows) in &self.tables {
            for (k, v) in rows {
                out.push((*table, k.clone(), v.clone()));
            }
        }
        Ok(out)
    }
}

#[cfg(any(test, feature = "fault-injection"))]
fn fault_error(index: usize) -> StoreError {
    injected(index)
}

/// Without the hook there is no fault to name; the arms that build one are unreachable, since `take_fault` is `None`.
#[cfg(not(any(test, feature = "fault-injection")))]
fn fault_error(index: usize) -> StoreError {
    StoreError::Backend(format!("write {index} failed"))
}

/// Why one attempt at the LMDB write failed.
enum LmdbWriteFailure {
    /// `MDB_MAP_FULL`: grow the map and run the whole batch again.
    MapFull,
    Other(StoreError),
}

/// AGC's consensus tables in one LMDB environment, written by **one write transaction per batch**. See the invariant at
/// the top of this file: the environment is private, there is one store per path in this process, and reads never outlive
/// a `&self` call.
pub struct LmdbAtomicStore {
    path: std::path::PathBuf,
    env: ChainStateLmdb,
    config: LMDBConfig,
    #[cfg(any(test, feature = "fault-injection"))]
    faults: FaultPlan,
}

impl LmdbAtomicStore {
    /// Opens (creating if needed) the environment at `path`. **The only constructor**: there is no way to hand this store
    /// an environment some other code also holds. Refuses a path this process already has open.
    pub fn open(path: impl AsRef<std::path::Path>, config: LMDBConfig) -> Result<Self, StoreError> {
        let dir = path.as_ref().to_path_buf();
        let env = open_chain_state_env(path, config.clone())?;
        Ok(LmdbAtomicStore {
            path: dir,
            env,
            config,
            #[cfg(any(test, feature = "fault-injection"))]
            faults: FaultPlan::default(),
        })
    }

    /// The environment's current map size in bytes: what the `LMDBConfig` it was opened with actually did (Story 2.6f, D-95 (c)).
    pub fn map_size_bytes(&self) -> Result<usize, StoreError> {
        self.env
            .roots
            .env_arc()
            .info()
            .map(|i| i.mapsize)
            .map_err(|e| StoreError::Backend(e.to_string()))
    }

    #[cfg(any(test, feature = "fault-injection"))]
    fn take_fault(&mut self, batch_len: usize) -> Option<usize> {
        self.faults.next(batch_len)
    }

    #[cfg(not(any(test, feature = "fault-injection")))]
    fn take_fault(&mut self, _batch_len: usize) -> Option<usize> {
        None
    }

    /// One attempt: one write transaction over every op. A failure drops the transaction, which aborts it (fact 4).
    fn try_write(&self, ops: &[StagedOp], fault: Option<usize>) -> Result<(), LmdbWriteFailure> {
        let other = |e: lmdb_error::Error| match e {
            lmdb_error::Error::Code(lmdb_error::MAP_FULL) => LmdbWriteFailure::MapFull,
            e => LmdbWriteFailure::Other(StoreError::from(e)),
        };
        let env = self.env.table(AgcTable::Chain).env_arc();
        let txn = WriteTransaction::new(env).map_err(other)?;
        {
            let mut access = txn.access();
            for (i, op) in ops.iter().enumerate() {
                if fault == Some(i) {
                    return Err(LmdbWriteFailure::Other(fault_error(i)));
                }
                let db = self.env.table(op.table).database();
                match &op.value {
                    Some(v) => {
                        // The encoding `LmdbKvStore::put` writes: the value as a bincode `Vec<u8>`.
                        let encoded = bincode::serialize(v)
                            .map_err(|e| LmdbWriteFailure::Other(StoreError::Backend(e.to_string())))?;
                        access.put(&db, op.key.as_slice(), &encoded, put::Flags::empty()).map_err(other)?;
                    },
                    None => {
                        access.del_key(&db, op.key.as_slice()).to_opt().map_err(other)?;
                    },
                }
            }
        }
        if fault == Some(ops.len()) {
            return Err(LmdbWriteFailure::Other(fault_error(ops.len())));
        }
        txn.commit().map_err(other)
    }

    /// Reads every table in **one** `ReadTransaction`, calling `between` after each table is read (a test's hook for
    /// writing in the middle of a snapshot, to prove the snapshot does not see it).
    #[cfg(any(test, feature = "fault-injection"))]
    fn snapshot_with(&self, mut between: impl FnMut()) -> Result<Vec<Row>, StoreError> {
        let backend = StoreError::from;
        // Every table lives in this one environment, so one transaction names them all.
        let txn = ReadTransaction::new(self.env.table(AgcTable::Chain).env_arc()).map_err(backend)?;
        let access = txn.access();
        let mut out = Vec::new();
        for table in AgcTable::ALL {
            let db = self.env.table(table).database();
            let mut cursor = txn.cursor(db.clone()).map_err(backend)?;
            let mut row = cursor.first::<[u8], [u8]>(&access).to_opt().map_err(backend)?;
            while let Some((k, v)) = row {
                let raw = decode_stored(self.env.table(table).table_name(), k, v)?;
                out.push((table, k.to_vec(), raw));
                row = cursor.next::<[u8], [u8]>(&access).to_opt().map_err(backend)?;
            }
            between();
        }
        Ok(out)
    }
}

impl AtomicStore for LmdbAtomicStore {
    fn poison_sidecar(&self) -> Option<PoisonSidecar> {
        Some(PoisonSidecar::in_dir(&self.path))
    }

    fn get(&self, table: AgcTable, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        self.env.table(table).get(key)
    }

    /// One read transaction and one cursor `seek_range_k`: the first key at or after `from` (or `prefix`, if that is later),
    /// kept only if it starts with `prefix`. The value is decoded the way `LmdbKvStore::get` decodes it (a bincode `Vec<u8>`).
    fn seek_prefix(&self, table: AgcTable, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        use lmdb_zero::{traits::LmdbResultExt, ReadTransaction};
        let backend = StoreError::from;
        let start: &[u8] = if from < prefix { prefix } else { from };
        let txn = ReadTransaction::new(self.env.table(AgcTable::Chain).env_arc()).map_err(backend)?;
        let access = txn.access();
        let db = self.env.table(table).database();
        let mut cursor = txn.cursor(db.clone()).map_err(backend)?;
        let hit = cursor.seek_range_k::<[u8], [u8]>(&access, start).to_opt().map_err(backend)?;
        match hit {
            Some((k, v)) if k.starts_with(prefix) => {
                let raw = decode_stored(self.env.table(table).table_name(), k, v)?;
                Ok(Some((k.to_vec(), raw)))
            },
            _ => Ok(None),
        }
    }

    fn commit_batch(&mut self, ops: &[StagedOp]) -> Result<(), StoreError> {
        let fault = self.take_fault(ops.len());
        let batch_bytes: usize = ops.iter().map(|op| op.key.len() + op.value.as_ref().map_or(0, Vec::len)).sum();
        // The same bound `LmdbKvStore::apply_batch` uses: grow this many times (up to 1 GB) before giving up.
        let max_resizes = (1024usize * 1024 * 1024)
            .checked_div(self.config.grow_size_bytes())
            .unwrap_or(1)
            .max(1);
        for _ in 0..max_resizes {
            match self.try_write(ops, fault) {
                Ok(()) => return Ok(()),
                Err(LmdbWriteFailure::Other(e)) => return Err(e),
                Err(LmdbWriteFailure::MapFull) => {
                    let env = self.env.table(AgcTable::Chain).env_arc();
                    // SAFETY: `mdb_env_set_mapsize` requires that no transaction of any kind is active in this process on
                    // this environment. That holds by facts 1-4 at the top of this file. Do not restate them here: a
                    // paraphrase at the site has already drifted from them twice.
                    unsafe {
                        LMDBStore::resize(&env, &self.config, Some(batch_bytes)).map_err(StoreError::from)?;
                    }
                },
            }
        }
        Err(StoreError::Backend(format!(
            "commit_batch: the LMDB map is still full after {max_resizes} resizes"
        )))
    }

    #[cfg(any(test, feature = "fault-injection"))]
    fn inject_fault_in_batch(&mut self, batches_to_skip: usize, index: Option<usize>) {
        self.faults.arm(batches_to_skip, index);
    }

    #[cfg(any(test, feature = "fault-injection"))]
    fn snapshot(&self) -> Result<Vec<Row>, StoreError> {
        self.snapshot_with(|| {})
    }
}

struct Staged {
    base: Box<dyn AtomicStore>,
    /// The writes of the block in progress, last write per key, in `(table, key)` order: the same order every time, so
    /// "write index i" names the same write on every run.
    pending: BTreeMap<(AgcTable, Vec<u8>), Option<Vec<u8>>>,
    /// Set when the lock was found poisoned: a thread panicked while it held the staging, so what is staged may be half a
    /// block. Everything then refuses, for good (D-53): the staging is discarded and **never committed**.
    broken: bool,
}

/// The engines' view of storage: reads see the committed state plus what this block has staged; writes are staged until
/// [`StagedChain::commit`].
#[derive(Clone)]
pub struct StagedChain {
    inner: Arc<Mutex<Staged>>,
}

fn poisoned() -> StoreError {
    StoreError::Backend(
        "the staging lock was poisoned by a panic: the half-staged block was discarded and this chain state is broken; \
         restart the node"
            .into(),
    )
}

impl StagedChain {
    pub fn new(base: Box<dyn AtomicStore>) -> Self {
        StagedChain { inner: Arc::new(Mutex::new(Staged { base, pending: BTreeMap::new(), broken: false })) }
    }

    /// Takes the lock. **A poisoned lock means a panic happened while a block was half staged**, and what is in `pending`
    /// could be any prefix of that block's writes. The answer is never to use it: the staging is cleared and the chain is
    /// marked broken, and every operation after that refuses (`commit` included). (Before D-53 this recovered the
    /// guard with `into_inner()` and went on to commit, which satisfied the letter of "one atomic write per block" while
    /// committing a half-written block.)
    fn lock(&self) -> MutexGuard<'_, Staged> {
        match self.inner.lock() {
            Ok(guard) => guard,
            Err(poison) => {
                // `into_inner` here only reaches the flag and the map in order to clear and set them; nothing is committed.
                let mut guard = poison.into_inner();
                guard.pending.clear();
                guard.broken = true;
                guard
            },
        }
    }

    /// The base store's poison sidecar (DW-166), if it has one.
    pub fn poison_sidecar(&self) -> Option<PoisonSidecar> {
        self.lock().base.poison_sidecar()
    }

    /// True once the staging lock was poisoned: the chain state that owns this must refuse everything from then on.
    pub fn is_broken(&self) -> bool {
        self.lock().broken
    }

    /// The staged [`KvStore`] of one table. Hand this to an engine in place of a direct store.
    pub fn table(&self, table: AgcTable) -> Box<dyn KvStore> {
        Box::new(StagedTable { chain: self.clone(), table })
    }

    /// How many writes are staged.
    pub fn staged_len(&self) -> usize {
        self.lock().pending.len()
    }

    /// The staged writes, in the order they will be applied.
    pub fn staged_ops(&self) -> Vec<StagedOp> {
        self.lock()
            .pending
            .iter()
            .map(|((table, key), value)| StagedOp { table: *table, key: key.clone(), value: value.clone() })
            .collect()
    }

    /// Writes everything staged as **one atomic batch**, then clears it. On failure nothing was written and the staged
    /// writes are left in place: the caller discards them ([`StagedChain::discard`]) and rebuilds its engines. A broken
    /// staging never commits.
    pub fn commit(&self) -> Result<usize, StoreError> {
        let mut inner = self.lock();
        if inner.broken {
            return Err(poisoned());
        }
        let ops: Vec<StagedOp> = inner
            .pending
            .iter()
            .map(|((table, key), value)| StagedOp { table: *table, key: key.clone(), value: value.clone() })
            .collect();
        inner.base.commit_batch(&ops)?;
        inner.pending.clear();
        Ok(ops.len())
    }

    /// Forgets every staged write.
    pub fn discard(&self) {
        self.lock().pending.clear();
    }

    /// **Tests only**: see [`AtomicStore::inject_fault_at`].
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn inject_fault_at(&self, index: Option<usize>) {
        self.lock().base.inject_fault_at(index);
    }

    /// **Tests only**: see [`AtomicStore::inject_fault_in_batch`].
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn inject_fault_in_batch(&self, batches_to_skip: usize, index: Option<usize>) {
        self.lock().base.inject_fault_in_batch(batches_to_skip, index);
    }

    /// Every committed row (staged writes excluded), from one point in the store's history: see [`AtomicStore::snapshot`].
    ///
    /// **A broken staging refuses** (D-55, the split the room left open; Jean and Ege's side). A broken chain never commits, so
    /// the committed rows are the last good state and the read would be *correct*: but this is the oracle every atomicity and
    /// determinism assertion reads, and an oracle that answers from a chain that is poisoned would let a test read a broken
    /// state as a valid one, quietly voiding the evidence it exists to give. A test that needs the rows of a broken chain
    /// (to show a half block never reached them) asks for them by that name: `snapshot_of_broken`.
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn snapshot(&self) -> Result<Vec<Row>, StoreError> {
        let inner = self.lock();
        if inner.broken {
            return Err(poisoned());
        }
        inner.base.snapshot()
    }

    /// **Tests only**: the committed rows whether or not the staging is broken.
    #[cfg(test)]
    pub(crate) fn snapshot_of_broken(&self) -> Result<Vec<Row>, StoreError> {
        self.lock().base.snapshot()
    }

    /// **Tests only**: poisons the staging lock the way a panicking engine would.
    #[cfg(test)]
    pub(crate) fn poison_for_test(&self) {
        let chain = self.clone();
        let _ = std::thread::spawn(move || {
            let _guard = chain.inner.lock().unwrap();
            panic!("a panic while a block is half staged");
        })
        .join();
    }
}

struct StagedTable {
    chain: StagedChain,
    table: AgcTable,
}

impl KvStore for StagedTable {
    fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
        let inner = self.chain.lock();
        if inner.broken {
            return Err(poisoned());
        }
        match inner.pending.get(&(self.table, key.to_vec())) {
            Some(staged) => Ok(staged.clone()),
            None => inner.base.get(self.table, key),
        }
    }

    /// The block's staged writes laid over the committed rows (Story 9.1): the pending entries of THIS table, merged with the base.
    fn seek_prefix(&self, prefix: &[u8], from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
        let inner = self.chain.lock();
        if inner.broken {
            return Err(poisoned());
        }
        let table = self.table;
        super::kv::merged_seek(
            prefix,
            from,
            |at| {
                let start = if at < prefix { prefix } else { at };
                inner
                    .pending
                    .range((table, start.to_vec())..)
                    .next()
                    .filter(|((t, k), _)| *t == table && k.starts_with(prefix))
                    .map(|((_, k), v)| (k.clone(), v.clone()))
            },
            |p, f| inner.base.seek_prefix(table, p, f),
        )
    }

    fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
        let mut inner = self.chain.lock();
        if inner.broken {
            return Err(poisoned());
        }
        inner.pending.insert((self.table, key.to_vec()), Some(value.to_vec()));
        Ok(())
    }

    fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
        let mut inner = self.chain.lock();
        if inner.broken {
            return Err(poisoned());
        }
        inner.pending.insert((self.table, key.to_vec()), None);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn op(table: AgcTable, key: &[u8], value: Option<&[u8]>) -> StagedOp {
        StagedOp { table, key: key.to_vec(), value: value.map(<[u8]>::to_vec) }
    }

    fn stores() -> Vec<(&'static str, Box<dyn AtomicStore>, Option<tempfile::TempDir>)> {
        let dir = tempfile::tempdir().expect("tempdir");
        let lmdb = LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).expect("open");
        vec![("mem", Box::new(MemAtomicStore::new()), None), ("lmdb", Box::new(lmdb), Some(dir))]
    }

    /// The property the whole story rests on, on both backends: a fault at **every** write index of a batch that spans
    /// every table leaves the store exactly as it was, and the same batch without the fault then lands whole.
    #[test]
    fn agc_state_a_fault_at_every_write_index_leaves_every_table_untouched() {
        for (name, mut store, _dir) in stores() {
            // Prior state, so overwrites and deletes are in the batch too.
            let prior: Vec<StagedOp> = AgcTable::ALL
                .iter()
                .map(|t| op(*t, b"old", Some(format!("prior {}", t.name()).as_bytes())))
                .collect();
            store.commit_batch(&prior).unwrap();
            let before = store.snapshot().unwrap();

            let mut batch = Vec::new();
            for t in AgcTable::ALL {
                batch.push(op(t, b"new", Some(b"fresh")));
                batch.push(op(t, b"old", Some(b"overwritten")));
            }
            batch.push(op(AgcTable::Roots, b"old", None));
            batch.push(op(AgcTable::Chain, b"never there", None));

            for i in 0..=batch.len() {
                store.inject_fault_at(Some(i));
                assert!(store.commit_batch(&batch).is_err(), "{name}: the fault at {i} must fail the batch");
                assert_eq!(store.snapshot().unwrap(), before, "{name}: a fault at write {i} must leave nothing behind");
            }
            // The fault is one-shot, and the same batch then commits whole.
            store.commit_batch(&batch).unwrap();
            let after = store.snapshot().unwrap();
            assert_ne!(after, before, "{name}");
            assert_eq!(store.get(AgcTable::Roots, b"old").unwrap(), None, "{name}: the delete landed");
            for t in AgcTable::ALL {
                assert_eq!(store.get(t, b"new").unwrap(), Some(b"fresh".to_vec()), "{name}: {}", t.name());
            }
        }
    }

    #[test]
    fn agc_state_a_staged_table_reads_its_own_writes_and_writes_nothing_until_commit() {
        for (name, store, _dir) in stores() {
            let chain = StagedChain::new(store);
            let mut cells = chain.table(AgcTable::NotesCells);
            let mut roots = chain.table(AgcTable::Roots);
            cells.put(b"k", b"v").unwrap();
            roots.put(b"k", b"w").unwrap();
            assert_eq!(cells.get(b"k").unwrap(), Some(b"v".to_vec()), "{name}: reads its own staged write");
            assert_eq!(roots.get(b"k").unwrap(), Some(b"w".to_vec()), "{name}: tables do not collide");
            assert!(chain.snapshot().unwrap().is_empty(), "{name}: nothing reached the store");
            assert_eq!(chain.staged_len(), 2);

            assert_eq!(chain.commit().unwrap(), 2);
            assert_eq!(chain.staged_len(), 0);
            assert_eq!(chain.snapshot().unwrap().len(), 2);
            cells.delete(b"k").unwrap();
            assert_eq!(cells.get(b"k").unwrap(), None, "{name}: a staged delete hides a committed row");
            assert_eq!(chain.snapshot().unwrap().len(), 2, "{name}: and writes nothing yet");
            chain.discard();
            assert_eq!(cells.get(b"k").unwrap(), Some(b"v".to_vec()), "{name}: discard forgets the staged delete");
        }
    }

    /// Story 9.1: the prefix seek lazy expiry stands on, on both backends and through both layers (the block's staging over the
    /// committed rows, and the judging pass's scratch view over that): it merges the layers in key order, a staged delete hides a
    /// committed row, a staged row shows through, a key outside the prefix or in another table never answers, and a seek is read-only.
    #[test]
    fn agc_state_a_prefix_seek_merges_committed_and_staged_rows_in_key_order_on_both_backends() {
        use crate::chain_storage::kv::OverlayKvStore;
        for (name, store, _dir) in stores() {
            let chain = StagedChain::new(store);
            let mut t = chain.table(AgcTable::Awards);
            for k in [&b"a1"[..], b"a3", b"a5", b"b1", b"b2"] {
                t.put(k, k).unwrap();
            }
            chain.table(AgcTable::Roots).put(b"a0", b"other table").unwrap();
            chain.commit().unwrap();
            // Staged on top: a new row between, a delete of a committed one, a new row before them all, a delete of a whole prefix.
            t.put(b"a2", b"staged").unwrap();
            t.delete(b"a3").unwrap();
            t.put(b"a0", b"staged first").unwrap();
            t.delete(b"b1").unwrap();
            t.delete(b"b2").unwrap();
            let seek = |t: &dyn KvStore, prefix: &[u8], from: &[u8]| t.seek_prefix(prefix, from).unwrap();
            assert_eq!(seek(&*t, b"a", b"a"), Some((b"a0".to_vec(), b"staged first".to_vec())), "{name}: a staged row sorts first");
            assert_eq!(seek(&*t, b"a", b"a0\0"), Some((b"a1".to_vec(), b"a1".to_vec())), "{name}: a committed row");
            assert_eq!(seek(&*t, b"a", b"a1\0"), Some((b"a2".to_vec(), b"staged".to_vec())), "{name}: a staged row between");
            assert_eq!(seek(&*t, b"a", b"a2\0"), Some((b"a5".to_vec(), b"a5".to_vec())), "{name}: the staged delete hides a3");
            assert_eq!(seek(&*t, b"a", b"a5\0"), None, "{name}: past the last");
            assert_eq!(seek(&*t, b"b", b"b"), None, "{name}: every row of the prefix is deleted");
            assert_eq!(seek(&*t, b"c", b"c"), None, "{name}: no such prefix");
            assert_eq!(seek(&*t, b"a", b""), Some((b"a0".to_vec(), b"staged first".to_vec())), "{name}: from before the prefix starts at it");
            assert_eq!(seek(&*t, b"a1", b"a"), Some((b"a1".to_vec(), b"a1".to_vec())), "{name}: a longer prefix");
            assert_eq!(chain.table(AgcTable::Roots).seek_prefix(b"a", b"a").unwrap(), Some((b"a0".to_vec(), b"other table".to_vec())), "{name}: tables do not mix");
            assert_eq!(chain.staged_len(), 5, "{name}: a seek stages nothing");
            // The scratch view over the staging: its own writes merge in, and the staging underneath is untouched.
            let mut scratch = OverlayKvStore::over(chain.table(AgcTable::Awards));
            scratch.put(b"a4", b"scratch").unwrap();
            scratch.delete(b"a2").unwrap();
            assert_eq!(seek(&scratch, b"a", b"a1\0"), Some((b"a4".to_vec(), b"scratch".to_vec())), "{name}: the scratch delete hides a staged row");
            assert_eq!(seek(&*t, b"a", b"a1\0"), Some((b"a2".to_vec(), b"staged".to_vec())), "{name}: and the staging does not see the scratch");
        }
    }

    /// A failed commit keeps the staging in place and the store untouched; `discard` then drops it.
    #[test]
    fn agc_state_a_failed_commit_writes_nothing_and_discard_clears_the_staging() {
        for (name, store, _dir) in stores() {
            let chain = StagedChain::new(store);
            let mut t = chain.table(AgcTable::Nullifiers);
            t.put(b"a", b"1").unwrap();
            t.put(b"b", b"2").unwrap();
            chain.inject_fault_at(Some(1));
            assert!(chain.commit().is_err(), "{name}");
            assert!(chain.snapshot().unwrap().is_empty(), "{name}");
            assert_eq!(chain.staged_len(), 2, "{name}: the staging survives a failed commit");
            chain.discard();
            assert_eq!(chain.staged_len(), 0);
            assert_eq!(chain.commit().unwrap(), 0, "{name}: an empty batch commits trivially");
        }
    }

    /// `LMDB`'s map grows under a batch that does not fit, exactly as `LmdbKvStore::apply_batch` does.
    #[test]
    fn agc_state_a_batch_larger_than_the_map_grows_it() {
        let dir = tempfile::tempdir().expect("tempdir");
        let config = LMDBConfig::new_from_mb(
            1,
            1,
            0,
            false,
            tari_storage::lmdb_store::DEFAULT_LMDB_COMPACTION_MIN_FREE_BYTES,
        );
        let mut store = LmdbAtomicStore::open(dir.path(), config).expect("open");
        let value = vec![9u8; 64 * 1024];
        let batch: Vec<StagedOp> = (0u32..64)
            .map(|i| op(AgcTable::BlockWidths, &i.to_be_bytes(), Some(&value)))
            .collect();
        store.commit_batch(&batch).expect("4 MB into a 1 MB map must grow it");
        assert_eq!(store.get(AgcTable::BlockWidths, &63u32.to_be_bytes()).unwrap(), Some(value));
    }

    // ---- D-53: the invariant under the `unsafe` resize, the oracle, the poisoned lock, the hook ---------------------

    /// Facts 1 and 2 of the resize invariant: no second handle on one environment. A path this process has open cannot be
    /// opened again, and it is free again the moment the store is dropped (the crash tests reopen after a drop).
    #[test]
    fn agc_state_a_second_store_on_an_open_path_is_refused_and_the_path_frees_on_drop() {
        let dir = tempfile::tempdir().expect("tempdir");
        let first = LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).expect("first open");
        let second = LmdbAtomicStore::open(dir.path(), LMDBConfig::default());
        assert!(second.is_err(), "a second handle on one environment must be refused");
        drop(first);
        LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).expect("the path is free once the store is dropped");
    }

    /// **The oracle is point-in-time.** A commit that lands *between* the tables of a snapshot (here, after every table
    /// is read) is invisible to it: all sixteen tables show the same commit. Sixteen read transactions, one per table (the shape this
    /// replaced), would show the old value in the first table and the new one in the rest.
    #[test]
    fn agc_state_a_snapshot_is_one_point_in_time_even_when_a_commit_lands_between_its_tables() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mut store = LmdbAtomicStore::open(dir.path(), LMDBConfig::default()).expect("open");
        let ops_for = |value: &'static [u8]| -> Vec<StagedOp> { AgcTable::ALL.iter().map(|t| op(*t, b"n", Some(value))).collect() };
        store.commit_batch(&ops_for(b"0")).unwrap();
        let landed = std::cell::Cell::new(0usize);
        let snap = store
            .snapshot_with(|| {
                // Runs after each table is read: the first call commits a new value into every table.
                if landed.get() == 0 {
                    assert!(store.try_write(&ops_for(b"1"), None).is_ok(), "a writer may commit while a reader is open");
                }
                landed.set(landed.get() + 1);
            })
            .unwrap();
        assert_eq!(snap.len(), AgcTable::ALL.len());
        for (t, _, v) in &snap {
            assert_eq!(v.as_slice(), b"0", "{}: the snapshot must not see a commit that landed after it began", t.name());
        }
        let after = store.snapshot().unwrap();
        assert!(after.iter().all(|(_, _, v)| v.as_slice() == b"1"), "and a later snapshot sees the new commit in every table");
    }

    /// A poisoned staging lock marks the chain broken, discards the half-staged block and never commits it.
    #[test]
    fn agc_state_a_poisoned_staging_lock_breaks_the_chain_and_never_commits_the_half_block() {
        for (name, store, _dir) in stores() {
            let chain = StagedChain::new(store);
            let mut t = chain.table(AgcTable::Nullifiers);
            t.put(b"half", b"a block").unwrap();
            assert_eq!(chain.staged_len(), 1);
            chain.poison_for_test();
            assert!(chain.is_broken(), "{name}");
            assert_eq!(chain.staged_len(), 0, "{name}: the half-staged block was discarded");
            assert!(chain.commit().is_err(), "{name}: a broken staging never commits");
            assert!(t.put(b"more", b"x").is_err(), "{name}: and refuses further writes");
            assert!(t.get(b"half").is_err(), "{name}: and reads");
            assert!(chain.snapshot().is_err(), "{name}: the oracle refuses to read a broken chain as if it were valid");
            assert!(chain.snapshot_of_broken().unwrap().is_empty(), "{name}: nothing of the half block reached the store");
        }
    }

    /// A fault index that can never fire is a bug in the test, not a silent no-op.
    #[test]
    #[should_panic(expected = "could never fire")]
    fn agc_state_a_fault_index_past_the_end_of_the_batch_panics_instead_of_injecting_nothing() {
        let mut store = MemAtomicStore::new();
        store.inject_fault_at(Some(5));
        let _ = store.commit_batch(&[op(AgcTable::Roots, b"k", Some(b"v"))]);
    }

    /// A fault aimed at a later batch lets the earlier ones through untouched.
    #[test]
    fn agc_state_a_fault_in_a_later_batch_lets_the_earlier_batches_commit() {
        for (name, mut store, _dir) in stores() {
            store.inject_fault_in_batch(2, Some(0));
            let b = |k: &[u8]| vec![op(AgcTable::Roots, k, Some(b"v"))];
            store.commit_batch(&b(b"1")).unwrap();
            store.commit_batch(&b(b"2")).unwrap();
            assert!(store.commit_batch(&b(b"3")).is_err(), "{name}: the third batch is the faulted one");
            assert_eq!(store.get(AgcTable::Roots, b"3").unwrap(), None, "{name}");
            store.commit_batch(&b(b"3")).unwrap();
            assert_eq!(store.get(AgcTable::Roots, b"2").unwrap(), Some(b"v".to_vec()), "{name}");
        }
    }
}
