//  Copyright 2026, The Tari Project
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


//! Story 18.7 (EA-3, D-828): the peer-RPC session pool keeps room for peers this node chose.
//!
//! Policy under test (node-local, never consensus; the numbers below are the TEST's own, the production defaults are
//! in `base_layer/p2p/src/config.rs`):
//! - `RESERVED` of the `GLOBAL` slots are only for priority peers: a peer the node dialled (its connection is
//!   outbound) or one the proven check names.
//! - An inbound stranger holds at most `ADDR_CAP` sessions per IPv4 address or IPv6 /64, however many node ids it
//!   uses. Loopback and exempt CIDRs are not counted (the listener's rule, so a ten-node-on-one-host network syncs).
//!
//! The bound, written before the run from those constants: with no attacker every honest offer is served; with the
//! attacker at saturation the strangers hold at most `GLOBAL - RESERVED` sessions in total and `ADDR_CAP` per
//! address, so a dialled or proven peer's first attempt (one handshake, at most `HANDSHAKE`) is served.

use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
    time::Duration,
};

use tari_shutdown::Shutdown;
use tari_test_utils::unpack_enum;
use tokio::{sync::mpsc, task, time};

use crate::{
    Substream,
    connection_manager::{ConnectionDirection, PeerConnection},
    framing,
    multiplexing::Yamux,
    peer_manager::{NodeId, PeerFeatures},
    protocol::{
        ProtocolEvent,
        ProtocolId,
        ProtocolNotification,
        rpc::{
            RpcError,
            RpcServer,
            error::HandshakeRejectReason,
            handshake::RpcHandshakeError,
            server::NamedProtocolService,
            test::{
                greeting_service::{GreetingClient, GreetingServer, GreetingService},
                mock::create_mocked_rpc_context,
            },
        },
    },
    test_utils::{
        mocks::ConnectivityManagerMockState,
        node_identity::build_node_identity,
        transport::build_multiplexed_connections,
    },
    utils::atomic_ref_counter::AtomicRefCounter,
};

const GLOBAL: usize = 10;
const RESERVED: usize = 4;
const ADDR_CAP: usize = 3;
const HANDSHAKE: Duration = Duration::from_secs(5);

struct Harness {
    notif_tx: mpsc::Sender<ProtocolNotification<Substream>>,
    mock: ConnectivityManagerMockState,
    proven: Arc<Mutex<HashSet<NodeId>>>,
    answered: Arc<Mutex<HashSet<NodeId>>>,
    next_conn: usize,
    _shutdown: Shutdown,
}

struct Peer {
    node_id: NodeId,
    muxer: Yamux,
}

async fn harness() -> Harness {
    harness_with(GreetingService::default()).await
}

async fn harness_with(service: GreetingService) -> Harness {
    harness_capping(service, 0).await
}

/// `proven_per_range` caps the proven peers of one address range that hold the exemption at once (0: no cap)
async fn harness_capping(service: GreetingService, proven_per_range: usize) -> Harness {
    harness_with_limits(service, proven_per_range, RESERVED, ADDR_CAP).await
}

/// `reserved` and `address_cap` are the two session policies; 0 switches one off
async fn harness_with_limits(service: GreetingService, proven_per_range: usize, reserved: usize, address_cap: usize) -> Harness {
    harness_full(service, proven_per_range, reserved, address_cap, false, false).await
}

/// `dialled_check`: a dialled peer is priority only once it is in `answered` (Story 20.15b, DW-1127)
async fn harness_full(
    service: GreetingService,
    proven_per_range: usize,
    reserved: usize,
    address_cap: usize,
    dialled_check: bool,
    tor_loopback: bool,
) -> Harness {
    harness_of(service, proven_per_range, reserved, address_cap, dialled_check, tor_loopback, false, (32, 4)).await
}

/// `network_share`: one address network holds at most its share of the general sessions (DW-1769). `pending`: the limit of
/// handshakes in progress, in all and for one peer.
#[allow(clippy::too_many_arguments)]
async fn harness_of(
    service: GreetingService,
    proven_per_range: usize,
    reserved: usize,
    address_cap: usize,
    dialled_check: bool,
    tor_loopback: bool,
    network_share: bool,
    pending: (usize, usize),
) -> Harness {
    let (notif_tx, notif_rx) = mpsc::channel(32);
    let shutdown = Shutdown::new();
    let (context, mock) = create_mocked_rpc_context();
    let proven: Arc<Mutex<HashSet<NodeId>>> = Arc::default();
    let check_set = proven.clone();
    let answered: Arc<Mutex<HashSet<NodeId>>> = Arc::default();
    let answered_set = answered.clone();
    let mut builder = RpcServer::builder()
        .with_maximum_simultaneous_sessions(GLOBAL)
        .with_reserved_sessions(reserved)
        .with_maximum_sessions_per_address(address_cap)
        .with_network_share_of_sessions(network_share)
        .with_maximum_pending_handshakes(pending.0)
        .with_maximum_pending_handshakes_per_client(pending.1)
        .with_address_exempt_cidrs(vec!["192.0.2.0/24".parse().unwrap()])
        .with_priority_peer(Arc::new(move |id: &NodeId| check_set.lock().unwrap().contains(id)))
        .with_maximum_proven_peers_per_address_range(proven_per_range)
        .with_minimum_client_deadline(Duration::from_secs(0))
        .with_handshake_timeout(HANDSHAKE);
    if tor_loopback {
        builder = builder.with_tor_forwarder_loopback(true);
    }
    if dialled_check {
        builder = builder.with_dialled_priority_check(Arc::new(move |id: &NodeId| answered_set.lock().unwrap().contains(id)));
    }
    let signal = shutdown.to_signal();
    task::spawn(async move {
        let fut = builder
            .finish()
            .add_service(GreetingServer::new(service))
            .serve(notif_rx, context);
        tokio::select! {
            biased;
            _ = signal => {},
            r = fut => r.unwrap(),
        }
    });
    Harness {
        notif_tx,
        mock,
        proven,
        answered,
        next_conn: 0,
        _shutdown: shutdown,
    }
}

impl Harness {
    /// A new node id whose connection (as the connectivity manager reports it) has `addr` and `direction`
    async fn peer(&mut self, addr: &str, direction: ConnectionDirection) -> Peer {
        let peer = self.unlisted_peer().await;
        self.next_conn += 1;
        let (tx, _rx) = mpsc::channel(1);
        self.mock
            .add_active_connection(PeerConnection::new(
                self.next_conn,
                tx,
                peer.node_id.clone(),
                PeerFeatures::COMMUNICATION_NODE,
                format!("/ip{}/{}/tcp/18189", if addr.contains(':') { 6 } else { 4 }, addr)
                    .parse()
                    .unwrap(),
                direction,
                AtomicRefCounter::new(),
            ))
            .await;
        peer
    }

    /// A new node id whose connection the connectivity manager does not report
    async fn unlisted_peer(&mut self) -> Peer {
        let (_, inbound, outbound) = build_multiplexed_connections().await;
        let identity = build_node_identity(PeerFeatures::COMMUNICATION_NODE);
        let node_id = identity.node_id().clone();
        let notif_tx = self.notif_tx.clone();
        let id = node_id.clone();
        let mut incoming = inbound.into_incoming();
        task::spawn(async move {
            use futures::StreamExt;
            while let Some(stream) = incoming.next().await {
                notif_tx
                    .send(ProtocolNotification::new(
                        ProtocolId::from_static(GreetingClient::PROTOCOL_NAME),
                        ProtocolEvent::NewInboundSubstream(id.clone(), stream),
                    ))
                    .await
                    .unwrap();
            }
        });
        Peer { node_id, muxer: outbound }
    }
}

async fn open(peer: &Peer) -> Result<GreetingClient, RpcError> {
    let socket = peer.muxer.get_yamux_control().open_stream().await.unwrap();
    time::timeout(
        HANDSHAKE + Duration::from_secs(1),
        GreetingClient::builder()
            .with_deadline(Duration::from_secs(5))
            .with_handshake_timeout(HANDSHAKE)
            .connect(framing::canonical(socket, 1024)),
    )
    .await
    .expect("a handshake is answered within its timeout")
}

fn assert_refused(result: Result<GreetingClient, RpcError>) {
    match result {
        Err(RpcError::HandshakeError(err)) => {
            unpack_enum!(RpcHandshakeError::Rejected(HandshakeRejectReason::NoServerSessionsAvailable(_)) = err);
        },
        Err(other) => panic!("expected a session refusal, got {other:?}"),
        Ok(_) => panic!("expected a session refusal, the session was served"),
    }
}

/// Every id tries `tries` sessions; returns the sessions held
async fn grab(peers: &[Peer], tries: usize, held: &mut Vec<GreetingClient>) -> usize {
    let mut got = 0;
    for peer in peers {
        for _ in 0..tries {
            if let Ok(client) = open(peer).await {
                held.push(client);
                got += 1;
            }
        }
    }
    got
}

#[tokio::test]
async fn ten_fresh_ids_from_one_address_take_no_more_than_the_cap_and_a_dialled_peer_is_served() {
    // S0: the honest control. No attacker: a dialled peer, a proven inbound peer and a plain inbound stranger are all served.
    {
        let mut h = harness().await;
        let dialled = h.peer("198.51.100.1", ConnectionDirection::Outbound).await;
        let stranger = h.peer("198.51.100.2", ConnectionDirection::Inbound).await;
        let _a = open(&dialled).await.expect("control: the dialled peer is served");
        let _b = open(&stranger).await.expect("control: an inbound stranger is served");
    }

    let mut h = harness().await;
    let mut held = Vec::new();

    // S1: ten fresh ids from one IPv4 address, three tries each: they hold exactly the cap, the rest are refused.
    let mut v4 = Vec::new();
    for _ in 0..10 {
        v4.push(h.peer("203.0.113.7", ConnectionDirection::Inbound).await);
    }
    assert_eq!(grab(&v4, ADDR_CAP, &mut held).await, ADDR_CAP, "ten ids, one IPv4 address: the cap, no more");
    assert_refused(open(&v4[9]).await);

    // S2: ten fresh ids from one IPv6 /64 (different addresses inside it) are counted together.
    let mut v6 = Vec::new();
    for i in 0..10 {
        v6.push(h.peer(&format!("2001:db8:0:1::{:x}", i + 1), ConnectionDirection::Inbound).await);
    }
    assert_eq!(grab(&v6, ADDR_CAP, &mut held).await, ADDR_CAP, "ten ids, one /64: the cap, no more");

    // S3/S4: the attacker moves to many addresses and takes every general slot. Strangers hold at most GLOBAL - RESERVED.
    let mut many = Vec::new();
    for i in 0..GLOBAL {
        many.push(h.peer(&format!("198.51.100.{}", 10 + i), ConnectionDirection::Inbound).await);
    }
    grab(&many, 1, &mut held).await;
    assert_eq!(held.len(), GLOBAL - RESERVED, "strangers never hold more than the general share");
    assert_refused(open(&many[0]).await);

    // The honest peers, with the pool otherwise full: served on the first attempt (one handshake, within HANDSHAKE).
    let dialled = h.peer("198.51.100.200", ConnectionDirection::Outbound).await;
    let _dialled_session = open(&dialled).await.expect("a dialled peer is served while strangers saturate the pool");
    let proven = h.peer("198.51.100.201", ConnectionDirection::Inbound).await;
    assert_refused(open(&proven).await); // not proven yet: a stranger
    h.proven.lock().unwrap().insert(proven.node_id.clone());
    let _proven_session = open(&proven).await.expect("a proven peer is served while strangers saturate the pool");
}

#[tokio::test]
async fn loopback_and_exempt_sources_are_not_capped_per_address() {
    // S6: ten nodes on 127.0.0.1 each sync from one another; the per-address cap does not apply to loopback, nor to an
    // exempt CIDR (the listener's rule).
    let mut h = harness().await;
    let mut held = Vec::new();
    let mut peers = Vec::new();
    for _ in 0..ADDR_CAP + 1 {
        peers.push(h.peer("127.0.0.1", ConnectionDirection::Inbound).await);
    }
    assert_eq!(grab(&peers, 1, &mut held).await, ADDR_CAP + 1, "loopback ids are not counted per address");
    let exempt = h.peer("192.0.2.9", ConnectionDirection::Inbound).await;
    let _s = open(&exempt).await.expect("an exempt source is not counted per address");
}

/// Story 18.8: a REAL RPC session hands its source bucket to the handler's request context (`create_request_context(..).with_source(self.source)`): a non-exempt,
/// non-loopback inbound stranger reads `Some(bucket)` (the IPv4 address, or the IPv6 /64), and loopback, an exempt source and a dialled peer read `None`.
/// Goes red if the `.with_source(self.source)` call is dropped.
#[tokio::test]
async fn a_real_session_hands_its_source_bucket_to_the_handler() {
    use std::net::IpAddr;
    let service = GreetingService::default();
    let mut h = harness_with(service.clone()).await;
    let cases: [(&str, ConnectionDirection, Option<&str>); 6] = [
        ("203.0.113.7", ConnectionDirection::Inbound, Some("203.0.113.7")),
        ("2001:db8:0:1::5", ConnectionDirection::Inbound, Some("2001:db8:0:1::")),
        ("127.0.0.1", ConnectionDirection::Inbound, None),
        ("192.0.2.9", ConnectionDirection::Inbound, None),
        ("198.51.100.1", ConnectionDirection::Outbound, None),
        ("198.51.100.2", ConnectionDirection::Inbound, Some("198.51.100.2")),
    ];
    for (i, (addr, direction, want)) in cases.iter().enumerate() {
        let peer = h.peer(addr, *direction).await;
        let mut client = open(&peer).await.expect("served");
        client
            .say_hello(crate::protocol::rpc::test::greeting_service::SayHelloRequest { name: "x".into(), language: 0 })
            .await
            .unwrap();
        let seen = service.sources();
        assert_eq!(seen.len(), i + 1);
        let want: Option<IpAddr> = want.map(|w| w.parse().unwrap());
        assert_eq!(seen[i], want, "source {addr} ({direction:?})");
    }
}

/// Story 20.12a: a REAL session hands its handler what the server read from the connection: dialled or not, and the address range (an
/// IPv4 /16, an IPv6 /32); loopback and an exempt source have no range. A proven inbound peer is not dialled and keeps its range.
#[tokio::test]
async fn story_20_12a_a_real_session_hands_its_origin_to_the_handler() {
    use crate::{connection_manager::PoolAddressGroup, protocol::rpc::SessionOrigin};
    let service = GreetingService::default();
    let mut h = harness_with(service.clone()).await;
    let range = |r: &str| Some(PoolAddressGroup::Ip(r.parse().unwrap()));
    let cases = [
        ("203.0.113.7", ConnectionDirection::Inbound, false, false, range("203.0.0.0")),
        ("2001:db8:0:1::5", ConnectionDirection::Inbound, false, false, range("2001:db8::")),
        ("127.0.0.1", ConnectionDirection::Inbound, false, false, None),
        ("192.0.2.9", ConnectionDirection::Inbound, false, false, None),
        ("198.51.100.1", ConnectionDirection::Outbound, false, true, range("198.51.0.0")),
        ("198.52.100.2", ConnectionDirection::Inbound, true, false, range("198.52.0.0")),
    ];
    for (i, (addr, direction, proven, dialled, want)) in cases.into_iter().enumerate() {
        let peer = h.peer(addr, direction).await;
        if proven {
            h.proven.lock().unwrap().insert(peer.node_id.clone());
        }
        let mut client = open(&peer).await.expect("served");
        client
            .say_hello(crate::protocol::rpc::test::greeting_service::SayHelloRequest { name: "x".into(), language: 0 })
            .await
            .unwrap();
        let seen = service.origins();
        assert_eq!(seen.len(), i + 1);
        assert_eq!(seen[i], SessionOrigin { dialled, range: want }, "{addr} ({direction:?})");
    }
}

/// Story 20.12a: with both session policies switched off the handler is still told the origin, so the push limits do not go with them.
#[tokio::test]
async fn story_20_12a_the_origin_is_read_with_the_session_policies_off() {
    use crate::{connection_manager::PoolAddressGroup, protocol::rpc::SessionOrigin};
    let service = GreetingService::default();
    let mut h = harness_with_limits(service.clone(), 0, 0, 0).await;
    let peer = h.peer("198.51.100.1", ConnectionDirection::Outbound).await;
    let mut client = open(&peer).await.expect("served");
    client
        .say_hello(crate::protocol::rpc::test::greeting_service::SayHelloRequest { name: "x".into(), language: 0 })
        .await
        .unwrap();
    let range = Some(PoolAddressGroup::Ip("198.51.0.0".parse().unwrap()));
    assert_eq!(service.origins(), vec![SessionOrigin { dialled: true, range }]);
}

/// Story 20.12b: a REAL session tells its handler whether the server counts the peer as one it chose: a dialled or a proven peer, never an
/// inbound stranger; and a dialled peer still counts with both session policies switched off.
#[tokio::test]
async fn story_20_12b_a_real_session_says_whether_its_peer_was_chosen() {
    let hello = || crate::protocol::rpc::test::greeting_service::SayHelloRequest { name: "x".into(), language: 0 };
    let service = GreetingService::default();
    let mut h = harness_with(service.clone()).await;
    for (addr, direction, proven) in [
        ("203.0.113.7", ConnectionDirection::Inbound, false),
        ("198.51.100.1", ConnectionDirection::Outbound, false),
        ("198.52.100.2", ConnectionDirection::Inbound, true),
    ] {
        let peer = h.peer(addr, direction).await;
        if proven {
            h.proven.lock().unwrap().insert(peer.node_id.clone());
        }
        open(&peer).await.expect("served").say_hello(hello()).await.unwrap();
    }
    assert_eq!(service.priorities(), vec![false, true, true]);

    let service = GreetingService::default();
    let mut h = harness_with_limits(service.clone(), 0, 0, 0).await;
    for (addr, direction) in [("198.51.100.1", ConnectionDirection::Outbound), ("203.0.113.7", ConnectionDirection::Inbound)] {
        let peer = h.peer(addr, direction).await;
        open(&peer).await.expect("served").say_hello(hello()).await.unwrap();
    }
    assert_eq!(service.priorities(), vec![true, false]);

    // Where the node says what "answered" means, a dialled peer is chosen only once it has: with the session policies on and off
    for (reserved, address_cap) in [(RESERVED, ADDR_CAP), (0, 0)] {
        let service = GreetingService::default();
        let mut h = harness_full(service.clone(), 0, reserved, address_cap, true, false).await;
        for (addr, answered) in [("198.51.100.1", false), ("198.52.100.2", true)] {
            let peer = h.peer(addr, ConnectionDirection::Outbound).await;
            if answered {
                h.answered.lock().unwrap().insert(peer.node_id.clone());
            }
            open(&peer).await.expect("served").say_hello(hello()).await.unwrap();
        }
        assert_eq!(service.priorities(), vec![false, true], "reserved {reserved}");
    }

    // A proven peer beyond its range's limit of exemptions is served, but not as a chosen one
    const PER_RANGE: usize = 2;
    let service = GreetingService::default();
    let mut h = harness_capping(service.clone(), PER_RANGE).await;
    let mut held = Vec::new();
    for i in 0..=PER_RANGE {
        let peer = h.peer(&format!("198.51.{i}.7"), ConnectionDirection::Inbound).await;
        h.proven.lock().unwrap().insert(peer.node_id.clone());
        let mut client = open(&peer).await.expect("served");
        client.say_hello(hello()).await.unwrap();
        held.push((peer, client));
    }
    assert_eq!(service.priorities(), vec![true, true, false]);
}

/// Story 20.5 (D-834). At most `PER_RANGE` proven inbound peers of one address range (an IPv4 /16) hold the exemption at
/// once, counted over their live sessions, so identities that earn it one after another cannot pile up exempt sessions.
/// The general share is filled by strangers first, so a session served afterwards is a reserved one. Controls: a holder
/// asking again is served, so are a proven peer of another range and a dialled peer of the full range, and a place is
/// free again once a holder has no session left.
#[tokio::test]
async fn story_20_5_few_proven_peers_of_one_address_range_hold_the_session_exemption() {
    const PER_RANGE: usize = 2;
    let mut h = harness_capping(GreetingService::default(), PER_RANGE).await;
    let mut held = Vec::new();
    let mut strangers = Vec::new();
    for i in 0..GLOBAL - RESERVED {
        strangers.push(h.peer(&format!("203.0.{i}.1"), ConnectionDirection::Inbound).await);
    }
    assert_eq!(grab(&strangers, 1, &mut held).await, GLOBAL - RESERVED, "the general share is full");

    let mut same_range = Vec::new();
    for i in 0..=PER_RANGE {
        let peer = h.peer(&format!("198.51.{i}.7"), ConnectionDirection::Inbound).await;
        h.proven.lock().unwrap().insert(peer.node_id.clone());
        same_range.push(peer);
    }
    let first = open(&same_range[0]).await.expect("the first proven peer of the range");
    let _second = open(&same_range[1]).await.expect("the second");
    assert_refused(open(&same_range[PER_RANGE]).await);

    // Controls. Each gives its reserved slot back before the next, so one is always free for the one being tried.
    let again = open(&same_range[1]).await.expect("a holder asking again is not a further identity");
    drop(again);
    time::sleep(Duration::from_millis(500)).await;
    let elsewhere = h.peer("198.52.0.7", ConnectionDirection::Inbound).await;
    h.proven.lock().unwrap().insert(elsewhere.node_id.clone());
    let other_range = open(&elsewhere).await.expect("a proven peer of another range is not counted against this one");
    drop(other_range);
    time::sleep(Duration::from_millis(500)).await;
    let dialled = h.peer("198.51.9.7", ConnectionDirection::Outbound).await;
    h.proven.lock().unwrap().insert(dialled.node_id.clone()); // proven too: dialled is judged first
    let dialled_session = open(&dialled).await.expect("a dialled peer is not counted");
    drop(dialled_session);
    time::sleep(Duration::from_millis(500)).await;
    assert_refused(open(&same_range[PER_RANGE]).await);

    // a holder with no session left frees its place
    drop(first);
    time::sleep(Duration::from_millis(500)).await;
    let _third = open(&same_range[PER_RANGE]).await.expect("a place is free once a holder has no session");
}

/// The measured attack: 16 addresses of one network, each within the per-address cap, held every general session, and an
/// honest stranger from elsewhere was refused. A quarter of the 6 general sessions is below one address's cap of 3, so
/// here a network holds 3.
#[tokio::test]
async fn dw_1769_one_network_cannot_take_every_general_session() {
    for (share, served) in [(false, GLOBAL - RESERVED), (true, ADDR_CAP)] {
        let mut h = harness_of(GreetingService::default(), 0, RESERVED, ADDR_CAP, false, false, share, (32, 4)).await;
        let (mut held, mut hostile) = (Vec::new(), Vec::new());
        for i in 0..GLOBAL {
            hostile.push(h.peer(&format!("203.0.{i}.1"), ConnectionDirection::Inbound).await);
        }
        assert_eq!(grab(&hostile, 1, &mut held).await, served, "one IPv4 /16, network share {share}");
        let honest = h.peer("198.51.100.1", ConnectionDirection::Inbound).await;
        if !share {
            assert_refused(open(&honest).await);
            continue;
        }
        let _honest_session = open(&honest).await.expect("a stranger of another network is served");
        // A peer the node dialled is not counted, even in the network that is at its share
        let dialled = h.peer("203.0.99.1", ConnectionDirection::Outbound).await;
        let _dialled_session = open(&dialled).await.expect("a dialled peer is not counted");
        // A place comes back when a session ends
        drop(held);
        time::timeout(HANDSHAKE, async {
            while open(&hostile[0]).await.is_err() {
                time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the network's places are given back");
    }

    // An IPv6 /32 is one network
    let mut h = harness_of(GreetingService::default(), 0, RESERVED, ADDR_CAP, false, false, true, (32, 4)).await;
    let (mut held, mut hostile) = (Vec::new(), Vec::new());
    for i in 0..GLOBAL {
        hostile.push(h.peer(&format!("2001:db8:{i:x}::1"), ConnectionDirection::Inbound).await);
    }
    assert_eq!(grab(&hostile, 1, &mut held).await, ADDR_CAP, "one IPv6 /32");
}

/// Peers whose connection cannot be read share one bucket: together they hold a network's share of the general
/// sessions (here 3 of 6), so a stranger from a known address is still served. The handler is told the shared bucket and
/// range, so what it limits by address holds for them too.
#[tokio::test]
async fn dw_1126_peers_whose_connection_cannot_be_read_share_one_bucket() {
    use crate::connection_manager::{PoolAddressGroup, UNKNOWN_SOURCE};
    let service = GreetingService::default();
    let mut h = harness_of(service.clone(), 0, RESERVED, ADDR_CAP, false, false, true, (32, 4)).await;
    let (mut held, mut unread) = (Vec::new(), Vec::new());
    for _ in 0..GLOBAL {
        unread.push(h.unlisted_peer().await);
    }
    assert_eq!(grab(&unread, 1, &mut held).await, ADDR_CAP, "ten ids with no readable connection: one share, no more");
    let known = h.peer("198.51.100.1", ConnectionDirection::Inbound).await;
    let _known_session = open(&known).await.expect("a stranger from a known address is served beside them");

    held[0]
        .say_hello(crate::protocol::rpc::test::greeting_service::SayHelloRequest { name: "x".into(), language: 0 })
        .await
        .unwrap();
    assert_eq!(service.sources(), vec![Some(UNKNOWN_SOURCE)]);
    assert_eq!(service.origins()[0].range, Some(PoolAddressGroup::Ip(UNKNOWN_SOURCE)));

    // A place comes back when a session ends
    drop(held);
    time::timeout(HANDSHAKE, async {
        while open(&unread[0]).await.is_err() {
            time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("the bucket's places are given back");
}

/// A substream whose peer never sends its handshake: one byte of it, so that the server decides on it
async fn unfinished(peer: &Peer) -> Substream {
    use tokio::io::AsyncWriteExt;
    let mut socket = peer.muxer.get_yamux_control().open_stream().await.unwrap();
    socket.write_all(&[0u8]).await.unwrap();
    socket.flush().await.unwrap();
    socket
}

/// DW-2045. Free node ids that open substreams and never send their handshakes held every pending slot, and a peer this
/// node chose could not open a session. A quarter of the slots is kept for such peers.
#[tokio::test]
async fn dw_2045_strangers_unfinished_handshakes_leave_room_for_a_chosen_peer() {
    let mut h = harness_of(GreetingService::default(), 0, RESERVED, ADDR_CAP, false, false, true, (4, 4)).await;
    let mut held = Vec::new();
    for i in 0..5 {
        let hostile = h.peer(&format!("203.{i}.113.7"), ConnectionDirection::Inbound).await;
        held.push((unfinished(&hostile).await, hostile));
    }
    time::sleep(Duration::from_millis(500)).await;
    let stranger = h.peer("198.51.100.1", ConnectionDirection::Inbound).await;
    assert_refused(open(&stranger).await);
    let dialled = h.peer("198.51.100.2", ConnectionDirection::Outbound).await;
    let _session = open(&dialled).await.expect("a dialled peer has a slot kept for it");
}

/// DW-2045. One address network holds its share of the pending handshakes, so it does not shut out other strangers.
#[tokio::test]
async fn dw_2045_one_networks_unfinished_handshakes_leave_room_for_other_networks() {
    let mut h = harness_of(GreetingService::default(), 0, RESERVED, ADDR_CAP, false, false, true, (4, 1)).await;
    let mut held = Vec::new();
    for i in 0..3 {
        let hostile = h.peer(&format!("203.0.{i}.7"), ConnectionDirection::Inbound).await;
        held.push((unfinished(&hostile).await, hostile));
    }
    time::sleep(Duration::from_millis(500)).await;
    let stranger = h.peer("198.51.100.1", ConnectionDirection::Inbound).await;
    let _session = open(&stranger).await.expect("a stranger of another network is served");
}

/// Strangers take the whole general share, so any session served afterwards is a reserved one. The caller keeps the
/// returned peers: dropping one closes its connection, which ends its session and frees the slot.
#[must_use]
async fn fill_general_share(h: &mut Harness, held: &mut Vec<GreetingClient>) -> Vec<Peer> {
    let mut strangers = Vec::new();
    for i in 0..GLOBAL - RESERVED {
        strangers.push(h.peer(&format!("203.0.{i}.1"), ConnectionDirection::Inbound).await);
    }
    assert_eq!(grab(&strangers, 1, held).await, GLOBAL - RESERVED, "the general share is full");
    strangers
}

async fn proven_peer(h: &mut Harness, addr: &str) -> Peer {
    let peer = h.peer(addr, ConnectionDirection::Inbound).await;
    h.proven.lock().unwrap().insert(peer.node_id.clone());
    peer
}

/// Story 20.5. A handshake that was accepted and is not finished holds its peer's place: identities that open substreams
/// and hold their handshakes back cannot all be let in. The server decides on a substream before it reads the
/// handshake, so one byte of it is enough to be decided on.
#[tokio::test]
async fn story_20_5_a_proven_peer_with_an_unfinished_handshake_holds_its_place() {
    use tokio::io::AsyncWriteExt;
    const PER_RANGE: usize = 2;
    let mut h = harness_capping(GreetingService::default(), PER_RANGE).await;
    let mut held = Vec::new();
    let _strangers = fill_general_share(&mut h, &mut held).await;

    let mut unfinished = Vec::new();
    for i in 0..PER_RANGE {
        let peer = proven_peer(&mut h, &format!("198.51.{i}.7")).await;
        let mut socket = peer.muxer.get_yamux_control().open_stream().await.unwrap();
        socket.write_all(&[0u8]).await.unwrap();
        socket.flush().await.unwrap();
        time::sleep(Duration::from_millis(500)).await;
        unfinished.push((peer, socket));
    }
    let further = proven_peer(&mut h, "198.51.9.7").await;
    assert_refused(open(&further).await);
}

/// Story 20.5. With the cap on, a source that has no range (loopback, an exempt CIDR) is not counted, and a named peer
/// whose connection cannot be read is a stranger.
#[tokio::test]
async fn story_20_5_proven_peers_with_no_range_are_not_counted_and_an_unread_one_is_a_stranger() {
    let mut h = harness_capping(GreetingService::default(), 1).await;
    let mut held = Vec::new();
    let _strangers = fill_general_share(&mut h, &mut held).await;

    let unread = h.unlisted_peer().await;
    h.proven.lock().unwrap().insert(unread.node_id.clone());
    assert_refused(open(&unread).await);

    let mut uncounted = Vec::new(); // kept alive, so their sessions are all held at once
    for addr in ["127.0.0.1", "127.0.0.1", "192.0.2.9", "192.0.2.10"] {
        let peer = proven_peer(&mut h, addr).await;
        held.push(open(&peer).await.unwrap_or_else(|e| panic!("{addr} is not counted: {e}")));
        uncounted.push(peer);
    }
}

/// Story 20.5. A holder that lost its last session gave its place up: if its standing has expired and it comes back as a
/// stranger, its session does not hold the place against another proven peer of the range.
#[tokio::test]
async fn story_20_5_an_expired_holder_returning_as_a_stranger_holds_no_place() {
    let mut h = harness_capping(GreetingService::default(), 1).await;
    let first = proven_peer(&mut h, "198.51.0.7").await;
    let exempt_session = open(&first).await.expect("the proven peer");
    drop(exempt_session);
    time::sleep(Duration::from_millis(500)).await;
    h.proven.lock().unwrap().remove(&first.node_id);
    let _as_stranger = open(&first).await.expect("served as a stranger, from the general share");

    let mut held = Vec::new();
    let mut strangers = Vec::new();
    for i in 0..GLOBAL - RESERVED - 1 {
        strangers.push(h.peer(&format!("203.0.{i}.1"), ConnectionDirection::Inbound).await);
    }
    assert_eq!(grab(&strangers, 1, &mut held).await, GLOBAL - RESERVED - 1, "the general share is full");
    let next = proven_peer(&mut h, "198.51.1.7").await;
    let _reserved = open(&next).await.expect("the range's one place is free");
}

/// Story 20.15b (D-834, DW-1127): a dialled peer is priority only after it answered. Identities that discovery put in front of the
/// node's dialler are dialled, but until one has answered (the node says so through `with_dialled_priority_check`; the AGC node says
/// "in the tried table", which only an answered feeler or a connection from before the last start gives) it is judged as a stranger:
/// the reserved slots are not its, and the per-address bucket applies. Written from the constants: with the general share full of
/// strangers, `RESERVED` slots are left; a dialled peer that has not answered is refused, one that has answered is served, and the
/// per-address cap of `ADDR_CAP` holds against dialled identities of one address that have not answered. Control: with no check set,
/// every dialled peer is priority, as before.
#[tokio::test]
async fn story_20_15b_a_dialled_peer_is_priority_only_after_it_answered() {
    let mut h = harness_full(GreetingService::default(), 0, RESERVED, ADDR_CAP, true, false).await;
    let mut held = Vec::new();
    let strangers = fill_general_share(&mut h, &mut held).await;

    let unanswered = h.peer("198.51.100.1", ConnectionDirection::Outbound).await;
    assert_refused(open(&unanswered).await);

    let answered = h.peer("198.51.100.2", ConnectionDirection::Outbound).await;
    h.answered.lock().unwrap().insert(answered.node_id.clone());
    let _served = open(&answered).await.expect("a dialled peer that answered takes a reserved slot");

    // Dialled identities of one address that never answered are held to the per-address cap of a stranger, as their reserved
    // slots would otherwise be theirs
    drop(held);
    drop(strangers);
    time::sleep(Duration::from_millis(500)).await;
    let mut sybils = Vec::new();
    for _ in 0..ADDR_CAP + 3 {
        sybils.push(h.peer("203.0.113.9", ConnectionDirection::Outbound).await);
    }
    let mut kept = Vec::new();
    assert_eq!(grab(&sybils, 1, &mut kept).await, ADDR_CAP, "unanswered dialled peers of one address hold at most the cap");

    // Control: with no check set, a dialled peer is priority at once (the node's behaviour before this story)
    let mut control = harness().await;
    let mut control_held = Vec::new();
    let _control_strangers = fill_general_share(&mut control, &mut control_held).await;
    let dialled = control.peer("198.51.100.1", ConnectionDirection::Outbound).await;
    let _ = open(&dialled).await.expect("control: with no check every dialled peer is priority");
}

/// Story 20.28: on a node set behind a Tor forwarder, inbound loopback strangers are ONE group with the Tor group's own session cap, an ordinary
/// peer is unaffected, and a loopback peer the node dialled is not in the group. Goes red if `with_tor_forwarder_loopback` is not read.
#[tokio::test]
async fn story_20_28_loopback_inbound_sessions_share_the_tor_groups_cap_when_set() {
    use crate::connection_manager::TOR_GROUP_MAX_SESSIONS;
    // reserved 0 (no reservation), the address policy on (its cap is ADDR_CAP, which the Tor group must not borrow)
    let mut h = harness_full(GreetingService::default(), 0, 0, ADDR_CAP, false, true).await;
    let mut held = Vec::new();
    let mut tor = Vec::new();
    for _ in 0..TOR_GROUP_MAX_SESSIONS + 2 {
        tor.push(h.peer("127.0.0.1", ConnectionDirection::Inbound).await);
    }
    assert_eq!(
        grab(&tor, 1, &mut held).await,
        TOR_GROUP_MAX_SESSIONS,
        "the Tor group holds its own cap of sessions, no more"
    );
    assert_refused(open(&tor[TOR_GROUP_MAX_SESSIONS]).await);
    // an ordinary stranger is judged by its own address, and a dialled loopback peer is not in the group
    let ordinary = h.peer("203.0.113.7", ConnectionDirection::Inbound).await;
    // the pool has GLOBAL slots, TOR_GROUP_MAX_SESSIONS of them held: two are left for the two peers below
    let _a = open(&ordinary).await.expect("an ordinary inbound peer is unaffected by the Tor group");
    let dialled = h.peer("127.0.0.1", ConnectionDirection::Outbound).await;
    let _b = open(&dialled).await.expect("a loopback peer the node dialled is not in the Tor group");
}

/// Story 20.28: the default is unchanged: with the setting off, loopback inbound strangers are not capped (the ten-node network).
#[tokio::test]
async fn story_20_28_loopback_inbound_sessions_are_exempt_by_default() {
    let mut h = harness_full(GreetingService::default(), 0, 0, ADDR_CAP, false, false).await;
    let mut held = Vec::new();
    let mut peers = Vec::new();
    for _ in 0..GLOBAL {
        peers.push(h.peer("127.0.0.1", ConnectionDirection::Inbound).await);
    }
    assert_eq!(grab(&peers, 1, &mut held).await, GLOBAL, "loopback is exempt with the setting off");
}

/// Story 20.28: on a node set behind a Tor forwarder, proven INBOUND loopback peers share the onion range's proven-peer cap (the second is not given the
/// place and is judged as a stranger, so the full general share refuses it); with the setting off loopback has no range and proven peers are uncapped.
#[tokio::test]
async fn story_20_28_proven_loopback_peers_share_the_onion_cap_when_set() {
    for tor in [true, false] {
        let mut h = harness_full(GreetingService::default(), 1, RESERVED, ADDR_CAP, false, tor).await;
        let mut held = Vec::new();
        let _strangers = fill_general_share(&mut h, &mut held).await;
        let first = proven_peer(&mut h, "127.0.0.1").await;
        let second = proven_peer(&mut h, "127.0.0.1").await;
        let _a = open(&first).await.expect("the first proven loopback peer is served");
        if tor {
            assert_refused(open(&second).await);
        } else {
            let _b = open(&second).await.expect("with the setting off loopback proven peers are not capped");
        }
    }
}
