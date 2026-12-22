// Copyright 2026. The AggoraCoin Project
//
// Story 17.27 (D-904): the NEW payment's node codec (`tari_core`, `validation/payment/wire_pair.rs`) against the NEW wallet writer (`wallet::pair_pay`), over the
// accept cases of Story 17.26a's vector files. The two are separate code on purpose (the wallet imports nothing from `node/`); this is what holds them together.
// It lives here because this crate alone sees both. Neither is on a running path (the switch is Story 24.7a's), and no proof of a new circuit exists (DW-1893): the
// 512 proof bytes are borrowed from the committed corpora of the RUNNING circuits, so they are a canonical encoding and verify nothing here.
//   cd node && cargo test --release -p agc_node --lib -- --test-threads=1 story_17_27_
use serde_json::Value;
use tari_core::validation::payment as node;
use wallet::{
    pair::PairOutput,
    pair_pay::{PairStatement, PairStatement2},
};

const CASES_ONE: &str = include_str!("../../../../circuits/plonk/testdata/cases.json");
const CASES_TWO: &str = include_str!("../../../../circuits/plonk/testdata/cases2.json");
const CORPUS_ONE: &str = include_str!("../../../../plonk-verifier/corpus/payments.txt");
const CORPUS_TWO: &str = include_str!("../../../../plonk-verifier/corpus/payments2.txt");
/// `circuits/plonk/REGISTRY.md` section 9's known answers of `h`: flag 0, and flag 1 with 800 bytes of pattern 7.
const H_FLAG_0: &str = "0x035d39663f7cbb3a470afd2d838bd2b02493b6f25157fd208cbd00463ca59592";
const H_HANDSHAKE: &str = "0x0d12d0b1db8738bfa72fdc7bd330689c0dd30686fc06e0e82362601d5516104e";

fn array<const N: usize>(w: &Value, key: &str) -> [u8; N] {
    let s = w[key].as_str().expect(key);
    hex::decode(s.strip_prefix("0x").unwrap_or(s)).expect(key).try_into().expect(key)
}

fn number<T: std::str::FromStr>(w: &Value, key: &str) -> T
where T::Err: std::fmt::Debug {
    w[key].as_str().expect(key).parse().expect(key)
}

/// The proof of the first payment of a committed corpus: the last 512 bytes of its wire.
fn corpus_proof(corpus: &str) -> Vec<u8> {
    let line = corpus.lines().find(|l| !l.starts_with('#') && !l.trim().is_empty()).expect("a corpus line");
    let wire = hex::decode(line.split(' ').nth(2).expect("the wire")).expect("hex");
    wire[wire.len() - node::PROOF_LEN..].to_vec()
}

fn accepted(file: &str) -> Vec<Value> {
    let v: Value = serde_json::from_str(file).expect("the vector file");
    v["cases"]
        .as_array()
        .expect("cases")
        .iter()
        // `trailer_hash_p_minus_1` holds the hash of no bytes: it cannot be written to the wire.
        .filter(|c| c["expect"] == "accept" && c["name"] != "trailer_hash_p_minus_1")
        .cloned()
        .collect()
}

fn trailer(w: &Value) -> Option<[u8; node::PAIR_TRAILER_LEN]> {
    match w["trailer_hash"].as_str().expect("trailer_hash") {
        H_FLAG_0 => None,
        H_HANDSHAKE => Some(std::array::from_fn(|i| ((i * 7 + 7) % 256) as u8)),
        other => panic!("a trailer hash with no known preimage: {other}"),
    }
}

fn output(w: &Value, slot: usize) -> PairOutput {
    PairOutput {
        commitment: array(w, &format!("out{slot}")),
        ciphertext: array(w, &format!("cipher{slot}")),
        tag: array(w, &format!("tag{slot}")),
    }
}

fn carried(w: &Value) -> node::PairCarried {
    node::PairCarried {
        ct0: array(w, "cipher0"),
        tag0: array(w, "tag0"),
        ct1: array(w, "cipher1"),
        tag1: array(w, "tag1"),
        trailer: trailer(w).map(Box::new),
    }
}

/// The case's public inputs, as 32-byte words, in the order the vector file names.
fn public_inputs(file: &str, w: &Value) -> Vec<[u8; 32]> {
    let v: Value = serde_json::from_str(file).expect("the vector file");
    v["layout"]["public_inputs"]
        .as_array()
        .expect("public_inputs")
        .iter()
        .map(|key| {
            let key = key.as_str().expect("a name");
            if w[key].as_str().expect(key).starts_with("0x") {
                array(w, key)
            } else {
                let mut word = [0u8; 32];
                word[24..].copy_from_slice(&number::<u64>(w, key).to_be_bytes());
                word
            }
        })
        .collect()
}

#[test]
fn story_17_27_node_and_wallet_write_the_same_bytes() {
    // The widths each side defines for itself.
    assert_eq!(wallet::pair::TRAILER_LEN, node::PAIR_TRAILER_LEN);
    assert_eq!(wallet::pair::RECIPIENT_TAG_LEN, node::PAIR_TAG_LEN);
    assert_eq!(wallet::pair::CHANGE_TAG_LEN, node::PAIR_TAG_LEN);
    assert_eq!(wallet::pair::CT_LEN, node::CT_LEN);
    assert_eq!(wallet::pair_pay::STATEMENT_LEN, node::PAIR_STATEMENT_LEN);
    assert_eq!(wallet::pair_pay::STATEMENT_LEN_2, node::PAIR_TWO_INPUT_STATEMENT_LEN);
    let lengths = [
        node::PAIR_WIRE_LEN,
        node::PAIR_FIRST_WIRE_LEN,
        node::PAIR_TWO_INPUT_WIRE_LEN,
        node::PAIR_TWO_INPUT_FIRST_WIRE_LEN,
    ];
    assert_eq!(lengths, [751, 1_551, 793, 1_593]);

    let mut written = std::collections::BTreeSet::new();
    let proof = corpus_proof(CORPUS_ONE);
    let cases = accepted(CASES_ONE);
    assert_eq!(cases.len(), 30);
    for case in &cases {
        let (w, name) = (&case["w"], &case["name"]);
        let theirs = PairStatement {
            root: array(w, "root"),
            nullifier: array(w, "nullifier"),
            epoch: number(w, "epoch"),
            city: number(w, "city"),
            fee: number(w, "fee"),
            owed: number(w, "owed"),
            out0: output(w, 0),
            out1: output(w, 1),
            trailer: trailer(w),
        };
        let ours = node::PaymentTransaction {
            root: array(w, "root"),
            nullifier: array(w, "nullifier"),
            out0: array(w, "out0"),
            out1: array(w, "out1"),
            epoch: number(w, "epoch"),
            city: number(w, "city"),
            fee: number(w, "fee"),
            owed: number(w, "owed"),
            carried: carried(w),
            proof: proof.clone(),
        };
        let bytes = theirs.wire(&proof).expect("the wallet writes it");
        assert_eq!(bytes, ours.to_wire_bytes().expect("the node writes it"), "{name}");
        written.insert(bytes.len());
        let decoded = node::PaymentTransaction::from_wire_bytes(&bytes).expect("the node reads the wallet's bytes");
        assert_eq!(decoded, ours, "{name}");
        let words = decoded.statement_words().expect("words").to_vec();
        assert_eq!(words, theirs.words().expect("words").to_vec(), "{name}");
        assert_eq!(words, public_inputs(CASES_ONE, w), "{name}");
    }

    let proof = corpus_proof(CORPUS_TWO);
    let cases = accepted(CASES_TWO);
    assert_eq!(cases.len(), 13);
    let mut unordered = 0;
    for case in &cases {
        let (w, name) = (&case["w"], &case["name"]);
        let theirs = PairStatement2 {
            root: array(w, "root"),
            nf_a: array(w, "nf_a"),
            nf_b: array(w, "nf_b"),
            epoch: number(w, "epoch"),
            city_a: number(w, "city_a"),
            owed_a: number(w, "owed_a"),
            city_b: number(w, "city_b"),
            owed_b: number(w, "owed_b"),
            fee: number(w, "fee"),
            out0: output(w, 0),
            out1: output(w, 1),
            trailer: trailer(w),
        };
        let ours = node::TwoInputPayment {
            root: array(w, "root"),
            nf_a: array(w, "nf_a"),
            nf_b: array(w, "nf_b"),
            out0: array(w, "out0"),
            out1: array(w, "out1"),
            epoch: number(w, "epoch"),
            city_a: number(w, "city_a"),
            owed_a: number(w, "owed_a"),
            city_b: number(w, "city_b"),
            owed_b: number(w, "owed_b"),
            fee: number(w, "fee"),
            carried: carried(w),
            proof: proof.clone(),
        };
        // The circuit does not order its two nullifiers (the order is D-909's validity rule, `NullifiersNotAscending`, which the wallet's writer refuses and the node's
        // validator refuses): a vector case the circuit accepts with `nf_a >= nf_b` is checked for the words alone, and the writer's refusal is asserted. Story 24.7a P7b.
        if theirs.nf_a >= theirs.nf_b {
            let refused = theirs.wire(&proof).expect_err("the wallet's writer refuses nullifiers that are not ascending");
            assert!(refused.to_string().starts_with("NullifiersNotAscending"), "{name}: {refused}");
            assert!(theirs.words().is_err(), "{name}: the wallet's words refuse them too");
            assert_eq!(ours.statement_words().expect("words").to_vec(), public_inputs(CASES_TWO, w), "{name}");
            unordered += 1;
            continue;
        }
        let bytes = theirs.wire(&proof).expect("the wallet writes it");
        assert_eq!(bytes, ours.to_wire_bytes().expect("the node writes it"), "{name}");
        written.insert(bytes.len());
        let decoded = node::TwoInputPayment::from_wire_bytes(&bytes).expect("the node reads the wallet's bytes");
        assert_eq!(decoded, ours, "{name}");
        let words = decoded.statement_words().expect("words").to_vec();
        assert_eq!(words, theirs.words().expect("words").to_vec(), "{name}");
        assert_eq!(words, public_inputs(CASES_TWO, w), "{name}");
    }
    assert!(unordered < cases.len(), "the ordered cases are the ones written to the wire");
    assert_eq!(written.into_iter().collect::<Vec<_>>(), [751, 793, 1_551, 1_593], "all four lengths were written");
}
