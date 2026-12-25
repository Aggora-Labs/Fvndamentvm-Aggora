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
use tari_node_components::blocks::ChainBlock;
use tari_transaction_components::{
    MicroMinotari,
    consensus::{
        ConsensusConstants,
        ConsensusManager,
        ConsensusManagerBuilder,
        NetworkConsensus,
        emission::{Emission, EmissionSchedule},
    },
    tari_proof_of_work::PowAlgorithm,
};

use crate::{
    blocks::pre_mine::pre_mine_spendable_at_height,
    consensus::{
        chain_strength_comparer::{ChainStrengthComparer, strongest_chain},
        checkpoints::{CheckpointPolicy, CheckpointPolicyError, CheckpointStore},
    },
    proof_of_work::TargetDifficultyWindow,
};

/// A simple struct to hold the maturity and effective height
#[derive(Debug, Clone, Eq, PartialEq, Ord, PartialOrd)]
pub struct MaturityTranche {
    pub maturity: u64,
    pub effective_from_height: u64,
}

/// Container struct for consensus rules. This can be cheaply cloned.
#[derive(Debug, Clone)]
pub struct BaseNodeConsensusManager {
    inner: Arc<BaseNodeConsensusManagerInner>,
}

impl BaseNodeConsensusManager {
    /// Story 26.9: the rules of `network` for the genesis manifest's known-answer lines. Built without the genesis id, which the
    /// manifest itself makes: an inert checkpoint policy and no compiled checkpoint. Nothing else may use it.
    pub(crate) fn for_kats(network: Network) -> Self {
        let inner = BaseNodeConsensusManagerInner {
            consensus_manager: ConsensusManagerBuilder::new(network).build(),
            gen_block: None,
            chain_strength_comparer: default_chain_strength_comparer(),
            checkpoint_policy: CheckpointPolicy::inert_for_kats(network),
            checkpoint_store: CheckpointStore::with_compiled(&[]),
        };
        BaseNodeConsensusManager { inner: Arc::new(inner) }
    }

    /// Start a builder for specified network
    pub fn builder(network: Network) -> BaseNodeConsensusManagerBuilder {
        BaseNodeConsensusManagerBuilder::new(network)
    }

    /// Returns the genesis block for the selected network.
    pub fn get_genesis_block(&self) -> ChainBlock {
        use crate::blocks::genesis_block::get_genesis_block;
        let network = self.inner.consensus_manager.network().as_network();
        match network {
            Network::LocalNet => self
                .inner
                .gen_block
                .clone()
                .unwrap_or_else(|| get_genesis_block(network)),
            _ => get_genesis_block(network),
        }
    }

    /// Get a reference to the emission parameters
    pub fn emission_schedule(&self) -> &EmissionSchedule {
        self.inner.consensus_manager.emission()
    }

    /// Gets the block reward for the height
    pub fn get_block_reward_at(&self, height: u64) -> MicroMinotari {
        self.emission_schedule().block_reward(height)
    }

    /// Get the emission reward at height, including any configured pre-mine, as `u128` (Story 1.25, DW-56: never panics).
    pub fn get_total_emission_at(&self, height: u64) -> u128 {
        self.inner.consensus_manager.get_total_emission_at(height)
    }

    /// Get a reference to consensus constants that are effective from the given height
    pub fn consensus_constants(&self, height: u64) -> &ConsensusConstants {
        self.inner.consensus_manager.consensus_constants(height)
    }

    /// Get the vector of consensus constants applicable for all heights
    pub fn consensus_constants_vec(&self) -> &[ConsensusConstants] {
        self.inner.consensus_manager.consensus_constants_vec()
    }

    /// The height from which the GHSA-3qmx-q9pv-f3m4 proof of work rules are consensus on this network, or
    /// `u64::MAX` (`UNSCHEDULED_ACTIVATION_HEIGHT`) where the advisory's fork is not scheduled.
    ///
    /// Read off the constants vector, so there is no second place to keep in step with the activation entries.
    pub fn derived_monero_coinbase_activation_height(&self) -> u64 {
        ConsensusConstants::derived_monero_coinbase_activation_height(self.consensus_constants_vec())
    }

    pub fn consensus_manager(&self) -> ConsensusManager {
        self.inner.consensus_manager.clone()
    }

    /// Create a new TargetDifficulty for the given proof of work using constants that are effective from the given
    /// height
    pub(crate) fn new_target_difficulty(
        &self,
        pow_algo: PowAlgorithm,
        height: u64,
    ) -> Result<TargetDifficultyWindow, String> {
        let constants = self.consensus_constants(height);
        let block_window = constants.difficulty_block_window();

        let block_window_u =
            usize::try_from(block_window).map_err(|e| format!("difficulty block window exceeds usize::MAX: {e}"))?;

        TargetDifficultyWindow::new(block_window_u, constants.pow_target_block_interval(pow_algo))
    }

    /// The AGC-model coinbase `R + fees - P` (D-34, Story 2.6c): the second of the two consensus managers' coinbase
    /// call sites, delegating to the one implementation (`ConsensusManager::calculate_agc_coinbase`) so the two cannot
    /// drift.
    pub fn calculate_agc_coinbase(
        &self,
        reward: u128,
        fees: u128,
        block_bytes: u128,
        median: u128,
    ) -> Result<tari_transaction_components::consensus::AgcCoinbase, tari_transaction_components::consensus::AgcCoinbaseError>
    {
        self.inner
            .consensus_manager
            .calculate_agc_coinbase(reward, fees, block_bytes, median)
    }

    /// The founder checkpoint key set and `m` (Story 4.3, D-18): genesis-frozen per network.
    pub fn checkpoint_policy(&self) -> &CheckpointPolicy {
        &self.inner.checkpoint_policy
    }

    /// The founder checkpoints this node holds (Story 4.3): the compiled-in list plus those received and verified at runtime.
    /// Shared by every clone of this manager.
    pub fn checkpoint_store(&self) -> &CheckpointStore {
        &self.inner.checkpoint_store
    }

    /// Returns a ref to the chain strength comparer
    pub fn chain_strength_comparer(&self) -> &dyn ChainStrengthComparer {
        self.inner.chain_strength_comparer.as_ref()
    }

    /// This is the currently configured chain network.
    pub fn network(&self) -> NetworkConsensus {
        self.inner.consensus_manager.network()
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

    /// Get the total spendable block rewards and pre-mine at the specified height
    pub fn total_tokens_spendable_at_height(&self, height: u64) -> Result<MicroMinotari, String> {
        let spendable_rewards = self.block_rewards_spendable_at_height(height)?;
        let spendable_pre_mine = self.pre_mine_spendable_at_height(height)?;
        spendable_rewards
            .checked_add(spendable_pre_mine)
            .ok_or_else(|| "total_tokens_spendable_at_height overflowed u128".to_string())
    }

    /// Get the total circulating block rewards and spendable pre-mine at the specified height
    pub fn total_tokens_circulating_at_height(&self, height: u64) -> Result<MicroMinotari, String> {
        let mined_rewards = self.block_rewards_mined_at_height(height)?;
        let spendable_pre_mine = self.pre_mine_spendable_at_height(height)?;
        mined_rewards
            .checked_add(spendable_pre_mine)
            .ok_or_else(|| "total_circulating_tokens_at_height overflowed u128".to_string())
    }

    /// Get the total spendable pre-mine at the specified height
    pub fn pre_mine_spendable_at_height(&self, height: u64) -> Result<MicroMinotari, String> {
        pre_mine_spendable_at_height(height, self.network().as_network())
    }

    /// Get the total spendable pre-mine at the specified height
    pub fn total_pre_mine_in_genesis_block(&self) -> MicroMinotari {
        self.consensus_constants(0).pre_mine_value()
    }

    /// Get the total pre-mine that is still time-locked at the specified height
    pub fn time_locked_pre_mine(&self, height: u64) -> Result<MicroMinotari, String> {
        Ok(self
            .total_pre_mine_in_genesis_block()
            .saturating_sub(self.pre_mine_spendable_at_height(height)?))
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
        // `ConsensusConstants::active_index_at_height` keeps this on the single authoritative definition of "active"
        // rather than adding another lookup that has to be kept in step, and it is exact where searching the tranche
        // vector by value was not: two constants entries can produce identical `MaturityTranche` values.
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
struct BaseNodeConsensusManagerInner {
    pub consensus_manager: ConsensusManager,

    pub gen_block: Option<ChainBlock>,
    /// The comparer used to determine which chain is stronger for reorgs.
    pub chain_strength_comparer: Box<dyn ChainStrengthComparer + Send + Sync>,
    /// The founder checkpoint key set and `m` (Story 4.3).
    pub checkpoint_policy: CheckpointPolicy,
    /// The founder checkpoints held (Story 4.3).
    pub checkpoint_store: CheckpointStore,
}

/// Constructor for the consensus manager struct
pub struct BaseNodeConsensusManagerBuilder {
    consensus_manager_builder: ConsensusManagerBuilder,
    /// This is can only used be used if the network is localnet
    gen_block: Option<ChainBlock>,
    chain_strength_comparer: Option<Box<dyn ChainStrengthComparer + Send + Sync>>,
    /// LocalNet only (Story 4.3): a test key set. Every other network's is the genesis-frozen constant.
    checkpoint_policy: Option<CheckpointPolicy>,
    /// Tests only, LocalNet only: a compiled-in checkpoint list in place of the (empty) constant.
    #[cfg(test)]
    compiled_checkpoints: Option<Vec<(u64, [u8; 32])>>,
}

impl BaseNodeConsensusManagerBuilder {
    /// Creates a new ConsensusManagerBuilder with the specified network
    pub fn new(network: Network) -> Self {
        BaseNodeConsensusManagerBuilder {
            consensus_manager_builder: ConsensusManagerBuilder::new(network),
            gen_block: None,
            chain_strength_comparer: None,
            checkpoint_policy: None,
            #[cfg(test)]
            compiled_checkpoints: None,
        }
    }

    /// Test-only hook (LocalNet only, enforced in `build`): the compiled-in checkpoint list.
    #[cfg(test)]
    pub(crate) fn with_compiled_checkpoints(mut self, pairs: Vec<(u64, [u8; 32])>) -> Self {
        self.compiled_checkpoints = Some(pairs);
        self
    }

    /// Replaces the founder checkpoint policy. Like `with_block`, **LocalNet only**: on every other network the key set is
    /// the genesis-frozen constant, and a node must not be configurable to trust a different one.
    pub fn with_checkpoint_policy(mut self, policy: CheckpointPolicy) -> Self {
        self.checkpoint_policy = Some(policy);
        self
    }

    /// Adds in a custom consensus constants to be used
    pub fn add_consensus_constants(mut self, consensus_constants: ConsensusConstants) -> Self {
        self.consensus_manager_builder = self
            .consensus_manager_builder
            .add_consensus_constants(consensus_constants);
        self
    }

    /// Adds in a custom block to be used. This will be overwritten if the network is anything else than localnet
    pub fn with_block(mut self, block: ChainBlock) -> Self {
        self.gen_block = Some(block);
        self
    }

    pub fn on_ties(mut self, chain_strength_comparer: Box<dyn ChainStrengthComparer + Send + Sync>) -> Self {
        self.chain_strength_comparer = Some(chain_strength_comparer);
        self
    }

    /// Builds a consensus manager
    pub fn build(self) -> Result<BaseNodeConsensusManager, BaseConsensusBuilderError> {
        // should not be allowed to set the gen block and have the network type anything else than LocalNet
        // If feature != base_node, gen_block is not available
        if self.consensus_manager_builder.network.as_network() != Network::LocalNet && self.gen_block.is_some() {
            return Err(BaseConsensusBuilderError::CannotSetGenesisBlock);
        }

        let network = self.consensus_manager_builder.network.as_network();
        if network != Network::LocalNet && self.checkpoint_policy.is_some() {
            return Err(BaseConsensusBuilderError::CannotSetCheckpointPolicy);
        }
        let checkpoint_policy = match self.checkpoint_policy {
            // R-6: a policy digests its own network byte, so one built for another network would verify nothing here.
            Some(p) if p.network() != network => return Err(BaseConsensusBuilderError::CheckpointPolicyNetworkMismatch),
            Some(p) => p,
            None => CheckpointPolicy::for_network(network)?,
        };
        let compiled = tari_transaction_components::consensus::ConsensusConstants::founder_compiled_checkpoints(network);
        #[cfg(test)]
        let checkpoint_store = match &self.compiled_checkpoints {
            Some(_) if network != Network::LocalNet => return Err(BaseConsensusBuilderError::CannotSetCheckpointPolicy),
            Some(pairs) => CheckpointStore::with_compiled(pairs),
            None => CheckpointStore::with_compiled(compiled),
        };
        #[cfg(not(test))]
        let checkpoint_store = CheckpointStore::with_compiled(compiled);
        let consensus_manager = self.consensus_manager_builder.build();
        // Story 19.9 (DW-2293): an entry that names the first Monero `major_version` of RandomX v2 at or below the largest
        // version this release knows, while it still schedules RandomX v1, would refuse every honest header of today
        // (`check_monero_major_version`). Refused at construction, so no such schedule can be built.
        for (index, entry) in consensus_manager.consensus_constants_vec().iter().enumerate() {
            if let Some(first_v2) = entry.randomx_v2_first_major_version() {
                if first_v2 <= crate::proof_of_work::monero_rx::MONERO_MAJOR_VERSION_KNOWN_MAX &&
                    entry.pow_variant() == tari_transaction_components::consensus::PowVariant::RandomXv1
                {
                    return Err(BaseConsensusBuilderError::RandomXv2VersionAtOrBelowKnownMax { index, first_v2 });
                }
            }
        }

        let inner = BaseNodeConsensusManagerInner {
            consensus_manager,
            gen_block: self.gen_block,
            chain_strength_comparer: self.chain_strength_comparer.unwrap_or_else(default_chain_strength_comparer),
            checkpoint_policy,
            checkpoint_store,
        };
        Ok(BaseNodeConsensusManager { inner: Arc::new(inner) })
    }
}

/// How two chains are ranked unless a test says otherwise. One definition, for the builder and for the genesis manifest's
/// fork-choice line (Story 26.10).
fn default_chain_strength_comparer() -> Box<dyn ChainStrengthComparer + Send + Sync> {
    strongest_chain()
        .by_accumulated_difficulty()
        .then()
        .by_height()
        .then()
        .by_monero_randomx_difficulty()
        .build()
}

#[derive(Debug, thiserror::Error)]
pub enum BaseConsensusBuilderError {
    #[error("Cannot set a genesis block with a network other than LocalNet")]
    CannotSetGenesisBlock,
    #[error("Cannot set a founder checkpoint policy with a network other than LocalNet")]
    CannotSetCheckpointPolicy,
    #[error("The founder checkpoint policy was built for a different network than the consensus manager's")]
    CheckpointPolicyNetworkMismatch,
    #[error("The founder checkpoint policy is malformed: {0}")]
    BadCheckpointPolicy(#[from] CheckpointPolicyError),
    /// Story 19.9 (DW-2293).
    #[error(
        "Consensus entry {index} names Monero major_version {first_v2} as the first of RandomX v2 while scheduling \
         RandomX v1, but {first_v2} is not above {}, the largest Monero version this release knows: every honest \
         header would be refused",
        crate::proof_of_work::monero_rx::MONERO_MAJOR_VERSION_KNOWN_MAX
    )]
    RandomXv2VersionAtOrBelowKnownMax { index: usize, first_v2: u64 },
}

#[cfg(test)]
mod test {
    /// The average amount of blocks per day based on the target block time (1,440 at the 60 s target since Story 1.25; it was 720 at 120 s).
    pub const BLOCKS_PER_DAY: u64 = 24 * 60 * 60 / tari_transaction_components::consensus::consensus_constants::AGC_TARGET_BLOCK_TIME;

    use tari_common_types::types::FixedHash;
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;

    use super::*;

    /// Story 19.9 (DW-2293, Vikram's V19.2c-2): an entry naming the first RandomX v2 Monero version at or below the
    /// largest version this release knows (16), while it schedules RandomX v1, would refuse every honest header of
    /// today: building it fails, by name. The controls: 17 (above the known maximum) builds, no number builds, and an
    /// entry that schedules v2 is not this check's business.
    #[test]
    fn an_entry_naming_v2_at_or_below_the_known_max_while_scheduling_v1_is_refused() {
        use tari_transaction_components::consensus::PowVariant;

        use crate::proof_of_work::monero_rx::MONERO_MAJOR_VERSION_KNOWN_MAX;
        for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
            let with = |first: Option<u64>, variant: PowVariant| {
                BaseNodeConsensusManager::builder(network)
                    .add_consensus_constants(
                        ConsensusConstantsBuilder::new(network)
                            .with_randomx_v2_first_major_version(first)
                            .with_pow_variant(variant)
                            .build(),
                    )
                    .build()
            };
            for first in [0, 1, 12, MONERO_MAJOR_VERSION_KNOWN_MAX] {
                match with(Some(first), PowVariant::RandomXv1) {
                    Err(BaseConsensusBuilderError::RandomXv2VersionAtOrBelowKnownMax { index: 0, first_v2 }) => {
                        assert_eq!(first_v2, first)
                    },
                    other => panic!(
                        "{network}: an entry naming {first} while scheduling v1 was not refused: {:?}",
                        other.map(|_| ())
                    ),
                }
            }
            assert!(
                with(Some(MONERO_MAJOR_VERSION_KNOWN_MAX + 1), PowVariant::RandomXv1).is_ok(),
                "{network}: 17 builds"
            );
            assert!(with(None, PowVariant::RandomXv1).is_ok(), "{network}: no number builds");
            assert!(
                with(Some(MONERO_MAJOR_VERSION_KNOWN_MAX), PowVariant::RandomXv2).is_ok(),
                "{network}: a v2 schedule is not this check's"
            );
            // Every shipped schedule builds (each names no number).
            assert!(BaseNodeConsensusManager::builder(network).build().is_ok(), "{network}: the shipped schedule");
        }
    }

    #[test]
    fn a_checkpoint_policy_cannot_be_set_off_localnet() {
        use crate::consensus::checkpoints::CheckpointPolicy;
        for network in [Network::MainNet, Network::TestNet] {
            let policy = CheckpointPolicy::new(network, vec![], 1).unwrap();
            let r = BaseNodeConsensusManager::builder(network)
                .with_checkpoint_policy(policy)
                .build();
            assert!(matches!(r, Err(BaseConsensusBuilderError::CannotSetCheckpointPolicy)));
        }
        let r = BaseNodeConsensusManager::builder(Network::MainNet)
            .with_compiled_checkpoints(vec![(1, [1; 32])])
            .build();
        assert!(matches!(r, Err(BaseConsensusBuilderError::CannotSetCheckpointPolicy)));
    }

    /// R-6: a policy built for another network is refused by the builder.
    #[test]
    fn a_checkpoint_policy_for_another_network_is_refused() {
        use crate::consensus::checkpoints::CheckpointPolicy;
        let policy = CheckpointPolicy::new(Network::MainNet, vec![], 1).unwrap();
        let r = BaseNodeConsensusManager::builder(Network::LocalNet)
            .with_checkpoint_policy(policy)
            .build();
        assert!(matches!(r, Err(BaseConsensusBuilderError::CheckpointPolicyNetworkMismatch)));
    }

    /// R-5: the PRODUCTION path (no test hook): on every network the store holds exactly `founder_compiled_checkpoints(network)`.
    #[test]
    fn the_production_store_holds_exactly_the_compiled_list_of_every_network() {
        use tari_transaction_components::consensus::ConsensusConstants;
        for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
            let m = BaseNodeConsensusManager::builder(network).build().unwrap();
            let compiled = ConsensusConstants::founder_compiled_checkpoints(network);
            let held = m.checkpoint_store().at_or_above(0);
            assert_eq!(held.len(), compiled.len(), "{network:?}");
            for (height, hash) in compiled {
                assert!(held.contains(&(*height, FixedHash::from(*hash))), "{network:?}: {height}");
            }
        }
    }

    /// **Story 2.3.** The `mined` and `spendable` columns used to be Tari mainnet's own, pinning the inherited
    /// emission curve; that curve is gone (`docs/design.md` §9, D-10/D-11), so this now pins AGC's own. `mined` at
    /// every height here is exactly what `reference/phase1-math` and `EmissionSchedule`'s own unit tests prove
    /// independently (`supply_at_block_is_the_exact_running_total`); what this test actually exercises is the
    /// maturity-tranche subtraction that turns `mined` into `spendable` at MainNet's tranche boundaries, unchanged
    /// by this story. FR3 (Story 2.1): AGC reports no pre-mine at all, so spendable total and circulating supply are
    /// mined rewards only.
    /// ⭐ **Story 1.25 (60 s, shift 22, tail 300 AGC): every figure re-derived** by an independent replay of `max((u64::MAX - generated) >> 22, 300 AGC)`, which
    /// reproduces the old column exactly from the old constants (shift 21, tail 600 AGC); `BLOCKS_PER_DAY` is 1,440, so the day-boundary heights
    /// moved with it. The `spendable` column subtracts the LEGACY Tari maturity ramp (720, 540, 360, 180), which Story 1.25 left untouched (DW-894):
    /// AGC's own coinbase maturity (1,440 on mainnet) is not what this method reads.
    #[test]
    fn test_supply_at_block() {
        let network = Network::MainNet;
        let consensus_manager = BaseNodeConsensusManager::builder(network).build().unwrap();
        for (height, mined, spendable) in [
            (0, MicroMinotari(0), MicroMinotari(0)),
            (1000, MicroMinotari(4_397_522_788_930_762), MicroMinotari(1_231_412_066_635_276)),
            (10000, MicroMinotari(43_928_083_183_273_895), MicroMinotari(41_558_640_826_374_372)),
            (180 * BLOCKS_PER_DAY, MicroMinotari(1_105_464_204_059_555_768), MicroMinotari(1_104_719_981_006_519_111)),
            (
                (180 + 20) * BLOCKS_PER_DAY,
                MicroMinotari(1_224_129_466_343_749_082),
                MicroMinotari(1_223_390_335_961_175_640),
            ),
            (365 * BLOCKS_PER_DAY, MicroMinotari(2_172_641_228_946_628_361), MicroMinotari(2_171_942_805_151_176_040)),
            (
                (365 + 20) * BLOCKS_PER_DAY,
                MicroMinotari(2_284_003_867_519_434_753),
                MicroMinotari(2_283_310_222_993_073_051),
            ),
            (
                (365 + 200) * BLOCKS_PER_DAY,
                MicroMinotari(3_252_593_807_622_833_185),
                MicroMinotari(3_251_941_731_364_083_966),
            ),
        ] {
            let mined_rewards = consensus_manager.block_rewards_mined_at_height(height).unwrap();
            let spendable_rewards = consensus_manager.block_rewards_spendable_at_height(height).unwrap();
            let total_spendable = consensus_manager.total_tokens_spendable_at_height(height).unwrap();
            let pre_mine_spendable = consensus_manager.pre_mine_spendable_at_height(height).unwrap();
            let circulating_supply = consensus_manager.total_tokens_circulating_at_height(height).unwrap();
            let total_pre_mine = consensus_manager.total_pre_mine_in_genesis_block();
            let time_locked_pre_mine = consensus_manager.time_locked_pre_mine(height).unwrap();

            assert_eq!(mined_rewards, mined, "mined at {height}");
            assert_eq!(spendable_rewards, spendable, "spendable at {height}");
            // FR3: nothing pre-mined, so nothing pre-mined is spendable, locked or circulating.
            assert_eq!(pre_mine_spendable, MicroMinotari::zero(), "pre-mine spendable at {height}");
            assert_eq!(total_pre_mine, MicroMinotari::zero());
            assert_eq!(time_locked_pre_mine, MicroMinotari::zero(), "time-locked pre-mine at {height}");
            assert_eq!(total_spendable, spendable, "total spendable at {height}");
            assert_eq!(circulating_supply, mined, "circulating supply at {height}");
        }
    }

    /// **Story 2.3.** `EmissionSchedule::supply_at_block` no longer carries a pre-mine (only
    /// `get_total_emission_at` adds it back), so a configured pre-mine must not be subtracted from the
    /// spendable block rewards either: they must equal those of the same chain with no pre-mine.
    #[test]
    fn a_pre_mine_does_not_change_spendable_block_rewards() {
        let build = |pre_mine: MicroMinotari| {
            BaseNodeConsensusManager::builder(Network::LocalNet)
                .add_consensus_constants(
                    ConsensusConstantsBuilder::new(Network::LocalNet)
                        .with_pre_mine_value(pre_mine)
                        .build(),
                )
                .build()
                .unwrap()
        };
        let with_pre_mine = build(MicroMinotari(5000));
        let without = build(MicroMinotari(0));
        for height in [0, 1, 10, 1000, 10000] {
            assert_eq!(
                with_pre_mine.block_rewards_spendable_at_height(height).unwrap(),
                without.block_rewards_spendable_at_height(height).unwrap(),
                "spendable at {height}"
            );
            assert_eq!(
                with_pre_mine.block_rewards_mined_at_height(height).unwrap(),
                without.emission_schedule().supply_at_block(height),
                "mined at {height}"
            );
            assert_eq!(
                with_pre_mine.get_total_emission_at(height),
                u128::from((without.emission_schedule().supply_at_block(height) + MicroMinotari(5000)).as_u64()),
                "total emission at {height} adds the genesis pre-mine back exactly once"
            );
        }
        assert_ne!(
            without.block_rewards_spendable_at_height(10000).unwrap(),
            MicroMinotari::zero()
        );
    }
}
