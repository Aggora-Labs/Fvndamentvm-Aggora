//! Story 3.7 (T3, T4): ONE selection rule for the preview and the payment; the outbox; and an offer that asks the node first. Run: `cargo test --release --test route`.
//!
//! The selection tests prove real payments (the pinned prover assets, as `tests/send.rs`); the offer tests play the node over a scripted transport (the real
//! encoding and the real checks on every answer, no socket).
mod common;
#[path = "common/stub.rs"]
mod stub;

use agc_constants::Network;
use prost::Message;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use wallet::grpc::{GrpcTransport, ScriptedWire};
use wallet::hash::{from_u64, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::pair_state::Payer;
use wallet::route::{self, Offered};
use wallet::send::{build_payment, Membership, PaymentRequest};
use wallet::store::{Kdf, Store};
use wallet::submit::{SubmitError, TransportError};
use wallet::tree::NoteTree;
use wallet::value::preview;

const COIN: u64 = 1_000_000_000;
const EPOCH: u32 = 15;

struct World {
    h: Hasher,
    keys: Keys,
    other: Keys,
    store: Store,
    tree: NoteTree,
}

/// A wallet whose store holds `spec` notes (amount, stamp, paid to the award key?) at consecutive leaves, with a tree built over them.
fn world(tag: &str, spec: &[(u64, u32, bool)]) -> (World, Vec<Note>, Vec<Field>) {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (_, other) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let dir = std::env::temp_dir().join(format!("agc-route-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let award_c = from_u64(4242);
    let award_pk = Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &award_c, &mut h).unwrap();
    store.record_award(&award_c, &award_pk).unwrap();
    let mut notes = Vec::new();
    let mut leaves = Vec::new();
    for (i, (amount, stamp, award)) in spec.iter().enumerate() {
        let pk = if *award { award_pk } else { keys.address().pk };
        let mut n = Note::new(&mut h, pk, *amount, from_u64(100 + i as u64), *stamp).unwrap();
        n.leaf_index = Some(i as u64);
        leaves.push(n.commitment);
        notes.push(n);
    }
    // One block holding every leaf, every note tracked.
    let track: Vec<u64> = (0..notes.len() as u64).collect();
    let mut tree = NoteTree::new();
    tree.apply_block(&mut h, 1, 0, &leaves, &track).unwrap();
    for n in &notes {
        store.add_note(n, 1).unwrap();
    }
    (World { h, keys, other, store, tree }, notes, vec![award_pk])
}

fn request(w: &World, amount: u64) -> PaymentRequest {
    PaymentRequest { recipient: w.other.pair_address().clone(), amount, city: 7, epoch: EPOCH }
}

/// ⭐ **DW-391 and DW-393 (T3):** the wallet holds an ORDINARY note (500 coins) and an AWARD note (450 coins, paid to a bound award key). The smallest covering
/// note for a payment of 400 is the award note, which the old preview picked (it never excluded award keys) and the old public builder could pick. Now the
/// preview and the payment call one rule with the award keys excluded: both pick the ordinary note, and the award note is never picked by `send`.
#[test]
fn the_preview_and_the_payment_pick_the_same_ordinary_note_and_never_the_award_note() {
    let (mut w, notes, award_pks) = world("one-rule", &[(500 * COIN, 3, false), (450 * COIN, 3, true)]);
    let fee = wallet::send::fee_for_size(wallet::send::wire_size());
    // The disagreement is real: with no exclusion the smallest covering note is the award note (index 1).
    assert_eq!(preview(&notes, EPOCH, 400 * COIN, fee, 7, &[]).unwrap().note_index, 1, "without the exclusion the award note is chosen: the defect");
    // With the wallet's award keys excluded (what the route passes), the preview picks the ordinary note...
    let pv = preview(&notes, EPOCH, 400 * COIN, fee, 7, &award_pks).unwrap();
    assert_eq!(pv.note_index, 0);
    // ... and so does the payment builder, which now takes the same `exclude` as a parameter.
    let tree = w.tree.clone();
    let look = |n: &Note| w2_membership(&tree, n);
    let req = request(&w, 400 * COIN);
    let built = build_payment(&mut w.h, &w.keys, &mut Payer::new(), &notes, &award_pks, &look, &req, &common::prover()).expect("a payment");
    assert_eq!(built.selection.index, pv.note_index, "the preview's note is the payment's note");
    assert_eq!(built.selection.owed, pv.routes, "and the preview's figure is the payment's");
    assert_eq!(built.nullifier, notes[0].nullifier(&mut w.h, w.keys.spend_key()).unwrap(), "the spent note is the ordinary one");
    // The route's view of the same wallet: the award note is in the list (by pk) and kept out of selection by `award_pks`.
    let outbox = route::outbox_dir(w.store.path());
    let view = route::spendable(&w.store, &mut w.h, &w.keys, &outbox).unwrap();
    assert_eq!(view.award_pks, award_pks);
    assert_eq!(route::preview_send(&view, EPOCH, 400 * COIN, 7).unwrap().note_index, view.notes.iter().position(|n| n.commitment == notes[0].commitment).unwrap());
    // An award note alone cannot be sent by `send`: nothing else to pick, so it is insufficient, never a release spent as an ordinary payment.
    let only_award = [notes[1].clone()];
    assert!(preview(&only_award, EPOCH, 10 * COIN, fee, 7, &award_pks).is_err());
}

/// ⭐ **A note whose payment is in the outbox is not selected again (T3).** Two ordinary notes; a payment of the first sits in the outbox; the route's
/// spendable list drops it, so the preview and the next payment pick the OTHER note. Without the file, the first would be picked.
#[test]
fn a_note_whose_payment_is_in_the_outbox_is_not_selected_a_second_time() {
    let (mut w, notes, award_pks) = world("outbox", &[(500 * COIN, 3, false), (700 * COIN, 3, false)]);
    let outbox = route::outbox_dir(w.store.path());
    let before = route::spendable(&w.store, &mut w.h, &w.keys, &outbox).unwrap();
    assert_eq!(before.notes.len(), 2);
    let tree = w.tree.clone();
    let look = |n: &Note| w2_membership(&tree, n);
    let req = request(&w, 400 * COIN);
    let first = build_payment(&mut w.h, &w.keys, &mut Payer::new(), &notes, &award_pks, &look, &req, &common::prover()).expect("a payment");
    assert_eq!(first.nullifier, notes[0].nullifier(&mut w.h, w.keys.spend_key()).unwrap(), "the smallest covering note is the 500-coin one");
    // The payment is written to the outbox, as `send` does before it offers anything.
    std::fs::create_dir_all(&outbox).unwrap();
    let path = route::outbox_file(&outbox, &first.wire);
    first.write_to(&path).unwrap();
    assert_eq!(route::pending_nullifiers(&outbox, None).unwrap(), vec![first.nullifier]);
    let after = route::spendable(&w.store, &mut w.h, &w.keys, &outbox).unwrap();
    assert_eq!(after.notes.len(), 1, "the note in the outbox is not offered to selection");
    assert_eq!(after.notes[0].commitment, notes[1].commitment);
    // The preview now picks the 700-coin note: the only one left.
    let pv = route::preview_send(&after, EPOCH, 400 * COIN, 7).unwrap();
    assert_eq!(after.notes[pv.note_index].commitment, notes[1].commitment);
    // Removing the file (outside this story's commands) frees the note again.
    std::fs::remove_file(&path).unwrap();
    assert_eq!(route::spendable(&w.store, &mut w.h, &w.keys, &outbox).unwrap().notes.len(), 2);
    // A file that is not a payment is ignored, never mistaken for one.
    std::fs::write(outbox.join("notes.txt"), b"hello").unwrap();
    assert!(route::pending_nullifiers(&outbox, None).unwrap().is_empty(), "a file with another extension is not read");
    // A `.agcpay` file that is not a payment is an ERROR naming it, never skipped: send and sweep refuse before building anything.
    std::fs::write(outbox.join("short.agcpay"), b"hello").unwrap();
    let e = route::pending_nullifiers(&outbox, None).unwrap_err();
    assert!(e.contains("short.agcpay") && e.contains("5 bytes"), "{e}");
    assert!(route::spendable(&w.store, &mut w.h, &w.keys, &outbox).is_err());
    assert!(route::unspent_award_notes(&w.store, &mut w.h, &outbox).is_err());
}

fn w2_membership(tree: &NoteTree, n: &Note) -> Option<Membership> {
    let (root, path) = tree.path(&mut Hasher::new().unwrap(), n.leaf_index?).ok()?;
    Some(Membership { root, index: n.leaf_index?, path })
}

// ---- the node, over a scripted wire ---------------------------------------------------------------------------------------------------

#[derive(Clone, PartialEq, prost::Message)]
struct StatusResp {
    #[prost(int32, tag = "1")]
    state: i32,
    #[prost(uint64, tag = "2")]
    included_height: u64,
    #[prost(uint64, tag = "3")]
    tip_height: u64,
    #[prost(uint64, tag = "4")]
    safe_depth: u64,
    #[prost(int32, tag = "5")]
    spent_by: i32,
    #[prost(int32, tag = "14")]
    pending_is: i32,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Pool {
    Empty,
    Holds,
    Mined,
}

/// A node with one pool. `timeout_first_submit`: the node pools the payment and the answer never arrives (a timeout, `Unreachable`). A second submit of a pooled payment is
/// `NullifierConflict`, as the real node says.
fn node(pool: Arc<Mutex<Pool>>, log: Arc<Mutex<Vec<String>>>, timeout_first_submit: bool, refuse: Option<&'static str>) -> ScriptedWire {
    Box::new(move |path: &str, _bytes: &[u8]| {
        let name = path.rsplit('/').next().unwrap().to_string();
        log.lock().unwrap().push(name.clone());
        let mut p = pool.lock().unwrap();
        match name.as_str() {
            "GetAgcPaymentStatus" => Ok(StatusResp {
                state: match *p {
                    Pool::Empty => 0,
                    Pool::Holds => 1,
                    Pool::Mined => 2,
                },
                included_height: if *p == Pool::Mined { 9 } else { 0 },
                tip_height: 12,
                safe_depth: 1_440,
                // An honest node: what it holds or has mined is THIS payment.
                spent_by: if *p == Pool::Mined { 1 } else { 0 },
                pending_is: if *p == Pool::Holds { 1 } else { 0 },
            }
            .encode_to_vec()),
            "SubmitAgcPayment" => {
                if let Some(reason) = refuse {
                    return Err(TransportError::Rejected(reason.into()));
                }
                if *p != Pool::Empty {
                    return Err(TransportError::Rejected("NullifierConflict".into()));
                }
                *p = Pool::Holds;
                if timeout_first_submit {
                    return Err(TransportError::Unreachable("the request timed out (DeadlineExceeded)".into()));
                }
                Ok(Vec::new())
            },
            other => Err(TransportError::Unreachable(format!("{other}: not served"))),
        }
    })
}

fn wire() -> Vec<u8> {
    // The layout the status call reads a nullifier from: any 751 bytes (a repeat payment's length) will do for a scripted node.
    let mut w = vec![0u8; wallet::send::wire_size()];
    w[32] = 1;
    w
}

/// ⭐ **DW-268 (T4): a retry after a submit that timed out with the payment already in the node's pool asks the status FIRST and never offers it again.** The
/// first offer reaches the node, which pools the payment, and the answer is lost (`Unreachable`: the wallet keeps the file). The retry's status says pending, so
/// the second offer is "already pending" and the node sees no second `SubmitAgcPayment` (which would have been `NullifierConflict`).
#[test]
fn a_retry_after_a_timeout_that_left_the_payment_pooled_is_pending_never_a_nullifier_conflict() {
    let (pool, log) = (Arc::new(Mutex::new(Pool::Empty)), Arc::new(Mutex::new(Vec::new())));
    let t = GrpcTransport::scripted(node(pool.clone(), log.clone(), true, None));
    match route::offer(&wire(), &t) {
        Err(SubmitError::Unreachable(m)) => assert!(m.contains("timed out"), "{m}"),
        other => panic!("{other:?}"),
    }
    assert_eq!(*pool.lock().unwrap(), Pool::Holds, "the node pooled it though the answer was lost");
    assert_eq!(route::offer(&wire(), &t).expect("the retry"), Offered::AlreadyPending);
    let submits = log.lock().unwrap().iter().filter(|n| *n == "SubmitAgcPayment").count();
    assert_eq!(submits, 1, "the retry never offered it again: {:?}", log.lock().unwrap());
    // And once it is in a block, the answer says so, again without offering.
    *pool.lock().unwrap() = Pool::Mined;
    assert_eq!(route::offer(&wire(), &t).unwrap(), Offered::AlreadyIncluded { height: 9 });
    assert_eq!(log.lock().unwrap().iter().filter(|n| *n == "SubmitAgcPayment").count(), 1);
}

#[test]
fn a_fresh_payment_is_asked_about_first_then_offered_and_a_refusal_is_the_nodes_own_words() {
    let (pool, log) = (Arc::new(Mutex::new(Pool::Empty)), Arc::new(Mutex::new(Vec::new())));
    let t = GrpcTransport::scripted(node(pool.clone(), log.clone(), false, None));
    assert_eq!(route::offer(&wire(), &t).unwrap(), Offered::Accepted);
    assert_eq!(*log.lock().unwrap(), vec!["GetAgcPaymentStatus", "SubmitAgcPayment"], "status first, then the offer");
    let (pool, log) = (Arc::new(Mutex::new(Pool::Empty)), Arc::new(Mutex::new(Vec::new())));
    let t = GrpcTransport::scripted(node(pool, log, false, Some("RootNotInWindow")));
    match route::offer(&wire(), &t) {
        Err(SubmitError::Rejected(r)) => assert_eq!(r, "RootNotInWindow", "verbatim"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_payment_file_that_is_not_a_payment_is_refused_before_a_byte_is_offered() {
    let (pool, log) = (Arc::new(Mutex::new(Pool::Empty)), Arc::new(Mutex::new(Vec::new())));
    let t = GrpcTransport::scripted(node(pool, log.clone(), false, None));
    let dir = std::env::temp_dir().join(format!("agc-route-test-{}-notpay", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("x.agcpay");
    std::fs::write(&f, [0u8; 100]).unwrap();
    assert!(matches!(route::offer_file(&f, &t, None), Err(SubmitError::NotAPayment(..))));
    assert!(log.lock().unwrap().is_empty(), "nothing was sent to the node");
    assert!(f.exists(), "and the file is untouched");
}

// ---- Story 21.10 (D-835): a node whose chain grows, over a real loopback port, so `send_through_node` scans it -----------------------------

const BASE: u64 = 12;
const SENT: u64 = 100 * COIN;

/// An encrypted output as a block holds it: a first payment's trailer (slot 0 only), the 4-byte tag, the commitment and the 40 B ciphertext.
type Output = (Option<Vec<u8>>, [u8; 4], Field, Vec<u8>);

struct Blk {
    notes: Vec<Note>,
    /// `(trailer, tag, commitment, ciphertext)`: the encrypted outputs of a mined payment, in slot order; the handshake trailer of a first payment rides on slot 0.
    outputs: Vec<Output>,
    nullifiers: Vec<Field>,
    first_index: u64,
    hash: Field,
    /// The note root after this block.
    root: Field,
}

struct Live {
    h: Hasher,
    tree: NoteTree,
    leaves: u64,
    blocks: Vec<Blk>,
    stranger: Field,
    /// What the node answers a submit with: `None` accepts. `Some(("", ..))` is no answer at all (unavailable).
    refuse: Option<String>,
    /// The attack of T9: the node refuses the payment AND puts it in a block.
    mine_what_it_refuses: bool,
    /// What the node says its tip is, in the status answer and (if set for the scan) in the public notes.
    claimed_status_tip: Option<u64>,
    claimed_scan_tip: Option<u64>,
    submits: Vec<Vec<u8>>,
    /// How often the chain was reorganised: it goes into every later block's hash.
    branch: u64,
    /// The node answers no request for encrypted outputs.
    fail_encrypted: bool,
}

impl Live {
    fn push(&mut self, notes: Vec<Note>, outputs: Vec<Output>, nullifiers: Vec<Field>) {
        let height = self.blocks.len() as u64 + 1;
        let first_index = self.leaves;
        let leaves: Vec<Field> = notes.iter().map(|n| n.commitment).chain(outputs.iter().map(|o| o.2)).collect();
        self.tree.apply_block(&mut self.h, height, first_index, &leaves, &[]).unwrap();
        self.leaves += leaves.len() as u64;
        let root = self.tree.root(&mut self.h).unwrap();
        let hash = self.h.sponge(&[from_u64(0xB10C + self.branch), from_u64(height)]).unwrap();
        self.blocks.push(Blk { notes, outputs, nullifiers, first_index, hash, root });
    }

    /// A block holding one public note paid to `pk`.
    fn push_note(&mut self, pk: Field) {
        let height = self.blocks.len() as u64 + 1;
        let note = Note::new(&mut self.h, pk, 1_000 * COIN, from_u64(500 + height), 0).unwrap();
        self.push(vec![Note { leaf_index: Some(self.leaves), ..note }], Vec::new(), Vec::new());
    }

    /// Blocks up to `height`, each adding one leaf that is nobody's of this wallet.
    fn grow_to(&mut self, height: u64) {
        while (self.blocks.len() as u64) < height {
            let pk = self.stranger;
            self.push_note(pk);
        }
    }

    /// A reorganisation: the blocks above `keep` are gone, and those that come after are other blocks.
    fn fork_above(&mut self, keep: u64) {
        self.blocks.truncate(keep as usize);
        self.tree = NoteTree::seeded(&mut self.h, &agc_constants::agc_network_leaf(Network::LocalNet)).unwrap();
        self.leaves = 1;
        for (i, b) in self.blocks.iter().enumerate() {
            let leaves: Vec<Field> = b.notes.iter().map(|n| n.commitment).chain(b.outputs.iter().map(|o| o.2)).collect();
            self.tree.apply_block(&mut self.h, i as u64 + 1, b.first_index, &leaves, &[]).unwrap();
            self.leaves += leaves.len() as u64;
        }
        self.branch += 1;
    }

    /// One block that holds `wire`'s payment: its two outputs in slot order (the trailer on slot 0 when the payment is a first one) and the nullifiers it publishes.
    fn mine(&mut self, wire: &[u8]) {
        use wallet::pair_pay::*;
        let field = |at: usize| -> Field { wire[at..at + 32].try_into().unwrap() };
        let (shape, first) = shape_of_len(wire.len()).expect("a payment's length");
        let (out0, out1, ct0, tag0, ct1, tag1, trailer, nullifiers) = match shape {
            Shape::One => (OFF_OUT0, OFF_OUT1, OFF_CT0, OFF_TAG0, OFF_CT1, OFF_TAG1, OFF_TRAILER, vec![OFF_NULLIFIER]),
            Shape::Two => (OFF2_OUT0, OFF2_OUT1, OFF2_CT0, OFF2_TAG0, OFF2_CT1, OFF2_TAG1, OFF2_TRAILER, vec![OFF2_NULLIFIER_A, OFF2_NULLIFIER_B]),
        };
        let trailer = first.then(|| wire[trailer..trailer + wallet::pair::TRAILER_LEN].to_vec());
        let outputs = vec![
            (trailer, wire[tag0..tag0 + 4].try_into().unwrap(), field(out0), wire[ct0..ct0 + 40].to_vec()),
            (None, wire[tag1..tag1 + 4].try_into().unwrap(), field(out1), wire[ct1..ct1 + 40].to_vec()),
        ];
        self.push(Vec::new(), outputs, nullifiers.into_iter().map(field).collect());
    }

    fn hash_at(&self, height: u64) -> Vec<u8> {
        if height == 0 {
            // Story 21.18: block 1's parent is this network's genesis.
            wallet::chain::genesis_id(agc_constants::Network::LocalNet).to_vec()
        } else {
            self.blocks[height as usize - 1].hash.to_vec()
        }
    }

    fn answer(&mut self, name: &str, bytes: &[u8]) -> Result<Vec<u8>, tonic::Status> {
        let tip = self.blocks.len() as u64;
        match name {
            "GetAgcPublicNotes" => {
                let r = stub::PubReq::decode(bytes).unwrap();
                let blocks = (r.start.max(1)..r.end.min(tip + 1))
                    .map(|k| {
                        let b = &self.blocks[k as usize - 1];
                        stub::PubBlock {
                            height: k,
                            hash: b.hash.to_vec(),
                            prev_hash: self.hash_at(k - 1),
                            epoch: wallet::view::epoch_of_height(Network::LocalNet, k),
                            first_index: b.first_index,
                            output_count: (b.notes.len() + b.outputs.len()) as u32,
                            notes: b
                                .notes
                                .iter()
                                .map(|n| stub::PubNote {
                                    leaf_index: n.leaf_index.unwrap(),
                                    pk: n.pk.to_vec(),
                                    amount: n.amount,
                                    r: n.r.to_vec(),
                                    stamp: n.stamp,
                                    commitment: n.commitment.to_vec(),
                                    tag_field: vec![0; 32],
                                })
                                .collect(),
                        }
                    })
                    .collect();
                let root = self.blocks.last().map_or([0; 32], |b| b.root);
                Ok(stub::PubResp { tip_height: self.claimed_scan_tip.unwrap_or(tip), tip_hash: self.hash_at(tip), max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" if self.fail_encrypted => Err(tonic::Status::unavailable("the node is shutting down")),
            "GetAgcEncryptedOutputs" => {
                let r = stub::PubReq::decode(bytes).unwrap();
                let blocks: Vec<stub::EncBlock> = (r.start..r.end.min(tip + 1))
                    .map(|k| {
                        let b = &self.blocks[k as usize - 1];
                        stub::EncBlock {
                            height: k,
                            hash: b.hash.to_vec(),
                            first_index: b.first_index,
                            output_count: (b.notes.len() + b.outputs.len()) as u32,
                            outputs: b.outputs.iter().enumerate().map(|(i, o)| stub::EncOut { offset: (b.notes.len() + i) as u32, tag: u32::from_be_bytes(o.1), trailer: o.0.clone().unwrap_or_default() }).collect(),
                            nullifiers: b.nullifiers.iter().map(|n| n.to_vec()).collect(),
                        }
                    })
                    .collect();
                let next_height = r.start + blocks.len() as u64;
                Ok(stub::EncResp { tip_height: tip, tip_hash: self.hash_at(tip), max_range: 32, max_outputs: 1 << 20, blocks, next_height }.encode_to_vec())
            },
            "GetAgcCiphertexts" => {
                let r = stub::CtReq::decode(bytes).unwrap();
                let b = &self.blocks[r.height as usize - 1];
                let outputs = r
                    .positions
                    .iter()
                    .map(|&p| {
                        let o = &b.outputs[p as usize - b.notes.len()];
                        stub::CtOut { offset: p, commitment: o.2.to_vec(), ciphertext: o.3.clone() }
                    })
                    .collect();
                Ok(stub::CtResp { height: r.height, hash: b.hash.to_vec(), max_positions: 1024, outputs }.encode_to_vec())
            },
            // It never says it holds or has mined anything: unknown, with whatever tip it claims and a safe depth of 0.
            "GetAgcPaymentStatus" => Ok(StatusResp { state: 0, included_height: 0, tip_height: self.claimed_status_tip.unwrap_or(tip), safe_depth: 0, spent_by: 0, pending_is: 0 }.encode_to_vec()),
            "SubmitAgcPayment" => {
                let wire = stub::SubmitReq::decode(bytes).unwrap().payment;
                self.submits.push(wire.clone());
                match self.refuse.clone() {
                    None => Ok(Vec::new()),
                    Some(why) if why.is_empty() => Err(tonic::Status::unavailable("the node is shutting down")),
                    Some(why) => {
                        if std::mem::take(&mut self.mine_what_it_refuses) {
                            self.mine(&wire);
                        }
                        Err(tonic::Status::invalid_argument(why))
                    },
                }
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    }
}

struct Rig {
    h: Hasher,
    keys: Keys,
    other: Keys,
    store: Store,
    node: String,
    live: Arc<Mutex<Live>>,
    outbox: PathBuf,
}

/// A LocalNet wallet that holds `mine` notes of 1,000 coins (blocks 1 to `mine`), and a node whose chain is `height` blocks.
fn rig(tag: &str, mine: u64, height: u64) -> Rig {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let (_, other) = Keys::generate(agc_constants::Network::LocalNet, &mut h).unwrap();
    let dir = std::env::temp_dir().join(format!("agc-route-21-10-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &entropy, agc_constants::Network::LocalNet, keys.address(), true).unwrap();
    let mut node_h = Hasher::new().unwrap();
    let tree = NoteTree::seeded(&mut node_h, &agc_constants::agc_network_leaf(Network::LocalNet)).unwrap();
    let mut live = Live {
        h: node_h,
        tree,
        leaves: 1,
        blocks: Vec::new(),
        stranger: other.address().pk,
        refuse: None,
        mine_what_it_refuses: false,
        claimed_status_tip: None,
        claimed_scan_tip: None,
        submits: Vec::new(),
        branch: 0,
        fail_encrypted: false,
    };
    for _ in 0..mine {
        live.push_note(keys.address().pk);
    }
    live.grow_to(height);
    let live = Arc::new(Mutex::new(live));
    let served = live.clone();
    let node = stub::serve(Arc::new(move |name: &str, bytes: &[u8]| served.lock().unwrap().answer(name, bytes)));
    let outbox = route::outbox_dir(store.path());
    Rig { h, keys, other, store, node, live, outbox }
}

impl Rig {
    fn send_at(&mut self, epoch: Option<u32>) -> Result<route::SentPayment, route::SendStop> {
        self.send_of(SENT, epoch)
    }

    fn send_of(&mut self, amount: u64, epoch: Option<u32>) -> Result<route::SentPayment, route::SendStop> {
        let transport = GrpcTransport::new(&self.node).unwrap().with_network(Network::LocalNet);
        let request = route::SendRequest { recipient: self.other.pair_address().clone(), amount, city: 7, network: Network::LocalNet, epoch, settings: Default::default() };
        route::send_through_node(&mut self.store, &mut self.h, &self.keys, &self.node, &transport, &request, &self.outbox, &common::prover(), &common::prover2())
    }

    fn send(&mut self) -> Result<route::SentPayment, route::SendStop> {
        self.send_at(None)
    }

    fn refuse(&self, why: &str) {
        self.live.lock().unwrap().refuse = Some(why.to_string());
    }

    /// The commitments an ordinary payment may be built from now.
    fn spendable(&mut self) -> Vec<Field> {
        route::spendable(&self.store, &mut self.h, &self.keys, &self.outbox).unwrap().notes.iter().map(|n| n.commitment).collect()
    }

    fn files(&self, sub: &str) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = std::fs::read_dir(self.outbox.join(sub))
            .map(|r| r.map(|e| e.unwrap().path()).filter(|p| p.is_file() && p.extension().is_some_and(|x| x == "agcpay")).collect())
            .unwrap_or_default();
        v.sort();
        v
    }
}

/// ⭐ **T9, the story's first test.** A node refuses a payment and puts it in a block all the same. The user, told "refused", runs the same send again: by then
/// the old coin is spent and the wallet holds the CHANGE, from which a second payment to the same person would go through. It is not built: the send's own
/// scan records the refused payment as mined, says so, and stops. This test uses nothing this story added, so it runs against the old code too.
#[test]
fn a_refused_payment_that_was_mined_anyway_is_not_paid_a_second_time_from_its_change() {
    let mut r = rig("t9", 1, BASE);
    r.refuse("RootNotInWindow");
    r.live.lock().unwrap().mine_what_it_refuses = true;
    let first = r.send();
    assert!(matches!(first, Err(route::SendStop::Refused { .. })), "{first:?}");
    assert_eq!(r.live.lock().unwrap().blocks.len() as u64, BASE + 1, "the node mined what it refused");
    let wire = r.live.lock().unwrap().submits[0].clone();
    let old_coin = r.store.notes().unwrap()[0].commitment;

    // The retry, to a node that would take anything.
    r.live.lock().unwrap().refuse = None;
    let second = r.send();
    let said = match second {
        Err(stop) => stop.to_string(),
        Ok(paid) => panic!("a second payment was built and offered after the refused one was mined: {:?}", paid.path),
    };
    assert_eq!(r.live.lock().unwrap().submits.len(), 1, "no second payment was offered");
    assert!(r.files("").is_empty(), "and none was written");
    assert_eq!(r.store.sent_records().unwrap().len(), 1, "nor recorded");
    assert!(said.contains(&format!("was mined in block {}", BASE + 1)) && said.contains("Nothing new was built"), "{said}");
    let record = r.store.payment_record(&wallet::inclusion::PaymentKey::of(&wire).unwrap()).expect("the scan recorded it");
    assert_eq!((record.height, record.checked), (BASE + 1, true));
    // The wire names two SLOTS, never a change: the wallet's own record says which commitment is its change.
    let change: Field = r.store.sent_records().unwrap()[0].change_commitment;
    assert!(wire.windows(32).any(|w| w == change), "control: it is one of the payment's two outputs");
    assert!(r.store.notes().unwrap().iter().any(|n| n.commitment == change), "control: the change arrived");
    let free = r.spendable();
    assert!(free.contains(&change) && !free.contains(&old_coin), "the old coin is never offered again; the change is the user's to spend");
}

/// The bytes of the payment a refused send kept.
fn refused_wire(r: &Rig) -> (PathBuf, Vec<u8>) {
    let files = r.files("refused");
    assert_eq!(files.len(), 1, "{files:?}");
    (files[0].clone(), common::plain_payment(&files[0]))
}

impl Rig {
    /// Grows the node's chain to `height`, scans it, and applies the release rule, as `scan` does.
    fn scan_to(&mut self, height: u64) -> Vec<route::Released> {
        self.live.lock().unwrap().grow_to(height);
        route::scan_node(&self.node, Network::LocalNet, &mut self.store, &self.keys, &mut self.h).unwrap();
        assert_eq!(self.store.last_scanned_height(), height);
        self.release()
    }

    /// What the release rule lets go now. No move may fail in these rigs.
    fn release(&self) -> Vec<route::Released> {
        let done = route::release_due(&self.store, &self.outbox).unwrap();
        assert!(done.not_moved.is_empty(), "{:?}", done.not_moved);
        done.released
    }

    fn hold(&self, wire: &[u8]) -> route::Hold {
        route::hold_of(&self.store, wire)
    }

    fn nullifier_held(&self, wire: &[u8]) -> bool {
        route::pending_nullifiers(&self.outbox, Some(&self.store.local_key().unwrap())).unwrap().iter().any(|n| n[..] == wire[32..64])
    }
}

/// **Rows R2 and R3.** A refused payment holds its coin while the wallet's checked tip is below `moved_at + RELEASE_WAIT`, and is let go at exactly that
/// block: the file moves to `abandoned/`, the coin is spendable, and it is said. The anchor is the block the payment was built at, with that tree's leaf
/// count. The node would still take the root while its tip is at most `moved_at + ROOT_WINDOW_LEN - 2`.
#[test]
fn story_21_10_a_refused_payment_holds_its_note_until_the_window_has_passed_its_anchor() {
    use route::Hold;
    let window = wallet::route::RELEASE_WAIT;
    let mut r = rig("window", 2, BASE);
    r.refuse("RootNotInWindow");
    let stop = r.send().unwrap_err();
    assert!(matches!(stop, route::SendStop::Refused { passed_epoch: None, .. }), "{stop:?}");
    let (file, wire) = refused_wire(&r);
    let record = r.store.sent_records().unwrap().remove(0);
    assert_eq!((record.anchor_height, record.anchor_leaves), (Some(BASE), Some(BASE + 1)), "the block it was built at; leaf 0 is the network's");
    assert!(r.nullifier_held(&wire));
    assert_eq!(r.spendable().len(), 1, "of the two coins, the refused payment's is not offered");
    assert_eq!(r.hold(&wire), Hold::RootCurrent);

    let moved_at = BASE + 1;
    assert!(r.scan_to(moved_at).is_empty());
    assert_eq!(r.store.anchor_of(&record.payment).and_then(|a| a.moved_at), Some(moved_at));
    assert_eq!(r.hold(&wire), Hold::Waiting { blocks: window });
    // One block short: the anchor plus the window has long passed (`BASE + window` is below this tip), and the coin is still held.
    assert!(r.scan_to(moved_at + window - 1).is_empty());
    assert_eq!(r.hold(&wire), Hold::Waiting { blocks: 1 });
    assert!(wallet::words::held(&file, r.hold(&wire)).contains("1 more block(s)"));
    assert!(file.is_file() && r.nullifier_held(&wire) && r.spendable().len() == 1);

    let released = r.scan_to(moved_at + window);
    assert_eq!(released.len(), 1, "{released:?}");
    assert_eq!((released[0].was.clone(), released[0].unanswered), (file.clone(), false));
    assert!(!file.exists() && r.files("abandoned") == vec![released[0].kept.clone()]);
    assert_eq!(common::plain_payment(&released[0].kept), wire, "kept, never deleted");
    assert!(!r.nullifier_held(&wire) && r.spendable().len() == 2);
    let said = wallet::words::released(&released[0]);
    assert!(said.contains("let go of a refused payment") && said.contains(&released[0].kept.display().to_string()), "{said}");
}

/// **DW-1508 (D-919 item 5).** At the block where the root window alone has passed, and for an hour of blocks after it, the payment is still held: a short
/// reorganisation could still mine it, and a payment made again would then pay twice.
#[test]
fn dw_1508_a_payment_is_held_for_a_margin_past_the_root_window() {
    use route::Hold;
    assert_eq!((route::RELEASE_MARGIN, route::RELEASE_WAIT), (60, wallet::view::ROOT_WINDOW_LEN + 60));
    let mut r = rig("margin", 2, BASE);
    r.refuse("RootNotInWindow");
    r.send().unwrap_err();
    let (file, wire) = refused_wire(&r);
    let moved_at = BASE + 1;
    assert!(r.scan_to(moved_at + wallet::view::ROOT_WINDOW_LEN).is_empty(), "the window alone lets nothing go");
    assert_eq!(r.hold(&wire), Hold::Waiting { blocks: 60 });
    assert!(file.is_file() && r.nullifier_held(&wire) && r.spendable().len() == 1);
    assert_eq!(r.scan_to(moved_at + wallet::view::ROOT_WINDOW_LEN + 60).len(), 1);
}

/// **Rows R5 and R6.** What a node says of the window or of a tip changes nothing: not a refusal's text, not a status answer with a safe depth of 0 and a tip
/// a billion blocks up, and not a scan answer that claims that tip (the scan stops, and the wallet's own tip does not move). A node that is behind only delays.
#[test]
fn story_21_10_a_node_that_names_a_window_or_a_tip_of_its_own_changes_nothing() {
    use route::Hold;
    let window = wallet::route::RELEASE_WAIT;
    let mut r = rig("claims", 2, BASE);
    r.refuse("RootNotInWindow: this node's root window is 0 blocks and its tip is block 1000000000");
    r.send().unwrap_err();
    let (file, wire) = refused_wire(&r);
    let held = |r: &Rig, at: Hold| {
        assert_eq!(r.hold(&wire), at);
        assert!(r.release().is_empty());
        assert!(file.is_file() && r.nullifier_held(&wire));
    };
    held(&r, Hold::RootCurrent);
    // The same bytes offered again: the node's status claims a tip a billion blocks up and a safe depth of 0, and it refuses again.
    r.live.lock().unwrap().claimed_status_tip = Some(1_000_000_000);
    let transport = GrpcTransport::new(&r.node).unwrap().with_network(Network::LocalNet);
    assert!(matches!(route::offer_file(&file, &transport, Some(&r.store.local_key().unwrap())), Err(SubmitError::Rejected(_))));  // Story 22.14: the file is sealed
    held(&r, Hold::RootCurrent);
    assert!(r.scan_to(BASE + 1).is_empty());
    held(&r, Hold::Waiting { blocks: window });
    // A scan answer that claims the far tip: the scan cannot reach it, and what the wallet has checked does not move.
    r.live.lock().unwrap().claimed_scan_tip = Some(1_000_000_000);
    assert!(route::scan_node(&r.node, Network::LocalNet, &mut r.store, &r.keys, &mut r.h).is_err());
    held(&r, Hold::Waiting { blocks: window });
    r.live.lock().unwrap().claimed_scan_tip = None;
    // A node that is behind: the wallet's tip stays where it is, so the release is only later.
    assert!(r.scan_to(BASE + 51).is_empty());
    held(&r, Hold::Waiting { blocks: window - 50 });
    assert_eq!(r.scan_to(BASE + 1 + window).len(), 1, "control: the wallet's own scan does let it go");
}

/// **Rows R9 and R10; decision (a).** A payment no node answered is let go by the same rule and the same anchor: the file moves to `abandoned/` and the marker
/// goes. A payment with no anchor record is never let go by the window, and while it is held refused `send` builds nothing (decision d); once the user lets it
/// go, `send` builds again.
#[test]
fn story_21_10_an_unanswered_payment_is_released_by_the_same_window() {
    use route::Hold;
    let window = wallet::route::RELEASE_WAIT;
    let mut r = rig("unanswered", 1, BASE);
    r.refuse(""); // no answer at all
    let stop = r.send().unwrap_err();
    let route::SendStop::Unreachable { kept, .. } = stop else { panic!("{stop:?}") };
    let wire = common::plain_payment(&kept);
    assert!(route::is_unanswered(&kept));
    // A refused payment the wallet has no record of (an older version, another wallet file): any 751 bytes with a nullifier of their own.
    let mut unknown = wire.clone();
    unknown[32..64].copy_from_slice(&[0x07; 32]);
    std::fs::create_dir_all(r.outbox.join("refused")).unwrap();
    let old = route::outbox_file(&r.outbox.join("refused"), &unknown);
    std::fs::write(&old, &unknown).unwrap();

    let moved_at = BASE + 1;
    assert!(r.scan_to(moved_at + window - 1).is_empty());
    assert_eq!((r.hold(&wire), r.hold(&unknown)), (Hold::Waiting { blocks: 1 }, Hold::NoAnchor));
    assert!(matches!(r.send(), Err(route::SendStop::Unresolved { kept: k }) if k == kept), "nothing else is built while it is held");
    assert!(kept.is_file() && route::is_unanswered(&kept) && r.spendable().is_empty());

    let released = r.scan_to(moved_at + window);
    assert_eq!(released.len(), 1, "{released:?}");
    assert_eq!((released[0].was.clone(), released[0].unanswered), (kept.clone(), true));
    assert!(!kept.exists() && !kept.with_extension("unanswered").exists() && route::unresolved_payment(&r.outbox).is_none());
    assert_eq!(common::plain_payment(&released[0].kept), wire);
    let said = wallet::words::released(&released[0]);
    assert!(said.contains("let go of a payment no node's answer had settled") && said.contains("The file is kept at") && said.contains("no longer takes these bytes"), "{said}");
    assert_eq!(r.spendable().len(), 1, "its coin is spendable again");
    r.live.lock().unwrap().refuse = None;
    // The unanswered guard is gone; the refused payment with no anchor still stops `send`.
    let stop = r.send().unwrap_err();
    assert!(matches!(&stop, route::SendStop::RefusedHeld { kept: k, hold: Hold::NoAnchor, .. } if *k == old), "{stop:?}");
    assert_eq!(r.live.lock().unwrap().submits.len(), 1, "nothing was offered");

    assert!(r.scan_to(moved_at + 2 * window).iter().all(|x| x.was != old), "no anchor: the window never lets it go");
    assert_eq!(r.hold(&unknown), Hold::NoAnchor);
    assert!(old.is_file() && r.nullifier_held(&unknown));
    let words = wallet::words::held(&old, Hold::NoAnchor);
    assert!(words.contains("no record of the block it was built at") && words.contains("agc-wallet abandon"), "{words}");

    route::abandon(&old, &r.outbox).unwrap();
    let again = r.send().expect("and send builds again");
    assert_eq!(again.offered, Offered::Accepted);
}

/// **Row R12 (criterion 4).** A refusal the wallet can re-derive lets the coin go at once: the payment's epoch can enter no block that can still be added,
/// even after a reorganisation as deep as the rewind cap. The node's text is not read: the first refusal says nothing of an epoch, and the control names a
/// wrong epoch where the wallet's own rule says the epoch still stands.
#[test]
fn story_21_10_a_refusal_the_wallet_can_derive_releases_at_once() {
    let cap = wallet::store::ROLLBACK_CAP;
    let blocks_per_epoch = agc_constants::agc_blocks_per_epoch(Network::LocalNet);
    // The boundary. Epoch 3 ends at block `4 * blocks_per_epoch - 1`; it has passed once the lowest block that can still be added is after that.
    let first_dead_tip = 4 * blocks_per_epoch - 1 + cap;
    assert!(route::epoch_has_passed(Network::LocalNet, first_dead_tip, 3));
    assert!(!route::epoch_has_passed(Network::LocalNet, first_dead_tip - 1, 3), "a reorganisation of the whole cap can still add a block of epoch 3");
    assert!(!route::epoch_has_passed(Network::LocalNet, 5, 0) && !route::epoch_has_passed(Network::LocalNet, first_dead_tip, u32::MAX));

    let height = cap + 2 * blocks_per_epoch;
    let mut r = rig("epoch", 2, height);
    r.refuse("something this wallet does not read");
    let stop = r.send_at(Some(0)).unwrap_err();
    let route::SendStop::Refused { passed_epoch, kept, .. } = &stop else { panic!("{stop:?}") };
    assert_eq!(*passed_epoch, Some(0));
    assert_eq!(r.files("abandoned"), vec![kept.clone()]);
    assert!(r.files("refused").is_empty() && r.files("").is_empty() && route::unresolved_payment(&r.outbox).is_none());
    assert_eq!(r.spendable().len(), 2, "the coin is free at once");
    let said = stop.to_string();
    assert!(said.contains("epoch 0") && said.contains("let it go at once") && !said.contains("Nothing was spent"), "{said}");

    // The control: a node that CALLS it the wrong epoch, for a payment of the epoch the next block is in.
    r.refuse("WrongEpoch { claimed: 146, expected: 0 }");
    let stop = r.send().unwrap_err();
    assert!(matches!(stop, route::SendStop::Refused { passed_epoch: None, .. }), "{stop:?}");
    assert_eq!(r.files("refused").len(), 1, "held, whatever the node calls it");
    assert_eq!(r.spendable().len(), 1);
}

/// Nothing is built, written, recorded or offered, and the stop names `file` and the ways on.
fn assert_send_is_stopped_by(r: &mut Rig, file: &std::path::Path, want: route::Hold) -> String {
    let state = |r: &Rig| (r.live.lock().unwrap().submits.len(), r.store.sent_records().unwrap().len(), r.files(""), r.files("refused"), r.files("abandoned"));
    let before = state(r);
    let stop = r.send().expect_err("a send while a refused payment is held");
    assert!(matches!(&stop, route::SendStop::RefusedHeld { kept, hold, .. } if kept == file && *hold == want), "{stop:?}");
    assert_eq!(state(r), before, "nothing built, written, recorded or offered");
    let said = stop.to_string();
    let at = file.display();
    assert!(said.contains("Nothing new was built") && said.contains(&format!("kept at {at}")) && said.contains("could pay twice"), "{said}");
    assert!(said.contains(&format!("agc-wallet submit {at} --node HOST:PORT")) && said.contains(&format!("agc-wallet abandon {at}")), "{said}");
    assert!(said.contains("only where this wallet has a record of the block it was built at") && said.contains(wallet::words::NO_WORK_CHECKED), "{said}");
    said
}

/// ⭐ **Rows R17 and R18; decision (d).** A node refuses a payment; the same `send` again, with another coin that covers the amount, builds nothing: the node
/// may have relayed the "refused" bytes, and a payment from another coin could then pay twice. It builds once the held payment is let go (by the window, in
/// the send's own scan, or by `abandon`) or recorded as mined in a checked block. The same with a refused payment that has no anchor.
#[test]
fn story_21_10_a_second_send_after_a_refusal_builds_nothing() {
    use route::Hold;
    let window = wallet::route::RELEASE_WAIT;
    let mut r = rig("second", 3, BASE);
    r.refuse("RootNotInWindow");
    assert!(matches!(r.send(), Err(route::SendStop::Refused { .. })));
    let (first, _) = refused_wire(&r);
    r.live.lock().unwrap().refuse = None;
    assert_eq!(r.spendable().len(), 2, "control: other coins cover the amount");
    assert_send_is_stopped_by(&mut r, &first, Hold::RootCurrent);
    let moved_at = BASE + 1;
    assert!(r.scan_to(moved_at + window - 1).is_empty());
    assert_send_is_stopped_by(&mut r, &first, Hold::Waiting { blocks: 1 });

    // R18, the window: this send's own scan reaches the block that makes it due, so it blocks nothing.
    r.live.lock().unwrap().grow_to(moved_at + window);
    let sent = r.send().expect("the send's own scan lets it go, and it builds");
    assert_eq!(sent.scan.released.iter().map(|x| x.was.clone()).collect::<Vec<_>>(), vec![first.clone()]);
    assert!(!first.exists() && sent.offered == Offered::Accepted);

    // R18, `abandon`.
    r.refuse("RootNotInWindow");
    assert!(matches!(r.send(), Err(route::SendStop::Refused { .. })));
    let (second, _) = refused_wire(&r);
    r.live.lock().unwrap().refuse = None;
    assert_send_is_stopped_by(&mut r, &second, Hold::RootCurrent);
    route::abandon(&second, &r.outbox).unwrap();
    r.send().expect("abandoned blocks nothing");

    // R18, mined in a checked block. The scan of the next send is the first to show it, so that one says so (T9); the one after builds.
    r.refuse("RootNotInWindow");
    r.live.lock().unwrap().mine_what_it_refuses = true;
    assert!(matches!(r.send(), Err(route::SendStop::Refused { .. })));
    let (third, wire) = refused_wire(&r);
    r.live.lock().unwrap().refuse = None;
    let stop = r.send().unwrap_err();
    assert!(matches!(&stop, route::SendStop::Before(m) if m.contains("this send's own scan is the first to show that")), "{stop:?}");
    assert!(matches!(r.hold(&wire), Hold::Mined { .. }));
    r.send().expect("a payment the scan records as mined stops nothing");
    assert!(third.is_file() && r.nullifier_held(&wire), "it stays in refused/, its coin held");

    // A refused payment with no anchor record (an older version, another wallet file) stops `send` however far the chain goes.
    let mut old_rig = rig("second-old", 2, BASE);
    let mut unknown = vec![0x11u8; wallet::send::wire_size()];
    unknown[32..64].copy_from_slice(&[0x07; 32]);
    std::fs::create_dir_all(old_rig.outbox.join("refused")).unwrap();
    let old = route::outbox_file(&old_rig.outbox.join("refused"), &unknown);
    std::fs::write(&old, &unknown).unwrap();
    assert_send_is_stopped_by(&mut old_rig, &old, Hold::NoAnchor);
    assert!(old_rig.scan_to(BASE + 2 * window).is_empty());
    assert_send_is_stopped_by(&mut old_rig, &old, Hold::NoAnchor);
    route::abandon(&old, &old_rig.outbox).unwrap();
    old_rig.send().expect("and builds once it is let go");
}

/// ⭐ **Row R19.** A refused two-input (1,593 B, the first payment the CLI always makes) payment is judged by its own epoch field, at its own offset: held with both nullifiers while its epoch stands,
/// and both let go at once where it has passed.
#[test]
fn story_21_10_a_refused_two_input_payment_is_judged_by_its_own_epoch() {
    use wallet::pair_pay::{OFF2_NULLIFIER_A, OFF2_NULLIFIER_B, WIRE_LEN_TWO_FIRST};
    let height = wallet::store::ROLLBACK_CAP + 2 * agc_constants::agc_blocks_per_epoch(Network::LocalNet);
    // At the epoch the next block is in, a 1,000-coin note has decayed to under half: 700 needs two. At epoch 0 nothing is owed, and 1,500 needs two.
    let (now, at_epoch_0) = (700 * COIN, 1_500 * COIN);
    let nullifiers = |wire: &[u8]| -> Vec<Field> {
        [OFF2_NULLIFIER_A, OFF2_NULLIFIER_B].iter().map(|&at| wire[at..at + 32].try_into().unwrap()).collect()
    };
    let mut r = rig("two-input", 2, height);
    r.refuse("RootNotInWindow");
    let stop = r.send_of(now, None).unwrap_err();
    assert!(matches!(stop, route::SendStop::Refused { passed_epoch: None, .. }), "{stop:?}");
    let (file, wire) = refused_wire(&r);
    assert_eq!(wire.len(), WIRE_LEN_TWO_FIRST, "control: two inputs, and a fresh payer's first payment carries the handshake");
    let mut held = route::pending_nullifiers(&r.outbox, Some(&r.store.local_key().unwrap())).unwrap();
    let mut want = nullifiers(&wire);
    held.sort();
    want.sort();
    assert_eq!(held, want, "both coins are held");
    assert!(r.spendable().is_empty());

    route::abandon(&file, &r.outbox).unwrap();
    let stop = r.send_of(at_epoch_0, Some(0)).unwrap_err();
    let route::SendStop::Refused { passed_epoch: Some(0), kept, .. } = &stop else { panic!("{stop:?}") };
    assert_eq!(common::plain_payment(kept).len(), WIRE_LEN_TWO_FIRST);
    assert!(r.files("abandoned").contains(kept) && r.files("refused").is_empty() && r.files("").is_empty());
    assert!(route::pending_nullifiers(&r.outbox, Some(&r.store.local_key().unwrap())).unwrap().is_empty(), "both are let go");
    assert_eq!(r.spendable().len(), 2);
}

/// ⭐ **Row R20.** A node refuses a sweep: the file is in `refused/`, its coin stays held and the next sweep takes the other one. A refused payment does not
/// stop `sweep` (it pays only the wallet itself); it stops `send` (decision d).
#[test]
fn story_21_10_a_refused_sweep_holds_its_note() {
    let mut r = rig("sweep", 0, 0);
    let entropy = r.store.entropy().unwrap();
    for i in [11u64, 12] {
        let c = from_u64(i);
        let pk = Keys::award_pk(&entropy, agc_constants::Network::LocalNet, &c, &mut r.h).unwrap();
        r.store.record_award(&c, &pk).unwrap();
        r.live.lock().unwrap().push_note(pk);
    }
    r.live.lock().unwrap().grow_to(BASE);
    let transport = GrpcTransport::new(&r.node).unwrap().with_network(Network::LocalNet);
    let sweep = |r: &mut Rig| route::sweep_through_node(&mut r.store, &mut r.h, &r.keys, &r.node, &transport, Network::LocalNet, None, &r.outbox, &common::prover());
    r.refuse("RootNotInWindow");
    let stop = sweep(&mut r).unwrap_err();
    assert!(matches!(stop, route::SendStop::Refused { passed_epoch: None, .. }), "{stop:?}");
    let (file, wire) = refused_wire(&r);
    assert!(r.files("").is_empty() && r.nullifier_held(&wire));
    assert_eq!(route::unspent_award_notes(&r.store, &mut r.h, &r.outbox).unwrap().len(), 1, "of the two, the refused one is not offered");
    r.live.lock().unwrap().refuse = None;
    assert!(matches!(r.send(), Err(route::SendStop::RefusedHeld { kept, .. }) if kept == file), "`send` is stopped");
    let next = sweep(&mut r).expect("`sweep` is not");
    assert_ne!(common::plain_payment(&next.path)[32..64], wire[32..64], "the other coin");
    assert!(matches!(sweep(&mut r), Err(route::SendStop::Before(m)) if m.contains("award")), "and then there is none to take");
    assert!(file.is_file() && r.nullifier_held(&wire));
    // Row R21 for `sweep`: its own scan reaches the block that makes the refused sweep due, lets it go, says so, and takes that coin.
    r.live.lock().unwrap().grow_to(BASE + 1 + wallet::route::RELEASE_WAIT);
    let again = sweep(&mut r).expect("the sweep's own scan lets the refused one go");
    assert_eq!(again.scan.released.iter().map(|x| x.was.clone()).collect::<Vec<_>>(), vec![file.clone()]);
    assert!(!file.exists());
    assert_eq!(common::plain_payment(&again.path)[32..64], wire[32..64], "the coin that was held");
}

/// A `send` that lets one payment go in its own scan and then stops for another says what it let go.
#[test]
fn story_21_10_a_send_that_stops_says_what_it_let_go() {
    let window = wallet::route::RELEASE_WAIT;
    let mut r = rig("stop-says", 2, BASE);
    r.refuse("RootNotInWindow");
    r.send().unwrap_err();
    let (anchored, _) = refused_wire(&r);
    // Another refused payment with no anchor record, which the window never lets go.
    let mut unknown = vec![0x11u8; wallet::send::wire_size()];
    unknown[32..64].copy_from_slice(&[0x07; 32]);
    let old = route::outbox_file(&r.outbox.join("refused"), &unknown);
    std::fs::write(&old, &unknown).unwrap();
    r.live.lock().unwrap().refuse = None;
    r.live.lock().unwrap().grow_to(BASE + 1 + window);
    let stop = r.send().unwrap_err();
    assert!(matches!(&stop, route::SendStop::RefusedHeld { kept, .. } if *kept == old), "{stop:?}");
    assert!(!anchored.exists());
    let said = stop.to_string();
    assert!(said.contains("This wallet let go of a refused payment") && said.contains(&anchored.display().to_string()), "{said}");
}

/// Kills `delete match arm RouteError::Scan(f) in scan_stopped`. A payment was recorded as mined; the node's chain is reorganised below it, and the next
/// send's scan breaks after it has undone that record. The stop says so, before why it stopped: the next scan finds nothing left to undo and stays silent,
/// so this is the only time the user can hear of it.
#[test]
fn a_scan_that_breaks_says_what_it_had_already_undone() {
    let mut r = rig("broken-scan", 3, BASE);
    r.send().expect("the node takes the payment");
    let wire = r.live.lock().unwrap().submits[0].clone();
    r.live.lock().unwrap().mine(&wire);
    r.scan_to(BASE + 3);
    // The chain is reorganised below the payment's block, and the node stops answering in the middle of the scan.
    {
        let mut live = r.live.lock().unwrap();
        live.fork_above(BASE);
        live.grow_to(BASE + 5);
        live.fail_encrypted = true;
    }
    let stop = r.send().unwrap_err();
    assert!(matches!(&stop, route::SendStop::Before(_)), "{stop:?}");
    let said = stop.to_string();
    let undone = said.find(&format!("was recorded as included in block {}. That record is undone", BASE + 1)).unwrap_or_else(|| panic!("{said}"));
    assert!(said.find("the node could not be scanned").is_some_and(|why| undone < why), "{said}");
    assert_eq!(r.live.lock().unwrap().submits.len(), 1, "nothing more was offered");
    // The scan that works again has nothing to undo, so it does not say it.
    r.live.lock().unwrap().fail_encrypted = false;
    let report = route::scan_node(&r.node, Network::LocalNet, &mut r.store, &r.keys, &mut r.h).unwrap();
    assert!(report.undone.is_empty(), "{:?}", report.undone);
}

/// The release at once whose move fails: the payment's epoch has passed, but `abandoned/` cannot take the file. It stays in `refused/`, its coin held, the
/// failure is said, and nothing says it was let go.
#[test]
fn story_21_10_a_passed_epoch_whose_move_fails_keeps_the_hold() {
    let height = wallet::store::ROLLBACK_CAP + 2 * agc_constants::agc_blocks_per_epoch(Network::LocalNet);
    let mut r = rig("epoch-stuck", 2, height);
    use std::os::unix::fs::PermissionsExt;
    let abandoned = r.outbox.join("abandoned");
    std::fs::create_dir_all(&abandoned).unwrap();
    let mode = |m| std::fs::set_permissions(&abandoned, std::fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    if std::fs::write(abandoned.join("probe"), b"").is_ok() {
        // Running with privileges that ignore the mode: the failure cannot be staged here.
        mode(0o755);
        return;
    }
    r.refuse("RootNotInWindow");
    let stop = r.send_at(Some(0)).unwrap_err();
    mode(0o755);
    assert!(matches!(&stop, route::SendStop::Refused { passed_epoch: None, not_moved: Some(_), .. }), "{stop:?}");
    let (_, wire) = refused_wire(&r);
    assert!(r.nullifier_held(&wire) && r.spendable().len() == 1);
    let said = stop.to_string();
    assert!(said.contains("could not move") && !said.contains("let it go at once"), "{said}");
}

// ---------------------------------------------------------------------------------------------------------------------------------------------------------
// Story 21.17 (D-835): killing tests for survivors of the mutation run of `route.rs` (`wallet/scripts/wallet_mutants.py`).

/// Kills `replace match guard r.fact == Fact::Superseded with true` / `with false` and `replace == with != in release_due`: a released payment names the block of the
/// scan's record only when the record is "superseded" (a block listed its coin spent and held neither output); a payment with no record names none.
#[test]
fn story_21_17_a_released_payment_names_the_block_that_spent_its_coin_without_it() {
    let window = wallet::route::RELEASE_WAIT;
    // The plain case: nobody spent the coin; nothing is named.
    let mut r = rig("s21-17-plain", 2, BASE);
    r.refuse("RootNotInWindow");
    r.send().unwrap_err();
    let moved_at = BASE + 1;
    assert!(r.scan_to(moved_at).is_empty());
    let released = r.scan_to(moved_at + window);
    assert_eq!(released.len(), 1, "{released:?}");
    assert_eq!(released[0].spent_elsewhere, None);

    // The coin was spent by a block that holds none of the payment's outputs (a different payment of the same coin).
    let mut r = rig("s21-17-elsewhere", 2, BASE);
    r.refuse("RootNotInWindow");
    r.send().unwrap_err();
    let (_file, wire) = refused_wire(&r);
    let nullifier: Field = wire[32..64].try_into().unwrap();
    // Another payment of the same coin: the same nullifier, two outputs of its own.
    let mut other = wire.clone();
    other[wallet::pair_pay::OFF_OUT0..wallet::pair_pay::OFF_OUT0 + 32].copy_from_slice(&from_u64(7_777));
    other[wallet::pair_pay::OFF_OUT1..wallet::pair_pay::OFF_OUT1 + 32].copy_from_slice(&from_u64(7_778));
    assert_eq!(&other[32..64], &nullifier[..]);
    r.live.lock().unwrap().mine(&other);
    let spent_at = BASE + 1;
    assert!(r.scan_to(spent_at).is_empty());
    let moved_at = spent_at + 1;
    assert!(r.scan_to(moved_at).is_empty());
    let record = r.store.payment_record(&wallet::inclusion::PaymentKey::of(&wire).unwrap()).expect("the scan recorded the spend");
    assert_eq!((record.fact, record.height), (wallet::inclusion::Fact::Superseded, spent_at));
    let released = r.scan_to(moved_at + window);
    assert_eq!(released.len(), 1, "{released:?}");
    assert_eq!(released[0].spent_elsewhere, Some(spent_at), "{:?}", released[0]);
}

/// Kills `replace Offered::settles -> bool with true`: only the node taking the bytes, or saying it already has these bytes, settles an unanswered offer.
#[test]
fn story_21_17_only_taking_or_having_these_bytes_settles_an_offer() {
    use route::Offered::*;
    for settles in [Accepted, AlreadyPending, AlreadyIncluded { height: 4 }] {
        assert!(settles.settles(), "{settles:?}");
    }
    for unsettled in [PendingOther, PendingUnattributed, SpentByOther { height: 4 }, IncludedUnattributed { height: 4 }] {
        assert!(!unsettled.settles(), "{unsettled:?}");
    }
}

/// Kills `replace same_dir -> bool with true`: a payment file in a directory that is not this wallet's outbox, nor its `refused/` or `abandoned/`, is nowhere.
#[test]
fn story_21_17_a_payment_beside_another_wallet_is_elsewhere() {
    use route::Place;
    let base = std::env::temp_dir().join(format!("agc-s21-17-place-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let outbox = base.join("outbox");
    for d in ["", "refused", "abandoned"] {
        std::fs::create_dir_all(outbox.join(d)).unwrap();
    }
    let other = base.join("other");
    std::fs::create_dir_all(&other).unwrap();
    let file = |dir: &std::path::Path| {
        let f = dir.join("a.agcpay");
        std::fs::write(&f, b"x").unwrap();
        f
    };
    assert_eq!(route::place_of(&file(&outbox), &outbox), Place::Outbox { unanswered: false });
    assert_eq!(route::place_of(&file(&outbox.join("refused")), &outbox), Place::Refused);
    assert_eq!(route::place_of(&file(&outbox.join("abandoned")), &outbox), Place::Abandoned);
    assert_eq!(route::place_of(&file(&other), &outbox), Place::Elsewhere);
}

/// Kills the two `replace != with == in offer_file`: a file of any payment size (751, 793, 1,551 or 1,593 B) is offered, and one byte either side of each is not a payment.
#[test]
fn story_21_17_a_file_of_either_payment_size_is_offered_and_no_other_size() {
    let dir = std::env::temp_dir().join(format!("agc-route-21-17-sizes-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    use wallet::pair_pay::{WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST};
    let cases: Vec<(usize, bool)> = [WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST].into_iter().flat_map(|n| [(n - 1, false), (n, true), (n + 1, false)]).collect();
    for (len, is_payment) in cases {
        let (pool, log) = (Arc::new(Mutex::new(Pool::Empty)), Arc::new(Mutex::new(Vec::new())));
        let t = GrpcTransport::scripted(node(pool, log.clone(), false, None));
        let f = dir.join(format!("{len}.agcpay"));
        let mut bytes = vec![0u8; len];
        bytes[32] = 1;
        std::fs::write(&f, &bytes).unwrap();
        let answer = route::offer_file(&f, &t, None);
        if is_payment {
            assert_eq!(answer.expect("a payment's size"), Offered::Accepted, "{len}");
        } else {
            assert!(matches!(answer, Err(SubmitError::NotAPayment(_, n, _)) if n == len), "{len}: {answer:?}");
            assert!(log.lock().unwrap().is_empty(), "{len}: nothing is sent for a file that is no payment");
        }
    }
}

/// Kills `replace + with - in landing_epoch` and `replace + with *`: a payment lands in the block AFTER the last one scanned, and an override is taken as given.
#[test]
fn story_21_17_a_payment_lands_in_the_epoch_of_the_block_after_the_last_scanned() {
    let (_entropy, keys) = {
        let mut h = Hasher::new().unwrap();
        Keys::generate(Network::LocalNet, &mut h).unwrap()
    };
    let dir = std::env::temp_dir().join(format!("agc-route-21-17-epoch-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &[7u8; 16], Network::LocalNet, keys.address(), true).unwrap();
    // The last height whose next block starts a new epoch.
    let edge = (2..1_000u64).find(|h| wallet::view::epoch_of_height(Network::LocalNet, h + 1) != wallet::view::epoch_of_height(Network::LocalNet, *h)).expect("an epoch boundary");
    store.set_last_scanned_height(edge).unwrap();
    let next = wallet::view::epoch_of_height(Network::LocalNet, edge + 1);
    assert_eq!(route::landing_epoch(&store, Network::LocalNet, None), next);
    assert_ne!(next, wallet::view::epoch_of_height(Network::LocalNet, edge), "the boundary is real");
    assert_ne!(next, wallet::view::epoch_of_height(Network::LocalNet, edge - 1));
    assert_eq!(route::landing_epoch(&store, Network::LocalNet, Some(41)), 41);
}

/// Kills `replace + with - in send_through_node` (route.rs, the owed of a two-input payment): what the payment owes its city is what BOTH its notes owe.
#[test]
fn story_21_17_a_two_input_payment_owes_what_both_its_notes_owe() {
    use wallet::pair_pay::{OFF2_OWED_A, OFF2_OWED_B};
    let height = wallet::store::ROLLBACK_CAP + 2 * agc_constants::agc_blocks_per_epoch(Network::LocalNet);
    // At the epoch the next block is in, a 1,000-coin note has decayed to under half: 700 needs two (as in the refused two-input test).
    let mut r = rig("s21-17-owed", 2, height);
    let sent = r.send_of(700 * COIN, None).expect("the node takes it");
    assert!(sent.two_input, "control: two inputs");
    let wire = common::plain_payment(&sent.path);
    let le64 = |at: usize| u64::from_le_bytes(wire[at..at + 8].try_into().unwrap());
    let (a, b) = (le64(OFF2_OWED_A), le64(OFF2_OWED_B));
    assert!(a > 0 && b > 0, "both notes have aged: {a} and {b}");
    assert_eq!(sent.owed, a + b);
}

// ---- Story 22.9 (D-836, finding L8 c): the bytes of a payment never change, and a payment let go is said to be proved afresh ----------------------------

/// **No code path re-proves a payment that was offered.** A payment is built and offered by one command; `submit FILE` offers the file's bytes again, as they are, however
/// many blocks the wallet's tip has moved inside the 200-block window, and the file is never rewritten nor joined by another. A wallet that built a new proof against the
/// current root each time would show a node, by the root, that these offers came from one wallet at different times. Wrong behaviour this would let through: a re-proof
/// (new bytes in `submits`, a second file in the outbox) of a payment the node had already been offered.
#[test]
fn story_22_9_a_payment_the_node_was_offered_is_offered_again_as_the_same_bytes_and_never_proved_afresh() {
    let window = wallet::view::ROOT_WINDOW_LEN;
    let mut r = rig("22-9-same-bytes", 2, BASE);
    r.refuse(""); // no answer at all: the payment stays unanswered, its coin held
    let stop = r.send().unwrap_err();
    let route::SendStop::Unreachable { kept, .. } = stop else { panic!("{stop:?}") };
    // Story 22.14: the file is sealed under the wallet's key; the node is offered the wire inside it, and `submit` opens it with that key.
    let (raw, wire, key) = (std::fs::read(&kept).unwrap(), common::plain_payment(&kept), r.store.local_key().unwrap());
    let transport = GrpcTransport::new(&r.node).unwrap().with_network(Network::LocalNet);
    for _ in 0..2 {
        let _ = route::offer_file(&kept, &transport, Some(&key));
    }
    // The tip moves 150 blocks, inside the window: the wallet's scan lets nothing go, and the same bytes are offered again.
    assert!(r.scan_to(BASE + 150).is_empty());
    assert!(150 < window);
    let _ = route::offer_file(&kept, &transport, Some(&key));
    let submits = r.live.lock().unwrap().submits.clone();
    assert!(submits.len() >= 4, "the send's own offer and three more: {}", submits.len());
    assert!(submits.iter().all(|s| *s == wire), "every offer carries the file's bytes: no new proof, no new root");
    assert_eq!(r.files(""), vec![kept.clone()], "no second payment file appears in the outbox");
    assert_eq!(std::fs::read(&kept).unwrap(), raw, "the file's bytes never change");
}

/// **A payment let go says the next payment of its coin is proved afresh.** Past the window the wallet lets the file go (`abandoned/`, kept); the words of that say
/// the coin can be used again and that a new payment of it is proved afresh against the tree the wallet has now; and the next `send` builds exactly that, with a root
/// that differs from the let-go payment's, while the let-go file is not touched. Wrong behaviour this would let through: a let-go payment whose coin is silently
/// re-proved against the old root, or words that leave the user thinking the old bytes may still be sent.
#[test]
fn story_22_9_a_payment_let_go_says_the_next_send_proves_afresh_against_a_current_root() {
    use route::Hold;
    let window = wallet::route::RELEASE_WAIT;
    let mut r = rig("22-9-let-go", 2, BASE);
    r.refuse("");
    let stop = r.send().unwrap_err();
    let route::SendStop::Unreachable { kept, .. } = stop else { panic!("{stop:?}") };
    // Story 22.14: the file is sealed; its wire is what the hold and the root are read from, its raw bytes are what must not change.
    let (raw, wire) = (std::fs::read(&kept).unwrap(), common::plain_payment(&kept));
    let moved_at = BASE + 1;
    assert!(r.scan_to(moved_at).is_empty());
    assert_eq!(r.hold(&wire), Hold::Waiting { blocks: window });
    let released = r.scan_to(moved_at + window);
    assert_eq!(released.len(), 1, "{released:?}");
    let said = wallet::words::released(&released[0]);
    assert!(said.contains("Its coin can be used again.") && said.contains("proved afresh"), "{said}");
    assert_eq!(std::fs::read(&released[0].kept).unwrap(), raw, "the let-go payment is kept as it was");
    r.live.lock().unwrap().refuse = None;
    let again = r.send().expect("the coin is free, so send builds a new payment");
    let fresh = common::plain_payment(&again.path);
    assert_ne!(again.path, released[0].kept);
    assert_ne!(fresh[wallet::pair_pay::OFF_ROOT..wallet::pair_pay::OFF_ROOT + 32], wire[wallet::pair_pay::OFF_ROOT..wallet::pair_pay::OFF_ROOT + 32], "a new proof, against the root the wallet has now");
    assert_eq!(std::fs::read(&released[0].kept).unwrap(), raw, "the let-go file is not touched by the new payment");
}
