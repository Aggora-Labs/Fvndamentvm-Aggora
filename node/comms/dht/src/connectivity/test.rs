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

#![allow(clippy::indexing_slicing)]
use std::{
    collections::{HashMap, HashSet, VecDeque},
    iter::repeat_with,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use tari_comms::{
    Minimized,
    NodeIdentity,
    PeerConnection,
    PeerManager,
    RefKind,
    connection_manager::{ConnectionDirection, PeerConnectionRequest, PoolAddressGroup, pool_address_group},
    connectivity::{ConnectivityConfig, ConnectivityEvent},
    multiaddr::Multiaddr,
    net_address::{MultiaddressesWithStats, PeerAddressSource},
    peer_manager::{NodeId, Peer, PeerFeatures, PeerFlags, PeerIdentityClaim},
    test_utils::{
        mocks::{
            ConnectivityManagerMockState,
            create_connectivity_mock,
            create_dummy_dialled_peer_connection,
            create_dummy_peer_connection,
            create_dummy_peer_connection_with_direction,
        },
        node_identity::build_many_node_identities,
    },
    types::TransportProtocol,
};
use tari_shutdown::Shutdown;
use tari_test_utils::async_assert;
use tokio::sync::broadcast;

use crate::{
    DhtConfig,
    connectivity::{DhtConnectivity, MetricsCollector},
    test_utils::{
        DhtMockState,
        build_peer_manager,
        build_peer_manager_with_transports,
        create_dht_actor_mock,
        create_good_standing_peer,
        make_node_identity,
    },
};

async fn setup(
    config: DhtConfig,
    node_identity: Arc<NodeIdentity>,
    initial_peers: Vec<Peer>,
) -> (
    DhtConnectivity,
    DhtMockState,
    ConnectivityManagerMockState,
    Arc<PeerManager>,
    Arc<NodeIdentity>,
    Shutdown,
) {
    let (dht, dht_state, connectivity_state, peer_manager, shutdown) =
        setup_with_peer_manager(config, build_peer_manager(), initial_peers).await;
    (dht, dht_state, connectivity_state, peer_manager, node_identity, shutdown)
}

async fn setup_with_peer_manager(
    config: DhtConfig,
    peer_manager: Arc<PeerManager>,
    initial_peers: Vec<Peer>,
) -> (
    DhtConnectivity,
    DhtMockState,
    ConnectivityManagerMockState,
    Arc<PeerManager>,
    Shutdown,
) {
    for peer in initial_peers {
        peer_manager.add_or_update_peer(peer).await.unwrap();
    }

    let shutdown = Shutdown::new();
    let (connectivity, mock) = create_connectivity_mock();
    let connectivity_state = mock.get_shared_state();
    mock.spawn();
    let (dht_requester, mock) = create_dht_actor_mock();
    let dht_state = mock.get_shared_state();
    mock.spawn();
    let (event_publisher, _) = broadcast::channel(1);

    let dht_connectivity = DhtConnectivity::new(
        Arc::new(config),
        peer_manager.clone(),
        connectivity,
        dht_requester,
        event_publisher.subscribe(),
        MetricsCollector::spawn(1001, Duration::from_secs(60)),
        shutdown.to_signal(),
    );

    (
        dht_connectivity,
        dht_state,
        connectivity_state,
        peer_manager,
        shutdown,
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn initialize() {
    let config = DhtConfig {
        num_neighbouring_nodes: 4,
        num_random_nodes: 2,
        ..Default::default()
    };
    let peers = repeat_with(|| create_good_standing_peer(&make_node_identity()))
        .take(10)
        .collect();
    let (dht_connectivity, _, connectivity, _peer_manager, _node_identity, _shutdown) =
        setup(config, make_node_identity(), peers).await;
    dht_connectivity.spawn();

    // Wait for calls to add peers
    async_assert!(
        connectivity.get_dialed_peers().await.len() >= 2,
        max_attempts = 20,
        interval = Duration::from_millis(10),
    );

    // Check that some pool peers were dialed (total pool size = 6)
    let dialed = connectivity.get_dialed_peers().await;
    assert!(
        dialed.len() >= 2,
        "Expected at least 2 peers to be dialed, got {}",
        dialed.len()
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 1)]
async fn added_pool_peers() {
    // env_logger::init(); // Set `$env:RUST_LOG = "trace"` // Pipe to `> .\target\output.log 2>&1`
    let node_identity = make_node_identity();
    let mut node_identities = build_many_node_identities(6, PeerFeatures::COMMUNICATION_NODE);
    let extra_peer = node_identities.remove(0);
    let mut peers = node_identities.iter().map(|ni| ni.to_peer()).collect::<Vec<_>>();
    for peer in &mut peers {
        let addresses: Vec<_> = peer.addresses.address_iter().cloned().collect();
        for addr in &addresses {
            peer.addresses.mark_last_seen_now(addr);
        }
    }

    let config = DhtConfig {
        num_neighbouring_nodes: 3,
        num_random_nodes: 2,
        ..Default::default()
    };
    let peer_node_ids = peers.iter().map(|p| p.node_id.clone()).collect::<Vec<_>>();
    let (dht_connectivity, _, connectivity, peer_manager, _, _shutdown) = setup(config, node_identity, peers).await;

    let added_peers = peer_manager.get_peers_by_node_ids(&peer_node_ids).await.unwrap();
    assert!(
        added_peers
            .iter()
            .any(|p| peer_node_ids.iter().any(|node_id| node_id == &p.node_id))
    );
    assert!(
        peer_node_ids
            .iter()
            .any(|p| peer_node_ids.iter().any(|node_id| node_id == p))
    );

    dht_connectivity.spawn();

    // Wait for the dials themselves rather than for *a* call: `call_count` counts every recorded call, and
    // `DhtConnectivity` makes others before it gets to dialling, so waiting on it can return before the dial
    // request has been processed - leaving the exact-count assertion below looking at a partial list.
    async_assert!(
        connectivity.get_dialed_peers().await.len() >= 5,
        max_attempts = 50,
        interval = Duration::from_millis(20),
    );

    let _calls = connectivity.take_calls().await;
    // Check that we requested 5 dials (pool_size = 3 + 2 = 5)
    assert_eq!(connectivity.get_dialed_peers().await.len(), 5);

    // Outbound: only a connection this node dialled may enter the pool (Story 20.1)
    let (conn, _requests) =
        create_dummy_peer_connection_with_direction(extra_peer.node_id().clone(), ConnectionDirection::Outbound);
    connectivity.publish_event(ConnectivityEvent::PeerConnected(conn.clone().into()));

    async_assert!(
        connectivity.get_dialed_peers().await.len() >= 5,
        max_attempts = 20,
        interval = Duration::from_millis(50),
    );

    // 1 for this test, 1 for the connectivity manager [FLAKY test, sometimes it is 3]
    assert!(conn.handle_count() == 2 || conn.handle_count() == 3);
}

/// Dials that never resolve must back off rather than be reissued every refresh cycle.
///
/// A pool that never becomes healthy re-selects the same unreachable peers on every cycle, and every
/// failed dial writes the peer back through `PeerManager::add_or_update_peer`. That write load is
/// what saturates the peer database and, ultimately, wedges the comms actors.
#[tokio::test]
async fn failed_dials_are_backed_off_instead_of_reissued() {
    let peers = repeat_with(|| create_good_standing_peer(&make_node_identity()))
        .take(4)
        .collect::<Vec<_>>();
    let node_ids = peers.iter().map(|p| p.node_id.clone()).collect::<Vec<_>>();
    let (mut dht_connectivity, _, _connectivity, _peer_manager, _node_identity, _shutdown) =
        setup(DhtConfig::default(), make_node_identity(), peers).await;

    // Every peer is a candidate to begin with.
    let selected = dht_connectivity.fetch_random_peers(4, &[], false).await.unwrap();
    assert_eq!(selected.len(), 4);

    // Fail a dial to each of them.
    for node_id in &node_ids {
        dht_connectivity.record_dial_failure(node_id);
    }
    let selected = dht_connectivity.fetch_random_peers(4, &[], false).await.unwrap();
    assert!(
        selected.is_empty(),
        "peers whose dials just failed were selected for another dial immediately: {selected:?}"
    );

    // Consecutive failures push the next attempt further out.
    let first = *dht_connectivity.dial_backoff.get(&node_ids[0]).unwrap();
    assert_eq!(first.failures, 1);
    dht_connectivity.record_dial_failure(&node_ids[0]);
    let second = *dht_connectivity.dial_backoff.get(&node_ids[0]).unwrap();
    assert_eq!(second.failures, 2);
    assert!(second.retry_after > first.retry_after);

    // Connecting clears the backoff: the peer is reachable after all.
    let (conn, _) = create_dummy_peer_connection(node_ids[0].clone());
    dht_connectivity.handle_new_peer_connected(conn).await.unwrap();
    assert!(!dht_connectivity.dial_backoff.contains_key(&node_ids[0]));
    let selected = dht_connectivity.fetch_random_peers(4, &[], false).await.unwrap();
    assert_eq!(selected, vec![node_ids[0].clone()]);
}

/// Missed connectivity events may include disconnects, so on `Lagged` the message metrics are resynced to the peers
/// that are still connected.
#[tokio::test]
async fn it_drops_metrics_of_disconnected_peers_when_events_lag() {
    let mut shutdown = Shutdown::new();
    let (connectivity, mock) = create_connectivity_mock();
    let connectivity_state = mock.spawn();
    let (dht_requester, mock) = create_dht_actor_mock();
    mock.spawn();
    let (event_publisher, _) = broadcast::channel(1);
    let mut metrics_collector = MetricsCollector::spawn(1001, Duration::from_secs(60));
    let dht_connectivity = DhtConnectivity::new(
        Arc::new(DhtConfig::default()),
        build_peer_manager(),
        connectivity,
        dht_requester,
        event_publisher.subscribe(),
        metrics_collector.clone(),
        shutdown.to_signal(),
    );

    let connected_peer = make_node_identity().node_id().clone();
    let disconnected_peer = make_node_identity().node_id().clone();
    let (conn, _) = create_dummy_peer_connection(connected_peer.clone());
    connectivity_state.add_active_connection(conn.clone()).await;
    assert!(metrics_collector.write_metric_message_received(connected_peer.clone()));
    assert!(metrics_collector.write_metric_message_received(disconnected_peer.clone()));
    let ts = metrics_collector
        .get_messages_received_timeseries(disconnected_peer.clone())
        .await
        .unwrap();
    assert_eq!(ts.count(), 1);

    // Overflow a channel of capacity 1 so that the first receive returns `Lagged`. The disconnect of
    // `disconnected_peer` is one of the events that is lost.
    let (event_tx, event_rx) = broadcast::channel(1);
    event_tx
        .send(ConnectivityEvent::PeerDisconnected(
            disconnected_peer.clone(),
            tari_comms::Minimized::No,
        ))
        .unwrap();
    // The event that survives the lag is an inbound arrival, which starts no aggressive pool refresh (Story 20.1)
    event_tx.send(ConnectivityEvent::PeerConnected(Box::new(conn))).unwrap();
    let handle = tokio::spawn(dht_connectivity.run(event_rx));

    async_assert!(
        connectivity_state.count_calls_containing("GetActiveConnections").await > 0,
        max_attempts = 50,
        interval = Duration::from_millis(10),
    );
    async_assert!(
        metrics_collector
            .get_messages_received_timeseries(disconnected_peer.clone())
            .await
            .unwrap()
            .count() ==
            0,
        max_attempts = 50,
        interval = Duration::from_millis(10),
    );
    let ts = metrics_collector
        .get_messages_received_timeseries(connected_peer)
        .await
        .unwrap();
    assert_eq!(ts.count(), 1);

    shutdown.trigger();
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

mod metrics {
    mod collector {
        use tari_comms::peer_manager::NodeId;

        use crate::connectivity::MetricsCollector;

        #[tokio::test]
        async fn it_adds_message_received() {
            let mut metric_collector = MetricsCollector::spawn(1001, std::time::Duration::from_secs(60));
            let node_id = NodeId::default();
            (0..100).for_each(|_| {
                assert!(metric_collector.write_metric_message_received(node_id.clone()));
            });

            let ts = metric_collector
                .get_messages_received_timeseries(node_id)
                .await
                .unwrap();
            assert_eq!(ts.count(), 100);
        }

        #[tokio::test]
        async fn it_clears_the_metrics() {
            let mut metric_collector = MetricsCollector::spawn(1001, std::time::Duration::from_secs(60));
            let node_id = NodeId::default();
            assert!(metric_collector.write_metric_message_received(node_id.clone()));

            metric_collector.clear_metrics(node_id.clone()).await.unwrap();
            let ts = metric_collector
                .get_messages_received_timeseries(node_id)
                .await
                .unwrap();
            assert_eq!(ts.count(), 0);
        }
    }
}

/// Story 18.9 (D-828, AGC-09): the group a test peer was given, read back from the peer table the way the pool reads it.
fn peer_at(addr: &str) -> Peer {
    let mut peer = create_good_standing_peer(&make_node_identity());
    let addr: Multiaddr = addr.parse().unwrap();
    peer.addresses = MultiaddressesWithStats::from_addresses_with_source(vec![addr.clone()], &PeerAddressSource::Config);
    peer.addresses.mark_last_seen_now(&addr);
    peer
}

async fn pool_groups(
    dht_connectivity: &DhtConnectivity,
    peer_manager: &PeerManager,
) -> Vec<Option<std::net::IpAddr>> {
    let pool = dht_connectivity.random_pool.clone();
    let peers = peer_manager.get_peers_by_node_ids(&pool).await.unwrap();
    assert_eq!(peers.len(), pool.len());
    peers.iter().map(best_address_range).collect()
}

/// The IP range of the address the node would try first
fn best_address_range(peer: &Peer) -> Option<std::net::IpAddr> {
    match pool_address_group(peer.addresses.best()?.address(), &[])? {
        PoolAddressGroup::Ip(first) => Some(first),
        _ => None,
    }
}

fn count_group(groups: &[Option<std::net::IpAddr>], group: &str) -> usize {
    let group: std::net::IpAddr = group.parse().unwrap();
    groups.iter().filter(|g| **g == Some(group)).count()
}

/// P0-P6: the steady outbound pool holds at most the cap per IPv4 /16 and IPv6 /32 and refills from other groups.
#[tokio::test]
async fn the_pool_holds_at_most_the_cap_per_address_group_and_refills_from_other_groups() {
    const CAP: usize = 3;
    let config = || DhtConfig {
        num_neighbouring_nodes: 4,
        num_random_nodes: 4,
        ..Default::default()
    };

    // P1: 40 peers in one /16 and 3 spread over other /16s. The pool of 8 holds at most CAP of the 40.
    let mut peers = (0..40)
        .map(|i| peer_at(&format!("/ip4/20.1.{}.{}/tcp/18189", i, i + 1)))
        .collect::<Vec<_>>();
    for i in 0..3 {
        peers.push(peer_at(&format!("/ip4/21.{i}.0.1/tcp/18189")));
    }
    let (mut dht, _, _c, pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    dht.refresh_random_pool().await.unwrap();
    let groups = pool_groups(&dht, &pm).await;
    assert_eq!(count_group(&groups, "20.1.0.0"), CAP, "dominant /16 over its cap: {groups:?}");
    // P4: no other group has a candidate, so the pool stays short (3 + 3), never breaking the cap to fill.
    assert_eq!(groups.len(), CAP + 3, "{groups:?}");

    // P3: a pool peer drops; the refill takes from the other groups first and the cap holds.
    let mut peers = (0..40)
        .map(|i| peer_at(&format!("/ip4/20.1.{}.{}/tcp/18189", i, i + 1)))
        .collect::<Vec<_>>();
    for i in 0..10 {
        peers.push(peer_at(&format!("/ip4/22.{i}.0.1/tcp/18189")));
    }
    let (mut dht, _, _c, pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    dht.refresh_random_pool().await.unwrap();
    let groups = pool_groups(&dht, &pm).await;
    // the cap, then the 10 other groups: 13 of the 16 slots the oversubscribed dials may hold
    assert_eq!(groups.len(), CAP + 10, "{groups:?}");
    assert_eq!(count_group(&groups, "20.1.0.0"), CAP);
    let victim = dht.random_pool[0].clone();
    dht.replace_pool_peer(&victim).await.unwrap();
    let groups = pool_groups(&dht, &pm).await;
    assert!(count_group(&groups, "20.1.0.0") <= CAP, "{groups:?}");
    assert!(groups.len() >= CAP + 9, "{groups:?}");

    // P2: the same for one IPv6 /32; P5: IPv4-mapped IPv6 counts in its /16.
    let mut peers = (0..30)
        .map(|i| peer_at(&format!("/ip6/2001:db8:0:{i:x}::1/tcp/18189")))
        .collect::<Vec<_>>();
    for i in 0..30 {
        peers.push(peer_at(&format!("/ip6/::ffff:20.1.{i}.1/tcp/18189")));
    }
    for i in 0..4 {
        peers.push(peer_at(&format!("/ip4/23.{i}.0.1/tcp/18189")));
    }
    let (mut dht, _, _c, pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    dht.refresh_random_pool().await.unwrap();
    let groups = pool_groups(&dht, &pm).await;
    // 3 from the IPv6 /32, 3 from the /16 the mapped addresses fall in, and the 4 others
    assert_eq!(groups.len(), 2 * CAP + 4, "{groups:?}");
    assert_eq!(count_group(&groups, "2001:db8::"), CAP, "{groups:?}");
    assert_eq!(count_group(&groups, "20.1.0.0"), CAP, "{groups:?}");

    // P0 (and P6 below): the pool of 8 dials up to 16 slots at once (DIAL_OVERSUBSCRIBE_FACTOR, unchanged).
    // P0: a table spread over many groups fills as before.
    let peers = (0..20).map(|i| peer_at(&format!("/ip4/30.{i}.0.1/tcp/18189"))).collect();
    let (mut dht, _, _c, _pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), 16);

    // P6: loopback peers are uncounted, so a loopback testnet still fills. (The peer table never picks a peer that lists
    // DNS names only, so the five here are not what fills it. Story 20.3 counts a name once a dial has resolved it.)
    let mut peers = (0..20)
        .map(|i| peer_at(&format!("/ip4/127.0.0.1/tcp/{}", 19000 + i)))
        .collect::<Vec<_>>();
    peers.extend((0..5).map(|i| peer_at(&format!("/dns4/node{i}.example.com/tcp/18189"))));
    let (mut dht, _, _c, _pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), 16);
}

/// Story 18.9 review patches: the exemption list through the actor, the opt-out, the no-connections path and held-peer
/// counting across ticks.
#[tokio::test]
async fn the_pool_cap_exemption_opt_out_entire_refresh_and_held_counting() {
    let config = |cap: usize, exempt: Vec<String>| DhtConfig {
        num_neighbouring_nodes: 4,
        num_random_nodes: 4,
        pool_group_exempt_cidrs: exempt,
        connectivity: crate::DhtConnectivityConfig {
            max_pool_peers_per_address_group: cap,
            ..Default::default()
        },
        ..Default::default()
    };
    let dominant = || {
        (0..40)
            .map(|i| peer_at(&format!("/ip4/20.1.{}.{}/tcp/18189", i, i + 1)))
            .collect::<Vec<_>>()
    };

    // an exempt CIDR (and an unparseable entry, ignored) lets the dominant /16 fill the pool
    let (mut dht, _, _c, pm, _, _s) =
        setup(config(3, vec!["20.1.0.0/16".into(), "not-a-cidr".into()]), make_node_identity(), dominant()).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), 16);

    // cap 0 removes the cap
    let (mut dht, _, _c, pm, _, _s) = setup(config(0, vec![]), make_node_identity(), dominant()).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), 16);
    assert_eq!(count_group(&pool_groups(&dht, &pm).await, "20.1.0.0"), 16);

    // the no-connections path (refresh_entire_pool) and a second tick: held peers count across ticks
    let (mut dht, _, _c, pm, _, _s) = setup(config(3, vec![]), make_node_identity(), dominant()).await;
    dht.refresh_entire_pool().await.unwrap();
    assert_eq!(count_group(&pool_groups(&dht, &pm).await, "20.1.0.0"), 3);
    dht.refresh_random_pool().await.unwrap();
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(count_group(&pool_groups(&dht, &pm).await, "20.1.0.0"), 3);
}

/// A mock connection whose disconnect requests are answered, and recorded in the returned flag.
fn served_conn(node_id: NodeId, direction: ConnectionDirection) -> (PeerConnection, Arc<AtomicBool>) {
    serve(create_dummy_peer_connection_with_direction(node_id, direction))
}

fn serve(
    (conn, mut requests): (PeerConnection, tokio::sync::mpsc::Receiver<PeerConnectionRequest>),
) -> (PeerConnection, Arc<AtomicBool>) {
    let disconnected = Arc::new(AtomicBool::new(false));
    let flag = disconnected.clone();
    tokio::spawn(async move {
        while let Some(request) = requests.recv().await {
            if let PeerConnectionRequest::Disconnect(_, reply_tx, ..) = request {
                flag.store(true, Ordering::SeqCst);
                requests.close();
                let _result = reply_tx.send(Ok(()));
            }
        }
    });
    (conn, disconnected)
}

fn inbound(node_id: NodeId) -> (PeerConnection, Arc<AtomicBool>) {
    served_conn(node_id, ConnectionDirection::Inbound)
}

fn outbound(node_id: NodeId) -> (PeerConnection, Arc<AtomicBool>) {
    served_conn(node_id, ConnectionDirection::Outbound)
}

fn holds_handle(dht: &DhtConnectivity, node_id: &NodeId) -> bool {
    dht.connection_handles.iter().any(|c| c.peer_node_id() == node_id)
}

/// The peer is neither pooled nor held, and its connection was left up.
fn assert_served_not_pooled(dht: &DhtConnectivity, conn: &PeerConnection, disconnected: &AtomicBool, case: &str) {
    let node_id = conn.peer_node_id();
    assert!(!dht.random_pool.contains(node_id), "{case}: the inbound peer is in the pool");
    assert!(!holds_handle(dht, node_id), "{case}: the pool holds the inbound connection");
    assert!(!dht.pending_dials.contains_key(node_id), "{case}: a dial is still counted as in flight");
    assert!(!disconnected.load(Ordering::SeqCst), "{case}: the inbound peer was disconnected");
    assert!(conn.is_connected(), "{case}");
}

/// Story 20.1 (D-834, E1): the outbound pool admits a peer only on a connection this node dialled, on every path. An
/// inbound peer is served: never disconnected, never pooled, never counted toward the pool's size.
#[tokio::test]
async fn inbound_connections_never_enter_the_outbound_pool() {
    let config = || DhtConfig {
        num_neighbouring_nodes: 2,
        num_random_nodes: 2,
        ..Default::default()
    };
    let pool_size = config().num_neighbouring_nodes + config().num_random_nodes;

    // 1. The pool is below its size: strangers that connect in are not taken.
    let (mut dht, _, _c, _pm, _, _s) = setup(config(), make_node_identity(), vec![]).await;
    for _ in 0..pool_size * 2 {
        let (conn, disconnected) = inbound(make_node_identity().node_id().clone());
        dht.handle_new_peer_connected(conn.clone()).await.unwrap();
        assert_served_not_pooled(&dht, &conn, &disconnected, "pool below size");
    }
    assert!(dht.random_pool.is_empty());
    assert_eq!(dht.connected_random_pool_peers(), 0);

    // 2. The pool is full: an inbound peer is not added on top of it.
    let mut held = Vec::new();
    for _ in 0..pool_size {
        let (conn, disconnected) = outbound(make_node_identity().node_id().clone());
        dht.handle_new_peer_connected(conn.clone()).await.unwrap();
        held.push((conn, disconnected));
    }
    assert_eq!(dht.connected_random_pool_peers(), pool_size);
    let (conn, disconnected) = inbound(make_node_identity().node_id().clone());
    dht.handle_new_peer_connected(conn.clone()).await.unwrap();
    assert_served_not_pooled(&dht, &conn, &disconnected, "pool full");
    assert_eq!(dht.random_pool.len(), pool_size);

    // ... while an outbound one this node's pool did not pick is disconnected when the pool is full.
    let (conn, disconnected) = outbound(make_node_identity().node_id().clone());
    dht.handle_new_peer_connected(conn.clone()).await.unwrap();
    assert!(disconnected.load(Ordering::SeqCst));
    assert_eq!(dht.random_pool.len(), pool_size);

    // 3. A held pool peer's connection is replaced by an inbound one (a tie break): it leaves the pool.
    let replaced = held[0].0.peer_node_id().clone();
    let (conn, disconnected) = inbound(replaced);
    dht.handle_new_peer_connected(conn.clone()).await.unwrap();
    assert_served_not_pooled(&dht, &conn, &disconnected, "tie break");
    assert_eq!(dht.connected_random_pool_peers(), pool_size - 1);

    // 4. A peer the pool picked and is dialling connects in first, with and without a strong handle: no slot.
    let peers = (0..2).map(|i| peer_at(&format!("/ip4/40.{i}.0.1/tcp/18189"))).collect();
    let (mut dht, _, _c, _pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    dht.refresh_random_pool().await.unwrap();
    let picked = dht.random_pool.clone();
    assert_eq!(picked.len(), 2);
    assert!(picked.iter().all(|p| dht.pending_dials.contains_key(p)));
    let (conn, disconnected) = inbound(picked[0].clone());
    dht.handle_new_peer_connected(conn.clone()).await.unwrap();
    assert_served_not_pooled(&dht, &conn, &disconnected, "picked peer");
    let (conn, disconnected) = inbound(picked[1].clone());
    let _strong = conn.clone_with(RefKind::Strong);
    dht.handle_new_peer_connected(conn.clone()).await.unwrap();
    assert_served_not_pooled(&dht, &conn, &disconnected, "picked peer, strongly held");
    assert!(dht.random_pool.is_empty());

    // 5. A connected peer is not a dial candidate, whether it connected in or is an unpooled outbound connection: the
    //    dial would be answered by that connection and leave a slot pending.
    let peers = (0..3)
        .map(|i| peer_at(&format!("/ip4/41.{i}.0.1/tcp/18189")))
        .collect::<Vec<_>>();
    let connected_in = peers[0].node_id.clone();
    let other = peers[1].node_id.clone();
    let connected_out = peers[2].node_id.clone();
    let (mut dht, _, connectivity, _pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    let (conn, _disconnected) = inbound(connected_in);
    connectivity.add_active_connection(conn).await;
    let (conn, _disconnected) = outbound(connected_out);
    connectivity.add_active_connection(conn).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool, vec![other]);

    // 6. An outbound connection the pool did not pick takes a free slot only within the address-range cap; over the
    //    cap it is left connected and unpooled.
    let cap = config().connectivity.max_pool_peers_per_address_group;
    let peers = (0..=cap)
        .map(|i| peer_at(&format!("/ip4/42.1.{i}.1/tcp/18189")))
        .collect::<Vec<_>>();
    let ids = peers.iter().map(|p| p.node_id.clone()).collect::<Vec<_>>();
    let (mut dht, _, _c, _pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    for (i, node_id) in ids.into_iter().enumerate() {
        let (conn, disconnected) = outbound(node_id.clone());
        dht.handle_new_peer_connected(conn).await.unwrap();
        assert_eq!(dht.random_pool.contains(&node_id), i < cap, "outbound peer {i}");
        assert_eq!(holds_handle(&dht, &node_id), i < cap, "outbound peer {i}");
        assert!(!disconnected.load(Ordering::SeqCst), "outbound peer {i}");
    }

    // 7. The cap's opt-out and its exempt ranges hold on this path too.
    let mut opted_out = config();
    opted_out.connectivity.max_pool_peers_per_address_group = 0;
    let mut exempted = config();
    exempted.pool_group_exempt_cidrs = vec!["42.1.0.0/16".into()];
    for (case, config) in [("cap off", opted_out), ("exempt range", exempted)] {
        let peers = (0..=cap)
            .map(|i| peer_at(&format!("/ip4/42.1.{i}.1/tcp/18189")))
            .collect::<Vec<_>>();
        let ids = peers.iter().map(|p| p.node_id.clone()).collect::<Vec<_>>();
        let (mut dht, _, _c, _pm, _, _s) = setup(config, make_node_identity(), peers).await;
        for node_id in ids {
            let (conn, _disconnected) = outbound(node_id.clone());
            dht.handle_new_peer_connected(conn).await.unwrap();
            assert!(holds_handle(&dht, &node_id), "{case}");
        }
    }
}

/// A simulated clock for the actor: every instant it has recorded moves `by` into the past.
fn let_time_pass(dht: &mut DhtConnectivity, by: Duration) {
    let back = |at: &mut Instant| *at = at.checked_sub(by).expect("instant underflow");
    if let Some(at) = dht.random_pool_last_refresh.as_mut() {
        back(at);
    }
    dht.pending_dials.values_mut().for_each(back);
    dht.dial_backoff.values_mut().for_each(|b| back(&mut b.retry_after));
    dht.dialled_names.values_mut().for_each(|name| back(&mut name.at));
    dht.pinned_dialled.values_mut().for_each(back);
    dht.rotated_out.values_mut().for_each(back);
}

/// Puts the pool's churn out of reach of a test's few ticks, so that no pool peer is dropped at random
fn no_churn_yet(dht: &mut DhtConnectivity) {
    dht.random_pool_last_refresh = Some(Instant::now());
}

/// Answers every dial the pool has in flight: peers in `dead` fail, the others connect outbound.
async fn answer_pool_dials(
    dht: &mut DhtConnectivity,
    dead: &HashSet<NodeId>,
    connections: &mut HashMap<NodeId, PeerConnection>,
) {
    let mut in_flight = dht.pending_dials.keys().cloned().collect::<Vec<_>>();
    in_flight.sort();
    for node_id in in_flight {
        // An earlier answer in this round may have released the slot
        if !dht.pending_dials.contains_key(&node_id) {
            continue;
        }
        let event = if dead.contains(&node_id) {
            ConnectivityEvent::PeerConnectFailed(node_id)
        } else {
            let (conn, _) = outbound(node_id.clone());
            connections.insert(node_id, conn.clone());
            ConnectivityEvent::PeerConnected(Box::new(conn))
        };
        dht.handle_connectivity_event(event).await.unwrap();
    }
}

fn connected_pool_groups_of(peers: &[Peer]) -> HashSet<std::net::IpAddr> {
    peers.iter().filter_map(best_address_range).collect()
}

/// Story 20.1: one source reconnects under fresh identities for a simulated day. Each identity connects in, leaves a
/// "seen" row behind (what the inbound handshake does today, E2) and accepts the node's dials. Its share of the pool's
/// slots never passes the address-range cap, and no inbound connection is ever held.
#[tokio::test]
async fn story_20_1_a_day_of_fresh_identities_from_one_source_stays_at_the_range_cap() {
    const NUM_HONEST: usize = 24;
    const FRESH_PER_TICK: usize = 2;
    const KEPT_CONNECTED_IN: usize = 32;
    let config = DhtConfig::default();
    let pool_size = config.num_neighbouring_nodes + config.num_random_nodes;
    let cap = config.connectivity.max_pool_peers_per_address_group;
    let tick = config.connectivity.update_interval;
    let ticks = Duration::from_secs(24 * 60 * 60).as_secs() / tick.as_secs();

    let honest = (0..NUM_HONEST)
        .map(|i| peer_at(&format!("/ip4/50.{i}.0.1/tcp/18189")))
        .collect::<Vec<_>>();
    let (mut dht, _, connectivity, peer_manager, _, _shutdown) = setup(config, make_node_identity(), honest).await;

    let mut attacker = HashSet::new();
    let mut attacker_inbound = VecDeque::new();
    let mut connections = HashMap::new();
    let mut max_attacker_slots = 0;
    for t in 0..ticks {
        for i in 0..FRESH_PER_TICK {
            let port = 10_000 + t as usize * FRESH_PER_TICK + i;
            let peer = peer_at(&format!("/ip4/66.6.6.6/tcp/{port}"));
            let node_id = peer.node_id.clone();
            peer_manager.add_or_update_peer(peer).await.unwrap();
            attacker.insert(node_id.clone());
            let (conn, _) = inbound(node_id.clone());
            connectivity.add_active_connection(conn.clone()).await;
            dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn.clone())))
                .await
                .unwrap();
            assert!(!holds_handle(&dht, &node_id), "tick {t}: an inbound connection is held");
            attacker_inbound.push_back(node_id);
        }
        while attacker_inbound.len() > KEPT_CONNECTED_IN {
            let node_id = attacker_inbound.pop_front().unwrap();
            connectivity.remove_active_connection(&node_id).await;
            dht.handle_connectivity_event(ConnectivityEvent::PeerDisconnected(node_id, Minimized::No))
                .await
                .unwrap();
        }

        let_time_pass(&mut dht, tick);
        dht.refresh_random_pool().await.unwrap();
        answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;

        // One pool connection drops every tick, so slots keep falling free all day
        if !dht.connection_handles.is_empty() {
            let node_id = dht.connection_handles[t as usize % dht.connection_handles.len()]
                .peer_node_id()
                .clone();
            dht.handle_connectivity_event(ConnectivityEvent::PeerDisconnected(node_id, Minimized::No))
                .await
                .unwrap();
        }

        let slots = dht.random_pool.iter().filter(|p| attacker.contains(p)).count();
        assert!(slots <= cap, "tick {t}: one source holds {slots} pool slots, over the cap of {cap}");
        assert!(
            dht.connection_handles.iter().all(|c| c.direction().is_outbound()),
            "tick {t}"
        );
        max_attacker_slots = max_attacker_slots.max(slots);
    }

    // The source was a real candidate all day, and the honest peers kept the rest of the pool
    assert_eq!(max_attacker_slots, cap);
    answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;
    // One fill samples a table of 1,440 attacker rows and 24 honest ones at random, so now and then it finds no honest peer; the pool then stays one
    // short and the next tick tries again (`MAX_GROUP_FETCH_ROUNDS`). One look read 8 of 9 in about 1 run of 40.
    const REFILL_TICKS: usize = 5;
    let mut honest_connected = 0;
    for _ in 0..REFILL_TICKS {
        dht.refresh_random_pool().await.unwrap();
        answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;
        honest_connected = dht
            .connection_handles
            .iter()
            .filter(|c| !attacker.contains(c.peer_node_id()))
            .count();
        if honest_connected >= pool_size - cap {
            break;
        }
        let_time_pass(&mut dht, tick);
    }
    assert!(
        honest_connected >= pool_size - cap,
        "only {honest_connected} honest peers are connected after {REFILL_TICKS} ticks"
    );
}

/// Story 20.1, the honest control: a fresh node that knows one configured peer reaches the proactive dialer's floor of
/// outbound peers (8) in at least 4 address ranges. The bound is written from the node's constants: three pool ticks
/// (`update_interval`) of simulated time: one to dial the configured peer, one to dial what it taught the node, one to
/// refill after dials that failed. The new rules must not starve it: some honest peers connect in first, and one
/// learned address in each range is dead.
#[tokio::test]
async fn story_20_1_a_fresh_node_with_one_configured_peer_reaches_eight_outbound_peers_in_four_ranges() {
    const MIN_RANGES: usize = 4;
    const RANGES: usize = 6;
    const PER_RANGE: usize = 5;
    let config = DhtConfig::default();
    let wanted = ConnectivityConfig::default().proactive_dialing_floor;
    let tick = config.connectivity.update_interval;
    let bound = tick * 3;

    let configured = peer_at("/ip4/60.0.0.1/tcp/18189");
    let configured_id = configured.node_id.clone();
    let (mut dht, _, connectivity, peer_manager, _, _shutdown) =
        setup(config, make_node_identity(), vec![configured]).await;
    let mut connections = HashMap::new();
    let mut dead = HashSet::new();

    // t = 0: the first refresh dials the one peer the node knows
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool, vec![configured_id.clone()]);
    answer_pool_dials(&mut dht, &dead, &mut connections).await;
    assert!(holds_handle(&dht, &configured_id));

    // It teaches the node addresses the node has never reached (not "seen")
    let mut learned = Vec::new();
    for range in 0..RANGES {
        for i in 0..PER_RANGE {
            let mut peer = create_good_standing_peer(&make_node_identity());
            let address = format!("/ip4/{}.1.{i}.1/tcp/18189", 61 + range);
            peer.addresses = tari_comms::net_address::MultiaddressesWithStats::from_addresses_with_source(
                vec![address.parse().unwrap()],
                &tari_comms::net_address::PeerAddressSource::Config,
            );
            if i == 0 {
                dead.insert(peer.node_id.clone());
            }
            learned.push(peer.node_id.clone());
            peer_manager.add_or_update_peer(peer).await.unwrap();
        }
    }
    // Three of them connect in to the new node before it picks them
    for node_id in [&learned[1], &learned[PER_RANGE + 1], &learned[2 * PER_RANGE + 1]] {
        let (conn, _) = inbound(node_id.clone());
        connectivity.add_active_connection(conn.clone()).await;
        dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn)))
            .await
            .unwrap();
    }

    let mut elapsed = Duration::ZERO;
    while dht.connected_random_pool_peers() < wanted && elapsed < bound {
        elapsed += tick;
        let_time_pass(&mut dht, tick);
        dht.refresh_random_pool().await.unwrap();
        answer_pool_dials(&mut dht, &dead, &mut connections).await;
    }

    let connected = dht.connected_random_pool_peers();
    assert!(
        connected >= wanted,
        "{connected} outbound peers after {elapsed:?} (bound {bound:?}), wanted {wanted}"
    );
    assert!(dht.connection_handles.iter().all(|c| c.direction().is_outbound()));
    let ids = dht
        .connection_handles
        .iter()
        .map(|c| c.peer_node_id().clone())
        .collect::<Vec<_>>();
    let ranges = connected_pool_groups_of(&peer_manager.get_peers_by_node_ids(&ids).await.unwrap());
    assert!(
        ranges.len() >= MIN_RANGES,
        "outbound peers cover {} ranges: {ranges:?}",
        ranges.len()
    );
}

/// Story 20.17, the honest control for the first-contact bound: the same fresh node with one configured peer, but what
/// the peer teaches it arrives the way it does on a real connection, through the on-connect pull, which keeps
/// `FIRST_CONTACT_PEER_ROWS` rows of the 30 the peer offers and holds them to the source's quota. The node still reaches
/// the proactive dialer's floor of 8 outbound peers in at least 4 address ranges within three pool ticks of simulated
/// time (one to dial the configured peer, one to dial what it taught, one to refill after dials that failed), with one
/// learned address in each range dead and three of the learned peers connecting in first.
#[tokio::test]
async fn story_20_17_a_fresh_node_with_one_configured_peer_still_reaches_eight_outbound_peers_in_four_ranges() {
    use futures::stream;
    use tari_comms::{peer_manager::PeerIdentityClaim, protocol::rpc::RpcError};

    use crate::{
        network_discovery::{FIRST_CONTACT_PEER_ROWS, absorb_first_contact_rows},
        proto::rpc::GetPeersResponse,
        rpc::UnvalidatedPeerInfo,
    };

    const MIN_RANGES: usize = 4;
    const RANGES: usize = 6;
    const PER_RANGE: usize = 5;
    let config = DhtConfig::default();
    let wanted = ConnectivityConfig::default().proactive_dialing_floor;
    let tick = config.connectivity.update_interval;
    let bound = tick * 3;

    let configured = peer_at("/ip4/60.0.0.1/tcp/18189");
    let configured_id = configured.node_id.clone();
    let (mut dht, _, connectivity, peer_manager, _, _shutdown) =
        setup(config.clone(), make_node_identity(), vec![configured]).await;
    let mut connections = HashMap::new();
    let mut dead = HashSet::new();

    // t = 0: the first refresh dials the one peer the node knows
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool, vec![configured_id.clone()]);
    answer_pool_dials(&mut dht, &dead, &mut connections).await;
    assert!(holds_handle(&dht, &configured_id));

    // It offers 30 signed claims in 6 ranges, five a range, one in each range dead; the node keeps the first 24
    let mut offered = Vec::new();
    let mut learned = Vec::new();
    for range in 0..RANGES {
        for i in 0..PER_RANGE {
            let address: Multiaddr = format!("/ip4/{}.1.{i}.1/tcp/18189", 61 + range).parse().unwrap();
            let identity = NodeIdentity::random(&mut rand::rng(), address, PeerFeatures::COMMUNICATION_NODE);
            if i == 0 {
                dead.insert(identity.node_id().clone());
            }
            learned.push(identity.node_id().clone());
            let signature = identity.identity_signature_read().as_ref().unwrap().clone();
            offered.push(Ok::<_, RpcError>(GetPeersResponse {
                peer: Some(
                    UnvalidatedPeerInfo {
                        public_key: identity.public_key().clone(),
                        claims: vec![PeerIdentityClaim {
                            addresses: identity.public_addresses(),
                            features: PeerFeatures::COMMUNICATION_NODE,
                            signature,
                        }],
                    }
                    .into(),
                ),
            }));
        }
    }
    let added = absorb_first_contact_rows(
        &peer_manager,
        &config,
        "range:ip4:60.0",
        &configured_id,
        stream::iter(offered),
    )
    .await;
    assert_eq!(added, FIRST_CONTACT_PEER_ROWS as usize);
    // Three of them connect in to the new node before it picks them
    for node_id in [&learned[1], &learned[PER_RANGE + 1], &learned[2 * PER_RANGE + 1]] {
        let (conn, _) = inbound(node_id.clone());
        connectivity.add_active_connection(conn.clone()).await;
        dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn)))
            .await
            .unwrap();
    }

    let mut elapsed = Duration::ZERO;
    while dht.connected_random_pool_peers() < wanted && elapsed < bound {
        elapsed += tick;
        let_time_pass(&mut dht, tick);
        dht.refresh_random_pool().await.unwrap();
        answer_pool_dials(&mut dht, &dead, &mut connections).await;
    }

    let connected = dht.connected_random_pool_peers();
    assert!(
        connected >= wanted,
        "{connected} outbound peers after {elapsed:?} (bound {bound:?}), wanted {wanted}"
    );
    assert!(dht.connection_handles.iter().all(|c| c.direction().is_outbound()));
    let ids = dht
        .connection_handles
        .iter()
        .map(|c| c.peer_node_id().clone())
        .collect::<Vec<_>>();
    let ranges = connected_pool_groups_of(&peer_manager.get_peers_by_node_ids(&ids).await.unwrap());
    assert!(
        ranges.len() >= MIN_RANGES,
        "outbound peers cover {} ranges: {ranges:?}",
        ranges.len()
    );
}

/// Story 20.1: while the pool holds no connection, a stranger connecting in and leaving does not start the aggressive
/// refresh, which would replace the pool's pending picks.
#[tokio::test]
async fn story_20_1_an_inbound_stranger_does_not_replace_the_pool() {
    // A peer never reached: the first refresh picks it, and a whole-pool refresh (known-good only) would not
    let mut never_reached = peer_at("/ip4/70.0.0.1/tcp/18189");
    never_reached.addresses = tari_comms::net_address::MultiaddressesWithStats::from_addresses_with_source(
        vec!["/ip4/70.0.0.1/tcp/18189".parse().unwrap()],
        &tari_comms::net_address::PeerAddressSource::Config,
    );
    let first = never_reached.node_id.clone();
    let (dht, _, connectivity, peer_manager, _, shutdown) =
        setup(DhtConfig::default(), make_node_identity(), vec![never_reached]).await;
    let (event_tx, event_rx) = broadcast::channel(8);
    let handle = tokio::spawn(dht.run(event_rx));
    async_assert!(
        connectivity.is_peer_dialed(&first).await,
        max_attempts = 100,
        interval = Duration::from_millis(10),
    );
    // Let the ticker's immediate first tick pass
    tokio::time::sleep(Duration::from_millis(200)).await;

    // A known-good peer the node now knows: only a new refresh would dial it
    let known_good = peer_at("/ip4/71.0.0.1/tcp/18189");
    let second = known_good.node_id.clone();
    peer_manager.add_or_update_peer(known_good).await.unwrap();
    let stranger = make_node_identity().node_id().clone();
    let (conn, _) = inbound(stranger.clone());
    event_tx.send(ConnectivityEvent::PeerConnected(Box::new(conn))).unwrap();
    event_tx
        .send(ConnectivityEvent::PeerDisconnected(stranger.clone(), Minimized::No))
        .unwrap();
    // What else a stranger can cause: a failed dial to it, the status its connection counts toward, and its own ban
    event_tx
        .send(ConnectivityEvent::PeerConnectFailed(stranger.clone()))
        .unwrap();
    event_tx.send(ConnectivityEvent::ConnectivityStateDegraded(1)).unwrap();
    event_tx.send(ConnectivityEvent::PeerBanned(stranger)).unwrap();
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!connectivity.is_peer_dialed(&second).await);

    // The online status tops the pool up, so it dials the new peer once. This also shows that the actor has handled
    // the events above. A whole-pool refresh on top of it would dial the peer a second time.
    event_tx.send(ConnectivityEvent::ConnectivityStateOnline(1)).unwrap();
    async_assert!(
        connectivity.is_peer_dialed(&second).await,
        max_attempts = 100,
        interval = Duration::from_millis(10),
    );
    tokio::time::sleep(Duration::from_millis(500)).await;
    let dials = connectivity.get_dialed_peers().await;
    assert_eq!(dials.iter().filter(|id| **id == second).count(), 1);

    shutdown.trigger();
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

/// Story 20.1: losing the last connection the pool holds still starts the aggressive whole-pool refresh.
#[tokio::test]
async fn story_20_1_losing_the_last_pool_connection_still_refreshes_the_whole_pool() {
    assert_whole_pool_refresh_after(|node_id| ConnectivityEvent::PeerDisconnected(node_id, Minimized::No)).await;
}

/// Story 20.1: an inbound connection that replaces the last one the pool holds (a tie break) loses that handle, so it
/// starts the whole-pool refresh too.
#[tokio::test]
async fn story_20_1_a_tie_break_on_the_last_pool_connection_still_refreshes_the_whole_pool() {
    assert_whole_pool_refresh_after(|node_id| ConnectivityEvent::PeerConnected(Box::new(inbound(node_id).0))).await;
}

/// Runs the actor until the pool holds one connection, then sends the event `losing_it` builds for that peer and
/// expects the whole-pool refresh.
async fn assert_whole_pool_refresh_after(losing_it: impl FnOnce(NodeId) -> ConnectivityEvent) {
    let mut never_reached = peer_at("/ip4/72.0.0.1/tcp/18189");
    never_reached.addresses = tari_comms::net_address::MultiaddressesWithStats::from_addresses_with_source(
        vec!["/ip4/72.0.0.1/tcp/18189".parse().unwrap()],
        &tari_comms::net_address::PeerAddressSource::Config,
    );
    let first = never_reached.node_id.clone();
    let (dht, _, connectivity, peer_manager, _, shutdown) =
        setup(DhtConfig::default(), make_node_identity(), vec![never_reached]).await;
    let (event_tx, event_rx) = broadcast::channel(8);
    let handle = tokio::spawn(dht.run(event_rx));
    async_assert!(
        connectivity.is_peer_dialed(&first).await,
        max_attempts = 100,
        interval = Duration::from_millis(10),
    );
    // Let the ticker's immediate first tick pass
    tokio::time::sleep(Duration::from_millis(200)).await;

    let (conn, _disconnected) = outbound(first.clone());
    event_tx.send(ConnectivityEvent::PeerConnected(Box::new(conn))).unwrap();
    // Two known-good peers: replacing the lost one dials only one of them, the whole-pool refresh dials both
    let known_good = [peer_at("/ip4/73.0.0.1/tcp/18189"), peer_at("/ip4/74.0.0.1/tcp/18189")];
    let ids = known_good.iter().map(|p| p.node_id.clone()).collect::<Vec<_>>();
    for peer in known_good {
        peer_manager.add_or_update_peer(peer).await.unwrap();
    }
    event_tx.send(losing_it(first)).unwrap();
    for node_id in &ids {
        async_assert!(
            connectivity.is_peer_dialed(node_id).await,
            max_attempts = 100,
            interval = Duration::from_millis(10),
        );
    }

    shutdown.trigger();
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

/// Where the faked dials of a Story 20.3 test lead. No resolver and no network are used.
#[derive(Default)]
struct FakeDialler {
    /// What a DNS name resolves to at dial time. A name that is not here was resolved by a proxy: the node never learns
    /// the address.
    names: HashMap<Multiaddr, SocketAddr>,
    /// The address a dial reaches, for a peer on which the first address does not answer
    reached: HashMap<NodeId, Multiaddr>,
    /// Peers whose dial fails, a failed resolution included
    dead: HashSet<NodeId>,
    /// Every dial answered, in order
    dials: Vec<NodeId>,
    connections: HashMap<NodeId, (PeerConnection, Arc<AtomicBool>)>,
}

impl FakeDialler {
    fn connection(&self, node_id: &NodeId, address: Multiaddr) -> (PeerConnection, Arc<AtomicBool>) {
        let resolved = self.names.get(&address).copied();
        serve(create_dummy_dialled_peer_connection(node_id.clone(), address, resolved))
    }

    /// Answers every dial the pool has in flight
    async fn answer(&mut self, dht: &mut DhtConnectivity, peer_manager: &PeerManager) {
        let mut in_flight = dht.pending_dials.keys().cloned().collect::<Vec<_>>();
        in_flight.sort();
        for node_id in in_flight {
            if !dht.pending_dials.contains_key(&node_id) {
                continue;
            }
            self.dials.push(node_id.clone());
            let event = if self.dead.contains(&node_id) {
                ConnectivityEvent::PeerConnectFailed(node_id)
            } else {
                let peers = peer_manager
                    .get_peers_by_node_ids(std::slice::from_ref(&node_id))
                    .await
                    .unwrap();
                let address = self
                    .reached
                    .get(&node_id)
                    .cloned()
                    .unwrap_or_else(|| peers[0].addresses.best().unwrap().address().clone());
                let (conn, disconnected) = self.connection(&node_id, address);
                self.connections.insert(node_id, (conn.clone(), disconnected));
                ConnectivityEvent::PeerConnected(Box::new(conn))
            };
            dht.handle_connectivity_event(event).await.unwrap();
        }
    }

    /// One pool tick of simulated time, with its dials answered
    async fn tick(&mut self, dht: &mut DhtConnectivity, peer_manager: &PeerManager) {
        let_time_pass(dht, dht.config.connectivity.update_interval);
        dht.refresh_random_pool().await.unwrap();
        self.answer(dht, peer_manager).await;
    }
}

fn connected_of<'a>(dht: &DhtConnectivity, of: impl IntoIterator<Item = &'a NodeId>) -> usize {
    of.into_iter()
        .filter(|id| dht.random_pool.contains(id) && holds_handle(dht, id))
        .count()
}

fn ids(peers: &[Peer]) -> Vec<NodeId> {
    peers.iter().map(|p| p.node_id.clone()).collect()
}

/// A peer with these addresses, all seen; the first is the one the faked dial reaches unless a test says otherwise
fn peer_with_addresses(addresses: &[String]) -> Peer {
    let mut peer = peer_at(&addresses[0]);
    let addresses = addresses.iter().map(|a| a.parse().unwrap()).collect::<Vec<Multiaddr>>();
    peer.addresses = MultiaddressesWithStats::from_addresses_with_source(addresses.clone(), &PeerAddressSource::Config);
    for address in &addresses {
        peer.addresses.mark_last_seen_now(address);
    }
    peer
}

/// A peer whose best address, the one it was seen on, is a DNS name, and which also lists an IP address that was never
/// reached. The IP address is what gets it offered to the pool: the peer table does not pick a peer that lists names
/// only.
fn named_peer(name: &str, listed_ip: &str) -> Peer {
    let name: Multiaddr = name.parse().unwrap();
    let mut peer = create_good_standing_peer(&make_node_identity());
    peer.addresses = MultiaddressesWithStats::from_addresses_with_source(
        vec![name.clone(), listed_ip.parse().unwrap()],
        &PeerAddressSource::Config,
    );
    peer.addresses.mark_last_seen_now(&name);
    assert_eq!(peer.addresses.best().unwrap().address(), &name);
    peer
}

fn dns_address(name: &str) -> String {
    format!("/dns4/{name}/tcp/18189")
}

fn onion_address(port: usize) -> String {
    format!("/onion3/vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd:{port}")
}

/// Story 20.3 (D-834, E3): twelve identities whose best address is a DNS name, all resolving to one machine, take at
/// most the cap. The honest control: peers on distinct ranges, listed by name or by address, still fill the pool.
#[tokio::test]
async fn story_20_3_twelve_names_that_resolve_to_one_machine_take_at_most_the_cap() {
    let config = DhtConfig::default();
    let pool_size = config.num_neighbouring_nodes + config.num_random_nodes;
    let cap = config.connectivity.max_pool_peers_per_address_group;

    let mut dialler = FakeDialler::default();
    let attackers = (0..12)
        .map(|i| {
            let name = dns_address(&format!("n{i}.attacker.example"));
            dialler
                .names
                .insert(name.parse().unwrap(), "66.6.6.6:18189".parse().unwrap());
            // Each lists a decoy address in a range of its own
            named_peer(&name, &format!("/ip4/90.{i}.0.1/tcp/18189"))
        })
        .collect::<Vec<_>>();
    let attacker_ids = ids(&attackers);
    let (mut dht, _, _c, pm, _, _s) = setup(config, make_node_identity(), attackers).await;

    // Only the attacker is known: every one of the twelve is dialled, and the cap's worth keep a slot
    dht.refresh_random_pool().await.unwrap();
    dialler.answer(&mut dht, &pm).await;
    assert_eq!(dialler.dials.len(), 12);
    assert_eq!(
        connected_of(&dht, &attacker_ids),
        cap,
        "one machine's names took more than the cap"
    );
    assert_eq!(dht.random_pool.len(), cap);
    // The others were disconnected, and where their names led is remembered: they are not dialled again
    let disconnected = dialler
        .connections
        .values()
        .filter(|(_, d)| d.load(Ordering::SeqCst))
        .count();
    assert_eq!(disconnected, 12 - cap);
    for _ in 0..3 {
        dialler.tick(&mut dht, &pm).await;
    }
    assert_eq!(dialler.dials.len(), 12, "a name known to lead into a full group was dialled again");
    assert_eq!(connected_of(&dht, &attacker_ids), cap);

    // The honest control: half listed by address, half by name, each on a range of its own
    let mut honest = Vec::new();
    for i in 0..6 {
        honest.push(peer_at(&format!("/ip4/50.{i}.0.1/tcp/18189")));
        let name = dns_address(&format!("node.honest{i}.example"));
        dialler
            .names
            .insert(name.parse().unwrap(), format!("51.{i}.0.1:18189").parse().unwrap());
        honest.push(named_peer(&name, &format!("/ip4/91.{i}.0.1/tcp/18189")));
    }
    let honest_ids = ids(&honest);
    for peer in honest {
        pm.add_or_update_peer(peer).await.unwrap();
    }
    no_churn_yet(&mut dht);
    for t in 0..3 {
        dialler.tick(&mut dht, &pm).await;
        assert!(connected_of(&dht, &attacker_ids) <= cap, "tick {t}");
    }
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.connected_random_pool_peers(), pool_size, "honest peers were starved");
    assert!(connected_of(&dht, &honest_ids) >= pool_size - cap);

    // An outbound connection the pool did not pick is held to the same cap: with a free slot, a further name on that
    // machine is left connected and unpooled
    let victim = dht
        .random_pool
        .iter()
        .find(|id| honest_ids.contains(id))
        .unwrap()
        .clone();
    dht.random_pool.retain(|id| *id != victim);
    dht.connection_handles.retain(|c| *c.peer_node_id() != victim);
    let name = dns_address("late.attacker.example");
    dialler
        .names
        .insert(name.parse().unwrap(), "66.6.200.1:18189".parse().unwrap());
    let late = peer_at(&name);
    let late_id = late.node_id.clone();
    pm.add_or_update_peer(late).await.unwrap();
    let (conn, disconnected) = dialler.connection(&late_id, name.parse().unwrap());
    dht.handle_new_peer_connected(conn).await.unwrap();
    assert!(!dht.random_pool.contains(&late_id));
    assert!(!holds_handle(&dht, &late_id));
    assert!(!disconnected.load(Ordering::SeqCst));

    // The other way a name reaches the pool: peers that list names only, dialled by another part of the node (the
    // recovery dialer, discovery, a sync) while the pool is empty
    let peers = (0..12)
        .map(|i| peer_at(&dns_address(&format!("m{i}.attacker.example"))))
        .collect::<Vec<_>>();
    let name_only_ids = ids(&peers);
    let mut dialler = FakeDialler::default();
    for peer in &peers {
        dialler.names.insert(
            peer.addresses.best().unwrap().address().clone(),
            "66.6.6.6:18189".parse().unwrap(),
        );
    }
    let (mut dht, _, _c, _pm, _, _s) = setup(DhtConfig::default(), make_node_identity(), peers.clone()).await;
    for peer in &peers {
        let address = peer.addresses.best().unwrap().address().clone();
        let (conn, _) = dialler.connection(&peer.node_id, address);
        dht.handle_new_peer_connected(conn).await.unwrap();
    }
    assert_eq!(connected_of(&dht, &name_only_ids), cap);
    assert_eq!(dht.random_pool.len(), cap);
}

/// Story 20.3: names that a proxy resolves (Tor, SOCKS5) tell the node nothing about where they lead, and it does not
/// look them up. Together they take at most the cap, and peers listed by address fill the rest.
#[tokio::test]
async fn story_20_3_names_a_proxy_resolves_share_one_group() {
    let config = DhtConfig::default();
    let cap = config.connectivity.max_pool_peers_per_address_group;
    let attackers = (0..12)
        .map(|i| {
            named_peer(
                &dns_address(&format!("node.domain{i}.example")),
                &format!("/ip4/92.{i}.0.1/tcp/18189"),
            )
        })
        .collect::<Vec<_>>();
    let attacker_ids = ids(&attackers);
    let (mut dht, _, _c, pm, _, _s) = setup(config, make_node_identity(), attackers).await;
    let mut dialler = FakeDialler::default();
    dht.refresh_random_pool().await.unwrap();
    dialler.answer(&mut dht, &pm).await;
    assert_eq!(connected_of(&dht, &attacker_ids), cap);

    let honest = (0..9)
        .map(|i| peer_at(&format!("/ip4/52.{i}.0.1/tcp/18189")))
        .collect::<Vec<_>>();
    let honest_ids = ids(&honest);
    for peer in honest {
        pm.add_or_update_peer(peer).await.unwrap();
    }
    no_churn_yet(&mut dht);
    for _ in 0..3 {
        dialler.tick(&mut dht, &pm).await;
        assert!(connected_of(&dht, &attacker_ids) <= cap);
    }
    assert_eq!(connected_of(&dht, &honest_ids), 9);
}

/// Story 20.3: before a dial, a peer counts in the range of every address the dialer would try, not only the first. An
/// address the dialer would not try (excluded) does not count. Once connected, only the address reached counts.
#[tokio::test]
async fn story_20_3_every_address_the_dialer_would_try_is_counted() {
    let config = || DhtConfig {
        num_neighbouring_nodes: 4,
        num_random_nodes: 4,
        ..Default::default()
    };
    let cap = config().connectivity.max_pool_peers_per_address_group;
    // A clean first address, and a second one in a range they all share
    let two_faced = || {
        (0..10)
            .map(|i| {
                peer_with_addresses(&[
                    format!("/ip4/30.{i}.0.1/tcp/18189"),
                    format!("/ip4/20.1.{i}.1/tcp/18189"),
                ])
            })
            .collect::<Vec<_>>()
    };

    let (mut dht, _, _c, pm, _, _s) = setup(config(), make_node_identity(), two_faced()).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), cap, "the second address was not counted");

    // Connected on their first addresses, they no longer count in the shared range: others may follow
    let mut dialler = FakeDialler::default();
    for peer in pm.get_peers_by_node_ids(&dht.random_pool).await.unwrap() {
        let first = peer
            .addresses
            .address_iter()
            .find(|a| a.to_string().starts_with("/ip4/30."))
            .unwrap()
            .clone();
        dialler.reached.insert(peer.node_id, first);
    }
    dialler.answer(&mut dht, &pm).await;
    assert_eq!(dht.connected_random_pool_peers(), cap);
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), 2 * cap);

    // A peer picked on its addresses but reached in a range that is at the cap loses its slot
    let (mut dht, _, _c, pm, _, _s) = setup(config(), make_node_identity(), two_faced()).await;
    let mut dialler = FakeDialler::default();
    for peer in pm.all(None).await.unwrap() {
        dialler
            .reached
            .insert(peer.node_id, "/ip4/77.7.7.7/tcp/18189".parse().unwrap());
    }
    for _ in 0..4 {
        dialler.tick(&mut dht, &pm).await;
        assert!(dht.connected_random_pool_peers() <= cap);
    }
    assert_eq!(dht.connected_random_pool_peers(), cap);

    // The control: where the dialer would not try the shared range at all, it is not counted
    let mut excluding = config();
    excluding.excluded_dial_addresses = vec!["/ip4/20.1.*.*/tcp/*".parse().unwrap()].into();
    let (mut dht, _, _c, _pm, _, _s) = setup(excluding, make_node_identity(), two_faced()).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), 10);
}

/// Story 20.3: where a name leads can change. A failed dial (a failed resolution included) leaves the others their
/// places, each connection counts where it was made, and a name that was refused is tried again once the memory of its last
/// resolution has run out.
#[tokio::test]
async fn story_20_3_a_name_that_moves_is_counted_where_it_leads_now() {
    let config = DhtConfig::default();
    let cap = config.connectivity.max_pool_peers_per_address_group;
    let lifetime = config.connectivity.random_pool_refresh_interval;
    let names = (0..=cap + 1)
        .map(|i| dns_address(&format!("node{i}.example")))
        .collect::<Vec<_>>();
    let peers = names
        .iter()
        .enumerate()
        .map(|(i, n)| named_peer(n, &format!("/ip4/93.{i}.0.1/tcp/18189")))
        .collect::<Vec<_>>();
    let peer_ids = ids(&peers);
    let (mut dht, _, _c, pm, _, _s) = setup(config, make_node_identity(), peers).await;
    let mut dialler = FakeDialler::default();
    for name in &names {
        dialler
            .names
            .insert(name.parse().unwrap(), "66.6.6.6:18189".parse().unwrap());
    }
    // One name does not resolve
    dialler.dead.insert(peer_ids[0].clone());
    dht.refresh_random_pool().await.unwrap();
    dialler.answer(&mut dht, &pm).await;
    assert_eq!(connected_of(&dht, &peer_ids), cap);
    let refused = peer_ids[1..]
        .iter()
        .find(|id| !dht.random_pool.contains(id))
        .unwrap()
        .clone();
    let refused_at = peer_ids.iter().position(|id| *id == refused).unwrap();

    // Its name moves. Within the memory's lifetime the node does not know, and does not ask
    dialler
        .names
        .insert(names[refused_at].parse().unwrap(), "67.7.7.7:18189".parse().unwrap());
    let dials_to_refused = |d: &FakeDialler| d.dials.iter().filter(|id| **id == refused).count();
    dialler.tick(&mut dht, &pm).await;
    assert_eq!(dials_to_refused(&dialler), 1);

    // After it, the name is dialled again, resolves elsewhere and gets a slot
    let_time_pass(&mut dht, lifetime);
    no_churn_yet(&mut dht);
    dialler.tick(&mut dht, &pm).await;
    assert_eq!(dials_to_refused(&dialler), 2);
    assert_eq!(connected_of(&dht, [&refused]), 1);
    assert_eq!(connected_of(&dht, &peer_ids), cap + 1);
}

/// Story 20.3: pending dials reserve places at selection only. A pick that connects into a range which others merely
/// claim, with nothing connected there yet, keeps its slot.
#[tokio::test]
async fn story_20_3_pending_claims_do_not_cost_a_connected_pick_its_slot() {
    let config = DhtConfig::default();
    let cap = config.connectivity.max_pool_peers_per_address_group;
    let name = dns_address("node.honest.example");
    let named = named_peer(&name, "/ip4/95.0.0.1/tcp/18189");
    let named_id = named.node_id.clone();
    let mut peers = (0..cap)
        .map(|i| peer_at(&format!("/ip4/20.1.{i}.1/tcp/18189")))
        .collect::<Vec<_>>();
    peers.push(named);
    let (mut dht, _, _c, _pm, _, _s) = setup(config, make_node_identity(), peers).await;
    let mut dialler = FakeDialler::default();
    dialler
        .names
        .insert(name.parse().unwrap(), "20.1.200.1:18189".parse().unwrap());
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.pending_dials.len(), cap + 1);

    let (conn, disconnected) = dialler.connection(&named_id, name.parse().unwrap());
    dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn)))
        .await
        .unwrap();
    assert_eq!(connected_of(&dht, [&named_id]), 1);
    assert!(!disconnected.load(Ordering::SeqCst));
}

/// Story 20.3: the exemption holds for the address a dial reached too: names that resolve into an exempt range keep
/// their slots, more of them than the cap.
#[tokio::test]
async fn story_20_3_a_name_that_leads_into_an_exempt_range_is_not_counted() {
    let config = DhtConfig {
        pool_group_exempt_cidrs: vec!["20.1.0.0/16".into()],
        ..Default::default()
    };
    let count = config.connectivity.max_pool_peers_per_address_group + 2;
    let mut dialler = FakeDialler::default();
    let peers = (0..count)
        .map(|i| {
            let name = dns_address(&format!("n{i}.exempt.example"));
            dialler
                .names
                .insert(name.parse().unwrap(), format!("20.1.{i}.1:18189").parse().unwrap());
            named_peer(&name, &format!("/ip4/93.{i}.0.1/tcp/18189"))
        })
        .collect::<Vec<_>>();
    let peer_ids = ids(&peers);
    let (mut dht, _, _c, pm, _, _s) = setup(config, make_node_identity(), peers).await;
    dht.refresh_random_pool().await.unwrap();
    dialler.answer(&mut dht, &pm).await;
    assert_eq!(connected_of(&dht, &peer_ids), count);
    assert!(dialler.connections.values().all(|(_, d)| !d.load(Ordering::SeqCst)));
}

/// Story 20.3: onion peers are one group with a small cap of their own, on a node that can dial something else too.
#[tokio::test]
async fn story_20_3_onion_peers_share_one_group_with_a_small_cap() {
    let config = || DhtConfig {
        num_neighbouring_nodes: 4,
        num_random_nodes: 4,
        ..Default::default()
    };
    let onion_cap = config().connectivity.max_pool_onion_peers;
    assert!(onion_cap > 0 && onion_cap <= config().connectivity.max_pool_peers_per_address_group);
    let onions = || (0..12).map(|i| peer_at(&onion_address(1000 + i))).collect::<Vec<_>>();

    // The onion peers take at most their cap, connected or pending, and peers on distinct ranges fill the pool
    let mut peers = onions();
    let onion_ids = ids(&peers);
    peers.extend((0..8).map(|i| peer_at(&format!("/ip4/53.{i}.0.1/tcp/18189"))));
    let (mut dht, _, _c, pm, _, _s) = setup(config(), make_node_identity(), peers).await;
    let mut dialler = FakeDialler::default();
    dht.refresh_random_pool().await.unwrap();
    let held = dht.random_pool.iter().filter(|id| onion_ids.contains(id)).count();
    assert_eq!(held, onion_cap, "onion peers pending");
    dialler.answer(&mut dht, &pm).await;
    assert_eq!(connected_of(&dht, &onion_ids), onion_cap);
    assert_eq!(dht.connected_random_pool_peers(), 8 + onion_cap);
    no_churn_yet(&mut dht);
    for _ in 0..3 {
        dialler.tick(&mut dht, &pm).await;
        assert!(connected_of(&dht, &onion_ids) <= onion_cap);
    }
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.connected_random_pool_peers(), 8);

    // 0 removes the onion cap
    let mut uncapped = config();
    uncapped.connectivity.max_pool_onion_peers = 0;
    let (mut dht, _, _c, _pm, _, _s) = setup(uncapped, make_node_identity(), onions()).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), 12);

    // Removing the range cap leaves the onion cap in place
    let mut no_range_cap = config();
    no_range_cap.connectivity.max_pool_peers_per_address_group = 0;
    let (mut dht, _, _c, _pm, _, _s) = setup(no_range_cap, make_node_identity(), onions()).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool.len(), onion_cap);

    // A node that cannot dial onion addresses does not count them: peers that list one beside an IP address are not
    // held back. A node that can dial nothing else has no onion cap.
    let dual = (0..12)
        .map(|i| peer_with_addresses(&[format!("/ip4/54.{i}.0.1/tcp/18189"), onion_address(2000 + i)]))
        .collect::<Vec<_>>();
    for (transports, peers) in [
        (vec![TransportProtocol::Ipv4, TransportProtocol::Ipv6], dual),
        (vec![TransportProtocol::Onion], onions()),
    ] {
        let (mut dht, _, _c, _pm, _s) =
            setup_with_peer_manager(config(), build_peer_manager_with_transports(transports.clone()), peers).await;
        dht.refresh_random_pool().await.unwrap();
        assert_eq!(dht.random_pool.len(), 12, "{transports:?}");
    }
}

/// Story 20.15a (D-834, N-4): the peers that served the node before its last stop are the first it dials, and an inbound flood that arrives
/// first, with the whole flood connected before the node dials anything, takes none of their places. The honest control (no anchors) starts as
/// before: the pool fills from the peer table, with nothing dialled ahead of it.
#[tokio::test]
async fn story_20_15a_anchors_are_dialled_first_and_an_inbound_flood_takes_none_of_their_places() {
    const OTHERS: usize = 30;
    const FLOOD: usize = 200;
    let anchors = (0..3).map(|i| peer_at(&format!("/ip4/50.{}.0.1/tcp/18189", 200 + i))).collect::<Vec<_>>();
    let anchor_ids = ids(&anchors);
    let others = (0..OTHERS).map(|i| peer_at(&format!("/ip4/60.{i}.0.1/tcp/18189"))).collect::<Vec<_>>();
    let all = anchors.iter().chain(others.iter()).cloned().collect::<Vec<_>>();

    for with_anchors in [true, false] {
        let config = DhtConfig {
            anchor_peers: if with_anchors { anchor_ids.clone() } else { Vec::new() },
            ..Default::default()
        };
        let pool_size = config.num_neighbouring_nodes + config.num_random_nodes;
        let (mut dht, _, connectivity, _peer_manager, _, _shutdown) =
            setup(config, make_node_identity(), all.clone()).await;

        // The restart: the listener is up before the pool is, and a flood is already connected in
        let mut flood = Vec::new();
        for _ in 0..FLOOD {
            let node_id = make_node_identity().node_id().clone();
            let (conn, _) = inbound(node_id.clone());
            dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn)))
                .await
                .unwrap();
            flood.push(node_id);
        }
        assert!(dht.random_pool.is_empty() && dht.connection_handles.is_empty(), "the flood alone fills nothing");

        dht.dial_anchors().await.unwrap();
        if with_anchors {
            async_assert!(
                connectivity.get_dialed_peers().await.len() >= 3,
                max_attempts = 50,
                interval = Duration::from_millis(20),
            );
            assert_eq!(connectivity.get_dialed_peers().await, anchor_ids, "the anchors are the first dials, in order");
        } else {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert!(connectivity.get_dialed_peers().await.is_empty(), "no anchors: nothing is dialled ahead of the pool");
        }
        dht.refresh_random_pool().await.unwrap();
        let mut connections = HashMap::new();
        answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;

        // More of the flood arrives while the pool connects
        for _ in 0..FLOOD {
            let node_id = make_node_identity().node_id().clone();
            let (conn, _) = inbound(node_id.clone());
            dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn)))
                .await
                .unwrap();
            flood.push(node_id);
        }
        answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;

        assert!(dht.random_pool.len() >= pool_size, "with_anchors={with_anchors}: the pool is full");
        assert!(dht.connection_handles.iter().all(|c| c.direction().is_outbound()));
        assert!(flood.iter().all(|id| !dht.random_pool.contains(id) && !holds_handle(&dht, id)), "no inbound peer is pooled");
        if with_anchors {
            for id in &anchor_ids {
                assert!(dht.random_pool.contains(id) && holds_handle(&dht, id), "anchor {id} is pooled and connected");
            }
        }
    }
}

/// Story 20.15a: a stale anchor costs one failed dial and never a stall; an anchor the peer table does not know, or has banned, is not dialled.
#[tokio::test]
async fn story_20_15a_a_stale_unknown_or_banned_anchor_costs_a_dial_at_most() {
    let good = peer_at("/ip4/50.1.0.1/tcp/18189");
    let stale = peer_at("/ip4/50.2.0.1/tcp/18189");
    let mut banned = peer_at("/ip4/50.3.0.1/tcp/18189");
    banned.banned_until = Some(chrono::Utc::now().naive_utc() + chrono::Duration::hours(1));
    let unknown = peer_at("/ip4/50.4.0.1/tcp/18189");
    let others = (0..20).map(|i| peer_at(&format!("/ip4/60.{i}.0.1/tcp/18189"))).collect::<Vec<_>>();
    let known = [good.clone(), stale.clone(), banned.clone()].into_iter().chain(others).collect::<Vec<_>>();
    let config = DhtConfig {
        anchor_peers: vec![good.node_id.clone(), unknown.node_id.clone(), banned.node_id.clone(), stale.node_id.clone()],
        ..Default::default()
    };
    let pool_size = config.num_neighbouring_nodes + config.num_random_nodes;
    let (mut dht, _, connectivity, _pm, _, _shutdown) = setup(config, make_node_identity(), known).await;
    dht.dial_anchors().await.unwrap();
    async_assert!(
        connectivity.get_dialed_peers().await.len() >= 2,
        max_attempts = 50,
        interval = Duration::from_millis(20),
    );
    assert_eq!(connectivity.get_dialed_peers().await, vec![good.node_id.clone(), stale.node_id.clone()]);

    // The stale anchor does not answer: the pool is filled round it
    let dead = HashSet::from([stale.node_id.clone()]);
    let mut connections = HashMap::new();
    for _ in 0..3 {
        no_churn_yet(&mut dht);
        dht.refresh_random_pool().await.unwrap();
        answer_pool_dials(&mut dht, &dead, &mut connections).await;
        let_time_pass(&mut dht, Duration::from_secs(60 * 60));
    }
    assert!(holds_handle(&dht, &good.node_id));
    assert!(!holds_handle(&dht, &stale.node_id));
    assert_eq!(dht.connection_handles.len(), pool_size, "the pool is full without the stale anchor");
}

/// Story 20.15b: the config of a node that fills its pool from the tried and new tables, with a feeler due at every tick
fn tables_config() -> DhtConfig {
    let mut config = DhtConfig::default();
    config.connectivity.tried_new_tables = true;
    config.connectivity.feeler_interval = Duration::ZERO;
    config
}

/// A peer whose one address has never been reached (a row "taken from" someone, not a peer this node dialled)
fn unreached_peer_at(addr: &str) -> Peer {
    let mut peer = create_good_standing_peer(&make_node_identity());
    let addr: Multiaddr = addr.parse().unwrap();
    peer.addresses = MultiaddressesWithStats::from_addresses_with_source(vec![addr], &PeerAddressSource::Config);
    peer
}

/// A peer whose one address came with its own identity claim, as a peer-sync reply stores it: never "configured" (Story 20.15c)
fn claimed_peer_at(addr: &str) -> Peer {
    let address: Multiaddr = addr.parse().unwrap();
    let identity = NodeIdentity::random(&mut rand::rng(), address.clone(), PeerFeatures::COMMUNICATION_NODE);
    let signature = identity.identity_signature_read().as_ref().unwrap().clone();
    let source = PeerAddressSource::FromDiscovery {
        peer_identity_claim: PeerIdentityClaim {
            addresses: vec![address.clone()],
            features: PeerFeatures::COMMUNICATION_NODE,
            signature,
        },
    };
    let mut peer = create_good_standing_peer(&identity);
    peer.addresses = MultiaddressesWithStats::from_addresses_with_source(vec![address], &source);
    peer
}

/// Story 20.15b (D-834), the honest control of the bound: a node whose peers are in the tried table keeps them under a flood of
/// new rows. The flood is `FLOOD` identities in one range, all from one source range, each tick of a simulated day. Written from the
/// constants before the run: the pool draws `ceil(3/4 * 12)` = 9 slots from tried, so the flood, which can only be in new, holds at
/// most the other 3 (which the range cap of Story 18.9 allows it anyway), whatever `FLOOD` is; the honest tried peers are never
/// displaced (the tried table is untouched), and the new table holds at most `MAX_NEW_SLOTS_PER_SOURCE` of the flood's rows.
#[tokio::test]
async fn story_20_15b_an_honest_nodes_tried_peers_keep_their_slots_under_a_flood_of_new_rows() {
    use tari_comms::peer_manager::address_tables::{MAX_NEW_SLOTS_PER_SOURCE, TRIED_SHARE_DENOMINATOR, TRIED_SHARE_NUMERATOR};
    const HONEST: usize = 24;
    const FLOOD: usize = 1_500;
    const TICKS: usize = 60;
    let config = tables_config();
    let pool_size = config.num_neighbouring_nodes + config.num_random_nodes;
    let from_tried = (pool_size * TRIED_SHARE_NUMERATOR).div_ceil(TRIED_SHARE_DENOMINATOR);
    let new_share = pool_size - from_tried;

    let honest = (0..HONEST).map(|i| peer_at(&format!("/ip4/50.{i}.0.1/tcp/18189"))).collect::<Vec<_>>();
    let honest_ids = ids(&honest);
    let (mut dht, _, _connectivity, pm, _, _shutdown) = setup(config, make_node_identity(), honest).await;
    dht.refresh_random_pool().await.unwrap();
    // Peers this node reached before its start are tried, except those whose slot a peer of another range took first (a slot is
    // kept by whoever holds it; those go to new, and the draw takes them from there)
    let tried_set: HashSet<NodeId> = honest_ids.iter().filter(|id| pm.is_tried(id)).cloned().collect();
    let (tried_before, _) = pm.address_table_sizes();
    assert_eq!(tried_before, tried_set.len());
    assert!(tried_before >= from_tried, "{tried_before} of {HONEST} honest peers are tried");

    let mut attacker = HashSet::new();
    for i in 0..FLOOD {
        let peer = claimed_peer_at(&format!("/ip4/66.6.{}.{}/tcp/{}", i % 200, i / 200 + 1, 20_000 + i));
        attacker.insert(peer.node_id.clone());
        pm.add_or_update_peer_from_source(peer, "range:ip4:66.6".to_string()).await.unwrap();
    }

    let mut connections = HashMap::new();
    let mut max_attacker_slots = 0;
    for t in 0..TICKS {
        let_time_pass(&mut dht, Duration::from_secs(2 * 60));
        dht.refresh_random_pool().await.unwrap();
        answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;
        if !dht.connection_handles.is_empty() {
            let node_id = dht.connection_handles[t % dht.connection_handles.len()].peer_node_id().clone();
            dht.handle_connectivity_event(ConnectivityEvent::PeerDisconnected(node_id, Minimized::No))
                .await
                .unwrap();
        }
        let slots = dht.random_pool.iter().filter(|p| attacker.contains(p)).count();
        assert!(slots <= new_share, "tick {t}: the flood holds {slots} pool slots, over the new share of {new_share}");
        max_attacker_slots = max_attacker_slots.max(slots);
    }
    assert!(max_attacker_slots > 0, "the flood was a real candidate: the control is not vacuous");

    let (tried_after, new_after) = pm.address_table_sizes();
    assert_eq!(tried_after, tried_before, "the flood displaced no tried peer");
    assert!(tried_set.iter().all(|id| pm.is_tried(id)), "every tried peer is still tried");
    assert!(
        new_after <= MAX_NEW_SLOTS_PER_SOURCE + (HONEST - tried_before),
        "{new_after} new rows from one source, over {MAX_NEW_SLOTS_PER_SOURCE}"
    );
    answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;
    let honest_connected = dht.connection_handles.iter().filter(|c| !attacker.contains(c.peer_node_id())).count();
    assert!(honest_connected >= from_tried, "only {honest_connected} honest peers are connected");
}

/// Story 20.15b, the honest control for starvation: a fresh node that knows one configured peer, with the tables on, reaches the
/// proactive dialer's floor of 8 outbound peers in at least 4 address ranges within three pool ticks of simulated time (the bound of
/// Story 20.1's control, from the same constants), with one learned address in each range dead and three of the learned peers
/// connecting in first.
#[tokio::test]
async fn story_20_15b_a_fresh_node_with_one_configured_peer_still_reaches_eight_outbound_peers_in_four_ranges() {
    const MIN_RANGES: usize = 4;
    const RANGES: usize = 6;
    const PER_RANGE: usize = 5;
    let config = tables_config();
    let wanted = ConnectivityConfig::default().proactive_dialing_floor;
    let tick = config.connectivity.update_interval;
    let bound = tick * 3;

    let configured = unreached_peer_at("/ip4/60.0.0.1/tcp/18189");
    let configured_id = configured.node_id.clone();
    let (mut dht, _, connectivity, peer_manager, _, _shutdown) = setup(config, make_node_identity(), vec![configured]).await;
    let mut connections = HashMap::new();
    let mut dead = HashSet::new();

    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool, vec![configured_id.clone()]);
    answer_pool_dials(&mut dht, &dead, &mut connections).await;
    assert!(holds_handle(&dht, &configured_id));

    let mut learned = Vec::new();
    for range in 0..RANGES {
        for i in 0..PER_RANGE {
            let peer = unreached_peer_at(&format!("/ip4/{}.1.{i}.1/tcp/18189", 61 + range));
            if i == 0 {
                dead.insert(peer.node_id.clone());
            }
            learned.push(peer.node_id.clone());
            peer_manager
                .add_or_update_peer_from_source(peer, "range:ip4:60.0".to_string())
                .await
                .unwrap();
        }
    }
    for node_id in [&learned[1], &learned[PER_RANGE + 1], &learned[2 * PER_RANGE + 1]] {
        let (conn, _) = inbound(node_id.clone());
        connectivity.add_active_connection(conn.clone()).await;
        dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn)))
            .await
            .unwrap();
    }

    let mut elapsed = Duration::ZERO;
    while dht.connected_random_pool_peers() < wanted && elapsed < bound {
        elapsed += tick;
        let_time_pass(&mut dht, tick);
        dht.refresh_random_pool().await.unwrap();
        answer_pool_dials(&mut dht, &dead, &mut connections).await;
    }

    let connected = dht.connected_random_pool_peers();
    assert!(connected >= wanted, "{connected} outbound peers after {elapsed:?} (bound {bound:?}), wanted {wanted}");
    assert!(dht.connection_handles.iter().all(|c| c.direction().is_outbound()));
    let held = dht.connection_handles.iter().map(|c| c.peer_node_id().clone()).collect::<Vec<_>>();
    let ranges = connected_pool_groups_of(&peer_manager.get_peers_by_node_ids(&held).await.unwrap());
    assert!(ranges.len() >= MIN_RANGES, "outbound peers cover {} ranges: {ranges:?}", ranges.len());
}

/// Story 20.15b: an ordinary pool dial that is answered does not move a row from new to tried: only a feeler does.
#[tokio::test]
async fn story_20_15b_a_pool_dial_that_was_answered_does_not_move_a_row() {
    let learned = unreached_peer_at("/ip4/61.1.0.1/tcp/18189");
    let id = learned.node_id.clone();
    let (mut dht, _, _connectivity, pm, _, _shutdown) = setup(tables_config(), make_node_identity(), vec![learned]).await;
    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool, vec![id.clone()]);
    let mut connections = HashMap::new();
    answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;
    assert!(holds_handle(&dht, &id), "the dial was answered and the peer is pooled");
    assert!(pm.address_table_sizes() == (0, 1) && !pm.is_tried(&id), "an answered ordinary dial leaves the row in new");
}

/// Story 20.15b: a row moves from new to tried only through a feeler dial that is answered. One feeler at a time. An answered one
/// moves the row, and its connection is hung up and never pooled, so the feeler is never counted against the pool. An unanswered
/// one marks the row (three marks end its place in the draws) and costs nothing else.
#[tokio::test]
async fn story_20_15b_a_row_moves_to_tried_only_through_an_answered_feeler_that_is_never_pooled() {
    let learned = unreached_peer_at("/ip4/61.1.0.1/tcp/18189");
    let id = learned.node_id.clone();
    let (mut dht, _, connectivity, pm, _, _shutdown) = setup(tables_config(), make_node_identity(), vec![learned]).await;
    pm.sync_address_tables().await.unwrap();
    assert!(!pm.is_tried(&id));

    // The dial waits for an answer: one feeler is in flight, and a second does not start beside it
    connectivity.set_pending_connection(&id).await;
    dht.maybe_start_feeler().await.unwrap();
    assert!(dht.is_feeler(&id));
    async_assert!(
        connectivity.get_dialed_peers().await.len() == 1,
        max_attempts = 50,
        interval = Duration::from_millis(20),
    );
    dht.last_feeler = None;
    dht.maybe_start_feeler().await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(connectivity.get_dialed_peers().await.len(), 1, "a second feeler started beside the first");
    assert!(!pm.is_tried(&id), "nothing moves before the answer");

    // The answer: the row is tried, the connection is hung up, and it was never pooled
    let (conn, disconnected) = outbound(id.clone());
    connectivity.add_active_connection(conn.clone()).await;
    async_assert!(pm.is_tried(&id), max_attempts = 50, interval = Duration::from_millis(20));
    async_assert!(disconnected.load(Ordering::SeqCst), max_attempts = 50, interval = Duration::from_millis(20));
    dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn)))
        .await
        .unwrap();
    assert!(!dht.random_pool.contains(&id) && !holds_handle(&dht, &id), "the feeler was pooled");

    // An unanswered feeler marks a row and moves nothing: three marks and it is no longer a candidate
    // A feeler is not spent on a row whose tried slot a good row holds. Slots are random, so about one peer in 256 shares
    // `id`'s: it stays in new, never a candidate, and another is taken
    let silent_id = loop {
        let silent = unreached_peer_at("/ip4/62.1.0.1/tcp/18189");
        let silent_id = silent.node_id.clone();
        pm.add_or_update_peer(silent).await.unwrap();
        if pm.feeler_candidate(&[]).await.unwrap().is_some() {
            break silent_id;
        }
    };
    for _ in 0..tari_comms::peer_manager::address_tables::MAX_FAILURES {
        async_assert!(
            dht.feeler.as_ref().is_none_or(|f| f.done.load(Ordering::Acquire)),
            max_attempts = 50,
            interval = Duration::from_millis(20),
        );
        dht.feeler = None;
        dht.last_feeler = None;
        dht.maybe_start_feeler().await.unwrap();
        assert!(dht.is_feeler(&silent_id));
    }
    async_assert!(
        dht.feeler.as_ref().is_none_or(|f| f.done.load(Ordering::Acquire)),
        max_attempts = 50,
        interval = Duration::from_millis(20),
    );
    assert!(!pm.is_tried(&silent_id));
    assert!(pm.feeler_candidate(&[]).await.unwrap().is_none(), "a row that failed three feelers is not tried again");
}

/// Story 20.15b: dial bookkeeping. A failed pool dial marks the row only while the node holds a live pool connection (three marks and
/// the row is no longer drawn); with none (an outage of the node's own network) no mark is made; an answered pool dial resets the count.
#[tokio::test]
async fn story_20_15b_pool_dial_failures_mark_a_row_only_with_a_live_connection_and_an_answer_resets_them() {
    async fn drawn(pm: &PeerManager, id: &NodeId) -> bool {
        pm.pool_candidates(10, &[], false).await.unwrap().iter().any(|p| &p.node_id == id)
    }
    let target = unreached_peer_at("/ip4/61.1.0.1/tcp/18189");
    let id = target.node_id.clone();
    let holder = unreached_peer_at("/ip4/62.1.0.1/tcp/18189");
    let (mut dht, _, _c, pm, _, _s) = setup(tables_config(), make_node_identity(), vec![target, holder.clone()]).await;
    pm.sync_address_tables().await.unwrap();
    let fail = |id: NodeId| ConnectivityEvent::PeerConnectFailed(id);

    // No live connection: three failures mark nothing
    assert!(dht.connection_handles.is_empty());
    for _ in 0..3 {
        dht.handle_connectivity_event(fail(id.clone())).await.unwrap();
    }
    assert!(drawn(&pm, &id).await, "an outage marks no row");

    // A live pool connection: two failures, an answer resets, so two more are still not three
    let (conn, _) = outbound(holder.node_id.clone());
    dht.connection_handles.push(conn);
    for _ in 0..2 {
        dht.handle_connectivity_event(fail(id.clone())).await.unwrap();
    }
    let (answer, _) = outbound(id.clone());
    dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(answer))).await.unwrap();
    for _ in 0..2 {
        dht.handle_connectivity_event(fail(id.clone())).await.unwrap();
    }
    assert!(drawn(&pm, &id).await, "an answered dial resets the count");

    // Three in a row with a live connection: the row is no longer drawn
    dht.handle_connectivity_event(fail(id.clone())).await.unwrap();
    assert!(!drawn(&pm, &id).await, "three marks end the row's place in the draws");
}

/// Story 20.16: the dials the mock has seen of `node_id` so far
async fn dials_of(connectivity: &ConnectivityManagerMockState, node_id: &NodeId) -> usize {
    connectivity.get_dialed_peers().await.iter().filter(|n| *n == node_id).count()
}

/// Story 20.16 (D-834, N-5): a pinned peer is allow-listed and dialled at start, left alone while connected, redialled after a drop, and never
/// given up: a run of failed dials backs it off (never to nothing) and the next one after the backoff dials it again.
#[tokio::test]
async fn story_20_16_a_pinned_peer_is_dialled_at_start_and_redialled_after_a_drop_for_ever() {
    let pinned = peer_at("/ip4/70.1.0.1/tcp/18189");
    let others = (0..20).map(|i| peer_at(&format!("/ip4/60.{i}.0.1/tcp/18189"))).collect::<Vec<_>>();
    let all = std::iter::once(pinned.clone()).chain(others).collect::<Vec<_>>();
    let (mut dht, _, connectivity, pm, _, _shutdown) = setup(DhtConfig::default(), make_node_identity(), all).await;
    pm.set_pinned_peers(vec![pinned.clone()]).unwrap();

    dht.start_pinned().await.unwrap();
    async_assert!(
        dials_of(&connectivity, &pinned.node_id).await == 1,
        max_attempts = 50,
        interval = Duration::from_millis(20),
    );
    assert_eq!(connectivity.allow_list().await, vec![pinned.node_id.clone()], "a pinned peer is allow-listed");

    // still dialling: not dialled twice
    dht.redial_pinned(true).await.unwrap();
    assert_eq!(dials_of(&connectivity, &pinned.node_id).await, 1, "an in-flight dial is not repeated");

    // it connects: left alone
    let (conn, _) = outbound(pinned.node_id.clone());
    connectivity.add_active_connection(conn.clone()).await;
    dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn))).await.unwrap();
    let_time_pass(&mut dht, Duration::from_secs(120));
    dht.redial_pinned(true).await.unwrap();
    assert_eq!(dials_of(&connectivity, &pinned.node_id).await, 1, "a connected pinned peer is not redialled");

    // it drops: redialled at once
    connectivity.remove_active_connection(&pinned.node_id).await;
    dht.handle_connectivity_event(ConnectivityEvent::PeerDisconnected(pinned.node_id.clone(), Minimized::No)).await.unwrap();
    dht.redial_pinned(true).await.unwrap();
    async_assert!(
        dials_of(&connectivity, &pinned.node_id).await == 2,
        max_attempts = 50,
        interval = Duration::from_millis(20),
    );

    // It then fails twenty times in a row: each failure backs it off, never beyond the ceiling, and it is dialled again after each
    for round in 0..20usize {
        dht.handle_connectivity_event(ConnectivityEvent::PeerConnectFailed(pinned.node_id.clone())).await.unwrap();
        let before = dials_of(&connectivity, &pinned.node_id).await;
        dht.redial_pinned(true).await.unwrap();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(dials_of(&connectivity, &pinned.node_id).await, before, "round {round}: backing off, not redialled at once");
        let_time_pass(&mut dht, Duration::from_secs(11 * 60));
        dht.redial_pinned(true).await.unwrap();
        async_assert!(
            dials_of(&connectivity, &pinned.node_id).await == before + 1,
            max_attempts = 50,
            interval = Duration::from_millis(20),
        );
    }
    // the pool never held it: it was never one of the twelve
    assert!(!dht.random_pool.contains(&pinned.node_id));
}

/// Story 20.16: the honest control. A node with no pinned peer dials, allow-lists and redials nothing for them.
#[tokio::test]
async fn story_20_16_an_unconfigured_node_pins_nothing() {
    let peers = (0..10).map(|i| peer_at(&format!("/ip4/60.{i}.0.1/tcp/18189"))).collect::<Vec<_>>();
    let (mut dht, _, connectivity, pm, _, _shutdown) = setup(DhtConfig::default(), make_node_identity(), peers).await;
    assert!(pm.pinned_peers().is_empty() && !pm.is_connect_only());
    dht.start_pinned().await.unwrap();
    dht.redial_pinned(true).await.unwrap();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(connectivity.get_dialed_peers().await.is_empty());
    assert!(connectivity.allow_list().await.is_empty());
    dht.refresh_random_pool().await.unwrap();
    async_assert!(
        !connectivity.get_dialed_peers().await.is_empty(),
        max_attempts = 50,
        interval = Duration::from_millis(20),
    );
}

/// Story 20.16: a pinned peer is outside the pool's twelve and is never trimmed. With twelve other peers connected and the pinned one too, the
/// pool still holds twelve and the pinned connection is up; a flood of strangers, the pool's own trimming and a ban-worthy event leave it as
/// it was; and a ban an earlier run left on its row is lifted at start.
#[tokio::test]
async fn story_20_16_a_pinned_peer_is_outside_the_twelve_and_survives_trimming_and_a_ban() {
    let pinned = peer_at("/ip4/70.1.0.1/tcp/18189");
    let mut banned_before = pinned.clone();
    banned_before.banned_until = Some(chrono::Utc::now().naive_utc() + chrono::Duration::hours(1));
    let others = (0..40).map(|i| peer_at(&format!("/ip4/60.{i}.0.1/tcp/18189"))).collect::<Vec<_>>();
    let mut config = DhtConfig::default();
    config.minimize_connections = true;
    let pool_size = config.num_neighbouring_nodes + config.num_random_nodes;
    let all = std::iter::once(banned_before).chain(others).collect::<Vec<_>>();
    let (mut dht, _, connectivity, pm, _, _shutdown) = setup(config, make_node_identity(), all).await;
    pm.set_pinned_peers(vec![pinned.clone()]).unwrap();
    assert!(pm.is_peer_banned(&pinned.node_id).await.unwrap(), "an earlier run banned it");
    dht.start_pinned().await.unwrap();
    assert!(!pm.is_peer_banned(&pinned.node_id).await.unwrap(), "the pin lifts the earlier ban");

    // the pinned peer connects first, then the pool fills
    let (pconn, pinned_disconnected) = outbound(pinned.node_id.clone());
    connectivity.add_active_connection(pconn.clone()).await;
    dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(pconn.clone()))).await.unwrap();
    no_churn_yet(&mut dht);
    let mut connections = HashMap::new();
    for _ in 0..4 {
        dht.refresh_random_pool().await.unwrap();
        answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;
    }
    assert_eq!(dht.connected_random_pool_peers(), pool_size, "the pool holds its twelve");
    assert!(!dht.random_pool.contains(&pinned.node_id) && !holds_handle(&dht, &pinned.node_id), "the pinned peer took no slot");
    let fetched = dht.fetch_random_peers(40, &[], false).await.unwrap();
    assert!(!fetched.contains(&pinned.node_id), "the pool never draws a pinned peer");

    // a flood of strangers, then the pool's own trimming
    for _ in 0..100 {
        let (conn, _) = inbound(make_node_identity().node_id().clone());
        dht.handle_connectivity_event(ConnectivityEvent::PeerConnected(Box::new(conn))).await.unwrap();
    }
    dht.minimize_connections().await.unwrap();
    dht.refresh_random_pool().await.unwrap();
    assert!(!pinned_disconnected.load(Ordering::SeqCst) && pconn.is_connected(), "trimming leaves the pinned connection up");
    assert_eq!(dht.connected_random_pool_peers(), pool_size);

    // a ban-worthy event: the flood ban asks, and the peer manager does not ban it
    pm.ban_peer_by_node_id(&pinned.node_id, Duration::from_secs(3600), "flood".to_string()).await.unwrap();
    assert!(!pm.is_peer_banned(&pinned.node_id).await.unwrap(), "a ban-worthy event does not ban a pinned peer");
}

/// Story 20.16: connect-only mode draws nothing for the pool, starts no feeler and dials no anchor that is not pinned: the only dials are the
/// pinned peers'. The control (mode off) fills the pool as before.
#[tokio::test]
async fn story_20_16_connect_only_dials_the_pinned_peers_and_draws_nothing_else() {
    let pinned = peer_at("/ip4/70.1.0.1/tcp/18189");
    let anchor = peer_at("/ip4/50.1.0.1/tcp/18189");
    let others = (0..30).map(|i| peer_at(&format!("/ip4/60.{i}.0.1/tcp/18189"))).collect::<Vec<_>>();
    let all = [pinned.clone(), anchor.clone()].into_iter().chain(others).collect::<Vec<_>>();
    for connect_only in [false, true] {
        let mut config = tables_config();
        config.anchor_peers = vec![anchor.node_id.clone()];
        let (mut dht, _, connectivity, pm, _, _shutdown) = setup(config, make_node_identity(), all.clone()).await;
        pm.set_pinned_peers(vec![pinned.clone()]).unwrap();
        pm.set_connect_only(connect_only);
        dht.start_pinned().await.unwrap();
        dht.dial_anchors().await.unwrap();
        dht.refresh_random_pool().await.unwrap();
        dht.maybe_start_feeler().await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        let dialed = connectivity.get_dialed_peers().await;
        assert!(dialed.contains(&pinned.node_id), "connect_only={connect_only}: the pinned peer is dialled");
        if connect_only {
            assert_eq!(dialed, vec![pinned.node_id.clone()], "connect-only dials the pinned peer and nobody else");
            assert!(dht.random_pool.is_empty() && dht.feeler.is_none());
        } else {
            assert!(dialed.len() > 1 && dialed.contains(&anchor.node_id), "the mode off is the pool as before: {} dials", dialed.len());
        }
    }
}

/// Story 20.15c (D-927), the fresh network: a node on the production configuration whose only peer is a configured seed
/// on loopback dials it on its first pool refresh, and pools a peer it learns from it on a later one. A private address
/// the seed hands over is kept out of the tables and the pool.
#[tokio::test]
async fn story_20_15c_a_fresh_node_with_only_a_loopback_seed_dials_it_on_its_first_pool_refresh_and_pools_a_learned_peer(
) {
    let config = tables_config();
    let tick = config.connectivity.update_interval;
    let mut seed = unreached_peer_at("/ip4/127.0.0.1/tcp/18189");
    seed.add_flags(PeerFlags::SEED);
    let seed_id = seed.node_id.clone();
    let (mut dht, _, connectivity, pm, _, _shutdown) = setup(config, make_node_identity(), vec![seed]).await;
    assert!(!pm.admits_test_addresses(), "the production configuration");

    dht.refresh_random_pool().await.unwrap();
    assert_eq!(dht.random_pool, vec![seed_id.clone()]);
    async_assert!(
        connectivity.get_dialed_peers().await.contains(&seed_id),
        max_attempts = 50,
        interval = Duration::from_millis(20),
    );
    let mut connections = HashMap::new();
    answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;
    assert!(holds_handle(&dht, &seed_id));

    // What a reply of the seed's would store, written straight to the peer manager (the peer-sync path and the claim
    // validator are not run): one public peer and one on the seed's own host
    let public = claimed_peer_at("/ip4/61.1.0.1/tcp/18189");
    let private = claimed_peer_at("/ip4/127.0.0.1/tcp/18190");
    for peer in [&public, &private] {
        pm.add_or_update_peer_from_source(peer.clone(), format!("peer:{seed_id}"))
            .await
            .unwrap();
    }

    let_time_pass(&mut dht, tick);
    dht.refresh_random_pool().await.unwrap();
    assert!(dht.random_pool.contains(&public.node_id), "the learned peer is pooled");
    assert!(!dht.random_pool.contains(&private.node_id), "a private row a peer chose is not");
    answer_pool_dials(&mut dht, &HashSet::new(), &mut connections).await;
    assert!(holds_handle(&dht, &public.node_id) && holds_handle(&dht, &seed_id));
    let (tried, new) = pm.address_table_sizes();
    assert_eq!(tried + new, 2, "the seed and the public peer");
}

/// A burst followed by silence: checked only on the pool's tick (minutes), it is out of the flood window before anyone looks
#[tokio::test]
async fn story_20_29_a_burst_followed_by_silence_is_banned_within_the_flood_window() {
    let config = DhtConfig {
        flood_ban_max_msg_count: 100,
        flood_ban_timespan: Duration::from_secs(2),
        ..DhtConfig::default()
    };
    let (dht, _dht_state, connectivity_state, _, _, shutdown) = setup(config, make_node_identity(), vec![]).await;
    let mut metrics_collector = dht.metrics_collector.clone();
    let (_event_tx, event_rx) = broadcast::channel(1);
    let handle = tokio::spawn(dht.run(event_rx));
    // Past the tick at start-up
    tokio::time::sleep(Duration::from_millis(500)).await;

    let flooder = make_node_identity().node_id().clone();
    for _ in 0..101 {
        assert!(metrics_collector.write_metric_message_received(flooder.clone()));
    }
    let mut banned = vec![];
    for _ in 0..100 {
        banned.extend(connectivity_state.take_banned_peers().await);
        if !banned.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(banned.len(), 1, "{banned:?}");
    assert_eq!(banned[0].0, flooder);

    shutdown.trigger();
    tokio::time::timeout(Duration::from_secs(5), handle)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
}

/// A peer that answers `get_peers` only once the test lets it, so that a request stays in progress
struct HeldPeers(Arc<tokio::sync::Semaphore>);

#[tari_comms::async_trait]
impl crate::rpc::DhtRpcService for HeldPeers {
    async fn get_peers(
        &self,
        _: tari_comms::protocol::rpc::Request<crate::proto::rpc::GetPeersRequest>,
    ) -> Result<
        tari_comms::protocol::rpc::Streaming<crate::proto::rpc::GetPeersResponse>,
        tari_comms::protocol::rpc::RpcStatus,
    > {
        let (tx, rx) = tokio::sync::mpsc::channel(1);
        let release = self.0.clone();
        tokio::spawn(async move {
            let _permit = release.acquire().await;
            let _result = tx.send(Ok(Default::default())).await;
        });
        Ok(tari_comms::protocol::rpc::Streaming::new(rx))
    }
}

/// An outbound connection with a request in progress on it
struct BusyConnection {
    conn: PeerConnection,
    answer: tari_comms::protocol::rpc::ClientStreaming<crate::proto::rpc::GetPeersResponse>,
    release: Arc<tokio::sync::Semaphore>,
    _client: crate::rpc::DhtClient,
    _server: tari_comms::protocol::rpc::mock::MockRpcServer<crate::rpc::DhtService<HeldPeers>>,
}

async fn busy_connection() -> BusyConnection {
    use tari_comms::protocol::{
        ProtocolId,
        rpc::{NamedProtocolService, mock::MockRpcServer},
    };
    let release = Arc::new(tokio::sync::Semaphore::new(0));
    let mut server = MockRpcServer::new(
        crate::rpc::DhtService::new(HeldPeers(release.clone())),
        make_node_identity(),
    );
    server.serve();
    let mut conn = server
        .create_connection(
            make_node_identity().to_peer(),
            ProtocolId::from_static(crate::rpc::DhtClient::PROTOCOL_NAME),
        )
        .await;
    assert!(conn.direction().is_outbound());
    let mut client = conn.connect_rpc::<crate::rpc::DhtClient>().await.unwrap();
    let answer = client.get_peers(Default::default()).await.unwrap();
    BusyConnection {
        conn,
        answer,
        release,
        _client: client,
        _server: server,
    }
}

/// A pool that wants no peer, so that every refresh lets go of all it holds
fn empty_pool_config() -> DhtConfig {
    DhtConfig {
        num_neighbouring_nodes: 0,
        num_random_nodes: 0,
        ..Default::default()
    }
}

async fn pooled(dht: &mut DhtConnectivity, conn: &PeerConnection) {
    dht.random_pool.push(conn.peer_node_id().clone());
    dht.insert_connection_handle(conn.clone()).await.unwrap();
}

/// The pool's rotation frees the slot of a peer whose connection is in use, lets the request on it end, and closes the
/// connection on the next refresh after that. An idle peer's connection is closed at once.
#[tokio::test]
async fn rotation_does_not_close_a_connection_in_use() {
    for entire_pool in [false, true] {
        let (mut dht, _, _c, _pm, _, _s) = setup(empty_pool_config(), make_node_identity(), vec![]).await;
        let mut busy = busy_connection().await;
        let node_id = busy.conn.peer_node_id().clone();
        let (idle, idle_closed) = outbound(make_node_identity().node_id().clone());
        pooled(&mut dht, &busy.conn).await;
        pooled(&mut dht, &idle).await;
        assert!(!dht.holds_no_pool_connection());

        dht.refresh_peer_pools(entire_pool).await.unwrap();
        assert!(idle_closed.load(Ordering::SeqCst), "entire pool: {entire_pool}");
        assert!(!holds_handle(&dht, idle.peer_node_id()));
        assert!(dht.random_pool.is_empty(), "the peer in use kept its slot");
        assert!(busy.conn.is_connected(), "entire pool: {entire_pool}");
        assert!(holds_handle(&dht, &node_id));
        // What is left is no pool connection, so it does not stop the refresh of an empty pool
        assert!(dht.holds_no_pool_connection());

        // Still in use on the next refresh
        dht.refresh_random_pool().await.unwrap();
        assert!(busy.conn.is_connected());

        // The request ends whole, and then the connection goes
        busy.release.add_permits(1);
        let rows = tokio::time::timeout(Duration::from_secs(10), async {
            let mut rows = Vec::new();
            while let Some(row) = futures::StreamExt::next(&mut busy.answer).await {
                rows.push(row);
            }
            rows
        })
        .await
        .unwrap();
        assert!(matches!(rows.as_slice(), [Ok(_)]), "{rows:?}");
        async_assert!(
            {
                dht.refresh_random_pool().await.unwrap();
                !busy.conn.is_connected()
            },
            max_attempts = 100,
            interval = Duration::from_millis(20),
        );
        assert!(!holds_handle(&dht, &node_id));
        assert!(dht.rotated_out.is_empty());
    }
}

/// A peer cannot keep the connection for ever by keeping it busy, but a strong handle, this node's own work, is not cut.
#[tokio::test]
async fn a_busy_peer_that_was_rotated_out_is_closed_after_the_grace_unless_it_is_strongly_held() {
    let (mut dht, _, _c, _pm, _, _s) = setup(empty_pool_config(), make_node_identity(), vec![]).await;
    let busy = busy_connection().await;
    let (held, held_closed) = outbound(make_node_identity().node_id().clone());
    let strong = held.clone_with(RefKind::Strong);
    pooled(&mut dht, &busy.conn).await;
    pooled(&mut dht, &held).await;

    dht.refresh_random_pool().await.unwrap();
    assert!(dht.random_pool.is_empty());
    let_time_pass(&mut dht, super::ROTATED_OUT_GRACE - Duration::from_secs(60));
    dht.refresh_random_pool().await.unwrap();
    assert!(busy.conn.is_connected(), "closed before the grace was over");

    let_time_pass(&mut dht, Duration::from_secs(60));
    dht.refresh_random_pool().await.unwrap();
    assert!(!busy.conn.is_connected(), "a busy peer outlived the grace");
    assert!(!held_closed.load(Ordering::SeqCst), "a strongly held connection was cut");

    drop(strong);
    dht.refresh_random_pool().await.unwrap();
    assert!(held_closed.load(Ordering::SeqCst));
    assert!(dht.connection_handles.is_empty());
    assert!(dht.rotated_out.is_empty());
}
