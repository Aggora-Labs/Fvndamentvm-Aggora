//! Story 11.4 (D-209): Jean attacks the plain 10 % cap. Every test here is an attack or a number, and none edits the code under
//! attack. Findings and verdicts: an internal planning record (not published). `[CANDIDATE]`: nothing clears I-9.
use phase1_math::*;

const NEVER: u32 = u32::MAX; // admission epoch far in the future: `deposit_in` saturates to 0, so the city has NO income

fn terms(total: u128, c: u8, expiry: u32) -> AwardTerms {
    AwardTerms {
        code: [0x0C; 32],
        city: 0,
        total,
        schedule: vec![2500, 5000, 7500, 10_000],
        commitment: [c; 32],
        expiry_epoch: expiry,
    }
}

/// A city with no income and `held` base units of collected demurrage (so `available` = `held`).
fn dry(zone: usize, held: u128) -> Treasury {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], NEVER);
    t.demurrage_in = held;
    t
}

/// E-2, closed as a property: with zero income, claiming the maximum every epoch leaves `available` positive for every N reached
/// and removes EXACTLY floor(a x 10 / 100) each epoch. Both when the claim stays encumbered and when it is paid out.
#[test]
fn geometric_decay_never_reaches_zero_in_any_zone() {
    for zone in 0..5usize {
        for pay_out in [false, true] {
            let held = ANNUAL_DEPOSIT[zone] * 100; // a century of unspent deposit: the worst case E-2 described
            let mut t = dry(zone, held);
            let mut a = held;
            for e in 1..=2_000u32 {
                t.open_epoch(e).unwrap();
                let cap = a * 10 / 100;
                assert_eq!(t.epoch_cap, cap, "zone {zone} epoch {e}");
                if cap >= MIN_AWARD_TOTAL {
                    let mut aw = Award::new(cap, e + 6);
                    t.claim(&mut aw, e).unwrap();
                    if pay_out {
                        t.release_tranche(&mut aw, 10_000, e).unwrap();
                    }
                }
                let spent = if cap >= MIN_AWARD_TOTAL { cap } else { 0 };
                a -= spent;
                if !pay_out {
                    // encumbered money is still unavailable; `available` is what the next cap is taken from
                    assert_eq!(t.available(e), a);
                } else {
                    assert_eq!(t.available(e), a);
                    assert!(t.mint_within_entitlement(e));
                }
                assert!(a > 0, "zone {zone} epoch {e}: a treasury must never reach zero");
            }
            // Below 10 base units the cap floors to 0; below MIN_AWARD_TOTAL x 10 no award can be made: frozen, not confiscated.
            assert!(a < 10 * MIN_AWARD_TOTAL, "zone {zone}: after 2000 epochs the city has decayed into the frozen dust (a = {a})");
        }
    }
}

/// Many small awards in one epoch sum to no more than the cap, and the first award past it is refused whole (never clamped).
#[test]
fn many_small_awards_in_one_epoch_sum_to_at_most_the_cap() {
    let mut t = Treasury::new(ANNUAL_DEPOSIT[0], 0);
    t.open_epoch(12).unwrap();
    let cap = t.epoch_cap;
    let mut r = AwardRegistry::new();
    let mut registered = 0u128;
    let mut i = 0u32;
    assert!(cap >= MIN_AWARD_TOTAL, "the test needs a cap that admits at least one award");
    loop {
        i += 1;
        assert!(i < 65_000, "cap never reached: the commitment counter would wrap");
        let mut c = [0u8; 32]; // first byte 0: below the field modulus
        c[1] = (i >> 8) as u8;
        c[2] = i as u8;
        let mut tm = terms(MIN_AWARD_TOTAL, 0, 18);
        tm.commitment = c;
        match r.register(&mut t, &tm, true, 12) {
            Ok(()) => registered += MIN_AWARD_TOTAL,
            Err(e) => {
                assert!(e.contains("cap"), "refused for the cap, not something else: {e}");
                break;
            }
        }
        assert!(registered <= cap);
    }
    assert!(registered <= cap && cap - registered < MIN_AWARD_TOTAL, "the cap is used to within one minimum award");
    assert_eq!(t.claimed_in_epoch, registered);
}

/// A claim on the last block of an epoch and one on the first block of the next are each bound by their own epoch's snapshot, and the
/// two together take 10 % + 10 % of the remainder: the tightest reading is 19 % of the original `available` (with no income).
#[test]
fn an_epoch_boundary_gives_each_epoch_its_own_snapshot_and_no_more() {
    let held = 1_000_000 * COIN;
    let mut t = dry(0, held);
    t.open_epoch(1).unwrap();
    let mut a1 = Award::new(t.epoch_cap, 7);
    t.claim(&mut a1, 1).unwrap();
    assert!(t.claim(&mut Award::new(1, 7), 1).unwrap_err().contains("cap"), "epoch 1 is spent to the unit, refused for the cap");
    t.open_epoch(2).unwrap();
    assert_eq!(t.epoch_cap, (held - held / 10) / 10, "epoch 2's cap is a tenth of what is LEFT, not of the old snapshot");
    let mut a2 = Award::new(t.epoch_cap, 8);
    t.claim(&mut a2, 2).unwrap();
    assert_eq!(held - t.available(2), held / 10 + (held - held / 10) / 10);
    assert!(held - t.available(2) <= held * 19 / 100, "two adjacent epochs take at most 19 %");
    // a claim bound to the wrong (old) epoch is refused outright
    assert!(t.claim(&mut Award::new(1, 8), 1).unwrap_err().contains("not opened"), "the stale epoch is refused as unopened");
}

/// A mid-epoch credit (demurrage) must not raise the epoch's cap: the snapshot is stored (§5.2a).
#[test]
fn a_mid_epoch_credit_does_not_raise_the_cap() {
    let mut t = dry(0, 1_000 * COIN);
    t.open_epoch(1).unwrap();
    let cap = t.epoch_cap;
    t.credit_demurrage(1_000_000 * COIN);
    assert_eq!(t.epoch_cap, cap);
    assert!(t.claim(&mut Award::new(cap + 1, 7), 1).unwrap_err().contains("cap"));
    t.claim(&mut Award::new(cap, 7), 1).unwrap(); // and the cap itself is still claimable
}

/// D-46: a cancellation (and an expiry) returns the encumbrance to `available` but does NOT refund the cap for the same epoch, so
/// register-cancel-register cannot move more than one cap's worth of awards through a treasury in an epoch.
#[test]
fn a_cancellation_does_not_refund_the_cap_for_the_same_epoch() {
    let mut t = dry(0, 1_000_000 * COIN);
    t.open_epoch(1).unwrap();
    let cap = t.epoch_cap;
    let mut r = AwardRegistry::new();
    r.register(&mut t, &terms(cap, 1, 7), true, 1).unwrap();
    assert_eq!(t.claimed_in_epoch, cap);
    let rem = r.cancel(&mut t, &CancelTerms { code: [0x0C; 32], city: 0, commitment: [1; 32] }, true, 1).unwrap();
    assert_eq!(rem, cap, "the money is back");
    assert_eq!(t.claimed_in_epoch, cap, "the cap is not");
    let again = r.register(&mut t, &terms(MIN_AWARD_TOTAL, 2, 7), true, 1);
    assert!(again.unwrap_err().contains("cap"), "no new award in the epoch the cap was used, whatever was cancelled");
    // the next epoch snapshots afresh
    t.open_epoch(2).unwrap();
    r.register(&mut t, &terms(MIN_AWARD_TOTAL, 3, 8), true, 2).unwrap();
}

/// D-129: pruning an expired award returns its encumbrance to `available` but never touches `claimed_in_epoch`, so expiry cannot
/// refund the cap in the epoch it happens (the J-4 claim for the expiry path, pinned).
#[test]
fn an_expiry_does_not_refund_the_cap_for_the_same_epoch() {
    let mut t = dry(0, 1_000_000 * COIN);
    let mut r = AwardRegistry::new();
    t.open_epoch(1).unwrap();
    r.register(&mut t, &terms(MIN_AWARD_TOTAL, 1, 1), true, 1).unwrap();
    t.open_epoch(2).unwrap();
    let cap = t.epoch_cap;
    r.register(&mut t, &terms(cap, 2, 7), true, 2).unwrap();
    let claimed = t.claimed_in_epoch;
    let freed = r.prune(&mut t, 0, &[1; 32], 2).unwrap();
    assert_eq!(freed, MIN_AWARD_TOTAL, "the encumbrance is back");
    assert_eq!(t.claimed_in_epoch, claimed, "the cap is not");
    assert!(r.register(&mut t, &terms(MIN_AWARD_TOTAL, 3, 7), true, 2).unwrap_err().contains("cap"), "no new award past the cap after an expiry");
}

/// Re-opening an epoch (or opening an earlier one) is refused, so `claimed_in_epoch` cannot be reset to refund the cap.
#[test]
fn reopening_an_epoch_cannot_refund_the_cap() {
    let mut t = dry(0, 1_000_000 * COIN);
    t.open_epoch(5).unwrap();
    let cap = t.epoch_cap;
    t.claim(&mut Award::new(cap, 11), 5).unwrap();
    assert!(t.open_epoch(5).unwrap_err().contains("strictly increase"));
    assert!(t.open_epoch(4).unwrap_err().contains("strictly increase"));
    assert_eq!(t.claimed_in_epoch, cap, "a refused reopen changes nothing");
    assert!(t.claim(&mut Award::new(MIN_AWARD_TOTAL, 11), 5).unwrap_err().contains("cap"));
}

/// J-7, pinned: a city that has spent its whole cap cannot pay a CAPPED fee (an award's) until the next epoch opens. Since D-829
/// (Story 17.14) a cancellation's fee is NOT capped (`charge_fee_uncapped`; see `cancel_fee_uncapped` and `dr4_...`), so this test
/// pins the capped path only.
#[test]
fn a_city_at_its_cap_cannot_pay_a_capped_fee_until_the_next_epoch() {
    let mut t = dry(0, 1_000_000 * COIN);
    t.open_epoch(1).unwrap();
    let mut a = Award::new(t.epoch_cap, 7);
    t.claim(&mut a, 1).unwrap();
    assert!(t.charge_fee(1, 1).unwrap_err().contains("cap"), "cap spent: a capped fee is refused for the cap");
    t.open_epoch(2).unwrap();
    t.charge_fee(1, 2).unwrap();
}

/// An award's FEE counts against the cap (a cancellation's does not since D-829, Story 17.14) (so the key cannot slip a payment out as a fee); a sync's and a release's
/// fee does not, and is bounded only by R-14. The unbounded-looking channel is bounded per award: a fee is `FEE_PRICE_PER_BYTE x bytes` (894; it was 112 until Story 14.8), an award
/// holds at least 1 AGC, and an award has at most `MAX_CHECKPOINTS + 1` such items.
#[test]
fn the_uncapped_fee_channel_is_a_rounding_error_next_to_the_cap() {
    let mut t = dry(0, 1_000_000 * COIN);
    t.open_epoch(1).unwrap();
    let cap = t.epoch_cap;
    let mut a = Award::new(cap, 7);
    t.claim(&mut a, 1).unwrap();
    assert!(t.charge_fee(1, 1).unwrap_err().contains("cap"));
    // worst case per award: the largest plausible item (say 1,000 B) at the fee floor, 1 + MAX_CHECKPOINTS items
    let per_item = 1_000 * FEE_PRICE_PER_BYTE;
    let per_award = per_item * (MAX_CHECKPOINTS as u128 + 1);
    // Story 14.8: the price moved 112 -> 894, so the worst case (1,000 B items) is 1.52 % of the minimum award, no longer under 1 %: the bound is 2 %.
    // Real items are 100-400 B, so the true figure is a fraction of this. DW-ledger: the property is weaker in its constant, unchanged in its kind.
    assert!(per_award * 50 < MIN_AWARD_TOTAL, "an award's uncapped fees are under 2 % of its minimum size: {per_award}");
    // and it cannot be repeated without new awards, each of which costs 1 AGC of cap
    let before = t.available(1);
    for _ in 0..1_000 {
        t.charge_fee_uncapped(per_item, 1).unwrap();
    }
    assert_eq!(before - t.available(1), 1_000 * per_item);
    assert!(t.charge_fee_uncapped(t.available(1) + 1, 1).is_err(), "R-14 still bounds it");
}

/// Heiko's arithmetic. Prints the table (`--nocapture`) and pins the figures the story quotes.
#[test]
fn the_task_size_table_by_zone_and_age() {
    let ages = [1u32, 3, 6, 10, 12, 24, 120, 600];
    println!("zone | age(months): largest SINGLE award for a city that has never spent (AGC) | for a city that spends its full cap every month");
    let mut steady = [0u128; 5];
    for zone in 0..5usize {
        let mut never = vec![];
        let mut spender = vec![];
        let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
        for m in 1..=600u32 {
            let fresh = {
                let mut f = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
                f.open_epoch(m).unwrap();
                f.epoch_cap
            };
            t.open_epoch(m).unwrap();
            let cap = t.epoch_cap;
            if ages.contains(&m) {
                never.push(fresh / COIN);
                spender.push(cap / COIN);
            }
            if cap >= MIN_AWARD_TOTAL {
                let mut aw = Award::new(cap, m + 6);
                t.claim(&mut aw, m).unwrap();
                t.release_tranche(&mut aw, 10_000, m).unwrap();
            }
        }
        println!("Z{} | never-spent {:?} | spender {:?}", zone + 1, never, spender);
        steady[zone] = t.epoch_cap;
        let month = ANNUAL_DEPOSIT[zone] / 12;
        // the claim in the story: a spender's max award tends to about one month's income (to within rounding, 10 base units)
        assert!(t.epoch_cap.abs_diff(month) <= 10, "zone {zone}: steady-state cap {} vs monthly income {month}", t.epoch_cap);
    }
    println!("steady-state single award (AGC): {:?}", steady.map(|s| s / COIN));
    // months until a spender has cumulatively funded a task of T AGC, claiming the maximum every month from admission
    for target in [100u128, 1_000, 5_000, 50_000] {
        let mut row = vec![];
        for zone in 0..5usize {
            let mut t = Treasury::new(ANNUAL_DEPOSIT[zone], 0);
            let (mut sum, mut m) = (0u128, 0u32);
            while sum < target * COIN && m < 5_000 {
                m += 1;
                t.open_epoch(m).unwrap();
                let cap = t.epoch_cap;
                if cap >= MIN_AWARD_TOTAL {
                    let mut aw = Award::new(cap, m + 6);
                    t.claim(&mut aw, m).unwrap();
                    t.release_tranche(&mut aw, 10_000, m).unwrap();
                    sum += cap;
                }
            }
            assert!(sum >= target * COIN, "Z{} cannot fund {target} AGC within 5,000 months", zone + 1);
            row.push(m);
        }
        println!("cumulative {target} AGC by split awards, months from admission (Z1..Z5): {row:?}");
    }
    // pinned: the single-award figures the story quotes (steady state, rounded down)
    assert_eq!(steady.map(|s| s / COIN), [5_000, 3_333, 1_666, 666, 333]);
}
