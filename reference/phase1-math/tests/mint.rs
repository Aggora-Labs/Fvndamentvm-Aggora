//! Story 5.4: mint at payout (D-13, D-52, D-14). A city's release creates only the part of the payout its collected demurrage
//! does not cover. Collected demurrage is drawn FIRST (D-52); the zone-deposit entitlement covers the remainder.
//! ⛔ A failure means the code is wrong, not the test.

use phase1_math::*;

const ROSTER: &str = include_str!("../../../Resources/city-zone-roster.csv");

fn funded(zone: usize, demurrage: u128) -> Treasury {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
    t.demurrage_in = demurrage;
    t.open_epoch(24).unwrap();
    t
}

/// Claim `total` at epoch 24 and release the whole of it; returns `(due, mint)`.
fn pay(t: &mut Treasury, total: u128) -> (u128, u128) {
    let mut a = Award::new(total, 100);
    t.claim(&mut a, 24).unwrap();
    t.release_tranche_minting(&mut a, 10_000, 24).unwrap()
}

#[test]
fn covered_payout_mints_nothing() {
    let mut t = funded(0, 500 * COIN);
    assert_eq!(pay(&mut t, 400 * COIN), (400 * COIN, 0));
    assert_eq!((t.outflow, t.minted), (400 * COIN, 0));
}

#[test]
fn part_covered_payout_mints_only_the_remainder() {
    let mut t = funded(0, 300 * COIN);
    assert_eq!(pay(&mut t, 1_000 * COIN), (1_000 * COIN, 700 * COIN));
    assert_eq!((t.outflow, t.minted), (1_000 * COIN, 700 * COIN));
}

#[test]
fn a_payout_beyond_the_inflow_is_refused_and_changes_nothing() {
    // Z5 at 24 epochs has accrued 8,000 AGC; no demurrage. 8,001 is over R-14 and over the cap besides.
    let mut t = funded(4, 0);
    let mut a = Award::new(8_000 * COIN + 1, 100);
    assert!(t.claim(&mut a, 24).is_err());
    assert_eq!((t.outflow, t.minted), (0, 0));
}

#[test]
fn exactly_covered_mints_zero_not_one() {
    assert_eq!(mint_at_payout(123_456_789, 0, 0, 123_456_789), Ok(0));
    assert_eq!(mint_at_payout(123_456_789, 0, 0, 123_456_790), Ok(1));
}

#[test]
fn z5_at_one_epoch_of_age() {
    // 4,000 AGC a year / 12 = 333.333333333 AGC after one epoch, floored once.
    let accrued = deposit_in(ANNUAL_DEPOSIT[4], 1, 0).unwrap();
    assert_eq!(accrued, 4_000 * COIN / 12);
    let mut t = Treasury::new(ANNUAL_DEPOSIT[4], 0);
    t.open_epoch(1).unwrap();
    let mut a = Award::new(accrued, 100);
    // Hand the claim straight to the model: the cap (10% / the monthly floor) is §5.2a's business, not this story's.
    t.encumbered_total = accrued;
    a.encumbered = accrued;
    let (due, mint) = t.release_tranche_minting(&mut a, 10_000, 1).unwrap();
    assert_eq!((due, mint), (accrued, accrued), "no demurrage, so the whole payout is the entitlement");
    assert!(t.mint_within_entitlement(1));
    assert_eq!(t.available(1), 0);
}

#[test]
fn draw_order_is_demurrage_first_across_payouts() {
    let mut t = funded(0, 100 * COIN);
    assert_eq!(pay(&mut t, 60 * COIN).1, 0, "all from demurrage");
    assert_eq!(pay(&mut t, 60 * COIN).1, 20 * COIN, "40 left of demurrage, 20 minted");
    assert_eq!(pay(&mut t, 10 * COIN).1, 10 * COIN, "demurrage is spent");
    // Later demurrage is drawn before any further entitlement.
    t.credit_demurrage(50 * COIN);
    assert_eq!(pay(&mut t, 70 * COIN).1, 20 * COIN);
    assert_eq!(t.minted, 50 * COIN);
    assert_eq!(t.outflow - t.minted, 150 * COIN, "outflow - minted is exactly the demurrage drawn");
}

/// The one invariant predicate names every clause, including demurrage over-drawn, which `minted <= deposit_in` alone misses.
#[test]
fn the_entitlement_predicate_names_each_broken_clause() {
    let mut t = funded(0, 100 * COIN);
    assert_eq!(pay(&mut t, 150 * COIN), (150 * COIN, 50 * COIN));
    assert_eq!(t.entitlement_violation(24), None);
    let mut over = t.clone();
    over.minted = 0; // 150 charged to 100 of demurrage
    assert_eq!(over.entitlement_violation(24), Some("mint: more charged to demurrage than collected"));
    assert!(!over.mint_within_entitlement(24));
    let mut above = t.clone();
    above.minted = above.outflow + 1;
    assert_eq!(above.entitlement_violation(24), Some("mint: minted exceeds outflow"));
    assert_eq!(t.entitlement_violation(0), Some("mint: minted exceeds the accrued entitlement"), "nothing accrues at epoch 0");
    let mut big = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    big.demurrage_in = u128::MAX; // `inflow` would overflow; the predicate never adds
    assert_eq!(big.entitlement_violation(24), None);
}

#[test]
fn contradictory_counters_are_refused() {
    assert!(mint_at_payout(10, 5, 6, 1).is_err(), "minted > outflow");
    assert!(mint_at_payout(1, 5, 0, 1).is_err(), "drawn > collected");
}

#[test]
fn a_hundred_years_of_accrual_in_u128_never_overflows_and_stays_exact() {
    for (zone, annual) in ANNUAL_DEPOSIT.iter().enumerate() {
        let e = 100 * 12;
        assert_eq!(deposit_in(ANNUAL_DEPOSIT[zone], e, 0).unwrap(), 100 * annual);
        let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
        t.open_epoch(e).unwrap();
        let all = deposit_in(ANNUAL_DEPOSIT[zone], e, 0).unwrap();
        t.encumbered_total = all;
        let mut a = Award::new(all, e);
        a.encumbered = all;
        let (due, mint) = t.release_tranche_minting(&mut a, 10_000, e).unwrap();
        assert_eq!((due, mint), (all, all));
        assert!(t.mint_within_entitlement(e));
    }
}

/// The global invariant over a long pseudo-random life: at every step `minted <= deposit_in`, the minted+drawn split sums to
/// `outflow`, and counters never fall.
#[test]
fn minted_never_exceeds_accrued_entitlement_over_any_sequence() {
    let mut seed = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed
    };
    for zone in 0..5 {
        let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
        let mut total_minted = 0u128;
        for epoch in 1..=240u32 {
            t.open_epoch(epoch).unwrap();
            if next() % 3 == 0 {
                t.credit_demurrage(u128::from(next() % 5_000) * COIN / 10);
            }
            let avail = t.available(epoch);
            let want = u128::from(next() % 10_000) * avail / 10_000;
            if want > 0 {
                let mut a = Award::new(want, epoch + 6);
                if t.claim(&mut a, epoch).is_ok() {
                    let before = (t.outflow, t.minted);
                    let (due, mint) = t.release_tranche_minting(&mut a, 10_000, epoch).unwrap();
                    assert!(mint <= due);
                    assert_eq!(t.outflow - before.0, due);
                    assert_eq!(t.minted - before.1, mint);
                    total_minted += mint;
                }
            }
            assert!(t.mint_within_entitlement(epoch), "zone {zone} epoch {epoch}");
            assert!(t.minted <= deposit_in(ANNUAL_DEPOSIT[zone], epoch, 0).unwrap());
            assert!(t.outflow - t.minted <= t.demurrage_in, "drawn never exceeds collected");
            assert_eq!(t.minted, total_minted);
        }
    }
}

/// `economy.md` §5, §7, §8: the city column is a CEILING of the roster's yearly total, reached only if every city pays out
/// everything. Mint every roster city's whole entitlement at years 1/10/100 and match the document's figures.
#[test]
fn simulated_totals_reconcile_with_economy_md() {
    // Story 1.24 (D-809 item 7): every city's rate is its own frozen `agc_per_year` (the LAST field; names carry commas), not a
    // zone's ladder amount. Group the cities by rate, so the minting path below runs once per distinct rate.
    let mut by_rate: std::collections::BTreeMap<u128, u128> = std::collections::BTreeMap::new();
    let mut per_year: u128 = 0;
    let mut cities = 0usize;
    for line in ROSTER.lines().skip(1) {
        let rate = line.rsplit(',').next().unwrap().trim().parse::<u128>().unwrap() * COIN;
        *by_rate.entry(rate).or_default() += 1;
        per_year += rate;
        cities += 1;
    }
    assert_eq!(cities, CITY_COUNT);
    assert_eq!(per_year, 236_732_605 * COIN, "mechanisms.md §2: at most 236,732,605 AGC a year");
    assert_eq!(per_year, CITY_ACCRUAL_CEILING);
    assert_eq!(by_rate.values().sum::<u128>(), CITY_COUNT as u128);
    // Every city paying out everything, through the minting path, for 1, 10 and 100 years: the roster total is the sum of
    // what that path actually minted, per distinct rate, times the number of cities at that rate.
    let mut simulated = [0u128; 3];
    for (&rate, &count) in &by_rate {
        for (slot, years) in [1u32, 10, 100].into_iter().enumerate() {
            let e = years * 12;
            let all = deposit_in(rate, e, 0).unwrap();
            let mut t = Treasury::new(rate, 0);
            t.encumbered_total = all;
            let mut a = Award::new(all, e);
            a.encumbered = all;
            t.open_epoch(e).unwrap(); // DW-142: a release is bound to the open block's epoch
            let (_, mint) = t.release_tranche_minting(&mut a, 10_000, e).unwrap();
            assert_eq!(mint, all);
            assert_eq!(t.minted, mint);
            simulated[slot] += count * t.minted;
        }
    }
    assert_eq!(simulated[0], per_year, "year 1: the minting path agrees with the roster's annual total");
    assert_eq!(simulated[0], 236_732_605 * COIN, "0.24B AGC in year 1, exactly");
    assert_eq!(simulated[1], 2_367_326_050 * COIN, "2.37B AGC after 10 years, exactly");
    assert_eq!(simulated[2], 23_673_260_500 * COIN, "23.67B AGC after 100 years (23,673.26M), exactly");
}

/// D-69/D-76: a city mint never enters `already_generated_coins`. The block reward is a function of the BLOCK-REWARD stream
/// alone, so replaying it with and without city mints interleaved is byte-identical. `mint_at_payout` takes no `generated`.
#[test]
fn the_block_reward_is_byte_identical_with_and_without_city_mints() {
    let blocks = 5 * BLOCKS_PER_YEAR;
    let mut plain = 0u128;
    let mut with_mints = 0u128;
    let mut city_minted = 0u128;
    let mut t = funded(0, 0);
    let mut hash_plain = 0u128;
    let mut hash_mints = 0u128;
    for h in 1..=blocks {
        let r = block_reward(plain);
        plain += r;
        hash_plain = hash_plain.wrapping_mul(31).wrapping_add(r);

        let r2 = block_reward(with_mints);
        with_mints += r2;
        hash_mints = hash_mints.wrapping_mul(31).wrapping_add(r2);
        if h % 50_000 == 0 {
            // a city pays out: the mint goes to `city_minted`, never to `with_mints`.
            let amount = t.cap_for(t.available(24), 24).min(1_000 * COIN);
            let mut a = Award::new(amount, 200);
            if t.claim(&mut a, 24).is_ok() {
                let (_, mint) = t.release_tranche_minting(&mut a, 10_000, 24).unwrap();
                city_minted += mint;
            }
        }
    }
    assert!(city_minted > 0, "the test really did mint");
    assert_eq!(plain, with_mints);
    assert_eq!(hash_plain, hash_mints);
}

// ── Story 2.18 (D-128, `mechanisms.md` §5 item 9): the fee a city's treasury pays for a Mechanism 3 item ───────────────

#[test]
fn a_fee_is_drawn_from_demurrage_first_counts_against_the_cap_and_lowers_available() {
    let mut t = funded(0, 300 * COIN);
    let (cap, avail) = (t.epoch_cap, t.available(24));
    assert_eq!(t.charge_fee(50 * COIN, 24), Ok(0), "covered by collected demurrage: nothing minted");
    assert_eq!((t.outflow, t.minted, t.claimed_in_epoch), (50 * COIN, 0, 50 * COIN));
    assert_eq!(t.available(24), avail - 50 * COIN, "a fee is paid out of the treasury: available falls by it");
    assert_eq!(t.epoch_cap, cap, "the cap is frozen for the epoch");
    // Past the demurrage the zone entitlement covers it, and that part is MINTED, like a release's.
    let mut t = funded(0, 10 * COIN);
    assert_eq!(t.charge_fee(15 * COIN, 24), Ok(5 * COIN), "10 from collected demurrage, 5 from the entitlement");
    assert_eq!((t.outflow, t.minted), (15 * COIN, 5 * COIN));
    assert!(t.entitlement_violation(24).is_none());
}

#[test]
fn a_fee_over_available_or_over_the_cap_is_refused_and_changes_nothing() {
    // R-14: a treasury with 100 base units of inflow cannot pay a fee of 101, even where the cap would allow it.
    let mut t = Treasury::new(ANNUAL_DEPOSIT[4], 0);
    t.demurrage_in = 100;
    t.open_epoch(0).unwrap();
    t.epoch_cap = u128::MAX / 2;
    let before = (t.outflow, t.minted, t.claimed_in_epoch);
    assert!(t.charge_fee(101, 0).is_err());
    assert_eq!((t.outflow, t.minted, t.claimed_in_epoch), before);
    // §5.2a: a fee shares the cumulative cap with claims.
    let mut t = funded(0, 1_000_000 * COIN);
    let cap = t.epoch_cap;
    assert!(t.charge_fee(cap + 1, 24).is_err(), "over the cap");
    assert_eq!(t.claimed_in_epoch, 0);
    let mut a = Award::new(cap - 10, 100);
    t.claim(&mut a, 24).unwrap();
    assert!(t.charge_fee(11, 24).is_err(), "claim + fee over the cap");
    assert_eq!(t.charge_fee(10, 24), Ok(0), "exactly the cap");
    assert_eq!(t.claimed_in_epoch, cap);
    // An epoch that was never opened is refused.
    assert!(Treasury::new(ANNUAL_DEPOSIT[0], 0).charge_fee(1, 0).is_err());
    // A zero fee is a no-op.
    assert_eq!(Treasury::new(ANNUAL_DEPOSIT[0], 0).charge_fee(0, 0), Ok(0));
}

#[test]
fn fees_never_push_minted_past_the_accrued_entitlement() {
    let mut t = funded(4, 0);
    let mut spent = 0u128;
    loop {
        if t.charge_fee(7 * COIN, 24).is_err() {
            break;
        }
        spent += 7 * COIN;
        assert!(t.mint_within_entitlement(24));
        assert_eq!(t.outflow, spent);
    }
    assert!(spent > 0 && spent <= t.epoch_cap, "the cap stopped it");
}

// ── Story 9.11 (D-205), as replaced by D-209: the cap is a plain 10 % of available at every epoch; a sync's and a release's fee leave the cap ──

#[test]
fn the_cap_is_a_plain_ten_percent_on_both_sides_of_a_term_boundary() {
    use phase1_math::{ANNUAL_DEPOSIT, DECISION_TERM_EPOCHS as T};
    let t = Treasury::new(ANNUAL_DEPOSIT[4], 0);
    let month = ANNUAL_DEPOSIT[4] / 12;
    assert_eq!(t.cap_for(month, 1), month * 10 / 100, "a young Z5 city commits a tenth of what it holds (D-209)");
    for e in [T - 1, T, T + 1, 10 * T] {
        assert_eq!(t.cap_for(0, e), 0, "epoch {e}");
        assert_eq!(t.cap_for(1_000 * COIN, e), 100 * COIN, "epoch {e}");
    }
}

#[test]
fn a_claim_above_the_cap_is_refused_across_a_term_boundary() {
    use phase1_math::DECISION_TERM_EPOCHS as T;
    for e in [T - 1, T, T + 1] {
        let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
        t.demurrage_in = 6_000_000 * COIN;
        t.open_epoch(e).unwrap();
        let cap = t.epoch_cap;
        let mut a = Award::new(cap + 1, e + 1_000);
        assert!(t.claim(&mut a, e).is_err(), "epoch {e}: above the cap");
        let mut ok = Award::new(cap, e + 1_000);
        t.claim(&mut ok, e).unwrap();
    }
}

#[test]
fn a_sync_or_release_fee_is_outside_the_cap_but_not_outside_r14() {
    let mut t = funded(0, 1_000_000 * COIN);
    let cap = t.epoch_cap;
    let mut a = Award::new(cap, 100);
    t.claim(&mut a, 24).unwrap();
    // DW-525's old behaviour, pinned: an award fee (and a cancellation's) at the full cap is refused.
    assert!(t.charge_fee(1, 24).is_err(), "an award's fee still counts against the cap (a cancel's is uncapped since D-829)");
    // Inverted for a sync / release: it goes through, moves outflow, and leaves the cap counter alone.
    let claimed = t.claimed_in_epoch;
    let avail = t.available(24);
    assert_eq!(t.charge_fee_uncapped(7 * COIN, 24), Ok(0));
    assert_eq!(t.claimed_in_epoch, claimed);
    assert_eq!(t.available(24), avail - 7 * COIN);
    // R-14 still bounds it, and nothing changes on refusal.
    let before = (t.outflow, t.minted, t.claimed_in_epoch);
    assert!(t.charge_fee_uncapped(t.available(24) + 1, 24).is_err());
    assert_eq!((t.outflow, t.minted, t.claimed_in_epoch), before);
    assert!(Treasury::new(ANNUAL_DEPOSIT[0], 0).charge_fee_uncapped(1, 0).is_err(), "an unopened epoch is refused");
    assert_eq!(Treasury::new(ANNUAL_DEPOSIT[0], 0).charge_fee_uncapped(0, 0), Ok(0));
}
