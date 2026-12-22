//! Story 3.7: **the wallet's own note tree.** A depth-[`DEPTH`] incremental Merkle tree over the chain's leaves, kept as a frontier plus ONE
//! membership path per held note, so a wallet can prove a note's place in the tree to the circuit without ever asking a node where it is (a
//! request naming the note about to be spent would tell the node which note that is: Story 16.9's rule holds, `tests/queries.rs`).
//!
//! # The convention (`circuits/plonk/README.md` section 3.3, `hash.rs`'s golden record, the node's `NoteTree`)
//!
//! `node(l, r) = Poseidon2(TAG "AGC/v1/node", l, r)`; an empty leaf is the field element 0 and `empty[k+1] = node(empty[k], empty[k])`; the leaf at index
//! `i` has siblings bottom level first, and an index bit of 1 at a level means the node is the RIGHT child there. The root is the node at level
//! [`DEPTH`]. Every hash goes through the wallet's own [`Hasher`] (the one `poseidon2/` crate the node calls too); this module carries no hash of its own.
//!
//! # What is kept, and how big it is
//!
//! * the **frontier**: for each level the pending left child (at most 40 x 32 B), which is all an append needs;
//! * one **path per tracked note** (a note the wallet holds): the siblings that are already COMPLETE subtrees, each with the height of the block that
//!   completed it. A sibling that is still partly empty is NOT stored: it is computed from the frontier when a path is asked for, so a path is always
//!   exact for the tree as it is now. At most 40 x (32 B + 8 B) a note;
//! * an **undo journal** per scanned block inside the reorg window (`store::REORG_WINDOW`): the frontier entries the block changed, and (Story 21.19)
//!   the paths the block's spends freed. A rollback replays it backwards, gives those paths back, drops the notes tracked above the fork and forgets the
//!   siblings completed above it; a rollback the journal cannot undo (deeper than the window) is the caller's cue to reset and rescan from genesis,
//!   never to guess.
//!
//! The tree is bounded by what the wallet holds, never by the chain: it never stores a leaf it does not track.
//!
//! # Cost
//!
//! An append hashes once per trailing 1-bit of the leaf's index, plus one for the leaf's own completion check: 2 Poseidon2 calls amortised over
//! many leaves, at most 40. A root costs 40 calls (one per level, from the frontier), a membership path at most 40 more (the partial siblings).
//! [`NoteTree::apply_block`] returns the number of its own calls so a test can record it.
use crate::hash::{tag, Field, HashError, Hasher};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::sync::OnceLock;

/// The note tree's depth (D-227): the same number as `send::TREE_DEPTH`, which is what a membership proof is held to.
pub const DEPTH: usize = crate::send::TREE_DEPTH;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum TreeError {
    #[error("{0}")]
    Hash(#[from] HashError),
    #[error("block {height} starts at leaf {got} but this tree holds {expected} leaves")]
    Gap { height: u64, expected: u64, got: u64 },
    #[error("the tree is full")]
    Full,
    #[error("leaf {0} is not in this tree")]
    NoSuchLeaf(u64),
    #[error("leaf {0} is not tracked: this tree keeps a path only for the notes the wallet holds")]
    NotTracked(u64),
    #[error("a path this tree should hold is missing at leaf {leaf}, level {level}: the tree is damaged")]
    Damaged { leaf: u64, level: usize },
}

/// A field element as hex in the saved state (the saved state is JSON: a byte array would be four times the size).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Hex(Field);

impl Serialize for Hex {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let mut out = String::with_capacity(64);
        for b in &self.0 {
            out.push_str(&format!("{b:02x}"));
        }
        s.serialize_str(&out)
    }
}

impl<'de> Deserialize<'de> for Hex {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Hex, D::Error> {
        let t = String::deserialize(d)?;
        if t.len() != 64 || !t.is_ascii() {
            return Err(serde::de::Error::custom("a tree field is not 64 hex characters"));
        }
        let mut f = [0u8; 32];
        for (i, o) in f.iter_mut().enumerate() {
            *o = u8::from_str_radix(&t[2 * i..2 * i + 2], 16).map_err(|_| serde::de::Error::custom("a tree field is not hex"))?;
        }
        Ok(Hex(f))
    }
}

/// A completed sibling and the height of the block whose append completed it (so a rollback can forget it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Sib {
    v: Hex,
    h: u64,
}

/// What one scanned block changed: the leaf count before it and the first-seen old value of every frontier level it touched.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Undo {
    count: u64,
    frontier: BTreeMap<u8, Option<Hex>>,
    /// Story 21.19: the paths a spend seen in this block freed ([`NoteTree::untrack_spent`]), as they were then, so a rollback of the block gives them back
    /// (the tree could not compute them again: it keeps no leaf it does not track). Absent from a block that freed none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    spent: BTreeMap<u64, Vec<Option<Sib>>>,
}

/// `empty[k]` for k in 0..=DEPTH. A function of the hash alone, computed once per process.
fn empty_nodes() -> &'static Vec<Field> {
    static EMPTY: OnceLock<Vec<Field>> = OnceLock::new();
    EMPTY.get_or_init(|| {
        let mut h = Hasher::new().expect("hasher");
        let mut z = vec![[0u8; 32]];
        for k in 0..DEPTH {
            let e = z[k];
            z.push(h.sponge(&[tag("AGC/v1/node"), e, e]).expect("the empty nodes are canonical field elements"));
        }
        z
    })
}

/// The empty tree's root: `empty[DEPTH]`.
pub fn empty_root() -> Field {
    empty_nodes()[DEPTH]
}

fn node(h: &mut Hasher, l: &Field, r: &Field) -> Result<Field, HashError> {
    h.sponge(&[tag("AGC/v1/node"), *l, *r])
}

/// The wallet's note tree. See the module doc.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "RawTree")]
pub struct NoteTree {
    /// The number of leaves appended: the index of the next one.
    count: u64,
    /// `frontier[l]` is the complete node at level `l` with index `(count >> l) - 1`, present exactly when bit `l` of `count` is 1.
    frontier: Vec<Option<Hex>>,
    /// leaf index -> the siblings completed so far (`None` where the sibling is still partly empty, or the node is a right child's left sibling not yet known).
    tracked: BTreeMap<u64, Vec<Option<Sib>>>,
    /// Per block height, inside the reorg window.
    undo: BTreeMap<u64, Undo>,
    /// The height at which this tree's root was last compared with a node's root and found equal (0: never).
    verified: u64,
    /// Story 21.2: the leaf at index 0 this tree was seeded with, the network's, which belongs to no block. `None`: this tree was seeded with none, or was saved
    /// before it was recorded ([`NoteTree::first_leaf`] then reads the journal).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    first_leaf: Option<Hex>,
}

/// Story 21.2: what a tree can show about its leaf at index 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirstLeaf {
    /// This is the leaf.
    Is(Field),
    /// The tree was built without one: its first block's first leaf sits at index 0.
    Absent,
    /// It cannot be told: nothing was recorded and the journal no longer reaches the genesis (the tree keeps no leaf it does not track).
    Unknown,
}

/// The saved shape, validated by [`NoteTree`]'s `TryFrom`: the frontier and every path are exactly [`DEPTH`] long and every journalled level is below it.
#[derive(Deserialize)]
struct RawTree {
    count: u64,
    frontier: Vec<Option<Hex>>,
    tracked: BTreeMap<u64, Vec<Option<Sib>>>,
    undo: BTreeMap<u64, Undo>,
    verified: u64,
    #[serde(default)]
    first_leaf: Option<Hex>,
}

impl TryFrom<RawTree> for NoteTree {
    type Error = String;
    fn try_from(r: RawTree) -> Result<NoteTree, String> {
        if r.frontier.len() != DEPTH {
            return Err(format!("a saved tree's frontier has {} levels, not {DEPTH}", r.frontier.len()));
        }
        if r.tracked.values().chain(r.undo.values().flat_map(|u| u.spent.values())).any(|s| s.len() != DEPTH) {
            return Err(format!("a saved tree holds a path that is not {DEPTH} siblings"));
        }
        if r.undo.values().any(|u| u.frontier.keys().any(|l| usize::from(*l) >= DEPTH)) {
            return Err("a saved tree's journal names a level past the tree's depth".into());
        }
        Ok(NoteTree { count: r.count, frontier: r.frontier, tracked: r.tracked, undo: r.undo, verified: r.verified, first_leaf: r.first_leaf })
    }
}

impl Default for NoteTree {
    fn default() -> Self {
        NoteTree::new()
    }
}

impl NoteTree {
    pub fn new() -> NoteTree {
        NoteTree { count: 0, frontier: vec![None; DEPTH], tracked: BTreeMap::new(), undo: BTreeMap::new(), verified: 0, first_leaf: None }
    }

    /// A tree that starts with the network's first leaf (Story 16.38): block 0 holds it, journalled at height 0, which a rollback to the genesis never
    /// undoes. The leaf is recorded (Story 21.2).
    pub fn seeded(h: &mut Hasher, leaf: &Field) -> Result<NoteTree, TreeError> {
        let mut t = NoteTree::new();
        t.apply_block(h, 0, 0, std::slice::from_ref(leaf), &[])?;
        t.first_leaf = Some(Hex(*leaf));
        Ok(t)
    }

    /// **Story 21.2: the leaf at index 0 of this tree, which has scanned to block `last`.** From the record; for a tree saved before the record, from the
    /// journal: a copy rolled back to the genesis holds that one leaf in its frontier, or no leaf at all. Computes no hash.
    pub fn first_leaf(&self, last: u64) -> FirstLeaf {
        if let Some(l) = self.first_leaf {
            return FirstLeaf::Is(l.0);
        }
        let mut genesis = self.clone();
        if !genesis.rollback_to(0, last) {
            return FirstLeaf::Unknown;
        }
        match (genesis.count, genesis.frontier[0]) {
            (0, _) => FirstLeaf::Absent,
            (1, Some(l)) => FirstLeaf::Is(l.0),
            _ => FirstLeaf::Unknown,
        }
    }

    /// Story 21.2: records a first leaf read from the journal, so it is still known once the journal no longer reaches the genesis.
    pub fn record_first_leaf(&mut self, leaf: &Field) {
        self.first_leaf = Some(Hex(*leaf));
    }

    /// How many leaves this tree has taken.
    pub fn leaf_count(&self) -> u64 {
        self.count
    }

    /// The leaf indices a path is kept for.
    pub fn tracked_leaves(&self) -> Vec<u64> {
        self.tracked.keys().copied().collect()
    }

    /// The height at which the root was last found equal to a node's (0: never).
    pub fn verified_height(&self) -> u64 {
        self.verified
    }

    pub fn set_verified_height(&mut self, height: u64) {
        self.verified = height;
    }

    /// The journalled heights, lowest first (the store prunes them with its block hashes).
    pub fn undo_heights(&self) -> Vec<u64> {
        self.undo.keys().copied().collect()
    }

    /// Whether [`NoteTree::rollback_to`] can take the tree from block `last` down to block `fork`: every block above the fork has its journal.
    pub fn can_roll_back(&self, fork: u64, last: u64) -> bool {
        (fork + 1..=last).all(|h| self.undo.contains_key(&h))
    }

    /// Forgets the journals of blocks at or below `height` (outside the reorg window).
    pub fn prune_undo_through(&mut self, height: u64) {
        self.undo = self.undo.split_off(&(height + 1));
    }

    /// Appends the leaves of block `height`, which starts at leaf `first_index`, and keeps a path for every leaf index in `track` (indices inside the
    /// block). Returns the number of Poseidon2 calls made. On an error the tree may be half-changed: the caller (the store) works on a copy.
    pub fn apply_block(&mut self, h: &mut Hasher, height: u64, first_index: u64, leaves: &[Field], track: &[u64]) -> Result<usize, TreeError> {
        if first_index != self.count {
            return Err(TreeError::Gap { height, expected: self.count, got: first_index });
        }
        let mut undo = Undo { count: self.count, frontier: BTreeMap::new(), spent: BTreeMap::new() };
        let mut calls = 0usize;
        for (i, leaf) in leaves.iter().enumerate() {
            let index = first_index + i as u64;
            calls += self.append(h, height, index, leaf, track.contains(&index), &mut undo)?;
        }
        self.undo.insert(height, undo);
        Ok(calls)
    }

    fn append(&mut self, h: &mut Hasher, height: u64, index: u64, leaf: &Field, track: bool, undo: &mut Undo) -> Result<usize, TreeError> {
        if index >> DEPTH != 0 {
            return Err(TreeError::Full);
        }
        if track {
            // Left siblings are already complete: they sit in the frontier now.
            let mut sibs: Vec<Option<Sib>> = vec![None; DEPTH];
            for (l, s) in sibs.iter_mut().enumerate() {
                if (index >> l) & 1 == 1 {
                    let left = self.frontier[l].ok_or(TreeError::Damaged { leaf: index, level: l })?;
                    *s = Some(Sib { v: left, h: height });
                }
            }
            self.tracked.insert(index, sibs);
        }
        let mut calls = 0;
        let mut cur = *leaf;
        let mut l = 0usize;
        loop {
            // The node at level `l`, index `index >> l`, is complete with value `cur`: a tracked leaf whose right sibling it is takes it.
            self.complete(l, index >> l, &cur, height);
            if l == DEPTH || (index >> l) & 1 == 0 {
                if l < DEPTH {
                    undo.frontier.entry(l as u8).or_insert(self.frontier[l]);
                    self.frontier[l] = Some(Hex(cur));
                }
                break;
            }
            let left = self.frontier[l].ok_or(TreeError::Damaged { leaf: index, level: l })?;
            undo.frontier.entry(l as u8).or_insert(self.frontier[l]);
            self.frontier[l] = None;
            cur = node(h, &left.0, &cur)?;
            calls += 1;
            l += 1;
        }
        self.count = index + 1;
        Ok(calls)
    }

    /// The node `(level, j)` has just completed with value `v`. If `j` is odd it is the right sibling of the (even) node `j - 1`, which is the ancestor at
    /// `level` of every leaf in `[(j - 1) << level, j << level)`: each tracked one of those learns it.
    fn complete(&mut self, level: usize, j: u64, v: &Field, height: u64) {
        if level >= DEPTH || j & 1 == 0 {
            return;
        }
        let lo = (j - 1) << level;
        let hi = j << level;
        for (_, sibs) in self.tracked.range_mut(lo..hi) {
            if sibs[level].is_none() {
                sibs[level] = Some(Sib { v: Hex(*v), h: height });
            }
        }
    }

    /// `partial[l]`: the value of the node at level `l` with index `count >> l` (the one still being filled, or empty). `partial[0]` is an empty leaf.
    fn partials(&self, h: &mut Hasher) -> Result<Vec<Field>, HashError> {
        let empty = empty_nodes();
        let mut p = Vec::with_capacity(DEPTH + 1);
        p.push(empty[0]);
        for l in 0..DEPTH {
            let up = match self.frontier[l] {
                Some(left) => node(h, &left.0, &p[l])?,
                None => node(h, &p[l], &empty[l])?,
            };
            p.push(up);
        }
        Ok(p)
    }

    /// The tree's root.
    pub fn root(&self, h: &mut Hasher) -> Result<Field, HashError> {
        Ok(self.partials(h)?[DEPTH])
    }

    /// The membership path of tracked leaf `index` against the tree AS IT IS NOW: `DEPTH` siblings, bottom level first, and the root they lead to.
    pub fn path(&self, h: &mut Hasher, index: u64) -> Result<(Field, Vec<Field>), TreeError> {
        if index >= self.count {
            return Err(TreeError::NoSuchLeaf(index));
        }
        let sibs = self.tracked.get(&index).ok_or(TreeError::NotTracked(index))?;
        let partial = self.partials(h)?;
        let empty = empty_nodes();
        let mut path = Vec::with_capacity(DEPTH);
        for l in 0..DEPTH {
            if let Some(s) = sibs[l] {
                path.push(s.v.0);
                continue;
            }
            // Not completed: the node is the one still filling (index `count >> l`) or lies wholly beyond the leaves.
            let sibling = (index >> l) ^ 1;
            let filling = self.count >> l;
            path.push(match sibling.cmp(&filling) {
                std::cmp::Ordering::Equal => partial[l],
                std::cmp::Ordering::Greater => empty[l],
                // A smaller index is complete, and a complete sibling is always stored.
                std::cmp::Ordering::Less => return Err(TreeError::Damaged { leaf: index, level: l }),
            });
        }
        Ok((partial[DEPTH], path))
    }

    /// A reorg: takes the tree from block `last` down to block `fork`. Returns `false`, changing nothing, when a block above the fork has no journal
    /// (deeper than the window): the caller resets and rescans.
    pub fn rollback_to(&mut self, fork: u64, last: u64) -> bool {
        if !self.can_roll_back(fork, last) {
            return false;
        }
        for height in (fork + 1..=last).rev() {
            let u = self.undo.remove(&height).expect("checked above");
            for (l, old) in u.frontier {
                self.frontier[l as usize] = old;
            }
            // Story 21.19: the spend that freed these paths is gone with its block. Those of leaves appended above the fork, and the siblings completed above
            // it, are dropped below like any other's.
            self.tracked.extend(u.spent);
            self.count = u.count;
        }
        let count = self.count;
        self.tracked.retain(|i, _| *i < count);
        for sibs in self.tracked.values_mut() {
            for s in sibs.iter_mut() {
                if s.is_some_and(|s| s.h > fork) {
                    *s = None;
                }
            }
        }
        self.verified = self.verified.min(fork);
        true
    }

    /// Story 18.4: a copy of this tree without its undo journal (what the store keeps as "the tree as a node last agreed with it").
    pub fn checkpoint(&self) -> NoteTree {
        NoteTree { undo: BTreeMap::new(), ..self.clone() }
    }

    /// Stops keeping a path for `index` (a spent note's).
    pub fn untrack(&mut self, index: u64) -> bool {
        self.tracked.remove(&index).is_some()
    }

    /// **Story 21.19: [`NoteTree::untrack`] for a spend block `height` showed**, called after that block's leaves were applied: the path is kept in the
    /// block's journal, so [`NoteTree::rollback_to`] below it gives the path back, exact for the tree as it was after the fork. Where the journal no longer
    /// has the block, the path is only dropped.
    pub fn untrack_spent(&mut self, height: u64, index: u64) -> bool {
        let Some(path) = self.tracked.remove(&index) else { return false };
        if let Some(u) = self.undo.get_mut(&height) {
            u.spent.insert(index, path);
        }
        true
    }

    /// The size of this tree as it is saved, in bytes (the JSON the store writes).
    pub fn saved_size(&self) -> usize {
        serde_json::to_vec(self).map_or(0, |v| v.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hash::from_u64;

    /// The hand fold the golden record of `hash.rs` uses: every level of the tree of `leaves`, padded with the empty nodes.
    fn levels_of(h: &mut Hasher, leaves: &[Field]) -> Vec<Vec<Field>> {
        let empty = empty_nodes();
        let mut levels: Vec<Vec<Field>> = vec![leaves.to_vec()];
        for l in 0..DEPTH {
            let below = &levels[l];
            let mut up = Vec::new();
            for pair in 0..below.len().div_ceil(2) {
                let left = below[2 * pair];
                let right = below.get(2 * pair + 1).copied().unwrap_or(empty[l]);
                up.push(node(h, &left, &right).unwrap());
            }
            levels.push(up);
        }
        levels
    }

    fn hand_path(levels: &[Vec<Field>], index: usize) -> Vec<Field> {
        let empty = empty_nodes();
        (0..DEPTH).map(|l| levels[l].get((index >> l) ^ 1).copied().unwrap_or(empty[l])).collect()
    }

    fn leaves(n: usize) -> Vec<Field> {
        let mut h = Hasher::new().unwrap();
        (0..n).map(|i| h.sponge(&[from_u64(i as u64 + 1), from_u64(77)]).unwrap()).collect()
    }

    /// ⭐ **Acceptance (T2): 64 leaves, one block per leaf, EVERY leaf tracked: after every append, every path folds to the root, the root and every
    /// path equal the hand fold, and the empty tree's root is `empty[40]`.**
    #[test]
    fn every_path_folds_to_the_root_after_every_append_and_equals_the_hand_fold() {
        let mut h = Hasher::new().unwrap();
        let mut t = NoteTree::new();
        assert_eq!(t.root(&mut h).unwrap(), empty_root());
        let all = leaves(64);
        for i in 0..64usize {
            t.apply_block(&mut h, i as u64 + 1, i as u64, &all[i..=i], &[i as u64]).unwrap();
            let levels = levels_of(&mut h, &all[..=i]);
            let root = t.root(&mut h).unwrap();
            assert_eq!(root, levels[DEPTH][0], "root after leaf {i}");
            for j in 0..=i {
                let (r, path) = t.path(&mut h, j as u64).unwrap();
                assert_eq!(r, root);
                assert_eq!(path, hand_path(&levels, j), "path of leaf {j} after leaf {i}");
                let m = crate::send::Membership { root, index: j as u64, path };
                assert_eq!(crate::send::root_through(&mut h, &all[j], &m).unwrap(), root, "leaf {j} folds to the root after leaf {i}");
            }
        }
    }

    /// Blocks of several leaves and a sparse set of tracked notes give the same tree as one leaf at a time.
    #[test]
    fn blocks_of_many_leaves_and_a_sparse_track_agree_with_the_hand_fold() {
        let mut h = Hasher::new().unwrap();
        let all = leaves(150);
        let mut t = NoteTree::new();
        let mut at = 0usize;
        for (b, size) in [1usize, 0, 3, 7, 1, 20, 2, 64, 33, 19].iter().enumerate() {
            let track: Vec<u64> = (at..at + size).filter(|i| i % 5 == 2).map(|i| i as u64).collect();
            t.apply_block(&mut h, b as u64 + 1, at as u64, &all[at..at + size], &track).unwrap();
            at += size;
            let levels = levels_of(&mut h, &all[..at]);
            assert_eq!(t.root(&mut h).unwrap(), levels[DEPTH][0]);
            for j in t.tracked_leaves() {
                assert_eq!(t.path(&mut h, j).unwrap().1, hand_path(&levels, j as usize), "leaf {j} at {at} leaves");
            }
        }
        assert_eq!(at, 150);
        assert!(matches!(t.path(&mut h, 3), Err(TreeError::NotTracked(3))), "an untracked leaf has no path");
        assert!(matches!(t.path(&mut h, 150), Err(TreeError::NoSuchLeaf(150))));
        assert!(matches!(t.apply_block(&mut h, 99, 9, &all[..1], &[]), Err(TreeError::Gap { .. })), "a block must start where the tree ends");
    }

    /// ⭐ **Acceptance (T2): a rollback leaves the tree exactly as it was after the fork block**, byte for byte (the saved JSON), and the rescan of other
    /// leaves from there gives the new chain's root.
    #[test]
    fn a_rollback_leaves_the_tree_exactly_as_it_was_after_the_fork_block() {
        let mut h = Hasher::new().unwrap();
        let all = leaves(100);
        let sizes = [5usize, 1, 9, 30, 2, 3, 20, 1, 4, 25];
        let mut t = NoteTree::new();
        let mut snaps = vec![serde_json::to_vec(&t).unwrap()];
        let mut at = 0usize;
        for (b, size) in sizes.iter().enumerate() {
            let track: Vec<u64> = (at..at + size).filter(|i| i % 3 == 0).map(|i| i as u64).collect();
            t.apply_block(&mut h, b as u64 + 1, at as u64, &all[at..at + size], &track).unwrap();
            at += size;
            snaps.push(serde_json::to_vec(&t).unwrap());
        }
        for fork in [9u64, 6, 3, 0] {
            let mut r = t.clone();
            assert!(r.rollback_to(fork, 10));
            // `verified` is part of the state and is capped at the fork; here it was never set.
            assert_eq!(serde_json::to_vec(&r).unwrap(), snaps[fork as usize], "rolled back to block {fork}");
        }
        // A different continuation from block 6: a different tree, whose paths are the hand fold's.
        let mut r = t.clone();
        assert!(r.rollback_to(6, 10));
        let have: usize = sizes[..6].iter().sum();
        let other: Vec<Field> = (0..40).map(|i| from_u64(9_000 + i)).collect();
        r.apply_block(&mut h, 7, have as u64, &other, &[have as u64 + 4]).unwrap();
        let mut full = all[..have].to_vec();
        full.extend(&other);
        let levels = levels_of(&mut h, &full);
        assert_eq!(r.root(&mut h).unwrap(), levels[DEPTH][0]);
        assert_eq!(r.path(&mut h, have as u64 + 4).unwrap().1, hand_path(&levels, have + 4));
        for j in r.tracked_leaves() {
            assert_eq!(r.path(&mut h, j).unwrap().1, hand_path(&levels, j as usize), "an older note's path after the other branch");
        }
    }

    /// A rollback that needs a journal the window has dropped is refused and changes nothing.
    #[test]
    fn a_rollback_deeper_than_the_journal_is_refused_and_changes_nothing() {
        let mut h = Hasher::new().unwrap();
        let all = leaves(10);
        let mut t = NoteTree::new();
        for i in 0..10usize {
            t.apply_block(&mut h, i as u64 + 1, i as u64, &all[i..=i], &[i as u64]).unwrap();
        }
        t.prune_undo_through(4);
        let before = t.clone();
        assert!(!t.rollback_to(2, 10), "blocks 3 and 4 have no journal");
        assert_eq!(t, before);
        assert!(t.rollback_to(4, 10));
        assert_eq!(t.leaf_count(), 4);
    }

    /// The saved form round-trips (hex, not byte arrays) and its size is bounded by what is held: 64 tracked leaves.
    #[test]
    fn the_saved_form_round_trips_and_its_size_is_bounded_by_what_is_held() {
        let mut h = Hasher::new().unwrap();
        let all = leaves(64);
        let mut t = NoteTree::new();
        t.apply_block(&mut h, 1, 0, &all, &[3, 17, 40]).unwrap();
        let bytes = serde_json::to_vec(&t).unwrap();
        let back: NoteTree = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(back, t);
        assert_eq!(t.saved_size(), bytes.len());
        // 3 held notes, one journal: a few KB, nothing like the 64 leaves times 40 levels of a full tree.
        assert!(bytes.len() < 12_000, "{} B", bytes.len());
        assert!(serde_json::from_str::<NoteTree>(&String::from_utf8(bytes).unwrap().replacen("\"v\":\"", "\"v\":\"zz", 1)).is_err(), "a malformed field is refused");
    }

    /// Story 21.2 (DW-1059, DW-1213): a tree saved before the first leaf was recorded still shows it while its journal reaches the genesis; a tree built without
    /// one shows that; and once the journal is pruned only the record can.
    #[test]
    fn story_21_2_the_first_leaf_is_read_from_the_record_or_the_journal_or_is_unknown() {
        let mut h = Hasher::new().unwrap();
        let all = leaves(12);
        let first = from_u64(0xF1A5);
        let mut seeded = NoteTree::seeded(&mut h, &first).unwrap();
        let mut bare = NoteTree::new();
        for i in 0..10usize {
            seeded.apply_block(&mut h, i as u64 + 1, i as u64 + 1, &all[i..=i], &[]).unwrap();
            bare.apply_block(&mut h, i as u64 + 1, i as u64, &all[i..=i], &[]).unwrap();
        }
        assert_eq!(seeded.first_leaf(10), FirstLeaf::Is(first));
        assert_eq!(bare.first_leaf(10), FirstLeaf::Absent);
        // A tree saved before the record existed: the JSON has no `first_leaf`.
        let mut json = serde_json::to_value(&seeded).unwrap();
        assert!(json.as_object_mut().unwrap().remove("first_leaf").is_some());
        let mut old: NoteTree = serde_json::from_value(json).unwrap();
        let before = old.clone();
        assert_eq!(old.first_leaf(10), FirstLeaf::Is(first), "read from the journal");
        assert_eq!(old, before, "and reading it changes nothing");
        old.prune_undo_through(3);
        assert_eq!(old.first_leaf(10), FirstLeaf::Unknown);
        assert_eq!(old.checkpoint().first_leaf(10), FirstLeaf::Unknown);
        // The record survives the pruning and the checkpoint.
        seeded.prune_undo_through(3);
        assert_eq!(seeded.checkpoint().first_leaf(10), FirstLeaf::Is(first));
        old.record_first_leaf(&first);
        assert_eq!(old.first_leaf(10), FirstLeaf::Is(first));
    }

    /// A saved tree whose frontier, a path or a journal level does not fit the depth is refused when it is read (the store reads it as no tree).
    #[test]
    fn a_saved_tree_of_the_wrong_shape_is_refused() {
        let mut h = Hasher::new().unwrap();
        let all = leaves(8);
        let mut t = NoteTree::new();
        t.apply_block(&mut h, 1, 0, &all, &[2]).unwrap();
        let good = serde_json::to_value(&t).unwrap();
        assert!(serde_json::from_value::<NoteTree>(good.clone()).is_ok());
        let mut short_frontier = good.clone();
        short_frontier["frontier"].as_array_mut().unwrap().pop();
        assert!(serde_json::from_value::<NoteTree>(short_frontier).is_err());
        let mut short_path = good.clone();
        short_path["tracked"]["2"].as_array_mut().unwrap().pop();
        assert!(serde_json::from_value::<NoteTree>(short_path).is_err());
        let mut deep_level = good;
        deep_level["undo"]["1"]["frontier"]["200"] = serde_json::Value::Null;
        assert!(serde_json::from_value::<NoteTree>(deep_level).is_err());
    }

    /// Evidence for the Spec Change Log (not a gate): Poseidon2 calls an append costs, for blocks of N leaves from a tree of 10,000, with `held` notes tracked.
    #[test]
    fn append_cost_is_two_calls_a_leaf_and_does_not_grow_with_held_notes() {
        let mut h = Hasher::new().unwrap();
        let all = leaves(10_000 + 64);
        let mut t = NoteTree::new();
        let track: Vec<u64> = (0..10_000u64).filter(|i| i % 100 == 0).collect();
        let calls = t.apply_block(&mut h, 1, 0, &all[..10_000], &track).unwrap();
        assert!(calls < 2 * 10_000, "{calls} calls for 10,000 leaves");
        let block = t.apply_block(&mut h, 2, 10_000, &all[10_000..], &[]).unwrap();
        println!("TREE: 10,000 leaves with 100 tracked: {calls} Poseidon2 calls; a block of 64 more: {block} calls; a root: 40; a path: at most 40 more");
        println!("TREE: saved size with 100 tracked notes and 2 journals: {} B", t.saved_size());
        assert!(block <= 2 * 64 + DEPTH);
    }
}
