// Copyright 2027. The AggoraCoin Project
//
// **Finding a node that keeps every block.** Most nodes prune, so from the second day on a node that is new, or was off for longer than its
// peers keep blocks, can be connected to none that still has the blocks it needs. The first contacts (seeds) keep every block, but the
// connection to one is closed once it has given its addresses, and it is dialled again only while this node has few outbound peers. So
// the peer poll (`agc_peer_sync.rs`) asks here for one more dial when it is refused and stays where it is.
//
// - **When.** A peer refused a sync because it prunes below what this node needs, within `REFUSAL_COUNTS_FOR`, and our tip has not moved
//   since. Not in `connect_only` mode, and not when `force_sync_peers` names the peers to sync from: the operator chose.
// - **How much.** One seed at a time, at most one every `DIAL_EVERY`, the one tried longest ago first. A peer can say that it prunes for
//   free, so that is all a liar can cause.
// - **When not.** While a connected peer keeps every block and claims more work than ours, its turn to be asked comes, so no seed is
//   dialled. That claim is free as well, so it only delays the search by `ARCHIVE_GRACE`; it cannot stop it.
// - **The connection is held** for `HOLD`. A full pool closes an outbound connection that nothing holds as soon as it is made, which is before
//   the next poll. The pool can close it before this node has its handle, and then it is dialled again at once, `DIAL_TRIES` times in all. A seed that turns out to have nothing for us is let go at once, so its place is free for others.
// - **It is asked first.** The peers that refused go on waiting at the sync gate, so the seed has the next turn there, once for each dial
//   (`SyncGate::serve_next`).
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};

use log::*;
use rand::seq::SliceRandom;
use tari_common_types::types::FixedHash;
use tari_comms::{connectivity::ConnectivityRequester, peer_manager::NodeId, Minimized, PeerConnection, PeerManager, RefKind};
use tari_core::chain_storage::chain_model_driver::ChainModelDriver;
use tokio::{time, time::Instant};

use crate::agc_sync_gate::SyncGate;

const LOG_TARGET: &str = "agc::archive_search";

/// The shortest time between two dials.
const DIAL_EVERY: Duration = Duration::from_secs(60);

/// How long a dialled seed is held, which leaves it time for its first turn at the sync gate and for a "retry later".
const HOLD: Duration = DIAL_EVERY;

/// How long a refusal counts. Peers that prune refuse again within a minute while this node is behind.
const REFUSAL_COUNTS_FOR: Duration = Duration::from_secs(300);

/// How long a connected peer that says it has the blocks keeps this node from looking further, if our tip does not move. A busy one
/// answers "retry later", and is asked again many times within this.
const ARCHIVE_GRACE: Duration = Duration::from_secs(300);

/// How often a seed is dialled in one turn when the connection does not last.
const DIAL_TRIES: u32 = 3;

/// A full pool closes a connection as soon as it hears of it. One that is still up after this is held.
const SETTLE: Duration = Duration::from_secs(1);

/// The longest this waits for our own tip, and for a dial.
const WAIT: Duration = Duration::from_secs(30);

/// What one poll showed about what a peer can give us.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Saw {
    /// It did not answer, or the poll ended before its answer could be judged.
    Nothing,
    /// It answered, and it is not a node that keeps every block and has more work than ours.
    NoArchive,
    /// It says that it keeps every block, and claims more work than ours.
    Archive,
    /// It refused the sync: it prunes below what we need. Our tip then.
    Refused(Option<FixedHash>),
}

/// Our tip when a peer last refused, the first refusal at that tip, and the last.
#[derive(Clone, Copy)]
struct Refusal {
    tip: Option<FixedHash>,
    first: Instant,
    last: Instant,
}

struct Held {
    conn: PeerConnection,
    until: Instant,
    /// It answered, and has nothing for us.
    useless: bool,
}

/// What the search knows. Bounded by the peers connected and the seeds configured.
#[derive(Default)]
pub(crate) struct ArchiveSearch {
    refusal: Option<Refusal>,
    /// The connected peers whose last answer was [`Saw::Archive`].
    archives: HashSet<NodeId>,
    not_before: Option<Instant>,
    tried: HashMap<NodeId, Instant>,
    held: Option<Held>,
}

impl ArchiveSearch {
    /// What a poll of `peer` showed.
    pub(crate) fn note(&mut self, peer: &NodeId, saw: Saw, now: Instant) {
        match saw {
            Saw::Nothing => return,
            Saw::Archive => {
                self.archives.insert(peer.clone());
            },
            Saw::NoArchive | Saw::Refused(_) => {
                self.archives.remove(peer);
            },
        }
        if let Saw::Refused(tip) = saw {
            let first = self.refusal.filter(|r| r.tip == tip && Self::counts(r, now)).map_or(now, |r| r.first);
            self.refusal = Some(Refusal { tip, first, last: now });
        }
        if let Some(held) = self.held.as_mut().filter(|h| h.conn.peer_node_id() == peer) {
            held.useless = saw != Saw::Archive;
        }
    }

    fn counts(refusal: &Refusal, now: Instant) -> bool {
        now.saturating_duration_since(refusal.last) < REFUSAL_COUNTS_FOR
    }

    /// Takes the turn to look for a seed, if it is time for one. The turn is spent whatever comes of it, so this is once every [`DIAL_EVERY`].
    fn take_turn(&mut self, now: Instant) -> bool {
        let wanted = self
            .refusal
            .is_some_and(|r| Self::counts(&r, now) && (self.archives.is_empty() || now.saturating_duration_since(r.first) >= ARCHIVE_GRACE));
        if !wanted || self.not_before.is_some_and(|t| now < t) {
            return false;
        }
        self.not_before = Some(now + DIAL_EVERY);
        true
    }

    /// The seed to dial in the turn just taken: none if our tip moved since the refusal, else the one of `seeds` (none of them connected)
    /// that was tried longest ago, the first in the list among equals.
    fn pick(&mut self, now: Instant, our_tip: Option<FixedHash>, seeds: &[NodeId]) -> Option<NodeId> {
        if self.refusal.is_none_or(|r| r.tip != our_tip) {
            self.refusal = None;
            return None;
        }
        self.tried.retain(|seed, _| seeds.contains(seed));
        let seed = seeds.iter().min_by_key(|s| self.tried.get(*s).copied())?.clone();
        self.tried.insert(seed.clone(), now);
        Some(seed)
    }

    /// The held connection, once its time is up or it is of no use; and whether it is then to be closed. One that has our blocks stays
    /// connected like any other peer.
    fn release(&mut self, now: Instant) -> Option<(PeerConnection, bool)> {
        let over = self.held.as_ref().is_some_and(|h| h.useless || now >= h.until || !h.conn.is_connected());
        let held = over.then(|| self.held.take()).flatten()?;
        let close = !self.archives.contains(held.conn.peer_node_id());
        Some((held.conn, close))
    }
}

/// What a dial needs.
#[derive(Clone)]
pub(crate) struct Dialler {
    pub search: Arc<Mutex<ArchiveSearch>>,
    pub driver: Arc<dyn ChainModelDriver>,
    pub connectivity: ConnectivityRequester,
    pub peer_manager: Arc<PeerManager>,
    pub gate: Arc<SyncGate>,
    pub is_banned: Arc<dyn Fn(&NodeId) -> bool + Send + Sync>,
    pub this_node: NodeId,
}

impl Dialler {
    fn search(&self) -> std::sync::MutexGuard<'_, ArchiveSearch> {
        self.search.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Called at each round of the poll, with the peers now connected. Whatever waits runs in a task of its own.
    pub(crate) fn round(&self, connected: HashSet<NodeId>) {
        let now = Instant::now();
        let released = {
            let mut search = self.search();
            search.archives.retain(|p| connected.contains(p));
            search.release(now)
        };
        if let Some((held, close)) = released {
            self.gate.serve_in_turn(held.peer_node_id());
            let pinned = self.peer_manager.is_pinned(held.peer_node_id());
            let mut conn = held.clone_weak();
            drop(held);
            if close && !pinned {
                tokio::spawn(async move {
                    let _closed = conn.disconnect_once_idle(Minimized::Yes, "a first contact with no blocks for us").await;
                });
            }
        }
        // While a sync runs, what it brings decides
        if self.peer_manager.is_connect_only() || self.gate.is_held() || !self.search().take_turn(now) {
            return;
        }
        let this = self.clone();
        tokio::spawn(async move { this.dial_one(&connected).await });
    }

    async fn dial_one(&self, connected: &HashSet<NodeId>) {
        let driver = self.driver.clone();
        let our_tip = match time::timeout(WAIT, tokio::task::spawn_blocking(move || driver.tip())).await {
            Ok(Ok(Ok(tip))) => tip.map(|t| t.hash),
            other => {
                debug!(target: LOG_TARGET, "no first contact is dialled: our own tip could not be read: {other:?}");
                return;
            },
        };
        let seeds = match self.peer_manager.get_seed_peers().await {
            Ok(seeds) => seeds,
            Err(e) => {
                debug!(target: LOG_TARGET, "no first contact is dialled: the list could not be read: {e}");
                return;
            },
        };
        let now = Instant::now();
        let mut seeds: Vec<NodeId> = seeds
            .into_iter()
            .filter(|p| !p.is_banned() && p.deleted_at.is_none())
            .map(|p| p.node_id)
            .filter(|id| {
                *id != self.this_node
                    && !connected.contains(id)
                    && !self.gate.is_boxed(id, now)
                    && !(self.is_banned)(id)
            })
            .collect();
        // In random order, so that many new nodes do not all begin with the same seed
        seeds.shuffle(&mut rand::rng());
        let Some(seed) = self.search().pick(now, our_tip, &seeds) else { return };
        info!(target: LOG_TARGET, "peers refused us blocks they have pruned, and no connected peer has them: dialling first contact {seed}");
        for _ in 0..DIAL_TRIES {
            let conn = match time::timeout(WAIT, self.connectivity.dial_peer(seed.clone(), RefKind::Strong)).await {
                Ok(Ok(conn)) => conn,
                Ok(Err(e)) => return debug!(target: LOG_TARGET, "first contact {seed} could not be reached: {e}"),
                Err(_) => return debug!(target: LOG_TARGET, "first contact {seed} did not answer within {WAIT:?}"),
            };
            time::sleep(SETTLE).await;
            if conn.is_connected() {
                self.search().held = Some(Held { conn, until: Instant::now() + HOLD, useless: false });
                self.gate.serve_next(&seed);
                return;
            }
            debug!(target: LOG_TARGET, "first contact {seed}: the connection was closed at once");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(b: u8) -> NodeId {
        NodeId::try_from([b; NodeId::byte_size()].as_slice()).unwrap()
    }

    fn tip(b: u8) -> Option<FixedHash> {
        Some(FixedHash::from([b; 32]))
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    /// Twelve peers that prune refused, at tip 1.
    fn refused(now: Instant) -> ArchiveSearch {
        let mut s = ArchiveSearch::default();
        for b in 1..=12 {
            s.note(&node(b), Saw::Refused(tip(1)), now);
        }
        s
    }

    fn dial(s: &mut ArchiveSearch, now: Instant, our_tip: Option<FixedHash>, seeds: &[NodeId]) -> Option<NodeId> {
        if s.take_turn(now) { s.pick(now, our_tip, seeds) } else { None }
    }

    #[test]
    fn archive_search_refused_by_every_peer_dials_one_seed_a_minute_in_turn() {
        let t = Instant::now();
        let seeds = [node(100), node(101)];
        let mut s = refused(t);
        assert_eq!(dial(&mut s, t, tip(1), &seeds), Some(node(100)));
        assert_eq!(dial(&mut s, t + secs(59), tip(1), &seeds), None, "not twice in a minute");
        assert_eq!(dial(&mut s, t + secs(60), tip(1), &seeds), Some(node(101)), "the next in turn");
        assert_eq!(dial(&mut s, t + secs(120), tip(1), &seeds), Some(node(100)));
        assert_eq!(dial(&mut s, t + secs(180), tip(1), &[]), None, "no seed configured, or all connected");
        assert_eq!(dial(&mut s, t + secs(181), tip(1), &seeds), None, "and that turn is spent too");
    }

    #[test]
    fn archive_search_nothing_without_a_fresh_refusal_at_our_tip() {
        let t = Instant::now();
        let seeds = [node(100)];
        let mut idle = ArchiveSearch::default();
        idle.note(&node(1), Saw::NoArchive, t);
        idle.note(&node(2), Saw::Nothing, t);
        assert_eq!(dial(&mut idle, t, tip(1), &seeds), None, "nobody refused");
        let mut moved = refused(t);
        assert_eq!(dial(&mut moved, t, tip(2), &seeds), None, "our tip moved");
        assert_eq!(dial(&mut moved, t + secs(61), tip(2), &seeds), None, "and the refusal is forgotten");
        assert_eq!(dial(&mut refused(t), t + REFUSAL_COUNTS_FOR, tip(1), &seeds), None, "an old refusal");
    }

    #[test]
    fn archive_search_waits_for_a_connected_archive_but_not_for_ever() {
        let t = Instant::now();
        let seeds = [node(100)];
        let mut s = refused(t);
        s.note(&node(50), Saw::Archive, t);
        assert_eq!(dial(&mut s, t + secs(60), tip(1), &seeds), None);
        // It is still there, the others go on refusing, and nothing comes of it
        for i in 1..=5 {
            s.note(&node(1), Saw::Refused(tip(1)), t + secs(60 * i));
        }
        assert_eq!(dial(&mut s, t + ARCHIVE_GRACE, tip(1), &seeds), Some(node(100)), "a claim alone does not stop the search");
        // One that said it keeps every block and then refuses is none
        let mut s = refused(t);
        s.note(&node(50), Saw::Archive, t);
        s.note(&node(50), Saw::Refused(tip(1)), t);
        assert_eq!(dial(&mut s, t, tip(1), &seeds), Some(node(100)));
    }

    /// The pool can close the new connection before this node holds it. That costs a second, not the minute until the next turn.
    #[tokio::test]
    async fn archive_search_dials_again_at_once_when_the_connection_was_closed_before_it_was_held() {
        use tari_comms::{
            peer_manager::{PeerFeatures, PeerFlags},
            test_utils::{
                mocks::{create_connectivity_mock, create_dummy_peer_connection},
                node_identity::build_node_identity,
            },
        };
        let peer_manager = tari_core::test_helpers::create_peer_manager();
        let mut seed = build_node_identity(PeerFeatures::COMMUNICATION_NODE).to_peer();
        seed.add_flags(PeerFlags::SEED);
        let id = seed.node_id.clone();
        peer_manager.add_or_update_peer(seed).await.unwrap();
        let (connectivity, mock) = create_connectivity_mock();
        let pool = mock.spawn();
        let (closed, requests) = create_dummy_peer_connection(id.clone());
        drop(requests);
        pool.add_active_connection(closed).await;

        let tip = crate::agc_peer_sync_gate_tests::GenesisOnly.tip().unwrap().map(|t| t.hash);
        let mut search = ArchiveSearch::default();
        search.note(&node(1), Saw::Refused(tip), Instant::now());
        assert!(search.take_turn(Instant::now()));
        let dialler = Dialler {
            search: Arc::new(Mutex::new(search)),
            driver: Arc::new(crate::agc_peer_sync_gate_tests::GenesisOnly),
            connectivity,
            peer_manager,
            gate: SyncGate::new(crate::agc_peer_sync::node_proven_ledger()),
            is_banned: Arc::new(|_| false),
            this_node: node(2),
        };
        let none = HashSet::new();
        let (live, _requests) = create_dummy_peer_connection(id.clone());
        let second = async {
            while !pool.is_peer_dialed(&id).await {
                time::sleep(Duration::from_millis(10)).await;
            }
            pool.add_active_connection(live.clone()).await;
        };
        tokio::join!(dialler.dial_one(&none), second);
        assert_eq!(pool.get_dialed_peers().await.len(), 2);
        assert!(live.is_strongly_held());
        assert!(dialler.search().held.is_some());
    }

    #[tokio::test]
    async fn archive_search_lets_go_of_a_seed_when_its_time_is_up_or_it_has_nothing() {
        let t = Instant::now();
        // What the seed answers, seconds after the dial, released, closed
        for (saw, after, released, closed) in [
            (None, 59, false, false),
            (None, 60, true, true),
            (Some(Saw::Archive), 59, false, false),
            (Some(Saw::Archive), 60, true, false),
            (Some(Saw::NoArchive), 1, true, true),
            (Some(Saw::Refused(tip(1))), 1, true, true),
        ] {
            let (conn, _requests) = tari_comms::test_utils::mocks::create_dummy_peer_connection(node(100));
            let mut s = refused(t);
            s.held = Some(Held { conn: conn.clone_strong(), until: t + HOLD, useless: false });
            if let Some(saw) = saw {
                s.note(&node(100), saw, t);
            }
            let got = s.release(t + secs(after));
            assert_eq!(got.as_ref().map(|(_, close)| *close), released.then_some(closed), "{saw:?} after {after} s");
            drop(got);
            assert_eq!(conn.is_strongly_held(), !released, "{saw:?} after {after} s");
        }
    }
}
