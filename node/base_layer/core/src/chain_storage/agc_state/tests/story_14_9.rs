// Copyright 2026. The AggoraCoin Project
//
// Story 14.9 (D-811, DW-835, DW-838): **a COMMITTED real payment, through the REAL verifier, in the default suite.** The fixture (`tests/data/story_14_9/`) holds
// ten LocalNet blocks (each with genuine merge-mined proof of work) and four payments built by the wallet through the pinned `agc_prover` for block 11 on the
// roster city 7: a one-input payment (751 B, or 1,551 B with the trailer), a second payment of the SAME note (the double spend), a two-input payment (793 B, or 1,593 B) and a second of the same pair.
// The test replays the blocks into a fresh `AgcChainState::open` (which builds `PaymentValidator::new()`, the committed vk), submits through `AgcMempool`,
// mines through `build_template`, applies, tries the double spends, and reorgs away from the payment block and back.
//
// ⛔ Jean's condition (i): NO seam admits a root, a note or a nullifier to the state, and no stand-in verifier is used: the payments' root exists
// because the replayed blocks made it. The committed corpus (`circuits/plonk/testdata`) is NOT used (no chain produces its root). The generator needs the
// prover (`agc_payment_e2e.rs`, `write_the_story_14_9_fixture`, ignored); this test needs no Go, no prover and no network.
//   cd node && cargo test --release -p tari_core --lib -- --test-threads=1 story_14_9
use sha2::{Digest, Sha256};

use super::*;
use crate::{
    agc_service::{
        junk_defence::Origin,
        mempool::{AgcMempool, AgcMempoolError},
        template::build_template,
    },
    blocks::genesis_block::agc_genesis_id,
    validation::payment::TwoInputPayment,
};

const REGENERATE: &str = "cd node && AGC_PLONK_DIR=$HOME/.agc-plonk cargo test --release -p agc_node --no-default-features --lib write_the_story_14_9_fixture -- --ignored --nocapture --test-threads=1";

macro_rules! fixture_file {
    ($name:literal) => {
        include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_14_9/", $name)) as &'static [u8]
    };
}

/// Every committed file, by name, and the sums that commit them.
fn committed() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("blocks.bin", fixture_file!("blocks.bin").to_vec()),
        ("manifest.json", fixture_file!("manifest.json").to_vec()),
        ("payment_one.bin", fixture_file!("payment_one.bin").to_vec()),
        ("payment_one_double.bin", fixture_file!("payment_one_double.bin").to_vec()),
        ("payment_two.bin", fixture_file!("payment_two.bin").to_vec()),
        ("payment_two_double.bin", fixture_file!("payment_two_double.bin").to_vec()),
    ]
}

const SUMS: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/story_14_9/SHA256SUMS"));

fn hex_of(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// The fixture's own gate, run FIRST: every file's sha256 against the committed sums, and then the genesis id it was made under against this tree's.
/// The error names what differs and the one command that regenerates.
fn check_fixture(files: &[(&str, Vec<u8>)], sums: &str) -> Result<serde_json::Value, String> {
    for (name, bytes) in files {
        let got = hex_of(&Sha256::digest(bytes));
        let want = sums.lines().find_map(|l| l.strip_suffix(&format!("  {name}"))).ok_or(format!("SHA256SUMS commits no sha256 for {name}"))?;
        if got != want {
            return Err(format!("the fixture file {name} has sha256 {got}, SHA256SUMS commits {want}: restore it, or regenerate with: {REGENERATE}"));
        }
    }
    let manifest = files.iter().find(|(n, _)| *n == "manifest.json").map(|(_, b)| b).ok_or("no manifest")?;
    let manifest: serde_json::Value = serde_json::from_slice(manifest).map_err(|e| e.to_string())?;
    let made_under = manifest["genesis_id"].as_str().unwrap_or_default().to_string();
    let now = hex_of(&agc_genesis_id(NET));
    if made_under != now {
        return Err(format!("the fixture predates a genesis move: it was made under genesis id {made_under}, this tree's LocalNet genesis id is {now}: regenerate with: {REGENERATE}"));
    }
    Ok(manifest)
}

fn get_file<'a>(files: &'a [(&str, Vec<u8>)], name: &str) -> &'a [u8] {
    &files.iter().find(|(n, _)| *n == name).expect("a fixture file").1
}

fn blocks_of(bytes: &[u8]) -> Vec<Vec<u8>> {
    let (mut out, mut at) = (Vec::new(), 0usize);
    while at < bytes.len() {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        out.push(bytes[at + 4..at + 4 + len].to_vec());
        at += 4 + len;
    }
    out
}

fn replay<V: PaymentCheck>(s: &mut AgcChainState<V>, blocks: &[Vec<u8>]) {
    for (i, b) in blocks.iter().enumerate() {
        s.apply_block_bytes(b).unwrap_or_else(|e| panic!("fixture block {} must apply: {e:?}", i + 1));
    }
}

fn twin(blocks: &[Vec<u8>]) -> AgcChainState<PaymentValidator> {
    let v = PaymentValidator::new().expect("the real verifier");
    let mut s = AgcChainState::open_with(NET, rules(), Box::new(MemAtomicStore::new()), v, randomx()).expect("open");
    s.apply_genesis().expect("genesis");
    replay(&mut s, blocks);
    s
}

fn cb() -> CoinbaseOutput {
    CoinbaseOutput::new(small(77), tag(77)).expect("canonical pk")
}

fn owed_of(s: &AgcChainState<PaymentValidator>, city: u32) -> u128 {
    s.cities().unwrap().demurrage_in(city).unwrap()
}

/// A fixture edited by one byte fails on its committed sha256 before anything is applied, and says how to regenerate.
#[test]
fn a_fixture_edited_by_one_byte_fails_on_its_sha256_first() {
    let files = committed();
    check_fixture(&files, SUMS).expect("the committed fixture is whole");
    for victim in 0..files.len() {
        let mut edited = files.clone();
        let at = edited[victim].1.len() / 2;
        edited[victim].1[at] ^= 1;
        let err = check_fixture(&edited, SUMS).expect_err("one byte changed");
        assert!(err.contains(files[victim].0) && err.contains("sha256") && err.contains("write_the_story_14_9_fixture"), "{err}");
    }
}

/// A fixture made under another genesis fails FIRST, naming both ids and the regenerate command (the sums are re-made for the edited manifest, so the
/// failing step is the genesis check and not the hash).
#[test]
fn a_fixture_made_under_another_genesis_names_both_ids() {
    let mut files = committed();
    let manifest: serde_json::Value = serde_json::from_slice(get_file(&files, "manifest.json")).unwrap();
    let mut edited = manifest.clone();
    edited["genesis_id"] = serde_json::Value::String("ab".repeat(32));
    let bytes = serde_json::to_vec_pretty(&edited).unwrap();
    let sums: String = SUMS
        .lines()
        .map(|l| if l.ends_with("  manifest.json") { format!("{}  manifest.json\n", hex_of(&Sha256::digest(&bytes))) } else { format!("{l}\n") })
        .collect();
    files.iter_mut().find(|(n, _)| *n == "manifest.json").unwrap().1 = bytes;
    let err = check_fixture(&files, &sums).expect_err("another genesis");
    assert!(err.contains("predates a genesis move") && err.contains(&"ab".repeat(32)) && err.contains(&hex_of(&agc_genesis_id(NET))) && err.contains(REGENERATE), "{err}");
}

/// ⭐ **D-811's test.** See the file header.
#[test]
fn a_committed_real_payment_is_submitted_mined_applied_double_spent_and_reorged_through_the_real_verifier() {
    let files = committed();
    let manifest = check_fixture(&files, SUMS).unwrap_or_else(|e| panic!("{e}"));
    let blocks = blocks_of(get_file(&files, "blocks.bin"));
    assert_eq!(blocks.len() as u64, manifest["blocks"].as_u64().unwrap());
    let city = manifest["city"].as_u64().unwrap() as u32;
    assert!((city as usize) < phase1_math::CITY_COUNT, "a city on the 28,414 roster");
    let p1 = PaymentTransaction::from_wire_bytes(get_file(&files, "payment_one.bin")).expect("a one-input payment");
    let p1d = PaymentTransaction::from_wire_bytes(get_file(&files, "payment_one_double.bin")).expect("a one-input payment");
    let p2 = TwoInputPayment::from_wire_bytes(get_file(&files, "payment_two.bin")).expect("a two-input payment");
    let p2d = TwoInputPayment::from_wire_bytes(get_file(&files, "payment_two_double.bin")).expect("a two-input payment");
    assert_eq!(
        (get_file(&files, "payment_one.bin").len() as u64, get_file(&files, "payment_two.bin").len() as u64),
        (p1.wire_size(), p2.wire_size())
    );
    assert_eq!(p1.nullifier, p1d.nullifier, "the same note");
    assert_eq!(p2.nullifiers(), p2d.nullifiers(), "the same pair");
    assert_ne!(get_file(&files, "payment_one.bin"), get_file(&files, "payment_one_double.bin"), "other randomness: other bytes");
    let owed = u128::from(p1.owed) + u128::from(p2.owed_a) + u128::from(p2.owed_b);
    assert!(owed > 0 && (u32::from(p1.city), u32::from(p2.city_a), u32::from(p2.city_b)) == (city, city, city));
    assert_eq!(u64::from(p1.owed), manifest["one_input"]["owed"].as_u64().unwrap(), "the manifest records what the wire says");

    // ---- The state a node runs: `AgcChainState::open` (PaymentValidator::new(), the committed vk). The fixture's blocks are its only history.
    let mut s = AgcChainState::open(NET, rules(), Box::new(MemAtomicStore::new())).expect("open");
    s.apply_genesis().expect("genesis");
    replay(&mut s, &blocks);
    assert_eq!(s.tip_height().unwrap(), Some(10));
    assert_eq!(owed_of(&s, city), 0, "nothing is credited yet");
    // Both payments' root is in the window because the blocks made it.
    assert!(s.roots().unwrap().contains(&p1.root).unwrap() && s.roots().unwrap().contains(&p2.root).unwrap());

    // ---- Submit. A flipped proof bit is refused by the verifier, named; the honest bytes are accepted by the same verifier.
    let mut pool = AgcMempool::new(PaymentValidator::new().expect("the real verifier")).with_network(NET);
    let mut bad1 = p1.clone();
    bad1.proof[256 + 31] ^= 1;
    let r = pool.submit_from(&Origin::Peer(vec![1u8]), bad1, &s, 0);
    assert!(matches!(r.result, Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed))), "{:?}", r.result);
    let mut bad2 = p2.clone();
    bad2.proof[256 + 31] ^= 1;
    let r = pool.submit_from(&Origin::Peer(vec![2u8]), bad2, &s, 0);
    assert!(matches!(r.result, Err(AgcMempoolError::Rejected(RejectReason::ProofVerificationFailed))), "{:?}", r.result);
    assert!(pool.is_empty(), "a refused payment is not pooled");
    for (who, tx) in [(3u8, crate::validation::payment::AnyPayment::from(p1.clone())), (4, p2.clone().into())] {
        let r = pool.submit_from(&Origin::Peer(vec![who]), tx, &s, 0);
        assert!(r.result.is_ok(), "the real verifier accepts the honest payment: {:?}", r.result);
    }
    assert_eq!(pool.len(), 2);
    // While the first is pending, its double is a pool conflict.
    let r = pool.submit_from(&Origin::Peer(vec![5u8]), p1d.clone(), &s, 0);
    assert!(matches!(r.result, Err(AgcMempoolError::Pool(_))), "{:?}", r.result);

    // ---- Mine: the template carries both, the block applies, the counter moved by EXACTLY owed and the nullifiers are spent.
    let template = build_template(&pool, &mut s, &cb(), 1_000).expect("a template");
    assert_eq!((template.payments.len(), template.two_input_payments.len(), template.degraded_after), (1, 1, None));
    let b11 = build(&mut s, Build::new(template.payments.clone(), 30).with_two_input(template.two_input_payments.clone()));
    // The block's bytes are its measured header + the coinbase output (64) + SEVEN list counts (4 each) + the two payments' wire lengths: the layout `hand_block_bytes` writes and the
    // ten-node harness (`agc_live.py expected_block_bytes`) asserts on the running network.
    let bytes = b11.to_bytes().expect("encodes");
    let (_, rest) = AgcBlock::decode_header(&bytes).expect("a header");
    assert_eq!(bytes.len(), (bytes.len() - rest.len()) + 64 + 7 * 4 + p1.wire_size() as usize + p2.wire_size() as usize, "the block's weight is the stated formula");
    assert_eq!(bytes.len(), b11.encoded_len().unwrap());
    s.apply_block(&b11).expect("the block that carries the real payments applies");
    assert_eq!(owed_of(&s, city), owed, "the city counter moved by exactly `owed`, both lists");
    for nf in [p1.nullifier, p2.nf_a, p2.nf_b] {
        assert!(s.nullifiers().unwrap().contains(&nf).unwrap());
    }
    let after_block = fingerprint(&s);
    pool.on_block_applied(&s).expect("revalidated");
    assert!(pool.is_empty(), "the mined payments left the pool");

    // ---- The double spends: refused at submit, and inside a hand-built block (the block refused, nothing staged).
    let r = pool.submit_from(&Origin::Peer(vec![6u8]), p1d.clone(), &s, 0);
    assert!(matches!(r.result, Err(AgcMempoolError::Rejected(RejectReason::NullifierAlreadySpent))), "{:?}", r.result);
    let r = pool.submit_from(&Origin::Peer(vec![7u8]), p2d.clone(), &s, 0);
    assert!(matches!(r.result, Err(AgcMempoolError::Rejected(RejectReason::NullifierAlreadySpent))), "{:?}", r.result);
    let hand = build(&mut s, Build::unchecked(vec![p1d.clone()], 31));
    assert_rejected_and_unchanged(&mut s, &hand, "the one-input double spend in a block", |e| {
        matches!(e, AgcStateError::Payment { index: 0, reason: RejectReason::NullifierAlreadySpent })
    });
    let hand = build(&mut s, Build::unchecked(Vec::new(), 32).with_two_input(vec![p2d.clone()]));
    assert_rejected_and_unchanged(&mut s, &hand, "the two-input double spend in a block", |e| {
        matches!(e, AgcStateError::TwoInputPayment { index: 0, reason: RejectReason::NullifierAlreadySpent })
    });
    assert_eq!(fingerprint(&s), after_block, "the refusals changed nothing");

    // ---- Reorg away: a heavier branch from block 10 without the payments.
    let mut off = twin(&blocks);
    let branch_off = extend(&mut off, 2, 40);
    let choice = s.choose_fork(10, &branch_off).expect("the heavier branch is chosen");
    s.reorg(&branch_off, choice).expect("the node reorgs onto it");
    assert_eq!(s.tip_height().unwrap(), Some(12));
    assert_eq!(owed_of(&s, city), 0, "the counter is back to its value before");
    for nf in [p1.nullifier, p2.nf_a, p2.nf_b] {
        assert!(!s.nullifiers().unwrap().contains(&nf).unwrap(), "unspent again");
    }
    assert_eq!(s.note_root().unwrap(), off.note_root().unwrap(), "the note tree is the branch's");

    // ---- Reorg back: the original branch extended past it re-applies the payments, once.
    let mut on = twin(&blocks);
    on.apply_block(&b11).expect("the same payment block applies on the twin");
    let tail = extend(&mut on, 2, 50);
    let mut branch_on = vec![b11.clone()];
    branch_on.extend(tail);
    let choice = s.choose_fork(10, &branch_on).expect("the original branch is heavier now");
    s.reorg(&branch_on, choice).expect("the node reorgs back");
    assert_eq!(s.tip_height().unwrap(), Some(13));
    assert_eq!(owed_of(&s, city), owed, "re-applied once: credited by exactly `owed`, never twice");
    for nf in [p1.nullifier, p2.nf_a, p2.nf_b] {
        assert!(s.nullifiers().unwrap().contains(&nf).unwrap());
    }
    assert_eq!(s.note_root().unwrap(), on.note_root().unwrap());
}
