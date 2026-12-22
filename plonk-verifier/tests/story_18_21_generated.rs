//! Story 18.21, criterion 1 (DW-1065 closes on the recorded CPU-week tail): a GENERATED differential, gnark against Rust. `[CANDIDATE]`; nothing clears I-9.
//!
//! Every agreement on record before this story was on 8 fixed proofs per key plus bit flips, which almost never keep the encoding legal. This harness feeds
//! both verifiers the same (key, proof, public inputs), built by the classes of `story_18_21_support::CLASSES` (DATA: honest; mutations that KEEP the
//! encoding legal: a scalar replaced by another canonical scalar, a point by another curve point, a point by its negation, two slots swapped, a slot copied
//! from a second honest proof of the same and of a different statement, a public input replaced by another canonical value, the material of one shape under
//! the other shape's key; then illegal encodings), and asks gnark through the LIVE oracle (`agc-plonk-oracle serve`, one child per key). The rule is
//! `tests/differential.rs`'s: Rust looser NEVER; Rust stricter only for a named asymmetry of the README (`ASYMMETRIES`). An unlisted difference fails,
//! printing seed, class, shape, key, proof and inputs in hex (row C1-b).
//!
//! `AGC_DIFF_SECONDS` (default 600: the fixed-seed CI leg) and `AGC_DIFF_SEED` (default 18210001). The honest set is the committed corpora plus Story 18.20's
//! `$AGC_HONEST_DIR` corpus when it is present; the record says which. The record (`differential-<machine>-<date>.json`, written with `AGC_WRITE_RECORDS=1`)
//! holds the seed, the seconds, the executions and unavailability per class, the asymmetries reached, the slowest input (criterion 10 reads it), the machine
//! and the commit. The long leg (the server's night tier, `the maintainers' local CI runner (not published)`) runs the same test with a larger `AGC_DIFF_SECONDS`.

mod common;
mod story_18_21_support;
use common::*;
use story_18_21_support::*;

use agc_plonk_verifier::verify;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

const DEFAULT_SECONDS: u64 = 600;
const DEFAULT_SEED: u64 = 18_210_001;

fn env_u64(name: &str, default: u64) -> u64 {
    match std::env::var(name) {
        Ok(v) => v.trim().parse().unwrap_or_else(|_| panic!("{name}={v:?} is not a number")),
        Err(_) => default,
    }
}

#[test]
fn story_18_21_the_generated_differential_has_no_unlisted_difference() {
    let seconds = env_u64("AGC_DIFF_SECONDS", DEFAULT_SECONDS);
    let seed = env_u64("AGC_DIFF_SEED", DEFAULT_SEED);
    println!("story_18_21 generated differential: seed {seed}, {seconds} s (AGC_DIFF_SEED, AGC_DIFF_SECONDS)");
    let (one, two) = committed_keys();
    let mut honest = committed_honest();
    let committed = honest.len();
    let source = match generated_honest() {
        Ok((dir, more)) => {
            let n = more.len();
            honest.extend(more);
            format!("committed corpora ({committed}) + {} ({n})", dir.display())
        }
        Err(why) => {
            println!("NOTICE: Story 18.20's honest corpus is absent ({why}); the harness runs on the committed corpora ({committed} proofs) and the record says so");
            format!("committed corpora only ({committed}); Story 18.20's corpus absent")
        }
    };
    // the control: every honest proof is accepted by both before anything is mutated
    let mut o1 = Oracle::spawn(&key_path(Sh::One));
    let mut o2 = Oracle::spawn(&key_path(Sh::Two));
    for h in &honest {
        let (k, o) = if h.shape == Sh::One { (&one, &mut o1) } else { (&two, &mut o2) };
        verify(k, &h.proof, &h.inputs).unwrap_or_else(|e| panic!("control: Rust refuses the honest proof {}: {e}", h.name));
        assert!(o.accepts(&h.proof, &h.inputs), "control: gnark refuses the honest proof {}", h.name);
    }

    let mut rng = Rng(seed.max(1));
    let mut runs: BTreeMap<&str, u64> = BTreeMap::new();
    let mut unavailable: BTreeMap<&str, u64> = BTreeMap::new();
    let mut accepted_by_both: BTreeMap<&str, u64> = BTreeMap::new();
    let mut asym: BTreeMap<String, u64> = BTreeMap::new();
    let mut slowest: (Duration, String) = (Duration::ZERO, String::new());
    let start = Instant::now();
    let deadline = Duration::from_secs(seconds);
    let mut i = 0u64;
    while start.elapsed() < deadline || i < CLASSES.len() as u64 {
        // the first CLASSES.len() draws take each class once, in order, so every class runs even with a tiny AGC_DIFF_SECONDS; then at random
        let class = if (i as usize) < CLASSES.len() { i as usize } else { (rng.next() % CLASSES.len() as u64) as usize };
        i += 1;
        let Some(case) = generate(class, &honest, &mut rng) else {
            *unavailable.entry(CLASSES[class].0).or_default() += 1;
            continue;
        };
        let (key, oracle) = if case.key == Sh::One { (&one, &mut o1) } else { (&two, &mut o2) };
        let t = Instant::now();
        let rust = verify(key, &case.proof, &case.inputs);
        let dt = t.elapsed();
        let gnark = oracle.accepts(&case.proof, &case.inputs);
        match judge(&case, &rust, gnark) {
            Ok(Some(tag)) => *asym.entry(tag).or_default() += 1,
            Ok(None) => {
                if gnark {
                    *accepted_by_both.entry(case.class).or_default() += 1;
                }
            }
            Err(why) => panic!("UNLISTED DIFFERENCE (a finding: R6; commit the case with its DW id): {why}\n{}", describe(seed, i, &case)),
        }
        *runs.entry(case.class).or_default() += 1;
        if dt > slowest.0 {
            slowest = (dt, format!("{{\"micros\": {}, \"class\": {}, \"key\": {}, \"verdict\": {}, \"proof\": {}, \"inputs\": {}}}",
                dt.as_micros(), js(case.class), js(case.key.name()), js(&format!("{rust:?}")), js(&hex_encode(&case.proof)), js(&words_hex(&case.inputs))));
        }
    }
    let elapsed = start.elapsed().as_secs_f64();
    let total: u64 = runs.values().sum();
    println!("{total} cases in {elapsed:.0} s; per class {runs:?}; unavailable {unavailable:?}; accepted by both {accepted_by_both:?}; asymmetries {asym:?}");
    // R2: every class that the honest set can build ran at least once, and the honest class was accepted by both every time
    for (name, _) in CLASSES {
        if name == "slot_from_same_statement" && !runs.contains_key(name) {
            continue; // needs two honest proofs of one statement: counted in `unavailable`, named in the record
        }
        assert!(runs.get(name).copied().unwrap_or(0) > 0, "class {name} never ran (seed {seed}, {seconds} s)");
    }
    assert_eq!(accepted_by_both.get("honest"), runs.get("honest"), "an honest case was not accepted by both");
    assert_eq!((o1.asked + o2.asked) as usize, total as usize + honest.len(), "every case was put to gnark");
    let fmt_map = |m: &BTreeMap<&str, u64>| m.iter().map(|(k, v)| format!("{}: {v}", js(k))).collect::<Vec<_>>().join(", ");
    let body = format!(
        "{{\n  \"story\": \"18.21\",\n  \"test\": \"story_18_21_the_generated_differential_has_no_unlisted_difference\",\n  \"machine\": {},\n  \"commit\": {},\n  \"date\": {},\n  \"seed\": {seed},\n  \"seconds_asked\": {seconds},\n  \"seconds_run\": {elapsed:.1},\n  \"honest_source\": {},\n  \"honest_proofs\": {},\n  \"cases\": {total},\n  \"per_class\": {{{}}},\n  \"unavailable\": {{{}}},\n  \"accepted_by_both\": {{{}}},\n  \"asymmetries_reached\": {{{}}},\n  \"unlisted_differences\": 0,\n  \"slowest\": {}\n}}\n",
        js(&machine()),
        js(&commit()),
        js(&today()),
        js(&source),
        honest.len(),
        fmt_map(&runs),
        fmt_map(&unavailable),
        fmt_map(&accepted_by_both),
        asym.iter().map(|(k, v)| format!("{}: {v}", js(k))).collect::<Vec<_>>().join(", "),
        if slowest.1.is_empty() { "null".to_string() } else { slowest.1.clone() },
    );
    write_record(&format!("differential-{}-{}.json", machine(), today()), &body);
}

/// The generator itself, without the oracle: each class builds what it says (a legal class parses, an illegal class's illegal forms are refused by the codec,
/// the tagged cases carry the tag the judge expects). Cheap; it keeps the data honest when the long leg is not run.
#[test]
fn story_18_21_the_generated_differential_classes_build_what_they_say() {
    use agc_plonk_verifier::Proof;
    let honest = committed_honest();
    let mut rng = Rng(7);
    for (c, (name, legal)) in CLASSES.iter().enumerate() {
        let mut built = 0;
        for _ in 0..200 {
            let Some(case) = generate(c, &honest, &mut rng) else { continue };
            built += 1;
            assert_eq!(case.class, *name);
            if *legal {
                Proof::from_bytes(&case.proof).unwrap_or_else(|e| panic!("{name}: a legal class built an illegal encoding: {e} ({})", case.what));
            }
            if let Some(t) = &case.tag {
                assert!(t == "gnark_native_520" || (t.starts_with("input_") && t.ends_with("_plus_r")), "{name}: tag {t}");
            }
        }
        if *name == "slot_from_same_statement" {
            continue; // the committed corpora hold no two proofs of one statement
        }
        assert!(built > 0, "{name}: built nothing");
    }
    // the judge: Rust looser is never allowed; stricter only with a named asymmetry
    let h = &honest[0];
    let case = GenCase { class: "honest", key: h.shape, proof: h.proof.clone(), inputs: h.inputs.clone(), tag: None, what: String::new() };
    assert!(judge(&case, &Ok(()), false).is_err(), "Rust looser must fail");
    assert!(judge(&case, &Err(agc_plonk_verifier::Error::OpeningCheck), true).is_err(), "Rust stricter without a tag must fail");
    assert_eq!(judge(&case, &Err(agc_plonk_verifier::Error::DegenerateChallenge), true), Ok(Some("DegenerateChallenge".into())));
    let tagged = GenCase { tag: Some("gnark_native_520".into()), proof: native_520(&h.proof), ..case.clone() };
    assert_eq!(judge(&tagged, &Err(agc_plonk_verifier::Error::ProofLength { got: 520 }), true), Ok(Some("gnark_native_520".into())));
}
