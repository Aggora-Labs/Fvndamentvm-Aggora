//! Story 24.7a (D-909), the wallet's tests of the cutover to the pair-key payment. `[CANDIDATE]`: nothing clears I-9.
//!
//! These build real payments through the wallet's builders with a STAND-IN prover (it reads the public inputs out of the witness and returns a zero proof of the right
//! length): what is tested is the WALLET's rules, which no proof enforces (the circuit binds neither output to a key, DW-2100). The real prover is exercised by
//! `tests/plonk.rs` and `tests/plonk2.rs`.
mod common;
#[path = "common/stub.rs"]
mod stub;

use std::cell::Cell;
use std::sync::{Arc, Mutex};

use prost::Message;
use wallet::hash::{from_u64, tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::pair::{open_change, PairAddress, PairOutput, TRAILER_LEN};
use wallet::pair_pay::{
    build_sweep_one, select_pair_excluding, spend_one, spend_two, statement_of_wire, statement_of_wire2, Dest, PairStatement, PairStatement2, WireRefusal, OFF_FLAG, OFF_NULLIFIER,
    OFF_ROOT, WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST,
};
use wallet::pair_state::{FoundBy, PairTx, Payee, Payer};
use wallet::plonk::prover::{PlonkProof, PlonkProve, Witness};
use wallet::send::{fee_for_size, select_note_excluding, Membership, PaymentRequest, SendError, TREE_DEPTH};
use wallet::store::{Kdf, Store};
use wallet::tree::NoteTree;

const COIN: u64 = 1_000_000_000;
const NET: agc_constants::Network = agc_constants::Network::LocalNet;

// ---- a stand-in prover ----------------------------------------------------------------------------------------------------------------------------

/// Returns the public inputs the witness names, in the circuit's order, and a zero proof; counts its calls.
struct StandIn {
    two: bool,
    calls: Cell<u32>,
}

impl StandIn {
    fn one() -> StandIn {
        StandIn { two: false, calls: Cell::new(0) }
    }
    fn two() -> StandIn {
        StandIn { two: true, calls: Cell::new(0) }
    }
}

fn word(v: &serde_json::Value) -> Field {
    let s = v.as_str().expect("a quoted number");
    let mut out = [0u8; 32];
    if let Some(h) = s.strip_prefix("0x") {
        for i in 0..32 {
            out[i] = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap();
        }
    } else {
        let n: u128 = s.parse().unwrap();
        out[16..].copy_from_slice(&n.to_be_bytes());
    }
    out
}

impl PlonkProve for StandIn {
    fn prove(&self, w: &Witness) -> Result<PlonkProof, SendError> {
        self.calls.set(self.calls.get() + 1);
        let v: serde_json::Value = serde_json::from_slice(w.as_bytes()).unwrap();
        let names: &[&str] = if self.two {
            &["root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"]
        } else {
            &["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"]
        };
        Ok(PlonkProof { proof: [0u8; 512], public_inputs: names.iter().map(|n| word(&v[*n])).collect() })
    }
}

// ---- a world: keys, notes in one tree -------------------------------------------------------------------------------------------------------------

struct World {
    h: Hasher,
    entropy: Vec<u8>,
    alice: Keys,
    bob: Keys,
    levels: Vec<Vec<Field>>,
    zero: Vec<Field>,
}

fn keys(h: &mut Hasher) -> (Vec<u8>, Keys) {
    let (entropy, keys) = Keys::generate(NET, h).unwrap();
    (entropy.to_vec(), keys)
}

fn world() -> World {
    let mut h = Hasher::new().unwrap();
    let (entropy, alice) = keys(&mut h);
    let (_, bob) = keys(&mut h);
    let mut zero = vec![[0u8; 32]];
    for l in 0..TREE_DEPTH {
        let z = zero[l];
        zero.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
    }
    World { h, entropy, alice, bob, levels: vec![], zero }
}

impl World {
    /// A note of `amount` paid to `pk` at leaf `leaf`, stamped `stamp`, with a blinding that is a function of `leaf`.
    fn note(&mut self, pk: Field, amount: u64, leaf: u64, stamp: u32) -> Note {
        let mut r = [0u8; 32];
        r[31] = 70 + leaf as u8;
        let mut n = Note::new(&mut self.h, pk, amount, r, stamp).unwrap();
        n.leaf_index = Some(leaf);
        n
    }

    /// Builds the tree over `notes` (leaf order) and keeps its levels.
    fn plant(&mut self, notes: &[Note]) {
        let mut levels = vec![notes.iter().map(|n| n.commitment).collect::<Vec<_>>()];
        for l in 0..TREE_DEPTH {
            let prev = levels[l].clone();
            let mut next = vec![];
            for i in (0..prev.len()).step_by(2) {
                let right = prev.get(i + 1).copied().unwrap_or(self.zero[l]);
                next.push(self.h.sponge(&[tag("AGC/v1/node"), prev[i], right]).unwrap());
            }
            levels.push(next);
        }
        self.levels = levels;
    }

    fn membership(&self, n: &Note) -> Option<Membership> {
        let mut idx = n.leaf_index? as usize;
        let index = idx as u64;
        let mut path = vec![];
        for l in 0..TREE_DEPTH {
            path.push(self.levels[l].get(idx ^ 1).copied().unwrap_or(self.zero[l]));
            idx >>= 1;
        }
        Some(Membership { root: self.levels[TREE_DEPTH][0], index, path })
    }
}

/// The payment's two outputs as the chain would show them to a scan: the carried bytes and the trailer, in the block's one transaction.
fn tx_of(out0: &PairOutput, out1: &PairOutput, trailer: Option<[u8; TRAILER_LEN]>, epoch: u32) -> PairTx {
    PairTx { epoch, trailer: trailer.map(|t| t.to_vec()), outputs: vec![out0.clone(), out1.clone()] }
}

fn tx_of_one(st: &PairStatement) -> PairTx {
    tx_of(&st.out0, &st.out1, st.trailer, st.epoch)
}

fn tx_of_two(st: &PairStatement2) -> PairTx {
    tx_of(&st.out0, &st.out1, st.trailer, st.epoch)
}

fn request(to: &PairAddress, amount: u64, epoch: u32) -> PaymentRequest {
    PaymentRequest { recipient: to.clone(), amount, city: 12345, epoch }
}

fn one_input(w: &mut World, note: &Note, sk: &Field, to: &PairAddress, amount: u64, epoch: u32, slot: usize) -> wallet::send::BuiltPayment {
    let fee = fee_for_size(wallet::pair_pay::one_input_len(true));
    let sel = select_note_excluding(std::slice::from_ref(note), epoch, amount, fee, &[]).unwrap();
    let m = w.membership(note).unwrap();
    let look = |_: &Note| Some(m.clone());
    spend_one(&mut w.h, &w.alice, &mut Payer::new(), note, sk, Dest::Pay(to), amount, &sel, 12345, epoch, &look, &StandIn::one(), slot).unwrap()
}

// ---- 1. key separation ------------------------------------------------------------------------------------------------------------------------------

/// D-909: **`sk` or `sk_C` alone opens no ciphertext and computes no nullifier of a change or sweep note.** The nullifier takes the note's blinding `r`, which only
/// the sealed ciphertext holds; the change and a sweep's output open only under the change secret, which is derived under its own label from the seed, never from
/// `sk`; and an award key opens a note of the address key to nothing, even given `r`.
#[test]
fn story_24_7a_key_separation_sk_alone_opens_nothing_and_names_no_spend() {
    let mut w = world();
    let sk = *w.alice.spend_key();
    let c = [0xC5u8; 32];
    let sk_c = Keys::award_secret(&w.entropy, NET, &c).unwrap();
    let award_pk = w.h.pk(&sk_c).unwrap();
    let alice_pk = w.alice.address().pk;
    let epoch = 20;

    // A payment to Bob out of a note of Alice's: the change is Alice's.
    let note = w.note(alice_pk, 900 * COIN, 0, 3);
    w.plant(std::slice::from_ref(&note));
    let bob = w.bob.pair_address().clone();
    let pay = one_input(&mut w, &note, &sk, &bob, 100 * COIN, epoch, 0);
    let st = pay.statement.clone();
    let change = if st.out0.commitment == pay.change_commitment { st.out0.clone() } else { st.out1.clone() };
    assert_eq!(change.commitment, pay.change_commitment);
    let real_nf = pay.change_note.nullifier(&mut w.h, &sk).unwrap();

    // (a) The real change secret opens it; `sk`, `sk_C`, the view key and the seed's own bytes, used AS a change secret, open nothing.
    let cs = *w.alice.pair_keys().change_secret();
    assert!(open_change(&mut w.h, &cs, &alice_pk, &change, epoch).unwrap().is_some(), "the change secret opens the change");
    for (name, wrong) in [("sk", sk), ("sk_C", *sk_c), ("ivk", {
        let mut b = [0u8; 32];
        b.copy_from_slice(w.alice.view_key());
        b
    })] {
        assert_ne!(wrong, cs, "{name} is not the change secret");
        assert!(open_change(&mut w.h, &wrong, &alice_pk, &change, epoch).unwrap().is_none(), "{name} opens no change");
    }
    // The change is not opened under another key either: a payee that holds `sk_C`'s key as an extra one finds nothing it is not owed.
    assert!(open_change(&mut w.h, &cs, &award_pk, &change, epoch).unwrap().is_none(), "the change is under the spent note's key, not an award key");

    // (b) `sk` and the commitment alone name no spend: the nullifier needs `r`. Every `r` an attacker can write down gives another nullifier.
    let c0 = pay.change_note.commitment;
    for guess in [[0u8; 32], c0, sk, pay.recipient_r, {
        let mut one = [0u8; 32];
        one[31] = 1;
        one
    }] {
        if guess != pay.change_note.r {
            assert_ne!(w.h.nullifier(&sk, &c0, &guess).unwrap(), real_nf, "a guessed r names the change's spend");
        }
    }
    assert_eq!(w.h.nullifier(&sk, &c0, &pay.change_note.r).unwrap(), real_nf, "and the true r does");

    // (c) A sweep: the award note's secret `sk_C` spends it, the output goes to Alice's own address key, sealed under the change secret.
    let award_note = w.note(award_pk, 500 * COIN, 1, 3);
    w.plant(&[note.clone(), award_note.clone()]);
    let m = w.membership(&award_note).unwrap();
    let look = |_: &Note| Some(m.clone());
    let sweep = build_sweep_one(&mut w.h, &w.alice, &award_note, &sk_c, epoch, 77, &look, &StandIn::one()).unwrap();
    assert_eq!(sweep.wire.len(), WIRE_LEN, "a sweep is a repeat-length payment: no handshake to oneself");
    let out_of_sweep = |s: &PairStatement, cm: &Field| if s.out0.commitment == *cm { s.out0.clone() } else { s.out1.clone() };
    let main = out_of_sweep(&sweep.statement, &sweep.recipient_commitment);
    assert!(open_change(&mut w.h, &cs, &alice_pk, &main, epoch).unwrap().is_some(), "the change secret opens the sweep's output");
    assert!(open_change(&mut w.h, &sk_c, &alice_pk, &main, epoch).unwrap().is_none(), "sk_C opens no ciphertext");
    assert!(open_change(&mut w.h, &sk, &alice_pk, &main, epoch).unwrap().is_none(), "sk opens no ciphertext");
    // The sweep's output belongs to the address key `pk`, so `sk_C` computes no nullifier of it, even given its blinding.
    let swept_value = sweep.paid.amount;
    let swept = Note { pk: alice_pk, amount: swept_value, r: sweep.recipient_r, stamp: epoch, commitment: sweep.recipient_commitment, leaf_index: None };
    assert_ne!(swept.nullifier(&mut w.h, &sk_c).unwrap(), swept.nullifier(&mut w.h, &sk).unwrap(), "sk_C names no spend of the sweep's output");
    assert_ne!(award_pk, alice_pk);
}

// ---- 2. the change is under the spent note's key ------------------------------------------------------------------------------------------------------

/// D-909, DW-2100: **the change is committed to the SPENT NOTE's own key, in both shapes and for award-key notes**, because the circuit binds neither output to a key.
#[test]
fn story_24_7a_change_is_under_the_spent_notes_key_in_both_shapes_and_for_award_key_notes() {
    let mut w = world();
    let sk = *w.alice.spend_key();
    let alice_pk = w.alice.address().pk;
    let c = [0x77u8; 32];
    let sk_c = Keys::award_secret(&w.entropy, NET, &c).unwrap();
    let award_pk = w.h.pk(&sk_c).unwrap();
    let epoch = 20;
    let bob = w.bob.pair_address().clone();

    // The notes: two of the address key's (for the two-input payment and for the one-input one), one of an award key's.
    let a = w.note(alice_pk, 300 * COIN, 0, 3);
    let b = w.note(alice_pk, 400 * COIN, 1, 4);
    let aw = w.note(award_pk, 900 * COIN, 2, 3);
    w.plant(&[a.clone(), b.clone(), aw.clone()]);

    // One input, and either slot for the main output: the change is under `a`'s key, in whichever slot it is.
    for slot in 0..2 {
        let p = one_input(&mut w, &a, &sk, &bob, 100 * COIN, epoch, slot);
        assert_eq!(p.change_note.pk, a.pk, "the change of a one-input payment is under the spent note's key (slot {slot})");
        let main_slot = if p.statement.out0.commitment == p.recipient_commitment { 0 } else { 1 };
        assert_eq!(main_slot, slot, "the recipient is in the slot asked for");
        let mut payee = Payee::new(w.alice.pair_keys().clone());
        let found = payee.process_block(&mut w.h, &[tx_of_one(&p.statement)], 5).unwrap();
        let f = found.iter().find(|f| f.by == FoundBy::Change).expect("the wallet finds its own change");
        assert_eq!((f.note.pk, f.note.amount, f.note.commitment), (a.pk, p.change_note.amount, p.change_commitment));
    }

    // Two inputs: both notes are the address key's, so the change is too.
    let fee = fee_for_size(wallet::pair_pay::two_input_len(true));
    let sel = select_pair_excluding(&[a.clone(), b.clone()], epoch, 500 * COIN, fee, &[award_pk]).unwrap();
    let ma = w.membership(&a).unwrap();
    let mb = w.membership(&b).unwrap();
    let look = |n: &Note| if n.commitment == a.commitment { Some(ma.clone()) } else { Some(mb.clone()) };
    let req = request(&bob, 500 * COIN, epoch);
    let two = spend_two(&mut w.h, &w.alice, &mut Payer::new(), &[a.clone(), b.clone()], &sel, &look, &req, &StandIn::two(), 1).unwrap();
    assert_eq!(two.change_note.pk, alice_pk, "the change of a two-input payment is under the spent notes' key");
    let mut payee = Payee::new(w.alice.pair_keys().clone());
    let found = payee.process_block(&mut w.h, &[tx_of_two(&two.statement)], 5).unwrap();
    assert!(found.iter().any(|f| f.by == FoundBy::Change && f.note.commitment == two.change_commitment && f.note.pk == alice_pk));

    // An award-key note: spent with `sk_C`, its change is under the AWARD key, and a payee that knows the award key finds it. One that does not, cannot.
    let p = one_input(&mut w, &aw, &sk_c, &bob, 100 * COIN, epoch, 0);
    assert_eq!(p.change_note.pk, award_pk, "the change of an award-key note stays under the award key");
    assert_ne!(p.change_note.pk, alice_pk);
    let tx = tx_of_one(&p.statement);
    let mut blind = Payee::new(w.alice.pair_keys().clone());
    assert!(blind.process_block(&mut w.h, std::slice::from_ref(&tx), 5).unwrap().iter().all(|f| f.by != FoundBy::Change), "without the award key the change is not found");
    let mut aware = Payee::new(w.alice.pair_keys().clone()).with_extra_pks([award_pk]);
    let found = aware.process_block(&mut w.h, std::slice::from_ref(&tx), 5).unwrap();
    let f = found.iter().find(|f| f.by == FoundBy::Change).expect("with its award key the wallet finds the change");
    assert_eq!((f.note.pk, f.note.amount), (award_pk, p.change_note.amount));
    // And the change, found, is spendable: its nullifier under `sk_C` is the one the wallet computes for the change note.
    assert_eq!(f.note.nullifier(&mut w.h, &sk_c).unwrap(), p.change_note.nullifier(&mut w.h, &sk_c).unwrap());
}

// ---- 3. pay, then scan --------------------------------------------------------------------------------------------------------------------------------

/// D-909: **a payment, then a scan, finds the change** (and the recipient finds the payment): the wallet reads the payment's bytes back from the wire the way a node
/// serves them (the carried ciphertexts, tags and trailer) and the amounts and blindings it finds are the ones it recorded.
#[test]
fn story_24_7a_a_payment_then_a_scan_finds_the_change() {
    let mut w = world();
    let sk = *w.alice.spend_key();
    let alice_pk = w.alice.address().pk;
    let epoch = 20;
    let bob = w.bob.pair_address().clone();
    let a = w.note(alice_pk, 300 * COIN, 0, 3);
    let b = w.note(alice_pk, 400 * COIN, 1, 4);
    w.plant(&[a.clone(), b.clone()]);

    // One input: a first payment (1,551 B), then the wire's own statement is what a scan reads.
    let p = one_input(&mut w, &a, &sk, &bob, 100 * COIN, epoch, 0);
    assert_eq!(p.wire.len(), WIRE_LEN_FIRST);
    let read = statement_of_wire(&p.wire).expect("the wallet's reader reads its own payment");
    assert_eq!(read, p.statement);
    let tx = tx_of_one(&read);
    let mut mine = Payee::new(w.alice.pair_keys().clone());
    let found = mine.process_block(&mut w.h, std::slice::from_ref(&tx), 9).unwrap();
    let chg = found.iter().find(|f| f.by == FoundBy::Change).expect("a scan finds the change");
    assert_eq!((chg.note.amount, chg.note.r, chg.note.commitment, chg.note.pk), (p.change_note.amount, p.change_r, p.change_commitment, alice_pk));
    assert!(found.iter().all(|f| f.note.commitment != p.recipient_commitment), "the sender does not find the recipient's output");
    let mut theirs = Payee::new(w.bob.pair_keys().clone());
    let found = theirs.process_block(&mut w.h, std::slice::from_ref(&tx), 9).unwrap();
    let got = found.iter().find(|f| matches!(f.by, FoundBy::Pair { counter: 0, .. })).expect("the recipient finds the payment through the handshake");
    assert_eq!((got.note.amount, got.note.commitment, got.note.pk), (100 * COIN, p.recipient_commitment, w.bob.address().pk));
    assert!(found.iter().all(|f| f.note.commitment != p.change_commitment), "the recipient does not find the change");

    // The change is a note the wallet can spend: it opens, and its nullifier is the one the wallet computes from what it found.
    assert!(chg.note.verify(&mut w.h).unwrap());
    assert_eq!(chg.note.nullifier(&mut w.h, &sk).unwrap(), p.change_note.nullifier(&mut w.h, &sk).unwrap());

    // Two inputs.
    let fee = fee_for_size(wallet::pair_pay::two_input_len(true));
    let sel = select_pair_excluding(&[a.clone(), b.clone()], epoch, 500 * COIN, fee, &[]).unwrap();
    let (ma, mb) = (w.membership(&a).unwrap(), w.membership(&b).unwrap());
    let look = |n: &Note| if n.commitment == a.commitment { Some(ma.clone()) } else { Some(mb.clone()) };
    let two = spend_two(&mut w.h, &w.alice, &mut Payer::new(), &[a.clone(), b.clone()], &sel, &look, &request(&bob, 500 * COIN, epoch), &StandIn::two(), 0).unwrap();
    assert_eq!(two.wire.len(), WIRE_LEN_TWO_FIRST);
    let read = statement_of_wire2(&two.wire).unwrap();
    assert_eq!(read, two.statement);
    let found = Payee::new(w.alice.pair_keys().clone()).process_block(&mut w.h, &[tx_of_two(&read)], 9).unwrap();
    let chg = found.iter().find(|f| f.by == FoundBy::Change).expect("a scan finds the change of a two-input payment");
    assert_eq!((chg.note.amount, chg.note.r), (two.change_note.amount, two.change_r));
    // The nullifiers are in the node's order (DW-2104), with each note's own tuple.
    assert!(two.nullifiers[0] < two.nullifiers[1]);
    assert_eq!(two.nullifiers, [read.nf_a, read.nf_b]);
    let (na, nb) = (a.nullifier(&mut w.h, &sk).unwrap(), b.nullifier(&mut w.h, &sk).unwrap());
    let mut sorted = [na, nb];
    sorted.sort();
    assert_eq!(two.nullifiers, sorted);
}

// ---- 4. a sweep ----------------------------------------------------------------------------------------------------------------------------------------------

/// D-909, DW-1833, DW-2101: **a sweep has a zero change (a wallet rule: the circuit does not make it) and no handshake to oneself.**
#[test]
fn story_24_7a_a_sweep_has_zero_change_and_no_self_handshake() {
    let mut w = world();
    let c = [0x42u8; 32];
    let sk_c = Keys::award_secret(&w.entropy, NET, &c).unwrap();
    let award_pk = w.h.pk(&sk_c).unwrap();
    let epoch = 20;
    let alice_pk = w.alice.address().pk;
    let aw = w.note(award_pk, 800 * COIN, 0, 3);
    w.plant(std::slice::from_ref(&aw));
    let m = w.membership(&aw).unwrap();
    let look = |_: &Note| Some(m.clone());
    let sweep = build_sweep_one(&mut w.h, &w.alice, &aw, &sk_c, epoch, 4242, &look, &StandIn::one()).unwrap();

    // No self-handshake: the payment is the repeat length, flag 0, and carries no trailer.
    assert_eq!(sweep.wire.len(), WIRE_LEN, "751 B, not 1,551 B");
    assert_eq!(sweep.wire[OFF_FLAG], 0, "flag 0");
    assert!(sweep.statement.trailer.is_none());
    assert_eq!(sweep.statement.fee, fee_for_size(WIRE_LEN), "the fee is the floor of the repeat length");
    // Zero change, as a wallet rule: its value is 0 and nobody holds the secret that opened it, so a scan finds only the sweep's own output.
    assert_eq!(sweep.change_note.amount, 0);
    let tx = tx_of_one(&sweep.statement);
    let found = Payee::new(w.alice.pair_keys().clone()).process_block(&mut w.h, std::slice::from_ref(&tx), 9).unwrap();
    assert_eq!(found.len(), 1, "one output found: the sweep's own; the zero change is found by nobody");
    assert_eq!((found[0].note.pk, found[0].note.amount, found[0].note.commitment), (alice_pk, sweep.paid.amount, sweep.recipient_commitment));
    assert_eq!(found[0].note.amount, 800 * COIN - sweep.statement.owed - sweep.statement.fee, "everything but owed and the fee comes back");
    // Two sweeps' zero changes differ (a fresh throwaway secret and blinding each), so no equal pair of outputs marks a sweep.
    let again = build_sweep_one(&mut w.h, &w.alice, &aw, &sk_c, epoch, 4242, &look, &StandIn::one()).unwrap();
    assert_ne!(sweep.change_commitment, again.change_commitment);
    let tag_of = |s: &PairStatement, cm: &Field| if s.out0.commitment == *cm { s.out0.tag } else { s.out1.tag };
    assert_ne!(tag_of(&sweep.statement, &sweep.change_commitment), tag_of(&again.statement, &again.change_commitment));
}

// ---- 5. the id ----------------------------------------------------------------------------------------------------------------------------------------------

/// D-909, DW-2103, DW-2109: **the wallet's transaction id of the new layout is the node's.** The expected ids were produced by the node's own
/// `transaction_id_of_wire_bytes` and `two_input_transaction_id_of_wire_bytes` (`tari_core::validation::payment`) over `wire[i] = (7 i + 11) mod 256`, on LocalNet
/// (wire byte 41) and MainNet (165): the split is 512 bytes from the end, so a first payment's 800 B trailer is in the statement half.
#[test]
fn story_24_7a_the_wallet_id_of_the_new_layout_equals_the_nodes() {
    let wire = |len: usize| -> Vec<u8> { (0..len).map(|i| ((i * 7 + 11) % 256) as u8).collect() };
    let hex = |f: Field| f.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let local = [
        (751, false, "f573fa64615a1495b834e63e643fa1852848c82ae7719d88455a9d35adc882f0"),
        (1551, false, "8b906c954d0df5b4c85de3d42cae9cd4c7305fb9319f1de0e759b1b9677a8267"),
        (793, true, "8c5549d320c7d7b72f9d3e0c53d802bd84687ac31e08c78d83bcd1d5cc33a61b"),
        (1593, true, "a9c9d11a811b3cb0716218fc05e7d2be00339d53d1325d1506dbfea7a55acd49"),
    ];
    let main = [
        (751, false, "97c1c03a2c98bae52f355c329e70ae8670ca943ad994508bc17782d9e067a24e"),
        (1551, false, "dd504574d6007bbebc90c5a74cdeb2658813e7d3319b9f6fc859b63ff087b586"),
        (793, true, "6b7c7ebbad363dcda01edbb2f185e66cc4e0095bafff6e8bdc1aec55851e93aa"),
        (1593, true, "5eb9aee5acb65dd34830857aa71c2c273595a176b8c6e69496c0fc904ccdd384"),
    ];
    for (net, table) in [(41u8, local), (165u8, main)] {
        for (len, two, want) in table {
            let w = wire(len);
            let got = if two { wallet::evidence::two_input_transaction_id(net, &w) } else { wallet::evidence::transaction_id(net, &w) };
            assert_eq!(hex(got), want, "net {net}, {len} B, two-input {two}");
        }
    }
    // Every byte of a first payment's trailer is in the id, and so is the proof: the id splits 512 B from the end, not at a fixed offset from the front.
    let base = wire(1551);
    let id = wallet::evidence::transaction_id(41, &base);
    for at in [239usize, 240, 700, 1038, 1039, 1500, 1550] {
        let mut changed = base.clone();
        changed[at] ^= 1;
        assert_ne!(wallet::evidence::transaction_id(41, &changed), id, "byte {at}");
    }
    // The four lengths give four shapes the wallet's own reader knows.
    for (len, shape, first) in [(751, wallet::pair_pay::Shape::One, false), (1551, wallet::pair_pay::Shape::One, true), (793, wallet::pair_pay::Shape::Two, false), (1593, wallet::pair_pay::Shape::Two, true)] {
        assert_eq!(wallet::pair_pay::shape_of_len(len), Some((shape, first)));
    }
    assert_eq!(wallet::pair_pay::shape_of_len(778), None);
    assert_eq!(wallet::pair_pay::shape_of_len(822), None);
}

// ---- 6. the writer refuses what the node refuses -----------------------------------------------------------------------------------------------------

/// D-909, DW-2110: **the writer refuses what the node refuses, before it proves**: a field at or above the BN254 modulus, two equal outputs, equal nullifiers and
/// nullifiers not strictly ascending. And the wallet's reader refuses the same on the bytes (the node's decode, DW-2103).
#[test]
fn story_24_7a_the_writer_refuses_what_the_node_refuses() {
    let mut w = world();
    let sk = *w.alice.spend_key();
    let a = w.note(w.alice.address().pk, 300 * COIN, 0, 3);
    let b = w.note(w.alice.address().pk, 400 * COIN, 1, 4);
    w.plant(&[a.clone(), b.clone()]);
    let bob = w.bob.pair_address().clone();
    let p = one_input(&mut w, &a, &sk, &bob, 100 * COIN, 20, 0);
    let good = p.statement.clone();
    assert!(good.words().is_ok() && good.wire(&[0u8; 512]).is_ok());

    // A field at or above the modulus, in each field the node checks: refused by `words`, `wire` and `witness`, by name.
    let modulus = wallet::pair_pay::BN254_FR_MODULUS_BE;
    for (name, mutate) in [
        ("root", (|s: &mut PairStatement, f: Field| s.root = f) as fn(&mut PairStatement, Field)),
        ("nullifier", |s, f| s.nullifier = f),
        ("out0", |s, f| s.out0.commitment = f),
        ("out1", |s, f| s.out1.commitment = f),
    ] {
        for bad in [modulus, [0xFF; 32]] {
            let mut s = good.clone();
            mutate(&mut s, bad);
            assert_eq!(s.words().unwrap_err(), wallet::pair_pay::PairPayError::NonCanonicalField(name), "{name} at the modulus");
            assert!(matches!(s.wire(&[0u8; 512]), Err(wallet::pair_pay::PairPayError::NonCanonicalField(n)) if n == name));
        }
    }
    // Two equal output commitments.
    let mut s = good.clone();
    s.out1.commitment = s.out0.commitment;
    assert_eq!(s.words().unwrap_err(), wallet::pair_pay::PairPayError::EqualOutputs);
    assert_eq!(s.wire(&[0u8; 512]).unwrap_err(), wallet::pair_pay::PairPayError::EqualOutputs);
    // A proof of the wrong length.
    assert!(matches!(good.wire(&[0u8; 511]), Err(wallet::pair_pay::PairPayError::ProofLength(511))));

    // Two inputs: equal nullifiers, and nullifiers in descending order, are refused; and so is a noncanonical nullifier.
    let fee = fee_for_size(wallet::pair_pay::two_input_len(true));
    let sel = select_pair_excluding(&[a.clone(), b.clone()], 20, 500 * COIN, fee, &[]).unwrap();
    let (ma, mb) = (w.membership(&a).unwrap(), w.membership(&b).unwrap());
    let look = |n: &Note| if n.commitment == a.commitment { Some(ma.clone()) } else { Some(mb.clone()) };
    let two = spend_two(&mut w.h, &w.alice, &mut Payer::new(), &[a.clone(), b.clone()], &sel, &look, &request(&bob, 500 * COIN, 20), &StandIn::two(), 0).unwrap();
    let good2 = two.statement.clone();
    assert!(good2.words().is_ok() && good2.wire(&[0u8; 512]).is_ok());
    let mut s = good2.clone();
    s.nf_b = s.nf_a;
    assert_eq!(s.words().unwrap_err(), wallet::pair_pay::PairPayError::NullifiersNotAscending, "equal nullifiers");
    let mut s = good2.clone();
    std::mem::swap(&mut s.nf_a, &mut s.nf_b);
    assert_eq!(s.wire(&[0u8; 512]).unwrap_err(), wallet::pair_pay::PairPayError::NullifiersNotAscending, "descending nullifiers");
    let mut s = good2.clone();
    s.nf_b = [0xFF; 32];
    assert_eq!(s.words().unwrap_err(), wallet::pair_pay::PairPayError::NonCanonicalField("nf_b"));
    let mut s = good2.clone();
    s.root = modulus;
    assert_eq!(s.words().unwrap_err(), wallet::pair_pay::PairPayError::NonCanonicalField("root"));

    // The reader, on the bytes of a payment: byte 0 above 0x30 (a root at or above the modulus), a flag that is not 0 or 1, a length that is none of the four.
    let wire = good.wire(&[0u8; 512]).unwrap();
    assert!(matches!(statement_of_wire(&wire[..wire.len() - 1]), Err(WireRefusal::Length(_))));
    let mut bad = wire.clone();
    bad[OFF_ROOT] = 0x31;
    assert!(matches!(statement_of_wire(&bad), Err(WireRefusal::ReservedRange(0x31))));
    let mut bad = wire.clone();
    bad[OFF_FLAG] = 2;
    assert!(matches!(statement_of_wire(&bad), Err(WireRefusal::BadFlag(2))));
    let mut bad = wire.clone();
    bad[OFF_NULLIFIER] = 0x30;
    bad[OFF_NULLIFIER + 1..OFF_NULLIFIER + 32].fill(0xFF);
    assert!(matches!(statement_of_wire(&bad), Err(WireRefusal::NonCanonicalField(_))), "a nullifier at or above the modulus");
    let two_wire = good2.wire(&[0u8; 512]).unwrap();
    assert_eq!(two_wire.len(), WIRE_LEN_TWO_FIRST);
    let mut swapped = two_wire.clone();
    let (na, nb) = (wallet::pair_pay::OFF2_NULLIFIER_A, wallet::pair_pay::OFF2_NULLIFIER_B);
    let first: Vec<u8> = swapped[na..na + 32].to_vec();
    let second: Vec<u8> = swapped[nb..nb + 32].to_vec();
    swapped[na..na + 32].copy_from_slice(&second);
    swapped[nb..nb + 32].copy_from_slice(&first);
    assert!(matches!(statement_of_wire2(&swapped), Err(WireRefusal::NullifiersNotCanonical)), "the reader holds a two-input payment to the strict order");
    assert!(WIRE_LEN < WIRE_LEN_FIRST && WIRE_LEN_TWO < WIRE_LEN_TWO_FIRST);
}

// ---- 7. the nullifier's known answer ------------------------------------------------------------------------------------------------------------------

/// D-909: **the nullifier's known answer is equal in Poseidon2, the wallet and the node** (this is the wallet's side). `nullifier(8, 9, 10) = 0x0add4e50...6aec`
/// (`circuits/plonk/REGISTRY.md`; the Go circuit's `TestStory247aTheNullifierKnownAnswerEqualsRusts`; `poseidon2/`'s own test): through the wallet's `Hasher`, through the
/// shared `agc_poseidon2::hash` with the nullifier's tag, and through `Note::nullifier`, which takes the note's own `r`.
#[test]
fn story_24_7a_the_nullifier_known_answer_is_equal_in_poseidon2_the_wallet_and_the_node() {
    const WANT: &str = "0x0add4e501f577f660ad4dd582597709fdb66b5e0b84db258b5796034fe336aec";
    let hex = |f: Field| format!("0x{}", f.iter().map(|b| format!("{b:02x}")).collect::<String>());
    let n = |x: u8| -> Field {
        let mut f = [0u8; 32];
        f[31] = x;
        f
    };
    let mut h = Hasher::new().unwrap();
    assert_eq!(hex(h.nullifier(&n(8), &n(9), &n(10)).unwrap()), WANT, "the wallet's Hasher");
    // The same sponge written out: H(TAG_NULLIFIER, sk, commitment, r) through the one Poseidon2 crate both sides call.
    assert_eq!(hex(agc_poseidon2::hash(&[tag("AGC/v1/nullifier"), n(8), n(9), n(10)]).unwrap()), WANT, "agc_poseidon2 over the four inputs");
    // The note's own method takes the note's `r`: a note with commitment 9 and r 10 under sk 8.
    let note = Note { pk: [0; 32], amount: 0, r: n(10), stamp: 0, commitment: n(9), leaf_index: None };
    assert_eq!(hex(note.nullifier(&mut h, &n(8)).unwrap()), WANT, "Note::nullifier");
    // The old two-input form is not it, and a different r is another nullifier.
    assert_ne!(hex(h.nullifier(&n(8), &n(9), &n(11)).unwrap()), WANT);
}

// ==== T5b (D-910): pass 1 in pages: the wallet's scan over a node that serves a block in pages ====================================================================

/// The pass-1 request and reply as the node speaks them since D-910 (`base_node.proto`): the stub's own `EncResp` has neither the cursor nor `next_cursor`.
#[derive(Clone, PartialEq, prost::Message)]
struct CursorMsg {
    #[prost(uint64, tag = "1")]
    height: u64,
    #[prost(uint32, tag = "2")]
    payment_index: u32,
}

#[derive(Clone, PartialEq, prost::Message)]
struct EncReq {
    #[prost(uint64, tag = "1")]
    start: u64,
    #[prost(uint64, tag = "2")]
    end: u64,
    #[prost(message, optional, tag = "3")]
    cursor: Option<CursorMsg>,
}

#[derive(Clone, PartialEq, prost::Message)]
struct EncRespPaged {
    #[prost(uint64, tag = "1")]
    tip_height: u64,
    #[prost(bytes = "vec", tag = "2")]
    tip_hash: Vec<u8>,
    #[prost(uint64, tag = "3")]
    max_range: u64,
    #[prost(message, repeated, tag = "5")]
    blocks: Vec<stub::EncBlock>,
    #[prost(uint64, tag = "6")]
    next_height: u64,
    #[prost(message, optional, tag = "7")]
    next_cursor: Option<CursorMsg>,
    #[prost(uint64, tag = "8")]
    max_answer_bytes: u64,
}

/// One payment as a block holds it: the first output's trailer, the two tags, commitments and ciphertexts, and the nullifier.
#[derive(Clone)]
struct Pay {
    trailer: Vec<u8>,
    tags: [[u8; 4]; 2],
    outs: [Field; 2],
    cts: [Vec<u8>; 2],
    nullifier: Field,
}

impl Pay {
    /// A payment of nobody's of this wallet: distinct fields, a trailer that is no key.
    fn stranger(seed: u64) -> Pay {
        let mut trailer = vec![0xC0; TRAILER_LEN];
        trailer[..8].copy_from_slice(&seed.to_be_bytes());
        Pay {
            trailer,
            tags: [(seed as u32).to_be_bytes(), (!(seed as u32)).to_be_bytes()],
            outs: [from_u64(1_000_000_000 + 2 * seed), from_u64(1_000_000_000 + 2 * seed + 1)],
            cts: [vec![0xAA; 40], vec![0xBB; 40]],
            nullifier: from_u64(2_000_000_000 + seed),
        }
    }

    /// The payment a real wire holds (the shape a mined block publishes).
    fn of_wire(wire: &[u8]) -> Pay {
        use wallet::pair_pay::{shape_of_len, Shape, OFF2_CT0, OFF2_CT1, OFF2_NULLIFIER_A, OFF2_OUT0, OFF2_OUT1, OFF2_TAG0, OFF2_TAG1, OFF2_TRAILER, OFF_CT0, OFF_CT1, OFF_OUT0, OFF_OUT1, OFF_TAG0, OFF_TAG1, OFF_TRAILER};
        let field = |at: usize| -> Field { wire[at..at + 32].try_into().unwrap() };
        let (shape, first) = shape_of_len(wire.len()).expect("a payment's length");
        assert!(first, "a first payment");
        let (o0, o1, c0, t0, c1, t1, tr, nf) = match shape {
            Shape::One => (OFF_OUT0, OFF_OUT1, OFF_CT0, OFF_TAG0, OFF_CT1, OFF_TAG1, OFF_TRAILER, OFF_NULLIFIER),
            Shape::Two => (OFF2_OUT0, OFF2_OUT1, OFF2_CT0, OFF2_TAG0, OFF2_CT1, OFF2_TAG1, OFF2_TRAILER, OFF2_NULLIFIER_A),
        };
        Pay {
            trailer: wire[tr..tr + TRAILER_LEN].to_vec(),
            tags: [wire[t0..t0 + 4].try_into().unwrap(), wire[t1..t1 + 4].try_into().unwrap()],
            outs: [field(o0), field(o1)],
            cts: [wire[c0..c0 + 40].to_vec(), wire[c1..c1 + 40].to_vec()],
            nullifier: field(nf),
        }
    }
}

/// How the node under test misbehaves.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Lie {
    /// Honest.
    None,
    /// The request to go on from payment `K` (the second page) is answered with the page after it, and a cursor that is consistent with that: a page dropped.
    DropAPage,
    /// From the second page on, the block has another hash: a reorg between two pages that never settles.
    ChangeTheBlock,
}

/// A node whose blocks each hold the payments given, served in pages of `per_page` payments (an honest node's rule is bytes; this one's is a count that keeps a
/// page under the bound, which the node asserts for every page it sends).
struct Live {
    h: Hasher,
    tree: NoteTree,
    leaves: u64,
    blocks: Vec<Blk>,
    per_page: usize,
    lie: Lie,
    /// The largest page the node sent, encoded, and how many it sent.
    biggest: usize,
    pages: usize,
}

struct Blk {
    first_index: u64,
    public: Vec<Note>,
    pays: Vec<Pay>,
    hash: Field,
    root: Field,
}

impl Live {
    fn new(per_page: usize) -> Live {
        let mut h = Hasher::new().unwrap();
        let tree = NoteTree::seeded(&mut h, &agc_constants::agc_network_leaf(NET)).unwrap();
        Live { h, tree, leaves: 1, blocks: vec![], per_page, lie: Lie::None, biggest: 0, pages: 0 }
    }

    fn push(&mut self, public: Vec<Note>, pays: Vec<Pay>) {
        let height = self.blocks.len() as u64 + 1;
        let first_index = self.leaves;
        let leaves: Vec<Field> = public.iter().map(|n| n.commitment).chain(pays.iter().flat_map(|p| p.outs)).collect();
        self.tree.apply_block(&mut self.h, height, first_index, &leaves, &[]).unwrap();
        self.leaves += leaves.len() as u64;
        let root = self.tree.root(&mut self.h).unwrap();
        let hash = self.h.sponge(&[from_u64(0xB10C), from_u64(height)]).unwrap();
        self.blocks.push(Blk { first_index, public, pays, hash, root });
    }

    /// A block with one public note, of nobody's of this wallet.
    fn push_note(&mut self) {
        let height = self.blocks.len() as u64 + 1;
        let note = Note::new(&mut self.h, from_u64(77), 1_000 * COIN, from_u64(500 + height), 0).unwrap();
        let note = Note { leaf_index: Some(self.leaves), ..note };
        self.push(vec![note], vec![]);
    }

    fn hash_at(&self, height: u64) -> Vec<u8> {
        if height == 0 { wallet::chain::genesis_id(NET).to_vec() } else { self.blocks[height as usize - 1].hash.to_vec() }
    }

    fn enc_block(&self, k: u64, from: usize, to: usize, hash_tweak: u8) -> stub::EncBlock {
        let b = &self.blocks[k as usize - 1];
        let lead = b.public.len() as u32;
        let mut hash = self.hash_at(k);
        hash[0] ^= hash_tweak;
        stub::EncBlock {
            height: k,
            hash,
            first_index: b.first_index,
            output_count: lead + 2 * b.pays.len() as u32,
            outputs: (from..to)
                .flat_map(|j| {
                    let p = &b.pays[j];
                    [
                        stub::EncOut { offset: lead + 2 * j as u32, tag: u32::from_be_bytes(p.tags[0]), trailer: p.trailer.clone() },
                        stub::EncOut { offset: lead + 2 * j as u32 + 1, tag: u32::from_be_bytes(p.tags[1]), trailer: vec![] },
                    ]
                })
                .collect(),
            nullifiers: (from..to).map(|j| b.pays[j].nullifier.to_vec()).collect(),
        }
    }

    /// The pass-1 page: payments from the cursor (or the range's first block), across blocks, `per_page` of them, ending inside a block when the count falls there.
    fn encrypted(&mut self, r: EncReq) -> EncRespPaged {
        let tip = self.blocks.len() as u64;
        let (mut height, mut from) = (r.start, r.cursor.as_ref().map_or(0, |c| c.payment_index as usize));
        if self.lie == Lie::DropAPage && from == self.per_page {
            from += self.per_page;
        }
        let tweak = u8::from(self.lie == Lie::ChangeTheBlock && r.cursor.is_some());
        let (mut room, mut blocks, mut next_cursor) = (self.per_page, Vec::new(), None);
        while height <= tip && height < r.end && room > 0 {
            let n = self.blocks[height as usize - 1].pays.len();
            let take = n.saturating_sub(from).min(room);
            blocks.push(self.enc_block(height, from.min(n), from.min(n) + take, tweak));
            room -= take;
            if from + take < n {
                next_cursor = Some(CursorMsg { height, payment_index: (from + take) as u32 });
                break;
            }
            height += 1;
            from = 0;
        }
        let next_height = next_cursor.as_ref().map_or(height, |c| c.height);
        let reply = EncRespPaged {
            tip_height: tip,
            tip_hash: self.hash_at(tip),
            max_range: 32,
            blocks,
            next_height,
            next_cursor,
            max_answer_bytes: wallet::grpc::MAX_PASS_ONE_PAGE_BYTES as u64,
        };
        self.biggest = self.biggest.max(reply.encoded_len());
        self.pages += 1;
        reply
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
                            epoch: wallet::view::epoch_of_height(NET, k),
                            first_index: b.first_index,
                            output_count: (b.public.len() + 2 * b.pays.len()) as u32,
                            notes: b
                                .public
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
                Ok(stub::PubResp { tip_height: tip, tip_hash: self.hash_at(tip), max_range: 128, blocks, tip_note_root: root.to_vec() }.encode_to_vec())
            },
            "GetAgcEncryptedOutputs" => Ok(self.encrypted(EncReq::decode(bytes).unwrap()).encode_to_vec()),
            "GetAgcCiphertexts" => {
                let r = stub::CtReq::decode(bytes).unwrap();
                let b = &self.blocks[r.height as usize - 1];
                let lead = b.public.len() as u32;
                let outputs = r
                    .positions
                    .iter()
                    .map(|&p| {
                        let (j, w) = (((p - lead) / 2) as usize, ((p - lead) % 2) as usize);
                        stub::CtOut { offset: p, commitment: b.pays[j].outs[w].to_vec(), ciphertext: b.pays[j].cts[w].clone() }
                    })
                    .collect();
                Ok(stub::CtResp { height: r.height, hash: b.hash.to_vec(), max_positions: 1024, outputs }.encode_to_vec())
            },
            other => Err(tonic::Status::unimplemented(format!("{other} is not served by this stub"))),
        }
    }
}

/// A recipient wallet (Bob) with its keys and a store, and a node serving `live`.
struct Scan {
    h: Hasher,
    keys: Keys,
    store: Store,
    live: Arc<Mutex<Live>>,
    node: String,
}

fn scan_rig(tag: &str, bob: (Vec<u8>, Keys), live: Live) -> Scan {
    let mut h = Hasher::new().unwrap();
    let (entropy, keys) = bob;
    let dir = std::env::temp_dir().join(format!("agc-24-7a-paging-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let store = Store::create(&dir.join("w.agcw"), "pw", Kdf::TESTING, &entropy, NET, keys.address(), true).unwrap();
    let live = Arc::new(Mutex::new(live));
    let served = live.clone();
    let node = stub::serve(Arc::new(move |name: &str, bytes: &[u8]| served.lock().unwrap().answer(name, bytes)));
    let _ = &mut h;
    Scan { h, keys, store, live, node }
}

impl Scan {
    fn scan(&mut self) -> Result<wallet::scan::ScanReport, wallet::route::RouteError> {
        wallet::route::scan_node(&self.node, NET, &mut self.store, &self.keys, &mut self.h)
    }
}

/// The first payment Alice makes to `bob` for a block at `height`: the wallet's own builder, with the stand-in prover, stamped with that block's epoch (a scan
/// rebuilds the commitment from the block's epoch). Returns the wire's payment as a block holds it and what Bob must find.
fn first_payment_to(bob: &PairAddress, height: u64) -> (Pay, Field, u64) {
    let mut w = world();
    let sk = *w.alice.spend_key();
    let epoch = wallet::view::epoch_of_height(NET, height);
    let a = w.note(w.alice.address().pk, 300 * COIN, 0, 0);
    w.plant(std::slice::from_ref(&a));
    let p = one_input(&mut w, &a, &sk, bob, 100 * COIN, epoch, 0);
    assert_eq!(p.wire.len(), WIRE_LEN_FIRST, "a first payment, 800 B of trailer included");
    (Pay::of_wire(&p.wire), p.recipient_commitment, 100 * COIN)
}

/// ⭐ **D-910 §1, THE MAIN TEST.** A kept block of 21,063 first payments (the 2^25 B ceiling over a first payment's 1,593 B) is about 17 MB of pass-1 data: the
/// finding of phase P5, a block that no node could serve and no wallet read. The node serves it in pages, each under the 4 MiB bound; the wallet follows the
/// cursors, puts the block together, finds the payment planted in the LAST page (its trailer opens the handshake), and its scan reaches the next height.
#[test]
fn story_24_7a_a_block_of_first_payments_at_the_ceiling_is_scanned_whole() {
    let mut hh = Hasher::new().unwrap();
    let bob = Keys::generate(NET, &mut hh).map(|(e, k)| (e.to_vec(), k)).unwrap();
    let (planted, commitment, amount) = first_payment_to(bob.1.pair_address(), 1);
    let n = (phase1_math::BLOCK_CEILING_BYTES / WIRE_LEN_TWO_FIRST as u128) as usize;
    assert_eq!((n, WIRE_LEN_TWO_FIRST), (21_063, 1_593), "the ceiling over the longest first payment");
    let mut live = Live::new(4_500);
    let mut pays: Vec<Pay> = (0..n as u64 - 1).map(Pay::stranger).collect();
    pays.push(planted);
    live.push(vec![], pays);
    live.push_note();
    let mut rig = scan_rig("ceiling", bob, live);
    let report = rig.scan().expect("the scan of a block in pages");
    assert_eq!(rig.store.last_scanned_height(), 2, "the scan reaches the next height");
    assert_eq!(report.blocks_scanned, 2);
    let found = rig.store.notes().unwrap();
    assert!(found.iter().any(|f| f.commitment == commitment && f.amount == amount), "the payment in the last page is found");
    let live = rig.live.lock().unwrap();
    assert!(live.pages >= 5, "21,063 first payments take at least five pages: {} pages", live.pages);
    assert!(live.biggest <= wallet::grpc::MAX_PASS_ONE_PAGE_BYTES, "every page under the bound: {} B", live.biggest);
    assert!(live.biggest > 3_000_000, "and they are full pages: {} B", live.biggest);
}

/// A block of first payments the size of a few pages, with Alice's payment to Bob at index `at` among strangers: Bob's scan finds it, and the page boundaries
/// the block has fall wherever they fall: a trailer on a page boundary opens the handshake like any other.
fn block_with_the_payment_at(at: usize, total: usize, per_page: usize, tag: &str) -> (Scan, Field) {
    let mut hh = Hasher::new().unwrap();
    let bob = Keys::generate(NET, &mut hh).map(|(e, k)| (e.to_vec(), k)).unwrap();
    let (planted, commitment, _) = first_payment_to(bob.1.pair_address(), 1);
    let mut live = Live::new(per_page);
    let mut pays: Vec<Pay> = (0..total as u64).map(Pay::stranger).collect();
    pays[at] = planted;
    live.push(vec![], pays);
    live.push_note();
    (scan_rig(tag, bob, live), commitment)
}

/// A payment whose trailer is the FIRST thing on a page (payment `K`, `2K`...) and one whose second output is the last thing on a page (`K - 1`): both are found.
#[test]
fn story_24_7a_a_payment_on_a_page_boundary_is_found() {
    for (at, why) in [(300, "the first payment of the second page"), (299, "the last payment of the first page"), (600, "the first payment of the third page"), (0, "the first payment")] {
        let (mut rig, commitment) = block_with_the_payment_at(at, 700, 300, &format!("boundary{at}"));
        rig.scan().unwrap_or_else(|e| panic!("{why}: {e}"));
        assert_eq!(rig.store.last_scanned_height(), 2, "{why}");
        assert!(rig.store.notes().unwrap().iter().any(|n| n.commitment == commitment), "{why}: found");
        assert_eq!(rig.live.lock().unwrap().pages, 3, "{why}: three pages (the last also carries block 2)");
    }
}

/// ⭐ A node that drops a page is detected and nothing of the block is stored; so is one that changes the block between pages and never settles. (The control: the
/// same node, honest, scans.)
#[test]
fn story_24_7a_a_node_that_drops_a_page_or_changes_the_block_between_pages_is_detected() {
    let per_page = 300;
    let (mut honest, commitment) = block_with_the_payment_at(650, 700, per_page, "honest");
    honest.scan().expect("control");
    assert!(honest.store.notes().unwrap().iter().any(|n| n.commitment == commitment));

    for (lie, said) in [(Lie::DropAPage, "skipped or repeated"), (Lie::ChangeTheBlock, "changed under the scan")] {
        let (mut rig, commitment) = block_with_the_payment_at(650, 700, per_page, &format!("{lie:?}"));
        rig.live.lock().unwrap().lie = lie;
        let e = rig.scan().expect_err("a lying node is refused");
        assert!(e.to_string().contains(said), "{lie:?}: {e}");
        assert_eq!(rig.store.last_scanned_height(), 0, "{lie:?}: nothing of the block was kept");
        assert!(rig.store.notes().unwrap().iter().all(|n| n.commitment != commitment), "{lie:?}: and the payment was not credited on a node's word");
    }
}

/// A 32-block range of mid-sized first-payment blocks (the node's range cap): the scan reads them through pages that end inside blocks and carry the start of
/// the next, finds the payment planted in the last block, and every block is scanned once.
#[test]
fn story_24_7a_a_range_of_32_mid_sized_first_payment_blocks_is_scanned() {
    let mut hh = Hasher::new().unwrap();
    let bob = Keys::generate(NET, &mut hh).map(|(e, k)| (e.to_vec(), k)).unwrap();
    let (planted, commitment, _) = first_payment_to(bob.1.pair_address(), 32);
    let mut live = Live::new(4_500);
    let per_block = 500usize;
    for b in 0..32u64 {
        let mut pays: Vec<Pay> = (0..per_block as u64).map(|j| Pay::stranger(b * 10_000 + j)).collect();
        if b == 31 {
            pays[per_block - 1] = planted.clone();
        }
        live.push(vec![], pays);
    }
    let mut rig = scan_rig("range32", bob, live);
    let report = rig.scan().expect("the scan of 32 blocks");
    assert_eq!((rig.store.last_scanned_height(), report.blocks_scanned), (32, 32));
    assert!(rig.store.notes().unwrap().iter().any(|n| n.commitment == commitment), "the payment in the last block's last page");
    let live = rig.live.lock().unwrap();
    assert!(live.biggest <= wallet::grpc::MAX_PASS_ONE_PAGE_BYTES);
    assert!(live.pages >= 4, "about 14 MB in pages under 4 MiB: {} pages", live.pages);
}

// ==== D-910 section 2, item 4: the long address ====================================================================================================================

/// ⭐ **A `PairAddress` is about 1,160 characters, and no truncation of it and no one-character change to it is taken for another address** (the checksum, the
/// network byte and FIPS 203's key check hold it). Every prefix of the text, every position of the text changed to the next base58 character, and the text with a
/// character added are refused; the control is the address itself, round trip.
#[test]
fn story_24_7a_a_truncated_or_one_character_changed_pair_address_is_refused() {
    let mut h = Hasher::new().unwrap();
    let (_, keys) = Keys::generate(NET, &mut h).unwrap();
    let text = keys.pair_address().to_text(NET);
    assert!(text.len() > 1_100, "{} characters", text.len());
    let (back, network) = PairAddress::from_text(&text).expect("the control");
    assert_eq!((&back, network), (keys.pair_address(), NET));
    // Every truncation, down to nothing.
    for len in 0..text.len() {
        assert!(PairAddress::from_text(&text[..len]).is_err(), "a prefix of {len} characters was taken for an address");
    }
    // Every position, changed to the next character of the base58 alphabet.
    const ALPHABET: &str = "123456789ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnopqrstuvwxyz";
    let bytes = text.as_bytes();
    for at in 0..bytes.len() {
        let i = ALPHABET.find(bytes[at] as char).expect("a base58 character");
        let other = ALPHABET.as_bytes()[(i + 1) % ALPHABET.len()];
        let mut changed = bytes.to_vec();
        changed[at] = other;
        let changed = String::from_utf8(changed).unwrap();
        assert!(PairAddress::from_text(&changed).is_err(), "the address with character {at} changed was taken for an address");
    }
    // A character added, anywhere it can go, and one dropped from the middle.
    for at in [0, 1, text.len() / 2, text.len()] {
        let mut longer = text.clone();
        longer.insert(at, '2');
        assert!(PairAddress::from_text(&longer).is_err(), "a character added at {at}");
    }
    let mut shorter = text.clone();
    shorter.remove(text.len() / 2);
    assert!(PairAddress::from_text(&shorter).is_err(), "a character dropped from the middle");
    // And it is refused by the network it does not name, by name.
    assert!(PairAddress::from_text_for(&text, agc_constants::Network::MainNet).is_err());
}
