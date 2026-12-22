// Copyright 2026. The AggoraCoin Project
//
// Story 2.5: the root-history window (H-2, docs/design.md §3.4). The test chain this design corrects
// accepted only the *current* root, so two honest payments proved in the same block could not both land —
// each proof anchors to the root as of the block it was built against, and a second payment in the same
// block sees a root that is one append stale by the time it is checked. **The fix is not "recompute the root
// before checking each transaction"**: two transactions in the same block are typically built concurrently by
// two different wallets against whatever the chain's tip was when they last synced, so even a check against
// "the root so far this block" fails whenever a payment was proved before the mempool/block-building step
// began. Accepting a window of recent roots (Story's frozen choice, D-18, 2026-09-22: **100 blocks ≈ 3.3
// hours** at the 120 s block target; **200 blocks, the same 3.3 hours, at 60 s since Story 1.25**, `docs/design.md` §2.5) is what actually lets concurrent honest payments
// land, while a stale-enough root (older than the window) is refused: too short a window fails honest
// concurrent payments; too long widens the stale-root attack surface and Story 6.4's proof-retention floor
// (which must be at least this window). This length is genesis-frozen (it is consumed by Story 6.4 and by
// every wallet that proves against a recent root), and 100 is the number this story ships with, per D-18.
#[cfg(any(test, feature = "fault-injection"))]
use crate::chain_storage::kv::ChainStateLmdb;
use crate::chain_storage::{
    kv::{KvStore, MemKvStore, StoreError},
    poseidon2::Field,
};

/// The window's length, in blocks (D-18, frozen). Story 21.35 (D-835): it is defined once, in `constants/src/lib.rs` (with the hard-fork warning), which
/// the wallet reads too; it is re-exported here so the node's readers keep this path. ⛔ No second literal.
pub use agc_constants::ROOT_WINDOW_LEN;

#[derive(Debug, thiserror::Error)]
pub enum RootWindowError {
    #[error("push({got}) is not sequential after the current tip ({expected})")]
    NonSequentialHeight { expected: u64, got: u64 },
    #[error("the tip height is already u64::MAX; there is no next height to push a root at")]
    HeightOverflow,
    #[error("rollback_to called before any root was ever pushed")]
    NoHistory,
    #[error("rollback_to({0}) is at or after the current tip; that is not a rollback")]
    CannotRollForward(u64),
    #[error("storage error: {0}")]
    Store(#[from] StoreError),
    #[error("the root window has no root recorded for height {0}, but it is at or below the tip: a bug, not a gap")]
    MissingRoot(u64),
    #[error("the root window's index is corrupt: {0}")]
    CorruptIndex(String),
    #[error("rollback_to({target}) would need roots that eviction already deleted: the lowest rewind target is {floor}")]
    RewindBeyondRetention { target: u64, floor: u64 },
}

fn height_key(h: u64) -> [u8; 8] {
    h.to_be_bytes()
}

/// A 1-byte key into the same store, holding the current tip height. Every real height key (`height_key`) is
/// exactly 8 bytes, so this can never collide with one. Without this, a `RootWindow` rebuilt over a store that
/// already has history (a node restart) would start with `tip_height = None` — `contains` would then wrongly
/// refuse every root already on disk until the next `push`, and `rollback_to` would fail outright
/// (`NoHistory`) even though the roots it would need to delete are sitting right there.
const META_TIP_HEIGHT: [u8; 1] = [0xFF];

/// **The `root -> height` index** (D-53, I-10): `0x01 ‖ root` (33 bytes) holds the *latest* height at which that root was
/// the tree's root. `contains` is then one read, whatever the window's length and wherever in it the root sits. Without it
/// `contains` scanned up to 100 heights, once per payment of every block a miner could make (and once per pending
/// transaction at every `revalidate`): a multiplier somebody picks. Every key here has a length no height key (8) or meta
/// key (1) has.
const INDEX_PREFIX: u8 = 0x01;
/// The per-block undo journal of that index: `0x02 ‖ height` (9 bytes) holds what the index held for the root pushed at that
/// height *before* that push (none, or a height), so a rollback restores the index exactly. This is the pattern
/// `notes.rs` already uses for its cells, and it costs rolling back one block exactly one block's work.
const JOURNAL_PREFIX: u8 = 0x02;
/// A 1-byte key: the highest height whose row, undo record and index entry **eviction** has deleted (D-55). Distinct from the
/// tip meta key (`0xFF`) and from every other key's length. Never lowered by a rollback: an eviction is not undone.
const META_EVICTED: [u8; 1] = [0xFE];

fn index_key(root: &Field) -> [u8; 33] {
    let mut k = [0u8; 33];
    k[0] = INDEX_PREFIX;
    k[1..].copy_from_slice(root);
    k
}

fn journal_key(h: u64) -> [u8; 9] {
    let mut k = [0u8; 9];
    k[0] = JOURNAL_PREFIX;
    k[1..].copy_from_slice(&h.to_be_bytes());
    k
}

fn encode_prior(prior: Option<u64>) -> [u8; 9] {
    let mut b = [0u8; 9];
    if let Some(h) = prior {
        b[0] = 1;
        b[1..].copy_from_slice(&h.to_be_bytes());
    }
    b
}

fn decode_height(b: &[u8]) -> Result<u64, RootWindowError> {
    Ok(u64::from_be_bytes(
        b.try_into().map_err(|_| RootWindowError::CorruptIndex("a height was not 8 bytes".into()))?,
    ))
}

fn decode_prior(b: &[u8]) -> Result<Option<u64>, RootWindowError> {
    match (b.len(), b.first()) {
        (9, Some(0)) => Ok(None),
        (9, Some(1)) => Ok(Some(decode_height(&b[1..])?)),
        _ => Err(RootWindowError::CorruptIndex("an undo record was not 9 bytes with a 0/1 tag".into())),
    }
}

/// A sliding window of the last `ROOT_WINDOW_LEN` blocks' roots, keyed by height (never overwritten in place — each
/// height is written exactly once, by the block that reaches it), plus the `root -> latest height` index that makes
/// `contains` one read, with a per-height undo record so a rollback restores that index exactly (D-53).
///
/// **Eviction (D-55).** A window of 100 must not make the store grow with the chain. A window built with
/// [`RootWindow::from_store_retaining`] keeps the rows, undo records and index entries of the last `retain` heights and
/// deletes the one that falls off with every `push`. `retain` is the window **plus the deepest rewind the owner will ever
/// permit**, because a rewind to `target` needs the window `[target - 99, target]` as it was. A rewind that would need
/// something already evicted is refused by name, **before** anything is deleted ([`RootWindow::rewind_floor`]). The
/// default window (`from_store`, `in_memory`) retains everything: it is what the engine's own tests and any caller that
/// does not rewind deeply use.
pub struct RootWindow {
    store: Box<dyn KvStore>,
    tip_height: Option<u64>,
    /// How many heights to keep, if bounded.
    retain: Option<u64>,
    /// The highest height eviction has deleted (`None` while nothing was evicted).
    evicted_to: Option<u64>,
}

impl RootWindow {
    fn open(store: Box<dyn KvStore>) -> Result<Self, RootWindowError> {
        let tip_height = match store.get(&META_TIP_HEIGHT)? {
            Some(b) => {
                Some(u64::from_be_bytes(b.try_into().map_err(|_| {
                    StoreError::Backend("tip height meta was not 8 bytes".into())
                })?))
            },
            None => None,
        };
        let evicted_to = match store.get(&META_EVICTED)? {
            Some(b) => Some(decode_height(&b)?),
            None => None,
        };
        Ok(RootWindow { store, tip_height, retain: None, evicted_to })
    }

    /// The window over any store: Story 2.6b hands this a *staged* table, so its writes persist only when the caller
    /// commits the whole block's batch.
    pub fn from_store(store: Box<dyn KvStore>) -> Result<Self, RootWindowError> {
        Self::open(store)
    }

    /// The window over any store, **evicting** every height more than `retain` behind the tip (never fewer than
    /// `ROOT_WINDOW_LEN`: a window that evicts its own members is not a window). See the type's comment.
    pub fn from_store_retaining(store: Box<dyn KvStore>, retain: u64) -> Result<Self, RootWindowError> {
        let mut w = Self::open(store)?;
        w.retain = Some(retain.max(ROOT_WINDOW_LEN));
        Ok(w)
    }

    pub fn in_memory() -> Self {
        Self::open(Box::new(MemKvStore::new())).expect("a fresh in-memory store has no meta key to fail parsing")
    }

    /// **Tests only:** how many heights this window retains (`None`: everything). It exists so a test can pin that the owner
    /// *adopted* bounded retention (D-56), not only that the constant has the right value.
    #[cfg(test)]
    pub(crate) fn retention(&self) -> Option<u64> {
        self.retain
    }

    /// The lowest height `rollback_to` can still go back to: below it the window `[target - 99, target]` would need an
    /// index entry or a row that eviction deleted. `0` while nothing was evicted.
    pub fn rewind_floor(&self) -> u64 {
        match self.evicted_to {
            Some(e) => e.saturating_add(ROOT_WINDOW_LEN),
            None => 0,
        }
    }

    /// Reopens (or opens fresh) the window over `env`'s `roots` table, restoring `tip_height` if the table
    /// already held history — the case a node restart hits.
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_lmdb_env(env: &ChainStateLmdb) -> Result<Self, RootWindowError> {
        Self::open(Box::new(env.roots.clone()))
    }

    pub fn tip_height(&self) -> Option<u64> {
        self.tip_height
    }

    /// Records `height`'s root. A node calls this once per block, right after `NoteTree::commit_block`,
    /// whether or not that block appended anything — an unchanged root still needs to occupy its height so
    /// `contains` keeps considering it current for the full window, not just since it last changed.
    pub fn push(&mut self, height: u64, root: Field) -> Result<(), RootWindowError> {
        if let Some(tip) = self.tip_height {
            let expected = tip.checked_add(1).ok_or(RootWindowError::HeightOverflow)?;
            if height != expected {
                return Err(RootWindowError::NonSequentialHeight { expected, got: height });
            }
        }
        let prior = match self.store.get(&index_key(&root))? {
            Some(b) => Some(decode_height(&b)?),
            None => None,
        };
        self.store.put(&journal_key(height), &encode_prior(prior))?;
        self.store.put(&index_key(&root), &height.to_be_bytes())?;
        self.store.put(&height_key(height), &root)?;
        self.store.put(&META_TIP_HEIGHT, &height.to_be_bytes())?;
        if let Some(retain) = self.retain {
            self.evict(height, retain)?;
        }
        self.tip_height = Some(height);
        Ok(())
    }

    /// The height that fell off the back of a `retain`-wide window when `tip` was pushed: its row, its undo record and the
    /// index entry if (and only if) it is the root's *latest* height. One block's work (I-10). Idempotent.
    fn evict(&mut self, tip: u64, retain: u64) -> Result<(), RootWindowError> {
        let Some(old) = tip.checked_sub(retain) else { return Ok(()) };
        if let Some(bytes) = self.store.get(&height_key(old))? {
            let root: Field = bytes.try_into().map_err(|_| RootWindowError::CorruptIndex("a root was not 32 bytes".into()))?;
            if let Some(b) = self.store.get(&index_key(&root))? {
                if decode_height(&b)? == old {
                    self.store.delete(&index_key(&root))?;
                }
            }
        }
        self.store.delete(&height_key(old))?;
        self.store.delete(&journal_key(old))?;
        if self.evicted_to.map_or(true, |e| e < old) {
            self.store.put(&META_EVICTED, &old.to_be_bytes())?;
            self.evicted_to = Some(old);
        }
        Ok(())
    }

    /// True iff `root` is the tree's root at any height within `ROOT_WINDOW_LEN` blocks of the tip — i.e. a
    /// proof built against it must be accepted (matrix: "Two payments, same root"); anything older is refused
    /// (matrix: "Old root").
    ///
    /// **One store read, always** (D-53, I-10 read as "bounded by the block at a constant per payment"): the index holds the
    /// latest height the root was current at, and the root is in the window exactly when that height is. There is no scan
    /// to fall back on, for a root that is absent, current, or ninety-nine blocks old: a second mechanism that could
    /// disagree with the index is what D-38 forbids, and a scan would make the miss the expensive case.
    pub fn contains(&self, root: &Field) -> Result<bool, RootWindowError> {
        let Some(tip) = self.tip_height else { return Ok(false) };
        let floor = tip.saturating_sub(ROOT_WINDOW_LEN - 1);
        match self.store.get(&index_key(root))? {
            Some(b) => {
                let latest = decode_height(&b)?;
                Ok(latest >= floor && latest <= tip)
            },
            None => Ok(false),
        }
    }

    /// The window by scanning, **newest height first**: the reference `contains` is tested against. Never on a production
    /// path (the oldest-first scan this replaced charged its full 100 reads to exactly the wallets that had synced most
    /// recently; newest-first is the honest-wallet-cheap order, were a scan ever needed).
    #[cfg(test)]
    fn contains_by_scan(&self, root: &Field) -> Result<bool, RootWindowError> {
        let Some(tip) = self.tip_height else { return Ok(false) };
        let floor = tip.saturating_sub(ROOT_WINDOW_LEN - 1);
        for h in (floor..=tip).rev() {
            if let Some(bytes) = self.store.get(&height_key(h))? {
                if bytes == root {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    pub fn root_at(&self, height: u64) -> Result<Option<Field>, RootWindowError> {
        match self.store.get(&height_key(height))? {
            Some(bytes) => Ok(Some(
                bytes
                    .try_into()
                    .map_err(|_| StoreError::Backend("root was not 32 bytes".into()))?,
            )),
            None => Ok(None),
        }
    }

    /// Deletes every height above `target_height` — a reorg's Never clause has already been enforced by the
    /// caller checking nullifiers and the tree; this just forgets the abandoned branch's roots so a proof
    /// citing one of them is judged only against `contains`'s new, post-rollback view.
    pub fn rollback_to(&mut self, target_height: u64) -> Result<(), RootWindowError> {
        let tip = self.tip_height.ok_or(RootWindowError::NoHistory)?;
        if target_height >= tip {
            return Err(RootWindowError::CannotRollForward(target_height));
        }
        let floor = self.rewind_floor();
        if target_height < floor {
            return Err(RootWindowError::RewindBeyondRetention { target: target_height, floor });
        }
        // **Every read comes before the first write** (D-55 §3; the discipline `nullifiers.rs` and `notes.rs` follow). A
        // `MissingRoot` or `CorruptIndex` at height `k` used to surface after heights `k+1..tip` had been undone and with the
        // tip pointer still at `tip`, leaving index entries that named deleted heights, so `contains` answered true for a root
        // of the abandoned branch. Now a failure here changes nothing.
        let mut undo: Vec<(u64, Field, Option<u64>)> = Vec::new();
        let mut h = tip;
        while h > target_height {
            let root: Field = self
                .store
                .get(&height_key(h))?
                .ok_or(RootWindowError::MissingRoot(h))?
                .try_into()
                .map_err(|_| RootWindowError::CorruptIndex("a root was not 32 bytes".into()))?;
            let journal = self
                .store
                .get(&journal_key(h))?
                .ok_or_else(|| RootWindowError::CorruptIndex(format!("no undo record for height {h}")))?;
            undo.push((h, root, decode_prior(&journal)?));
            h -= 1;
        }
        // Newest first, so a root pushed at several heights has its index restored through each prior in turn. Each step is
        // one block's work (D-53): its root, its undo record, and the index entry they name.
        for (h, root, prior) in undo {
            match prior {
                Some(prior) => self.store.put(&index_key(&root), &prior.to_be_bytes())?,
                None => self.store.delete(&index_key(&root))?,
            }
            self.store.delete(&journal_key(h))?;
            self.store.delete(&height_key(h))?;
        }
        self.store.put(&META_TIP_HEIGHT, &target_height.to_be_bytes())?;
        self.tip_height = Some(target_height);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root(n: u8) -> Field {
        let mut f = [0u8; 32];
        f[31] = n;
        f
    }

    #[test]
    fn accepts_any_root_within_the_window_and_rejects_older() {
        let mut w = RootWindow::in_memory();
        for h in 1..=ROOT_WINDOW_LEN {
            w.push(h, root(1)).unwrap();
        }
        // Change the root once, at the tip.
        w.push(ROOT_WINDOW_LEN + 1, root(2)).unwrap();
        assert!(w.contains(&root(1)).unwrap(), "still within the window");
        assert!(w.contains(&root(2)).unwrap());
        assert!(!w.contains(&root(99)).unwrap(), "never seen");

        // Push past the window: root(1)'s only heights (1..=100) all fall outside [tip-99, tip] once we are
        // far enough ahead.
        for h in (ROOT_WINDOW_LEN + 2)..=(2 * ROOT_WINDOW_LEN + 5) {
            w.push(h, root(3)).unwrap();
        }
        assert!(
            !w.contains(&root(1)).unwrap(),
            "root(1)'s last height is now older than the window"
        );
        assert!(w.contains(&root(3)).unwrap());
    }

    #[test]
    fn two_payments_against_the_same_root_both_verify_in_one_block() {
        // roots.rs's contribution to the "concurrency" matrix row: the anchor both transactions cite (the
        // pre-block root) stays acceptable throughout the block that appends both their outputs, since the
        // window is only advanced once, by `push`, at block end.
        let mut w = RootWindow::in_memory();
        w.push(1, root(1)).unwrap();
        let anchor = root(1);
        assert!(w.contains(&anchor).unwrap(), "tx1's anchor");
        assert!(w.contains(&anchor).unwrap(), "tx2's anchor, same root, still accepted");
        w.push(2, root(2)).unwrap(); // the block commits with its new root
        assert!(
            w.contains(&anchor).unwrap(),
            "still within the window immediately after"
        );
    }

    #[test]
    fn rollback_forgets_abandoned_heights_and_a_3_block_reorg_matches_the_new_branch() {
        let mut w = RootWindow::in_memory();
        for h in 1..=5u64 {
            w.push(h, root(h as u8)).unwrap();
        }
        // A 3-block reorg from height 5 back to height 2, then a different branch.
        w.rollback_to(2).unwrap();
        assert_eq!(w.tip_height(), Some(2));
        assert!(
            !w.contains(&root(5)).unwrap(),
            "the abandoned branch's root 5 must be gone"
        );
        w.push(3, root(30)).unwrap();
        w.push(4, root(40)).unwrap();
        w.push(5, root(50)).unwrap();
        assert!(w.contains(&root(30)).unwrap());
        assert!(
            !w.contains(&root(3)).unwrap(),
            "the old branch's height-3 root must not reappear"
        );
    }

    #[test]
    fn deep_reorg_beyond_the_window_still_rolls_back() {
        let mut w = RootWindow::in_memory();
        for h in 1..=(3 * ROOT_WINDOW_LEN) {
            w.push(h, root((h % 250) as u8)).unwrap();
        }
        w.rollback_to(ROOT_WINDOW_LEN / 2).unwrap();
        assert_eq!(w.tip_height(), Some(ROOT_WINDOW_LEN / 2));
    }

    /// A node restart: `from_lmdb_env` over a store that already has history must recover `tip_height`, not
    /// start believing the window is empty (which would wrongly refuse every already-current root) or refuse
    /// a later `rollback_to` with `NoHistory`.
    #[test]
    fn lmdb_backed_window_persists_across_a_reopen() {
        use crate::chain_storage::kv;

        let dir = tempfile::tempdir().expect("tempdir");
        {
            let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("open env");
            let mut w = RootWindow::from_lmdb_env(&env).expect("open window");
            w.push(1, root(1)).unwrap();
            w.push(2, root(2)).unwrap();
        }

        let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("reopen env");
        let mut w = RootWindow::from_lmdb_env(&env).expect("reopen window");
        assert_eq!(w.tip_height(), Some(2));
        assert!(
            w.contains(&root(1)).unwrap(),
            "must not be wrongly refused after a restart"
        );
        assert!(w.contains(&root(2)).unwrap());

        // And a rollback against the reopened store works, rather than failing with NoHistory.
        w.rollback_to(1).unwrap();
        assert_eq!(w.tip_height(), Some(1));
        assert!(!w.contains(&root(2)).unwrap());
    }

    /// Story 21.35 (D-835): the node's `ROOT_WINDOW_LEN` is the shared crate's, re-exported, and this file defines no number of its own (an equal second
    /// literal would pass the value check, so the source is read too).
    #[test]
    fn story_21_35_the_node_reads_the_shared_root_window_length() {
        assert_eq!(ROOT_WINDOW_LEN, agc_constants::ROOT_WINDOW_LEN);
        let src = include_str!("roots.rs");
        assert!(src.lines().any(|l| l == "pub use agc_constants::ROOT_WINDOW_LEN;"), "the node re-exports the one definition");
        assert!(
            !src.lines().map(str::trim_start).any(|l| l.starts_with("const ROOT_WINDOW_LEN") || l.starts_with("pub const ROOT_WINDOW_LEN")),
            "the node must define no window length of its own"
        );
    }

    /// D-18 froze the window at 100 blocks at 120 s; Story 1.25 keeps its 3.3 hours at 60 s: 200 blocks. `contains` must honour exactly that many
    /// heights: a root last current at `tip - 199` is accepted and one last current at `tip - 200` is refused. The loop-bound tests
    /// above scale with the constant, so this one pins both the number and the edge.
    #[test]
    fn the_window_is_exactly_200_blocks() {
        assert_eq!(ROOT_WINDOW_LEN, 200, "D-18 as moved by Story 1.25; changing it after genesis is a hard fork");
        let mut w = RootWindow::in_memory();
        for h in 1..=400u64 {
            // A distinct root per height, so each is current at exactly one height.
            let mut f = [0u8; 32];
            f[24..].copy_from_slice(&h.to_be_bytes());
            w.push(h, f).unwrap();
        }
        let at = |h: u64| {
            let mut f = [0u8; 32];
            f[24..].copy_from_slice(&h.to_be_bytes());
            f
        };
        assert!(w.contains(&at(400)).unwrap(), "the tip");
        assert!(w.contains(&at(201)).unwrap(), "tip - 199, the oldest height in the window");
        assert!(!w.contains(&at(200)).unwrap(), "tip - 200, one past the window");
    }

    // ---- D-53: the root -> height index ------------------------------------------------------------------------------

    /// A store that counts its reads.
    struct CountingStore {
        inner: MemKvStore,
        reads: std::rc::Rc<std::cell::Cell<u64>>,
    }

    impl KvStore for CountingStore {
        fn seek_prefix(&self, _prefix: &[u8], _from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
            Err(StoreError::Backend("this store cannot seek by prefix (only the award table's backends need it)".into()))
        }

        fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
            self.reads.set(self.reads.get() + 1);
            self.inner.get(key)
        }

        fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
            self.inner.put(key, value)
        }

        fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
            self.inner.delete(key)
        }
    }

    /// **`contains` is one store read** wherever the root sits: the tip, the oldest height in the window, one past it, a
    /// root that was never seen, a root that left the window. The counted reads are the measurement (I-10: a per-payment
    /// multiplier is a number somebody picks; here there is none).
    #[test]
    fn contains_costs_exactly_one_read_whatever_the_window_holds() {
        let reads = std::rc::Rc::new(std::cell::Cell::new(0u64));
        let mut w =
            RootWindow::from_store(Box::new(CountingStore { inner: MemKvStore::new(), reads: reads.clone() })).unwrap();
        let at = |h: u64| {
            let mut f = [0u8; 32];
            f[24..].copy_from_slice(&h.to_be_bytes());
            f
        };
        for h in 1..=600u64 {
            w.push(h, at(h)).unwrap();
        }
        for (what, root, expected) in [
            ("the tip", at(600), true),
            ("tip - 199, the oldest in the window", at(401), true),
            ("tip - 200, one past it", at(400), false),
            ("ancient", at(1), false),
            ("never seen", at(9_999), false),
        ] {
            let before = reads.get();
            assert_eq!(w.contains(&root).unwrap(), expected, "{what}");
            assert_eq!(reads.get() - before, 1, "{what}: one read, not a scan of the window");
        }
    }

    /// The index agrees with the newest-first scan at every step of a long random walk of pushes (with repeated roots, the
    /// case the index's "latest height" and its undo records exist for) and rollbacks of every depth, including past the
    /// window and to height 0.
    #[test]
    fn the_index_equals_the_scan_across_random_pushes_repeated_roots_and_rollbacks() {
        let mut rng = 0x1234_5678_9ABC_DEF0u64;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        let mut w = RootWindow::in_memory();
        let mut tip = 0u64;
        for step in 0..6_000u64 {
            if tip > 0 && next() % 40 == 0 {
                let depth = match next() % 3 {
                    0 => 1 + next() % 5,
                    1 => 1 + next() % 130,
                    _ => 1 + next() % tip,
                };
                let target = tip.saturating_sub(depth.min(tip));
                if target < tip {
                    w.rollback_to(target).unwrap();
                    tip = target;
                }
            } else {
                tip += 1;
                // A small pool of roots, so the same root recurs at many heights, adjacent and far apart.
                w.push(tip, root((next() % 23) as u8)).unwrap();
            }
            if step % 7 == 0 {
                for n in 0..25u8 {
                    assert_eq!(
                        w.contains(&root(n)).unwrap(),
                        w.contains_by_scan(&root(n)).unwrap(),
                        "step {step}, tip {tip}, root {n}"
                    );
                }
            }
        }
    }

    /// A rollback restores the index through *each* prior height of a root pushed several times, and an unrelated root's
    /// entry is untouched.
    #[test]
    fn a_rollback_restores_the_index_through_every_prior_height_of_a_repeated_root() {
        let mut w = RootWindow::in_memory();
        for h in 1..=4u64 {
            w.push(h, root(1)).unwrap();
        }
        w.push(5, root(2)).unwrap();
        w.push(6, root(1)).unwrap();
        // Height 6 undone: root 1's latest height is 4 again (and root 2's is 5).
        w.rollback_to(5).unwrap();
        assert!(w.contains(&root(1)).unwrap() && w.contains(&root(2)).unwrap());
        w.rollback_to(2).unwrap();
        assert!(w.contains(&root(1)).unwrap(), "root 1 is still at heights 1 and 2");
        assert!(!w.contains(&root(2)).unwrap(), "root 2 was only ever at height 5");
        w.rollback_to(0).unwrap();
        assert!(!w.contains(&root(1)).unwrap(), "back at height 0 nothing is in the window");
    }

    // ---- D-55: a failed rollback changes nothing; eviction -----------------------------------------------------------

    /// A store two handles can see, so a test can damage it behind the window's back.
    #[derive(Clone, Default)]
    struct SharedStore(std::rc::Rc<std::cell::RefCell<MemKvStore>>);

    impl KvStore for SharedStore {
        fn seek_prefix(&self, _prefix: &[u8], _from: &[u8]) -> Result<Option<(Vec<u8>, Vec<u8>)>, StoreError> {
            Err(StoreError::Backend("this store cannot seek by prefix (only the award table's backends need it)".into()))
        }

        fn get(&self, key: &[u8]) -> Result<Option<Vec<u8>>, StoreError> {
            self.0.borrow().get(key)
        }

        fn put(&mut self, key: &[u8], value: &[u8]) -> Result<(), StoreError> {
            self.0.borrow_mut().put(key, value)
        }

        fn delete(&mut self, key: &[u8]) -> Result<(), StoreError> {
            self.0.borrow_mut().delete(key)
        }
    }

    /// **A rollback that fails part-way leaves nothing behind** (D-55 §3). A row missing at height `k` used to be found
    /// after heights `k+1..tip` were already undone: `tip_height` still said `tip`, and the index named heights whose rows
    /// were gone, so `contains` accepted a root of the abandoned branch. Every read now precedes the first write: the
    /// failure leaves every row, every undo record and every index entry exactly as it was.
    #[test]
    fn a_rollback_that_fails_partway_deletes_nothing_and_leaves_no_index_entry_naming_a_deleted_height() {
        let store = SharedStore::default();
        let mut w = RootWindow::from_store(Box::new(store.clone())).unwrap();
        for h in 1..=10u64 {
            w.push(h, root(h as u8)).unwrap();
        }
        let before: Vec<_> = (1..=10u8).map(|n| w.contains(&root(n)).unwrap()).collect();
        // Damage the middle of the range the rollback must walk: height 6's row.
        store.0.borrow_mut().delete(&height_key(6)).unwrap();
        let err = w.rollback_to(2).expect_err("a missing row must fail the rollback");
        assert!(matches!(err, RootWindowError::MissingRoot(6)), "{err:?}");
        assert_eq!(w.tip_height(), Some(10), "the tip did not move");
        for h in [10u64, 9, 8, 7, 5, 4, 3] {
            assert!(store.get(&height_key(h)).unwrap().is_some(), "the row at {h} was deleted by a failed rollback");
            assert!(store.get(&journal_key(h)).unwrap().is_some(), "the undo record at {h} was deleted");
        }
        // No index entry names a deleted height: every root's entry points at a height whose row is still there, except the
        // one row the test itself removed.
        for n in 1..=10u8 {
            let latest = decode_height(&store.get(&index_key(&root(n))).unwrap().expect("index entry survives")).unwrap();
            assert_eq!(latest, n as u64, "root {n}'s entry was rewritten by a failed rollback");
        }
        let after: Vec<_> = (1..=10u8).map(|n| w.contains(&root(n)).unwrap()).collect();
        assert_eq!(before, after, "contains answers exactly as before the failed rollback");

        // And a missing undo record, the other way a rollback can fail, is the same.
        let store = SharedStore::default();
        let mut w = RootWindow::from_store(Box::new(store.clone())).unwrap();
        for h in 1..=10u64 {
            w.push(h, root(h as u8)).unwrap();
        }
        store.0.borrow_mut().delete(&journal_key(4)).unwrap();
        assert!(matches!(w.rollback_to(2), Err(RootWindowError::CorruptIndex(_))));
        assert_eq!(w.tip_height(), Some(10));
        for h in 5..=10u64 {
            assert!(store.get(&height_key(h)).unwrap().is_some(), "the row at {h} was deleted by a failed rollback");
        }
    }

    /// **Eviction bounds the store by the retention, not by the chain** (D-55), and a rewind that would need what it deleted
    /// is refused by name before anything changes.
    #[test]
    fn a_retaining_window_evicts_what_left_it_and_refuses_a_rewind_that_would_need_it() {
        let at = |h: u64| {
            let mut f = [0u8; 32];
            f[24..].copy_from_slice(&h.to_be_bytes());
            f
        };
        let store = SharedStore::default();
        let mut w = RootWindow::from_store_retaining(Box::new(store.clone()), ROOT_WINDOW_LEN).unwrap();
        assert_eq!(w.rewind_floor(), 0, "nothing evicted yet");
        for h in 1..=1_000u64 {
            w.push(h, at(h)).unwrap();
        }
        let keys = |prefix_len: usize| store.0.borrow().keys_of_len(prefix_len);
        assert_eq!(keys(8), ROOT_WINDOW_LEN as usize, "height rows: the retention, not the chain");
        assert_eq!(keys(9), ROOT_WINDOW_LEN as usize, "undo records: the retention");
        assert_eq!(keys(33), ROOT_WINDOW_LEN as usize, "index entries: one per retained distinct root");
        // The retention is the window itself, so the highest evicted height is the tip less the window (900 at the old 100 blocks, 800 at 200).
        let evicted = 1_000 - ROOT_WINDOW_LEN;
        assert!(w.contains(&at(1_000)).unwrap() && w.contains(&at(evicted + 1)).unwrap() && !w.contains(&at(evicted)).unwrap());
        assert_eq!(w.rewind_floor(), evicted + ROOT_WINDOW_LEN, "the highest evicted height is the tip less the window");

        // A rewind to the floor is allowed; one below it is refused and changes nothing.
        let err = w.rollback_to(w.rewind_floor() - 1).expect_err("below the floor");
        assert!(matches!(err, RootWindowError::RewindBeyondRetention { target: 999, floor: 1_000 }), "{err:?}");
        assert_eq!(w.tip_height(), Some(1_000));
        assert!(w.contains(&at(1_000)).unwrap());
    }

    /// **The key count after a rewind** (D-56): the bound test above has no rewind and the rewind test counts no keys. A
    /// rewind restores the window below the tip and must not leave a row, an undo record or an index entry for a height it
    /// undid, nor resurrect one eviction deleted. (The index's own leak, an entry whose restored height is below the floor,
    /// is deferred to Story 6.4: it answers correctly.)
    #[test]
    fn a_retaining_window_holds_the_retention_in_keys_after_a_rewind_too() {
        let at = |h: u64| {
            let mut f = [0u8; 32];
            f[24..].copy_from_slice(&h.to_be_bytes());
            f
        };
        let store = SharedStore::default();
        let retain = ROOT_WINDOW_LEN + 30;
        let mut w = RootWindow::from_store_retaining(Box::new(store.clone()), retain).unwrap();
        for h in 1..=1_000u64 {
            w.push(h, at(h)).unwrap();
        }
        let floor = w.rewind_floor();
        assert_eq!(floor, 970, "the tip less 30 (the retention beyond the window): the highest evicted height is 970 - ROOT_WINDOW_LEN");
        let evicted = floor - ROOT_WINDOW_LEN;
        w.rollback_to(980).unwrap();
        let keys = |prefix_len: usize| store.0.borrow().keys_of_len(prefix_len);
        // Heights `evicted + 1..=980` remain (110 at the old 100-block window, 210 at 200): what eviction deleted stays deleted, what the rewind undid is gone.
        let remaining = (980 - evicted) as usize;
        assert_eq!(keys(8), remaining, "height rows after the rewind");
        assert_eq!(keys(9), remaining, "undo records after the rewind");
        assert_eq!(keys(33), remaining, "index entries after the rewind (all roots distinct)");
        assert!(w.contains(&at(980)).unwrap() && !w.contains(&at(981)).unwrap());
    }

    /// A retaining window answers `contains` exactly as an unbounded one does, through a random walk of pushes (with repeated
    /// roots) and every rewind the floor permits: eviction changes what is stored, never what is accepted.
    #[test]
    fn a_retaining_window_equals_an_unbounded_one_through_random_pushes_and_permitted_rewinds() {
        let mut rng = 0x0DDB_1A5E_5BAD_5EEDu64;
        let mut next = move || {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            rng
        };
        let mut small = RootWindow::from_store_retaining(Box::new(MemKvStore::new()), ROOT_WINDOW_LEN + 30).unwrap();
        let mut full = RootWindow::in_memory();
        let mut tip = 0u64;
        let mut rewinds = 0u32;
        for step in 0..4_000u64 {
            if tip > 0 && next() % 30 == 0 {
                let target = tip.saturating_sub(1 + next() % 40);
                if target < tip && target >= small.rewind_floor() {
                    small.rollback_to(target).unwrap();
                    full.rollback_to(target).unwrap();
                    tip = target;
                    rewinds += 1;
                }
            } else {
                tip += 1;
                let r = root((next() % 31) as u8);
                small.push(tip, r).unwrap();
                full.push(tip, r).unwrap();
            }
            if step % 5 == 0 {
                for n in 0..33u8 {
                    assert_eq!(
                        small.contains(&root(n)).unwrap(),
                        full.contains(&root(n)).unwrap(),
                        "step {step}, tip {tip}, root {n}"
                    );
                }
            }
        }
        assert!(rewinds > 20, "the walk must exercise rewinds ({rewinds})");
    }
}
