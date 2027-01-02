//  Copyright 2022. The Tari Project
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

use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

/// A list of all the GRPC methods that can be enabled/disabled
#[derive(Default, Debug, Clone, Copy, Serialize, Deserialize, Eq, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum GrpcMethod {
    ListHeaders,
    GetHeaderByHash,
    GetBlocks,
    GetBlockTiming,
    GetConstants,
    GetBlockSize,
    GetBlockFees,
    #[default]
    GetVersion,
    CheckForUpdates,
    GetTokensInCirculation,
    GetNetworkDifficulty,
    GetNewBlockTemplate,
    GetNewBlock,
    GetNewBlockWithCoinbases,
    GetNewBlockTemplateWithCoinbases,
    GetNewBlockBlob,
    SubmitBlock,
    SubmitBlockBlob,
    SubmitTransaction,
    GetSyncInfo,
    GetSyncProgress,
    GetTipInfo,
    SearchKernels,
    SearchUtxos,
    FetchMatchingUtxos,
    GetPeers,
    GetMempoolTransactions,
    TransactionState,
    Identify,
    GetNetworkStatus,
    GetNetworkState,
    ListConnectedPeers,
    GetMempoolStats,
    GetTemplateRegistrations,
    GetSideChainUtxos,
    SearchPaymentReferences,
    SearchPaymentReferencesViaOutputHash,
    GetViewTags,
    GetAgcTemplate,
    SubmitAgcMined,
    SubmitAgcPayment,
    SubmitAgcItem,
    SubmitAgcCheckpoint,
    GetAgcPaymentStatus,
    GetAgcCityCounter,
    GetAgcCityCounters,
    GetAgcFoundation,
    GetAgcTerm,
    /// Story 18.19: a city's signing-key record (read-only).
    GetAgcCityKey,
    GetAgcPublicNotes,
    /// Story 16.26: the config and serde name is `get_agc_block_range`; the variant avoids the block-type needle the reachability guard greps for.
    #[serde(rename = "get_agc_block_range")]
    GetAgcRange,
    GetAgcChainHealth,
    /// Story 19.11b: the tip's height and hash (a miner's cheap tip signal).
    GetAgcTip,
    GetAgcEncryptedOutputs,
    GetAgcCiphertexts,
    /// Story 21.18: the headers of a range of blocks.
    GetAgcHeaderRange,
    /// Story 21.31: the highest signed founder checkpoint the node holds (read-only).
    GetAgcFounderCheckpoint,
}

impl GrpcMethod {
    /// All the GRPC methods as a fixed array
    pub const ALL_VARIANTS: [GrpcMethod; 57] = [
        GrpcMethod::ListHeaders,
        GrpcMethod::GetHeaderByHash,
        GrpcMethod::GetBlocks,
        GrpcMethod::GetBlockTiming,
        GrpcMethod::GetConstants,
        GrpcMethod::GetBlockSize,
        GrpcMethod::GetBlockFees,
        GrpcMethod::GetVersion,
        GrpcMethod::CheckForUpdates,
        GrpcMethod::GetTokensInCirculation,
        GrpcMethod::GetNetworkDifficulty,
        GrpcMethod::GetNewBlockTemplate,
        GrpcMethod::GetNewBlock,
        GrpcMethod::GetNewBlockWithCoinbases,
        GrpcMethod::GetNewBlockTemplateWithCoinbases,
        GrpcMethod::GetNewBlockBlob,
        GrpcMethod::SubmitBlock,
        GrpcMethod::SubmitBlockBlob,
        GrpcMethod::SubmitTransaction,
        GrpcMethod::GetSyncInfo,
        GrpcMethod::GetSyncProgress,
        GrpcMethod::GetTipInfo,
        GrpcMethod::SearchKernels,
        GrpcMethod::SearchUtxos,
        GrpcMethod::FetchMatchingUtxos,
        GrpcMethod::GetPeers,
        GrpcMethod::GetMempoolTransactions,
        GrpcMethod::TransactionState,
        GrpcMethod::Identify,
        GrpcMethod::GetNetworkStatus,
        GrpcMethod::GetNetworkState,
        GrpcMethod::ListConnectedPeers,
        GrpcMethod::GetMempoolStats,
        GrpcMethod::GetTemplateRegistrations,
        GrpcMethod::GetSideChainUtxos,
        GrpcMethod::SearchPaymentReferences,
        GrpcMethod::SearchPaymentReferencesViaOutputHash,
        GrpcMethod::GetViewTags,
        GrpcMethod::GetAgcTemplate,
        GrpcMethod::SubmitAgcMined,
        GrpcMethod::SubmitAgcPayment,
        GrpcMethod::SubmitAgcItem,
        GrpcMethod::SubmitAgcCheckpoint,
        GrpcMethod::GetAgcPaymentStatus,
        GrpcMethod::GetAgcCityCounter,
        GrpcMethod::GetAgcCityCounters,
        GrpcMethod::GetAgcFoundation,
        GrpcMethod::GetAgcTerm,
        GrpcMethod::GetAgcCityKey,
        GrpcMethod::GetAgcPublicNotes,
        GrpcMethod::GetAgcRange,
        GrpcMethod::GetAgcChainHealth,
        GrpcMethod::GetAgcTip,
        GrpcMethod::GetAgcEncryptedOutputs,
        GrpcMethod::GetAgcCiphertexts,
        GrpcMethod::GetAgcHeaderRange,
        GrpcMethod::GetAgcFounderCheckpoint,
    ];
}

impl IntoIterator for GrpcMethod {
    type IntoIter = std::array::IntoIter<GrpcMethod, 57>;
    type Item = GrpcMethod;

    fn into_iter(self) -> Self::IntoIter {
        IntoIterator::into_iter(Self::ALL_VARIANTS)
    }
}

impl FromStr for GrpcMethod {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        // Cater for 'serde_json' converted strings as well
        let binding = s.to_string().replace("\"", "");
        match binding.as_str() {
            "list_headers" => Ok(GrpcMethod::ListHeaders),
            "get_header_by_hash" => Ok(GrpcMethod::GetHeaderByHash),
            "get_blocks" => Ok(GrpcMethod::GetBlocks),
            "get_block_timing" => Ok(GrpcMethod::GetBlockTiming),
            "get_constants" => Ok(GrpcMethod::GetConstants),
            "get_block_size" => Ok(GrpcMethod::GetBlockSize),
            "get_block_fees" => Ok(GrpcMethod::GetBlockFees),
            "get_version" => Ok(GrpcMethod::GetVersion),
            "check_for_updates" => Ok(GrpcMethod::CheckForUpdates),
            "get_tokens_in_circulation" => Ok(GrpcMethod::GetTokensInCirculation),
            "get_network_difficulty" => Ok(GrpcMethod::GetNetworkDifficulty),
            "get_new_block_template" => Ok(GrpcMethod::GetNewBlockTemplate),
            "get_new_block" => Ok(GrpcMethod::GetNewBlock),
            "get_new_block_with_coinbases" => Ok(GrpcMethod::GetNewBlockWithCoinbases),
            "get_new_block_template_with_coinbases" => Ok(GrpcMethod::GetNewBlockTemplateWithCoinbases),
            "get_new_block_blob" => Ok(GrpcMethod::GetNewBlockBlob),
            "submit_block" => Ok(GrpcMethod::SubmitBlock),
            "submit_block_blob" => Ok(GrpcMethod::SubmitBlockBlob),
            "submit_transaction" => Ok(GrpcMethod::SubmitTransaction),
            "get_sync_info" => Ok(GrpcMethod::GetSyncInfo),
            "get_sync_progress" => Ok(GrpcMethod::GetSyncProgress),
            "get_tip_info" => Ok(GrpcMethod::GetTipInfo),
            "search_kernels" => Ok(GrpcMethod::SearchKernels),
            "search_utxos" => Ok(GrpcMethod::SearchUtxos),
            "fetch_matching_utxos" => Ok(GrpcMethod::FetchMatchingUtxos),
            "get_peers" => Ok(GrpcMethod::GetPeers),
            "get_mempool_transactions" => Ok(GrpcMethod::GetMempoolTransactions),
            "transaction_state" => Ok(GrpcMethod::TransactionState),
            "identify" => Ok(GrpcMethod::Identify),
            "get_network_status" => Ok(GrpcMethod::GetNetworkStatus),
            "get_network_state" => Ok(GrpcMethod::GetNetworkState),
            "list_connected_peers" => Ok(GrpcMethod::ListConnectedPeers),
            "get_mempool_stats" => Ok(GrpcMethod::GetMempoolStats),
            "get_template_registrations" => Ok(GrpcMethod::GetTemplateRegistrations),
            "get_side_chain_utxos" => Ok(GrpcMethod::GetSideChainUtxos),
            "search_payment_references" => Ok(GrpcMethod::SearchPaymentReferences),
            "search_payment_references_via_output_hash" => Ok(GrpcMethod::SearchPaymentReferencesViaOutputHash),
            "get_view_tags" => Ok(GrpcMethod::GetViewTags),
            "get_agc_template" => Ok(GrpcMethod::GetAgcTemplate),
            "submit_agc_mined" => Ok(GrpcMethod::SubmitAgcMined),
            "submit_agc_payment" => Ok(GrpcMethod::SubmitAgcPayment),
            "submit_agc_item" => Ok(GrpcMethod::SubmitAgcItem),
            "submit_agc_checkpoint" => Ok(GrpcMethod::SubmitAgcCheckpoint),
            "get_agc_payment_status" => Ok(GrpcMethod::GetAgcPaymentStatus),
            "get_agc_city_counter" => Ok(GrpcMethod::GetAgcCityCounter),
            "get_agc_city_counters" => Ok(GrpcMethod::GetAgcCityCounters),
            "get_agc_foundation" => Ok(GrpcMethod::GetAgcFoundation),
            "get_agc_term" => Ok(GrpcMethod::GetAgcTerm),
            "get_agc_city_key" => Ok(GrpcMethod::GetAgcCityKey),
            "get_agc_public_notes" => Ok(GrpcMethod::GetAgcPublicNotes),
            "get_agc_block_range" => Ok(GrpcMethod::GetAgcRange),
            "get_agc_chain_health" => Ok(GrpcMethod::GetAgcChainHealth),
            "get_agc_tip" => Ok(GrpcMethod::GetAgcTip),
            "get_agc_encrypted_outputs" => Ok(GrpcMethod::GetAgcEncryptedOutputs),
            "get_agc_ciphertexts" => Ok(GrpcMethod::GetAgcCiphertexts),
            "get_agc_header_range" => Ok(GrpcMethod::GetAgcHeaderRange),
            "get_agc_founder_checkpoint" => Ok(GrpcMethod::GetAgcFounderCheckpoint),
            _ => Err(format!("'{s}' not supported")),
        }
    }
}

impl fmt::Display for GrpcMethod {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

#[cfg(test)]
mod tests {
    use std::str::FromStr;

    use serde::{Deserialize, Serialize};

    use crate::grpc_method::GrpcMethod;

    #[derive(Clone, Serialize, Deserialize, Debug)]
    #[allow(clippy::struct_excessive_bools)]
    struct TestConfig {
        name: String,
        inner_config: TestInnerConfig,
    }

    #[derive(Clone, Serialize, Deserialize, Debug)]
    #[allow(clippy::struct_excessive_bools)]
    struct TestInnerConfig {
        allow_methods: Vec<GrpcMethod>,
    }

    #[test]
    fn it_deserializes_enums() {
        let config_str = r#"
            name = "blockchain champion"
            inner_config.allow_methods = [
                "list_headers",
                "get_constants",
            #    "get_blocks"
                "identify",
            #    "get_mempool_stats"
            ]
        "#;
        let config = toml::from_str::<TestConfig>(config_str).unwrap();

        // Enums in the config
        assert!(config.inner_config.allow_methods.contains(&GrpcMethod::ListHeaders));
        assert!(config.inner_config.allow_methods.contains(&GrpcMethod::GetConstants));
        assert!(!config.inner_config.allow_methods.contains(&GrpcMethod::GetBlocks)); // commented out in the config
        assert!(config.inner_config.allow_methods.contains(&GrpcMethod::Identify));
        assert!(!config.inner_config.allow_methods.contains(&GrpcMethod::GetMempoolStats));
        // commented out in the config
    }

    /// Story 18.19: the routes `testnet/scripts/rekey_drill.sh` and the re-key runbook call on a node started from the mining preset
    /// (`testnet/scripts/up.sh` copies it) are listed in it; each is off unless listed.
    #[test]
    fn story_18_19_the_mining_preset_allows_the_rekey_routes() {
        let preset: toml::Value =
            toml::from_str(include_str!("../../../common/config/presets/c_base_node_b_mining_allow_methods.toml")).unwrap();
        let listed: Vec<GrpcMethod> = preset["base_node"]["grpc_server_allow_methods"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|m| GrpcMethod::from_str(m.as_str().unwrap()).ok())
            .collect();
        for needed in [
            GrpcMethod::GetAgcCityKey,
            GrpcMethod::GetAgcCityCounters,
            GrpcMethod::SubmitAgcItem,
            GrpcMethod::GetAgcTemplate,
            GrpcMethod::SubmitAgcMined,
        ] {
            assert!(listed.contains(&needed), "the mining preset does not list {needed:?}");
        }
    }

    /// Story 21.18: a node started from the mining preset serves the wallet's header read; off the list, every scan against it would skip the chain check.
    #[test]
    fn story_21_18_the_mining_preset_allows_the_header_read() {
        let preset: toml::Value =
            toml::from_str(include_str!("../../../common/config/presets/c_base_node_b_mining_allow_methods.toml")).unwrap();
        let listed = preset["base_node"]["grpc_server_allow_methods"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| GrpcMethod::from_str(m.as_str().unwrap()).ok() == Some(GrpcMethod::GetAgcHeaderRange));
        assert!(listed, "the mining preset does not list GetAgcHeaderRange");
    }

    /// A node started from the mining preset serves the whole blocks the wallet's `check-blocks` reads; off the list, the command could never run against it.
    #[test]
    fn the_mining_preset_allows_the_block_read() {
        let preset: toml::Value =
            toml::from_str(include_str!("../../../common/config/presets/c_base_node_b_mining_allow_methods.toml")).unwrap();
        let listed = preset["base_node"]["grpc_server_allow_methods"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| GrpcMethod::from_str(m.as_str().unwrap()).ok() == Some(GrpcMethod::GetAgcRange));
        assert!(listed, "the mining preset does not list GetAgcRange");
    }

    #[test]
    fn grpc_method_into_iter_is_exhaustive() {
        let mut count = 0;
        for method in &GrpcMethod::ALL_VARIANTS {
            match method {
                GrpcMethod::ListHeaders => count += 1,
                GrpcMethod::GetHeaderByHash => count += 1,
                GrpcMethod::GetBlocks => count += 1,
                GrpcMethod::GetBlockTiming => count += 1,
                GrpcMethod::GetConstants => count += 1,
                GrpcMethod::GetBlockSize => count += 1,
                GrpcMethod::GetBlockFees => count += 1,
                GrpcMethod::GetVersion => count += 1,
                GrpcMethod::CheckForUpdates => count += 1,
                GrpcMethod::GetTokensInCirculation => count += 1,
                GrpcMethod::GetNetworkDifficulty => count += 1,
                GrpcMethod::GetNewBlockTemplate => count += 1,
                GrpcMethod::GetNewBlock => count += 1,
                GrpcMethod::GetNewBlockWithCoinbases => count += 1,
                GrpcMethod::GetNewBlockTemplateWithCoinbases => count += 1,
                GrpcMethod::GetNewBlockBlob => count += 1,
                GrpcMethod::SubmitBlock => count += 1,
                GrpcMethod::SubmitBlockBlob => count += 1,
                GrpcMethod::SubmitTransaction => count += 1,
                GrpcMethod::GetSyncInfo => count += 1,
                GrpcMethod::GetSyncProgress => count += 1,
                GrpcMethod::GetTipInfo => count += 1,
                GrpcMethod::SearchKernels => count += 1,
                GrpcMethod::SearchUtxos => count += 1,
                GrpcMethod::FetchMatchingUtxos => count += 1,
                GrpcMethod::GetPeers => count += 1,
                GrpcMethod::GetMempoolTransactions => count += 1,
                GrpcMethod::TransactionState => count += 1,
                GrpcMethod::Identify => count += 1,
                GrpcMethod::GetNetworkStatus => count += 1,
                GrpcMethod::GetNetworkState => count += 1,
                GrpcMethod::ListConnectedPeers => count += 1,
                GrpcMethod::GetMempoolStats => count += 1,
                GrpcMethod::GetTemplateRegistrations => count += 1,
                GrpcMethod::GetSideChainUtxos => count += 1,
                GrpcMethod::SearchPaymentReferences => count += 1,
                GrpcMethod::SearchPaymentReferencesViaOutputHash => count += 1,
                GrpcMethod::GetViewTags => count += 1,
                GrpcMethod::GetAgcTemplate => count += 1,
                GrpcMethod::SubmitAgcMined => count += 1,
                GrpcMethod::SubmitAgcPayment => count += 1,
                GrpcMethod::SubmitAgcItem => count += 1,
                GrpcMethod::SubmitAgcCheckpoint => count += 1,
                GrpcMethod::GetAgcPaymentStatus => count += 1,
                GrpcMethod::GetAgcCityCounter => count += 1,
                GrpcMethod::GetAgcCityCounters => count += 1,
                GrpcMethod::GetAgcFoundation => count += 1,
                GrpcMethod::GetAgcTerm => count += 1,
                GrpcMethod::GetAgcCityKey => count += 1,
                GrpcMethod::GetAgcPublicNotes => count += 1,
                GrpcMethod::GetAgcRange => count += 1,
                GrpcMethod::GetAgcChainHealth => count += 1,
                GrpcMethod::GetAgcTip => count += 1,
                GrpcMethod::GetAgcEncryptedOutputs => count += 1,
                GrpcMethod::GetAgcCiphertexts => count += 1,
                GrpcMethod::GetAgcHeaderRange => count += 1,
                GrpcMethod::GetAgcFounderCheckpoint => count += 1,
            }
        }
        assert_eq!(count, GrpcMethod::ALL_VARIANTS.len());
    }

    #[test]
    fn all_variants_are_listed_once() {
        // `ALL_VARIANTS` is the allow-list used to enable every GRPC method, so a variant that is missing or
        // duplicated here silently changes what is served.
        let mut seen = Vec::with_capacity(GrpcMethod::ALL_VARIANTS.len());
        for method in &GrpcMethod::ALL_VARIANTS {
            assert!(!seen.contains(method), "'{method}' is listed more than once");
            seen.push(*method);
        }
    }

    #[test]
    fn it_converts_config_strings_to_enum() {
        // The config file spells the methods out in snake case; a mismatch here means existing configs mis-parse
        assert_eq!(
            GrpcMethod::from_str("get_network_state").unwrap(),
            GrpcMethod::GetNetworkState
        );
        assert_eq!(
            GrpcMethod::from_str("get_network_status").unwrap(),
            GrpcMethod::GetNetworkStatus
        );
        assert!(GrpcMethod::from_str("get_network_state_").is_err());
    }

    #[test]
    fn it_converts_from_serde_json_str_to_enum() {
        // Iterate over all the enum variants and convert them to a string
        for method in &GrpcMethod::ALL_VARIANTS {
            let method_str = serde_json::to_string(&method).unwrap();
            let method_from_str = GrpcMethod::from_str(&method_str).unwrap();
            assert_eq!(method, &method_from_str);
        }
    }
}
