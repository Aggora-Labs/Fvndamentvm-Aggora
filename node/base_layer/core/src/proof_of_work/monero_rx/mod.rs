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
mod error;
pub use error::MergeMineError;

mod helpers;
pub use helpers::{
    MONERO_MAJOR_VERSION_KNOWN_MAX,
    check_monero_major_version,
    construct_monero_data,
    create_blockhashing_blob_from_block,
    create_ordered_transaction_hashes_from_block,
    deserialize_monero_block_from_hex,
    extract_aux_merkle_root_from_block,
    insert_aux_chain_mr_and_info_into_block,
    monero_randomx_difficulty,
    note_unknown_monero_version,
    monero_randomx_difficulty_at_rules_height,
    serialize_monero_block_to_hex,
    verify_header,
    verify_header_at_rules_height,
};

// D-53 §3: the one derivation of an aux chain's leaf, shared by the verifier, the position tests and the two-chain test helper.
pub(crate) use helpers::aux_hash_position;
// Story 19.9 (DW-2292): the chain state's tests count the unknown-version warnings it now takes after the work check.
#[cfg(test)]
pub(crate) use helpers::{reset_unknown_monero_versions_for_test, unknown_monero_versions_for_test};

mod fixed_array;
pub use fixed_array::FixedByteArray;

mod pow_data;
pub use pow_data::{CoinbasePrefix, CoinbasePrefixMode, CoinbaseTxPrefix, MoneroPowData};

mod kats;
pub(crate) use kats::{kat_aux_params, kat_aux_slot, kat_merge_header};

mod merkle_tree;
mod merkle_tree_parameters;
/// Story 26.2: the manifest values of this module's private children.
pub(crate) fn genesis_values() -> Vec<(&'static str, String)> {
    [fixed_array::genesis_values(), merkle_tree::genesis_values(), pow_data::genesis_values()].concat()
}

#[cfg(test)]
mod story_19_6;
#[cfg(test)]
mod story_19_12;
// Story 19.9 (D-834, D-912): the verdict table of the deletion, the guards and the 32,640-pair slot check.
#[cfg(test)]
mod story_19_9;
pub use merkle_tree::{create_merkle_proof, tree_hash};
pub use merkle_tree_parameters::MerkleTreeParameters;

/// Story 19.8 (D-834): what the fuzz targets need and nothing else may reach. Behind the `fuzzing` cargo feature: off by default and named by no default or
/// release build, though an `--all-features` developer or CI run includes it. Re-exports and one call-through: it changes nothing the node accepts or refuses.
#[cfg(feature = "fuzzing")]
#[doc(hidden)]
pub mod fuzz_entry {
    use monero::blockdata::transaction::{ExtraField, RawExtraField};

    pub use super::merkle_tree::MerkleProof;

    /// `helpers::try_parse_extra_bounded`, the parser `verify_header` reads a stranger's coinbase extra field with.
    pub fn try_parse_extra_bounded(raw: &RawExtraField) -> Result<ExtraField, ExtraField> {
        super::helpers::try_parse_extra_bounded(raw)
    }
}
// Re-exports
pub use monero::{
    Block as MoneroBlock,
    BlockHeader as MoneroBlockHeader,
    consensus::{deserialize, serialize},
};
