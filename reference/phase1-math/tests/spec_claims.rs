//! Every test here corresponds to a claim in `docs/design.md`.
//! A failure means the spec is wrong, not that the test is.

use phase1_math::*;

// ─────────────────────────────────────────────────────────────────────────
// §4.3 Q-C0 — the table IS the rule. This is the claim option C rests on.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn table_matches_the_stepwise_rule_exhaustively() {
    let n_max = absorbing_epoch();
    let t = KTable::build(n_max);
    for n in 0..=n_max {
        assert_eq!(t.k(n), k_stepwise(n), "table and rule disagree at n={n}");
    }
    // And past the end of the table, where it clamps.
    for n in [n_max + 1, n_max + 100, n_max + 100_000, u32::MAX] {
        assert_eq!(t.k(n), 0, "value past the absorbing epoch must be 0 (n={n})");
        assert_eq!(t.k(n), k_stepwise(n.min(n_max + 1)), "clamp disagrees at n={n}");
    }
}

/// D-6, decided 2026-09-18: **the committed genesis file is the rule.** A changed byte
/// anywhere fails here, naming the first entry that differs.
#[test]
fn the_frozen_file_is_the_rule_at_every_entry() {
    const FILE: &[u8] = include_bytes!("../k_table.bin");
    assert_eq!(FILE.len(), 126_560, "k_table.bin must be 7,910 entries × 16 bytes");
    let t = KTable::from_le_bytes(FILE).expect("k_table.bin parses");
    assert_eq!(t.len(), 7_910);
    let last = (t.len() - 1) as u32;
    assert_eq!(last, absorbing_epoch());
    for n in 0..=last {
        assert_eq!(t.k(n), k_stepwise(n), "k_table.bin differs from the stepwise rule at n={n}");
    }
    assert_eq!(t.k(0), SCALE, "age 0 owes nothing");
    assert_eq!(t.k(last), 0, "the last entry owes everything");
    assert!(t.k(last - 1) > 0, "only the last entry is zero");
    assert_eq!(FILE, KTable::frozen().to_le_bytes().as_slice(), "file must be the generator's output");
    assert!(KTable::from_le_bytes(&FILE[..15]).is_err(), "a partial entry is rejected");
    assert!(KTable::from_le_bytes(&[]).is_err(), "an empty table is rejected");
}

#[test]
fn the_table_is_small_enough_to_freeze() {
    let n_max = absorbing_epoch();
    let t = KTable::build(n_max);
    println!("absorbing epoch     : {n_max} epochs ({} years)", n_max / 12);
    println!("full table          : {} entries, {:.1} KB", t.len(), t.bytes() as f64 / 1024.0);
    let fifty = KTable::build(600);
    println!("50-year table       : {} entries, {:.1} KB", fifty.len(), fifty.bytes() as f64 / 1024.0);
    // Was < 64 KB under the piecewise schedule (2,036 entries, 31.8 KB). The flat rate of
    // 2026-09-18 decays slower, so the table reaches 7,910 entries (123.6 KB). The table is
    // mapping state seeded after deploy, not program bytecode: the real bound is the
    // seeding cost, ~1,804 uc per entry measured (archive/experiments/aleo-upkeep/RESULTS.md) => ~14 credits once.
    assert!(t.bytes() < 256 * 1024, "full table must stay cheap to seed once at launch");
}

#[test]
fn the_upkeep_is_o_of_n_and_here_is_the_worst_case() {
    let n_max = absorbing_epoch();
    let (_, worst) = k_stepwise_counted(n_max + 50);
    println!("worst-case steps for ONE spend under the stepwise rule: {worst}");
    for years in [1u32, 10, 30, 50] {
        let (k, steps) = k_stepwise_counted(years * 12);
        println!(
            "  {years:>2} yr dormant: {steps:>4} steps, retains {:.6}%",
            100.0 * k as f64 / SCALE as f64
        );
    }
    assert_eq!(worst, n_max, "the loop must stop at the absorbing epoch");
    assert!(worst > 1000, "this is the problem §4.3 describes; if it shrank, re-derive");
}

// ─────────────────────────────────────────────────────────────────────────
// §4.1 — WHY a faster method is excluded. The floor does not commute.
// ─────────────────────────────────────────────────────────────────────────

/// Single floor at the end, via exact big-integer arithmetic done in u128-safe pieces.
/// Computed with f64-free exact rationals is impractical here, so we verify the
/// *inequality* direction that matters: regrouping can only lose less, never more.
#[test]
fn stepwise_is_never_greater_than_a_later_floor_and_usually_differs() {
    // Stepwise loses up to 1 unit per step; a single floor loses at most 1 in total.
    // So stepwise <= single-floor, and the gap grows with n. We demonstrate the gap by
    // comparing stepwise against a higher-precision stepwise (extra guard bits), which
    // is the same regrouping argument without needing bignum.
    const GUARD: u32 = 40;
    fn k_hiprec(n: u32) -> u128 {
        // same rule at 2^(64+GUARD) precision, then scaled down once at the end
        let mut f = 1u128 << (64 + GUARD);
        for i in 0..n {
            if f == 0 { return 0; }
            let num = 995u128;
            f = f / 1000 * num + (f % 1000) * num / 1000;
        }
        f >> GUARD
    }
    let mut differed = 0;
    for n in [6u32, 12, 24, 60, 120, 240] {
        let sw = k_stepwise(n);
        let hp = k_hiprec(n);
        assert!(sw <= hp, "stepwise must not exceed the higher-precision value at n={n}");
        if sw != hp {
            differed += 1;
            println!("n={n:>3}: stepwise={sw}  higher-precision={hp}  differ by {}", hp - sw);
        }
    }
    assert!(
        differed > 0,
        "if precision never changed the result, §4.1's argument against a faster method is wrong"
    );
}

// ─────────────────────────────────────────────────────────────────────────
// §4.1 — the demurrage rule itself
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn owed_is_the_minimum_integer_satisfying_the_rule() {
    let t = KTable::build(absorbing_epoch());
    for &a in &[1u128, 2, 999, 1_000_000_000, u64::MAX as u128] {
        for n in [0u32, 1, 6, 7, 12, 120, 600] {
            let k = t.k(n);
            let o = owed(a, k);
            let lhs = o.checked_mul(SCALE).unwrap();
            let rhs = a.checked_mul(SCALE - k).unwrap();
            assert!(lhs >= rhs, "rule violated: a={a} n={n}");
            if o > 0 {
                let under = (o - 1).checked_mul(SCALE).unwrap();
                assert!(under < rhs, "owed is not MINIMAL: a={a} n={n} — slack is nondeterministic");
            }
        }
    }
}

#[test]
fn a_fresh_coin_owes_nothing_and_a_dead_coin_owes_everything() {
    let t = KTable::build(absorbing_epoch());
    let a = 1_000_000_000u128;
    assert_eq!(owed(a, t.k(0)), 0, "an unaged coin owes nothing");
    assert_eq!(spendable(a, t.k(0)), a);
    let dead = absorbing_epoch();
    assert_eq!(owed(a, t.k(dead)), a, "a fully decayed coin owes its whole face");
    assert_eq!(spendable(a, t.k(dead)), 0);
}

#[test]
fn owed_plus_spendable_is_always_exactly_the_amount() {
    let t = KTable::build(absorbing_epoch());
    for a in [1u128, 7, 100, 12_345, 1_000_000_007, u64::MAX as u128] {
        for n in 0..240u32 {
            let k = t.k(n);
            assert_eq!(owed(a, k) + spendable(a, k), a, "value created or destroyed: a={a} n={n}");
        }
    }
}

#[test]
fn the_rate_is_flat_at_every_age() {
    let t = KTable::build(1200);
    // ⚠️ NOT a ratio test: k(n+1)*1000/k(n) truncates, because each entry is already
    // floored. Check the rule directly.
    for n in 0..1200u32 {
        assert_eq!(t.k(n + 1), t.k(n) * 995 / 1000,
            "every epoch must decay at 995/1000 (step {n}->{})", n + 1);
    }
}

/// A refresh pays `owed` on the notes it spends, then restarts the age; `months` of holding either way.
/// Returns (held, refreshed): what the holder owes holding the whole time vs refreshing every `every` months.
fn held_vs_refreshed(t: &KTable, a: u128, months: u32, every: u32) -> (u128, u128) {
    let held = owed(a, t.k(months));
    let (mut v, mut paid, mut age) = (a, 0u128, 0u32);
    for _ in 0..months {
        age += 1;
        if age == every { let o = owed(v, t.k(age)); paid += o; v -= o; age = 0; }
    }
    paid += owed(v, t.k(age)); // settle the remainder at the end
    (held, paid)
}

/// The cheapest refresh costs one payment's fee, about 775,000 base units at 6,920 B (Jean's E-7, 1.12 review).
const REFRESH_FEE_FLOOR: u128 = 775_000;

/// **The property the flat rate exists for** (`docs/design.md` §4.2, decided 2026-09-18): a holder who self-sends,
/// settling and restarting the age, must never SAVE more than the fee that self-send costs. If this fails, wallets
/// will automate refreshes and the upkeep traffic Phase 1 removed comes back.
/// ⚠️ It is NOT "saves nothing" (E-7): the per-step floor does not commute, so a refresh can save a few base units
/// (see `a_refresh_can_save_a_few_base_units_and_never_more_than_the_fee`). That was the old name's claim, and it was false.
#[test]
fn a_refresh_never_saves_more_than_the_fee_floor() {
    let t = KTable::build(1200);
    for &a in &[1u128, 999, 1_000_000_000, 123_456_789_012_345, u64::MAX as u128] {
        for &months in &[2u32, 6, 7, 12, 24, 120, 600] {
            for &every in &[1u32, 3, 5, 6, 12, 24] {
                if every >= months { continue; }
                let (held, paid) = held_vs_refreshed(&t, a, months, every);
                assert!(held.saturating_sub(paid) < REFRESH_FEE_FLOOR,
                    "refreshing every {every} saved more than a refresh costs: a={a} months={months} held={held} refreshed={paid}");
            }
        }
    }
}

/// E-7 (Jean, 1.12 review), `[MEASURED]`: the pinned counterexamples. The saving is a handful of base units, against a fee
/// of ~775,000 per refresh, so there is no economic exploit; the flat rate's guarantee is the fee floor, not zero.
#[test]
fn a_refresh_can_save_a_few_base_units_and_never_more_than_the_fee() {
    let t = KTable::build(1200);
    for &(a, months, every) in &[(u64::MAX as u128, 60u32, 12u32), (10_000_000_000_000_000_000u128, 60, 24), (2_000_000_000_000_000_000u128, 264, 24)] {
        let (held, paid) = held_vs_refreshed(&t, a, months, every);
        assert_eq!(held - paid, 1, "a={a} months={months} every={every}: the holder saves exactly one base unit");
    }
    // the largest saving found in Jean's grid
    let (held, paid) = held_vs_refreshed(&t, u64::MAX as u128, 600, 12);
    assert!(held > paid && held - paid <= 81 && held - paid < REFRESH_FEE_FLOOR, "saved {}", held - paid);
}

// ─────────────────────────────────────────────────────────────────────────
// §5 — Mechanism 1, and the windfall trap
// ─────────────────────────────────────────────────────────────────────────

/// D-13/D-9: `ANNUAL_DEPOSIT` transcribes `docs/economy.md` §5 exactly — this story does
/// not choose the figures, it copies them.
#[test]
fn annual_deposit_matches_economy_md_zone_table() {
    assert_eq!(
        ANNUAL_DEPOSIT,
        [
            60_000 * COIN, // Z1
            40_000 * COIN, // Z2
            20_000 * COIN, // Z3
            8_000 * COIN,  // Z4
            4_000 * COIN,  // Z5
        ],
        "ANNUAL_DEPOSIT must match docs/economy.md §5 exactly"
    );
}

#[test]
fn a_city_admitted_later_gets_no_windfall() {
    // Z1 (60,000 AGC/yr) divides evenly by 12, so the numbers stay clean here — the
    // windfall trap this test guards against has nothing to do with rounding.
    let founding = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    let latecomer = Treasury::new(ANNUAL_DEPOSIT[0], 96); // joined at year 8
    let now = 120; // year 10
    assert_eq!(founding.inflow(now), 120 * (ANNUAL_DEPOSIT[0] / 12));
    assert_eq!(latecomer.inflow(now), 24 * (ANNUAL_DEPOSIT[0] / 12), "must accrue only since admission");
    // The trap §5.4 names: a latecomer whose admission epoch is written as the default
    // zero is a silent mint.
    let buggy = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    assert!(
        buggy.inflow(now) > latecomer.inflow(now),
        "this is the bug the write-once admission epoch prevents"
    );
}

/// D-14: exact at every whole-year boundary, for all five zones — this holds regardless
/// of whether the zone's annual figure happens to divide evenly by 12, because rounding
/// only ever touches the leftover months within the current year.
#[test]
fn every_zone_is_exact_at_every_whole_year() {
    for zone in 0..5usize {
        for years in [1u32, 2, 5, 10, 23, 100] {
            let epochs = years * 12;
            let got = deposit_in(ANNUAL_DEPOSIT[zone], epochs, 0).unwrap();
            assert_eq!(
                got,
                years as u128 * ANNUAL_DEPOSIT[zone],
                "zone={zone} years={years} must equal the annual figure exactly, with no remainder"
            );
        }
    }
}

/// D-14: within a year, the result is short by less than one base unit of the true
/// (unrounded) accrual, and — because it is always computed fresh from the admission
/// epoch rather than accumulated month by month — that shortfall never grows with time.
#[test]
fn part_year_is_short_by_less_than_one_unit_and_never_accumulates() {
    for zone in 0..5usize {
        let rate = ANNUAL_DEPOSIT[zone];
        for epochs in 1u32..1_200 {
            // exact numerator; deposit_in floors numerator/12
            let numerator = epochs as u128 * rate;
            let got = deposit_in(ANNUAL_DEPOSIT[zone], epochs, 0).unwrap();
            let remainder = numerator - got * 12;
            assert!(
                remainder < 12,
                "zone={zone} epochs={epochs}: floor lost {remainder}/12 of a base unit, which is >= 1"
            );
        }
    }
}

/// D-14's whole point, made concrete: rounding the monthly rate down once and
/// accumulating it loses value forever, versus rounding once from the annual figure.
#[test]
fn monthly_rounding_would_have_lost_value_forever_which_is_why_we_round_once() {
    // Z2 (40,000 AGC/yr) does not divide evenly by 12.
    let zone = 1;
    let rate = ANNUAL_DEPOSIT[zone];
    let naive_monthly_rate = rate / 12; // rounded down once, then reused every month
    for years in [1u32, 10, 50, 100] {
        let epochs = years * 12;
        let naive: u128 = naive_monthly_rate * epochs as u128;
        let correct = deposit_in(ANNUAL_DEPOSIT[zone], epochs, 0).unwrap();
        assert_eq!(correct, years as u128 * rate, "round-once must be exact at whole years");
        assert!(
            naive < correct,
            "a rounded monthly rate must lose value against rounding once (years={years})"
        );
        println!(
            "{years:>3} yr, Z2: monthly-rounded={naive} round-once={correct} lost={}",
            correct - naive
        );
    }
}

/// I/O matrix: "100 years, 1,200 epochs: exact multiple of the annual figure; no `u128`
/// overflow" — checked for every zone, including Z1, the largest rate.
#[test]
fn one_hundred_years_is_exact_and_does_not_overflow_u128() {
    for zone in 0..5usize {
        let got = deposit_in(ANNUAL_DEPOSIT[zone], 1_200, 0).unwrap();
        assert_eq!(got, 100u128 * ANNUAL_DEPOSIT[zone]);
    }
}

/// `docs/mechanisms.md` §11 T31, the capped-city vector (Story 1.24, D-809 items 4 and 7; re-derived by Story 1.26, D-843): an INDIAN Z3 city, whose own
/// frozen amount is 5,276 AGC a year (Rule B's ceiling and the Strong adjustment, not the ladder's 20,000; it was 9,077 under D-809), admitted at 0 and judged at epoch 1, has
/// `deposit_in` = floor(5,276 × COIN / 12) = **439 666 666 666** base units, rounded once. The city is a real roster row (index 3028, Wārāseonī).
#[test]
fn t31_a_capped_indian_z3_city_accrues_its_own_5276_agc_not_its_zones() {
    const ROSTER: &str = include_str!("../../../Resources/city-zone-roster.csv");
    let row = ROSTER.lines().nth(3028 + 1).unwrap();
    assert!(row.starts_with("3028,") && row.ends_with(",IN,21.76184,80.04301,469751,Z3,5276"), "{row}");
    let rate: u128 = row.rsplit(',').next().unwrap().parse::<u128>().unwrap() * COIN;
    assert_eq!(deposit_in(rate, 1, 0).unwrap(), 439_666_666_666);
    assert_eq!(439_666_666_666, 5_276 * COIN / 12);
    assert!(deposit_in(rate, 1, 0).unwrap() < deposit_in(ANNUAL_DEPOSIT[2], 1, 0).unwrap(), "below the uncapped Z3 rate");
    // The published row states the same number.
    const MECHANISMS: &str = include_str!("../../../docs/mechanisms.md");
    let t31 = MECHANISMS.lines().find(|l| l.starts_with("| T31 |")).expect("mechanisms.md section 11 has a T31 row");
    assert!(t31.replace(['\u{00a0}', ' ', ','], "").contains("439666666666"), "{t31}");
}

/// I/O matrix: "Z5, one epoch: 4,000 AGC/yr, smallest rate — check the smallest case."
#[test]
fn z5_smallest_case_one_epoch() {
    let expected = 4_000u128 * COIN / 12; // floor(4,000 * 10^9 / 12)
    assert_eq!(deposit_in(ANNUAL_DEPOSIT[4], 1, 0).unwrap(), expected);
    assert_eq!(expected, 333_333_333_333);
}

/// I/O matrix (Story 1.24 form): `deposit_in` takes the city's own rate, so a zone cannot be out of range; a rate whose accrual
/// would pass 2^128 is a hard error, not a wrapped value the caller could mistake for a real accrual. The ladder has five zones.
#[test]
fn an_overflowing_rate_is_rejected_not_wrapped() {
    assert!(deposit_in(u128::MAX, 12, 0).is_err());
    assert!(zone_amount(5).is_none(), "zone 5 is one past the last valid index (4)");
    assert!(zone_amount(usize::MAX).is_none());
}

/// D-14 through `Treasury`, the surface the node will call: each city accrues at its own
/// zone's rate, counted from its own admission epoch, rounded once — and R-14 refuses a
/// small-zone city what a large-zone city could pay.
#[test]
fn a_treasury_accrues_at_its_own_zone_rate_from_its_own_admission() {
    let admission = 7u32; // not on a year boundary
    for zone in 0..5usize {
        let t = Treasury::new(ANNUAL_DEPOSIT[zone], admission);
        let rate = ANNUAL_DEPOSIT[zone];
        assert_eq!(t.inflow(admission), 0, "zone={zone}: nothing accrues at admission");
        assert_eq!(t.inflow(admission + 12), rate, "zone={zone}: one year is the annual figure");
        for elapsed in 1u32..12 {
            // floor(elapsed × rate / 12), not floor(now × rate / 12) − floor(admission × rate / 12)
            assert_eq!(
                t.inflow(admission + elapsed),
                elapsed as u128 * rate / 12,
                "zone={zone} elapsed={elapsed}"
            );
        }
    }
    // A small-zone city is refused what a large-zone city may commit (its own zone's cap).
    let (mut z1, mut z5) = (opened(0, 12), opened(4, 12));
    let want = z5.epoch_cap + 1;
    assert!(z5.claim(&mut Award::new(want, 100), 12).is_err(), "a Z5 city cannot commit more than its cap");
    assert!(z1.claim(&mut Award::new(want, 100), 12).is_ok(), "the same amount is within a Z1 city's cap");
}

#[test]
fn a_city_cannot_accrue_before_it_existed() {
    let t = Treasury::new(ANNUAL_DEPOSIT[0], 100);
    assert_eq!(t.inflow(50), 0, "negative age must not wrap");
}

// ─────────────────────────────────────────────────────────────────────────
// §5.2 / §6 — the counters, and R-14
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn counters_only_rise_and_r14_holds_under_a_long_random_walk() {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    let mut seed = 0x5EEDu64;
    let mut rng = || { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed };
    let (mut last_in, mut last_out, mut last_e, mut last_d) = (0u128, 0u128, 0u128, 0u128);
    let mut refused = 0;
    // The walk's ranges keep their original proportions to the per-epoch deposit (they
    // were written against an unscaled 876 per epoch): demurrage below 5,000/876 of it,
    // a request below 40,000/876 of it. Scaling both by the same factor keeps the walk
    // exactly as hard as it was, in base units.
    let per_epoch = ANNUAL_DEPOSIT[0] / 12;
    for epoch in 1..4000u32 {
        t.open_epoch(epoch).unwrap();
        if rng() % 3 == 0 { t.credit_demurrage((rng() as u128) % (5_000 * per_epoch / 876)); }
        if rng() % 4 == 0 {
            // Every payout is an award: claim under the cap, then release a tranche.
            let want = 1 + (rng() as u128) % (40_000 * per_epoch / 876);
            let mut a = Award::new(want, epoch + 6);
            match t.claim(&mut a, epoch) {
                Ok(()) => { t.release_tranche(&mut a, 5000, epoch).unwrap(); }
                Err(_) => refused += 1,
            }
        }
        assert!(t.demurrage_in >= last_in, "inflow counter fell");
        assert!(t.outflow >= last_out, "outflow counter fell");
        assert!(t.encumbered_total >= last_e && t.disencumbered_total >= last_d, "WIPF counter fell");
        assert!(t.outflow + t.encumbered_live() <= t.inflow(epoch), "R-14 broken at epoch {epoch}");
        last_in = t.demurrage_in; last_out = t.outflow;
        last_e = t.encumbered_total; last_d = t.disencumbered_total;
    }
    println!("random walk: {refused} claims correctly refused");
    assert!(refused > 0, "the test never exercised the refusal path");
}

// ─────────────────────────────────────────────────────────────────────────
// §6.5 — the drawdown
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn four_tranches_pay_exactly_the_total_with_no_dust() {
    // Totals chosen to be hostile to 25% splits.
    for total in [1u128, 3, 7, 999, 10_001, 1_000_003, 123_456_789, u64::MAX as u128] {
        let mut a = Award::new(total, u32::MAX);
        let mut sum = 0;
        for bps in [2500u16, 5000, 7500, 10000] {
            sum += a.advance(bps, 1).expect("milestone should be accepted");
        }
        assert_eq!(sum, total, "dust left behind for total={total}");
        assert_eq!(a.released, total);
    }
}

#[test]
fn summing_slices_would_have_left_dust_which_is_why_we_do_not() {
    // The bug §6.5 warns about, demonstrated so nobody re-introduces it.
    let total = 10_001u128;
    let naive: u128 = (0..4).map(|_| total * 2500 / 10_000).sum();
    assert_ne!(naive, total, "if this ever passes, the warning in §6.5 can be removed");
    println!("naive slice-summing pays {naive} of {total} — {} lost", total - naive);
}

#[test]
fn progress_ratchets_strictly() {
    let mut a = Award::new(1_000, u32::MAX);
    assert!(a.advance(5000, 1).is_ok());
    assert!(a.advance(5000, 1).is_err(), "a replayed attestation must pay nothing");
    assert!(a.advance(2500, 1).is_err(), "progress must not walk backwards");
    assert!(a.advance(7500, 1).is_ok());
    assert_eq!(a.released, 750);
}

#[test]
fn an_expired_award_pays_nothing() {
    let mut a = Award::new(1_000, 10);
    assert!(a.advance(2500, 11).is_err(), "expiry must be enforced");
}

#[test]
fn an_award_can_never_pay_more_than_its_total() {
    let mut a = Award::new(1_000, u32::MAX);
    for bps in [1u16, 2, 99, 2500, 2501, 9999, 10000] {
        let _ = a.advance(bps, 1);
        assert!(a.released <= a.total, "over-paid at bps={bps}");
    }
    assert!(a.advance(10000, 1).is_err(), "cannot advance past 100%");
    assert_eq!(a.released, 1_000);
}

// ─────────────────────────────────────────────────────────────────────────
// End-to-end: one city, one year, all three mechanisms
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn a_whole_year_for_one_city() {
    let t = KTable::build(absorbing_epoch());
    let mut city = Treasury::new(ANNUAL_DEPOSIT[0], 0); // Z1

    // 500 holders spend a coin that has sat for a year, each choosing this city.
    let amount = 1_000_000_000u128; // 1 AGC at 1e9
    let k = t.k(12);
    let per = owed(amount, k);
    for _ in 0..500 { city.credit_demurrage(per); }

    let epoch = 12;
    let deposit = deposit_in(ANNUAL_DEPOSIT[0], epoch, 0).unwrap();
    println!("after one year, one city holds:");
    println!("  deposit entitlement : {deposit} AGC-units");
    println!("  demurrage received  : {} ({} spends x {})", city.demurrage_in, 500, per);
    println!("  inflow              : {}", city.inflow(epoch));
    println!("  available           : {}", city.available(epoch));

    // It funds one award of a tenth of what it holds, drawn down over the next year.
    let award_total = city.available(epoch) / 10;
    let mut award = Award::new(award_total, epoch + 24);
    city.open_epoch(epoch).unwrap();
    city.claim(&mut award, epoch).expect("a tenth of available is within the cap");
    let mut paid = 0;
    for (i, bps) in [2500u16, 5000, 7500, 10000].iter().enumerate() {
        city.open_epoch(epoch + i as u32 + 1).unwrap(); // DW-142: each release is at the epoch its block opened
        let due = city.release_tranche(&mut award, *bps, epoch + i as u32 + 1).unwrap();
        paid += due;
    }
    assert_eq!(paid, award_total, "the resident was paid exactly the award");
    assert_eq!(city.outflow, award_total);
    assert!(city.available(epoch + 4) > 0);
    println!("  paid out            : {paid} in 4 tranches");
    println!("  outflow             : {}", city.outflow);
}

// ─────────────────────────────────────────────────────────────────────────
// Story 1.21 — WIPF (§5.2), the monthly commitment cap (§5.2a), cancellation (§6.5a)
// ─────────────────────────────────────────────────────────────────────────

/// A zone-`zone` city, admitted at epoch 0, with its epoch `epoch` opened.
fn opened(zone: usize, epoch: u32) -> Treasury {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
    t.open_epoch(epoch).unwrap();
    t
}

// `minted` (Story 5.4) is in the snapshot so every failed-release check also pins it: a partial write of `minted` is
// exactly the `minted > outflow` state `Treasury::entitlement_violation` names.
fn snapshot(t: &Treasury) -> (u128, u128, u128, u128, u128, u128, Option<u32>, u128) {
    (t.demurrage_in, t.outflow, t.encumbered_total, t.disencumbered_total, t.epoch_cap, t.claimed_in_epoch, t.cap_epoch, t.minted)
}

#[test]
fn a_claim_within_the_cap_encumbers_once() {
    let mut t = opened(2, 24);
    let before = t.available(24);
    let mut a = Award::new(1_000 * COIN, 100);
    t.claim(&mut a, 24).unwrap();
    assert_eq!(t.encumbered_total, a.total);
    assert_eq!(a.encumbered, a.total);
    assert_eq!(t.available(24), before - a.total, "available falls by the total exactly once");
}

#[test]
fn a_claim_above_the_cap_is_rejected_and_nothing_moves() {
    let mut t = opened(2, 24);
    let mut a = Award::new(t.epoch_cap + 1, 100);
    let (ts, aw) = (snapshot(&t), (a.encumbered, a.settled, a.released));
    assert!(t.claim(&mut a, 24).is_err());
    assert_eq!(snapshot(&t), ts, "no counter moves");
    assert_eq!((a.encumbered, a.settled, a.released), aw);
    // exactly the cap is allowed: rejected means over, never at.
    let mut b = Award::new(t.epoch_cap, 100);
    assert!(t.claim(&mut b, 24).is_ok());
}

#[test]
fn an_unopened_or_stale_epoch_cannot_encumber() {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    assert!(t.encumber(1, 12).is_err(), "never opened");
    t.open_epoch(12).unwrap();
    assert!(t.encumber(1, 13).is_err(), "epoch 13 was not opened");
    assert!(t.open_epoch(12).is_err() && t.open_epoch(11).is_err(), "strictly increasing");
}

/// D-209: the cap is `available × 10 / 100` at every month, in every zone. There is no floor.
#[test]
fn the_cap_is_ten_percent_of_available_at_every_month() {
    for zone in 0..5usize {
        for m in 1..=40u32 {
            let t = opened(zone, m);
            assert_eq!(t.epoch_cap, t.available(m) * 10 / 100, "zone={zone} month={m}: the plain 10 %");
        }
    }
}

/// D-209: a young city's first-epoch cap is a tenth of its first month's income (Z5: 33.33 AGC, Z1: 500 AGC).
#[test]
fn a_young_citys_cap_is_a_tenth_of_what_it_holds() {
    let t = opened(0, 3);
    assert_eq!(t.epoch_cap, t.available(3) * 10 / 100);
    assert!(t.epoch_cap < ANNUAL_DEPOSIT[0] / 12, "no floor lifts it to a month's deposit");
}

#[test]
fn a_release_pays_from_the_wipf_and_leaves_available_unchanged() {
    let mut t = opened(0, 24);
    let mut a = Award::new(1_000 * COIN, 100);
    t.claim(&mut a, 24).unwrap();
    let avail = t.available(24);
    let mut paid = 0;
    for bps in [2500u16, 5000, 7500, 10000] {
        let (o, d) = (t.outflow, t.disencumbered_total);
        if t.cap_epoch != Some(25) {
            t.open_epoch(25).unwrap(); // DW-142: a release is bound to the open block's epoch
        }
        let due = t.release_tranche(&mut a, bps, 25).unwrap();
        assert_eq!(t.outflow, o + due);
        assert_eq!(t.disencumbered_total, d + due);
        assert_eq!(t.available(25), avail + (t.inflow(25) - t.inflow(24)), "available moves only with inflow");
        paid += due;
    }
    assert_eq!(paid, a.total);
    assert_eq!(t.encumbered_live(), 0);
    assert!(a.settled);
}

/// Weakening test: the cap governs the claim only. A release larger than the epoch's cap
/// must still pay (D-45 item 6).
#[test]
fn the_cap_is_never_applied_to_a_release() {
    let mut t = opened(0, 24);
    let mut a = Award::new(t.epoch_cap, 100);
    t.claim(&mut a, 24).unwrap();
    t.open_epoch(25).unwrap();
    t.claimed_in_epoch = t.epoch_cap; // the new epoch's allowance is spent
    assert!(t.release_tranche(&mut a, 10000, 25).is_ok(), "releases are uncapped");
    assert_eq!(t.outflow, a.total);
}

#[test]
fn expiry_disencumbers_the_remainder_and_paid_tranches_stay_paid() {
    let mut t = opened(0, 24);
    let mut a = Award::new(1_001 * COIN, 30);
    t.claim(&mut a, 24).unwrap();
    t.open_epoch(25).unwrap();
    let paid = t.release_tranche(&mut a, 5000, 25).unwrap();
    t.open_epoch(30).unwrap();
    assert!(t.expire(&mut a, 30).is_err(), "not yet expired");
    t.open_epoch(31).unwrap();
    let rem = t.expire(&mut a, 31).unwrap();
    t.open_epoch(32).unwrap();
    assert_eq!(rem, a.total - paid);
    assert_eq!(t.outflow, paid, "tranches already paid stay paid");
    assert_eq!(t.encumbered_live(), 0);
    assert_eq!(t.disencumbered_total, t.encumbered_total);
    assert!(t.expire(&mut a, 32).is_err(), "settles once");
}

#[test]
fn cancellation_mid_flight_returns_the_remainder_and_leaves_the_ratchet() {
    let mut t = opened(0, 24);
    let mut a = Award::new(1_000 * COIN, 100);
    t.claim(&mut a, 24).unwrap();
    t.open_epoch(25).unwrap();
    let paid = t.release_tranche(&mut a, 2500, 25).unwrap();
    let before = t.available(25);
    let rem = t.cancel(&mut a).unwrap();
    assert_eq!(rem, a.encumbered - paid);
    assert_eq!(t.available(25), before + rem);
    assert_eq!(a.progress_bps, 2500, "the ratchet is untouched");
    assert_eq!(a.released, paid, "no clawback");
    // replaying a link after cancellation pays nothing, and moves nothing
    t.open_epoch(26).unwrap();
    let snap = snapshot(&t);
    assert!(t.release_tranche(&mut a, 5000, 26).is_err());
    assert!(a.advance(10000, 26).is_err());
    assert_eq!(snapshot(&t), snap);
    assert!(t.cancel(&mut a).is_err(), "cannot cancel twice");
}

#[test]
fn two_claims_in_one_epoch_share_one_base() {
    let mut t = opened(2, 24);
    let cap = t.epoch_cap;
    let mut a = Award::new(cap / 2 + 1, 100);
    let mut b = Award::new(cap / 2 + 1, 100);
    t.claim(&mut a, 24).unwrap();
    // The second claim alone fits under the cap, and under a *recomputed* 10% of the shrunken
    // available; it must still fail, because the cap is cumulative against the frozen base.
    assert!(t.claim(&mut b, 24).is_err(), "cumulative against the same epoch-boundary base");
    assert_eq!(t.epoch_cap, cap, "the snapshot is frozen for the epoch");
    let mut c = Award::new(cap - a.total, 100);
    assert!(t.claim(&mut c, 24).is_ok());
    assert_eq!(t.claimed_in_epoch, cap);
}

/// Encumbered money is set aside: it is not `available` to a second claim, yet the award
/// it backs still pays in full. And `try_release` (the pre-D-45 uncapped exit) is gone.
#[test]
fn encumbered_money_is_set_aside_and_release_tranche_is_the_only_exit() {
    let mut t = opened(0, 24);
    let mut a = Award::new(t.epoch_cap / 2, 100);
    t.claim(&mut a, 24).unwrap();
    let rest = t.available(24);
    t.outflow += rest; // force the rest of the treasury out (state set by hand)
    t.minted += rest; // ...charged to the entitlement (Story 5.4), so the counters stay consistent
    assert_eq!(t.available(24), 0);
    let snap = snapshot(&t);
    assert!(t.claim(&mut Award::new(1, 100), 24).unwrap_err().contains("available"));
    assert_eq!(snapshot(&t), snap);
    assert_eq!(t.release_tranche(&mut a, 10000, 24).unwrap(), a.total, "the WIPF still pays");
    let src = include_str!("../src/lib.rs");
    assert!(!src.contains("fn try_release"), "D-51: no uncapped exit may exist");
    // Either form of write counts (Story 5.4 computes the new value checked, then assigns it once). The trailing space keeps
    // a comparison (`self.outflow ==`) from counting as a write.
    let writes = |field: &str| src.matches(&format!("self.{field} += ")).count() + src.matches(&format!("self.{field} = ")).count();
    assert_eq!(writes("outflow"), 1, "release_tranche is the only writer of outflow");
    // Story 5.4: `minted` moves in the same release write as `outflow`, and nowhere else.
    assert_eq!(writes("minted"), 1, "release_tranche_minting is the only writer of minted");
}

/// §5.2a (D-51 finding 1, weakening): the cap base is `available`, not `inflow`.
#[test]
fn the_cap_base_is_available_not_inflow() {
    let mut t = opened(0, 24);
    let mut a = Award::new(t.epoch_cap, 100);
    t.claim(&mut a, 24).unwrap();
    t.release_tranche(&mut a, 10000, 24).unwrap();
    let mut b = Award::new(1_000 * COIN, 200);
    t.open_epoch(25).unwrap();
    t.claim(&mut b, 25).unwrap();
    t.open_epoch(26).unwrap();
    let avail = t.available(26);
    assert_eq!(t.epoch_cap, avail * 10 / 100);
    assert!(avail < t.inflow(26) - 1_000 * COIN, "paid-out and encumbered money must have left the base");
    assert!(t.epoch_cap < t.inflow(26) * 10 / 100, "a cap on inflow would be larger");
}

/// §5.2a (D-51 finding 2, weakening): a new epoch resets the allowance.
#[test]
fn a_new_epoch_resets_the_claimed_sum() {
    let mut t = opened(0, 24);
    let cap = t.epoch_cap;
    t.claim(&mut Award::new(cap, 100), 24).unwrap();
    assert!(t.claim(&mut Award::new(1, 100), 24).is_err(), "epoch 24's cap is full");
    t.open_epoch(25).unwrap();
    assert_eq!(t.claimed_in_epoch, 0);
    assert!(t.claim(&mut Award::new(t.epoch_cap, 100), 25).is_ok(), "the new epoch has its own allowance");
}

/// §6.5 (D-51 finding 3): a claim at `epoch == expiry_epoch` is valid, agreeing with `Award::advance`.
#[test]
fn a_claim_at_the_expiry_epoch_succeeds() {
    let mut t = opened(0, 30);
    let mut a = Award::new(100 * COIN, 30);
    t.claim(&mut a, 30).unwrap();
    assert!(t.release_tranche(&mut a, 2500, 30).is_ok(), "advance accepts epoch == expiry");
}

/// §6.5 (D-51 finding 4): `release_tranche` is atomic. Here the releasing treasury's WIPF holds
/// nothing, so `disencumber` fails after `advance` succeeds, and the award must be left untouched.
/// (An award is not bound to its city, D-51 item 7: a treasury with live encumbrance of its own
/// would accept this release. That is a residual, not something this test shows.)
#[test]
fn a_failed_release_leaves_the_award_untouched() {
    let mut owner = opened(0, 24);
    let mut a = Award::new(100 * COIN, 100);
    owner.claim(&mut a, 24).unwrap();
    let mut other = opened(0, 24);
    let (p, r, s) = (a.progress_bps, a.released, a.settled);
    let snap = snapshot(&other);
    assert!(other.release_tranche(&mut a, 5000, 25).is_err());
    assert_eq!((a.progress_bps, a.released, a.settled), (p, r, s));
    assert_eq!(snapshot(&other), snap);
}

/// §5.2a (D-51 finding 6): an earlier epoch than the recorded state is an `Err`, not a panic.
#[test]
fn a_non_monotonic_epoch_is_an_error_not_a_panic() {
    let mut t = opened(0, 24);
    let mut a = Award::new(t.epoch_cap, 100);
    t.claim(&mut a, 24).unwrap();
    t.release_tranche(&mut a, 10000, 24).unwrap();
    assert!(t.try_available(1).is_err());
    let mut u = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    u.outflow = u.inflow(24);
    let snap = snapshot(&u);
    assert!(u.open_epoch(3).is_err());
    assert_eq!(snapshot(&u), snap, "a failed open_epoch moves nothing");
}

#[test]
fn disencumber_never_exceeds_the_total_and_a_settled_award_cannot_advance() {
    let mut t = opened(0, 24);
    let mut a = Award::new(100 * COIN, 100);
    t.claim(&mut a, 24).unwrap();
    assert!(t.disencumber(a.total + 1).is_err());
    t.cancel(&mut a).unwrap();
    assert!(a.advance(2500, 25).is_err(), "advance refuses a settled award");
    let mut unclaimed = Award::new(100, 100);
    assert!(t.release_tranche(&mut unclaimed, 2500, 25).is_err(), "unclaimed award pays nothing");
}

/// Weakening test: the encumbrance is a monotonic pair. A single counter that decrements is
/// the underflow class §5.2 exists to prevent, so no function in the crate may use the
/// compound-subtract operator on a counter, and a long walk shows both only rise.
#[test]
fn the_wipf_is_a_monotonic_pair_never_a_decrementing_counter() {
    let src = include_str!("../src/lib.rs");
    let op = ["-", "="].concat();
    for (i, line) in src.lines().enumerate() {
        let code = line.split("//").next().unwrap();
        assert!(!code.contains(&op), "src/lib.rs:{}: `{op}` on a counter is forbidden: {line}", i + 1);
    }
    let mut t = Treasury::new(ANNUAL_DEPOSIT[1], 0);
    let (mut e, mut d) = (0u128, 0u128);
    for epoch in 1..200u32 {
        t.open_epoch(epoch).unwrap();
        let mut a = Award::new(t.epoch_cap / 3 + 1, epoch + 4);
        if t.claim(&mut a, epoch).is_ok() {
            match epoch % 3 {
                0 => { let _ = t.release_tranche(&mut a, 5000, epoch); let _ = t.expire(&mut a, epoch + 5); }
                1 => { let _ = t.cancel(&mut a); }
                _ => { let _ = t.release_tranche(&mut a, 10000, epoch); }
            }
        }
        assert!(t.encumbered_total >= e && t.disencumbered_total >= d, "a counter fell at epoch {epoch}");
        assert!(t.disencumbered_total <= t.encumbered_total);
        e = t.encumbered_total; d = t.disencumbered_total;
    }
    assert!(e > 0);
}

#[test]
fn a_claim_is_refused_when_double_settled_expired_or_zero() {
    let mut t = opened(0, 24);
    let mut a = Award::new(100 * COIN, 30);
    t.claim(&mut a, 24).unwrap();
    let snap = snapshot(&t);
    assert!(t.claim(&mut a, 24).is_err(), "a double claim would encumber the total twice");
    assert_eq!(snapshot(&t), snap);
    t.cancel(&mut a).unwrap();
    assert!(t.claim(&mut a, 24).is_err(), "a settled award cannot be claimed");
    t.open_epoch(31).unwrap();
    let mut late = Award::new(100 * COIN, 30);
    assert!(t.claim(&mut late, 31).is_err(), "a claim after expiry is refused");
    let mut zero = Award::new(0, 100);
    assert!(t.claim(&mut zero, 31).is_err(), "a zero award can never be marked claimed");
}

#[test]
fn a_claim_within_the_cap_but_above_available_is_a_clean_error() {
    let mut t = opened(0, 3);
    t.outflow += t.available(3) - 1; // leave one unit (state set by hand)
    let mut a = Award::new(2, 100); // within the floor cap, above the 1 unit left
    let snap = snapshot(&t);
    assert!(t.claim(&mut a, 3).is_err());
    assert_eq!(snapshot(&t), snap);
}

#[test]
fn cancel_needs_a_claim_and_cannot_follow_expiry() {
    let mut t = opened(0, 24);
    let mut unclaimed = Award::new(100, 100);
    assert!(t.cancel(&mut unclaimed).is_err(), "nothing was encumbered");
    let mut a = Award::new(100 * COIN, 30);
    t.claim(&mut a, 24).unwrap();
    t.open_epoch(31).unwrap();
    t.expire(&mut a, 31).unwrap();
    assert!(t.cancel(&mut a).is_err(), "expiry already settled the remainder");
}

/// The settled and never-claimed guards, with **another award still live** in the same WIPF.
/// With one award, `disencumber` refuses first and hides both guards; a real city holds many.
#[test]
fn a_settled_or_unclaimed_award_cannot_reach_another_awards_encumbrance() {
    let mut t = opened(0, 24);
    let mut live = Award::new(500 * COIN, 200); // outlives the epochs this test visits
    let mut cancelled = Award::new(100 * COIN, 100);
    let mut expired = Award::new(100 * COIN, 30);
    t.claim(&mut live, 24).unwrap();
    t.claim(&mut cancelled, 24).unwrap();
    t.claim(&mut expired, 24).unwrap();
    t.cancel(&mut cancelled).unwrap();
    t.open_epoch(31).unwrap();
    t.expire(&mut expired, 31).unwrap();
    assert_eq!(t.encumbered_live(), live.total);
    t.open_epoch(101).unwrap();
    assert!(t.cancel(&mut cancelled).is_err(), "cancel twice");
    assert!(t.cancel(&mut expired).is_err(), "cancel after expiry");
    assert!(t.expire(&mut cancelled, 101).is_err(), "expire after cancel");
    t.open_epoch(102).unwrap();
    let snap = snapshot(&t);
    assert!(t.release_tranche(&mut cancelled, 5000, 102).is_err(), "replay a link after cancel");
    let mut unclaimed = Award::new(100 * COIN, 100);
    assert!(t.release_tranche(&mut unclaimed, 5000, 102).is_err(), "an unclaimed award pays nothing");
    assert_eq!((unclaimed.progress_bps, unclaimed.released), (0, 0));
    assert_eq!(snapshot(&t), snap, "the live award's encumbrance is untouched");
    assert_eq!(t.release_tranche(&mut live, 10000, 102).unwrap(), live.total, "and still pays in full");
}

// ─────────────────────────────────────────────────────────────────────────
// §5.2 — `demurrage_in` only rises, and never wraps (a wrap is a silent mint).
// ─────────────────────────────────────────────────────────────────────────

/// `add_demurrage` is the one copy of Mechanism 2's step (NFR4): exact up to 2^128 - 1, `None` one unit past it.
/// `Treasury::credit_demurrage` goes through it, so under `--release` it panics rather than wrapping to a small counter.
#[test]
fn demurrage_in_refuses_to_pass_2_pow_128_rather_than_wrapping() {
    assert_eq!(add_demurrage(u128::MAX - 5, 5), Some(u128::MAX));
    assert_eq!(add_demurrage(u128::MAX - 5, 6), None);
    assert_eq!(add_demurrage(7, 0), Some(7));
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.demurrage_in = u128::MAX - 5;
    t.credit_demurrage(5);
    assert_eq!(t.demurrage_in, u128::MAX);
    let wrapped = std::panic::catch_unwind(move || {
        let mut t = t;
        t.credit_demurrage(1);
        t.demurrage_in
    });
    assert!(wrapped.is_err(), "a credit past 2^128 must be refused, not wrapped to {:?}", wrapped.ok());
}
