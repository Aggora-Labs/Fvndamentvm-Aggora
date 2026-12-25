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

use std::{cmp, str::FromStr, sync::Arc};

use log::*;
use minotari_app_utilities::{identity_management, identity_management::load_from_json};
use tari_common::{
    exit_codes::{ExitCode, ExitError},
};
use tari_comms::{
    NodeIdentity,
    UnspawnedCommsNode,
    multiaddr::{Error as MultiaddrError, Multiaddr},
    peer_manager::{NodeId, Peer},
    protocol::rpc::RpcServer,
    tor::TorIdentity,
};
use tari_comms_dht::Dht;
use tari_core::{
    base_node::state_machine_service::initializer::BaseNodeStateMachineInitializer,
    chain_storage::chain_model_driver::ChainModelHandle,
    proof_of_work::randomx_factory::RandomXFactory,
};
use tari_p2p::{
    P2pConfig,
    TransportType,
    comms_connector::pubsub_connector,
    initialization,
    initialization::P2pInitializer,
    peer_seeds::SeedPeer,
    services::{
        liveness::{LivenessInitializer, config::LivenessConfig},
        monitor_peers::MonitorPeersInitializer,
    },
};
use tari_service_framework::{ServiceHandles, StackBuilder};
use tari_shutdown::ShutdownSignal;

use crate::{
    ApplicationConfig,
    HttpCacheConfig,
    config::WalletHttpServiceConfig,
    http::create_base_node_wallet_http_server,
};

const LOG_TARGET: &str = "c::bn::initialization";
/// The minimum buffer size for the base node pubsub_connector channel
const BASE_NODE_BUFFER_MIN_SIZE: usize = 30;

pub struct BaseNodeBootstrapper<'a> {
    pub app_config: &'a ApplicationConfig,
    pub node_identity: Arc<NodeIdentity>,
    /// Story 2.6n: the AGC chain model's driver.
    pub chain_model: ChainModelHandle,
    pub randomx_factory: RandomXFactory,
    pub interrupt_signal: ShutdownSignal,
}

impl BaseNodeBootstrapper<'_> {
    #[allow(clippy::too_many_lines)]
    pub async fn bootstrap(self) -> Result<ServiceHandles, ExitError> {
        let mut base_node_config = self.app_config.base_node.clone();
        let mut p2p_config = self.app_config.base_node.p2p.clone();
        let http_cache_cfg = self.app_config.base_node.http_wallet_query_service.http_cache.clone();
        let peer_seeds = &self.app_config.peer_seeds;
        // Story 20.15a (D-834): the anchors this node kept (the peers it dialled that served it) are dialled first by the connectivity actor.
        // A file that is wrong is refused by name in the log and the node starts with none.
        p2p_config.dht.anchor_peers =
            crate::agc_anchors::AnchorFile::in_data_dir(&base_node_config.data_dir, base_node_config.network).load_and_log();

        // Story 20.15b (D-834): the outbound pool is filled from the tried and new tables, mostly from tried and by address range, and a
        // feeler dial moves a row from new to tried. The library default is the old draw; the AGC node always runs the tables.
        p2p_config.dht.connectivity.tried_new_tables = true;

        let buf_size = cmp::max(BASE_NODE_BUFFER_MIN_SIZE, base_node_config.buffer_size);
        let (publisher, peer_message_subscriptions) = pubsub_connector(buf_size);
        let peer_message_subscriptions = Arc::new(peer_message_subscriptions);

        let force_sync_peers = base_node_config
            .force_sync_peers
            .iter()
            .map(|s| SeedPeer::from_str(s))
            .map(|r| r.map(Peer::from))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
        let force_sync_node_ids: Vec<NodeId> = force_sync_peers.clone().into_iter().map(|p| p.node_id).collect();

        // Story 20.16 (D-834, N-5): the operator's pinned peers and connect-only mode, judged BEFORE anything starts: a wrong entry is refused by name.
        // `force_sync_peers` is folded in (the old key keeps working; its sync meaning is unchanged).
        let pinned = crate::agc_pinned::resolve(
            base_node_config.pinned_peers.as_slice(),
            base_node_config.force_sync_peers.as_slice(),
            base_node_config.connect_only,
            self.node_identity.node_id(),
        )
        .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
        if pinned.folded_from_force_sync > 0 {
            info!(
                target: LOG_TARGET,
                "force_sync_peers names {} peer(s) that are now also PINNED (always dialled, never trimmed, never banned): the old key still works; name them in pinned_peers to say so yourself",
                pinned.folded_from_force_sync
            );
        }
        if pinned.connect_only {
            warn!(
                target: LOG_TARGET,
                "connect_only is ON: this node dials and accepts only its {} pinned peer(s). If none of them is honest it hears nothing true: see docs/operations/eclipse-runbook.md",
                pinned.peers.len()
            );
        }

        let monitored_peers = base_node_config
            .monitored_peers
            .iter()
            .map(|s| SeedPeer::from_str(s))
            .map(|r| r.map(Peer::from))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
        let mut monitored_node_ids: Vec<NodeId> = monitored_peers.clone().into_iter().map(|p| p.node_id).collect();
        let mut total_monitored_ids = force_sync_node_ids.clone();
        total_monitored_ids.append(&mut monitored_node_ids);

        base_node_config.state_machine.blockchain_sync_config.forced_sync_peers = force_sync_node_ids.clone();

        debug!(target: LOG_TARGET, "{} sync peer(s) configured", force_sync_node_ids.len());

        let tor_identity = load_from_json(&base_node_config.tor_identity_file)
            .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
        p2p_config.transport.tor.identity = tor_identity;

        let user_agent = agc_user_agent(base_node_config.network);
        let stack = StackBuilder::new(self.interrupt_signal.clone())
            .add_initializer(P2pInitializer::new(
                p2p_config.clone(),
                user_agent,
                peer_seeds.clone(),
                base_node_config.network,
                self.node_identity.clone(),
                publisher,
            ))
            .add_initializer(LivenessInitializer::new(
                LivenessConfig {
                    auto_ping_interval: Some(base_node_config.metadata_auto_ping_interval),
                    monitored_peers: total_monitored_ids,
                    ..Default::default()
                },
                peer_message_subscriptions,
            ))
            .add_initializer(MonitorPeersInitializer::new(
                base_node_config.metadata_auto_ping_interval,
            ))
            .add_initializer(BaseNodeStateMachineInitializer::new(
                self.chain_model.clone(),
                self.randomx_factory,
            ));

        let mut handles = stack.build().await?;

        let comms = handles
            .take_handle::<UnspawnedCommsNode>()
            .expect("P2pInitializer was not added to the stack or did not add UnspawnedCommsNode");

        // Story 29.2: the peer database remembers the seeds of earlier starts. Only those named now stay seeds. Before
        // comms spawn, so that none of the others is dialled as one.
        crate::seeds_file::retire_unnamed_seeds(&comms.peer_manager(), peer_seeds)
            .await
            .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;

        // Story 20.16: the policy sits in the peer manager the connection manager, the dialer and the DHT actor already share, and is set before comms
        // spawn, so connect-only holds from the first connection
        {
            let peer_manager = comms.peer_manager();
            peer_manager
                .set_pinned_peers(pinned.peers.clone())
                .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
            peer_manager.set_connect_only(pinned.connect_only);
            for peer in &pinned.peers {
                peer_manager
                    .add_or_update_peer(peer.clone())
                    .await
                    .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
            }
        }

        let comms = Self::setup_rpc_services(
            comms,
            &handles,
            self.chain_model,
            base_node_config.network,
            &p2p_config,
            &self.app_config.base_node.http_wallet_query_service,
            self.interrupt_signal.clone(),
            http_cache_cfg,
            // Story 20.12b: the operator's pinned peers are chosen peers too (`force_sync_peers` is folded into them).
            force_sync_node_ids
                .iter()
                .chain(pinned.peers.iter().map(|p| &p.node_id))
                .map(|id| tari_utilities::ByteArray::to_vec(id))
                .collect(),
            // Story 27.8: with `force_sync_peers` set only named peers take the chosen share of RandomX builds.
            !force_sync_node_ids.is_empty(),
        )
        .await?;

        let comms = if p2p_config.transport.transport_type.uses_tor_hidden_service() {
            let tor_id_path = base_node_config.tor_identity_file.clone();
            let node_id_path = base_node_config.identity_file.clone();
            let node_id = comms.node_identity();
            let after_comms = move |identity: TorIdentity| {
                let address_string = format!("/onion3/{}:{}", identity.service_id, identity.onion_port);
                if let Err(e) = identity_management::save_as_json(&tor_id_path, &identity) {
                    error!(target: LOG_TARGET, "Failed to save tor identity{e:?}");
                }
                trace!(target: LOG_TARGET, "resave the tor identity {identity:?}");
                let result: Result<Multiaddr, MultiaddrError> = address_string.parse();
                if result.is_err() {
                    error!(target: LOG_TARGET, "Failed to parse tor identity as multiaddr{result:?}");
                    return;
                }
                let address = result.unwrap();
                if !node_id.public_addresses().contains(&address) {
                    node_id.add_public_address(address);
                }
                if let Err(e) = identity_management::save_as_json(&node_id_path, &*node_id) {
                    error!(target: LOG_TARGET, "Failed to save node identity identity{e:?}");
                }
            };
            initialization::spawn_comms_using_transport(comms, p2p_config.transport.clone(), after_comms).await
        } else {
            let after_comms = |_identity| {};
            initialization::spawn_comms_using_transport(comms, p2p_config.transport.clone(), after_comms).await
        };

        let comms = comms.map_err(|e| e.to_exit_error())?;
        // Save final node identity after comms has initialized. This is required because the public_address can be
        // changed by comms during initialization when using tor.
        match p2p_config.transport.transport_type {
            TransportType::Tcp => {}, // Do not overwrite TCP public_address in the base_node_id!
            _ => {
                identity_management::save_as_json(&base_node_config.identity_file, &*comms.node_identity())
                    .map_err(|e| ExitError::new(ExitCode::IdentityError, e))?;
            },
        };
        for peer in force_sync_peers {
            comms
                .peer_manager()
                .add_or_update_peer(peer)
                .await
                .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
        }
        for peer in monitored_peers {
            comms
                .peer_manager()
                .add_or_update_peer(peer)
                .await
                .map_err(|e| ExitError::new(ExitCode::ConfigError, e))?;
        }
        handles.register(comms);

        Ok(handles)
    }

    async fn setup_rpc_services(
        comms: UnspawnedCommsNode,
        handles: &ServiceHandles,
        chain_model: ChainModelHandle,
        network: tari_common::configuration::Network,
        p2p_config: &P2pConfig,
        wallet_query_service_config: &WalletHttpServiceConfig,
        shutdown_signal: ShutdownSignal,
        http_cache_cfg: HttpCacheConfig,
        chosen_peers: Vec<Vec<u8>>,
        force_sync_set: bool,
    ) -> Result<UnspawnedCommsNode, ExitError> {
        // Story 18.7: the same list the listener reads; a bad entry stops start-up, it never silently drops every exemption.
        let session_exempt_cidrs = tari_comms::utils::cidr::parse_cidrs(&p2p_config.listener_per_ip_exempt_cidrs).map_err(|e| {
            ExitError::new(
                tari_common::exit_codes::ExitCode::ConfigError,
                format!("Invalid listener_per_ip_exempt_cidrs: `{e}`"),
            )
        })?;
        // Story 20.15b: the tables hold what this node reached before its start before the first substream is judged by `is_tried`
        if let Err(err) = comms.peer_manager().ensure_address_tables().await {
            log::warn!(target: LOG_TARGET, "Could not load the tried and new tables ({err}); they fill on the first pool draw");
        }
        let dht = handles.expect_handle::<Dht>();
        let rpc_server = RpcServer::builder()
            .with_maximum_simultaneous_sessions(p2p_config.rpc_max_simultaneous_sessions)
            .with_maximum_sessions_per_client(p2p_config.rpc_max_sessions_per_peer)
            .with_cull_oldest_peer_rpc_connection_on_full(p2p_config.cull_oldest_peer_rpc_connection_on_full)
            // Story 18.7 (EA-3, D-828): free node ids must not take every session. A reserved share is for peers this node dialled and
            // peers in its proven ledger (the one the sync gate reads; Story 20.5: a block they delivered was applied, and the standing expires),
            // of which few per address range hold the exemption at once; inbound strangers are capped per source address, never per id,
            // and the listener's exemptions (loopback, `listener_per_ip_exempt_cidrs`) apply, so the ten-node tier on 127.0.0.1 is unaffected.
            .with_reserved_sessions(p2p_config.rpc_reserved_sessions)
            .with_maximum_sessions_per_address(p2p_config.rpc_max_sessions_per_address)
            // DW-1769: and one address network holds at most a quarter of the sessions that are not reserved.
            .with_network_share_of_sessions(true)
            .with_maximum_proven_peers_per_address_range(crate::agc_peer_sync::PROVEN_PEERS_PER_ADDRESS_RANGE)
            // Story 20.15b (DW-1127): a peer this node dialled is priority only once it has answered, that is, once it is in the tried table.
            .with_dialled_priority_check({
                let peer_manager = comms.peer_manager();
                std::sync::Arc::new(move |peer: &tari_comms::peer_manager::NodeId| peer_manager.is_tried(peer))
            })
            .with_address_exempt_cidrs(session_exempt_cidrs)
            // Story 20.28: a node set behind a Tor forwarder counts loopback inbound strangers in one small group; default off, loopback exempt.
            .with_tor_forwarder_loopback(p2p_config.tor_forwarder_loopback)
            .with_priority_peer({
                let proven = crate::agc_peer_sync::node_proven_ledger();
                std::sync::Arc::new(move |peer: &tari_comms::peer_manager::NodeId| proven.contains(tari_utilities::ByteArray::as_bytes(peer)))
            })
            .with_idle_session_timeout(p2p_config.rpc_idle_session_timeout)
            .with_maximum_client_deadline(p2p_config.rpc_maximum_client_deadline)
            .finish();

        // Add your RPC services here ‍🏴‍☠️️☮️🌊
        // Story 16.25 (D-815 §3): `t/agcsync/2` is served beside `t/agcsync/1`, over the SAME service state (a block above one message is sent in pieces).
        let (agc_sync_v1, agc_sync_v2) = tari_core::base_node::sync::agc_sync::create_agc_sync_rpc_services_for(chain_model.driver(), network, chosen_peers, force_sync_set);
        let rpc_server = rpc_server
            .add_service(dht.rpc_service())
            // Story 2.6j (D-105): AGC's peer sync protocol, `t/agcsync/1`. With the chain-model slot empty every method answers
            // `not_implemented`. Story 2.6y removed Tari's base-node wallet RPC (`t/bnwallet/1`) from beside it.
            .add_service(agc_sync_v1)
            // (a LocalNet node built with `localnet-small-sync-message` and started with AGC_LOCALNET_NO_PIECES_SERVICE set registers it too and answers
            // `unsupported_method`: the ten-node leg's peer WITHOUT version 2, which a client reads as "not offered")
            .add_service(agc_sync_v2);

        handles.register(rpc_server.get_handle());

        // wallet http server
        let wallet_http_server = create_base_node_wallet_http_server(
            wallet_query_service_config.port,
            crate::config::http_listen_ip(&wallet_query_service_config),
            chain_model,
            shutdown_signal.clone(),
            http_cache_cfg,
        );
        match wallet_http_server.start().await {
            Ok(_) => {
                handles.register(wallet_http_server);
            },
            Err(error) => {
                error!(
                    target: LOG_TARGET,
                    "Failed to start wallet http server: {error:?}"
                );
            },
        }

        Ok(comms.add_protocol_extension(rpc_server))
    }
}

/// Story 22.19 (D-836, L22): the user agent the node announces in every handshake: `agc/<network>` (for example `agc/testnet`). It names
/// no software and NO VERSION, so a crawler learns nothing about the exact build; the build's version stays in `--version` and the node's own logs.
/// (Before: `tari/basenode/<version>`. Nothing parses it: `peer_validator` only bounds its length, 50 bytes.) `[CANDIDATE]`.
pub fn agc_user_agent(network: tari_common::configuration::Network) -> String {
    format!("agc/{network}")
}

#[cfg(test)]
mod story_22_19_user_agent {
    use tari_common::configuration::Network;

    use super::agc_user_agent;

    #[test]
    fn story_22_19_the_user_agent_says_agc_and_its_network_and_no_version() {
        for n in [Network::MainNet, Network::TestNet, Network::LocalNet] {
            let ua = agc_user_agent(n);
            let l = ua.to_lowercase();
            assert!(!l.contains("tari") && !l.contains("basenode"), "{ua}");
            assert!(ua.starts_with("agc/"), "{ua}");
            assert!(!ua.bytes().any(|b| b.is_ascii_digit()), "a digit (a version) in {ua}");
            assert!(ua.len() <= 50, "over the peer validator's bound: {ua}");
        }
        assert_eq!(agc_user_agent(Network::TestNet), "agc/testnet");
    }
}
