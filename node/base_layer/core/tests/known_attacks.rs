// Copyright 2026. The AggoraCoin Project
//
// Story 2.9, rewritten on PLONK by Story 14.8: the permanent known-attack suite. Every attack the prototype's `archive/experiments/money-flow/noir/chain.py` checked, run against the
// node's real payment validator (`validation::payment::PaymentValidator`: the real in-process PLONK verifier under the compiled-in, fingerprint-pinned key, the
// Story 2.5's real root window and nullifier set; since Story 24.7a the node holds no `k` table on the payment path: the circuit proves `owed` against the frozen `k` tree), plus the adjacent cases the prototype never covered. Run it with
//
//     cargo test -p tari_core --release --test known_attacks -- --test-threads=1
//
// ## Where the payments come from
//
// The node cannot prove (no Go, no `agc_prover` here), so every payment is taken from the COMMITTED corpus `plonk-verifier/corpus/payments.txt` (public data:
// pair-key wires (751 B, 1,551 B with a trailer) and the ten words each proof verifies under; `wallet/tests/plonk_corpus.rs` regenerates it, Story 24.7a P6). The attacks that need a prover to make a
// self-consistent proof of a lie (a wrong `k`, a fresh double spend) are corpus entries made once by the real prover; the attacks that are a mutation of an
// honest payment's bytes (a tampered `owed`, a wrong city) are made here by editing the wire. The attacks that are about the CIRCUIT refusing to prove
// (`owed` off the minimum, city 65,536) are pinned by the Go circuit's own cases (`circuits/plonk/testdata/cases.json`, run by `circuits/plonk`'s tests in
// the `prover` CI job), which is where the prover refuses them; this file holds the node's side of each and only CROSS-REFERENCES those cases
// (`assert_circuit_case_refuses`: committed, `expect: refuse`), it does not run them.
//
// ## What each test is held to
//
// * **The reason, not just the rejection.** Every negative case asserts the exact `RejectReason`.
// * **A control beside every attack that could be vacuous.** The honest payment is accepted; each corpus attack is shown valid on its own terms under the genesis
//   key where only a node-side rule rejects it; city 28,413 and a root exactly at the window edge are accepted.
//
// ## Silent deletion is visible
//
// `SUITE` below is the suite's contents. `the_suite_has_every_attack_it_promises` fails if any listed test is removed or renamed, and if a test is added
// without being listed. Removing any attack test is an Ask First (Story 2.9).
//
// ⚠️ A green suite says nothing about circuit soundness (I-9): these tests find a wrong node, they do not prove a right circuit.
use agc_plonk_verifier::VerifyingKey;
use tari_core::{
    blocks::agc_block::{AgcBlock, AgcBlockBody, AgcBlockHeader, CoinbaseOutput},
    chain_storage::{
        agc_state::{AgcChainState, AgcStateError},
        atomic::MemAtomicStore,
        nullifiers::NullifierSet,
        poseidon2::Field,
        roots::{RootWindow, ROOT_WINDOW_LEN},
    },
    validation::payment::{city_to_wire, PaymentTransaction, PaymentValidator, RejectReason, WireError, GENESIS_VK, ROSTER_SIZE},
};

const CORPUS: &str = include_str!("../../../../plonk-verifier/corpus/payments.txt");
const ORACLE_CORPUS: &str = include_str!("../../../../plonk-verifier/corpus/corpus.txt");

/// The suite's contents, in file order. Kept in step with the tests below by `the_suite_has_every_attack_it_promises`.
const SUITE: &[&str] = &[
    // The six matrix rows.
    "tampered_owed_is_rejected_by_the_proofs_binding",
    "a_no_decay_claim_is_refused_k_and_the_age_being_private",
    "a_replayed_proof_is_rejected_by_the_nullifier",
    "a_fresh_double_spend_is_rejected_by_the_nullifier_alone",
    "city_28414_is_rejected_by_the_node_and_65536_refused_by_the_circuit",
    "a_root_older_than_the_window_is_rejected",
    // The adjacent cases.
    "owed_underpaid_by_one_unit_is_rejected_everywhere",
    "owed_overpaid_by_one_unit_is_rejected_everywhere",
    "a_k_of_another_age_or_outside_the_tree_is_refused_by_the_circuit_and_a_wrong_owed_by_the_node",
    "city_28413_is_a_destination_and_city_28414_is_refused_off_the_roster",
    "a_root_exactly_at_the_window_boundary_is_accepted_and_one_past_it_is_not",
    "a_proof_from_a_different_circuit_version_is_rejected_by_the_genesis_vk",
    // The proof-of-work row (Story 12.7): the node's block path, not the payment validator.
    "a_proof_of_work_made_for_another_header_is_rejected_by_name",
    // The positive control every negative case leans on.
    "the_honest_payment_is_accepted",
    // The suite's own manifest.
    "the_suite_has_every_attack_it_promises",
];

// ---- fixtures -------------------------------------------------------------------------------------------------

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len() / 2).map(|i| u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()).collect()
}

/// A corpus payment: its wire (751 B, or 1,551 B with a trailer) and the ten words its proof verifies under.
struct Corpus {
    wire: Vec<u8>,
    words: Vec<Field>,
}

fn corpus(name: &str) -> Corpus {
    let l = CORPUS.lines().find(|l| l.starts_with(&format!("payment {name} "))).unwrap_or_else(|| panic!("no corpus payment {name}"));
    let f: Vec<&str> = l.split(' ').collect();
    Corpus { wire: unhex(f[2]), words: f[3].split(',').map(|w| Field::try_from(unhex(w)).unwrap()).collect() }
}

fn tx_of(wire: &[u8]) -> PaymentTransaction {
    PaymentTransaction::from_wire_bytes(wire).expect("a corpus wire decodes")
}

fn genesis_vk() -> VerifyingKey {
    VerifyingKey::from_bytes(GENESIS_VK).expect("the compiled-in key parses")
}

/// The proof is valid for the words the prover used, under the genesis key (the control for an attack only a node-side rule refuses).
fn valid_on_its_own_terms(c: &Corpus) -> bool {
    agc_plonk_verifier::verify(&genesis_vk(), &c.wire[c.wire.len() - 512..], &c.words).is_ok()
}

fn honest_tx() -> PaymentTransaction {
    tx_of(&corpus("valid_at_floor").wire)
}

fn validator() -> PaymentValidator {
    PaymentValidator::new().expect("start the validator against the genesis vk")
}

/// The height a payment of `tx`'s epoch is validated at: the first block of its epoch, so `epoch_at_height` agrees.
fn height_of(tx: &PaymentTransaction) -> u64 {
    let h = u64::from(tx.epoch) * phase1_math::BLOCKS_PER_EPOCH;
    assert!(h > ROOT_WINDOW_LEN, "the fixture epoch must put `height - 1` at or past ROOT_WINDOW_LEN, or `window` underflows");
    h
}

/// A root window whose tip is `height - 1` and which holds `root` as the root pushed at `root_height`; every other height
/// holds a distinct filler. The window spans `[tip - ROOT_WINDOW_LEN, tip]` so the boundary cases can place `root` exactly.
fn window(tip: u64, root: Field, root_height: u64) -> RootWindow {
    assert!(tip >= ROOT_WINDOW_LEN, "the window needs a tip of at least ROOT_WINDOW_LEN");
    assert!((tip - ROOT_WINDOW_LEN..=tip).contains(&root_height), "the root must land inside the built window");
    let mut w = RootWindow::in_memory();
    for h in (tip - ROOT_WINDOW_LEN)..=tip {
        if h == root_height {
            w.push(h, root).unwrap();
        } else {
            let mut f = [0xEEu8; 32];
            f[24..].copy_from_slice(&h.to_be_bytes());
            w.push(h, f).unwrap();
        }
    }
    w
}

/// The usual world for a payment: its root is the newest root, the nullifier set empty.
fn world(tx: &PaymentTransaction) -> (u64, RootWindow, NullifierSet) {
    let height = height_of(tx);
    (height, window(height - 1, tx.root, height - 1), NullifierSet::in_memory())
}

fn validate(v: &mut PaymentValidator, tx: &PaymentTransaction) -> Result<(), RejectReason> {
    let (height, roots, nulls) = world(tx);
    v.validate(tx, height, &roots, &nulls)
}

// ---- the tests ------------------------------------------------------------------------------------------------

#[test]
fn the_honest_payment_is_accepted() {
    let tx = honest_tx();
    assert_eq!(validate(&mut validator(), &tx), Ok(()), "a genuine payment against the genesis vk must be accepted");
    // The VALIDATOR's bound is the circuit's `CITY_ID_BOUND` (65,536): both of these are genuine proofs for ids in the headroom, so it accepts them.
    // Membership of the live roster is the state's check (`check_payment_city`), where city 28,535 is refused since Story 1.24 (D-808: 28,414 cities,
    // the last 28,413): see `city_28413_is_a_destination_and_city_28414_is_refused_off_the_roster`.
    for name in ["valid_at_floor", "first_payment", "city_28413", "city_28414", "city_65535"] {
        assert_eq!(validate(&mut validator(), &tx_of(&corpus(name).wire)), Ok(()), "{name}");
    }
}

// ---- the six matrix rows --------------------------------------------------------------------------------------

/// Row 1, "Tampered owed": `owed` changed after proving. The proof no longer matches the public inputs the node builds, so it is `ProofVerificationFailed`, and
/// nothing cheaper decides it (the fee floor charges wire size, not `owed`).
#[test]
fn tampered_owed_is_rejected_by_the_proofs_binding() {
    let honest = honest_tx();
    for (label, owed) in [("one lower", honest.owed - 1), ("one higher", honest.owed + 1), ("zero", 0)] {
        let mut tx = honest.clone();
        tx.owed = owed;
        assert_eq!(validate(&mut validator(), &tx), Err(RejectReason::ProofVerificationFailed), "owed {label}");
    }
}

/// Row 2, "Wrong k" (Story 24.7a P6: the new-format counterpart; the old attack cannot be made any more). The age and `k` are PRIVATE since this story: the wire carries
/// no age and no `k`, and the node derives none. An attacker who wants "no decay" (`k = 2^64`, owed exactly 0) must either prove it, which the circuit refuses (its
/// frozen `k` tree and its age equation: the committed cases `k_is_the_scale_nothing_owed`, `owes_nothing_at_age_12`, `free_k_into_owed_owes_nothing`, `age_zero_claimed_stamp_kept`,
/// cross-referenced here, run by the Go tests), or put `owed = 0` on the wire of a payment proved for the honest `owed`, which the node refuses as a failed proof.
/// The control is the corpus's `age_zero` payment: `owed = 0` is a genuine payment when the note is no older than the epoch.
#[test]
fn a_no_decay_claim_is_refused_k_and_the_age_being_private() {
    for (name, why) in [("k_is_the_scale_nothing_owed", "k_lookup"), ("owes_nothing_at_age_12", "owed"), ("free_k_into_owed_owes_nothing", "owed"), ("age_zero_claimed_stamp_kept", "age")] {
        assert_circuit_case_refuses(name, why);
    }
    let age_zero_payment = corpus("age_zero");
    assert!(valid_on_its_own_terms(&age_zero_payment), "control: the proof is valid under the genesis key for the words it was made for");
    let age_zero = tx_of(&age_zero_payment.wire);
    assert_eq!(age_zero.owed, 0, "control: a note of age 0 owes nothing, honestly");
    assert!(tx_of(&age_zero_payment.wire).wire_size() == 751 && age_zero.fee < honest_tx().fee, "control: it is not at the fee floor, so the verdict on it is the proof's alone (the whole `validate` would stop at the fee)");
    let honest = honest_tx();
    assert_ne!(honest.owed, 0, "the honest owed must not already be 0, or this proves nothing");
    let mut tx = honest.clone();
    tx.owed = 0;
    assert_eq!(validate(&mut validator(), &tx), Err(RejectReason::ProofVerificationFailed), "no decay claimed on a payment proved for its owed");
}

/// Row 3, "Replayed proof": the same transaction twice. The first is accepted; once its nullifier is in the set (the block that carried it is applied), the
/// identical bytes are refused for the nullifier, not for anything about the proof.
#[test]
fn a_replayed_proof_is_rejected_by_the_nullifier() {
    let tx = honest_tx();
    let (height, mut roots, mut nulls) = world(&tx);
    let mut v = validator();
    assert_eq!(v.validate(&tx, height, &roots, &nulls), Ok(()), "control: accepted the first time");

    // Apply the block that carried it: its root is recorded for `height`, its nullifier spent at `height`.
    roots.push(height, [0xAB; 32]).unwrap();
    nulls.begin_block(height).unwrap();
    nulls.insert_if_absent(tx.nullifier).unwrap();
    nulls.commit_block().unwrap();

    // Same bytes, next height (same epoch, root still in the window).
    assert_eq!(phase1_math::epoch_at_height(height + 1), tx.epoch);
    assert_eq!(v.validate(&tx, height + 1, &roots, &nulls), Err(RejectReason::NullifierAlreadySpent));
}

/// Row 4, "Fresh double spend": the same note, spent again with a **new proof** (a new recipient blinding, so a different output commitment and different
/// proof bytes). Every public input is fresh, so nothing but the nullifier can catch it. Shown by accepting the second proof on an empty nullifier set.
#[test]
fn a_fresh_double_spend_is_rejected_by_the_nullifier_alone() {
    let first = honest_tx();
    let second_tx = tx_of(&corpus("double_spend_second").wire);

    assert_eq!(second_tx.nullifier, first.nullifier, "same note, so the same nullifier");
    assert_ne!(second_tx.proof, first.proof, "a fresh proof, not a replay");
    assert_ne!(second_tx.out0, first.out0);
    let mut v = validator();
    assert_eq!(validate(&mut v, &second_tx), Ok(()), "control: on an unspent nullifier the fresh proof is valid and accepted");

    let (height, roots, mut nulls) = world(&second_tx);
    nulls.begin_block(height - 1).unwrap();
    nulls.insert_if_absent(first.nullifier).unwrap();
    nulls.commit_block().unwrap();
    // `height - 1` is the nullifier set's tip now; the window's tip is `height - 1` too, so `height` agrees with both.
    assert_eq!(v.validate(&second_tx, height, &roots, &nulls), Err(RejectReason::NullifierAlreadySpent));
}

/// Row 5, "City past the bound" (D-211, Story 10.4, DW-2106). The circuit's bound `CITY_ID_BOUND` = 65,536 is exactly the width of the wire's `u16` city: a city of
/// 65,536 or more cannot be written into a payment at all, and a message that names one is refused by name (`WireError::FieldTooWide`), never narrowed to a live
/// city. An id below it is NOT refused by the validator, because it may be a city a decision added: whether it is a live city at the spend's epoch is the state's check (`AgcChainState::check_payment_city`, tested in `agc_state::tests::awards::story_10_4`).
/// The circuit proves ids past the roster in the headroom (`cases.json` `city_34100`; corpus `city_65535`) and refuses 65,536 (`cases.json` `city_65536`,
/// run by the Go tests). ⚠️ Renamed with the roster (D-806 then D-808, 2026-11-13: 34,100 -> 28,536 -> 28,414 cities); the SUITE below pins the new name.
#[test]
fn city_28414_is_rejected_by_the_node_and_65536_refused_by_the_circuit() {
    assert_eq!(ROSTER_SIZE, 28_414, "the genesis roster's size");

    // The node: a city past the circuit's bound is refused where it is read, by name, before any payment exists (65,536 would narrow to city 0 if it were cast).
    for city in [65_536u32, 70_000] {
        assert_eq!(city_to_wire("city", city), Err(WireError::FieldTooWide { field: "city", value: u64::from(city), bytes: 2 }));
    }
    // An id in the headroom is past the roster's 28,414 but is not this check's to refuse: it gets as far as the proof, which fails because the honest proof was
    // made for another city.
    for city in [28_414u16, 40_000, 65_535] {
        let mut tx = honest_tx();
        tx.city = city;
        assert_eq!(validate(&mut validator(), &tx), Err(RejectReason::ProofVerificationFailed), "city {city}");
    }
    // The circuit's side is NOT run here (the node cannot prove): it is `circuits/plonk/payment/cases_test.go::TestCases`, which runs case `city_65536`
    // through the compiled constraint system in the `prover` CI job. What this file pins is only that the case is committed, expects a refusal and is
    // about the city (a cross-reference, so deleting or flipping the Go case is seen here too).
    assert_circuit_case_refuses("city_65536", "city");
    assert!(PaymentTransaction::from_wire_bytes(&honest_tx().to_wire_bytes().unwrap()).is_ok());
}

/// Row 6, "Stale root": a root older than the window. Proof and everything else is genuine; only the root's age decides.
#[test]
fn a_root_older_than_the_window_is_rejected() {
    let tx = honest_tx();
    let height = height_of(&tx);
    let tip = height - 1;
    let roots = window(tip, tx.root, tip - ROOT_WINDOW_LEN); // 101 blocks back: one past the window
    assert_eq!(validator().validate(&tx, height, &roots, &NullifierSet::in_memory()), Err(RejectReason::RootNotInWindow));

    // And a root the chain never had.
    let mut never = tx.clone();
    never.root = [0x12; 32]; // a CANONICAL field element the chain never had (the cheap canonicity check runs before the window since Story 24.7a P4, DW-2111: [0x42; 32] is not canonical)
    let roots = window(tip, tx.root, tip); // the window holds the honest root, not this one
    assert_eq!(validator().validate(&never, height, &roots, &NullifierSet::in_memory()), Err(RejectReason::RootNotInWindow));
}

// ---- the adjacent cases the prototype did not cover ------------------------------------------------------------

/// `owed` off by one unit from the minimum, in either direction, on a payment whose honest `owed` is the table's minimum: a transaction that lies about `owed` after
/// proving is refused by the node (the circuit's own refusal to PROVE a non-minimal `owed` is the Go cases `underpaid_owed` and `overpaid_owed`).
fn owed_off_by(delta: i64) {
    let honest = honest_tx();
    let mut tx = honest.clone();
    tx.owed = honest.owed.checked_add_signed(delta).unwrap();
    // Cross-reference only (see `assert_circuit_case_refuses`): the circuit's refusal to prove either direction is run by the Go tests, not here.
    assert_circuit_case_refuses(if delta < 0 { "underpaid_owed" } else { "overpaid_owed" }, "owed");
    assert_eq!(validate(&mut validator(), &tx), Err(RejectReason::ProofVerificationFailed));
}

/// **A cross-reference, not an execution.** The node's tests cannot run the circuit (no Go in the node's build, D-233). The circuit's refusal to PROVE
/// a lie is `circuits/plonk/payment/cases_test.go::TestCases`, run on every case of `circuits/plonk/testdata/cases.json` by `circuits/plonk/check.sh`
/// in the `prover` CI job. This pins that case `name` is committed there, expects `refuse`, and is classed under `why`, so a case deleted or
/// flipped to `accept` fails the node's suite too, even where the Go tests do not run.
fn assert_circuit_case_refuses(name: &str, why: &str) {
    let cases: serde_json::Value = serde_json::from_str(include_str!("../../../../circuits/plonk/testdata/cases.json")).expect("cases.json parses");
    let list = cases.as_array().or_else(|| cases.get("cases").and_then(|c| c.as_array())).expect("cases.json holds a list of cases");
    let case = list.iter().find(|c| c.get("name").and_then(|n| n.as_str()) == Some(name)).unwrap_or_else(|| panic!("case {name} is committed"));
    assert_eq!(case.get("expect").and_then(|e| e.as_str()), Some("refuse"), "case {name} expects the circuit to refuse");
    assert_eq!(case.get("why").and_then(|e| e.as_str()), Some(why), "case {name} is about {why}");
}

/// Underpaying demurrage by one unit is the profitable direction (theft from the city), and is refused.
#[test]
fn owed_underpaid_by_one_unit_is_rejected_everywhere() {
    owed_off_by(-1);
}

/// Overpaying by one unit is refused too: an overpayment is a covert channel and a wallet fingerprint (design §4.1).
#[test]
fn owed_overpaid_by_one_unit_is_rejected_everywhere() {
    owed_off_by(1);
}

/// `k` from the genuine tree at the **wrong index** (another age's), against a `k` that is **not in the tree at all** (Story 24.7a P6: the new-format counterpart of the
/// two old corpus attacks `k_wrong_index` and `k_foreign`, which cannot be made as a payment since the age and `k` are private). The circuit refuses to PROVE either
/// (the committed cases `k_of_another_age`, `k_plus_1`, `k_minus_1`, `wrong_k_path`, `k_path_of_another_age`, `age_8192_has_no_leaf`, cross-referenced here), so no payment
/// carries one; what the node sees of such an attempt is an `owed` that is not the honest note's minimum, and it refuses that as a failed proof, in both directions and
/// at every size of mistake a wrong `k` makes.
#[test]
fn a_k_of_another_age_or_outside_the_tree_is_refused_by_the_circuit_and_a_wrong_owed_by_the_node() {
    for name in ["k_of_another_age", "k_plus_1", "k_minus_1", "wrong_k_path", "k_path_of_another_age", "age_8192_has_no_leaf"] {
        assert_circuit_case_refuses(name, "k_lookup");
    }
    let honest = honest_tx();
    let mut v = validator();
    for owed in [honest.owed / 2, honest.owed * 2, honest.owed.saturating_add(1_000_000_000), 1] {
        assert_ne!(owed, honest.owed);
        let mut tx = honest.clone();
        tx.owed = owed;
        assert_eq!(validate(&mut v, &tx), Err(RejectReason::ProofVerificationFailed), "owed {owed}");
    }
}

/// The roster bound, at the layer that enforces it (Story 1.24, D-808: 28,414 cities, ids 0..=28,413). The validator's bound is the circuit's
/// `CITY_ID_BOUND`; whether an id is a live city is `AgcChainState::check_payment_city`, the check the mempool and the block path run.
/// * **Positive control:** city 28,413 (`ROSTER_SIZE - 1`), the last valid one, is a destination at genesis, and since Story 24.7a P6 there IS a committed proof that names
///   it (the corpus payment `city_28413`, genuine and accepted by the validator); 28,414 is not a destination, by name. An off-by-one that refused the last city, or
///   admitted one past it, fails here.
/// * **Negative control:** the corpus payment `city_28414` (the first id past the roster) is a GENUINE proof the validator accepts (its bound is the circuit's), and the
///   state refuses it as `CityNotOnRoster`.
#[test]
fn city_28413_is_a_destination_and_city_28414_is_refused_off_the_roster() {
    use tari_common::configuration::Network;
    use tari_core::{consensus::BaseNodeConsensusManager, proof_of_work::randomx_factory::RandomXFactory};
    const NET: Network = Network::LocalNet;
    let rules = BaseNodeConsensusManager::builder(NET).build().expect("localnet rules");
    let mut state = AgcChainState::open_with(NET, rules, Box::new(MemAtomicStore::new()), validator(), RandomXFactory::default()).expect("open");
    state.apply_genesis().expect("genesis");

    assert_eq!(ROSTER_SIZE, 28_414);
    assert_eq!(state.check_payment_city(ROSTER_SIZE - 1, 0), Ok(()), "the last valid city is a destination");
    assert_eq!(state.check_payment_city(0, 0), Ok(()), "the first one too");
    assert_eq!(state.check_payment_city(ROSTER_SIZE, 0), Err(RejectReason::CityNotOnRoster { city: ROSTER_SIZE }), "one past it is not");

    let last = tx_of(&corpus("city_28413").wire);
    assert_eq!(u32::from(last.city), ROSTER_SIZE - 1);
    assert_eq!(validate(&mut validator(), &last), Ok(()), "a genuine proof that names the last city is accepted");
    assert_eq!(state.check_payment_city(u32::from(last.city), 0), Ok(()), "and the state admits it");

    let past = tx_of(&corpus("city_28414").wire);
    assert_eq!(u32::from(past.city), 28_414);
    assert_eq!(validate(&mut validator(), &past), Ok(()), "a genuine proof: the validator's bound is the circuit's");
    assert_eq!(
        state.check_payment_city(u32::from(past.city), 0),
        Err(RejectReason::CityNotOnRoster { city: 28_414 }),
        "the first id past D-808's roster is refused by the state, by name"
    );
}

/// Positive control for the window: a root exactly `ROOT_WINDOW_LEN - 1` heights behind the tip (the oldest still in the 100-block window) is accepted; the same
/// proof with its root one height older is refused, by name.
#[test]
fn a_root_exactly_at_the_window_boundary_is_accepted_and_one_past_it_is_not() {
    let tx = honest_tx();
    let height = height_of(&tx);
    let tip = height - 1;
    let mut v = validator();

    let at_edge = window(tip, tx.root, tip - (ROOT_WINDOW_LEN - 1));
    assert_eq!(v.validate(&tx, height, &at_edge, &NullifierSet::in_memory()), Ok(()), "the oldest root in the window is accepted");

    let past_edge = window(tip, tx.root, tip - ROOT_WINDOW_LEN);
    assert_eq!(
        v.validate(&tx, height, &past_edge, &NullifierSet::in_memory()),
        Err(RejectReason::RootNotInWindow),
        "one height older is out"
    );
}

/// A proof valid for a **different circuit key** (the toy key of the verifier's oracle corpus, a proof the toy key accepts): the genesis key refuses it. The
/// control is that the toy key does accept it, so the refusal is the key's and not a malformed proof's.
#[test]
fn a_proof_from_a_different_circuit_version_is_rejected_by_the_genesis_vk() {
    let l = ORACLE_CORPUS.lines().find(|l| l.starts_with("case toy_proof_on_toy_key ")).expect("the oracle corpus holds a proof made under the toy key");
    let f: Vec<&str> = l.split(' ').collect();
    assert_eq!(f[4], "toy");
    let proof = unhex(f[5]);
    let inputs: Vec<Field> = f[6].split(',').map(|w| Field::try_from(unhex(w)).unwrap()).collect();
    let toy = VerifyingKey::from_bytes(include_bytes!("../../../../plonk-verifier/corpus/vk_toy.bin")).expect("the toy key parses");
    assert!(agc_plonk_verifier::verify(&toy, &proof, &inputs).is_ok(), "control: the proof is genuinely valid under its own key");
    assert_ne!(toy.fingerprint(), genesis_vk().fingerprint(), "a different circuit has a different verification key");
    assert!(agc_plonk_verifier::verify(&genesis_vk(), &proof, &inputs).is_err(), "the genesis vk must not accept it");
}

// ---- the proof-of-work row (Story 12.7) -------------------------------------------------------------------------------

/// A merge mined proof of work is only a proof for the header it was made for. The same coinbase-only block is offered twice on the real
/// block path with the real payment validator: with a proof made for its own header (the control: accepted), and with a proof made for
/// another header (refused, by name, as the Monero tag not binding this header). The chain does not move on the refusal.
#[test]
fn a_proof_of_work_made_for_another_header_is_rejected_by_name() {
    use tari_common::configuration::Network;
    use tari_common_types::types::FixedHash;
    use tari_core::{
        consensus::BaseNodeConsensusManager,
        proof_of_work::monero_rx::MergeMineError,
        proof_of_work::randomx_factory::RandomXFactory,
        test_helpers::merge_mining::{monero_pow_for, seed_for_height},
        validation::ValidationError,
    };
    use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, ProofOfWork};
    use tari_utilities::epoch_time::EpochTime;

    const NET: Network = Network::LocalNet;
    let rules = BaseNodeConsensusManager::builder(NET).build().expect("localnet rules");
    let mut state = AgcChainState::open_with(NET, rules.clone(), Box::new(MemAtomicStore::new()), validator(), RandomXFactory::default())
        .expect("open");
    state.apply_genesis().expect("genesis");

    let mut pk = [0u8; 32];
    pk[31] = 10;
    let mut tag = [0u8; 32];
    tag[0] = 10;
    let coinbase = CoinbaseOutput::new(pk, tag).expect("canonical coinbase");
    let body = AgcBlockBody {
        coinbase: Some(coinbase),
        payments: Vec::new(),
        awards: Vec::new(),
        stage_actions: Vec::new(),
        cancels: Vec::new(),
        foundation_payments: Vec::new(),
        term_items: Vec::new(),
        two_input_payments: Vec::new(),
        #[cfg(feature = "test-list7")]
        test_seventh: Vec::new(),
    };
    let preview = state.preview_body(&body, 0).expect("a coinbase-only template");
    let tip = state.tip().unwrap().expect("a tip");
    let parent = state.record(tip.height).unwrap().expect("the tip's record");
    let header = AgcBlockHeader {
        version: 0,
        height: tip.height + 1,
        prev_hash: tip.hash,
        timestamp: EpochTime::from(parent.timestamp + 10),
        note_root: preview.note_root,
        body_root: preview.body_root,
        pow: ProofOfWork::new(PowAlgorithm::RandomXM),
        nonce: 0,
    };
    let offered = |made_for: FixedHash| {
        let mut h = header.clone();
        h.pow = monero_pow_for(&rules, h.height, made_for, &seed_for_height(1), None);
        AgcBlock::new(h, body.clone())
    };

    let attack = offered(FixedHash::from([7u8; 32]));
    let tip_before = state.tip().unwrap();
    match state.apply_block(&attack) {
        Err(AgcStateError::Header(ValidationError::MergeMineError(MergeMineError::ValidationError(reason)))) => {
            assert!(reason.contains("the proof reconstructs root"), "the reason must name the tag not binding the header: {reason}");
        },
        other => panic!("a proof of work made for another header must be refused by name, got {other:?}"),
    }
    assert_eq!(state.tip().unwrap(), tip_before, "a refused block does not move the tip");

    // The control: the same header and body with a proof made for THIS header.
    let honest = offered(header.merge_mining_hash_for_network(NET));
    state.apply_block(&honest).expect("the honest block is accepted: the attack was refused for its proof, not its body");
    assert_eq!(state.tip().unwrap().unwrap().height, 1);
}

// ---- the manifest ---------------------------------------------------------------------------------------------

/// Silent deletion is visible: every test in `SUITE` is in this file, and every test in this file is in `SUITE`.
#[test]
fn the_suite_has_every_attack_it_promises() {
    let src = include_str!("known_attacks.rs");
    let mut declared = Vec::new();
    let mut lines = src.lines();
    while let Some(l) = lines.next() {
        assert!(!l.trim().starts_with("#[ignore"), "an #[ignore]d attack test never runs: {l}");
        if l.trim() == "#[test]" {
            let f = lines.next().expect("a fn after #[test]").trim();
            let name = f.strip_prefix("fn ").and_then(|r| r.split('(').next()).expect("a test fn");
            declared.push(name.to_string());
        }
    }
    let mut want: Vec<String> = SUITE.iter().map(|s| s.to_string()).collect();
    want.sort();
    declared.sort();
    assert_eq!(declared, want, "SUITE and the #[test] functions must match exactly; removing an attack test is an Ask First (Story 2.9)");
}
