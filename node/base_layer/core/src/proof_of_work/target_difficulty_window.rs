// Copyright 2019. The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::cmp;

use tari_transaction_components::{
    consensus::consensus_constants::AGC_DIFFICULTY_RISE_CAP_PERMILLE,
    tari_proof_of_work::{Difficulty, DifficultyAdjustment},
};
use tari_utilities::epoch_time::EpochTime;

use crate::proof_of_work::{lwma_diff::LinearWeightedMovingAverage, target_difficulty::AdjustedTarget};
/// A window of target difficulties
#[derive(Debug, Clone)]
pub struct TargetDifficultyWindow {
    lwma: LinearWeightedMovingAverage,
    /// The PoW backoff modifier that the next block of this window's algorithm would pay. `1` means no penalty,
    /// which is also the pre-fork value.
    next_modifier: u64,
    /// The per-block rise cap in permille (Story 19.3, D-857 (a)): always [`AGC_DIFFICULTY_RISE_CAP_PERMILLE`], set in [`Self::new`].
    /// A field only so the arithmetic reads one value; there is no setter, no `ConsensusConstants` field and no per-network value.
    rise_cap_permille: u64,
}

impl TargetDifficultyWindow {
    /// Initialize a new `TargetDifficultyWindow`
    pub(crate) fn new(block_window: usize, target_time: u64) -> Result<Self, String> {
        Ok(Self {
            lwma: LinearWeightedMovingAverage::new(block_window, target_time)?,
            next_modifier: 1,
            rise_cap_permille: AGC_DIFFICULTY_RISE_CAP_PERMILLE,
        })
    }

    /// Appends a target difficulty together with the adjusted target the block's proof of work actually had to
    /// clear. If the number of stored difficulties exceeds the block window, the stored difficulty at the front is
    /// removed keeping the size of the stored difficulties equal to the block window.
    #[inline]
    pub fn add_back(&mut self, time: EpochTime, target: Difficulty, adjusted_target: Difficulty) {
        self.lwma.add_back(time, target, adjusted_target);
    }

    /// Prepends a target difficulty together with the adjusted target the block's proof of work actually had to
    /// clear. If the number of stored difficulties exceeds the block window, the stored difficulty at the back is
    /// removed keeping the size of the stored difficulties equal to the block window.
    #[inline]
    pub fn add_front(&mut self, time: EpochTime, target: Difficulty, adjusted_target: Difficulty) {
        self.lwma.add_front(time, target, adjusted_target);
    }

    /// Sets the PoW backoff modifier that the next block of this window's algorithm would pay.
    #[inline]
    pub fn set_next_modifier(&mut self, modifier: u64) {
        self.next_modifier = modifier;
    }

    /// The PoW backoff modifier that the next block of this window's algorithm would pay.
    #[inline]
    pub fn next_modifier(&self) -> u64 {
        self.next_modifier
    }

    /// Resizes the block window, dropping the oldest data points if the window shrank.
    pub fn update_block_window(&mut self, block_window: usize) -> Result<(), String> {
        self.lwma.update_block_window(block_window)
    }

    /// Returns true of the TargetDifficulty has `block_window` data points, otherwise false
    #[inline]
    pub fn is_full(&self) -> bool {
        self.lwma.is_full()
    }

    /// Returns the number of target difficulties in the window
    pub fn len(&self) -> usize {
        self.lwma.num_samples()
    }

    /// Returns true if the window is empty
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.lwma.num_samples() == 0
    }

    /// Calculates the (unadjusted) target difficulty for the current set of target difficulties. This is the value
    /// that accumulates into the total accumulated difficulty and that feeds the LWMA window.
    ///
    /// Story 19.3 (D-857 (a)): the LWMA figure is first capped at [`capped_rise`] over the target RECORDED for the parent (the window's
    /// last entry), then clamped. A window with fewer than two entries has no LWMA figure and gives `min`, as before.
    pub fn calculate(&self, min: Difficulty, max: Difficulty) -> Difficulty {
        self.capped_base(min, max)
    }

    /// The one place the rise cap is applied (both [`Self::calculate`] and [`Self::calculate_pair`] call it, so they cannot differ):
    /// `clamp(min(lwma, capped_rise bound over the parent's recorded target), min, max)`, or `min` with no LWMA figure.
    fn capped_base(&self, min: Difficulty, max: Difficulty) -> Difficulty {
        let raw = match self.lwma.get_difficulty() {
            None => return clamp(min, min, max),
            Some(lwma) => lwma,
        };
        // Neither fallback below can be taken: an LWMA figure needs at least two entries, so the window has a last one; and `capped_rise`
        // returns at most `raw`, at least 1 (the parent's recorded target is at least 1, so `p + 1` is), which `Difficulty::from_u64`
        // accepts. They keep the function total. Each would fail OPEN (the uncapped figure), so a debug or test build stops on it loudly;
        // a release build keeps the same behaviour as before (no panic on a consensus path).
        let capped = match self.lwma.last_target() {
            None => {
                debug_assert!(false, "an LWMA figure with no last entry in the window: the rise cap is not applied");
                raw
            },
            Some(parent) => match Difficulty::from_u64(capped_rise(parent.as_u64(), raw.as_u64(), self.rise_cap_permille)) {
                Ok(d) => d,
                Err(_) => {
                    debug_assert!(false, "the capped figure is not a difficulty: the rise cap is not applied");
                    raw
                },
            },
        };
        clamp(capped, min, max)
    }

    /// Calculates the target difficulty that the next block's proof of work must actually clear, i.e. the target
    /// multiplied by the same-algorithm backoff modifier and then clamped.
    pub fn calculate_adjusted(&self, min: Difficulty, max: Difficulty) -> Difficulty {
        self.calculate_pair(min, max).adjusted
    }

    /// Calculates both the unadjusted and the adjusted target from a single LWMA computation.
    ///
    /// The adjusted target is `clamp(base * m, min, max)` where `base` is the clamped, unadjusted target. Applying
    /// the modifier to the already clamped `base` (rather than to the raw LWMA output) is what makes the adjusted
    /// target recomputable from `base` alone during a database replay, which in turn lets the LWMA record the
    /// *effective* modifier `adjusted / base` for every historical block. The two orders can only differ when the
    /// `min` clamp binds, i.e. when the chain is already sitting on the difficulty floor. Where `min == max` (e.g.
    /// LocalNet) the backoff remains a complete no-op.
    ///
    /// Story 19.3 (D-857 (a)): the order is the rise cap on the LWMA figure first, then the clamp, then the modifier, then
    /// `Difficulty::max()` (the saturating product in [`adjust`]). `base` is what the block's record keeps and what the next block's cap
    /// reads; `adjusted` is the bar the proof of work clears.
    pub fn calculate_pair(&self, min: Difficulty, max: Difficulty) -> AdjustedTarget {
        let base = self.capped_base(min, max);
        AdjustedTarget {
            base,
            adjusted: adjust(base, self.next_modifier, min, max),
        }
    }

    pub fn update_target_time(&mut self, target_time: u64) -> Result<(), String> {
        self.lwma.update_target_time(target_time)
    }
}

/// The per-block rise cap of Story 19.3 (D-855, D-857 (a)), a pure function: the LWMA figure `lwma` limited to
/// `max(floor(parent x permille / 1000), parent + 1)`, all in `u128` with a CHECKED product (on `None`, which no `u64 x u64` reaches,
/// the bound is `u128::MAX`: no wrap, no panic). `parent` is the target the window RECORDED for the parent, never the adjusted one.
/// The result never exceeds `lwma`, so it fits a `u64`. The lab's `candidates::capped_step` (`bench/difficulty_lab`) is its model, with
/// the `min` clamp applied by the caller.
pub fn capped_rise(parent: u64, lwma: u64, permille: u64) -> u64 {
    let p = u128::from(parent);
    let bound = p
        .checked_mul(u128::from(permille))
        .map_or(u128::MAX, |product| product / 1000)
        .max(p + 1);
    let capped = u128::from(lwma).min(bound);
    u64::try_from(capped).unwrap_or(lwma)
}

fn clamp(difficulty: Difficulty, min: Difficulty, max: Difficulty) -> Difficulty {
    cmp::max(min, cmp::min(max, difficulty))
}

/// Applies a PoW backoff modifier to an already clamped target difficulty and clamps the result. See
/// [`TargetDifficultyWindow::calculate_pair`] for why the modifier is applied to the clamped target.
pub fn adjust(base: Difficulty, modifier: u64, min: Difficulty, max: Difficulty) -> Difficulty {
    let adjusted = Difficulty::from_u64(base.as_u64().saturating_mul(modifier)).unwrap_or_else(|_| Difficulty::max());
    clamp(adjusted, min, max)
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn it_calculates_the_target_difficulty() {
        let mut target_difficulties = TargetDifficultyWindow::new(5, 60).unwrap();
        let mut time = Difficulty::from_u64(60).unwrap().as_u64().into();
        target_difficulties.add_back(
            time,
            Difficulty::from_u64(100).unwrap(),
            Difficulty::from_u64(100).unwrap(),
        );
        time = time
            .checked_add(EpochTime::from(Difficulty::from_u64(60).unwrap().as_u64()))
            .unwrap();
        target_difficulties.add_back(
            time,
            Difficulty::from_u64(100).unwrap(),
            Difficulty::from_u64(100).unwrap(),
        );
        time = time
            .checked_add(EpochTime::from(Difficulty::from_u64(60).unwrap().as_u64()))
            .unwrap();
        target_difficulties.add_back(
            time,
            Difficulty::from_u64(100).unwrap(),
            Difficulty::from_u64(100).unwrap(),
        );
        time = time
            .checked_add(EpochTime::from(Difficulty::from_u64(60).unwrap().as_u64()))
            .unwrap();
        target_difficulties.add_back(
            time,
            Difficulty::from_u64(100).unwrap(),
            Difficulty::from_u64(100).unwrap(),
        );

        assert_eq!(
            target_difficulties.calculate(Difficulty::from_u64(1).unwrap(), Difficulty::from_u64(400).unwrap()),
            Difficulty::from_u64(100).unwrap()
        );
    }

    #[test]
    fn it_applies_the_backoff_modifier_before_clamping() {
        let mut target_difficulties = TargetDifficultyWindow::new(5, 60).unwrap();
        let mut time = EpochTime::from(60);
        for _ in 0..5 {
            target_difficulties.add_back(
                time,
                Difficulty::from_u64(100).unwrap(),
                Difficulty::from_u64(100).unwrap(),
            );
            time = time.checked_add(EpochTime::from(60)).unwrap();
        }
        let min = Difficulty::from_u64(1).unwrap();
        let max = Difficulty::from_u64(400).unwrap();

        // No modifier: adjusted == unadjusted
        assert_eq!(target_difficulties.next_modifier(), 1);
        assert_eq!(
            target_difficulties.calculate(min, max),
            Difficulty::from_u64(100).unwrap()
        );
        assert_eq!(
            target_difficulties.calculate_adjusted(min, max),
            Difficulty::from_u64(100).unwrap()
        );

        target_difficulties.set_next_modifier(2);
        // The unadjusted target is untouched, only the adjusted one moves
        assert_eq!(
            target_difficulties.calculate(min, max),
            Difficulty::from_u64(100).unwrap()
        );
        assert_eq!(
            target_difficulties.calculate_adjusted(min, max),
            Difficulty::from_u64(200).unwrap()
        );
        let pair = target_difficulties.calculate_pair(min, max);
        assert_eq!(pair.base, Difficulty::from_u64(100).unwrap());
        assert_eq!(pair.adjusted, Difficulty::from_u64(200).unwrap());

        // The modifier is applied before the clamp, so it saturates at max
        target_difficulties.set_next_modifier(32);
        assert_eq!(target_difficulties.calculate_adjusted(min, max), max);

        // ... and where min == max (e.g. LocalNet) the backoff is a complete no-op
        let fixed = Difficulty::from_u64(1).unwrap();
        assert_eq!(target_difficulties.calculate_adjusted(fixed, fixed), fixed);
        assert_eq!(target_difficulties.calculate(fixed, fixed), fixed);
    }

    // ---- Story 19.3 (D-857 (a)): the 1.010 per-block rise cap ------------------------------------------------------------------------

    use tari_common::configuration::Network;
    use tari_transaction_components::consensus::ConsensusConstants;

    const CAP: u64 = AGC_DIFFICULTY_RISE_CAP_PERMILLE;
    const MAINNET_MIN: u64 = 600_000;

    /// A TRANSCRIPTION of the lab's `candidates::capped_step` (`bench/difficulty_lab/src/candidates.rs`), written here and sharing no
    /// code with the node: `max(min(lwma, max(parent * permille / 1000, parent + 1)), floor)` in `u128`.
    fn lab_capped_step(parent: u64, lwma: u64, permille: u64, floor: u64) -> u64 {
        let p = u128::from(parent);
        let bound = (p * u128::from(permille) / 1000).max(p + 1);
        u64::try_from(u128::from(lwma).min(bound)).expect("at most the lwma figure").max(floor)
    }

    fn d(v: u64) -> Difficulty {
        Difficulty::from_u64(v).unwrap()
    }

    /// The median of the last 11 stamps (the header rule), as `helpers.rs` computes it.
    fn median_of_last_11(stamps: &[u64]) -> u64 {
        let mut v: Vec<u64> = stamps[stamps.len().saturating_sub(11)..].to_vec();
        v.sort_unstable();
        let n = v.len();
        if n % 2 == 1 {
            v[n / 2]
        } else {
            (v[n / 2 - 1] + v[n / 2]) / 2
        }
    }

    fn mainnet() -> ConsensusConstants {
        ConsensusConstants::for_network_at_height(Network::MainNet, 1)
    }

    fn mainnet_window() -> TargetDifficultyWindow {
        let c = mainnet();
        TargetDifficultyWindow::new(
            c.difficulty_block_window() as usize,
            c.pow_target_block_interval(PowAlgorithm::RandomXM),
        )
        .unwrap()
    }

    use tari_transaction_components::tari_proof_of_work::PowAlgorithm;

    /// A window of `n + 1` entries at target `t`, `gap` seconds apart, the last entry's adjusted target `last_adjusted`.
    fn window_of(n: u64, gap: u64, t: u64, last_adjusted: u64) -> TargetDifficultyWindow {
        let mut w = TargetDifficultyWindow::new(90, 60).unwrap();
        for i in 0..=n {
            let adjusted = if i == n { last_adjusted } else { t };
            w.add_back(EpochTime::from(1_000_000 + i * gap), d(t), d(adjusted));
        }
        w
    }

    /// **The node's cap is the lab's capped step, on a grid.** Wrong rules it lets through: none on the grid: a different figure, a
    /// missing one-step floor, a `u64` product or a bound read with the wrong rounding each give another number somewhere below.
    #[test]
    fn story_19_3_the_cap_is_the_labs_capped_step_on_a_grid() {
        assert_eq!(CAP, 1_010, "the figure the room ruled (D-857 (a))");
        let mut parents: Vec<u64> = (1..=300).collect();
        parents.extend([
            599_999,
            600_000,
            600_001,
            606_000,
            1_000_000_000,
            (1 << 32) - 1,
            1 << 32,
            (1 << 32) + 1,
            (1 << 63) - 1,
            1 << 63,
            (1 << 63) + 1,
            u64::MAX - 1,
            u64::MAX,
        ]);
        let mut checked = 0u64;
        for p in parents {
            let bound = (u128::from(p) * 1010 / 1000).max(u128::from(p) + 1);
            let mut ws: Vec<u128> = vec![1, u128::from(p).saturating_sub(1), u128::from(p), u128::from(p) + 1];
            ws.extend([bound.saturating_sub(1), bound, bound + 1, u128::from(u64::MAX)]);
            for w in ws.into_iter().filter_map(|w| u64::try_from(w).ok()).filter(|w| *w >= 1) {
                for floor in [1, MAINNET_MIN] {
                    assert_eq!(
                        capped_rise(p, w, CAP).max(floor),
                        lab_capped_step(p, w, 1010, floor),
                        "parent {p}, lwma {w}, floor {floor}"
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 4_000, "{checked}");
    }

    /// **The product is `u128` and checked; it never wraps.** Wrong rules it lets through: none: a wrapping or `u64` product gives a small
    /// figure at `2^63` and at `u64::MAX`, and the grep refuses a `wrapping_` or an `as u64` in the function.
    #[test]
    fn story_19_3_the_product_is_u128_checked_and_never_wraps() {
        assert_eq!(capped_rise(u64::MAX, u64::MAX, 1010), u64::MAX);
        assert_eq!(capped_rise(u64::MAX, u64::MAX, u64::MAX), u64::MAX, "a 128-bit product: no wrap, no panic");
        // floor(2^63 * 1010 / 1000), below u64::MAX (D-911).
        assert_eq!(capped_rise(1 << 63, u64::MAX, 1010), 9_315_605_757_223_323_566);
        assert_eq!(u128::from(1u64 << 63) * 1010 / 1000, 9_315_605_757_223_323_566);
        // The parents whose bound passes u64::MAX.
        let p_ceil = u64::try_from((u128::from(u64::MAX) * 1000).div_ceil(1010)).unwrap();
        for p in [p_ceil, u64::MAX - 1] {
            assert!(u128::from(p) * 1010 / 1000 >= u128::from(u64::MAX), "{p}");
            assert_eq!(capped_rise(p, u64::MAX, 1010), u64::MAX, "parent {p}");
        }
        // One below it, the bound is below u64::MAX: the cap still binds there.
        let below = p_ceil - 1;
        assert!(capped_rise(below, u64::MAX, 1010) < u64::MAX, "parent {below}");
        // The source of `capped_rise`: a checked product, no wrapping operation and no narrowing cast.
        let src = include_str!("target_difficulty_window.rs");
        let start = src.find("pub fn capped_rise(").expect("capped_rise");
        let body = &src[start..start + src[start..].find("\n}\n").expect("the end of capped_rise")];
        assert!(body.contains("checked_mul"), "{body}");
        assert!(!body.contains("wrapping_") && !body.contains("as u64"), "{body}");
    }

    /// **The floor of one step, and the step at MainNet's floor.** Wrong rules it lets through: none: without the `p + 1` floor a parent
    /// under 100 could never rise (1.010 truncates to `p`), and a figure other than 1,010 moves the step at 600,000 off 6,000.
    #[test]
    fn story_19_3_the_floor_of_one_step_and_the_step_at_the_floor_of_600000() {
        for p in 1..=99u64 {
            assert_eq!(u128::from(p) * 1010 / 1000, u128::from(p), "1.010 truncates to the parent at {p}");
            assert_eq!(capped_rise(p, u64::MAX, CAP), p + 1, "parent {p}");
        }
        assert_eq!(capped_rise(100, u64::MAX, CAP), 101);
        assert_eq!(capped_rise(600_000, u64::MAX, CAP), 606_000, "a rise of 6,000 at the floor (D-857 (a))");
        assert_eq!(capped_rise(600_000, 600_500, CAP), 600_500, "the cap does not bind");
        // and the window applies it: a parent at the floor, an LWMA figure far above
        let w = window_of(90, 1, MAINNET_MIN, MAINNET_MIN);
        assert!(w.lwma.get_difficulty().unwrap().as_u64() > 606_000);
        assert_eq!(w.calculate(d(MAINNET_MIN), Difficulty::max()).as_u64(), 606_000);
    }

    /// **The cap reads the target the window RECORDED for the parent, never its adjusted target.** The last entry records `T` and was
    /// mined against `2 T` (the backoff on). Wrong rules it lets through: none: reading the adjusted column gives `2 T x 1.010`, and reading
    /// the FIRST entry instead of the last gives another figure (the first entry's target here is `T / 2`).
    #[test]
    fn story_19_3_the_cap_reads_the_target_the_window_recorded_for_the_parent() {
        let t = 1_000_000u64;
        let (min, max) = (d(1), Difficulty::max());
        let mut w = TargetDifficultyWindow::new(90, 60).unwrap();
        w.add_back(EpochTime::from(1_000_000), d(t / 2), d(t / 2));
        for i in 1..90u64 {
            w.add_back(EpochTime::from(1_000_000 + i), d(t), d(t));
        }
        w.add_back(EpochTime::from(1_000_090), d(t), d(2 * t));
        assert_eq!(w.lwma.last_target(), Some(d(t)));
        assert!(w.lwma.get_difficulty().unwrap().as_u64() > 3 * t, "the LWMA figure is far above both bounds");
        assert_eq!(w.calculate_pair(min, max).base.as_u64(), t * 1010 / 1000);
        assert_ne!(w.calculate_pair(min, max).base.as_u64(), 2 * t * 1010 / 1000, "not the adjusted target");
        assert_ne!(w.calculate_pair(min, max).base.as_u64(), (t / 2) * 1010 / 1000, "not the first entry");
        assert_eq!(w.calculate(min, max), w.calculate_pair(min, max).base, "calculate and calculate_pair agree");

        // The two columns swapped: the answer moves with the recorded column.
        let mut swapped = TargetDifficultyWindow::new(90, 60).unwrap();
        swapped.add_back(EpochTime::from(1_000_000), d(t / 2), d(t / 2));
        for i in 1..90u64 {
            swapped.add_back(EpochTime::from(1_000_000 + i), d(t), d(t));
        }
        swapped.add_back(EpochTime::from(1_000_090), d(2 * t), d(t));
        assert_eq!(swapped.calculate_pair(min, max).base.as_u64(), 2 * t * 1010 / 1000);
        assert_ne!(swapped.calculate_pair(min, max).base, w.calculate_pair(min, max).base);
    }

    /// **The order: the cap, then the modifier, then `Difficulty::max()`.** Wrong rules it lets through: none: the modifier applied before
    /// the cap gives the capped figure for every modifier (computed below and refused), and a product that does not saturate panics or
    /// wraps at the top.
    #[test]
    fn story_19_3_the_order_is_cap_then_modifier_then_difficulty_max() {
        let t = 1_000_000u64;
        let (min, max) = (d(100), d(400_000_000));
        let mut w = window_of(90, 1, t, t);
        let lwma = w.lwma.get_difficulty().unwrap().as_u64();
        let capped = t * 1010 / 1000;
        assert!(lwma > capped);
        for m in [1u64, 2, 32] {
            w.set_next_modifier(m);
            let pair = w.calculate_pair(min, max);
            assert_eq!(pair.base.as_u64(), capped, "modifier {m}: the base is the capped figure");
            assert_eq!(pair.adjusted.as_u64(), (capped * m).clamp(100, 400_000_000), "modifier {m}: the modifier after the cap");
            let modifier_first = capped_rise(t, lwma.saturating_mul(m), CAP).clamp(100, 400_000_000);
            if m > 1 {
                assert_ne!(pair.adjusted.as_u64(), modifier_first, "modifier {m}: the modifier before the cap is another figure");
            }
            assert_eq!(w.calculate_adjusted(min, max), pair.adjusted);
        }
        // a maximum below base * m: the adjusted is the maximum
        w.set_next_modifier(2);
        assert_eq!(w.calculate_pair(min, d(2_000_000)).adjusted.as_u64(), 2_000_000);
        // Difficulty::max() as the maximum, a parent near u64::MAX / 32: the product saturates to u64::MAX and never panics
        let top = u64::MAX / 32;
        let mut w = window_of(90, 1, top, top);
        w.set_next_modifier(32);
        let pair = w.calculate_pair(min, Difficulty::max());
        assert_eq!(pair.base.as_u64(), u64::try_from(u128::from(top) * 1010 / 1000).unwrap());
        assert_eq!(pair.adjusted, Difficulty::max());
    }

    /// **`Difficulty::max()` is `u64::MAX`, MainNet's maximum is it, and a chain whose stamps stand still climbs by at most 1.010 a block
    /// to it and stays there.** The start target is the one of the lab row `bench/difficulty_lab/RESULTS.md` (the `cap_1010` row of the
    /// saturation table, "arithmetic `ln(u64::MAX / 6e6) / ln r`"): a window settled at 6,000,000 (100 kH/s x 60 s), where the target first
    /// reaches `u64::MAX` after 2,890 published stay blocks (counted as the lab's `saturation_stay` counts); from MainNet's floor of 600,000
    /// after 3,122 (Heiko, D-911). Wrong rules it lets
    /// through: none: a larger figure reaches the top sooner, no cap reaches it in a few hundred blocks, and a rule that wraps leaves it.
    #[test]
    fn story_19_3_difficulty_max_is_u64_max_and_a_climbing_chain_stops_there() {
        assert_eq!(Difficulty::max().as_u64(), u64::MAX);
        let all = ConsensusConstants::mainnet();
        assert!(!all.is_empty());
        for k in &all {
            assert_eq!(k.max_pow_difficulty(PowAlgorithm::RandomXM), Difficulty::max());
        }
        let c = mainnet();
        let (min, max) = (c.min_pow_difficulty(PowAlgorithm::RandomXM), c.max_pow_difficulty(PowAlgorithm::RandomXM));
        assert_eq!(min.as_u64(), MAINNET_MIN);
        for (start, first_at_max) in [(6_000_000u64, 2_890usize), (MAINNET_MIN, 3_122)] {
            let mut w = mainnet_window();
            let mut stamps = Vec::new();
            // a settled window: 91 entries on target
            for i in 0..=90u64 {
                stamps.push(1_000_000 + i * 60);
                w.add_back(EpochTime::from(*stamps.last().unwrap()), d(start), d(start));
            }
            assert_eq!(w.calculate(min, max).as_u64(), start, "settled");
            let mut parent = start;
            let mut first = None;
            for block in 1..=3_400usize {
                let base = w.calculate_pair(min, max).base.as_u64();
                let bound = u64::try_from((u128::from(parent) * 1010 / 1000).max(u128::from(parent) + 1).min(u128::from(u64::MAX))).unwrap();
                assert!(base <= bound, "start {start}, block {block}: {base} over the cap {bound}");
                assert!(base >= parent, "start {start}, block {block}: the climb never falls while the stamps stand still");
                if base == u64::MAX && first.is_none() {
                    // The lab's count (`round3.rs` `saturation_stay`): the stay blocks published when the NEXT target first reaches
                    // u64::MAX. This block's target was computed over `block - 1` of them.
                    first = Some(block - 1);
                }
                if first.is_some() {
                    assert_eq!(base, u64::MAX, "start {start}, block {block}: it stays at the top");
                }
                let stamp = median_of_last_11(&stamps) + 1;
                stamps.push(stamp);
                w.add_back(EpochTime::from(stamp), d(base), d(base));
                parent = base;
            }
            assert_eq!(first, Some(first_at_max), "start {start}: the first block at u64::MAX");
        }
    }

    /// **A window with one entry gives the floor, and on LocalNet (`min == max == 1`) the cap changes nothing.** Wrong rules it lets
    /// through: a cap that is a no-op everywhere passes this test alone; the tests above refuse it. A cap that reads a missing parent as 0
    /// (a bound of 1 under a floor of 600,000) fails the first half.
    #[test]
    fn story_19_3_a_window_with_one_entry_gives_the_floor() {
        let c = mainnet();
        let (min, max) = (c.min_pow_difficulty(PowAlgorithm::RandomXM), c.max_pow_difficulty(PowAlgorithm::RandomXM));
        let mut w = mainnet_window();
        // the genesis alone: recorded target Difficulty::min() (1)
        w.add_back(EpochTime::from(1_000_000), Difficulty::min(), Difficulty::min());
        assert_eq!(w.lwma.last_target(), Some(Difficulty::min()));
        assert_eq!(w.calculate_pair(min, max).base, min);
        assert_eq!(w.calculate_pair(min, max).adjusted, min);
        // block 1 at the floor: the second block's bound is 606,000 and the LWMA has a figure now
        w.add_back(EpochTime::from(1_000_001), min, min);
        assert_eq!(w.calculate_pair(min, max).base.as_u64(), 606_000);

        let local = ConsensusConstants::for_network_at_height(Network::LocalNet, 1);
        let (lmin, lmax) = (local.min_pow_difficulty(PowAlgorithm::RandomXM), local.max_pow_difficulty(PowAlgorithm::RandomXM));
        assert_eq!((lmin, lmax), (Difficulty::min(), Difficulty::min()), "LocalNet: min == max == 1");
        let mut w = TargetDifficultyWindow::new(
            local.difficulty_block_window() as usize,
            local.pow_target_block_interval(PowAlgorithm::RandomXM),
        )
        .unwrap();
        w.add_back(EpochTime::from(1_000_000), Difficulty::min(), Difficulty::min());
        let mut stamp = 1_000_000u64;
        for i in 0..1_000u64 {
            let pair = w.calculate_pair(lmin, lmax);
            let uncapped = clamp(w.lwma.get_difficulty().unwrap_or(lmin), lmin, lmax);
            assert_eq!(pair.base, uncapped, "block {i}: the cap changes nothing on LocalNet");
            assert_eq!((pair.base, pair.adjusted), (Difficulty::min(), Difficulty::min()));
            stamp += [1, 60, 600, 5][(i % 4) as usize];
            w.add_back(EpochTime::from(stamp), pair.base, pair.adjusted);
        }
    }

    /// A scripted chain: each block's target is the window's base; its stamp and the hash rate are the script's.
    struct Scripted {
        window: TargetDifficultyWindow,
        /// The node's real LWMA fed the same entries: the uncapped figure the lab's step reads.
        raw: LinearWeightedMovingAverage,
        stamps: Vec<u64>,
        clock: u64,
        min: Difficulty,
        max: Difficulty,
        heights: usize,
        binding: usize,
    }

    impl Scripted {
        fn new() -> Self {
            let c = mainnet();
            let (min, max) = (c.min_pow_difficulty(PowAlgorithm::RandomXM), c.max_pow_difficulty(PowAlgorithm::RandomXM));
            let mut s = Self {
                window: mainnet_window(),
                raw: LinearWeightedMovingAverage::new(90, 60).unwrap(),
                stamps: vec![],
                clock: 1_000_000,
                min,
                max,
                heights: 0,
                binding: 0,
            };
            s.push(1_000_000, Difficulty::min());
            s
        }

        fn push(&mut self, stamp: u64, target: Difficulty) {
            self.window.add_back(EpochTime::from(stamp), target, target);
            self.raw.add_back(EpochTime::from(stamp), target, target);
            self.stamps.push(stamp);
        }

        /// One block at `hashrate` (hashes a second); `still` stamps it median + 1.
        fn block(&mut self, hashrate: u64, still: bool) {
            let parent = self.window.lwma.last_target().unwrap().as_u64();
            let base = self.window.calculate_pair(self.min, self.max).base;
            let (min, max) = (self.min.as_u64(), self.max.as_u64());
            let bound = (u128::from(parent) * 1010 / 1000).max(u128::from(parent) + 1);
            assert!(u128::from(base.as_u64()) <= bound || base.as_u64() == min, "height {}: {base} over the cap", self.stamps.len());
            let raw = self.raw.get_difficulty().unwrap_or(self.min).as_u64().clamp(min, max);
            assert_eq!(base.as_u64(), lab_capped_step(parent, raw, 1010, min), "height {}: the lab's step", self.stamps.len());
            self.binding += usize::from(base.as_u64() < raw);
            self.heights += 1;
            self.clock += (base.as_u64() / hashrate.max(1)).clamp(1, 7_200);
            let stamp = if still { median_of_last_11(&self.stamps) + 1 } else { self.clock.max(median_of_last_11(&self.stamps) + 1) };
            self.push(stamp, base);
        }

        fn run(&mut self, n: usize, hashrate: u64, still: bool) {
            for _ in 0..n {
                self.block(hashrate, still);
            }
        }
    }

    /// **No block of a scripted chain rises over the cap**, and every block equals the lab's step on the same entries. Scripts: steady
    /// honest mining; a 99 % pool stamping median + 1 for 600 blocks; a hash rate that leaves; a 1,000x join. Wrong rules it lets through:
    /// an uncapped window fails the bound in the join and the pool. It does NOT catch every cap that reads another entry: mutant m7 (the cap
    /// read from the FIRST entry of the window) stayed green here in Story 19.3's mutant run; m7 is caught by `story_19_3_the_cap_reads_the_target_the_window_recorded_for_the_parent`.
    #[test]
    fn story_19_3_no_block_of_a_scripted_chain_rises_over_the_cap() {
        let mut steady = Scripted::new();
        steady.run(1_000, 10_000, false);
        let mut pool = Scripted::new();
        pool.run(300, 10_000, false);
        pool.run(600, 10_000, true);
        pool.run(300, 10_000, false);
        let mut leaves = Scripted::new();
        leaves.run(400, 1_000_000, false);
        leaves.run(600, 1_000, false);
        let mut join = Scripted::new();
        join.run(300, 10_000, false);
        join.run(700, 10_000_000, false);
        for (name, s) in [("steady", &steady), ("pool", &pool), ("leaves", &leaves), ("join", &join)] {
            assert!(s.heights >= 1_000, "{name}");
        }
        assert!(pool.binding > 500 && join.binding > 100, "the cap binds: pool {}, join {}", pool.binding, join.binding);
    }
}
