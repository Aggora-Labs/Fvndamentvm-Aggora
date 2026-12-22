//! ⭐ Story 22.12 (D-836, D-913): miners and Foundation payees are paid to ONE-TIME keys.
//!
//! A coinbase key is derived from the seed and the height; the scan finds it by the note's own `r` (no gap limit); a Foundation payee key is handed out once and found by a
//! window of 20 past the highest index; a note under such a key is never picked by an ordinary payment and is swept with the key its height or index names. What this buys is
//! "your address no longer lists what you mined or received"; the amount stays public. `[CANDIDATE]`; nothing clears I-9.
//! The miner's two tests (`story_22_12_the_miner_pays_the_key_of_the_height_it_mines_and_refuses_when_the_file_runs_out`, `story_22_12_a_template_for_another_height_than_the_key_is_asked_again`)
//! live inside `node/applications/agc_node/src/bin/agc_miner.rs`: the wallet crate does not depend on the node.
use std::path::PathBuf;
use std::time::Instant;

use agc_constants::Network;
use sha2::{Digest, Sha256};
use wallet::enc::ScanKey;
use wallet::hash::{from_u64, Field, Hasher};
use wallet::keys::{label, Keys, Role};
use wallet::note::Note;
use wallet::one_time::{self, Resolver};
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, PublicNote, ScanError, SourceError, Tip};
use wallet::send::{exclusions, is_one_time, select_note_excluding};
use wallet::store::{Kdf, Store};

const NET: Network = Network::LocalNet;
const COIN: u64 = 1_000_000_000;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- a scripted chain of public notes (one note or a few a block) --------------------------------------------------------------------

struct Blk {
    hash: Field,
    prev: Field,
    first_index: u64,
    notes: Vec<PublicNote>,
}

#[derive(Default)]
struct Chain {
    blocks: Vec<Blk>,
    /// A lie told when serving block `.0`: the amount of its first note is one too high.
    lie_at: Option<u64>,
}

impl Chain {
    fn push(&mut self, notes: Vec<Note>) {
        let height = self.blocks.len() as u64 + 1;
        let prev = self.blocks.last().map_or([0u8; 32], |b| b.hash);
        let first_index = self.blocks.last().map_or(0, |b| b.first_index + b.notes.len() as u64);
        let hash: Field = Sha256::digest([&prev[..], b"22.12", &height.to_le_bytes()].concat()).into();
        let public = notes
            .iter()
            .enumerate()
            .map(|(i, n)| PublicNote { leaf_index: first_index + i as u64, pk: n.pk, amount: n.amount, r: n.r, stamp: n.stamp, commitment: n.commitment })
            .collect();
        self.blocks.push(Blk { hash, prev, first_index, notes: public });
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
        Ok(BlockMeta { height, hash: b.hash, prev_hash: b.prev, epoch: wallet::view::epoch_of_height(NET, height), first_index: b.first_index, output_count: b.notes.len() as u32 })
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        Ok(self.blocks[height as usize - 1].notes.iter().map(|_| CompactOutput { tag: [0u8; 4], trailer: None, encrypted: false, slot: 0 }).collect())
    }
    fn full_outputs(&mut self, _height: u64, _positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Ok(Vec::new())
    }
    fn public_notes(&mut self, height: u64) -> Result<Vec<PublicNote>, SourceError> {
        let mut n = self.blocks[height as usize - 1].notes.clone();
        if self.lie_at == Some(height) {
            n[0].amount += 1;
        }
        Ok(n)
    }
    fn serves_encrypted_outputs(&self) -> bool {
        false
    }
}

struct Wallet {
    h: Hasher,
    entropy: Vec<u8>,
    keys: Keys,
    store: Store,
}

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-story-22-12-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.join("w.agcw")
}

fn wallet_with(name: &str, entropy: &[u8]) -> Wallet {
    let mut h = Hasher::new().unwrap();
    let keys = Keys::from_entropy(entropy, NET, &mut h).unwrap();
    let store = Store::create(&tmp(name), "pw", Kdf::TESTING, entropy, NET, keys.address(), true).unwrap();
    Wallet { h, entropy: entropy.to_vec(), keys, store }
}

fn fresh(name: &str) -> Wallet {
    let mut h = Hasher::new().unwrap();
    let (entropy, _) = Keys::generate(NET, &mut h).unwrap();
    wallet_with(name, &entropy)
}

fn epoch_at(height: u64) -> u32 {
    wallet::view::epoch_of_height(NET, height)
}

/// A coinbase note as the node derives it: `r` = the height it was mined at.
fn coinbase(h: &mut Hasher, pk: Field, mined: u64, in_block: u64) -> Note {
    Note::new(h, pk, 4_398 * COIN, from_u64(mined), epoch_at(in_block)).unwrap()
}

fn foundation_note(h: &mut Hasher, pk: Field, seq: u64, in_block: u64) -> Note {
    let r = h.sponge(&[wallet::hash::tag("AGC/v1/foundation-note"), from_u64(seq)]).unwrap();
    Note::new(h, pk, 12 * COIN, r, epoch_at(in_block)).unwrap()
}

// ---- 1. the derivation -----------------------------------------------------------------------------------------------------------------

#[test]
fn story_22_12_a_coinbase_key_is_derived_from_the_seed_and_the_height_and_no_two_heights_share_one() {
    let entropy = [0x11u8; 32];
    let heights = [1u64, 2, 1 << 32, u64::MAX];
    let indices = [0u32, 1, 19, 20, u32::MAX];
    // Known answers (LocalNet), written by an independent computation (HMAC-SHA512 in Python).
    let text = std::fs::read_to_string(root().join("wallet/tests/vectors/story_22_12_keys.txt")).unwrap();
    let rows: Vec<Vec<&str>> = text.lines().filter(|l| !l.starts_with('#') && !l.is_empty()).map(|l| l.split(' ').collect()).collect();
    assert_eq!(rows.len(), heights.len() + indices.len());
    for r in &rows {
        let sk = match r[0] {
            "coinbase" => Keys::coinbase_secret(&entropy, NET, r[1].parse().unwrap()).unwrap(),
            "foundation" => Keys::foundation_secret(&entropy, NET, r[1].parse().unwrap()).unwrap(),
            other => panic!("{other}"),
        };
        assert_eq!(hex(&*sk), r[2], "{} {}", r[0], r[1]);
    }
    // No two heights, no two indices and no two roles share a key; the three networks differ.
    let mut seen = std::collections::HashSet::new();
    for h in heights {
        for net in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            assert!(seen.insert(*Keys::coinbase_secret(&entropy, net, h).unwrap()), "coinbase {h} on {net:?} repeats a key");
        }
    }
    for i in indices {
        for net in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            assert!(seen.insert(*Keys::foundation_secret(&entropy, net, i).unwrap()), "foundation {i} on {net:?} repeats a key");
        }
    }
    // Never an award key, the spend key, or the address key's secret.
    let (spend, _) = Keys::secrets(&entropy, NET).unwrap();
    assert!(!seen.contains(&*spend));
    assert!(!seen.contains(&*Keys::award_secret(&entropy, NET, &from_u64(1)).unwrap()));
    // Each secret is a 248-bit element (so canonical) and the label of each role and network is its own.
    for sk in &seen {
        assert_eq!(sk[0], 0);
    }
    let mut labels = std::collections::HashSet::new();
    for net in [Network::MainNet, Network::TestNet, Network::LocalNet] {
        for role in [Role::Spend, Role::View, Role::Award, Role::Kem, Role::Change, Role::Coinbase, Role::Foundation] {
            assert!(labels.insert(label(net, role)), "{net:?} {role:?}");
        }
    }
    assert_eq!(label(Network::LocalNet, Role::Coinbase), b"AGC/v1/wallet/local/coinbase");
    assert_eq!(label(Network::MainNet, Role::Foundation), b"AGC/v1/wallet/main/foundation");
    // The public keys differ too (one Poseidon hash each), and the root-based and entropy-based forms agree.
    let mut h = Hasher::new().unwrap();
    let (a, b) = (Keys::coinbase_pk(&entropy, NET, 1, &mut h).unwrap(), Keys::coinbase_pk(&entropy, NET, 2, &mut h).unwrap());
    assert_ne!(a, b);
    let root = Keys::coinbase_root(&entropy, NET).unwrap();
    assert_eq!(*Keys::coinbase_secret_of(&root, NET, 2).unwrap(), *Keys::coinbase_secret(&entropy, NET, 2).unwrap());
    // A zero key is refused, as an award's is: the guard is in the one function both roles use.
    let source = std::fs::read_to_string(root_src("keys.rs")).unwrap();
    assert!(source.contains("fn one_time_secret") && source[source.find("fn one_time_secret").unwrap()..].contains("KeyError::DegenerateKey"));
}

fn root_src(file: &str) -> PathBuf {
    root().join("wallet/src").join(file)
}

// ---- 2. the scan finds a coinbase by its mined height ----------------------------------------------------------------------------------

#[test]
fn story_22_12_the_scan_finds_a_coinbase_note_by_its_mined_height_and_a_restore_finds_every_one() {
    let mut w = fresh("coinbase-scan");
    let stranger_entropy = [0x77u8; 32];
    let mut chain = Chain::default();
    let mut mine = Vec::new();
    for height in 1..=40u64 {
        let pk = Keys::coinbase_pk(&w.entropy, NET, height, &mut w.h).unwrap();
        let note = coinbase(&mut w.h, pk, height, height);
        mine.push(note.commitment);
        let mut notes = vec![note];
        // Three of a stranger's, with the same `r` and another key.
        if (5..=7).contains(&height) {
            let spk = Keys::coinbase_pk(&stranger_entropy, NET, height, &mut w.h).unwrap();
            notes.push(coinbase(&mut w.h, spk, height, height));
        }
        // A note under this wallet's key of height 50, in block 3: `r` names a height above the block's own, which no coinbase can have.
        if height == 3 {
            let pk50 = Keys::coinbase_pk(&w.entropy, NET, 50, &mut w.h).unwrap();
            notes.push(coinbase(&mut w.h, pk50, 50, height));
        }
        chain.push(notes);
    }
    // The 41st is paid to the wallet's ADDRESS key.
    let own = w.keys.address().pk;
    let to_address = coinbase(&mut w.h, own, 41, 41);
    chain.push(vec![to_address.clone()]);

    let key = ScanKey::from_keys(&w.keys).unwrap();
    let rep = sync(&mut w.store, &key, &mut chain, &mut w.h).unwrap();
    let notes = w.store.notes().unwrap();
    assert_eq!(notes.len(), 41, "40 one-time coinbases and the one to the address; the stranger's three and the height-50 note are not found");
    for c in mine.iter().chain([&to_address.commitment]) {
        assert!(notes.iter().any(|n| &n.commitment == c));
    }
    assert_eq!(rep.stats.one_time_found, 40);
    assert_eq!(rep.stats.public_notes, 40 + 3 + 1 + 1);
    // They are one-time notes, apart from the address note.
    assert_eq!(notes.iter().filter(|n| is_one_time(n, &w.keys.address().pk)).count(), 40);

    // A wallet restored from the phrase (the same entropy, an empty file) finds every one, with no list and no counter.
    let mut r = wallet_with("coinbase-restore", &w.entropy);
    let rkey = ScanKey::from_keys(&r.keys).unwrap();
    sync(&mut r.store, &rkey, &mut chain, &mut r.h).unwrap();
    assert_eq!(r.store.notes().unwrap().len(), 41, "a restore finds every block it ever mined");
    // The held one-time notes can be swept: each has the key its height names.
    let held = one_time::held(&r.store, &mut r.h).unwrap();
    assert_eq!(held.len(), 40);
    for (n, sk) in &held {
        assert_eq!(r.h.pk(sk).unwrap(), n.pk);
    }

    // A note this wallet's key names but whose opening is wrong is refused by Story 21.1's hash, and nothing from the block is stored.
    let mut liar = fresh("coinbase-forged");
    let pk = Keys::coinbase_pk(&liar.entropy, NET, 1, &mut liar.h).unwrap();
    let mut forged = Chain::default();
    let n = coinbase(&mut liar.h, pk, 1, 1);
    forged.push(vec![n]);
    forged.lie_at = Some(1);
    let lkey = ScanKey::from_keys(&liar.keys).unwrap();
    let err = sync(&mut liar.store, &lkey, &mut forged, &mut liar.h).err().expect("the forged note is refused");
    assert!(matches!(err.error, ScanError::BadSource(_)), "{err:?}");
    assert!(liar.store.notes().unwrap().is_empty());
}

// ---- 3. Foundation keys ----------------------------------------------------------------------------------------------------------------

#[test]
fn story_22_12_a_foundation_key_is_handed_over_once_and_a_restore_finds_a_payee_within_the_gap_of_20() {
    let mut w = fresh("foundation");
    // `foundation-pk` twice gives two keys and the counter 2; a failed derivation hands out nothing (the command derives first).
    assert_eq!(w.store.foundation_next(), 0);
    let first = Keys::foundation_pk(&w.entropy, NET, w.store.foundation_next(), &mut w.h).unwrap();
    assert_eq!(w.store.hand_out_foundation_index().unwrap(), 0);
    let second = Keys::foundation_pk(&w.entropy, NET, w.store.foundation_next(), &mut w.h).unwrap();
    assert_eq!(w.store.hand_out_foundation_index().unwrap(), 1);
    assert_ne!(first, second);
    assert_eq!(w.store.foundation_next(), 2);
    // The counter survives a restart; an older file (no counter) reads 0 (tests/award.rs removes the field and opens it).
    let path = w.store.path().to_path_buf();
    drop(w.store);
    assert_eq!(Store::open(&path, "pw").unwrap().foundation_next(), 2);
    // The command says what the key is and is not.
    let main = std::fs::read_to_string(root_src("main.rs")).unwrap();
    assert!(main.contains("Give this key to the Foundation's director for ONE payment; it is not your address."));
    assert!(main.contains("hand_out_foundation_index"));

    // A restore with no counter: indices 0, 5 and 19 are found (the window is 20 wide).
    let scan = |entropy: &[u8], name: &str, indices: &[u32], counter: u32| -> (Vec<Note>, u32) {
        let mut r = wallet_with(name, entropy);
        let mut chain = Chain::default();
        for (n, i) in indices.iter().enumerate() {
            let pk = Keys::foundation_pk(entropy, NET, *i, &mut r.h).unwrap();
            let note = foundation_note(&mut r.h, pk, n as u64, n as u64 + 1);
            chain.push(vec![note]);
        }
        let key = ScanKey::from_keys(&r.keys).unwrap().with_foundation_next(counter);
        sync(&mut r.store, &key, &mut chain, &mut r.h).unwrap();
        (r.store.notes().unwrap(), key.foundation_next())
    };
    let entropy = [0x42u8; 32];
    let (found, next) = scan(&entropy, "f-a", &[0, 5, 19], 0);
    assert_eq!(found.len(), 3);
    assert_eq!(next, 20);
    // 25 is found only after 5 moved the window to 26; alone, it is not.
    let (found, _) = scan(&entropy, "f-b", &[5, 25], 0);
    assert_eq!(found.len(), 2, "5 moves the window, so 25 is in it");
    let (found, _) = scan(&entropy, "f-c", &[25], 0);
    assert!(found.is_empty(), "25 alone is past the window of 20");
    // 45 is not found: a documented limit of a restore with no counter.
    let (found, _) = scan(&entropy, "f-d", &[5, 45], 0);
    assert_eq!(found.len(), 1, "45 is past the window 5 moved");
    // A stored counter widens it: with 30 handed out, 45 is within 30 + 20.
    let (found, next) = scan(&entropy, "f-e", &[45], 30);
    assert_eq!(found.len(), 1);
    assert_eq!(next, 46, "the counter is one past the highest found");
    // The raise: a scan that found a payee beyond the stored counter lifts it, so a hand-out never reuses a key.
    let mut w2 = fresh("raise");
    w2.store.raise_foundation_next(7).unwrap();
    w2.store.raise_foundation_next(3).unwrap();
    assert_eq!(w2.store.foundation_next(), 7, "never lowered");
}

// ---- 4. never picked by an ordinary payment --------------------------------------------------------------------------------------------

#[test]
fn story_22_12_a_note_under_a_one_time_key_is_never_picked_by_an_ordinary_payment() {
    let mut h = Hasher::new().unwrap();
    let entropy = [0x33u8; 32];
    let keys = Keys::from_entropy(&entropy, NET, &mut h).unwrap();
    let own = keys.address().pk;
    let cb_pk = Keys::coinbase_pk(&entropy, NET, 9, &mut h).unwrap();
    let fd_pk = Keys::foundation_pk(&entropy, NET, 0, &mut h).unwrap();
    let big_one_time = Note::new(&mut h, cb_pk, 5_000 * COIN, from_u64(9), 0).unwrap();
    let big_foundation = Note::new(&mut h, fd_pk, 6_000 * COIN, from_u64(77), 0).unwrap();
    let small_ordinary = Note::new(&mut h, own, 10 * COIN, from_u64(1), 0).unwrap();
    assert!(is_one_time(&big_one_time, &own) && is_one_time(&big_foundation, &own) && !is_one_time(&small_ordinary, &own));
    let notes = vec![big_one_time.clone(), big_foundation, small_ordinary.clone()];
    let award = [[0xAAu8; 32]];
    let exclude = exclusions(&notes, &own, &award);
    assert_eq!(exclude.len(), 3, "the award key first, then each one-time key once");
    assert_eq!(exclude[0], award[0]);
    assert!(exclude.contains(&cb_pk) && exclude.contains(&fd_pk) && !exclude.contains(&own));
    // Selection: a sufficient one-time note and an insufficient ordinary one is a shortfall, not a spend of the one-time note.
    let fee = wallet::send::fee_for_size(wallet::send::wire_size());
    let err = select_note_excluding(&notes, 1, 1_000 * COIN, fee, &exclude).unwrap_err();
    assert!(matches!(err, wallet::send::SendError::Insufficient { .. }), "{err:?}");
    // The one-input and the two-input selections both leave it.
    let err = wallet::pair_pay::select_pair_excluding(&notes, 1, 1_000 * COIN, fee, &exclude).unwrap_err();
    assert!(matches!(err, wallet::send::SendError::Insufficient { .. }), "{err:?}");
    // The preview reads the same list.
    let err = wallet::value::preview(&notes, 1, 1_000 * COIN, fee, 7, &exclude).unwrap_err();
    assert!(matches!(err, wallet::send::SendError::Insufficient { .. }), "{err:?}");
    // The ordinary note alone, within its means, is picked: the exclusion takes only the one-time ones.
    let ok = select_note_excluding(&notes, 1, COIN, fee, &exclude).unwrap();
    assert_eq!(notes[ok.index].commitment, small_ordinary.commitment);
    // The route builds `Spendable` through the one function, and the CLI lists the one-time notes apart.
    let route = std::fs::read_to_string(root_src("route.rs")).unwrap();
    assert!(route.contains("send::exclusions(&notes, &keys.address().pk"));
    let main = std::fs::read_to_string(root_src("main.rs")).unwrap();
    assert!(main.contains("paid to a one-time key"));
}

// ---- 5. the sweep's key ----------------------------------------------------------------------------------------------------------------

#[test]
fn story_22_12_a_one_time_note_is_swept_with_the_key_its_height_or_index_names() {
    let mut h = Hasher::new().unwrap();
    let entropy = [0x55u8; 32];
    let mut resolver = Resolver::new(&entropy, NET, 0).unwrap();
    // A coinbase: the key of the height `r` names; the sweep's key opens the note (`hash_pk(sk) == pk`).
    let pk = Keys::coinbase_pk(&entropy, NET, 123, &mut h).unwrap();
    let cb = Note::new(&mut h, pk, 4_398 * COIN, from_u64(123), 0).unwrap();
    let sk = resolver.secret_for(&cb, &mut h).unwrap().expect("a coinbase of this wallet");
    assert_eq!(h.pk(&sk).unwrap(), cb.pk);
    assert_eq!(*sk, *Keys::coinbase_secret(&entropy, NET, 123).unwrap());
    // The right key with the wrong `r`: not this note's height, so refused.
    let wrong_r = Note::new(&mut h, pk, 4_398 * COIN, from_u64(124), 0).unwrap();
    assert!(resolver.secret_for(&wrong_r, &mut h).unwrap().is_none());
    // A Foundation note: the index is found by trying 0 up to the counter, the window of 20 and 10,000 more.
    let fpk = Keys::foundation_pk(&entropy, NET, 7, &mut h).unwrap();
    let fd = Note::new(&mut h, fpk, 12 * COIN, from_u64(5), 0).unwrap();
    let sk = resolver.secret_for(&fd, &mut h).unwrap().expect("a Foundation key within the window");
    assert_eq!(*sk, *Keys::foundation_secret(&entropy, NET, 7).unwrap());
    // Beyond the window nothing is found; with the counter that far, it is.
    let far = Keys::foundation_pk(&entropy, NET, 10_021, &mut h).unwrap();
    let far_note = Note::new(&mut h, far, 12 * COIN, from_u64(6), 0).unwrap();
    assert!(resolver.secret_for(&far_note, &mut h).unwrap().is_none(), "past next + 20 + 10,000");
    assert!(Resolver::new(&entropy, NET, 5).unwrap().secret_for(&far_note, &mut h).unwrap().is_some());
    // A note of another wallet is refused: its coinbase key, its Foundation key, and a stranger's address key.
    let other = [0x99u8; 32];
    let opk = Keys::coinbase_pk(&other, NET, 123, &mut h).unwrap();
    let theirs = Note::new(&mut h, opk, 4_398 * COIN, from_u64(123), 0).unwrap();
    assert!(resolver.secret_for(&theirs, &mut h).unwrap().is_none());
    let ofpk = Keys::foundation_pk(&other, NET, 3, &mut h).unwrap();
    let theirs = Note::new(&mut h, ofpk, 12 * COIN, from_u64(5), 0).unwrap();
    assert!(resolver.secret_for(&theirs, &mut h).unwrap().is_none());
    // The sweep route asks the resolver when the note is no award's, and says what it refuses.
    let route = std::fs::read_to_string(root_src("route.rs")).unwrap();
    assert!(route.contains("crate::one_time::Resolver::of_store(store)") && route.contains("so it is not swept"));
    // DW-2184: one sweep per anchor root is in the route and the store.
    assert!(route.contains("payments_to_self_on_this_root") && std::fs::read_to_string(root_src("store.rs")).unwrap().contains("fn payments_to_self_on_this_root"));
}

// ---- 6. owns_pk is a set lookup --------------------------------------------------------------------------------------------------------

#[test]
fn story_22_12_owns_pk_is_a_set_lookup() {
    let source = std::fs::read_to_string(root_src("enc.rs")).unwrap();
    assert!(source.contains("pub award_pks: HashSet<Field>"), "the award keys are a set");
    assert!(!source.contains("award_pks: Vec<Field>"), "and no list");
    let mut h = Hasher::new().unwrap();
    let (_, keys) = Keys::generate(NET, &mut h).unwrap();
    let pks: Vec<Field> = (0..100_000u64).map(|i| from_u64(i + 1_000_000)).collect();
    let key = ScanKey::from_keys(&keys).unwrap().with_award_pks(pks.clone());
    let t = Instant::now();
    let hits = pks.iter().filter(|p| key.owns_pk(p)).count();
    assert_eq!(hits, 100_000);
    assert!(!key.owns_pk(&from_u64(5)));
    assert!(key.owns_pk(&keys.address().pk));
    assert!(t.elapsed().as_secs_f64() < 1.0, "100,000 lookups in {:?} `[ESTIMATE]`", t.elapsed());
}

// ---- 9. the documents ------------------------------------------------------------------------------------------------------------------

#[test]
fn story_22_12_the_docs_say_what_this_buys_and_what_it_does_not() {
    let design = std::fs::read_to_string(root().join("docs/design.md")).unwrap();
    let from = design.find("Mining and Foundation payments: one-time keys (Story 22.12").expect("the section of docs/design.md");
    let section = &design[from..];
    let section = &section[..section.find("\n#### The launch row").unwrap_or(section.len())];
    assert!(section.contains("your address no longer lists what you mined or received"));
    assert!(section.contains("[READ]") && section.contains("[INFERRED]"), "the Monero paragraph marks what was read and what was inferred");
    // The bullet opens the sentence ("**The amount stays public.**"): read without regard to case (owed run, 2026-12-10).
    assert!(section.to_lowercase().contains("the amount stays public") && section.contains("L2"));
    assert!(section.contains("monero_rx"), "the reading names the code it read");
    let ux = std::fs::read_to_string(root().join("docs/wallet/wallet-ux.md")).unwrap();
    let from = ux.find("Mining and Foundation payments (Story 22.12").expect("the section of docs/wallet/wallet-ux.md");
    let ux_section = &ux[from..];
    let ux_section = &ux_section[..ux_section.find("\n## ").unwrap_or(ux_section.len())];
    assert!(ux_section.contains("your address no longer lists what you mined or received"));
    assert!(ux_section.contains("A payout is public with its amount, and the sweep delays the link to your next payment without breaking it."));
    for text in [section, ux_section] {
        assert!(!text.to_lowercase().contains("hides") && !text.to_lowercase().contains("hide the miner"), "no claim that anything hides the miner");
    }
    let readme = std::fs::read_to_string(root().join("wallet/README.md")).unwrap();
    assert!(readme.contains("coinbase-keys") && readme.contains("foundation-pk"));
}
