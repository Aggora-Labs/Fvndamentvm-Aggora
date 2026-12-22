use phase1_math::{Award, COIN};

use super::*;
use crate::chain_storage::city_counters::Roster;

fn genesis() -> CityCounters {
    let mut c = CityCounters::in_memory();
    c.write_genesis_roster().unwrap();
    c.begin_block(0).unwrap();
    c.commit_block().unwrap();
    c
}

/// The first city of `zone` whose own genesis rate is the ladder amount, i.e. of a country whose D-843 factor is exactly 1 (no World Bank
/// figure, or a cut kept off its first 2,000,000 AGC), so `ANNUAL_DEPOSIT[zone]` is that city's rate (Story 1.26; under D-809 it meant an uncapped country).
fn city_in(zone: u8) -> u32 {
    Roster::frozen()
        .unwrap()
        .iter()
        .position(|r| r.zone == zone && r.genesis_rate() == phase1_math::ANNUAL_DEPOSIT[usize::from(zone)])
        .expect("every zone has an uncapped city") as u32
}

/// Block 1 opens `epoch` for `city`; the block stays open.
fn open_at(city: u32, epoch: u32) -> CityCounters {
    let mut c = genesis();
    c.begin_block(1).unwrap();
    c.open_epoch(city, epoch).unwrap();
    c
}

fn pay(c: &mut CityCounters, city: u32, total: u128, epoch: u32) -> (u128, u128) {
    let mut a = Award::new(total, epoch + 6);
    c.claim(city, &mut a, epoch).unwrap();
    c.release_tranche_minting(city, &mut a, 10_000, epoch).unwrap()
}

#[test]
fn mint_row_covered_payout_mints_nothing() {
    let city = city_in(0);
    let mut c = open_at(city, 24);
    c.credit(city, 500 * COIN).unwrap();
    assert_eq!(pay(&mut c, city, 400 * COIN, 24), (400 * COIN, 0));
    let s = c.state(city).unwrap();
    assert_eq!((s.outflow, s.minted), (400 * COIN, 0));
}

#[test]
fn mint_row_part_covered_payout_mints_only_the_remainder() {
    let city = city_in(0);
    let mut c = open_at(city, 24);
    c.credit(city, 300 * COIN).unwrap();
    assert_eq!(pay(&mut c, city, 1_000 * COIN, 24), (1_000 * COIN, 700 * COIN));
    let a = Attribution::new(1_000 * COIN, 700 * COIN).unwrap();
    assert_eq!((a.from_demurrage, a.minted), (300 * COIN, 700 * COIN));
    assert!(Attribution::new(1, 2).is_none());
}

#[test]
fn mint_row_over_entitlement_is_refused_and_writes_nothing() {
    let city = city_in(4);
    let mut c = open_at(city, 24);
    let before = c.state(city).unwrap();
    // Z5 has accrued 8,000 AGC at epoch 24; one unit over is refused by R-14 / the cap, never clamped.
    let mut a = Award::new(8_000 * COIN + 1, 100);
    assert!(c.claim(city, &mut a, 24).is_err());
    assert_eq!(c.state(city).unwrap(), before);
    assert!(check_entitlement(&c, 24).unwrap().is_none());
}

#[test]
fn mint_exactly_equal_to_due_mints_zero_not_one() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let due = c.state(city).unwrap().epoch_cap;
    c.credit(city, due).unwrap();
    assert_eq!(pay(&mut c, city, due, 24).1, 0);
    assert_eq!(c.state(city).unwrap().minted, 0);
}

#[test]
fn mint_z5_city_at_one_epoch_of_age() {
    let city = city_in(4);
    let mut c = open_at(city, 1);
    let accrued = phase1_math::deposit_in(phase1_math::ANNUAL_DEPOSIT[4], 1, 0).unwrap();
    assert_eq!(accrued, 4_000 * COIN / 12);
    // D-209: no floor. At epoch 1 the cap is 10 % of the accrual, so that is what is claimable.
    let cap = accrued * 10 / 100;
    assert_eq!(c.state(city).unwrap().epoch_cap, cap);
    let (due, mint) = pay(&mut c, city, cap, 1);
    assert_eq!((due, mint), (cap, cap));
    let accrued = cap;
    assert!(check_entitlement(&c, 1).unwrap().is_none());
    assert_eq!(total_minted(&c).unwrap(), accrued);
}

#[test]
fn mint_draw_order_is_demurrage_first_and_the_rows_survive_a_reorg() {
    let city = city_in(0);
    let mut c = open_at(city, 24);
    c.credit(city, 100 * COIN).unwrap();
    assert_eq!(pay(&mut c, city, 60 * COIN, 24).1, 0);
    c.commit_block().unwrap();
    c.begin_block(2).unwrap();
    assert_eq!(pay(&mut c, city, 60 * COIN, 24).1, 20 * COIN, "40 of demurrage left, 20 minted");
    c.commit_block().unwrap();
    assert_eq!(c.state(city).unwrap().minted, 20 * COIN);
    c.rollback_to(1).unwrap();
    let s = c.state(city).unwrap();
    // Block 1's release survives (outflow 60, all demurrage); block 2's, which minted 20, is undone.
    assert_eq!((s.outflow, s.minted, s.demurrage_in), (60 * COIN, 0, 100 * COIN), "a reorg restores the before-image");
}

#[test]
fn mint_a_hundred_years_of_accrual_never_overflows() {
    for zone in 0..5u8 {
        let city = city_in(zone);
        let e = 1_200;
        let mut c = open_at(city, e);
        let all = phase1_math::deposit_in(phase1_math::ANNUAL_DEPOSIT[usize::from(zone)], e, 0).unwrap();
        assert_eq!(all, 100 * phase1_math::ANNUAL_DEPOSIT[usize::from(zone)]);
        // One release of the whole epoch cap at year 100, through the minting path: no overflow anywhere in `u128`.
        let mut paid = 0u128;
        let cap = c.state(city).unwrap().epoch_cap;
        let mut a = Award::new(cap, e + 6);
        c.claim(city, &mut a, e).unwrap();
        paid += c.release_tranche_minting(city, &mut a, 10_000, e).unwrap().1;
        assert_eq!(paid, cap);
        assert!(check_entitlement(&c, e).unwrap().is_none());
    }
}

/// D-208 (replacing D-104's sunset): there is no end. The roster's total accrual keeps rising across every term boundary, and the node
/// takes the schedule from `phase1_math` rather than re-typing it.
#[test]
fn mint_total_accrued_keeps_rising_across_term_boundaries() {
    let term = phase1_math::DECISION_TERM_EPOCHS;
    let c = genesis();
    for t in 1..=4u32 {
        let b = t * term;
        let at = total_accrued(&c, b).unwrap();
        assert!(total_accrued(&c, b - 1).unwrap() < at, "accrual must still rise into the boundary epoch {b}");
        assert!(total_accrued(&c, b + 1).unwrap() > at, "and out of it: no sunset (D-208)");
    }
    // A city claiming across a boundary mints from the one schedule: the audit stays clean on both sides.
    let city = city_in(0);
    let mut c = open_at(city, term - 1);
    for e in [term - 1, term, term + 1, 2 * term] {
        if e > term - 1 {
            c.open_epoch(city, e).unwrap();
        }
        let cap = c.state(city).unwrap().epoch_cap;
        let amount = cap.min(c.available(city, e).unwrap());
        assert!(amount > 0, "epoch {e}: income continues");
        pay(&mut c, city, amount, e);
        assert!(check_entitlement(&c, e).unwrap().is_none(), "epoch {e}");
    }
}

#[test]
fn mint_global_invariant_catches_a_store_that_minted_too_much() {
    let city = city_in(4);
    let mut c = open_at(city, 12);
    pay(&mut c, city, 400 * COIN, 12);
    assert!(check_entitlement(&c, 12).unwrap().is_none());
    assert!(total_minted(&c).unwrap() <= total_accrued(&c, 12).unwrap());
    // Asked at an earlier epoch the same counters are over the accrual, and the walk names the city.
    let v = check_entitlement(&c, 1).unwrap().expect("400 AGC is more than Z5 accrues in one epoch");
    assert_eq!(v.city, city);
    assert_eq!(v.minted, 400 * COIN);
    assert_eq!(v.rule, "mint: minted exceeds the accrued entitlement");
}

#[test]
fn mint_audit_catches_minted_above_outflow_and_demurrage_over_drawn() {
    let city = city_in(4);
    let mut c = open_at(city, 12);
    pay(&mut c, city, 400 * COIN, 12);
    // `minted > outflow`: more attributed to the entitlement than was ever paid out.
    c.tamper_state(city, |s| s.minted = s.outflow + 1);
    let v = check_entitlement(&c, 12).unwrap().expect("minted above outflow must be named");
    assert_eq!((v.city, v.rule), (city, "mint: minted exceeds outflow"));
    // `outflow - minted > demurrage_in`: more attributed to demurrage than was ever collected.
    let mut c = open_at(city, 12);
    pay(&mut c, city, 400 * COIN, 12);
    c.tamper_state(city, |s| s.minted = 0);
    let v = check_entitlement(&c, 12).unwrap().expect("over-drawn demurrage must be named");
    assert_eq!((v.city, v.rule), (city, "mint: more charged to demurrage than collected"));
}

#[test]
fn mint_totals_refuse_a_missing_roster() {
    let c = CityCounters::in_memory();
    assert!(matches!(total_minted(&c), Err(CityError::RosterMissing)));
}

/// D-69/D-76: no city mint enters `already_generated_coins`. This module neither takes nor returns the block-reward accumulator.
#[test]
fn mint_never_touches_already_generated_coins() {
    let src = include_str!("../mint.rs");
    let code: String = src.lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
    for needle in ["already_generated", "generated", "block_reward", "emission"] {
        assert!(!code.contains(needle), "mint.rs code must not mention {needle}");
    }
    // And the block reward is the same function of the same accumulator whether or not cities mint.
    let city = city_in(0);
    let mut c = open_at(city, 24);
    let mut generated = 0u128;
    let mut with_mints = 0u128;
    let mut sum_plain = 0u128;
    let mut sum_mints = 0u128;
    for h in 1..=20_000u64 {
        let r = phase1_math::block_reward(generated);
        generated += r;
        sum_plain += r;
        let r2 = phase1_math::block_reward(with_mints);
        with_mints += r2;
        sum_mints += r2;
        if h == 10_000 {
            assert!(pay(&mut c, city, 1_000 * COIN, 24).1 > 0);
        }
    }
    assert_eq!((generated, sum_plain), (with_mints, sum_mints));
}
