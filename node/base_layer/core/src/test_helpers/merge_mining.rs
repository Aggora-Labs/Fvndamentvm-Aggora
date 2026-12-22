//  Copyright 2020, The Tari Project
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

//! Gives a test header the Monero merge mined proof of work that every AGC block carries. AGC has one proof of work
//! algorithm, so a header built without this data cannot pass the real header validator.

// Test-only header building: an out-of-range index is a bug in the test that should panic loudly.
#![allow(clippy::indexing_slicing, clippy::cast_possible_truncation)]

use borsh::BorshSerialize;
use monero::{
    blockdata::{
        block::Block as MoneroBlock,
        transaction::{TxOut, TxOutTarget},
    },
    consensus::Encodable,
    VarInt,
};
use tari_node_components::blocks::BlockHeader;
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, PowData};
use tari_utilities::hex::Hex;

use crate::{
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{self, CoinbasePrefix, CoinbasePrefixMode, FixedByteArray, MoneroPowData},
};

/// Gives `header` merge mined PoW data that validates, keyed by `seed_key`. Every other field of the header
/// must already be final: the Monero data commits to the header's merge mining hash.
pub fn add_monero_data(rules: &BaseNodeConsensusManager, header: &mut BlockHeader, seed_key: &str) {
    add_monero_data_with_nonce(rules, header, seed_key, None);
}

/// As [`add_monero_data`], with the Monero header's own nonce set to `monero_nonce` when one is given. The nonce is
/// part of the RandomX input, so sweeping it is how a test grinds a merge mined header to a wanted difficulty.
pub fn add_monero_data_with_nonce(
    rules: &BaseNodeConsensusManager,
    header: &mut BlockHeader,
    seed_key: &str,
    monero_nonce: Option<u32>,
) {
    // A merge mined header carries no Tari nonce: Monero's own nonce is inside the aux chain's block header.
    header.nonce = 0;
    let pow = monero_pow_for(rules, header.height, header.merge_mining_hash(), seed_key, monero_nonce);
    header.pow = pow;
}

/// The merge mined proof of work that validates for a header of `height` whose merge mining hash is
/// `merge_mining_hash`, keyed by `seed_key`, with Monero's own nonce set to `monero_nonce` when one is given. Header
/// type neutral: the Mimblewimble header and AGC's both take their proof from here (Story 2.6b).
pub fn monero_pow_for(
    rules: &BaseNodeConsensusManager,
    height: u64,
    merge_mining_hash: tari_common_types::types::FixedHash,
    seed_key: &str,
    monero_nonce: Option<u32>,
) -> tari_transaction_components::tari_proof_of_work::ProofOfWork {
    monero_pow_with_tag(rules, height, merge_mining_hash, seed_key, monero_nonce, None, None, None)
}

/// Story 19.2c: as [`monero_pow_for`], with the Monero header's `major_version` set to `major_version` BEFORE anything is hashed (it is part
/// of the RandomX input, so a grind over `monero_nonce` grinds the header as it will be judged).
pub fn monero_pow_for_major_version(
    rules: &BaseNodeConsensusManager,
    height: u64,
    merge_mining_hash: tari_common_types::types::FixedHash,
    seed_key: &str,
    monero_nonce: Option<u32>,
    major_version: u64,
) -> tari_transaction_components::tari_proof_of_work::ProofOfWork {
    monero_pow_with_tag(rules, height, merge_mining_hash, seed_key, monero_nonce, None, None, Some(major_version))
}

/// Story 17.18 (DR-3): as [`monero_pow_for`], but the Monero coinbase transaction carries as many more outputs as make its PREFIX exactly
/// `prefix_len` bytes (a real P2Pool coinbase pays its whole window from outputs). The proof verifies like any other: the transaction tree is
/// hashed over the padded coinbase.
pub fn monero_pow_with_coinbase_prefix(
    rules: &BaseNodeConsensusManager,
    height: u64,
    merge_mining_hash: tari_common_types::types::FixedHash,
    seed_key: &str,
    prefix_len: usize,
) -> tari_transaction_components::tari_proof_of_work::ProofOfWork {
    monero_pow_with_tag(rules, height, merge_mining_hash, seed_key, None, None, Some(prefix_len), None)
}

/// `version | unlock_time | inputs | outputs`, the bytes the post-fork wire format carries.
fn coinbase_prefix_bytes(coinbase: &monero::Transaction) -> Vec<u8> {
    let mut out = Vec::new();
    coinbase.prefix.version.consensus_encode(&mut out).unwrap();
    coinbase.prefix.unlock_time.consensus_encode(&mut out).unwrap();
    coinbase.prefix.inputs.consensus_encode(&mut out).unwrap();
    coinbase.prefix.outputs.consensus_encode(&mut out).unwrap();
    out
}

/// Appends tagged-key outputs (35 to 44 B each, by the width of the amount's VarInt) until the prefix is exactly `target` bytes.
fn pad_coinbase_prefix(coinbase: &mut monero::Transaction, target: usize) {
    const MIN_OUTPUT: usize = 35;
    const MAX_OUTPUT: usize = 44;
    // The smallest amount whose VarInt takes `width` bytes (7 bits a byte).
    let amount_of = |width: usize| if width == 1 { 0u64 } else { 1u64 << (7 * (width - 1)) };
    let output = |width: usize| TxOut {
        amount: VarInt(amount_of(width)),
        target: TxOutTarget::ToTaggedKey { key: [7u8; 32], view_tag: 1 },
    };
    let original = coinbase.prefix.outputs.clone();
    let base = coinbase_prefix_bytes(coinbase).len();
    let mut count = target.saturating_sub(base).div_ceil(MAX_OUTPUT);
    loop {
        // The output count is itself a VarInt, so the prefix is measured with the new outputs in place at their smallest.
        coinbase.prefix.outputs = original.clone();
        coinbase.prefix.outputs.extend((0..count).map(|_| output(1)));
        let smallest = coinbase_prefix_bytes(coinbase).len();
        assert!(smallest <= target && count > 0, "cannot pad a {base} B prefix to {target} B");
        let spare = target - smallest;
        if spare <= count * (MAX_OUTPUT - MIN_OUTPUT) {
            let (each, rest) = (spare / count, spare % count);
            coinbase.prefix.outputs = original.clone();
            coinbase.prefix.outputs.extend((0..count).map(|i| output(1 + each + usize::from(i < rest))));
            assert_eq!(coinbase_prefix_bytes(coinbase).len(), target, "the padded prefix is exactly the length asked");
            return;
        }
        count += 1;
    }
}

/// Where AGC's leaf sits in a TWO-chain merge mining tag (Story 12.7, evidence O-4): the tag declares two chains, the pool's slot rule
/// `SHA256(id | nonce | 'm') % 2` is evaluated on `aux_chain_id`, and the other chain's leaf is a fixed filler.
#[derive(Clone, Copy, Debug)]
pub struct TwoChainTag {
    /// The id the verifier derives the slot from (`AgcChainState::aux_chain_id()`).
    pub aux_chain_id: tari_common_types::types::FixedHash,
    /// The leaf AGC's merge mining hash REALLY occupies in the aux tree (0 or 1).
    pub our_leaf: u8,
    /// The leaf the tag's aux nonce makes the verifier expect AGC to occupy (0 or 1). The honest miner sets it equal to `our_leaf`; a
    /// proof built for the other chain's slot sets it to the other value.
    pub declared_leaf: u8,
}

/// As [`monero_pow_for`], but the tag declares two aux chains (the shape a real pool makes), with AGC's leaf where `tag` says.
pub fn monero_pow_for_two_chains(
    rules: &BaseNodeConsensusManager,
    height: u64,
    merge_mining_hash: tari_common_types::types::FixedHash,
    seed_key: &str,
    monero_nonce: Option<u32>,
    tag: TwoChainTag,
) -> tari_transaction_components::tari_proof_of_work::ProofOfWork {
    monero_pow_with_tag(rules, height, merge_mining_hash, seed_key, monero_nonce, Some(tag), None, None)
}

#[allow(clippy::too_many_arguments)]
fn monero_pow_with_tag(
    rules: &BaseNodeConsensusManager,
    height: u64,
    merge_mining_hash: tari_common_types::types::FixedHash,
    seed_key: &str,
    monero_nonce: Option<u32>,
    two_chains: Option<TwoChainTag>,
    prefix_len: Option<usize>,
    major_version: Option<u64>,
) -> tari_transaction_components::tari_proof_of_work::ProofOfWork {
    let blocktemplate_blob = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000";
    let bytes = hex::decode(blocktemplate_blob).unwrap();
    let mut mblock = monero_rx::deserialize::<MoneroBlock>(&bytes[..]).unwrap();
    if let Some(nonce) = monero_nonce {
        mblock.header.nonce = nonce;
    }
    if let Some(version) = major_version {
        mblock.header.major_version = VarInt(version);
    }
    if let Some(len) = prefix_len {
        // Before the aux tag is inserted (it goes in the extra field, which is not part of the prefix).
        pad_coinbase_prefix(&mut mblock.miner_tx, len);
    }
    let hash = monero::Hash::from_slice(merge_mining_hash.as_slice());
    let (aux_hashes, aux_root, count, aux_nonce) = match two_chains {
        None => (vec![hash], hash, 1u8, 0u32),
        Some(tag) => {
            assert!(tag.our_leaf < 2 && tag.declared_leaf < 2, "a two-chain tag has leaves 0 and 1 only");
            let filler = monero::Hash::from_slice(&[0x5au8; 32]);
            let leaves = if tag.our_leaf == 0 { vec![hash, filler] } else { vec![filler, hash] };
            let proof = monero_rx::create_merkle_proof(&leaves, &hash).unwrap();
            let (root, _) = proof.calculate_root_with_pos(&hash, 2).unwrap();
            // The nonce under which the verifier expects AGC at `declared_leaf`: a search over the pool's own slot rule.
            let nonce = (0u32..100_000)
                .find(|n| monero_rx::aux_hash_position(&tag.aux_chain_id, *n, 2) == u32::from(tag.declared_leaf))
                .expect("a nonce for either slot exists within a few tries");
            (leaves, root, 2u8, nonce)
        },
    };
    monero_rx::insert_aux_chain_mr_and_info_into_block(&mut mblock, aux_root, count, aux_nonce).unwrap();
    let hashes = monero_rx::create_ordered_transaction_hashes_from_block(&mblock);
    let merkle_root = monero_rx::tree_hash(&hashes).unwrap();
    let coinbase_merkle_proof = monero_rx::create_merkle_proof(&hashes, &hashes[0]).unwrap();
    let aux_chain_merkle_proof = monero_rx::create_merkle_proof(&aux_hashes, &hash).unwrap();

    let coinbase = mblock.miner_tx.clone();
    let extra = coinbase.prefix.extra.clone();
    let mut encoder_prefix = Vec::new();
    coinbase.prefix.version.consensus_encode(&mut encoder_prefix).unwrap();
    coinbase
        .prefix
        .unlock_time
        .consensus_encode(&mut encoder_prefix)
        .unwrap();
    coinbase.prefix.inputs.consensus_encode(&mut encoder_prefix).unwrap();
    coinbase.prefix.outputs.consensus_encode(&mut encoder_prefix).unwrap();
    // GHSA-3qmx-q9pv-f3m4: which coinbase wire format is legal is a function of the height, so ask the
    // same question the node will ask rather than hard coding an answer.
    let coinbase_prefix = match CoinbasePrefixMode::for_height(rules, height) {
        CoinbasePrefixMode::Derived => CoinbasePrefix::Prefix(encoder_prefix.try_into().unwrap()),
    };

    let monero_data = MoneroPowData {
        header: mblock.header,
        randomx_key: FixedByteArray::from_hex(seed_key).unwrap(),
        transaction_count: hashes.len() as u16,
        merkle_root,
        coinbase_merkle_proof,
        coinbase_tx_extra: extra,
        coinbase_prefix,
        aux_chain_merkle_proof,
    };
    let mut serialized = Vec::new();
    BorshSerialize::serialize(&monero_data, &mut serialized).unwrap();
    let mut pow = tari_transaction_components::tari_proof_of_work::ProofOfWork::new(PowAlgorithm::RandomXM);
    pow.pow_data = PowData::try_from(serialized).unwrap();
    pow
}

/// A distinct 32-byte Monero seed per height. Every AGC block is merge mined and so uses some seed; giving each
/// height its own keeps the seed-age rule satisfied wherever a test does not pick the seed itself.
pub fn seed_for_height(height: u64) -> String {
    format!("9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e5{height:016x}")
}
