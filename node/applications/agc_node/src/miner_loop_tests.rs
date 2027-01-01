// Copyright 2026. The AggoraCoin Project
//
// Story 25.10 (DW-1393): a test for each fault. The node is the real engine behind the real `GetAgcBlockTemplate` and
// `SubmitAgcBlock` handlers, with failures put in front of it; the Monero daemon is a few lines of HTTP on the loopback. Waits are
// milliseconds.
use std::{
    collections::VecDeque,
    sync::{Mutex, atomic::AtomicUsize},
};

use tari_core::{
    chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
    proof_of_work::monero_rx::{CoinbasePrefixMode, MoneroPowData},
};
use tari_storage::lmdb_store::LMDBConfig;
use tari_transaction_components::tari_proof_of_work::Difficulty;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};

use super::*;
use crate::{
    grpc::agc_blocks::{ProtoCoinbase, submit, template},
    miner_solve::SolveMode,
};

const NET: Network = Network::LocalNet;
const MS: Duration = Duration::from_millis(1);

/// What the fake node does to one request, before it lets the real handler answer.
#[derive(Default)]
struct Script {
    /// Heights to serve templates as, one a template. Such a block is at a height the real chain is not at, so it is kept,
    /// not applied.
    heights: VecDeque<u64>,
    /// What the node answers when asked for a block's hash, one a question; a question past these is refused.
    hashes: VecDeque<Result<[u8; 32], Status>>,
    /// `None`: that request is answered well.
    template: VecDeque<Option<Status>>,
    submit: VecDeque<Status>,
    /// The target of the next templates.
    targets: VecDeque<u64>,
    /// What the tip is said to be; empty: it does not say.
    tip: Option<Vec<u8>>,
    wrong_network: bool,
    /// The coinbase output the miner asks for, one a template; past these, [`index_coinbase`].
    asks: VecDeque<ProtoCoinbase>,
    /// What the block pays instead of what was asked: a node that lies.
    pays: Option<ProtoCoinbase>,
    /// The node shows the coinbase asked for and keeps the header that commits to `pays`.
    shows_the_asked: bool,
}

/// The coinbase output of `--miner-index 0`.
fn index_coinbase() -> ProtoCoinbase {
    let mut pk = vec![0u8; 32];
    pk[31] = 1;
    ProtoCoinbase { pk, tag_field: vec![1; 32] }
}

struct FakeNode {
    driver: Arc<dyn ChainModelDriver>,
    script: Script,
    templates: usize,
    /// The target of the template in hand.
    target: u64,
    submitted_at: Vec<Instant>,
    /// The blocks of scripted heights, as they were submitted.
    kept: Vec<ProtoBlock>,
    /// The scripted height of the template in hand.
    scripted: Option<u64>,
    /// The heights a block's hash was asked for.
    asked: Vec<u64>,
}

struct FakeTip(Option<Vec<u8>>);

impl TipSource for FakeTip {
    async fn tip_hash(&mut self) -> Option<Vec<u8>> {
        self.0.clone()
    }
}

impl MinerNode for FakeNode {
    type Tip = FakeTip;

    async fn template(&mut self, had_template: bool) -> Result<(ProtoTemplate, ProtoCoinbase), Fault> {
        self.templates += 1;
        if let Some(Some(status)) = self.script.template.pop_front() {
            return Err(template_fault(&status, had_template));
        }
        let asked = self.script.asks.pop_front().unwrap_or_else(index_coinbase);
        let paid = self.script.pays.clone().unwrap_or_else(|| asked.clone());
        let mut answer = template(Some(self.driver.clone()), paid)
            .await
            .map_err(|e| template_fault(&e, had_template))?;
        assert_eq!(
            answer.block.as_ref().and_then(|b| b.header.as_ref()).map(|h| h.prev_hash.clone()),
            Some(self.driver.tip().unwrap().unwrap().hash.to_vec()),
            "the parent a template names is the hash the tip watcher compares"
        );
        if let Some(target) = self.script.targets.pop_front() {
            answer.target_difficulty = target;
        }
        self.target = answer.target_difficulty;
        self.scripted = self.script.heights.pop_front();
        if let Some(height) = self.scripted {
            let block = answer.block.as_mut().expect("block");
            block.header.as_mut().expect("header").height = height;
            // These runs name TestNet, and a body's root is a network's own.
            let root = crate::grpc::agc_blocks::body_root_of(block, Network::TestNet);
            block.header.as_mut().expect("header").body_root = root;
            answer.merge_mining_hash = crate::merge_mining_hash_of(block, Network::TestNet).unwrap().to_vec();
        }
        if self.script.wrong_network {
            answer.merge_mining_hash = vec![7; 32];
        }
        if self.script.shows_the_asked {
            answer.block.as_mut().expect("block").body.as_mut().expect("body").coinbase = vec![asked.clone()];
        }
        Ok((answer, asked))
    }

    async fn parent_stamps(&mut self, _: u64, _: &[u8], _: usize) -> Result<Vec<u64>, String> {
        Err("not asked in these tests".into())
    }

    async fn submit(&mut self, block: ProtoBlock) -> Result<tari_rpc::AgcSubmitResponse, Status> {
        self.submitted_at.push(Instant::now());
        if let Some(height) = self.scripted {
            self.kept.push(block);
            return Ok(tari_rpc::AgcSubmitResponse { height, ..Default::default() });
        }
        match self.script.submit.pop_front() {
            Some(status) => Err(status),
            None => submit(Some(self.driver.clone()), block).await,
        }
    }

    async fn block_hash(&mut self, height: u64) -> Result<[u8; 32], Status> {
        self.asked.push(height);
        self.script.hashes.pop_front().unwrap_or_else(|| Err(Status::not_found("no such block")))
    }

    fn tip_source(&self) -> FakeTip {
        // Another block is the tip only while a target out of reach is worked on: a solve that can end is not dropped.
        FakeTip(self.script.tip.clone().filter(|_| self.target == u64::MAX))
    }
}

struct Run {
    result: Result<(), String>,
    lines: Vec<Value>,
    said: Vec<String>,
    /// What was said and the blocks ("block"), in order.
    events: Vec<String>,
    submitted_at: Vec<Instant>,
    templates: usize,
    kept: Vec<ProtoBlock>,
    asked: Vec<u64>,
}

impl Run {
    fn count(&self, words: &str) -> usize {
        self.said.iter().filter(|s| s.contains(words)).count()
    }
}

fn config(blocks: u32) -> LoopConfig {
    LoopConfig {
        network: NET,
        blocks,
        difficulty: 1,
        stamp: StampMode::Template,
        pause: Duration::ZERO,
        fail_fast: false,
        backoff_first: MS,
        backoff_max: 4 * MS,
        tip_poll: 5 * MS,
    }
}

fn canned_daemon() -> Monerod {
    Monerod::new(None, None, MS).unwrap()
}

async fn run(config: LoopConfig, script: Script, monerod: Monerod, solver: Option<&mut Solver>) -> Run {
    let rules = BaseNodeConsensusManager::builder(NET).build().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let host = ChainModelHost::start(
        NET,
        rules.clone(),
        dir.path(),
        LMDBConfig::default(),
        tari_core::proof_of_work::randomx_factory::RandomXFactory::default(),
    )
    .unwrap();
    ChainModelDriver::apply_genesis(&host).unwrap();
    let mut node = FakeNode { driver: Arc::new(host), script, templates: 0, target: 0, submitted_at: Vec::new(), kept: Vec::new(), scripted: None, asked: Vec::new() };
    let (mut lines, said, events) = (Vec::new(), Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    let result = tokio::time::timeout(
        Duration::from_secs(120),
        mine_blocks(
            &config,
            &rules,
            &mut node,
            &monerod,
            solver,
            |l| {
                lines.push(l);
                events.lock().unwrap().push("block".to_string());
            },
            |w: String| {
                said.lock().unwrap().push(w.clone());
                events.lock().unwrap().push(w);
            },
        ),
    )
    .await
    .expect("the miner did not finish");
    Run {
        result,
        lines,
        said: said.into_inner().unwrap(),
        events: events.into_inner().unwrap(),
        submitted_at: node.submitted_at,
        kept: node.kept,
        asked: node.asked,
        templates: node.templates,
    }
}

/// One answer of the fake Monero daemon.
#[derive(Clone, Copy)]
enum Answer {
    Good,
    Silent,
    Slow(Duration),
    RpcError(i64),
    HttpError,
    Garbage,
}

/// A Monero daemon that answers its `get_block_template` calls as scripted, then well for ever.
async fn daemon(script: Vec<Answer>) -> (Monerod, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let canned = MoneroTemplate::canned().unwrap();
    let good = json!({"result": {"blocktemplate_blob": serialize_monero_block_to_hex(&canned.block).unwrap(), "seed_hash": canned.seed_hex}}).to_string();
    let asked = Arc::new(AtomicUsize::new(0));
    let count = asked.clone();
    let script = Arc::new(Mutex::new(VecDeque::from(script)));
    tokio::spawn(async move {
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let (good, count, script) = (good.clone(), count.clone(), script.clone());
            tokio::spawn(async move {
                let mut request = Vec::new();
                let mut buf = [0u8; 4096];
                // One request a connection: read to the end of its body.
                loop {
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    request.extend_from_slice(&buf[..n]);
                    if request.ends_with(b"}") {
                        break;
                    }
                }
                let is_template = String::from_utf8_lossy(&request).contains("get_block_template");
                let answer = if is_template {
                    count.fetch_add(1, Ordering::SeqCst);
                    script.lock().unwrap().pop_front().unwrap_or(Answer::Good)
                } else {
                    Answer::Good
                };
                let (status, body) = match answer {
                    Answer::Silent => {
                        tokio::time::sleep(Duration::from_secs(3600)).await;
                        return;
                    },
                    Answer::Slow(wait) => {
                        tokio::time::sleep(wait).await;
                        ("200 OK", good)
                    },
                    Answer::Good if is_template => ("200 OK", good),
                    Answer::Good => ("200 OK", json!({"result": {}}).to_string()),
                    Answer::RpcError(code) => ("200 OK", json!({"error": {"code": code, "message": "scripted"}}).to_string()),
                    Answer::HttpError => ("500 Internal Server Error", String::new()),
                    Answer::Garbage => ("200 OK", "not json".to_string()),
                };
                let reply = format!("HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
                let _ignored = socket.write_all(reply.as_bytes()).await;
            });
        }
    });
    (Monerod::new(Some(&url), Some("regtest-address"), Duration::from_millis(500)).unwrap(), asked)
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_a_refused_block_is_said_once_and_the_miner_goes_on() {
    let script = Script { submit: (0..3).map(|_| Status::invalid_argument("AchievedDifficultyTooLow")).collect(), ..Script::default() };
    let r = run(config(2), script, canned_daemon(), None).await;
    assert_eq!(r.result, Ok(()));
    assert_eq!(r.lines.len(), 2, "{:?}", r.said);
    assert_eq!((r.count("the node refused the block"), r.count("mining again, after 3")), (1, 1), "{:?}", r.said);
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_a_node_that_restarts_is_waited_for() {
    let script = Script {
        template: (0..5).map(|_| Some(Status::unavailable("Node is not available. Initializing..."))).collect(),
        submit: VecDeque::from([Status::unavailable("connection reset"), Status::internal("store"), Status::cancelled("timeout")]),
        ..Script::default()
    };
    let r = run(config(2), script, canned_daemon(), None).await;
    assert_eq!(r.result, Ok(()));
    assert_eq!(r.lines.len(), 2);
    assert_eq!((r.count("the node does not answer"), r.count("mining again, after 5")), (1, 1), "{:?}", r.said);
    assert_eq!((r.count("the node did not take the block"), r.count("mining again, after 3")), (1, 1), "{:?}", r.said);
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_a_block_built_on_an_old_tip_is_replaced_at_once() {
    let script = Script { submit: VecDeque::from([Status::invalid_argument("a block at height 1 cannot follow the tip at 1")]), ..Script::default() };
    let r = run(config(1), script, canned_daemon(), None).await;
    assert_eq!((r.result.clone(), r.lines.len(), r.templates), (Ok(()), 1, 2), "{:?}", r.said);
    assert_eq!(r.count("does not answer") + r.count("refused the block"), 0, "an ordinary race is no fault: {:?}", r.said);
}

/// A node that builds the block for another key, or with another tag, or shows the asked output over a header that commits to another, is
/// refused before any work. The first target is out of reach and the tip moves under it: a miner that started to hash would drop that work and
/// ask for a second template.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_pays_somebody_else_is_refused_before_any_hash() {
    let asked = index_coinbase();
    let other_key = ProtoCoinbase { pk: [vec![0; 31], vec![9]].concat(), ..asked.clone() };
    let other_tag = ProtoCoinbase { tag_field: vec![9; 32], ..asked.clone() };
    for (pays, shows_the_asked) in [(other_key.clone(), false), (other_tag, false), (other_key, true)] {
        let script = Script { pays: Some(pays.clone()), shows_the_asked, targets: VecDeque::from([u64::MAX]), tip: Some(vec![9; 32]), ..Script::default() };
        let mut solver = Solver::new(SolveMode::Light, 1).unwrap();
        let r = run(config(1), script, canned_daemon(), Some(&mut solver)).await;
        let e = r.result.clone().unwrap_err();
        assert!(e.contains(&hex::encode(&asked.pk)) && e.contains(&hex::encode(&asked.tag_field)), "{e}");
        if shows_the_asked {
            assert!(e.contains("body_root"), "{e}");
        } else {
            assert!(e.contains(&hex::encode(&pays.pk)) && e.contains(&hex::encode(&pays.tag_field)), "both are named: {e}");
        }
        assert_eq!((r.templates, r.submitted_at.len(), r.lines.len()), (1, 0, 0), "{:?}", r.said);
    }
}

/// An honest node passes, whichever way the miner names its output: the index's, a wallet's own, or another for each block.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_pays_what_was_asked_is_mined() {
    let wallet = ProtoCoinbase { pk: [vec![0; 31], vec![7]].concat(), tag_field: vec![0xAB; 32] };
    let keyed = |n: u8| ProtoCoinbase { pk: [vec![0; 31], vec![n]].concat(), tag_field: vec![0; 32] };
    for asks in [vec![], vec![wallet.clone(), wallet], vec![keyed(2), keyed(3)]] {
        let r = run(config(2), Script { asks: asks.into(), ..Script::default() }, canned_daemon(), None).await;
        assert_eq!((r.result.clone(), r.lines.len()), (Ok(()), 2), "{:?}", r.said);
    }
}

/// The proof-of-work data of a kept block at `height`.
fn pow_data_of(block: &ProtoBlock, height: u64) -> MoneroPowData {
    let bytes = &block.header.as_ref().unwrap().pow.as_ref().unwrap().pow_data;
    let rules = BaseNodeConsensusManager::builder(Network::TestNet).build().unwrap();
    MoneroPowData::deserialize_with_mode(&mut bytes.as_slice(), CoinbasePrefixMode::for_height(&rules, height)).unwrap()
}

/// The seed of the built-in template at `height` on TestNet, where the node gave `block_hash`.
fn seed(height: u64, block_hash: Option<[u8; 32]>) -> Vec<u8> {
    crate::miner_pow::built_in_seed(Network::TestNet, height, block_hash).to_vec()
}

/// One run of the miner over an edge where the built-in template's seed changes: each block is solved under the seed of its
/// own height, so the solver's memory is built again in between.
#[tokio::test(flavor = "multi_thread")]
async fn one_run_mines_over_a_change_of_the_built_in_seed() {
    let edge = crate::miner_pow::BUILT_IN_SEED_BLOCKS;
    let script = Script {
        heights: VecDeque::from([edge - 1, edge]),
        targets: VecDeque::from([20, 20]),
        hashes: VecDeque::from([Ok([7; 32])]),
        ..Script::default()
    };
    let mut solver = Solver::new(SolveMode::Light, 1).unwrap();
    let r = run(LoopConfig { network: Network::TestNet, ..config(2) }, script, canned_daemon(), Some(&mut solver)).await;
    assert_eq!((r.result.clone(), r.kept.len()), (Ok(()), 2), "{:?}", r.said);
    assert_eq!(r.asked, [2_048], "only the block after the edge needs a block's hash");
    for (height, block_hash, block) in [(edge - 1, None, &r.kept[0]), (edge, Some([7; 32]), &r.kept[1])] {
        let data = pow_data_of(block, height);
        assert_eq!(data.randomx_key(), seed(height, block_hash), "height {height}");
        // A solver that had not built its memory again would have solved under the other seed.
        let hash = Solver::new(SolveMode::Light, 1).unwrap().hash_of(&data).unwrap();
        assert!(Difficulty::little_endian_difficulty(&hash).unwrap().as_u64() >= 20, "height {height}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_seeds_block_is_asked_for_once_and_again_after_a_rewind_below_it() {
    let (first, second) = ([1; 32], [2; 32]);
    // 3,000 is a rewind that leaves block 2,048 below the next block; 2,048 is one that does not.
    let heights = [4_096, 4_097, 3_000, 4_096, 2_048, 4_096];
    let script = Script { heights: heights.into(), hashes: VecDeque::from([Ok(first), Ok(second)]), ..Script::default() };
    let r = run(LoopConfig { network: Network::TestNet, ..config(6) }, script, canned_daemon(), None).await;
    assert_eq!((r.result.clone(), r.kept.len()), (Ok(()), 6), "{:?}", r.said);
    assert_eq!(r.asked, [2_048, 2_048]);
    let want = [Some(first), Some(first), None, Some(first), None, Some(second)];
    for ((height, block_hash), block) in heights.into_iter().zip(want).zip(&r.kept) {
        assert_eq!(pow_data_of(block, height).randomx_key(), seed(height, block_hash), "height {height}");
    }
}

/// A busy node, or one that does not have the block yet, is waited for; nothing is mined on another seed meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_too_busy_for_the_seeds_block_is_asked_again() {
    let hashes = VecDeque::from([Err(Status::resource_exhausted("busy")), Err(Status::not_found("no such block")), Ok([7; 32])]);
    let script = Script { heights: VecDeque::from([4_096; 3]), hashes, ..Script::default() };
    let r = run(LoopConfig { network: Network::TestNet, ..config(1) }, script, canned_daemon(), None).await;
    assert_eq!((r.result.clone(), r.asked, r.kept.len()), (Ok(()), vec![2_048; 3], 1), "{:?}", r.said);
    assert_eq!(pow_data_of(&r.kept[0], 4_096).randomx_key(), seed(4_096, Some([7; 32])));
}

/// A node that does not allow the read will not allow it later: the miner stops, and mines nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_node_that_refuses_the_seeds_block_stops_the_miner() {
    let hashes = VecDeque::from([Err(Status::permission_denied("not allowed"))]);
    let script = Script { heights: VecDeque::from([4_096]), hashes, ..Script::default() };
    let r = run(LoopConfig { network: Network::TestNet, ..config(1) }, script, canned_daemon(), None).await;
    let e = r.result.clone().unwrap_err();
    assert!(e.contains("block at height 2048") && e.contains("not allowed") && e.contains("no other seed is used"), "{e}");
    assert_eq!((r.asked, r.kept.len(), r.lines.len()), (vec![2_048], 0, 0));
}

/// The node's real public-note read names the chain's block at a height, and says so where it has none.
#[tokio::test]
async fn the_hash_of_a_block_is_read_from_the_public_notes() {
    let rules = BaseNodeConsensusManager::builder(NET).build().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let factory = tari_core::proof_of_work::randomx_factory::RandomXFactory::default();
    let host = ChainModelHost::start(NET, rules, dir.path(), LMDBConfig::default(), factory).unwrap();
    ChainModelDriver::apply_genesis(&host).unwrap();
    let driver: Arc<dyn ChainModelDriver> = Arc::new(host);
    let ask = |height| {
        let request = tari_rpc::AgcPublicNotesRequest { start_height: height, end_height: height + 1 };
        crate::grpc::agc_public_notes::respond(Some(driver.clone()), request)
    };
    let tip = driver.tip().unwrap().unwrap();
    assert_eq!(hash_in(&ask(0).await.unwrap(), 0).unwrap().to_vec(), tip.hash.to_vec());
    let e = hash_in(&ask(2_048).await.unwrap(), 2_048).unwrap_err();
    assert!(e.message().contains("no block at height 2048"), "{e}");
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_a_new_tip_drops_the_work_in_hand() {
    // The first target is out of reach and the tip is somebody else's block: only dropping the work ends this.
    let script = Script { targets: VecDeque::from([u64::MAX, 1]), tip: Some(vec![9; 32]), ..Script::default() };
    let mut solver = Solver::new(SolveMode::Light, 1).unwrap();
    let r = run(config(1), script, canned_daemon(), Some(&mut solver)).await;
    assert_eq!((r.result.clone(), r.lines.len(), r.templates), (Ok(()), 1, 2), "{:?}", r.said);
    assert_eq!(r.count("the work in hand is dropped"), 1, "{:?}", r.said);
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_a_monero_daemon_that_is_silent_slow_or_in_error_is_waited_for() {
    let (monerod, asked) =
        daemon(vec![Answer::Silent, Answer::RpcError(-9), Answer::HttpError, Answer::Garbage, Answer::Slow(50 * MS)]).await;
    let r = run(config(2), Script::default(), monerod, None).await;
    assert_eq!(r.result, Ok(()), "{:?}", r.said);
    assert_eq!(r.lines.len(), 2);
    assert_eq!(r.lines[0]["monerod"], "accepted", "the slow answer is used");
    assert_eq!(asked.load(Ordering::SeqCst), 6);
    assert_eq!((r.count("the Monero daemon"), r.count("mining again, after 4")), (1, 1), "{:?}", r.said);
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_what_waiting_cannot_repair_stops_the_miner() {
    for code in [-4, -12] {
        let (monerod, _) = daemon(vec![Answer::RpcError(code)]).await;
        let r = run(config(1), Script::default(), monerod, None).await;
        assert!(r.result.clone().unwrap_err().contains("--xmr-addr is refused"), "{:?}", r.result);
    }
    let r = run(config(1), Script { wrong_network: true, ..Script::default() }, canned_daemon(), None).await;
    assert!(r.result.clone().unwrap_err().contains("disagree on the network"), "{:?}", r.result);
    for status in [Status::unimplemented("no AGC methods"), Status::permission_denied("not allowed"), Status::invalid_argument("bad coinbase")] {
        let words = status.message().to_string();
        let r = run(config(1), Script { template: VecDeque::from([Some(status)]), ..Script::default() }, canned_daemon(), None).await;
        assert!(r.result.clone().unwrap_err().contains(&words), "{:?}", r.result);
        assert_eq!(r.templates, 1);
    }
    // Once a template was served, the coinbase is known good: the same code is waited out.
    assert!(matches!(template_fault(&Status::invalid_argument("x"), true), Fault::Retry(Trouble::Node, _)));
    assert!(Monerod::new(Some("127.0.0.1:1"), Some("a"), MS).is_err());
    assert!(Monerod::new(Some("http://127.0.0.1:1"), None, MS).err().unwrap().contains("--xmr-addr"));
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_fail_fast_stops_at_the_first_failure_with_the_nodes_words() {
    let script = Script { submit: VecDeque::from([Status::invalid_argument("a block at height 1 cannot follow the tip at 1")]), ..Script::default() };
    let r = run(LoopConfig { fail_fast: true, ..config(3) }, script, canned_daemon(), None).await;
    let e = r.result.clone().unwrap_err();
    assert!(e.starts_with("submit at height 1: ") && e.contains("cannot follow the tip"), "{e}");
    assert_eq!((r.templates, r.lines.len()), (1, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_a_recovery_is_said_when_the_solve_begins_and_a_second_outage_is_said_again() {
    let outage = || Some(Status::unavailable("restarting"));
    let script = Script {
        template: VecDeque::from([outage(), None, outage()]),
        targets: VecDeque::from([u64::MAX, 1]),
        tip: Some(vec![9; 32]),
        ..Script::default()
    };
    let mut solver = Solver::new(SolveMode::Light, 1).unwrap();
    let r = run(config(1), script, canned_daemon(), Some(&mut solver)).await;
    assert_eq!(r.result, Ok(()), "{:?}", r.events);
    let order = ["does not answer", "mining again", "dropped", "does not answer", "mining again"];
    for (at, words) in order.iter().enumerate() {
        assert!(r.events.get(at).is_some_and(|e| e.contains(words)), "{words} at {at}: {:?}", r.events);
    }
    assert_eq!(r.events.iter().position(|e| e == "block"), Some(r.events.len() - 1), "{:?}", r.events);
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_a_node_that_refuses_ten_blocks_is_said_once_and_waited_for_longer_each_time() {
    let script = Script { submit: (0..10).map(|_| Status::invalid_argument("refused")).collect(), ..Script::default() };
    let r = run(LoopConfig { backoff_max: Duration::from_secs(1), ..config(1) }, script, canned_daemon(), None).await;
    assert_eq!(r.result, Ok(()));
    assert_eq!(r.said.len(), 2, "{:?}", r.said);
    assert!(r.said[0].contains("refused the block") && r.said[1].contains("mining again, after 10"), "{:?}", r.said);
    assert_eq!(r.submitted_at.len(), 11);
    for (i, pair) in r.submitted_at.windows(2).enumerate() {
        assert!(pair[1] - pair[0] >= MS * (1 << i), "wait {i}: {:?}", pair[1] - pair[0]);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn story_25_10_a_node_whose_tip_never_matches_its_template_is_not_said_without_end() {
    let script = Script { targets: VecDeque::from([u64::MAX, u64::MAX, u64::MAX, u64::MAX, 1]), tip: Some(vec![9; 32]), ..Script::default() };
    let mut solver = Solver::new(SolveMode::Light, 1).unwrap();
    let r = run(config(1), script, canned_daemon(), Some(&mut solver)).await;
    assert_eq!((r.result.clone(), r.lines.len(), r.templates), (Ok(()), 1, 5), "{:?}", r.said);
    assert_eq!(
        (r.count("work in hand is dropped"), r.count("keeps naming"), r.count("mining again, after 3")),
        (1, 1, 1),
        "{:?}",
        r.said
    );
}

#[test]
fn story_25_10_the_wait_doubles_to_its_bound_and_starts_again_after_a_block() {
    let mut b = Backoff::new(BACKOFF_FIRST, BACKOFF_MAX);
    let waits: Vec<u64> = (0..8).map(|_| b.next_wait().as_secs()).collect();
    assert_eq!(waits, [1, 2, 4, 8, 16, 30, 30, 30]);
    b.reset();
    assert_eq!(b.next_wait(), BACKOFF_FIRST);
}
