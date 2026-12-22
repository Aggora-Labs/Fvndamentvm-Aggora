//! Story 8.2: Mechanism 4's arithmetic (D-66 §§14-20; D-70; D-74). One test per I/O-matrix row, and the
//! conservation property: over ANY sequence of epochs, `sum(credits) + balance == total minted`, exactly.

use phase1_math::foundation::*;
use phase1_math::permutation::{derive_permutation, FOUNDATION_SPILL_CITIES};
use phase1_math::{KTable, CITY_COUNT, COIN, SCALE, STEP_DEN, STEP_NUM};

mod foundation_arithmetic {
use super::*;
const ROSTER: &[u8] = include_bytes!("../../../Resources/city-zone-roster.csv");
const SPILL: u128 = FOUNDATION_SPILL_CITIES as u128;

fn perm() -> Vec<u16> {
    derive_permutation(ROSTER)
}

fn total(c: &[(u16, u128); FOUNDATION_SPILL_CITIES]) -> u128 {
    c.iter().map(|x| x.1).sum()
}

#[test]
fn epoch_zero_mints_before_the_first_decay() {
    let mut s = FoundationState::new();
    assert_eq!(s.mint_if_year_boundary(0), FOUNDATION_MINT);
    assert_eq!(s.balance, 3_000_000 * COIN);
    // settle at epoch 0 on a fresh state: the decay is taken OF the minted 3M, not of 0
    let mut s = FoundationState::new();
    let (owed, _) = s.settle_epoch(&perm(), 0);
    assert_eq!(owed, 3_000_000 * COIN - 3_000_000 * COIN * 995 / 1000);
    assert!(owed > 0);
}

#[test]
fn mints_only_on_multiples_of_twelve() {
    for e in 0u64..1000 {
        let mut s = FoundationState::new();
        let m = s.mint_if_year_boundary(e);
        if e % 12 == 0 {
            assert_eq!((m, s.balance), (FOUNDATION_MINT, FOUNDATION_MINT));
        } else {
            assert_eq!((m, s.balance), (0, 0), "epoch {e}: no partial mint, no accrual");
        }
    }
}

#[test]
fn the_schedule_has_no_calendar() {
    // The only input is the epoch number: two states fed the same epochs agree, whatever "month" they started.
    let p = perm();
    let (mut a, mut b) = (FoundationState::new(), FoundationState::new());
    for e in 0..60 {
        assert_eq!(a.settle_epoch(&p, e), b.settle_epoch(&p, e));
    }
    assert_eq!(a, b);
}

#[test]
fn owed_is_the_minimum_and_balance_falls_by_exactly_what_is_credited() {
    let p = perm();
    for bal in [1u128, 299, 300, 301, 1000, 12_345_678_901, 3_000_000 * COIN, 51_389_932 * COIN + 7] {
        let mut s = FoundationState { balance: bal };
        // epoch 1: no mint
        let (owed, credits) = s.settle_epoch(&p, 1);
        assert_eq!(owed, bal - bal * 995 / 1000);
        let rem = owed % SPILL;
        assert_eq!(total(&credits), owed - rem);
        assert_eq!(s.balance, bal - owed + rem);
    }
}

#[test]
fn remainder_stays_with_the_foundation() {
    let p = perm();
    // owed = 1000 - 995 = 5 ... pick a balance with owed = 301: balance*5/1000 ~ 301 -> 60_200
    let mut s = FoundationState { balance: 60_200 };
    let (owed, credits) = s.settle_epoch(&p, 1);
    assert_eq!(owed, 301);
    assert!(credits.iter().all(|c| c.1 == 1));
    assert_eq!(s.balance, 60_200 - 300);
}

#[test]
fn owed_under_300_credits_nothing() {
    let p = perm();
    let mut s = FoundationState { balance: 1000 }; // owed = 5
    let (owed, credits) = s.settle_epoch(&p, 1);
    assert_eq!(owed, 5);
    assert_eq!(total(&credits), 0);
    assert_eq!(s.balance, 1000, "the whole owed stays");
}

#[test]
fn zero_balance_does_not_underflow() {
    let p = perm();
    let mut s = FoundationState::new();
    let (owed, credits) = s.settle_epoch(&p, 5);
    assert_eq!((owed, total(&credits), s.balance), (0, 0, 0));
}

fn run(epochs: u64) -> (FoundationState, u128, u128) {
    let p = perm();
    let (mut s, mut minted, mut credited) = (FoundationState::new(), 0u128, 0u128);
    for e in 0..epochs {
        if e % 12 == 0 {
            minted += FOUNDATION_MINT;
        }
        let (_, c) = s.settle_epoch(&p, e);
        credited += total(&c);
    }
    (s, minted, credited)
}

#[test]
fn year_one_spill_is_175132_agc() {
    let (s, minted, credited) = run(12);
    assert_eq!(minted, 3_000_000 * COIN);
    // 175,131.579... AGC, which D-66 §3 states rounded to the AGC
    assert_eq!((credited + COIN / 2) / COIN, 175_132);
    assert_eq!(s.balance + credited, minted);
}

#[test]
fn four_hundred_years_converge_to_about_51_389_932_agc() {
    // E-3 (Jean, 1.12 review): the old name said seventeen years; 17 is the time CONSTANT (63%), not the time to fill.
    // This runs 400 years. The balance at year 17 and the years to 95% / 99% are pinned in the tests below.
    // sample the balance at the end of a year (before the next mint), then check the year's spill -> 3M
    let p = perm();
    let (mut s, mut credited_last_year) = (FoundationState::new(), 0u128);
    let years = 400u64; // far past 17 years: the fixed point is reached exactly
    let mut year_end = 0;
    for e in 0..years * 12 {
        if e % 12 == 0 {
            credited_last_year = 0;
        }
        let (_, c) = s.settle_epoch(&p, e);
        credited_last_year += total(&c);
        if e % 12 == 11 {
            year_end = s.balance;
        }
    }
    // balance at the END of a year (before next mint) plus 3M is the "steady-state balance" of D-66 §3
    let steady = (year_end + FOUNDATION_MINT) / COIN;
    assert!((51_389_000..=51_391_000).contains(&steady), "steady state {steady}");
    let spill = credited_last_year / COIN;
    assert!((2_999_990..=3_000_000).contains(&spill), "annual spill {spill}");
}

/// Runs `epochs` epochs from a fresh state; returns (balance after the last, the last 12 epochs' credits).
fn run_epochs(epochs: u64) -> (u128, u128) {
    let p = perm();
    let mut s = FoundationState::new();
    let mut credits = Vec::new();
    for e in 0..epochs {
        let (_, c) = s.settle_epoch(&p, e);
        credits.push(total(&c));
    }
    (s.balance, credits.iter().rev().take(12).sum())
}

/// E-3 (Jean, 1.12 review), `mechanisms.md` §11 T5: the exact figures at epoch 204 (seventeen years, before the year-18 mint).
/// Seventeen years is the time CONSTANT (1/(1 - 0.995^12) = 17.1 years, 63%), so the balance is about two thirds of the way and
/// the year's spill is 1.92M, not 3M. A conformant implementation reproduces these base-unit values exactly.
#[test]
fn epoch_204_balance_and_year_seventeen_spill_are_pinned() {
    let (balance, spill) = run_epochs(204);
    assert_eq!(balance, 30_985_354_734_691_500);
    assert_eq!(spill, 1_920_979_422_852_900);
    // "about 66% of the steady state": (balance after the year-18 mint) / 51,389,932 AGC
    let share = (balance + FOUNDATION_MINT) * 100 / (51_389_932 * COIN);
    assert_eq!(share, 66);
}

/// E-3: 95% of the steady state is first reached in year 49 ("about 50") and 99% about 76 (both DERIVED by Jean's `fnd.py`, now MEASURED here).
#[test]
fn ninety_five_percent_at_about_fifty_years_and_ninety_nine_at_about_seventy_six() {
    let share_at = |years: u64| {
        let (balance, _) = run_epochs(years * 12);
        (balance + FOUNDATION_MINT) * 10_000 / (51_389_932 * COIN)
    };
    assert!(share_at(48) < 9_500 && share_at(49) >= 9_500, "95% is first reached at year 49 (\"about 50\")");
    assert!(share_at(75) < 9_900 && share_at(76) >= 9_900, "99% is first reached at year 76");
}

#[test]
fn a_lap_credits_every_city_exactly_once() {
    // 28,414 / 300 = 94 + 107/150 epochs: 94 whole epochs from `start` plus the first 214 positions of epoch start + 94
    let p = perm();
    for start in [0u64, 7, 94, 1000] {
        let mut seen = vec![0u32; CITY_COUNT];
        for e in start..start + 94 {
            for c in phase1_math::permutation::cities_for_epoch(&p, e) {
                seen[c as usize] += 1;
            }
        }
        // the 94-epoch walks from `start` leave a 214-position tail beginning where epoch start+94 begins
        for c in phase1_math::permutation::cities_for_epoch(&p, start + 94).iter().take(214) {
            seen[*c as usize] += 1;
        }
        // 94 epochs from an arbitrary start cover 28,200 + 214 = 28,414 consecutive positions, each once
        assert!(seen.iter().all(|&n| n == 1), "start {start}");
    }
}

#[test]
fn one_cycle_of_14207_epochs_credits_every_city_exactly_150_times() {
    // gcd(28,414, 300) = 2, so the walk returns to position 0 after 28,414 / 2 = 14,207 epochs = 150 laps
    let p = perm();
    let mut seen = vec![0u32; CITY_COUNT];
    for e in 0..14_207u64 {
        for c in phase1_math::permutation::cities_for_epoch(&p, e) {
            seen[c as usize] += 1;
        }
    }
    assert!(seen.iter().all(|&n| n == 150));
    // and the walk returns to position 0
    assert_eq!(phase1_math::permutation::positions_for_epoch(14_207)[0], 0);
}

#[test]
fn conservation_over_any_sequence_of_epochs() {
    // property: for many pseudo-random (non-contiguous, repeated, skipped) epoch sequences and starting balances,
    // credits + balance == minted + initial balance. A small xorshift keeps the suite dependency-free.
    let p = perm();
    let mut x = 0x9E3779B97F4A7C15u64;
    let mut next = move || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        x
    };
    for _ in 0..200 {
        let initial = (next() % (10_000_000 * COIN as u64)) as u128;
        let mut s = FoundationState { balance: initial };
        let (mut minted, mut credited) = (0u128, 0u128);
        let mut e = next() % 5000;
        for _ in 0..(next() % 80) {
            e += next() % 30; // may repeat an epoch (step 0) or skip many
            if e % 12 == 0 {
                minted += FOUNDATION_MINT;
            }
            let (owed, c) = s.settle_epoch(&p, e);
            assert!(total(&c) <= owed);
            credited += total(&c);
            assert_eq!(credited + s.balance, initial + minted, "value created or lost at epoch {e}");
        }
    }
}

#[test]
fn settled_credits_cover_every_city_once_per_lap_and_150_times_in_14207_epochs() {
    // the same lap rows, observed on settle_epoch's own credits (not only on cities_for_epoch)
    let p = perm();
    let mut s = FoundationState::new();
    let mut seen = vec![0u32; CITY_COUNT];
    for e in 0..14_207u64 {
        let (_, c) = s.settle_epoch(&p, e);
        for (city, _) in c.iter() {
            seen[*city as usize] += 1;
        }
        if e == 93 {
            // 94 epochs = 28,200 positions: no city twice yet
            assert!(seen.iter().all(|&n| n <= 1));
        }
        if e == 94 {
            // epoch 94 wraps: 214 positions to the end of the lap, then 86 from position 0 again
            assert_eq!(seen.iter().filter(|&&n| n == 2).count(), 86);
        }
    }
    assert!(seen.iter().all(|&n| n == 150));
}

#[test]
fn long_run_conservation_is_exact() {
    let (s, minted, credited) = run(14_207);
    assert_eq!(credited + s.balance, minted);
}

#[test]
fn the_rate_is_the_k_tables_one_step_factor() {
    // The foundation's rate is STEP_NUM/STEP_DEN, the very constants k_stepwise and KTable are built from.
    let k1 = KTable::frozen().k(1);
    assert_eq!(k1, SCALE * STEP_NUM / STEP_DEN);
    // Lock-step with the frozen file: entry 1 of k_table.bin
    let file = include_bytes!("../k_table.bin");
    assert_eq!(u128::from_le_bytes(file[16..32].try_into().unwrap()), k1);
    // one unit at scale kept for one epoch is exactly k(1): the same STEP_NUM / STEP_DEN, floored once
    let s = FoundationState { balance: SCALE };
    assert_eq!(SCALE - s.owed_now(), k1);
    // ⚠️ but §6.3 floors balance * 995 / 1000 directly, NOT balance * k(1) / 2^64: at 2 * SCALE they differ by one
    // base unit, and §11's T3 fixes §6.3's form. Pinned so nobody "simplifies" owed_now to owed(balance, k(1)).
    let s = FoundationState { balance: 2 * SCALE };
    assert_eq!(2 * SCALE - s.owed_now(), 2 * SCALE * STEP_NUM / STEP_DEN);
    assert_eq!(2 * SCALE - s.owed_now(), 2 * k1 + 1); // balance * k(1) / 2^64 would keep 2 * k1
    let a = 3_000_000 * COIN;
    assert_eq!(FoundationState { balance: a }.owed_now() + 1, phase1_math::owed(a, k1));
}

#[test]
fn t3_three_million_owes_15000_and_pays_50_each_with_no_remainder() {
    // docs/mechanisms.md §11 T3
    let mut s = FoundationState { balance: 3_000_000 * COIN };
    let (owed, credits) = s.settle_epoch(&perm(), 1);
    assert_eq!(owed, 15_000 * COIN);
    assert!(credits.iter().all(|c| c.1 == 50 * COIN));
    assert_eq!(s.balance, 3_000_000 * COIN - 15_000 * COIN);
}

#[test]
fn t6_owed_299_credits_nothing_and_retains_all_299() {
    // docs/mechanisms.md §11 T6: balance 59_800 -> floor(59_800 * 995 / 1000) = 59_501, owed = 299
    let mut s = FoundationState { balance: 59_800 };
    let (owed, credits) = s.settle_epoch(&perm(), 1);
    assert_eq!(owed, 299);
    assert_eq!(total(&credits), 0);
    assert_eq!(s.balance, 59_800);
}

#[test]
fn settle_epoch_credits_exactly_the_frozen_walks_cities_in_order() {
    // the city ids, not only how often they occur: a shifted or identity walk keeps the lap counts but fails here
    let p = perm();
    let mut s = FoundationState::new();
    for e in [0u64, 1, 95, 2_377, 14_207, 4_093] {
        let (_, c) = s.settle_epoch(&p, e);
        let expected = phase1_math::permutation::cities_for_epoch(&p, e);
        assert_eq!(c.map(|x| x.0), expected, "epoch {e}");
        let pos = phase1_math::permutation::positions_for_epoch(e);
        assert!(c.iter().zip(pos).all(|(x, q)| x.0 == p[q]), "epoch {e}");
    }
}
}
