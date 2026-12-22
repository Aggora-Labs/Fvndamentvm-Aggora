//! Story 2.3 — the block reward and fees (`docs/economy.md` §2–§4, `AGENTS.md`, D-10/D-11/D-13).
//! Every test here corresponds to a claim in `economy.md` or `AGENTS.md`.
//! ⛔ `economy.md` is FINAL (D-13): a failure means the code is wrong, not the test.

use phase1_math::*;

/// `docs/economy.md` §3: *"4,398 AGC"* is the reward's headline, whole-AGC figure at the 60 s target (Story 1.25, D-805; 8,796 at 120 s) — read off the
/// exact atomic-unit value the rule actually mints, never a separately-rounded consensus number.
#[test]
fn block_one_pays_4_398_agc_exactly() {
    let r = block_reward(0);
    assert_eq!(r, 4_398_046_511_103, "block 1's reward, exact atomic units ((2^64 - 1) >> 22)");
    assert_eq!((r + COIN / 2) / COIN, 4_398, "rounded to the nearest whole AGC, economy.md's figure");
}

/// `docs/economy.md` §3, §7, §8: replays the reward block by block for 100 years and checks it
/// against every figure the document gives, both the reward at the start of named years and the
/// exact cumulative total minted by the end of others. Every expected number here was computed
/// independently (not derived from this crate) before being pinned, so a change to `MONEY_SUPPLY`,
/// `EMISSION_SHIFT` or `TAIL_REWARD` is caught here, not waved through.
#[test]
fn reward_replays_100_years_and_matches_economy_md_exactly() {
    // (year, reward at that year's first block, rounded to the nearest whole AGC) — economy.md §3.
    // Story 1.25 (D-805): the 60 s schedule. Each per-block figure is half the 120 s one; each year's total is kept (see
    // `each_year_at_60_s_mints_what_the_120_s_year_did` below for the bound). Recomputed by an independent Python replay.
    const REWARD_AT_YEAR_START: &[(u64, u128)] =
        &[(1, 4_398), (2, 3_880), (5, 2_664), (10, 1_424), (15, 761), (20, 407), (23, 300)];

    // (year, exact atomic units minted by the end of that year) — economy.md §3, §7, §8.
    const CUMULATIVE_AT_YEAR_END: &[(u64, u128)] = &[
        (1, 2_172_641_228_946_628_361),
        (5, 8_588_345_081_919_888_581),
        (10, 13_178_170_373_495_377_157),
        (23, 17_436_413_709_599_642_710),
        (50, 21_693_773_709_599_642_710),
        (100, 29_577_773_709_599_642_710),
    ];

    let mut generated: u128 = 0;
    let mut checked_rewards = 0;
    let mut checked_cumulatives = 0;
    for block in 1..=100 * BLOCKS_PER_YEAR {
        let reward = block_reward(generated);
        if (block - 1) % BLOCKS_PER_YEAR == 0 {
            let year = (block - 1) / BLOCKS_PER_YEAR + 1;
            if let Some(&(_, expected_agc)) = REWARD_AT_YEAR_START.iter().find(|(y, _)| *y == year) {
                let rounded_agc = (reward + COIN / 2) / COIN;
                assert_eq!(rounded_agc, expected_agc, "year {year}'s reward, rounded to the nearest whole AGC");
                checked_rewards += 1;
            }
        }
        generated = generated.checked_add(reward).expect("100 years of AGC's reward never overflows u128");
        if block % BLOCKS_PER_YEAR == 0 {
            let year = block / BLOCKS_PER_YEAR;
            if let Some(&(_, expected_atomic)) = CUMULATIVE_AT_YEAR_END.iter().find(|(y, _)| *y == year) {
                assert_eq!(generated, expected_atomic, "cumulative supply at the end of year {year}");
                checked_cumulatives += 1;
            }
        }
    }
    assert_eq!(checked_rewards, REWARD_AT_YEAR_START.len(), "every year-start reward must have been checked");
    assert_eq!(checked_cumulatives, CUMULATIVE_AT_YEAR_END.len(), "every year-end cumulative must have been checked");
}

/// The story's boundary matrix: the last block still on the decaying curve, and the first whose
/// curve has decayed to (or below) the 600 AGC floor — `economy.md` §3–§4's "the main curve ends
/// in year 23". Both `generated` values were found by an independent block-by-block replay from
/// genesis and pinned here so the transition point itself is a tested claim, not an assumption.
#[test]
fn the_main_curve_ends_and_the_tail_begins_exactly_where_computed() {
    // Story 1.25 (D-805): the 60 s schedule (shift 22, tail 300 AGC); at 120 s these were 17_188_452_712_370_605_359 and 17_188_453_312_370_682_291.
    let last_main_curve_generated: u128 = 17_188_452_609_599_579_742;
    let first_tail_generated: u128 = 17_188_452_909_599_642_710;

    let last_main_curve_reward = block_reward(last_main_curve_generated);
    assert_eq!(last_main_curve_reward, 300_000_062_968);
    assert!(last_main_curve_reward > TAIL_REWARD, "still on the decaying curve, not yet clamped to the floor");

    let first_tail_reward = block_reward(first_tail_generated);
    assert_eq!(first_tail_reward, TAIL_REWARD);
    assert_eq!(first_tail_reward, 300_000_000_000);

    // Continuity: the tail's first block starts exactly where the main curve's last block left off.
    assert_eq!(last_main_curve_generated + last_main_curve_reward, first_tail_generated);
}

/// The story's I/O matrix: "Crossing the floor" and "Past MONEY_SUPPLY" — the floor applies from
/// the moment the curve reaches it, and the subtraction never underflows, however far past
/// `MONEY_SUPPLY` `generated` has climbed (the tail counts forever, `economy.md` §8).
#[test]
fn crossing_the_floor_and_past_money_supply_saturate_without_underflow() {
    assert!(block_reward(MONEY_SUPPLY - 1) >= TAIL_REWARD);
    assert_eq!(block_reward(MONEY_SUPPLY), TAIL_REWARD, "no underflow exactly at the ceiling");
    assert_eq!(block_reward(MONEY_SUPPLY + 1), TAIL_REWARD, "would underflow without saturating_sub");
    assert_eq!(block_reward(MONEY_SUPPLY * 2), TAIL_REWARD);
    assert_eq!(block_reward(u128::MAX), TAIL_REWARD, "the tail continues even at the u128 ceiling");
}

/// D-10/D-11, `economy.md` §4: "the tail continues past `MONEY_SUPPLY`, forever" — sampled far
/// beyond anywhere a real chain will ever reach, to show the rule has no second ceiling hiding
/// past the one the story names.
#[test]
fn the_tail_continues_forever_past_money_supply() {
    for generated in [
        MONEY_SUPPLY,
        MONEY_SUPPLY + 1,
        MONEY_SUPPLY * 2,
        MONEY_SUPPLY * 1_000,
        u128::MAX / 2,
        u128::MAX - 1,
        u128::MAX,
    ] {
        assert_eq!(block_reward(generated), TAIL_REWARD, "generated={generated}");
    }
}

/// D-12, FR8: "assert no path mints a percentage of supply — a test, not a code review note."
///
/// A percentage-of-supply mint would make the reward **rise** as more is minted (or hold at a
/// fraction of ever-larger `generated`). AGC's rule does the opposite everywhere: reward only
/// ever falls, or holds flat at the fixed tail, as `generated` rises — over the entire main curve
/// and on into the tail, sampled across `MONEY_SUPPLY`'s whole range and far past it.
#[test]
fn reward_is_monotonically_non_increasing_never_rising_with_supply() {
    let samples = 20_000u128;
    let step = (MONEY_SUPPLY / samples).max(1);
    let mut generated: u128 = 0;
    let mut prev = block_reward(generated);
    for _ in 0..samples * 3 {
        // Run three times past MONEY_SUPPLY too, deep into the tail.
        generated = generated.saturating_add(step);
        let r = block_reward(generated);
        assert!(
            r <= prev,
            "reward rose from {prev} to {r} as generated grew to {generated} — a percentage-of-supply mint, which \
             D-12 forbids"
        );
        prev = r;
    }
    assert_eq!(prev, TAIL_REWARD, "the walk must have reached the flat tail");
}

/// D-12: the tail specifically is a **fixed** amount, never a percentage — this is what
/// `economy.md` §4 means by *"the tail is a fixed amount, not a percentage"*. Reward in the tail
/// must be identical whether `generated` (a stand-in for "current supply") is just past the curve
/// or a thousand times `MONEY_SUPPLY`.
#[test]
fn the_tail_amount_does_not_scale_with_how_much_has_been_minted() {
    let just_past_curve = block_reward(MONEY_SUPPLY);
    let far_past_curve = block_reward(MONEY_SUPPLY * 1_000);
    let absurdly_far = block_reward(u128::MAX);
    assert_eq!(just_past_curve, far_past_curve);
    assert_eq!(far_past_curve, absurdly_far);
    assert_eq!(just_past_curve, TAIL_REWARD);
}

/// Story 1.9 / D-27: the checkpoint retirement rule's deadline (b), `10 × already_generated ≥ 9 × T`
/// with `T` the main curve's lifetime total (`docs/security/launch-security.md` §A.1), first holds at block
/// 7,650,100 at the 60 s target (epoch 177 of 43,200 blocks, reward 709.8 AGC; Story 1.25, D-805: it was block 3,825,050, epoch 177 of 21,600, at 120 s). Found by an independent block-by-block replay and
/// pinned here so the deadline Story 4.4 implements is a tested claim, not a hand-typed one. Both
/// sides of the comparison are `u128`: `10 × T` does not fit a `u64`.
#[test]
fn the_checkpoint_retirement_deadline_first_holds_at_block_7_650_100() {
    let t: u128 = 17_188_452_909_599_642_710; // the main curve's lifetime total at 60 s (see the test above)
    let mut generated: u128 = 0;
    let mut first = None;
    for block in 1..=8_000_000u64 {
        let reward = block_reward(generated);
        let before = generated;
        generated += reward;
        if 10 * generated >= 9 * t {
            first = Some((block, before, generated, reward));
            break;
        }
    }
    let (block, before, after, reward) = first.expect("the deadline is reached well inside 8,000,000 blocks");
    assert_eq!(block, 7_650_100, "the first block after which 90% of the main curve is minted");
    assert_eq!(before, 15_469_607_578_359_290_594);
    assert_eq!(after, 15_469_608_288_163_943_606);
    assert_eq!(reward, 709_804_653_012, "709.8 AGC");
    assert!(10 * before < 9 * t, "the block before it does not qualify");
    assert!(10 * after >= 9 * t);
    assert_eq!(block / BLOCKS_PER_EPOCH, 177, "epoch 177 (zero-indexed, 43,200 blocks each): the same epoch as at 120 s");
    assert!(block > 24 * BLOCKS_PER_EPOCH, "later than the earliest the median rule (a) can fire, height 1,036,800");
}

/// ⭐ **Story 1.25 (D-805 §3): every YEAR's emission at 60 s is what the 120 s year minted, within a stated bound.**
/// The 60 s rule mints `(MONEY_SUPPLY - generated) >> 22` a block, floored at 300 AGC, 525,600 blocks a year; the 120 s rule minted `>> 21`, floored at
/// 600 AGC, 262,800 blocks a year. They are not identical: two 60 s blocks compound `(1 - 2^-22)^2`, one 120 s block `(1 - 2^-21)`, and the floor rounds twice
/// as often. **The bound, and why it is this size:** each year's emission differs by at most ONE PART PER MILLION of that year's 120 s emission (the measured
/// worst is year 1: 243.1 AGC of 2,172,641,472 AGC, 0.19 ppm; the compounding term is about `N × 2^-44` of the year), and the cumulative supply differs by
/// at most 1,000 AGC at any year's end (measured worst 809.0 AGC; the main curve's total is 402.8 AGC lower at 60 s). The tail starts at the same remaining
/// supply: `300 AGC × 2^22 = 600 AGC × 2^21`. Years 1 to 33: the main curve (ends in year 23) and ten tail years.
#[test]
fn each_year_at_60_s_mints_what_the_120_s_year_did() {
    const OLD_SHIFT: u32 = 21;
    const OLD_TAIL: u128 = 600 * COIN;
    const OLD_BLOCKS_PER_YEAR: u64 = 262_800;
    let old_reward = |g: u128| (MONEY_SUPPLY.saturating_sub(g) >> OLD_SHIFT).max(OLD_TAIL);
    assert_eq!(BLOCKS_PER_YEAR, 2 * OLD_BLOCKS_PER_YEAR, "the 60 s year is two 120 s years of blocks");
    assert_eq!(TAIL_REWARD << EMISSION_SHIFT, OLD_TAIL << OLD_SHIFT, "the tail starts at the same remaining supply");
    assert_eq!(TAIL_REWARD * BLOCKS_PER_YEAR as u128, OLD_TAIL * OLD_BLOCKS_PER_YEAR as u128, "the tail per year is kept: 157,680,000 AGC");
    let (mut g_new, mut g_old) = (0u128, 0u128);
    let mut worst_year = 0u128;
    let mut worst_cumulative = 0u128;
    for year in 1..=33u64 {
        let (start_new, start_old) = (g_new, g_old);
        for _ in 0..BLOCKS_PER_YEAR {
            g_new += block_reward(g_new);
        }
        for _ in 0..OLD_BLOCKS_PER_YEAR {
            g_old += old_reward(g_old);
        }
        let (e_new, e_old) = (g_new - start_new, g_old - start_old);
        let d = e_new.abs_diff(e_old);
        assert!(d * 1_000_000 <= e_old, "year {year}: 60 s minted {e_new}, 120 s minted {e_old}: {d} apart, over one part per million");
        let c = g_new.abs_diff(g_old);
        assert!(c <= 1_000 * COIN, "end of year {year}: cumulative supply {c} apart, over 1,000 AGC");
        worst_year = worst_year.max(d);
        worst_cumulative = worst_cumulative.max(c);
    }
    // The measured worst cases, pinned so a change to the rule is seen even inside the bound.
    assert_eq!(worst_year, 243_110_116_974, "the worst year (year 1): 243.1 AGC");
    assert_eq!(worst_cumulative, 808_973_821_725, "the worst year-end cumulative gap: 809.0 AGC");
}
