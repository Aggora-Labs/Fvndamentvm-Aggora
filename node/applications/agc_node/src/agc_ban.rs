// Copyright 2026. The AggoraCoin Project
//
// Story 12.4 (D-213; DW-257, DW-387): **the place a ban is carried out.** The policy (which verdict is a ban, for how long, and the
// ledger the RPC doors consult) is `tari_core::agc_service::ban_policy`; this is its sink at the node: the connectivity manager's
// `ban_peer_until`, which records the ban in the peer database, disconnects the peer, and refuses its connection attempts until the period
// ends (`comms/core`: `connection_manager/common.rs` `PeerBanned`; `connectivity/test.rs`). ⛔ Never `ban_peer`, which is INDEFINITE.
use std::time::Duration;

use log::*;
use tari_comms::{connectivity::ConnectivityRequester, peer_manager::NodeId};
use tari_utilities::ByteArray;
use tari_core::agc_service::{ban_policy::BanTerm, BanPolicy, FaultClass, PeerBanSink};

use crate::agc_range_penalty::{LONG_BAN_UNITS, SHORT_BAN_UNITS};

const LOG_TARGET: &str = "agc::ban";

/// Carries a ban out through the connectivity manager.
pub struct ConnectivityBanSink {
    connectivity: ConnectivityRequester,
    runtime: tokio::runtime::Handle,
    own: NodeId,
    /// Story 20.19 (E15): each ban adds to the address range it came from.
    ranges: std::sync::Arc<crate::agc_range_penalty::RangePenalties>,
}

impl ConnectivityBanSink {
    pub fn new(
        connectivity: ConnectivityRequester,
        runtime: tokio::runtime::Handle,
        own: NodeId,
        ranges: std::sync::Arc<crate::agc_range_penalty::RangePenalties>,
    ) -> Self {
        Self { connectivity, runtime, own, ranges }
    }
}

/// **Story 20.19 (E15): the units a ban of `class` adds to its address range**: a long ban `LONG_BAN_UNITS`, a short one `SHORT_BAN_UNITS`, a class that never bans none.
pub(crate) fn units_for(class: FaultClass) -> u32 {
    match class.term() {
        Some(BanTerm::Long) => LONG_BAN_UNITS,
        Some(BanTerm::Short) => SHORT_BAN_UNITS,
        None => 0,
    }
}

/// **Story 20.19: which address range a ban belongs to.** The range of the live connection's address if there is one; else the range the poll last saw the peer on
/// (a peer that faulted and hung up); else none (nothing is invented, and an address the peer claims is never read).
pub(crate) fn range_of_ban(
    live: Option<&tari_comms::multiaddr::Multiaddr>,
    ranges: &crate::agc_range_penalty::RangePenalties,
    peer: &[u8],
    now: tokio::time::Instant,
) -> Option<std::net::IpAddr> {
    live.and_then(crate::agc_range_penalty::penalisable_range).or_else(|| ranges.last_seen_range(peer, now))
}

/// The node id a sender key names, or `None` if the key is not a node id (a gRPC wallet's address key) or is this node itself.
fn bannable(key: &[u8], own: &NodeId) -> Option<NodeId> {
    NodeId::try_from(key).ok().filter(|id| id != own)
}

impl PeerBanSink for ConnectivityBanSink {
    fn ban(&self, node_id: &[u8], duration: Duration, class: FaultClass) {
        let Some(id) = bannable(node_id, &self.own) else {
            return;
        };
        let mut connectivity = self.connectivity.clone();
        let ranges = self.ranges.clone();
        // Called from the chain model's own thread or an RPC task: the ban itself is an async request, so it goes to the runtime.
        self.runtime.spawn(async move {
            // Story 20.19: the range of the address the peer is connected on, read BEFORE the ban disconnects it.
            // If it has already hung up (sends a fault and closes), the range the poll last saw it on stands in. Never an address the peer CLAIMS: it is free to name any.
            let live = match connectivity.get_connection(id.clone(), tari_comms::RefKind::Weak).await {
                Ok(Some(conn)) => Some(conn.address().clone()),
                _ => None,
            };
            let now = tokio::time::Instant::now();
            if let Some(range) = range_of_ban(live.as_ref(), &ranges, id.as_bytes(), now) {
                ranges.note_ban(range, units_for(class), now);
            }
            if let Err(e) = connectivity.ban_peer_until(id.clone(), duration, format!("AGC ban class {class:?}")).await {
                warn!(target: LOG_TARGET, "could not ban peer {id} for {duration:?} ({class:?}): {e}");
            }
        });
    }
}

/// Wire the policy to the connection layer: the periods are the node's `ban_period` and `short_ban_period`.
pub fn install(policy: &BanPolicy, sink: ConnectivityBanSink, ban_period: Duration, short_ban_period: Duration) {
    policy.set_periods(ban_period, short_ban_period);
    policy.set_sink(std::sync::Arc::new(sink));
}

#[cfg(test)]
mod tests {
    use tari_utilities::ByteArray;

    use super::*;

    fn node(b: u8) -> NodeId {
        NodeId::try_from([b; NodeId::byte_size()].as_slice()).unwrap()
    }

    #[test]
    fn ban_class_only_a_node_id_that_is_not_our_own_is_carried_out() {
        let own = node(1);
        assert_eq!(bannable(node(2).as_bytes(), &own), Some(node(2)));
        assert_eq!(bannable(own.as_bytes(), &own), None, "never ban ourselves");
        assert_eq!(bannable(&[127, 0, 0, 1], &own), None, "a wallet's address key is not a node");
        assert_eq!(bannable(&[0u8; 8], &own), None, "an IPv6 /64 key is not a node");
    }

    /// Story 20.19: the three branches of "which range does this ban belong to".
    #[tokio::test(start_paused = true)]
    async fn story_20_19_a_ban_belongs_to_the_live_connections_range_else_the_last_seen_one_else_none() {
        use crate::agc_range_penalty::RangePenalties;
        let addr = |s: &str| s.parse::<tari_comms::multiaddr::Multiaddr>().unwrap();
        let ip = |s: &str| crate::agc_range_penalty::penalisable_range(&addr(s)).unwrap();
        let ranges = RangePenalties::new();
        let now = tokio::time::Instant::now();
        let peer = node(7);
        ranges.observe(peer.as_bytes(), ip("/ip4/198.51.100.7/tcp/1"), now);
        // 1. a live connection wins over what was last seen
        assert_eq!(range_of_ban(Some(&addr("/ip4/203.0.113.7/tcp/1")), &ranges, peer.as_bytes(), now), Some(ip("/ip4/203.0.113.7/tcp/1")));
        // 2. no connection: the last-seen range (a loopback connection has no range, so it falls back too)
        assert_eq!(range_of_ban(None, &ranges, peer.as_bytes(), now), Some(ip("/ip4/198.51.100.7/tcp/1")));
        assert_eq!(range_of_ban(Some(&addr("/ip4/127.0.0.1/tcp/1")), &ranges, peer.as_bytes(), now), Some(ip("/ip4/198.51.100.7/tcp/1")));
        // 3. never seen: none
        assert_eq!(range_of_ban(None, &ranges, node(8).as_bytes(), now), None);
    }
}
