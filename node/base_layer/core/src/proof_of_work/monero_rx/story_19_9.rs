// Copyright 2026. The AggoraCoin Project
//
// Story 19.9 (D-834; packages C-6 and C-7 and finding F7 of the AGC-07 report; D-912): **what the freeze fixes is only
// what AGC runs.** Tari's legacy merge-mining paths (the lenient tag decoder, the legacy coinbase sponge, the shadow
// check, the non-binding branches) were unreachable on every AGC network (the three flags are true on every entry) and
// are deleted. This file holds:
//   * the VERDICT TABLE (T1): every merge-mining vector a shipped network can see, with today's verdict, error variant,
//     error text and ban classification, written BEFORE the deletion and checked unchanged after it;
//   * the guards (T5): the three flags are true on every entry of every network, and no deleted path can be reached;
//   * the slot check (T7): the audit's 32,640-pair check
//     (an internal security record (not published)) as a Rust test.
// The end-to-end replay tests and the version-17 and future-shape legs are in
// `chain_storage/agc_state/tests/story_19_9.rs`.
//
// `#[serial]` where a header is hashed: its hashes read the process-wide current network (as `story_19_6.rs`).
use borsh::BorshDeserialize;
use monero::{
    Hash,
    VarInt,
    blockdata::transaction::{ExtraField, SubField, TxIn, TxOut, TxOutTarget},
    consensus::Encodable,
};
use serial_test::serial;

use super::{
    CoinbasePrefix,
    CoinbasePrefixMode,
    MergeMineError,
    MoneroPowData,
    aux_hash_position,
    construct_monero_data,
    deserialize_monero_block_from_hex,
    insert_aux_chain_mr_and_info_into_block,
    merkle_tree::{MerkleProof, create_merkle_proof, expected_branch_len, tree_hash},
    story_19_6::{
        chain_id,
        encode,
        flip_byte,
        honest,
        mm_hash,
        monero_block,
        pow_data_for,
        rules,
        seed,
        tari_header,
        verify,
        verify_for,
        wire_proof,
        with_coinbase_proof,
        with_pow_bytes,
    },
};
use crate::common::AuxChainHashes;

// ---- T1: the verdict table
// -------------------------------------------------------------------------------------------------------

/// One vector's answer: accepted or refused, and for a refusal the error's variant, its text and its ban period.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Answer {
    verdict: &'static str,
    variant: String,
    text: String,
    ban: String,
}

/// The one fragment the deletion removes from a refusal's text (T3): the aux-chain check's context named the depth
/// binding flag (`, depth binding true`), which no longer exists. Stripped from the answer before it is compared, so
/// the table holds the text the code gives after the deletion and the run before it compares equal on every other byte.
const DELETED_CONTEXT_FRAGMENT: &str = ", depth binding true";

fn answer<T>(result: Result<T, MergeMineError>) -> Answer {
    match result {
        Ok(_) => Answer {
            verdict: "accept",
            variant: String::new(),
            text: String::new(),
            ban: String::new(),
        },
        Err(e) => {
            let debug = format!("{e:?}");
            let variant = debug.split(['(', ' ', '{']).next().unwrap_or_default().to_string();
            Answer {
                verdict: "refuse",
                variant,
                text: e.to_string().replace(DELETED_CONTEXT_FRAGMENT, ""),
                ban: e
                    .get_ban_reason()
                    .map_or_else(|| "none".to_string(), |b| format!("{:?}", b.ban_duration)),
            }
        },
    }
}

/// The honest one-transaction header with its coinbase prefix bytes replaced (the prefix is judged before the merkle
/// root).
fn with_prefix(bytes: Vec<u8>) -> Result<MoneroPowData, MergeMineError> {
    let (header, _, mut data) = honest(1);
    data.coinbase_prefix = CoinbasePrefix::Prefix(bytes.try_into().expect("within the prefix bound"));
    verify(&header, &data)
}

/// `version | unlock_time | inputs (one Gen) | ` and then `rest`, raw.
fn prefix_head_then(rest: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::new();
    VarInt(2).consensus_encode(&mut bytes).unwrap();
    VarInt(60).consensus_encode(&mut bytes).unwrap();
    vec![TxIn::Gen { height: VarInt(7) }]
        .consensus_encode(&mut bytes)
        .unwrap();
    bytes.extend_from_slice(rest);
    bytes
}

/// A well-formed prefix with `outputs`.
fn prefix_with_outputs(outputs: &[TxOut]) -> Vec<u8> {
    let mut rest = Vec::new();
    outputs.to_vec().consensus_encode(&mut rest).unwrap();
    prefix_head_then(&rest)
}

fn tagged_output() -> TxOut {
    TxOut {
        amount: VarInt(600_000_000_000),
        target: TxOutTarget::ToTaggedKey {
            key: [9u8; 32],
            view_tag: 0x5a,
        },
    }
}

/// A header over a Monero block whose coinbase extra carries the tag `params` committing to `root`, and whose aux proof
/// is AGC's leaf in `aux_leaves` (built by the miner's own `construct_monero_data`).
fn with_tag(params: VarInt, root: Hash, aux_leaves: &[Hash]) -> Result<MoneroPowData, MergeMineError> {
    let header = tari_header(1);
    let mut block = monero_block(1);
    let mut extra = ExtraField::try_parse(&block.miner_tx.prefix.extra).expect("the template's extra parses");
    extra.0.insert(0, SubField::MergeMining(params, root));
    block.miner_tx.prefix.extra = extra.into();
    verify(&header, &pow_data_for(&block, aux_leaves, &header))
}

/// The aux nonce under which a two-chain tag puts AGC (the verifier's `chain_id()`) at `slot`.
fn nonce_for_slot(slot: u32) -> u32 {
    (0u32..100_000)
        .find(|n| aux_hash_position(&chain_id(), *n, 2) == slot)
        .expect("a nonce for either slot")
}

/// Every merge-mining vector a shipped network can see, named. The verifier is `verify_header` at LocalNet's rules (the
/// three flags true, the derived coinbase format); the last rows are the miner's own constructors, which a shipped
/// network's miner calls.
fn vectors() -> Vec<(&'static str, Answer)> {
    let mut v: Vec<(&'static str, Answer)> = Vec::new();
    let header = tari_header(1);
    let hash = mm_hash(&header);
    let filler = Hash::from_slice(&[0x5a; 32]);

    // Accepted.
    let (h1, _, d1) = honest(1);
    v.push(("honest, one transaction", answer(verify(&h1, &d1))));
    let (h17, _, d17) = honest(17);
    v.push(("honest, seventeen transactions", answer(verify(&h17, &d17))));
    let mut v17 = d1.clone();
    v17.header.major_version = VarInt(17);
    v.push((
        "honest, Monero major version 17 (no entry names a number)",
        answer(verify(&h1, &v17)),
    ));
    v.push((
        "a well-formed prefix of two tagged-key outputs that is not the coinbase's (refused at the coinbase merkle \
         root)",
        answer(with_prefix(prefix_with_outputs(&[tagged_output(), tagged_output()]))),
    ));
    {
        let nonce = nonce_for_slot(0);
        let leaves = [hash, filler];
        let root = create_merkle_proof(&leaves, &hash).unwrap().calculate_root(&hash);
        let mut block = monero_block(1);
        insert_aux_chain_mr_and_info_into_block(&mut block, root.as_bytes(), 2, nonce).unwrap();
        v.push((
            "two-chain tag, AGC at its slot",
            answer(verify(&header, &pow_data_for(&block, &leaves, &header))),
        ));
    }

    // The coinbase proof (story_19_6's refusals).
    let (h5, _, d5) = honest(5);
    let branch = d5.coinbase_merkle_proof.branch().to_vec();
    let mut forged = branch.clone();
    forged[0] = flip_byte(&forged[0], 0);
    v.push((
        "coinbase branch, a sibling one byte off",
        answer(verify(&h5, &with_coinbase_proof(&d5, &forged, 0))),
    ));
    v.push((
        "coinbase path, bit 31 set",
        answer(verify(&h5, &with_coinbase_proof(&d5, &branch, 1 << 31))),
    ));
    v.push((
        "coinbase path, bit 0 set",
        answer(verify(&h5, &with_coinbase_proof(&d5, &branch, 1))),
    ));
    v.push((
        "coinbase branch, one node short",
        answer(verify(&h5, &with_coinbase_proof(&d5, &branch[..branch.len() - 1], 0))),
    ));
    let mut long = branch.clone();
    long.push(filler);
    v.push((
        "coinbase branch, one node long",
        answer(verify(&h5, &with_coinbase_proof(&d5, &long, 0))),
    ));
    let mut off_root = d5.clone();
    off_root.merkle_root = flip_byte(&off_root.merkle_root, 31);
    v.push(("coinbase merkle root, one byte off", answer(verify(&h5, &off_root))));

    // The merge-mining tag and the aux-chain proof.
    {
        let block = monero_block(1);
        v.push((
            "no merge-mining tag",
            answer(verify(&header, &pow_data_for(&block, &[hash], &header))),
        ));
    }
    {
        let (_, mut block, _) = honest(1);
        let mut extra = ExtraField::try_parse(&block.miner_tx.prefix.extra).unwrap();
        extra.0.insert(1, SubField::MergeMining(VarInt(0), flip_byte(&hash, 0)));
        block.miner_tx.prefix.extra = extra.into();
        v.push((
            "two merge-mining tags",
            answer(verify(&header, &pow_data_for(&block, &[hash], &header))),
        ));
    }
    v.push((
        "one-chain tag committing to another root",
        answer(with_tag(VarInt(0), flip_byte(&hash, 0), &[hash])),
    ));
    let mut nonempty = d1.clone();
    nonempty.aux_chain_merkle_proof = wire_proof(&[filler], 0);
    v.push(("one-chain tag, a non-empty aux branch", answer(verify(&h1, &nonempty))));
    {
        // Right slot, right root, wrong branch length: a one-chain tag committing to the root that a one-node branch
        // reconstructs from AGC's hash. Only the depth binding (the branch-length check) refuses it.
        let forged = wire_proof(&[filler], 0);
        let root = forged.calculate_root(&hash);
        let mut block = monero_block(1);
        insert_aux_chain_mr_and_info_into_block(&mut block, root.as_bytes(), 1, 0).unwrap();
        let mut data = pow_data_for(&block, &[hash], &header);
        data.aux_chain_merkle_proof = forged;
        v.push((
            "one-chain tag committing to a one-node branch's root (only the depth binding refuses)",
            answer(verify(&header, &data)),
        ));
    }
    let mut unread = d1.clone();
    unread.aux_chain_merkle_proof = wire_proof(&[], 1 << 31);
    v.push(("one-chain tag, an unread aux path bit", answer(verify(&h1, &unread))));
    {
        let nonce = nonce_for_slot(1);
        let leaves = [hash, filler];
        let root = create_merkle_proof(&leaves, &hash).unwrap().calculate_root(&hash);
        let mut block = monero_block(1);
        insert_aux_chain_mr_and_info_into_block(&mut block, root.as_bytes(), 2, nonce).unwrap();
        v.push((
            "two-chain tag, AGC's leaf at the other chain's slot",
            answer(verify(&header, &pow_data_for(&block, &leaves, &header))),
        ));
        let data = pow_data_for(&block, &leaves, &header);
        let mut too_long = data.clone();
        too_long.aux_chain_merkle_proof = wire_proof(&[filler, filler], data.aux_chain_merkle_proof.path());
        v.push((
            "two-chain tag, an aux branch one node long",
            answer(verify(&header, &too_long)),
        ));
    }
    {
        // Two chains, nonce 0, in a count field one bit wider than the canonical one (`size = 1, raw = 0b01`; canonical
        // is 8).
        let leaves = [hash, filler];
        let root = create_merkle_proof(&leaves, &hash).unwrap().calculate_root(&hash);
        v.push((
            "tag parameters in a non-canonical width",
            answer(with_tag(VarInt(9), root, &leaves)),
        ));
        v.push((
            "tag parameters declaring 256 chains",
            answer(with_tag(VarInt(0b111 | (0xff << 3)), root, &leaves)),
        ));
    }

    // The pow data's own encoding.
    let honest_bytes = encode(&d1);
    v.push((
        "one byte left over after the pow data",
        answer(verify_for(
            &with_pow_bytes(&h1, [honest_bytes.clone(), vec![0]].concat()),
            &chain_id(),
        )),
    ));
    v.push((
        "pow data of two bytes",
        answer(verify_for(&with_pow_bytes(&h1, vec![1, 2]), &chain_id())),
    ));
    v.push((
        "pow data cut in the coinbase prefix",
        answer(verify_for(
            &with_pow_bytes(&h1, honest_bytes[..120].to_vec()),
            &chain_id(),
        )),
    ));
    let mut respelled = honest_bytes.clone();
    respelled.pop();
    respelled.extend_from_slice(&[0x80, 0x00]);
    v.push((
        "the aux path bitmap's zero spelled in two varint groups",
        answer(verify_for(&with_pow_bytes(&h1, respelled), &chain_id())),
    ));
    let cap = rules().consensus_constants(1).max_extra_field_size();
    let mut big_extra = d1.clone();
    big_extra.coinbase_tx_extra.0.resize(cap + 1, 0);
    v.push((
        "the coinbase extra one byte over the cap",
        answer(verify(&h1, &big_extra)),
    ));

    // The coinbase prefix (the self-delimiting check, and D-912's unknown output tag).
    let mut trailing = prefix_with_outputs(&[tagged_output()]);
    trailing.push(0);
    v.push(("prefix: a byte after a complete prefix", answer(with_prefix(trailing))));
    v.push((
        "prefix: two inputs",
        answer(with_prefix({
            let mut b = Vec::new();
            VarInt(2).consensus_encode(&mut b).unwrap();
            VarInt(60).consensus_encode(&mut b).unwrap();
            vec![TxIn::Gen { height: VarInt(7) }, TxIn::Gen { height: VarInt(8) }]
                .consensus_encode(&mut b)
                .unwrap();
            Vec::<TxOut>::new().consensus_encode(&mut b).unwrap();
            b
        })),
    ));
    v.push((
        "prefix: a ToKey input",
        answer(with_prefix(vec![0x02, 0x00, 0x01, 0x02, 0x00, 0x80, 0x80, 0x80, 0x02])),
    ));
    v.push((
        "prefix: an output count over the bytes left",
        answer(with_prefix(prefix_head_then(&[0x80, 0x80, 0x80, 0x02]))),
    ));
    v.push((
        "prefix: an output with target tag 0x04",
        answer(with_prefix(prefix_head_then(
            &[[0x01, 0x00, 0x04].as_slice(), &[9u8; 33]].concat(),
        ))),
    ));
    v.push((
        "prefix: an output with target tag 0x00",
        answer(with_prefix(prefix_head_then(
            &[[0x01, 0x00, 0x00].as_slice(), &[9u8; 32]].concat(),
        ))),
    ));
    v.push((
        "prefix: an output with target tag 0xff",
        answer(with_prefix(prefix_head_then(&[0x01, 0x00, 0xff]))),
    ));
    v.push((
        "prefix: an output's key cut short",
        answer(with_prefix(prefix_head_then(
            &[[0x01, 0x00, 0x02].as_slice(), &[9u8; 10]].concat(),
        ))),
    ));
    v.push((
        "prefix: an output with no tag",
        answer(with_prefix(prefix_head_then(&[0x01, 0x00]))),
    ));
    v.push((
        "prefix: an output amount varint cut short",
        answer(with_prefix(prefix_head_then(&[0x01, 0x80]))),
    ));
    v.push((
        "prefix: the version in a non-minimal varint",
        answer(with_prefix(
            [[0x82u8, 0x00].as_slice(), &prefix_with_outputs(&[])[1..]].concat(),
        )),
    ));
    v.push(("prefix: empty", answer(with_prefix(Vec::new()))));

    // The miner's own constructors.
    {
        let mut block = monero_block(1);
        block.miner_tx.prefix.outputs = (0..2_000).map(|_| tagged_output()).collect();
        let built = construct_monero_data(
            block,
            seed(),
            AuxChainHashes::try_from(vec![hash]).unwrap(),
            header.merge_mining_hash(),
            CoinbasePrefixMode::for_height(&rules(), 1),
        );
        v.push(("construct: a coinbase prefix over the bound", answer(built)));
    }
    {
        let mut block = monero_block(1);
        v.push((
            "construct: a tag declaring zero chains",
            answer(insert_aux_chain_mr_and_info_into_block(
                &mut block,
                hash.as_bytes(),
                0,
                0,
            )),
        ));
        v.push((
            "construct: a Monero block that is not hex",
            answer(deserialize_monero_block_from_hex("zz")),
        ));
    }
    v
}

/// The recorded answers (T1), written from the code BEFORE the deletion (Story 19.9 at `2a37b782` with D-912's unknown-tag variant, the
/// one rule change this story makes, already in) and unchanged after it. `(vector, verdict, variant, text, ban)`.
#[rustfmt::skip]
const TABLE: &[(&str, &str, &str, &str, &str)] = &[
    ("honest, one transaction", "accept", "", "", ""),
    ("honest, seventeen transactions", "accept", "", "", ""),
    ("honest, Monero major version 17 (no entry names a number)", "accept", "", "", ""),
    ("a well-formed prefix of two tagged-key outputs that is not the coinbase's (refused at the coinbase merkle root)", "refuse", "InvalidMerkleRoot", "Monero PoW data did not contain a valid merkle root", "Long"),
    ("two-chain tag, AGC at its slot", "accept", "", "", ""),
    ("coinbase branch, a sibling one byte off", "refuse", "InvalidMerkleRoot", "Monero PoW data did not contain a valid merkle root", "Long"),
    ("coinbase path, bit 31 set", "refuse", "InvalidMerkleRoot", "Monero PoW data did not contain a valid merkle root", "Long"),
    ("coinbase path, bit 0 set", "refuse", "InvalidMerkleRoot", "Monero PoW data did not contain a valid merkle root", "Long"),
    ("coinbase branch, one node short", "refuse", "InvalidMerkleRoot", "Monero PoW data did not contain a valid merkle root", "Long"),
    ("coinbase branch, one node long", "refuse", "InvalidMerkleRoot", "Monero PoW data did not contain a valid merkle root", "Long"),
    ("coinbase merkle root, one byte off", "refuse", "InvalidMerkleRoot", "Monero PoW data did not contain a valid merkle root", "Long"),
    ("no merge-mining tag", "refuse", "ValidationError", "Validation error: Expected merge mining tag was not found in Monero coinbase transaction", "Long"),
    ("two merge-mining tags", "refuse", "ValidationError", "Validation error: More than one merge mining tag found in coinbase", "Long"),
    ("one-chain tag committing to another root", "refuse", "ValidationError", "Validation error: Aux chain merkle proof rejected: the proof reconstructs root 0xbe25…5e87 but the merge mining tag commits to 0xbf25…5e87; tari hash be2578a14ca743f8ca6b0199de897f5ab6cac65d2dbca1cd418f7ed96d235e87, height 1, chains 1, aux nonce 0, expected position 0, branch length 0 (expected 0), path bitmap 0x00000000", "Long"),
    ("one-chain tag, a non-empty aux branch", "refuse", "ValidationError", "Validation error: Aux chain merkle proof rejected: branch length does not match the chain count; tari hash be2578a14ca743f8ca6b0199de897f5ab6cac65d2dbca1cd418f7ed96d235e87, height 1, chains 1, aux nonce 0, expected position 0, branch length 1 (expected 0), path bitmap 0x00000000", "Long"),
    // Added after review (Story 19.9): recorded on the post-deletion build, so it carries no deleted context fragment.
    ("one-chain tag committing to a one-node branch's root (only the depth binding refuses)", "refuse", "ValidationError", "Validation error: Aux chain merkle proof rejected: branch length does not match the chain count; tari hash be2578a14ca743f8ca6b0199de897f5ab6cac65d2dbca1cd418f7ed96d235e87, height 1, chains 1, aux nonce 0, expected position 0, branch length 1 (expected 0), path bitmap 0x00000000", "Long"),
    ("one-chain tag, an unread aux path bit", "refuse", "ValidationError", "Validation error: Aux chain merkle proof rejected: Validation error: Aux chain merkle proof path bitmap (0x80000000) has bits set at or above the branch length (0) implied by the aux chain count (1) at position 0; those bits are never read, so they are pure block hash malleability; tari hash be2578a14ca743f8ca6b0199de897f5ab6cac65d2dbca1cd418f7ed96d235e87, height 1, chains 1, aux nonce 0, expected position 0, branch length 0 (expected 0), path bitmap 0x80000000", "Long"),
    ("two-chain tag, AGC's leaf at the other chain's slot", "refuse", "ValidationError", "Validation error: Aux chain merkle proof rejected: the path bitmap encodes leaf position 0, but this chain is assigned position 1; tari hash be2578a14ca743f8ca6b0199de897f5ab6cac65d2dbca1cd418f7ed96d235e87, height 1, chains 2, aux nonce 3, expected position 1, branch length 1 (expected 1), path bitmap 0x00000000", "Long"),
    ("two-chain tag, an aux branch one node long", "refuse", "ValidationError", "Validation error: Aux chain merkle proof rejected: branch length does not match the chain count; tari hash be2578a14ca743f8ca6b0199de897f5ab6cac65d2dbca1cd418f7ed96d235e87, height 1, chains 2, aux nonce 3, expected position 1, branch length 2 (expected 1), path bitmap 0x00000000", "Long"),
    ("tag parameters in a non-canonical width", "refuse", "MerkleTreeParamsError", "Merkle Tree Parameters error: Merge mining parameters 9 are not a canonical encoding; the parameters they decode to encode to 8", "none"),
    ("tag parameters declaring 256 chains", "refuse", "MerkleTreeParamsError", "Merkle Tree Parameters error: Encoded aux chain count is 256, which exceeds the maximum of 255", "none"),
    ("one byte left over after the pow data", "refuse", "DeserializeError", "Error deserializing Monero data: 1 bytes leftover after deserialize", "Long"),
    ("pow data of two bytes", "refuse", "DeserializeError", "Error deserializing Monero data: Custom { kind: InvalidData, error: \"IO error: failed to fill whole buffer\" } (expected the coinbase transaction prefix format at height 1)", "Long"),
    ("pow data cut in the coinbase prefix", "refuse", "DeserializeError", "Error deserializing Monero data: Custom { kind: InvalidData, error: \"Unexpected length of input\" } (expected the coinbase transaction prefix format at height 1)", "Long"),
    ("the aux path bitmap's zero spelled in two varint groups", "refuse", "SerializedPowDataDoesNotMatch", "Serialized POWData does not match provided data: Serialized pow data does not match original pow data", "Long"),
    ("the coinbase extra one byte over the cap", "refuse", "DeserializeError", "Error deserializing Monero data: Extra size(201) is larger than allowed 200 bytes", "Long"),
    ("prefix: a byte after a complete prefix", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: a complete coinbase prefix ends after 46 bytes but 47 bytes were supplied", "Long"),
    ("prefix: two inputs", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: a Monero coinbase has exactly one input, but 2 were encoded", "Long"),
    ("prefix: a ToKey input", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: a Monero coinbase's only input must be a `Gen` input (tag 0xff), but the tag was 0x02", "Long"),
    ("prefix: an output count over the bytes left", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: outputs: a count of 4194304 cannot fit in the 0 bytes that are left", "Long"),
    ("prefix: an output with target tag 0x04", "refuse", "UnknownOutputTargetTag", "Monero coinbase output target tag is not one this release decodes: output 0 of 1 has target tag 0x04; this release decodes only 0x02 (ToKey) and 0x03 (ToTaggedKey)", "none"),
    ("prefix: an output with target tag 0x00", "refuse", "UnknownOutputTargetTag", "Monero coinbase output target tag is not one this release decodes: output 0 of 1 has target tag 0x00; this release decodes only 0x02 (ToKey) and 0x03 (ToTaggedKey)", "none"),
    ("prefix: an output with target tag 0xff", "refuse", "UnknownOutputTargetTag", "Monero coinbase output target tag is not one this release decodes: output 0 of 1 has target tag 0xff; this release decodes only 0x02 (ToKey) and 0x03 (ToTaggedKey)", "none"),
    ("prefix: an output's key cut short", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: outputs: IO error: failed to fill whole buffer", "Long"),
    ("prefix: an output with no tag", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: outputs: IO error: failed to fill whole buffer", "Long"),
    ("prefix: an output amount varint cut short", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: outputs: IO error: failed to fill whole buffer", "Long"),
    ("prefix: the version in a non-minimal varint", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: version: Parsing error: VarInt has a zero in a position other than the first. This is not the shortest encoding.", "Long"),
    ("prefix: empty", "refuse", "NonCanonicalCoinbasePrefix", "Monero coinbase transaction prefix is not a canonical, self-delimiting coinbase prefix: version: IO error: failed to fill whole buffer", "Long"),
    ("construct: a coinbase prefix over the bound", "refuse", "CoinbasePrefixTooLarge", "Monero coinbase transaction prefix is 80011 bytes, which is more than the 44052 bytes allowed", "Long"),
    ("construct: a tag declaring zero chains", "refuse", "ZeroAuxChains", "Cannot mine with 0 aux chains", "none"),
    ("construct: a Monero block that is not hex", "refuse", "HexError", "Hex conversion error: Invalid hex representation for the target type", "Long"),
];

/// ⭐ T1 (Boundaries: "deletion means the verdict does not change"). Lets through: a deletion that changes an accept
/// into a refusal or back, the variant or the text of a refusal, or a ban classification, on any vector a shipped
/// network can see.
#[test]
#[serial]
fn story_19_9_every_proof_of_work_vector_gives_the_same_verdict_and_error_after_the_deletion() {
    let got = vectors();
    let rendered: Vec<String> = got
        .iter()
        .map(|(name, a)| {
            format!(
                "    ({name:?}, {:?}, {:?}, {:?}, {:?}),",
                a.verdict, a.variant, a.text, a.ban
            )
        })
        .collect();
    let table: Vec<(&str, Answer)> = TABLE
        .iter()
        .map(|(name, verdict, variant, text, ban)| {
            (*name, Answer {
                verdict,
                variant: variant.to_string(),
                text: text.to_string(),
                ban: ban.to_string(),
            })
        })
        .collect();
    assert_eq!(
        got.len(),
        table.len(),
        "the table has one row per vector; today's answers:\n{}",
        rendered.join("\n")
    );
    for ((name, a), (row, expected)) in got.iter().zip(table.iter()) {
        assert_eq!(name, row, "the vectors are in the table's order");
        assert_eq!(
            a,
            expected,
            "{name}: the verdict, variant, text or ban moved; today's answers:\n{}",
            rendered.join("\n")
        );
    }
    // The acceptance of T1: a row for every variant a shipped network can reach.
    let variants: std::collections::BTreeSet<&str> = TABLE.iter().map(|r| r.2).filter(|v| !v.is_empty()).collect();
    for needed in [
        "DeserializeError",
        "SerializedPowDataDoesNotMatch",
        "ValidationError",
        "InvalidMerkleRoot",
        "NonCanonicalCoinbasePrefix",
        "UnknownOutputTargetTag",
        "MerkleTreeParamsError",
        "CoinbasePrefixTooLarge",
        "ZeroAuxChains",
        "HexError",
    ] {
        assert!(variants.contains(needed), "no row for {needed}");
    }
    // D-912, both halves: an unknown output TAG is no ban; a malformed prefix stays a Long ban.
    let ban_of = |name: &str| TABLE.iter().find(|r| r.0 == name).map(|r| r.4).expect(name);
    assert_eq!(ban_of("prefix: an output with target tag 0x04"), "none");
    assert_eq!(ban_of("prefix: an output amount varint cut short"), "Long");
}

// ---- T5: the guards
// --------------------------------------------------------------------------------------------------------------

/// Every constants entry a shipped network (and the test-only seventh-list LocalNet schedule) builds.
fn every_shipped_entry() -> Vec<(String, tari_transaction_components::consensus::ConsensusConstants)> {
    use tari_common::configuration::Network;
    use tari_transaction_components::consensus::NetworkConsensus;
    let mut entries = Vec::new();
    for network in [Network::LocalNet, Network::TestNet, Network::MainNet] {
        for (i, c) in NetworkConsensus::from(network)
            .create_consensus_constants()
            .into_iter()
            .enumerate()
        {
            entries.push((format!("{network} entry {i}"), c));
        }
    }
    #[cfg(feature = "test-list7")]
    for (i, c) in tari_transaction_components::consensus::ConsensusConstants::localnet_with_test_list7(4)
        .into_iter()
        .enumerate()
    {
        entries.push((format!("LocalNet with the seventh list, entry {i}"), c));
    }
    entries
}

/// ⭐ T5 (D-912 reading A). Lets through: an entry of any network on which one of the three GHSA-3qmx-q9pv-f3m4 flags
/// is false. The flags stay in the constants, the genesis manifest and the register; no branch reads them any more, so
/// a false flag would silently mean nothing. This pins that none is false and that the coinbase format every entry gets
/// is the derived one.
#[test]
fn story_19_9_the_three_flags_are_true_on_every_entry_of_every_network() {
    let entries = every_shipped_entry();
    assert!(entries.len() >= 3, "every network has at least one entry");
    for (name, c) in &entries {
        assert!(
            c.aux_chain_merkle_proof_depth_binding(),
            "{name}: aux_chain_merkle_proof_depth_binding is false"
        );
        assert!(
            c.strict_merkle_tree_parameter_decoding(),
            "{name}: strict_merkle_tree_parameter_decoding is false"
        );
        assert!(
            c.derive_monero_coinbase_hasher(),
            "{name}: derive_monero_coinbase_hasher is false"
        );
        assert_eq!(
            CoinbasePrefixMode::for_constants(c),
            CoinbasePrefixMode::Derived,
            "{name}"
        );
    }
}

/// ⭐ T5. Lets through: a deleted path coming back (Tari's legacy coinbase sponge and its mode, the lenient tag
/// decoder, the shadow check, the non-binding branch of the aux-chain walk, the three builder setters, the
/// degenerate-sponge error). Read from the source, so a restored arm fails here even before a vector reaches it; the
/// vectors that would reach it are the verdict table's.
#[test]
fn story_19_9_no_shipped_network_can_reach_a_path_that_was_deleted() {
    let sources: [(&str, &str, &[&str]); 6] = [
        ("pow_data.rs", include_str!("pow_data.rs"), &[
            "CoinbasePrefixMode::Legacy",
            "CoinbasePrefix::Legacy",
            "    Legacy(",
            "    Legacy,",
            "fn check_legacy_sponge_parameters",
            "fn legacy_sponge_params",
            "KECCAK_SERIALIZED_LEN",
        ]),
        ("helpers.rs", include_str!("helpers.rs"), &[
            "CoinbasePrefixMode::Legacy =>",
            "fn shadow_check_merkle_tree_params",
            "shadow_candidate",
            "enforce_depth_binding",
            "strict_merkle_tree_params",
            "from_varint_legacy",
        ]),
        ("merkle_tree.rs", include_str!("merkle_tree.rs"), &[
            "enforce_depth_binding",
        ]),
        (
            "merkle_tree_parameters.rs",
            include_str!("merkle_tree_parameters.rs"),
            &["fn from_varint_legacy", "fn get_aux_chain_count_legacy"],
        ),
        ("error.rs", include_str!("error.rs"), &[
            "DegenerateLegacyCoinbaseHasher",
        ]),
        (
            "consensus_constants.rs",
            include_str!("../../../../transaction_components/src/consensus/consensus_constants.rs"),
            &[
                "fn with_derive_monero_coinbase_hasher",
                "fn with_strict_merkle_tree_parameter_decoding",
                "fn with_aux_chain_merkle_proof_depth_binding",
            ],
        ),
    ];
    for (file, src, gone) in sources {
        for needle in gone {
            assert!(
                !src.contains(needle),
                "{file} carries `{needle}` again: a deleted merge-mining path is back"
            );
        }
    }
    // And the one variant the mode has is the one every entry gets (the arm a restored `Legacy` would need is a compile
    // error today).
    match CoinbasePrefixMode::for_constants(&every_shipped_entry()[0].1) {
        CoinbasePrefixMode::Derived => {},
    }
}

// ---- T7: every aux chain count and slot
// ------------------------------------------------------------------------------------------

/// A proof as a peer writes it on the wire (`branch.len()` varint, the hashes, the path bitmap varint), decoded by the
/// node's own decoder.
fn wire_merkle_proof(branch_len: usize, path_bitmap: u32) -> MerkleProof {
    let mut bytes = Vec::with_capacity(1 + 32 * branch_len + 5);
    VarInt(branch_len as u64).consensus_encode(&mut bytes).unwrap();
    for i in 0..branch_len {
        bytes.extend_from_slice(&[u8::try_from(i).unwrap_or(0xff); 32]);
    }
    VarInt(u64::from(path_bitmap)).consensus_encode(&mut bytes).unwrap();
    MerkleProof::deserialize(&mut bytes.as_slice()).expect("a short branch decodes")
}

/// ⭐ T7 (the audit's `aux_slots.py`, as a Rust test). For every aux chain count `n` in 1..=255 and every slot `p < n`
/// (32,640 pairs): with `E` the branch length an honest proof for `p` has, exactly ONE path bitmap of the `2^(E+1)`
/// that fit `E + 1` bits is accepted for slot `p` by the verifier's own shape rule (`checked_position`, the half of
/// `calculate_root_with_pos` that hashes nothing); a branch of length `E - 1` or `E + 1` with that bitmap is refused;
/// and the proof `create_merkle_proof` builds over a real tree of `n` leaves has exactly that length and bitmap, lands
/// on slot `p` and walks to the tree's root. Lets through: a count or slot with a second accepted proof shape (one
/// Monero solution backing two Tari headers), or none (an honest miner's proof refused).
#[test]
fn story_19_9_every_aux_chain_count_and_slot_has_exactly_one_accepted_branch() {
    let leaves: Vec<Hash> = (0u32..255)
        .map(|i| {
            let mut b = [0u8; 32];
            b[..4].copy_from_slice(&i.to_le_bytes());
            b[31] = 0xa5;
            Hash::from_slice(&b)
        })
        .collect();
    let mut total = 0u32;
    let mut bad: Vec<String> = Vec::new();
    for n in 1u8..=255 {
        let tree = &leaves[..usize::from(n)];
        let root = tree_hash(tree).expect("a tree of up to 255 leaves hashes");
        for p in 0..u32::from(n) {
            total += 1;
            let e = expected_branch_len(n, p);
            let accepted: Vec<u32> = (0u32..(1u32 << (e + 1)))
                .filter(|b| wire_merkle_proof(e, *b).checked_position(n).ok() == Some(p))
                .collect();
            let [bitmap] = accepted[..] else {
                bad.push(format!(
                    "n={n} p={p}: {} bitmaps of {} bits accepted for this slot",
                    accepted.len(),
                    e + 1
                ));
                continue;
            };
            for wrong in [e.checked_sub(1), Some(e + 1)].into_iter().flatten() {
                if wire_merkle_proof(wrong, bitmap).checked_position(n).is_ok() {
                    bad.push(format!("n={n} p={p}: a branch of length {wrong} (honest {e}) accepted"));
                }
            }
            let leaf = tree[p as usize];
            let Some(proof) = create_merkle_proof(tree, &leaf) else {
                bad.push(format!("n={n} p={p}: create_merkle_proof built nothing"));
                continue;
            };
            if proof.branch().len() != e || proof.path() != bitmap {
                bad.push(format!(
                    "n={n} p={p}: the real tree's proof is ({}, {:#x}), the one accepted shape is ({e}, {bitmap:#x})",
                    proof.branch().len(),
                    proof.path()
                ));
            }
            match proof.calculate_root_with_pos(&leaf, n) {
                Ok((r, pos)) if r == root && pos == p => {},
                other => bad.push(format!("n={n} p={p}: the real tree's proof walked to {other:?}")),
            }
        }
    }
    assert!(
        total == 32_640 && bad.is_empty(),
        "total {total} (32640 expected), bad {}: {:?}",
        bad.len(),
        bad.iter().take(20).collect::<Vec<_>>()
    );
}
