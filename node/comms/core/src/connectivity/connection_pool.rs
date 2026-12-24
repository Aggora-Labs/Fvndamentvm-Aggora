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

use std::{cmp, collections::HashMap, fmt, net::IpAddr, time::Duration};

use nom::lib::std::collections::hash_map::Entry;

use crate::{Minimized, PeerConnection, connection_manager::ConnectionDirection, peer_manager::NodeId};

/// Status type for connections
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectionStatus {
    NotConnected,
    Connecting,
    Connected,
    Retrying,
    Failed,
    Disconnected(Minimized),
}

impl ConnectionStatus {
    pub fn is_connected(self) -> bool {
        matches!(self, ConnectionStatus::Connected)
    }
}

impl fmt::Display for ConnectionStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Connection state. This struct holds the PeerConnection handle if currently or previously connected.
#[derive(Debug, Clone)]
pub struct PeerConnectionState {
    node_id: NodeId,
    connection: Option<PeerConnection>,
    status: ConnectionStatus,
}

impl PeerConnectionState {
    pub fn connection(&self) -> Option<&PeerConnection> {
        self.connection.as_ref()
    }

    /// Return true if the underlying connection exists and is connected, otherwise false
    pub fn is_connected(&self) -> bool {
        self.status.is_connected() && self.connection().is_some_and(|c| c.is_connected())
    }

    pub fn connection_mut(&mut self) -> Option<&mut PeerConnection> {
        self.connection.as_mut()
    }

    pub fn into_connection(self) -> Option<PeerConnection> {
        self.connection
    }

    pub fn status(&self) -> ConnectionStatus {
        self.status
    }

    pub fn node_id(&self) -> &NodeId {
        &self.node_id
    }

    fn connected(conn: PeerConnection) -> Self {
        Self {
            node_id: conn.peer_node_id().clone(),
            connection: Some(conn),
            status: ConnectionStatus::Connected,
        }
    }

    fn set_connection(&mut self, conn: PeerConnection) {
        self.connection = Some(conn);
    }
}

impl fmt::Display for PeerConnectionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}, Status = {}",
            self.connection()
                .map(ToString::to_string)
                .unwrap_or_else(|| self.node_id.to_string()),
            self.status()
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct ConnectionPool {
    connections: HashMap<NodeId, PeerConnectionState>,
}

impl ConnectionPool {
    pub fn new() -> Self {
        Default::default()
    }

    pub fn contains(&mut self, node_id: &NodeId) -> bool {
        self.connections.contains_key(node_id)
    }

    pub fn insert_connection(&mut self, conn: PeerConnection) -> ConnectionStatus {
        match self.connections.entry(conn.peer_node_id().clone()) {
            Entry::Occupied(mut entry) => {
                let entry_mut = entry.get_mut();
                entry_mut.status = if conn.is_connected() {
                    ConnectionStatus::Connected
                } else {
                    ConnectionStatus::Disconnected(Minimized::No)
                };
                entry_mut.set_connection(conn);
                entry_mut.status
            },
            Entry::Vacant(entry) => entry.insert(PeerConnectionState::connected(conn)).status,
        }
    }

    #[inline]
    pub fn get(&self, node_id: &NodeId) -> Option<&PeerConnectionState> {
        self.connections.get(node_id)
    }

    #[inline]
    pub fn get_mut(&mut self, node_id: &NodeId) -> Option<&mut PeerConnectionState> {
        self.connections.get_mut(node_id)
    }

    pub fn all(&self) -> Vec<&PeerConnectionState> {
        self.connections.values().collect()
    }

    pub fn get_connection(&self, node_id: &NodeId) -> Option<&PeerConnection> {
        self.get(node_id).and_then(|c| c.connection())
    }

    pub fn get_connection_mut(&mut self, node_id: &NodeId) -> Option<&mut PeerConnection> {
        self.get_mut(node_id).and_then(|c| c.connection_mut())
    }

    pub fn get_connection_status(&self, node_id: &NodeId) -> ConnectionStatus {
        self.get(node_id)
            .map(|c| c.status())
            .unwrap_or(ConnectionStatus::NotConnected)
    }

    /// Returns the connections the reaper should close: the inactive outbound connections above
    /// `outbound_threshold` outbound connections, and the inbound connections above `inbound_soft_limit`
    /// inbound connections. Each direction is counted and reaped on its own, so a flood of inbound connections can
    /// never push out the outbound connections this node chose.
    ///
    /// A connection is inactive if it is older than `min_age` and looks idle, or if it is write stalled whatever its
    /// age and use (a stalled connection's substream and handle counts say nothing about whether it is useful, and
    /// the data yamux holds for it is not freed until it closes). Write-stalled connections go first, then the
    /// oldest idle ones. Connections pinned by a strong handle, and those of the peers in `keep` (the allow list), are
    /// never returned.
    ///
    /// Story 20.18 (E13): ABOVE the inbound soft limit, inbound connections are chosen by SOURCE SHARE before age. A
    /// source is the listener's per-source key (an IPv4 address or an IPv6 /64); its share is the number of connected
    /// inbound connections it holds, pinned ones included. In this order, until the excess is covered:
    /// 1. write-stalled connections (largest share first, then oldest);
    /// 2. while some source's share is above one: a connection of the source with the largest share (equal shares: the
    ///    one whose next connection is oldest), its idle ones oldest first and then its busy ones oldest first,
    ///    whatever their age;
    /// 3. the rest by the old rule: idle and older than `min_age`, oldest first.
    ///
    /// A connection with no source key (loopback, an exempt CIDR, the Tor group, memory) has no share: only 1 and 3
    /// apply to it. Below the limit nothing is reaped, and outbound reaping is unchanged.
    pub fn get_reapable_connections_mut(
        &mut self,
        outbound_threshold: usize,
        inbound_soft_limit: usize,
        min_age: Duration,
        keep: &[NodeId],
    ) -> Vec<&mut PeerConnection> {
        let excess_outbound = self.count_connected_outbound().saturating_sub(outbound_threshold);
        let excess_inbound = self.count_connected_inbound().saturating_sub(inbound_soft_limit);
        if excess_outbound == 0 && excess_inbound == 0 {
            return Vec::new();
        }

        let mut outbound = Vec::new();
        let mut inbound = Vec::new();
        let mut shares = HashMap::new();
        for conn in self.connections.values_mut().filter_map(|c| c.connection_mut()) {
            if !conn.is_connected() {
                continue;
            }
            // A pinned connection is never returned, but it is part of its source's share
            if let Some(source) = conn.inbound_source() {
                let share: &mut usize = shares.entry(source).or_default();
                *share = share.saturating_add(1);
            }
            if conn.is_strongly_held() || keep.contains(conn.peer_node_id()) {
                continue;
            }
            match conn.direction() {
                ConnectionDirection::Outbound => outbound.push(conn),
                ConnectionDirection::Inbound => inbound.push(conn),
            }
        }

        let mut reapable = Self::inactive_first(outbound, min_age);
        reapable.truncate(excess_outbound);
        if excess_inbound > 0 {
            reapable.extend(Self::largest_share_first(inbound, shares, excess_inbound, min_age));
        }
        reapable
    }

    // Story 20.18: the `excess` inbound connections to close, in the order documented on
    // `get_reapable_connections_mut`. `shares` holds the number of connections of each source.
    fn largest_share_first(
        connections: Vec<&mut PeerConnection>,
        mut shares: HashMap<IpAddr, usize>,
        excess: usize,
        min_age: Duration,
    ) -> Vec<&mut PeerConnection> {
        fn give_up(shares: &mut HashMap<IpAddr, usize>, conn: &PeerConnection) {
            if let Some(share) = conn.inbound_source().and_then(|source| shares.get_mut(&source)) {
                *share = share.saturating_sub(1);
            }
        }

        let mut chosen = Vec::new();
        let mut rest = Vec::new();
        // The stall state changes while this runs, so it is read once per connection
        for conn in connections {
            if conn.is_write_stalled() {
                chosen.push(conn);
            } else {
                rest.push(conn);
            }
        }
        let share_of = |conn: &PeerConnection| conn.inbound_source().and_then(|s| shares.get(&s).copied()).unwrap_or(1);
        chosen.sort_by_cached_key(|conn| cmp::Reverse((share_of(conn), conn.age())));
        chosen.truncate(excess);
        for conn in &chosen {
            give_up(&mut shares, conn);
        }

        // Each source's connections, the next one to go LAST (idle before busy, oldest first)
        let mut by_source: HashMap<IpAddr, Vec<&mut PeerConnection>> = HashMap::new();
        let mut unshared = Vec::new();
        for conn in rest {
            match conn.inbound_source() {
                Some(source) => by_source.entry(source).or_default().push(conn),
                None => unshared.push(conn),
            }
        }
        for conns in by_source.values_mut() {
            conns.sort_by_cached_key(|conn| (Self::is_idle(conn), conn.age()));
        }
        while chosen.len() < excess {
            let largest = by_source
                .iter()
                .filter_map(|(source, conns)| {
                    let share = shares.get(source).copied().unwrap_or(0);
                    let next = conns.last()?;
                    (share > 1).then(|| (share, next.age(), *source))
                })
                .max();
            let Some((_, _, source)) = largest else {
                break;
            };
            let Some(conn) = by_source.get_mut(&source).and_then(Vec::pop) else {
                break;
            };
            give_up(&mut shares, conn);
            chosen.push(conn);
        }

        unshared.extend(by_source.into_values().flatten());
        unshared.retain(|conn| conn.age() > min_age && Self::is_idle(conn));
        unshared.sort_by_cached_key(|conn| cmp::Reverse(conn.age()));
        unshared.truncate(excess.saturating_sub(chosen.len()));
        chosen.extend(unshared);
        chosen
    }

    // Nothing but the pool uses it and it carries next to no substreams
    fn is_idle(conn: &PeerConnection) -> bool {
        conn.handle_count() <= 1 && conn.substream_count() < 3
    }

    // Keeps the inactive connections: write-stalled ones first, then idle ones oldest first.
    fn inactive_first(connections: Vec<&mut PeerConnection>, min_age: Duration) -> Vec<&mut PeerConnection> {
        // The stall state changes while this runs, so it is read once per connection
        let mut stalled = Vec::new();
        let mut idle = Vec::new();
        for conn in connections {
            let is_idle = conn.age() > min_age && Self::is_idle(conn);
            if conn.is_write_stalled() {
                stalled.push(conn);
            } else if is_idle {
                idle.push(conn);
            } else {
                // Busy and not stalled: not reapable
            }
        }
        idle.sort_by_key(|conn| cmp::Reverse(conn.age()));
        stalled.extend(idle);
        stalled
    }

    pub(in crate::connectivity) fn filter_drain<P>(&mut self, mut predicate: P) -> Vec<PeerConnectionState>
    where P: FnMut(&PeerConnectionState) -> bool {
        let (keep, remove) = self
            .connections
            .drain()
            .partition::<Vec<_>, _>(|(_, c)| !(predicate)(c));
        self.connections = keep.into_iter().collect::<HashMap<_, _>>();
        remove.into_iter().map(|(_, s)| s).collect()
    }

    pub(in crate::connectivity) fn filter_connection_states<P>(&self, mut predicate: P) -> Vec<&PeerConnection>
    where P: FnMut(&PeerConnectionState) -> bool {
        self.connections
            .values()
            .filter(|c| (predicate)(c))
            .filter_map(|c| c.connection())
            .collect()
    }

    pub fn set_status(&mut self, node_id: &NodeId, status: ConnectionStatus) -> ConnectionStatus {
        match self.connections.get_mut(node_id) {
            Some(state) => {
                let old_status = state.status();
                state.status = status;
                old_status
            },
            None => ConnectionStatus::NotConnected,
        }
    }

    pub fn remove(&mut self, node_id: &NodeId) -> Option<PeerConnection> {
        self.connections.remove(node_id).and_then(|c| c.into_connection())
    }

    pub fn count_connected_nodes(&self) -> usize {
        self.count_filtered(|c| {
            c.status() == ConnectionStatus::Connected &&
                c.connection()
                    .filter(|c| c.is_connected() && c.peer_features().is_node())
                    .is_some()
        })
    }

    /// Connected nodes (not clients) on a connection this node dialled: what the proactive dialer's floor counts.
    /// Inbound connections are opened by remote peers, so counting them would let anyone with enough identities
    /// keep the recovery dialer idle.
    pub fn count_connected_outbound_nodes(&self) -> usize {
        self.count_filtered(|c| {
            c.status() == ConnectionStatus::Connected &&
                c.connection().is_some_and(|c| {
                    c.is_connected() && c.peer_features().is_node() && c.direction() == ConnectionDirection::Outbound
                })
        })
    }

    pub fn count_connected_clients(&self) -> usize {
        self.count_filtered(|c| {
            c.status() == ConnectionStatus::Connected &&
                c.connection()
                    .filter(|c| c.is_connected() && c.peer_features().is_client())
                    .is_some()
        })
    }

    pub fn count_connected(&self) -> usize {
        self.count_filtered(|c| c.is_connected())
    }

    pub fn count_connected_inbound(&self) -> usize {
        self.count_filtered(|c| {
            c.is_connected() &&
                c.connection()
                    .is_some_and(|c| c.direction() == ConnectionDirection::Inbound)
        })
    }

    pub fn count_connected_outbound(&self) -> usize {
        self.count_filtered(|c| {
            c.is_connected() &&
                c.connection()
                    .is_some_and(|c| c.direction() == ConnectionDirection::Outbound)
        })
    }

    pub fn count_failed(&self) -> usize {
        self.count_filtered(|c| c.status() == ConnectionStatus::Failed)
    }

    pub fn count_disconnected(&self) -> usize {
        self.count_filtered(|c| matches!(c.status(), ConnectionStatus::Disconnected(_)))
    }

    pub fn count_entries(&self) -> usize {
        self.connections.len()
    }

    /// Get all connected node IDs for filtering in peer discovery
    pub fn get_connected_node_ids(&self) -> Vec<NodeId> {
        self.connections
            .iter()
            .filter_map(|(node_id, conn_state)| {
                if conn_state.status() == ConnectionStatus::Connected &&
                    conn_state
                        .connection()
                        .filter(|c| c.is_connected() && c.peer_features().is_node())
                        .is_some()
                {
                    Some(node_id.clone())
                } else {
                    None
                }
            })
            .collect()
    }

    pub(in crate::connectivity) fn count_filtered<P>(&self, mut predicate: P) -> usize
    where P: FnMut(&PeerConnectionState) -> bool {
        self.connections.values().filter(|c| (predicate)(c)).count()
    }
}

#[cfg(test)]
mod test {
    #![allow(clippy::indexing_slicing)]
    use tokio::sync::mpsc;

    use super::*;
    use crate::{
        RefKind,
        connection_manager::{PeerConnectionRequest, per_source_key},
        connectivity::DEFAULT_REAPER_INBOUND_SOFT_LIMIT,
        peer_manager::NodeId,
        test_utils::{mocks::create_dummy_peer_connection_with_direction, node_id},
    };

    fn add_connection(
        pool: &mut ConnectionPool,
        direction: ConnectionDirection,
    ) -> (PeerConnection, mpsc::Receiver<PeerConnectionRequest>) {
        let (conn, requests) = create_dummy_peer_connection_with_direction(node_id::random(), direction);
        pool.insert_connection(conn.clone());
        (conn, requests)
    }

    fn reapable_node_ids(
        pool: &mut ConnectionPool,
        outbound_threshold: usize,
        inbound_soft_limit: usize,
        min_age: Duration,
    ) -> Vec<NodeId> {
        pool.get_reapable_connections_mut(outbound_threshold, inbound_soft_limit, min_age, &[])
            .into_iter()
            .map(|conn| conn.peer_node_id().clone())
            .collect()
    }

    #[test]
    fn a_write_stalled_connection_is_reapable_even_if_it_looks_busy() {
        let mut pool = ConnectionPool::new();
        // Both are young and the test holds an extra handle, so neither looks idle
        let (_busy, _busy_requests) = add_connection(&mut pool, ConnectionDirection::Outbound);
        let (stalled, _stalled_requests) = add_connection(&mut pool, ConnectionDirection::Outbound);
        let stalled_node_id = stalled.peer_node_id().clone();

        let min_age = Duration::from_secs(60 * 60);
        assert!(reapable_node_ids(&mut pool, 0, 0, min_age).is_empty());

        // A short wait is normal backpressure
        stalled
            .write_stall()
            .set_stalled_since(tokio::time::Instant::now() - Duration::from_secs(1));
        assert!(reapable_node_ids(&mut pool, 0, 0, min_age).is_empty());

        stalled
            .write_stall()
            .set_stalled_since(tokio::time::Instant::now() - Duration::from_secs(31));
        assert_eq!(reapable_node_ids(&mut pool, 0, 0, min_age), vec![stalled_node_id]);
    }

    #[test]
    fn write_stalled_connections_are_reaped_first() {
        let mut pool = ConnectionPool::new();
        let mut stalled_node_ids = Vec::new();
        let mut requests = Vec::new();
        for i in 0..6 {
            let (conn, conn_requests) =
                create_dummy_peer_connection_with_direction(node_id::random(), ConnectionDirection::Outbound);
            if i % 2 == 1 {
                conn.write_stall()
                    .set_stalled_since(tokio::time::Instant::now() - Duration::from_secs(60));
                stalled_node_ids.push(conn.peer_node_id().clone());
            }
            requests.push(conn_requests);
            pool.insert_connection(conn);
        }

        // Every connection is older than zero and idle, so all are reapable, stalled ones first
        std::thread::sleep(Duration::from_millis(1));
        let reapable = reapable_node_ids(&mut pool, 0, 0, Duration::ZERO);
        assert_eq!(reapable.len(), 6);
        for node_id in reapable.iter().take(stalled_node_ids.len()) {
            assert!(stalled_node_ids.contains(node_id));
        }
    }

    #[test]
    fn sybil_inbound_connections_do_not_evict_idle_outbound() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        let (outbound, outbound_requests) =
            create_dummy_peer_connection_with_direction(node_id::random(), ConnectionDirection::Outbound);
        pool.insert_connection(outbound);
        requests.push(outbound_requests);
        for _ in 0..20 {
            let (conn, conn_requests) =
                create_dummy_peer_connection_with_direction(node_id::random(), ConnectionDirection::Inbound);
            pool.insert_connection(conn);
            requests.push(conn_requests);
        }
        std::thread::sleep(Duration::from_millis(1));
        assert_eq!(pool.count_connected_inbound(), 20);
        assert_eq!(pool.count_connected_outbound(), 1);

        // 21 idle connections against an outbound threshold of 12 (a base node's DHT pool size): the inbound
        // connections are not counted against it, and are under the inbound soft limit
        assert!(reapable_node_ids(&mut pool, 12, 400, Duration::ZERO).is_empty());
        // Even when the inbound connections are over their own limit, only inbound connections are reaped
        let reapable = reapable_node_ids(&mut pool, 12, 5, Duration::ZERO);
        assert_eq!(reapable.len(), 15);
        for node_id in &reapable {
            let conn = pool.get_connection(node_id).unwrap();
            assert_eq!(conn.direction(), ConnectionDirection::Inbound);
        }
    }

    #[test]
    fn inbound_soft_limit_reaps_oldest_idle_inbound() {
        let mut pool = ConnectionPool::new();
        let mut node_ids = Vec::new();
        let mut requests = Vec::new();
        for _ in 0..3 {
            let (conn, conn_requests) =
                create_dummy_peer_connection_with_direction(node_id::random(), ConnectionDirection::Inbound);
            node_ids.push(conn.peer_node_id().clone());
            pool.insert_connection(conn);
            requests.push(conn_requests);
            // Distinct ages
            std::thread::sleep(Duration::from_millis(5));
        }

        assert_eq!(reapable_node_ids(&mut pool, 50, 2, Duration::ZERO), vec![
            node_ids[0].clone()
        ]);
        assert!(reapable_node_ids(&mut pool, 50, 3, Duration::ZERO).is_empty());

        // A connection pinned by a strong handle is never reaped, the next oldest goes instead
        let _strong_handle = pool.get_connection(&node_ids[0]).unwrap().clone_with(RefKind::Strong);
        assert_eq!(reapable_node_ids(&mut pool, 50, 2, Duration::ZERO), vec![
            node_ids[1].clone()
        ]);
    }

    // Story 20.18: the reaper's source shares

    const MIN_AGE: Duration = Duration::from_secs(20 * 60);
    const HOUR: Duration = Duration::from_secs(60 * 60);

    /// An inbound connection from `address`, `age` old, keyed as the listener keys it. The pool holds the only handle.
    fn add_inbound(
        pool: &mut ConnectionPool,
        requests: &mut Vec<mpsc::Receiver<PeerConnectionRequest>>,
        address: &str,
        age: Duration,
    ) -> NodeId {
        let (mut conn, conn_requests) =
            create_dummy_peer_connection_with_direction(node_id::random(), ConnectionDirection::Inbound);
        let address = format!("/ip4/{address}/tcp/1").parse().unwrap();
        conn.set_inbound_source(per_source_key(&address, &[]));
        conn.backdate(age);
        let node_id = conn.peer_node_id().clone();
        pool.insert_connection(conn);
        requests.push(conn_requests);
        node_id
    }

    fn count_in(reaped: &[NodeId], of: &[NodeId]) -> usize {
        of.iter().filter(|id| reaped.contains(id)).count()
    }

    /// Story 20.18, the honest control: 100 honest idle peers on 100 addresses and one source churning 500 fresh
    /// sessions. The honest ones stay, in this run of the reaper and while the source keeps reconnecting.
    #[test]
    fn reaper_never_prefers_honest_idle_over_churning_source() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        let honest = (0..100)
            .map(|i| add_inbound(&mut pool, &mut requests, &format!("20.1.{i}.1"), 2 * HOUR))
            .collect::<Vec<_>>();
        let mut churn = (0..500)
            .map(|_| add_inbound(&mut pool, &mut requests, "203.0.113.7", Duration::ZERO))
            .collect::<Vec<_>>();

        for round in 0..3 {
            let reaped = reapable_node_ids(&mut pool, 50, 400, MIN_AGE);
            assert_eq!(count_in(&reaped, &honest), 0, "round {round}: an honest idle peer was chosen");
            assert_eq!(count_in(&reaped, &churn), 200, "round {round}");
            assert_eq!(reaped.len(), 200);
            for id in &reaped {
                pool.remove(id);
                churn.retain(|c| c != id);
            }
            churn.extend((0..200).map(|_| add_inbound(&mut pool, &mut requests, "203.0.113.7", Duration::ZERO)));
        }
    }

    #[test]
    fn story_20_18_at_or_below_the_soft_limit_nothing_is_reaped() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        for _ in 0..4 {
            add_inbound(&mut pool, &mut requests, "203.0.113.7", 2 * HOUR);
        }
        add_inbound(&mut pool, &mut requests, "20.1.0.1", 2 * HOUR);
        assert!(reapable_node_ids(&mut pool, 50, 5, MIN_AGE).is_empty());
        assert!(reapable_node_ids(&mut pool, 50, 400, MIN_AGE).is_empty());
        assert_eq!(DEFAULT_REAPER_INBOUND_SOFT_LIMIT, 400);
    }

    /// The largest share goes down first; equal shares by age; then, with every source down to one, the oldest idle.
    #[test]
    fn story_20_18_the_largest_share_goes_first_then_age() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        let single_old = add_inbound(&mut pool, &mut requests, "20.1.0.1", 9 * HOUR);
        let single_older = add_inbound(&mut pool, &mut requests, "20.2.0.1", 10 * HOUR);
        // a_conns[0] and b_conns[0] are the oldest of their source
        let a_conns = (0..5u32)
            .map(|i| add_inbound(&mut pool, &mut requests, "203.0.113.7", Duration::from_secs(u64::from(100 - i))))
            .collect::<Vec<_>>();
        let b_conns = (0..3u32)
            .map(|i| add_inbound(&mut pool, &mut requests, "203.0.113.8", Duration::from_secs(u64::from(50 - i))))
            .collect::<Vec<_>>();

        // 10 inbound. Two over: the source of five gives up its two oldest
        let reaped = reapable_node_ids(&mut pool, 50, 8, MIN_AGE);
        assert_eq!(reaped, vec![a_conns[0].clone(), a_conns[1].clone()]);
        // Three over: now three against three, and A's next is older than B's
        let reaped = reapable_node_ids(&mut pool, 50, 7, MIN_AGE);
        assert_eq!(reaped[2], a_conns[2]);
        // Every source down to one (6 closed), then the oldest idle single-connection peers
        let reaped = reapable_node_ids(&mut pool, 50, 3, MIN_AGE);
        assert_eq!(reaped.len(), 7);
        assert_eq!(count_in(&reaped, &a_conns), 4);
        assert_eq!(count_in(&reaped, &b_conns), 2);
        assert_eq!(reaped[6], single_older);
        assert!(!reaped.contains(&single_old));
    }

    #[test]
    fn story_20_18_stalled_goes_first_and_a_pinned_connection_counts_toward_its_share() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        let honest = add_inbound(&mut pool, &mut requests, "20.1.0.1", 9 * HOUR);
        let pinned = add_inbound(&mut pool, &mut requests, "203.0.113.7", 3 * HOUR);
        let oldest = add_inbound(&mut pool, &mut requests, "203.0.113.7", 2 * HOUR);
        let stalled = add_inbound(&mut pool, &mut requests, "203.0.113.7", Duration::ZERO);
        pool.get_connection(&stalled)
            .unwrap()
            .write_stall()
            .set_stalled_since(tokio::time::Instant::now() - Duration::from_secs(60));
        let _strong = pool.get_connection(&pinned).unwrap().clone_with(RefKind::Strong);

        assert_eq!(reapable_node_ids(&mut pool, 50, 3, MIN_AGE), vec![stalled.clone()]);
        // The pinned one keeps the source's share above one, so its other connection goes before the honest peer
        assert_eq!(reapable_node_ids(&mut pool, 50, 2, MIN_AGE), vec![stalled, oldest]);
        assert!(!reapable_node_ids(&mut pool, 50, 0, MIN_AGE).contains(&pinned));
        assert!(reapable_node_ids(&mut pool, 50, 0, MIN_AGE).contains(&honest));
    }

    /// A busy connection of a single-connection source is never chosen; a source above one gives up its idle ones
    /// before its busy ones, even when the busy one is older.
    #[test]
    fn story_20_18_busy_connections_are_spared() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        let busy_single = add_inbound(&mut pool, &mut requests, "20.1.0.1", 9 * HOUR);
        let idle_single = add_inbound(&mut pool, &mut requests, "20.2.0.1", 2 * HOUR);
        let busy_shared = add_inbound(&mut pool, &mut requests, "203.0.113.7", 3 * HOUR);
        let idle_shared = add_inbound(&mut pool, &mut requests, "203.0.113.7", HOUR);
        // a second handle makes a connection look busy without pinning it
        let _handles = [&busy_single, &busy_shared].map(|id| pool.get_connection(id).unwrap().clone_with(RefKind::Weak));

        assert_eq!(reapable_node_ids(&mut pool, 50, 3, MIN_AGE), vec![idle_shared.clone()]);
        assert_eq!(reapable_node_ids(&mut pool, 50, 0, MIN_AGE), vec![idle_shared, idle_single]);
    }

    /// The same with a state the default listener limits admit: twelve addresses at the per-address cap of 32, each in
    /// its own /24, and 100 honest idle peers. 484 inbound: the 84 over the soft limit are all the large sources'.
    #[test]
    fn story_20_18_sources_at_the_per_address_cap_give_up_before_honest_idle_peers() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        let honest = (0..100)
            .map(|i| add_inbound(&mut pool, &mut requests, &format!("20.1.{i}.1"), 2 * HOUR))
            .collect::<Vec<_>>();
        for source in 0..12 {
            for _ in 0..32 {
                add_inbound(&mut pool, &mut requests, &format!("203.0.{source}.7"), Duration::ZERO);
            }
        }

        let reaped = reapable_node_ids(&mut pool, 50, DEFAULT_REAPER_INBOUND_SOFT_LIMIT, MIN_AGE);
        assert_eq!(reaped.len(), 84);
        assert_eq!(count_in(&reaped, &honest), 0);
    }

    /// A source above one with only busy connections still gives them up, oldest first, before an older idle peer of a
    /// single-connection source: looking busy does not keep a large share.
    #[test]
    fn story_20_18_a_large_share_of_busy_connections_is_still_cut() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        add_inbound(&mut pool, &mut requests, "20.1.0.1", 9 * HOUR);
        let busy = [3u32, 2, 1].map(|hours| add_inbound(&mut pool, &mut requests, "203.0.113.7", hours * HOUR));
        let _handles = busy
            .each_ref()
            .map(|id| pool.get_connection(id).unwrap().clone_with(RefKind::Weak));

        assert_eq!(reapable_node_ids(&mut pool, 50, 2, MIN_AGE), vec![
            busy[0].clone(),
            busy[1].clone()
        ]);
    }

    /// Among stalled connections the larger share goes first, and a stalled one that goes lowers its source's share.
    #[test]
    fn story_20_18_stalled_connections_count_against_their_share() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        add_inbound(&mut pool, &mut requests, "203.0.113.7", 2 * HOUR);
        add_inbound(&mut pool, &mut requests, "203.0.113.7", HOUR);
        let a_stalled = add_inbound(&mut pool, &mut requests, "203.0.113.7", Duration::ZERO);
        let b_old = add_inbound(&mut pool, &mut requests, "203.0.113.8", 4 * HOUR);
        let b_new = add_inbound(&mut pool, &mut requests, "203.0.113.8", 3 * HOUR);
        let stall = |pool: &ConnectionPool, id: &NodeId| {
            pool.get_connection(id)
                .unwrap()
                .write_stall()
                .set_stalled_since(tokio::time::Instant::now() - Duration::from_secs(60));
        };

        stall(&pool, &a_stalled);
        // after A's stalled one it is two against two, and B's next is the older
        assert_eq!(reapable_node_ids(&mut pool, 50, 3, MIN_AGE), vec![a_stalled.clone(), b_old]);
        stall(&pool, &b_new);
        assert_eq!(reapable_node_ids(&mut pool, 50, 4, MIN_AGE), vec![a_stalled]);
    }

    /// Loopback (the ten-node network, the Tor group) and exempt sources have no share: fresh connections are kept and
    /// the oldest idle one goes, as before.
    #[test]
    fn story_20_18_connections_without_a_source_keep_the_old_rule() {
        let mut pool = ConnectionPool::new();
        let mut requests = Vec::new();
        let old = add_inbound(&mut pool, &mut requests, "127.0.0.1", 2 * HOUR);
        for _ in 0..5 {
            add_inbound(&mut pool, &mut requests, "127.0.0.1", Duration::ZERO);
        }
        assert_eq!(reapable_node_ids(&mut pool, 50, 1, MIN_AGE), vec![old]);
    }
}
