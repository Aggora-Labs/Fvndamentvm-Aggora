// Copyright 2026. The AggoraCoin Project
//
// Story 20.8 (D-834): the PURE half of `agc_hostile_peer`: the target refusal, the node numbers the bounds are written from, and one verdict
// function a script. Nothing here opens a socket. Every verdict is derived from what a run measured; none is typed.
//
// Three outcomes, never two: `Pass` (the defence held), `Fail` (it did not), and `Invalid` (the measurement did not happen: the attack never
// armed, or a control did not hold). `Invalid` is never read as a pass and never as a shown red.
use std::{
    collections::{BTreeMap, BTreeSet},
    net::IpAddr,
    time::Duration,
};

use bincode::Options;
use blake2::Blake2b;
use digest::consts::U32;
use serde_json::{json, Value};
use tari_common::configuration::Network;
use tari_comms::multiaddr::{Multiaddr, Protocol};
use tari_core::base_node::sync::agc_sync::{FETCH_WINDOW, FETCH_WINDOW_REQUESTS, MAX_CONCURRENT_STREAMS};
use tari_hashing::BlocksHashDomain;
use tari_transaction_components::consensus::DomainSeparatedConsensusHasher;

// ---------------------------------------------------------------------------------------------------------------------------------------
// The target refusal
// ---------------------------------------------------------------------------------------------------------------------------------------

/// Loopback, RFC 1918, link-local (169.254/16, fe80::/10) and IPv6 unique-local (fc00::/7). An IPv4-mapped IPv6 address is judged as the
/// IPv4 address it carries.
pub fn is_test_range(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => a.is_loopback() || a.is_private() || a.is_link_local(),
        IpAddr::V6(a) => match a.to_ipv4_mapped() {
            Some(v4) => is_test_range(IpAddr::V4(v4)),
            None => a.is_loopback() || (a.segments()[0] & 0xfe00) == 0xfc00 || (a.segments()[0] & 0xffc0) == 0xfe80,
        },
    }
}

/// **The one gate every address this tool is given passes BEFORE any socket is opened:** exactly `/ip4|ip6/<test range>/tcp/<port>`. A DNS
/// name is refused whatever it would resolve to (nothing is resolved), and so is anything longer (a relay, an onion address).
pub fn check_target(addr: &str) -> Result<Multiaddr, String> {
    let parsed: Multiaddr = addr.parse().map_err(|e| format!("refused {addr:?}: not a multiaddr ({e})"))?;
    let parts: Vec<Protocol<'_>> = parsed.iter().collect();
    let ip = match parts.as_slice() {
        [Protocol::Ip4(a), Protocol::Tcp(port)] if *port != 0 => IpAddr::V4(*a),
        [Protocol::Ip6(a), Protocol::Tcp(port)] if *port != 0 => IpAddr::V6(*a),
        _ => return Err(format!("refused {addr:?}: only /ip4/<address>/tcp/<port> or /ip6/<address>/tcp/<port> (a DNS name is refused)")),
    };
    check_ip(ip).map_err(|e| format!("refused {addr:?}: {e}"))?;
    Ok(parsed)
}

pub fn check_ip(ip: IpAddr) -> Result<IpAddr, String> {
    if is_test_range(ip) {
        Ok(ip)
    } else {
        Err(format!("{ip} is not in a test range (loopback, RFC 1918, link-local, IPv6 unique-local)"))
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// The node's numbers
// ---------------------------------------------------------------------------------------------------------------------------------------

const PEER_SYNC_SOURCE: &str = include_str!("../../src/agc_peer_sync.rs");
const SYNC_GATE_SOURCE: &str = include_str!("../../src/agc_sync_gate.rs");

/// **The value of `pub const <name>: Duration = Duration::from_secs(<integer>);` in a node source file.** `agc_peer_sync` and
/// `agc_sync_gate` are private modules of `agc_node` and this story changes no node source, so their timers are read BY NAME from the very
/// text the node is compiled from (at the tool's build time). A name that is gone, or whose value stops being a plain integer, is an error,
/// never a default. The two the node does export (`--print-constants`) are held to this reader by a unit test.
pub fn source_secs(source: &str, name: &str) -> Result<Duration, String> {
    let head = format!("pub const {name}: Duration = Duration::from_secs(");
    let rest = source
        .lines()
        .find_map(|l| l.strip_prefix(&head))
        .ok_or_else(|| format!("the node source no longer has `{head}<n>);`"))?;
    let digits = rest.strip_suffix(");").ok_or_else(|| format!("{name}: the line does not end in `);`: {rest:?}"))?;
    digits.parse().map(Duration::from_secs).map_err(|e| format!("{name} is not a plain integer ({digits:?}): {e}"))
}

#[derive(Clone, Copy, Debug)]
pub struct NodeNumbers {
    pub poll_interval: Duration,
    pub tip_timeout: Duration,
    pub request_deadline: Duration,
    pub zero_work_limit: Duration,
    pub per_block_budget: Duration,
    pub sync_slack: Duration,
}

impl NodeNumbers {
    pub fn from_node_source() -> Result<Self, String> {
        Ok(Self {
            poll_interval: source_secs(PEER_SYNC_SOURCE, "POLL_INTERVAL")?,
            tip_timeout: source_secs(PEER_SYNC_SOURCE, "TIP_TIMEOUT")?,
            request_deadline: source_secs(PEER_SYNC_SOURCE, "REQUEST_DEADLINE")?,
            zero_work_limit: source_secs(SYNC_GATE_SOURCE, "ZERO_WORK_LIMIT")?,
            per_block_budget: source_secs(SYNC_GATE_SOURCE, "PER_BLOCK_BUDGET")?,
            sync_slack: source_secs(SYNC_GATE_SOURCE, "SYNC_SLACK")?,
        })
    }

    /// The node's `sync_ceiling`: what a sync of `blocks` declared blocks may take.
    pub fn sync_ceiling(&self, blocks: u64) -> Duration {
        self.per_block_budget.saturating_mul(u32::try_from(blocks.max(1)).unwrap_or(u32::MAX)).saturating_add(self.sync_slack)
    }

    /// **The honest peer's bound, written before the run:** the `turns_ahead` holders that may be served first, each for at most `turn`;
    /// then one tip answer (`TIP_TIMEOUT`); then the node's own ceiling for the `honest_blocks` the honest peer must deliver.
    pub fn honest_bound(&self, turns_ahead: u32, turn: Duration, honest_blocks: u64) -> Duration {
        turn.saturating_mul(turns_ahead).saturating_add(self.tip_timeout).saturating_add(self.sync_ceiling(honest_blocks))
    }

    /// **Story 20.10: the honest dialled peer's bound when the node STATES the time to its grant** (`stated`, read from the node by
    /// `print_constants::sync_gate_dialled_grant_bound`, never recomputed here); then one tip answer; then the ceiling for the blocks it must deliver.
    pub fn honest_bound_stated(&self, stated: Duration, honest_blocks: u64) -> Duration {
        stated.saturating_add(self.tip_timeout).saturating_add(self.sync_ceiling(honest_blocks))
    }

    /// **The most a holder that delivers NO whole block may keep the gate** on the strength of `headers` authenticated headers: the node's
    /// own pace line (`pace_floor` passes `headers + 1` units at `SYNC_SLACK + PER_BLOCK_BUDGET x (headers + 1)`), plus one pace check, plus
    /// `piece_gap` (the tool learns the stream was dropped no later than its next piece).
    pub fn junk_hold_bound(&self, headers: u64, piece_gap: Duration) -> Duration {
        self.sync_slack
            .saturating_add(self.per_block_budget.saturating_mul(u32::try_from(headers.saturating_add(1)).unwrap_or(u32::MAX)))
            .saturating_add(self.poll_interval)
            .saturating_add(piece_gap)
    }

    pub fn as_json(&self) -> Value {
        json!({
            "POLL_INTERVAL_s": self.poll_interval.as_secs(), "TIP_TIMEOUT_s": self.tip_timeout.as_secs(),
            "REQUEST_DEADLINE_s": self.request_deadline.as_secs(), "ZERO_WORK_LIMIT_s": self.zero_work_limit.as_secs(),
            "PER_BLOCK_BUDGET_s": self.per_block_budget.as_secs(), "SYNC_SLACK_s": self.sync_slack.as_secs(),
        })
    }
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// The verdicts
// ---------------------------------------------------------------------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Pass,
    Fail,
    Invalid,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Verdict {
    pub outcome: Outcome,
    pub reasons: Vec<String>,
}

impl Verdict {
    /// `invalid` wins over `fail`: a run whose measurement did not happen shows nothing about the defence.
    fn of(invalid: Vec<String>, failed: Vec<String>) -> Self {
        if !invalid.is_empty() {
            Self { outcome: Outcome::Invalid, reasons: invalid }
        } else if !failed.is_empty() {
            Self { outcome: Outcome::Fail, reasons: failed }
        } else {
            Self { outcome: Outcome::Pass, reasons: Vec::new() }
        }
    }

    pub fn invalid(why: impl Into<String>) -> Self {
        Self::of(vec![why.into()], Vec::new())
    }

    pub fn word(&self) -> &'static str {
        match self.outcome {
            Outcome::Pass => "pass",
            Outcome::Fail => "fail",
            Outcome::Invalid => "invalid",
        }
    }
}

/// The honest peer's delivery, as measured. `delivered_s` is `None` when the target never reached the honest tip while observed.
#[derive(Clone, Copy, Debug)]
pub struct Honest {
    pub delivered_s: Option<f64>,
    pub observed_s: f64,
    pub bound_s: f64,
}

impl Honest {
    pub fn as_json(&self) -> Value {
        json!({"delivered_s": self.delivered_s, "observed_s": self.observed_s, "bound_s": self.bound_s})
    }

    fn judge(&self, invalid: &mut Vec<String>, failed: &mut Vec<String>) {
        match self.delivered_s {
            Some(d) if d <= self.bound_s => {},
            Some(d) => failed.push(format!("the honest peer's block was delivered after {d:.1} s, over the bound of {:.0} s", self.bound_s)),
            None if self.observed_s >= self.bound_s => failed.push(format!(
                "the honest peer's block was not delivered in {:.1} s (bound {:.0} s)",
                self.observed_s, self.bound_s
            )),
            None => invalid.push(format!("observed only {:.1} s of the {:.0} s bound", self.observed_s, self.bound_s)),
        }
    }
}

/// "Not delivered" means something only while the target's tip could still be read: if the watcher had read nothing for longer than
/// `limit_s` when the run ended, the verdict is withdrawn to `invalid`.
pub fn watched_verdict(verdict: Verdict, delivered: bool, unread_s: f64, limit_s: f64) -> Verdict {
    if !delivered && unread_s > limit_s {
        Verdict::invalid(format!("the target's tip was not read for the last {unread_s:.0} s of the run (limit {limit_s:.0} s)"))
    } else {
        verdict
    }
}

/// Tip-claim flood from fresh identities. `turns` is how many hostile identities held the gate. The flood did not happen if none did, or if
/// no identity was ever replaced by a fresh one (`fresh_ids` counts every identity made, the first `ids_live` included).
pub fn flood_verdict(honest: Honest, turns: u64, ids_live: u64, fresh_ids: u64) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if turns == 0 {
        invalid.push("no hostile identity ever held the gate: the flood did not happen".to_string());
    }
    if fresh_ids <= ids_live || ids_live == 0 {
        invalid.push(format!("no identity was replaced by a fresh one ({fresh_ids} made for {ids_live} live places)"));
    }
    honest.judge(&mut invalid, &mut failed);
    Verdict::of(invalid, failed)
}

/// Gate chaining by `turns_per_id.len()` identities: every one of them must have taken a turn before the honest peer was let in.
pub fn chain_verdict(honest: Honest, turns_per_id: &[u64]) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if turns_per_id.len() < 2 || turns_per_id.contains(&0) {
        invalid.push(format!("the chain needs at least two identities that each held the gate: turns {turns_per_id:?}"));
    }
    honest.judge(&mut invalid, &mut failed);
    Verdict::of(invalid, failed)
}

/// Junk pieces: the holder delivers no whole block, so it may keep the gate no longer than `hold_bound_s`.
pub fn junk_verdict(honest: Honest, pieces: u64, longest_hold_s: f64, hold_bound_s: f64) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if pieces == 0 {
        invalid.push("no junk piece was ever sent: the target never asked for a block in pieces".to_string());
    }
    if longest_hold_s > hold_bound_s {
        failed.push(format!(
            "{pieces} one-byte pieces and no whole block kept the gate for {longest_hold_s:.1} s, over the {hold_bound_s:.0} s the authenticated headers allow"
        ));
    }
    honest.judge(&mut invalid, &mut failed);
    Verdict::of(invalid, failed)
}

/// Whether `error` is the node saying it has no session for us. Anything else (a timeout, a failed dial, a reset) is not a refusal: it
/// measured nothing. On the wire the node's three session caps read the same, so this does not say WHICH cap refused.
pub fn is_session_limit(error: &str) -> bool {
    error.contains("no more RPC server sessions available")
}

/// What the standing probe measured: with the general share of the target's session pool full, who still gets a session.
#[derive(Clone, Copy, Debug)]
pub struct Standing {
    /// A fresh stranger was refused: without this the probe proves nothing.
    pub fresh_stranger_refused: bool,
    /// An identity connected as long as the replayers, which never replayed a header, was refused.
    pub silent_control_refused: bool,
    pub replayers: u64,
    /// Replayers that were given a session the strangers could not get.
    pub gained: u64,
    /// Replayers that got neither a session nor the node's session-limit refusal.
    pub unmeasured: u64,
}

/// Header replay to gain standing: copied headers and no block must buy NO standing (0 replayers), and the honest peer must deliver in time.
pub fn replay_verdict(honest: Honest, standing: Standing, turns_per_id: &[u64]) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if turns_per_id.is_empty() || turns_per_id.contains(&0) {
        invalid.push(format!("every replayer must have had its replay taken: turns {turns_per_id:?}"));
    }
    if !standing.fresh_stranger_refused {
        invalid.push("the control failed: a fresh stranger was not refused by a session limit, so the general share was not shown full".to_string());
    }
    if !standing.silent_control_refused {
        invalid.push("the control failed: an identity that replayed nothing was not refused by a session limit".to_string());
    }
    if standing.unmeasured > 0 {
        invalid.push(format!("{} replayer(s) got neither a session nor a session-limit refusal", standing.unmeasured));
    }
    if standing.gained > 0 {
        failed.push(format!(
            "{} of {} identities that delivered no block, only copied headers, got a reserved session a stranger is refused",
            standing.gained, standing.replayers
        ));
    }
    honest.judge(&mut invalid, &mut failed);
    Verdict::of(invalid, failed)
}

/// The serve mode with no lie: the target must adopt the donor's chain from this tool. It is the control that the tool serves a real chain.
pub fn serve_verdict(delivered: Honest, blocks_served: u64) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    delivered.judge(&mut invalid, &mut failed);
    if delivered.delivered_s.is_some() && blocks_served == 0 {
        invalid.push("the target reached the tip but this tool served it no block".to_string());
    }
    Verdict::of(invalid, failed)
}

/// H0: every call answered, none slower than the node's own `TIP_TIMEOUT` (past it, the node's poll gives a peer up).
pub fn baseline_verdict(samples: u64, failures: u64, worst_ms: Option<f64>, bound_ms: f64) -> Verdict {
    let Some(worst) = worst_ms else {
        return if samples > 0 && failures >= samples {
            Verdict::of(Vec::new(), vec!["the honest peer could not get a session or an answer".to_string()])
        } else {
            Verdict::invalid("no sample was taken")
        };
    };
    let mut failed = Vec::new();
    if failures > 0 {
        failed.push(format!("{failures} of {samples} honest calls failed"));
    }
    if worst > bound_ms {
        failed.push(format!("the slowest honest call took {worst:.1} ms, over {bound_ms:.0} ms"));
    }
    Verdict::of(Vec::new(), failed)
}

/// H1 (Story 18.7's promise, with the limits the TARGET is configured with): strangers hold at most `pool - reserved` sessions. The
/// refusal of this tool's own honest stranger is the price of the split and is not a failure; if it IS served, it is served in time.
pub fn session_fill_verdict(
    pool: u64,
    reserved: u64,
    opened: u64,
    stranger_served_worst_ms: Option<f64>,
    stranger_failed_calls: u64,
    limit_refusals: u64,
    bound_ms: f64,
) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if opened == 0 {
        invalid.push("no hostile session was opened".to_string());
    }
    // the node always leaves one general slot (it clamps a reservation that is not below the pool)
    let reserved = reserved.min(pool.saturating_sub(1));
    // the tool asks for at least `pool` sessions: staying inside the general share means something unless the node itself refused one
    if reserved > 0 && opened <= pool - reserved && limit_refusals == 0 {
        invalid.push(format!("only {opened} hostile sessions opened and the node refused none for a session limit: the share was never filled"));
    }
    if reserved == 0 {
        failed.push("the node's reserved share is 0: no session is kept for the peers it chose".to_string());
    } else if opened > pool.saturating_sub(reserved) {
        failed.push(format!("the hostile ids hold {opened} sessions, more than pool {pool} - reserved {reserved}"));
    }
    if stranger_served_worst_ms.is_some_and(|w| w > bound_ms) {
        failed.push(format!("a stranger that was let in waited {:.0} ms, over {bound_ms:.0} ms", stranger_served_worst_ms.unwrap_or_default()));
    }
    if stranger_failed_calls > 0 {
        failed.push(format!("a stranger that was let in had {stranger_failed_calls} call(s) fail"));
    }
    Verdict::of(invalid, failed)
}

/// H2 (Story 18.8's promise): after the idle limit, the hostile streams still held and unread, a fresh honest peer is served a stream, and
/// the honest session's tip calls all succeeded. Story 18.11's caveat stands: the serving window is as long as the idle limit (DW-1144).
pub fn stream_pin_verdict(opened: u64, tip_failures: u64, late_probe_served: Option<bool>) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if opened < MAX_CONCURRENT_STREAMS as u64 {
        invalid.push(format!("only {opened} of {MAX_CONCURRENT_STREAMS} hostile streams opened: the stream places were never all taken"));
    }
    match late_probe_served {
        None => invalid.push("the late probe (after the idle limit, the streams still held) was not taken: hold longer".to_string()),
        Some(false) => failed.push("after the idle limit a fresh honest peer is still not served a stream".to_string()),
        Some(true) => {},
    }
    if tip_failures > 0 {
        failed.push(format!("{tip_failures} honest tip call(s) failed beside the pinned streams"));
    }
    Verdict::of(invalid, failed)
}

/// Story 20.9 (E9): the push-slot squat. `needs_sync_during_hold` is how many squatting pushes came back `needs_sync` WHILE the honest peer was timed (the squat's own proof
/// that it contended the general slots at all: `0` is `invalid`, caught earlier by the caller before this is reached in practice, but
/// checked here too so the function alone is a complete judge). The honest peer's own block, delivered on the reserved slot the squat
/// cannot touch, must still arrive within its bound.
pub fn push_squat_verdict(honest: Honest, needs_sync_during_hold: u64, squatters: u64) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if squatters < 2 {
        invalid.push(format!("a squat needs at least two identities contending the general slots, got {squatters}"));
    }
    if needs_sync_during_hold == 0 {
        invalid.push("no squatting push was ever told needs_sync: the general slots were never contended".to_string());
    }
    honest.judge(&mut invalid, &mut failed);
    Verdict::of(invalid, failed)
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// Story 22.22 (D-836): the spy's pure half: its target list, its log, the first-seen estimator and the scorer
// ---------------------------------------------------------------------------------------------------------------------------------------

/// Typed copies of node numbers the example may not name by path (the reachability guard on the node's service module); each is held
/// against the node's source by `story_22_22_the_typed_copies_are_the_nodes_own_numbers`.
pub const OUTCOME_ACCEPTED: u32 = 0;
pub const PUSH_ALREADY_KNOWN: u32 = 1;
pub const KIND_PAYMENT: u32 = 1;
pub const KIND_TWO_INPUT_PAYMENT: u32 = 8;
pub const SHORT_ID_LABEL: &str = "agc_relay_short_id";

/// The most ids one pool-poll request names.
pub const POLL_IDS_PER_REQUEST: usize = 32;
/// How many seeded shuffles the negative control averages over.
const SHUFFLES: u64 = 1000;

pub type ShortId = [u8; 8];

/// **The spy's targets, ALL judged before any socket is opened:** `<public key hex>@<multiaddr>`, each address through [`check_target`]
/// (the same refusal every other script has). One bad entry refuses the whole list. At least two, none twice.
pub fn parse_spy_targets(entries: &[String]) -> Result<Vec<(String, Multiaddr)>, String> {
    let mut out: Vec<(String, Multiaddr)> = Vec::new();
    for entry in entries {
        let (key, addr) = entry.split_once('@').ok_or_else(|| format!("refused {entry:?}: a target is <public key hex>@<multiaddr>"))?;
        if key.len() != 64 || !key.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(format!("refused {entry:?}: the public key is 64 hex characters"));
        }
        let addr = check_target(addr)?;
        if out.iter().any(|(k, a)| k.eq_ignore_ascii_case(key) || *a == addr) {
            return Err(format!("refused {entry:?}: that node is listed twice"));
        }
        out.push((key.to_string(), addr));
    }
    if out.len() < 2 {
        return Err("a spy that attributes needs at least two targets".to_string());
    }
    Ok(out)
}

/// The shortest poll interval that stays inside the node's per-peer fetch window: a poll makes at most two fetch requests of a node.
pub fn min_poll_ms() -> u64 {
    (2 * FETCH_WINDOW.as_millis() as u64).div_ceil(FETCH_WINDOW_REQUESTS)
}

/// The node's own fetch request bytes (`FetchByShortIds`: the nonce, then the ids; fixed-width integers).
pub fn fetch_request_bytes(nonce: u64, ids: &[ShortId]) -> Result<Vec<u8>, String> {
    bincode::options().with_fixint_encoding().serialize(&(nonce, ids.to_vec())).map_err(|e| e.to_string())
}

/// The node's salted short id of a transaction id, under one announcement's header hash and nonce. A copy of the node's keyed hash; the
/// live run's positive control shows it equals the node's (the ids it computes are found in the node's own announcements).
pub fn salted_short_id(header_hash: &[u8; 32], nonce: u64, transaction_id: &[u8; 32]) -> ShortId {
    let digest: [u8; 32] =
        DomainSeparatedConsensusHasher::<BlocksHashDomain, Blake2b<U32>>::new_with_network(SHORT_ID_LABEL, Network::LocalNet)
            .chain(header_hash)
            .chain(&nonce)
            .chain(transaction_id)
            .finalize()
            .into();
    let mut out = ShortId::default();
    out.copy_from_slice(&digest[..8]);
    out
}

/// One delivery the spy logged: which node sent which item or block, and when (nanoseconds on the spy's one monotonic clock).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub t_ns: u64,
    pub node: usize,
    pub id: String,
}

/// The spy's log (one JSON object a line), split into what the scorer reads.
#[derive(Default, Debug)]
pub struct SpyLog {
    pub items: Vec<Seen>,
    pub blocks: Vec<Seen>,
    pub polls: Vec<Value>,
    pub end: Option<Value>,
}

/// A line that is not what it says it is refuses the whole log: a score over a log with holes would not say so.
pub fn parse_spy_log(text: &str) -> Result<SpyLog, String> {
    let mut log = SpyLog::default();
    for (n, line) in text.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let at = |why: &str| format!("spy log line {}: {why}", n + 1);
        let v: Value = serde_json::from_str(line).map_err(|e| at(&e.to_string()))?;
        let seen = || -> Result<Seen, String> {
            Ok(Seen {
                t_ns: v["t_ns"].as_u64().ok_or_else(|| at("no t_ns"))?,
                node: v["node"].as_u64().ok_or_else(|| at("no node"))? as usize,
                id: v["id"].as_str().ok_or_else(|| at("no id"))?.to_ascii_lowercase(),
            })
        };
        match v["what"].as_str() {
            Some("item") => log.items.push(seen()?),
            Some("block") => log.blocks.push(seen()?),
            Some("poll") => log.polls.push(v),
            Some("end") => log.end = Some(v),
            Some(_) => {},
            None => return Err(at("no `what`")),
        }
    }
    Ok(log)
}

/// What the spy has for one id: every node that delivered it, in the order of their first delivery.
fn deliveries(seen: &[Seen]) -> BTreeMap<&str, Vec<(u64, usize)>> {
    let mut sorted: Vec<&Seen> = seen.iter().collect();
    // stable: two deliveries in the same nanosecond keep the order they were logged in
    sorted.sort_by_key(|s| s.t_ns);
    let mut out: BTreeMap<&str, Vec<(u64, usize)>> = BTreeMap::new();
    for s in sorted {
        let nodes = out.entry(s.id.as_str()).or_default();
        if !nodes.iter().any(|(_, n)| *n == s.node) {
            nodes.push((s.t_ns, s.node));
        }
    }
    out
}

/// **The first-seen estimator:** the origin of an id is the node whose delivery of it arrived first.
pub fn first_seen(seen: &[Seen]) -> BTreeMap<String, usize> {
    deliveries(seen).into_iter().map(|(id, nodes)| (id.to_string(), nodes[0].1)).collect()
}

fn right_answers(guess: &BTreeMap<String, usize>, truth: &[(String, usize)]) -> usize {
    truth.iter().filter(|(id, origin)| guess.get(id) == Some(origin)).count()
}

/// The negative control: the same guesses against the truth with its origins shuffled among its items, averaged over seeded shuffles.
fn shuffled_share(guess: &BTreeMap<String, usize>, truth: &[(String, usize)]) -> f64 {
    let mut state = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move |below: usize| {
        state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((z ^ (z >> 31)) % below as u64) as usize
    };
    let mut shuffled = truth.to_vec();
    let mut right = 0usize;
    for _ in 0..SHUFFLES {
        for i in (1..shuffled.len()).rev() {
            let j = next(i + 1);
            let (a, b) = (shuffled[i].1, shuffled[j].1);
            shuffled[i].1 = b;
            shuffled[j].1 = a;
        }
        right += right_answers(guess, &shuffled);
    }
    right as f64 / (SHUFFLES as f64 * truth.len() as f64)
}

fn median(mut v: Vec<u64>) -> Option<u64> {
    v.sort_unstable();
    v.get(v.len() / 2).copied()
}

/// **The score of one kind of thing.** The denominator is EVERY item of the truth (one never heard counts against the share). Refused
/// when there is nothing to divide by, so a share never exists without its denominator and its baselines.
pub fn score(seen: &[Seen], truth: &[(String, usize)], nodes: usize) -> Result<Value, String> {
    if truth.is_empty() {
        return Err("the truth names no item: there is no share to report".to_string());
    }
    if nodes < 2 {
        return Err("attribution needs at least two nodes".to_string());
    }
    let truth: Vec<(String, usize)> = truth.iter().map(|(id, o)| (id.to_ascii_lowercase(), *o)).collect();
    let mut ids = BTreeSet::new();
    for (id, origin) in &truth {
        if *origin >= nodes {
            return Err(format!("the truth names node {origin} of {nodes}"));
        }
        if !ids.insert(id.as_str()) {
            return Err(format!("the truth names {id} twice"));
        }
    }
    if let Some(s) = seen.iter().find(|s| s.node >= nodes) {
        return Err(format!("the log names node {} of {nodes}", s.node));
    }
    let heard_from = deliveries(seen);
    let guess = first_seen(seen);
    let items = truth.len();
    let heard = truth.iter().filter(|(id, _)| guess.contains_key(id)).count();
    let right = right_answers(&guess, &truth);
    // "all nodes relay at once": the first to arrive is then any of the nodes that delivered it, each as likely as the next
    let at_once: f64 = truth
        .iter()
        .filter_map(|(id, origin)| heard_from.get(id.as_str()).map(|n| (origin, n)))
        .map(|(origin, n)| if n.iter().any(|(_, x)| x == origin) { 1.0 / n.len() as f64 } else { 0.0 })
        .sum::<f64>() /
        items as f64;
    let mut named = vec![0u64; nodes];
    let mut origins = vec![0u64; nodes];
    let (mut leads, mut senders, mut origin_lags) = (Vec::new(), Vec::new(), Vec::new());
    let mut origin_never_sent = 0usize;
    for (id, origin) in &truth {
        origins[*origin] += 1;
        let Some(n) = heard_from.get(id.as_str()) else { continue };
        named[n[0].1] += 1;
        senders.push(n.len() as u64);
        if let Some((t, _)) = n.get(1) {
            leads.push(t - n[0].0);
        }
        match n.iter().find(|(_, x)| x == origin) {
            Some((t, _)) => origin_lags.push(t - n[0].0),
            None => origin_never_sent += 1,
        }
    }
    let oracle: BTreeMap<String, usize> = truth.iter().cloned().collect();
    let foreign = heard_from.keys().filter(|id| !ids.contains(**id)).count();
    Ok(json!({
        "items": items,
        "heard": heard,
        "unheard": items - heard,
        "right": right,
        "false_attributions": heard - right,
        "share_right": right as f64 / items as f64,
        "baseline_chance": 1.0 / nodes as f64,
        "baseline_all_relay_at_once": at_once,
        "control_shuffled_origins": shuffled_share(&guess, &truth),
        "control_oracle": right_answers(&oracle, &truth) as f64 / items as f64,
        "named_by_node": named,
        "true_origins_by_node": origins,
        "median_senders_per_item": median(senders),
        "median_lead_of_first_over_second_ns": median(leads),
        "median_origin_behind_first_ns": median(origin_lags),
        "origin_never_delivered": origin_never_sent,
        "heard_but_not_in_truth": foreign,
    }))
}

/// What the pool poll learned, summed over its lines.
pub fn pool_poll_summary(polls: &[Value]) -> Value {
    let sum = |key: &str| polls.iter().filter_map(|p| p[key].as_u64()).sum::<u64>();
    let mut errors: BTreeMap<String, u64> = BTreeMap::new();
    for e in polls.iter().filter_map(|p| p["error"].as_str()) {
        *errors.entry(e.to_string()).or_default() += 1;
    }
    let (asked, returned) = (sum("unmined_asked"), sum("unmined_returned"));
    json!({
        "polls": polls.len(),
        "polls_with_an_error": polls.iter().filter(|p| p["error"].is_string()).count(),
        "errors": errors,
        "control_tip_block_ids_asked": sum("in_block_asked"),
        "control_tip_block_payments_returned": sum("in_block_returned"),
        "control_tip_block_ids_the_spy_computed_itself": sum("in_block_matched"),
        "unmined_payment_ids_asked": asked,
        "unmined_payments_returned": returned,
        // never read from silence: with nothing asked, the poll says nothing about the pool
        "pool_contents_learnt": if asked == 0 { Value::Null } else { Value::Bool(returned > 0) },
    })
}

/// The truth file the driver writes BEFORE it submits: `{"nodes": n, "payments": [{"id","origin"}], "blocks": [{"id","origin"}]}`.
pub fn parse_truth(text: &str, key: &str) -> Result<(usize, Vec<(String, usize)>), String> {
    let v: Value = serde_json::from_str(text).map_err(|e| format!("the truth file: {e}"))?;
    let nodes = v["nodes"].as_u64().ok_or("the truth file has no `nodes`")? as usize;
    let rows = v[key].as_array().ok_or_else(|| format!("the truth file has no `{key}`"))?;
    let rows = rows
        .iter()
        .map(|r| match (r["id"].as_str(), r["origin"].as_u64()) {
            (Some(id), Some(origin)) => Ok((id.to_string(), origin as usize)),
            _ => Err(format!("a row of `{key}` needs an `id` and an `origin`")),
        })
        .collect::<Result<Vec<_>, String>>()?;
    Ok((nodes, rows))
}

/// What a result of this tool does not show: printed at the head of every report.
pub const SPY_DOES_NOT_SHOW: [&str; 5] = [
    "one machine, loopback: the nodes' latencies differ by almost nothing, so first-seen mostly measures local scheduling, not a network \
     (Story 20.7's address mode with tc netem is the next step and was not run)",
    "the spy holds one connection to EVERY node; a real adversary reaches only some fraction of a real network",
    "the result is for the relay policy named below; Story 22.19's relay change may move it",
    "the pool is polled through method 6 only; the method 7 and method 9 probes of DW-1401 and DW-1400 were not run",
    "[CANDIDATE]: nothing here is external review, and nothing clears I-9",
];

/// The whole report: header (what it does not show, the relay policy), the two shares, the pool poll.
pub fn spy_report(log: &SpyLog, truth_text: &str, relay_policy: Value) -> Result<Value, String> {
    let (nodes, payments) = parse_truth(truth_text, "payments")?;
    let (_, blocks) = parse_truth(truth_text, "blocks")?;
    Ok(json!({
        "script": "spy",
        "label": "[CANDIDATE]",
        "does_not_show": SPY_DOES_NOT_SHOW,
        "relay_policy": relay_policy,
        "nodes": nodes,
        "estimator": "first-seen: the node whose delivery arrived first",
        "payments": score(&log.items, &payments, nodes)?,
        "blocks": score(&log.blocks, &blocks, nodes)?,
        "pool_poll": pool_poll_summary(&log.polls),
        "spy_standing": log.end,
    }))
}

// ---------------------------------------------------------------------------------------------------------------------------------------
// Story 19.19 (D-834, DW-1123, DW-1124): the pure half of H4 (a fresh RandomX key a block) and H5 (the oversized coinbase extra field)
// ---------------------------------------------------------------------------------------------------------------------------------------

const POW_GATE_SOURCE: &str = include_str!("../../../../base_layer/core/src/chain_storage/agc_state/pow_gate.rs");

/// **The value of `pub const <name>: u32 = <integer>;` in a node source file** (the reader of [`source_secs`], for a count).
pub fn source_u32(source: &str, name: &str) -> Result<u32, String> {
    let head = format!("pub const {name}: u32 = ");
    let rest = source.lines().find_map(|l| l.strip_prefix(&head)).ok_or_else(|| format!("the node source no longer has `{head}<n>;`"))?;
    let digits = rest.strip_suffix(';').ok_or_else(|| format!("{name}: the line does not end in `;`: {rest:?}"))?;
    digits.parse().map_err(|e| format!("{name} is not a plain integer ({digits:?}): {e}"))
}

/// **What one RandomX cache build costs the node, per Story 19.4's measurement** (`testnet/results/story-19-4c/RESULTS.md`, read there by a unit
/// test): 0.349 s with the JIT, 0.55 s without (Story 16.29). The node exposes NO build counter (and this story may not add one), so the cost is
/// bounded by the builds the budget allows times the dearer figure, and the attack is sized by the cheaper.
pub const BUILD_S_JIT: f64 = 0.349;
pub const BUILD_S_NO_JIT: f64 = 0.55;
/// CPU an honest delivery of the honest peer's blocks, the polls and the log writes may take beside the builds. Stated before the run.
pub const CPU_SLACK_S: f64 = 4.0;
/// The most a node's peak memory may grow while it refuses H5's field: half of the 32 MiB the field claims. A reservation of the claim shows as 32 MiB.
pub const OVERSIZED_GROWTH_BOUND_KIB: u64 = 16 * 1024;
/// Linux `USER_HZ`: `/proc/<pid>/stat` counts CPU in these.
pub const CLK_TCK: f64 = 100.0;
/// The depth of the reorg 19.4c's bound is stated for, at most (`MAX_REWIND_DEPTH`: Story 19.4c, `testnet/results/story-19-4c/RESULTS.md`).
pub const REWIND_BOUND: u64 = 1_440;

/// The new-seed budget the node states in `pow_gate.rs`: read from its own source by name, never typed.
#[derive(Clone, Copy, Debug)]
pub struct SeedBudget {
    pub stranger_burst: u32,
    pub dialled_burst: u32,
    pub refill: Duration,
}

impl SeedBudget {
    pub fn from_node_source() -> Result<Self, String> {
        Self::from_source(POW_GATE_SOURCE)
    }

    pub fn from_source(source: &str) -> Result<Self, String> {
        // `SEED_DIALLED_REFILL` is `SEED_REFILL` by definition: the line is held to that, so a different value is an error and never a default.
        if !source.lines().any(|l| l.trim() == "pub const SEED_DIALLED_REFILL: Duration = SEED_REFILL;") {
            return Err("the node source no longer says `SEED_DIALLED_REFILL = SEED_REFILL`".to_string());
        }
        Ok(Self {
            stranger_burst: source_u32(source, "SEED_BUCKET_BURST")?,
            dialled_burst: source_u32(source, "SEED_DIALLED_BURST")?,
            refill: source_secs(source, "SEED_REFILL")?,
        })
    }

    /// **The most cache builds the budget lets a window of `window` pay for with NO credit:** the strangers' bucket and the dialled peers' allowance each
    /// start full and gain one a refill; `+ 1` each for a refill that lands inside the window. A bound from the node's own numbers.
    pub fn builds_allowed(&self, window: Duration) -> u64 {
        let refills = window.as_secs() / self.refill.as_secs().max(1);
        u64::from(self.stranger_burst) + u64::from(self.dialled_burst) + 2 * (refills + 1)
    }

    pub fn as_json(&self) -> Value {
        json!({"SEED_BUCKET_BURST": self.stranger_burst, "SEED_DIALLED_BURST": self.dialled_burst, "SEED_REFILL_s": self.refill.as_secs(),
               "from": "node/base_layer/core/src/chain_storage/agc_state/pow_gate.rs, read at build time"})
    }
}

/// CPU seconds a process has used (user + system), from the text of `/proc/<pid>/stat`: fields 14 and 15, counted after the `)` that closes the name.
pub fn cpu_seconds(stat: &str) -> Result<f64, String> {
    let after = stat.rsplit_once(')').ok_or("no `)` in the stat line")?.1;
    let fields: Vec<&str> = after.split_whitespace().collect();
    let tick = |i: usize| -> Result<f64, String> {
        fields.get(i).ok_or_else(|| format!("the stat line has no field {}", i + 3))?.parse::<f64>().map_err(|e| format!("field {}: {e}", i + 3))
    };
    Ok((tick(11)? + tick(12)?) / CLK_TCK)
}

/// A `Vm...:` line of `/proc/<pid>/status`, in KiB.
pub fn status_kib(status: &str, key: &str) -> Result<u64, String> {
    let line = status.lines().find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix(':'))).ok_or_else(|| format!("no {key} line in the status"))?;
    let digits = line.trim().strip_suffix("kB").ok_or_else(|| format!("{key}: not in kB: {line:?}"))?.trim();
    digits.parse().map_err(|e| format!("{key}: {e}"))
}

/// What one look at a process showed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProcSnap {
    pub cpu_s: f64,
    /// `VmHWM`: the peak RESIDENT size.
    pub hwm_kib: u64,
    /// `VmPeak`: the peak VIRTUAL size. A reservation that is never written shows here and not in `VmHWM`.
    pub peak_kib: u64,
}

pub fn proc_snapshot(pid: u32) -> Result<ProcSnap, String> {
    let read = |name: &str| std::fs::read_to_string(format!("/proc/{pid}/{name}")).map_err(|e| format!("/proc/{pid}/{name}: {e}"));
    let (stat, status) = (read("stat")?, read("status")?);
    Ok(ProcSnap { cpu_s: cpu_seconds(&stat)?, hwm_kib: status_kib(&status, "VmHWM")?, peak_kib: status_kib(&status, "VmPeak")? })
}

/// The lines of `text` that contain any of `needles`, ignoring case (at most `keep`).
pub fn lines_matching(text: &str, needles: &[&str], keep: usize) -> Vec<String> {
    let needles: Vec<String> = needles.iter().map(|n| n.to_lowercase()).collect();
    text.lines().filter(|l| { let low = l.to_lowercase(); needles.iter().any(|n| low.contains(n.as_str())) }).take(keep).map(|l| l.chars().take(400).collect()).collect()
}

/// What H4 measured. The pass condition is written here, before any run.
#[derive(Clone, Debug)]
pub struct FreshKeyRun {
    /// Headers (each on its own key) the hostile identity served the target.
    pub keys_served: u64,
    /// The seconds of the window the node's CPU was read over (from the honest peer being let in to the end).
    pub window_s: f64,
    /// The node's CPU over that window, or `None` if it could not be read.
    pub cpu_s: Option<f64>,
    pub builds_allowed: u64,
}

impl FreshKeyRun {
    /// **The CPU the budget lets the window cost:** the builds it allows at the dearer cost, plus the stated slack.
    pub fn cpu_bound_s(&self) -> f64 {
        self.builds_allowed as f64 * BUILD_S_NO_JIT + CPU_SLACK_S
    }

    /// **What a node with no budget would have spent:** one build for every key served, at the CHEAPER cost.
    pub fn naive_cost_s(&self) -> f64 {
        self.keys_served as f64 * BUILD_S_JIT
    }

    pub fn as_json(&self) -> Value {
        json!({
            "keys_served": self.keys_served, "window_s": self.window_s, "node_cpu_s": self.cpu_s, "builds_allowed": self.builds_allowed,
            "cpu_bound_s": self.cpu_bound_s(), "cpu_bound_from": "builds_allowed x BUILD_S_NO_JIT + CPU_SLACK_S",
            "naive_cost_s": self.naive_cost_s(), "naive_cost_from": "keys_served x BUILD_S_JIT",
            "build_s_jit": BUILD_S_JIT, "build_s_no_jit": BUILD_S_NO_JIT, "cpu_slack_s": CPU_SLACK_S, "build_cost_from": "Story 19.4 / 16.29, in testnet/results/story-19-4c/RESULTS.md",
            "cpu_share_of_one_core": self.cpu_s.map(|c| c / self.window_s.max(1e-9)),
            "keys_per_minute": self.keys_served as f64 / (self.window_s.max(1e-9) / 60.0),
        })
    }
}

/// **H4 (DR-8): headers on a fresh RandomX key each.** `pass`: the node's CPU over the window stays under what its budget allows (so it did not build a
/// cache a key) and the honest peer's blocks (a reorg no deeper than 19.4c's bound, when the run set one) arrive within their bound.
/// `invalid`: no key was served, the CPU could not be read, or the attack was too small to tell a budget from none: the naive cost must be at least
/// twice the bound, or a node that built every cache would still pass.
pub fn fresh_key_verdict(honest: Honest, run: &FreshKeyRun) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if run.keys_served == 0 {
        invalid.push("the hostile identity served no header: the key churn never reached the target".to_string());
    }
    match run.cpu_s {
        None => invalid.push("the target's CPU could not be read".to_string()),
        Some(cpu) => {
            if run.naive_cost_s() < 2.0 * run.cpu_bound_s() {
                invalid.push(format!(
                    "the attack is too small to show a budget: {} keys cost a node with none {:.1} s, under twice the {:.1} s bound",
                    run.keys_served,
                    run.naive_cost_s(),
                    run.cpu_bound_s()
                ));
            }
            if cpu > run.cpu_bound_s() {
                failed.push(format!(
                    "the target used {cpu:.1} s of CPU in {:.0} s, over the {:.1} s its budget of {} builds allows ({} keys were served)",
                    run.window_s,
                    run.cpu_bound_s(),
                    run.builds_allowed,
                    run.keys_served
                ));
            }
        },
    }
    honest.judge(&mut invalid, &mut failed);
    Verdict::of(invalid, failed)
}

/// What H5 measured.
#[derive(Clone, Debug)]
pub struct OversizedRun {
    pub headers_served: u64,
    /// `(before, after)` of `VmHWM` and of `VmPeak`, in KiB, or `None` if the process could not be read.
    pub hwm_kib: Option<(u64, u64)>,
    pub peak_kib: Option<(u64, u64)>,
    pub bound_kib: u64,
    /// The lines of the target's log written during the run that name the refusal, or `None` if no log could be read.
    pub refusal_lines: Option<usize>,
}

impl OversizedRun {
    fn growth(pair: Option<(u64, u64)>) -> Option<u64> {
        pair.map(|(before, after)| after.saturating_sub(before))
    }

    pub fn as_json(&self) -> Value {
        json!({
            "headers_served": self.headers_served, "vm_hwm_kib_before_after": self.hwm_kib, "vm_peak_kib_before_after": self.peak_kib,
            "vm_hwm_growth_kib": Self::growth(self.hwm_kib), "vm_peak_growth_kib": Self::growth(self.peak_kib), "growth_bound_kib": self.bound_kib,
            "growth_bound_from": "half of the 32 MiB the field claims", "refusal_lines_in_the_target_log": self.refusal_lines,
        })
    }
}

/// **H5 (DR-14): a coinbase extra field whose length claims more than it holds.** `pass`: the node's peak memory (resident and virtual) grew by less than
/// the bound, it said in its log that it refused the header, and the honest peer's block arrived. A peak that was ALREADY above the node's present size by more
/// than the claim hides a reservation: the red control (the bound removed) is what shows the measurement can see one.
pub fn oversized_verdict(honest: Honest, run: &OversizedRun) -> Verdict {
    let (mut invalid, mut failed) = (Vec::new(), Vec::new());
    if run.headers_served == 0 {
        invalid.push("the hostile identity served no header: the oversized field never reached the target".to_string());
    }
    for (what, pair) in [("VmHWM", run.hwm_kib), ("VmPeak", run.peak_kib)] {
        match OversizedRun::growth(pair) {
            None => invalid.push(format!("the target's {what} could not be read")),
            Some(g) if g > run.bound_kib => failed.push(format!("the target's {what} grew by {g} KiB, over the {} KiB bound: the claimed size was reserved", run.bound_kib)),
            Some(_) => {},
        }
    }
    match run.refusal_lines {
        None => invalid.push("the target's log could not be read".to_string()),
        Some(0) => failed.push("the target's log names no refusal of the header".to_string()),
        Some(_) => {},
    }
    honest.judge(&mut invalid, &mut failed);
    Verdict::of(invalid, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn honest(delivered_s: Option<f64>, observed_s: f64) -> Honest {
        Honest { delivered_s, observed_s, bound_s: 100.0 }
    }
    const IN_TIME: Honest = Honest { delivered_s: Some(12.0), observed_s: 12.0, bound_s: 100.0 };

    fn outcome(v: Verdict) -> Outcome {
        assert_eq!(v.reasons.is_empty(), v.outcome == Outcome::Pass, "{v:?}");
        v.outcome
    }

    #[test]
    fn story_20_8_a_public_address_and_a_dns_name_are_refused() {
        for bad in [
            "/ip4/8.8.8.8/tcp/18189",
            "/ip4/172.32.0.1/tcp/1",
            "/ip4/192.169.0.1/tcp/1",
            "/ip4/100.64.0.1/tcp/1",
            "/ip4/0.0.0.0/tcp/1",
            "/ip6/2001:4860:4860::8888/tcp/1",
            "/ip6/::ffff:8.8.8.8/tcp/1",
            "/ip6/::/tcp/1",
            "/dns4/localhost/tcp/1",
            "/dns6/seed.example/tcp/1",
            "/dnsaddr/seed.example/tcp/1",
            "/dns/localhost/tcp/1",
            "/ip4/127.0.0.1/udp/1",
            "/ip4/127.0.0.1/tcp/0",
            "/ip4/127.0.0.1",
            "/ip4/127.0.0.1/tcp/1/ip4/8.8.8.8/tcp/1",
            "/onion3/vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd:1234",
            "127.0.0.1:18189",
        ] {
            assert!(check_target(bad).is_err(), "{bad} must be refused");
        }
    }

    #[test]
    fn story_20_8_each_test_range_is_allowed() {
        for good in [
            "/ip4/127.0.0.1/tcp/1",
            "/ip4/127.255.255.254/tcp/1",
            "/ip4/10.0.0.5/tcp/1",
            "/ip4/172.16.0.1/tcp/1",
            "/ip4/172.31.255.255/tcp/1",
            "/ip4/192.168.1.7/tcp/1",
            "/ip4/169.254.10.10/tcp/1",
            "/ip6/::1/tcp/1",
            "/ip6/fc00::1/tcp/1",
            "/ip6/fd12:3456::1/tcp/1",
            "/ip6/fe80::1/tcp/1",
            "/ip6/::ffff:10.0.0.1/tcp/1",
        ] {
            assert!(check_target(good).is_ok(), "{good} must be allowed: {:?}", check_target(good));
        }
    }

    #[test]
    fn story_20_8_the_node_numbers_are_read_by_name_and_agree_with_what_the_node_prints() {
        let n = NodeNumbers::from_node_source().expect("every timer is found by name");
        let printed = agc_node::print_constants::constants_json(tari_common::configuration::Network::LocalNet);
        assert_eq!(u128::from(printed["AGC_PEER_SYNC_POLL_INTERVAL_MS"].as_u64().unwrap()), n.poll_interval.as_millis());
        assert_eq!(u128::from(printed["AGC_SYNC_GATE_ZERO_WORK_LIMIT_MS"].as_u64().unwrap()), n.zero_work_limit.as_millis());
        // a name that is gone, or a value that is no longer a plain integer, is an error and never a default
        assert!(source_secs("pub const OTHER: Duration = Duration::from_secs(1);", "TIP_TIMEOUT").is_err());
        assert!(source_secs("pub const TIP_TIMEOUT: Duration = Duration::from_secs(5 * 2);", "TIP_TIMEOUT").is_err());
        assert_eq!(source_secs("pub const TIP_TIMEOUT: Duration = Duration::from_secs(7);", "TIP_TIMEOUT"), Ok(Duration::from_secs(7)));
    }

    #[test]
    fn story_20_10_the_gate_chain_bound_is_the_nodes_stated_bound_plus_the_honest_sync() {
        let s = Duration::from_secs;
        let n = NodeNumbers { poll_interval: s(2), tip_timeout: s(3), request_deadline: s(7), zero_work_limit: s(11), per_block_budget: s(5), sync_slack: s(30) };
        let stated = agc_node::print_constants::sync_gate_dialled_grant_bound(1, s(46));
        assert_eq!(n.honest_bound_stated(stated, 4), stated + s(3) + s(50));
        let printed = agc_node::print_constants::constants_json(tari_common::configuration::Network::LocalNet);
        assert_eq!(
            u128::from(printed["AGC_SYNC_GATE_DIALLED_GRANT_BOUND_MS"].as_u64().unwrap()),
            agc_node::print_constants::sync_gate_dialled_grant_bound(
                u32::try_from(printed["AGC_SYNC_GATE_MAX_DIALLED_WAITERS"].as_u64().unwrap()).unwrap(),
                Duration::from_millis(printed["AGC_SYNC_GATE_MAX_TURN_MS"].as_u64().unwrap())
            )
            .as_millis(),
            "the printed bound is the node's own function of its own printed numbers"
        );
    }

    #[test]
    fn story_20_8_the_bounds_are_relations_of_the_node_numbers() {
        let s = Duration::from_secs;
        let n = NodeNumbers { poll_interval: s(2), tip_timeout: s(3), request_deadline: s(7), zero_work_limit: s(11), per_block_budget: s(5), sync_slack: s(30) };
        assert_eq!(n.sync_ceiling(4), s(50));
        assert_eq!(n.honest_bound(2, n.request_deadline, 4), s(14 + 3 + 50));
        assert_eq!(n.junk_hold_bound(1, s(4)), s(30 + 10 + 2 + 4));
    }

    #[test]
    fn story_20_8_the_flood_verdict_passes_fails_and_is_invalid() {
        assert_eq!(outcome(flood_verdict(IN_TIME, 3, 8, 11)), Outcome::Pass);
        assert_eq!(outcome(flood_verdict(honest(None, 101.0), 9, 8, 17)), Outcome::Fail);
        assert_eq!(outcome(flood_verdict(honest(Some(100.5), 100.5), 9, 8, 17)), Outcome::Fail);
        assert_eq!(outcome(flood_verdict(IN_TIME, 0, 8, 8)), Outcome::Invalid, "no flood, no verdict");
        assert_eq!(outcome(flood_verdict(IN_TIME, 1, 8, 8)), Outcome::Invalid, "no fresh identity ever came: not a flood from fresh identities");
        assert_eq!(outcome(flood_verdict(honest(None, 20.0), 2, 8, 9)), Outcome::Invalid, "stopped before the bound: not a red");
    }

    #[test]
    fn story_20_8_a_blind_watcher_is_invalid_and_never_a_red() {
        let red = || flood_verdict(honest(None, 101.0), 9, 8, 17);
        assert_eq!(outcome(watched_verdict(red(), false, 1.0, 15.0)), Outcome::Fail);
        assert_eq!(outcome(watched_verdict(red(), false, 16.0, 15.0)), Outcome::Invalid);
        assert_eq!(outcome(watched_verdict(flood_verdict(IN_TIME, 3, 8, 11), true, 16.0, 15.0)), Outcome::Pass);
    }

    #[test]
    fn story_20_8_the_chain_verdict_passes_fails_and_is_invalid() {
        assert_eq!(outcome(chain_verdict(IN_TIME, &[1, 1])), Outcome::Pass);
        assert_eq!(outcome(chain_verdict(honest(None, 106.0), &[3, 3])), Outcome::Fail);
        assert_eq!(outcome(chain_verdict(honest(None, 106.0), &[3, 0])), Outcome::Invalid);
        assert_eq!(outcome(chain_verdict(honest(None, 106.0), &[9])), Outcome::Invalid);
    }

    #[test]
    fn story_20_8_the_junk_verdict_passes_fails_and_is_invalid() {
        assert_eq!(outcome(junk_verdict(IN_TIME, 8, 41.0, 46.0)), Outcome::Pass);
        assert_eq!(outcome(junk_verdict(IN_TIME, 50, 200.0, 46.0)), Outcome::Fail, "a held gate is red even if the honest peer got through");
        assert_eq!(outcome(junk_verdict(honest(None, 101.0), 8, 41.0, 46.0)), Outcome::Fail);
        assert_eq!(outcome(junk_verdict(IN_TIME, 0, 0.0, 46.0)), Outcome::Invalid);
    }

    #[test]
    fn story_20_8_the_replay_verdict_passes_fails_and_is_invalid() {
        let ok = Standing { fresh_stranger_refused: true, silent_control_refused: true, replayers: 2, gained: 0, unmeasured: 0 };
        assert_eq!(outcome(replay_verdict(IN_TIME, Standing { unmeasured: 1, ..ok }, &[1, 4])), Outcome::Invalid, "a timeout is not a refusal");
        assert!(is_session_limit("RPC handshake was explicitly rejected: no more RPC server sessions available: session limit reached"));
        assert!(!is_session_limit("no answer within 10 s"));
        assert_eq!(outcome(replay_verdict(IN_TIME, ok, &[1, 4])), Outcome::Pass);
        assert_eq!(outcome(replay_verdict(IN_TIME, Standing { gained: 1, ..ok }, &[1, 4])), Outcome::Fail);
        assert_eq!(outcome(replay_verdict(honest(None, 101.0), ok, &[1, 4])), Outcome::Fail);
        let open = Standing { fresh_stranger_refused: false, gained: 2, ..ok };
        assert_eq!(outcome(replay_verdict(IN_TIME, open, &[1, 4])), Outcome::Invalid, "a pool that was not full shows no standing");
        assert_eq!(outcome(replay_verdict(IN_TIME, Standing { silent_control_refused: false, gained: 2, ..ok }, &[1, 4])), Outcome::Invalid);
        assert_eq!(outcome(replay_verdict(IN_TIME, ok, &[1, 0])), Outcome::Invalid);
    }

    #[test]
    fn story_20_8_the_serve_verdict_passes_fails_and_is_invalid() {
        assert_eq!(outcome(serve_verdict(IN_TIME, 3)), Outcome::Pass);
        assert_eq!(outcome(serve_verdict(honest(None, 101.0), 0)), Outcome::Fail);
        assert_eq!(outcome(serve_verdict(IN_TIME, 0)), Outcome::Invalid);
    }

    #[test]
    fn story_20_8_the_three_first_scripts_state_their_own_verdicts() {
        assert_eq!(outcome(baseline_verdict(20, 0, Some(90.0), 10_000.0)), Outcome::Pass);
        assert_eq!(outcome(baseline_verdict(20, 1, Some(90.0), 10_000.0)), Outcome::Fail);
        assert_eq!(outcome(baseline_verdict(20, 0, Some(10_001.0), 10_000.0)), Outcome::Fail);
        assert_eq!(outcome(baseline_verdict(20, 20, None, 10_000.0)), Outcome::Fail);
        assert_eq!(outcome(baseline_verdict(0, 0, None, 10_000.0)), Outcome::Invalid);
        assert_eq!(outcome(session_fill_verdict(100, 30, 70, None, 0, 30, 10_000.0)), Outcome::Pass, "the refused stranger is the price of the split");
        assert_eq!(outcome(session_fill_verdict(100, 30, 71, None, 0, 29, 10_000.0)), Outcome::Fail);
        assert_eq!(outcome(session_fill_verdict(100, 0, 91, None, 0, 9, 10_000.0)), Outcome::Fail);
        assert_eq!(outcome(session_fill_verdict(100, 30, 60, Some(12_000.0), 0, 40, 10_000.0)), Outcome::Fail);
        assert_eq!(outcome(session_fill_verdict(100, 30, 0, None, 0, 100, 10_000.0)), Outcome::Invalid);
        assert_eq!(outcome(session_fill_verdict(100, 30, 60, None, 2, 40, 10_000.0)), Outcome::Fail, "let in, then not served");
        assert_eq!(outcome(session_fill_verdict(100, 30, 1, None, 0, 0, 10_000.0)), Outcome::Invalid, "failed dials fill nothing");
        assert_eq!(outcome(session_fill_verdict(100, 100, 1, None, 0, 99, 10_000.0)), Outcome::Pass, "the node's clamp leaves one slot");
        assert_eq!(outcome(stream_pin_verdict(1, 0, Some(true))), Outcome::Invalid, "one stream pins nothing");
        assert_eq!(outcome(stream_pin_verdict(16, 0, Some(true))), Outcome::Pass);
        assert_eq!(outcome(stream_pin_verdict(16, 0, Some(false))), Outcome::Fail);
        assert_eq!(outcome(stream_pin_verdict(16, 2, Some(true))), Outcome::Fail);
        assert_eq!(outcome(stream_pin_verdict(16, 0, None)), Outcome::Invalid);
        assert_eq!(outcome(stream_pin_verdict(0, 0, Some(true))), Outcome::Invalid);
    }

    #[test]
    fn story_20_9_the_push_squat_verdict_passes_fails_and_is_invalid() {
        assert_eq!(outcome(push_squat_verdict(IN_TIME, 11, 2)), Outcome::Pass);
        assert_eq!(outcome(push_squat_verdict(honest(None, 101.0), 11, 2)), Outcome::Fail);
        assert_eq!(outcome(push_squat_verdict(IN_TIME, 0, 2)), Outcome::Invalid, "the squat never contended the general slots");
        assert_eq!(outcome(push_squat_verdict(IN_TIME, 11, 1)), Outcome::Invalid, "one identity cannot squat the general pool");
        // arming saw contention but the hold saw none: the squat had stopped biting while the honest peer was timed
        assert_eq!(outcome(push_squat_verdict(IN_TIME, 0, 2)), Outcome::Invalid, "no needs_sync during the hold");
    }

    /// Story 20.9: the addr-mode ranges of 20.7's network pass the same gate as loopback, and a public address or an IPv6 address outside
    /// every test range is refused through `check_ip` too (the honest probe's own address, DW-1478, goes through the identical gate).
    #[test]
    fn story_20_9_the_addr_mode_ranges_and_the_honest_listen_ip_are_both_checked() {
        for good in ["/ip4/10.240.0.10/tcp/1", "/ip4/10.244.0.59/tcp/1", "/ip6/fd20:7a00::a/tcp/1"] {
            assert!(check_target(good).is_ok(), "{good} (20.7's addr-mode range) must be allowed: {:?}", check_target(good));
        }
        for bad in ["/ip4/1.2.3.4/tcp/1", "/ip6/2001:db8::1/tcp/1"] {
            assert!(check_target(bad).is_err(), "{bad} must be refused");
        }
        assert!(check_ip("10.241.0.10".parse().unwrap()).is_ok());
        assert!(check_ip("8.8.8.8".parse().unwrap()).is_err());
        assert!(check_ip("2001:db8::1".parse().unwrap()).is_err());
    }

    // ---- Story 22.22: the spy ----------------------------------------------------------------------------------------------------------

    fn target(i: u8, addr: &str) -> String {
        format!("{}@{addr}", hex::encode([i; 32]))
    }

    #[test]
    fn story_22_22_one_public_address_refuses_the_whole_target_list() {
        let good = [target(1, "/ip4/127.0.0.1/tcp/28200"), target(2, "/ip4/10.240.0.2/tcp/28210")];
        assert_eq!(parse_spy_targets(&good).unwrap().len(), 2);
        for bad in ["/ip4/8.8.8.8/tcp/18189", "/dns4/seed.example/tcp/1", "/ip6/2001:db8::1/tcp/1", "/ip4/127.0.0.1/udp/1"] {
            let mut list = good.to_vec();
            list.push(target(3, bad));
            let why = parse_spy_targets(&list).expect_err(bad);
            assert!(why.starts_with("refused"), "{why}");
        }
        assert!(parse_spy_targets(&good[..1]).is_err(), "one node is no attribution");
        assert!(parse_spy_targets(&[good[0].clone(), good[0].clone()]).is_err(), "a node twice");
        assert!(parse_spy_targets(&[good[0].clone(), "/ip4/127.0.0.1/tcp/1".to_string()]).is_err(), "no key");
        assert!(parse_spy_targets(&[good[0].clone(), "ab@/ip4/127.0.0.1/tcp/1".to_string()]).is_err(), "a short key");
    }

    const LOG: &str = r#"{"what":"connected","t_ns":1,"nodes":3}
{"what":"item","t_ns":50,"node":1,"id":"AA"}
{"what":"item","t_ns":40,"node":2,"id":"aa"}
{"what":"item","t_ns":45,"node":0,"id":"aa"}
{"what":"item","t_ns":41,"node":2,"id":"aa"}
{"what":"block","t_ns":60,"node":0,"id":"b1"}

{"what":"item","t_ns":70,"node":0,"id":"bb"}
{"what":"item","t_ns":90,"node":1,"id":"bb"}
{"what":"poll","t_ns":80,"node":0,"in_block_asked":2,"in_block_returned":2,"in_block_matched":2,"unmined_asked":3,"unmined_returned":0}
{"what":"poll","t_ns":81,"node":1,"error":"retry later"}
{"what":"end","t_ns":99,"alive_at_end":3}
"#;

    #[test]
    fn story_22_22_the_log_parses_and_the_first_delivery_is_the_attribution() {
        let log = parse_spy_log(LOG).unwrap();
        assert_eq!((log.items.len(), log.blocks.len(), log.polls.len()), (6, 1, 2));
        assert_eq!(log.end.as_ref().unwrap()["alive_at_end"], json!(3));
        // the earliest time wins whatever order the lines are in, and an id is one id in either case
        let guess = first_seen(&log.items);
        assert_eq!((guess["aa"], guess["bb"], guess.len()), (2, 0, 2));
        for bad in ["not json", r#"{"t_ns":1}"#, r#"{"what":"item","t_ns":1,"id":"aa"}"#] {
            assert!(parse_spy_log(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn story_22_22_the_score_counts_every_truth_item_and_every_false_attribution() {
        let log = parse_spy_log(LOG).unwrap();
        // aa right (2), bb wrong (named 0, from 1), cc never heard
        let truth = vec![("aa".to_string(), 2), ("bb".to_string(), 1), ("cc".to_string(), 0)];
        let s = score(&log.items, &truth, 3).unwrap();
        assert_eq!((&s["items"], &s["heard"], &s["unheard"], &s["right"], &s["false_attributions"]), (
            &json!(3),
            &json!(2),
            &json!(1),
            &json!(1),
            &json!(1)
        ));
        assert!((s["share_right"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-12);
        assert!((s["baseline_chance"].as_f64().unwrap() - 1.0 / 3.0).abs() < 1e-12);
        // aa: 1 of its 3 senders; bb: 1 of its 2; cc: nothing
        assert!((s["baseline_all_relay_at_once"].as_f64().unwrap() - (1.0 / 3.0 + 0.5) / 3.0).abs() < 1e-12);
        assert_eq!(s["named_by_node"], json!([1, 0, 1]));
        assert!(score(&log.items, &[], 3).is_err(), "no denominator, no share");
        assert!(score(&log.items, &truth, 1).is_err());
        assert!(score(&log.items, &[("aa".to_string(), 3)], 3).is_err(), "an origin off the network");
        assert!(score(&log.items, &[("aa".to_string(), 0), ("AA".to_string(), 1)], 3).is_err(), "an id twice");
        assert!(score(&log.items, &truth, 2).is_err(), "a log naming a node off the network");
    }

    #[test]
    fn story_22_22_shuffled_origins_score_about_chance_and_the_oracle_scores_all() {
        // a spy that is ALWAYS right: 200 items over 10 nodes, each delivered first by its origin
        let mut seen = Vec::new();
        let mut truth = Vec::new();
        for i in 0..200u64 {
            let origin = (i % 10) as usize;
            let id = format!("{i:04x}");
            seen.push(Seen { t_ns: i * 100, node: origin, id: id.clone() });
            seen.push(Seen { t_ns: i * 100 + 1, node: (origin + 1) % 10, id: id.clone() });
            truth.push((id, origin));
        }
        let s = score(&seen, &truth, 10).unwrap();
        assert_eq!(s["share_right"], json!(1.0));
        assert_eq!(s["control_oracle"], json!(1.0));
        let shuffled = s["control_shuffled_origins"].as_f64().unwrap();
        assert!((shuffled - 0.1).abs() < 0.01, "about chance, got {shuffled}");
        // a spy that is never right still has an oracle at 100 %
        let wrong: Vec<(String, usize)> = truth.iter().map(|(id, o)| (id.clone(), (o + 5) % 10)).collect();
        let s = score(&seen, &wrong, 10).unwrap();
        assert_eq!((&s["share_right"], &s["control_oracle"]), (&json!(0.0), &json!(1.0)));
    }

    #[test]
    fn story_22_22_the_pool_poll_says_nothing_when_nothing_was_asked() {
        let log = parse_spy_log(LOG).unwrap();
        let p = pool_poll_summary(&log.polls);
        assert_eq!((&p["polls"], &p["polls_with_an_error"], &p["unmined_payment_ids_asked"]), (&json!(2), &json!(1), &json!(3)));
        assert_eq!(p["pool_contents_learnt"], json!(false));
        assert_eq!(pool_poll_summary(&[json!({"unmined_asked": 1, "unmined_returned": 1})])["pool_contents_learnt"], json!(true));
        assert_eq!(pool_poll_summary(&[])["pool_contents_learnt"], Value::Null);
    }

    #[test]
    fn story_22_22_the_report_leads_with_what_it_does_not_show_and_the_relay_policy() {
        let log = parse_spy_log(LOG).unwrap();
        let truth = r#"{"nodes":3,"payments":[{"id":"aa","origin":2}],"blocks":[{"id":"b1","origin":0}]}"#;
        let r = spy_report(&log, truth, json!({"policy": "flood"})).unwrap();
        assert_eq!(r["does_not_show"].as_array().unwrap().len(), SPY_DOES_NOT_SHOW.len());
        assert_eq!(r["relay_policy"]["policy"], json!("flood"));
        assert_eq!((&r["payments"]["items"], &r["blocks"]["items"]), (&json!(1), &json!(1)));
        assert!(spy_report(&log, r#"{"nodes":3,"payments":[],"blocks":[]}"#, json!({})).is_err());
        assert!(spy_report(&log, "{}", json!({})).is_err());
    }

    #[test]
    fn story_22_22_the_typed_copies_are_the_nodes_own_numbers() {
        let items = include_str!("../../../../base_layer/core/src/agc_service/item_relay.rs");
        let relay = include_str!("../../../../base_layer/core/src/agc_service/relay.rs");
        for (source, name, value) in [
            (items, "OUTCOME_ACCEPTED", OUTCOME_ACCEPTED),
            (items, "PUSH_ALREADY_KNOWN", PUSH_ALREADY_KNOWN),
            (items, "KIND_PAYMENT", KIND_PAYMENT),
            (items, "KIND_TWO_INPUT_PAYMENT", KIND_TWO_INPUT_PAYMENT),
        ] {
            let line = format!("pub const {name}: u32 = {value};");
            assert!(source.lines().any(|l| l.trim() == line), "the node's source has no line `{line}`");
        }
        let label = format!("pub const SHORT_ID_LABEL: &str = \"{SHORT_ID_LABEL}\";");
        assert!(relay.lines().any(|l| l.trim() == label), "the node's source has no line `{label}`");
        assert!(min_poll_ms() * FETCH_WINDOW_REQUESTS >= 2 * FETCH_WINDOW.as_millis() as u64);
    }

    // ---- Story 19.19: H4 and H5 ----

    #[test]
    fn story_19_19_the_budget_is_read_from_the_nodes_own_source_and_bounds_the_builds_of_a_window() {
        let b = SeedBudget::from_node_source().expect("the node's budget constants");
        let base = u64::from(b.stranger_burst) + u64::from(b.dialled_burst);
        assert_eq!(b.builds_allowed(Duration::ZERO), base + 2);
        assert_eq!(b.builds_allowed(b.refill * 2), base + 6, "two refills: two more for each bucket, plus the one that may land inside");
        assert!(SeedBudget::from_source("pub const SEED_BUCKET_BURST: u32 = 2;").is_err(), "a name that is gone is an error, never a default");
        let moved = POW_GATE_SOURCE.replace("pub const SEED_DIALLED_REFILL: Duration = SEED_REFILL;", "pub const SEED_DIALLED_REFILL: Duration = Duration::from_secs(10);");
        assert!(SeedBudget::from_source(&moved).is_err(), "a dialled refill that stops being the strangers' is refused");
    }

    #[test]
    fn story_19_19_the_build_costs_are_the_figures_of_the_record() {
        let record = include_str!("../../../../../testnet/results/story-19-4c/RESULTS.md");
        assert!(record.contains(&format!("{BUILD_S_JIT} s a build")), "Story 19.4's 0.349 s a build with the JIT is in the 19.4c record");
        assert!(record.contains(&format!("{BUILD_S_NO_JIT} s without")), "the 0.55 s without it is in the 19.4c record");
        assert!(BUILD_S_JIT < BUILD_S_NO_JIT);
        assert!(record.contains(&format!("{REWIND_BOUND}")) || record.contains("1,440"), "the rewind bound the record states");
    }

    fn fresh(keys: u64, window_s: f64, cpu_s: Option<f64>) -> FreshKeyRun {
        FreshKeyRun { keys_served: keys, window_s, cpu_s, builds_allowed: 6 }
    }

    #[test]
    fn story_19_19_h4_passes_only_when_the_cpu_stays_under_the_budget_of_a_big_enough_attack() {
        let bound = fresh(200, 60.0, Some(0.0)).cpu_bound_s();
        assert!((bound - (6.0 * BUILD_S_NO_JIT + CPU_SLACK_S)).abs() < 1e-9);
        assert_eq!(outcome(fresh_key_verdict(IN_TIME, &fresh(200, 60.0, Some(bound - 0.1)))), Outcome::Pass);
        // a node that built a cache for every key
        let spent = 200.0 * BUILD_S_JIT;
        assert_eq!(outcome_of(fresh_key_verdict(IN_TIME, &fresh(200, 60.0, Some(spent)))), Outcome::Fail);
        // too few keys: a node with no budget would not have gone over the bound either
        assert_eq!(outcome_of(fresh_key_verdict(IN_TIME, &fresh(10, 60.0, Some(0.5)))), Outcome::Invalid);
        assert_eq!(outcome_of(fresh_key_verdict(IN_TIME, &fresh(0, 60.0, Some(0.5)))), Outcome::Invalid);
        assert_eq!(outcome_of(fresh_key_verdict(IN_TIME, &fresh(200, 60.0, None))), Outcome::Invalid);
    }

    #[test]
    fn story_19_19_h4_fails_when_the_honest_peer_or_the_reorg_is_late_and_names_the_numbers() {
        let run = fresh(200, 60.0, Some(1.0));
        let late = Honest { delivered_s: Some(500.0), observed_s: 500.0, bound_s: 100.0 };
        assert_eq!(outcome_of(fresh_key_verdict(late, &run)), Outcome::Fail);
        let never = Honest { delivered_s: None, observed_s: 100.0, bound_s: 100.0 };
        assert_eq!(outcome_of(fresh_key_verdict(never, &run)), Outcome::Fail);
        let over = fresh_key_verdict(IN_TIME, &fresh(200, 60.0, Some(500.0)));
        assert!(over.reasons[0].contains("500.0 s of CPU") && over.reasons[0].contains("200 keys"), "{:?}", over.reasons);
        let json = run.as_json();
        assert!(json["cpu_bound_from"].as_str().unwrap().contains("builds_allowed"));
        assert!(json["keys_per_minute"].as_f64().unwrap() > 0.0);
    }

    fn oversized(hwm: Option<(u64, u64)>, peak: Option<(u64, u64)>, lines: Option<usize>) -> OversizedRun {
        OversizedRun { headers_served: 1, hwm_kib: hwm, peak_kib: peak, bound_kib: OVERSIZED_GROWTH_BOUND_KIB, refusal_lines: lines }
    }

    #[test]
    fn story_19_19_h5_passes_on_no_growth_and_a_named_refusal_and_fails_on_a_reservation_or_silence() {
        assert_eq!(outcome(oversized_verdict(IN_TIME, &oversized(Some((100_000, 100_400)), Some((900_000, 900_000)), Some(2)))), Outcome::Pass);
        // 32 MiB reserved: both peaks move by 32,768 KiB
        let reserved = oversized_verdict(IN_TIME, &oversized(Some((100_000, 100_300)), Some((900_000, 932_768)), Some(2)));
        assert_eq!(outcome_of(reserved.clone()), Outcome::Fail);
        assert!(reserved.reasons[0].contains("VmPeak") && reserved.reasons[0].contains("32768 KiB"), "{:?}", reserved.reasons);
        assert_eq!(outcome_of(oversized_verdict(IN_TIME, &oversized(Some((1, 40_000)), Some((1, 1)), Some(1)))), Outcome::Fail);
        // refused in silence
        assert_eq!(outcome_of(oversized_verdict(IN_TIME, &oversized(Some((1, 1)), Some((1, 1)), Some(0)))), Outcome::Fail);
        // not measured: never a pass, never a fail
        assert_eq!(outcome_of(oversized_verdict(IN_TIME, &oversized(None, Some((1, 1)), Some(1)))), Outcome::Invalid);
        assert_eq!(outcome_of(oversized_verdict(IN_TIME, &oversized(Some((1, 1)), Some((1, 1)), None))), Outcome::Invalid);
        let mut no_header = oversized(Some((1, 1)), Some((1, 1)), Some(1));
        no_header.headers_served = 0;
        assert_eq!(outcome_of(oversized_verdict(IN_TIME, &no_header)), Outcome::Invalid);
        let late = Honest { delivered_s: None, observed_s: 200.0, bound_s: 100.0 };
        assert_eq!(outcome_of(oversized_verdict(late, &oversized(Some((1, 1)), Some((1, 1)), Some(1)))), Outcome::Fail);
    }

    fn outcome_of(v: Verdict) -> Outcome {
        v.outcome
    }

    #[test]
    fn story_19_19_the_proc_readers_parse_a_stat_line_a_status_and_the_tools_own_process() {
        // a name with spaces and a `)` in it, as the kernel writes it; utime 1,234 and stime 56 ticks are fields 14 and 15
        let stat = "4242 (agc (node) x) S 1 4242 4242 0 -1 4194560 100 0 0 0 1234 56 0 0 20 0 30 0 99 123456789 5000 18446744073709551615";
        assert!((cpu_seconds(stat).unwrap() - 12.90).abs() < 1e-9);
        assert!(cpu_seconds("no name").is_err());
        let status = "Name:\tagc_node\nVmPeak:\t  912344 kB\nVmSize:\t  900000 kB\nVmHWM:\t  123456 kB\nVmRSS:\t  100000 kB\n";
        assert_eq!(status_kib(status, "VmPeak").unwrap(), 912_344);
        assert_eq!(status_kib(status, "VmHWM").unwrap(), 123_456, "VmHWM, not VmRSS");
        assert!(status_kib(status, "VmSwap").is_err());
        let me = proc_snapshot(std::process::id()).expect("this process can be read");
        assert!(me.hwm_kib > 0 && me.peak_kib >= me.hwm_kib && me.cpu_s >= 0.0, "{me:?}");
        assert!(proc_snapshot(u32::MAX).is_err());
    }

    #[test]
    fn story_19_19_log_lines_are_matched_without_case_and_a_cap() {
        let text = "ok\nWARN peer x: Expected Merge Mining tag was not found\nnothing\nthe EXTRA field\n";
        assert_eq!(lines_matching(text, &["merge mining tag", "extra field"], 10).len(), 2);
        assert_eq!(lines_matching(text, &["merge mining tag", "extra field"], 1).len(), 1);
        assert!(lines_matching(text, &["absent"], 10).is_empty());
    }
}
