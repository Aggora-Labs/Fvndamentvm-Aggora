// Copyright 2026. The AggoraCoin Project
//
// Story 4.4 (D-202): **where binding founder checkpoints end**, `R = min(R_a, R_b)` (`docs/security/launch-security.md` Part A.1).
//
// Pure arithmetic over two per-height consensus numbers the chain index already stores: the accumulated difficulty `A(h)` and
// `already_generated` (`generated_after`). No clock, no external feed, no operator input (A.2). The inputs are passed as accessors so
// the same code judges the followed chain's records and, in a test, any synthetic header sequence or a branch.
//
//   R_a  the first epoch-boundary height h = P*m, m >= 24, at which the 13th smallest (the UPPER median, 0-based index 12) of
//        { E_(m-24) .. E_(m-1) } is >= H, where E_k = floor(W_k / P) and W_k = A(P(k+1)-1) - A(Pk-1), A(-1) = 0.
//        It reads headers up to h-1 only.
//   R_b  the first height at which 10 * already_generated >= 9 * T (integer only). Under D-34 a function of height alone:
//        block 7,650,100 on every network (the emission schedule is not scaled by the epoch length).
//
// `P` is `blocks_per_epoch` of the network (43,200 mainnet since Story 1.25; 1,440 and 10 on testnet and localnet, so the rule is testable).
// A block at height h is validated with binding checkpoints iff h < R; the block at R is the first retired one.
use tari_transaction_components::consensus::consensus_constants::AGC_MAIN_CURVE_TOTAL;

use super::AgcStateError;

/// The window of epochs the median is taken over (D-29's N).
pub const MEDIAN_EPOCHS: u64 = 24;
/// 0-based index of the upper median (the 13th smallest) of 24 sorted values (`launch-security.md` A.1, P-1).
pub const UPPER_MEDIAN_INDEX: usize = 12;

/// Which triggers have fired on the chain read, and where.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Retirement {
    /// `R_a`, the epoch-boundary height at which the hashrate median first reached `H`.
    pub r_a: Option<u64>,
    /// `R_b`, the first height at which 90% of the main curve was minted.
    pub r_b: Option<u64>,
}

impl Retirement {
    /// `R = min(R_a, R_b)`, or `None` ("infinity") while neither has fired.
    pub fn height(&self) -> Option<u64> {
        match (self.r_a, self.r_b) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

/// `R_b` is satisfied by `generated` (the total after the block just minted).
pub fn r_b_holds(generated: u128) -> bool {
    generated.saturating_mul(10) >= AGC_MAIN_CURVE_TOTAL.saturating_mul(9)
}

/// Compute `R_a` and `R_b` on the chain whose heights `0..=tip` the accessors answer for. `accumulated(h)` is `A(h)` and `generated(h)`
/// is `already_generated` after block `h`; either returning `None` for a height at or below `tip` is a corrupt index.
pub fn compute(
    blocks_per_epoch: u64,
    h: u64,
    tip: u64,
    accumulated: impl Fn(u64) -> Result<Option<u128>, AgcStateError>,
    generated: impl Fn(u64) -> Result<Option<u128>, AgcStateError>,
) -> Result<Retirement, AgcStateError> {
    let missing = |what: &str, height: u64| AgcStateError::CorruptRecord(format!("retirement rule: no {what} at height {height}"));
    let mut out = Retirement::default();

    // R_b: `generated` never decreases with height, so the first height that satisfies it is found by bisection (O(log tip) reads).
    let reads = |height: u64| generated(height)?.ok_or_else(|| missing("already_generated", height));
    if r_b_holds(reads(tip)?) {
        let (mut lo, mut hi) = (0u64, tip); // invariant: the answer is in (lo, hi], and `hi` satisfies it
        if r_b_holds(reads(0)?) {
            out.r_b = Some(0);
        } else {
            while hi - lo > 1 {
                let mid = lo + (hi - lo) / 2;
                if r_b_holds(reads(mid)?) {
                    hi = mid;
                } else {
                    lo = mid;
                }
            }
            out.r_b = Some(hi);
        }
    }

    // R_a: `ends[j]` = A(P*j - 1), the accumulated difficulty at the end of epoch j-1 (`ends[0]` = A(-1) = 0). Epoch j-1 is complete
    // once P*j - 1 <= tip. One read per epoch, so the whole scan is O(tip / P).
    let p = blocks_per_epoch;
    if p == 0 {
        return Ok(out);
    }
    let complete = tip.saturating_add(1) / p; // epochs fully inside heights 0..=tip
    let mut ends: Vec<u128> = Vec::with_capacity(complete as usize + 1);
    ends.push(0);
    for j in 1..=complete {
        let height = p * j - 1;
        ends.push(accumulated(height)?.ok_or_else(|| missing("accumulated difficulty", height))?);
    }
    let mean = |k: usize| ends[k + 1].saturating_sub(ends[k]) / u128::from(p); // E_k
    let mut m = MEDIAN_EPOCHS;
    while m <= complete {
        let mut window: Vec<u128> = (m - MEDIAN_EPOCHS..m).map(|k| mean(k as usize)).collect();
        window.sort_unstable();
        if window[UPPER_MEDIAN_INDEX] >= u128::from(h) {
            out.r_a = Some(p * m);
            break; // the FIRST boundary, and a latch: nothing later moves it
        }
        m += 1;
    }
    Ok(out)
}

/// Story 26.2 (D-919, D-925): the rules of this file that the genesis manifest carries, each read from the constant itself.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    vec![
        ("MEDIAN_EPOCHS", MEDIAN_EPOCHS.to_string()),
        ("UPPER_MEDIAN_INDEX", UPPER_MEDIAN_INDEX.to_string()),
    ]
}

/// Story 26.10: the two retirement clauses on scripted chain indexes: each threshold one below and at, and the median's index.
pub(crate) fn kat_retirement(k: &mut crate::blocks::genesis_kats::Kat) {
    let edge = AGC_MAIN_CURVE_TOTAL.saturating_mul(9) / 10;
    for generated in [0, edge.saturating_sub(1), edge, edge.saturating_add(1), u128::MAX] {
        k.flag(r_b_holds(generated));
    }
    // Ten blocks an epoch. Epoch `e` has a mean difficulty of `(e % 24) + 1` for `e` under 24, then 100.
    let p = 10u64;
    let mean = |e: u64| if e < 24 { u128::from((e * 7) % 24 + 1) } else { 100 };
    let accumulated = |height: u64| {
        let (full, rest) = (height.saturating_add(1) / p, height.saturating_add(1) % p);
        let sum: u128 = (0..full).map(|e| mean(e) * u128::from(p)).sum();
        Ok(Some(sum + mean(full) * u128::from(rest)))
    };
    let generated = |height: u64| Ok(Some((edge / 1_000).saturating_mul(u128::from(height))));
    for (blocks_per_epoch, h, tip) in
        [(p, 12, 239u64), (p, 13, 239), (p, 14, 239), (p, 14, 249), (p, 100, 500), (p, 101, 500), (p, 1, 238), (0, 1, 500), (p, 1, 999), (p, 1, 1_001)]
    {
        match compute(blocks_per_epoch, h, tip, accumulated, generated) {
            Ok(r) => {
                k.onum(r.r_a);
                k.onum(r.r_b);
                k.onum(r.height());
            },
            Err(_) => k.flag(false),
        }
    }
    k.flag(compute(p, 1, 500, |_| Ok(None), generated).is_ok());
    k.flag(compute(p, 1, 500, accumulated, |_| Ok(None)).is_ok());
}
