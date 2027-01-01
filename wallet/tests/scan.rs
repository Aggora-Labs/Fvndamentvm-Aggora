//! Story 3.2's acceptance, on the pair-key note format (Story 24.7a, D-848), against a scripted chain. Run: `cargo test -p wallet --release scan`
//! (from `wallet/`: `cargo test --release scan`).
//!
//! A scripted block holds PAYMENTS: two encrypted outputs each, slot 0 then slot 1, and a first payment's 800 B handshake trailer on slot 0. The scripted source
//! derives each output's slot from its rank among the block's encrypted outputs, as the node's does (a node-sent slot is never believed). A payment to this wallet
//! is found by the handshake on its slot 0 (then the recipient's tag at counter 0 and a commitment that opens); the wallet's own change is found by the change tag.
use ark_grumpkin::Affine;
use ark_serialize::{CanonicalDeserialize, CanonicalSerialize, Compress, Validate};
use agc_constants::Network;
use sha2::{Digest, Sha256};
use std::path::PathBuf;
use wallet::enc::{decode_epk, note_r, ScanKey};
use wallet::hash::{Field, Hasher};
use wallet::keys::Keys;
use wallet::pair::{change_tag, handshake, seal_change, seal_change_nobody_holds, seal_recipient, TRAILER_LEN};
use wallet::pair_state::Payer;
use wallet::scan::{
    sync, BlockMeta, ChainSource, CompactOutput, FullOutput, ScanError, ScanFailed, SourceError, Tip,
};
use wallet::inclusion::{Fact, PaymentKey, PaymentRecord, Undone};
use wallet::note::Note;
use wallet::plonk::pay::{select_pair_excluding, spend_two, two_input_len, WIRE_LEN_TWO};
use wallet::send::{fee_for_size, Membership, PaymentRequest};
use wallet::store::SpendMark;
use wallet::submit::{confirm, Confirmation, Inclusion, Transport, TransportError};
use wallet::store::{Kdf, Store, StoreError, REORG_WINDOW};

mod common; // the pinned PLONK assets (Story 21.9's real two-input payment)

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("agc-scan-test-{}-{name}", std::process::id()));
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

/// One output as a block carries it: the commitment, the 40 B ciphertext, the 4 B tag and, on a first payment's slot 0 output, the 800 B handshake trailer. Its
/// slot is not stored: the scripted source derives it from the output's rank among the block's encrypted outputs.
#[derive(Clone, Debug)]
struct SealedOutput {
    commitment: Field,
    ciphertext: [u8; 40],
    tag: [u8; 4],
    trailer: Option<Box<[u8; TRAILER_LEN]>>,
    /// `false`: a public note's leaf (a bare leaf: no tag, no ciphertext, no trailer).
    encrypted: bool,
}

/// A payment as a block carries it: its two encrypted outputs, slot 0 then slot 1. `commitment` and `r` are those of the recipient's note.
#[derive(Clone, Debug)]
struct Payment {
    out: [SealedOutput; 2],
    commitment: Field,
    r: Field,
}

impl Payment {
    fn outs(&self) -> Vec<SealedOutput> {
        self.out.to_vec()
    }
}

fn sealed(o: wallet::pair::PairOutput, trailer: Option<&[u8; TRAILER_LEN]>) -> SealedOutput {
    SealedOutput { commitment: o.commitment, ciphertext: o.ciphertext, tag: o.tag, trailer: trailer.map(|t| Box::new(*t)), encrypted: true }
}

/// A FIRST payment to `to`: a fresh handshake (its trailer on slot 0), slot 0 the recipient's output at counter 0 under that pair key, slot 1 a change sealed under a
/// secret nobody holds.
fn seal_first(h: &mut Hasher, to: &Keys, value: u64, rs: [u8; 32], epoch: u32) -> Payment {
    let hs = handshake(to.pair_address()).unwrap();
    let main = seal_recipient(h, &hs.pair_key, 0, &to.address().pk, value, &rs, epoch).unwrap();
    let change = seal_change_nobody_holds(h, &to.address().pk, 0, &rseed(), epoch).unwrap();
    let commitment = main.commitment;
    Payment { out: [sealed(main, Some(&hs.trailer)), sealed(change, None)], commitment, r: note_r(&rs) }
}

/// A leaf that is not an encrypted output (a public note's leaf, or filler): the by-`pk` pass reads those, and pass 1 passes over it.
fn bare(commitment: Field) -> SealedOutput {
    SealedOutput { commitment, ciphertext: [0; 40], tag: [0; 4], trailer: None, encrypted: false }
}

/// Story 18.6: every payment to the wallet here is lifted by `LIFT` base units so it is worth more than a fee: a note below the fee is DUST and is kept in
/// a list apart (the dust tests are in `tests/dust.rs`), and these tests are about ordinary notes. `value` is the amount ABOVE the lift.
const LIFT: u64 = 1_000_000;

/// A first payment to `to` of `value + LIFT`.
fn pay(h: &mut Hasher, to: &Keys, value: u64, epoch: u32) -> Payment {
    seal_first(h, to, value + LIFT, rseed(), epoch)
}

/// The scripted chains here are LocalNet's (10 blocks an epoch): a block's served epoch is the one its height gives (Story 21.1), so a test that wants a note of a
/// later epoch lays down empty blocks until its heights are in it. An output must be sealed under the epoch of the block that carries it.
const NET: Network = Network::LocalNet;

#[derive(Clone)]
struct MockBlock {
    hash: Field,
    prev: Field,
    outputs: Vec<SealedOutput>,
}

fn block_hash(prev: &Field, label: &str, h: u64) -> Field {
    Sha256::digest([&prev[..], label.as_bytes(), &h.to_le_bytes()].concat()).into()
}

/// Blocks 1.. ; height 0 is the genesis with hash `[0; 32]` and no outputs.
#[derive(Clone, Default)]
struct Mock {
    blocks: Vec<MockBlock>,
    /// (height, positions) of every pass-2 request.
    full_requests: Vec<(u64, Vec<u32>)>,
    compact_requests: Vec<u64>,
    fail_full_at: Option<u64>,
}

impl Mock {
    fn push(&mut self, label: &str, outputs: Vec<SealedOutput>) {
        let h = self.blocks.len() as u64 + 1;
        let prev = self.blocks.last().map(|b| b.hash).unwrap_or([0u8; 32]);
        self.blocks.push(MockBlock { hash: block_hash(&prev, label, h), prev, outputs });
    }

    /// Empty blocks up to and including block `height`.
    fn pad_to(&mut self, height: u64) {
        while (self.blocks.len() as u64) < height {
            self.push("pad", vec![]);
        }
    }

    /// A chain that keeps the first `keep` blocks.
    fn truncated(&self, keep: usize) -> Mock {
        Mock { blocks: self.blocks[..keep].to_vec(), ..Default::default() }
    }

    fn first_index(&self, height: u64) -> u64 {
        self.blocks[..height as usize - 1].iter().map(|b| b.outputs.len() as u64).sum()
    }
}

fn y_of(epk: &[u8; 32]) -> [u8; 32] {
    let p = Affine::deserialize_with_mode(&epk[..], Compress::Yes, Validate::No).unwrap();
    let mut y = [0u8; 32];
    p.y.serialize_uncompressed(&mut y[..]).unwrap();
    y
}

impl ChainSource for Mock {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        let n = self.blocks.len() as u64;
        Ok(Tip { height: n, hash: self.blocks.last().map(|b| b.hash).unwrap_or([0u8; 32]) })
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
        self.compact_requests.push(height);
        let b = &self.blocks[height as usize - 1];
        // The slot is the output's rank among the block's encrypted outputs, modulo 2: a payment's two outputs are adjacent, as the node's leaf order has them.
        let mut rank = 0usize;
        Ok(b.outputs
            .iter()
            .map(|o| {
                if !o.encrypted {
                    return CompactOutput { tag: [0; 4], trailer: None, encrypted: false, slot: 0 };
                }
                let slot = (rank % 2) as u8;
                rank += 1;
                CompactOutput { tag: o.tag, trailer: o.trailer.clone(), encrypted: true, slot }
            })
            .collect())
    }
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        self.full_requests.push((height, positions.to_vec()));
        if self.fail_full_at == Some(height) {
            return Err(SourceError("connection lost mid-block".into()));
        }
        let b = &self.blocks[height as usize - 1];
        Ok(positions
            .iter()
            .map(|&p| FullOutput { commitment: b.outputs[p as usize].commitment, ciphertext: b.outputs[p as usize].ciphertext })
            .collect())
    }
}

struct Fixture {
    h: Hasher,
    me: Keys,
    key: ScanKey,
    others: Vec<Keys>,
    path: PathBuf,
    store: Store,
}

fn fixture(name: &str) -> Fixture {
    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let others = (0..3).map(|_| Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap().1).collect();
    let dir = tmp(name);
    let path = dir.join("w.agcw");
    let store = Store::create(&path, "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, me.address(), true).unwrap();
    let key = ScanKey::from_keys(&me).unwrap();
    Fixture { h, me, key, others, path, store }
}

/// `n` payments to other people, as `2 * n` encrypted outputs (each payment a first payment with its own trailer, its change sealed to nobody).
fn others_outputs(f: &mut Fixture, n: usize, epoch: u32) -> Vec<SealedOutput> {
    (0..n)
        .flat_map(|i| {
            let to = &f.others[i % f.others.len()];
            seal_first(&mut f.h, to, 1000 + i as u64, rseed(), epoch).outs()
        })
        .collect()
}

/// The nullifier of the note a payment pays to `sk`'s wallet.
fn nullifier_of(h: &mut Hasher, sk: &Field, coin: &Payment) -> Field {
    h.nullifier(sk, &coin.commitment, &coin.r).unwrap()
}

#[test]
fn scan_finds_every_note_sent_to_me_and_no_one_elses() {
    let mut f = fixture("finds");
    let mut chain = Mock::default();
    chain.pad_to(69);
    let o = others_outputs(&mut f, 20, 7);
    chain.push("a", o);
    // Block 71: ten other payments (20 outputs), my two payments among them, each a first payment of two outputs: the first after the second payment, the second last.
    let mut b2 = others_outputs(&mut f, 10, 7);
    let m1 = pay(&mut f.h, &f.me, 5_000_000_000, 7);
    let m2 = pay(&mut f.h, &f.me, 42, 7);
    b2.splice(4..4, m1.outs());
    b2.extend(m2.outs());
    chain.push("b", b2);
    chain.pad_to(79);
    let o = others_outputs(&mut f, 15, 8);
    chain.push("c", o);

    let rep = sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(rep.blocks_scanned, 80);
    let notes = f.store.notes().unwrap();
    assert_eq!(notes.len(), 2, "exactly my two notes");
    let by_commit = |c: &Field| notes.iter().find(|n| &n.commitment == c).unwrap();
    // Block 70 has 40 outputs, so block 71 starts at leaf 40; my first payment's slot 0 follows two other payments (4 outputs), my second follows 22 outputs.
    let n1 = by_commit(&m1.commitment);
    assert_eq!((n1.amount, n1.stamp, n1.leaf_index), (5_000_000_000 + LIFT, 7, Some(40 + 4)));
    assert_eq!(n1.pk, f.me.address().pk);
    let n2 = by_commit(&m2.commitment);
    assert_eq!((n2.amount, n2.leaf_index), (42 + LIFT, Some(40 + 22)));
    // The decrypted note opens its own commitment under the circuit's Poseidon2.
    assert!(n1.verify(&mut f.h).unwrap() && n2.verify(&mut f.h).unwrap());
    assert_eq!(f.store.last_scanned_height(), 80);
    assert!(rep.duplicates.is_empty());

    // It survives a restart.
    drop(f.store);
    let s = Store::open(&f.path, "pw").unwrap();
    assert_eq!(s.notes().unwrap().len(), 2);
    assert_eq!(s.last_scanned_height(), 80);
}

#[test]
fn scan_a_block_of_other_peoples_notes_stores_nothing_and_does_the_same_work_for_every_payment() {
    let mut f = fixture("others");
    let mut chain = Mock::default();
    let o = others_outputs(&mut f, 60, 0);
    chain.push("a", o);
    let rep = sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert!(f.store.notes().unwrap().is_empty());
    assert!(rep.found.is_empty() && rep.messages().is_empty());
    // The only per-payment work is the one handshake (an ECDH and one decapsulation) on its trailer; the only data-dependent work is the tag-match count, which is
    // all a timing observer sees (a 4-byte tag: about 1 in 2^32 on random tags), and the request to the node is the whole block, whatever it holds.
    assert_eq!(rep.stats.ecdh, 60);
    assert_eq!(rep.stats.malformed, 0);
    assert_eq!(rep.stats.decrypt_attempts, rep.stats.tag_matches);
    let asked: usize = chain.full_requests.iter().map(|(_, p)| p.len()).sum();
    assert_eq!(asked, 120, "every encrypted output of the block is asked for, not the survivors of a tag");
    // And it is not a block-dependent outcome: another wallet over the same block does the same handshake count.
    let (e2, k2) = Keys::generate(agc_constants::Network::LocalNet, &mut f.h).unwrap();
    let p2 = tmp("others2").join("w.agcw");
    let mut s2 = Store::create(&p2, "pw", Kdf::TESTING, &e2, agc_constants::Network::LocalNet, k2.address(), true).unwrap();
    let r2 = sync(&mut s2, &ScanKey::from_keys(&k2).unwrap(), &mut chain, &mut f.h).unwrap();
    assert_eq!(r2.stats.ecdh, 60);
}

/// The old rule asked the node for the ciphertexts of the tag survivors only; since Story 16.9 the request is a function of the block and not of the wallet, and the
/// pair-key scan keeps it: every encrypted output of a block that has any is asked for, in leaf order, whether or not a tag matched.
#[test]
fn scan_fetches_every_encrypted_output_of_a_block_whether_or_not_a_tag_matched() {
    let mut f = fixture("tagfirst");
    let mut chain = Mock::default();
    let mut outs = others_outputs(&mut f, 150, 0);
    let mine = pay(&mut f.h, &f.me, 9, 0);
    outs.splice(150..150, mine.outs());
    chain.push("a", outs);
    let rep = sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(f.store.notes().unwrap().len(), 1);
    assert_eq!(chain.compact_requests, vec![1]);
    let (_, asked) = &chain.full_requests[0];
    assert_eq!(asked, &(0..302u32).collect::<Vec<_>>(), "all 302 encrypted outputs, in leaf order, mine among them");
    // Only the payments' handshakes cost an ECDH, and only a payment that is mine has a tag that matches: the 4-byte tag leaves no false positive to chase.
    assert_eq!(rep.stats.ecdh, 151);
    assert!(rep.stats.tag_matches >= 1 && rep.stats.tag_matches < 10, "{:?}", rep.stats);
    assert_eq!(rep.stats.decrypt_attempts, rep.stats.tag_matches);
}

#[test]
fn scan_drops_an_output_whose_commitment_does_not_open_and_never_stores_it() {
    let mut f = fixture("dropped");
    let mut chain = Mock::default();
    // The sender seals "5" but the chain records a commitment to 100. The recipient's key binds the served commitment and the commitment check IS the authentication
    // (no AEAD tag): the tag still matches, the output is dropped, nothing is stored, and the note is never spendable.
    let a = *f.me.address();
    let rs = rseed();
    let mut bad = seal_first(&mut f.h, &f.me, 5, rs, 0);
    bad.out[0].commitment = f.h.note(&a.pk, 100, &note_r(&rs), 0).unwrap();
    // The same for the wallet's own change: its tag is a keyed hash of the commitment, so the forger recomputes the tag for the served commitment and leaves the
    // ciphertext sealed for the true one.
    let cs = *f.me.pair_keys().change_secret();
    let mut forged = seal_first(&mut f.h, &f.others[0], 1, rseed(), 0);
    let real = seal_change(&mut f.h, &cs, &a.pk, 5, &rs, 0).unwrap();
    let lie = f.h.note(&a.pk, 100, &note_r(&rs), 0).unwrap();
    forged.out[1] = SealedOutput { commitment: lie, ciphertext: real.ciphertext, tag: change_tag(&cs, &lie), trailer: None, encrypted: true };
    let mut outs = others_outputs(&mut f, 5, 0);
    outs.extend(bad.outs());
    outs.extend(forged.outs());
    chain.push("a", outs);
    let rep = sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert!(f.store.notes().unwrap().is_empty(), "an output that does not open is never spendable");
    assert!(rep.found.is_empty());
    assert!(rep.stats.dropped >= 2, "both passed their tag and were dropped by the commitment check: {:?}", rep.stats);
}

/// A payment's two outputs are told apart by their tags and not by a field of the node's: the wallet's own change is found by the CHANGE TAG under its change
/// secret, in either slot, and an output whose tag is not that tag is not found. (The old rule bound the output's index in its transaction to the key; the slot
/// binds nothing now.)
#[test]
fn a_payments_change_output_is_found_by_its_change_tag_in_either_slot() {
    let mut f = fixture("change-tag");
    let a = *f.me.address();
    let cs = *f.me.pair_keys().change_secret();
    let to = f.others[0].pair_address().clone();
    // A first payment from this wallet to another: the recipient's output, and this wallet's change. The trailer rides on slot 0 whichever output is there.
    let hs = handshake(&to).unwrap();
    let theirs = seal_recipient(&mut f.h, &hs.pair_key, 0, &to.pk, 70 + LIFT, &rseed(), 0).unwrap();
    let change = seal_change(&mut f.h, &cs, &a.pk, 30 + LIFT, &rseed(), 0).unwrap();
    for (name, flip) in [("change-tag-slot-1", false), ("change-tag-slot-0", true)] {
        let mut g = fixture(name);
        let outs = if flip {
            vec![sealed(change.clone(), Some(&hs.trailer)), sealed(theirs.clone(), None)]
        } else {
            vec![sealed(theirs.clone(), Some(&hs.trailer)), sealed(change.clone(), None)]
        };
        let mut chain = Mock::default();
        chain.push("a", outs);
        sync(&mut g.store, &f.key, &mut chain, &mut f.h).unwrap();
        let notes = g.store.notes().unwrap();
        assert_eq!(notes.len(), 1, "{name}: only the change output is mine");
        assert_eq!((notes[0].amount, notes[0].leaf_index), (30 + LIFT, Some(u64::from(flip) ^ 1)), "{name}");
    }

    // The same output with another tag: it is not found. (The tag is a keyed hash of the commitment, so a node cannot move it to another output.)
    let mut g = fixture("change-tag-wrong");
    let mut wrong = sealed(change.clone(), None);
    wrong.tag[0] ^= 1;
    let mut chain = Mock::default();
    chain.push("a", vec![sealed(theirs.clone(), Some(&hs.trailer)), wrong]);
    sync(&mut g.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert!(g.store.notes().unwrap().is_empty(), "an output whose tag is not the change tag is not found");
}

/// A payment TO this wallet is found in either slot: the trailer is on slot 0, and the recipient's output (its tag at counter 0) may be the one in slot 1.
#[test]
fn a_payment_to_me_is_found_whichever_slot_holds_it() {
    let mut f = fixture("either-slot");
    let m = pay(&mut f.h, &f.me, 11, 0);
    let mut chain = Mock::default();
    // Slot 0 is the sender's change (and carries the trailer); the output that is mine is in slot 1.
    let (main, change) = (m.out[0].clone(), m.out[1].clone());
    chain.push("a", vec![SealedOutput { trailer: main.trailer.clone(), ..change }, SealedOutput { trailer: None, ..main }]);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    let notes = f.store.notes().unwrap();
    assert_eq!((notes.len(), notes[0].commitment, notes[0].leaf_index), (1, m.commitment, Some(1)));
}

/// The scan holds the source to the shape of a payment: a handshake trailer on a slot 1 output, or encrypted outputs that are not a whole number of payments, is a
/// fault of the source, and nothing of the block is stored.
#[test]
fn scan_refuses_a_trailer_on_slot_one_and_an_odd_number_of_encrypted_outputs() {
    let mut f = fixture("shape");
    let m = pay(&mut f.h, &f.me, 11, 0);
    // The trailer on the second output of the payment.
    let (first, second) = (m.out[1].clone(), m.out[0].clone());
    let mut chain = Mock::default();
    chain.push("a", vec![first, second]);
    let r = sync(&mut f.store, &f.key, &mut chain, &mut f.h);
    assert!(matches!(r.as_ref().map_err(|e| &e.error), Err(ScanError::BadSource(m)) if m.contains("out of place in its payment")), "{:?}", r.err());
    assert_eq!((f.store.last_scanned_height(), f.store.notes().unwrap().len()), (0, 0));
    // One encrypted output alone is not a payment.
    let mut chain = Mock::default();
    chain.push("a", vec![m.out[0].clone()]);
    let r = sync(&mut f.store, &f.key, &mut chain, &mut f.h);
    assert!(matches!(r.as_ref().map_err(|e| &e.error), Err(ScanError::BadSource(m)) if m.contains("not a whole number of payments")), "{:?}", r.err());
    assert_eq!((f.store.last_scanned_height(), f.store.notes().unwrap().len()), (0, 0));
    // The control: the payment whole is found.
    let mut chain = Mock::default();
    chain.push("a", m.outs());
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(f.store.notes().unwrap().len(), 1);
}

#[test]
fn scan_counts_a_repeated_commitment_as_one_spendable_note() {
    let mut f = fixture("dupes");
    let mut chain = Mock::default();
    let m = pay(&mut f.h, &f.me, 77, 0);
    let mut b1 = others_outputs(&mut f, 2, 0);
    b1.extend(m.outs());
    b1.extend(m.outs()); // the same payment twice in one block
    chain.push("a", b1);
    chain.push("b", m.outs()); // and again in a later block
    let rep = sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(f.store.notes().unwrap().len(), 1, "one spendable note");
    // The scan's own pair state counts a commitment once however often it appears, so one scan reports it once and no duplicate (U-1).
    assert_eq!(rep.found.len(), 1);
    assert!(rep.duplicates.is_empty());
    // A LATER scan (a fresh pair state) that meets the same payment again in a new block finds the commitment held already: counted once, reported as a duplicate.
    chain.push("c", m.outs());
    let rep = sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(f.store.notes().unwrap().len(), 1, "still one spendable note");
    assert!(rep.found.is_empty());
    assert_eq!(rep.duplicates.len(), 1);
    assert!(rep.messages().iter().any(|s| s.contains("arrived twice")));
}

#[test]
fn scan_a_reorg_that_drops_my_block_removes_the_note() {
    let mut f = fixture("reorg-drop");
    let mut a = Mock::default();
    for i in 1..=5u64 {
        let mut outs = others_outputs(&mut f, 3, 0);
        if i == 3 {
            outs.extend(pay(&mut f.h, &f.me, 1234, 0).outs());
        }
        a.push("A", outs);
    }
    sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    assert_eq!(f.store.notes().unwrap().len(), 1);
    // The chain forks after block 2; the new blocks 3..6 do not hold my payment.
    let mut b = a.truncated(2);
    for _ in 3..=6u64 {
        let o = others_outputs(&mut f, 3, 0);
        b.push("B", o);
    }
    let rep = sync(&mut f.store, &f.key, &mut b, &mut f.h).unwrap();
    assert_eq!(rep.rolled_back_to, Some(2));
    assert_eq!(rep.notes_removed, 1);
    assert!(f.store.notes().unwrap().is_empty(), "the note from the dropped block is gone");
    assert_eq!(f.store.last_scanned_height(), 6);
    assert!(rep.messages()[0].contains("reorganised"));
}

/// DW-2262: pairs forgotten over the bound do not come back when the blocks that pushed them out are undone, so the scan that undid blocks says what brings them
/// back. A scan that undid nothing, and a wallet that has forgotten nobody, say nothing of it.
#[test]
fn dw_2262_undone_blocks_after_a_forgotten_pair_say_that_a_rescan_finds_it() {
    for forgotten in [2u64, 0] {
        let mut f = fixture(&format!("reorg-forgotten-{forgotten}"));
        let mut a = Mock::default();
        for _ in 1..=5u64 {
            let o = others_outputs(&mut f, 2, 0);
            a.push("A", o);
        }
        sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
        f.store.stage_pair_state(None, Some(serde_json::from_str(&format!("{{\"forgotten\":{forgotten}}}")).unwrap()));
        let o = others_outputs(&mut f, 2, 0);
        a.push("A", o);
        let quiet = sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
        assert_eq!((quiet.rolled_back_to, quiet.forgotten_before_undone_blocks), (None, 0), "nothing was undone");
        let mut b = a.truncated(4);
        for _ in 5..=8u64 {
            let o = others_outputs(&mut f, 2, 0);
            b.push("B", o);
        }
        let rep = sync(&mut f.store, &f.key, &mut b, &mut f.h).unwrap();
        assert_eq!((rep.rolled_back_to, rep.forgotten_before_undone_blocks), (Some(4), forgotten));
        assert_eq!(rep.messages().iter().any(|m| m.contains("agc-wallet rescan") && m.contains("2 person(s)")), forgotten > 0, "{:?}", rep.messages());
        assert_eq!(rep.pairs_forgotten, 0, "this scan forgot nobody");
    }
    // The sentence said when a pair is forgotten no longer promises that a scan from the start could never find it.
    let said = wallet::words::pairs_forgotten(3, wallet::pair_state::MAX_IDLE_PAIRS);
    assert!(said.contains("while the chain is the same") && said.contains("agc-wallet rescan"), "{said}");
}

/// A receiver with more one-time payers than the wallet keeps misses the later payment of one it forgot. A scan from the start with a larger bound finds it,
/// and the bound stays with the wallet file.
#[test]
fn a_rescan_with_more_payers_finds_the_later_payment_of_a_forgotten_one() {
    let mut f = fixture("max-payers");
    assert_eq!(f.store.max_payers(), wallet::pair_state::MAX_IDLE_PAIRS);
    f.store.set_max_payers(2).unwrap();
    let pk = f.me.address().pk;
    // Three people pay once, the first of them the least.
    let mut a = Mock::default();
    let mut keys = Vec::new();
    for value in [10u64, 20, 30] {
        let hs = handshake(f.me.pair_address()).unwrap();
        let main = seal_recipient(&mut f.h, &hs.pair_key, 0, &pk, value + LIFT, &rseed(), 0).unwrap();
        let change = seal_change_nobody_holds(&mut f.h, &pk, 0, &rseed(), 0).unwrap();
        a.push("A", vec![sealed(main, Some(&hs.trailer)), sealed(change, None)]);
        keys.push(hs.pair_key);
    }
    let rep = sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    assert_eq!(rep.pairs_forgotten, 1);
    let said = rep.messages();
    assert!(said.iter().any(|m| m.contains("at most 2 of them") && m.contains("agc-wallet rescan --node HOST:PORT --max-payers N")), "{said:?}");
    // The one forgotten pays again: a repeat, with no handshake.
    let repeat = seal_recipient(&mut f.h, &keys[0], 1, &pk, 40 + LIFT, &rseed(), 0).unwrap();
    let change = seal_change_nobody_holds(&mut f.h, &pk, 0, &rseed(), 0).unwrap();
    a.push("A", vec![sealed(repeat, None), sealed(change, None)]);
    let rep = sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    assert!(rep.found.is_empty(), "the repeat of a forgotten payer is missed");

    f.store.set_max_payers(3).unwrap();
    drop(f.store);
    let mut store = Store::open(&f.path, "pw").unwrap();
    assert_eq!(store.max_payers(), 3, "the bound stays with the file");
    store.rescan(0).unwrap();
    let rep = sync(&mut store, &f.key, &mut a, &mut f.h).unwrap();
    assert!(rep.found.iter().any(|n| n.amount == 40 + LIFT), "{:?}", rep.found);
    assert_eq!((rep.pairs_forgotten, store.notes().unwrap().len()), (0, 4));
    assert_eq!(store.payee(f.me.pair_keys().clone()).unwrap().forgotten_pairs(), 0, "counted afresh");
}

/// A file that names no bound, as every file from before the option, opens with the default, and the command refuses a bound outside its range.
#[test]
fn the_payer_limit_defaults_and_is_held_to_its_range() {
    let f = fixture("max-payers-default");
    drop(f.store);
    let mut store = Store::open(&f.path, "pw").unwrap();
    assert_eq!(store.max_payers(), wallet::pair_state::MAX_IDLE_PAIRS);
    store.set_max_payers(wallet::pair_state::MAX_IDLE_PAIRS_LIMIT).unwrap();
    store.set_max_payers(wallet::pair_state::MAX_IDLE_PAIRS).unwrap();
    drop(store);
    assert_eq!(Store::open(&f.path, "pw").unwrap().max_payers(), wallet::pair_state::MAX_IDLE_PAIRS);
    for bad in ["9999", "200001", "many"] {
        let o = std::process::Command::new(env!("CARGO_BIN_EXE_agc-wallet")).args(["rescan", "--node", "127.0.0.1:1", "--max-payers", bad]).output().unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(!o.status.success() && err.contains(&wallet::words::max_payers_range()), "{bad}: {err}");
    }
}

#[test]
fn scan_a_note_reincluded_at_a_new_height_survives_with_its_new_position() {
    let mut f = fixture("reorg-reinclude");
    let mine = pay(&mut f.h, &f.me, 555, 0);
    let mut a = Mock::default();
    for i in 1..=4u64 {
        let mut outs = others_outputs(&mut f, 2, 0);
        if i == 3 {
            outs.extend(mine.outs());
        }
        a.push("A", outs);
    }
    sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    let before = f.store.notes().unwrap();
    // Blocks 1 and 2 hold 4 outputs each (two payments); block 3 holds two other payments and then mine: its slot 0 is the fifth output.
    assert_eq!(before[0].leaf_index, Some(2 * 4 + 4));
    // After the fork the same payment lands in block 5, with more outputs before it.
    let mut b = a.truncated(2);
    for i in 3..=6u64 {
        let mut outs = others_outputs(&mut f, 4, 0);
        if i == 5 {
            outs.splice(2..2, mine.outs());
        }
        b.push("B", outs);
    }
    let rep = sync(&mut f.store, &f.key, &mut b, &mut f.h).unwrap();
    assert_eq!(rep.rolled_back_to, Some(2));
    let after = f.store.notes().unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].commitment, mine.commitment);
    assert_eq!(after[0].leaf_index, Some(2 * 4 + 8 * 2 + 2), "its new position in the tree");
}

#[test]
fn scan_a_reorg_deeper_than_the_window_rescans_from_genesis() {
    let mut f = fixture("reorg-deep");
    let mut a = Mock::default();
    a.push("A", pay(&mut f.h, &f.me, 1, 0).outs());
    for _ in 2..=3u64 {
        a.push("A", vec![]);
    }
    sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    assert_eq!(f.store.notes().unwrap().len(), 1);
    // A wholly different chain: no stored hash agrees.
    let mut b = Mock::default();
    for _ in 1..=3u64 {
        b.push("B", vec![]);
    }
    let rep = sync(&mut f.store, &f.key, &mut b, &mut f.h).unwrap();
    assert_eq!(rep.rolled_back_to, Some(0));
    assert!(f.store.notes().unwrap().is_empty());
    assert_eq!(f.store.last_scanned_height(), 3);
}

#[test]
fn scan_killed_mid_block_resumes_with_no_duplicate_and_no_gap() {
    let mut f = fixture("resume");
    let mut chain = Mock::default();
    let mut expected = Vec::new();
    for i in 1..=5u64 {
        let mut outs = others_outputs(&mut f, 3, 0);
        if i == 2 || i == 4 {
            let m = pay(&mut f.h, &f.me, 100 * i, 0);
            expected.push(m.commitment);
            outs.extend(m.outs());
        }
        chain.push("A", outs);
    }
    // The connection dies while block 4 is being read: block 4 is half done in memory, and nothing of it is saved.
    let mut flaky = chain.clone();
    flaky.fail_full_at = Some(4);
    let err = sync(&mut f.store, &f.key, &mut flaky, &mut f.h).unwrap_err();
    assert!(matches!(err.error, ScanError::Source(_)), "{:?}", err.error);
    assert_eq!(f.store.last_scanned_height(), 3, "committed up to the last whole block");
    // Block 2 is committed and will never be scanned again, so the failed sync is the only time to say so.
    assert_eq!(err.partial.found.len(), 1, "the payment in block 2 is reported despite the failure");
    assert_eq!(err.partial.found[0].commitment, expected[0]);
    assert_eq!(err.partial.blocks_scanned, 3);
    drop(f.store);

    // A restart (a new process: reopen the file) finishes the job.
    let mut store = Store::open(&f.path, "pw").unwrap();
    assert_eq!(store.notes().unwrap().len(), 1, "block 2's note, once");
    let rep = sync(&mut store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(rep.blocks_scanned, 2, "blocks 4 and 5 only: no gap, no repeat");
    let mut got: Vec<Field> = store.notes().unwrap().iter().map(|n| n.commitment).collect();
    got.sort();
    expected.sort();
    assert_eq!(got, expected);
    assert_eq!(store.last_scanned_height(), 5);
    // And re-running changes nothing.
    let rep2 = sync(&mut store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(rep2.blocks_scanned, 0);
    assert_eq!(store.notes().unwrap().len(), 2);
}

#[test]
fn the_store_takes_only_the_next_block() {
    let mut f = fixture("order");
    let h = [9u8; 32];
    assert!(matches!(f.store.apply_scanned_block(2, &h, &[]), Err(StoreError::BlockOutOfOrder { expected: 1, got: 2 })));
    f.store.apply_scanned_block(1, &h, &[]).unwrap();
    assert!(matches!(f.store.apply_scanned_block(1, &h, &[]), Err(StoreError::BlockOutOfOrder { expected: 2, got: 1 })));
    assert_eq!(f.store.last_scanned_height(), 1);
}

/// A served `y` (D-33 item 8) is a property of the point primitive `decode_epk`, which reads the handshake trailer's `epk` (its first 32 bytes) and still checks a
/// served `y` against the chain's `x` before it is used; the gRPC message no longer carries a `y`, so the scanner is not handed one. Through the scanner the rule
/// is: a trailer whose `epk` is not a usable point is counted malformed, stores nothing, and does not stop the scan.
#[test]
fn scan_uses_a_served_y_only_after_checking_it_against_the_chains_x_and_a_bad_trailer_epk_is_refused() {
    let mut f = fixture("served-y");
    let mine = pay(&mut f.h, &f.me, 31, 0);
    let epk: [u8; 32] = mine.out[0].trailer.as_ref().unwrap()[..32].try_into().unwrap();

    // The honest y: accepted, same result as without it.
    assert!(decode_epk(&epk, Some(&y_of(&epk))).is_some());
    assert_eq!(decode_epk(&epk, Some(&y_of(&epk))), decode_epk(&epk, None));
    let mut chain = Mock::default();
    let mut outs = others_outputs(&mut f, 5, 0);
    outs.extend(mine.outs());
    chain.push("a", outs);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(f.store.notes().unwrap().len(), 1);

    // A y off the curve is refused; so is -y (same x, wrong sign); so is a y with a non-canonical encoding.
    let mut y = y_of(&epk);
    assert!(decode_epk(&epk, Some(&{ y[0] ^= 1; y })).is_none(), "y off the curve");
    let neg_y = {
        let p = Affine::deserialize_with_mode(&epk[..], Compress::Yes, Validate::No).unwrap();
        let mut b = [0u8; 32];
        (-p.y).serialize_uncompressed(&mut b[..]).unwrap();
        b
    };
    assert!(decode_epk(&epk, Some(&neg_y)).is_none(), "-y");
    assert!(decode_epk(&epk, Some(&[0xff; 32])).is_none(), "non-canonical y");

    // Through the scanner: a trailer whose epk is no curve point is refused (malformed), not used, and the payment it rode on is not found.
    let mut f2 = fixture("served-y-bad");
    let mut mine2 = pay(&mut f2.h, &f2.me, 31, 0);
    let mut bad = **mine2.out[0].trailer.as_ref().unwrap();
    bad[..32].copy_from_slice(&[0xFF; 32]);
    mine2.out[0].trailer = Some(Box::new(bad));
    let mut c2 = Mock::default();
    c2.push("a", mine2.outs());
    let rep = sync(&mut f2.store, &f2.key, &mut c2, &mut f2.h).unwrap();
    assert!(f2.store.notes().unwrap().is_empty());
    assert_eq!((rep.stats.malformed, rep.stats.ecdh), (1, 1));
}

#[test]
fn a_store_from_before_the_scan_still_opens() {
    // Files written by Story 3.1 have no block hashes, no griefed list and no note heights.
    let mut f = fixture("compat");
    f.store.set_last_scanned_height(7).unwrap();
    let mut chain = Mock::default();
    // With no stored hashes the position cannot be verified; the scan trusts it and continues from 8.
    for _ in 1..=9u64 {
        chain.push("A", vec![]);
    }
    let rep = sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(rep.blocks_scanned, 2);
    assert_eq!(rep.rolled_back_to, None);
}

// ---- review patch tests -------------------------------------------------------------------------------------------

/// A chain that moves under the scanner: the first time block 3 is asked for (once, or once per `tip()` call if
/// `each_epoch`), the whole chain above block 1 is replaced by a new branch.
struct Moving {
    /// A payment (its two outputs) in block 2 of the first branch.
    mine: Vec<SealedOutput>,
    /// More outputs for block 2 of the first branch, beside `mine`: whole payments.
    extra: Vec<SealedOutput>,
    cur: Mock,
    generation: u64,
    swapped: bool,
    swaps: u32,
    each_epoch: bool,
}

impl Moving {
    fn new(mine: Vec<SealedOutput>, each_epoch: bool) -> Moving {
        let mut m = Moving { mine, extra: Vec::new(), cur: Mock::default(), generation: 0, swapped: false, swaps: 0, each_epoch };
        m.cur = m.make(0);
        m
    }
    fn make(&self, generation: u64) -> Mock {
        let mut c = Mock::default();
        c.push("shared", vec![]);
        for _ in 2..=5u64 {
            let outs = if generation == 0 && c.blocks.len() == 1 {
                [self.mine.clone(), self.extra.clone()].concat()
            } else {
                vec![]
            };
            c.push(&format!("gen{generation}"), outs);
        }
        c
    }
}

impl ChainSource for Moving {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        if self.each_epoch && self.swaps > 0 {
            self.generation += 1;
            self.cur = self.make(self.generation);
            self.swapped = false;
        }
        self.cur.tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        if height >= 3 && !self.swapped && (self.each_epoch || self.swaps == 0) {
            self.generation += 1;
            self.cur = self.make(self.generation);
            self.swapped = true;
            self.swaps += 1;
        }
        self.cur.block_meta(height)
    }
    fn compact_outputs(&mut self, h: u64) -> Result<Vec<CompactOutput>, SourceError> {
        self.cur.compact_outputs(h)
    }
    fn full_outputs(&mut self, h: u64, p: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        self.cur.full_outputs(h, p)
    }
}

#[test]
fn scan_a_chain_that_moves_mid_scan_removes_the_old_branch_note_and_does_not_report_it() {
    let mut f = fixture("moving");
    let mine = pay(&mut f.h, &f.me, 4242, 0);
    let mut src = Moving::new(mine.outs(), false);
    let rep = sync(&mut f.store, &f.key, &mut src, &mut f.h).unwrap();
    assert_eq!(src.swaps, 1, "the chain did move");
    assert!(f.store.notes().unwrap().is_empty(), "the note on the abandoned branch is gone");
    assert_eq!(rep.rolled_back_to, Some(1));
    assert_eq!(rep.notes_removed, 1);
    assert!(rep.found.is_empty(), "the report must not list a payment from a rolled-back block");
    assert_eq!(f.store.last_scanned_height(), 5);
}

#[test]
fn scan_a_chain_that_never_settles_gives_unsettled_and_stores_nothing_wrong() {
    let mut f = fixture("unsettled");
    let mine = pay(&mut f.h, &f.me, 1, 0);
    let mut src = Moving::new(mine.outs(), true);
    let r = sync(&mut f.store, &f.key, &mut src, &mut f.h);
    let e = r.unwrap_err();
    assert!(matches!(e.error, ScanError::Unsettled), "{:?}", e.error);
    // Whatever is stored is a consistent prefix of some branch, with no note from a dropped one beyond the fork.
    assert!(f.store.last_scanned_height() <= 2);
    assert!(f.store.notes().unwrap().is_empty(), "the only payment was on a branch that was dropped");
    assert!(e.partial.found.is_empty(), "and it is not reported");
}

#[test]
fn scan_a_lagging_node_is_an_error_and_keeps_the_notes() {
    let mut f = fixture("lagging");
    let mut chain = Mock::default();
    for i in 1..=4u64 {
        let outs = if i == 2 { pay(&mut f.h, &f.me, 10, 0).outs() } else { vec![] };
        chain.push("A", outs);
    }
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    // A node whose tip is block 0 (every stored height is above it).
    let mut lag = chain.truncated(0);
    let r = sync(&mut f.store, &f.key, &mut lag, &mut f.h);
    // Story 18.4 (DR-6, C1): every stored height is above the tip, so the scan names the command that recovers (`rescan`) and changes nothing.
    match r.as_ref().map_err(|e| &e.error) {
        Err(e @ ScanError::Stranded { tip: 0, last: 4 }) => assert!(e.to_string().contains("rescan"), "{e}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(f.store.notes().unwrap().len(), 1);
    assert_eq!(f.store.last_scanned_height(), 4);
}

#[test]
fn the_reorg_window_bounds_the_stored_block_hashes() {
    let mut f = fixture("window");
    let h = [1u8; 32];
    for i in 1..=REORG_WINDOW + 5 {
        f.store.apply_scanned_block(i, &h, &[]).unwrap();
    }
    let heights = f.store.scanned_heights_desc();
    assert!(heights.len() as u64 <= REORG_WINDOW, "{} hashes kept", heights.len());
    assert_eq!(heights[0], REORG_WINDOW + 5);
    assert!(f.store.block_hash(1).is_none() && f.store.block_hash(REORG_WINDOW + 5).is_some());
}

#[test]
fn a_store_file_written_before_story_3_2_opens() {
    use argon2::{Algorithm, Argon2, Params, Version};
    use chacha20poly1305::{aead::{Aead, KeyInit, Payload}, XChaCha20Poly1305, XNonce};
    use rand::RngCore;
    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02x}")).collect::<String>();
    let a = me.address();
    // Exactly Story 3.1's state: no block_hashes, no griefed, no per-note height.
    let state = format!(
        r#"{{"entropy":"{}","pk":"{}","pk_d":"{}","backup_confirmed":true,"last_scanned_height":12,"notes":[{{"pk":"{}","amount":9,"r":"{}","stamp":3,"commitment":"{}","leaf_index":null}}],"spent_nullifiers":[]}}"#,
        hex(&entropy), hex(&a.pk), hex(&a.pk_d), hex(&a.pk), hex(&[1u8; 32]), hex(&[2u8; 32])
    );
    let (mut salt, mut nonce) = ([0u8; 16], [0u8; 24]);
    rand::rngs::OsRng.fill_bytes(&mut salt);
    rand::rngs::OsRng.fill_bytes(&mut nonce);
    let mut header = b"AGCW".to_vec();
    header.push(1);
    for v in [64u32, 1, 1] {
        header.extend_from_slice(&v.to_le_bytes());
    }
    header.extend_from_slice(&salt);
    header.extend_from_slice(&nonce);
    let mut key = [0u8; 32];
    Argon2::new(Algorithm::Argon2id, Version::V0x13, Params::new(64, 1, 1, Some(32)).unwrap())
        .hash_password_into(b"pw", &salt, &mut key)
        .unwrap();
    let ct = XChaCha20Poly1305::new((&key).into())
        .encrypt(XNonce::from_slice(&nonce), Payload { msg: state.as_bytes(), aad: &header })
        .unwrap();
    header.extend_from_slice(&ct);
    let path = tmp("oldformat").join("w.agcw");
    std::fs::write(&path, &header).unwrap();
    let s = Store::open(&path, "pw").unwrap();
    assert_eq!(s.last_scanned_height(), 12);
    assert_eq!(s.notes().unwrap().len(), 1);
    assert!(s.scanned_heights_desc().is_empty());
}

// ---- second review pass ------------------------------------------------------------------------------------------

/// A `Mock` whose answers can be bent, to drive every `BadSource` refusal.
struct Tamper {
    inner: Mock,
    meta: fn(BlockMeta) -> BlockMeta,
    drop_compact_at: Option<u64>,
    drop_full_at: Option<u64>,
}

impl Tamper {
    fn new(inner: Mock) -> Tamper {
        Tamper { inner, meta: |m| m, drop_compact_at: None, drop_full_at: None }
    }
}

impl ChainSource for Tamper {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.inner.tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        Ok((self.meta)(self.inner.block_meta(height)?))
    }
    fn compact_outputs(&mut self, h: u64) -> Result<Vec<CompactOutput>, SourceError> {
        let mut v = self.inner.compact_outputs(h)?;
        if self.drop_compact_at == Some(h) {
            v.pop();
        }
        Ok(v)
    }
    fn full_outputs(&mut self, h: u64, p: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        let mut v = self.inner.full_outputs(h, p)?;
        if self.drop_full_at == Some(h) {
            v.pop();
        }
        Ok(v)
    }
}

/// Three blocks, my payment in block 2. Returns the chain and the payment's commitment.
fn three_blocks_with_mine_in_two(f: &mut Fixture) -> (Mock, Field) {
    let mut chain = Mock::default();
    let o = others_outputs(f, 4, 0);
    chain.push("A", o);
    let mine = pay(&mut f.h, &f.me, 77, 0);
    let mut o = others_outputs(f, 3, 0);
    o.extend(mine.outs());
    chain.push("A", o);
    let o = others_outputs(f, 2, 0);
    chain.push("A", o);
    (chain, mine.commitment)
}

fn assert_refused_and_untouched(f: &Fixture, r: Result<wallet::scan::ScanReport, ScanFailed>, last: u64, notes: usize) {
    assert!(matches!(r.as_ref().map_err(|e| &e.error), Err(ScanError::BadSource(_))), "{:?}", r.err());
    assert_eq!(f.store.last_scanned_height(), last, "no block past the refusal is committed");
    assert_eq!(f.store.notes().unwrap().len(), notes);
}

#[test]
fn scan_a_node_behind_but_inside_the_window_is_an_error_and_keeps_the_notes() {
    let mut f = fixture("lag-partial");
    let mut chain = Mock::default();
    for i in 1..=4u64 {
        let outs = if i == 4 { pay(&mut f.h, &f.me, 10, 0).outs() } else { vec![] };
        chain.push("A", outs);
    }
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    // The same chain, served by a node that has only reached block 2: it agrees, it is just behind.
    let mut lag = chain.truncated(2);
    let r = sync(&mut f.store, &f.key, &mut lag, &mut f.h);
    assert_refused_and_untouched(&f, r, 4, 1);
    // A real reorg below the wallet's height is still followed.
    let mut b = chain.truncated(2);
    b.push("B", vec![]);
    let rep = sync(&mut f.store, &f.key, &mut b, &mut f.h).unwrap();
    assert_eq!(rep.rolled_back_to, Some(2));
    assert!(f.store.notes().unwrap().is_empty());
    assert_eq!(f.store.last_scanned_height(), 3);
}

#[test]
fn scan_refuses_leaf_numbering_that_does_not_continue() {
    let mut f = fixture("bad-first");
    let (chain, _) = three_blocks_with_mine_in_two(&mut f);
    let mut t = Tamper::new(chain);
    t.meta = |mut m| {
        if m.height == 2 {
            m.first_index += 1;
        }
        m
    };
    let r = sync(&mut f.store, &f.key, &mut t, &mut f.h);
    assert_refused_and_untouched(&f, r, 1, 0);
}

#[test]
fn scan_refuses_leaf_numbering_that_overflows() {
    let mut f = fixture("overflow-first");
    let (chain, _) = three_blocks_with_mine_in_two(&mut f);
    let mut one = chain.truncated(1);
    sync(&mut f.store, &f.key, &mut one, &mut f.h).unwrap();
    // Resuming at block 2, the node now says block 1 starts at the top of the index space: block 2 cannot follow it,
    // and the sum must be refused rather than wrap in a release build.
    let mut t = Tamper::new(chain);
    t.meta = |mut m| {
        if m.height == 1 {
            m.first_index = u64::MAX;
        }
        m
    };
    let r = sync(&mut f.store, &f.key, &mut t, &mut f.h);
    assert!(
        matches!(r.as_ref().map_err(|e| &e.error), Err(ScanError::BadSource(e)) if e.contains("past the last leaf index")),
        "{:?}",
        r.err()
    );
    assert_eq!(f.store.last_scanned_height(), 1);
}

#[test]
fn scan_refuses_a_block_the_node_did_not_ask_for() {
    let mut f = fixture("bad-height");
    let (chain, _) = three_blocks_with_mine_in_two(&mut f);
    let mut t = Tamper::new(chain);
    t.meta = |mut m| {
        if m.height == 2 {
            m.height = 3;
        }
        m
    };
    let r = sync(&mut f.store, &f.key, &mut t, &mut f.h);
    assert_refused_and_untouched(&f, r, 1, 0);
}

#[test]
fn scan_refuses_a_short_compact_reply() {
    let mut f = fixture("short-compact");
    let (chain, _) = three_blocks_with_mine_in_two(&mut f);
    let mut t = Tamper::new(chain);
    t.drop_compact_at = Some(2);
    let r = sync(&mut f.store, &f.key, &mut t, &mut f.h);
    assert_refused_and_untouched(&f, r, 1, 0);
}

#[test]
fn scan_refuses_a_short_ciphertext_reply() {
    let mut f = fixture("short-full");
    let (chain, _) = three_blocks_with_mine_in_two(&mut f);
    let mut t = Tamper::new(chain);
    t.drop_full_at = Some(2);
    let r = sync(&mut f.store, &f.key, &mut t, &mut f.h);
    assert_refused_and_untouched(&f, r, 1, 0);
}

/// Serves `a` until block 4 is asked for, then `b` for ever.
struct SwapAt4 {
    a: Mock,
    b: Mock,
    swapped: bool,
}

impl SwapAt4 {
    fn cur(&mut self) -> &mut Mock {
        if self.swapped {
            &mut self.b
        } else {
            &mut self.a
        }
    }
}

impl ChainSource for SwapAt4 {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.cur().tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        if height >= 4 {
            self.swapped = true;
        }
        self.cur().block_meta(height)
    }
    fn compact_outputs(&mut self, h: u64) -> Result<Vec<CompactOutput>, SourceError> {
        self.cur().compact_outputs(h)
    }
    fn full_outputs(&mut self, h: u64, p: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        self.cur().full_outputs(h, p)
    }
}

#[test]
fn scan_a_chain_that_moves_above_my_payment_still_reports_it() {
    let mut f = fixture("move-above");
    let (mut a, mine) = three_blocks_with_mine_in_two(&mut f);
    a.push("A", vec![]);
    a.push("A", vec![]);
    let mut b = a.truncated(2);
    for _ in 3..=5u64 {
        b.push("B", vec![]);
    }
    let mut src = SwapAt4 { a, b, swapped: false };
    let rep = sync(&mut f.store, &f.key, &mut src, &mut f.h).unwrap();
    assert!(src.swapped, "the chain did move");
    assert_eq!(rep.rolled_back_to, Some(2));
    assert_eq!(f.store.notes().unwrap().len(), 1, "block 2 is on both branches");
    assert_eq!(rep.found.len(), 1, "the payment below the fork is still news to the user");
    assert_eq!(rep.found[0].commitment, mine);
    assert!(rep.messages().iter().any(|m| m.contains("0.001000077 AGC in block 2")), "{:?}", rep.messages());
    assert_eq!(f.store.last_scanned_height(), 5);
}

#[cfg(unix)]
#[test]
fn a_failed_save_leaves_memory_as_the_disk_has_it() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = fixture("save-fails");
    let (mut chain, _) = three_blocks_with_mine_in_two(&mut f);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    let (last, notes, hashes) = (f.store.last_scanned_height(), f.store.notes().unwrap(), f.store.scanned_heights_desc());
    let dir = f.path.parent().unwrap().to_path_buf();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(dir.join("probe"), b"").is_ok() {
        // Running with privileges that ignore the mode: the failure cannot be staged here.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
        return;
    }
    let block = f.store.apply_scanned_block(4, &[7u8; 32], &[]);
    let roll = f.store.rollback_to(0);
    // Story 21.2: the rollback on a node's word puts memory back too.
    let capped = f.store.rollback_within_cap(0);
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(block.is_err() && roll.is_err() && capped.is_err());
    assert_eq!(f.store.last_scanned_height(), last);
    assert_eq!(f.store.notes().unwrap(), notes);
    assert_eq!(f.store.scanned_heights_desc(), hashes);
}

#[test]
fn scan_a_chain_that_moves_mid_scan_drops_the_old_branch_dropped_output_and_duplicate_from_the_report() {
    let mut f = fixture("moving-grief-dup");
    let a = *f.me.address();
    let mine = pay(&mut f.h, &f.me, 4242, 0);
    let rs = rseed();
    let mut bad = seal_first(&mut f.h, &f.me, 5, rs, 0);
    bad.out[0].commitment = f.h.note(&a.pk, 100, &note_r(&rs), 0).unwrap();
    let mut src = Moving::new(mine.outs(), false);
    // Block 2 of the abandoned branch: my payment, the same payment again (a duplicate) and a payment whose output does not open.
    src.extra = [mine.outs(), bad.outs()].concat();
    src.cur = src.make(0);
    let rep = sync(&mut f.store, &f.key, &mut src, &mut f.h).unwrap();
    assert_eq!(src.swaps, 1, "the chain did move");
    assert_eq!(rep.rolled_back_to, Some(1));
    assert!(rep.found.is_empty() && rep.duplicates.is_empty(), "{rep:?}");
    assert_eq!(rep.messages().len(), 1, "only the reorg is news: {:?}", rep.messages());
    assert!(f.store.notes().unwrap().is_empty());
    assert_eq!(f.store.last_scanned_height(), 5);
}

/// Serves `chains[0]` until block `at[0]` is asked for, then `chains[1]` until block `at[1]`, and so on.
struct Stages {
    chains: Vec<Mock>,
    at: Vec<u64>,
    stage: usize,
}

impl ChainSource for Stages {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.chains[self.stage].tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        if self.stage < self.at.len() && height >= self.at[self.stage] {
            self.stage += 1;
        }
        self.chains[self.stage].block_meta(height)
    }
    fn compact_outputs(&mut self, h: u64) -> Result<Vec<CompactOutput>, SourceError> {
        self.chains[self.stage].compact_outputs(h)
    }
    fn full_outputs(&mut self, h: u64, p: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        self.chains[self.stage].full_outputs(h, p)
    }
}

#[test]
fn scan_a_chain_that_moves_twice_reports_the_deepest_fork() {
    let mut f = fixture("moves-twice");
    let mut a = Mock::default();
    for _ in 1..=5u64 {
        a.push("A", vec![]);
    }
    let mut b = a.truncated(1);
    for _ in 2..=6u64 {
        b.push("B", vec![]);
    }
    let mut c = b.truncated(3);
    for _ in 4..=7u64 {
        c.push("C", vec![]);
    }
    // First move forks at block 1; the second, later in the same sync, forks at block 3 on the new branch.
    let mut src = Stages { chains: vec![a, b, c], at: vec![3, 5], stage: 0 };
    let rep = sync(&mut f.store, &f.key, &mut src, &mut f.h).unwrap();
    assert_eq!(src.stage, 2, "the chain moved twice");
    assert_eq!(rep.rolled_back_to, Some(1), "the report names the deepest fork, not the last one");
    assert_eq!(f.store.last_scanned_height(), 7);
}

/// Story 18.2 (DR-17, R1/R2): a received payment is shown with its depth, and never as confirmed while it is shallower than the depth the wallet waits for.
#[test]
fn a_shallow_receive_is_shown_with_its_depth_never_as_confirmed() {
    let mut f = fixture("depth-shown");
    let (_a, _mine) = three_blocks_with_mine_in_two(&mut f);
    let mut src = _a;
    let rep = sync(&mut f.store, &f.key, &mut src, &mut f.h).unwrap();
    let tip = f.store.last_scanned_height();
    let shallow = rep.messages_at(Some(tip)).join("\n");
    assert!(shallow.contains("1 block deep") && shallow.contains("a reorganisation can still undo it"), "{shallow}");
    assert!(!shallow.to_lowercase().contains("confirmed"), "{shallow}");
    // R2 / negative control: at the depth the wallet waits for, the depth and whose word it is.
    let deep = wallet::words::receive_depth(2, 2 + wallet::words::RECEIVE_DEPTH);
    assert!(deep.contains(&format!("{} blocks deep", wallet::words::RECEIVE_DEPTH)) && deep.contains("your node's word") && !deep.contains("reorganisation"), "{deep}");
}

// ---- Story 21.1: the served epoch is the height's ---------------------------------------------------------------------------------------------------------------

/// Empty blocks on `net`, each served with the epoch `height / len` gives (the lengths are written out here, not read from the code under test), except block
/// `wrong.0`, whose served epoch is off by `wrong.1`.
struct Empty {
    net: Network,
    len: u64,
    tip: u64,
    wrong: Option<(u64, i32)>,
}

impl Empty {
    fn hash(height: u64) -> Field {
        block_hash(&[0u8; 32], "empty", height)
    }
}

impl ChainSource for Empty {
    fn network(&self) -> Network {
        self.net
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        Ok(Tip { height: self.tip, hash: Empty::hash(self.tip) })
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        let mut epoch = u32::try_from(height / self.len).unwrap();
        if let Some((_, off)) = self.wrong.filter(|(at, _)| *at == height) {
            epoch = epoch.checked_add_signed(off).unwrap();
        }
        Ok(BlockMeta { height, hash: Empty::hash(height), prev_hash: Empty::hash(height - 1), epoch, first_index: 0, output_count: 0 })
    }
    fn compact_outputs(&mut self, _: u64) -> Result<Vec<CompactOutput>, SourceError> {
        Ok(vec![])
    }
    fn full_outputs(&mut self, _: u64, _: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Ok(vec![])
    }
}

/// ⭐ **I/O rows E1, E2, E3:** on each network's epoch length, the last block of an epoch and the first of the next are accepted with the epoch their height gives,
/// and either one served one epoch off is a fault of the source that names the height and both epochs; the faulty block is not committed. The scan starts two
/// blocks under the boundary (a store with no recorded hash is trusted to stand there), so MainNet's 43,200 costs two blocks.
#[test]
fn the_last_and_first_block_of_an_epoch_are_accepted_on_each_network_and_one_epoch_off_is_refused() {
    for (net, len) in [(Network::MainNet, 43_200u64), (Network::TestNet, 1_440), (Network::LocalNet, 10)] {
        let at_boundary = |name: &str, wrong: Option<(u64, i32)>| {
            let mut f = fixture(name);
            f.store.set_last_scanned_height(len - 2).unwrap();
            let mut src = Empty { net, len, tip: len, wrong };
            let r = sync(&mut f.store, &f.key, &mut src, &mut f.h);
            (r, f.store.last_scanned_height())
        };
        let (r, last) = at_boundary("epoch-honest", None);
        assert_eq!((r.unwrap().blocks_scanned, last), (2, len), "{net:?}: blocks {} and {len}", len - 1);
        for (at, off, served, want) in [(len - 1, 1, 1u32, 0u32), (len, -1, 0, 1), (len, 1, 2, 1)] {
            let (r, last) = at_boundary("epoch-off", Some((at, off)));
            let says = format!("block {at} was served with epoch {served}, but on {net:?} a block at height {at} is in epoch {want}");
            assert!(matches!(r.as_ref().map_err(|e| &e.error), Err(ScanError::BadSource(m)) if m.contains(&says)), "{net:?} block {at} off by {off}: {:?}", r.err());
            assert_eq!(last, at - 1, "{net:?}: the faulty block is not committed");
        }
    }
}

/// A source that says nothing but its first leaf.
struct FirstLeaf(Option<Field>);

impl ChainSource for FirstLeaf {
    fn genesis_leaf(&self) -> Option<Field> {
        self.0
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        Err(SourceError("not asked".into()))
    }
    fn block_meta(&mut self, _: u64) -> Result<BlockMeta, SourceError> {
        Err(SourceError("not asked".into()))
    }
    fn compact_outputs(&mut self, _: u64) -> Result<Vec<CompactOutput>, SourceError> {
        Err(SourceError("not asked".into()))
    }
    fn full_outputs(&mut self, _: u64, _: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        Err(SourceError("not asked".into()))
    }
}

/// A source that does not name its network is held to the one whose compiled-in first leaf it serves, and to MainNet otherwise: the expected values are written
/// out, not read from the method under test.
#[test]
fn a_source_that_names_no_network_is_held_to_its_first_leafs_or_to_mainnet() {
    let leaf = |n| Some(agc_constants::agc_network_leaf(n));
    for (served, want) in [
        (leaf(Network::MainNet), Network::MainNet),
        (leaf(Network::TestNet), Network::TestNet),
        (leaf(Network::LocalNet), Network::LocalNet),
        (Some([7u8; 32]), Network::MainNet),
        (None, Network::MainNet),
    ] {
        assert_eq!(FirstLeaf(served).network(), want, "{served:?}");
    }
}

// ---- Story 21.9 (D-835): a payment's inclusion is a fact of the chain the wallet scanned ------------------------------------------------------------------

/// A chain that serves what a wallet keeps its tree from (every leaf, and the root at its tip) and the nullifiers each block lists, as the gRPC source
/// does. `wrong_root`: its note root is not the root of its leaves. `no_leaves_at`: it stops serving there (a scan cut short, above no checked root).
#[derive(Clone, Default)]
struct Treed {
    chain: Mock,
    listed: std::collections::BTreeMap<u64, Vec<Field>>,
    wrong_root: bool,
    no_leaves_at: Option<u64>,
}

impl Treed {
    fn leaves(&self, height: u64) -> Vec<Field> {
        self.chain.blocks[height as usize - 1].outputs.iter().map(|o| o.commitment).collect()
    }

}

impl ChainSource for Treed {
    fn network(&self) -> Network {
        NET
    }
    fn tip(&mut self) -> Result<Tip, SourceError> {
        self.chain.tip()
    }
    fn block_meta(&mut self, height: u64) -> Result<BlockMeta, SourceError> {
        self.chain.block_meta(height)
    }
    fn compact_outputs(&mut self, height: u64) -> Result<Vec<CompactOutput>, SourceError> {
        self.chain.compact_outputs(height)
    }
    fn full_outputs(&mut self, height: u64, positions: &[u32]) -> Result<Vec<FullOutput>, SourceError> {
        self.chain.full_outputs(height, positions)
    }
    fn block_nullifiers(&mut self, height: u64) -> Result<Vec<Field>, SourceError> {
        Ok(self.listed.get(&height).cloned().unwrap_or_default())
    }
    fn serves_tree(&self) -> bool {
        true
    }
    fn block_leaves(&mut self, height: u64) -> Result<Option<Vec<Field>>, SourceError> {
        if self.no_leaves_at == Some(height) {
            return Err(SourceError("connection lost".into()));
        }
        Ok(Some(self.leaves(height)))
    }
    fn tip_note_root(&mut self) -> Result<Option<Field>, SourceError> {
        if self.wrong_root {
            return Ok(Some([0x1F; 32]));
        }
        let mut h = Hasher::new().unwrap();
        let mut tree = wallet::tree::NoteTree::new();
        let mut first = 0;
        for height in 1..=self.chain.blocks.len() as u64 {
            let leaves = self.leaves(height);
            tree.apply_block(&mut h, height, first, &leaves, &[]).unwrap();
            first += leaves.len() as u64;
        }
        Ok(Some(tree.root(&mut h).unwrap()))
    }
    fn served_by(&self) -> String {
        "mock:1".into()
    }
}

/// A leaf that is nobody's output: a small field element.
fn leaf(n: u8) -> Field {
    let mut f = [0u8; 32];
    f[30] = 0x21;
    f[31] = n;
    f
}

/// A one-input payment (751 B) as the scan reads it: its nullifier (bytes 32..64) and its two outputs (64..128).
fn payment_wire(nullifier: Field, a: Field, b: Field) -> Vec<u8> {
    let mut wire = vec![0x11u8; wallet::send::wire_size()];
    wire[32..64].copy_from_slice(&nullifier);
    wire[64..96].copy_from_slice(&a);
    wire[96..128].copy_from_slice(&b);
    wire
}

/// Puts a payment file in `dir` (a directory beside the wallet).
fn keep_in(dir: &std::path::Path, wire: &[u8]) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let file = wallet::route::outbox_file(dir, wire);
    std::fs::write(&file, wire).unwrap();
    file
}

fn record_of(store: &Store, wire: &[u8]) -> Option<PaymentRecord> {
    store.payment_record(&PaymentKey::of(wire).unwrap())
}

/// A node that says what it is told to about the one payment it is asked of.
struct Says(Inclusion);
impl Transport for Says {
    fn submit(&self, _: &[u8]) -> Result<(), TransportError> {
        unreachable!("nothing is submitted")
    }
    fn is_included(&self, _: &[u8]) -> Result<bool, TransportError> {
        Ok(self.0 == Inclusion::Included)
    }
}

/// ⭐ **Rows M2 and M5, DW-269.** The scan reads the block that holds the payment's two outputs and records it, with the block's save: the height, the first
/// of the two leaves, the block's hash and the node that served it. A reorganisation below that block undoes the record and the spend mark with it, and the
/// scan says so; a later block that holds the payment records it again; a `rescan` and a refused note root take it back too; and a scan cut short leaves a
/// record that is not counted.
#[test]
fn story_21_9_a_rollback_below_the_match_undoes_the_inclusion() {
    let mut f = fixture("219-rollback");
    let sk = *f.me.spend_key();
    let coin = pay(&mut f.h, &f.me, 5, 0);
    let nullifier = nullifier_of(&mut f.h, &sk, &coin);
    let wire = payment_wire(nullifier, leaf(1), leaf(2));
    let file = keep_in(&wallet::route::outbox_dir(&f.path), &wire);
    // The coin's payment is leaves 0 and 1 of block 2, so the payment's own two outputs are leaves 4 and 5 of this block.
    let holding = || vec![bare(leaf(7)), bare(leaf(8)), bare(leaf(1)), bare(leaf(2))];

    let mut a = Treed::default();
    a.chain.push("a", vec![]);
    a.chain.push("a", coin.outs());
    a.chain.push("a", vec![]);
    let before_it = a.clone();
    a.chain.push("a", holding());
    a.chain.pad_to(6);
    a.listed.insert(4, vec![nullifier]);

    let report = sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    assert!(report.undone.is_empty());
    let record = record_of(&f.store, &wire).expect("recorded during the scan");
    assert_eq!(
        record,
        PaymentRecord { fact: Fact::Included { first_leaf: 4 }, height: 4, block_hash: a.chain.blocks[3].hash, served_by: "mock:1".into(), checked: true }
    );
    assert_eq!(f.store.spend_mark(&nullifier), Some(SpendMark::At(4)));
    assert!(f.store.unspent_notes(&mut f.h, &sk).unwrap().is_empty());
    // Two blocks past it is not deep enough, whatever a node says.
    assert_eq!(confirm(&file, &Says(Inclusion::Included), &mut f.store).unwrap(), Confirmation::NotYet);
    // It is on disk.
    drop(f.store);
    f.store = Store::open(&f.path, "pw").unwrap();
    assert_eq!(record_of(&f.store, &wire), Some(record.clone()));

    // A longer branch that parts below block 4 and does not hold the payment.
    let mut b = before_it.clone();
    b.chain.push("b", vec![bare(leaf(9))]);
    b.chain.pad_to(7);
    let report = sync(&mut f.store, &f.key, &mut b, &mut f.h).unwrap();
    assert_eq!(report.rolled_back_to, Some(3));
    assert_eq!(record_of(&f.store, &wire), None, "the record is undone");
    assert_eq!(f.store.spend_mark(&nullifier), None, "and the spend with it");
    assert_eq!(f.store.unspent_notes(&mut f.h, &sk).unwrap().len(), 1);
    assert_eq!(report.undone, vec![Undone { path: Some(file.clone()), was: record, now: None }]);
    let said = report.messages().join("\n");
    assert!(said.contains("was recorded as included in block 4") && said.contains("That record is undone") && said.contains("do not pay again") && said.contains("agc-wallet submit"), "{said}");
    let held = confirm(&file, &Says(Inclusion::Included), &mut f.store).unwrap();
    assert!(matches!(&held, Confirmation::Held(why) if why.contains("own scan has no record of it")), "{held:?}");
    assert!(file.is_file());

    // Another branch holds it in block 5: recorded there, and nothing to take back. Then another moves it to block 6, which is said.
    let at = |height: u64, label: &str| {
        let mut c = before_it.clone();
        while (c.chain.blocks.len() as u64) < height - 1 {
            c.chain.push(label, vec![]);
        }
        c.chain.push(label, holding());
        c.listed.insert(height, vec![nullifier]);
        while c.chain.blocks.len() < 10 {
            c.chain.push(label, vec![]);
        }
        c
    };
    let mut c = at(5, "c");
    let report = sync(&mut f.store, &f.key, &mut c, &mut f.h).unwrap();
    assert!(report.undone.is_empty());
    assert_eq!(record_of(&f.store, &wire).map(|r| (r.height, r.checked)), Some((5, true)));
    assert_eq!(f.store.spend_mark(&nullifier), Some(SpendMark::At(5)));
    let mut d = at(6, "d");
    d.chain.push("d", vec![]);
    let report = sync(&mut f.store, &f.key, &mut d, &mut f.h).unwrap();
    assert_eq!(report.undone.iter().map(|u| (u.was.height, u.now.as_ref().map(|n| n.height))).collect::<Vec<_>>(), vec![(5, Some(6))]);
    assert!(report.messages().join("\n").contains("is now recorded as included in block 6"));

    // The user's own rollback.
    f.store.rescan(6).unwrap();
    assert_eq!(record_of(&f.store, &wire), None);
    assert_eq!(f.store.spend_mark(&nullifier), None);

    // A scan cut short after the block: recorded, not checked, not counted.
    f.store.rescan(0).unwrap();
    let mut cut = a.clone();
    cut.no_leaves_at = Some(5);
    sync(&mut f.store, &f.key, &mut cut, &mut f.h).unwrap_err();
    assert_eq!(record_of(&f.store, &wire).map(|r| (r.height, r.checked)), Some((4, false)));
    let settled = wallet::submit::settle_one(&file, &Says(Inclusion::NotYet), &mut f.store).unwrap();
    assert!(settled.scan.is_none() && settled.confirmation == Confirmation::NotYet, "an unchecked record decides nothing");
    assert!(wallet::words::settled(&settled).contains("above the last block whose note root a scan checked"));

    // A node whose note root is not the root of what it served: the blocks go, and the record with them.
    f.store.rescan(0).unwrap();
    let mut lying = a.clone();
    lying.wrong_root = true;
    let e = sync(&mut f.store, &f.key, &mut lying, &mut f.h).unwrap_err();
    assert!(matches!(e.error, ScanError::TreeMismatch { .. }), "{:?}", e.error);
    assert_eq!(record_of(&f.store, &wire), None);

    // A block that holds the outputs spends the coin, even where the node left the nullifier out of its list: the coin of an included payment is never
    // offered again.
    let mut silent = a.clone();
    silent.listed.clear();
    sync(&mut f.store, &f.key, &mut silent, &mut f.h).unwrap();
    assert_eq!(record_of(&f.store, &wire).map(|r| r.height), Some(4));
    assert_eq!(f.store.spend_mark(&nullifier), Some(SpendMark::At(4)));
}

/// ⭐ **Rows M2, M3 and M4; DW-1119.** The two outputs count when they are adjacent leaves of one block, in either order, and not otherwise. And a REAL two-input
/// (1,593 B, a first payment) payment that leaves no change: its change output is sealed to a throwaway key, so the payer's own scan finds NO note and no dust in it, and it is still a
/// leaf, so the payment is matched by its two leaves.
#[test]
fn story_21_9_the_two_outputs_in_either_order_and_the_zero_change_of_a_two_input_payment() {
    // The order, and the ways of not being side by side.
    let mut f = fixture("219-order");
    let outbox = wallet::route::outbox_dir(&f.path);
    let straight = payment_wire([1; 32], leaf(1), leaf(2));
    let swapped = payment_wire([2; 32], leaf(3), leaf(4));
    let apart = payment_wire([3; 32], leaf(5), leaf(6));
    let split = payment_wire([4; 32], leaf(10), leaf(11));
    for wire in [&straight, &swapped, &apart, &split] {
        keep_in(&outbox, wire);
    }
    let mut chain = Treed::default();
    chain.chain.push("a", vec![bare(leaf(1)), bare(leaf(2)), bare(leaf(4)), bare(leaf(3)), bare(leaf(5)), bare(leaf(20)), bare(leaf(6)), bare(leaf(10))]);
    chain.chain.push("a", vec![bare(leaf(11))]);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    let got = |wire: &[u8]| record_of(&f.store, wire).map(|r| (r.fact, r.height));
    assert_eq!(got(&straight), Some((Fact::Included { first_leaf: 0 }, 1)));
    assert_eq!(got(&swapped), Some((Fact::Included { first_leaf: 2 }, 1)), "either order (D-836)");
    assert_eq!(got(&apart), None, "not adjacent: no record of any kind");
    assert_eq!(got(&split), None, "in two blocks: no record of any kind");

    // The real two-input payment with no change.
    let mut f = fixture("219-zero-change");
    let me = *f.me.address();
    let epoch = 2; // block 25 on LocalNet
    let notes: Vec<Note> = [300_000_000_000u64, 400_000_000_000]
        .iter()
        .enumerate()
        .map(|(i, amount)| Note { leaf_index: Some(i as u64), ..Note::new(&mut f.h, me.pk, *amount, leaf(40 + i as u8), i as u32).unwrap() })
        .collect();
    let mut tree = wallet::tree::NoteTree::new();
    tree.apply_block(&mut f.h, 1, 0, &[notes[0].commitment, notes[1].commitment], &[0, 1]).unwrap();
    let paths: Vec<Membership> = (0..2u64)
        .map(|i| {
            let (root, path) = tree.path(&mut f.h, i).unwrap();
            Membership { root, index: i, path }
        })
        .collect();
    let commitments = [notes[0].commitment, notes[1].commitment];
    let look = |n: &Note| commitments.iter().position(|c| *c == n.commitment).map(|i| paths[i].clone());
    // The payer holds no pair with the recipient, so this is a FIRST payment: 1,593 B, with the 800 B handshake trailer, and its fee is the floor of that length.
    let fee = fee_for_size(two_input_len(true));
    let first_try = select_pair_excluding(&notes, epoch, 500_000_000_000, fee, &[]).unwrap();
    let exact = 700_000_000_000 - first_try.owed_a - first_try.owed_b - fee;
    let selection = select_pair_excluding(&notes, epoch, exact, fee, &[]).unwrap();
    let to = f.others[0].pair_address().clone();
    let request = PaymentRequest { recipient: to, amount: exact, city: 1, epoch };
    let mut payer = Payer::new();
    let built = spend_two(&mut f.h, &f.me, &mut payer, &notes, &selection, &look, &request, &common::prover2(), 0).expect("a real two-input payment");
    assert_eq!(built.change_note.amount, 0, "the fixture leaves no change");
    let wire = built.wire.clone();
    assert_eq!(wire.len(), wallet::plonk::pay::WIRE_LEN_TWO_FIRST);
    let trailer = built.statement.trailer.expect("a first payment carries its handshake");
    let recipient = sealed(built.statement.out0.clone(), Some(&trailer));
    let change = sealed(built.statement.out1.clone(), None);
    keep_in(&wallet::route::outbox_dir(&f.path), &wire);
    let mut chain = Treed::default();
    chain.chain.pad_to(24);
    chain.chain.push("a", vec![recipient.clone(), change.clone()]);
    chain.listed.insert(25, built.nullifiers.to_vec());
    let report = sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert!(report.found.is_empty() && f.store.notes().unwrap().is_empty(), "the payer finds no note in its zero change: {:?}", report.found);
    assert_eq!(f.store.dust_summary(), (0, 0), "and no zero-value dust: the change went to a key nobody holds");
    assert_eq!(record_of(&f.store, &wire).map(|r| (r.fact, r.height)), Some((Fact::Included { first_leaf: 0 }, 25)), "still a leaf: matched by its two leaves");
    // The control: these outputs do open for the key they were sealed to.
    let mut payee = fixture("219-zero-change-payee");
    payee.me = f.others.remove(0);
    let payee_key = ScanKey::from_keys(&payee.me).unwrap();
    sync(&mut payee.store, &payee_key, &mut chain, &mut payee.h).unwrap();
    assert_eq!(payee.store.notes().unwrap().iter().map(|n| n.amount).collect::<Vec<_>>(), vec![exact]);
    assert_eq!(record_of(&payee.store, &wire), None, "a wallet that keeps no file of the payment records nothing");
    // And the two-input payment's outputs in the other order: the trailer rides on whichever output is first.
    let mut other = fixture("219-zero-change-swapped");
    keep_in(&wallet::route::outbox_dir(&other.path), &wire);
    let mut turned = Treed::default();
    turned.chain.pad_to(24);
    turned.chain.push("a", vec![SealedOutput { trailer: recipient.trailer.clone(), ..change }, SealedOutput { trailer: None, ..recipient }]);
    sync(&mut other.store, &other.key, &mut turned, &mut other.h).unwrap();
    assert_eq!(record_of(&other.store, &wire).map(|r| (r.fact, r.height)), Some((Fact::Included { first_leaf: 0 }, 25)));
}

/// ⭐ **Rows M3, M6, M7 and M9.** "Superseded" is a block that lists a nullifier of the payment and holds NEITHER output: for a payment kept in any of the
/// four places, and for either nullifier of a two-input payment (DW-951). A block that holds one output, or both apart, records nothing; one that holds both
/// side by side is "included". A block read before the payment's file was there records nothing, which is not "not included": the wallet says so and
/// reading it again finds it. A payment file that cannot be read stops the scan before a block is read.
#[test]
fn story_21_9_superseded_is_the_nullifier_seen_without_the_outputs() {
    let mut f = fixture("219-superseded");
    let outbox = wallet::route::outbox_dir(&f.path);
    let places = [outbox.clone(), outbox.join("refused"), outbox.join("abandoned"), wallet::route::archive_dir(&f.path)];
    let kept: Vec<Vec<u8>> = (0..4u8).map(|i| payment_wire([0x40 + i; 32], leaf(50 + 2 * i), leaf(51 + 2 * i))).collect();
    for (dir, wire) in places.iter().zip(&kept) {
        keep_in(dir, wire);
    }
    let apart = payment_wire([0x50; 32], leaf(1), leaf(2));
    let half = payment_wire([0x51; 32], leaf(3), leaf(4));
    let mined = payment_wire([0x52; 32], leaf(5), leaf(6));
    let unseen = payment_wire([0x53; 32], leaf(12), leaf(13));
    // A two-input payment (793 B) whose SECOND coin alone is listed.
    let mut two = vec![0x11u8; WIRE_LEN_TWO];
    for (at, v) in [(32usize, [0x60u8; 32]), (64, [0x61; 32]), (96, leaf(14)), (128, leaf(15))] {
        two[at..at + 32].copy_from_slice(&v);
    }
    for wire in [&apart, &half, &mined, &unseen, &two] {
        keep_in(&outbox, wire);
    }
    // Written after the scan has passed its block.
    let late = payment_wire([0x54; 32], leaf(16), leaf(17));

    let mut chain = Treed::default();
    chain.chain.push("a", vec![]);
    chain.chain.push("a", vec![bare(leaf(1)), bare(leaf(30)), bare(leaf(2)), bare(leaf(3)), bare(leaf(5)), bare(leaf(6))]);
    let mut listed: Vec<Field> = (0..4u8).map(|i| [0x40 + i; 32]).collect();
    listed.extend([[0x50; 32], [0x51; 32], [0x52; 32], [0x54; 32], [0x61; 32]]);
    chain.listed.insert(2, listed);
    chain.chain.pad_to(3);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    let got = |store: &Store, wire: &[u8]| record_of(store, wire).map(|r| (r.fact, r.height, r.checked));
    for (wire, place) in kept.iter().zip(&places) {
        assert_eq!(got(&f.store, wire), Some((Fact::Superseded, 2, true)), "a payment kept in {}", place.display());
    }
    assert_eq!(got(&f.store, &apart), None, "both outputs, not side by side");
    assert_eq!(got(&f.store, &half), None, "one output");
    assert_eq!(got(&f.store, &mined), Some((Fact::Included { first_leaf: 4 }, 2, true)), "its nullifier listed WITH its outputs is no loss");
    assert_eq!(got(&f.store, &unseen), None, "nothing of it in any block");
    assert_eq!(got(&f.store, &two), Some((Fact::Superseded, 2, true)), "the second nullifier of a two-input payment (DW-951)");

    // M9: the block was read before this payment's file was beside the wallet.
    let late_file = keep_in(&outbox, &late);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(got(&f.store, &late), None);
    let said = wallet::submit::settle_one(&late_file, &Says(Inclusion::NotYet), &mut f.store).unwrap();
    let line = wallet::words::settled(&said);
    assert!(line.contains("has no record of it either") || line.contains("No record does not mean it was not included: do not pay again on it."), "{line}");
    f.store.rescan(2).unwrap();
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(got(&f.store, &late), Some((Fact::Superseded, 2, true)), "reading the block again finds it");

    // Deep enough by the wallet's own tip, the superseded payment is archived, and never called paid.
    let file = wallet::route::outbox_file(&outbox, &two);
    f.store.set_last_scanned_height(2 + 1_440).unwrap();
    f.store.mark_tree_verified().unwrap();
    let out = wallet::submit::settle_one(&file, &Says(Inclusion::NotYet), &mut f.store).unwrap();
    assert_eq!(out.confirmation, Confirmation::Superseded);
    assert!(!file.exists() && out.archived_at.is_some_and(|a| std::fs::read(a).unwrap() == two));

    // A payment file the scan cannot read: nothing is scanned.
    let mut g = fixture("219-unreadable");
    let g_locked = keep_in(&wallet::route::outbox_dir(&g.path), &payment_wire([0x71; 32], leaf(18), leaf(19)));
    std::fs::set_permissions(&g_locked, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
    let e = sync(&mut g.store, &g.key, &mut chain, &mut g.h).unwrap_err();
    assert!(matches!(e.error, ScanError::PaymentFiles(_)) && g.store.last_scanned_height() == 0, "{:?}", e.error);
}

// ---- Story 21.10 (D-835): the anchor of a payment, as the scan keeps it, and what the release rule reads of it ----------------------------

/// A payment this wallet "built here": its record (which takes the anchor from the store's own tree as it stands) and its file in `dir`.
fn built_here(f: &mut Fixture, dir: &std::path::Path, nullifier: Field, a: Field, b: Field) -> (Vec<u8>, PathBuf) {
    let wire = payment_wire(nullifier, a, b);
    let paid = wallet::send::Paid { recipient: *f.me.address(), amount: 1, rseed: [1; 32], stamp: 0 };
    let record = wallet::store::SentRecord {
        paid,
        commitment: a,
        change_commitment: b,
        payment: wallet::route::payment_name(&wire),
        network: NET,
        anchor_height: None,
        anchor_leaves: None,
    };
    f.store.record_sent(&[record]).unwrap();
    let file = keep_in(dir, &wire);
    (wire, file)
}

fn anchor_of(store: &Store, wire: &[u8]) -> wallet::store::Anchor {
    store.anchor_of(&wallet::route::payment_name(wire)).expect("an anchor")
}

fn pad_with(chain: &mut Treed, label: &str, to: u64) {
    while (chain.chain.blocks.len() as u64) < to {
        chain.chain.push(label, vec![]);
    }
}

/// ⭐ **Row R4, DW-1503.** Blocks that add no leaf leave the payment's root current at the node's tip, however many pass: the window has not started. It
/// starts at the first block that adds one, and the payment is let go `RELEASE_WAIT` blocks after THAT block, not after the one it was built at.
#[test]
fn story_21_10_blocks_with_no_new_leaf_after_the_anchor_do_not_start_the_window() {
    use wallet::route::{hold_of, release_due, Hold};
    let window = wallet::route::RELEASE_WAIT;
    let mut f = fixture("2110-no-leaf");
    let sk = *f.me.spend_key();
    let coin = pay(&mut f.h, &f.me, 5, 0);
    let nullifier = nullifier_of(&mut f.h, &sk, &coin);
    let outbox = wallet::route::outbox_dir(&f.path);
    let mut chain = Treed::default();
    chain.chain.push("a", coin.outs());
    pad_with(&mut chain, "a", 3);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    let (wire, file) = built_here(&mut f, &outbox.join("refused"), nullifier, leaf(1), leaf(2));
    assert_eq!(anchor_of(&f.store, &wire), wallet::store::Anchor { height: 3, leaves: 2, moved_at: None, orphaned: false });

    // 300 empty blocks: well past `3 + window`.
    pad_with(&mut chain, "a", 303);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert!(f.store.last_scanned_height() > 3 + window);
    assert_eq!(anchor_of(&f.store, &wire).moved_at, None);
    assert_eq!(hold_of(&f.store, &wire), Hold::RootCurrent);
    assert!(release_due(&f.store, &outbox).unwrap().released.is_empty());
    assert!(file.is_file() && wallet::route::pending_nullifiers(&outbox, None).unwrap() == vec![nullifier]);
    assert!(wallet::words::held(&file, Hold::RootCurrent).contains("root is still current"));

    // One block with a leaf: the window starts there.
    chain.chain.push("a", vec![bare(leaf(60))]);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(anchor_of(&f.store, &wire).moved_at, Some(304));
    assert_eq!(hold_of(&f.store, &wire), Hold::Waiting { blocks: window });
    // It is on disk, with the block.
    drop(f.store);
    f.store = Store::open(&f.path, "pw").unwrap();
    assert_eq!(anchor_of(&f.store, &wire).moved_at, Some(304));
    pad_with(&mut chain, "a", 304 + window - 1);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(hold_of(&f.store, &wire), Hold::Waiting { blocks: 1 });
    assert!(release_due(&f.store, &outbox).unwrap().released.is_empty() && file.is_file());
    // A scan cut short past the window has checked nothing there: still held.
    let mut cut = chain.clone();
    pad_with(&mut cut, "a", 304 + window + 5);
    cut.no_leaves_at = Some(304 + window + 5);
    sync(&mut f.store, &f.key, &mut cut, &mut f.h).unwrap_err();
    assert!(f.store.last_scanned_height() >= 304 + window);
    assert_eq!(hold_of(&f.store, &wire), Hold::Waiting { blocks: 1 }, "the tip that counts is the checked one");
    cut.no_leaves_at = None;
    sync(&mut f.store, &f.key, &mut cut, &mut f.h).unwrap();
    assert_eq!(hold_of(&f.store, &wire), Hold::Due);
    assert_eq!(release_due(&f.store, &outbox).unwrap().released.len(), 1);
    assert!(!file.exists() && wallet::route::pending_nullifiers(&outbox, None).unwrap().is_empty());
}

/// ⭐ **Rows R7 and R8.** A rollback that keeps the block the payment was built at keeps its anchor: `moved_at` above the fork is cleared and found again by
/// the scan. A rollback BELOW that block orphans the anchor for good: the payment is held however far the chain then goes, and only `abandon` lets it go.
#[test]
fn story_21_10_a_rollback_below_the_anchor_holds_the_note() {
    use wallet::route::{hold_of, release_due, Hold};
    let window = wallet::route::RELEASE_WAIT;
    let mut f = fixture("2110-orphan");
    let sk = *f.me.spend_key();
    let coin = pay(&mut f.h, &f.me, 5, 0);
    let nullifier = nullifier_of(&mut f.h, &sk, &coin);
    let outbox = wallet::route::outbox_dir(&f.path);
    let mut base = Treed::default();
    base.chain.push("a", coin.outs());
    pad_with(&mut base, "a", 5);
    sync(&mut f.store, &f.key, &mut base, &mut f.h).unwrap();
    let (wire, file) = built_here(&mut f, &outbox.join("refused"), nullifier, leaf(1), leaf(2));

    let mut a = base.clone();
    a.chain.push("a", vec![bare(leaf(60))]);
    sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    assert_eq!(anchor_of(&f.store, &wire).moved_at, Some(6));
    // Another branch from block 5, the anchor's own: its first leaf comes at block 7.
    let mut c = base.clone();
    c.chain.push("c", vec![]);
    c.chain.push("c", vec![bare(leaf(61))]);
    pad_with(&mut c, "c", 8);
    let report = sync(&mut f.store, &f.key, &mut c, &mut f.h).unwrap();
    assert_eq!(report.rolled_back_to, Some(5));
    assert_eq!(anchor_of(&f.store, &wire), wallet::store::Anchor { height: 5, leaves: 2, moved_at: Some(7), orphaned: false });
    // A rollback below `moved_at` clears it, and the scan finds it again.
    f.store.rescan(7).unwrap();
    assert_eq!((anchor_of(&f.store, &wire).moved_at, anchor_of(&f.store, &wire).orphaned), (None, false));
    assert_eq!(hold_of(&f.store, &wire), Hold::RootCurrent);
    sync(&mut f.store, &f.key, &mut c, &mut f.h).unwrap();
    assert_eq!(anchor_of(&f.store, &wire).moved_at, Some(7));

    // A branch that parts BELOW the anchor, and runs far past any window with leaves in it.
    let mut d = Treed { chain: base.chain.truncated(4), ..Treed::default() };
    pad_with(&mut d, "d", 8);
    d.chain.push("d", vec![bare(leaf(62))]);
    pad_with(&mut d, "d", 9 + window + 50);
    let report = sync(&mut f.store, &f.key, &mut d, &mut f.h).unwrap();
    assert_eq!(report.rolled_back_to, Some(4));
    assert_eq!(anchor_of(&f.store, &wire), wallet::store::Anchor { height: 5, leaves: 2, moved_at: None, orphaned: true });
    assert_eq!(hold_of(&f.store, &wire), Hold::Orphaned);
    assert!(release_due(&f.store, &outbox).unwrap().released.is_empty());
    assert!(file.is_file() && wallet::route::pending_nullifiers(&outbox, None).unwrap() == vec![nullifier]);
    let words = wallet::words::held(&file, Hold::Orphaned);
    assert!(words.contains("rolled back below the block it built the payment at") && words.contains("agc-wallet abandon"), "{words}");
    // The user's way out.
    wallet::route::abandon(&file, &outbox).unwrap();
    assert!(wallet::route::pending_nullifiers(&outbox, None).unwrap().is_empty());
}

/// ⭐ **Rows R1 and R11, criterion 3.** The watch runs for a refused or let-go payment for ever: a reorganisation that brings one into a block, after it was let
/// go, records it as mined, marks its coin spent again, and says so, once.
#[test]
fn story_21_10_a_payment_mined_after_a_reorganisation_is_recorded_and_said() {
    use wallet::route::{hold_of, release_due, Hold};
    let window = wallet::route::RELEASE_WAIT;
    let mut f = fixture("2110-late");
    let sk = *f.me.spend_key();
    let (coin_a, coin_b) = (pay(&mut f.h, &f.me, 5, 0), pay(&mut f.h, &f.me, 6, 0));
    let nf_a = nullifier_of(&mut f.h, &sk, &coin_a);
    let nf_b = nullifier_of(&mut f.h, &sk, &coin_b);
    let outbox = wallet::route::outbox_dir(&f.path);
    let mut base = Treed::default();
    base.chain.push("a", [coin_a.outs(), coin_b.outs()].concat());
    pad_with(&mut base, "a", 3);
    sync(&mut f.store, &f.key, &mut base, &mut f.h).unwrap();
    let (wire_a, file_a) = built_here(&mut f, &outbox.join("refused"), nf_a, leaf(1), leaf(2));
    // The second payment's file is beside the wallet with no record: it is never released, and stays refused.
    let wire_b = payment_wire(nf_b, leaf(3), leaf(4));
    let file_b = keep_in(&outbox.join("refused"), &wire_b);

    let mut a = base.clone();
    a.chain.push("a", vec![bare(leaf(60))]);
    pad_with(&mut a, "a", 4 + window);
    sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    let released = release_due(&f.store, &outbox).unwrap().released;
    assert_eq!(released.iter().map(|r| r.was.clone()).collect::<Vec<_>>(), vec![file_a]);
    let let_go = released[0].kept.clone();
    assert_eq!(f.store.unspent_notes(&mut f.h, &sk).unwrap().len(), 2);

    // A heavier branch from the block both were built at, which holds both.
    let mut b = base.clone();
    b.chain.push("b", vec![bare(leaf(1)), bare(leaf(2)), bare(leaf(3)), bare(leaf(4))]);
    b.listed.insert(4, vec![nf_a, nf_b]);
    pad_with(&mut b, "b", 10 + window);
    // W5: a scan cut short above no checked root has the record and does not count it: nothing is "mined", nothing is let go, and `send` stays stopped.
    let mut cut = b.clone();
    cut.no_leaves_at = Some(6);
    let stopped = sync(&mut f.store, &f.key, &mut cut, &mut f.h).unwrap_err();
    assert!(stopped.partial.mined_set_aside.is_empty());
    assert_eq!(record_of(&f.store, &wire_b).map(|r| (r.height, r.checked)), Some((4, false)));
    assert_eq!(hold_of(&f.store, &wire_b), Hold::MinedUnchecked { height: 4 });
    assert!(release_due(&f.store, &outbox).unwrap().released.is_empty() && file_b.is_file());
    assert!(matches!(wallet::route::refused_stop(&f.store, &outbox).unwrap(), Some(wallet::route::SendStop::RefusedHeld { hold: Hold::MinedUnchecked { height: 4 }, .. })));
    let unchecked = wallet::words::held(&file_b, hold_of(&f.store, &wire_b));
    assert!(unchecked.contains("not yet checked") && !unchecked.contains("do not pay that again") && !unchecked.contains("It paid its recipient"), "{unchecked}");
    let report = sync(&mut f.store, &f.key, &mut b, &mut f.h).unwrap();
    assert_eq!(record_of(&f.store, &wire_a).map(|r| (r.fact, r.height, r.checked)), Some((Fact::Included { first_leaf: 4 }, 4, true)));
    assert_eq!(record_of(&f.store, &wire_b).map(|r| r.height), Some(4));
    assert_eq!(f.store.spend_mark(&nf_a), Some(SpendMark::At(4)));
    assert_eq!(f.store.spend_mark(&nf_b), Some(SpendMark::At(4)));
    let mut mined = report.mined_set_aside.clone();
    mined.sort();
    let mut want = vec![(let_go.clone(), 4), (file_b.clone(), 4)];
    want.sort();
    assert_eq!(mined, want);
    let said = report.messages().join("\n");
    // W3: `abandoned/` holds what the user let go and what the wallet let go itself (this one).
    assert!(said.contains(&format!("A payment that had been let go (by you with `abandon`, or by this wallet itself) was mined in block 4 of the chain this wallet scanned: the payment kept at {}", let_go.display())), "{said}");
    assert!(said.contains(&format!("A payment a node refused was mined in block 4 of the chain this wallet scanned: the payment kept at {}", file_b.display())), "{said}");
    assert!(said.contains("do not pay that again"), "{said}");
    // A mined payment is not let go as one that can no longer be mined, and the news is said once.
    assert_eq!(hold_of(&f.store, &wire_a), Hold::Mined { height: 4 });
    assert!(release_due(&f.store, &outbox).unwrap().released.is_empty() && file_b.is_file());
    assert!(wallet::route::refused_stop(&f.store, &outbox).unwrap().is_none(), "mined in a checked block: `send` is not stopped");
    assert!(sync(&mut f.store, &f.key, &mut b, &mut f.h).unwrap().mined_set_aside.is_empty());
}

/// ⭐ **Row R15, criterion 8.** `rescan` forgets the spend marks its blocks showed, and the scan rebuilds them for the payment kept in each of the four places.
/// Here the node lists no spent coin at all, so every mark rebuilt comes from the wallet's own match of that payment's outputs.
#[test]
fn story_21_10_rescan_rebuilds_the_spent_marks_of_every_kept_payment() {
    let mut f = fixture("2110-rescan");
    let sk = *f.me.spend_key();
    let coins: Vec<Payment> = (0..5).map(|i| pay(&mut f.h, &f.me, 5 + i, 0)).collect();
    let nullifiers: Vec<Field> = coins.iter().map(|c| nullifier_of(&mut f.h, &sk, c)).collect();
    let outbox = wallet::route::outbox_dir(&f.path);
    let places = [outbox.clone(), outbox.join("refused"), outbox.join("abandoned"), wallet::route::archive_dir(&f.path)];
    let mut holding = Vec::new();
    for (i, dir) in places.iter().enumerate() {
        let (a, b) = (leaf(70 + 2 * i as u8), leaf(71 + 2 * i as u8));
        keep_in(dir, &payment_wire(nullifiers[i], a, b));
        holding.extend([bare(a), bare(b)]);
    }
    let mut chain = Treed::default();
    chain.chain.push("a", coins.iter().flat_map(Payment::outs).collect());
    chain.chain.push("a", vec![]);
    chain.chain.push("a", holding);
    pad_with(&mut chain, "a", 6);
    let all_marked = |f: &mut Fixture| {
        for nf in &nullifiers[..4] {
            assert_eq!(f.store.spend_mark(nf), Some(SpendMark::At(3)));
        }
        assert_eq!(f.store.spend_mark(&nullifiers[4]), None, "control: the coin no payment spends");
        assert_eq!(f.store.unspent_notes(&mut f.h, &sk).unwrap().len(), 1);
    };
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    all_marked(&mut f);
    for from in [0, 3] {
        wallet::route::drop_spent_paths(&mut f.store, &mut f.h, &f.me).unwrap();
        f.store.rescan(from).unwrap();
        assert!(nullifiers.iter().all(|nf| f.store.spend_mark(nf).is_none()), "forgotten from {from}");
        sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
        all_marked(&mut f);
    }
}

/// **W6.** A refused payment whose coin the scan records another payment spent is let go by the same window, and nothing says that coin can be used again.
#[test]
fn story_21_10_a_released_payment_whose_coin_another_spent_is_not_said_to_free_it() {
    use wallet::route::release_due;
    let window = wallet::route::RELEASE_WAIT;
    let mut f = fixture("2110-superseded");
    let sk = *f.me.spend_key();
    let coin = pay(&mut f.h, &f.me, 5, 0);
    let nullifier = nullifier_of(&mut f.h, &sk, &coin);
    let outbox = wallet::route::outbox_dir(&f.path);
    let mut chain = Treed::default();
    chain.chain.push("a", coin.outs());
    pad_with(&mut chain, "a", 3);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    let (wire, file) = built_here(&mut f, &outbox.join("refused"), nullifier, leaf(1), leaf(2));
    // Block 4 spends the coin and holds neither output.
    chain.chain.push("a", vec![bare(leaf(60))]);
    chain.listed.insert(4, vec![nullifier]);
    pad_with(&mut chain, "a", 4 + window);
    sync(&mut f.store, &f.key, &mut chain, &mut f.h).unwrap();
    assert_eq!(record_of(&f.store, &wire).map(|r| (r.fact, r.height, r.checked)), Some((Fact::Superseded, 4, true)));
    let warning = wallet::words::abandon_warning(&file, record_of(&f.store, &wire).as_ref());
    assert!(warning.contains("a different payment spent a coin of") && !warning.contains("can be used again") && !warning.contains("only frees the coin"), "{warning}");
    let released = release_due(&f.store, &outbox).unwrap().released;
    assert_eq!(released.iter().map(|r| r.spent_elsewhere).collect::<Vec<_>>(), vec![Some(4)]);
    let said = wallet::words::released(&released[0]);
    assert!(said.contains("a different payment spent a coin of it, in block 4") && !said.contains("can be used again"), "{said}");
    assert!(f.store.unspent_notes(&mut f.h, &sk).unwrap().is_empty(), "control: the coin is spent");
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------------
// Story 21.17 (D-835): killing tests for survivors of the mutation run of `reconcile` (`wallet/scripts/wallet_mutants.py`).

/// `fork < last` (not `<=`): when the node agrees with the last block this wallet scanned, nothing is rolled back, so the report names no rollback and removes no note. A
/// rollback "to the last block" would still say the chain reorganised.
#[test]
fn story_21_17_a_node_that_agrees_with_the_last_scanned_block_is_no_rollback() {
    let mut f = fixture("s21-17-agree");
    let mut a = Mock::default();
    for i in 1..=4u64 {
        let mut outs = others_outputs(&mut f, 2, 0);
        if i == 2 {
            outs.extend(pay(&mut f.h, &f.me, 777, 0).outs());
        }
        a.push("A", outs);
    }
    sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    // The same chain again: the node agrees with the highest stored block, which is the last one scanned.
    let again = sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    assert_eq!(again.rolled_back_to, None, "an unchanged chain is no reorganisation");
    assert_eq!(again.notes_removed, 0);
    assert!(again.messages().iter().all(|m| !m.contains("reorganised")), "{:?}", again.messages());
    assert_eq!(f.store.notes().unwrap().len(), 1);
    // And one block longer on the same branch: still no rollback.
    let o = others_outputs(&mut f, 2, 0);
    a.push("A", o);
    let longer = sync(&mut f.store, &f.key, &mut a, &mut f.h).unwrap();
    assert_eq!(longer.rolled_back_to, None);
    assert_eq!(f.store.last_scanned_height(), 5);
}
