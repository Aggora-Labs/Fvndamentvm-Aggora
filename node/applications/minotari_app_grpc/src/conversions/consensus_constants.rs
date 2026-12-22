// Copyright 2020. The Tari Project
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

use std::{collections::HashMap, convert::TryFrom, iter::FromIterator};

use tari_transaction_components::{
    consensus::{
        ConsensusConstants,
        emission::{Emission, EmissionSchedule},
    },
    tari_proof_of_work::PowAlgorithm,
};

use crate::tari_rpc as grpc;

impl From<ConsensusConstants> for grpc::ConsensusConstants {
    #[allow(clippy::too_many_lines)]
    fn from(cc: ConsensusConstants) -> Self {
        // AGC's emission schedule (Story 2.3, D-10/D-11) takes no per-network parameters, so
        // there is nothing left on `cc` to read here. `emission_initial` keeps reporting the one
        // number that is still meaningful under AGC's rule -- the fixed reward at block 1
        // (`docs/economy.md` §3). Tari's multiplicative decay array and its percentage-tail
        // parameters have no AGC equivalent: `emission_decay` is empty, and `inflation_bips` /
        // `tail_epoch_length` are zero, same as the already-deprecated `emission_tail` below.
        // AGC's own fixed 600 AGC floor (`phase1_math::TAIL_REWARD`) is not carried over this
        // wire message.
        let emission_initial = EmissionSchedule::new().block_reward(1);
        let weight_params = cc.transaction_weight_params().params();
        let input_version_range = cc.input_version_range().clone().into_inner();
        let input_version_range = grpc::Range {
            min: u64::from(input_version_range.0.as_u8()),
            max: u64::from(input_version_range.1.as_u8()),
        };
        let kernel_version_range = cc.kernel_version_range().clone().into_inner();
        let kernel_version_range = grpc::Range {
            min: u64::from(kernel_version_range.0.as_u8()),
            max: u64::from(kernel_version_range.1.as_u8()),
        };
        let valid_blockchain_version_range = cc.valid_blockchain_version_range().clone().into_inner();
        let valid_blockchain_version_range = grpc::Range {
            min: u64::from(valid_blockchain_version_range.0),
            max: u64::from(valid_blockchain_version_range.1),
        };
        let transaction_weight = cc.transaction_weight_params();
        let features_and_scripts_bytes_per_gram = transaction_weight.params().features_and_scripts_bytes_per_gram.get();
        let transaction_weight = grpc::WeightParams {
            kernel_weight: cc.transaction_weight_params().params().kernel_weight,
            input_weight: cc.transaction_weight_params().params().input_weight,
            output_weight: cc.transaction_weight_params().params().output_weight,
            features_and_scripts_bytes_per_gram,
        };
        let output_version_range = cc.output_version_range();
        let outputs = grpc::Range {
            min: u64::from(output_version_range.outputs.start().as_u8()),
            max: u64::from(output_version_range.outputs.end().as_u8()),
        };
        let features = grpc::Range {
            min: u64::from(output_version_range.features.start().as_u8()),
            max: u64::from(output_version_range.features.end().as_u8()),
        };

        let output_version_range = grpc::OutputsVersion {
            outputs: Some(outputs),
            features: Some(features),
        };

        let permitted_output_types = cc.permitted_output_types();
        let permitted_output_types = permitted_output_types
            .iter()
            .map(|ot| i32::from(ot.as_byte()))
            .collect::<Vec<i32>>();

        let mut permitted_range_proof_types = Vec::with_capacity(cc.permitted_range_proof_types().len());
        for (output_type, range_proof_types) in cc.permitted_range_proof_types() {
            permitted_range_proof_types.push(grpc::PermittedRangeProofs {
                output_type: i32::from(output_type.as_byte()),
                range_proof_types: range_proof_types
                    .iter()
                    .map(|rpt| i32::from(rpt.as_byte()))
                    .collect::<Vec<i32>>(),
            });
        }

        let monero_randomx_pow = grpc::PowAlgorithmConstants {
            max_difficulty: cc.max_pow_difficulty(PowAlgorithm::RandomXM).as_u64(),
            min_difficulty: cc.min_pow_difficulty(PowAlgorithm::RandomXM).as_u64(),
            target_time: cc.pow_target_block_interval(PowAlgorithm::RandomXM),
        };

        let proof_of_work = HashMap::from_iter([(0u32, monero_randomx_pow)]);

        #[allow(deprecated)]
        Self {
            coinbase_min_maturity: cc.coinbase_min_maturity(),
            blockchain_version: u16::from(cc.blockchain_version()).into(),
            future_time_limit: cc.ftl().as_u64(),
            difficulty_block_window: cc.difficulty_block_window(),
            pow_backoff_cap: cc.pow_backoff_cap(),
            max_block_transaction_weight: cc.max_block_transaction_weight(),
            max_block_coinbase_count: cc.max_block_coinbase_count(),
            pow_algo_count: cc.pow_algo_count(),
            median_timestamp_count: u64::try_from(cc.median_timestamp_count()).unwrap_or(0),
            emission_initial: emission_initial.into(),
            emission_decay: vec![],
            emission_tail: 0,
            inflation_bips: 0,
            tail_epoch_length: 0,
            block_weight_inputs: weight_params.input_weight,
            block_weight_outputs: weight_params.output_weight,
            block_weight_kernels: weight_params.kernel_weight,
            max_script_byte_size: cc.max_script_byte_size() as u64,
            pre_mine_value: cc.pre_mine_value().as_u64(),
            effective_from_height: cc.effective_from_height(),
            input_version_range: Some(input_version_range),
            kernel_version_range: Some(kernel_version_range),
            valid_blockchain_version_range: Some(valid_blockchain_version_range),
            proof_of_work,
            transaction_weight: Some(transaction_weight),
            max_randomx_seed_height: cc.max_randomx_seed_height(),
            output_version_range: Some(output_version_range),
            permitted_output_types,
            permitted_range_proof_types,
            epoch_length: cc.epoch_length(),
            validator_node_registration_min_deposit_amount: cc
                .validator_node_registration_min_deposit_amount()
                .as_u64(),
            validator_node_registration_min_lock_height: cc.validator_node_registration_min_lock_height(),
            validator_node_registration_shuffle_interval_epoch: cc
                .validator_node_registration_shuffle_interval()
                .as_u64(),
            vn_registration_max_vns_initial_epoch: cc.vn_registration_max_vns_initial_epoch(),
            vn_registration_max_vns_per_epoch: cc.vn_registration_max_vns_per_epoch(),
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    /// AGC's emission schedule (Story 2.3, D-10/D-11) takes no per-network parameters, so this
    /// wire message's emission fields have nothing left to carry except the fixed block-1 reward.
    /// Nothing else in the repo checks this conversion or the `get_constants` gRPC handler that
    /// returns it, so a future regression in any of these four fields would ship silently.
    #[test]
    fn emission_fields_report_agcs_fixed_schedule_not_a_per_network_curve() {
        let cc = ConsensusConstants::mainnet()[0].clone();
        let grpc_cc: grpc::ConsensusConstants = cc.into();

        assert_eq!(grpc_cc.emission_initial, EmissionSchedule::new().block_reward(1).as_u64());
        assert!(grpc_cc.emission_decay.is_empty());
        assert_eq!(grpc_cc.inflation_bips, 0);
        assert_eq!(grpc_cc.tail_epoch_length, 0);
    }
}
