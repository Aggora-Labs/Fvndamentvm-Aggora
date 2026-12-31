//! Story 24.7b (D-848, D-901 items 3 and 4): the wallet FILE keeps the pair state, and a restore never reuses a tag. `[CANDIDATE]`: nothing clears I-9.
//!
//! These run the wallet's own scan ([`wallet::scan::sync`]) over a scripted chain and pay through the wallet's own store ([`Store::payer`], [`Store::record_sent_with_payer`]) with
//! the pair-key format's own sealing, as `route::send_through_node` does. They need no node and no prover: what is tested is the WALLET's rules (what the file keeps, what a scan
//! discards, what a restore finds); the node, the proof and the real transport are the ten-process leg's (`testnet/scripts/agc_live.py pair-restore`). The recipient's note and the change are
//! sealed under the epoch of the block that carries them, as the scan requires.
use agc_constants::Network;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use wallet::enc::ScanKey;
use wallet::hash::{Field, Hasher};
use wallet::keys::{Address, Keys};
use wallet::pair::{handshake, seal_change, seal_change_nobody_holds, seal_recipient, PairAddress, PairOutput, TRAILER_LEN};
use wallet::pair_state::{Outgoing, PairTx, Payer, CONFIRM_DEPTH, LOOKBACK};
use wallet::scan::{sync, BlockMeta, ChainSource, CompactOutput, FullOutput, HeaderAnswer, ScanReport, SourceError, Tip};
use wallet::send::Paid;
use wallet::store::{Kdf, SentRecord, Store};

const NET: Network = Network::LocalNet;
/// Every payment here is worth far more than a fee, so no note is dust.
const VALUE: u64 = 5_000_000_000;

/// Held by a test that watches 2^24 counters: that takes about 2 GB, so one at a time.
static BIG: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-story-24-7b-{}-{name}", std::process::id()));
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

// ---- a scripted chain ------------------------------------------------------------------------------------------------------------------------------

/// One output as a block carries it, and on a first payment's slot 0 output its handshake trailer.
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

/// Blocks 1..; height 0 is the genesis with hash `[0; 32]`. Every output is an encrypted one, two to a payment, slot 0 then slot 1.
#[derive(Clone, Default)]
struct Chain {
    blocks: Vec<Block>,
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

    /// Every tag on the chain, in order.
    fn tags(&self) -> Vec<[u8; 4]> {
        self.blocks.iter().flat_map(|b| b.outputs.iter().map(|o| o.out.tag)).collect()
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
}

/// A node that has pruned: it serves no header below its floor (so the scan says it could not check the chain there) and, where `fail_at` is set, cannot serve that block
/// at all. It keeps every payment's trailer (Story 24.7a), which is what a restore needs.
struct Pruned<'a> {
    inner: &'a mut Chain,
    floor: u64,
    fail_at: Option<u64>,
}

impl ChainSource for Pruned<'_> {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.inner.tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        self.inner.block_meta(height)
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        self.inner.compact_outputs(height)
    }
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        if self.fail_at == Some(height) {
            return Err(SourceError(format!("this node cannot serve block {height} now")));
        }
        self.inner.full_outputs(height, positions)
    }
    fn block_header(&mut self, height: u64) -> Result<HeaderAnswer, SourceError> {
        if height < self.floor {
            Ok(HeaderAnswer::Unavailable(format!("pruned below {}: this node serves no header for a lower block", self.floor)))
        } else {
            Ok(HeaderAnswer::NotOffered)
        }
    }
}

// ---- a wallet: keys, a store, a scan, a payment --------------------------------------------------------------------------------------------------------

struct Wallet {
    keys: Keys,
    entropy: Vec<u8>,
    key: ScanKey,
    path: PathBuf,
    store: Store,
}

/// What a payment put on the chain, and what its sender chose.
struct Sent {
    out: Outgoing,
    rseed: [u8; 32],
    value: u64,
}

impl Wallet {
    /// A new wallet file for new keys.
    fn new(h: &mut Hasher, dir: &Path, name: &str) -> Wallet {
        let (entropy, keys) = Keys::generate(NET, h).unwrap();
        Wallet::create(keys, entropy.to_vec(), dir.join(format!("{name}.agcw")))
    }

    /// A restore from the seed: a NEW file for the keys these `entropy` bytes give.
    fn from_seed(h: &mut Hasher, entropy: &[u8], path: PathBuf) -> Wallet {
        let keys = Keys::from_entropy(entropy, NET, h).unwrap();
        Wallet::create(keys, entropy.to_vec(), path)
    }

    fn create(keys: Keys, entropy: Vec<u8>, path: PathBuf) -> Wallet {
        let store = Store::create(&path, "pw", Kdf::TESTING, &entropy, NET, keys.address(), true).unwrap();
        let key = ScanKey::from_keys(&keys).unwrap();
        Wallet { keys, entropy, key, path, store }
    }

    /// An existing file (a backup copied back, or a file closed and opened again).
    fn open(h: &mut Hasher, entropy: &[u8], path: PathBuf) -> Wallet {
        let keys = Keys::from_entropy(entropy, NET, h).unwrap();
        let store = Store::open(&path, "pw").unwrap();
        let key = ScanKey::from_keys(&keys).unwrap();
        Wallet { keys, entropy: entropy.to_vec(), key, path, store }
    }

    fn scan<S: ChainSource>(&mut self, h: &mut Hasher, source: &mut S) -> ScanReport {
        sync(&mut self.store, &self.key, source, h).unwrap_or_else(|e| panic!("the scan failed: {}", e.error))
    }

    /// The wallet's own send, as `route::send_through_node` does it after its scan: the payer comes from the FILE, the counter it moves is saved with the payment's record
    /// before the payment is on the chain, and the payment is mined in the next block with its change sealed to this wallet.
    fn pay(&mut self, h: &mut Hasher, chain: &mut Chain, to: &PairAddress, value: u64) -> Sent {
        let mut payer = self.store.payer().unwrap();
        let epoch = wallet::view::epoch_of_height(NET, chain.tip_height() + 1);
        let rs = rseed();
        let out = payer.pay(h, to, value, &rs, epoch).unwrap();
        let change = seal_change(h, self.keys.pair_keys().change_secret(), &self.keys.address().pk, VALUE, &rseed(), epoch).unwrap();
        let record = SentRecord {
            paid: Paid { recipient: Address { pk: to.pk, pk_d: to.pk_d }, amount: value, rseed: rs, stamp: epoch },
            commitment: out.output.commitment,
            change_commitment: change.commitment,
            payment: format!("payment-{}", chain.tip_height() + 1),
            network: NET,
            anchor_height: None,
            anchor_leaves: None,
        };
        self.store.record_sent_with_payer(&[record], &payer).unwrap();
        // The trailer rides on slot 0, the recipient's output; the change is slot 1.
        chain.push("pay", vec![Sealed { out: out.output.clone(), trailer: out.trailer.map(Box::new) }, Sealed { out: change, trailer: None }]);
        Sent { out, rseed: rs, value }
    }

    /// The notes this wallet holds, as (commitment, amount, leaf), in a fixed order.
    fn notes(&self) -> Vec<(Field, u64, Option<u64>)> {
        let mut v: Vec<_> = self.store.notes().unwrap().iter().map(|n| (n.commitment, n.amount, n.leaf_index)).collect();
        v.sort();
        v
    }
}

fn all_distinct(tags: &[[u8; 4]]) -> bool {
    tags.iter().collect::<HashSet<_>>().len() == tags.len()
}

/// A world in which Alice and Carol have each paid Bob a first payment and three, and two, repeats, and Bob has scanned along.
struct Paid3 {
    chain: Chain,
    bob: Wallet,
    alice: Wallet,
    carol: Wallet,
}

fn world_of_payments(h: &mut Hasher, dir: &Path) -> Paid3 {
    let mut chain = Chain::default();
    let mut bob = Wallet::new(h, dir, "bob");
    let mut alice = Wallet::new(h, dir, "alice");
    let mut carol = Wallet::new(h, dir, "carol");
    let to = bob.keys.pair_address().clone();
    alice.pay(h, &mut chain, &to, VALUE + 1);
    carol.pay(h, &mut chain, &to, VALUE + 2);
    chain.pad(CONFIRM_DEPTH);
    for w in [&mut alice, &mut carol, &mut bob] {
        w.scan(h, &mut chain);
    }
    for i in 0..3u64 {
        let a = alice.pay(h, &mut chain, &to, VALUE + 10 + i);
        assert_eq!((a.out.counter, a.out.trailer.is_none()), (i + 1, true), "Alice's pair is confirmed: a repeat, never a second handshake");
        if i % 2 == 0 {
            let c = carol.pay(h, &mut chain, &to, VALUE + 20 + i);
            assert!(c.out.trailer.is_none());
        }
        chain.pad(1);
        // Bob scans along, a few blocks at a time: his pairs come from his file each time.
        alice.scan(h, &mut chain);
        carol.scan(h, &mut chain);
        bob.scan(h, &mut chain);
    }
    Paid3 { chain, bob, alice, carol }
}

// ---- the tests ----------------------------------------------------------------------------------------------------------------------------------------

/// D-901 items 3 and 4: a store file saved before three repeat payments, copied back and scanned, discards its pair keys (a payment of its own that it did not build is on the
/// chain), so what it pays next is a NEW handshake, and no tag of the chain is used a second time. The control: the same file used as it is repeats a tag.
#[test]
fn story_24_7b_a_restore_from_an_old_store_file_reuses_no_tag_on_the_chain() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("old");
    let mut alice = Wallet::new(&mut h, &dir, "alice");
    let bob = Keys::generate(NET, &mut h).unwrap().1;
    let to = bob.pair_address().clone();
    let mut chain = Chain::default();
    let first = alice.pay(&mut h, &mut chain, &to, VALUE);
    assert!(first.out.trailer.is_some() && first.out.counter == 0);
    chain.pad(CONFIRM_DEPTH);
    assert!(!alice.scan(&mut h, &mut chain).pairs_discarded);
    assert_eq!(alice.store.pair_counts().0, 1, "the file keeps the payer's pair");

    // The backup: the file as it stands before any repeat.
    let backup = dir.join("backup.agcw");
    std::fs::copy(&alice.path, &backup).unwrap();

    let mut live = Vec::new();
    for n in 1..=3u64 {
        let o = alice.pay(&mut h, &mut chain, &to, VALUE + n);
        assert_eq!((o.out.counter, o.out.trailer.is_none()), (n, true), "a repeat under the confirmed pair, the file's counter moving each time");
        assert!(!alice.scan(&mut h, &mut chain).pairs_discarded, "the live file recorded each payment it built");
        live.push(o);
    }

    // Control: the old file, used as it is, would repeat counter 1 and with it the tag of the live file's first repeat.
    let mut old = Wallet::open(&mut h, &alice.entropy, backup.clone());
    let mut stale = old.store.payer().unwrap();
    let reused = stale.pay(&mut h, &to, VALUE, &rseed(), 0).unwrap();
    assert_eq!((reused.counter, reused.output.tag), (1, live[0].out.output.tag), "without the rule a tag is used twice");

    // The rule: its first scan meets the three payments it did not build and discards the pair keys.
    let rep = old.scan(&mut h, &mut chain);
    assert!(rep.pairs_discarded, "{:?}", rep.messages());
    assert!(rep.messages().iter().any(|m| m.as_str() == wallet::words::PAIRS_DISCARDED));
    assert_eq!(old.store.pair_counts().0, 0, "no pair key is left to pay with");

    // Its next payment is a first payment with a handshake the chain has not seen, under a pair key that is new.
    let again = old.pay(&mut h, &mut chain, &to, VALUE + 9);
    assert!(again.out.trailer.is_some() && again.out.counter == 0);
    assert_ne!(again.out.trailer, first.out.trailer);
    chain.pad(CONFIRM_DEPTH);
    assert!(!old.scan(&mut h, &mut chain).pairs_discarded, "the file recorded the payment it built");
    let next = old.pay(&mut h, &mut chain, &to, VALUE + 10);
    assert_eq!((next.out.counter, next.out.trailer.is_none()), (1, true));
    assert_ne!(next.out.output.tag, live[0].out.output.tag, "the new pair's counter 1 is not the old pair's");
    // This wallet's OWN tags (every recipient output it built: both pairs, every counter) are all different, and each is on the chain. (Not "every tag of the chain": the
    // chain here holds other, random pairs, and two 4-byte tags of unrelated pairs may collide by chance.)
    let own: Vec<[u8; 4]> = std::iter::once(&first).chain(live.iter()).chain([&again, &next]).map(|s| s.out.output.tag).collect();
    assert!(all_distinct(&own), "a tag of this wallet's own pairs was used a second time: {own:?}");
    let on_chain = chain.tags();
    assert!(own.iter().all(|t| on_chain.contains(t)));
}

/// Given only the seed phrase, a restore through a node finds every note, and a file that was live all along agrees with it note for note.
#[test]
fn story_24_7b_a_restore_from_the_seed_finds_every_note_through_the_node() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("seed");
    let Paid3 { mut chain, bob, .. } = world_of_payments(&mut h, &dir);
    let live = bob.notes();
    // Alice's first and three repeats, Carol's first and two.
    assert_eq!(live.len(), 7, "{live:?}");
    let balance: u64 = live.iter().map(|n| n.1).sum();
    assert_eq!(balance, [1, 10, 11, 12, 2, 20, 22].iter().map(|d| VALUE + d).sum::<u64>());

    // The restore: the seed phrase and nothing else, a new file.
    let phrase = Keys::phrase(&bob.entropy).unwrap();
    let entropy = Keys::entropy_from_phrase(&phrase).unwrap();
    let mut restored = Wallet::from_seed(&mut h, &entropy, dir.join("restored.agcw"));
    assert!(restored.notes().is_empty());
    let rep = restored.scan(&mut h, &mut chain);
    assert!(!rep.pairs_discarded);
    assert_eq!(restored.notes(), live, "every note and its balance return, with the same leaves");
    assert_eq!(restored.store.pair_counts().1, 2, "the payee's two pairs are found again from the chain alone");
}

/// A node that has pruned serves a restore: no header below its floor (the scan says it could not check those blocks), every handshake trailer kept. A node that cannot serve a
/// block stops the scan and says so, and the scan run again from the file finds everything: what the first run found is kept, pairs included.
#[test]
fn story_24_7b_a_pruned_node_serves_a_restore() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("pruned");
    let Paid3 { mut chain, bob, .. } = world_of_payments(&mut h, &dir);
    let live = bob.notes();
    let tip = chain.tip_height();
    let floor = tip - 5;

    let mut restored = Wallet::from_seed(&mut h, &bob.entropy, dir.join("restored.agcw"));
    let rep = restored.scan(&mut h, &mut Pruned { inner: &mut chain, floor, fail_at: None });
    assert_eq!(restored.notes(), live, "every note comes back from a node that keeps the trailers and no old header");
    assert!(rep.chain_unchecked.as_deref().is_some_and(|why| why.contains("pruned below")), "{:?}", rep.chain_unchecked);
    assert!(rep.messages().iter().any(|m| m.contains("The chain check was not possible")), "it says plainly what it could not check");

    // Another restore, against a node that cannot serve one block (a repeat's): the scan stops and says so; the blocks before it are kept.
    // Block 16 is Alice's second repeat: the handshakes and two repeats are before it.
    let at = 16;
    assert!(!chain.blocks[at as usize - 1].outputs.is_empty());
    let mut second = Wallet::from_seed(&mut h, &bob.entropy, dir.join("second.agcw"));
    let failed = sync(&mut second.store, &second.key, &mut Pruned { inner: &mut chain, floor: 0, fail_at: Some(at) }, &mut h).expect_err("the node cannot serve block `at`");
    assert!(failed.error.to_string().contains("the chain source failed"), "{}", failed.error);
    assert!(second.store.last_scanned_height() < at && !second.notes().is_empty(), "what was found before the stop is kept");
    // Closed and opened again, then scanned against a node that can: the file's pairs find the rest in order.
    let (path, entropy) = (second.path.clone(), second.entropy.clone());
    drop(second);
    let mut second = Wallet::open(&mut h, &entropy, path);
    second.scan(&mut h, &mut Pruned { inner: &mut chain, floor: 0, fail_at: None });
    assert_eq!(second.notes(), live, "the scan that was cut short and the scan that finished are one restore");
}

/// D-901 item 3: after a restore from the seed, and on any new device, the payer holds no pair key: every payee gets a first payment with a NEW handshake, and a repeat only
/// once that handshake is confirmed.
#[test]
fn story_24_7b_after_a_restore_every_pair_handshakes_anew() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("anew");
    let Paid3 { mut chain, bob, mut alice, carol } = world_of_payments(&mut h, &dir);
    let (to_bob, to_carol) = (bob.keys.pair_address().clone(), carol.keys.pair_address().clone());

    // Alice paid Bob (a pair, a repeat is possible); Alice pays Carol once too, and confirms it, so she holds two pairs.
    let before = alice.pay(&mut h, &mut chain, &to_carol, VALUE);
    assert!(before.out.trailer.is_some());
    chain.pad(CONFIRM_DEPTH);
    alice.scan(&mut h, &mut chain);
    assert_eq!(alice.store.pair_counts().0, 2);
    assert!(!alice.store.payer().unwrap().will_handshake(&to_bob), "before the restore: a repeat to Bob");

    // The restore from the seed: a new file.
    let mut restored = Wallet::from_seed(&mut h, &alice.entropy, dir.join("alice-restored.agcw"));
    restored.scan(&mut h, &mut chain);
    assert_eq!(restored.store.pair_counts().0, 0, "a restore holds no pair key");
    let payer = restored.store.payer().unwrap();
    assert!(payer.will_handshake(&to_bob) && payer.will_handshake(&to_carol), "every pair handshakes anew");

    let a = restored.pay(&mut h, &mut chain, &to_bob, VALUE + 31);
    let b = restored.pay(&mut h, &mut chain, &to_carol, VALUE + 32);
    for s in [&a, &b] {
        assert!(s.out.trailer.is_some() && s.out.counter == 0, "a first payment, with its handshake");
    }
    // Not an echo of the old pair: a handshake's trailer is fresh every time, so the new pair to Carol is not the old one.
    assert_ne!(b.out.trailer, before.out.trailer);
    // And once the new handshake is confirmed, the restored wallet makes repeats: 751 B and not 1,551 B.
    chain.pad(CONFIRM_DEPTH);
    restored.scan(&mut h, &mut chain);
    assert!(!restored.store.payer().unwrap().will_handshake(&to_bob));
    let r = restored.pay(&mut h, &mut chain, &to_bob, VALUE + 33);
    assert_eq!((r.out.counter, r.out.trailer.is_none()), (1, true));
    let own = [before.out.output.tag, a.out.output.tag, b.out.output.tag, r.out.output.tag];
    assert!(all_distinct(&own), "a tag of this wallet's own pairs was used a second time: {own:?}");
    let on_chain = chain.tags();
    assert!(own.iter().all(|t| on_chain.contains(t)));
}

/// Two live copies of one wallet file link their payments (the same pair key and counter give equal tags) but never repeat a keystream (the output's key binds its
/// commitment); and each copy's next scan meets the other's payment, which it did not build, and discards its pair keys, so the link is not made again.
#[test]
fn story_24_7b_two_live_copies_link_but_never_repeat_a_keystream() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("copies");
    let mut a = Wallet::new(&mut h, &dir, "alice");
    let bob = Keys::generate(NET, &mut h).unwrap().1;
    let to = bob.pair_address().clone();
    let mut chain = Chain::default();
    a.pay(&mut h, &mut chain, &to, VALUE);
    chain.pad(CONFIRM_DEPTH);
    a.scan(&mut h, &mut chain);

    // The file is copied while the pair is confirmed: now there are two copies, neither knowing of the other.
    let copy = dir.join("copy.agcw");
    std::fs::copy(&a.path, &copy).unwrap();
    let mut b = Wallet::open(&mut h, &a.entropy, copy);

    let pa = a.pay(&mut h, &mut chain, &to, VALUE + 1);
    let pb = b.pay(&mut h, &mut chain, &to, VALUE + 2);
    assert_eq!((pa.out.counter, pb.out.counter), (1, 1), "both copies use the next counter");
    assert!(pa.out.trailer.is_none() && pb.out.trailer.is_none());
    assert_eq!(pa.out.output.tag, pb.out.output.tag, "the copies link: the same pair key and counter give the same tag");
    assert_ne!(pa.out.output.commitment, pb.out.output.commitment);
    // The keystream of each output is its ciphertext XOR its plaintext (value, then the 32 random bytes the sender chose).
    let keystream = |s: &Sent| -> Vec<u8> {
        let mut plain = s.value.to_le_bytes().to_vec();
        plain.extend_from_slice(&s.rseed);
        s.out.output.ciphertext.iter().zip(&plain).map(|(c, p)| c ^ p).collect()
    };
    assert_ne!(keystream(&pa), keystream(&pb), "a repeated counter never repeats a keystream");

    // What each copy does when it next scans: it meets a payment of its own that it did not build, and discards.
    chain.pad(1);
    let (ra, rb) = (a.scan(&mut h, &mut chain), b.scan(&mut h, &mut chain));
    assert!(ra.pairs_discarded && rb.pairs_discarded, "each copy met the other's payment");
    assert_eq!((a.store.pair_counts().0, b.store.pair_counts().0), (0, 0));
    let na = a.pay(&mut h, &mut chain, &to, VALUE + 3);
    assert!(na.out.trailer.is_some(), "the next payment is a new handshake: the counters of the two copies are not used again");
}

// ---- the review's additions -----------------------------------------------------------------------------------------------------------------------------

/// DW-1855: a first payment is confirmed only when the chain holds the trailer the payer sent. Mined with its trailer stripped, or replaced by another handshake, it is NOT
/// confirmed however deep it is: the payer keeps making first payments (a repeat the payee could never find is not made), and the mismatch is counted once however often the
/// block is read. Control: the same payment with its own trailer is confirmed.
#[test]
fn story_24_7b_a_first_payment_mined_without_its_trailer_is_not_confirmed() {
    let mut h = Hasher::new().unwrap();
    let to = Keys::generate(NET, &mut h).unwrap().1.pair_address().clone();
    let other = handshake(&to).unwrap().trailer.to_vec();
    for (what, shown) in [("stripped", None), ("replaced", Some(other))] {
        let mut payer = Payer::new();
        let out = payer.pay(&mut h, &to, VALUE, &rseed(), 0).unwrap();
        let tx = |trailer: Option<Vec<u8>>| PairTx { epoch: 0, trailer, outputs: vec![out.output.clone()] };
        payer.process_block(1, &[tx(shown)]);
        payer.set_tip(1 + CONFIRM_DEPTH + 5);
        assert!(payer.will_handshake(&to), "{what}: an unconfirmed pair makes no repeat");
        assert_eq!(payer.trailer_mismatches(), 1, "{what}");
        // The block read a second time (a rewind, a restart of the scan): still one.
        payer.process_block(1, &[tx(None)]);
        assert_eq!(payer.trailer_mismatches(), 1, "{what}: counted once");
        // Control: the chain holds the trailer that was sent.
        payer.process_block(1, &[tx(out.trailer.map(|t| t.to_vec()))]);
        payer.set_tip(1 + CONFIRM_DEPTH + 5);
        assert!(!payer.will_handshake(&to), "{what}: with its own trailer it is confirmed");
        assert_eq!(payer.trailer_mismatches(), 0, "{what}: a confirmed payment is no mismatch");
    }
}

/// A chain in which a repeat (counter 1) is mined `gap` blocks BEFORE its pair's handshake, as a wallet restored from the seed reads it.
fn repeat_before_its_handshake(h: &mut Hasher, gap: u64) -> (Chain, Vec<u8>, Keys) {
    let (entropy, bob) = Keys::generate(NET, h).unwrap();
    let hs = handshake(bob.pair_address()).unwrap();
    let mut chain = Chain::default();
    let other = Keys::generate(NET, h).unwrap().1;
    let seal = |h: &mut Hasher, chain: &Chain, n: u64, value: u64| {
        let epoch = wallet::view::epoch_of_height(NET, chain.tip_height() + 1);
        let main = seal_recipient(h, &hs.pair_key, n, &bob.address().pk, value, &rseed(), epoch).unwrap();
        let change = seal_change_nobody_holds(h, &other.address().pk, 1, &rseed(), epoch).unwrap();
        (main, change)
    };
    let (main, change) = seal(h, &chain, 1, VALUE + 1);
    chain.push("repeat", vec![Sealed { out: main, trailer: None }, Sealed { out: change, trailer: None }]);
    chain.pad(gap - 1);
    let (main, change) = seal(h, &chain, 0, VALUE);
    chain.push("handshake", vec![Sealed { out: main, trailer: Some(Box::new(hs.trailer)) }, Sealed { out: change, trailer: None }]);
    (chain, entropy.to_vec(), bob)
}

/// DW-1854 and DW-1872: through the wallet's own scan, from the seed, a repeat mined BEFORE its handshake is found when the handshake is within `LOOKBACK` blocks after it
/// (the look-back reads the blocks this scan already read), and is not when it is further. The first case also leaves the wallet file with both notes and its pair.
#[test]
fn story_24_7b_a_repeat_mined_before_its_handshake_is_found_within_the_look_back_and_not_beyond() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("lookback");
    for (gap, want_notes, what) in [(100, 2, "within"), (LOOKBACK + 10, 1, "beyond")] {
        let (mut chain, entropy, _bob) = repeat_before_its_handshake(&mut h, gap);
        let mut restored = Wallet::from_seed(&mut h, &entropy, dir.join(format!("bob-{what}.agcw")));
        restored.scan(&mut h, &mut chain);
        assert_eq!(restored.notes().len(), want_notes, "{what}: the handshake's note, and the repeat only within {LOOKBACK} blocks before it");
        assert_eq!(restored.store.pair_counts().1, 1, "{what}: the pair is made either way");
    }
}

/// DW-1856 and DW-1866: a reorganisation that replaces the block holding a handshake (from the fork's height up, at once, with other blocks of the same heights) leaves the payee
/// no pair and no note from it, and the payer no confirmation above the fork, so its next payment to that person is a first payment again.
#[test]
fn story_24_7b_a_reorganisation_that_drops_the_handshake_block_leaves_no_pair_and_no_confirmation() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("reorg");
    let mut chain = Chain::default();
    let mut alice = Wallet::new(&mut h, &dir, "alice");
    let mut bob = Wallet::new(&mut h, &dir, "bob");
    let to = bob.keys.pair_address().clone();
    alice.pay(&mut h, &mut chain, &to, VALUE);
    chain.pad(CONFIRM_DEPTH);
    alice.scan(&mut h, &mut chain);
    bob.scan(&mut h, &mut chain);
    assert!(!alice.store.payer().unwrap().will_handshake(&to), "before: the handshake is confirmed");
    assert_eq!((bob.store.pair_counts().1, bob.notes().len()), (1, 1), "before: Bob holds the pair and the note");

    // The chain is replaced from block 1 up, longer: the handshake is in none of its blocks.
    let mut other = Chain::default();
    other.push("fork", vec![]);
    other.pad(CONFIRM_DEPTH + 3);
    alice.scan(&mut h, &mut other);
    bob.scan(&mut h, &mut other);
    assert_eq!((bob.store.pair_counts().1, bob.notes().len()), (0, 0), "a handshake no longer in the chain leaves no pair and no note");
    assert!(alice.store.payer().unwrap().will_handshake(&to), "the confirmation above the fork is cleared: the payer makes a first payment again");
}

/// A wallet file whose pair state does not read is an error, never a state with a pair missing or a hang deriving tags: bad hex (a leading `+` included), a pair with no payment
/// recorded, a pair id that repeats, a counter past any honest use, and counters whose total is past it.
#[test]
fn story_24_7b_a_malformed_pair_state_is_refused_and_never_read_with_a_pair_missing() {
    use wallet::pair_state::{PayeeSnapshot, PayerSnapshot, Payee};
    let mut h = Hasher::new().unwrap();
    let dir = tmp("malformed");
    let bob = Wallet::new(&mut h, &dir, "bob");
    let keys = || bob.keys.pair_keys().clone();
    let hex64 = |b: char| b.to_string().repeat(64);
    let rec = |pair: u64, key: &str, highest: u64| serde_json::json!({"pair": pair, "key": key, "highest": highest, "since": 1, "first_value": 0});
    let payee = |pairs: Vec<serde_json::Value>| -> PayeeSnapshot { serde_json::from_value(serde_json::json!({"pairs": pairs, "next_pair": 0, "forgotten": 0})).unwrap() };
    let good = payee(vec![rec(0, &hex64('1'), 3), rec(1, &hex64('2'), 0)]);
    assert!(Payee::from_snapshot(keys(), &good).is_ok(), "a well-formed snapshot reads");
    let plus = format!("+{}", "1".repeat(63));
    for (what, snap) in [
        ("a leading plus in a key", payee(vec![rec(0, &plus, 0)])),
        ("a short key", payee(vec![rec(0, &"1".repeat(62), 0)])),
        ("a repeated pair id", payee(vec![rec(0, &hex64('1'), 0), rec(0, &hex64('2'), 0)])),
        ("the last pair id", payee(vec![rec(u64::MAX, &hex64('1'), 0)])),
        ("a counter past any honest use", payee(vec![rec(0, &hex64('1'), 1 << 40)])),
        ("one key in two records", payee(vec![rec(0, &hex64('1'), 0), rec(1, &hex64('1'), 0)])),
    ] {
        assert!(Payee::from_snapshot(keys(), &snap).is_err(), "{what}: refused, not read with a pair missing");
    }
    let _alone = BIG.lock();
    // Two pairs whose counters together pass 2^24: a file the wallet itself saves once its payers have paid that often, so it must read.
    let many = payee((0..2).map(|i| rec(i, &hex64(char::from(b'a' + i as u8)), (1 << 23) + 1)).collect());
    assert_eq!(Payee::from_snapshot(keys(), &many).expect("no bound on the total").pairs().len(), 2);
    let payer = |pairs: serde_json::Value| -> PayerSnapshot { serde_json::from_value(serde_json::json!({"pairs": pairs, "seen": []})).unwrap() };
    let sending = |sent: Vec<String>| serde_json::json!([{"to": hex64('3'), "key": hex64('4'), "trailer": hex64('5'), "sent": sent}]);
    assert!(Payer::from_snapshot(&payer(sending(vec![hex64('6')]))).is_ok(), "a well-formed payer reads");
    assert!(Payer::from_snapshot(&payer(sending(vec![]))).is_err(), "a pair with no payment recorded is refused");
    assert!(Payer::from_snapshot(&payer(sending(vec![plus.clone()]))).is_err(), "a leading plus in a commitment is refused");
}

/// A wallet file whose pair went past 2^24, as an earlier version saved it and then refused it at every open for a scan, opens, scans on and finds the next payment.
#[test]
fn a_file_an_earlier_version_saved_and_refused_scans_again() {
    let _alone = BIG.lock();
    let mut h = Hasher::new().unwrap();
    let dir = tmp("blocked");
    let mut bob = Wallet::new(&mut h, &dir, "bob");
    let (key, at) = ([7u8; 32], (1u64 << 24) + 6);
    let hex: String = key.iter().map(|b| format!("{b:02x}")).collect();
    // The pair's handshake is in block 1, which the wallet has scanned.
    let mut chain = Chain::default();
    chain.pad(1);
    bob.scan(&mut h, &mut chain);
    let saved = serde_json::json!({"pairs": [{"pair": 0, "key": hex, "highest": at, "since": 1, "first_value": 0}], "next_pair": 1, "forgotten": 0});
    bob.store.stage_pair_state(None, Some(serde_json::from_value(saved).unwrap()));
    bob.store.set_default_city(3).unwrap(); // any save writes the staged state
    let (path, entropy, pk) = (bob.path.clone(), bob.entropy.clone(), bob.keys.address().pk);
    drop(bob);

    let mut bob = Wallet::open(&mut h, &entropy, path);
    push_repeat(&mut h, &mut chain, &key, &pk, at + 1);
    bob.scan(&mut h, &mut chain);
    assert_eq!(bob.notes().len(), 1);
}

/// Block `tip + 1` holds the payment at `counter` of a pair, with a change output nobody here holds.
fn push_repeat(h: &mut Hasher, chain: &mut Chain, key: &[u8; 32], pk: &Field, counter: u64) {
    let epoch = wallet::view::epoch_of_height(NET, chain.tip_height() + 1);
    let out = seal_recipient(h, key, counter, pk, VALUE + counter, &rseed(), epoch).unwrap();
    let change = seal_change_nobody_holds(h, &[5; 32], 1, &rseed(), epoch).unwrap();
    chain.push("repeat", vec![Sealed { out, trailer: None }, Sealed { out: change, trailer: None }]);
}

/// `rescan --from N` keeps a pair whose handshake is below N with its highest counter, and reads the blocks above again. Every payment in them is found again, also one
/// whose counter is far below the highest: past counters stay matched. The blocks are read by a wallet file that was closed and opened, as the command does it.
#[test]
fn a_rescan_from_a_block_finds_every_payment_again() {
    let mut h = Hasher::new().unwrap();
    let dir = tmp("rescan-from");
    let mut bob = Wallet::new(&mut h, &dir, "bob");
    let (entropy, path, pk) = (bob.entropy.clone(), bob.path.clone(), bob.keys.address().pk);
    let hs = handshake(bob.keys.pair_address()).unwrap();
    let mut chain = Chain::default();
    let first = seal_recipient(&mut h, &hs.pair_key, 0, &pk, VALUE, &rseed(), wallet::view::epoch_of_height(NET, 1)).unwrap();
    let change = seal_change_nobody_holds(&mut h, &[5; 32], 1, &rseed(), 0).unwrap();
    chain.push("handshake", vec![Sealed { out: first, trailer: Some(Box::new(hs.trailer)) }, Sealed { out: change, trailer: None }]);
    // One payment a block, each as far ahead as a payer may go, then one mined very late.
    for i in 1..=100 {
        push_repeat(&mut h, &mut chain, &hs.pair_key, &pk, i * 32);
    }
    push_repeat(&mut h, &mut chain, &hs.pair_key, &pk, 33);
    bob.scan(&mut h, &mut chain);
    let live = bob.notes();
    assert_eq!(live.len(), 102);
    drop(bob);
    for from in [2, 10, 101, 102] {
        let mut bob = Wallet::open(&mut h, &entropy, path.clone());
        assert!(bob.store.rescan(from).unwrap().notes_removed > 0);
        bob.scan(&mut h, &mut chain);
        assert_eq!(bob.notes(), live, "rescan --from {from}");
    }
}
