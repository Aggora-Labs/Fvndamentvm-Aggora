// Copyright 2026. The AggoraCoin Project
//
// Story 14.8: the REAL verifier on REAL payments. The node's tests cannot prove (no Go, no `agc_prover` in `node/`), so the payments here are the committed corpus
// `plonk-verifier/corpus/payments.txt` (public data: the pair-key wires, 751 B or 1,551 B, and the ten words each proof verifies under), made by the wallet through the pinned
// prover (`wallet/tests/plonk_corpus.rs` regenerates it; Story 24.7a P6 regenerates it for the pair-key circuit). Every test below runs the validator
// `PaymentValidator::new()` builds: the compiled-in key, pinned by its sha256.
use super::*;
use crate::chain_storage::{nullifiers::NullifierSet, roots::RootWindow};

const CORPUS: &str = include_str!("../../../../../../../plonk-verifier/corpus/payments.txt");
const CORPUS_PIN: &str = include_str!("../../../../../../../plonk-verifier/corpus/payments.txt.sha256");
const CASES: &str = include_str!("../../../../../../../circuits/plonk/testdata/cases.json");

// Story 24.7a P6: the corpus is regenerated for the pair-key circuit (`wallet/tests/plonk_corpus.rs`). Its honest entries are the wallet's own rule (`valid`,
// `valid_at_floor`, `age_zero`, `first_payment` with its 800 B trailer, `city_28413`, the last city of D-808's roster) and `double_spend_second`; `city_28414` and
// `city_65535` are genuine proofs for a city past the roster (the circuit binds no roster: the STATE refuses them, `check_payment_city`). The four ATTACKS are made
// by the bytes: each proof verifies under the genesis key with the ten words recorded beside it, and the wire that carries it is not the statement it proves.
// The age and `k` are private since this story, so the old attacks on them (`wrong_k_no_decay`, `k_wrong_index`, `k_foreign`) cannot be made as a payment at all: the
// circuit's own cases refuse them (`cases.json`, `k_lookup`), and their new-format counterparts are the four below.
const HONEST: &[&str] = &["valid", "valid_at_floor", "age_zero", "first_payment", "city_28413", "city_28414", "city_65535", "double_spend_second"];
const ATTACKS: &[&str] = &["trailer_added", "ciphertext_swapped", "tag_swapped", "outputs_exchanged"];

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

struct Payment {
    name: String,
    wire: Vec<u8>,
    words: Vec<Field>,
}

fn corpus() -> Vec<Payment> {
    CORPUS
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f[0], "payment");
            let words = f[3].split(',').map(|w| <[u8; 32]>::try_from(unhex(w)).unwrap()).collect();
            Payment { name: f[1].to_string(), wire: unhex(f[2]), words }
        })
        .collect()
}

fn named(name: &str) -> Payment {
    corpus().into_iter().find(|p| p.name == name).unwrap_or_else(|| panic!("no corpus payment {name}"))
}

fn tx_of(p: &Payment) -> PaymentTransaction {
    PaymentTransaction::from_wire_bytes(&p.wire).unwrap_or_else(|e| panic!("{}: decodes: {e:?}", p.name))
}

fn real() -> PaymentValidator {
    let v = PaymentValidator::new().expect("the real validator");
    assert!(v.is_real());
    v
}

#[test]
fn the_corpus_is_the_committed_one_and_holds_the_named_payments() {
    use sha2::{Digest, Sha256};
    let got: String = Sha256::digest(CORPUS.as_bytes()).iter().map(|b| format!("{b:02x}")).collect();
    assert!(CORPUS_PIN.starts_with(&got), "payments.txt does not match its committed sha256");
    let names: Vec<String> = corpus().into_iter().map(|p| p.name).collect();
    let mut want: Vec<&str> = HONEST.iter().chain(ATTACKS).copied().collect();
    want.sort_unstable();
    let mut have: Vec<&str> = names.iter().map(String::as_str).collect();
    have.sort_unstable();
    assert_eq!(have, want);
}

/// A payment is 751 B on the wire (1,551 B with the trailer) and has ONE encoding (the wire round-trips byte for byte), measured on every corpus payment.
#[test]
fn a_corpus_payment_is_751_bytes_or_1551_and_round_trips() {
    for p in corpus() {
        assert!([PAIR_WIRE_LEN, PAIR_FIRST_WIRE_LEN].contains(&p.wire.len()), "{}", p.name);
        let tx = tx_of(&p);
        assert_eq!(tx.wire_size(), p.wire.len() as u64, "{}", p.name);
        assert_eq!(tx.to_wire_bytes().unwrap(), p.wire, "{}: one encoding", p.name);
    }
    // The old lengths (the 6,920 B Noir payment, the 778 B and 822 B PLONK ones) are refused, not decoded.
    for old in [6_920usize, 778, 822] {
        assert!(PaymentTransaction::from_wire_bytes(&vec![0u8; old]).is_err(), "{old}");
    }
}

/// **The node's statement equals the wallet's**: for every honest payment the node's ten words, built from the bytes it holds, are exactly the words the
/// proof was made under (the wallet's `Statement::words()`, asserted equal to them in `wallet/tests/plonk_corpus.rs`). For an attack they are NOT: the
/// node's own derivation (`k` from the age) is what refuses it.
#[test]
fn the_nodes_statement_equals_the_wallets_for_honest_payments_and_differs_for_attacks() {
    for p in corpus() {
        let tx = tx_of(&p);
        let words = tx.statement_words().unwrap();
        if HONEST.contains(&p.name.as_str()) {
            assert_eq!(words.to_vec(), p.words, "{}: the node's statement is the wallet's", p.name);
        } else {
            assert_ne!(words.to_vec(), p.words, "{}: an attack's recorded words are not what the node derives", p.name);
        }
    }
}

/// The digests are the ONE copy in `poseidon2/`: they reproduce every known answer of the committed vector file (`digest_vectors`: slot 0 with its trailer hash `h`, slot 1 without,
/// over a ciphertext and a 4-byte view tag), and each vector's output is a different digest from every other's.
#[test]
fn the_digest_is_the_vectors_digest_and_every_vector_differs() {
    let c: serde_json::Value = serde_json::from_str(CASES).unwrap();
    let vectors = c["digest_vectors"].as_array().unwrap();
    assert!(!vectors.is_empty());
    let word = |s: &str| -> Field { unhex(s.trim_start_matches("0x")).try_into().unwrap() };
    let mut seen = std::collections::HashSet::new();
    for v in vectors {
        let ct: [u8; CT_LEN] = unhex(v["ct"].as_str().unwrap()).try_into().unwrap();
        let tag: [u8; PAIR_TAG_LEN] = unhex(v["tag"].as_str().unwrap()).try_into().unwrap();
        let got = match v["slot"].as_u64().unwrap() {
            0 => agc_poseidon2::pair_digest_slot0(&ct, &tag, &word(v["h"].as_str().unwrap())).unwrap(),
            1 => agc_poseidon2::pair_digest_slot1(&ct, &tag).unwrap(),
            other => panic!("slot {other}"),
        };
        assert_eq!(got, word(v["out"].as_str().unwrap()), "{v}");
        assert!(seen.insert(got), "the vectors' digests are distinct");
    }
}

/// Every honest payment verifies under the compiled-in key; every attack is refused as a failed proof (a verdict on the proof, never a node fault).
#[test]
fn the_real_verifier_accepts_every_honest_payment_and_refuses_every_attack() {
    let mut v = real();
    for p in corpus() {
        let tx = tx_of(&p);
        let r = v.validate_proof(&tx);
        if HONEST.contains(&p.name.as_str()) {
            assert_eq!(r, Ok(()), "{}", p.name);
        } else {
            assert_eq!(r, Err(RejectReason::ProofVerificationFailed), "{}", p.name);
        }
    }
}

/// ALL single-bit flips of one payment: each of the wire's bits, flipped, is refused, by the strict decode, by the cheap checks' own field
/// canonicality, or by the verifier. Nothing flipped is ever accepted.
#[test]
fn every_single_bit_flip_of_a_valid_payment_is_refused() {
    let mut v = real();
    let p = named("valid_at_floor");
    let mut accepted = Vec::new();
    for byte in 0..p.wire.len() {
        for bit in 0..8 {
            let mut w = p.wire.clone();
            w[byte] ^= 1 << bit;
            let Ok(tx) = PaymentTransaction::from_wire_bytes(&w) else { continue };
            if v.validate_proof(&tx).is_ok() {
                accepted.push((byte, bit));
            }
        }
    }
    assert!(accepted.is_empty(), "flips accepted: {accepted:?}");
}

/// Story 14.8 review: a SAMPLED sweep over EVERY honest corpus payment (the all-flips test above takes one). For each, one bit flipped in every
/// byte of the statement (every public-input region and the ciphertexts, tags and trailer the digests are built from) and in every 8th byte of
/// the 512 B proof, at a bit that varies with the byte: each is refused by the decode, the cheap canonicality, or the verifier.
#[test]
fn a_sampled_flip_of_every_honest_corpus_payment_is_refused() {
    let mut v = real();
    let (mut tried, mut expected) = (0usize, 0usize);
    for name in HONEST {
        let p = named(name);
        let mut accepted = Vec::new();
        let statement = p.wire.len() - PROOF_LEN;
        let bytes = (0..statement).chain((statement..p.wire.len()).step_by(8));
        for byte in bytes {
            let bit = (byte * 3 + name.len()) % 8;
            let mut w = p.wire.clone();
            w[byte] ^= 1 << bit;
            tried += 1;
            let Ok(tx) = PaymentTransaction::from_wire_bytes(&w) else { continue };
            if v.validate_proof(&tx).is_ok() {
                accepted.push((byte, bit));
            }
        }
        assert!(accepted.is_empty(), "{name}: flips accepted: {accepted:?}");
        expected += statement + PROOF_LEN / 8;
    }
    assert_eq!(tried, expected);
}

/// A node fault is not the sender's: a verifier that faults returns `VerifierUnavailable`, which is scored zero, and an ordinary refusal is scored.
#[test]
fn a_verifier_fault_is_the_nodes_and_is_never_scored() {
    let p = named("valid");
    let tx = tx_of(&p);
    let mut f = PaymentValidator::faulting();
    let r = f.validate_proof(&tx).expect_err("a faulting verifier accepts nothing");
    assert!(matches!(r, RejectReason::VerifierUnavailable(_)), "{r:?}");
    assert_eq!(crate::agc_service::junk_defence::penalty_for(&r), 0);
    assert_eq!(crate::agc_service::junk_defence::penalty_for(&RejectReason::ProofVerificationFailed), crate::agc_service::junk_defence::FAILED_PROOF_PENALTY);
    use agc_plonk_verifier::Error as E;
    for e in [E::Internal, E::PublicInputCount { got: 9, want: 10 }] {
        assert!(matches!(map_verify_error(e), RejectReason::VerifierUnavailable(_)));
    }
}

/// A payment under another key is refused, by name: the toy key, and the two-input key (which the one-input parser refuses before any proof is read).
#[test]
fn a_payment_under_another_key_is_refused() {
    let p = named("valid");
    let tx = tx_of(&p);
    let toy_bytes = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plonk-verifier/corpus/vk_toy.bin")).unwrap();
    let toy = agc_plonk_verifier::VerifyingKey::from_bytes(&toy_bytes).expect("the toy key parses as a key");
    let words: Vec<Field> = p.words.clone();
    let under_toy = agc_plonk_verifier::verify(&toy, &tx.proof, &words).expect_err("a payment does not verify under a toy key");
    // By name: the refusal is a verdict on the proof (the pairing or the identity fails), never a codec refusal and never a node fault.
    assert!(
        matches!(under_toy, agc_plonk_verifier::Error::OpeningCheck | agc_plonk_verifier::Error::AlgebraicRelation),
        "under the toy key: {under_toy:?}"
    );
    assert_eq!(map_verify_error(under_toy), RejectReason::ProofVerificationFailed);
    let two = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plonk-verifier/corpus2/vk2.bin")).unwrap();
    let e = check_vk(Shape::OneInput, &two, GENESIS_VK_SHA256).err().expect("the two-input key is not the pinned one-input key");
    assert!(e.starts_with("the verification key is refused:"), "refused by the one-input parser, before any fingerprint: {e}");
}

/// DW-813: a node whose compiled-in key does not match the pinned fingerprint refuses to start, before it reads any payment.
#[test]
fn the_start_up_check_refuses_a_key_that_is_not_the_pinned_one() {
    assert!(check_vk(Shape::OneInput, GENESIS_VK, GENESIS_VK_SHA256).is_ok());
    let wrong_pin = "00".repeat(32);
    assert!(check_vk(Shape::OneInput, GENESIS_VK, &wrong_pin).is_err(), "a wrong fingerprint is refused");
    let mut flipped = GENESIS_VK.to_vec();
    let last = flipped.len() - 1;
    flipped[last] ^= 1;
    assert!(check_vk(Shape::OneInput, &flipped, GENESIS_VK_SHA256).is_err(), "a key with one flipped byte is refused");
    assert!(check_vk(Shape::OneInput, &[], GENESIS_VK_SHA256).is_err());
}

/// The whole `validate`, cheap checks and verifier, on a payment at the fee floor: accepted; then a second payment with the SAME nullifier is refused once the
/// first has been recorded (a double spend), and the real verifier is what decided the first.
#[test]
fn a_payment_passes_the_whole_validate_and_its_double_is_refused() {
    let first = named("valid_at_floor");
    let second = named("double_spend_second");
    let (t1, t2) = (tx_of(&first), tx_of(&second));
    assert_eq!(t1.nullifier, t2.nullifier, "the corpus's double spend shares a nullifier");
    assert_ne!(t1.out0, t2.out0);

    let mut v = real();
    v.set_blocks_per_epoch(1);
    let height = u64::from(t1.epoch);
    let mut roots = RootWindow::in_memory();
    // `height` is the block the payment would enter; the state is at the tip before it.
    let tip = height - 1;
    roots.push(tip, t1.root).unwrap();
    let mut nulls = NullifierSet::in_memory();
    nulls.begin_block(tip).unwrap();
    nulls.commit_block().unwrap();
    assert_eq!(v.validate(&t1, height, &roots, &nulls), Ok(()));
    // Recorded (a block applied it): the same nullifier is now spent, so the very same payment, through the same real verifier, is refused.
    let mut spent = NullifierSet::in_memory();
    spent.begin_block(tip).unwrap();
    spent.insert_if_absent(t1.nullifier).unwrap();
    spent.commit_block().unwrap();
    assert_eq!(v.validate(&t1, height, &roots, &spent), Err(RejectReason::NullifierAlreadySpent));
    // The corpus's double spend (same note, a fresh proof, another recipient) is valid and accepted on an unspent nullifier, and refused on the spent one:
    // nothing but the nullifier can catch it.
    assert_eq!(v.validate(&t2, height, &roots, &nulls), Ok(()));
    assert_eq!(v.validate(&t2, height, &roots, &spent), Err(RejectReason::NullifierAlreadySpent));
}

/// **The stand-in is compiled into no non-test build**: `proof_check.rs` gates every stand-in item with `cfg(test)`, `Cargo.toml` has no feature that
/// would enable one, and `PaymentValidator::new()` builds the real verifier.
#[test]
fn a_standin_is_compiled_into_no_non_test_build() {
    let src = include_str!("../proof_check.rs");
    let lines: Vec<&str> = src.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim_start();
        let item = t.starts_with("StandIn")
            || t.starts_with("Faulting")
            || t.starts_with("Panicking")
            || t.starts_with("Hanging")
            || t.contains("fn hanging")
            || t.contains("fn panicking")
            || t.contains("fn with_forced_workers")
            || t.contains("fn with_failing_spawns")
            || t.contains("fn standin")
            || t.contains("fn faulting")
            || t.contains("fn with_check")
            || t.contains("fn standin_proof")
            || t.contains("fn sealed_standin")
            || t.contains("fn is_real")
            || t.starts_with("use agc_plonk_verifier::{POINT_OFFSETS");
        if !item {
            continue;
        }
        // The attribute sits above the item's doc comments, or above the `impl` block (or enum) the item is indented inside: read the run of `///` and
        // `#[` lines above the item, or above the nearest unindented line when the item is indented.
        let head = if l.starts_with(' ') { lines[..i].iter().rposition(|p| !p.is_empty() && !p.starts_with(' ') && !p.starts_with('}')).unwrap_or(i) } else { i };
        let own = lines[..i].iter().rev().take_while(|p| p.trim_start().starts_with("///") || p.trim_start().starts_with("#[")).any(|p| p.trim() == "#[cfg(test)]");
        let gated = own
            || lines[..head].iter().rev().take_while(|p| p.trim_start().starts_with("///") || p.trim_start().starts_with("#[")).any(|p| p.trim() == "#[cfg(test)]")
            || (head != i && lines[head].trim() == "#[cfg(test)]");
        assert!(gated, "proof_check.rs line {} is a stand-in item with no `#[cfg(test)]`: {t}", i + 1);
    }
    let impl_test = src.find("impl super::PaymentValidator").map(|at| src[..at].trim_end().ends_with("#[cfg(test)]")).unwrap_or(false);
    assert!(impl_test, "the stand-in's impl block is cfg(test)");
    let cargo = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).unwrap();
    assert!(!cargo.to_lowercase().contains("standin") && !cargo.contains("stand-in"), "no feature enables the stand-in");
    assert!(PaymentValidator::new().unwrap().is_real());
}
