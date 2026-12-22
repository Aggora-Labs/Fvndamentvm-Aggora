// Copyright 2026. The AggoraCoin Project
//
// Story 14.8a (D-234 section 3, D-222 item 1, D-813): **the TWO-input payment under the REAL verifier and its own compiled-in key.** The payments here
// are committed public data: `plonk-verifier/corpus/payments2.txt` (the pair-key two-input wires, 793 B or 1,593 B, and the thirteen words each proof verifies under, made by the wallet
// through the pinned two-input prover: `wallet/tests/plonk2_corpus.rs` regenerates it, Story 24.7a P6) and the oracle's `plonk-verifier/corpus2/corpus2.txt` (gnark's
// own verdicts on honest and attacked two-input proofs). Every test runs the validator `PaymentValidator::new()` builds: both compiled-in keys, each
// pinned by its sha256.
use super::*;
use crate::chain_storage::{nullifiers::NullifierSet, roots::RootWindow};

const CORPUS2_WIRES: &str = include_str!("../../../../../../../plonk-verifier/corpus/payments2.txt");
const CORPUS2_WIRES_PIN: &str = include_str!("../../../../../../../plonk-verifier/corpus/payments2.txt.sha256");
const ORACLE2: &str = include_str!("../../../../../../../plonk-verifier/corpus2/corpus2.txt");
const CORPUS1: &str = include_str!("../../../../../../../plonk-verifier/corpus/payments.txt");

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn words_of(s: &str) -> Vec<Field> {
    if s == "-" {
        return vec![];
    }
    s.split(',').map(|w| <[u8; 32]>::try_from(unhex(w)).unwrap()).collect()
}

struct Wire2 {
    name: String,
    wire: Vec<u8>,
    words: Vec<Field>,
}

/// The committed two-input wires: `payment2 <name> <wire 793 B or 1,593 B hex> <13 words>`.
fn wires2() -> Vec<Wire2> {
    CORPUS2_WIRES
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f[0], "payment2");
            Wire2 { name: f[1].to_string(), wire: unhex(f[2]), words: words_of(f[3]) }
        })
        .collect()
}

fn real() -> PaymentValidator {
    let v = PaymentValidator::new().expect("the real validator, both keys");
    assert!(v.is_real());
    v
}

/// The honest names in the committed two-input corpus (each is the wallet's own rule: canonical order, the 793 B floor).
const HONEST2: &[&str] = &["valid", "notes_reversed", "last_city", "double_spend_second"];

// ---- T1: the key row ------------------------------------------------------------------------------------------------------------------------

/// The two-input key is the pinned one, in four places (the literal, the committed `.sha256`, `toolchain/pins.env`'s `PLONK2_VK_SHA256`, the genesis
/// manifest's `artifact.verification_key_two_input.sha256`, which renders from the literal), it parses as the 13-input shape, and the validator builds on
/// both keys.
#[test]
fn story_14_8a_the_two_input_key_is_pinned_and_compiled_in() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
    let file = std::fs::read_to_string(format!("{root}/circuits/plonk/vk/agc_payment2.vk.sha256")).expect("the .sha256 file");
    assert_eq!(file.split_whitespace().next(), Some(GENESIS_VK_TWO_INPUT_SHA256));
    let pins = std::fs::read_to_string(format!("{root}/toolchain/pins.env")).expect("pins.env");
    let pin = pins.lines().find_map(|l| l.strip_prefix("PLONK2_VK_SHA256=")).expect("PLONK2_VK_SHA256");
    assert_eq!(pin.trim(), GENESIS_VK_TWO_INPUT_SHA256);
    assert_eq!(hex::encode(Sha256::digest(GENESIS_VK_TWO_INPUT)), GENESIS_VK_TWO_INPUT_SHA256, "the compiled-in bytes");
    let vk = check_vk(Shape::TwoInput, GENESIS_VK_TWO_INPUT, GENESIS_VK_TWO_INPUT_SHA256).expect("the committed two-input key");
    assert_eq!(vk.public_inputs(), 13);
    assert_eq!(GENESIS_VK_TWO_INPUT.len(), 34_344, "gnark v0.16.4's vk of the two-input circuit");
    assert_ne!(GENESIS_VK_SHA256, GENESIS_VK_TWO_INPUT_SHA256, "two different keys");
    // The oracle's corpus was made under exactly this key.
    let oracle_vk = std::fs::read(format!("{root}/plonk-verifier/corpus2/vk2.bin")).unwrap();
    assert_eq!(oracle_vk, GENESIS_VK_TWO_INPUT);
}

/// DW-813's pattern for the second key: a flipped pin and a flipped key byte are each refused by name, at start-up, before any payment is read; each
/// key under the other shape is refused by the parser (the shape is the caller's, never inferred).
#[test]
fn story_14_8a_a_wrong_two_input_key_is_refused_at_start() {
    let wrong_pin = "00".repeat(32);
    let e = check_vk(Shape::TwoInput, GENESIS_VK_TWO_INPUT, &wrong_pin).err().expect("a flipped pin");
    assert!(e.contains("pinned fingerprint") && e.contains(GENESIS_VK_TWO_INPUT_SHA256), "{e}");
    let mut flipped_pin = GENESIS_VK_TWO_INPUT_SHA256.to_string().into_bytes();
    flipped_pin[0] = if flipped_pin[0] == b'b' { b'c' } else { b'b' };
    assert!(check_vk(Shape::TwoInput, GENESIS_VK_TWO_INPUT, std::str::from_utf8(&flipped_pin).unwrap()).is_err(), "one hex digit of the pin");
    for at in [0usize, 7, 31, 32, 100, 1_000, 34_000, GENESIS_VK_TWO_INPUT.len() - 1] {
        let mut corrupted = GENESIS_VK_TWO_INPUT.to_vec();
        corrupted[at] ^= 0x01;
        let e = check_vk(Shape::TwoInput, &corrupted, GENESIS_VK_TWO_INPUT_SHA256).err().unwrap_or_else(|| panic!("byte {at}"));
        assert!(e.starts_with("the verification key"), "refused by name: {e}");
    }
    let e = check_vk(Shape::OneInput, GENESIS_VK_TWO_INPUT, GENESIS_VK_TWO_INPUT_SHA256).err().expect("the two-input key as a one-input key");
    assert!(e.starts_with("the verification key is refused:"), "{e}");
    let e = check_vk(Shape::TwoInput, GENESIS_VK, GENESIS_VK_SHA256).err().expect("the one-input key as a two-input key");
    assert!(e.starts_with("the verification key is refused:"), "{e}");
}

// ---- T5: the real verifier ------------------------------------------------------------------------------------------------------------------

/// No proof verifies under two keys (D-222 section 4): every honest two-input proof of the oracle and of the wire corpus verifies under the TWO-input key
/// and is refused under the one-input key; every honest one-input corpus payment is refused under the two-input key. Each refusal is a refusal (a
/// wrong count, or a failed check), never `Ok`.
#[test]
fn story_14_8a_a_payment_of_each_shape_is_refused_under_the_other_key() {
    let v = real();
    let mut two_proofs: Vec<(String, Vec<u8>, Vec<Field>)> = ORACLE2
        .lines()
        .filter(|l| l.starts_with("honest "))
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            (f[1].to_string(), unhex(f[2]), words_of(f[3]))
        })
        .collect();
    two_proofs.extend(wires2().into_iter().map(|w| (w.name, w.wire[w.wire.len() - PROOF_LEN..].to_vec(), w.words)));
    assert!(two_proofs.len() >= 7 + HONEST2.len());
    for (name, proof, words) in &two_proofs {
        assert_eq!(v.proof_check.verify(Shape::TwoInput, proof, words), Ok(()), "{name}: verifies under its own key");
        assert!(v.proof_check.verify(Shape::OneInput, proof, words).is_err(), "{name}: never under the one-input key");
        assert!(v.proof_check.verify(Shape::OneInput, proof, &words[..10]).is_err(), "{name}: nor with its words cut to ten");
    }
    let mut ones = 0;
    for l in CORPUS1.lines().filter(|l| l.starts_with("payment ")) {
        let f: Vec<&str> = l.split(' ').collect();
        let (wire, words) = (unhex(f[2]), words_of(f[3]));
        let proof = &wire[wire.len() - PROOF_LEN..];
        assert!(v.proof_check.verify(Shape::TwoInput, proof, &words).is_err(), "{}: a one-input proof under the two-input key", f[1]);
        let mut padded = words.clone();
        padded.resize(13, [0u8; 32]);
        assert!(v.proof_check.verify(Shape::TwoInput, proof, &padded).is_err(), "{}: nor with its words padded to thirteen", f[1]);
        ones += 1;
    }
    assert!(ones >= 5);
}

/// The oracle's verdicts, through the node's compiled-in keys: every case gnark rejects is refused; every case gnark accepts that the Rust verifier
/// is stricter on (an asymmetry tag) is refused too; every other accepted case is accepted. Never looser than gnark.
#[test]
fn story_14_8a_the_oracles_two_input_cases_through_the_nodes_keys() {
    let v = real();
    let mut n = 0;
    for l in ORACLE2.lines().filter(|l| l.starts_with("case ")) {
        let f: Vec<&str> = l.split(' ').collect();
        let (id, verdict, tag, key) = (f[1], f[2], f[3], f[4]);
        let proof = if f[5] == "-" { vec![] } else { unhex(f[5]) };
        let words = words_of(f[6]);
        let shape = if key == "one" { Shape::OneInput } else { Shape::TwoInput };
        let got = v.proof_check.verify(shape, &proof, &words);
        if verdict == "accept" && tag == "-" {
            assert_eq!(got, Ok(()), "{id}: gnark accepts and so does the node");
        } else {
            assert!(got.is_err(), "{id}: gnark {verdict} ({tag}); the node must refuse");
        }
        n += 1;
    }
    assert!(n >= 50, "{n} cases");
}

/// Every honest two-input corpus payment passes the WHOLE `validate_two_input` (every cheap check, then the proof under the two-input key); its
/// attacks are refused: the inputs swapped (by the order, before the proof), the tuples exchanged and a tuple's city changed (by the proof), and the
/// double spend (by the nullifier set, in either slot).
#[test]
fn story_14_8a_the_real_verifier_accepts_every_honest_two_input_payment_and_refuses_every_attack() {
    use sha2::{Digest, Sha256};
    let got: String = Sha256::digest(CORPUS2_WIRES.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert!(CORPUS2_WIRES_PIN.starts_with(&got), "payments2.txt does not match its committed sha256");
    let all = wires2();
    assert_eq!(all.iter().map(|w| w.name.as_str()).collect::<Vec<_>>(), HONEST2);
    let mut v = real();
    v.set_blocks_per_epoch(1);
    for w in &all {
        assert!([PAIR_TWO_INPUT_WIRE_LEN, PAIR_TWO_INPUT_FIRST_WIRE_LEN].contains(&w.wire.len()), "{}", w.name);
        let tx = TwoInputPayment::from_wire_bytes(&w.wire).unwrap_or_else(|e| panic!("{}: decodes: {e:?}", w.name));
        assert_eq!(tx.to_wire_bytes().unwrap(), w.wire, "{}: one encoding", w.name);
        assert!(tx.nullifiers_are_canonical(), "{}: the wallet ordered the pair", w.name);
        let words = tx.statement_words().unwrap();
        assert_eq!(words.to_vec(), w.words, "{}: the node's statement is the wallet's", w.name);
        assert_eq!(u128::from(tx.fee), phase1_math::FEE_PRICE_PER_BYTE * u128::from(tx.wire_size()), "{}: at the D-25 floor", w.name);
        let height = u64::from(tx.epoch);
        let mut roots = RootWindow::in_memory();
        roots.push(height - 1, tx.root).unwrap();
        let mut nulls = NullifierSet::in_memory();
        nulls.begin_block(height - 1).unwrap();
        nulls.commit_block().unwrap();
        assert_eq!(v.validate_two_input(&tx, height, &roots, &nulls), Ok(()), "{}: the whole validate", w.name);
        // The double spend, in either slot.
        for nf in tx.nullifiers() {
            let mut spent = NullifierSet::in_memory();
            spent.begin_block(height - 1).unwrap();
            spent.insert_if_absent(nf).unwrap();
            spent.commit_block().unwrap();
            assert_eq!(v.validate_two_input(&tx, height, &roots, &spent), Err(RejectReason::NullifierAlreadySpent), "{}", w.name);
        }
        // The inputs swapped: refused by the order, before the proof (the proof would fail too; the order decides first).
        let swapped = TwoInputPayment { nf_a: tx.nf_b, nf_b: tx.nf_a, ..tx.clone() };
        assert_eq!(v.validate_two_input(&swapped, height, &roots, &nulls), Err(RejectReason::NullifiersNotCanonical));
        // The tuples exchanged, and a city changed: the proof is bound to each tuple in its slot.
        if (tx.city_a, tx.owed_a) != (tx.city_b, tx.owed_b) {
            let exchanged = TwoInputPayment { city_a: tx.city_b, owed_a: tx.owed_b, city_b: tx.city_a, owed_b: tx.owed_a, ..tx.clone() };
            assert_eq!(v.validate_two_input(&exchanged, height, &roots, &nulls), Err(RejectReason::ProofVerificationFailed), "{}", w.name);
        }
        let moved = TwoInputPayment { city_b: ((u32::from(tx.city_b) + 1) % 28_414) as u16, ..tx.clone() };
        assert_eq!(v.validate_two_input(&moved, height, &roots, &nulls), Err(RejectReason::ProofVerificationFailed), "{}", w.name);
    }
    // The corpus's double spend: the same two notes, another recipient: valid alone, and sharing BOTH nullifiers with `valid`.
    let (a, b) = (&all[0], &all[3]);
    let (ta, tb) = (TwoInputPayment::from_wire_bytes(&a.wire).unwrap(), TwoInputPayment::from_wire_bytes(&b.wire).unwrap());
    assert_eq!(ta.nullifiers(), tb.nullifiers());
    assert_ne!(ta.out0, tb.out0);
}

/// A sampled single-bit flip of every honest two-input payment (every byte of the statement, every 8th byte of the proof) is refused by the
/// decode, the cheap canonicality, or the verifier: nothing flipped is ever accepted.
#[test]
fn story_14_8a_a_sampled_flip_of_every_honest_two_input_payment_is_refused() {
    let mut v = real();
    for w in wires2() {
        let mut accepted = Vec::new();
        let statement = w.wire.len() - PROOF_LEN;
        for byte in (0..statement).chain((statement..w.wire.len()).step_by(8)) {
            let bit = (byte * 5 + w.name.len()) % 8;
            let mut flipped = w.wire.clone();
            flipped[byte] ^= 1 << bit;
            let Ok(tx) = TwoInputPayment::from_wire_bytes(&flipped) else { continue };
            if v.validate_two_input_proof(&tx).is_ok() {
                accepted.push((byte, bit));
            }
        }
        assert!(accepted.is_empty(), "{}: flips accepted: {accepted:?}", w.name);
    }
}

/// Story 14.8a: the measured cost of one two-input verification on this machine (release, 400 runs), printed for the record; the junk charge's rule
/// (`VERIFY_COST_TWO_INPUT_US`, `MEASURED_VERIFY_TWO_INPUT_P99_US`) is stated against it. `#[ignore]`d: a timing is not a pass/fail test in a shared
/// suite; run it alone with `--include-ignored --nocapture`.
#[test]
#[ignore]
fn story_14_8a_measure_the_two_input_verify() {
    let v = real();
    let w = &wires2()[0];
    let proof = &w.wire[w.wire.len() - PROOF_LEN..];
    v.proof_check.verify(Shape::TwoInput, proof, &w.words).unwrap();
    let mut t: Vec<f64> = (0..400)
        .map(|_| {
            let s = std::time::Instant::now();
            v.proof_check.verify(Shape::TwoInput, proof, &w.words).unwrap();
            s.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    t.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!("two-input verify, 400 runs: p50 {:.0} us, p99 {:.0} us, max {:.0} us", t[200], t[396], t[399]);
}

/// ⭐ **D-222 section 4 (Jean): the junk budget is charged in microseconds PER LIST, never as a flat count.** The gate is told the list; a fresh
/// peer's burst admits exactly as many verifications of a list as the list's cost (`verify_cost_us`) fits in it, and a refund gives back exactly
/// that list's charge. The two-input cost is `VERIFY_COST_US` unless its measured p99 scaled by the one-input margin is higher (the const rule).
#[test]
fn story_14_8a_the_junk_charge_is_per_list() {
    use crate::agc_service::junk_defence::{
        verify_cost_us,
        JunkProofDefence,
        PaymentList,
        MEASURED_VERIFY_P99_US,
        MEASURED_VERIFY_TWO_INPUT_P99_US,
        NEW_PEER_BURST,
        VERIFY_COST_TWO_INPUT_US,
        VERIFY_COST_US,
    };
    assert_eq!(verify_cost_us(PaymentList::OneInput), VERIFY_COST_US);
    assert_eq!(verify_cost_us(PaymentList::TwoInput), VERIFY_COST_TWO_INPUT_US);
    assert!(VERIFY_COST_TWO_INPUT_US * MEASURED_VERIFY_P99_US >= MEASURED_VERIFY_TWO_INPUT_P99_US * VERIFY_COST_US, "the scaled p99 is covered");
    for list in [PaymentList::OneInput, PaymentList::TwoInput] {
        let mut d = JunkProofDefence::<Vec<u8>>::new(0);
        let peer = vec![1u8];
        let admitted = (0..NEW_PEER_BURST * 4).filter(|_| d.admit_verification_for(&peer, list, 0).is_ok()).count() as u64;
        assert_eq!(admitted, NEW_PEER_BURST * VERIFY_COST_US / verify_cost_us(list), "{list:?}: the burst holds the list's cost");
        // A refund of that list's charge buys exactly one more of that list.
        d.refund_verification_for(&peer, list, 0);
        assert!(d.admit_verification_for(&peer, list, 0).is_ok(), "{list:?}");
        assert!(d.admit_verification_for(&peer, list, 0).is_err(), "{list:?}");
    }
    // The submission path charges the payment's OWN list: `submit_from` names it by the payment's shape (a source check, so a flat charge shows).
    let src = include_str!("../../../agc_service/mempool.rs");
    assert!(src.contains("defence.admit_verification_for(peer, list, now_ms)"), "the gate is told the list");
    assert!(src.contains("AnyPayment::Two(_) => PaymentList::TwoInput"));
}
