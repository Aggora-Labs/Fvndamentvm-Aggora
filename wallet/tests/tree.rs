//! Story 3.7: the wallet keeps its own note tree and checks it against the chain. Run: `cargo test --release --test tree` (from `wallet/`).
//!
//! The source here is scripted: blocks of PUBLIC notes (coinbase-like: the wallet finds them by `pk`) mixed with filler leaves that belong to nobody, each
//! block's leaves served in order, and a note root computed by an independent hand fold (not the wallet's tree). What is shown: the wallet's root equals
//! the node's and every held note has a path that folds to it; a leaf the chain does not hold, and DW-355's attack (a self-consistent public note for this
//! wallet that the tree lacks), fail the root check and store nothing; a reorg rolls the tree back with the notes; a store from before the tree is scanned
//! again from genesis, never refused; a path is refused from a tree no node confirmed; a spent note's path is dropped.
use wallet::enc::ScanKey;
use wallet::hash::{from_u64, tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, PublicNote, ScanError, SourceError, Tip};
use wallet::send::{root_through, TREE_DEPTH};
use wallet::store::{Kdf, SpendMark, Store, StoreError};

const COIN: u64 = 1_000_000_000;

/// The independent oracle: the root of the tree of `leaves`, by the README 3.3 fold (levels padded with the empty nodes).
fn hand_root(h: &mut Hasher, leaves: &[Field]) -> Field {
    let mut empty = vec![[0u8; 32]];
    for l in 0..TREE_DEPTH {
        let z = empty[l];
        empty.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
    }
    let mut level = leaves.to_vec();
    for z in empty.iter().take(TREE_DEPTH) {
        let mut up = Vec::new();
        for pair in 0..level.len().div_ceil(2) {
            let right = level.get(2 * pair + 1).copied().unwrap_or(*z);
            up.push(h.sponge(&[tag("AGC/v1/node"), level[2 * pair], right]).unwrap());
        }
        level = up;
    }
    level.first().copied().unwrap_or(empty[TREE_DEPTH])
}

#[derive(Clone)]
struct Blk {
    hash: Field,
    prev: Field,
    first_index: u64,
    /// Every leaf's commitment, in leaf order; `public[i]` is the opening of the leaf at offset `i`, if it is a public note.
    leaves: Vec<Field>,
    public: Vec<Option<Note>>,
    /// Story 21.19: the nullifiers the block lists. Not leaves, so the note root does not bind them.
    nullifiers: Vec<Field>,
}

#[derive(Clone, Default)]
struct Chain {
    /// Block `k` is `blocks[k - 1]`.
    blocks: Vec<Blk>,
    /// What a lying node does when it serves leaves.
    serve_leaf: Option<(u64, usize, Field)>,
    /// A public note that is served (and its leaf) although the chain does not hold it.
    forged: Option<(u64, usize, Note)>,
    /// Story 21.1: this note is served as block `.0`'s public note at its leaf index, while the leaves served stay the chain's.
    relabelled: Option<(u64, Note)>,
    /// Story 21.1: this block is served with an epoch one more than its height gives.
    wrong_epoch: Option<u64>,
    no_root: bool,
    /// Story 16.38: the network's first leaf, at index 0, which belongs to no block (so block 1 starts at leaf 1).
    genesis: Option<Field>,
}

impl Chain {
    fn next_index(&self) -> u64 {
        self.blocks.last().map_or(u64::from(self.genesis.is_some()), |b| b.first_index + b.leaves.len() as u64)
    }

    /// A block of `n` leaves; the leaves at `mine` are public notes paid to `pk`, the rest are filler. `salt` makes branches differ.
    fn push(&mut self, h: &mut Hasher, pk: &Field, n: usize, mine: &[usize], salt: u64) {
        let height = self.blocks.len() as u64 + 1;
        let first_index = self.next_index();
        let mut leaves = Vec::new();
        let mut public = Vec::new();
        for i in 0..n {
            if mine.contains(&i) {
                let note = Note::new(h, *pk, (height + 1) * COIN, from_u64(first_index + i as u64 + salt * 1_000_000), (height % 3) as u32).unwrap();
                leaves.push(note.commitment);
                public.push(Some(Note { leaf_index: Some(first_index + i as u64), ..note }));
            } else {
                leaves.push(h.sponge(&[from_u64(0xF111), from_u64(first_index + i as u64), from_u64(salt)]).unwrap());
                public.push(None);
            }
        }
        // Story 21.18: with a first leaf, block 1 names the genesis of the network that leaf is (`ChainSource::genesis_id`).
        let genesis = self.genesis.map_or([0u8; 32], |leaf| {
            use agc_constants::Network::{LocalNet, MainNet, TestNet};
            let net = [TestNet, LocalNet].into_iter().find(|n| agc_constants::agc_network_leaf(*n) == leaf).unwrap_or(MainNet);
            wallet::chain::genesis_id(net)
        });
        let prev = self.blocks.last().map_or(genesis, |b| b.hash);
        // A real genesis hash is 32 arbitrary bytes and need not be a canonical field element (the close run of Story 21.18: the sponge refused it as
        // `NonCanonical`): the hash below is built from a canonical reading of it; `prev` itself, what block 1 NAMES on the wire, stays the genesis hash.
        let mut canonical = prev;
        canonical[0] = 0;
        canonical[31] = 0;
        let hash = h.sponge(&[from_u64(0xB10C), canonical, from_u64(height), from_u64(salt)]).unwrap();
        self.blocks.push(Blk { hash, prev, first_index, leaves, public, nullifiers: Vec::new() });
    }

    fn keep(&self, blocks: usize) -> Chain {
        Chain { blocks: self.blocks[..blocks].to_vec(), genesis: self.genesis, ..Default::default() }
    }

    /// The node's own note root: the oracle's fold over the TRUE leaves of every block.
    fn root(&self, h: &mut Hasher) -> Field {
        let all: Vec<Field> = self.genesis.into_iter().chain(self.blocks.iter().flat_map(|b| b.leaves.clone())).collect();
        hand_root(h, &all)
    }
}

struct Node {
    chain: Chain,
    root: Field,
    cur: Option<Tip>,
    /// Story 18.4: a node that stops answering from this block on (a scan cut short).
    fail_from: Option<u64>,
}

impl Node {
    fn new(h: &mut Hasher, chain: Chain) -> Node {
        let root = chain.root(h);
        Node { chain, root, cur: None, fail_from: None }
    }
}

impl ChainSource for Node {
    fn tip(&mut self) -> Result<Tip, SourceError> {
        let t = Tip { height: self.chain.blocks.len() as u64, hash: self.chain.blocks.last().map_or([0u8; 32], |b| b.hash) };
        self.cur = Some(t);
        Ok(t)
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        if self.fail_from.is_some_and(|f| height >= f) {
            return Err(SourceError(format!("the connection dropped at block {height}")));
        }
        let epoch = wallet::view::epoch_of_height(self.network(), height) + u32::from(self.chain.wrong_epoch == Some(height));
        let b = self.chain.blocks.get(height as usize - 1).ok_or(SourceError(format!("no block {height}")))?;
        Ok(BlockMeta { height, hash: b.hash, prev_hash: b.prev, epoch, first_index: b.first_index, output_count: b.leaves.len() as u32 })
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        // Every leaf is a public note or filler: pass 1 sees leaves that are not encrypted outputs (no tag, no trailer), which only the by-`pk` pass reads.
        let n = self.chain.blocks[height as usize - 1].leaves.len();
        Ok(vec![CompactOutput { tag: [0u8; 4], trailer: None, encrypted: false, slot: 0 }; n])
    }
    fn full_outputs(&mut self, _: u64, _: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Ok(Vec::new())
    }
    fn block_nullifiers(&mut self, height: u64) -> Result<Vec<Field>, SourceError> {
        Ok(self.chain.blocks[height as usize - 1].nullifiers.clone())
    }
    fn public_notes(&mut self, height: u64) -> Result<Vec<PublicNote>, SourceError> {
        let b = &self.chain.blocks[height as usize - 1];
        let mut out: Vec<PublicNote> = b
            .public
            .iter()
            .flatten()
            .map(|n| PublicNote { leaf_index: n.leaf_index.unwrap(), pk: n.pk, amount: n.amount, r: n.r, stamp: n.stamp, commitment: n.commitment })
            .collect();
        if let Some((rh, n)) = &self.chain.relabelled {
            if *rh == height {
                for served in out.iter_mut().filter(|p| Some(p.leaf_index) == n.leaf_index) {
                    *served = PublicNote { leaf_index: served.leaf_index, pk: n.pk, amount: n.amount, r: n.r, stamp: n.stamp, commitment: n.commitment };
                }
            }
        }
        if let Some((fh, off, n)) = &self.chain.forged {
            if *fh == height {
                out.push(PublicNote { leaf_index: b.first_index + *off as u64, pk: n.pk, amount: n.amount, r: n.r, stamp: n.stamp, commitment: n.commitment });
                out.sort_by_key(|n| n.leaf_index);
            }
        }
        Ok(out)
    }
    fn serves_tree(&self) -> bool {
        true
    }
    fn genesis_leaf(&self) -> Option<Field> {
        self.chain.genesis
    }
    fn block_leaves(&mut self, height: u64) -> Result<Option<Vec<Field>>, SourceError> {
        let mut leaves = self.chain.blocks[height as usize - 1].leaves.clone();
        if let Some((fh, off, c)) = self.chain.serve_leaf {
            if fh == height {
                leaves[off] = c;
            }
        }
        if let Some((fh, off, n)) = &self.chain.forged {
            if *fh == height {
                leaves[*off] = n.commitment;
            }
        }
        Ok(Some(leaves))
    }
    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        Ok((!self.chain.no_root).then_some(self.root))
    }
}

struct W {
    h: Hasher,
    keys: Keys,
    key: ScanKey,
    store: Store,
}

fn wallet(tag: &str) -> W {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let dir = std::env::temp_dir().join(format!("agc-tree-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let key = ScanKey::from_keys(&keys).unwrap();
    W { h, keys, key, store }
}

/// Thirty blocks of 1 to 6 leaves; the wallet's public notes are at some of them.
fn thirty(h: &mut Hasher, pk: &Field) -> Chain {
    let mut c = Chain::default();
    for k in 1..=30usize {
        let n = 1 + (k * 7) % 6;
        let mine: Vec<usize> = if k % 4 == 0 { vec![0] } else if k % 9 == 0 { vec![n - 1] } else { vec![] };
        c.push(h, pk, n, &mine, 0);
    }
    c
}

/// ⭐ **I/O matrix row 1 and the first acceptance criterion:** a fresh wallet scans 30 blocks; its tree root equals the node's at the tip, and each held note has a
/// path that folds to that root (the path is the wallet's own, no node was asked for it).
#[test]
fn a_fresh_scan_builds_a_tree_whose_root_is_the_nodes_and_every_held_note_has_a_path_to_it() {
    let mut w = wallet("fresh");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let mut node = Node::new(&mut w.h, chain);
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the scan");
    assert_eq!(report.blocks_scanned, 30);
    let notes = w.store.notes().unwrap();
    assert_eq!(notes.len(), 7 + 3 - 0, "multiples of 4 (7) and of 9 that are not (9, 18, 27: 3)");
    assert_eq!(w.store.tree_verified_height(), Some(30));
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root));
    for n in &notes {
        let m = w.store.membership(&mut w.h, n.leaf_index.unwrap()).expect("a path");
        assert_eq!(m.root, node.root);
        assert_eq!(root_through(&mut w.h, &n.commitment, &m).unwrap(), node.root, "leaf {:?}", n.leaf_index);
    }
    // The tree is bounded by what the wallet holds: ten tracked leaves, a few KB, not 30 blocks of leaves.
    println!("TREE: {} notes held, {} B saved", notes.len(), w.store.tree_saved_size());
    assert!(w.store.tree_saved_size() < 40_000);
    // A second scan with nothing new changes nothing and still agrees.
    let again = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("scan again");
    assert_eq!((again.blocks_scanned, again.found.len()), (0, 0));
    // A store reopened from disk has the same tree and the same paths.
    let p = w.store.path().to_path_buf();
    drop(w.store); // Story 18.5: one process holds a store at a time
    let reopened = Store::open(&p, "pw").unwrap();
    assert_eq!(reopened.tree_root(&mut w.h).unwrap(), Some(node.root));
    assert!(reopened.membership(&mut w.h, notes[0].leaf_index.unwrap()).is_ok());
}

/// **I/O matrix row 3:** the node serves a leaf commitment the chain does not hold. The roots differ; the scan fails naming the tip block; nothing is stored.
#[test]
fn a_served_leaf_that_differs_from_the_chains_fails_the_scan_and_stores_nothing() {
    let mut w = wallet("lie");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let mut lying = chain.clone();
    lying.serve_leaf = Some((17, 0, from_u64(0x4242)));
    let mut node = Node::new(&mut w.h, chain);
    node.chain = lying;
    let e = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("the roots differ");
    match &e.error {
        ScanError::TreeMismatch { height, rolled_back_to } => assert_eq!((*height, *rolled_back_to), (30, 0)),
        other => panic!("{other}"),
    }
    assert!(e.error.to_string().contains("block 30"), "{}", e.error);
    assert_eq!((w.store.last_scanned_height(), w.store.notes().unwrap().len(), w.store.has_tree()), (0, 0, false), "nothing from the scan is kept");
    assert!(e.partial.found.is_empty());
    assert!(matches!(w.store.membership(&mut w.h, 0), Err(StoreError::TreeMissing)), "and no path can be asked of a store that holds no tree");
}

/// ⭐ **DW-355's attack (I/O matrix row 4):** a self-consistent public note for THIS wallet that the chain's tree does not hold (its opening hashes to the
/// commitment served, and the served leaf is that commitment). The old scanner stored and balanced it. Now the roots differ: the note is NOT stored.
#[test]
fn a_public_note_for_this_wallet_that_the_tree_does_not_hold_is_not_stored() {
    let mut w = wallet("forged");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let fake = Note::new(&mut w.h, w.keys.address().pk, 1_000_000 * COIN, from_u64(999), 2).unwrap();
    let mut lying = chain.clone();
    // Block 12 has 1 + (12 * 7) % 6 = 1 leaf; use block 13, which has 1 + (91 % 6) = 2: replace its offset-1 filler by the forgery.
    let n13 = chain.blocks[12].leaves.len();
    assert!(n13 >= 2);
    lying.forged = Some((13, 1, Note { leaf_index: Some(chain.blocks[12].first_index + 1), ..fake }));
    let mut node = Node::new(&mut w.h, chain);
    node.chain = lying;
    let e = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("the forged leaf changes the root");
    assert!(matches!(e.error, ScanError::TreeMismatch { .. }), "{}", e.error);
    let held: Vec<u64> = w.store.notes().unwrap().iter().map(|n| n.amount).collect();
    assert!(held.is_empty(), "no note of the scan is kept, the forged one least of all: {held:?}");
}

/// **Story 21.1, K1 for a source that serves its leaves apart from its public notes:** this wallet's note of block 4 is served under another key, with an opening
/// that hashes to the commitment served, while the leaves served are the chain's, so the root would match and the note would be gone. The public note is held to
/// the leaf the tree takes: the source is at fault and nothing from block 4 is stored.
#[test]
fn a_public_note_that_hashes_to_its_own_commitment_but_not_to_its_leaf_is_refused() {
    let mut w = wallet("relabelled");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let mine = chain.blocks[3].public.iter().flatten().next().cloned().expect("block 4 holds a note");
    let other = Note::new(&mut w.h, from_u64(0x0707), mine.amount, mine.r, mine.stamp).unwrap();
    let mut lying = chain.clone();
    lying.relabelled = Some((4, Note { leaf_index: mine.leaf_index, ..other }));
    let mut node = Node::new(&mut w.h, chain);
    node.chain = lying;
    let e = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("the public note is not the leaf");
    assert!(matches!(&e.error, ScanError::BadSource(m) if m.contains("block 4") && m.contains("does not hash to the leaf served")), "{}", e.error);
    assert_eq!(w.store.last_scanned_height(), 3, "nothing from block 4 is stored");
}

/// **Story 21.1: only a tree NO node's root ever agreed with is dropped at an epoch fault.** A node's root agreed with this wallet's tree at block 20; a later scan
/// is served a wrong epoch at block 25. The tree stays checked at 20 with every counted note, blocks 21 to 24 stay stored (not counted), nothing of block 25 is
/// stored, and the message does not say anything was forgotten. NEGATIVE CONTROL: the same wallet then scans the honest chain to the end.
#[test]
fn a_wrong_epoch_above_a_checked_tree_keeps_the_tree_and_every_counted_note() {
    let mut w = wallet("epoch-above-checked");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let mut node = Node::new(&mut w.h, chain.keep(20));
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the first scan");
    let counted = w.store.notes().unwrap();
    assert_eq!((w.store.tree_verified_height(), counted.len()), (Some(20), 7));
    let mut lying = chain.clone();
    lying.wrong_epoch = Some(25);
    let mut node = Node::new(&mut w.h, lying);
    let e = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("block 25's epoch is not its height's");
    assert!(matches!(&e.error, ScanError::BadSource(m) if m.contains("block 25 was served with epoch 1") && !m.contains("forgotten")), "{}", e.error);
    assert_eq!((w.store.last_scanned_height(), w.store.tree_verified_height(), e.partial.notes_removed), (24, Some(20), 0));
    assert_eq!(w.store.notes().unwrap(), counted, "every note the checked tree covers is still held and counted");
    let mut node = Node::new(&mut w.h, chain);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the honest node");
    assert_eq!((w.store.tree_verified_height(), w.store.notes().unwrap().len()), (Some(30), 10));
}

/// **I/O matrix row 5:** a reorg of 3 blocks below the scanned tip. The store rolls back notes and tree to the fork; the rescan's root equals the new
/// chain's, and every path folds to it.
#[test]
fn a_reorg_rolls_the_tree_back_with_the_notes_and_the_rescan_agrees_with_the_new_chain() {
    let mut w = wallet("reorg");
    let pk = w.keys.address().pk;
    let old = thirty(&mut w.h, &pk);
    let mut node = Node::new(&mut w.h, old.clone());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the first scan");
    let before = w.store.notes().unwrap();
    // The new chain: blocks 1..=27 as before, then three other blocks (a note for the wallet in each, at other leaves).
    let mut new = old.keep(27);
    for k in 28..=30usize {
        new.push(&mut w.h, &pk, 3, &[1], 7);
        assert_eq!(new.blocks.len(), k);
    }
    let mut node = Node::new(&mut w.h, new.clone());
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the rescan");
    assert_eq!(report.rolled_back_to, Some(27), "{:?}", report.messages());
    assert_eq!(w.store.tree_verified_height(), Some(30));
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(new.root(&mut w.h)));
    let now = w.store.notes().unwrap();
    // The old chain's notes above block 27 (block 28 is a multiple of 4, block 27 of 9) are gone; the new chain's three are held.
    assert_eq!(before.iter().filter(|n| n.leaf_index.unwrap() >= old.blocks[27].first_index).count(), 1);
    assert_eq!(now.len(), before.len() - 1 + 3);
    for n in &now {
        let m = w.store.membership(&mut w.h, n.leaf_index.unwrap()).unwrap();
        assert_eq!(root_through(&mut w.h, &n.commitment, &m).unwrap(), new.root(&mut w.h), "leaf {:?}", n.leaf_index);
    }
}

/// **I/O matrix row 6:** a store written before the tree (blocks scanned without leaves) is reset and scanned again from genesis by a source that serves a tree,
/// with one line saying so; it is never refused, and the notes it held are found again.
#[test]
fn a_store_from_before_the_tree_is_scanned_again_from_genesis_never_refused() {
    let mut w = wallet("older");
    let pk = w.keys.address().pk;
    let chain = thirty(&mut w.h, &pk);
    // The old way: blocks applied with no leaves (`apply_scanned_block`), so no tree is kept.
    for (i, b) in chain.blocks.iter().take(10).enumerate() {
        w.store.apply_scanned_block(i as u64 + 1, &b.hash, &[]).unwrap();
    }
    assert!(!w.store.has_tree() && w.store.last_scanned_height() == 10);
    let mut node = Node::new(&mut w.h, chain);
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("never refused");
    assert!(report.tree_rebuilt);
    assert_eq!(report.blocks_scanned, 30, "from genesis");
    let lines = report.messages();
    assert_eq!(lines.iter().filter(|m| m.contains("note tree")).count(), 1, "one line says so: {lines:?}");
    assert_eq!(w.store.tree_verified_height(), Some(30));
    assert_eq!(w.store.notes().unwrap().len(), 10);
}

/// A source that serves no leaves leaves a tree behind the chain: the store drops it, and the next scan with leaves starts again. And a path is refused from a
/// tree no node confirmed ("never builds a payment from an unchecked tree").
#[test]
fn a_path_is_refused_from_a_tree_that_was_not_checked_and_a_block_without_leaves_drops_the_tree() {
    let mut w = wallet("unchecked");
    let pk = w.keys.address().pk;
    let chain = thirty(&mut w.h, &pk);
    // Applied with leaves but never compared with a node's root.
    let mut tracked = None;
    for (i, b) in chain.blocks.iter().take(8).enumerate() {
        let found: Vec<Note> = b.public.iter().flatten().cloned().collect();
        tracked = tracked.or(found.first().and_then(|n| n.leaf_index));
        w.store.apply_scanned_block_with_tree(&mut w.h, i as u64 + 1, &b.hash, &found, b.first_index, &b.leaves, None).unwrap();
    }
    let leaf = tracked.expect("block 4 holds a note");
    match w.store.membership(&mut w.h, leaf) {
        Err(StoreError::TreeUnchecked { last_scanned: 8, verified: 0 }) => {},
        other => panic!("{other:?}"),
    }
    w.store.mark_tree_verified().unwrap();
    assert!(w.store.membership(&mut w.h, leaf).is_ok());
    // A leaf that belongs to no held note has no path (the tree keeps paths for what is held).
    assert!(matches!(w.store.membership(&mut w.h, 0), Err(StoreError::NoPathForNote(0))));
    // A block applied without its leaves drops the tree.
    let b = &chain.blocks[8];
    w.store.apply_scanned_block(9, &b.hash, &[]).unwrap();
    assert!(!w.store.has_tree());
    // A block whose served leaf at a found note's index is not that note's commitment is refused, and nothing is stored.
    let mut w2 = wallet("mismatch");
    let b = &chain.blocks[3];
    let note = b.public.iter().flatten().next().cloned().expect("a note");
    let mut bad_leaves = b.leaves.clone();
    bad_leaves[(note.leaf_index.unwrap() - b.first_index) as usize] = [9; 32];
    for (i, blk) in chain.blocks.iter().take(3).enumerate() {
        w2.store.apply_scanned_block_with_tree(&mut w2.h, i as u64 + 1, &blk.hash, &[], blk.first_index, &blk.leaves, None).unwrap();
    }
    assert!(matches!(w2.store.apply_scanned_block_with_tree(&mut w2.h, 4, &b.hash, &[note], b.first_index, &bad_leaves, None), Err(StoreError::Tree { height: 4, .. })));
    assert_eq!((w2.store.last_scanned_height(), w2.store.notes().unwrap().len()), (3, 0));
}

/// A spent note's path is dropped ("one path per held, UNSPENT note"); the others stay.
#[test]
fn a_spent_notes_path_is_dropped_and_the_others_stay() {
    let mut w = wallet("spent");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let mut node = Node::new(&mut w.h, chain);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap();
    let notes = w.store.notes().unwrap();
    let spent = &notes[0];
    let nf = spent.nullifier(&mut w.h, w.keys.spend_key()).unwrap();
    w.store.mark_spent(&nf).unwrap();
    assert_eq!(w.store.prune_spent_paths(&mut w.h, &[*w.keys.spend_key()]).unwrap(), 1);
    assert!(matches!(w.store.membership(&mut w.h, spent.leaf_index.unwrap()), Err(StoreError::NoPathForNote(_))));
    for n in &notes[1..] {
        assert!(w.store.membership(&mut w.h, n.leaf_index.unwrap()).is_ok());
    }
    assert_eq!(w.store.prune_spent_paths(&mut w.h, &[*w.keys.spend_key()]).unwrap(), 0, "idempotent");
}

/// A source that serves a tree but no root at the tip is refused as too old, with nothing stored.
#[test]
fn a_source_with_leaves_and_no_root_is_refused() {
    let mut w = wallet("noroot");
    let mut chain = thirty(&mut w.h, &w.keys.address().pk);
    chain.no_root = true;
    let mut node = Node::new(&mut w.h, chain);
    let e = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("no root, no trust");
    assert!(e.error.to_string().contains("too old to spend against"), "{}", e.error);
    // Nothing it built from the leaves is kept: it was never confirmed.
    assert_eq!((w.store.last_scanned_height(), w.store.notes().unwrap().len(), w.store.has_tree()), (0, 0, false));
    assert!(w.store.membership(&mut w.h, 0).is_err());
}

/// A found note with no leaf index cannot be tracked: in tree mode the block is refused and nothing is stored.
#[test]
fn a_found_note_with_no_leaf_index_is_refused_in_tree_mode() {
    let mut w = wallet("noleaf");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let b = &chain.blocks[3];
    let mut note = b.public.iter().flatten().next().cloned().expect("a note");
    for (i, blk) in chain.blocks.iter().take(3).enumerate() {
        w.store.apply_scanned_block_with_tree(&mut w.h, i as u64 + 1, &blk.hash, &[], blk.first_index, &blk.leaves, None).unwrap();
    }
    note.leaf_index = None;
    assert!(matches!(w.store.apply_scanned_block_with_tree(&mut w.h, 4, &b.hash, &[note], b.first_index, &b.leaves, None), Err(StoreError::Tree { height: 4, .. })));
    assert_eq!((w.store.last_scanned_height(), w.store.notes().unwrap().len()), (3, 0));
}


/// ⭐ **Story 16.38 (D-824 section 1, DW-1024): the wallet counts the network's first leaf.** On a chain whose tree starts with a leaf that belongs to no block (block 1
/// starts at leaf 1), a fresh wallet that seeds its tree with it scans to the node's root, and every held note's path (at the shifted index) folds to that root.
/// ⛔ Without the seed the same chain is refused (block 1's first index is 1, not 0), and with a DIFFERENT first leaf the roots differ: the leaf is the
/// wallet's own constant, so a node cannot choose it.
#[test]
fn a_wallet_that_counts_the_networks_first_leaf_scans_to_the_nodes_root_and_proves_membership_at_the_shifted_index() {
    let mut w = wallet("first-leaf");
    let first = agc_constants::agc_network_leaf(agc_constants::Network::LocalNet);
    let mut chain = Chain { genesis: Some(first), ..Default::default() };
    for k in 1..=12usize {
        let n = 1 + (k * 5) % 4;
        let mine: Vec<usize> = if k % 3 == 0 { vec![0] } else { vec![] };
        chain.push(&mut w.h, &w.keys.address().pk, n, &mine, 0);
    }
    assert_eq!(chain.blocks[0].first_index, 1, "block 1 starts at leaf 1");
    let mut node = Node::new(&mut w.h, chain.clone());
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the scan with the first leaf");
    assert_eq!(report.blocks_scanned, 12);
    assert_eq!(w.store.tree_verified_height(), Some(12), "the wallet's tree root is the node's at the tip");
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root), "the wallet's tree root is the node's");
    let notes = w.store.notes().unwrap();
    assert_eq!(notes.len(), 4, "the public notes at blocks 3, 6, 9 and 12");
    for n in notes {
        let i = n.leaf_index.expect("a leaf index");
        assert!(i >= 1, "a note is never at index 0, which is the network's leaf");
        let m = w.store.membership(&mut w.h, i).expect("a path at the shifted index");
        assert_eq!(root_through(&mut w.h, &n.commitment, &m).unwrap(), node.root, "the path folds to the node's root");
        assert_eq!(m.root, node.root);
    }

    // A wallet of ANOTHER network (a different compiled-in first leaf) cannot agree with this node's root.
    let mut other = wallet("first-leaf-other");
    let mut wrong = Node::new(&mut other.h, chain.clone());
    wrong.chain.genesis = Some(agc_constants::agc_network_leaf(agc_constants::Network::TestNet));
    let e = sync(&mut other.store, &other.key, &mut wrong, &mut other.h).expect_err("block 1 does not name that network's genesis (Story 21.18)");
    assert!(matches!(e.error, ScanError::WrongGenesis { network: agc_constants::Network::TestNet }), "{:?}", e.error);
    // And with block 1 naming that network's genesis, the first leaf alone still parts the roots.
    wrong.chain.blocks[0].prev = wallet::chain::genesis_id(agc_constants::Network::TestNet);
    let e = sync(&mut other.store, &other.key, &mut wrong, &mut other.h).expect_err("another network's first leaf gives another root");
    assert!(matches!(e.error, ScanError::TreeMismatch { .. }), "{:?}", e.error);

    // A source that has no first leaf (the default) cannot scan this chain: block 1 starts at leaf 1, not 0.
    struct NoLeaf(Node);
    impl ChainSource for NoLeaf {
        fn tip(&mut self) -> Result<Tip, SourceError> { self.0.tip() }
        fn block_meta(&mut self, h: u64) -> Result<BlockMeta, SourceError> { self.0.block_meta(h) }
        fn compact_outputs(&mut self, h: u64) -> Result<Vec<CompactOutput>, SourceError> { self.0.compact_outputs(h) }
        fn full_outputs(&mut self, h: u64, p: &[u32]) -> Result<Vec<FullOutput>, SourceError> { self.0.full_outputs(h, p) }
        fn public_notes(&mut self, h: u64) -> Result<Vec<PublicNote>, SourceError> { self.0.public_notes(h) }
        fn serves_tree(&self) -> bool { true }
        fn block_leaves(&mut self, h: u64) -> Result<Option<Vec<Field>>, SourceError> { self.0.block_leaves(h) }
        fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> { self.0.tip_note_root() }
    }
    let mut bare = wallet("first-leaf-bare");
    let mut src = NoLeaf(Node::new(&mut bare.h, chain));
    assert!(sync(&mut bare.store, &bare.key, &mut src, &mut bare.h).is_err(), "a tree that does not start with the network's leaf is refused, not accepted");
}

/// A scan before the first block is mined succeeds on the wallet's own network, finds nothing and leaves the wallet ready for block 1; a chain that starts with
/// another network's leaf is still refused.
#[test]
fn a_scan_before_the_first_block_agrees_with_the_genesis_root_and_another_networks_is_refused() {
    use agc_constants::{agc_network_leaf, Network};
    let mut w = wallet("before-block-1");
    let pk = w.keys.address().pk;
    let own = Some(agc_network_leaf(Network::LocalNet));
    let mut node = Node::new(&mut w.h, Chain { genesis: own, ..Default::default() });
    for _ in 0..2 {
        let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("an empty chain is not a mismatch");
        assert_eq!((r.blocks_scanned, w.store.last_scanned_height()), (0, 0));
    }
    node.root = Chain { genesis: Some(agc_network_leaf(Network::TestNet)), ..Default::default() }.root(&mut w.h);
    let e = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("another network's first leaf");
    assert!(matches!(e.error, ScanError::TreeMismatch { height: 0, .. }), "{:?}", e.error);
    let mut chain = Chain { genesis: own, ..Default::default() };
    chain.push(&mut w.h, &pk, 2, &[0], 0);
    let mut node = Node::new(&mut w.h, chain);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("block 1 after an empty scan");
    assert_eq!((w.store.notes().unwrap().len(), w.store.tree_root(&mut w.h).unwrap()), (1, Some(node.root)));
}

/// Story 16.38: `rollback_to(0)` drops the tree (nothing above the genesis is kept), and the next scan from a source that HAS a first leaf re-seeds it: block 1's `first_index`
/// check (1, not 0) passes, the root agrees with the node's and every note is found again. A rollback to a height above the genesis keeps the leaf.
#[test]
fn a_rollback_to_the_genesis_is_rescanned_from_a_source_with_a_first_leaf_and_the_tree_is_seeded_again() {
    let mut w = wallet("rollback-genesis");
    let pk = w.keys.address().pk;
    let mut chain = Chain { genesis: Some(agc_constants::agc_network_leaf(agc_constants::Network::LocalNet)), ..Default::default() };
    for k in 1..=9usize {
        let mine: Vec<usize> = if k % 3 == 0 { vec![0] } else { vec![] };
        chain.push(&mut w.h, &pk, 2, &mine, 0);
    }
    let mut node = Node::new(&mut w.h, chain);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the first scan");
    assert_eq!(w.store.notes().unwrap().len(), 3);
    // Above the genesis: the tree (leaf 0 included) is rolled back with the blocks and still agrees after a rescan.
    w.store.rollback_to(5).unwrap();
    assert!(w.store.has_tree());
    let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the rescan above the genesis");
    assert_eq!(r.blocks_scanned, 4);
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root));
    // To the genesis: no tree is kept, and the rescan re-seeds it from the source's first leaf.
    w.store.rollback_to(0).unwrap();
    assert!(!w.store.has_tree() && w.store.last_scanned_height() == 0 && w.store.notes().unwrap().is_empty());
    let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the rescan from genesis: block 1 starts at leaf 1");
    assert_eq!(r.blocks_scanned, 9);
    assert_eq!(w.store.tree_verified_height(), Some(9));
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root));
    assert_eq!(w.store.notes().unwrap().len(), 3);
    for n in w.store.notes().unwrap() {
        assert!(w.store.membership(&mut w.h, n.leaf_index.unwrap()).is_ok());
    }
}

// ---- Story 18.4 (DR-6, DR-19, DR-20): rescan, and a tree that was not checked ----------------------------------------------------------------------------------

/// `n` more blocks of one filler leaf each on top of `c`; every `every`-th block also pays the wallet (a public note).
fn extend(h: &mut Hasher, c: &mut Chain, pk: &Field, n: usize, every: usize) {
    for _ in 0..n {
        let k = c.blocks.len() + 1;
        let mine: Vec<usize> = if every > 0 && k % every == 0 { vec![0] } else { vec![] };
        c.push(h, pk, 1, &mine, 0);
    }
}

/// ⭐ **I/O row C2: `rescan` keeps the seed, the award keys and the outbox, and rebuilds the notes from the node.** What a node's INCLUDED answer recorded as
/// spent stays, so a note found again is still not coins; the default city stays too.
#[test]
fn rescan_keeps_the_seed_the_award_keys_and_the_outbox() {
    let mut w = wallet("rescan");
    let pk = w.keys.address().pk;
    let chain = thirty(&mut w.h, &pk);
    let mut node = Node::new(&mut w.h, chain);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the first scan");
    let (c, award_pk) = ([0xC1u8; 32], [0xA1u8; 32]);
    w.store.record_award(&c, &award_pk).unwrap();
    w.store.set_default_city(6).unwrap();
    let spent = [0x42u8; 32];
    w.store.mark_spent(&spent).unwrap();
    let outbox = w.store.path().parent().unwrap().join("outbox");
    std::fs::create_dir_all(&outbox).unwrap();
    std::fs::write(outbox.join("p.agcpay"), b"a payment, kept").unwrap();
    let (entropy, held) = (w.store.entropy().unwrap().to_vec(), w.store.notes().unwrap());
    assert!(!held.is_empty());

    let r = w.store.rescan(0).unwrap();
    assert_eq!((r.notes_removed, r.from), (held.len(), 1));
    assert_eq!((w.store.last_scanned_height(), w.store.notes().unwrap().len(), w.store.has_tree()), (0, 0, false), "the view is forgotten");
    assert_eq!(w.store.entropy().unwrap().to_vec(), entropy, "the seed is kept");
    assert_eq!(w.store.awards().unwrap(), vec![(c, award_pk)], "the award keys are kept");
    assert_eq!(w.store.default_city(), Some(6));
    assert!(w.store.spent_nullifiers().contains(&"42".repeat(32)), "a final spend is kept");
    assert_eq!(std::fs::read(outbox.join("p.agcpay")).unwrap(), b"a payment, kept", "the outbox is not touched");
    // The same store, from disk, says the same; and the next scan rebuilds the view from the node.
    let p = w.store.path().to_path_buf();
    drop(w.store); // Story 18.5: one process holds a store at a time; the store is read back from disk
    w.store = Store::open(&p, "pw").unwrap();
    assert_eq!(w.store.last_scanned_height(), 0);
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the scan after the rescan");
    assert_eq!(report.blocks_scanned, 30);
    assert_eq!(w.store.notes().unwrap(), held);
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root));
    // `--from`: a start inside the window forgets only the blocks from there up (the notes found there are found again).
    let r = w.store.rescan(21).unwrap();
    assert_eq!(r.from, 21);
    assert_eq!(w.store.last_scanned_height(), 20);
    assert!(w.store.notes().unwrap().iter().all(|n| n.leaf_index.unwrap() < node.chain.blocks[20].first_index));
    // The tree above the start is forgotten with the blocks (the checked copy of block 30's tree is not put back): the checked height is at most 20.
    assert!(w.store.tree_verified_height().is_some_and(|v| v <= 20), "{:?}", w.store.tree_verified_height());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the scan from block 21");
    assert_eq!(w.store.notes().unwrap(), held);
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root));
}

/// `rescan --from` past what the journal can undo, with a checked tree above the start: the checked copy (block 2,130) is above the fork, so it is NOT
/// restored; the wallet goes to the genesis and scans again, and ends at the node's root.
#[test]
fn a_rescan_from_below_the_journal_never_restores_a_checked_tree_above_the_start() {
    let mut w = wallet("rescan-deep");
    let pk = w.keys.address().pk;
    let mut chain = thirty(&mut w.h, &pk);
    extend(&mut w.h, &mut chain, &pk, 2_100, 50);
    let mut node = Node::new(&mut w.h, chain);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("scan");
    assert_eq!(w.store.tree_verified_height(), Some(2_130));
    let r = w.store.rescan(100).unwrap();
    assert_eq!((w.store.last_scanned_height(), r.from, w.store.has_tree(), w.store.notes().unwrap().len()), (0, 1, false, 0));
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("scan again");
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root));
}

/// ⭐ **I/O row L1 (DR-20): one wrong leaf after more than a reorg window of blocks goes back to the last CHECKED root, never to the genesis.** The wallet
/// checked its tree at block 30; a node then serves 2,100 more blocks, one of them with a leaf the chain does not hold. The journal of block 31 is long gone
/// (the window is 2,000), so the checked copy of the tree is what the wallet goes back to: block 30's notes are kept and have paths, the notes found above it
/// are neither counted nor announced. NEGATIVE CONTROL: the same 2,100 blocks without the wrong leaf scan to the end and every note has a path.
#[test]
fn a_wrong_leaf_rolls_back_to_the_last_checked_root() {
    let mut w = wallet("wrong-leaf");
    let pk = w.keys.address().pk;
    let base = thirty(&mut w.h, &pk);
    let mut node = Node::new(&mut w.h, base.clone());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("checked at block 30");
    let held = w.store.notes().unwrap();
    assert_eq!(w.store.tree_verified_height(), Some(30));

    let mut long = base.clone();
    extend(&mut w.h, &mut long, &pk, 2_100, 50);
    let mut lying = long.clone();
    lying.serve_leaf = Some((1_999, 0, from_u64(0x4242)));
    let mut bad = Node::new(&mut w.h, long.clone());
    bad.chain = lying;
    let e = sync(&mut w.store, &w.key, &mut bad, &mut w.h).expect_err("the roots differ");
    match &e.error {
        ScanError::TreeMismatch { height, rolled_back_to } => assert_eq!((*height, *rolled_back_to), (2_130, 30), "{}", e.error),
        other => panic!("{other}"),
    }
    assert!(e.partial.found.is_empty(), "nothing above the checked block is announced: {:?}", e.partial.found);
    assert_eq!(w.store.last_scanned_height(), 30, "back to the last checked block, not to the genesis");
    assert_eq!(w.store.tree_verified_height(), Some(30));
    assert_eq!(w.store.notes().unwrap(), held, "the notes of the checked blocks are kept and counted; none of the rest");
    for n in &held {
        w.store.membership(&mut w.h, n.leaf_index.unwrap()).expect("a path from the checked tree");
    }
    // Negative control: the honest 2,100 blocks.
    let mut good = Node::new(&mut w.h, long);
    let report = sync(&mut w.store, &w.key, &mut good, &mut w.h).expect("the honest chain scans");
    assert_eq!(report.blocks_scanned, 2_100);
    assert_eq!(w.store.tree_verified_height(), Some(2_130));
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(good.root));
    assert_eq!(w.store.notes().unwrap().len(), held.len() + 42, "every 50th block of 31..=2130 pays the wallet");
    for n in w.store.notes().unwrap() {
        w.store.membership(&mut w.h, n.leaf_index.unwrap()).expect("a path");
    }
}

/// ⭐ **I/O row X1 (DR-20): a scan cut short counts and announces nothing it did not check, and the scan that resumes does both.**
#[test]
fn a_scan_cut_short_counts_no_unchecked_note_and_the_resumed_scan_announces_them() {
    let mut w = wallet("cut-short");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let mut node = Node::new(&mut w.h, chain);
    node.fail_from = Some(21);
    let e = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("the node stops answering at block 21");
    assert!(matches!(e.error, ScanError::Source(_)), "{}", e.error);
    assert_eq!(w.store.last_scanned_height(), 20, "the twenty blocks are committed");
    assert!(w.store.notes().unwrap().is_empty(), "but no note of an unchecked tree is counted");
    assert!(!w.store.unchecked_notes().unwrap().is_empty(), "they are kept, not lost");
    assert!(e.partial.found.is_empty() && !e.partial.messages().iter().any(|m| m.contains("Found a payment")), "and none is announced");
    assert!(matches!(w.store.membership(&mut w.h, 0), Err(StoreError::TreeUnchecked { .. })));
    // Resume: the rest is scanned, the root agrees, and now all ten notes are counted and announced (the first seven by this scan, from the earlier run).
    node.fail_from = None;
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the resumed scan");
    assert_eq!(report.blocks_scanned, 10);
    assert_eq!(w.store.notes().unwrap().len(), 10);
    assert_eq!(report.found.len(), 10, "{:?}", report.found);
    assert!(w.store.unchecked_notes().unwrap().is_empty());
}

// ---- Story 21.2 (D-835): a node cannot take a checked wallet back further than the chain reorganises; a store of another launch says so -------------------------

/// The node's rewind cap, written out and not read from the code under test.
const CAP: u64 = 1_440;

/// `base`'s first `keep` blocks, then another branch up to height `to`, one leaf a block, every 100th paying the wallet. `salt` (never 0) makes its hashes differ.
fn branch(h: &mut Hasher, base: &Chain, pk: &Field, keep: u64, to: u64, salt: u64) -> Chain {
    let mut c = base.keep(keep as usize);
    while (c.blocks.len() as u64) < to {
        let mine: Vec<usize> = if (c.blocks.len() + 1) % 100 == 0 { vec![0] } else { vec![] };
        c.push(h, pk, 1, &mine, salt);
    }
    c
}

/// The wallet closed and opened again from its file, as each run of the CLI does.
fn reopen(w: W) -> W {
    let W { h, keys, key, store } = w;
    let path = store.path().to_path_buf();
    drop(store); // one process holds a store at a time
    W { h, keys, key, store: Store::open(&path, "pw").unwrap() }
}

/// A wallet whose tree a node has checked at block `height` of a chain of one leaf a block.
fn checked_at(tag: &str, height: usize) -> (W, Chain) {
    let mut w = wallet(tag);
    let pk = w.keys.address().pk;
    let mut chain = Chain::default();
    extend(&mut w.h, &mut chain, &pk, height, 100);
    let mut node = Node::new(&mut w.h, chain.clone());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the honest scan");
    assert_eq!(w.store.tree_verified_height(), Some(height as u64));
    (w, chain)
}

/// The scan of `chain` stops by the one rule, and the wallet file is byte for byte what it was (every save draws a new nonce, so an equal file was not written).
fn assert_stops_and_changes_nothing(w: &mut W, chain: Chain, what: &str) {
    let file = std::fs::read(w.store.path()).unwrap();
    let (last, verified, notes) = (w.store.last_scanned_height(), w.store.tree_verified_height(), w.store.notes().unwrap());
    let (root, hashes) = (w.store.tree_root(&mut w.h).unwrap(), w.store.scanned_heights_desc());
    let tip = chain.blocks.len() as u64;
    let mut node = Node::new(&mut w.h, chain);
    let e = match sync(&mut w.store, &w.key, &mut node, &mut w.h) {
        Err(e) => e,
        Ok(r) => panic!("{what}: the scan did not stop: rolled back to {:?}, {} note(s) removed", r.rolled_back_to, r.notes_removed),
    };
    assert!(matches!(e.error, ScanError::Stranded { tip: t, last: l } if t == tip && l == last), "{what}: {}", e.error);
    let says = e.error.to_string();
    assert!(says.contains("your node, or the node you used before, followed another branch for more than a day"), "{what}: the likely cause: {says}");
    assert!(says.contains("Only `agc-wallet rescan --node HOST:PORT` goes further") && says.contains("nothing was changed"), "{what}: {says}");
    assert_eq!((e.partial.rolled_back_to, e.partial.notes_removed), (None, 0), "{what}");
    assert_eq!((w.store.last_scanned_height(), w.store.tree_verified_height()), (last, verified), "{what}: the scan height and the checked height");
    assert_eq!(w.store.notes().unwrap(), notes, "{what}: the notes");
    assert_eq!((w.store.tree_root(&mut w.h).unwrap(), w.store.scanned_heights_desc()), (root, hashes), "{what}: the tree and the hashes");
    assert!(std::fs::read(w.store.path()).unwrap() == file, "{what}: the wallet file was written");
}

/// ⭐ **I/O rows R2 to R5.** A wallet checked at block 1,500. A node that names other hashes from the block 1,441 below it stops the scan with nothing changed,
/// however long its branch; a node whose tip is below every recorded block gets the same stop, and one block more does not turn it into a wipe to the genesis.
/// Nor can the node walk the wallet down in steps: after a rollback of exactly the cap, one block deeper still stops, and a wrong leaf more than a journal's
/// window later goes back to the fork, not to the genesis. `rescan` goes further.
#[test]
fn a_node_naming_other_hashes_cannot_roll_a_checked_wallet_back_past_1440_blocks() {
    const H: u64 = 1_500;
    let (mut w, chain) = checked_at("21-2-deep", H as usize);
    let pk = w.keys.address().pk;
    let held = w.store.notes().unwrap();
    assert_eq!(held.len(), 15);

    // R2: one block deeper than the cap, at three lengths of the other branch.
    for to in [H - 700, H + 3, H + 400] {
        let other = branch(&mut w.h, &chain, &pk, H - CAP - 1, to, 7);
        assert_stops_and_changes_nothing(&mut w, other, &format!("R2, a branch to block {to}"));
    }
    // R3: a tip below every recorded block. R4: the same node one block longer, then longer again.
    for to in [0, 1, 2] {
        let other = branch(&mut w.h, &chain, &pk, 0, to, 8);
        assert_stops_and_changes_nothing(&mut w, other, &format!("R3/R4, another chain at tip {to}"));
    }
    for n in &held {
        w.store.membership(&mut w.h, n.leaf_index.unwrap()).expect("every path is still there");
    }
    // The honest node is still scanned.
    let mut honest = Node::new(&mut w.h, chain.clone());
    let r = sync(&mut w.store, &w.key, &mut honest, &mut w.h).expect("the honest node");
    assert_eq!((r.rolled_back_to, r.blocks_scanned), (None, 0));

    // The steps: exactly the cap is followed (to a short branch, which becomes the checked tree)...
    let short = branch(&mut w.h, &chain, &pk, H - CAP, H - CAP + 1, 9);
    let mut node = Node::new(&mut w.h, short);
    let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("a rollback of exactly the cap");
    assert_eq!((r.rolled_back_to, w.store.tree_verified_height()), (Some(H - CAP), Some(H - CAP + 1)));
    // ...and the next step down is measured from block 1,500, not from block 61, also by the next run of the wallet (the limit is in the file).
    let mut w = reopen(w);
    assert_eq!(w.store.highest_checked_height(), Some(H));
    let deeper = branch(&mut w.h, &chain, &pk, H - CAP - 1, H - CAP + 2, 10);
    assert_stops_and_changes_nothing(&mut w, deeper, "a second step down");

    // A rollback of the cap followed by 2,200 blocks of which one holds a leaf the chain does not have: back to the fork, never to the genesis.
    let (mut w2, chain2) = checked_at("21-2-deep-then-wrong-leaf", H as usize);
    let pk2 = w2.keys.address().pk;
    let long = branch(&mut w2.h, &chain2, &pk2, H - CAP, 2_260, 11);
    let mut lying = long.clone();
    lying.serve_leaf = Some((2_201, 0, from_u64(0x4242))); // a filler leaf: only the root check can see it
    let mut node = Node::new(&mut w2.h, long);
    node.chain = lying;
    let e = sync(&mut w2.store, &w2.key, &mut node, &mut w2.h).expect_err("the roots differ");
    match &e.error {
        ScanError::TreeMismatch { height, rolled_back_to } => assert_eq!((*height, *rolled_back_to), (2_260, H - CAP), "{}", e.error),
        other => panic!("{other}"),
    }
    assert!(w2.store.has_tree(), "not wiped to the genesis");
    assert_eq!(w2.store.last_scanned_height(), H - CAP);

    // Past the window's start too, where the hashes and the journal are pruned ones: the same edge.
    let (mut w3, chain3) = checked_at("21-2-deep-pruned", 2_100);
    let pk3 = w3.keys.address().pk;
    let other = branch(&mut w3.h, &chain3, &pk3, 2_100 - CAP - 1, 2_103, 13);
    assert_stops_and_changes_nothing(&mut w3, other, "one block past the cap, in the pruned window");

    // `rescan --from N` that keeps the tree also starts the limit again, from the checked block it leaves.
    let (mut w4, _) = checked_at("21-2-partial-rescan", H as usize);
    w4.store.rescan(101).unwrap();
    assert_eq!((w4.store.last_scanned_height(), w4.store.highest_checked_height()), (100, Some(100)));

    // The wallet's OWN rollback (a scan's rebuild; no cap) keeps the limit while it ends within the cap, and starts it again when it ends past it.
    let (mut w5, _) = checked_at("21-2-own-rollback", H as usize);
    w5.store.rollback_to(H - CAP).unwrap();
    assert_eq!((w5.store.last_scanned_height(), w5.store.highest_checked_height()), (H - CAP, Some(H)));
    w5.store.rollback_to(30).unwrap();
    assert_eq!((w5.store.last_scanned_height(), w5.store.highest_checked_height()), (30, Some(30)));

    // R5: `rescan` goes further, and scans again.
    let other = branch(&mut w.h, &chain, &pk, 0, 40, 12);
    w.store.rescan(0).unwrap();
    let mut node = Node::new(&mut w.h, other);
    let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the scan after a rescan");
    assert_eq!((r.blocks_scanned, w.store.tree_verified_height()), (40, Some(40)));
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root));
}

/// ⭐ **I/O row R1, the honest control:** a real reorganisation of 1 block, and of exactly 1,440, below a wallet checked at block 2,100 (past the window's start,
/// so the hashes and the journal are pruned ones) rolls back and rescans as before.
#[test]
fn story_21_2_a_real_reorganisation_of_1440_blocks_or_fewer_still_rolls_back() {
    const H: u64 = 2_100;
    for depth in [1, CAP] {
        let (mut w, chain) = checked_at(&format!("21-2-honest-{depth}"), H as usize);
        let pk = w.keys.address().pk;
        let fork = H - depth;
        let new = branch(&mut w.h, &chain, &pk, fork, H + 5, 7);
        let mut node = Node::new(&mut w.h, new.clone());
        let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap_or_else(|e| panic!("a reorganisation of {depth}: {e}"));
        assert_eq!((r.rolled_back_to, r.blocks_scanned), (Some(fork), H + 5 - fork), "depth {depth}");
        assert_eq!(w.store.tree_verified_height(), Some(H + 5));
        assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root));
        let notes = w.store.notes().unwrap();
        assert_eq!(notes.len(), 21, "every 100th block of 1..=2105 pays the wallet, on either branch");
        for n in &notes {
            let m = w.store.membership(&mut w.h, n.leaf_index.unwrap()).expect("a path");
            assert_eq!(root_through(&mut w.h, &n.commitment, &m).unwrap(), node.root);
        }
    }
}

/// ⭐ **I/O rows L1, L2 (DW-1059, DW-1213):** a store whose tree starts from another launch's first leaf, and a store whose tree has none, fail with one line that
/// names the cause and the command that re-seeds, with nothing changed; `rescan` then re-seeds. A young store, and one past the window where the journal no longer
/// reaches the genesis. NEGATIVE CONTROL: the re-seeded store, now this launch's, scans again without complaint.
#[test]
fn story_21_2_a_store_of_another_launch_says_so_and_how_to_reseed() {
    let this = agc_constants::agc_network_leaf(agc_constants::Network::LocalNet);
    for (tag, old_leaf, blocks) in [
        ("21-2-other-launch", Some(from_u64(0x01D1)), 30usize),
        ("21-2-other-launch-past-the-window", Some(from_u64(0x01D1)), 2_050),
        ("21-2-no-first-leaf", None, 30),
    ] {
        let mut w = wallet(tag);
        let pk = w.keys.address().pk;
        let mut old = Chain { genesis: old_leaf, ..Default::default() };
        extend(&mut w.h, &mut old, &pk, blocks, 10);
        let mut node = Node::new(&mut w.h, old);
        sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap_or_else(|e| panic!("{tag}, the old launch: {e}"));
        // One of the three also carries a public-only mark: the refusal must come before that rebuild's rollback, which would drop the tree and re-seed
        // the file without a word.
        if tag == "21-2-other-launch" {
            w.store.mark_public_only_from(1).unwrap();
        }

        // This launch's chain: its own first leaf and its own hashes.
        let mut new = Chain { genesis: Some(this), ..Default::default() };
        for k in 1..=40usize {
            let mine: Vec<usize> = if k % 10 == 0 { vec![0] } else { vec![] };
            new.push(&mut w.h, &pk, 1, &mine, 5);
        }
        let file = std::fs::read(w.store.path()).unwrap();
        let (last, notes) = (w.store.last_scanned_height(), w.store.notes().unwrap());
        for attempt in 1..=2 {
            let mut node = Node::new(&mut w.h, new.clone());
            let e = match sync(&mut w.store, &w.key, &mut node, &mut w.h) {
                Err(e) => e,
                Ok(r) => panic!("{tag}: the scan did not stop: rolled back to {:?}", r.rolled_back_to),
            };
            let says = e.error.to_string();
            assert!(says.contains("does not start from this launch's first leaf") && says.contains("another launch"), "{tag}, attempt {attempt}: {says}");
            assert!(says.contains("To re-seed it, run `agc-wallet rescan --node HOST:PORT`") && !says.contains('\n'), "{tag}: one line: {says}");
        }
        assert_eq!((w.store.last_scanned_height(), w.store.notes().unwrap()), (last, notes), "{tag}: nothing was removed");
        assert!(std::fs::read(w.store.path()).unwrap() == file, "{tag}: the wallet file was written");

        w.store.rescan(0).unwrap();
        let mut node = Node::new(&mut w.h, new);
        let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap_or_else(|e| panic!("{tag}, re-seeded: {e}"));
        assert_eq!((r.blocks_scanned, w.store.tree_verified_height()), (40, Some(40)), "{tag}");
        assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node.root), "{tag}");
        assert_eq!(w.store.notes().unwrap().len(), 4, "{tag}");
        let again = sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap_or_else(|e| panic!("{tag}, this launch's own store: {e}"));
        assert_eq!(again.blocks_scanned, 0);
    }
}

/// A source that serves no leaves and no root: a store it scans keeps no tree.
struct NoTree(Node);

impl ChainSource for NoTree {
    fn tip(&mut self) -> Result<Tip, SourceError> { self.0.tip() }
    fn block_meta(&mut self, h: u64) -> Result<BlockMeta, SourceError> { self.0.block_meta(h) }
    fn compact_outputs(&mut self, h: u64) -> Result<Vec<CompactOutput>, SourceError> { self.0.compact_outputs(h) }
    fn full_outputs(&mut self, h: u64, p: &[u32]) -> Result<Vec<FullOutput>, SourceError> { self.0.full_outputs(h, p) }
    fn public_notes(&mut self, h: u64) -> Result<Vec<PublicNote>, SourceError> { self.0.public_notes(h) }
}

/// ⭐ **I/O row H1, what the limit does NOT cover:** the blocks above the checked height (however many), a tree no node ever agreed with, and a store that keeps
/// no tree. Nothing below a checked block is lost in any of them. (A store with no recorded hashes is trusted as before: `tests/scan.rs`
/// `a_store_from_before_the_scan_still_opens`.)
#[test]
fn story_21_2_blocks_above_the_checked_height_and_a_store_with_nothing_checked_are_not_limited() {
    // Checked at 1,500, then a scan cut short 1,600 blocks further on: all 1,600 leave on a node's word.
    let (mut w, chain) = checked_at("21-2-above-checked", 1_500);
    let pk = w.keys.address().pk;
    let long = branch(&mut w.h, &chain, &pk, 1_500, 3_101, 7);
    let mut node = Node::new(&mut w.h, long);
    node.fail_from = Some(3_101);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("cut short");
    assert_eq!((w.store.last_scanned_height(), w.store.tree_verified_height(), w.store.highest_checked_height()), (3_100, Some(1_500), Some(1_500)));
    let other = branch(&mut w.h, &chain, &pk, 1_500, 1_510, 8);
    let mut node = Node::new(&mut w.h, other);
    let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("only unchecked blocks leave");
    assert_eq!((r.rolled_back_to, w.store.tree_verified_height()), (Some(1_500), Some(1_510)));

    // A tree never checked: the first scan was cut short, and another chain replaces all of it.
    let mut w = wallet("21-2-never-checked");
    let pk = w.keys.address().pk;
    let mut first = Chain::default();
    extend(&mut w.h, &mut first, &pk, 1_501, 100);
    let mut node = Node::new(&mut w.h, first);
    node.fail_from = Some(1_501);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("cut short");
    assert_eq!((w.store.last_scanned_height(), w.store.highest_checked_height()), (1_500, Some(0)));
    let other = branch(&mut w.h, &Chain::default(), &pk, 0, 20, 9);
    let mut node = Node::new(&mut w.h, other);
    let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("nothing was checked");
    assert_eq!((r.rolled_back_to, w.store.tree_verified_height()), (Some(0), Some(20)));

    // A store that keeps no tree (a source that serves no leaves): there is no checked height.
    let mut w = wallet("21-2-no-tree");
    let pk = w.keys.address().pk;
    for k in 1..=1_500u64 {
        w.store.apply_scanned_block(k, &from_u64(k), &[]).unwrap();
    }
    assert_eq!(w.store.highest_checked_height(), None);
    let other = branch(&mut w.h, &Chain::default(), &pk, 0, 20, 10);
    let mut node = NoTree(Node::new(&mut w.h, other));
    let r = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("no checked height, no limit");
    assert_eq!((r.rolled_back_to, w.store.last_scanned_height()), (Some(0), 20));
}

/// Rewrites the wallet's encrypted file with `edit` applied to its saved state, as an older build could have left it, and opens it again.
fn with_saved_state(w: W, edit: impl FnOnce(&mut serde_json::Value)) -> W {
    use argon2::{Algorithm, Argon2, Params, Version};
    use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, XChaCha20Poly1305, XNonce};
    use rand::RngCore;
    const HEADER: usize = 4 + 1 + 12 + 16 + 24;
    let W { h, keys, key, store } = w;
    let path = store.path().to_path_buf();
    drop(store); // one process holds a store at a time
    let bytes = std::fs::read(&path).unwrap();
    let u32_at = |o: usize| u32::from_le_bytes(bytes[o..o + 4].try_into().unwrap());
    let mut file_key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(u32_at(5), u32_at(9), u32_at(13), Some(32)).unwrap())
        .hash_password_into(b"pw", &bytes[17..33], &mut file_key)
        .unwrap();
    let cipher = XChaCha20Poly1305::new((&file_key).into());
    let plain = cipher.decrypt(XNonce::from_slice(&bytes[33..HEADER]), Payload { msg: &bytes[HEADER..], aad: &bytes[..HEADER] }).unwrap();
    let mut state: serde_json::Value = serde_json::from_slice(&plain).unwrap();
    edit(&mut state);
    let mut out = bytes[..HEADER].to_vec();
    rand::rngs::OsRng.fill_bytes(&mut out[33..HEADER]);
    let nonce: [u8; 24] = out[33..HEADER].try_into().unwrap();
    let ct = cipher.encrypt(XNonce::from_slice(&nonce), Payload { msg: &serde_json::to_vec(&state).unwrap(), aad: &out }).unwrap();
    out.extend_from_slice(&ct);
    std::fs::write(&path, out).unwrap();
    W { h, keys, key, store: Store::open(&path, "pw").unwrap() }
}

/// The wallet as a build before Story 21.2 saved it: no recorded first leaf, in the tree or its checked copy.
fn as_saved_before_the_record(w: W) -> W {
    with_saved_state(w, |state| {
        assert!(state["tree"].as_object_mut().unwrap().remove("first_leaf").is_some(), "this build records the leaf");
        if let Some(c) = state["checked_tree"].as_object_mut() {
            c.remove("first_leaf");
        }
    })
}

/// ⭐ **A file saved before this story** (no recorded first leaf). While its journal reaches the genesis the leaf is read from it and held against this
/// launch's, and recorded, so it is still known once the journal is pruned. Past that window the file cannot show it: it is not accused, and scans as before.
#[test]
fn story_21_2_a_file_saved_before_the_first_leaf_was_recorded_is_judged_by_its_journal() {
    let this = agc_constants::agc_network_leaf(agc_constants::Network::LocalNet);
    let other = from_u64(0x01D1);
    let mut w = wallet("21-2-old-file");
    let pk = w.keys.address().pk;
    let mut chain = Chain { genesis: Some(this), ..Default::default() };
    extend(&mut w.h, &mut chain, &pk, 30, 10);
    let mut node = Node::new(&mut w.h, chain.clone());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the first scan");

    let mut w = as_saved_before_the_record(w);
    assert!(w.store.tree_is_of_another_launch(&other), "read from the journal");
    // The scan on this launch goes on past the journal's window.
    extend(&mut w.h, &mut chain, &pk, 2_020, 100);
    let mut node = Node::new(&mut w.h, chain.clone());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("an old file of this launch scans on");
    let mut w = reopen(w);
    assert!(w.store.tree_is_of_another_launch(&other), "the scan recorded the leaf: still known with the journal pruned");
    assert!(!w.store.tree_is_of_another_launch(&this));

    // The same file as an old build left it, its journal now pruned: the leaf cannot be told.
    let mut w = as_saved_before_the_record(w);
    assert!(!w.store.tree_is_of_another_launch(&other), "what cannot be told is not accused");
    let mut node = Node::new(&mut w.h, chain);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("and it is scanned as before");
}

/// ⭐ **A root is one node's word too.** An older file with no checked copy of its tree, 2,200 blocks past the checked block (further than the journal
/// reaches), meets a wrong leaf: the only way back would be the genesis, so the scan stops and keeps the tree and what a node had checked.
#[test]
fn story_21_2_a_wrong_root_cannot_take_a_file_with_no_checked_copy_back_to_the_genesis() {
    const H: u64 = 1_500;
    let (w, chain) = checked_at("21-2-no-checked-copy", H as usize);
    let mut w = with_saved_state(w, |state| {
        assert!(state["checked_tree"].is_object(), "this build keeps a checked copy");
        state["checked_tree"] = serde_json::Value::Null;
    });
    let pk = w.keys.address().pk;
    let long = branch(&mut w.h, &chain, &pk, H, H + 2_200, 7);
    let mut lying = long.clone();
    lying.serve_leaf = Some((H + 2_101, 0, from_u64(0x4242)));
    let mut node = Node::new(&mut w.h, long);
    node.chain = lying;
    let e = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect_err("the roots differ");
    assert!(matches!(e.error, ScanError::Stranded { .. }), "{}", e.error);
    assert!(w.store.has_tree(), "not wiped to the genesis");
    assert_eq!((w.store.last_scanned_height(), w.store.tree_verified_height(), w.store.highest_checked_height()), (H + 2_200, Some(H), Some(H)));
    assert_eq!(w.store.notes().unwrap().len(), 15, "the checked notes are still counted");
}

/// **Story 28.9:** a chain that was started again is short, below every block a long-scanned wallet still remembers. The refusal says another genesis, not that
/// the node is behind (a `rescan` would not help a wallet or node from before the reset). CONTROL: a short chain of the SAME genesis is still a lagging node.
#[test]
fn story_28_9_a_short_chain_of_another_genesis_is_not_called_a_lagging_node() {
    let this = agc_constants::agc_network_leaf(agc_constants::Network::LocalNet);
    let mut w = wallet("28-9-short");
    let pk = w.keys.address().pk;
    let mut old = Chain { genesis: Some(this), ..Default::default() };
    extend(&mut w.h, &mut old, &pk, 2_050, 500);
    let mut node = Node::new(&mut w.h, old.keep(2_050));
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the first scan");

    let mut lagging = Node::new(&mut w.h, old.keep(5));
    let e = sync(&mut w.store, &w.key, &mut lagging, &mut w.h).expect_err("behind");
    assert!(matches!(e.error, ScanError::Stranded { tip: 5, last: 2_050 }), "{}", e.error);

    let mut chain = old.keep(5);
    chain.blocks[0].prev = [9; 32];
    let mut other = Node::new(&mut w.h, chain);
    let e = sync(&mut w.store, &w.key, &mut other, &mut w.h).expect_err("another genesis");
    assert!(matches!(e.error, ScanError::WrongGenesis { .. }), "{}", e.error);
    assert!(e.error.to_string().contains("test network was reset"), "{}", e.error);
    assert_eq!((w.store.last_scanned_height(), w.store.notes().unwrap().len()), (2_050, 4), "nothing was changed");
}

// ---- Story 21.19 (D-835): a spend is a mark at a height, and a rollback below it undoes it ------------------------------------------------------------------

/// The public note of block `k` of `chain` (one of this wallet's).
fn note_in(chain: &Chain, k: usize) -> Note {
    chain.blocks[k - 1].public.iter().flatten().next().cloned().unwrap_or_else(|| panic!("block {k} holds a note"))
}

/// Whether `n` is held, counted as unspent, and has a path in the wallet's tree that leads to `root`.
fn spendable_under(w: &mut W, n: &Note, root: Field) -> bool {
    let sk = *w.keys.spend_key();
    let counted = w.store.unspent_notes(&mut w.h, &sk).unwrap().iter().any(|x| x.commitment == n.commitment);
    let path = w.store.membership(&mut w.h, n.leaf_index.unwrap());
    counted && path.is_ok_and(|m| m.root == root && root_through(&mut w.h, &n.commitment, &m).unwrap() == root)
}

/// ⭐ **Story 21.19, I/O row N2.** Block 20 lists the nullifier of the wallet's note of block 4, and block 32 that of a note paid to a bound AWARD key in
/// block 31 (its nullifier is under the award's own secret). Each is marked spent at that height and its path goes. (a) A rollback below the height
/// un-spends the note AND gives its path back, exact for the tree at the fork; the rescan marks it again. (b) A real reorganisation onto a branch without
/// the spend leaves the note spendable with a path under the new branch's root; one that shows it later marks it at the later height. (c) A node that lists
/// a spend in blocks whose root does not match takes nothing: the checked note keeps its path. CONTROL: a firm mark, which has no height, survives every one.
#[test]
fn story_21_19_a_rollback_below_the_spends_height_unspends_the_note() {
    let mut w = wallet("spend-height");
    let pk = w.keys.address().pk;
    let entropy = w.store.entropy().unwrap();
    let c = from_u64(0xC0DE);
    let award_pk = Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c, &mut w.h).unwrap();
    w.store.record_award(&c, &award_pk).unwrap();
    w.key = ScanKey::from_keys(&w.keys).unwrap().with_award_pks([award_pk]);

    let quiet = thirty(&mut w.h, &pk);
    let mine = note_in(&quiet, 4);
    let nf = mine.nullifier(&mut w.h, w.keys.spend_key()).unwrap();
    let mut chain = quiet.clone();
    chain.blocks[19].nullifiers = vec![nf];
    chain.push(&mut w.h, &award_pk, 1, &[0], 0);
    let award = note_in(&chain, 31);
    let award_sk = Keys::award_secret(&entropy, agc_constants::Network::LocalNet, &c).unwrap();
    let award_nf = award.nullifier(&mut w.h, &award_sk).unwrap();
    chain.push(&mut w.h, &pk, 1, &[], 0);
    chain.blocks[31].nullifiers = vec![award_nf];

    // A firm mark, the control throughout.
    let firm = [0x77u8; 32];
    w.store.mark_spent(&firm).unwrap();

    let mut node = Node::new(&mut w.h, chain.clone());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the scan");
    assert_eq!((w.store.spend_mark(&nf), w.store.spend_mark(&award_nf)), (Some(SpendMark::At(20)), Some(SpendMark::At(32))));
    assert!(!spendable_under(&mut w, &mine, node.root));
    assert!(matches!(w.store.membership(&mut w.h, mine.leaf_index.unwrap()), Err(StoreError::NoPathForNote(_))), "the spent note's path is freed");
    assert!(matches!(w.store.membership(&mut w.h, award.leaf_index.unwrap()), Err(StoreError::NoPathForNote(_))), "and the swept award's");
    assert_eq!(w.store.without_path_count(), 0, "a spent note is not one held without a path");

    // (a) Below the second spend only, then below both. Saved and reopened, as each run of the CLI does.
    w.store.rollback_to(31).unwrap();
    assert_eq!((w.store.spend_mark(&nf), w.store.spend_mark(&award_nf)), (Some(SpendMark::At(20)), None), "only the mark above the fork is undone");
    let root_31 = chain.keep(31).root(&mut w.h);
    let m = w.store.membership(&mut w.h, award.leaf_index.unwrap()).expect("the award note's path is back");
    assert_eq!(root_through(&mut w.h, &award.commitment, &m).unwrap(), root_31);
    let mut w = reopen(w);
    w.store.rollback_to(19).unwrap();
    let root_19 = chain.keep(19).root(&mut w.h);
    assert_eq!(w.store.spend_mark(&nf), None);
    assert!(spendable_under(&mut w, &mine, root_19), "unspent again, with a path that is exact for the tree at the fork");
    assert_eq!(w.store.spend_mark(&firm), Some(SpendMark::Firm));
    let mut node = Node::new(&mut w.h, chain.clone());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the rescan");
    assert_eq!((w.store.spend_mark(&nf), w.store.spend_mark(&award_nf)), (Some(SpendMark::At(20)), Some(SpendMark::At(32))), "the chain shows them: marked again");

    // (b) A reorganisation from block 15: first a longer branch with no spend, then one from there that spends the note at block 40.
    let other = branch(&mut w.h, &quiet.keep(15), &pk, 15, 36, 7);
    let mut node = Node::new(&mut w.h, other.clone());
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the reorganisation");
    assert_eq!(report.rolled_back_to, Some(15));
    assert_eq!((w.store.spend_mark(&nf), w.store.spend_mark(&award_nf)), (None, None));
    assert!(spendable_under(&mut w, &mine, node.root), "on the new chain the note was never spent");
    let mut later = branch(&mut w.h, &other, &pk, 36, 42, 7);
    later.blocks[39].nullifiers = vec![nf];

    // (c) First the same blocks from a node whose root does not match: they are refused whole, the mark with them, and the checked note keeps its path.
    let root_36 = other.root(&mut w.h);
    let mut lying = Node::new(&mut w.h, later.clone());
    lying.root = from_u64(1);
    let e = sync(&mut w.store, &w.key, &mut lying, &mut w.h).expect_err("the roots differ");
    assert!(matches!(e.error, ScanError::TreeMismatch { rolled_back_to: 36, .. }), "{}", e.error);
    assert_eq!(w.store.spend_mark(&nf), None);
    assert!(spendable_under(&mut w, &mine, root_36), "blocks that pass no root check take no checked note's path");

    let mut node = Node::new(&mut w.h, later);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).expect("the honest later blocks");
    assert_eq!(w.store.spend_mark(&nf), Some(SpendMark::At(40)), "marked at the height that shows it on this chain");
    w.store.rescan(0).unwrap();
    assert_eq!((w.store.spend_mark(&nf), w.store.spend_mark(&firm)), (None, Some(SpendMark::Firm)), "a rescan from the start is a rollback: the scan learns the spends again");
}

/// ⭐ **I/O row N8: a wallet file from before this story.** It holds firm marks with no height (a node's "included" word made them) and nothing about which
/// blocks it read spends in. It opens, the marks stand, `scan` and the store say which blocks were never read for spends, a rollback and a chain that later
/// lists the same nullifier leave a firm mark firm, and a rescan from the start reads those blocks again.
#[test]
fn story_21_19_a_store_from_before_keeps_its_firm_marks_and_says_what_it_did_not_read() {
    // Story 21.9: the file from before has no payment records either, and opens.
    let mut w = wallet("before-21-19");
    let chain = thirty(&mut w.h, &w.keys.address().pk);
    let mut node = Node::new(&mut w.h, chain.clone());
    sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap();
    let spent = note_in(&chain, 4);
    let nf = spent.nullifier(&mut w.h, w.keys.spend_key()).unwrap();
    w.store.mark_spent(&nf).unwrap();
    let mut w = with_saved_state(w, |state| {
        let state = state.as_object_mut().unwrap();
        assert!(state.remove("spends_unread_through").is_some(), "this build records it");
        state.remove("spent_heights");
        assert!(state.remove("payments_included").is_some() && state.remove("payments_superseded").is_some(), "this build records them");
    });
    assert_eq!((w.store.spend_mark(&nf), w.store.spends_unread_through()), (Some(SpendMark::Firm), 30), "the mark survives; blocks to 30 were not read");
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap();
    assert!(report.messages().iter().any(|m| m.contains("scanned blocks up to 30 before it read") && m.contains("agc-wallet rescan")), "{:?}", report.messages());
    // The chain lists the same nullifier in a later block: the firm mark stays firm, so no rollback can un-spend the note.
    let mut longer = chain.clone();
    longer.push(&mut w.h, &w.keys.address().pk, 1, &[], 0);
    longer.blocks[30].nullifiers = vec![nf];
    let mut node = Node::new(&mut w.h, longer);
    sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap();
    w.store.rollback_to(20).unwrap();
    assert_eq!((w.store.spend_mark(&nf), w.store.spends_unread_through()), (Some(SpendMark::Firm), 20));
    w.store.rescan(0).unwrap();
    assert_eq!(w.store.spends_unread_through(), 0);
    let report = sync(&mut w.store, &w.key, &mut node, &mut w.h).unwrap();
    assert!(report.messages().iter().all(|m| !m.contains("before it read")), "{:?}", report.messages());
    assert_eq!(w.store.spend_mark(&nf), Some(SpendMark::Firm), "a spent mark is never silently taken back");
}
