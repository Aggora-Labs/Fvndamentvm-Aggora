// Copyright 2026. The AggoraCoin Project
//
// Story 4.8 (T3): **the chain reader `agc_pay` and `agc_load` share** (moved out of `agc_pay.rs`, not copied: one reader, one set of rules; the spec's gap 4 answered by a
// module under `examples/` that both examples include with `#[path = "agc_chain/mod.rs"]`, no new crate). It reads the blocks a node KEPT on disk
// (`<data>/agc_blocks/*.agcblock`), checks the hash chain to the tip the caller names, rebuilds the wallet's view of the note tree with the wallet's own Poseidon2 and checks it
// against EVERY block's `note_root`. Test tooling, never shipped. Localnet only.
#![allow(dead_code)]
use std::{collections::{HashMap, HashSet}, path::Path};

pub mod confirm;
pub mod load;

use tari_common::configuration::Network;
use tari_core::blocks::{agc_block::{AgcBlock, StageAction, WireItem}, genesis_block::get_agc_genesis_block};
use wallet::{
    hash::{from_u64, tag, Field, Hasher},
    keys::Keys,
    note::Note,
    send::{Membership, TREE_DEPTH},
    store::Store,
};

pub const NET: Network = Network::LocalNet;
/// A local test network's wallet passphrase. The files hold worthless localnet coins.
pub const PASS: &str = "agc-testnet";

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn open(path: &Path) -> Result<Store, String> {
    Store::open(path, PASS).map_err(|e| format!("{}: {e}", path.display()))
}

pub fn keys_of(store: &Store, h: &mut Hasher) -> Result<Keys, String> {
    let entropy = store.entropy().map_err(|e| e.to_string())?;
    Keys::from_entropy(&entropy, agc_constants::Network::LocalNet, h).map_err(|e| e.to_string())
}

// ---- the wallet's view of the note tree (the same construction as `agc_payment_e2e.rs`, which this does not import: it is a test module) ---

pub struct Tree {
    pub zero: Vec<Field>,
    pub nodes: HashMap<(usize, u64), Field>,
}

pub fn node_hash(h: &mut Hasher, l: &Field, r: &Field) -> Result<Field, String> {
    h.sponge(&[tag("AGC/v1/node"), *l, *r]).map_err(|e| e.to_string())
}

impl Tree {
    pub fn new(h: &mut Hasher) -> Result<Tree, String> {
        let mut zero = vec![[0u8; 32]];
        for l in 0..TREE_DEPTH {
            let z = zero[l];
            zero.push(node_hash(h, &z, &z)?);
        }
        Ok(Tree { zero, nodes: HashMap::new() })
    }

    pub fn get(&self, level: usize, i: u64) -> Field {
        self.nodes.get(&(level, i)).copied().unwrap_or(self.zero[level])
    }

    pub fn insert(&mut self, h: &mut Hasher, index: u64, leaf: Field) -> Result<(), String> {
        let (mut i, mut cur) = (index, leaf);
        self.nodes.insert((0, i), cur);
        for level in 0..TREE_DEPTH {
            let sib = self.get(level, i ^ 1);
            cur = if i & 1 == 1 { node_hash(h, &sib, &cur)? } else { node_hash(h, &cur, &sib)? };
            i >>= 1;
            self.nodes.insert((level + 1, i), cur);
        }
        Ok(())
    }

    pub fn root(&self) -> Field {
        self.get(TREE_DEPTH, 0)
    }

    pub fn membership(&self, index: u64) -> Result<Membership, String> {
        let mut i = index;
        let path = (0..TREE_DEPTH)
            .map(|l| {
                let s = self.get(l, i ^ 1);
                i >>= 1;
                s
            })
            .collect();
        Ok(Membership { root: self.root(), index, path })
    }
}

/// One coinbase the chain holds: who it pays and how much.
pub struct Coinbase {
    pub height: u64,
    pub pk: Field,
    pub amount: u64,
}

/// Story 9.4: one note a stage RELEASE minted (Story 2.19's leaf rule): who it pays (the award's payee), how much (`due`), the opening `r`
/// the chain derived, the epoch it is stamped with, and where in the tree it sits. A release note is a public note like a coinbase's, so the
/// payee can open and spend it.
pub struct Released {
    pub pk: Field,
    pub amount: u64,
    pub r: Field,
    pub stamp: u32,
    pub leaf: u64,
}

pub struct Mirror {
    pub tree: Tree,
    pub coinbases: Vec<Coinbase>,
    /// Every release note the chain holds, in tree order.
    pub released: Vec<Released>,
    /// `first_leaf[h]` is the tree index of the first leaf block `h` appended.
    pub first_leaf: Vec<u64>,
    /// Story 4.8 (T3): every nullifier a payment of the kept chain spent (both lists), so a coinbase note an earlier payment spent is not offered again.
    pub spent: HashSet<Field>,
}

/// The fees Mechanism 3's items add to a block (D-128): `FEE_PRICE_PER_BYTE` x the wire size of every award, stage action and cancel.
pub fn item_fees(wire_lens: &[Vec<usize>]) -> u128 {
    wire_lens.iter().flatten().map(|&n| n as u128).sum::<u128>() * phase1_math::FEE_PRICE_PER_BYTE
}

/// Reads blocks `1..=tip_height` from `dir`, checks the hash chain from genesis to `tip_hash`, rebuilds the tree and checks it against
/// each block's `note_root`.
pub fn read_chain(h: &mut Hasher, dir: &Path, tip_height: u64, tip_hash: &str, epoch_len: u64, maturity: u64) -> Result<Mirror, String> {
    let genesis = get_agc_genesis_block(NET);
    let mut prev = genesis.header.hash_for_network(NET);
    let mut tree = Tree::new(h)?;
    // Story 16.38 (D-824 section 1): leaf 0 is the network's first leaf (the genesis holds it; no block's list counts it), so the first block's first leaf is leaf 1.
    // This tool serves LocalNet (`NET`), so it is LocalNet's, the wallet's own compiled-in constant.
    tree.insert(h, 0, agc_constants::agc_network_leaf(agc_constants::Network::LocalNet))?;
    let mut m = Mirror { tree: Tree::new(h)?, coinbases: Vec::new(), released: Vec::new(), first_leaf: vec![0], spent: HashSet::new() };
    let mut next_leaf = 1u64;
    let mut generated = 0u128;
    // Story 2.19: the awards a stage release pays (the model's `Award`, whose `advance` computes `due`: NFR4, one copy of the
    // arithmetic), and the payee bound at the first sync, by `C`.
    let mut awards: HashMap<[u8; 32], (phase1_math::Award, Option<Field>)> = HashMap::new();
    for height in 1..=tip_height {
        let file = dir.join(format!("{height:020}.agcblock"));
        let bytes = std::fs::read(&file).map_err(|e| {
            // Story 6.4: a node that prunes proofs keeps a `.agcpruned` record in place of a block below its rewind floor. It is not a block (the
            // proofs are gone), and this tool rebuilds the chain from blocks: say what it found rather than "no such file".
            if dir.join(format!("{height:020}.agcpruned")).exists() {
                format!(
                    "{}: block {height} is a PRUNED record (this node runs with prune_proofs, so it holds no whole block below its rewind floor); \
                     build against an archive node's agc_blocks directory",
                    file.display()
                )
            } else {
                format!("{}: {e}", file.display())
            }
        })?;
        let block = AgcBlock::from_bytes(&bytes).map_err(|e| format!("block {height}: {e}"))?;
        if block.header.height != height || block.header.prev_hash != prev {
            return Err(format!("block {height} in {} is not the next link of the chain (a stale file from a reorganised branch?)", dir.display()));
        }
        // The leaves this block appends, in consensus order: the matured coinbase of block `height - maturity`, then each payment's two outputs.
        if height > maturity {
            let c: &Coinbase = &m.coinbases[(height - maturity - 1) as usize];
            let born = c.height;
            let note = Note::new(h, c.pk, c.amount, from_u64(born), u32::try_from(born / epoch_len).map_err(|_| "epoch")?).map_err(|e| e.to_string())?;
            tree.insert(h, next_leaf, note.commitment)?;
            next_leaf += 1;
        }
        m.first_leaf.push(if height > maturity { next_leaf - 1 } else { next_leaf });
        let mut fees = 0u128;
        for p in &block.body.payments {
            m.spent.insert(p.nullifier);
            for leaf in [p.out0, p.out1] {
                tree.insert(h, next_leaf, leaf)?;
                next_leaf += 1;
            }
            fees += u128::from(p.fee);
        }
        // Story 14.8a: then each two-input payment's two outputs (the sixth list's, in the effect order right after the one-input payments').
        for p in &block.body.two_input_payments {
            m.spent.insert(p.nf_a);
            m.spent.insert(p.nf_b);
            for leaf in [p.out0, p.out1] {
                tree.insert(h, next_leaf, leaf)?;
                next_leaf += 1;
            }
            fees += u128::from(p.fee);
        }
        // Story 2.19: then each stage RELEASE's note (Story 8.7d: and after them the Foundation's payments' notes, below),
        // in `stage_actions` order: `pk = payee`, `amount = due`, `r = H(AGC/v1/release-note, C, bps)`, `stamp` = the block's epoch.
        for award in &block.body.awards {
            // The chain already enforced expiry when it accepted the release; this mirror only replays accepted blocks.
            awards.insert(award.terms.commitment, (phase1_math::Award::new(award.terms.total, u32::MAX), None));
        }
        for action in &block.body.stage_actions {
            match action {
                StageAction::Sync { c, payee, .. } => {
                    awards.get_mut(c).ok_or_else(|| format!("block {height}: a sync of an award this mirror never saw"))?.1 = Some(*payee);
                },
                StageAction::Release { c, bps, .. } => {
                    let a = awards.get_mut(c).ok_or_else(|| format!("block {height}: a release of an award this mirror never saw"))?;
                    let payee = a.1.ok_or_else(|| format!("block {height}: a release before the first sync"))?;
                    let due = a.0.advance(*bps, 0).map_err(|e| format!("block {height}: {e}"))?;
                    let r = h.sponge(&[tag("AGC/v1/release-note"), *c, from_u64(u64::from(*bps))]).map_err(|e| e.to_string())?;
                    let amount = u64::try_from(due).map_err(|_| "a release over u64".to_string())?;
                    let stamp = u32::try_from(height / epoch_len).map_err(|_| "epoch")?;
                    let note = Note::new(h, payee, amount, r, stamp).map_err(|e| e.to_string())?;
                    tree.insert(h, next_leaf, note.commitment)?;
                    m.released.push(Released { pk: payee, amount, r, stamp, leaf: next_leaf });
                    next_leaf += 1;
                },
            }
        }
        // Story 8.7d (D-206): the Foundation's payments are the block's LAST effect, so their notes come last, in `seq` order:
        // `pk`, `amount`, `r = H(AGC/v1/foundation-note, seq)`, `stamp` = the block's epoch. Each pays its fee into the coinbase.
        for p in &block.body.foundation_payments {
            let r = h.sponge(&[tag("AGC/v1/foundation-note"), from_u64(p.seq)]).map_err(|e| e.to_string())?;
            let stamp = u32::try_from(height / epoch_len).map_err(|_| "epoch")?;
            let note = Note::new(h, p.pk, p.amount, r, stamp).map_err(|e| e.to_string())?;
            tree.insert(h, next_leaf, note.commitment)?;
            next_leaf += 1;
            fees += u128::from(p.fee);
        }
        if tree.root() != block.header.note_root {
            return Err(format!(
                "block {height}: the tree rebuilt from the kept blocks has a different root than the block's note_root (a coinbase amount or a block this tool cannot derive?)"
            ));
        }
        // Story 9.4: Mechanism 3's items pay `FEE_PRICE_PER_BYTE x wire size` each (D-128) and those fees join the block's fees, so they are
        // part of the coinbase amount (`item_fees` below: the same `FEE_PRICE_PER_BYTE x wire size` rule as the node, one copy of the price).
        fees += item_fees(&[
            block.body.awards.iter().map(|x| x.wire_len()).collect(),
            block.body.stage_actions.iter().map(|x| x.wire_len()).collect(),
            block.body.cancels.iter().map(|x| x.wire_len()).collect(),
            // Story 10.7: a term decision's seal and chunks pay the same per-byte fee (from the Foundation's balance), and it joins the block's fees too.
            block.body.term_items.iter().map(|x| x.wire_len()).collect(),
        ]);
        let cb = block.body.coinbase.ok_or_else(|| format!("block {height} has no coinbase"))?;
        let reward = phase1_math::block_reward(generated);
        generated += reward;
        let amount = u64::try_from(reward + fees).map_err(|_| "coinbase amount over u64".to_string())?;
        m.coinbases.push(Coinbase { height, pk: cb.pk, amount });
        prev = block.header.hash_for_network(NET);
    }
    if hex(prev.as_slice()) != tip_hash.to_lowercase() {
        return Err(format!("the kept chain ends at {} at height {tip_height}, not at the tip {tip_hash} the node reports", hex(prev.as_slice())));
    }
    m.tree = tree;
    Ok(m)
}

/// **DW-1034: every nullifier the kept chain spent, and nothing else.** Reads blocks `1..=tip_height` from `dir`, checks the hash chain from genesis to `tip_hash`
/// (the same checks as [`read_chain`]) and collects the nullifiers of both payment lists. It does NOT rebuild the note tree, so it cannot fail the `note_root` check
/// that [`read_chain`] fails once a block carries payments (that reader re-derives each coinbase amount as `reward + fees` and does not model the width penalty `P`, so
/// its tree drifts from the chain's); the notes and their paths come from the wallet's own scan, which the node's root is checked against.
pub fn read_spent(dir: &Path, tip_height: u64, tip_hash: &str) -> Result<HashSet<Field>, String> {
    let mut prev = get_agc_genesis_block(NET).header.hash_for_network(NET);
    let mut spent = HashSet::new();
    for height in 1..=tip_height {
        let file = dir.join(format!("{height:020}.agcblock"));
        let bytes = std::fs::read(&file).map_err(|e| {
            if dir.join(format!("{height:020}.agcpruned")).exists() {
                format!("{}: block {height} is a PRUNED record (a node with prune_proofs); read an archive node's agc_blocks directory", file.display())
            } else {
                format!("{}: {e}", file.display())
            }
        })?;
        let block = AgcBlock::from_bytes(&bytes).map_err(|e| format!("block {height}: {e}"))?;
        if block.header.height != height || block.header.prev_hash != prev {
            return Err(format!("block {height} in {} is not the next link of the chain (a stale file from a reorganised branch?)", dir.display()));
        }
        for p in &block.body.payments {
            spent.insert(p.nullifier);
        }
        for p in &block.body.two_input_payments {
            spent.insert(p.nf_a);
            spent.insert(p.nf_b);
        }
        prev = block.header.hash_for_network(NET);
    }
    if hex(prev.as_slice()) != tip_hash.to_lowercase() {
        return Err(format!("the kept chain ends at {} at height {tip_height}, not at the tip {tip_hash} the node reports", hex(prev.as_slice())));
    }
    Ok(spent)
}

/// The notes `pk` can spend at `tip_height`: its own coinbases that have matured into the tree, then (Story 9.4) every release note the
/// chain minted to it (a release note is in the tree the block it is minted, with no maturity: Story 2.19). Each carries its leaf index.
pub fn spendable_notes(h: &mut Hasher, chain: &Mirror, pk: Field, tip_height: u64, epoch_len: u64, maturity: u64) -> Result<Vec<Note>, String> {
    let mut notes = Vec::new();
    for c in chain.coinbases.iter().filter(|c| c.pk == pk && c.height + maturity <= tip_height) {
        let mut n = Note::new(h, c.pk, c.amount, from_u64(c.height), u32::try_from(c.height / epoch_len).map_err(|_| "epoch")?)
            .map_err(|e| e.to_string())?;
        n.leaf_index = Some(chain.first_leaf[(c.height + maturity) as usize]);
        notes.push(n);
    }
    for r in chain.released.iter().filter(|r| r.pk == pk) {
        let mut n = Note::new(h, r.pk, r.amount, r.r, r.stamp).map_err(|e| e.to_string())?;
        n.leaf_index = Some(r.leaf);
        notes.push(n);
    }
    Ok(notes)
}

