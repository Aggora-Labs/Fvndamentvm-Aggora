// Copyright 2026. The AggoraCoin Project
//
// Story 2.6h (D-103): **the AGC miner.** `testnet/scripts/agcnet.py` and `mine.sh` drove Tari's `get_new_block_template` /
// `submit_block` through Tari's merge-mining proxy; on a node that runs the AGC note model those RPCs refuse (D-106 section 1), and
// the proxy cannot build an AGC block at all (it is typed on Tari's block, and Story 4.2 showed it cannot build a two-chain tag).
// This is the miner that replaces them for AGC. For each block it:
//
//   1. asks a regtest `monerod` for a block template (`get_block_template`), when `--monerod` is given, or uses a canned Monero
//      template otherwise;
//   2. asks the AGC node for its template through `GetAgcBlockTemplate` (Story 2.6g) with this miner's coinbase output;
//   3. takes the template's merge-mining hash and inserts it into the Monero coinbase as the merge-mining tag (one aux chain: the
//      aux root is the hash itself), then builds the Monero proof-of-work data AGC verifies (`MoneroPowData`);
//   4. submits the block to the AGC node through `SubmitAgcBlock`, and, only if the node accepted it, submits the tagged Monero block
//      to `monerod` (so the Monero chain carries the tag, as a real merge-miner's does).
//
// TWO PATHS (Story 19.11, D-834), and the output names the one used (`pow_path`, and a line on stderr):
//   * `no-hashing` (the default, `--difficulty 1`): it does no hashing. Localnet's difficulty is 1 and the regtest `monerod` runs at
//     fixed difficulty 1, so any nonce is a solution. Where the target is above 1 the node refuses such a block unless luck met it.
//   * `randomx-light` / `randomx-fast` (`--difficulty D`, D above 1; `--fast`, `--threads`): it solves, varying the Monero nonce until
//     the hash reaches D (`agc_node::miner_solve`). The template names the target (Story 19.11b) and the miner solves to it; `--difficulty` only picks the path.
//     A solved nonce meets AGC's target; whether it meets Monero's is not looked at (a regtest `monerod` at difficulty 1 takes any).
//   `--hashrate-seconds S` measures the solver's loop and contacts nothing.
// On either path what is real is what the node verifies: the RandomX proof and the merge-mining data.
//
// It names no AGC block type. The template carries its merge-mining hash, target and chain id (Story 19.11b); the miner calls
// `agc_node::merge_mining_hash_of` to check the template's hash (every block, Story 19.17a) and for a block it restamped (below); the one operation that needs a type (writing the proof of work into the
// template) lives in `agc_node::with_pow_data`, beside the conversions that already hold the types.
//
// THE STAMP (Story 19.17a, D-834, D-914): `--stamp MODE` (`template`, the default, leaves the template's block as it was; `median-plus-one`,
// `limit[:M]`, `spacing:S`: `agc_node::miner_stamp`) writes the mode's stamp into the template's header, read against the parents' stamps the node
// serves (`GetAgcHeaderRange`) and the future-time limit and median count of this miner's own `rules`, and mines the EDITED header's merge-mining
// hash. A mode whose stamp the node would refuse is refused here by name: this miner makes only legal blocks. Each JSON line adds `stamp`,
// `stamp_mode` and `achieved` (the difficulty the solver's hash reached; null on the no-hashing path). `--probe` mines nothing: it prints one line
// with the template's height, target and stamp and the parents' stamps and their median, for the legs' sampler.
//
// ONE-TIME COINBASE KEYS (Story 22.12, D-836): `--coinbase-keys FILE` pays each block to a different key, the one the file names for that block's height
// (the wallet's `coinbase-keys --from H --count N` writes it), so an address no longer lists what a wallet mined. The miner asks the node for its tip, asks for a
// template with the key of the next height, and REFUSES to mine when the file has no key for that height. `[CANDIDATE]`; nothing clears I-9.
//
// One JSON line per mined block goes to stdout, for the scripts that drive it; everything else goes to stderr.
use std::process::ExitCode;

use clap::Parser;
use minotari_app_grpc::tari_rpc::base_node_client::BaseNodeClient;
use serde_json::{Value, json};
use tari_common::configuration::Network;
use agc_node::{
    miner_pow::{MoneroTemplate, build_pow_data},
    miner_solve::{MAX_THREADS, SolveMode, Solver, Work, mine_pow},
    miner_stamp::{StampMode, TIP_MOVED, check_template_hash, now_secs, probe_line, read_parent_stamps, stamp_for, with_stamp_fields},
};
use tari_core::{
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{MoneroBlock, deserialize_monero_block_from_hex, serialize_monero_block_to_hex},
};

#[derive(Parser, Debug)]
#[clap(about = "Mine AGC blocks against an agc_node whose network runs the AGC note model (Story 2.6h)")]
struct Args {
    /// The node's gRPC address, e.g. http://127.0.0.1:28111
    #[clap(long, required_unless_present = "hashrate_seconds")]
    grpc: Option<String>,
    /// The AGC network (decides the merge-mining hash domain and the coinbase format).
    #[clap(long, default_value = "localnet")]
    network: String,
    /// This miner's index: it picks the coinbase output when no wallet's output is given (`--coinbase-pk`).
    #[clap(long, default_value_t = 0, value_parser = clap::value_parser!(u8).range(0..255), conflicts_with = "coinbase_keys")]
    miner_index: u8,
    /// Story 3.3d: pay the coinbase to a WALLET'S output instead of the index's fixed one: the wallet's note key `pk`, 32 bytes as
    /// 64 hex characters (`agc_pay new` prints it as `pk`). A wallet that mines holds a spendable note once the coinbase has matured. Overrides
    /// `--miner-index`; needs `--coinbase-tag`.
    #[clap(long, requires = "coinbase_tag", conflicts_with = "coinbase_keys")]
    coinbase_pk: Option<String>,
    /// Story 3.3d: the coinbase output's 32-byte tag field, 64 hex characters (its first byte is the view tag; a coinbase note is
    /// not found by a scan, so any value does). Needs `--coinbase-pk`.
    #[clap(long, requires = "coinbase_pk", conflicts_with = "coinbase_keys")]
    coinbase_tag: Option<String>,
    /// Story 22.12 (D-836): a file of one-time coinbase keys, one line a height, `HEIGHT PK_HEX TAG_HEX` (`agc-wallet coinbase-keys --from H --count N` writes it).
    /// Each block pays the key of its own height; the miner refuses to mine a height the file does not cover. Conflicts with `--coinbase-pk`, `--coinbase-tag` and
    /// `--miner-index`.
    #[clap(long)]
    coinbase_keys: Option<std::path::PathBuf>,
    /// How many blocks to mine.
    #[clap(long, default_value_t = 1)]
    blocks: u32,
    /// A regtest monerod's address, e.g. http://127.0.0.1:28101. Omitted: a canned Monero template is used and nothing is submitted.
    #[clap(long)]
    monerod: Option<String>,
    /// The Monero address the template pays (regtest; nothing is ever paid).
    #[clap(long)]
    xmr_addr: Option<String>,
    /// Milliseconds to wait between blocks.
    #[clap(long, default_value_t = 0)]
    pause_ms: u64,
    /// The target difficulty to solve each block to. 1 (the default) is the no-hashing path, for a network whose difficulty is 1.
    #[clap(long, default_value_t = 1, value_parser = clap::value_parser!(u64).range(1..))]
    difficulty: u64,
    /// Solve in fast mode: build the RandomX dataset (about 2 GiB of memory, built on one thread for each new seed). Needs
    /// `--difficulty` above 1, or `--hashrate-seconds`.
    #[clap(long)]
    fast: bool,
    /// Solver threads (default: every logical CPU). Needs `--difficulty` above 1, or `--hashrate-seconds`.
    #[clap(long, value_parser = clap::value_parser!(u16).range(1..=MAX_THREADS as i64))]
    threads: Option<u16>,
    /// Measure the solver's hashrate for this many seconds, print one JSON line and exit. No node is contacted.
    #[clap(long, value_parser = clap::value_parser!(u32).range(1..))]
    hashrate_seconds: Option<u32>,
    /// Story 19.17a: the stamp each block carries: `template` (the template's own, the default), `median-plus-one`, `limit` or `limit:M`
    /// (the clock plus the future-time limit, less M seconds, 5 by default) or `spacing:S` (the last parent's stamp plus S seconds). A mode
    /// whose stamp the node would refuse is refused by name.
    #[clap(long, default_value = "template")]
    stamp: StampMode,
    /// Story 19.17a: mine nothing; print one JSON line (the next block's height, its target, the tip's hash, the template's stamp, the
    /// parents' stamps and their median, the future-time limit and the median count) and exit, whatever `--blocks` says. Not with
    /// `--hashrate-seconds`, `--coinbase-keys` or a `--stamp` other than `template`.
    #[clap(long, conflicts_with_all = ["hashrate_seconds", "coinbase_keys"])]
    probe: bool,
}

/// The solver the options ask for, or `None` for the no-hashing path.
fn solver_of(args: &Args) -> Result<Option<Solver>, String> {
    if args.difficulty == 1 && args.hashrate_seconds.is_none() {
        if args.fast || args.threads.is_some() {
            return Err("--fast and --threads are for the solver: give --difficulty above 1 (difficulty 1 does no hashing)".into());
        }
        return Ok(None);
    }
    let mode = if args.fast { SolveMode::Fast } else { SolveMode::Light };
    let threads = match args.threads {
        Some(n) => usize::from(n),
        None => std::thread::available_parallelism().map_or(1, |n| n.get()).min(MAX_THREADS),
    };
    Solver::new(mode, threads).map(Some)
}

/// What the miner says, before its first block, about the path it uses.
fn path_line(solver: Option<&Solver>, difficulty: u64) -> String {
    match solver {
        None => "proof of work: no-hashing (difficulty 1; a node whose target is higher refuses these blocks)".to_string(),
        Some(s) => format!("proof of work: {}, {} thread(s), target difficulty {difficulty}", s.mode().path_name(), s.threads()),
    }
}

/// `--hashrate-seconds`: the mining loop over the canned template, timed.
fn measure_hashrate(args: &Args, seconds: u32) -> Result<(), String> {
    let network: Network = args.network.parse().map_err(|e| format!("--network: {e:?}"))?;
    let rules = BaseNodeConsensusManager::builder(network).build().map_err(|e| e.to_string())?;
    let mut solver = solver_of(args)?.ok_or("no solver")?;
    let (data, _) = build_pow_data(&rules, 1, [0u8; 32], MoneroTemplate::canned()?)?;
    let build = solver.prepare(data.randomx_key())?.unwrap_or_default();
    // The same input in either mode must hash to the same bytes.
    let check_hash = hex::encode(solver.hash_of(&data)?);
    let rate = solver.hashrate(&data, std::time::Duration::from_secs(u64::from(seconds)))?;
    println!(
        "{}",
        json!({"pow_path": solver.mode().path_name(), "threads": solver.threads(), "build_seconds": build.as_secs_f64(),
               "seconds": rate.seconds, "hashes": rate.hashes, "hashes_per_second": rate.hashes_per_second, "check_hash": check_hash})
    );
    Ok(())
}


/// Story 22.12 (T8): the most heights one key file may carry `[ESTIMATE]`.
const MAX_KEY_LINES: usize = 8_192;

/// Story 22.12 (T8): the keys of a `--coinbase-keys` file: heights strictly ascending and contiguous from `first`, each with its `pk` and tag.
#[derive(Debug, Clone, PartialEq, Eq)]
struct KeyFile {
    first: u64,
    /// `(pk, tag_field)`, 32 bytes each, for heights `first`, `first + 1`, ...
    keys: Vec<([u8; 32], [u8; 32])>,
}

/// Parses the text of a key file. A blank line is skipped; every other refusal names its (1-based) line.
fn parse_key_file(text: &str) -> Result<KeyFile, String> {
    let mut first: Option<u64> = None;
    let mut keys: Vec<([u8; 32], [u8; 32])> = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = i + 1;
        let t = raw.trim();
        if t.is_empty() {
            continue;
        }
        if keys.len() >= MAX_KEY_LINES {
            return Err(format!("line {line}: the file has more than {MAX_KEY_LINES} keys; cut it into pieces (agc-wallet coinbase-keys writes at most {MAX_KEY_LINES} at a time)"));
        }
        let parts: Vec<&str> = t.split_whitespace().collect();
        if parts.len() != 3 {
            return Err(format!("line {line}: want `HEIGHT PK_HEX TAG_HEX`, got {} field(s)", parts.len()));
        }
        let height: u64 = parts[0].parse().map_err(|_| format!("line {line}: the height `{}` is not a number", parts[0]))?;
        let pk = hex32("pk", parts[1]).map_err(|e| format!("line {line}: {e}"))?;
        let tag = hex32("tag", parts[2]).map_err(|e| format!("line {line}: {e}"))?;
        // The node refuses a pk that is not a canonical field element; so does the file, by line, before a block is built from it.
        tari_core::agc_service::AgcMinerConfig::from_hex(Some(parts[1]), Some(parts[2])).map_err(|e| format!("line {line}: {e}"))?;
        match first {
            None => first = Some(height),
            Some(f) => {
                let want = f.checked_add(keys.len() as u64).ok_or_else(|| format!("line {line}: the heights run past the largest block height"))?;
                if height != want {
                    let why = if height <= want.saturating_sub(1) { "repeated or descending" } else { "a gap" };
                    return Err(format!("line {line}: height {height} where {want} was expected ({why}); heights must be strictly ascending and contiguous"));
                }
            },
        }
        keys.push((pk.try_into().expect("32 bytes"), tag.try_into().expect("32 bytes")));
    }
    let first = first.ok_or("the key file holds no key")?;
    Ok(KeyFile { first, keys })
}

impl KeyFile {
    /// The last height the file covers.
    fn last(&self) -> u64 {
        // `parse_key_file` checked that `first + len` does not overflow, so this cannot.
        self.first.saturating_add(self.keys.len() as u64 - 1)
    }

    /// The coinbase output of `height`, or the refusal that names that height and the last one the file covers.
    fn coinbase_for(&self, height: u64) -> Result<agc_node::ProtoCoinbase, String> {
        let slot = height.checked_sub(self.first).filter(|i| *i < self.keys.len() as u64);
        match slot {
            Some(i) => {
                let (pk, tag) = &self.keys[i as usize];
                Ok(agc_node::ProtoCoinbase { pk: pk.to_vec(), tag_field: tag.to_vec() })
            },
            None => Err(format!(
                "the key file has no key for height {height} (it covers heights {} to {}): refusing to mine, nothing was mined at that height",
                self.first,
                self.last()
            )),
        }
    }
}

/// How many times a template is asked for again when a block landed between the tip read and the template.
const TEMPLATE_RETRIES: u32 = 3;
/// Story 19.17a: how many times in a row a restamping miner asks again for a block whose parents moved under it (`TIP_MOVED`).
const TIP_MOVED_RETRIES: u32 = 8;

/// Story 22.12 (T8): the template for the next block, paid to the key of the height it turns out to have. `tip` reads the node's tip height; `ask` asks for a
/// template with a coinbase and says the height of the template's header. A template for another height than the key was chosen for is asked for again with the
/// right key, at most [`TEMPLATE_RETRIES`] times, then the miner stops with the error. A height the file does not cover is refused before any template is asked for.
async fn keyed_template<T, TipF, TipFut, AskF, AskFut>(keys: &KeyFile, mut tip: TipF, mut ask: AskF) -> Result<(u64, T), String>
where
    TipF: FnMut() -> TipFut,
    TipFut: std::future::Future<Output = Result<u64, String>>,
    AskF: FnMut(agc_node::ProtoCoinbase) -> AskFut,
    AskFut: std::future::Future<Output = Result<(u64, T), String>>,
{
    let mut want = tip().await?.checked_add(1).ok_or("the node's tip height is at the largest height")?;
    for attempt in 0..=TEMPLATE_RETRIES {
        let paid = keys.coinbase_for(want)?;
        let (got, template) = ask(paid).await?;
        if got == want {
            return Ok((got, template));
        }
        if attempt == TEMPLATE_RETRIES {
            return Err(format!("the template is for height {got} but the key chosen was for height {want}, after {TEMPLATE_RETRIES} new asks: the tip keeps moving"));
        }
        want = got;
    }
    unreachable!("the loop returns on its last turn")
}

/// The coinbase output this run pays: a wallet's `(pk, tag_field)` when given (Story 3.3d), else the index's fixed one.
fn coinbase_of(args: &Args) -> Result<agc_node::ProtoCoinbase, String> {
    match (&args.coinbase_pk, &args.coinbase_tag) {
        (Some(pk), Some(tag)) => Ok(agc_node::ProtoCoinbase { pk: hex32("--coinbase-pk", pk)?, tag_field: hex32("--coinbase-tag", tag)? }),
        (None, None) => Ok(coinbase(args.miner_index)),
        // clap's `requires` already refuses this; kept so the function is total on its own.
        _ => Err("--coinbase-pk and --coinbase-tag go together".into()),
    }
}

/// Exactly 32 bytes from exactly 64 hex characters, or a message naming the option.
fn hex32(option: &str, text: &str) -> Result<Vec<u8>, String> {
    let bytes = hex::decode(text).map_err(|e| format!("{option}: not hex ({e})"))?;
    if bytes.len() != 32 {
        return Err(format!("{option}: {} bytes, want 32 (64 hex characters)", bytes.len()));
    }
    Ok(bytes)
}

fn coinbase(index: u8) -> agc_node::ProtoCoinbase {
    // The wire shape is `pk` (32 bytes) and `tag_field` (32 bytes). A localnet miner has no wallet, so both are derived from its index.
    let mut pk = vec![0u8; 32];
    // `--miner-index` stops at 254, so `index + 1` is never 0 (an all-zero key) and two indices never share a key.
    pk[31] = index + 1;
    agc_node::ProtoCoinbase { pk, tag_field: vec![index + 1; 32] }
}

async fn monero_template(http: &reqwest::Client, url: Option<&str>, addr: Option<&str>) -> Result<MoneroTemplate, String> {
    let Some(url) = url else {
        return MoneroTemplate::canned();
    };
    let addr = addr.ok_or("--xmr-addr is required with --monerod")?;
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

async fn submit_to_monerod(http: &reqwest::Client, url: &str, block: &MoneroBlock) -> Result<(), String> {
    let hex = serialize_monero_block_to_hex(block).map_err(|e| e.to_string())?;
    let body = json!({"jsonrpc": "2.0", "id": "0", "method": "submit_block", "params": [hex]});
    let resp: Value = http
        .post(format!("{}/json_rpc", url.trim_end_matches('/')))
        .json(&body)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    if resp["error"].is_null() { Ok(()) } else { Err(resp["error"].to_string()) }
}

/// Story 19.17a: `--probe` reads the template as it stands; a stamp mode would be ignored, so it is refused (clap refuses the other two conflicts).
fn check_probe_args(args: &Args) -> Result<(), String> {
    if args.probe && args.stamp.edits_the_block() {
        return Err(format!("--probe reads the template as it stands and mines nothing: --stamp {} is refused with it", args.stamp.name()));
    }
    Ok(())
}

async fn run(args: Args) -> Result<(), String> {
    check_probe_args(&args)?;
    if let Some(seconds) = args.hashrate_seconds {
        return measure_hashrate(&args, seconds);
    }
    let mut solver = if args.probe { None } else { solver_of(&args)? };
    if !args.probe {
        eprintln!("agc_miner: {}", path_line(solver.as_ref(), args.difficulty));
    }
    let grpc = args.grpc.clone().ok_or("--grpc is required")?;
    let network: Network = args.network.parse().map_err(|e| format!("--network: {e:?}"))?;
    let rules = BaseNodeConsensusManager::builder(network).build().map_err(|e| e.to_string())?;
    let mut node = BaseNodeClient::connect(grpc.clone()).await.map_err(|e| format!("cannot reach {grpc}: {e}"))?;
    // A `monerod` that accepts the connection and never answers must not hang the miner (and with it a live test) for ever.
    let http = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("cannot build the HTTP client: {e}"))?;
    let key_file = match &args.coinbase_keys {
        Some(path) => {
            let text = std::fs::read_to_string(path).map_err(|e| format!("--coinbase-keys {}: {e}", path.display()))?;
            let kf = parse_key_file(&text).map_err(|e| format!("--coinbase-keys {}: {e}", path.display()))?;
            eprintln!("agc_miner: one-time coinbase keys for heights {} to {}", kf.first, kf.last());
            Some(kf)
        },
        None => None,
    };
    let paid = if key_file.is_some() { agc_node::ProtoCoinbase { pk: vec![], tag_field: vec![] } } else { coinbase_of(&args)? };
    // Story 19.17a: `--probe` (never with `--coinbase-keys`): one template, one line, before and whatever the block loop.
    if args.probe {
        let answer = node.get_agc_block_template(paid.clone()).await.map_err(|e| format!("template: {} ({})", e.message(), e.code()))?.into_inner();
        let header = answer.block.as_ref().and_then(|b| b.header.as_ref()).ok_or("the node sent a template with no block or no header")?;
        let (height, template_stamp, prev_hash) = (header.height, header.timestamp, header.prev_hash.clone());
        let constants = rules.consensus_constants(height);
        let median_count = constants.median_timestamp_count();
        let parents = read_parent_stamps(&mut node, network, height, &prev_hash, median_count).await?;
        // The target the miner would solve to: the node's when it names one, else `--difficulty`.
        let target = if answer.target_difficulty > 0 { answer.target_difficulty } else { args.difficulty };
        println!("{}", probe_line(height, target, &prev_hash, template_stamp, &parents, constants.future_time_limit_seconds(), median_count));
        return Ok(());
    }
    // Story 19.17a: a restamping miner reads the parents after the template; another miner can move the tip in between (`TIP_MOVED`), and then
    // this block is asked for again, at most `TIP_MOVED_RETRIES` times in a row, never counted as mined.
    let mut tip_moved = 0u32;
    let mut n = 0u32;
    while n < args.blocks {
        let answer = match &key_file {
            None => node
                .get_agc_block_template(paid.clone())
                .await
                .map_err(|e| format!("template: {} ({})", e.message(), e.code()))?
                .into_inner(),
            Some(keys) => {
                let tip_node = node.clone();
                let tip = move || {
                    let mut c = tip_node.clone();
                    async move {
                        let r = c
                            .get_agc_public_notes(minotari_app_grpc::tari_rpc::AgcPublicNotesRequest { start_height: 0, end_height: 0 })
                            .await
                            .map_err(|e| format!("tip: {} ({})", e.message(), e.code()))?;
                        Ok::<u64, String>(r.into_inner().tip_height)
                    }
                };
                let ask_node = node.clone();
                let ask = move |cb: agc_node::ProtoCoinbase| {
                    let mut c = ask_node.clone();
                    async move {
                        let a = c.get_agc_block_template(cb).await.map_err(|e| format!("template: {} ({})", e.message(), e.code()))?.into_inner();
                        let h = a.block.as_ref().and_then(|b| b.header.as_ref()).map(|h| h.height).ok_or("the node sent a template with no block or no header")?;
                        Ok::<(u64, _), String>((h, a))
                    }
                };
                keyed_template(keys, tip, ask).await?.1
            },
        };
        let mut block = answer.block.ok_or("the node sent a template with no block")?;
        let (height, template_stamp, prev_hash) =
            block.header.as_ref().map(|h| (h.height, h.timestamp, h.prev_hash.clone())).ok_or("template has no header")?;
        // Story 19.17a: the stamp rules of this height, from this miner's own rules (read, never typed).
        let constants = rules.consensus_constants(height);
        let (future_time_limit, median_count) = (constants.future_time_limit_seconds(), constants.median_timestamp_count());
        let monero = monero_template(&http, args.monerod.as_deref(), args.xmr_addr.as_deref()).await?;
        if answer.degraded {
            eprintln!("note: the node DEGRADED this template to coinbase-only after dropping {} payment(s)", answer.payments_dropped);
        }
        // Story 19.11b: the template carries the merge-mining hash, the target and the chain id; this miner mines the template's hash unless it
        // restamps the block (Story 19.17a), and only checks it otherwise.
        let mut mm_hash = <[u8; 32]>::try_from(answer.merge_mining_hash.as_slice())
            .map_err(|_| format!("the template's merge-mining hash is {} bytes, not 32 (an older node? it must serve Story 19.11b)", answer.merge_mining_hash.len()))?;
        if answer.chain_id.len() != 32 {
            return Err(format!("the template's chain id is {} bytes, not 32", answer.chain_id.len()));
        }
        // Story 19.17a: the miner's own merge-mining hash of the UNEDITED template must be the node's, or the two disagree on the network and a
        // restamped block's hash would be this miner's alone.
        check_template_hash(agc_node::merge_mining_hash_of(&block, network)?, &answer.merge_mining_hash)?;
        // Story 19.17a: a mode other than `template` writes its stamp into the header, and the edited header has its own merge-mining hash.
        let mut stamp = template_stamp;
        if args.stamp.edits_the_block() {
            let parents = match read_parent_stamps(&mut node, network, height, &prev_hash, median_count).await {
                Err(e) if e.contains(TIP_MOVED) && tip_moved < TIP_MOVED_RETRIES => {
                    tip_moved += 1;
                    eprintln!("agc_miner: height {height}: {e} (a new template, {tip_moved} of {TIP_MOVED_RETRIES})");
                    continue;
                },
                other => other?,
            };
            stamp = stamp_for(args.stamp, &parents, now_secs()?, future_time_limit, median_count, template_stamp)?;
            mm_hash = agc_node::restamp_block!(block, stamp, network)?;
        }
        // The node's own target when it names one; `--difficulty` only picks the path (1: no hashing).
        let target = if answer.target_difficulty > 0 { answer.target_difficulty } else { args.difficulty };
        if solver.is_none() && target > 1 {
            eprintln!("note: the node's target is {target}: the no-hashing path will not meet it (give --difficulty above 1 to solve)");
        }
        let pow_path = solver.as_ref().map_or("no-hashing", |s| s.mode().path_name());
        let solving = std::time::Instant::now();
        // The solve blocks this thread; `block_in_place` hands the runtime's other work (the gRPC connection) to another.
        let pow = tokio::task::block_in_place(|| {
            let work = match solver.as_mut() {
                None => Work::NoHashing,
                Some(solver) => Work::RandomX { solver, difficulty: target },
            };
            mine_pow(&rules, height, mm_hash, monero, work)
        })?;
        if let Some(s) = pow.solution {
            eprintln!(
                "agc_miner: height {height} solved: nonce {}, difficulty {} (target {}), {} hashes in {:.1} s",
                s.nonce,
                s.achieved,
                target,
                s.hashes,
                solving.elapsed().as_secs_f64()
            );
        }
        let mblock = pow.monero_block;
        let mined = agc_node::with_pow_data(block, pow.pow_data)?;
        // Story 14.9: the block's measured weight, by the tool that built it. Additive output only: nothing the node accepts changes. The block hash binds
        // `body_root`, so one measurement covers every node's copy.
        let measured = agc_node::measure_block(&mined)?;
        let accepted = node
            .submit_agc_block(mined)
            .await
            .map_err(|e| format!("submit at height {height}: {} ({})", e.message(), e.code()))?
            .into_inner();
        let monero_note = if let Some(url) = &args.monerod {
            match submit_to_monerod(&http, url, &mblock).await {
                Ok(()) => "accepted".to_string(),
                Err(e) => format!("refused: {e}"),
            }
        } else {
            "not submitted".to_string()
        };
        let line = json!({"pow_path": pow_path, "height": accepted.height, "hash": hex::encode(&accepted.block_hash), "degraded": answer.degraded, "payments_dropped": answer.payments_dropped, "monerod": monero_note,
                   "block_bytes": measured.block_bytes, "header_bytes": measured.header_bytes, "payments": measured.payments, "two_input_payments": measured.two_input_payments,
                   "other_list_items": measured.other_list_items});
        // Story 19.17a: the stamp, its mode and the solver's achieved difficulty, added to the line.
        println!("{}", with_stamp_fields(line, stamp, args.stamp, pow.solution.map(|s| s.achieved)));
        if n + 1 < args.blocks && args.pause_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(args.pause_ms)).await;
        }
        tip_moved = 0;
        n += 1;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn story_19_11_the_difficulty_picks_the_path_and_the_output_names_it() {
        let parse = |extra: &[&str]| {
            let mut v = vec!["agc_miner", "--grpc", "http://x"];
            v.extend_from_slice(extra);
            Args::try_parse_from(v)
        };
        // The options every script passes today: no hashing, as before.
        let args = parse(&[]).unwrap();
        assert!(solver_of(&args).unwrap().is_none());
        assert!(path_line(None, args.difficulty).contains("no-hashing"));
        // A solver option without a target to solve to is refused, never silently ignored.
        for extra in [&["--fast"][..], &["--threads", "2"], &["--difficulty", "1", "--fast"]] {
            assert!(solver_of(&parse(extra).unwrap()).err().expect("refused").contains("--difficulty above 1"), "{extra:?}");
        }
        assert!(parse(&["--difficulty", "0"]).is_err() && parse(&["--difficulty", "9", "--threads", "0"]).is_err());
        let args = parse(&["--difficulty", "100", "--threads", "3"]).unwrap();
        let solver = solver_of(&args).unwrap().expect("a solver");
        assert_eq!((solver.mode(), solver.threads()), (SolveMode::Light, 3));
        assert_eq!(path_line(Some(&solver), 100), "proof of work: randomx-light, 3 thread(s), target difficulty 100");
        // `--fast` picks the mode; no dataset is built until a block is solved.
        let solver = solver_of(&parse(&["--difficulty", "2", "--fast"]).unwrap()).unwrap().expect("a solver");
        assert_eq!(solver.mode().path_name(), "randomx-fast");
        // Measuring needs no node.
        let args = Args::try_parse_from(["agc_miner", "--hashrate-seconds", "5"]).unwrap();
        assert!(args.grpc.is_none() && solver_of(&args).unwrap().is_some());
        assert!(Args::try_parse_from(["agc_miner"]).is_err());
    }

    #[test]
    fn story_19_17_the_stamp_and_probe_options_parse_and_conflict_by_name() {
        let parse = |extra: &[&str]| {
            let mut v = vec!["agc_miner", "--grpc", "http://x"];
            v.extend_from_slice(extra);
            Args::try_parse_from(v)
        };
        // no --stamp: the template's stamp, every existing caller unchanged
        let args = parse(&[]).unwrap();
        assert_eq!(args.stamp, StampMode::Template);
        assert!(!args.probe && check_probe_args(&args).is_ok());
        assert_eq!(parse(&["--stamp", "spacing:60"]).unwrap().stamp, StampMode::Spacing { secs: 60 });
        assert!(parse(&["--stamp", "sometime"]).is_err(), "an unknown mode is refused by the parser");
        // --probe alone, and with --stamp template
        assert!(check_probe_args(&parse(&["--probe"]).unwrap()).is_ok());
        assert!(check_probe_args(&parse(&["--probe", "--stamp", "template"]).unwrap()).is_ok());
        // --probe conflicts: --hashrate-seconds and --coinbase-keys by the parser, a stamp mode by name
        assert!(Args::try_parse_from(["agc_miner", "--probe", "--hashrate-seconds", "3"]).is_err());
        assert!(parse(&["--probe", "--hashrate-seconds", "3"]).is_err());
        assert!(parse(&["--probe", "--coinbase-keys", "f"]).is_err());
        for mode in ["median-plus-one", "limit", "spacing:60"] {
            let e = check_probe_args(&parse(&["--probe", "--stamp", mode]).unwrap()).unwrap_err();
            assert!(e.contains("--probe") && e.contains(mode), "{mode}: {e}");
        }
    }

    #[test]
    fn a_wallets_coinbase_output_replaces_the_fixed_one_and_must_be_32_bytes() {
        let args = |pk: Option<&str>, tag: Option<&str>| {
            let mut v = vec!["agc_miner", "--grpc", "http://x"];
            if let Some(p) = pk {
                v.extend(["--coinbase-pk", p]);
            }
            if let Some(t) = tag {
                v.extend(["--coinbase-tag", t]);
            }
            Args::try_parse_from(v)
        };
        let (pk, tag) = ("11".repeat(32), "22".repeat(32));
        let c = coinbase_of(&args(Some(&pk), Some(&tag)).unwrap()).unwrap();
        assert_eq!((c.pk, c.tag_field), (vec![0x11; 32], vec![0x22; 32]));
        // Neither: the index's fixed output, as before.
        let c = coinbase_of(&args(None, None).unwrap()).unwrap();
        assert_eq!(c.pk[31], 1);
        // One without the other is refused by the parser; a wrong length or non-hex by name.
        assert!(args(Some(&pk), None).is_err() && args(None, Some(&tag)).is_err());
        assert!(coinbase_of(&args(Some(&"11".repeat(31)), Some(&tag)).unwrap()).unwrap_err().contains("--coinbase-pk: 31 bytes"));
        assert!(coinbase_of(&args(Some(&pk), Some("zz")).unwrap()).unwrap_err().contains("--coinbase-tag: not hex"));
    }

    #[test]
    fn story_22_12_the_miner_pays_the_key_of_the_height_it_mines_and_refuses_when_the_file_runs_out() {
        let pk = |n: u8| format!("{:02x}", n).repeat(32);
        let tag = "00".repeat(32);
        let good = format!("5 {} {tag}\n6 {} {tag}\n\n7 {} {tag}\n", pk(1), pk(2), pk(3));
        let kf = parse_key_file(&good).unwrap();
        assert_eq!((kf.first, kf.last()), (5, 7));
        assert_eq!(kf.coinbase_for(6).unwrap().pk, vec![2u8; 32]);
        // The parser's refusals, each naming the line.
        let refused = |text: &str, want: &str| {
            let e = parse_key_file(text).expect_err(text);
            assert!(e.contains(want), "{e} should contain {want}");
        };
        refused(&format!("5 {} {tag} extra\n", pk(1)), "line 1: want");
        refused(&format!("x {} {tag}\n", pk(1)), "line 1: the height");
        refused(&format!("5 {} {tag}\n7 {} {tag}\n", pk(1), pk(2)), "line 2: height 7 where 6 was expected");
        refused(&format!("5 {} {tag}\n5 {} {tag}\n", pk(1), pk(2)), "line 2: height 5 where 6 was expected");
        refused(&format!("5 {} {tag}\n4 {} {tag}\n", pk(1), pk(2)), "line 2");
        refused(&format!("5 {} {tag}\n", "ff".repeat(32)), "line 1: the miner pk is not a canonical field element");
        refused(&format!("5 {} {tag}\n", "11".repeat(31)), "line 1: pk");
        refused("", "no key");
        let big: String = (1..=(MAX_KEY_LINES as u64 + 1)).map(|h| format!("{h} {} {tag}\n", pk(1))).collect();
        refused(&big, &format!("line {}", MAX_KEY_LINES + 1));
        let exactly: String = (1..=MAX_KEY_LINES as u64).map(|h| format!("{h} {} {tag}\n", pk(1))).collect();
        assert_eq!(parse_key_file(&exactly).unwrap().keys.len(), MAX_KEY_LINES);
        // The file's last height is mined; the next is refused with the two heights named, and nothing is asked of the node.
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        rt.block_on(async {
            let asked = std::cell::Cell::new(0u32);
            let run = |tip: u64| {
                let kf = kf.clone();
                let asked = &asked;
                async move {
                    keyed_template(&kf, || async move { Ok(tip) }, |cb| async move {
                        asked.set(asked.get() + 1);
                        Ok((tip + 1, cb.pk))
                    })
                    .await
                }
            };
            let (h, paid) = run(6).await.unwrap();
            assert_eq!((h, paid), (7, vec![3u8; 32]));
            let before = asked.get();
            let e = run(7).await.unwrap_err();
            assert!(e.contains("height 8") && e.contains("5 to 7") && e.contains("refusing to mine"), "{e}");
            assert_eq!(asked.get(), before, "no template was asked for a height the file does not cover");
            let e = run(2).await.unwrap_err();
            assert!(e.contains("height 3"), "{e}");
        });
        // The options conflict with the one-key paths.
        for extra in [&["--coinbase-pk", "11", "--coinbase-tag", "22"][..], &["--miner-index", "3"]] {
            let mut v = vec!["agc_miner", "--grpc", "http://x", "--coinbase-keys", "f"];
            v.extend_from_slice(extra);
            assert!(Args::try_parse_from(v).is_err(), "{extra:?}");
        }
        // The one-key path is unchanged.
        assert!(Args::try_parse_from(["agc_miner", "--grpc", "http://x", "--miner-index", "3"]).is_ok());
    }

    #[test]
    fn story_22_12_a_template_for_another_height_than_the_key_is_asked_again() {
        let tag = "00".repeat(32);
        let text: String = (1..=10u64).map(|h| format!("{h} {} {tag}\n", format!("{:02x}", h as u8).repeat(32))).collect();
        let kf = parse_key_file(&text).unwrap();
        let rt = tokio::runtime::Builder::new_current_thread().build().unwrap();
        rt.block_on(async {
            // A block lands between the tip read (3) and the template: the first ask (key of 4) is answered with height 5, so the key of 5 is asked.
            let calls = std::cell::RefCell::new(Vec::<u8>::new());
            let heights = std::cell::RefCell::new(vec![5u64, 5].into_iter());
            let got = keyed_template(&kf, || async { Ok(3) }, |cb| {
                calls.borrow_mut().push(cb.pk[0]);
                let h = heights.borrow_mut().next().unwrap();
                async move { Ok((h, ())) }
            })
            .await
            .unwrap();
            assert_eq!(got.0, 5);
            assert_eq!(*calls.borrow(), vec![4, 5], "the second ask carries the key of the height the template turned out to have");
            // The tip never stops moving: three new asks, then the error.
            let n = std::cell::Cell::new(0u64);
            let e = keyed_template(&kf, || async { Ok(0) }, |_cb| {
                n.set(n.get() + 1);
                let h = n.get() + 1;
                async move { Ok((h + 1, ())) }
            })
            .await
            .unwrap_err();
            assert_eq!(n.get(), 1 + TEMPLATE_RETRIES as u64);
            assert!(e.contains("keeps moving"), "{e}");
        });
    }
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Args::parse()).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("agc_miner: {e}");
            ExitCode::FAILURE
        },
    }
}
