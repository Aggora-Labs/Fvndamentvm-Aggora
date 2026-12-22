//! Story 14.7 (migrated by Story 24.7a to the pair-key format): the wallet's TWO-input PLONK path: 793 B with a repeat payment, 1,593 B with a first one (D-848). `[CANDIDATE]`: nothing clears I-9.
//!
//! The selection rule is tested with counting provers (no proving: each records that it was asked); the real two-input payment goes through the REAL pinned
//! `agc_prover -circuit two` and is checked by the Story 14.5 verifier's second shape under the pinned two-input key.
mod common;

use common::*;
use std::cell::Cell;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use wallet::hash::{tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::pair_state::Payer;
use wallet::plonk::pay::{
    build_payment_plonk, select_pair_excluding, spend_two, statement_of_wire2, verify_wire2, BuiltPlonk, OFF2_CITY_A, OFF2_CITY_B, OFF2_CT0, OFF2_EPOCH, OFF2_FEE, OFF2_FLAG, OFF2_NULLIFIER_A,
    OFF2_NULLIFIER_B, OFF2_OUT0, OFF2_OWED_A, OFF2_OWED_B, OFF2_TAG1, OFF2_TRAILER, WIRE_LEN, WIRE_LEN_FIRST, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST,
};
use wallet::plonk::prover::{Circuit, PinnedProver, PlonkProof, PlonkProve, Pins, Witness};
use wallet::send::{fee_for_size, select_note_excluding, Membership, PaymentRequest, SendError, TREE_DEPTH};

const COIN: u64 = 1_000_000_000;

/// A prover that records that it was asked, and fails: enough to see WHICH circuit the wallet chose.
struct Counting {
    calls: Cell<u32>,
}
impl Counting {
    fn new() -> Counting {
        Counting { calls: Cell::new(0) }
    }
}
impl PlonkProve for Counting {
    fn prove(&self, _w: &Witness) -> Result<PlonkProof, SendError> {
        self.calls.set(self.calls.get() + 1);
        Err(SendError::ProverExit { name: "counting_standin".into(), code: -1 })
    }
}

struct World {
    h: Hasher,
    alice: Keys,
    bob: Keys,
    notes: Vec<Note>,
    levels: Vec<Vec<Field>>,
    zero: Vec<Field>,
}

/// Alice holds notes of the given amounts (stamps 3, 4, ...) at leaves 0, 1, ... of ONE tree whose other leaves are empty; Bob is the payee.
fn world(amounts: &[u64]) -> World {
    let mut h = Hasher::new().unwrap();
    let (_, alice) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let (_, bob) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let mut notes = vec![];
    for (i, a) in amounts.iter().enumerate() {
        let mut r = [0u8; 32];
        r[31] = 70 + i as u8;
        let mut n = Note::new(&mut h, alice.address().pk, *a, r, 3 + i as u32).unwrap();
        n.leaf_index = Some(i as u64);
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
    World { h, alice, bob, notes, levels, zero }
}

fn membership_in(levels: &[Vec<Field>], zero: &[Field], n: &Note) -> Option<Membership> {
    let mut idx = n.leaf_index? as usize;
    let index = idx as u64;
    let mut path = vec![];
    for l in 0..TREE_DEPTH {
        path.push(levels[l].get(idx ^ 1).copied().unwrap_or(zero[l]));
        idx >>= 1;
    }
    Some(Membership { root: levels[TREE_DEPTH][0], index, path })
}

fn request(w: &World, amount: u64) -> PaymentRequest {
    PaymentRequest { recipient: w.bob.pair_address().clone(), amount, city: 12345, epoch: 15 }
}

fn run(w: &mut World, amount: u64, one: &dyn PlonkProve, two: &dyn PlonkProve) -> Result<BuiltPlonk, SendError> {
    let req = request(w, amount);
    let World { h, alice, notes, levels, zero, .. } = w;
    let look = |n: &Note| membership_in(levels, zero, n);
    // A fresh payer holds no pair with Bob: every build here is a FIRST payment (the handshake trailer is 800 B more, and so is the fee floor).
    build_payment_plonk(h, alice, &mut Payer::new(), notes, &[], &look, &req, one, two)
}

// ---- the selection rule -------------------------------------------------------------------------------------------------------------------------

#[test]
fn one_note_that_can_pay_uses_the_one_input_circuit_only() {
    let mut w = world(&[300 * COIN, 800 * COIN]);
    let (one, two) = (Counting::new(), Counting::new());
    let e = run(&mut w, 500 * COIN, &one, &two).unwrap_err();
    assert!(matches!(e, SendError::ProverExit { .. }), "{e}");
    assert_eq!((one.calls.get(), two.calls.get()), (1, 0), "the 800 AGC note pays alone: the one-input prover, never the two-input one");
}

#[test]
fn no_single_note_but_two_that_cover_it_uses_the_two_input_circuit() {
    let mut w = world(&[300 * COIN, 400 * COIN]);
    let (one, two) = (Counting::new(), Counting::new());
    let e = run(&mut w, 500 * COIN, &one, &two).unwrap_err();
    assert!(matches!(e, SendError::ProverExit { .. }), "{e}");
    assert_eq!((one.calls.get(), two.calls.get()), (0, 1), "no single note covers 500 AGC + owed + fee, the pair does: the two-input prover only");
    // the pair chosen is the two notes, once each, with each note's own age and owed
    let sel = select_pair_excluding(&w.notes, 15, 500 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &[]).unwrap();
    assert_eq!((sel.a, sel.b), (0, 1));
    assert_eq!((sel.age_a, sel.age_b), (12, 11));
    assert!(sel.owed_a > 0 && sel.owed_b > 0);
}

#[test]
fn when_no_two_notes_cover_it_the_wallet_refuses_by_insufficient_and_never_pads() {
    let mut w = world(&[300 * COIN, 400 * COIN]);
    let (one, two) = (Counting::new(), Counting::new());
    let e = run(&mut w, 690 * COIN, &one, &two).unwrap_err();
    assert!(matches!(e, SendError::Insufficient { .. }), "{e}");
    assert_eq!((one.calls.get(), two.calls.get()), (0, 0), "nothing is proved");
    // three notes would cover it; the circuit takes two, so this is refused too (more transactions, not a third input)
    let mut w = world(&[300 * COIN, 300 * COIN, 300 * COIN]);
    let e = run(&mut w, 700 * COIN, &one, &two).unwrap_err();
    assert!(matches!(e, SendError::Insufficient { .. }), "{e}");
    assert_eq!((one.calls.get(), two.calls.get()), (0, 0));
    // and a lone note is never paired with a dummy
    let mut w = world(&[400 * COIN]);
    let e = run(&mut w, 450 * COIN, &one, &two).unwrap_err();
    assert!(matches!(e, SendError::Insufficient { .. }), "{e}");
    assert_eq!((one.calls.get(), two.calls.get()), (0, 0));
}

#[test]
fn the_pair_never_names_one_note_twice_and_prefers_notes_that_are_not_new() {
    let mut w = world(&[300 * COIN, 400 * COIN, 350 * COIN]);
    w.notes[2].stamp = 15; // received this epoch (age 0)
    let n2 = w.notes[2].clone();
    let mut h = Hasher::new().unwrap();
    w.notes[2] = Note::new(&mut h, n2.pk, n2.amount, n2.r, 15).unwrap();
    let sel = select_pair_excluding(&w.notes, 15, 500 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &[]).unwrap();
    assert_ne!(sel.a, sel.b);
    assert_eq!((sel.a, sel.b), (0, 1), "the pair of two older notes, not the pair with the new one");
    assert!(sel.warning.is_none());
    // an excluded key (an award key) is never selected
    let ex = [w.notes[0].pk];
    assert!(matches!(select_pair_excluding(&w.notes, 15, 500 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &ex), Err(SendError::Insufficient { .. })));
}

#[test]
fn the_two_input_layout_is_793_bytes_with_281_before_the_proof_and_1593_for_a_first_payment() {
    // A repeat payment is 793 B, a first payment carries the 800 B handshake trailer (1,593 B); the one-input shapes are 751 and 1,551 B (D-848, D-904).
    assert_eq!((WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST, WIRE_LEN, WIRE_LEN_FIRST), (793, 1_593, 751, 1_551));
    assert_eq!(OFF2_TRAILER, 281, "281 B before the trailer, and 512 B of proof after it");
    assert_eq!(WIRE_LEN_TWO, OFF2_TRAILER + 512);
    assert_eq!(OFF2_NULLIFIER_A, 32);
    assert_eq!(OFF2_NULLIFIER_B, 64);
    // The tuples keep a city and an owed each; the age is no longer among them (a private witness): the city follows the epoch and the owed follows the city.
    assert_eq!((OFF2_EPOCH, OFF2_CITY_A, OFF2_OWED_A, OFF2_CITY_B, OFF2_OWED_B, OFF2_FEE, OFF2_FLAG), (160, 164, 166, 174, 176, 184, 192));
}

/// Several pairs cover the amount: the pair with the SMALLEST total is chosen (not the first found, not the largest).
#[test]
fn the_smallest_total_pair_is_chosen_among_several_that_cover() {
    let w = world(&[300 * COIN, 400 * COIN, 350 * COIN, 600 * COIN]);
    let fee = fee_for_size(WIRE_LEN_TWO_FIRST);
    // no single note covers 600 AGC + owed + fee; every pair does; the totals are 700, 650, 900, 750, 1000, 950
    assert!(matches!(select_note_excluding(&w.notes, 15, 600 * COIN, fee_for_size(WIRE_LEN_FIRST), &[]), Err(SendError::Insufficient { .. })));
    let sel = select_pair_excluding(&w.notes, 15, 600 * COIN, fee, &[]).unwrap();
    assert_eq!((sel.a, sel.b), (0, 2), "300 + 350 = 650 is the smallest total that covers");
    // a different amount moves the winner: 650 AGC needs more than 650 in total, so (300, 400) = 700 is the smallest that covers
    let sel = select_pair_excluding(&w.notes, 15, 650 * COIN, fee, &[]).unwrap();
    assert_eq!((sel.a, sel.b), (0, 1));
}

/// A note older than the k tree's last age (`MAX_AGE`, 8,191 epochs: the circuit's private lookup holds no `k` beyond it) is skipped by the SELECTOR, so a payable pair of
/// in-range notes is chosen and a pair that needs the old note is `Insufficient` (not a late `TooOld`). Stated plainly: this pins the PROPERTY, not the `.filter` in
/// `select_pair_excluding`: past the k table `owed` is the whole note, so such a note never covers anything and the filter's removal is an equivalent mutant (it only
/// avoids pricing it). (The old rule's bound was the wire's 2-byte age, 65,535 epochs; the age is no longer on the wire, Story 24.7a.)
#[test]
fn the_selector_skips_a_note_older_than_the_k_trees_last_age() {
    assert_eq!(wallet::send::MAX_AGE, 8_191);
    let epoch = 70_000u32;
    let mut w = world(&[300 * COIN, 400 * COIN, 350 * COIN]);
    let mut h = Hasher::new().unwrap();
    let restamp = |h: &mut Hasher, n: &Note, stamp: u32| Note::new(h, n.pk, n.amount, n.r, stamp).unwrap();
    // note 0 is 69,997 epochs old (beyond the k tree); notes 1 and 2 are 10 and 11 epochs old
    let (n0, n1, n2) = (w.notes[0].clone(), w.notes[1].clone(), w.notes[2].clone());
    w.notes[0] = restamp(&mut h, &n0, 3);
    w.notes[1] = restamp(&mut h, &n1, epoch - 10);
    w.notes[2] = restamp(&mut h, &n2, epoch - 11);
    let fee = fee_for_size(WIRE_LEN_TWO_FIRST);
    let sel = select_pair_excluding(&w.notes, epoch, 500 * COIN, fee, &[]).unwrap();
    assert_eq!((sel.a, sel.b), (1, 2), "the pair of in-range notes; the 69,997-epoch-old note is never chosen");
    // 600 AGC needs the old note (350 + 400 does not cover it with owed and fee): refused by the selector, by name
    assert!(matches!(select_pair_excluding(&w.notes, epoch, 740 * COIN, fee, &[]), Err(SendError::Insufficient { .. })));
}

/// When every covering pair holds a note received this epoch, the pair is still chosen and carries the age-0 warning.
#[test]
fn a_pair_with_a_new_note_carries_the_age_zero_warning() {
    let mut w = world(&[300 * COIN, 400 * COIN]);
    let n1 = w.notes[1].clone();
    let mut h = Hasher::new().unwrap();
    w.notes[1] = Note::new(&mut h, n1.pk, n1.amount, n1.r, 15).unwrap(); // age 0
    let sel = select_pair_excluding(&w.notes, 15, 500 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &[]).unwrap();
    assert_eq!((sel.a, sel.b), (0, 1));
    assert_eq!(sel.age_b, 0);
    assert!(sel.warning.is_some(), "the only pair that covers holds an age-0 note: the warning must survive");
}

/// One note twice (equal commitments) is never paired with itself, whatever its total.
#[test]
fn two_notes_with_one_commitment_are_never_a_pair() {
    let mut w = world(&[300 * COIN, 300 * COIN, 400 * COIN]);
    w.notes[1] = w.notes[0].clone(); // the same note listed twice: one commitment
    assert_eq!(w.notes[0].commitment, w.notes[1].commitment);
    let sel = select_pair_excluding(&w.notes, 15, 500 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &[]).unwrap();
    assert_ne!(w.notes[sel.a].commitment, w.notes[sel.b].commitment);
    assert_eq!((sel.a, sel.b), (0, 2), "the duplicate (0, 1) has the smaller total and covers, and is skipped");
    // only the duplicate left: nothing to pair
    let mut w = world(&[300 * COIN, 300 * COIN]);
    w.notes[1] = w.notes[0].clone();
    assert!(matches!(select_pair_excluding(&w.notes, 15, 500 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &[]), Err(SendError::Insufficient { .. })));
}

/// When both paths fail, the refusal is the one-note `Insufficient`, with the SINGLE closest note's shortfall fields (pinned behaviour).
#[test]
fn when_both_paths_fail_insufficient_carries_the_single_note_fields() {
    let mut w = world(&[300 * COIN, 400 * COIN]);
    let want = match select_note_excluding(&w.notes, 15, 690 * COIN, fee_for_size(WIRE_LEN_FIRST), &[]) {
        Err(SendError::Insufficient { shortfall, needed, closest_covers, fee }) => (shortfall, needed, closest_covers, fee),
        other => panic!("{other:?}"),
    };
    let pair = match select_pair_excluding(&w.notes, 15, 690 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &[]) {
        Err(SendError::Insufficient { shortfall, needed, closest_covers, fee }) => (shortfall, needed, closest_covers, fee),
        other => panic!("{other:?}"),
    };
    assert_ne!(want, pair, "the pair's fields differ from the single note's, so the assertion below tells them apart");
    let (one, two) = (Counting::new(), Counting::new());
    match run(&mut w, 690 * COIN, &one, &two) {
        Err(SendError::Insufficient { shortfall, needed, closest_covers, fee }) => assert_eq!((shortfall, needed, closest_covers, fee), want),
        other => panic!("{other:?}"),
    }
    assert_eq!((one.calls.get(), two.calls.get()), (0, 0));
}

// ---- spend_two's refusals BEFORE a prover is asked ----------------------------------------------------------------------------------------

/// A single-leaf tree holding `n` at `index`, empty elsewhere.
fn single_leaf(w: &mut World, n: &Note, index: u64) -> Membership {
    let mut cur = n.commitment;
    let mut path = vec![];
    for l in 0..TREE_DEPTH {
        let z = w.zero[l];
        path.push(z);
        cur = if (index >> l) & 1 == 1 { w.h.sponge(&[tag("AGC/v1/node"), z, cur]).unwrap() } else { w.h.sponge(&[tag("AGC/v1/node"), cur, z]).unwrap() };
    }
    Membership { root: cur, index, path }
}

fn call_two(w: &mut World, sel: &wallet::plonk::pay::PairSelection, req: &PaymentRequest, look: &dyn Fn(&Note) -> Option<Membership>, other_keys: Option<&Keys>, p: &Counting) -> SendError {
    let World { h, alice, notes, .. } = w;
    let keys = other_keys.unwrap_or(alice);
    spend_two(h, keys, &mut Payer::new(), notes, sel, look, req, p, 0).err().expect("refused before proving")
}

#[test]
fn spend_two_refuses_before_any_prover_is_asked() {
    let mut w = world(&[300 * COIN, 400 * COIN]);
    let fee = fee_for_size(WIRE_LEN_TWO_FIRST);
    let req = request(&w, 500 * COIN);
    let sel = select_pair_excluding(&w.notes, 15, 500 * COIN, fee, &[]).unwrap();
    let p = Counting::new();
    let (levels, zero) = (w.levels.clone(), w.zero.clone());
    let honest = move |n: &Note| membership_in(&levels, &zero, n);

    // control: with honest memberships the prover IS asked (so each refusal below is the named cause, not a broken fixture)
    let e = call_two(&mut w, &sel, &req, &honest, None, &p);
    assert!(matches!(e, SendError::ProverExit { .. }), "{e}");
    assert_eq!(p.calls.get(), 1);
    let p = Counting::new();

    // two membership proofs under DIFFERENT roots (each valid for its own tree)
    let (na, nb) = (w.notes[0].clone(), w.notes[1].clone());
    let (ma, mb) = (single_leaf(&mut w, &na, 0), single_leaf(&mut w, &nb, 5));
    assert_ne!(ma.root, mb.root);
    let (na2, ma2, mb2) = (na.commitment, ma.clone(), mb.clone());
    let different_roots = move |n: &Note| Some(if n.commitment == na2 { ma2.clone() } else { mb2.clone() });
    let e = call_two(&mut w, &sel, &req, &different_roots, None, &p);
    assert!(matches!(e, SendError::BadMembership), "different roots: {e}");

    // equal leaf indices (each valid for its own tree; one root and one index together are only possible for one leaf, so this fixture also differs in root:
    // the index condition is not separable from the root condition by a witness, see the Spec Change Log)
    let mb_same = single_leaf(&mut w, &nb, 0);
    let (na3, ma3) = (na.commitment, ma.clone());
    let same_index = move |n: &Note| Some(if n.commitment == na3 { ma3.clone() } else { mb_same.clone() });
    let e = call_two(&mut w, &sel, &req, &same_index, None, &p);
    assert!(matches!(e, SendError::BadMembership), "equal indices: {e}");

    // a membership that does not lead from its note to its root
    let (levels, zero) = (w.levels.clone(), w.zero.clone());
    let broken = move |n: &Note| membership_in(&levels, &zero, n).map(|mut m| { m.path[3][0] ^= 1; m });
    assert!(matches!(call_two(&mut w, &sel, &req, &broken, None, &p), SendError::BadMembership));

    // a fee that is not a two-input first payment's
    let mut bad = sel.clone();
    bad.fee = fee + 1;
    let e = call_two(&mut w, &bad, &req, &honest, None, &p);
    assert!(matches!(&e, SendError::SelfCheck(m) if m.contains("different fee")), "{e}");

    // a selection inconsistent with the notes' owed and age at this epoch
    let mut bad = sel.clone();
    bad.owed_a += 1;
    let e = call_two(&mut w, &bad, &req, &honest, None, &p);
    assert!(matches!(&e, SendError::SelfCheck(m) if m.contains("does not match the notes")), "{e}");
    let mut bad = sel.clone();
    bad.age_b += 1;
    let e = call_two(&mut w, &bad, &req, &honest, None, &p);
    assert!(matches!(&e, SendError::SelfCheck(m) if m.contains("does not match the notes")), "{e}");

    // the same note twice
    let mut bad = sel.clone();
    bad.b = bad.a;
    let e = call_two(&mut w, &bad, &req, &honest, None, &p);
    assert!(matches!(&e, SendError::SelfCheck(m) if m.contains("two different notes")), "{e}");

    // notes that are not this wallet's
    let e = {
        let mut h2 = Hasher::new().unwrap();
        let (_, mallory) = Keys::generate(agc_constants::Network::MainNet, &mut h2).unwrap();
        call_two(&mut w, &sel, &req, &honest, Some(&mallory), &p)
    };
    assert!(matches!(e, SendError::NotMyNote), "{e}");

    // a zero amount and a city off the roster
    let mut r0 = request(&w, 0);
    assert!(matches!(call_two(&mut w, &sel, &r0, &honest, None, &p), SendError::ZeroAmount));
    r0 = request(&w, 500 * COIN);
    r0.city = 1 << 20;
    assert!(matches!(call_two(&mut w, &sel, &r0, &honest, None, &p), SendError::CityNotOnRoster(_)));

    assert_eq!(p.calls.get(), 0, "no refusal above reached the prover");
}

/// A note older than the k tree's last age is refused as TooOld BEFORE any table lookup, and the prover is never asked.
#[test]
fn a_note_older_than_the_k_trees_last_age_is_refused_too_old_before_proving() {
    let mut w = world(&[300 * COIN, 400 * COIN]);
    let sel = select_pair_excluding(&w.notes, 15, 500 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &[]).unwrap();
    let mut req = request(&w, 500 * COIN);
    req.epoch = 70_000; // ages 69,997 and 69,996, above MAX_AGE (8,191)
    let (levels, zero) = (w.levels.clone(), w.zero.clone());
    let honest = move |n: &Note| membership_in(&levels, &zero, n);
    let p = Counting::new();
    let e = call_two(&mut w, &sel, &req, &honest, None, &p);
    assert!(matches!(e, SendError::TooOld(69_997)), "{e}");
    assert_eq!(p.calls.get(), 0);
}

// ---- the real prover ------------------------------------------------------------------------------------------------------------------------

fn vk2() -> agc_plonk_verifier::VerifyingKey {
    let vk = agc_plonk_verifier::VerifyingKey::from_bytes_for(agc_plonk_verifier::Shape::TwoInput, &std::fs::read(assets().join("agc_payment2.vk")).unwrap()).unwrap();
    assert_eq!(vk.fingerprint().iter().map(|b| format!("{b:02x}")).collect::<String>(), pins().vk2, "the two-input key is pinned by its fingerprint (DW-813)");
    vk
}

#[test]
fn the_pins_of_both_circuits_match_the_assets_and_each_circuit_has_its_own_keys() {
    let p = pins();
    assert_eq!(sha_hex(&std::fs::read(assets().join("agc_payment2.pk")).unwrap()), p.pk2);
    assert_eq!(sha_hex(&std::fs::read(assets().join("agc_payment2.vk")).unwrap()), p.vk2);
    // Story 24.7a moved both circuits (`circuits/plonk/results/setup-24-7a.txt`): the one-input keys of Story 14.4 and the two-input keys of Story 14.7 are history.
    assert!(p.pk.starts_with("9649f53f") && p.vk.starts_with("f23f200e"), "the new one-input circuit's keys");
    assert!(p.pk2.starts_with("3680d1f4") && p.vk2.starts_with("bb483429"), "the new two-input circuit's keys");
    assert_ne!(p.vk, p.vk2);
}

/// The real thing: two notes, the REAL two-input prover, the node-side library under the pinned two-input key, every field bound.
#[test]
fn a_real_two_input_payment_is_built_proved_and_verified_and_every_tuple_is_bound() {
    let mut w = world(&[300 * COIN, 400 * COIN]);
    let (one, real) = (Counting::new(), prover2());
    let t = std::time::Instant::now();
    let built = match run(&mut w, 500 * COIN, &one, &real).expect("a 1,593 B first payment is built") {
        BuiltPlonk::Two(b) => b,
        BuiltPlonk::One(_) => panic!("the one-input circuit was chosen when no single note could pay"),
    };
    println!("two-input build + prove through the pinned prover: {:?}", t.elapsed());
    assert_eq!(one.calls.get(), 0);
    assert_eq!(built.wire.len(), WIRE_LEN_TWO_FIRST);
    assert_eq!(built.statement.words().unwrap().len(), 13);
    let vk = vk2();
    let s = verify_wire2(&vk, &built.wire).expect("the node-side check accepts it");
    assert_eq!(s, built.statement);
    assert_eq!(statement_of_wire2(&built.wire).unwrap().words(), built.statement.words());
    // The ages are private (Story 24.7a) and are the selection's, 12 and 11; what the wire publishes of each input is its OWN owed. Story 14.8a: the slot is the
    // canonical order's (the note with the smaller nullifier is slot a).
    let mut ages = [built.selection.age_a, built.selection.age_b];
    ages.sort_unstable();
    assert_eq!(ages, [11, 12], "each input has its own age");
    let (mut published, mut chosen) = ([s.owed_a, s.owed_b], [built.selection.owed_a, built.selection.owed_b]);
    published.sort_unstable();
    chosen.sort_unstable();
    assert_eq!(published, chosen, "each input publishes its own owed, and no age");
    assert!(s.nf_a < s.nf_b, "the pair is in its one order (D-813)");
    assert_ne!(s.owed_a, s.owed_b);
    // change: both inputs, once each
    let total = 700 * COIN;
    assert_eq!(built.change_note.amount, total - 500 * COIN - s.owed_a - s.owed_b - s.fee);
    // a flipped byte in each tuple field, the second nullifier, the fee, an output's commitment, a ciphertext, a tag and the handshake trailer is refused
    for (what, off) in [
        ("city_b", OFF2_CITY_B),
        ("owed_b", OFF2_OWED_B),
        ("nullifier_b", OFF2_NULLIFIER_B),
        ("fee", OFF2_FEE),
        ("out0", OFF2_OUT0),
        ("ciphertext0", OFF2_CT0),
        ("tag1", OFF2_TAG1),
        ("trailer", OFF2_TRAILER + 5),
    ] {
        let mut bad = built.wire.clone();
        bad[off] ^= 1;
        assert!(verify_wire2(&vk, &bad).is_err(), "a flipped {what} verifies");
    }
    // the one-input key refuses it, and the two-input proof is no one-input payment
    let one_vk = agc_plonk_verifier::VerifyingKey::from_bytes(&std::fs::read(assets().join("agc_payment.vk")).unwrap()).unwrap();
    assert!(agc_plonk_verifier::verify(&one_vk, &built.wire[built.wire.len() - 512..], &s.words().unwrap()).is_err());
}

// ---- the pins and the selector -----------------------------------------------------------------------------------------------------------------------

fn tmp(label: &str) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let d = std::env::temp_dir().join(format!("agc-plonk2-test-{label}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    std::fs::create_dir_all(&d).unwrap();
    std::fs::set_permissions(&d, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap(); // the wallet refuses a group-writable directory (Story 16.10)
    d
}

fn link_assets(d: &std::path::Path, files: &[&str]) {
    for f in files {
        std::os::unix::fs::symlink(assets().join(f), d.join(f)).unwrap();
    }
}

#[test]
fn a_wrong_two_input_key_hash_is_refused_by_name_before_the_prover_starts() {
    let d = tmp("pin");
    link_assets(&d, &["agc_prover", "agc_payment2.pk", "agc_payment2.vk"]);
    let wrong = Pins { pk2: "0".repeat(64), ..pins() };
    let e = PinnedProver::at(d.clone(), wrong).for_circuit(Circuit::Two).check().err().expect("the key is refused");
    assert!(matches!(e, SendError::KeyHashMismatch { which: "proving", .. }), "{e}");
    assert!(e.to_string().contains("PLONK2_PK_SHA256"), "{e}");
    let wrong = Pins { vk2: "0".repeat(64), ..pins() };
    let e = PinnedProver::at(d, wrong).for_circuit(Circuit::Two).check().err().expect("the key is refused");
    assert!(matches!(e, SendError::KeyHashMismatch { which: "verifying", .. }), "{e}");
}

#[test]
fn the_other_circuits_key_under_the_right_hash_is_refused_by_shape() {
    // the one-input verifying key, presented (and pinned) as the two-input key: the hash matches the pin, the verifier's shape check does not
    let d = tmp("shape");
    link_assets(&d, &["agc_prover", "agc_payment2.pk"]);
    std::fs::copy(assets().join("agc_payment.vk"), d.join("agc_payment2.vk")).unwrap();
    let p = Pins { vk2: pins().vk, ..pins() };
    let e = PinnedProver::at(d, p).for_circuit(Circuit::Two).check().err().expect("the key is refused");
    assert!(matches!(e, SendError::KeyWrongCircuit(_)), "{e}");
    assert!(e.to_string().contains("NbPublicVariables is not 13"), "{e}");
    // and the other way round, for the one-input prover
    let d = tmp("shape2");
    link_assets(&d, &["agc_prover", "agc_payment.pk"]);
    std::fs::copy(assets().join("agc_payment2.vk"), d.join("agc_payment.vk")).unwrap();
    let p = Pins { vk: pins().vk2, ..pins() };
    let e = PinnedProver::at(d, p).check().err().expect("the key is refused");
    assert!(matches!(e, SendError::KeyWrongCircuit(_)), "{e}");
}

#[test]
fn the_prover_is_told_which_circuit_by_an_explicit_argument() {
    let obs = tmp("obs");
    let script = format!("#!/bin/bash\ntr '\\0' '\\n' < /proc/$$/cmdline > '{}/cmdline'\ncat > /dev/null\necho 'agc_prover: error: prove_failed' >&2\nexit 24\n", obs.display());
    for (circuit, flag, pk, vk) in [(Circuit::One, "one", pins().pk, pins().vk), (Circuit::Two, "two", pins().pk2, pins().vk2)] {
        let d = tmp("flag");
        std::fs::write(d.join("agc_prover"), &script).unwrap();
        std::fs::set_permissions(d.join("agc_prover"), std::fs::Permissions::from_mode(0o755)).unwrap();
        link_assets(&d, &[&format!("{}.pk", circuit.key_stem()), &format!("{}.vk", circuit.key_stem())]);
        let p = Pins { prover: sha_hex(script.as_bytes()), ..pins() };
        let e = PinnedProver::at(d, p).for_circuit(circuit).prove(&Witness::from_json(zeroize::Zeroizing::new(b"{}".to_vec()))).unwrap_err();
        assert!(matches!(e, SendError::ProverExit { .. }), "{e}");
        let args = std::fs::read_to_string(obs.join("cmdline")).unwrap();
        let args: Vec<&str> = args.lines().collect();
        let at = args.iter().position(|a| *a == "-circuit").expect("-circuit is passed");
        assert_eq!(args[at + 1], flag);
        assert!(args.contains(&pk.as_str()) && args.contains(&vk.as_str()), "the circuit's own pins are the arguments: {args:?}");
    }
}

// ---- Story 14.8a: the default send's fallback, the pair's ONE order, and the wallet obligations W-1 to W-3 ------------------------------------------

/// A prover that records the witness it was handed (the JSON `agc_prover` reads), and fails: enough to read which circuit was chosen and in what order the
/// wallet put the two inputs, without proving.
struct Capturing {
    seen: std::cell::RefCell<Vec<serde_json::Value>>,
}
impl Capturing {
    fn new() -> Capturing {
        Capturing { seen: std::cell::RefCell::new(vec![]) }
    }
}
impl PlonkProve for Capturing {
    fn prove(&self, w: &Witness) -> Result<PlonkProof, SendError> {
        self.seen.borrow_mut().push(serde_json::from_slice(w.as_bytes()).expect("the witness is JSON"));
        Err(SendError::ProverExit { name: "capturing_standin".into(), code: -1 })
    }
}

fn field_of(v: &serde_json::Value, key: &str) -> Field {
    let s = v[key].as_str().unwrap_or_else(|| panic!("{key}"));
    let h = s.strip_prefix("0x").unwrap_or(s);
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

/// The DEFAULT send (`send::build_payment_excluding`, Story 14.8a): one note that covers it uses the one-input prover; no single note but a pair falls back
/// to the two-input prover; neither is `Insufficient`, with nothing proved.
#[test]
fn a_send_that_one_note_cannot_pay_falls_back_to_two() {
    for (amounts, amount, calls) in [(vec![300 * COIN, 800 * COIN], 500 * COIN, (1, 0)), (vec![300 * COIN, 400 * COIN], 500 * COIN, (0, 1)), (vec![300 * COIN, 400 * COIN], 690 * COIN, (0, 0))] {
        let mut w = world(&amounts);
        let req = request(&w, amount);
        let World { h, alice, notes, levels, zero, .. } = &mut w;
        let look = |n: &Note| membership_in(levels, zero, n);
        let (one, two) = (Counting::new(), Counting::new());
        let r = wallet::send::build_payment_excluding(h, alice, &mut Payer::new(), notes, &[], &look, &req, &one, &two);
        assert_eq!((one.calls.get(), two.calls.get()), calls, "{amounts:?} paying {amount}");
        match calls {
            (0, 0) => assert!(matches!(r, Err(SendError::Insufficient { .. })), "never a pad"),
            _ => assert!(matches!(r, Err(SendError::ProverExit { .. }))),
        }
    }
}

/// ⭐ D-813 item 3: the pair has ONE order, strictly ascending nullifiers. Whatever order the notes sit in, the wallet puts the note with the smaller
/// nullifier in slot a, with ITS OWN membership, age and owed; and the node-view refuses an unordered pair, or a city off the roster on either tuple.
#[test]
fn the_pair_is_ordered_by_nullifier() {
    for amounts in [[300 * COIN, 400 * COIN], [400 * COIN, 300 * COIN]] {
        let mut w = world(&amounts);
        let req = request(&w, 500 * COIN);
        let World { h, alice, notes, levels, zero, .. } = &mut w;
        let look = |n: &Note| membership_in(levels, zero, n);
        let two = Capturing::new();
        let sel = select_pair_excluding(notes, 15, 500 * COIN, fee_for_size(WIRE_LEN_TWO_FIRST), &[]).unwrap();
        let _ = spend_two(h, alice, &mut Payer::new(), notes, &sel, &look, &req, &two, 0);
        let seen = two.seen.borrow();
        let wj = &seen[0];
        let (na, nb) = (field_of(wj, "nf_a"), field_of(wj, "nf_b"));
        assert!(na < nb, "strictly ascending as 32-byte big-endian values: {amounts:?}");
        // Slot a is the note whose nullifier is the smaller, with its own amount and age.
        let sk = *alice.spend_key();
        let nf = |n: &Note, h: &mut Hasher| n.nullifier(h, &sk).unwrap();
        let (n0, n1) = (nf(&notes[0], h), nf(&notes[1], h));
        let a = if n0 < n1 { &notes[0] } else { &notes[1] };
        assert_eq!(na, n0.min(n1));
        assert_eq!(wj["amount_a"].as_str().unwrap(), a.amount.to_string(), "the amount travels with its nullifier");
        assert_eq!(wj["age_a"].as_str().unwrap(), (15 - a.stamp).to_string(), "and so does the age");
    }
    // The node-view refuses what the node refuses before any proof.
    let mut wire = vec![0u8; WIRE_LEN_TWO];
    assert!(matches!(statement_of_wire2(&wire), Err(wallet::plonk::pay::WireRefusal::NullifiersNotCanonical)), "equal nullifiers");
    wire[64 + 31] = 1; // nullifier_b = 1 > nullifier_a = 0
    wire[OFF2_CITY_B..OFF2_CITY_B + 2].copy_from_slice(&(wallet::send::ROSTER_SIZE as u16).to_le_bytes());
    assert!(matches!(statement_of_wire2(&wire), Err(wallet::plonk::pay::WireRefusal::CityNotOnRoster { slot: 'b', city: 28_414 })));
    let mut swapped = vec![0u8; WIRE_LEN_TWO];
    swapped[32 + 31] = 2;
    swapped[64 + 31] = 1;
    assert!(matches!(statement_of_wire2(&swapped), Err(wallet::plonk::pay::WireRefusal::NullifiersNotCanonical)), "a > b");
}

/// W-1/W-2 (`docs/wallet/wallet-ux.md`): the default send's PAIR never takes an award note: with the award key excluded, the two ordinary notes pay; with only
/// one ordinary note beside the award note, nothing is built (`Insufficient`), never a pair with the award note.
#[test]
fn a_pair_never_takes_an_award_note() {
    let mut w = world(&[300 * COIN, 400 * COIN, 250 * COIN]);
    let mut h = Hasher::new().unwrap();
    let (entropy, _) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let award_pk = Keys::award_pk(&entropy, agc_constants::Network::MainNet, &[9u8; 32], &mut h).unwrap();
    // Note 1 is an award (release) note: paid to the per-award key.
    let n1 = w.notes[1].clone();
    let mut award = Note::new(&mut h, award_pk, n1.amount, n1.r, n1.stamp).unwrap();
    award.leaf_index = n1.leaf_index;
    w.notes[1] = award;
    let req = request(&w, 500 * COIN);
    let World { h: wh, alice, notes, levels, zero, .. } = &mut w;
    let look = |n: &Note| membership_in(levels, zero, n);
    let two = Capturing::new();
    let one = Counting::new();
    let _ = wallet::send::build_payment_excluding(wh, alice, &mut Payer::new(), notes, &[award_pk], &look, &req, &one, &two);
    let seen = two.seen.borrow();
    assert_eq!(seen.len(), 1, "the pair of the two ordinary notes");
    let amounts: Vec<String> = [&seen[0]["amount_a"], &seen[0]["amount_b"]].iter().map(|v| v.as_str().unwrap().to_string()).collect();
    assert!(amounts.contains(&(300 * COIN).to_string()) && amounts.contains(&(250 * COIN).to_string()), "{amounts:?}");
    assert!(!amounts.contains(&(400 * COIN).to_string()), "never the award note");
    // With only one ordinary note beside the award note: Insufficient, nothing proved.
    let mut w = world(&[300 * COIN, 400 * COIN]);
    let n1 = w.notes[1].clone();
    let mut award = Note::new(&mut h, award_pk, n1.amount, n1.r, n1.stamp).unwrap();
    award.leaf_index = n1.leaf_index;
    w.notes[1] = award;
    let req = request(&w, 500 * COIN);
    let World { h: wh, alice, notes, levels, zero, .. } = &mut w;
    let look = |n: &Note| membership_in(levels, zero, n);
    let (one, two) = (Counting::new(), Counting::new());
    let r = wallet::send::build_payment_excluding(wh, alice, &mut Payer::new(), notes, &[award_pk], &look, &req, &one, &two);
    assert!(matches!(r, Err(SendError::Insufficient { .. })), "{r:?}");
    assert_eq!((one.calls.get(), two.calls.get()), (0, 0));
}

/// W-2: a sweep stays ONE note alone: it plans one award note and proves it with the one-input circuit (the witness has one nullifier), never paired.
#[test]
fn a_sweep_stays_one_note_alone() {
    let mut h = Hasher::new().unwrap();
    let (entropy, me) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let c = [7u8; 32];
    let award_pk = Keys::award_pk(&entropy, agc_constants::Network::MainNet, &c, &mut h).unwrap();
    let sk = Keys::award_secret(&entropy, agc_constants::Network::MainNet, &c).unwrap();
    // Two award notes of one award key: each is swept alone, never together.
    let mut notes = vec![];
    for i in 0..2u8 {
        let mut r = [0u8; 32];
        r[31] = 90 + i;
        let mut n = Note::new(&mut h, award_pk, 200 * COIN, r, 15).unwrap();
        n.leaf_index = Some(u64::from(i));
        notes.push(n);
    }
    let w = world(&[]);
    let mut levels = vec![notes.iter().map(|n| n.commitment).collect::<Vec<_>>()];
    for l in 0..TREE_DEPTH {
        let prev = levels[l].clone();
        let next = (0..prev.len()).step_by(2).map(|i| h.sponge(&[tag("AGC/v1/node"), prev[i], prev.get(i + 1).copied().unwrap_or(w.zero[l])]).unwrap()).collect();
        levels.push(next);
    }
    let plan = wallet::send::plan_sweep(&notes, &[award_pk], 15).unwrap();
    let one = Capturing::new();
    let look = |n: &Note| membership_in(&levels, &w.zero, n);
    let _ = wallet::send::build_sweep(&mut h, &me, &notes[plan.note_index], &sk, 15, plan.city, &look, &one);
    let seen = one.seen.borrow();
    assert_eq!(seen.len(), 1);
    assert!(seen[0].get("nullifier").is_some() && seen[0].get("nf_b").is_none(), "a one-input witness: one note");
}
