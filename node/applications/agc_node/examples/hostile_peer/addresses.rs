// Copyright 2026. The AggoraCoin Project
//
// **The serving attacks from many addresses.** The older scripts give every identity one address, so on loopback, where a source has no network, they
// show nothing of a limit that is kept by address or by network. Here every identity has its own entry in a list of `--source` addresses, and the
// container the tool runs in holds all of them (`testnet/scripts/serving_attacks.py`).
//
// These scripts state NO verdict: they say what was asked of which address and when, and what the target answered. The judge is the leg's, over these
// readings and over what the leg reads of the target itself. LocalNet test tooling, `[CANDIDATE]`.
use std::{
    io::Write,
    net::IpAddr,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use clap::{Args, ValueEnum};
use futures::StreamExt;
use serde_json::{json, Value};
use tari_comms::{peer_manager::Peer, CommsNode, PeerConnection};
use tari_core::{
    base_node::sync::agc_sync::AgcSyncClient,
    proto::base_node::{AgcPushBlockRequest, AgcRelayItemRequest, AgcSyncHeadersRequest},
};
use tari_shutdown::Shutdown;
use tokio::time::{timeout, Instant};

use crate::{
    copy_donor,
    dial_and_open,
    one_session,
    serve::{push_bytes, DonorChain, HostileService, Lie, Stats},
    spawn_comms,
    spawn_hostile_at,
    verdict::{self, NodeNumbers},
    DonorArgs,
    HostileId,
};

#[derive(Args, Clone)]
pub struct AddressArgs {
    /// The address of one hostile identity (repeat it: one entry an identity, in the order they connect). The machine must hold every one of them.
    #[clap(long = "source", required = true)]
    pub sources: Vec<IpAddr>,
    /// How long the attack goes on after it is armed.
    #[clap(long, default_value_t = 130)]
    pub press_secs: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Press {
    /// Claim the most work and never answer the split search; a fresh identity takes the place of each one that had its turn.
    TipFlood,
    /// Serve real headers, then hold each block request as long as the target waits.
    GateChain,
    /// Serve real headers, then one block a byte at a time.
    JunkPieces,
    /// Serve copied headers and refuse every block at once.
    HeaderReplay,
}

impl Press {
    fn lie(self) -> Lie {
        match self {
            Press::TipFlood => Lie::StallSplit,
            Press::GateChain => Lie::HoldBlocks,
            Press::JunkPieces => Lie::JunkPieces,
            Press::HeaderReplay => Lie::RefuseBlocks,
        }
    }
}

/// Two split searches of one identity closer than this are one sync.
const ONE_SYNC: Duration = Duration::from_secs(1);
/// How long the target may take to ask a new identity for its tip (it polls every two seconds).
const ASK_LIMIT: Duration = Duration::from_secs(20);
/// How long after the last identity connected the next turn may take to start: a network waits a minute between two turns, behind one holder.
const ARM_LIMIT: Duration = Duration::from_secs(150);
/// Under the target's limit of an idle session: the donor answers the split search for every hostile identity, over one session.
const DONOR_ASK_EVERY: Duration = Duration::from_secs(15);

/// The addresses are judged like every address of this tool, before any socket.
pub fn check_sources(sources: &[IpAddr]) -> anyhow::Result<()> {
    for ip in sources {
        verdict::check_ip(*ip).map_err(|e| anyhow::anyhow!("{e}"))?;
    }
    Ok(())
}

fn say(line: &Value) {
    println!("{line}");
    let _ = std::io::stdout().flush();
}

/// The start of each sync, from the times one identity was asked for the split.
fn syncs(asks: &[Instant]) -> Vec<Instant> {
    let mut out = Vec::new();
    let mut last: Option<Instant> = None;
    for at in asks {
        if last.is_none_or(|l| at.duration_since(l) >= ONE_SYNC) {
            out.push(*at);
        }
        last = Some(*at);
    }
    out
}

/// Every identity made: its number, its address, what the target asked of it.
type Made = Vec<(usize, IpAddr, Arc<Stats>)>;

/// The turns at the gate: `(when, identity, address)`, in order.
fn turns(made: &Made) -> Vec<(Instant, usize, IpAddr)> {
    let mut out = Vec::new();
    for (n, ip, stats) in made {
        let asks = stats.split_times.lock().unwrap_or_else(|e| e.into_inner());
        out.extend(syncs(&asks).into_iter().map(|at| (at, *n, *ip)));
    }
    out.sort_by_key(|t| t.0);
    out
}

fn since(started: Instant, at: Instant) -> f64 {
    at.saturating_duration_since(started).as_secs_f64()
}

fn keep_donor(chain: Arc<DonorChain>) {
    tokio::spawn(async move {
        loop {
            tokio::time::sleep(DONOR_ASK_EVERY).await;
            if let Err(e) = chain.ask_donor().await {
                eprintln!("the donor did not answer: {e}");
            }
        }
    });
}

/// The four scripts that ask for the target's sync gate.
pub async fn gate(shutdown: &Shutdown, target: &Peer, donor: &DonorArgs, numbers: &NodeNumbers, args: &AddressArgs, press: Press) -> anyhow::Result<Value> {
    let (_donor_comms, _donor_conn, chain) = copy_donor(shutdown, donor).await?;
    let claim_height = donor.fork_height + donor.headers;
    anyhow::ensure!(donor.headers >= 1 && claim_height <= chain.tip_height(), "the donor (tip {}) cannot serve {claim_height}", chain.tip_height());
    keep_donor(chain.clone());
    let hold = numbers.request_deadline.saturating_sub(numbers.poll_interval);
    let piece_gap = numbers.per_block_budget.saturating_sub(Duration::from_secs(1));
    let service = || HostileService {
        chain: chain.clone(),
        lie: press.lie(),
        claim_height,
        hold,
        piece_gap,
        header_gap: Duration::ZERO,
        stats: Arc::new(Stats::default()),
        quiet: Arc::new(AtomicBool::new(false)),
    };
    let started = Instant::now();
    let mut live: Vec<(IpAddr, HostileId)> = Vec::new();
    let mut made: Made = Vec::new();
    let mut not_let_in = 0u64;
    let not_armed = |why: String, made: &Made| json!({"script": "addr-gate", "press": format!("{press:?}"), "armed": false, "why": why, "identities_connected": made.len()});
    // One after the other, each asked for its tip before the next one connects: the target's queue is then in the order of the list, so the identities of
    // one network stand side by side in it.
    for ip in &args.sources {
        let id = match timeout(ASK_LIMIT, spawn_hostile_at(target, service(), *ip)).await {
            Ok(Ok(id)) => id,
            Ok(Err(e)) => return Ok(not_armed(format!("the identity at {ip} was not let in: {e}"), &made)),
            Err(_) => return Ok(not_armed(format!("the identity at {ip} was not let in within {ASK_LIMIT:?}"), &made)),
        };
        let from = Instant::now();
        while id.stats.tip_asks.load(Ordering::SeqCst) == 0 {
            if from.elapsed() > ASK_LIMIT {
                return Ok(not_armed(format!("the target never asked the identity at {ip} for its tip"), &made));
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        made.push((made.len(), *ip, id.stats.clone()));
        live.push((*ip, id));
    }
    // Armed at the START of a turn, with every identity waiting: the honest peer then meets a held gate and a queue.
    let before = turns(&made).len();
    let waiting_since = Instant::now();
    while turns(&made).len() == before {
        if waiting_since.elapsed() > ARM_LIMIT {
            return Ok(not_armed(format!("no hostile identity was given the gate within {ARM_LIMIT:?} of the last one connecting ({before} turns before)"), &made));
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let armed = Instant::now();
    say(&json!({"phase": "armed", "script": "addr-gate", "armed_at_s": since(started, armed), "turns_before": before, "identities": live.len()}));
    while armed.elapsed() < Duration::from_secs(args.press_secs) {
        if press == Press::TipFlood {
            for (ip, id) in &mut live {
                let spent = id.stats.first_split.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|t| t.elapsed() > hold);
                if spent {
                    if let Ok(Ok(fresh)) = timeout(Duration::from_secs(10), spawn_hostile_at(target, service(), *ip)).await {
                        made.push((made.len(), *ip, fresh.stats.clone()));
                        std::mem::replace(id, fresh).shutdown.trigger();
                    } else {
                        not_let_in += 1;
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    let mut holds = Vec::new();
    for (n, ip, stats) in &made {
        for (from, to) in stats.junk_holds.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            let held = to.unwrap_or_else(Instant::now).duration_since(*from).as_secs_f64();
            holds.push(json!({"id": n, "ip": ip.to_string(), "from_s": since(started, *from), "held_s": held, "open": to.is_none()}));
        }
    }
    let count = |pick: fn(&Stats) -> u64| made.iter().map(|(_, _, s)| pick(s)).sum::<u64>();
    Ok(json!({
        "script": "addr-gate", "press": format!("{press:?}"), "armed": true, "armed_at_s": since(started, armed), "pressed_s": armed.elapsed().as_secs_f64(),
        "ended_at_s": started.elapsed().as_secs_f64(), "headers_claimed": donor.headers, "identities_made": made.len(), "fresh_identities_not_let_in": not_let_in,
        "connected_at_the_end": live.iter().filter(|(_, i)| i.conn.is_connected()).count(),
        "turns": turns(&made).iter().map(|(at, n, ip)| json!({"id": n, "ip": ip.to_string(), "at_s": since(started, *at)})).collect::<Vec<_>>(),
        "junk_holds": holds, "junk_pieces": count(|s| s.junk_pieces.load(Ordering::SeqCst)), "headers_served": count(|s| s.headers_served.load(Ordering::SeqCst)),
        "tip_asks": count(|s| s.tip_asks.load(Ordering::SeqCst)), "node_numbers": numbers.as_json(),
    }))
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// pushes
// ---------------------------------------------------------------------------------------------------------------------------------------

/// The target's own words for a push it did not judge (`agc_sync/service.rs`, `admit_push`); a test holds them to that text.
const NETWORK_SPENT: &str = "too many pushes from your address range";
const NO_SLOT: &str = "this node has no push slot free for you";

#[derive(Clone, Copy, Debug, Default)]
struct Pushes {
    /// The target took a slot for it and judged it.
    judged: u64,
    /// Not judged: the network's window was spent.
    network_spent: u64,
    /// Not judged: no slot was free.
    no_slot: u64,
    /// A push that added its block, or that failed. The attack's block can do neither.
    other: u64,
}

impl Pushes {
    fn add(&mut self, answer: Option<(u32, &str)>) {
        match answer {
            Some((2, reason)) if reason.contains(NETWORK_SPENT) => self.network_spent += 1,
            Some((2, reason)) if reason.contains(NO_SLOT) => self.no_slot += 1,
            Some((1 | 2, _)) => self.judged += 1,
            _ => self.other += 1,
        }
    }
}

/// Every identity pushes one real block, again and again. It is TWO above the fork, so it never builds on the target's tip: the target judges it, answers
/// that it needs a sync, and adds nothing.
pub async fn push(shutdown: &Shutdown, target: &Peer, donor: &DonorArgs, args: &AddressArgs, interval_ms: u64) -> anyhow::Result<Value> {
    let (_donor_comms, _donor_conn, chain) = copy_donor(shutdown, donor).await?;
    let block = chain.blocks.get(usize::try_from(donor.fork_height)? + 1).ok_or_else(|| anyhow::anyhow!("the donor has no second block above the fork"))?;
    let block = push_bytes(block)?;
    let mut pushers: Vec<(IpAddr, CommsNode, PeerConnection, AgcSyncClient)> = Vec::new();
    for ip in &args.sources {
        let comms = spawn_comms(shutdown, None, *ip).await?;
        match timeout(ASK_LIMIT, dial_and_open(&comms, target)).await {
            Ok(Ok((conn, client))) => pushers.push((*ip, comms, conn, client)),
            Ok(Err(e)) => return Ok(json!({"script": "addr-push", "armed": false, "why": format!("the identity at {ip} got no session: {e}")})),
            Err(_) => return Ok(json!({"script": "addr-push", "armed": false, "why": format!("the identity at {ip} got no session within {ASK_LIMIT:?}")})),
        }
    }
    let started = Instant::now();
    // the first push of each is waited for: only an attack whose block is judged is armed
    for (ip, _, _, client) in &mut pushers {
        let answer = client.push_agc_block(AgcPushBlockRequest { block: block.clone() }).await;
        let mut first = Pushes::default();
        first.add(answer.as_ref().ok().map(|a| (a.outcome, a.reason.as_str())));
        if first.judged == 0 {
            return Ok(json!({"script": "addr-push", "armed": false, "why": format!("the first push from {ip} was not judged: {answer:?}")}));
        }
    }
    say(&json!({"phase": "armed", "script": "addr-push", "identities": pushers.len()}));
    let armed = Instant::now();
    let press = Duration::from_secs(args.press_secs);
    let tasks: Vec<_> = pushers
        .into_iter()
        .map(|(ip, comms, conn, mut client)| {
            let block = block.clone();
            tokio::spawn(async move {
                let _held = (comms, conn);
                let mut seen = Pushes { judged: 1, ..Default::default() };
                while armed.elapsed() < press {
                    let answer = client.push_agc_block(AgcPushBlockRequest { block: block.clone() }).await;
                    seen.add(answer.as_ref().ok().map(|a| (a.outcome, a.reason.as_str())));
                    if answer.is_err() {
                        tokio::time::sleep(Duration::from_millis(250)).await;
                    }
                    tokio::time::sleep(Duration::from_millis(interval_ms.max(1))).await;
                }
                (ip, seen)
            })
        })
        .collect();
    let mut by = Vec::new();
    for task in tasks {
        let (ip, p) = task.await?;
        by.push(json!({"ip": ip.to_string(), "judged": p.judged, "network_spent": p.network_spent, "no_slot": p.no_slot, "other": p.other}));
    }
    Ok(json!({"script": "addr-push", "armed": true, "pressed_s": armed.elapsed().as_secs_f64(), "from_first_push_s": started.elapsed().as_secs_f64(), "pushers": by}))
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// standing
// ---------------------------------------------------------------------------------------------------------------------------------------

fn answer_json(answer: &Result<(PeerConnection, AgcSyncClient), String>) -> Value {
    match answer {
        Ok(_) => json!({"session": true}),
        Err(e) => json!({"session": false, "limit": verdict::is_session_limit(e), "error": e}),
    }
}

/// Do copied headers buy a session that a stranger is refused? The replayers have their headers taken; the sessions open to strangers are filled from
/// `fill`; then a fresh stranger, an identity that replayed nothing and each replayer ask for one.
pub async fn standing(
    shutdown: &Shutdown,
    target: &Peer,
    donor: &DonorArgs,
    numbers: &NodeNumbers,
    args: &AddressArgs,
    fill: &[IpAddr],
    probe: IpAddr,
) -> anyhow::Result<Value> {
    let (_donor_comms, _donor_conn, chain) = copy_donor(shutdown, donor).await?;
    let claim_height = donor.fork_height + donor.headers;
    anyhow::ensure!(donor.headers >= 1 && claim_height <= chain.tip_height(), "the donor (tip {}) cannot serve {claim_height}", chain.tip_height());
    keep_donor(chain.clone());
    let service = |lie: Lie| HostileService {
        chain: chain.clone(),
        lie,
        claim_height,
        hold: numbers.poll_interval,
        piece_gap: Duration::ZERO,
        header_gap: Duration::ZERO,
        stats: Arc::new(Stats::default()),
        quiet: Arc::new(AtomicBool::new(false)),
    };
    let mut replayers = Vec::new();
    for ip in &args.sources {
        replayers.push((*ip, spawn_hostile_at(target, service(Lie::RefuseBlocks), *ip).await?));
    }
    let silent = spawn_hostile_at(target, service(Lie::Silent), args.sources[0]).await?;
    let from = Instant::now();
    while replayers.iter().any(|(_, r)| r.stats.turns.load(Ordering::SeqCst) == 0) {
        if from.elapsed() > ARM_LIMIT {
            // On a node that gives standing for replayed headers the first replayer goes before the others for good. The record says who had a turn.
            if replayers.iter().any(|(_, r)| r.stats.turns.load(Ordering::SeqCst) > 0) {
                break;
            }
            return Ok(json!({"script": "addr-standing", "armed": false, "why": format!("no replayer's headers were taken within {ARM_LIMIT:?}")}));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let stranger = spawn_comms(shutdown, None, probe).await?;
    let stranger_before = answer_json(&one_session(&stranger, target).await);
    let filling = Instant::now();
    let mut held = Vec::new();
    let mut fillers = Vec::new();
    let mut filled = Vec::new();
    for ip in fill {
        let comms = spawn_comms(shutdown, None, *ip).await?;
        let mut got = 0u64;
        // ends at the target's own limits: by address, by network, and of all strangers together
        let stopped = loop {
            match timeout(Duration::from_secs(5), dial_and_open(&comms, target)).await {
                Ok(Ok(session)) => held.push(session),
                Ok(Err(e)) => break e.to_string(),
                Err(_) => break "no answer within 5 s".to_string(),
            }
            got += 1;
        };
        filled.push(json!({"ip": ip.to_string(), "sessions": got, "stopped_by": stopped}));
        fillers.push(comms);
    }
    say(&json!({"phase": "armed", "script": "addr-standing", "filler_sessions": held.len()}));
    let stranger_full = answer_json(&one_session(&stranger, target).await);
    let silent_full = answer_json(&one_session(&silent.comms, target).await);
    let mut answers = Vec::new();
    for (ip, r) in &replayers {
        let mut a = answer_json(&one_session(&r.comms, target).await);
        a["ip"] = json!(ip.to_string());
        a["turns"] = json!(r.stats.turns.load(Ordering::SeqCst));
        a["headers_served"] = json!(r.stats.headers_served.load(Ordering::SeqCst));
        answers.push(a);
    }
    // asked again at the end: the sessions were still all taken when the last replayer asked
    let stranger_after = answer_json(&one_session(&stranger, target).await);
    Ok(json!({
        "script": "addr-standing", "armed": true, "filled": filled, "filler_sessions": held.len(), "fill_and_ask_s": filling.elapsed().as_secs_f64(),
        "stranger_before_the_fill": stranger_before, "stranger": stranger_full, "stranger_at_the_end": stranger_after, "silent": silent_full, "replayers": answers,
    }))
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// streams
// ---------------------------------------------------------------------------------------------------------------------------------------

/// Every identity asks for a header stream, takes one item to learn whether it was served, and never reads again.
pub async fn drain(shutdown: &Shutdown, target: &Peer, args: &AddressArgs) -> anyhow::Result<Value> {
    let mut held = Vec::new();
    let mut asked = Vec::new();
    for ip in &args.sources {
        let comms = spawn_comms(shutdown, None, *ip).await?;
        let answer = async {
            let (conn, mut client) = dial_and_open(&comms, target).await.map_err(|e| e.to_string())?;
            let mut stream = client.sync_agc_headers(AgcSyncHeadersRequest { start_height: 1, count: u64::MAX }).await.map_err(|e| e.to_string())?;
            match stream.next().await {
                Some(Ok(_)) => Ok((conn, client, stream)),
                Some(Err(e)) => Err(e.to_string()),
                None => Err("the stream ended empty".to_string()),
            }
        };
        match timeout(Duration::from_secs(10), answer).await {
            Ok(Ok(open)) => {
                asked.push(json!({"ip": ip.to_string(), "served": true}));
                held.push((comms, open));
            },
            Ok(Err(e)) => asked.push(json!({"ip": ip.to_string(), "served": false, "error": e})),
            Err(_) => asked.push(json!({"ip": ip.to_string(), "served": false, "error": "no answer within 10 s"})),
        }
    }
    say(&json!({"phase": "armed", "script": "addr-drain", "streams": asked}));
    let armed = Instant::now();
    tokio::time::sleep(Duration::from_secs(args.press_secs)).await;
    Ok(json!({
        "script": "addr-drain", "armed": true, "streams": asked, "pressed_s": armed.elapsed().as_secs_f64(),
        "connected_at_the_end": held.iter().filter(|(_, (conn, _, _))| conn.is_connected()).count(),
    }))
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// item flood
// ---------------------------------------------------------------------------------------------------------------------------------------

/// The node's answer to one submitted item, put in a bucket the leg counts. The strings are the node's own (`service.rs` `relay_item_from`,
/// `mempool.rs`), matched here so the leg can say which budget ran out without reading the node's log.
fn item_bucket(outcome: u32, reason: &str) -> &'static str {
    match outcome {
        0 => "accepted",
        1 => "refused",      // a verdict: the item was checked and failed (the broken SLH-DSA half)
        3 => "banned",
        _ if reason.contains("too many bad signatures") => "busy_bad_signature_range",
        _ if reason.contains("item-check budget") => "busy_item_budget",
        _ if reason.contains("no relay slot") => "busy_relay_slot",
        _ if reason.contains("too many bad proofs") => "busy_proof_budget",
        _ => "busy_other",
    }
}

/// One item sender's running tally, by bucket, plus the first time an item of its was accepted.
#[derive(Default)]
struct ItemTally {
    offered: u64,
    buckets: std::collections::BTreeMap<String, u64>,
    first_accept_s: Option<f64>,
}

impl ItemTally {
    fn add(&mut self, at: f64, outcome: u32, reason: &str) {
        self.offered += 1;
        let bucket = item_bucket(outcome, reason);
        *self.buckets.entry(bucket.to_string()).or_default() += 1;
        if bucket == "accepted" && self.first_accept_s.is_none() {
            self.first_accept_s = Some(at);
        }
    }

    fn json(&self, ip: IpAddr) -> Value {
        json!({"ip": ip.to_string(), "offered": self.offered, "accepted": self.buckets.get("accepted").copied().unwrap_or(0),
               "buckets": self.buckets, "first_accept_s": self.first_accept_s})
    }
}

/// How a sender is driven: an attacker floods a broken item, a DIFFERENT one each offer; an honest sender offers a fresh valid item every `honest_every`.
#[derive(Clone, Copy, PartialEq)]
enum ItemRole {
    Attacker,
    Honest,
}

/// The base item with ONE byte of its SLH-DSA half flipped, a different byte for each `off`, so every offer is a wire of its own whose cheap Ed25519 half
/// still verifies and whose full check must run (a refused item is never remembered, but a distinct one cannot even be mistaken for a copy). `region` is
/// `(start, len)` of the SLH-DSA half inside the wire; with none, the base is sent unchanged.
fn flip_slh(base: &[u8], region: Option<(usize, usize)>, off: usize) -> Vec<u8> {
    let mut w = base.to_vec();
    if let Some((start, len)) = region {
        if len > 0 && start + (off % len) < w.len() {
            w[start + (off % len)] ^= 0x01;
        }
    }
    w
}

/// One submit, reduced to `(outcome, reason)` or an error string: for the warm-up, where the answer is read at once.
async fn client_submit(client: &mut AgcSyncClient, kind: u32, wire: Vec<u8>) -> Result<(u32, String), String> {
    match client.submit_agc_item(AgcRelayItemRequest { kind, wire }).await {
        Ok(a) => Ok((a.outcome, a.reason)),
        Err(e) => Err(e.to_string()),
    }
}

/// One item sender: its session already open, it offers an item every `every` until `press` from `started`, beginning at `start_off` in `wires`, and tallies
/// the node's answers. An attacker breaks each wire afresh (`flip_slh`); an honest sender steps through distinct valid wires so none is a copy of the last.
#[allow(clippy::too_many_arguments)]
fn spawn_item_sender(
    comms: CommsNode,
    conn: PeerConnection,
    mut client: AgcSyncClient,
    ip: IpAddr,
    role: ItemRole,
    kind: u32,
    wires: Vec<Vec<u8>>,
    region: Option<(usize, usize)>,
    start_off: usize,
    every: Duration,
    started: Instant,
    press: Duration,
) -> tokio::task::JoinHandle<(IpAddr, ItemTally, Vec<Value>)> {
    tokio::spawn(async move {
        let _held = (comms, conn);
        let mut tally = ItemTally::default();
        let mut offers = Vec::new();      // kept in full for an honest sender only
        let mut off = 0usize;
        while started.elapsed() < press {
            let at = since(started, Instant::now());
            let idx = start_off + off;
            let wire = match role {
                ItemRole::Attacker => flip_slh(&wires[idx % wires.len()], region, idx),
                ItemRole::Honest => wires[idx % wires.len()].clone(),
            };
            off += 1;
            match client.submit_agc_item(AgcRelayItemRequest { kind, wire }).await {
                Ok(answer) => {
                    tally.add(at, answer.outcome, &answer.reason);
                    if role == ItemRole::Honest {
                        offers.push(json!({"at_s": at, "outcome": answer.outcome, "bucket": item_bucket(answer.outcome, &answer.reason), "reason": answer.reason}));
                    }
                },
                Err(e) => {
                    tally.offered += 1;
                    *tally.buckets.entry("error".to_string()).or_default() += 1;
                    if role == ItemRole::Honest {
                        offers.push(json!({"at_s": at, "error": e.to_string()}));
                    }
                    tokio::time::sleep(Duration::from_millis(200)).await;
                },
            }
            tokio::time::sleep(every.max(Duration::from_millis(1))).await;
        }
        (ip, tally, offers)
    })
}

/// A sender about to flood, its session open. `region` is set for an attacker (the SLH-DSA window to break), `start_off` is where it begins in `wires`.
struct Sender {
    label: &'static str,
    ip: IpAddr,
    role: ItemRole,
    wires: Vec<Vec<u8>>,
    region: Option<(usize, usize)>,
    start_off: usize,
    every: Duration,
    comms: CommsNode,
    conn: PeerConnection,
    client: AgcSyncClient,
}

/// How many valid items a sender with credit may offer before the flood to EARN credit (`ITEM_CREDIT_PER_VALID` per item that passes); the proof is that one
/// is accepted here, while the global budget is still full.
const CREDIT_WARMUP_TRIES: usize = 6;

/// **The item flood (DW-2433 in the report, never here).** Attackers at real addresses send items whose Ed25519 half is genuine and whose SLH-DSA half is
/// broken, a different one each offer, as fast as the node lets them; an honest stranger and an honest sender with credit each offer a VALID item every
/// `honest_every`. The sender with credit first earns it, before the flood, by getting one valid item accepted (recorded as `credit_proof`). It states no
/// verdict: it reports what each address offered and what the node answered. `slh_region` is `(start, len)` of the SLH-DSA half the attackers break.
#[allow(clippy::too_many_arguments)]
pub async fn items(
    shutdown: &Shutdown,
    target: &Peer,
    sources: &[IpAddr],
    press_secs: u64,
    kind: u32,
    broken_wires: Vec<Vec<u8>>,
    valid_wires: Vec<Vec<u8>>,
    slh_region: Option<(usize, usize)>,
    honest: &[IpAddr],
    credit: &[IpAddr],
    honest_every: Duration,
    rate_ms: u64,
) -> anyhow::Result<Value> {
    anyhow::ensure!(sources.is_empty() || !broken_wires.is_empty(), "at least one broken item wire is needed when there are attackers");
    anyhow::ensure!(sources.is_empty() || slh_region.is_some(), "--slh-region is needed so each attacker offer is a distinct broken wire");
    // Each honest sender gets its OWN disjoint slice of the valid wires, so two honest senders never offer the same item (which the second would see refused
    // as a copy, not admitted): `valid_wires` must hold enough for a slice each, the one with credit including its warm-up tries.
    let honest_senders = honest.len() + credit.len();
    anyhow::ensure!(honest_senders == 0 || valid_wires.len() >= honest_senders,
        "{} honest senders need at least that many valid wires, got {}", honest_senders, valid_wires.len());
    let per = if honest_senders == 0 { 0 } else { valid_wires.len() / honest_senders };
    let flood_every = Duration::from_millis(rate_ms);
    // Open a session for every sender first; a sender that gets none is named and not counted as armed.
    let mut senders: Vec<Sender> = Vec::new();
    let mut failed = Vec::new();
    let plan = sources.iter().map(|ip| ("attacker", *ip, ItemRole::Attacker, broken_wires.clone(), slh_region, flood_every))
        .chain(honest.iter().enumerate().map(|(h, ip)| ("honest_stranger", *ip, ItemRole::Honest, valid_wires[h * per..(h + 1) * per].to_vec(), None, honest_every)))
        .chain(credit.iter().enumerate().map(|(h, ip)| {
            let base = (honest.len() + h) * per;
            ("honest_with_credit", *ip, ItemRole::Honest, valid_wires[base..base + per].to_vec(), None, honest_every)
        }));
    for (label, ip, role, wires, region, every) in plan {
        let comms = spawn_comms(shutdown, None, ip).await?;
        match timeout(ASK_LIMIT, dial_and_open(&comms, target)).await {
            Ok(Ok((conn, client))) => senders.push(Sender { label, ip, role, wires, region, start_off: 0, every, comms, conn, client }),
            Ok(Err(e)) => failed.push(json!({"ip": ip.to_string(), "role": label, "why": e.to_string()})),
            Err(_) => failed.push(json!({"ip": ip.to_string(), "role": label, "why": format!("no session within {ASK_LIMIT:?}")})),
        }
    }
    // The warm-up: a sender with credit earns it before any attacker floods, so its first accept proves the credit is real.
    let mut credit_proofs = Vec::new();
    for s in senders.iter_mut().filter(|s| s.label == "honest_with_credit") {
        let mut proof = json!({"ip": s.ip.to_string(), "earned": false});
        for try_i in 0..CREDIT_WARMUP_TRIES.min(s.wires.len()) {
            let wire = s.wires[try_i].clone();
            match client_submit(&mut s.client, kind, wire).await {
                Ok((0, reason)) => {
                    proof = json!({"ip": s.ip.to_string(), "earned": true, "at_try": try_i, "reason": reason});
                    s.start_off = try_i + 1;
                    break;
                },
                Ok((outcome, reason)) => proof["last"] = json!({"try": try_i, "outcome": outcome, "reason": reason}),
                Err(e) => proof["last"] = json!({"try": try_i, "error": e}),
            }
            s.start_off = try_i + 1;
        }
        credit_proofs.push(proof);
    }
    // Now the flood: every sender starts its timed loop together.
    let started = Instant::now();
    let press = Duration::from_secs(press_secs);
    let mut tasks: Vec<(&str, IpAddr, tokio::task::JoinHandle<(IpAddr, ItemTally, Vec<Value>)>)> = Vec::new();
    for s in senders {
        let Sender { label, ip, role, wires, region, start_off, every, comms, conn, client } = s;
        tasks.push((label, ip, spawn_item_sender(comms, conn, client, ip, role, kind, wires, region, start_off, every, started, press)));
    }
    say(&json!({"phase": "armed", "script": "addr-items", "senders": tasks.len(), "without_a_session": failed.len(), "credit_proofs": credit_proofs}));
    let (mut attackers, mut honest_out) = (Vec::new(), Vec::new());
    for (label, _ip, task) in tasks {
        let (ip, tally, offers) = task.await.map_err(|e| anyhow::anyhow!("a sender task failed: {e}"))?;
        if label == "attacker" {
            attackers.push(tally.json(ip));
        } else {
            let mut j = tally.json(ip);
            j["role"] = json!(label);
            j["offers"] = json!(offers);
            honest_out.push(j);
        }
    }
    let wanted = sources.len() + honest.len() + credit.len();
    Ok(json!({
        "script": "addr-items", "armed": failed.len() < wanted, "pressed_s": started.elapsed().as_secs_f64(), "kind": kind,
        "attackers": attackers, "honest": honest_out, "credit_proofs": credit_proofs, "senders_that_got_no_session": failed,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    const SERVICE_SOURCE: &str = include_str!("../../../../base_layer/core/src/base_node/sync/agc_sync/service.rs");

    #[test]
    fn an_item_answer_falls_in_the_bucket_of_the_budget_that_ran_out() {
        assert_eq!(item_bucket(0, ""), "accepted");
        assert_eq!(item_bucket(1, "does not verify under the city's own key"), "refused");
        assert_eq!(item_bucket(3, "SenderBanned"), "banned");
        assert_eq!(item_bucket(2, "this node has had too many bad signatures from peers it does not know near you"), "busy_bad_signature_range");
        assert_eq!(item_bucket(2, "ItemOverBudget: this node's item-check budget for you is spent"), "busy_item_budget");
        assert_eq!(item_bucket(2, "this node has no relay slot free for you"), "busy_relay_slot");
        assert_eq!(item_bucket(2, "offer it again shortly"), "busy_other");
    }

    #[test]
    fn each_attacker_offer_is_a_distinct_broken_wire_with_its_ed25519_half_untouched() {
        let base = vec![7u8; 9_000];
        let (start, len) = (base.len() - SIG_LEN_FOR_TEST + ED_LEN_FOR_TEST, SIG_LEN_FOR_TEST - ED_LEN_FOR_TEST);
        let w0 = flip_slh(&base, Some((start, len)), 0);
        let w1 = flip_slh(&base, Some((start, len)), 1);
        assert_ne!(w0, w1, "two offers are two different wires");
        assert_eq!(w0.len(), base.len());
        // every flipped byte is inside the SLH-DSA half, never in the first ED bytes (the Ed25519 half) of the signature
        for off in [0usize, 1, 5, len - 1, len, len + 3] {
            let w = flip_slh(&base, Some((start, len)), off);
            let differ: Vec<usize> = (0..base.len()).filter(|&i| base[i] != w[i]).collect();
            assert_eq!(differ.len(), 1, "off {off}: exactly one byte changed");
            assert!(differ[0] >= start && differ[0] < start + len, "off {off}: the change is in the SLH-DSA half");
        }
        // with no region, the base is sent unchanged
        assert_eq!(flip_slh(&base, None, 3), base);
    }

    const SIG_LEN_FOR_TEST: usize = 7_920;
    const ED_LEN_FOR_TEST: usize = 64;

    #[test]
    fn a_senders_first_accepted_item_sets_its_time_once() {
        let mut t = ItemTally::default();
        t.add(1.0, 2, "item-check budget");
        t.add(2.0, 0, "");
        t.add(3.0, 0, "");
        assert_eq!(t.offered, 3);
        assert_eq!(t.first_accept_s, Some(2.0));
        assert_eq!(t.buckets.get("accepted").copied(), Some(2));
        assert_eq!(t.buckets.get("busy_item_budget").copied(), Some(1));
    }

    #[test]
    fn the_words_of_a_push_that_was_not_judged_are_the_nodes_own() {
        for words in [NETWORK_SPENT, NO_SLOT] {
            assert_eq!(SERVICE_SOURCE.matches(words).count(), 1, "{words}");
        }
    }

    #[test]
    fn a_push_is_counted_by_what_the_node_did_with_it() {
        let mut p = Pushes::default();
        for answer in [
            Some((2, "")),
            Some((1, "")),
            Some((2, "too many pushes from your address range added nothing; the poll will take this one")),
            Some((2, "this node has no push slot free for you, or already holds one of yours")),
            Some((0, "")),
            Some((3, "refused")),
            None,
        ] {
            p.add(answer);
        }
        assert_eq!((p.judged, p.network_spent, p.no_slot, p.other), (2, 1, 1, 3));
    }

    #[test]
    fn asks_of_one_sync_are_one_turn() {
        let t = Instant::now();
        let at = |ms: u64| t + Duration::from_millis(ms);
        assert_eq!(syncs(&[at(0), at(300), at(900), at(1_800), at(4_000)]), vec![at(0), at(4_000)]);
        assert!(syncs(&[]).is_empty());
    }

    #[test]
    fn a_public_source_address_is_refused() {
        assert!(check_sources(&["10.245.0.50".parse().unwrap(), "8.8.8.8".parse().unwrap()]).is_err());
        assert!(check_sources(&["10.245.0.50".parse().unwrap(), "10.247.1.9".parse().unwrap()]).is_ok());
    }
}
