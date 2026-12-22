//! Story 18.21, criterion 2 (closes DW-1066 with its record): a forgery per claimed element, under a KNOWN trapdoor. `[CANDIDATE]`; nothing clears I-9.
//!
//! The setup is a TEST setup (`story_18_21_support::test_setup`: a key over a domain of 32 whose tau and every commitment's logarithm the forger chose; never
//! Ignition's, never written where a node reads keys). A trapdoor holder can satisfy every pairing equation, so what can still refuse an element is the
//! algebraic relation (checked first) and, once the relation is repaired, the opening. For EACH of the nine commitments and seven claimed scalars of the 512 B
//! proof the forger builds the element inconsistent with the rest in two forms (README, "Story 18.21: a forgery per claimed element"):
//!
//! - the R-form: the openings recomputed with tau so the pairing equation holds (shown in the exponent: the control), the relation NOT repaired:
//!   `AlgebraicRelation`;
//! - the O-form: the relation repaired by re-solving `claimed[0]` (the control: it holds), the openings left alone: `OpeningCheck`.
//!
//! `claimed[0]` has the R-form only (it is the repair variable); the two KZG quotients have the O-form only (the relation does not read them, and with lambda
//! hashed over both quotients no changed quotient satisfies the equation: the row says so).

mod common;
mod story_18_21_support;
use common::*;
use story_18_21_support::*;

use agc_plonk_verifier::{verify, verify_parsed, Error, POINT_SLOTS, SCALAR_SLOTS};

/// The positive control: the forger's proof with nothing made inconsistent is ACCEPTED, so the refusals below are about the one element, not the harness.
#[test]
fn story_18_21_the_forger_builds_proofs_the_verifier_accepts() {
    for seed in FORGERY_SEEDS {
        let (s, p) = forged_valid(seed);
        assert!(pairing_holds(&s, &p) && relation_holds(&s, &p), "seed {seed}: the forger's controls");
        verify_parsed(&s.vk, &p, &s.inputs).unwrap_or_else(|e| panic!("seed {seed}: the positive control is refused: {e}"));
        verify(&s.vk, &p.to_bytes(), &s.inputs).unwrap_or_else(|e| panic!("seed {seed}: the positive control's bytes are refused: {e}"));
    }
}

#[test]
fn story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor() {
    let rows = rows();
    let mut table = String::from("element\tform\tseed\tpairing_holds\trelation_holds\trefusal\n");
    let mut n = 0;
    for row in &rows {
        for seed in FORGERY_SEEDS {
            let (s, p, pairing, relation) = forge_row(seed, row);
            let id = format!("{} {:?}-form seed {seed}", row.element, row.form);
            match row.form {
                // the controls: the R-form satisfies every equation a trapdoor holder can satisfy and breaks only the relation; the O-form the reverse
                Form::R => assert!(pairing && !relation, "{id}: the R-form must satisfy the pairing equation and break the relation (pairing {pairing}, relation {relation})"),
                Form::O => assert!(!pairing && relation, "{id}: the O-form must hold the relation and break the opening (pairing {pairing}, relation {relation})"),
            }
            let got = verify_parsed(&s.vk, &p, &s.inputs);
            assert_eq!(got, Err(row.expect), "{id}: refused by the wrong check, or accepted");
            // and through the bytes, as a node sees it
            assert_eq!(verify(&s.vk, &p.to_bytes(), &s.inputs), Err(row.expect), "{id}: through the 512 bytes");
            table.push_str(&format!("{}\t{:?}\t{seed}\t{pairing}\t{relation}\t{}\n", row.element, row.form, error_name(&row.expect)));
            n += 1;
        }
    }
    // R2: the count is fixed by the table: 9 points (7 with both forms, 2 with the O-form only) and 7 scalars (6 with both, claimed[0] R only) = 29 rows
    assert_eq!(rows.len(), 29, "the forgery table has 29 rows");
    assert_eq!(n, 29 * FORGERY_SEEDS.len());
    println!("{n} forgeries ({} rows x {} seeds), every one refused by its named check", rows.len(), FORGERY_SEEDS.len());
    write_record(&format!("forgeries-{}-{}.tsv", machine(), today()), &format!("# story_18_21_forgeries at {} on {}\n{table}", commit(), machine()));
}

/// C2-c: the README table and the codec's slot lists name the same elements, every row's refusal is the one the forger expects, and every element has the
/// forms the rule gives it. A slot without a row, or a row without a slot, fails the build.
#[test]
fn story_18_21_the_forgery_table_covers_every_slot_of_the_codec() {
    let text = readme();
    let table = readme_table(&text, "## Story 18.21: a forgery per claimed element");
    let mut seen: Vec<(String, String, String)> = vec![];
    for cells in &table {
        assert!(cells.len() >= 5, "README forgery row {cells:?}: want element | form | what was forged | refusal | test");
        seen.push((unbacktick(&cells[0]), unbacktick(&cells[1]), unbacktick(&cells[3])));
        assert!(
            cells[4].contains("story_18_21_a_forged_element_is_refused_by_name_under_a_known_trapdoor"),
            "README forgery row {cells:?}: the test column names the test"
        );
    }
    let slots: Vec<&str> = POINT_SLOTS.iter().chain(SCALAR_SLOTS.iter()).copied().collect();
    for (e, _, _) in &seen {
        assert!(slots.contains(&e.as_str()), "README forgery row for {e:?}, which is no slot of the codec");
    }
    for s in &slots {
        assert!(seen.iter().any(|(e, _, _)| e == s), "the codec's slot {s:?} has no forgery row in the README");
    }
    let want: Vec<(String, String, String)> =
        rows().iter().map(|r| (r.element.to_string(), format!("{:?}", r.form), error_name(&r.expect))).collect();
    let mut a = seen.clone();
    let mut b = want.clone();
    a.sort();
    b.sort();
    assert_eq!(a, b, "the README's (element, form, refusal) rows are not the forger's");
    // the two quotients have no R-form and claimed[0] no O-form, and the README says why on their rows
    for (e, why) in [("BatchedOpening.H", "no R-form"), ("ShiftedOpening.H", "no R-form"), (SCALAR_SLOTS[0], "no O-form")] {
        assert!(
            table.iter().any(|c| unbacktick(&c[0]) == e && c[2].contains(why)),
            "README: the row of {e} says {why:?} and why"
        );
    }
}

/// The test key is a TEST key: its fingerprint is neither pinned key's, the committed keys are what the node pins, and nothing it makes is committed.
/// (The node's validator refuses any other key at start: `node/base_layer/core/src/validation/payment/tests.rs`, the pinned-key test cited by the spec.)
#[test]
fn story_18_21_the_test_key_is_not_the_pinned_key() {
    // the pins, read from toolchain/pins.env (the file the node's build pins against), not typed here
    let pins = std::fs::read_to_string(repo_root().join("toolchain/pins.env")).expect("toolchain/pins.env");
    let pin = |k: &str| -> String {
        pins.lines()
            .find_map(|l| l.strip_prefix(&format!("{k}=")))
            .map(|v| v.trim().to_string())
            .unwrap_or_else(|| panic!("toolchain/pins.env has no {k}"))
    };
    let two_pin = pin("PLONK2_VK_SHA256");
    assert_eq!(pin("PLONK_VK_SHA256"), PINNED_PAYMENT_VK_SHA256, "toolchain/pins.env PLONK_VK_SHA256 is the common module's one-input pin");
    let two_pin = two_pin.as_str();
    let (one, two) = committed_keys();
    assert_eq!(hex_encode(&one.fingerprint()), PINNED_PAYMENT_VK_SHA256, "the committed one-input key is the pinned key (the control)");
    assert_eq!(hex_encode(&two.fingerprint()), two_pin, "the committed two-input key is the pinned key (the control)");
    for seed in FORGERY_SEEDS {
        let s = test_setup(seed);
        let fp = hex_encode(&s.vk.fingerprint());
        assert_ne!(fp, PINNED_PAYMENT_VK_SHA256, "seed {seed}: the test key IS the pinned one-input key");
        assert_ne!(fp, two_pin, "seed {seed}: the test key IS the pinned two-input key");
        assert_eq!(s.vk.size(), 32, "the test key's domain");
        // a proof under the test key verifies nothing real: the forger's accepted proof is refused under the pinned key
        let (s, p) = forged_valid(seed);
        assert_eq!(verify(&one, &p.to_bytes(), &s.inputs), Err(Error::AlgebraicRelation), "seed {seed}: a test-key proof under the pinned key");
    }
    // no key file of the test setup is in a directory a node reads
    for dir in ["circuits/plonk/vk", "circuits/plonk/keys"] {
        let d = repo_root().join(dir);
        if let Ok(rd) = std::fs::read_dir(&d) {
            for e in rd.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                assert!(!name.contains("story_18_21"), "{dir}/{name}: a test key in a key directory");
                if let Ok(b) = std::fs::read(e.path()) {
                    for seed in FORGERY_SEEDS {
                        assert_ne!(b, test_setup(seed).vkb, "{dir}/{name} is the test key of seed {seed}");
                    }
                }
            }
        }
    }
}
