//! Story 22.5 (D-836, finding L10): **the stock wallet pays exactly the fee floor**, in every shape it builds: the one-input payment (751 B, or 1,551 B for a
//! first payment to a recipient, which carries the 800 B handshake), the two-input payment (793 B, or 1,593 B for a first payment) and the sweep (751 B: it makes no pair). A fee above the floor would mark the payment (`docs/design.md` §7). `[CANDIDATE]`; nothing clears I-9.
//!
//! The floor is the node's rule, written from the same symbol the node uses: `PaymentValidator`'s cheap checks (`validation/payment/mod.rs`) refuse
//! `fee < phase1_math::FEE_PRICE_PER_BYTE * wire_size`. This crate depends on nothing in `node/`, so the product is formed here from that constant and from
//! the length of the bytes the wallet actually built.
//!
//! **No prover assets.** The builders, the selection and the wire encoding are the real ones; only the proof is a stand-in: [`Echo`] reads the public inputs
//! out of the witness it is handed and returns 512 zero bytes. Nothing here checks a proof (`tests/send.rs` and `tests/plonk2.rs` do). The fee asserted is
//! the one written in the wire bytes, and the one the statement handed to the prover carries.
use phase1_math::FEE_PRICE_PER_BYTE;
use wallet::hash::{tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::pair::PairOutput;
use wallet::pair_state::{PairChain, PairTx, Payer, CONFIRM_DEPTH};
use wallet::plonk::pay::{BuiltPlonk, OFF2_FEE, OFF_FEE, WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST};
use wallet::plonk::prover::{PlonkProof, PlonkProve, Witness};
use wallet::send::*;

const COIN: u64 = 1_000_000_000;
const EPOCH: u32 = 15;
const CITY: u32 = 12345;

/// The public inputs of the new circuits, by the witness's member names, in the circuit's order (`pair_pay::PairStatement::words`, `PairStatement2::words`).
const ONE: [&str; 10] = ["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"];
const TWO: [&str; 13] = ["root", "nf_a", "nf_b", "out0", "out1", "epoch", "city_a", "owed_a", "city_b", "owed_b", "fee", "ct0", "ct1"];

/// A stand-in prover: the public inputs the witness states, in the circuit's order, and a proof of zeros.
struct Echo(&'static [&'static str]);

impl PlonkProve for Echo {
    fn prove(&self, witness: &Witness) -> Result<PlonkProof, SendError> {
        let w: serde_json::Value = serde_json::from_slice(witness.as_bytes()).expect("the witness is JSON");
        let public_inputs = self.0.iter().map(|name| word(w[*name].as_str().unwrap_or_else(|| panic!("no field {name}")))).collect();
        Ok(PlonkProof { proof: [0u8; 512], public_inputs })
    }
}

/// A witness number (`0x` hex field element, or decimal) as a 32-byte big-endian word.
fn word(s: &str) -> Field {
    let mut out = [0u8; 32];
    match s.strip_prefix("0x") {
        Some(hex) => {
            assert_eq!(hex.len(), 64, "a field element is 32 bytes");
            for (i, byte) in out.iter_mut().enumerate() {
                *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap();
            }
        }
        None => out[16..].copy_from_slice(&s.parse::<u128>().unwrap().to_be_bytes()),
    }
    out
}

fn note(h: &mut Hasher, pk: Field, amount: u64, stamp: u32, seed: u8, leaf: u64) -> Note {
    let mut n = Note::new(h, pk, amount, [seed & 0x0f; 32], stamp).unwrap();
    n.leaf_index = Some(leaf);
    n
}

/// The membership proofs of a tree whose only leaves are `notes[0]` and (if any) `notes[1]`, at positions 0 and 1.
fn memberships(h: &mut Hasher, notes: &[Note]) -> Vec<Membership> {
    assert!(notes.len() <= 2);
    let mut zero: Vec<Field> = vec![[0u8; 32]];
    for l in 0..TREE_DEPTH {
        let z = zero[l];
        zero.push(h.sponge(&[tag("AGC/v1/node"), z, z]).unwrap());
    }
    (0..notes.len())
        .map(|i| {
            let mut path = zero[..TREE_DEPTH].to_vec();
            path[0] = notes.get(i ^ 1).map_or(zero[0], |n| n.commitment);
            let mut m = Membership { root: [0u8; 32], index: i as u64, path };
            m.root = root_through(h, &notes[i].commitment, &m).unwrap();
            m
        })
        .collect()
}

/// A chain that holds, at one block, the outputs it is given and the handshake trailer the payment sent, and whose tip is deep enough to confirm them: what makes a
/// payer's pair a repeat pair. Since Story 24.7b (DW-1855) a payer confirms a first payment only where the chain holds the trailer it sent, so a chain without it
/// never makes a repeat.
struct Confirmed {
    outputs: Vec<PairOutput>,
    trailer: Option<Vec<u8>>,
}

impl PairChain for Confirmed {
    type Error = String;
    fn tip(&mut self) -> Result<u64, String> {
        Ok(CONFIRM_DEPTH)
    }
    fn block(&mut self, height: u64) -> Result<Vec<PairTx>, String> {
        Ok(if height == 1 { vec![PairTx { epoch: EPOCH, trailer: self.trailer.clone(), outputs: self.outputs.clone() }] } else { vec![] })
    }
}

/// The payment as the chain would hold it: its output commitments and the trailer it sent, read from the built payment's statement (as `story_22_3.rs::tx_of_wire` does).
fn confirmed_by(b: &BuiltPlonk) -> Confirmed {
    let trailer = match b {
        BuiltPlonk::One(b) => b.statement.trailer,
        BuiltPlonk::Two(b) => b.statement.trailer,
    };
    Confirmed {
        outputs: outputs_of(b).iter().map(|c| PairOutput { commitment: *c, ciphertext: [0; 40], tag: [0; 4] }).collect(),
        trailer: trailer.map(|t| t.to_vec()),
    }
}

/// The default send (`send::build_payment_excluding`, what `route.rs` calls) over notes of these `(amount, stamp)`s, from `payer`: a fresh payer pays a FIRST payment (with the
/// handshake), one whose pair with the recipient is confirmed pays a repeat.
fn default_send_from(payer: &mut Payer, spec: &[(u64, u32)], amount: u64) -> BuiltPlonk {
    let mut h = Hasher::new().unwrap();
    // Fixed keys, so that a second call pays the same recipient from the same wallet (a repeat payment needs the payer's pair with it).
    let alice = Keys::from_entropy(&[1u8; 32], agc_constants::Network::MainNet, &mut h).unwrap();
    let bob = Keys::from_entropy(&[2u8; 32], agc_constants::Network::MainNet, &mut h).unwrap();
    let notes: Vec<Note> = spec.iter().enumerate().map(|(i, (a, s))| note(&mut h, alice.address().pk, *a, *s, i as u8 + 1, i as u64)).collect();
    let proofs = memberships(&mut h, &notes);
    let look = |n: &Note| n.leaf_index.map(|i| proofs[i as usize].clone());
    let req = PaymentRequest { recipient: bob.pair_address().clone(), amount, city: CITY, epoch: EPOCH };
    build_payment_excluding(&mut h, &alice, payer, &notes, &[], &look, &req, &Echo(&ONE), &Echo(&TWO)).expect("a payment is built")
}

/// The commitments of the recipient and of the change of a built payment, as the chain's block would hold them.
fn outputs_of(b: &BuiltPlonk) -> Vec<Field> {
    match b {
        BuiltPlonk::One(b) => vec![b.recipient_commitment, b.change_commitment],
        BuiltPlonk::Two(b) => vec![b.recipient_commitment, b.change_commitment],
    }
}

/// The node's floor for a payment of `bytes` bytes.
fn node_floor(bytes: usize) -> u64 {
    u64::try_from(FEE_PRICE_PER_BYTE * bytes as u128).unwrap()
}

/// `fee` is the floor of a payment of `bytes` bytes: not one unit more (a tip, a rounding up) and not one less (the node would refuse it).
fn assert_exactly_the_floor(fee: u64, bytes: usize) {
    let floor = node_floor(bytes);
    assert_eq!(fee, floor, "the stock wallet pays exactly the floor of its {bytes} B");
    assert_ne!(fee, floor + 1, "a wallet paying one unit above the floor is a different, marked, fee");
    assert!(u128::from(fee - 1) < FEE_PRICE_PER_BYTE * bytes as u128, "one unit below is under the node's floor");
}

fn wire_fee(wire: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(wire[at..at + 8].try_into().unwrap())
}

/// The payer after one first payment to the fixed recipient, with that payment's outputs confirmed on a chain: its next payment to the recipient is a repeat.
fn payer_with_a_confirmed_pair() -> Payer {
    let mut payer = Payer::new();
    let first = default_send_from(&mut payer, &[(900 * COIN, 3)], 1);
    let mut chain = confirmed_by(&first);
    payer.sync(&mut chain).unwrap();
    payer
}

#[test]
fn story_22_5_the_one_input_payment_pays_exactly_the_floor() {
    // At age 12 (something owed) and at age 0 (nothing owed): the fee is the same, whatever the amount. First payment (1,551 B), then a repeat (751 B).
    for (stamp, amount) in [(3, 400 * COIN), (EPOCH, 1)] {
        for repeat in [false, true] {
            let mut payer = if repeat { payer_with_a_confirmed_pair() } else { Payer::new() };
            let BuiltPlonk::One(b) = default_send_from(&mut payer, &[(900 * COIN, stamp), (1_000 * COIN, stamp)], amount) else { panic!("one note covers it") };
            let (len, figure) = if repeat { (WIRE_LEN, 671_394) } else { (WIRE_LEN_FIRST, 1_386_594) };
            assert_eq!(b.wire.len(), len);
            assert_eq!(b.statement.trailer.is_some(), !repeat, "only a first payment carries the handshake");
            assert_eq!(b.statement.owed > 0, stamp != EPOCH, "one case owes something, the other nothing");
            assert_exactly_the_floor(wire_fee(&b.wire, OFF_FEE), b.wire.len());
            // The figures `docs/design.md` §7 states: 894 a byte.
            assert_eq!(wire_fee(&b.wire, OFF_FEE), figure);
            assert_eq!(b.statement.fee, wire_fee(&b.wire, OFF_FEE));
            assert_eq!(b.selection.fee, b.statement.fee);
            // The note pays amount + owed + fee and the rest is change: no further fee is hidden in what is left over.
            assert_eq!(b.change_note.amount, 900 * COIN - amount - b.statement.owed - b.statement.fee);
        }
    }
}

#[test]
fn story_22_5_the_two_input_payment_pays_exactly_the_floor_of_its_own_size() {
    for repeat in [false, true] {
        let mut payer = if repeat { payer_with_a_confirmed_pair() } else { Payer::new() };
        let BuiltPlonk::Two(b) = default_send_from(&mut payer, &[(300 * COIN, 3), (300 * COIN, 3)], 500 * COIN) else { panic!("only two notes cover it") };
        let (len, figure) = if repeat { (WIRE_LEN_TWO, 708_942) } else { (WIRE_LEN_TWO_FIRST, 1_424_142) };
        assert_eq!(b.wire.len(), len);
        let fee = wire_fee(&b.wire, OFF2_FEE);
        assert_exactly_the_floor(fee, b.wire.len());
        assert_eq!(fee, figure, "the figure `docs/design.md` §7 states");
        assert_eq!(b.statement.fee, fee);
        assert_eq!(b.selection.fee, fee);
        assert_eq!(b.change_note.amount, 600 * COIN - 500 * COIN - b.statement.owed_a - b.statement.owed_b - fee);
        // The wrong rule this catches: charging the two-input payment the one-input size.
        assert_ne!(fee, node_floor(if repeat { WIRE_LEN } else { WIRE_LEN_FIRST }));
    }
}

#[test]
fn story_22_5_the_sweep_pays_exactly_the_floor() {
    // Swept in the epoch of the release (nothing owed) and 12 epochs late (something owed). A sweep makes no pair, so it is never 1,551 B.
    for stamp in [EPOCH, EPOCH - 12] {
        let mut h = Hasher::new().unwrap();
        let (entropy, me) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
        let c = [1u8; 32];
        let sk = Keys::award_secret(&entropy, agc_constants::Network::MainNet, &c).unwrap();
        let pk = Keys::award_pk(&entropy, agc_constants::Network::MainNet, &c, &mut h).unwrap();
        let release = note(&mut h, pk, 900 * COIN, stamp, 1, 0);
        let plan = plan_sweep(std::slice::from_ref(&release), &[pk], EPOCH).unwrap();
        assert_eq!(plan.owed > 0, stamp != EPOCH);
        assert_exactly_the_floor(plan.fee, WIRE_LEN);
        let proofs = memberships(&mut h, std::slice::from_ref(&release));
        let look = |n: &Note| n.leaf_index.map(|i| proofs[i as usize].clone());
        let b = build_sweep(&mut h, &me, &release, &sk, EPOCH, plan.city, &look, &Echo(&ONE)).expect("a sweep is built");
        assert_eq!(b.wire.len(), WIRE_LEN);
        assert_exactly_the_floor(wire_fee(&b.wire, OFF_FEE), b.wire.len());
        assert_eq!(wire_fee(&b.wire, OFF_FEE), plan.fee);
    }
}
