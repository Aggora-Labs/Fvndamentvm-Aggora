//! Story 16.5 (category 05, DW-830): constants that depend on each other are tested together.
//!
//! **DW-830 was a limit derived from a constant that moved under it.** D-142 cut the median floor from 300,000 B to 27,230 B; the Mechanism 3 budget is a
//! percentage of the median, so it fell to 1,361 B, under every term chunk and seal, and nothing failed. D-146 added the flat floor
//! (`M3_BLOCK_FLOOR_BYTES`). The 60 s constants story (1.25) will move the block target, the epoch and the per-block figures, so this file puts a net under it.
//!
//! ⛔ `docs/mechanisms.md` §2 is the ONLY definition site. Every test here READS a constant from the crate. The `COUPLED` table pins each one
//! (a tripwire: a change of one unit is red even where a relation has slack), citing its §2 symbol. The RELATIONS stay across the 60 s story; the
//! pins are what a re-derivation must update, in ONE test (`coupling_the_pin_table_equals_the_code`), which names the relation to re-derive.
//!
//! **DW-896 (resolved by Story 17.16, D-829 A3):** Story 1.25 halved only the award limits, so three other per-block counts doubled their rate an
//! hour without a recorded choice. `coupling_the_per_hour_rates_are_kept` now keeps all three: Foundation payments and a city's stage items at
//! their 120 s rate, and term chunks at the recorded doubling.
//!
//! Run: `cargo test --release coupling_`. Test names start `coupling_` so `node/scripts/constants_coupling_mutants.py` can select them.

use phase1_math::*;

/// `[ESTIMATE]` (Story 16.5): the horizon over which a consensus sum must stay inside its type, in years of mainnet blocks.
const HORIZON_YEARS: u128 = 1_000;
/// The block target in seconds (D-805; Story 1.25 moved it from 120 s, so the current target IS the ruled one).
const CURRENT_TARGET_SECONDS: u128 = 60;
/// The target before Story 1.25: the lifetime table below still runs at it too, so a sum that fitted then and not now is seen.
const PREVIOUS_TARGET_SECONDS: u128 = 120;
const SECONDS_PER_YEAR: u128 = 365 * 24 * 3600;
/// The crossover median: 5 % of it is exactly `M3_BLOCK_FLOOR_BYTES`. 655,360 since Story 23.3 (D-846: 32,768 / 5 %; it was 327,680 at a 16,384 floor).
const SHARE_CROSSOVER_MEDIAN: u128 = 655_360;

const ROSTER_CSV: &str = include_str!("../../../Resources/city-zone-roster.csv");

/// (name, value as the code holds it, the `mechanisms.md` §2 symbol). ONE table: a change of any figure is red here, by name.
fn coupled() -> Vec<(&'static str, u128, &'static str)> {
    vec![
        ("MEDIAN_FLOOR_BYTES", MEDIAN_FLOOR_BYTES, "MEDIAN_FLOOR_BYTES"),
        ("BLOCK_CEILING_BYTES", BLOCK_CEILING_BYTES, "BLOCK_CEILING_BYTES"),
        ("SURGE_FACTOR", SURGE_FACTOR, "SURGE_FACTOR"),
        ("M3_BLOCK_SHARE_PERCENT", M3_BLOCK_SHARE_PERCENT, "M3_BLOCK_SHARE"),
        ("M3_BLOCK_FLOOR_BYTES", M3_BLOCK_FLOOR_BYTES, "M3_BLOCK_FLOOR_BYTES"),
        ("MAX_AWARDS_PER_BLOCK", MAX_AWARDS_PER_BLOCK as u128, "MAX_AWARDS_PER_BLOCK"),
        ("MAX_AWARDS_PER_CITY_PER_BLOCK", MAX_AWARDS_PER_CITY_PER_BLOCK as u128, "MAX_AWARDS_PER_CITY_PER_BLOCK"),
        ("MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK", MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK as u128, "MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK"),
        ("MAX_PRUNE_PER_BLOCK", MAX_PRUNE_PER_BLOCK as u128, "MAX_PRUNE_PER_BLOCK"),
        ("MAX_AWARD_EXPIRY_EPOCHS", MAX_AWARD_EXPIRY_EPOCHS as u128, "MAX_AWARD_EXPIRY_EPOCHS"),
        ("FOUNDATION_MAX_PAYMENTS_PER_BLOCK", FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u128, "FOUNDATION_MAX_PAYMENTS_PER_BLOCK"),
        ("FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS", FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS as u128, "FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS"),
        ("TERM_CHUNKS_PER_BLOCK", TERM_CHUNKS_PER_BLOCK as u128, "TERM_CHUNKS_PER_BLOCK"),
        ("TERM_CHUNK_MAX_BYTES", TERM_CHUNK_MAX_BYTES as u128, "TERM_CHUNK_MAX_BYTES"),
        ("TERM_SEAL_MAX_BYTES", TERM_SEAL_MAX_BYTES as u128, "TERM_SEAL_MAX_BYTES"),
        ("REKEY_ITEM_MAX_BYTES", REKEY_ITEM_MAX_BYTES as u128, "REKEY_ITEM_MAX_BYTES"),
        ("REKEY_BATCH_MAX_ENTRIES", REKEY_BATCH_MAX_ENTRIES as u128, "REKEY_BATCH_MAX_ENTRIES"),
        ("TERM_MAX_CHUNKS", TERM_MAX_CHUNKS as u128, "TERM_MAX_CHUNKS"),
        ("TERM_SEAL_MAX_REVISIONS", TERM_SEAL_MAX_REVISIONS as u128, "TERM_SEAL_MAX_REVISIONS"),
        ("REMOVAL_REASON_MAX_BYTES", REMOVAL_REASON_MAX_BYTES as u128, "REMOVAL_REASON_MAX_BYTES"),
        ("REMOVAL_WINDOW_EPOCHS", REMOVAL_WINDOW_EPOCHS as u128, "REMOVAL_WINDOW_EPOCHS"),
        ("DECISION_NOTICE_EPOCHS", DECISION_NOTICE_EPOCHS as u128, "DECISION_NOTICE_EPOCHS"),
        ("DECISION_TERM_EPOCHS", DECISION_TERM_EPOCHS as u128, "DECISION_TERM_EPOCHS"),
        ("CITY_ID_BOUND", CITY_ID_BOUND as u128, "CITY_ID_BOUND"),
        ("BLOCKS_PER_EPOCH", BLOCKS_PER_EPOCH as u128, "AGC_BLOCKS_PER_EPOCH"),
        ("BLOCKS_PER_YEAR", BLOCKS_PER_YEAR as u128, "BLOCKS_PER_YEAR"),
        ("EPOCHS_PER_YEAR", foundation::EPOCHS_PER_YEAR as u128, "EPOCHS_PER_YEAR"),
        ("FOUNDATION_MINT", foundation::FOUNDATION_MINT, "FOUNDATION_MINT"),
        ("CITY_ACCRUAL_CEILING", CITY_ACCRUAL_CEILING, "CITY_ACCRUAL_CEILING"),
        ("TAIL_REWARD", TAIL_REWARD, "TAIL_REWARD"),
        ("EMISSION_SHIFT", EMISSION_SHIFT as u128, "EMISSION_SHIFT"),
        ("FEE_PRICE_PER_BYTE", FEE_PRICE_PER_BYTE, "FEE_PRICE_PER_BYTE"),
        ("SHORT_WINDOW_BLOCKS", SHORT_WINDOW_BLOCKS as u128, "SHORT_WINDOW_BLOCKS"),
        ("LONG_WINDOW_BLOCKS", LONG_WINDOW_BLOCKS as u128, "LONG_WINDOW_BLOCKS"),
    ]
}

/// The expected values, pinned. Literals appear ONCE, here. A mismatch names the §2 symbol.
const PINS: &[(&str, u128)] = &[
    ("MEDIAN_FLOOR_BYTES", 27_230),
    ("BLOCK_CEILING_BYTES", 1 << 25),
    ("SURGE_FACTOR", 3), // Story 17.28 (D-919 item 1, B3 (b)): 3, was 10 (D-30); the relations at `max_block_bytes` and `m3_block_budget` below hold at 3
    ("M3_BLOCK_SHARE_PERCENT", 5),
    ("M3_BLOCK_FLOOR_BYTES", 32_768),
    ("MAX_AWARDS_PER_BLOCK", 32),
    ("MAX_AWARDS_PER_CITY_PER_BLOCK", 2),
    ("MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK", 8),
    ("MAX_PRUNE_PER_BLOCK", 256),
    ("MAX_AWARD_EXPIRY_EPOCHS", 6),
    ("FOUNDATION_MAX_PAYMENTS_PER_BLOCK", 1),
    ("FOUNDATION_PAYMENT_MAX_EXPIRY_BLOCKS", 10_080),
    ("TERM_CHUNKS_PER_BLOCK", 2),
    ("TERM_CHUNK_MAX_BYTES", 4_096),
    ("TERM_SEAL_MAX_BYTES", 24_576),
    ("REKEY_ITEM_MAX_BYTES", 32_768),
    ("REKEY_BATCH_MAX_ENTRIES", 119),
    ("TERM_MAX_CHUNKS", 256),
    ("TERM_SEAL_MAX_REVISIONS", 8),
    ("REMOVAL_REASON_MAX_BYTES", 256),
    ("REMOVAL_WINDOW_EPOCHS", 24),
    ("DECISION_NOTICE_EPOCHS", 12),
    ("DECISION_TERM_EPOCHS", 300),
    ("CITY_ID_BOUND", 65_536),
    ("BLOCKS_PER_EPOCH", 43_200),
    ("BLOCKS_PER_YEAR", 525_600),
    ("EPOCHS_PER_YEAR", 12),
    ("FOUNDATION_MINT", 3_000_000 * 1_000_000_000),
    ("CITY_ACCRUAL_CEILING", 236_732_605 * 1_000_000_000),
    ("TAIL_REWARD", 300 * 1_000_000_000),
    ("EMISSION_SHIFT", 22),
    ("FEE_PRICE_PER_BYTE", 894),
    ("SHORT_WINDOW_BLOCKS", 200),
    ("LONG_WINDOW_BLOCKS", 525_600),
];

#[test]
fn coupling_the_pin_table_equals_the_code() {
    let rows = coupled();
    assert_eq!(rows.len(), PINS.len(), "every coupled constant has exactly one pin row");
    for ((name, value, symbol), (pname, pinned)) in rows.iter().zip(PINS) {
        assert_eq!(name, pname, "row order of COUPLED and PINS differs");
        assert_eq!(
            value, pinned,
            "{name} (mechanisms.md section 2 `{symbol}`) is {value}, pinned {pinned}: if this change is deliberate, re-derive every relation in this file that names it \
             (coupling_* tests) and update the pin in this ONE place (DW-830 was a limit that was not re-derived)"
        );
    }
}

#[test]
fn coupling_the_block_cap_at_the_floor_is_twice_the_floor() {
    assert_eq!(max_block_bytes(MEDIAN_FLOOR_BYTES), 54_460, "RELATION max_block_bytes(floor) = 2 x MEDIAN_FLOOR_BYTES: re-derive the payments (751 B to 1,593 B, Story 24.7a) a floor block carries");
    assert_eq!(max_block_bytes(MEDIAN_FLOOR_BYTES), 2 * MEDIAN_FLOOR_BYTES);
    assert_eq!(max_block_bytes(BLOCK_CEILING_BYTES), BLOCK_CEILING_BYTES, "the cap never exceeds BLOCK_CEILING_BYTES");
    assert_eq!(max_block_bytes(SURGE_FACTOR * MEDIAN_FLOOR_BYTES), 2 * SURGE_FACTOR * MEDIAN_FLOOR_BYTES);
    // At the floor median, after the whole Mechanism 3 budget there is room for at least one payment of the LARGEST size, 1,593 B (a first two-input payment; Story 24.7a,
    // D-909: a bound on BYTES uses the larger length; it was one 778 B payment, D-234): payments always keep the rest.
    assert!(
        max_block_bytes(MEDIAN_FLOOR_BYTES) >= m3_block_budget(MEDIAN_FLOOR_BYTES) + LARGEST_PAYMENT_WIRE_BYTES,
        "RELATION max_block_bytes(floor) - m3_block_budget(floor) >= one 1,593 B payment: Mechanism 3 must never crowd payments out of a floor block"
    );
    // Story 23.3 (D-846): the floor is at most 54,460 - 1,593 = 52,867 (53,682 at 778 B), and 32,768 (four hybrid awards of 8,041 B) is inside it; D-844's 65,536 broke this.
    assert_eq!(max_block_bytes(MEDIAN_FLOOR_BYTES) - LARGEST_PAYMENT_WIRE_BYTES, 52_867);
    assert!(M3_BLOCK_FLOOR_BYTES <= 52_867);
    assert!(4 * 8_041 <= M3_BLOCK_FLOOR_BYTES && 5 * 8_041 > M3_BLOCK_FLOOR_BYTES, "RELATION the floor carries four hybrid awards of 8,041 B and not five");
}

#[test]
fn coupling_the_m3_budget_at_the_floor_the_crossover_and_the_ceiling() {
    assert_eq!(m3_block_budget(MEDIAN_FLOOR_BYTES), M3_BLOCK_FLOOR_BYTES, "RELATION budget(floor median) = M3_BLOCK_FLOOR_BYTES (5% is only 1,361 B, DW-830)");
    assert_eq!(MEDIAN_FLOOR_BYTES * M3_BLOCK_SHARE_PERCENT / 100, 1_361, "5% of the floor median is under every chunk and seal: the flat floor is what carries them");
    // The crossover: the share equals the flat floor at SHARE_CROSSOVER_MEDIAN.
    assert_eq!(SHARE_CROSSOVER_MEDIAN * M3_BLOCK_SHARE_PERCENT / 100, M3_BLOCK_FLOOR_BYTES, "RELATION crossover median x share = flat floor: re-derive 655,360");
    assert_eq!((SHARE_CROSSOVER_MEDIAN - 1) * M3_BLOCK_SHARE_PERCENT / 100, 32_767);
    assert_eq!(m3_block_budget(SHARE_CROSSOVER_MEDIAN - 1), 32_768);
    assert_eq!(m3_block_budget(SHARE_CROSSOVER_MEDIAN), 32_768);
    assert_eq!(m3_block_budget(SHARE_CROSSOVER_MEDIAN + 20), 32_769, "the share governs from the crossover up");
    assert_eq!(SHARE_CROSSOVER_MEDIAN, M3_BLOCK_FLOOR_BYTES * 100 / M3_BLOCK_SHARE_PERCENT, "RELATION crossover median = floor / 5 %: 655,360 (Story 23.3, D-846)");
    assert_eq!(m3_block_budget(SURGE_FACTOR * MEDIAN_FLOOR_BYTES), M3_BLOCK_FLOOR_BYTES, "the surge cap above the floor is still inside the flat floor");
    assert_eq!(m3_block_budget(BLOCK_CEILING_BYTES), m3_block_budget_ceiling());
    assert_eq!(m3_block_budget_ceiling(), 1_677_721, "RELATION 5% of BLOCK_CEILING_BYTES (2^25 since Story 1.25; 3,355,443 at 2^26): the relay's pre-decode limit derives from it");
    // The budget never decreases as the median grows.
    let mut prev = 0;
    let mut m = 0u128;
    while m <= BLOCK_CEILING_BYTES {
        let b = m3_block_budget(m);
        assert!(b >= prev, "budget fell at median {m}");
        prev = b;
        m += 4_099;
    }
    assert!(m3_block_budget(BLOCK_CEILING_BYTES) >= prev);
}

#[test]
fn coupling_a_full_term_decision_is_exactly_the_floor_budget() {
    // DELIBERATE: a seal plus the chunks a block may carry fill the flat floor to the byte, so a block carrying a whole term decision has no room for
    // an award, a stage action or a Foundation payment. A change to any of the three constants must re-derive this row.
    assert_eq!(
        TERM_SEAL_MAX_BYTES + TERM_CHUNKS_PER_BLOCK * TERM_CHUNK_MAX_BYTES,
        M3_BLOCK_FLOOR_BYTES as usize,
        "RELATION TERM_SEAL_MAX_BYTES + TERM_CHUNKS_PER_BLOCK x TERM_CHUNK_MAX_BYTES = M3_BLOCK_FLOOR_BYTES (24,576 + 2 x 4,096 = 32,768, Story 23.3, D-846): re-derive before moving any of the three (DW-830)"
    );
    assert!(TERM_SEAL_MAX_BYTES as u128 <= m3_block_budget(MEDIAN_FLOOR_BYTES) && TERM_CHUNK_MAX_BYTES as u128 <= m3_block_budget(MEDIAN_FLOOR_BYTES));
}

#[test]
fn coupling_the_term_chunks_hold_every_city_id() {
    // `mechanisms.md` section 2's own derivation of TERM_MAX_CHUNKS: a 12-byte chunk header, a path of up to 8 hashes of 32 bytes, 13 bytes a rate entry.
    const HEADER: usize = 12;
    const PATH_HASHES: usize = 8;
    const HASH: usize = 32;
    const RATE_ENTRY: usize = 13;
    let per_chunk = (TERM_CHUNK_MAX_BYTES - HEADER - PATH_HASHES * HASH) / RATE_ENTRY;
    assert_eq!(per_chunk, 294, "RELATION entries per chunk = (TERM_CHUNK_MAX_BYTES - 12 - 8 x 32) / 13");
    assert_eq!(per_chunk * TERM_MAX_CHUNKS as usize, 75_264);
    assert!(
        per_chunk as u64 * TERM_MAX_CHUNKS as u64 >= CITY_ID_BOUND as u64,
        "RELATION TERM_MAX_CHUNKS x entries per chunk >= CITY_ID_BOUND: a decision must be able to name every city id"
    );
    assert!(1usize << PATH_HASHES >= TERM_MAX_CHUNKS as usize, "a path of 8 hashes spans 256 leaves = TERM_MAX_CHUNKS");
    assert!(REMOVAL_WINDOW_EPOCHS > DECISION_NOTICE_EPOCHS, "the removal window must open before the notice cutoff");
    assert!(CITY_ID_BOUND as usize > 28_414, "headroom for added cities above the genesis roster");
}

#[test]
fn coupling_the_epoch_rate_and_roster_relations() {
    assert_eq!(BLOCKS_PER_EPOCH, 43_200);
    assert_eq!(BLOCKS_PER_EPOCH as u128 * CURRENT_TARGET_SECONDS, 30 * 24 * 3600, "RELATION an epoch is 30 days of blocks at the target (D-805 §3: it stays about a month)");
    assert_eq!(LONG_WINDOW_BLOCKS, BLOCKS_PER_YEAR, "RELATION the long median window is one year of blocks (D-31)");
    assert_eq!(SHORT_WINDOW_BLOCKS as u128 * CURRENT_TARGET_SECONDS, 100 * PREVIOUS_TARGET_SECONDS, "RELATION the short window keeps its wall-clock length (D-815 §1)");
    assert_eq!(
        DECISION_TERM_EPOCHS as u64,
        25 * foundation::EPOCHS_PER_YEAR,
        "RELATION DECISION_TERM_EPOCHS = 25 x EPOCHS_PER_YEAR (a term is 25 years)"
    );
    assert_eq!(EPOCHS_PER_YEAR_CHECK, foundation::EPOCHS_PER_YEAR);
    // The year and the epoch: 12 epochs of 43,200 blocks are 360 days at the 60 s target; BLOCKS_PER_YEAR is a 365-day year. They are NOT equal and nothing may
    // assume so (the Foundation counts epochs, rewards count blocks): the gap is stated, so 1.25's re-derivation sees it.
    assert_eq!(BLOCKS_PER_YEAR as u128, SECONDS_PER_YEAR / CURRENT_TARGET_SECONDS, "RELATION BLOCKS_PER_YEAR = one 365-day year at the current target");
    assert_eq!(foundation::EPOCHS_PER_YEAR * BLOCKS_PER_EPOCH, 518_400);
    // CITY_ACCRUAL_CEILING is the sum of every roster city's frozen agc_per_year.
    let mut lines = ROSTER_CSV.lines();
    assert!(lines.next().unwrap().ends_with("agc_per_year"));
    let mut sum: u128 = 0;
    let mut rows = 0usize;
    for l in lines.filter(|l| !l.is_empty()) {
        // agc_per_year is the last column and never contains a comma.
        let v: u128 = l.rsplit(',').next().unwrap().parse().expect("agc_per_year");
        sum += v;
        rows += 1;
    }
    assert_eq!(rows, 28_414);
    assert_eq!(sum * COIN, CITY_ACCRUAL_CEILING, "RELATION CITY_ACCRUAL_CEILING = sum of the roster's agc_per_year (D-809 item 5)");
    // The epoch the genesis permutation of the Foundation's spill uses: 300 cities a month out of the roster.
    assert!(permutation::FOUNDATION_SPILL_CITIES <= rows);
}
const EPOCHS_PER_YEAR_CHECK: u64 = 12;

/// One row of the lifetime table: a sum's type maximum, its largest per-unit increment and how many units a year can add.
struct Sum {
    name: &'static str,
    type_max: u128,
    per_unit_max: u128,
    units_per_year: u128,
}

#[test]
fn coupling_every_consensus_sum_has_a_stated_lifetime_maximum() {
    // `[ESTIMATE]` horizon: HORIZON_YEARS of mainnet blocks, at BOTH the current target (60 s) and the previous one (120 s).
    let blocks_a_year = |target: u128| SECONDS_PER_YEAR / target;
    let payment_wire: u128 = SMALLEST_PAYMENT_WIRE_BYTES;
    for target in [CURRENT_TARGET_SECONDS, PREVIOUS_TARGET_SECONDS] {
        let blocks = blocks_a_year(target);
        // The most payments the largest block can carry (ceiling block, every byte a 751 B payment, the smallest there is since Story 24.7a; it was 778 B): an upper bound for any per-block count.
        let payments_per_block = BLOCK_CEILING_BYTES / payment_wire;
        let rows = [
            // generated_after (u128): the reward is non-increasing, so its first value bounds every block's.
            Sum { name: "generated_after (block-reward total)", type_max: u128::MAX, per_unit_max: block_reward(0), units_per_year: blocks },
            // the Foundation's cumulative issuance and balance: FOUNDATION_MINT a year (the balance never exceeds it).
            Sum { name: "Foundation cumulative issuance / balance", type_max: u128::MAX, per_unit_max: foundation::FOUNDATION_MINT, units_per_year: foundation::EPOCHS_PER_YEAR as u128 },
            // a city counter (demurrage_in, outflow, encumbered_total, minted): each credit is a u64, at most payments_per_block per block.
            Sum { name: "city counter (demurrage_in at the ceiling block, every payment owing u64::MAX, all to one city)", type_max: u128::MAX, per_unit_max: u64::MAX as u128, units_per_year: blocks * payments_per_block },
            // the sum over all cities of yearly accrual: bounded by CITY_ACCRUAL_CEILING a year.
            Sum { name: "all cities' accrual", type_max: u128::MAX, per_unit_max: CITY_ACCRUAL_CEILING, units_per_year: 1 },
            // heights are u64.
            Sum { name: "height (u64)", type_max: u64::MAX as u128, per_unit_max: 1, units_per_year: blocks },
            // epochs are u32.
            Sum { name: "epoch (u32)", type_max: u32::MAX as u128, per_unit_max: 1, units_per_year: blocks / (BLOCKS_PER_EPOCH as u128 * CURRENT_TARGET_SECONDS / target) },
        ];
        for r in rows {
            let total = r
                .per_unit_max
                .checked_mul(r.units_per_year)
                .and_then(|y| y.checked_mul(HORIZON_YEARS))
                .unwrap_or_else(|| panic!("{} overflows u128 itself at target {target}s over {HORIZON_YEARS} years", r.name));
            assert!(
                total < r.type_max,
                "{}: {total} over {HORIZON_YEARS} years at a {target}s target reaches its type maximum {} (file a DW with the horizon)",
                r.name,
                r.type_max
            );
        }
    }
    // The reward is non-increasing (so `block_reward(0)` bounds every block's), and the Foundation's balance is bounded by its issuance.
    assert!(block_reward(0) >= block_reward(MONEY_SUPPLY / 2) && block_reward(MONEY_SUPPLY / 2) >= block_reward(MONEY_SUPPLY * 2));
    assert_eq!(block_reward(MONEY_SUPPLY * 2), TAIL_REWARD, "past MONEY_SUPPLY the tail is flat forever");
}

#[test]
fn coupling_total_issuance_passes_u64_so_no_single_note_can_hold_the_supply() {
    // `MONEY_SUPPLY` is `u64::MAX`; a note value is a u64 on the wire, so a single note can never hold more than `MONEY_SUPPLY`. The tail (600 AGC a block,
    // forever; 300 AGC a block at 60 s, the same per year) takes total issuance PAST u64::MAX BY DESIGN (Story 8.6): the counters are u128. State when, at the current target, rather than trust prose.
    let blocks = BLOCKS_PER_YEAR as u128;
    let tail_per_year = TAIL_REWARD * blocks;
    // Once the main curve is gone, the whole u64 range again takes this many years of tail: far past the horizon is NOT required, only stated.
    let years_to_double = MONEY_SUPPLY / tail_per_year;
    assert!(years_to_double > 100, "the tail adds a full MONEY_SUPPLY only after {years_to_double} years: re-read the u64 note-value coupling if this falls");
    // Every single minted amount a note or credit can carry is itself a u64 with room: a block reward, a Foundation mint, a city's accrual a year.
    for (name, v) in [
        ("block reward", block_reward(0)),
        ("FOUNDATION_MINT", foundation::FOUNDATION_MINT),
        ("CITY_ACCRUAL_CEILING", CITY_ACCRUAL_CEILING),
    ] {
        assert!(v <= u64::MAX as u128, "{name} must fit a u64 note value");
    }
}

// ---- Story 1.25 (D-815 §1): three couplings the 60 s move exposed. None of them existed: the move could have landed green with a doubled spam day. ----

/// The 1B-wallet design point (D-36): a billion wallets paying once a month, sized per epoch (a month of blocks).
const WALLETS_1B: u128 = 1_000_000_000;
/// One payment's wire bytes (D-234): since Story 24.7a (D-909) the SMALLEST payment, a repeat payment of one input, 751 B (it was 778 B). A bound on a COUNT uses it; the largest
/// (a first two-input payment, 1,593 B) is [`LARGEST_PAYMENT_WIRE_BYTES`], which a bound on BYTES uses.
const PAYMENT_WIRE_BYTES: u128 = SMALLEST_PAYMENT_WIRE_BYTES;
/// The smallest payment on the wire (a one-input payment, flag 0): `validation::payment::PAIR_WIRE_LEN`, held equal by the node's `the_wire_constants_are_d909s`.
const SMALLEST_PAYMENT_WIRE_BYTES: u128 = 751;
/// The largest payment on the wire (a two-input payment behind a trailer, flag 1): `MAX_PAYMENT_WIRE_LEN`.
const LARGEST_PAYMENT_WIRE_BYTES: u128 = 1_593;
/// The per-proof verify time the node's budget assumes: 1.95 ms, the median of `plonk-verifier` (Story 14.5) on the reference machine.
/// ⚠️ PINNED, never measured inside a test (Jean, D-815 §1); the two-machine measurement story (4.8) re-pins it.
const PINNED_VERIFY_NANOS: u128 = 1_950_000;
/// The reference node (D-26, `docs/design.md` §9): 4 cores.
const REFERENCE_CORES: u128 = 4;

/// D-25's formula, `docs/fees.md` §9: `C1 = round(f × tail per block ÷ ceiling)`, f = 10 %. The fee per byte, the tail per block and the ceiling move
/// TOGETHER or not at all: at 60 s the tail halved and the ceiling halved, so the fee per byte stays 894 and nobody's fee moved (D-815 §1).
#[test]
fn coupling_the_fee_follows_the_tail_and_the_ceiling() {
    let (num, den) = (TAIL_REWARD, 10 * BLOCK_CEILING_BYTES); // f × tail ÷ ceiling, f = 1/10
    let rounded = (2 * num + den) / (2 * den); // round half up
    assert_eq!(
        FEE_PRICE_PER_BYTE, rounded,
        "RELATION FEE_PRICE_PER_BYTE = round(0.1 x TAIL_REWARD / BLOCK_CEILING_BYTES): move the three together (D-815 section 1)"
    );
    assert_eq!(WIDTH_PENALTY_C1, FEE_PRICE_PER_BYTE, "D-34: the width penalty constant is numerically the fee per byte");
}

/// The ceiling carries the 1B-wallet block at the target at or under 72 % (D-142's derivation), and it is the SMALLEST power of two that does:
/// a ceiling twice as large doubles what a spammer can force onto every node for the same AGC a byte (I-10, D-26).
#[test]
fn coupling_the_ceiling_carries_the_1b_block() {
    let payments_a_block = WALLETS_1B / BLOCKS_PER_EPOCH as u128; // 23,148 at 60 s (design.md section 9's figure: 46,296 at 120 s)
    let block = payments_a_block * PAYMENT_WIRE_BYTES; // 17,384,148 B (18,009,144 B at the 778 B payment of before Story 24.7a)
    assert_eq!(payments_a_block, 23_148);
    assert!(block * 100 <= 72 * BLOCK_CEILING_BYTES, "RELATION the 1B-wallet block ({block} B) fits the ceiling at or under 72 %");
    assert!(block * 100 > 72 * (BLOCK_CEILING_BYTES / 2), "RELATION the ceiling is the smallest power of two that carries it: half of it would not");
    assert!(BLOCK_CEILING_BYTES.is_power_of_two());
}

/// Story 1.25 (D-816): a limit on the RATE at which new consensus rows are created keeps its per-EPOCH value when the block halves (D-124 section 3.2(a)'s
/// worst case: about 9.68M live award rows, about 2.9 GB). A limit that bounds ONE block's work stays per block (a named exception, like the floor):
/// pruning. ⚠️ Story 1.25 also left stage actions, Foundation payments and term chunks per block; Story 17.16 re-derived them as rates an hour
/// (`coupling_the_per_hour_rates_are_kept`).
#[test]
fn coupling_the_award_rate_per_epoch_is_kept() {
    let per_epoch = MAX_AWARDS_PER_BLOCK as u128 * BLOCKS_PER_EPOCH as u128;
    assert_eq!(per_epoch, 64 * 21_600, "RELATION new awards a network epoch = 64 x 21,600 (the 120 s figure D-124 priced)");
    assert_eq!(MAX_AWARDS_PER_CITY_PER_BLOCK as u128 * BLOCKS_PER_EPOCH as u128, 4 * 21_600, "RELATION a city's new awards an epoch = 4 x 21,600");
}

/// Story 17.16 (D-829 A3, DW-896): the three per-block counts Story 1.25 did not touch, each kept as a RATE PER HOUR against the stated 120 s
/// baseline. Foundation payments (each mints a note) and a city's stage items (a release mints a note) keep their 120 s rate, as D-816 did for
/// awards: 60 an hour and 480 an hour a city. Term chunks are KEPT at 2 a block, a recorded choice, so their rate is DOUBLE the 120 s one
/// (120 an hour against 60): a seal plus 2 chunks is the Mechanism 3 floor to the byte, and a boundary's rows are bounded by `TERM_MAX_CHUNKS`
/// whatever the per-block rate (`mechanisms.md` section 2).
#[test]
fn coupling_the_per_hour_rates_are_kept() {
    let per_hour = |target: u128| 3_600 / target;
    let now = per_hour(CURRENT_TARGET_SECONDS);
    assert_eq!((now, per_hour(PREVIOUS_TARGET_SECONDS)), (60, 30), "RELATION blocks an hour at 60 s and at 120 s");
    assert_eq!(
        FOUNDATION_MAX_PAYMENTS_PER_BLOCK as u128 * now,
        60,
        "RELATION FOUNDATION_MAX_PAYMENTS_PER_BLOCK x blocks an hour = 60 Foundation payments an hour (2 a block at 120 s)"
    );
    assert_eq!(
        MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK as u128 * now,
        480,
        "RELATION MAX_STAGE_ITEMS_PER_CITY_PER_BLOCK x blocks an hour = 480 stage items an hour a city (16 a block at 120 s)"
    );
    let chunks_at_120s: u128 = 2 * 30;
    assert_eq!(chunks_at_120s, 60);
    assert_eq!(
        TERM_CHUNKS_PER_BLOCK as u128 * now,
        2 * chunks_at_120s,
        "RELATION TERM_CHUNKS_PER_BLOCK x blocks an hour = 120 chunks an hour: KEPT at 2 a block, the 120 s rate of 60 doubled on the record (Story 17.16)"
    );
}

/// A ceiling block's proof checks fit inside one block target on the reference 4 cores, at the pinned verify time (DW-802, D-815 §1). Arithmetic on
/// constants: a ceiling of 2^26 at 60 s would take 42 s here and is refused only by the coupling above; this one bounds the cores.
#[test]
fn coupling_a_ceiling_block_checks_inside_the_target() {
    let payments = BLOCK_CEILING_BYTES / PAYMENT_WIRE_BYTES; // 44,679 (43,129 at 778 B)
    let nanos = payments * PINNED_VERIFY_NANOS / REFERENCE_CORES; // about 21.8 s
    assert_eq!(payments, 44_679);
    assert!(
        nanos <= CURRENT_TARGET_SECONDS * 1_000_000_000,
        "RELATION a ceiling block ({payments} payments x {PINNED_VERIFY_NANOS} ns / {REFERENCE_CORES} cores = {nanos} ns) checks inside the {CURRENT_TARGET_SECONDS} s target"
    );
}
