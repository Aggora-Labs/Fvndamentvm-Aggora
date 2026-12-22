//! Story 22.3 (D-836, D-837 item 2, D-904, D-907, D-910): **the change output is not labelled.** The circuit binds neither output slot to a key (Stories 17.26a and
//! 24.7a) and both view tags are 4 bytes wide, so the one thing left that could say which output is the change is the SLOT, and the wallet draws it at random for each
//! payment ([`wallet::pair_pay::choose_slot`]). `[CANDIDATE]`: nothing clears I-9. The tests claim the slot no longer labels the change, not that payments cannot be linked.
//!
//! **No prover assets.** The builders, the selection and the wire encoding are the real ones; only the proof is a stand-in (as `tests/story_22_5.rs` and
//! `tests/story_24_7a.rs`): it reads the public inputs out of the witness and returns 512 zero bytes. A real payment with the change in slot 0, proved and verified under
//! the pinned key, is `send.rs::story_22_3_a_real_payment_with_the_change_in_slot_0_is_accepted_by_the_nodes_check`. Where a test needs an order it calls the `_in_slot` seam;
//! where it needs the production choice it calls the builder a wallet calls.
use wallet::hash::{tag, Field, Hasher};
use wallet::inclusion::{Fact, PaymentKey, PaymentWatch};
use wallet::keys::{Address, Keys};
use wallet::note::Note;
use wallet::pair::{open_change, PairOutput};
use wallet::pair_pay::{
    build_payment_one, build_payment_plonk, build_payment_plonk_in_slot, build_sweep_one, build_sweep_one_in_slot, choose_slot, one_input_len, select_pair_excluding, spend_one,
    spend_two, statement_of_wire, statement_of_wire2, two_input_len, BuiltPlonk, Dest, OFF2_OUT0, OFF2_OUT1, OFF_OUT0, OFF_OUT1, WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO,
    WIRE_LEN_TWO_FIRST,
};
use wallet::pair_state::{FoundBy, PairChain, PairTx, Payee, Payer, CONFIRM_DEPTH};
use wallet::plonk::prover::{PlonkProof, PlonkProve, Witness};
use wallet::send::{fee_for_size, select_note_excluding, BuiltPayment, Membership, PaymentRequest, SendError, TREE_DEPTH};

const COIN: u64 = 1_000_000_000;
const NET: agc_constants::Network = agc_constants::Network::LocalNet;
const EPOCH: u32 = 20;
const CITY: u32 = 12345;

// ---- a stand-in prover ----------------------------------------------------------------------------------------------------------------------------

/// Returns the public inputs the witness names, in the circuit's order, and a zero proof.
struct StandIn {
    two: bool,
}

fn word(v: &serde_json::Value) -> Field {
    let s = v.as_str().expect("a quoted number");
    let mut out = [0u8; 32];
    if let Some(h) = s.strip_prefix("0x") {
        for (i, byte) in out.iter_mut().enumerate() {
            *byte = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap();
        }
    } else {
        out[16..].copy_from_slice(&s.parse::<u128>().unwrap().to_be_bytes());
    }
    out
}

impl PlonkProve for StandIn {
    fn prove(&self, w: &Witness) -> Result<PlonkProof, SendError> {
        let v: serde_json::Value = serde_json::from_slice(w.as_bytes()).unwrap();
        let names: &[&str] = if self.two {
            &["root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"]
        } else {
            &["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"]
        };
        Ok(PlonkProof { proof: [0u8; 512], public_inputs: names.iter().map(|n| word(&v[*n])).collect() })
    }
}

// ---- a world: keys and notes in one tree ----------------------------------------------------------------------------------------------------------

/// Notes 0 and 1 (900 coins each) pay alone; notes 2 to 5 (300 coins each) pay in pairs (no one of them covers 500 coins, two do); note 6 is an award key's.
struct Fx {
    h: Hasher,
    alice: Keys,
    bob: Keys,
    notes: Vec<Note>,
    memberships: Vec<(Field, Membership)>,
    award_secret: Field,
    award_pk: Field,
}

fn fx() -> Fx {
    let mut h = Hasher::new().unwrap();
    let (entropy, alice) = Keys::generate(NET, &mut h).unwrap();
    let (_, bob) = Keys::generate(NET, &mut h).unwrap();
    let award_secret = *Keys::award_secret(&entropy[..], NET, &[0x22; 32]).unwrap();
    let award_pk = h.pk(&award_secret).unwrap();
    let mut notes = Vec::new();
    for (leaf, (pk, amount)) in [
        (alice.address().pk, 900),
        (alice.address().pk, 900),
        (alice.address().pk, 300),
        (alice.address().pk, 300),
        (alice.address().pk, 300),
        (alice.address().pk, 300),
        (award_pk, 500),
    ]
    .into_iter()
    .enumerate()
    {
        let mut r = [0u8; 32];
        r[31] = 70 + leaf as u8;
        let mut n = Note::new(&mut h, pk, amount * COIN, r, 3).unwrap();
        n.leaf_index = Some(leaf as u64);
        notes.push(n);
    }
    let mut zero = vec![[0u8; 32]];
    for l in 0..TREE_DEPTH {
        let z = zero[l];
        zero.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
    }
    let mut levels = vec![notes.iter().map(|n| n.commitment).collect::<Vec<_>>()];
    for l in 0..TREE_DEPTH {
        let prev = levels[l].clone();
        let mut next = vec![];
        for i in (0..prev.len()).step_by(2) {
            let right = prev.get(i + 1).copied().unwrap_or(zero[l]);
            next.push(h.sponge(&[tag("AGC/v1/node"), prev[i], right]).unwrap());
        }
        levels.push(next);
    }
    let memberships = notes
        .iter()
        .map(|n| {
            let (index, mut idx) = (n.leaf_index.unwrap(), n.leaf_index.unwrap() as usize);
            let mut path = vec![];
            for l in 0..TREE_DEPTH {
                path.push(levels[l].get(idx ^ 1).copied().unwrap_or(zero[l]));
                idx >>= 1;
            }
            (n.commitment, Membership { root: levels[TREE_DEPTH][0], index, path })
        })
        .collect();
    Fx { h, alice, bob, notes, memberships, award_secret, award_pk }
}

impl Fx {
    fn look(&self) -> impl Fn(&Note) -> Option<Membership> {
        let ms = self.memberships.clone();
        move |n: &Note| ms.iter().find(|(c, _)| *c == n.commitment).map(|(_, m)| m.clone())
    }

    fn request(&self, amount: u64) -> PaymentRequest {
        PaymentRequest { recipient: self.bob.pair_address().clone(), amount, city: CITY, epoch: EPOCH }
    }

    /// A one-input payment of note `ix` to Bob, with the main output in `slot`.
    fn pay_one(&mut self, ix: usize, payer: &mut Payer, slot: usize) -> BuiltPlonk {
        let (note, to, sk) = (self.notes[ix].clone(), self.bob.pair_address().clone(), *self.alice.spend_key());
        let fee = fee_for_size(one_input_len(payer.will_handshake(&to)));
        let sel = select_note_excluding(std::slice::from_ref(&note), EPOCH, 100 * COIN, fee, &[]).unwrap();
        let look = self.look();
        let built = spend_one(&mut self.h, &self.alice, payer, &note, &sk, Dest::Pay(&to), 100 * COIN, &sel, CITY, EPOCH, &look, &StandIn { two: false }, slot).unwrap();
        BuiltPlonk::One(built)
    }

    /// A two-input payment of notes `a` and `b` to Bob, with the main output in `slot`.
    fn pay_two(&mut self, a: usize, b: usize, payer: &mut Payer, slot: usize) -> BuiltPlonk {
        let notes = [self.notes[a].clone(), self.notes[b].clone()];
        let to = self.bob.pair_address().clone();
        let fee = fee_for_size(two_input_len(payer.will_handshake(&to)));
        let sel = select_pair_excluding(&notes, EPOCH, 500 * COIN, fee, &[]).unwrap();
        let look = self.look();
        let req = self.request(500 * COIN);
        BuiltPlonk::Two(spend_two(&mut self.h, &self.alice, payer, &notes, &sel, &look, &req, &StandIn { two: true }, slot).unwrap())
    }

    /// A sweep of the award note, with the main output in `slot`.
    fn sweep(&mut self, slot: usize) -> BuiltPayment {
        let (note, sk) = (self.notes[6].clone(), self.award_secret);
        let look = self.look();
        build_sweep_one_in_slot(&mut self.h, &self.alice, &note, &sk, EPOCH, 77, &look, &StandIn { two: false }, slot).unwrap()
    }
}

// ---- reading a built payment by role ---------------------------------------------------------------------------------------------------------------

fn wire(b: &BuiltPlonk) -> &[u8] {
    match b {
        BuiltPlonk::One(p) => &p.wire,
        BuiltPlonk::Two(p) => &p.wire,
    }
}

/// The two outputs in their SLOTS.
fn slots(b: &BuiltPlonk) -> [PairOutput; 2] {
    match b {
        BuiltPlonk::One(p) => [p.statement.out0.clone(), p.statement.out1.clone()],
        BuiltPlonk::Two(p) => [p.statement.out0.clone(), p.statement.out1.clone()],
    }
}

fn trailer(b: &BuiltPlonk) -> Option<[u8; wallet::pair::TRAILER_LEN]> {
    match b {
        BuiltPlonk::One(p) => p.statement.trailer,
        BuiltPlonk::Two(p) => p.statement.trailer,
    }
}

fn recipient_commitment(b: &BuiltPlonk) -> Field {
    match b {
        BuiltPlonk::One(p) => p.recipient_commitment,
        BuiltPlonk::Two(p) => p.recipient_commitment,
    }
}

fn change_commitment(b: &BuiltPlonk) -> Field {
    match b {
        BuiltPlonk::One(p) => p.change_commitment,
        BuiltPlonk::Two(p) => p.change_commitment,
    }
}

fn change_note(b: &BuiltPlonk) -> &Note {
    match b {
        BuiltPlonk::One(p) => &p.change_note,
        BuiltPlonk::Two(p) => &p.change_note,
    }
}

fn paid_amount(b: &BuiltPlonk) -> u64 {
    match b {
        BuiltPlonk::One(p) => p.paid.amount,
        BuiltPlonk::Two(p) => p.paid.amount,
    }
}

fn nullifiers(b: &BuiltPlonk) -> Vec<Field> {
    match b {
        BuiltPlonk::One(p) => vec![p.nullifier],
        BuiltPlonk::Two(p) => p.nullifiers.to_vec(),
    }
}

/// The slot the payment's main (recipient) output is in, read by commitment.
fn main_slot(b: &BuiltPlonk) -> usize {
    let outs = slots(b);
    let main = recipient_commitment(b);
    assert!(outs[0].commitment == main || outs[1].commitment == main, "the recipient's commitment is one of the two slots");
    usize::from(outs[1].commitment == main)
}

/// The block's transaction as a scan reads it from the wire bytes alone (the node-side decode, then the transaction): the trailer rides on slot 0.
fn tx_of_wire(b: &BuiltPlonk, epoch: u32) -> PairTx {
    let bytes = wire(b);
    let (outs, trailer) = match b {
        BuiltPlonk::One(_) => {
            let s = statement_of_wire(bytes).expect("a node's decode accepts the wallet's one-input payment");
            ([s.out0, s.out1], s.trailer)
        }
        BuiltPlonk::Two(_) => {
            let s = statement_of_wire2(bytes).expect("a node's decode accepts the wallet's two-input payment");
            ([s.out0, s.out1], s.trailer)
        }
    };
    PairTx { epoch, trailer: trailer.map(|t| t.to_vec()), outputs: outs.to_vec() }
}

/// A chain that holds `tx` at height 1 and `CONFIRM_DEPTH - 1` blocks after it: what makes the payer's pair a pair it may repeat under.
struct Confirmed(Vec<Vec<PairTx>>);

impl PairChain for Confirmed {
    type Error = String;
    fn tip(&mut self) -> Result<u64, String> {
        Ok(self.0.len() as u64)
    }
    fn block(&mut self, height: u64) -> Result<Vec<PairTx>, String> {
        self.0.get((height - 1) as usize).cloned().ok_or_else(|| format!("no block {height}"))
    }
}

fn confirm(payer: &mut Payer, tx: PairTx) {
    let mut blocks = vec![vec![tx]];
    blocks.extend((1..CONFIRM_DEPTH).map(|_| Vec::new()));
    payer.sync(&mut Confirmed(blocks)).expect("the payer reads the chain");
}

// ---- 1. the change lands in each slot ---------------------------------------------------------------------------------------------------------------

/// **The change is in each slot when the wallet is told so, in every shape, and the bytes are the same size either way.** A one-input and a two-input payment, a first
/// payment and a repeat, and a sweep: the recipient's commitment is the slot asked for and the change the other; the wire carries the slots in that order; a node's decode
/// reads the same two outputs back; nothing about a length, a flag or a tag's width depends on the slot. A slot that is neither 0 nor 1 is refused.
#[test]
fn story_22_3_the_change_lands_in_each_slot() {
    for two in [false, true] {
        for repeat in [false, true] {
            let mut lengths = vec![];
            for slot in 0..2 {
                let mut f = fx();
                let mut payer = Payer::new();
                if repeat {
                    let first = if two { f.pay_two(2, 3, &mut payer, slot) } else { f.pay_one(0, &mut payer, slot) };
                    confirm(&mut payer, tx_of_wire(&first, EPOCH));
                }
                let b = if two { f.pay_two(4, 5, &mut payer, slot) } else { f.pay_one(1, &mut payer, slot) };
                assert_eq!(main_slot(&b), slot, "two={two} repeat={repeat}: the recipient is in the slot asked for");
                let outs = slots(&b);
                assert_eq!(outs[1 - slot].commitment, change_commitment(&b), "and the change is in the other");
                assert_eq!(change_note(&b).commitment, change_commitment(&b));
                // The wire carries the slots in that order.
                let bytes = wire(&b);
                let (at0, at1) = if two { (OFF2_OUT0, OFF2_OUT1) } else { (OFF_OUT0, OFF_OUT1) };
                assert_eq!(bytes[at0..at0 + 32], outs[0].commitment);
                assert_eq!(bytes[at1..at1 + 32], outs[1].commitment);
                // A node's decode reads the same two outputs and the same trailer.
                let tx = tx_of_wire(&b, EPOCH);
                assert_eq!(tx.outputs, outs.to_vec());
                assert_eq!(tx.trailer.map(|t| t.len()), trailer(&b).map(|t| t.len()));
                assert_eq!(trailer(&b).is_some(), !repeat, "only a first payment carries the handshake, whatever its slots");
                // Widths and the length: nothing says which output is the change.
                for o in &outs {
                    assert_eq!((o.ciphertext.len(), o.tag.len()), (40, 4), "both outputs carry a 40 B ciphertext and a 4 B tag");
                }
                let want = match (two, repeat) {
                    (false, true) => WIRE_LEN,
                    (false, false) => WIRE_LEN_FIRST,
                    (true, true) => WIRE_LEN_TWO,
                    (true, false) => WIRE_LEN_TWO_FIRST,
                };
                assert_eq!(bytes.len(), want);
                lengths.push(bytes.len());
            }
            assert_eq!(lengths[0], lengths[1], "the length is the same in either order");
        }
    }

    // A sweep: its main output is the wallet's own, its change is worth 0, and the slot is the caller's.
    for slot in 0..2 {
        let mut f = fx();
        let b = BuiltPlonk::One(f.sweep(slot));
        assert_eq!(main_slot(&b), slot, "a sweep's main output is in the slot asked for");
        assert_eq!(wire(&b).len(), WIRE_LEN, "a sweep is 751 B in either order");
        assert_eq!(change_note(&b).amount, 0);
        assert_eq!(slots(&b)[1 - slot].commitment, change_commitment(&b));
    }

    // Only 0 and 1 are slots.
    let mut f = fx();
    let note = f.notes[0].clone();
    let sk = *f.alice.spend_key();
    let to = f.bob.pair_address().clone();
    let sel = select_note_excluding(std::slice::from_ref(&note), EPOCH, 100 * COIN, fee_for_size(WIRE_LEN_FIRST), &[]).unwrap();
    let look = f.look();
    let refused = spend_one(&mut f.h, &f.alice, &mut Payer::new(), &note, &sk, Dest::Pay(&to), 100 * COIN, &sel, CITY, EPOCH, &look, &StandIn { two: false }, 2);
    assert!(matches!(refused, Err(SendError::SelfCheck(ref m)) if m.contains("slot")), "a slot of 2 is refused: {:?}", refused.err());
}

// ---- 2. the change stays under the wallet's own key ----------------------------------------------------------------------------------------------------

/// **D-907 item 2: the circuit leaves the change's key free and the wallet still commits it to its own `pk`, in whichever slot,** so the change can be spent together
/// with the wallet's other notes (one `sk` a transaction). Each shape, each slot: the change note's key is the spent note's, the note opens to the published
/// commitment, and the wallet's change secret opens the output in the change's slot and not the one in the recipient's.
#[test]
fn story_22_3_the_change_stays_under_the_wallets_own_key_in_either_slot() {
    for slot in 0..2 {
        let mut f = fx();
        let alice_pk = f.alice.address().pk;
        let cs = *f.alice.pair_keys().change_secret();
        let mut cases: Vec<(&str, BuiltPlonk)> = vec![];
        cases.push(("one input", f.pay_one(0, &mut Payer::new(), slot)));
        cases.push(("two inputs", f.pay_two(2, 3, &mut Payer::new(), slot)));
        for (name, b) in &cases {
            let chg = change_note(b);
            assert_eq!(chg.pk, alice_pk, "{name}, slot {slot}: the change is under the spent notes' key");
            assert!(chg.verify(&mut f.h).unwrap(), "{name}: the kept change note opens to its published commitment");
            let outs = slots(b);
            let (in_change, in_main) = (&outs[1 - slot], &outs[slot]);
            assert_eq!(in_change.commitment, chg.commitment);
            let opened = open_change(&mut f.h, &cs, &alice_pk, in_change, EPOCH).unwrap().expect("the change secret opens the change in its slot");
            assert_eq!((opened.value, opened.r), (chg.amount, chg.r));
            assert!(open_change(&mut f.h, &cs, &alice_pk, in_main, EPOCH).unwrap().is_none(), "{name}: and not the recipient's output in the other");
        }
        // An award note's change stays under the AWARD key, in either slot, and a payee that knows the key finds it.
        let (aw, sk_c, award_pk) = (f.notes[6].clone(), f.award_secret, f.award_pk);
        let to = f.bob.pair_address().clone();
        let fee = fee_for_size(WIRE_LEN_FIRST);
        let sel = select_note_excluding(std::slice::from_ref(&aw), EPOCH, 100 * COIN, fee, &[]).unwrap();
        let look = f.look();
        let p = spend_one(&mut f.h, &f.alice, &mut Payer::new(), &aw, &sk_c, Dest::Pay(&to), 100 * COIN, &sel, CITY, EPOCH, &look, &StandIn { two: false }, slot).unwrap();
        let b = BuiltPlonk::One(p);
        assert_eq!(change_note(&b).pk, award_pk, "slot {slot}: an award note's change is under the award key");
        let mut aware = Payee::new(f.alice.pair_keys().clone()).with_extra_pks([award_pk]);
        let found = aware.process_block(&mut f.h, &[tx_of_wire(&b, EPOCH)], 4).unwrap();
        assert!(found.iter().any(|x| x.by == FoundBy::Change && x.note.commitment == change_commitment(&b) && x.note.pk == award_pk));
    }
}

// ---- 3. the choice comes from the operating system's generator -------------------------------------------------------------------------------------------

/// The text of the function that begins `pub fn <name>(`, up to the next top-level item.
fn function_text<'a>(source: &'a str, name: &str) -> &'a str {
    let head = format!("pub fn {name}(");
    let at = source.find(&head).unwrap_or_else(|| panic!("no {head}"));
    let rest = &source[at..];
    let end = rest[1..].find("\n}\n").map(|i| i + 4).unwrap_or(rest.len());
    &rest[..end]
}

/// **One unbiased bit from the operating system's generator, and no production path chooses the slot any other way** (D-837 item 2). Read off the source, so a change to
/// a seeded or a derived choice fails here: [`choose_slot`] reads `OsRng` and nothing else; each of the three production builders calls it; no production call of
/// `spend_one` or `spend_two` carries a literal slot. And measured: the draws are balanced, and a production builder is seen in both slots.
#[test]
fn story_22_3_the_slot_choice_comes_from_the_os_generator() {
    let source = include_str!("../src/pair_pay.rs");
    let production = source.split("#[cfg(test)]").next().unwrap();
    let choose = function_text(production, "choose_slot");
    assert!(choose.contains("OsRng"), "choose_slot reads the operating system's generator:\n{choose}");
    for forbidden in ["thread_rng", "StdRng", "SmallRng", "seed_from", "ChaCha", "from_seed", "hash", "amount", "recipient", "rseed", "entropy"] {
        assert!(!choose.contains(forbidden), "choose_slot must be a function of the generator alone, not of `{forbidden}`:\n{choose}");
    }
    for builder in ["build_payment_one", "build_sweep_one", "build_payment_plonk"] {
        assert!(function_text(production, builder).contains("choose_slot()"), "{builder} draws its slot with choose_slot()");
    }
    for line in production.lines().filter(|l| (l.contains("spend_one(") || l.contains("spend_two(")) && !l.contains("fn ") && !l.trim_start().starts_with("//")) {
        assert!(!line.contains(", 0)") && !line.contains(", 1)"), "a production call must pass a slot, never a literal: {line}");
    }
    // The wallet's wrapper calls the production builders, which draw (it names no slot).
    let send = include_str!("../src/send.rs");
    assert!(function_text(send, "build_payment").contains("build_payment_one("), "send::build_payment is the production draw");
    assert!(function_text(send, "build_sweep").contains("build_sweep_one("));
    assert!(function_text(send, "build_payment_excluding").contains("build_payment_plonk("));

    // Balanced: 2,000 draws, expected 1,000 in slot 1; six standard deviations (22 each) is 134.
    let ones: usize = (0..2_000).map(|_| choose_slot()).inspect(|s| assert!(*s < 2)).sum();
    assert!((866..=1_134).contains(&ones), "the draws are not balanced: {ones} of 2000 in slot 1");

    // A production builder is seen in both slots: 40 payments are all in one slot with chance 2^-39.
    let mut f = fx();
    let mut seen = [0u32; 2];
    for _ in 0..40 {
        let note = f.notes[0].clone();
        let look = f.look();
        let req = f.request(100 * COIN);
        let b = build_payment_one(&mut f.h, &f.alice, &mut Payer::new(), std::slice::from_ref(&note), &[], &look, &req, &StandIn { two: false }).unwrap();
        seen[main_slot(&BuiltPlonk::One(b))] += 1;
    }
    assert!(seen[0] > 0 && seen[1] > 0, "the production builder keeps the change in one slot: {seen:?}");
}

// ---- 4. the scan finds a payment and its change in either slot --------------------------------------------------------------------------------------------

/// What each wallet finds in one payment's transaction: the payer finds its change and not the recipient's output; the payee finds the recipient's output and not the
/// change. `repeat` says which counter the payee's note is found at.
fn each_finds_its_own(f: &mut Fx, alice: &mut Payee, bob: &mut Payee, b: &BuiltPlonk, height: u64, repeat: bool) {
    let tx = tx_of_wire(b, EPOCH);
    let mine = alice.process_block(&mut f.h, std::slice::from_ref(&tx), height).unwrap();
    let change = mine.iter().find(|x| x.by == FoundBy::Change).expect("the payer's scan finds its change");
    assert_eq!((change.note.commitment, change.note.amount, change.note.pk), (change_commitment(b), change_note(b).amount, f.alice.address().pk));
    assert!(mine.iter().all(|x| x.note.commitment != recipient_commitment(b)), "the payer does not find the recipient's output");
    let theirs = bob.process_block(&mut f.h, std::slice::from_ref(&tx), height).unwrap();
    let got = theirs.iter().find(|x| matches!(x.by, FoundBy::Pair { .. })).expect("the recipient's scan finds the payment");
    assert_eq!((got.note.commitment, got.note.amount, got.note.pk), (recipient_commitment(b), paid_amount(b), f.bob.address().pk));
    match got.by {
        FoundBy::Pair { counter, .. } => assert_eq!(counter == 0, !repeat, "a first payment is found at counter 0, a repeat above it"),
        FoundBy::Change | FoundBy::Import => unreachable!(),
    }
    assert!(theirs.iter().all(|x| x.note.commitment != change_commitment(b)), "the recipient does not find the change");
}

/// ⭐ **D-910 section 2 item 3, the trailer when the change is in slot 0.** The trailer belongs to the payment: the flag says it is there and slot 0's digest absorbs its
/// hash, whichever role slot 0 holds. Proved on the public inputs: dropping the trailer moves slot 0's digest and no other word.
fn slot_0_absorbs_the_trailer(b: &BuiltPlonk) {
    let (with, without, at0, at1) = match b {
        BuiltPlonk::One(p) => {
            let mut bare = p.statement.clone();
            bare.trailer = None;
            (p.statement.words().unwrap().to_vec(), bare.words().unwrap().to_vec(), 8, 9)
        }
        BuiltPlonk::Two(p) => {
            let mut bare = p.statement.clone();
            bare.trailer = None;
            (p.statement.words().unwrap().to_vec(), bare.words().unwrap().to_vec(), 11, 12)
        }
    };
    assert_ne!(with[at0], without[at0], "the trailer's hash is absorbed by slot 0's digest");
    assert_eq!(with[at1], without[at1], "and not by slot 1's");
    for i in (0..with.len()).filter(|i| *i != at0) {
        assert_eq!(with[i], without[i], "word {i} does not depend on the trailer");
    }
}

/// **A payment and its change are found in either slot, for a first payment (1,551 and 1,593 B, the change in slot 0 among them) and for a repeat (751 and 793 B).**
/// The payer's scan finds the change by its tag in whichever slot it is, the payee finds the handshake in the payment's trailer (carried by slot 0, whichever output
/// that is) and its note in the other slot; a repeat is found by the pair's next tag; neither finds the other's output.
#[test]
fn story_22_3_the_scan_finds_a_payment_and_its_change_in_either_slot() {
    for two in [false, true] {
        for first_slot in 0..2 {
            for repeat_slot in 0..2 {
                let mut f = fx();
                let (mut payer, mut alice, mut bob) = (Payer::new(), Payee::new(f.alice.pair_keys().clone()), Payee::new(f.bob.pair_keys().clone()));
                // A FIRST payment, with the 800 B trailer.
                let first = if two { f.pay_two(2, 3, &mut payer, first_slot) } else { f.pay_one(0, &mut payer, first_slot) };
                assert_eq!(wire(&first).len(), if two { WIRE_LEN_TWO_FIRST } else { WIRE_LEN_FIRST });
                assert!(trailer(&first).is_some());
                assert_eq!(main_slot(&first), first_slot);
                slot_0_absorbs_the_trailer(&first);
                each_finds_its_own(&mut f, &mut alice, &mut bob, &first, 1, false);
                // The pair is confirmed: the next payment to Bob is a repeat, with no trailer.
                confirm(&mut payer, tx_of_wire(&first, EPOCH));
                let repeat = if two { f.pay_two(4, 5, &mut payer, repeat_slot) } else { f.pay_one(1, &mut payer, repeat_slot) };
                assert_eq!(wire(&repeat).len(), if two { WIRE_LEN_TWO } else { WIRE_LEN });
                assert!(trailer(&repeat).is_none());
                assert_eq!(main_slot(&repeat), repeat_slot);
                each_finds_its_own(&mut f, &mut alice, &mut bob, &repeat, 2, true);
            }
        }
    }

    // The sweep's main output is found by the wallet's own change secret, in either slot; its zero change is nobody's.
    for slot in 0..2 {
        let mut f = fx();
        let b = BuiltPlonk::One(f.sweep(slot));
        let mut me = Payee::new(f.alice.pair_keys().clone());
        let found = me.process_block(&mut f.h, &[tx_of_wire(&b, EPOCH)], 3).unwrap();
        assert_eq!(found.len(), 1, "slot {slot}: only the sweep's main output is the wallet's");
        assert_eq!(found[0].note.commitment, recipient_commitment(&b));
    }
}

// ---- 5. the sent record names roles --------------------------------------------------------------------------------------------------------------------

/// **The record the wallet keeps of a payment names the recipient's output and the change by role, whichever slot each is in** (the evidence, the route and the tools read
/// the record, never a position). Its opening recomputes the recipient's commitment, its key is the payment's, and the slot order changes none of it.
#[test]
fn story_22_3_a_sent_record_names_roles_not_positions() {
    for slot in 0..2 {
        let mut f = fx();
        let bob = *f.bob.address();
        let mut built: Vec<(BuiltPlonk, Address)> = vec![];
        built.push((f.pay_one(0, &mut Payer::new(), slot), bob));
        built.push((f.pay_two(2, 3, &mut Payer::new(), slot), bob));
        built.push((BuiltPlonk::One(f.sweep(slot)), *f.alice.address()));
        for (b, to) in built {
            let rec = b.sent_record(NET);
            assert_eq!(rec.commitment, recipient_commitment(&b), "slot {slot}: the record's recipient output is the recipient's, wherever it sits");
            assert_eq!(rec.change_commitment, change_commitment(&b));
            assert_eq!(rec.paid.recipient, to);
            assert_eq!(rec.paid.amount, paid_amount(&b));
            let opened = Note::new(&mut f.h, rec.paid.recipient.pk, rec.paid.amount, wallet::enc::note_r(&rec.paid.rseed), rec.paid.stamp).unwrap().commitment;
            assert_eq!(opened, rec.commitment, "the opening recomputes the recorded commitment");
            assert_eq!(rec.key(), PaymentKey::of(wire(&b)).expect("a payment's bytes"), "the record names the payment as the scan does, by its two commitments sorted");
            let outs = slots(&b);
            assert!(rec.commitment == outs[slot].commitment && rec.change_commitment == outs[1 - slot].commitment);
        }
    }
}

// ---- 6. the inclusion match takes the leaves in either order -----------------------------------------------------------------------------------------------

/// **Story 21.9's match takes a payment's two leaves in either order** (D-836): the key is the two commitments sorted, so a payment is found whichever slot the change
/// is in, and a block that lists the leaves the other way round is matched as well.
#[test]
fn story_22_3_inclusion_matches_the_leaves_in_either_order() {
    for slot in 0..2 {
        for two in [false, true] {
            let mut f = fx();
            let b = if two { f.pay_two(2, 3, &mut Payer::new(), slot) } else { f.pay_one(0, &mut Payer::new(), slot) };
            let outs = slots(&b);
            let mut watch = PaymentWatch::default();
            assert!(watch.add(wire(&b), std::path::Path::new("p.agcpay")));
            for (order, leaves) in [("the slot order", [outs[0].commitment, outs[1].commitment]), ("the other order", [outs[1].commitment, outs[0].commitment])] {
                let matches = watch.match_block(40, &leaves, &nullifiers(&b));
                assert_eq!(matches.len(), 1, "two={two} slot {slot}, {order}: one match");
                assert_eq!(matches[0].key, PaymentKey::of(wire(&b)).unwrap());
                assert_eq!(matches[0].fact, Fact::Included { first_leaf: 40 }, "two={two} slot {slot}, {order}");
            }
            // One leaf alone, or the two apart, is no match, as before.
            assert!(watch.match_block(40, &[outs[0].commitment, [9u8; 32], outs[1].commitment], &[]).is_empty());
        }
    }
}

// ---- 7. a sweep and a two-input payment choose too ---------------------------------------------------------------------------------------------------------

/// **The sweep and the two-input payment choose their slot as the one-input payment does** (the builders a wallet calls): 30 of each are in both slots (all in one with
/// chance 2^-29), and the two-input selection rule is untouched by the choice (the seam reaches both circuits).
#[test]
fn story_22_3_a_sweep_and_a_two_input_payment_choose_too() {
    let mut f = fx();
    let mut sweeps = [0u32; 2];
    let mut pairs = [0u32; 2];
    for _ in 0..30 {
        // A sweep, through the production builder.
        let (note, sk) = (f.notes[6].clone(), f.award_secret);
        let look = f.look();
        let s = build_sweep_one(&mut f.h, &f.alice, &note, &sk, EPOCH, 77, &look, &StandIn { two: false }).unwrap();
        sweeps[main_slot(&BuiltPlonk::One(s))] += 1;
        // A payment that only two notes cover, through the default send's selection rule.
        let notes = [f.notes[2].clone(), f.notes[3].clone()];
        let req = f.request(500 * COIN);
        let b = build_payment_plonk(&mut f.h, &f.alice, &mut Payer::new(), &notes, &[], &look, &req, &StandIn { two: false }, &StandIn { two: true }).unwrap();
        assert!(matches!(b, BuiltPlonk::Two(_)), "no single note covers 500 coins, so two inputs pay");
        pairs[main_slot(&b)] += 1;
    }
    assert!(sweeps[0] > 0 && sweeps[1] > 0, "the production sweep keeps the change in one slot: {sweeps:?}");
    assert!(pairs[0] > 0 && pairs[1] > 0, "the production two-input payment keeps the change in one slot: {pairs:?}");

    // The seam reaches the default send's one-input arm too, and fixes the order.
    for slot in 0..2 {
        let notes = [f.notes[0].clone()];
        let look = f.look();
        let req = f.request(100 * COIN);
        let one = build_payment_plonk_in_slot(&mut f.h, &f.alice, &mut Payer::new(), &notes, &[], &look, &req, &StandIn { two: false }, &StandIn { two: true }, slot).unwrap();
        assert!(matches!(one, BuiltPlonk::One(_)) && main_slot(&one) == slot);
        let notes = [f.notes[2].clone(), f.notes[3].clone()];
        let req = f.request(500 * COIN);
        let two = build_payment_plonk_in_slot(&mut f.h, &f.alice, &mut Payer::new(), &notes, &[], &look, &req, &StandIn { two: false }, &StandIn { two: true }, slot).unwrap();
        assert!(matches!(two, BuiltPlonk::Two(_)) && main_slot(&two) == slot);
    }
}
