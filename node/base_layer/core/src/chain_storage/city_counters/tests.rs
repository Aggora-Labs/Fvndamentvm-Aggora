use super::*;

const CSV_SHA_FILE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../Resources/city-zone-roster.csv.sha256"
));

fn genesis() -> CityCounters {
    let mut c = CityCounters::in_memory();
    c.write_genesis_roster().unwrap();
    c.begin_block(0).unwrap();
    c.commit_block().unwrap();
    c
}

fn block(c: &mut CityCounters, h: u64, credits: &[(u32, u128)]) {
    c.begin_block(h).unwrap();
    for (city, owed) in credits {
        c.credit(*city, *owed).unwrap();
    }
    c.commit_block().unwrap();
}

#[test]
fn the_constant_is_the_committed_sha256_file_and_the_embedded_csv_hashes_to_it() {
    assert_eq!(CSV_SHA_FILE.split_whitespace().next().unwrap(), ROSTER_SHA256);
    assert_eq!(hex::encode(Sha256::digest(ROSTER_CSV.as_bytes())), ROSTER_SHA256);
    let r = Roster::frozen().unwrap();
    assert_eq!(r.len(), ROSTER_LEN);
    assert_eq!(ROSTER_LEN as u32, crate::validation::payment::ROSTER_SIZE);
}

#[test]
fn the_zone_counts_are_d809s_and_the_encoding_round_trips() {
    let r = Roster::frozen().unwrap();
    let mut by_zone = [0usize; 5];
    for c in r.iter() {
        by_zone[c.zone as usize] += 1;
    }
    assert_eq!(
        by_zone,
        [167, 899, 5_349, 9_219, 12_780],
        "D-809's zone counts on region population (D-806's were 515, 612, 5,434, 9,285, 12,690; D-9's 573, 637, 5,067, 8,851, 18,972)"
    );
    assert_eq!(Roster::decode(&r.encode()).unwrap(), *r);
    assert_eq!(r.encode().len(), ROSTER_LEN * RECORD_BYTES);
    assert_eq!(RECORD_BYTES, 21, "Story 1.24: city_uid 8 + admission_epoch 4 + zone 1 + agc_per_year 8");
    let c0 = r.get(0).unwrap();
    assert_eq!(c0.city_uid, 490, "row 0 of the file is city 0 (city_uid 490, Lavāsān)");
    assert_eq!((c0.zone, c0.agc_per_year), (3, 7_232), "Lavāsān: a Z4 region, 7,232 AGC a year (D-843; 8,000 under D-809)");
}

/// ⛔ Story 1.24 (D-809 item 7), re-derived by Story 1.26 (D-843): every city's genesis rate is its OWN frozen amount. Their sum is
/// `CITY_ACCRUAL_CEILING` (the genesis schedule's total, the ceiling's definition); a Chinese or Indian city receives less than its zone's
/// ladder amount and a US city more (the three held at Rule B's ceiling); no city receives more than 1.5 times its ladder amount
/// (`ALLOCATION_ADJUSTMENT` with `ALLOCATION_SCORE_MAX`), and 4,597 cities receive exactly it.
#[test]
fn every_city_carries_its_own_frozen_amount_and_they_sum_to_the_ceiling() {
    let r = Roster::frozen().unwrap();
    let total: u128 = r.iter().map(CityRecord::genesis_rate).sum();
    assert_eq!(total, phase1_math::CITY_ACCRUAL_CEILING);
    assert_eq!(total, 236_732_605 * COIN);
    // The roster file's own column, row by row (names may hold commas: the amount is the last field).
    for (rec, line) in r.iter().zip(ROSTER_CSV.lines().skip(1)) {
        let amount: u64 = line.rsplit(',').next().unwrap().parse().unwrap();
        assert_eq!(rec.agc_per_year, amount, "city_uid {}", rec.city_uid);
        let ladder = phase1_math::zone_amount(usize::from(rec.zone)).unwrap();
        let country = line.split(',').rev().nth(5).unwrap();
        if country == "CN" || country == "IN" {
            assert!(rec.genesis_rate() < ladder, "city_uid {}: China and India are held below the ladder (D-843)", rec.city_uid);
        }
        if country == "US" {
            assert!(rec.genesis_rate() > ladder, "city_uid {}: the United States is raised, then held at 9 % (D-843)", rec.city_uid);
        }
        assert!(rec.genesis_rate() > 0, "city_uid {}: every roster city receives something", rec.city_uid);
        assert!(rec.genesis_rate() * 2 <= ladder * 3, "city_uid {}: at most 1.5 times the ladder amount (D-843)", rec.city_uid);
    }
    let at_ladder = r.iter().filter(|c| c.genesis_rate() == phase1_math::zone_amount(usize::from(c.zone)).unwrap()).count();
    assert_eq!(at_ladder, 4_597, "cities at exactly their ladder amount (D-843 item 7)");
    assert!(at_ladder < ROSTER_LEN);
}

/// ⭐ Story 1.24: a CAPPED city's `available` (the counters' rate reader, `CityState::treasury`) accrues its own frozen amount, not its zone's:
/// city 4019 (Lop, CN, Z3) at 6,922 AGC a year (Story 1.26, D-843; 9,448 under D-809), against the ladder's 20,000; city 28413 (Taitung, TW, Z4, no World Bank figure) at exactly its ladder amount, the control.
#[test]
fn a_capped_city_accrues_its_own_amount_and_an_uncapped_one_its_ladder_amount() {
    let c = genesis();
    let lop = 4019u32;
    assert_eq!(Roster::frozen().unwrap().get(lop).unwrap().agc_per_year, 6_922);
    for e in [1u32, 12, 13, 1_200] {
        assert_eq!(c.available(lop, e).unwrap(), phase1_math::deposit_in(6_922 * COIN, e, 0).unwrap(), "epoch {e}");
        assert_ne!(c.available(lop, e).unwrap(), phase1_math::deposit_in(phase1_math::zone_amount(2).unwrap(), e, 0).unwrap());
        assert_eq!(c.available(28413, e).unwrap(), phase1_math::deposit_in(phase1_math::zone_amount(3).unwrap(), e, 0).unwrap(), "epoch {e}");
    }
    assert_eq!(c.available(lop, 13).unwrap(), 13 * 6_922 * COIN / 12);
    assert_eq!(crate::chain_storage::mint::total_accrued(&c, 12).unwrap(), phase1_math::CITY_ACCRUAL_CEILING, "a year of every city: the ceiling");
}

/// Story 1.24: the stored roster row is read back only at the new width and with sound records; a pre-1.24 store's 13-byte records are refused.
#[test]
fn decode_refuses_old_width_records_a_wrong_count_a_bad_zone_and_a_zero_amount() {
    assert!(matches!(Roster::decode(&vec![0; 13 * ROSTER_LEN]), Err(CityError::RosterMalformed(_))), "13-byte records (pre-1.24)");
    let good = Roster::frozen().unwrap().encode();
    assert!(Roster::decode(&good).is_ok());
    assert!(matches!(Roster::decode(&good[..good.len() - RECORD_BYTES]), Err(CityError::RosterMalformed(m)) if m.contains("records, expected")));
    let mut zone = good.clone();
    zone[12] = 5;
    assert!(matches!(Roster::decode(&zone), Err(CityError::RosterMalformed(m)) if m.contains("zone 5")));
    let mut zero = good.clone();
    zero[13..21].copy_from_slice(&0u64.to_be_bytes());
    assert!(matches!(Roster::decode(&zero), Err(CityError::RosterMalformed(m)) if m.contains("agc_per_year 0")));
}

/// A roster row whose `agc_per_year` is missing, zero or not a whole number is refused by the parser (the hash refuses it first in a node).
#[test]
fn a_row_without_its_amount_is_refused() {
    let header = ROSTER_CSV.lines().next().unwrap();
    let row0 = ROSTER_CSV.lines().nth(1).unwrap();
    assert!(row0.ends_with(",Z4,7232"), "{row0}"); // Story 1.26 (D-843): Lavāsān is 7,232 AGC (8,000 under D-809)
    for bad in [row0.replace(",Z4,7232", ",Z4,"), row0.replace(",Z4,7232", ",Z4,0"), row0.replace(",Z4,7232", ",Z4,7232.5"), row0.replace(",Z4,7232", ",Z4,-8"), row0.replace(",Z4,7232", ",Z4,+7232")] {
        let csv = format!("{header}\n{bad}\n");
        let e = Roster::parse(&csv).unwrap_err();
        assert!(matches!(&e, CityError::RosterMalformed(m) if m.contains("agc_per_year")), "{bad}: {e}");
    }
    // Exactly nine fields: an extra one is refused (the header names nine).
    let extra = format!("{header}\n{row0},x\n");
    assert!(matches!(Roster::parse(&extra), Err(CityError::RosterMalformed(m)) if m.contains("fields")));
    let no_column = ROSTER_CSV.replacen(",zone,agc_per_year", ",zone,amount", 1);
    assert!(matches!(Roster::parse(&no_column), Err(CityError::RosterMalformed(m)) if m.contains("unexpected header")));
}

#[test]
fn a_tampered_roster_csv_is_refused_before_it_is_parsed() {
    let mut bad = ROSTER_CSV.replacen(",Z5,", ",Z1,", 1);
    assert_ne!(bad, ROSTER_CSV);
    assert!(
        Roster::parse(&bad).is_ok(),
        "it still parses: only the hash can tell it is not the roster"
    );
    assert!(
        matches!(
            Roster::verify_and_parse(&bad),
            Err(CityError::RosterHashMismatch { .. })
        ),
        "a one-zone edit is refused by its hash"
    );
    bad.truncate(bad.len() - 100);
    assert!(
        matches!(
            Roster::verify_and_parse(&bad),
            Err(CityError::RosterHashMismatch { .. })
        ),
        "a truncated file is refused by its hash, not by the parser"
    );
    assert_eq!(
        Roster::verify_and_parse(ROSTER_CSV).unwrap().len(),
        ROSTER_LEN,
        "the committed bytes pass"
    );
}

#[test]
fn credit_adds_as_a_u128_and_a_zero_credit_writes_nothing() {
    let mut c = genesis();
    block(&mut c, 1, &[
        (7, u128::from(u64::MAX)),
        (7, u128::from(u64::MAX)),
        (8, 0),
    ]);
    assert_eq!(c.demurrage_in(7).unwrap(), 2 * u128::from(u64::MAX));
    assert_eq!(c.demurrage_in(8).unwrap(), 0);
    assert!(
        c.counters.get(&city_key(8)).unwrap().is_none(),
        "a zero credit leaves no row"
    );
}

#[test]
fn a_credit_that_would_pass_u128_is_refused_not_wrapped_and_a_city_off_the_roster_is_refused() {
    let mut c = genesis();
    let seeded = CityState { demurrage_in: u128::MAX - 5, ..CityState::default() };
    c.counters.put(&city_key(3), &seeded.encode()).unwrap();
    c.begin_block(1).unwrap();
    assert!(matches!(c.credit(3, 6), Err(CityError::CounterOverflow { city: 3 })));
    c.credit(3, 5).unwrap();
    assert_eq!(c.demurrage_in(3).unwrap(), u128::MAX);
    assert!(matches!(c.credit(28_414, 1), Err(CityError::CityNotInRoster { .. })));
    assert!(
        matches!(c.credit(28_414, 0), Err(CityError::CityNotInRoster { .. })),
        "even a zero credit names a real city"
    );
}

#[test]
fn rollback_restores_the_before_image_and_leaves_the_table_as_a_chain_that_never_had_the_blocks() {
    let mut c = genesis();
    block(&mut c, 1, &[(1, 10)]);
    let rows_at_1 = (
        c.counters.get(&city_key(1)).unwrap(),
        c.counters.get(&city_key(2)).unwrap(),
    );
    block(&mut c, 2, &[(1, 5), (2, 7), (1, 1)]);
    block(&mut c, 3, &[]);
    block(&mut c, 4, &[(2, 100)]);
    c.rollback_to(1).unwrap();
    assert_eq!(
        (
            c.counters.get(&city_key(1)).unwrap(),
            c.counters.get(&city_key(2)).unwrap()
        ),
        rows_at_1
    );
    assert_eq!(
        c.demurrage_in(2).unwrap(),
        0,
        "city 2 had no counter before block 2, and has no row now"
    );
    assert_eq!(c.tip_height(), Some(1));
    assert!(matches!(c.rollback_to(1), Err(CityError::CannotRollForward(1))));
    block(&mut c, 2, &[(2, 3)]);
    assert_eq!(c.demurrage_in(2).unwrap(), 3);
}

#[test]
fn begin_block_is_sequential_and_one_block_at_a_time() {
    let mut c = genesis();
    assert!(matches!(
        c.begin_block(2),
        Err(CityError::NonSequentialHeight { expected: 1, got: 2 })
    ));
    c.begin_block(1).unwrap();
    assert!(matches!(c.begin_block(1), Err(CityError::BlockAlreadyOpen)));
    assert!(matches!(c.rollback_to(0), Err(CityError::BlockAlreadyOpen)));
}

#[test]
fn a_second_roster_write_is_refused_and_a_store_with_a_chain_and_no_roster_is_refused() {
    let mut c = genesis();
    assert!(matches!(c.write_genesis_roster(), Err(CityError::RosterAlreadyWritten)));
    // The same through a fresh engine over a store that already holds the roster: opened, and still not writable.
    let mut stored = MemKvStore::new();
    stored.put(&ROSTER_KEY, &Roster::frozen().unwrap().encode()).unwrap();
    stored
        .put(&ROSTER_HASH_KEY, &hex::decode(ROSTER_SHA256).unwrap())
        .unwrap();
    let mut again = CityCounters::from_stores(
        Box::new(stored),
        Box::new(MemKvStore::new()),
        Box::new(MemKvStore::new()),
    )
    .unwrap();
    assert!(matches!(
        again.write_genesis_roster(),
        Err(CityError::RosterAlreadyWritten)
    ));
    // A stored roster that differs from the frozen one is refused at open.
    let mut tampered = Roster::frozen().unwrap().encode();
    tampered[12] = (tampered[12] + 1) % 5;
    let mut stored = MemKvStore::new();
    stored.put(&ROSTER_KEY, &tampered).unwrap();
    let err = CityCounters::from_stores(
        Box::new(stored),
        Box::new(MemKvStore::new()),
        Box::new(MemKvStore::new()),
    );
    assert!(matches!(err, Err(CityError::StoredRosterMismatch(_))));
    let mut journal = MemKvStore::new();
    journal.put(&META_TIP_HEIGHT, &0u64.to_be_bytes()).unwrap();
    let err = CityCounters::from_stores(
        Box::new(MemKvStore::new()),
        Box::new(MemKvStore::new()),
        Box::new(journal),
    );
    assert!(matches!(err, Err(CityError::RosterMissing)));
}

/// "By any path" (D-16, Story 2.7): in this module's non-test source the roster table is put to in exactly one function
/// and deleted from nowhere, and a counter is written in exactly two places, the credit (an addition) and the rollback
/// (a before-image), with no subtraction anywhere.
#[test]
fn the_only_writers_of_the_roster_and_the_counters_are_the_ones_the_story_names() {
    let src = include_str!("../city_counters.rs");
    let code: String = src
        .split("#[cfg(test)]\nmod tests;")
        .next()
        .unwrap()
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    let count = |needle: &str| code.matches(needle).count();
    assert_eq!(
        count("roster_store.put("),
        2,
        "the roster and its source hash, in write_genesis_roster alone"
    );
    assert_eq!(count("roster_store.delete("), 0);
    assert_eq!(count("counters.put("), 2, "put_state (every mutation) and rollback_to");
    assert_eq!(count("counters.delete("), 1, "rollback_to, for a counter that was zero");
    for banned in ["checked_sub", "saturating_sub", "wrapping_sub", "-= "] {
        assert_eq!(count(banned), 0, "nothing in this module subtracts: {banned}");
    }
}

#[test]
fn a_stored_roster_with_the_frozen_bytes_but_a_missing_or_wrong_source_hash_is_refused() {
    let frozen = Roster::frozen().unwrap().encode();
    for hash in [None, Some(vec![0u8; 32]), Some(vec![1u8])] {
        let mut stored = MemKvStore::new();
        stored.put(&ROSTER_KEY, &frozen).unwrap();
        if let Some(h) = &hash {
            stored.put(&ROSTER_HASH_KEY, h).unwrap();
        }
        let err = CityCounters::from_stores(
            Box::new(stored),
            Box::new(MemKvStore::new()),
            Box::new(MemKvStore::new()),
        );
        assert!(matches!(err, Err(CityError::StoredRosterMismatch(_))), "hash {hash:?}");
    }
}

// ============================================================================================================================
// Story 5.5: the WIPF pair, the monthly commitment cap and the expiry sweep (`design.md` §5.2, §5.2a; D-45, D-51)
// ============================================================================================================================

use phase1_math::{Award, Treasury, ANNUAL_DEPOSIT, COIN};

use crate::chain_storage::{
    atomic::{MemAtomicStore, StagedChain},
    kv::AgcTable,
};

/// The first city of the roster in `zone` (0 = Z1 .. 4 = Z5).
/// The first city of `zone` whose own genesis rate is the ladder amount, i.e. of a country whose D-843 factor is exactly 1 (no World Bank
/// figure, or a cut kept off its first 2,000,000 AGC), so `ANNUAL_DEPOSIT[zone]` is that city's rate (Story 1.26; under D-809 it meant an uncapped country).
fn city_in(zone: u8) -> u32 {
    Roster::frozen()
        .unwrap()
        .iter()
        .position(|r| r.zone == zone && r.genesis_rate() == phase1_math::ANNUAL_DEPOSIT[usize::from(zone)])
        .expect("every zone has an uncapped city") as u32
}

/// A genesis, then one block (height 1) that opens `epoch` for `city` and returns the engine with that block still open.
fn open_at(city: u32, epoch: u32) -> CityCounters {
    let mut c = genesis();
    c.begin_block(1).unwrap();
    c.open_epoch(city, epoch).unwrap();
    c
}

fn row(c: &CityCounters, city: u32) -> CityState {
    c.state(city).unwrap()
}

#[test]
fn a_city_row_round_trips_and_a_row_of_the_wrong_width_or_flag_is_refused() {
    let s = CityState {
        demurrage_in: 1,
        outflow: 2,
        encumbered_total: 3,
        disencumbered_total: 4,
        epoch_cap: u128::MAX,
        claimed_in_epoch: 6,
        cap_epoch: Some(u32::MAX),
        minted: u128::MAX - 1,
        removed_epoch: Some(u32::MAX - 1),
    };
    assert_eq!(CityState::decode(&s.encode()).unwrap(), s);
    assert_eq!(CityState::decode(&CityState::default().encode()).unwrap(), CityState::default());
    assert!(matches!(CityState::decode(&[0u8; 16]), Err(CityError::CorruptCounter(16))));
    let mut bad = s.encode();
    bad[7 * 16] = 7;
    assert!(matches!(CityState::decode(&bad), Err(CityError::CorruptEpochFlag(7))));
    let mut stray = CityState::default().encode();
    stray[7 * 16 + 4] = 1;
    assert!(matches!(CityState::decode(&stray), Err(CityError::CorruptEpochFlag(0))), "no epoch, yet epoch bytes");
    // Story 10.5: a removed city's row is the same row plus its 4-byte removal epoch, and nothing else is a row.
    assert_eq!(CityState::default().encode().len(), 7 * 16 + 5, "a city never removed keeps the row it always had");
    assert_eq!(s.encode().len(), 7 * 16 + 5 + 4);
    assert!(matches!(CityState::decode(&vec![0u8; 7 * 16 + 5 + 1]), Err(CityError::CorruptCounter(118))));
    assert!(matches!(CityState::decode(&vec![0u8; 7 * 16 + 5 + 5]), Err(CityError::CorruptCounter(122))));
}

/// Matrix: a claim within the cap encumbers, and `available` drops by the total, once.
#[test]
fn a_claim_within_the_cap_encumbers_and_available_drops_once() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let before = c.available(city, 24).unwrap();
    let mut a = Award::new(1_000 * COIN, 100);
    c.claim(city, &mut a, 24).unwrap();
    assert_eq!(row(&c, city).encumbered_total, a.total);
    assert_eq!(row(&c, city).disencumbered_total, 0);
    assert_eq!(c.available(city, 24).unwrap(), before - a.total, "the spendable balance drops exactly once");
    assert!(
        matches!(c.claim(city, &mut a, 24), Err(CityError::Rule(_))),
        "a second claim of the same award encumbers nothing more"
    );
    assert_eq!(c.available(city, 24).unwrap(), before - a.total);
}

/// Matrix: above the cap is rejected, not clamped; nothing moves.
#[test]
fn a_claim_above_the_cap_is_rejected_not_clamped() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let cap = row(&c, city).epoch_cap;
    let snapshot = row(&c, city);
    let mut a = Award::new(cap + 1, 100);
    assert!(matches!(c.claim(city, &mut a, 24), Err(CityError::Rule(_))));
    assert_eq!(row(&c, city), snapshot, "a rejected claim writes nothing");
    assert_eq!((a.encumbered, a.settled), (0, false), "and the award is untouched");
    let mut exact = Award::new(cap, 100);
    c.claim(city, &mut exact, 24).expect("exactly the cap is allowed");
}

/// **D-209 (Story 11.1): the cap is a plain 10 % of `available`, at every epoch and in every zone, on both sides of a term boundary.**
/// No floor: the stored `epoch_cap` is exactly `available * 10 / 100`.
#[test]
fn the_cap_is_a_plain_ten_percent_at_every_epoch_across_a_term_boundary() {
    use phase1_math::DECISION_TERM_EPOCHS as T;
    for zone in 0..5u8 {
        let city = city_in(zone);
        for e in [1, 5, 10, 11, T - 1, T, T + 1, T + 500] {
            let c = open_at(city, e);
            let pct = c.available(city, e).unwrap() * 10 / 100;
            assert_eq!(row(&c, city).epoch_cap, pct, "zone {zone} epoch {e}");
        }
    }
}

/// Months 1 to 10 used to be floored; now the cap is 10 % of what the city holds, so it is BELOW one month's deposit until month 10.
/// Weakening test: a floor of `ANNUAL_DEPOSIT / 12` would make the cap exceed the percentage in months 1-9.
#[test]
fn the_cap_is_below_one_months_deposit_before_month_ten_and_never_above_ten_percent() {
    for zone in 0..5u8 {
        let city = city_in(zone);
        let month = ANNUAL_DEPOSIT[usize::from(zone)] / 12;
        for m in [1u32, 3, 9] {
            let c = open_at(city, m);
            let pct = c.available(city, m).unwrap() * 10 / 100;
            assert_eq!(row(&c, city).epoch_cap, pct, "zone {zone} month {m}");
            assert!(pct < month, "zone {zone} month {m}: the plain cap is under one month's deposit");
        }
        for m in [10u32, 11, 12, 40] {
            let c = open_at(city, m);
            assert_eq!(row(&c, city).epoch_cap, c.available(city, m).unwrap() * 10 / 100, "zone {zone} month {m}");
        }
    }
}

/// Matrix: a Z5 city in month 1 holds 333.33 AGC and may commit 10 % of it (33.33 AGC), not all of it.
#[test]
fn a_z5_city_in_month_one_may_commit_only_ten_percent_of_what_it_holds() {
    let city = city_in(4);
    let mut c = open_at(city, 1);
    let held = c.available(city, 1).unwrap();
    assert_eq!(held, ANNUAL_DEPOSIT[4] / 12);
    let cap = held * 10 / 100;
    assert_eq!(row(&c, city).epoch_cap, cap);
    let mut over = Award::new(cap + 1, 100);
    assert!(c.claim(city, &mut over, 1).is_err(), "one unit over the plain cap is rejected, not clamped");
    let mut a = Award::new(cap, 100);
    c.claim(city, &mut a, 1).expect("exactly the plain cap is allowed");
}

/// Matrix: a claim when `available` is 0 is rejected (epoch 0: nothing has accrued).
#[test]
fn a_claim_when_available_is_zero_is_rejected() {
    let city = city_in(0);
    let mut c = open_at(city, 0);
    assert_eq!(c.available(city, 0).unwrap(), 0);
    assert_eq!(row(&c, city).epoch_cap, 0, "no floor: a city holding nothing may commit nothing");
    let mut a = Award::new(1, 100);
    assert!(c.claim(city, &mut a, 0).is_err());
    assert_eq!(row(&c, city).encumbered_total, 0);
}

#[test]
fn a_claim_into_an_epoch_that_was_never_opened_is_rejected() {
    let city = city_in(1);
    let mut c = open_at(city, 12);
    let mut a = Award::new(COIN, 100);
    assert!(c.claim(city, &mut a, 13).is_err(), "epoch 13 was never opened");
    assert!(c.open_epoch(city, 12).is_err(), "epochs strictly increase");
    let mut other = CityCounters::in_memory();
    other.write_genesis_roster().unwrap();
    other.begin_block(0).unwrap();
    assert!(other.claim(city, &mut Award::new(COIN, 100), 12).is_err(), "no epoch opened at all");
}

/// Matrix: a release raises `outflow` and `disencumbered_total` together, and **`available` does not change**.
/// Weakening test: the cap is never applied to a release.
#[test]
fn a_release_leaves_available_unchanged_and_is_never_capped() {
    let city = city_in(4);
    let mut c = open_at(city, 11);
    let mut a = Award::new(row(&c, city).epoch_cap, 100);
    c.claim(city, &mut a, 11).unwrap();
    c.commit_block().unwrap();
    // Month 12: the frozen cap is now smaller than the award it must still pay out.
    c.begin_block(2).unwrap();
    c.open_epoch(city, 12).unwrap();
    let cap12 = row(&c, city).epoch_cap;
    assert!(cap12 < a.total, "the cap shrank under the live award: {cap12} < {}", a.total);
    let available = c.available(city, 12).unwrap();
    let due = c.release_tranche(city, &mut a, 10_000, 12).expect("a release is uncapped");
    assert_eq!(due, a.total);
    let s = row(&c, city);
    assert_eq!((s.outflow, s.disencumbered_total), (due, due));
    assert_eq!(s.claimed_in_epoch, 0, "a release consumes no cap");
    assert_eq!(c.available(city, 12).unwrap(), available, "the WIPF's promise to a worker: available never moves");
}

/// ⭐ **D-829 (Story 17.14, amending D-205; DR-4): a cancellation's fee is charged OUTSIDE the monthly cap.** With the cap fully claimed
/// the rightful holder's cancel succeeds and `claimed_in_epoch` does not move (C1); a fee above `available` after the remainder
/// disencumbers is refused by R-14, nothing written, the award untouched (C2); a registration at a full cap is still refused (C5).
#[test]
fn cancel_fee_uncapped() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let cap = row(&c, city).epoch_cap;
    let mut a = Award::new(cap, 100);
    c.claim_paying(city, &mut a, 0, 24).unwrap();
    assert_eq!(row(&c, city).claimed_in_epoch, cap, "a thief's awards fill the cap");
    // C5: registration at a full cap is still refused for the cap.
    let mut b = Award::new(COIN, 100);
    assert!(c.claim_paying(city, &mut b, 1, 24).is_err(), "the cap rule for registration is unchanged");
    // C2: a fee above `available` after the remainder frees is refused by R-14; nothing is written.
    let snapshot = row(&c, city);
    let mut probe = a.clone();
    let too_much = c.available(city, 24).unwrap() + a.total + 1;
    assert!(c.cancel_paying(city, &mut probe, too_much, 24).is_err(), "R-14 still bounds the fee");
    assert_eq!(row(&c, city), snapshot, "a refused cancel writes nothing");
    assert_eq!((probe.encumbered, probe.settled), (a.encumbered, a.settled), "and the award is untouched");
    // C1: with the cap full, the cancel succeeds, its fee is uncapped.
    let fee = 223_500u128;
    let (rem, _mint) = c.cancel_paying(city, &mut a, fee, 24).expect("a cancel is never blocked by the cap");
    assert_eq!(rem, cap, "the whole unreleased remainder returns");
    let s = row(&c, city);
    assert_eq!(s.claimed_in_epoch, cap, "the fee is outside the cap: the counter did not move");
    assert_eq!(s.outflow, fee);
}

/// Matrix: two claims in one epoch that are together over the cap: the first succeeds, the second is rejected.
#[test]
fn two_claims_over_the_cap_in_one_epoch_the_first_lands_and_the_second_is_rejected() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let cap = row(&c, city).epoch_cap;
    let (mut a, mut b) = (Award::new(cap / 2 + 1, 100), Award::new(cap / 2 + 1, 100));
    c.claim(city, &mut a, 24).unwrap();
    assert!(c.claim(city, &mut b, 24).is_err());
    assert_eq!(row(&c, city).encumbered_total, a.total);
    assert_eq!(row(&c, city).epoch_cap, cap, "the base is frozen");
}

/// Matrix: two claims in the **same block** are measured against the same epoch-boundary base, even when demurrage is
/// credited to the city in that block (which moves `available` and would move a recomputed cap).
#[test]
fn two_claims_in_one_block_share_one_base() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let cap = row(&c, city).epoch_cap;
    c.credit(city, 1_000_000 * COIN).unwrap();
    assert!(c.available(city, 24).unwrap() * 10 / 100 > cap, "a recomputed base would now be bigger");
    let (mut a, mut b) = (Award::new(cap - 10, 100), Award::new(11, 100));
    c.claim(city, &mut a, 24).unwrap();
    assert!(c.claim(city, &mut b, 24).is_err(), "the same frozen base, cumulative");
    assert_eq!(row(&c, city).epoch_cap, cap);
}

/// Matrix: expiry returns the remainder; paid tranches stay paid; and it refunds no cap headroom.
#[test]
fn expiry_disencumbers_the_remainder_and_refunds_no_headroom() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let mut a = Award::new(1_000 * COIN, 30);
    c.claim(city, &mut a, 24).unwrap();
    c.open_epoch(city, 25).unwrap(); // DW-142: a release names the open block's epoch
    let due = c.release_tranche(city, &mut a, 2_500, 25).unwrap();
    assert_eq!(due, 250 * COIN);
    c.open_epoch(city, 30).unwrap();
    assert!(c.expire(city, &mut a, 30).is_err(), "not yet expired at its expiry epoch");
    c.open_epoch(city, 31).unwrap();
    let claimed = row(&c, city).claimed_in_epoch;
    let rem = c.expire(city, &mut a, 31).unwrap();
    assert_eq!(rem, 750 * COIN);
    let s = row(&c, city);
    assert_eq!((s.encumbered_total, s.disencumbered_total, s.outflow), (a.total, a.total, 250 * COIN));
    assert_eq!(s.claimed_in_epoch, claimed, "expiry never refunds headroom already consumed");
    c.open_epoch(city, 32).unwrap();
    assert!(c.expire(city, &mut a, 32).is_err(), "settled once");
    assert!(c.release_tranche(city, &mut a, 5_000, 32).is_err(), "nothing pays after settlement");
}

/// Matrix: cancellation mid-flight disencumbers `encumbered - released`, and refunds no headroom.
#[test]
fn cancellation_disencumbers_what_is_unreleased_and_refunds_no_headroom() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let mut a = Award::new(1_000 * COIN, 100);
    c.claim(city, &mut a, 24).unwrap();
    c.release_tranche(city, &mut a, 5_000, 24).unwrap();
    let claimed = row(&c, city).claimed_in_epoch;
    assert_eq!(c.cancel(city, &mut a).unwrap(), 500 * COIN);
    assert_eq!(row(&c, city).claimed_in_epoch, claimed);
    assert_eq!(row(&c, city).encumbered_total - row(&c, city).disencumbered_total, 0);
    assert!(c.cancel(city, &mut a).is_err());
}

/// One task's earmark never pays another's tranche: an unclaimed award cannot release against another award's money.
#[test]
fn one_awards_earmark_cannot_pay_another_awards_tranche() {
    let city = city_in(2);
    let mut c = open_at(city, 24);
    let mut claimed = Award::new(100 * COIN, 100);
    c.claim(city, &mut claimed, 24).unwrap();
    let mut never_claimed = Award::new(100 * COIN, 100);
    assert!(c.release_tranche(city, &mut never_claimed, 10_000, 24).is_err());
    assert_eq!(row(&c, city).outflow, 0);
}

/// Weakening test: **no counter ever decreases**, across every operation, within an epoch and across epochs.
#[test]
fn no_counter_ever_decreases_through_a_full_life_of_an_award() {
    let city = city_in(3);
    let mut c = genesis();
    let mut prev = CityState::default();
    let check = |c: &CityCounters, prev: &mut CityState| {
        let s = c.state(city).unwrap();
        assert!(s.demurrage_in >= prev.demurrage_in);
        assert!(s.outflow >= prev.outflow);
        assert!(s.encumbered_total >= prev.encumbered_total);
        assert!(s.disencumbered_total >= prev.disencumbered_total);
        assert!(s.disencumbered_total <= s.encumbered_total, "the pair's invariant");
        assert!(s.cap_epoch >= prev.cap_epoch);
        *prev = s;
    };
    c.begin_block(1).unwrap();
    c.open_epoch(city, 20).unwrap();
    c.credit(city, 5).unwrap();
    check(&c, &mut prev);
    let mut a = Award::new(10 * COIN, 40);
    c.claim(city, &mut a, 20).unwrap();
    check(&c, &mut prev);
    c.release_tranche(city, &mut a, 3_000, 20).unwrap();
    check(&c, &mut prev);
    c.commit_block().unwrap();
    c.begin_block(2).unwrap();
    c.open_epoch(city, 21).unwrap();
    check(&c, &mut prev);
    c.open_epoch(city, 41).unwrap(); // DW-142: an expiry names the open block's epoch
    c.expire(city, &mut a, 41).unwrap();
    check(&c, &mut prev);
}

/// "Node and `phase1-math` agree on every row": the same sequence through the reference `Treasury` and through the node.
#[test]
fn the_node_and_the_reference_model_agree_field_for_field() {
    let city = city_in(3);
    let rec = *Roster::frozen().unwrap().get(city).unwrap();
    let mut t = Treasury::new(rec.genesis_rate(), rec.admission_epoch);
    let mut ta = Award::new(200 * COIN, 60);
    let mut na = ta.clone();
    let mut c = genesis();
    c.begin_block(1).unwrap();
    t.open_epoch(30).unwrap();
    c.open_epoch(city, 30).unwrap();
    t.credit_demurrage(777);
    c.credit(city, 777).unwrap();
    t.claim(&mut ta, 30).unwrap();
    c.claim(city, &mut na, 30).unwrap();
    t.open_epoch(31).unwrap();
    c.open_epoch(city, 31).unwrap();
    let (d1, d2) = (t.release_tranche(&mut ta, 4_000, 31).unwrap(), c.release_tranche(city, &mut na, 4_000, 31).unwrap());
    assert_eq!(d1, d2);
    t.open_epoch(61).unwrap();
    c.open_epoch(city, 61).unwrap();
    t.expire(&mut ta, 61).unwrap();
    c.expire(city, &mut na, 61).unwrap();
    let s = row(&c, city);
    assert_eq!(
        (s.demurrage_in, s.outflow, s.encumbered_total, s.disencumbered_total, s.epoch_cap, s.claimed_in_epoch, s.cap_epoch),
        (t.demurrage_in, t.outflow, t.encumbered_total, t.disencumbered_total, t.epoch_cap, t.claimed_in_epoch, t.cap_epoch)
    );
    assert_eq!(c.available(city, 61).unwrap(), t.available(61));
    assert_eq!((na.released, na.settled, na.encumbered), (ta.released, ta.settled, ta.encumbered));
}

/// The whole row is journalled: a rollback of a block that opened an epoch and claimed puts every field back, byte for byte
/// (a city that had no row has none again).
#[test]
fn rollback_restores_the_wipf_pair_and_the_cap_fields() {
    let city = city_in(2);
    let mut c = genesis();
    block(&mut c, 1, &[(city, 9)]);
    let at_1 = c.counters.get(&city_key(city)).unwrap();
    let untouched = city_in(0);
    c.begin_block(2).unwrap();
    c.open_epoch_all(24).unwrap();
    let mut a = Award::new(COIN, 100);
    c.claim(city, &mut a, 24).unwrap();
    c.commit_block().unwrap();
    assert!(c.counters.get(&city_key(untouched)).unwrap().is_some(), "the boundary wrote every city's cap");
    assert_ne!(c.counters.get(&city_key(city)).unwrap(), at_1);
    c.rollback_to(1).unwrap();
    assert_eq!(c.counters.get(&city_key(city)).unwrap(), at_1);
    assert!(c.counters.get(&city_key(untouched)).unwrap().is_none());
    assert_eq!(row(&c, city).cap_epoch, None);
}

/// `open_epoch_all` opens all 28,414 cities, each at 10 % of what it holds.
#[test]
fn the_boundary_opens_every_city_on_the_roster_at_a_plain_ten_percent() {
    let mut c = genesis();
    c.begin_block(1).unwrap();
    c.open_epoch_all(3).unwrap();
    let r = Roster::frozen().unwrap();
    for (i, _rec) in r.iter().enumerate() {
        let s = c.state(i as u32).unwrap();
        assert_eq!(s.cap_epoch, Some(3));
        assert_eq!(s.epoch_cap, c.available(i as u32, 3).unwrap() * 10 / 100, "city {i}");
    }
}

/// **Fault injection (`design.md` §5.2z).** The boundary's and the claim's writes (28,414 cap rows, the claim, the
/// journal) are staged and land in the block's one atomic batch: a fault at any sampled write index leaves the
/// committed store exactly as it was before the block, and the same block then lands whole.
#[test]
fn a_fault_in_the_wipf_batch_leaves_the_pre_block_state_or_the_post_block_state() {
    fn engine() -> (StagedChain, CityCounters) {
        let staged = StagedChain::new(Box::new(MemAtomicStore::new()));
        let mut c = CityCounters::from_stores(
            staged.table(AgcTable::CityRoster),
            staged.table(AgcTable::CityCounters),
            staged.table(AgcTable::CityJournal),
        )
        .unwrap();
        c.write_genesis_roster().unwrap();
        c.begin_block(0).unwrap();
        c.commit_block().unwrap();
        staged.commit().unwrap();
        (staged, c)
    }
    fn the_block(c: &mut CityCounters) {
        let city = city_in(2);
        c.begin_block(1).unwrap();
        c.open_epoch_all(24).unwrap();
        c.credit(city, 5).unwrap();
        let mut a = Award::new(1_000 * COIN, 100);
        c.claim(city, &mut a, 24).unwrap();
        c.release_tranche(city, &mut a, 2_500, 24).unwrap();
        c.commit_block().unwrap();
    }
    let (twin_chain, mut twin) = engine();
    the_block(&mut twin);
    let n = twin_chain.staged_len();
    assert!(n > ROSTER_LEN, "every city's cap row is in the one batch: {n} writes");
    let post = {
        twin_chain.commit().unwrap();
        twin_chain.snapshot().unwrap()
    };
    let samples: Vec<usize> = (0..=n).step_by(1_999).chain([n - 1, n]).collect();
    for i in samples {
        let (staged, mut c) = engine();
        let pre = staged.snapshot().unwrap();
        the_block(&mut c);
        staged.inject_fault_at(Some(i));
        assert!(staged.commit().is_err(), "a fault at write {i}");
        staged.discard();
        assert_eq!(staged.snapshot().unwrap(), pre, "a fault at write {i} left the store between");
        // The same block then lands whole.
        let mut again = CityCounters::from_stores(
            staged.table(AgcTable::CityRoster),
            staged.table(AgcTable::CityCounters),
            staged.table(AgcTable::CityJournal),
        )
        .unwrap();
        the_block(&mut again);
        staged.commit().unwrap();
        assert_eq!(staged.snapshot().unwrap(), post, "after a fault at write {i} the block lands as it would have");
    }
}

// ============================================================================================================================
// Story 11.1 (D-209): the node has exactly one cap, and it is a plain 10 %.
// ============================================================================================================================

/// A tiny deterministic generator, so the walk is "random" and replayable.
struct Lcg(u64);
impl Lcg {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        self.0 >> 33
    }
}

/// **Differential (I1, I3).** Over a randomised walk of epochs (across a term boundary), credits, claims and releases, the node's
/// stored `epoch_cap` for every city equals `Treasury::cap_for(available, epoch)` AND `available * 10 / 100`, where `available` is
/// read just before the epoch is opened. One block a step; the rows are committed each time.
#[test]
fn the_stored_cap_equals_the_models_cap_and_a_plain_ten_percent_over_a_random_walk() {
    use phase1_math::DECISION_TERM_EPOCHS as T;
    let mut rng = Lcg(0x11_1);
    let mut c = genesis();
    let cities: Vec<u32> = (0..5u8).map(city_in).collect();
    let mut height = 0u64;
    // Strictly increasing epochs: random gaps early on, then the term boundary and both neighbours opened explicitly.
    let mut epochs = Vec::new();
    let mut e = 0u32;
    while e + 41 < T - 2 {
        e += 1 + (rng.next() % 40) as u32;
        epochs.push(e);
    }
    epochs.extend([T - 2, T - 1, T, T + 1, T + 2, T + 3]);
    for epoch in epochs {
        height += 1;
        c.begin_block(height).unwrap();
        for &city in &cities {
            let before = c.available(city, epoch).unwrap();
            let model = c.treasury_of(city).unwrap().cap_for(before, epoch);
            c.open_epoch(city, epoch).unwrap();
            let stored = row(&c, city).epoch_cap;
            assert_eq!(stored, model, "city {city} epoch {epoch}: the node's cap is the model's");
            assert_eq!(stored, before * 10 / 100, "city {city} epoch {epoch}: and a plain 10 % of available");
            // Real activity: a credit, then a claim of a random part of the cap, released at random.
            c.credit(city, u128::from(rng.next() % 1_000) * COIN).unwrap();
            let amount = stored * u128::from(rng.next() % 101) / 100;
            if amount > 0 {
                let mut a = Award::new(amount, epoch + 6);
                c.claim(city, &mut a, epoch).unwrap();
                if rng.next() % 2 == 0 {
                    c.release_tranche_minting(city, &mut a, 10_000, epoch).unwrap();
                }
            }
            assert_eq!(row(&c, city).epoch_cap, stored, "claims and credits never move the frozen cap");
        }
        c.commit_block().unwrap();
    }
}

/// **Reorg (I3).** A node that rewinds across an `open_epoch` and re-opens it gets the same `epoch_cap` it had.
#[test]
fn a_rewind_across_open_epoch_reopens_to_the_same_cap() {
    let city = city_in(3);
    let mut c = genesis();
    c.begin_block(1).unwrap();
    c.credit(city, 7 * COIN).unwrap();
    c.commit_block().unwrap();
    c.begin_block(2).unwrap();
    c.open_epoch(city, 5).unwrap();
    let cap = row(&c, city).epoch_cap;
    assert_eq!(cap, c.available(city, 5).unwrap() * 10 / 100);
    c.commit_block().unwrap();
    c.rollback_to(1).unwrap();
    assert_eq!(row(&c, city).cap_epoch, None, "the open is undone");
    c.begin_block(2).unwrap();
    c.open_epoch(city, 5).unwrap();
    assert_eq!(row(&c, city).epoch_cap, cap, "re-opened to the same cap");
}

/// **Static guard (I2, I4; the pattern of D-125's grep tests).** No non-test node source may name `ANNUAL_DEPOSIT` at all (comments aside: the node
/// takes deposits from `phase1_math`), and no source may reintroduce a floor on `epoch_cap` (`.max(` on a cap, or `/ 12` beside `cap`).
/// ⛔ Story 1.24 (D-809 item 7): nor may it call `phase1_math::zone_amount` outside its two legitimate sites (the genesis manifest's ladder row and an
/// added city's display-zone check in `foundation/term.rs`): a city's rate is its own frozen amount (`CityRecord::genesis_rate`), never its zone's.
/// A planted violation fails with the file and line.
#[test]
fn no_node_source_reintroduces_a_cap_floor() {
    fn scan(dir: &std::path::Path, out: &mut Vec<String>) {
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.is_dir() {
                scan(&p, out);
                continue;
            }
            if p.extension().map_or(true, |x| x != "rs") {
                continue;
            }
            let name = p.to_string_lossy().to_string();
            // Test files may name the floor to say it is gone; the guard covers the code the node runs.
            if name.contains("/tests") || name.ends_with("tests.rs") {
                continue;
            }
            for (i, line) in std::fs::read_to_string(&p).unwrap().lines().enumerate() {
                let t = line.trim();
                if t.starts_with("//") {
                    continue;
                }
                let lower = t.to_lowercase();
                let cap_line = lower.contains("epoch_cap") || lower.contains("cap_for");
                let zone_amount_site = name.ends_with("blocks/genesis_manifest.rs") || name.ends_with("chain_storage/foundation/term.rs");
                if t.contains("ANNUAL_DEPOSIT") ||
                    (t.contains("zone_amount(") && !zone_amount_site) ||
                    (cap_line && (t.contains(".max(") || t.contains("/ 12")))
                {
                    out.push(format!("{name}:{}: {t}", i + 1));
                }
            }
        }
    }
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = Vec::new();
    scan(&src, &mut found);
    assert!(found.is_empty(), "a cap floor (D-209 withdrew it) appears in node source:\n{}", found.join("\n"));
}


/// Story 10.5 (D-214): a chain that removes no city journals the bytes it always did, and a before-image of a REMOVED row is restored by the trailer.
#[test]
fn the_journal_is_unchanged_without_a_removal_and_a_removed_before_image_comes_back() {
    let plain = vec![(3u32, CityState { demurrage_in: 7, ..CityState::default() }), (9, CityState::default())];
    assert_eq!(encode_journal(&plain).unwrap(), ser(&plain).unwrap(), "no trailer, and the flag is not a field of the bincode");
    assert_eq!(decode_journal(&encode_journal(&plain).unwrap()).unwrap(), plain);
    let with = vec![
        (3u32, CityState { demurrage_in: 7, removed_epoch: Some(300), ..CityState::default() }),
        (9, CityState::default()),
    ];
    let bytes = encode_journal(&with).unwrap();
    assert!(bytes.len() > ser(&with).unwrap().len(), "a removed row's before-image has a trailer");
    assert_eq!(decode_journal(&bytes).unwrap(), with);
    // A trailer naming a city the record does not hold, and bytes after the trailer, are refused.
    let mut stray = ser(&plain).unwrap();
    stray.extend_from_slice(&ser(&vec![(4u32, 300u32)]).unwrap());
    assert!(matches!(decode_journal(&stray), Err(CityError::Serde(_))));
    let mut extra = bytes.clone();
    extra.push(0);
    assert!(matches!(decode_journal(&extra), Err(CityError::Serde(_))));
}
