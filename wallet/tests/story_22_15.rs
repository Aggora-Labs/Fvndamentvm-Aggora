//! Story 22.15 (D-836, L9): **a payment the sender hid can be recovered, and discovery is not promised.** `[CANDIDATE]`: nothing clears I-9.
//!
//! The scan finds a payment by its tag and its ciphertext; a payment made with a wrong tag or a broken ciphertext is not found. `import-note` records the OPENING the sender's
//! `sent` prints (`wallet::import`), and the scan then stores the note when it reads the block whose output has that commitment, by the commitment alone. These tests run the
//! wallet's own scan ([`wallet::scan::sync`]) over a scripted chain (the fixture of `tests/story_24_7b.rs`, copied: a shared module is not this story's) and the library
//! behind the command; the command's own argument checks are run through the binary (they refuse before any file or node is touched). The binary's `scan --counts` against
//! a live node is the ten-node legs' (Stories 22.21 to 22.25). Each comment names the wrong behaviour the test would catch.
use agc_constants::Network;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use wallet::enc::ScanKey;
use wallet::hash::{tag, Field, Hasher};
use wallet::import::{import_note, parse_opening, Opening};
use wallet::keys::{Address, Keys};
use wallet::pair::{seal_change, PairAddress, PairOutput, TRAILER_LEN};
use wallet::pair_state::{ImportRec, Payee, PayeeSnapshot, Payer, MAX_IMPORTS};
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, HeaderAnswer, SourceError, Tip};
use wallet::send::{Paid, TREE_DEPTH};
use wallet::store::{Kdf, SentRecord, Store};

const NET: Network = Network::LocalNet;
const VALUE: u64 = 5_000_000_000;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-story-22-15-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn rseed() -> [u8; 32] {
    use rand::RngCore;
    let mut r = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut r);
    r
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

// ---- a scripted chain (as tests/story_24_7b.rs) ----------------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Sealed {
    out: PairOutput,
    trailer: Option<Box<[u8; TRAILER_LEN]>>,
}

#[derive(Clone)]
struct Block {
    hash: Field,
    prev: Field,
    outputs: Vec<Sealed>,
}

#[derive(Clone, Default)]
struct Chain {
    blocks: Vec<Block>,
    /// Story 16.40: serve the note tree (the leaves of each block and the tip's root), as a node does, so the scan keeps a tree and a spent note's membership path can be
    /// read. Off by default, so every other test of this file scans exactly as it did.
    tree: bool,
}

/// The root of the tree of `leaves` by the README 3.3 fold (a copy of `tests/tree.rs::hand_root`, the independent oracle).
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

impl Chain {
    fn push(&mut self, label: &str, outputs: Vec<Sealed>) {
        let h = self.blocks.len() as u64 + 1;
        let prev = self.blocks.last().map(|b| b.hash).unwrap_or([0u8; 32]);
        let hash: Field = Sha256::digest([&prev[..], label.as_bytes(), &h.to_le_bytes()].concat()).into();
        self.blocks.push(Block { hash, prev, outputs });
    }
    fn pad(&mut self, n: u64) {
        for _ in 0..n {
            self.push("pad", vec![]);
        }
    }
    fn tip_height(&self) -> u64 {
        self.blocks.len() as u64
    }
    fn first_index(&self, height: u64) -> u64 {
        self.blocks[..height as usize - 1].iter().map(|b| b.outputs.len() as u64).sum()
    }
}

impl ChainSource for Chain {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        Ok(Tip { height: self.tip_height(), hash: self.blocks.last().map(|b| b.hash).unwrap_or([0u8; 32]) })
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        let b = self.blocks.get(height as usize - 1).ok_or(SourceError(format!("no block {height}")))?;
        Ok(BlockMeta {
            height,
            hash: b.hash,
            prev_hash: b.prev,
            epoch: wallet::view::epoch_of_height(NET, height),
            first_index: self.first_index(height),
            output_count: b.outputs.len() as u32,
        })
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        let b = &self.blocks[height as usize - 1];
        Ok(b.outputs.iter().enumerate().map(|(i, o)| CompactOutput { tag: o.out.tag, trailer: o.trailer.clone(), encrypted: true, slot: (i % 2) as u8 }).collect())
    }
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        let b = &self.blocks[height as usize - 1];
        Ok(positions.iter().map(|&p| FullOutput { commitment: b.outputs[p as usize].out.commitment, ciphertext: b.outputs[p as usize].out.ciphertext }).collect())
    }
    fn block_header(&mut self, _height: u64) -> Result<HeaderAnswer, SourceError> {
        Ok(HeaderAnswer::NotOffered)
    }
    fn serves_tree(&self) -> bool {
        self.tree
    }
    fn block_leaves(&mut self, height: u64) -> Result<Option<Vec<Field>>, SourceError> {
        Ok(self.tree.then(|| self.blocks[height as usize - 1].outputs.iter().map(|o| o.out.commitment).collect()))
    }
    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        if !self.tree {
            return Ok(None);
        }
        let all: Vec<Field> = self.blocks.iter().flat_map(|b| b.outputs.iter().map(|o| o.out.commitment)).collect();
        Ok(Some(hand_root(&mut Hasher::new().unwrap(), &all)))
    }
}

// ---- a wallet and a payment ------------------------------------------------------------------------------------------------------------------------

struct Wallet {
    keys: Keys,
    entropy: Vec<u8>,
    key: ScanKey,
    path: PathBuf,
    store: Store,
}

impl Wallet {
    fn new(h: &mut Hasher, dir: &Path, name: &str) -> Wallet {
        let (entropy, keys) = Keys::generate(NET, h).unwrap();
        let path = dir.join(format!("{name}.agcw"));
        let store = Store::create(&path, "pw", Kdf::TESTING, &entropy[..], NET, keys.address(), true).unwrap();
        let key = ScanKey::from_keys(&keys).unwrap();
        Wallet { keys, entropy: entropy.to_vec(), key, path, store }
    }
    /// Close the file and open it again. The old `Store` is dropped BEFORE the file is opened (Story 18.5: one holder of a wallet file at a time).
    fn reopen(self, h: &mut Hasher) -> Wallet {
        let Wallet { keys: _, entropy, key, path, store } = self;
        drop(store);
        let store = Store::open(&path, "pw").unwrap();
        let keys = Keys::from_entropy(&entropy, NET, h).unwrap();
        Wallet { keys, entropy, key, path, store }
    }
    fn scan(&mut self, h: &mut Hasher, chain: &mut Chain) -> wallet::scan::ScanReport {
        sync(&mut self.store, &self.key, chain, h).unwrap_or_else(|e| panic!("the scan failed: {}", e.error))
    }
    fn held(&self) -> Vec<(Field, u64, Option<u64>)> {
        let mut v: Vec<_> = self.store.notes().unwrap().iter().map(|n| (n.commitment, n.amount, n.leaf_index)).collect();
        v.sort();
        v
    }
}

fn opening_of(o: &PaymentMade) -> Opening {
    Opening { commitment: o.commitment, amount: o.amount, rseed: o.rseed, stamp: o.stamp }
}

/// What the sender's `sent` prints for a payment.
struct PaymentMade {
    commitment: Field,
    amount: u64,
    rseed: [u8; 32],
    stamp: u32,
    sent: SentRecord,
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    WrongTag,
    BrokenCiphertext,
}

/// A first payment from a new payer to `to`, mined in the next block with the given fault, and a change output of nobody's here.
fn pay(h: &mut Hasher, chain: &mut Chain, to: &PairAddress, value: u64, fault: Fault) -> PaymentMade {
    let mut payer = Payer::new();
    let epoch = wallet::view::epoch_of_height(NET, chain.tip_height() + 1);
    let rs = rseed();
    let mut out = payer.pay(h, to, value, &rs, epoch).unwrap();
    let commitment = out.output.commitment;
    match fault {
        Fault::None => {}
        Fault::WrongTag => out.output.tag[0] ^= 1,
        Fault::BrokenCiphertext => out.output.ciphertext[0] ^= 1,
    }
    let stranger = Keys::generate(NET, h).unwrap().1;
    let change = seal_change(h, &rseed(), &stranger.address().pk, VALUE, &rseed(), epoch).unwrap();
    chain.push("pay", vec![Sealed { out: out.output.clone(), trailer: out.trailer.map(Box::new) }, Sealed { out: change.clone(), trailer: None }]);
    let sent = SentRecord {
        paid: Paid { recipient: Address { pk: to.pk, pk_d: to.pk_d }, amount: value, rseed: rs, stamp: epoch },
        commitment,
        change_commitment: change.commitment,
        payment: "payment-1".into(),
        network: NET,
        anchor_height: None,
        anchor_leaves: None,
    };
    PaymentMade { commitment, amount: value, rseed: rs, stamp: epoch, sent }
}

/// Bob's wallet, a chain with one payment to him made with `fault`, and some padding after it.
fn world(h: &mut Hasher, name: &str, fault: Fault) -> (Wallet, Chain, PaymentMade) {
    let dir = tmp(name);
    let bob = Wallet::new(h, &dir, "bob");
    let mut chain = Chain::default();
    chain.pad(2);
    let p = pay(h, &mut chain, &bob.keys.pair_address().clone(), VALUE, fault);
    chain.pad(3);
    (bob, chain, p)
}

// ---- the tests -------------------------------------------------------------------------------------------------------------------------------------

/// A scan that reads the commitment only: the opening the sender prints makes the scan hold the note with its leaf index and its amount. Catches an import that is
/// recorded and never matched, or a note stored without its place in the tree.
#[test]
fn story_22_15_the_opening_the_sender_prints_imports_a_note_the_scan_then_finds() {
    let mut h = Hasher::new().unwrap();
    let (mut bob, mut chain, p) = world(&mut h, "one", Fault::WrongTag);
    // The text `sent` prints parses back into the opening the command takes.
    let text = wallet::words::sent_entry(&p.sent, "5 AGC", false);
    assert!(text.contains(&format!("amount {} base units", p.amount)));
    import_note(&mut bob.store, &mut h, &bob.keys, &opening_of(&p)).unwrap();
    bob.scan(&mut h, &mut chain);
    let held = bob.held();
    assert_eq!(held.len(), 1, "{held:?}");
    assert_eq!((held[0].0, held[0].1), (p.commitment, p.amount));
    assert!(held[0].2.is_some(), "the note has its leaf in the wallet's own tree");
    assert_eq!(bob.store.pending_imports(), 0);
}

/// One wrong digit in any of the four is refused with sentence (1) and the file is byte-identical. Catches a check that is skipped, or a partial write on a refusal.
#[test]
fn story_22_15_import_note_checks_the_opening_against_its_commitment_and_its_keys() {
    let mut h = Hasher::new().unwrap();
    let (mut bob, _chain, p) = world(&mut h, "check", Fault::WrongTag);
    let before = std::fs::read(&bob.path).unwrap();
    let good = opening_of(&p);
    let mut bad = Vec::new();
    let mut o = Opening { ..good_copy(&good) };
    o.commitment[31] ^= 1;
    bad.push(o);
    let mut o = good_copy(&good);
    o.amount += 1;
    bad.push(o);
    let mut o = good_copy(&good);
    o.rseed[0] ^= 1;
    bad.push(o);
    let mut o = good_copy(&good);
    o.stamp += 1;
    bad.push(o);
    for o in &bad {
        assert_eq!(import_note(&mut bob.store, &mut h, &bob.keys, o).unwrap_err(), wallet::words::IMPORT_REFUSED_NOT_THIS_KEY);
    }
    assert_eq!(std::fs::read(&bob.path).unwrap(), before, "a refusal changes nothing");
}

fn good_copy(o: &Opening) -> Opening {
    Opening { commitment: o.commitment, amount: o.amount, rseed: o.rseed, stamp: o.stamp }
}

/// An opening made for ANOTHER wallet's key, and an amount one base unit off, are refused and the snapshot holds no import. Catches an import that trusts the opening
/// without recomputing its commitment under this wallet's own key.
#[test]
fn story_22_15_an_opening_for_other_keys_or_with_a_wrong_amount_is_refused_and_stores_nothing() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("other");
    let mut bob = Wallet::new(&mut h, &dir, "bob");
    let carol = Wallet::new(&mut h, &dir, "carol");
    let mut chain = Chain::default();
    let to_carol = pay(&mut h, &mut chain, &carol.keys.pair_address().clone(), VALUE, Fault::None);
    assert_eq!(import_note(&mut bob.store, &mut h, &bob.keys, &opening_of(&to_carol)).unwrap_err(), wallet::words::IMPORT_REFUSED_NOT_THIS_KEY);
    let mut off = opening_of(&to_carol);
    off.amount -= 1;
    assert!(import_note(&mut bob.store, &mut h, &bob.keys, &off).is_err());
    assert!(!bob.store.has_import(&to_carol.commitment));
    assert_eq!(bob.store.pending_imports(), 0);
}

/// The import survives a save and a reopen, a `rescan`, and a reorganisation that takes the block away and brings it back: the note is found again and held once. Catches an
/// import dropped by `snapshot`, forgotten by a rescan, or a note doubled.
#[test]
fn story_22_15_an_imported_opening_survives_a_save_a_rescan_and_a_reorganisation() {
    let mut h = Hasher::new().unwrap();
    let (mut bob, mut chain, p) = world(&mut h, "survive", Fault::BrokenCiphertext);
    import_note(&mut bob.store, &mut h, &bob.keys, &opening_of(&p)).unwrap();
    bob = bob.reopen(&mut h);
    assert!(bob.store.has_import(&p.commitment), "the opening is in the saved file");
    bob.scan(&mut h, &mut chain);
    assert_eq!(bob.held().len(), 1);
    bob = bob.reopen(&mut h);
    assert_eq!(bob.held().len(), 1);
    // A rescan from block 1 forgets the notes and keeps the opening.
    bob.store.rescan(1).unwrap();
    assert!(bob.held().is_empty() && bob.store.has_import(&p.commitment));
    bob.scan(&mut h, &mut chain);
    assert_eq!(bob.held().len(), 1);
    // A reorganisation: the same outputs in a block with another hash at the same height.
    let payment_block = chain.blocks[2].outputs.clone();
    chain.blocks.truncate(2);
    chain.push("fork", payment_block);
    chain.pad(4);
    bob.scan(&mut h, &mut chain);
    let held = bob.held();
    assert_eq!(held.len(), 1, "found again after the reorganisation, and held once: {held:?}");
    assert_eq!(held[0].0, p.commitment);
}

/// A commitment already held is refused (sentence 2); a second import of the same opening before a scan is sentence 3; the scan holds one note. Catches a note stored twice.
#[test]
fn story_22_15_a_commitment_already_held_is_not_stored_twice() {
    let mut h = Hasher::new().unwrap();
    let (mut bob, mut chain, p) = world(&mut h, "twice", Fault::WrongTag);
    let o = opening_of(&p);
    import_note(&mut bob.store, &mut h, &bob.keys, &o).unwrap();
    assert_eq!(import_note(&mut bob.store, &mut h, &bob.keys, &o).unwrap_err(), wallet::words::IMPORT_REFUSED_RECORDED);
    bob.scan(&mut h, &mut chain);
    assert_eq!(import_note(&mut bob.store, &mut h, &bob.keys, &o).unwrap_err(), wallet::words::IMPORT_REFUSED_HELD);
    assert_eq!(bob.held().len(), 1);
    // A payment the scan found by itself is held too: a second route to it is refused.
    let (mut b2, mut c2, p2) = world(&mut h, "twice-found", Fault::None);
    b2.scan(&mut h, &mut c2);
    assert_eq!(b2.held().len(), 1);
    assert_eq!(import_note(&mut b2.store, &mut h, &b2.keys, &opening_of(&p2)).unwrap_err(), wallet::words::IMPORT_REFUSED_HELD);
}

/// An opening whose commitment no block holds stays pending, is said, and is neither counted nor selectable; once a block holds it, the line goes. Catches a pending note
/// counted into the balance, or a pending line that never clears.
#[test]
fn story_22_15_an_opening_whose_commitment_is_not_in_a_block_stays_pending_and_is_said() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("pending");
    let mut bob = Wallet::new(&mut h, &dir, "bob");
    let mut chain = Chain::default();
    chain.pad(3);
    let (rs, stamp) = (rseed(), wallet::view::epoch_of_height(NET, 4));
    let cm = h.note(&bob.keys.address().pk, VALUE, &wallet::enc::note_r(&rs), stamp).unwrap();
    import_note(&mut bob.store, &mut h, &bob.keys, &Opening { commitment: cm, amount: VALUE, rseed: rs, stamp }).unwrap();
    bob.scan(&mut h, &mut chain);
    assert_eq!(bob.store.pending_imports(), 1);
    assert!(bob.held().is_empty(), "a pending note is not counted");
    assert!(wallet::words::imports_pending(1).contains("neither counted nor spent"));
    // A block with an output of that commitment (any tag, any ciphertext), and a second output to make a payment's pair.
    let filler = seal_change(&mut h, &rseed(), &bob.keys.address().pk, VALUE, &rseed(), stamp).unwrap();
    let mine = PairOutput { commitment: cm, ciphertext: [0u8; 40], tag: [9, 9, 9, 9] };
    chain.push("serves it", vec![Sealed { out: mine, trailer: None }, Sealed { out: filler, trailer: None }]);
    bob.scan(&mut h, &mut chain);
    assert_eq!(bob.store.pending_imports(), 0);
    assert_eq!(bob.held().len(), 1);
}

/// A snapshot with no `imports` key loads as none; one with more than the bound is a `SnapshotError`, never a hang. Catches an older file that stops opening, or an
/// unbounded list.
#[test]
fn story_22_15_a_file_without_imports_loads_as_none() {
    let mut h = Hasher::new().unwrap();
    let (_, keys) = Keys::generate(NET, &mut h).unwrap();
    let none: PayeeSnapshot = serde_json::from_str("{}").unwrap();
    assert_eq!(none.import_count(), 0);
    assert!(Payee::from_snapshot(keys.pair_keys().clone(), &none).is_ok());
    let rec = |i: usize| serde_json::json!({ "commitment": hex(&[(i % 251) as u8, (i / 251) as u8, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]), "value": 1, "rseed": hex(&[7u8; 32]), "stamp": 1 });
    let ok: PayeeSnapshot = serde_json::from_value(serde_json::json!({ "imports": (0..MAX_IMPORTS).map(rec).collect::<Vec<_>>() })).unwrap();
    assert!(Payee::from_snapshot(keys.pair_keys().clone(), &ok).is_ok(), "the bound itself reads");
    let too_many: PayeeSnapshot = serde_json::from_value(serde_json::json!({ "imports": (0..=MAX_IMPORTS).map(rec).collect::<Vec<_>>() })).unwrap();
    assert!(Payee::from_snapshot(keys.pair_keys().clone(), &too_many).is_err());
    let _ = ImportRec { commitment: String::new(), value: 0, rseed: String::new(), stamp: 0 };
}

/// A payment whose tag was changed by one byte is not found by the scan, and an import then a rescan holds it. Catches an import that still reads the tag.
#[test]
fn story_22_15_a_payment_with_a_wrong_tag_is_not_found_and_import_note_recovers_it() {
    let mut h = Hasher::new().unwrap();
    let (mut bob, mut chain, p) = world(&mut h, "tag", Fault::WrongTag);
    bob.scan(&mut h, &mut chain);
    assert!(bob.held().is_empty(), "the scan does not find it");
    assert!(wallet::words::SCAN_NOT_PROMISED.contains("not found"));
    import_note(&mut bob.store, &mut h, &bob.keys, &opening_of(&p)).unwrap();
    bob.store.rescan(1).unwrap();
    bob.scan(&mut h, &mut chain);
    assert_eq!(bob.held().len(), 1);
}

/// A flipped ciphertext byte: the tag matches, the commitment does not open, it counts as dropped; the import recovers the note. Catches an import that opens the ciphertext.
#[test]
fn story_22_15_a_payment_with_a_broken_ciphertext_is_not_found_and_import_note_recovers_it() {
    let mut h = Hasher::new().unwrap();
    let (mut bob, mut chain, p) = world(&mut h, "ct", Fault::BrokenCiphertext);
    let r = bob.scan(&mut h, &mut chain);
    assert!(bob.held().is_empty());
    assert_eq!((r.stats.tag_matches, r.stats.dropped), (1, 1), "the tag matched and the commitment did not open");
    import_note(&mut bob.store, &mut h, &bob.keys, &opening_of(&p)).unwrap();
    bob.store.rescan(1).unwrap();
    bob.scan(&mut h, &mut chain);
    assert_eq!(bob.held().len(), 1);
}

/// The recovered note carries what a spend is built from: its leaf, and a membership path in the wallet's own checked tree. Catches a note stored without its place.
/// (The payment built from it is `tests/story_22_3.rs`'s: it takes the same `Note` and `Membership`.)
#[test]
fn story_22_15_an_imported_note_is_spendable_like_a_found_one() {
    let mut h = Hasher::new().unwrap();
    let (mut bob, mut chain, p) = world(&mut h, "spend", Fault::WrongTag);
    chain.tree = true;
    import_note(&mut bob.store, &mut h, &bob.keys, &opening_of(&p)).unwrap();
    bob.scan(&mut h, &mut chain);
    let notes = bob.store.notes().unwrap();
    assert_eq!(notes.len(), 1);
    let leaf = notes[0].leaf_index.expect("a leaf");
    let m = bob.store.membership(&mut h, leaf).expect("a path from the wallet's own tree");
    assert_eq!(m.index, leaf, "the path is for the note's own leaf");
    assert_eq!(notes[0].pk, bob.keys.address().pk);
}

fn wallet_bin(args: &[&str]) -> (bool, String) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_agc-wallet")).args(args).stdin(std::process::Stdio::null()).output().unwrap();
    (out.status.success(), String::from_utf8_lossy(&out.stderr).to_string() + &String::from_utf8_lossy(&out.stdout))
}

/// `--counts` is refused anywhere but `scan` and `rescan`. Catches a count printed by `status`, `send` or `sweep`. (That `scan` prints no count without the flag is the
/// structure of `scan_tail`, `counts` being its only gate; the live-node print is Stories 22.21 to 22.25's.)
#[test]
fn story_22_15_the_counts_are_printed_on_request_and_only_on_request() {
    for cmd in ["status", "send", "sweep", "list"] {
        let (ok, text) = wallet_bin(&[cmd, "--counts"]);
        assert!(!ok && text.contains("--counts applies only to scan and rescan"), "{cmd}: {text}");
    }
    let (ok, text) = wallet_bin(&["scan", "--counts", "--counts"]);
    assert!(!ok && text.contains("--counts given twice"), "{text}");
    let main_rs = include_str!("../src/main.rs");
    assert_eq!(main_rs.matches("wallet::words::scan_counts").count(), 1, "one place prints the counts, behind the flag");
    assert!(main_rs.contains("if counts {\n        println!(\"{}\", wallet::words::scan_counts(stats));"));
}

/// The words of the counts say what they are, and are never an alarm. Catches a label that frightens, or that lost its explanation.
#[test]
fn story_22_15_the_counts_say_what_they_are_and_are_never_an_alarm() {
    let s = wallet::scan::ScanStats { outputs: 10, malformed: 1, ecdh: 2, tag_matches: 3, decrypt_attempts: 3, dropped: 1, public_notes: 0, one_time_found: 0 };
    let t = wallet::words::scan_counts(&s);
    for needle in ["matched no tag", "did not open", "not an alarm", "7 matched no tag", "10 output(s)"] {
        assert!(t.contains(needle), "{needle}: {t}");
    }
    let lower = t.to_lowercase();
    for bad in ["attack", "warning", "fail", "danger", "!"] {
        assert!(!lower.contains(bad), "{bad}: {t}");
    }
    assert_eq!(lower.matches("alarm").count(), 1);
}

/// `scan` and `rescan` end with the standing sentence, which names `import-note`, and no sentence of `words.rs` says a scan finds every payment. Catches a promise.
#[test]
fn story_22_15_the_scan_says_it_does_not_promise_to_find_every_payment() {
    assert!(wallet::words::SCAN_NOT_PROMISED.contains("import-note") && wallet::words::SCAN_NOT_PROMISED.contains("agc-wallet sent"));
    let main_rs = include_str!("../src/main.rs");
    let tail = &main_rs[main_rs.find("fn scan_tail").unwrap()..];
    assert!(tail[..tail.find("\n}\n").unwrap()].trim_end().ends_with("println!(\"{}\", wallet::words::SCAN_NOT_PROMISED);"), "the last line of the scan");
    assert!(main_rs.matches("scan_tail(&store, &stats, counts)").count() >= 3, "scan (twice) and rescan end with it");
    let words = include_str!("../src/words.rs").to_lowercase();
    for bad in ["finds every", "find every", "hides", "guarantees"] {
        assert!(!wallet::words::SCAN_NOT_PROMISED.to_lowercase().contains(bad), "{bad}");
    }
    assert!(!words.contains("scan finds every"));
}

/// What `sent` prints for the opening is exactly what `import-note` takes: the amount in base units, the rseed and the stamp, beside the commitment. Catches a `sent` that
/// prints the amount in AGC only.
#[test]
fn story_22_15_sent_prints_the_amount_in_base_units_the_import_takes() {
    let mut h = Hasher::new().unwrap();
    let (_, _, p) = world(&mut h, "sent", Fault::None);
    let text = wallet::words::sent_entry(&p.sent, "5 AGC", false);
    let field = |key: &str| -> String {
        let rest = &text[text.find(key).unwrap_or_else(|| panic!("{key} in {text}")) + key.len()..];
        rest.split(|c: char| c == ',' || c == '\n' || c == ' ').next().unwrap().to_string()
    };
    let o = parse_opening(Some(&field("commitment ")), Some(&field("amount ")), Some(&field("rseed ")), Some(&field("stamp "))).unwrap();
    assert_eq!((o.commitment, o.amount, o.rseed, o.stamp), (p.commitment, p.amount, p.rseed, p.stamp));
}

/// The command's arguments are checked before anything is opened: each flag twice, a missing flag, bad hex, 63 digits, amount 0 or not a number, a stamp that is not a number,
/// and `--commitment` on `scan` are each refused naming the flag. Catches last-one-wins and an unchecked value.
#[test]
fn story_22_15_import_note_arguments_are_checked() {
    let c = "01".repeat(32);
    let ok = |extra: &[&str]| -> Vec<String> {
        let mut v: Vec<String> = ["--wallet", "/nonexistent/none.agcw", "--passphrase-stdin", "import-note"].map(String::from).to_vec();
        v.extend(extra.iter().map(|s| s.to_string()));
        v
    };
    let run = |v: Vec<String>| wallet_bin(&v.iter().map(String::as_str).collect::<Vec<_>>());
    let full = |c1: &str, amount: &str, rs: &str, st: &str| ok(&["--commitment", c1, "--amount", amount, "--rseed", rs, "--stamp", st]);
    let cases: Vec<(Vec<String>, &str)> = vec![
        (ok(&["--commitment", &c, "--commitment", &c]), "--commitment given twice"),
        (ok(&["--amount", "1", "--amount", "1"]), "--amount given twice"),
        (ok(&["--rseed", &c, "--rseed", &c]), "--rseed given twice"),
        (ok(&["--stamp", "1", "--stamp", "1"]), "--stamp given twice"),
        (ok(&["--amount", "1", "--rseed", &c, "--stamp", "1"]), "--commitment"),
        (full("zz", "1", &c, "1"), "--commitment needs 64 hex digits"),
        (full(&c[..63], "1", &c, "1"), "--commitment needs 64 hex digits"),
        (full(&c, "1", &c[..63], "1"), "--rseed needs 64 hex digits"),
        (full(&c, "0", &c, "1"), "--amount"),
        (full(&c, "x", &c, "1"), "--amount"),
        (full(&c, "1", &c, "x"), "--stamp"),
        (vec!["scan".into(), "--commitment".into(), c.clone(), "--node".into(), "127.0.0.1:1".into()], "--commitment, --rseed and --stamp apply only to import-note"),
    ];
    for (args, want) in cases {
        let (okay, text) = run(args.clone());
        assert!(!okay && text.contains(want), "{args:?}: wanted {want:?}, got {text}");
    }
}

/// The documents say what is true: the sentence on a wrong view tag or a broken ciphertext, with `import-note`, and DW-583 is resolved by this story. Catches a doc that
/// promises discovery, or a ledger entry left open.
#[test]
fn story_22_15_the_docs_and_the_ledger_say_what_is_true() {
    let ux = include_str!("../../docs/wallet/wallet-ux.md");
    assert!(ux.contains("A payment with a wrong view tag or a broken ciphertext is not found by a scan"));
    assert!(ux.contains("agc-wallet import-note"));
    let ledger = include_str!("../../docs/decisions/ledger.md");
    let row = ledger.lines().find(|l| l.starts_with("| DW-583 |")).expect("DW-583");
    assert!(row.contains("| Resolved |") && row.contains("Story 22.15"), "{row}");
}
