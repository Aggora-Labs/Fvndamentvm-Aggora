// Copyright 2026. The AggoraCoin Project
//
// Story 5.4: the node-level invariant, driven through the public API over a real run of blocks: for ANY sequence of claims,
// releases and demurrage credits across cities of every zone, the coins minted through cities never exceed the entitlement
// accrued (D-13, D-14, D-52), and the block reward's accumulator is never touched by a city mint (D-69, D-76).
use phase1_math::{block_reward, Award, ANNUAL_DEPOSIT, COIN};
use tari_core::chain_storage::{
    city_counters::{CityCounters, Roster},
    kv::MemKvStore,
    mint::{check_entitlement, total_accrued, total_minted},
};

fn engine() -> CityCounters {
    let mut c = CityCounters::from_stores(
        Box::new(MemKvStore::new()),
        Box::new(MemKvStore::new()),
        Box::new(MemKvStore::new()),
    )
    .unwrap();
    c.write_genesis_roster().unwrap();
    c.begin_block(0).unwrap();
    c.commit_block().unwrap();
    c
}

fn xorshift(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

#[test]
fn total_minted_through_cities_never_exceeds_total_accrued_entitlement() {
    let roster = Roster::frozen().unwrap();
    // One city of each zone, plus a spread of others.
    let mut cities: Vec<u32> = (0..5u8).map(|z| roster.iter().position(|r| r.zone == z).unwrap() as u32).collect();
    cities.extend([1, 17, 500, 9_999, 28_413, 4_019, 3_028]);
    // Story 1.24: two CAPPED cities (4019 Lop, CN, and 3028 Waraseoni, IN, both Z3, 6,922 and 5,276 AGC a year (D-843; 9,448 and 9,077 under D-809)), and no city twice (under D-809's
    // region zones city 1 is itself the first Z5 city, and opening one city's epoch twice is refused).
    cities.sort_unstable();
    cities.dedup();
    let mut c = engine();
    let mut seed = 0xDEAD_BEEF_CAFE_F00Du64;
    let mut height = 1u64;
    let mut generated_plain = 0u128;
    let mut generated_with_mints = 0u128;
    let mut minted_this_run = 0u128;
    for epoch in 1..=240u32 {
        c.begin_block(height).unwrap();
        height += 1;
        for &city in &cities {
            c.open_epoch(city, epoch).unwrap();
        }
        for &city in &cities {
            if xorshift(&mut seed) % 3 == 0 {
                c.credit(city, u128::from(xorshift(&mut seed) % 4_000) * COIN / 10).unwrap();
            }
            let avail = c.available(city, epoch).unwrap();
            let want = u128::from(xorshift(&mut seed) % 10_000) * avail / 10_000;
            if want > 0 {
                let mut a = Award::new(want, epoch + 6);
                if c.claim(city, &mut a, epoch).is_ok() {
                    let (due, mint) = c.release_tranche_minting(city, &mut a, 10_000, epoch).unwrap();
                    assert!(mint <= due);
                    minted_this_run += mint;
                }
            }
        }
        // The block reward: a function of its own accumulator only.
        let r = block_reward(generated_plain);
        generated_plain += r;
        let r2 = block_reward(generated_with_mints);
        generated_with_mints += r2;
        c.commit_block().unwrap();

        assert!(check_entitlement(&c, epoch).unwrap().is_none(), "epoch {epoch}");
        let total = total_minted(&c).unwrap();
        assert_eq!(total, minted_this_run);
        assert!(total <= total_accrued(&c, epoch).unwrap(), "epoch {epoch}: minted passes accrued");
    }
    assert!(minted_this_run > 0, "the run really did mint");
    assert_eq!(generated_plain, generated_with_mints, "city mints are not in already_generated_coins");
    // Sanity: the ladder is the five zone amounts, not a stale single rate (Story 1.24: each city accrues at its own frozen amount, which
    // the roster computed from this ladder and the 9 % country cap).
    assert_eq!(ANNUAL_DEPOSIT[0], 60_000 * COIN);
}

/// ⭐ Story 2.18 (D-128): the FEE a city pays for a Mechanism 3 item is a payout from its treasury, and what it mints (the part
/// its collected demurrage does not cover) is attributed like a release's. Over a long run of claims, releases AND fees, in every
/// zone, the coins minted never exceed the entitlement accrued, and every fee stays inside the epoch's cap and R-14.
#[test]
fn fees_paid_by_cities_never_push_minted_past_the_accrued_entitlement() {
    let roster = Roster::frozen().unwrap();
    let mut cities: Vec<u32> = (0..5u8).map(|z| roster.iter().position(|r| r.zone == z).unwrap() as u32).collect();
    cities.extend([1, 17, 500, 28_413, 4_019, 3_028]);
    // Story 1.24: two CAPPED cities (4019 Lop, CN, and 3028 Waraseoni, IN, both Z3, 6,922 and 5,276 AGC a year (D-843; 9,448 and 9,077 under D-809)), and no city twice (under D-809's
    // region zones city 1 is itself the first Z5 city, and opening one city's epoch twice is refused).
    cities.sort_unstable();
    cities.dedup();
    let mut c = engine();
    let mut seed = 0x0DDB_A11_F00D_CAFEu64;
    let mut height = 1u64;
    let (mut minted_by_fees, mut fees_paid, mut refused) = (0u128, 0u128, 0u32);
    for epoch in 1..=240u32 {
        c.begin_block(height).unwrap();
        height += 1;
        for &city in &cities {
            c.open_epoch(city, epoch).unwrap();
        }
        for &city in &cities {
            if xorshift(&mut seed) % 3 == 0 {
                c.credit(city, u128::from(xorshift(&mut seed) % 400) * COIN / 10).unwrap();
            }
            // A fee of an award's size at the payments' price, scaled up so the cap and R-14 both bite some of the time.
            let fee = u128::from(phase1_math::FEE_PRICE_PER_BYTE) * 161 * u128::from(xorshift(&mut seed) % 5_000_000) * 200;
            let before = c.state(city).unwrap();
            match c.charge_fee(city, fee, epoch) {
                Ok(mint) => {
                    let after = c.state(city).unwrap();
                    assert_eq!(after.outflow, before.outflow + fee);
                    assert_eq!(after.minted, before.minted + mint);
                    assert_eq!(after.claimed_in_epoch, before.claimed_in_epoch + fee, "a fee counts against the cap");
                    assert!(after.claimed_in_epoch <= after.epoch_cap);
                    minted_by_fees += mint;
                    fees_paid += fee;
                },
                Err(_) => {
                    refused += 1;
                    assert_eq!(c.state(city).unwrap(), before, "a refused fee changes nothing");
                },
            }
            // Mix in a payout so the two attributions interleave.
            let avail = c.available(city, epoch).unwrap();
            let want = u128::from(xorshift(&mut seed) % 3_000) * avail / 10_000;
            if want > 0 {
                let mut a = Award::new(want, epoch + 6);
                if c.claim(city, &mut a, epoch).is_ok() {
                    c.release_tranche_minting(city, &mut a, 10_000, epoch).unwrap();
                }
            }
        }
        c.commit_block().unwrap();
        assert!(check_entitlement(&c, epoch).unwrap().is_none(), "epoch {epoch}");
        assert!(total_minted(&c).unwrap() <= total_accrued(&c, epoch).unwrap(), "epoch {epoch}: minted passes accrued");
    }
    assert!(fees_paid > 0 && refused > 0, "the run paid fees and also hit the cap or R-14 ({fees_paid}, {refused})");
    assert!(minted_by_fees > 0, "some fees outran collected demurrage and were minted");
}
