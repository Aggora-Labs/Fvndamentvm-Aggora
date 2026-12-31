// Copyright 2026. The AggoraCoin Project
//
// Story 2.6h (D-103): **the Monero half of an AGC block's proof of work**, shared by the `agc_miner` binary and its test. Given a
// Monero block template and the AGC template's merge-mining hash, insert the hash as the merge-mining tag (one aux chain: the aux
// root is the hash itself) and build the `MoneroPowData` the AGC node verifies. It names no AGC block type.
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_core::{
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{
        self,
        CoinbasePrefix,
        CoinbasePrefixMode,
        FixedByteArray,
        MoneroBlock,
        MoneroPowData,
        deserialize_monero_block_from_hex,
    },
};
use tari_utilities::hex::Hex;

/// A canned Monero template (the same bytes the node's test helper uses), for an offline run with no `monerod`.
pub const CANNED_TEMPLATE: &str = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000";
pub const CANNED_SEED: &str = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e50000000000000001";

/// How many heights in a row share one seed of the built-in template: the life of a Monero seed (2,048 Monero blocks of
/// 120 s) counted in AGC blocks of 60 s. So a node meets a new key no more often than with real Monero, and a seed is never
/// half as old as the 8,256 blocks TestNet allows.
pub const BUILT_IN_SEED_BLOCKS: u64 = 4_096;
const BUILT_IN_SEED_LABEL: &[u8] = b"AggoraCoin agc_miner built-in template RandomX seed";

/// The built-in template's seed for the block at `height`. Every miner must get the same one, because each new key costs
/// every node a RandomX cache: so it is made from the network and the height alone. It is a stand-in and proves nothing
/// about Monero.
pub fn built_in_seed(network: Network, height: u64) -> [u8; 32] {
    Sha256::new()
        .chain_update(BUILT_IN_SEED_LABEL)
        .chain_update([network.as_byte()])
        .chain_update((height / BUILT_IN_SEED_BLOCKS).to_le_bytes())
        .finalize()
        .into()
}

/// A Monero block template and the RandomX seed (hex) it was made under.
pub struct MoneroTemplate {
    pub block: MoneroBlock,
    pub seed_hex: String,
}

impl MoneroTemplate {
    /// Gives the canned template the RandomX seed of the AGC block at `height`. TestNet refuses a seed first seen too many
    /// blocks ago, so the one seed the template was made under cannot serve its chain for ever. LocalNet has no such limit
    /// and its test tools expect one key; MainNet is left as it was.
    pub fn use_built_in_seed(&mut self, network: Network, height: u64) {
        match network {
            Network::TestNet => self.seed_hex = hex::encode(built_in_seed(network, height)),
            Network::MainNet | Network::LocalNet => {},
        }
    }

    /// The canned template: no `monerod` needed.
    pub fn canned() -> Result<Self, String> {
        let block = deserialize_monero_block_from_hex(CANNED_TEMPLATE).map_err(|e| e.to_string())?;
        Ok(Self { block, seed_hex: CANNED_SEED.to_string() })
    }
}

/// The proof of work for a template whose merge-mining hash is `mm_hash`, at `height`, with the template's own Monero nonce: no
/// hashing (`miner_solve` is the path that solves).
pub fn build_pow(
    rules: &BaseNodeConsensusManager,
    height: u64,
    mm_hash: [u8; 32],
    template: MoneroTemplate,
) -> Result<(Vec<u8>, MoneroBlock), String> {
    let (data, mblock) = build_pow_data(rules, height, mm_hash, template)?;
    Ok((encode_pow_data(&data)?, mblock))
}

/// The bytes of a block header's `pow_data`.
pub fn encode_pow_data(data: &MoneroPowData) -> Result<Vec<u8>, String> {
    borsh::to_vec(data).map_err(|e| e.to_string())
}

/// As [`build_pow`], before it is encoded: what the solver varies the Monero nonce of.
pub fn build_pow_data(
    rules: &BaseNodeConsensusManager,
    height: u64,
    mm_hash: [u8; 32],
    mut template: MoneroTemplate,
) -> Result<(MoneroPowData, MoneroBlock), String> {
    use monero::consensus::Encodable;
    let hash = monero::Hash::from_slice(&mm_hash);
    monero_rx::insert_aux_chain_mr_and_info_into_block(&mut template.block, hash, 1, 0).map_err(|e| e.to_string())?;
    let mblock = template.block;
    let hashes = monero_rx::create_ordered_transaction_hashes_from_block(&mblock);
    let merkle_root = monero_rx::tree_hash(&hashes).map_err(|e| e.to_string())?;
    let coinbase_merkle_proof = monero_rx::create_merkle_proof(&hashes, &hashes[0]).ok_or("no coinbase merkle proof")?;
    let aux_hashes = vec![hash];
    let aux_chain_merkle_proof = monero_rx::create_merkle_proof(&aux_hashes, &aux_hashes[0]).ok_or("no aux merkle proof")?;
    let coinbase = mblock.miner_tx.clone();
    let mut prefix = Vec::new();
    coinbase.prefix.version.consensus_encode(&mut prefix).map_err(|e| e.to_string())?;
    coinbase.prefix.unlock_time.consensus_encode(&mut prefix).map_err(|e| e.to_string())?;
    coinbase.prefix.inputs.consensus_encode(&mut prefix).map_err(|e| e.to_string())?;
    coinbase.prefix.outputs.consensus_encode(&mut prefix).map_err(|e| e.to_string())?;
    // Which coinbase wire format is legal is a function of the height (GHSA-3qmx-q9pv-f3m4): ask the question the node asks.
    let coinbase_prefix = match CoinbasePrefixMode::for_height(rules, height) {
        // No AGC network uses the legacy format (every entry sets `derive_monero_coinbase_hasher`).
        CoinbasePrefixMode::Derived => CoinbasePrefix::Prefix(prefix.try_into().map_err(|_| "coinbase prefix too long")?),
    };
    let data = MoneroPowData {
        header: mblock.header.clone(),
        randomx_key: FixedByteArray::from_hex(&template.seed_hex).map_err(|e| format!("seed: {e}"))?,
        transaction_count: u16::try_from(hashes.len()).map_err(|_| "too many transactions")?,
        merkle_root,
        coinbase_merkle_proof,
        coinbase_tx_extra: coinbase.prefix.extra,
        coinbase_prefix,
        aux_chain_merkle_proof,
    };
    Ok((data, mblock))
}


#[cfg(test)]
mod tests {
    use std::{collections::HashMap, sync::Arc};

    use tari_core::{
        chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
        validation::header::check_seed_age,
    };
    use tari_node_components::blocks::BlockHeader;
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::{
        consensus::{ConsensusConstantsBuilder, consensus_constants::PowAlgorithmConstants},
        tari_proof_of_work::{Difficulty, PowAlgorithm},
    };

    use super::*;
    use crate::grpc::agc_blocks::{ProtoCoinbase, submit, template};

    const NET: Network = Network::LocalNet;

    /// The miner's whole path against a real engine, with the canned Monero template: template -> merge-mining hash -> `build_pow` ->
    /// `with_pow_data` -> submit, twice. The block is accepted and the tip is the answer's hash, so the proof this module builds is
    /// one the node's own verifier accepts, for a freshly derived hash each time.
    #[tokio::test]
    async fn the_miners_proof_of_work_is_accepted_by_the_node() {
        let rules = BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .build()
            .unwrap();
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(NET, rules.clone(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        ChainModelDriver::apply_genesis(&host).unwrap();
        let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
        let mut seen = Vec::new();
        for n in 1..=2u8 {
            let mut pk = vec![0u8; 32];
            pk[31] = n;
            let t = template(Some(driver.clone()), ProtoCoinbase { pk, tag_field: vec![n; 32] }).await.expect("template");
            let block = t.block.expect("block");
            let height = block.header.as_ref().unwrap().height;
            let mm = crate::merge_mining_hash_of(&block, NET).expect("merge-mining hash");
            let (pow, _monero) = build_pow(&rules, height, mm, MoneroTemplate::canned().unwrap()).expect("pow");
            let mined = crate::with_pow_data(block, pow).expect("with pow");
            let ok = submit(Some(driver.clone()), mined).await.expect("the node accepts the miner's block");
            assert_eq!(ok.height, u64::from(n));
            assert_eq!(driver.tip().unwrap().unwrap().hash.to_vec(), ok.block_hash);
            seen.push(ok.block_hash);
        }
        assert_ne!(seen[0], seen[1]);
    }

    /// The seed the miner puts in the block at `height` when it has no `monerod`.
    fn seed_at(network: Network, height: u64) -> String {
        let mut t = MoneroTemplate::canned().unwrap();
        t.use_built_in_seed(network, height);
        t.seed_hex
    }

    /// The first height at which the node's own seed-age rule, on TestNet's constants, refuses a chain whose block at each
    /// height carries `seed(height)`.
    fn first_refused(seed: impl Fn(u64) -> String) -> Option<u64> {
        let rules = BaseNodeConsensusManager::builder(Network::TestNet).build().unwrap();
        let mut first_seen = HashMap::new();
        (1..=20_000u64).find(|&height| {
            let seed = seed(height);
            let mut header = BlockHeader::new(0);
            header.height = height;
            // 0 is the rule's word for a seed the chain has never seen.
            let seen = first_seen.get(&seed).copied().unwrap_or(0);
            first_seen.entry(seed).or_insert(height);
            check_seed_age(&header, seen, rules.consensus_constants(height)).is_err()
        })
    }

    #[test]
    fn the_built_in_seed_is_shared_within_a_bucket_of_heights_and_new_in_the_next() {
        let net = Network::TestNet;
        assert_eq!(built_in_seed(net, 0), built_in_seed(net, 4_095));
        assert_eq!(built_in_seed(net, 4_096), built_in_seed(net, 8_191));
        assert_ne!(built_in_seed(net, 4_095), built_in_seed(net, 4_096));
        assert_ne!(built_in_seed(net, 4_096), built_in_seed(net, 8_192));
        assert_ne!(built_in_seed(net, 1), built_in_seed(Network::LocalNet, 1));
        assert_ne!(built_in_seed(net, 1), built_in_seed(Network::MainNet, 1));
        // Miners of different releases must agree: SHA-256 of the label, TestNet's byte and bucket 0, computed outside.
        assert_eq!(hex::encode(built_in_seed(net, 1)), "091d293dde7e12b88dd7b58f41d373ef0e81e8763e581f2f90f6c9d73a24b179");
        // Only TestNet's canned template changes.
        assert_eq!(seed_at(net, 1), hex::encode(built_in_seed(net, 1)));
        assert_eq!(seed_at(Network::LocalNet, 100_000), CANNED_SEED);
        assert_eq!(seed_at(Network::MainNet, 100_000), CANNED_SEED);
    }

    #[test]
    fn testnet_never_refuses_the_built_in_templates_seed_for_its_age() {
        // The control: one seed for ever is refused as soon as it is older than the 8,256 blocks allowed.
        assert_eq!(first_refused(|_| CANNED_SEED.to_string()), Some(1 + 8_256 + 1));
        assert_eq!(first_refused(|h| seed_at(Network::TestNet, h)), None);
        // Blocks whose seed was taken from a height a little behind or ahead of theirs are not refused either.
        assert_eq!(first_refused(|h| seed_at(Network::TestNet, if h % 2 == 0 { h + 64 } else { h.saturating_sub(64) })), None);
    }

    /// The whole path on TestNet: the node's own template, a derived seed, and the node's own proof-of-work check. The
    /// target is 1, so the proof needs no search.
    #[tokio::test]
    async fn a_block_with_a_derived_seed_passes_the_nodes_own_check() {
        let net = Network::TestNet;
        let constants = ConsensusConstantsBuilder::new(net)
            .clear_proof_of_work()
            .add_proof_of_work(PowAlgorithm::RandomXM, PowAlgorithmConstants {
                min_difficulty: Difficulty::min(),
                max_difficulty: Difficulty::min(),
                target_time: 60,
            })
            .build();
        let rules = BaseNodeConsensusManager::builder(net).add_consensus_constants(constants).build().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let host = ChainModelHost::start(net, rules.clone(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default()).unwrap();
        ChainModelDriver::apply_genesis(&host).unwrap();
        let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
        let mut pk = vec![0u8; 32];
        pk[31] = 1;
        let t = template(Some(driver.clone()), ProtoCoinbase { pk, tag_field: vec![1; 32] }).await.expect("template");
        let block = t.block.expect("block");
        let height = block.header.as_ref().unwrap().height;
        let mm = crate::merge_mining_hash_of(&block, net).expect("merge-mining hash");
        let mut monero = MoneroTemplate::canned().unwrap();
        monero.use_built_in_seed(net, height);
        assert_ne!(monero.seed_hex, CANNED_SEED, "a seed of this block's own");
        let (pow, _monero) = build_pow(&rules, height, mm, monero).expect("pow");
        let mined = crate::with_pow_data(block, pow).expect("with pow");
        let ok = submit(Some(driver.clone()), mined).await.expect("the node accepts the block");
        assert_eq!(driver.tip().unwrap().unwrap().hash.to_vec(), ok.block_hash);
    }
}
