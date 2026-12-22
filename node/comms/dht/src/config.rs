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

use std::{path::Path, time::Duration};

use serde::{Deserialize, Serialize};
use tari_common::configuration::serializers;
use tari_common_sqlite::connection::DbConnectionUrl;
use tari_comms::{net_address::MultiaddrRangeList, peer_manager::NodeId, peer_validator::PeerValidatorConfig};

use crate::{actor::OffenceSeverity, network_discovery::NetworkDiscoveryConfig, version::DhtProtocolVersion};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DhtConfig {
    /// The major protocol version to use. Default: DhtProtocolVersion::latest()
    pub protocol_version: DhtProtocolVersion,
    /// The `DbConnectionUrl` for the Dht database. Default: `dht.sqlite` under the data directory (set by the p2p
    /// config; `DhtConfig::default()` itself uses `:memory:`). `:memory:` is accepted only with a single connection
    /// and is lost on restart.
    pub database_url: DbConnectionUrl,
    /// The number of peers to connect to as part of the managed peer pool.
    /// Default: 8
    pub num_neighbouring_nodes: usize,
    /// Additional number of random peers to include in the managed peer pool.
    /// The total managed pool size is `num_neighbouring_nodes + num_random_nodes`.
    /// Default: 4
    pub num_random_nodes: usize,
    /// Connections above the configured number of pool peers will be removed
    /// (default: false)
    pub minimize_connections: bool,
    /// Send to this many peers when using the broadcast strategy
    /// Default: 8
    pub broadcast_factor: usize,
    /// Send to this many peers when using the propagate strategy
    /// Default: 4
    pub propagation_factor: usize,
    /// The target capacity of the message hash cache. The cache is trimmed every max(capacity / 10, 100) new entries.
    /// Each signed entry is kept until its message expires plus 10 min of clock slack, but at least 3 h 10 min and at
    /// most 24 h after its last hit; an unsigned entry is kept for 3 h 10 min after its last hit. A trim removes
    /// entries past that point down to this size. If the cache is still above a ceiling of 10 x capacity, the
    /// least recently hit entries are removed down to the ceiling, unsigned ones first, even if unexpired; a
    /// message evicted that way can be accepted again. The cache holds at most about 10 x capacity + max(capacity
    /// / 10, 100) entries. Default: 50,000
    pub dedup_cache_capacity: usize,
    /// The periodic trim interval for items in the message hash cache. This is a fallback; the cache is also trimmed
    /// as it grows, with the same rules (see `dedup_cache_capacity`).
    /// Default: 12 x 60 x 60s (12 hours)
    #[serde(with = "serializers::seconds")]
    pub dedup_cache_trim_interval: Duration,
    /// The number of occurrences of a message is allowed to pass through the DHT pipeline before being
    /// deduped/discarded
    /// Default: 1
    pub dedup_allowed_message_occurrences: usize,
    /// The duration to wait for a peer discovery to complete before giving up.
    /// Default: 2 minutes
    #[serde(with = "serializers::seconds")]
    pub discovery_request_timeout: Duration,
    /// Set to true to automatically broadcast a join message when ready, otherwise false. Default: false
    pub auto_join: bool,
    /// The minimum time between sending a Join message to the network. Joins are only sent when the node establishes
    /// enough connections to the network as determined by comms ConnectivityManager. If a join was sent and then state
    /// change happens again after this period, another join will be sent.
    /// Default: 10 minutes
    #[serde(with = "serializers::seconds")]
    pub join_cooldown_interval: Duration,
    /// Story 20.17 (D-834, AGC-09 E11): propagate a Join message that was not addressed to this node to peers closer to
    /// the joiner. AGC never needs it (a node learns peers from `get_peers`, from its seeds and from the connections it
    /// holds), and a stranger could use it to make an honest node carry its messages. The Join is still read, validated
    /// and stored under its source's quota; it is just not sent on. Local node policy, never consensus.
    /// Default: false
    pub propagate_joins: bool,
    /// Story 20.17 (D-834, AGC-09 E11): process a Discovery message that a peer sends this node, and answer it. The
    /// answer is a message sent to the address the sender chose, so a stranger could make the node dial it; AGC sends
    /// no Discovery of its own on any path it uses. When false the message is dropped before it is decoded: no row is
    /// stored and nothing is sent. Local node policy, never consensus.
    /// Default: false
    pub answer_discovery: bool,
    pub connectivity: DhtConnectivityConfig,
    /// Network discovery config
    pub network_discovery: NetworkDiscoveryConfig,
    /// Length of time to ban a peer if the peer misbehaves at the DHT-level.
    /// Default: 2 hrs
    #[serde(with = "serializers::seconds")]
    pub ban_duration: Duration,
    /// Length of time to ban a peer for a "short" duration.
    /// Default: 10 mins
    #[serde(with = "serializers::seconds")]
    pub ban_duration_short: Duration,
    /// The maximum number of messages over `flood_ban_timespan` to allow before banning the peer (for
    /// `ban_duration_short`). The DHT keeps the times of up to this many messages plus one per peer.
    /// Default: 1000 messages
    pub flood_ban_max_msg_count: usize,
    /// The timespan over which to calculate the max message rate.
    /// `flood_ban_max_msg_count / flood_ban_timespan (as seconds) = avg. messages per second over the timespan`
    /// Default: 60 seconds
    #[serde(with = "serializers::seconds")]
    pub flood_ban_timespan: Duration,
    /// Once a peer has been marked as offline, wait at least this length of time before reconsidering them.
    /// In a situation where a node is not well-connected and many nodes are locally marked as offline, we can retry
    /// peers that were previously tried.
    /// Default: 24 hours
    #[serde(with = "serializers::seconds")]
    pub offline_peer_cooldown: Duration,
    /// The maximum number of peer claims accepted by this node. Only peer sync sends more than one claim.
    /// Default: 5
    pub max_permitted_peer_claims: usize,
    /// Configuration for peer validation
    /// See [PeerValidatorConfig]
    pub peer_validator_config: PeerValidatorConfig,
    /// Addresses that should never be dialed (default value = []). This can be a specific address or an IPv4/TCP
    /// range. Example: When used in conjunction with `allow_test_addresses = true` (but it could be any other
    /// range)   `excluded_dial_addresses = ["/ip4/127.*.0:49.*/tcp/*", "/ip4/127.*.101:255.*/tcp/*"]`
    ///                or
    ///   `excluded_dial_addresses = ["/ip4/127.0:0.1/tcp/122", "/ip4/127.0:0.1/tcp/1000:2000"]`
    pub excluded_dial_addresses: MultiaddrRangeList,
    /// Enables the DHT to forward messages to other nodes in the network - communication nodes only
    /// Default: false
    pub enable_forwarding: bool,
    /// Story 18.9 (D-828): sources the steady outbound pool does not count against
    /// `connectivity.max_pool_peers_per_address_group`, as CIDR strings (loopback is always uncounted). Set it to the
    /// same list as the connection manager's `listener_per_ip_exempt_cidrs` (Story 18.7). An entry that does not parse
    /// is ignored with a warning.
    /// Default: empty
    pub pool_group_exempt_cidrs: Vec<String>,
    /// Story 20.15a (D-834): the peers that served this node before its last stop (at most four), dialled FIRST when the
    /// connectivity actor starts, before the pool is filled from the peer table. Never read from a configuration file
    /// (the node loads it from its own `agc_anchors.dat`); a peer unknown to the peer table or banned is skipped
    /// without a dial, and one on a failing address costs one failed dial.
    /// Default: empty
    #[serde(skip)]
    pub anchor_peers: Vec<NodeId>,
}

impl DhtConfig {
    /// Default testnet configuration
    pub fn default_testnet() -> Self {
        Default::default()
    }

    /// Default mainnet configuration
    pub fn default_mainnet() -> Self {
        Default::default()
    }

    /// Default local test configuration
    pub fn default_local_test() -> Self {
        Self {
            database_url: DbConnectionUrl::Memory,
            auto_join: false,
            network_discovery: NetworkDiscoveryConfig {
                // If a test requires the peer probe they should explicitly enable it
                enabled: false,
                initial_peer_sync_delay: None,
                ..Default::default()
            },
            peer_validator_config: PeerValidatorConfig {
                allow_test_addresses: true,
                ..Default::default()
            },
            excluded_dial_addresses: vec![].into(),
            enable_forwarding: true,
            ..Default::default()
        }
    }

    /// Sets relative paths to use a common base path
    pub fn set_base_path<P: AsRef<Path>>(&mut self, base_path: P) {
        self.database_url.set_base_path(base_path);
    }

    /// Returns a ban duration from the given severity
    pub fn ban_duration_from_severity(&self, severity: OffenceSeverity) -> Duration {
        match severity {
            OffenceSeverity::Low | OffenceSeverity::Medium => self.ban_duration_short,
            OffenceSeverity::High => self.ban_duration,
        }
    }
}

impl Default for DhtConfig {
    fn default() -> Self {
        // NB: please remember to update field comments to reflect these defaults
        Self {
            protocol_version: DhtProtocolVersion::latest(),
            num_neighbouring_nodes: 6,
            num_random_nodes: 6,
            minimize_connections: false,
            propagation_factor: 20,
            broadcast_factor: 8,
            dedup_cache_capacity: 50_000,
            dedup_cache_trim_interval: Duration::from_secs(12 * 60 * 60), // 12 hours
            dedup_allowed_message_occurrences: 1,
            database_url: DbConnectionUrl::Memory,
            discovery_request_timeout: Duration::from_secs(2 * 60),
            connectivity: DhtConnectivityConfig::default(),
            auto_join: false,
            join_cooldown_interval: Duration::from_secs(10 * 60),
            propagate_joins: false,
            answer_discovery: false,
            network_discovery: Default::default(),
            ban_duration: Duration::from_secs(2 * 60 * 60),
            ban_duration_short: Duration::from_secs(10 * 60),
            flood_ban_max_msg_count: 1000,
            flood_ban_timespan: Duration::from_secs(60),
            max_permitted_peer_claims: 5,
            offline_peer_cooldown: Duration::from_secs(24 * 60 * 60),
            peer_validator_config: Default::default(),
            excluded_dial_addresses: vec![].into(),
            enable_forwarding: false,
            pool_group_exempt_cidrs: vec![],
            anchor_peers: vec![],
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DhtConnectivityConfig {
    /// The interval to update the peer pool, if necessary.
    /// Default: 2 minutes
    #[serde(with = "serializers::seconds")]
    pub update_interval: Duration,
    /// The interval to change the random pool peers.
    /// Default: 2 hours
    #[serde(with = "serializers::seconds")]
    pub random_pool_refresh_interval: Duration,
    /// Length of cooldown when high connection failure rates are encountered. Default: 45s
    #[serde(with = "serializers::seconds")]
    pub high_failure_rate_cooldown: Duration,
    /// The minimum desired ratio of TCPv4 to Tor connections. TCPv4 addresses have some significant cost to create,
    /// making sybil attacks costly. This setting does not guarantee this ratio is maintained.
    /// Currently, it only emits a warning if the ratio is below this setting.
    /// Default: 0.1 (10%)
    pub minimum_desired_tcpv4_node_ratio: f32,
    /// This is the percentage of nodes that we want to churn per refresh cycle
    /// This percentage of nodes will be randomly chosen and disconnected, and then replaced by new nodes,
    pub churn_rate: usize,
    /// Story 18.9 (D-828, AGC-09): the most peers one IPv4 /16 or IPv6 /32 may hold in the steady outbound pool
    /// (pending dials included), so one hosting provider cannot surround the node. Story 20.3: before a dial a peer is
    /// counted in the range of every IP address the dialer would try; once connected, in the range of the address that
    /// was reached, which for a DNS name is the one it resolved to at dial time. DNS names that a proxy resolved (the
    /// node never learns the address and does not look it up) are one group with this same cap. Loopback, the
    /// `pool_group_exempt_cidrs` and the allow list are not counted. The pool stays short rather than break the cap.
    /// 0 removes the cap. Local node policy, never consensus. `[ESTIMATE]`.
    /// Default: 3, a quarter of the default pool of 12: the pool still fills from a network with four /16s, and a
    /// provider holding the whole of one /16 takes at most 3 of 12 slots.
    pub max_pool_peers_per_address_group: usize,
    /// Story 20.3 (D-834): the most peers with onion addresses in the steady outbound pool, all onion addresses being
    /// one group: an onion address says nothing about who runs it. Counted like the cap above: before a dial, every
    /// peer the dialer would try on an onion address; once connected, only a peer reached over onion. Not applied
    /// on a node that can only dial onion addresses (transport type `tor`), where it would only keep the pool
    /// short. 0 removes the cap. `[ESTIMATE]`.
    /// Default: 2
    pub max_pool_onion_peers: usize,
    /// Story 20.15b (D-834): fill the outbound pool from the tried and new tables (`tari_comms::peer_manager::address_tables`),
    /// mostly from tried and by address range, and run a feeler dial at `feeler_interval`, instead of drawing at random from
    /// every row of the peer database. The AGC node turns this on at start-up (`bootstrap.rs`); the library default is off,
    /// which is the draw it always had. Local node policy, never consensus.
    /// Default: false
    #[serde(default)]
    pub tried_new_tables: bool,
    /// Story 20.15b: how long between feeler dials (one at a time, to a row of the new table; an answered one moves the row to
    /// tried). A feeler is never part of the pool. Only with `tried_new_tables`. `[ESTIMATE]`.
    /// Default: 2 minutes (Bitcoin's average feeler interval)
    #[serde(with = "serializers::seconds", default = "default_feeler_interval")]
    pub feeler_interval: Duration,
}

fn default_feeler_interval() -> Duration {
    Duration::from_secs(2 * 60)
}

impl Default for DhtConnectivityConfig {
    fn default() -> Self {
        Self {
            update_interval: Duration::from_secs(2 * 60),
            random_pool_refresh_interval: Duration::from_secs(2 * 60 * 60),
            high_failure_rate_cooldown: Duration::from_secs(45),
            minimum_desired_tcpv4_node_ratio: 0.1,
            churn_rate: 10,
            max_pool_peers_per_address_group: 3,
            max_pool_onion_peers: 2,
            tried_new_tables: false,
            feeler_interval: default_feeler_interval(),
        }
    }
}
