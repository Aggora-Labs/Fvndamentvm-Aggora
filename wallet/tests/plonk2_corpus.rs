//! Story 14.8a (migrated by Story 24.7a to the pair-key format): the committed corpus of REAL two-input payments, `plonk-verifier/corpus/payments2.txt` (and its `.sha256`).
//!
//! The node's tests cannot prove (no Go, no `agc_prover` in `node/`), so the payments its real-verifier tests run through the WHOLE
//! `validate_two_input` (1,593 B for a first payment to a recipient, 793 B for a repeat) are committed here, built by the wallet's own `spend_two` (the canonical pair order, D-813) through the pinned
//! `agc_prover -circuit two`. Everything in the corpus is PUBLIC data: wires, statements and proofs; no sk, no pk, no SRS. The keys are fresh
//! random keys of a throwaway wallet, so a regeneration makes another file (and the pin moves with it).
//!
//! **Regenerate** (fresh proofs; the file's sha256 moves with it):
//!
//! ```text
//! cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets AGC_PAYMENTS2_REGEN=1 \
//!     cargo test --release --test plonk2_corpus -- --nocapture
//! ```
//!
//! Entries (each the wallet's own rule, so each is honest): `valid` (two notes, 300 + 400 AGC, paying 500; a first payment, with the handshake trailer),
//! `notes_reversed` (the same amounts held in the other order: the wallet still orders the pair by nullifier), `last_city` (city 28,413, the last of the
//! 28,414-city roster), and `double_spend_second` (the same two notes as `valid`, another amount, paid to the same recipient once `valid`'s handshake is
//! confirmed, so it is a REPEAT payment, flag 0, 793 B: valid alone, and sharing both nullifiers with `valid`, so only the node's nullifier set can refuse it).
//! `[CANDIDATE]`; nothing clears I-9.
mod common;

use common::{assets, pins, prover2};
use wallet::hash::{tag, Field, Hasher};
use wallet::keys::Keys;
use wallet::note::Note;
use wallet::pair_state::{PairChain, PairTx, Payer, CONFIRM_DEPTH};
use wallet::plonk::pay::{select_pair_excluding, shape_of_len, spend_two, statement_of_wire2, two_input_len, verify_wire2, BuiltPayment2, Shape, OFF2_FLAG, OFF2_OUT0, WIRE_LEN_TWO, WIRE_LEN_TWO_FIRST};
use wallet::send::{fee_for_size, Membership, PaymentRequest, TREE_DEPTH};

const COIN: u64 = 1_000_000_000;
const EPOCH: u32 = 15;

fn corpus_path() -> std::path::PathBuf {
    common::repo().join("plonk-verifier/corpus/payments2.txt")
}

fn corpus_pin_path() -> std::path::PathBuf {
    common::repo().join("plonk-verifier/corpus/payments2.txt.sha256")
}

/// One holder's notes at leaves 0, 1, ... of ONE tree whose other leaves are empty (stamps 3, 4, ...), and its keys.
struct World {
    h: Hasher,
    me: Keys,
    to: Keys,
    notes: Vec<Note>,
    levels: Vec<Vec<Field>>,
    zero: Vec<Field>,
}

fn world(amounts: &[u64]) -> World {
    let mut h = Hasher::new().unwrap();
    let (_, me) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let (_, to) = Keys::generate(agc_constants::Network::MainNet, &mut h).unwrap();
    let mut notes = vec![];
    for (i, a) in amounts.iter().enumerate() {
        let mut r = [0u8; 32];
        r[31] = 70 + i as u8;
        let mut n = Note::new(&mut h, me.address().pk, *a, r, 3 + i as u32).unwrap();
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
        let next = (0..prev.len()).step_by(2).map(|i| h.sponge(&[tag("AGC/v1/node"), prev[i], prev.get(i + 1).copied().unwrap_or(zero[l])]).unwrap()).collect();
        levels.push(next);
    }
    World { h, me, to, notes, levels, zero }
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

struct Entry {
    name: &'static str,
    wire: Vec<u8>,
    words: Vec<Field>,
}

/// A chain of blocks in memory, enough for the payer to see its own payment confirmed (a repeat is made only under a pair whose handshake is).
struct Chain {
    blocks: Vec<Vec<PairTx>>,
}

impl PairChain for Chain {
    type Error = String;
    fn tip(&mut self) -> Result<u64, String> {
        Ok(self.blocks.len() as u64)
    }
    fn block(&mut self, height: u64) -> Result<Vec<PairTx>, String> {
        self.blocks.get((height - 1) as usize).cloned().ok_or_else(|| format!("no block {height}"))
    }
}

/// The payer reads a chain in which `built` was mined at height 1 and `CONFIRM_DEPTH - 1` blocks followed: its handshake is confirmed.
fn confirm(payer: &mut Payer, built: &BuiltPayment2) {
    let tx = PairTx {
        epoch: EPOCH,
        trailer: built.statement.trailer.map(|t| t.to_vec()),
        outputs: vec![built.statement.out0.clone(), built.statement.out1.clone()],
    };
    let mut chain = Chain { blocks: vec![vec![tx]] };
    chain.blocks.extend((1..CONFIRM_DEPTH).map(|_| Vec::new()));
    payer.sync(&mut chain).expect("the payer reads the chain");
}

fn build(w: &mut World, payer: &mut Payer, name: &'static str, amount: u64, city: u32) -> (Entry, BuiltPayment2) {
    let req = PaymentRequest { recipient: w.to.pair_address().clone(), amount, city, epoch: EPOCH };
    // A first payment (no confirmed pair with the recipient) carries the 800 B trailer, and its fee floor is that length's.
    let len = two_input_len(payer.will_handshake(&req.recipient));
    let sel = select_pair_excluding(&w.notes, EPOCH, amount, fee_for_size(len), &[]).unwrap_or_else(|e| panic!("{name}: a pair: {e}"));
    let World { h, me, notes, levels, zero, .. } = w;
    let look = |n: &Note| membership_in(levels, zero, n);
    let built = spend_two(h, me, payer, notes, &sel, &look, &req, &prover2(), 0).unwrap_or_else(|e| panic!("{name}: built and proved: {e}"));
    assert_eq!(built.wire.len(), len);
    assert!(built.statement.nf_a < built.statement.nf_b, "{name}: the canonical order");
    let words = built.statement.words().expect("the statement's words").to_vec();
    (Entry { name, wire: built.wire.clone(), words }, built)
}

fn all_entries() -> Vec<Entry> {
    let mut a = world(&[300 * COIN, 400 * COIN]);
    let mut payer = Payer::new();
    let (valid, first) = build(&mut a, &mut payer, "valid", 500 * COIN, 12_345);
    assert_eq!(valid.wire.len(), WIRE_LEN_TWO_FIRST);
    confirm(&mut payer, &first);
    // The same payer, the same recipient, the same two notes: a repeat payment (no trailer) that shares both nullifiers with `valid`.
    let (double, _) = build(&mut a, &mut payer, "double_spend_second", 450 * COIN, 12_345);
    assert_eq!(double.wire.len(), WIRE_LEN_TWO, "a repeat payment: no handshake trailer");
    let mut b = world(&[400 * COIN, 300 * COIN]);
    let (reversed, _) = build(&mut b, &mut Payer::new(), "notes_reversed", 500 * COIN, 7);
    let mut c = world(&[350 * COIN, 350 * COIN]);
    let (last, _) = build(&mut c, &mut Payer::new(), "last_city", 600 * COIN, 28_413);
    vec![valid, reversed, last, double]
}

fn serialize(es: &[Entry]) -> String {
    let mut s = String::new();
    s.push_str("# Story 14.8a, migrated by Story 24.7a: the committed corpus of REAL two-input payments, made by the wallet (spend_two) through the pinned agc_prover -circuit two.\n");
    s.push_str("# PUBLIC data: 1,593 B wires (a first payment) and 793 B wires (a repeat), thirteen public-input words, 512 B proofs. No sk, no pk, no SRS. Regenerate:\n");
    s.push_str("#   cd wallet && AGC_PLONK_DIR=$PWD/target/plonk-assets AGC_PAYMENTS2_REGEN=1 cargo test --release --test plonk2_corpus -- --nocapture\n");
    s.push_str("# payment2 <name> <wire hex> <13 public-input words, comma separated, the order the proof verifies under>\n");
    for e in es {
        let words: Vec<String> = e.words.iter().map(|w| w.iter().map(|b| format!("{b:02x}")).collect()).collect();
        s.push_str(&format!("payment2 {} {} {}\n", e.name, e.wire.iter().map(|b| format!("{b:02x}")).collect::<String>(), words.join(",")));
    }
    s
}

fn load() -> Vec<(String, Vec<u8>, Vec<Field>)> {
    let text = std::fs::read_to_string(corpus_path()).expect("plonk-verifier/corpus/payments2.txt is COMMITTED public data (Story 14.8a): regenerate it with the command in its header");
    let unhex = |s: &str| -> Vec<u8> { (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect() };
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split(' ').collect();
            assert_eq!(f[0], "payment2");
            (f[1].to_string(), unhex(f[2]), f[3].split(',').map(|w| <[u8; 32]>::try_from(unhex(w)).unwrap()).collect())
        })
        .collect()
}

/// The committed two-input corpus: every entry is 1,593 B (a first payment) or 793 B (a repeat), its pair in the canonical order, its statement the wallet's
/// node-view, and it verifies under the COMMITTED two-input key (the one the node compiles in) with its recorded words. The file's sha256 is pinned beside it. No prover needed.
#[test]
fn the_committed_two_input_corpus_verifies_and_matches_its_pin() {
    let ps = load();
    assert_eq!(ps.iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["valid", "notes_reversed", "last_city", "double_spend_second"]);
    let vk = agc_plonk_verifier::VerifyingKey::from_bytes_for(
        agc_plonk_verifier::Shape::TwoInput,
        &std::fs::read(common::repo().join("circuits/plonk/vk/agc_payment2.vk")).unwrap(),
    )
    .unwrap();
    assert_eq!(vk.fingerprint().iter().map(|b| format!("{b:02x}")).collect::<String>(), pins().vk2, "the committed key is the pinned one");
    for (name, wire, words) in &ps {
        let first = name != "double_spend_second";
        assert_eq!(shape_of_len(wire.len()), Some((Shape::Two, first)), "{name}: its length says its shape and its flag");
        assert_eq!(wire.len(), if first { WIRE_LEN_TWO_FIRST } else { WIRE_LEN_TWO }, "{name}");
        assert_eq!(wire[OFF2_FLAG], u8::from(first), "{name}: the flag");
        let s = statement_of_wire2(wire).unwrap_or_else(|e| panic!("{name}: the node-view: {e}"));
        assert!(s.nf_a < s.nf_b, "{name}: ordered");
        assert_eq!(s.trailer.is_some(), first, "{name}");
        assert_eq!(&s.words().unwrap().to_vec(), words, "{name}: the wallet's statement equals the recorded words");
        verify_wire2(&vk, wire).unwrap_or_else(|e| panic!("{name}: verifies as a node checks it: {e}"));
        assert!(agc_plonk_verifier::verify(&vk, &wire[wire.len() - 512..], words).is_ok());
    }
    let (valid, double) = (&ps[0], &ps[3]);
    assert_eq!(&valid.1[32..96], &double.1[32..96], "the double spend shares both nullifiers with valid");
    assert_ne!(&valid.1[OFF2_OUT0..OFF2_OUT0 + 32], &double.1[OFF2_OUT0..OFF2_OUT0 + 32], "and pays another recipient output");
    let got = common::sha_hex(&std::fs::read(corpus_path()).unwrap());
    let pin = std::fs::read_to_string(corpus_pin_path()).expect("payments2.txt.sha256 is committed beside the corpus");
    assert!(pin.starts_with(&got), "the corpus file does not match its committed sha256: expected {got}");
}

/// Regeneration (env-gated; fresh proofs and fresh keys, so the file and its pin move together). The plain `cargo test` run never writes.
#[test]
fn regenerate() {
    if std::env::var_os("AGC_PAYMENTS2_REGEN").is_none() {
        return;
    }
    let _ = assets();
    // Story 18.20 criterion 8: the FIRST line names the prover that made the file (every reader skips `#` lines); the pin moves with it.
    let text = format!("{}\n{}", provenance_line("agc_payment2.vk"), serialize(&all_entries()));
    std::fs::write(corpus_path(), &text).expect("write the corpus");
    let sum = common::sha_hex(text.as_bytes());
    std::fs::write(corpus_pin_path(), format!("{sum}  payments2.txt\n")).expect("write the pin");
    eprintln!("payments2.txt: {sum}");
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
