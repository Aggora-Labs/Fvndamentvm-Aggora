//  Copyright 2020, The Tari Project
//
//  Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
//  following conditions are met:
//
//  1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
//  disclaimer.
//
//  2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
//  following disclaimer in the documentation and/or other materials provided with the distribution.
//
//  3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
//  products derived from this software without specific prior written permission.
//
//  THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
//  INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
//  DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
//  SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
//  SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
//  WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
//  USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

//! # DHT Connectivity Actor
//!
//! Responsible for ensuring DHT network connectivity to a random peer set. This includes joining the
//! network when the node has established some peer connections (e.g to seed peers). It maintains a
//! random peer pool and instructs the comms `ConnectivityManager` to establish those connections. Only peers on a
//! connection this node dialled are in the pool; peers that connected in are served but never pooled. Once a configured
//! percentage of these peers is online, the node is established on the DHT network.
//!
//! The DHT connectivity actor monitors the connectivity state (using `ConnectivityEvent`s) and attempts
//! to maintain connectivity to the network as peers come and go.

#[cfg(test)]
mod test;

mod metrics;
use std::{
    cmp,
    collections::{HashMap, HashSet},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use log::*;
pub use metrics::{MetricsCollector, MetricsCollectorHandle};
use rand::RngExt;
use tari_comms::{
    Minimized,
    PeerConnection,
    PeerConnectionError,
    PeerManager,
    RefKind,
    connection_manager::{PoolAddressGroup, pool_address_group},
    connectivity::{
        ConnectivityError,
        ConnectivityEvent,
        ConnectivityEventRx,
        ConnectivityRequester,
        ConnectivitySelection,
    },
    multiaddr,
    net_address::MultiaddressesWithStats,
    peer_manager::{NodeId, Peer, PeerManagerError},
    types::TransportProtocol,
};
use tari_shutdown::ShutdownSignal;
use thiserror::Error;
use tokio::{
    sync::{broadcast, broadcast::error::RecvError},
    task,
    task::JoinHandle,
    time,
    time::MissedTickBehavior,
};

use crate::{DhtActorError, DhtConfig, DhtRequester, connectivity::metrics::MetricsError, event::DhtEvent};

/// How often the flood counts are checked, at most. More often if the flood-ban timespan is shorter.
const FLOOD_CHECK_INTERVAL: Duration = Duration::from_secs(10);
const LOG_TARGET: &str = "comms::dht::connectivity";

/// How long a peer may sit in the pool with an in-flight dial before we give up on it and free the
/// slot. A dial that neither connects nor reports a failure within this window would otherwise
/// occupy a pool slot indefinitely.
const PENDING_DIAL_GRACE: Duration = Duration::from_secs(60);

/// How many dials to keep in flight per connection still wanted. Dials fail far more often than they
/// succeed, so dialing only the shortfall leaves the pool permanently short of its target.
const DIAL_OVERSUBSCRIBE_FACTOR: usize = 3;

/// Ceiling on in-flight dials, as a multiple of the pool size. Oversubscribing helps only up to the
/// point where the transport itself becomes the bottleneck — Tor in particular starts failing SOCKS
/// requests when flooded — so the dial budget is capped regardless of how far below target we are.
const MAX_IN_FLIGHT_POOL_MULTIPLE: usize = 2;

/// How long a peer is excluded from selection after its first failed dial. Doubles per consecutive
/// failure up to [`DIAL_BACKOFF_MAX`].
const DIAL_BACKOFF_BASE: Duration = Duration::from_secs(30);

/// Ceiling on the per-peer dial backoff. This also bounds the worst case where *every* known peer is
/// unreachable: the pool then dials nothing until the earliest backoff expires, which is the correct
/// response — those dials were failing anyway — but should not be open-ended.
const DIAL_BACKOFF_MAX: Duration = Duration::from_secs(10 * 60);

/// Hard cap on the number of peers we track backoff state for. Every tracked peer becomes one more
/// `node_id != ?` term in the candidate-selection query, so this is kept well clear of SQLite's bind
/// parameter limit and of making that query expensive. When the cap is hit the entries that expire
/// soonest are dropped, which at worst lets those peers become eligible again early.
const MAX_DIAL_BACKOFF_ENTRIES: usize = 500;

/// Story 18.9: how many times one pool fill asks the peer table again after a batch was cut by the per-address-group
/// cap, and how many times `n` it asks for each time. The table is sampled at random, so a table dominated by one
/// group is asked for more than is needed; if the other groups still cannot be found the pool stays short and the
/// next tick (every few seconds while short) tries again. Local policy.
const MAX_GROUP_FETCH_ROUNDS: usize = 8;
const GROUP_FETCH_OVERSAMPLE: usize = 4;

/// How long the connection of a peer that rotation took out of the pool may stay open because it is in use. Longer than
/// any one request may take, so that the work on it can end. Without a limit a peer could keep a connection this node
/// dialled for as long as it kept asking for something. A strong handle is this node's own work and is never cut.
const ROTATED_OUT_GRACE: Duration = Duration::from_secs(10 * 60);

/// Story 20.15a: the most anchors one start dials first (the node keeps at most four; a larger list in the config is cut to this).
const MAX_ANCHOR_DIALS: usize = 4;

/// Story 20.16: the soonest a pinned peer is looked at again for a redial (the tick and every connectivity event ask; a flood of
/// events must not make a flood of lookups).
const PINNED_CHECK_INTERVAL: Duration = Duration::from_secs(1);

/// Story 20.15b: how long a feeler dial may take. A feeler that is not answered by then is a failure of the row: it is marked
/// (three marks make the row droppable) and costs nothing else.
const FEELER_TIMEOUT: Duration = Duration::from_secs(20);

/// Story 20.15b: the feeler dial in flight (there is at most one), so that its connection is hung up on by the feeler's own task
/// and never pooled.
struct Feeler {
    node_id: NodeId,
    started: Instant,
    /// Set by the feeler's task when it has finished
    done: Arc<AtomicBool>,
}

/// Story 20.3: the most peers whose last resolved address group is remembered (see
/// [`DhtConnectivity::dialled_names`]). Past it the oldest are forgotten, which only means such a name is dialled once
/// more before its group is known; the cap on connected peers does not depend on this memory.
const MAX_DIALLED_NAME_HINTS: usize = 500;

/// Story 20.3: where a peer's DNS name led the last time it was dialled.
#[derive(Debug, Clone)]
struct DialledName {
    /// The DNS address that was dialled
    address: multiaddr::Multiaddr,
    group: PoolAddressGroup,
    at: Instant,
}

/// Per-peer dial backoff state.
///
/// Without this, a node whose pool never becomes healthy re-dials the same set of unreachable peers
/// on every refresh cycle, forever. Every one of those failures writes back through
/// `PeerManager::add_or_update_peer`, and that write pressure is what tips the peer database — and
/// with it the comms actors — over.
#[derive(Debug, Clone, Copy)]
struct DialBackoff {
    /// Consecutive failed dials. Reset when the peer connects.
    failures: u32,
    /// The peer is not a dial candidate before this instant.
    retry_after: Instant,
}

impl DialBackoff {
    /// Advance the backoff after another failed dial.
    fn next(previous: Option<Self>) -> Self {
        let failures = previous.map_or(1, |b| b.failures.saturating_add(1));
        // `2^(failures - 1) * base`, saturating rather than wrapping into a short delay.
        let backoff = DIAL_BACKOFF_BASE
            .checked_mul(1u32.checked_shl(failures.saturating_sub(1)).unwrap_or(u32::MAX))
            .unwrap_or(DIAL_BACKOFF_MAX)
            .min(DIAL_BACKOFF_MAX);
        Self {
            failures,
            retry_after: Instant::now().checked_add(backoff).unwrap_or_else(Instant::now),
        }
    }
}

/// Error type for the DHT connectivity actor.
#[derive(Debug, Error)]
pub enum DhtConnectivityError {
    #[error("ConnectivityError: {0}")]
    ConnectivityError(#[from] ConnectivityError),
    #[error("PeerManagerError: {0}")]
    PeerManagerError(#[from] PeerManagerError),
    #[error("Failed to send network Join message: {0}")]
    SendJoinFailed(#[from] DhtActorError),
    #[error("Metrics error: {0}")]
    MetricError(#[from] MetricsError),
    #[error("Peer connection error: {0}")]
    PeerConnectionError(#[from] PeerConnectionError),
}

/// DHT connectivity actor.
pub(crate) struct DhtConnectivity {
    config: Arc<DhtConfig>,
    peer_manager: Arc<PeerManager>,
    connectivity: ConnectivityRequester,
    dht_requester: DhtRequester,
    /// A randomly-selected set of peers managed by this actor.
    random_pool: Vec<NodeId>,
    /// Used to track when the random peer pool was last refreshed
    random_pool_last_refresh: Option<Instant>,
    /// Peers in the pool that have been dialed but have not yet connected or reported a failure,
    /// and when the dial was issued. A pool entry without a connection handle is only meaningful
    /// when paired with this: it distinguishes "still dialing" from "stale slot".
    pending_dials: HashMap<NodeId, Instant>,
    /// Peers whose dials keep failing, and when they may be dialed again. See [`DialBackoff`].
    dial_backoff: HashMap<NodeId, DialBackoff>,
    /// Story 20.3: for a peer dialled on a DNS name, the address group that dial reached. Selection counts the peer in
    /// it, so a name whose group is full is not dialled again and again. The node makes no lookup of its own. An entry
    /// lasts `random_pool_refresh_interval`, so a name that has moved is tried again; each later connection on a name
    /// replaces it (a connection on one of the peer's other addresses leaves it).
    dialled_names: HashMap<NodeId, DialledName>,
    /// Story 20.15b: the feeler dial in flight, if any
    feeler: Option<Feeler>,
    /// Story 20.15b: when the last feeler dial started
    last_feeler: Option<Instant>,
    /// Story 20.16: when each pinned peer was last dialled by [`Self::redial_pinned`]
    pinned_dialled: HashMap<NodeId, Instant>,
    /// Story 20.16: when the pinned peers were last looked at
    pinned_last_check: Option<Instant>,
    /// Holds references to peer connections that should be kept alive
    connection_handles: Vec<PeerConnection>,
    /// Peers that rotation took out of the pool while their connection was in use, and when. The handle stays in
    /// `connection_handles` until the connection is closed: see [`Self::release_connection_handle`].
    rotated_out: HashMap<NodeId, Instant>,
    stats: Stats,
    dht_events: broadcast::Receiver<Arc<DhtEvent>>,
    metrics_collector: MetricsCollectorHandle,
    cooldown_in_effect: Option<Instant>,
    shutdown_signal: ShutdownSignal,
}

impl DhtConnectivity {
    pub fn new(
        config: Arc<DhtConfig>,
        peer_manager: Arc<PeerManager>,
        connectivity: ConnectivityRequester,
        dht_requester: DhtRequester,
        dht_events: broadcast::Receiver<Arc<DhtEvent>>,
        metrics_collector: MetricsCollectorHandle,
        shutdown_signal: ShutdownSignal,
    ) -> Self {
        let pool_size = config.num_neighbouring_nodes.saturating_add(config.num_random_nodes);
        Self {
            random_pool: Vec::with_capacity(pool_size),
            pending_dials: HashMap::with_capacity(pool_size),
            dial_backoff: HashMap::new(),
            dialled_names: HashMap::new(),
            feeler: None,
            last_feeler: None,
            pinned_dialled: HashMap::new(),
            pinned_last_check: None,
            connection_handles: Vec::with_capacity(pool_size),
            rotated_out: HashMap::new(),
            config,
            peer_manager,
            connectivity,
            dht_requester,
            metrics_collector,
            random_pool_last_refresh: None,
            stats: Stats::new(),
            dht_events,
            cooldown_in_effect: None,
            shutdown_signal,
        }
    }

    /// Spawn a DhtConnectivity actor. This will immediately subscribe to the connection manager event stream to
    /// prevent unexpected missed events.
    pub fn spawn(mut self) -> JoinHandle<Result<(), DhtConnectivityError>> {
        // Listen to events as early as possible
        let connectivity_events = self.connectivity.get_event_subscription();
        task::spawn(async move {
            debug!(target: LOG_TARGET, "Waiting for connectivity manager to start");
            if let Err(err) = self.connectivity.wait_started().await {
                error!(target: LOG_TARGET, "Comms connectivity failed to start: {err}");
            }
            match self.run(connectivity_events).await {
                Ok(_) => Ok(()),
                Err(err) => {
                    error!(target: LOG_TARGET, "DhtConnectivity exited with error: {err:?}");
                    Err(err)
                },
            }
        })
    }

    pub async fn run(mut self, mut connectivity_events: ConnectivityEventRx) -> Result<(), DhtConnectivityError> {
        // Initial discovery and refresh sync peers delay period, when a configured connection needs preference,
        // usually needed for the wallet to connect to its own base node first.
        if let Some(delay) = self.config.network_discovery.initial_peer_sync_delay {
            tokio::time::sleep(delay).await;
            debug!(target: LOG_TARGET, "DHT connectivity starting after delayed for {delay:.0?}");
        }
        // Story 20.16: the operator's pinned peers are allow-listed and dialled before anything else
        if let Err(err) = self.start_pinned().await {
            warn!(target: LOG_TARGET, "Could not start the pinned peers ({err}); they are tried again on the next tick");
        }
        // Story 20.15a: the peers that served this node before its last stop are dialled before anything is drawn from the peer table
        if let Err(err) = self.dial_anchors().await {
            warn!(target: LOG_TARGET, "Could not dial the anchor peers first ({err}); filling the pool as usual");
        }
        self.refresh_random_pool().await?;

        let mut ticker = time::interval(self.config.connectivity.update_interval);
        ticker.set_missed_tick_behavior(MissedTickBehavior::Skip);
        // A flood is counted over `flood_ban_timespan`, which is shorter than the pool's tick: checked only on that, a
        // burst followed by silence would be gone from the window before anyone looked (upstream Tari #8322)
        let flood_check_interval = FLOOD_CHECK_INTERVAL.min(self.config.flood_ban_timespan);
        let mut flood_ticker = time::interval(flood_check_interval);
        flood_ticker.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut connectivity_events_closed = false;
        loop {
            tokio::select! {
                result = connectivity_events.recv(), if !connectivity_events_closed => {
                    match result {
                        Ok(event) => {
                            let leaves_pool_alone = self.is_unmanaged_connection_event(&event);
                            if let Err(err) = self.handle_connectivity_event(event).await {
                                error!(target: LOG_TARGET, "Error handling connectivity event: {err:?}");
                            }
                            if let Err(err) = self.redial_pinned(false).await {
                                error!(target: LOG_TARGET, "Error redialling the pinned peers: {err:?}");
                            }
                            if !leaves_pool_alone && self.holds_no_pool_connection() {
                                debug!(target: LOG_TARGET, "No active peer connections detected. Triggering aggressive peer pool refresh.");
                                if let Err(err) = self.refresh_peer_pools(true).await {
                                     error!(target: LOG_TARGET, "Error during aggressive peer pool refresh: {err:?}");
                                }
                            }
                        },
                        Err(RecvError::Lagged(num_missed)) => {
                            if let Err(err) = self.handle_connectivity_events_lagged(num_missed).await {
                                error!(target: LOG_TARGET, "Error resyncing message metrics after missed connectivity events: {err:?}");
                            }
                        },
                        Err(RecvError::Closed) => {
                            warn!(target: LOG_TARGET, "Connectivity event stream closed");
                            connectivity_events_closed = true;
                        },
                    }
               },

               Ok(event) = self.dht_events.recv() => {
                    if let Err(err) = self.handle_dht_event(&event).await {
                        error!(target: LOG_TARGET, "Error handling DHT event: {err:?}");
                    }
               },

               _ = flood_ticker.tick() => {
                    if let Err(err) = self.check_and_ban_flooding_peers().await {
                        error!(target: LOG_TARGET, "Error checking for peer flooding: {err:?}");
                    }
               },

               _ = ticker.tick() => {
                    if let Err(err) = self.redial_pinned(true).await {
                        error!(target: LOG_TARGET, "Error redialling the pinned peers: {err:?}");
                    }
                    if let Err(err) = self.refresh_random_pool_if_required().await {
                        error!(target: LOG_TARGET, "Error refreshing random peer pool: {err:?}");
                    }
                    if let Err(err) = self.maybe_start_feeler().await {
                        error!(target: LOG_TARGET, "Error starting a feeler dial: {err:?}");
                    }
                    self.log_status();
                    if let Err(err) = self.check_minimum_required_tcp_nodes().await {
                        error!(target: LOG_TARGET, "Error checking minimum required TCP nodes: {err:?}");
                    }
               },

               _ = self.shutdown_signal.wait() => {
                    info!(target: LOG_TARGET, "DhtConnectivity shutting down because the shutdown signal was received");
                    break;
               }
            }
        }

        Ok(())
    }

    /// Story 20.1: whether `event` leaves the pool's own connections alone. Such an event must not start the aggressive
    /// refresh that replaces the whole pool, even while the pool holds no connection: a remote peer can cause these at
    /// will. It covers any arrival (unless an inbound connection replaces a held one in a tie break, which loses a
    /// handle), the loss, failed dial or ban of a peer that is neither pooled nor held, and the online and degraded
    /// status events, which count inbound connections. The offline handler asks for that refresh itself. Judged before
    /// the event is handled.
    fn is_unmanaged_connection_event(&self, event: &ConnectivityEvent) -> bool {
        let is_held = |node_id: &NodeId| self.connection_handles.iter().any(|c| c.peer_node_id() == node_id);
        match event {
            ConnectivityEvent::PeerConnected(conn) => !(conn.direction().is_inbound() && is_held(conn.peer_node_id())),
            ConnectivityEvent::PeerDisconnected(node_id, _) |
            ConnectivityEvent::PeerConnectFailed(node_id) |
            ConnectivityEvent::PeerBanned(node_id) => !self.is_pool_peer(node_id) && !is_held(node_id),
            ConnectivityEvent::ConnectivityStateOnline(_) | ConnectivityEvent::ConnectivityStateDegraded(_) => true,
            _ => false,
        }
    }

    /// Missed connectivity events may include disconnects, whose message metrics would then never be cleared. Drop the
    /// metrics of every peer that is not currently connected. The pool is left alone.
    async fn handle_connectivity_events_lagged(&mut self, num_missed: u64) -> Result<(), DhtConnectivityError> {
        warn!(
            target: LOG_TARGET,
            "Missed {num_missed} connectivity event(s). Dropping message metrics for peers that are no longer connected."
        );
        let conns = self.connectivity.get_active_connections().await?;
        let mut connected = HashSet::with_capacity(conns.len());
        for conn in conns {
            connected.insert(conn.peer_node_id().clone());
        }
        self.metrics_collector.retain_only(connected).await?;
        Ok(())
    }

    async fn check_minimum_required_tcp_nodes(&mut self) -> Result<(), DhtConnectivityError> {
        let desired_ratio = self.config.connectivity.minimum_desired_tcpv4_node_ratio;
        if desired_ratio == 0.0 {
            return Ok(());
        }

        let conns = self
            .connectivity
            .select_connections(ConnectivitySelection::all_nodes(vec![]))
            .await?;
        if conns.len() <= 1 {
            return Ok(());
        }

        let num_tcp_nodes = conns
            .iter()
            .filter(|conn| {
                let ip = conn.address().iter().next();
                let tcp = conn.address().iter().nth(2);
                matches!(ip, Some(multiaddr::Protocol::Ip4(_))) && matches!(tcp, Some(multiaddr::Protocol::Tcp(_)))
            })
            .count();

        let current_ratio = num_tcp_nodes as f32 / conns.len() as f32;
        if current_ratio < desired_ratio {
            debug!(
                target: LOG_TARGET,
                "{:.1?}% of this node's {} connections are using TCPv4. This node requires at least {:.1?}% of nodes \
                 to be TCP nodes.",
                (current_ratio * 100.0).round(),
                conns.len(),
                (desired_ratio * 100.0).round(),
            );
        }

        Ok(())
    }

    fn log_status(&self) {
        let pool_size = self
            .config
            .num_neighbouring_nodes
            .saturating_add(self.config.num_random_nodes);
        let (pool_connected, pool_pending) = self
            .random_pool
            .iter()
            .partition::<Vec<_>, _>(|peer| self.connection_handles.iter().any(|c| c.peer_node_id() == *peer));
        // Both numbers below are pool-scoped on purpose, and both are labelled as such. `comms::connectivity`
        // reports `#ConnectedNodes(incl. inbound)` on the same tick, which counts every connected node peer -
        // inbound connections the DHT pool never selected included - so the two targets legitimately disagree
        // and only read as contradictory when one of them does not say what it is counting.
        debug!(
            target: LOG_TARGET,
            "DHT connectivity status: {}peer pool: {}/{} ({} connected, last refreshed {}), pool connection \
             handles held: {}/{}",
            self.cooldown_in_effect
                .map(|ts| format!(
                    "COOLDOWN({:.2?} remaining) ",
                    self.config
                        .connectivity
                        .high_failure_rate_cooldown
                        .saturating_sub(ts.elapsed())
                ))
                .unwrap_or_default(),
            self.random_pool.len(),
            pool_size,
            pool_connected.len(),
            self.random_pool_last_refresh
                .map(|i| format!("{:.0?} ago", i.elapsed()))
                .unwrap_or_else(|| "<never>".to_string()),
            self.connection_handles.len(),
            pool_size,
        );
        if !pool_pending.is_empty() {
            debug!(
                target: LOG_TARGET,
                "Pending connections: {}",
                pool_pending
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
            );
        }
    }

    async fn handle_dht_event(&mut self, event: &DhtEvent) -> Result<(), DhtConnectivityError> {
        #[allow(clippy::single_match)]
        match event {
            DhtEvent::NetworkDiscoveryPeersAdded(info) if info.num_new_peers > 0 => {
                self.refresh_peer_pools(false).await?;
            },
            _ => {},
        }

        Ok(())
    }

    async fn check_and_ban_flooding_peers(&mut self) -> Result<(), DhtConnectivityError> {
        let nodes = self
            .metrics_collector
            .get_message_rates_exceeding(self.config.flood_ban_max_msg_count, self.config.flood_ban_timespan)
            .await?;

        for (peer, mps) in nodes {
            // Counted afresh from here, or the same messages would ban it again on every check
            self.metrics_collector.clear_metrics(peer.clone()).await?;
            warn!(
                target: LOG_TARGET,
                "Banning peer `{peer}` because of flooding. Message rate: {mps:.2}m/s"
            );
            self.connectivity
                .ban_peer_until(
                    peer,
                    self.config.ban_duration_short,
                    format!(
                        "Exceeded maximum message rate. Config: {}/{:#?}. Rate: {:.2} m/s",
                        self.config.flood_ban_max_msg_count, self.config.flood_ban_timespan, mps
                    ),
                )
                .await?;
        }
        // Story 20.17 (E12): a peer that passes on messages signed by others is held to a wider limit than one that sends
        // its own. Derivation: an honest relay's pool has `num_neighbouring_nodes + num_random_nodes` (12) peers, and each
        // of them may itself send as many as the flood limit, so a relay can honestly pass on that many times the limit.
        let relayed_limit = self
            .config
            .flood_ban_max_msg_count
            .saturating_mul(self.config.num_neighbouring_nodes.saturating_add(self.config.num_random_nodes).max(1));
        for peer in self.metrics_collector.get_relayed_exceeding(relayed_limit).await? {
            self.metrics_collector.clear_metrics(peer.clone()).await?;
            warn!(
                target: LOG_TARGET,
                "Banning peer `{peer}` because it passed on more than {relayed_limit} messages signed by others in {:#?}",
                self.config.flood_ban_timespan
            );
            self.connectivity
                .ban_peer_until(
                    peer,
                    self.config.ban_duration_short,
                    format!(
                        "Passed on more than {relayed_limit} messages signed by other peers in {:#?}",
                        self.config.flood_ban_timespan
                    ),
                )
                .await?;
        }
        Ok(())
    }

    async fn refresh_peer_pools(&mut self, refresh_entire_pool: bool) -> Result<(), DhtConnectivityError> {
        info!(
            target: LOG_TARGET,
            "Reinitializing peer pool. (size={}, try_revive_connections {refresh_entire_pool})",
            self.random_pool.len(),
        );

        if refresh_entire_pool {
            let should_refresh = self
                .random_pool_last_refresh
                .map(|instant| instant.elapsed() >= self.config.connectivity.random_pool_refresh_interval)
                .unwrap_or(true);
            if should_refresh {
                self.refresh_entire_pool().await?;
            } else {
                debug!(
                    target: LOG_TARGET,
                    "Attempting to refresh entire pool, but time has not expired yet. Last refresh was {:.0?} ago.",
                    self.random_pool_last_refresh.map(|instant| instant.elapsed()).unwrap_or_default()
                );
            }
        } else {
            self.refresh_random_pool().await?;
        }

        Ok(())
    }

    async fn refresh_entire_pool(&mut self) -> Result<(), DhtConnectivityError> {
        let pool_size = self
            .config
            .num_neighbouring_nodes
            .saturating_add(self.config.num_random_nodes);
        // we have no peers, so we need to get peers, so lets double our chances of dialing twice the number we want, we
        // can close them later on And we only select known healty ones
        debug!(
            target: LOG_TARGET,
            "We have no connections asking for {} nodes",
            pool_size.saturating_mul(2),
        );
        let new_peers = self
            .fetch_random_peers_capped(pool_size.saturating_mul(2), &Vec::new(), true, &[])
            .await?;
        debug!(
            target: LOG_TARGET,
            "Refreshing peer pool (#new = {})",
            new_peers.len(),
        );
        let old_peers = std::mem::take(&mut self.random_pool);
        for peer in &new_peers {
            self.insert_random_peer(peer.clone());
        }
        // Make sure we drop any connection handles that removed from the pool
        for old_peer in &old_peers {
            self.release_connection_handle(old_peer).await?;
        }
        self.dial_multiple_peers(&new_peers).await?;
        self.random_pool_last_refresh = Some(Instant::now());
        Ok(())
    }

    /// Story 20.16 (D-834, N-5): starts the operator's pinned peers (`PeerManager::pinned_peers`, set by the node before comms start).
    /// Each is put on the allow list (so a ban does not reach it, the reaper and `minimize_connections` leave it alone, and the pool
    /// neither draws nor counts it: it is outside the twelve), is unbanned if an earlier run banned it, has its row written to the peer
    /// table, and is dialled. Local policy; no wire format.
    async fn start_pinned(&mut self) -> Result<(), DhtConnectivityError> {
        let pinned = self.peer_manager.pinned_peers();
        if pinned.is_empty() {
            return Ok(());
        }
        info!(
            target: LOG_TARGET,
            "Pinned peers: {} named, connect-only {}",
            pinned.len(),
            if self.peer_manager.is_connect_only() { "ON" } else { "off" }
        );
        for peer in &pinned {
            // One failure must not leave the later peers unprotected: warn and go on (the redial adds the allow list again)
            if let Err(e) = self.connectivity.add_peer_to_allow_list(peer.node_id.clone()).await {
                warn!(target: LOG_TARGET, "Could not allow-list pinned peer {}: {}", peer.node_id, e);
            }
            if let Err(e) = self.peer_manager.unban_peer(&peer.node_id).await {
                warn!(target: LOG_TARGET, "Could not lift a ban on pinned peer {}: {}", peer.node_id, e);
            }
        }
        self.redial_pinned(true).await
    }

    /// Story 20.16: dials every pinned peer that is not connected, is not being dialled and is not backing off. A pinned peer is never given up: a
    /// failed dial backs it off (30 s, doubling to 10 min, like any peer) and the next tick dials it again, for as long as the node runs.
    /// `force` skips the one-second throttle (the tick); events respect it.
    async fn redial_pinned(&mut self, force: bool) -> Result<(), DhtConnectivityError> {
        let pinned = self.peer_manager.pinned_peers();
        if pinned.is_empty() {
            return Ok(());
        }
        if !force && self.pinned_last_check.is_some_and(|at| at.elapsed() < PINNED_CHECK_INTERVAL) {
            return Ok(());
        }
        self.pinned_last_check = Some(Instant::now());
        let now = Instant::now();
        let mut to_dial = Vec::new();
        for peer in pinned {
            let node_id = peer.node_id.clone();
            if self
                .connectivity
                .get_connection(node_id.clone(), RefKind::Weak)
                .await?
                .is_some_and(|c| c.is_connected())
            {
                continue;
            }
            if self.dial_backoff.get(&node_id).is_some_and(|b| b.retry_after > now) {
                continue;
            }
            if self.pinned_dialled.get(&node_id).is_some_and(|at| at.elapsed() < PENDING_DIAL_GRACE) {
                continue;
            }
            // The peer table may have dropped the row (a garbage collection of a peer never reached): the operator's list is the source
            if self.peer_manager.find_by_node_id(&node_id).await?.is_none() {
                self.peer_manager.add_or_update_peer(peer).await?;
            }
            // Idempotent: keeps the allow list and a clean ban row true even if the start-up step failed for this peer
            let _ = self.connectivity.add_peer_to_allow_list(node_id.clone()).await;
            let _ = self.peer_manager.unban_peer(&node_id).await;
            to_dial.push(node_id);
        }
        if to_dial.is_empty() {
            return Ok(());
        }
        debug!(target: LOG_TARGET, "Dialling {} pinned peer(s)", to_dial.len());
        for node_id in &to_dial {
            self.pinned_dialled.insert(node_id.clone(), now);
        }
        if let Err(e) = self.connectivity.request_many_dials(to_dial.clone()).await {
            for node_id in &to_dial {
                self.pinned_dialled.remove(node_id);
            }
            return Err(e.into());
        }
        Ok(())
    }

    /// Story 20.15a (D-834, E14): dials the anchors (`DhtConfig::anchor_peers`) as the first dial of this start, and holds each in the
    /// pool, so the fill that follows counts them against the pool's size and the pool is not left for whoever connects first. Only
    /// peers this node DIALS enter the pool (Story 20.1): an anchor is a dial, never an inbound connection. One the peer table does
    /// not know, or that is banned, is skipped (the table keeps what was learned; a stale address costs one failed dial, which the
    /// ordinary backoff then spaces out). Local policy; no wire format.
    async fn dial_anchors(&mut self) -> Result<(), DhtConnectivityError> {
        if self.config.anchor_peers.is_empty() {
            return Ok(());
        }
        let pool_size = self
            .config
            .num_neighbouring_nodes
            .saturating_add(self.config.num_random_nodes);
        let known = self.peer_manager.get_peers_by_node_ids(&self.config.anchor_peers).await?;
        let mut anchors = Vec::new();
        for node_id in &self.config.anchor_peers {
            if anchors.len() >= pool_size.min(MAX_ANCHOR_DIALS) {
                break;
            }
            if known.iter().any(|p| &p.node_id == node_id && !p.is_banned()) &&
                !anchors.contains(node_id) &&
                !self.peer_manager.connect_only_refuses(node_id)
            {
                anchors.push(node_id.clone());
            }
        }
        info!(
            target: LOG_TARGET,
            "Dialling {} of {} anchor peer(s) first",
            anchors.len(),
            self.config.anchor_peers.len()
        );
        for node_id in &anchors {
            self.insert_random_peer(node_id.clone());
        }
        self.dial_multiple_peers(&anchors).await
    }

    async fn dial_multiple_peers(&mut self, peers_to_dial: &[NodeId]) -> Result<(), DhtConnectivityError> {
        if !peers_to_dial.is_empty() {
            // Record the dial before issuing it: until the peer connects or fails it holds a pool
            // slot with no connection handle, and only this marks it as in flight rather than stale.
            let dialed_at = Instant::now();
            for peer in peers_to_dial {
                self.pending_dials.insert(peer.clone(), dialed_at);
            }
            self.connectivity.request_many_dials(peers_to_dial.to_vec()).await?;
        }

        Ok(())
    }

    async fn refresh_random_pool_if_required(&mut self) -> Result<(), DhtConnectivityError> {
        let pool_size = self
            .config
            .num_neighbouring_nodes
            .saturating_add(self.config.num_random_nodes);
        // Topping the pool back up is cheap (it dials only what is actually missing) and must happen
        // on every tick, otherwise a pool that loses peers stays short until the next refresh
        // interval — hours away. Only the churn is bound to `random_pool_refresh_interval`, and
        // `refresh_random_pool` gates that itself.
        if pool_size > 0 {
            self.refresh_random_pool().await?;
        }

        Ok(())
    }

    #[allow(clippy::too_many_lines)]
    async fn refresh_random_pool(&mut self) -> Result<(), DhtConnectivityError> {
        let pool_size = self
            .config
            .num_neighbouring_nodes
            .saturating_add(self.config.num_random_nodes);

        // Churn deliberately drops healthy peers to explore new ones, so it may only run once per
        // refresh cycle. This function also runs on every `ConnectivityStateOnline` event (every few
        // seconds), where the only goal is to top the pool back up.
        let churn_due = self
            .random_pool_last_refresh
            .map(|instant| instant.elapsed() >= self.config.connectivity.random_pool_refresh_interval)
            .unwrap_or(true);

        // A pool entry only counts as connected when we hold a handle that is actually connected.
        // An entry with no handle at all is either still being dialed or is a stale slot; counting
        // those as connected makes a decaying pool look full, so we dial no replacements and
        // measure the churn floor against peers that do not exist.
        let live_peers = self
            .connection_handles
            .iter()
            .filter(|c| c.is_connected())
            .map(|c| c.peer_node_id().clone())
            .collect::<Vec<_>>();
        let (mut connected, remainder) = self
            .random_pool
            .drain(..)
            .partition::<Vec<_>, _>(|n| live_peers.contains(n));

        // Of the peers we hold no live connection to, keep the ones whose dial is still in flight —
        // dropping those would cancel dials that have not had time to complete. Everything else is a
        // stale slot and is released so it can be replaced below.
        let pending_dials = &self.pending_dials;
        let (pending, mut disconnected_peers) = remainder.into_iter().partition::<Vec<_>, _>(|n| {
            pending_dials
                .get(n)
                .is_some_and(|dialed_at| dialed_at.elapsed() < PENDING_DIAL_GRACE)
        });

        // `pool_size` is a target for *connections*, not for slots, so more may land than we need
        // once dials are oversubscribed below. Release the surplus, keeping strongly held peers
        // (e.g. an in-progress sync) in preference to idle ones.
        if connected.len() > pool_size {
            let strongly_held = self
                .connection_handles
                .iter()
                .filter(|c| c.is_strongly_held())
                .map(|c| c.peer_node_id().clone())
                .collect::<Vec<_>>();
            connected.sort_by_key(|node_id| !strongly_held.contains(node_id));
            disconnected_peers.extend(connected.split_off(pool_size));
        }

        // We add at most `churn_rate`% new peers per refresh (or at least 1), and only start
        // churning healthy peers once the pool has more connected peers than the churn floor.
        let max_churn = cmp::max(pool_size.saturating_mul(self.config.connectivity.churn_rate) / 100, 1);
        let keep_size = pool_size.saturating_sub(max_churn);
        // The pool is only healthy enough to churn/explore once we hold more than the churn floor
        // of connected peers. Below that we are short on peers.
        let is_pool_healthy = connected.len() > keep_size;
        let should_churn = churn_due && is_pool_healthy;

        if should_churn {
            // this is safety counter so we dont loop endlessly here
            let mut disconnect_counter = connected.len() / 2;
            while connected.len() > keep_size && disconnect_counter > 0 {
                disconnect_counter = disconnect_counter.saturating_sub(1);
                // we remove a random peer so as not to keep swapping the same peer each time.
                let mut rng = rand::rng();
                let index = rng.random_range(0..connected.len());
                if self
                    .connection_handles
                    .iter()
                    .any(|c| c.peer_node_id() == connected.get(index).expect("should exist") && c.is_strongly_held())
                {
                    debug!(
                        target: LOG_TARGET,
                        "Skipping disconnect of peer '{}' because it is strongly held",
                        connected.get(index).expect("should exist").short_str()
                    );
                    continue;
                }
                let disconnect_peer = connected.swap_remove(index);
                disconnected_peers.push(disconnect_peer);
            }
        }

        // Peers we hold, are dialing, or have just released are all poor dial candidates: the first
        // two would become duplicate pool entries and the last we dropped on purpose.
        let mut exclude = connected.clone();
        exclude.extend(pending.iter().cloned());
        exclude.extend(disconnected_peers.iter().cloned());

        // Most dials never land — on a Tor-heavy network the large majority fail — so the number in
        // flight is deliberately allowed to exceed the number of connections we still want. Dialing
        // only the shortfall means a shortfall of 24 yields perhaps a handful of connections and the
        // pool sits below target indefinitely. Overshooting is the cheaper mistake: surplus
        // connections are reaped above, a persistent shortfall is not self-correcting.
        let shortfall = pool_size.saturating_sub(connected.len());
        let target_in_flight = cmp::min(
            shortfall.saturating_mul(DIAL_OVERSUBSCRIBE_FACTOR),
            pool_size.saturating_mul(MAX_IN_FLIGHT_POOL_MULTIPLE),
        );
        let needed = target_in_flight.saturating_sub(pending.len());

        info!(
            target: LOG_TARGET,
            "refreshing random peer list, target {pool_size} connections (is_pool_healthy = \
             {is_pool_healthy}, churn_due = {churn_due}, #connected = {}, #pending = {}, #stale = {}, \
             #shortfall = {shortfall}, #target_in_flight = {target_in_flight}, #dialing_now = {needed})",
            connected.len(),
            pending.len(),
            disconnected_peers.len(),
        );
        // When the pool is healthy we can afford to probe/revive arbitrary (possibly never-seen)
        // peers. When we are short on peers we prefer known-good peers (ones we have successfully
        // connected to before) instead of wasting dials on never-seen/dead peers.
        // Story 18.9: what the pool will hold after this refresh, for the per-address-group cap.
        let mut held = connected.clone();
        held.extend(pending.iter().cloned());
        let mut new_peers = if needed == 0 {
            Vec::new()
        } else if should_churn {
            self.fetch_random_peers_capped(needed, &exclude, false, &held).await?
        } else {
            // Prefer known-good peers, but fall back to any peers if we don't have enough known-good
            // ones (e.g. fresh start or after being offline, when every known-good peer may itself be
            // offline). Without this fallback the node could get stuck never dialling anyone and never
            // recover to a healthy state or discover new peers.
            let mut peers = self.fetch_random_peers_capped(needed, &exclude, true, &held).await?;
            if peers.len() < needed {
                let remaining = needed.saturating_sub(peers.len());
                debug!(
                    target: LOG_TARGET,
                    "Only {} known-good peer(s) available, falling back to {remaining} any-status peer(s)",
                    peers.len(),
                );
                let mut exclude_any = exclude.clone();
                exclude_any.extend(peers.clone());
                let mut held_any = held.clone();
                held_any.extend(peers.iter().cloned());
                let extra = self
                    .fetch_random_peers_capped(remaining, &exclude_any, false, &held_any)
                    .await?;
                peers.extend(extra);
            }
            peers
        };
        new_peers.truncate(needed);

        // In-flight dials keep their slot; only connected and pending peers stay in the pool.
        self.random_pool = connected;
        self.random_pool.extend(pending);
        debug!(
            target: LOG_TARGET,
            "Adding new peers to peer pool (#new = {}, #keeping = {})",
            new_peers.len(),
            self.random_pool.len(),
        );
        for peer in &new_peers {
            self.insert_random_peer(peer.clone());
        }
        // Drop any connection handles that were removed from the pool
        for peer_to_disconnect in &disconnected_peers {
            self.pending_dials.remove(peer_to_disconnect);
            self.release_connection_handle(peer_to_disconnect).await?;
        }
        // Clean up any connection handles not in the current pool (e.g. accumulated between refresh cycles)
        let stale_handles: Vec<NodeId> = self
            .connection_handles
            .iter()
            .filter(|c| {
                !self.random_pool.contains(c.peer_node_id()) && c.direction().is_outbound() && !c.is_strongly_held()
            })
            .map(|c| c.peer_node_id().clone())
            .collect();
        for node_id in &stale_handles {
            debug!(
                target: LOG_TARGET,
                "Removing stale connection handle for '{}' (not in current pool)",
                node_id.short_str()
            );
            self.release_connection_handle(node_id).await?;
        }
        let connection_handles = &self.connection_handles;
        self.rotated_out
            .retain(|node_id, _| connection_handles.iter().any(|c| c.peer_node_id() == node_id));
        self.dial_multiple_peers(&new_peers).await?;

        // Forget dials for peers that have since left the pool, or that outlived the grace period
        // without resolving either way.
        let random_pool = &self.random_pool;
        self.pending_dials
            .retain(|node_id, dialed_at| random_pool.contains(node_id) && dialed_at.elapsed() < PENDING_DIAL_GRACE);

        // Only advance the cycle when we actually churned. This function runs on every
        // `ConnectivityStateOnline` event, so stamping it unconditionally would push the deadline
        // out of reach and the exploration churn would never come due. A churn skipped because the
        // pool was unhealthy has not happened, so it stays due and runs once the pool recovers.
        if should_churn {
            self.random_pool_last_refresh = Some(Instant::now());
        }
        Ok(())
    }

    async fn handle_new_peer_connected(&mut self, conn: PeerConnection) -> Result<(), DhtConnectivityError> {
        // The peer is reachable after all, so it starts from a clean slate the next time it fails.
        self.dial_backoff.remove(conn.peer_node_id());
        // Story 20.15b: a feeler's connection is the feeler task's: it promotes the row and hangs up. It is never pooled.
        if self.is_feeler(conn.peer_node_id()) {
            // The feeler's task hangs up an answer it is waiting for. One that arrives after the task gave up (a slow peer) is hung up here
            if self.feeler.as_ref().is_some_and(|f| f.done.load(Ordering::Acquire)) &&
                conn.direction().is_outbound() &&
                !conn.is_strongly_held()
            {
                let mut conn = conn;
                let _ = conn.disconnect(Minimized::Yes, "feeler (late)").await;
            }
            return Ok(());
        }
        if self.config.connectivity.tried_new_tables && conn.direction().is_outbound() {
            self.peer_manager.address_table_dial_answered(conn.peer_node_id());
        }
        if conn.peer_features().is_client() {
            debug!(
                target: LOG_TARGET,
                "Client node '{}' connected",
                conn.peer_node_id().short_str()
            );
            return Ok(());
        }

        if self.is_allow_list_peer(conn.peer_node_id()).await? {
            debug!(
                target: LOG_TARGET,
                "Unmanaged peer '{}' connected",
                conn.peer_node_id()
            );
            return Ok(());
        }

        // Story 20.1: the pool admits a peer only on a connection this node dialled. An inbound peer is served (not
        // disconnected, not refused) and is neither pooled nor held, whatever the pool's size.
        if conn.direction().is_inbound() {
            self.leave_inbound_peer_unpooled(conn.peer_node_id());
            return Ok(());
        }

        self.remember_dialled_name(&conn);

        // Peers currently held by a strong reference (e.g. an in-progress sync) must not be
        // disconnected by pool pruning. The strong-count is shared across all clones of the
        // PeerConnection — including the one delivered to us in this event — so consulting it
        // directly is the source of truth.
        if conn.is_strongly_held() {
            debug!(
                target: LOG_TARGET,
                "Peer '{}' connected — leaving connection alone while a strong handle is held \
                 (strong_count={})",
                conn.peer_node_id(),
                conn.strong_count(),
            );
            return Ok(());
        }

        if self.is_pool_peer(conn.peer_node_id()) {
            // Story 20.3: where a DNS name leads is known only now, and a peer may have been reached on any of its
            // addresses, so the cap is checked again against what the dialer reached.
            if !self.has_room_for_picked_peer(&conn).await? {
                return self.release_pool_peer_over_cap(conn).await;
            }
            debug!(
                target: LOG_TARGET,
                "Added pool peer '{}' to connection handles",
                conn.peer_node_id()
            );
            self.insert_connection_handle(conn).await?;
            return Ok(());
        }

        // From here on the connection is an outbound one that the pool did not pick (the recovery dialer, a sync or
        // discovery dialled it).
        let pool_size = self
            .config
            .num_neighbouring_nodes
            .saturating_add(self.config.num_random_nodes);
        if self.connected_random_pool_peers() < pool_size {
            // Story 20.1: it takes a slot only within the per-address-group cap of Story 18.9, like a picked peer.
            // Over the cap it is left connected and unpooled.
            if !self.has_room_in_address_group(&conn).await? {
                debug!(
                    target: LOG_TARGET,
                    "Peer '{}' connected. Not adding to peer pool: its address group is at the cap.",
                    conn.peer_node_id().short_str()
                );
                return Ok(());
            }
            debug!(
                target: LOG_TARGET,
                "Peer '{}' connected. Adding to peer pool.",
                conn.peer_node_id().short_str()
            );
            self.random_pool.push(conn.peer_node_id().clone());
            self.insert_connection_handle(conn).await?;
            return Ok(());
        }
        debug!(
            target: LOG_TARGET,
            "Peer '{}' connected with direction: {} and is strongly connected: {}, but peer pool is full ({}/{})",
            conn.peer_node_id().short_str(),
            conn.direction(),
            conn.is_strongly_held(),
            self.random_pool.len(),
            pool_size
        );
        // A strong handle may have been taken since the check above; such a connection is left alone.
        if !conn.is_strongly_held() {
            debug!(
                target: LOG_TARGET,
                "Peer '{}' is an outbound connection, disconnecting it. Peer pool is full ({}/{})",
                conn.peer_node_id().short_str(),
                self.random_pool.len(),
                pool_size
            );
            let mut conn = conn;
            if let Err(err) = conn.disconnect(Minimized::Yes, "DhtConnectivity pool full").await {
                debug!(
                target: LOG_TARGET,
                "Failed to disconnect excess peer '{}': {:?}",
                conn.peer_node_id().short_str(),
                err
                );
            }
        }

        Ok(())
    }

    /// Story 20.1: takes a peer that is connected inbound out of the pool, without disconnecting it. This covers a peer
    /// the pool had picked (its slot is freed and the next refresh fills it) and a held outbound connection that the
    /// inbound one replaced in a tie break (the handle is dropped; comms has already closed that connection).
    fn leave_inbound_peer_unpooled(&mut self, node_id: &NodeId) {
        if self.is_pool_peer(node_id) {
            debug!(
                target: LOG_TARGET,
                "Pool peer '{}' is connected inbound. Releasing its pool slot.",
                node_id.short_str()
            );
            self.random_pool.retain(|n| n != node_id);
        }
        self.pending_dials.remove(node_id);
        self.connection_handles.retain(|c| c.peer_node_id() != node_id);
    }

    /// Whether the pool, as it stands (pending dials included), can take the peer of `conn`, which it did not pick,
    /// without breaking the address-group caps.
    async fn has_room_in_address_group(&mut self, conn: &PeerConnection) -> Result<bool, DhtConnectivityError> {
        if self.pool_is_uncapped() {
            return Ok(true);
        }
        let exempt = self.pool_exempt_cidrs();
        let groups = match conn.dialled_endpoint() {
            Some(endpoint) => endpoint.pool_group(&exempt).into_iter().collect(),
            None => self
                .peer_manager
                .get_peers_by_node_ids(std::slice::from_ref(conn.peer_node_id()))
                .await?
                .first()
                .map(|peer| self.claimed_groups(&peer.node_id, &peer.addresses, &exempt))
                .unwrap_or_default(),
        };
        let allow_list = self.peer_allow_list().await?;
        let counts = self
            .address_group_counts(&self.random_pool, &allow_list, &exempt)
            .await?;
        Ok(self.has_room(&groups, &counts))
    }

    /// Story 20.3: whether a pool pick that has just connected keeps its slot, judged on the address the dialer reached
    /// against the connected pool peers. Pending dials are left out: each is judged like this when it connects. A
    /// connection that does not say what was reached (memory transport) was judged on its addresses when it was picked.
    async fn has_room_for_picked_peer(&mut self, conn: &PeerConnection) -> Result<bool, DhtConnectivityError> {
        if self.pool_is_uncapped() {
            return Ok(true);
        }
        let exempt = self.pool_exempt_cidrs();
        let Some(group) = conn.dialled_endpoint().and_then(|e| e.pool_group(&exempt)) else {
            return Ok(true);
        };
        let connected = self
            .random_pool
            .iter()
            .filter(|node_id| *node_id != conn.peer_node_id() && self.live_handle(node_id).is_some())
            .cloned()
            .collect::<Vec<_>>();
        let allow_list = self.peer_allow_list().await?;
        let counts = self.address_group_counts(&connected, &allow_list, &exempt).await?;
        Ok(self.has_room(&HashSet::from([group]), &counts))
    }

    /// Story 20.3: frees the slot of a pool pick that turned out to lead into a full group, and disconnects it (the
    /// pool dialled it) unless something holds it strongly. The next refresh fills the slot.
    async fn release_pool_peer_over_cap(&mut self, conn: PeerConnection) -> Result<(), DhtConnectivityError> {
        debug!(
            target: LOG_TARGET,
            "Pool peer '{}' was reached in an address group that is at its cap. Releasing its pool slot.",
            conn.peer_node_id().short_str()
        );
        self.random_pool.retain(|n| n != conn.peer_node_id());
        self.pending_dials.remove(conn.peer_node_id());
        // An older connection to this peer, if the pool held one, has been replaced by this one
        self.connection_handles
            .retain(|c| c.peer_node_id() != conn.peer_node_id());
        if !conn.is_strongly_held() {
            let mut conn = conn;
            if let Err(err) = conn
                .disconnect(Minimized::Yes, "DhtConnectivity address group full")
                .await
            {
                debug!(
                    target: LOG_TARGET,
                    "Failed to disconnect peer '{}' over the address group cap: {:?}",
                    conn.peer_node_id().short_str(),
                    err
                );
            }
        }
        Ok(())
    }

    /// Story 20.3: remembers (or forgets) the group a DNS name led to on `conn`.
    fn remember_dialled_name(&mut self, conn: &PeerConnection) {
        let Some(endpoint) = conn.dialled_endpoint() else {
            return;
        };
        if !is_dns_address(conn.address()) {
            return;
        }
        let Some(group) = endpoint.pool_group(&self.pool_exempt_cidrs()) else {
            self.dialled_names.remove(conn.peer_node_id());
            return;
        };
        let lifetime = self.config.connectivity.random_pool_refresh_interval;
        self.dialled_names.retain(|_, name| name.at.elapsed() < lifetime);
        if self.dialled_names.len() >= MAX_DIALLED_NAME_HINTS &&
            !self.dialled_names.contains_key(conn.peer_node_id()) &&
            let Some(oldest) = self
                .dialled_names
                .iter()
                .min_by_key(|(_, name)| name.at)
                .map(|(node_id, _)| node_id.clone())
        {
            self.dialled_names.remove(&oldest);
        }
        self.dialled_names.insert(conn.peer_node_id().clone(), DialledName {
            address: conn.address().clone(),
            group,
            at: Instant::now(),
        });
    }

    /// The groups a peer counts in before it is connected: those of every address the dialer would try (not excluded,
    /// and of a transport this node can dial), and the one its DNS name led to when last dialled.
    fn claimed_groups(
        &self,
        node_id: &NodeId,
        addresses: &MultiaddressesWithStats,
        exempt: &[cidr::AnyIpCidr],
    ) -> HashSet<PoolAddressGroup> {
        let transports = self.peer_manager.transport_protocols();
        let lifetime = self.config.connectivity.random_pool_refresh_interval;
        let hint = self
            .dialled_names
            .get(node_id)
            .filter(|name| name.at.elapsed() < lifetime);
        let mut groups = HashSet::new();
        for address in addresses.address_iter() {
            if self.config.excluded_dial_addresses.iter().any(|e| e.contains(address)) ||
                !transports.contains(&TransportProtocol::from(address))
            {
                continue;
            }
            groups.extend(pool_address_group(address, exempt));
            if let Some(hint) = hint.filter(|name| name.address == *address) {
                groups.insert(hint.group);
            }
        }
        groups
    }

    fn live_handle(&self, node_id: &NodeId) -> Option<&PeerConnection> {
        self.connection_handles
            .iter()
            .find(|c| c.peer_node_id() == node_id && c.is_connected())
    }

    /// The cap of `group`; 0 means the group is not capped.
    fn group_cap(&self, group: PoolAddressGroup) -> usize {
        match group {
            PoolAddressGroup::Ip(_) | PoolAddressGroup::ProxiedName => {
                self.config.connectivity.max_pool_peers_per_address_group
            },
            PoolAddressGroup::Onion => {
                // Where nothing but onion can be dialled, there is nothing for onion peers to crowd out
                if self
                    .peer_manager
                    .transport_protocols()
                    .iter()
                    .all(|t| *t == TransportProtocol::Onion)
                {
                    0
                } else {
                    self.config.connectivity.max_pool_onion_peers
                }
            },
        }
    }

    fn pool_is_uncapped(&self) -> bool {
        self.config.connectivity.max_pool_peers_per_address_group == 0 && self.group_cap(PoolAddressGroup::Onion) == 0
    }

    /// Whether one more peer counted in each of `groups` stays within every cap.
    fn has_room(&self, groups: &HashSet<PoolAddressGroup>, counts: &HashMap<PoolAddressGroup, usize>) -> bool {
        groups.iter().all(|group| {
            let cap = self.group_cap(*group);
            cap == 0 || counts.get(group).copied().unwrap_or(0) < cap
        })
    }

    /// How many of `held` each address group has: a connected peer in the group of the address that was reached, any
    /// other in all the groups it claims. The allow list is not counted.
    async fn address_group_counts(
        &self,
        held: &[NodeId],
        allow_list: &[NodeId],
        exempt: &[cidr::AnyIpCidr],
    ) -> Result<HashMap<PoolAddressGroup, usize>, DhtConnectivityError> {
        let mut counts: HashMap<PoolAddressGroup, usize> = HashMap::new();
        let mut not_reached = Vec::new();
        for node_id in held.iter().filter(|n| !allow_list.contains(n)) {
            match self.live_handle(node_id).and_then(PeerConnection::dialled_endpoint) {
                Some(endpoint) => {
                    if let Some(group) = endpoint.pool_group(exempt) {
                        *counts.entry(group).or_insert(0) += 1;
                    }
                },
                None => not_reached.push(node_id.clone()),
            }
        }
        for peer in self.peer_manager.get_peers_by_node_ids(&not_reached).await? {
            for group in self.claimed_groups(&peer.node_id, &peer.addresses, exempt) {
                *counts.entry(group).or_insert(0) += 1;
            }
        }
        Ok(counts)
    }

    async fn pool_peers_with_active_connections(&self) -> Result<Vec<Peer>, DhtConnectivityError> {
        let peer_list = self
            .connection_handles
            .iter()
            .map(|conn| conn.peer_node_id())
            .cloned()
            .collect::<Vec<_>>();
        let peers = self.peer_manager.get_peers_by_node_ids(&peer_list).await?;
        debug!(
            target: LOG_TARGET,
            "minimize_connections: Filtered peers: {}, Handles: {}",
            peers.len(),
            self.connection_handles.len(),
        );
        Ok(peers)
    }

    async fn minimize_connections(&mut self) -> Result<(), DhtConnectivityError> {
        // Retrieve all communication node peers with an active connection status
        let mut peers_by_distance = self.pool_peers_with_active_connections().await?;
        let peer_allow_list = self.peer_allow_list().await?;
        // Connections currently pinned by a strong handle (e.g. an in-progress sync) are
        // identified via the per-connection strong-count rather than an out-of-band list.
        let strongly_held: std::collections::HashSet<NodeId> = self
            .connection_handles
            .iter()
            .filter(|c| c.is_strongly_held())
            .map(|c| c.peer_node_id().clone())
            .collect();
        peers_by_distance.retain(|p| !peer_allow_list.contains(&p.node_id) && !strongly_held.contains(&p.node_id));

        // Remove all above threshold connections
        let threshold = self
            .config
            .num_neighbouring_nodes
            .saturating_add(self.config.num_random_nodes);
        for peer in peers_by_distance.iter_mut().skip(threshold) {
            debug!(
                target: LOG_TARGET,
                "minimize_connections: Disconnecting '{}' because the node is not among the {} managed peers",
                peer.node_id,
                threshold
            );
            self.replace_pool_peer(&peer.node_id).await?;
            self.remove_connection_handle(&peer.node_id).await?;
        }

        Ok(())
    }

    async fn insert_connection_handle(&mut self, conn: PeerConnection) -> Result<(), PeerConnectionError> {
        // Remove any existing connection for this peer
        self.remove_connection_handle(conn.peer_node_id()).await?;
        trace!(target: LOG_TARGET, "Insert new peer connection {conn}" );
        // The dial resolved — the handle is now the source of truth for this peer.
        self.pending_dials.remove(conn.peer_node_id());
        self.connection_handles.push(conn);
        Ok(())
    }

    /// Lets go of a peer that rotation took out of the pool. Its slot is free already, whatever happens here. Its
    /// connection is closed unless it is in use (a strong handle, or a request in progress in either direction):
    /// closing that would cut the work on it. It is then tried again on every refresh, and after [`ROTATED_OUT_GRACE`]
    /// only a strong handle still keeps it open.
    async fn release_connection_handle(&mut self, node_id: &NodeId) -> Result<(), PeerConnectionError> {
        let Some(conn) = self.connection_handles.iter_mut().find(|c| c.peer_node_id() == node_id) else {
            return Ok(());
        };
        let rotated_out_at = *self.rotated_out.entry(node_id.clone()).or_insert_with(Instant::now);
        let may_wait = conn.is_strongly_held() || rotated_out_at.elapsed() < ROTATED_OUT_GRACE;
        if conn.is_connected() && may_wait {
            match conn.disconnect_if_idle(Minimized::No, "DhtConnectivity rotation").await {
                Ok(false) => {
                    debug!(
                        target: LOG_TARGET,
                        "Peer '{}' left the pool. Its connection is in use and is closed later",
                        node_id.short_str()
                    );
                    return Ok(());
                },
                Ok(true) => {},
                Err(err) => {
                    self.forget_connection_handle(node_id);
                    return Err(err);
                },
            }
        }
        // Closes the connection if it is still open
        self.remove_connection_handle(node_id).await
    }

    fn forget_connection_handle(&mut self, node_id: &NodeId) {
        self.connection_handles.retain(|c| c.peer_node_id() != node_id);
        self.rotated_out.remove(node_id);
    }

    /// Whether every connection held here is one that rotation has let go
    fn holds_no_pool_connection(&self) -> bool {
        self.connection_handles
            .iter()
            .all(|c| self.rotated_out.contains_key(c.peer_node_id()))
    }

    async fn remove_connection_handle(&mut self, node_id: &NodeId) -> Result<(), PeerConnectionError> {
        self.rotated_out.remove(node_id);
        if let Some(idx) = self.connection_handles.iter().position(|c| c.peer_node_id() == node_id) {
            let mut conn = self.connection_handles.swap_remove(idx);
            if conn.is_connected() {
                conn.disconnect(Minimized::No, "DhtConnectivty").await?;
            }
            trace!(target: LOG_TARGET, "Removing peer connection {conn}" );
        }
        Ok(())
    }

    async fn handle_connectivity_event(&mut self, event: ConnectivityEvent) -> Result<(), DhtConnectivityError> {
        #[allow(clippy::enum_glob_use)]
        use ConnectivityEvent::*;
        debug!(target: LOG_TARGET, "Connectivity event: {event}");
        match event {
            PeerConnected(conn) => {
                self.handle_new_peer_connected(*conn.clone()).await?;
                trace!(
                    target: LOG_TARGET,
                    "Peer: node_id '{}', allow_list '{}', connected '{}'",
                    conn.peer_node_id(),
                    self.is_allow_list_peer(conn.peer_node_id()).await?,
                    conn.is_connected(),
                );

                if self.config.minimize_connections {
                    self.minimize_connections().await?;
                }
            },
            PeerConnectFailed(node_id) => {
                self.pinned_dialled.remove(&node_id);
                self.connection_handles.retain(|c| *c.peer_node_id() != node_id);
                self.pending_dials.remove(&node_id);
                self.record_dial_failure(&node_id);
                if self.metrics_collector.peer_disconnected(node_id.clone()).await.is_err() {
                    debug!(
                        target: LOG_TARGET,
                        "Failed to record the disconnect of peer `{node_id}`. Metric collector is shut down."
                    );
                };
                if !self.is_pool_peer(&node_id) {
                    debug!(target: LOG_TARGET, "{node_id} is not managed by the DHT. Ignoring");
                    return Ok(());
                }
                self.replace_pool_peer(&node_id).await?;
                self.log_status();
            },
            PeerDisconnected(node_id, _) => {
                debug!(
                    target: LOG_TARGET,
                    "Peer: node_id '{}', allow_list '{}', connected 'false'",
                    node_id,
                    self.is_allow_list_peer(&node_id).await?,
                );
                self.pinned_dialled.remove(&node_id);
                self.connection_handles.retain(|c| *c.peer_node_id() != node_id);
                self.pending_dials.remove(&node_id);
                if self.metrics_collector.peer_disconnected(node_id.clone()).await.is_err() {
                    debug!(
                        target: LOG_TARGET,
                        "Failed to record the disconnect of peer `{node_id}`. Metric collector is shut down."
                    );
                };
                if !self.is_pool_peer(&node_id) {
                    debug!(target: LOG_TARGET, "{node_id} is not managed by the DHT. Ignoring");
                    return Ok(());
                }
                debug!(target: LOG_TARGET, "Pool peer {node_id} disconnected. Replacing with a new peer.");
                self.replace_pool_peer(&node_id).await?;
            },
            ConnectivityStateOnline(n) => {
                self.refresh_peer_pools(false).await?;
                if self.config.auto_join && self.should_send_join() {
                    debug!(
                        target: LOG_TARGET,
                        "Node is online ({n} peer(s) connected). Sending network join message."
                    );
                    self.dht_requester
                        .send_join()
                        .await
                        .map_err(DhtConnectivityError::SendJoinFailed)?;

                    self.stats.mark_join_sent();
                }
            },
            ConnectivityStateOffline => {
                debug!(target: LOG_TARGET, "Node is OFFLINE");
                tokio::time::sleep(Duration::from_secs(15)).await;
                self.refresh_peer_pools(true).await?;
            },
            _ => {},
        }

        Ok(())
    }

    async fn peer_allow_list(&mut self) -> Result<Vec<NodeId>, DhtConnectivityError> {
        Ok(self.connectivity.get_allow_list().await?)
    }

    async fn replace_pool_peer(&mut self, current_peer: &NodeId) -> Result<(), DhtConnectivityError> {
        if self.random_pool.contains(current_peer) {
            let exclude = self.get_pool_peers();

            self.random_pool.retain(|n| n != current_peer);
            self.pending_dials.remove(current_peer);
            self.remove_connection_handle(current_peer).await?;

            debug!(
                target: LOG_TARGET,
                "Peer '{current_peer}' in peer pool is unavailable. Adding a new peer if possible"
            );
            // Reactive backfill after a peer dropped: prefer known-good peers so we don't refill
            // the pool with never-seen/dead peers. Exploration of new peers happens in the periodic
            // `refresh_random_pool` churn instead.
            match self.fetch_random_peers(1, &exclude, true).await?.pop() {
                Some(new_peer) => {
                    self.insert_random_peer(new_peer.clone());
                    self.dial_multiple_peers(&[new_peer]).await?;
                },
                None => {
                    debug!(
                        target: LOG_TARGET,
                        "Unable to fetch new peer to replace disconnected peer '{}' because not enough peers \
                         are known. Pool size is {}.",
                        current_peer,
                        self.random_pool.len()
                    );
                },
            }
        }

        self.log_status();

        Ok(())
    }

    fn insert_random_peer(&mut self, node_id: NodeId) {
        // The pool is a set: a duplicate entry would consume a second slot for a peer that can only
        // ever hold one connection, inflating the pool past its configured size.
        if !self.random_pool.contains(&node_id) {
            self.random_pool.push(node_id);
        }
    }

    async fn is_allow_list_peer(&mut self, node_id: &NodeId) -> Result<bool, DhtConnectivityError> {
        Ok(self.peer_allow_list().await?.contains(node_id))
    }

    fn is_pool_peer(&self, node_id: &NodeId) -> bool {
        self.random_pool.contains(node_id)
    }

    fn connected_random_pool_peers(&self) -> usize {
        self.random_pool
            .iter()
            .filter(|node| {
                self.connection_handles
                    .iter()
                    .any(|c| c.is_connected() && c.peer_node_id() == *node)
            })
            .count()
    }

    fn get_pool_peers(&self) -> Vec<NodeId> {
        self.random_pool.clone()
    }

    /// Record a failed dial and push the peer's next eligible dial time out.
    fn record_dial_failure(&mut self, node_id: &NodeId) {
        if self.config.connectivity.tried_new_tables && self.connection_handles.iter().any(|c| c.is_connected()) {
            // Story 20.15b: the row is marked; three marks in a row make its slot free to a new row. Only while the node holds a live pool
            // connection: in an outage of this node's own network every dial fails, and that must not make every tried row terrible.
            self.peer_manager.address_table_dial_failed(node_id);
        }
        let backoff = DialBackoff::next(self.dial_backoff.get(node_id).copied());
        trace!(
            target: LOG_TARGET,
            "Dial to '{}' failed {} time(s) in a row; excluding it from selection for {:.0?}",
            node_id.short_str(),
            backoff.failures,
            backoff.retry_after.saturating_duration_since(Instant::now()),
        );
        self.dial_backoff.insert(node_id.clone(), backoff);
    }

    /// Drop expired backoff entries and, if the map has grown past its cap, the entries that expire
    /// soonest.
    fn prune_dial_backoff(&mut self) {
        let now = Instant::now();
        self.dial_backoff.retain(|_, backoff| backoff.retry_after > now);
        if self.dial_backoff.len() > MAX_DIAL_BACKOFF_ENTRIES {
            let mut entries = self
                .dial_backoff
                .iter()
                .map(|(node_id, backoff)| (node_id.clone(), backoff.retry_after))
                .collect::<Vec<_>>();
            entries.sort_by_key(|(_, retry_after)| *retry_after);
            let overflow = self.dial_backoff.len().saturating_sub(MAX_DIAL_BACKOFF_ENTRIES);
            for (node_id, _) in entries.into_iter().take(overflow) {
                self.dial_backoff.remove(&node_id);
            }
        }
    }

    /// Story 20.15b: up to `n` candidate peers for the pool: from the tried and new tables when `tried_new_tables` is on, else at
    /// random from every row of the peer database, as before.
    async fn candidate_peers(
        &self,
        n: usize,
        excluded: &[NodeId],
        known_good: bool,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        if self.config.connectivity.tried_new_tables {
            self.peer_manager.pool_candidates(n, excluded, known_good).await
        } else {
            self.peer_manager.random_peers(n, excluded, None, known_good).await
        }
    }

    /// Whether `node_id` is the peer of the latest feeler dial, while its connection can still arrive: until three timeouts after it
    /// started (a slow peer's answer can come after the task gave up)
    fn is_feeler(&self, node_id: &NodeId) -> bool {
        self.feeler
            .as_ref()
            .is_some_and(|f| &f.node_id == node_id && f.started.elapsed() < FEELER_TIMEOUT * 3)
    }

    /// Story 20.15b: starts a feeler dial if one is due: at most one at a time, one every `feeler_interval`, to a row of the new
    /// table that an answer would move to tried (so never to a range whose tried slots are taken), never to a peer that is in
    /// the pool, dialling, connected or backing off. It is a dial this node makes and a row answers; the connection is
    /// the feeler's own and is closed at once. It is never counted against the pool and its failure marks the row, nothing else.
    async fn maybe_start_feeler(&mut self) -> Result<(), DhtConnectivityError> {
        if !self.config.connectivity.tried_new_tables || self.peer_manager.is_connect_only() {
            return Ok(());
        }
        // A finished feeler stays recorded until the next one replaces it, so that its late connection is still recognised
        if let Some(feeler) = &self.feeler &&
            !feeler.done.load(Ordering::Acquire) &&
            feeler.started.elapsed() < FEELER_TIMEOUT * 2
        {
            return Ok(());
        }
        let interval = self.config.connectivity.feeler_interval;
        if self.last_feeler.is_some_and(|at| at.elapsed() < interval) {
            return Ok(());
        }
        self.prune_dial_backoff();
        let mut excluded = self.random_pool.clone();
        excluded.extend(self.pending_dials.keys().cloned());
        excluded.extend(self.dial_backoff.keys().cloned());
        excluded.extend(self.peer_allow_list().await?);
        excluded.extend(
            self.connectivity
                .get_active_connections()
                .await?
                .iter()
                .map(|c| c.peer_node_id().clone()),
        );
        self.last_feeler = Some(Instant::now());
        let Some(peer) = self.peer_manager.feeler_candidate(&excluded).await? else {
            return Ok(());
        };
        let node_id = peer.node_id.clone();
        debug!(target: LOG_TARGET, "Feeler dial to '{}'", node_id.short_str());
        let done = Arc::new(AtomicBool::new(false));
        self.feeler = Some(Feeler {
            node_id: node_id.clone(),
            started: Instant::now(),
            done: done.clone(),
        });
        let connectivity = self.connectivity.clone();
        let peer_manager = self.peer_manager.clone();
        task::spawn(async move {
            match time::timeout(FEELER_TIMEOUT, connectivity.dial_peer(node_id.clone(), RefKind::Weak)).await {
                Ok(Ok(mut conn)) if conn.direction().is_outbound() => {
                    let outcome = peer_manager.feeler_answered(&node_id, conn.address());
                    debug!(target: LOG_TARGET, "Feeler to '{}' answered: {outcome:?}", node_id.short_str());
                    if !conn.is_strongly_held() &&
                        let Err(err) = conn.disconnect(Minimized::Yes, "feeler").await
                    {
                        debug!(target: LOG_TARGET, "Could not hang up the feeler to '{}': {err:?}", node_id.short_str());
                    }
                },
                // An inbound connection that was already there answers nothing this node dialled
                Ok(Ok(_)) => {},
                Ok(Err(_)) | Err(_) => {
                    debug!(target: LOG_TARGET, "Feeler to '{}' failed", node_id.short_str());
                    peer_manager.address_table_dial_failed(&node_id);
                },
            }
            done.store(true, Ordering::Release);
        });
        Ok(())
    }

    /// Picks up to `n` dial candidates for the pool, counting the current pool (`self.random_pool`) against the
    /// per-address-group cap.
    async fn fetch_random_peers(
        &mut self,
        n: usize,
        excluded: &[NodeId],
        known_good: bool,
    ) -> Result<Vec<NodeId>, DhtConnectivityError> {
        let held = self.random_pool.clone();
        self.fetch_random_peers_capped(n, excluded, known_good, &held).await
    }

    /// Picks up to `n` dial candidates within the address-group caps, counting `held` (the peers that stay in the pool)
    /// and the candidates already chosen: at most `max_pool_peers_per_address_group` from one IPv4 /16 or IPv6 /32, and
    /// `max_pool_onion_peers` onion peers. A candidate is taken only if every address the dialer would try for it has
    /// room (`claimed_groups`). A DNS name that has not been dialled has no known address and is judged when it
    /// connects. A peer table that cannot supply enough other groups yields fewer than `n`: a cap is never broken
    /// to fill the pool (Stories 18.9 and 20.3).
    async fn fetch_random_peers_capped(
        &mut self,
        n: usize,
        excluded: &[NodeId],
        known_good: bool,
        held: &[NodeId],
    ) -> Result<Vec<NodeId>, DhtConnectivityError> {
        // Story 20.16: connect-only mode draws nothing for the pool: only the pinned peers are dialled, and they are not the pool's
        if self.peer_manager.is_connect_only() {
            return Ok(Vec::new());
        }
        // Peers that have just failed us are not candidates. Re-dialling them every cycle is both
        // futile and the write load that overwhelms the peer database — every failed dial writes the
        // peer back.
        self.prune_dial_backoff();
        let mut excluded = excluded.to_vec();
        excluded.extend(self.dial_backoff.keys().cloned());
        let allow_list = self.peer_allow_list().await?;
        excluded.extend(allow_list.iter().cloned());
        // Story 20.15b: the peer a feeler is dialling is not a pool candidate
        excluded.extend(self.feeler.as_ref().map(|f| f.node_id.clone()));
        // Story 20.1: a peer that is already connected (inbound, or outbound and left unpooled) is not a candidate. A
        // "dial" to it is answered from the existing connection with no event, so picking it would leave the slot
        // pending until the dial grace runs out.
        excluded.extend(
            self.connectivity
                .get_active_connections()
                .await?
                .iter()
                .map(|c| c.peer_node_id().clone()),
        );
        if self.pool_is_uncapped() {
            let peers = self.candidate_peers(n, &excluded, known_good).await?;
            return Ok(self.log_no_candidates(n, peers));
        }

        let exempt = self.pool_exempt_cidrs();
        let mut counts = self.address_group_counts(held, &allow_list, &exempt).await?;

        let mut chosen: Vec<Peer> = Vec::new();
        'rounds: for _ in 0..MAX_GROUP_FETCH_ROUNDS {
            let want = n.saturating_sub(chosen.len());
            if want == 0 {
                break;
            }
            let batch = self
                .candidate_peers(want.saturating_mul(GROUP_FETCH_OVERSAMPLE), &excluded, known_good)
                .await?;
            if batch.is_empty() {
                break;
            }
            // `random_peers` loads a candidate's external addresses only; the group is read from the same full
            // address list as for the held peers, so one peer is never grouped two ways.
            let batch_ids = batch.iter().map(|p| p.node_id.clone()).collect::<Vec<_>>();
            let full = self.peer_manager.get_peers_by_node_ids(&batch_ids).await?;
            for peer in batch {
                let addresses = full
                    .iter()
                    .find(|f| f.node_id == peer.node_id)
                    .map_or(&peer.addresses, |f| &f.addresses);
                // Whatever the verdict, this peer is not asked for again in this fill: counts only grow, so a
                // refused one stays refused.
                excluded.push(peer.node_id.clone());
                let groups = self.claimed_groups(&peer.node_id, addresses, &exempt);
                if self.has_room(&groups, &counts) {
                    for group in groups {
                        *counts.entry(group).or_insert(0) += 1;
                    }
                    chosen.push(peer);
                }
                if chosen.len() >= n {
                    break 'rounds;
                }
            }
        }
        Ok(self.log_no_candidates(n, chosen))
    }

    fn log_no_candidates(&self, n: usize, peers: Vec<Peer>) -> Vec<NodeId> {
        if peers.is_empty() && n > 0 && !self.dial_backoff.is_empty() {
            debug!(
                target: LOG_TARGET,
                "No dial candidates: {} known peer(s) are in dial backoff. Waiting for one to become eligible \
                 rather than re-dialling peers that never resolve.",
                self.dial_backoff.len()
            );
        }
        peers.into_iter().map(|p| p.node_id).collect()
    }

    fn pool_exempt_cidrs(&self) -> Vec<cidr::AnyIpCidr> {
        self.config
            .pool_group_exempt_cidrs
            .iter()
            .filter_map(|c| match c.parse::<cidr::AnyIpCidr>() {
                Ok(cidr) => Some(cidr),
                Err(err) => {
                    warn!(target: LOG_TARGET, "Ignoring pool_group_exempt_cidrs entry '{c}': {err}");
                    None
                },
            })
            .collect()
    }

    fn should_send_join(&self) -> bool {
        let cooldown = self.config.join_cooldown_interval;
        self.stats
            .join_last_sent_at()
            .map(|at| at.elapsed() > cooldown)
            .unwrap_or(true)
    }
}

fn is_dns_address(address: &multiaddr::Multiaddr) -> bool {
    use multiaddr::Protocol;
    matches!(
        address.iter().next(),
        Some(Protocol::Dns(_) | Protocol::Dns4(_) | Protocol::Dns6(_) | Protocol::Dnsaddr(_))
    )
}

/// Basic connectivity stats. Right now, it is only used to track the last time a join message was sent to prevent the
/// node spamming the network if local connectivity changes.
#[derive(Debug, Default)]
struct Stats {
    join_last_sent_at: Option<Instant>,
}

impl Stats {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn join_last_sent_at(&self) -> Option<Instant> {
        self.join_last_sent_at
    }

    pub fn mark_join_sent(&mut self) {
        self.join_last_sent_at = Some(Instant::now());
    }
}
