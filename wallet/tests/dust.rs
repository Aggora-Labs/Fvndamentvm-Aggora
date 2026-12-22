//! Story 18.6 (DR-11, D-828): **dust cannot grow a wallet without bound.** A note worth less than one payment's fee (`send::fee_for_size(wire_size())`) is kept in a
//! list with no Merkle path, apart from the balance, and the store is saved every K blocks (`store::SAVE_EVERY_BLOCKS`), not every block.
//!
//! The source is scripted (public notes to this wallet, one per block, with the leaves and the node's note root), so the tests run the wallet's real scan and
//! tree check. The 10,000-note script against the real binary is in `hostile_node.rs`; the exact-change payment is in `send.rs`. Run: `cargo test --release --test dust`.
use std::collections::BTreeMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::PathBuf;

use sha2::{Digest, Sha256};
use wallet::enc::ScanKey;
use wallet::hash::{from_u64, tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, PublicNote, SourceError, Tip};
use wallet::send::{fee_for_size, wire_size, TREE_DEPTH};
use wallet::store::{Kdf, SpendMark, Store, StoreError, MAX_PATHED_NOTES, SAVE_EVERY_BLOCKS, WRITE_PER_BLOCK_BOUND};

fn fee() -> u64 {
    fee_for_size(wire_size())
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-dust-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The README 3.3 fold by hand (the oracle; not the wallet's tree).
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
    level[0]
}

/// A chain of `amounts.len()` blocks, block `k` holding ONE public note of `amounts[k-1]` paid to `pk` at leaf `k - 1`; the node's root is the real fold of every leaf.
#[derive(Clone)]
struct Chain {
    notes: Vec<Note>,
    hashes: Vec<Field>,
    root: Field,
    /// A panic here is a crash: the process dies at this block, before the wallet's scan returns (and so before any flush).
    crash_at: Option<u64>,
    /// An error here is a node that stops answering: the scan ends at this block and returns what it has.
    fail_at: Option<u64>,
    /// Story 21.19: the nullifiers block `k` lists.
    spends: BTreeMap<u64, Vec<Field>>,
}

fn chain(h: &mut Hasher, pk: Field, amounts: &[u64]) -> Chain {
    let notes: Vec<Note> = amounts
        .iter()
        .enumerate()
        .map(|(i, a)| Note { leaf_index: Some(i as u64), ..Note::new(h, pk, *a, from_u64(1_000 + i as u64), 0).unwrap() })
        .collect();
    let mut prev = [0u8; 32];
    let hashes = (1..=notes.len() as u64)
        .map(|k| {
            prev = Sha256::digest([&prev[..], &k.to_le_bytes()].concat()).into();
            prev
        })
        .collect();
    let leaves: Vec<Field> = notes.iter().map(|n| n.commitment).collect();
    let root = hand_root(h, &leaves);
    Chain { notes, hashes, root, crash_at: None, fail_at: None, spends: BTreeMap::new() }
}

impl ChainSource for Chain {
    fn tip(&mut self) -> Result<Tip, SourceError> {
        let n = self.notes.len() as u64;
        Ok(Tip { height: n, hash: if n == 0 { [0; 32] } else { self.hashes[n as usize - 1] } })
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        if self.crash_at == Some(height) {
            panic!("the process dies at block {height}");
        }
        if self.fail_at == Some(height) {
            return Err(SourceError(format!("the node stops answering at block {height}")));
        }
        let prev = if height == 1 { [0; 32] } else { self.hashes[height as usize - 2] };
        let epoch = wallet::view::epoch_of_height(self.network(), height);
        Ok(BlockMeta { height, hash: self.hashes[height as usize - 1], prev_hash: prev, epoch, first_index: height - 1, output_count: 1 })
    }
    fn compact_outputs(&mut self, _: u64) -> Result<Vec<CompactOutput>, SourceError> {
        // A public note's leaf: not encrypted, so it has no tag, no trailer and no slot, and the by-`pk` pass reads it.
        Ok(vec![CompactOutput { tag: [0u8; 4], trailer: None, encrypted: false, slot: 0 }])
    }
    fn full_outputs(&mut self, _: u64, _: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Ok(Vec::new())
    }
    fn block_nullifiers(&mut self, height: u64) -> Result<Vec<Field>, SourceError> {
        Ok(self.spends.get(&height).cloned().unwrap_or_default())
    }
    fn public_notes(&mut self, height: u64) -> Result<Vec<PublicNote>, SourceError> {
        let n = &self.notes[height as usize - 1];
        Ok(vec![PublicNote { leaf_index: height - 1, pk: n.pk, amount: n.amount, r: n.r, stamp: n.stamp, commitment: n.commitment }])
    }
    fn serves_tree(&self) -> bool {
        true
    }
    fn block_leaves(&mut self, height: u64) -> Result<Option<Vec<Field>>, SourceError> {
        Ok(Some(vec![self.notes[height as usize - 1].commitment]))
    }
    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        Ok(Some(self.root))
    }
}

struct World {
    h: Hasher,
    key: ScanKey,
    pk: Field,
    /// The spend key, to record a note as spent.
    sk: Field,
    entropy: Vec<u8>,
    path: PathBuf,
    store: Store,
}

fn world(name: &str) -> World {
    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let path = tmp(name).join("w.agcw");
    let store = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, me.address(), true).unwrap();
    World { h, key: ScanKey::from_keys(&me).unwrap(), pk: me.address().pk, sk: *me.spend_key(), entropy: entropy.to_vec(), path, store }
}

/// ⭐ **I/O rows D1, D2 (and the tree rule of the story's boundaries).** A note worth one base unit less than a fee is dust: kept, listed (count and total), NOT in
/// the balance, with NO path in the tree. A note worth exactly the fee is not (negative control: it has its path and is counted). Both took their leaf, so
/// the wallet's root still equals the node's, which the scan checks at the tip.
#[test]
fn a_note_worth_less_than_a_fee_is_kept_without_a_merkle_path() {
    let mut w = world("dust-path");
    let f = fee();
    let c = chain(&mut w.h, w.pk, &[f - 1, f, f + 1_000_000]);
    let node_root = c.root;
    let mut src = c.clone();
    let rep = sync(&mut w.store, &w.key, &mut src, &mut w.h).unwrap();
    assert_eq!(rep.blocks_scanned, 3);
    // The tree took every leaf (the root is the node's) and the scan checked it.
    assert_eq!(w.store.tree_root(&mut w.h).unwrap(), Some(node_root), "a dust note's leaf is in the tree: the root depends on every leaf");
    assert_eq!(w.store.tree_verified_height(), Some(3));
    // D1: the dust is kept apart, with no path.
    assert_eq!(w.store.dust_summary(), (1, u128::from(f - 1)));
    assert_eq!(w.store.dust_notes().unwrap().len(), 1);
    assert!(matches!(w.store.membership(&mut w.h, 0), Err(StoreError::NoPathForNote(0))), "no Merkle path is kept for a dust note");
    // D2: exactly the fee is NOT dust: counted, and it has a path that folds to the node's root.
    let counted = w.store.notes().unwrap();
    assert_eq!(counted.iter().map(|n| n.amount).collect::<Vec<_>>(), vec![f, f + 1_000_000]);
    for i in [1u64, 2] {
        let m = w.store.membership(&mut w.h, i).expect("a note that is not dust has its path");
        assert_eq!(wallet::send::root_through(&mut w.h, &c.notes[i as usize].commitment, &m).unwrap(), node_root);
    }
    // The dust is the user's money: it survives a reopen, and a rollback below its block removes it with the block (like any note).
    let path = w.path.clone();
    drop(w.store);
    let mut s = Store::open(&path, "pw").unwrap();
    assert_eq!(s.dust_summary(), (1, u128::from(f - 1)), "a saved dust list is read back");
    s.rollback_to(0).unwrap();
    assert_eq!(s.dust_summary(), (0, 0));
}

/// A fee price that moved: a held dust note worth at least a fee at the price of the day is counted so the wallet can say a rescan will give it a path; at the
/// price it was found at it is not.
#[test]
fn a_dust_note_that_a_lower_fee_would_cover_is_counted_for_a_rescan() {
    let mut w = world("dust-price");
    let f = fee();
    let mut src = chain(&mut w.h, w.pk, &[f - 1]);
    sync(&mut w.store, &w.key, &mut src, &mut w.h).unwrap();
    assert_eq!(w.store.dust_now_spendable(f), 0, "at today's fee it is dust");
    assert_eq!(w.store.dust_now_spendable(f - 1), 1, "at a lower fee it would not be");
    // `rescan` forgets the blocks and the next scan classifies it by the fee then in force.
    w.store.rescan(0).unwrap();
    assert_eq!(w.store.dust_summary(), (0, 0));
    sync(&mut w.store, &w.key, &mut src, &mut w.h).unwrap();
    assert_eq!(w.store.dust_summary(), (1, u128::from(f - 1)), "found again as dust: the fee is unchanged");
}

/// ⭐ **I/O rows S2, S3: the store is saved every K blocks and a crash between saves loses nothing a rescan cannot rebuild, and no spent mark.** The "crash" is a
/// panic in the source with the store dropped, so nothing flushes it. K is `SAVE_EVERY_BLOCKS`.
#[test]
fn the_store_is_saved_every_k_blocks_and_a_crash_between_saves_loses_nothing() {
    let k = SAVE_EVERY_BLOCKS;
    let mut w = world("crash");
    let big = 2_000_000u64;
    let c = chain(&mut w.h, w.pk, &vec![big; 260]);
    let all = c.clone();
    let mut first = c.clone();
    first.notes.truncate(130);
    first.hashes.truncate(130);
    first.root = hand_root(&mut w.h, &first.notes.iter().map(|n| n.commitment).collect::<Vec<_>>());
    // A first scan to block 130 ends with a flush: 130 is on disk although K = 100.
    sync(&mut w.store, &w.key, &mut first, &mut w.h).unwrap();
    let path = w.path.clone();
    assert_eq!(on_disk(&path).last_scanned_height(), 130, "a scan that ends saves what it has, however few blocks it holds");
    // A spent mark is saved AT ONCE, never deferred.
    let spent = [0x5Au8; 32];
    w.store.mark_spent(&spent).unwrap();
    // The scan resumes to the chain's tip of 260 and the process dies at block 215 (85 blocks in: a save is owed at 100).
    let mut crashing = all.clone();
    crashing.crash_at = Some(215);
    let before = w.store.bytes_written();
    let died = catch_unwind(AssertUnwindSafe(|| sync(&mut w.store, &w.key, &mut crashing, &mut w.h)));
    assert!(died.is_err(), "the source's panic is the crash");
    assert_eq!(w.store.bytes_written(), before, "85 blocks, K = {k}: nothing at all was written between the saves");
    drop(w.store);
    let mut s = Store::open(&path, "pw").unwrap();
    assert_eq!(s.last_scanned_height(), 130, "the wallet is back at its last save");
    assert!(214 - s.last_scanned_height() <= k, "the blocks held only in memory at the crash were at most K");
    assert!(s.spent_nullifiers().contains(&hex(&spent)), "no spent mark was lost");
    // It is consistent: the tree is the node's at 130 and the next scan finishes the chain with no duplicate and no gap.
    let mut fin = all.clone();
    let rep = sync(&mut s, &w.key, &mut fin, &mut w.h).unwrap();
    assert_eq!(rep.blocks_scanned, 130);
    assert_eq!(s.last_scanned_height(), 260);
    assert_eq!(s.tree_root(&mut w.h).unwrap(), Some(all.root));
    assert_eq!(s.notes().unwrap().len(), 260, "every note once");
    assert!(s.spent_nullifiers().contains(&hex(&spent)));
    // A crash BEFORE any save loses at most K blocks: a fresh wallet, a crash at block 99, reopened at 0.
    let mut w2 = world("crash-early");
    let mut c2 = all.clone();
    c2.crash_at = Some(99);
    let _ = catch_unwind(AssertUnwindSafe(|| sync(&mut w2.store, &w2.key, &mut c2, &mut w2.h)));
    let p2 = w2.path.clone();
    drop(w2.store);
    assert_eq!(Store::open(&p2, "pw").unwrap().last_scanned_height(), 0, "98 blocks held only in memory died with the process, and a rescan rebuilds them");
}

/// The write per block, by the bytes the store reports: the same 250 notes scanned with a save every block and with a save every K.
#[test]
fn a_save_every_k_blocks_writes_about_a_hundredth_of_a_save_every_block() {
    let mut w = world("bytes-k");
    let c = chain(&mut w.h, w.pk, &vec![2_000_000u64; 250]);
    let mut every = world("bytes-1");
    // A direct caller saves every block (the default); `sync` saves every K.
    for (i, n) in c.notes.iter().enumerate() {
        let leaves = [n.commitment];
        every.store.apply_scanned_block_with_tree(&mut every.h, i as u64 + 1, &c.hashes[i], std::slice::from_ref(n), i as u64, &leaves, None).unwrap();
    }
    let mut src = c.clone();
    sync(&mut w.store, &w.key, &mut src, &mut w.h).unwrap();
    let (a, b) = (every.store.bytes_written(), w.store.bytes_written());
    assert!(b * 20 < a, "a save every {SAVE_EVERY_BLOCKS} blocks wrote {b} bytes, a save every block {a}");
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Opens a COPY of the wallet file (the live store holds the lock), to read what is on disk.
fn on_disk(path: &std::path::Path) -> Store {
    let copy = path.with_extension("copy");
    std::fs::copy(path, &copy).unwrap();
    Store::open(&copy, "pw").unwrap()
}

// ---- Story 21.22 (D-835): the bound for every note size ------------------------------------------------------------------------------------------------------

/// The leaves of `chain` the store has a path for; each of those paths is checked to lead to the node's root.
fn paths_of(h: &mut Hasher, s: &Store, c: &Chain) -> Vec<u64> {
    let mut out = Vec::new();
    for (i, n) in c.notes.iter().enumerate() {
        match s.membership(h, i as u64) {
            Ok(m) => {
                assert_eq!(wallet::send::root_through(h, &n.commitment, &m).unwrap(), c.root, "the path of leaf {i} leads to the node's root");
                out.push(i as u64);
            },
            Err(StoreError::NoPathForNote(_)) => {},
            Err(e) => panic!("leaf {i}: {e}"),
        }
    }
    out
}

/// Every commitment the store holds that is not dust, with a path or without (spent ones included).
fn held(s: &Store) -> Vec<Field> {
    let mut v: Vec<Field> = s.notes().unwrap().iter().chain(s.notes_without_path().unwrap().iter()).map(|n| n.commitment).collect();
    v.sort();
    v
}

/// ⭐ **I/O rows B2 and B3.** With every path taken by small notes, a large honest note takes one from the smallest, latest first; small notes after it never
/// take it back, and an equal note takes none. A note without a path is kept whole, left out of the balance and of what a payment picks from, and gets a path
/// by the stated step (spend notes that have one, record it, rescan). A restore from the seed loses none. A mark on a node's "superseded" word, taken back by
/// `rescan`, leaves its note held and last in line for a path.
#[test]
fn story_21_22_large_notes_keep_the_paths_and_a_note_without_one_is_spendable_after_a_spend_and_a_rescan() {
    let max = MAX_PATHED_NOTES as u64;
    let mut w = world("bound");
    let f = fee();
    let big = 1_000_000 * f;
    let mut amounts = vec![f; MAX_PATHED_NOTES];
    amounts.push(big); // leaf `max`
    amounts.extend([f; 5]); // leaves max + 1 ..= max + 5
    let c = chain(&mut w.h, w.pk, &amounts);
    let mut src = c.clone();
    let rep = sync(&mut w.store, &w.key, &mut src, &mut w.h).unwrap();
    assert_eq!(rep.held_without_path, 6);
    assert!(rep.messages().iter().any(|m| m.contains("6 note(s) are held without one now")), "{:?}", rep.messages().last());
    // Reopened: what follows is what the file holds.
    drop(w.store);
    let mut s = Store::open(&w.path, "pw").unwrap();
    let want: Vec<u64> = (0..max - 1).chain([max]).collect();
    assert_eq!(paths_of(&mut w.h, &s, &c), want, "the large note has a path; the latest of the small ones gave its up; the five after it got none");
    assert_eq!((s.notes().unwrap().len(), s.without_path_count()), (MAX_PATHED_NOTES, 6));
    let all = held(&s);
    assert_eq!(all.len(), amounts.len(), "every note is held");
    assert_eq!(s.unspent_without_path(&mut w.h, &[w.sk]).unwrap().len(), 6);
    assert!(s.unspent_notes(&mut w.h, &w.sk).unwrap().iter().all(|n| n.leaf_index.is_some_and(|i| want.contains(&i))), "a payment picks only from notes with a path");
    // The same chain, restored from the seed into a new file: the same notes, the same paths.
    let again = tmp("bound-restore-seed").join("w.agcw");
    let keys = Keys::from_entropy(&w.entropy, agc_constants::Network::LocalNet, &mut w.h).unwrap();
    let mut r = Store::create(&again, "pw", Kdf::TESTING, &w.entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    sync(&mut r, &w.key, &mut c.clone(), &mut w.h).unwrap();
    assert_eq!((held(&r), paths_of(&mut w.h, &r, &c)), (all.clone(), want.clone()));
    // The stated step: two notes with a path are spent and recorded; then a rescan.
    for i in [0usize, 1] {
        let nf = c.notes[i].nullifier(&mut w.h, &w.sk).unwrap();
        s.mark_spent(&nf).unwrap();
    }
    assert_eq!(s.prune_spent_paths(&mut w.h, &[w.sk]).unwrap(), 2);
    s.rescan(0).unwrap();
    sync(&mut s, &w.key, &mut c.clone(), &mut w.h).unwrap();
    let want: Vec<u64> = (2..=max + 1).collect();
    assert_eq!(paths_of(&mut w.h, &s, &c), want, "leaves {} and {} had no path and have one now", max - 1, max + 1);
    assert_eq!(s.without_path_count(), 4);
    assert_eq!(held(&s), all, "no note was lost on the rescan");
    assert_eq!(s.unspent_notes(&mut w.h, &w.sk).unwrap().len(), MAX_PATHED_NOTES);
    // The large note is marked on a node's word that another payment of it was mined, and `rescan` takes the mark back: the note is held and counted as
    // the user's again, and ranks last for a path, so a node's claim never keeps one from a note nobody doubted.
    let nf = c.notes[MAX_PATHED_NOTES].nullifier(&mut w.h, &w.sk).unwrap();
    s.mark_superseded(&nf).unwrap();
    s.prune_spent_paths(&mut w.h, &[w.sk]).unwrap();
    // First a rescan from ABOVE its block: it is not found again, and it is not counted as a note with a path, which it no longer has.
    s.rescan(max + 3).unwrap();
    sync(&mut s, &w.key, &mut c.clone(), &mut w.h).unwrap();
    assert!(s.notes().unwrap().iter().all(|n| n.commitment != c.notes[MAX_PATHED_NOTES].commitment), "a note with no path is not in the balance");
    assert!(s.unspent_without_path(&mut w.h, &[w.sk]).unwrap().iter().any(|n| n.amount == big), "it is said apart, not lost");
    // Then a whole rescan: 516 unspent notes for 512 paths, and it is the doubted one that waits.
    s.rescan(0).unwrap();
    sync(&mut s, &w.key, &mut c.clone(), &mut w.h).unwrap();
    assert!(!paths_of(&mut w.h, &s, &c).contains(&max));
    assert_eq!(held(&s), all);
}

/// ⭐ **I/O row D1: a commitment served again, among many notes, is reported as a duplicate, in time that does not grow with the notes held.** The same block
/// (1,000 held commitments and 1,000 new ones) is timed on a store of 1,000 notes and on one of 100,000; the best of five of each. Before Story 21.22 every
/// found note was compared with every held one, and the whole state was copied once a block.
#[test]
fn story_21_22_the_duplicate_check_does_not_grow_with_the_notes_held() {
    fn best_block(held: u64) -> std::time::Duration {
        let mut w = world(&format!("dup-{held}"));
        // No save in the timed part: a save is the whole file, by design.
        w.store.set_save_every(u64::MAX);
        let pk = w.pk;
        let note = move |i: u64| Note { pk, amount: 2_000_000, r: from_u64(i), stamp: 0, commitment: Sha256::digest(i.to_le_bytes()).into(), leaf_index: None };
        let first: Vec<Note> = (0..held).map(note).collect();
        assert_eq!(w.store.apply_scanned_block(1, &[1; 32], &first).unwrap().added as u64, held);
        let mut best = std::time::Duration::MAX;
        // Block 2 is not timed: it may build what the later ones look up.
        for k in 0..6u64 {
            let again = (0..1_000).map(|i| note(i * (held / 1_000)));
            let new = (0..1_000).map(|i| note(held + k * 1_000 + i));
            let found: Vec<Note> = again.chain(new).collect();
            let t = std::time::Instant::now();
            let applied = w.store.apply_scanned_block(2 + k, &[2 + k as u8; 32], &found).unwrap();
            let took = t.elapsed();
            assert_eq!((applied.duplicates.len(), applied.added), (1_000, 1_000), "every commitment served again is a duplicate, every new one is not");
            assert_eq!(applied.duplicates, found[..1_000].iter().map(|n| n.commitment).collect::<Vec<_>>());
            if k > 0 {
                best = best.min(took);
            }
        }
        best
    }
    let (small, large) = (best_block(1_000), best_block(100_000));
    eprintln!("[21.22] a block of 2,000 notes: {small:?} with 1,000 held, {large:?} with 100,000 held");
    assert!(large < small * 4 + std::time::Duration::from_millis(40), "a block took {large:?} with 100,000 notes held against {small:?} with 1,000");
}

/// ⭐ **I/O row B1 past the point where every K blocks is enough:** notes without a path still cost their records, and a file larger than K times the bound is
/// saved less often, so a scan's write per block stays under the bound however many notes arrive. One more write of the file ends the scan.
#[test]
fn story_21_22_the_write_per_block_stays_under_the_bound_however_large_the_file_grows() {
    const BLOCKS: u64 = 1_000;
    const PER_BLOCK: u64 = 40;
    let mut w = world("bytes-large");
    w.store.set_save_every(SAVE_EVERY_BLOCKS);
    let pk = w.pk;
    let before = w.store.bytes_written();
    for b in 0..BLOCKS {
        let found: Vec<Note> = (b * PER_BLOCK..(b + 1) * PER_BLOCK)
            .map(|i| Note { pk, amount: 2_000_000, r: from_u64(i), stamp: 0, commitment: Sha256::digest(i.to_le_bytes()).into(), leaf_index: None })
            .collect();
        w.store.apply_scanned_block(b + 1, &[7; 32], &found).unwrap();
    }
    w.store.flush().unwrap();
    let file = std::fs::metadata(&w.path).unwrap().len();
    assert!(file > 2 * SAVE_EVERY_BLOCKS * WRITE_PER_BLOCK_BOUND, "the case is exercised: the file is {file} B");
    let written = w.store.bytes_written() - before;
    eprintln!("[21.22] {} notes: file {file} B, {written} B written over {BLOCKS} blocks", BLOCKS * PER_BLOCK);
    assert!(written <= BLOCKS * WRITE_PER_BLOCK_BOUND + file, "{} B a block, not counting the write that ends the scan", (written - file) / BLOCKS);
    drop(w.store);
    assert_eq!(Store::open(&w.path, "pw").unwrap().last_scanned_height(), BLOCKS);
}

/// ⭐ **Blocks that pass no root check take no checked note's path.** Every path is held by a checked note; three larger notes then arrive (a) from a scan
/// that stops before the check and (b) from a node whose root does not match. The checked notes keep every path and stay in the balance, because the tree
/// could not give a dropped path back. (c) Once a root check passes with the three in the chain, they take paths from the three smallest, and the scan says so.
#[test]
fn story_21_22_blocks_that_pass_no_root_check_take_no_checked_note_s_path() {
    let max = MAX_PATHED_NOTES as u64;
    let mut w = world("unchecked");
    let f = fee();
    let mut amounts = vec![f; MAX_PATHED_NOTES];
    let base = chain(&mut w.h, w.pk, &amounts);
    sync(&mut w.store, &w.key, &mut base.clone(), &mut w.h).unwrap();
    amounts.extend([1_000 * f; 3]);
    let longer = chain(&mut w.h, w.pk, &amounts);
    let checked = held(&w.store);
    let counted = |s: &Store| {
        let mut v: Vec<Field> = s.notes().unwrap().iter().map(|n| n.commitment).collect();
        v.sort();
        v
    };
    // (a) The three blocks are taken and no check follows.
    for k in max..max + 3 {
        let n = Note { leaf_index: Some(k), ..longer.notes[k as usize] };
        let commitment = n.commitment;
        let applied = w.store.apply_scanned_block_with_tree(&mut w.h, k + 1, &longer.hashes[k as usize], &[n], k, &[commitment], None).unwrap();
        assert_eq!(applied.without_path, 0);
    }
    assert_eq!((counted(&w.store), w.store.without_path_count()), (checked.clone(), 0), "the balance is the checked notes, every one with its path");
    w.store.rollback_to(max).unwrap();
    assert_eq!(paths_of(&mut w.h, &w.store, &base), (0..max).collect::<Vec<_>>());
    // (b) A node serves the same three blocks and a root they do not make.
    let mut lying = longer.clone();
    lying.root = from_u64(1);
    assert!(sync(&mut w.store, &w.key, &mut lying, &mut w.h).is_err());
    assert_eq!(w.store.last_scanned_height(), max, "back to the checked block");
    assert_eq!((counted(&w.store), w.store.without_path_count()), (checked, 0), "a refused chain took no path");
    assert_eq!(paths_of(&mut w.h, &w.store, &base), (0..max).collect::<Vec<_>>());
    // (c) The same blocks under the root they make.
    let rep = sync(&mut w.store, &w.key, &mut longer.clone(), &mut w.h).unwrap();
    assert_eq!(rep.held_without_path, 3);
    assert!(rep.messages().iter().any(|m| m.contains("3 note(s) are held without one now")), "{:?}", rep.messages().last());
    let want: Vec<u64> = (0..max - 3).chain(max..max + 3).collect();
    assert_eq!(paths_of(&mut w.h, &w.store, &longer), want);
    assert_eq!(held(&w.store).len(), amounts.len(), "every note is held");
}

/// ⭐ **A file under the copy's name that is not this wallet's copy is never removed or written over**, and a copy cut short is still removed.
#[test]
fn story_21_22_a_file_that_is_not_this_wallet_s_copy_is_never_removed_or_overwritten() {
    let w = world("not-ours");
    let path = w.path.clone();
    drop(w.store);
    let copy = path.with_extension("agcw-second-scan");
    // Another wallet that carries the copy's name.
    let mut h = Hasher::new().unwrap();
    let (entropy, other) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    drop(Store::create(&copy, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, other.address(), true).unwrap());
    let theirs = std::fs::read(&copy).unwrap();
    let s = Store::open(&path, "pw").unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), theirs, "opening this wallet leaves it");
    assert!(matches!(s.second_scan_copy(), Err(StoreError::SecondCopyNameTaken(_))), "and a second scan does not write over it");
    assert_eq!(std::fs::read(&copy).unwrap(), theirs);
    drop(s);
    // Any other file.
    std::fs::write(&copy, b"not a wallet").unwrap();
    drop(Store::open(&path, "pw").unwrap());
    assert_eq!(std::fs::read(&copy).unwrap(), b"not a wallet");
    // This wallet's own copy, cut short by a kill.
    let own = std::fs::read(&path).unwrap();
    std::fs::write(&copy, &own[..20]).unwrap();
    drop(Store::open(&path, "pw").unwrap());
    assert!(!copy.exists(), "a copy cut short is removed");
    // A link to the wallet itself under the copy's name, made while the wallet is open: it carries this wallet's salt, and the copy must not be written
    // through it.
    let s = Store::open(&path, "pw").unwrap();
    std::fs::hard_link(&path, &copy).unwrap();
    let made = s.second_scan_copy().unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), own, "the wallet is as it was");
    assert_eq!(std::fs::read(&copy).unwrap(), own, "and the copy is a copy");
    drop(made);
    assert!(!copy.exists() && path.exists());
}

/// ⭐ **A scan that stops says nothing about notes no root check has covered** (Story 18.4, DR-20): not even that they are held without a path, which `list`
/// would not show. The scan that completes it announces every note, one held without a path like any other.
#[test]
fn story_21_22_a_scan_that_stops_counts_no_unchecked_note_as_held_without_a_path() {
    let mut w = world("stopped");
    let blocks = MAX_PATHED_NOTES + 3;
    let c = chain(&mut w.h, w.pk, &vec![fee(); blocks]);
    let mut stopping = c.clone();
    stopping.fail_at = Some(blocks as u64);
    let Err(failed) = sync(&mut w.store, &w.key, &mut stopping, &mut w.h) else { panic!("the node stops answering") };
    assert_eq!(w.store.without_path_count(), 2, "the case is exercised: two unchecked notes have no path");
    assert_eq!((failed.partial.held_without_path, failed.partial.found.len()), (0, 0));
    assert!(failed.partial.messages().iter().all(|m| !m.contains("held without one")), "{:?}", failed.partial.messages());
    let rep = sync(&mut w.store, &w.key, &mut c.clone(), &mut w.h).unwrap();
    assert_eq!((rep.held_without_path, rep.found.len()), (3, blocks), "every note is announced once, with a path or without");
}

// ---- Story 21.19 (D-835, D-841): spends learned during the scan free their paths -----------------------------------------------------------------------------

/// ⭐ **I/O row N6 (DW-1270, D-841): a restored wallet with more than 512 notes of a fee or more, and old spends, ends with its unspent notes spendable.**
/// The chain pays the wallet 512 large notes and then 8 small ones; later blocks list the spends of 500 of the large ones; 5 more small notes follow. A
/// restore therefore fills every path with notes that are in fact spent before the 8 small ones arrive. The scan frees each path as it sees the spend, so
/// the 5 LATER notes get one in the same scan; and the stated step (`rescan`, which first records the spent notes) gives one to the 8 EARLIER ones. Every
/// unspent note then has a path that leads to the node's root, and no spent note is counted.
#[test]
fn story_21_19_a_restored_wallet_with_more_than_512_notes_ends_with_its_unspent_notes_spendable() {
    let max = MAX_PATHED_NOTES as u64;
    let (early, spent_count, later) = (8u64, 500u64, 5u64);
    let mut w = world("restore-over-bound");
    let f = fee();
    let mut amounts = vec![1_000 * f; MAX_PATHED_NOTES];
    amounts.extend(vec![f; early as usize]);
    // Blocks 521 to 530 each list 50 of the spends (their own notes, paid to the wallet, are among the later small ones).
    let listing = 10u64;
    amounts.extend(vec![2 * f; listing as usize]);
    amounts.extend(vec![f; later as usize]);
    let mut c = chain(&mut w.h, w.pk, &amounts);
    let nullifiers: Vec<Field> = (0..spent_count as usize).map(|i| c.notes[i].nullifier(&mut w.h, &w.sk).unwrap()).collect();
    for (k, chunk) in nullifiers.chunks(50).enumerate() {
        c.spends.insert(max + early + 1 + k as u64, chunk.to_vec());
    }
    let leaves_unspent: Vec<u64> = (spent_count..amounts.len() as u64).collect();
    assert!(amounts.len() as u64 > max && leaves_unspent.len() as u64 <= max, "more notes than paths, and the unspent ones fit");

    sync(&mut w.store, &w.key, &mut c.clone(), &mut w.h).unwrap();
    let after_restore = paths_of(&mut w.h, &w.store, &c);
    // The notes that arrived after a spend was seen took the paths it freed.
    let tail: Vec<u64> = (max + early + listing..amounts.len() as u64).collect();
    assert!(tail.iter().all(|i| after_restore.contains(i)), "later notes get the freed paths: {after_restore:?}");
    assert!(after_restore.iter().all(|i| *i >= spent_count), "no spent note keeps a path");
    assert_eq!(w.store.unspent_without_path(&mut w.h, &[w.sk]).unwrap().len() as u64, early, "the earlier small notes wait for the stated step");

    // The stated step: `agc-wallet rescan` records which notes are spent, forgets the blocks, and scans them again.
    w.store.prune_spent_paths(&mut w.h, &[w.sk]).unwrap();
    w.store.rescan(0).unwrap();
    sync(&mut w.store, &w.key, &mut c.clone(), &mut w.h).unwrap();
    drop(w.store);
    let s = Store::open(&w.path, "pw").unwrap();
    assert_eq!(paths_of(&mut w.h, &s, &c), leaves_unspent, "every unspent note has a path to the node's root, and no spent one");
    let mut spendable: Vec<u64> = s.unspent_notes(&mut w.h, &w.sk).unwrap().iter().filter_map(|n| n.leaf_index).collect();
    spendable.sort_unstable();
    assert_eq!(spendable, leaves_unspent, "what a payment picks from is exactly the unspent notes");
    assert!(s.unspent_without_path(&mut w.h, &[w.sk]).unwrap().is_empty());
    assert_eq!(held(&s).len(), amounts.len(), "no note was deleted");
}

/// **I/O row N7 (DW-1121): dust spent from another device is marked spent by the scan that sees it, with no rescan**, and leaves the dust the wallet says
/// it holds. Its record is kept: no note is deleted. A rollback below the spend brings it back.
#[test]
fn story_21_19_dust_spent_elsewhere_is_marked_without_a_rescan() {
    let mut w = world("dust-spent");
    let f = fee();
    let full = chain(&mut w.h, w.pk, &[f - 1, f - 2, f]);
    let first_two = chain(&mut w.h, w.pk, &[f - 1, f - 2]);
    sync(&mut w.store, &w.key, &mut first_two.clone(), &mut w.h).unwrap();
    assert_eq!(w.store.dust_summary(), (2, u128::from(2 * f - 3)));
    let mut with_spend = full.clone();
    let nf = with_spend.notes[0].nullifier(&mut w.h, &w.sk).unwrap();
    with_spend.spends.insert(3, vec![nf]);
    let report = sync(&mut w.store, &w.key, &mut with_spend, &mut w.h).unwrap();
    assert_eq!(report.blocks_scanned, 1, "no rescan");
    assert_eq!(w.store.spend_mark(&nf), Some(SpendMark::At(3)));
    assert_eq!(w.store.dust_summary(), (1, u128::from(f - 2)), "the spent dust is not the user's any more");
    assert_eq!(w.store.dust_now_spendable(1), 1);
    assert_eq!(w.store.dust_notes().unwrap().len(), 2, "its record is kept");
    w.store.rollback_to(2).unwrap();
    assert_eq!((w.store.spend_mark(&nf), w.store.dust_summary()), (None, (2, u128::from(2 * f - 3))));
}
