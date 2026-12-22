//! Story 8.6 (D-66 §15, D-69, D-70): supply accounting for the Foundation's UNCONDITIONAL mint.
//! The Foundation is a THIRD issuance stream beside the block reward and Mechanism 1's zone deposits.

use phase1_math::foundation::*;
use phase1_math::permutation::derive_permutation;
use phase1_math::*;

const ROSTER: &[u8] = include_bytes!("../../../Resources/city-zone-roster.csv");

/// The block-reward curve's exact cumulative emission at the end of each year, copied from the independently pinned table in
/// `tests/emission.rs` (`CUMULATIVE_AT_YEAR_END`; economy.md §7). Not re-derived here.
const PINNED_EMISSION_AT_YEAR_END: &[(u64, u128)] = &[
    // Story 1.25 (D-805): the 60 s schedule (tests/emission.rs pins the same figures; the 120 s ones were 2_172_641_472_056_745_335, ...).
    (1, 2_172_641_228_946_628_361),
    (5, 8_588_345_081_919_888_581),
    (10, 13_178_170_373_495_377_157),
    (23, 17_436_413_709_599_642_710),
];

/// The reported cumulative issuance equals 3,000,000 x year boundaries crossed, exactly, and it matches what an independent run
/// of the settle loop actually minted (read off the state's balance movement: after - before + credited), however much the
/// balance has decayed meanwhile.
#[test]
fn foundation_cumulative_issuance_is_exactly_the_mint_times_boundaries_crossed() {
    let perm = derive_permutation(ROSTER);
    let mut state = FoundationState::new();
    let mut minted: u128 = 0;
    for epoch in 0..(12 * 40 + 5u64) {
        let before = state.balance;
        let (_, credits) = state.settle_epoch(&perm, epoch);
        minted += state.balance + credits.iter().map(|c| c.1).sum::<u128>() - before;
        assert_eq!(cumulative_issuance(epoch), minted, "epoch {epoch}");
        let boundaries_crossed = u128::from(epoch / EPOCHS_PER_YEAR) + 1;
        assert_eq!(minted, boundaries_crossed * 3_000_000 * COIN, "epoch {epoch}");
    }
}

/// D-70: total issuance after N years = block emission + city mints + N x 3,000,000. The N x 3M side is a literal.
#[test]
fn foundation_total_issuance_after_n_years_adds_n_times_the_mint() {
    let city_mints: u128 = 123_456 * COIN; // any fixed figure
    let literal_n_times_3m: &[(u64, u128)] = &[
        (1, 3_000_000_000_000_000),
        (5, 15_000_000_000_000_000),
        (10, 30_000_000_000_000_000),
        (23, 69_000_000_000_000_000),
    ];
    assert_eq!(PINNED_EMISSION_AT_YEAR_END.len(), literal_n_times_3m.len(), "zip must not drop a row");
    for ((years, emission), (ly, literal)) in PINNED_EMISSION_AT_YEAR_END.iter().zip(literal_n_times_3m) {
        assert_eq!(years, ly);
        let last_epoch = years * EPOCHS_PER_YEAR - 1; // N year boundaries crossed: epochs 0, 12, ..., 12(N-1)
        let total = emission + city_mints + cumulative_issuance(last_epoch);
        assert_eq!(total, emission + city_mints + literal, "{years} years");
        assert_eq!(*literal, u128::from(*years) * 3_000_000 * COIN);
    }
}

/// D-69, R-23: one year of blocks, `generated` fed ONLY by `block_reward`, while the Foundation settles every epoch in the same
/// loop. The final `generated` is the pinned year-1 literal, and the Foundation did mint. ⚠️ Honestly: this crate has no wiring
/// between the two, so this shows the model's curve is independent of the Foundation; the REAL pin is the node test
/// `block_reward_identical_without_foundation` (`agc_state/tests.rs`), which runs it through the chain state.
#[test]
fn foundation_block_reward_is_identical_with_and_without_the_foundation() {
    let perm = derive_permutation(ROSTER);
    let mut state = FoundationState::new();
    let mut generated: u128 = 0;
    let mut minted: u128 = 0;
    for block in 0..BLOCKS_PER_YEAR {
        if block % BLOCKS_PER_EPOCH == 0 {
            let epoch = block / BLOCKS_PER_EPOCH;
            state.settle_epoch(&perm, epoch);
            if epoch % EPOCHS_PER_YEAR == 0 {
                minted += FOUNDATION_MINT;
            }
        }
        generated += block_reward(generated);
    }
    assert_eq!(generated, PINNED_EMISSION_AT_YEAR_END[0].1, "year 1's pinned emission, unmoved by the Foundation");
    // BLOCKS_PER_YEAR (525,600 at 60 s; 262,800 at 120 s) passes epoch 12 (block 518,400; 259,200 at 120 s), so this block-reward "year" sees TWO Foundation mints
    // (epochs 0 and 12): the two year clocks differ (DW-192), and neither mint moved `generated`.
    assert_eq!(minted, 2 * FOUNDATION_MINT, "two Foundation mints inside one BLOCKS_PER_YEAR");
    assert!(state.balance > 0, "the Foundation held coins throughout");
}

/// Total issuance exceeds `MONEY_SUPPLY` BY DESIGN. MONEY_SUPPLY = u64::MAX = 18,446,744,073,709,551,615 atomic units; the mint
/// is 3e15 a year, so the Foundation ALONE passes it in year 6,149 (6,148 x 3e15 = 1.8444e19 is below, 6,149 x 3e15 = 1.8447e19 above).
#[test]
fn foundation_total_issuance_exceeds_money_supply_by_design() {
    let last_epoch_of_year = |n: u64| n * EPOCHS_PER_YEAR - 1;
    assert!(cumulative_issuance(last_epoch_of_year(6_148)) < MONEY_SUPPLY);
    assert!(cumulative_issuance(last_epoch_of_year(6_149)) > MONEY_SUPPLY);
    assert_eq!(block_reward(MONEY_SUPPLY), TAIL_REWARD, "the curve itself is past its ceiling at exactly the tail");
}

/// A Foundation that never spends: the 3M still EXISTS, it decays outward to cities and does not vanish. Minted == held +
/// credited to cities, exactly, and the issuance (a RATE of 3M a year) never falls.
#[test]
fn foundation_never_spending_still_issues_a_rate_and_the_decay_reaches_cities() {
    let perm = derive_permutation(ROSTER);
    let mut state = FoundationState::new();
    let mut credited: u128 = 0;
    let mut last = 0u128;
    for epoch in 0..(12 * 60u64) {
        let (_, credits) = state.settle_epoch(&perm, epoch);
        credited += credits.iter().map(|c| c.1).sum::<u128>();
        let issued = cumulative_issuance(epoch);
        assert_eq!(state.balance + credited, issued, "epoch {epoch}: nothing vanishes");
        assert!(issued >= last);
        last = issued;
    }
    assert_eq!(FOUNDATION_MINT, 3_000_000 * COIN);
    assert_eq!(cumulative_issuance(12 * 60 - 1) - cumulative_issuance(12 * 59 - 1), FOUNDATION_MINT);
    assert!(credited > state.balance, "after 60 years most of it has reached the cities");
}
