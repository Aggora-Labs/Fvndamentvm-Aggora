//  Copyright 2022. The Tari Project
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
    path::{Path, PathBuf},
    str::FromStr,
    time::Duration,
};

use serde::{Deserialize, Serialize};
use tari_common::{
    SubConfigPath,
    configuration::{
        DnsNameServerList,
        MultiaddrList,
        StringList,
        deserialize_dns_name_server_list,
        serializers,
        utils::serialize_string,
    },
};
use tari_common_sqlite::connection::DbConnectionUrl;
use tari_comms::multiaddr::Multiaddr;
use tari_comms_dht::DhtConfig;

use crate::transport::TransportConfig;

/// Peer seed configuration
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PeerSeedsConfig {
    pub override_from: Option<String>,
    /// Custom specified peer seed nodes
    #[serde(default)]
    pub peer_seeds: StringList,
    /// DNS seeds hosts. The DNS TXT records are queried from these hosts and the resulting peers added to the comms
    /// peer list.
    #[serde(default)]
    pub dns_seeds: StringList,
    /// DNS name servers to use for DNS seeds, in order of preference. The default is three public validating
    /// resolvers over DNS-over-TLS. The system resolver is not in the default list (Story 20.27a): it is usually a
    /// plain-DNS path that anyone on it can read and alter. An operator may name `system` or any other server.
    #[serde(
        default,
        deserialize_with = "deserialize_dns_name_server_list",
        serialize_with = "serialize_string"
    )]
    pub dns_seed_name_servers: DnsNameServerList,
    /// All DNS seed records must pass DNSSEC validation. Name servers that return records which cannot be proven
    /// authentic are treated as failed, and no seed peers are taken from them.
    /// Default: true (Story 20.27a). Turning it off is logged as a warning at start.
    #[serde(default = "default_dns_seeds_use_dnssec")]
    pub dns_seeds_use_dnssec: bool,
}

fn default_dns_seeds_use_dnssec() -> bool {
    true
}

impl Default for PeerSeedsConfig {
    fn default() -> Self {
        Self {
            override_from: None,
            peer_seeds: StringList::default(),
            // Story 2.1: Tari's default pointed here at its own `seeds.<network>.tari.com` DNS
            // records -- exactly the "seed-node configuration" the story's Network identity task
            // calls out as AGC's own to set, so an AGC node never dials Tari's seed
            // infrastructure by accident. AGC has no seed infrastructure of its own yet at
            // genesis (Q-C1, Q-C2 are still open), so the honest default is empty, not a
            // fabricated seed domain nobody operates. Real seed hosts and
            // DNS domains are a `toolchain/pins.env`/config-preset decision for whoever stands
            // up AGC's launch infrastructure, tracked in the same place as Q-C2.
            dns_seeds: StringList::default(),
            dns_seed_name_servers: DnsNameServerList::from_str(
                "1.1.1.1:853/cloudflare-dns.com, 8.8.8.8:853/dns.google, 9.9.9.9:853/dns.quad9.net",
            )
            .expect("string is valid"),
            dns_seeds_use_dnssec: default_dns_seeds_use_dnssec(),
        }
    }
}

impl SubConfigPath for PeerSeedsConfig {
    fn main_key_prefix() -> &'static str {
        "p2p.seeds"
    }
}

/// Configuration for a comms node
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct P2pConfig {
    /// Internal field used for configuration.
    pub override_from: Option<String>,
    /// The public address advertised to other peers by this node. If not set it will be set automatically depending on
    /// the transport type. The TCP transport is not able to determine the users public IP, so this will need to be
    /// manually set.
    pub public_addresses: MultiaddrList,
    /// Transport configuration
    pub transport: TransportConfig,
    /// Path to the SQLite data files.
    pub datastore_path: PathBuf,
    /// Name to use for the peer database
    pub peer_database_name: String,
    /// The maximum number of concurrent Inbound tasks allowed before back-pressure is applied to peers
    pub max_concurrent_inbound_tasks: usize,
    /// The maximum number of concurrent outbound tasks allowed before back-pressure is applied to outbound messaging
    /// queue
    pub max_concurrent_outbound_tasks: usize,
    /// Configuration for DHT
    pub dht: DhtConfig,
    /// Set to true to allow peers to provide test addresses (loopback, memory etc.). If set to false, memory
    /// addresses, loopback, local-link (i.e addresses used in local tests) will not be accepted from peers. This
    /// should always be false for non-test nodes.
    pub allow_test_addresses: bool,
    /// The maximum number of liveness sessions allowed for the connection listener.
    /// Liveness sessions can be used by third party tooling to determine node liveness.
    /// A value of 0 will disallow any liveness sessions. The limit applies to the node as a whole (all listeners) and
    /// is capped at half of the inbound handshake slots (50 by default), since each session holds a slot while open.
    /// The node's own self-check does not need a session.
    pub listener_liveness_max_sessions: usize,
    /// If Some, enables periodic socket-level liveness checks
    #[serde(with = "serializers::optional_seconds")]
    pub listener_self_liveness_check_interval: Option<Duration>,
    /// CIDR for addresses allowed to enter into liveness check mode on the listener.
    pub listener_liveness_allowlist_cidrs: StringList,
    /// The longest the unauthenticated stages of an inbound connection may take in total: the wire byte, noise and
    /// the identity exchange. Connections that take longer are closed. Peer database work and the multiplexer upgrade
    /// are not counted. Must be greater than zero.
    /// Default: 15 seconds
    #[serde(with = "serializers::seconds")]
    pub listener_handshake_timeout: Duration,
    /// The maximum number of inbound handshakes in flight at once from a single source (an IPv4 address or an IPv6
    /// /64). Further connections from that source are closed until one completes. Loopback sources, including Tor
    /// inbound forwarded over loopback, are exempt. If a remote Tor forwarder or proxy delivers inbound connections,
    /// add its address to `listener_per_ip_exempt_cidrs`. Because loopback is always exempt, a clearnet node behind a
    /// proxy on the same host that forwards over loopback (nginx or haproxy stream, socat) gets no per-source
    /// protection. Behind docker's userland-proxy (or any SNAT, NAT64 or Teredo translator) all peers appear to come
    /// from one non-loopback address (for docker, the bridge gateway, e.g. 172.17.0.1) and share its limits; add that
    /// address to `listener_per_ip_exempt_cidrs`. Prefer forwarding that preserves the source address. Must be greater
    /// than zero.
    /// Default: 4
    pub listener_max_handshakes_per_ip: usize,
    /// The maximum number of inbound connections, established and in-handshake combined. Inbound connections over
    /// this limit are closed before any handshake. Outbound connections are not counted. The auxiliary TCP listener
    /// has its own count and is neither counted against nor refused by this limit on the main listener (and vice
    /// versa). Must be greater than zero.
    /// Default: 500
    pub max_inbound_connections: usize,
    /// The maximum number of inbound connections, established and in-handshake combined, from a single source (an
    /// IPv4 address or an IPv6 /64), counted per listener. Same exemptions as `listener_max_handshakes_per_ip`. Many
    /// hosts can share one egress address (VPN, Tor exit, CGNAT, SNAT), and one of them can hold all of that
    /// address's slots and lock the others out; `listener_per_ip_exempt_cidrs` is the escape hatch for proxies and
    /// SNAT you control. Loopback sources are always exempt (see `listener_max_handshakes_per_ip`). Must be greater
    /// than zero.
    /// Default: 32
    pub max_inbound_connections_per_ip: usize,
    /// CIDRs exempt from the per-source inbound limits (`listener_max_handshakes_per_ip` and
    /// `max_inbound_connections_per_ip`), in addition to loopback, which is always exempt. Every connection forwarded
    /// by a remote Tor forwarder, proxy or SNAT appears to come from its address, so add that address here.
    /// IPv4-mapped IPv6 CIDRs are treated as their IPv4 form. Story 20.18: an exempt source also has no /24 or /48 cap
    /// (twice `max_inbound_connections_per_ip`), no handshake rate (32 at once, then one per 2 s, fixed) and no reaper
    /// share.
    /// Default: empty
    pub listener_per_ip_exempt_cidrs: StringList,
    /// Story 20.28 (D-834): this node sits behind a Tor daemon on the same host, which connects from loopback. When true, inbound
    /// connections from loopback are counted in ONE small group (8 connections, 2 handshakes, 8 RPC sessions, the onion pool
    /// group) instead of being exempt from every address limit. Only for a non-default build or a node put behind Tor by hand
    /// (`docs/research/tor-research-note.md`). Do NOT set it where other peers connect over loopback (the ten-node test network): they would
    /// share the group.
    /// Default: false (loopback stays exempt)
    #[serde(default)]
    pub tor_forwarder_loopback: bool,
    /// The address to bind on using the TCP transport _in addition to_ the primary transport. This is typically useful
    /// for direct comms between a wallet and base node. If this is set to None, no listener will be bound.
    /// Default: None
    pub auxiliary_tcp_listener_address: Option<Multiaddr>,
    /// The global maximum allowed RPC sessions.
    /// Default: 100
    pub rpc_max_simultaneous_sessions: usize,
    /// The maximum allowed RPC sessions per peer.
    /// Default: 10
    pub rpc_max_sessions_per_peer: usize,
    /// If true, and the maximum per peer RPC sessions is reached, the RPC server will close an old session and replace
    /// it with a new session. If false, the RPC server will reject the new session and preserve the older session.
    /// (default value = true).
    pub cull_oldest_peer_rpc_connection_on_full: bool,
    /// Story 18.7 (EA-3, D-828). How many of `rpc_max_simultaneous_sessions` only priority peers may take: a peer this
    /// node dialled (read from the connection's direction) or a peer in the node's proven ledger (Story 20.5: a block
    /// it delivered was applied; the standing expires; few per IPv4 /16 or IPv6 /32 hold it at once). An inbound stranger is refused once fewer than this many slots would stay free, so free node
    /// ids cannot take every peer-RPC session and block and payment relay keep running. Never counted per node id.
    /// Node-local policy, not consensus. Default: 30 (of 100; a node serves about 8 outbound peers and a handful of
    /// proven ones, so 30 leaves room for each of them to hold a session and open a second for pieces).
    /// 0 disables the reservation. A value not below `rpc_max_simultaneous_sessions` is clamped at server build so one
    /// general slot always remains (a warning is logged once).
    pub rpc_reserved_sessions: usize,
    /// Story 18.7 (EA-3, D-828). The most sessions inbound strangers may hold from one source address (an IPv4
    /// address, or an IPv6 /64), whatever node ids they use (ids are free; the cap is NEVER per id). Loopback (every
    /// node of the private ten-node network is on 127.0.0.1) and `listener_per_ip_exempt_cidrs` are not counted,
    /// the rule of the listener's own per-address limits. Priority peers are not counted. 0 disables the cap.
    /// Default: 8 (one honest node uses one session per poll target plus one for pieces, so a household or a
    /// carrier-grade NAT of a few honest nodes fits). One IPv4 /16 or IPv6 /32 also holds at most a quarter of the general
    /// slots (17 of 70), so filling them takes five networks; nine addresses of one network did it before (DW-1769).
    pub rpc_max_sessions_per_address: usize,
    /// How long an RPC session may sit without receiving a request before the server closes it and reclaims its slot
    /// in `rpc_max_simultaneous_sessions`. Time spent servicing a request does not count towards this. A peer that
    /// disappears without closing its substream would otherwise hold its session forever.
    /// Story 18.7: cut from 10 minutes to 60 seconds. AGC's own poll reuses one session per peer and speaks on it every
    /// `POLL_INTERVAL` (2 s), so a live session is never idle for anywhere near this long; only a peer that went
    /// away without closing its substream, or one holding a slot for nothing, loses it. A client that finds its
    /// session closed opens a new one.
    /// Default: 60 seconds
    #[serde(with = "serializers::seconds")]
    pub rpc_idle_session_timeout: Duration,
    /// The longest deadline the RPC server will honour from a client. The deadline bounds a single
    /// service call and the gap between two messages of a streaming response, and arrives on the
    /// wire as an unbounded number of seconds, so without a ceiling a peer can switch off those
    /// timeouts entirely. Requests asking for more are clamped to this, not rejected; a request
    /// that then runs past it gets a `Timeout` status. Raise it if peers legitimately need a longer
    /// `rpc_deadline` than this allows. Values below the 1s minimum client deadline are floored at
    /// it, so a misconfigured zero cannot stop the node serving.
    /// Default: 10 minutes
    #[serde(with = "serializers::seconds")]
    pub rpc_maximum_client_deadline: Duration,
    /// The maximum time a seed peer connection is allowed to stay open before being forcibly closed.
    /// Default: 15 minutes
    #[serde(with = "serializers::seconds")]
    pub max_seed_peer_age: Duration,
    /// Enable proactive (recovery) dialing in the comms connectivity manager. The DHT peer pool owns the
    /// steady-state connection count; the proactive dialer only exists to get this node back off the floor when
    /// the pool cannot recover unaided (cold start, total isolation). Setting this to false is the kill switch
    /// for that subsystem.
    /// Default: true
    pub proactive_dialing_enabled: bool,
    /// The outbound node connection count below which the proactive dialer is allowed to run (inbound connections
    /// are not counted). A *floor*, not a target - it
    /// must stay strictly below the DHT peer pool size (`dht.num_neighbouring_nodes + dht.num_random_nodes`) or
    /// the dialer becomes a second steady-state connection-count controller fighting the pool on the same tick.
    /// `P2pInitializer` clamps it below the pool size and warns if this is set into conflict.
    /// Default: 8
    pub proactive_dialing_floor: usize,
    /// Once more than this many inbound connections are open, the connection reaper closes inbound connections until
    /// the count is back at this limit: write-stalled ones first, then those of the sources holding the most (Story
    /// 20.18), then idle ones, oldest first. Inbound connections are not counted towards the
    /// outbound reaping threshold, so remote peers cannot evict the connections this node chose.
    /// Default: 400
    pub reaper_inbound_soft_limit: usize,
    /// The most peers with addresses kept in the peer database. Above this, peers that have never been reached on any
    /// address are removed, oldest first. Seed peers, peers with a configured address and banned peers are kept.
    /// Peers without any address (mostly rows that only record a handshake ban) are capped separately at a fifth of
    /// this, soonest-ending ban removed first.
    /// Default: 50,000
    pub max_peer_rows: usize,
    /// The most addresses taken from any one network group (IPv4 /16, IPv6 /32, an onion or DNS name) when selecting
    /// peers to dial, so that one operator cannot fill the list. 0 disables the cap.
    /// Default: 4
    pub max_candidates_per_netgroup: usize,
}

impl Default for P2pConfig {
    fn default() -> Self {
        Self {
            override_from: None,
            public_addresses: MultiaddrList::default(),
            transport: Default::default(),
            datastore_path: PathBuf::from("peer_db"),
            peer_database_name: "peers".to_string(),
            max_concurrent_inbound_tasks: 100,
            max_concurrent_outbound_tasks: 100,
            dht: DhtConfig {
                database_url: DbConnectionUrl::file("dht.sqlite"),
                auto_join: true,
                ..Default::default()
            },
            allow_test_addresses: false,
            listener_liveness_max_sessions: 0,
            listener_self_liveness_check_interval: None,
            listener_liveness_allowlist_cidrs: StringList::default(),
            listener_handshake_timeout: Duration::from_secs(15),
            listener_max_handshakes_per_ip: 4,
            max_inbound_connections: tari_comms::connection_manager::DEFAULT_MAX_INBOUND_CONNECTIONS,
            max_inbound_connections_per_ip: 32,
            listener_per_ip_exempt_cidrs: StringList::default(),
            tor_forwarder_loopback: false,
            auxiliary_tcp_listener_address: None,
            rpc_max_simultaneous_sessions: 100,
            rpc_max_sessions_per_peer: 10,
            cull_oldest_peer_rpc_connection_on_full: true,
            rpc_reserved_sessions: 30,
            rpc_max_sessions_per_address: 8,
            rpc_idle_session_timeout: Duration::from_secs(60),
            rpc_maximum_client_deadline: Duration::from_secs(10 * 60),
            max_seed_peer_age: Duration::from_secs(15 * 60),
            proactive_dialing_enabled: true,
            proactive_dialing_floor: 8,
            reaper_inbound_soft_limit: tari_comms::connectivity::DEFAULT_REAPER_INBOUND_SOFT_LIMIT,
            max_peer_rows: 50_000,
            max_candidates_per_netgroup: 4,
        }
    }
}

impl SubConfigPath for P2pConfig {
    fn main_key_prefix() -> &'static str {
        "p2p"
    }
}

impl P2pConfig {
    /// Sets relative paths to use a common base path
    pub fn set_base_path<P: AsRef<Path>>(&mut self, base_path: P) {
        if !self.datastore_path.is_absolute() {
            self.datastore_path = base_path.as_ref().join(self.datastore_path.as_path());
        }
        self.dht.set_base_path(base_path)
    }
}

#[cfg(test)]
mod test {
    use std::{str::FromStr, time::Duration};

    use tari_common::DnsNameServer;

    use crate::PeerSeedsConfig;

    /// Story 18.7 (D-828): the session-pool defaults are pinned; a change here is a deliberate policy change.
    #[test]
    fn rpc_session_pool_defaults_are_pinned() {
        let c = crate::P2pConfig::default();
        assert_eq!(c.rpc_reserved_sessions, 30);
        assert_eq!(c.rpc_max_sessions_per_address, 8);
        assert_eq!(c.rpc_idle_session_timeout, Duration::from_secs(60));
        assert!(c.rpc_reserved_sessions < c.rpc_max_simultaneous_sessions);
    }

    #[test]
    fn default_dns_seed_name_servers_test() {
        let dns_seed_name_servers = PeerSeedsConfig::default().dns_seed_name_servers;
        assert_eq!(dns_seed_name_servers.into_vec(), vec![
            DnsNameServer::from_str("1.1.1.1:853/cloudflare-dns.com").unwrap(),
            DnsNameServer::from_str("8.8.8.8:853/dns.google").unwrap(),
            DnsNameServer::from_str("9.9.9.9:853/dns.quad9.net").unwrap()
        ]);
    }

    #[test]
    fn story_20_27a_default_config_has_dnssec_on_and_no_system_resolver() {
        use tari_common::DefaultConfigLoader;

        let preset = include_str!("../../../common/config/presets/b_peer_seeds.toml");
        let from_preset = config::Config::builder()
            .add_source(config::File::from_str(preset, config::FileFormat::Toml))
            .build()
            .unwrap();
        for c in [
            PeerSeedsConfig::default(),
            toml::from_str::<PeerSeedsConfig>("").unwrap(),
            <PeerSeedsConfig as DefaultConfigLoader>::load_from(&from_preset).unwrap(),
        ] {
            assert!(c.dns_seeds_use_dnssec);
            assert!(c.dns_seeds.is_empty(), "no seed is named");
            assert!(!c.dns_seed_name_servers.into_vec().contains(&DnsNameServer::System));
        }

        // the commented defaults of the preset say what the code does
        assert!(preset.contains("(default: dns_seeds_use_dnssec = true)"));
        assert!(preset.contains("\n#dns_seeds_use_dnssec = true\n"));
        assert!(!preset.contains("\"system\","));

        // an operator may still turn it off and name any list
        let c = toml::from_str::<PeerSeedsConfig>("dns_seeds_use_dnssec = false\ndns_seed_name_servers = \"system\"")
            .unwrap();
        assert!(!c.dns_seeds_use_dnssec);
        assert_eq!(c.dns_seed_name_servers.into_vec(), vec![DnsNameServer::System]);
    }

    #[test]
    fn it_deserializes_from_toml() {
        // No empty fields, no omitted fields
        let config_str = r#"
            dns_seeds = ["seeds.esmeralda.tari.com"]
            peer_seeds = ["20605a28047938f851e3d0cd3f0ff771b2fb23036f0ab8eaa57947dccc834d15::/onion3/e4dsii6vc5f7frao23syonalgikd5kcd7fddrdjhab6bdo3cu47n3kyd:18141"]
            dns_seed_name_servers = ["1.1.1.1:853/cloudflare-dns.com"]
            dns_seeds_use_dnssec = false
         "#;
        let config = toml::from_str::<PeerSeedsConfig>(config_str).unwrap();
        assert_eq!(config.dns_seeds.into_vec(), vec!["seeds.esmeralda.tari.com"]);
        assert_eq!(config.peer_seeds.into_vec(), vec![
            "20605a28047938f851e3d0cd3f0ff771b2fb23036f0ab8eaa57947dccc834d15::/onion3/\
             e4dsii6vc5f7frao23syonalgikd5kcd7fddrdjhab6bdo3cu47n3kyd:18141"
        ]);
        assert_eq!(
            config.dns_seed_name_servers.to_string(),
            "1.1.1.1:853/cloudflare-dns.com".to_string()
        );
        assert!(!config.dns_seeds_use_dnssec);

        // 'dns_seeds_name_server' parse error handled
        let config_str = r#"
            dns_seeds = ["seeds.esmeralda.tari.com"]
            peer_seeds = ["20605a28047938f851e3d0cd3f0ff771b2fb23036f0ab8eaa57947dccc834d15::/onion3/e4dsii6vc5f7frao23syonalgikd5kcd7fddrdjhab6bdo3cu47n3kyd:18141"]
            dns_seed_name_servers = "111"
            #dns_seeds_use_dnssec = false
         "#;
        match toml::from_str::<PeerSeedsConfig>(config_str) {
            Ok(_) => panic!("Should fail"),
            Err(e) => assert_eq!(
                e.to_string(),
                "invalid socket address syntax for key `dns_seed_name_servers` at line 4 column 37"
            ),
        }

        // Empty config list fields
        let config_str = r#"
            dns_seeds = []
            peer_seeds = []
            dns_seed_name_servers = ["system", "1.1.1.1:853/cloudflare-dns.com"]
            dns_seeds_use_dnssec = false
         "#;
        let config = toml::from_str::<PeerSeedsConfig>(config_str).unwrap();
        assert_eq!(config.dns_seeds.into_vec(), Vec::<String>::new());
        assert_eq!(config.peer_seeds.into_vec(), Vec::<String>::new());
        assert_eq!(config.dns_seed_name_servers.into_vec(), vec![
            DnsNameServer::from_str("system").unwrap(),
            DnsNameServer::from_str("1.1.1.1:853/cloudflare-dns.com").unwrap(),
        ]);
        assert!(!config.dns_seeds_use_dnssec);

        // Omitted config fields
        let config_str = r#"
            #dns_seeds = []
            #peer_seeds = []
            #dns_seed_name_servers = []
            #dns_seeds_use_dnssec = false
         "#;
        let config = toml::from_str::<PeerSeedsConfig>(config_str).unwrap();
        assert_eq!(config.dns_seeds.into_vec(), Vec::<String>::new());
        assert_eq!(config.peer_seeds.into_vec(), Vec::<String>::new());
        assert_eq!(config.dns_seed_name_servers.into_vec(), vec![]);
        assert!(config.dns_seeds_use_dnssec);

        // System
        let config_str = r#"
            #dns_seeds = []
            #peer_seeds = []
            dns_seed_name_servers = "system"
            #dns_seeds_use_dnssec = false
         "#;
        let config = toml::from_str::<PeerSeedsConfig>(config_str).unwrap();
        assert_eq!(config.dns_seed_name_servers.into_vec(), vec![
            DnsNameServer::from_str("system").unwrap(),
        ]);
    }
}
