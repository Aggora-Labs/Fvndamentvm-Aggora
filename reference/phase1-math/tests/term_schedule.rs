//! Story 10.1 (D-208, D-211): term-aware entitlement, the decision's pure checks, the removal predicates, and `last_outflow_epoch`.
//! `tests/terms.rs` stays as it was. ⛔ A failure means the spec is wrong, not the test.

use phase1_math::*;
use std::collections::BTreeMap;

const ROSTER: &str = include_str!("../../../Resources/city-zone-roster.csv");
const MECHANISMS: &str = include_str!("../../../docs/mechanisms.md");

/// The genesis roster as the decision sees it: city id = its row index, value = its own genesis rate in base units a year (the last
/// column, `agc_per_year` whole AGC, × COIN; Story 1.24, D-809 item 7: it was the zone index).
fn roster() -> BTreeMap<u32, u128> {
    ROSTER
        .lines()
        .skip(1)
        .enumerate()
        .map(|(i, line)| (i as u32, line.rsplit(',').next().unwrap().trim().parse::<u128>().unwrap() * COIN))
        .collect()
}

fn sched(entries: &[(u32, u128)]) -> TermSchedule {
    TermSchedule::new(entries.to_vec()).unwrap()
}

/// The definition, written out term by term with ONE floor at the end, independent of the implementation's shortcut.
fn spec_entitlement(zone: usize, entries: &[(u32, u128)], now: u32, adm: u32) -> u128 {
    let mut numerator: u128 = 0;
    for e in adm..now {
        let term = e / DECISION_TERM_EPOCHS;
        let rate = entries.iter().find(|(t, _)| *t == term).map_or(ANNUAL_DEPOSIT[zone], |(_, a)| *a);
        numerator += rate;
    }
    numerator / 12
}

// ---------------------------------------------------------------- constants pinned to mechanisms.md §2

/// The first `**bold**` run in the value cell of §2's row for `symbol`, digits only (the table writes 65 536 with a space).
fn defined_value(symbol: &str) -> u128 {
    let row = MECHANISMS
        .lines()
        .find(|l| l.starts_with(&format!("| `{symbol}` |")))
        .unwrap_or_else(|| panic!("mechanisms.md §2 has no row for {symbol}"));
    let cell = row.split('|').nth(2).unwrap();
    let bold = cell.split("**").nth(1).unwrap_or_else(|| panic!("{symbol}: no bold value"));
    let digits: String = bold.chars().filter(|c| c.is_ascii_digit()).collect();
    digits.parse().unwrap_or_else(|_| panic!("{symbol}: {bold:?} is not a number"))
}

#[test]
fn the_new_constants_are_pinned_to_mechanisms_md_section_2() {
    assert_eq!(DECISION_NOTICE_EPOCHS as u128, defined_value("DECISION_NOTICE_EPOCHS"));
    assert_eq!(REMOVAL_WINDOW_EPOCHS as u128, defined_value("REMOVAL_WINDOW_EPOCHS"));
    assert_eq!(REMOVAL_REASON_MAX_BYTES as u128, defined_value("REMOVAL_REASON_MAX_BYTES"));
    assert_eq!(CITY_ID_BOUND as u128, defined_value("CITY_ID_BOUND"));
    // The numbers themselves, so a doc edit and a code edit cannot move together unnoticed.
    assert_eq!((DECISION_NOTICE_EPOCHS, REMOVAL_WINDOW_EPOCHS, REMOVAL_REASON_MAX_BYTES, CITY_ID_BOUND), (12, 24, 256, 65_536));
    assert_eq!(defined_value("DECISION_TERM_EPOCHS"), DECISION_TERM_EPOCHS as u128, "the helper reads the existing rows too");
}

/// Story 10.2 (D-215): the term decision's carriage constants are pinned to the §2 rows that define them.
#[test]
fn the_term_carriage_constants_are_pinned_to_mechanisms_md_section_2() {
    assert_eq!(TERM_CHUNKS_PER_BLOCK as u128, defined_value("TERM_CHUNKS_PER_BLOCK"));
    assert_eq!(TERM_CHUNK_MAX_BYTES as u128, defined_value("TERM_CHUNK_MAX_BYTES"));
    assert_eq!(TERM_SEAL_MAX_REVISIONS as u128, defined_value("TERM_SEAL_MAX_REVISIONS"));
    assert_eq!(TERM_MAX_CHUNKS as u128, defined_value("TERM_MAX_CHUNKS"));
    assert_eq!(TERM_SEAL_MAX_BYTES as u128, defined_value("TERM_SEAL_MAX_BYTES"));
    assert_eq!((TERM_CHUNKS_PER_BLOCK, TERM_CHUNK_MAX_BYTES, TERM_SEAL_MAX_REVISIONS, TERM_MAX_CHUNKS, TERM_SEAL_MAX_BYTES), (2, 4096, 8, 256, 24_576));
    // 256 chunks of rate entries (13 B each, a 12 B header and a path of up to 8 hashes) hold every city id below the bound.
    // The figure is stated once, in the §2 row of TERM_MAX_CHUNKS; this computes it and requires the row to say it.
    let per_chunk = (TERM_CHUNK_MAX_BYTES - 12 - 32 * 8) / 13;
    assert_eq!(per_chunk, 294);
    let capacity = per_chunk * TERM_MAX_CHUNKS as usize;
    assert!(capacity >= CITY_ID_BOUND as usize, "{per_chunk} entries a chunk");
    let row = MECHANISMS.lines().find(|l| l.starts_with("| `TERM_MAX_CHUNKS` |")).expect("the row");
    assert!(row.contains(&format!("{per_chunk} rate entries")) && row.contains("75 264"), "the row states the capacity: {row}");
    assert_eq!(capacity, 75_264);
}

#[test]
fn the_notice_and_window_fit_inside_a_term_and_a_city_id_fits_a_u16() {
    assert!(REMOVAL_WINDOW_EPOCHS > DECISION_NOTICE_EPOCHS, "the window must have room before the cutoff");
    assert!(REMOVAL_WINDOW_EPOCHS < DECISION_TERM_EPOCHS);
    assert_eq!(CITY_ID_BOUND, u16::MAX as u32 + 1);
    assert!(CITY_ID_BOUND as usize > roster().len(), "headroom beyond the genesis roster");
}

// ---------------------------------------------------------------- entitlement

/// With no decision, `entitlement` IS `deposit_in`, for every zone, epoch and admission (the grid of `tests/terms.rs`).
#[test]
fn the_empty_schedule_equals_deposit_in_everywhere() {
    let empty = TermSchedule::empty();
    assert!(empty.is_empty());
    assert_eq!(TermSchedule::default(), empty);
    for zone in 0..5 {
        for e in (0..=2_000u32).step_by(7).chain([299, 300, 301, 599, 600, 601, 899, 900, 901, 30_000, 1_000_000, u32::MAX]) {
            for adm in [0u32, 1, 7, 149, 299, 300, 301, 600, u32::MAX] {
                assert_eq!(entitlement(ANNUAL_DEPOSIT[zone], &empty, e, adm).unwrap(), deposit_in(ANNUAL_DEPOSIT[zone], e, adm).unwrap(), "zone {zone} e {e} adm {adm}");
            }
        }
    }
}

/// A schedule whose entries all restate the genesis rate changes nothing either.
#[test]
fn an_entry_that_restates_the_genesis_rate_changes_nothing() {
    for zone in 0..5 {
        let s = sched(&[(1, ANNUAL_DEPOSIT[zone]), (3, ANNUAL_DEPOSIT[zone])]);
        for e in (0..=1_500u32).step_by(11) {
            for adm in [0u32, 5, 301] {
                assert_eq!(entitlement(ANNUAL_DEPOSIT[zone], &s, e, adm).unwrap(), deposit_in(ANNUAL_DEPOSIT[zone], e, adm).unwrap());
            }
        }
    }
}

/// ⛔ D-14 across terms: ONE floor of the summed numerators. A Z2 city admitted at 5 and judged at 700 spans terms 0, 1 and 2, with
/// partial overlaps (295, 300 and 100 epochs); two of the three numerators leave a remainder mod 12, and the remainders add up to a
/// whole base unit that a sum of per-term floors throws away.
#[test]
fn round_once_across_three_terms_is_one_floor_not_a_sum_of_floors() {
    let zone = 1; // Z2, 40,000 AGC a year; 4e13 is not a multiple of 12
    assert_ne!(ANNUAL_DEPOSIT[zone] % 12, 0);
    let (adm, now) = (5u32, 700u32);
    let (a1, a2) = (ANNUAL_DEPOSIT[zone] + 5, ANNUAL_DEPOSIT[zone] + 7);
    let s = sched(&[(1, a1), (2, a2)]);

    let numerators = [295 * ANNUAL_DEPOSIT[zone], 300 * a1, 100 * a2];
    let one_floor = numerators.iter().sum::<u128>() / 12;
    let sum_of_floors: u128 = numerators.iter().map(|n| n / 12).sum();

    assert_eq!(entitlement(ANNUAL_DEPOSIT[zone], &s, now, adm).unwrap(), one_floor);
    assert_eq!(entitlement(ANNUAL_DEPOSIT[zone], &s, now, adm).unwrap(), spec_entitlement(zone, s.entries(), now, adm));
    assert_ne!(one_floor, sum_of_floors, "the vector must separate the two roundings");
    assert_eq!(one_floor - sum_of_floors, 1, "the remainders (4 + 0 + 8) sum to exactly 12: one base unit kept");
}

#[test]
fn entitlement_matches_the_definition_over_a_grid_of_schedules() {
    let schedules: Vec<Vec<(u32, u128)>> = vec![
        vec![(1, 0)],
        vec![(1, 1)],
        vec![(2, 123_456_789_013)],
        vec![(1, 10 * COIN), (2, 777), (4, 999_999_999_999_999)],
        vec![(1, 3), (2, 5), (3, 7), (5, 11)],
    ];
    for zone in 0..5 {
        for entries in &schedules {
            let s = sched(entries);
            for adm in [0u32, 1, 299, 300, 301, 450, 1_199] {
                for now in [0u32, 1, 100, 299, 300, 301, 599, 600, 601, 899, 900, 1_199, 1_200, 1_201, 1_500, 2_000] {
                    assert_eq!(
                        entitlement(ANNUAL_DEPOSIT[zone], &s, now, adm).unwrap(),
                        spec_entitlement(zone, entries, now, adm),
                        "zone {zone} {entries:?} adm {adm} now {now}"
                    );
                }
            }
        }
    }
}

/// (I3) Adding a decision for term `t` changes nothing at any epoch up to and including its boundary `t × T`, and does at the first
/// epoch after it (when its rate differs).
#[test]
fn a_decision_never_changes_entitlement_before_its_boundary() {
    for zone in 0..5 {
        let base = sched(&[(1, 5 * COIN)]);
        for t in [2u32, 3, 7] {
            let extra = sched(&[(1, 5 * COIN), (t, ANNUAL_DEPOSIT[zone] * 3 + 1)]);
            let boundary = t * DECISION_TERM_EPOCHS;
            for adm in [0u32, 13, 301] {
                for now in (0..=boundary).step_by(17).chain([boundary - 1, boundary]) {
                    assert_eq!(
                        entitlement(ANNUAL_DEPOSIT[zone], &extra, now, adm).unwrap(),
                        entitlement(ANNUAL_DEPOSIT[zone], &base, now, adm).unwrap(),
                        "zone {zone} term {t} adm {adm} now {now}"
                    );
                }
                assert!(entitlement(ANNUAL_DEPOSIT[zone], &extra, boundary + 1, adm).unwrap() > entitlement(ANNUAL_DEPOSIT[zone], &base, boundary + 1, adm).unwrap());
            }
        }
    }
}

/// A new term can never make entitlement fall, even when it sets the rate to zero or far below the genesis rate: accrual already
/// banked stays, and later epochs only add (a rate is never below 0).
#[test]
fn a_new_term_cannot_make_entitlement_fall() {
    for zone in 0..5 {
        for s in [sched(&[(1, 0)]), sched(&[(1, 1), (2, 0), (3, 2)]), sched(&[(2, 0)])] {
            for adm in [0u32, 250, 300] {
                let mut previous = 0u128;
                for now in 0..=1_300u32 {
                    let now_value = entitlement(ANNUAL_DEPOSIT[zone], &s, now, adm).unwrap();
                    assert!(now_value >= previous, "zone {zone} {s:?} adm {adm}: fell at epoch {now}");
                    previous = now_value;
                }
            }
        }
    }
    // A zero term holds the entitlement flat for the whole term, then it rises again.
    let s = sched(&[(1, 0)]);
    let at_boundary = entitlement(ANNUAL_DEPOSIT[0], &s, 300, 0).unwrap();
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &s, 599, 0).unwrap(), at_boundary);
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &s, 600, 0).unwrap(), at_boundary);
    assert!(entitlement(ANNUAL_DEPOSIT[0], &s, 601, 0).unwrap() > at_boundary);
}

#[test]
fn a_schedule_refuses_a_bad_term_list_and_entitlement_refuses_bad_input() {
    assert!(TermSchedule::new(vec![]).unwrap().is_empty());
    assert!(TermSchedule::new(vec![(0, 1)]).is_err(), "term 0 is the genesis schedule");
    assert!(TermSchedule::new(vec![(2, 1), (2, 5)]).is_err(), "a duplicate term");
    assert!(TermSchedule::new(vec![(3, 1), (2, 5)]).is_err(), "unsorted");
    assert!(TermSchedule::new(vec![(1, 1), (2, 5)]).is_ok());
    // Story 1.24: the first input is the city's own rate, so there is no zone to be out of range; an overflowing rate is an Err.
    assert!(entitlement(u128::MAX, &TermSchedule::empty(), 10, 0).is_err(), "an overflowing rate, never a wrap");
    // An absurd amount is an Err, not a wrap or a panic.
    assert!(entitlement(ANNUAL_DEPOSIT[0], &sched(&[(1, u128::MAX)]), 700, 0).is_err());
    // A city that was never admitted yet accrues nothing, whatever the schedule says.
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &sched(&[(1, 5 * COIN)]), 300, 300).unwrap(), 0);
    // A huge epoch with a decision for a far term does not overflow the term arithmetic.
    assert!(entitlement(ANNUAL_DEPOSIT[4], &sched(&[(u32::MAX, 1)]), u32::MAX, 0).is_ok());
}

// ---------------------------------------------------------------- validate_decision

fn set(city: u32, amount: i128) -> CityAmount {
    CityAmount { city, amount }
}

fn decision(term: u32) -> Decision {
    Decision { term, ..Decision::default() }
}

/// The first city of a given zone whose genesis rate is exactly the ladder amount (an UNCAPPED country's city: Story 1.24, D-809
/// item 4 scales a capped country's cities below it), so `ANNUAL_DEPOSIT[zone]` is that city's own rate.
fn city_in_zone(r: &BTreeMap<u32, u128>, zone: usize) -> u32 {
    *r.iter().find(|(_, g)| **g == ANNUAL_DEPOSIT[zone]).unwrap().0
}

#[test]
fn an_empty_decision_totals_the_ceiling_exactly() {
    let r = roster();
    assert_eq!(validate_decision(&decision(1), &r, 0), Ok(CITY_ACCRUAL_CEILING));
}

#[test]
fn a_redistribution_within_the_ceiling_is_accepted() {
    let r = roster();
    let (z1, z5) = (city_in_zone(&r, 0), city_in_zone(&r, 4));
    let moved = 10_000 * COIN as i128;
    let mut d = decision(1);
    d.sets = vec![set(z1, ANNUAL_DEPOSIT[0] as i128 - moved), set(z5, ANNUAL_DEPOSIT[4] as i128 + moved)];
    assert_eq!(validate_decision(&d, &r, 0), Ok(CITY_ACCRUAL_CEILING), "what one city loses another gains: the total is unchanged");
    // Lowering a city is accepted too; raising nothing.
    d.sets = vec![set(z1, 0)];
    assert_eq!(validate_decision(&d, &r, 0), Ok(CITY_ACCRUAL_CEILING - ANNUAL_DEPOSIT[0]));
}

#[test]
fn one_base_unit_over_the_ceiling_is_refused_by_name() {
    let r = roster();
    let z5 = city_in_zone(&r, 4);
    let mut d = decision(1);
    d.sets = vec![set(z5, ANNUAL_DEPOSIT[4] as i128 + 1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CeilingExceeded { total: CITY_ACCRUAL_CEILING + 1 }));
    // D-215 item 3 (iii): removing a city in the SAME decision frees no room, because a removal that is not applicable is skipped and the city
    // keeps accruing; the removed city counts at its default rate.
    d.removals = vec![city_in_zone(&r, 0)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CeilingExceeded { total: CITY_ACCRUAL_CEILING + 1 }));
    // It frees room from the NEXT decision: a city removed earlier is not on the roster the later decision is judged against.
    let mut later = r.clone();
    later.remove(&city_in_zone(&r, 0));
    let mut d2 = decision(2);
    d2.sets = vec![set(z5, ANNUAL_DEPOSIT[4] as i128 + 1)];
    assert_eq!(validate_decision(&d2, &later, 300), Ok(CITY_ACCRUAL_CEILING + 1 - ANNUAL_DEPOSIT[0]));
}

#[test]
fn an_addition_counts_toward_the_ceiling() {
    let r = roster();
    let mut d = decision(1);
    d.additions = vec![set(40_000, 1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CeilingExceeded { total: CITY_ACCRUAL_CEILING + 1 }));
    let z5 = city_in_zone(&r, 4);
    d.removals = vec![z5];
    d.additions = vec![set(40_000, ANNUAL_DEPOSIT[4] as i128)];
    // D-215 item 3 (iii): a city removed by THIS decision still counts at its default rate, so the swap needs the next term.
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CeilingExceeded { total: CITY_ACCRUAL_CEILING + ANNUAL_DEPOSIT[4] }));
    // Once the removal is applied (the city is off the roster a later decision is judged against), the swap fits.
    let mut later = r.clone();
    later.remove(&z5);
    d.removals = vec![];
    assert_eq!(validate_decision(&d, &later, 0), Ok(CITY_ACCRUAL_CEILING), "swap one removed Z5 city for a new one at the same rate");
    d.additions = vec![set(CITY_ID_BOUND - 1, 0)];
    assert!(validate_decision(&d, &r, 0).is_ok(), "the last id below the bound is allowed");
}

#[test]
fn the_term_must_be_in_the_future() {
    let r = roster();
    for (term, now, ok) in [(0u32, 0u32, false), (1, 0, true), (1, 299, true), (1, 300, false), (1, 301, false), (2, 300, true), (2, 599, true), (2, 600, false), (3, 600, true)] {
        let got = validate_decision(&decision(term), &r, now);
        if ok {
            assert!(got.is_ok(), "term {term} at epoch {now}");
        } else {
            assert_eq!(got, Err(DecisionError::TermNotInFuture), "term {term} at epoch {now}");
        }
    }
}

#[test]
fn a_negative_amount_is_refused_by_name() {
    let r = roster();
    let mut d = decision(1);
    d.sets = vec![set(0, -1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::NegativeAmount { city: 0 }));
    d.sets = vec![];
    d.additions = vec![set(40_000, i128::MIN)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::NegativeAmount { city: 40_000 }));
    d.additions = vec![set(40_000, 0)];
    assert!(validate_decision(&d, &r, 0).is_ok(), "zero is allowed");
}

#[test]
fn a_city_named_twice_is_refused_by_name() {
    let r = roster();
    let mut d = decision(1);
    d.sets = vec![set(3, 1), set(3, 2)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::DuplicateCity { city: 3 }));
    d.sets = vec![set(3, 1)];
    d.removals = vec![3];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::DuplicateCity { city: 3 }), "set and removed");
    d.removals = vec![];
    d.additions = vec![set(40_000, 1), set(40_000, 1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::DuplicateCity { city: 40_000 }));
    d.additions = vec![];
    d.removals = vec![9, 9];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::DuplicateCity { city: 9 }));
}

#[test]
fn a_city_off_the_roster_is_refused_by_name() {
    let r = roster();
    let off = r.len() as u32;
    let mut d = decision(1);
    d.sets = vec![set(off, 1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CityNotOnRoster { city: off }));
    d.sets = vec![];
    d.removals = vec![off];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CityNotOnRoster { city: off }));
}

#[test]
fn an_addition_must_be_new_and_below_the_circuit_bound() {
    let r = roster();
    let mut d = decision(1);
    d.additions = vec![set(7, 1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::AdditionAlreadyOnRoster { city: 7 }));
    d.additions = vec![set(CITY_ID_BOUND, 1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CityIdOutOfBound { city: CITY_ID_BOUND }));
    d.additions = vec![set(u32::MAX, 1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CityIdOutOfBound { city: u32::MAX }));
}

#[test]
fn a_bad_roster_and_an_overflowing_total_are_errors_not_panics() {
    // Story 1.24: the roster maps a city to its own genesis rate, so there is no zone index to be out of range (`RosterZoneOutOfRange`
    // is gone); an absurd rate is judged like any other and exceeds the ceiling.
    let bad: BTreeMap<u32, u128> = [(0u32, u128::MAX)].into_iter().collect();
    assert_eq!(validate_decision(&decision(1), &bad, 0), Err(DecisionError::CeilingExceeded { total: u128::MAX }));
    // Naming the city overrides its genesis rate, so a bad rate on a SET city is not read.
    let mut d = decision(1);
    d.sets = vec![set(0, 5)];
    assert_eq!(validate_decision(&d, &bad, 0), Ok(5));

    let three: BTreeMap<u32, u128> = (0..3u32).map(|c| (c, ANNUAL_DEPOSIT[0])).collect();
    let huge = i128::MAX;
    let mut d = decision(1);
    d.sets = vec![set(0, huge), set(1, huge)];
    d.removals = vec![2]; // the removed city counts at its default rate (D-215 iii): its rate on top of two halves of u128 passes 2^128
    assert_eq!(validate_decision(&d, &three, 0), Err(DecisionError::TotalOverflow), "an overflowing sum is an error, not a panic");
    d.sets = vec![set(0, huge / 2), set(1, huge / 2)];
    assert!(matches!(validate_decision(&d, &three, 0), Err(DecisionError::CeilingExceeded { .. })), "two big amounts exceed the ceiling");
    d.removals = vec![];
    d.sets = vec![set(0, huge), set(1, huge), set(2, huge)];
    assert_eq!(validate_decision(&d, &three, 0), Err(DecisionError::TotalOverflow));
}

/// Whatever `validate_decision` accepts, the genesis roster's `CITY_ACCRUAL_CEILING` bounds the yearly total of the schedules it yields.
#[test]
fn the_ceiling_is_the_genesis_total_so_the_default_is_always_valid() {
    let r = roster();
    let total: u128 = r.values().sum();
    assert_eq!(total, CITY_ACCRUAL_CEILING);
    assert_eq!(r.len(), 28_414);
    // The name's claim, made: the empty decision over the genesis roster is accepted at exactly the ceiling.
    assert_eq!(validate_decision(&decision(1), &r, 0), Ok(CITY_ACCRUAL_CEILING));
}

// ---------------------------------------------------------------- removal predicates (D-211)

/// First boundary 300: the window opens at 276 (`300 - 24`) and the notice cutoff is 288 (`300 - 12`).
#[test]
fn the_removal_window_boundaries() {
    let b = DECISION_TERM_EPOCHS;
    let first = b - REMOVAL_WINDOW_EPOCHS;
    let cutoff = b - DECISION_NOTICE_EPOCHS;
    assert_eq!((first, cutoff), (276, 288));
    assert!(!removal_window_open(b, first - 1), "one epoch too early");
    assert!(removal_window_open(b, first), "the window's first epoch");
    assert!(removal_window_open(b, first + 1));
    assert!(removal_window_open(b, cutoff), "the cutoff itself is the last day to seal");
    assert!(!removal_window_open(b, cutoff + 1), "past the notice cutoff");
    assert!(!removal_window_open(b, b), "at the boundary");
    assert!(!removal_window_open(b, b + 5), "after it");
    assert!(!removal_window_open(b, 0), "the start of the term is far too early");
    // The same shape at a later boundary, and at the very edge of u32.
    assert!(!removal_window_open(600, 575) && removal_window_open(600, 576) && removal_window_open(600, 588) && !removal_window_open(600, 589));
    assert!(!removal_window_open(b, u32::MAX));
}

#[test]
fn only_a_term_boundary_has_a_removal_window() {
    assert!(!removal_window_open(0, 0), "genesis is no boundary a decision can take effect at");
    for bad in [1u32, 299, 301, 288, 310] {
        for seal in 0..400 {
            assert!(!removal_window_open(bad, seal), "boundary {bad} seal {seal}");
        }
    }
}

#[test]
fn removal_needs_zero_encumbrance_only() {
    assert!(removal_applicable(0, 0), "never encumbered");
    assert!(removal_applicable(10 * COIN, 10 * COIN), "every award settled, released or cancelled");
    assert!(!removal_applicable(10 * COIN, 10 * COIN - 1), "one base unit of live encumbrance");
    assert!(!removal_applicable(1, 0));
    assert!(!removal_applicable(0, 1), "a broken pair is not applicable either");
}

// ---------------------------------------------------------------- last_outflow_epoch

fn opened(epoch: u32) -> Treasury {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(epoch).unwrap();
    t
}

#[test]
fn last_outflow_epoch_starts_at_zero_and_follows_every_release() {
    assert_eq!(Treasury::new(ANNUAL_DEPOSIT[0], 0).last_outflow_epoch, 0);
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    let mut seen = vec![];
    for e in [10u32, 11, 40] {
        t.open_epoch(e).unwrap();
        let mut a = Award::new(t.epoch_cap.min(t.available(e)), e + 6);
        t.claim(&mut a, e).unwrap();
        // A claim alone moves no money out.
        assert_eq!(t.last_outflow_epoch, seen.last().copied().unwrap_or(0), "claim at {e}");
        t.release_tranche(&mut a, 5_000, e).unwrap();
        assert_eq!(t.last_outflow_epoch, e, "release at {e}");
        seen.push(e);
        t.release_tranche(&mut a, 10_000, e).unwrap();
    }
}

#[test]
fn a_fee_is_an_outflow_and_a_zero_fee_or_a_refusal_is_not() {
    let mut t = opened(20);
    t.charge_fee(0, 20).unwrap();
    assert_eq!(t.last_outflow_epoch, 0, "a zero fee moves nothing");
    let huge = t.available(20) + 1;
    assert!(t.charge_fee_uncapped(huge, 20).is_err());
    assert_eq!(t.last_outflow_epoch, 0, "a refused fee moves nothing");
    t.charge_fee_uncapped(1, 20).unwrap();
    assert_eq!(t.last_outflow_epoch, 20);
    t.open_epoch(21).unwrap();
    t.charge_fee(1, 21).unwrap();
    assert_eq!(t.last_outflow_epoch, 21);
    let before = t.clone();
    assert!(t.charge_fee(1, 99).is_err(), "an unopened epoch");
    assert_eq!(t.last_outflow_epoch, before.last_outflow_epoch);
}

#[test]
fn a_release_that_pays_nothing_does_not_move_last_outflow_epoch() {
    let mut t = opened(10);
    let mut a = Award::new(t.epoch_cap, 100);
    t.claim(&mut a, 10).unwrap();
    t.release_tranche(&mut a, 5_000, 10).unwrap();
    assert_eq!(t.last_outflow_epoch, 10);
    // A one-base-unit award at 50 % owes floor(0.5) = 0: the release is accepted, moves no money and is not an outflow.
    t.open_epoch(50).unwrap();
    let mut tiny = Award::new(1, 100);
    t.claim(&mut tiny, 50).unwrap();
    let outflow = t.outflow;
    t.release_tranche(&mut tiny, 5_000, 50).unwrap();
    assert_eq!(t.outflow, outflow, "the tranche owed nothing");
    assert_eq!(t.last_outflow_epoch, 10, "no outflow, so the last outflow epoch stays");
}

#[test]
fn a_refused_release_leaves_last_outflow_epoch_alone() {
    let mut t = opened(24);
    let mut a = Award::new(t.epoch_cap, 100);
    t.claim(&mut a, 24).unwrap();
    assert!(t.release_tranche(&mut a, 20_000, 24).is_err(), "bps over 10,000");
    assert!(t.release_tranche(&mut a, 5_000, 23).is_err(), "the wrong epoch");
    assert_eq!(t.last_outflow_epoch, 0);
}

// ---------------------------------------------------------------- docs/mechanisms.md §11, T19-T22

#[test]
fn t19_to_t22_reproduce_the_published_vectors() {
    let z = ANNUAL_DEPOSIT[1];
    // T19
    assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &TermSchedule::empty(), 700, 5).unwrap(), 2_316_666_666_666_666);
    assert_eq!(deposit_in(ANNUAL_DEPOSIT[1], 700, 5).unwrap(), 2_316_666_666_666_666);
    // T20
    let s = sched(&[(1, z + 5), (2, z + 7)]);
    assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &s, 700, 5).unwrap(), 2_316_666_666_666_850);
    assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &s, 300, 5).unwrap(), entitlement(ANNUAL_DEPOSIT[1], &TermSchedule::empty(), 300, 5).unwrap());
    // T21
    let r = roster();
    let (z5, z1) = (city_in_zone(&r, 4), city_in_zone(&r, 0));
    let mut d = decision(1);
    assert_eq!(validate_decision(&d, &r, 0), Ok(CITY_ACCRUAL_CEILING));
    d.sets = vec![set(z5, ANNUAL_DEPOSIT[4] as i128 + 1)];
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CeilingExceeded { total: 236_732_605_000_000_001 }));
    d.removals = vec![z1];
    // (c) D-215 item 3 (iii): the removed city counts at its DEFAULT rate, so removing it frees no room in the same decision.
    assert_eq!(validate_decision(&d, &r, 0), Err(DecisionError::CeilingExceeded { total: 236_732_605_000_000_001 }));
    // T22
    assert_eq!([275u32, 276, 288, 289].map(|seal| removal_window_open(300, seal)), [false, true, true, false]);
    assert!(!removal_applicable(10 * COIN, 10 * COIN - 1));
    assert!(removal_applicable(10 * COIN, 10 * COIN));
}

// ---------------------------------------------------------------- Story 10.3: Treasury reads `entitlement`, not `deposit_in`

#[test]
fn a_treasury_with_no_schedule_behaves_as_before_everywhere() {
    for zone in 0..5 {
        for adm in [0u32, 7, 299, 300] {
            for e in [0u32, 1, 12, 299, 300, 301, 599, 600, 601, 1_200] {
                let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], adm);
                t.demurrage_in = 3 * COIN;
                assert_eq!(t.inflow(e), deposit_in(ANNUAL_DEPOSIT[zone], e, adm).unwrap() + 3 * COIN, "zone {zone} adm {adm} e {e}");
                assert!(t.mint_within_entitlement(e));
            }
        }
    }
}

#[test]
fn a_lower_decision_lowers_inflow_available_and_the_cap_from_its_boundary_only() {
    let genesis = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    let low = Treasury::new(ANNUAL_DEPOSIT[0], 0).with_schedule(sched(&[(1, ANNUAL_DEPOSIT[0] / 2)]));
    // Before and AT the boundary: nothing accrued before it changes.
    for e in [0u32, 1, 150, 299, 300] {
        assert_eq!(low.inflow(e), genesis.inflow(e), "epoch {e}");
    }
    assert!(low.inflow(301) < genesis.inflow(301));
    // 10 % of a term-aware `available`, no floor (D-209).
    assert_eq!(low.cap_for(low.available(450), 450), low.available(450) * 10 / 100);
    assert!(low.cap_for(low.available(450), 450) < genesis.cap_for(genesis.available(450), 450));
    // `open_epoch` snapshots that cap and the stored rule is unchanged.
    let mut t = low.clone();
    t.open_epoch(450).unwrap();
    assert_eq!(t.epoch_cap, low.available(450) / 10);
}

#[test]
fn a_decision_to_zero_after_a_full_mint_still_holds_the_mint_invariant_at_301() {
    // Fully minted at epoch 299 (outflow = minted = everything accrued), then the next term decided to zero.
    let mut t = Treasury::new(ANNUAL_DEPOSIT[4], 0).with_schedule(sched(&[(1, 0)]));
    let accrued = entitlement(ANNUAL_DEPOSIT[4], &t.schedule, 299, 0).unwrap();
    t.outflow = accrued;
    t.minted = accrued;
    for e in [299u32, 300, 301, 450, 600] {
        assert!(t.mint_within_entitlement(e), "epoch {e}: entitlement never falls");
    }
    assert_eq!(entitlement(ANNUAL_DEPOSIT[4], &t.schedule, 301, 0).unwrap(), entitlement(ANNUAL_DEPOSIT[4], &t.schedule, 300, 0).unwrap());
}

#[test]
fn a_one_term_decision_lapses_to_the_genesis_schedule_at_the_next_boundary() {
    let t = Treasury::new(ANNUAL_DEPOSIT[2], 0).with_schedule(sched(&[(1, 0)]));
    assert_eq!(t.inflow(600), t.inflow(300), "the decided term accrues nothing");
    assert!(t.inflow(601) > t.inflow(600), "the genesis schedule is back");
    assert_eq!(t.inflow(601) - t.inflow(600), entitlement(ANNUAL_DEPOSIT[2], &TermSchedule::empty(), 601, 600).unwrap());
}

// ---- Story 10.4 (D-215 item 2): an ADDED city's undecided term accrues ZERO ----

#[test]
fn an_added_city_accrues_zero_in_a_term_with_no_decision_and_its_amount_in_the_decided_one() {
    // Admitted at the boundary of term 1 (epoch 300) with 120 base units a year; a zone-0 city would otherwise accrue its genesis rate.
    let boundary = DECISION_TERM_EPOCHS;
    let added = TermSchedule::added(vec![(1, 120)]).unwrap();
    assert!(added.is_added() && !TermSchedule::empty().is_added());
    // Zero in the epoch of admission, one twelfth of the year the next epoch (D-14: rounded once); 120 a year is 10 an epoch.
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &added, boundary, boundary).unwrap(), 0);
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &added, boundary + 1, boundary).unwrap(), 10);
    // The whole decided term (300 epochs of 10); then term 2 has no entry, so NOTHING more accrues (no genesis rate for an added city).
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &added, 2 * boundary, boundary).unwrap(), 3_000);
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &added, 5 * boundary, boundary).unwrap(), 3_000);
    // A roster city with the same entries keeps the genesis rate in the undecided terms: the difference is exactly the default.
    let roster = TermSchedule::new(vec![(1, 120)]).unwrap();
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &roster, 3 * boundary, boundary).unwrap(), 3_000 + 300 * ANNUAL_DEPOSIT[0] / 12);
    // A later term's entry is a real decision for an added city, and the shape rules of `new` still hold.
    let later = TermSchedule::added(vec![(1, 120), (3, 240)]).unwrap();
    assert_eq!(entitlement(ANNUAL_DEPOSIT[0], &later, 4 * boundary, boundary).unwrap(), 3_000 + 6_000);
    assert!(TermSchedule::added(vec![(0, 1)]).is_err());
    assert!(TermSchedule::added(vec![(2, 1), (2, 1)]).is_err());
}


// ---------------------------------------------------------------- Story 10.5: a removed city accrues nothing from its removal epoch

#[test]
fn a_removed_city_stops_accruing_at_its_removal_epoch_and_keeps_what_it_had() {
    let z = ANNUAL_DEPOSIT[1];
    let none = TermSchedule::empty();
    let removed = TermSchedule::empty().with_removed(Some(300));
    assert_eq!(removed.removed_at(), Some(300));
    // Before the removal epoch nothing differs from the genesis schedule (a rate is never applied retroactively: mechanisms.md section 3 item 6).
    for e in [0u32, 1, 12, 299, 300] {
        assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &removed, e, 0).unwrap(), entitlement(ANNUAL_DEPOSIT[1], &none, e, 0).unwrap(), "epoch {e}");
    }
    // From it, the entitlement is frozen at what had accrued when the epoch began, for ever.
    let frozen = entitlement(ANNUAL_DEPOSIT[1], &none, 300, 0).unwrap();
    assert_eq!(frozen, 300 * z / 12);
    for e in [301u32, 302, 600, 10_000, u32::MAX] {
        assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &removed, e, 0).unwrap(), frozen, "epoch {e}");
    }
    // The cut composes with a decided term: a rate entry for term 1 (epochs 300..) is never reached by a city removed at 300,
    // and a city removed at 450 keeps the first 150 epochs of a term-1 rate, rounded once (D-14).
    let s = sched(&[(1, z + 5)]).with_removed(Some(450));
    assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &s, 450, 0).unwrap(), (300 * z + 150 * (z + 5)) / 12);
    assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &s, 900, 0).unwrap(), (300 * z + 150 * (z + 5)) / 12);
    let s = sched(&[(1, z + 5)]).with_removed(Some(300));
    assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &s, 900, 0).unwrap(), frozen);
    // Never falls as the epoch rises, and a removal at the admission epoch accrues zero.
    assert_eq!(entitlement(ANNUAL_DEPOSIT[1], &TermSchedule::empty().with_removed(Some(5)), 400, 5).unwrap(), 0);
    let mut last = 0;
    for e in 0..800u32 {
        let v = entitlement(ANNUAL_DEPOSIT[1], &removed, e, 0).unwrap();
        assert!(v >= last);
        last = v;
    }
}
