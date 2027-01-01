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
/// 120 s) counted in AGC blocks of 60 s. So a node meets a new key no more often than with real Monero.
pub const BUILT_IN_SEED_BLOCKS: u64 = 4_096;
/// How far before the first of those heights the block lies whose hash goes into the seed. It is more than the deepest
/// rewind a node makes (`MAX_REWIND_DEPTH`, 1,440 blocks), so two miners name the same key also after a reorganisation. A
/// seed cannot be used before the block after that one, so it is at most 6,142 blocks old when it is last used.
pub const BUILT_IN_SEED_LEAD: u64 = 2_048;
const BUILT_IN_SEED_LABEL: &[u8] = b"AggoraCoin agc_miner built-in template RandomX seed";

/// The height of the block whose hash goes into the built-in template's seed for the block at `height`. `None` where no
/// block does: in the first 4,096 heights, which have no such block before them, and on LocalNet, whose template is left
/// as it is.
pub fn built_in_seed_block(network: Network, height: u64) -> Option<u64> {
    match network {
        Network::MainNet | Network::TestNet => (height / BUILT_IN_SEED_BLOCKS * BUILT_IN_SEED_BLOCKS).checked_sub(BUILT_IN_SEED_LEAD),
        Network::LocalNet => None,
    }
}

/// The built-in template's seed for the block at `height`; `block_hash` is that of the block [`built_in_seed_block`] names.
/// Every miner must get the same one, because each new key costs every node a RandomX cache: so it is made from the
/// network, the height and the chain alone. The chain's part keeps it from being known long before. It is a stand-in and
/// proves nothing about Monero.
pub fn built_in_seed(network: Network, height: u64, block_hash: Option<[u8; 32]>) -> [u8; 32] {
    let mut hasher = Sha256::new()
        .chain_update(BUILT_IN_SEED_LABEL)
        .chain_update([network.as_byte()])
        .chain_update((height / BUILT_IN_SEED_BLOCKS).to_le_bytes());
    if let Some(block_hash) = block_hash {
        hasher.update(block_hash);
    }
    hasher.finalize().into()
}

/// A Monero block template and the RandomX seed (hex) it was made under.
pub struct MoneroTemplate {
    pub block: MoneroBlock,
    pub seed_hex: String,
}

impl MoneroTemplate {
    /// Gives the canned template the RandomX seed of the AGC block at `height`. No rule of the chain asks for a new seed
    /// (AIP-0002), so the miner itself must not keep one for ever: RandomX's authors advise a key that changes, because one
    /// fixed key is what special hardware could be built for. LocalNet keeps the template's own seed: its test tools expect
    /// one key.
    pub fn use_built_in_seed(&mut self, network: Network, height: u64, block_hash: Option<[u8; 32]>) {
        match network {
            Network::MainNet | Network::TestNet => self.seed_hex = hex::encode(built_in_seed(network, height, block_hash)),
            Network::LocalNet => {},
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
        chain_storage::{agc_selector::ChainModelHost, agc_state::MAX_REWIND_DEPTH, chain_model_driver::ChainModelDriver},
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

    /// A stand-in for a chain: the hash of its block at `height`.
    fn block_hash(height: u64) -> [u8; 32] {
        Sha256::digest(height.to_le_bytes()).into()
    }

    /// The seed the miner puts in the block at `height` of that chain when it has no `monerod`.
    fn seed_at(network: Network, height: u64) -> String {
        let mut t = MoneroTemplate::canned().unwrap();
        t.use_built_in_seed(network, height, built_in_seed_block(network, height).map(block_hash));
        t.seed_hex
    }

    /// The limit on a seed's age that MainNet and TestNet had before AIP-0002, in blocks. No network has one now; the tests
    /// below hold the built-in seeds to it, so a miner that kept one seed too long is still seen.
    const FORMER_LIMIT: u64 = 8_256;

    /// The first height at which the node's own seed-age check, set to [`FORMER_LIMIT`], refuses a chain whose block at each
    /// height carries `seed(height)`. `first_seen` holds the seeds the chain carries before that, each with its height.
    fn first_refused(mut first_seen: HashMap<String, u64>, seed: impl Fn(u64) -> String) -> Option<u64> {
        let constants = ConsensusConstantsBuilder::new(Network::TestNet).with_max_randomx_seed_height(FORMER_LIMIT).build();
        (1..=20_000u64).find(|&height| {
            let seed = seed(height);
            let mut header = BlockHeader::new(0);
            header.height = height;
            // 0 is the rule's word for a seed the chain has never seen.
            let seen = first_seen.get(&seed).copied().unwrap_or(0);
            first_seen.entry(seed).or_insert(height);
            check_seed_age(&header, seen, &constants).is_err()
        })
    }

    #[test]
    fn the_built_in_seed_is_shared_within_4096_heights_and_new_in_the_next() {
        // The block whose hash is used: none in the first 4,096 heights, then 2,048 below the first height of the 4,096.
        for (height, block) in [(0, None), (4_095, None), (4_096, Some(2_048)), (8_191, Some(2_048)), (8_192, Some(6_144))] {
            assert_eq!(built_in_seed_block(Network::TestNet, height), block, "height {height}");
            assert_eq!(built_in_seed_block(Network::MainNet, height), block, "height {height}");
        }
        assert_eq!(built_in_seed_block(Network::LocalNet, 8_192), None);
        assert!(BUILT_IN_SEED_LEAD > MAX_REWIND_DEPTH, "no rewind changes the block whose hash is used");

        let (a, b) = (Some([7u8; 32]), Some([8u8; 32]));
        // Miners of different releases must agree: SHA-256 of the label, the network's byte, the count of 4,096 heights and
        // the block's hash, computed outside.
        for (net, first, second) in [
            (
                Network::TestNet,
                "091d293dde7e12b88dd7b58f41d373ef0e81e8763e581f2f90f6c9d73a24b179",
                "f9c118b6d6b844696fd8b63f2ce00528eb1f5325bf24115481d30b513ee93fa4",
            ),
            (
                Network::MainNet,
                "013b99dd5ecc001847ab760b82ef56bc80a946f113fa3ac93d5b21f463f82dbe",
                "58fab0999477760a3f80910252f24f45b769cfacbeb7bc9ece34b6f3f01519af",
            ),
        ] {
            assert_eq!(built_in_seed(net, 0, None), built_in_seed(net, 4_095, None));
            assert_eq!(built_in_seed(net, 4_096, a), built_in_seed(net, 8_191, a));
            assert_ne!(built_in_seed(net, 4_096, a), built_in_seed(net, 8_192, a), "another 4,096 heights");
            assert_ne!(built_in_seed(net, 4_096, a), built_in_seed(net, 4_096, b), "another block");
            assert_ne!(built_in_seed(net, 1, None), built_in_seed(Network::LocalNet, 1, None), "another network");
            assert_eq!(hex::encode(built_in_seed(net, 1, None)), first);
            assert_eq!(hex::encode(built_in_seed(net, 4_096, a)), second);
            // The canned template takes it, and never keeps its own seed.
            assert_eq!(seed_at(net, 1), hex::encode(built_in_seed(net, 1, None)));
            assert_ne!(seed_at(net, 100_000), seed_at(net, 100_000 + BUILT_IN_SEED_BLOCKS));
            assert_ne!(seed_at(net, 100_000), CANNED_SEED);
        }
        assert_eq!(seed_at(Network::LocalNet, 100_000), CANNED_SEED);
    }

    #[test]
    fn the_built_in_templates_seed_never_passes_the_former_age_limit() {
        let none = HashMap::new;
        // The control: one seed for ever is seen as soon as it is older than the 8,256 blocks.
        assert_eq!(first_refused(none(), |_| CANNED_SEED.to_string()), Some(1 + FORMER_LIMIT + 1));
        assert_eq!(first_refused(none(), |h| seed_at(Network::TestNet, h)), None);
        assert_eq!(first_refused(none(), |h| seed_at(Network::MainNet, h)), None);
    }

    #[test]
    fn a_seed_on_the_chain_as_early_as_it_can_be_named_is_still_never_too_old() {
        let net = Network::TestNet;
        // A seed made from the height alone can be named from the first block on, and then it is refused.
        let from_height = |h| hex::encode(built_in_seed(net, h, None));
        let named_at_the_start = (0..5u64).map(|n| (from_height(n * BUILT_IN_SEED_BLOCKS), 1)).collect();
        assert_eq!(first_refused(named_at_the_start, from_height), Some(1 + FORMER_LIMIT + 1));
        // The miner's seed can first be named by the block after the one whose hash is in it. Every coming one is on the
        // chain from that block, and none of the miner's blocks is refused.
        let as_early_as_possible = (0..5u64)
            .map(|n| {
                let first = n * BUILT_IN_SEED_BLOCKS;
                (seed_at(net, first), built_in_seed_block(net, first).map_or(1, |block| block + 1))
            })
            .collect();
        assert_eq!(first_refused(as_early_as_possible, |h| seed_at(net, h)), None);
        // The oldest such a seed gets.
        let first = 4 * BUILT_IN_SEED_BLOCKS;
        assert_eq!(first + BUILT_IN_SEED_BLOCKS - 1 - (built_in_seed_block(net, first).unwrap() + 1), 6_142);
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
        monero.use_built_in_seed(net, height, None);
        assert_ne!(monero.seed_hex, CANNED_SEED, "a seed of this block's own");
        let (pow, _monero) = build_pow(&rules, height, mm, monero).expect("pow");
        let mined = crate::with_pow_data(block, pow).expect("with pow");
        let ok = submit(Some(driver.clone()), mined).await.expect("the node accepts the block");
        assert_eq!(driver.tip().unwrap().unwrap().hash.to_vec(), ok.block_hash);
    }
}
