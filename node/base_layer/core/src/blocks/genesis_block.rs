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
//
// Modified 2026 for AggoraCoin (AGC), forked from Tari v6.0.0 (Story 2.1). FR3: genesis allocates nothing on any
// AGC network -- no premine, no founder reward. Unlike the Tari genesis this file used to build (MainNet carried
// 253 pre-mined outputs, Esmeralda testnet 313), every AGC network's genesis block has zero inputs, outputs and
// kernels. There is no `add_pre_mine_utxos` branch left to flip: nothing here can allocate a coin.

use std::sync::Arc;

use chrono::{DateTime, FixedOffset};
use tari_common::configuration::Network;
use tari_common_types::types::{FixedHash, PrivateKey};
use tari_crypto::tari_utilities::hex::*;
use tari_node_components::blocks::{Block, BlockHeader, BlockHeaderAccumulatedData, ChainBlock};
use tari_transaction_components::{
    aggregated_body::AggregateBody,
    tari_proof_of_work::{PowAlgorithm, PowData, ProofOfWork},
};

use crate::chain_storage::poseidon2::Poseidon2;
use crate::blocks::agc_block::{
    body_root_for_network,
    GENESIS_VERSION,
    AgcBlock,
    AgcBlockBody,
    AgcBlockHeader,
    EMPTY_NOTE_ROOT_DEPTH_40,
};

/// Returns the genesis block for the selected network.
pub fn get_genesis_block(network: Network) -> ChainBlock {
    use Network::{LocalNet, MainNet, TestNet};
    match network {
        MainNet => get_mainnet_genesis_block(),
        TestNet => get_testnet_genesis_block(),
        LocalNet => get_localnet_genesis_block(),
    }
}

/// AGC's merge-mining aux-chain `unique_id` on `network` (Story 4.2): the 32-byte value that, in P2Pool's merge-mining
/// tag (SChernykh/p2pool `docs/MERGE_MINING.MD`), "singles a chain out from any other chain" and decides which leaf of
/// the aux merkle tree its hash goes in (`SHA256(unique_id | nonce | "m") % N`). **It is the genesis block's hash**,
/// which the spec names as "a good choice" and Tari's verifier (`check_aux_chains`) already takes: nothing about it is
/// stored anywhere but the genesis, so it cannot drift from the chain it names, and it is unique per network by
/// construction.
///
/// ⚠️ **It is a genesis constant, frozen with the genesis, and it moves with it.** Changing one byte of the genesis
/// block (its timestamp, its not-before text, the P-9 Monero anchor D-42 accepted and Story 7.4 embeds, the note-model
/// genesis Story 2.6d swaps in) changes this id, and with it every pool's slot for AGC in every tag: a fork for merge
/// miners. The pinned test `merge_mining_aux_chain_id_is_pinned_for_every_network` fails when that happens. **Until
/// Story 7.4 stamps the genesis the pin is provisional**; from then on it is not to be re-pinned. It must never equal a
/// Tari network's id, or no tag could carry both
/// (`merge_mining_aux_chain_id_never_collides_with_tari_and_a_nonce_separates_them`).
/// `docs/operations/merge-mining-beside-tari.md` section 2.
///
/// ⚠️ **Only in a process running `network`.** A header's hash is domain-separated by the process's *current* network
/// (`DomainSeparatedConsensusHasher` reads `Network::get_current_or_user_setting_or_default()`), not by the argument, so
/// asked for another network's id this would return a hash that names no chain at all. It returns `None` instead.
pub fn aux_chain_unique_id(network: Network) -> Option<FixedHash> {
    if Network::get_current_or_user_setting_or_default() != network {
        return None;
    }
    Some(aux_chain_id(&get_genesis_block(network)))
}

/// **The one function that says what AGC's aux-chain id is** (D-53 §3): the hash of the genesis block the chain's own
/// consensus manager holds. The pool-facing [`aux_chain_unique_id`] calls it, and so does `AgcChainState`, which hands the
/// result to the merge-mining check as the value `SHA256(id | nonce | "m") % N` is derived from. The id fixes AGC's
/// slot in the merge-mining tree and the branch length that is enforced for it, so there must never be two live values for
/// it: before this, the node's state verified against the AGC genesis's hash while pools were told the Mimblewimble
/// genesis's, and the two agreed only because `x mod 1 == 0` at one aux chain.
pub fn aux_chain_id(genesis: &ChainBlock) -> FixedHash {
    *genesis.hash()
}

/// Story 26.2: [`aux_chain_id`] of `network`, in a process running any network. The genesis manifest reads it. It hashes the same
/// header as [`get_genesis_block`] under `network`'s own domain, where `ChainBlock` takes the process's current network
/// (a test holds the two equal on each network).
pub fn aux_chain_id_of_network(network: Network) -> FixedHash {
    use Network::{LocalNet, MainNet, TestNet};
    let block = match network {
        MainNet => get_mainnet_genesis_block_raw(),
        TestNet => get_testnet_genesis_block_raw(),
        LocalNet => get_localnet_genesis_block_raw(),
    };
    block.header.hash_for_network_byte(network.as_byte())
}

pub fn get_mainnet_genesis_block() -> ChainBlock {
    let block = get_mainnet_genesis_block_raw();
    let accumulated_data = BlockHeaderAccumulatedData::genesis(block.hash(), block.header.total_kernel_offset.clone());
    ChainBlock::try_construct(Arc::new(block), accumulated_data).unwrap()
}

fn get_mainnet_genesis_block_raw() -> Block {
    // Set genesis timestamp
    let genesis_timestamp = DateTime::parse_from_rfc2822("18 Sep 2026 08:00:00 +0200").expect("parse may not fail");
    // FR3: no premine, no founder reward. AGC's genesis carries no coin, on mainnet or anywhere else -- there is no
    // "add_pre_mine_utxos" flag to flip here, unlike the Tari genesis this file was forked from.
    let not_before_proof = b"AggoraCoin: a currency whose coins lose value if held, and the lost value funds the \
        city its holder chooses. No premine, no founder reward -- the first coins belong to the first miner, as in \
        Monero. Every roster city receives an annual deposit set by its population zone, frozen at genesis. \
        docs/design.md is the authority. Forked from Tari v6.0.0, commit 97aa59ecfaf70d8334f14e71d8f7afd6bd40e5e3.";
    if not_before_proof.len() > PowData::default().max_size() {
        panic!(
            "Not-before-proof data is too large, exceeds limit by '{}' bytes",
            not_before_proof.len().saturating_sub(PowData::default().max_size())
        );
    }
    get_raw_block(&genesis_timestamp, &PowData::from_bytes_truncate(not_before_proof))
}

pub fn get_testnet_genesis_block() -> ChainBlock {
    let block = get_testnet_genesis_block_raw();
    let accumulated_data = BlockHeaderAccumulatedData::genesis(block.hash(), block.header.total_kernel_offset.clone());
    ChainBlock::try_construct(Arc::new(block), accumulated_data).unwrap()
}

fn get_testnet_genesis_block_raw() -> Block {
    // Set genesis timestamp
    let genesis_timestamp = DateTime::parse_from_rfc2822("18 Sep 2026 08:00:00 +0200").expect("parse may not fail");
    let not_before_proof = b"AggoraCoin testnet: same rule as mainnet, zero allocation at genesis. No premine, no \
        founder reward, no pre-mined output anywhere on this network either. Forked from Tari v6.0.0, commit \
        97aa59ecfaf70d8334f14e71d8f7afd6bd40e5e3.";
    if not_before_proof.len() > PowData::default().max_size() {
        panic!(
            "Not-before-proof data is too large, exceeds limit by '{}' bytes",
            not_before_proof.len().saturating_sub(PowData::default().max_size())
        );
    }
    get_raw_block(&genesis_timestamp, &PowData::from_bytes_truncate(not_before_proof))
}

pub fn get_localnet_genesis_block() -> ChainBlock {
    let block = get_localnet_genesis_block_raw();
    let accumulated_data = BlockHeaderAccumulatedData::genesis(block.hash(), block.header.total_kernel_offset.clone());
    ChainBlock::try_construct(Arc::new(block), accumulated_data).unwrap()
}

fn get_localnet_genesis_block_raw() -> Block {
    // Set genesis timestamp
    let genesis_timestamp = DateTime::parse_from_rfc2822("18 Sep 2026 08:00:00 +0200").expect("parse may not fail");
    let not_before_proof = b"AggoraCoin localnet: a throwaway chain for development, zero allocation at genesis \
        like every other AGC network.";
    if not_before_proof.len() > PowData::default().max_size() {
        panic!(
            "Not-before-proof data is too large, exceeds limit by '{}' bytes",
            not_before_proof.len().saturating_sub(PowData::default().max_size())
        );
    }
    get_raw_block(&genesis_timestamp, &PowData::from_bytes_truncate(not_before_proof))
}

fn get_raw_block(genesis_timestamp: &DateTime<FixedOffset>, not_before_proof: &PowData) -> Block {
    // Note: Use 'print_new_genesis_block_values' in core/tests/helpers/block_builders.rs to generate the required
    // fields below

    #[allow(clippy::cast_sign_loss)]
    let timestamp = genesis_timestamp.timestamp() as u64;
    Block {
        header: BlockHeader {
            version: GENESIS_VERSION,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: timestamp.into(),
            output_mr: FixedHash::from_hex("5350415253455f4d45524b4c455f504c414345484f4c4445525f484153485f5f").unwrap(),
            block_output_mr: FixedHash::from_hex("622720a6571c33d6bf6138d9e737d3468c77f1193640698ad459953d24ec0812")
                .unwrap(),
            output_smt_size: 0,
            kernel_mr: FixedHash::from_hex("c14803066909d6d22abf0d2d2782e8936afc3f713f2af3a4ef5c42e8400c1303").unwrap(),
            kernel_mmr_size: 0,
            input_mr: FixedHash::from_hex("212ce6f5f7fc67dcb73b2a8a7a11404703aca210a7c75de9e50d914c9f9942c2").unwrap(),
            total_kernel_offset: PrivateKey::from_hex(
                "0000000000000000000000000000000000000000000000000000000000000000",
            )
            .unwrap(),
            total_script_offset: PrivateKey::from_hex(
                "0000000000000000000000000000000000000000000000000000000000000000",
            )
            .unwrap(),
            nonce: 0,
            pow: ProofOfWork {
                pow_algo: PowAlgorithm::RandomXM,
                pow_data: not_before_proof.clone(),
            },
        },
        body: AggregateBody::new_unsorted(vec![], vec![], vec![]),
    }
}

/// Story 2.6a (D-41): the genesis block of AGC's **note model**, beside the Mimblewimble genesis above and the genesis
/// of the one model every network runs (the cutover is live and the `agc_note_model` flag is gone, Story 2.6u). Its body is empty:
/// no coinbase and no payments, so it allocates nothing (FR3: no premine, no founder reward). **Its `note_root` is the depth-40 root of a tree holding
/// ONE leaf, the network's own first leaf [`network_leaf`] (Story 16.38, D-824 §1, DW-1024; `circuits/plonk/REGISTRY.md` §7)**, which is unspendable and
/// no coin: it makes every network's tree pass through roots no other network's does. (It was the empty tree's `EMPTY_NOTE_ROOT_DEPTH_40`, D-227.) Built from constants
/// alone (no clock, no state, no `bb`), so two builds give one hash.
///
/// **P-9 is not built here** (D-40): embedding a Monero block hash as a launch anchor is not decided. If the founder accepts
/// it, Story 7.4's genesis release step adds it. The timestamp is the same placeholder as the legacy genesis blocks';
/// Story 7.4 settles it.
pub fn get_agc_genesis_block(network: Network) -> AgcBlock {
    genesis_with_note_root(network, genesis_note_root(network))
}

/// **Story 16.38 (D-824 §1, D-825 §1, DW-1024): `G0`, the pre-leaf genesis id**: this network's AGC genesis block with `header.note_root` SET to
/// `EMPTY_NOTE_ROOT_DEPTH_40` (set, never removed), hashed by `hash_for_network`. It is the one input of [`network_leaf`] that is specific to a network and
/// to its frozen inputs. ⛔ It is a derivation input with one use and **never a chain prefix** (the chain's identity is `G`, [`agc_genesis_id`]).
pub fn pre_leaf_genesis_id(network: Network) -> [u8; 32] {
    let hash = genesis_with_note_root(network, EMPTY_NOTE_ROOT_DEPTH_40).hash_for_network(network);
    <[u8; 32]>::try_from(hash.as_slice()).expect("a block hash is 32 bytes")
}

/// **Story 16.38: the first leaf (index 0) of this network's note tree**, `L = H(TAG_NETWORK_LEAF, net byte, G0_hi, G0_lo)`. Nobody knows an opening for it
/// (a hash of public bytes under its own tag, never `H(TAG_NOTE, ...)` of a `pk`), so it is unspendable, and no other network's tree holds it, so after it
/// no root of one network's tree equals a root of another's. The wallet carries the same value compiled in (`agc_constants::agc_network_leaf`), never from its node.
pub fn network_leaf(network: Network) -> [u8; 32] {
    Poseidon2::new()
        .expect("a hasher")
        .network_leaf(network.as_byte(), &pre_leaf_genesis_id(network))
        .expect("a network leaf's inputs are canonical")
}

/// **Story 16.38: the genesis `note_root`**: the depth-40 root of a tree holding [`network_leaf`] at index 0 and nothing else. `G` covers it, so `G != G0`.
pub fn genesis_note_root(network: Network) -> [u8; 32] {
    let mut h = Poseidon2::new().expect("a hasher");
    let mut cur = network_leaf(network);
    let mut empty = [0u8; 32];
    for _ in 0..crate::chain_storage::notes::TREE_DEPTH {
        cur = h.node(&cur, &empty).expect("canonical");
        empty = h.node(&empty, &empty).expect("canonical");
    }
    cur
}

fn genesis_with_note_root(network: Network, note_root: [u8; 32]) -> AgcBlock {
    genesis_with_digest(network, note_root, &crate::blocks::genesis_manifest::inputs_digest(network))
}

/// The genesis of `network` carrying `digest` as its manifest digest. Production passes the network's own (`inputs_digest`); the Story 17.23 tests
/// pass the digest of a manifest with another `launch.nonce`.
fn genesis_with_digest(network: Network, note_root: [u8; 32], digest: &[u8; crate::blocks::genesis_manifest::DIGEST_LEN]) -> AgcBlock {
    let not_before_proof: &'static [u8] = match network {
        Network::MainNet => {
            b"AggoraCoin: a currency whose coins lose value if held, and the lost value funds the city its holder \
        chooses. No premine, no founder reward: the first coins belong to the first miner, as in Monero. Every roster \
        city receives an annual deposit set by its population zone, frozen at genesis. docs/design.md is the \
        authority. This genesis carries no coinbase and no payment: it allocates nothing."
        },
        Network::TestNet => {
            b"AggoraCoin testnet: same rule as mainnet. No premine, no founder reward; this genesis carries no \
        coinbase and no payment, and allocates nothing."
        },
        Network::LocalNet => {
            b"AggoraCoin localnet: a throwaway chain for development; this genesis allocates nothing, like every \
        other AGC network."
        },
    };
    // Story 7.4a (D-215 item 5): the not-before text is followed by the 32-byte digest of this network's manifest of genesis-frozen
    // inputs (`genesis_manifest`, `genesis/MANIFEST.<network>.inputs`). `pow_data` is chained into the header hash, so `G` differs
    // whenever any input differs, with no header field and no codec change.
    let carried = crate::blocks::genesis_manifest::carry(not_before_proof, digest);
    let pow_data = PowData::from_bytes_truncate(&carried);
    // A hard check, not a `debug_assert`: a text over `PowData`'s cap would be truncated silently in a release build
    // and change the genesis hash, which is frozen. `agc_block_genesis_has_the_first_leaf_tree_and_two_builds_give_one_hash`
    // builds every network's, so an over-long text fails there.
    assert_eq!(pow_data.len(), carried.len(), "the not-before proof and its digest must fit PowData");
    let genesis_timestamp = DateTime::parse_from_rfc2822("18 Sep 2026 08:00:00 +0200").expect("parse may not fail");
    #[allow(clippy::cast_sign_loss)]
    let timestamp = genesis_timestamp.timestamp() as u64;
    AgcBlock {
        header: AgcBlockHeader {
            version: 0,
            height: 0,
            prev_hash: FixedHash::zero(),
            timestamp: timestamp.into(),
            note_root,
            body_root: body_root_for_network(network, GENESIS_VERSION, None, &[]).expect("an empty body has a body_root"),
            pow: ProofOfWork {
                pow_algo: PowAlgorithm::RandomXM,
                pow_data,
            },
            nonce: 0,
        },
        // Nothing is allocated at genesis (FR3): no coinbase, no payment, and no Mechanism 3 item.
        body: AgcBlockBody { #[cfg(feature = "test-list7")] test_seventh: Vec::new(),
            coinbase: None,
            payments: Vec::new(),
            awards: Vec::new(),
            stage_actions: Vec::new(),
            cancels: Vec::new(),
            foundation_payments: Vec::new(),
            term_items: Vec::new(),
            two_input_payments: Vec::new(),
        },
    }
}

/// **Story 17.23, tests only:** `(G0, L, genesis_note_root, G)` of `network` as if its manifest digest were `digest` (a manifest with another
/// `launch.nonce`): the same derivations as [`pre_leaf_genesis_id`], [`network_leaf`], [`genesis_note_root`] and [`agc_genesis_id`], never a production switch.
#[cfg(test)]
pub(crate) fn derivations_for_digest(network: Network, digest: &[u8; crate::blocks::genesis_manifest::DIGEST_LEN]) -> ([u8; 32], [u8; 32], [u8; 32], [u8; 32]) {
    let hash32 = |b: AgcBlock| <[u8; 32]>::try_from(b.hash_for_network(network).as_slice()).expect("a block hash is 32 bytes");
    let g0 = hash32(genesis_with_digest(network, EMPTY_NOTE_ROOT_DEPTH_40, digest));
    let mut h = Poseidon2::new().expect("a hasher");
    let leaf = h.network_leaf(network.as_byte(), &g0).expect("canonical");
    let (mut cur, mut empty) = (leaf, [0u8; 32]);
    for _ in 0..crate::chain_storage::notes::TREE_DEPTH {
        cur = h.node(&cur, &empty).expect("canonical");
        empty = h.node(&empty, &empty).expect("canonical");
    }
    let g = hash32(genesis_with_digest(network, cur, digest));
    (g0, leaf, cur, g)
}

/// **The chain's identity `G` (D-212, `mechanisms.md` §1.2): the hash of this network's AGC genesis block**, the 32 bytes every
/// signed message is bound to. The same value as `AgcChainState::genesis_hash`; ⛔ **not** the merge-mining aux-chain id.
pub fn agc_genesis_id(network: Network) -> [u8; 32] {
    let hash = get_agc_genesis_block(network).hash_for_network(network);
    <[u8; 32]>::try_from(hash.as_slice()).expect("a block hash is 32 bytes")
}

/// **Story 17.25: the Unix time this network's AGC genesis is stamped with** (the launch instant), as a plain number for a reader that needs no block.
/// Read-only: no rule reads it through this. The node's `stale` alert does (a node waiting at the genesis for the launch is not stalled).
pub fn agc_genesis_timestamp(network: Network) -> u64 {
    get_agc_genesis_block(network).header.timestamp.as_u64()
}

// Note: Tests in this module are serialized to prevent domain separated network hash conflicts
#[cfg(test)]
mod test {
    // Overflow in test code panics, which is the desired failure mode for a test.
    #![allow(clippy::arithmetic_side_effects)]
    use jmt::{JellyfishMerkleTree, KeyHash};
    use serial_test::serial;
    use tari_common_types::types::{CompressedCommitment, UncompressedCommitment};
    use tari_crypto::commitment::HomomorphicCommitmentFactory;
    use tari_mmr::pruned_hashset::PrunedHashSet;
    use tari_transaction_components::{
        aggregated_body::AggregateBody,
        crypto_factories::CryptoFactories,
        transaction_components::{KernelFeatures, TransactionOutput, transaction_output::batch_verify_range_proofs},
    };
    use tari_utilities::ByteArray;

    use super::*;
    use crate::{
        KernelMmr,
        MrHashError,
        PrunedInputMmr,
        PrunedOutputMmr,
        block_output_mr_hash_from_pruned_mmr,
        chain_storage::SmtHasher,
        consensus::BaseNodeConsensusManager,
        input_mr_hash_from_pruned_mmr,
        kernel_mr_hash_from_mmr,
    };

    /// FR3: every AGC network's genesis block has zero inputs, zero outputs, zero kernels -- no premine, no
    /// founder reward, on mainnet or anywhere else. This is Story 2.1's acceptance criterion, checked directly.
    #[test]
    #[serial]
    fn mainnet_genesis_sanity_check() {
        let network = Network::MainNet;
        set_network_by_env_var_or_force_set(network);
        if !network_matches(network) {
            panic!("Network could not be set ('mainnet_genesis_sanity_check()')");
        }
        let block = get_mainnet_genesis_block();
        check_block(network, &block, 0, 0, 0);
        remove_network_env_var();
    }

    #[test]
    #[serial]
    fn testnet_genesis_sanity_check() {
        let network = Network::TestNet;
        set_network_by_env_var_or_force_set(network);
        if !network_matches(network) {
            panic!("Network could not be set ('testnet_genesis_sanity_check()')");
        }
        let block = get_testnet_genesis_block();
        check_block(network, &block, 0, 0, 0);
        remove_network_env_var();
    }

    #[test]
    #[serial]
    fn localnet_genesis_sanity_check() {
        let network = Network::LocalNet;
        set_network_by_env_var_or_force_set(network);
        if !network_matches(network) {
            panic!("Network could not be set ('localnet_genesis_sanity_check()')");
        }
        let block = get_localnet_genesis_block();
        check_block(network, &block, 0, 0, 0);
        remove_network_env_var();
    }

    /// Every AGC network's genesis accumulated difficulty must be non-zero (Story 2.1 and 2.2 acceptance criteria;
    /// spike-tari.md S-2 §1 flagged that a zero accumulated difficulty silently breaks chain weight). Since
    /// Story 2.2 chain weight is the single accumulated Monero RandomX difficulty, so both it and the total are
    /// checked.
    #[test]
    #[serial]
    fn genesis_accumulated_difficulty_is_never_zero() {
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            set_network_by_env_var_or_force_set(network);
            let block = get_genesis_block(network);
            let accumulated_data = block.accumulated_data();
            assert!(
                accumulated_data.total_accumulated_difficulty > 0.into(),
                "{network}: genesis accumulated difficulty is zero, which silently breaks chain weight (spike-tari.md S-2 §1)"
            );
            assert!(
                accumulated_data.accumulated_monero_randomx_difficulty.as_u128() > 0,
                "{network}: genesis accumulated RandomX difficulty is zero, which silently breaks chain weight"
            );
            remove_network_env_var();
        }
    }

    #[allow(clippy::too_many_lines)]
    fn check_block(
        network: Network,
        block: &ChainBlock,
        expected_inputs: usize,
        expected_outputs: usize,
        expected_kernels: usize,
    ) {
        assert_eq!(block.block().body.kernels().len(), expected_kernels);
        assert_eq!(block.block().body.outputs().len(), expected_outputs);
        assert_eq!(block.block().body.inputs().len(), expected_inputs);

        let factories = CryptoFactories::default();
        let some_output_is_coinbase = block.block().body.outputs().iter().any(|o| o.is_coinbase());
        assert!(!some_output_is_coinbase);
        let outputs = block.block().body.outputs().iter().collect::<Vec<_>>();
        batch_verify_range_proofs(&factories.range_proof, &outputs).unwrap();
        // Coinbase and pre_mine kernel
        assert_eq!(
            block.block().body.kernels().len() as u64,
            block.header().kernel_mmr_size
        );
        assert_eq!(
            block.block().body.outputs().len() as u64 - block.block().body.inputs().len() as u64,
            block.header().output_smt_size
        );

        for kernel in block.block().body.kernels() {
            kernel.verify_signature().unwrap();
        }
        let some_kernel_contains_coinbase_features = block
            .block()
            .body
            .kernels()
            .iter()
            .any(|k| k.features.contains(KernelFeatures::COINBASE_KERNEL));
        assert!(!some_kernel_contains_coinbase_features);

        // Check MMR
        let mut kernel_mmr = KernelMmr::new(Vec::new());
        for k in block.block().body.kernels() {
            kernel_mmr.push(k.hash().to_vec()).unwrap();
        }
        // An in-memory empty tree at version 0: no legacy db needed.
        let tree_reader = jmt::mock::MockTreeStore::default();
        let current_version = 0;
        let output_smt = JellyfishMerkleTree::<_, SmtHasher>::new(&tree_reader);
        let mut block_output_mmr = PrunedOutputMmr::new(PrunedHashSet::default());
        let mut normal_output_mmr = PrunedOutputMmr::new(PrunedHashSet::default());
        let mut smt_batch = vec![];
        for o in block.block().body.outputs() {
            if o.features.is_coinbase() {
                block_output_mmr.push(o.hash().to_vec()).unwrap();
            } else {
                normal_output_mmr.push(o.hash().to_vec()).unwrap();
            }
            let smt_key = KeyHash(o.commitment.as_bytes().try_into().expect("commitment is 32 bytes"));
            let smt_value = o.smt_hash(block.header().height);

            smt_batch.push((smt_key, Some(smt_value.to_vec())));

            o.verify_metadata_signature().unwrap();
        }

        block_output_mmr
            .push(normal_output_mmr.get_merkle_root().unwrap().to_vec())
            .unwrap();

        for i in block.block().body.inputs() {
            let smt_key = KeyHash(
                i.commitment()
                    .unwrap()
                    .as_bytes()
                    .try_into()
                    .expect("Commitment is 32 bytes"),
            );
            smt_batch.push((smt_key, None));
        }

        let mut input_mmr = PrunedInputMmr::new(PrunedHashSet::default());
        for input in block.block().body.inputs() {
            input_mmr.push(input.canonical_hash().to_vec()).unwrap();
        }

        assert_eq!(
            kernel_mr_hash_from_mmr(&kernel_mmr).unwrap().to_vec().to_hex(),
            block.header().kernel_mr.to_vec().to_hex()
        );
        let (smt_root, _) = output_smt.put_value_set(smt_batch, current_version).unwrap();
        assert_eq!(smt_root.0.to_vec().to_hex(), block.header().output_mr.to_vec().to_hex(),);

        let coinbases = block.block().body.get_coinbase_outputs().into_iter().cloned().collect();
        let normal_output_mr = calculate_header_normal_output_mr(&block.block().body).unwrap();
        assert_eq!(
            calculate_header_block_output_mr(normal_output_mr, &coinbases)
                .unwrap()
                .to_vec()
                .to_hex(),
            block.header().block_output_mr.to_vec().to_hex(),
        );
        assert_eq!(
            block_output_mr_hash_from_pruned_mmr(&block_output_mmr)
                .unwrap()
                .to_vec()
                .to_hex(),
            block.header().block_output_mr.to_vec().to_hex(),
        );

        assert_eq!(
            input_mr_hash_from_pruned_mmr(&input_mmr).unwrap().to_vec().to_hex(),
            block.header().input_mr.to_vec().to_hex(),
        );

        // Check that the UTXOs balance (there is no pre_mine value to reconcile against: FR3, zero on every
        // AGC network).
        let input_sum = block
            .block()
            .body
            .inputs()
            .iter()
            .map(|o| o.commitment().unwrap().to_commitment().unwrap())
            .sum::<UncompressedCommitment>();
        let output_sum = block
            .block()
            .body
            .outputs()
            .iter()
            .map(|o| o.commitment.to_commitment().unwrap())
            .sum::<UncompressedCommitment>();
        let total_utxo_sum = &output_sum - &input_sum;
        let kernel_sum = CompressedCommitment::from_commitment(
            block
                .block()
                .body
                .kernels()
                .iter()
                .map(|k| k.excess.to_commitment().unwrap())
                .sum(),
        );

        // The legacy Mimblewimble chain-balance equation (the deleted ChainBalanceValidator, validation/chain_balance.rs:58-80
        // at be5dabc, which Story 2.6t removed; retargeted here by Story 2.16, D-120), without a db:
        // utxo_sum + burned == emission(0) + kernel_sum + commit(total_kernel_offset, 0).
        let rules = BaseNodeConsensusManager::builder(network).build().unwrap();
        // The validator read the offset from the height-0 header the db was seeded with, i.e. the consensus
        // manager's genesis (the one agc_state hashes into aux_chain_id). Bind the block under test to it.
        let consensus_genesis = rules.get_genesis_block();
        assert_eq!(
            block.hash(),
            consensus_genesis.hash(),
            "{network}: the genesis under test is not the consensus manager's genesis"
        );
        assert_eq!(
            block.accumulated_data().total_kernel_offset,
            consensus_genesis.accumulated_data().total_kernel_offset,
            "{network}: genesis total_kernel_offset differs from the consensus manager's genesis"
        );
        let emission_0 = rules.get_total_emission_at(0);
        // FR3: the height-0 supply is zero, asserted directly (the equation below also implies it on an empty body).
        assert_eq!(emission_0, 0, "{network}: the height-0 supply is not zero (FR3)");
        let emission_0 = tari_transaction_components::MicroMinotari::from(u64::try_from(emission_0).expect("zero fits"));
        let emission_commitment = CompressedCommitment::from_commitment(
            factories
                .commitment
                .commit_value(&tari_common_types::types::PrivateKey::default(), emission_0.into()),
        );
        let offset_commitment = CompressedCommitment::from_commitment(
            factories
                .commitment
                .commit(&block.accumulated_data().total_kernel_offset, &0u64.into()),
        );
        let burned = CompressedCommitment::default();
        let lhs = &CompressedCommitment::from_commitment(total_utxo_sum).to_commitment().unwrap() +
            &burned.to_commitment().unwrap();
        let rhs = &(&emission_commitment.to_commitment().unwrap() + &kernel_sum.to_commitment().unwrap()) +
            &offset_commitment.to_commitment().unwrap();
        assert_eq!(lhs, rhs, "{network}: genesis chain balance failed at height 0");
    }

    fn set_network_by_env_var_or_force_set(network: Network) {
        set_network_by_env_var(network);
        if Network::get_current_or_user_setting_or_default() != network {
            let _ = Network::set_current(network);
        }
    }

    // Targeted network compilations will override inferred network hashes; this has effect only if
    // `Network::set_current(<NETWORK>)` has not been called.
    fn set_network_by_env_var(network: Network) {
        // Do not override the env_var if network is already set; another test may fail
        if std::env::var("AGC_NETWORK").is_err() {
            // SAFETY: This test helper is not run in parallel tests that depend on this env var.
            unsafe { std::env::set_var("AGC_NETWORK", network.as_key_str()) };
        }
    }

    fn remove_network_env_var() {
        // SAFETY: This test helper is not run in parallel tests that depend on this env var.
        unsafe { std::env::remove_var("AGC_NETWORK") };
    }

    fn network_matches(network: Network) -> bool {
        let current_network = Network::get_current_or_user_setting_or_default();
        if current_network == network {
            true
        } else {
            println!("\nNetwork mismatch!! Required: {network:?}, current: {current_network:?}.\n");
            false
        }
    }

    pub fn calculate_header_block_output_mr(
        normal_output_mr: FixedHash,
        coinbases: &Vec<TransactionOutput>,
    ) -> Result<FixedHash, MrHashError> {
        let mut block_output_mmr = PrunedOutputMmr::new(PrunedHashSet::default());
        for o in coinbases {
            block_output_mmr.push(o.hash().to_vec())?;
        }
        block_output_mmr.push(normal_output_mr.to_vec())?;
        block_output_mr_hash_from_pruned_mmr(&block_output_mmr)
    }

    pub fn calculate_header_normal_output_mr(body: &AggregateBody) -> Result<FixedHash, MrHashError> {
        let mut normal_output_mmr = PrunedOutputMmr::new(PrunedHashSet::default());
        for o in body.outputs() {
            if !o.features.is_coinbase() {
                normal_output_mmr.push(o.hash().to_vec())?;
            }
        }
        Ok(FixedHash::try_from(normal_output_mmr.get_merkle_root()?)?)
    }

    /// AGC's aux-chain ids as they stand (Story 4.2). ⚠️ **Provisional until Story 7.4 stamps the genesis** (see
    /// [`aux_chain_unique_id`]): Story 2.6d (the note-model genesis) and Story 7.4 (the launch timestamp, the P-9
    /// anchor) change the genesis on purpose and re-pin these in the same change. After 7.4, a failure here is an
    /// accident to be undone.
    // Story 7.4a: NOT re-pinned, on purpose. The manifest digest rides in the AGC genesis's not-before bytes (`G` moved); the aux-chain id is the
    // LEGACY genesis's hash (DW-334) and carries no digest (`genesis_manifest::DERIVED_NOTE` records why that is acceptable).
    const AGC_AUX_CHAIN_IDS: [(Network, &str); 3] = [
        (
            Network::MainNet,
            "e1896a922241badfefc54912ee49ee1b22974cb97cdf5041ad07be5262dc496f",
        ),
        (
            Network::TestNet,
            "85526fe49ec0d276bb5416b79b6e65342e955f97ae90b6c12a2b3db096962a05",
        ),
        (
            Network::LocalNet,
            "b53fa8337bcc51ede3d68ac64f89e8a30200c923759bc586f223d714a1094aa7",
        ),
    ];

    /// Tari v6.0.0's aux-chain ids, the genesis hash of each of its six networks, as the pinned Tari commit computes
    /// them (`toolchain/pins.env` `TARI_COMMIT`, 97aa59ec): reproduce with `dual_aux_pool --print-tari-genesis-ids`
    /// (`testnet/scripts/build_dual_aux_pool.sh` builds it against Tari's own crates), which also agrees with the
    /// genesis hash a running Tari localnet node reports.
    const TARI_V6_0_0_AUX_CHAIN_IDS: [(&str, &str); 6] = [
        (
            "mainnet",
            "01f0cf665bd4cd31cbb2b2470236389c483522b350335e10a4a5dca34cb85990",
        ),
        (
            "stagenet",
            "a100a8fb378d4a1367b769680dc1b7b1d53b274c55aa679b7eedea4e703272c2",
        ),
        (
            "nextnet",
            "15fdb3fe7ad08615ff5342113349558a047ee372cb297bec84bdaf4c52cf189e",
        ),
        (
            "localnet",
            "bd2126f3f5220653d93dc6eade3d062c26845de9859ec9d0b5c758a5a0b6ef3f",
        ),
        (
            "igor",
            "486f0f75a50acadd7e57c5dfcfbf9daece94784d6f35db855012942700216e00",
        ),
        (
            "esmeralda",
            "3c3681ad318eb54ca3f3e8aed79d3d207d94a5291aec84ba1a0b628633db3621",
        ),
    ];

    /// Selects a network for the test and clears the selection when dropped, so a failed assertion cannot leave
    /// `TARI_NETWORK` set for the next `#[serial]` test (a misleading cascade of failures).
    struct SelectedNetwork;

    impl SelectedNetwork {
        fn new(network: Network) -> Self {
            set_network_by_env_var_or_force_set(network);
            Self
        }
    }

    impl Drop for SelectedNetwork {
        fn drop(&mut self) {
            remove_network_env_var();
        }
    }

    /// Story 4.2: the aux-chain id is a genesis constant, so it is pinned, per network, and a change to it is a test
    /// failure that says what it costs. (Merge-mining tests: it also is the id `verify_header` is given by the
    /// consensus manager.)
    #[test]
    #[serial]
    fn merge_mining_aux_chain_id_is_pinned_for_every_network() {
        for (network, pinned) in AGC_AUX_CHAIN_IDS {
            let _selected = SelectedNetwork::new(network);
            let id = aux_chain_unique_id(network).expect("the id of the network this process runs");
            assert_eq!(
                id.to_hex(),
                pinned,
                "{network}: AGC's aux-chain unique_id changed. It is the genesis hash, and every merge miner's slot \
                 for AGC derives from it (docs/operations/merge-mining-beside-tari.md section 2). Provisional until Story 7.4 \
                 stamps the genesis; after that this is an accident"
            );
            // It is the value consensus hands the merge-mining check: the genesis block's hash, from the consensus
            // manager.
            let rules = BaseNodeConsensusManager::builder(network).build().unwrap();
            assert_eq!(
                id,
                *rules.get_genesis_block().hash(),
                "{network}: not the id verify_header is given"
            );
            // D-53 §3: and it is what `AgcChainState` hands the merge-mining check (it calls `aux_chain_id` on the same
            // consensus manager's genesis; `agc_state_the_aux_chain_id_is_the_one_the_pools_derive_their_slot_from_at_two_chains`
            // holds the state's value to that call), so the pool-facing id and the verifier's are one function's output.
            assert_eq!(id, aux_chain_id(&rules.get_genesis_block()), "{network}: two derivations of one id");
            // Asked for another network's id, it refuses rather than hash that genesis under this network's domain.
            for other in AGC_AUX_CHAIN_IDS.iter().map(|(n, _)| *n).filter(|n| *n != network) {
                assert_eq!(aux_chain_unique_id(other), None, "{network} process asked for {other}'s id");
            }
        }
    }

    /// D-227 (Story 13.11): the note tree grew to depth 40, so the genesis `note_root` and therefore `G` (the AGC genesis hash)
    /// moved. The merge-mining `aux_chain_id` is derived from the LEGACY genesis (DW-334) and must NOT have moved: the pins
    /// are the values from before the change, and `G` is a different value on every network.
    #[test]
    #[serial]
    fn aux_chain_id_does_not_move() {
        let before_depth_40: [(Network, &str); 3] = [
            (Network::MainNet, "e1896a922241badfefc54912ee49ee1b22974cb97cdf5041ad07be5262dc496f"),
            (Network::TestNet, "85526fe49ec0d276bb5416b79b6e65342e955f97ae90b6c12a2b3db096962a05"),
            (Network::LocalNet, "b53fa8337bcc51ede3d68ac64f89e8a30200c923759bc586f223d714a1094aa7"),
        ];
        assert_eq!(before_depth_40.len(), AGC_AUX_CHAIN_IDS.len(), "a network was added: pin its aux-chain id here");
        for ((network, pinned), (n2, now)) in before_depth_40.iter().zip(AGC_AUX_CHAIN_IDS.iter()) {
            assert_eq!(network, n2);
            assert_eq!(pinned, now, "{network}: the aux-chain id moved; D-227 moves G only");
            // Story 26.2: the manifest's form of the id, which takes the network as an argument, in a process of any network.
            assert_eq!(aux_chain_id_of_network(*network).to_hex(), *pinned, "{network}");
            let _selected = SelectedNetwork::new(*network);
            let id = aux_chain_unique_id(*network).expect("the id of the network this process runs");
            assert_eq!(id.to_hex(), *pinned, "{network}");
            assert_ne!(hex::encode(agc_genesis_id(*network)), *pinned, "{network}: G is not the aux-chain id");
        }
    }

    /// ⭐ **Story 16.38 (D-824 section 1, D-825 section 1, DW-1024): the first leaf.** Read by symbol, never typed: the leaf is nonzero, differs per network,
    /// is the hash of its own tag, the network's byte and `G0`'s two halves, and `G0` is the genesis with the EMPTY root set (so `G != G0`).
    #[test]
    #[serial]
    fn first_leaf_is_per_network_nonzero_and_derived_from_g0() {
        use crate::chain_storage::poseidon2::{from_u64, tag, TAG_NETWORK_LEAF_ASCII};
        let mut h = Poseidon2::new().unwrap();
        let mut seen = Vec::new();
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let (g0, g, leaf) = (pre_leaf_genesis_id(network), agc_genesis_id(network), network_leaf(network));
            assert_ne!(leaf, [0u8; 32], "{network}: L is nonzero");
            assert_ne!(g0, g, "{network}: G0 is not G (G covers the leaf)");
            assert_ne!(genesis_note_root(network), EMPTY_NOTE_ROOT_DEPTH_40, "{network}: the genesis root is not the empty tree's");
            // G0 is the genesis with note_root SET to the empty root (never removed), hashed by the network's own hash.
            assert_eq!(genesis_with_note_root(network, genesis_note_root(network)).hash_for_network(network).as_slice(), &g, "{network}: G covers the leaf");
            assert_eq!(genesis_with_note_root(network, EMPTY_NOTE_ROOT_DEPTH_40).hash_for_network(network).as_slice(), &g0, "{network}: G0 is the empty root, set");
            // L by hand: tag, network byte, G0 as two 128-bit halves (never reduced mod r).
            let (mut hi, mut lo) = ([0u8; 32], [0u8; 32]);
            hi[16..].copy_from_slice(&g0[..16]);
            lo[16..].copy_from_slice(&g0[16..]);
            let by_hand = h.sponge(&[tag(TAG_NETWORK_LEAF_ASCII), from_u64(u64::from(network.as_byte())), hi, lo]).unwrap();
            assert_eq!(leaf, by_hand, "{network}");
            assert!(leaf[0] < 0x31, "{network}: a canonical field element");
            seen.push((g0, leaf, genesis_note_root(network), g));
        }
        for (i, a) in seen.iter().enumerate() {
            for b in &seen[i + 1..] {
                assert!(a.0 != b.0 && a.1 != b.1 && a.2 != b.2 && a.3 != b.3, "no two networks share G0, L, the genesis root or G");
            }
        }
    }

    /// Story 16.38: nothing outside this file derives from `G0`, so it is never a chain prefix (D-825 section 1: it is a derivation input with one use). The
    /// chain's identity everywhere is `G`: the state's `genesis_hash` is `agc_genesis_id`, never `pre_leaf_genesis_id`.
    #[test]
    #[serial]
    fn first_leaf_g0_is_never_a_chain_prefix() {
        fn walk(dir: &std::path::Path, hits: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap() {
                let p = e.unwrap().path();
                if p.is_dir() {
                    walk(&p, hits);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    let name = p.to_string_lossy().to_string();
                    let text = std::fs::read_to_string(&p).unwrap();
                    // A test or a derivation file may name it; production code that is neither may not.
                    let is_test = name.ends_with("/tests.rs") || name.contains("/tests_") || name.contains("/tests/") || name.ends_with("_tests.rs") || name.ends_with("/genesis_block.rs") || name.ends_with("/genesis_manifest.rs");
                    if !is_test && text.contains("pre_leaf_genesis_id") {
                        hits.push(name);
                    }
                }
            }
        }
        let mut hits = Vec::new();
        for root in ["/src", "/../../applications/agc_node/src"] {
            walk(std::path::Path::new(&format!("{}{root}", env!("CARGO_MANIFEST_DIR"))), &mut hits);
        }
        assert!(hits.is_empty(), "G0 (pre_leaf_genesis_id) is used outside the genesis derivation: {hits:?}");
        for network in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let _selected = SelectedNetwork::new(network);
            assert_ne!(agc_genesis_id(network), pre_leaf_genesis_id(network), "{network}");
            // The prefix `P(tag) = tag || G || 0x00..` of a signed message names G: a message prefixed with G0 is a different byte string.
            assert_ne!(phase1_math::chain_prefix(b"agc/test", &agc_genesis_id(network)), phase1_math::chain_prefix(b"agc/test", &pre_leaf_genesis_id(network)));
        }
    }

    /// Story 7.4a: `genesis/MANIFEST.derived` is `G`, the aux-chain id and the carried digest of every network, produced by the code. They are
    /// outside the digest (they derive from the genesis). `AGC_GENESIS_WRITE=<dir>` writes the file there instead of comparing
    /// (`genesis/build.sh` renders into a scratch directory and diffs; `genesis/render.sh` renders over `genesis/`).
    #[test]
    #[serial]
    fn the_derived_manifest_is_the_genesis_hashes_as_the_code_makes_them() {
        use crate::blocks::genesis_manifest::{inputs_digest, render_derived, Derived, NETWORKS};
        let mut rows = Vec::new();
        for network in NETWORKS {
            let _selected = SelectedNetwork::new(network);
            let aux = aux_chain_unique_id(network).expect("the id of the network this process runs");
            rows.push(Derived {
                network,
                genesis_id: agc_genesis_id(network),
                aux_chain_id: <[u8; 32]>::try_from(aux.as_slice()).expect("32 bytes"),
                inputs_digest: inputs_digest(network),
                pre_leaf_genesis_id: pre_leaf_genesis_id(network),
                network_leaf: network_leaf(network),
                genesis_note_root: genesis_note_root(network),
            });
        }
        let text = render_derived(&rows);
        if let Ok(dir) = std::env::var("AGC_GENESIS_WRITE") {
            std::fs::create_dir_all(&dir).expect("scratch dir");
            std::fs::write(format!("{dir}/MANIFEST.derived"), &text).expect("write");
            return;
        }
        let committed = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../genesis/MANIFEST.derived"))
            .expect("genesis/MANIFEST.derived");
        assert_eq!(
            committed, text,
            "genesis/MANIFEST.derived is stale (G or the aux-chain id moved). It is generated, never hand-edited: `genesis/render.sh`. \
             Provisional until Story 7.4b stamps the genesis"
        );
        // The aux-chain id is the pinned one: the digest rides in the AGC genesis only (the decision recorded in `DERIVED_NOTE`).
        for ((network, pinned), row) in AGC_AUX_CHAIN_IDS.iter().zip(&rows) {
            assert_eq!(*network, row.network);
            assert_eq!(hex::encode(row.aux_chain_id), *pinned, "{network}: the aux-chain id does not carry the manifest digest");
        }
    }

    /// Story 4.2: "must not collide with Tari's". Two chains whose ids are equal are always assigned the same slot, so
    /// no tag could carry both (P2Pool's spec says so of forks that keep their parent's id, and AGC is a fork of
    /// Tari's code). So: every AGC id differs from every Tari id and from every other AGC id, and for every AGC
    /// network against every Tari network a nonce exists that puts them in different slots of a two-chain tag,
    /// found the way `find_aux_nonce` does.
    #[test]
    #[serial]
    fn merge_mining_aux_chain_id_never_collides_with_tari_and_a_nonce_separates_them() {
        use sha2::{Digest, Sha256};
        fn slot(id: &[u8], nonce: u32, n: u32) -> u32 {
            let d = Sha256::new()
                .chain_update(id)
                .chain_update(nonce.to_le_bytes())
                .chain_update([b'm'])
                .finalize();
            u32::from_le_bytes([d[0], d[1], d[2], d[3]]) % n
        }
        let tari: Vec<(&str, Vec<u8>)> = TARI_V6_0_0_AUX_CHAIN_IDS
            .iter()
            .map(|(name, hex)| (*name, from_hex(hex).unwrap()))
            .collect();
        let agc: Vec<(Network, Vec<u8>)> = AGC_AUX_CHAIN_IDS
            .iter()
            .map(|(network, hex)| (*network, from_hex(hex).unwrap()))
            .collect();
        for (i, (na, a)) in agc.iter().enumerate() {
            assert_eq!(a.len(), 32);
            for (nb, b) in agc.iter().skip(i + 1) {
                assert_ne!(a, b, "AGC {na} and AGC {nb} have one aux-chain id");
            }
            for (nt, t) in &tari {
                assert_ne!(
                    a, t,
                    "AGC {na} has the aux-chain id of Tari {nt}: no tag could carry both"
                );
                let nonce = (0u32..64).find(|nonce| slot(a, *nonce, 2) != slot(t, *nonce, 2));
                assert!(
                    nonce.is_some(),
                    "AGC {na} and Tari {nt}: no nonce in 64 puts them in different slots"
                );
            }
        }
        // (That the pins are the ids the code computes is `merge_mining_aux_chain_id_is_pinned_for_every_network`.)
    }
}
