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

use std::sync::Arc;

use tari_common::configuration::Network;
use thiserror::Error;

use crate::{
    MicroMinotari,
    consensus::{
        ConsensusConstants,
        NetworkConsensus,
        emission::{Emission, EmissionSchedule},
    },
    transaction_components::TransactionKernel,
};

/// A simple struct to hold the maturity and effective height
#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub struct MaturityTranche {
    pub maturity: u64,
    pub effective_from_height: u64,
}

#[derive(Debug, Error)]
#[allow(clippy::large_enum_variant)]
pub enum ConsensusManagerError {
    // #[error("Difficulty adjustment encountered an error: `{0}`")]
    // DifficultyAdjustmentError(#[from] DifficultyAdjustmentError),
    #[error("There is no blockchain to query")]
    EmptyBlockchain,
    #[error("RwLock access broken: `{0}`")]
    PoisonedAccess(String),
    #[error("No Difficulty adjustment manager present")]
    MissingDifficultyAdjustmentManager,
}

/// What [`ConsensusManager::calculate_agc_coinbase`] derived: the reward, the fees, the width penalty burned from them,
/// and the amount the coinbase may claim, `reward + fees - penalty`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AgcCoinbase {
    pub reward: u128,
    pub fees: u128,
    pub penalty: u128,
    pub amount: u128,
}

/// Why no AGC coinbase amount exists for a block, each a distinct reason.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum AgcCoinbaseError {
    /// The effective median is always at least `MEDIAN_FLOOR_BYTES`: zero means the caller bypassed the floor.
    #[error("the effective median is zero: the caller bypassed the median floor")]
    ZeroMedian,
    /// D-34's invariant `P <= C1 * (W - M)` does not hold: a block wider than `2M`, which `max_block_bytes` already
    /// refuses, so this is a caller's bug and never a miner's choice.
    #[error("the width penalty of a {block_bytes} B block over a median of {median} B exceeds C1 * (W - M) (D-34)")]
    PenaltyAboveBound { block_bytes: u128, median: u128 },
    /// `reward + (fees - P)` does not fit a `u128`: not a shortfall of fees, and named apart from one.
    #[error("the reward {reward} plus the fees after the penalty {fees} overflows")]
    AmountOverflow { reward: u128, fees: u128 },
    /// The fees do not cover the penalty: the block cannot pay its own coinbase.
    #[error("the fees {fees} do not cover the width penalty {penalty} (D-34): the block cannot pay its own coinbase")]
    FeesBelowPenalty { fees: u128, penalty: u128 },
}

/// Container struct for consensus rules. This can be cheaply cloned.
#[derive(Debug, Clone)]
pub struct ConsensusManager {
    inner: Arc<ConsensusManagerInner>,
}

impl ConsensusManager {
    /// Start a builder for specified network
    pub fn builder(network: Network) -> ConsensusManagerBuilder {
        ConsensusManagerBuilder::new(network)
    }

    /// Get a reference to the emission parameters
    pub fn emission_schedule(&self) -> &EmissionSchedule {
        &self.inner.emission
    }

    /// Gets the block reward for the height
    pub fn get_block_reward_at(&self, height: u64) -> MicroMinotari {
        self.emission_schedule().block_reward(height)
    }

    /// Get the emission reward at height, including any configured pre-mine, in atomic units as `u128` (Story 1.25, DW-56: the model's
    /// width, so it never panics: the block-reward total passes `u64::MAX` around year 30 by design, `docs/economy.md` §8).
    ///
    /// AGC's `EmissionSchedule` carries no pre-mine of its own (Story 2.3: it takes no
    /// parameters at all), so any configured pre-mine is added back in here -- the block reward
    /// alone, plus the genesis block's pre-mine (`total_pre_mine_in_genesis_block`, the first
    /// constants set, as Tari's schedule read it). On every real AGC network
    /// this adds zero (FR3); `pre_mine_value()` is non-zero only in tests that construct a
    /// synthetic one to exercise this mechanism generically.
    pub fn get_total_emission_at(&self, height: u64) -> u128 {
        EmissionSchedule::supply_after(height).saturating_add(u128::from(self.total_pre_mine_in_genesis_block().as_u64()))
    }

    /// Get a reference to consensus constants that are effective from the given height
    pub fn consensus_constants(&self, height: u64) -> &ConsensusConstants {
        ConsensusConstants::active_at_height(&self.inner.consensus_constants, height)
            .expect("Should always have at least one consensus constant")
    }

    /// Get the vector of consensus constants applicable for all heights
    pub fn consensus_constants_vec(&self) -> &[ConsensusConstants] {
        &self.inner.consensus_constants
    }

    /// Creates a total_coinbase offset containing all fees for the validation from the height and kernel set.
    ///
    /// ⚠️ **This is the one function coinbase validation trusts for "the allowed reward"**
    /// (Story 2.3, 2026-09-27 note; D-25/D-30). It currently returns `block_reward(height) +
    /// Σfees`, with no width penalty applied.
    ///
    /// **Story 2.6 (2026-09-27 note) built the D-34 arithmetic this function still needs to route the
    /// reward through, but did not wire it in here.** `phase1_math::coinbase_with_width_penalty(r, fees, w,
    /// m)` is the tested, ready replacement for the body below (`R + fees − P`, `P = C1·(W−M)²/M` burned from
    /// fees only, never from `r`) — see `reference/phase1-math/tests/fee_model.rs` and
    /// `node/base_layer/core/src/chain_storage/block_width.rs`
    /// (`BlockWidthWindows::{effective_median, width_penalty}`) for the state it needs (`w`, the candidate
    /// block's own weight, and `m`, the effective median as of the *previous* tip). **Why this function
    /// itself is untouched:** every real call site here (`grpc/base_node_grpc_server.rs`,
    /// `block_body_internal_validator.rs`, …) has no live `BlockWidthWindows` to read `m` from yet —
    /// `chain_storage::block_width` is additive, the same "not yet wired into `BlockchainBackend`" shape as
    /// Story 2.5's note/root/nullifier engine (see `chain_storage/kv.rs`'s own note, and Story 2.6's D-38).
    /// Threading a placeholder median through every call site here would either be silently wrong once real
    /// blocks widen past the genesis floor, or require the same live wiring this note already defers — so
    /// this function's own behaviour is left unchanged, and the follow-up that does wire it in should extend
    /// this one function, exactly as this note always said.
    /// No call site should ever hard-code "reward = the emission rule" itself -- they all come through here.
    pub fn calculate_coinbase_and_fees(
        &self,
        height: u64,
        kernels: &[TransactionKernel],
    ) -> Result<MicroMinotari, String> {
        let mut total = self.emission_schedule().block_reward(height);

        for kernel in kernels {
            match total.checked_add(kernel.fee) {
                Some(t) => total = t,
                None => {
                    return Err(format!(
                        "Coinbase total ({}) + fee ({}) exceeds max transactions allowance",
                        total, kernel.fee
                    ));
                },
            }
        }

        Ok(total)
    }

    /// **The coinbase of the AGC note model (D-34, Story 2.6c): `R + fees - P`**, `P = C1 * (W - M)^2 / M` burned from
    /// fees only, through `phase1_math::coinbase_with_width_penalty` (NFR4: the one copy of the arithmetic).
    /// `reward` is the block reward the caller derived from the running emission total (`phase1_math::block_reward`),
    /// `fees` the sum of every payment's fee, `block_bytes` the block's weight `W` and `median` the effective median
    /// `M` as of the parent.
    ///
    /// ⛔ **This is the AGC-model counterpart of [`ConsensusManager::calculate_coinbase_and_fees`], which stays
    /// `block_reward + fees` for the legacy model** (the flag is off on every network, so the legacy path is
    /// byte-identical). The two are never mixed: the legacy function has no `W` and no `M` to apply a width penalty
    /// with, and the AGC state, the only caller of this one, derives them from state it owns. It asserts the invariant
    /// `P <= C1 * (W - M)` (D-34: the penalty can only burn fees, never the reward) and refuses a block whose fees do not
    /// cover `P`; both are named errors, never a silent clamp. The `amount` is `phase1_math::coinbase_with_width_penalty`'s
    /// own result in every build (it is not recomposed here); the checks before it only decide which named error a `None`
    /// is, and `calculate_agc_coinbase_test` pins that over a range of inputs.
    pub fn calculate_agc_coinbase(
        &self,
        reward: u128,
        fees: u128,
        block_bytes: u128,
        median: u128,
    ) -> Result<AgcCoinbase, AgcCoinbaseError> {
        // The four checks only CLASSIFY why `phase1_math::coinbase_with_width_penalty` has no answer, so each stays a distinct
        // named error; none of them computes the amount. The amount is that function's, taken as it returns it (NFR4: one copy of
        // the money arithmetic, and in a release build nothing else ties a second copy to it).
        if median == 0 {
            return Err(AgcCoinbaseError::ZeroMedian);
        }
        if !phase1_math::width_penalty_within_fees_above_median(block_bytes, median) {
            return Err(AgcCoinbaseError::PenaltyAboveBound { block_bytes, median });
        }
        let penalty = phase1_math::width_penalty(block_bytes, median);
        let paid_fees = fees.checked_sub(penalty).ok_or(AgcCoinbaseError::FeesBelowPenalty { fees, penalty })?;
        let amount = phase1_math::coinbase_with_width_penalty(reward, fees, block_bytes, median)
            .ok_or(AgcCoinbaseError::AmountOverflow { reward, fees: paid_fees })?;
        Ok(AgcCoinbase { reward, fees, penalty, amount })
    }

    /// This is the currently configured chain network.
    pub fn network(&self) -> NetworkConsensus {
        self.inner.network
    }

    pub fn emission(&self) -> &EmissionSchedule {
        &self.inner.emission
    }

    /// Get the maturity tranches from the consensus manager
    pub fn get_maturity_tranches(&self) -> Vec<MaturityTranche> {
        self.consensus_constants_vec()
            .iter()
            .map(|c| MaturityTranche {
                maturity: c.coinbase_min_maturity(),
                effective_from_height: c.effective_from_height(),
            })
            .collect::<Vec<_>>()
    }

    /// Get the total spendable pre-mine at the specified height
    pub fn total_pre_mine_in_genesis_block(&self) -> MicroMinotari {
        self.consensus_constants(0).pre_mine_value()
    }

    /// Get the total mined block rewards at the specified height (excluding pre-mine). AGC's
    /// `EmissionSchedule` carries no pre-mine (Story 2.3), so this is its supply alone. An error,
    /// not a panic, once that total passes `u64::MAX` (~year 30): the supply RPCs take `height`
    /// from the request.
    pub fn block_rewards_mined_at_height(&self, height: u64) -> Result<MicroMinotari, String> {
        self.emission_schedule()
            .checked_supply_at_block(height)
            .ok_or_else(|| format!("mined block rewards at height {height} exceed u64::MAX"))
    }

    /// Get the total spendable block rewards circulation at the specified height (excluding pre-mine)
    pub fn block_rewards_spendable_at_height(&self, height: u64) -> Result<MicroMinotari, String> {
        // Example initial maturity schedule up to 3 weeks ( | height | (maturity) |):
        // | 0 -> 5040 - 1 | (720) |
        //                 | 5040 -> 10080 - 1 | (540) |
        //                                     | 10080 -> 15120 - 1 | (360) |
        //                                                          | 15120 -> | (180) |

        // `get_maturity_tranches` maps the consensus constants vector one to one and in order, so the index of the
        // active constants entry is also the index of the active tranche. Going through
        // `ConsensusConstants::active_index_at_height` keeps this on the single authoritative definition of
        // "active" rather than adding another lookup that has to be kept in step, and it is exact where searching
        // the tranche vector by value was not: `max_by_key` returns the *last* entry of a tie while `position`
        // returns the *first* equal one, so two entries sharing an `effective_from_height` - which the
        // GHSA-3qmx-q9pv-f3m4 activation entries are the first to do at a live scheduled height - selected the
        // tranche *before* the active one. This mirrors the already corrected copy in
        // `BaseNodeConsensusManager::block_rewards_spendable_at_height`.
        let maturity_tranches = self.get_maturity_tranches();
        let last_effective_index =
            ConsensusConstants::active_index_at_height(self.consensus_constants_vec(), height)
                .ok_or_else(|| format!("Last effective maturity tranche for height {height} not found"))?;
        let last_effective_tranche = maturity_tranches
            .get(last_effective_index)
            .ok_or_else(|| format!("Last effective maturity tranche for height {height} not found"))?;
        let previous_effective_tranch = maturity_tranches
            .get(last_effective_index.saturating_sub(1))
            .ok_or_else(|| format!("Last effective maturity tranche index for height {height} not found"))?
            .clone();

        // We have to adjust the matured rewards at height to account for the effective from height of the last
        // effective tranche
        let emission_schedule = self.emission_schedule();
        let matured_height = if last_effective_tranche.maturity < previous_effective_tranch.maturity &&
            height <
                last_effective_tranche
                    .effective_from_height
                    .saturating_add(previous_effective_tranch.maturity)
        {
            height.saturating_sub(previous_effective_tranch.maturity)
        } else {
            height.saturating_sub(last_effective_tranche.maturity)
        };

        emission_schedule
            .checked_supply_at_block(matured_height)
            .ok_or_else(|| format!("spendable block rewards at height {height} exceed u64::MAX"))
    }
}

/// This is the used to control all consensus values.
#[derive(Debug)]
struct ConsensusManagerInner {
    /// This is the inner struct used to control all consensus values.
    pub consensus_constants: Vec<ConsensusConstants>,
    /// The configured chain network.
    pub network: NetworkConsensus,
    /// The configuration for the emission schedule for integer only.
    pub emission: EmissionSchedule,
}

/// Constructor for the consensus manager struct
pub struct ConsensusManagerBuilder {
    consensus_constants: Vec<ConsensusConstants>,
    pub network: NetworkConsensus,
}

impl ConsensusManagerBuilder {
    /// Creates a new ConsensusManagerBuilder with the specified network
    pub fn new(network: Network) -> Self {
        ConsensusManagerBuilder {
            consensus_constants: vec![],
            network: network.into(),
        }
    }

    /// Adds in a custom consensus constants to be used
    pub fn add_consensus_constants(mut self, consensus_constants: ConsensusConstants) -> Self {
        self.consensus_constants.push(consensus_constants);
        self
    }

    /// Builds a consensus manager
    pub fn build(mut self) -> ConsensusManager {
        // should not be allowed to set the gen block and have the network type anything else than LocalNet
        // If feature != base_node, gen_block is not available
        if self.consensus_constants.is_empty() {
            self.consensus_constants = self.network.create_consensus_constants();
        }
        // Consensus constants must exist even though AGC's emission schedule (below) no longer
        // reads any of them: every other network parameter (PoW, weights, maturity, ...) still
        // comes from here.
        assert!(!self.consensus_constants.is_empty(), "Consensus constants should not be empty");
        // AGC's block reward (Story 2.3, D-10/D-11, D-13): no per-network parameters -- every
        // network shares the exact same fixed curve (`docs/design.md` §9).
        let emission = EmissionSchedule::new();

        let inner = ConsensusManagerInner {
            consensus_constants: self.consensus_constants,
            network: self.network,
            emission,
        };
        ConsensusManager { inner: Arc::new(inner) }
    }
}

#[cfg(test)]
mod maturity_tranche_selection {
    use tari_common::configuration::Network;

    use crate::consensus::{ConsensusConstants, ConsensusManager};

    const ALL_NETWORKS: [Network; 3] = [Network::LocalNet, Network::TestNet, Network::MainNet];

    /// Every shipped network builds a manager (Story 2.6u: with the note-model flag gone there is no transaction model for a
    /// vector to disagree about).
    #[test]
    fn a_manager_builds_for_every_shipped_network() {
        for network in ALL_NETWORKS {
            let _ = ConsensusManager::builder(network).build();
        }
    }

    /// The tranche vector and the constants vector must stay index aligned, because
    /// `block_rewards_spendable_at_height` now indexes the former with an index derived from the latter.
    #[test]
    fn the_tranche_vector_is_index_aligned_with_the_constants_vector() {
        for network in ALL_NETWORKS {
            let constants = ConsensusConstants::for_network(network);
            let tranches = ConsensusManager::builder(network).build().get_maturity_tranches();
            assert_eq!(tranches.len(), constants.len(), "{network}");
            for (index, entry) in constants.iter().enumerate() {
                let tranche = tranches.get(index).expect("same length");
                assert_eq!(
                    tranche.effective_from_height,
                    entry.effective_from_height(),
                    "{network} [{index}]"
                );
                assert_eq!(tranche.maturity, entry.coinbase_min_maturity(), "{network} [{index}]");
            }
        }
    }

    /// Selecting the active tranche by *value* was not exact: `max_by_key` returns the last entry of a tie while
    /// `position` returns the first equal one, so two constants entries sharing an `effective_from_height` picked
    /// the tranche *before* the active one, and with it the wrong `previous_effective_tranch`. The
    /// GHSA-3qmx-q9pv-f3m4 activation entries are the first to duplicate a height at a live scheduled height
    /// (MainNet 352,600; Esmeralda 903,000).
    ///
    /// Today every duplicated height carries an identical maturity, so the old and new selections agreed on the
    /// only thing the arithmetic reads. This test pins that: if a future fork ever changes `coinbase_min_maturity`
    /// at a duplicated height, the emission arithmetic would silently start depending on which of the two tied
    /// entries won, and that must be a deliberate decision rather than a tie-break accident.
    #[test]
    fn duplicated_effective_heights_carry_an_identical_maturity() {
        for network in ALL_NETWORKS {
            let constants = ConsensusConstants::for_network(network);
            for window in constants.windows(2) {
                let (first, second) = (
                    window.first().expect("windows(2) is never short"),
                    window.get(1).expect("windows(2) is never short"),
                );
                if first.effective_from_height() == second.effective_from_height() {
                    assert_eq!(
                        first.coinbase_min_maturity(),
                        second.coinbase_min_maturity(),
                        "{network}: two entries are effective from height {} with different maturities, so the \
                         spendable supply now depends on which one wins the tie",
                        first.effective_from_height()
                    );
                }
            }
        }
    }
}

/// Story 2.6c: the AGC-model coinbase, `R + fees - P`, at the one place both managers reach it.
#[cfg(test)]
mod calculate_agc_coinbase_test {
    use tari_common::configuration::Network;

    use super::{AgcCoinbase, AgcCoinbaseError};
    use crate::consensus::ConsensusManager;

    const R: u128 = 8_796 * phase1_math::COIN;

    #[test]
    fn at_or_below_the_median_the_coinbase_is_the_reward_plus_every_fee() {
        let rules = ConsensusManager::builder(Network::LocalNet).build();
        let m = phase1_math::MEDIAN_FLOOR_BYTES;
        let got = rules.calculate_agc_coinbase(R, 5_000, m, m).unwrap();
        assert_eq!(got, AgcCoinbase { reward: R, fees: 5_000, penalty: 0, amount: R + 5_000 });
    }

    #[test]
    fn above_the_median_the_penalty_is_burned_from_fees_and_never_from_the_reward() {
        let rules = ConsensusManager::builder(Network::LocalNet).build();
        let m = phase1_math::MEDIAN_FLOOR_BYTES;
        let w = m + 10_000;
        let penalty = phase1_math::width_penalty(w, m);
        assert!(penalty > 0 && penalty <= phase1_math::FEE_PRICE_PER_BYTE * (w - m), "P <= C1 * (W - M)");
        let fees = phase1_math::FEE_PRICE_PER_BYTE * w;
        let got = rules.calculate_agc_coinbase(R, fees, w, m).unwrap();
        assert_eq!(got.penalty, penalty);
        assert_eq!(got.amount, R + fees - penalty);
        assert!(got.amount >= R, "the block reward is never penalised");
        // A block whose fees cannot cover its penalty has no coinbase.
        assert_eq!(
            rules.calculate_agc_coinbase(R, penalty - 1, w, m),
            Err(AgcCoinbaseError::FeesBelowPenalty { fees: penalty - 1, penalty })
        );
    }

    /// NFR4, D-82 §6: the amount is the one copy's. This used to be a `debug_assert_eq!`, compiled out of `--release`, so in
    /// the builds that matter nothing tied this call site to `coinbase_with_width_penalty`. A test runs in the same
    /// profile CI uses; it walks reward, fee, weight and median combinations across and past the bound, the penalty
    /// boundary and an overflow, and the manager must agree with the function exactly (an `Err` exactly where it has `None`).
    #[test]
    fn the_amount_is_the_one_copys_over_a_range_of_inputs() {
        let rules = ConsensusManager::builder(Network::LocalNet).build();
        let m0 = phase1_math::MEDIAN_FLOOR_BYTES;
        let (mut agreed, mut refused) = (0u32, 0u32);
        for m in [0, 1, m0, 3 * m0 / 2, 7 * m0] {
            for w in [0, 1, m, m + 1, m + 10_000, 2 * m, 2 * m + 1, 3 * m] {
                for reward in [0, 1, R, u128::MAX - 5, u128::MAX] {
                    for fees in [0, 1, 5_000, phase1_math::FEE_PRICE_PER_BYTE * w, phase1_math::width_penalty(w, m.max(1)).saturating_sub(1), u128::MAX / 2] {
                        let got = rules.calculate_agc_coinbase(reward, fees, w, m);
                        let expected = if m == 0 { None } else { phase1_math::coinbase_with_width_penalty(reward, fees, w, m) };
                        match (&got, expected) {
                            (Ok(c), Some(amount)) => {
                                assert_eq!(c.amount, amount, "r={reward} fees={fees} w={w} m={m}");
                                assert_eq!(c.penalty, phase1_math::width_penalty(w, m));
                                agreed += 1;
                            },
                            (Err(_), None) => refused += 1,
                            _ => panic!("the manager and phase1_math disagree: r={reward} fees={fees} w={w} m={m}: {got:?} vs {expected:?}"),
                        }
                    }
                }
            }
        }
        assert!(agreed > 50 && refused > 50, "the range must exercise both outcomes ({agreed}, {refused})");
    }

    #[test]
    fn a_sum_that_overflows_is_an_overflow_and_not_a_fee_shortfall() {
        let rules = ConsensusManager::builder(Network::LocalNet).build();
        let m = phase1_math::MEDIAN_FLOOR_BYTES;
        assert_eq!(
            rules.calculate_agc_coinbase(u128::MAX, 1, m, m),
            Err(AgcCoinbaseError::AmountOverflow { reward: u128::MAX, fees: 1 })
        );
    }

    #[test]
    fn a_block_wider_than_twice_the_median_breaks_the_bound_and_is_refused_by_name() {
        let rules = ConsensusManager::builder(Network::LocalNet).build();
        let m = phase1_math::MEDIAN_FLOOR_BYTES;
        let w = 3 * m;
        assert!(!phase1_math::width_penalty_within_fees_above_median(w, m));
        assert_eq!(
            rules.calculate_agc_coinbase(R, u128::MAX / 2, w, m),
            Err(AgcCoinbaseError::PenaltyAboveBound { block_bytes: w, median: m })
        );
        assert_eq!(rules.calculate_agc_coinbase(R, 0, m, 0), Err(AgcCoinbaseError::ZeroMedian));
    }
}

/// Story 2.3's boundary matrix: "a block with transactions pays the reward plus fees" and "a block with no
/// transactions pays the reward only, no fees" -- both through `calculate_coinbase_and_fees`, the one function
/// (2026-09-27 note) coinbase validation trusts for the allowed reward.
#[cfg(test)]
mod calculate_coinbase_and_fees_test {
    use tari_common::configuration::Network;

    use crate::{
        consensus::ConsensusManager,
        tari_amount::MicroMinotari,
        test_helpers::create_test_kernel,
        transaction_components::KernelFeatures,
    };

    #[test]
    fn a_block_with_no_transactions_pays_the_reward_only_no_fees() {
        let rules = ConsensusManager::builder(Network::LocalNet).build();
        let reward = rules.get_block_reward_at(1);
        assert_eq!(rules.calculate_coinbase_and_fees(1, &[]).unwrap(), reward, "no kernels at all");

        // A lone coinbase kernel (no paying transactions in the block) carries no fee either.
        let coinbase_kernel = create_test_kernel(0.into(), 0, KernelFeatures::create_coinbase());
        assert_eq!(
            rules.calculate_coinbase_and_fees(1, &[coinbase_kernel]).unwrap(),
            reward,
            "a fee-less coinbase kernel alone must not add anything to the reward"
        );
    }

    #[test]
    fn a_block_with_transactions_pays_the_reward_plus_every_kernels_fee() {
        let rules = ConsensusManager::builder(Network::LocalNet).build();
        let reward = rules.get_block_reward_at(1);
        let kernels = vec![
            create_test_kernel(100.into(), 0, KernelFeatures::empty()),
            create_test_kernel(250.into(), 0, KernelFeatures::empty()),
        ];
        assert_eq!(
            rules.calculate_coinbase_and_fees(1, &kernels).unwrap(),
            reward + MicroMinotari::from(350u64),
            "every transaction's fee must be collected on top of the reward"
        );
    }
}
