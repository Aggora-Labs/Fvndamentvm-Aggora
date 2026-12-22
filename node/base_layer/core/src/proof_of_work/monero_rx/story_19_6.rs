// Copyright 2026. The AggoraCoin Project
//
// Story 19.6 (D-834; finding F8 and package C-1 of the AGC-07 report; DW-875): **the proof that the coinbase is in the Monero block,
// at the shapes real Monero blocks have.** Until this file every test header was merge mined on a one-transaction Monero block, so the
// coinbase merkle proof's branch was empty: neither the branch walk (`MerkleProof::calculate_root`) nor the position rule
// (`check_coinbase_path`) was ever exercised through the verifier.
//
// What is real here and what is not:
//   * the non-coinbase transaction hashes are REAL Monero transaction hashes: the `coinbase_id`s of the committed Story 17.17 sample
//     (`testnet/results/story-17-17/found_blocks_raw.json`), each a transaction of a Monero mainnet block;
//   * the coinbase is the Monero block template this crate's tests have always used, with AGC's tag inserted: the verifier derives
//     its hash from the prefix and extra bytes, so the test cannot choose that hash;
//   * the transaction SETS are assembled by this test: no tree here is the tree of one real Monero block;
//   * the "P2Pool shaped" coinbases are SYNTHETIC. The sample records output counts and sizes only, not a whole coinbase.
//
// Tests only: no rule is stated here. `verify_header` is the check a node runs on a merge mined header. The headers are the Tari-shaped
// `BlockHeader` the neighbouring tests use (`verify_header` takes any `HeaderFields`); `#[serial]` because its hashes read the
// process-wide current network. The replay of one proof of work on AGC's own header is in
// `chain_storage/agc_state/tests/story_19_6.rs`, where AGC's types may be named (`agc_block_types_are_reachable_from_no_live_path`).
use std::convert::TryInto;

use borsh::{BorshDeserialize, BorshSerialize};
use integer_encoding::VarIntWriter;
use monero::{
    Hash,
    VarInt,
    blockdata::transaction::{ExtraField, SubField, TxOut, TxOutTarget},
    consensus::{Encodable, deserialize},
};
use serial_test::serial;
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_node_components::blocks::BlockHeader;
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, PowData, ProofOfWork};
use tari_utilities::{ByteArray, epoch_time::EpochTime, hex::from_hex};

use super::{
    CoinbasePrefix,
    CoinbasePrefixMode,
    FixedByteArray,
    MergeMineError,
    MerkleTreeParameters,
    MoneroPowData,
    aux_hash_position,
    construct_monero_data,
    create_blockhashing_blob_from_block,
    create_ordered_transaction_hashes_from_block,
    insert_aux_chain_mr_and_info_into_block,
    merkle_tree::{MerkleProof, create_merkle_proof, expected_branch_len, tree_hash},
    verify_header,
};
use crate::{common::AuxChainHashes, consensus::BaseNodeConsensusManager};

// Story 19.9: the helpers below are `pub(super)` so `story_19_9.rs` builds its verdict table from the same vectors.
pub(super) const NET: Network = Network::LocalNet;
const TEMPLATE_BLOB: &str = "0c0c8cd6a0fa057fe21d764e7abf004e975396a2160773b93712bf6118c3b4959ddd8ee0f76aad0000000002e1ea2701ffa5ea2701d5a299e2abb002028eb3066ced1b2cc82ea046f3716a48e9ae37144057d5fb48a97f941225a1957b2b0106225b7ec0a6544d8da39abe68d8bd82619b4a7c5bdae89c3783b256a8fa47820208f63aa86d2e857f070000";
const SEED_HASH: &str = "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e55fbd269ead0bad97";
/// Story 17.17's committed sample of P2Pool-found Monero mainnet blocks.
const FOUND_BLOCKS: &str = include_str!("../../../../../../testnet/results/story-17-17/found_blocks_raw.json");
/// The most transactions the criteria ask a Monero block to hold here (a coinbase branch of up to 4 levels).
const MAX_TXS: usize = 17;

pub(super) fn rules() -> BaseNodeConsensusManager {
    BaseNodeConsensusManager::builder(NET).build().expect("localnet rules")
}

/// Any 32 bytes: the aux chain id, which a one-chain tag does not read.
pub(super) fn chain_id() -> FixedHash {
    FixedHash::from([0xA6; 32])
}

/// The first `count` distinct real Monero transaction hashes of the committed sample.
pub(super) fn real_tx_hashes(count: usize) -> Vec<Hash> {
    let blocks: serde_json::Value = serde_json::from_str(FOUND_BLOCKS).expect("the committed sample is JSON");
    let mut hashes: Vec<Hash> = Vec::new();
    for block in blocks.as_array().expect("the sample is a list of blocks") {
        if hashes.len() == count {
            break;
        }
        // A few entries of the sample carry no coinbase id.
        let Some(id) = block["main_block"]["coinbase_id"].as_str() else {
            continue;
        };
        let hash = Hash::from_slice(&from_hex(id).expect("hex"));
        if !hashes.contains(&hash) {
            hashes.push(hash);
        }
    }
    assert_eq!(hashes.len(), count, "the sample holds too few distinct hashes");
    hashes
}

/// A header at `height`. The timestamp is pinned: `BlockHeader::new` stamps the wall clock and the merge mining hash covers it.
pub(super) fn tari_header(height: u64) -> BlockHeader {
    let mut header = BlockHeader::new(0);
    header.height = height;
    header.prev_hash = FixedHash::from([1u8; 32]);
    header.timestamp = EpochTime::from(1_700_000_000);
    header
}

pub(super) fn mm_hash(header: &BlockHeader) -> Hash {
    Hash::from_slice(header.merge_mining_hash().as_slice())
}

/// A Monero block of `tx_count` transactions: the coinbase and `tx_count - 1` real transaction hashes.
pub(super) fn monero_block(tx_count: usize) -> monero::Block {
    let bytes = hex::decode(TEMPLATE_BLOB).unwrap();
    let mut block = deserialize::<monero::Block>(&bytes[..]).unwrap();
    block.tx_hashes = real_tx_hashes(tx_count.checked_sub(1).expect("a block holds its coinbase"));
    block
}

pub(super) fn seed() -> FixedByteArray {
    FixedByteArray::from_canonical_bytes(&from_hex(SEED_HASH).unwrap()).unwrap()
}

/// The pow data a merge miner builds, through the miner's own function.
pub(super) fn pow_data_for(block: &monero::Block, aux_leaves: &[Hash], header: &BlockHeader) -> MoneroPowData {
    construct_monero_data(
        block.clone(),
        seed(),
        AuxChainHashes::try_from(aux_leaves.to_vec()).unwrap(),
        header.merge_mining_hash(),
        CoinbasePrefixMode::for_height(&rules(), header.height),
    )
    .unwrap()
}

pub(super) fn encode(data: &MoneroPowData) -> Vec<u8> {
    let mut bytes = Vec::new();
    data.serialize(&mut bytes).unwrap();
    bytes
}

pub(super) fn with_pow_bytes(header: &BlockHeader, bytes: Vec<u8>) -> BlockHeader {
    let mut header = header.clone();
    header.pow = ProofOfWork {
        pow_algo: PowAlgorithm::RandomXM,
        pow_data: PowData::try_from(bytes).unwrap(),
    };
    header
}

pub(super) fn verify_for(header: &BlockHeader, aux_chain_id: &FixedHash) -> Result<MoneroPowData, MergeMineError> {
    verify_header(header, aux_chain_id, &rules())
}

pub(super) fn verify(header: &BlockHeader, data: &MoneroPowData) -> Result<MoneroPowData, MergeMineError> {
    verify_for(&with_pow_bytes(header, encode(data)), &chain_id())
}

/// An honest one-chain header over a Monero block of `tx_count` transactions: the control of every refusal below.
pub(super) fn honest(tx_count: usize) -> (BlockHeader, monero::Block, MoneroPowData) {
    let header = tari_header(1);
    let mut block = monero_block(tx_count);
    let hash = mm_hash(&header);
    insert_aux_chain_mr_and_info_into_block(&mut block, hash.as_bytes(), 1, 0).unwrap();
    let data = pow_data_for(&block, &[hash], &header);
    (header, block, data)
}

/// The coinbase transaction's hash, which for an honest block is leaf 0.
pub(super) fn coinbase_hash(block: &monero::Block) -> Hash {
    create_ordered_transaction_hashes_from_block(block)[0]
}

/// A proof as it arrives: through Borsh.
pub(super) fn wire_proof(branch: &[Hash], path_bitmap: u32) -> MerkleProof {
    let mut buf = Vec::new();
    buf.write_varint(branch.len()).unwrap();
    for hash in branch {
        buf.extend_from_slice(hash.as_bytes());
    }
    buf.write_varint(path_bitmap).unwrap();
    MerkleProof::deserialize(&mut buf.as_slice()).unwrap()
}

pub(super) fn flip_byte(hash: &Hash, index: usize) -> Hash {
    let mut bytes = hash.to_bytes();
    bytes[index] ^= 0x01;
    Hash::from_slice(&bytes)
}

fn node(left: &Hash, right: &Hash) -> Hash {
    let mut bytes = left.to_bytes().to_vec();
    bytes.extend_from_slice(right.as_bytes());
    Hash::new(bytes)
}

fn assert_bad_root(what: &str, result: Result<MoneroPowData, MergeMineError>) {
    match result {
        Err(MergeMineError::InvalidMerkleRoot) => {},
        other => panic!("{what}: expected InvalidMerkleRoot, got {other:?}"),
    }
}

fn assert_validation(what: &str, result: Result<MoneroPowData, MergeMineError>, reason: &str) {
    match result {
        Err(MergeMineError::ValidationError(message)) => {
            assert!(message.contains(reason), "{what}: refused for '{message}', not '{reason}'")
        },
        other => panic!("{what}: expected a ValidationError containing '{reason}', got {other:?}"),
    }
}

/// The honest header with its coinbase proof replaced.
pub(super) fn with_coinbase_proof(data: &MoneroPowData, branch: &[Hash], path: u32) -> MoneroPowData {
    let mut data = data.clone();
    data.coinbase_merkle_proof = wire_proof(branch, path);
    data
}

// ---- honest proofs ---------------------------------------------------------------------------------------------------

#[test]
#[serial]
fn story_19_6_honest_coinbase_proofs_verify_for_2_to_17_transactions() {
    let mut branch_lengths = std::collections::BTreeSet::new();
    for n in 2..=MAX_TXS {
        let (header, block, data) = honest(n);
        let verified = verify(&header, &data).unwrap_or_else(|e| panic!("n={n}: honest proof refused: {e}"));

        let hashes = create_ordered_transaction_hashes_from_block(&block);
        assert_eq!(hashes.len(), n);
        assert_eq!(usize::from(verified.transaction_count), n);
        assert_eq!(verified.merkle_root, tree_hash(&hashes).unwrap(), "n={n}");
        assert_eq!(verified.coinbase_merkle_proof.path(), 0, "n={n}: the coinbase is the leftmost leaf");
        let len = verified.coinbase_merkle_proof.branch().len();
        assert!(len >= 1, "n={n}: a block of two or more transactions has a branch");
        assert_eq!(len, expected_branch_len(u8::try_from(n).unwrap(), 0), "n={n}");
        assert_eq!(
            hex::encode(verified.to_blockhashing_blob()),
            create_blockhashing_blob_from_block(&block).unwrap(),
            "n={n}: the blob RandomX hashes is the Monero block's own"
        );
        branch_lengths.insert(len);
    }
    assert_eq!(branch_lengths.into_iter().collect::<Vec<_>>(), vec![1, 2, 3, 4]);
}

// ---- each refusal, by name, beside its control -----------------------------------------------------------------------

#[test]
#[serial]
fn story_19_6_a_forged_sibling_hash_is_refused() {
    let foreign = real_tx_hashes(MAX_TXS + 1)[MAX_TXS];
    for n in 2..=MAX_TXS {
        let (header, _, data) = honest(n);
        verify(&header, &data).expect("control");
        let branch = data.coinbase_merkle_proof.branch().to_vec();
        for level in 0..branch.len() {
            for forged_hash in [flip_byte(&branch[level], 0), flip_byte(&branch[level], 31), foreign, Hash::null()] {
                let mut forged = branch.clone();
                forged[level] = forged_hash;
                assert_bad_root(
                    &format!("n={n} level={level}"),
                    verify(&header, &with_coinbase_proof(&data, &forged, 0)),
                );
            }
        }
    }
}

/// Every one of the 32 path bits. A bit below the branch length changes the root the walk computes. A bit at or above it is never
/// read, so the root still matches and `check_coinbase_path` alone refuses it.
#[test]
#[serial]
fn story_19_6_any_path_bit_set_is_refused() {
    for n in 2..=MAX_TXS {
        let (header, block, data) = honest(n);
        verify(&header, &data).expect("control");
        let branch = data.coinbase_merkle_proof.branch().to_vec();
        let len = u32::try_from(branch.len()).unwrap();
        for bit in 0..32u32 {
            let forged = with_coinbase_proof(&data, &branch, 1 << bit);
            if bit >= len {
                assert_eq!(
                    forged.coinbase_merkle_proof.calculate_root(&coinbase_hash(&block)),
                    data.merkle_root,
                    "n={n} bit={bit}: an unread bit leaves the root right, so only the path rule can refuse it"
                );
            }
            assert_bad_root(&format!("n={n} bit={bit}"), verify(&header, &forged));
        }
    }
}

/// A Monero tree that really has the tagged coinbase at position 1, with its honest proof: the root is right and only the position
/// rule refuses it.
#[test]
#[serial]
fn story_19_6_the_coinbase_at_position_1_is_refused() {
    for n in 2..=MAX_TXS {
        let (header, block, data) = honest(n);
        verify(&header, &data).expect("control: the same transactions with the coinbase first");

        let mut hashes = create_ordered_transaction_hashes_from_block(&block);
        hashes.swap(0, 1);
        let coinbase = hashes[1];
        let proof = create_merkle_proof(&hashes, &coinbase).unwrap();
        let root = tree_hash(&hashes).unwrap();
        assert_ne!(proof.path(), 0, "n={n}: position 1 is not the leftmost path");
        assert_eq!(proof.calculate_root(&coinbase), root, "n={n}: the proof is honest for position 1");

        let mut moved = data.clone();
        moved.merkle_root = root;
        moved.coinbase_merkle_proof = proof;
        assert_bad_root(&format!("n={n}"), verify(&header, &moved));
    }
}

#[test]
#[serial]
fn story_19_6_a_branch_one_node_too_long_or_too_short_is_refused() {
    let extra = real_tx_hashes(MAX_TXS + 1)[MAX_TXS];
    for n in 2..=MAX_TXS {
        let (header, _, data) = honest(n);
        verify(&header, &data).expect("control");
        let branch = data.coinbase_merkle_proof.branch().to_vec();

        let mut appended = branch.clone();
        appended.push(extra);
        let mut prepended = branch.clone();
        prepended.insert(0, extra);
        let without_last = branch[..branch.len() - 1].to_vec();
        let without_first = branch[1..].to_vec();
        for (what, forged) in [
            ("one too long, at the root end", appended),
            ("one too long, at the leaf end", prepended),
            ("one too short, at the root end", without_last),
            ("one too short, at the leaf end", without_first),
        ] {
            assert_bad_root(&format!("n={n}: {what}"), verify(&header, &with_coinbase_proof(&data, &forged, 0)));
        }
    }
}

/// The attack: drop the lowest level and present the node above the coinbase as the leaf. The merkle primitive alone accepts that
/// (right root, path zero). The verifier does not take a leaf from the wire: it derives it from the prefix and extra bytes, so the
/// shortened proof is applied to the true coinbase hash and misses. The one wire field that could carry the node's two children is
/// the coinbase prefix, and 64 hash bytes are refused as not being a coinbase prefix.
#[test]
#[serial]
fn story_19_6_an_inner_tree_node_passed_as_the_coinbase_is_refused() {
    for n in 4..=MAX_TXS {
        let (header, block, data) = honest(n);
        verify(&header, &data).expect("control");
        let coinbase = coinbase_hash(&block);
        let branch = data.coinbase_merkle_proof.branch().to_vec();
        assert!(branch.len() >= 2, "n={n}: there is an inner node below the root on the coinbase's path");
        let inner = node(&coinbase, &branch[0]);
        let short = wire_proof(&branch[1..], 0);
        assert_eq!(short.calculate_root(&inner), data.merkle_root, "n={n}: the node really is in the tree");
        assert!(short.check_coinbase_path(), "n={n}: and sits on the leftmost path");

        assert_bad_root(&format!("n={n}"), verify(&header, &with_coinbase_proof(&data, &branch[1..], 0)));

        let mut as_prefix = with_coinbase_proof(&data, &branch[1..], 0);
        let mut preimage = coinbase.to_bytes().to_vec();
        preimage.extend_from_slice(branch[0].as_bytes());
        as_prefix.coinbase_prefix = CoinbasePrefix::Prefix(preimage.try_into().unwrap());
        let result = verify(&header, &as_prefix);
        assert!(
            matches!(result, Err(MergeMineError::NonCanonicalCoinbasePrefix(_))),
            "n={n}: {result:?}"
        );
    }
}

/// The proof of work cut off at every length, which cuts the coinbase proof, and every other field, at every byte.
#[test]
#[serial]
fn story_19_6_a_truncated_proof_is_refused_by_name_at_every_length() {
    let (header, _, data) = honest(MAX_TXS);
    let bytes = encode(&data);
    verify_for(&with_pow_bytes(&header, bytes.clone()), &chain_id()).expect("control");
    for len in 0..bytes.len() {
        let result = verify_for(&with_pow_bytes(&header, bytes[..len].to_vec()), &chain_id());
        assert!(
            matches!(result, Err(MergeMineError::DeserializeError(_))),
            "cut to {len} of {} bytes: {result:?}",
            bytes.len()
        );
    }

    // The coinbase merkle proof alone.
    let mut proof = Vec::new();
    data.coinbase_merkle_proof.serialize(&mut proof).unwrap();
    MerkleProof::deserialize(&mut proof.as_slice()).expect("control");
    for len in 0..proof.len() {
        // A cut varint is `UnexpectedEof`; a cut hash is the decoder's `InvalidData`.
        let error = MerkleProof::deserialize(&mut &proof[..len]).expect_err("a cut proof");
        assert!(
            matches!(error.kind(), std::io::ErrorKind::UnexpectedEof | std::io::ErrorKind::InvalidData),
            "proof cut to {len} bytes: {error}"
        );
    }
}

// ---- DW-875 ----------------------------------------------------------------------------------------------------------

#[test]
#[serial]
fn story_19_6_a_coinbase_branch_that_repeats_a_hash_is_refused() {
    for n in 2..=MAX_TXS {
        let (header, block, data) = honest(n);
        verify(&header, &data).expect("control");
        let coinbase = coinbase_hash(&block);
        let branch = data.coinbase_merkle_proof.branch().to_vec();

        // The CVE-2012-2459 shape: a node paired with itself.
        let mut with_itself = branch.clone();
        with_itself[0] = coinbase;
        assert_bad_root(
            &format!("n={n}: the leaf paired with itself"),
            verify(&header, &with_coinbase_proof(&data, &with_itself, 0)),
        );
        let mut doubled = branch.clone();
        doubled.push(*branch.last().unwrap());
        assert_bad_root(
            &format!("n={n}: the last sibling twice"),
            verify(&header, &with_coinbase_proof(&data, &doubled, 0)),
        );
        for level in 1..branch.len() {
            let mut repeated = branch.clone();
            repeated[level] = repeated[level - 1];
            assert_bad_root(
                &format!("n={n}: sibling {level} repeats the one below"),
                verify(&header, &with_coinbase_proof(&data, &repeated, 0)),
            );
        }
    }
}

/// Bitcoin's duplicated-last-transaction trick: Monero's tree never duplicates a leaf, so the longer list has another root, and a
/// proof built from it does not stand for the true root.
#[test]
#[serial]
fn story_19_6_a_duplicated_last_transaction_does_not_keep_the_root_and_its_proof_is_refused() {
    for n in 2..=MAX_TXS {
        let (header, block, data) = honest(n);
        verify(&header, &data).expect("control");
        let mut hashes = create_ordered_transaction_hashes_from_block(&block);
        hashes.push(*hashes.last().unwrap());
        assert_ne!(tree_hash(&hashes).unwrap(), data.merkle_root, "n={n}: the root changes");

        let proof = create_merkle_proof(&hashes, &hashes[0]).unwrap();
        let mut forged = data.clone();
        forged.coinbase_merkle_proof = proof;
        assert_bad_root(&format!("n={n}"), verify(&header, &forged));
    }
}

#[test]
#[serial]
fn story_19_6_a_coinbase_root_one_byte_off_is_refused() {
    for n in 1..=MAX_TXS {
        let (header, _, data) = honest(n);
        verify(&header, &data).expect("control");
        for index in 0..32 {
            let mut near_miss = data.clone();
            near_miss.merkle_root = flip_byte(&data.merkle_root, index);
            assert_bad_root(&format!("n={n} byte={index}"), verify(&header, &near_miss));
        }
    }
}

/// DW-875's last clause: the same for the aux-chain tree (`check_aux_chains`), for 2 to 17 chains: a repeated sibling, a branch one
/// node too long and one too short, and the proof of a leaf list whose last hash is duplicated.
#[test]
#[serial]
fn story_19_6_the_aux_chain_tree_refuses_a_repeated_hash_and_a_wrong_length() {
    const REFUSED: &str = "Aux chain merkle proof rejected";
    const PROOF_REASONS: [&str; 5] = [
        "branch length does not match the chain count",
        // `calculate_root_with_pos`'s own depth check: the path encodes a position whose branch length is not this one (seen at 7 chains).
        "does not match the length implied by the aux chain count",
        "bits set at or above the branch length",
        "the path bitmap encodes leaf position",
        "the proof reconstructs root",
    ];
    let fillers = real_tx_hashes(40);
    for chains in 2..=MAX_TXS {
        let count = u8::try_from(chains).unwrap();
        let header = tari_header(1);
        let hash = mm_hash(&header);
        let nonce = 7u32;
        let position = aux_hash_position(&chain_id(), nonce, count);
        // The other chains' leaves are real 32-byte hashes, distinct from AGC's.
        let mut leaves = fillers[20..20 + chains].to_vec();
        leaves[position as usize] = hash;
        let mut block = monero_block(3);
        insert_aux_chain_mr_and_info_into_block(&mut block, tree_hash(&leaves).unwrap().as_bytes(), count, nonce)
            .unwrap();
        assert!(MerkleTreeParameters::new(count, nonce).is_ok());
        let data = pow_data_for(&block, &leaves, &header);
        verify(&header, &data).unwrap_or_else(|e| panic!("chains={chains}: control: {e}"));

        let branch = data.aux_chain_merkle_proof.branch().to_vec();
        let path = data.aux_chain_merkle_proof.path();
        let with_aux = |forged: &[Hash], path: u32| {
            let mut data = data.clone();
            data.aux_chain_merkle_proof = wire_proof(forged, path);
            verify(&header, &data)
        };

        let mut with_itself = branch.clone();
        with_itself[0] = hash;
        assert_validation(
            &format!("chains={chains}: the leaf paired with itself"),
            with_aux(&with_itself, path),
            "reconstructs root",
        );
        for level in 1..branch.len() {
            let mut repeated = branch.clone();
            repeated[level] = repeated[level - 1];
            assert_validation(
                &format!("chains={chains}: sibling {level} repeats the one below"),
                with_aux(&repeated, path),
                "reconstructs root",
            );
        }
        let mut doubled = branch.clone();
        doubled.push(*branch.last().unwrap());
        assert_validation(
            &format!("chains={chains}: one too long"),
            with_aux(&doubled, path),
            "branch length does not match",
        );
        assert_validation(
            &format!("chains={chains}: one too short"),
            with_aux(&branch[..branch.len() - 1], path),
            "branch length does not match",
        );

        let mut duplicated = leaves.clone();
        duplicated.push(*leaves.last().unwrap());
        assert_ne!(tree_hash(&duplicated).unwrap(), tree_hash(&leaves).unwrap(), "chains={chains}");
        // `create_merkle_proof` finds a leaf by value: AGC's hash is in the list once, or twice when it is the last leaf.
        let forged = create_merkle_proof(&duplicated, &hash).unwrap();
        // Which check fires depends on where AGC's leaf sits: one of the proof's own five, never a tag or params refusal.
        match with_aux(forged.branch(), forged.path()) {
            Err(MergeMineError::ValidationError(message)) => assert!(
                message.starts_with(REFUSED) && PROOF_REASONS.iter().any(|reason| message.contains(reason)),
                "chains={chains}: the last leaf duplicated: refused for '{message}'"
            ),
            other => panic!("chains={chains}: the last leaf duplicated: {other:?}"),
        }
    }
}

// ---- the report's section 5 "no test" rows ---------------------------------------------------------------------------

/// Two tags, one of them good: refused whichever comes first. (The older duplicate-tag test offers two identical tags.)
#[test]
#[serial]
fn story_19_6_a_good_tag_followed_by_a_bad_one_is_refused() {
    let header = tari_header(1);
    let hash = mm_hash(&header);
    let bad = flip_byte(&hash, 0);
    let (_, one_tag, data) = honest(5);
    verify(&header, &data).expect("control: the good tag alone");

    for (what, bad_position) in [("good then bad", 1usize), ("bad then good", 0usize)] {
        let mut block = one_tag.clone();
        let mut extra = ExtraField::try_parse(&block.miner_tx.prefix.extra).unwrap();
        assert!(matches!(extra.0[0], SubField::MergeMining(_, root) if root == hash));
        extra.0.insert(bad_position, SubField::MergeMining(VarInt(0), bad));
        block.miner_tx.prefix.extra = extra.into();
        let parsed = ExtraField::try_parse(&block.miner_tx.prefix.extra).expect("both tags parse");
        assert_eq!(
            parsed.0.iter().filter(|f| matches!(f, SubField::MergeMining(_, _))).count(),
            2,
            "{what}"
        );
        // The coinbase proof and root are rebuilt over this coinbase, so the second tag is the only fault.
        let data = pow_data_for(&block, &[hash], &header);
        assert!(data.is_coinbase_valid_merkle_root(), "{what}");
        assert_validation(what, verify(&header, &data), "More than one merge mining tag found in coinbase");
    }
}

// ---- P2Pool's coinbase shape (SYNTHETIC) -----------------------------------------------------------------------------

/// **Synthetic, not a real P2Pool coinbase.** The committed sample holds each found block's output count (32 to 57); it holds no
/// whole coinbase (DW-1336). This builds a coinbase with each recorded count of 39-byte tagged-key outputs and takes it through
/// `from_header` and `verify_header` on a 17-transaction block. Its size is not compared with the sample's measured sizes.
#[test]
#[serial]
fn story_19_6_a_synthetic_coinbase_with_the_p2pool_samples_output_counts_goes_through_from_header() {
    let blocks: serde_json::Value = serde_json::from_str(FOUND_BLOCKS).unwrap();
    let counts: std::collections::BTreeSet<usize> = blocks
        .as_array()
        .unwrap()
        .iter()
        .map(|b| usize::try_from(b["window_outputs"].as_u64().unwrap()).unwrap())
        .collect();
    assert_eq!(counts.first(), Some(&32));
    assert_eq!(counts.last(), Some(&57));

    for outputs in counts {
        let header = tari_header(1);
        let hash = mm_hash(&header);
        let mut block = monero_block(MAX_TXS);
        block.miner_tx.prefix.outputs = (0..outputs)
            .map(|i| TxOut {
                // 2^32 is a five-byte VarInt (five bytes cover 2^28 up to 2^35 - 1).
                amount: VarInt(1 << 32),
                target: TxOutTarget::ToTaggedKey {
                    key: [u8::try_from(i).unwrap(); 32],
                    view_tag: 0x5a,
                },
            })
            .collect();
        insert_aux_chain_mr_and_info_into_block(&mut block, hash.as_bytes(), 1, 0).unwrap();
        let data = pow_data_for(&block, &[hash], &header);
        let wire = with_pow_bytes(&header, encode(&data));

        let decoded = MoneroPowData::from_header(&wire, &rules())
            .unwrap_or_else(|e| panic!("{outputs} outputs: from_header: {e}"));
        // One variant since Story 19.9: LocalNet, like every network, carries the derived prefix.
        let CoinbasePrefix::Prefix(prefix) = &decoded.coinbase_prefix;
        let mut expected = Vec::new();
        block.miner_tx.prefix.version.consensus_encode(&mut expected).unwrap();
        block.miner_tx.prefix.unlock_time.consensus_encode(&mut expected).unwrap();
        block.miner_tx.prefix.inputs.consensus_encode(&mut expected).unwrap();
        block.miner_tx.prefix.outputs.consensus_encode(&mut expected).unwrap();
        assert_eq!(&prefix[..], &expected[..], "{outputs} outputs");
        assert!(prefix.len() > outputs * 39, "{outputs} outputs: {} B", prefix.len());
        assert_eq!(encode(&decoded), encode(&data), "{outputs} outputs: round trip");
        verify_for(&wire, &chain_id()).unwrap_or_else(|e| panic!("{outputs} outputs: verify_header: {e}"));
    }
}

// ---- the checked transaction count -----------------------------------------------------------------------------------

/// `transaction_count` is a `u16`. A proof of 65,535 transactions is built (not verified here); 65,536 are refused by name instead of being written as 0.
#[test]
#[serial]
fn story_19_6_a_transaction_count_over_u16_is_refused_by_name_not_truncated() {
    let header = tari_header(1);
    let hash = mm_hash(&header);
    let mut block = monero_block(1);
    insert_aux_chain_mr_and_info_into_block(&mut block, hash.as_bytes(), 1, 0).unwrap();
    let filler = real_tx_hashes(1)[0];
    let build = |block: &monero::Block| {
        construct_monero_data(
            block.clone(),
            seed(),
            AuxChainHashes::try_from(vec![hash]).unwrap(),
            header.merge_mining_hash(),
            CoinbasePrefixMode::Derived,
        )
    };

    block.tx_hashes = vec![filler; usize::from(u16::MAX) - 1];
    assert_eq!(build(&block).expect("a proof of 65,535 transactions is built").transaction_count, u16::MAX);

    block.tx_hashes.push(filler);
    match build(&block) {
        Err(MergeMineError::SerializeError(message)) => {
            assert!(message.contains("65536 transactions"), "{message}")
        },
        other => panic!("65,536 transactions: expected SerializeError, got {other:?}"),
    }
}
