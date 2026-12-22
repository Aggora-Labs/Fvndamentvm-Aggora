// Copyright 2026. The AggoraCoin Project
//
// Story 19.17a (D-834, D-914; AGC-07, AGC-08; DW-97 is Story 19.17b's): **the forge: one block with ONE wrong part, submitted to every node named.**
// It is an EXAMPLE, test tooling, never shipped with the node (the convention of `agc_pay.rs`, `agc_load.rs` and `agc_hostile_peer.rs`).
//
// It mines ONE block on the tip exactly as `agc_miner` does: the first node's template (`GetAgcBlockTemplate`), the node's own target and merge-mining
// hash, a Monero template from `--monerod` (or the canned one), and the solver (`agc_node::miner_solve`, light mode) when the target is above 1. It
// then applies the ONE mutation `--kind` names (`pow_forge/mutate.rs`), submits the result to EVERY `--grpc` in turn by `SubmitAgcBlock` (so each node
// judges it by its own validation), and prints one JSON line per node, every line with the same keys (`mutate::node_line`): `order` (the submits are
// sequential: a block node 0 relayed may be answered as already known by a later node), `accepted`, and `reason`, the node's own refusal, VERBATIM.
// No expected refusal is typed anywhere in this tool: what a refusal must say is the leg's to read, never the forge's to assert. `stamp-over-limit` is
// submitted to a node only while its stamp is still over the clock plus the limit (re-read before each node); once the clock passes it, that node's
// line says so (`accepted: null`, an `error`) and nothing is sent.
//
//   honest                the miner's block, unchanged: the control
//   bad-pow               the encoded pow_data with its last byte cut: not a MoneroPowData the node can decode
//   below-target          a decodable proof whose RandomX hash achieves LESS than the target (the first such nonce); a target of 2 or more only
//   wrong-tag             the merge-mining tag holds the merge-mining hash with one bit flipped, the Monero merkle root recomputed over it
//   forged-merkle-path    the coinbase merkle proof carries a sibling the Monero block does not hold, the root left as the block's
//   other-chain-id        the tag is a two-chain tree built for TestNet's chain id (read from TestNet's rules, never typed) at that id's leaf
//   replayed-monero-work  the whole pow_data of the previous block (read through `GetAgcBlockRange`, checked against `GetAgcHeaderRange`)
//   stamp-at-median       a stamp EQUAL to the median of the parents' stamps, the merge-mining hash recomputed for it
//   stamp-over-limit      the clock plus the future-time limit plus 5 s, the merge-mining hash recomputed for it
//
// Every kind but the last two is the SAME block as the honest control but for the one named part; a kind whose part changes the hashed Monero blob
// (its merkle root: wrong-tag, other-chain-id) is solved again to the target, so its refusal is the part's and not the work's, and its line says so.
//
// LocalNet only. No genesis hash, chain id or network id is typed here: the template gives this network's chain id and merge-mining hash, the miner's
// rules for `Network::TestNet` give the other chain's id (D-914 Q1 condition 2). The tool REFUSES, before it opens any connection, an address that is not
// an IP in loopback or RFC 1918. `[CANDIDATE]`; nothing here has run on a network (Story 19.17b runs it); nothing clears I-9.
use std::process::ExitCode;

use clap::Parser;
use minotari_app_grpc::tari_rpc::{self, base_node_client::BaseNodeClient};
use serde_json::{Value, json};
use tari_common::configuration::Network;
use agc_node::{
    miner_pow::{MoneroTemplate, encode_pow_data},
    miner_solve::{SolveMode, Solver, Work, mine_pow},
    miner_stamp::{check_template_hash, now_secs, pow_data_of_block_bytes, read_parent_stamps},
};
use tari_core::{
    blocks::genesis_block::aux_chain_id,
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{CoinbasePrefixMode, MoneroPowData, deserialize_monero_block_from_hex},
};
use tari_transaction_components::tari_proof_of_work::Difficulty;

#[path = "pow_forge/mutate.rs"]
mod mutate;
#[cfg(test)]
#[path = "pow_forge/tests.rs"]
mod tests;

use mutate::{Forged, Inputs, Kind};

#[derive(Parser, Debug)]
#[clap(about = "Story 19.17a: mine one block with ONE wrong part and submit it to every node named (LocalNet test tooling)")]
struct Args {
    /// A node's gRPC address, e.g. http://127.0.0.1:28111. Repeat for each node; the first gives the template. Loopback or RFC 1918 only.
    #[clap(long = "grpc", required = true)]
    grpc: Vec<String>,
    /// The network: localnet (the only one the forge builds for).
    #[clap(long, default_value = "localnet")]
    network: String,
    /// The wrong part.
    #[clap(long, value_enum)]
    kind: Kind,
    /// A regtest monerod's address (loopback or RFC 1918); omitted: the canned Monero template.
    #[clap(long)]
    monerod: Option<String>,
    /// The Monero address the template pays (regtest; nothing is ever paid). Needed with --monerod.
    #[clap(long)]
    xmr_addr: Option<String>,
    /// The coinbase output the block pays, as `agc_miner --miner-index`.
    #[clap(long, default_value_t = 0, value_parser = clap::value_parser!(u8).range(0..255))]
    miner_index: u8,
    /// Solver threads when the target is above 1 (default: every logical CPU).
    #[clap(long, value_parser = clap::value_parser!(u16).range(1..=1024))]
    threads: Option<u16>,
    /// `stamp-over-limit` only: how many seconds past the clock plus the future-time limit the stamp is (the block is mined after the stamp is set,
    /// so at a target above 1 give more than the solve takes, or the stamp expires and is not sent).
    #[clap(long, default_value_t = mutate::STAMP_OVER_LIMIT_S, value_parser = clap::value_parser!(u64).range(1..=86_400))]
    over_limit_s: u64,
}

/// The coinbase `agc_miner --miner-index` pays.
fn coinbase(index: u8) -> agc_node::ProtoCoinbase {
    let mut pk = vec![0u8; 32];
    pk[31] = index + 1;
    agc_node::ProtoCoinbase { pk, tag_field: vec![index + 1; 32] }
}

/// The Monero template, as `agc_miner` asks for it.
async fn monero_template(url: Option<&str>, addr: Option<&str>) -> Result<MoneroTemplate, String> {
    let Some(url) = url else {
        return MoneroTemplate::canned();
    };
    let addr = addr.ok_or("--xmr-addr is required with --monerod")?;
    // No redirect is followed: a redirect could lead past the address rule to an address it refuses.
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|e| e.to_string())?;
    let body = json!({"jsonrpc": "2.0", "id": "0", "method": "get_block_template", "params": {"wallet_address": addr, "reserve_size": 60}});
    let resp: Value = http
        .post(format!("{}/json_rpc", url.trim_end_matches('/')))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("monerod: {e}"))?
        .json()
        .await
        .map_err(|e| format!("monerod: {e}"))?;
    if !resp["error"].is_null() {
        return Err(format!("monerod get_block_template: {}", resp["error"]));
    }
    let blob = resp["result"]["blocktemplate_blob"].as_str().ok_or("monerod gave no blocktemplate_blob")?;
    let seed_hex = resp["result"]["seed_hash"].as_str().ok_or("monerod gave no seed_hash")?.to_string();
    let block = deserialize_monero_block_from_hex(blob).map_err(|e| e.to_string())?;
    Ok(MoneroTemplate { block, seed_hex })
}

/// The `pow_data` of the block at `height`, from the node's block bytes, checked against its stripped header.
async fn pow_data_at(node: &mut BaseNodeClient<tonic::transport::Channel>, network: Network, height: u64) -> Result<Vec<u8>, String> {
    let blocks = node
        .get_agc_block_range(tari_rpc::AgcRangeRequest { start_height: height, end_height: height + 1 })
        .await
        .map_err(|e| format!("block {height}: {} ({})", e.message(), e.code()))?
        .into_inner();
    let block = blocks.blocks.into_iter().find(|b| b.height == height).ok_or_else(|| format!("the node served no block at height {height}"))?;
    let stripped = node
        .get_agc_header_range(tari_rpc::AgcHeaderRangeRequest { start_height: height, end_height: height + 1 })
        .await
        .map_err(|e| format!("header {height}: {} ({})", e.message(), e.code()))?
        .into_inner()
        .headers;
    let stripped = stripped.first().ok_or_else(|| format!("the node served no header at height {height}"))?;
    pow_data_of_block_bytes(network, &block.block, stripped)
}

/// Decodes a proof of work in the format `height` asks for.
fn decode(rules: &BaseNodeConsensusManager, height: u64, bytes: &[u8]) -> Result<MoneroPowData, String> {
    let mut rest = bytes;
    let data = MoneroPowData::deserialize_with_mode(&mut rest, CoinbasePrefixMode::for_height(rules, height)).map_err(|e| e.to_string())?;
    if !rest.is_empty() {
        return Err(format!("{} byte(s) after the proof of work", rest.len()));
    }
    Ok(data)
}

async fn run(args: Args) -> Result<(), String> {
    // The address rule, for every address, before any connection.
    for url in args.grpc.iter().chain(args.monerod.iter()) {
        mutate::check_url(url)?;
    }
    let network: Network = args.network.parse().map_err(|e| format!("--network: {e:?}"))?;
    if network != Network::LocalNet {
        return Err(format!("the forge builds for LocalNet alone, not {network:?}"));
    }
    let rules = BaseNodeConsensusManager::builder(network).build().map_err(|e| e.to_string())?;
    let first = &args.grpc[0];
    let mut node = BaseNodeClient::connect(first.clone()).await.map_err(|e| format!("cannot reach {first}: {e}"))?;
    let answer = node
        .get_agc_block_template(coinbase(args.miner_index))
        .await
        .map_err(|e| format!("template: {} ({})", e.message(), e.code()))?
        .into_inner();
    let mut block = answer.block.ok_or("the node sent a template with no block")?;
    let (height, prev_hash) = block.header.as_ref().map(|h| (h.height, h.prev_hash.clone())).ok_or("template has no header")?;
    let mut mm_hash = <[u8; 32]>::try_from(answer.merge_mining_hash.as_slice())
        .map_err(|_| format!("the template's merge-mining hash is {} bytes, not 32", answer.merge_mining_hash.len()))?;
    let own_chain_id = <[u8; 32]>::try_from(answer.chain_id.as_slice()).map_err(|_| format!("the template's chain id is {} bytes, not 32", answer.chain_id.len()))?;
    let target = answer.target_difficulty.max(1);
    // The forge's own merge-mining hash of the UNEDITED template must be the node's (else the two disagree on the network).
    check_template_hash(agc_node::merge_mining_hash_of(&block, network)?, &answer.merge_mining_hash)?;
    // The precondition of below-target, before any work.
    if args.kind == Kind::BelowTarget {
        mutate::nonce_under_target(target, |_| Ok(0))?;
    }
    let constants = rules.consensus_constants(height);
    let future_time_limit = constants.future_time_limit_seconds();
    let mut stamp = block.header.as_ref().map(|h| h.timestamp).unwrap_or_default();
    let mut stamp_set_at = now_secs()?;
    if args.kind.is_stamp() {
        let median_count = constants.median_timestamp_count();
        let parents = read_parent_stamps(&mut node, network, height, &prev_hash, median_count).await?;
        stamp_set_at = now_secs()?;
        stamp = mutate::forged_stamp(args.kind, &parents, median_count, stamp_set_at, future_time_limit, args.over_limit_s)?;
        mm_hash = agc_node::restamp_block!(block, stamp, network)?;
    }
    let previous_pow = if args.kind == Kind::ReplayedMoneroWork {
        let below = height.checked_sub(1).filter(|h| *h >= 1).ok_or("replayed-monero-work needs a mined block under the tip, and the tip is the genesis")?;
        Some(pow_data_at(&mut node, network, below).await?)
    } else {
        None
    };
    let other_chain_id = if args.kind == Kind::OtherChainId {
        let testnet = BaseNodeConsensusManager::builder(Network::TestNet).build().map_err(|e| e.to_string())?;
        Some(<[u8; 32]>::try_from(aux_chain_id(&testnet.get_genesis_block()).as_slice()).map_err(|_| "TestNet's chain id is not 32 bytes")?)
    } else {
        None
    };
    let template = monero_template(args.monerod.as_deref(), args.xmr_addr.as_deref()).await?;
    let mut solver = if target > 1 {
        let threads = args.threads.map_or_else(|| std::thread::available_parallelism().map_or(1, |n| n.get()), usize::from);
        Some(Solver::new(SolveMode::Light, threads.min(1024))?)
    } else {
        None
    };
    // The honest block, exactly as agc_miner mines it.
    let (honest_bytes, achieved) = tokio::task::block_in_place(|| {
        let work = match solver.as_mut() {
            None => Work::NoHashing,
            Some(s) => Work::RandomX { solver: s, difficulty: target },
        };
        mine_pow(&rules, height, mm_hash, mutate::copy_template(&template), work).map(|m| (m.pow_data, m.solution.map(|s| s.achieved)))
    })?;
    let honest = decode(&rules, height, &honest_bytes)?;
    let mut parts: Vec<String> = args.kind.parts().iter().map(|p| p.to_string()).collect();
    let forged = if args.kind == Kind::BelowTarget {
        let s = solver.as_mut().ok_or("below-target needs the solver (a target of 2 or more)")?;
        let (nonce, under) = tokio::task::block_in_place(|| {
            mutate::nonce_under_target(target, |n| {
                let h = s.hash_of(&mutate::with_nonce(&honest, n))?;
                Difficulty::little_endian_difficulty(&h).map(|d| d.as_u64()).map_err(|e| e.to_string())
            })
        })?;
        eprintln!("agc_pow_forge: below-target: nonce {nonce} achieves {under}, under the target {target}");
        Forged::Data { data: mutate::with_nonce(&honest, nonce), resolve: false }
    } else {
        let inputs = Inputs {
            honest: &honest,
            honest_bytes: &honest_bytes,
            template: &template,
            mm_hash,
            own_chain_id: Some(own_chain_id),
            other_chain_id,
            previous_pow: previous_pow.as_deref(),
        };
        mutate::forge_pow(args.kind, &inputs)?
    };
    let (pow_data, changed) = match forged {
        Forged::Bytes(b) => {
            // Measured where the bytes decode and the header is the honest one's (a stamp kind's proof is the honest one of ANOTHER header).
            let changed = if args.kind.is_stamp() { None } else { decode(&rules, height, &b).ok().map(|d| mutate::changed_fields(&honest, &d)).transpose()? };
            (b, changed)
        },
        Forged::Data { mut data, resolve } => {
            if resolve {
                if let Some(s) = solver.as_mut() {
                    tokio::task::block_in_place(|| s.solve(&mut data, target, 0))?;
                    parts.push(format!("{} (solved again to the target {target})", mutate::HEADER_NONCE));
                }
            }
            (encode_pow_data(&data)?, Some(mutate::changed_fields(&honest, &data)?))
        },
    };
    let mined = agc_node::with_pow_data(block, pow_data)?;
    eprintln!("agc_pow_forge: {} at height {height}, target {target}, stamp {stamp}, honest achieved {achieved:?}", args.kind.name());
    let built = mutate::Built { kind: args.kind, parts: &parts, changed_fields: changed.as_deref(), height, target, stamp };
    for (order, url) in args.grpc.iter().enumerate() {
        // stamp-over-limit is submitted only while it is still over the limit (the clock is re-read before each node).
        let expired = if args.kind == Kind::StampOverLimit { mutate::over_limit_expired(stamp, now_secs()?, future_time_limit, stamp_set_at) } else { None };
        let line = match expired {
            Some(why) => mutate::node_line(order, url, &built, mutate::Outcome::NoVerdict(&why)),
            None => match BaseNodeClient::connect(url.clone()).await {
                Err(e) => mutate::node_line(order, url, &built, mutate::Outcome::NoVerdict(&format!("cannot reach {url}: {e}"))),
                Ok(mut c) => {
                    let outcome = c.submit_agc_block(mined.clone()).await.map(|r| {
                        let r = r.into_inner();
                        (r.height, r.block_hash)
                    });
                    mutate::node_line(order, url, &built, mutate::Outcome::Answered(&outcome))
                },
            },
        };
        println!("{line}");
    }
    Ok(())
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Args::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("agc_pow_forge: {e}");
            ExitCode::FAILURE
        },
    }
}
