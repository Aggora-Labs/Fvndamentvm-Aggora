//  Copyright 2019 The Tari Project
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

use std::{
    collections::{HashMap, HashSet},
    fmt,
    sync::{
        Arc,
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use chrono::NaiveDateTime;
use log::*;
use multiaddr::Multiaddr;

#[cfg(feature = "metrics")]
use crate::peer_manager::metrics;
use crate::{
    connection_manager::ConnectionDirection,
    net_address::{MultiaddressesWithStats, PeerAddressSource},
    peer_manager::{
        NodeId,
        PeerFeatures,
        address_tables::{AddressTables, MAX_ROWS_PER_SYNC, Promotion},
        PeerFlags,
        PeerManagerConfig,
        PeerManagerError,
        ThisPeerIdentity,
        blocking_storage::BlockingPeerStorage,
        database::GarbageCollectionStats,
        peer::Peer,
        peer_id::PeerId,
        peer_storage_sql::PeerStorageSql,
    },
    types::{CommsDatabase, CommsPublicKey, TransportProtocol},
};

const LOG_TARGET: &str = "comms::peer_manager";

/// The PeerManager provides functionality to add, find and delete peers. It wraps synchronous
/// WAL-enabled SQLite database access and provides an async interface to the rest of the code base.
///
/// Every database call is dispatched to tokio's blocking thread pool by [`BlockingPeerStorage`], so
/// a contended peer database can never park a tokio worker thread. See that type's documentation for
/// why that matters.
#[derive(Clone)]
pub struct PeerManager {
    // yo dawg, I heard you like wrappers, so I wrapped your wrapper in a wrapper so you can wrap while you wrap
    peer_storage: BlockingPeerStorage,
    transport_protocols: Vec<TransportProtocol>,
    config: PeerManagerConfig,
    /// In-memory, per-peer generation counter bumped by every `unban_peer`/`unban_all_peers` call (see
    /// `bump_ban_generation`). Shared across every clone of this `PeerManager` via the `Arc`, which is what
    /// makes it visible both to `ConnectivityManagerActor` (which needs it, see `ban_generation`) and to the
    /// unban paths that bypass that actor entirely and call straight into this type
    /// (`applications/minotari_node`'s `ban-peer`/`unban-all-peers` commands, the MCP `ban_peer` tool).
    ///
    /// Exists solely so a caller that must retry a ban write after an initial failure can tell, right before it
    /// writes, whether the ban it is about to (re)persist is still the most recent decision for that peer -
    /// narrowing, not closing, the window in which a deliberate concurrent unban could otherwise be silently
    /// undone by a stale retry succeeding after the fact. See `ConnectivityManagerActor::retry_ban_persistence`.
    ///
    /// Keyed by `NodeId`, which is free for a remote peer to mint, and never explicitly deleted per-entry - so
    /// this is bounded with hysteresis instead, checked opportunistically rather than on a timer so a healthy
    /// node that rarely touches this map pays nothing for it: see `maybe_prune_ban_generations` for exactly what
    /// is guaranteed (a steady-state ceiling around `BAN_GENERATION_PRUNE_TARGET`, not merely
    /// `BAN_GENERATION_PRUNE_THRESHOLD` unbounded growth prevention).
    ban_generations: Arc<Mutex<HashMap<NodeId, BanGenerationEntry>>>,
    /// The last generation value handed out, across all peers. Every new or bumped entry in `ban_generations` takes
    /// the next value, so a value is never reused: a snapshot taken before an entry was pruned can never match the
    /// entry that replaces it (which a per-peer counter restarting at 0 could, and so read an unban as no change).
    last_ban_generation: Arc<AtomicU64>,
    /// Story 20.15b: the tried and new tables the outbound pool draws from (node-local, in memory; see
    /// [`AddressTables`]). Filled from the peer database by [`Self::sync_address_tables`].
    address_tables: Arc<Mutex<AddressTables>>,
    /// Story 20.15b: when the tables were last filled from the database, and the value of `rows_written` then
    address_tables_synced: Arc<Mutex<Option<(Instant, u64)>>>,
    /// Story 20.15b: how many times a row was written, so the tables are filled again only if something was
    rows_written: Arc<AtomicU64>,
    /// Story 20.16: what the operator named, shared by every clone: the pinned peers and the connect-only switch. Empty and off by default.
    operator_policy: Arc<Mutex<OperatorPolicy>>,
}

/// Story 20.16 (D-834, N-5): the most peers an operator may pin. Pinned peers sit outside the pool's twelve and are dialled for ever, so
/// the number is bounded: eight outbound connections are the operator's own choice and cannot starve the pool.
pub const MAX_PINNED_PEERS: usize = 8;

/// Story 20.16: the operator's two settings, node-local, never read off the wire
#[derive(Default)]
struct OperatorPolicy {
    pinned: Vec<Peer>,
    connect_only: bool,
}

/// One entry in `PeerManager::ban_generations`: the generation itself, plus when it was last touched (created
/// or bumped), which is all `maybe_prune_ban_generations` needs to decide whether the entry is stale.
struct BanGenerationEntry {
    generation: u64,
    touched_at: Instant,
}

/// How long a `ban_generations` entry may sit untouched before it is eligible for pruning. Deliberately far
/// longer than any retry could plausibly still be running: `BAN_PERSIST_RETRY_ATTEMPTS` /
/// `BAN_PERSIST_RETRY_MAX_DELAY` (`connectivity/manager.rs`) bound a retry's own lifetime to well under a
/// minute, so an hour of headroom means pruning can never remove an entry a live retry still depends on -
/// abandoning a retry there would (safely) just make it fall back to persisting the ban rather than checking
/// for a superseding unban, not resurrect anything.
const BAN_GENERATION_TTL: Duration = Duration::from_secs(60 * 60);

/// Below this many tracked entries, `maybe_prune_ban_generations` does not bother scanning at all - the whole
/// point of doing this opportunistically rather than on a timer is that a node whose `ban_generations` map
/// stays small (the common case: bans and unbans are both rare, operator- or protocol-violation-driven events)
/// should not pay any sweep cost for it.
///
/// This is a trigger, not a hard cap: creation can outpace `BAN_GENERATION_TTL`-based eviction alone, so a
/// sweep dropping only expired entries could leave the map sitting above this threshold indefinitely, paying a
/// full locked scan on every subsequent call that finds nothing to remove. `BAN_GENERATION_PRUNE_TARGET` is what
/// turns this into hysteresis instead.
const BAN_GENERATION_PRUNE_THRESHOLD: usize = 1024;

/// Where `maybe_prune_ban_generations` brings the map back down to, once a sweep actually runs, if dropping
/// TTL-expired entries alone was not enough. Comfortably below `BAN_GENERATION_PRUNE_THRESHOLD` (roughly half)
/// so a sweep is not immediately re-triggered by the next few insertions - without this gap a map hovering right
/// at the threshold would pay a scan on every single call.
const BAN_GENERATION_PRUNE_TARGET: usize = 512;

/// How long an actor's main loop should be prepared to wait on a peer database lookup before
/// treating it as sheddable.
///
/// `ConnectionManager`, `Dialer` and `ConnectivityManager` all hit the peer database from their
/// single request loop. Even though the query itself now runs on the blocking pool, a caller that
/// awaits it without bound still stops servicing every other request behind it. Anything slower
/// than this is not worth the head-of-line blocking: the dial it was for is already stale.
pub const PEER_LOOKUP_TIMEOUT: Duration = Duration::from_secs(5);

/// `PRAGMA busy_timeout` for the peer database.
///
/// Deliberately far below the shared 60s default. The peer database is written on every dial result,
/// so a dial storm produces a sustained stream of writes against SQLite's single writer. A 60s lock
/// wait means one contended call occupies a thread for a minute — a tokio worker before this was
/// moved to the blocking pool, and a blocking-pool thread after. Neither is affordable, and the
/// answer is never worth waiting a minute for: the dial the query was for is long dead by then.
/// Callers above this shed at [`PEER_LOOKUP_TIMEOUT`] anyway.
///
/// This is scoped to the peer database only. Databases where losing a write is worse than waiting —
/// the wallet in particular — keep the 60s default.
pub const PEER_DATABASE_BUSY_TIMEOUT: Duration = Duration::from_secs(10);

/// Story 20.15b: the tables are filled from the database again after this long if a row was written meanwhile, and
/// sooner if a pool draw comes up short. 30 s is a few times the default pool tick (a tick is 120 s by default, but a
/// connectivity event can fill the pool at any time), and a full load costs one indexed read of at most
/// [`MAX_ROWS_PER_SYNC`] rows.
pub const ADDRESS_TABLES_SYNC_INTERVAL: Duration = Duration::from_secs(30);

/// Story 20.15b: how many times one draw asks again after the rows it was given turned out banned or gone
const MAX_POOL_DRAW_ROUNDS: usize = 3;

impl PeerManager {
    /// Constructs a new PeerManager with the default [`PeerManagerConfig`]
    pub fn new(
        database: CommsDatabase,
        transport_protocols: Vec<TransportProtocol>,
    ) -> Result<PeerManager, PeerManagerError> {
        Self::new_with_config(database, transport_protocols, PeerManagerConfig::default())
    }

    /// Constructs a new PeerManager
    pub fn new_with_config(
        database: CommsDatabase,
        transport_protocols: Vec<TransportProtocol>,
        config: PeerManagerConfig,
    ) -> Result<PeerManager, PeerManagerError> {
        let peer_storage_sql = PeerStorageSql::new_indexed(database)?;

        Ok(Self {
            peer_storage: BlockingPeerStorage::new(peer_storage_sql),
            transport_protocols,
            config,
            ban_generations: Arc::new(Mutex::new(HashMap::new())),
            last_ban_generation: Arc::new(AtomicU64::new(0)),
            address_tables: Arc::new(Mutex::new(AddressTables::new())),
            address_tables_synced: Arc::new(Mutex::new(None)),
            rows_written: Arc::new(AtomicU64::new(0)),
            operator_policy: Arc::new(Mutex::new(OperatorPolicy::default())),
        })
    }

    fn lock_policy(&self) -> std::sync::MutexGuard<'_, OperatorPolicy> {
        self.operator_policy.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Story 20.16: names the peers the operator pins (replacing any earlier list). More than [`MAX_PINNED_PEERS`] is refused and changes
    /// nothing. A pinned peer cannot be banned (see [`Self::ban_peer`]), is dialled and redialled by the DHT connectivity actor, and is
    /// outside the pool's slots. Rows are NOT written here: the caller adds them to the peer table.
    pub fn set_pinned_peers(&self, peers: Vec<Peer>) -> Result<(), String> {
        if peers.len() > MAX_PINNED_PEERS {
            return Err(format!("{} pinned peers named, at most {MAX_PINNED_PEERS} are allowed", peers.len()));
        }
        self.lock_policy().pinned = peers;
        Ok(())
    }

    /// Story 20.16: the pinned peers (empty unless the operator named some)
    pub fn pinned_peers(&self) -> Vec<Peer> {
        self.lock_policy().pinned.clone()
    }

    /// Story 20.16: did the operator pin this peer?
    pub fn is_pinned(&self, node_id: &NodeId) -> bool {
        self.lock_policy().pinned.iter().any(|p| &p.node_id == node_id)
    }

    /// Story 20.16: switches connect-only mode: no outbound to, and no inbound from, anyone but the pinned peers. The caller makes sure the
    /// pinned list is not empty first.
    pub fn set_connect_only(&self, on: bool) {
        self.lock_policy().connect_only = on;
    }

    /// Story 20.16: is connect-only mode on?
    pub fn is_connect_only(&self) -> bool {
        self.lock_policy().connect_only
    }

    /// Story 20.16: does connect-only mode refuse a connection (either direction) with this peer? Never when the mode is off.
    pub fn connect_only_refuses(&self, node_id: &NodeId) -> bool {
        let policy = self.lock_policy();
        policy.connect_only && !policy.pinned.iter().any(|p| &p.node_id == node_id)
    }

    /// Story 20.16: a ban of a pinned peer is not carried out. It is logged at `error` so the operator sees it and decides (unpin or ban by hand).
    fn refuse_pinned_ban(&self, node_id: &NodeId, reason: &str) -> bool {
        if self.is_pinned(node_id) {
            error!(
                target: LOG_TARGET,
                "PINNED PEER {node_id} deserved a ban and was NOT banned (the operator pinned it): {reason}. Check it, and remove it from pinned_peers if it is hostile."
            );
            true
        } else {
            false
        }
    }

    /// Removes peers above [`PeerManagerConfig::max_peer_rows`] that have never been reached, those over their source's
    /// quota first, reached peers and peers without addresses above their own caps, and peers that were soft deleted
    /// more than a day ago. Peers in
    /// `connected` are never removed: a connected peer whose row is gone has its messages dropped and cannot be banned.
    ///
    /// Driven by the connectivity manager, which knows which peers are connected. An address last seen before
    /// `seen_since` no longer counts as reached.
    pub async fn garbage_collect(
        &self,
        connected: Vec<NodeId>,
        seen_since: NaiveDateTime,
    ) -> Result<GarbageCollectionStats, PeerManagerError> {
        let max_peer_rows = self.config.max_peer_rows;
        let stats = self
            .peer_storage
            .call(move |s| s.garbage_collect(max_peer_rows, &connected, seen_since))
            .await?;
        if stats != GarbageCollectionStats::default() {
            info!(
                target: LOG_TARGET,
                "Peer database garbage collection removed {} never-seen peer(s) over the {} row cap, {} seen peer(s), \
                 {} banned peer(s) and {} peer(s) without addresses over their caps and {} soft-deleted peer(s)",
                stats.excess_peers_removed,
                max_peer_rows,
                stats.seen_peers_removed,
                stats.banned_peers_removed,
                stats.address_less_peers_removed,
                stats.soft_deleted_peers_removed
            );
        }
        #[cfg(feature = "metrics")]
        {
            let removed = stats
                .excess_peers_removed
                .saturating_add(stats.seen_peers_removed)
                .saturating_add(stats.banned_peers_removed)
                .saturating_add(stats.address_less_peers_removed)
                .saturating_add(stats.soft_deleted_peers_removed);
            metrics::garbage_collected_peers().inc_by(u64::try_from(removed).unwrap_or(u64::MAX));
            let count = self.count().await;
            #[allow(clippy::cast_possible_wrap)]
            metrics::peer_list_size().set(count as i64);
        }
        Ok(stats)
    }

    /// Get this peer's identity
    pub fn this_peer_identity(&self) -> ThisPeerIdentity {
        self.peer_storage.this_peer_identity()
    }

    /// Get the number of peers in the PeerManager - any error will translate to a size of zero
    pub async fn count(&self) -> usize {
        self.peer_storage.call(|s| Ok(s.count())).await.unwrap_or_default()
    }

    /// Adds a peer to the routing table of the PeerManager if the peer does not already exist. When a peer already
    /// exist, the stored version will be replaced with the newly provided peer.
    pub async fn add_or_update_peer(&self, peer: Peer) -> Result<PeerId, PeerManagerError> {
        let peer_id = self.peer_storage.call(move |s| s.add_or_update_peer(peer)).await?;
        self.note_row_written();
        #[cfg(feature = "metrics")]
        {
            let count = self.count().await;
            #[allow(clippy::cast_possible_wrap)]
            metrics::peer_list_size().set(count as i64);
        }
        Ok(peer_id)
    }

    /// Adds or updates a peer that `source` gave us (see [`peer_source_key`](crate::peer_manager::peer_source_key)),
    /// holding it to that source's quota. See
    /// [`PeerDatabaseSql::add_or_update_peer_from_source`](crate::peer_manager::database::PeerDatabaseSql).
    pub async fn add_or_update_peer_from_source(&self, peer: Peer, source: String) -> Result<PeerId, PeerManagerError> {
        let peer_id = self
            .peer_storage
            .call(move |s| s.add_or_update_peer_from_source(peer, &source))
            .await?;
        self.note_row_written();
        self.update_peer_list_size_metric().await;
        Ok(peer_id)
    }

    /// Adds or updates the peer at the other end of a connection whose source is `source`
    pub async fn add_or_update_connected_peer(
        &self,
        peer: Peer,
        source: String,
    ) -> Result<PeerId, PeerManagerError> {
        let peer_id = self
            .peer_storage
            .call(move |s| s.add_or_update_connected_peer(peer, &source))
            .await?;
        self.note_row_written();
        self.update_peer_list_size_metric().await;
        Ok(peer_id)
    }

    /// The source range of the connection last recorded for `node_id`, or the peer itself for a local address or if
    /// none is recorded. What one source may make this node do is counted against this key.
    pub async fn connection_source(&self, node_id: &NodeId) -> Result<String, PeerManagerError> {
        let node_id = node_id.clone();
        self.peer_storage.call(move |s| s.connection_source(&node_id)).await
    }

    /// Adds or updates a peer that `relayer` sent us in a message, holding it to the quota of the relayer's source
    pub async fn add_or_update_peer_relayed_by(
        &self,
        peer: Peer,
        relayer: &NodeId,
    ) -> Result<PeerId, PeerManagerError> {
        let relayer = relayer.clone();
        let peer_id = self
            .peer_storage
            .call(move |s| s.add_or_update_peer_relayed_by(peer, &relayer))
            .await?;
        self.note_row_written();
        self.update_peer_list_size_metric().await;
        Ok(peer_id)
    }

    /// Adds or updates a peer this node dialled, recording the source of that connection with it in one write
    pub(crate) async fn add_or_update_dialled_peer(
        &self,
        peer: Peer,
        connected_from: String,
    ) -> Result<PeerId, PeerManagerError> {
        let peer_id = self
            .peer_storage
            .call(move |s| s.add_or_update_dialled_peer(peer, &connected_from))
            .await?;
        self.note_row_written();
        self.update_peer_list_size_metric().await;
        Ok(peer_id)
    }

    /// Records what a requested pong showed. Only a pong on a connection this node dialled says anything about an
    /// address: the dialled one is marked seen again, with the pong's latency. A pong on an inbound connection, or from
    /// a peer with no connection, writes nothing, as this node has dialled none of that peer's addresses.
    pub async fn record_liveness_pong(
        &self,
        node_id: &NodeId,
        connection: Option<(ConnectionDirection, Multiaddr)>,
        latency: Option<Duration>,
    ) -> Result<(), PeerManagerError> {
        let Some((ConnectionDirection::Outbound, dialled)) = connection else {
            return Ok(());
        };
        let Some(mut peer) = self.find_by_node_id(node_id).await? else {
            return Ok(());
        };
        if !peer.addresses.contains(&dialled) {
            return Ok(());
        }
        if let Some(latency) = latency {
            peer.addresses.update_latency(&dialled, latency);
        }
        peer.addresses.mark_last_seen_now(&dialled);
        self.add_or_update_peer(peer).await?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) async fn source_columns(&self, node_id: &NodeId) -> (Option<String>, Option<String>) {
        let node_id = node_id.clone();
        self.peer_storage
            .call(move |s| s.source_columns(&node_id))
            .await
            .unwrap()
    }

    async fn update_peer_list_size_metric(&self) {
        #[cfg(feature = "metrics")]
        {
            let count = self.count().await;
            #[allow(clippy::cast_possible_wrap)]
            metrics::peer_list_size().set(count as i64);
        }
    }

    /// The peer with the specified node id will be soft deleted (marked as deleted)
    pub async fn soft_delete_peer(&self, node_id: &NodeId) -> Result<(), PeerManagerError> {
        let node_id = node_id.clone();
        self.peer_storage.call(move |s| s.soft_delete_peer(&node_id)).await?;
        #[cfg(feature = "metrics")]
        {
            let count = self.count().await;
            #[allow(clippy::cast_possible_wrap)]
            metrics::peer_list_size().set(count as i64);
        }
        Ok(())
    }

    /// Get all peers based on a list of their node_ids
    pub async fn get_peers_by_node_ids(&self, node_ids: &[NodeId]) -> Result<Vec<Peer>, PeerManagerError> {
        let node_ids = node_ids.to_vec();
        self.peer_storage
            .call(move |s| s.get_peers_by_node_ids(&node_ids))
            .await
    }

    /// Get all peers based on a list of their node_ids
    pub async fn get_peer_public_keys_by_node_ids(
        &self,
        node_ids: &[NodeId],
    ) -> Result<Vec<CommsPublicKey>, PeerManagerError> {
        let node_ids = node_ids.to_vec();
        self.peer_storage
            .call(move |s| s.get_peer_public_keys_by_node_ids(&node_ids))
            .await
    }

    /// Get all banned peers
    pub async fn get_banned_peers(&self) -> Result<Vec<Peer>, PeerManagerError> {
        self.peer_storage.call(PeerStorageSql::get_banned_peers).await
    }

    /// Find the peer with the provided NodeID
    pub async fn find_by_node_id(&self, node_id: &NodeId) -> Result<Option<Peer>, PeerManagerError> {
        let node_id = node_id.clone();
        self.peer_storage.call(move |s| s.get_peer_by_node_id(&node_id)).await
    }

    /// gets all seed peers
    pub async fn get_seed_peers(&self) -> Result<Vec<Peer>, PeerManagerError> {
        self.peer_storage.call(PeerStorageSql::get_seed_peers).await
    }

    /// Find the peer with the provided PublicKey
    pub async fn find_by_public_key(&self, public_key: &CommsPublicKey) -> Result<Option<Peer>, PeerManagerError> {
        let public_key = public_key.clone();
        self.peer_storage.call(move |s| s.find_by_public_key(&public_key)).await
    }

    /// Find the peer with the provided substring. This currently only compares the given bytes to the NodeId
    pub async fn find_all_starts_with(&self, partial: &[u8]) -> Result<Vec<Peer>, PeerManagerError> {
        let partial = partial.to_vec();
        self.peer_storage.call(move |s| s.find_all_starts_with(&partial)).await
    }

    /// Check if a peer exist using the specified public_key
    pub async fn exists(&self, public_key: &CommsPublicKey) -> Result<bool, PeerManagerError> {
        let public_key = public_key.clone();
        self.peer_storage.call(move |s| s.exists_public_key(&public_key)).await
    }

    /// Check if a peer exist using the specified node_id
    pub async fn exists_node_id(&self, node_id: &NodeId) -> Result<bool, PeerManagerError> {
        let node_id = node_id.clone();
        self.peer_storage.call(move |s| s.exists_node_id(&node_id)).await
    }

    /// Returns all peers
    pub async fn all(&self, features: Option<PeerFeatures>) -> Result<Vec<Peer>, PeerManagerError> {
        self.peer_storage.call(move |s| s.all(features)).await
    }

    /// Get available dial candidates that are communication nodes, not banned, not deleted, reachable
    /// optionally not failed, optionally at random, and not in the excluded node IDs list.
    ///
    /// At most [`PeerManagerConfig::max_candidates_per_netgroup`] addresses are taken from any one network group, less
    /// what `netgroups_taken` says an earlier selection already took from it (keyed by
    /// [`address_netgroup`](crate::net_address::address_netgroup)), so that a caller topping up a first selection does
    /// not get a fresh budget for the same groups. Addresses seen since `seen_since` are taken first.
    pub async fn get_available_dial_candidates(
        &self,
        exclude_node_ids: &[NodeId],
        limit: Option<usize>,
        exclude_failed: bool,
        randomize: bool,
        netgroups_taken: &HashMap<String, usize>,
        seen_since: NaiveDateTime,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        let exclude_node_ids = exclude_node_ids.to_vec();
        let netgroups_taken = netgroups_taken.clone();
        let transport_protocols = self.transport_protocols.clone();
        let max_per_netgroup = self.config.max_candidates_per_netgroup;
        let admit_test_addresses = self.config.admit_test_addresses;
        self.peer_storage
            .call(move |s| {
                s.get_available_dial_candidates(
                    &exclude_node_ids,
                    limit,
                    &transport_protocols,
                    exclude_failed,
                    randomize,
                    max_per_netgroup,
                    &netgroups_taken,
                    seen_since,
                    admit_test_addresses,
                )
            })
            .await
    }

    /// Return "good" peers for syncing
    /// Criteria:
    ///  - Peer is not banned
    ///  - Peer has been seen within a defined time span (1 week)
    ///  - Returns at most `max_n` peers (the caller's configured serve cap); a `max_n` of 0 falls back to the peer
    ///    manager default
    pub async fn discovery_syncing(
        &self,
        n: usize,
        excluded_peers: &[NodeId],
        features: Option<PeerFeatures>,
        external_addresses_only: bool,
        max_n: usize,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        let excluded_peers = excluded_peers.to_vec();
        self.peer_storage
            .call(move |s| s.discovery_syncing(n, &excluded_peers, features, external_addresses_only, max_n))
            .await
    }

    /// Adds or updates a peer and sets the last connection as successful.
    /// If the peer is marked as offline, it will be unmarked.
    pub async fn add_or_update_online_peer(
        &self,
        pubkey: &CommsPublicKey,
        node_id: &NodeId,
        addresses: &[Multiaddr],
        peer_features: &PeerFeatures,
        source: &PeerAddressSource,
    ) -> Result<Peer, PeerManagerError> {
        let pubkey = pubkey.clone();
        let node_id = node_id.clone();
        let addresses = addresses.to_vec();
        let peer_features = *peer_features;
        let source = source.clone();
        self.peer_storage
            .call(move |s| s.add_or_update_online_peer(&pubkey, &node_id, &addresses, &peer_features, &source))
            .await
            .inspect(|_| self.note_row_written())
    }

    /// Get a peer matching the given node ID
    pub async fn direct_identity_node_id(&self, node_id: &NodeId) -> Result<Option<Peer>, PeerManagerError> {
        let node_id = node_id.clone();
        self.peer_storage
            .call(move |s| match s.direct_identity_node_id(&node_id) {
                Ok(peer) => Ok(Some(peer)),
                Err(PeerManagerError::PeerNotFound(_)) | Err(PeerManagerError::BannedPeer) => Ok(None),
                Err(err) => Err(err),
            })
            .await
    }

    /// Get a peer matching the given public key
    pub async fn direct_identity_public_key(
        &self,
        public_key: &CommsPublicKey,
    ) -> Result<Option<Peer>, PeerManagerError> {
        let public_key = public_key.clone();
        self.peer_storage
            .call(move |s| match s.direct_identity_public_key(&public_key) {
                Ok(peer) => Ok(Some(peer)),
                Err(PeerManagerError::PeerNotFound(_)) | Err(PeerManagerError::BannedPeer) => Ok(None),
                Err(err) => Err(err),
            })
            .await
    }

    /// Fetch all peers (except banned ones)
    pub async fn get_not_banned_or_deleted_peers(&self) -> Result<Vec<Peer>, PeerManagerError> {
        self.peer_storage
            .call(PeerStorageSql::get_not_banned_or_deleted_peers)
            .await
    }

    /// The transport protocols this node can dial
    pub fn transport_protocols(&self) -> &[TransportProtocol] {
        &self.transport_protocols
    }

    /// Fetch n random peers that are Communication Nodes and have at least one external address
    pub async fn random_peers(
        &self,
        n: usize,
        excluded: &[NodeId],
        flags: Option<PeerFlags>,
        known_good: bool,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        let excluded = excluded.to_vec();
        let transport_protocols = self.transport_protocols.clone();
        self.peer_storage
            .call(move |s| {
                let mut peers = s.random_peers(n, &excluded, flags, &transport_protocols, known_good)?;
                if known_good && peers.len() < n {
                    // The fallback must also exclude what the first query already returned: a known-good peer
                    // satisfies the relaxed query too, so without this it is selected twice and the caller
                    // dials the same peer more than once while believing it reached `n` distinct peers.
                    let mut excluded = excluded.clone();
                    excluded.extend(peers.iter().map(|peer| peer.node_id.clone()));
                    let mut additional = s.random_peers(
                        n.checked_sub(peers.len()).unwrap_or(1),
                        &excluded,
                        flags,
                        &transport_protocols,
                        false,
                    )?;
                    peers.append(&mut additional);
                }
                Ok(peers)
            })
            .await
    }

    fn note_row_written(&self) {
        self.rows_written.fetch_add(1, Ordering::Relaxed);
    }

    fn lock_tables(&self) -> std::sync::MutexGuard<'_, AddressTables> {
        self.address_tables.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Story 20.15b: fills the tried and new tables from the peer database. Rows already in a table stay where they are, so
    /// rows that arrive later never displace them; rows that left the database are dropped when a draw finds them gone.
    pub async fn sync_address_tables(&self) -> Result<(), PeerManagerError> {
        let written = self.rows_written.load(Ordering::Relaxed);
        let transport_protocols = self.transport_protocols.clone();
        let admit_test_addresses = self.config.admit_test_addresses;
        let rows = self
            .peer_storage
            .call(move |s| s.address_table_rows(MAX_ROWS_PER_SYNC, &transport_protocols, admit_test_addresses))
            .await?;
        self.lock_tables().sync(rows);
        *self.address_tables_synced.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), written));
        Ok(())
    }

    /// Story 20.15b: fills the tables from the database if they never have been (the first load classifies rows reached before the
    /// start as tried). Awaited once at start-up, before anything asks [`Self::is_tried`].
    pub async fn ensure_address_tables(&self) -> Result<(), PeerManagerError> {
        let never = self.address_tables_synced.lock().unwrap_or_else(|e| e.into_inner()).is_none();
        if never {
            self.sync_address_tables().await?;
        }
        Ok(())
    }

    /// Whether the tables are due to be filled again: never filled, or a row was written since and (`force`, or the sync
    /// interval has passed)
    fn address_tables_due(&self, force: bool) -> bool {
        let synced = *self.address_tables_synced.lock().unwrap_or_else(|e| e.into_inner());
        match synced {
            None => true,
            Some((at, written)) => {
                self.rows_written.load(Ordering::Relaxed) != written &&
                    (force || at.elapsed() >= ADDRESS_TABLES_SYNC_INTERVAL)
            },
        }
    }

    fn draw_from_tables(&self, n: usize, excluded: &HashSet<NodeId>, tried_first: bool) -> Vec<NodeId> {
        let mut rng = rand::rng();
        self.lock_tables().draw(n, excluded, tried_first, &mut rng)
    }

    /// Story 20.15b: up to `n` peers for the outbound pool, drawn from the tried and new tables (mostly tried, by address range,
    /// see [`AddressTables::draw`]) instead of from every row of the peer database at random. With `tried_first` (the caller
    /// wants peers that have been reached) all `n` are drawn from tried first. Not in `excluded`, never banned.
    pub async fn pool_candidates(
        &self,
        n: usize,
        excluded: &[NodeId],
        tried_first: bool,
    ) -> Result<Vec<Peer>, PeerManagerError> {
        if n == 0 {
            return Ok(Vec::new());
        }
        if self.address_tables_due(false) {
            self.sync_address_tables().await?;
        }
        let mut excluded: HashSet<NodeId> = excluded.iter().cloned().collect();
        let mut chosen: Vec<Peer> = Vec::new();
        for round in 0..MAX_POOL_DRAW_ROUNDS {
            let want = n.saturating_sub(chosen.len());
            if want == 0 {
                break;
            }
            let mut ids = self.draw_from_tables(want, &excluded, tried_first);
            if ids.len() < want && round == 0 && self.address_tables_due(true) {
                // Short, and the database has had writes since the tables were filled
                self.sync_address_tables().await?;
                ids = self.draw_from_tables(want, &excluded, tried_first);
            }
            if ids.is_empty() {
                break;
            }
            let loaded = self.get_peers_by_node_ids(&ids).await?;
            for id in &ids {
                excluded.insert(id.clone());
                let usable = loaded
                    .iter()
                    .find(|p| &p.node_id == id)
                    .is_some_and(|p| !p.is_banned() && p.features.is_node() && !p.addresses.is_empty());
                if !usable {
                    // Gone, banned or not a node any longer: it is no candidate
                    self.lock_tables().remove(id);
                }
            }
            chosen.extend(
                loaded
                    .into_iter()
                    .filter(|p| !p.is_banned() && p.features.is_node() && !p.addresses.is_empty()),
            );
        }
        chosen.truncate(n);
        Ok(chosen)
    }

    /// Story 20.15b: one row of the new table for a feeler dial: not in `excluded`, one that would move to tried if answered
    pub async fn feeler_candidate(&self, excluded: &[NodeId]) -> Result<Option<Peer>, PeerManagerError> {
        if self.address_tables_due(false) {
            self.sync_address_tables().await?;
        }
        let excluded: HashSet<NodeId> = excluded.iter().cloned().collect();
        let pick = |this: &Self| {
            let mut rng = rand::rng();
            this.lock_tables().pick_feeler(&excluded, &mut rng)
        };
        let mut picked = pick(self);
        if picked.is_none() && self.address_tables_due(true) {
            // Nothing to try, and the database has had writes since the tables were filled
            self.sync_address_tables().await?;
            picked = pick(self);
        }
        let Some(node_id) = picked else {
            return Ok(None);
        };
        let peer = self.get_peers_by_node_ids(std::slice::from_ref(&node_id)).await?.pop();
        match peer {
            Some(p) if !p.is_banned() && p.features.is_node() && !p.addresses.is_empty() => Ok(Some(p)),
            _ => {
                self.lock_tables().remove(&node_id);
                Ok(None)
            },
        }
    }

    /// Story 20.15b: a feeler dial to `node_id` was answered, on `answered_on`: the row moves from new to tried, filed under the range
    /// of the address that answered (not the one it claimed). The only way a row reaches tried while the node runs.
    pub fn feeler_answered(&self, node_id: &NodeId, answered_on: &Multiaddr) -> Promotion {
        let group = crate::peer_manager::address_tables::table_group(answered_on);
        self.lock_tables().promote(node_id, Some(&group))
    }

    /// Story 20.15b: a feeler or a pool dial to `node_id` failed: the row is marked, and costs nothing else
    pub fn address_table_dial_failed(&self, node_id: &NodeId) {
        self.lock_tables().record_failure(node_id);
    }

    /// Story 20.15b: a pool dial to `node_id` was answered: its failures are forgotten (it does not move)
    pub fn address_table_dial_answered(&self, node_id: &NodeId) {
        self.lock_tables().record_success(node_id);
    }

    /// Story 20.15b: whether this node's feeler has answered for `node_id` (or it was reached before the last start): the row
    /// is in the tried table
    pub fn is_tried(&self, node_id: &NodeId) -> bool {
        self.lock_tables().is_tried(node_id)
    }

    /// Story 20.15c: whether the tables and the dial candidates admit addresses that are not external
    pub fn admits_test_addresses(&self) -> bool {
        self.config.admit_test_addresses
    }

    /// Story 20.15b: `(tried, new)` rows held now
    pub fn address_table_sizes(&self) -> (usize, usize) {
        let tables = self.lock_tables();
        (tables.tried_len(), tables.new_len())
    }

    /// Unbans the peer if it is banned. This function is idempotent.
    pub async fn unban_peer(&self, node_id: &NodeId) -> Result<(), PeerManagerError> {
        // Bump first, regardless of the write outcome below: the intent "this peer should not be banned" is
        // what a pending `retry_ban_persistence` must not silently override, and that intent exists the moment
        // this is called, independent of whether the unban write itself lands. See `ban_generations`.
        self.bump_ban_generation(node_id);
        let node_id = node_id.clone();
        self.peer_storage.call(move |s| s.unban_peer(&node_id)).await
    }

    /// Unbans the peer if it is banned. This function is idempotent.
    pub async fn unban_all_peers(&self) -> Result<usize, PeerManagerError> {
        self.bump_all_ban_generations();
        self.peer_storage.call(PeerStorageSql::unban_all_peers).await
    }

    /// Current ban-state generation for `node_id`; a value never handed out before (see `last_ban_generation`) on
    /// first read. Compared against a snapshot taken when a ban was made - see
    /// `ConnectivityManagerActor::retry_ban_persistence`, `RecentBan` and the doc comment on `ban_generations`.
    ///
    /// Deliberately inserts an entry on first read rather than just returning a default: this is always
    /// called to capture a retry's baseline, and `bump_all_ban_generations` (`unban_all_peers`) only bumps keys
    /// already present in the map. Without this insert, a peer that had never been individually unbanned before
    /// would have no entry for `unban_all_peers` to bump, and a pending retry for it would miss the bump
    /// entirely.
    pub(crate) fn ban_generation(&self, node_id: &NodeId) -> u64 {
        let mut generations = self.ban_generations.lock().unwrap_or_else(|e| e.into_inner());
        Self::maybe_prune_ban_generations(&mut generations);
        let now = Instant::now();
        let entry = generations
            .entry(node_id.clone())
            .or_insert_with(|| BanGenerationEntry {
                generation: self.next_ban_generation(),
                touched_at: now,
            });
        entry.touched_at = now;
        entry.generation
    }

    /// A ban generation value that has never been handed out before, for any peer
    fn next_ban_generation(&self) -> u64 {
        self.last_ban_generation
            .fetch_add(1, Ordering::SeqCst)
            .saturating_add(1)
    }

    /// Read-only lookup of `node_id`'s current ban-state generation: unlike `ban_generation`, never inserts a
    /// missing entry and never touches an existing one. Exists solely for
    /// `ConnectivityManagerActor::retry_ban_persistence`'s re-check before every write attempt, which must be
    /// able to tell "this peer is untracked" apart from "this peer is tracked at some generation" - `ban_generation`
    /// cannot make that distinction, because it always returns a `u64` and inserts a fresh entry on a miss.
    ///
    /// That distinction matters because `maybe_prune_ban_generations`'s oldest-eviction stage can remove a live
    /// retry's entry: unlike the TTL stage, which is an *absolute* age test a recent touch always defeats,
    /// oldest-eviction is a *relative* ranking - an entry touched a few seconds ago is still evicted as "oldest"
    /// if enough other entries were touched more recently, and nothing bounds how many that can be. If the
    /// retry's re-check treated "missing" as "unchanged" (e.g. by re-creating the entry and comparing it against the
    /// captured baseline, which a per-peer counter restarting at 0 could match), an entry evicted after
    /// an operator's `unban_peer` bumped it - but before the retry's next check - would read back as "nothing
    /// changed", and the retry would resurrect a ban the operator had just lifted. Returning `Option` instead
    /// pushes the safe default onto the caller: `None` must be treated the same as "the generation changed" -
    /// i.e. abandon the write - never as "proceed". See `retry_ban_persistence`.
    pub(crate) fn ban_generation_if_tracked(&self, node_id: &NodeId) -> Option<u64> {
        self.ban_generations
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(node_id)
            .map(|entry| entry.generation)
    }

    /// Test-only: forcibly forgets `node_id`'s tracked ban generation, simulating
    /// `maybe_prune_ban_generations`'s oldest-eviction stage removing it mid-retry without needing to actually
    /// provoke a real, `BAN_GENERATION_PRUNE_THRESHOLD`-sized sweep. Used by
    /// `ConnectivityManagerActor::retry_ban_persistence`'s end-to-end regression test, which lives in
    /// `connectivity::manager` and so cannot reach the private `ban_generations` field directly.
    #[cfg(test)]
    pub(crate) fn forget_ban_generation_for_test(&self, node_id: &NodeId) {
        self.ban_generations
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(node_id);
    }

    /// Records that `node_id`'s ban state was just deliberately changed (currently: unbanned). Never called for
    /// a *ban* - a second, overlapping ban decision for the same peer is not the dangerous direction (both
    /// agree the peer should be banned; whichever write lands last wins, same as before this existed), so only
    /// unban bumps the generation.
    fn bump_ban_generation(&self, node_id: &NodeId) {
        let mut generations = self.ban_generations.lock().unwrap_or_else(|e| e.into_inner());
        Self::maybe_prune_ban_generations(&mut generations);
        let now = Instant::now();
        let generation = self.next_ban_generation();
        let entry = generations
            .entry(node_id.clone())
            .or_insert_with(|| BanGenerationEntry {
                generation,
                touched_at: now,
            });
        entry.generation = generation;
        entry.touched_at = now;
    }

    /// `unban_all_peers` variant of `bump_ban_generation`: bumps every peer this `PeerManager` has ever tracked a
    /// generation for, not just peers currently banned in the database - a peer whose *original* ban write
    /// failed (the exact case `retry_ban_persistence` exists for) is not "currently banned" from the database's
    /// point of view yet, so filtering by current ban status here would miss it.
    fn bump_all_ban_generations(&self) {
        let mut generations = self.ban_generations.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        for entry in generations.values_mut() {
            entry.generation = self.next_ban_generation();
            entry.touched_at = now;
        }
    }

    /// Bounds `ban_generations`' long-term growth: a `NodeId` is free for a remote peer to mint, this map is
    /// never explicitly deleted from per-entry, and the node is expected to run for months, so without this it
    /// grows by one entry for every failed ban write or unban call for the rest of the node's life. Only scans
    /// once the map is already past `BAN_GENERATION_PRUNE_THRESHOLD`, so a node whose map stays small - the
    /// common case - never pays the scan cost at all.
    ///
    /// Two-stage, with hysteresis, not just a TTL sweep: first drop everything past `BAN_GENERATION_TTL`; if
    /// that alone was not enough to get back under `BAN_GENERATION_PRUNE_TARGET` (creation outpacing what the
    /// TTL alone drains), evict the oldest-by-`touched_at` remaining entries until it is. Without the second
    /// stage, a map whose entries keep getting touched (e.g. steady unban traffic) could sit permanently above
    /// the threshold, paying a full locked scan on every subsequent call that removes nothing; dropping to
    /// `BAN_GENERATION_PRUNE_TARGET` - comfortably below the threshold - instead of merely to just-under-it means
    /// a burst of insertions cannot immediately re-trigger the next sweep either.
    ///
    /// The two stages give very different safety guarantees, and only one of them is absolute. The TTL stage
    /// cannot evict an entry a live retry still depends on: `BAN_GENERATION_TTL` is generous enough that no
    /// retry (bounded to well under a minute, see that constant's doc comment) can outlive it, and that is an
    /// *absolute* age test - a recent touch always defeats it, full stop. The oldest-eviction stage is a
    /// *relative* ranking, not an age test, and gives no such guarantee: an entry touched a few seconds ago is
    /// still evicted as "oldest" if `BAN_GENERATION_PRUNE_TARGET` or more other entries were each touched more
    /// recently, and nothing here bounds how many that can be - a live retry's entry genuinely can be evicted by
    /// this stage. That is by design, not a gap to close here: it is `retry_ban_persistence`'s job to survive
    /// its own entry disappearing mid-retry (via `PeerManager::ban_generation_if_tracked`, which treats a
    /// missing entry as "abandon", never as "unchanged"), not this sweep's job to avoid ever evicting one.
    fn maybe_prune_ban_generations(generations: &mut HashMap<NodeId, BanGenerationEntry>) {
        if generations.len() <= BAN_GENERATION_PRUNE_THRESHOLD {
            return;
        }
        let now = Instant::now();
        generations.retain(|_, entry| now.saturating_duration_since(entry.touched_at) < BAN_GENERATION_TTL);

        if generations.len() <= BAN_GENERATION_PRUNE_TARGET {
            return;
        }
        let excess = generations.len().saturating_sub(BAN_GENERATION_PRUNE_TARGET);
        let mut by_age: Vec<(NodeId, Instant)> = generations
            .iter()
            .map(|(node_id, entry)| (node_id.clone(), entry.touched_at))
            .collect();
        by_age.sort_by_key(|(_, touched_at)| *touched_at);
        for (node_id, _) in by_age.into_iter().take(excess) {
            generations.remove(&node_id);
        }
    }

    pub async fn reset_offline_non_wallet_peers(&self) -> Result<usize, PeerManagerError> {
        self.peer_storage
            .call(PeerStorageSql::reset_offline_non_wallet_peers)
            .await
    }

    /// Ban the peer for a length of time specified by the duration
    pub async fn ban_peer(
        &self,
        public_key: &CommsPublicKey,
        duration: Duration,
        reason: String,
    ) -> Result<NodeId, PeerManagerError> {
        let node_id = NodeId::from_public_key(public_key);
        if self.refuse_pinned_ban(&node_id, &reason) {
            return Ok(node_id);
        }
        let public_key = public_key.clone();
        self.peer_storage
            .call(move |s| s.ban_peer(&public_key, duration, reason))
            .await
    }

    /// Ban the peer for a length of time specified by the duration
    pub async fn ban_peer_by_node_id(
        &self,
        node_id: &NodeId,
        duration: Duration,
        reason: String,
    ) -> Result<NodeId, PeerManagerError> {
        if self.refuse_pinned_ban(node_id, &reason) {
            return Ok(node_id.clone());
        }
        let node_id = node_id.clone();
        self.peer_storage
            .call(move |s| s.ban_peer_by_node_id(&node_id, duration, reason))
            .await
    }

    /// Get the ban status of a peer
    pub async fn is_peer_banned(&self, node_id: &NodeId) -> Result<bool, PeerManagerError> {
        let node_id = node_id.clone();
        self.peer_storage.call(move |s| s.is_peer_banned(&node_id)).await
    }

    /// Get the peer's features
    pub async fn get_peer_features(&self, node_id: &NodeId) -> Result<PeerFeatures, PeerManagerError> {
        let peer = self
            .find_by_node_id(node_id)
            .await?
            .ok_or(PeerManagerError::peer_not_found(node_id))?;
        Ok(peer.features)
    }

    /// Get a peer's multiaddresses
    pub async fn get_peer_multi_addresses(
        &self,
        node_id: &NodeId,
    ) -> Result<MultiaddressesWithStats, PeerManagerError> {
        let peer = self
            .find_by_node_id(node_id)
            .await?
            .ok_or(PeerManagerError::peer_not_found(node_id))?;
        Ok(peer.addresses)
    }

    /// Get multiple peers' multiaddresses
    pub async fn get_peers_multi_addresses(
        &self,
        node_ids: &[NodeId],
    ) -> Result<Vec<(NodeId, MultiaddressesWithStats)>, PeerManagerError> {
        if node_ids.is_empty() {
            return Err(PeerManagerError::ProcessError(
                "NodeId list cannot be empty".to_string(),
            ));
        }
        let peers = self.get_peers_by_node_ids(node_ids).await?;
        if peers.is_empty() {
            return Err(PeerManagerError::peers_not_found(node_ids));
        }
        let results = peers.into_iter().map(|p| (p.node_id, p.addresses)).collect::<Vec<_>>();
        Ok(results)
    }

    /// This will store metadata inside of the metadata field in the peer provided by the nodeID.
    /// It will return None if the value was empty and the old value if the value was updated
    pub async fn set_peer_metadata(
        &self,
        node_id: &NodeId,
        key: u8,
        data: Vec<u8>,
    ) -> Result<Option<Vec<u8>>, PeerManagerError> {
        let node_id = node_id.clone();
        self.peer_storage
            .call(move |s| s.set_peer_metadata(&node_id, key, data))
            .await
    }
}

impl fmt::Debug for PeerManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PeerManager { peer_storage: ... }")
    }
}

#[cfg(test)]
pub fn create_test_peer(ban_flag: bool, features: PeerFeatures) -> Peer {
    use std::borrow::BorrowMut;

    use rand::RngExt;

    use crate::peer_manager::PeerFlags;
    let (_sk, pk) = CommsPublicKey::random_keypair(&mut rand::rng());
    let node_id = NodeId::from_key(&pk);

    // Create 1 to 4 random addresses
    let mut addresses = Vec::new();
    for _i in 1..=rand::rng().random_range(1..4) {
        let n = [
            // Use a range that is always globally routable according to the
            // address classifier; internal-address tests add their own cases.
            rand::rng().random_range(11..100),
            rand::rng().random_range(1..255),
            rand::rng().random_range(1..255),
            rand::rng().random_range(1..255),
            rand::rng().random_range(5000..9000),
        ];
        let address = format!("/ip4/{}.{}.{}.{}/tcp/{}", n[0], n[1], n[2], n[3], n[4])
            .parse::<Multiaddr>()
            .unwrap();
        addresses.push(address);
    }
    let net_addresses = MultiaddressesWithStats::from_addresses_with_source(
        addresses.clone(),
        &create_peer_address_source_with_claim(addresses, features),
    );

    let mut peer = Peer::new(
        pk,
        node_id,
        net_addresses,
        PeerFlags::default(),
        features,
        Default::default(),
        Default::default(),
    );
    if ban_flag {
        peer.ban_for(Duration::from_secs(1000), "".to_string());
    }

    let good_addresses = peer.addresses.borrow_mut();
    let good_address = good_addresses.addresses().first().unwrap().address().clone();
    good_addresses.mark_last_seen_now(&good_address);

    peer
}

/// Generate a random, syntactically valid Tor v3 onion hostname:
///  - 56 chars, base32 alphabet [a-z2-7], lowercase.
#[cfg(test)]
fn random_onion3_host() -> String {
    use rand::distr::Uniform;

    const LEN: usize = 56;
    // RFC4648 base32 alphabet as used by onion v3 (lowercase).
    const B32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

    let mut rng = rand::rng();
    let dist = Uniform::new(0, B32.len()).unwrap();

    let mut s = String::with_capacity(LEN);
    for _ in 0..LEN {
        use rand::RngExt;

        let idx = rng.sample(dist);
        s.push(*B32.get(idx).expect("Index out of bounds") as char);
    }
    s
}

#[cfg(test)]
pub fn create_test_peer_with_onion_address(ban_flag: bool, features: PeerFeatures) -> Peer {
    use std::borrow::BorrowMut;

    use rand::RngExt;

    use crate::peer_manager::PeerFlags;
    let (_sk, pk) = CommsPublicKey::random_keypair(&mut rand::rng());
    let node_id = NodeId::from_key(&pk);

    // Create 1 to 4 random onion addresses
    let mut addresses = Vec::new();
    for _i in 1..=rand::rng().random_range(1..4) {
        use std::str::FromStr;

        let host = random_onion3_host();
        let port = rand::rng().random_range(1024..=65535);
        let addr_str = format!("/onion3/{}:{}", host, port);
        let address = Multiaddr::from_str(&addr_str).expect("valid onion3 multiaddr");
        addresses.push(address);
    }
    let net_addresses = MultiaddressesWithStats::from_addresses_with_source(
        addresses.clone(),
        &create_peer_address_source_with_claim(addresses, features),
    );

    let mut peer = Peer::new(
        pk,
        node_id,
        net_addresses,
        PeerFlags::default(),
        features,
        Default::default(),
        Default::default(),
    );
    if ban_flag {
        peer.ban_for(Duration::from_secs(1000), "".to_string());
    }

    let good_addresses = peer.addresses.borrow_mut();
    let good_address = good_addresses.addresses().first().unwrap().address().clone();
    good_addresses.mark_last_seen_now(&good_address);

    peer
}

#[cfg(test)]
pub fn create_test_peer_add_internal_addresses(ban_flag: bool, features: PeerFeatures) -> Peer {
    let mut peer = create_test_peer(ban_flag, features);
    add_internal_addresses(&mut peer);

    peer
}

#[cfg(test)]
pub fn create_test_peer_internal_addresses_only(ban_flag: bool, features: PeerFeatures) -> Peer {
    use crate::peer_manager::PeerFlags;
    let (_sk, pk) = CommsPublicKey::random_keypair(&mut rand::rng());
    let node_id = NodeId::from_key(&pk);

    let mut peer = Peer::new(
        pk,
        node_id,
        MultiaddressesWithStats::default(),
        PeerFlags::default(),
        features,
        Default::default(),
        Default::default(),
    );
    if ban_flag {
        peer.ban_for(Duration::from_secs(1000), "".to_string());
    }
    add_internal_addresses(&mut peer);

    peer
}

#[cfg(test)]
fn add_internal_addresses(peer: &mut Peer) {
    use rand::{RngExt, prelude::SliceRandom};

    let mut addresses = Vec::new();
    // IPv4 Loopback
    let address_1 = format!(
        "/ip4/127.{}.{}.{}/tcp/{}",
        rand::rng().random_range(0..255),
        rand::rng().random_range(0..255),
        rand::rng().random_range(0..255),
        rand::rng().random_range(9000..9100)
    )
    .parse::<Multiaddr>()
    .unwrap();
    addresses.push(address_1);
    // IPv4 Unspecified
    let address_2 = format!("/ip4/0.0.0.0/tcp/{}", rand::rng().random_range(9100..9200))
        .parse::<Multiaddr>()
        .unwrap();
    addresses.push(address_2);
    // IPv4 Private
    let address_3 = format!(
        "/ip4/10.{}.{}.{}/tcp/{}",
        rand::rng().random_range(0..255),
        rand::rng().random_range(0..255),
        rand::rng().random_range(0..255),
        rand::rng().random_range(9200..9300)
    )
    .parse::<Multiaddr>()
    .unwrap();
    addresses.push(address_3);
    // IPv4 Private
    let address_4 = format!(
        "/ip4/172.{}.{}.{}/tcp/{}",
        rand::rng().random_range(16..=31),
        rand::rng().random_range(0..255),
        rand::rng().random_range(0..255),
        rand::rng().random_range(9300..9400)
    )
    .parse::<Multiaddr>()
    .unwrap();
    addresses.push(address_4);
    // IPv4 Private
    let address_5 = format!(
        "/ip4/192.168.{}.{}/tcp/{}",
        rand::rng().random_range(0..255),
        rand::rng().random_range(0..255),
        rand::rng().random_range(9400..9500)
    )
    .parse::<Multiaddr>()
    .unwrap();
    addresses.push(address_5);
    // IPv6 Loopback
    let address_6 = format!("/ip6/::1/tcp/{}", rand::rng().random_range(9500..9600))
        .parse::<Multiaddr>()
        .unwrap();
    addresses.push(address_6);
    // IPv6 Unspecified
    let address_7 = format!("/ip6/::/tcp/{}", rand::rng().random_range(9600..9700))
        .parse::<Multiaddr>()
        .unwrap();
    addresses.push(address_7);
    addresses.shuffle(&mut rand::rng());

    // Do not create a new PeerAddressSource with PeerIdentityClaim - use PeerAddressSource::Config - otherwise the
    // previous claims and associated addresses will be discarded.
    peer.addresses
        .add_or_update_addresses(&addresses, &PeerAddressSource::Config);
}

#[cfg(test)]
pub fn create_peer_address_source_with_claim(
    addresses: Vec<Multiaddr>,
    peer_features: PeerFeatures,
) -> PeerAddressSource {
    use chrono::Utc;
    use tari_crypto::keys::SecretKey;

    use crate::{
        peer_manager::{IdentitySignature, PeerIdentityClaim},
        types::CommsSecretKey,
    };

    fn create_identity_signature(addresses: &[Multiaddr], peer_features: PeerFeatures) -> IdentitySignature {
        let secret = CommsSecretKey::random(&mut rand::rng());
        let public_key = CommsPublicKey::from_secret_key(&secret);
        let updated_at = Utc::now();
        let identity = IdentitySignature::sign_new(&secret, peer_features, addresses, updated_at);
        assert!(
            identity.is_valid(&public_key, peer_features, addresses).unwrap(),
            "Signature is not valid"
        );
        identity
    }

    PeerAddressSource::FromPeerConnection {
        peer_identity_claim: PeerIdentityClaim {
            addresses: addresses.clone(),
            features: peer_features,
            signature: create_identity_signature(&addresses, peer_features),
        },
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::indexing_slicing)]
    use chrono::{DateTime, Utc};
    use tari_common_sqlite::{
        DbProfile,
        connection::{DbConnection, DbConnectionUrl},
    };

    use super::*;
    use crate::{
        peer_manager::database::{MIGRATIONS, PeerDatabaseSql},
        test_utils::node_id,
    };

    fn create_peer_manager() -> PeerManager {
        let db_connection = DbConnection::connect_temp_file_and_migrate(MIGRATIONS).unwrap();
        let peers_db = PeerDatabaseSql::new(
            db_connection,
            &create_test_peer(false, PeerFeatures::COMMUNICATION_NODE),
        )
        .unwrap();
        PeerManager::new(peers_db, TransportProtocol::get_all()).unwrap()
    }

    /// A peer manager plus a second handle on the same database, so a test can take SQLite's write
    /// lock out from under it and create genuine contention.
    ///
    /// The busy timeout is deliberately short: a test that trips the fallback should fail fast
    /// rather than sit on the shared 60s default.
    fn create_contended_peer_manager() -> (PeerManager, DbConnection, tempfile::TempDir) {
        let temp_dir = tempfile::tempdir().unwrap();
        let db_url = DbConnectionUrl::File(temp_dir.path().join("contended_peers.db"));
        let db_connection = DbConnection::connect_and_migrate_with_busy_timeout(
            &db_url,
            MIGRATIONS,
            Some(6),
            DbProfile::Cache,
            Duration::from_secs(5),
        )
        .unwrap();
        let peers_db = PeerDatabaseSql::new(
            db_connection.clone(),
            &create_test_peer(false, PeerFeatures::COMMUNICATION_NODE),
        )
        .unwrap();
        let peer_manager = PeerManager::new(peers_db, TransportProtocol::get_all()).unwrap();
        (peer_manager, db_connection, temp_dir)
    }

    /// Regression test for the peer-database worker-thread starvation bug.
    ///
    /// `PeerManager` methods used to be `async fn`s with no await points that called straight into
    /// diesel/r2d2. A contended peer database therefore blocked the tokio *worker thread* running
    /// the caller, not merely the calling task, and under sustained write pressure the worker pool
    /// drained one thread at a time until the comms actors stopped being scheduled at all.
    ///
    /// The runtime here has exactly one worker, so any peer database call that blocks it is
    /// immediately visible: the concurrently spawned ticker stops making progress.
    #[tokio::test(flavor = "multi_thread", worker_threads = 1)]
    async fn peer_database_writes_do_not_park_the_runtime_worker() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        use diesel::connection::SimpleConnection;

        let (peer_manager, db_connection, _temp_dir) = create_contended_peer_manager();

        // Take SQLite's single write lock on a separate connection. Every peer write issued below
        // now parks inside SQLite until this is released.
        let mut lock_holder = db_connection.get_pooled_connection().unwrap();
        lock_holder.batch_execute("BEGIN IMMEDIATE;").unwrap();

        // A plain async task that only ever needs the worker thread for a few microseconds at a
        // time. It is the canary: if the worker is parked, it stops counting.
        let progress = Arc::new(AtomicUsize::new(0));
        let ticker = tokio::spawn({
            let progress = progress.clone();
            async move {
                loop {
                    tokio::time::sleep(Duration::from_millis(5)).await;
                    progress.fetch_add(1, Ordering::Relaxed);
                }
            }
        });

        let writers = (0..4)
            .map(|_| {
                let peer_manager = peer_manager.clone();
                let peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
                tokio::spawn(async move { peer_manager.add_or_update_peer(peer).await })
            })
            .collect::<Vec<_>>();

        tokio::time::sleep(Duration::from_millis(300)).await;
        let ticks = progress.load(Ordering::Relaxed);
        assert!(
            ticks > 10,
            "the runtime worker was parked by the peer database: the canary task only ran {ticks} time(s) in 300ms              while 4 peer writes were contended"
        );

        // Release the write lock and confirm the writes actually landed - shedding the wait must not
        // mean losing the write.
        lock_holder.batch_execute("COMMIT;").unwrap();
        drop(lock_holder);
        for writer in writers {
            writer.await.unwrap().unwrap();
        }
        ticker.abort();
    }

    /// Structural guard: the peer database must never be touched from a tokio worker thread.
    ///
    /// # Why this parses instead of pattern-matching
    ///
    /// Four successive review rounds broke a text-scanning version of this guard, each time by a
    /// different route, and each time with the same symptom: the scan silently checked less than it
    /// appeared to and still reported `ok`. Line-oriented matching missed rustfmt-wrapped calls; an
    /// unbounded region false-positived on test code; a `}`-at-column-zero bound was truncated by a
    /// multi-line string literal; a `#[cfg(test)]` bound took the *first* match and so skipped the
    /// 258 lines between manager.rs's module-scope test helpers and its actual test module, hiding a
    /// violation in a second, non-contiguous `impl PeerManager` block.
    ///
    /// Every one of those is a boundary guessed from bytes. They are not five bugs, they are one
    /// bug with five faces, and patching the sixth face was not going to end. So the boundary now
    /// comes from the grammar: [`syn::parse_file`] gives real items, real attributes and real
    /// expressions. A `#[cfg(test)]` item is skipped because it *is* a test item, not because it
    /// follows some byte offset; a string literal is a `Lit` and can never be mistaken for a field
    /// access; and non-contiguous impl blocks anywhere in the file are visited like any other.
    ///
    /// The two behavioural tests above (`peer_database_writes_do_not_park_the_runtime_worker` and
    /// `select_connections_is_served_while_the_peer_database_is_slow`) prove the runtime
    /// consequence. This one prevents the regression from being reintroduced at the source level,
    /// where it is cheap to catch.
    mod storage_access {
        use syn::{
            Attribute,
            Expr,
            File,
            ImplItem,
            ImplItemFn,
            Item,
            Member,
            visit::{self, Visit},
        };

        /// True for the canonical `#[cfg(test)]`.
        ///
        /// Anything else - `#[cfg(all(test))]`, `#[cfg(feature = "...")]` - reads as false, so the
        /// item is *scanned* rather than skipped. That is the safe direction: an unrecognised
        /// attribute spelling can only ever cause an over-strict failure, never a silent hole.
        fn is_cfg_test(attrs: &[Attribute]) -> bool {
            attrs.iter().any(|attr| {
                if !attr.path().is_ident("cfg") {
                    return false;
                }
                let mut mentions_test = false;
                let _result = attr.parse_nested_meta(|meta| {
                    if meta.path.is_ident("test") {
                        mentions_test = true;
                    }
                    Ok(())
                });
                mentions_test
            })
        }

        /// Attributes of the item kinds that can contain expressions. Kinds that cannot are given an
        /// empty slice, which at worst means visiting something harmless.
        fn item_attrs(item: &Item) -> &[Attribute] {
            match item {
                Item::Const(i) => &i.attrs,
                Item::Enum(i) => &i.attrs,
                Item::Fn(i) => &i.attrs,
                Item::Impl(i) => &i.attrs,
                Item::Macro(i) => &i.attrs,
                Item::Mod(i) => &i.attrs,
                Item::Static(i) => &i.attrs,
                Item::Struct(i) => &i.attrs,
                Item::Trait(i) => &i.attrs,
                Item::Type(i) => &i.attrs,
                Item::Union(i) => &i.attrs,
                Item::Use(i) => &i.attrs,
                _ => &[],
            }
        }

        /// How a `self.<field>` access is used.
        #[derive(Debug, Default)]
        pub(super) struct FieldUsage {
            /// Every `self.<field>` expression found, however it is used.
            pub(super) accesses: usize,
            /// The method invoked, for those accesses that are a method-call receiver.
            pub(super) methods: Vec<String>,
        }

        /// Walks production items looking for `self.<field>`.
        struct FieldVisitor<'a> {
            field: &'a str,
            usage: FieldUsage,
        }

        /// True when `expr` is exactly `self.<field>`.
        fn is_self_field(expr: &Expr, field: &str) -> bool {
            let Expr::Field(access) = expr else {
                return false;
            };
            let Expr::Path(base) = access.base.as_ref() else {
                return false;
            };
            let Member::Named(name) = &access.member else {
                return false;
            };
            base.path.is_ident("self") && name == field
        }

        impl<'ast> Visit<'ast> for FieldVisitor<'_> {
            fn visit_item(&mut self, item: &'ast Item) {
                if is_cfg_test(item_attrs(item)) {
                    return;
                }
                visit::visit_item(self, item);
            }

            fn visit_impl_item(&mut self, item: &'ast ImplItem) {
                let attrs = match item {
                    ImplItem::Const(i) => &i.attrs,
                    ImplItem::Fn(i) => &i.attrs,
                    ImplItem::Type(i) => &i.attrs,
                    ImplItem::Macro(i) => &i.attrs,
                    _ => &[][..],
                };
                if is_cfg_test(attrs) {
                    return;
                }
                visit::visit_impl_item(self, item);
            }

            fn visit_expr(&mut self, expr: &'ast Expr) {
                match expr {
                    // A method call directly on `self.<field>`: record which method.
                    Expr::MethodCall(call) if is_self_field(&call.receiver, self.field) => {
                        self.usage.methods.push(call.method.to_string());
                    },
                    // Any other appearance of `self.<field>` is counted by `accesses` below and will
                    // fail the "every access is a permitted method call" balance check - a borrow
                    // stashed in a local, say, and called synchronously later.
                    _ => {},
                }
                if is_self_field(expr, self.field) {
                    self.usage.accesses = self.usage.accesses.saturating_add(1);
                }
                visit::visit_expr(self, expr);
            }
        }

        /// Find every use of `self.<field>` in the file's production items.
        pub(super) fn field_usage(file: &File, field: &str) -> FieldUsage {
            let mut visitor = FieldVisitor {
                field,
                usage: FieldUsage::default(),
            };
            visitor.visit_file(file);
            visitor.usage
        }

        /// The named inherent method of the named type, if the file declares one.
        pub(super) fn inherent_method<'a>(file: &'a File, type_name: &str, method: &str) -> Option<&'a ImplItemFn> {
            file.items.iter().find_map(|item| {
                let Item::Impl(block) = item else {
                    return None;
                };
                if block.trait_.is_some() || is_cfg_test(&block.attrs) {
                    return None;
                }
                let syn::Type::Path(path) = block.self_ty.as_ref() else {
                    return None;
                };
                if path.path.segments.last().is_none_or(|seg| seg.ident != type_name) {
                    return None;
                }
                block.items.iter().find_map(|impl_item| match impl_item {
                    ImplItem::Fn(func) if func.sig.ident == method => Some(func),
                    _ => None,
                })
            })
        }

        /// Counts invocations of a bare function-path such as the closure parameter `f`.
        struct CallCounter<'a> {
            callee: &'a str,
            count: usize,
        }

        impl<'ast> Visit<'ast> for CallCounter<'_> {
            fn visit_expr(&mut self, expr: &'ast Expr) {
                if let Expr::Call(call) = expr &&
                    let Expr::Path(path) = call.func.as_ref() &&
                    path.path.is_ident(self.callee)
                {
                    self.count = self.count.saturating_add(1);
                }
                visit::visit_expr(self, expr);
            }
        }

        fn count_calls_in_block(block: &syn::Block, callee: &str) -> usize {
            let mut counter = CallCounter { callee, count: 0 };
            counter.visit_block(block);
            counter.count
        }

        fn count_calls_in_expr(expr: &Expr, callee: &str) -> usize {
            let mut counter = CallCounter { callee, count: 0 };
            counter.visit_expr(expr);
            counter.count
        }

        /// Every invocation of `callee` inside `func`, and how many of those sit inside a closure
        /// handed as the first argument to `dispatcher`.
        pub(super) fn dispatch_balance(func: &ImplItemFn, callee: &str, dispatcher: &str) -> (usize, usize) {
            let total = count_calls_in_block(&func.block, callee);

            struct DispatcherVisitor<'a> {
                dispatcher: &'a str,
                callee: &'a str,
                dispatched: usize,
            }

            impl<'ast> Visit<'ast> for DispatcherVisitor<'_> {
                fn visit_expr(&mut self, expr: &'ast Expr) {
                    if let Expr::Call(call) = expr &&
                        let Expr::Path(path) = call.func.as_ref() &&
                        path.path
                            .segments
                            .last()
                            .is_some_and(|seg| seg.ident == self.dispatcher) &&
                        let Some(Expr::Closure(closure)) = call.args.first()
                    {
                        self.dispatched = self
                            .dispatched
                            .saturating_add(count_calls_in_expr(closure.body.as_ref(), self.callee));
                    }
                    visit::visit_expr(self, expr);
                }
            }

            let mut visitor = DispatcherVisitor {
                dispatcher,
                callee,
                dispatched: 0,
            };
            visitor.visit_block(&func.block);
            (total, visitor.dispatched)
        }
    }

    /// Assert that `self.<field>` is only ever used as a receiver of one of `permitted`.
    fn assert_field_only_reached_via(source: &str, file: &str, field: &str, permitted: &[&str]) -> usize {
        let parsed = syn::parse_file(source).unwrap_or_else(|err| panic!("{file} must parse: {err}"));
        let usage = storage_access::field_usage(&parsed, field);

        let offending = usage
            .methods
            .iter()
            .filter(|method| !permitted.contains(&method.as_str()))
            .cloned()
            .collect::<Vec<_>>();
        assert!(
            offending.is_empty(),
            "{file}: `self.{field}` is used as the receiver of {offending:?}, but only {permitted:?} are permitted. \
             Anything else runs SQLite on the caller's tokio worker thread."
        );

        // Every access must be one of those method calls. A `self.<field>` that is borrowed into a
        // local, passed to a function or returned would not appear in `methods`, and is caught here.
        assert_eq!(
            usage.accesses,
            usage.methods.len(),
            "{file}: {} of the {} `self.{field}` access(es) are not direct method calls. The handle must not escape - \
             once it does, nothing constrains how it is used.",
            usage.accesses.saturating_sub(usage.methods.len()),
            usage.accesses,
        );

        usage.accesses
    }

    /// The peer database must never be touched from a tokio worker thread.
    ///
    /// Two halves, because the invariant has two halves. The compiler enforces the first - only
    /// `BlockingPeerStorage` can reach `PeerStorageSql`, it lives in another module and has no
    /// accessor - but nothing stops a `PeerManager` method reaching it through some future
    /// synchronous passthrough, and nothing stops `BlockingPeerStorage::call` being rewritten to
    /// invoke the closure inline. Both are checked here, structurally. See [`storage_access`].
    #[test]
    fn no_peer_manager_method_performs_synchronous_storage_io() {
        const MANAGER_SOURCE: &str = include_str!("manager.rs");
        const BLOCKING_STORAGE_SOURCE: &str = include_str!("blocking_storage.rs");

        // Half one: every peer storage access in production `manager.rs` goes through the blocking
        // dispatcher, or through the documented I/O-free identity accessor. Position in the file is
        // irrelevant - a second, non-contiguous `impl PeerManager` is visited like any other item.
        let inspected = assert_field_only_reached_via(MANAGER_SOURCE, "manager.rs", "peer_storage", &[
            "call",
            "this_peer_identity",
        ]);
        // Anti-vacuity floor: a renamed field would leave the guard inspecting nothing while still
        // reporting success. There are around thirty accesses today.
        assert!(
            inspected >= 20,
            "manager.rs: the guard found only {inspected} `self.peer_storage` access(es), so it is no longer guarding \
             anything meaningful. Check that the field name still matches the source."
        );

        // Half two: nothing in production `blocking_storage.rs` reaches the database synchronously.
        let inspected = assert_field_only_reached_via(BLOCKING_STORAGE_SOURCE, "blocking_storage.rs", "storage", &[
            // The handle moved into the blocking closure, and the documented exception that
            // reads an in-memory field and performs no I/O.
            "clone",
            "this_peer_identity",
        ]);
        assert!(
            inspected > 0,
            "blocking_storage.rs: the guard found no `self.storage` accesses at all, so the field name no longer \
             matches the source and this guard is inert."
        );

        // And the dispatch itself: every invocation of the caller's closure `f` must happen inside a
        // closure handed to `spawn_blocking`. Asserting on the call graph rather than on token order
        // is what makes a decoy `spawn_blocking(|| {})` sitting in front of an inline `f(&storage)`
        // fail - the decoy's closure does not invoke `f`, so the two counts do not balance.
        let parsed = syn::parse_file(BLOCKING_STORAGE_SOURCE).expect("blocking_storage.rs must parse");
        let call = storage_access::inherent_method(&parsed, "BlockingPeerStorage", "call")
            .expect("blocking_storage.rs must declare `BlockingPeerStorage::call`");
        let (total, dispatched) = storage_access::dispatch_balance(call, "f", "spawn_blocking");
        assert!(
            total > 0,
            "`BlockingPeerStorage::call` never invokes the caller's closure `f`; this guard is inert."
        );
        assert_eq!(
            total, dispatched,
            "`BlockingPeerStorage::call` invokes the caller's closure `f` {total} time(s) but only {dispatched} of \
             those are inside a closure passed to `spawn_blocking`. The rest run SQLite on the caller's tokio worker \
             thread."
        );
    }

    #[tokio::test]
    #[allow(clippy::too_many_lines)]
    async fn test_get_broadcast_identities() {
        // Create peer manager with random peers
        let peer_manager = create_peer_manager();
        let mut test_peers = vec![create_test_peer(true, PeerFeatures::COMMUNICATION_NODE)];
        // Create 20 peers were the 1st and last one is bad
        assert!(
            peer_manager
                .add_or_update_peer(test_peers[test_peers.len() - 1].clone())
                .await
                .is_ok()
        );
        for _i in 0..18 {
            test_peers.push(create_test_peer(false, PeerFeatures::COMMUNICATION_NODE));
            assert!(
                peer_manager
                    .add_or_update_peer(test_peers[test_peers.len() - 1].clone())
                    .await
                    .is_ok()
            );
        }
        test_peers.push(create_test_peer(true, PeerFeatures::COMMUNICATION_NODE));
        assert!(
            peer_manager
                .add_or_update_peer(test_peers[test_peers.len() - 1].clone())
                .await
                .is_ok()
        );

        // Test Valid Direct
        let selected_peers = peer_manager
            .direct_identity_node_id(&test_peers[2].node_id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(selected_peers.node_id, test_peers[2].node_id);
        assert_eq!(selected_peers.public_key, test_peers[2].public_key);
        // Test Invalid Direct
        let unmanaged_peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        assert!(
            peer_manager
                .direct_identity_node_id(&unmanaged_peer.node_id)
                .await
                .unwrap()
                .is_none()
        );

        // Test Flood
        let selected_peers = peer_manager.get_not_banned_or_deleted_peers().await.unwrap();
        assert_eq!(selected_peers.len(), 18);
        for peer_identity in &selected_peers {
            assert!(
                !peer_manager
                    .find_by_node_id(&peer_identity.node_id)
                    .await
                    .unwrap()
                    .unwrap()
                    .is_banned(),
            );
        }

        // Test Random
        let identities1 = peer_manager.random_peers(10, &[], None, false).await.unwrap();
        let identities2 = peer_manager.random_peers(10, &[], None, false).await.unwrap();
        assert_ne!(identities1, identities2);
    }

    #[tokio::test]
    async fn test_add_or_update_online_peer() {
        let peer_manager = create_peer_manager();
        let peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);

        peer_manager.add_or_update_peer(peer.clone()).await.unwrap();

        let peer = peer_manager
            .add_or_update_online_peer(
                &peer.public_key,
                &peer.node_id,
                &[],
                &peer.features,
                &PeerAddressSource::Config,
            )
            .await
            .unwrap();

        assert!(!peer.is_offline());
    }

    async fn validate_claim_bump_by_newer(
        peer_manager: &PeerManager,
        update_peer: &Peer,
        previous_claim_time: Option<DateTime<Utc>>,
        expected_count: usize,
    ) -> DateTime<Utc> {
        let peer_from_db = peer_manager
            .find_by_node_id(&update_peer.node_id)
            .await
            .unwrap()
            .unwrap();
        let newest_time = peer_from_db.addresses.newest_claim_updated_at().unwrap();

        if let Some(prev_time) = previous_claim_time {
            assert!(
                newest_time > prev_time,
                "New claim time was not newer than previous claim time"
            );
        }

        for addr in peer_from_db.addresses.addresses() {
            let claim_time = match addr.source() {
                PeerAddressSource::FromPeerConnection { peer_identity_claim } => {
                    peer_identity_claim.signature.updated_at()
                },
                _ => panic!("Expected FromPeerConnection source for address: {}", addr.address()),
            };
            assert_eq!(
                claim_time, newest_time,
                "Address claim time inconsistent among addresses"
            );
        }

        assert_eq!(peer_manager.count().await, expected_count, "Peer count mismatch");

        let mut expected_addresses = update_peer
            .addresses
            .addresses()
            .iter()
            .map(|a| a.address().clone())
            .collect::<Vec<_>>();
        let mut addresses_from_db = peer_from_db
            .addresses
            .addresses()
            .iter()
            .map(|a| a.address().clone())
            .collect::<Vec<_>>();
        expected_addresses.sort();
        addresses_from_db.sort();
        assert_eq!(expected_addresses, addresses_from_db);

        newest_time
    }

    /// Story 20.2: a pong marks an address seen only on a connection this node dialled, and then only the dialled one
    #[tokio::test]
    async fn story_20_2_a_liveness_pong_on_an_inbound_connection_does_not_mark_an_address_seen() {
        let peer_manager = create_peer_manager();
        let dialled: Multiaddr = "/ip4/23.1.1.1/tcp/18189".parse().unwrap();
        let other: Multiaddr = "/ip4/24.1.1.1/tcp/18189".parse().unwrap();
        let mut peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        peer.addresses = MultiaddressesWithStats::from_addresses_with_source(
            vec![dialled.clone(), other.clone()],
            &PeerAddressSource::Config,
        );
        peer_manager.add_or_update_peer(peer.clone()).await.unwrap();
        let latency = Some(Duration::from_millis(20));

        for connection in [None, Some((ConnectionDirection::Inbound, dialled.clone()))] {
            peer_manager
                .record_liveness_pong(&peer.node_id, connection, latency)
                .await
                .unwrap();
            let stored = peer_manager.find_by_node_id(&peer.node_id).await.unwrap().unwrap();
            assert!(stored.last_seen().is_none());
            assert!(stored.last_connect_attempt().is_none());
        }

        peer_manager
            .record_liveness_pong(&peer.node_id, Some((ConnectionDirection::Outbound, dialled.clone())), latency)
            .await
            .unwrap();
        let stored = peer_manager.find_by_node_id(&peer.node_id).await.unwrap().unwrap();
        for address in stored.addresses.iter() {
            assert_eq!(address.last_seen().is_some(), address.address() == &dialled);
        }

        // A pong from a peer that is not stored adds no row
        let unknown = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        peer_manager
            .record_liveness_pong(&unknown.node_id, Some((ConnectionDirection::Outbound, dialled)), latency)
            .await
            .unwrap();
        assert!(peer_manager.find_by_node_id(&unknown.node_id).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn it_correctly_merges_old_and_new_address_claims() {
        // Create a PeerManager and a test peer
        let peer_manager = create_peer_manager();
        let mut peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);

        // Add the original peer to the database
        peer_manager.add_or_update_peer(peer.clone()).await.unwrap();

        // Verify that the peer from the database has consistent claim timestamps
        let claim_1_time = validate_claim_bump_by_newer(&peer_manager, &peer, None, 1).await;

        // Create a new claim with the same addresses but a new timestamp
        tokio::time::sleep(Duration::from_millis(150)).await; // Sleep to ensure different timestamp
        let peer_addresses = peer
            .addresses
            .addresses()
            .iter()
            .map(|a| a.address().clone())
            .collect::<Vec<_>>();
        let peer_address_source = create_peer_address_source_with_claim(peer_addresses.clone(), peer.features);
        // Update the peer's addresses with a new claim
        peer.addresses
            .add_or_update_addresses(&peer_addresses, &peer_address_source);

        // Update the peer in the database
        peer_manager.add_or_update_peer(peer.clone()).await.unwrap();

        // Assert that the updated peer from the database has the new claim timestamp and that it is consistent
        let claim_2_time = validate_claim_bump_by_newer(&peer_manager, &peer, Some(claim_1_time), 1).await;

        // Create a total new set addresses and claim with a new timestamp for the same peer
        tokio::time::sleep(Duration::from_millis(150)).await; // Sleep to ensure different timestamp
        let mut update_peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        update_peer.node_id = peer.node_id.clone();
        update_peer.public_key = peer.public_key.clone();

        // Add the updated peer to the database
        peer_manager.add_or_update_peer(update_peer.clone()).await.unwrap();

        // Assert that the database still contains only one peer and that the peer from the database has the new claim
        // timestamp and that it is consistent
        let _claim_3_time = validate_claim_bump_by_newer(&peer_manager, &update_peer, Some(claim_2_time), 1).await;

        // Update the peer in the database with the old peer (which has an older claim timestamp)
        // This should NOT update the claim timestamp
        peer_manager.add_or_update_peer(peer.clone()).await.unwrap();

        // Assert that the database still contains only one peer with the latest claim and addresses
        let _claim_3_time = validate_claim_bump_by_newer(&peer_manager, &update_peer, Some(claim_2_time), 1).await;
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 8)]
    async fn test_concurrent_add_or_update_and_get_random_peers() {
        let peer_manager = create_peer_manager();
        let num_peers = 75;
        let num_write_tasks = 20;
        let num_read_tasks = 1500;
        let n = 100;

        // Spawn tasks to concurrently add peers and update their stats
        let add_tasks: Vec<_> = (0..num_write_tasks)
            .map(|_| {
                let peer_manager = peer_manager.clone();
                tokio::spawn(async move {
                    let mut peers_to_update_last_seen = Vec::new();
                    let mut peers_to_set_metadata = Vec::new();
                    for i in 0..num_peers {
                        let peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
                        if i % 7 == 0 {
                            peers_to_update_last_seen.push(peer.clone());
                        }
                        if i % 11 == 0 {
                            peers_to_set_metadata.push(peer.clone());
                        }
                        peers_to_update_last_seen.push(peer.clone());
                        peer_manager.add_or_update_peer(peer).await.unwrap();
                        tokio::time::sleep(Duration::from_micros(rand::random::<u64>() % 100)).await;
                    }
                    for peer in &mut peers_to_update_last_seen {
                        let addresses = peer.addresses.addresses().to_vec();
                        peer.addresses.mark_last_seen_now(addresses[0].address());
                        peer_manager.add_or_update_peer(peer.clone()).await.unwrap();
                        tokio::time::sleep(Duration::from_micros(rand::random::<u64>() % 100)).await;
                    }
                    for (key, peer) in peers_to_set_metadata.iter().enumerate() {
                        peer_manager
                            .set_peer_metadata(
                                &peer.node_id,
                                u8::try_from(key % usize::from(u8::MAX)).unwrap_or_default(),
                                vec![1, 2, 3],
                            )
                            .await
                            .unwrap();
                        tokio::time::sleep(Duration::from_micros(rand::random::<u64>() % 100)).await;
                    }
                    Ok::<_, PeerManagerError>(())
                })
            })
            .collect();

        // Spawn tasks to concurrently fetch random peers
        let get_tasks: Vec<_> = (0..num_read_tasks)
            .map(|_| {
                let peer_manager = peer_manager.clone();
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_micros(rand::random::<u64>() % 100)).await;
                    let _random_peers = peer_manager.random_peers(n, &[], None, false).await.unwrap();
                    tokio::time::sleep(Duration::from_micros(rand::random::<u64>() % 100)).await;
                    let _total_peers = peer_manager.count().await;
                    Ok::<_, PeerManagerError>(())
                })
            })
            .collect();

        // Wait for all tasks to complete
        let all_tasks = add_tasks.into_iter().chain(get_tasks);

        for (i, task) in all_tasks.enumerate() {
            match task.await {
                Ok(Ok(_)) => { /* success */ },
                Ok(Err(e)) => panic!("Task {i} failed with PeerManagerError: {e:?}"),
                Err(e) => panic!("Task {i} panicked: {e:?}"),
            }
        }

        // Do one final read
        tokio::time::sleep(Duration::from_micros(rand::random::<u64>() % 100)).await;
        let random_peers = peer_manager.random_peers(n, &[], None, false).await.unwrap();
        let total_peers = peer_manager.count().await;
        assert_eq!(total_peers, num_peers * num_write_tasks);
        assert!(random_peers.len() <= n);
    }

    /// Covers the mechanism `ConnectivityManagerActor::retry_ban_persistence` relies on to avoid resurrecting a
    /// ban an operator has deliberately lifted: `ban_generation` establishes a baseline, `unban_peer` must bump
    /// it (so a retry snapshotted before the unban sees a mismatch and abandons rather than writes), and an
    /// unrelated peer's generation must be untouched.
    #[tokio::test]
    async fn unban_peer_bumps_the_ban_generation() {
        let peer_manager = create_peer_manager();
        let node_id = node_id::random();
        let other_node_id = node_id::random();

        let baseline = peer_manager.ban_generation(&node_id);
        let other_baseline = peer_manager.ban_generation(&other_node_id);

        // Idempotent per `unban_peer`'s own doc comment - the peer need not actually be banned in the database
        // for this to matter, since the scenario being guarded against is precisely a retry whose *own* ban
        // write has not landed yet.
        peer_manager.unban_peer(&node_id).await.unwrap();

        assert_ne!(
            peer_manager.ban_generation(&node_id),
            baseline,
            "unban_peer must bump the generation so a pending retry snapshotted before it can detect the change"
        );
        assert_eq!(
            peer_manager.ban_generation(&other_node_id),
            other_baseline,
            "unban_peer must not bump any other peer's generation"
        );
    }

    /// Regression test for the resurrection bug in the *previous* version of the oldest-eviction hysteresis: a
    /// missing entry at re-check time must never be read as "unchanged". With a per-peer counter restarting at 0,
    /// `ban_generation` (insert-on-read) re-inserted a fresh 0 on a miss, which compared equal to a first-ever
    /// baseline of 0, letting a retry whose entry was evicted mid-flight
    /// resurrect a ban an operator had since lifted. `ban_generation_if_tracked` exists so the retry's re-check
    /// (`retry_ban_persistence`) can tell the two apart and treat the miss as "abandon", not "proceed".
    #[tokio::test]
    async fn ban_generation_if_tracked_never_reads_a_missing_entry_as_unchanged() {
        let peer_manager = create_peer_manager();
        let node_id = node_id::random();

        // Untracked from the start: no baseline has ever been captured for this peer.
        assert_eq!(peer_manager.ban_generation_if_tracked(&node_id), None);

        // Capture a baseline exactly as `ban_peer` does when it schedules a retry.
        let expected_generation = peer_manager.ban_generation(&node_id);
        assert_eq!(
            peer_manager.ban_generation_if_tracked(&node_id),
            Some(expected_generation)
        );

        // Simulate the entry being evicted mid-retry - directly, since provoking a real eviction needs 512+
        // other, more-recently-touched entries and this only needs to exercise the re-check, not the sweep
        // (covered separately by `maybe_prune_ban_generations_evicts_oldest_down_to_target_when_over_threshold`).
        peer_manager.ban_generations.lock().unwrap().remove(&node_id);

        // This is `retry_ban_persistence`'s exact re-check expression. It must reject the missing entry.
        assert_ne!(
            peer_manager.ban_generation_if_tracked(&node_id),
            Some(expected_generation),
            "a missing entry must never compare equal to a captured baseline"
        );
        assert_eq!(
            peer_manager.ban_generation_if_tracked(&node_id),
            None,
            "ban_generation_if_tracked must never re-insert on a miss - calling it must not be observable as a              write"
        );
    }

    /// `unban_all_peers` must bump every tracked peer's generation, including one that was only ever read via
    /// `ban_generation` (the case a real pending retry is in - see that method's doc comment for why the read
    /// itself plants a tracked entry) and never individually unbanned before.
    #[tokio::test]
    async fn unban_all_peers_bumps_every_tracked_generation() {
        let peer_manager = create_peer_manager();
        let read_only_node_id = node_id::random();
        let previously_unbanned_node_id = node_id::random();

        let read_only_baseline = peer_manager.ban_generation(&read_only_node_id);
        peer_manager.unban_peer(&previously_unbanned_node_id).await.unwrap();
        let previously_unbanned_baseline = peer_manager.ban_generation(&previously_unbanned_node_id);

        peer_manager.unban_all_peers().await.unwrap();

        assert_ne!(
            peer_manager.ban_generation(&read_only_node_id),
            read_only_baseline,
            "unban_all_peers must bump a peer's generation even if it was only ever read, never individually              unbanned before"
        );
        assert_ne!(
            peer_manager.ban_generation(&previously_unbanned_node_id),
            previously_unbanned_baseline,
            "unban_all_peers must bump a peer's generation again even if it was already bumped once before"
        );
    }

    /// Generation values are never reused, so a snapshot taken before a peer's entry was pruned can never match the
    /// entry that replaces it - whether that is re-created by a read or by an unban
    #[tokio::test]
    async fn a_re_created_ban_generation_never_matches_an_old_snapshot() {
        let peer_manager = create_peer_manager();
        let node_id = node_id::random();

        peer_manager.unban_peer(&node_id).await.unwrap();
        let snapshot = peer_manager.ban_generation(&node_id);

        // Pruned, then re-created by an unban
        peer_manager.forget_ban_generation_for_test(&node_id);
        peer_manager.unban_peer(&node_id).await.unwrap();
        assert_ne!(peer_manager.ban_generation_if_tracked(&node_id), Some(snapshot));

        // Pruned, then re-created by a read
        let snapshot = peer_manager.ban_generation(&node_id);
        peer_manager.forget_ban_generation_for_test(&node_id);
        assert_ne!(peer_manager.ban_generation(&node_id), snapshot);
    }

    /// Regression test for the hysteresis in `maybe_prune_ban_generations`: once a sweep actually runs and
    /// dropping TTL-expired entries alone is not enough, it must evict the oldest-by-`touched_at` entries down
    /// to `BAN_GENERATION_PRUNE_TARGET` - not merely to just-under `BAN_GENERATION_PRUNE_THRESHOLD` - and it
    /// must evict exactly the oldest ones, never a newer entry while an older one survives.
    #[test]
    fn maybe_prune_ban_generations_evicts_oldest_down_to_target_when_over_threshold() {
        let now = Instant::now();
        let total = BAN_GENERATION_PRUNE_THRESHOLD + 5;
        let mut generations: HashMap<NodeId, BanGenerationEntry> = HashMap::with_capacity(total);
        // Larger `i` => touched further in the past => older. None are anywhere near `BAN_GENERATION_TTL`
        // (an hour) old, so the TTL stage alone must find nothing to remove and the oldest-by-age stage must be
        // what does the work.
        let mut by_age = Vec::with_capacity(total);
        for i in 0..total {
            let node_id = node_id::random();
            let touched_at = now.checked_sub(Duration::from_millis(i as u64)).unwrap_or(now);
            generations.insert(node_id.clone(), BanGenerationEntry {
                generation: 0,
                touched_at,
            });
            by_age.push(node_id);
        }
        // `by_age` was pushed in strictly decreasing recency order (i = 0 is newest), so it is already sorted
        // oldest-last; reverse it to oldest-first to match what the sweep should evict first.
        by_age.reverse();

        PeerManager::maybe_prune_ban_generations(&mut generations);

        assert_eq!(
            generations.len(),
            BAN_GENERATION_PRUNE_TARGET,
            "a sweep that needed the oldest-eviction stage must bring the map down to exactly the target, not              merely under the threshold"
        );

        let evicted_count = total - BAN_GENERATION_PRUNE_TARGET;
        for node_id in &by_age[..evicted_count] {
            assert!(
                !generations.contains_key(node_id),
                "one of the oldest entries was not evicted"
            );
        }
        for node_id in &by_age[evicted_count..] {
            assert!(
                generations.contains_key(node_id),
                "a newer entry was evicted while an older one survived"
            );
        }
    }

    /// Story 20.15b: after `ensure_address_tables`, with no draw before it, a row reached before the start is tried
    #[tokio::test]
    async fn story_20_15b_a_reached_row_is_tried_after_the_first_load_without_any_draw() {
        let pm = create_peer_manager();
        let reached = table_peer("/ip4/50.1.0.1/tcp/18189", true);
        pm.add_or_update_peer(reached.clone()).await.unwrap();
        assert!(!pm.is_tried(&reached.node_id), "nothing is loaded yet");
        pm.ensure_address_tables().await.unwrap();
        assert!(pm.is_tried(&reached.node_id));
        // A second call loads nothing again
        pm.ensure_address_tables().await.unwrap();
        assert_eq!(pm.address_table_sizes(), (1, 0));
    }

    fn table_peer(address: &str, reached: bool) -> Peer {
        let mut peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        let address: Multiaddr = address.parse().unwrap();
        peer.addresses = MultiaddressesWithStats::from_addresses_with_source(vec![address.clone()], &PeerAddressSource::Config);
        if reached {
            peer.addresses.mark_last_seen_now(&address);
        }
        peer
    }

    /// Story 20.15b: the tables are filled from the database. A row this node reached before the start is in tried, every other row in
    /// new; a row that arrives after the first load is in new whatever its address says; and a pool draw takes it from the tables
    /// (never a banned row, never an excluded one).
    #[tokio::test]
    async fn story_20_15b_the_tables_are_filled_from_the_database_and_a_draw_takes_from_them() {
        let pm = create_peer_manager();
        let reached = table_peer("/ip4/50.1.0.1/tcp/18189", true);
        let unreached = table_peer("/ip4/50.2.0.1/tcp/18189", false);
        let mut banned = table_peer("/ip4/50.3.0.1/tcp/18189", true);
        banned.banned_until = Some(chrono::Utc::now().naive_utc() + chrono::Duration::hours(1));
        for p in [&reached, &unreached, &banned] {
            pm.add_or_update_peer(p.clone()).await.unwrap();
        }
        pm.sync_address_tables().await.unwrap();
        assert!(pm.is_tried(&reached.node_id));
        assert!(!pm.is_tried(&unreached.node_id));
        assert_eq!(pm.address_table_sizes(), (1, 1), "a banned row is in neither table");

        let late = table_peer("/ip4/50.4.0.1/tcp/18189", true);
        pm.add_or_update_peer(late.clone()).await.unwrap();
        pm.sync_address_tables().await.unwrap();
        assert!(!pm.is_tried(&late.node_id), "only the first load puts a reached row in tried");

        let drawn = pm.pool_candidates(10, &[], false).await.unwrap();
        let drawn_ids: Vec<_> = drawn.iter().map(|p| p.node_id.clone()).collect();
        assert_eq!(drawn_ids.len(), 3);
        assert!(!drawn_ids.contains(&banned.node_id));
        let excluded = pm.pool_candidates(10, &[reached.node_id.clone()], false).await.unwrap();
        assert!(excluded.iter().all(|p| p.node_id != reached.node_id));
        assert_eq!(excluded.len(), 2);
    }

    /// Story 20.15b (DW-1127): rows taken over local or onion connections (a source that is a peer, not an address range) share ONE source
    /// in the new table, and so one bound, however many such peers there are. A source that is an address range has its own bound, and a
    /// flood of rows from one range, however many identities, holds at most `MAX_NEW_SLOTS_PER_SOURCE` slots.
    #[tokio::test]
    async fn story_20_15b_non_range_sources_share_one_bucket_and_a_range_cannot_fill_the_new_table() {
        use crate::peer_manager::address_tables::MAX_NEW_SLOTS_PER_SOURCE;
        // Every source is a different peer on a local or onion connection: 150 sources, 4 rows each. The database holds 100 unreached rows
        // per source (the quota of Story 20.2), the tables hold at most one source's share of the new table for all of them together.
        // Story 20.15c: claimed rows, as a remote peer's are. A `Config` row files under `seed` and would not reach this bound.
        let pm = create_peer_manager();
        for source in 0..150 {
            for row in 0..4 {
                let peer = claimed_peer(&format!("/ip4/{}.{}.0.1/tcp/18189", 20 + source / 200, source % 200 + row), false);
                pm.add_or_update_peer_from_source(peer, format!("peer:{source:040x}")).await.unwrap();
            }
        }
        pm.sync_address_tables().await.unwrap();
        let (tried, new) = pm.address_table_sizes();
        assert_eq!(tried, 0);
        assert!(new > 0 && new <= MAX_NEW_SLOTS_PER_SOURCE, "{new} rows from 150 local or onion sources, over one source's bound");

        // One range as the source, 1,000 identities. These are `Config` rows, so since Story 20.15c they bound the seed slots; the range
        // source's own bound is in `story_20_15c_a_claimed_external_range_flood_keeps_the_20_15b_bound_through_the_database`.
        let pm = create_peer_manager();
        for i in 0..1_000 {
            let peer = table_peer(&format!("/ip4/66.{}.{}.1/tcp/18189", i % 200, i / 200), false);
            pm.add_or_update_peer_from_source(peer, "range:ip4:66.6".to_string()).await.unwrap();
        }
        pm.sync_address_tables().await.unwrap();
        let (_, new) = pm.address_table_sizes();
        assert!(new > 0 && new <= MAX_NEW_SLOTS_PER_SOURCE, "{new} rows from one range, over its bound");
    }

    /// Story 20.16 (D-834, N-5; DW-416): a pinned peer is never banned, by either door, and the refusal is a no-op that says so; an unpinned
    /// peer is banned as before. The unconfigured manager pins nothing and refuses no connection.
    #[tokio::test]
    async fn story_20_16_a_pinned_peer_cannot_be_banned_and_an_unpinned_one_can() {
        let pm = create_peer_manager();
        let pinned = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        let other = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        pm.add_or_update_peer(pinned.clone()).await.unwrap();
        pm.add_or_update_peer(other.clone()).await.unwrap();

        // the control: nothing configured, nothing pinned, nothing refused
        assert!(pm.pinned_peers().is_empty() && !pm.is_connect_only());
        assert!(!pm.is_pinned(&pinned.node_id) && !pm.connect_only_refuses(&pinned.node_id));

        pm.set_pinned_peers(vec![pinned.clone()]).unwrap();
        assert!(pm.is_pinned(&pinned.node_id));
        // a ban-worthy event, by node id and by public key
        pm.ban_peer_by_node_id(&pinned.node_id, Duration::from_secs(3600), "flood".to_string()).await.unwrap();
        assert!(!pm.is_peer_banned(&pinned.node_id).await.unwrap(), "a pinned peer is not banned by node id");
        pm.ban_peer(&pinned.public_key, Duration::from_secs(3600), "bad handshake".to_string()).await.unwrap();
        assert!(!pm.is_peer_banned(&pinned.node_id).await.unwrap(), "a pinned peer is not banned by public key");
        // an unpinned peer is
        pm.ban_peer_by_node_id(&other.node_id, Duration::from_secs(3600), "flood".to_string()).await.unwrap();
        assert!(pm.is_peer_banned(&other.node_id).await.unwrap());

        // connect-only is off: nothing is refused even with a pinned list
        assert!(!pm.connect_only_refuses(&other.node_id));
        pm.set_connect_only(true);
        assert!(pm.connect_only_refuses(&other.node_id), "a stranger is refused in connect-only mode");
        assert!(!pm.connect_only_refuses(&pinned.node_id), "a pinned peer is not");
        pm.set_connect_only(false);
        assert!(!pm.connect_only_refuses(&other.node_id));
    }

    /// Story 20.16: more than `MAX_PINNED_PEERS` is refused, and the earlier list stands.
    #[tokio::test]
    async fn story_20_16_the_pinned_list_is_capped() {
        let pm = create_peer_manager();
        let peers: Vec<Peer> = (0..=MAX_PINNED_PEERS).map(|_| create_test_peer(false, PeerFeatures::COMMUNICATION_NODE)).collect();
        pm.set_pinned_peers(peers[..MAX_PINNED_PEERS].to_vec()).unwrap();
        assert!(pm.set_pinned_peers(peers.clone()).is_err());
        assert_eq!(pm.pinned_peers().len(), MAX_PINNED_PEERS, "a refused list changes nothing");
    }

    // ---- Story 20.15c (D-927): a fresh network's seed enters the tables ----------------------------------------------

    /// A peer whose one address came with a claim of its own (never "configured")
    fn claimed_peer(address: &str, reached: bool) -> Peer {
        let mut peer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        let address: Multiaddr = address.parse().unwrap();
        let source = create_peer_address_source_with_claim(vec![address.clone()], PeerFeatures::COMMUNICATION_NODE);
        peer.addresses = MultiaddressesWithStats::from_addresses_with_source(vec![address.clone()], &source);
        if reached {
            peer.addresses.mark_last_seen_now(&address);
        }
        peer
    }

    /// A seed as the seed loader builds it: configured addresses and the SEED flag
    fn seed_peer(address: &str) -> Peer {
        let mut peer = table_peer(address, false);
        peer.add_flags(PeerFlags::SEED);
        peer
    }

    #[tokio::test]
    async fn story_20_15c_a_loopback_configured_seed_is_in_new_after_a_sync_and_pool_candidates_returns_it() {
        let pm = create_peer_manager();
        assert!(!pm.admits_test_addresses(), "the production configuration");
        let seed = seed_peer("/ip4/127.0.0.1/tcp/18189");
        pm.add_or_update_peer(seed.clone()).await.unwrap();
        pm.sync_address_tables().await.unwrap();
        assert_eq!(pm.address_table_sizes(), (0, 1));
        let drawn = pm.pool_candidates(8, &[], false).await.unwrap();
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].node_id, seed.node_id);
        assert_eq!(
            drawn[0].addresses.address_iter().map(ToString::to_string).collect::<Vec<_>>(),
            vec!["/ip4/127.0.0.1/tcp/18189".to_string()]
        );
    }

    #[tokio::test]
    async fn story_20_15c_on_a_production_configuration_a_private_row_that_is_not_a_configured_seed_stays_out_of_both_tables()
    {
        let pm = create_peer_manager();
        let relayer = create_test_peer(false, PeerFeatures::COMMUNICATION_NODE);
        pm.add_or_update_peer(relayer.clone()).await.unwrap();
        // The relayer is public and the control: it is the one row the tables take
        for (i, address) in ["127.0.0.1", "10.0.0.7", "192.168.3.4", "169.254.169.254"].iter().enumerate() {
            let port = 18_000 + i * 10;
            let claimed = |n: usize| claimed_peer(&format!("/ip4/{address}/tcp/{}", port + n), false);
            // Gossiped
            pm.add_or_update_peer_relayed_by(claimed(0), &relayer.node_id).await.unwrap();
            // A hostile peer-sync reply with a forged source
            for (n, forged) in ["range:ip4:66.6", "config", "", "seed"].iter().enumerate() {
                pm.add_or_update_peer_from_source(claimed(1 + n), (*forged).to_string())
                    .await
                    .unwrap();
            }
            // An inbound connection, its row also marked reached
            let inbound = claimed_peer(&format!("/ip4/{address}/tcp/{}", port + 5), true);
            pm.add_or_update_connected_peer(inbound, "peer:aa".to_string()).await.unwrap();
            // And a row with no source at all, as the node itself adds one
            pm.add_or_update_peer(claimed(6)).await.unwrap();
        }
        for round in 0..2 {
            pm.sync_address_tables().await.unwrap();
            let (tried, new) = pm.address_table_sizes();
            assert_eq!(tried + new, 1, "round {round}: only the public relayer is in a table");
            assert!(pm.is_tried(&relayer.node_id));
        }
        let drawn = pm.pool_candidates(50, std::slice::from_ref(&relayer.node_id), false).await.unwrap();
        assert!(drawn.is_empty(), "{} private rows drawn", drawn.len());
        assert!(pm.feeler_candidate(&[]).await.unwrap().is_none());
    }

    #[tokio::test]
    async fn story_20_15c_a_remote_write_cannot_make_an_address_configured_or_keep_it_so() {
        let pm = create_peer_manager();
        let seed = seed_peer("/ip4/127.0.0.1/tcp/18189");
        pm.add_or_update_peer(seed.clone()).await.unwrap();

        // The seed's own claim carries the configured address and another private one
        let own: Multiaddr = "/ip4/127.0.0.1/tcp/18189".parse().unwrap();
        let other: Multiaddr = "/ip4/10.0.0.1/tcp/18189".parse().unwrap();
        let addresses = vec![own.clone(), other.clone()];
        let source = create_peer_address_source_with_claim(addresses.clone(), PeerFeatures::COMMUNICATION_NODE);
        let mut claim = seed.clone();
        claim.addresses = MultiaddressesWithStats::from_addresses_with_source(addresses, &source);
        pm.add_or_update_connected_peer(claim, "peer:aa".to_string()).await.unwrap();
        // Another peer claims the seed's address
        let copycat = claimed_peer("/ip4/127.0.0.1/tcp/18189", false);
        pm.add_or_update_peer_from_source(copycat.clone(), "config".to_string()).await.unwrap();

        let stored = pm.find_by_node_id(&seed.node_id).await.unwrap().unwrap();
        for a in stored.addresses.addresses() {
            assert_eq!(a.source().is_config(), a.address() == &own, "{}", a.address());
        }
        assert!(stored.addresses.addresses().iter().any(|a| a.address() == &own));
        let copied = pm.find_by_node_id(&copycat.node_id).await.unwrap().unwrap();
        assert!(copied.addresses.addresses().iter().all(|a| !a.source().is_config()));

        pm.sync_address_tables().await.unwrap();
        assert_eq!(pm.address_table_sizes(), (0, 1), "the seed alone");
        let drawn = pm.pool_candidates(8, &[], false).await.unwrap();
        assert_eq!(drawn.len(), 1);
        assert_eq!(drawn[0].node_id, seed.node_id);
    }

    #[tokio::test]
    async fn story_20_15c_every_20_15b_bound_holds_with_test_addresses_allowed() {
        use crate::peer_manager::address_tables::{MAX_NEW_SLOTS_PER_SOURCE, MAX_TRIED_SLOTS_PER_GROUP};
        const HONEST: usize = 40;
        const DRAWS: usize = 200;
        const POOL: usize = 12;
        let db_connection = DbConnection::connect_temp_file_and_migrate(MIGRATIONS).unwrap();
        let peers_db = PeerDatabaseSql::new(
            db_connection,
            &create_test_peer(false, PeerFeatures::COMMUNICATION_NODE),
        )
        .unwrap();
        let pm = PeerManager::new_with_config(peers_db, TransportProtocol::get_all(), PeerManagerConfig {
            admit_test_addresses: true,
            ..Default::default()
        })
        .unwrap();
        let mut honest = HashSet::new();
        for range in 0..HONEST {
            for i in 0..8 {
                let peer = claimed_peer(&format!("/ip4/50.{range}.{i}.1/tcp/18189"), i < 4);
                honest.insert(peer.node_id.clone());
                pm.add_or_update_peer_from_source(peer, format!("range:ip4:50.{range}")).await.unwrap();
            }
        }
        // One range of loopback rows, half of them reached, from eight local sources
        let mut attacker = HashSet::new();
        for i in 0..800usize {
            let peer = claimed_peer(&format!("/ip4/127.0.{}.{}/tcp/18189", i / 250, i % 250 + 1), i % 2 == 0);
            attacker.insert(peer.node_id.clone());
            pm.add_or_update_peer_from_source(peer, format!("peer:{:040x}", i % 8)).await.unwrap();
        }
        pm.sync_address_tables().await.unwrap();
        let attacker_tried = attacker.iter().filter(|id| pm.is_tried(id)).count();
        let (tried, new) = pm.address_table_sizes();
        let honest_tried = honest.iter().filter(|id| pm.is_tried(id)).count();
        assert!(attacker_tried > 0 && attacker_tried <= MAX_TRIED_SLOTS_PER_GROUP, "{attacker_tried} tried slots");
        let attacker_new = {
            let tables = pm.lock_tables();
            attacker.iter().filter(|id| tables.is_new(id)).count()
        };
        assert!(attacker_new > 0 && attacker_new <= MAX_NEW_SLOTS_PER_SOURCE, "{attacker_new} new slots");
        assert!(tried >= honest_tried + attacker_tried && new >= attacker_new);

        let mut taken = 0usize;
        for _ in 0..DRAWS {
            let drawn = pm.pool_candidates(POOL, &[], false).await.unwrap();
            assert_eq!(drawn.len(), POOL);
            taken += drawn.iter().filter(|p| attacker.contains(&p.node_id)).count();
        }
        let share = taken as f64 / (DRAWS * POOL) as f64;
        let bound = 1.0 / (1 + HONEST) as f64 + 0.04;
        assert!(share <= bound, "share {share:.3} over the bound {bound:.3}");
    }

    /// The 20.15b bound through the database path with claimed rows (a `Config` row files under `seed`, so the older
    /// fixtures built with `Config` no longer reach the hashed buckets this way)
    #[tokio::test]
    async fn story_20_15c_a_claimed_external_range_flood_keeps_the_20_15b_bound_through_the_database() {
        use crate::peer_manager::address_tables::{MAX_NEW_SLOTS_PER_SOURCE, MAX_TRIED_SLOTS_PER_GROUP};
        let pm = create_peer_manager();
        let mut attacker = Vec::new();
        for i in 0..800usize {
            let peer = claimed_peer(&format!("/ip4/66.6.{}.{}/tcp/18189", i / 250, i % 250 + 1), i % 2 == 0);
            attacker.push(peer.node_id.clone());
            pm.add_or_update_peer_from_source(peer, "range:ip4:66.6".to_string())
                .await
                .unwrap();
        }
        pm.sync_address_tables().await.unwrap();
        let tables = pm.lock_tables();
        let tried = attacker.iter().filter(|id| tables.is_tried(id)).count();
        let new = attacker.iter().filter(|id| tables.is_new(id)).count();
        assert!(tried > 0 && tried <= MAX_TRIED_SLOTS_PER_GROUP, "{tried} tried slots");
        assert!(new > 0 && new <= MAX_NEW_SLOTS_PER_SOURCE, "{new} new slots");
    }

    /// A loopback address first learned by claim, then configured by the operator: it becomes configured
    #[tokio::test]
    async fn story_20_15c_a_claimed_address_becomes_configured_when_the_operator_names_it() {
        let pm = create_peer_manager();
        let claimed = claimed_peer("/ip4/127.0.0.1/tcp/18189", false);
        pm.add_or_update_peer_from_source(claimed.clone(), "peer:aa".to_string())
            .await
            .unwrap();
        pm.sync_address_tables().await.unwrap();
        assert_eq!(pm.address_table_sizes(), (0, 0));

        let mut seed = claimed.clone();
        seed.addresses = MultiaddressesWithStats::from_addresses_with_source(
            vec!["/ip4/127.0.0.1/tcp/18189".parse().unwrap()],
            &PeerAddressSource::Config,
        );
        seed.add_flags(PeerFlags::SEED);
        pm.add_or_update_peer(seed).await.unwrap();
        pm.sync_address_tables().await.unwrap();
        assert_eq!(pm.address_table_sizes(), (0, 1));
    }
}
