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

use tari_transaction_components::{BanPeriod, BanReason, tari_proof_of_work::DifficultyError};
use tari_utilities::hex::HexError;

use crate::proof_of_work::{
    monero_rx::merkle_tree_parameters::MerkleTreeParametersError,
    randomx_factory::RandomXVMFactoryError,
};
/// Errors that can occur when merging Monero PoW data with Tari PoW data
#[derive(Debug, thiserror::Error)]
pub enum MergeMineError {
    #[error("Serialized POWData does not match provided data: {0}")]
    SerializedPowDataDoesNotMatch(String),
    #[error("Serialization error: {0}")]
    SerializeError(String),
    #[error("Error deserializing Monero data: {0}")]
    DeserializeError(String),
    #[error("Hashing of Monero data failed: {0}")]
    HashingError(String),
    #[error("RandomX VM factory error: {0}")]
    RandomXVMFactoryError(#[from] RandomXVMFactoryError),
    #[error("Validation error: {0}")]
    ValidationError(String),
    #[error("Hex conversion error: {0}")]
    HexError(String),
    #[error("Monero PoW data did not contain a valid merkle root")]
    InvalidMerkleRoot,
    #[error("Monero coinbase transaction prefix is {size} bytes, which is more than the {max} bytes allowed")]
    CoinbasePrefixTooLarge { size: usize, max: usize },
    #[error("Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: {0}")]
    NonCanonicalCoinbasePrefix(String),
    /// Story 19.9 (D-912): one output of the Monero coinbase prefix carries a target TAG this release does not decode
    /// (a Monero hard fork may add one, as `ToTaggedKey` was added in 2022). Refused by name and NEVER a ban: the
    /// peers relaying honest work on the day Monero adds an output type are not the senders of bad work. Every other
    /// malformation of the prefix stays [`MergeMineError::NonCanonicalCoinbasePrefix`], a Long ban.
    #[error("Monero coinbase output target tag is not one this release decodes: {0}")]
    UnknownOutputTargetTag(String),
    #[error("Invalid difficulty: {0}")]
    DifficultyError(#[from] DifficultyError),
    #[error("Cannot mine with 0 aux chains")]
    ZeroAuxChains,
    #[error("The scheduled proof-of-work variant {0} has no verifier in this build")]
    UnsupportedPowVariant(String),
    /// Story 19.2c (D-905 question 4): the consensus entry for the header's own AGC height names the first Monero
    /// `major_version` that names RandomX v2, and the header's `major_version` names a variant other than the one the
    /// entry schedules. Reachable only where an entry names a number (no shipped network does). Refused by name,
    /// before any seed budget is charged or any RandomX machine built, and NEVER a ban: an honest miner on the day
    /// Monero raises its version is not the sender of bad work.
    #[error(
        "Monero header major_version {major_version} is not the variant this AGC height schedules ({scheduled}; RandomX \
         v2 from major version {first_v2})"
    )]
    MoneroVersionRefused {
        major_version: u64,
        first_v2: u64,
        scheduled: &'static str,
    },
    #[error("Merkle Tree Parameters error: {0}")]
    MerkleTreeParamsError(#[from] MerkleTreeParametersError),
}

impl MergeMineError {
    pub fn get_ban_reason(&self) -> Option<BanReason> {
        match self {
            err @ MergeMineError::SerializedPowDataDoesNotMatch(_) |
            err @ MergeMineError::SerializeError(_) |
            err @ MergeMineError::DeserializeError(_) |
            err @ MergeMineError::HashingError(_) |
            err @ MergeMineError::ValidationError(_) |
            err @ MergeMineError::InvalidMerkleRoot |
            err @ MergeMineError::CoinbasePrefixTooLarge { .. } |
            err @ MergeMineError::NonCanonicalCoinbasePrefix(_) |
            err @ MergeMineError::DifficultyError(_) |
            err @ MergeMineError::HexError(_) => Some(BanReason {
                reason: err.to_string(),
                ban_duration: BanPeriod::Long,
            }),
            MergeMineError::RandomXVMFactoryError(_) |
            MergeMineError::UnsupportedPowVariant(_) |
            // Story 19.2c (D-905): a refusal for the Monero version is never a ban.
            MergeMineError::MoneroVersionRefused { .. } |
            // Story 19.9 (D-912): nor is an output target tag this release does not decode.
            MergeMineError::UnknownOutputTargetTag(_) |
            MergeMineError::ZeroAuxChains |
            MergeMineError::MerkleTreeParamsError(_) => None,
        }
    }
}

impl From<HexError> for MergeMineError {
    fn from(err: HexError) -> Self {
        MergeMineError::HexError(err.to_string())
    }
}
