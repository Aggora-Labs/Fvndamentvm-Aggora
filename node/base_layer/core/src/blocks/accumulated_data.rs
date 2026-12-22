//  Copyright 2021, The Tari Project
//
//  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
//  following conditions are met:
//
//  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
//  disclaimer.
//
//  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//  following disclaimer in the documentation and/or other materials provided with the distribution.
//
//  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
//  products derived from this software without specific prior written permission.
//
//  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
//  INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
//  DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//  SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//  SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//  WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
//  USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
use log::*;
use primitive_types::U512;
use tari_common_types::types::{HashOutput, PrivateKey};
use tari_node_components::blocks::{BlockError, BlockHeaderAccumulatedData};
use tari_transaction_components::{consensus::ConsensusConstants, tari_proof_of_work::PowAlgorithm};

use crate::proof_of_work::AchievedTargetDifficulty;

const LOG_TARGET: &str = "c::bn::acc_data";

pub struct BlockHeaderAccumulatedDataBuilder<'a> {
    previous_accum: &'a BlockHeaderAccumulatedData,
    hash: Option<HashOutput>,
    current_total_kernel_offset: Option<PrivateKey>,
    current_achieved_target: Option<AchievedTargetDifficulty>,
}

impl<'a> BlockHeaderAccumulatedDataBuilder<'a> {
    pub fn from_previous(previous_accum: &'a BlockHeaderAccumulatedData) -> Self {
        Self {
            previous_accum,
            hash: None,
            current_total_kernel_offset: None,
            current_achieved_target: None,
        }
    }
}

impl BlockHeaderAccumulatedDataBuilder<'_> {
    pub fn with_hash(mut self, hash: HashOutput) -> Self {
        self.hash = Some(hash);
        self
    }

    pub fn with_total_kernel_offset(mut self, current_offset: PrivateKey) -> Self {
        self.current_total_kernel_offset = Some(current_offset);
        self
    }

    pub fn with_achieved_target_difficulty(mut self, achieved_target: AchievedTargetDifficulty) -> Self {
        self.current_achieved_target = Some(achieved_target);
        self
    }

    // Ristretto point arithmetic on commitments, not integer arithmetic: cannot overflow.
    #[allow(clippy::arithmetic_side_effects)]
    pub fn build(self, _consensus_constants: &ConsensusConstants) -> Result<BlockHeaderAccumulatedData, BlockError> {
        let previous_accum = self.previous_accum;
        let hash = self.hash.ok_or(BlockError::BuilderMissingField { field: "hash" })?;

        if hash == previous_accum.hash {
            return Err(BlockError::BuilderInvalidValue {
                field: "hash",
                details: "Hash was set to the same hash that is contained in previous accumulated data".to_string(),
            });
        }

        let achieved_target = self.current_achieved_target.ok_or(BlockError::BuilderMissingField {
            field: "Current achieved difficulty",
        })?;

        // AGC accepts Monero-merge-mined RandomX only (Story 2.2): chain weight is a single difficulty factor, the
        // accumulated Monero RandomX difficulty. There is no other algorithm to accumulate.
        let monero_randomx_diff = match achieved_target.pow_algo() {
            PowAlgorithm::RandomXM => previous_accum
                .accumulated_monero_randomx_difficulty
                .checked_add_difficulty(achieved_target.target())
                .ok_or(BlockError::DifficultyOverflow)?,
        };

        let total_kernel_offset = self
            .current_total_kernel_offset
            .map(|offset| &previous_accum.total_kernel_offset + offset)
            .ok_or(BlockError::BuilderMissingField {
                field: "total_kernel_offset",
            })?;
        let total_accumulated: U512 = U512::from(monero_randomx_diff.as_u128());

        let result = BlockHeaderAccumulatedData {
            hash,
            total_kernel_offset,
            achieved_difficulty: achieved_target.achieved(),
            total_accumulated_difficulty: total_accumulated,
            accumulated_monero_randomx_difficulty: monero_randomx_diff,
            target_difficulty: achieved_target.target(),
        };
        trace!(
            target: LOG_TARGET,
            "Calculated: Tot_acc_diff {}, Monero RandomX {}",
            result.total_accumulated_difficulty,
            result.accumulated_monero_randomx_difficulty,
        );
        Ok(result)
    }
}

#[cfg(test)]
mod test {
    use tari_common::configuration::Network;
    use tari_common_types::types::FixedHash;
    use tari_transaction_components::{consensus::ConsensusConstantsBuilder, tari_proof_of_work::Difficulty};

    use super::*;

    fn next(
        previous: &BlockHeaderAccumulatedData,
        hash_byte: u8,
        target: u64,
        achieved: u64,
    ) -> BlockHeaderAccumulatedData {
        let constants = ConsensusConstantsBuilder::new(Network::LocalNet).build();
        let target = Difficulty::from_u64(target).unwrap();
        let achieved_target = AchievedTargetDifficulty::try_construct(
            PowAlgorithm::RandomXM,
            target,
            target,
            Difficulty::from_u64(achieved).unwrap(),
        )
        .unwrap();
        BlockHeaderAccumulatedDataBuilder::from_previous(previous)
            .with_hash(FixedHash::from([hash_byte; 32]))
            .with_total_kernel_offset(PrivateKey::default())
            .with_achieved_target_difficulty(achieved_target)
            .build(&constants)
            .unwrap()
    }

    /// Story 2.2: chain weight is one difficulty factor. Past genesis, the total accumulated difficulty that fork
    /// choice compares is exactly the accumulated Monero RandomX difficulty, which grows by each block's target.
    #[test]
    fn chain_weight_is_the_accumulated_randomx_difficulty() {
        let genesis = BlockHeaderAccumulatedData::genesis(FixedHash::zero(), PrivateKey::default());
        let first = next(&genesis, 1, 1_000, 5_000);
        let second = next(&first, 2, 2_500, 2_500);

        let genesis_randomx = genesis.accumulated_monero_randomx_difficulty.as_u128();
        assert_eq!(first.accumulated_monero_randomx_difficulty.as_u128(), genesis_randomx + 1_000);
        assert_eq!(
            second.accumulated_monero_randomx_difficulty.as_u128(),
            genesis_randomx + 1_000 + 2_500
        );
        for data in [&first, &second] {
            assert_eq!(
                data.total_accumulated_difficulty,
                U512::from(data.accumulated_monero_randomx_difficulty.as_u128()),
                "chain weight must be the single RandomX factor"
            );
        }
    }
}
