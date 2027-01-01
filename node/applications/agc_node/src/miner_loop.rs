// Copyright 2026. The AggoraCoin Project
//
// Story 25.10 (DW-1393): **the miner keeps mining.** The loop of `agc_miner`, with what it waits out and what stops it.
//
// WAITED OUT (a retry after a backoff of 1, 2, 4, ... up to 30 s). Each kind is said once, and "mining again" once, when an attempt
// gets past where the trouble arose: the node, the Monero daemon and the keys when a solve begins; the solver and the tip when a solve
// succeeds; a refused or untaken block only when one is accepted, and until then the waits keep growing.
//   * the node: unreachable, starting up, restarting, busy, silent, or failing on its own side;
//   * the Monero daemon: unreachable, silent, slow, an HTTP or JSON-RPC error, a template that does not decode;
//   * a block the node refuses (the next attempt builds new work);
//   * a key file that starts above the next height (a node catching up);
//   * a solver that fails after it has worked once in this run.
// STOPS THE MINER (waiting cannot repair it):
//   * a block that does not pay the coinbase output asked for, judged before any work on it, and again before it is submitted;
//   * a wrong network: the node's merge-mining hash of its own template is not this miner's, or this build cannot read the template;
//   * a node that does not serve the AGC methods (`unimplemented`) or does not allow them (`permission_denied`), or serves a template
//     older than this miner reads. The same holds for the block the built-in template's seed is made from (`--monerod` left out, on
//     MainNet and TestNet); a node that is only busy or does not have that block yet is waited for. Another seed is never used in its place;
//   * a bad key: the node refuses the coinbase before it has ever served this run a template, or the key file has run out;
//   * a bad Monero address (`get_block_template` error -4 or -12);
//   * a refused argument: a stamp mode the chain would refuse, a solver that cannot start (`--fast` with too little memory).
// A NEW TIP drops the work in hand at once (the tip is asked every second while a solve runs).
// `--fail-fast` (the test scripts) stops at the first failure of any kind and watches no tip, as before this story.
//
// This file names no AGC block type (the reachability guard, D-852). Nothing a node accepts depends on it.
use std::{
    collections::HashSet,
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use minotari_app_grpc::tari_rpc;
use serde_json::{Value, json};
use tari_common::configuration::Network;
use tari_core::{
    consensus::BaseNodeConsensusManager,
    proof_of_work::monero_rx::{MoneroBlock, deserialize_monero_block_from_hex, serialize_monero_block_to_hex},
};
use tonic::{Code, Status};

pub use crate::grpc::agc_blocks::{ProtoBlock, ProtoCoinbase, ProtoTemplate};
use crate::{
    miner_pow::{MoneroTemplate, built_in_seed_block},
    miner_solve::{Solver, Work, mine_pow_until},
    miner_stamp::{StampMode, TIP_MOVED, check_template_hash, now_secs, stamp_for, with_stamp_fields},
};

/// The first wait after a failure; each further one is twice the last.
pub const BACKOFF_FIRST: Duration = Duration::from_secs(1);
/// The longest wait.
pub const BACKOFF_MAX: Duration = Duration::from_secs(30);
/// How often the tip is asked while a solve runs.
pub const TIP_POLL: Duration = Duration::from_secs(1);
/// The longest a Monero daemon may take to answer.
pub const MONEROD_TIMEOUT: Duration = Duration::from_secs(60);
/// The longest a node may take to answer (a submit waits for the block to be applied).
pub const NODE_TIMEOUT: Duration = Duration::from_secs(120);
/// Story 19.17a: how many times in a row a new template is asked for at once when the tip moved under it (`TIP_MOVED`).
const TIP_MOVED_RETRIES: u32 = 8;
/// The node's words for a block built on a tip that is no longer the tip.
const STALE_BLOCK: &str = "cannot follow the tip";

/// What is being waited for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Trouble {
    Node,
    /// The node served a template and then did not take the block, for a reason of its own.
    Submit,
    /// The node keeps naming a tip that is not its own template's parent.
    Tip,
    Monero,
    Refused,
    Keys,
    Solver,
}

impl Trouble {
    fn what(self) -> &'static str {
        match self {
            Trouble::Node => "the node does not answer as it should",
            Trouble::Submit => "the node did not take the block",
            Trouble::Tip => "the node keeps naming a tip that is not its template's parent",
            Trouble::Monero => "the Monero daemon does not answer as it should",
            Trouble::Refused => "the node refused the block",
            Trouble::Keys => "there is no coinbase key for this height yet",
            Trouble::Solver => "the solver failed",
        }
    }
}

/// Why an attempt at a block gave no block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// Waiting cannot repair it: the miner stops.
    Fatal(String),
    /// Wait and try again.
    Retry(Trouble, String),
    /// The tip moved between two reads: ask again at once, a few times; after that it is this trouble.
    TipMoved(Trouble, String),
    /// The work in hand, on this parent, was dropped for a new tip.
    Dropped(Vec<u8>),
}

/// A refusal by the node of one of the miner's requests.
fn node_fault(what: &str, status: &Status) -> Fault {
    let message = format!("{what}: {} ({})", status.message(), status.code());
    match status.code() {
        Code::Unimplemented | Code::PermissionDenied | Code::Unauthenticated => Fault::Fatal(message),
        _ => Fault::Retry(Trouble::Node, message),
    }
}

/// A refused template request. `had_template`: this run has been served a template before, so its coinbase was good.
pub fn template_fault(status: &Status, had_template: bool) -> Fault {
    if status.code() == Code::InvalidArgument && !had_template {
        return Fault::Fatal(format!("template: {} ({})", status.message(), status.code()));
    }
    node_fault("template", status)
}

/// A refused submit.
fn submit_fault(height: u64, status: &Status, fail_fast: bool) -> Fault {
    let what = format!("submit at height {height}");
    let message = format!("{what}: {} ({})", status.message(), status.code());
    match status.code() {
        Code::InvalidArgument if !fail_fast && status.message().contains(STALE_BLOCK) => Fault::TipMoved(Trouble::Submit, message),
        Code::InvalidArgument => Fault::Retry(Trouble::Refused, message),
        _ => match node_fault(&what, status) {
            Fault::Retry(_, message) => Fault::Retry(Trouble::Submit, message),
            fault => fault,
        },
    }
}

/// The waits after failures in a row.
#[derive(Debug)]
pub struct Backoff {
    first: Duration,
    max: Duration,
    next: Duration,
}

impl Backoff {
    pub fn new(first: Duration, max: Duration) -> Self {
        Self { first, max, next: first }
    }

    pub fn next_wait(&mut self) -> Duration {
        let wait = self.next.min(self.max);
        self.next = wait.saturating_mul(2);
        wait
    }

    pub fn reset(&mut self) {
        self.next = self.first;
    }
}

/// What has been said and not yet taken back, so that nothing is said twice.
#[derive(Debug, Default)]
struct Health {
    said: HashSet<Trouble>,
    failures: u64,
}

impl Health {
    fn fault(&mut self, trouble: Trouble, message: &str) -> Option<String> {
        self.failures = self.failures.saturating_add(1);
        self.said.insert(trouble).then(|| format!("{}: {message}. The miner goes on trying.", trouble.what()))
    }

    /// An attempt got past where `past` arise. The words to say when that leaves nothing wrong: the waits then start again.
    fn past(&mut self, past: &[Trouble], backoff: &mut Backoff) -> Option<String> {
        let mut cleared = false;
        for trouble in past {
            cleared |= self.said.remove(trouble);
        }
        (cleared && self.said.is_empty()).then(|| self.again(backoff))
    }

    /// A block was accepted: nothing is wrong.
    fn accepted(&mut self, backoff: &mut Backoff) -> Option<String> {
        backoff.reset();
        let wrong = !self.said.is_empty();
        self.said.clear();
        let words = self.again(backoff);
        wrong.then_some(words)
    }

    fn again(&mut self, backoff: &mut Backoff) -> String {
        backoff.reset();
        format!("mining again, after {} failed attempt(s)", std::mem::take(&mut self.failures))
    }
}

/// Where the Monero template comes from: a daemon, or (with no URL) the canned one.
pub struct Monerod {
    http: reqwest::Client,
    url: Option<String>,
    addr: String,
}

impl Monerod {
    /// Refuses a URL that is none and a daemon without an address.
    pub fn new(url: Option<&str>, addr: Option<&str>, timeout: Duration) -> Result<Self, String> {
        if let Some(url) = url {
            let parsed = reqwest::Url::parse(url).map_err(|e| format!("--monerod {url}: {e}"))?;
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(format!("--monerod {url}: not an http or https address"));
            }
            if addr.is_none() {
                return Err("--xmr-addr is required with --monerod".into());
            }
        }
        // A daemon that accepts the connection and never answers must not hang the miner for ever.
        let http = reqwest::Client::builder().timeout(timeout).build().map_err(|e| format!("cannot build the HTTP client: {e}"))?;
        Ok(Self { http, url: url.map(|u| format!("{}/json_rpc", u.trim_end_matches('/'))), addr: addr.unwrap_or_default().to_string() })
    }

    async fn call(&self, url: &str, body: &Value) -> Result<Value, reqwest::Error> {
        self.http.post(url).json(body).send().await?.error_for_status()?.json().await
    }

    /// No daemon was named: the template is the miner's own.
    pub fn is_built_in(&self) -> bool {
        self.url.is_none()
    }

    pub async fn template(&self) -> Result<MoneroTemplate, Fault> {
        let Some(url) = &self.url else {
            return MoneroTemplate::canned().map_err(Fault::Fatal);
        };
        let retry = |e: String| Fault::Retry(Trouble::Monero, e);
        let body = json!({"jsonrpc": "2.0", "id": "0", "method": "get_block_template", "params": {"wallet_address": self.addr, "reserve_size": 60}});
        let resp = self.call(url, &body).await.map_err(|e| retry(format!("monerod: {e}")))?;
        if !resp["error"].is_null() {
            let message = format!("monerod get_block_template: {}", resp["error"]);
            // monerod's own codes: -4 wrong wallet address, -12 mining to a subaddress.
            return Err(match resp["error"]["code"].as_i64() {
                Some(-4 | -12) => Fault::Fatal(format!("--xmr-addr is refused: {message}")),
                _ => retry(message),
            });
        }
        let blob = resp["result"]["blocktemplate_blob"].as_str().ok_or_else(|| retry("monerod gave no blocktemplate_blob".into()))?;
        let seed_hex = resp["result"]["seed_hash"].as_str().ok_or_else(|| retry("monerod gave no seed_hash".into()))?.to_string();
        let block = deserialize_monero_block_from_hex(blob).map_err(|e| retry(format!("monerod's template does not decode: {e}")))?;
        Ok(MoneroTemplate { block, seed_hex })
    }

    /// The tagged Monero block, after the node accepted the AGC one. The answer goes in the block's JSON line and stops nothing.
    async fn submit(&self, block: &MoneroBlock) -> String {
        let Some(url) = &self.url else {
            return "not submitted".to_string();
        };
        let answer = async {
            let hex = serialize_monero_block_to_hex(block).map_err(|e| e.to_string())?;
            let body = json!({"jsonrpc": "2.0", "id": "0", "method": "submit_block", "params": [hex]});
            let resp = self.call(url, &body).await.map_err(|e| e.to_string())?;
            if resp["error"].is_null() { Ok(()) } else { Err(resp["error"].to_string()) }
        };
        match answer.await {
            Ok(()) => "accepted".to_string(),
            Err(e) => format!("refused: {e}"),
        }
    }
}

/// Answers where the tip is, while a solve runs. `None`: it does not say.
pub trait TipSource: Send + 'static {
    fn tip_hash(&mut self) -> impl Future<Output = Option<Vec<u8>>> + Send;
}

/// The node, as the loop asks it.
pub trait MinerNode {
    type Tip: TipSource;

    /// The template of the next block, and the coinbase output it was asked for, which the loop holds the block to. `had_template`: see
    /// [`template_fault`].
    fn template(&mut self, had_template: bool) -> impl Future<Output = Result<(ProtoTemplate, ProtoCoinbase), Fault>>;
    /// The parents' stamps of the block at `height` (only asked by a miner that restamps).
    fn parent_stamps(&mut self, height: u64, prev_hash: &[u8], count: usize) -> impl Future<Output = Result<Vec<u64>, String>>;
    fn submit(&mut self, block: ProtoBlock) -> impl Future<Output = Result<tari_rpc::AgcSubmitResponse, Status>>;
    /// The hash of the block at `height` on the node's chain (only asked for the built-in template's seed).
    fn block_hash(&mut self, height: u64) -> impl Future<Output = Result<[u8; 32], Status>>;
    fn tip_source(&self) -> Self::Tip;
}

/// The hash of the block at `height` in a node's answer to a public-note read.
pub fn hash_in(answer: &tari_rpc::AgcPublicNotesResponse, height: u64) -> Result<[u8; 32], Status> {
    let found = answer.blocks.iter().find(|b| b.height == height);
    let found = found.ok_or_else(|| Status::not_found(format!("the node has no block at height {height} (its tip is {})", answer.tip_height)))?;
    <[u8; 32]>::try_from(found.hash.as_slice()).map_err(|_| Status::internal(format!("the node's hash is {} bytes, not 32", found.hash.len())))
}

/// What the loop is told.
#[derive(Debug, Clone)]
pub struct LoopConfig {
    pub network: Network,
    pub blocks: u32,
    pub difficulty: u64,
    pub stamp: StampMode,
    pub pause: Duration,
    pub fail_fast: bool,
    pub backoff_first: Duration,
    pub backoff_max: Duration,
    pub tip_poll: Duration,
}

/// What this run has learned.
struct Seen {
    health: Health,
    backoff: Backoff,
    template: bool,
    solved: bool,
    target_note: bool,
    /// The height and hash of the block the built-in template's seed was last made from.
    seed_block: Option<(u64, [u8; 32])>,
}

/// Mines `config.blocks` blocks. `out` takes each block's JSON line, `say` the words for the person.
pub async fn mine_blocks<N: MinerNode>(
    config: &LoopConfig,
    rules: &BaseNodeConsensusManager,
    node: &mut N,
    monerod: &Monerod,
    mut solver: Option<&mut Solver>,
    mut out: impl FnMut(Value),
    mut say: impl FnMut(String),
) -> Result<(), String> {
    let mut seen = Seen {
        health: Health::default(),
        backoff: Backoff::new(config.backoff_first, config.backoff_max),
        template: false,
        solved: false,
        target_note: false,
        seed_block: None,
    };
    // The parent of the last work dropped for a new tip, while nothing else has happened since.
    let mut dropped_on: Option<Vec<u8>> = None;
    let mut tip_moved = 0u32;
    let mut n = 0u32;
    while n < config.blocks {
        let attempt = mine_one(config, rules, node, monerod, solver.as_deref_mut(), &mut seen, &mut say).await;
        let (trouble, message) = match attempt {
            Ok(line) => {
                if let Some(words) = seen.health.accepted(&mut seen.backoff) {
                    say(words);
                }
                out(line);
                dropped_on = None;
                tip_moved = 0;
                n += 1;
                if n < config.blocks && !config.pause.is_zero() {
                    tokio::time::sleep(config.pause).await;
                }
                continue;
            },
            Err(Fault::Fatal(message)) => return Err(message),
            // A new parent is a new tip. The same parent again is a node that disagrees with itself: waited out like any trouble.
            Err(Fault::Dropped(parent)) if dropped_on.as_ref() != Some(&parent) => {
                dropped_on = Some(parent);
                say("the tip moved: the work in hand is dropped".to_string());
                continue;
            },
            Err(Fault::Dropped(_)) => (Trouble::Tip, "work on one parent was dropped again and again".to_string()),
            Err(Fault::TipMoved(_, message)) if tip_moved < TIP_MOVED_RETRIES => {
                tip_moved += 1;
                say(format!("{message} (a new template, {tip_moved} of {TIP_MOVED_RETRIES})"));
                continue;
            },
            Err(Fault::TipMoved(trouble, message)) => (trouble, message),
            Err(Fault::Retry(trouble, message)) => {
                dropped_on = None;
                (trouble, message)
            },
        };
        if config.fail_fast {
            return Err(message);
        }
        if let Some(words) = seen.health.fault(trouble, &message) {
            say(words);
        }
        tokio::time::sleep(seen.backoff.next_wait()).await;
    }
    Ok(())
}

/// One attempt at one block: its JSON line, or why there is none.
async fn mine_one<N: MinerNode>(
    config: &LoopConfig,
    rules: &BaseNodeConsensusManager,
    node: &mut N,
    monerod: &Monerod,
    mut solver: Option<&mut Solver>,
    seen: &mut Seen,
    say: &mut impl FnMut(String),
) -> Result<Value, Fault> {
    let network = config.network;
    // The Monero side first: a slow daemon must not age the node's template.
    let mut monero = monerod.template().await?;
    let (answer, asked) = node.template(seen.template).await?;
    let retry = |e: String| Fault::Retry(Trouble::Node, e);
    let mut block = answer.block.ok_or_else(|| retry("the node sent a template with no block".into()))?;
    let (height, template_stamp, prev_hash) = block
        .header
        .as_ref()
        .map(|h| (h.height, h.timestamp, h.prev_hash.clone()))
        .ok_or_else(|| retry("template has no header".into()))?;
    // Story 19.17a: the stamp rules of this height, from this miner's own rules (read, never typed).
    let constants = rules.consensus_constants(height);
    let (future_time_limit, median_count) = (constants.future_time_limit_seconds(), constants.median_timestamp_count());
    if answer.degraded {
        say(format!("note: the node DEGRADED this template to coinbase-only after dropping {} payment(s)", answer.payments_dropped));
    }
    // Story 19.11b: the template carries the merge-mining hash, the target and the chain id; this miner mines the template's hash unless it
    // restamps the block (Story 19.17a), and only checks it otherwise.
    let mut mm_hash = <[u8; 32]>::try_from(answer.merge_mining_hash.as_slice()).map_err(|_| {
        Fault::Fatal(format!("the template's merge-mining hash is {} bytes, not 32 (an older node? it must serve Story 19.11b)", answer.merge_mining_hash.len()))
    })?;
    if answer.chain_id.len() != 32 {
        return Err(Fault::Fatal(format!("the template's chain id is {} bytes, not 32", answer.chain_id.len())));
    }
    // Story 19.17a: the miner's own merge-mining hash of the UNEDITED template must be the node's, or the two disagree on the network.
    let own = crate::merge_mining_hash_of(&block, network).map_err(Fault::Fatal)?;
    check_template_hash(own, &answer.merge_mining_hash).map_err(Fault::Fatal)?;
    // The node chose the block's contents. Before any work is spent: the reward goes where this miner asked, or the miner stops.
    crate::check_template_coinbase(&block, network, &asked).map_err(Fault::Fatal)?;
    seen.template = true;
    // With no daemon to name a seed, the miner makes one from the height and, after the first 4,096 heights, a block.
    if monerod.is_built_in() {
        // The next block is no longer above the remembered one: the chain has rewound and may hold another there.
        if seen.seed_block.is_some_and(|(at, _)| height <= at) {
            seen.seed_block = None;
        }
        let block_hash = match built_in_seed_block(network, height) {
            None => None,
            Some(at) => Some(match seen.seed_block {
                Some((remembered, hash)) if remembered == at => hash,
                _ => {
                    let hash = node.block_hash(at).await.map_err(|e| {
                        let what = format!(
                            "the seed of the block at height {height} is made from the block at height {at}, the node did not \
                             give it, and no other seed is used"
                        );
                        node_fault(&what, &e)
                    })?;
                    seen.seed_block = Some((at, hash));
                    hash
                },
            }),
        };
        monero.use_built_in_seed(network, height, block_hash);
    }
    // Story 19.17a: a mode other than `template` writes its stamp into the header, and the edited header has its own merge-mining hash.
    let mut stamp = template_stamp;
    if config.stamp.edits_the_block() {
        let parents = node.parent_stamps(height, &prev_hash, median_count).await.map_err(|e| {
            let message = format!("height {height}: {e}");
            if e.contains(TIP_MOVED) { Fault::TipMoved(Trouble::Node, message) } else { Fault::Retry(Trouble::Node, message) }
        })?;
        let now = now_secs().map_err(Fault::Fatal)?;
        stamp = stamp_for(config.stamp, &parents, now, future_time_limit, median_count, template_stamp).map_err(Fault::Fatal)?;
        mm_hash = crate::restamp_block!(block, stamp, network).map_err(Fault::Fatal)?;
    }
    // The node's own target when it names one; `difficulty` only picks the path (1: no hashing).
    let target = if answer.target_difficulty > 0 { answer.target_difficulty } else { config.difficulty };
    if solver.is_none() && target > 1 && !seen.target_note {
        seen.target_note = true;
        say(format!("note: the node's target is {target}: the no-hashing path will not meet it (give --difficulty above 1 to solve)"));
    }
    // The node, the daemon and the keys have answered: say so now, a block may be hours away.
    if let Some(words) = seen.health.past(&[Trouble::Node, Trouble::Monero, Trouble::Keys], &mut seen.backoff) {
        say(words);
    }
    let pow_path = solver.as_ref().map_or("no-hashing", |s| s.mode().path_name());
    let solving = Instant::now();
    let stale = Arc::new(AtomicBool::new(false));
    let watcher = (solver.is_some() && !config.fail_fast).then(|| {
        let (mut tip, stale, parent, every) = (node.tip_source(), stale.clone(), prev_hash.clone(), config.tip_poll);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(every).await;
                if tip.tip_hash().await.is_some_and(|hash| hash != parent) {
                    stale.store(true, Ordering::Relaxed);
                    return;
                }
            }
        })
    });
    // The solve blocks this thread; `block_in_place` hands the runtime's other work (the gRPC connection, the watcher) to another.
    let pow = tokio::task::block_in_place(|| {
        let work = match solver.as_deref_mut() {
            None => Work::NoHashing,
            Some(solver) => Work::RandomX { solver, difficulty: target },
        };
        mine_pow_until(rules, height, mm_hash, monero, work, Some(&stale))
    });
    if let Some(watcher) = watcher {
        watcher.abort();
    }
    // A solver that never worked in this run is refused arguments or a machine too small; one that did may work again.
    let pow = match pow {
        Ok(Some(pow)) => pow,
        Ok(None) => return Err(Fault::Dropped(prev_hash)),
        Err(e) if seen.solved => return Err(Fault::Retry(Trouble::Solver, e)),
        Err(e) => return Err(Fault::Fatal(e)),
    };
    seen.solved = true;
    if let Some(words) = seen.health.past(&[Trouble::Solver, Trouble::Tip], &mut seen.backoff) {
        say(words);
    }
    if let Some(s) = pow.solution {
        say(format!(
            "height {height} solved: nonce {}, difficulty {} (target {target}), {} hashes in {:.1} s",
            s.nonce,
            s.achieved,
            s.hashes,
            solving.elapsed().as_secs_f64()
        ));
    }
    let mblock = pow.monero_block;
    let untaken = |e: String| Fault::Retry(Trouble::Submit, e);
    let mined = crate::with_pow_data(block, pow.pow_data).map_err(untaken)?;
    // What goes out is what was checked and solved: it pays the same output, and its header is the one the work was done on.
    crate::check_template_coinbase(&mined, network, &asked).map_err(Fault::Fatal)?;
    if crate::merge_mining_hash_of(&mined, network).map_err(Fault::Fatal)? != mm_hash {
        return Err(Fault::Fatal("the block to submit is not the block that was checked and solved".into()));
    }
    // Story 14.9: the block's measured weight. Additive output only: nothing the node accepts changes.
    let measured = crate::measure_block(&mined).map_err(untaken)?;
    let accepted = node.submit(mined).await.map_err(|status| submit_fault(height, &status, config.fail_fast))?;
    let monero_note = monerod.submit(&mblock).await;
    let line = json!({"pow_path": pow_path, "height": accepted.height, "hash": hex::encode(&accepted.block_hash), "degraded": answer.degraded, "payments_dropped": answer.payments_dropped, "monerod": monero_note,
               "block_bytes": measured.block_bytes, "header_bytes": measured.header_bytes, "payments": measured.payments, "two_input_payments": measured.two_input_payments,
               "other_list_items": measured.other_list_items});
    // Story 19.17a: the stamp, its mode and the solver's achieved difficulty, added to the line.
    Ok(with_stamp_fields(line, stamp, config.stamp, pow.solution.map(|s| s.achieved)))
}

#[cfg(test)]
#[path = "miner_loop_tests.rs"]
mod tests;
