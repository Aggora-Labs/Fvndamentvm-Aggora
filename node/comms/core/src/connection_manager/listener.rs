// Copyright 2019, The Tari Project
//
// Redistribution and use in source and binary forms, with or without modification, are permitted provided that the
// following conditions are met:
//
// 1. Redistributions of source code must retain the above copyright notice, this list of conditions and the following
// disclaimer.
//
// 2. Redistributions in binary form must reproduce the above copyright notice, this list of conditions and the
// following disclaimer in the documentation and/or other materials provided with the distribution.
//
// 3. Neither the name of the copyright holder nor the names of its contributors may be used to endorse or promote
// products derived from this software without specific prior written permission.
//
// THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES,
// INCLUDING, BUT NOT LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
// DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
// SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
// SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY THEORY OF LIABILITY,
// WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE
// USE OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.

use std::{
    collections::{BTreeMap, HashMap},
    convert::TryInto,
    future::Future,
    io::{Error, ErrorKind},
    net::{IpAddr, Ipv6Addr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};

use futures::FutureExt;
use log::*;
use tari_shutdown::{ShutdownSignal, oneshot_trigger, oneshot_trigger::OneshotTrigger};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::{Semaphore, mpsc},
    time,
};
use tokio_stream::StreamExt;
use tracing::{Instrument, Level, span};

use super::{
    ConnectionManagerConfig,
    ConnectionManagerEvent,
    PeerConnectionInfo,
    common,
    direction::ConnectionDirection,
    error::ConnectionManagerError,
    peer_connection::{self, PeerConnection},
};
#[cfg(feature = "metrics")]
use crate::connection_manager::metrics;
use crate::{
    Minimized,
    PeerManager,
    bounded_executor::BoundedExecutor,
    connection_manager::{
        self_liveness::{LIVENESS_FIRST_LINE_TIMEOUT, LivenessTokens, SelfLivenessSession, take_liveness_token},
        wire_mode::{LIVENESS_WIRE_MODE, WireMode},
    },
    multiaddr::{Multiaddr, Protocol},
    multiplexing::{WriteStallSocket, Yamux},
    noise::NoiseConfig,
    peer_manager::{NodeId, NodeIdentity, peer_source_key},
    protocol::ProtocolId,
    transports::Transport,
    utils::{
        cidr::normalise_ipv4_mapped_cidrs,
        mpsc::{SEND_OR_DROP_TIMEOUT, send_or_drop},
    },
};

const LOG_TARGET: &str = "comms::connection_manager::listener";

/// Tells the connection manager that an inbound connection from `peer_addr` failed, unless it is too busy to take it
/// (see [send_or_drop]). The peer's identity is not known (its upgrade failed), only its address.
async fn notify_inbound_connect_failed(
    conn_man_notifier: &mpsc::Sender<ConnectionManagerEvent>,
    err: ConnectionManagerError,
    peer_addr: &Multiaddr,
) {
    let event = ConnectionManagerEvent::PeerInboundConnectFailed(err);
    if send_or_drop(
        conn_man_notifier,
        event,
        "listener_inbound_connect_failed",
        Some(peer_addr),
    )
    .await
    .is_err()
    {
        debug!(
            target: LOG_TARGET,
            "Dropped the PeerInboundConnectFailed event for the peer at {peer_addr} because the connection manager was \
             busy"
        );
    }
}

/// Closes a connection whose `PeerConnected` event was dropped, so that nothing else knows of it.
///
/// Waits for the connection actor's reply for at most [SEND_OR_DROP_TIMEOUT]: the actor may itself be waiting on the
/// busy connection manager (to report a violation, say), and the caller holds a listener permit. If it does not reply
/// in time, the connection is still torn down once the actor is free: the disconnect request is already queued (this is
/// the only handle, so its request channel is otherwise empty), and dropping the handle closes that channel, which
/// also ends the actor.
pub(super) async fn close_unannounced_connection(mut conn: PeerConnection) {
    debug!(
        target: LOG_TARGET,
        "Dropped the PeerConnected event for peer `{}` ({}) because the connection manager was busy; closing the \
         connection",
        conn.peer_node_id(),
        conn.address()
    );
    let disconnect = conn.disconnect_silent(Minimized::No, "listener: PeerConnected event dropped");
    if time::timeout(SEND_OR_DROP_TIMEOUT, disconnect).await.is_err() {
        debug!(
            target: LOG_TARGET,
            "Connection to peer `{}` did not confirm its disconnect within {:.0?}; it closes once its actor is free",
            conn.peer_node_id(),
            SEND_OR_DROP_TIMEOUT
        );
    }
}

/// How often, at most, the listener logs a warning summarising the inbound connections it refused.
const REFUSAL_WARN_INTERVAL: Duration = Duration::from_secs(60);

/// Story 20.18 (D-834, E13): the most inbound connections (established and in flight, per listener) one address RANGE holds (an IPv4
/// /24 or an IPv6 /48, see [inbound_range_key]), as a multiple of the per-address cap `max_inbound_connections_per_ip`: 2 x 32 = 64 by
/// default. Derivation `[ESTIMATE]`: one full shared address (a carrier-grade NAT, a university or a VPN exit, up to 32 peers) plus a
/// second one beside it, or 64 honest hosts of one connection each. Cost to an honest operator: the 65th peer from one /24 or /48 is
/// refused (`listener_per_ip_exempt_cidrs` lifts it for a range the operator controls). Gain: filling the default 500 places needs 8
/// ranges, where 16 addresses of one /24 did.
pub const INBOUND_RANGE_CAP_ADDRESSES: usize = 2;

/// DW-1768, DW-1769: one address NETWORK (an IPv4 /16 or an IPv6 /32, see [inbound_network_key]) holds at most one in this many of the
/// inbound places, and of the handshake slots: a quarter, 125 of 500 and 25 of 100 by default. Before it, 30 addresses of one /16 took
/// every handshake slot with silent sockets, and 16 took every inbound place, and no newcomer got in. Now either takes four networks or
/// more. `[ESTIMATE]`: with a quarter, three networks at their limit still leave a quarter to everyone else. Cost to an honest operator:
/// the 126th peer from one /16 is refused (`listener_per_ip_exempt_cidrs` lifts it for a range the operator controls).
pub const INBOUND_NETWORK_SHARE: usize = 4;

/// Story 20.18: how many handshakes one source (see [per_source_key]) may start at once from a full bucket. The default of
/// `max_inbound_connections_per_ip` (32): every peer a shared address is allowed to hold can reconnect at once after a restart (still
/// at most 4 in flight at a time, `max_inbound_handshakes_per_ip`).
pub const HANDSHAKE_RATE_BURST: u32 = 32;

/// Story 20.18: one handshake is returned to a source's bucket per this interval: 30 a minute sustained, and an empty bucket is full
/// again after [HANDSHAKE_RATE_BURST] x 2 s = 64 s. `[ESTIMATE]` An honest peer holds its connection for hours; before this the only
/// bound on a source that connects and drops in a loop was 4 in flight.
pub const HANDSHAKE_RATE_REFILL_INTERVAL: Duration = Duration::from_secs(2);

/// Story 20.18: the most sources whose bucket a listener remembers. Eight times the default 500 inbound places, about 330 KB. To keep it
/// full of spent buckets takes 4,096 sources and over 2,000 admitted sockets a second.
pub const HANDSHAKE_RATE_TABLE_CAPACITY: usize = 4096;

/// Story 20.18: a token bucket per source. An entry is the instant at which that source's bucket is full again: a bucket whose instant
/// has passed holds nothing that a missing entry does not, and only such an entry is ever evicted. So nobody can flush a bucket with
/// handshakes spent by connecting from many other addresses. When the table is full of spent buckets a NEW source is admitted
/// untracked (the other inbound limits still apply): refusing it instead would let whoever filled the table lock every newcomer out.
#[derive(Debug, Default)]
struct HandshakeRates {
    full_at: HashMap<IpAddr, time::Instant>,
}

impl HandshakeRates {
    /// Spends one handshake of `source`'s bucket. False if it is empty.
    fn try_take(&mut self, source: IpAddr, now: time::Instant) -> bool {
        let known = self.full_at.get(&source).copied();
        let full_at = known.map_or(now, |at| at.max(now));
        let most_owed = HANDSHAKE_RATE_REFILL_INTERVAL.saturating_mul(HANDSHAKE_RATE_BURST.saturating_sub(1));
        if full_at.saturating_duration_since(now) > most_owed {
            return false;
        }
        if known.is_none() && self.full_at.len() >= HANDSHAKE_RATE_TABLE_CAPACITY {
            let oldest_idle = self
                .full_at
                .iter()
                .filter(|(_, at)| **at <= now)
                .min_by_key(|(_, at)| **at)
                .map(|(ip, _)| *ip);
            match oldest_idle {
                Some(ip) => {
                    self.full_at.remove(&ip);
                },
                None => {
                    debug!(
                        target: LOG_TARGET,
                        "Handshake rate table is full of spent buckets: a new source is admitted untracked"
                    );
                    return true;
                },
            }
        }
        self.full_at.insert(source, full_at + HANDSHAKE_RATE_REFILL_INTERVAL);
        true
    }

    /// Returns a handshake taken for a socket that was then refused without one.
    fn give_back(&mut self, source: IpAddr) {
        if let Some(full_at) = self.full_at.get_mut(&source) &&
            let Some(earlier) = full_at.checked_sub(HANDSHAKE_RATE_REFILL_INTERVAL)
        {
            *full_at = earlier;
        }
    }
}

/// Story 20.18: the range a per-source bucket (see [per_source_key]) belongs to: the IPv4 /24 or the IPv6 /48. A finer key than the
/// outbound pool's /16 and /32 ([pool_address_group]), which is unchanged. None for the Tor group, which has caps of its own.
fn inbound_range_key(source: IpAddr) -> Option<IpAddr> {
    const IPV6_SLASH_48_MASK: u128 = 0xffff_ffff_ffff_0000_0000_0000_0000_0000;
    if source == TOR_GROUP_SOURCE {
        return None;
    }
    Some(match source {
        IpAddr::V4(v4) => {
            let [a, b, c, _] = v4.octets();
            IpAddr::V4(std::net::Ipv4Addr::new(a, b, c, 0))
        },
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & IPV6_SLASH_48_MASK)),
    })
}

/// The network a source belongs to: the IPv4 /16 or the IPv6 /32, as in the outbound pool ([pool_address_group]). None for the Tor group.
pub(crate) fn inbound_network_key(source: IpAddr) -> Option<IpAddr> {
    const IPV6_SLASH_32_MASK: u128 = 0xffff_ffff_0000_0000_0000_0000_0000_0000;
    if source == TOR_GROUP_SOURCE {
        return None;
    }
    Some(match source {
        IpAddr::V4(v4) => {
            let [a, b, _, _] = v4.octets();
            IpAddr::V4(std::net::Ipv4Addr::new(a, b, 0, 0))
        },
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & IPV6_SLASH_32_MASK)),
    })
}

/// The most of `total` one network may hold: its share, but never less than one address alone may hold.
pub(crate) fn network_share(total: usize, per_address: usize) -> usize {
    total.checked_div(INBOUND_NETWORK_SHARE).unwrap_or(total).max(per_address)
}

/// Inbound connection counts, in total, per source bucket (see [per_source_key]) and per range (see [inbound_range_key]). "In flight"
/// covers every running inbound future: handshakes and liveness sessions.
#[derive(Debug, Default)]
struct InboundCounts {
    in_flight: usize,
    established: usize,
    in_flight_per_source: HashMap<IpAddr, usize>,
    established_per_source: HashMap<IpAddr, usize>,
    /// Established and in flight together
    per_range: HashMap<IpAddr, usize>,
    /// Per network (see [inbound_network_key]), established and in flight together
    per_network: HashMap<IpAddr, usize>,
    in_flight_per_network: HashMap<IpAddr, usize>,
    rates: HandshakeRates,
}

fn increment_source(map: &mut HashMap<IpAddr, usize>, source: IpAddr) {
    let count = map.get(&source).copied().unwrap_or(0);
    map.insert(source, count.saturating_add(1));
}

fn decrement_source(map: &mut HashMap<IpAddr, usize>, source: IpAddr) {
    let remaining = map.get(&source).copied().unwrap_or(0).saturating_sub(1);
    if remaining == 0 {
        map.remove(&source);
    } else {
        map.insert(source, remaining);
    }
}

impl InboundCounts {
    /// Admits one more inbound socket from `source` (None for exempt sources) if every inbound limit allows it, and
    /// counts it as in flight. Otherwise returns the metric reason it is refused.
    fn try_admit(&mut self, source: Option<IpAddr>, config: &ConnectionManagerConfig) -> Result<(), &'static str> {
        self.try_admit_at(source, config, time::Instant::now())
    }

    fn try_admit_at(
        &mut self,
        source: Option<IpAddr>,
        config: &ConnectionManagerConfig,
        now: time::Instant,
    ) -> Result<(), &'static str> {
        if self.established.saturating_add(self.in_flight) >= config.max_inbound_connections {
            return Err("inbound_cap");
        }

        if let Some(source) = source {
            // Story 20.28: the Tor group (loopback, only on a node set behind a Tor forwarder) has its own, smaller caps
            let (max_connections, max_handshakes) = if source == TOR_GROUP_SOURCE {
                (TOR_GROUP_MAX_INBOUND_CONNECTIONS, TOR_GROUP_MAX_INBOUND_HANDSHAKES)
            } else {
                (config.max_inbound_connections_per_ip, config.max_inbound_handshakes_per_ip)
            };
            let established_for_source = self.established_per_source.get(&source).copied().unwrap_or(0);
            let in_flight_for_source = self.in_flight_per_source.get(&source).copied().unwrap_or(0);
            if established_for_source.saturating_add(in_flight_for_source) >= max_connections {
                return Err("inbound_cap_per_ip");
            }
            if in_flight_for_source >= max_handshakes {
                return Err("per_ip");
            }
            // Story 20.18: the range cap and the handshake rate (neither applies to the Tor group). The rate is last, so a socket that
            // another limit refuses spends nothing of the source's bucket.
            if let Some(range) = inbound_range_key(source) {
                let max_per_range = config.max_inbound_connections_per_ip.saturating_mul(INBOUND_RANGE_CAP_ADDRESSES);
                if self.per_range.get(&range).copied().unwrap_or(0) >= max_per_range {
                    return Err("inbound_cap_per_range");
                }
                if let Some(network) = inbound_network_key(source) {
                    let held = self.per_network.get(&network).copied().unwrap_or(0);
                    if held >= network_share(config.max_inbound_connections, max_connections) {
                        return Err("inbound_cap_per_network");
                    }
                    let in_flight = self.in_flight_per_network.get(&network).copied().unwrap_or(0);
                    if in_flight >= network_share(config.max_simultaneous_inbound_connects, max_handshakes) {
                        return Err("handshakes_per_network");
                    }
                }
                if !self.rates.try_take(source, now) {
                    return Err("handshake_rate_per_source");
                }
                increment_source(&mut self.per_range, range);
            }
            if let Some(network) = inbound_network_key(source) {
                increment_source(&mut self.per_network, network);
                increment_source(&mut self.in_flight_per_network, network);
            }
            increment_source(&mut self.in_flight_per_source, source);
        }

        self.in_flight = self.in_flight.saturating_add(1);
        Ok(())
    }

    /// The connection from `source` is no longer in flight: it is established, or it ended.
    fn end_flight(&mut self, source: IpAddr) {
        decrement_source(&mut self.in_flight_per_source, source);
        if let Some(network) = inbound_network_key(source) {
            decrement_source(&mut self.in_flight_per_network, network);
        }
    }

    /// Releases the range's and the network's count of one connection from `source`, in flight or established.
    fn release_range(&mut self, source: IpAddr) {
        if let Some(range) = inbound_range_key(source) {
            decrement_source(&mut self.per_range, range);
        }
        if let Some(network) = inbound_network_key(source) {
            decrement_source(&mut self.per_network, network);
        }
    }
}

/// Counts inbound connections refused before the handshake so that they can be summarised in a rate-limited warning.
#[derive(Debug, Default)]
struct RefusalLog {
    last_warn: Option<time::Instant>,
    counts: BTreeMap<&'static str, usize>,
}

impl RefusalLog {
    /// Counts a refusal. Returns a summary of the refusals counted since the last summary, at most once per
    /// [REFUSAL_WARN_INTERVAL].
    fn record(&mut self, reason: &'static str, now: time::Instant) -> Option<String> {
        let count = self.counts.get(reason).copied().unwrap_or(0);
        self.counts.insert(reason, count.saturating_add(1));
        if let Some(last_warn) = self.last_warn &&
            now.saturating_duration_since(last_warn) < REFUSAL_WARN_INTERVAL
        {
            return None;
        }
        self.last_warn = Some(now);
        let mut parts = Vec::new();
        for (reason, count) in &self.counts {
            parts.push(format!("{reason}: {count}"));
        }
        self.counts.clear();
        Some(parts.join(", "))
    }
}

/// The number of liveness sessions the listeners allow: `liveness_max_sessions`, but never more than half of
/// `max_simultaneous_inbound_connects`, because each session holds a handshake slot for its whole lifetime.
pub(crate) fn effective_liveness_sessions(config: &ConnectionManagerConfig) -> usize {
    let slot_bound = config.max_simultaneous_inbound_connects.saturating_div(2);
    config.liveness_max_sessions.min(slot_bound).min(Semaphore::MAX_PERMITS)
}

/// Returns the source IP address of `peer_addr` in canonical form (IPv4-mapped IPv6 becomes IPv4), or None for a
/// non-IP address. No DNS lookup is done.
fn source_ip(peer_addr: &Multiaddr) -> Option<IpAddr> {
    match peer_addr.iter().next() {
        Some(Protocol::Ip4(ip)) => Some(IpAddr::V4(ip)),
        Some(Protocol::Ip6(ip)) => Some(IpAddr::V6(ip).to_canonical()),
        _ => None,
    }
}

/// True if `ip` (a canonical source address, see [source_ip]) is in any of `cidrs`. An IPv4 source is also matched in
/// its IPv4-mapped IPv6 form, so IPv6 CIDRs that cover `::ffff:0:0/96` (e.g. `::/0`) still match IPv4 peers on a
/// dual-stack listener.
fn source_in_cidrs(ip: IpAddr, cidrs: &[cidr::AnyIpCidr]) -> bool {
    let mapped = match ip {
        IpAddr::V4(ipv4) => Some(IpAddr::V6(ipv4.to_ipv6_mapped())),
        IpAddr::V6(_) => None,
    };
    for cidr in cidrs {
        if cidr.contains(&ip) {
            return true;
        }
        if let Some(mapped) = mapped &&
            cidr.contains(&mapped)
        {
            return true;
        }
    }
    false
}

/// Returns the bucket that the per-source inbound limits count `peer_addr` against: the IPv4 address, or the IPv6
/// /64 prefix. Returns None for exempt sources: loopback (Tor inbound forwarded over loopback), addresses in
/// `exempt_cidrs` (e.g. a remote Tor forwarder or proxy) and non-IP addresses (e.g. memory transport).
pub(crate) fn per_source_key(peer_addr: &Multiaddr, exempt_cidrs: &[cidr::AnyIpCidr]) -> Option<IpAddr> {
    const IPV6_SLASH_64_MASK: u128 = 0xffff_ffff_ffff_ffff_0000_0000_0000_0000;
    let ip = source_ip(peer_addr)?;
    if ip.is_loopback() {
        return None;
    }
    if source_in_cidrs(ip, exempt_cidrs) {
        return None;
    }
    match ip {
        IpAddr::V4(_) => Some(ip),
        IpAddr::V6(ip) => Some(IpAddr::V6(Ipv6Addr::from(u128::from(ip) & IPV6_SLASH_64_MASK))),
    }
}

/// Story 20.28 (D-834): the one bucket every inbound connection from loopback is counted in on a node set behind a Tor forwarder
/// (`listener_tor_forwarder_loopback`): a local Tor daemon connects from 127.0.0.1, so all its onion peers share one source. It is the
/// loopback address itself, which no other source can have (loopback is otherwise exempt, never a key).
pub(crate) const TOR_GROUP_SOURCE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

/// The one bucket the RPC server counts a peer in when it could not read the peer's connection, so that every peer is held to the limits by
/// address. The unspecified address: no remote end can have it, and it is a network of its own.
pub(crate) const UNKNOWN_SOURCE: IpAddr = IpAddr::V4(std::net::Ipv4Addr::UNSPECIFIED);

/// Story 20.28: the most inbound connections (established and in flight) the Tor group holds. `[ESTIMATE]` A quarter of an ordinary
/// address's 32 (`max_inbound_connections_per_ip`): the group stands for many real peers behind one daemon, but a free onion identity must
/// not be a way to fill the node's 500, and a node behind Tor wants few inbound peers.
pub const TOR_GROUP_MAX_INBOUND_CONNECTIONS: usize = 8;

/// Story 20.28: the most inbound handshakes the Tor group has in flight at once. `[ESTIMATE]` Half of an ordinary address's 4: a Tor
/// circuit is slow, so one is allowed more than one, but not a burst.
pub const TOR_GROUP_MAX_INBOUND_HANDSHAKES: usize = 2;

/// Story 20.28: the most RPC sessions the Tor group's inbound strangers hold at once. `[ESTIMATE]` The default of
/// `rpc_max_sessions_per_address` (8): the whole group is one address.
pub const TOR_GROUP_MAX_SESSIONS: usize = 8;

/// Story 20.28: [`per_source_key`], except that with `tor_loopback` set a loopback source is the Tor group's bucket ([`TOR_GROUP_SOURCE`])
/// instead of exempt. With it unset this is `per_source_key` exactly.
pub(crate) fn per_source_key_tor(peer_addr: &Multiaddr, exempt_cidrs: &[cidr::AnyIpCidr], tor_loopback: bool) -> Option<IpAddr> {
    if tor_loopback && source_ip(peer_addr).is_some_and(|ip| ip.is_loopback()) {
        return Some(TOR_GROUP_SOURCE);
    }
    per_source_key(peer_addr, exempt_cidrs)
}

/// Story 20.28: [`pool_address_group`] for an INBOUND connection: with `tor_loopback` set, a loopback source is in the one existing onion
/// group ([`PoolAddressGroup::Onion`], never a second), instead of in none. With it unset this is `pool_address_group` exactly.
pub fn inbound_pool_group(address: &Multiaddr, exempt_cidrs: &[cidr::AnyIpCidr], tor_loopback: bool) -> Option<PoolAddressGroup> {
    if tor_loopback && source_ip(address).is_some_and(|ip| ip.is_loopback()) {
        return Some(PoolAddressGroup::Onion);
    }
    pool_address_group(address, exempt_cidrs)
}

/// Story 18.9 (D-828, AGC-09): a group the steady outbound pool counts peers against, so that one party cannot take
/// the pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PoolAddressGroup {
    /// An IPv4 /16 or IPv6 /32, given as the first address of the range
    Ip(IpAddr),
    /// Every onion service: an onion address says nothing about who runs it or where, and costs nothing (Story 20.3)
    Onion,
    /// Every DNS name that a proxy resolved for this node: the node never learns the address behind it (Story 20.3)
    ProxiedName,
}

/// The group of an IP address: the IPv4 /16 or the IPv6 /32 (an IPv4-mapped IPv6 address is read as its IPv4 /16).
/// None for loopback and for `exempt_cidrs` (the same exemption as [per_source_key], Story 18.7).
fn ip_pool_group(ip: IpAddr, exempt_cidrs: &[cidr::AnyIpCidr]) -> Option<PoolAddressGroup> {
    const IPV6_SLASH_32_MASK: u128 = 0xffff_ffff_0000_0000_0000_0000_0000_0000;
    let ip = ip.to_canonical();
    if ip.is_loopback() || source_in_cidrs(ip, exempt_cidrs) {
        return None;
    }
    let first = match ip {
        IpAddr::V4(v4) => {
            let [a, b, _, _] = v4.octets();
            IpAddr::V4(std::net::Ipv4Addr::new(a, b, 0, 0))
        },
        IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from(u128::from(v6) & IPV6_SLASH_32_MASK)),
    };
    Some(PoolAddressGroup::Ip(first))
}

/// The group an address belongs to before it is dialled. None for loopback, `exempt_cidrs`, a memory address and a DNS
/// name: where a name leads is only known once it has been dialled (see [DialledEndpoint]). No DNS lookup is done.
pub fn pool_address_group(address: &Multiaddr, exempt_cidrs: &[cidr::AnyIpCidr]) -> Option<PoolAddressGroup> {
    match address.iter().next() {
        Some(Protocol::Onion(_, _) | Protocol::Onion3(_)) => Some(PoolAddressGroup::Onion),
        _ => ip_pool_group(source_ip(address)?, exempt_cidrs),
    }
}

impl std::fmt::Display for PoolAddressGroup {
    /// Story 20.25: the range as an operator reads it (`198.51.0.0/16`, `2001:db8::/32`, `onion`, `proxied-name`).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ip(IpAddr::V4(first)) => write!(f, "{first}/16"),
            Self::Ip(IpAddr::V6(first)) => write!(f, "{first}/32"),
            Self::Onion => write!(f, "onion"),
            Self::ProxiedName => write!(f, "proxied-name"),
        }
    }
}

/// Story 20.25: the pool range of a live connection, for the operator's view and its alerts: the endpoint this node's dialer reached when it dialled, otherwise the
/// address the peer connected from (the same function as the pool's, [`pool_address_group`]; never a second one). `exempt` is the `pool_group_exempt_cidrs` list as
/// configured (strings; an entry that does not parse is ignored, as the pool ignores it). None for loopback, an exempt address, a DNS name and a memory address.
pub fn connection_pool_group(conn: &super::PeerConnection, exempt: &[String]) -> Option<PoolAddressGroup> {
    let exempt: Vec<cidr::AnyIpCidr> = exempt.iter().filter_map(|c| c.parse().ok()).collect();
    match conn.dialled_endpoint() {
        Some(endpoint) => endpoint.pool_group(&exempt),
        None => pool_address_group(conn.address(), &exempt),
    }
}

/// Story 20.3: what this node's dialer reached on a connection it made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialledEndpoint {
    /// The IP address that was connected to: the dialled address itself, or what the transport resolved its DNS name to
    /// at dial time
    Ip(IpAddr),
    /// An onion service
    Onion,
    /// A DNS name that a proxy resolved
    ProxiedName,
}

impl DialledEndpoint {
    /// `dialled` is the address that was dialled and `resolved` is the socket address the transport connected to, if it
    /// resolved the address itself. None for a memory (or otherwise non-IP, non-DNS) address.
    pub(crate) fn new(dialled: &Multiaddr, resolved: Option<SocketAddr>) -> Option<Self> {
        if let Some(resolved) = resolved {
            return Some(Self::Ip(resolved.ip().to_canonical()));
        }
        match dialled.iter().next() {
            Some(Protocol::Onion(_, _) | Protocol::Onion3(_)) => Some(Self::Onion),
            Some(Protocol::Dns(_) | Protocol::Dns4(_) | Protocol::Dns6(_) | Protocol::Dnsaddr(_)) => {
                Some(Self::ProxiedName)
            },
            _ => source_ip(dialled).map(Self::Ip),
        }
    }

    /// The group the pool counts a connection to this endpoint against. None for loopback and `exempt_cidrs`.
    pub fn pool_group(&self, exempt_cidrs: &[cidr::AnyIpCidr]) -> Option<PoolAddressGroup> {
        match self {
            Self::Ip(ip) => ip_pool_group(*ip, exempt_cidrs),
            Self::Onion => Some(PoolAddressGroup::Onion),
            Self::ProxiedName => Some(PoolAddressGroup::ProxiedName),
        }
    }
}

/// State a listener shares with the other listeners of its node: the self-check liveness tokens, the liveness session
/// permits, the single self-check session permit and the refusal log are node-wide. The inbound connection counts
/// belong to one listener (see [ListenerSharedState::with_own_counts]), so each listener has its own inbound limits.
#[derive(Debug, Clone)]
pub(crate) struct ListenerSharedState {
    pub liveness_tokens: LivenessTokens,
    liveness_sessions: Arc<Semaphore>,
    /// One permit: the self-check only ever needs one session, so a captured token cannot buy more than one
    /// permit-free session.
    self_check_sessions: Arc<Semaphore>,
    counts: Arc<Mutex<InboundCounts>>,
    refusals: Arc<Mutex<RefusalLog>>,
}

impl ListenerSharedState {
    pub fn new(config: &ConnectionManagerConfig) -> Self {
        Self {
            liveness_tokens: LivenessTokens::default(),
            liveness_sessions: Arc::new(Semaphore::new(effective_liveness_sessions(config))),
            self_check_sessions: Arc::new(Semaphore::new(1)),
            counts: Arc::new(Mutex::new(InboundCounts::default())),
            refusals: Arc::new(Mutex::new(RefusalLog::default())),
        }
    }

    /// The same node-wide liveness state and refusal log, with fresh inbound connection counts for another listener.
    pub fn with_own_counts(&self) -> Self {
        Self {
            liveness_tokens: self.liveness_tokens.clone(),
            liveness_sessions: self.liveness_sessions.clone(),
            self_check_sessions: self.self_check_sessions.clone(),
            counts: Arc::new(Mutex::new(InboundCounts::default())),
            refusals: self.refusals.clone(),
        }
    }
}

#[cfg(test)]
impl ListenerSharedState {
    /// The number of inbound futures (handshakes and liveness sessions) currently running.
    pub(crate) fn handshakes_in_flight(&self) -> usize {
        self.counts.lock().expect("inbound counts lock poisoned").in_flight
    }

    /// The number of established inbound connections counted against `max_inbound_connections`.
    pub(crate) fn established_inbound(&self) -> usize {
        self.counts.lock().expect("inbound counts lock poisoned").established
    }
}

/// Held by an inbound future for its whole lifetime. Until the connection is established, it counts the connection
/// as in flight; dropping it releases the in-flight slot (and the per-source slot, if the source counts towards one)
/// on every exit path.
struct InboundHandshakeGuard {
    counts: Arc<Mutex<InboundCounts>>,
    source: Option<IpAddr>,
    /// Set once the count has moved to an [EstablishedInboundGuard], after which dropping this guard does nothing.
    established: bool,
}

impl InboundHandshakeGuard {
    fn new(counts: Arc<Mutex<InboundCounts>>, source: Option<IpAddr>) -> Self {
        Self {
            counts,
            source,
            established: false,
        }
    }

    /// Moves the connection from in flight to established, under one lock so it is never counted twice. The
    /// connection stays counted as established for as long as the returned guard lives. Call at most once.
    fn establish(&mut self) -> EstablishedInboundGuard {
        let mut counts = self.counts.lock().expect("inbound counts lock poisoned");
        counts.in_flight = counts.in_flight.saturating_sub(1);
        counts.established = counts.established.saturating_add(1);
        if let Some(source) = self.source {
            counts.end_flight(source);
            increment_source(&mut counts.established_per_source, source);
        }
        drop(counts);
        self.established = true;
        EstablishedInboundGuard {
            counts: self.counts.clone(),
            source: self.source,
        }
    }
}

impl Drop for InboundHandshakeGuard {
    fn drop(&mut self) {
        if self.established {
            return;
        }
        let mut counts = self.counts.lock().expect("inbound counts lock poisoned");
        counts.in_flight = counts.in_flight.saturating_sub(1);
        if let Some(source) = self.source {
            counts.end_flight(source);
            counts.release_range(source);
        }
    }
}

/// Counts one established inbound connection, in total and for its source. It is stored in the connection's actor,
/// so the count follows the actor's lifetime and is released however the connection ends.
#[derive(Debug)]
pub(crate) struct EstablishedInboundGuard {
    counts: Arc<Mutex<InboundCounts>>,
    source: Option<IpAddr>,
}

impl EstablishedInboundGuard {
    /// Story 20.18: the source the reaper counts this connection's share against: the listener's own per-source key. None for an
    /// exempt source and for the Tor group (many onion peers behind one loopback daemon, reaped as before).
    pub(crate) fn reaper_source(&self) -> Option<IpAddr> {
        self.source.filter(|source| *source != TOR_GROUP_SOURCE)
    }
}

impl Drop for EstablishedInboundGuard {
    fn drop(&mut self) {
        let mut counts = self.counts.lock().expect("inbound counts lock poisoned");
        counts.established = counts.established.saturating_sub(1);
        if let Some(source) = self.source {
            decrement_source(&mut counts.established_per_source, source);
            counts.release_range(source);
        }
    }
}

/// Listens on the given transport for peer connections and notifies when a new inbound peer connection is established.
pub struct PeerListener<TTransport> {
    config: ConnectionManagerConfig,
    bind_address: Multiaddr,
    bounded_executor: BoundedExecutor,
    conn_man_notifier: mpsc::Sender<ConnectionManagerEvent>,
    shutdown_signal: ShutdownSignal,
    transport: TTransport,
    noise_config: NoiseConfig,
    peer_manager: Arc<PeerManager>,
    node_identity: Arc<NodeIdentity>,
    our_supported_protocols: Arc<Vec<ProtocolId>>,
    shared_state: ListenerSharedState,
    on_listening: OneshotTrigger<Result<Multiaddr, ConnectionManagerError>>,
}

impl<TTransport> PeerListener<TTransport>
where
    TTransport: Transport + Clone + Send + Sync + 'static,
    TTransport::Output: AsyncRead + AsyncWrite + Send + Sync + Unpin + 'static,
{
    pub fn new(
        mut config: ConnectionManagerConfig,
        bind_address: Multiaddr,
        transport: TTransport,
        noise_config: NoiseConfig,
        conn_man_notifier: mpsc::Sender<ConnectionManagerEvent>,
        peer_manager: Arc<PeerManager>,
        node_identity: Arc<NodeIdentity>,
        shutdown_signal: ShutdownSignal,
    ) -> Self {
        // Source addresses are compared in canonical form, so IPv4-mapped CIDRs must be in IPv4 form to match
        normalise_ipv4_mapped_cidrs(&mut config.liveness_cidr_allowlist);
        normalise_ipv4_mapped_cidrs(&mut config.listener_per_ip_exempt_cidrs);
        Self {
            transport,
            bind_address,
            noise_config,
            conn_man_notifier,
            peer_manager,
            node_identity,
            shutdown_signal,
            our_supported_protocols: Arc::new(Vec::new()),
            bounded_executor: BoundedExecutor::new(config.max_simultaneous_inbound_connects),
            shared_state: ListenerSharedState::new(&config),
            config,
            on_listening: oneshot_trigger::channel(),
        }
    }

    /// Returns a future that resolves once the listener has either succeeded (`Ok(bind_addr)`) or failed (`Err(...)`)
    /// in binding the listener socket
    // This returns an impl Future and is not async because we want to exclude &self from the future so that it has a
    // 'static lifetime as well as to flatten the oneshot result for ergonomics
    pub fn on_listening(&self) -> impl Future<Output = Result<Multiaddr, ConnectionManagerError>> + 'static {
        let signal = self.on_listening.to_signal();
        signal.map(|r| r.ok_or(ConnectionManagerError::ListenerOneshotCancelled)?)
    }

    /// Set the supported protocols of this node to send to peers during the peer identity exchange
    pub fn set_supported_protocols(&mut self, our_supported_protocols: Vec<ProtocolId>) -> &mut Self {
        self.our_supported_protocols = Arc::new(our_supported_protocols);
        self
    }

    /// Share the self-check liveness tokens, liveness session permits and inbound connection counts with other
    /// listeners of this node.
    pub(crate) fn set_shared_state(&mut self, shared_state: ListenerSharedState) -> &mut Self {
        self.shared_state = shared_state;
        self
    }

    /// The tokens this listener accepts for the node's own liveness self-check.
    #[cfg(test)]
    pub(crate) fn liveness_tokens(&self) -> LivenessTokens {
        self.shared_state.liveness_tokens.clone()
    }

    /// The shared state, so tests can observe the inbound counts and share it with another listener.
    #[cfg(test)]
    pub(crate) fn shared_state(&self) -> ListenerSharedState {
        self.shared_state.clone()
    }

    pub async fn listen(self) -> Result<Multiaddr, ConnectionManagerError> {
        let on_listening = self.on_listening();
        tokio::spawn(self.run());
        on_listening.await
    }

    pub async fn run(mut self) {
        let mut shutdown_signal = self.shutdown_signal.clone();

        match self.bind().await {
            Ok((mut inbound, address)) => {
                info!(target: LOG_TARGET, "Listening for peer connections on '{address}'");

                self.on_listening.broadcast(Ok(address));

                loop {
                    tokio::select! {
                        biased;

                        _ = &mut shutdown_signal => {
                            info!(target: LOG_TARGET, "PeerListener is shutting down because the shutdown signal was triggered");
                            break;
                        },
                        Some(inbound_result) = inbound.next() => {
                            if let Some((socket, peer_addr)) = log_if_error!(target: LOG_TARGET, inbound_result, "Inbound connection failed because '{error}'",) {
                                self.spawn_listen_task(socket, peer_addr);
                            }
                        },
                    }
                }
            },
            Err(err) => {
                warn!(target: LOG_TARGET, "PeerListener was unable to start because '{err}'");
                self.on_listening.broadcast(Err(err));
            },
        }
    }

    async fn read_wire_format(
        socket: &mut TTransport::Output,
        time_to_first_byte: Duration,
    ) -> Result<WireMode, Error> {
        let mut buf = [0u8; 1];
        match time::timeout(time_to_first_byte, socket.read_exact(&mut buf)).await {
            Ok(result) => match result {
                Ok(_) => match buf[0].try_into().ok() {
                    Some(wf) => Ok(wf),
                    None => {
                        warn!(target: LOG_TARGET, "Invalid wire format byte '{}'", buf[0]);
                        Err(ErrorKind::InvalidData.into())
                    },
                },
                Err(err) => {
                    debug!(
                        target: LOG_TARGET,
                        "Failed to read wire format byte due to error: {err}"
                    );
                    Err(err)
                },
            },
            Err(elapsed) => {
                debug!(
                    target: LOG_TARGET,
                    "Failed to read wire format byte within timeout of {time_to_first_byte:#?}. {elapsed}"
                );
                Err(elapsed.into())
            },
        }
    }

    fn is_address_in_liveness_cidr_range(addr: &Multiaddr, allowlist: &[cidr::AnyIpCidr]) -> bool {
        match source_ip(addr) {
            Some(ip) => source_in_cidrs(ip, allowlist),
            None => {
                warn!(
                    target: LOG_TARGET,
                    "Peer address '{addr}' is invalid for liveness checks. It must be an TCP/IP address."
                );
                false
            },
        }
    }

    /// Counts and logs an inbound socket refused before the handshake: a `debug!` for each, a metric, and a `warn!`
    /// summarising the refusals at most once per [REFUSAL_WARN_INTERVAL].
    fn record_refusal(&self, peer_addr: &Multiaddr, reason: &'static str) {
        debug!(
            target: LOG_TARGET,
            "Refusing inbound connection from '{peer_addr}' before the handshake ({reason})"
        );
        #[cfg(feature = "metrics")]
        metrics::inbound_handshake_rejected(reason).inc();
        let summary = self
            .shared_state
            .refusals
            .lock()
            .expect("refusal log lock poisoned")
            .record(reason, time::Instant::now());
        if let Some(summary) = summary {
            warn!(
                target: LOG_TARGET,
                "Refusing inbound connections because inbound limits are reached ({summary}). If these are \
                 legitimate peers, raise `max_inbound_connections`, `max_inbound_connections_per_ip` \
                 or `listener_max_handshakes_per_ip` (the per-range cap is a multiple of `max_inbound_connections_per_ip`; \
                 the handshake rate per source is fixed), or add a proxy that inbound connections arrive from to \
                 `listener_per_ip_exempt_cidrs`."
            );
        }
    }

    /// Admits a freshly accepted socket against the inbound connection caps and the per-source handshake cap,
    /// before anything is read from it. On success the returned guard holds the in-flight slots until it is dropped.
    /// Returns None, after logging and counting the refusal, if the socket must be closed.
    fn try_admit_inbound(&self, peer_addr: &Multiaddr) -> Option<InboundHandshakeGuard> {
        let source = per_source_key_tor(peer_addr, &self.config.listener_per_ip_exempt_cidrs, self.config.listener_tor_forwarder_loopback);
        let result = self
            .shared_state
            .counts
            .lock()
            .expect("inbound counts lock poisoned")
            .try_admit(source, &self.config);
        match result {
            Ok(()) => Some(InboundHandshakeGuard::new(self.shared_state.counts.clone(), source)),
            Err(reason) => {
                self.record_refusal(peer_addr, reason);
                None
            },
        }
    }

    /// Handles a connection that sent the liveness wire byte.
    ///
    /// A first line that is one of this node's self-check tokens starts a self-check echo session; this needs no
    /// allowlist or session permit because only this node could know the token. Any other first line is only served
    /// if the source is allow-listed and a session permit is free, in which case it is echoed back and the session
    /// carries on as a plain echo server.
    async fn handle_liveness_connection(
        socket: TTransport::Output,
        peer_addr: &Multiaddr,
        config: &ConnectionManagerConfig,
        liveness_tokens: &LivenessTokens,
        liveness_sessions: Arc<Semaphore>,
        self_check_sessions: Arc<Semaphore>,
        shutdown_signal: ShutdownSignal,
    ) {
        let mut session = SelfLivenessSession::new(socket);
        let first_line = match session.read_line(LIVENESS_FIRST_LINE_TIMEOUT).await {
            Some(line) => line,
            None => {
                debug!(
                    target: LOG_TARGET,
                    "Liveness connection from '{peer_addr}' did not send a valid first line"
                );
                return;
            },
        };

        if take_liveness_token(liveness_tokens, &first_line) {
            // This node's own self-check: it ignores the allowlist and the liveness session limit, but only one
            // self-check session may be open node-wide, and it has the same idle timeout and lifetime as any other
            // liveness session. The token is consumed either way.
            let self_check_permit = match self_check_sessions.try_acquire_owned() {
                Ok(permit) => permit,
                Err(_) => {
                    debug!(
                        target: LOG_TARGET,
                        "Refusing self-check liveness session from '{peer_addr}': one is already open"
                    );
                    return;
                },
            };
            debug!(target: LOG_TARGET, "Self-check liveness session from '{peer_addr}'");
            Self::run_liveness_session(session, first_line, peer_addr, shutdown_signal).await;
            drop(self_check_permit);
            return;
        }

        if !Self::is_address_in_liveness_cidr_range(peer_addr, &config.liveness_cidr_allowlist) {
            debug!(
                target: LOG_TARGET,
                "Liveness session not permitted for peer address '{peer_addr}'"
            );
            return;
        }

        let permit = match liveness_sessions.try_acquire_owned() {
            Ok(permit) => permit,
            Err(_) => {
                debug!(
                    target: LOG_TARGET,
                    "No liveness sessions available for peer address '{peer_addr}'"
                );
                return;
            },
        };

        debug!(target: LOG_TARGET, "Started liveness session for '{peer_addr}'");
        Self::run_liveness_session(session, first_line, peer_addr, shutdown_signal).await;
        drop(permit);
    }

    /// Echoes `first_line`, then keeps echoing until the session ends or the node shuts down.
    async fn run_liveness_session(
        mut session: SelfLivenessSession<TTransport::Output>,
        first_line: String,
        peer_addr: &Multiaddr,
        shutdown_signal: ShutdownSignal,
    ) {
        if let Err(err) = session.send_line(first_line).await {
            debug!(target: LOG_TARGET, "Liveness session for '{peer_addr}' failed: {err}");
            return;
        }
        tokio::select! {
            result = session.run() => {
                if let Err(err) = result {
                    debug!(target: LOG_TARGET, "Liveness session for '{peer_addr}' failed: {err}");
                }
            },
            _ = shutdown_signal => {},
        }
        debug!(target: LOG_TARGET, "Liveness session for '{peer_addr}' ended");
    }

    fn spawn_listen_task(&self, mut socket: TTransport::Output, peer_addr: Multiaddr) {
        // Checked before anything is read, so a refused socket costs no handshake work. Dropping the socket closes it.
        let Some(mut handshake_guard) = self.try_admit_inbound(&peer_addr) else {
            return;
        };

        let node_identity = self.node_identity.clone();
        let peer_manager = self.peer_manager.clone();
        let conn_man_notifier = self.conn_man_notifier.clone();
        let noise_config = self.noise_config.clone();
        let config = self.config.clone();
        let our_supported_protocols = self.our_supported_protocols.clone();
        let liveness_tokens = self.shared_state.liveness_tokens.clone();
        let liveness_sessions = self.shared_state.liveness_sessions.clone();
        let self_check_sessions = self.shared_state.self_check_sessions.clone();
        let shutdown_signal = self.shutdown_signal.clone();
        let peer_addr_for_log = peer_addr.clone();
        let source = handshake_guard.source;

        let span = span!(Level::TRACE, "connection_mann::listener::inbound_task",);
        let inbound_fut = async move {
            #[cfg(feature = "metrics")]
            metrics::pending_connections(ConnectionDirection::Inbound).inc();
            // The inbound handshake timeout bounds the unauthenticated stages only: the wire byte, noise and the
            // identity exchange. Liveness sessions are bounded by their own timeouts instead. Dropping a stage on
            // expiry closes the socket.
            let started = time::Instant::now();
            let wire_mode_result = time::timeout(
                config.inbound_handshake_timeout,
                Self::read_wire_format(&mut socket, config.time_to_first_byte),
            )
            .await;
            match wire_mode_result {
                Ok(Ok(WireMode::Comms(byte))) if byte == config.network_info.network_wire_byte => {
                    let this_node_id_str = node_identity.node_id().short_str();
                    let handshake_budget = config.inbound_handshake_timeout.saturating_sub(started.elapsed());
                    let result = Self::perform_socket_upgrade_procedure(
                        &node_identity,
                        &peer_manager,
                        noise_config.clone(),
                        conn_man_notifier.clone(),
                        socket,
                        peer_addr.clone(),
                        our_supported_protocols,
                        &mut handshake_guard,
                        handshake_budget,
                        &config,
                    )
                    .await;
                    Self::publish_inbound_result(&conn_man_notifier, &this_node_id_str, &peer_addr, result).await;
                },
                Ok(Ok(WireMode::Comms(byte))) => {
                    debug!(
                        target: LOG_TARGET,
                        "Peer at address '{}' sent invalid wire format byte. Expected {:x?} got: {:x?} ",
                        peer_addr,
                        config.network_info.network_wire_byte,
                        byte,
                    );
                    let _result = socket.shutdown().await;
                },
                Ok(Ok(WireMode::Liveness)) => {
                    debug!(
                        target: LOG_TARGET,
                        "Connection at address '{peer_addr}' requested liveness session"
                    );
                    Self::handle_liveness_connection(
                        socket,
                        &peer_addr,
                        &config,
                        &liveness_tokens,
                        liveness_sessions,
                        self_check_sessions,
                        shutdown_signal,
                    )
                    .await;
                },
                Ok(Err(err)) => {
                    debug!(
                        target: LOG_TARGET,
                        "Peer at address '{}' failed to send its wire format. Expected network byte {:x?} or liveness \
                         byte {:x?} not received. Error: {}",
                        peer_addr,
                        config.network_info.network_wire_byte,
                        LIVENESS_WIRE_MODE,
                        err
                    );
                },
                Err(_elapsed) => {
                    let this_node_id_str = node_identity.node_id().short_str();
                    let result = Err(ConnectionManagerError::InboundHandshakeTimeout);
                    Self::publish_inbound_result(&conn_man_notifier, &this_node_id_str, &peer_addr, result).await;
                },
            }

            #[cfg(feature = "metrics")]
            metrics::pending_connections(ConnectionDirection::Inbound).dec();
            drop(handshake_guard);
        }
        .instrument(span);

        // Never wait for a slot: a full executor means the socket is closed straight away, so silent sockets cannot
        // stall the accept loop
        if self.bounded_executor.try_spawn(inbound_fut).is_err() {
            // Story 20.18: no handshake started, so the source's bucket is not charged for it
            if let Some(source) = source {
                self.shared_state
                    .counts
                    .lock()
                    .expect("inbound counts lock poisoned")
                    .rates
                    .give_back(source);
            }
            self.record_refusal(&peer_addr_for_log, "slots_full");
        }
    }

    /// Publishes the outcome of an inbound upgrade to the connection manager.
    /// Hands the result of an inbound upgrade to the connection manager. Both sends are bounded so that a busy
    /// connection manager cannot park this task (and the listener permit it holds). The connection manager never learns
    /// of a connection whose `PeerConnected` event was dropped, so nothing would use or close it: it is closed here.
    async fn publish_inbound_result(
        conn_man_notifier: &mpsc::Sender<ConnectionManagerEvent>,
        this_node_id_str: &str,
        peer_addr: &Multiaddr,
        result: Result<PeerConnection, ConnectionManagerError>,
    ) {
        match result {
            Ok(peer_conn) => {
                let peer = peer_conn.peer_node_id().clone();
                let event = ConnectionManagerEvent::PeerConnected(peer_conn.into());
                let result = send_or_drop(conn_man_notifier, event, "listener_peer_connected", Some(&peer)).await;
                if let Err(err) = result &&
                    let ConnectionManagerEvent::PeerConnected(conn) = err.into_inner()
                {
                    close_unannounced_connection(*conn).await;
                }
            },
            Err(err) => {
                debug!(
                    target: LOG_TARGET,
                    "[ThisNode={this_node_id_str}] Peer connection upgrade failed for peer because '{err:?}'"
                );
                notify_inbound_connect_failed(conn_man_notifier, err, peer_addr).await;
            },
        }
    }

    async fn perform_socket_upgrade_procedure(
        node_identity: &NodeIdentity,
        peer_manager: &PeerManager,
        noise_config: NoiseConfig,
        conn_man_notifier: mpsc::Sender<ConnectionManagerEvent>,
        socket: TTransport::Output,
        peer_addr: Multiaddr,
        our_supported_protocols: Arc<Vec<ProtocolId>>,
        handshake_guard: &mut InboundHandshakeGuard,
        handshake_budget: Duration,
        config: &ConnectionManagerConfig,
    ) -> Result<PeerConnection, ConnectionManagerError> {
        const CONNECTION_DIRECTION: ConnectionDirection = ConnectionDirection::Inbound;
        trace!(
            target: LOG_TARGET,
            "Listen - starting noise protocol upgrade for peer at address '{peer_addr}'"
        );

        // `handshake_budget` is what is left of the inbound handshake timeout. It bounds the noise upgrade and the
        // identity exchange only; the peer database calls and the multiplexer upgrade are not cut by it.
        let timer = time::Instant::now();
        // Write stalls are measured on the transport, under noise
        let noise_result = time::timeout(
            handshake_budget,
            noise_config.upgrade_socket(WriteStallSocket::new(socket), CONNECTION_DIRECTION),
        )
        .await
        .map_err(|_elapsed| ConnectionManagerError::InboundHandshakeTimeout)?;
        let mut noise_socket = noise_result.map_err(|err| {
            debug!(
                target: LOG_TARGET,
                "Listen - failed to upgrade noise: {} on address: {} ({})",
                node_identity.node_id(),
                peer_addr,
                err
            );
            err
        })?;

        let authenticated_public_key = noise_socket
            .get_remote_public_key()
            .ok_or(ConnectionManagerError::InvalidStaticPublicKey)?;
        let latency = timer.elapsed();
        let identity_budget = handshake_budget.saturating_sub(latency);

        trace!(
            target: LOG_TARGET,
            "Listen - noise socket upgrade completed in {latency:.2?} with public key '{authenticated_public_key}'"
        );

        // Story 20.16: in connect-only mode only a pinned peer is served; the handshake ends here for anyone else, before the identity exchange
        if peer_manager.connect_only_refuses(&NodeId::from_public_key(&authenticated_public_key)) {
            debug!(target: LOG_TARGET, "Listen - connect-only: refusing unpinned peer at '{peer_addr}'");
            return Err(ConnectionManagerError::ConnectOnlyRefused);
        }

        // Check if we know the peer and if it is banned
        let known_peer = common::find_unbanned_peer(peer_manager, &authenticated_public_key).await?;

        trace!(
            target: LOG_TARGET,
            "Listen - starting peer identity exchange for peer with public key '{authenticated_public_key}'"

        );

        let peer_identity_result = time::timeout(
            identity_budget,
            common::perform_identity_exchange(
                &mut noise_socket,
                node_identity,
                &*our_supported_protocols,
                config.network_info.clone(),
            ),
        )
        .await
        .map_err(|_elapsed| ConnectionManagerError::InboundHandshakeTimeout)?;

        let peer_identity =
            common::ban_on_offence(peer_manager, &authenticated_public_key, peer_identity_result).await?;

        let valid_peer_identity_result = common::validate_peer_identity_message(
            &config.peer_validation_config,
            &authenticated_public_key,
            peer_identity,
        );

        let valid_peer_identity =
            common::ban_on_offence(peer_manager, &authenticated_public_key, valid_peer_identity_result).await?;

        let peer = common::create_or_update_peer_from_validated_peer_identity(
            known_peer,
            authenticated_public_key.clone(),
            &valid_peer_identity,
        );
        // The row, and everything this peer relays later, counts against the range it connected from
        let source = peer_source_key(&peer_addr, &peer.node_id);

        let peer_connection_info = PeerConnectionInfo::new(
            Some(authenticated_public_key.clone()),
            Some(valid_peer_identity.claim.features),
            Some(valid_peer_identity.metadata.user_agent.clone()),
        );
        let write_stall = noise_socket.get_ref().write_stall();
        let muxer = Yamux::upgrade_connection_with_write_stall(
            noise_socket,
            CONNECTION_DIRECTION,
            peer_connection_info,
            write_stall,
        )
        .map_err(|err| ConnectionManagerError::YamuxUpgradeFailure(err.to_string()))?;

        let conn = peer_connection::create(
            muxer,
            peer_addr,
            peer.node_id.clone(),
            peer.features,
            CONNECTION_DIRECTION,
            conn_man_notifier,
            our_supported_protocols,
            valid_peer_identity.metadata.supported_protocols,
            Some(handshake_guard.establish()),
        );

        peer_manager.add_or_update_connected_peer(peer, source).await?;

        Ok(conn)
    }

    async fn bind(&mut self) -> Result<(TTransport::Listener, Multiaddr), ConnectionManagerError> {
        let bind_address = self.bind_address.clone();
        debug!(target: LOG_TARGET, "Attempting to listen on {bind_address}");
        self.transport
            .listen(&bind_address)
            .await
            .map_err(|err| ConnectionManagerError::ListenerError {
                address: bind_address.to_string(),
                details: err.to_string(),
            })
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn key(addr: &str, exempt_cidrs: &[&str]) -> Option<IpAddr> {
        let mut cidrs = Vec::new();
        for cidr in exempt_cidrs {
            cidrs.push(cidr.parse::<cidr::AnyIpCidr>().unwrap());
        }
        per_source_key(&addr.parse().unwrap(), &cidrs)
    }

    fn ip(ip: &str) -> Option<IpAddr> {
        Some(ip.parse().unwrap())
    }

    fn cidrs(cidrs: &[&str]) -> Vec<cidr::AnyIpCidr> {
        cidrs.iter().map(|c| c.parse::<cidr::AnyIpCidr>().unwrap()).collect()
    }

    /// Story 20.25: `connection_pool_group` is the pool's own range: a non-exempt dialled address gives its /16, loopback and an exempt address give None, and an
    /// inbound connection is read by the address it came from.
    #[test]
    fn story_20_25_connection_pool_group_gives_the_range_or_none() {
        use std::net::SocketAddr;

        use crate::{
            peer_manager::NodeId,
            test_utils::mocks::{create_dummy_dialled_peer_connection, create_dummy_peer_connection},
        };
        let dialled = |addr: &str| {
            let ma: Multiaddr = addr.parse().unwrap();
            let resolved: SocketAddr = format!("{}:80", addr.split('/').nth(2).unwrap()).parse().unwrap();
            create_dummy_dialled_peer_connection(NodeId::default(), ma, Some(resolved)).0
        };
        let public = dialled("/ip4/198.51.100.7/tcp/18189");
        assert_eq!(connection_pool_group(&public, &[]), Some(PoolAddressGroup::Ip("198.51.0.0".parse().unwrap())));
        assert_eq!(connection_pool_group(&dialled("/ip4/127.0.0.1/tcp/18189"), &[]), None, "loopback has no range");
        let exempt = vec!["198.51.0.0/16".to_string(), "not a cidr".to_string()];
        assert_eq!(connection_pool_group(&public, &exempt), None, "an exempt address has none (a bad entry is ignored)");
        // an inbound dummy connection comes from 23.23.23.23
        let (inbound, _rx) = create_dummy_peer_connection(NodeId::default());
        assert_eq!(connection_pool_group(&inbound, &[]), Some(PoolAddressGroup::Ip("23.23.0.0".parse().unwrap())));
    }

    /// Story 20.25: the range the operator reads is the pool's range, written out (IPv4 /16, IPv6 /32, onion, proxied name).
    #[test]
    fn story_20_25_a_pool_group_is_written_as_the_range_the_operator_reads() {
        assert_eq!(PoolAddressGroup::Ip("198.51.0.0".parse().unwrap()).to_string(), "198.51.0.0/16");
        assert_eq!(PoolAddressGroup::Ip("2001:db8::".parse().unwrap()).to_string(), "2001:db8::/32");
        assert_eq!(PoolAddressGroup::Onion.to_string(), "onion");
        assert_eq!(PoolAddressGroup::ProxiedName.to_string(), "proxied-name");
    }

    fn range(first: &str) -> Option<PoolAddressGroup> {
        Some(PoolAddressGroup::Ip(first.parse().unwrap()))
    }

    #[test]
    fn pool_address_group_is_the_ipv4_slash_16_or_ipv6_slash_32() {
        let group = |addr: &str, exempt: &[&str]| pool_address_group(&addr.parse().unwrap(), &cidrs(exempt));
        assert_eq!(group("/ip4/20.1.7.9/tcp/1", &[]), range("20.1.0.0"));
        assert_eq!(group("/ip4/20.1.250.9/tcp/1", &[]), range("20.1.0.0"));
        assert_eq!(group("/ip4/20.2.0.1/tcp/1", &[]), range("20.2.0.0"));
        assert_eq!(group("/ip6/::ffff:20.1.7.9/tcp/1", &[]), range("20.1.0.0"));
        assert_eq!(group("/ip6/2001:db8:1:2::1/tcp/1", &[]), range("2001:db8::"));
        assert_eq!(group("/ip6/2001:db8:ffff:2::1/tcp/1", &[]), range("2001:db8::"));
        assert_eq!(group("/ip6/2001:db9::1/tcp/1", &[]), range("2001:db9::"));
        assert_eq!(group("/ip4/127.0.0.1/tcp/1", &[]), None);
        assert_eq!(group("/ip4/20.1.7.9/tcp/1", &["20.1.0.0/16"]), None);
        // Story 20.3: every onion service is one group; a DNS name has no group until it has been dialled
        let onion = "/onion3/vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd:1234";
        assert_eq!(group(onion, &[]), Some(PoolAddressGroup::Onion));
        assert_eq!(group("/dns4/example.com/tcp/1", &[]), None);
        assert_eq!(group("/memory/1", &[]), None);
    }

    #[test]
    fn story_20_3_a_dialled_name_is_grouped_by_the_address_it_resolved_to() {
        let group = |dialled: &str, resolved: Option<&str>, exempt: &[&str]| {
            DialledEndpoint::new(&dialled.parse().unwrap(), resolved.map(|r| r.parse().unwrap()))
                .and_then(|e| e.pool_group(&cidrs(exempt)))
        };
        let name = "/dns4/node.example.com/tcp/1";
        assert_eq!(group(name, Some("20.1.7.9:1"), &[]), range("20.1.0.0"));
        assert_eq!(group(name, Some("[::ffff:20.1.7.9]:1"), &[]), range("20.1.0.0"));
        assert_eq!(group(name, Some("[2001:db8:1::1]:1"), &[]), range("2001:db8::"));
        assert_eq!(group(name, Some("127.0.0.1:1"), &[]), None);
        assert_eq!(group(name, Some("20.1.7.9:1"), &["20.1.0.0/16"]), None);
        // A proxy resolved it: all such names are one group
        for proxied in [name, "/dns/a.example.org/tcp/1", "/dns6/b.example.net/tcp/1"] {
            assert_eq!(group(proxied, None, &[]), Some(PoolAddressGroup::ProxiedName));
        }
        assert_eq!(group("/ip4/20.2.0.1/tcp/1", None, &[]), range("20.2.0.0"));
        let onion = "/onion3/vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd:1234";
        assert_eq!(group(onion, None, &[]), Some(PoolAddressGroup::Onion));
        assert_eq!(group("/memory/1", None, &[]), None);
    }

    #[test]
    fn per_source_key_canonicalises_before_exempting() {
        assert_eq!(key("/ip4/127.0.0.1/tcp/1", &[]), None);
        assert_eq!(key("/ip6/::1/tcp/1", &[]), None);
        // IPv4-mapped loopback is loopback
        assert_eq!(key("/ip6/::ffff:127.0.0.1/tcp/1", &[]), None);
        // IPv4-mapped addresses share the bucket of the IPv4 address
        assert_eq!(key("/ip6/::ffff:203.0.113.7/tcp/1", &[]), ip("203.0.113.7"));
        assert_eq!(key("/ip4/203.0.113.7/tcp/1", &[]), ip("203.0.113.7"));
        // Configured exemptions, matched against the canonical address
        assert_eq!(key("/ip4/10.1.2.3/tcp/1", &["10.0.0.0/8"]), None);
        assert_eq!(key("/ip6/::ffff:10.1.2.3/tcp/1", &["10.0.0.0/8"]), None);
        assert_eq!(key("/ip6/2001:db8::1/tcp/1", &["2001:db8::/32"]), None);
        assert_eq!(key("/ip4/11.1.2.3/tcp/1", &["10.0.0.0/8"]), ip("11.1.2.3"));
        // Non-IP sources are exempt
        assert_eq!(key("/memory/1", &[]), None);
    }

    #[test]
    fn wide_ipv6_cidrs_match_ipv4_sources() {
        // `::ffff:0:0/95` has a host bit set and is rejected by the parser; `::fffe:0:0/95` is the /95 that covers
        // the IPv4-mapped range
        assert!("::ffff:0:0/95".parse::<cidr::AnyIpCidr>().is_err());
        for cidr in ["::/0", "::fffe:0:0/95"] {
            // Per-source exemption, for an IPv4 and an IPv4-mapped source
            assert_eq!(key("/ip4/203.0.113.7/tcp/1", &[cidr]), None, "{cidr}");
            assert_eq!(key("/ip6/::ffff:203.0.113.7/tcp/1", &[cidr]), None, "{cidr}");

            // Liveness allowlist, for an IPv4 and an IPv4-mapped source
            let allowlist = vec![cidr.parse::<cidr::AnyIpCidr>().unwrap()];
            for addr in ["/ip4/203.0.113.7/tcp/1", "/ip6/::ffff:203.0.113.7/tcp/1"] {
                assert!(
                    PeerListener::<crate::transports::MemoryTransport>::is_address_in_liveness_cidr_range(
                        &addr.parse().unwrap(),
                        &allowlist
                    ),
                    "{cidr} {addr}"
                );
            }
        }
        // A /95 that does not cover the IPv4-mapped range does not match
        assert_eq!(key("/ip4/203.0.113.7/tcp/1", &["::fffc:0:0/95"]), ip("203.0.113.7"));
        // A native IPv6 source is still bucketed normally
        assert_eq!(key("/ip6/2001:db8::1/tcp/1", &["::fffe:0:0/95"]), ip("2001:db8::"));
    }

    #[test]
    fn ipv6_sources_are_bucketed_by_slash_64() {
        assert_eq!(key("/ip6/2001:db8::1/tcp/1", &[]), ip("2001:db8::"));
        assert_eq!(key("/ip6/2001:db8::ffff:1:2:3/tcp/1", &[]), ip("2001:db8::"));
        assert_eq!(key("/ip6/2001:db8:0:1::1/tcp/1", &[]), ip("2001:db8:0:1::"));

        // Addresses in one /64 share the per-source handshake limit; another /64 does not
        let config = ConnectionManagerConfig {
            max_inbound_handshakes_per_ip: 4,
            ..Default::default()
        };
        let mut counts = InboundCounts::default();
        for addr in [
            "/ip6/2001:db8::1/tcp/1",
            "/ip6/2001:db8::2/tcp/1",
            "/ip6/2001:db8::3/tcp/1",
            "/ip6/2001:db8::4/tcp/1",
        ] {
            assert_eq!(counts.try_admit(key(addr, &[]), &config), Ok(()));
        }
        assert_eq!(
            counts.try_admit(key("/ip6/2001:db8::ffff:1/tcp/1", &[]), &config),
            Err("per_ip")
        );
        assert_eq!(
            counts.try_admit(key("/ip6/2001:db8:0:1::1/tcp/1", &[]), &config),
            Ok(())
        );
    }

    #[test]
    fn per_source_inbound_cap_counts_established_and_in_flight() {
        let config = ConnectionManagerConfig {
            max_inbound_connections_per_ip: 3,
            max_inbound_handshakes_per_ip: 4,
            ..Default::default()
        };
        let counts = Arc::new(Mutex::new(InboundCounts::default()));
        let source = ip("203.0.113.7");

        // Two established connections and one handshake from the source fill its limit of three
        let mut established = Vec::new();
        for _ in 0..2 {
            counts.lock().unwrap().try_admit(source, &config).unwrap();
            let mut guard = InboundHandshakeGuard::new(counts.clone(), source);
            established.push(guard.establish());
        }
        counts.lock().unwrap().try_admit(source, &config).unwrap();
        let _in_flight = InboundHandshakeGuard::new(counts.clone(), source);
        assert_eq!(
            counts.lock().unwrap().try_admit(source, &config),
            Err("inbound_cap_per_ip")
        );

        // Other and exempt sources are unaffected
        assert_eq!(counts.lock().unwrap().try_admit(ip("203.0.113.8"), &config), Ok(()));
        assert_eq!(counts.lock().unwrap().try_admit(None, &config), Ok(()));

        // Closing an established connection frees its place for the source
        established.pop();
        assert_eq!(counts.lock().unwrap().try_admit(source, &config), Ok(()));
        assert_eq!(counts.lock().unwrap().established, 1);
    }

    /// Story 20.28: with `tor_loopback` set, a loopback source is the Tor group's bucket, one for IPv4 and IPv6 loopback; unset, it is exempt as ever.
    #[test]
    fn story_20_28_the_tor_loopback_key_is_one_bucket_only_when_set() {
        let key = |addr: &str, tor: bool| per_source_key_tor(&addr.parse().unwrap(), &[], tor);
        assert_eq!(key("/ip4/127.0.0.1/tcp/1", false), None, "default: loopback exempt");
        assert_eq!(key("/ip6/::1/tcp/1", false), None);
        assert_eq!(key("/ip4/127.0.0.1/tcp/1", true), Some(TOR_GROUP_SOURCE));
        assert_eq!(key("/ip4/127.7.7.7/tcp/9", true), Some(TOR_GROUP_SOURCE));
        assert_eq!(key("/ip6/::1/tcp/1", true), Some(TOR_GROUP_SOURCE), "IPv6 loopback is the same group");
        // an ordinary peer and a non-IP address are unaffected by the setting
        assert_eq!(key("/ip4/203.0.113.7/tcp/1", true), key("/ip4/203.0.113.7/tcp/1", false));
        assert_eq!(key("/memory/1", true), None);
        // and the pool group: the one onion group, only when set
        let group = |addr: &str, tor: bool| inbound_pool_group(&addr.parse().unwrap(), &[], tor);
        assert_eq!(group("/ip4/127.0.0.1/tcp/1", false), None);
        assert_eq!(group("/ip4/127.0.0.1/tcp/1", true), Some(PoolAddressGroup::Onion));
        assert_eq!(group("/ip4/198.51.100.1/tcp/1", true), pool_address_group(&"/ip4/198.51.100.1/tcp/1".parse().unwrap(), &[]));
    }

    /// Story 20.28: the Tor group's connection cap bites at its number, its handshake cap at its own, and an ordinary source keeps the configured caps.
    #[test]
    fn story_20_28_the_tor_group_caps_bite_at_their_numbers() {
        let config = ConnectionManagerConfig { listener_tor_forwarder_loopback: true, ..Default::default() };
        let counts = Arc::new(Mutex::new(InboundCounts::default()));
        let tor = Some(TOR_GROUP_SOURCE);
        // handshakes: TOR_GROUP_MAX_INBOUND_HANDSHAKES in flight, then the next is refused
        let mut guards = Vec::new();
        for _ in 0..TOR_GROUP_MAX_INBOUND_HANDSHAKES {
            counts.lock().unwrap().try_admit(tor, &config).unwrap();
            guards.push(InboundHandshakeGuard::new(counts.clone(), tor));
        }
        assert_eq!(counts.lock().unwrap().try_admit(tor, &config), Err("per_ip"));
        // established: complete the handshakes, so connections fill up to the cap
        let mut established = Vec::new();
        for mut g in guards {
            established.push(g.establish());
        }
        while established.len() < TOR_GROUP_MAX_INBOUND_CONNECTIONS {
            counts.lock().unwrap().try_admit(tor, &config).unwrap();
            let mut g = InboundHandshakeGuard::new(counts.clone(), tor);
            established.push(g.establish());
        }
        assert_eq!(counts.lock().unwrap().try_admit(tor, &config), Err("inbound_cap_per_ip"));
        // an ordinary source and an exempt (None) source are unaffected
        assert_eq!(counts.lock().unwrap().try_admit(ip("203.0.113.7"), &config), Ok(()));
        assert_eq!(counts.lock().unwrap().try_admit(None, &config), Ok(()));
        // the default: a loopback source is exempt (None), never reaching the Tor caps
        let default_key = per_source_key_tor(&"/ip4/127.0.0.1/tcp/1".parse().unwrap(), &[], ConnectionManagerConfig::default().listener_tor_forwarder_loopback);
        assert_eq!(default_key, None);
    }

    /// Establishes one admitted connection from `addr` and returns the guard that holds its place.
    fn establish(
        counts: &Arc<Mutex<InboundCounts>>,
        addr: &str,
        config: &ConnectionManagerConfig,
    ) -> Result<EstablishedInboundGuard, &'static str> {
        let source = key(addr, &[]);
        counts.lock().unwrap().try_admit(source, config)?;
        Ok(InboundHandshakeGuard::new(counts.clone(), source).establish())
    }

    #[test]
    fn story_20_18_the_range_is_the_ipv4_slash_24_or_ipv6_slash_48() {
        let range = |addr: &str| key(addr, &[]).and_then(inbound_range_key);
        assert_eq!(range("/ip4/203.0.113.7/tcp/1"), ip("203.0.113.0"));
        assert_eq!(range("/ip6/::ffff:203.0.113.7/tcp/1"), ip("203.0.113.0"));
        assert_eq!(range("/ip4/203.0.114.7/tcp/1"), ip("203.0.114.0"));
        assert_eq!(range("/ip6/2001:db8:1:2::1/tcp/1"), ip("2001:db8:1::"));
        assert_eq!(range("/ip6/2001:db8:1:ffff::1/tcp/1"), ip("2001:db8:1::"));
        assert_eq!(range("/ip6/2001:db8:2::1/tcp/1"), ip("2001:db8:2::"));
        // exempt sources and the Tor group have no range
        assert_eq!(range("/ip4/127.0.0.1/tcp/1"), None);
        assert_eq!(inbound_range_key(TOR_GROUP_SOURCE), None);
    }

    /// 64 by default: two full addresses of one /24 (or /64s of one /48) fill it and a third is refused; a released place comes back.
    #[test]
    fn story_20_18_a_range_is_capped_across_its_addresses() {
        let config = ConnectionManagerConfig::default();
        for [first, second, third, outside] in [
            ["203.0.113.1", "203.0.113.2", "203.0.113.3", "203.0.114.1"],
            ["2001:db8:1:1::1", "2001:db8:1:2::1", "2001:db8:1:3::1", "2001:db8:2:1::1"],
        ] {
            let proto = if first.contains(':') { "ip6" } else { "ip4" };
            let addr = |ip: &str| format!("/{proto}/{ip}/tcp/1");
            let counts = Arc::new(Mutex::new(InboundCounts::default()));
            let mut held = Vec::new();
            for source in [first, second] {
                for _ in 0..config.max_inbound_connections_per_ip {
                    held.push(establish(&counts, &addr(source), &config).unwrap());
                }
            }
            assert_eq!(held.len(), 64);
            assert_eq!(establish(&counts, &addr(third), &config).unwrap_err(), "inbound_cap_per_range");
            establish(&counts, &addr(outside), &config).unwrap();
            // loopback and an exempt source are not counted
            counts.lock().unwrap().try_admit(None, &config).unwrap();
            held.pop();
            held.push(establish(&counts, &addr(third), &config).unwrap());
            drop(held);
            let counts = counts.lock().unwrap();
            assert_eq!(counts.per_range.len(), 0, "every release path returns the range's place");
        }
        // a handshake that fails returns it too
        let counts = Arc::new(Mutex::new(InboundCounts::default()));
        let source = ip("203.0.113.1");
        counts.lock().unwrap().try_admit(source, &config).unwrap();
        drop(InboundHandshakeGuard::new(counts.clone(), source));
        assert!(counts.lock().unwrap().per_range.is_empty());
    }

    /// DW-1768: 30 addresses of one /16, four silent sockets each, as in the leg `listener-slow-fleet`. They stop at 25 of the 100 handshake slots, and a newcomer from
    /// another network is let in. A slot given back is used again, and every release path returns the network's count.
    #[test]
    fn dw_1768_one_network_cannot_take_every_handshake_slot() {
        let config = ConnectionManagerConfig::default();
        let counts = Arc::new(Mutex::new(InboundCounts::default()));
        let mut held = Vec::new();
        for i in 0..30 {
            let source = ip(&format!("10.245.{i}.10"));
            for _ in 0..config.max_inbound_handshakes_per_ip {
                let admitted = counts.lock().unwrap().try_admit(source, &config);
                match admitted {
                    Ok(()) => held.push(InboundHandshakeGuard::new(counts.clone(), source)),
                    Err(reason) => assert_eq!(reason, "handshakes_per_network"),
                }
            }
        }
        assert_eq!((held.len(), config.max_simultaneous_inbound_connects), (25, 100));
        let newcomer = establish(&counts, "/ip4/10.241.0.11/tcp/1", &config).unwrap();
        held.pop();
        assert_eq!(counts.lock().unwrap().try_admit(ip("10.245.99.10"), &config), Ok(()));
        held.push(InboundHandshakeGuard::new(counts.clone(), ip("10.245.99.10")));
        drop((held, newcomer));
        let counts = counts.lock().unwrap();
        assert!(counts.per_network.is_empty() && counts.in_flight_per_network.is_empty() && counts.per_range.is_empty(), "{counts:?}");
    }

    /// DW-1769: 16 addresses, two in each of eight /24s of one /16, as in the leg `listener-500`. They stop at 125 of the 500 places, and other networks are let in.
    #[test]
    fn dw_1769_one_network_cannot_take_every_inbound_place() {
        let config = ConnectionManagerConfig::default();
        for v6 in [false, true] {
            let addr = |i: usize, j: usize| {
                if v6 { format!("/ip6/2001:db8:{i}:{j}::1/tcp/1") } else { format!("/ip4/10.245.{i}.{j}/tcp/1") }
            };
            let counts = Arc::new(Mutex::new(InboundCounts::default()));
            let mut held = Vec::new();
            for i in 0..8 {
                for j in 1..=2 {
                    for _ in 0..config.max_inbound_connections_per_ip {
                        match establish(&counts, &addr(i, j), &config) {
                            Ok(guard) => held.push(guard),
                            Err(reason) => assert_eq!(reason, "inbound_cap_per_network"),
                        }
                    }
                }
            }
            assert_eq!((held.len(), config.max_inbound_connections), (125, 500));
            let outside = if v6 { "/ip6/2001:db9::1/tcp/1" } else { "/ip4/10.241.0.11/tcp/1" };
            establish(&counts, outside, &config).unwrap();
            held.pop();
            held.push(establish(&counts, &addr(9, 1), &config).unwrap());
            drop(held);
            assert!(counts.lock().unwrap().per_network.is_empty());
        }
    }

    /// The share is never below what one address may hold, so a node set up small still serves one peer; loopback, an exempt source and the Tor group have no network.
    #[test]
    fn dw_1769_a_small_node_and_an_exempt_source_are_not_cut_by_the_share() {
        assert_eq!([network_share(500, 32), network_share(100, 4), network_share(4, 4), network_share(1, 1)], [125, 25, 4, 1]);
        assert_eq!(inbound_network_key(TOR_GROUP_SOURCE), None);
        assert_eq!(key("/ip4/127.0.0.1/tcp/1", &[]), None);
        assert_eq!(ip("203.0.113.7").and_then(inbound_network_key), ip("203.0.0.0"));
        let config = ConnectionManagerConfig::default();
        let mut counts = InboundCounts::default();
        for _ in 0..200 {
            counts.try_admit(None, &config).unwrap();
        }
    }

    /// Handshakes still in flight hold their place in the range.
    #[test]
    fn story_20_18_the_range_cap_counts_handshakes_in_flight() {
        let config = ConnectionManagerConfig {
            max_inbound_handshakes_per_ip: 1000,
            ..Default::default()
        };
        let mut counts = InboundCounts::default();
        for source in ["203.0.113.1", "203.0.113.2"] {
            for _ in 0..config.max_inbound_connections_per_ip {
                counts.try_admit(ip(source), &config).unwrap();
            }
        }
        assert_eq!(counts.try_admit(ip("203.0.113.3"), &config), Err("inbound_cap_per_range"));
    }

    /// A socket the range cap refuses spends nothing of its source's rate.
    #[test]
    fn story_20_18_a_full_range_spends_nothing_of_the_rate() {
        let config = ConnectionManagerConfig::default();
        let counts = Arc::new(Mutex::new(InboundCounts::default()));
        let mut held = Vec::new();
        for source in ["/ip4/203.0.113.1/tcp/1", "/ip4/203.0.113.2/tcp/1"] {
            for _ in 0..config.max_inbound_connections_per_ip {
                held.push(establish(&counts, source, &config).unwrap());
            }
        }
        let third = "/ip4/203.0.113.3/tcp/1";
        for _ in 0..2 * HANDSHAKE_RATE_BURST {
            assert_eq!(establish(&counts, third, &config).unwrap_err(), "inbound_cap_per_range");
        }
        held.pop();
        establish(&counts, third, &config).unwrap();
    }

    /// The honest control: five peers behind one address are served, and so is every connection up to the per-address cap.
    #[test]
    fn story_20_18_a_shared_address_is_served_up_to_the_cap() {
        let config = ConnectionManagerConfig::default();
        let counts = Arc::new(Mutex::new(InboundCounts::default()));
        let mut held = Vec::new();
        for _ in 0..5 {
            held.push(establish(&counts, "/ip4/203.0.113.7/tcp/1", &config).unwrap());
        }
        while held.len() < config.max_inbound_connections_per_ip {
            held.push(establish(&counts, "/ip4/203.0.113.7/tcp/1", &config).unwrap());
        }
        assert_eq!(
            establish(&counts, "/ip4/203.0.113.7/tcp/1", &config).unwrap_err(),
            "inbound_cap_per_ip"
        );
    }

    #[test]
    fn story_20_18_the_handshake_rate_refuses_by_name_and_refills() {
        let config = ConnectionManagerConfig {
            listener_tor_forwarder_loopback: true,
            ..Default::default()
        };
        let mut counts = InboundCounts::default();
        let source = ip("203.0.113.7");
        let start = time::Instant::now();
        let admit = |counts: &mut InboundCounts, source: Option<IpAddr>, now: time::Instant| {
            let result = counts.try_admit_at(source, &config, now);
            if result.is_ok() {
                // the connection ends at once: a source churning sessions
                counts.in_flight -= 1;
                if let Some(source) = source {
                    counts.end_flight(source);
                    counts.release_range(source);
                }
            }
            result
        };
        for _ in 0..HANDSHAKE_RATE_BURST {
            assert_eq!(admit(&mut counts, source, start), Ok(()));
        }
        assert_eq!(admit(&mut counts, source, start), Err("handshake_rate_per_source"));
        // another source, an exempt one and the Tor group are not held back
        assert_eq!(admit(&mut counts, ip("203.0.113.8"), start), Ok(()));
        for _ in 0..=HANDSHAKE_RATE_BURST {
            assert_eq!(admit(&mut counts, None, start), Ok(()));
            assert_eq!(admit(&mut counts, Some(TOR_GROUP_SOURCE), start), Ok(()));
        }
        // one returns per interval, no more
        let later = start + HANDSHAKE_RATE_REFILL_INTERVAL;
        assert_eq!(admit(&mut counts, source, later - Duration::from_millis(1)), Err("handshake_rate_per_source"));
        assert_eq!(admit(&mut counts, source, later), Ok(()));
        assert_eq!(admit(&mut counts, source, later), Err("handshake_rate_per_source"));
        // a long quiet fills the bucket to the burst and not beyond it
        let much_later = start + Duration::from_secs(3600);
        for _ in 0..HANDSHAKE_RATE_BURST {
            assert_eq!(admit(&mut counts, source, much_later), Ok(()));
        }
        assert_eq!(admit(&mut counts, source, much_later), Err("handshake_rate_per_source"));
    }

    #[test]
    fn story_20_18_the_rate_table_is_bounded_and_never_evicts_a_spent_bucket() {
        let nth = |i: usize| IpAddr::V4(std::net::Ipv4Addr::from(0x1400_0000u32 + u32::try_from(i).unwrap()));
        let mut rates = HandshakeRates::default();
        let start = time::Instant::now();
        let victim: IpAddr = "203.0.113.7".parse().unwrap();
        // the victim has spent one handshake: of all the spent buckets it is the first to be full again, so it is the one an
        // eviction by age alone would take
        assert!(rates.try_take(victim, start));
        // a flood of other addresses, two handshakes each, fills the table and goes on
        for i in 0..2 * HANDSHAKE_RATE_TABLE_CAPACITY {
            assert!(rates.try_take(nth(i), start), "a newcomer is never locked out");
            assert!(rates.try_take(nth(i), start));
        }
        assert_eq!(rates.full_at.len(), HANDSHAKE_RATE_TABLE_CAPACITY);
        assert!(rates.full_at.contains_key(&victim), "the flood did not flush a spent bucket");
        // once the victim's bucket is full again it is idle, and it is the one a newcomer replaces
        let later = start + HANDSHAKE_RATE_REFILL_INTERVAL;
        let newcomer: IpAddr = "203.0.113.9".parse().unwrap();
        assert!(rates.try_take(newcomer, later));
        assert!(rates.full_at.contains_key(&newcomer));
        assert!(!rates.full_at.contains_key(&victim));
        assert!(rates.full_at.contains_key(&nth(0)));
        assert_eq!(rates.full_at.len(), HANDSHAKE_RATE_TABLE_CAPACITY);
    }

    #[test]
    fn liveness_sessions_cannot_take_every_handshake_slot() {
        let config = ConnectionManagerConfig {
            liveness_max_sessions: 100,
            max_simultaneous_inbound_connects: 10,
            ..Default::default()
        };
        assert_eq!(effective_liveness_sessions(&config), 5);

        let config = ConnectionManagerConfig {
            liveness_max_sessions: 2,
            max_simultaneous_inbound_connects: 100,
            ..Default::default()
        };
        assert_eq!(effective_liveness_sessions(&config), 2);

        let config = ConnectionManagerConfig {
            liveness_max_sessions: 1,
            max_simultaneous_inbound_connects: 1,
            ..Default::default()
        };
        assert_eq!(effective_liveness_sessions(&config), 0);
    }

    #[test]
    fn refusal_warnings_are_rate_limited() {
        let mut log = RefusalLog::default();
        let start = time::Instant::now();

        // The first refusal is reported straight away
        assert_eq!(log.record("per_ip", start), Some("per_ip: 1".to_string()));

        // Refusals within the interval are only counted
        assert_eq!(log.record("per_ip", start + Duration::from_secs(1)), None);
        assert_eq!(log.record("inbound_cap", start + Duration::from_secs(2)), None);
        assert_eq!(log.record("per_ip", start + Duration::from_secs(59)), None);

        // The next one after the interval reports everything counted since the last report
        assert_eq!(
            log.record("slots_full", start + Duration::from_secs(60)),
            Some("inbound_cap: 1, per_ip: 2, slots_full: 1".to_string())
        );
        assert_eq!(log.record("per_ip", start + Duration::from_secs(61)), None);
    }
}

#[cfg(test)]
mod liveness_gate_tests {
    use super::*;

    /// Story 12.21: an interval of zero means the self-check is off. (The liveness gate itself is the self-check
    /// token and the allowlist plus session permit of `handle_liveness_connection`, PR 8119; there is no longer an
    /// any-address echo that the interval switches on.)
    #[test]
    fn zero_interval_disables_echo() {
        let mut config = ConnectionManagerConfig {
            self_liveness_self_check_interval: Some(Duration::ZERO),
            liveness_cidr_allowlist: vec![],
            ..Default::default()
        };
        // The consumer behind the self-check spawn (comms_node.rs) reads None for zero.
        assert_eq!(config.effective_self_liveness_interval(), None);
        // A real interval still enables it.
        config.self_liveness_self_check_interval = Some(Duration::from_secs(15));
        assert_eq!(config.effective_self_liveness_interval(), Some(Duration::from_secs(15)));
    }
}
