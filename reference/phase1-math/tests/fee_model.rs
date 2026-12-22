//! Story 1.7 (D-25, D-30, D-31) and Story 2.6 (D-34): the fee/median-width/penalty arithmetic,
//! checked against `bench/fee_model/median_sim.py` and `bench/fee_model/penalty_in_fees.py` —
//! the design's own reproductions. A mismatch here means this Rust is not the design's arithmetic.

use phase1_math::*;

// ─────────────────────────────────────────────────────────────────────────
// median_sim.py: the majority-miner simulation, ported. One miner mines every block (the fastest
// a majority can move the long window); `policy = "max"` mines `min(2M, ceiling)` every block.
// ─────────────────────────────────────────────────────────────────────────

const CEIL: u128 = BLOCK_CEILING_BYTES;

/// The long-term median **by position**, exactly `median_sim.py`'s `ordered=True` fast path: valid
/// only because the "max"-policy 100%-miner run keeps the long-term window non-decreasing — enforced
/// live, on every push, by the `assert!` in `run_max_policy`'s loop below (mirroring the Python
/// script's own `raise SystemExit` guard); an `O(n)` re-check here would be redundant and, under
/// `cargo test --release` (this crate's documented invocation), a `debug_assert!` in this position
/// would compile away entirely and check nothing. This avoids re-sorting a 262,800-element window on
/// every one of up to ~1.3M simulated blocks; it is a **test-only performance shortcut**, not a
/// second definition of the median — on a sorted input it returns the exact value `monero_median`
/// would (small-scale parity is checked separately by `monero_median_matches_the_documented_convention`).
fn median_by_position_of_sorted(deque: &std::collections::VecDeque<u128>) -> u128 {
    let n = deque.len();
    if n % 2 == 1 {
        deque[n / 2]
    } else {
        (deque[n / 2 - 1] + deque[n / 2]) / 2
    }
}

/// One block, `max` policy, prefilled windows: pushes `W` into both windows and returns `(M, W)`.
/// Mirrors `median_sim.py::run`'s per-block body exactly, at the code's `SURGE_FACTOR` (3 since Story 17.28, D-919 item 1; it was fixed at 10, D-30's own).
/// `blocks` is the horizon in blocks (Story 17.28: half years are needed, so the horizon is no longer a whole number of years).
fn run_max_policy(blocks: u64) -> (Option<u64>, u128, u128) {
    // Genesis prefill (D-30 item 1): both windows start full of `MEDIAN_FLOOR_BYTES`.
    let mut long_term: std::collections::VecDeque<u128> =
        (0..LONG_WINDOW_BLOCKS).map(|_| MEDIAN_FLOOR_BYTES).collect();
    let mut short: std::collections::VecDeque<u128> =
        (0..SHORT_WINDOW_BLOCKS).map(|_| MEDIAN_FLOOR_BYTES).collect();
    let mut first_ceiling: Option<u64> = None;
    let (mut day1_m, mut day1_w) = (0u128, 0u128);
    for h in 0..=blocks {
        let ml = MEDIAN_FLOOR_BYTES.max(median_by_position_of_sorted(&long_term));
        let ms = monero_median(short.make_contiguous());
        let m = effective_median(ml, ms);
        let cap = max_block_bytes(m);
        let w = cap; // "max" policy: always mine the cap
        if h == BLOCKS_PER_YEAR / 365 - 1 {
            // "day 1" in median_sim.py is recorded at h+1 == one day of blocks (1,440 at 60 s since Story 1.25; 720 at 120 s)
            day1_m = m;
            day1_w = w;
        }
        if w >= CEIL && first_ceiling.is_none() {
            first_ceiling = Some(h);
        }
        short.pop_front();
        short.push_back(w);
        let clamped = clamp_long_term_weight(w, ml);
        assert!(clamped >= *long_term.back().unwrap(), "long-term weights must stay non-decreasing (h={h})");
        long_term.pop_front();
        long_term.push_back(clamped);
    }
    (first_ceiling, day1_m, day1_w)
}

/// `median_sim.py --check`: "778 B, surge 3, max: block the 2^25 B ceiling is reached" == 2,890,802, and day-1 `M` = 81,690 / `W` = 163,380
/// (Story 17.28). History: "surge 10, max: block the 2^29 B ceiling is reached" == 1,182,604, and
/// day-1 `M` = 3,000,000 / `W` = 6,000,000, at D-30's constants. This is the single most load-bearing figure in
/// `docs/fees.md`'s D-25/D-30 case, so it is reproduced exactly, not just to a tolerance.
#[test]
fn reaches_the_ceiling_at_the_exact_block_docs_fees_md_records() {
    // Story 17.28: the horizon is 6.5 years (the figure at 3 is 5.5 years, plus one); it was 5 years at the factor 10. LONG_WINDOW_BLOCKS == a year of blocks (D-21/D-31).
    let (first_ceiling, day1_m, day1_w) = run_max_policy(LONG_WINDOW_BLOCKS * 13 / 2);
    // Story 14.8: on the 778 B basis (floor 27,230 B, ceiling 2^26 B) the ceiling is NOT reached in 5 years
    // (`median_sim.py --basis778`, docs/fees.md section 9); it was block 1,182,604 and day-1 M/W 3,000,000/6,000,000 at 300,000 B and 2^29 B.
    // Story 1.25 (D-815 section 1): at 60 s, with the floor kept at 27,230 B a block and the ceiling at 2^25, a sustained majority reaches the ceiling at
    // block 2,102,405 (4.0 years); at 120 s and 2^26 it was 5.0 years (block 1,314,003, just past this test's 5-year horizon). One doubling sooner, because
    // the kept floor starts the climb at twice the bytes a second (the floor's named cost, docs/fees.md section 9).
    // ⭐ Story 17.28 (D-919 item 1, B3 (b)): at `SURGE_FACTOR` 3 the climb is longer: the ceiling is reached at block 2,890,802 (5.500004 years), by
    // `median_sim.run(3, 8, "max", zm=27230, ceil=2**25, lt_window=525_600)` (the same call at surge 10 gives Story 1.25's 2,102,405, 4.000010 years);
    // day-1 M is 3 x the floor, 81,690 B, and W = 2M, 163,380 B (272,300 B and 544,600 B at 10). `[DERIVED]` by the simulator, never by hand.
    assert_eq!(first_ceiling, Some(2_890_802));
    assert_eq!(day1_m, 81_690);
    assert_eq!(day1_w, 163_380);
}

/// Without the genesis prefill, a majority miner reaches the ceiling almost immediately (D-30
/// item 1's whole reason to exist) — `median_sim.py --check`'s "778 B, no prefill, surge 3, max: block the ceiling is reached" == 1,051 since Story 17.28
/// ("no prefill, max: block ... == 359" was the first figure, at D-30's constants and the factor 10).
#[test]
fn without_the_prefill_the_ceiling_is_reached_almost_immediately() {
    let mut long_term: Vec<u128> = Vec::new();
    let mut short: std::collections::VecDeque<u128> = std::collections::VecDeque::new();
    let mut first_ceiling: Option<u64> = None;
    // Story 17.28: 1,500 blocks, not 1,000, because at the factor 3 the climb takes 1,051 (355 at 10).
    for h in 0..=1500u64 {
        let ml = if long_term.is_empty() {
            MEDIAN_FLOOR_BYTES
        } else {
            long_term_median(&long_term)
        };
        let ms = if short.is_empty() {
            MEDIAN_FLOOR_BYTES
        } else {
            monero_median(short.make_contiguous())
        };
        let m = effective_median(ml, ms);
        let cap = max_block_bytes(m);
        let w = cap;
        if w >= CEIL && first_ceiling.is_none() {
            first_ceiling = Some(h);
            break;
        }
        short.push_back(w);
        if short.len() as u64 > SHORT_WINDOW_BLOCKS {
            short.pop_front();
        }
        long_term.push(clamp_long_term_weight(w, ml));
        if long_term.len() as u64 > LONG_WINDOW_BLOCKS {
            long_term.remove(0);
        }
    }
    // ⭐ Story 17.28 (D-919 item 1, B3 (b)): at `SURGE_FACTOR` 3, `median_sim.run(3, 0.02, "max", prefill=False, zm=27230, ceil=2**25, lt_window=525_600)`
    // gives 1,051 (the same call at 10 gives 355, Story 1.25's pin, so the parameters are right). `[DERIVED]` by the simulator. Still "almost
    // immediately": under a day of 60 s blocks, against 5.5 years with the prefill.
    assert_eq!(first_ceiling, Some(1_051)); // was 355 at the factor 10. Story 1.25: 355 at 60 s (2^25, short window 200); 540 at 120 s on the 778 B basis; 359 at 300,000 B and 2^29 B
}

/// `monero_median`'s two conventions: odd length picks the true middle; even length floors the
/// mean of the two middle values (never rounds up, never uses floats).
#[test]
fn monero_median_matches_the_documented_convention() {
    assert_eq!(monero_median(&[5]), 5);
    assert_eq!(monero_median(&[1, 2, 3]), 2);
    assert_eq!(monero_median(&[3, 1, 2]), 2, "unsorted input is sorted first");
    assert_eq!(monero_median(&[1, 2]), 1, "floor((1+2)/2) = 1, not 2");
    assert_eq!(monero_median(&[1, 2, 3, 4]), 2, "floor((2+3)/2) = 2");
    assert_eq!(monero_median(&[1, 2, 3, 100]), 2, "the mean of the middle two, not of all four");
}

#[test]
#[should_panic(expected = "empty window")]
fn monero_median_refuses_an_empty_window() {
    monero_median(&[]);
}

/// The effective median is never below the floor, tracks whichever of `Ml`/`Ms` is larger, and is
/// capped at `SURGE_FACTOR * Ml` (D-30's surge cap).
#[test]
fn effective_median_floors_tracks_and_caps() {
    assert_eq!(effective_median(MEDIAN_FLOOR_BYTES, MEDIAN_FLOOR_BYTES), MEDIAN_FLOOR_BYTES);
    // Ms far below Ml: M tracks Ml (never falls below the long-term median).
    assert_eq!(effective_median(1_000_000, 1), 1_000_000);
    // Ms far above Ml: capped at 3x Ml, not free to run to Ms (Story 17.28, D-919 item 1; it was 10x Ml, 10,000,000, at the factor 10).
    assert_eq!(effective_median(1_000_000, 50_000_000), 3_000_000);
    // Never below the genesis floor even if both medians are impossibly low (defensive; the real
    // windows can never go below MEDIAN_FLOOR_BYTES given the clamp, but the function itself must
    // still floor independently).
    assert_eq!(effective_median(0, 0), MEDIAN_FLOOR_BYTES);
}

/// ⭐ **Story 17.28 (D-919 item 1, B3 (b)): the surge cap is 3 times the long-term median.** Every `(ml, ms, M)` row of
/// `bench/fee_model/effective_median_surge3.tsv` (hand-derived from `max(27,230, min(max(ml, ms), 3 x ml))`, and read by `h8_sim.py --check` too, so the
/// Rust and the Python are held to one file) equals `effective_median`; and a block at the surge cap with `Ml` at the floor weighs at most 163,380 B.
#[test]
fn story_17_28_the_surge_cap_is_three_times_the_long_median() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../bench/fee_model/effective_median_surge3.tsv");
    let text = std::fs::read_to_string(path).expect("bench/fee_model/effective_median_surge3.tsv");
    let mut rows = 0;
    for line in text.lines() {
        let data = line.split('#').next().unwrap().trim();
        if data.is_empty() {
            continue;
        }
        let v: Vec<u128> = data.split_whitespace().map(|x| x.parse().expect("an integer")).collect();
        assert_eq!(v.len(), 3, "a row is ml, ms, effective_median: {line:?}");
        assert_eq!(effective_median(v[0], v[1]), v[2], "effective_median({}, {}) against the table's {}", v[0], v[1], v[2]);
        rows += 1;
    }
    assert!(rows >= 10, "the table has {rows} rows, fewer than the ten the spec asks");
    // The surge cap at the floor, and the block it allows.
    let at_the_surge = effective_median(MEDIAN_FLOOR_BYTES, u128::from(u64::MAX));
    assert_eq!(at_the_surge, 81_690, "3 x the 27,230 B floor");
    assert_eq!(at_the_surge, SURGE_FACTOR * MEDIAN_FLOOR_BYTES);
    assert_eq!(max_block_bytes(at_the_surge), 163_380, "a block at the surge cap with Ml at the floor (544,600 B at the factor 10)");
}

#[test]
fn max_block_bytes_is_twice_the_median_capped_at_the_ceiling() {
    assert_eq!(max_block_bytes(MEDIAN_FLOOR_BYTES), 54_460);
    assert_eq!(max_block_bytes(CEIL), CEIL, "2x the ceiling clamps back down to the ceiling");
}

#[test]
fn long_term_weight_clamp_matches_the_one_point_seven_factor() {
    let ml = 1_000_000u128;
    assert_eq!(clamp_long_term_weight(0, ml), ml * 10 / 17); // below the lower bound: clamps up
    assert_eq!(clamp_long_term_weight(u128::MAX / 1000, ml), ml + ml * 7 / 10); // clamps down
    assert_eq!(clamp_long_term_weight(ml, ml), ml); // inside the range: unchanged
}

// ─────────────────────────────────────────────────────────────────────────
// penalty_in_fees.py: D-34's width penalty, burned from fees, never from the block reward.
// ─────────────────────────────────────────────────────────────────────────

/// Claim 1: `P <= C1 * (W - M)` for every `W` in `[M, 2M]`, at several medians — the block reward
/// is never touched by the penalty, only the fees above the median are ever at risk.
#[test]
fn width_penalty_never_exceeds_the_fees_above_the_median() {
    for &m in &[MEDIAN_FLOOR_BYTES, 1_000_000, 3_000_000, 50_000_000] {
        let mut w = m;
        while w <= 2 * m {
            assert!(
                width_penalty_within_fees_above_median(w, m),
                "penalty {} exceeds C1*(w-m) at w={w}, m={m}",
                width_penalty(w, m)
            );
            w += (m / 997).max(1);
        }
    }
}

#[test]
fn width_penalty_is_zero_at_and_below_the_median() {
    assert_eq!(width_penalty(MEDIAN_FLOOR_BYTES, MEDIAN_FLOOR_BYTES), 0);
    assert_eq!(width_penalty(1, MEDIAN_FLOOR_BYTES), 0);
    assert_eq!(width_penalty(0, MEDIAN_FLOOR_BYTES), 0);
}

/// `penalty_in_fees.py`'s worked example: at the genesis floor (M = 27,230), a block widened all
/// the way to the cap (2M = 54,460) pays penalty `C1 * (27,230)^2 / 27,230 = C1 * 27,230`.
#[test]
fn width_penalty_worked_example_at_the_genesis_floor() {
    let m = MEDIAN_FLOOR_BYTES;
    let w = max_block_bytes(m);
    assert_eq!(w, 54_460);
    assert_eq!(width_penalty(w, m), WIDTH_PENALTY_C1 * 27_230);
}

/// Story 14.8 (must-pass "the constants moved together"): **the width penalty at the block ceiling**, computed with no u128 overflow. The widest
/// block is `BLOCK_CEILING_BYTES` (2^26, D-142); the largest `d = w - m` a legal block reaches is at `m = ceiling / 2`, `w = max_block_bytes(m) =
/// ceiling`, where the penalty is exactly `C1 * ceiling / 2`; at `m = ceiling` the block cannot be wider than its median and the penalty is 0.
/// The product `C1 * d * d` is checked against `u128` with `checked_mul` at the comment's own bound (`d <= 2^26`), and claim 1 holds at every
/// median sampled up to the ceiling.
#[test]
fn width_penalty_at_the_block_ceiling_is_exact_and_cannot_overflow() {
    assert_eq!(BLOCK_CEILING_BYTES, 1 << 25); // Story 1.25 (D-815 §1): 2^26 at 120 s
    assert_eq!(WIDTH_PENALTY_C1, 894);
    // The comment's bound: C1 * (2^26)^2 fits u128 with room to spare (< 2^62).
    let bound = WIDTH_PENALTY_C1.checked_mul(BLOCK_CEILING_BYTES).and_then(|x| x.checked_mul(BLOCK_CEILING_BYTES)).expect("no overflow");
    assert!(bound < 1u128 << 62, "{bound}");
    // The widest legal excess: median half the ceiling, block at the ceiling.
    let m = BLOCK_CEILING_BYTES / 2;
    let w = max_block_bytes(m);
    assert_eq!(w, BLOCK_CEILING_BYTES);
    assert_eq!(width_penalty(w, m), WIDTH_PENALTY_C1 * m, "C1 * d^2 / m with d = m");
    assert!(width_penalty_within_fees_above_median(w, m));
    // A median at (or above) the ceiling: no block is wider than it, so no penalty.
    assert_eq!(max_block_bytes(BLOCK_CEILING_BYTES), BLOCK_CEILING_BYTES);
    assert_eq!(width_penalty(BLOCK_CEILING_BYTES, BLOCK_CEILING_BYTES), 0);
    assert_eq!(width_penalty(BLOCK_CEILING_BYTES, BLOCK_CEILING_BYTES * 2), 0);
    // Every median from the floor to the ceiling: the widest block it allows pays a penalty within the fees above the median, and the
    // fee floor on those bytes covers it.
    let mut m = MEDIAN_FLOOR_BYTES;
    while m <= BLOCK_CEILING_BYTES {
        let w = max_block_bytes(m);
        assert!(w <= BLOCK_CEILING_BYTES);
        let p = width_penalty(w, m);
        assert!(width_penalty_within_fees_above_median(w, m), "m={m} w={w} p={p}");
        assert!(FEE_PRICE_PER_BYTE * w >= p, "m={m}");
        m = m * 5 / 4 + 1;
    }
}

/// D-34's `coinbase_with_width_penalty`: at or below the median, the coinbase is exactly `R + fees`
/// (no penalty at all); above it, the penalty comes out of fees and never touches `R`.
#[test]
fn coinbase_with_width_penalty_never_reduces_the_base_reward() {
    let (r, fees, m) = (block_reward(0), 10_000_000_000u128, MEDIAN_FLOOR_BYTES);
    assert_eq!(coinbase_with_width_penalty(r, fees, m, m), Some(r + fees), "no penalty at the median");
    let w = max_block_bytes(m);
    let p = width_penalty(w, m);
    assert!(p > 0 && p < fees, "the test's fee pool must be big enough to pay the penalty and leave a remainder");
    assert_eq!(coinbase_with_width_penalty(r, fees, w, m), Some(r + fees - p));
    // Fees too small to cover the penalty: the coinbase must refuse, not go negative or wrap.
    assert_eq!(coinbase_with_width_penalty(r, p - 1, w, m), None);
}

/// The fee floor is what makes `fees >= C1 * (W - M)` hold for every honestly-built block: every
/// included transaction pays at least `FEE_PRICE_PER_BYTE` per byte of its own size, so the block's
/// total fee is at least `FEE_PRICE_PER_BYTE * W`, which already covers `C1 * (W - M)` since
/// `C1 == FEE_PRICE_PER_BYTE` and `W >= W - M`.
#[test]
fn the_fee_floor_always_covers_the_width_penalty() {
    for &m in &[MEDIAN_FLOOR_BYTES, 1_000_000, 3_000_000] {
        let w = max_block_bytes(m);
        let fees_at_floor = FEE_PRICE_PER_BYTE * w;
        assert!(fees_at_floor >= width_penalty(w, m));
    }
}

// ─────────────────────────────────────────────────────────────────────────
// Story 2.6, N-2/FR11: the epoch a block belongs to.
// ─────────────────────────────────────────────────────────────────────────

#[test]
fn epoch_at_height_is_floor_division_by_blocks_per_epoch() {
    assert_eq!(BLOCKS_PER_EPOCH, 43_200); // Story 1.25 (D-805): 21,600 at 120 s
    assert_eq!(epoch_at_height(0), 0);
    assert_eq!(epoch_at_height(1), 0);
    assert_eq!(epoch_at_height(43_199), 0);
    assert_eq!(epoch_at_height(43_200), 1);
    assert_eq!(epoch_at_height(43_201), 1);
    assert_eq!(epoch_at_height(86_400), 2);
}
