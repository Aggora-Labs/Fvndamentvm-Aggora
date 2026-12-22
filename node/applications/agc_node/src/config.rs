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
    net::{IpAddr, SocketAddr},
    path::{Path, PathBuf},
    time::Duration,
};

use config::Config;
use serde::{Deserialize, Serialize};
use tari_common::{
    ConfigurationError,
    DefaultConfigLoader,
    SubConfigPath,
    configuration::{
        CommonConfig,
        ConfigList,
        Network,
        StringList,
        bootstrap::wallet_http_service_default_port,
        serializers,
    },
};
use tari_common_types::grpc_authentication::GrpcAuthentication;
use tari_comms::multiaddr::{Multiaddr, Protocol};
use tari_core::base_node::BaseNodeStateMachineConfig;
use tari_p2p::{P2pConfig, PeerSeedsConfig, SocksAuthentication, TransportType, auto_update::AutoUpdateConfig};
use tari_storage::lmdb_store::LMDBConfig;
use url::Url;

#[cfg(feature = "metrics")]
use crate::metrics::MetricsConfig;
use crate::{HttpCacheConfig, grpc_method::GrpcMethod};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ApplicationConfig {
    pub common: CommonConfig,
    /// Story 16.14 (DW-631): parsed so an old config file still loads, and IGNORED: this node starts no updater.
    pub auto_update: AutoUpdateConfig,
    pub base_node: BaseNodeConfig,
    pub peer_seeds: PeerSeedsConfig,
    #[cfg(feature = "metrics")]
    pub metrics: MetricsConfig,
}

impl ApplicationConfig {
    pub fn load_from(cfg: &Config) -> Result<Self, ConfigurationError> {
        let mut config = Self {
            common: CommonConfig::load_from(cfg)?,
            auto_update: AutoUpdateConfig::load_from(cfg)?,
            peer_seeds: PeerSeedsConfig::load_from(cfg)?,
            base_node: BaseNodeConfig::load_from(cfg)?,
            #[cfg(feature = "metrics")]
            metrics: MetricsConfig::load_from(cfg)?,
        };
        config.base_node.validate()?;

        config.base_node.set_base_path(config.common.base_path());
        Ok(config)
    }

    pub fn network(&self) -> Network {
        self.base_node.network
    }
}

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct BaseNodeConfig {
    override_from: Option<String>,
    /// Selected network
    pub network: Network,
    /// Enable the base node GRPC server
    pub grpc_enabled: bool,
    /// GRPC address of base node
    pub grpc_address: Option<Multiaddr>,
    /// GRPC server config - which methods are active and which not, only active when `grpc_enabled = true`.
    pub grpc_server_allow_methods: ConfigList<GrpcMethod>,
    /// GRPC authentication mode
    pub grpc_authentication: GrpcAuthentication,
    /// GRPC tls enabled
    pub grpc_tls_enabled: bool,
    /// Enable the readiness gRPC server
    pub grpc_readiness_enabled: bool,
    /// Enable mining on the base node, overriding other settings regarding mining
    pub mining_enabled: bool,
    /// **Story 6.4 (D-224): keep a pruned record (no proofs) of every block below the rewind floor, and drop the undo journals below it.**
    /// LOCAL POLICY, OFF by default: nothing consensus reads it, and it changes what this node can serve (it answers a request below its floor
    /// `not_found("pruned below F")`), never what is valid. D-18 item 9's archive role is the default until Story 6.4b says otherwise.
    /// **Story 16.27 (D-815 section 5, D-820): the HOME-NODE preset (`c_base_node_b_non_mining_allow_methods.toml`) sets this to `true`; the miner
    /// preset (`..._mining_...`) sets `false`, and a node with no setting at all (a seed, an archive) keeps every block.** A value in the operator's own
    /// config file wins over the preset, either way; nothing refuses to prune and nothing refuses to keep everything.
    #[serde(default)]
    pub prune_proofs: bool,
    /// **Story 4.8 (T3): the byte limit of this node's pending-payment pool.** LOCAL POLICY: nothing a peer or a block can observe, no validity rule reads it. Default
    /// `DEFAULT_MEMPOOL_MAX_BYTES` (2^24 B, 22,339 one-input payments of 751 B; 21,564 at 778 B before Story 24.7a). A measurement of a block at the 1B-wallet rate (23,148 payments) needs a larger pool; a value under
    /// one payment's wire bytes is refused at start-up by name (`validate_mempool_max_bytes`).
    #[serde(default = "default_mempool_max_bytes")]
    pub mempool_max_bytes: u64,
    /// Enable second layer specific grpc methods.
    pub second_layer_grpc_enabled: bool,
    /// A path to the file that stores the base node identity and secret key
    pub identity_file: PathBuf,
    /// Spin up and use a built-in Tor instance. This only works on macos/linux, in a node built with the opt-in `libtor`
    /// feature (off by default and unsupported, D-853). A build without it refuses `true` written by the operator
    /// (`refuse_tor_settings`); the default value is not read there.
    pub use_libtor: bool,
    /// A path to the file that stores the tor hidden service private key, if using the tor transport.
    pub tor_identity_file: PathBuf,
    /// The type of database backend to use
    pub db_type: DatabaseType,
    /// The lmdb config settings
    pub lmdb: LMDBConfig,
    /// The relative path to store persistent data
    pub data_dir: PathBuf,
    /// The relative path to the config directory
    pub config_dir: PathBuf,
    /// The relative path to store the lmbd data
    pub lmdb_path: PathBuf,
    /// The maximum amount of VMs that RandomX will be use
    pub max_randomx_vms: usize,
    /// Bypass range proof verification to speed up validation
    pub bypass_range_proof_verification: bool,
    /// The p2p config settings
    pub p2p: P2pConfig,
    /// If set this node will only sync to the nodes in this set
    pub force_sync_peers: StringList,
    /// If set this node will always try to keep connections open to these nodes
    pub monitored_peers: StringList,
    /// **Story 20.16 (D-834, N-5): the peers this node ALWAYS keeps.** `["<public key hex>::<multiaddr>", ...]`, at most 8. Always dialled and redialled, never
    /// trimmed, never banned (a misbehaving one is logged at ERROR and the operator decides), outside the pool's twelve. `force_sync_peers` is folded in. Empty by
    /// default; see `docs/operations/eclipse-runbook.md`. LOCAL POLICY: nothing a peer or a block can observe.
    #[serde(default)]
    pub pinned_peers: StringList,
    /// **Story 20.16: talk to the pinned peers ALONE.** No outbound to anyone else and no inbound from anyone else. Refused at start-up with no pinned peer.
    /// Off by default (nothing changes with it off).
    #[serde(default)]
    pub connect_only: bool,
    /// Story 2.6t deleted `BlockchainDatabase` and its `BlockchainDatabaseConfig` (the old `storage` table). A `config.toml`
    /// written before then still carries the preset's `[base_node.storage]` table, so the table is accepted and ignored rather
    /// than refused by `deny_unknown_fields` (the Story 2.6r precedent below; D-117 section 3.8). Nothing reads it.
    #[serde(default, skip_serializing, rename = "storage")]
    _legacy_storage: Option<serde::de::IgnoredAny>,
    /// The time interval between status line updates in the CLI
    #[serde(with = "serializers::seconds")]
    pub status_line_interval: Duration,
    /// The buffer size for the publish/subscribe connector channel, connecting comms messages to the domain layer
    pub buffer_size: usize,
    /// Liveness metadata auto ping interval between peers
    #[serde(with = "serializers::seconds")]
    pub metadata_auto_ping_interval: Duration,
    /// The state_machine config settings
    pub state_machine: BaseNodeStateMachineConfig,
    /// Story 2.6r deleted the legacy mempool and its config. A `config.toml` written before then still has the
    /// preset's `[base_node.mempool]` table, so the table is accepted and ignored rather than refused by
    /// `deny_unknown_fields`. Nothing reads it.
    #[serde(default, skip_serializing, rename = "mempool")]
    _legacy_mempool: Option<serde::de::IgnoredAny>,
    /// Obscure GRPC error responses
    pub report_grpc_error: bool,
    /// Story 2.6y deleted the legacy node service and the Tari Pulse service. A `config.toml` or a script written before
    /// then may still set `messaging_request_timeout`, `tari_pulse_enabled`, `tari_pulse_interval` or
    /// `tari_pulse_health_check` (`dual_aux.sh` did), so the keys are accepted and ignored rather than refused by
    /// `deny_unknown_fields` (the Story 2.6r precedent above). Nothing reads them.
    #[serde(default, skip_serializing, rename = "messaging_request_timeout")]
    _legacy_messaging_request_timeout: Option<serde::de::IgnoredAny>,
    #[serde(default, skip_serializing, rename = "tari_pulse_enabled")]
    _legacy_tari_pulse_enabled: Option<serde::de::IgnoredAny>,
    #[serde(default, skip_serializing, rename = "tari_pulse_interval")]
    _legacy_tari_pulse_interval: Option<serde::de::IgnoredAny>,
    #[serde(default, skip_serializing, rename = "tari_pulse_health_check")]
    _legacy_tari_pulse_health_check: Option<serde::de::IgnoredAny>,
    /// Wallet HTTP service configuration
    pub http_wallet_query_service: WalletHttpServiceConfig,
    /// AGC note model (Story 2.6c): the miner's coinbase `pk`, 32 bytes of hex, a canonical field element. A miner chooses
    /// exactly this and `agc_miner_tag_field`; the node derives the coinbase amount itself. Unused while the note model is off
    /// (every network, until Story 2.6h).
    #[serde(default)]
    pub agc_miner_pk: Option<String>,
    /// The coinbase note's 32-byte tag field, hex; all zero if left out.
    #[serde(default)]
    pub agc_miner_tag_field: Option<String>,
    /// **Story 19.14 (D-834, D-912 Q4): the merge-mining JSON-RPC port P2Pool polls** (`merge_mining_rpc.rs`). `None` (the default): nothing listens and
    /// nothing is built. A loopback address is honoured as given; any other only with [`Self::merge_mining_rpc_allow_non_loopback`], and the node then
    /// warns that the port has no authentication. Serving policy, never consensus.
    #[serde(default)]
    pub merge_mining_rpc_listen_address: Option<SocketAddr>,
    /// Story 19.14 (D-912 Q4): the non-default flag a bind beyond loopback needs. `false` by default.
    #[serde(default)]
    pub merge_mining_rpc_allow_non_loopback: bool,
    /// **Story 19.14 (D-858): the file of one-time coinbase keys the merge-mining port pays**, `HEIGHT PK_HEX TAG_HEX` a line (`agc-wallet coinbase-keys`
    /// writes it). Required when the port is on: the NODE names the payee; P2Pool's `address` never does. A relative path is under the base path
    /// (`set_base_path`), as `data_dir` is. The file is read once, at start-up: a new file needs a restart.
    #[serde(default)]
    pub merge_mining_coinbase_keys: Option<PathBuf>,
    /// Story 19.14 (D-858 item 3): when set, a `merge_mining_get_aux_block` whose label (P2Pool's `address`) is not exactly this is refused. An EMPTY
    /// value means not set (as `agc_miner_pk`'s does).
    #[serde(default)]
    pub merge_mining_expected_label: Option<String>,
    /// Story 19.14 (D-858 item 3): accept an EMPTY label (P2Pool's dropped-address case). `false` by default.
    #[serde(default)]
    pub merge_mining_allow_empty_label: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct WalletHttpServiceConfig {
    /// Port that the local wallet query service will listen on.
    pub port: u16,
    #[serde(default)]
    pub listen_ip: Option<IpAddr>,
    /// The external address of the wallet query service.
    /// This must be accessible (if set) from the internet to let other peers connect to that.
    /// Story 2.6y: nothing reads it any more. Its only reader was the base-node wallet RPC (`t/bnwallet/1`), which told peers
    /// this URL; that service is deleted. The key stays so an existing `config.toml` that sets it still loads.
    pub external_address: Option<Url>,
    /// Configuration for setting Cache-Control headers on wallet HTTP responses.
    #[serde(default)]
    pub http_cache: HttpCacheConfig,
}

/// Story 12.6: the HTTP read server binds loopback unless the operator names another address (`0.0.0.0` is an explicit opt-in).
pub fn http_listen_ip(cfg: &WalletHttpServiceConfig) -> IpAddr {
    cfg.listen_ip.unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST))
}

impl Default for WalletHttpServiceConfig {
    fn default() -> Self {
        let port = wallet_http_service_default_port(Network::get_current());
        Self {
            port,
            listen_ip: None,
            external_address: Some(
                Url::parse(format!("http://127.0.0.1:{port}").as_str()).expect("This should be a valid URL"),
            ),
            http_cache: Default::default(),
        }
    }
}

/// Story 22.18 (D-853): the research note every Tor refusal points to (a path from the repository root).
pub const TOR_NOTE: &str = "docs/research/tor-research-note.md";

/// **Story 22.18 (D-853, finding L20): a build without Tor refuses a Tor setting at start instead of ignoring it.** Local start-up policy.
///
/// - `p2p.transport.tcp.tor_socks_address` and `tor_socks_auth` are read by nothing in any build, so they are refused in every build.
/// - `tor_built` is the `libtor` cargo feature, off by default. Without it Tor is not offered: a transport that runs a hidden service
///   (`tor`, `tor_tcp`, `tcp_tor`), `use_libtor = true`, any `p2p.transport.tor.*` key, `tor_identity_file` and `--libtor-data-dir` are
///   refused, and so is an onion entry in `p2p.public_addresses` on the `tcp` transport (the identity load drops an onion3 one without a word).
///   `use_libtor = false` says what such a build does anyway and is accepted.
///
/// A build WITH the feature is unsupported and is only refused the two dead keys: it still ignores Tor keys on a `tcp` transport.
///
/// `cfg` is the loaded configuration: it tells a key the operator wrote from a default (`use_libtor` is `true` by default).
pub fn refuse_tor_settings(
    cfg: &Config,
    config: &BaseNodeConfig,
    libtor_data_dir_given: bool,
    tor_built: bool,
) -> Result<(), ConfigurationError> {
    let refuse = |setting: &str, why: &str| {
        Err(ConfigurationError::new(
            setting,
            None,
            format!(
                "refused at start: {why}. Plain TCP (`base_node.p2p.transport.type = \"tcp\"`) is the only supported transport and it gives no IP \
                 privacy. Remove the setting. If this node ran over Tor before, move its identity files aside first, or its onion address can \
                 be tied to its IP; see {TOR_NOTE} (D-853)"
            ),
        ))
    };
    let transport = &config.p2p.transport;
    let dead = "nothing reads this setting, so the node would run as if it were not there and show its real address";
    if transport.tcp.tor_socks_address.is_some() {
        return refuse("base_node.p2p.transport.tcp.tor_socks_address", dead);
    }
    if !matches!(transport.tcp.tor_socks_auth, SocksAuthentication::None) {
        return refuse("base_node.p2p.transport.tcp.tor_socks_auth", dead);
    }
    if tor_built {
        return Ok(());
    }
    let absent = "this agc_node was built without Tor (the `libtor` cargo feature is off by default)";
    if transport.is_tor() {
        return refuse("base_node.p2p.transport.type", absent);
    }
    // The key as the operator wrote it, in the network's own section first (it wins over `[base_node]`).
    let written = |key: &str| {
        let network = config.override_from.as_ref().map(|n| format!("{n}.base_node.{key}"));
        network
            .into_iter()
            .chain(std::iter::once(format!("base_node.{key}")))
            .find_map(|k| cfg.get::<config::Value>(&k).ok())
    };
    if written("use_libtor").is_some_and(|v| v.into_bool().unwrap_or(true)) {
        return refuse("base_node.use_libtor", absent);
    }
    if written("p2p.transport.tor").is_some() {
        return refuse("base_node.p2p.transport.tor", absent);
    }
    if written("tor_identity_file").is_some() {
        return refuse("base_node.tor_identity_file", absent);
    }
    if libtor_data_dir_given {
        return refuse("--libtor-data-dir", absent);
    }
    let onion = |a: &Multiaddr| a.iter().any(|p| matches!(p, Protocol::Onion(..) | Protocol::Onion3(_)));
    if transport.transport_type == TransportType::Tcp && config.p2p.public_addresses.iter().any(onion) {
        return refuse("base_node.p2p.public_addresses", "the `tcp` transport does not serve an onion address, so the node would not be hidden");
    }
    Ok(())
}

/// Story 4.8 (T3): `base_node.mempool_max_bytes` when the file says nothing: the pool every node had before, `DEFAULT_MEMPOOL_MAX_BYTES`.
pub fn default_mempool_max_bytes() -> u64 {
    // 2^24: the constant is a u128 that fits a u64 by construction (`the_pool_key_defaults_to_the_constant` asserts it).
    u64::try_from(tari_core::validation::payment::DEFAULT_MEMPOOL_MAX_BYTES).unwrap_or(u64::MAX)
}

/// **Story 4.8 (T3): `base_node.mempool_max_bytes`, judged once at start-up.** A pool that cannot hold one payment keeps nothing and every payment is silently evicted, so
/// a value below one payment's wire bytes is refused by name rather than started.
pub fn validate_mempool_max_bytes(n: u64) -> Result<u128, String> {
    let one = tari_core::validation::payment::PAIR_WIRE_LEN as u64;
    if n < one {
        return Err(format!(
            "base_node.mempool_max_bytes = {n} is below one payment ({one} bytes): the pool could hold nothing; leave it unset for the default ({} bytes)",
            default_mempool_max_bytes()
        ));
    }
    Ok(u128::from(n))
}

/// Story 4.8 (T3): the pool limit as the status line says it.
pub fn pool_limit_field(n: u64) -> String {
    format!("{n} B ({} payments)", n / tari_core::validation::payment::PAIR_WIRE_LEN as u64)
}

/// **Story 16.27: the one start-up line that says whether this node prunes, and the setting that changes it.** Printed once, at start-up.
pub fn prune_choice_line(prune_proofs: bool) -> String {
    if prune_proofs {
        "Pruning: this node PRUNES proofs below its rewind floor (prune_proofs = true) and answers a request for an older block \"pruned below F\". \
         To keep every block instead, set `prune_proofs = false` under [base_node] in the config file."
            .to_string()
    } else {
        "Pruning: this node KEEPS every block (prune_proofs = false). To prune proofs below the rewind floor and save disk, set `prune_proofs = true` \
         under [base_node] in the config file, or start with --prune-proofs."
            .to_string()
    }
}

impl Default for BaseNodeConfig {
    fn default() -> Self {
        let mut p2p = P2pConfig {
            datastore_path: PathBuf::from("peer_db/base_node"),
            ..Default::default()
        };
        // Story 18.16 (D-828, AGC-25): AGC does not need Tor and does not forward other nodes' messages, so both are OFF by default. Tari's own
        // default transport is `tcp_tor` (a hidden service on start-up). Story 22.18 (D-853): only a node built with the opt-in `libtor` feature
        // accepts a Tor transport at all.
        // Forwarding is off in `DhtConfig`'s own default too; it is written here so this default does not depend on that one.
        p2p.transport.transport_type = TransportType::Tcp;
        p2p.dht.enable_forwarding = false;
        // Story 20.17 (D-834, AGC-09 N-6, E11): AGC does not broadcast a Join of its own (`P2pConfig`'s own default is true), carries no
        // stranger's Join on, and answers no Discovery; each is written here so this default does not depend on `DhtConfig`'s.
        p2p.dht.auto_join = false;
        p2p.dht.propagate_joins = false;
        p2p.dht.answer_discovery = false;
        Self {
            override_from: None,
            network: Network::default(),
            grpc_enabled: true,
            grpc_address: None,
            grpc_server_allow_methods: vec![GrpcMethod::GetVersion].into(),
            grpc_authentication: GrpcAuthentication::default(),
            grpc_tls_enabled: false,
            grpc_readiness_enabled: true,
            mining_enabled: false,
            prune_proofs: false,
            mempool_max_bytes: default_mempool_max_bytes(),
            second_layer_grpc_enabled: false,
            identity_file: PathBuf::from("config/base_node_id.json"),
            use_libtor: true,
            tor_identity_file: PathBuf::from("config/base_node_tor_id.json"),
            p2p,
            db_type: DatabaseType::Lmdb,
            lmdb: Default::default(),
            data_dir: PathBuf::from("data/base_node"),
            config_dir: PathBuf::from("config/base_node"),
            lmdb_path: PathBuf::from("db"),
            max_randomx_vms: 5,
            bypass_range_proof_verification: false,
            force_sync_peers: StringList::default(),
            monitored_peers: StringList::default(),
            pinned_peers: StringList::default(),
            connect_only: false,
            _legacy_storage: None,
            status_line_interval: Duration::from_secs(5),
            buffer_size: 1_500,
            metadata_auto_ping_interval: Duration::from_secs(30),
            state_machine: Default::default(),
            _legacy_mempool: None,
            report_grpc_error: false,
            _legacy_messaging_request_timeout: None,
            _legacy_tari_pulse_enabled: None,
            _legacy_tari_pulse_interval: None,
            _legacy_tari_pulse_health_check: None,
            http_wallet_query_service: Default::default(),
            agc_miner_pk: None,
            agc_miner_tag_field: None,
            merge_mining_rpc_listen_address: None,
            merge_mining_rpc_allow_non_loopback: false,
            merge_mining_coinbase_keys: None,
            merge_mining_expected_label: None,
            merge_mining_allow_empty_label: false,
        }
    }
}

impl SubConfigPath for BaseNodeConfig {
    fn main_key_prefix() -> &'static str {
        "base_node"
    }
}

/// The fewest RandomX VM slots the verifier works with (Story 12.18, V12.2-6). With one slot and the tip's seed pinned there is no spare slot to
/// keep another seed, so a never-seen seed is admitted (and charged) to build a VM that is gone when the engine looks again, and is charged a second time.
pub const MIN_RANDOMX_VMS: usize = 2;

impl BaseNodeConfig {
    /// Refuses a configuration the node must not start with. Called when the configuration is read and again before the factory is built.
    /// A large `max_randomx_vms` is accepted: slots are filled on demand, never reserved.
    pub fn validate(&self) -> Result<(), ConfigurationError> {
        if self.max_randomx_vms < MIN_RANDOMX_VMS {
            return Err(ConfigurationError::new(
                "base_node.max_randomx_vms",
                Some(self.max_randomx_vms.to_string()),
                format!("must be at least {MIN_RANDOMX_VMS}: with one slot the tip's seed is pinned and every new seed is built and charged twice"),
            ));
        }
        Ok(())
    }

    /// The coinbase `(pk, tag_field)` every AGC block template carries, from configuration (Story 2.6c). `Ok(None)` if neither
    /// `agc_miner_pk` nor `agc_miner_tag_field` is configured (a node that does not mine); an error, by name, for a value of the
    /// wrong shape, and `MinerConfigError::Missing` for a `agc_miner_tag_field` with no `agc_miner_pk` (a half-configured miner is
    /// a mistake, not a node that does not mine).
    ///
    /// ⚠️ **Nothing calls this at startup yet** (the note model is off on every network and `agc_node` builds no template until
    /// Story 2.6d wires it): a bad key is refused **when this is called**, which the cutover must do when the configuration is
    /// read, so that it is not found when the first template is built. Until then only the tests below call it.
    pub fn agc_miner(
        &self,
    ) -> Result<Option<tari_core::agc_service::AgcMinerConfig>, tari_core::agc_service::MinerConfigError> {
        // An empty or whitespace-only value is "not set", exactly as `None` (the preset's sample line is `""`).
        let set = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
        match (set(&self.agc_miner_pk), set(&self.agc_miner_tag_field)) {
            (None, None) => Ok(None),
            (None, Some(_)) => Err(tari_core::agc_service::MinerConfigError::Missing),
            (Some(pk), tag) => tari_core::agc_service::AgcMinerConfig::from_hex(Some(&pk), tag.as_deref()).map(Some),
        }
    }

    pub fn set_base_path<P: AsRef<Path>>(&mut self, base_path: P) {
        if !self.identity_file.is_absolute() {
            self.identity_file = base_path.as_ref().join(self.identity_file.as_path());
        }
        if !self.tor_identity_file.is_absolute() {
            self.tor_identity_file = base_path.as_ref().join(self.tor_identity_file.as_path());
        }
        if !self.data_dir.is_absolute() {
            self.data_dir = base_path.as_ref().join(self.data_dir.as_path());
        }
        if !self.config_dir.is_absolute() {
            self.config_dir = base_path.as_ref().join(self.config_dir.as_path());
        }
        if !self.lmdb_path.is_absolute() {
            self.lmdb_path = self.data_dir.join(self.lmdb_path.as_path());
        }
        // Story 19.14: a relative key file is under the base path, as the data directory is (never the process's working directory).
        if let Some(keys) = self.merge_mining_coinbase_keys.as_mut() {
            if !keys.is_absolute() {
                *keys = base_path.as_ref().join(keys.as_path());
            }
        }
        self.p2p.set_base_path(base_path);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatabaseType {
    Lmdb,
}

#[cfg(test)]
mod agc_miner_tests {
    use super::BaseNodeConfig;

    #[test]
    fn no_configured_miner_key_is_no_miner_and_a_good_one_is_read() {
        let mut config = BaseNodeConfig::default();
        assert!(config.agc_miner().unwrap().is_none(), "not configured: this node does not mine");
        config.agc_miner_pk = Some(format!("{:0>64}", "07"));
        let miner = config.agc_miner().unwrap().expect("configured");
        assert_eq!(miner.coinbase().pk[31], 7);
        assert_eq!(miner.coinbase().tag_field, [0u8; 32], "no tag field configured: all zero");
    }

    #[test]
    fn an_empty_or_blank_value_is_unset_like_none() {
        let mut config = BaseNodeConfig::default();
        for blank in ["", "   ", "\t"] {
            config.agc_miner_pk = Some(blank.to_string());
            config.agc_miner_tag_field = Some(blank.to_string());
            assert!(config.agc_miner().unwrap().is_none(), "{blank:?}");
        }
        config.agc_miner_pk = Some(format!("{:0>64}", "07"));
        config.agc_miner_tag_field = Some(String::new());
        assert_eq!(config.agc_miner().unwrap().unwrap().coinbase().tag_field, [0u8; 32], "a blank tag field is unset");
    }

    #[test]
    fn a_miner_key_of_the_wrong_shape_is_refused_by_name_when_agc_miner_is_called() {
        let mut config = BaseNodeConfig::default();
        config.agc_miner_pk = Some("07".to_string());
        assert!(config.agc_miner().is_err(), "a 1-byte pk");
        config.agc_miner_pk = Some("ff".repeat(32));
        assert!(config.agc_miner().is_err(), "a pk at or above the field modulus");
        config.agc_miner_pk = Some(format!("{:0>64}", "07"));
        config.agc_miner_tag_field = Some("00".repeat(31));
        assert!(config.agc_miner().is_err(), "a 31-byte tag field");
        // A tag field with no pk is a half-configured miner, named as such.
        config.agc_miner_pk = None;
        config.agc_miner_tag_field = Some("00".repeat(32));
        assert_eq!(config.agc_miner(), Err(tari_core::agc_service::MinerConfigError::Missing));
    }
}

#[cfg(test)]
mod legacy_table_tests {
    use config::{Config, File, FileFormat};
    use tari_common::DefaultConfigLoader;

    use super::BaseNodeConfig;

    /// Story 2.6r deleted the legacy mempool and its config. A `config.toml` written by `--init` before then still
    /// carries the preset's `[base_node.mempool]` table: it must still load, and its keys are ignored.
    #[test]
    fn a_config_written_before_story_2_6r_with_a_mempool_table_still_loads() {
        let toml = "[base_node]\nnetwork = \"localnet\"\n\n[base_node.mempool]\n\
                    unconfirmed_pool.storage_capacity = 40_000\nreorg_pool.expiry_height = 5\n";
        let cfg = Config::builder()
            .add_source(File::from_str(toml, FileFormat::Toml))
            .build()
            .unwrap();
        BaseNodeConfig::load_from(&cfg).expect("a stale [base_node.mempool] table is ignored, not refused");

        let empty = Config::builder()
            .add_source(File::from_str("[base_node]\n\n[base_node.mempool]\n", FileFormat::Toml))
            .build()
            .unwrap();
        BaseNodeConfig::load_from(&empty).expect("an empty [base_node.mempool] table is ignored, not refused");
    }

    /// Story 2.6y deleted the Tari Pulse service and the legacy node service. A script or `config.toml` that still sets their
    /// four keys (`dual_aux.sh` did) must still load; the values are ignored.
    #[test]
    fn the_four_keys_story_2_6y_retired_are_still_accepted_and_ignored() {
        let toml = "[base_node]\nnetwork = \"localnet\"\nmessaging_request_timeout = 60\ntari_pulse_enabled = false\n\
                    tari_pulse_interval = 120\ntari_pulse_health_check = 600\n";
        let cfg = Config::builder().add_source(File::from_str(toml, FileFormat::Toml)).build().unwrap();
        BaseNodeConfig::load_from(&cfg).expect("the retired keys are ignored, not refused");
    }

    /// Story 2.6t deleted `BlockchainDatabaseConfig`. A `config.toml` written before then still carries the preset's
    /// `[base_node.storage]` table (and `--init` wrote it): it must still load, and its keys are ignored.
    #[test]
    fn a_config_written_before_story_2_6t_with_a_storage_table_still_loads() {
        let toml = "[base_node]\nnetwork = \"localnet\"\n\n[base_node.storage]\npruning_horizon = 0\n\
                    pruning_interval = 50\n";
        let cfg = Config::builder().add_source(File::from_str(toml, FileFormat::Toml)).build().unwrap();
        BaseNodeConfig::load_from(&cfg).expect("a stale [base_node.storage] table is ignored, not refused");
    }

    /// The compatibility field accepts the old table and nothing else: an unknown key is still refused.
    #[test]
    fn an_unknown_base_node_key_is_still_refused() {
        let cfg = Config::builder()
            .add_source(File::from_str("[base_node]\nno_such_key = 1\n", FileFormat::Toml))
            .build()
            .unwrap();
        assert!(BaseNodeConfig::load_from(&cfg).is_err());
    }
}

#[cfg(test)]
mod story_12_6_tests {
    use super::*;

    #[test]
    fn the_default_http_bind_is_loopback() {
        let cfg = WalletHttpServiceConfig::default();
        assert_eq!(http_listen_ip(&cfg), "127.0.0.1".parse::<IpAddr>().unwrap());
        let wide = WalletHttpServiceConfig { listen_ip: Some("0.0.0.0".parse().unwrap()), ..cfg };
        assert_eq!(http_listen_ip(&wide), "0.0.0.0".parse::<IpAddr>().unwrap(), "an explicit opt-in is honoured");
    }
}

#[cfg(test)]
mod max_randomx_vms_tests {
    use config::{Config, File, FileFormat};

    use super::{ApplicationConfig, BaseNodeConfig};

    fn load(vms: Option<&str>) -> Result<ApplicationConfig, tari_common::ConfigurationError> {
        let toml = match vms {
            Some(v) => format!("[base_node]\nnetwork = \"localnet\"\nmax_randomx_vms = {v}\n"),
            None => "[base_node]\nnetwork = \"localnet\"\n".to_string(),
        };
        ApplicationConfig::load_from(&Config::builder().add_source(File::from_str(&toml, FileFormat::Toml)).build().unwrap())
    }

    #[test]
    fn max_randomx_vms_below_two_is_refused_by_name_and_two_and_above_start() {
        for bad in ["0", "1"] {
            let e = load(Some(bad)).expect_err(bad);
            assert!(e.to_string().contains("max_randomx_vms"), "{bad}: the message names the key: {e}");
        }
        for ok in ["2", "5", "1000000"] {
            assert_eq!(load(Some(ok)).expect(ok).base_node.max_randomx_vms, ok.parse::<usize>().unwrap());
        }
        assert_eq!(load(None).unwrap().base_node.max_randomx_vms, 5, "the default is unchanged");
    }

    #[test]
    fn max_randomx_vms_validate_refuses_a_hand_built_config_too() {
        let mut c = BaseNodeConfig::default();
        assert!(c.validate().is_ok());
        c.max_randomx_vms = 1;
        assert!(c.validate().is_err());
    }
}

/// **Story 16.27 (D-815 section 5, D-820): the home-node preset prunes by default, the miner preset keeps every block, an operator's own value wins
/// either way, and the choice is one start-up line.**
#[cfg(test)]
mod story_16_27_tests {
    use config::{Config, File, FileFormat};
    use tari_common::{configuration::utils::get_default_config, DefaultConfigLoader};

    use super::{prune_choice_line, BaseNodeConfig};

    /// The preset as `--init` writes it (every part concatenated), read as the node reads it.
    fn preset(mining: bool, operator_tail: &str) -> BaseNodeConfig {
        let text = format!("{}\n{operator_tail}", get_default_config(mining).join("\n"));
        let cfg = Config::builder().add_source(File::from_str(&text, FileFormat::Toml)).build().unwrap();
        BaseNodeConfig::load_from(&cfg).expect("the preset loads")
    }

    #[test]
    fn the_home_node_preset_prunes_and_the_miner_preset_keeps_every_block() {
        assert!(preset(false, "").prune_proofs, "the home-node (non-mining) preset prunes by default");
        assert!(!preset(true, "").prune_proofs, "the miner preset keeps every block");
        assert!(!BaseNodeConfig::default().prune_proofs, "a node with no preset (a seed, an archive) keeps every block");
    }

    #[test]
    fn an_operators_value_overrides_the_preset_either_way() {
        // The config crate takes a later source over an earlier one: the operator's file is read after the preset's text.
        let load = |mining: bool, value: &str| {
            let preset_text = get_default_config(mining).join("\n");
            let cfg = Config::builder()
                .add_source(File::from_str(&preset_text, FileFormat::Toml))
                .add_source(File::from_str(&format!("[base_node]\nprune_proofs = {value}\n"), FileFormat::Toml))
                .build()
                .unwrap();
            BaseNodeConfig::load_from(&cfg).unwrap().prune_proofs
        };
        assert!(!load(false, "false"), "a home node may keep every block");
        assert!(load(true, "true"), "a miner may prune");
    }

    #[test]
    fn the_startup_line_names_the_choice_and_the_setting_that_changes_it() {
        let on = prune_choice_line(true);
        assert!(on.contains("PRUNES") && on.contains("prune_proofs = false"), "{on}");
        let off = prune_choice_line(false);
        assert!(off.contains("KEEPS every block") && off.contains("prune_proofs = true") && off.contains("--prune-proofs"), "{off}");
        assert!(!on.contains('\n') && !off.contains('\n'), "one line");
    }
}

/// **Story 4.8 (T3): the payment pool's byte limit is a node-local key; its default is the constant, and a value under one payment is refused by name.**
#[cfg(test)]
mod story_4_8_pool_key_tests {
    use config::{Config, File, FileFormat};

    use super::{default_mempool_max_bytes, pool_limit_field, validate_mempool_max_bytes, BaseNodeConfig};
    use tari_common::DefaultConfigLoader;
    use tari_core::validation::payment::{DEFAULT_MEMPOOL_MAX_BYTES, PAIR_WIRE_LEN};

    fn load(text: &str) -> BaseNodeConfig {
        let cfg = Config::builder().add_source(File::from_str(text, FileFormat::Toml)).build().unwrap();
        BaseNodeConfig::load_from(&cfg).expect("loads")
    }

    #[test]
    fn the_pool_key_defaults_to_the_constant() {
        assert_eq!(u128::from(default_mempool_max_bytes()), DEFAULT_MEMPOOL_MAX_BYTES);
        assert_eq!(u128::from(BaseNodeConfig::default().mempool_max_bytes), DEFAULT_MEMPOOL_MAX_BYTES);
        assert_eq!(u128::from(load("[base_node]\n").mempool_max_bytes), DEFAULT_MEMPOOL_MAX_BYTES, "a file that says nothing keeps the default");
    }

    #[test]
    fn the_pool_key_is_read_from_the_file_and_reported() {
        let c = load("[base_node]\nmempool_max_bytes = 40000000\n");
        assert_eq!(c.mempool_max_bytes, 40_000_000);
        assert_eq!(validate_mempool_max_bytes(c.mempool_max_bytes).unwrap(), 40_000_000);
        let said = pool_limit_field(c.mempool_max_bytes);
        assert!(said.starts_with("40000000 B"), "the status line states the limit: {said}");
        assert!(pool_limit_field(default_mempool_max_bytes()).contains("22339 payments"), "{}", pool_limit_field(default_mempool_max_bytes()));
    }

    #[test]
    fn a_pool_under_one_payment_is_refused_by_name() {
        assert!(validate_mempool_max_bytes(PAIR_WIRE_LEN as u64).is_ok(), "exactly one payment is allowed");
        let e = validate_mempool_max_bytes(PAIR_WIRE_LEN as u64 - 1).unwrap_err();
        assert!(e.contains("mempool_max_bytes") && e.contains("below one payment"), "{e}");
        assert!(validate_mempool_max_bytes(0).is_err());
    }
}

/// **Story 22.18 (D-853, L20): Tor is out of the default build, and a build without it never silently ignores a Tor setting.**
#[cfg(test)]
mod story_22_18_tor_tests {
    use config::{Config, File, FileFormat};
    use tari_common::{configuration::utils::get_default_config, DefaultConfigLoader};

    use super::{refuse_tor_settings, BaseNodeConfig, TOR_NOTE};

    /// The refusal for a configuration file, if any, in a build with (`tor_built`) or without the `libtor` feature.
    fn judge(text: &str, libtor_data_dir: bool, tor_built: bool) -> Option<String> {
        let cfg = Config::builder().add_source(File::from_str(text, FileFormat::Toml)).build().unwrap();
        let config = BaseNodeConfig::load_from(&cfg).expect(text);
        refuse_tor_settings(&cfg, &config, libtor_data_dir, tor_built).err().map(|e| e.to_string())
    }

    fn assert_refused(text: &str, libtor_data_dir: bool, tor_built: bool, setting: &str) {
        let e = judge(text, libtor_data_dir, tor_built).unwrap_or_else(|| panic!("not refused (libtor {tor_built}): {text}"));
        assert!(e.contains(setting), "names the setting `{setting}`: {e}");
        assert!(e.contains(TOR_NOTE) && e.contains("only supported transport") && e.contains("no IP privacy"), "{e}");
    }

    #[test]
    fn story_22_18_the_dead_tor_socks_settings_are_refused_in_every_build() {
        for tor_built in [false, true] {
            let address = "[base_node.p2p.transport]\ntcp.tor_socks_address = \"/ip4/127.0.0.1/tcp/9050\"\n";
            assert_refused(address, false, tor_built, "tcp.tor_socks_address");
            let auth = "[base_node.p2p.transport]\ntcp.tor_socks_auth = { username_password = { username = \"u\", password = \"p\" } }\n";
            assert_refused(auth, false, tor_built, "tcp.tor_socks_auth");
            assert_eq!(judge("[base_node.p2p.transport]\ntcp.tor_socks_auth = \"none\"\n", false, tor_built), None);
        }
    }

    #[test]
    fn story_22_18_a_build_without_tor_refuses_every_tor_transport() {
        for t in ["tor", "tor_tcp", "tcp_tor"] {
            let text = format!("[base_node.p2p.transport]\ntype = \"{t}\"\n");
            assert_refused(&text, false, false, "base_node.p2p.transport.type");
            assert_eq!(judge(&text, false, true), None, "{t}: a build with the feature still takes it");
        }
        assert_eq!(judge("[base_node.p2p.transport]\ntype = \"tcp\"\n", false, false), None);
        assert_eq!(judge("[base_node]\n", false, false), None, "a file that says nothing starts");
    }

    #[test]
    fn story_22_18_a_build_without_tor_refuses_the_settings_it_would_ignore() {
        let cases = [
            ("[base_node]\nuse_libtor = true\n", "base_node.use_libtor"),
            ("[base_node.p2p.transport]\ntor.control_address = \"/ip4/127.0.0.1/tcp/9051\"\n", "base_node.p2p.transport.tor"),
            ("[base_node.p2p.transport.tor]\nproxy_bypass_for_outbound_tcp = false\n", "base_node.p2p.transport.tor"),
            ("[base_node]\ntor_identity_file = \"config/tor.json\"\n", "base_node.tor_identity_file"),
        ];
        for (text, setting) in cases {
            assert_refused(text, false, false, setting);
            assert_eq!(judge(text, false, true), None, "{text}: a build with the feature takes it");
        }
        assert_refused("[base_node]\n", true, false, "--libtor-data-dir");
        assert_eq!(judge("[base_node]\n", true, true), None);
        // The ten-node scripts pass this: it says what a build without Tor does anyway.
        assert_eq!(judge("[base_node]\nuse_libtor = false\n", false, false), None);
        // A `-p` override arrives as a string.
        assert_refused("[base_node]\nuse_libtor = \"true\"\n", false, false, "base_node.use_libtor");
        assert_eq!(judge("[base_node]\nuse_libtor = \"false\"\n", false, false), None);
    }

    #[test]
    fn story_22_18_an_onion_public_address_on_tcp_is_refused_without_tor() {
        let onion = "[base_node.p2p]\npublic_addresses = [\"/onion3/vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd:1234\"]\n";
        assert_refused(onion, false, false, "base_node.p2p.public_addresses");
        assert_eq!(judge(onion, false, true), None);
        let legacy = "[base_node.p2p]\npublic_addresses = [\"/onion/aaimaq4ygg2iegci:80\"]\n";
        assert_refused(legacy, false, false, "base_node.p2p.public_addresses");
        assert_eq!(judge("[base_node.p2p]\npublic_addresses = [\"/ip4/203.0.113.1/tcp/18189\"]\n", false, false), None);
    }

    #[test]
    fn story_22_18_a_setting_in_the_networks_own_section_is_seen() {
        let text = "[base_node]\noverride_from = \"localnet\"\n[localnet.base_node]\nuse_libtor = true\n";
        assert_refused(text, false, false, "base_node.use_libtor");
        // Both sections set: the network's own value decides, in both directions.
        let both = |base: bool, network: bool| {
            format!("[base_node]\noverride_from = \"localnet\"\nuse_libtor = {base}\n[localnet.base_node]\nuse_libtor = {network}\n")
        };
        assert_refused(&both(false, true), false, false, "base_node.use_libtor");
        assert_eq!(judge(&both(true, false), false, false), None);
    }

    #[test]
    fn story_22_18_the_generic_transports_are_not_refused() {
        // `socks5` and `memory` are not Tor settings (DW-1407 holds the `socks5`-to-Tor case).
        for t in ["socks5", "memory"] {
            assert_eq!(judge(&format!("[base_node.p2p.transport]\ntype = \"{t}\"\n"), false, false), None, "{t}");
        }
    }

    #[test]
    fn story_22_18_the_shipped_presets_start_in_a_build_without_tor() {
        for mining in [false, true] {
            let preset = get_default_config(mining).join("\n");
            for network in ["mainnet", "testnet", "localnet", "esmeralda", "nextnet", "stagenet", "igor"] {
                let cfg = Config::builder()
                    .add_source(File::from_str(&preset, FileFormat::Toml))
                    .set_override("base_node.override_from", network)
                    .unwrap()
                    .build()
                    .unwrap();
                let config = BaseNodeConfig::load_from(&cfg).expect(network);
                refuse_tor_settings(&cfg, &config, false, false).unwrap_or_else(|e| panic!("mining {mining}, {network}: {e}"));
            }
        }
    }

    #[test]
    fn story_22_18_libtor_is_not_a_default_feature_and_the_node_refuses_before_it_makes_an_identity() {
        let manifest = include_str!("../Cargo.toml");
        let default = manifest.lines().find(|l| l.starts_with("default = ")).expect("the default feature list");
        assert_eq!(default, "default = []", "D-853: Tor is opt-in");
        assert!(manifest.contains("\nlibtor = [\"tari_libtor\"]\n"), "D-853: the feature is kept, not deleted");
        // Comment lines are dropped, so a commented-out call does not count.
        let main: String = include_str!("main.rs").lines().filter(|l| !l.trim_start().starts_with("//")).collect::<Vec<_>>().join("\n");
        let call = "agc_node::config::refuse_tor_settings(&cfg, &config.base_node, cli.libtor_data_dir.is_some(), cfg!(feature = \"libtor\"))";
        let refusal = main.find(call).expect("main.rs no longer refuses the Tor settings with these arguments");
        // Unconditional: a statement of `main_inner`'s own body (four spaces), after a finished statement. A `#[cfg]` above the call or
        // an `if` around it would keep the text and skip the check.
        let before = &main[..refusal];
        let before = before.strip_suffix("\n    ").expect("the refusal is nested in another block, or does not start its line");
        assert!(before.trim_end().ends_with(';'), "something stands between the previous statement and the refusal");
        let statement = &main[refusal..refusal + main[refusal..].find(';').expect("the end of the statement")];
        assert!(statement.ends_with('?'), "the refusal must stop the start: {statement}");
        assert!(refusal < main.find("setup_node_identity(\n").expect("the identity call moved"), "refused before an identity is written");
        assert!(include_str!("../../../../docs/research/tor-research-note.md").contains("D-853"), "{TOR_NOTE}");
    }
}
