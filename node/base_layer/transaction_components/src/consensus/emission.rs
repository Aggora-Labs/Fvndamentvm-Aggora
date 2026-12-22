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

//! AGC's block reward (Story 2.3; D-10, D-11, D-13). **This replaces Tari's inflating-decay-array
//! emission schedule entirely.** Tari's own curve (a configurable exponential decay to a
//! *percentage-of-supply* tail, `inflation_bips` of current supply per `tail_epoch_length`
//! blocks) is gone: AGC's reward has no per-network parameters at all, and its tail is a fixed
//! amount, never a percentage (D-12, `docs/economy.md` §4).
//!
//! ⛔ **The one copy of the consensus arithmetic lives in `reference/phase1-math`** (NFR4). This
//! module never re-implements `block_reward`'s formula; it only walks it forward, block by
//! block, to answer "how much has this minted by height H" for the node's own height-indexed
//! callers (`ConsensusManager`, coinbase construction and validation).

use crate::MicroMinotari;

pub trait Emission {
    fn block_reward(&self, height: u64) -> MicroMinotari;
    fn supply_at_block(&self, height: u64) -> MicroMinotari;
}

/// AGC's block reward schedule (D-10, D-11, D-13). Carries no configuration: `MONEY_SUPPLY`,
/// the emission shift and the tail floor are fixed `phase1_math` constants, identical on every
/// network (`docs/design.md` §9: genesis-frozen, changing any of them after launch is a hard
/// fork).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct EmissionSchedule;

impl EmissionSchedule {
    pub fn new() -> Self {
        Self
    }

    /// Every atomic unit the block reward has minted **through and including** block `height` —
    /// `phase1_math::block_reward`'s own recurrence, walked forward from genesis. `height = 0`
    /// (the genesis block) mints nothing (FR3). `u128` (NFR5): the tail mints past
    /// `phase1_math::MONEY_SUPPLY` forever (`docs/economy.md` §8), so this must never be clamped
    /// to a node-side amount type.
    ///
    /// ⚠️ **O(height)**: walks the curve block by block from genesis, exactly as the schedule
    /// this replaces did (`inner_schedule`, inherited from Tari) — this is a like-for-like swap,
    /// not a regression. A caller that needs this repeatedly at nearby heights should cache it.
    pub fn supply_after(height: u64) -> u128 {
        Self::supply_after_at_most(height, u128::MAX).unwrap_or(u128::MAX)
    }

    /// `supply_after(height)`, or `None` as soon as the running total passes `limit`. Stopping
    /// there bounds the walk by `limit`, not by `height`.
    fn supply_after_at_most(height: u64, limit: u128) -> Option<u128> {
        let mut generated: u128 = 0;
        for _ in 0..height {
            generated = generated.saturating_add(phase1_math::block_reward(generated));
            if generated > limit {
                return None;
            }
        }
        Some(generated)
    }

    /// `supply_at_block` without the panic: `None` once the cumulative total no longer fits
    /// `MicroMinotari(u64)` (~year 30, `docs/economy.md` §8). It stops walking there, so it costs at
    /// most ~7.9M steps whatever `height` is. For callers that already return an error, such as the
    /// supply RPCs, which take their heights from a remote request.
    pub fn checked_supply_at_block(&self, height: u64) -> Option<MicroMinotari> {
        Self::supply_after_at_most(height, u128::from(u64::MAX))
            .map(|generated| MicroMinotari::from(u64::try_from(generated).expect("bounded by u64::MAX above")))
    }

    /// The reward for the block at `height`, in atomic units (`u128`) — before any conversion to
    /// a node-side amount type. `height` is 1-indexed, matching `Emission::block_reward`: there
    /// is no reward at height 0 (the genesis block mints nothing, FR3), and block `height`'s own
    /// reward is computed against everything minted strictly *before* it, i.e. `supply_after(height - 1)`.
    pub fn block_reward_atomic(height: u64) -> u128 {
        if height == 0 {
            return 0;
        }
        phase1_math::block_reward(Self::supply_after(height - 1))
    }
}

impl Emission for EmissionSchedule {
    /// Calculate the block reward for the given block height, in AGC atomic units (1e-9 AGC,
    /// `phase1_math::COIN`), carried in the inherited `MicroMinotari` type.
    ///
    /// A single block's reward never approaches `u64::MAX` (it only ever falls from ~4,398 AGC
    /// towards the 300 AGC floor at 60 s, `docs/economy.md` §3–§4), so this conversion cannot fail for
    /// any AGC block that will ever be mined.
    fn block_reward(&self, height: u64) -> MicroMinotari {
        let reward = Self::block_reward_atomic(height);
        MicroMinotari::from(
            u64::try_from(reward).expect("a single AGC block reward never approaches u64::MAX"),
        )
    }

    /// Calculate the exact emitted supply after the given block, in AGC atomic units (1e-9 AGC).
    ///
    /// ⛔ **Story 8.6 / D-69: this is the BLOCK-REWARD curve only, and stays Foundation-free.** Total issuance is this plus the zone
    /// deposits plus the Foundation's `3,000,000 AGC x year boundaries` (`FoundationAccount::cumulative_issuance`), and exceeds
    /// `MONEY_SUPPLY` by design. The Foundation's mint never enters this total, so R-23 (miners keep 100%) holds.
    ///
    /// ⚠️ **Known limitation, inherited from Tari's `MicroMinotari(u64)`:** `docs/economy.md` §8
    /// says AGC's own cumulative miner supply passes `u64::MAX` atomic units around year 30, and
    /// the tail mints forever after that (NFR5 wants `u128` throughout). `reference/phase1-math`
    /// tracks and tests the exact `u128` total to year 100 and beyond
    /// (`reward_replays_100_years_and_matches_economy_md_exactly`); this method's *return type*
    /// cannot carry that past year ~30 without widening `MicroMinotari` itself, which is a
    /// node-wide change far outside Story 2.3. It panics rather than silently truncating, so a
    /// node that ever reaches that height fails loudly instead of misreporting supply. ⭐ **Story 1.25 (DW-56): no live path calls it any
    /// more**: `ConsensusManager::get_total_emission_at` reads [`EmissionSchedule::supply_after`] (`u128`), the supply RPCs read
    /// [`EmissionSchedule::checked_supply_at_block`]; only inherited Tari tests (the pre-mine module) still call this.
    fn supply_at_block(&self, height: u64) -> MicroMinotari {
        let generated = Self::supply_after(height);
        MicroMinotari::from(
            u64::try_from(generated)
                .expect("cumulative AGC supply has exceeded u64::MAX (~year 30, economy.md §8) — MicroMinotari(u64) can no longer carry it; this needs a u128-wide supply type, tracked separately from Story 2.3"),
        )
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// D-10/D-11: block 1 mints exactly what `reference/phase1-math` proves it must
    /// (`docs/economy.md` §3), read through the node's own `Emission` trait.
    #[test]
    fn block_one_matches_phase1_math_exactly() {
        let schedule = EmissionSchedule::new();
        assert_eq!(schedule.block_reward(1).as_u64(), 4_398_046_511_103); // Story 1.25: 60 s, shift 22 (8,796,093,022,207 at 120 s)
        assert_eq!(Emission::block_reward(&schedule, 1).as_u64(), phase1_math::block_reward(0) as u64);
    }

    /// Genesis mints nothing (FR3: no pre-mine, no founder reward) — height 0 is not a mined
    /// block.
    #[test]
    fn genesis_mints_nothing() {
        let schedule = EmissionSchedule::new();
        assert_eq!(schedule.block_reward(0).as_u64(), 0);
        assert_eq!(schedule.supply_at_block(0).as_u64(), 0);
    }

    /// `supply_at_block` is the running total: it must equal the sum of every block reward up to
    /// and including `height`, which is exactly `EmissionSchedule::supply_after(height)`.
    #[test]
    fn supply_at_block_is_the_exact_running_total() {
        let schedule = EmissionSchedule::new();
        let mut generated: u128 = 0;
        for height in 1..=500u64 {
            generated += phase1_math::block_reward(generated);
            assert_eq!(schedule.supply_at_block(height).as_u64(), u64::try_from(generated).unwrap());
        }
    }

    /// The reward strictly decreases block by block on the early curve (never flat, never
    /// rising) — the visible half of `reward_is_monotonically_non_increasing_never_rising_with_supply`
    /// in `reference/phase1-math`, exercised through the node's own height-indexed API.
    #[test]
    fn reward_falls_block_by_block_on_the_early_curve() {
        let schedule = EmissionSchedule::new();
        let mut prev = schedule.block_reward(1).as_u64();
        for height in 2..=1000u64 {
            let r = schedule.block_reward(height).as_u64();
            assert!(r < prev, "reward did not fall from {prev} (got {r}) at height {height}");
            prev = r;
        }
    }

    /// `supply_at_block`'s doc comment says cumulative AGC supply exceeds `u64::MAX` around year
    /// 30 (`docs/economy.md` §8) and that this is meant to panic loudly rather than silently
    /// truncate. This pins that the panic actually fires, with the message the doc comment
    /// promises, well past that point (year 50).
    #[test]
    #[should_panic(expected = "cumulative AGC supply has exceeded u64::MAX")]
    fn supply_at_block_panics_once_cumulative_supply_exceeds_u64_max() {
        let schedule = EmissionSchedule::new();
        let height = 50 * phase1_math::BLOCKS_PER_YEAR;
        let _ = schedule.supply_at_block(height);
    }

    /// `checked_supply_at_block` agrees with `supply_at_block` wherever the total fits, and
    /// returns `None` instead of panicking past year ~30, including at `u64::MAX`, where it must
    /// stop early rather than walk every height.
    #[test]
    fn checked_supply_at_block_returns_none_instead_of_panicking() {
        let schedule = EmissionSchedule::new();
        for height in [0, 1, 500, phase1_math::BLOCKS_PER_YEAR] {
            assert_eq!(schedule.checked_supply_at_block(height), Some(schedule.supply_at_block(height)));
        }
        assert_eq!(schedule.checked_supply_at_block(50 * phase1_math::BLOCKS_PER_YEAR), None);
        assert_eq!(schedule.checked_supply_at_block(u64::MAX), None);
    }

    /// ⭐ **Story 1.25 (DW-56): no supply sum can overflow over the chain's life, in the node as in the model.** The node's live total
    /// (`supply_after`, `u128`) equals `reference/phase1-math`'s year-100 figure exactly (an independent replay pinned it, `tests/emission.rs`),
    /// and the widest sum over 1,000 years is stated in closed form: the main curve's total plus the tail for every block after it. Both
    /// sit far inside `u128`; past year ~30 only the inherited `u64` return type of `supply_at_block` (test-only now) could not carry them.
    #[test]
    fn story_1_25_supply_never_overflows_over_a_thousand_years() {
        let year = phase1_math::BLOCKS_PER_YEAR;
        assert_eq!(EmissionSchedule::supply_after(100 * year), 29_577_773_709_599_642_710, "the model's year-100 figure, exactly");
        // The widest sum: 1,000 years, closed form (the curve ends at block 11,262,264; every later block mints the tail).
        let main_curve_total: u128 = 17_188_452_909_599_642_710;
        let last_main_curve_block: u128 = 11_262_264;
        let widest = main_curve_total + phase1_math::TAIL_REWARD * (1_000 * u128::from(year) - last_main_curve_block);
        assert!(widest < u128::MAX / 1_000_000, "the 1,000-year supply ({widest}) is a millionth of u128 at most");
        assert!(widest > u128::from(u64::MAX), "it does pass u64::MAX: that is why the live total is u128");
        // And the tail after the curve is exactly the model's.
        assert_eq!(EmissionSchedule::block_reward_atomic(11_262_265), phase1_math::TAIL_REWARD);
    }
}
