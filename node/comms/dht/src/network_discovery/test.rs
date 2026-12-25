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
use std::{sync::Arc, time::Duration};

use tari_comms::{
    NodeIdentity,
    PeerManager,
    peer_manager::{Peer, PeerFeatures},
    test_utils::{
        mocks::{ConnectivityManagerMockState, create_connectivity_mock},
        node_identity::build_node_identity,
    },
};
use tari_shutdown::Shutdown;
use tari_test_utils::unpack_enum;
use tokio::sync::broadcast;

use super::{DhtNetworkDiscovery, NetworkDiscoveryConfig};
use crate::{
    DhtConfig,
    event::DhtEvent,
    test_utils::{build_peer_manager, make_node_identity},
};

mod state_machine {
    use super::*;

    async fn setup(
        mut config: DhtConfig,
        node_identity: Arc<NodeIdentity>,
        initial_peers: Vec<Peer>,
    ) -> (
        DhtNetworkDiscovery,
        ConnectivityManagerMockState,
        Arc<PeerManager>,
        Arc<NodeIdentity>,
        broadcast::Receiver<Arc<DhtEvent>>,
        Shutdown,
    ) {
        // Every test needs these to be enabled
        config.network_discovery.enabled = true;

        let peer_manager = build_peer_manager();
        for peer in initial_peers {
            peer_manager.add_or_update_peer(peer).await.unwrap();
        }

        let shutdown = Shutdown::new();
        let (connectivity, mock) = create_connectivity_mock();
        let connectivity_state = mock.get_shared_state();
        mock.spawn();
        // let (dht_requester, mock) = create_dht_actor_mock(1);
        // let dht_state = mock.get_shared_state();
        // mock.spawn();

        let (event_tx, event_rx) = broadcast::channel(2);

        let network_discovery = DhtNetworkDiscovery::new(
            Arc::new(config),
            node_identity.clone(),
            peer_manager.clone(),
            connectivity,
            event_tx,
            shutdown.to_signal(),
        );

        (
            network_discovery,
            connectivity_state,
            peer_manager,
            node_identity,
            event_rx,
            shutdown,
        )
    }

    #[tokio::test]
    async fn it_shuts_down() {
        let (discovery, _, _, _, _, shutdown) = setup(Default::default(), make_node_identity(), vec![]).await;

        shutdown.trigger();
        tokio::time::timeout(Duration::from_secs(5), discovery.run())
            .await
            .unwrap();
    }
}

mod discovery_ready {
    use tari_comms::test_utils::{mocks::ConnectivityManagerMock, node_identity::build_many_node_identities};
    use tokio::sync::RwLock;

    use super::*;
    use crate::{
        BootstrapMethod,
        network_discovery::{
            DhtNetworkDiscoveryRoundInfo,
            ready::DiscoveryReady,
            state_machine::{NetworkDiscoveryContext, StateEvent},
        },
    };
    fn setup(
        config: NetworkDiscoveryConfig,
    ) -> (
        Arc<NodeIdentity>,
        Arc<PeerManager>,
        ConnectivityManagerMock,
        DiscoveryReady,
        NetworkDiscoveryContext,
    ) {
        let peer_manager = build_peer_manager();
        let node_identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
        let (connectivity, connectivity_mock) = create_connectivity_mock();
        let (event_tx, _) = broadcast::channel(1);
        let context = NetworkDiscoveryContext {
            config: Arc::new(DhtConfig {
                network_discovery: config,
                ..Default::default()
            }),
            peer_manager: peer_manager.clone(),
            connectivity,
            node_identity: node_identity.clone(),
            num_rounds: Default::default(),
            all_attempted_peers: Default::default(),
            event_tx,
            last_round: Default::default(),
            bootstrap_method: Arc::new(RwLock::new(BootstrapMethod::None)),
            bootstrap_started_at: Arc::new(RwLock::new(None)),
        };

        let ready = DiscoveryReady::new(context.clone());
        (node_identity, peer_manager, connectivity_mock, ready, context)
    }

    #[tokio::test]
    async fn it_begins_aggressive_discovery() {
        let (_, pm, _, mut ready, _) = setup(Default::default());
        let node_identities = build_many_node_identities(1, PeerFeatures::COMMUNICATION_NODE);
        for identity in node_identities {
            let mut peer = identity.to_peer();
            let addresses: Vec<_> = peer.addresses.address_iter().cloned().collect();
            for addr in &addresses {
                peer.addresses.mark_last_seen_now(addr);
            }
            pm.add_or_update_peer(peer).await.unwrap();
        }
        let state_event = ready.next_event().await;
        unpack_enum!(StateEvent::BeginDiscovery(params) = state_event);
        assert_eq!(
            params.num_peers_to_request,
            NetworkDiscoveryConfig::default().max_peers_to_sync_per_round
        );
    }

    #[tokio::test]
    async fn it_idles_if_no_sync_peers() {
        let (_, _, _, mut ready, _) = setup(Default::default());
        let state_event = ready.next_event().await;
        unpack_enum!(StateEvent::Idle = state_event);
    }

    #[tokio::test]
    async fn it_idles_if_num_rounds_reached() {
        let config = NetworkDiscoveryConfig {
            min_desired_peers: 0,
            idle_after_num_rounds: 0,
            initial_peer_sync_delay: None,
            ..Default::default()
        };
        let (_, _, _, mut ready, context) = setup(config);
        context
            .set_last_round(DhtNetworkDiscoveryRoundInfo {
                num_new_peers: 1,
                num_duplicate_peers: 0,
                num_succeeded: 1,
                sync_peers: vec![],
                ..Default::default()
            })
            .await;
        let state_event = ready.next_event().await;
        unpack_enum!(StateEvent::Idle = state_event);
    }

    #[tokio::test]
    async fn it_transitions_to_idle() {
        let config = NetworkDiscoveryConfig {
            min_desired_peers: 0,
            idle_after_num_rounds: 0,
            initial_peer_sync_delay: None,
            ..Default::default()
        };
        let (_, _, _, mut ready, context) = setup(config);
        context
            .set_last_round(DhtNetworkDiscoveryRoundInfo {
                num_succeeded: 1,
                ..Default::default()
            })
            .await;
        let state_event = ready.next_event().await;
        unpack_enum!(StateEvent::Idle = state_event);
    }
}

mod story_20_2 {
    use std::collections::HashMap;

    use futures::StreamExt;
    use tari_comms::peer_manager::{MAX_UNREACHED_PEERS_PER_SOURCE, NodeId};
    use tokio::sync::RwLock;

    use super::*;
    use crate::{
        BootstrapMethod,
        network_discovery::{
            DhtNetworkDiscoveryRoundInfo,
            discovering::Discovering,
            on_connect::{MAX_PREV_SYNCED_PEERS, OnConnect},
            state_machine::{DiscoveryParams, MAX_ATTEMPTED_SYNC_PEERS, NetworkDiscoveryContext},
        },
        rpc::UnvalidatedPeerInfo,
    };

    fn context() -> NetworkDiscoveryContext {
        let (connectivity, _) = create_connectivity_mock();
        let (event_tx, _) = broadcast::channel(1);
        NetworkDiscoveryContext {
            config: Arc::new(DhtConfig::default()),
            peer_manager: build_peer_manager(),
            connectivity,
            node_identity: build_node_identity(PeerFeatures::COMMUNICATION_NODE),
            num_rounds: Default::default(),
            all_attempted_peers: Default::default(),
            event_tx,
            last_round: Default::default(),
            bootstrap_method: Arc::new(RwLock::new(BootstrapMethod::None)),
            bootstrap_started_at: Arc::new(RwLock::new(None)),
        }
    }

    /// A signed claim as a sync peer relays it, with one public address of its own network group
    fn relayed_peer(n: usize) -> UnvalidatedPeerInfo {
        let address = format!("/ip4/{}.{}.1.1/tcp/18189", 11 + n / 250, n % 250)
            .parse()
            .unwrap();
        let identity = NodeIdentity::random(&mut rand::rng(), address, PeerFeatures::COMMUNICATION_NODE);
        let signature = identity.identity_signature_read().as_ref().unwrap().clone();
        UnvalidatedPeerInfo {
            public_key: identity.public_key().clone(),
            claims: vec![tari_comms::peer_manager::PeerIdentityClaim {
                addresses: identity.public_addresses(),
                features: PeerFeatures::COMMUNICATION_NODE,
                signature,
            }],
        }
    }

    async fn dial_candidates(context: &NetworkDiscoveryContext) -> usize {
        context
            .peer_manager
            .get_available_dial_candidates(&[], None, false, true, &HashMap::new(), chrono::NaiveDateTime::MIN)
            .await
            .unwrap()
            .len()
    }

    /// Both ways a connected sync peer's reply is stored hold it to its source's quota
    #[tokio::test]
    async fn story_20_2_peer_sync_replies_from_one_source_add_at_most_the_quota() {
        for on_connect in [true, false] {
            let context = context();
            let on_connect_state = OnConnect::new(context.clone());
            let mut discovering = Discovering::new(
                DiscoveryParams {
                    peers: vec![],
                    num_peers_to_request: 500,
                },
                context.clone(),
            );
            let source = "range:ip4:99.9";
            let rows = MAX_UNREACHED_PEERS_PER_SOURCE + 30;
            for n in 0..rows {
                if on_connect {
                    on_connect_state
                        .validate_and_add_peer(relayed_peer(n), source)
                        .await
                        .unwrap();
                } else {
                    discovering
                        .validate_and_add_peer(relayed_peer(n), source)
                        .await
                        .unwrap();
                }
            }
            assert_eq!(context.peer_manager.count().await, rows, "on_connect: {on_connect}");
            assert_eq!(
                dial_candidates(&context).await,
                MAX_UNREACHED_PEERS_PER_SOURCE,
                "on_connect: {on_connect}"
            );
        }
    }

    #[test]
    fn story_20_2_the_list_of_peers_synced_on_connect_is_bounded() {
        let mut on_connect = OnConnect::new(context());
        let ids = (0..MAX_PREV_SYNCED_PEERS + 50)
            .map(|_| NodeId::from_public_key(make_node_identity().public_key()))
            .collect::<Vec<_>>();
        for id in &ids {
            on_connect.remember_synced(id.clone());
            assert!(on_connect.prev_synced.len() <= MAX_PREV_SYNCED_PEERS);
        }
        // The ones remembered longest are forgotten
        assert_eq!(on_connect.prev_synced, ids[50..]);
    }

    #[tokio::test]
    async fn story_20_2_the_list_of_attempted_sync_peers_is_bounded() {
        let context = context();
        let ids = (0..MAX_ATTEMPTED_SYNC_PEERS + 50)
            .map(|_| NodeId::from_public_key(make_node_identity().public_key()))
            .collect::<Vec<_>>();
        for round in ids.chunks(5) {
            // Each round's peers twice: one already held is not added again
            for _ in 0..2 {
                context
                    .set_last_round(DhtNetworkDiscoveryRoundInfo {
                        sync_peers: round.to_vec(),
                        ..Default::default()
                    })
                    .await;
            }
            assert!(context.all_attempted_peers.read().await.len() <= MAX_ATTEMPTED_SYNC_PEERS);
        }
        assert_eq!(*context.all_attempted_peers.read().await, ids[50..]);
    }

    fn reply_of(count: usize, pulled: Arc<std::sync::atomic::AtomicUsize>) -> impl futures::Stream<Item = Result<crate::proto::rpc::GetPeersResponse, tari_comms::protocol::rpc::RpcError>> + Unpin {
        Box::pin(futures::stream::iter(0..count).map(move |n| {
            pulled.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(crate::proto::rpc::GetPeersResponse {
                peer: Some(relayed_peer(n).into()),
            })
        }))
    }

    /// Story 20.17 (D-834, AGC-09 N-6, E11): the first peer that reaches a node cannot hand it its table. Whatever a
    /// peer's `get_peers` reply holds, the node takes `FIRST_CONTACT_PEER_ROWS` rows of it and stops reading.
    #[tokio::test]
    async fn first_contact_peer_cannot_supply_more_than_n_rows() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        use crate::network_discovery::{FIRST_CONTACT_PEER_ROWS, absorb_first_contact_rows};

        let n = FIRST_CONTACT_PEER_ROWS as usize;
        assert!(n < MAX_UNREACHED_PEERS_PER_SOURCE, "the first contact is held tighter than a source's quota");
        for sent in [n + 1, 500, 10_000] {
            let context = context();
            let pulled = Arc::new(AtomicUsize::new(0));
            let added = absorb_first_contact_rows(
                &context.peer_manager,
                &context.config,
                "range:ip4:99.9",
                &NodeId::from_public_key(make_node_identity().public_key()),
                reply_of(sent, pulled.clone()),
            )
            .await;
            assert_eq!(added, n, "a peer that sent {sent} rows");
            assert_eq!(context.peer_manager.count().await, n, "a peer that sent {sent} rows");
            assert_eq!(dial_candidates(&context).await, n, "a peer that sent {sent} rows");
            assert!(pulled.load(Ordering::SeqCst) <= n, "{} rows were read of {sent}", pulled.load(Ordering::SeqCst));
        }
        // A peer with fewer rows than the bound gives them all
        let context = context();
        let added = absorb_first_contact_rows(
            &context.peer_manager,
            &context.config,
            "range:ip4:99.9",
            &NodeId::from_public_key(make_node_identity().public_key()),
            reply_of(8, Arc::new(AtomicUsize::new(0))),
        )
        .await;
        assert_eq!(added, 8);
    }
}

mod seed_reached_late {
    use tari_comms::{
        Minimized,
        connectivity::{ConnectivityEvent, ConnectivityStatus},
        peer_manager::PeerFlags,
        protocol::{
            ProtocolId,
            rpc::{NamedProtocolService, mock::MockRpcServer},
        },
    };
    use tokio::time;

    use super::*;
    use crate::{rpc, rpc::DhtRpcServiceImpl};

    struct Node {
        connectivity: ConnectivityManagerMockState,
        peer_manager: Arc<PeerManager>,
        seed: Arc<NodeIdentity>,
        /// An event can be published only while somebody listens
        _events: broadcast::Receiver<ConnectivityEvent>,
        _server: Option<Box<dyn std::any::Any + Send>>,
        _shutdown: Shutdown,
    }

    /// A node with one seed, running discovery, with one stranger connected in, and the seed down
    async fn start() -> Node {
        start_with(make_node_identity(), None, None, vec![], true).await
    }

    impl Node {
        async fn knows(&self, peer: &Peer) -> bool {
            self.peer_manager
                .find_by_node_id(&peer.node_id)
                .await
                .unwrap()
                .is_some()
        }
    }

    /// `start` as `me`. With `other` there is a second seed, whose dial never ends if the flag is set: the node is
    /// then returned while SeedStrap still waits. With `answer` the dial of SeedStrap opens a connection to the first
    /// seed, which gives those rows. With a `table` of rows the node starts with those, and enough of them make it
    /// skip SeedStrap.
    async fn start_with(
        me: Arc<NodeIdentity>,
        other: Option<(Arc<NodeIdentity>, bool)>,
        answer: Option<Vec<Peer>>,
        table: Vec<Peer>,
        listed: bool,
    ) -> Node {
        let seed = make_node_identity();
        let mut seed_peer = seed.to_peer();
        seed_peer.add_flags(PeerFlags::SEED);
        let peer_manager = build_peer_manager();
        peer_manager.add_or_update_peer(seed_peer.clone()).await.unwrap();

        let skips = table.len() >= DhtConfig::default_local_test().network_discovery.min_desired_peers;
        for row in table {
            peer_manager.add_or_update_peer(row).await.unwrap();
        }

        let (connectivity, mock) = create_connectivity_mock();
        let state = mock.get_shared_state();
        mock.spawn();
        let mut seeds = vec![seed_peer];
        if let Some((other, hangs)) = &other {
            let mut peer = other.to_peer();
            peer.add_flags(PeerFlags::SEED);
            peer_manager.add_or_update_peer(peer.clone()).await.unwrap();
            if *hangs {
                state.set_pending_connection(other.node_id()).await;
            }
            seeds.push(peer);
        }
        // Unlisted: the connectivity manager gives no seed, as it does when it cannot read its table
        if listed {
            state.set_seeds(seeds).await;
        }
        // With an answer, the dial SeedStrap makes waits until the seed's side is ready
        if answer.is_some() {
            state.set_pending_connection(seed.node_id()).await;
        }
        state.set_connectivity_status(ConnectivityStatus::Online(1)).await;

        let mut config = DhtConfig::default_local_test();
        config.network_discovery.enabled = true;
        let shutdown = Shutdown::new();
        let (event_tx, _) = broadcast::channel(8);
        let events = connectivity.get_event_subscription();
        DhtNetworkDiscovery::new(
            Arc::new(config),
            me,
            peer_manager.clone(),
            connectivity,
            event_tx,
            shutdown.to_signal(),
        )
        .spawn();
        let server: Option<Box<dyn std::any::Any + Send>> = match answer {
            Some(rows) => {
                time::sleep(Duration::from_secs(1)).await;
                let (conn, server) = serving_seed(&seed, &rows).await;
                state.add_active_connection(conn).await;
                Some(Box::new(server))
            },
            None => None,
        };
        let settle = if other.as_ref().is_some_and(|o| o.1) { 1 } else { 60 };
        time::sleep(Duration::from_secs(settle)).await;
        assert_eq!(
            state.is_peer_dialed(seed.node_id()).await,
            listed && !skips,
            "SeedStrap is run at start unless the table is full enough"
        );

        Node {
            connectivity: state,
            peer_manager,
            seed,
            _events: events,
            _server: server,
            _shutdown: shutdown,
        }
    }

    /// A seed that answers peer requests with `peers`, and the connection this node dialled to it
    async fn serving_seed(seed: &NodeIdentity, peers: &[Peer]) -> (tari_comms::PeerConnection, impl Sized + use<>) {
        let seed_peers = build_peer_manager();
        for peer in peers {
            seed_peers.add_or_update_peer(peer.clone()).await.unwrap();
        }
        let mut server = MockRpcServer::new(
            rpc::DhtService::new(DhtRpcServiceImpl::new(
                seed_peers,
                Arc::new(DhtConfig::default_local_test()),
            )),
            make_node_identity(),
        );
        server.serve();
        let conn = server
            .create_connection(seed.to_peer(), ProtocolId::from_static(rpc::DhtClient::PROTOCOL_NAME))
            .await;
        (conn, server)
    }

    /// Promise: a seed that was down at start and is reached later is asked for peers, and not again while this node
    /// has as many outbound connections as the dialing floor asks for.
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_seed_reached_after_a_failed_seed_strap_is_asked_for_peers() {
        let node = start().await;
        let known = make_node_identity().to_peer();
        let (conn, _server) = serving_seed(&node.seed, std::slice::from_ref(&known)).await;
        assert!(
            node.peer_manager
                .find_by_node_id(&known.node_id)
                .await
                .unwrap()
                .is_none()
        );

        node.connectivity.add_active_connection(conn.clone()).await;
        node.connectivity
            .publish_event(ConnectivityEvent::PeerConnected(Box::new(conn.clone())));
        time::sleep(Duration::from_secs(60)).await;
        assert!(
            node.peer_manager
                .find_by_node_id(&known.node_id)
                .await
                .unwrap()
                .is_some()
        );

        node.connectivity.take_dialed_peers().await;
        node.connectivity.set_dialing_floor_met(true).await;
        node.connectivity.publish_event(ConnectivityEvent::PeerDisconnected(
            node.seed.node_id().clone(),
            Minimized::No,
        ));
        time::sleep(Duration::from_secs(11 * 60)).await;
        node.connectivity
            .publish_event(ConnectivityEvent::PeerConnected(Box::new(conn)));
        time::sleep(Duration::from_secs(60)).await;
        assert!(!node.connectivity.is_peer_dialed(node.seed.node_id()).await);
    }

    /// Promise: while the seed gives nothing, it is asked again at most once in ten minutes, however often it is
    /// reached
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_seed_that_gives_nothing_is_asked_at_most_once_in_ten_minutes() {
        let node = start().await;
        node.connectivity.take_dialed_peers().await;
        // Reports the seed as reached; every request to it still fails
        let (conn, _server) = serving_seed(&node.seed, &[]).await;

        for _ in 0..30 {
            node.connectivity
                .publish_event(ConnectivityEvent::PeerConnected(Box::new(conn.clone())));
            time::sleep(Duration::from_secs(60)).await;
        }

        assert_eq!(node.connectivity.take_dialed_peers().await, vec![
            node.seed
                .node_id()
                .clone();
            3
        ]);
    }

    /// Two seeds: the dial of one hangs, and the other is reached only after its own dial failed. Returns the node,
    /// the connection to the reached seed, the peer that seed knows and what keeps the seed serving.
    async fn reached_while_another_dial_hangs() -> (Node, Peer, impl Sized) {
        let hanging = make_node_identity();
        let node = start_with(make_node_identity(), Some((hanging.clone(), true)), None, vec![], true).await;
        let known = make_node_identity().to_peer();
        let (conn, server) = serving_seed(&node.seed, std::slice::from_ref(&known)).await;
        node.connectivity.add_active_connection(conn).await;
        (node, known, server)
    }

    /// Promise: a seed reached while SeedStrap is still waiting for another one is asked for peers
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_seed_reached_while_seed_strap_waits_for_another_is_asked() {
        let (node, known, _server) = reached_while_another_dial_hangs().await;
        time::sleep(Duration::from_secs(120)).await;
        assert!(node.knows(&known).await);
    }

    /// Promise: a seed reached is noticed although the event that told of it was lost
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_seed_reached_is_noticed_although_its_event_was_lost() {
        let node = start().await;
        let known = make_node_identity().to_peer();
        let (conn, _server) = serving_seed(&node.seed, std::slice::from_ref(&known)).await;
        node.connectivity.add_active_connection(conn).await;
        // More events than the channel keeps, none of them the one
        for _ in 0..64 {
            node.connectivity
                .publish_event(ConnectivityEvent::ConnectivityStateOnline(1));
        }
        time::sleep(Duration::from_secs(60)).await;
        assert!(node.knows(&known).await);
    }

    /// Reaches the seed once more, now that it knows a peer, and tells whether the node learns of it
    async fn asked_again(node: &Node) -> bool {
        let known = make_node_identity().to_peer();
        let (conn, _server) = serving_seed(&node.seed, std::slice::from_ref(&known)).await;
        node.connectivity.add_active_connection(conn.clone()).await;
        node.connectivity
            .publish_event(ConnectivityEvent::PeerConnected(Box::new(conn)));
        time::sleep(Duration::from_secs(60)).await;
        node.knows(&known).await
    }

    /// Promise: a seed that knows only the other seeds does not end the retry
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_reply_of_seeds_only_does_not_end_the_retry() {
        let other = make_node_identity();
        let mut row = other.to_peer();
        row.add_flags(PeerFlags::SEED);
        let node = start_with(
            make_node_identity(),
            Some((other, false)),
            Some(vec![row]),
            vec![],
            true,
        )
        .await;
        assert!(asked_again(&node).await);
    }

    /// Promise: a seed that knows only this node does not end the retry
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_reply_of_our_own_row_only_does_not_end_the_retry() {
        let me = make_node_identity();
        let node = start_with(me.clone(), None, Some(vec![me.to_peer()]), vec![], true).await;
        assert!(asked_again(&node).await);
    }

    /// Promise: a seed that dialled us is asked for peers over that connection, since this node will not dial it
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_seed_that_dialled_us_is_asked_for_peers() {
        let me = make_node_identity();
        let node = start_with(me.clone(), None, None, vec![], true).await;
        let known = make_node_identity().to_peer();
        let seed_peers = build_peer_manager();
        seed_peers.add_or_update_peer(known.clone()).await.unwrap();
        let mut server = MockRpcServer::new(
            rpc::DhtService::new(DhtRpcServiceImpl::new(
                seed_peers,
                Arc::new(DhtConfig::default_local_test()),
            )),
            node.seed.clone(),
        );
        server.serve();
        let conn = server
            .create_inbound_connection(
                node.seed.to_peer(),
                me.to_peer(),
                ProtocolId::from_static(rpc::DhtClient::PROTOCOL_NAME),
            )
            .await;
        assert!(conn.direction().is_inbound());

        node.connectivity.add_active_connection(conn.clone()).await;
        node.connectivity
            .publish_event(ConnectivityEvent::PeerConnected(Box::new(conn)));
        time::sleep(Duration::from_secs(60)).await;
        assert!(node.knows(&known).await);
    }

    /// As many peers as make a node skip SeedStrap at start, none of which it has a connection to
    fn rows_of_peers_that_are_gone() -> Vec<Peer> {
        let wanted = DhtConfig::default_local_test().network_discovery.min_desired_peers;
        (0..wanted).map(|_| make_node_identity().to_peer()).collect()
    }

    /// Promise: a node restarted with a table of peers that are gone asks a seed it reaches
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_node_restarted_with_dead_peers_asks_a_seed_it_reaches() {
        let node = start_with(make_node_identity(), None, None, rows_of_peers_that_are_gone(), true).await;
        assert!(asked_again(&node).await);
    }

    /// Promise: a node whose SeedStrap went well asks a seed again after it lost its connections, and not before
    #[tokio::test(start_paused = true)]
    async fn story_27_3_after_a_long_outage_a_seed_reached_is_asked_again() {
        let row = make_node_identity().to_peer();
        let node = start_with(make_node_identity(), None, Some(vec![row]), vec![], true).await;
        node.connectivity.set_dialing_floor_met(true).await;
        time::sleep(Duration::from_secs(3 * 60 * 60)).await;
        assert!(!asked_again(&node).await, "asked although the floor is met");

        // The outage takes the connection to the seed too
        node.connectivity.remove_active_connection(node.seed.node_id()).await;
        node.connectivity.set_dialing_floor_met(false).await;
        time::sleep(Duration::from_secs(3 * 60 * 60)).await;
        assert!(asked_again(&node).await);
    }

    /// Promise: asking a seed again leaves a connection to it that was already up
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_connection_already_up_survives_a_rerun() {
        let node = start().await;
        let known = make_node_identity().to_peer();
        let (conn, _server) = serving_seed(&node.seed, std::slice::from_ref(&known)).await;
        node.connectivity.add_active_connection(conn.clone()).await;
        node.connectivity
            .publish_event(ConnectivityEvent::PeerConnected(Box::new(conn.clone())));
        time::sleep(Duration::from_secs(60)).await;
        assert!(node.knows(&known).await, "the seed was not asked");
        assert!(conn.is_connected());
    }

    /// Promise: a connection that SeedStrap opened is closed by it once the seed has answered
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_connection_seed_strap_opened_is_closed() {
        let other = make_node_identity();
        let node = start_with(make_node_identity(), Some((other.clone(), true)), None, vec![], true).await;
        let known = make_node_identity().to_peer();
        let (conn, _server) = serving_seed(&other, std::slice::from_ref(&known)).await;
        // Answers the dial that SeedStrap is waiting for
        node.connectivity.add_active_connection(conn.clone()).await;
        time::sleep(Duration::from_secs(60)).await;
        assert!(node.knows(&known).await, "the seed was not asked");
        assert!(!conn.is_connected());
    }

    /// Promise: a node that could not read its seeds reads them again, and does not give up asking them
    #[tokio::test(start_paused = true)]
    async fn story_27_3_seeds_that_could_not_be_read_are_read_again() {
        let node = start_with(make_node_identity(), None, None, vec![], false).await;
        node.connectivity
            .set_seeds(vec![{
                let mut peer = node.seed.to_peer();
                peer.add_flags(PeerFlags::SEED);
                peer
            }])
            .await;
        let known = make_node_identity().to_peer();
        let (conn, _server) = serving_seed(&node.seed, std::slice::from_ref(&known)).await;
        node.connectivity.add_active_connection(conn).await;
        time::sleep(Duration::from_secs(11 * 60)).await;
        assert!(node.knows(&known).await);
    }

    /// Promise: a SeedStrap that reached no seed does not count as asked, whatever the table holds
    #[tokio::test(start_paused = true)]
    async fn story_27_3_a_seed_strap_that_reached_nobody_does_not_delay_the_retry() {
        let row = make_node_identity().to_peer();
        let node = start_with(make_node_identity(), None, None, vec![row], true).await;
        assert!(asked_again(&node).await);
    }
}
