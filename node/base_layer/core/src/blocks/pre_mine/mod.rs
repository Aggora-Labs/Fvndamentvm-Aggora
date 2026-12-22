// Copyright 2024. The Tari Project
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

use tari_common::configuration::Network;
use tari_transaction_components::tari_amount::{MicroMinotari, Minotari};

/// The average amount of blocks per day based on the target block time
pub const BLOCKS_PER_DAY: u64 = 24 * 60 / 2;

/// Token unlock schedule
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UnlockSchedule {
    /// Network rewards
    pub network_rewards: Apportionment,
    /// Protocol tokens
    pub protocol: Apportionment,
    /// Community tokens
    pub community: Apportionment,
    /// Contributors' tokens
    pub contributors: Apportionment,
    /// Participants' tokens
    pub participants: Apportionment,
}

/// Token apportionment
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Apportionment {
    /// Beneficiary of the apportionment
    pub beneficiary: String,
    /// Percentage of total tokens
    pub percentage: u64,
    /// Total tokens for this apportionment
    pub tokens_amount: Minotari,
    /// Token release cadence schedule
    pub schedule: Option<ReleaseCadence>,
}

/// Token release cadence
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReleaseCadence {
    /// Initial lockup days
    pub initial_lockup_days: u64,
    /// Monthly fraction release factor
    pub monthly_fraction_denominator: u64,
    /// Upfront release percentage
    pub upfront_release: Vec<ReleaseStrategy>,
    /// Expected payout period in blocks from after the initial lockup
    pub expected_payout_period_blocks: u64,
}

/// The upfront release of tokens
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReleaseStrategy {
    /// Proportional upfront release
    Proportional(ProportionalRelease),
    /// Custom specified upfront release
    Custom(Vec<CustomRelease>),
    /// Upfront release taken from the regular cadence
    FromCadence(Vec<CadenceRelease>),
}

impl Default for ReleaseStrategy {
    fn default() -> Self {
        Self::Proportional(ProportionalRelease::default())
    }
}

/// The upfront tokens to be released on a proportional basis
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProportionalRelease {
    /// The fraction of the total tokens to be released upfront
    pub percentage: u64,
    /// The number of tokens it has to be divided into
    pub number_of_tokens: u64,
}

/// The upfront tokens to be released on a custom schedule
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CustomRelease {
    /// The value of the token
    pub value: Minotari,
    /// The maturity of the token
    pub maturity: u64,
}

/// The upfront tokens to be released on a cadence basis, where the token value is removed from a specific period in the
/// parent schedule
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CadenceRelease {
    /// The value of the token
    pub value: Minotari,
    /// The period in the release cadence the token is taken from
    pub taken_from_period: u64,
    /// The maturity of the token
    pub maturity: u64,
}

fn get_expected_payout_grace_period_blocks(network: Network) -> u64 {
    match network {
        Network::MainNet => {
            BLOCKS_PER_DAY * 30 * 6 // 6 months
        },
        _ => {
            BLOCKS_PER_DAY // 1 day
        },
    }
}

/// Get the total spendable pre-mine amount in circulation at the specified height. FR3: zero on every AGC network at
/// every height, because `get_pre_mine_items` is empty (Story 2.1). This feeds the node's reported circulating supply.
pub fn pre_mine_spendable_at_height(height: u64, network: Network) -> Result<MicroMinotari, String> {
    let pre_mine_items = get_pre_mine_items(network)?;
    Ok(pre_mine_items
        .iter()
        .filter(|v| v.original_maturity <= height)
        .map(|v| v.value)
        .sum())
}

/// Get the tokenomics unlock schedule as per the specification - see `https://tari.substack.com/p/tari-tokenomics`
pub fn get_tokenomics_pre_mine_unlock_schedule(network: Network) -> UnlockSchedule {
    UnlockSchedule {
        network_rewards: Apportionment {
            beneficiary: "network_rewards".to_string(),
            percentage: 70,
            tokens_amount: 14_700_000_000.into(),
            schedule: None,
        },
        protocol: Apportionment {
            beneficiary: "protocol".to_string(),
            percentage: 9,
            tokens_amount: 1_890_000_000.into(),
            schedule: Some(ReleaseCadence {
                initial_lockup_days: 180,
                monthly_fraction_denominator: 48,
                upfront_release: vec![
                    ReleaseStrategy::Proportional(ProportionalRelease {
                        percentage: 40,
                        number_of_tokens: 20,
                    }),
                    ReleaseStrategy::Custom({
                        // 129,600 = 720 (blocks per day) * 30 (days per month) * 6 (months)
                        vec![
                            CustomRelease {
                                value: 1.into(),
                                maturity: 0,
                            },
                            CustomRelease {
                                value: 1.into(),
                                maturity: 0,
                            },
                            CustomRelease {
                                value: 1.into(),
                                maturity: 129_600,
                            },
                            CustomRelease {
                                value: 1.into(),
                                maturity: 129_600,
                            },
                        ]
                    }),
                ],
                expected_payout_period_blocks: get_expected_payout_grace_period_blocks(network),
            }),
        },
        community: Apportionment {
            beneficiary: "community".to_string(),
            percentage: 5,
            tokens_amount: 1_050_000_000.into(),
            schedule: Some(ReleaseCadence {
                initial_lockup_days: 180,
                monthly_fraction_denominator: 12,
                upfront_release: vec![],
                expected_payout_period_blocks: get_expected_payout_grace_period_blocks(network),
            }),
        },
        contributors: Apportionment {
            beneficiary: "contributors".to_string(),
            percentage: 4,
            tokens_amount: 840_000_000.into(),
            schedule: Some(ReleaseCadence {
                initial_lockup_days: 365,
                monthly_fraction_denominator: 60,
                upfront_release: contributors_upfront_release(),
                expected_payout_period_blocks: get_expected_payout_grace_period_blocks(network),
            }),
        },
        participants: Apportionment {
            beneficiary: "participants".to_string(),
            percentage: 12,
            tokens_amount: 2_520_000_000.into(),
            schedule: Some(ReleaseCadence {
                initial_lockup_days: 365,
                monthly_fraction_denominator: 24,
                upfront_release: vec![],
                expected_payout_period_blocks: get_expected_payout_grace_period_blocks(network),
            }),
        },
    }
}

#[rustfmt::skip]
#[allow(clippy::too_many_lines)]
fn contributors_upfront_release() -> Vec<ReleaseStrategy> {
    vec![
        ReleaseStrategy::FromCadence({
            vec![
                CadenceRelease { value: 809_645.into(), taken_from_period: 0, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 1, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 2, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 3, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 4, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 5, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 6, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 7, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 8, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 9, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 10, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 11, maturity: 0 },
                CadenceRelease { value: 809_645.into(), taken_from_period: 12, maturity: 0 },
            ]
        }),
        ReleaseStrategy::FromCadence({
            vec![
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 0, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 1, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 2, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 3, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 4, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 5, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 6, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 7, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 8, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 9, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 10, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 11, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 12, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 13, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 14, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 15, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 16, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 17, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 18, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 19, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 20, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 21, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 22, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 23, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 24, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 25, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 26, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 27, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 28, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 29, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 30, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 31, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 32, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 33, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 34, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 35, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 36, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 37, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 38, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 39, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 40, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 41, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 42, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 43, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 44, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 45, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 46, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 47, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 48, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 49, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 50, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 51, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 52, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 53, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 54, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 55, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 56, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 57, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 58, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 59, maturity: 0 },
            ]
        }),
        ReleaseStrategy::FromCadence({
            vec![
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 0, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 1, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 2, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 3, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 4, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 5, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 6, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 7, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 8, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 9, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 10, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 11, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 12, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 13, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 14, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 15, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 16, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 17, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 18, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 19, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 20, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 21, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 22, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 23, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 24, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 25, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 26, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 27, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 28, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 29, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 30, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 31, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 32, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 33, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 34, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 35, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 36, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 37, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 38, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 39, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 40, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 41, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 42, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 43, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 44, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 45, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 46, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 47, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 48, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 49, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 50, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 51, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 52, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 53, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 54, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 55, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 56, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 57, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 58, maturity: 0 },
                CadenceRelease { value: 1_260_000.into(), taken_from_period: 59, maturity: 0 },
            ]
        }),
        ReleaseStrategy::FromCadence({
            vec![
                CadenceRelease { value: 840_000.into(), taken_from_period: 0, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 1, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 2, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 3, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 4, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 5, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 6, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 7, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 8, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 9, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 10, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 11, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 12, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 13, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 14, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 15, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 16, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 17, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 18, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 19, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 20, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 21, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 22, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 23, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 24, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 25, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 26, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 27, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 28, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 29, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 30, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 31, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 32, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 33, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 34, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 35, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 36, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 37, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 38, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 39, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 40, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 41, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 42, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 43, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 44, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 45, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 46, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 47, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 48, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 49, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 50, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 51, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 52, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 53, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 54, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 55, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 56, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 57, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 58, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 59, maturity: 0 },
            ]
        }),
        ReleaseStrategy::FromCadence({
            vec![
                CadenceRelease { value: 840_000.into(), taken_from_period: 0, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 1, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 2, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 3, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 4, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 5, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 6, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 7, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 8, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 9, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 10, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 11, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 12, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 13, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 14, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 15, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 16, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 17, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 18, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 19, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 20, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 21, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 22, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 23, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 24, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 25, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 26, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 27, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 28, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 29, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 30, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 31, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 32, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 33, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 34, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 35, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 36, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 37, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 38, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 39, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 40, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 41, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 42, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 43, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 44, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 45, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 46, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 47, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 48, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 49, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 50, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 51, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 52, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 53, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 54, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 55, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 56, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 57, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 58, maturity: 0 },
                CadenceRelease { value: 840_000.into(), taken_from_period: 59, maturity: 0 },
            ]
        }),
    ]
}

/// Pre-mine values
#[derive(Debug)]
pub struct PreMineItem {
    /// The value of the pre-mine
    pub value: MicroMinotari,
    /// The maturity of the pre-mine at which it can be spend
    pub maturity: u64,
    /// The original maturity of the pre-mine taken into account any pre-release strategy
    pub original_maturity: u64,
    /// The fail-safe height (absolute height) at which the pre-mine can be spent by a backup or fail-safe wallet
    pub fail_safe_height: u64,
    /// The beneficiary of the pre-mine
    pub beneficiary: String,
}

/// Get the total pre-mine value. FR3: zero on every AGC network (Story 2.1); see `get_pre_mine_items`.
pub fn get_pre_mine_value(network: Network) -> Result<MicroMinotari, String> {
    let pre_mine_items = get_pre_mine_items(network)?;
    Ok(pre_mine_items.iter().map(|item| item.value).sum::<MicroMinotari>())
}

struct CadenceItem {
    taken_from_period: u64,
    value: Minotari,
}

/// Create a list of (token value, maturity in blocks) according to the amounts in the unlock schedule, based on the
/// apportionment and release cadence where 1 day equals 24 * 60 / 2 blocks.
#[allow(clippy::too_many_lines)]
pub fn create_pre_mine_output_values(schedule: UnlockSchedule) -> Result<Vec<PreMineItem>, String> {
    let mut values_with_maturity = Vec::new();
    let days_per_month = 365.25 / 12f64;
    #[allow(clippy::cast_possible_truncation)]
    let blocks_per_month = (days_per_month * BLOCKS_PER_DAY as f64) as u64;
    for apportionment in &[
        &schedule.network_rewards,
        &schedule.protocol,
        &schedule.community,
        &schedule.contributors,
        &schedule.participants,
    ] {
        if let Some(schedule) = apportionment.schedule.as_ref() {
            let mut tokens_value = apportionment.tokens_amount.uT().as_u64();
            let mut early_payout = Vec::new();

            // Upfront release
            for item in &schedule.upfront_release {
                match item {
                    ReleaseStrategy::Proportional(upfront_release) => {
                        if upfront_release.percentage > 100 {
                            return Err(format!(
                                "Upfront percentage must be less than or equal to 100 in {apportionment:?}"
                            ));
                        }
                        if apportionment
                            .tokens_amount
                            .uT()
                            .as_u64()
                            .checked_mul(upfront_release.percentage)
                            .is_none()
                        {
                            return Err(format!("Minotari calculation overflow in {apportionment:?}"));
                        }
                        if upfront_release.percentage > 0 {
                            // The `checked_mul` guard above proves the multiplication cannot overflow.
                            let upfront_tokens = tokens_value.saturating_mul(upfront_release.percentage) / 100;
                            tokens_value = tokens_value.saturating_sub(upfront_tokens);
                            let value_per_round = upfront_tokens
                                .checked_div(upfront_release.number_of_tokens)
                                .ok_or_else(|| format!("Zero number_of_tokens in {apportionment:?}"))?;
                            let mut assigned_tokens = 0u64;
                            for _ in 0..upfront_release.number_of_tokens.saturating_sub(1) {
                                values_with_maturity.push(PreMineItem {
                                    value: MicroMinotari::from(value_per_round),
                                    maturity: 0,
                                    original_maturity: 0,
                                    fail_safe_height: schedule.expected_payout_period_blocks,
                                    beneficiary: apportionment.beneficiary.clone(),
                                });
                                assigned_tokens = assigned_tokens.saturating_add(value_per_round);
                            }
                            values_with_maturity.push(PreMineItem {
                                value: MicroMinotari::from(upfront_tokens.saturating_sub(assigned_tokens)),
                                maturity: 0,
                                original_maturity: 0,
                                fail_safe_height: schedule.expected_payout_period_blocks,
                                beneficiary: apportionment.beneficiary.clone(),
                            });
                        }
                    },
                    ReleaseStrategy::Custom(upfront_release) => {
                        for release in upfront_release {
                            tokens_value = tokens_value.saturating_sub(release.value.uT().as_u64());
                            values_with_maturity.push(PreMineItem {
                                value: release.value.uT(),
                                maturity: release.maturity,
                                original_maturity: release.maturity,
                                fail_safe_height: release
                                    .maturity
                                    .saturating_add(schedule.expected_payout_period_blocks),
                                beneficiary: apportionment.beneficiary.clone(),
                            });
                        }
                    },
                    ReleaseStrategy::FromCadence(upfront_release) => {
                        for release in upfront_release {
                            early_payout.push(CadenceItem {
                                taken_from_period: release.taken_from_period,
                                value: release.value,
                            });
                            let original_maturity = schedule
                                .initial_lockup_days
                                .saturating_mul(BLOCKS_PER_DAY)
                                .saturating_add(release.taken_from_period.saturating_mul(blocks_per_month));
                            values_with_maturity.push(PreMineItem {
                                value: release.value.uT(),
                                maturity: release.maturity,
                                original_maturity,
                                fail_safe_height: original_maturity
                                    .saturating_add(schedule.expected_payout_period_blocks),
                                beneficiary: apportionment.beneficiary.clone(),
                            });
                        }
                    },
                }
            }

            // Combine all upfront 'ReleaseStrategy::FromCadence' payouts into a single value per period
            early_payout.sort_by_key(|x| x.taken_from_period);
            let mut periods = early_payout
                .iter()
                .map(|item| item.taken_from_period)
                .collect::<Vec<_>>();
            periods.dedup();
            let mut early_payouts_summed = Vec::with_capacity(periods.len());
            for period in periods {
                let period_value: Minotari = MicroMinotari::from(
                    early_payout
                        .iter()
                        .filter(|item| item.taken_from_period == period)
                        .map(|item| item.value.uT().as_u64())
                        .sum::<u64>(),
                )
                .into();
                early_payouts_summed.push(CadenceItem {
                    taken_from_period: period,
                    value: period_value,
                });
            }

            // Monthly release
            let monthly_tokens = tokens_value
                .checked_div(schedule.monthly_fraction_denominator)
                .ok_or_else(|| format!("Zero monthly_fraction_denominator in {apportionment:?}"))?;
            let mut total_tokens = 0u64;
            let mut maturity = 0u64;
            for i in 0..schedule.monthly_fraction_denominator.saturating_sub(1) {
                total_tokens = total_tokens.saturating_add(monthly_tokens);
                maturity = schedule
                    .initial_lockup_days
                    .saturating_mul(BLOCKS_PER_DAY)
                    .saturating_add(i.saturating_mul(blocks_per_month));
                let adjusted_monthly_tokens =
                    if let Some(payout) = early_payouts_summed.iter().find(|item| item.taken_from_period == i) {
                        if payout.value.uT().as_u64() >= monthly_tokens {
                            return Err(format!(
                                "upfront 'FromCadence' payout exceeds allocated monthly payout {}, allocated: {}, \
                                 early payout {}",
                                i,
                                MicroMinotari::from(monthly_tokens),
                                payout.value.uT()
                            ));
                        }
                        monthly_tokens.saturating_sub(payout.value.uT().as_u64())
                    } else {
                        monthly_tokens
                    };
                values_with_maturity.push(PreMineItem {
                    value: MicroMinotari::from(adjusted_monthly_tokens),
                    maturity,
                    original_maturity: maturity,
                    fail_safe_height: maturity.saturating_add(schedule.expected_payout_period_blocks),
                    beneficiary: apportionment.beneficiary.clone(),
                });
            }
            let last_tokens = tokens_value.saturating_sub(total_tokens);
            let adjusted_last_tokens = if let Some(payout) = early_payouts_summed
                .iter()
                .find(|item| item.taken_from_period == schedule.monthly_fraction_denominator.saturating_sub(1))
            {
                if payout.value.uT().as_u64() >= last_tokens {
                    return Err(format!(
                        "upfront 'FromCadence' payout exceeds allocated monthly payout {}, allocated: {}, early \
                         payout {}",
                        schedule.monthly_fraction_denominator.saturating_sub(1),
                        MicroMinotari::from(last_tokens),
                        payout.value.uT()
                    ));
                }
                last_tokens.saturating_sub(payout.value.uT().as_u64())
            } else {
                last_tokens
            };
            maturity = maturity.saturating_add(blocks_per_month);
            values_with_maturity.push(PreMineItem {
                value: MicroMinotari::from(adjusted_last_tokens),
                maturity,
                original_maturity: maturity,
                fail_safe_height: maturity.saturating_add(schedule.expected_payout_period_blocks),
                beneficiary: apportionment.beneficiary.clone(),
            });
        }
    }
    Ok(values_with_maturity)
}

/// Get the pre-mine items of `network`'s genesis block. FR3: no AGC network has any (Story 2.1, D-20), so this is
/// always empty. Tari's tokenomics schedule (`get_tokenomics_pre_mine_unlock_schedule`) is still in this module as
/// tooling, but it describes Tari's genesis, not AGC's, and must never feed supply reporting or wallet spends.
pub fn get_pre_mine_items(network: Network) -> Result<Vec<PreMineItem>, String> {
    match network {
        Network::MainNet | Network::TestNet | Network::LocalNet => Ok(Vec::new()),
    }
}

/// FR3: no AGC network carries a pre-mine allocation (Story 2.1, D-20). Tari's per-network pre-mine JSON files
/// (mainnet/stagenet/nextnet/igor/esmeralda) were deleted from this fork rather than kept and ignored: a premine
/// allocation must never exist in this repository, embedded or not. `genesis_block.rs` never calls this function
/// for any AGC network; it is kept only because `get_pre_mine_items`/`create_pre_mine_output_values` above remain
/// generic tooling this crate exposes.
pub fn get_embedded_pre_mine_json(network: Network) -> &'static str {
    match network {
        Network::MainNet | Network::TestNet | Network::LocalNet => "",
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::indexing_slicing)]
    use std::{fs, fs::File, io::Write};

    use tari_common::configuration::Network;
    use tari_transaction_components::{
        consensus::{consensus_constants::MAINNET_PRE_MINE_VALUE, emission::Emission},
        tari_amount::{MicroMinotari, Minotari},
    };

    use crate::{
        blocks::pre_mine::{
            Apportionment,
            BLOCKS_PER_DAY,
            CustomRelease,
            ProportionalRelease,
            ReleaseCadence,
            ReleaseStrategy,
            contributors_upfront_release,
            create_pre_mine_output_values,
            get_expected_payout_grace_period_blocks,
            get_pre_mine_items,
            get_pre_mine_value,
            get_tokenomics_pre_mine_unlock_schedule,
            pre_mine_spendable_at_height,
        },
        consensus::BaseNodeConsensusManager,
    };

    #[ignore]
    #[tokio::test]
    async fn print_pre_mine_list() {
        let schedule = get_tokenomics_pre_mine_unlock_schedule(Network::MainNet);
        let pre_mine_items = create_pre_mine_output_values(schedule.clone()).unwrap();
        let base_dir = dirs_next::document_dir().unwrap();
        let file_path = base_dir.join("tari_pre_mine").join("create").join("pre_mine_items.csv");
        if let Some(path) = file_path.parent() &&
            !path.exists()
        {
            fs::create_dir_all(path).unwrap();
        }
        let mut file_stream = File::create(&file_path).expect("Could not create 'utxos.json'");

        file_stream
            .write_all("index,value,maturity,original_maturity,fail_safe_height,beneficiary\n".as_bytes())
            .unwrap();
        for (index, item) in pre_mine_items.iter().enumerate() {
            file_stream
                .write_all(
                    format!(
                        "{},{},{},{},{},{}\n",
                        index,
                        item.value,
                        item.maturity,
                        item.original_maturity,
                        item.fail_safe_height,
                        item.beneficiary,
                    )
                    .as_bytes(),
                )
                .unwrap();
        }
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn test_get_tokenomics_pre_mine_unlock_schedule() {
        for network in [
            Network::LocalNet,
            Network::MainNet,
            Network::TestNet,
        ] {
            let expected_payout_period_blocks = match network {
                Network::MainNet => {
                    BLOCKS_PER_DAY * 30 * 6 // 6 months
                },
                _ => {
                    BLOCKS_PER_DAY // 1 day
                },
            };
            let schedule = get_tokenomics_pre_mine_unlock_schedule(network);
            assert_eq!(schedule.network_rewards, Apportionment {
                beneficiary: "network_rewards".to_string(),
                percentage: 70,
                tokens_amount: 14_700_000_000.into(),
                schedule: None,
            });
            assert_eq!(schedule.protocol, Apportionment {
                beneficiary: "protocol".to_string(),
                percentage: 9,
                tokens_amount: 1_890_000_000.into(),
                schedule: Some(ReleaseCadence {
                    initial_lockup_days: 180,
                    monthly_fraction_denominator: 48,
                    upfront_release: vec![
                        ReleaseStrategy::Proportional(ProportionalRelease {
                            percentage: 40,
                            number_of_tokens: 20,
                        }),
                        ReleaseStrategy::Custom({
                            vec![
                                CustomRelease {
                                    value: 1.into(),
                                    maturity: 0,
                                },
                                CustomRelease {
                                    value: 1.into(),
                                    maturity: 0,
                                },
                                CustomRelease {
                                    value: 1.into(),
                                    maturity: 129_600,
                                },
                                CustomRelease {
                                    value: 1.into(),
                                    maturity: 129_600,
                                },
                            ]
                        }),
                    ],
                    expected_payout_period_blocks,
                }),
            });
            let percentage = if let ReleaseStrategy::Proportional(release) =
                &schedule.protocol.schedule.unwrap().upfront_release[0]
            {
                release.percentage
            } else {
                panic!("Expected ReleaseStrategy::Proportional");
            };
            assert_eq!(schedule.protocol.tokens_amount * percentage / 100, 756_000_000.into());
            assert_eq!(schedule.community, Apportionment {
                beneficiary: "community".to_string(),
                percentage: 5,
                tokens_amount: 1_050_000_000.into(),
                schedule: Some(ReleaseCadence {
                    initial_lockup_days: 180,
                    monthly_fraction_denominator: 12,
                    upfront_release: vec![],
                    expected_payout_period_blocks,
                }),
            });
            assert_eq!(schedule.contributors, Apportionment {
                beneficiary: "contributors".to_string(),
                percentage: 4,
                tokens_amount: 840_000_000.into(),
                schedule: Some(ReleaseCadence {
                    initial_lockup_days: 365,
                    monthly_fraction_denominator: 60,
                    upfront_release: contributors_upfront_release(),
                    expected_payout_period_blocks,
                }),
            });
            assert_eq!(schedule.participants, Apportionment {
                beneficiary: "participants".to_string(),
                percentage: 12,
                tokens_amount: 2_520_000_000.into(),
                schedule: Some(ReleaseCadence {
                    initial_lockup_days: 365,
                    monthly_fraction_denominator: 24,
                    upfront_release: vec![],
                    expected_payout_period_blocks,
                }),
            });

            assert_eq!(
                schedule.participants.percentage +
                    schedule.contributors.percentage +
                    schedule.community.percentage +
                    schedule.protocol.percentage +
                    schedule.network_rewards.percentage,
                100
            );

            assert_eq!(
                schedule.participants.tokens_amount +
                    schedule.contributors.tokens_amount +
                    schedule.community.tokens_amount +
                    schedule.protocol.tokens_amount +
                    schedule.network_rewards.tokens_amount,
                21_000_000_000.into()
            );
        }
    }

    #[test]
    fn test_create_pre_mine_total_value() {
        for network in [
            Network::LocalNet,
            Network::MainNet,
            Network::TestNet,
        ] {
            // FR3: AGC's genesis carries no pre-mine on any network (Story 2.1).
            assert_eq!(get_pre_mine_value(network).unwrap(), MicroMinotari::zero(), "{network}");
            assert!(get_pre_mine_items(network).unwrap().is_empty(), "{network}");
            // Tari's tokenomics schedule, still here as tooling, still adds up to Tari's pre-mine.
            let tari_schedule_value = create_pre_mine_output_values(get_tokenomics_pre_mine_unlock_schedule(network))
                .unwrap()
                .iter()
                .map(|item| item.value)
                .sum::<MicroMinotari>();
            assert_eq!(tari_schedule_value, MAINNET_PRE_MINE_VALUE, "{network}");
        }
    }

    #[test]
    fn test_contributors_upfront_release_totals() {
        let upfront_release = contributors_upfront_release();
        let min_period = upfront_release
            .iter()
            .filter_map(|strategy| match strategy {
                ReleaseStrategy::FromCadence(item) => item.iter().map(|entry| entry.taken_from_period).min(),
                _ => None,
            })
            .min()
            .unwrap();
        assert_eq!(min_period, 0);

        let max_period = upfront_release
            .iter()
            .filter_map(|strategy| match strategy {
                ReleaseStrategy::FromCadence(item) => item.iter().map(|entry| entry.taken_from_period).max(),
                _ => None,
            })
            .max()
            .unwrap();
        assert_eq!(max_period, 59);

        let mut total_value = 0;
        for (i, item) in upfront_release.iter().enumerate() {
            let tranche_value = match item {
                ReleaseStrategy::FromCadence(item) => item.iter().map(|entry| entry.value.uT().as_u64()).sum::<u64>(),
                _ => 0,
            };
            total_value += tranche_value;
            match i {
                0 => assert_eq!(tranche_value, MicroMinotari::from(Minotari::from(10_525_385)).as_u64()),
                1 => assert_eq!(tranche_value, MicroMinotari::from(Minotari::from(75_600_000)).as_u64()),
                2 => assert_eq!(tranche_value, MicroMinotari::from(Minotari::from(75_600_000)).as_u64()),
                3 => assert_eq!(tranche_value, MicroMinotari::from(Minotari::from(50_400_000)).as_u64()),
                4 => assert_eq!(tranche_value, MicroMinotari::from(Minotari::from(50_400_000)).as_u64()),
                _ => panic!("Unexpected upfront release strategy"),
            }
        }
        assert_eq!(total_value, MicroMinotari::from(Minotari::from(262_525_385)).as_u64());

        for i in 0..60 {
            let value_per_period = upfront_release
                .iter()
                .map(|entry| match entry {
                    ReleaseStrategy::FromCadence(item) => item
                        .iter()
                        .filter(|entry| entry.taken_from_period == i)
                        .map(|entry| MicroMinotari::from(entry.value).as_u64())
                        .collect::<Vec<_>>()
                        .iter()
                        .sum::<u64>(),
                    _ => 0,
                })
                .collect::<Vec<_>>()
                .iter()
                .sum::<u64>();
            if i <= 12 {
                assert_eq!(
                    value_per_period,
                    MicroMinotari::from(Minotari::from(809_645 + 4_200_000)).as_u64()
                );
            } else {
                assert_eq!(
                    value_per_period,
                    MicroMinotari::from(Minotari::from(4_200_000)).as_u64()
                );
            }
        }
    }

    #[test]
    fn test_pre_mine_fail_safe_height() {
        for network in [
            Network::LocalNet,
            Network::MainNet,
            Network::TestNet,
        ] {
            let schedule = get_tokenomics_pre_mine_unlock_schedule(network);
            let pre_mine_items = create_pre_mine_output_values(schedule.clone()).unwrap();
            for item in pre_mine_items {
                assert_eq!(
                    item.fail_safe_height,
                    item.original_maturity + get_expected_payout_grace_period_blocks(network)
                );
            }
        }
    }

    #[test]
    fn test_create_pre_mine_output_values() {
        let schedule = get_tokenomics_pre_mine_unlock_schedule(Network::default());
        let pre_mine_items = create_pre_mine_output_values(schedule.clone()).unwrap();

        // Verify pre_mine items as per `https://tari.substack.com/p/tari-tokenomics`
        // Tari's schedule, not AGC's pre-mine (which is zero, FR3).
        let total_pre_mine_value = pre_mine_items.iter().map(|item| item.value).sum::<MicroMinotari>();
        let total_tokens = schedule.network_rewards.tokens_amount +
            schedule.protocol.tokens_amount +
            schedule.community.tokens_amount +
            schedule.contributors.tokens_amount +
            schedule.participants.tokens_amount;
        let total_value = MicroMinotari::from(total_tokens);
        assert_eq!(
            total_pre_mine_value + MicroMinotari::from(schedule.network_rewards.tokens_amount),
            total_value
        );
        let protocol_tokens = pre_mine_items
            .iter()
            .filter(|item| item.beneficiary == "protocol")
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(protocol_tokens, MicroMinotari::from(schedule.protocol.tokens_amount));

        let protocol_tokens_at_start = pre_mine_items
            .iter()
            .filter(|item| item.beneficiary == "protocol" && item.maturity == 0)
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(protocol_tokens_at_start, MicroMinotari::from(756_000_002 * 1_000_000));
        let community_tokens_at_start = pre_mine_items
            .iter()
            .filter(|item| item.beneficiary == "community" && item.maturity == 0)
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(community_tokens_at_start, MicroMinotari::zero());
        let contributors_tokens_at_start = pre_mine_items
            .iter()
            .filter(|item| item.beneficiary == "contributors" && item.maturity == 0)
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(
            contributors_tokens_at_start,
            MicroMinotari::from(262_525_385 * 1_000_000)
        );
        let participants_tokens_at_start = pre_mine_items
            .iter()
            .filter(|item| item.beneficiary == "participants" && item.maturity == 0)
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(participants_tokens_at_start, MicroMinotari::zero());
        let all_tokens_at_start = pre_mine_items
            .iter()
            .filter(|item| item.maturity == 0)
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(
            all_tokens_at_start,
            protocol_tokens_at_start +
                community_tokens_at_start +
                contributors_tokens_at_start +
                participants_tokens_at_start
        );

        let community_tokens = pre_mine_items
            .iter()
            .filter(|item| item.beneficiary == "community")
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(community_tokens, MicroMinotari::from(schedule.community.tokens_amount));
        let contributors_tokens = pre_mine_items
            .iter()
            .filter(|item| item.beneficiary == "contributors")
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(
            contributors_tokens,
            MicroMinotari::from(schedule.contributors.tokens_amount)
        );
        let participants_tokens = pre_mine_items
            .iter()
            .filter(|item| item.beneficiary == "participants")
            .map(|item| item.value)
            .sum::<MicroMinotari>();
        assert_eq!(
            participants_tokens,
            MicroMinotari::from(schedule.participants.tokens_amount)
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn test_total_spendable_supply_at_height() {
        // Initial maturity schedule up to 3 weeks ( | height | (maturity) |):
        // | 0 -> 5040 - 1 | (720) |
        //                 | 5040 -> 10080 - 1 | (540) |
        //                                     | 10080 -> 15000 - 1 | (360) |
        //                                                          | 15000 -> | (180) |

        let network = Network::MainNet;
        let consensus_manager = BaseNodeConsensusManager::builder(network)
            .build()
            .map_err(|e| e.to_string())
            .unwrap();
        let emission_schedule = consensus_manager.emission_schedule();
        // FR3 (Story 2.1): AGC's genesis holds no pre-mine, so none of it is ever spendable.
        //
        // Story 2.3 removed Tari's own inherited emission curve, which this test used to cross-check against Tari's
        // pre-mine unlock schedule (added back to the mined side, since AGC's real pre-mine is always zero) as an
        // independent oracle for these exact heights. That cross-check no longer means anything -- AGC never had
        // that pre-mine -- so it is gone; what this test actually exercises, the maturity-tranche arithmetic below,
        // is untouched by Story 2.3 and still checked directly against `emission_schedule` itself.
        let genesis_pre_mine = consensus_manager.total_pre_mine_in_genesis_block();
        assert_eq!(genesis_pre_mine, MicroMinotari::zero());
        let maturity_tranches = consensus_manager.get_maturity_tranches();

        for height in [
            // Within 1st tranche
            0,
            maturity_tranches[0].maturity / 2,
            // Within 2nd tranche
            maturity_tranches[1].effective_from_height,
            maturity_tranches[1].effective_from_height + maturity_tranches[0].maturity / 2,
            maturity_tranches[1].effective_from_height + maturity_tranches[0].maturity,
            // Within 3rd tranche
            maturity_tranches[2].effective_from_height,
            maturity_tranches[2].effective_from_height + maturity_tranches[1].maturity / 2,
            maturity_tranches[2].effective_from_height + maturity_tranches[1].maturity,
            // Within 4th tranche
            maturity_tranches[3].effective_from_height,
            maturity_tranches[3].effective_from_height + maturity_tranches[2].maturity / 2,
            maturity_tranches[3].effective_from_height + maturity_tranches[2].maturity,
            // Further out, well past every tranche boundary
            180 * BLOCKS_PER_DAY,
            180 * BLOCKS_PER_DAY + 2 * 31 * BLOCKS_PER_DAY,
            180 * BLOCKS_PER_DAY + 5 * 31 * BLOCKS_PER_DAY,
            365 * BLOCKS_PER_DAY,
            365 * BLOCKS_PER_DAY + 2 * 31 * BLOCKS_PER_DAY,
            365 * BLOCKS_PER_DAY + 5 * 31 * BLOCKS_PER_DAY,
        ] {
            let rewards_at_height = emission_schedule.supply_at_block(height).saturating_sub(genesis_pre_mine);

            let matured_rewards_at_height = consensus_manager.block_rewards_spendable_at_height(height).unwrap();

            if height > 0 {
                assert!(rewards_at_height > matured_rewards_at_height);
            }

            assert_eq!(
                pre_mine_spendable_at_height(height, network).unwrap(),
                MicroMinotari::zero(),
                "FR3: no pre-mine is spendable at height {height}"
            );
            assert_eq!(
                consensus_manager.total_tokens_spendable_at_height(height).unwrap(),
                matured_rewards_at_height,
                "spendable supply at height {height} must be mined rewards only"
            );
        }

        // Verify that the spendable supply is monotonically increasing at tranche boundaries
        for tranche in [
            maturity_tranches[1].clone(),
            maturity_tranches[2].clone(),
            maturity_tranches[3].clone(),
        ] {
            assert!(
                consensus_manager
                    .block_rewards_spendable_at_height(tranche.effective_from_height + tranche.maturity - 2,)
                    .unwrap() <
                    consensus_manager
                        .block_rewards_spendable_at_height(tranche.effective_from_height + tranche.maturity - 1,)
                        .unwrap()
            );

            assert!(
                consensus_manager
                    .block_rewards_spendable_at_height(tranche.effective_from_height + tranche.maturity - 1,)
                    .unwrap() <
                    consensus_manager
                        .block_rewards_spendable_at_height(tranche.effective_from_height + tranche.maturity,)
                        .unwrap()
            );

            assert!(
                consensus_manager
                    .block_rewards_spendable_at_height(tranche.effective_from_height + tranche.maturity,)
                    .unwrap() <
                    consensus_manager
                        .block_rewards_spendable_at_height(tranche.effective_from_height + tranche.maturity + 1,)
                        .unwrap()
            );

            assert!(
                consensus_manager
                    .block_rewards_spendable_at_height(tranche.effective_from_height + tranche.maturity + 1,)
                    .unwrap() <
                    consensus_manager
                        .block_rewards_spendable_at_height(tranche.effective_from_height + tranche.maturity + 2,)
                        .unwrap()
            );
        }

        // Verify that the simple calculation of spendable supply does not match the actual spendable supply at tranche
        // boundaries
        let simple_calc = emission_schedule
            .supply_at_block(maturity_tranches[1].effective_from_height - 1)
            .saturating_sub(genesis_pre_mine);
        assert_eq!(
            simple_calc,
            consensus_manager
                .block_rewards_spendable_at_height(
                    maturity_tranches[1].effective_from_height - 1 + maturity_tranches[0].maturity,
                )
                .unwrap()
        );
        let simple_calc = emission_schedule
            .supply_at_block(maturity_tranches[1].effective_from_height)
            .saturating_sub(genesis_pre_mine);
        assert!(
            simple_calc >
                consensus_manager
                    .block_rewards_spendable_at_height(
                        maturity_tranches[1].effective_from_height + maturity_tranches[1].maturity,
                    )
                    .unwrap()
        );
    }
}
