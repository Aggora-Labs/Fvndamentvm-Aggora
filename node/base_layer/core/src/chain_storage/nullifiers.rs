// Copyright 2026. The AggoraCoin Project
//
// Story 2.5: the nullifier set. A nullifier is rejected if it has ever been spent, **whatever root its proof
// used** (Code Map "Never": "Accept a nullifier because its proof used a different root") — this module's
// `contains`/`insert_if_absent` take no root argument at all, so that rule holds by construction, not by
// remembering to check it at every call site.
//
// Reorg safety (the matrix's subtlest row): a nullifier spent only on an abandoned branch must become
// spendable again once that branch is rolled back. Unlike the note tree's cells, a nullifier is only ever
// inserted once (a second insert of the same key is the double-spend this set exists to catch) and never
// overwritten in place, so — unlike `notes.rs` — no before/after undo log is needed: a per-height index of
// which nullifiers were added at that height is enough to remove exactly them on rollback.
use serde::{Deserialize, Serialize};

#[cfg(any(test, feature = "fault-injection"))]
use crate::chain_storage::kv::ChainStateLmdb;
use crate::chain_storage::{
    kv::{KvStore, MemKvStore, StoreError},
    poseidon2::Field,
};

#[derive(Debug, thiserror::Error)]
pub enum NullifierError {
    #[error("nullifier already spent (double spend)")]
    AlreadySpent,
    #[error("insert_if_absent called with no open block; call begin_block first")]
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
    #[error("no by-height record for height {0} (a reorg deeper than any retained record, or a bug)")]
    MissingByHeightRecord(u64),
    #[error("the set has a tip but no nullifier count: a store from before the counter existed")]
    MissingCount,
    #[error("the nullifier count would underflow: the by-height records hold more than the count says")]
    CountUnderflow,
    #[error("storage error: {0}")]
    Store(#[from] StoreError),
    #[error("(de)serialisation error: {0}")]
    Serde(String),
}

fn height_key(h: u64) -> [u8; 8] {
    h.to_be_bytes()
}

/// A 1-byte key into `by_height`, distinct from every real height key (always 8 bytes): the current tip
/// height, so reopening over a store that already has history (a node restart) restores `tip_height` instead
/// of leaving it `None`. `contains` does not depend on `tip_height` (it is a plain membership lookup, so
/// double-spend rejection is correct after a restart either way), but `rollback_to` does — without this, a
/// restarted node asked to roll back would fail with `NoHistory` even though the nullifiers it needs to free
/// are sitting right there in `by_height`.
const META_TIP_HEIGHT: [u8; 1] = [0xFF];

/// A 1-byte key into `by_height`: how many nullifiers the set holds (8 bytes big-endian), kept in the same writes as the tip
/// (DW-125: a content counter `check_aligned` can compare against the note tree without scanning anything).
const META_COUNT: [u8; 1] = [0xFE];

fn ser<T: Serialize>(v: &T) -> Result<Vec<u8>, NullifierError> {
    bincode::serialize(v).map_err(|e| NullifierError::Serde(e.to_string()))
}

fn de<T: for<'a> Deserialize<'a>>(b: &[u8]) -> Result<T, NullifierError> {
    bincode::deserialize(b).map_err(|e| NullifierError::Serde(e.to_string()))
}

pub struct NullifierSet {
    /// nullifier (32 bytes) -> the height it was spent at.
    members: Box<dyn KvStore>,
    /// height -> the list of nullifiers first spent at that height (for rollback).
    by_height: Box<dyn KvStore>,
    tip_height: Option<u64>,
    /// How many nullifiers are in the set (DW-125). Persisted beside the tip (`META_COUNT`).
    count: u64,
    open_height: Option<u64>,
    pending: Vec<Field>,
}

impl NullifierSet {
    fn open(members: Box<dyn KvStore>, by_height: Box<dyn KvStore>) -> Result<Self, NullifierError> {
        let tip_height = match by_height.get(&META_TIP_HEIGHT)? {
            Some(b) => {
                Some(u64::from_be_bytes(b.try_into().map_err(|_| {
                    StoreError::Backend("tip height meta was not 8 bytes".into())
                })?))
            },
            None => None,
        };
        let count = match by_height.get(&META_COUNT)? {
            Some(b) => u64::from_be_bytes(
                b.try_into()
                    .map_err(|_| StoreError::Backend("nullifier count meta was not 8 bytes".into()))?,
            ),
            // A set that holds a tip and no count is from before the counter existed (the store format refuses it by
            // version); a fresh one has neither.
            None if tip_height.is_none() => 0,
            None => return Err(NullifierError::MissingCount),
        };
        Ok(NullifierSet {
            members,
            by_height,
            tip_height,
            count,
            open_height: None,
            pending: Vec::new(),
        })
    }

    /// The set over any two stores: Story 2.6b hands this *staged* tables, so its writes persist only when the caller
    /// commits the whole block's batch.
    pub fn from_stores(members: Box<dyn KvStore>, by_height: Box<dyn KvStore>) -> Result<Self, NullifierError> {
        Self::open(members, by_height)
    }

    pub fn in_memory() -> Self {
        Self::open(Box::new(MemKvStore::new()), Box::new(MemKvStore::new()))
            .expect("a fresh in-memory store has no meta key to fail parsing")
    }

    /// Reopens (or opens fresh) the set over `env`'s nullifier tables, restoring `tip_height` if they already
    /// held history — the case a node restart hits.
    #[cfg(any(test, feature = "fault-injection"))]
    pub fn from_lmdb_env(env: &ChainStateLmdb) -> Result<Self, NullifierError> {
        Self::open(
            Box::new(env.nullifiers.clone()),
            Box::new(env.nullifiers_by_height.clone()),
        )
    }

    pub fn tip_height(&self) -> Option<u64> {
        self.tip_height
    }

    /// How many nullifiers the set holds: one per payment on the chain (DW-125's content counter).
    pub fn count(&self) -> u64 {
        self.count
    }

    /// How many rows the set holds, walked one by one. [`NullifierSet::count`] is a stored number, and a row lost from the disk leaves it
    /// as it was. The operator's repair compares the two; no block path walks the set.
    pub(crate) fn count_rows(&self) -> Result<u64, NullifierError> {
        let mut rows = 0u64;
        // Not the empty key: LMDB refuses to seek to it. A row's key is 32 bytes, so every row sorts at or after this one.
        let mut from = vec![0u8];
        while let Some((key, _)) = self.members.seek_prefix(&[], &from)? {
            rows = rows.saturating_add(1);
            from = key;
            from.push(0);
        }
        Ok(rows)
    }

    /// Story 3.3c: the height at which `nullifier` was first spent on the current chain, or `None`. The same lookup as
    /// [`NullifierSet::contains`], keeping the value it already stores (a wallet asking whether its payment is deep enough to be
    /// final needs the height, not only the fact).
    pub fn spent_at(&self, nullifier: &Field) -> Result<Option<u64>, NullifierError> {
        match self.members.get(nullifier)? {
            Some(b) => Ok(Some(u64::from_be_bytes(b.try_into().map_err(|_| {
                NullifierError::Store(StoreError::Backend("a spent nullifier's height was not 8 bytes".into()))
            })?))),
            None => Ok(None),
        }
    }

    /// Whatever root a proof used: this takes none, so it cannot be asked to ignore that (Code Map's Never).
    pub fn contains(&self, nullifier: &Field) -> Result<bool, NullifierError> {
        Ok(self.members.get(nullifier)?.is_some())
    }

    pub fn begin_block(&mut self, height: u64) -> Result<(), NullifierError> {
        if self.open_height.is_some() {
            return Err(NullifierError::BlockAlreadyOpen);
        }
        if let Some(tip) = self.tip_height {
            let expected = tip.checked_add(1).ok_or(NullifierError::HeightOverflow)?;
            if height != expected {
                return Err(NullifierError::NonSequentialHeight { expected, got: height });
            }
        }
        self.open_height = Some(height);
        self.pending.clear();
        Ok(())
    }

    /// Rejects a nullifier already seen (a double spend, `NullifierError::AlreadySpent`), inserting it
    /// otherwise. Two distinct nullifiers in the same open block both succeed (the matrix's "Two payments,
    /// same root" row is about the tree/root anchor; nullifier-wise it only requires the nullifiers differ).
    pub fn insert_if_absent(&mut self, nullifier: Field) -> Result<(), NullifierError> {
        self.open_height.ok_or(NullifierError::NoOpenBlock)?;
        if self.contains(&nullifier)? {
            return Err(NullifierError::AlreadySpent);
        }
        self.members
            .put(&nullifier, &height_key(self.open_height.expect("checked above")))?;
        self.pending.push(nullifier);
        Ok(())
    }

    /// Abandons the open block: every nullifier it inserted is removed again, so the set is exactly as it was before
    /// `begin_block` (DW-62: an open block's writes reached the store with no way to take them back).
    pub fn abort_block(&mut self) -> Result<(), NullifierError> {
        self.open_height.take().ok_or(NullifierError::NoOpenBlock)?;
        for nf in std::mem::take(&mut self.pending) {
            self.members.delete(&nf)?;
        }
        Ok(())
    }

    pub fn commit_block(&mut self) -> Result<(), NullifierError> {
        let height = self.open_height.take().ok_or(NullifierError::NoOpenBlock)?;
        let count = self.count.saturating_add(self.pending.len() as u64);
        // Always write a record, even an empty one for a block that spent nothing — `rollback_to` below relies
        // on every committed height having *some* record, so a missing one is unambiguously a bug (a pruned or
        // corrupted journal), not an ordinary empty block, and can error instead of silently under-rolling-back.
        self.by_height
            .put(&height_key(height), &ser(&std::mem::take(&mut self.pending))?)?;
        self.by_height.put(&META_COUNT, &count.to_be_bytes())?;
        self.by_height.put(&META_TIP_HEIGHT, &height.to_be_bytes())?;
        self.tip_height = Some(height);
        self.count = count;
        Ok(())
    }

    /// **Story 6.4 (D-224): drops the by-height record of the block at `height`**, which is below the rewind floor and so can never be undone
    /// again. The nullifiers themselves stay in the set (that is the double-spend guard); only the list of which were first spent at this
    /// height goes. The caller owns the rule that `height` is strictly below the floor; idempotent.
    pub(crate) fn evict_record(&mut self, height: u64) -> Result<(), NullifierError> {
        self.by_height.delete(&height_key(height))?;
        Ok(())
    }

    /// Undoes every block above `target_height`, in reverse order: every nullifier first spent at one of
    /// those heights is removed from the set, so — if it was spent only there, i.e. only on the abandoned
    /// branch — it becomes spendable again (the acceptance criterion this test name in the spec's
    /// Verification block exists to pin: `reorg_nullifier_rollback`). Every height in `(target_height, tip]`
    /// must have a record (`commit_block` always writes one, even an empty one) — a missing record is a bug
    /// (`MissingByHeightRecord`), not silently treated as "nothing to undo here".
    pub fn rollback_to(&mut self, target_height: u64) -> Result<(), NullifierError> {
        if self.open_height.is_some() {
            return Err(NullifierError::BlockAlreadyOpen);
        }
        let tip = self.tip_height.ok_or(NullifierError::NoHistory)?;
        if target_height >= tip {
            return Err(NullifierError::CannotRollForward(target_height));
        }
        // Read and decode every record in (target_height, tip] before changing anything, so a missing or corrupt
        // one fails the rollback with the set untouched, not half undone with a stale tip.
        let mut records = Vec::new();
        let mut h = tip;
        while h > target_height {
            let bytes = self
                .by_height
                .get(&height_key(h))?
                .ok_or(NullifierError::MissingByHeightRecord(h))?;
            let nfs: Vec<Field> = de(&bytes)?;
            records.push((h, nfs));
            h -= 1;
        }
        let removed: u64 = records.iter().map(|(_, nfs)| nfs.len() as u64).sum();
        let count = self.count.checked_sub(removed).ok_or(NullifierError::CountUnderflow)?;
        for (h, nfs) in records {
            for nf in nfs {
                self.members.delete(&nf)?;
            }
            self.by_height.delete(&height_key(h))?;
        }
        self.by_height.put(&META_COUNT, &count.to_be_bytes())?;
        self.by_height.put(&META_TIP_HEIGHT, &target_height.to_be_bytes())?;
        self.tip_height = Some(target_height);
        self.count = count;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nf(n: u8) -> Field {
        let mut f = [0u8; 32];
        f[31] = n;
        f
    }

    #[test]
    fn double_spend_is_rejected_regardless_of_which_root_the_second_proof_used() {
        // The API has no root parameter at all: "whatever root its proof used" holds by construction.
        let mut s = NullifierSet::in_memory();
        s.begin_block(1).unwrap();
        s.insert_if_absent(nf(1)).unwrap();
        let err = s.insert_if_absent(nf(1)).unwrap_err();
        assert!(matches!(err, NullifierError::AlreadySpent));
        s.commit_block().unwrap();

        s.begin_block(2).unwrap();
        let err = s.insert_if_absent(nf(1)).unwrap_err();
        assert!(
            matches!(err, NullifierError::AlreadySpent),
            "still rejected in a later block"
        );
    }

    #[test]
    fn two_distinct_nullifiers_in_one_block_both_land() {
        let mut s = NullifierSet::in_memory();
        s.begin_block(1).unwrap();
        s.insert_if_absent(nf(1)).unwrap();
        s.insert_if_absent(nf(2)).unwrap();
        s.commit_block().unwrap();
        assert!(s.contains(&nf(1)).unwrap());
        assert!(s.contains(&nf(2)).unwrap());
    }

    /// Story 3.3c: `spent_at` is the height a nullifier was first spent at, `None` for one never spent, and `None` again after the
    /// reorg that removed the block (so a wallet asking about a payment on an abandoned branch is told it is not on the chain).
    #[test]
    fn spent_at_is_the_first_spending_height_and_forgets_a_rolled_back_block() {
        let mut s = NullifierSet::in_memory();
        assert_eq!(s.spent_at(&nf(7)).unwrap(), None);
        s.begin_block(1).unwrap();
        s.insert_if_absent(nf(7)).unwrap();
        s.commit_block().unwrap();
        s.begin_block(2).unwrap();
        s.insert_if_absent(nf(8)).unwrap();
        s.commit_block().unwrap();
        assert_eq!((s.spent_at(&nf(7)).unwrap(), s.spent_at(&nf(8)).unwrap(), s.spent_at(&nf(9)).unwrap()), (Some(1), Some(2), None));
        assert_eq!(s.spent_at(&nf(8)).unwrap().is_some(), s.contains(&nf(8)).unwrap(), "the same membership as `contains`");
        s.rollback_to(1).unwrap();
        assert_eq!((s.spent_at(&nf(7)).unwrap(), s.spent_at(&nf(8)).unwrap()), (Some(1), None));
    }

    /// `reorg_nullifier_rollback` — the exact test name the spec's Verification block names, so
    /// `cargo test -p tari_core reorg_nullifier_rollback` finds it.
    #[test]
    fn reorg_nullifier_rollback() {
        let mut s = NullifierSet::in_memory();
        s.begin_block(1).unwrap();
        s.insert_if_absent(nf(10)).unwrap(); // survives the reorg
        s.commit_block().unwrap();

        s.begin_block(2).unwrap();
        s.insert_if_absent(nf(20)).unwrap(); // only on the abandoned branch
        s.commit_block().unwrap();

        s.begin_block(3).unwrap();
        s.insert_if_absent(nf(30)).unwrap(); // only on the abandoned branch
        s.commit_block().unwrap();

        assert!(s.contains(&nf(20)).unwrap());
        assert!(s.contains(&nf(30)).unwrap());

        // A 3-block reorg back to height 1.
        s.rollback_to(1).unwrap();
        assert!(s.contains(&nf(10)).unwrap(), "unaffected by the reorg");
        assert!(
            !s.contains(&nf(20)).unwrap(),
            "spendable again: it was spent only on the abandoned branch"
        );
        assert!(
            !s.contains(&nf(30)).unwrap(),
            "spendable again: it was spent only on the abandoned branch"
        );

        // The new branch can now spend nf(20) legitimately.
        s.begin_block(2).unwrap();
        s.insert_if_absent(nf(20)).unwrap();
        s.commit_block().unwrap();
        assert!(s.contains(&nf(20)).unwrap());
    }

    #[test]
    fn deep_reorg_beyond_100_blocks_still_frees_abandoned_nullifiers() {
        let mut s = NullifierSet::in_memory();
        for h in 1..=150u64 {
            s.begin_block(h).unwrap();
            s.insert_if_absent(nf((h % 250) as u8)).unwrap();
            s.commit_block().unwrap();
        }
        s.rollback_to(20).unwrap();
        for h in 21..=150u64 {
            assert!(
                !s.contains(&nf((h % 250) as u8)).unwrap(),
                "height {h}'s nullifier must be freed"
            );
        }
        for h in 1..=20u64 {
            assert!(
                s.contains(&nf((h % 250) as u8)).unwrap(),
                "height {h}'s nullifier must survive"
            );
        }
    }

    /// A node restart: `from_lmdb_env` over tables that already have history must recover `tip_height`, or a
    /// later `rollback_to` fails with `NoHistory` even though the nullifiers it needs to free are on disk.
    #[test]
    fn lmdb_backed_set_persists_across_a_reopen() {
        use crate::chain_storage::kv;

        let dir = tempfile::tempdir().expect("tempdir");
        {
            let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("open env");
            let mut s = NullifierSet::from_lmdb_env(&env).expect("open set");
            s.begin_block(1).unwrap();
            s.insert_if_absent(nf(1)).unwrap();
            s.commit_block().unwrap();
            s.begin_block(2).unwrap();
            s.insert_if_absent(nf(2)).unwrap();
            s.commit_block().unwrap();
        }

        let env = kv::open_chain_state_env(dir.path(), Default::default()).expect("reopen env");
        let mut s = NullifierSet::from_lmdb_env(&env).expect("reopen set");
        assert_eq!(s.tip_height(), Some(2));
        assert!(s.contains(&nf(1)).unwrap());
        assert!(s.contains(&nf(2)).unwrap());

        // Rollback against the reopened tables works, rather than failing with NoHistory.
        s.rollback_to(1).unwrap();
        assert!(s.contains(&nf(1)).unwrap());
        assert!(
            !s.contains(&nf(2)).unwrap(),
            "freed: it was spent only after the rollback target"
        );
    }

    #[test]
    fn rollback_is_refused_while_a_block_is_open() {
        let mut s = NullifierSet::in_memory();
        s.begin_block(1).unwrap();
        s.commit_block().unwrap();
        s.begin_block(2).unwrap();
        s.insert_if_absent(nf(1)).unwrap();
        // nf(1) is already in `members` and only the open block's pending list can remove it.
        assert!(matches!(s.rollback_to(0), Err(NullifierError::BlockAlreadyOpen)));
        s.commit_block().unwrap();
        s.rollback_to(1).unwrap();
        assert!(!s.contains(&nf(1)).unwrap());
    }

    #[test]
    fn a_rollback_that_cannot_complete_changes_nothing() {
        let mut s = NullifierSet::in_memory();
        for h in 5..=6u64 {
            s.begin_block(h).unwrap();
            s.insert_if_absent(nf(h as u8)).unwrap();
            s.commit_block().unwrap();
        }
        assert!(matches!(s.rollback_to(2), Err(NullifierError::MissingByHeightRecord(4))));
        assert_eq!(s.tip_height(), Some(6));
        assert!(s.contains(&nf(5)).unwrap());
        assert!(s.contains(&nf(6)).unwrap());
        s.rollback_to(5).unwrap();
        assert!(!s.contains(&nf(6)).unwrap());
    }

    /// DW-62: an open block can be abandoned; the nullifiers it inserted are gone and the set takes the next block.
    #[test]
    fn abort_block_removes_what_the_open_block_inserted() {
        let mut set = NullifierSet::in_memory();
        set.begin_block(1).unwrap();
        set.insert_if_absent(nf(1)).unwrap();
        set.commit_block().unwrap();
        set.begin_block(2).unwrap();
        set.insert_if_absent(nf(2)).unwrap();
        set.insert_if_absent(nf(3)).unwrap();
        set.abort_block().unwrap();
        assert!(set.contains(&nf(1)).unwrap(), "an earlier block's nullifier stays");
        assert!(!set.contains(&nf(2)).unwrap() && !set.contains(&nf(3)).unwrap());
        assert_eq!(set.tip_height(), Some(1));
        assert!(matches!(set.abort_block(), Err(NullifierError::NoOpenBlock)));
        set.begin_block(2).unwrap();
        set.insert_if_absent(nf(2)).unwrap();
        set.commit_block().unwrap();
        assert!(set.contains(&nf(2)).unwrap());
    }

    #[test]
    fn a_set_with_a_tip_and_no_count_is_refused_by_name() {
        let mut by_height = MemKvStore::new();
        by_height.put(&META_TIP_HEIGHT, &3u64.to_be_bytes()).unwrap();
        let e = NullifierSet::from_stores(Box::new(MemKvStore::new()), Box::new(by_height)).err().expect("refused");
        assert!(matches!(e, NullifierError::MissingCount), "{e:?}");
    }

    #[test]
    fn a_rollback_that_removes_more_than_the_count_says_underflows_by_name_and_writes_nothing() {
        let mut s = NullifierSet::in_memory();
        for h in 0..3u8 {
            s.begin_block(u64::from(h)).unwrap();
            s.insert_if_absent(nf(h + 1)).unwrap();
            s.commit_block().unwrap();
        }
        assert_eq!(s.count(), 3);
        // The stored count is lower than the by-height records: as a corrupt store would be.
        s.count = 1;
        let e = s.rollback_to(0).expect_err("two records hold 2 nullifiers, the count says 1");
        assert!(matches!(e, NullifierError::CountUnderflow), "{e:?}");
        assert_eq!(s.tip_height(), Some(2));
        assert!(s.contains(&nf(2)).unwrap() && s.contains(&nf(3)).unwrap(), "no nullifier was removed");
        assert!(s.by_height.get(&height_key(1)).unwrap().is_some() && s.by_height.get(&height_key(2)).unwrap().is_some());
    }
}
