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

use std::convert::TryFrom;

use log::*;
use tari_crypto::tari_utilities::{epoch_time::EpochTime, hex::Hex};
use tari_node_components::blocks::BlockHeaderValidationError;
use tari_transaction_components::tari_proof_of_work::{Difficulty, PowError};

use crate::{
    blocks::HeaderFields,
    proof_of_work::{
        AchievedTargetDifficulty,
        AdjustedTarget,
    },
    validation::ValidationError,
};

pub const LOG_TARGET: &str = "c::val::helpers";

/// Returns the median timestamp for the provided timestamps.
///
/// ## Panics
/// When an empty slice is given as this is undefined for median average.
/// https://math.stackexchange.com/a/3451015
pub fn calc_median_timestamp(timestamps: &[EpochTime]) -> Result<EpochTime, ValidationError> {
    let mut timestamps: Vec<EpochTime> = timestamps.to_vec();
    timestamps.sort();
    trace!(
        target: LOG_TARGET,
        "Calculate the median timestamp from {} timestamps",
        timestamps.len()
    );
    if timestamps.is_empty() {
        return Err(ValidationError::IncorrectNumberOfTimestampsProvided { expected: 1, actual: 0 });
    }

    let mid_index = timestamps.len() / 2;
    let median_timestamp = if timestamps.len().is_multiple_of(2) {
        trace!(
            target: LOG_TARGET,
            "No median timestamp available, estimating median as avg of [{}] and [{}]",
            timestamps.get(mid_index.saturating_sub(1)).expect("Already checked"),
            timestamps.get(mid_index).expect("Already checked"),
        );
        // To compute this mean, we use `u128` to avoid overflow with the internal `u64` typing
        // Note that the final cast back to `u64` will never truncate since each summand is bounded by `u64`
        // To make the linter happy, we use `u64::MAX` in the impossible case that the cast fails
        EpochTime::from(
            u64::try_from(
                u128::from(
                    timestamps
                        .get(mid_index.saturating_sub(1))
                        .expect("Already checked")
                        .as_u64(),
                )
                .saturating_add(u128::from(timestamps.get(mid_index).expect("Already checked").as_u64())) /
                    2,
            )
            .unwrap_or(u64::MAX),
        )
    } else {
        *timestamps.get(mid_index).expect("Already checked")
    };
    trace!(target: LOG_TARGET, "Median timestamp:{median_timestamp}");
    Ok(median_timestamp)
}
pub fn check_header_timestamp_greater_than_median<H: HeaderFields + ?Sized>(
    block_header: &H,
    timestamps: &[EpochTime],
) -> Result<(), ValidationError> {
    if timestamps.is_empty() {
        // unreachable due to sanity_check_timestamp_count
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidTimestamp("The timestamp is empty".to_string()),
        ));
    }

    let median_timestamp = calc_median_timestamp(timestamps)?;
    if block_header.timestamp() <= median_timestamp {
        warn!(
            target: LOG_TARGET,
            "Block header timestamp {} is less or equal than median timestamp: {} for block:{}",
            block_header.timestamp(),
            median_timestamp,
            block_header.header_hash().to_hex()
        );
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidTimestamp(format!(
                "The timestamp `{}` was less or equal than the median timestamp `{}`",
                block_header.timestamp(), median_timestamp
            )),
        ));
    }

    Ok(())
}

/// The lowest stamp a block may carry against the HIGHEST of `timestamps` (its last `median_timestamp_count` parents): the highest less
/// `max_drop`, which is the network's future time limit. `None` for no parents.
///
/// Why the highest of the window and not the parent alone: from a high stamp, blocks could step down from the parent's stamp again and
/// again. Once 11 blocks stand on a stamp, the median rule keeps every later block above the same floor, and the median never falls. So no
/// block of a chain can ever be more than `max_drop` below any block before it, and each time stamps go back they cover at
/// most `max_drop` seconds again. They may do so again and again: what that is worth to a majority is measured in AIP-0001.
///
/// Why the future time limit: a node holds a block only if its stamp was at most its own clock plus that limit. So the floor is never above
/// the clock of a node that holds the parents, and a true stamp is never too low because of this rule.
pub fn lowest_timestamp_below_highest(timestamps: &[EpochTime], max_drop: u64) -> Option<EpochTime> {
    let highest = timestamps.iter().max()?;
    Some(EpochTime::from(highest.as_u64().saturating_sub(max_drop)))
}

/// Refuses a header stamped more than `max_drop` seconds below the highest of `timestamps`, the same window of parents that
/// [`check_header_timestamp_greater_than_median`] reads.
pub fn check_header_timestamp_not_far_below_highest<H: HeaderFields + ?Sized>(
    block_header: &H,
    timestamps: &[EpochTime],
    max_drop: u64,
) -> Result<(), ValidationError> {
    let Some(lowest) = lowest_timestamp_below_highest(timestamps, max_drop) else {
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidTimestamp("The timestamp is empty".to_string()),
        ));
    };
    if block_header.timestamp() < lowest {
        warn!(
            target: LOG_TARGET,
            "Block header timestamp {} is more than {} s below the highest of its last {} parents (lowest allowed: {}) for block:{}",
            block_header.timestamp(),
            max_drop,
            timestamps.len(),
            lowest,
            block_header.header_hash().to_hex()
        );
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidTimestamp(format!(
                "The timestamp `{}` was more than {} s below the highest of its last parents: the lowest allowed is `{}`",
                block_header.timestamp(), max_drop, lowest
            )),
        ));
    }
    Ok(())
}

/// Story 12.2: the comparison of an `achieved` difficulty with the target (what `check_target_difficulty` used to do after measuring). The achieved
/// difficulty is a pure function of the header (and the chain's aux id); the target is a property of the branch being judged. The
/// engine caches the first and re-runs this comparison at every door, so one header costs one RandomX hash.
pub fn check_achieved_difficulty<H: HeaderFields + ?Sized>(
    block_header: &H,
    target: AdjustedTarget,
    achieved: Difficulty,
) -> Result<AchievedTargetDifficulty, ValidationError> {
    match AchievedTargetDifficulty::try_construct(block_header.pow_algo(), target.base, target.adjusted, achieved) {
        Some(achieved_target) => Ok(achieved_target),
        None => {
            warn!(
                target: LOG_TARGET,
                "Proof of work for {} at height {} was below the target difficulty. Achieved: {}, Target: {} (adjusted: {})",
                block_header.header_hash().to_hex(),
                block_header.height(),
                achieved,
                target.base,
                target.adjusted
            );
            Err(ValidationError::BlockHeaderError(
                BlockHeaderValidationError::ProofOfWorkError(PowError::AchievedDifficultyTooLow {
                    achieved,
                    target: target.adjusted,
                }),
            ))
        },
    }
}

// Story 2.1/2.5 (DW-13): `check_validator_node_registration`, `check_validator_node_exit` and `check_eviction_proof`
// used to live here, each querying the validator-node registry this story removes. AGC has no DAN-style second
// layer (docs/design.md). Any output carrying a `ValidatorNodeRegistration`, `CodeTemplateRegistration`,
// `EvictionProof` or `ValidatorNodeExit` sidechain feature is already refused, unconditionally, by internal body
// validation (`check_sidechain_feature_supported`, reached from `validate_individual_output` in
// `tari_transaction_components`), which runs for mempool transactions and block bodies alike; `handle_sidechain_utxo`
// (`lmdb_db.rs`) refuses to insert one as a backstop. With the registry they queried always empty, the registration
// and eviction checks passed, and the exit check always rejected (no validator node is ever active), so removing them
// changes no outcome: such outputs are still refused before a block containing one is accepted.

#[cfg(test)]
mod test {
    use tari_test_utils::unpack_enum;
    use tari_transaction_components::{crypto_factories::CryptoFactories, test_helpers, test_helpers::TestParams};

    use super::*;

    mod is_all_unique_and_sorted {
        use tari_transaction_components::validation::helpers::is_all_unique_and_sorted;

        #[test]
        fn it_returns_true_when_nothing_to_compare() {
            assert!(is_all_unique_and_sorted::<_, usize>(&[]));
            assert!(is_all_unique_and_sorted(&[1]));
        }

        #[test]
        fn it_returns_true_when_unique_and_sorted() {
            let v = [1, 2, 3, 4, 5];
            assert!(is_all_unique_and_sorted(&v));
        }

        #[test]
        fn it_returns_false_when_unsorted() {
            let v = [2, 1, 3, 4, 5];
            assert!(!is_all_unique_and_sorted(&v));
        }

        #[test]
        fn it_returns_false_when_duplicate() {
            let v = [1, 2, 3, 4, 4];
            assert!(!is_all_unique_and_sorted(&v));
        }

        #[test]
        fn it_returns_false_when_duplicate_and_unsorted() {
            let v = [4, 2, 3, 0, 4];
            assert!(!is_all_unique_and_sorted(&v));
        }
    }

    mod calc_median_timestamp {
        use super::*;

        #[test]
        fn it_errors_on_empty() {
            assert!(calc_median_timestamp(&[]).is_err());
        }

        #[test]
        fn it_calculates_the_correct_median_timestamp() {
            let median_timestamp = calc_median_timestamp(&[0.into()]).unwrap();
            assert_eq!(median_timestamp, 0.into());

            let median_timestamp = calc_median_timestamp(&[123.into()]).unwrap();
            assert_eq!(median_timestamp, 123.into());

            let median_timestamp = calc_median_timestamp(&[2.into(), 4.into()]).unwrap();
            assert_eq!(median_timestamp, 3.into());

            let median_timestamp = calc_median_timestamp(&[0.into(), 100.into(), 0.into()]).unwrap();
            assert_eq!(median_timestamp, 0.into());

            let median_timestamp = calc_median_timestamp(&[1.into(), 2.into(), 3.into(), 4.into()]).unwrap();
            assert_eq!(median_timestamp, 2.into());

            let median_timestamp = calc_median_timestamp(&[1.into(), 2.into(), 3.into(), 4.into(), 5.into()]).unwrap();
            assert_eq!(median_timestamp, 3.into());
        }
    }

    /// The table of AIP-0001, at MainNet's limit: one second under the lowest legal stamp is refused, by this rule or by the
    /// median's as the table says, and the lowest is accepted by both.
    #[test]
    fn a_stamp_far_below_the_highest_follows_the_proposals_vectors() {
        use crate::blocks::genesis_kats::FixedHeader;
        let eleven: Vec<u64> = std::iter::once(3_000).chain(2_760..2_770).collect();
        let cases: [(&[u64], u64, u64); 5] = [
            (&[1_000], 1_001, 760),
            (&[1_000, 1_060, 1_120], 1_061, 880),
            (&[1_000, 1_010, 1_020, 3_000, 2_800], 1_021, 2_760),
            (&eleven, 2_766, 2_760),
            (&[100], 101, 0),
        ];
        for (window, by_median, by_highest) in cases {
            let parents: Vec<EpochTime> = window.iter().map(|t| EpochTime::from(*t)).collect();
            let above_median = |at| check_header_timestamp_greater_than_median(&FixedHeader::at(at), &parents).is_ok();
            let near_highest = |at| check_header_timestamp_not_far_below_highest(&FixedHeader::at(at), &parents, 240).is_ok();
            assert!(above_median(by_median) && !above_median(by_median - 1), "{window:?}");
            assert!(near_highest(by_highest) && (by_highest == 0 || !near_highest(by_highest - 1)), "{window:?}");
        }
        assert!(check_header_timestamp_not_far_below_highest(&FixedHeader::at(1), &[], 240).is_err(), "no parents");
    }

    mod check_coinbase_maturity {
        use tari_transaction_components::{
            aggregated_body::AggregateBody,
            key_manager::KeyManager,
            transaction_components::{RangeProofType, TransactionError},
        };

        use super::*;
        #[tokio::test]
        async fn it_succeeds_for_valid_coinbase() {
            let height = 1;
            let key_manager = KeyManager::new_random().unwrap();
            let test_params = TestParams::new(&key_manager);
            let rules = test_helpers::create_consensus_manager();
            let coinbase = test_helpers::create_coinbase_wallet_output(
                &test_params,
                height,
                None,
                RangeProofType::RevealedValue,
                &key_manager,
            );
            let coinbase_output = coinbase.to_transaction_output().unwrap();
            let coinbase_kernel = test_helpers::create_coinbase_kernel(coinbase.commitment_mask_key_id(), &key_manager);

            let body = AggregateBody::new_unsorted(vec![], vec![coinbase_output], vec![coinbase_kernel]);

            let reward = rules.calculate_coinbase_and_fees(height, body.kernels()).unwrap();
            let coinbase_lock_height = rules.consensus_constants(height).coinbase_min_maturity();
            body.check_coinbase_output(reward, coinbase_lock_height, &CryptoFactories::default(), height, 1)
                .unwrap();
        }

        #[tokio::test]
        async fn it_returns_error_for_invalid_coinbase_maturity() {
            let height = 1;
            let key_manager = KeyManager::new_random().unwrap();
            let test_params = TestParams::new(&key_manager);
            let rules = test_helpers::create_consensus_manager();
            let mut coinbase = test_helpers::create_coinbase_wallet_output(
                &test_params,
                height,
                None,
                RangeProofType::RevealedValue,
                &key_manager,
            );
            let mut features = coinbase.features().clone();
            features.maturity = 0;
            coinbase.set_features(features);
            let coinbase_output = coinbase.to_transaction_output().unwrap();
            let coinbase_kernel = test_helpers::create_coinbase_kernel(coinbase.commitment_mask_key_id(), &key_manager);

            let body = AggregateBody::new_unsorted(vec![], vec![coinbase_output], vec![coinbase_kernel]);

            let reward = rules.calculate_coinbase_and_fees(height, body.kernels()).unwrap();
            let coinbase_lock_height = rules.consensus_constants(height).coinbase_min_maturity();

            let err = body
                .check_coinbase_output(reward, coinbase_lock_height, &CryptoFactories::default(), height, 1)
                .unwrap_err();
            unpack_enum!(TransactionError::InvalidCoinbaseMaturity = err);
        }

        #[tokio::test]
        async fn it_returns_error_for_invalid_coinbase_reward() {
            let height = 1;
            let key_manager = KeyManager::new_random().unwrap();
            let test_params = TestParams::new(&key_manager);
            let rules = test_helpers::create_consensus_manager();
            let mut coinbase = test_helpers::create_coinbase_wallet_output(
                &test_params,
                height,
                None,
                RangeProofType::BulletProofPlus,
                &key_manager,
            );
            coinbase.set_value(123.into(), &key_manager).unwrap();
            let coinbase_output = coinbase.to_transaction_output().unwrap();
            let coinbase_kernel = test_helpers::create_coinbase_kernel(coinbase.commitment_mask_key_id(), &key_manager);

            let body = AggregateBody::new_unsorted(vec![], vec![coinbase_output], vec![coinbase_kernel]);
            let reward = rules.calculate_coinbase_and_fees(height, body.kernels()).unwrap();
            let coinbase_lock_height = rules.consensus_constants(height).coinbase_min_maturity();

            let err = body
                .check_coinbase_output(reward, coinbase_lock_height, &CryptoFactories::default(), height, 1)
                .unwrap_err();
            unpack_enum!(TransactionError::InvalidCoinbase = err);
        }
    }
}
