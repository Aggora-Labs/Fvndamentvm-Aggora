// Copyright 2026. The AggoraCoin Project
//
// Story 19.17a (D-834, D-914; AGC-07, AGC-08): **the pure half of `agc_pow_forge`: the one wrong part of each kind.** Every kind but the two stamp
// kinds and the two that replace the whole proof is the honest block's own `MoneroPowData` with ONE named part changed, and that part is rebuilt through
// the node's own Monero helpers (`monero_rx::insert_aux_chain_mr_and_info_into_block`, `create_ordered_transaction_hashes_from_block`, `tree_hash`,
// `create_merkle_proof`), the ones `agc_node::miner_pow` builds an honest proof with. What a part is, is a field of `MoneroPowData`: the merge-mining tag
// lives in the coinbase's extra field, and the Monero merkle root commits to that field, so "the tag" is the two together.
//
// This file names no AGC block type (the reachability guard, D-852). The previous block's proof of work (`replayed-monero-work`) is cut from the
// canonical block bytes the node serves by `agc_node::miner_stamp::pow_data_of_block_bytes`, which checks every byte of the node's own stripped header
// for that height, the proof's digest included, through the node's pruning.
//
// It types no refusal: a node's verdict is read and printed (`node_line`). `[CANDIDATE]`; test tooling, never shipped; nothing clears I-9.
use std::net::IpAddr;

use agc_node::miner_pow::{MoneroTemplate, encode_pow_data};
use monero::{Hash, blockdata::transaction::RawExtraField};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tari_core::proof_of_work::monero_rx::{self, MoneroPowData};

/// The kinds of block the forge builds: the honest control and one wrong part each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Kind {
    /// No mutation: the miner's block, the control.
    Honest,
    /// A proof of work the node cannot decode as a `MoneroPowData`: the encoded `pow_data` with its last byte cut.
    BadPow,
    /// A decodable proof whose RandomX hash achieves LESS than the target: the first such nonce. Only at a target of 2 or more.
    BelowTarget,
    /// The merge-mining tag holds the merge-mining hash with one bit flipped (the coinbase merkle root recomputed over it).
    WrongTag,
    /// The coinbase merkle proof carries one sibling the Monero block does not hold; the root is left as the block's.
    ForgedMerklePath,
    /// The tag is a two-chain tree built for ANOTHER network's chain id (TestNet's, read from its rules), at that id's position.
    OtherChainId,
    /// The whole `pow_data` of the previous block.
    ReplayedMoneroWork,
    /// A stamp EQUAL to the median of the parents' stamps (the merge-mining hash recomputed for it).
    StampAtMedian,
    /// A stamp `--over-limit-s` (default `STAMP_OVER_LIMIT_S`) past the clock plus the future-time limit (the merge-mining hash recomputed for it).
    StampOverLimit,
}

/// How far past the limit `stamp-over-limit` stamps by default (`--over-limit-s`), in seconds: far more than two clocks on one machine differ by.
/// At a target above 1 the block is mined AFTER its stamp is set, so a leg whose solve takes longer gives a larger `--over-limit-s`.
pub const STAMP_OVER_LIMIT_S: u64 = 5;
/// `stamp-over-limit` is submitted only while its stamp is MORE than this many seconds over the clock plus the limit, so the second cannot turn
/// between the tool's check and the node's (loopback submits take milliseconds): a stamp that is legal when the node judges it is never sent.
pub const OVER_LIMIT_SUBMIT_GUARD_S: u64 = 1;
/// The nonces `below-target` tries. At target T a nonce is under it with probability 1 - 1/T, so at T = 2 this many fail together with
/// probability 2^-4096.
pub const BELOW_TARGET_TRIES: u32 = 4_096;
/// The nonces searched for an aux nonce that puts the other chain's id and this chain's id at different leaves of a two-chain tree.
pub const AUX_NONCE_TRIES: u32 = 10_000;
/// The second leaf of the other chain's two-chain tree, and the sibling `forged-merkle-path` adds: a hash no block holds.
pub const FILLER: [u8; 32] = [0xa5; 32];

// The parts of a `MoneroPowData`, by field.
pub const HEADER_NONCE: &str = "header.nonce";
pub const HEADER_REST: &str = "header (all but the nonce)";
pub const RANDOMX_KEY: &str = "randomx_key";
pub const TRANSACTION_COUNT: &str = "transaction_count";
pub const MERKLE_ROOT: &str = "merkle_root";
pub const COINBASE_MERKLE_PROOF: &str = "coinbase_merkle_proof";
pub const COINBASE_PREFIX: &str = "coinbase_prefix";
pub const COINBASE_TX_EXTRA: &str = "coinbase_tx_extra";
pub const AUX_CHAIN_MERKLE_PROOF: &str = "aux_chain_merkle_proof";
pub const ALL_FIELDS: [&str; 9] =
    [HEADER_NONCE, HEADER_REST, RANDOMX_KEY, TRANSACTION_COUNT, MERKLE_ROOT, COINBASE_MERKLE_PROOF, COINBASE_PREFIX, COINBASE_TX_EXTRA, AUX_CHAIN_MERKLE_PROOF];

impl Kind {
    /// The name the option takes and the line prints.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Honest => "honest",
            Kind::BadPow => "bad-pow",
            Kind::BelowTarget => "below-target",
            Kind::WrongTag => "wrong-tag",
            Kind::ForgedMerklePath => "forged-merkle-path",
            Kind::OtherChainId => "other-chain-id",
            Kind::ReplayedMoneroWork => "replayed-monero-work",
            Kind::StampAtMedian => "stamp-at-median",
            Kind::StampOverLimit => "stamp-over-limit",
        }
    }

    /// **The parts this kind changes** (in the order of `ALL_FIELDS`), as `MoneroPowData` fields where the honest block's proof is kept (the others replace the whole proof or
    /// the header's stamp, and say so).
    pub fn parts(self) -> &'static [&'static str] {
        match self {
            Kind::Honest => &[],
            Kind::BadPow => &["pow_data (its last byte cut)"],
            Kind::BelowTarget => &[HEADER_NONCE],
            Kind::WrongTag => &[MERKLE_ROOT, COINBASE_TX_EXTRA],
            Kind::ForgedMerklePath => &[COINBASE_MERKLE_PROOF],
            Kind::OtherChainId => &[MERKLE_ROOT, COINBASE_TX_EXTRA, AUX_CHAIN_MERKLE_PROOF],
            Kind::ReplayedMoneroWork => &["pow_data (the previous block's, whole)"],
            Kind::StampAtMedian | Kind::StampOverLimit => &["header.timestamp (and the merge-mining hash and proof of work that commit to it)"],
        }
    }

    /// The two kinds whose wrong part is the header's stamp.
    pub fn is_stamp(self) -> bool {
        matches!(self, Kind::StampAtMedian | Kind::StampOverLimit)
    }
}

/// What a kind attaches to the block.
#[derive(Debug, Clone)]
pub enum Forged {
    /// A decodable proof. `resolve`: the hashed Monero blob changed (its merkle root), so the solver solves it again to the target before it is
    /// submitted, and the refusal is the part's and not the work's.
    Data { data: MoneroPowData, resolve: bool },
    /// `pow_data` bytes attached as they are.
    Bytes(Vec<u8>),
}

/// What the mutations read besides the honest proof.
pub struct Inputs<'a> {
    /// The honest proof and its bytes (what `mine_pow` gave the miner).
    pub honest: &'a MoneroPowData,
    pub honest_bytes: &'a [u8],
    /// The Monero template BEFORE any tag was inserted (the one the honest proof was built from).
    pub template: &'a MoneroTemplate,
    /// The merge-mining hash the honest proof commits to.
    pub mm_hash: [u8; 32],
    /// This network's chain id (the template's) and the other network's (TestNet's, read from its rules): `other-chain-id` only.
    pub own_chain_id: Option<[u8; 32]>,
    pub other_chain_id: Option<[u8; 32]>,
    /// The previous block's `pow_data`: `replayed-monero-work` only.
    pub previous_pow: Option<&'a [u8]>,
}

/// A copy of a Monero template (the type has no `Clone`).
pub fn copy_template(t: &MoneroTemplate) -> MoneroTemplate {
    MoneroTemplate { block: t.block.clone(), seed_hex: t.seed_hex.clone() }
}

/// The template's coinbase with a merge-mining tag `aux_root` declaring `count` chains under `aux_nonce`, inserted the way `miner_pow` inserts the
/// honest tag; returns the coinbase's extra field and the Monero merkle root over the tagged block.
pub fn retag(template: &MoneroTemplate, aux_root: [u8; 32], count: u8, aux_nonce: u32) -> Result<(RawExtraField, Hash), String> {
    let mut block = template.block.clone();
    monero_rx::insert_aux_chain_mr_and_info_into_block(&mut block, aux_root, count, aux_nonce).map_err(|e| e.to_string())?;
    let hashes = monero_rx::create_ordered_transaction_hashes_from_block(&block);
    let root = monero_rx::tree_hash(&hashes).map_err(|e| e.to_string())?;
    Ok((block.miner_tx.prefix.extra.clone(), root))
}

/// The leaf a chain with `chain_id` occupies in a tag of `chains` chains under `aux_nonce`: `SHA256(id | nonce | 'm') % chains` (P2Pool's
/// `MERGE_MINING.MD`, the derivation the node's verifier uses; the other-chain-id test checks this copy against the node's verifier).
pub fn aux_position(chain_id: &[u8; 32], aux_nonce: u32, chains: u8) -> u32 {
    let d = Sha256::new().chain_update(chain_id).chain_update(aux_nonce.to_le_bytes()).chain_update([109u8]).finalize();
    u32::from_le_bytes([d[0], d[1], d[2], d[3]]) % u32::from(chains.max(1))
}

/// The two leaves of the other chain's tree: `mm_hash` at leaf 0, `FILLER` at leaf 1.
pub fn aux_leaves(mm_hash: [u8; 32]) -> Vec<Hash> {
    vec![Hash::from_slice(&mm_hash), Hash::from_slice(&FILLER)]
}

/// **The other chain's tag:** the two-chain tree of `aux_leaves(mm_hash)`, under the first aux nonce that puts `other`'s id at leaf 0 and `own`'s
/// at leaf 1. Returns `(aux nonce, the tree's root)`; the aux proof is of leaf 0. A tag the other chain's node would take and this chain's node
/// reads at the wrong leaf.
pub fn other_chain_tag(mm_hash: [u8; 32], other: &[u8; 32], own: &[u8; 32]) -> Result<(u32, [u8; 32]), String> {
    if other == own {
        return Err("the other network's chain id is this network's: there is no other chain to forge for".into());
    }
    let root = monero_rx::tree_hash(&aux_leaves(mm_hash)).map_err(|e| e.to_string())?;
    let nonce = (0..AUX_NONCE_TRIES)
        .find(|n| aux_position(other, *n, 2) == 0 && aux_position(own, *n, 2) == 1)
        .ok_or_else(|| format!("no aux nonce under {AUX_NONCE_TRIES} puts the two chain ids at different leaves"))?;
    Ok((nonce, root.to_bytes()))
}

/// **The proof each kind attaches**, from the honest one. `below-target` and the two stamp kinds are not built here: the first needs the solver
/// (`nonce_under_target`), the others a new header (`forged_stamp`) whose honest proof is then attached as it is.
pub fn forge_pow(kind: Kind, inp: &Inputs<'_>) -> Result<Forged, String> {
    match kind {
        Kind::Honest | Kind::StampAtMedian | Kind::StampOverLimit => Ok(Forged::Bytes(inp.honest_bytes.to_vec())),
        Kind::BadPow => {
            let n = inp.honest_bytes.len().checked_sub(1).ok_or("the honest proof of work is empty")?;
            Ok(Forged::Bytes(inp.honest_bytes[..n].to_vec()))
        },
        Kind::BelowTarget => Err("below-target is built with the solver (nonce_under_target), not here".into()),
        Kind::WrongTag => {
            let mut flipped = inp.mm_hash;
            flipped[0] ^= 1;
            let (extra, root) = retag(inp.template, flipped, 1, 0)?;
            let mut data = inp.honest.clone();
            data.coinbase_tx_extra = extra;
            data.merkle_root = root;
            Ok(Forged::Data { data, resolve: true })
        },
        Kind::ForgedMerklePath => {
            let mut tagged = inp.template.block.clone();
            monero_rx::insert_aux_chain_mr_and_info_into_block(&mut tagged, inp.mm_hash, 1, 0).map_err(|e| e.to_string())?;
            let mut hashes = monero_rx::create_ordered_transaction_hashes_from_block(&tagged);
            let fake = Hash::from_slice(&FILLER);
            if hashes.contains(&fake) {
                return Err("the Monero block holds the filler hash".into());
            }
            hashes.push(fake);
            let mut data = inp.honest.clone();
            data.coinbase_merkle_proof = monero_rx::create_merkle_proof(&hashes, &hashes[0]).ok_or("no coinbase merkle proof")?;
            Ok(Forged::Data { data, resolve: false })
        },
        Kind::OtherChainId => {
            let other = inp.other_chain_id.ok_or("other-chain-id needs the other network's chain id")?;
            let own = inp.own_chain_id.ok_or("other-chain-id needs this network's chain id")?;
            let (nonce, root) = other_chain_tag(inp.mm_hash, &other, &own)?;
            let (extra, merkle_root) = retag(inp.template, root, 2, nonce)?;
            let leaves = aux_leaves(inp.mm_hash);
            let mut data = inp.honest.clone();
            data.coinbase_tx_extra = extra;
            data.merkle_root = merkle_root;
            data.aux_chain_merkle_proof = monero_rx::create_merkle_proof(&leaves, &leaves[0]).ok_or("no aux merkle proof")?;
            Ok(Forged::Data { data, resolve: true })
        },
        Kind::ReplayedMoneroWork => {
            let previous = inp.previous_pow.ok_or("replayed-monero-work needs the previous block's pow_data")?;
            Ok(Forged::Bytes(previous.to_vec()))
        },
    }
}

/// The honest proof with the Monero nonce `nonce`.
pub fn with_nonce(honest: &MoneroPowData, nonce: u32) -> MoneroPowData {
    let mut data = honest.clone();
    data.header.nonce = nonce;
    data
}

/// **`below-target`'s nonce:** the first nonce from 0 whose achieved difficulty (`achieved_at`, the solver's hash of the honest proof at that nonce)
/// is UNDER `target`. Refused at a target under 2, where every hash meets it.
pub fn nonce_under_target(target: u64, mut achieved_at: impl FnMut(u32) -> Result<u64, String>) -> Result<(u32, u64), String> {
    if target < 2 {
        return Err(format!(
            "below-target needs a target of 2 or more: the target is {target}, which every hash meets, so no block is below it (check the template's target first)"
        ));
    }
    for nonce in 0..BELOW_TARGET_TRIES {
        let achieved = achieved_at(nonce)?;
        if achieved < target {
            return Ok((nonce, achieved));
        }
    }
    Err(format!("no nonce under {BELOW_TARGET_TRIES} achieves less than {target}"))
}

/// **The stamp of a stamp kind:** `stamp-at-median` the median of the last `median_count` parent stamps (`agc_node::miner_stamp::median_stamp`, the
/// node's way); `stamp-over-limit` the clock plus the future-time limit plus `over_by` seconds (`--over-limit-s`, at least 1).
pub fn forged_stamp(kind: Kind, parent_stamps: &[u64], median_count: usize, now: u64, future_time_limit: u64, over_by: u64) -> Result<u64, String> {
    match kind {
        Kind::StampAtMedian => agc_node::miner_stamp::median_stamp(&parent_stamps[parent_stamps.len().saturating_sub(median_count.max(1))..])
            .ok_or_else(|| "no parent stamp to take a median of".to_string()),
        Kind::StampOverLimit => now
            .checked_add(future_time_limit)
            .and_then(|l| l.checked_add(over_by.max(1)))
            .ok_or_else(|| "the clock plus the limit overflows".to_string()),
        other => Err(format!("{} is not a stamp kind", other.name())),
    }
}

/// `base` with `from`'s value of one field.
fn with_field_of(base: &MoneroPowData, from: &MoneroPowData, field: &str) -> MoneroPowData {
    let mut x = base.clone();
    match field {
        HEADER_NONCE => x.header.nonce = from.header.nonce,
        HEADER_REST => {
            let nonce = x.header.nonce;
            x.header = from.header.clone();
            x.header.nonce = nonce;
        },
        RANDOMX_KEY => x.randomx_key = from.randomx_key.clone(),
        TRANSACTION_COUNT => x.transaction_count = from.transaction_count,
        MERKLE_ROOT => x.merkle_root = from.merkle_root,
        COINBASE_MERKLE_PROOF => x.coinbase_merkle_proof = from.coinbase_merkle_proof.clone(),
        COINBASE_PREFIX => x.coinbase_prefix = from.coinbase_prefix.clone(),
        COINBASE_TX_EXTRA => x.coinbase_tx_extra = from.coinbase_tx_extra.clone(),
        AUX_CHAIN_MERKLE_PROOF => x.aux_chain_merkle_proof = from.aux_chain_merkle_proof.clone(),
        other => unreachable!("not a field: {other}"),
    }
    x
}

/// **The fields in which `b` differs from `a`**: a field differs when `a` with `b`'s value of it encodes differently from `a`.
pub fn changed_fields(a: &MoneroPowData, b: &MoneroPowData) -> Result<Vec<&'static str>, String> {
    let base = encode_pow_data(a)?;
    let mut out = Vec::new();
    for field in ALL_FIELDS {
        if encode_pow_data(&with_field_of(a, b, field))? != base {
            out.push(field);
        }
    }
    Ok(out)
}

/// `forged` with `honest`'s value of every field in `parts` (the tests' check that nothing but the parts changed).
#[cfg(test)]
pub fn restore(forged: &MoneroPowData, honest: &MoneroPowData, parts: &[&str]) -> MoneroPowData {
    parts.iter().fold(forged.clone(), |x, p| with_field_of(&x, honest, p))
}

/// Loopback or RFC 1918 (an IPv4-mapped IPv6 address judged as the IPv4 address it carries; IPv6 loopback).
pub fn is_test_range(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_loopback() || a.is_private(),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => is_test_range(IpAddr::V4(v4)),
            None => a.is_loopback(),
        },
    }
}

/// **The address rule, checked for every address BEFORE any connection:** `http(s)://<IP>:<port>` with the IP loopback or RFC 1918. A DNS name is
/// refused whatever it would resolve to (nothing is resolved).
pub fn check_url(url: &str) -> Result<(), String> {
    let u = url::Url::parse(url).map_err(|e| format!("refused {url:?}: not a URL ({e})"))?;
    if !matches!(u.scheme(), "http" | "https") {
        return Err(format!("refused {url:?}: only http:// or https://"));
    }
    let ip = match u.host() {
        Some(url::Host::Ipv4(a)) => IpAddr::V4(a),
        Some(url::Host::Ipv6(a)) => IpAddr::V6(a),
        Some(url::Host::Domain(d)) => return Err(format!("refused {url:?}: {d} is a name, and only an IP address is accepted (nothing is resolved)")),
        None => return Err(format!("refused {url:?}: no host")),
    };
    if is_test_range(ip) { Ok(()) } else { Err(format!("refused {url:?}: {ip} is not loopback or RFC 1918")) }
}

/// What the forge knows about the block it submits, the same on every node's line.
pub struct Built<'a> {
    pub kind: Kind,
    /// The parts the kind names, plus a re-solved nonce when there was one.
    pub parts: &'a [String],
    /// The `MoneroPowData` fields that differ from the honest proof's, MEASURED (`changed_fields`); null for a proof that does not decode or a
    /// stamp kind (whose proof is the honest one of another header).
    pub changed_fields: Option<&'a [&'static str]>,
    pub height: u64,
    pub target: u64,
    pub stamp: u64,
}

/// What happened at one node.
pub enum Outcome<'a> {
    /// The node answered: applied (height, hash) or refused (its gRPC status).
    Answered(&'a Result<(u64, Vec<u8>), tonic::Status>),
    /// No verdict: the tool's own reason (not reached, or not submitted), never put in `reason`.
    NoVerdict(&'a str),
}

/// **One node's line, every line with the same keys** (null where empty): `order` (0-based submit index: the submits are sequential, so a block a
/// node relayed earlier may be answered as already known by a later node), `node`, `kind`, `accepted` (true, false, or null for no verdict), `reason`
/// (the node's refusal VERBATIM, nothing here holds an expected text), `code` (its gRPC code), `error` (the tool's own text when there is no verdict),
/// `applied_height`, `block_hash`, `parts`, `changed_fields`, `height`, `target`, `stamp`.
pub fn node_line(order: usize, node: &str, built: &Built<'_>, outcome: Outcome<'_>) -> Value {
    let (accepted, reason, code, error, applied_height, block_hash) = match outcome {
        Outcome::Answered(Ok((h, hash))) => (json!(true), Value::Null, Value::Null, Value::Null, json!(h), json!(hex::encode(hash))),
        Outcome::Answered(Err(status)) => {
            (json!(false), json!(status.message()), json!(format!("{:?}", status.code())), Value::Null, Value::Null, Value::Null)
        },
        Outcome::NoVerdict(why) => (Value::Null, Value::Null, Value::Null, json!(why), Value::Null, Value::Null),
    };
    json!({"order": order, "node": node, "kind": built.kind.name(), "accepted": accepted, "reason": reason, "code": code, "error": error,
           "applied_height": applied_height, "block_hash": block_hash, "parts": built.parts, "changed_fields": built.changed_fields,
           "height": built.height, "target": built.target, "stamp": built.stamp})
}

/// **`stamp-over-limit` must still be over the limit when it is submitted:** the stamp was set before the block was mined, and at a target above 1
/// the clock can pass it, after which the node would rightly accept it. `None` while `stamp > now + future_time_limit + OVER_LIMIT_SUBMIT_GUARD_S`;
/// otherwise why it is not submitted, with the seconds since the stamp was set (`set_at`).
pub fn over_limit_expired(stamp: u64, now: u64, future_time_limit: u64, set_at: u64) -> Option<String> {
    let limit = now.saturating_add(future_time_limit);
    if stamp > limit.saturating_add(OVER_LIMIT_SUBMIT_GUARD_S) {
        return None;
    }
    Some(format!(
        "not submitted: the over-limit stamp {stamp} expired before submission ({} s after it was set, the clock {now} plus the future-time limit {future_time_limit} s is {limit}, so the stamp is not more than {OVER_LIMIT_SUBMIT_GUARD_S} s over it)",
        now.saturating_sub(set_at)
    ))
}
