//! Story 14.8 (DW-808), migrated by Story 24.7a to the pair-key format: the committed corpus of REAL payments, `plonk-verifier/corpus/payments.txt`.
//!
//! The node's tests cannot prove (no Go, no `agc_prover` in `node/`), so the payments its real-verifier tests run on are
//! committed here, built by the wallet from the committed vector case (`circuits/plonk/testdata/cases.json` "valid") through the
//! pinned `agc_prover`. Everything in the corpus is PUBLIC data: wires, statements and proofs; no sk (the vector case's `sk` is a
//! published test key), no pk, no SRS.
//!
//! **Regenerate** (fresh proofs; the file's sha256 moves with it):
//!
//! ```text
//! cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets AGC_PAYMENTS_REGEN=1 \
//!     cargo test --release --test plonk_corpus -- --nocapture
//! ```
//!
//! Three kinds of entry, and the difference is the point:
//! * **honest** (`valid`, `valid_at_floor`, `age_zero`, `first_payment`, `city_28413`): the wallet's own rule, so the wallet's node-view
//!   (`pair_pay::statement_of_wire`) and the recorded words agree, and the payment is accepted end to end. `first_payment` carries the 800 B handshake
//!   trailer (1,551 B); the others are repeat payments (751 B).
//! * **off the roster** (`city_28414`, `city_65535`): the proof is VALID ON ITS OWN TERMS (the circuit binds no roster), and the node's own decode refuses the
//!   city by name before any proof.
//! * **by the bytes** (`trailer_added`, `ciphertext_swapped`, `tag_swapped`, `outputs_exchanged`) and `double_spend_second`: each proof verifies under the
//!   genesis key with the ten words recorded beside it, and the wire that carries it is not the statement it proves (the digests and commitments are bound to the
//!   bytes), or its nullifier is spent already. The age and `k` are private since Story 24.7a, so the old attacks on them (`wrong_k_no_decay`, `k_wrong_index`,
//!   `k_foreign`) are not provable at all: the circuit's own vector cases refuse them. A corpus that contained only honest payments would test nothing an attacker does.
//!
//! `[CANDIDATE]`. Nothing here is audited and nothing clears I-9.
mod common;

use common::{assets, case_w, pins, prover, witness_of};
use wallet::pair::{PairOutput, TRAILER_LEN};
use wallet::plonk::pay::{shape_of_len, statement_of_wire, verify_wire, PairStatement, Shape, WireRefusal, OFF_CT0, OFF_CT1, OFF_FLAG, OFF_OUT0, OFF_OUT1, OFF_TAG0, OFF_TAG1, OFF_TRAILER, WIRE_LEN, WIRE_LEN_FIRST};
use wallet::plonk::prover::PlonkProve;

/// The corpus file and its pin, both committed (public data).
fn corpus_path() -> std::path::PathBuf {
    common::repo().join("plonk-verifier/corpus/payments.txt")
}

fn corpus_pin_path() -> std::path::PathBuf {
    common::repo().join("plonk-verifier/corpus/payments.txt.sha256")
}

// ---- witness field helpers (the JSON `agc_prover` reads: numbers as decimal strings, field elements as 0x-hex, bytes as plain hex) ----

fn f32_of(w: &serde_json::Value, key: &str) -> [u8; 32] {
    let s = w[key].as_str().unwrap_or_else(|| panic!("{key}"));
    let h = s.strip_prefix("0x").unwrap_or_else(|| panic!("{key}: a field element, 0x-hex"));
    let mut out = [0u8; 32];
    for i in 0..32 {
        out[i] = u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap();
    }
    out
}

fn u128_of(w: &serde_json::Value, key: &str) -> u128 {
    match &w[key] {
        serde_json::Value::Number(n) => u128::from(n.as_u64().unwrap_or_else(|| panic!("{key}: an unsigned number"))),
        v => v.as_str().unwrap_or_else(|| panic!("{key}: a number, decimal string")).parse().unwrap(),
    }
}

fn bytes_of(w: &serde_json::Value, key: &str) -> Vec<u8> {
    let s = w[key].as_str().unwrap_or_else(|| panic!("{key}"));
    let h = s.strip_prefix("0x").unwrap_or(s);
    (0..h.len() / 2).map(|i| u8::from_str_radix(&h[2 * i..2 * i + 2], 16).unwrap()).collect()
}

fn set_num(w: &mut serde_json::Value, key: &str, v: u128) {
    w[key] = serde_json::Value::String(v.to_string());
}

fn set_field(w: &mut serde_json::Value, key: &str, f: &[u8; 32]) {
    let mut s = String::from("0x");
    for b in f {
        s.push_str(&format!("{b:02x}"));
    }
    w[key] = serde_json::Value::String(s);
}

/// `circuits/plonk/REGISTRY.md` section 9's known answers of `h = H(flag || trailer)`: flag 0, and flag 1 with 800 bytes of pattern 7 (the vector files' handshake).
const H_FLAG_0: &str = "0x035d39663f7cbb3a470afd2d838bd2b02493b6f25157fd208cbd00463ca59592";
const H_HANDSHAKE: &str = "0x0d12d0b1db8738bfa72fdc7bd330689c0dd30686fc06e0e82362601d5516104e";

/// The handshake trailer of the vector files: 800 bytes of `(7 i + 7) mod 256`.
fn pattern_trailer() -> [u8; TRAILER_LEN] {
    std::array::from_fn(|i| ((i * 7 + 7) % 256) as u8)
}

/// The ten public inputs of a case, in the circuit's order (`circuits/plonk/README.md`): `root, nullifier, out0, out1, epoch, city, fee, owed, ct0, ct1`, as 32-byte
/// big-endian. (`common::case_public_inputs` still holds the old twelve: Story 24.7a moved the order and the count.)
fn case_public_inputs(w: &serde_json::Value) -> Vec<[u8; 32]> {
    ["root", "nullifier", "out0", "out1", "epoch", "city", "fee", "owed", "ct0", "ct1"]
        .iter()
        .map(|k| {
            let s = w[k].as_str().unwrap_or_else(|| panic!("{k}"));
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
        })
        .collect()
}

/// The wallet's statement of a witness: the bytes the wire would carry, from the witness's own fields.
fn statement_of(w: &serde_json::Value) -> PairStatement {
    let out = |slot: usize| PairOutput {
        commitment: f32_of(w, &format!("out{slot}")),
        ciphertext: bytes_of(w, &format!("cipher{slot}")).try_into().expect("40 bytes"),
        tag: bytes_of(w, &format!("tag{slot}")).try_into().expect("4 bytes"),
    };
    let trailer = match w["trailer_hash"].as_str().unwrap() {
        H_FLAG_0 => None,
        H_HANDSHAKE => Some(pattern_trailer()),
        other => panic!("a trailer hash with no known preimage: {other}"),
    };
    PairStatement {
        root: f32_of(w, "root"),
        nullifier: f32_of(w, "nullifier"),
        epoch: u32::try_from(u128_of(w, "epoch")).unwrap(),
        city: u16::try_from(u128_of(w, "city")).unwrap(),
        fee: u64::try_from(u128_of(w, "fee")).unwrap(),
        owed: u64::try_from(u128_of(w, "owed")).unwrap(),
        out0: out(0),
        out1: out(1),
        trailer,
    }
}

// ---- one corpus entry: a mutated vector witness, proved, sealed to its wire ----

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    /// The wallet's own rule: its node-view equals the recorded words and the payment verifies as a node checks it.
    Honest,
    /// A city off the roster: the proof is valid on its own terms and the reader refuses the city by name.
    OffRoster,
}

struct Entry {
    name: &'static str,
    wire: Vec<u8>,
    /// The ten public inputs the proof actually verifies under (the prover's own output).
    words: Vec<[u8; 32]>,
}

/// Recompute a case's change output (slot 1) for a new `change` under the spender's key (the circuit's rule: `h_note(pk1, v1, r1, epoch)`).
fn recommit_change(w: &serde_json::Value, change: u128) -> [u8; 32] {
    let mut h = wallet::hash::Hasher::new().expect("the wallet's hasher");
    let (pk, r) = (f32_of(w, "pk1"), f32_of(w, "r1"));
    let epoch = u32::try_from(u128_of(w, "epoch")).unwrap();
    h.note(&pk, u64::try_from(change).expect("change fits u64"), &r, epoch).expect("the change commitment")
}

/// Sets the fee to the node's floor for THIS payment's length (751 B, or 1,551 B with a trailer: 894 a byte) and moves the difference into `change` (recomputed and
/// recommitted: the circuit's conservation rule), so a payment passes the node's whole `validate` and only the proof, or a rule it names, can refuse it.
fn at_floor(w: &mut serde_json::Value) {
    let len = if w["trailer_hash"].as_str() == Some(H_HANDSHAKE) { WIRE_LEN_FIRST } else { WIRE_LEN };
    let floor = u128::from(wallet::send::fee_for_size(len));
    let change = u128_of(w, "amount") - u128_of(w, "v0") - u128_of(w, "owed") - floor;
    set_num(w, "fee", floor);
    set_num(w, "v1", change);
    set_field(w, "out1", &recommit_change(w, change));
}

fn build_entry(name: &'static str, kind: Kind, mutate: impl FnOnce(&mut serde_json::Value)) -> Entry {
    build_from(name, "valid", kind, mutate)
}

fn proof_of(wire: &[u8]) -> &[u8] {
    &wire[wire.len() - agc_plonk_verifier::PROOF_LEN..]
}

fn vk() -> agc_plonk_verifier::VerifyingKey {
    agc_plonk_verifier::VerifyingKey::from_bytes(&std::fs::read(assets().join("agc_payment.vk")).unwrap()).unwrap()
}

fn build_from(name: &'static str, case: &str, kind: Kind, mutate: impl FnOnce(&mut serde_json::Value)) -> Entry {
    let mut w = case_w(case);
    mutate(&mut w);
    let proved = prover().prove(&witness_of(&w)).unwrap_or_else(|e| panic!("{name}: the pinned prover proves: {e:?}"));
    assert_eq!(proved.proof.len(), 512, "{name}: a 512 B proof");
    let words = proved.public_inputs.clone();
    assert_eq!(words, case_public_inputs(&w), "{name}: the prover's inputs are the witness's own");

    // The wire, from the wallet's own writer (the pair-key layout of `pair_pay`).
    let wire = statement_of(&w).wire(&proved.proof).unwrap_or_else(|e| panic!("{name}: the wire is written: {e}"));
    assert_eq!(wire.len(), if w["trailer_hash"].as_str() == Some(H_HANDSHAKE) { WIRE_LEN_FIRST } else { WIRE_LEN }, "{name}: its length");

    // The proof must verify under the genesis key with the ten words the prover reported; for an honest payment, on the wallet's own check too.
    let vk = vk();
    match kind {
        Kind::Honest => {
            let s = statement_of_wire(&wire).unwrap_or_else(|e| panic!("{name}: the wire parses: {e}"));
            assert_eq!(s.words().unwrap().to_vec(), words, "{name}: the wallet's statement from the bytes equals the proof's public inputs");
            verify_wire(&vk, &wire).unwrap_or_else(|e| panic!("{name}: the honest payment verifies as a node would check it: {e}"));
        },
        Kind::OffRoster => {
            agc_plonk_verifier::verify(&vk, proof_of(&wire), &words).unwrap_or_else(|e| panic!("{name}: valid on its own terms: {e}"));
        },
    }
    Entry { name, wire, words }
}

/// An attack on the bytes: the proof and the recorded words of `base`, a wire that is not the statement they prove.
fn tampered(name: &'static str, base: &Entry, change: impl FnOnce(&mut Vec<u8>)) -> Entry {
    let mut wire = base.wire.clone();
    change(&mut wire);
    assert_ne!(wire, base.wire, "{name}: the tampering changed nothing");
    let vk = vk();
    agc_plonk_verifier::verify(&vk, proof_of(&wire), &base.words).unwrap_or_else(|e| panic!("{name}: valid on its own terms: {e}"));
    let s = statement_of_wire(&wire).unwrap_or_else(|e| panic!("{name}: the reader still parses it: {e}"));
    assert_ne!(s.words().unwrap().to_vec(), base.words, "{name}: the wallet's view of the bytes is not the statement proved");
    verify_wire(&vk, &wire).expect_err(&format!("{name}: the node's check refuses it"));
    Entry { name, wire, words: base.words.clone() }
}

fn swap_ranges(wire: &mut [u8], a: usize, b: usize, len: usize) {
    for i in 0..len {
        wire.swap(a + i, b + i);
    }
}

fn all_entries() -> Vec<Entry> {
    // The vector case is honest: its age is the epoch less its stamp, and the circuit looks `k` up in the frozen tree by it, so nothing here sets a `k`.
    let valid = case_w("valid");
    assert_eq!(u128_of(&valid, "age"), u128::from(u32::try_from(u128_of(&valid, "epoch") - u128_of(&valid, "stamp")).unwrap()), "the vector case is honest");

    // The honest set: the wallet's rule everywhere. Every entry the node's full `validate` is run on is at the fee floor.
    let mut es = vec![
        build_entry("valid", Kind::Honest, |_| {}),
        build_entry("valid_at_floor", Kind::Honest, at_floor),
        // Each is a committed vector case (tree, root and nullifier already consistent), so no witness arithmetic is redone here.
        build_from("age_zero", "age_0_owes_nothing", Kind::Honest, |_| {}),
        // A FIRST payment: the handshake trailer rides on it (1,551 B) and its fee floor is the floor of that length.
        build_from("first_payment", "handshake_trailer", Kind::Honest, at_floor),
        // The last city of D-808's 28,414-city roster (ids 0..=28,413).
        build_entry("city_28413", Kind::Honest, |w| {
            at_floor(w);
            set_num(w, "city", 28_413);
        }),
    ];
    let floor = es[1].wire.clone();
    let floor_words = es[1].words.clone();
    let base = Entry { name: "valid_at_floor", wire: floor, words: floor_words };

    // The attacks. A city off the roster: a genuine proof, refused by the node's decode by name.
    es.extend([
        build_entry("city_28414", Kind::OffRoster, |w| {
            at_floor(w);
            set_num(w, "city", 28_414);
        }),
        build_entry("city_65535", Kind::OffRoster, |w| {
            at_floor(w);
            set_num(w, "city", 65_535);
        }),
    ]);
    // Bytes the proof does not cover: each keeps the proof and the recorded words of `valid_at_floor` and changes what the wire says.
    es.extend([
        // A handshake trailer is added (flag 1, 800 more bytes): slot 0's digest absorbs `h = H(flag || trailer)`, so the statement is another one.
        tampered("trailer_added", &base, |wire| {
            wire[OFF_FLAG] = 1;
            let tail = wire.split_off(OFF_TRAILER);
            wire.extend_from_slice(&pattern_trailer());
            wire.extend_from_slice(&tail);
        }),
        // The two ciphertexts exchanged: each slot's digest binds its own ciphertext and tag.
        tampered("ciphertext_swapped", &base, |wire| swap_ranges(wire, OFF_CT0, OFF_CT1, 40)),
        tampered("tag_swapped", &base, |wire| swap_ranges(wire, OFF_TAG0, OFF_TAG1, 4)),
        // The two output commitments exchanged: the statement has them by slot.
        tampered("outputs_exchanged", &base, |wire| swap_ranges(wire, OFF_OUT0, OFF_OUT1, 32)),
    ]);

    // A fresh double spend: the same note spent again with a new proof (a new recipient blinding, so another commitment and other proof bytes). Valid alone, and it
    // shares the nullifier of `valid`, so only the node's nullifier set can refuse it.
    let mut double = case_w("valid");
    let mut r_alt = [0u8; 32];
    r_alt[31] = 0xEE;
    set_field(&mut double, "r0", &r_alt);
    let d_r0 = f32_of(&double, "r0");
    let d_pk0 = f32_of(&double, "pk0");
    let d_epoch = u32::try_from(u128_of(&double, "epoch")).unwrap();
    let d_v0 = u64::try_from(u128_of(&double, "v0")).unwrap();
    let mut h = wallet::hash::Hasher::new().expect("hasher");
    let d_out0 = h.note(&d_pk0, d_v0, &d_r0, d_epoch).expect("the recipient commitment");
    es.push(build_entry("double_spend_second", Kind::Honest, move |w| {
        set_field(w, "r0", &d_r0);
        set_field(w, "out0", &d_out0);
        at_floor(w);
    }));
    es
}

fn serialize(es: &[Entry]) -> String {
    let mut s = String::new();
    s.push_str("# Story 14.8 (DW-808), migrated by Story 24.7a: the committed corpus of REAL payments, made by the wallet through the pinned agc_prover.\n");
    s.push_str("# PUBLIC data: 751 B and 1,551 B wires (the pair-key layout), ten public-input words, 512 B proofs. No sk, no pk, no SRS. Regenerate:\n");
    s.push_str("#   cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets AGC_PAYMENTS_REGEN=1 cargo test --release --test plonk_corpus -- --nocapture\n");
    if let Some(note) = std::env::var_os("AGC_PAYMENTS_NOTE") {
        // Provenance of a regeneration (which machine, which agc_prover build), when the person regenerating states it.
        s.push_str(&format!("# {}\n", note.to_string_lossy().replace('\n', " ")));
    }
    s.push_str("# payment <name> <wire hex> <10 public-input words, comma separated, the order the proof verifies under>\n");
    for e in es {
        let words: Vec<String> = e.words.iter().map(|w| w.iter().map(|b| format!("{b:02x}")).collect()).collect();
        s.push_str(&format!("payment {} {} {}\n", e.name, e.wire.iter().map(|b| format!("{b:02x}")).collect::<String>(), words.join(",")));
    }
    s
}

/// A parsed corpus line.
pub struct Payment {
    pub name: String,
    pub wire: Vec<u8>,
    pub words: Vec<[u8; 32]>,
}

/// Every committed payment, parsed; fails naming the file if it is absent or malformed.
pub fn load() -> Vec<Payment> {
    let text = std::fs::read_to_string(corpus_path()).unwrap_or_else(|e| panic!(
        "plonk-verifier/corpus/payments.txt is missing or unreadable ({e}); it is COMMITTED public data (Story 14.8, DW-808) -- regenerate it with the command in its header"
    ));
    let mut out = Vec::new();
    for l in text.lines() {
        if l.starts_with('#') || l.trim().is_empty() {
            continue;
        }
        let f: Vec<&str> = l.split(' ').collect();
        assert_eq!(f[0], "payment", "the corpus format: {l:.60}");
        let wire: Vec<u8> = (0..f[2].len() / 2).map(|i| u8::from_str_radix(&f[2][2 * i..2 * i + 2], 16).unwrap()).collect();
        let words: Vec<[u8; 32]> = f[3].split(',').map(|w| {
            let mut b = [0u8; 32];
            for i in 0..32 {
                b[i] = u8::from_str_radix(&w[2 * i..2 * i + 2], 16).unwrap();
            }
            b
        }).collect();
        assert!(matches!(shape_of_len(wire.len()), Some((Shape::One, _))), "{}: a one-input payment is 751 B, or 1,551 B with a trailer", f[1]);
        assert_eq!(words.len(), 10, "{}: ten words", f[1]);
        out.push(Payment { name: f[1].to_string(), wire, words });
    }
    out
}

const HONEST: &[&str] = &["valid", "valid_at_floor", "age_zero", "first_payment", "city_28413"];
const OFF_ROSTER: &[&str] = &["city_28414", "city_65535"];
const BY_THE_BYTES: &[&str] = &["trailer_added", "ciphertext_swapped", "tag_swapped", "outputs_exchanged"];
const ATTACK: &[&str] = &["city_28414", "city_65535", "trailer_added", "ciphertext_swapped", "tag_swapped", "outputs_exchanged", "double_spend_second"];

// ---- the tests -------------------------------------------------------------------------------------------------------------------------------

/// The committed corpus: every entry is 751 B (a repeat payment) or 1,551 B (a first payment), and verifies under the genesis key with its
/// recorded words (the honest ones through the wallet's own node-view, the attacks on their own terms). The file's sha256 is
/// pinned beside it. Runs with no prover, no Go and no SRS: this is the CI-able check (DW-808).
#[test]
fn the_committed_corpus_verifies_and_matches_its_pin() {
    let ps = load();
    let names: Vec<&str> = ps.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, HONEST.iter().chain(ATTACK).copied().collect::<Vec<_>>(), "the corpus holds exactly the named payments, in order");
    // The COMMITTED public key (not the asset directory's): this check needs no prover, no Go and no SRS, so CI can run it (DW-808).
    let vk = agc_plonk_verifier::VerifyingKey::from_bytes(&std::fs::read(common::repo().join("circuits/plonk/vk/agc_payment.vk")).unwrap()).unwrap();
    assert_eq!(
        vk.fingerprint().iter().map(|b| format!("{b:02x}")).collect::<String>(),
        pins().vk,
        "the key the corpus is pinned to is the committed one (DW-813)"
    );
    for p in &ps {
        // `double_spend_second` verifies like an honest payment (same nullifier as `valid`, another recipient): the NODE's nullifier set refuses it.
        if HONEST.contains(&p.name.as_str()) || p.name == "double_spend_second" {
            let s = statement_of_wire(&p.wire).unwrap_or_else(|e| panic!("{}: the wallet's statement from the bytes: {e}", p.name));
            assert_eq!(s.words().unwrap().to_vec(), p.words, "{}: the wallet's statement equals the recorded words", p.name);
            verify_wire(&vk, &p.wire).unwrap_or_else(|e| panic!("{}: the honest payment verifies as a node checks it: {e}", p.name));
        } else if OFF_ROSTER.contains(&p.name.as_str()) {
            // The circuit binds no roster: the proof is genuine, and the node's decode names the city before any proof.
            assert!(matches!(statement_of_wire(&p.wire), Err(WireRefusal::CityNotOnRoster { .. })), "{}: the reader refuses the city by name", p.name);
            verify_wire(&vk, &p.wire).expect_err(&format!("{}: the wallet's node-view must refuse the attack", p.name));
            agc_plonk_verifier::verify(&vk, proof_of(&p.wire), &p.words).unwrap_or_else(|e| panic!("{}: valid on its own terms: {e}", p.name));
        } else {
            assert!(BY_THE_BYTES.contains(&p.name.as_str()), "{}: a name this test does not know", p.name);
            let s = statement_of_wire(&p.wire).unwrap_or_else(|e| panic!("{}: the wallet's statement from the bytes: {e}", p.name));
            assert_ne!(s.words().unwrap().to_vec(), p.words, "{}: the attack's words are not the wallet's view (the derivation must differ)", p.name);
            verify_wire(&vk, &p.wire).expect_err(&format!("{}: the wallet's node-view must refuse the attack", p.name));
            agc_plonk_verifier::verify(&vk, proof_of(&p.wire), &p.words).unwrap_or_else(|e| panic!("{}: valid on its own terms: {e}", p.name));
        }
    }
    // A first payment is the only entry with a trailer among the honest ones, and the double spend shares the nullifier of `valid` (and of `valid_at_floor`).
    let by = |n: &str| ps.iter().find(|p| p.name == n).unwrap();
    assert_eq!((by("valid").wire.len(), by("first_payment").wire.len()), (WIRE_LEN, WIRE_LEN_FIRST));
    assert_eq!(&by("valid").wire[32..64], &by("double_spend_second").wire[32..64], "the double spend shares the nullifier");
    assert_ne!(&by("valid").wire[64..96], &by("double_spend_second").wire[64..96], "and pays another recipient output");
    // The pin: the file's own sha256, committed beside it.
    let bytes = std::fs::read(corpus_path()).unwrap();
    let got = common::sha_hex(&bytes);
    let pin = std::fs::read_to_string(corpus_pin_path()).expect("payments.txt.sha256 is committed beside the corpus");
    assert!(pin.starts_with(&got), "the corpus file does not match its committed sha256: expected {got}");
}

/// The corpus is made from the committed vector case: the `valid` entry's words are `cases.json`'s public inputs, so the corpus,
/// the vectors and the Go circuit all speak of one statement.
#[test]
fn the_valid_entry_is_the_committed_vector_case() {
    let p = load().into_iter().find(|p| p.name == "valid").expect("the valid entry");
    assert_eq!(p.words, case_public_inputs(&case_w("valid")), "the corpus and the vectors agree");
}

/// Regeneration (env-gated; fresh proofs, so the file and its pin move together). The plain `cargo test` run never writes.
#[test]
fn regenerate() {
    if std::env::var_os("AGC_PAYMENTS_REGEN").is_none() {
        return;
    }
    // Story 18.20 criterion 8: the FIRST line names the prover that made the file (every reader skips `#` lines); the pin moves with it.
    let text = format!("{}\n{}", provenance_line("agc_payment.vk"), serialize(&all_entries()));
    std::fs::write(corpus_path(), &text).expect("write the corpus");
    let sum = common::sha_hex(text.as_bytes());
    std::fs::write(corpus_pin_path(), format!("{sum}  payments.txt\n")).expect("write the pin");
    eprintln!("payments.txt: {sum}");
}

/// Story 18.20 criterion 8 (T11): `# provenance: maker=agc_prover maker_sha256=<the agc_prover binary actually used> agc_prover_pin=<AGC_PROVER_SHA256>
/// vk_sha256=<the key the proofs were checked under> commit=<HEAD or unknown> zk=statistical`, held to `toolchain/pins.env` by
/// `plonk-verifier/tests/story_18_20_provenance.rs`. `agc_prover` proves only in the statistical mode (Story 16.2).
fn provenance_line(vk_file: &str) -> String {
    let maker = common::sha_hex(&std::fs::read(assets().join("agc_prover")).expect("the agc_prover that made the corpus"));
    let vk = common::sha_hex(&std::fs::read(assets().join(vk_file)).expect("the key the corpus was made under"));
    let commit = std::process::Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(common::repo())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|c| c.len() == 40)
        .unwrap_or_else(|| "unknown".to_string());
    format!("# provenance: maker=agc_prover maker_sha256={maker} agc_prover_pin={} vk_sha256={vk} commit={commit} zk=statistical", pins().prover)
}
