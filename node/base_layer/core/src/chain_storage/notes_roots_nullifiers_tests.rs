// Copyright 2026. The AggoraCoin Project
//
// Story 2.5: the note tree, the root-history window and the nullifier set driven together, the way a real
// block-processing loop would: `begin_block` on all three, apply each transaction (check the root window,
// insert the nullifier, append the outputs), `commit_block` on all three (pushing the tree's new root into the
// window). This file is the story's I/O & Edge-Case Matrix, one test per row, plus the four extra tests the
// Tasks & Acceptance section asks for by name: the cross-implementation root check, concurrency, deep reorg,
// and (in `notes.rs`) capacity.
//
// `cargo test --release -p tari_core chain_storage -- --test-threads=1` runs this file; `root_matches_circuit`
// and `reorg_nullifier_rollback` are the two names the spec's Verification block filters on directly
// (`reorg_nullifier_rollback` lives in `nullifiers.rs`, since it needs nothing this file adds).
use crate::chain_storage::{
    notes::{NoteTree, NoteTreeStorage, root_through},
    nullifiers::NullifierSet,
    poseidon2::{Poseidon2, from_u64},
    roots::RootWindow,
};

/// One (very small) block-processing rig: the three components a node would keep, begun/committed together
/// per block. Real block processing (Story 2.6) also runs proof verification and fee/city checks; this rig
/// only exercises the storage-layer rules this story owns.
struct Rig {
    hasher: Poseidon2,
    tree: NoteTree,
    roots: RootWindow,
    nullifiers: NullifierSet,
    height: u64,
}

impl Rig {
    fn new(depth: u32) -> Self {
        let mut hasher = Poseidon2::new().expect("the hasher");
        let tree = NoteTree::new(NoteTreeStorage::in_memory(), depth, &mut hasher).expect("new tree");
        Rig {
            hasher,
            tree,
            roots: RootWindow::in_memory(),
            nullifiers: NullifierSet::in_memory(),
            height: 0,
        }
    }

    fn current_root(&self) -> [u8; 32] {
        self.tree.root().unwrap()
    }

    fn begin_block(&mut self) {
        self.height += 1;
        self.tree.begin_block(self.height).unwrap();
        self.nullifiers.begin_block(self.height).unwrap();
    }

    /// Applies one transaction: `anchor` must be in the current root window, `nullifier` must not have been
    /// spent before (whatever root it cites — the API takes no root), and each output is appended to the
    /// tree. Returns `Err` on any rule violation, which is exactly what the matrix's "Error Handling" column
    /// expects the caller to observe as a rejection.
    fn apply_tx(
        &mut self,
        anchor: [u8; 32],
        nullifier: [u8; 32],
        outputs: &[([u8; 32], crate::chain_storage::notes::TagField)],
    ) -> Result<(), String> {
        if !self.roots.contains(&anchor).unwrap() {
            return Err("stale root".into());
        }
        self.nullifiers.insert_if_absent(nullifier).map_err(|e| e.to_string())?;
        for (commitment, output_tag) in outputs {
            self.tree
                .append_output(&mut self.hasher, *commitment, *output_tag)
                .unwrap();
        }
        Ok(())
    }

    fn commit_block(&mut self) {
        let root = self.tree.commit_block().unwrap();
        self.nullifiers.commit_block().unwrap();
        self.roots.push(self.height, root).unwrap();
    }

    fn rollback_to(&mut self, target_height: u64) {
        self.tree.rollback_to(target_height).unwrap();
        self.roots.rollback_to(target_height).unwrap();
        self.nullifiers.rollback_to(target_height).unwrap();
        self.height = target_height;
    }
}

fn tag(b: u8) -> [u8; crate::chain_storage::notes::TAG_FIELD_LEN] {
    let mut t = [0u8; crate::chain_storage::notes::TAG_FIELD_LEN];
    t[0] = b;
    t
}

fn hex(f: &[u8; 32]) -> String {
    let mut s = String::from("0x");
    for b in f {
        s.push_str(&format!("{b:02x}"));
    }
    s
}

/// Matrix row: "Two payments, same root" — both valid, different notes, both accepted in one block.
#[test]
fn matrix_two_payments_same_root_both_land_in_one_block() {
    let mut r = Rig::new(8);
    r.begin_block();
    r.commit_block(); // seeds the window with an initial root

    let anchor = r.current_root();
    r.begin_block();
    r.apply_tx(anchor, from_u64(1), &[(from_u64(101), tag(1))])
        .expect("tx1 accepted");
    r.apply_tx(anchor, from_u64(2), &[(from_u64(102), tag(2))])
        .expect("tx2 accepted, same anchor, different notes");
    r.commit_block();
    assert_eq!(r.tree.next_index(), 2);
}

/// Matrix row: "Double spend" — same nullifier, different root — second rejected.
#[test]
fn matrix_double_spend_with_a_different_root_is_still_rejected() {
    let mut r = Rig::new(8);
    r.begin_block();
    r.commit_block();
    let anchor1 = r.current_root();

    r.begin_block();
    r.apply_tx(anchor1, from_u64(7), &[(from_u64(1), tag(0))])
        .expect("first spend of nf(7) accepted");
    r.commit_block();

    let anchor2 = r.current_root(); // a different, later root
    r.begin_block();
    let err = r.apply_tx(anchor2, from_u64(7), &[(from_u64(2), tag(0))]).unwrap_err();
    assert_eq!(err, "nullifier already spent (double spend)");
}

/// Matrix row: "Old root" — a root older than the window — rejected.
#[test]
fn matrix_a_root_older_than_the_window_is_rejected() {
    let mut r = Rig::new(8);
    r.begin_block();
    r.commit_block();
    let stale_root = r.current_root();

    // Push enough blocks — each changing the root, by appending an output — that height 1's root falls
    // outside the root window (`ROOT_WINDOW_LEN`: 100 blocks at 120 s, 200 at Story 1.25's 60 s; 50 blocks more than it here). A block that never
    // changes the root would make "stale" meaningless: the same root would still be current a thousand blocks later.
    for i in 0..(crate::chain_storage::roots::ROOT_WINDOW_LEN + 50) {
        let anchor = r.current_root();
        r.begin_block();
        r.apply_tx(anchor, from_u64(1000 + i), &[(from_u64(2000 + i), tag(0))])
            .unwrap();
        r.commit_block();
    }

    r.begin_block();
    let err = r.apply_tx(stale_root, from_u64(99), &[]).unwrap_err();
    assert_eq!(err, "stale root");
}

/// Matrix row: "Reorg" — a 3-block reorg — tree, roots and nullifiers match the new branch.
#[test]
fn matrix_a_3_block_reorg_matches_the_new_branch() {
    let mut r = Rig::new(8);
    r.begin_block();
    r.commit_block();
    let root_at_1 = r.current_root();

    r.begin_block();
    r.apply_tx(root_at_1, from_u64(1), &[(from_u64(11), tag(0))]).unwrap();
    r.commit_block();
    let old_branch_nf = from_u64(1);

    r.begin_block();
    r.commit_block();
    r.begin_block();
    r.commit_block();
    assert_eq!(r.height, 4);
    assert!(r.nullifiers.contains(&old_branch_nf).unwrap());

    // Reorg: roll back the 3 blocks after height 1, then build a different branch.
    r.rollback_to(1);
    assert!(
        !r.nullifiers.contains(&old_branch_nf).unwrap(),
        "freed: it was spent only on the abandoned branch"
    );
    assert_eq!(r.tree.next_index(), 0);
    assert_eq!(r.current_root(), root_at_1);

    r.begin_block();
    r.apply_tx(root_at_1, from_u64(2), &[(from_u64(22), tag(0))])
        .expect("the new branch's own tx");
    r.commit_block();
    assert_eq!(r.height, 2);
    assert!(r.nullifiers.contains(&from_u64(2)).unwrap());
}

/// Concurrency test (Tasks & Acceptance): two payments proved against the same root in the same block both
/// land — the same scenario as the matrix row above, restated with the transactions built independently
/// (as two different wallets would, each unaware of the other) against a root neither of them advanced.
#[test]
fn concurrency_two_independently_built_payments_against_the_same_root_both_land() {
    let mut r = Rig::new(8);
    r.begin_block();
    r.commit_block();
    let shared_anchor = r.current_root();

    r.begin_block();
    // Neither transaction's construction depends on the other's presence in this block.
    r.apply_tx(shared_anchor, from_u64(101), &[(from_u64(1001), tag(9))])
        .expect("independently built tx A");
    r.apply_tx(shared_anchor, from_u64(102), &[(from_u64(1002), tag(9))])
        .expect("independently built tx B, same anchor");
    r.commit_block();
    assert!(r.nullifiers.contains(&from_u64(101)).unwrap());
    assert!(r.nullifiers.contains(&from_u64(102)).unwrap());
}

/// Deep-reorg test (Tasks & Acceptance): beyond the root window (`ROOT_WINDOW_LEN`: 100 blocks at 120 s, 200 at Story 1.25's 60 s), not just the matrix's
/// 3-block case. The reorg is two windows deep, derived, so a change of the window keeps it beyond it.
#[test]
fn deep_reorg_beyond_the_root_window() {
    let window = crate::chain_storage::roots::ROOT_WINDOW_LEN;
    let mut r = Rig::new(10);
    r.begin_block();
    r.commit_block();
    let fork_root = r.current_root();

    r.begin_block();
    r.apply_tx(fork_root, from_u64(500), &[(from_u64(1), tag(0))]).unwrap();
    r.commit_block();

    for _ in 0..2 * window {
        r.begin_block();
        r.commit_block();
    }
    assert_eq!(r.height, 2 + 2 * window);
    assert!(r.nullifiers.contains(&from_u64(500)).unwrap());

    r.rollback_to(1);
    assert!(!r.nullifiers.contains(&from_u64(500)).unwrap());
    assert_eq!(r.current_root(), fork_root);
    assert_eq!(r.tree.next_index(), 0);
}

/// The story's central correctness requirement: this node's tree root is bit-for-bit the circuit's, because
/// both are the same Poseidon2 (the one copy, `poseidon2/`) under the same domain tag (`TAG_NODE`) — checked three
/// ways against `circuits/plonk/REGISTRY.md` §3.4's known answers: `node(6, 7)`, the depth-40 empty root, and
/// the full membership-path known answer (`root(leaf 42, index 12345, path[i] = 1000 + i)`), computed with
/// `root_through` exactly as `circuits/payment/harness/src/tree.rs::root_through` computes it for the
/// circuit's own tests. A mismatch on any of the three means this node's tree is not the circuit's (a fork).
///
/// The fourth check ties a populated `NoteTree` to that known answer: `root_through` is pinned to the circuit's
/// path convention above, so every leaf's `path` must lead through it to the tree's own root. Indices 0..=6 put a
/// right child at levels 0, 1 and 2, so a tree that orders a node's children wrongly at any level fails here.
#[test]
fn root_matches_circuit() {
    let mut hasher = Poseidon2::new().expect("the hasher");

    assert_eq!(
        hex(&hasher.node(&from_u64(6), &from_u64(7)).unwrap()),
        "0x2db4a350d1ff19e553018f4cd5018fb77175f7d4350b5caeb200c73e412e13b7"
    );

    let tree = NoteTree::new(NoteTreeStorage::in_memory(), 40, &mut hasher).expect("depth-40 tree");
    assert_eq!(
        hex(&tree.zero_hash(40)),
        "0x1076d36ba8a290516df3cf0a61632241b6dfb9bd5d236190f113791104f5cfba"
    );

    let leaf = from_u64(42);
    let path: Vec<[u8; 32]> = (0..40u64).map(|i| from_u64(1000 + i)).collect();
    let root = root_through(&mut hasher, leaf, 12345u64, &path).expect("root_through");
    assert_eq!(
        hex(&root),
        "0x22d08c9aeb293f97ce3805429b51eb43d6d1ecf8045dd42866f7e5411b16c4c8"
    );

    let mut tree = tree;
    let leaves: Vec<[u8; 32]> = (0..7u64).map(|i| from_u64(500 + i)).collect();
    for (h, chunk) in [&leaves[..3], &leaves[3..]].iter().enumerate() {
        tree.begin_block(h as u64 + 1).unwrap();
        for l in chunk.iter() {
            tree.append_output(&mut hasher, *l, [0u8; crate::chain_storage::notes::TAG_FIELD_LEN]).unwrap();
        }
        tree.commit_block().unwrap();
    }
    let root = tree.root().unwrap();
    assert_ne!(root, tree.zero_hash(40));
    for (i, l) in leaves.iter().enumerate() {
        let path = tree.path(i as u64).unwrap();
        assert_eq!(
            root_through(&mut hasher, *l, i as u64, &path).unwrap(),
            root,
            "leaf {i}'s path does not reach the tree's root by the circuit's convention"
        );
    }
}
