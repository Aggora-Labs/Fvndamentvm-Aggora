//! D-208 (replacing Story 1.23's sunset, D-104/D-207): Mechanism 1 has no end. The genesis zone schedule is every term's default,
//! the decision term is 300 epochs, and a Foundation decision (not modelled yet) can replace a term's schedule at a boundary.
//! ⛔ A failure means the code is wrong, not the test.

use phase1_math::*;

const ROSTER: &str = include_str!("../../../Resources/city-zone-roster.csv");

/// The pre-D-104 formula, kept here so the equivalence below cannot drift with the code.
fn genesis_schedule(zone: usize, epoch_now: u32, admission: u32) -> u128 {
    ANNUAL_DEPOSIT[zone] * epoch_now.saturating_sub(admission) as u128 / 12
}

#[test]
fn the_term_constant_is_300_as_defined_in_mechanisms_md() {
    assert_eq!(DECISION_TERM_EPOCHS, 300, "docs/mechanisms.md §2 defines it; changing it is a fork (D-208)");
    assert_eq!(DECISION_TERM_EPOCHS, 25 * 12, "25 years of 12 epochs");
}

/// The ceiling is the genesis schedule's yearly total over the genesis roster (`mechanisms.md` §2), so the default can never exceed it.
#[test]
fn the_ceiling_equals_the_genesis_schedule_over_the_roster() {
    let mut total: u128 = 0;
    for line in ROSTER.lines().skip(1) {
        // Story 1.24: each city's own frozen `agc_per_year` (the last field), not its zone's ladder amount.
        total += line.rsplit(',').next().unwrap().trim().parse::<u128>().unwrap() * COIN;
    }
    assert_eq!(total, CITY_ACCRUAL_CEILING);
    assert_eq!(CITY_ACCRUAL_CEILING, 236_732_605 * COIN);
}

#[test]
fn terms_and_boundaries_are_multiples_of_the_term() {
    assert_eq!(term_of(0), 0);
    assert_eq!(term_of(299), 0);
    assert_eq!(term_of(300), 1);
    assert_eq!(term_of(599), 1);
    assert_eq!(term_of(600), 2);
    for e in [0u32, 300, 600, 900, 30_000] {
        assert!(is_term_boundary(e), "epoch {e}");
    }
    for e in [1u32, 299, 301, 599, 601] {
        assert!(!is_term_boundary(e), "epoch {e}");
    }
}

/// With no decision the genesis schedule applies in every term, with no break at a boundary and no end.
#[test]
fn the_genesis_schedule_is_the_default_and_never_stops() {
    for zone in 0..5 {
        for e in (0..=2_000u32).step_by(7).chain([299, 300, 301, 599, 600, 601, 899, 900, 901, 30_000, 1_000_000]) {
            for adm in [0u32, 1, 7, 149, 299, 300, 301, 600] {
                assert_eq!(deposit_in(ANNUAL_DEPOSIT[zone], e, adm).unwrap(), genesis_schedule(zone, e, adm), "zone {zone} e {e} adm {adm}");
            }
        }
    }
}

#[test]
fn accrual_keeps_rising_past_every_boundary() {
    for zone in 0..5 {
        for t in 1..=4u32 {
            let b = t * DECISION_TERM_EPOCHS;
            assert_eq!(deposit_in(ANNUAL_DEPOSIT[zone], b, 0).unwrap(), (25 * t) as u128 * ANNUAL_DEPOSIT[zone], "a whole number of terms");
            assert!(deposit_in(ANNUAL_DEPOSIT[zone], b + 1, 0).unwrap() > deposit_in(ANNUAL_DEPOSIT[zone], b, 0).unwrap(), "zone {zone} term {t}: still rising");
        }
    }
}

#[test]
fn a_city_admitted_later_accrues_from_its_admission_epoch() {
    for zone in 0..5 {
        assert_eq!(deposit_in(ANNUAL_DEPOSIT[zone], 299, 300).unwrap(), 0, "admitted after now: zero, never a wrap");
        assert_eq!(deposit_in(ANNUAL_DEPOSIT[zone], 300, 300).unwrap(), 0);
        assert_eq!(deposit_in(ANNUAL_DEPOSIT[zone], 301, 300).unwrap(), ANNUAL_DEPOSIT[zone] / 12);
        assert_eq!(deposit_in(ANNUAL_DEPOSIT[zone], u32::MAX, u32::MAX).unwrap(), 0);
    }
}

/// A treasury is audited across a boundary with nothing special happening there: claim, release and mint on both sides of epoch 300.
#[test]
fn a_treasury_claims_and_mints_across_a_term_boundary_without_a_violation() {
    for zone in 0..5 {
        let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
        for e in [298u32, 299, 300, 301, 302, 600, 601] {
            t.open_epoch(e).unwrap();
            let amount = t.epoch_cap.min(t.available(e));
            assert!(amount > 0, "zone {zone} epoch {e}: income continues, so there is always something to claim");
            let mut a = Award::new(amount, e + 6);
            t.claim(&mut a, e).unwrap();
            t.release_tranche_minting(&mut a, 10_000, e).unwrap();
            assert_eq!(t.entitlement_violation(e), None, "zone {zone} epoch {e}");
        }
        assert!(t.minted <= deposit_in(ANNUAL_DEPOSIT[zone], 601, 0).unwrap(), "the mint never exceeds the entitlement accrued");
    }
}

/// D-209: the cap is a tenth of `available` at every epoch, on both sides of a boundary, and nothing lifts it.
#[test]
fn the_cap_is_a_plain_ten_percent_at_every_epoch() {
    for zone in 0..5 {
        let t = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
        for e in [1u32, 299, 300, 301, 600, 10_000] {
            assert_eq!(t.cap_for(0, e), 0, "zone {zone} epoch {e}: nothing held, nothing to commit");
            assert_eq!(t.cap_for(1_000_000 * COIN, e), 100_000 * COIN);
        }
    }
}

#[test]
fn phase1_math_imports_no_network() {
    // Every source file under src/ (including src/bin/), walked rather than listed, so a new module cannot slip past.
    fn walk(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().is_some_and(|x| x == "rs") {
                out.push(path);
            }
        }
    }
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut files = vec![root.join("Cargo.toml")];
    walk(&root.join("src"), &mut files);
    assert!(files.len() >= 4, "the walk found too few files: {files:?}");
    for f in files {
        let src = std::fs::read_to_string(&f).unwrap();
        assert!(!src.contains("Network"), "NFR4: {} must not learn what a network is", f.display());
    }
}
