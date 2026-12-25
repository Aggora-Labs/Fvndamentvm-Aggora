// Copyright 2021. The Tari Project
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

use std::convert::TryFrom;

use chrono::Utc;
use futures::{SinkExt, channel::mpsc};
use log::*;
use minotari_app_grpc::tari_rpc::{
    self,
    ReadinessStatus,
    readiness_status::{State as ReadinessState, Status as ReadinessStatusEnum},
};
use tari_comms::CommsNode;
use tari_core::{
    base_node::{
        StateMachineHandle,
        state_machine_service::states::StateInfo,
    },
    chain_storage::chain_model_driver::DriverError,
    consensus::BaseNodeConsensusManager,
};
use tari_p2p::services::liveness::LivenessHandle;
use tari_transaction_components::consensus::NetworkConsensus;
use tari_utilities::ByteArray;
use tokio::task;
use tonic::{Request, Response, Status};

use crate::{
    BaseNodeConfig,
    builder::BaseNodeContext,
    grpc_method::GrpcMethod,
};

const LOG_TARGET: &str = "minotari::base_node::grpc";

/// The junk-proof defence's key for a payment's sender (JR-9). IPv4: its 4 octets. IPv4-mapped IPv6 (`::ffff:a.b.c.d`): the same 4
/// octets, so one host is one sender however it reaches us. Native IPv6: the /64 prefix (first 8 bytes), because one subscriber
/// holds a whole /64 and per-address keys would let it mint senders at will. ⚠️ No address (an in-process call, as the unit tests
/// make) is ONE anonymous sender with the empty key: the strictest reading, and what the tests rely on.
fn sender_key(addr: Option<std::net::SocketAddr>) -> Vec<u8> {
    match addr.map(|a| a.ip()) {
        Some(std::net::IpAddr::V4(ip)) => ip.octets().to_vec(),
        Some(std::net::IpAddr::V6(ip)) => match ip.to_ipv4_mapped() {
            Some(v4) => v4.octets().to_vec(),
            None => ip.octets()[..8].to_vec(),
        },
        None => Vec::new(),
    }
}

/// Story 16.14 (T2): the most peers `GetPeers` streams or `ListConnectedPeers` lists in one call. Both are off in the default allow list
/// and were unbounded: they answered with the whole peer database or connection pool. A node's peer table is far below this in
/// ordinary use; past it the answer is the first `MAX_GRPC_PEERS`, and the cut is logged (`warn!`), never an error (a diagnostic
/// is not a protocol).
pub const MAX_GRPC_PEERS: usize = 2_048;

/// `items` cut to [`MAX_GRPC_PEERS`], saying so in the log when it cuts.
fn capped_peers<T>(mut items: Vec<T>, what: &str) -> Vec<T> {
    if items.len() > MAX_GRPC_PEERS {
        warn!(target: LOG_TARGET, "{what}: {} entries, answering the first {MAX_GRPC_PEERS}", items.len());
        items.truncate(MAX_GRPC_PEERS);
    }
    items
}

/// What `GetPeers` streams: the peers cut to [`MAX_GRPC_PEERS`], converted. The handler calls this and nothing else on the list.
fn peers_to_stream<P: Into<tari_rpc::Peer>>(peers: Vec<P>) -> Vec<tari_rpc::Peer> {
    capped_peers(peers, "get_peers").into_iter().map(Into::into).collect()
}

/// What `ListConnectedPeers` looks up: the ids of the connections, cut to [`MAX_GRPC_PEERS`]. The handler calls this and nothing else.
fn connected_ids_to_list<C, I: Clone>(connections: &[C], id_of: impl Fn(&C) -> &I) -> Vec<I> {
    capped_peers(connections.iter().map(|c| id_of(c).clone()).collect(), "list_connected_peers")
}

pub struct BaseNodeGrpcServer {
    network: NetworkConsensus,
    state_machine_handle: StateMachineHandle,
    consensus_rules: BaseNodeConsensusManager,
    /// `None` only in a test that builds the server without a comms stack (Story 2.6h, DW-240); always `Some` on a node.
    comms: Option<CommsNode>,
    liveness: LivenessHandle,
    report_grpc_error: bool,
    config: BaseNodeConfig,
    /// An override source for `GetViewTags` (a test's stub). `None` on a node: DW-340 is closed by Story 9.5, which answers `GetViewTags`
    /// from the live note tree through the chain model whenever no override is installed.
    view_tags: Option<std::sync::Arc<dyn tari_core::agc_service::ViewTagSource>>,
    /// Story 2.6g (D-103): where the two AGC block RPCs go, THROUGH THE DRIVER in this handle (Story 2.6n moved the slot out of the legacy
    /// `BlockchainDatabase`, which Story 2.6t then deleted). Empty only before start-up installs the model, and then both answer `Unimplemented`. The slot is read at
    /// call time, so it is the same driver the node installed at start-up.
    chain_model: tari_core::chain_storage::chain_model_driver::ChainModelHandle,
    /// Story 21.20 (D-835, T15): whether the replies of the wallet routes carry the node's `synced` and `tip_age_secs` (`agc_sync.rs`). TRUE on every node;
    /// only a test fixture that predates the stamp builds a server with it off, so that the replies it compares whole stay as they were.
    pub(crate) stamps_sync: bool,
    /// Story 21.13: this server's armed lies and its record of the wallet requests. In no build without the feature.
    #[cfg(feature = "localnet-lying-node")]
    pub(crate) liar: crate::lying_node::Liar,
}

impl BaseNodeGrpcServer {
    pub fn from_base_node_context(ctx: &BaseNodeContext, config: BaseNodeConfig) -> Self {
        #[cfg(feature = "localnet-lying-node")]
        let liar = crate::lying_node::Liar::from_env(&config.data_dir, ctx.network().into());
        Self {
            #[cfg(feature = "localnet-lying-node")]
            liar,
            network: ctx.network().into(),
            state_machine_handle: ctx.state_machine(),
            consensus_rules: ctx.consensus_rules().clone(),
            comms: Some(ctx.base_node_comms().clone()),
            liveness: ctx.liveness(),
            report_grpc_error: ctx.get_report_grpc_error(),
            config,
            view_tags: None,
            chain_model: ctx.chain_model(),
            stamps_sync: true,
        }
    }

    /// Overrides what the `GetViewTags` endpoint serves from (tests; a node reads the live note tree, Story 9.5).
    #[allow(dead_code)]
    pub fn with_view_tag_source(mut self, source: std::sync::Arc<dyn tari_core::agc_service::ViewTagSource>) -> Self {
        self.view_tags = Some(source);
        self
    }

    pub fn report_error_flag(&self) -> bool {
        self.report_grpc_error
    }

    #[allow(clippy::result_large_err)]
    fn comms(&self) -> Result<&CommsNode, Status> {
        self.comms.as_ref().ok_or_else(|| Status::unavailable("no comms stack on this server"))
    }

    fn is_method_enabled(&self, grpc_method: GrpcMethod) -> bool {
        const MINING_METHOD: &[GrpcMethod] = &[
            GrpcMethod::GetVersion,
            GrpcMethod::GetNewBlockTemplate,
            GrpcMethod::GetNewBlockWithCoinbases,
            GrpcMethod::GetNewBlockTemplateWithCoinbases,
            GrpcMethod::GetNewBlock,
            GrpcMethod::GetNewBlockBlob,
            GrpcMethod::GetNetworkState,
            GrpcMethod::SubmitBlock,
            GrpcMethod::SubmitBlockBlob,
            GrpcMethod::Identify,
            // Story 2.6g: the AGC miner's two methods, so a mining node serves them without a hand-edited allow list. They
            // still answer `Unimplemented` while the slot is empty.
            GrpcMethod::GetAgcTemplate,
            GrpcMethod::SubmitAgcMined,
        ];

        const SECOND_LAYER_METHODS: &[GrpcMethod] = &[
            GrpcMethod::GetVersion,
        ];
        if self.config.mining_enabled && MINING_METHOD.contains(&grpc_method) {
            return true;
        }
        if self.config.second_layer_grpc_enabled && SECOND_LAYER_METHODS.contains(&grpc_method) {
            return true;
        }
        self.config.grpc_server_allow_methods.contains(&grpc_method)
    }

    #[allow(clippy::result_large_err)]
    fn check_method_enabled(&self, method: GrpcMethod) -> Result<(), Status> {
        if !self.is_method_enabled(method) {
            warn!(
                target: LOG_TARGET,
                "`{method}` method called but it is not allowed. Allow it in the config file or start the node with a \
                different set of CLI options"
            );
            return Err(Status::permission_denied(format!(
                "`{method}` method not made available"
            )));
        }
        Ok(())
    }
}

pub fn obscure_error_if_true(report: bool, status: Status) -> Status {
    if report {
        status
    } else {
        warn!(target: LOG_TARGET, "Obscured status error: {status}");
        Status::new(status.code(), "Error has occurred. Details are obscured.")
    }
}


#[tonic::async_trait]
impl tari_rpc::base_node_server::BaseNode for BaseNodeGrpcServer {
    type GetPeersStream = mpsc::Receiver<Result<tari_rpc::GetPeersResponse, Status>>;

    #[allow(clippy::too_many_lines)]
    async fn get_network_state(
        &self,
        _request: Request<tari_rpc::GetNetworkStateRequest>,
    ) -> Result<Response<tari_rpc::GetNetworkStateResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetNetworkState)?;
        trace!(target: LOG_TARGET, "Incoming GRPC request for GetNetworkState");
        let report_error_flag = self.report_error_flag();
        // Story 2.6y: the chain reading is the AGC model's tip, not the legacy database's metadata. With no model installed
        // (a test fixture built without one) the tip is "nothing yet": height 0 and an empty hash, which is what a node with no chain says.
        let (best_block_height, best_block_hash) = match self.chain_model.tip() {
            Ok(Some(tip)) => (tip.height, tip.hash.to_vec()),
            Ok(None) | Err(DriverError::NoChainModel) => (0, Vec::new()),
            Err(e) => {
                warn!(target: LOG_TARGET, "Could not get node tip: {e}");
                return Err(obscure_error_if_true(report_error_flag, Status::internal(e.to_string())));
            },
        };
        let metadata = tari_rpc::MetaData {
            best_block_height,
            best_block_hash,
            pruned_height: 0,
            // The AGC driver exposes no accumulated difficulty (Story 2.11 found the same); 64 zero bytes is the wire width.
            accumulated_difficulty: vec![0u8; 64],
            timestamp: 0,
        };
        let reward = self.consensus_rules.get_block_reward_at(best_block_height).as_u64();
        // Story 19.11b: the last window's estimate (the accumulated work of the last blocks over the seconds their headers span, read from the
        // driver, bounded by the status-read bound); 0 means "no estimate". The legacy per-call target-difficulty recompute (DW-313, I-10) stays gone.
        let monero_randomx_estimated_hash_rate = super::agc_blocks::hashrate_estimate(self.chain_model.driver()).await;
        let failed_checkpoints = false;
        let status_watch = self.state_machine_handle.get_status_info_watch();
        let (state, network_silence, initial_sync_achieved) = {
            let status = status_watch.borrow();
            let state: tari_rpc::BaseNodeState = (&status.state_info).into();
            let network_silence = matches!(&status.state_info, StateInfo::Listening(info) if info.is_network_silence());
            (state, network_silence, status.bootstrapped)
        };

        // `comms` is `None` only in a test that builds the server without a comms stack (DW-240): no connections.
        let num_connections = match &self.comms {
            Some(comms) => comms
                .connectivity()
                .get_active_connections()
                .await
                .map_err(|err| obscure_error_if_true(report_error_flag, Status::internal(err.to_string())))?
                .len() as u64,
            None => 0,
        };

        trace!(
            target: LOG_TARGET,
            "GetNetworkState: tip #{}",
            best_block_height,
        );
        let response = tari_rpc::GetNetworkStateResponse {
            metadata: Some(metadata),
            initial_sync_achieved,
            base_node_state: state.into(),
            network_silence,
            failed_checkpoints,
            reward,
            monero_randomx_estimated_hash_rate,
            num_connections,
            liveness_results: Vec::new(),
            readiness_status: Some(ReadinessStatus {
                status: Some(ReadinessStatusEnum::State(ReadinessState::Ready.into())),
                timestamp: Utc::now().timestamp_millis() as u64,
            }),
        };
        trace!(target: LOG_TARGET, "Sending GetNetworkState response to client");
        Ok(Response::new(response))
    }

    async fn get_peers(
        &self,
        _request: Request<tari_rpc::GetPeersRequest>,
    ) -> Result<Response<Self::GetPeersStream>, Status> {
        self.check_method_enabled(GrpcMethod::GetPeers)?;
        let report_error_flag = self.report_error_flag();
        trace!(target: LOG_TARGET, "Incoming GRPC request for get all peers");

        let peers = self
            .comms()?
            .peer_manager()
            .all(None)
            .await
            .map_err(|e| obscure_error_if_true(report_error_flag, Status::internal(e.to_string())))?;
        let peers: Vec<tari_rpc::Peer> = peers_to_stream(peers);
        let (mut tx, rx) = mpsc::channel(peers.len());
        task::spawn(async move {
            for peer in peers {
                let response = tari_rpc::GetPeersResponse { peer: Some(peer) };
                if tx.send(Ok(response)).await.is_err() {
                    warn!(
                        target: LOG_TARGET,
                        "[get_peers] Request was cancelled while sending a response"
                    );
                    return;
                }
            }
        });

        trace!(target: LOG_TARGET, "Sending peers response to client");
        Ok(Response::new(rx))
    }

    async fn get_version(
        &self,
        _request: Request<tari_rpc::Empty>,
    ) -> Result<Response<tari_rpc::BaseNodeGetVersionResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetVersion)?;
        let resp = tari_rpc::BaseNodeGetVersionResponse {
            version: env!("CARGO_PKG_VERSION").to_string(),
            network: u32::from(self.network.as_network().as_byte()),
        };
        Ok(Response::new(resp))
    }

    async fn identify(&self, _: Request<tari_rpc::Empty>) -> Result<Response<tari_rpc::NodeIdentity>, Status> {
        self.check_method_enabled(GrpcMethod::Identify)?;
        let identity = self.comms()?.node_identity_ref();
        Ok(Response::new(tari_rpc::NodeIdentity {
            public_key: identity.public_key().to_vec(),
            public_addresses: identity.public_addresses().iter().map(|a| a.to_string()).collect(),
            node_id: identity.node_id().to_vec(),
        }))
    }

    async fn get_network_status(
        &self,
        _: Request<tari_rpc::Empty>,
    ) -> Result<Response<tari_rpc::NetworkStatusResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetNetworkStatus)?;
        let report_error_flag = self.report_error_flag();
        let status = self
            .comms()?
            .connectivity()
            .get_connectivity_status()
            .await
            .map_err(|err| obscure_error_if_true(report_error_flag, Status::internal(err.to_string())))?;

        let latency = self
            .liveness
            .clone()
            .get_network_avg_latency()
            .await
            .map_err(|err| obscure_error_if_true(report_error_flag, Status::internal(err.to_string())))?;

        let resp = tari_rpc::NetworkStatusResponse {
            status: tari_rpc::ConnectivityStatus::from(status) as i32,
            avg_latency_ms: latency
                .map(|l| u32::try_from(l.as_millis()).unwrap_or(u32::MAX))
                .unwrap_or(0),
            num_node_connections: u32::try_from(status.num_connected_nodes()).map_err(|e| {
                obscure_error_if_true(
                    report_error_flag,
                    Status::internal(format!("Error converting usize to u32 '{e}'")),
                )
            })?,
        };

        Ok(Response::new(resp))
    }

    async fn list_connected_peers(
        &self,
        _: Request<tari_rpc::Empty>,
    ) -> Result<Response<tari_rpc::ListConnectedPeersResponse>, Status> {
        self.check_method_enabled(GrpcMethod::ListConnectedPeers)?;
        let report_error_flag = self.report_error_flag();
        let mut connectivity = self.comms()?.connectivity();
        let peer_manager = self.comms()?.peer_manager();
        let connected_peers = connectivity
            .get_active_connections()
            .await
            .map_err(|err| obscure_error_if_true(report_error_flag, Status::internal(err.to_string())))?;

        let node_ids = connected_ids_to_list(&connected_peers, |c| c.peer_node_id());
        let peers = peer_manager
            .get_peers_by_node_ids(&node_ids)
            .await
            .map_err(|err| Status::internal(err.to_string()))?;
        if peers.len() != node_ids.len() {
            let mut error_response = Vec::new();
            node_ids.iter().for_each(|node_id| {
                if !peers.iter().any(|p| p.node_id == *node_id) {
                    warn!(target: LOG_TARGET, "Peer '{node_id}' not found");
                    error_response.push(format!("'{node_id}'"));
                }
            });
            if !error_response.is_empty() {
                return Err(Status::not_found(format!(
                    "Peer(s) not found: {}",
                    error_response.join(", ")
                )));
            }
        }

        let resp = tari_rpc::ListConnectedPeersResponse {
            connected_peers: peers.into_iter().map(Into::into).collect(),
        };

        Ok(Response::new(resp))
    }

    async fn get_view_tags(
        &self,
        request: Request<tari_rpc::GetViewTagsRequest>,
    ) -> Result<Response<tari_rpc::GetViewTagsResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetViewTags)?;
        // Story 9.5 (DW-340): an installed source (the tests' stub) answers first; otherwise the LIVE note tree, through the chain model.
        let answer = |request: tari_rpc::GetViewTagsRequest| async move {
            if self.view_tags.is_some() {
                return super::view_tags::respond(self.view_tags.as_deref(), request.start, request.end);
            }
            super::agc_encrypted_outputs::respond_view_tags(self.chain_model.driver(), request.start, request.end).await
        };
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = answer(request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.recorded("GetViewTags", request.into_inner(), answer).await;
        answer.map(Response::new)
    }

    async fn get_agc_block_template(
        &self,
        request: Request<super::agc_blocks::ProtoCoinbase>,
    ) -> Result<Response<super::agc_blocks::ProtoTemplate>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcTemplate)?;
        let driver = self.chain_model.driver();
        super::agc_blocks::template(driver, request.into_inner()).await.map(Response::new)
    }

    async fn submit_agc_block(
        &self,
        request: Request<super::agc_blocks::ProtoBlock>,
    ) -> Result<Response<tari_rpc::AgcSubmitResponse>, Status> {
        self.check_method_enabled(GrpcMethod::SubmitAgcMined)?;
        let driver = self.chain_model.driver();
        super::agc_blocks::submit(driver, request.into_inner()).await.map(Response::new)
    }

    async fn submit_agc_item(
        &self,
        request: Request<tari_rpc::SubmitAgcItemRequest>,
    ) -> Result<Response<tari_rpc::SubmitAgcItemResponse>, Status> {
        self.check_method_enabled(GrpcMethod::SubmitAgcItem)?;
        // Budgeted per SENDER like a payment (the item lane's own check budget, I-10): the caller's address.
        let sender = sender_key(request.remote_addr());
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_payments::submit_item(driver, sender, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.recorded("SubmitAgcItem", request.into_inner(), |q| super::agc_payments::submit_item(driver, sender, q)).await;
        answer.map(Response::new)
    }

    async fn submit_agc_checkpoint(
        &self,
        request: Request<tari_rpc::SubmitAgcCheckpointRequest>,
    ) -> Result<Response<tari_rpc::SubmitAgcCheckpointResponse>, Status> {
        self.check_method_enabled(GrpcMethod::SubmitAgcCheckpoint)?;
        let driver = self.chain_model.driver();
        super::agc_checkpoint::submit(driver, request.into_inner()).await.map(Response::new)
    }

    async fn get_agc_founder_checkpoint(
        &self,
        request: Request<tari_rpc::GetAgcFounderCheckpointRequest>,
    ) -> Result<Response<tari_rpc::GetAgcFounderCheckpointResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcFounderCheckpoint)?;
        let driver = self.chain_model.driver();
        let store = self.consensus_rules.checkpoint_store();
        // The request is empty: only the record of a lying build reads it.
        let request = request.into_inner();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = {
            let _ = request;
            super::agc_founder_checkpoint::respond(driver, store).await
        };
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.founder_checkpoint(driver, store, request).await;
        answer.map(Response::new)
    }

    async fn submit_agc_payment(
        &self,
        request: Request<tari_rpc::SubmitAgcPaymentRequest>,
    ) -> Result<Response<tari_rpc::SubmitAgcPaymentResponse>, Status> {
        self.check_method_enabled(GrpcMethod::SubmitAgcPayment)?;
        // The junk-proof defence budgets per SENDER (JR-9): the caller's address. A call with no address (an in-process one) is one
        // anonymous sender, which is the strictest reading.
        let sender = sender_key(request.remote_addr());
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_payments::submit(driver, sender, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.submit_payment(driver, sender, request.into_inner()).await;
        stamped(self, answer).await.map(Response::new)
    }

    async fn get_agc_payment_status(
        &self,
        request: Request<tari_rpc::AgcPaymentStatusRequest>,
    ) -> Result<Response<tari_rpc::AgcPaymentStatusResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcPaymentStatus)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_payments::status(self.network.as_network(), driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.payment_status(self.network.as_network(), driver, request.into_inner()).await;
        stamped(self, answer).await.map(Response::new)
    }

    async fn get_agc_city_counter(
        &self,
        request: Request<tari_rpc::AgcCityCounterRequest>,
    ) -> Result<Response<tari_rpc::AgcCityCounterResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcCityCounter)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_payments::city_counter(driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.recorded("GetAgcCityCounter", request.into_inner(), |q| super::agc_payments::city_counter(driver, q)).await;
        answer.map(Response::new)
    }

    async fn get_agc_city_counters(
        &self,
        request: Request<tari_rpc::AgcCityCountersRequest>,
    ) -> Result<Response<tari_rpc::AgcCityCountersResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcCityCounters)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_payments::city_counters(driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.city_counters(driver, request.into_inner()).await;
        stamped(self, answer).await.map(Response::new)
    }

    async fn get_agc_foundation(
        &self,
        request: Request<tari_rpc::AgcFoundationRequest>,
    ) -> Result<Response<tari_rpc::AgcFoundationResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcFoundation)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_payments::foundation(driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.recorded("GetAgcFoundation", request.into_inner(), |q| super::agc_payments::foundation(driver, q)).await;
        answer.map(Response::new)
    }

    async fn get_agc_city_key(
        &self,
        request: Request<tari_rpc::AgcCityKeyRequest>,
    ) -> Result<Response<tari_rpc::AgcCityKeyResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcCityKey)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_payments::city_key(driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.recorded("GetAgcCityKey", request.into_inner(), |q| super::agc_payments::city_key(driver, q)).await;
        answer.map(Response::new)
    }

    async fn get_agc_term(
        &self,
        request: Request<tari_rpc::AgcTermRequest>,
    ) -> Result<Response<tari_rpc::AgcTermResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcTerm)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_payments::term(driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.recorded("GetAgcTerm", request.into_inner(), |q| super::agc_payments::term(driver, q)).await;
        stamped(self, answer).await.map(Response::new)
    }

    async fn get_agc_encrypted_outputs(
        &self,
        request: Request<tari_rpc::AgcEncryptedOutputsRequest>,
    ) -> Result<Response<tari_rpc::AgcEncryptedOutputsResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcEncryptedOutputs)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_encrypted_outputs::respond_outputs(driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.encrypted_outputs(driver, request.into_inner()).await;
        stamped(self, answer).await.map(Response::new)
    }

    async fn get_agc_ciphertexts(
        &self,
        request: Request<tari_rpc::AgcCiphertextsRequest>,
    ) -> Result<Response<tari_rpc::AgcCiphertextsResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcCiphertexts)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_encrypted_outputs::respond_ciphertexts(driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.ciphertexts(driver, request.into_inner()).await;
        stamped(self, answer).await.map(Response::new)
    }

    async fn get_agc_public_notes(
        &self,
        request: Request<tari_rpc::AgcPublicNotesRequest>,
    ) -> Result<Response<tari_rpc::AgcPublicNotesResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcPublicNotes)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_public_notes::respond(driver, request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.public_notes(driver, request.into_inner()).await;
        stamped(self, answer).await.map(Response::new)
    }

    async fn get_agc_header_range(
        &self,
        request: Request<tari_rpc::AgcHeaderRangeRequest>,
    ) -> Result<Response<tari_rpc::AgcHeaderRangeResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcHeaderRange)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_header_range::respond(driver, self.network.as_network(), request.into_inner()).await;
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.header_range(driver, self.network.as_network(), request.into_inner()).await;
        stamped(self, answer).await.map(Response::new)
    }

    async fn get_agc_block_range(
        &self,
        request: Request<tari_rpc::AgcRangeRequest>,
    ) -> Result<Response<tari_rpc::AgcRangeResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcRange)?;
        let driver = self.chain_model.driver();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = super::agc_digest_routes::respond_range(driver, request.into_inner()).await;
        // Recorded under the node's own method name (`GrpcMethod::GetAgcRange`): the route's proto name contains a word the reachability guard
        // (`agc_block_types_are_reachable_from_no_live_path`) reads as an AGC type in this live file, and the guard is the room's, never a story's
        // (the close run of Story 21.13).
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.recorded("GetAgcRange", request.into_inner(), |q| super::agc_digest_routes::respond_range(driver, q)).await;
        answer.map(Response::new)
    }

    async fn get_agc_tip(
        &self,
        _request: Request<tari_rpc::AgcTipRequest>,
    ) -> Result<Response<tari_rpc::AgcTipResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcTip)?;
        super::agc_blocks::respond_reported_tip(self.chain_model.driver()).await.map(Response::new)
    }

    async fn get_agc_chain_health(
        &self,
        request: Request<tari_rpc::AgcChainHealthRequest>,
    ) -> Result<Response<tari_rpc::AgcChainHealthResponse>, Status> {
        self.check_method_enabled(GrpcMethod::GetAgcChainHealth)?;
        let driver = self.chain_model.driver();
        // The request is empty: only the record of a lying build reads it.
        let request = request.into_inner();
        #[cfg(not(feature = "localnet-lying-node"))]
        let answer = {
            let _ = request;
            super::agc_digest_routes::respond_health(driver).await
        };
        #[cfg(feature = "localnet-lying-node")]
        let answer = self.liar.recorded("GetAgcChainHealth", request, |_| super::agc_digest_routes::respond_health(driver)).await;
        answer.map(Response::new)
    }

}

// ================================================================================================================================
// Story 2.6h (D-106 section 1; DW-240): the tests that go through `BaseNodeGrpcServer` ITSELF: `check_method_enabled`, the slot
// read, the legacy-entry guard and the readiness stubs, none of them a free function called around the server.
// ================================================================================================================================
// A free function, not a method of the server: the gRPC surface guard (`surface.rs`, `story_16_14_the_unserved_grpc_variants_have_no_handler`)
// counts every `    async fn` of this file as a handler.
/// **Story 21.20 (D-835, T15): the ONE place a wallet-route reply is stamped** with `synced` (the base node's own sync flag: FALSE until its state machine
/// has decided it is synced, so a restarted node says false) and `tip_age_secs` (the tip block's age). An error is passed through unstamped.
async fn stamped<R: super::agc_sync::SyncStamped>(server: &BaseNodeGrpcServer, answer: Result<R, Status>) -> Result<R, Status> {
    let Ok(mut reply) = answer else { return answer };
    if server.stamps_sync {
        let node_says_synced = server.state_machine_handle.get_status_info_watch().borrow().state_info.is_synced();
        super::agc_sync::view(server.chain_model.driver(), node_says_synced).await.stamp(&mut reply);
    }
    Ok(reply)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use tari_common::configuration::Network;
    use tari_core::{
        chain_storage::{agc_selector::ChainModelHost, chain_model_driver::ChainModelDriver},
    };
    use tari_service_framework::reply_channel;
    use tari_shutdown::Shutdown;
    use tari_storage::lmdb_store::LMDBConfig;
    use tari_transaction_components::consensus::ConsensusConstantsBuilder;
    use tokio::sync::{broadcast, watch};

    use super::*;
    use crate::{grpc::readiness_grpc_server::ReadinessGrpcServer, grpc_method::GrpcMethod};

    pub(crate) const NET: Network = Network::LocalNet;

    pub(crate) fn rules() -> BaseNodeConsensusManager {
        BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .build()
            .expect("rules")
    }

    /// A server whose every handle is either real (the database, the AGC engine in the slot when `agc`) or a channel nobody
    /// answers on. `allow` is the gRPC allow list; `mining` turns the mining method group on.
    pub(crate) struct Fixture {
        pub(crate) server: BaseNodeGrpcServer,
        pub(crate) _dir: tempfile::TempDir,
        pub(crate) _shutdown: Shutdown,
        /// Story 21.20: the state machine's status, which the fixture's server reads its `synced` from. Starts at the default (not synced).
        pub(crate) status_tx: watch::Sender<tari_core::base_node::state_machine_service::states::StatusInfo>,
    }

    impl Fixture {
        /// The AGC engine in the server's `ChainModelHandle`, if there is one.
        pub(crate) fn driver(&self) -> Option<Arc<dyn ChainModelDriver>> {
            self.server.chain_model.driver()
        }
    }

    pub(crate) fn fixture(agc: bool, mining: bool, allow: Vec<GrpcMethod>) -> Fixture {
        fixture_with_rules(agc, mining, allow, rules())
    }

    /// [`fixture`] over the given consensus rules (Story 12.30: a LocalNet policy that names a test founder key).
    pub(crate) fn fixture_with_rules(agc: bool, mining: bool, allow: Vec<GrpcMethod>, rules: BaseNodeConsensusManager) -> Fixture {
        fixture_with_options(agc, mining, allow, rules, Default::default())
    }

    /// [`fixture_with_rules`] with the host's own options (Story 21.8: a node that prunes).
    pub(crate) fn fixture_with_options(
        agc: bool,
        mining: bool,
        allow: Vec<GrpcMethod>,
        rules: BaseNodeConsensusManager,
        options: tari_core::chain_storage::agc_selector::HostOptions,
    ) -> Fixture {
        fixture_in(tempfile::tempdir().unwrap(), agc, mining, allow, rules, options)
    }

    /// [`fixture_with_options`] over a given data directory (Story 21.15: a node restarted on the directory it left, whose chain it keeps).
    pub(crate) fn fixture_in(
        dir: tempfile::TempDir,
        agc: bool,
        mining: bool,
        allow: Vec<GrpcMethod>,
        rules: BaseNodeConsensusManager,
        options: tari_core::chain_storage::agc_selector::HostOptions,
    ) -> Fixture {
        let chain_model = tari_core::chain_storage::chain_model_driver::ChainModelHandle::default();
        if agc {
            let host = ChainModelHost::start_with_options(NET, rules.clone(), dir.path(), LMDBConfig::default(), tari_core::proof_of_work::randomx_factory::RandomXFactory::default(), options)
                .expect("start");
            if ChainModelDriver::tip(&host).expect("tip").is_none() {
                ChainModelDriver::apply_genesis(&host).expect("agc genesis");
            }
            chain_model.set(Arc::new(host));
        }
        let (live_tx, _live_rx) = reply_channel::unbounded();
        let (live_events, _) = broadcast::channel(1);
        let (status_tx, status_rx) = watch::channel(Default::default());
        let (state_events, _) = broadcast::channel(1);
        let shutdown = Shutdown::new();
        let mut config = BaseNodeConfig::default();
        config.mining_enabled = mining;
        config.grpc_server_allow_methods = allow.into();
        let server = BaseNodeGrpcServer {
            network: NET.into(),
            state_machine_handle: StateMachineHandle::new(state_events, status_rx, shutdown.to_signal()),
            consensus_rules: rules,
            comms: None,
            liveness: LivenessHandle::new(live_tx, live_events),
            report_grpc_error: true,
            config,
            view_tags: None,
            chain_model,
            stamps_sync: false,
            #[cfg(feature = "localnet-lying-node")]
            liar: Default::default(),
        };
        Fixture { server, _dir: dir, _shutdown: shutdown, status_tx }
    }

    use tari_rpc::base_node_server::BaseNode;

    #[test]
    fn the_sender_key_is_the_v4_octets_the_mapped_v4_octets_or_the_v6_slash_64() {
        let a = |s: &str| Some(s.parse::<std::net::SocketAddr>().unwrap());
        assert_eq!(sender_key(a("10.1.2.3:5")), vec![10, 1, 2, 3]);
        assert_eq!(sender_key(a("[::ffff:10.1.2.3]:5")), vec![10, 1, 2, 3], "mapped v4 is the same sender as native v4");
        let k = sender_key(a("[2001:db8:1:2:aaaa:bbbb:cccc:dddd]:5"));
        assert_eq!(k, vec![0x20, 0x01, 0x0d, 0xb8, 0, 1, 0, 2]);
        assert_eq!(k, sender_key(a("[2001:db8:1:2::9]:7")), "one /64 is one sender");
        assert_ne!(k, sender_key(a("[2001:db8:1:3::9]:7")));
        assert_eq!(sender_key(None), Vec::<u8>::new());
    }

    /// Story 2.6y: `GetNetworkState` answers from the AGC chain model. The tip is the model's (height 0 and the genesis hash after
    /// `apply_genesis`), the hash-rate estimate is 0 (a genesis-only chain is under two blocks: no estimate, Story 19.11b), no checkpoint has failed and
    /// there are no liveness results. With no model installed it answers height 0 and an empty hash rather than failing.
    #[tokio::test]
    async fn get_network_state_answers_from_the_chain_model() {
        let f = fixture(true, false, vec![GrpcMethod::GetNetworkState]);
        let tip = f.driver().expect("agc driver").tip().expect("tip").expect("genesis tip");
        let r = f.server.get_network_state(Request::new(Default::default())).await.expect("answers").into_inner();
        let m = r.metadata.expect("metadata");
        assert_eq!(m.best_block_height, tip.height);
        assert_eq!(m.best_block_hash, tip.hash.to_vec());
        assert_eq!(r.monero_randomx_estimated_hash_rate, 0);
        assert!(!r.failed_checkpoints);
        assert!(r.liveness_results.is_empty());
        assert_eq!(r.num_connections, 0);

        assert_eq!(r.reward, f.server.consensus_rules.get_block_reward_at(tip.height).as_u64());

        // Above genesis (the answer follows the tip): `agc_blocks.rs`'s `get_network_state_follows_a_mined_block`, which may name
        // the block type; this file may not (`agc_block_types_are_reachable_from_no_live_path`).

        let legacy = fixture(false, false, vec![GrpcMethod::GetNetworkState]);
        let r = legacy.server.get_network_state(Request::new(Default::default())).await.expect("answers").into_inner();
        let m = r.metadata.expect("metadata");
        assert_eq!((m.best_block_height, m.best_block_hash), (0, Vec::new()));
    }

    fn coinbase() -> crate::grpc::agc_blocks::ProtoCoinbase {
        let mut pk = vec![0u8; 32];
        pk[31] = 1;
        crate::grpc::agc_blocks::ProtoCoinbase { pk, tag_field: vec![1; 32] }
    }

    fn everything_allowed() -> Vec<GrpcMethod> {
        vec![
            GrpcMethod::GetViewTags,
            GrpcMethod::GetAgcTemplate,
            GrpcMethod::SubmitAgcMined,
            GrpcMethod::SubmitAgcPayment,
            GrpcMethod::SubmitAgcItem,
            GrpcMethod::SubmitAgcCheckpoint,
            GrpcMethod::GetAgcPaymentStatus,
            GrpcMethod::GetAgcCityCounter,
            GrpcMethod::GetAgcCityCounters,
            GrpcMethod::GetAgcFoundation,
            GrpcMethod::GetAgcTerm,
            GrpcMethod::GetAgcCityKey,
            GrpcMethod::GetAgcPublicNotes,
            GrpcMethod::GetAgcRange,
            GrpcMethod::GetAgcChainHealth,
            GrpcMethod::GetAgcEncryptedOutputs,
            GrpcMethod::GetAgcCiphertexts,
            GrpcMethod::GetAgcHeaderRange,
            GrpcMethod::GetAgcFounderCheckpoint,
        ]
    }

    /// **Story 12.30 (D-231): a founder checkpoint goes through the SERVER, to the real host and its file.** The route is the one a node serves:
    /// the allow list, the concurrency bound, the driver in the slot, the host's thread, the checkpoint file. A checkpoint for a block this node
    /// has not downloaded waits (`PENDING`) and is on disk when the answer comes; a checkpoint the node refuses comes back as `invalid_argument`
    /// carrying the node's own reason, whole; bytes that are not a checkpoint are refused as such; and the route is closed unless the operator opens it.
    #[tokio::test]
    async fn story_12_30_a_founder_checkpoint_goes_through_the_server_to_the_host_and_its_file() {
        use tari_core::{
            chain_storage::authority_sig::HybridSecret,
            consensus::checkpoints::{sign_checkpoint, CheckpointPolicy},
        };
        let genesis = tari_core::blocks::genesis_block::agc_genesis_id(NET);
        let seed = [7u8; 32];
        let hash = tari_common_types::types::FixedHash::from([5u8; 32]);
        // Story 23.5: a founder key is hybrid; the throwaway is the Ed25519 seed and SLH-DSA material made from its first byte.
        let secret = |seed: [u8; 32]| HybridSecret { ed_seed: seed, slh_seed_material: [seed[0] ^ 0x40; 48] };
        let key = secret(seed).public();
        let policy = CheckpointPolicy::new(NET, vec![key], 1).unwrap();
        let rules = BaseNodeConsensusManager::builder(NET)
            .add_consensus_constants(ConsensusConstantsBuilder::new(NET).build())
            .with_checkpoint_policy(policy)
            .build()
            .expect("rules");
        let wire_of = |height: u64, seed: [u8; 32]| {
            let signature = sign_checkpoint(NET, &genesis, &secret(seed), height, &hash);
            tari_core::consensus::checkpoints::Checkpoint { height, block_hash: hash, signatures: vec![signature] }.to_wire().unwrap()
        };
        let ask = |wire: Vec<u8>| tari_rpc::SubmitAgcCheckpointRequest { checkpoint: wire };

        // Closed unless opened.
        let closed = fixture_with_rules(true, false, vec![GrpcMethod::GetVersion], rules.clone());
        assert_eq!(closed.server.submit_agc_checkpoint(Request::new(ask(wire_of(3, seed)))).await.unwrap_err().code(), tonic::Code::PermissionDenied);
        drop(closed);

        let f = fixture_with_rules(true, false, vec![GrpcMethod::SubmitAgcCheckpoint], rules.clone());
        // Genesis is the only block this node has: height 3 is not downloaded yet, so the checkpoint waits, and the file is written first.
        let r = f.server.submit_agc_checkpoint(Request::new(ask(wire_of(3, seed)))).await.expect("taken").into_inner();
        assert_eq!((r.state, r.persisted, r.persist_error.as_str()), (tari_rpc::AgcCheckpointState::AgcCheckpointPending as i32, true, ""));
        assert!(f._dir.path().join(tari_core::consensus::checkpoint_file::FILE_NAME).is_file(), "written before the answer");
        assert_eq!(rules.checkpoint_store().pending().len(), 1);
        // A key outside the founder set is refused with the node's own reason, whole; it takes no slot.
        let e = f.server.submit_agc_checkpoint(Request::new(ask(wire_of(4, [9u8; 32])))).await.unwrap_err();
        assert_eq!((e.code(), e.message()), (tonic::Code::InvalidArgument, "a signature is from a key that is not in the founder key set"));
        // Genesis can never bind.
        let e = f.server.submit_agc_checkpoint(Request::new(ask(wire_of(0, seed)))).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument);
        assert!(e.message().contains("height 0"), "{}", e.message());
        // Bytes that are not a checkpoint.
        let e = f.server.submit_agc_checkpoint(Request::new(ask(vec![1, 2, 3]))).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument);
        assert!(e.message().contains("at least"), "{}", e.message());
        assert_eq!(rules.checkpoint_store().pending().len(), 1, "none of the refusals took a slot");
    }

    /// DW-240: the method gate comes first, through the server. A method not allowed is `PermissionDenied`, on an AGC node and a
    /// legacy one alike, for the AGC methods and the legacy ones.
    #[tokio::test]
    async fn the_method_gate_is_checked_through_the_server() {
        for agc in [true, false] {
            let f = fixture(agc, false, vec![GrpcMethod::GetVersion]);
            let denied = |r: Result<(), Status>| r.unwrap_err().code();
            assert_eq!(
                denied(f.server.get_agc_block_template(Request::new(coinbase())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            assert_eq!(
                denied(f.server.submit_agc_block(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 3.3c: the wallet-facing payment methods are not in `mining_enabled`'s set; each needs its own allow-list entry.
            assert_eq!(
                denied(f.server.submit_agc_payment(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            assert_eq!(
                denied(f.server.get_agc_city_counters(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied,
                "Story 16.9: the paged counter read is gated like the others"
            );
            assert_eq!(
                denied(f.server.get_agc_payment_status(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            assert_eq!(
                denied(f.server.get_agc_city_counter(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            assert_eq!(
                denied(f.server.get_agc_foundation(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 10.6: so does the term-decision read.
            assert_eq!(
                denied(f.server.get_agc_term(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 18.19: so does the city key read.
            assert_eq!(
                denied(f.server.get_agc_city_key(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 9.2: the wallet-facing public-note read needs its own allow-list entry too (it is not a mining method).
            assert_eq!(
                denied(f.server.get_agc_public_notes(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 21.18: so is the header-range read.
            assert_eq!(
                denied(f.server.get_agc_header_range(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 21.31: so is the founder-checkpoint read.
            assert_eq!(
                denied(f.server.get_agc_founder_checkpoint(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 16.26: the two digest reads are off unless named, like every other AGC read.
            assert_eq!(
                denied(f.server.get_agc_block_range(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            assert_eq!(
                denied(f.server.get_agc_chain_health(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 2.20: so does the Mechanism 3 item route.
            assert_eq!(
                denied(f.server.submit_agc_item(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 12.30: so does the founder checkpoint route (an operator turns it on in `grpc_server_allow_methods`).
            assert_eq!(
                denied(f.server.submit_agc_checkpoint(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            // Story 9.5: both encrypted-output reads need their own entries too.
            assert_eq!(
                denied(f.server.get_agc_encrypted_outputs(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
            assert_eq!(
                denied(f.server.get_agc_ciphertexts(Request::new(Default::default())).await.map(|_| ())),
                tonic::Code::PermissionDenied
            );
        }
        // And `mining_enabled` alone opens the miner's two AGC methods without a hand-edited allow list, and NOT the payment ones.
        let f = fixture(true, true, vec![GrpcMethod::GetVersion]);
        assert!(f.server.get_agc_block_template(Request::new(coinbase())).await.is_ok());
        assert_eq!(
            f.server.submit_agc_payment(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::PermissionDenied
        );
    }

    /// DW-240: the slot read, through the server. Empty slot: both AGC methods are `Unimplemented`. Slot filled: a template for
    /// block 1 whose `degraded` flag is false (DW-241), and an unmined block is refused with the engine's reason.
    #[tokio::test]
    async fn the_slot_is_read_through_the_server() {
        let legacy = fixture(false, true, everything_allowed());
        assert_eq!(
            legacy.server.get_agc_block_template(Request::new(coinbase())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.submit_agc_block(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        // Story 3.3c: the same for the three payment methods on a legacy node, and on an AGC node a payment that is not a payment
        // is refused by the codec's own reason (`invalid_argument`), never taken or crashed on.
        let payment = || tari_rpc::SubmitAgcPaymentRequest { payment: vec![1, 2, 3] };
        assert_eq!(legacy.server.submit_agc_payment(Request::new(payment())).await.unwrap_err().code(), tonic::Code::Unimplemented);
        assert_eq!(
            legacy.server.get_agc_payment_status(Request::new(tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 32], payment: vec![], ..Default::default() })).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.get_agc_city_counter(Request::new(tari_rpc::AgcCityCounterRequest { city: 0 })).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.get_agc_city_counters(Request::new(tari_rpc::AgcCityCountersRequest { page: 0 })).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );

        assert_eq!(
            legacy.server.get_agc_foundation(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.get_agc_term(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.get_agc_city_key(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.get_agc_public_notes(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.get_agc_encrypted_outputs(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.get_agc_ciphertexts(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.submit_agc_item(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.submit_agc_checkpoint(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );
        assert_eq!(
            legacy.server.get_agc_founder_checkpoint(Request::new(Default::default())).await.unwrap_err().code(),
            tonic::Code::Unimplemented
        );

        let agc = fixture(true, true, everything_allowed());
        let t = agc.server.get_agc_block_template(Request::new(coinbase())).await.expect("a template").into_inner();
        assert!(!t.degraded && t.payments_dropped == 0);
        let block = t.block.expect("a block");
        assert_eq!(block.header.as_ref().expect("header").height, 1);
        let e = agc.server.submit_agc_block(Request::new(block)).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument, "an unmined template is refused: {e:?}");
        let e = agc.server.submit_agc_payment(Request::new(payment())).await.unwrap_err();
        assert_eq!(e.code(), tonic::Code::InvalidArgument, "bytes that are not a payment are refused: {e:?}");
        let status = agc
            .server
            .get_agc_payment_status(Request::new(tari_rpc::AgcPaymentStatusRequest { nullifier: vec![0; 32], payment: vec![], ..Default::default() }))
            .await
            .expect("a status")
            .into_inner();
        assert_eq!((status.state, status.safe_depth), (tari_rpc::AgcPaymentState::AgcPaymentUnknown as i32, 1_440)); // Story 1.25: MAX_REWIND_DEPTH, a day at 60 s
        let city = agc.server.get_agc_city_counter(Request::new(tari_rpc::AgcCityCounterRequest { city: 0 })).await.expect("a counter");
        assert_eq!(city.into_inner().demurrage_in, "0");
        // Story 16.9 (DW-522): the paged read through the server and the real host. Every page carries the node's tip; the concatenated pages are the
        // roster, and each row is the named route's answer for that city; the page past the last is OUT_OF_RANGE.
        let tip_now = agc.server.chain_model.tip().unwrap().expect("a tip");
        let first = agc.server.get_agc_city_counters(Request::new(tari_rpc::AgcCityCountersRequest { page: 0 })).await.expect("page 0").into_inner();
        assert_eq!((first.tip_height, first.tip_hash.clone(), first.page), (tip_now.height, tip_now.hash.to_vec(), 0));
        assert_eq!(first.cities.len(), first.page_size as usize);
        let pages = first.total_cities.div_ceil(first.page_size);
        for page in [0, pages - 1] {
            let p = agc.server.get_agc_city_counters(Request::new(tari_rpc::AgcCityCountersRequest { page })).await.expect("a page").into_inner();
            for (i, row) in p.cities.iter().enumerate().step_by(211) {
                let named = agc.server.get_agc_city_counter(Request::new(tari_rpc::AgcCityCounterRequest { city: page * p.page_size + i as u32 })).await.unwrap().into_inner();
                assert_eq!(*row, named, "page {page} row {i} is the named route's answer");
            }
        }
        assert_eq!(
            agc.server.get_agc_city_counters(Request::new(tari_rpc::AgcCityCountersRequest { page: pages })).await.unwrap_err().code(),
            tonic::Code::OutOfRange
        );
        // T5: what a whole counter read costs in bytes at the genesis state (every `available` is the first epoch's entitlement; nothing is claimed yet).
        {
            use prost::Message;
            let (mut req_bytes, mut resp_bytes, mut biggest) = (0usize, 0usize, 0usize);
            for page in 0..pages {
                let req = tari_rpc::AgcCityCountersRequest { page };
                let p = agc.server.get_agc_city_counters(Request::new(req.clone())).await.unwrap().into_inner();
                req_bytes += req.encoded_len();
                resp_bytes += p.encoded_len();
                biggest = biggest.max(p.encoded_len());
            }
            println!("story 16.9 counter read at genesis: {} cities, {pages} pages of {}; requests {req_bytes} B, responses {resp_bytes} B, biggest page {biggest} B", first.total_cities, first.page_size);
        }
        let f = agc.server.get_agc_foundation(Request::new(Default::default())).await.expect("a foundation").into_inner();
        assert_eq!((f.paid, f.threshold, f.digest.len(), f.signers.len()), (0, 1, 32, 1));
        assert!(f.balance.parse::<u128>().unwrap() > 0);
        assert!(f.has_tip && f.tip_height == 0, "genesis is the tip");
        // Field for field what the driver reads (the values are pinned against phase1-math at the driver, tari_core's story_8_7c.rs).
        // Story 9.2: at genesis the route serves block 0 (hash, no parent, no leaves) and the tip; the cap is refused through the server.
        let notes = agc
            .server
            .get_agc_public_notes(Request::new(tari_rpc::AgcPublicNotesRequest { start_height: 0, end_height: 5 }))
            .await
            .expect("public notes")
            .into_inner();
        let tip = agc.server.chain_model.tip().unwrap().expect("a tip");
        assert_eq!((notes.tip_height, notes.tip_hash.clone(), notes.blocks.len()), (0, tip.hash.to_vec(), 1), "clamped to the chain");
        assert_eq!((notes.blocks[0].height, notes.blocks[0].hash.clone(), notes.blocks[0].output_count, notes.blocks[0].notes.len()), (0, tip.hash.to_vec(), 0, 0));
        // Story 16.26: through the server and the REAL host: the health read gives the tip, the host's own counters (a fresh pool has refused nothing) and no
        // floor; the block range serves nothing at genesis (never served) and refuses the cap plus one.
        let health = agc.server.get_agc_chain_health(Request::new(Default::default())).await.expect("health").into_inner();
        assert_eq!((health.tip_height, health.tip_hash.clone(), health.prunes), (0, tip.hash.to_vec(), false));
        assert_eq!((health.junk_proof_refusals, health.payments_dropped_without_verification), (Some(0), Some(0)));
        assert!(health.counted_since.is_some_and(|t| t > 0), "the process start is stamped");
        let range = agc
            .server
            .get_agc_block_range(Request::new(tari_rpc::AgcRangeRequest { start_height: 0, end_height: 5 }))
            .await
            .expect("block range")
            .into_inner();
        assert_eq!((range.tip_height, range.blocks.len(), range.next_height), (0, 0, 1), "genesis is never served");
        let wide_range = tari_rpc::AgcRangeRequest { start_height: 0, end_height: range.max_range + 1 };
        assert_eq!(agc.server.get_agc_block_range(Request::new(wide_range)).await.unwrap_err().code(), tonic::Code::OutOfRange);
        // Story 9.5: genesis has no encrypted outputs; the live view-tag read answers from the (empty) note tree; the caps are refused.
        let enc = agc
            .server
            .get_agc_encrypted_outputs(Request::new(tari_rpc::AgcEncryptedOutputsRequest { start_height: 0, end_height: 3, cursor: None }))
            .await
            .expect("encrypted outputs")
            .into_inner();
        assert_eq!((enc.blocks.len(), enc.blocks[0].outputs.len(), enc.next_height), (1, 0, 1));
        let wide_enc = tari_rpc::AgcEncryptedOutputsRequest { start_height: 0, end_height: enc.max_range + 1, cursor: None };
        assert_eq!(agc.server.get_agc_encrypted_outputs(Request::new(wide_enc)).await.unwrap_err().code(), tonic::Code::OutOfRange);
        let tags = agc.server.get_view_tags(Request::new(tari_rpc::GetViewTagsRequest { start: 0, end: 10 })).await.expect("live view tags").into_inner();
        // Story 16.38: no block holds an output, but the tree's index 0 is the network's first leaf (a zero tag), which the live read serves like any leaf.
        assert_eq!((tags.tags.clone(), tags.next_index), (vec![0u8], 1), "a chain with no outputs: only the network's first leaf");
        let wide = tari_rpc::AgcPublicNotesRequest { start_height: 0, end_height: notes.max_range + 1 };
        assert_eq!(agc.server.get_agc_public_notes(Request::new(wide)).await.unwrap_err().code(), tonic::Code::OutOfRange);
        let d = agc.server.chain_model.driver().expect("flag true").foundation_state().expect("the driver's own read");
        assert_eq!(f.balance, d.balance.to_string());
        assert_eq!(f.signers, d.signers.iter().map(|s| s.to_vec()).collect::<Vec<_>>());
        assert_eq!(f.cumulative_issuance, d.cumulative_issuance.expect("set after the genesis").to_string());
        assert_eq!(f.digest, d.digest.to_vec());
    }

    /// DW-240: the readiness stubs. While the node is starting (the readiness server stands where the real one will), the AGC
    /// methods and the legacy ones all answer `Unavailable`.
    #[tokio::test]
    async fn the_readiness_stubs_answer_unavailable() {
        let (r, _handler) = ReadinessGrpcServer::new();
        assert_eq!(r.get_agc_block_template(Request::new(coinbase())).await.unwrap_err().code(), tonic::Code::Unavailable);
        assert_eq!(r.submit_agc_block(Request::new(Default::default())).await.unwrap_err().code(), tonic::Code::Unavailable);
        assert_eq!(r.submit_agc_payment(Request::new(Default::default())).await.unwrap_err().code(), tonic::Code::Unavailable);
        assert_eq!(r.get_agc_payment_status(Request::new(Default::default())).await.unwrap_err().code(), tonic::Code::Unavailable);
        assert_eq!(r.get_agc_city_counter(Request::new(Default::default())).await.unwrap_err().code(), tonic::Code::Unavailable);
        assert_eq!(r.get_agc_city_counters(Request::new(Default::default())).await.unwrap_err().code(), tonic::Code::Unavailable);
        assert_eq!(r.get_agc_foundation(Request::new(Default::default())).await.unwrap_err().code(), tonic::Code::Unavailable);
        assert_eq!(r.get_agc_public_notes(Request::new(Default::default())).await.unwrap_err().code(), tonic::Code::Unavailable);
        // Story 21.31 (review): the founder-checkpoint read's stub too.
        assert_eq!(r.get_agc_founder_checkpoint(Request::new(Default::default())).await.unwrap_err().code(), tonic::Code::Unavailable);
    }
}

// ================================================================================================================================
// Story 16.14 (T2, T3): the cap on the two peer lists, and the origin a gRPC caller reaches the host with.
// ================================================================================================================================
#[cfg(test)]
mod story_16_14_tests {
    use std::{
        sync::{Arc, Mutex},
        time::{Duration, Instant},
    };

    use minotari_app_grpc::tari_rpc::{base_node_client::BaseNodeClient, base_node_server::BaseNodeServer};
    use tari_core::chain_storage::chain_model_driver::{
        ChainModelDriver,
        DrivenBlock,
        DrivenForkChoice,
        DrivenItemKind,
        DrivenReorg,
        DrivenTemplate,
        DrivenTip,
        DriverError,
        DriverHealth,
        PaymentSubmitError,
    };

    use super::{tests::{fixture, Fixture}, *};
    use tari_rpc::base_node_server::BaseNode;

    #[test]
    fn story_16_14_peer_lists_are_capped() {
        let under = capped_peers((0..MAX_GRPC_PEERS).collect::<Vec<_>>(), "t");
        assert_eq!(under.len(), MAX_GRPC_PEERS, "exactly the cap is answered whole");
        let over = capped_peers((0..MAX_GRPC_PEERS + 5_000).collect::<Vec<_>>(), "t");
        assert_eq!(over.len(), MAX_GRPC_PEERS);
        assert_eq!(over.first(), Some(&0), "the cut keeps the head of the list");
        assert!(capped_peers(Vec::<u8>::new(), "t").is_empty());
    }

    /// Story 16.14 review: the helpers cut at the cap, and the next test pins that each handler calls its helper (the handlers need a live
    /// peer manager, which the fixture does not hold, so the call site is pinned by source, not by a streamed answer).
    #[test]
    fn story_16_14_get_peers_and_list_connected_peers_answer_at_most_the_cap() {
        let many = MAX_GRPC_PEERS + 100;
        assert_eq!(peers_to_stream(vec![tari_rpc::Peer::default(); many]).len(), MAX_GRPC_PEERS);
        assert_eq!(peers_to_stream(vec![tari_rpc::Peer::default(); 3]).len(), 3);
        let conns: Vec<u32> = (0..many as u32).collect();
        let ids = connected_ids_to_list(&conns, |c| c);
        assert_eq!(ids.len(), MAX_GRPC_PEERS);
        assert_eq!(ids[0], 0);
    }

    /// Story 16.14 review: reverting either handler to the raw, uncapped list must fail. The non-test text of this file is the part
    /// before `#[cfg(test)]`.
    #[test]
    fn story_16_14_the_peer_handlers_call_the_capping_helpers() {
        let src = include_str!("base_node_grpc_server.rs");
        let live = src.split("\n#[cfg(test)]").next().unwrap();
        assert!(live.contains("peers_to_stream(peers)"), "get_peers must stream `peers_to_stream(peers)` (the MAX_GRPC_PEERS cap)");
        assert!(
            live.contains("connected_ids_to_list(&connected_peers"),
            "list_connected_peers must look up `connected_ids_to_list(..)` (the MAX_GRPC_PEERS cap)"
        );
    }

    /// A driver that records the sender of every payment and item it is offered; every other verb is never asked.
    #[derive(Default)]
    struct Recorder {
        senders: Mutex<Vec<(&'static str, Vec<u8>)>>,
    }

    impl ChainModelDriver for Recorder {
        fn tip(&self) -> Result<Option<DrivenTip>, DriverError> {
            unreachable!()
        }
        fn apply_genesis(&self) -> Result<DrivenBlock, DriverError> {
            unreachable!()
        }
        fn apply_block_bytes(&self, _: Vec<u8>) -> Result<DrivenBlock, DriverError> {
            unreachable!()
        }
        fn choose_fork_bytes(&self, _: u64, _: Vec<Vec<u8>>) -> Result<DrivenForkChoice, DriverError> {
            unreachable!()
        }
        fn reorg_or_restore_bytes(&self, _: u64, _: Vec<Vec<u8>>, _: Vec<Vec<u8>>) -> Result<DrivenReorg, DriverError> {
            unreachable!()
        }
        fn build_template(&self, _: Vec<u8>, _: usize) -> Result<DrivenTemplate, DriverError> {
            unreachable!()
        }
        fn health(&self) -> Result<DriverHealth, DriverError> {
            unreachable!()
        }
        fn submit_payment(&self, _: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
            self.senders.lock().unwrap().push(("payment", sender));
            Ok(())
        }
        fn submit_item(&self, _: DrivenItemKind, _: Vec<u8>, sender: Vec<u8>) -> Result<(), PaymentSubmitError> {
            self.senders.lock().unwrap().push(("item", sender));
            Ok(())
        }
    }

    fn payment() -> tari_rpc::SubmitAgcPaymentRequest {
        tari_rpc::SubmitAgcPaymentRequest { payment: vec![0; tari_core::validation::payment::PAIR_WIRE_LEN] }
    }

    fn item() -> tari_rpc::SubmitAgcItemRequest {
        tari_rpc::SubmitAgcItemRequest { item: Some(tari_rpc::submit_agc_item_request::Item::Award(vec![0; 10])) }
    }

    /// ⭐ Story 16.14 T3(b). The sender a gRPC call reaches the host with decides which junk budget it spends (`AgcMempool::submit_from`
    /// takes `Origin::Peer(sender)`; there is no verb on the driver that yields `Origin::Local`). An in-process call carries no address and
    /// is the ONE anonymous sender (the empty key, the strictest); a call over a socket carries the caller's address, and a LOOPBACK caller
    /// is NOT a special key: a local wallet is budgeted like anyone, DELIBERATELY. (The node's own wallet exemption of JR-9 item 4 is a
    /// different, in-process path and is not changed here.)
    #[test]
    fn story_16_14_a_payment_and_an_item_reach_the_host_as_a_peer_sender_never_a_local_one() {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
        let guard = rt.enter();
        let f = fixture(true, false, vec![GrpcMethod::SubmitAgcPayment, GrpcMethod::SubmitAgcItem]);
        drop(guard);
        let recorder = Arc::new(Recorder::default());
        f.server.chain_model.set(recorder.clone());

        // In process: no remote address.
        rt.block_on(f.server.submit_agc_payment(Request::new(payment()))).expect("accepted");
        rt.block_on(f.server.submit_agc_item(Request::new(item()))).expect("accepted");
        assert_eq!(
            recorder.senders.lock().unwrap().as_slice(),
            [("payment", Vec::new()), ("item", Vec::new())],
            "no address is the anonymous peer key, never a local one"
        );
        recorder.senders.lock().unwrap().clear();

        // Over a loopback socket: the caller's address.
        let Fixture { server, _dir, _shutdown, .. } = f;
        let addr = {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap()
        };
        rt.spawn(async move {
            tonic::transport::Server::builder().add_service(BaseNodeServer::new(server)).serve(addr).await.expect("the gRPC server");
        });
        let started = Instant::now();
        let mut client = loop {
            match rt.block_on(BaseNodeClient::connect(format!("http://{addr}"))) {
                Ok(c) => break c,
                Err(_) if started.elapsed() < Duration::from_secs(10) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => panic!("the node's gRPC server did not come up: {e}"),
            }
        };
        rt.block_on(client.submit_agc_payment(payment())).expect("accepted over the socket");
        rt.block_on(client.submit_agc_item(item())).expect("accepted over the socket");
        let seen = recorder.senders.lock().unwrap().clone();
        assert_eq!(seen, [("payment", vec![127, 0, 0, 1]), ("item", vec![127, 0, 0, 1])]);
        assert_ne!(seen[0].1, Vec::<u8>::new(), "a loopback caller is not the anonymous key, and not a privileged one: it is budgeted by its address");
    }
}
