// Copyright 2026. The AggoraCoin Project
//
// Story 9.9 (D-136, D-138): **the send side of the relay.** The host publishes every payment and Mechanism 3 item it ADMITTED on a
// bounded queue (`ChainModelDriver::relay_queue`); this task takes them off and offers each to every connected peer except the one it
// came from, as method 7 of `t/agcsync/1` (`submit_agc_item`). The receiver runs the same admission as a submit, so the relay moves
// bytes and the peer decides.
//
// - **Not in the poll loop** (`agc_peer_sync.rs`; D-137, DW-262). A serial loop lets one dead peer hold every other peer for up to
//   the poll's old per-peer timeout. Here every (item, peer) send is its OWN task with its own `SEND_DEADLINE`, far under the poll's timeouts; the task that
//   dispatches them never awaits one.
// - **I-10 (D-26).** What a peer can make this node spend is bounded, and none of it by anything but real, admitted items: the queue
//   is bounded and drops the oldest; at most `MAX_CONCURRENT_SENDS` sends are in flight (a permit is taken before a send is spawned, and
//   a send releases it at its deadline at the latest); the sent ledger is bounded per peer and in peers. A peer that is slow costs the
//   node one permit for `SEND_DEADLINE`, not a thread and not the other peers.
// - **Once per item per peer** (`SentLedger`), and never back to the peer the item came from.
// - **DW-2404: "busy" is not a decision.** A peer that answers it has not looked at the item, so the send counts as failed and is retried as
//   one, under the bounds below. A peer's answer can therefore never make this node send it one item more than `MAX_ATTEMPTS` times in a row,
//   no sooner than `RETRY_DELAY` apart. Every other answer (accepted, refused, banned) is final.
// - **DW-1037: a send that was skipped (no permit) or failed (timeout, RPC error, busy) is RETRIED, boundedly, never silently dropped.** The ledger keeps
//   the (peer, item) marked while a retry is pending (so a second announcement cannot double-send) and FORGETS it when the send is finally given up
//   on, so a later announcement can try again. Bounds (I-10, the node's own number): at most `MAX_ATTEMPTS` real sends per (item, peer), a retry
//   lives at most `RETRY_WINDOW`, at most `RETRY_CAP` retries are pending (drop oldest), one retry per `RETRY_DELAY`; no busy loop (the task sleeps
//   until the next retry is due).
use std::{
    collections::{HashMap, VecDeque},
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use log::*;
use rand::{rngs::StdRng, seq::SliceRandom, SeedableRng};

use crate::drop_counters::{self, DropReason};
use tari_comms::{CommsNode, peer_manager::NodeId};
use tari_core::{
    agc_service::{item_relay::OUTCOME_BUSY, RelayItem, RelayQueue, SentLedger},
    base_node::sync::agc_sync::AgcSyncClient,
    chain_storage::chain_model_driver::ChainModelDriver,
    proto::base_node::AgcRelayItemRequest,
};
use tari_shutdown::ShutdownSignal;
use tari_utilities::ByteArray;
use tokio::{
    sync::{mpsc, Semaphore},
    time::{self, Instant},
};

const LOG_TARGET: &str = "agc::relay";

/// The longest one send to one peer may take, connect included. Well under `agc_peer_sync::SYNC_TIMEOUT` (60 s).
pub const SEND_DEADLINE: Duration = Duration::from_secs(10);

/// The most sends in flight at once, across all peers and items.
pub const MAX_CONCURRENT_SENDS: usize = 16;

/// DW-1037. Real send attempts per (item, peer) before the node gives up (the first plus two retries). A peer that fails three times in a
/// row is dead, refusing or still busy; the item still reaches it in the block that carries it.
pub const MAX_ATTEMPTS: u32 = 3;
/// The wait before a skipped or failed send is tried again (a permit is typically freed within a send's few ms; 500 ms keeps a loaded node from spinning).
pub const RETRY_DELAY: Duration = Duration::from_millis(500);
/// A retry that has waited this long since the item was first offered is dropped (Story 16.29, R3: `(MAX_ATTEMPTS - 1) x (SEND_DEADLINE + RETRY_DELAY)` = 21 s fits inside it, a `const` assertion in `time_budgets.rs`; a permit held by a dead peer frees by its own `SEND_DEADLINE`).
pub const RETRY_WINDOW: Duration = Duration::from_secs(30);
/// At most this many retries pending; past it the oldest is dropped. 512 x (about 800 B item + a connection handle) is under 1 MB.
pub const RETRY_CAP: usize = 512;
/// Story 16.30: a drop is warned about at most once per reason per this long (it carries a count), so a flood cannot spam the log. It is `tari_core`'s `DROP_WARN_EVERY`: the node has one number.
pub const WARN_EVERY: Duration = tari_core::agc_service::junk_defence::DROP_WARN_EVERY;
/// DW-1037 (Heiko's room read, 2026-11-16): the most sends ONE peer may hold in flight. A slow or dead peer holds each permit until
/// `SEND_DEADLINE`, so without this one peer that never answers takes all `MAX_CONCURRENT_SENDS` at 1.6 items a second and every other peer
/// is skipped. At 4 of 16 such a peer holds at most a quarter of the permits and at least 12 stay for the others (it takes four dead peers at
/// once to exhaust them). A send refused by this cap is a skip for THAT peer only, retried under the same bounds as any retry
/// (`RETRY_DELAY`, `RETRY_WINDOW`, `RETRY_CAP`); a peer at its cap gets no fresh send, retry or new item, until one of its sends ends.
pub const MAX_IN_FLIGHT_PER_PEER: usize = 4;
// Story 20.12a: the block push (`agc_block_relay.rs`) holds one peer to the same cap, through the same [`PeerSends`].

/// Sends in flight per peer (node id bytes). Shared with the send tasks; an entry is removed when its count returns to zero, so it is
/// bounded by the peers with a send in flight (at most `MAX_CONCURRENT_SENDS`).
type InFlight = Arc<Mutex<HashMap<Vec<u8>, usize>>>;

/// **Story 20.12a: the one per-peer cap on sends in flight**, at most [`MAX_IN_FLIGHT_PER_PEER`] a peer: the item relay's and the block
/// push's (each with its own table).
#[derive(Clone, Default)]
pub(crate) struct PeerSends(InFlight);

impl PeerSends {
    /// A slot for `peer`, or `None` if it already holds the cap. Freed on drop.
    pub(crate) fn try_take(&self, peer: &[u8]) -> Option<PeerSlot> {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let n = m.get(peer).copied().unwrap_or(0);
        if n >= MAX_IN_FLIGHT_PER_PEER {
            return None;
        }
        m.insert(peer.to_vec(), n + 1);
        Some(PeerSlot { in_flight: self.0.clone(), peer: peer.to_vec() })
    }

    #[cfg(test)]
    pub(crate) fn held(&self, peer: &[u8]) -> usize {
        self.0.lock().unwrap().get(peer).copied().unwrap_or(0)
    }
}

/// One peer's slot in [`InFlight`]; released on drop.
pub(crate) struct PeerSlot {
    in_flight: InFlight,
    peer: Vec<u8>,
}

impl Drop for PeerSlot {
    fn drop(&mut self) {
        let mut m = self.in_flight.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = m.get_mut(&self.peer) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.peer);
            }
        }
    }
}

type SendFut = Pin<Box<dyn Future<Output = Result<(), String>> + Send>>;
type SendFn<C> = Arc<dyn Fn(C, NodeId, RelayItem) -> SendFut + Send + Sync>;

/// One (item, peer) send that still has to happen.
struct Retry<C> {
    conn: C,
    peer: NodeId,
    item: RelayItem,
    /// Real send attempts made so far (a skip for want of a permit is not an attempt).
    attempts: u32,
    first_at: Instant,
    due: Instant,
}

/// The dispatch state of the relay: pure of the network (the connection type and the send are parameters), so it is unit-tested without one.
struct Dispatcher<C> {
    ledger: SentLedger,
    permits: Arc<Semaphore>,
    in_flight: PeerSends,
    retries: VecDeque<Retry<C>>,
    failed_tx: mpsc::UnboundedSender<(Retry<C>, String)>,
    failed_rx: mpsc::UnboundedReceiver<(Retry<C>, String)>,
    send: SendFn<C>,
    /// Story 22.19 (D-836, L23): the source of each item's fresh peer permutation (the node's CSPRNG; a seed is injected for tests).
    rng: StdRng,
    /// Sends given up on, cumulative (Story 16.30: the per-reason counts and the warn are `drop_counters`'; this total is only for the tests).
    #[cfg(test)]
    lost: u64,
}

impl<C: Clone + Send + 'static> Dispatcher<C> {
    fn new(send: SendFn<C>, permits: usize, _now: Instant) -> Self {
        let (failed_tx, failed_rx) = mpsc::unbounded_channel();
        Dispatcher {
            ledger: SentLedger::new(),
            permits: Arc::new(Semaphore::new(permits)),
            in_flight: PeerSends::default(),
            retries: VecDeque::new(),
            failed_tx,
            failed_rx,
            send,
            rng: StdRng::from_rng(&mut rand::rng()),
            #[cfg(test)]
            lost: 0,
        }
    }

    /// Story 22.19: replace the shuffle's source with a seeded one, so a test can pin the order.
    #[cfg(test)]
    fn with_seed(mut self, seed: u64) -> Self {
        self.rng = StdRng::seed_from_u64(seed);
        self
    }

    /// Offer one admitted item to every peer in `peers` except the one it came from.
    ///
    /// Story 22.19 (D-836, L23): the peers are visited in a FRESH RANDOM ORDER per item, so the first `MAX_CONCURRENT_SENDS` permits do not always go
    /// to the same peers (the connection list's order is stable). The retry, its bounds and the deadlines are unchanged. The item relay has no
    /// pinned-peer priority to keep (20.12a's push slots are the block push's, `agc_block_relay.rs`, untouched here).
    fn offer(&mut self, item: &RelayItem, mut peers: Vec<(NodeId, C)>, now: Instant) {
        let id = item.id();
        peers.shuffle(&mut self.rng);
        for (peer, conn) in peers {
            if item.from_peer.as_deref() == Some(peer.as_bytes()) {
                continue;
            }
            if !self.ledger.first_send(peer.as_bytes(), id) {
                continue;
            }
            let r = Retry { conn, peer, item: item.clone(), attempts: 0, first_at: now, due: now };
            // The dispatcher never waits for a permit (DW-262 / D-137): a send with none free is queued for a retry.
            if let Some(r) = self.try_dispatch(r) {
                // Story 16.30: a retried skip is a DEFERRAL, counted, never a drop.
                drop_counters::note(DropReason::RelayDeferred, format!("peer {}: no send slot (all {MAX_CONCURRENT_SENDS}, or its own {MAX_IN_FLIGHT_PER_PEER}); this one is retried", r.peer));
                self.enqueue(Retry { due: now + RETRY_DELAY, ..r }, now);
            }
        }
    }

    /// Spawn the send if a permit is free (the ledger stays marked); give the retry back if none is.
    /// The peer's own cap is checked FIRST, so a peer at its cap never takes a global permit and never makes another peer skip.
    fn try_dispatch(&self, r: Retry<C>) -> Option<Retry<C>> {
        let Some(peer_slot) = self.in_flight.try_take(r.peer.as_bytes()) else {
            return Some(r);
        };
        let Ok(permit) = self.permits.clone().try_acquire_owned() else {
            return Some(r);
        };
        let send = self.send.clone();
        let failed = self.failed_tx.clone();
        tokio::spawn(async move {
            let mut r = r;
            r.attempts += 1;
            let result = send(r.conn.clone(), r.peer.clone(), r.item.clone()).await;
            // Both slots are released BEFORE a failure is reported, so its retry can take them again.
            drop(peer_slot);
            drop(permit);
            if let Err(e) = result {
                let _ = failed.send((r, e));
            }
        });
        None
    }

    #[cfg(test)]
    fn in_flight_to(&self, peer: &NodeId) -> usize {
        self.in_flight.held(peer.as_bytes())
    }

    fn enqueue(&mut self, r: Retry<C>, _now: Instant) {
        while self.retries.len() >= RETRY_CAP {
            if let Some(old) = self.retries.pop_front() {
                self.give_up(old, DropReason::RelayRetryQueueFull, "the retry queue was full".to_string());
            }
        }
        self.retries.push_back(r);
    }

    /// Stop trying: forget the (peer, item) so a later announcement can try again, and count it under its `reason` (Story 16.30: the counter and the
    /// rate-limited warn are `drop_counters`', and the warn names the peer and the last error).
    fn give_up(&mut self, r: Retry<C>, reason: DropReason, why: String) {
        self.ledger.forget(r.peer.as_bytes(), &r.item.id());
        #[cfg(test)]
        {
            self.lost += 1;
        }
        drop_counters::note(reason, format!("peer {}: {why}; the item reaches that peer in its block", r.peer));
    }

    /// Take in the sends that failed: retry them, or give up after `MAX_ATTEMPTS`.
    fn drain_failed(&mut self, now: Instant) {
        while let Ok((r, e)) = self.failed_rx.try_recv() {
            self.on_failed(r, e, now);
        }
    }

    fn on_failed(&mut self, r: Retry<C>, e: String, now: Instant) {
        if r.attempts >= MAX_ATTEMPTS {
            self.give_up(r, DropReason::RelayAttemptsSpent, format!("{} attempts failed, last: {e}", MAX_ATTEMPTS));
        } else {
            debug!(target: LOG_TARGET, "peer {}: attempt {} failed ({e}); retried", r.peer, r.attempts);
            self.enqueue(Retry { due: now + RETRY_DELAY, ..r }, now);
        }
    }

    /// Try every retry that is due. One that finds no permit waits for the next round, until its window ends.
    fn pump(&mut self, now: Instant) {
        self.drain_failed(now);
        let n = self.retries.len();
        for _ in 0..n {
            let Some(r) = self.retries.pop_front() else { break };
            if r.due > now {
                self.retries.push_back(r);
                continue;
            }
            if now.duration_since(r.first_at) > RETRY_WINDOW {
                self.give_up(r, DropReason::RelayRetryWindow, "no send slot or no answer within the retry window".to_string());
                continue;
            }
            if let Some(r) = self.try_dispatch(r) {
                self.retries.push_back(Retry { due: now + RETRY_DELAY, ..r });
            }
        }
    }

    fn next_due(&self) -> Option<Instant> {
        self.retries.iter().map(|r| r.due).min()
    }
}

/// Start the relay task. It does nothing if the driver admits nothing (no queue). It ends when `shutdown` fires.
pub fn spawn(driver: Arc<dyn ChainModelDriver>, comms: CommsNode, shutdown: ShutdownSignal) -> Option<tokio::task::JoinHandle<()>> {
    let queue = driver.relay_queue()?;
    Some(tokio::spawn(run(queue, comms, shutdown)))
}

async fn run(queue: Arc<RelayQueue>, comms: CommsNode, mut shutdown: ShutdownSignal) {
    info!(target: LOG_TARGET, "AGC item relay started: every admitted payment and item goes to each connected peer once");
    let mut connectivity = comms.connectivity();
    let send: SendFn<tari_comms::connection_manager::PeerConnection> =
        Arc::new(|conn, peer, item| Box::pin(send_one(conn, peer, item)));
    let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, Instant::now());
    let mut reported_drops = 0u64;
    loop {
        d.pump(Instant::now());
        let wake = d.next_due();
        let item = tokio::select! {
            _ = &mut shutdown => break,
            Some((r, e)) = d.failed_rx.recv() => { d.on_failed(r, e, Instant::now()); continue; },
            _ = async { match wake { Some(t) => time::sleep_until(t).await, None => std::future::pending().await } } => continue,
            item = queue.pop() => item,
        };
        drop_counters::note_queue_drops(DropReason::RelayQueueFull, queue.dropped(), &mut reported_drops);
        let Some(connections) =
            drop_counters::list_or_drop(connectivity.get_active_connections().await, DropReason::RelayNoConnectionList, "an admitted item goes unsent")
        else {
            continue;
        };
        let peers = connections.into_iter().map(|c| (c.peer_node_id().clone(), c)).collect();
        d.offer(&item, peers, Instant::now());
    }
    info!(target: LOG_TARGET, "AGC item relay stopped");
}

async fn send_one(mut conn: tari_comms::connection_manager::PeerConnection, peer: NodeId, item: RelayItem) -> Result<(), String> {
    let started = time::Instant::now();
    let round = async {
        let builder = AgcSyncClient::builder().with_deadline(SEND_DEADLINE).with_deadline_grace_period(Duration::from_secs(2));
        let mut client = conn.connect_rpc_using_builder(builder).await.map_err(|e| e.to_string())?;
        client
            .submit_agc_item(AgcRelayItemRequest { kind: item.kind, wire: item.wire })
            .await
            .map_err(|e| e.to_string())
    };
    match time::timeout(SEND_DEADLINE, round).await {
        Err(_) => Err(format!("the send timed out after {SEND_DEADLINE:?}")),
        Ok(Err(e)) => Err(e),
        Ok(Ok(r)) => {
            debug!(target: LOG_TARGET, "peer {peer}: outcome {} {} in {:?}", r.outcome, r.reason, started.elapsed());
            settled(r.outcome)
        },
    }
}

/// What an answered send means for the (item, peer) pair: an answered send is final, the peer decided, except "busy" (DW-2404), which is
/// no decision and is reported as a failed send, so it is retried.
fn settled(outcome: u32) -> Result<(), String> {
    if outcome == OUTCOME_BUSY {
        Err("the peer answered busy".to_string())
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use tokio::sync::Notify;

    use super::*;

    type Log = Arc<Mutex<Vec<(Vec<u8>, [u8; 32])>>>;

    fn peer(n: u8) -> NodeId {
        NodeId::try_from(&[n; NodeId::byte_size()][..]).unwrap()
    }

    fn item(n: u8) -> RelayItem {
        RelayItem { kind: 1, wire: vec![n; 8], from_peer: None }
    }

    /// A sender that records every call; `fail_first` calls fail; `gate` (if set) holds each send until notified.
    fn mock(fail_first: usize, gate: Option<Arc<Notify>>) -> (SendFn<()>, Log) {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        let f: SendFn<()> = Arc::new(move |_c, p, i| {
            let l = l.clone();
            let gate = gate.clone();
            Box::pin(async move {
                let n = {
                    let mut g = l.lock().unwrap();
                    g.push((p.as_bytes().to_vec(), i.id()));
                    g.len()
                };
                if let Some(g) = gate {
                    g.notified().await;
                }
                if n <= fail_first { Err("boom".to_string()) } else { Ok(()) }
            })
        });
        (f, log)
    }

    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test]
    async fn a_skipped_send_is_retried_and_delivered_once_a_permit_frees() {
        let _turn = crate::drop_counters::counter_turn();
        let gate = Arc::new(Notify::new());
        let (send, log) = mock(0, Some(gate.clone()));
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, 1, t0);
        // Item 1 takes the only permit and is held; item 2 finds none.
        d.offer(&item(1), vec![(peer(1), ())], t0);
        settle().await;
        d.offer(&item(2), vec![(peer(1), ())], t0);
        settle().await;
        assert_eq!(log.lock().unwrap().len(), 1);
        assert_eq!(d.retries.len(), 1);
        // Still busy at the retry time: it waits again, is not lost.
        let t1 = t0 + RETRY_DELAY;
        d.pump(t1);
        settle().await;
        assert_eq!(log.lock().unwrap().len(), 1);
        assert_eq!(d.retries.len(), 1);
        // The permit frees (item 1's send completes); the retry goes out.
        gate.notify_waiters();
        settle().await;
        d.pump(t1 + RETRY_DELAY);
        settle().await;
        let calls = log.lock().unwrap().clone();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[1].1, item(2).id());
        assert!(d.retries.is_empty());
        gate.notify_waiters();
        settle().await;
        // Nothing is ever repeated afterwards, and a re-announcement of a delivered item is suppressed.
        d.offer(&item(2), vec![(peer(1), ())], t1 + RETRY_DELAY);
        d.pump(t1 + RETRY_DELAY * 4);
        settle().await;
        assert_eq!(log.lock().unwrap().len(), 2);
    }

    #[tokio::test]
    async fn a_failing_send_is_retried_a_bounded_number_of_times_then_forgotten() {
        let _turn = crate::drop_counters::counter_turn();
        let (send, log) = mock(usize::MAX, None);
        let spent_before = drop_counters::count(DropReason::RelayAttemptsSpent);
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, 4, t0);
        d.offer(&item(1), vec![(peer(1), ())], t0);
        let mut now = t0;
        for _ in 0..10 {
            settle().await;
            now += RETRY_DELAY;
            d.pump(now);
        }
        settle().await;
        d.pump(now);
        assert_eq!(log.lock().unwrap().len(), MAX_ATTEMPTS as usize);
        assert!(d.retries.is_empty());
        assert_eq!(d.lost, 1);
        assert_eq!(drop_counters::count(DropReason::RelayAttemptsSpent) - spent_before, 1, "the give-up was counted under its reason");
        assert_eq!(d.ledger.sent_to(peer(1).as_bytes()), 0, "the ledger forgot the peer");
        // A later announcement tries again.
        d.offer(&item(1), vec![(peer(1), ())], now);
        settle().await;
        assert_eq!(log.lock().unwrap().len(), MAX_ATTEMPTS as usize + 1);
    }

    #[tokio::test]
    async fn a_send_that_fails_once_is_delivered_by_the_retry_and_never_repeated() {
        let _turn = crate::drop_counters::counter_turn();
        let (send, log) = mock(1, None);
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, 4, t0);
        d.offer(&item(1), vec![(peer(1), ()), (peer(2), ())], t0);
        settle().await;
        let mut now = t0;
        for _ in 0..6 {
            now += RETRY_DELAY;
            d.pump(now);
            settle().await;
        }
        // Two first sends (one failed) plus exactly one retry; the successful peer was sent once.
        let calls = log.lock().unwrap().clone();
        assert_eq!(calls.len(), 3);
        let to_each = |n: u8| calls.iter().filter(|c| c.0 == peer(n).as_bytes()).count();
        assert_eq!(to_each(1) + to_each(2), 3);
        assert!(to_each(1) >= 1 && to_each(2) >= 1);
        assert_eq!(d.lost, 0);
        // The item is never sent back to its source peer.
        let mut it = item(9);
        it.from_peer = Some(peer(1).as_bytes().to_vec());
        d.offer(&it, vec![(peer(1), ())], now);
        settle().await;
        assert_eq!(log.lock().unwrap().len(), 3);
    }

    #[tokio::test]
    async fn the_retry_queue_is_bounded_under_a_burst() {
        let _turn = crate::drop_counters::counter_turn();
        let gate = Arc::new(Notify::new());
        let (send, _log) = mock(0, Some(gate));
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, 1, t0);
        for n in 0..=255u8 {
            for k in 0..4u8 {
                let it = RelayItem { kind: 1, wire: vec![n, k, 0, 0], from_peer: None };
                d.offer(&it, vec![(peer(1), ())], t0);
            }
        }
        assert_eq!(d.retries.len(), RETRY_CAP);
        assert_eq!(d.lost as usize, 1024 - 1 - RETRY_CAP);
        // The window ends: everything pending is dropped, nothing lingers.
        d.pump(t0 + RETRY_WINDOW + RETRY_DELAY);
        assert!(d.retries.is_empty());
    }

    /// A sender where `dead`'s sends hang until `release` is notified, then fail as a timeout; every other peer answers at once.
    fn dead_peer_mock(dead: NodeId, release: Arc<Notify>) -> (SendFn<()>, Log) {
        let log: Log = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        let f: SendFn<()> = Arc::new(move |_c, p, i| {
            let l = l.clone();
            let release = release.clone();
            let is_dead = p == dead;
            Box::pin(async move {
                l.lock().unwrap().push((p.as_bytes().to_vec(), i.id()));
                if is_dead {
                    release.notified().await;
                    return Err("the send timed out".to_string());
                }
                Ok(())
            })
        });
        (f, log)
    }

    #[tokio::test]
    async fn a_dead_peer_holds_at_most_its_cap_and_never_starves_the_others() {
        let _turn = crate::drop_counters::counter_turn();
        let release = Arc::new(Notify::new());
        let (send, log) = dead_peer_mock(peer(1), release.clone());
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, t0);
        let peers = || vec![(peer(1), ()), (peer(2), ()), (peer(3), ())];
        // 40 items offered one round apart (well past 1.6 a second for 10 s): the dead peer never answers.
        let mut now = t0;
        for n in 0..40u8 {
            d.offer(&item(n), peers(), now);
            settle().await;
            now += RETRY_DELAY;
            d.pump(now);
            settle().await;
            assert!(d.in_flight_to(&peer(1)) <= MAX_IN_FLIGHT_PER_PEER);
        }
        let count = |p: u8| log.lock().unwrap().iter().filter(|c| c.0 == peer(p).as_bytes()).count();
        // Every other peer got every item, at the offer rate, exactly once.
        assert_eq!(count(2), 40);
        assert_eq!(count(3), 40);
        // The dead peer was offered only its cap; the rest wait as retries, not dropped and not sent.
        assert_eq!(count(1), MAX_IN_FLIGHT_PER_PEER);
        assert_eq!(d.in_flight_to(&peer(1)), MAX_IN_FLIGHT_PER_PEER);
        // Its sends time out: the cap frees, and its waiting retries take the slots again (still at most the cap).
        release.notify_waiters();
        settle().await;
        assert_eq!(d.in_flight_to(&peer(1)), 0);
        now += RETRY_DELAY;
        d.pump(now);
        settle().await;
        assert_eq!(d.in_flight_to(&peer(1)), MAX_IN_FLIGHT_PER_PEER);
        assert_eq!(count(1), 2 * MAX_IN_FLIGHT_PER_PEER);
        // And past the retry window everything for the dead peer is given up and forgotten; nothing lingers.
        release.notify_waiters();
        settle().await;
        d.pump(now + RETRY_WINDOW + RETRY_DELAY);
        settle().await;
        release.notify_waiters();
        settle().await;
        d.pump(now + RETRY_WINDOW * 2);
        settle().await;
        assert!(d.retries.is_empty());
        assert_eq!(d.in_flight_to(&peer(1)), 0);
        assert_eq!(count(2), 40);
    }

    /// Story 16.29, R2 (D-823): ONE peer that never answers holds at most `MAX_IN_FLIGHT_PER_PEER` permits, and every honest peer is served within `RETRY_WINDOW`:
    /// nine peers, one staller, 4 items a second for 60 s of dispatcher time (the clock is the `now` handed in, so no real time passes).
    #[tokio::test]
    async fn time_budget_r2_a_staller_never_starves_the_honest_peers() {
        let _turn = crate::drop_counters::counter_turn();
        let release = Arc::new(Notify::new());
        let (send, log) = dead_peer_mock(peer(1), release.clone());
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, t0);
        let peers = || (1..=9u8).map(|n| (peer(n), ())).collect::<Vec<_>>();
        let tick = Duration::from_millis(250);
        let mut now = t0;
        let mut offered = 0usize;
        for step in 0..240u32 {
            // 4 items a second = one every tick.
            offered += 1;
            d.offer(&item(step as u8), peers(), now);
            settle().await;
            // Every honest peer is served at the offer, so inside `RETRY_WINDOW` by construction.
            let honest_served = |p: u8| log.lock().unwrap().iter().filter(|c| c.0 == peer(p).as_bytes()).count();
            for p in 2..=9u8 {
                assert_eq!(honest_served(p), offered, "peer {p} was not served item {step} at its offer");
            }
            assert!(d.in_flight_to(&peer(1)) <= MAX_IN_FLIGHT_PER_PEER, "the staller holds more than its cap");
            now += tick;
            d.pump(now);
            settle().await;
        }
        println!("R2: 240 items to 9 peers over 60 s; the staller held {} of {} permits at the end; every honest peer was served at the offer (limit RETRY_WINDOW {:?})", d.in_flight_to(&peer(1)), MAX_CONCURRENT_SENDS, RETRY_WINDOW);
        assert_eq!(d.in_flight_to(&peer(1)), MAX_IN_FLIGHT_PER_PEER);
        assert!(MAX_CONCURRENT_SENDS - MAX_IN_FLIGHT_PER_PEER >= 8, "the permits left to the honest peers must cover their sends");
        release.notify_waiters();
    }

    // ---- Story 16.36 (D-823): B3, the relay send permits, with the honest control in the same function ----------------------------------------

    /// One run of the rate-based case on tokio's paused clock: nine peers, the first `dead` of which never answer (a send hangs until its `SEND_DEADLINE`, then
    /// times out), 4 items a second for 60 s, then the retries are left to run out. Returns `(pairs never delivered, the longest delay of a delivered
    /// pair, honest pairs offered)`; a pair is (item, honest peer), delivered when its send STARTS (an honest peer answers at once).
    async fn b3_run(dead: u8) -> (usize, Duration, usize) {
        assert!(dead < 9, "at least one honest peer is needed");
        let delivered: Arc<Mutex<HashMap<(u16, u8), Instant>>> = Arc::new(Mutex::new(HashMap::new()));
        let log = delivered.clone();
        let send: SendFn<()> = Arc::new(move |_c, p, i| {
            let log = log.clone();
            let n = p.as_bytes()[0];
            Box::pin(async move {
                if n <= dead {
                    time::sleep(SEND_DEADLINE).await;
                    return Err("the send timed out".to_string());
                }
                let id = u16::from_be_bytes([i.wire[0], i.wire[1]]);
                log.lock().unwrap().entry((id, n)).or_insert_with(Instant::now);
                Ok(())
            })
        });
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, t0);
        let peers = || (1..=9u8).map(|n| (peer(n), ())).collect::<Vec<_>>();
        let tick = Duration::from_millis(250); // 4 items a second
        let steps = 240u32; // 60 s
        let mut offered_at = Vec::new();
        for step in 0..steps {
            let it = RelayItem { kind: 1, wire: vec![(step >> 8) as u8, step as u8, 7, 7], from_peer: None };
            offered_at.push(Instant::now());
            d.offer(&it, peers(), Instant::now());
            settle().await;
            time::advance(tick).await;
            d.pump(Instant::now());
            settle().await;
        }
        // Let every retry run out (a retry lives at most `RETRY_WINDOW`; a stalled send at most `SEND_DEADLINE` more).
        for _ in 0..((RETRY_WINDOW + SEND_DEADLINE * 2).as_millis() / tick.as_millis()) as u32 {
            time::advance(tick).await;
            d.pump(Instant::now());
            settle().await;
        }
        let log = delivered.lock().unwrap();
        let (mut missing, mut longest, mut pairs) = (0usize, Duration::ZERO, 0usize);
        for (step, at) in offered_at.iter().enumerate() {
            for n in (dead + 1)..=9u8 {
                pairs += 1;
                match log.get(&(step as u16, n)) {
                    Some(when) => longest = longest.max(when.duration_since(*at)),
                    None => missing += 1,
                }
            }
        }
        (missing, longest, pairs)
    }

    /// B3. Bound (derived): every (item, honest peer) pair is delivered within `RETRY_WINDOW` of its offer, as long as the dead peers cannot hold every
    /// permit: `dead x MAX_IN_FLIGHT_PER_PEER < MAX_CONCURRENT_SENDS`, i.e. up to `MAX_CONCURRENT_SENDS / MAX_IN_FLIGHT_PER_PEER - 1` = 3 of the 9.
    /// Control: no dead peer. At the limit (4 dead peers x 4 = all 16 permits) starvation is possible by construction: that case is MEASURED and printed, and
    /// is the stated accepted limit (it takes four peers that all stall, at once, to hold every permit; trigger: the public testnet's peer count and
    /// stall rate, Story 4.8 / 16.17).
    #[tokio::test(start_paused = true)]
    async fn story_16_36_b3_dead_peers_below_the_permit_arithmetic_never_starve_the_honest_ones() {
        let _turn = crate::drop_counters::counter_turn();
        let limit = (MAX_CONCURRENT_SENDS / MAX_IN_FLIGHT_PER_PEER) as u8;
        let (missing, longest, pairs) = b3_run(0).await;
        assert_eq!((missing, pairs), (0, 240 * 9), "control: every pair delivered");
        assert!(longest <= RETRY_WINDOW, "control: longest delay {longest:?}");
        // The scenario of the ruling: one, two and three of the nine never answer. Its arithmetic is asserted last, so a changed cap fails by name too.
        for dead in 1..=3u8 {
            let (missing, longest, pairs) = b3_run(dead).await;
            println!("16.36 B3: {dead} dead of 9: {missing} of {pairs} honest pairs undelivered, longest delay {longest:?} (bound RETRY_WINDOW {RETRY_WINDOW:?})");
            assert_eq!(missing, 0, "{dead} dead peers: {missing} of {pairs} honest (item, peer) pairs were never delivered");
            assert!(longest <= RETRY_WINDOW, "{dead} dead peers: the longest honest delay was {longest:?}, the bound is {RETRY_WINDOW:?}");
        }
        assert!(3 * MAX_IN_FLIGHT_PER_PEER < MAX_CONCURRENT_SENDS, "three dead peers must not be able to hold every permit: 3 x {MAX_IN_FLIGHT_PER_PEER} of {MAX_CONCURRENT_SENDS}");
        for dead in limit..limit + 2 {
            let (missing, longest, pairs) = b3_run(dead).await;
            println!("16.36 B3 (accepted limit, not asserted): {dead} dead of 9: {missing} of {pairs} honest pairs undelivered, longest delay {longest:?}");
        }
    }

    // ---- Story 16.30 (D-823): one counter a reason, each driven down its own path; the bounds come from the constants ---------------------------------

    fn drops_now() -> Vec<(DropReason, u64)> {
        DropReason::ALL.iter().filter(|r| r.name().starts_with("relay.")).map(|r| (*r, drop_counters::count(*r))).collect()
    }

    /// Every relay reason's movement since `before`, as `(name, delta)` for the ones that moved.
    fn moved_since(before: &[(DropReason, u64)]) -> Vec<(&'static str, u64)> {
        before.iter().filter_map(|(r, b)| (drop_counters::count(*r) != *b).then(|| (r.name(), drop_counters::count(*r) - b))).collect()
    }

    #[tokio::test]
    async fn story_16_30_a_send_with_no_permit_is_a_deferral_and_no_drop_counter_moves() {
        let _turn = crate::drop_counters::counter_turn();
        let gate = Arc::new(Notify::new());
        let (send, _log) = mock(0, Some(gate));
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, 1, t0);
        d.offer(&item(1), vec![(peer(1), ())], t0);
        settle().await;
        let before = drops_now();
        d.offer(&item(2), vec![(peer(1), ())], t0);
        settle().await;
        assert_eq!(moved_since(&before), vec![("relay.deferred", 1)]);
    }

    #[tokio::test]
    async fn story_16_30_a_retry_that_outlives_its_window_is_counted_as_retry_window() {
        let _turn = crate::drop_counters::counter_turn();
        let gate = Arc::new(Notify::new());
        let (send, _log) = mock(0, Some(gate));
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, 1, t0);
        d.offer(&item(1), vec![(peer(1), ())], t0);
        settle().await;
        d.offer(&item(2), vec![(peer(1), ())], t0);
        let before = drops_now();
        d.pump(t0 + RETRY_WINDOW + RETRY_DELAY);
        assert_eq!(moved_since(&before), vec![("relay.retry_window", 1)]);
    }

    #[tokio::test]
    async fn story_16_30_the_retry_queue_past_its_cap_counts_one_per_evicted_retry() {
        let _turn = crate::drop_counters::counter_turn();
        let gate = Arc::new(Notify::new());
        let (send, _log) = mock(0, Some(gate));
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, 1, t0);
        d.offer(&item(0), vec![(peer(1), ())], t0);
        settle().await;
        let before = drops_now();
        // RETRY_CAP retries fit; the next one evicts exactly one.
        for n in 0..=RETRY_CAP as u32 {
            let it = RelayItem { kind: 1, wire: n.to_be_bytes().to_vec(), from_peer: None };
            d.offer(&it, vec![(peer(1), ())], t0);
        }
        let moved = moved_since(&before);
        assert!(moved.contains(&("relay.retry_queue_full", 1)), "{moved:?}");
        assert_eq!(d.retries.len(), RETRY_CAP);
    }

    #[tokio::test]
    async fn story_16_30_a_send_given_up_after_max_attempts_is_counted_as_attempts_spent() {
        let _turn = crate::drop_counters::counter_turn();
        let (send, _log) = mock(usize::MAX, None);
        let t0 = Instant::now();
        let mut d = Dispatcher::new(send, 4, t0);
        d.offer(&item(1), vec![(peer(1), ())], t0);
        let before = drops_now();
        let mut now = t0;
        for _ in 0..(MAX_ATTEMPTS * 2) {
            settle().await;
            now += RETRY_DELAY;
            d.pump(now);
        }
        assert_eq!(moved_since(&before), vec![("relay.attempts_spent", 1)]);
    }

    #[test]
    fn story_16_30_the_relay_queue_dropping_its_oldest_is_counted() {
        let _turn = crate::drop_counters::counter_turn();
        let q = RelayQueue::with_cap(1);
        q.push(item(1));
        q.push(item(2));
        let before = drop_counters::count(DropReason::RelayQueueFull);
        let mut reported = 0;
        drop_counters::note_queue_drops(DropReason::RelayQueueFull, q.dropped(), &mut reported);
        assert_eq!((drop_counters::count(DropReason::RelayQueueFull) - before, reported), (1, 1));
    }

    #[test]
    fn story_16_30_no_connection_list_is_counted() {
        let _turn = crate::drop_counters::counter_turn();
        let before = drop_counters::count(DropReason::RelayNoConnectionList);
        let r: Result<Vec<()>, String> = Err("the connectivity task is gone".into());
        assert!(drop_counters::list_or_drop(r, DropReason::RelayNoConnectionList, "an admitted item goes unsent").is_none());
        assert_eq!(drop_counters::count(DropReason::RelayNoConnectionList) - before, 1);
    }
}

/// ⭐ **Story 16.34 (D-823, T3): a seeded property fuzzer for the relay's delivery property (DW-1037, Heiko's R2).** A generator of offers (random gaps, random
/// peer sets, items that came from a peer), stalling peers and failing sends, on tokio's paused clock, driving the real `Dispatcher` through its mock sender.
/// TWO ORACLES, both of them read from the node's own constants:
///  1. *One to three stallers* (`dead x MAX_IN_FLIGHT_PER_PEER < MAX_CONCURRENT_SENDS`): every (item, honest peer) pair is delivered within `RETRY_WINDOW`.
///  2. *Flaky peers* (sends that fail or stall at random): every (item, peer) pair is DELIVERED or COUNTED LOST (`give_up`, with its reason), none is neither;
///     delivered + lost == pairs; nothing is left pending or in flight; the sent ledger holds exactly the delivered pairs.
/// A short run is in the ordinary suite; the long run is `#[ignore]` (the night tier; `AGC_PROP_SEED`, `AGC_PROP_CASES`). A failing seed is printed and
/// belongs in the code as a regression case with its fix. On DW-1037's pre-fix relay (no retry) and on a relay with `MAX_IN_FLIGHT_PER_PEER` removed the short
/// run fails by name. `[CANDIDATE]`: a clean run is evidence about the sequences tried, not proof (I-9).
#[cfg(test)]
mod property_fuzz {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn new(seed: u64) -> Self {
            Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03 | 1)
        }

        fn next(&mut self) -> u64 {
            let mut x = self.0;
            x ^= x >> 12;
            x ^= x << 25;
            x ^= x >> 27;
            self.0 = x;
            x.wrapping_mul(0x2545_F491_4F6C_DD1D)
        }

        fn below(&mut self, n: u64) -> u64 {
            self.next() % n.max(1)
        }
    }

    fn env_u64(name: &str, default: u64) -> u64 {
        std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
    }

    fn peer(n: u8) -> NodeId {
        NodeId::try_from(&[n; NodeId::byte_size()][..]).unwrap()
    }

    async fn settle() {
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
    }

    type Delivered = Arc<Mutex<HashMap<(u16, u8), Instant>>>;

    /// Oracle 1. `Err` names the violation.
    async fn staller_case(seed: u64) -> Result<(), String> {
        let mut r = Rng::new(seed);
        let n_peers = 4 + r.below(6) as u8; // 4..=9
        let dead = 1 + r.below(((MAX_CONCURRENT_SENDS / MAX_IN_FLIGHT_PER_PEER) as u64 - 1).min(n_peers as u64 - 1)) as u8; // 1..=3, an honest peer left
        let delivered: Delivered = Arc::new(Mutex::new(HashMap::new()));
        let log = delivered.clone();
        let send: SendFn<()> = Arc::new(move |_c, p, i| {
            let log = log.clone();
            let n = p.as_bytes()[0];
            Box::pin(async move {
                if n <= dead {
                    time::sleep(SEND_DEADLINE).await;
                    return Err("the send timed out".to_string());
                }
                let id = u16::from_be_bytes([i.wire[0], i.wire[1]]);
                log.lock().unwrap().entry((id, n)).or_insert_with(Instant::now);
                Ok(())
            })
        });
        let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, Instant::now());
        let steps = 80 + r.below(240) as u32;
        let mut offered: Vec<(u16, Instant, Vec<u8>)> = Vec::new(); // (item, offered at, the honest peers owed it)
        for step in 0..steps {
            let from = (r.below(8) == 0).then(|| 1 + r.below(n_peers as u64) as u8);
            let it = RelayItem { kind: 1, wire: vec![(step >> 8) as u8, step as u8, 7, 7], from_peer: from.map(|n| peer(n).as_bytes().to_vec()) };
            // The peer set drifts: each peer is connected with probability 7/8 (the staller included).
            let connected: Vec<u8> = (1..=n_peers).filter(|_| r.below(8) != 0).collect();
            let now = Instant::now();
            let owed: Vec<u8> = connected.iter().copied().filter(|n| *n > dead && Some(*n) != from).collect();
            offered.push((step as u16, now, owed));
            d.offer(&it, connected.iter().map(|n| (peer(*n), ())).collect(), now);
            settle().await;
            time::advance(Duration::from_millis(50 + r.below(400))).await;
            d.pump(Instant::now());
            settle().await;
            if d.in_flight_to(&peer(1)) > MAX_IN_FLIGHT_PER_PEER {
                return Err(format!("seed {seed}: a staller holds {} sends in flight, the cap is {MAX_IN_FLIGHT_PER_PEER}", d.in_flight_to(&peer(1))));
            }
        }
        for _ in 0..((RETRY_WINDOW + SEND_DEADLINE * 2).as_millis() / 250) as u32 {
            time::advance(Duration::from_millis(250)).await;
            d.pump(Instant::now());
            settle().await;
        }
        let log = delivered.lock().unwrap();
        for (step, at, owed) in &offered {
            for n in owed {
                match log.get(&(*step, *n)) {
                    None => return Err(format!("seed {seed}: ({n_peers} peers, {dead} stalling) item {step} was never delivered to honest peer {n}: a lost (item, honest peer) pair")),
                    Some(when) if when.duration_since(*at) > RETRY_WINDOW => {
                        return Err(format!("seed {seed}: ({n_peers} peers, {dead} stalling) item {step} reached honest peer {n} after {:?}, the bound is RETRY_WINDOW {RETRY_WINDOW:?}", when.duration_since(*at)))
                    },
                    Some(_) => {},
                }
            }
        }
        Ok(())
    }

    /// Oracle 2. `Err` names the violation.
    async fn flaky_case(seed: u64) -> Result<(), String> {
        let mut r = Rng::new(seed ^ 0xF1A4);
        let n_peers = 2 + r.below(8) as u8;
        let fail_pct = r.below(70);
        let hang_pct = r.below(15);
        let delivered: Delivered = Arc::new(Mutex::new(HashMap::new()));
        let log = delivered.clone();
        let dice = Arc::new(Mutex::new(Rng::new(seed ^ 0xD1CE)));
        let send: SendFn<()> = Arc::new(move |_c, p, i| {
            let (log, dice) = (log.clone(), dice.clone());
            let n = p.as_bytes()[0];
            Box::pin(async move {
                let roll = dice.lock().unwrap().below(100);
                if roll < hang_pct {
                    time::sleep(SEND_DEADLINE).await;
                    return Err("the send timed out".to_string());
                }
                if roll < hang_pct + fail_pct {
                    return Err("boom".to_string());
                }
                let id = u16::from_be_bytes([i.wire[0], i.wire[1]]);
                log.lock().unwrap().entry((id, n)).or_insert_with(Instant::now);
                Ok(())
            })
        });
        let mut d = Dispatcher::new(send, 1 + r.below(MAX_CONCURRENT_SENDS as u64) as usize, Instant::now());
        let steps = 40 + r.below(200) as u32;
        let mut pairs = 0usize;
        let reasons_before: u64 = DropReason::ALL.iter().filter(|x| x.name().starts_with("relay.")).map(|x| drop_counters::count(*x)).sum();
        for step in 0..steps {
            let from = (r.below(8) == 0).then(|| 1 + r.below(n_peers as u64) as u8);
            let it = RelayItem { kind: 1, wire: vec![(step >> 8) as u8, step as u8, 9, 9], from_peer: from.map(|n| peer(n).as_bytes().to_vec()) };
            let now = Instant::now();
            // Every peer is connected for the whole run, so a pair is (item, peer) with the source excluded; each item is offered once.
            pairs += (1..=n_peers).filter(|n| Some(*n) != from).count();
            d.offer(&it, (1..=n_peers).map(|n| (peer(n), ())).collect(), now);
            settle().await;
            time::advance(Duration::from_millis(r.below(600))).await;
            d.pump(Instant::now());
            settle().await;
        }
        for _ in 0..((RETRY_WINDOW + SEND_DEADLINE * 4).as_millis() / 250) as u32 {
            time::advance(Duration::from_millis(250)).await;
            d.pump(Instant::now());
            settle().await;
        }
        let got = delivered.lock().unwrap().len();
        let ctx = format!("seed {seed}: {n_peers} peers, {steps} items, {fail_pct}% fail, {hang_pct}% stall");
        if !d.retries.is_empty() || (1..=n_peers).any(|n| d.in_flight_to(&peer(n)) != 0) {
            return Err(format!("{ctx}: {} retries still pending after the window, or a send still in flight", d.retries.len()));
        }
        if got as u64 + d.lost != pairs as u64 {
            return Err(format!("{ctx}: {pairs} (item, peer) pairs, {got} delivered and {} counted lost: {} are neither delivered nor counted", d.lost, pairs as i64 - got as i64 - d.lost as i64));
        }
        let counted: u64 = DropReason::ALL.iter().filter(|x| x.name().starts_with("relay.")).map(|x| drop_counters::count(*x)).sum::<u64>() - reasons_before;
        if counted < d.lost {
            return Err(format!("{ctx}: {} pairs given up but only {counted} moved a relay drop counter (a loss with no reason)", d.lost));
        }
        let held: usize = (1..=n_peers).map(|n| d.ledger.sent_to(peer(n).as_bytes())).sum();
        if held != got {
            return Err(format!("{ctx}: the sent ledger holds {held} pairs, {got} were delivered"));
        }
        Ok(())
    }

    async fn run_cases(default_cases: u64, default_seed: u64) {
        let (cases, seed0) = (env_u64("AGC_PROP_CASES", default_cases), env_u64("AGC_PROP_SEED", default_seed));
        let mut failures = Vec::new();
        for i in 0..cases {
            let seed = seed0.wrapping_add(i);
            if let Err(e) = staller_case(seed).await {
                failures.push(e);
            }
            if let Err(e) = flaky_case(seed).await {
                failures.push(e);
            }
        }
        assert!(failures.is_empty(), "{} of {} checks failed (first shown; re-run with AGC_PROP_SEED=<seed> AGC_PROP_CASES=1):\n{}", failures.len(), cases * 2, failures[0]);
        println!("relay property fuzzer: {cases} cases from seed {seed0}: every (item, honest peer) pair was delivered or counted lost");
    }

    /// The short run (the ordinary suite): 12 seeds.
    #[tokio::test(start_paused = true)]
    async fn property_fuzz_every_item_peer_pair_is_delivered_or_counted_lost() {
        let _turn = crate::drop_counters::counter_turn();
        run_cases(12, 1).await;
    }

    /// The night tier's long run: `AGC_PROP_CASES` (default 1,000) cases from `AGC_PROP_SEED`.
    #[tokio::test(start_paused = true)]
    #[ignore = "Story 16.34: the night tier's long run (the maintainers' local CI runner (not published))"]
    async fn long_property_fuzz_every_item_peer_pair_is_delivered_or_counted_lost() {
        let _turn = crate::drop_counters::counter_turn();
        run_cases(1_000, 1_000_000).await;
    }
}

/// Story 22.19 (D-836, L23): the relay offers each item to peers in a shuffled order. Written, not run (the no-test window). `[CANDIDATE]`.
#[cfg(test)]
mod story_22_19_shuffle {
    use super::*;

    fn peer(n: u8) -> NodeId {
        NodeId::try_from(&[n; NodeId::byte_size()][..]).unwrap()
    }

    fn item(n: u16) -> RelayItem {
        RelayItem { kind: 1, wire: n.to_be_bytes().to_vec(), from_peer: None }
    }

    /// The order in which `peers` were offered `it` (each send is recorded, in the dispatch order, and held open so a permit stays taken).
    async fn order(seed: u64, it: &RelayItem, n_peers: u8) -> Vec<u8> {
        let log: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        let send: SendFn<()> = Arc::new(move |_c, p, _i| {
            let l = l.clone();
            Box::pin(async move {
                l.lock().unwrap().push(p.as_bytes()[0]);
                Ok(())
            })
        });
        // Enough permits for everyone, so every peer is offered and the order is the dispatch order.
        let mut d = Dispatcher::new(send, 64, Instant::now()).with_seed(seed);
        d.offer(it, (1..=n_peers).map(|n| (peer(n), ())).collect(), Instant::now());
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        let v = log.lock().unwrap().clone();
        v
    }

    #[tokio::test]
    async fn story_22_19_a_seed_repeats_and_two_items_are_offered_in_different_orders() {
        let _turn = crate::drop_counters::counter_turn();
        let a1 = order(7, &item(1), 12).await;
        let a2 = order(7, &item(1), 12).await;
        assert_eq!(a1.len(), 12);
        assert_eq!(a1, a2, "the same seed must repeat the order");
        // Two items through ONE dispatcher draw two permutations.
        let log: Arc<Mutex<Vec<(u16, u8)>>> = Arc::new(Mutex::new(Vec::new()));
        let l = log.clone();
        let send: SendFn<()> = Arc::new(move |_c, p, i| {
            let l = l.clone();
            Box::pin(async move {
                l.lock().unwrap().push((u16::from_be_bytes([i.wire[0], i.wire[1]]), p.as_bytes()[0]));
                Ok(())
            })
        });
        let mut d = Dispatcher::new(send, 64, Instant::now()).with_seed(7);
        let peers = || (1..=12u8).map(|n| (peer(n), ())).collect::<Vec<_>>();
        d.offer(&item(1), peers(), Instant::now());
        d.offer(&item(2), peers(), Instant::now());
        for _ in 0..20 {
            tokio::task::yield_now().await;
        }
        let got = log.lock().unwrap().clone();
        let o1: Vec<u8> = got.iter().filter(|(i, _)| *i == 1).map(|(_, p)| *p).collect();
        let o2: Vec<u8> = got.iter().filter(|(i, _)| *i == 2).map(|(_, p)| *p).collect();
        assert_eq!((o1.len(), o2.len()), (12, 12));
        assert_ne!(o1, o2, "two items were offered in the same order");
        let natural: Vec<u8> = (1..=12).collect();
        assert!(o1 != natural || o2 != natural, "the connection order was kept");
    }

    #[tokio::test]
    async fn story_22_19_every_peer_is_among_the_first_sixteen_over_many_items() {
        let _turn = crate::drop_counters::counter_turn();
        // 40 peers, 16 permits, sends that never finish: only the first 16 of each item's order get a permit.
        let mut seen = std::collections::HashSet::new();
        for k in 0..60u16 {
            let log: Arc<Mutex<Vec<u8>>> = Arc::new(Mutex::new(Vec::new()));
            let l = log.clone();
            let send: SendFn<()> = Arc::new(move |_c, p, _i| {
                let l = l.clone();
                Box::pin(async move {
                    l.lock().unwrap().push(p.as_bytes()[0]);
                    std::future::pending::<()>().await;
                    Ok(())
                })
            });
            // 40 peers x 1 permit each would hit the per-peer cap never; the global 16 is the limit.
            let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, Instant::now()).with_seed(1000 + k as u64);
            d.offer(&item(k), (1..=40u8).map(|n| (peer(n), ())).collect(), Instant::now());
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            let got = log.lock().unwrap().clone();
            assert_eq!(got.len(), MAX_CONCURRENT_SENDS);
            seen.extend(got);
        }
        // The old behaviour (the first 16 in connection order) would leave peers 17..=40 never seen.
        assert_eq!(seen.len(), 40, "some peers never got an early permit: {seen:?}");
    }

    /// The RPC server's per-session lines (for every protocol, the item relay's included) are below `info`: a default log holds no arrival trail.
    #[test]
    fn story_22_19_the_per_session_rpc_line_is_not_emitted_at_info() {
        // `log::Level` orders Error < Warn < Info < Debug: a line at `Debug` is dropped by a logger set to `Info`.
        assert!(tari_comms::protocol::rpc::SESSION_LINE_LEVEL > log::Level::Info);
        assert!(tari_comms::protocol::rpc::SESSION_LINE_LEVEL > log::LevelFilter::Info);
    }
}

/// DW-2404: a peer that answers "busy" has not decided, so it is asked again, under the retry bounds every failed send has.
#[cfg(test)]
mod dw_2404_busy_peer {
    use tari_core::{
        agc_service::item_relay::{OUTCOME_ACCEPTED, OUTCOME_BANNED, OUTCOME_REFUSED},
        base_node::sync::agc_sync::RelaySlots,
    };

    use super::*;

    fn peer(n: u8) -> NodeId {
        NodeId::try_from(&[n; NodeId::byte_size()][..]).unwrap()
    }

    fn item(n: u8) -> RelayItem {
        RelayItem { kind: 1, wire: vec![n; 8], from_peer: None }
    }

    /// Runs the dispatcher on tokio's paused clock until well past the retry window.
    async fn run_out(d: &mut Dispatcher<()>) {
        for _ in 0..((RETRY_WINDOW + SEND_DEADLINE).as_millis() / 50) {
            for _ in 0..20 {
                tokio::task::yield_now().await;
            }
            time::advance(Duration::from_millis(50)).await;
            d.pump(Instant::now());
        }
    }

    /// A peer whose answers are `answers` in turn, then the last one for ever. Returns the send function and the number of sends.
    fn answering(answers: &'static [u32]) -> (SendFn<()>, Arc<Mutex<usize>>) {
        let calls = Arc::new(Mutex::new(0usize));
        let c = calls.clone();
        let send: SendFn<()> = Arc::new(move |_c, _p, _i| {
            let c = c.clone();
            Box::pin(async move {
                let n = {
                    let mut g = c.lock().unwrap();
                    *g += 1;
                    *g - 1
                };
                settled(answers[n.min(answers.len() - 1)])
            })
        });
        (send, calls)
    }

    #[tokio::test(start_paused = true)]
    async fn dw_2404_a_peer_that_answers_busy_is_offered_the_item_again() {
        let _turn = crate::drop_counters::counter_turn();
        let (send, calls) = answering(&[OUTCOME_BUSY, OUTCOME_ACCEPTED]);
        let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, Instant::now());
        d.offer(&item(1), vec![(peer(1), ())], Instant::now());
        run_out(&mut d).await;
        assert_eq!(*calls.lock().unwrap(), 2, "asked again after busy, and not after it accepted");
        assert_eq!(d.lost, 0);
        assert_eq!(d.ledger.sent_to(peer(1).as_bytes()), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn dw_2404_a_peer_that_stays_busy_is_sent_the_item_at_most_max_attempts_times() {
        let _turn = crate::drop_counters::counter_turn();
        let (send, calls) = answering(&[OUTCOME_BUSY]);
        let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, Instant::now());
        d.offer(&item(1), vec![(peer(1), ())], Instant::now());
        run_out(&mut d).await;
        assert_eq!(*calls.lock().unwrap(), MAX_ATTEMPTS as usize);
        assert_eq!(d.lost, 1, "given up and counted");
        assert!(d.retries.is_empty());
        assert_eq!(d.ledger.sent_to(peer(1).as_bytes()), 0, "a later announcement may try again");
    }

    #[tokio::test(start_paused = true)]
    async fn dw_2404_accepted_refused_and_banned_are_final() {
        let _turn = crate::drop_counters::counter_turn();
        for answer in [&[OUTCOME_ACCEPTED], &[OUTCOME_REFUSED], &[OUTCOME_BANNED]] {
            let (send, calls) = answering(answer);
            let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, Instant::now());
            d.offer(&item(1), vec![(peer(1), ())], Instant::now());
            run_out(&mut d).await;
            assert_eq!(*calls.lock().unwrap(), 1, "outcome {}", answer[0]);
        }
    }

    /// Items admitted together and offered to one peer that takes only its relay share at once all reach it. The receiver is the
    /// node's own relay slots, each held for the time an admission takes.
    #[tokio::test(start_paused = true)]
    async fn dw_2404_items_sent_together_past_a_peers_relay_share_all_reach_it() {
        let _turn = crate::drop_counters::counter_turn();
        let slots = Arc::new(RelaySlots::for_relay());
        let taken: Arc<Mutex<std::collections::HashSet<[u8; 32]>>> = Arc::default();
        let (s, t) = (slots.clone(), taken.clone());
        let send: SendFn<()> = Arc::new(move |_c, _p, i| {
            let (s, t) = (s.clone(), t.clone());
            Box::pin(async move {
                let Some(_slot) = s.try_acquire(b"the sender") else { return settled(OUTCOME_BUSY) };
                time::sleep(Duration::from_millis(10)).await;
                t.lock().unwrap().insert(i.id());
                settled(OUTCOME_ACCEPTED)
            })
        });
        let mut d = Dispatcher::new(send, MAX_CONCURRENT_SENDS, Instant::now());
        for n in 0..8u8 {
            d.offer(&item(n), vec![(peer(1), ())], Instant::now());
        }
        run_out(&mut d).await;
        assert_eq!(taken.lock().unwrap().len(), 8, "an item the peer was too busy for never reached it");
        assert_eq!(d.lost, 0);
    }
}
