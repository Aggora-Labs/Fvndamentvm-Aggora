//! Story 24.7a, T3 (D-909 section 2 item 2) `[CANDIDATE]`: the verifier's two shapes (10 and 13 public inputs, the pair-key circuits `payment` and
//! `payment2`) against REAL proofs made under the REAL pinned keys, which are the keys made on Aztec's Ignition points (`circuits/plonk/README.md`,
//! `toolchain/pins.env`). The proofs are gnark's own, made by the oracle (`circuits/plonk/cmd/agc-plonk-oracle`) under the real proving keys and held in the
//! committed corpora (`corpus/corpus.txt`, `corpus2/corpus2.txt`: the honest cases `valid` with trailer flag 0 and `handshake_trailer` with flag 1, each with
//! gnark's verdict on every bit flip); the verification keys are read from the COMMITTED files the node compiles in and held to their pins. (The Go side of the
//! same proofs, made by `cmd/agc-prove-v2` under the installed keys, is `TestStory247aRealProofsVerifyUnderTheRealKeys`.) Replaces Story 24.7c's
//! `story_24_7c_new_shapes.rs`, which proved on a throwaway setup and needed `AGC_V2_PROOF_DIR`: these tests need no environment variable.
//!
//! Nothing here shows a circuit sound: it shows the Rust verifier agrees with gnark on the real keys and refuses what it must (I-9).

mod common;
use common::*;

use agc_plonk_verifier::{verify, Error, Shape, VerifyingKey, PUBLIC_INPUTS, PUBLIC_INPUTS_TWO};
use std::path::{Path, PathBuf};

const COMMAND: &str = "(cd circuits/plonk && go run -mod=vendor ./cmd/agc-plonk-oracle corpus ... and corpus2 ...)  # plonk-verifier/README.md";

/// toolchain/pins.env, PLONK2_VK_SHA256 (Story 24.7a); the one-input pin is `PINNED_PAYMENT_VK_SHA256` of the common module.
const PINNED_TWO_INPUT_VK_SHA256: &str = "bb483429bd2e760be00c7400f4d36764d0cd29f9bc1b0d616859621a711df709";

struct Made {
    shape: &'static str,
    flag: u8,
    name: String,
    proof: Vec<u8>,
    inputs: Vec<[u8; 32]>,
}

fn repo(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(path)
}

fn corpus2_dir() -> PathBuf {
    match std::env::var_os("AGC_PLONK_CORPUS2") {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("corpus2"),
    }
}

fn words(s: &str) -> Vec<[u8; 32]> {
    s.split(',').map(|h| hex_decode(h).try_into().expect("32 bytes")).collect()
}

/// The honest proofs with flag 0 (`valid`) and flag 1 (`handshake_trailer`) of each shape, from the committed corpora.
fn proofs() -> Vec<Made> {
    let mut made = vec![];
    let c = load_corpus();
    for h in &c.honest {
        if h.name == "valid" || h.name == "handshake_trailer" {
            made.push(Made { shape: "one", flag: u8::from(h.name != "valid"), name: h.name.clone(), proof: h.proof.clone(), inputs: h.inputs.clone() });
        }
    }
    let text = std::fs::read_to_string(corpus2_dir().join("corpus2.txt")).unwrap_or_else(|e| panic!("prerequisite missing: corpus2.txt ({e}). Make it: {COMMAND}"));
    for l in text.lines().filter(|l| l.starts_with("honest ")) {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f[1] == "valid" || f[1] == "handshake_trailer" {
            made.push(Made { shape: "two", flag: u8::from(f[1] != "valid"), name: f[1].to_string(), proof: hex_decode(f[2]), inputs: words(f[3]) });
        }
    }
    let mut have: Vec<(&str, u8)> = made.iter().map(|m| (m.shape, m.flag)).collect();
    have.sort();
    assert_eq!(have, vec![("one", 0), ("one", 1), ("two", 0), ("two", 1)], "one proof of each shape with flag 0 and flag 1");
    made
}

/// The COMMITTED verification keys, the two the node compiles in, each read for its shape and held to its pin and to its `.sha256` file, and equal to the keys the
/// corpora were made under.
fn keys() -> (VerifyingKey, VerifyingKey) {
    let one_bytes = std::fs::read(repo("circuits/plonk/vk/agc_payment.vk")).expect("a committed key");
    let two_bytes = std::fs::read(repo("circuits/plonk/vk/agc_payment2.vk")).expect("a committed key");
    let one = VerifyingKey::from_bytes_for(Shape::OneInput, &one_bytes).expect("the committed one-input key parses as its shape");
    let two = VerifyingKey::from_bytes_for(Shape::TwoInput, &two_bytes).expect("the committed two-input key parses as its shape");
    assert_eq!(hex_encode(&one.fingerprint()), PINNED_PAYMENT_VK_SHA256);
    assert_eq!(hex_encode(&two.fingerprint()), PINNED_TWO_INPUT_VK_SHA256);
    for (file, key) in [("agc_payment.vk.sha256", &one), ("agc_payment2.vk.sha256", &two)] {
        let line = std::fs::read_to_string(repo(&format!("circuits/plonk/vk/{file}"))).expect("a committed .sha256");
        assert!(line.starts_with(&hex_encode(&key.fingerprint())), "{file}");
    }
    // the corpora's keys are the committed ones: the proofs above were made under them
    assert_eq!(load_corpus().vk_main, one_bytes, "corpus/vk.bin is not circuits/plonk/vk/agc_payment.vk");
    assert_eq!(std::fs::read(corpus2_dir().join("vk2.bin")).expect("corpus2/vk2.bin"), two_bytes, "corpus2/vk2.bin is not circuits/plonk/vk/agc_payment2.vk");
    assert_eq!(std::fs::read(corpus2_dir().join("vk1.bin")).expect("corpus2/vk1.bin"), one_bytes, "corpus2/vk1.bin is not circuits/plonk/vk/agc_payment.vk");
    (one, two)
}

fn refusal(shape: Shape, bytes: &[u8]) -> &'static str {
    match VerifyingKey::from_bytes_for(shape, bytes) {
        Err(Error::Key(what)) => what,
        Err(e) => panic!("{shape:?}: refused for another reason: {e:?}"),
        Ok(_) => panic!("{shape:?}: a key of another shape was read"),
    }
}

#[test]
fn story_24_7a_real_proofs_of_both_shapes_verify_with_flag_0_and_1() {
    let (one, two) = keys();
    assert_eq!((one.public_inputs(), one.size(), one.shape()), (10, 1 << 16, Shape::OneInput));
    assert_eq!((two.public_inputs(), two.size(), two.shape()), (13, 1 << 17, Shape::TwoInput));
    assert_eq!((PUBLIC_INPUTS, PUBLIC_INPUTS_TWO), (10, 13));
    let made = proofs();
    for m in &made {
        let id = format!("{} flag {} ({})", m.shape, m.flag, m.name);
        let own = if m.shape == "one" { &one } else { &two };
        assert_eq!(m.proof.len(), 512, "{id}");
        assert_eq!(m.inputs.len(), own.public_inputs(), "{id}");
        verify(own, &m.proof, &m.inputs).unwrap_or_else(|e| panic!("{id}: a real proof under the real key is refused: {e}"));
        // flipped proof bytes: the first, a middle and the last byte of the 512
        for i in [0usize, 100, 300, 511] {
            let mut proof = m.proof.clone();
            proof[i] ^= 1;
            assert!(verify(own, &proof, &m.inputs).is_err(), "{id}: accepted with proof byte {i} flipped");
        }
    }
    // flag 0 and flag 1 are different statements (slot 0's digest absorbs h = H(flag || trailer)): each shape's two proofs carry different ct0
    for shape in ["one", "two"] {
        let ct0 = |flag: u8| -> [u8; 32] {
            let m = made.iter().find(|m| m.shape == shape && m.flag == flag).expect("the proof");
            // ct0 is the 9th of the one-input statement's inputs (index 8) and the 12th of the two-input's (index 11)
            m.inputs[if shape == "one" { 8 } else { 11 }]
        };
        assert_ne!(ct0(0), ct0(1), "{shape}: the two flags give one digest");
    }
}

#[test]
fn story_24_7a_every_public_input_flipped_is_refused() {
    let (one, two) = keys();
    let mut flips = 0;
    for m in proofs() {
        let own = if m.shape == "one" { &one } else { &two };
        let want = if m.shape == "one" { 10 } else { 13 };
        assert_eq!(m.inputs.len(), want);
        verify(own, &m.proof, &m.inputs).expect("control: the honest proof verifies");
        for i in 0..want {
            // the low bit, the high bit of the low byte, and a bit of the most significant byte (which may push the value to r or above: refused, by name or by the pairing)
            for (byte, mask) in [(31usize, 0x01u8), (31, 0x80), (0, 0x10)] {
                let mut inputs = m.inputs.clone();
                inputs[i][byte] ^= mask;
                assert!(verify(own, &m.proof, &inputs).is_err(), "{} flag {}: input {} byte {byte} ^ {mask:#x} verified", m.shape, m.flag, i + 1);
                flips += 1;
            }
            // v + 1 (a different field element, canonical)
            let v = {
                let mut x = m.inputs[i];
                let mut k = 31;
                loop {
                    let (n, o) = x[k].overflowing_add(1);
                    x[k] = n;
                    if !o || k == 0 {
                        break;
                    }
                    k -= 1;
                }
                x
            };
            let mut inputs = m.inputs.clone();
            inputs[i] = v;
            assert!(verify(own, &m.proof, &inputs).is_err(), "{} flag {}: input {} + 1 verified", m.shape, m.flag, i + 1);
            flips += 1;
        }
    }
    println!("{flips} public-input changes, every one refused (10 inputs x 2 proofs, 13 inputs x 2 proofs, four changes each)");
    assert_eq!(flips, 4 * (10 * 2 + 13 * 2));
}

#[test]
fn story_24_7a_a_proof_of_one_circuit_is_refused_under_the_others_key() {
    let (one, two) = keys();
    for m in proofs() {
        let id = format!("{} flag {} ({})", m.shape, m.flag, m.name);
        let (own, other, other_n) = if m.shape == "one" { (&one, &two, 13) } else { (&two, &one, 10) };
        assert!(verify(own, &m.proof, &m.inputs).is_ok(), "{id}: control");
        // its own inputs: refused by count
        match verify(other, &m.proof, &m.inputs) {
            Err(Error::PublicInputCount { got, want }) => assert_eq!((got, want), (m.inputs.len(), other_n), "{id}"),
            r => panic!("{id}: under the other circuit's key with its own inputs: {r:?}"),
        }
        // the inputs padded with zeros, or cut, to the other key's count: a refusal by the key, not by the count
        let mut fitted = m.inputs.clone();
        fitted.resize(other_n, [0u8; 32]);
        assert_eq!(fitted.len(), other_n);
        assert!(verify(other, &m.proof, &fitted).is_err(), "{id}: verified under the other circuit's key with the inputs fitted to its count");
        // and the other key's inputs of any value the proof of this circuit could stand for: the same inputs repeated
        let repeated: Vec<[u8; 32]> = (0..other_n).map(|i| m.inputs[i % m.inputs.len()]).collect();
        assert!(verify(other, &m.proof, &repeated).is_err(), "{id}: verified under the other circuit's key with repeated inputs");
    }
    // the keys themselves: each is read for its own shape and refused by name for the other's
    let (one_bytes, two_bytes) = (
        std::fs::read(repo("circuits/plonk/vk/agc_payment.vk")).unwrap(),
        std::fs::read(repo("circuits/plonk/vk/agc_payment2.vk")).unwrap(),
    );
    assert_eq!(refusal(Shape::OneInput, &two_bytes), "Shape: NbPublicVariables is not 10");
    assert_eq!(refusal(Shape::TwoInput, &one_bytes), "Shape: NbPublicVariables is not 13");
    assert_ne!(one.fingerprint(), two.fingerprint());
}

/// Every `.rs` and `Cargo.toml` under `at`, build directories left out.
fn sources(at: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(at).unwrap_or_else(|e| panic!("{}: {e}", at.display())) {
        let path = entry.expect("a directory entry").path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
        if path.is_dir() {
            if name != "target" && !path.is_symlink() {
                sources(&path, out);
            }
        } else if name.ends_with(".rs") || name == "Cargo.toml" {
            out.push(path);
        }
    }
}

/// `internals` exposes `verify_parsed` and the forger's `seam`: nothing that runs may turn it on. (Story 24.7c's guard that no source named the new shapes is
/// gone with the shapes' gate: they are the running shapes now; this one keeps the part that still matters.)
#[test]
fn story_24_7a_no_node_or_wallet_manifest_turns_on_the_internals_feature() {
    for tree in ["node", "wallet"] {
        let mut files = Vec::new();
        sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(tree), &mut files);
        let (mut running, mut depends) = (0, 0);
        for f in &files {
            let text = String::from_utf8_lossy(&std::fs::read(f).expect("a source file")).into_owned();
            running += usize::from(text.contains("Shape::TwoInput"));
            if f.file_name().is_some_and(|n| n == "Cargo.toml") {
                // every line that names the crate, so a renamed dependency and a table form of its own name are seen too
                let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.starts_with('#')).collect();
                let naming: Vec<&str> = lines.iter().copied().filter(|l| l.contains("agc-plonk-verifier")).collect();
                for line in &naming {
                    depends += 1;
                    assert!(!line.contains("internals") && !line.contains("features") && !line.starts_with('['), "{}: {line}", f.display());
                }
                // and a manifest that names it says `internals` nowhere: a renamed table, or a `[features]` forward, turns it on from another line
                if !naming.is_empty() {
                    assert!(!lines.iter().any(|l| l.contains("internals")), "{}: it depends on the verifier and names `internals`", f.display());
                }
            }
        }
        // control: the walk reads the files that do use the verifier
        assert!(running > 0 && depends > 0, "{tree}: the walk found no use of the verifier ({} files)", files.len());
    }
}
