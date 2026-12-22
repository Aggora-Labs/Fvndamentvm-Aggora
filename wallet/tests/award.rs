//! Story 9.13 (D-141): the wallet binds a fresh one-time key per award (W-1), finds a release paid to it, never lets an ordinary payment
//! spend it, sweeps it alone at its age to its own address with a random city (W-2), and never reuses a key (W-3).
//!
//! The chain is scripted (public notes only, as the gRPC source serves today); the sweep builds a REAL PLONK proof with the pinned `agc_prover`.
//! Run: `cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets cargo test --release --test award`.
mod common;
use std::path::PathBuf;
use std::sync::Mutex;

use agc_constants::Network;
use wallet::enc::ScanKey;
use wallet::pair_state::{PairTx, Payee};
use wallet::plonk::pay::{OFF_FLAG, WIRE_LEN};
use wallet::hash::{from_u64, tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, PublicNote, SourceError, Tip};
use wallet::send::*;
use wallet::store::{Kdf, Store};

const COIN: u64 = 1_000_000_000;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-award-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ---- a scripted chain of public notes -------------------------------------------------------------------------------------------

/// The scripted chain is LocalNet's (10 blocks an epoch): a block's served epoch is the one its height gives (Story 21.1).
const NET: Network = Network::LocalNet;

struct Blk {
    hash: Field,
    prev: Field,
    first_index: u64,
    notes: Vec<PublicNote>,
}

#[derive(Default)]
struct Chain {
    blocks: Vec<Blk>,
}

impl Chain {
    /// A block of `notes` in `epoch`: empty blocks are laid down first until the next height is in it.
    fn push(&mut self, epoch: u32, notes: &[Note]) {
        while wallet::view::epoch_of_height(NET, self.blocks.len() as u64 + 1) < epoch {
            self.append(&[]);
        }
        assert_eq!(wallet::view::epoch_of_height(NET, self.blocks.len() as u64 + 1), epoch, "the chain is already past epoch {epoch}");
        self.append(notes);
    }

    fn append(&mut self, notes: &[Note]) {
        let height = self.blocks.len() as u64 + 1;
        let prev = self.blocks.last().map_or([0u8; 32], |b| b.hash);
        let first_index = self.blocks.last().map_or(0, |b| b.first_index + b.notes.len() as u64);
        let mut hash = [0u8; 32];
        hash[..8].copy_from_slice(&height.to_le_bytes());
        let notes = notes
            .iter()
            .enumerate()
            .map(|(i, n)| PublicNote { leaf_index: first_index + i as u64, pk: n.pk, amount: n.amount, r: n.r, stamp: n.stamp, commitment: n.commitment })
            .collect();
        self.blocks.push(Blk { hash, prev, first_index, notes });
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
        let b = &self.blocks[height as usize - 1];
        let epoch = wallet::view::epoch_of_height(NET, height);
        Ok(BlockMeta { height, hash: b.hash, prev_hash: b.prev, epoch, first_index: b.first_index, output_count: b.notes.len() as u32 })
    }
    fn compact_outputs(&mut self, _: u64) -> Result<Vec<CompactOutput>, SourceError> {
        Ok(vec![])
    }
    fn full_outputs(&mut self, _: u64, _: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Ok(vec![])
    }
    fn public_notes(&mut self, height: u64) -> Result<Vec<PublicNote>, SourceError> {
        Ok(self.blocks[height as usize - 1].notes.clone())
    }
    fn serves_encrypted_outputs(&self) -> bool {
        false
    }
}

fn release(h: &mut Hasher, pk: Field, due: u64, c: Field, epoch: u32) -> Note {
    let r = h.sponge(&[tag("AGC/v1/release-note"), c, from_u64(2500)]).unwrap();
    Note::new(h, pk, due, r, epoch).unwrap()
}

struct World {
    h: Hasher,
    entropy: Vec<u8>,
    me: Keys,
    store: Store,
    path: PathBuf,
}

fn world(name: &str) -> World {
    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let path = tmp(name).join("w.agcw");
    let store = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::MainNet, me.address(), true).unwrap();
    World { h, entropy: entropy.to_vec(), me, store, path }
}

impl World {
    /// Binds an award key the way `wallet award-pk` does.
    fn bind(&mut self, c: Field) -> Field {
        let pk = Keys::award_pk(&self.entropy, agc_constants::Network::MainNet, &c, &mut self.h).unwrap();
        self.store.record_award(&c, &pk).unwrap();
        pk
    }
    fn scan_key(&self) -> ScanKey {
        ScanKey::from_keys(&self.me).unwrap().with_award_pks(self.store.award_pks().unwrap())
    }
}

// ---- W-1, W-3: one key per award --------------------------------------------------------------------------------------------------

#[test]
fn two_awards_to_one_wallet_bind_two_different_keys_and_neither_is_the_address_key() {
    let mut w = world("keys");
    let (c1, c2) = ([1u8; 32], [2u8; 32]);
    let (p1, p2) = (w.bind(c1), w.bind(c2));
    assert_ne!(p1, p2);
    assert_ne!(p1, w.me.address().pk);
    assert_ne!(p2, w.me.address().pk);
    // Deterministic: a restore from the same seed and the same C gives the same key (D-141 2.7).
    assert_eq!(Keys::award_pk(&w.entropy, agc_constants::Network::MainNet, &c1, &mut w.h).unwrap(), p1);
    // Another seed gives another key.
    let (e2, _) = Keys::generate(agc_constants::Network::MainNet, &mut w.h).unwrap();
    assert_ne!(Keys::award_pk(&e2, agc_constants::Network::MainNet, &c1, &mut w.h).unwrap(), p1);
    // The award key is not the spend key.
    assert_ne!(*Keys::award_secret(&w.entropy, agc_constants::Network::MainNet, &c1).unwrap(), *w.me.spend_key());
}

#[test]
fn binding_the_same_award_again_is_idempotent_and_the_list_survives_a_reopen() {
    let mut w = world("idem");
    let c = [7u8; 32];
    let pk = Keys::award_pk(&w.entropy, agc_constants::Network::MainNet, &c, &mut w.h).unwrap();
    assert!(w.store.record_award(&c, &pk).unwrap(), "first time: new");
    assert!(!w.store.record_award(&c, &pk).unwrap(), "second time: nothing changes");
    assert_eq!(w.store.awards().unwrap(), vec![(c, pk)]);
    // W-3: the same code with another key, or the same key for another code, is refused.
    assert!(w.store.record_award(&c, &[9u8; 32]).is_err());
    assert!(w.store.record_award(&[8u8; 32], &pk).is_err());
    drop(w.store); // Story 18.5: one process holds a store at a time
    let reopened = Store::open(&w.path, "pw").unwrap();
    assert_eq!(reopened.awards().unwrap(), vec![(c, pk)]);
    assert_eq!(reopened.award_c_for_pk(&pk).unwrap(), Some(c));
}

#[test]
fn a_version_1_store_opens_with_no_awards_and_is_written_back_as_the_current_version() {
    use argon2::{Algorithm, Argon2, Params, Version};
    use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, XChaCha20Poly1305, XNonce};
    let mut w = world("v1");
    w.store.set_last_scanned_height(0).unwrap();
    let c = [3u8; 32];
    w.bind(c);
    // Rebuild the file the way version 1 wrote it: version byte 1 and a state with no `awards`.
    let bytes = std::fs::read(&w.path).unwrap();
    let (header, ct) = bytes.split_at(57);
    let kdf = Kdf::TESTING;
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(kdf.m_kib, kdf.t, kdf.p, Some(32)).unwrap())
        .hash_password_into(b"pw", &header[17..33], &mut key)
        .unwrap();
    let cipher = XChaCha20Poly1305::new((&key).into());
    let plain = cipher.decrypt(XNonce::from_slice(&header[33..57]), Payload { msg: ct, aad: header }).unwrap();
    let mut state: serde_json::Value = serde_json::from_slice(&plain).unwrap();
    assert!(state.as_object_mut().unwrap().remove("awards").is_some());
    // Story 3.7: and no `tree` either (version 3 added it): a version 1 file reads as having none.
    state.as_object_mut().unwrap().remove("tree");
    // Story 24.7b: nor `pairs` (version 4 added it).
    state.as_object_mut().unwrap().remove("pairs");
    // Story 22.12: nor `foundation_next` (version 5 added it).
    state.as_object_mut().unwrap().remove("foundation_next");
    let mut h1 = header.to_vec();
    assert_eq!(h1[4], 5, "Story 22.12: the current version is 5");
    h1[4] = 1;
    h1[33..57].copy_from_slice(&[5u8; 24]);
    let ct1 = cipher.encrypt(XNonce::from_slice(&[5u8; 24]), Payload { msg: &serde_json::to_vec(&state).unwrap(), aad: &h1 }).unwrap();
    h1.extend_from_slice(&ct1);
    let old = w.path.with_file_name("old.agcw");
    std::fs::write(&old, &h1).unwrap();

    let mut s = Store::open(&old, "pw").expect("a version 1 file opens");
    assert!(s.awards().unwrap().is_empty());
    assert_eq!(s.address().unwrap(), *w.me.address());
    s.record_award(&c, &[4u8; 32]).unwrap();
    assert_eq!(std::fs::read(&old).unwrap()[4], 5, "saved back as the current version (5, Story 22.12)");
    assert!(!s.has_tree(), "a file from before the tree keeps none until a scan builds one");
    drop(s); // Story 18.5: one process holds a store at a time
    assert_eq!(Store::open(&old, "pw").unwrap().awards().unwrap().len(), 1);
}

// ---- the scan -----------------------------------------------------------------------------------------------------------------------

#[test]
fn the_scan_finds_a_release_paid_to_a_bound_award_key_and_not_one_paid_to_an_unbound_key() {
    let mut w = world("scan");
    let (c_bound, c_unbound) = ([1u8; 32], [2u8; 32]);
    let pk_bound = w.bind(c_bound);
    let pk_unbound = Keys::award_pk(&w.entropy, agc_constants::Network::MainNet, &c_unbound, &mut w.h).unwrap();
    let rel = release(&mut w.h, pk_bound, 5 * COIN, c_bound, 4);
    let missed = release(&mut w.h, pk_unbound, 6 * COIN, c_unbound, 4);
    let mine = Note::new(&mut w.h, w.me.address().pk, 7 * COIN, from_u64(1), 4).unwrap();
    let mut chain = Chain::default();
    chain.push(4, &[rel.clone(), missed, mine.clone()]);
    let key = w.scan_key();
    let rep = sync(&mut w.store, &key, &mut chain, &mut w.h).unwrap();
    assert_eq!(rep.found.len(), 2);
    let notes = w.store.notes().unwrap();
    assert!(notes.iter().any(|n| n.commitment == rel.commitment && n.pk == pk_bound), "the release is found and carries the key that opens it");
    assert!(notes.iter().any(|n| n.commitment == mine.commitment));
    // A wallet that has not bound the key never sees it (the scan keeps only the address key).
    let mut w2 = world("scan-unbound");
    let key2 = ScanKey::from_keys(&w2.me).unwrap();
    let rep2 = sync(&mut w2.store, &key2, &mut chain, &mut w2.h).unwrap();
    assert!(rep2.found.is_empty());
}

// ---- the selector -------------------------------------------------------------------------------------------------------------------

#[test]
fn an_ordinary_payment_never_selects_an_award_note() {
    let mut w = world("select");
    let pk = w.bind([1u8; 32]);
    let award = Note::new(&mut w.h, pk, 900 * COIN, from_u64(1), 3).unwrap();
    let plain = Note::new(&mut w.h, w.me.address().pk, 100 * COIN, from_u64(2), 3).unwrap();
    let fee = fee_for_size(wire_size());
    let notes = vec![award.clone(), plain.clone()];
    // Unfiltered, the larger award note is the only one that covers 400: the old selector would take it.
    assert_eq!(select_note(&notes, 15, 400 * COIN, fee).unwrap().index, 0);
    // Excluding award keys, no note covers it, and the shortfall is named.
    assert!(matches!(select_note_excluding(&notes, 15, 400 * COIN, fee, &[pk]), Err(SendError::Insufficient { .. })));
    // When the ordinary note covers, it is chosen, and the index is into the ORIGINAL slice.
    let notes = vec![award, plain];
    assert_eq!(select_note_excluding(&notes, 15, 10 * COIN, fee, &[pk]).unwrap().index, 1);
}

// ---- the sweep ----------------------------------------------------------------------------------------------------------------------

struct Tree {
    zero: Vec<Field>,
    nodes: std::collections::HashMap<(usize, u64), Field>,
}

fn node(h: &mut Hasher, l: &Field, r: &Field) -> Field {
    h.sponge(&[tag("AGC/v1/node"), *l, *r]).unwrap()
}

impl Tree {
    fn new(h: &mut Hasher) -> Tree {
        let mut zero = vec![[0u8; 32]];
        for l in 0..TREE_DEPTH {
            let z = zero[l];
            zero.push(node(h, &z, &z));
        }
        Tree { zero, nodes: Default::default() }
    }
    fn get(&self, level: usize, i: u64) -> Field {
        self.nodes.get(&(level, i)).copied().unwrap_or(self.zero[level])
    }
    fn insert(&mut self, h: &mut Hasher, index: u64, leaf: Field) {
        let (mut i, mut cur) = (index, leaf);
        self.nodes.insert((0, i), cur);
        for level in 0..TREE_DEPTH {
            let sib = self.get(level, i ^ 1);
            cur = if i & 1 == 1 { node(h, &sib, &cur) } else { node(h, &cur, &sib) };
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

fn proving() -> std::sync::MutexGuard<'static, ()> {
    static L: Mutex<()> = Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

/// A release is found in the epoch it is released (age 0) and swept in that epoch.
#[test]
fn a_release_is_found_and_swept_in_the_epoch_it_was_released_and_no_output_links_to_the_address_key() {
    let _g = proving();
    let mut w = world("sweep");
    let epoch = 9;
    let mut c = [0x42u8; 32];
    c[0] = 0; // a field element
    let pk = w.bind(c);
    let rel = release(&mut w.h, pk, 50 * COIN, c, epoch);
    let mut chain = Chain::default();
    chain.push(epoch, &[rel.clone()]);
    let key = w.scan_key();
    sync(&mut w.store, &key, &mut chain, &mut w.h).unwrap();
    let found = w.store.notes().unwrap().remove(0);
    assert_eq!(found.commitment, rel.commitment);

    // The plan: age 0, owed 0, a roster city.
    let pks = w.store.award_pks().unwrap();
    let plan = plan_sweep(&[found.clone()], &pks, epoch).unwrap();
    assert_eq!((plan.note_index, plan.age, plan.owed), (0, 0, 0));
    assert!(plan.city < ROSTER_SIZE);

    // The sweep: the award key opens the note; the build spends it alone.
    let sk = Keys::award_secret(&w.entropy, agc_constants::Network::MainNet, &c).unwrap();
    let mut tree = Tree::new(&mut w.h);
    tree.insert(&mut w.h, found.leaf_index.unwrap(), found.commitment);
    let look = |n: &Note| n.leaf_index.map(|i| tree.membership(i));
    let built = build_sweep(&mut w.h, &w.me, &found, &sk, epoch, plan.city, &look, &common::prover()).expect("a sweep is built");
    assert_eq!(built.wire.len(), WIRE_LEN);
    let s = &built.statement;
    // The age is private now (the circuit takes it as a witness): the plan and the selection say it, the statement does not carry it.
    assert_eq!((built.selection.age, s.owed, u32::from(s.city)), (0, 0, plan.city));
    assert_eq!(s.nullifier, found.nullifier(&mut w.h, &sk).unwrap(), "spent under the award key");
    assert_ne!(s.nullifier, found.nullifier(&mut w.h, w.me.spend_key()).unwrap());
    // Value: the whole note less the fee goes to the wallet's own address; nothing is left as change.
    assert_eq!(built.change_note.amount, 0);
    assert_eq!(u128::from(found.amount), u128::from(s.fee) + u128::from(s.owed) + u128::from(plan.receives) + 0);
    // No output links to a key: neither pk appears anywhere in the bytes a node sees.
    let contains = |needle: &Field| built.wire.windows(32).any(|win| win == needle);
    assert!(!contains(&pk), "the award key is not on the wire");
    assert!(!contains(&w.me.address().pk), "the address key is not on the wire");
    // DW-1833: a sweep makes no pair and says nothing to itself: flag 0, no handshake trailer, 751 B.
    assert!(s.trailer.is_none() && built.wire[OFF_FLAG] == 0, "a sweep carries no handshake trailer");
    // The main output is sealed as change is (found by the wallet's change secret, with no pair): the wallet's own scan rule finds it, and the thrown-away zero
    // change it cannot.
    let tx = PairTx { epoch, trailer: None, outputs: vec![s.out0.clone(), s.out1.clone()] };
    let mut payee = Payee::new(w.me.pair_keys().clone());
    let swept = payee.process_block(&mut w.h, &[tx], 1).unwrap();
    assert_eq!(swept.len(), 1, "only the main output is this wallet's");
    assert_eq!(swept[0].note.amount, plan.receives);
    assert_eq!(swept[0].note.commitment, built.recipient_commitment);
}

#[test]
fn a_sweep_after_the_release_epoch_still_plans_and_says_the_owed_it_will_publish() {
    let mut w = world("late");
    let c = [5u8; 32];
    let pk = w.bind(c);
    let rel = release(&mut w.h, pk, 50 * COIN, c, 3);
    let plan = plan_sweep(&[rel.clone()], &[pk], 5).unwrap();
    assert_eq!(plan.age, 2);
    // Story 24.7a (D-909): the age is no longer published, so the plan says the owed amount it WILL publish (which narrows where the note came from), not "an age of 2".
    assert!(plan.owed > 0, "a release two epochs old owes demurrage");
    assert!(plan.message.contains(&format!("publishes owed {}", plan.owed)), "{}", plan.message);
    assert!(plan.message.contains("2 epoch(s) old") && plan.message.contains("the age itself is not published"), "{}", plan.message);
    assert!(!plan.message.contains("age of 2"), "{}", plan.message);
    // No award note at all: a plain refusal.
    let plain = Note::new(&mut w.h, w.me.address().pk, 50 * COIN, from_u64(1), 3).unwrap();
    assert!(matches!(plan_sweep(&[plain], &[pk], 5), Err(SendError::NoAwardNote)));
    // A note too small to pay its fee is refused before any proving.
    let tiny = release(&mut w.h, pk, 1, c, 5);
    assert!(matches!(plan_sweep(&[tiny], &[pk], 5), Err(SendError::Insufficient { .. })));
}

#[test]
fn the_sweep_city_is_drawn_from_the_whole_roster_not_a_fixed_one() {
    let cities: std::collections::BTreeSet<u32> = (0..200).map(|_| random_roster_city()).collect();
    assert!(cities.iter().all(|c| *c < ROSTER_SIZE));
    assert!(cities.len() > 150, "200 draws from 28,414 cities are almost all different, got {}", cities.len());
}
