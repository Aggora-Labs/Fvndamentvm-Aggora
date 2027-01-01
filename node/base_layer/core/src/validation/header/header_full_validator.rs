// Copyright 2022. The Tari Project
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

use log::warn;
use tari_common_types::types::FixedHash;
use tari_node_components::blocks::BlockHeaderValidationError;
use tari_transaction_components::{
    consensus::ConsensusConstants,
    tari_proof_of_work::{PowAlgorithm, ProofOfWork},
};
use tari_utilities::{epoch_time::EpochTime, hex::Hex};

use crate::{blocks::HeaderFields, consensus::BaseNodeConsensusManager, validation::ValidationError};
pub const LOG_TARGET: &str = "c::val::header_full_validator";

/// The header sits exactly one above its parent (`prev_height`).
pub fn check_height<H: HeaderFields + ?Sized>(header: &H, prev_height: u64) -> Result<(), ValidationError> {
    if header.height() != prev_height.saturating_add(1) {
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidHeight {
                expected: prev_height.saturating_add(1),
                actual: header.height(),
            },
        ));
    }

    Ok(())
}

/// The header names its parent's hash.
pub fn check_prev_hash<H: HeaderFields + ?Sized>(header: &H, prev_hash: FixedHash) -> Result<(), ValidationError> {
    if header.prev_hash() != prev_hash {
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidPreviousHash {
                expected: prev_hash,
                actual: header.prev_hash(),
            },
        ));
    }

    Ok(())
}

pub fn check_blockchain_version(constants: &ConsensusConstants, version: u16) -> Result<(), ValidationError> {
    if constants.valid_blockchain_version_range().contains(&version) {
        Ok(())
    } else {
        Err(ValidationError::InvalidBlockchainVersion { version })
    }
}

/// This function tests that the block timestamp is not above the FTL as of `now`: the limit itself (`now + future_time_limit`) is
/// accepted and one second past it is refused. Story 19.7: it reads no clock; the caller hands in `now` (the live caller,
/// `AgcChainState::authenticate_header_on`, hands in the system clock).
pub fn check_timestamp_ftl<H: HeaderFields + ?Sized>(
    block_header: &H,
    consensus_manager: &BaseNodeConsensusManager,
    now: EpochTime,
) -> Result<(), ValidationError> {
    if block_header.timestamp() > consensus_manager.consensus_constants(block_header.height()).ftl_at(now) {
        warn!(
            target: LOG_TARGET,
            "Invalid Future Time Limit on block:{}",
            block_header.header_hash().to_hex()
        );
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidTimestampFutureTimeLimit,
        ));
    }
    Ok(())
}

fn check_allowed_algos(pow: &ProofOfWork, allowed_algos: &[PowAlgorithm]) -> Result<(), ValidationError> {
    if !allowed_algos.contains(&pow.pow_algo) {
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidPowAlgorithm(pow.pow_algo.to_string()),
        ));
    }
    Ok(())
}

/// Check the PoW data in the BlockHeader. This only applies to blocks merged mined with Monero RandomX (Story 2.2).
pub fn check_pow_data<H: HeaderFields + ?Sized>(
    block_header: &H,
    consensus_constants: &ConsensusConstants,
) -> Result<(), ValidationError> {
    let allowed_algos = consensus_constants.current_permitted_pow_algos();
    check_allowed_algos(block_header.pow(), &allowed_algos)?;
    check_pow_data_inner(block_header.pow(), block_header.nonce())
}

/// The seed-age rule itself, on a seed already looked up: a seed first seen at `seed_height` (0: never seen) may not
/// be used more than `max_randomx_seed_height` blocks later. Every network's limit is `u64::MAX` (AIP-0002), so it refuses
/// nothing until a limit is set again. Shared with `AgcChainState`, whose seed index is its own
/// but whose rule is this one.
pub fn check_seed_age<H: HeaderFields + ?Sized>(
    header: &H,
    seed_height: u64,
    consensus_constants: &ConsensusConstants,
) -> Result<(), ValidationError> {
    if seed_height != 0 {
        // Saturating sub: subtraction can underflow in reorgs / rewind-blockchain command
        let seed_used_height = header.height().saturating_sub(seed_height);
        if seed_used_height > consensus_constants.max_randomx_seed_height() {
            warn!(
                target: LOG_TARGET,
                "Header {} at height {} uses a RandomX seed first seen at height {}, which is older than the allowed {} blocks",
                header.header_hash().to_hex(),
                header.height(),
                seed_height,
                consensus_constants.max_randomx_seed_height(),
            );
            return Err(ValidationError::BlockHeaderError(
                BlockHeaderValidationError::OldSeedHash,
            ));
        }
    }
    Ok(())
}

/// Check the merge-mined Monero RandomX `pow_data` in the BlockHeader. AGC accepts Monero-merge-mined RandomX only
/// (Story 2.2), so there is a single rule: the RandomX proof lives in `pow_data` and the header `nonce` is unused and
/// must be zero (Monero's own nonce is inside the aux chain's block header, not here). The RandomXT canonical-form and
/// Cuckaroo size checks were removed with their algorithms.
fn check_pow_data_inner(_pow: &ProofOfWork, nonce: u64) -> Result<(), ValidationError> {
    // The merge-mined RandomX proof lives in `pow_data`; the AGC header `nonce` is unused and must be zero
    // (Monero's own nonce is inside the aux chain's block header, not here).
    if nonce != 0 {
        return Err(ValidationError::BlockHeaderError(
            BlockHeaderValidationError::InvalidNonce,
        ));
    }
    Ok(())
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn test_check_pow_data_allows_randomxm() {
        // AGC accepts Monero-merge-mined RandomX only (Story 2.2). There is no other algorithm to construct, so
        // "reject each other algorithm" is covered where the raw discriminant is parsed
        // (`proof_of_work_algorithm.rs`), not here.
        let allowed_algos = vec![PowAlgorithm::RandomXM];
        let pow = ProofOfWork::new(PowAlgorithm::RandomXM);
        assert!(check_allowed_algos(&pow, &allowed_algos).is_ok());
    }

    #[test]
    fn test_check_pow_data_randomxm_nonce_must_be_zero() {
        // The merge-mined RandomX proof lives in `pow_data`; the AGC header `nonce` is unused and must be zero.
        let pow = ProofOfWork::new(PowAlgorithm::RandomXM);
        assert!(check_pow_data_inner(&pow, 0).is_ok());

        let pow = ProofOfWork::new(PowAlgorithm::RandomXM);
        assert!(check_pow_data_inner(&pow, 1).is_err());
    }
}
