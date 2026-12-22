//! Story 17.26 (D-828, D-837 item 1, D-904) `[CANDIDATE]`: **the frozen `k` table as a Merkle tree**, so that a circuit can look up
//! `k(age)` while the age stays private. Nothing on a running path uses it yet (the cutover is Story 24.7a); nothing here clears I-9.
//!
//! The convention (`circuits/plonk/REGISTRY.md` section 8):
//!
//! - depth [`K_TREE_DEPTH`] = 13, so 8,192 leaves; leaf `i` is `H(TAG_K_LEAF, i, k)`, `k` the table's entry `i`, and **zero past the
//!   table's end** (the frozen table's own last entry is zero, so this agrees with the clamp of [`KTable::k`]);
//! - a node is `H(TAG_K_NODE, left, right)`;
//! - bit `i` of the age (least significant first) is 1 when the node on the way up is the RIGHT child at level `i`; `path[i]` is the
//!   sibling at level `i`, bottom first.
//!
//! The hash is a closure (D-60: no runtime dependency), the pattern of [`crate::award_commitment`]. The table is read, never made here.

use crate::{epoch_field, tag_field, KTable};

/// The depth of the `k` tree. A note older than `2^13 - 1` = 8,191 epochs has no leaf and cannot be proven.
pub const K_TREE_DEPTH: usize = 13;

/// The domain tag of the `k` tree's leaves (H-1). ⛔ The one Rust copy (NFR4); the circuit's literal is `payment/klookup_hash.go`.
pub const TAG_K_LEAF: &[u8] = b"AGC/v1/k-leaf";
/// The domain tag of the `k` tree's nodes (H-1).
pub const TAG_K_NODE: &[u8] = b"AGC/v1/k-node";

/// A `k` as the field element a leaf absorbs: big-endian, zero-extended to 32 bytes.
pub fn k_field(k: u128) -> [u8; 32] {
    let mut f = [0u8; 32];
    f[16..].copy_from_slice(&k.to_be_bytes());
    f
}

/// `H(TAG_K_LEAF, age, k)`.
pub fn k_leaf<E>(mut sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>, age: u32, k: u128) -> Result<[u8; 32], E> {
    sponge(&[tag_field(TAG_K_LEAF), epoch_field(age), k_field(k)])
}

/// `H(TAG_K_NODE, left, right)`.
pub fn k_node<E>(
    mut sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>,
    left: &[u8; 32],
    right: &[u8; 32],
) -> Result<[u8; 32], E> {
    sponge(&[tag_field(TAG_K_NODE), *left, *right])
}

/// The whole tree of one table, every level kept: `levels[0]` are the `2^DEPTH` leaves and `levels[DEPTH]` is the root alone.
/// The consensus tree is [`FrozenKTree`]; other depths exist for tests.
pub struct KTree<const DEPTH: usize> {
    levels: Vec<Vec<[u8; 32]>>,
}

/// The tree a circuit's root constant commits to: depth 13 over the frozen table.
pub type FrozenKTree = KTree<K_TREE_DEPTH>;

impl<const DEPTH: usize> KTree<DEPTH> {
    /// The number of leaves.
    pub const LEAVES: usize = 1 << DEPTH;

    /// Build the tree over `table`. Panics on a table with more entries than the tree has leaves: the frozen table (7,910 entries)
    /// fits depth 13, so that is a defect in a constant, never a runtime input.
    pub fn build<E>(table: &KTable, mut sponge: impl FnMut(&[[u8; 32]]) -> Result<[u8; 32], E>) -> Result<Self, E> {
        assert!(table.len() <= Self::LEAVES, "the k table has more entries than the tree has leaves");
        let mut leaves = Vec::with_capacity(Self::LEAVES);
        for age in 0..Self::LEAVES {
            let age = age as u32;
            let k = if (age as usize) < table.len() { table.k(age) } else { 0 };
            leaves.push(k_leaf(&mut sponge, age, k)?);
        }
        let mut levels = vec![leaves];
        for level in 0..DEPTH {
            let mut above = Vec::with_capacity(levels[level].len() / 2);
            for pair in levels[level].chunks_exact(2) {
                above.push(k_node(&mut sponge, &pair[0], &pair[1])?);
            }
            levels.push(above);
        }
        Ok(Self { levels })
    }

    /// The root.
    pub fn root(&self) -> [u8; 32] {
        self.levels[DEPTH][0]
    }

    /// The siblings on the way from the leaf of `age` to the root, bottom first. `None` for an age with no leaf.
    pub fn path(&self, age: u32) -> Option<[[u8; 32]; DEPTH]> {
        if age as usize >= Self::LEAVES {
            return None;
        }
        let mut path = [[0u8; 32]; DEPTH];
        for (level, sibling) in path.iter_mut().enumerate() {
            *sibling = self.levels[level][((age >> level) ^ 1) as usize];
        }
        Some(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};
    use std::convert::Infallible;

    fn id(n: u8) -> [u8; 32] {
        let mut f = [0u8; 32];
        f[31] = n;
        f
    }

    /// A toy table of three entries in a tree of four leaves, with a symbolic hash that answers "the n-th call", so the whole tree is
    /// written out by hand: which preimages are hashed, in which order, and which of them is the root.
    #[test]
    fn story_17_26_the_tree_over_a_toy_table_has_the_hand_computed_root() {
        let bytes: Vec<u8> = [100u128, 90, 70].iter().flat_map(|k| k.to_le_bytes()).collect();
        let table = KTable::from_le_bytes(&bytes).unwrap();
        let mut calls: Vec<Vec<[u8; 32]>> = Vec::new();
        let tree = KTree::<2>::build(&table, |inputs| {
            calls.push(inputs.to_vec());
            Ok::<_, Infallible>(id(calls.len() as u8))
        })
        .unwrap();

        let (leaf, node) = (tag_field(b"AGC/v1/k-leaf"), tag_field(b"AGC/v1/k-node"));
        let n = |x: u8| id(x); // an age or a k below 256 is the same 32 bytes as an id
        assert_eq!(
            calls,
            vec![
                vec![leaf, n(0), n(100)],
                vec![leaf, n(1), n(90)],
                vec![leaf, n(2), n(70)],
                vec![leaf, n(3), n(0)], // past the table's end: zero, NOT the last entry again
                vec![node, id(1), id(2)],
                vec![node, id(3), id(4)],
                vec![node, id(5), id(6)],
            ]
        );
        assert_eq!(tree.root(), id(7));
        assert_eq!(tree.path(0), Some([id(2), id(6)]));
        assert_eq!(tree.path(1), Some([id(1), id(6)]));
        assert_eq!(tree.path(2), Some([id(4), id(5)]));
        assert_eq!(tree.path(3), Some([id(3), id(5)]));
        assert_eq!(tree.path(4), None);
        // a hash that fails is reported, not swallowed
        assert_eq!(KTree::<2>::build(&table, |_| Err("no hash")).err(), Some("no hash"));
        // k = 2^64 (the table's first entry) is held whole
        assert_eq!(k_field(crate::SCALE)[23], 1);
        assert_eq!(k_field(crate::SCALE).iter().filter(|&&b| b != 0).count(), 1);
    }

    fn sha(inputs: &[[u8; 32]]) -> Result<[u8; 32], Infallible> {
        let mut h = Sha256::new();
        inputs.iter().for_each(|x| h.update(x));
        Ok(h.finalize().into())
    }

    /// Every one of the 8,192 ages: its leaf, walked up its path by the bits of the age, is the root. The leaf's `k` is taken from
    /// [`KTable::k`], clamp included, so the tree and the clamp agree at every age. The structure does not depend on the hash.
    #[test]
    fn story_17_26_every_path_of_the_tree_reaches_the_root() {
        let table = KTable::frozen();
        assert_eq!(table.len(), 7_910);
        let tree = FrozenKTree::build(&table, sha).unwrap();
        assert_eq!(FrozenKTree::LEAVES, 8_192);
        for age in 0..8_192u32 {
            let path = tree.path(age).unwrap();
            assert_eq!(path.len(), 13);
            let mut cur = k_leaf(sha, age, table.k(age)).unwrap();
            for (level, sibling) in path.iter().enumerate() {
                cur = if (age >> level) & 1 == 1 { k_node(sha, sibling, &cur) } else { k_node(sha, &cur, sibling) }.unwrap();
            }
            assert_eq!(cur, tree.root(), "age {age}");
        }
        assert_eq!(tree.path(8_192), None);
        assert_eq!(tree.path(u32::MAX), None);
    }
}
