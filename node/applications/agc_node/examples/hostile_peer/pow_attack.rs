// Copyright 2026. The AggoraCoin Project
//
// Story 19.19 (D-834, DW-1123, DW-1124): **the bytes of the two proof-of-work attacks Story 18.10 left unbuilt.** Both are headers served over the real
// `t/agcsync/1` wire by the serve mode (`serve.rs`) in place of copies of the donor's. Neither is a block a real miner could have made, and neither is
// made by a different encoder than a real miner's: the headers go through the node's own `agc_node::miner_pow` (the Monero half of `agc_miner`) and the
// node's own header conversions. What is HAND-BUILT is only the one thing a real miner never writes.
//
//   H4 (DR-8, DW-1123)  `fresh_key_headers`: a chain of headers above the fork, each naming a DIFFERENT RandomX key. A real miner chooses its key
//                       from Monero's seed rotation (one new key in 2,048 blocks); here the key is a parameter of `MoneroTemplate`, which `agc_miner`
//                       fixes. The merge-mining hash binds every header field but the proof of work, so a header's key can be changed with the
//                       merge-mining tag, the coinbase and the aux proof all rebuilt for it, and each header carries the hash of the one before it.
//                       LocalNet's difficulty is 1, so no hash has to be solved: these headers are valid, which is the point (D-905: a miner may
//                       churn keys; the cost is what the node's budget bounds, not a rule).
//   H5 (DR-14, DW-1124) `oversized_extra_header`: ONE header whose Monero coinbase extra field is written by hand, byte by byte: a sub-field tag, a
//                       varint length that claims far more than the field holds, and 20 bytes. The Monero block's own encoders never write such a
//                       field. The coinbase merkle root is recomputed over it, so the field reaches the node's parser as an otherwise ordinary header.
//                       It carries NO merge-mining tag (the tag is inserted at the FRONT of a parseable field, and the claim swallows everything after
//                       it), so the node's refusal is "the tag was not found" and what is measured is what the parser reserved on the way.
//
// Nothing here touches a node. Every address rule of the tool applies to the identities that serve these headers.
use agc_node::miner_pow::{build_pow, build_pow_data, encode_pow_data, MoneroTemplate};
use monero::blockdata::transaction::RawExtraField;
use sha2::{Digest, Sha256};
use tari_common::configuration::Network;
use tari_common_types::types::FixedHash;
use tari_core::{blocks::agc_block::AgcBlockHeader, consensus::BaseNodeConsensusManager, proof_of_work::monero_rx, proto};
use tari_transaction_components::tari_proof_of_work::{PowAlgorithm, PowData, ProofOfWork};

const NETWORK: Network = Network::LocalNet;

/// What the forged headers are: `(the message the target is sent, its hash)`.
pub type Forged = Vec<(proto::core::AgcBlockHeader, Vec<u8>)>;

/// The label the H4 keys are derived under. A key is a 32-byte seed (64 hex characters, the shape of Monero's seed hash).
pub const KEY_LABEL: &[u8] = b"agc-story-19-19-h4-randomx-key";

/// The one sub-field tag H5 writes: `Nonce` (0x02), a length and that many bytes.
pub const OVERSIZED_TAG: u8 = 0x02;

/// The bytes after the length: far fewer than the length claims.
pub const OVERSIZED_FILLER: [u8; 20] = [7u8; 20];

/// **The length H5 claims.** Monero's varint is seven bits a byte, least significant first.
///
/// * `Reserve32Mib`: `0x80 0x80 0x80 0x10` is 2^25 = 33,554,432, exactly the 32 MiB ceiling the `monero` crate puts on a vector (`MAX_VEC_MEM_ALLOC_SIZE`).
///   A claim the ceiling lets through, so a decoder that reserves the claim before it reads reserves 32 MiB: the DR-14 reservation. Four bytes.
/// * `FiveByte`: `0x80 0x80 0x80 0x80 0x10` is 2^32. The five-byte form the audit and Story 18.12's test name. It is over the ceiling, so the
///   crate refuses it before reserving anything and a build with the bound removed behaves the same: it can NEVER be red, which is why it is not the default.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Claim {
    #[value(name = "reserve-32-mib")]
    Reserve32Mib,
    FiveByte,
}

impl Claim {
    pub fn varint(self) -> &'static [u8] {
        match self {
            Claim::Reserve32Mib => &[0x80, 0x80, 0x80, 0x10],
            Claim::FiveByte => &[0x80, 0x80, 0x80, 0x80, 0x10],
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Claim::Reserve32Mib => "reserve-32-mib",
            Claim::FiveByte => "five-byte",
        }
    }
}

/// A Monero varint's value (seven bits a byte, a set top bit means another byte follows).
pub fn varint_value(bytes: &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for (i, b) in bytes.iter().enumerate() {
        value |= u64::from(b & 0x7f).checked_shl(7 * i as u32)?;
        if b & 0x80 == 0 {
            return (i + 1 == bytes.len()).then_some(value);
        }
    }
    None
}

/// **H5's extra field, byte by byte:** the tag, the claim, 20 bytes.
pub fn oversized_extra(claim: Claim) -> Vec<u8> {
    let mut field = vec![OVERSIZED_TAG];
    field.extend_from_slice(claim.varint());
    field.extend_from_slice(&OVERSIZED_FILLER);
    field
}

/// The `i`-th H4 key, 64 hex characters. Distinct for distinct `i`.
pub fn fresh_key_hex(i: u64) -> String {
    let mut h = Sha256::new();
    h.update(KEY_LABEL);
    h.update(i.to_le_bytes());
    hex::encode(h.finalize())
}

/// LocalNet's consensus rules, as `agc_miner` builds them.
pub fn rules() -> Result<BaseNodeConsensusManager, String> {
    BaseNodeConsensusManager::builder(NETWORK).build().map_err(|e| e.to_string())
}

fn merge_mining_hash(header: &AgcBlockHeader) -> Result<[u8; 32], String> {
    let hash = header.merge_mining_hash_for_network(NETWORK);
    <[u8; 32]>::try_from(hash.as_slice()).map_err(|_| format!("the merge-mining hash is {} bytes, not 32", hash.as_slice().len()))
}

fn template_with_key(key_hex: &str) -> Result<MoneroTemplate, String> {
    let mut template = MoneroTemplate::canned()?;
    template.seed_hex = key_hex.to_string();
    Ok(template)
}

/// The header's proof of work set to `pow_data`: what `agc_node::with_pow_data` does to a template, on the domain type.
fn with_pow_data(header: &mut AgcBlockHeader, pow_data: Vec<u8>) -> Result<(), String> {
    let mut pow = ProofOfWork::new(PowAlgorithm::RandomXM);
    pow.pow_data = PowData::try_from(pow_data).map_err(|e| format!("{e:?}"))?;
    header.pow = pow;
    Ok(())
}

fn donor_header(donor: &[proto::core::AgcBlockHeader], fork_height: u64, i: u64) -> Result<AgcBlockHeader, String> {
    let index = usize::try_from(fork_height + i).map_err(|e| e.to_string())?;
    let message = donor.get(index).ok_or_else(|| format!("the donor has no header at height {}", fork_height + i + 1))?;
    AgcBlockHeader::try_from(message.clone()).map_err(|e| format!("a donor header: {e}"))
}

/// **H4: `count` headers above `fork_height`, the `i`-th naming key `fresh_key_hex(i)`, each linked to the one before it.** The first links to the
/// donor's own block at the fork (its `prev_hash` is left as copied). Timestamps, note roots and body roots are the donor's.
pub fn fresh_key_headers(donor: &[proto::core::AgcBlockHeader], fork_height: u64, count: u64) -> Result<Forged, String> {
    let rules = rules()?;
    let mut out = Vec::new();
    let mut previous: Option<FixedHash> = None;
    for i in 0..count {
        let mut header = donor_header(donor, fork_height, i)?;
        if let Some(p) = previous {
            header.prev_hash = p;
        }
        let (pow, _monero) = build_pow(&rules, header.height, merge_mining_hash(&header)?, template_with_key(&fresh_key_hex(i))?)?;
        with_pow_data(&mut header, pow)?;
        let hash = header.hash_for_network(NETWORK);
        out.push((proto::core::AgcBlockHeader::from(&header), hash.to_vec()));
        previous = Some(hash);
    }
    Ok(out)
}

/// **H5: the one header at `fork_height + 1` whose coinbase extra field is `oversized_extra(claim)`.** Built as `agc_miner` builds a proof of work,
/// then the field is replaced and the coinbase merkle root and proof are recomputed over it.
pub fn oversized_extra_header(donor: &[proto::core::AgcBlockHeader], fork_height: u64, claim: Claim) -> Result<Forged, String> {
    let rules = rules()?;
    let mut header = donor_header(donor, fork_height, 0)?;
    let (mut data, mut monero_block) = build_pow_data(&rules, header.height, merge_mining_hash(&header)?, MoneroTemplate::canned()?)?;
    let extra = oversized_extra(claim);
    monero_block.miner_tx.prefix.extra = RawExtraField(extra.clone());
    let hashes = monero_rx::create_ordered_transaction_hashes_from_block(&monero_block);
    data.merkle_root = monero_rx::tree_hash(&hashes).map_err(|e| e.to_string())?;
    data.coinbase_merkle_proof = monero_rx::create_merkle_proof(&hashes, &hashes[0]).ok_or("no coinbase merkle proof")?;
    data.coinbase_tx_extra = RawExtraField(extra);
    with_pow_data(&mut header, encode_pow_data(&data)?)?;
    let hash = header.hash_for_network(NETWORK);
    Ok(vec![(proto::core::AgcBlockHeader::from(&header), hash.to_vec())])
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use monero::{
        blockdata::transaction::{ExtraField, SubField},
        consensus::encode::MAX_VEC_MEM_ALLOC_SIZE,
    };
    use tari_core::proof_of_work::monero_rx::{CoinbasePrefixMode, MoneroPowData};

    use super::*;

    /// Heights 1..=n as a donor would serve them: real header fields, an empty proof of work (the forging replaces it).
    fn donor(n: u64) -> Vec<proto::core::AgcBlockHeader> {
        (1..=n)
            .map(|height| {
                let header = AgcBlockHeader::from_parts(
                    0,
                    height,
                    &[height as u8; 32],
                    1_700_000_000 + height * 60,
                    &[3u8; 32],
                    &[4u8; 32],
                    ProofOfWork::new(PowAlgorithm::RandomXM),
                    0,
                )
                .expect("a header");
                proto::core::AgcBlockHeader::from(&header)
            })
            .collect()
    }

    fn pow_data_of(message: &proto::core::AgcBlockHeader) -> (AgcBlockHeader, MoneroPowData) {
        let header = AgcBlockHeader::try_from(message.clone()).expect("a forged header converts back");
        let mode = CoinbasePrefixMode::for_height(&rules().unwrap(), header.height);
        let mut bytes: &[u8] = header.pow.pow_data.as_ref();
        let data = MoneroPowData::deserialize_with_mode(&mut bytes, mode).expect("the proof of work decodes in the format this height asks for");
        assert!(bytes.is_empty(), "no byte left over");
        (header, data)
    }

    #[test]
    fn story_19_19_the_key_churn_headers_carry_distinct_keys_and_link_into_one_chain() {
        let donor = donor(30);
        let forged = fresh_key_headers(&donor, 10, 12).unwrap();
        assert_eq!(forged.len(), 12);
        let mut keys = BTreeSet::new();
        for (i, (message, hash)) in forged.iter().enumerate() {
            let (header, data) = pow_data_of(message);
            assert_eq!(header.height, 11 + i as u64, "the heights run on from the fork");
            assert_eq!(data.randomx_key(), hex::decode(fresh_key_hex(i as u64)).unwrap().as_slice(), "header {i} names its own key");
            assert!(keys.insert(data.randomx_key().to_vec()), "header {i} repeats a key");
            assert_eq!(&header.hash_for_network(NETWORK).to_vec(), hash, "the hash handed back is the header's own");
            if i == 0 {
                assert_eq!(message.prev_hash, donor[10].prev_hash, "the first header keeps the donor's link to the fork");
            } else {
                assert_eq!(message.prev_hash, forged[i - 1].1, "header {i} names the hash of the one before it");
            }
        }
        assert_eq!(keys.len(), 12);
    }

    #[test]
    fn story_19_19_the_generated_keys_are_distinct_32_byte_seeds() {
        let all: BTreeSet<String> = (0..500).map(fresh_key_hex).collect();
        assert_eq!(all.len(), 500);
        assert!(all.iter().all(|k| k.len() == 64 && k.bytes().all(|b| b.is_ascii_hexdigit())));
        assert_ne!(all.iter().next().unwrap(), "9f02e032f9b15d2aded991e0f68cc3c3427270b568b782e50000000000000001", "none is the canned key every honest block carries");
    }

    #[test]
    fn story_19_19_the_claims_are_the_lengths_the_story_names() {
        // 2^25 is exactly the ceiling the monero crate puts on a vector, so the parser's refusal of it comes from the field's own length;
        // the five-byte form is 2^32, over the ceiling.
        assert_eq!(varint_value(Claim::Reserve32Mib.varint()), Some(33_554_432));
        assert_eq!(varint_value(Claim::Reserve32Mib.varint()), Some(MAX_VEC_MEM_ALLOC_SIZE as u64));
        assert_eq!(Claim::Reserve32Mib.varint().len(), 4);
        assert_eq!(Claim::FiveByte.varint().len(), 5, "the audit's five-byte length");
        assert_eq!(varint_value(Claim::FiveByte.varint()), Some(1 << 32));
        assert!(varint_value(Claim::FiveByte.varint()).unwrap() > MAX_VEC_MEM_ALLOC_SIZE as u64);
    }

    #[test]
    fn story_19_19_the_oversized_field_claims_far_more_than_it_holds_and_the_parser_refuses_it() {
        for claim in [Claim::Reserve32Mib, Claim::FiveByte] {
            let field = oversized_extra(claim);
            let claimed = varint_value(claim.varint()).unwrap();
            let held = (field.len() - 1 - claim.varint().len()) as u64;
            assert_eq!(held, 20);
            assert!(claimed > held * 1_000_000, "{}: the claim is over a million times what is there", claim.name());
            assert_eq!(field[0], OVERSIZED_TAG);
            let rules = rules().unwrap();
            assert!(field.len() <= rules.consensus_constants(1).max_extra_field_size(), "the field is inside the node's own size cap, so the parser is reached");
            // the crate's parser refuses it and finds no merge-mining tag in it
            match ExtraField::try_parse(&RawExtraField(field)) {
                Ok(_) => panic!("{}: the parser accepted a field that claims {claimed} bytes", claim.name()),
                Err(partial) => assert!(!partial.0.iter().any(|s| matches!(s, SubField::MergeMining(..))), "no tag survives"),
            }
        }
    }

    #[test]
    fn story_19_19_the_oversized_header_decodes_and_carries_the_hand_built_field() {
        let donor = donor(8);
        let forged = oversized_extra_header(&donor, 3, Claim::Reserve32Mib).unwrap();
        assert_eq!(forged.len(), 1);
        let (header, data) = pow_data_of(&forged[0].0);
        assert_eq!(header.height, 4);
        assert_eq!(data.coinbase_tx_extra.0, oversized_extra(Claim::Reserve32Mib));
        assert!(data.is_coinbase_valid_merkle_root(), "the coinbase merkle root was recomputed over the hand-built field");
    }
}
