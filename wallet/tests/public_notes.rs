//! Story 9.2 (D-131): the wallet finds public notes (coinbase, Foundation, release) by `pk`, through its own scan path.
//!
//! The source here is scripted, but every note is built the way the node builds it (`r = height` for a coinbase, `H(AGC/v1/foundation-note,
//! seq)`, `H(AGC/v1/release-note, C, bps)`), the leaves are contiguous, and the one spend test builds a REAL proof for a note the scan found.
//! The node side (the route, the cap, the openings against the tree) is tested in `tari_core` (`story_9_2`) and `agc_node`.
//! The spend test needs the pinned PLONK prover assets (`AGC_PLONK_DIR`), like the other wallet tests. Run: `cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets cargo test --release public_notes`.
mod common;

use std::collections::HashMap;
use std::path::PathBuf;

use agc_constants::Network;
use sha2::{Digest, Sha256};
use wallet::enc::ScanKey;
use wallet::pair::{handshake, seal_change_nobody_holds, seal_recipient};
use wallet::pair_state::Payer;
use wallet::hash::{from_u64, tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::scan::{
    sync, BlockMeta, ChainSource, CompactOutput, FullOutput, PublicNote, ScanError, SourceError, Tip,
};
use wallet::send::{build_payment, select_note, Membership, PaymentRequest, TREE_DEPTH};
use wallet::store::{Kdf, Store};
use wallet::value::wallet_total;

const COIN: u64 = 1_000_000_000;

/// One encrypted output as a block carries it (the pair-key format: the commitment, a 40 B ciphertext, a 4 B tag, and on a first payment's slot 0 the 800 B handshake
/// trailer). Its slot is not stored: the source derives it from the output's rank among the block's encrypted outputs, as the node's does.
#[derive(Clone, Debug)]
struct SealedOutput {
    commitment: Field,
    ciphertext: [u8; 40],
    tag: [u8; 4],
    trailer: Option<Box<[u8; 800]>>,
}

/// A FIRST payment to `to` as a block carries it: slot 0 the recipient's output with the handshake trailer, slot 1 a change nobody holds.
fn seal(h: &mut Hasher, to: &Keys, value: u64, rseed: [u8; 32], epoch: u32) -> Vec<SealedOutput> {
    let hs = handshake(to.pair_address()).unwrap();
    let main = seal_recipient(h, &hs.pair_key, 0, &to.address().pk, value, &rseed, epoch).unwrap();
    let change = seal_change_nobody_holds(h, &to.address().pk, 0, &[9u8; 32], epoch).unwrap();
    vec![
        SealedOutput { commitment: main.commitment, ciphertext: main.ciphertext, tag: main.tag, trailer: Some(Box::new(hs.trailer)) },
        SealedOutput { commitment: change.commitment, ciphertext: change.ciphertext, tag: change.tag, trailer: None },
    ]
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-pubnotes-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ---- a scripted chain of public notes ---------------------------------------------------------------------------------------------

/// The scripted chain is LocalNet's (10 blocks an epoch): a block's served epoch is the one its height gives (Story 21.1).
const NET: Network = Network::LocalNet;

#[derive(Clone)]
struct Blk {
    hash: Field,
    prev: Field,
    first_index: u64,
    /// Leaves that are not public notes (encrypted outputs, in a mixed block).
    other_leaves: u32,
    notes: Vec<PublicNote>,
    /// Encrypted outputs, served by `compact_outputs` / `full_outputs` when `enc` (leaf order: after the public ones here, by design).
    sealed: Vec<SealedOutput>,
}

#[derive(Clone, Default)]
struct Chain {
    blocks: Vec<Blk>,
    /// Does this source serve encrypted outputs (a mixed source) or only public notes (the gRPC source today)?
    enc: bool,
    /// Mutations a lying node would make, applied when serving.
    lie: Option<fn(&mut Vec<PublicNote>)>,
    /// The one block the lie is told at; `None`: every block.
    lie_only_at: Option<u64>,
    /// Story 21.1: block `.0` is served with epoch `.1`, whatever its height gives.
    wrong_epoch: Option<(u64, u32)>,
    pub_requests: Vec<u64>,
}

fn block_hash(prev: &Field, label: &str, h: u64) -> Field {
    Sha256::digest([&prev[..], label.as_bytes(), &h.to_le_bytes()].concat()).into()
}

impl Chain {
    fn next_index(&self) -> u64 {
        self.blocks.last().map_or(0, |b| b.first_index + b.notes.len() as u64 + u64::from(b.other_leaves))
    }

    /// Appends a block whose leaves are `notes` (public) then `sealed` (encrypted), numbered contiguously.
    fn push(&mut self, label: &str, notes: Vec<Note>, sealed: Vec<SealedOutput>) {
        let height = self.blocks.len() as u64 + 1;
        let prev = self.blocks.last().map_or([0u8; 32], |b| b.hash);
        let first_index = self.next_index();
        let public: Vec<PublicNote> = notes
            .iter()
            .enumerate()
            .map(|(i, n)| PublicNote {
                leaf_index: first_index + i as u64,
                pk: n.pk,
                amount: n.amount,
                r: n.r,
                stamp: n.stamp,
                commitment: n.commitment,
            })
            .collect();
        let other_leaves = sealed.len() as u32;
        self.blocks.push(Blk { hash: block_hash(&prev, label, height), prev, first_index, other_leaves, notes: public, sealed });
    }

    /// Empty blocks until the NEXT block pushed is the first of `epoch`.
    fn pad_to_epoch(&mut self, epoch: u32) {
        while wallet::view::epoch_of_height(NET, self.blocks.len() as u64 + 1) < epoch {
            self.push("pad", vec![], vec![]);
        }
    }

    /// The chain from block `keep + 1` replaced: the first `keep` blocks as they were.
    fn truncated(&self, keep: usize) -> Chain {
        Chain { blocks: self.blocks[..keep].to_vec(), enc: self.enc, ..Default::default() }
    }
}

impl ChainSource for Chain {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        Ok(Tip { height: self.blocks.len() as u64, hash: self.blocks.last().map_or([0u8; 32], |b| b.hash) })
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        let b = self.blocks.get(height as usize - 1).ok_or(SourceError(format!("no block {height}")))?;
        Ok(BlockMeta {
            height,
            hash: b.hash,
            prev_hash: b.prev,
            epoch: self.wrong_epoch.filter(|(at, _)| *at == height).map_or_else(|| wallet::view::epoch_of_height(NET, height), |(_, e)| e),
            first_index: b.first_index,
            output_count: b.notes.len() as u32 + b.other_leaves,
        })
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        // Every output of the block in leaf order: a public leaf is not an encrypted output (no tag, no trailer), then the encrypted ones, two to a payment.
        let b = &self.blocks[height as usize - 1];
        let mut out: Vec<CompactOutput> = b.notes.iter().map(|_| CompactOutput { tag: [0u8; 4], trailer: None, encrypted: false, slot: 0 }).collect();
        out.extend(b.sealed.iter().enumerate().map(|(i, o)| CompactOutput { tag: o.tag, trailer: o.trailer.clone(), encrypted: true, slot: (i % 2) as u8 }));
        Ok(out)
    }
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        let b = &self.blocks[height as usize - 1];
        let skip = b.notes.len();
        Ok(positions
            .iter()
            .map(|&p| {
                let o = &b.sealed[p as usize - skip];
                FullOutput { commitment: o.commitment, ciphertext: o.ciphertext }
            })
            .collect())
    }
    fn public_notes(&mut self, height: u64) -> Result<Vec<PublicNote>, SourceError> {
        self.pub_requests.push(height);
        let mut n = self.blocks[height as usize - 1].notes.clone();
        if let Some(f) = self.lie.filter(|_| self.lie_only_at.is_none_or(|at| at == height)) {
            f(&mut n);
        }
        Ok(n)
    }
    fn serves_encrypted_outputs(&self) -> bool {
        self.enc
    }
}

struct World {
    h: Hasher,
    me: Keys,
    /// This wallet's note key, and another person's.
    pk: Field,
    other_pk: Field,
    other: Keys,
    key: ScanKey,
    path: PathBuf,
    store: Store,
}

fn world(name: &str) -> World {
    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (_, other) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let path = tmp(name).join("w.agcw");
    let store = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, me.address(), true).unwrap();
    let key = ScanKey::from_keys(&me).unwrap();
    let (pk, other_pk) = (me.address().pk, other.address().pk);
    World { h, me, pk, other_pk, other, key, path, store }
}

/// A coinbase note of the block at `born`, as the node derives it: `r = born`, `stamp` = the epoch it was born in.
fn coinbase(h: &mut Hasher, pk: Field, amount: u64, born: u64, epoch: u32) -> Note {
    Note::new(h, pk, amount, from_u64(born), epoch).unwrap()
}

fn foundation(h: &mut Hasher, pk: Field, amount: u64, seq: u64, epoch: u32) -> Note {
    let r = h.sponge(&[tag("AGC/v1/foundation-note"), from_u64(seq)]).unwrap();
    Note::new(h, pk, amount, r, epoch).unwrap()
}

fn release(h: &mut Hasher, pk: Field, due: u64, c: Field, bps: u16, epoch: u32) -> Note {
    let r = h.sponge(&[tag("AGC/v1/release-note"), c, from_u64(u64::from(bps))]).unwrap();
    Note::new(h, pk, due, r, epoch).unwrap()
}

// ---- the by-pk pass ---------------------------------------------------------------------------------------------------------------

#[test]
fn the_scan_finds_a_coinbase_a_foundation_and_a_release_note_for_my_pk_and_no_one_elses() {
    let mut w = world("finds");
    let (me, other) = (w.pk, w.other_pk);
    let mut chain = Chain::default();
    let o1 = coinbase(&mut w.h, other, 8_796 * COIN, 1, 0);
    let mine_cb = coinbase(&mut w.h, me, 8_796 * COIN, 2, 0);
    let o2 = foundation(&mut w.h, other, 4_000 * COIN, 0, 1);
    let mine_fp = foundation(&mut w.h, me, 12 * COIN, 1, 1);
    let mine_rel = release(&mut w.h, me, 5 * COIN / 2, [9u8; 32], 2500, 1);
    let o3 = release(&mut w.h, other, 7, [8u8; 32], 100, 1);
    chain.push("a", vec![o1], vec![]);
    chain.push("b", vec![mine_cb.clone()], vec![]);
    chain.pad_to_epoch(1);
    chain.push("c", vec![o2, mine_fp.clone(), mine_rel.clone(), o3], vec![]);

    let rep = sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert_eq!(rep.blocks_scanned, 10, "blocks a and b, seven empty ones, and c at height 10, the first of epoch 1");
    assert_eq!(rep.stats.public_notes, 6, "every public note the source served was looked at");
    assert!(rep.encrypted_outputs_skipped, "this source serves no encrypted outputs: the report says only public notes were looked for");
    assert!(rep.messages().iter().any(|m| m.contains("Only coinbase, Foundation and release notes were looked for")));
    let notes = w.store.notes().unwrap();
    assert_eq!(notes.len(), 3, "exactly my three");
    let find = |c: &Field| notes.iter().find(|n| &n.commitment == c).unwrap_or_else(|| panic!("a note is missing"));
    let (a, b, c) = (find(&mine_cb.commitment), find(&mine_fp.commitment), find(&mine_rel.commitment));
    assert_eq!((a.amount, a.stamp, a.leaf_index), (8_796 * COIN, 0, Some(1)));
    assert_eq!((b.amount, b.stamp, b.leaf_index), (12 * COIN, 1, Some(3)), "block c's leaves start at 2: the other's foundation note, then mine");
    assert_eq!((c.amount, c.leaf_index), (5 * COIN / 2, Some(4)));
    for n in &notes {
        assert!(n.verify(&mut w.h).unwrap(), "each stored note opens its own commitment");
        assert_eq!(n.pk, w.me.address().pk);
    }
    assert_eq!(w.store.last_scanned_height(), 10);
    assert_eq!(rep.found.len(), 3);
    // It survives a restart.
    drop(w.store);
    assert_eq!(Store::open(&w.path, "pw").unwrap().notes().unwrap().len(), 3);
}

/// A mixed block: public leaves and encrypted ones, both found in one scan, the public leaf not mistaken for a payment by pass 1 and not counted twice.
#[test]
fn a_block_with_public_and_encrypted_leaves_yields_both_kinds_once_each() {
    let mut w = world("mixed");
    let cb = coinbase(&mut w.h, w.pk, 100 * COIN, 1, 0);
    let sealed = seal(&mut w.h, &w.me, 42_000_000, [3u8; 32], 0);
    let mut chain = Chain { enc: true, ..Default::default() };
    chain.push("a", vec![cb.clone()], sealed.clone());
    let rep = sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert!(!rep.encrypted_outputs_skipped);
    let notes = w.store.notes().unwrap();
    assert_eq!(notes.len(), 2);
    let by = |c: &Field| notes.iter().find(|n| &n.commitment == c).unwrap();
    assert_eq!((by(&cb.commitment).amount, by(&cb.commitment).leaf_index), (100 * COIN, Some(0)));
    assert_eq!((by(&sealed[0].commitment).amount, by(&sealed[0].commitment).leaf_index), (42_000_000, Some(1)));
    // One payment's handshake was tried (one ECDH); the public leaf has no trailer, so pass 1 did not mistake it for a payment, and nothing was malformed.
    assert_eq!((rep.stats.ecdh, rep.stats.malformed), (1, 0));
}

/// A node cannot make the wallet store a note it did not prove: the opening must hash to the commitment served; leaves must be inside
/// the block's span and in order. Each refusal stores nothing from the block.
#[test]
fn a_source_that_lies_about_a_public_note_is_refused_and_nothing_is_stored() {
    let lies: Vec<(&str, fn(&mut Vec<PublicNote>))> = vec![
        ("an amount that is not the commitment's", |n| n[0].amount += 1),
        ("a leaf below the block's span", |n| n[0].leaf_index = 0),
        ("a leaf above the block's span", |n| n[0].leaf_index += 50),
        ("leaves out of order", |n| {
            let first = n[0].clone();
            n.push(first)
        }),
    ];
    // Each lie is told at block 2, this wallet's note, behind an honest block 1; the amount lie also at block 1, another holder's note (Story 21.1).
    let at_block_1 = lies[0];
    let told = lies.into_iter().map(|(what, lie)| (what, lie, 2u64)).chain([(at_block_1.0, at_block_1.1, 1)]);
    for (what, lie, at) in told {
        let mut w = world("lies");
        let mut chain = Chain::default();
        let pad = coinbase(&mut w.h, w.other_pk, 1, 1, 0);
        chain.push("a", vec![pad], vec![]);
        let mine = coinbase(&mut w.h, w.pk, 5 * COIN, 2, 0);
        chain.push("b", vec![mine], vec![]);
        chain.lie = Some(lie);
        chain.lie_only_at = Some(at);
        let r = sync(&mut w.store, &w.key, &mut chain, &mut w.h);
        match r {
            Err(f) => assert!(matches!(f.error, ScanError::BadSource(_)), "{what}: {:?}", f.error),
            Ok(_) => panic!("{what}: the lie was accepted"),
        }
        assert_eq!(w.store.last_scanned_height(), at - 1, "{what} at block {at}: nothing from the block is stored");
        assert!(w.store.notes().unwrap().is_empty(), "{what}: nothing was stored");
    }
}

/// A leaf is one output: a public note served at a leaf the encrypted pass already took as this wallet's payment is refused.
#[test]
fn a_public_note_at_a_leaf_an_encrypted_output_already_claimed_is_refused() {
    let mut w = world("dupleaf");
    let sealed = seal(&mut w.h, &w.me, 42_000_000, [3u8; 32], 0);
    let mut chain = Chain { enc: true, ..Default::default() };
    // The block's one public leaf is leaf 0 and its encrypted output is leaf 1; the lying source serves the public note at leaf 1.
    let cb = coinbase(&mut w.h, w.other_pk, 5, 1, 0);
    chain.push("a", vec![cb], sealed);
    chain.lie = Some(|n| n[0].leaf_index = 1);
    let r = sync(&mut w.store, &w.key, &mut chain, &mut w.h);
    match r {
        Err(f) => assert!(matches!(&f.error, ScanError::BadSource(m) if m.contains("also an encrypted output")), "{:?}", f.error),
        Ok(_) => panic!("the contradiction was accepted"),
    }
    assert!(w.store.notes().unwrap().is_empty(), "nothing stored from the block");
}

/// ⭐ **Story 21.1, I/O rows H1, K1, K2, K3:** a source that serves public notes ONLY is held to both checks. Another key on this wallet's note, an opening that
/// is not its commitment's on another holder's note, and a wrong epoch are each a fault of the source naming the block; nothing from that block is stored. The
/// honest chain is the control: both served notes are looked at and this wallet's is found. A `pk` or `r` that is no field element cannot be hashed, and is
/// the same fault, never a skip.
#[test]
fn a_public_only_source_is_held_to_the_epoch_and_to_every_opening() {
    const MINE: u64 = 5 * COIN;
    let rekeyed: fn(&mut Vec<PublicNote>) = |n| {
        if n[0].amount == MINE {
            n[0].pk = [7u8; 32];
        }
    };
    let strangers_r: fn(&mut Vec<PublicNote>) = |n| {
        if n[0].amount != MINE {
            n[0].r[31] ^= 1;
        }
    };
    let my_pk_unhashable: fn(&mut Vec<PublicNote>) = |n| {
        if n[0].amount == MINE {
            n[0].pk = [0xff; 32];
        }
    };
    let strangers_r_unhashable: fn(&mut Vec<PublicNote>) = |n| {
        if n[0].amount != MINE {
            n[0].r = [0xff; 32];
        }
    };
    type Case = (&'static str, Option<fn(&mut Vec<PublicNote>)>, Option<(u64, u32)>, u64, &'static str);
    let cases: [Case; 5] = [
        ("my note with a pk that cannot be hashed", Some(my_pk_unhashable), None, 2, "block 2: the public note at leaf 1 has an opening that cannot be hashed"),
        ("another holder's r that cannot be hashed", Some(strangers_r_unhashable), None, 1, "block 1: the public note at leaf 0 has an opening that cannot be hashed"),
        ("my note under another key", Some(rekeyed), None, 2, "block 2: the public note at leaf 1 has an opening that does not hash"),
        ("another holder's opening", Some(strangers_r), None, 1, "block 1: the public note at leaf 0 has an opening that does not hash"),
        ("a wrong epoch", None, Some((2, 1)), 2, "block 2 was served with epoch 1, but on LocalNet a block at height 2 is in epoch 0"),
    ];
    let build = |w: &mut World| {
        let mut chain = Chain::default();
        let theirs = coinbase(&mut w.h, w.other_pk, 1, 1, 0);
        let mine = coinbase(&mut w.h, w.pk, MINE, 2, 0);
        chain.push("a", vec![theirs], vec![]);
        chain.push("b", vec![mine], vec![]);
        chain
    };
    for (what, lie, wrong_epoch, block, says) in cases {
        let mut w = world("public-only-held");
        let mut chain = build(&mut w);
        chain.lie = lie;
        chain.wrong_epoch = wrong_epoch;
        let r = sync(&mut w.store, &w.key, &mut chain, &mut w.h);
        assert!(matches!(r.as_ref().map_err(|e| &e.error), Err(ScanError::BadSource(m)) if m.contains(says)), "{what}: {:?}", r);
        assert_eq!(w.store.last_scanned_height(), block - 1, "{what}: nothing from the block is stored");
        assert!(w.store.notes().unwrap().is_empty(), "{what}");
    }
    let mut w = world("public-only-held-control");
    let mut chain = build(&mut w);
    let rep = sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert!(rep.encrypted_outputs_skipped, "this source serves public notes only");
    assert_eq!((rep.stats.public_notes, rep.found.len()), (2, 1));
}

// ---- balance and spend --------------------------------------------------------------------------------------------------------------

#[test]
fn a_found_note_is_balanced_at_its_true_value_and_selected_for_a_spend() {
    let mut w = world("balance");
    let cb = coinbase(&mut w.h, w.pk, 1_000 * COIN, 1, 3);
    let mut chain = Chain::default();
    chain.pad_to_epoch(3);
    chain.push("a", vec![cb], vec![]);
    sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    let sk = *w.me.spend_key();
    let held = w.store.unspent_notes(&mut w.h, &sk).unwrap();
    assert_eq!(held.len(), 1);
    let total = wallet_total(&held, 15).unwrap();
    let table = phase1_math::KTable::frozen();
    assert_eq!(total, phase1_math::spendable(u128::from(1_000 * COIN), table.k(12)), "valued by the frozen table, age 15 - 3");
    assert!(total < u128::from(1_000 * COIN));
    let sel = select_note(&held, 15, 100 * COIN, wallet::send::fee_for_size(wallet::plonk::pay::WIRE_LEN)).unwrap();
    assert_eq!(sel.index, 0);
}

struct Tree {
    zero: Vec<Field>,
    nodes: HashMap<(usize, u64), Field>,
}

impl Tree {
    fn node(h: &mut Hasher, l: &Field, r: &Field) -> Field {
        h.sponge(&[tag("AGC/v1/node"), *l, *r]).unwrap()
    }
    fn new(h: &mut Hasher) -> Tree {
        let mut zero = vec![[0u8; 32]];
        for l in 0..TREE_DEPTH {
            let z = zero[l];
            zero.push(Tree::node(h, &z, &z));
        }
        Tree { zero, nodes: HashMap::new() }
    }
    fn get(&self, level: usize, i: u64) -> Field {
        self.nodes.get(&(level, i)).copied().unwrap_or(self.zero[level])
    }
    fn insert(&mut self, h: &mut Hasher, index: u64, leaf: Field) {
        let (mut i, mut cur) = (index, leaf);
        self.nodes.insert((0, i), cur);
        for level in 0..TREE_DEPTH {
            let sib = self.get(level, i ^ 1);
            cur = if i & 1 == 1 { Tree::node(h, &sib, &cur) } else { Tree::node(h, &cur, &sib) };
            i >>= 1;
            self.nodes.insert((level + 1, i), cur);
        }
    }
    fn membership(&self, index: u64) -> Membership {
        let mut i = index;
        let path = (0..TREE_DEPTH)
            .map(|l| {
                let s = self.get(l, i ^ 1);
                i >>= 1;
                s
            })
            .collect();
        Membership { root: self.get(TREE_DEPTH, 0), index, path }
    }
}

/// ⭐ The acceptance: the wallet SPENDS a coinbase note, a Foundation note and a release note that its own scan found. A real proof is
/// built for each (the spend of the others is the same code path: the stored note, its leaf index, a membership in the tree the chain's
/// leaves make), against the committed verification key.
#[test]
fn the_wallet_spends_a_coinbase_a_foundation_and_a_release_note_its_scan_found() {
    let mut w = world("spend");
    let (me_pk, other_pk) = (w.pk, w.other_pk);
    let notes_in_order = vec![
        coinbase(&mut w.h, other_pk, 3 * COIN, 1, 0),
        coinbase(&mut w.h, me_pk, 1_000 * COIN, 2, 3),
        foundation(&mut w.h, me_pk, 1_100 * COIN, 7, 3),
        release(&mut w.h, me_pk, 1_200 * COIN, [4u8; 32], 5000, 3),
    ];
    let mut chain = Chain::default();
    chain.pad_to_epoch(3);
    chain.push("a", notes_in_order[..2].to_vec(), vec![]);
    chain.push("b", notes_in_order[2..].to_vec(), vec![]);
    let rep = sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert_eq!(rep.found.len(), 3);

    // The chain's tree, from the same leaves the source served.
    let mut tree = Tree::new(&mut w.h);
    for (i, n) in notes_in_order.iter().enumerate() {
        tree.insert(&mut w.h, i as u64, n.commitment);
    }
    let sk = *w.me.spend_key();
    let held = w.store.unspent_notes(&mut w.h, &sk).unwrap();
    assert_eq!(held.len(), 3);
    let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
    let recipient = w.other.pair_address().clone();
    // One payment per found kind: select each by asking for an amount only that note (and the larger ones) can cover.
    for (amount, kind, want) in [(900 * COIN, "coinbase", 1), (1_000 * COIN, "foundation", 2), (1_100 * COIN, "release", 3)] {
        let req = PaymentRequest { recipient: recipient.clone(), amount, city: 3, epoch: 15 };
        // A fresh pair state each time: the payer holds no pair with the recipient, so each is a FIRST payment (with its handshake).
        let mut payer = Payer::new();
        let built = build_payment(&mut w.h, &w.me, &mut payer, &held, &[], &look, &req, &common::prover()).unwrap_or_else(|e| panic!("{kind}: {e}"));
        let spent = &held[built.selection.index];
        assert_eq!(spent.pk, w.pk);
        // The note spent IS the one of this kind: otherwise all three proofs could spend one note and the test still pass.
        assert_eq!(spent.commitment, notes_in_order[want].commitment, "{kind}: the selection spent another kind's note");
        assert_eq!(built.statement.nullifier, spent.nullifier(&mut w.h, &sk).unwrap());
        assert_eq!(built.statement.root, tree.membership(0).root, "the proof is over the chain's tree");
        assert_eq!(built.wire.len(), wallet::plonk::pay::WIRE_LEN_FIRST);
        let vk = agc_plonk_verifier::VerifyingKey::from_bytes(&std::fs::read(common::assets().join("agc_payment.vk")).unwrap()).unwrap();
        wallet::plonk::pay::verify_wire(&vk, &built.wire).unwrap_or_else(|e| panic!("{kind}: the committed key accepts the spend: {e}"));
    }
}

/// ⭐ A scan through a source that serves no encrypted outputs (the gRPC source until Story 9.5) does not carry the wallet past a payment
/// in the blocks it read: the store marks the first such block, and the next scan by a source that serves them goes back and scans
/// those blocks again, finding the encrypted payment and keeping the public notes exactly once.
#[test]
fn blocks_scanned_for_public_notes_only_are_scanned_again_by_a_source_that_serves_encrypted_outputs() {
    let mut w = world("public-only-then-whole");
    let cb = coinbase(&mut w.h, w.pk, 100 * COIN, 1, 0);
    let sealed = seal(&mut w.h, &w.me, 42_000_000, [3u8; 32], 0);
    let mut chain = Chain::default(); // enc: false
    chain.push("a", vec![], vec![]);
    chain.push("b", vec![cb.clone()], sealed.clone());
    let first = sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert!(first.encrypted_outputs_skipped);
    assert_eq!((w.store.notes().unwrap().len(), w.store.last_scanned_height()), (1, 2), "the coinbase only: the payment was not looked for");
    assert_eq!(w.store.public_only_from(), Some(1));
    // A second public-only scan of a longer chain keeps the FIRST mark.
    chain.push("c", vec![], vec![]);
    sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert_eq!(w.store.public_only_from(), Some(1));
    // The mark is on disk.
    drop(w.store);
    w.store = Store::open(&w.path, "pw").unwrap();
    assert_eq!(w.store.public_only_from(), Some(1));

    chain.enc = true;
    let whole = sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert_eq!(whole.rescanned_from, Some(1));
    assert_eq!(whole.blocks_scanned, 3, "every block the public-only scans read is scanned again");
    assert!(whole.messages().iter().any(|m| m.contains("scanned again for every payment")));
    let notes = w.store.notes().unwrap();
    assert_eq!(notes.len(), 2, "the coinbase once, and the payment the public-only scans could not see");
    assert!(notes.iter().any(|n| n.commitment == sealed[0].commitment && n.amount == 42_000_000));
    assert!(notes.iter().any(|n| n.commitment == cb.commitment));
    assert_eq!((w.store.public_only_from(), w.store.last_scanned_height()), (None, 3));
    // Nothing more to scan again.
    let again = sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert_eq!((again.rescanned_from, again.blocks_scanned), (None, 0));
}

/// A rollback below the first public-only block removes every block scanned without encrypted outputs, so the mark goes with them; one
/// at or above it keeps the mark.
#[test]
fn a_rollback_below_the_first_public_only_block_clears_the_mark_and_one_above_keeps_it() {
    let mut w = world("public-only-rollback");
    let mut chain = Chain::default();
    for l in ["a", "b", "c", "d"] {
        chain.push(l, vec![], vec![]);
    }
    w.store.set_last_scanned_height(1).unwrap();
    sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert_eq!(w.store.public_only_from(), Some(2));
    w.store.rollback_to(3).unwrap();
    assert_eq!(w.store.public_only_from(), Some(2), "blocks 2 and 3 were still scanned public-only");
    w.store.rollback_to(1).unwrap();
    assert_eq!(w.store.public_only_from(), None, "no public-only block is left");
}

// ---- rollback ---------------------------------------------------------------------------------------------------------------------

/// ⭐ A rollback across a found public note restores the wallet EXACTLY: after a reorg off the block that held it, the store equals a
/// store that scanned the new chain from scratch (notes, heights, block hashes), and the old chain's note is gone. A note found BELOW the
/// fork stays.
#[test]
fn a_rollback_across_a_found_public_note_restores_the_wallet_exactly() {
    let mut w = world("rollback");
    let (me, other) = (w.pk, w.other_pk);
    let below = coinbase(&mut w.h, me, 10 * COIN, 1, 0); // block 1: stays
    let old_cb = coinbase(&mut w.h, me, 20 * COIN, 2, 0); // block 3 on the old chain
    let old_fp = foundation(&mut w.h, me, 30 * COIN, 0, 0); // block 4 on the old chain
    let mut old = Chain::default();
    old.push("1", vec![below.clone()], vec![]);
    old.push("2", vec![], vec![]);
    old.push("3-old", vec![old_cb.clone()], vec![]);
    old.push("4-old", vec![old_fp.clone()], vec![]);
    sync(&mut w.store, &w.key, &mut old, &mut w.h).unwrap();
    assert_eq!(w.store.notes().unwrap().len(), 3);

    // The new chain keeps blocks 1 and 2, then pays someone else in 3 and me a DIFFERENT release in 4, and is longer.
    let new_rel = release(&mut w.h, me, 40 * COIN, [1u8; 32], 100, 0);
    let theirs = coinbase(&mut w.h, other, 5, 2, 0);
    let mut new = old.truncated(2);
    new.push("3-new", vec![theirs], vec![]);
    new.push("4-new", vec![new_rel.clone()], vec![]);
    new.push("5-new", vec![], vec![]);
    let rep = sync(&mut w.store, &w.key, &mut new, &mut w.h).unwrap();
    assert_eq!((rep.rolled_back_to, rep.notes_removed), (Some(2), 2), "the old coinbase and the old foundation note went");

    // The reference: a fresh wallet (same keys) that scanned only the new chain.
    let reference = {
        let path = tmp("rollback-reference").join("w.agcw");
        let mut store = Store::create(&path, "pw", Kdf::TESTING, &[1u8; 16], agc_constants::Network::LocalNet, w.me.address(), true).unwrap();
        let mut h2 = Hasher::new().unwrap();
        let mut fresh = new.clone();
        sync(&mut store, &w.key, &mut fresh, &mut h2).unwrap();
        store
    };
    let key_of = |s: &Store| {
        let mut v: Vec<_> = s.notes().unwrap().into_iter().map(|n| (n.commitment, n.amount, n.leaf_index)).collect();
        v.sort();
        v
    };
    assert_eq!(key_of(&w.store), key_of(&reference), "exactly the notes a fresh scan of the new chain finds");
    assert_eq!(w.store.last_scanned_height(), reference.last_scanned_height());
    assert_eq!(w.store.scanned_heights_desc(), reference.scanned_heights_desc());
    assert!(w.store.notes().unwrap().iter().all(|n| n.commitment != old_cb.commitment && n.commitment != old_fp.commitment));
    assert!(w.store.notes().unwrap().iter().any(|n| n.commitment == below.commitment), "the note below the fork stays");
    assert!(w.store.notes().unwrap().iter().any(|n| n.commitment == new_rel.commitment), "and the new chain's note is found");

    // A reorg that leaves NO note of mine on the new branch leaves exactly the notes below the fork.
    let mut barren = old.truncated(2);
    barren.push("3-b", vec![], vec![]);
    barren.push("4-b", vec![], vec![]);
    barren.push("5-b", vec![], vec![]);
    barren.push("6-b", vec![], vec![]);
    let rep = sync(&mut w.store, &w.key, &mut barren, &mut w.h).unwrap();
    assert_eq!(rep.rolled_back_to, Some(2));
    assert_eq!(key_of(&w.store).len(), 1);
}

// ---- DW-176 / DW-177 -----------------------------------------------------------------------------------------------------------

/// DW-176: a note added by hand is recorded at the block the caller says it is in, so a rollback removes it exactly when it removes
/// that block, whether the block is below, at or above the height scanned so far.
#[test]
fn dw_176_a_note_added_by_hand_is_removed_by_a_rollback_below_its_height() {
    let mut w = world("dw176");
    let mut chain = Chain::default();
    for i in 0..4 {
        chain.push(&format!("b{i}"), vec![], vec![]);
    }
    sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    let n = coinbase(&mut w.h, w.pk, 9, 4, 0);
    w.store.add_note(&n, 4).unwrap();
    assert_eq!(w.store.notes().unwrap().len(), 1);
    assert_eq!(w.store.rollback_to(4).unwrap(), 0, "at or above the height it was added at, it stays");
    assert_eq!(w.store.rollback_to(2).unwrap(), 1, "below it, it goes (it used to survive every rollback)");
    assert!(w.store.notes().unwrap().is_empty());

    // A note from an OLDER block than the scan has reached stays through a rollback that keeps its block: the rescan starts above
    // the fork and would never find it again.
    let older = coinbase(&mut w.h, w.pk, 10, 1, 0);
    w.store.add_note(&older, 1).unwrap();
    assert_eq!(w.store.rollback_to(1).unwrap(), 0, "its block is kept, so it is kept");
    assert_eq!(w.store.rollback_to(0).unwrap(), 1, "its block is gone, so it goes");

    // A note from a block the scan has NOT reached is recorded there, and the scan that later finds it collapses the duplicate
    // without moving it: a rollback below that block removes it, one at or above keeps it.
    let mut more = Chain::default();
    for i in 0..6 {
        more.push(&format!("m{i}"), vec![], vec![]);
    }
    let ahead = coinbase(&mut w.h, w.pk, 11, 6, 0);
    let mut paying = more.truncated(5);
    paying.push("m5-pays", vec![ahead.clone()], vec![]);
    w.store.add_note(&ahead, 6).unwrap();
    sync(&mut w.store, &w.key, &mut paying, &mut w.h).unwrap();
    assert_eq!(w.store.notes().unwrap().len(), 1, "the scan re-found it and collapsed the duplicate");
    assert_eq!(w.store.rollback_to(6).unwrap(), 0);
    assert_eq!(w.store.rollback_to(5).unwrap(), 1, "a rollback that removes its block removes it");
}

/// DW-177: a spend is recorded only once final, so a rollback does not un-spend it: a note re-found after a rollback is still spent.
/// A spend that was never recorded (still pending, or in the outbox) leaves the re-found note spendable. This is the bound, as a test.
#[test]
fn dw_177_a_recorded_spend_survives_a_rollback_and_an_unrecorded_one_leaves_the_refound_note_spendable() {
    let mut w = world("dw177");
    let sk = *w.me.spend_key();
    let spent = coinbase(&mut w.h, w.pk, 50 * COIN, 1, 0);
    let live = coinbase(&mut w.h, w.pk, 60 * COIN, 2, 0);
    let mut chain = Chain::default();
    chain.push("1", vec![spent.clone(), live.clone()], vec![]);
    for i in 2..=4 {
        chain.push(&format!("b{i}"), vec![], vec![]);
    }
    sync(&mut w.store, &w.key, &mut chain, &mut w.h).unwrap();
    assert_eq!(w.store.unspent_notes(&mut w.h, &sk).unwrap().len(), 2);
    // `confirm` records the first note's spend once it is final.
    let nf = spent.nullifier(&mut w.h, &sk).unwrap();
    w.store.mark_spent(&nf).unwrap();
    let unspent = w.store.unspent_notes(&mut w.h, &sk).unwrap();
    assert_eq!(unspent.iter().map(|n| n.commitment).collect::<Vec<_>>(), vec![live.commitment]);

    // A reorg off block 1: both notes are removed, then re-found on a chain that still pays them.
    let mut again = Chain::default();
    again.push("1-again", vec![spent.clone(), live.clone()], vec![]);
    for i in 2..=5 {
        again.push(&format!("c{i}"), vec![], vec![]);
    }
    let rep = sync(&mut w.store, &w.key, &mut again, &mut w.h).unwrap();
    assert_eq!((rep.rolled_back_to, rep.notes_removed), (Some(0), 2));
    assert_eq!(w.store.notes().unwrap().len(), 2, "both re-found");
    let unspent = w.store.unspent_notes(&mut w.h, &sk).unwrap();
    assert_eq!(unspent.iter().map(|n| n.commitment).collect::<Vec<_>>(), vec![live.commitment], "the recorded spend still holds; the other note is spendable");
}
