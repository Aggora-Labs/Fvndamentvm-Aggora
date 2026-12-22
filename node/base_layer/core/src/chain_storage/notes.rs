// Copyright 2026. The AggoraCoin Project
//
// Story 2.5: AGC's note commitment tree — replaces Tari's UTXO/kernel/SMT tables (Code Map). A Poseidon2
// Merkle tree of depth 40 (README "Story 2.5's tree must have exactly this depth"), append-only, whose every
// internal-node hash is `circuits/payment`'s tagged `H(TAG_NODE, left, right)` (`poseidon2.rs`), so a root
// computed here is bit-for-bit the root the verification key was frozen against.
//
// Each leaf is a note commitment. Alongside it (D-17, 2026-09-22) this module stores the output's 32-byte tag
// field (byte 0 the view tag), indexed two ways: `tag_byte0` serves byte 0 alone, so Story 3.2's scanner never
// transfers a whole output to learn whether it might be its own; `tag_index` is a reverse map from the full
// 32-byte tag to the leaf index(es) that carry it, so an Aztec-style exact-tag lookup can be added later
// without a storage migration (the task this story was given).
//
// Reorg safety (H-2, the matrix's "Reorg" row): every mutation the tree makes while a block is open is
// journaled (`BlockJournal`) with enough information — each overwritten cell's PRIOR value, and which tag-index
// entries were added — to undo the block exactly, in reverse order, however many blocks deep. Internal cells
// are overwritten repeatedly as the tree fills (a leaf's ancestors are shared with every leaf inserted after
// it), so undoing a block by simply shrinking `next_index` is not sound; only replaying each write's own
// recorded "old value" is.
use serde::{Deserialize, Serialize};

#[cfg(any(test, feature = "fault-injection"))]
use crate::chain_storage::kv::ChainStateLmdb;
use crate::chain_storage::{
    kv::{KvStore, MemKvStore, StoreError},
    poseidon2::{Field, Poseidon2, Poseidon2Error},
};

/// Depth of the note tree: the PLONK circuit's (`circuits/plonk/REGISTRY.md`, `circuits/plonk/payment/`), frozen with the verification key.
/// 2^40 leaves, about 5.5e11 notes (D-227, Story 13.11: it was 32, 2^32 = ~4.3B; design.md §3.1, §9).
pub const TREE_DEPTH: u32 = 40;

/// The store's tag field length (D-17, `docs/design.md` section 3.4): 32 bytes, byte 0 the view tag. ⭐ Story 14.8 (D-234) shrinks what a PAYMENT carries on the wire to a
/// 1-byte tag (`validation::payment::TAG_LEN`); the store keeps the 32-byte field reserved at genesis, which a payment's output fills as `[tag, 0, .., 0]`
/// (`blocks/agc_block/notes.rs`), and a coinbase's and a Foundation payment's are 32 bytes on the wire as before (`mechanisms.md` section 6.6 pins the latter).
pub const TAG_FIELD_LEN: usize = 32;
/// One output's tag field as the store keeps it.
pub type TagField = [u8; TAG_FIELD_LEN];

/// The largest `end - start` `view_tags` serves in one call (follow-up review finding, I-10): once this is a
/// live, remote-facing endpoint (D-38), an unbounded range would let any caller impose an O(n) read and
/// allocation on the node for the cost of one request. 1,000,000 outputs is a generous single-request budget
/// even at the 1B-wallet scale (`docs/design.md` §9: ~92,592 outputs a block), so an honest scanner paging
/// through history in reasonably-sized chunks is never affected; a caller wanting more must ask again.
pub const MAX_VIEW_TAG_RANGE: u64 = 1_000_000;

#[derive(Debug, thiserror::Error)]
pub enum NoteTreeError {
    #[error("the note tree is full: depth {depth} holds at most {capacity} leaves (design.md §9's ~4.3B boundary)")]
    Full { depth: u32, capacity: u64 },
    #[error("a tag field must be exactly {expected} bytes (D-17), got {actual}")]
    BadTagLength { expected: usize, actual: usize },
    #[error("a stored field element was not 32 bytes")]
    BadFieldLength,
    #[error("append_output called with no open block; call begin_block first")]
    NoOpenBlock,
    #[error("a block is already open (begin_block and rollback_to both need none open); call commit_block first")]
    BlockAlreadyOpen,
    #[error("begin_block({got}) is not sequential after the current tip ({expected})")]
    NonSequentialHeight { expected: u64, got: u64 },
    #[error("the tip height is already u64::MAX; there is no next height to begin a block at")]
    HeightOverflow,
    #[error("rollback_to called before any block was ever committed")]
    NoHistory,
    #[error("rollback_to({0}) is at or after the current tip; that is not a rollback")]
    CannotRollForward(u64),
    #[error("no journal recorded for height {0} (a reorg deeper than any retained journal, or a bug)")]
    MissingJournal(u64),
    #[error("index {index} is out of range: only {next_index} leaves have ever been appended")]
    IndexOutOfRange { index: u64, next_index: u64 },
    #[error("depth {0} is unsupported: capacity() = 1 << depth needs depth < 64 (TREE_DEPTH is frozen at 40)")]
    BadDepth(u32),
    #[error("the store was built at depth {stored}, but was reopened at depth {requested}")]
    DepthMismatch { stored: u32, requested: u32 },
    #[error("the tag index and its undo journal have desynced: {0}")]
    TagIndexDesync(String),
    #[error("view_tags: index {0} is within [start, next_index) but has no stored tag (storage desync, not a caller error)")]
    MissingTagInRange(u64),
    #[error("view_tags: requested range is {requested} outputs, over the {max} limit (I-10)")]
    ViewTagRangeTooLarge { requested: u64, max: u64 },
    #[error("storage error: {0}")]
    Store(#[from] StoreError),
    #[error("hash error: {0}")]
    Hash(#[from] Poseidon2Error),
    #[error("(de)serialisation error: {0}")]
    Serde(String),
}

fn bytes_to_field(b: &[u8]) -> Result<Field, NoteTreeError> {
    b.try_into().map_err(|_| NoteTreeError::BadFieldLength)
}

fn u64_key(x: u64) -> [u8; 8] {
    x.to_be_bytes()
}

fn cell_key(level: u32, index: u64) -> [u8; 12] {
    let mut k = [0u8; 12];
    k[..4].copy_from_slice(&level.to_be_bytes());
    k[4..].copy_from_slice(&index.to_be_bytes());
    k
}

fn ser<T: Serialize>(v: &T) -> Result<Vec<u8>, NoteTreeError> {
    bincode::serialize(v).map_err(|e| NoteTreeError::Serde(e.to_string()))
}

fn de<T: for<'a> Deserialize<'a>>(b: &[u8]) -> Result<T, NoteTreeError> {
    bincode::deserialize(b).map_err(|e| NoteTreeError::Serde(e.to_string()))
}

/// One cell overwritten (or newly written) while a block was open, and what it held immediately before —
/// `None` if the key was previously absent (i.e. equal to that level's zero hash), so undoing it means
/// deleting the key, not writing a value.
#[derive(Debug, Serialize, Deserialize)]
struct CellUndo {
    level: u32,
    index: u64,
    old: Option<Field>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct BlockJournal {
    leaves_appended: u64,
    cells: Vec<CellUndo>,
    tag_index_adds: Vec<(TagField, u64)>,
}

/// The five namespaces the tree needs, each an independent `KvStore` so a byte-0 read never touches the
/// others. `in_memory()` is what every non-LMDB-specific test in this story runs against;
/// `from_lmdb_env` shares one `ChainStateLmdb` (one file) with `roots.rs` and `nullifiers.rs`.
pub struct NoteTreeStorage {
    cells: Box<dyn KvStore>,
    tag_fields: Box<dyn KvStore>,
    tag_byte0: Box<dyn KvStore>,
    tag_index: Box<dyn KvStore>,
    journal: Box<dyn KvStore>,
}

impl NoteTreeStorage {
    pub fn in_memory() -> Self {
        NoteTreeStorage {
            cells: Box::new(MemKvStore::new()),
            tag_fields: Box::new(MemKvStore::new()),
            tag_byte0: Box::new(MemKvStore::new()),
            tag_index: Box::new(MemKvStore::new()),
            journal: Box::new(MemKvStore::new()),
        }
    }

    /// The five namespaces over any stores: Story 2.6b hands this *staged* tables (`atomic::StagedChain::table`), so the
    /// tree's writes persist only when the caller commits the whole block's batch.
    pub fn from_stores(
        cells: Box<dyn KvStore>,
        tag_fields: Box<dyn KvStore>,
        tag_byte0: Box<dyn KvStore>,
        tag_index: Box<dyn KvStore>,
        journal: Box<dyn KvStore>,
    ) -> Self {
        NoteTreeStorage { cells, tag_fields, tag_byte0, tag_index, journal }
    }

    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_lmdb_env(env: &ChainStateLmdb) -> Self {
        NoteTreeStorage {
            cells: Box::new(env.notes_cells.clone()),
            tag_fields: Box::new(env.notes_tag_fields.clone()),
            tag_byte0: Box::new(env.notes_tag_byte0.clone()),
            tag_index: Box::new(env.notes_tag_index.clone()),
            journal: Box::new(env.notes_journal.clone()),
        }
    }
}

pub struct NoteTree {
    storage: NoteTreeStorage,
    depth: u32,
    /// `zero[l]`: the root of an empty subtree of height `l`. `zero[0] = 0`; `zero[i+1] = H_node(zero[i],
    /// zero[i])` (README §3.3).
    zero: Vec<Field>,
    next_index: u64,
    tip_height: Option<u64>,
    open_height: Option<u64>,
    /// `next_index` as `begin_block` found it: what `abort_block` returns the tree to.
    open_next_index: u64,
    pending_leaves: u64,
    pending_cells: Vec<CellUndo>,
    pending_tag_adds: Vec<(TagField, u64)>,
}

/// Single-byte keys into the journal store for the values that must survive a process restart. Every
/// real height key (`u64_key`) is exactly 8 bytes, so a 1-byte key here can never collide with one, whatever
/// height a node reaches — no separate "meta" table is needed for two values this small.
const META_NEXT_INDEX: [u8; 1] = [0xFE];
const META_TIP_HEIGHT: [u8; 1] = [0xFD];
/// The depth the store was built at. The zero hashes and `root()`'s cell both depend on it, so reopening a store
/// at another depth would silently read the wrong root; `new` refuses that instead.
const META_DEPTH: [u8; 1] = [0xFC];

impl NoteTree {
    /// Builds the zero hashes fresh (40 calls at `TREE_DEPTH`) and either opens an empty tree or, if `storage`
    /// already holds a committed tree (`NoteTreeStorage::from_lmdb_env` pointed at an existing environment),
    /// restores `next_index` and `tip_height` from the two counters `commit_block`/`rollback_to` keep
    /// checkpointed alongside the journal — so a node restart picks the tree back up where it left off without
    /// replaying anything.
    pub fn new(mut storage: NoteTreeStorage, depth: u32, hasher: &mut Poseidon2) -> Result<Self, NoteTreeError> {
        if depth >= 64 {
            return Err(NoteTreeError::BadDepth(depth));
        }
        match storage.journal.get(&META_DEPTH)? {
            Some(b) => {
                let stored = u32::from_be_bytes(b.try_into().map_err(|_| NoteTreeError::BadFieldLength)?);
                if stored != depth {
                    return Err(NoteTreeError::DepthMismatch {
                        stored,
                        requested: depth,
                    });
                }
            },
            None => storage.journal.put(&META_DEPTH, &depth.to_be_bytes())?,
        }
        let mut zero = vec![[0u8; 32]];
        for l in 0..depth {
            let z = zero[l as usize];
            zero.push(hasher.node(&z, &z)?);
        }
        let next_index = match storage.journal.get(&META_NEXT_INDEX)? {
            Some(b) => u64::from_be_bytes(b.try_into().map_err(|_| NoteTreeError::BadFieldLength)?),
            None => 0,
        };
        let tip_height = match storage.journal.get(&META_TIP_HEIGHT)? {
            Some(b) => Some(u64::from_be_bytes(
                b.try_into().map_err(|_| NoteTreeError::BadFieldLength)?,
            )),
            None => None,
        };
        Ok(NoteTree {
            storage,
            depth,
            zero,
            next_index,
            tip_height,
            open_height: None,
            open_next_index: next_index,
            pending_leaves: 0,
            pending_cells: Vec::new(),
            pending_tag_adds: Vec::new(),
        })
    }

    pub fn depth(&self) -> u32 {
        self.depth
    }

    /// 2^depth: the number of leaves the tree can ever hold (depth 40: about 1.1e12 leaves, D-227).
    pub fn capacity(&self) -> u64 {
        1u64 << self.depth
    }

    pub fn next_index(&self) -> u64 {
        self.next_index
    }

    pub fn tip_height(&self) -> Option<u64> {
        self.tip_height
    }

    pub fn zero_hash(&self, level: u32) -> Field {
        self.zero[level as usize]
    }

    fn cell(&self, level: u32, index: u64) -> Result<Field, NoteTreeError> {
        match self.storage.cells.get(&cell_key(level, index))? {
            Some(bytes) => bytes_to_field(&bytes),
            None => Ok(self.zero[level as usize]),
        }
    }

    fn set_cell(&mut self, level: u32, index: u64, value: Field) -> Result<(), NoteTreeError> {
        let key = cell_key(level, index);
        let old = match self.storage.cells.get(&key)? {
            Some(bytes) => Some(bytes_to_field(&bytes)?),
            None => None,
        };
        self.pending_cells.push(CellUndo { level, index, old });
        self.storage.cells.put(&key, &value)?;
        Ok(())
    }

    pub fn root(&self) -> Result<Field, NoteTreeError> {
        self.cell(self.depth, 0)
    }

    /// Starts the block whose appends will be undoable as a unit. Every `append_output*` call must happen
    /// between a `begin_block` and its matching `commit_block`.
    pub fn begin_block(&mut self, height: u64) -> Result<(), NoteTreeError> {
        if self.open_height.is_some() {
            return Err(NoteTreeError::BlockAlreadyOpen);
        }
        if let Some(tip) = self.tip_height {
            let expected = tip.checked_add(1).ok_or(NoteTreeError::HeightOverflow)?;
            if height != expected {
                return Err(NoteTreeError::NonSequentialHeight { expected, got: height });
            }
        }
        self.open_height = Some(height);
        self.open_next_index = self.next_index;
        self.pending_leaves = 0;
        self.pending_cells.clear();
        self.pending_tag_adds.clear();
        Ok(())
    }

    /// Abandons the open block, undoing every write it made (each overwritten cell restored to its prior value, each
    /// tag-index entry and per-leaf tag record removed) and returning `next_index` to where `begin_block` found it, so
    /// the tree is exactly as it was before `begin_block` (DW-62: there was no way to abort an open block). Used when a
    /// block is rejected after its leaves were staged (a `note_root` that does not match the recomputed root): the
    /// rejection must change nothing.
    pub fn abort_block(&mut self) -> Result<(), NoteTreeError> {
        if self.open_height.is_none() {
            return Err(NoteTreeError::NoOpenBlock);
        }
        // Each undo is taken off its journal only once it has been applied, and put back if it fails: a part-way failure
        // leaves the remaining undos where a retry (or the caller's reload) can still find them, instead of discarding
        // them forever (D-53: this used to `mem::take` both journals before either loop had succeeded).
        while let Some(undo) = self.pending_cells.pop() {
            let key = cell_key(undo.level, undo.index);
            let applied = match undo.old {
                Some(v) => self.storage.cells.put(&key, &v),
                None => self.storage.cells.delete(&key),
            };
            if let Err(e) = applied {
                self.pending_cells.push(undo);
                return Err(e.into());
            }
        }
        while let Some((tag, idx)) = self.pending_tag_adds.pop() {
            if let Err(e) = self.remove_tag_index(&tag, idx) {
                self.pending_tag_adds.push((tag, idx));
                return Err(e);
            }
        }
        for idx in self.open_next_index..self.next_index {
            self.storage.tag_fields.delete(&u64_key(idx))?;
            self.storage.tag_byte0.delete(&u64_key(idx))?;
        }
        self.next_index = self.open_next_index;
        self.pending_leaves = 0;
        self.open_height = None;
        Ok(())
    }

    /// Appends one output: its commitment as the next leaf, and its 32-byte tag field (D-17) alongside it,
    /// indexed both ways. Fails closed at capacity (`NoteTreeError::Full`) rather than wrapping the index.
    pub fn append_output(
        &mut self,
        hasher: &mut Poseidon2,
        commitment: Field,
        tag_field: TagField,
    ) -> Result<u64, NoteTreeError> {
        self.open_height.ok_or(NoteTreeError::NoOpenBlock)?;
        if self.next_index >= self.capacity() {
            return Err(NoteTreeError::Full {
                depth: self.depth,
                capacity: self.capacity(),
            });
        }
        let idx = self.next_index;
        self.set_cell(0, idx, commitment)?;
        let mut cur = commitment;
        let mut cur_idx = idx;
        for level in 0..self.depth {
            let sibling = self.cell(level, cur_idx ^ 1)?;
            let (l, r) = if cur_idx & 1 == 1 {
                (sibling, cur)
            } else {
                (cur, sibling)
            };
            cur = hasher.node(&l, &r)?;
            cur_idx >>= 1;
            self.set_cell(level + 1, cur_idx, cur)?;
        }
        self.storage.tag_fields.put(&u64_key(idx), &tag_field)?;
        self.storage.tag_byte0.put(&u64_key(idx), &[tag_field[0]])?;
        self.add_tag_index(&tag_field, idx)?;
        self.next_index += 1;
        self.pending_leaves += 1;
        Ok(idx)
    }

    /// The wire-decoding boundary (README N-6's analogue for the tree): rejects an output whose tag field is
    /// missing or the wrong length (D-17's "an output without a tag field, or with a tag field of another
    /// length, is invalid") before anything is written.
    pub fn append_output_from_bytes(
        &mut self,
        hasher: &mut Poseidon2,
        commitment: Field,
        tag_field_bytes: &[u8],
    ) -> Result<u64, NoteTreeError> {
        if tag_field_bytes.len() != TAG_FIELD_LEN {
            return Err(NoteTreeError::BadTagLength {
                expected: TAG_FIELD_LEN,
                actual: tag_field_bytes.len(),
            });
        }
        let mut tag_field = [0u8; TAG_FIELD_LEN];
        tag_field.copy_from_slice(tag_field_bytes);
        self.append_output(hasher, commitment, tag_field)
    }

    // The tag field is sender-chosen (D-17): nothing stops a party from reusing one tag across many of their own
    // outputs. The reverse index must therefore cost the same, per output, whether or not its tag has been used
    // before — a single growing `Vec<u64>` re-serialised whole on every insert (the shape this replaced) would
    // cost O(n) per additional output sharing a tag and O(n²) total for n reuses, letting one party's real but
    // ordinary usage impose more aggregate node cost than its own cost rises (AGENTS.md I-10). Instead, each
    // `(tag, output index)` pair gets its own small, fixed-size entry: `tag` alone maps to a live "slot count"
    // (u64), and `tag ++ slot` maps to the leaf index stored there — so one insert is one counter read plus one
    // small write, regardless of how many times the tag was used before.
    //
    // Removal (rollback) only ever needs to pop the highest slot: `rollback_to` undoes a tag's additions in
    // exact reverse insertion order (blocks strictly newest-first, and within a block, `pending_tag_adds` reversed
    // — see `rollback_to` below), so the slot being undone is always the current last one for that tag. This is
    // checked, not just assumed: a mismatch would mean the undo journal and the index have desynced.
    fn tag_slot_key(tag: &TagField, slot: u64) -> [u8; TAG_FIELD_LEN + 8] {
        let mut k = [0u8; TAG_FIELD_LEN + 8];
        k[..TAG_FIELD_LEN].copy_from_slice(tag);
        k[TAG_FIELD_LEN..].copy_from_slice(&slot.to_be_bytes());
        k
    }

    fn tag_slot_count(&self, tag: &TagField) -> Result<u64, NoteTreeError> {
        match self.storage.tag_index.get(tag)? {
            Some(b) => Ok(u64::from_be_bytes(
                b.try_into()
                    .map_err(|_| NoteTreeError::Serde("tag slot count was not 8 bytes".into()))?,
            )),
            None => Ok(0),
        }
    }

    fn tag_index_list(&self, tag: &TagField) -> Result<Vec<u64>, NoteTreeError> {
        let count = self.tag_slot_count(tag)?;
        let mut out = Vec::with_capacity(count as usize);
        for slot in 0..count {
            if let Some(b) = self.storage.tag_index.get(&Self::tag_slot_key(tag, slot))? {
                out.push(u64::from_be_bytes(
                    b.try_into()
                        .map_err(|_| NoteTreeError::Serde("tag slot value was not 8 bytes".into()))?,
                ));
            }
        }
        Ok(out)
    }

    fn add_tag_index(&mut self, tag: &TagField, idx: u64) -> Result<(), NoteTreeError> {
        let slot = self.tag_slot_count(tag)?;
        self.storage
            .tag_index
            .put(&Self::tag_slot_key(tag, slot), &idx.to_be_bytes())?;
        let next_count = slot
            .checked_add(1)
            .ok_or_else(|| NoteTreeError::Serde("a tag's slot count overflowed u64".into()))?;
        self.storage.tag_index.put(tag, &next_count.to_be_bytes())?;
        self.pending_tag_adds.push((*tag, idx));
        Ok(())
    }

    fn remove_tag_index(&mut self, tag: &TagField, idx: u64) -> Result<(), NoteTreeError> {
        let count = self.tag_slot_count(tag)?;
        let last_slot = count
            .checked_sub(1)
            .ok_or_else(|| NoteTreeError::TagIndexDesync(format!("no recorded slots for leaf {idx}'s tag")))?;
        let key = Self::tag_slot_key(tag, last_slot);
        let stored = self
            .storage
            .tag_index
            .get(&key)?
            .ok_or_else(|| NoteTreeError::TagIndexDesync(format!("slot {last_slot} is missing")))?;
        let stored_idx = u64::from_be_bytes(
            stored
                .try_into()
                .map_err(|_| NoteTreeError::Serde("tag slot value was not 8 bytes".into()))?,
        );
        if stored_idx != idx {
            return Err(NoteTreeError::TagIndexDesync(format!(
                "the last slot holds leaf {stored_idx}, but the journal undoes leaf {idx}"
            )));
        }
        self.storage.tag_index.delete(&key)?;
        if last_slot == 0 {
            self.storage.tag_index.delete(tag)?;
        } else {
            self.storage.tag_index.put(tag, &last_slot.to_be_bytes())?;
        }
        Ok(())
    }

    /// Finalises the open block: writes its undo journal (so it can later be rolled back, however deep) and
    /// advances the tip. Returns the tree's root after this block's appends — the value `roots.rs` should
    /// push for this height.
    pub fn commit_block(&mut self) -> Result<Field, NoteTreeError> {
        let height = self.open_height.take().ok_or(NoteTreeError::NoOpenBlock)?;
        let journal = BlockJournal {
            leaves_appended: self.pending_leaves,
            cells: std::mem::take(&mut self.pending_cells),
            tag_index_adds: std::mem::take(&mut self.pending_tag_adds),
        };
        self.storage.journal.put(&u64_key(height), &ser(&journal)?)?;
        self.pending_leaves = 0;
        self.tip_height = Some(height);
        self.storage
            .journal
            .put(&META_NEXT_INDEX, &self.next_index.to_be_bytes())?;
        self.storage.journal.put(&META_TIP_HEIGHT, &height.to_be_bytes())?;
        self.root()
    }

    /// **Story 6.4 (D-224): drops the undo journal of the block at `height`**, which is below the rewind floor and so can never be undone
    /// again. The cells, the tag index and the tree's meta keys are untouched. The caller owns the rule that `height` is strictly below
    /// the floor (`RootWindow::rewind_floor`, the only definition of it) and so below the tip; idempotent.
    pub(crate) fn evict_journal(&mut self, height: u64) -> Result<(), NoteTreeError> {
        self.storage.journal.delete(&u64_key(height))?;
        Ok(())
    }

    /// Undoes every committed block above `target_height`, in reverse order, restoring the tree (cells, the
    /// leaf count, and the tag-value reverse index) to exactly its state as of `target_height`. This is the
    /// "subtle" half of reorg safety the spec calls out for the nullifier set; the tree needs the same care,
    /// because internal cells are overwritten (not merely added) as later leaves are appended, so their prior
    /// value — not just their existence — must be recorded and restored (see the module doc comment).
    pub fn rollback_to(&mut self, target_height: u64) -> Result<(), NoteTreeError> {
        if self.open_height.is_some() {
            return Err(NoteTreeError::BlockAlreadyOpen);
        }
        let tip = self.tip_height.ok_or(NoteTreeError::NoHistory)?;
        if target_height >= tip {
            return Err(NoteTreeError::CannotRollForward(target_height));
        }
        // Read and decode every journal in (target_height, tip] before changing anything, so a missing or
        // corrupt one fails the rollback with the tree untouched, not half undone with stale META keys.
        let mut journals = Vec::new();
        let mut leaves: u64 = 0;
        let mut h = tip;
        while h > target_height {
            let bytes = self
                .storage
                .journal
                .get(&u64_key(h))?
                .ok_or(NoteTreeError::MissingJournal(h))?;
            let journal: BlockJournal = de(&bytes)?;
            leaves = leaves
                .checked_add(journal.leaves_appended)
                .ok_or_else(|| NoteTreeError::Serde("journal leaf counts overflowed u64".into()))?;
            journals.push((h, journal));
            h -= 1;
        }
        let new_next_index = self
            .next_index
            .checked_sub(leaves)
            .ok_or_else(|| NoteTreeError::Serde("journals undo more leaves than the tree holds".into()))?;
        for (h, journal) in journals {
            for undo in journal.cells.iter().rev() {
                let key = cell_key(undo.level, undo.index);
                match undo.old {
                    Some(v) => self.storage.cells.put(&key, &v)?,
                    None => self.storage.cells.delete(&key)?,
                }
            }
            for (tag, idx) in journal.tag_index_adds.iter().rev() {
                self.remove_tag_index(tag, *idx)?;
            }
            self.storage.journal.delete(&u64_key(h))?;
        }
        // The per-leaf tag records of the leaves that no longer exist. Reads never saw them (every read guards
        // `index < next_index`), but a tree that has been rolled back must equal one that never held them, byte for byte
        // (Story 2.6b: a reorg leaves the state equal to a fresh build of the new branch). Bounded by the leaves removed.
        for idx in new_next_index..self.next_index {
            self.storage.tag_fields.delete(&u64_key(idx))?;
            self.storage.tag_byte0.delete(&u64_key(idx))?;
        }
        self.next_index = new_next_index;
        self.tip_height = Some(target_height);
        self.storage
            .journal
            .put(&META_NEXT_INDEX, &self.next_index.to_be_bytes())?;
        self.storage.journal.put(&META_TIP_HEIGHT, &target_height.to_be_bytes())?;
        Ok(())
    }

    // ---- reads (all guard `index < next_index`, so stale post-rollback bytes are never observable) --------

    /// Byte 0 of the output's tag field, servable without touching the 32-byte field or the commitment
    /// (Story 3.2's scanner: "fetches one byte per output, never the whole output").
    pub fn tag_byte0(&self, index: u64) -> Result<Option<u8>, NoteTreeError> {
        if index >= self.next_index {
            return Ok(None);
        }
        Ok(self.storage.tag_byte0.get(&u64_key(index))?.and_then(|b| b.first().copied()))
    }

    /// Story 2.6, D-17: byte 0 of every output's tag field in `[start, end)`, in one call — the actual
    /// range endpoint Story 3.2's scanner needs ("a range endpoint returning byte 0 of each output's tag
    /// field without the outputs"). `end` is clamped to `next_index()`; a `start` at or past that clamped
    /// `end` is an empty result, not an error, so asking past the tip costs nothing and fails nothing.
    ///
    /// ⛔ **Not yet reachable over the network.** This is the pure logic; a gRPC/RPC handler that calls it
    /// against a *live* `NoteTree` is blocked on the same swap-in (D-38; Story 2.6a's, per D-39) as this story's other gaps (see the
    /// module-level Code Map note and the final report) — nothing populates a live `NoteTree` from real
    /// blocks yet, so there is nothing yet to serve over that endpoint. **What this method does not do**
    /// (D-33 item 8, explicitly optional): serve each output's `epk` uncompressed. That needs the
    /// ciphertext's `epk` half stored per output, which `NoteTreeStorage` does not hold today (only the
    /// commitment and the 32-byte tag field) — a real gap, not an oversight, and out of this story's scope to
    /// add a new storage table for.
    pub fn view_tags(&self, start: u64, end: u64) -> Result<Vec<u8>, NoteTreeError> {
        // I-10: a range this wide is refused before it is even clamped to `next_index`, so a caller cannot
        // learn anything about the tree's size by how the error does or doesn't fire.
        if end.saturating_sub(start) > MAX_VIEW_TAG_RANGE {
            return Err(NoteTreeError::ViewTagRangeTooLarge {
                requested: end.saturating_sub(start),
                max: MAX_VIEW_TAG_RANGE,
            });
        }
        let end = end.min(self.next_index);
        if start >= end {
            return Ok(Vec::new());
        }
        let mut out = Vec::with_capacity((end - start) as usize);
        for i in start..end {
            // i < end <= next_index, so tag_byte0 returning None here means storage is desynced from
            // next_index (a bug elsewhere) -- this is a public, remote-facing endpoint (D-17) once wired
            // live (D-38), so it must fail closed with an error, never panic the node process.
            let b = self.tag_byte0(i)?.ok_or(NoteTreeError::MissingTagInRange(i))?;
            out.push(b);
        }
        Ok(out)
    }

    pub fn tag_field(&self, index: u64) -> Result<Option<TagField>, NoteTreeError> {
        if index >= self.next_index {
            return Ok(None);
        }
        match self.storage.tag_fields.get(&u64_key(index))? {
            Some(b) => Ok(Some(b.as_slice().try_into().map_err(|_| NoteTreeError::Serde("a stored tag field was not TAG_FIELD_LEN bytes".into()))?)),
            None => Ok(None),
        }
    }

    pub fn commitment(&self, index: u64) -> Result<Option<Field>, NoteTreeError> {
        if index >= self.next_index {
            return Ok(None);
        }
        Ok(Some(self.cell(0, index)?))
    }

    /// The tag field as a lookup key (the task's "Aztec-style tag lookup", added without a
    /// storage migration since `tag_index` already exists): every currently-live leaf index that carries it.
    pub fn lookup_by_tag(&self, tag: &TagField) -> Result<Vec<u64>, NoteTreeError> {
        let next = self.next_index;
        Ok(self.tag_index_list(tag)?.into_iter().filter(|&i| i < next).collect())
    }

    /// The membership path of the leaf at `index`: siblings, bottom level first (the convention README §3.3
    /// and `harness/src/tree.rs::Tree::path` use). Errors for an index never appended, or one a rollback has
    /// since evicted — the same bound every read in this module enforces (see `tag_byte0`/`tag_field`/
    /// `commitment` above) — rather than silently fabricating a path out of zero hashes.
    pub fn path(&self, index: u64) -> Result<Vec<Field>, NoteTreeError> {
        if index >= self.next_index {
            return Err(NoteTreeError::IndexOutOfRange {
                index,
                next_index: self.next_index,
            });
        }
        let mut idx = index;
        let mut out = Vec::with_capacity(self.depth as usize);
        for level in 0..self.depth {
            out.push(self.cell(level, idx ^ 1)?);
            idx >>= 1;
        }
        Ok(out)
    }
}

/// The root a leaf at `index` reaches through `path` (siblings, bottom first), computed independently of any
/// `NoteTree` instance — the same convention as `circuits/payment/harness/src/tree.rs::root_through` and
/// `src/tree.nr`: bit `l` of `index` is 1 when the node on the way up is the RIGHT child at level `l`. Used to
/// cross-check a tree's internal state against the path it hands out, and against the circuit's known answers.
pub fn root_through(hasher: &mut Poseidon2, leaf: Field, index: u64, path: &[Field]) -> Result<Field, Poseidon2Error> {
    let mut cur = leaf;
    for (level, sibling) in path.iter().enumerate() {
        cur = if (index >> level) & 1 == 1 {
            hasher.node(sibling, &cur)?
        } else {
            hasher.node(&cur, sibling)?
        };
    }
    Ok(cur)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chain_storage::poseidon2::from_u64;

    fn leaf(n: u64) -> Field {
        from_u64(n)
    }

    /// README §3.4: `empty[1]` and `empty[40]`, the empty subtree roots at TREE_DEPTH. A mismatch here means
    /// this tree's zero hashes are not the circuit's, which the Code Map calls a fork.
    #[test]
    fn zero_hashes_match_the_circuits_known_answers() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let tree = NoteTree::new(NoteTreeStorage::in_memory(), TREE_DEPTH, &mut hasher).expect("new tree");
        assert_eq!(
            hex(&tree.zero_hash(1)),
            "0x0acac2fdb94b081e2a3363a8260437b62665ebc2f9fd15d59adf9ddb576ec384"
        );
        assert_eq!(
            hex(&tree.zero_hash(40)),
            "0x1076d36ba8a290516df3cf0a61632241b6dfb9bd5d236190f113791104f5cfba"
        );
        // An empty tree's root is its own top-level zero hash.
        assert_eq!(tree.root().unwrap(), tree.zero_hash(40));
    }

    fn hex(f: &Field) -> String {
        let mut s = String::from("0x");
        for b in f {
            s.push_str(&format!("{b:02x}"));
        }
        s
    }

    #[test]
    fn append_updates_root_and_path_reproduces_it_through_root_through() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");
        let empty_root = tree.root().unwrap();
        tree.begin_block(1).unwrap();
        let idx = tree.append_output(&mut hasher, leaf(42), [7u8; TAG_FIELD_LEN]).unwrap();
        assert_eq!(idx, 0);
        let root_after = tree.commit_block().unwrap();
        assert_ne!(root_after, empty_root);
        let path = tree.path(idx).unwrap();
        let recomputed = root_through(&mut hasher, leaf(42), idx, &path).unwrap();
        assert_eq!(recomputed, root_after);
    }

    #[test]
    fn tag_field_wrong_length_is_rejected_before_anything_is_written() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");
        tree.begin_block(1).unwrap();
        let err = tree
            .append_output_from_bytes(&mut hasher, leaf(1), &[0u8; 31])
            .unwrap_err();
        assert!(matches!(err, NoteTreeError::BadTagLength {
            expected: 32,
            actual: 31
        }));
        assert_eq!(tree.next_index(), 0, "a rejected output must not advance the tree");
    }

    #[test]
    fn tag_byte0_is_servable_without_the_full_field_or_commitment() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");
        tree.begin_block(1).unwrap();
        let mut tag = [0u8; TAG_FIELD_LEN];
        tag[0] = 0xAB;
        let idx = tree.append_output(&mut hasher, leaf(1), tag).unwrap();
        tree.commit_block().unwrap();
        assert_eq!(tree.tag_byte0(idx).unwrap(), Some(0xAB));
        assert_eq!(tree.tag_field(idx).unwrap(), Some(tag));
    }

    /// Story 2.6, D-17: the view-tag range endpoint returns exactly byte 0 of each output's tag field, in
    /// order, over a range — never the outputs themselves, and never more than what a clamped range holds.
    #[test]
    fn view_tags_returns_byte_zero_per_output_over_a_clamped_range() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");
        tree.begin_block(1).unwrap();
        for i in 0..5u8 {
            let mut tag = [0u8; TAG_FIELD_LEN];
            tag[0] = 0x10 + i;
            tree.append_output(&mut hasher, leaf(i as u64), tag).unwrap();
        }
        tree.commit_block().unwrap();

        assert_eq!(tree.view_tags(1, 4).unwrap(), vec![0x11, 0x12, 0x13], "middle slice, in order");
        assert_eq!(tree.view_tags(0, 5).unwrap(), vec![0x10, 0x11, 0x12, 0x13, 0x14], "the whole range");
        assert_eq!(
            tree.view_tags(3, 100).unwrap(),
            vec![0x13, 0x14],
            "an end past the tip is clamped, not an error"
        );
        assert_eq!(tree.view_tags(5, 5).unwrap(), Vec::<u8>::new(), "start == clamped end: empty, not an error");
        assert_eq!(tree.view_tags(9, 20).unwrap(), Vec::<u8>::new(), "start past the tip: empty, not an error");
    }

    /// Follow-up review finding (I-10): an unbounded range would be an O(n) read and allocation per request
    /// once this is a live, remote-facing endpoint. A request wider than `MAX_VIEW_TAG_RANGE` is refused
    /// outright -- never silently clamped, which would hide the caller's mistake -- regardless of how many
    /// outputs actually exist (this tree has 5, far fewer than the cap, and the refusal still fires on the
    /// width of the request alone).
    #[test]
    fn a_view_tag_range_wider_than_the_cap_is_refused() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");
        tree.begin_block(1).unwrap();
        for i in 0..5u8 {
            tree.append_output(&mut hasher, leaf(i as u64), [0u8; TAG_FIELD_LEN]).unwrap();
        }
        tree.commit_block().unwrap();

        let err = tree.view_tags(0, MAX_VIEW_TAG_RANGE + 1).unwrap_err();
        assert!(matches!(
            err,
            NoteTreeError::ViewTagRangeTooLarge { requested, max } if requested == MAX_VIEW_TAG_RANGE + 1 && max == MAX_VIEW_TAG_RANGE
        ));
        // The boundary itself must still be served.
        assert!(tree.view_tags(0, MAX_VIEW_TAG_RANGE).is_ok());
    }

    #[test]
    fn full_tag_is_a_queryable_lookup_key() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");
        let tag_a = [3u8; TAG_FIELD_LEN];
        let mut tag_b = [3u8; TAG_FIELD_LEN];
        tag_b[0] ^= 1;
        tree.begin_block(1).unwrap();
        let i0 = tree.append_output(&mut hasher, leaf(1), tag_a).unwrap();
        let i1 = tree.append_output(&mut hasher, leaf(2), tag_a).unwrap();
        let i2 = tree.append_output(&mut hasher, leaf(3), tag_b).unwrap();
        tree.commit_block().unwrap();
        assert_eq!(tree.lookup_by_tag(&tag_a).unwrap(), vec![i0, i1]);
        assert_eq!(tree.lookup_by_tag(&tag_b).unwrap(), vec![i2]);
    }

    /// Capacity check (the story's task): a depth-4 tree (16 leaves) fills exactly, and the 17th append fails
    /// closed. `TREE_DEPTH = 40` behaves identically at ~1.1e12 leaves: the boundary is `next_index >=
    /// capacity()`, checked before any hash is computed or any cell written, so the node stops accepting new
    /// outputs cleanly rather than wrapping `next_index` or silently corrupting a low-order leaf.
    #[test]
    fn capacity_is_enforced_and_fails_closed_at_the_boundary() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");
        tree.begin_block(1).unwrap();
        for i in 0..tree.capacity() {
            tree.append_output(&mut hasher, leaf(i), [0u8; TAG_FIELD_LEN]).unwrap();
        }
        assert_eq!(tree.next_index(), 16);
        let err = tree.append_output(&mut hasher, leaf(999), [0u8; TAG_FIELD_LEN]).unwrap_err();
        assert!(matches!(err, NoteTreeError::Full { depth: 4, capacity: 16 }));
        // The tree is not corrupted by the failed attempt: a fresh commit still succeeds and the count holds.
        tree.commit_block().unwrap();
        assert_eq!(tree.next_index(), 16);
    }

    #[test]
    fn rollback_restores_root_next_index_and_overwritten_ancestors() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");

        tree.begin_block(1).unwrap();
        tree.append_output(&mut hasher, leaf(1), [0u8; TAG_FIELD_LEN]).unwrap();
        let root_1 = tree.commit_block().unwrap();

        tree.begin_block(2).unwrap();
        tree.append_output(&mut hasher, leaf(2), [0u8; TAG_FIELD_LEN]).unwrap();
        let root_2 = tree.commit_block().unwrap();
        assert_ne!(
            root_1, root_2,
            "the second leaf must change shared ancestors, including the root"
        );

        tree.begin_block(3).unwrap();
        tree.append_output(&mut hasher, leaf(3), [0u8; TAG_FIELD_LEN]).unwrap();
        tree.commit_block().unwrap();

        tree.rollback_to(1).unwrap();
        assert_eq!(
            tree.root().unwrap(),
            root_1,
            "ancestor cells overwritten by blocks 2 and 3 must be restored"
        );
        assert_eq!(tree.next_index(), 1);
        assert_eq!(
            tree.commitment(1).unwrap(),
            None,
            "leaf 1 (index 1) belonged only to the abandoned blocks"
        );

        // The tree is usable again: appending on the new branch reuses index 1 cleanly.
        tree.begin_block(2).unwrap();
        let idx = tree.append_output(&mut hasher, leaf(20), [0u8; TAG_FIELD_LEN]).unwrap();
        assert_eq!(idx, 1);
        tree.commit_block().unwrap();
    }

    /// Closes the gap the story's review flagged: no test exercised `tag_index`/`lookup_by_tag` after a
    /// rollback. `rollback_to` must undo `add_tag_index` exactly as it undoes `cells` — including removing a
    /// tag's reverse-index entry altogether once its last surviving index is gone, not merely masking it.
    #[test]
    fn rollback_also_undoes_the_tag_index() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).expect("new tree");
        let tag_a = [1u8; 32]; // shared by indices 0 and 1
        let tag_b = [2u8; 32]; // only index 2, on the branch that gets abandoned

        tree.begin_block(1).unwrap();
        let i0 = tree.append_output(&mut hasher, leaf(1), tag_a).unwrap();
        tree.commit_block().unwrap();

        tree.begin_block(2).unwrap();
        let i1 = tree.append_output(&mut hasher, leaf(2), tag_a).unwrap();
        tree.commit_block().unwrap();

        tree.begin_block(3).unwrap();
        let i2 = tree.append_output(&mut hasher, leaf(3), tag_b).unwrap();
        tree.commit_block().unwrap();

        assert_eq!(tree.lookup_by_tag(&tag_a).unwrap(), vec![i0, i1]);
        assert_eq!(tree.lookup_by_tag(&tag_b).unwrap(), vec![i2]);

        // Roll back blocks 2 and 3: index 1's tag_a entry and index 2's whole tag_b entry must both be undone.
        tree.rollback_to(1).unwrap();
        assert_eq!(
            tree.lookup_by_tag(&tag_a).unwrap(),
            vec![i0],
            "index 1's tag_a entry must be removed, not just masked by the next_index filter"
        );
        assert_eq!(
            tree.lookup_by_tag(&tag_b).unwrap(),
            Vec::<u64>::new(),
            "tag_b had no other index, so its reverse-index entry must be deleted outright"
        );

        // The new branch reuses index 1 with a fresh tag; the old branch's undone entries must not resurface
        // and must not be confused with the new one.
        tree.begin_block(2).unwrap();
        let tag_c = [3u8; 32];
        let new_i1 = tree.append_output(&mut hasher, leaf(20), tag_c).unwrap();
        tree.commit_block().unwrap();
        assert_eq!(new_i1, 1);
        assert_eq!(tree.lookup_by_tag(&tag_a).unwrap(), vec![i0]);
        assert_eq!(tree.lookup_by_tag(&tag_c).unwrap(), vec![1]);
        assert_eq!(tree.lookup_by_tag(&tag_b).unwrap(), Vec::<u64>::new());
    }

    #[test]
    fn deep_reorg_beyond_many_blocks_still_rolls_back_correctly() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        // Depth 10 (1,024 leaves, one a block): the rollback below is deeper than the root window (`ROOT_WINDOW_LEN`: 100 blocks at 120 s, 200 at
        // Story 1.25's 60 s), derived, so a change of the window keeps it deeper than it. The old depth of 8 held only 256 leaves.
        let window = crate::chain_storage::roots::ROOT_WINDOW_LEN;
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 10, &mut hasher).expect("new tree");
        let mut roots = Vec::new();
        for h in 1..=window + 50 {
            tree.begin_block(h).unwrap();
            tree.append_output(&mut hasher, leaf(h), [0u8; TAG_FIELD_LEN]).unwrap();
            roots.push(tree.commit_block().unwrap());
        }
        // Roll back `window + 30` blocks (130 at the old window) — beyond any root-history window (roots.rs), which this module
        // does not consult: its journal retention is independent of that window.
        tree.rollback_to(20).unwrap();
        assert_eq!(tree.next_index(), 20);
        assert_eq!(tree.root().unwrap(), roots[19]); // roots[19] is height 20's root
    }

    /// `NoteTreeStorage::from_lmdb_env` is a test-only constructor (a real node uses `StagedChain::table`, which stages the
    /// writes for one atomic commit per block); `in_memory()` is the other; every other
    /// test in this module exercises the logic against `in_memory()`, so this one checks the LMDB wiring
    /// itself: cells, tag fields/byte0/index and the journal all survive a process "restart" (dropping and
    /// reopening the environment), and a tree rebuilt against the reopened storage sees exactly what was
    /// committed.
    #[test]
    fn lmdb_backed_tree_persists_across_a_reopen() {
        use crate::chain_storage::kv;

        let dir = tempfile::tempdir().expect("tempdir");
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tag = [0u8; TAG_FIELD_LEN];
        tag[0] = 0x42;

        {
            let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("open env");
            let mut tree = NoteTree::new(NoteTreeStorage::from_lmdb_env(&env), 6, &mut hasher).expect("new tree");
            tree.begin_block(1).unwrap();
            tree.append_output(&mut hasher, leaf(1), tag).unwrap();
            tree.append_output(&mut hasher, leaf(2), tag).unwrap();
            tree.commit_block().unwrap();
            tree.begin_block(2).unwrap();
            tree.append_output(&mut hasher, leaf(3), tag).unwrap();
            tree.commit_block().unwrap();
        } // env (and its LMDB file handles) dropped here

        let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("reopen env");
        // `NoteTree::new` restores `next_index`/`tip_height` from the checkpoint `commit_block` wrote, so a
        // freshly reconstructed tree over the reopened environment already knows it holds 3 leaves at tip 2 —
        // nothing here feeds those counters back in by hand.
        let mut reopened = NoteTree::new(NoteTreeStorage::from_lmdb_env(&env), 6, &mut hasher).expect("rebuild tree");
        assert_eq!(reopened.next_index(), 3);
        assert_eq!(reopened.tip_height(), Some(2));
        assert_eq!(reopened.commitment(0).unwrap(), Some(leaf(1)));
        assert_eq!(reopened.commitment(1).unwrap(), Some(leaf(2)));
        assert_eq!(reopened.commitment(2).unwrap(), Some(leaf(3)));
        assert_eq!(reopened.tag_byte0(2).unwrap(), Some(0x42));
        assert_eq!(reopened.lookup_by_tag(&tag).unwrap(), vec![0, 1, 2]);

        // And a rollback against the reopened LMDB storage undoes exactly as it would in memory.
        reopened.rollback_to(1).unwrap();
        assert_eq!(reopened.next_index(), 2);
        assert_eq!(reopened.commitment(2).unwrap(), None);
    }

    #[test]
    fn rollback_is_refused_while_a_block_is_open() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 6, &mut hasher).expect("new tree");
        tree.begin_block(1).unwrap();
        tree.append_output(&mut hasher, leaf(1), [0u8; TAG_FIELD_LEN]).unwrap();
        tree.commit_block().unwrap();
        let committed = tree.root().unwrap();
        tree.begin_block(2).unwrap();
        tree.append_output(&mut hasher, leaf(2), [0u8; TAG_FIELD_LEN]).unwrap();
        // The open block's cells are already written and only its pending undo data can remove them, so a
        // rollback now would leave them behind.
        assert!(matches!(tree.rollback_to(0), Err(NoteTreeError::BlockAlreadyOpen)));
        tree.commit_block().unwrap();
        tree.rollback_to(1).unwrap();
        assert_eq!(tree.root().unwrap(), committed);
        assert_eq!(tree.next_index(), 1);
    }

    /// The first `begin_block` may start at any height, so a rollback below the first committed height has no
    /// journal for part of its range. It must fail with the tree exactly as it was, not half undone.
    #[test]
    fn a_rollback_that_cannot_complete_changes_nothing() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let mut tree = NoteTree::new(NoteTreeStorage::in_memory(), 6, &mut hasher).expect("new tree");
        let mut tag = [0u8; TAG_FIELD_LEN];
        tag[0] = 7;
        for h in 5..=6u64 {
            tree.begin_block(h).unwrap();
            tree.append_output(&mut hasher, leaf(h), tag).unwrap();
            tree.commit_block().unwrap();
        }
        let root = tree.root().unwrap();
        assert!(matches!(tree.rollback_to(2), Err(NoteTreeError::MissingJournal(4))));
        assert_eq!(tree.root().unwrap(), root);
        assert_eq!(tree.next_index(), 2);
        assert_eq!(tree.tip_height(), Some(6));
        assert_eq!(tree.lookup_by_tag(&tag).unwrap(), vec![0, 1]);
        // A rollback inside the recorded range still works afterwards.
        tree.rollback_to(5).unwrap();
        assert_eq!(tree.next_index(), 1);
    }

    #[test]
    fn a_depth_the_capacity_cannot_express_is_refused() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        assert!(matches!(
            NoteTree::new(NoteTreeStorage::in_memory(), 64, &mut hasher),
            Err(NoteTreeError::BadDepth(64))
        ));
    }

    #[test]
    fn reopening_a_store_at_another_depth_is_refused() {
        use crate::chain_storage::kv;

        let dir = tempfile::tempdir().expect("tempdir");
        let mut hasher = Poseidon2::new().expect("the hasher");
        {
            let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("open env");
            NoteTree::new(NoteTreeStorage::from_lmdb_env(&env), 6, &mut hasher).expect("new tree");
        }
        let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("reopen env");
        assert!(matches!(
            NoteTree::new(NoteTreeStorage::from_lmdb_env(&env), 7, &mut hasher),
            Err(NoteTreeError::DepthMismatch { stored: 6, requested: 7 })
        ));
    }

    // ---- Story 2.6b: abort_block (DW-62) and a rollback that leaves no stale rows -----------------------------------

    /// A tree over staged tables on an in-memory atomic store, so every committed row can be compared.
    fn staged_tree(
        hasher: &mut Poseidon2,
    ) -> (NoteTree, crate::chain_storage::atomic::StagedChain) {
        use crate::chain_storage::{
            atomic::{MemAtomicStore, StagedChain},
            kv::AgcTable,
        };
        let chain = StagedChain::new(Box::new(MemAtomicStore::new()));
        let storage = NoteTreeStorage::from_stores(
            chain.table(AgcTable::NotesCells),
            chain.table(AgcTable::NotesTagFields),
            chain.table(AgcTable::NotesTagByte0),
            chain.table(AgcTable::NotesTagIndex),
            chain.table(AgcTable::NotesJournal),
        );
        let tree = NoteTree::new(storage, 4, hasher).expect("new tree");
        chain.commit().expect("the depth marker");
        (tree, chain)
    }

    /// DW-62: an open block can be abandoned, and the tree is then exactly as it was before `begin_block`: every row of
    /// every table the tree writes (cells, tag fields, byte-0 index, tag index, journal) and `next_index`.
    #[test]
    fn abort_block_returns_the_tree_to_exactly_its_prior_state() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let (mut tree, chain) = staged_tree(&mut hasher);
        tree.begin_block(1).unwrap();
        tree.append_output(&mut hasher, leaf(1), [1u8; TAG_FIELD_LEN]).unwrap();
        tree.append_output(&mut hasher, leaf(2), [2u8; TAG_FIELD_LEN]).unwrap();
        let root1 = tree.commit_block().unwrap();
        chain.commit().unwrap();
        let rows_before = chain.snapshot().unwrap();

        tree.begin_block(2).unwrap();
        // One tag reused: the abort must pop its slot, not leave a count behind.
        tree.append_output(&mut hasher, leaf(3), [1u8; TAG_FIELD_LEN]).unwrap();
        tree.append_output(&mut hasher, leaf(4), [9u8; TAG_FIELD_LEN]).unwrap();
        assert_ne!(tree.root().unwrap(), root1);
        tree.abort_block().unwrap();
        assert_eq!(tree.root().unwrap(), root1, "the root is the pre-block root");
        assert_eq!(tree.next_index(), 2);
        assert_eq!(tree.tip_height(), Some(1));
        chain.commit().unwrap();
        assert_eq!(chain.snapshot().unwrap(), rows_before, "no row of any table differs");
        assert_eq!(tree.lookup_by_tag(&[1u8; 32]).unwrap(), vec![0]);

        // And the tree carries on: the same block applied for real equals one that was never aborted.
        tree.begin_block(2).unwrap();
        tree.append_output(&mut hasher, leaf(3), [1u8; TAG_FIELD_LEN]).unwrap();
        let after = tree.commit_block().unwrap();
        let (mut fresh, _) = staged_tree(&mut hasher);
        fresh.begin_block(1).unwrap();
        fresh.append_output(&mut hasher, leaf(1), [1u8; TAG_FIELD_LEN]).unwrap();
        fresh.append_output(&mut hasher, leaf(2), [2u8; TAG_FIELD_LEN]).unwrap();
        fresh.commit_block().unwrap();
        fresh.begin_block(2).unwrap();
        fresh.append_output(&mut hasher, leaf(3), [1u8; TAG_FIELD_LEN]).unwrap();
        assert_eq!(fresh.commit_block().unwrap(), after);
        assert!(matches!(tree.abort_block(), Err(NoteTreeError::NoOpenBlock)));
    }

    /// A rollback leaves no row behind for a leaf that no longer exists: the tree after `rollback_to` equals, row for
    /// row, a tree that only ever held the earlier blocks.
    #[test]
    fn rollback_leaves_the_tables_equal_to_a_tree_that_never_held_the_rolled_back_blocks() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let (mut tree, chain) = staged_tree(&mut hasher);
        let (mut never, never_chain) = staged_tree(&mut hasher);
        for t in [&mut tree, &mut never] {
            t.begin_block(1).unwrap();
            t.append_output(&mut hasher, leaf(1), [1u8; TAG_FIELD_LEN]).unwrap();
            t.commit_block().unwrap();
        }
        tree.begin_block(2).unwrap();
        tree.append_output(&mut hasher, leaf(2), [1u8; TAG_FIELD_LEN]).unwrap();
        tree.append_output(&mut hasher, leaf(3), [3u8; TAG_FIELD_LEN]).unwrap();
        tree.commit_block().unwrap();
        tree.rollback_to(1).unwrap();
        chain.commit().unwrap();
        never_chain.commit().unwrap();
        assert_eq!(chain.snapshot().unwrap(), never_chain.snapshot().unwrap());
    }

    /// A store that fails its Nth write while armed, and otherwise behaves as `MemKvStore`.
    struct FlakyStore {
        inner: MemKvStore,
        fail_after: std::rc::Rc<std::cell::Cell<Option<u32>>>,
    }

    impl FlakyStore {
        fn tick(&self) -> Result<(), StoreError> {
            match self.fail_after.get() {
                Some(0) => Err(StoreError::Backend("flaky write".into())),
                Some(n) => {
                    self.fail_after.set(Some(n - 1));
                    Ok(())
                },
                None => Ok(()),
            }
        }
    }

    impl KvStore for FlakyStore {
        fn seek_prefix(&self, _prefix: &[u8], _from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
            Err(StoreError::Backend("this store cannot seek by prefix (only the award table's backends need it)".into()))
        }

        fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
            self.inner.get(key)
        }

        fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
            self.tick()?;
            self.inner.put(key, value)
        }

        fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
            self.tick()?;
            self.inner.delete(key)
        }
    }

    /// D-53: `abort_block` must not discard its undo journals before the undo has succeeded. A write that fails part-way
    /// through leaves the remaining undos in place, so the abort can be retried and then returns the tree to exactly its
    /// prior state. (Before the fix both journals were `mem::take`n first, so the remaining undos were lost forever and
    /// the cells stayed half-undone.)
    #[test]
    fn abort_block_that_fails_part_way_keeps_its_undos_and_a_retry_restores_the_prior_state() {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let fail_after = std::rc::Rc::new(std::cell::Cell::new(None));
        let storage = NoteTreeStorage::from_stores(
            Box::new(FlakyStore { inner: MemKvStore::new(), fail_after: fail_after.clone() }),
            Box::new(MemKvStore::new()),
            Box::new(MemKvStore::new()),
            Box::new(MemKvStore::new()),
            Box::new(MemKvStore::new()),
        );
        let mut tree = NoteTree::new(storage, 4, &mut hasher).unwrap();
        tree.begin_block(1).unwrap();
        tree.append_output(&mut hasher, leaf(1), [1u8; TAG_FIELD_LEN]).unwrap();
        let root1 = tree.commit_block().unwrap();

        tree.begin_block(2).unwrap();
        tree.append_output(&mut hasher, leaf(2), [1u8; TAG_FIELD_LEN]).unwrap();
        tree.append_output(&mut hasher, leaf(3), [3u8; TAG_FIELD_LEN]).unwrap();
        assert_ne!(tree.root().unwrap(), root1);

        // The abort's third cell write fails.
        fail_after.set(Some(2));
        assert!(tree.abort_block().is_err(), "the injected write failure surfaces");
        fail_after.set(None);
        // The block is still open and its remaining undos are still there: the retry completes the abort.
        tree.abort_block().expect("a retry finishes what the failed abort began");
        assert_eq!(tree.root().unwrap(), root1, "the root is the prior root again");
        assert_eq!(tree.next_index(), 1);
        // And the tree is usable: the same block applies to the same root as on a tree that never aborted.
        tree.begin_block(2).unwrap();
        tree.append_output(&mut hasher, leaf(2), [1u8; TAG_FIELD_LEN]).unwrap();
        let mut fresh = NoteTree::new(NoteTreeStorage::in_memory(), 4, &mut hasher).unwrap();
        fresh.begin_block(1).unwrap();
        fresh.append_output(&mut hasher, leaf(1), [1u8; TAG_FIELD_LEN]).unwrap();
        fresh.commit_block().unwrap();
        fresh.begin_block(2).unwrap();
        fresh.append_output(&mut hasher, leaf(2), [1u8; TAG_FIELD_LEN]).unwrap();
        assert_eq!(tree.root().unwrap(), fresh.root().unwrap());
    }
}
