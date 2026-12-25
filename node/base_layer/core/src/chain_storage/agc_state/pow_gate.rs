// Copyright 2026. The AggoraCoin Project
//
// Story 12.2 (D-213; `map-consensus.md` S.0 and §0 #2/#6, `map-mergemining.md` §5 O-1/O-8; D-55 §B.3): **proof of work is verified
// once per header, and a RandomX seed is admitted before its VM is built.** Two small, operational (never consensus) structures that
// `AgcChainState::authenticate_header_on` consults, the one place every door reaches:
//
// * [`VerifiedHeaders`]: a bounded LRU from a header's hash to the difficulty its proof of work ACHIEVED. One header costs one RandomX
//   hash however many doors it passes (the sync gate, the host gate, the engine's apply and its branch checks). What is stored is the
//   achieved difficulty, never a bare "passed": two branches judge one header against two targets, so every door re-compares with
//   its own target (an integer comparison). An entry is inserted only when the header cleared the target of the branch that measured
//   it, so filling the LRU costs a sender real work (I-10, D-26).
// * [`SeedAdmission`]: before the verifier builds a RandomX VM (a 256 MiB cache) for a seed the chain has never seen, the request passes
//   a per-peer token bucket and a node-wide in-flight bound, or is refused by name (`AgcStateError::SeedNotAdmitted`). Honest seeds are
//   legitimate (Monero rotates its seed every 2,048 blocks, about every three days), so this is a gate with a budget, never a
//   consensus rule on seeds, and a refusal is "retry later": never a ban, never a bad-block entry.
//
// ⛔ Every constant below is OPERATIONAL, tunable, and appears nowhere in consensus. This file is their one definition site.
use std::{
    collections::{HashMap, HashSet},
    sync::Mutex,
    time::{Duration, Instant},
};

use tari_common_types::types::FixedHash;

/// How many verified headers the engine remembers. A branch is at most `MAX_BRANCH_LEN` (1,440) headers, so one whole branch always fits.
pub const VERIFIED_HEADERS_CAPACITY: usize = 4_096;

/// The node-wide stranger bucket: this many VM builds for unseen seeds at once, across EVERY credit-less sender together...
pub const SEED_BUCKET_BURST: u32 = 2;
/// ...and one more per this long. An honest branch brings about one unseen seed per 2,048 headers.
pub const SEED_REFILL: Duration = Duration::from_secs(90);
/// The most build credits one peer holds (Story 12.16, D-216 section 2 item 3).
pub const SEED_CREDIT_CAP: u8 = 2;
/// How many credit-holding peers are remembered; past it the least recently used is forgotten. Only real, verified work enters it.
pub const SEED_CREDIT_LEDGER: usize = 1_024;
/// Story 12.26 (D-219 §1): the reserved slots for peers THIS node dialled (or the operator names, in `force_sync_peers` or `pinned_peers`). No inbound earn evicts one.
/// The set is bounded by our own dial count, never by the number of keys a stranger can mint, so it is not a budget keyed on a free key.
pub const SEED_CREDIT_OUTBOUND: usize = 16;
/// Story 19.5 (D-834, the report's F5): **the build allowance of the peers this node dialled**, beside their sixteen reserved credit slots: ONE
/// bucket they all share, this many builds at once... A fresh node's dialled peer holds no credit yet, and without this its first header drew on
/// the strangers' bucket, which anyone can keep empty with junk headers on unseen keys. Derivation: one build starts a node (the verified header
/// then earns the peer a credit); the second covers the other key live around a Monero key change. Only a peer in the reserved set can draw on it,
/// and only this node's own dial (or `force_sync_peers` or `pinned_peers`) puts a peer there, so no other inbound identity can.
/// Story 27.8 (DW-1485): dialled and named peers share it, and while the operator has named anyone its LAST build is the named peers': a dialled
/// peer nobody named draws only when two are there. The total is unchanged. With `force_sync_peers` set, only named peers are put in the set.
pub const SEED_DIALLED_BURST: u32 = 2;
/// ...and one more per this long: the strangers' own rate ([`SEED_REFILL`]), so the allowance at most doubles the builds a node can be made to do
/// without work (I-10: shared, not per peer, so the number of peers dialled does not move the bound).
pub const SEED_DIALLED_REFILL: Duration = SEED_REFILL;

/// Story 18.12 (DR-8): how many of the most recent blocks vote for the pinned RandomX key. LOCAL POLICY, never consensus. About 100 blocks
/// (an hour and 40 minutes at the 60 s target) is long enough that one miner who puts a fresh key in a handful of blocks cannot move the
/// pin off the honest key, and short enough that after a real seed rotation (Monero's, every 2,048 Monero blocks) the pin follows the
/// chain within the hour.
pub const PIN_WINDOW: usize = 100;

/// Story 18.12 (DR-8): the key most of `window` used; on a tie the one used most recently. `None` for an empty window.
pub fn majority_seed(window: &std::collections::VecDeque<Vec<u8>>) -> Option<Vec<u8>> {
    let mut counts: HashMap<&[u8], (usize, usize)> = HashMap::new();
    for (i, s) in window.iter().enumerate() {
        let e = counts.entry(s.as_slice()).or_insert((0, i));
        e.0 += 1;
        e.1 = i;
    }
    counts.into_iter().max_by_key(|(_, (n, last))| (*n, *last)).map(|(k, _)| k.to_vec())
}

/// A bounded LRU: header hash to the difficulty its proof of work achieved.
#[derive(Debug)]
pub struct VerifiedHeaders {
    capacity: usize,
    entries: HashMap<FixedHash, (u64, u64)>,
    tick: u64,
}

impl VerifiedHeaders {
    pub fn new(capacity: usize) -> Self {
        Self { capacity: capacity.max(1), entries: HashMap::new(), tick: 0 }
    }

    /// The achieved difficulty recorded for `hash`, refreshing its place.
    pub fn get(&mut self, hash: &FixedHash) -> Option<u64> {
        self.tick += 1;
        let tick = self.tick;
        self.entries.get_mut(hash).map(|e| {
            e.1 = tick;
            e.0
        })
    }

    /// Record `achieved` for `hash`, evicting the least recently used entry at the bound.
    pub fn insert(&mut self, hash: FixedHash, achieved: u64) {
        self.tick += 1;
        if !self.entries.contains_key(&hash) && self.entries.len() >= self.capacity {
            if let Some(oldest) = self.entries.iter().min_by_key(|(_, (_, t))| *t).map(|(k, _)| *k) {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(hash, (achieved, self.tick));
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Why a never-seen seed was not admitted. It is "retry later".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SeedRefusal {
    /// The sender holds no build credit and the node-wide stranger bucket is empty.
    NodeBudget,
}

/// Story 19.4 (tests only): one spend, refusal, earn or burn of the budget. A record to read after a run; nothing in the budget reads it.
/// Not recorded: the uncharged calls of this node's own work (no origin, a remembered refusal included), evictions from the credit list and
/// demotions.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SeedEvent {
    /// A build was paid with the sender's credit.
    SpentCredit,
    /// A build was paid with a token of the node-wide stranger bucket.
    SpentStranger,
    /// Story 19.5: a build was paid from the dialled peers' allowance.
    SpentDialled,
    Refused,
    /// A verified header earned its sender a credit; `balance` is what the sender holds after it (the cap included).
    Earned { balance: u8 },
    Burned,
}

#[derive(Debug)]
struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Story 19.5: the dialled peers' shared allowance, whole tokens only. `since` is the instant the refill is counted from.
#[derive(Debug)]
struct DialledAllowance {
    tokens: u32,
    since: Instant,
}

impl DialledAllowance {
    /// Refill by the whole periods elapsed, then take one token if there are more than `keep`.
    fn take(&mut self, now: Instant, keep: u32) -> bool {
        let periods = now.saturating_duration_since(self.since).as_secs() / SEED_DIALLED_REFILL.as_secs();
        let periods = u32::try_from(periods).unwrap_or(u32::MAX);
        self.tokens = self.tokens.saturating_add(periods).min(SEED_DIALLED_BURST);
        if self.tokens == SEED_DIALLED_BURST {
            // Full: nothing accrues beyond the burst, so the next period is counted from now.
            self.since = now;
        } else {
            // Below the burst `periods` is below it too, so the product is small; the part period is kept.
            self.since += SEED_DIALLED_REFILL * periods;
        }
        if self.tokens <= keep {
            return false;
        }
        self.tokens -= 1;
        true
    }
}

#[derive(Debug, Default)]
struct Inner {
    /// Build credits per peer id: `(credits, last-used tick)`. Only entries with at least one credit are kept; at most
    /// [`SEED_CREDIT_LEDGER`] of them.
    credits: HashMap<Vec<u8>, (u8, u64)>,
    /// Story 12.26: the reserved set. Peers this node dialled, `(credits, last-used tick)`; a slot may hold zero credits. At most
    /// [`SEED_CREDIT_OUTBOUND`]; only [`SeedAdmission::mark_outbound`] (our own dial) adds one; at the bound a zero-credit slot goes first, else the least recently
    /// USED (earn or admit, never the dial), and its credits are demoted to the inbound LRU (Story 12.29). A burned holder loses its slot. Nothing inbound can evict an entry here.
    outbound: HashMap<Vec<u8>, (u8, u64)>,
    tick: u64,
    /// The one node-wide bucket every credit-less sender shares. Created full on first use.
    strangers: Option<Bucket>,
    /// Story 19.5: the allowance of the peers in `outbound`. Created full on first use.
    dialled: Option<DialledAllowance>,
    /// Story 27.8: the peers the operator named (`force_sync_peers`, `pinned_peers`), set once at start from the node's own settings.
    named: HashSet<Vec<u8>>,
    /// The seed (and why) refused earlier in the current command: asking again within it is answered without charging twice. The host
    /// gate and the engine both judge one pushed block, and one push must cost one token.
    denied: Option<(Vec<u8>, SeedRefusal)>,
    /// Story 19.4: see [`SeedEvent`].
    #[cfg(test)]
    events: Vec<SeedEvent>,
}

/// The new-seed budget (Story 12.16). See the module comment.
///
/// A peer **earns** one build credit (cap [`SEED_CREDIT_CAP`]) for a header it delivered whose proof of work verified for the first time and
/// which is above our previous tip, or whose build was just charged on a branch this node could switch to (Story 19.4c, D-905: the credit
/// is given back); a build **spends** a credit; a build that ends in bad proof of work **burns** the peer's credits.
/// Senders with no credit share ONE node-wide bucket ([`SEED_BUCKET_BURST`], one per [`SEED_REFILL`]). The honest rotation from a peer
/// that has delivered work is therefore never delayed by strangers draining the bucket. A peer this node DIALLED that holds no credit
/// draws first on the dialled peers' own allowance ([`SEED_DIALLED_BURST`], one per [`SEED_DIALLED_REFILL`]), and only then on the
/// strangers' bucket (Story 19.5): a fresh node's first header does not depend on a bucket strangers can empty. Nothing here is consensus.
#[derive(Debug, Default)]
pub struct SeedAdmission {
    inner: Mutex<Inner>,
}

impl SeedAdmission {
    pub fn new() -> Self {
        Self::default()
    }

    /// Story 19.4 (tests only, read-only): the [`SeedEvent`]s so far, in order.
    #[cfg(test)]
    pub(crate) fn events(&self) -> Vec<SeedEvent> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).events.clone()
    }

    /// A new command begins (the host calls it with the command's sender): forget the refusal memo.
    pub fn begin_command(&self) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).denied = None;
    }

    /// The credits `origin` holds right now (tests, status).
    pub fn credits(&self, origin: &[u8]) -> u8 {
        let g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.outbound.get(origin).or_else(|| g.credits.get(origin)).map_or(0, |c| c.0)
    }

    /// Does `peer` hold a reserved slot right now (tests)?
    #[cfg(test)]
    fn is_outbound(&self, peer: &[u8]) -> bool {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).outbound.contains_key(peer)
    }

    /// How many peers hold a reserved outbound slot (tests): never above [`SEED_CREDIT_OUTBOUND`].
    pub fn outbound_len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).outbound.len()
    }

    /// **Story 27.8 (DW-1485):** the peers the operator named. While there is one, the last build of the dialled allowance is theirs. Naming a
    /// peer puts it in no reserved set: [`Self::mark_outbound`] still does that.
    pub fn set_named(&self, peers: Vec<Vec<u8>>) {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).named = peers.into_iter().collect();
    }

    /// Story 12.26: this node DIALLED `peer` (or `force_sync_peers` or `pinned_peers` names it). It takes a reserved slot that no inbound earn can evict
    /// (at [`SEED_CREDIT_OUTBOUND`] a zero-credit slot, else the least recently used, is demoted to the inbound LRU: Story 12.29). A credit it already holds in the inbound ledger moves with it.
    /// Only the caller's own dial or settings decide this: a peer cannot ask for it. Marking a marked peer changes nothing.
    pub fn mark_outbound(&self, peer: &[u8]) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let inner = &mut *guard;
        if inner.outbound.contains_key(peer) {
            return;
        }
        inner.tick += 1;
        let tick = inner.tick;
        // Taken BEFORE the demotion below, so a full inbound ledger cannot evict the very credit this peer carries into its slot.
        let carried = inner.credits.remove(peer).map_or(0, |c| c.0);
        if inner.outbound.len() >= SEED_CREDIT_OUTBOUND {
            // Story 12.29 (D-220): a dial DEMOTES, never destroys. A zero-credit slot goes first; when every slot holds credits, the least
            // recently USED goes (use is `earn` or `admit`, never the dial). Its credits move back into the inbound LRU.
            let victim = inner
                .outbound
                .iter()
                .min_by_key(|(_, c)| (c.0 > 0, c.1))
                .map(|(k, _)| k.clone());
            if let Some(victim) = victim {
                if let Some((credits, used)) = inner.outbound.remove(&victim) {
                    if credits > 0 {
                        if inner.credits.len() >= SEED_CREDIT_LEDGER {
                            if let Some(stale) = inner.credits.iter().min_by_key(|(_, c)| c.1).map(|(k, _)| k.clone()) {
                                inner.credits.remove(&stale);
                            }
                        }
                        inner.credits.insert(victim, (credits, used));
                    }
                }
            }
        }
        inner.outbound.insert(peer.to_vec(), (carried, tick));
    }

    /// How many peers hold a credit (tests): never above [`SEED_CREDIT_LEDGER`].
    pub fn credit_ledger_len(&self) -> usize {
        self.inner.lock().unwrap_or_else(|e| e.into_inner()).credits.len()
    }

    /// `origin` delivered a header whose proof of work verified for the first time, and either it is above our previous tip or its build was
    /// charged on a branch this node could switch to (Story 19.4c): one build credit, to the cap.
    /// The caller must have checked these facts (the credit is only as honest as they are).
    pub fn earn(&self, origin: &[u8]) {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let inner = &mut *guard;
        inner.tick += 1;
        let tick = inner.tick;
        if let Some(entry) = inner.outbound.get_mut(origin) {
            entry.0 = entry.0.saturating_add(1).min(SEED_CREDIT_CAP);
            entry.1 = tick;
            #[cfg(test)]
            {
                let balance = entry.0;
                inner.events.push(SeedEvent::Earned { balance });
            }
            return;
        }
        if !inner.credits.contains_key(origin) && inner.credits.len() >= SEED_CREDIT_LEDGER {
            if let Some(stale) = inner.credits.iter().min_by_key(|(_, c)| c.1).map(|(k, _)| k.clone()) {
                inner.credits.remove(&stale);
            }
        }
        let entry = inner.credits.entry(origin.to_vec()).or_insert((0, tick));
        entry.0 = entry.0.saturating_add(1).min(SEED_CREDIT_CAP);
        entry.1 = tick;
        #[cfg(test)]
        {
            let balance = entry.0;
            inner.events.push(SeedEvent::Earned { balance });
        }
    }

    /// A build admitted for `origin` ended in bad proof of work: its credits are burned and a reserved slot is lost (the caller bans the id).
    pub fn burn(&self, origin: &[u8]) {
        let mut g = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        g.credits.remove(origin);
        g.outbound.remove(origin);
        #[cfg(test)]
        g.events.push(SeedEvent::Burned);
    }

    /// Ask to build a VM for the unseen `seed` on behalf of `origin` at `now`. `origin` is the sending peer's id, or `None` for this
    /// node's own work (its miner's submissions, its own tests), which is not charged. A credit is spent first; without one, a peer in
    /// the reserved (dialled) set spends from the dialled allowance; failing that, the node-wide stranger bucket is spent.
    ///
    /// ⛔ Callers spend this only AFTER the cheap header and merge-mining checks have passed: a malformed header costs no token.
    pub fn admit(&self, origin: Option<&[u8]>, seed: &[u8], now: Instant) -> Result<(), SeedRefusal> {
        let mut guard = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let inner = &mut *guard;
        let Some(id) = origin else {
            return match &inner.denied {
                Some((s, why)) if s == seed => Err(*why),
                _ => Ok(()),
            };
        };
        inner.tick += 1;
        let tick = inner.tick;
        // A reserved (dialled) holder spends first; its slot stays when the credits run out.
        if let Some(c) = inner.outbound.get_mut(id) {
            if c.0 > 0 {
                c.0 -= 1;
                c.1 = tick;
                #[cfg(test)]
                inner.events.push(SeedEvent::SpentCredit);
                return Ok(());
            }
        }
        // A credit holder is served from its credit even after a credit-less stranger was refused for the same seed in this command.
        if let Some(c) = inner.credits.get_mut(id) {
            c.0 = c.0.saturating_sub(1);
            c.1 = tick;
            if c.0 == 0 {
                inner.credits.remove(id);
            }
            #[cfg(test)]
            inner.events.push(SeedEvent::SpentCredit);
            return Ok(());
        }
        // Story 19.5: a dialled peer with no credit has its own allowance, ahead of the memo and the strangers' bucket, so no stranger
        // can have used it up. Membership of `outbound` is the whole test: nothing a peer sends puts it there.
        if let Some(c) = inner.outbound.get_mut(id) {
            // Story 27.8: a dialled peer nobody named leaves the last build to the named ones, when the operator has named any.
            let keep = u32::from(!inner.named.is_empty() && !inner.named.contains(id));
            if inner.dialled.get_or_insert(DialledAllowance { tokens: SEED_DIALLED_BURST, since: now }).take(now, keep) {
                // A peer drawing on the allowance is in use: it is not the slot to evict next.
                c.1 = tick;
                #[cfg(test)]
                inner.events.push(SeedEvent::SpentDialled);
                return Ok(());
            }
        }
        if let Some((s, why)) = &inner.denied {
            if s == seed {
                #[cfg(test)]
                inner.events.push(SeedEvent::Refused);
                return Err(*why);
            }
        }
        let bucket = inner.strangers.get_or_insert(Bucket { tokens: f64::from(SEED_BUCKET_BURST), last: now });
        let earned = now.saturating_duration_since(bucket.last).as_secs_f64() / SEED_REFILL.as_secs_f64();
        bucket.tokens = (bucket.tokens + earned).min(f64::from(SEED_BUCKET_BURST));
        bucket.last = now;
        if bucket.tokens < 1.0 {
            inner.denied = Some((seed.to_vec(), SeedRefusal::NodeBudget));
            #[cfg(test)]
            inner.events.push(SeedEvent::Refused);
            return Err(SeedRefusal::NodeBudget);
        }
        bucket.tokens -= 1.0;
        #[cfg(test)]
        inner.events.push(SeedEvent::SpentStranger);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(n: u8) -> FixedHash {
        FixedHash::from([n; 32])
    }

    #[test]
    fn pow_is_verified_once_the_cache_is_a_bounded_lru_that_keeps_the_recently_used() {
        let mut c = VerifiedHeaders::new(2);
        c.insert(h(1), 10);
        c.insert(h(2), 20);
        assert_eq!(c.get(&h(1)), Some(10), "refreshes 1");
        c.insert(h(3), 30);
        assert_eq!(c.len(), 2, "bounded");
        assert_eq!(c.get(&h(2)), None, "2 was the least recently used");
        assert_eq!(c.get(&h(1)), Some(10));
        assert_eq!(c.get(&h(3)), Some(30));
    }

    /// Story 18.12 (R3, R4): the pin is the majority key; a tie goes to the most recent; a young window votes with the blocks there are.
    #[test]
    fn the_majority_seed_is_the_most_used_and_a_tie_goes_to_the_latest() {
        use std::collections::VecDeque;
        let w = |v: &[u8]| -> VecDeque<Vec<u8>> { v.iter().map(|b| vec![*b]).collect() };
        assert_eq!(majority_seed(&w(&[])), None);
        assert_eq!(majority_seed(&w(&[7])), Some(vec![7]));
        assert_eq!(majority_seed(&w(&[1, 1, 1, 2])), Some(vec![1]), "introduced last does not take the pin");
        assert_eq!(majority_seed(&w(&[1, 2, 3, 4, 5, 6])), Some(vec![6]), "a fresh key in every block: all tied, the latest");
        assert_eq!(majority_seed(&w(&[1, 1, 2, 2])), Some(vec![2]));
        assert_eq!(majority_seed(&w(&[1, 2, 1, 2, 3, 2, 1])), Some(vec![1]));
    }

    fn t(secs: u64) -> Duration {
        Duration::from_secs(secs)
    }

    #[test]
    fn seed_admission_strangers_share_one_node_wide_bucket_of_burst_two_then_one_per_refill() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        a.admit(Some(b"peer-1"), b"s1", t0).expect("first");
        a.begin_command();
        a.admit(Some(b"peer-2"), b"s2", t0).expect("second (burst 2, another id)");
        a.begin_command();
        assert_eq!(a.admit(Some(b"peer-3"), b"s3", t0).unwrap_err(), SeedRefusal::NodeBudget);
        a.begin_command();
        assert!(a.admit(Some(b"peer-1"), b"s3", t0 + SEED_REFILL / 2).is_err(), "no token before the refill period");
        a.begin_command();
        a.admit(Some(b"peer-4"), b"s3", t0 + SEED_REFILL + t(1)).expect("one token refilled");
        a.begin_command();
        assert!(a.admit(Some(b"peer-5"), b"s4", t0 + SEED_REFILL + t(1)).is_err(), "only one");
    }

    #[test]
    fn seed_admission_a_refusal_is_remembered_within_a_command_so_one_push_costs_one_token() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        let p = b"peer".as_slice();
        a.admit(Some(p), b"x1", t0).unwrap();
        a.begin_command();
        a.admit(Some(p), b"x2", t0).unwrap();
        a.begin_command();
        // refused twice in one command (the host gate, then the engine): the second is the memo, and a later refill is not spent twice
        assert!(a.admit(Some(p), b"x3", t0).is_err());
        assert!(a.admit(Some(p), b"x3", t0 + SEED_REFILL * 2).is_err(), "the memo answers within the command");
        a.begin_command();
        a.admit(Some(p), b"x3", t0 + SEED_REFILL * 2).expect("a new command is judged afresh");
    }

    #[test]
    fn seed_admission_a_credit_is_earned_capped_spent_first_and_burned() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        let p = b"honest".as_slice();
        for _ in 0..5 {
            a.earn(p);
        }
        assert_eq!(a.credits(p), SEED_CREDIT_CAP, "capped");
        a.admit(Some(p), b"c1", t0).unwrap();
        a.begin_command();
        assert_eq!(a.credits(p), SEED_CREDIT_CAP - 1, "a build costs a credit");
        // a credit is spent before the stranger bucket is touched: the bucket still has both of its tokens
        a.admit(Some(b"s-1"), b"c2", t0).unwrap();
        a.begin_command();
        a.admit(Some(b"s-2"), b"c3", t0).unwrap();
        a.begin_command();
        a.burn(p);
        assert_eq!(a.credits(p), 0, "a failed build burns the credit");
        assert!(a.admit(Some(p), b"c4", t0).is_err(), "and the peer is a stranger against an empty bucket");
    }

    #[test]
    fn seed_admission_a_credit_holder_is_served_after_a_stranger_was_refused_for_the_same_seed_in_one_command() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        for i in 0..SEED_BUCKET_BURST as u8 {
            a.begin_command();
            a.admit(Some(&[b's', i]), &[i], t0).unwrap();
        }
        a.begin_command();
        a.earn(b"honest");
        assert!(a.admit(Some(b"stranger"), b"S", t0).is_err(), "the drained bucket refuses a stranger and memoises the seed");
        // no begin_command between the two: the memo is live
        a.admit(Some(b"honest"), b"S", t0).expect("the credit holder is served from its credit, ahead of the memo");
        assert_eq!(a.credits(b"honest"), 0, "and the build cost its credit");
    }

    #[test]
    fn seed_admission_the_node_s_own_work_is_not_charged_to_a_peer() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        for i in 0..20u8 {
            a.begin_command();
            a.admit(None, &[i], t0).expect("local");
        }
        a.admit(Some(b"p"), b"x", t0).expect("the stranger bucket was not touched");
    }

    #[test]
    fn seed_admission_the_credit_ledger_is_bounded() {
        let a = SeedAdmission::new();
        for i in 0..(SEED_CREDIT_LEDGER + 10) {
            a.earn(&(i as u32).to_be_bytes());
        }
        assert_eq!(a.credit_ledger_len(), SEED_CREDIT_LEDGER);
        assert_eq!(a.credits(&0u32.to_be_bytes()), 0, "the least recently used was forgotten");
        assert_eq!(a.credits(&((SEED_CREDIT_LEDGER + 9) as u32).to_be_bytes()), 1);
    }

    #[test]
    fn k_fresh_ids_force_at_most_the_node_wide_burst_of_vm_builds() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        let k = 500u32;
        let at = |now: Instant| {
            (0..k)
                .filter(|id| {
                    a.begin_command();
                    a.admit(Some(&id.to_be_bytes()), &[(id & 0xff) as u8, (id >> 8) as u8], now).is_ok()
                })
                .count()
        };
        assert_eq!(at(t0), SEED_BUCKET_BURST as usize, "K ids at one instant: the burst, not 2K");
        assert_eq!(at(t0 + SEED_REFILL + t(1)), 1, "then one per refill period, however many ids ask");
        assert_eq!(at(t0 + SEED_REFILL + t(2)), 0);
    }

    #[test]
    fn an_honest_seed_rotation_from_a_credited_peer_is_admitted_while_200_inbound_ids_drain_the_bucket() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        let honest = b"honest-peer".as_slice();
        a.earn(honest);
        let admitted = (0..200u32)
            .filter(|id| {
                a.begin_command();
                a.admit(Some(&id.to_be_bytes()), &id.to_le_bytes(), t0).is_ok()
            })
            .count();
        assert_eq!(admitted, SEED_BUCKET_BURST as usize, "the strangers emptied the bucket");
        a.begin_command();
        a.admit(Some(honest), b"the-new-monero-seed", t0).expect("the credited peer's rotation is admitted");
    }

    // Vikram's R1 (V12.2-1, DW-574; an internal security record (not published)), in the tree. With no credit earned this is the
    // stranger bucket; the assert is the node-wide burst, not the per-identity budget times the number of identities.
    #[test]
    fn vikram_12_2_unseen_seed_builds_are_bounded_node_wide_not_per_identity() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        let mut admitted = 0usize;
        // 100 fresh node ids (one keygen each), each with a never-seen seed, one command each, as the single host thread serves them.
        for id in 0..100u32 {
            for s in 0..2u8 {
                a.begin_command();
                if a.admit(Some(&id.to_be_bytes()), &[s, (id & 0xff) as u8, (id >> 8) as u8], t0).is_ok() {
                    admitted += 1;
                }
            }
        }
        assert!(
            admitted <= SEED_BUCKET_BURST as usize,
            "{admitted} unseen-seed builds admitted in one instant across 100 identities; the node-wide bucket allows {SEED_BUCKET_BURST}"
        );
    }
    // ---- Story 12.26 (D-219 §1): the reserved outbound set, and the three gap tests Vikram's V12.16-2 asked for ----

    // Vikram's V12.16-1 flush (an internal security record (not published)), inverted: the peer this node DIALLED keeps its credits.
    #[test]
    fn a_flush_of_1024_inbound_earns_leaves_an_outbound_credit_standing() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        let honest = b"honest-peer".as_slice();
        a.mark_outbound(honest);
        a.earn(honest);
        a.earn(honest);
        for i in 0..SEED_CREDIT_LEDGER as u32 {
            a.earn(&[b"relay-".as_slice(), &i.to_be_bytes()].concat());
        }
        for i in 0..SEED_BUCKET_BURST as u32 {
            a.begin_command();
            let _ = a.admit(Some(&[b"junk-".as_slice(), &i.to_be_bytes()].concat()), &i.to_le_bytes(), t0);
        }
        assert_eq!(a.credits(honest), SEED_CREDIT_CAP, "the flush did not touch it");
        assert_eq!(a.credit_ledger_len(), SEED_CREDIT_LEDGER, "and the inbound LRU is as before");
        a.begin_command();
        a.admit(Some(honest), b"the-new-monero-seed", t0).expect("the honest rotation from a dialled peer is never delayed by the flush");
    }

    #[test]
    fn the_reserved_outbound_set_never_exceeds_16() {
        let a = SeedAdmission::new();
        assert_eq!(a.outbound_len(), 0, "no dialled peer: nothing reserved");
        for i in 0..SEED_CREDIT_OUTBOUND as u8 {
            a.mark_outbound(&[i]);
            a.earn(&[i]);
        }
        assert_eq!(a.outbound_len(), SEED_CREDIT_OUTBOUND, "exactly 16 fit");
        a.mark_outbound(&[0]);
        assert_eq!(a.outbound_len(), SEED_CREDIT_OUTBOUND, "marking a marked peer changes nothing");
        a.mark_outbound(&[200]);
        assert_eq!(a.outbound_len(), SEED_CREDIT_OUTBOUND, "the 17th dial demotes the least recently used out");
        assert!(!a.is_outbound(&[0]), "the least recently used lost its slot");
        assert_eq!(a.credits(&[0]), 1, "but its credit was demoted to the inbound LRU, not destroyed");
        assert_eq!(a.credits(&[1]), 1);
        for i in 0..(SEED_CREDIT_LEDGER as u32 * 2) {
            a.earn(&i.to_be_bytes());
            assert!(a.outbound_len() <= SEED_CREDIT_OUTBOUND, "inbound earns never grow the reserved set");
        }
        assert_eq!(a.credits(&[1]), 1, "and never evict from it");
    }

    #[test]
    fn a_burned_outbound_holder_loses_its_slot() {
        let a = SeedAdmission::new();
        a.mark_outbound(b"d");
        a.earn(b"d");
        assert_eq!(a.outbound_len(), 1);
        a.burn(b"d");
        assert_eq!(a.outbound_len(), 0, "the slot is freed");
        assert_eq!(a.credits(b"d"), 0);
        a.earn(b"d");
        assert_eq!(a.outbound_len(), 0, "an earn does not bring the slot back: only our own dial does");
        assert_eq!(a.credit_ledger_len(), 1, "it is an ordinary inbound entry now");
    }

    #[test]
    fn a_dialled_peer_with_its_credits_spent_is_a_stranger_and_an_inbound_credit_moves_with_a_dial() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        a.earn(b"p");
        a.mark_outbound(b"p");
        assert_eq!(a.credit_ledger_len(), 0, "the inbound entry moved to the reserved slot");
        assert_eq!(a.credits(b"p"), 1, "with its credit");
        a.admit(Some(b"p"), b"s0", t0).expect("its one credit");
        for i in 0..SEED_BUCKET_BURST as u8 {
            a.begin_command();
            a.admit(Some(&[b'x', i]), &[b'k', i], t0).expect("the burst");
        }
        // Story 19.5: what is left to a dialled peer is the dialled allowance; once that is spent too it is a stranger.
        for i in 0..SEED_DIALLED_BURST as u8 {
            a.begin_command();
            a.admit(Some(b"p"), &[b'd', i], t0).expect("the dialled allowance");
        }
        a.begin_command();
        assert!(a.admit(Some(b"p"), b"s1", t0).is_err(), "a spent reserved credit buys nothing more");
        assert_eq!(a.outbound_len(), 1, "though the slot stays");
    }

    /// Story 27.8 (DW-1485): while the operator has named anyone, a dialled peer nobody named draws only when two builds are there, so
    /// dialled identities cannot use up the named peers' last one. The total stays two, then one per refill.
    #[test]
    fn story_27_8_the_last_build_of_the_dialled_allowance_is_kept_for_named_peers() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        a.set_named(vec![b"named".to_vec()]);
        a.mark_outbound(b"dialled");
        a.mark_outbound(b"named");
        let drain_strangers = |now: Instant| {
            for i in 0..SEED_BUCKET_BURST as u8 {
                a.begin_command();
                let _ = a.admit(Some(&[b's', i]), &[b'k', i], now);
            }
        };
        let ask = |who: &[u8], seed: &[u8], now: Instant| {
            a.begin_command();
            a.admit(Some(who), seed, now).is_ok()
        };
        drain_strangers(t0);
        assert!(ask(b"dialled", b"d1", t0), "two are there");
        assert!(!ask(b"dialled", b"d2", t0), "the last one is not its own");
        assert!(ask(b"named", b"n1", t0), "it is the named peer's");
        assert!(!ask(b"named", b"n2", t0), "two in all, as before");
        // one period gives one build back: still the named peer's alone
        let later = t0 + SEED_DIALLED_REFILL + t(1);
        drain_strangers(later);
        assert!(!ask(b"dialled", b"d3", later), "one is there");
        assert!(ask(b"named", b"n3", later));
    }

    // ---- Story 12.29 (D-220): a dial demotes, never destroys. Vikram's four (an internal security record (not published)) + two ----

    fn id(tag: &[u8], i: u32) -> Vec<u8> {
        [tag, &i.to_be_bytes()].concat()
    }

    // V12.26-1 (red on 4b8f901).
    #[test]
    fn vikram_12_26_sixteen_fresh_dials_do_not_wipe_a_dialled_holders_credit() {
        let a = SeedAdmission::new();
        a.mark_outbound(b"honest");
        a.earn(b"honest");
        a.earn(b"honest");
        for i in 0..SEED_CREDIT_OUTBOUND as u32 {
            a.mark_outbound(&id(b"discovery-", i));
        }
        a.mark_outbound(b"honest");
        assert_eq!(a.credits(b"honest"), SEED_CREDIT_CAP, "16 dials of credit-less ids wiped the honest dialled peer's credits");
    }

    // The baseline (green on 4b8f901).
    #[test]
    fn vikram_12_26_the_same_holder_left_inbound_survives_1023_fresh_earns() {
        let a = SeedAdmission::new();
        a.earn(b"honest");
        a.earn(b"honest");
        for i in 0..(SEED_CREDIT_LEDGER as u32 - 1) {
            a.earn(&id(b"relay-", i));
        }
        assert_eq!(a.credits(b"honest"), SEED_CREDIT_CAP);
    }

    // V12.26-1 at 17, rule 10 (red on 4b8f901).
    #[test]
    fn vikram_12_26_seventeen_dialled_peers_polled_every_tick_keep_their_credits() {
        let a = SeedAdmission::new();
        let n = SEED_CREDIT_OUTBOUND as u8 + 1;
        for i in 0..n {
            a.mark_outbound(&[i]);
        }
        for i in 0..n {
            a.earn(&[i]);
        }
        for _round in 0..2 {
            for i in 0..n {
                a.mark_outbound(&[i]);
            }
        }
        let held = (0..n).filter(|i| a.credits(&[*i]) > 0).count();
        assert!(held >= SEED_CREDIT_OUTBOUND, "after two 2 s polls only {held} of {n} dialled peers still hold the credit each earned");
    }

    // DW-618: the same cascade with `force_sync_peers` naming 17, over many polls, and the spend path in the mix.
    #[test]
    fn seventeen_forced_peers_lose_no_credit() {
        let a = SeedAdmission::new();
        let n = SEED_CREDIT_OUTBOUND as u8 + 1;
        for i in 0..n {
            a.mark_outbound(&[i]);
            a.earn(&[i]);
        }
        for _round in 0..10 {
            for i in 0..n {
                a.mark_outbound(&[i]);
            }
        }
        for i in 0..n {
            assert_eq!(a.credits(&[i]), 1, "forced peer {i} lost its credit to the poll churn");
        }
        assert_eq!(a.outbound_len(), SEED_CREDIT_OUTBOUND);
    }

    // Heiko's squatter test: sixteen credited peers that then go idle must yield to honest earners; a dial flood does not help the squatters.
    #[test]
    fn sixteen_credited_idle_squatters_yield_to_honest_earners() {
        let a = SeedAdmission::new();
        for i in 0..SEED_CREDIT_OUTBOUND as u32 {
            let s = id(b"squatter-", i);
            a.mark_outbound(&s);
            a.earn(&s);
        }
        for i in 0..SEED_CREDIT_OUTBOUND as u32 {
            let h = id(b"honest-", i);
            a.mark_outbound(&h);
            a.earn(&h);
        }
        for i in 0..200u32 {
            a.mark_outbound(&id(b"flood-", i));
        }
        // The first flood dial finds no zero-credit slot and demotes the least recently used honest one; every later dial evicts a
        // zero-credit flood slot. So the flood costs the honest set at most ONE slot, and no credit.
        let held = (0..SEED_CREDIT_OUTBOUND as u32).filter(|i| a.is_outbound(&id(b"honest-", *i))).count();
        assert!(held >= SEED_CREDIT_OUTBOUND - 1, "only {held} honest earners kept a reserved slot");
        for i in 0..SEED_CREDIT_OUTBOUND as u32 {
            assert_eq!(a.credits(&id(b"honest-", i)), 1, "honest earner {i} lost its credit");
            assert_eq!(a.credits(&id(b"squatter-", i)), 1, "a demoted squatter keeps its credit inbound");
            assert!(!a.is_outbound(&id(b"squatter-", i)), "the idle squatters yielded their slots");
        }
        assert_eq!(a.outbound_len(), SEED_CREDIT_OUTBOUND);
    }

    // Review of 12.29: a demotion into a FULL inbound ledger stays bounded, evicts the stalest inbound entry, and keeps the demoted credit.
    #[test]
    fn a_demotion_into_a_full_inbound_ledger_evicts_the_stalest_and_stays_bounded() {
        let a = SeedAdmission::new();
        for i in 0..SEED_CREDIT_OUTBOUND as u32 {
            let s = id(b"slot-", i);
            a.mark_outbound(&s);
            a.earn(&s);
        }
        for i in 0..SEED_CREDIT_LEDGER as u32 {
            a.earn(&id(b"inbound-", i));
        }
        assert_eq!(a.credit_ledger_len(), SEED_CREDIT_LEDGER);
        a.mark_outbound(b"new-dial");
        assert_eq!(a.credit_ledger_len(), SEED_CREDIT_LEDGER, "the inbound ledger stays at its bound");
        assert_eq!(a.credits(&id(b"slot-", 0)), 1, "the demoted credit survives inbound");
        assert_eq!(a.credits(&id(b"inbound-", 0)), 0, "the stalest inbound entry made room");
    }

    // Review of 12.29: the credit a peer carries into its slot is taken before the demotion, so a full inbound ledger whose stalest
    // entry is that peer cannot evict it.
    #[test]
    fn a_carried_credit_survives_a_demotion_into_a_full_inbound_ledger() {
        let a = SeedAdmission::new();
        for i in 0..SEED_CREDIT_OUTBOUND as u32 {
            let s = id(b"slot-", i);
            a.mark_outbound(&s);
            a.earn(&s);
        }
        a.earn(b"stalest");
        for i in 0..(SEED_CREDIT_LEDGER as u32 - 1) {
            a.earn(&id(b"inbound-", i));
        }
        a.mark_outbound(b"stalest");
        assert_eq!(a.credits(b"stalest"), 1, "the stalest inbound holder carried its credit into the slot");
        assert!(a.is_outbound(b"stalest"));
    }

    // Vikram's gap test for M8 (V12.16-2), in the tree.
    #[test]
    fn a_peer_whose_last_credit_is_spent_is_a_stranger_again() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        a.earn(b"p");
        a.admit(Some(b"p"), b"s0", t0).expect("its one credit");
        for i in 0..SEED_BUCKET_BURST as u8 {
            a.begin_command();
            a.admit(Some(&[b'x', i]), &[b'k', i], t0).expect("the burst");
        }
        for i in 0..5u8 {
            a.begin_command();
            assert!(a.admit(Some(b"p"), &[b'q', i], t0).is_err(), "no credit and an empty bucket: refused");
        }
    }

    // Vikram's gap test for M9 (V12.16-2), in the tree.
    #[test]
    fn an_idle_hour_still_admits_only_the_burst() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        a.admit(Some(b"a"), b"s", t0).unwrap();
        let later = t0 + Duration::from_secs(3_600);
        let n = (0..50u8)
            .filter(|i| {
                a.begin_command();
                a.admit(Some(&[b'z', *i]), &[b'n', *i], later).is_ok()
            })
            .count();
        assert_eq!(n, SEED_BUCKET_BURST as usize);
    }

    // ---- Story 19.5 (D-834, F5): the dialled peers' own build allowance -------------------------------------------------------

    /// Empties the strangers' bucket with junk keys from fresh ids at `now`.
    fn drain_strangers(a: &SeedAdmission, now: Instant) {
        for i in 0..SEED_BUCKET_BURST {
            a.begin_command();
            a.admit(Some(&id(b"junk-", i)), &id(b"junk-key-", i), now).expect("the burst");
        }
        a.begin_command();
        assert!(a.admit(Some(b"one-more-stranger"), b"junk-key-x", now).is_err(), "the strangers' bucket is empty");
    }

    /// The allowance is the dialled peers' alone: an inbound id, with or without a history, is refused beside it.
    #[test]
    fn story_19_5_no_inbound_identity_can_spend_the_dialled_allowance() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        a.mark_outbound(b"dialled");
        drain_strangers(&a, t0);
        for i in 0..200u32 {
            a.begin_command();
            assert!(a.admit(Some(&id(b"inbound-", i)), &id(b"key-", i), t0).is_err(), "inbound {i} was admitted");
        }
        for i in 0..SEED_DIALLED_BURST {
            a.begin_command();
            a.admit(Some(b"dialled"), &id(b"honest-", i), t0).expect("the allowance is untouched by 200 inbound asks");
        }
        assert_eq!(
            a.events().iter().filter(|e| **e == SeedEvent::SpentDialled).count(),
            SEED_DIALLED_BURST as usize,
        );
    }

    /// One allowance for every dialled peer, the burst then one per period, never above the burst; the bound does not grow with the peers.
    #[test]
    fn story_19_5_the_dialled_allowance_is_shared_bounded_and_refills() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        let peers: Vec<Vec<u8>> = (0..SEED_CREDIT_OUTBOUND as u32).map(|i| id(b"dialled-", i)).collect();
        for p in &peers {
            a.mark_outbound(p);
        }
        drain_strangers(&a, t0);
        let admitted = |now: Instant| {
            peers
                .iter()
                .enumerate()
                .filter(|(i, p)| {
                    a.begin_command();
                    // The strangers' bucket is emptied again at the same instant first, so only the dialled allowance can admit.
                    while a.admit(Some(b"stranger"), b"filler", now).is_ok() {
                        a.begin_command();
                    }
                    a.begin_command();
                    a.admit(Some(p), &id(b"key-", *i as u32), now).is_ok()
                })
                .count()
        };
        assert_eq!(admitted(t0), SEED_DIALLED_BURST as usize, "sixteen dialled peers share one burst");
        assert_eq!(admitted(t0 + SEED_DIALLED_REFILL - t(1)), 0, "nothing before a whole period");
        assert_eq!(admitted(t0 + SEED_DIALLED_REFILL), 1, "one per period");
        assert_eq!(admitted(t0 + SEED_DIALLED_REFILL * 2 - t(1)), 0, "the next period is counted from the last token");
        assert_eq!(admitted(t0 + SEED_DIALLED_REFILL * 100), SEED_DIALLED_BURST as usize, "an idle spell fills it to the burst only");
    }

    /// A dialled peer spends its credits before the allowance, and a failed build (a burn) takes its access to the allowance with its slot.
    #[test]
    fn story_19_5_credits_go_first_and_a_burned_peer_loses_the_allowance() {
        let a = SeedAdmission::new();
        let t0 = Instant::now();
        a.mark_outbound(b"d");
        a.earn(b"d");
        a.admit(Some(b"d"), b"k0", t0).expect("its credit");
        assert_eq!(a.events().last(), Some(&SeedEvent::SpentCredit));
        a.begin_command();
        a.admit(Some(b"d"), b"k1", t0).expect("then the allowance");
        assert_eq!(a.events().last(), Some(&SeedEvent::SpentDialled));
        a.burn(b"d");
        drain_strangers(&a, t0);
        a.begin_command();
        assert!(a.admit(Some(b"d"), b"k2", t0).is_err(), "no slot, no allowance, though a token is left in it");
    }
}
