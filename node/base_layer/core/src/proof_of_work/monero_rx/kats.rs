//! Story 26.9: the merge-mining known-answer lines. The accepted header is a real P2Pool block (two chains), fixed bytes.

use monero::{Hash, VarInt, blockdata::transaction::SubField};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_utilities::ByteArray;

use super::{
    create_merkle_proof,
    helpers::{kat_aux_chains, kat_extra_field, try_parse_extra_bounded, verify_header_at_rules_height},
    merkle_tree::expected_branch_len,
    pow_data::kat_coinbase_prefix,
    CoinbasePrefix,
    CoinbasePrefixMode,
    MerkleTreeParameters,
    MoneroPowData,
    aux_hash_position,
    tree_hash,
};
use crate::{
    blocks::{agc_block::AgcBlock, genesis_kats::{FixedHeader, Kat}},
    consensus::BaseNodeConsensusManager,
};

const MERGE_BLOCK: &[u8] = include_bytes!("../../blocks/genesis_kat_vectors/merge_block.bin");
/// The aux-chain id that block was mined for, and the hash its tag commits to.
const AUX_CHAIN_ID: &str = "aa41d36de7e221701ed4c34704b838c772f5457ab2d5c344e25165ed1bed63e8";
const AUX_HASH: &str = "a89e8ef0654c26899fe1bfe869e26a69f885f6b8d2af6ff09ef870f8eec8c6fa";

pub(crate) fn kat_aux_params(k: &mut Kat) {
    for chains in [0u8, 1, 2, 3, 128, 129, 255] {
        for nonce in [0u32, 1, u32::MAX] {
            let params = MerkleTreeParameters::new(chains, nonce).ok();
            k.flag(params.is_some());
            let Some(params) = params else { continue };
            let varint = params.to_varint();
            k.num(varint.0);
            for bits in [varint.0, varint.0 | (1 << 62), varint.0 ^ 1] {
                match MerkleTreeParameters::from_varint(VarInt(bits)) {
                    Ok(p) => {
                        k.num(p.number_of_chains());
                        k.num(p.aux_nonce());
                    },
                    Err(_) => k.flag(false),
                }
            }
        }
    }
    for raw in [0u64, 7, 0x7f8, u64::MAX] {
        match MerkleTreeParameters::from_varint(VarInt(raw)) {
            Ok(p) => {
                k.num(p.number_of_chains());
                k.num(p.aux_nonce());
            },
            Err(_) => k.flag(false),
        }
    }
}

pub(crate) fn kat_aux_slot(k: &mut Kat) {
    let id = FixedHash::from([0x56; 32]);
    for chains in [1u8, 2, 3, 128, 129, 255] {
        for nonce in [0u32, 1, u32::MAX] {
            k.num(aux_hash_position(&id, nonce, chains));
        }
    }
    let leaves: Vec<Hash> = (1..=5u8).map(|i| Hash::from_slice(&[i; 32])).collect();
    for chains in [1usize, 2, 3, 5] {
        let set = &leaves[..chains];
        k.opt(tree_hash(set).ok().map(|h| h.to_bytes()));
        for pos in 0..chains as u32 {
            k.num(expected_branch_len(chains as u8, pos) as u128);
        }
        for leaf in set {
            let Some(proof) = create_merkle_proof(set, leaf) else {
                k.flag(false);
                continue;
            };
            k.num(proof.path());
            k.bytes(proof.calculate_root(leaf).to_bytes());
            k.num(proof.get_position_from_path(chains as u8));
            // Refused: a branch whose length is not the one its position implies.
            for count in [chains as u8, chains as u8 + 1, 255] {
                let at = proof.calculate_root_with_pos(leaf, count).ok();
                k.flag(at.is_some());
                if let Some((root, pos)) = at {
                    k.bytes(root.to_bytes());
                    k.num(pos);
                }
            }
        }
    }
}

pub(crate) fn kat_merge_header(k: &mut Kat, network: Network) {
    let rules = BaseNodeConsensusManager::for_kats(network);
    let block = AgcBlock::from_bytes(MERGE_BLOCK).expect("the committed block decodes");
    let aux_chain_id = fixed(AUX_CHAIN_ID);
    let mut header = FixedHeader::at(1_796_939_279);
    header.merge_mining_hash = fixed(AUX_HASH);
    header.pow = block.header.pow.clone();

    let data = verify_header_at_rules_height(&header, &aux_chain_id, &rules, 1);
    k.flag(data.is_ok());
    let data = match data {
        Ok(data) => data,
        Err(_) => return,
    };
    k.bytes(data.merkle_root.to_bytes());
    k.flag(data.is_coinbase_valid_merkle_root());
    k.bytes(borsh::to_vec(&data).expect("serialises"));

    // What the header may not differ in: the hash it commits to, the chain id, and any byte of its proof-of-work data.
    let mut verdict = |header: &FixedHeader, id: &FixedHash| k.flag(verify_header_at_rules_height(header, id, &rules, 1).is_ok());
    verdict(&header, &FixedHash::from([0x57; 32]));
    header.merge_mining_hash = [0x58; 32].into();
    verdict(&header, &aux_chain_id);
    header.merge_mining_hash = fixed(AUX_HASH);
    let bytes = block.header.pow.pow_data.as_bytes().to_vec();
    let tail = |bytes: Vec<u8>| {
        let mut pow = block.header.pow.clone();
        pow.pow_data = bytes.try_into().ok()?;
        Some(pow)
    };
    let mut longer = bytes.clone();
    longer.push(0);
    for changed in [longer, bytes[..bytes.len() - 1].to_vec()] {
        if let Some(pow) = tail(changed) {
            header.pow = pow;
            verdict(&header, &aux_chain_id);
        }
    }
    // Changed fields of the parsed data, one at a time.
    let variants: [&dyn Fn(&mut MoneroPowData); 5] = [
        &|d| d.transaction_count = d.transaction_count.wrapping_add(1),
        &|d| d.merkle_root = Hash::from_slice(&[0x59; 32]),
        &|d| d.coinbase_tx_extra.0.truncate(33),
        &|d| {
            let extra = d.coinbase_tx_extra.0.clone();
            d.coinbase_tx_extra.0.extend(extra);
        },
        &|d| d.coinbase_tx_extra.0.extend([0; 1_200]),
    ];
    for change in variants {
        let mut changed = data.clone();
        change(&mut changed);
        if let Some(pow) = tail(borsh::to_vec(&changed).expect("serialises")) {
            header.pow = pow;
            verdict(&header, &aux_chain_id);
        } else {
            verdict(&FixedHeader::at(0), &aux_chain_id);
        }
    }

    let CoinbasePrefix::Prefix(prefix) = &data.coinbase_prefix;
    kat_coinbase_prefix(k, prefix.as_ref());
    k.flag(CoinbasePrefixMode::for_height(&rules, 1) == CoinbasePrefixMode::Derived);
    kat_extra_field(k, &data.coinbase_tx_extra);

    // The tag of the real block: the one-tag rule's chain check, with every input wrong in turn.
    let extra = try_parse_extra_bounded(&data.coinbase_tx_extra).unwrap_or_else(|kept| kept);
    for field in extra.0 {
        if let SubField::MergeMining(params, root) = field {
            kat_aux_chains(k, &data, params, &root, &header.merge_mining_hash, &aux_chain_id);
        }
    }
}

fn fixed(text: &str) -> FixedHash {
    let bytes: [u8; 32] = hex::decode(text).expect("hex").try_into().expect("32 bytes");
    bytes.into()
}
